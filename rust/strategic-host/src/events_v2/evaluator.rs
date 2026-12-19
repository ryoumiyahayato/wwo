//! Strict, deterministic proposals over a world snapshot. Facts are keyed by
//! regional jurisdiction: an absent observation is unknown, never zero.
//! Dates merely describe the historical envelope. Thresholds, option costs
//! and alternate branches are scenario design, not historical measurements.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
const EMBEDDED: &str = include_str!("../../../../data/events_v2/events_1900_1915.json");

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Continent {
    Africa,
    Asia,
    Europe,
    NorthAmerica,
    SouthAmerica,
    Oceania,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// Documented pressure indices, 0..=100.
    DiplomaticStrain,
    Unrest,
    WithdrawalPressure,
    /// Signed net trade in ledger units; positive is a surplus.
    TradeBalance,
    /// Enacted / observed statuses, 0 or 1.
    RedemptionSuspended,
    RepresentationInForce,
    PeaceInForce,
    WorksAuthorized,
    FederalCustomsInForce,
    /// Nonnegative counts or shortfalls. TreasuryDeficit is not gross debt.
    Petitions,
    TariffDisputes,
    BoundaryClaims,
    RailClaims,
    SurveyDisputes,
    TreasuryDeficit,
    FoodShortfall,
    SanitationBacklog,
    ContractsPending,
    ClearingArrears,
}
impl Metric {
    fn valid(self, n: i64) -> bool {
        match self {
            Self::DiplomaticStrain | Self::Unrest | Self::WithdrawalPressure => {
                (0..=100).contains(&n)
            }
            Self::TradeBalance => true,
            Self::RedemptionSuspended
            | Self::RepresentationInForce
            | Self::PeaceInForce
            | Self::WorksAuthorized
            | Self::FederalCustomsInForce => n == 0 || n == 1,
            _ => n >= 0,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    pub continent: Continent,
    pub scope: String,
    pub first_year: u16,
    pub last_year: u16,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compare {
    AtLeast,
    Below,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub metric: Metric,
    pub op: Compare,
    pub value: i64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    AccountsAudit,
    Survey,
    ReliefDelivery,
    ClericalService,
    Sanitation,
    ConferenceService,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Demand {
    Power,
    Treatment,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proposal {
    TradeAgreement,
    NonAggression,
}
/// Closed whitelist: a payment always debits an existing treasury against a
/// verified supplier's open claim. A diplomatic intent is not an enacted treaty.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Payment { service: Service, centimes: i64 },
    FactionDemand { meter: Demand, points: u8 },
    DiplomaticIntent { proposal: Proposal },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptionDef {
    pub label: String,
    pub action: Action,
    pub next: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub chain: String,
    pub stage: u16,
    pub title: String,
    pub text: String,
    pub requires: Vec<String>,
    pub all: Vec<Condition>,
    #[serde(deserialize_with = "unique_map")]
    pub options: BTreeMap<String, OptionDef>,
}
fn unique_map<'de, D, V>(d: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    struct Unique<V>(std::marker::PhantomData<V>);
    impl<'de, V: Deserialize<'de>> serde::de::Visitor<'de> for Unique<V> {
        type Value = BTreeMap<String, V>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("object with unique IDs")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut m: A,
        ) -> Result<Self::Value, A::Error> {
            let mut out = BTreeMap::new();
            while let Some((key, val)) = m.next_entry()? {
                if out.insert(key, val).is_some() {
                    return Err(serde::de::Error::custom("duplicate id"));
                }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Unique(std::marker::PhantomData))
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogWire {
    version: u16,
    #[serde(deserialize_with = "unique_map")]
    chains: BTreeMap<String, Chain>,
    #[serde(deserialize_with = "unique_map")]
    events: BTreeMap<String, Event>,
}
#[derive(Clone, Debug)]
pub struct Catalog {
    version: u16,
    chains: BTreeMap<String, Chain>,
    events: BTreeMap<String, Event>,
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}
fn nonempty(s: &str) -> bool {
    !s.trim().is_empty()
}
fn different(a: &str, b: &str) -> bool {
    nonempty(a) && nonempty(b) && a != b
}
fn uniq(v: &[String]) -> bool {
    v.iter().collect::<BTreeSet<_>>().len() == v.len()
}

impl Catalog {
    pub fn embedded() -> Result<Self, String> {
        Self::parse(EMBEDDED)
    }
    pub fn parse(data: &str) -> Result<Self, String> {
        let raw: CatalogWire = serde_json::from_str(data).map_err(|e| e.to_string())?;
        let c = Self {
            version: raw.version,
            chains: raw.chains,
            events: raw.events,
        };
        c.validate()?;
        Ok(c)
    }
    pub fn events(&self) -> &BTreeMap<String, Event> {
        &self.events
    }
    pub fn chains(&self) -> &BTreeMap<String, Chain> {
        &self.chains
    }
    fn validate(&self) -> Result<(), String> {
        if self.version != 1 || self.events.is_empty() || self.chains.is_empty() {
            return Err("version or empty catalog".into());
        }
        for (k, c) in &self.chains {
            if !id(k)
                || !id(&c.scope)
                || !(1900..=1915).contains(&c.first_year)
                || !(c.first_year..=1915).contains(&c.last_year)
            {
                return Err(format!("bad chain {k}"));
            }
            if self
                .events
                .values()
                .filter(|e| &e.chain == k && e.stage == 0)
                .count()
                != 1
            {
                return Err(format!("expected one entry: {k}"));
            }
        }
        for (k, e) in &self.events {
            if !id(k)
                || !self.chains.contains_key(&e.chain)
                || e.all.is_empty()
                || !nonempty(&e.title)
                || !nonempty(&e.text)
                || e.options.len() < 2
                || !uniq(&e.requires)
                || (e.stage == 0) != e.requires.is_empty()
            {
                return Err(format!("bad event {k}"));
            }
            if e.all.iter().any(|p| !p.metric.valid(p.value)) {
                return Err(format!("invalid gate {k}"));
            }
            for prev in &e.requires {
                let parent = self
                    .events
                    .get(prev)
                    .ok_or_else(|| format!("unknown prerequisite {prev}"))?;
                if !parent.options.values().any(|o| o.next.contains(k)) {
                    return Err(format!("unreachable edge {prev}/{k}"));
                }
            }
            for (oid, o) in &e.options {
                if !id(oid) || !nonempty(&o.label) || !uniq(&o.next) {
                    return Err(format!("bad option {k}/{oid}"));
                }
                match o.action {
                    Action::Payment { centimes, .. } if centimes <= 0 => {
                        return Err(format!("nonpositive payment {k}"))
                    }
                    Action::FactionDemand { points, .. } if !(1..=100).contains(&points) => {
                        return Err(format!("invalid demand {k}"))
                    }
                    _ => (),
                }
                for next in &o.next {
                    let other = self
                        .events
                        .get(next)
                        .ok_or_else(|| format!("unknown successor {next}"))?;
                    // Strictly increasing stage proves acyclicity; incoming edges must be declared both ways.
                    if e.chain != other.chain
                        || other.stage <= e.stage
                        || !other.requires.contains(k)
                    {
                        return Err(format!("cyclic, cross-chain or one-way edge {k}/{next}"));
                    }
                }
            }
        }
        Ok(())
    }
}
/// Supplied by the local world adapter for one authorized scope, not derived
/// from a nation-wide flag. A service claim records actual unpaid performance.
#[derive(Clone, Debug, Default)]
pub struct District {
    pub authority: String,
    pub treasury_account: String,
    pub available_centimes: i64,
    pub claims: BTreeMap<Service, Claim>,
    pub faction: Option<(String, u16)>,
    pub diplomatic_pair: Option<(String, String)>,
    pub facts: BTreeMap<Metric, i64>,
}
#[derive(Clone, Debug)]
pub struct Claim {
    pub id: String,
    pub payee_account: String,
    pub unpaid_centimes: i64,
}
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub year: u16,
    pub day: u32,
    pub scopes: BTreeMap<String, District>,
}
/// Bindings correspond to formal_ledger.transfer, org_core::Organizations::advance,
/// and InitialWorld::submit_proposal respectively. No dependency on the host loop.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Transfer {
        payer: String,
        payee: String,
        claim: String,
        centimes: i64,
        service: Service,
    },
    AdvanceDemand {
        organization: String,
        slot: u16,
        meter: Demand,
        points: u8,
    },
    SubmitProposal {
        issuer: String,
        other: String,
        proposal: Proposal,
    },
}
impl District {
    fn resolve(&self, a: &Action) -> Option<Command> {
        match *a {
            Action::Payment { service, centimes } => {
                let c = self.claims.get(&service)?;
                (centimes > 0
                    && different(&self.treasury_account, &c.payee_account)
                    && nonempty(&c.id)
                    && c.unpaid_centimes >= centimes
                    && self.available_centimes >= centimes)
                    .then(|| Command::Transfer {
                        payer: self.treasury_account.clone(),
                        payee: c.payee_account.clone(),
                        claim: c.id.clone(),
                        centimes,
                        service,
                    })
            }
            Action::FactionDemand { meter, points } => {
                let (org, slot) = self.faction.as_ref()?;
                nonempty(org).then(|| Command::AdvanceDemand {
                    organization: org.clone(),
                    slot: *slot,
                    meter,
                    points,
                })
            }
            Action::DiplomaticIntent { proposal } => {
                let (a, b) = self.diplomatic_pair.as_ref()?;
                different(a, b).then(|| Command::SubmitProposal {
                    issuer: a.clone(),
                    other: b.clone(),
                    proposal,
                })
            }
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub option: String,
    pub actor: String,
    pub day: u32,
    pub year: u16,
    pub receipt: String,
}
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JournalWire {
    #[serde(deserialize_with = "unique_map")]
    decisions: BTreeMap<String, Decision>,
}
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Journal {
    decisions: BTreeMap<String, Decision>,
}
impl Journal {
    pub fn decisions(&self) -> &BTreeMap<String, Decision> {
        &self.decisions
    }
}
/// Implement this contract against the authoritative adapter, not a UI preview.
/// Atomically authorize and recheck world state, perform the exact command,
/// persist its unique receipt key and event + choice + actor identity.
/// Replaying the identical identity must succeed without re-spending;
/// any error (including conflicting choice for an event) must have no side effects.
/// Commit the journal alongside the host world in the same save transaction.
pub trait Settlement {
    fn commit(
        &mut self,
        receipt: &str,
        event: &str,
        option: &str,
        actor: &str,
        day: u32,
        command: &Command,
    ) -> Result<(), String>;
}
impl Catalog {
    fn open(&self, k: &str, e: &Event, w: &Snapshot, j: &Journal, actor: &str) -> bool {
        let c = &self.chains[&e.chain];
        let Some(d) = w.scopes.get(&c.scope) else {
            return false;
        };
        nonempty(actor)
            && actor == d.authority
            && (c.first_year..=c.last_year).contains(&w.year)
            && !j.decisions.contains_key(k)
            && !j
                .decisions
                .keys()
                .filter_map(|id| self.events.get(id))
                .any(|other| other.chain == e.chain && other.stage == e.stage)
            && e.requires.iter().all(|pid| {
                j.decisions.get(pid).is_some_and(|prev| {
                    prev.day <= w.day
                        && prev.year <= w.year
                        && self.events[pid]
                            .options
                            .get(&prev.option)
                            .is_some_and(|o| o.next.iter().any(|n| n == k))
                })
            })
            && e.all.iter().all(|p| {
                d.facts.get(&p.metric).is_some_and(|&v| {
                    p.metric.valid(v)
                        && match p.op {
                            Compare::AtLeast => v >= p.value,
                            Compare::Below => v < p.value,
                        }
                })
            })
    }
    /// Lists only actionable choices, in stable event and option ID order.
    pub fn offers(&self, w: &Snapshot, j: &Journal, actor: &str) -> BTreeMap<String, Vec<String>> {
        self.events
            .iter()
            .filter(|(k, e)| self.open(k, e, w, j, actor))
            .filter_map(|(k, e)| {
                let d = &w.scopes[&self.chains[&e.chain].scope];
                let choices: Vec<_> = e
                    .options
                    .iter()
                    .filter(|(_, o)| d.resolve(&o.action).is_some())
                    .map(|(i, _)| i.clone())
                    .collect();
                (!choices.is_empty()).then(|| (k.clone(), choices))
            })
            .collect()
    }
    pub fn choose(
        &self,
        w: &Snapshot,
        j: &mut Journal,
        actor: &str,
        event: &str,
        option: &str,
        host: &mut impl Settlement,
    ) -> Result<Command, String> {
        let e = self.events.get(event).ok_or("unknown event")?;
        if !self.open(event, e, w, j, actor) {
            return Err("not eligible".into());
        }
        let choice = e.options.get(option).ok_or("unknown option")?;
        let cmd = w.scopes[&self.chains[&e.chain].scope]
            .resolve(&choice.action)
            .ok_or("no actionable binding or insufficient funds")?;
        let receipt = format!("events_v2:{event}");
        host.commit(&receipt, event, option, actor, w.day, &cmd)?;
        j.decisions.insert(
            event.into(),
            Decision {
                option: option.into(),
                actor: actor.into(),
                day: w.day,
                year: w.year,
                receipt,
            },
        );
        Ok(cmd)
    }
    pub fn restore_journal(&self, bytes: &[u8]) -> Result<Journal, String> {
        let raw: JournalWire = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        let j = Journal {
            decisions: raw.decisions,
        };
        let mut stages = BTreeSet::new();
        let mut receipts = BTreeSet::new();
        for (k, d) in &j.decisions {
            let e = self.events.get(k).ok_or("unknown restored event")?;
            let c = &self.chains[&e.chain];
            if !e.options.contains_key(&d.option)
                || !nonempty(&d.actor)
                || d.receipt != format!("events_v2:{k}")
                || !stages.insert((&e.chain, e.stage))
                || !receipts.insert(&d.receipt)
                || !(c.first_year..=c.last_year).contains(&d.year)
            {
                return Err(format!("invalid restored decision {k}"));
            }
            for parent in &e.requires {
                if !j.decisions.get(parent).is_some_and(|x| {
                    x.day <= d.day
                        && x.year <= d.year
                        && self.events[parent]
                            .options
                            .get(&x.option)
                            .is_some_and(|o| o.next.contains(k))
                }) {
                    return Err(format!("missing restored path {parent}/{k}"));
                }
            }
        }
        Ok(j)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    const ROOT: &str = "yangtze.agenda";
    const HIGH: &str = "yangtze.strain";
    const LOW: &str = "yangtze.accord";
    fn fixture() -> (Catalog, Snapshot, Journal, Bank) {
        let c = Catalog::embedded().unwrap();
        let d = District {
            authority: "mandated_person".into(),
            treasury_account: "treasury".into(),
            available_centimes: 1000,
            claims: [(
                Service::ConferenceService,
                Claim {
                    id: "conference_ledger_claim".into(),
                    payee_account: "clerks".into(),
                    unpaid_centimes: 360,
                },
            )]
            .into(),
            diplomatic_pair: Some(("regional_government".into(), "treaty_partner".into())),
            faction: Some(("province_assembly".into(), 2)),
            facts: [
                (Metric::DiplomaticStrain, 40),
                (Metric::Petitions, 1),
                (Metric::Unrest, 54),
                (Metric::TreasuryDeficit, 0),
                (Metric::FoodShortfall, 0),
            ]
            .into(),
        };
        let scope = c.chains["yangtze"].scope.clone();
        (
            c,
            Snapshot {
                year: 1900,
                day: 12,
                scopes: [(scope, d)].into(),
            },
            Journal::default(),
            Bank::new(),
        )
    }
    fn district(w: &mut Snapshot) -> &mut District {
        w.scopes.get_mut("lower_yangtze_viceroyalties").unwrap()
    }
    /// In-memory stand-in for a local ledger/organizations/diplomacy adapter.
    /// Transfer is validated against the current account/claim, not the preview.
    struct Bank {
        cash: BTreeMap<String, i64>,
        claim: i64,
        log: BTreeMap<String, (String, String, Command)>,
    }
    impl Bank {
        fn new() -> Self {
            Self {
                cash: [("treasury".into(), 1000), ("clerks".into(), 250)].into(),
                claim: 360,
                log: BTreeMap::new(),
            }
        }
    }
    impl Settlement for Bank {
        fn commit(
            &mut self,
            key: &str,
            event: &str,
            option: &str,
            actor: &str,
            _day: u32,
            cmd: &Command,
        ) -> Result<(), String> {
            if key != format!("events_v2:{event}") || actor != "mandated_person" {
                return Err("authority or key".into());
            }
            let transaction = (option.to_owned(), actor.to_owned(), cmd.clone());
            if let Some(old) = self.log.get(key) {
                return if old == &transaction {
                    Ok(())
                } else {
                    Err("replay conflict".into())
                };
            }
            if let Command::Transfer {
                payer,
                payee,
                claim,
                centimes,
                ..
            } = cmd
            {
                if claim != "conference_ledger_claim"
                    || self.claim < *centimes
                    || self.cash.get(payer).copied().unwrap_or(-1) < *centimes
                    || !self.cash.contains_key(payee)
                {
                    return Err("no settled backing".into());
                }
                *self.cash.get_mut(payer).unwrap() -= *centimes;
                *self.cash.get_mut(payee).unwrap() += *centimes;
                self.claim -= *centimes;
            }
            self.log.insert(key.into(), transaction);
            Ok(())
        }
    }
    fn mutate(f: impl FnOnce(&mut Value)) -> Result<Catalog, String> {
        let mut v: Value = serde_json::from_str(EMBEDDED).unwrap();
        f(&mut v);
        Catalog::parse(&v.to_string())
    }

    #[test]
    fn opening_and_every_historical_window_still_require_observed_facts() {
        let (c, mut snapshot, journal, _) = fixture();
        let actor = "mandated_person";
        let mut empty = district(&mut snapshot).clone();
        empty.facts.clear();
        for chain in c.chains.values() {
            snapshot.scopes.insert(chain.scope.clone(), empty.clone());
        }
        for year in 1900..=1915 {
            snapshot.year = year;
            assert!(c.offers(&snapshot, &journal, actor).is_empty(), "{year}");
        }
        snapshot.year = 1900;
        for (id, chain) in c.chains() {
            let (entry, event) = c.events().iter()
                .find(|(_, e)| &e.chain == id && e.stage == 0).unwrap();
            for predicate in &event.all {
                let n = match predicate.op {
                    Compare::AtLeast => predicate.value,
                    Compare::Below => predicate.value - 1,
                };
                snapshot.scopes.get_mut(&chain.scope).unwrap().facts.insert(predicate.metric, n);
            }
            if chain.first_year > 1900 {
                assert!(!c.open(entry, event, &snapshot, &journal, actor), "{entry}");
            }
        }
    }

    #[test]
    fn every_catalog_payment_requires_cash_and_an_actual_open_claim() {
        let c = Catalog::embedded().unwrap();
        let mut count = 0;
        for e in c.events().values() {
            for option in e.options.values() {
                let Action::Payment { service, centimes } = option.action else { continue };
                count += 1;
                let mut d = District {
                    treasury_account: "treasury".into(),
                    available_centimes: centimes,
                    ..District::default()
                };
                assert!(d.resolve(&option.action).is_none());
                d.claims.insert(service, Claim {
                    id: "execution-receipt".into(),
                    payee_account: "supplier".into(),
                    unpaid_centimes: centimes,
                });
                let command = Command::Transfer {
                    payer: "treasury".into(),
                    payee: "supplier".into(),
                    claim: "execution-receipt".into(),
                    centimes,
                    service,
                };
                assert_eq!(d.resolve(&option.action), Some(command));
                d.available_centimes -= 1;
                assert!(d.resolve(&option.action).is_none());
                d.available_centimes += 1;
                d.claims.get_mut(&service).unwrap().unpaid_centimes -= 1;
                assert!(d.resolve(&option.action).is_none());
            }
        }
        assert_eq!(count, 40);
    }

    #[test]
    fn catalog_cannot_reintroduce_chain_provenance_or_editorial_text() {
        for key in ["source", "source_title", "historical_context", "historical_basis",
                    "citation", "reference", "dev_note", "audit_note"] {
            assert!(mutate(|v| v["chains"]["yangtze"][key] = json!("editorial")).is_err());
        }
        let value: Value = serde_json::from_str(EMBEDDED).unwrap();
        fn check(v: &Value) {
            match v {
                Value::String(s) => {
                    for forbidden in ["仅供参考", "模型估计", "待人工复核", "待核", "史实原型",
                                      "按原始普查", "未强行细分", "按当年资料", "玩家", "自动"] {
                        assert!(!s.contains(forbidden), "editorial text: {s}");
                    }
                }
                Value::Array(a) => a.iter().for_each(check),
                Value::Object(m) => m.values().for_each(check),
                _ => {}
            }
        }
        check(&value);
    }

    #[test]
    fn whole_catalog_covers_six_continents_and_all_options() {
        let c = Catalog::embedded().unwrap();
        assert_eq!((c.events.len(), c.chains.len()), (39, 13));
        assert_eq!(
            c.chains
                .values()
                .map(|x| x.continent)
                .collect::<BTreeSet<_>>()
                .len(),
            6
        );
        assert_eq!(
            c.events.values().map(|e| e.options.len()).sum::<usize>(),
            78
        );
    }
    #[test]
    fn never_fires_on_a_date_or_missing_facts() {
        let (c, mut w, j, _) = fixture();
        district(&mut w).facts.clear();
        assert!(c.offers(&w, &j, "mandated_person").is_empty())
    }
    #[test]
    fn out_of_window_and_unauthorized_are_invisible() {
        let (c, mut w, j, _) = fixture();
        assert!(c.offers(&w, &j, "outsider").is_empty());
        w.year = 1915;
        assert!(c.offers(&w, &j, "mandated_person").is_empty())
    }
    #[test]
    fn another_districts_facts_do_not_leak() {
        let (c, mut w, j, _) = fixture();
        let d = w.scopes.remove("lower_yangtze_viceroyalties").unwrap();
        w.scopes.insert("unrelated_port".into(), d);
        assert!(c.offers(&w, &j, "mandated_person").is_empty());
    }
    #[test]
    fn both_sides_of_boundary_and_cannot_choose_sibling_later() {
        let (c, mut w, mut j, mut bank) = fixture();
        let actor = "mandated_person";
        assert!(!c.offers(&w, &j, actor).contains_key(LOW));
        c.choose(&w, &mut j, actor, ROOT, "refer", &mut bank)
            .unwrap();
        assert!(c.offers(&w, &j, actor).contains_key(LOW));
        district(&mut w).facts.insert(Metric::Unrest, 55);
        let v = c.offers(&w, &j, actor);
        assert!(v.contains_key(HIGH) && !v.contains_key(LOW));
        c.choose(&w, &mut j, actor, HIGH, "local", &mut bank)
            .unwrap();
        district(&mut w).facts.insert(Metric::Unrest, 1);
        assert!(!c.offers(&w, &j, actor).contains_key(LOW));
    }
    #[test]
    fn unwritten_choice_edge_blocks_followup_even_when_world_gate_matches() {
        let (c, mut w, mut j, mut b) = fixture();
        c.choose(&w, &mut j, "mandated_person", ROOT, "local", &mut b)
            .unwrap();
        district(&mut w).facts.insert(Metric::Unrest, 70);
        assert!(!c.offers(&w, &j, "mandated_person").contains_key(HIGH))
    }
    #[test]
    fn parallel_stable_reform_requires_grain_and_no_deficit() {
        let (c, mut w, mut j, mut b) = fixture();
        c.choose(&w, &mut j, "mandated_person", ROOT, "refer", &mut b)
            .unwrap();
        district(&mut w).facts.remove(&Metric::FoodShortfall);
        assert!(!c.offers(&w, &j, "mandated_person").contains_key(LOW));
        district(&mut w).facts.insert(Metric::FoodShortfall, 0);
        district(&mut w).facts.insert(Metric::TreasuryDeficit, 1);
        assert!(!c.offers(&w, &j, "mandated_person").contains_key(LOW))
    }
    #[test]
    fn invalid_boolean_observation_is_not_true() {
        let (c, mut w, j, _) = fixture();
        let mut d = district(&mut w).clone();
        d.facts = [
            (Metric::FederalCustomsInForce, 2),
            (Metric::TariffDisputes, 1),
        ]
        .into();
        w.year = 1902;
        w.scopes.insert(c.chains["australia"].scope.clone(), d);
        assert!(!c
            .offers(&w, &j, "mandated_person")
            .contains_key("australia.agenda"));
    }
    #[test]
    fn dangling_links_rejected_both_directions() {
        assert!(mutate(
            |v| v["events"][ROOT]["options"]["refer"]["next"][0] = json!("never.exists")
        )
        .is_err());
        assert!(mutate(|v| v["events"][LOW]["requires"][0] = json!("never.exists")).is_err())
    }
    #[test]
    fn cycle_and_cross_chain_rejected() {
        assert!(mutate(|v| {
            v["events"][HIGH]["options"]["refer"]["next"] = json!([ROOT]);
            v["events"][ROOT]["requires"] = json!([HIGH]);
        })
        .is_err());
        assert!(mutate(|v| v["events"][HIGH]["chain"] = json!("canal")).is_err())
    }
    #[test]
    fn magic_buff_mint_and_hidden_fields_rejected() {
        for action in [
            json!({"kind":"global_output_bonus","percent":20}),
            json!({"kind":"mint","centimes":700}),
            json!({"kind":"payment","service":"survey","centimes":1,"create_goods":true}),
            json!({"kind":"payment","service":"survey","centimes":0}),
        ] {
            assert!(mutate(|v| v["events"][ROOT]["options"]["refer"]["action"] = action).is_err())
        }
    }
    #[test]
    fn duplicate_ids_and_date_only_definition_rejected() {
        assert!(Catalog::parse(&EMBEDDED.replacen(
            "\"yangtze\": {",
            "\"yangtze\": {}, \"yangtze\": {",
            1
        ))
        .is_err());
        assert!(mutate(|v| v["events"][ROOT]["all"] = json!([])).is_err())
    }
    #[test]
    fn absent_unpaid_or_self_claim_never_offered() {
        let (c, mut w, j, _) = fixture();
        let actor = "mandated_person";
        let d = district(&mut w);
        d.claims
            .get_mut(&Service::ConferenceService)
            .unwrap()
            .payee_account = "treasury".into();
        assert!(!c.offers(&w, &j, actor)[ROOT].contains(&"refer".into()));
        let d = district(&mut w);
        let cl = d.claims.get_mut(&Service::ConferenceService).unwrap();
        cl.payee_account = "clerks".into();
        cl.unpaid_centimes = 359;
        assert_eq!(c.offers(&w, &j, actor)[ROOT], ["local"]);
        district(&mut w).claims.clear();
        assert_eq!(c.offers(&w, &j, actor)[ROOT], ["local"])
    }
    #[test]
    fn full_funded_payment_conserved_and_not_replayed() {
        let (c, w, mut j, mut b) = fixture();
        let actor = "mandated_person";
        let before: i64 = b.cash.values().sum();
        c.choose(&w, &mut j, actor, ROOT, "refer", &mut b).unwrap();
        assert_eq!(b.cash["treasury"], 640);
        assert_eq!(b.cash["clerks"], 610);
        assert_eq!(b.cash.values().sum::<i64>(), before);
        assert_eq!(b.claim, 0);
        let bytes = serde_json::to_vec(&j).unwrap();
        let mut restored = c.restore_journal(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&restored).unwrap(), bytes);
        assert!(c
            .choose(&w, &mut restored, actor, ROOT, "refer", &mut b)
            .is_err());
        assert_eq!(b.log.len(), 1);
        // A host replay at the crash boundary must also be idempotent.
        let mut lost_journal = Journal::default();
        c.choose(&w, &mut lost_journal, actor, ROOT, "refer", &mut b)
            .unwrap();
        assert_eq!(lost_journal, j);
        assert_eq!(b.cash["treasury"], 640);
    }
    #[test]
    fn unfunded_live_host_rejects_stale_preview_atomically() {
        let (c, w, mut j, mut b) = fixture();
        b.cash.insert("treasury".into(), 359);
        assert!(c
            .choose(&w, &mut j, "mandated_person", ROOT, "refer", &mut b)
            .is_err());
        assert!(j.decisions.is_empty() && b.log.is_empty());
        assert_eq!((b.cash["clerks"], b.claim), (250, 360))
    }
    #[test]
    fn corrupt_save_rejected() {
        let (c, w, mut j, mut b) = fixture();
        c.choose(&w, &mut j, "mandated_person", ROOT, "refer", &mut b)
            .unwrap();
        let mut row = j.decisions.remove(ROOT).unwrap();
        row.receipt = format!("events_v2:{LOW}");
        j.decisions.insert(LOW.into(), row);
        assert!(c.restore_journal(&serde_json::to_vec(&j).unwrap()).is_err())
    }
    #[test]
    fn proposals_are_requests_not_treaties() {
        let (c, w, mut j, mut b) = fixture();
        c.choose(&w, &mut j, "mandated_person", ROOT, "refer", &mut b)
            .unwrap();
        assert_eq!(
            c.choose(&w, &mut j, "mandated_person", LOW, "refer", &mut b)
                .unwrap(),
            Command::SubmitProposal {
                issuer: "regional_government".into(),
                other: "treaty_partner".into(),
                proposal: Proposal::TradeAgreement
            }
        )
    }
    #[test]
    fn offering_order_is_deterministic() {
        let (c, mut w, j, _) = fixture();
        let mut d = district(&mut w).clone();
        d.facts = [(Metric::WorksAuthorized, 1), (Metric::ContractsPending, 1)].into();
        w.scopes.insert("panama_isthmian_works".into(), d);
        w.year = 1901; // Use two contemporaneous scopes; reverse their insertion order.
        let mut au = district(&mut w).clone();
        au.facts = [
            (Metric::FederalCustomsInForce, 1),
            (Metric::TariffDisputes, 1),
        ]
        .into();
        w.scopes.insert(c.chains["australia"].scope.clone(), au);
        let before = c.offers(&w, &j, "mandated_person");
        w.scopes = w.scopes.into_iter().rev().collect();
        let second = c.offers(&w, &j, "mandated_person");
        assert_eq!(
            serde_json::to_vec(&before).unwrap(),
            serde_json::to_vec(&second).unwrap()
        );
        assert_eq!(
            before.keys().map(String::as_str).collect::<Vec<_>>(),
            ["australia.agenda", ROOT]
        );
        assert_eq!(before[ROOT], ["local", "refer"]);
    }

    #[test]
    fn each_branch_is_reachable_through_its_real_parent_definition() {
        let c = Catalog::embedded().unwrap();
        fn satisfy(d: &mut District, e: &Event) {
            for p in &e.all {
                let val = match p.op {
                    Compare::AtLeast => p.value,
                    Compare::Below => p.value - 1,
                };
                assert!(p.metric.valid(val));
                d.facts.insert(p.metric, val);
            }
        }
        struct NoMoney;
        impl Settlement for NoMoney {
            fn commit(
                &mut self,
                _: &str,
                _: &str,
                _: &str,
                _: &str,
                _: u32,
                _: &Command,
            ) -> Result<(), String> {
                Ok(())
            }
        }
        for (k, e) in &c.events {
            let ch = &c.chains[&e.chain];
            let (_, mut w, mut j, _) = fixture();
            let mut d = district(&mut w).clone();
            for svc in [
                Service::AccountsAudit,
                Service::Survey,
                Service::ReliefDelivery,
                Service::ClericalService,
                Service::Sanitation,
                Service::ConferenceService,
            ] {
                d.claims.insert(
                    svc,
                    Claim {
                        id: format!("claim:{svc:?}"),
                        payee_account: "supplier".into(),
                        unpaid_centimes: 1000,
                    },
                );
            }
            w.year = ch.first_year;
            w.scopes.clear();
            w.scopes.insert(ch.scope.clone(), d);
            for parent in &e.requires {
                satisfy(w.scopes.get_mut(&ch.scope).unwrap(), &c.events[parent]);
                let opt = c.events[parent]
                    .options
                    .iter()
                    .find(|(_, o)| o.next.contains(k))
                    .unwrap()
                    .0;
                c.choose(&w, &mut j, "mandated_person", parent, opt, &mut NoMoney)
                    .unwrap();
            }
            satisfy(w.scopes.get_mut(&ch.scope).unwrap(), e);
            assert_eq!(
                c.offers(&w, &j, "mandated_person").get(k).unwrap().len(),
                e.options.len(),
                "{k}"
            );
        }
    }
}
