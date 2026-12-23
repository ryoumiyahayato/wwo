//! Character traits rank available decisions; they never change goods, work or cash.
use super::{ActionCoeff4, PreferenceVec4, traits};
use crate::formal_population::ethos::CivicClimate;
use crate::negotiation_balance::ChipSensitivity;

#[derive(Clone, Copy, Default)]
pub(crate) struct DecisionProfile {
    preferences: PreferenceVec4,
    actions: ActionCoeff4,
    climate: CivicClimate,
    has_personal_traits: bool,
}

impl DecisionProfile {
    pub(crate) fn from_tags(tags: &[String], climate: CivicClimate, has_personal_traits: bool) -> Self {
        Self { preferences: traits::aggregate_preferences(tags),
            actions: traits::aggregate_action_coeffs(tags), climate, has_personal_traits }
    }

    pub(crate) fn sensitivity(self, context: ChipSensitivity) -> ChipSensitivity {
        // An institutional role can set a policy agenda. It is not evidence
        // of an individual's bargaining tastes or a substitute for one.
        if !self.has_personal_traits { return context; }
        let weight = |value, preference| (i32::from(value) + i32::from(preference) - 100)
            .clamp(20, 250) as u16;
        ChipSensitivity {
            material: weight(context.material, self.preferences.material),
            power_promissory: weight(context.power_promissory, self.preferences.power),
            ideology_resonance: weight(context.ideology_resonance, self.preferences.ideology),
            leverage_threat: weight(context.leverage_threat, self.preferences.leverage),
        }
    }

    pub(crate) fn bilateral_appetite(self, peace: bool) -> i16 {
        // The opening of talks and acceptance of signed terms are separate decisions.
        let motive = if peace { self.preferences.material + self.actions.stability }
            else { self.preferences.ideology + self.actions.efficiency };
        ((motive - 200) / 4 + self.climate.trust / 1_000).clamp(-25, 25)
    }

    pub(crate) fn escalation_relation_ceiling(self) -> i16 {
        // A cautious incumbent insists on a worse existing crisis. Traits can
        // never evade the baseline strategic and statutory declaration gates.
        let caution = self.actions.stability + self.actions.stealth_risk - self.preferences.leverage - 100;
        -75 - (caution.max(0) / 10).min(15)
    }

    pub(crate) fn reform_agenda(self, goal: crate::org_core::ReformGoal) -> i8 {
        use crate::org_core::ReformGoal::*;
        let motive = match goal {
            ConstitutionalGovernment => self.preferences.ideology + self.actions.mobilization,
            ExecutiveConcentration => self.preferences.power + self.actions.stability,
            ShareholderGovernance | PrivateCapital => self.preferences.material + self.actions.efficiency,
            PublicBudget => self.preferences.ideology + self.actions.stability,
        };
        // This affects readiness to bring the motion to a vote, never the
        // endorsements, faction control, eligibility, ownership or vote tally.
        ((motive - 200) / 30 + self.climate.organization / 2_000).clamp(-2, 2) as i8
    }

    pub(crate) fn redemption_buffer(self) -> i64 {
        // Voluntary headroom above the lawful floor, not a change to reserves.
        i64::from(((self.actions.stability + self.actions.stealth_risk
            - self.preferences.material - 100).max(0) * 10).min(1_500))
    }

    pub(crate) fn instruction_budget(self, appropriation: i64) -> i64 {
        // Keep tuition competing with real housing upkeep. Neither the size of
        // the appropriation nor the number of students per class is modified.
        let motive = self.preferences.ideology + self.actions.efficiency - 200
            + self.climate.organization / 100 + self.climate.trust / 200;
        let divisor = if motive >= 30 { 6 } else if motive <= -30 { 10 } else { 8 };
        appropriation / divisor
    }
}
