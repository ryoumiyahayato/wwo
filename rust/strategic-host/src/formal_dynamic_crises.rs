//! State-driven crises on the formal daily clock. Thresholds are simulation
//! assumptions, expressed in days and basis points, not historical estimates.
use super::{invalid, InitialWorld};
use crate::administrative::AdminId;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[path = "formal_dynamic_crises/decisions.rs"]
mod decisions;
#[path = "formal_dynamic_crises/ui_options.rs"]
mod ui_options;
pub use ui_options::PlayerCrisisOption;
#[path = "formal_dynamic_crises/restore.rs"]
mod restore;
#[path = "formal_dynamic_crises/sensors.rs"]
mod sensors;
#[path = "formal_dynamic_crises/labor.rs"]
mod labor;
#[cfg(test)]
#[path = "formal_dynamic_crises/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "formal_dynamic_crises/authority_tests.rs"]
mod authority_tests;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum CrisisKind {
    Famine,
    GeneralStrike,
    BankingPanic,
    IndustrialMonopoly,
    TechFirstBreakthrough,
    RevolutionaryUpheaval,
}
impl CrisisKind {
    pub const ALL: [Self; 6] = [
        Self::Famine,
        Self::GeneralStrike,
        Self::BankingPanic,
        Self::IndustrialMonopoly,
        Self::TechFirstBreakthrough,
        Self::RevolutionaryUpheaval,
    ];
    /// Consecutive entry days, consecutive recovery days, cooldown after recovery.
    pub fn timing(self) -> (u16, u16, u16) {
        match self {
            Self::Famine => (5, 7, 45),
            Self::GeneralStrike => (3, 7, 30),
            Self::BankingPanic => (3, 7, 60),
            Self::IndustrialMonopoly => (7, 10, 90),
            Self::TechFirstBreakthrough => (1, 1, u16::MAX),
            Self::RevolutionaryUpheaval => (7, 10, 120),
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Scope {
    District(AdminId),
    Bank(String),
    Commodity { unit: String, good: String },
    Technology(String),
    Government(String),
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Indicators {
    pub stock_days: f64,
    pub price_bp: u32,
    #[serde(default)]
    pub nutrition_bp: u16,
    pub unrest_bp: u16,
    pub real_wage_bp: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub labor_ration_centimes: Option<i64>,
    pub socialist_bp: u16,
    pub labor_actions_14d: u32,
    pub firms: u32,
    pub npl_bp: u16,
    pub reserve_cover_bp: u32,
    pub bankruptcies: u32,
    pub concentration_bp: u16,
    pub war_exhaustion_bp: u16,
    pub radical_bp: u16,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    pub kind: CrisisKind,
    pub scope: Scope,
    pub government: String,
    pub center: Option<String>,
    pub leader: Option<String>,
    pub indicators: Indicators,
    pub stressed: bool,
    pub recovered: bool,
}
impl Signal {
    pub fn key(&self) -> String {
        format!(
            "{:?}:{}",
            self.kind,
            serde_json::to_string(&self.scope).expect("serializable scope")
        )
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Decision {
    Relief { good: String, quantity_milli: i64 },
    DutyHoliday,
    Requisition { good: String, quantity_milli: i64 },
    MediateWages,
    LimitedConcession,
    Suppress,
    Rescue { centimes: i64 },
    WindDown,
    PriceCap,
    Charter { centimes: i64 },
    ParliamentaryReform,
    MartialLaw,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub day: i64,
    pub decision: Decision,
    pub paid_centimes: i64,
    /// The government which actually made (and paid for) this decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub government: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reform_motion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reform_enacted_day: Option<i64>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Occurrence {
    pub id: u64,
    pub opened_day: i64,
    pub resolved_day: Option<i64>,
    pub signal: Signal,
    /// Current jurisdiction; `signal.government` remains the historical trigger.
    #[serde(default)]
    pub response_government: Option<String>,
    pub choice: Option<Choice>,
}
impl Occurrence {
    pub fn active(&self) -> bool {
        self.resolved_day.is_none()
    }
    pub fn reference(&self) -> String {
        format!("dynamic_crisis:{}", self.id)
    }
    pub(super) fn policy(&self, day: i64) -> Option<&Decision> {
        let choice = self.choice.as_ref()?;
        let start = if choice.decision == Decision::ParliamentaryReform {
            choice.reform_enacted_day?
        } else {
            choice.day
        };
        (day >= start && day < start + 60).then_some(&choice.decision)
    }

    fn unrest_delta(&self, day: i64) -> i32 {
        let active = if self.active() {
            match self.signal.kind {
                CrisisKind::Famine => 1000,
                CrisisKind::IndustrialMonopoly => 800,
                CrisisKind::RevolutionaryUpheaval => 1200,
                _ => 0,
            }
        } else { 0 };
        active + match self.policy(day) {
            Some(Decision::Requisition { .. }) => 2000,
            Some(Decision::MediateWages | Decision::ParliamentaryReform) => -3000,
            Some(Decision::LimitedConcession) => -1500,
            Some(Decision::Suppress | Decision::MartialLaw) => -4000,
            Some(Decision::Charter { .. }) => 1000,
            _ => 0,
        }
    }

    fn shifts_ideology(&self, day: i64) -> bool {
        matches!(self.policy(day), Some(Decision::Suppress | Decision::MartialLaw | Decision::Requisition { .. }))
    }
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Watch {
    pub bad_days: u16,
    pub good_days: u16,
    pub next_allowed_day: i64,
    pub active: Option<usize>,
    pub last_day: Option<i64>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CrisisBook {
    pub(super) watches: BTreeMap<String, Watch>,
    pub(super) log: Vec<Occurrence>,
    retired: u64,
    pub(super) technology_seen: BTreeSet<String>,
    pub(super) technology_initialized: bool,
    pub(super) last_day: Option<i64>,
}
impl CrisisBook {
    // One latest observation per monitored scope verifies its cooldown.
    // The active indices refer to the dense vector, public IDs never change.
    pub(super) fn close_history(&mut self, day: i64, evidence: &BTreeSet<u64>,
        ledger: &crate::formal_ledger::Ledger, live: &mut crate::formal_ledger::Retention) {
        let latest: BTreeMap<_,_> = self.log.iter().map(|r| (r.signal.key(), r.id)).collect();
        let mut next = 0;
        self.log.retain(|row| {
            let key = row.signal.key();
            let keep = row.resolved_day.is_none_or(|d| d + 60 >= day)
                || latest[&key] == row.id || evidence.contains(&row.id)
                || row.signal.kind == CrisisKind::TechFirstBreakthrough
                || row.choice.as_ref().is_some_and(|c| matches!(c.decision,
                    Decision::ParliamentaryReform | Decision::Rescue { .. }))
                || ledger.disputed(&row.reference());
            if keep {
                if row.active() { self.watches.get_mut(&key).unwrap().active = Some(next); }
                if row.choice.is_some() { live.ids.insert(row.reference()); }
                next += 1;
            } else { self.retired += 1; }
            keep
        });
    }

    pub(super) fn industry_effects(&self, day: i64) -> IndustryEffects {
        let mut effects = IndustryEffects::default();
        for row in &self.log {
            let Scope::District(district) = row.signal.scope else { continue; };
            let policy = row.policy(day);
            if row.active() && row.signal.kind == CrisisKind::GeneralStrike
                && !matches!(policy, Some(Decision::MediateWages | Decision::LimitedConcession | Decision::Suppress))
            {
                effects.strikes.insert(district);
                if day > row.opened_day {
                    if let Some(floor) = row.signal.indicators.labor_ration_centimes.filter(|&c| c > 0) {
                        effects.offer_floor.insert(district, floor);
                    }
                }
            }
            let wage = match policy {
                Some(Decision::MediateWages) => 12_000,
                Some(Decision::LimitedConcession) => 11_000,
                _ => continue,
            };
            effects.wages.entry(district).and_modify(|bp| *bp = (*bp).max(wage)).or_insert(wage);
        }
        effects
    }

    fn force_resolve(&mut self, index: usize, day: i64) -> Option<usize> {
        let row = self.log.get_mut(index)?;
        if !row.active() {
            return None;
        }
        let (_, _, cooldown) = row.signal.kind.timing();
        let key = row.signal.key();
        row.resolved_day = Some(day);
        if let Some(watch) = self.watches.get_mut(&key) {
            watch.active = None;
            watch.bad_days = 0;
            watch.good_days = 0;
            watch.next_allowed_day = day + i64::from(cooldown);
            watch.last_day = Some(day);
        }
        Some(index)
    }

    fn observe(&mut self, day: i64, signal: Signal) -> Option<usize> {
        let key = signal.key();
        let watch = self.watches.entry(key).or_default();
        if watch.last_day.is_some_and(|d| day <= d) {
            return None;
        }
        if watch.last_day.is_some_and(|d| day != d + 1) {
            watch.bad_days = 0;
            watch.good_days = 0;
        }
        watch.last_day = Some(day);
        let (entry, exit, cooldown) = signal.kind.timing();
        if let Some(i) = watch.active {
            watch.good_days = if signal.recovered {
                watch.good_days.saturating_add(1)
            } else {
                0
            };
            if watch.good_days >= exit {
                self.log[i].resolved_day = Some(day);
                watch.active = None;
                watch.bad_days = 0;
                watch.good_days = 0;
                watch.next_allowed_day = day + i64::from(cooldown);
                return Some(i);
            }
            return None;
        }
        watch.bad_days = if signal.stressed && day >= watch.next_allowed_day {
            watch.bad_days.saturating_add(1)
        } else {
            0
        };
        if watch.bad_days < entry {
            return None;
        }
        watch.bad_days = 0;
        watch.good_days = 0;
        let i = self.log.len();
        self.log.push(Occurrence {
            id: self.retired + i as u64 + 1,
            opened_day: day,
            resolved_day: None,
            response_government: Some(signal.government.clone()),
            signal,
            choice: None,
        });
        watch.active = Some(i);
        Some(i)
    }
}

#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq))]
pub(super) struct IndustryEffects {
    strikes: BTreeSet<AdminId>,
    wages: BTreeMap<AdminId, u16>,
    offer_floor: BTreeMap<AdminId, i64>,
}

impl IndustryEffects {
    pub(super) fn strikes(&self, district: AdminId) -> bool {
        self.strikes.contains(&district)
    }

    pub(super) fn return_offer_floor(&self, district: AdminId) -> Option<i64> {
        self.offer_floor.get(&district).copied()
    }

    pub(super) fn wage_bp(&self, district: AdminId) -> u16 {
        self.wages.get(&district).copied().unwrap_or(10_000)
    }
}

impl InitialWorld {
    pub(crate) fn dynamic_crisis_log(&self) -> &[Occurrence] {
        &self.dynamic_crises.log
    }
    pub(crate) fn active_dynamic_crises(&self) -> impl Iterator<Item = &Occurrence> {
        self.dynamic_crises.log.iter().filter(|r| r.active())
    }
    pub(in crate::formal_bootstrap) fn refresh_crisis_response_governments(&mut self) {
        let administration = &self.administrative_state;
        for row in self.dynamic_crises.log.iter_mut().filter(|r| r.active()) {
            row.response_government = match row.signal.scope {
                Scope::District(district) => administration
                    .get(district)
                    .and_then(|state| state.controlling_government_org_id.clone()),
                _ => Some(row.signal.government.clone()),
            };
        }
    }

    /// Reconcile pending concessions with their exact constitutional motion.
    /// Introducing a motion supplies no benefit; only a ratification starts it.
    pub(in crate::formal_bootstrap) fn refresh_crisis_reform_choices(&mut self) {
        use super::regime::GovernmentAction;
        let changes: Vec<_> = self.dynamic_crises.log.iter().enumerate().filter_map(|(index, row)| {
            let choice = row.choice.as_ref()?;
            if choice.decision != Decision::ParliamentaryReform { return None; }
            let owner = choice.government.as_deref().unwrap_or(&row.signal.government);
            let reference = choice.reform_motion.as_deref();
            let government = self.regime_government(owner);
            let enacted = government.and_then(|g| g.records.iter().find_map(|record| match &record.action {
                GovernmentAction::Ratified { motion, .. }
                    if reference.is_some() && motion.crisis_reference.as_deref() == reference =>
                        Some(record.minute / crate::formal_clock::MINUTES_PER_DAY),
                _ => None,
            }));
            let pending = reference.is_some() && government.and_then(|g| g.motion.as_ref())
                .is_some_and(|motion| motion.crisis_reference.as_deref() == reference);
            (enacted != choice.reform_enacted_day || enacted.is_none() && !pending)
                .then_some((index, enacted, pending))
        }).collect();
        if changes.is_empty() { return; }
        for (index, enacted, pending) in changes {
            let row = &mut self.dynamic_crises.log[index];
            if enacted.is_none() && !pending {
                row.choice = None;
            } else if let Some(choice) = &mut row.choice {
                choice.reform_enacted_day = enacted;
            }
        }
        self.administrative_markets = None;
    }
    pub(super) fn initialize_crisis_technology(&mut self) {
        if !self.dynamic_crises.technology_initialized {
            self.dynamic_crises.technology_seen =
                self.global_technology_completions().into_keys().collect();
            self.dynamic_crises.technology_initialized = true;
        }
    }
    fn observe_news(&mut self, day: i64, signal: Signal) -> Option<usize> {
        let i = self.dynamic_crises.observe(day, signal)?;
        self.report_crisis(i);
        self.dynamic_crises.log[i].active().then_some(i)
    }

    #[cfg(feature = "visual-audit")]
    pub(super) fn install_audit_crisis(&mut self, signal: Signal) -> io::Result<()> {
        if self.clock.current_day() != 0 || self.dynamic_crises.watches.contains_key(&signal.key()) {
            return Err(invalid("audit crisis requires a fresh opening"));
        }
        // The supplied audit scenario starts on the final day of a known stress streak.
        // Open the real crisis and publish its dispatch through the same rule as daily settlement.
        let watch = self.dynamic_crises.watches.entry(signal.key()).or_default();
        watch.last_day = Some(-1);
        watch.bad_days = signal.kind.timing().0 - 1;
        self.observe_news(0, signal).ok_or_else(|| invalid("audit crisis did not open"))?;
        Ok(())
    }

    fn resolve_ai_dynamic_crises(&mut self, day: i64) {
        let ai_responses: Vec<_> = self
            .dynamic_crises
            .log
            .iter()
            .filter(|r| {
                r.active()
                    && r.choice.is_none()
                    && r.signal.kind != CrisisKind::TechFirstBreakthrough
                    && (day >= r.opened_day + 45 || (r.signal.kind == CrisisKind::Famine
                        && r.signal.indicators.acute_food_shortage()))
            })
            .filter_map(|r| {
                let owner = r.response_government.as_deref()?;
                if self.player_directs(owner) || self.political_successor(owner).is_some() {
                    return None;
                }
                Some((r.id, owner.to_owned(), r.signal.kind, r.signal.center.clone()))
            })
            .collect();
        for (id, owner, kind, center) in ai_responses {
            let decision = match kind {
                CrisisKind::Famine => center.as_deref()
                    .and_then(|c| self.macro_economy.famine_relief_lot(c, self.discretionary_cash(&owner)))
                    .map_or(Decision::DutyHoliday, |(good, quantity_milli)| {
                        Decision::Relief { good, quantity_milli }
                    }),
                CrisisKind::GeneralStrike => Decision::MediateWages,
                CrisisKind::BankingPanic => {
                    let free = self.discretionary_cash(&owner);
                    if free >= 2000 {
                        Decision::Rescue { centimes: free / 2 }
                    } else {
                        Decision::WindDown
                    }
                }
                CrisisKind::IndustrialMonopoly => Decision::PriceCap,
                CrisisKind::RevolutionaryUpheaval => Decision::ParliamentaryReform,
                CrisisKind::TechFirstBreakthrough => continue,
            };
            let _ = self.choose_dynamic_crisis(id, &owner, decision);
        }
        let stagnant: Vec<_> = self
            .dynamic_crises
            .log
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.active()
                    && r.signal.kind != CrisisKind::TechFirstBreakthrough
                    && day >= r.opened_day + 120
            })
            .filter(|(_, r)| {
                let owner = r.response_government.as_deref().unwrap_or(&r.signal.government);
                !self.player_directs(owner)
            })
            .map(|(idx, _)| idx)
            .collect();
        for idx in stagnant {
            if let Some(resolved) = self.dynamic_crises.force_resolve(idx, day) {
                self.report_crisis(resolved);
            }
        }
    }

    pub(super) fn inspect_dynamic_crises(&mut self) -> io::Result<()> {
        self.refresh_crisis_response_governments();
        self.refresh_crisis_reform_choices();
        let day = self.clock.current_day();
        if self.dynamic_crises.last_day.is_some_and(|d| day <= d) {
            return Ok(());
        }
        self.initialize_crisis_technology();
        let log_len_before = self.dynamic_crises.log.len();
        let active_before = self.active_dynamic_crises().count();
        let mut active_famine_districts: BTreeSet<AdminId> = self
            .dynamic_crises
            .log
            .iter()
            .filter_map(|r| match (&r.signal.scope, r.active() && r.signal.kind == CrisisKind::Famine) {
                (Scope::District(id), true) => Some(*id),
                _ => None,
            })
            .collect();
        let mut active_famine_centers: BTreeSet<(String, String)> = self
            .dynamic_crises
            .log
            .iter()
            .filter(|r| r.active() && r.signal.kind == CrisisKind::Famine)
            .filter_map(|r| Some((r.signal.government.clone(), r.signal.center.clone()?)))
            .collect();
        self.prepare_retail_policy();
        let signals = self.dynamic_crisis_signals();
        crate::formal_bootstrap::step::mark("dynamic_crisis_signals");
        for signal in signals {
            if signal.kind == CrisisKind::Famine && signal.stressed {
                if let (Scope::District(id), Some(center)) = (&signal.scope, signal.center.as_ref()) {
                    if !active_famine_districts.contains(id)
                        && active_famine_centers.contains(&(signal.government.clone(), center.clone()))
                    {
                        continue;
                    }
                }
            }
            if let Some(i) = self.observe_news(day, signal) {
                let row = &self.dynamic_crises.log[i];
                if row.signal.kind == CrisisKind::Famine {
                    if let Scope::District(id) = row.signal.scope {
                        active_famine_districts.insert(id);
                    }
                    if let Some(center) = &row.signal.center {
                        active_famine_centers.insert((row.signal.government.clone(), center.clone()));
                    }
                }
                if let Scope::Bank(bank) = &row.signal.scope {
                    // A confidence run requests existing deposits, never destroys money.
                    let bank = bank.clone();
                    let claims: Vec<_> = self.finance.private_credit.banks[&bank]
                        .deposits
                        .iter()
                        .filter(|(_, n)| **n >= 5)
                        .map(|(owner, n)| (owner.clone(), *n / 5))
                        .collect();
                    for (owner, amount) in claims {
                        let existing = self.finance.private_credit.banks[&bank]
                            .withdrawal_requests
                            .get(&owner)
                            .copied()
                            .unwrap_or(0);
                        self.request_bank_withdrawal(&bank, &owner, existing.max(amount))?;
                    }
                }
            }
        }
        for (tech, (completed, owners)) in self.global_technology_completions() {
            if !self.dynamic_crises.technology_seen.insert(tech.clone()) {
                continue;
            }
            // Co-discoverers share one global bulletin; deterministic owner order.
            let government = owners.first().cloned().unwrap_or_default();
            self.observe_news(
                day,
                Signal {
                    kind: CrisisKind::TechFirstBreakthrough,
                    scope: Scope::Technology(tech),
                    government,
                    center: None,
                    leader: Some(owners.join("|")),
                    indicators: Indicators::default(),
                    stressed: true,
                    recovered: false,
                },
            );
            debug_assert!(completed <= day);
        }
        let expire: Vec<_> = self
            .dynamic_crises
            .log
            .iter()
            .filter(|r| {
                r.active()
                    && r.signal.kind == CrisisKind::TechFirstBreakthrough
                    && day >= r.opened_day + 30
            })
            .map(|r| r.signal.clone())
            .collect();
        for mut s in expire {
            s.stressed = false;
            s.recovered = true;
            self.observe_news(day, s);
        }
        self.resolve_ai_dynamic_crises(day);
        let caps_applied = self.apply_crisis_price_caps();
        self.dynamic_crises.last_day = Some(day);
        if caps_applied
            || self.dynamic_crises.log.len() != log_len_before
            || self.active_dynamic_crises().count() != active_before
        {
            self.administrative_markets = None;
            self.refresh_administrative_markets();
        }
        Ok(())
    }
    pub(crate) fn crisis_unrest_bp(&self, district: AdminId) -> i32 {
        let owner = self
            .administration()
            .get(district)
            .and_then(|r| r.controlling_government_org_id.as_deref());
        self.dynamic_crises.log.iter().filter(|r| r.signal.scope==Scope::District(district)
            || matches!(&r.signal.scope,Scope::Government(g) if Some(g.as_str())==owner)
            || matches!(&r.signal.scope,Scope::Commodity{..} if Some(r.signal.government.as_str())==owner))
            .map(|r| r.unrest_delta(self.clock.current_day())).sum::<i32>().clamp(-5000,5000)
    }

    pub(super) fn district_crisis_effects(&self) -> impl Fn(AdminId) -> (i32, u16) + '_ {
        let day = self.clock.current_day();
        let mut districts = BTreeMap::<AdminId, (i32, bool)>::new();
        let mut governments = BTreeMap::<&str, (i32, bool)>::new();
        // Each row changes unrest by at most 4000. Keep the original ordered
        // sum for histories large enough that any i32 partial sum could overflow.
        let bounded = self.dynamic_crises.log.len() <= i32::MAX as usize / 4000;
        if bounded {
            for row in &self.dynamic_crises.log {
                let (scope, shift) = match &row.signal.scope {
                    Scope::District(id) => (districts.entry(*id).or_default(), row.shifts_ideology(day)),
                    Scope::Government(id) => (governments.entry(id).or_default(), row.shifts_ideology(day)),
                    Scope::Commodity { .. } => (governments.entry(&row.signal.government).or_default(), false),
                    _ => continue,
                };
                scope.0 += row.unrest_delta(day);
                scope.1 |= shift;
            }
        }
        move |district| {
            if !bounded {
                return (self.crisis_unrest_bp(district), self.crisis_ideology_shift(district));
            }
            let local = districts.get(&district).copied().unwrap_or_default();
            let national = self.administration().get(district)
                .and_then(|row| row.controlling_government_org_id.as_deref())
                .and_then(|owner| governments.get(owner)).copied().unwrap_or_default();
            ((local.0 + national.0).clamp(-5000, 5000), if local.1 || national.1 { 800 } else { 0 })
        }
    }
    pub fn scientific_prestige(&self, owner: &str) -> u32 {
        self.dynamic_crises
            .log
            .iter()
            .filter(|r| {
                r.signal.kind == CrisisKind::TechFirstBreakthrough
                    && r.signal
                        .leader
                        .as_ref()
                        .is_some_and(|s| s.split('|').any(|o| o == owner))
            })
            .count() as u32
            * 100
    }
}
