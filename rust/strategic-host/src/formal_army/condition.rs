use super::*;

const FULL: u16 = 10_000;

/// Game-day fatigue, convalescents still on the service roll, and fractional game units.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArmyCondition {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) anti_tank:Option<(i64,u64)>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) mounted_job:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) launcher:Option<String>,
    pub organization_bp: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) post: Option<super::field_defense::Post>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) engineers: Option<super::composition::bridging::Detail>,
    #[serde(default)]
    pub conscripted: bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) last_field_day: Option<i64>,
    pub shortage_days: u16,
    // Only the legacy reader sees the old bounded household balance.
    #[serde(default, rename = "unpaid_wages_centimes", skip_serializing)]
    pub(super) legacy_unpaid: i64,
    #[serde(default, with = "wide_amount", skip_serializing_if = "is_zero_payroll_amount")]
    pub arrears_centimes: i128,
    // Unit debt is partitioned by real debtor and payee, never by day or shift.
    // Settled pairs are removed; ownership changes cannot redirect old wages.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) payees: BTreeMap<String, BTreeMap<String, PayrollShare>>,
    #[serde(default, skip_serializing_if = "is_zero_payroll_days")]
    pub arrears_days: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_payroll_day: Option<i64>,
    pub wounded: u64,
    #[serde(default,skip_serializing_if="no_rear")]
    pub(super) rear:u64,
    /// Still living and reserved on the service roll, unavailable for recovery.
    #[serde(default)]
    pub captured: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) camps: BTreeMap<String, BTreeMap<AdminId, occupation::Camp>>,
    march_credit: u16,
    attrition_credit: u16,
    wound_credit: u16,
    recovery_credit: u16,
}

fn no_rear(n:&u64)->bool{*n==0}
impl Default for ArmyCondition {
    fn default() -> Self {
        Self {
            organization_bp: FULL,
            anti_tank:None,
            mounted_job:None,
            launcher:None,
            post: None,
            engineers: None,
            conscripted: false, last_field_day: None,
            shortage_days: 0,
            legacy_unpaid: 0, arrears_centimes: 0, payees: BTreeMap::new(),
            arrears_days: 0,
            last_payroll_day: None,
            wounded: 0,
            rear:0,
            captured: 0,
            camps: BTreeMap::new(),
            march_credit: 0,
            attrition_credit: 0,
            wound_credit: 0,
            recovery_credit: 0,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PayrollShare {
    #[serde(default, with = "wide_amount", skip_serializing_if = "is_zero_payroll_amount")]
    pub(super) earned: i128,
    #[serde(default, with = "wide_amount", skip_serializing_if = "is_zero_payroll_amount")]
    pub(super) overdue: i128,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) overdue_since: Option<i64>,
}

// The native saver passes through serde_json::Value, which cannot represent
// wide integers as Number. Encode only those exceptional amounts as decimal.
mod wide_amount {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(n: &i128, s: S) -> Result<S::Ok,S::Error> {
        match i64::try_from(*n) { Ok(v) => s.serialize_i64(v), Err(_) => s.serialize_str(&n.to_string()) }
    }
    pub fn deserialize<'de,D: Deserializer<'de>>(d: D)->Result<i128,D::Error> {
        #[derive(Deserialize)] #[serde(untagged)] enum Amount { Small(i64), Large(String) }
        match Amount::deserialize(d)? {
            Amount::Small(v) => Ok(i128::from(v)),
            Amount::Large(s) => s.parse::<i128>().map_err(serde::de::Error::custom),
        }
    }
}
fn is_zero_payroll_amount(amount: &i128) -> bool { *amount == 0 }
fn is_zero_payroll_days(days: &u16) -> bool { *days == 0 }

/// Carry sub-person (or sub-metre) amounts across game days and native saves.
fn accrue(count: u64, rate: u64, credit: &mut u16) -> u64 {
    let amount = u128::from(count) * u128::from(rate) + u128::from(*credit);
    *credit = (amount % u128::from(FULL)) as u16;
    (amount / u128::from(FULL)) as u64
}

impl ArmyCondition {
    pub(super) fn return_from_ward(&mut self,n:u64){
        self.wounded-=n;
        self.rear=self.rear.min(self.wounded);
        if self.wounded==0{self.recovery_credit=0;}
    }
    pub(super) fn return_from_rear(&mut self,n:u64){
        self.rear-=1;
        self.wounded-=n;
        if self.wounded==0{self.recovery_credit=0;}
    }
    /// Open wage balances for this debtor, including obligations from before
    /// a change of command. Each tuple is (accrued, overdue, first overdue day).
    pub fn payroll_balances(&self, debtor: &str) -> impl Iterator<Item = (i128, i128, Option<i64>)> + '_ {
        self.payees.get(debtor).into_iter().flat_map(|group| group.values())
            .map(|s| (s.earned, s.overdue, s.overdue_since))
    }

    pub fn payroll_posting_day(&self) -> Option<i64> { self.last_payroll_day }

    pub(in crate::formal_bootstrap) fn battle_wounds(
        casualties: u64, (rate, mut credit): (u64, u16),
    ) -> (u64, u16) {
        (accrue(casualties, rate, &mut credit), credit)
    }

    pub(super) fn valid(&self) -> bool {
        self.organization_bp <= FULL && self.last_field_day.is_none_or(|day|day>=0)
            && self.legacy_unpaid == 0 && self.arrears_centimes >= 0
            && self.payees.values().all(|group| !group.is_empty() && group.values().all(|s|
                s.earned >= 0 && s.overdue >= 0 && (s.earned != 0 || s.overdue != 0)
                    && s.overdue_since.is_some() == (s.overdue > 0)
                    && s.overdue_since.is_none_or(|d| d > 0 && Some(d) <= self.last_payroll_day)))
            && self.payees.values().flat_map(|group| group.values())
                .try_fold(0i128, |sum,s| sum.checked_add(s.overdue)) == Some(self.arrears_centimes)
            && self.last_payroll_day.is_none_or(|day| day > 0)
            && ((self.arrears_centimes == 0 && self.arrears_days == 0)
                || (self.arrears_centimes > 0 && self.arrears_days > 0
                    && self.last_payroll_day.is_some()))
            && [
                self.march_credit,
                self.attrition_credit,
                self.wound_credit,
                self.recovery_credit,
            ]
            .into_iter()
            .all(|n| n < FULL)
    }

    pub(super) fn march_metres(&mut self, base_metres: u64, communications: u64) -> u64 {
        // The old slot held a fraction of one cell. Keep its bounded numeric
        // remainder as a fraction of one metre; never multiply legacy credit
        // by a display cell's size when restoring the new distance budget.
        base_metres + accrue(base_metres, communications, &mut self.march_credit)
    }

    #[cfg(test)]
    pub(super) fn march_steps(&mut self, communications: u64) -> u64 {
        self.march_metres(1, communications)
    }
}

impl StrategicArmy {
    /// Both cohesion and morale affect the same formation's ability to fight.
    pub(in crate::formal_bootstrap) fn combat_readiness_bp(&self) -> u64 {
        let cohesion = 2_500 + (u64::from(self.condition.organization_bp) + u64::from(self.morale) * 100) * 3 / 8;
        let equipment = u64::from(self.ordnance.equipment_bp);
        let ammunition = u64::from(self.ordnance.ammunition_bp);
        let maintenance = u64::from(self.ordnance.maintenance_bp);
        let fed=self.ordnance.rations.as_ref().map_or(FULL as u64, |r|
            (u128::from(FULL)*r.issued_milli() as u128 / r.required_milli.max(1) as u128) as u64);
        let ready=(cohesion * (1_000 + 9 * equipment.min(ammunition).min(maintenance) / 10) / 10_000).min(fed);
        if self.condition.engineers.is_none() {return ready;}
        (u128::from(ready)*u128::from(self.strength.saturating_sub(6))/u128::from(self.strength.max(1))) as u64
    }
}

/// A read-only notification posted after a tactical loss settles. The stocks
/// listed here are only the amounts that the existing settlement removed.
#[derive(Clone, Debug)]
pub struct TacticalLoss {
    pub minute: i64,
    pub unit: OrgId,
    pub district: AdminId,
    pub cell: MilitaryCell,
    pub initial_strength: u64,
    pub killed: u64,
    pub wounded: u64,
    pub captured: u64,
    pub equipment_removed_milli: BTreeMap<String, i64>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn restore_army_supply(&mut self) -> io::Result<()> {
        if let Some(contact) = self.armies.legacy_contact.take() {
            let cell = self.land_battle_record().filter(|battle| battle.id == contact.battle_id)
                .map(|battle| battle.cell()).ok_or_else(|| invalid("legacy contact has no battle"))?;
            if !self.armies.contact.is_empty() || !strategic(cell) { return Err(invalid("mixed or invalid army contacts")); }
            self.armies.contact.insert(cell, contact);
        }
        let legacy: Vec<_> = self
            .armies
            .units
            .iter()
            .filter(|(_, a)| matches!(a.supply, ArmySupply::HomeDistrict | ArmySupply::InField))
            .map(|(id, _)| id.clone())
            .collect();
        if legacy.is_empty() {
            return Ok(());
        }
        let sites = self.army_sites()?;
        for id in legacy {
            let linked = sites.army_supplied(self, &self.armies.units[&id]);
            self.armies.units.get_mut(&id).unwrap().supply = if linked {
                ArmySupply::Connected
            } else {
                ArmySupply::CutOff
            };
        }
        Ok(())
    }

    pub(super) fn settle_army_condition(&mut self, id: &str, supplied: bool) -> io::Result<()> {
        let owner = &self.armies.units[id].government;
        let medical = self
            .technology_modifier_basis_points(owner, Modifier::MilitaryMedicalSupport)
            .unwrap_or(0);
        let communications = self
            .technology_modifier_basis_points(owner, Modifier::MilitaryCommunications)
            .unwrap_or(0);
        let engaged = self.armies.engaged(id);
        let army = self.armies.units.get_mut(id).unwrap();
        let state = &mut army.condition;
        // Scenario balance: recover five cohesion points per supplied day. Field hospitals
        // return a tenth of patients per day, scaled by the owner's medical technology.
        let ration_bp=army.ordnance.rations.as_ref().map_or(FULL, |r|
            (u128::from(FULL)*r.issued_milli() as u128 / r.required_milli.max(1) as u128) as u16);
        if supplied && ration_bp>0 {
            army.supply = ArmySupply::Connected;
            state.shortage_days = state.shortage_days.saturating_sub(1);
            let supported=u64::from(ration_bp);
            let gain=(500+communications/20)*supported/u64::from(FULL);
            let loss=250*(u64::from(FULL)-supported)/u64::from(FULL);
            state.organization_bp=(u64::from(state.organization_bp)+gain).saturating_sub(loss).min(u64::from(FULL)) as u16;
            army.morale = army.morale.saturating_add(3).min(100);
            if !engaged && state.wounded > 0 {
                let rate = (1_000 + medical / 10).min(u64::from(FULL));
                let recovered = accrue(state.wounded, rate, &mut state.recovery_credit);
                state.wounded -= recovered;
                state.rear=state.rear.min(state.wounded);
                army.strength += recovered;

                if state.wounded == 0 {
                    state.recovery_credit = 0;
                }
            }
            army.resize_composition();
            return Ok(());
        }

        army.supply = ArmySupply::CutOff;
        state.shortage_days = state.shortage_days.saturating_add(1);
        let severity = state.shortage_days.min(20);
        state.organization_bp = state.organization_bp.saturating_sub(250 + 25 * severity);
        army.morale = army.morale.saturating_sub(1 + (severity / 4) as u8);
        // The scenario loss rate rises by 16 bp per missing supply day, up to 320 bp.
        let rate = u64::from(16 * severity) * u64::from(FULL) / (u64::from(FULL) + medical);
        let dead = accrue(army.strength, rate, &mut state.attrition_credit);
        if dead > 0 {
            self.record_army_deaths(id, dead)?;
            if engaged {
                self.resize_contact_after_attrition(id);
            }
        }
        Ok(())
    }

    pub(super) fn resize_contact_after_attrition(&mut self, id: &str) {
        let strength = self.armies.units[id].strength;
        let contact = self.armies.contact.values_mut()
            .find(|c| c.attacker.id == id || c.defender.as_ref().is_some_and(|d| d.id == id))
            .expect("engaged army");
        let field = contact.battle_id == 0;
        let (team, side) = if contact.attacker.id == id {
            (LandTeam::Friendly, &mut contact.attacker)
        } else {
            (
                LandTeam::Opposing,
                contact.defender.as_mut().expect("engaged defender"),
            )
        };
        if field {
            side.members = strength;
            return;
        }
        let battle = &mut self.land_battle.as_mut().expect("engaged battle").battle;
        let mut slots = 0;
        for unit in battle
            .units
            .iter_mut()
            .filter(|u| u.team == team && u.health > 0)
        {
            if u64::from(slots) < strength {
                slots += 1;
            } else {
                unit.health = 0;
                unit.speed = 0.0;
            }
        }
        // Later tactical losses apply to the remaining contingent only. For an
        // eliminated side the old denominator still maps zero active slots to zero.
        if slots > 0 {
            side.members = strength;
            side.slots = slots;
        }
    }

    pub(in crate::formal_bootstrap) fn battle_wound_terms(&self, id: &str) -> (u64, u16) {
        let army = &self.armies.units[id];
        let medical = self
            .technology_modifier_basis_points(&army.government, Modifier::MilitaryMedicalSupport)
            .unwrap_or(0);
        // In the game half of disabled personnel survive before medical modifiers.
        ((5_000 + medical).min(u64::from(FULL)), army.condition.wound_credit)
    }

    pub(super) fn record_battle_casualties(&mut self, id: &str, casualties: u64) -> io::Result<()> {
        self.record_tactical_losses(id, casualties, 0)
    }

    pub(in crate::formal_bootstrap) fn record_tactical_losses(
        &mut self, id: &str, casualties: u64, captured: u64,
    ) -> io::Result<()> {
        if casualties.checked_add(captured).is_none_or(|n| n > self.armies.units[id].strength) {
            return Err(invalid("battle losses exceed active personnel"));
        }
        let before = &self.armies.units[id];
        let initial_strength = before.strength;
        let equipment_before = before.ordnance.equipment_milli.clone();
        let district = self.deployed_district(before).unwrap_or(before.district);
        let cell = self.military_site_grid(before.point, before.cell.size_km).unwrap_or(before.cell);
        let (wounded, credit) = ArmyCondition::battle_wounds(casualties, self.battle_wound_terms(id));
        let killed = casualties - wounded;
        let named = self.apply_named_loss(id, killed, wounded, captured)?;
        self.record_allocated_army_deaths(id, killed, named)?;
        let army = self.armies.units.get_mut(id).unwrap();
        army.strength -= wounded + captured;
        army.condition.wounded += wounded;
        army.condition.rear+=wounded/4;
        army.condition.captured += captured;
        army.condition.wound_credit = credit;
        army.resize_composition();
        if casualties > 0 || captured > 0 {
            let equipment_removed_milli = equipment_before.iter().filter_map(|(good, &before)| {
                let after = army.ordnance.equipment_milli.get(good).copied().unwrap_or(0);
                (before > after).then(|| (good.clone(), before - after))
            }).collect();
            let event = TacticalLoss {
                minute: self.clock.snapshot().total_minutes,
                unit: army.organization.clone(),
                district,
                cell,
                initial_strength,
                killed: casualties - wounded,
                wounded, captured, equipment_removed_milli,
            };
            self.armies.on_tactical_loss(&mut self.org_registry, event);
            self.capture_battlefield_salvage(id, &equipment_before);
        }
        Ok(())
    }

    pub(super) fn record_army_deaths(&mut self, id: &str, deaths: u64) -> io::Result<()> {
        let named = self.apply_named_loss(id, deaths, 0, 0)?;
        self.record_allocated_army_deaths(id, deaths, named)
    }

    fn record_allocated_army_deaths(&mut self, id: &str, deaths: u64, named: bool) -> io::Result<()> {
        if deaths == 0 {
            return Ok(());
        }
        let army = self.armies.units.get_mut(id).unwrap();
        let initial_strength = army.strength;
        let mut deaths = deaths - u64::from(named);
        if named { army.strength -= 1; }
        let target = ServiceTarget::Strategic(id.into());
        let cohorts: Vec<_> = self
            .service
            .assigned_cohorts(&army.pool, &target)
            .map(|(c, n)| (c.clone(), n))
            .collect();
        for (cohort, assigned) in cohorts {
            let take = assigned.min(deaths);
            self.service.record_cohort_losses(
                &mut self.population,
                &army.pool,
                &cohort,
                &target,
                take,
                self.clock.snapshot().total_minutes,
            )?;
            army.strength -= take;
            deaths -= take;
            if deaths == 0 {
                break;
            }
        }
        if deaths != 0 {
            return Err(invalid("army losses exceed assigned residents"));
        }
        army.resize_composition();
        let lost = initial_strength - army.strength;
        for value in army.ordnance.equipment_milli.values_mut() {
            *value = (i128::from(*value) * i128::from(army.strength) / i128::from(initial_strength.max(1))) as i64;
        }
        army.ordnance.pattern_issue.retain(&army.ordnance.equipment_milli);
        let country = self.armies.war.countries.entry(army.government.clone()).or_default();
        country.deaths = country.deaths.saturating_add(lost);
        country.pending_deaths = country.pending_deaths.saturating_add(lost);
        let district = self.armies.war.districts.entry(army.district).or_default();
        district.pending_deaths = district.pending_deaths.saturating_add(lost);
        self.population.record_military_social_loss(&army.pool, lost);
        if army.strength == 0 {
            army.destination = None;
            army.morale = 0;
        }
        Ok(())
    }
}

// Sorted pair encoding preserves structured MilitaryCell keys on JSON and
// native WWOB formats; duplicate cells cannot silently overwrite a battle.
pub(super) mod contacts {
    use super::*;
    use serde::{Deserializer, Serializer, de::Error};
    pub(in crate::formal_bootstrap::army) fn serialize<S:Serializer>(
        contacts: &BTreeMap<MilitaryCell,Contact>, serializer:S
    )->Result<S::Ok,S::Error> {
        serializer.collect_seq(contacts.iter())
    }
    pub(in crate::formal_bootstrap::army) fn deserialize<'de,D:Deserializer<'de>>(
        deserializer:D
    )->Result<BTreeMap<MilitaryCell,Contact>,D::Error> {
        let mut contacts=BTreeMap::new();
        for (cell,c) in Vec::<(MilitaryCell,Contact)>::deserialize(deserializer)? {
            if !strategic(cell) || contacts.insert(cell,c).is_some() {
                return Err(D::Error::custom("invalid or duplicate army contact cell"));
            }
        }
        Ok(contacts)
    }
}

impl InitialWorld {
    /// The turn resolver is the existing tactical engine, not a second
    /// casualty formula. No streets, land exercise or clock step is created.
    pub(super) fn settle_field_pair(&mut self, cell:MilitaryCell, ids:[&str;2],
        resolve:fn(&Self, MilitaryCell,[&str;2])->io::Result<[super::super::tactical_2d::TacticalForceState;2]>
    )->io::Result<bool> {
        let day=self.clock.current_day();
        if ids[0]==ids[1] || !strategic(cell) {return Err(invalid("invalid field pair"));}
        if ids.iter().any(|id| self.army_unavailable_for_land(id)
            || self.armies.units.get(*id).is_none_or(|unit|unit.strength==0 || !same_space(cell,unit.cell)))
            || !self.at_war(&self.armies.units[ids[0]].government,&self.armies.units[ids[1]].government) {
            return Ok(false);
        }
        if ids.iter().any(|id|self.armies.units[*id].condition.last_field_day==Some(day)) {return Ok(true);}
        let results=resolve(self,cell,ids)?;
        for (id,result) in ids.iter().zip(&results) {
            let a=&self.armies.units[*id];
            let stocks=&a.ordnance.field_stores_milli;
            if result.surviving.checked_add(result.captured).is_none_or(|n|n>a.strength)
                || result.assault_spent && !a.has_assault_packet()
                || !(0..=stocks.get("ammunition").copied().unwrap_or(0)).contains(&result.ammunition_milli)
                || result.supplies_milli.iter().any(|(good,n)|good=="ammunition" ||
                    !(0..=stocks.get(good).copied().unwrap_or(0)).contains(n)) {
                return Err(invalid("field turn exceeds personnel or supplies"));
            }
        }
        for (id,result) in ids.iter().zip(&results) {
            // Tactical rout is not a strategic surrender on an open flank.
            let lost=self.armies.units[*id].strength-result.surviving-result.captured;
            if result.rocket_spent {self.spend_rocket(id);}
            if result.assault_spent {self.spend_assault_packet(id);}
            if lost>0 {self.record_tactical_losses(id,lost,0)?;}
            self.record_tank_use(id,result.tank_sorties);
            if result.tank_lost {self.record_tank_loss(id,self.armies.units[*id].point);}
            let unit=self.armies.units.get_mut(*id).unwrap();
            unit.condition.last_field_day=Some(day);
            unit.morale=result.morale;
            if result.morale == 0 || result.surviving == 0 { unit.leave_post(); }
            unit.ordnance.field_stores_milli=result.supplies_milli.clone();
            unit.ordnance.field_stores_milli.retain(|_,n|*n>0);
            if result.ammunition_milli>0 {
                unit.ordnance.field_stores_milli.insert("ammunition".into(),result.ammunition_milli);
            }
        }
        let continuing = results.iter().all(|r|r.surviving>0 && r.morale>0);
        if !continuing {
            for i in 0..2 {
                if (results[i].morale==0 || results[i].surviving==0)
                    && results[1-i].surviving>0 && results[1-i].morale>0 {
                    self.resolve_army_retreat(ids[i],ids[1-i])?;
                }
            }
        }
        Ok(continuing)
    }
    fn retreat_edges(&self, cell: MilitaryCell) -> [Vec<MilitaryCell>; 4] {
        match cell.topology() {
            GridTopology::Legacy => cell.same_band_neighbors().map(|c| c.into_iter().collect()),
            GridTopology::EdgeV2 => cell.edge_neighbors(),
        }
    }

    fn blocks_exit(&self, id: &str, cell: MilitaryCell) -> bool {
        let unit = &self.armies.units[id];
        self.armies.units.iter().any(|(other_id, other)| {
            other.strength > 0 && !self.army_unavailable_for_land(other_id)
                && self.home_commands_army(other)
                && self.at_war(&unit.government, &other.government)
                && self.world_military_cell_at(other.point, cell.size_km) == Some(cell)
        })
    }

    fn exit_cells<'a>(&'a self, id: &'a str, edges: &'a [Vec<MilitaryCell>; 4])
        -> impl Iterator<Item = MilitaryCell> + 'a
    {
        edges.iter().flatten().copied().filter(move |&c| !self.blocks_exit(id, c))
    }

    fn unblockaded_port_at(&self, sites: &board::Sites, cell: MilitaryCell, owner: &str) -> io::Result<bool> {
        if !sites.port_at(cell) { return Ok(false); }
        let bridge = self.diplomacy_status_bridge(None);
        let mut known = false;
        for port in super::super::navy::catalogue()?.ports.values() {
            let Some(location) = port.lon_lat.and_then(|p| self.world_military_cell_at(p, 5)) else { continue };
            if !same_space(location, cell) { continue; }
            match bridge.port_for_government(&port.id, owner)?.and_then(|status| status.outbound.fully_blockaded()) {
                Some(false) => return Ok(true),
                Some(true) => known = true,
                None => {}
            }
        }
        // An unmodelled approach is not evidence of a blockade. Preserve
        // undeclared coastal access only when there is no active pressure.
        Ok(!known && !self.naval_blockade_pressure(owner))
    }

    pub(in crate::formal_bootstrap) fn resolve_army_retreat(&mut self,id:&str,winner:&str)->io::Result<()> {
        let sites=self.army_sites()?;
        let army=&self.armies.units[id];
        let enemy=&self.armies.units[winner];
        if enemy.strength==0 || !self.at_war(&army.government,&enemy.government)
            || self.army_unavailable_for_land(id) || self.army_unavailable_for_land(winner)
            || !same_space(army.cell,enemy.cell) {return Ok(());}
        let cell=sites.strategic_cell(army.point,army.cell.size_km).ok_or_else(||invalid("invalid retreat position"))?;
        if self.unblockaded_port_at(&sites, cell, &army.government)? { return Ok(()); }
        let edges = self.retreat_edges(cell);
        let exits: Vec<_> = self.exit_cells(id, &edges).collect();
        if !exits.is_empty() {
            for c in exits {
                if let Some(point)=self.land_march_point(c)? {
                    if self.land_march_connected(army.point,point)? {
                        let a=self.armies.units.get_mut(id).unwrap();
                        a.leave_post();
                        a.destination=(a.strength>0).then_some(c);
                        break;
                    }
                }
            }
            return Ok(());
        }
        // Keep the existing four distinct threatened positions rule. An
        // absent side or ambiguous T-junction is not evidence for capture.
        if !edges.iter().all(|side| side.len() == 1)
            || edges.into_iter().flatten().collect::<BTreeSet<_>>().len() != 4
        {
            return Ok(());
        }
        let owner=enemy.government.clone();
        let location=self.deployed_district(army).unwrap_or(army.district);
        let patterns=army.ordnance.pattern_issue;
        self.check_pattern_return(&owner,location,patterns)?;
        for (good,n) in &army.ordnance.equipment_milli {
            let existing=self.armies.depots.get(&owner).and_then(|m|m.get(good)).copied().unwrap_or_default();
            if *n<0 || existing.checked_add(*n-patterns.for_good(good)).is_none_or(|sum|sum>crate::formal_ledger::MAX_AMOUNT){
                return Err(invalid("captured stores exceed depot capacity"));
            }
        }
        let active=army.strength;
        let wounded=army.condition.wounded;
        let named=self.service.serving_in(id).and_then(|p|self.service.field_duty(p))
            .map(|d|d.condition).filter(|c| *c != crate::formal_service::DutyCondition::Captured);
        if active>0 {self.record_tactical_losses(id,0,active)?;}
        self.capture_named_wounded(id);
        let a=self.armies.units.get_mut(id).unwrap();
        a.condition.captured+=std::mem::take(&mut a.condition.wounded);
        a.condition.rear=0;
        if active != 0 || wounded != 0 {
            let camp = occupation::camp_entry(&mut a.condition, &a.government, &owner, location);
            camp.active += active; camp.wounded += wounded;
            if named.is_some() { camp.named_origin = named; }
        }
        a.condition.recovery_credit=0;
        a.morale=0;
        a.leave_post();
        a.destination=None;
        let equipment=std::mem::take(&mut a.ordnance.equipment_milli);
        a.ordnance.close_field_issue();
        // A transfer to a depot is not destroyed gear. No salvage callback.
        // Resolve losses first; never return certificates for matériel already lost.
        let patterns=a.ordnance.pattern_issue;
        a.ordnance.pattern_issue=Default::default();
        let depot=self.armies.depots.entry(owner.clone()).or_default();
        for (good,n) in equipment {
            let untagged=n-patterns.for_good(&good);
            if untagged>0 {*depot.entry(good).or_default()+=untagged;}
        }
        self.put_pattern_return(&owner,location,patterns);
        Ok(())
    }
}

#[cfg(test)]
mod p75_grid {
    use super::*;
    use crate::administrative::AdministrativeOpening;
    use crate::formal_bootstrap::{
        WorldBootstrap,
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder}
    };
    use serde_json::json;

    const US:&str="organization:gov_united_states_1900";
    const JP:&str="organization:gov_empire_of_japan";

    fn setup() -> (WorldBootstrap,InitialWorld) {
        let mut base=WorldBootstrap::load().unwrap();
        let registry:BTreeMap<String,u16>=serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let mut regions=vec![];
        let mut rows=vec![];
        for (admin_id,controller) in [(9671u16,US),(9544u16,JP)] {
            let name=registry.iter().find(|(_,n)| **n==admin_id).unwrap().0;
            regions.push(json!({"id":name,"admin_id":admin_id,"level":2}));
            rows.push(json!({"region_id": name, "admin_id":admin_id, "state":{
                "controlling_government_org_id":controller, "occupation":"unoccupied"}}));
        }
        let opening=AdministrativeOpening::decode(&serde_json::to_vec(&json!({
            "admin":regions,"admin_state":rows,
            "administrative_places":{"place:new_york":9671,"place:tokyo":9544}
        })).unwrap()).unwrap();
        base.set_test_administration(opening);
        let world=base.create("empire_of_japan").unwrap();
        (base,world)
    }

    #[test]
    fn p75_grid_reserves_adult_hours_and_dilutes_cohesion() {
        let (base,mut w)=setup();
        let id="army:volunteers";
        let (district,pool)=w.army_recruitment_site("place:new_york").unwrap();
        let pool=pool.to_owned();
        let size=w.population.resident_pool(&pool).unwrap();
        let hours=|w:&InitialWorld|w.population.market_household_inputs(
            &pool,size,w.clock,0,|c|w.service.cohort_serving(&pool,c),|_|None).0;
        let before=hours(&w);
        let unrest=w.war_unrest_bp(district);
        w.recruit_army(id,US,"place:new_york",200,5).unwrap();
        assert_eq!(w.war_unrest_bp(district),unrest);
        assert!(hours(&w)<before);
        let low=hours(&w);
        w.reinforce_army(US,id,200).unwrap();
        assert_eq!(w.armies()[id].condition.organization_bp,5_000);
        assert_eq!(w.armies()[id].strength,400);
        assert!(hours(&w)<low);
        assert_eq!(w.population.resident_pool(&pool),Some(size));
        assert!(w.reinforce_army(US,id,size).is_err());
        assert_eq!(w.armies()[id].strength,400);
        w.conscript_army("army:draft",US,"place:new_york",100,5).unwrap();
        assert!(w.war_unrest_bp(district)>unrest);
        assert!(w.armies()["army:draft"].condition.conscripted);
        let org=w.military_organization(&w.armies()[id].organization).unwrap();
        let parent=w.org_registry.get(org.parent().unwrap()).unwrap();
        assert!(parent.resident_faction().unwrap().discontent.get()>0);
        let restored=base.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(hours(&restored),hours(&w));
        assert_eq!(w.war_unrest_bp(district),restored.war_unrest_bp(district));
    }

    #[test]
    fn p75_grid_undelivered_cargo_is_not_ammunition_or_a_second_sale() {
        let (_,mut w)=setup();
        let id="army:waiting";
        w.recruit_army(id,US,"place:new_york",1000,5).unwrap();
        let sites=w.army_sites().unwrap();
        let unit=w.armies.units.get_mut(id).unwrap();
        unit.ordnance.equipment_milli=unit.equipment_targets();
        unit.ordnance.equipment_bp=10_000;
        unit.ordnance.maintenance_bp=10_000;
        unit.ordnance.ammunition_bp=10_000;
        let ready=unit.combat_readiness_bp();
        w.procure_army_day_with_freight(id,&sites,Some(|_,_,_,n|(0,n))).unwrap();
        assert!(w.army_delivery_delayed(id));
        let issue=&w.armies()[id].ordnance;
        assert_eq!(issue.last_demand_milli["ammunition"],issue.last_delayed_milli["ammunition"]);
        assert!(!issue.last_bought_milli.contains_key("ammunition"));
        assert!(!issue.field_stores_milli.contains_key("ammunition"));
        assert!(w.armies()[id].combat_readiness_bp()<ready);
        w.procure_army_day_with_freight(id,&sites,Some(|_,_,_,_|panic!("duplicate draw"))).unwrap();
        w.settle_army_condition(id,!w.army_delivery_delayed(id)).unwrap();
        assert_eq!(w.armies()[id].condition.shortage_days,1);
        assert!(w.armies()[id].ordnance.valid(w.clock.current_day()));
    }

    #[test]
    fn p75_grid_four_neighbors_no_port_transfers_only_remaining_goods() {
        let (base,mut w)=setup();
        let id="army:isolated";
        w.recruit_army(id,US,"place:new_york",200,25).unwrap();
        w.recruit_army("army:other",JP,"place:tokyo",200,25).unwrap();
        w.apply_diplomatic_order(DiplomaticOrder {
            id:w.next_diplomatic_order_id(),issuer:US.into(),counterparty:JP.into(),
            decision:DiplomaticAction::DeclareWar
        }).unwrap();
        let cell=MilitaryCell::at([10.1,48.1],25).unwrap();
        let place=|w:&mut InitialWorld,id:&str,cell:MilitaryCell| {
            let a=w.armies.units.get_mut(id).unwrap();
            a.point=cell.interior_point().unwrap(); a.cell=cell;
        };
        place(&mut w,id,cell);
        place(&mut w,"army:other",cell);
        for (i,next) in cell.same_band_neighbors().into_iter().enumerate(){
            let enemy=format!("army:neighbor{i}");
            w.recruit_army(&enemy,JP,"place:tokyo",20,25).unwrap();
            place(&mut w,&enemy,next.unwrap());
            if i<3 {assert!(w.exit_cells(id, &w.retreat_edges(cell)).next().is_some());}
        }
        assert!(w.exit_cells(id, &w.retreat_edges(cell)).next().is_none());
        let pool=w.armies()[id].pool.clone();
        let residents=w.population.resident_pool(&pool).unwrap();
        w.armies.units.get_mut(id).unwrap().ordnance.equipment_milli=
            [("steel".to_owned(),1000),("machinery".to_owned(),200)].into();
        w.record_tactical_losses(id,20,0).unwrap();
        let survivors=200-(residents-w.population.resident_pool(&pool).unwrap());
        let expected=w.armies()[id].ordnance.equipment_milli.clone();
        assert!(w.armies()[id].condition.wounded>0);
        assert!(expected["steel"]<1000);
        w.resolve_army_retreat(id,"army:other").unwrap();
        assert_eq!(w.armies()[id].strength,0);
        assert_eq!(w.armies()[id].condition.captured,survivors);
        assert_eq!(w.armies()[id].condition.wounded,0);
        assert_eq!(w.military_depot(JP),Some(&expected));
        assert!(w.armies()[id].ordnance.equipment_milli.is_empty());
        assert!(w.recent_tactical_losses().last().unwrap().equipment_removed_milli.is_empty());
        w.resolve_army_retreat(id,"army:other").unwrap();
        assert_eq!(w.military_depot(JP),Some(&expected));
        w.validate_armies().unwrap();
        let restored=base.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.armies()[id].condition.captured,survivors);
        assert_eq!(restored.military_depot(JP),Some(&expected));
    }

    #[test]
    fn p75_grid_structured_contacts_roundtrip_and_reject_duplicate_keys() {
        #[derive(Serialize,Deserialize)]
        struct Pairs(#[serde(with="contacts")] BTreeMap<MilitaryCell,Contact>);
        let mut map=BTreeMap::new();
        for index in 0..2 {
            let side=|team| ArmySide{id:format!("army:{team}_{index}"),members:20,slots:0};
            let cell=MilitaryCell::at([12.1+index as f64,37.6],25).unwrap();
            map.insert(cell,Contact{battle_id:0,attacker:side("one"),defender:Some(side("two"))});
        }
        let bytes=serde_json::to_vec(&Pairs(map)).unwrap();
        let loaded:Pairs=serde_json::from_slice(&bytes).unwrap();
        assert_eq!(loaded.0.len(),2);
        assert_eq!(serde_json::to_vec(&loaded).unwrap(),bytes);
        let mut damaged:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
        damaged[1]=damaged[0].clone();
        assert!(serde_json::from_value::<Pairs>(damaged).is_err());
    }
}
