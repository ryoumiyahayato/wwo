//! Formation shares are personnel, not vehicle counts. Balance coefficients are
//! explicit game assumptions for 1900–1925, not historical equipment statistics.
use super::*;
use crate::land_battle::LandCombatModifiers;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArmyComposition {
    pub infantry: u64,
    pub cavalry: u64,
    pub artillery: u64,
    pub armor: u64,
}
impl ArmyComposition {
    pub fn total(self) -> Option<u64> {
        self.infantry.checked_add(self.cavalry)?.checked_add(self.artillery)?.checked_add(self.armor)
    }
    pub fn infantry(strength: u64) -> Self { Self { infantry: strength, ..Self::default() } }
    // Largest-remainder apportionment preserves the authoritative living strength.
    pub(super) fn resized(self, strength: u64) -> Self {
        let total = self.total().unwrap_or(0);
        if total == 0 { return Self::infantry(strength); }
        let counts = [self.infantry, self.cavalry, self.artillery, self.armor];
        let mut result = counts.map(|n| (u128::from(n) * u128::from(strength) / u128::from(total)) as u64);
        let mut order = [0, 1, 2, 3];
        order.sort_by_key(|&i| (std::cmp::Reverse(u128::from(counts[i]) * u128::from(strength) % u128::from(total)), i));
        let rest = strength - result.iter().sum::<u64>();
        for i in order.into_iter().take(rest as usize) { result[i] += 1; }
        Self { infantry: result[0], cavalry: result[1], artillery: result[2], armor: result[3] }
    }
    fn share(self, n: u64) -> u64 { (u128::from(n) * 10_000 / u128::from(self.total().unwrap_or(0).max(1))) as u64 }
    pub(crate) fn modifiers(self, rail: bool) -> LandCombatModifiers {
        LandCombatModifiers { cavalry: self.share(self.cavalry), artillery: self.share(self.artillery),
            armor: self.share(self.armor), rail, ..Default::default() }
    }
}
impl StrategicArmy {
    pub fn effective_composition(&self) -> ArmyComposition {
        self.composition.unwrap_or_else(|| ArmyComposition::infantry(self.strength))
    }
    /// The tactical roster has no branch assignment for individual members
    /// of mixed units. Only a complete, homogeneous roster proves the identity.
    pub(super) fn exclusively_artillery(&self) -> bool {
        self.strength != 0 && self.composition.is_some_and(|c| {
            c.total() == Some(self.strength) && c.artillery == self.strength
        })
    }

    /// Read eligibility at deployment, not on impact: the formation or its
    /// daily issue can change before an already reported event settles.
    pub(super) fn deploys_artillery(&self, day: i64) -> bool {
        self.exclusively_artillery()
            && self.ordnance.last_day == Some(day)
            && self.ordnance.ammunition_bp > 0
            && self.ordnance.field_stores_milli.get("ammunition").is_some_and(|n| *n > 0)
            && self.equipment_coverage() == 10_000
    }

    pub(super) fn resize_composition(&mut self) {
        if let Some(c) = self.composition { self.composition = Some(c.resized(self.strength)); }
    }
    pub(crate) fn formation_modifiers(&self) -> LandCombatModifiers {
        let mut result = self.effective_composition().modifiers(self.ordnance.rail_supported);
        result.readiness = self.combat_readiness_bp();
        result.mobility_readiness = 10_000 - (result.armor + result.artillery)
            * (10_000 - u64::from(self.ordnance.maintenance_bp)) / 10_000 * 3 / 4;
        result
    }
}
impl InitialWorld {
    pub fn armor_available(&self, owner: &str) -> bool {
        self.clock.current_date().year >= 1916 && ["ironworks", "machine_tools", "internal_combustion"]
            .into_iter().all(|id| self.technology_unlocked(owner, id) == Some(true))
    }
    pub fn army_specialist_limit(&self, id: &str) -> Option<u64> {
        let army = self.armies.units.get(id)?;
        let skills = self.population.service_skills(&army.pool,self.clock)?;
        let already = self.armies.units.iter()
            .filter(|(other,a)| other.as_str() != id && a.pool == army.pool)
            .map(|(_,a)| {let c=a.effective_composition(); c.artillery.saturating_add(c.armor)})
            .fold(0u64,u64::saturating_add);
        Some(skills.maximum(army.strength,already))
    }

    /// Reorganize existing personnel. Equipment must still be bought with treasury cash.
    pub fn set_army_composition(&mut self, owner: &str, id: &str, composition: ArmyComposition) -> io::Result<()> {
        let army = self.armies.units.get(id).filter(|a| a.government == owner)
            .ok_or_else(|| invalid("organization does not command this army"))?;
        if self.political_successor(owner).is_some() || self.armies.engaged(id) || self.army_unavailable_for_land(id)
            || composition.total() != Some(army.strength) || composition.armor > 0 && !self.armor_available(owner) {
            return Err(invalid("invalid composition, active battle or locked armor technology"));
        }
        if composition.artillery.saturating_add(composition.armor) > self.army_specialist_limit(id).unwrap_or(0) {
            return Err(invalid("deployment exceeds the recruiting pool's literacy or skilled workforce"));
        }
        let army = self.armies.units.get_mut(id).unwrap();
        army.composition = Some(composition);
        army.ordnance.ammunition_bp = 0;
        army.ordnance.maintenance_bp = 0;
        army.ordnance.equipment_bp = army.equipment_coverage();
        Ok(())
    }
}

impl InitialWorld {
    /// The existing citizen roster and migration reservations remain authoritative.
    /// New untrained replacements dilute current cohesion rather than granting
    /// the full formation's expertise to a fresh intake.
    pub fn reinforce_army(&mut self, owner:&str, id:&str, members:u64) -> io::Result<()> {
        let a = self.armies.units.get(id).ok_or_else(||invalid("unknown reinforcement target"))?;
        if !self.can_order_army_march(owner,id) || a.destination.is_some() ||
            self.deployed_district(a) != Some(a.district) || members == 0 ||
            self.administration().get(a.district).is_none_or(|state| state.contested ||
                state.controlling_government_org_id.as_deref() != Some(owner) ||
                state.occupation != crate::administrative::Occupation::Unoccupied) {
            return Err(invalid("reinforcements require a controlled home district"));
        }
        let combined = a.strength.checked_add(members).ok_or_else(||invalid("reinforcement overflow"))?;
        let cohesion = (u128::from(a.condition.organization_bp) * u128::from(a.strength)
            / u128::from(combined)) as u16;
        let mut roster = a.effective_composition();
        roster.infantry += members;
        let mut needed = members;
        let mut assignments = vec![];
        for (cohort,definition,n) in self.population.cohorts_in(&a.pool) {
            if !definition.age_bounds(self.clock).is_some_and(|(min,max)| min >= 18 && max <= 64) { continue; }
            let reserved = self.migration_reserved_cohort(&a.pool,Some(cohort));
            let free = self.service.civilian_available(&self.population,&a.pool,cohort,n,reserved)?;
            let response = (u128::from(n) * u128::from(self.recruitment_response_bp(owner,a.district)) / 10_000) as u64;
            let take = needed.min(free).min(response.saturating_sub(n-free));
            if take > 0 { assignments.push((cohort.clone(),take,reserved)); needed -= take; }
            if needed == 0 { break; }
        }
        if needed != 0 { return Err(invalid("reinforcement exceeds available adult residents")); }
        let target = ServiceTarget::Strategic(id.into());
        for (cohort,take,reserved) in assignments {
            self.service.enlist_cohort(&self.population, &a.pool, &cohort, target.clone(),take,reserved,true)?;
        }
        let army = self.armies.units.get_mut(id).unwrap();
        army.strength = combined;
        army.composition = Some(roster);
        army.condition.organization_bp = cohesion;
        army.ordnance.equipment_bp = army.equipment_coverage();
        if army.condition.conscripted { self.register_draft_pressure(id,members); }
        self.administrative_market_book = None;
        Ok(())
    }

    pub fn conscript_army(&mut self, id:&str, owner:&str, place:&str, members:u64, size_km:u8) -> io::Result<()> {
        self.recruit_army(id,owner,place,members,size_km)?;
        self.armies.units.get_mut(id).unwrap().condition.conscripted = true;
        self.register_draft_pressure(id,members);
        Ok(())
    }

    fn register_draft_pressure(&mut self, id:&str, members:u64) {
        let a = &self.armies.units[id];
        let district = a.district;
        let residents = self.population.resident_pool(&a.pool).unwrap_or(0).max(1);
        let burden = (u128::from(members)*10_000).div_ceil(u128::from(residents)).min(10_000) as u16;
        let effects = self.armies.war.districts.entry(district).or_default();
        effects.draft_pressure_bp = effects.draft_pressure_bp.saturating_add(burden).min(10_000);
        let parent = self.armies.military_organizations.get(&a.organization).ok()
            .and_then(|org|org.parent()).cloned();
        if let Some(parent) = parent {
            if let Ok(org) = self.armies.military_organizations.get(&parent) {
                if let Some(residents) = org.resident_faction() {
                    let pressure = (u16::from(residents.discontent.get()) + burden.div_ceil(100)).min(100) as u8;
                    self.armies.military_organizations.set_discontent(&parent,0,
                        crate::org_core::Percent::new(pressure).expect("bounded resident discontent"))
                        .expect("live military parent has a resident faction");
                }
            }
        }
        self.refresh_administrative_markets();
    }
}
