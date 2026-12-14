use super::*;

const FULL: u16 = 10_000;

/// Game-day fatigue, convalescents still on the service roll, and fractional game units.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArmyCondition {
    pub organization_bp: u16,
    pub shortage_days: u16,
    pub wounded: u64,
    /// Still living and reserved on the service roll, unavailable for recovery.
    #[serde(default)]
    pub captured: u64,
    march_credit: u16,
    attrition_credit: u16,
    wound_credit: u16,
    recovery_credit: u16,
}

impl Default for ArmyCondition {
    fn default() -> Self {
        Self {
            organization_bp: FULL,
            shortage_days: 0,
            wounded: 0,
            captured: 0,
            march_credit: 0,
            attrition_credit: 0,
            wound_credit: 0,
            recovery_credit: 0,
        }
    }
}

/// Carry sub-person (or sub-metre) amounts across game days and native saves.
fn accrue(count: u64, rate: u64, credit: &mut u16) -> u64 {
    let amount = u128::from(count) * u128::from(rate) + u128::from(*credit);
    *credit = (amount % u128::from(FULL)) as u16;
    (amount / u128::from(FULL)) as u64
}

impl ArmyCondition {
    pub(in crate::formal_bootstrap) fn battle_wounds(
        casualties: u64, (rate, mut credit): (u64, u16),
    ) -> (u64, u16) {
        (accrue(casualties, rate, &mut credit), credit)
    }

    pub(super) fn valid(&self) -> bool {
        self.organization_bp <= FULL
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
        cohesion * (1_000 + 9 * equipment.min(ammunition).min(maintenance) / 10) / 10_000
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
        if supplied {
            army.supply = ArmySupply::Connected;
            state.shortage_days = state.shortage_days.saturating_sub(1);
            state.organization_bp = (u64::from(state.organization_bp) + 500 + communications / 20)
                .min(u64::from(FULL)) as u16;
            army.morale = army.morale.saturating_add(3).min(100);
            if !engaged && state.wounded > 0 {
                let rate = (1_000 + medical / 10).min(u64::from(FULL));
                let recovered = accrue(state.wounded, rate, &mut state.recovery_credit);
                state.wounded -= recovered;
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

    fn resize_contact_after_attrition(&mut self, id: &str) {
        let strength = self.armies.units[id].strength;
        let contact = self.armies.contact.as_mut().expect("engaged army");
        let (team, side) = if contact.attacker.id == id {
            (LandTeam::Friendly, &mut contact.attacker)
        } else {
            (
                LandTeam::Opposing,
                contact.defender.as_mut().expect("engaged defender"),
            )
        };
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
        let (wounded, credit) = ArmyCondition::battle_wounds(casualties, self.battle_wound_terms(id));
        self.record_army_deaths(id, casualties - wounded)?;
        let army = self.armies.units.get_mut(id).unwrap();
        army.strength -= wounded + captured;
        army.condition.wounded += wounded;
        army.condition.captured += captured;
        army.condition.wound_credit = credit;
        army.resize_composition();
        if casualties > 0 || captured > 0 {
            let equipment_removed_milli = equipment_before.into_iter().filter_map(|(id, before)| {
                let after = army.ordnance.equipment_milli.get(&id).copied().unwrap_or(0);
                (before > after).then(|| (id, before - after))
            }).collect();
            let event = TacticalLoss {
                minute: self.clock.snapshot().total_minutes,
                unit: army.organization.clone(),
                district: army.district,
                cell: army.cell,
                initial_strength,
                killed: casualties - wounded,
                wounded, captured, equipment_removed_milli,
            };
            self.armies.on_tactical_loss(event);
        }
        Ok(())
    }

    pub(super) fn record_army_deaths(&mut self, id: &str, mut deaths: u64) -> io::Result<()> {
        if deaths == 0 {
            return Ok(());
        }
        let army = self.armies.units.get_mut(id).unwrap();
        let initial_strength = army.strength;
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
        let country = self.armies.war.countries.entry(army.government.clone()).or_default();
        country.deaths = country.deaths.saturating_add(lost);
        country.pending_deaths = country.pending_deaths.saturating_add(lost);
        let district = self.armies.war.districts.entry(army.district).or_default();
        district.pending_deaths = district.pending_deaths.saturating_add(lost);
        if army.strength == 0 {
            army.destination = None;
            army.morale = 0;
        }
        Ok(())
    }
}
