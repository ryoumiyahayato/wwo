//! Edicts act immediately. Names and world-first facts are downstream observations, never gates.
pub use crate::formal_bootstrap::regime::{
    Amendment, CentralDecision, GovernanceClauses, HeadOfState, LocalGovernance, PropertySystem,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const CATALOG: &str = include_str!("../../../../data/gov_amendments/regime_templates_1900.json");
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidCatalog,
    InvalidId,
    InvalidAuthority,
    UnknownPolity,
    DuplicatePolity,
    WrongDay,
    NoChange,
    InvalidInterest,
    InvalidSettlement,
}
type Result<T> = std::result::Result<T, Error>;

fn indices(c: GovernanceClauses) -> [usize; 4] {
    use CentralDecision::*;
    use HeadOfState::*;
    use LocalGovernance::*;
    use PropertySystem::*;
    [
        match c.local {
            Gentry => 0,
            ElectedCouncils => 1,
            WorkersPeasantsSoldiers => 2,
        },
        match c.property {
            PrivateMarket => 0,
            StateControl => 1,
            PublicRationing => 2,
        },
        match c.central {
            Monarch => 0,
            ParliamentaryMajority => 1,
            VanguardParty => 2,
        },
        match c.head {
            Hereditary => 0,
            PeriodicallyElected => 1,
            CommitteeNominee => 2,
        },
    ]
}
fn code(c: GovernanceClauses) -> u8 {
    indices(c).iter().fold(0, |n, &i| n * 3 + i as u8)
}
fn apply(mut c: GovernanceClauses, a: Amendment) -> (usize, GovernanceClauses) {
    let axis = match a {
        Amendment::Local(x) => {
            c.local = x;
            0
        }
        Amendment::Property(x) => {
            c.property = x;
            1
        }
        Amendment::Central(x) => {
            c.central = x;
            2
        }
        Amendment::Head(x) => {
            c.head = x;
            3
        }
    };
    (axis, c)
}

/// Bundled succession/removal rules of the four-axis game abstraction, not a forecast
/// of a real country's law. A successful forcible transfer is an outside world fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeadTenure {
    DynasticUntilAbdicationOrDeposition,
    ElectoralTermOrRecall,
    CommitteeAppointmentOrRevocation,
}
pub fn head_tenure(rules: GovernanceClauses) -> HeadTenure {
    match rules.head {
        HeadOfState::Hereditary => HeadTenure::DynasticUntilAbdicationOrDeposition,
        HeadOfState::PeriodicallyElected => HeadTenure::ElectoralTermOrRecall,
        HeadOfState::CommitteeNominee => HeadTenure::CommitteeAppointmentOrRevocation,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogFile {
    version: u16,
    stability_days: u32,
    templates: Vec<Template>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    id: String,
    name_zh: String,
    combinations: Vec<GovernanceClauses>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RegimeIdentity {
    pub key: String,
    pub template_id: Option<String>,
    pub name_zh: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    stability_days: u32,
    forms: BTreeMap<u8, RegimeIdentity>,
}
impl Catalog {
    pub fn opening_1900() -> Result<Self> {
        Self::parse(CATALOG)
    }
    pub fn parse(json: &str) -> Result<Self> {
        let file: CatalogFile = serde_json::from_str(json).map_err(|_| Error::InvalidCatalog)?;
        if file.version != 1
            || file.stability_days == 0
            || file.templates.is_empty()
        {
            return Err(Error::InvalidCatalog);
        }
        let mut forms = BTreeMap::new();
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        for t in file.templates {
            if t.id.is_empty()
                || !t.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                || !ids.insert(t.id.clone())
                || t.name_zh.trim().is_empty()
                || !names.insert(t.name_zh.clone())
                || t.combinations.is_empty()
            {
                return Err(Error::InvalidCatalog);
            }
            let identity = RegimeIdentity {
                key: format!("template:{}", t.id),
                template_id: Some(t.id),
                name_zh: Some(t.name_zh),
            };
            for c in t.combinations {
                if forms.insert(code(c), identity.clone()).is_some() {
                    return Err(Error::InvalidCatalog);
                }
            }
        }
        Ok(Self {
            stability_days: file.stability_days,
            forms,
        })
    }
    pub fn stability_days(&self) -> u32 {
        self.stability_days
    }
    fn classify(&self, c: GovernanceClauses) -> RegimeIdentity {
        self.forms
            .get(&code(c))
            .cloned()
            .unwrap_or_else(|| RegimeIdentity {
                key: format!("mixed:{}", code(c)),
                template_id: None,
                name_zh: None,
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Authority {
    Incumbent(String),
    RulingFaction(String),
}
impl Authority {
    fn valid(&self) -> bool {
        match self {
            Self::Incumbent(id) | Self::RulingFaction(id) => !id.trim().is_empty(),
        }
    }
}
/// Utility 0..100 for each of the three rules on each axis in indices() order.
/// Influence also ranges 0..100. These are gameplay estimates supplied by the political host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactionInterest {
    pub influence: u8,
    pub utility: [[u8; 3]; 4],
}
impl FactionInterest {
    fn valid(&self) -> bool {
        self.influence <= 100 && self.utility.iter().flatten().all(|v| *v <= 100)
    }
    fn change(&self, c: GovernanceClauses, a: Amendment) -> i16 {
        let (axis, next) = apply(c, a);
        i16::from(self.utility[axis][indices(next)[axis]])
            - i16::from(self.utility[axis][indices(c)[axis]])
    }
}
/// Deterministically select a strictly beneficial single change. No template, milestone,
/// literacy or state label is an input to this decision.
pub fn choose_by_interest(
    current: GovernanceClauses,
    proposals: &[Amendment],
    interest: &FactionInterest,
) -> Result<Option<Amendment>> {
    if !interest.valid() {
        return Err(Error::InvalidInterest);
    }
    let mut best = None;
    for &a in proposals {
        let delta = interest.change(current, a);
        let key = (delta, std::cmp::Reverse(code(apply(current, a).1)));
        if delta > 0 && best.as_ref().is_none_or(|(k, _)| key > *k) {
            best = Some((key, a));
        }
    }
    Ok(best.map(|(_, a)| a))
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AmendmentReceipt {
    pub day: u32,
    pub authority: Authority,
    pub before: GovernanceClauses,
    pub after: GovernanceClauses,
    /// Lost utility times political influence, by actual affected faction. No pressure
    /// is invented for a neutral faction; this records backlash, not a triggered revolt.
    pub backlash: BTreeMap<String, u16>,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RegimeMilestoneFact {
    pub day: u32,
    pub identity: RegimeIdentity,
    /// Same-day firsts share one fact; source order cannot pick an arbitrary winner.
    pub origins: BTreeMap<String, GovernanceClauses>,
}
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
struct Stability {
    days: u32,
    saw_tax: bool,
    saw_payroll: bool,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Polity {
    clauses: GovernanceClauses,
    authority: Authority,
    stability: Stability,
    mature: Option<RegimeIdentity>,
    history: Vec<AmendmentReceipt>,
}
impl Polity {
    pub fn clauses(&self) -> GovernanceClauses {
        self.clauses
    }
    pub fn mature_identity(&self) -> Option<&RegimeIdentity> {
        self.mature.as_ref()
    }
    pub fn stable_days(&self) -> u32 {
        self.stability.days
    }
    pub fn history(&self) -> &[AmendmentReceipt] {
        &self.history
    }
}
/// Amounts from the host's closed day's ledger for the same polity, currency unit and
/// obligations: not budget/authorization or an instruction to debit or mint money.
/// A day without a scheduled payroll can count, but an entire window of 0/0 cannot qualify.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DailySettlement {
    pub active_civil_war: bool,
    pub active_rebellion: bool,
    pub tax_due: u64,
    pub tax_settled: u64,
    pub payroll_due: u64,
    pub payroll_settled: u64,
}
impl DailySettlement {
    fn valid(self) -> bool {
        self.tax_settled <= self.tax_due && self.payroll_settled <= self.payroll_due
    }
    fn functioning(self) -> bool {
        !self.active_civil_war
            && !self.active_rebellion
            && self.tax_due == self.tax_settled
            && self.payroll_due == self.payroll_settled
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AmendmentWorld {
    closed_day: u32,
    polities: BTreeMap<String, Polity>,
    /// Known before the scenario vs. world firsts established *during* play.
    historical: BTreeSet<String>,
    firsts: BTreeMap<String, RegimeMilestoneFact>,
}
impl AmendmentWorld {
    pub fn new(last_closed_day: u32) -> Self {
        Self {
            closed_day: last_closed_day,
            polities: BTreeMap::new(),
            historical: BTreeSet::new(),
            firsts: BTreeMap::new(),
        }
    }
    /// Import only independently established historical forms; never emits a live fact.
    pub fn seed_historical_form(&mut self, clauses: GovernanceClauses, catalog: &Catalog) {
        self.historical.insert(catalog.classify(clauses).key);
    }
    pub fn register(
        &mut self,
        id: &str,
        authority: Authority,
        clauses: GovernanceClauses,
        already_established: bool,
        catalog: &Catalog,
    ) -> Result<()> {
        if id.trim().is_empty() {
            return Err(Error::InvalidId);
        }
        if !authority.valid() {
            return Err(Error::InvalidAuthority);
        }
        if self.polities.contains_key(id) {
            return Err(Error::DuplicatePolity);
        }
        let mature = already_established.then(|| catalog.classify(clauses));
        if let Some(m) = &mature {
            self.historical.insert(m.key.clone());
        }
        self.polities.insert(
            id.to_owned(),
            Polity {
                clauses,
                authority,
                stability: Stability::default(),
                mature,
                history: Vec::new(),
            },
        );
        Ok(())
    }
    pub fn polity(&self, id: &str) -> Option<&Polity> {
        self.polities.get(id)
    }
    pub fn firsts(&self) -> &BTreeMap<String, RegimeMilestoneFact> {
        &self.firsts
    }
    fn require_next(&self, day: u32) -> Result<()> {
        if self.closed_day.checked_add(1) == Some(day) {
            Ok(())
        } else {
            Err(Error::WrongDay)
        }
    }
    /// The host reports an *already effected* succession/change of control, not a claim.
    /// A named pretender cannot obtain this authority by submitting an amendment.
    pub fn record_transfer(&mut self, day: u32, id: &str, authority: Authority) -> Result<()> {
        self.require_next(day)?;
        if !authority.valid() {
            return Err(Error::InvalidAuthority);
        }
        self.polities
            .get_mut(id)
            .ok_or(Error::UnknownPolity)?
            .authority = authority;
        Ok(())
    }
    pub fn enact(
        &mut self,
        day: u32,
        id: &str,
        issuer: &Authority,
        amendment: Amendment,
        interests: &BTreeMap<String, FactionInterest>,
    ) -> Result<&AmendmentReceipt> {
        self.require_next(day)?;
        let p = self.polities.get_mut(id).ok_or(Error::UnknownPolity)?;
        if &p.authority != issuer || !issuer.valid() {
            return Err(Error::InvalidAuthority);
        }
        let (_, after) = apply(p.clauses, amendment);
        if after == p.clauses {
            return Err(Error::NoChange);
        }
        let mut backlash = BTreeMap::new();
        for (f, s) in interests {
            if f.trim().is_empty() || !s.valid() {
                return Err(Error::InvalidInterest);
            }
            let loss = (-s.change(p.clauses, amendment)).max(0) as u16 * u16::from(s.influence);
            if loss > 0 {
                backlash.insert(f.clone(), loss);
            }
        }
        p.history.push(AmendmentReceipt {
            day,
            authority: issuer.clone(),
            before: p.clauses,
            after,
            backlash,
        });
        p.clauses = after;
        p.stability = Stability::default();
        p.mature = None;
        Ok(p.history.last().expect("a receipt was just appended"))
    }
    /// Call once per simulated day, after all real settlements and edicts. Missing observations
    /// break the continuous streak. Replaying an already closed day is rejected atomically.
    pub fn close_day(
        &mut self,
        day: u32,
        observations: &BTreeMap<String, DailySettlement>,
        catalog: &Catalog,
    ) -> Result<Vec<RegimeMilestoneFact>> {
        self.require_next(day)?;
        for (id, input) in observations {
            if !self.polities.contains_key(id) {
                return Err(Error::UnknownPolity);
            }
            if !input.valid() {
                return Err(Error::InvalidSettlement);
            }
        }
        let mut firsts_today = BTreeMap::new();
        for (id, p) in &mut self.polities {
            if p.mature.is_some() {
                continue;
            }
            let Some(input) = observations.get(id).filter(|e| e.functioning()) else {
                p.stability = Stability::default();
                continue;
            };
            p.stability.days = p.stability.days.saturating_add(1);
            p.stability.saw_tax |= input.tax_settled > 0;
            p.stability.saw_payroll |= input.payroll_settled > 0;
            if p.stability.days < catalog.stability_days
                || !p.stability.saw_tax
                || !p.stability.saw_payroll
            {
                continue;
            }
            let identity = catalog.classify(p.clauses);
            if !self.historical.contains(&identity.key) && !self.firsts.contains_key(&identity.key)
            {
                firsts_today
                    .entry(identity.key.clone())
                    .or_insert_with(|| RegimeMilestoneFact {
                        day,
                        identity: identity.clone(),
                        origins: BTreeMap::new(),
                    })
                    .origins
                    .insert(id.clone(), p.clauses);
            }
            p.mature = Some(identity);
        }
        self.closed_day = day;
        let facts = firsts_today.values().cloned().collect();
        self.firsts.extend(firsts_today);
        Ok(facts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn catalog() -> Catalog {
        Catalog::opening_1900().unwrap()
    }
    fn short() -> Catalog {
        let mut c = catalog();
        c.stability_days = 2;
        c
    }
    fn old() -> GovernanceClauses {
        GovernanceClauses {
            local: LocalGovernance::Gentry,
            property: PropertySystem::PrivateMarket,
            central: CentralDecision::Monarch,
            head: HeadOfState::Hereditary,
        }
    }
    fn council() -> GovernanceClauses {
        GovernanceClauses {
            local: LocalGovernance::WorkersPeasantsSoldiers,
            property: PropertySystem::PublicRationing,
            central: CentralDecision::VanguardParty,
            head: HeadOfState::CommitteeNominee,
        }
    }
    fn gov() -> Authority {
        Authority::Incumbent("head".into())
    }
    fn state(c: GovernanceClauses) -> AmendmentWorld {
        let mut w = AmendmentWorld::new(0);
        w.register("X", gov(), c, false, &catalog()).unwrap();
        w
    }
    fn paid() -> DailySettlement {
        DailySettlement {
            tax_due: 13,
            tax_settled: 13,
            payroll_due: 7,
            payroll_settled: 7,
            ..Default::default()
        }
    }
    fn obs(id: &str, s: DailySettlement) -> BTreeMap<String, DailySettlement> {
        BTreeMap::from([(id.into(), s)])
    }
    fn law(p: PropertySystem) -> Amendment {
        Amendment::Property(p)
    }
    fn neutral() -> FactionInterest {
        FactionInterest {
            influence: 50,
            utility: [[50; 3]; 4],
        }
    }

    #[test]
    fn new_edict_at_end_of_naming_window_applies_before_new_window() {
        let mut world = state(old());
        let c = catalog();
        for day in 1..30 {
            assert!(world.close_day(day, &obs("X", paid()), &c).unwrap().is_empty());
        }
        world.enact(30, "X", &gov(), law(PropertySystem::PublicRationing), &BTreeMap::new()).unwrap();
        let polity = world.polity("X").unwrap();
        assert_eq!(polity.clauses().property, PropertySystem::PublicRationing);
        assert_eq!(polity.stable_days(), 0);
        assert!(polity.mature_identity().is_none());
        for day in 30..59 {
            assert!(world.close_day(day, &obs("X", paid()), &c).unwrap().is_empty());
        }
        let facts = world.close_day(59, &obs("X", paid()), &c).unwrap();
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].day, 59);
        assert_eq!(facts[0].origins["X"].property, PropertySystem::PublicRationing);
        assert!(world.polity("X").unwrap().mature_identity().is_some());
    }
    #[test]
    fn immediate_axis_changes_and_mixed_title_survive() {
        let mut w = state(old());
        let interests = BTreeMap::new();
        for (i, a) in [
            Amendment::Local(council().local),
            law(council().property),
            Amendment::Central(council().central),
        ]
        .into_iter()
        .enumerate()
        {
            let r = w.enact(1, "X", &gov(), a, &interests).unwrap();
            assert_eq!(r.after.head, HeadOfState::Hereditary);
            assert_eq!(
                indices(r.before)
                    .iter()
                    .zip(indices(r.after))
                    .filter(|(x, y)| **x != *y)
                    .count(),
                1
            );
            assert_eq!(w.polity("X").unwrap().history().len(), i + 1);
        }
        let c = short();
        assert!(w.close_day(1, &obs("X", paid()), &c).unwrap().is_empty());
        let facts = w.close_day(2, &obs("X", paid()), &c).unwrap();
        assert_eq!(facts.len(), 1);
        assert!(facts[0].identity.template_id.is_none());
        assert!(w.polity("X").unwrap().mature_identity().is_some());
    }
    #[test]
    fn backlash_uses_utility_loss_and_actual_influence_only() {
        let mut w = state(old());
        let mut loser = neutral();
        loser.utility[1] = [90, 60, 20];
        let mut weak = loser.clone();
        weak.influence = 5;
        let mut winner = neutral();
        winner.utility[1] = [10, 80, 90];
        let b = BTreeMap::from([
            ("rentier".into(), loser),
            ("small".into(), weak),
            ("labor".into(), winner),
            ("neutral".into(), neutral()),
        ]);
        let r = w
            .enact(1, "X", &gov(), law(PropertySystem::PublicRationing), &b)
            .unwrap();
        assert_eq!(
            r.backlash,
            BTreeMap::from([("rentier".into(), 3500), ("small".into(), 350)])
        );
    }
    #[test]
    fn unauthorized_or_invalid_edicts_are_atomic_and_actual_ruler_can_act() {
        let mut w = state(old());
        let before = w.clone();
        let challenger = Authority::RulingFaction("assembly".into());
        let a = law(council().property);
        assert_eq!(
            w.enact(1, "X", &challenger, a, &BTreeMap::new()),
            Err(Error::InvalidAuthority)
        );
        assert_eq!(
            w.enact(1, "X", &gov(), law(old().property), &BTreeMap::new()),
            Err(Error::NoChange)
        );
        let bad = BTreeMap::from([(
            "x".into(),
            FactionInterest {
                influence: 101,
                ..neutral()
            },
        )]);
        assert_eq!(
            w.enact(1, "X", &gov(), a, &bad),
            Err(Error::InvalidInterest)
        );
        assert_eq!(w, before);
        w.record_transfer(1, "X", challenger.clone()).unwrap();
        assert_eq!(
            w.enact(1, "X", &gov(), a, &BTreeMap::new()),
            Err(Error::InvalidAuthority)
        );
        w.enact(1, "X", &challenger, a, &BTreeMap::new()).unwrap();
    }
    #[test]
    fn no_prelock_fourth_amendment_only_changes_head_and_not_name() {
        let mut w = state(GovernanceClauses {
            head: HeadOfState::Hereditary,
            ..council()
        });
        w.enact(
            1,
            "X",
            &gov(),
            Amendment::Head(HeadOfState::CommitteeNominee),
            &BTreeMap::new(),
        )
        .unwrap();
        let p = w.polity("X").unwrap();
        assert_eq!(p.clauses(), council());
        assert_eq!(
            head_tenure(p.clauses()),
            HeadTenure::CommitteeAppointmentOrRevocation
        );
        assert!(p.mature_identity().is_none());
        assert!(w.firsts().is_empty());
    }
    #[test]
    fn full_real_stability_window_precedes_name_and_exactly_one_fact() {
        let c = catalog();
        assert_eq!(c.stability_days(), 30);
        let mut w = state(council());
        for day in 1..30 {
            assert!(w.close_day(day, &obs("X", paid()), &c).unwrap().is_empty());
            assert!(w.polity("X").unwrap().mature_identity().is_none());
        }
        let facts = w.close_day(30, &obs("X", paid()), &c).unwrap();
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].origins.get("X"), Some(&council()));
        assert_eq!(facts[0].identity.name_zh.as_deref(), Some("苏维埃共和制"));
        assert!(w.close_day(31, &obs("X", paid()), &c).unwrap().is_empty());
        assert_eq!(w.firsts().len(), 1);
    }
    #[test]
    fn civil_conflict_unpaid_duties_and_missing_reports_break_streak() {
        let c = short();
        for broken in [
            obs(
                "X",
                DailySettlement {
                    active_rebellion: true,
                    ..paid()
                },
            ),
            obs(
                "X",
                DailySettlement {
                    active_civil_war: true,
                    ..paid()
                },
            ),
            obs(
                "X",
                DailySettlement {
                    tax_settled: 12,
                    ..paid()
                },
            ),
            obs(
                "X",
                DailySettlement {
                    payroll_settled: 0,
                    ..paid()
                },
            ),
            BTreeMap::new(),
        ] {
            let mut w = state(council());
            w.close_day(1, &obs("X", paid()), &c).unwrap();
            assert!(w.close_day(2, &broken, &c).unwrap().is_empty());
            assert_eq!(w.polity("X").unwrap().stable_days(), 0);
            assert!(w.close_day(3, &obs("X", paid()), &c).unwrap().is_empty());
            assert_eq!(w.close_day(4, &obs("X", paid()), &c).unwrap().len(), 1);
        }
    }
    #[test]
    fn empty_accounts_or_only_one_flow_never_pass_but_periodic_settlement_counts() {
        let c = short();
        let mut w = state(council());
        for s in [
            DailySettlement::default(),
            DailySettlement {
                tax_due: 9,
                tax_settled: 9,
                ..Default::default()
            },
            DailySettlement::default(),
        ] {
            let day = w.closed_day + 1;
            assert!(w.close_day(day, &obs("X", s), &c).unwrap().is_empty());
        }
        let payroll = DailySettlement {
            payroll_due: 2,
            payroll_settled: 2,
            ..Default::default()
        };
        assert_eq!(w.close_day(4, &obs("X", payroll), &c).unwrap().len(), 1);
    }
    #[test]
    fn new_amendment_restarts_naming_window_even_inside_same_family() {
        let mut w = state(old());
        let c = short();
        w.close_day(1, &obs("X", paid()), &c).unwrap();
        w.enact(
            2,
            "X",
            &gov(),
            law(PropertySystem::StateControl),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(w.close_day(2, &obs("X", paid()), &c).unwrap().is_empty());
        let f = w.close_day(3, &obs("X", paid()), &c).unwrap();
        assert_eq!(
            f[0].identity.template_id.as_deref(),
            Some("absolute_monarchy")
        );
        w.enact(
            4,
            "X",
            &gov(),
            law(PropertySystem::PrivateMarket),
            &BTreeMap::new(),
        )
        .unwrap();
        assert!(w.polity("X").unwrap().mature_identity().is_none());
        for d in [4, 5] {
            assert!(w.close_day(d, &obs("X", paid()), &c).unwrap().is_empty());
        }
        assert!(w.polity("X").unwrap().mature_identity().is_some());
        assert_eq!(w.firsts().len(), 1);
    }
    #[test]
    fn ai_values_consequences_not_template_proximity() {
        let mut pref = neutral();
        let mut c = council();
        c.head = HeadOfState::Hereditary;
        let complete_template = Amendment::Head(HeadOfState::CommitteeNominee);
        assert_eq!(choose_by_interest(c, &[complete_template], &pref), Ok(None));
        pref.utility[1] = [80, 80, 10];
        let private = law(PropertySystem::PrivateMarket);
        let control = law(PropertySystem::StateControl);
        assert_eq!(
            choose_by_interest(c, &[complete_template, private, control], &pref),
            Ok(Some(private))
        );
        assert_eq!(
            choose_by_interest(c, &[control, private, complete_template], &pref),
            Ok(Some(private))
        );
    }
    #[test]
    fn same_day_firsts_are_grouped_and_later_country_does_not_emit() {
        let c = short();
        let mut w = state(council());
        for id in ["Y", "A"] {
            w.register(id, gov(), council(), false, &c).unwrap();
        }
        let mut o = BTreeMap::from([("X".to_owned(), paid()), ("A".to_owned(), paid())]);
        w.close_day(1, &o, &c).unwrap();
        o.insert("Y".into(), paid());
        let f = w.close_day(2, &o, &c).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(
            f[0].origins.keys().map(String::as_str).collect::<Vec<_>>(),
            ["A", "X"]
        );
        assert!(w.close_day(3, &o, &c).unwrap().is_empty());
        assert!(w.polity("Y").unwrap().mature_identity().is_some());
    }
    #[test]
    fn historical_forms_block_fake_world_firsts_but_not_local_names() {
        let c = short();
        let mut w = state(old());
        w.seed_historical_form(old(), &c);
        w.register("B", gov(), council(), true, &c).unwrap();
        for d in [1, 2] {
            assert!(w.close_day(d, &obs("X", paid()), &c).unwrap().is_empty());
        }
        assert!(w.firsts().is_empty());
        assert!(w.polity("X").unwrap().mature_identity().is_some());
        assert!(w.polity("B").unwrap().mature_identity().is_some());
    }
    #[test]
    fn bad_day_bad_money_or_wrong_polity_does_not_advance_world() {
        let c = short();
        let mut w = state(old());
        let before = w.clone();
        assert_eq!(w.close_day(2, &obs("X", paid()), &c), Err(Error::WrongDay));
        let bad = DailySettlement {
            payroll_settled: 8,
            ..paid()
        };
        assert_eq!(
            w.close_day(1, &obs("X", bad), &c),
            Err(Error::InvalidSettlement)
        );
        assert_eq!(
            w.close_day(1, &obs("Y", paid()), &c),
            Err(Error::UnknownPolity)
        );
        assert_eq!(w, before);
        w.close_day(1, &obs("X", paid()), &c).unwrap();
        let after = w.clone();
        assert_eq!(w.close_day(1, &obs("X", paid()), &c), Err(Error::WrongDay));
        assert_eq!(after, w);
    }
    #[test]
    fn loaded_catalog_rejects_duplicate_rules_and_invalid_duration() {
        let mut v: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
        let a = v["templates"][0]["combinations"][0].clone();
        v["templates"][1]["combinations"][0] = a;
        assert!(matches!(
            Catalog::parse(&v.to_string()),
            Err(Error::InvalidCatalog)
        ));
        assert!(matches!(
            Catalog::parse(&CATALOG.replace("\"stability_days\": 30", "\"stability_days\": 0")),
            Err(Error::InvalidCatalog)
        ));
    }
    #[test]
    fn mid_transition_restore_then_first_is_byte_identical_and_replay_safe() {
        let c = short();
        let mut w = state(old());
        w.enact(
            1,
            "X",
            &gov(),
            law(PropertySystem::StateControl),
            &BTreeMap::new(),
        )
        .unwrap();
        w.close_day(1, &obs("X", paid()), &c).unwrap();
        let bytes = serde_json::to_vec(&w).unwrap();
        let mut r: AmendmentWorld = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&r).unwrap());
        let f = w.close_day(2, &obs("X", paid()), &c).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f, r.close_day(2, &obs("X", paid()), &c).unwrap());
        assert_eq!(
            serde_json::to_vec(&r).unwrap(),
            serde_json::to_vec(&w).unwrap()
        );
        let mut r: AmendmentWorld =
            serde_json::from_slice(&serde_json::to_vec(&r).unwrap()).unwrap();
        assert!(r.close_day(3, &obs("X", paid()), &c).unwrap().is_empty());
    }
}
