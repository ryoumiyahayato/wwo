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
    pub fn labeled_strengths(self) -> [(&'static str, u64); 4] {
        let Self { infantry, cavalry, artillery, armor } = self;
        [("步兵", infantry), ("骑兵", cavalry), ("炮兵", artillery), ("装甲兵", armor)]
    }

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
    /// Reorganize existing personnel. Equipment must still be bought with treasury cash.
    pub fn set_army_composition(&mut self, owner: &str, id: &str, composition: ArmyComposition) -> io::Result<()> {
        let army = self.armies.units.get(id).filter(|a| a.organization == owner)
            .ok_or_else(|| invalid("organization does not command this army"))?;
        if self.political_successor(owner).is_some() || self.armies.engaged(id)
            || composition.total() != Some(army.strength) || composition.armor > 0 && !self.armor_available(owner) {
            return Err(invalid("invalid composition, active battle or locked armor technology"));
        }
        let army = self.armies.units.get_mut(id).unwrap();
        army.composition = Some(composition);
        army.ordnance.ammunition_bp = 0;
        army.ordnance.maintenance_bp = 0;
        army.ordnance.equipment_bp = army.equipment_coverage();
        Ok(())
    }
}
