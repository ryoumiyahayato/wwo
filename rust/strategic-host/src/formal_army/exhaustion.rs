use super::*;
use crate::{
    formal_ledger::MAX_AMOUNT,
    formal_population::ethos::{Bp, SocialTraitAxis},
};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct WarExhaustion {
    pub war_exhaustion: u16,
    pub days_at_war: u64,
    pub deaths: u64,
    pub demobilized: u64,
    pub daily_spending: i64,
    pub(super) pending_deaths: u64,
    pub(super) fiscal_pressure: bool,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DistrictWarEffects {
    pub war_exhaustion: u16,
    pub unrest_bp: u16,
    #[serde(default)]
    pub draft_pressure_bp: u16,
    pub antiwar_bp: u16,
    pub radicalization_bp: u16,
    pub(super) pending_deaths: u64,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct WarBook {
    pub countries: BTreeMap<String, WarExhaustion>,
    pub districts: BTreeMap<AdminId, DistrictWarEffects>,
    last_day: Option<i64>,
}
impl InitialWorld {
    /// Personal military roll and government demographic stock refer to the
    /// same wounded officer. No anonymous cohort is credited on release.
    pub(in crate::formal_bootstrap) fn release_wounded_commander(&mut self,id:&str)->io::Result<()> {
        let army=self.armies.units.get(id).ok_or_else(||invalid("所部不在册"))?;
        let government=army.government.clone();
        let wounded=army.condition.wounded.checked_sub(1).ok_or_else(||invalid("伤兵名册不符"))?;
        let retired=army.ordnance.demobilized.checked_add(1).ok_or_else(||invalid("退役人数超限"))?;
        let total=self.armies.war.countries.get(&government).map_or(0,|s|s.demobilized)
            .checked_add(1).ok_or_else(||invalid("退役总数超限"))?;
        let army=self.armies.units.get_mut(id).unwrap();
        self.org_registry.discharge_commander(&army.organization, &self.player, self.clock.current_day());
        army.condition.wounded=wounded;
        army.condition.rear=army.condition.rear.min(wounded);
        army.ordnance.demobilized=retired;
        if army.strength==0 && wounded==0{
            army.ordnance.close_field_issue(); army.ordnance.peacetime=true;
            self.armies.pending.retain(|key|key!=id);
        }
        self.armies.war.countries.entry(government).or_default().demobilized=total;
        self.administrative_market_book=None;
        Ok(())
    }
    pub fn demobilize_player_army(&mut self, id: &str, proportion_bp: u16) -> io::Result<u64> {
        let owner = self.armies().get(id).map(|army| army.government.clone())
            .ok_or_else(|| invalid("军团已不存在"))?;
        if !self.player_commands_government(&owner) {
            return Err(invalid("没有该军团的指挥权限"));
        }
        self.demobilize_army(&owner, id, proportion_bp)
    }

    pub fn war_exhaustion(&self, owner: &str) -> Option<&WarExhaustion> { self.armies.war.countries.get(owner) }
    pub fn district_war_effects(&self, district: AdminId) -> Option<&DistrictWarEffects> { self.armies.war.districts.get(&district) }
    pub fn military_depot(&self, owner: &str) -> Option<&BTreeMap<String,i64>> { self.armies.depots.get(owner) }
    pub(crate) fn war_unrest_bp(&self, district: AdminId) -> u16 {
        self.district_war_effects(district).map_or(0, |w| w.unrest_bp.saturating_add(w.draft_pressure_bp))
            .saturating_add(self.occupation_service_shortfall(district)).min(10_000)
    }
    pub fn recruitment_response_bp(&self, owner: &str, district: AdminId) -> u16 {
        let country = self.war_exhaustion(owner).map_or(0, |w| w.war_exhaustion);
        let weariness = self.district_war_effects(district).map_or(0, |w| w.war_exhaustion);
        let willingness = self.district_ethos_profile(district)
            .map_or(Bp::NEUTRAL, |profile| profile.axis(SocialTraitAxis::CivicMobilization));
        // Ethos affects willingness to volunteer, not the number of residents.
        let social = 10_000 + (i32::from(willingness.get()) - i32::from(Bp::NEUTRAL.get())) / 2;
        let response = 10_000 - i32::from(country.max(weariness)) * 3 / 4;
        (response * social / 10_000).min(10_000) as u16
    }
    /// Release survivors from their original service/cohort reservations. They
    /// already belong to Population: adding them again would duplicate residents.
    pub fn demobilize_army(&mut self, owner: &str, id: &str, proportion_bp: u16) -> io::Result<u64> {
        let a = self.armies.units.get(id).filter(|a| a.government == owner && self.home_commands_army(a))
            .ok_or_else(|| invalid("organization does not command this army"))?;
        if proportion_bp == 0 || proportion_bp > 10_000 || self.armies.engaged(id) || self.army_unavailable_for_land(id) || self.political_successor(owner).is_some() {
            return Err(invalid("invalid demobilization or army is still engaged"));
        }
        let part = |n: u64| (u128::from(n) * u128::from(proportion_bp) / 10_000) as u64;
        let active = part(a.strength);
        let wounded = part(a.condition.wounded);
        let released = active + wounded;
        if released == 0 {
            return Err(invalid("demobilization must release at least one living service member"));
        }
        let pool = a.pool.clone();
        let target = ServiceTarget::Strategic(id.into());
        let assignments: Vec<_> = self.service.assigned_cohorts(&pool, &target).map(|(c,n)| (c.clone(),n)).collect();
        // A named servicemember occupies one slot in strength/wounded but not
        // in the anonymous cohorts. Captured personnel stay reserved until release.
        let named = self.service.serving_in(id).filter(|p| self.service.field_duty(p).is_some_and(|d| match d.condition {
            crate::formal_service::DutyCondition::Active => active != 0 && active == a.strength,
            crate::formal_service::DutyCondition::Wounded => wounded != 0 && wounded == a.condition.wounded,
            crate::formal_service::DutyCondition::Captured => false,
        })).map(str::to_owned);
        let ordinary = released - u64::from(named.is_some());
        if assignments.iter().map(|(_,n)| u128::from(*n)).sum::<u128>() < u128::from(ordinary) {
            return Err(invalid("demobilization exceeds living service members"));
        }
        // Check storage bounds before touching service, preserving atomic failure.
        let equipment: Vec<_> = a.ordnance.equipment_milli.iter().map(|(g,n)|
            (g.clone(), (i128::from(*n) * i128::from(proportion_bp) / 10_000) as i64)).collect();
        let location=self.deployed_district(a).unwrap_or(a.district);
        let patterns=a.ordnance.pattern_issue.released(&a.ordnance.equipment_milli,&equipment);
        self.check_pattern_return(owner,location,patterns)?;
        for (good,n) in &equipment {
            let stored = self.armies.depots.get(owner).and_then(|d| d.get(good)).copied().unwrap_or(0);
            if *n - patterns.for_good(good) > MAX_AMOUNT - stored { return Err(invalid("military depot capacity exceeded")); }
        }
        let mut remaining = ordinary;
        for (cohort, assigned) in assignments {
            let n = assigned.min(remaining);
            if n > 0 { self.service.release_cohort(&pool, &cohort, &target, n)?; remaining -= n; }
        }
        if let Some(person) = named {
            self.org_registry.discharge_commander(&a.organization, &person, self.clock.current_day());
            self.service.release_named(&person);
        }
        let army = self.armies.units.get_mut(id).unwrap();
        army.strength -= active;
        army.condition.wounded -= wounded;
        army.condition.rear=army.condition.rear.min(army.condition.wounded);
        army.resize_composition();
        army.destination = None;
        // Releasing part of a formation does not stand down those still serving.
        if army.strength == 0 && army.condition.wounded == 0 {
            army.ordnance.close_field_issue();
            army.ordnance.peacetime = true;
        }
        army.ordnance.demobilized = army.ordnance.demobilized.saturating_add(released);
        for (good,n) in equipment {
            *army.ordnance.equipment_milli.get_mut(&good).unwrap() -= n;
            let untagged=n-patterns.for_good(&good);
            if untagged>0 {*self.armies.depots.entry(owner.into()).or_default().entry(good).or_default() += untagged;}
        }
        army.ordnance.pattern_issue.retain(&army.ordnance.equipment_milli);
        self.put_pattern_return(owner,location,patterns);
        self.armies.pending.retain(|key| key != id);
        let state = self.armies.war.countries.entry(owner.into()).or_default();
        state.demobilized = state.demobilized.saturating_add(released);
        self.administrative_market_book = None;
        Ok(released)
    }
    pub fn mobilize_army(&mut self, owner: &str, id: &str) -> io::Result<()> {
        if self.political_successor(owner).is_some() { return Err(invalid("former government cannot mobilize an army")); }
        if self.army_unavailable_for_land(id) { return Err(invalid("army is embarked or detained")); }
        let army = self.armies.units.get(id).filter(|a| a.government == owner && a.strength > 0
            && self.home_commands_army(a))
            .ok_or_else(|| invalid("organization does not command a living army"))?;
        if self.active_opponent(owner).is_some() {
            let d=self.deployed_district(army).ok_or_else(||invalid("驻地不明，暂缓动员"))?;
            if army.equipment_targets().iter().any(|(g,n)|g!="small_arms" &&
                army.ordnance.equipment_milli.get(g).copied().unwrap_or(0)<*n) {
                return Err(invalid("装备未齐，暂缓动员"))
            }
            let issue=self.reinforce_issue(id,d,0)?;
            if let Some(issue)=issue {self.issue_muster_stock(owner,d,id,issue);}
            self.rearm_present_unit(id);
        }
        self.armies.units.get_mut(id).unwrap().ordnance.peacetime = false;
        Ok(())
    }
    pub fn disband_army(&mut self, owner: &str, id: &str) -> io::Result<u64> {
        // Keep the zero-strength historical record referenced by battle history.
        if self.armies.units.get(id).is_some_and(|a| a.government == owner && a.strength == 0
            && a.condition.wounded == 0 && self.home_commands_army(a))
            && !self.armies.engaged(id) && !self.army_unavailable_for_land(id) && self.political_successor(owner).is_none() {
            return Ok(0);
        }
        self.demobilize_army(owner, id, 10_000)
    }
    pub(super) fn country_can_stand_down(&self, government: &str) -> bool {
        !self.government_roster().any(|g| self.bilateral_relation(government, &g.identity.id)
            .is_some_and(|r| r.conflict != Conflict::Peace))
    }
    pub(in crate::formal_bootstrap) fn demobilize_after_peace(&mut self, parties: &[String; 2]) -> io::Result<()> {
        let ids: Vec<_> = self.armies.units.iter().filter(|(id,a)| (a.strength > 0 || a.condition.wounded > 0)
            && !self.army_unavailable_for_land(id) && parties.contains(&a.government) && self.home_commands_army(a)
            && self.country_can_stand_down(&a.government)).map(|(id,a)| (id.clone(),a.government.clone())).collect();
        for (id,owner) in ids { self.demobilize_army(&owner,&id,10_000)?; }
        Ok(())
    }
    // Use the same effective inbound approaches which keep market manifests
    // out of blocked lanes. Exhaustion is a consequence of a local closing
    // basket shortfall, not a second price or stock adjustment.
    fn civilian_blockade_stress(&self) -> io::Result<BTreeMap<String, BTreeMap<AdminId, u16>>> {
        let network = self.transport();
        if !network.has_naval_restrictions() { return Ok(BTreeMap::new()); }
        let Some(markets) = self.administrative_market_book() else { return Ok(BTreeMap::new()); };
        let bridge = self.diplomacy_status_bridge(None);
        let ports = super::super::navy::catalogue()?;
        let mut stress = BTreeMap::<String, BTreeMap<AdminId, u16>>::new();
        for port in ports.ports.values() {
            let station = if port.transport_node_id.is_empty() {
                format!("place:{}", port.id)
            } else { port.transport_node_id.clone() };
            let Some(district) = self.administrative_opening.station_district(network, &station) else {
                continue;
            };
            let Some(owner) = self.administration().get(district)
                .filter(|state| !state.contested)
                .and_then(|state| state.controlling_government_org_id.as_deref()) else { continue; };
            if self.active_opponent(owner).is_none() || !network.has_sea_blockade(owner) {
                continue;
            }
            let Some(status) = bridge.port_for_government(&port.id, owner)? else { continue; };
            let blocked = status.inbound.blockaded;
            if blocked == 0 { continue; }
            let Some((center, _)) = markets.districts.get(&district) else { continue; };
            let Some(market) = self.macro_economy.local.get(center).filter(|m| m.residents_served > 0.) else {
                continue;
            };
            let (cover, cost_bp) = self.macro_economy.crisis_food_metrics(center);
            let food_gap = ((1. - market.nutrition).clamp(0., 1.) * 10_000.).round() as u32;
            let near_empty = ((1. - cover).clamp(0., 1.) * 10_000.).round() as u32;
            let premium = cost_bp.saturating_sub(10_000).min(10_000);
            let need = food_gap.max(near_empty.min(premium));
            if need == 0 { continue; }
            let share = 10_000 * blocked as u128 / (blocked + status.inbound.unblockaded) as u128;
            let pressure = (u128::from(need) * share * 30 / 100_000_000) as u16;
            if pressure > 0 {
                let row = stress.entry(owner.into()).or_default().entry(district).or_default();
                *row = (*row).max(pressure);
            }
        }
        Ok(stress)
    }

    // Allocate the daily effect to the households that actually inhabit the
    // exposed districts. A pool split across districts is not nudged twice.
    pub(super) fn settle_exposed_ethos(&mut self, exposure: &BTreeMap<AdminId, u16>, axis: SocialTraitAxis, direction: i16) {
        if exposure.is_empty() { return; }
        let Some(markets) = self.administrative_market_book() else { return; };
        let pulses: Vec<_> = markets.pool_markets.iter().filter_map(|(pool, center)| {
            let total = self.population.resident_pool(pool).filter(|n| *n > 0)?;
            let portions = markets.district_resident_portions(
                pool, center, total, self.population.named_in_pool(pool),
            );
            let weighted = portions.iter().filter_map(|(district, count)| {
                Some(u128::from(*count) * u128::from(*exposure.get(district)?))
            }).sum::<u128>();
            let pulse = (weighted / u128::from(total)).min(30) as i16;
            (pulse > 0).then(|| (pool.clone(), pulse))
        }).collect();
        for (pool, pulse) in pulses {
            self.population.nudge_ethos_axis(&pool, axis, direction * pulse);
        }
    }

    pub(super) fn settle_war_exhaustion(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.armies.war.last_day == Some(day) { return Ok(()); }
        let civilian = self.civilian_blockade_stress()?;
        let mut exposure = BTreeMap::new();
        let mut owners: BTreeSet<_> = self.armies.war.countries.keys().cloned().collect();
        owners.extend(civilian.keys().cloned());
        // Actual command counts toward the field strength. Earlier purchases
        // still burden the treasury which paid them even after a separation.
        let mut commanded = BTreeMap::<&str, Vec<&StrategicArmy>>::new();
        let mut paid = BTreeMap::<&str, i64>::new();
        for army in self.armies.units.values() {
            owners.insert(army.government.clone());
            if self.home_commands_army(army) {
                commanded.entry(&army.government).or_default().push(army);
            }
            if army.ordnance.last_day == Some(day) {
                let n = paid.entry(&army.government).or_default();
                *n = n.saturating_add(army.ordnance.last_spending).min(MAX_AMOUNT);
            }
        }
        owners.extend(self.diplomatic_owners().map(str::to_owned));
        // Previously affected districts recover even after the front moves away.
        let mut district_inputs: BTreeMap<AdminId, (bool, u16, u16, bool, u16)> = self.armies.war.districts.keys()
            .map(|district| (*district, (false, 0, 0, false, 0))).collect();
        for owner in owners {
            let war = self.active_opponent(&owner).is_some();
            let units = commanded.get(owner.as_str()).map_or(&[][..], Vec::as_slice);
            let soldiers = units.iter().map(|a| u128::from(a.strength)).sum::<u128>();
            let port_stress = civilian.get(&owner);
            let national_stress = port_stress.and_then(|ports| ports.values().max()).copied().unwrap_or_default();
            let short = units.iter().any(|a| a.strength > 0
                && (a.supply == ArmySupply::CutOff || a.ordnance.ammunition_bp < 5000
                    || a.ordnance.equipment_bp < 5000 || a.ordnance.maintenance_bp < 5000));
            let spending = paid.get(owner.as_str()).copied().unwrap_or(0);
            let state = self.armies.war.countries.entry(owner.clone()).or_default();
            state.daily_spending = spending;
            let cash = self.ledger.default_account(&owner).map_or(0, |a| a.available);
            // Many individually small purchases can still exhaust the national budget.
            state.fiscal_pressure |= spending > 0
                && i128::from(spending) * 10 >= i128::from(cash) + i128::from(spending);
            let loss = (u128::from(state.pending_deaths) * 2000 / (soldiers + u128::from(state.pending_deaths)).max(1)).min(500) as u16;
            // Daily scenario calibration: duration + bereavement + shortages + fiscal strain.
            if war {
                state.days_at_war = state.days_at_war.saturating_add(1);
                state.war_exhaustion = state.war_exhaustion.saturating_add(15 + loss + national_stress + if short {35} else {0}
                    + if state.fiscal_pressure {30} else {0}).min(10_000);
            } else { state.war_exhaustion = state.war_exhaustion.saturating_sub(80); }
            state.pending_deaths = 0;
            state.fiscal_pressure = false;
            // Recruitment homes and fighting districts bear the concentrated cost.
            let mut districts: BTreeSet<_> = units.iter().flat_map(|a|
                [Some(a.district), (a.strength > 0 || a.condition.wounded > 0).then(|| self.administrative_opening.district_at(a.point)).flatten()]
                    .into_iter().flatten()).collect();
            districts.extend(port_stress.into_iter().flat_map(|p| p.keys().copied()));
            let national = state.war_exhaustion;
            for district in districts {
                let entry = district_inputs.entry(district).or_default();
                entry.0 |= war; entry.1 = entry.1.max(national); entry.2 = entry.2.saturating_add(loss); entry.3 |= short;
                if let Some(pressure) = port_stress.and_then(|p| p.get(&district)).copied() {
                    entry.4 = entry.4.max(pressure);
                    exposure.insert(district, pressure);
                }
            }
        }
        for (district, (war, national, loss, short, port_stress)) in district_inputs {
            let effects = self.armies.war.districts.entry(district).or_default();
            let local_loss = effects.pending_deaths.min(100) as u16;
            effects.war_exhaustion = if war { effects.war_exhaustion.saturating_add(15 + loss.min(1000) + local_loss + port_stress + if short {35} else {0}).max(national).min(10_000) }
                else { effects.war_exhaustion.saturating_sub(80) };
            effects.pending_deaths = 0;
            effects.unrest_bp = effects.war_exhaustion.saturating_sub(3000);
            effects.draft_pressure_bp = effects.draft_pressure_bp.saturating_sub(1);
            effects.antiwar_bp = effects.war_exhaustion / 2;
            effects.radicalization_bp = effects.war_exhaustion.saturating_sub(5000) / 2;
        }
        self.settle_exposed_ethos(&exposure, SocialTraitAxis::CivicMobilization, -1);
        self.armies.war.last_day = Some(day);
        Ok(())
    }
    pub(super) fn validate_war_state(&self) -> io::Result<()> {
        let valid = self.valid_local_arsenals() && self.armies.war.last_day.is_none_or(|d| (0..=self.clock.current_day()).contains(&d))
            && self.armies.war.countries.iter().all(|(o,s)| self.political_organization(o).is_some()
                && s.war_exhaustion <= 10_000 && (0..=MAX_AMOUNT).contains(&s.daily_spending))
            && self.armies.war.districts.iter().all(|(d,s)| self.administration().get(*d).is_some()
                && s.war_exhaustion <= 10_000 && s.draft_pressure_bp <= 10_000 && s.unrest_bp == s.war_exhaustion.saturating_sub(3000)
                && s.antiwar_bp == s.war_exhaustion / 2 && s.radicalization_bp == s.war_exhaustion.saturating_sub(5000) / 2)
            && self.armies.depots.iter().all(|(o,goods)| self.political_organization(o).is_some()
                && goods.iter().all(|(g,n)| ["small_arms","steel","machinery"].contains(&g.as_str()) && (0..=MAX_AMOUNT).contains(n)));
        if valid { Ok(()) } else { Err(invalid("invalid saved military stores or war effects")) }
    }
}
