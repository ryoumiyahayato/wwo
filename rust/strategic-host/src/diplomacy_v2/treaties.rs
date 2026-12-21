//! All dates are Gregorian YYYYMMDD. Rights, duties and payable certificates are
//! *queries*: no unit movements, shipment mutations or money creation here.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const OPENING: u32 = 19000101;
const SEED: &str = include_str!("../../../../data/diplomacy_v2/treaties_1900.json");
const POLITIES: &str =
    include_str!("../../../../data/world_map/historical/political_units_1900.json");
const GOODS: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");

type Id = String;
type Set = BTreeSet<Id>;
fn valid_date(n: u32) -> bool {
    let (y, m, d) = (n / 10000, n / 100 % 100, n % 100);
    let end = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => 0,
    };
    (1..=9999).contains(&y) && d > 0 && d <= end
}
fn pair<'a>(a: &'a str, b: &'a str, x: &str, y: &str) -> bool {
    (a == x && b == y) || (a == y && b == x)
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Posture {
    Defense,
    Offense,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    Transit,
    Supply,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Land,
    Sea,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Export {
    Good(Id),
    Technology(Id),
    Equipment(Id),
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Clause {
    Alliance {
        helper: Id,
        principal: Id,
        posture: Posture,
        #[serde(default)]
        opponent: Option<Id>,
        #[serde(default)]
        backed_by: Option<Id>,
        #[serde(default)]
        unprovoked: bool,
        #[serde(default)]
        on_request: bool,
        #[serde(default)]
        required_fact: Option<Id>,
        #[serde(default)]
        min_outside_great_powers: u8,
    },
    Access {
        grantor: Id,
        visitor: Id,
        right: Right,
    },
    DutyFree {
        importer: Id,
        origin: Id,
        good: Id,
    },
    CustomsUnion {
        a: Id,
        b: Id,
    },
    Mfn {
        importer: Id,
        origin: Id,
    },
    /// Unenumerated, taxable items only. Specific schedules never fall back to this rate.
    UnenumeratedCap {
        importer: Id,
        origin: Id,
        bp: u16,
    },
    SpecificCap {
        importer: Id,
        origin: Id,
        good: Id,
        grade: Id,
        unit: Id,
        amount: u32,
    },
    Embargo {
        exporter: Id,
        destination: Id,
        item: Export,
    },
    /// Abstract game-network edge identifier only; not a physical interdiction model.
    Blockade {
        issuer: Id,
        target: Id,
        edge: Id,
        mode: Mode,
    },
    AnnualPayable {
        payer: Id,
        payee: Id,
        denomination: Id,
        amount: u64,
        total_installments: u16,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Treaty {
    pub id: Id,
    pub title: String,
    pub signed: u32,
    /// First modeled day of operation, not a claim that ratification occurred on this date.
    pub modeled_from: u32,
    pub until_exclusive: Option<u32>,
    pub parties: Set,
    pub clauses: BTreeSet<Clause>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seed {
    version: u8,
    as_of: u32,
    instruments: Vec<Treaty>,
}
pub struct Registry {
    pub sovereigns: Set,
    pub goods: Set,
}
impl Registry {
    pub fn canonical() -> Result<Self, String> {
        #[derive(Deserialize)]
        struct P {
            id: String,
            status: String,
        }
        #[derive(Deserialize)]
        struct Ps {
            units: Vec<P>,
        }
        #[derive(Deserialize)]
        struct G {
            commodity_id: String,
        }
        #[derive(Deserialize)]
        struct Gs {
            commodities: Vec<G>,
        }
        let p: Ps = serde_json::from_str(POLITIES).map_err(|e| e.to_string())?;
        let g: Gs = serde_json::from_str(GOODS).map_err(|e| e.to_string())?;
        let sovereigns: Set = p
            .units
            .into_iter()
            .filter(|p| p.status == "sovereign")
            .map(|p| p.id)
            .collect();
        let goods: Set = g.commodities.into_iter().map(|g| g.commodity_id).collect();
        if (sovereigns.len(), goods.len()) != (53, 67) {
            return Err("canonical catalogs changed".into());
        }
        Ok(Self { sovereigns, goods })
    }
}
impl Treaty {
    pub fn validate(&self, r: &Registry) -> Result<(), String> {
        let p = &self.parties;
        if self.id.is_empty()
            || self.title.trim().is_empty()
            || !valid_date(self.signed)
            || !valid_date(self.modeled_from)
            || self.signed > self.modeled_from
            || self
                .until_exclusive
                .is_some_and(|d| !valid_date(d) || d <= self.modeled_from)
            || p.len() < 2
            || !p.is_subset(&r.sovereigns)
            || self.clauses.is_empty()
        {
            return Err(format!("invalid treaty: {}", self.id));
        }
        let both = |a: &Id, b: &Id| a != b && p.contains(a) && p.contains(b);
        // A sanction target need not consent; its issuer must be a party.
        let target = |a: &Id, b: &Id| a != b && p.contains(a) && r.sovereigns.contains(b);
        for c in &self.clauses {
            let ok = match c {
                Clause::Alliance {
                    helper,
                    principal,
                    opponent,
                    backed_by,
                    required_fact,
                    min_outside_great_powers,
                    ..
                } => {
                    both(helper, principal)
                        && opponent
                            .iter()
                            .chain(backed_by)
                            .all(|v| r.sovereigns.contains(v) && !p.contains(v))
                        && required_fact.as_ref().is_none_or(|v| !v.is_empty())
                        && usize::from(*min_outside_great_powers) <= r.sovereigns.len() - p.len()
                }
                Clause::Access {
                    grantor: a,
                    visitor: b,
                    ..
                }
                | Clause::CustomsUnion { a, b }
                | Clause::Mfn {
                    importer: a,
                    origin: b,
                } => both(a, b),
                Clause::UnenumeratedCap {
                    importer,
                    origin,
                    bp,
                } => both(importer, origin) && *bp <= 10000,
                Clause::DutyFree {
                    importer,
                    origin,
                    good,
                } => both(importer, origin) && r.goods.contains(good),
                Clause::SpecificCap {
                    importer,
                    origin,
                    good,
                    grade,
                    unit,
                    amount,
                } => {
                    both(importer, origin)
                        && r.goods.contains(good)
                        && !grade.is_empty()
                        && !unit.is_empty()
                        && *amount > 0
                }
                Clause::Embargo {
                    exporter,
                    destination,
                    item,
                } => {
                    target(exporter, destination)
                        && match item {
                            Export::Good(g) => r.goods.contains(g),
                            Export::Technology(g) | Export::Equipment(g) => !g.is_empty(),
                        }
                }
                Clause::Blockade {
                    issuer,
                    target: t,
                    edge,
                    ..
                } => target(issuer, t) && !edge.is_empty(),
                Clause::AnnualPayable {
                    payer,
                    payee,
                    amount,
                    denomination,
                    total_installments,
                } => {
                    both(payer, payee)
                        && *amount > 0
                        && *total_installments > 0
                        && !denomination.is_empty()
                }
            };
            if !ok {
                return Err(format!("invalid clause in {}: {:?}", self.id, c));
            }
        }
        if self
            .clauses
            .iter()
            .filter(|c| matches!(c, Clause::AnnualPayable { .. }))
            .count()
            > 1
        {
            return Err("one installment series per instrument".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AidCall {
    pub principal: Id,
    pub posture: Posture,
    pub opponents: Set,
    pub backers: Set,
    /// Great-power participants in the attack, not an unverified headcount.
    pub attacking_great_powers: Set,
    pub unprovoked: bool,
    pub requested: bool,
    pub facts: Set,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TariffClass {
    UnenumeratedTaxable,
    ScheduleListed,
    Unknown,
    DutyFree,
}
/// Only comparable unconditional third-country duties enter the MFN calculation.
/// Scope is explicit so a union-only, stale or different product observation cannot leak.
pub struct ComparableRate<'a> {
    pub as_of: u32,
    pub importer: &'a str,
    pub origin: &'a str,
    pub good: &'a str,
    pub ordinary_like_goods: bool,
    pub bp: u16,
}
pub struct Import<'a> {
    pub importer: &'a str,
    pub origin: &'a str,
    pub good: &'a str,
    pub class: TariffClass,
    pub free_circulation: bool,
    pub grade: Option<&'a str>,
    pub base_bp: Option<u16>,
    pub comparisons: &'a [ComparableRate<'a>],
}
/// Flags describe current treaty entitlement, not a price or a permission to ship.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CommercialTerms {
    pub has_commercial_clause: bool,
    pub most_favoured_nation: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DutyQuote {
    pub ad_valorem_bp: Option<u16>,
    /// Unit-specific upper bounds, never added to an ad-valorem rate. If both
    /// exist the caller needs quantity, grade and valuation to compare amounts.
    pub specific_caps: BTreeMap<Id, u32>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificate {
    pub instrument: Id,
    pub year: u16,
    pub sequence: u16,
    pub payer: Id,
    pub payee: Id,
    pub denomination: Id,
    pub amount: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    version: u8,
    day: u32,
    instruments: BTreeMap<Id, Treaty>,
    repudiations: BTreeMap<Id, BTreeMap<Id, u32>>,
    credit: BTreeMap<Id, i32>,
    certificates: BTreeMap<Id, BTreeMap<u16, Certificate>>,
}
impl Ledger {
    pub fn opening() -> Result<Self, String> {
        Self::load_opening(SEED)
    }
    pub fn load_opening(json: &str) -> Result<Self, String> {
        let s: Seed = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if s.version != 1 || s.as_of != OPENING || s.instruments.is_empty() {
            return Err("invalid 1900 opening".into());
        }
        let r = Registry::canonical()?;
        let mut b = Self {
            version: 1,
            day: OPENING,
            instruments: BTreeMap::new(),
            repudiations: BTreeMap::new(),
            credit: BTreeMap::new(),
            certificates: BTreeMap::new(),
        };
        for t in s.instruments {
            if t.modeled_from > OPENING || t.until_exclusive.is_some_and(|d| d <= OPENING) {
                return Err(format!("not in force at opening: {}", t.id));
            }
            b.insert(t, &r)?;
        }
        Ok(b)
    }
    pub fn insert(&mut self, t: Treaty, r: &Registry) -> Result<(), String> {
        t.validate(r)?;
        if self.instruments.contains_key(&t.id) {
            return Err("duplicate treaty".into());
        }
        self.instruments.insert(t.id.clone(), t);
        Ok(())
    }
    pub fn day(&self) -> u32 {
        self.day
    }
    pub fn records(&self) -> &BTreeMap<Id, Treaty> {
        &self.instruments
    }
    pub fn advance_to(&mut self, day: u32) -> Result<(), String> {
        if !valid_date(day) || day < self.day {
            return Err("invalid date or reversal".into());
        }
        self.day = day;
        Ok(())
    }
    fn withdrawn(&self, id: &str, party: &str) -> bool {
        self.repudiations
            .get(id)
            .is_some_and(|m| m.contains_key(party))
    }
    pub fn active(&self, id: &str) -> bool {
        self.instruments.get(id).is_some_and(|t| {
            t.modeled_from <= self.day
                && t.until_exclusive.is_none_or(|d| self.day < d)
                && t.parties
                    .iter()
                    .filter(|p| !self.withdrawn(id, p))
                    .take(2)
                    .count()
                    == 2
        })
    }
    fn live(&self) -> impl Iterator<Item = (&Treaty, &Clause)> {
        self.instruments
            .values()
            .filter(|t| self.active(&t.id))
            .flat_map(|t| {
                t.clauses
                    .iter()
                    .filter(|c| {
                        let (a, b) = match c {
                            Clause::Alliance {
                                helper: a,
                                principal: b,
                                ..
                            }
                            | Clause::Access {
                                grantor: a,
                                visitor: b,
                                ..
                            }
                            | Clause::CustomsUnion { a, b }
                            | Clause::Mfn {
                                importer: a,
                                origin: b,
                            }
                            | Clause::UnenumeratedCap {
                                importer: a,
                                origin: b,
                                ..
                            }
                            | Clause::SpecificCap {
                                importer: a,
                                origin: b,
                                ..
                            }
                            | Clause::DutyFree {
                                importer: a,
                                origin: b,
                                ..
                            }
                            | Clause::AnnualPayable {
                                payer: a, payee: b, ..
                            } => (a, b),
                            Clause::Embargo { exporter, .. }
                            | Clause::Blockade {
                                issuer: exporter, ..
                            } => return !self.withdrawn(&t.id, exporter),
                        };
                        !self.withdrawn(&t.id, a) && !self.withdrawn(&t.id, b)
                    })
                    .map(move |c| (t, c))
            })
    }
    /// Game credit is not a historical treaty term: unauthorized repudiation costs
    /// 10 points once to its actor. Natural expiration is not default. Other
    /// parties to a multilateral treaty retain their bilateral obligations.
    pub fn repudiate(&mut self, id: &str, actor: &str) -> Result<(), String> {
        if !self.active(id)
            || !self.instruments[id].parties.contains(actor)
            || self.withdrawn(id, actor)
        {
            return Err("not an active party".into());
        }
        self.repudiations
            .entry(id.into())
            .or_default()
            .insert(actor.into(), self.day);
        let c = self.credit.entry(actor.into()).or_default();
        *c = c.saturating_sub(10);
        Ok(())
    }
    pub fn credit_delta(&self, party: &str) -> i32 {
        *self.credit.get(party).unwrap_or(&0)
    }
    pub fn aid_obligations(&self, call: &AidCall) -> Set {
        self.live()
            .filter_map(|(t, c)| {
                let Clause::Alliance {
                    helper,
                    principal,
                    posture,
                    opponent,
                    backed_by,
                    unprovoked,
                    on_request,
                    required_fact,
                    min_outside_great_powers,
                } = c
                else {
                    return None;
                };
                let external = call
                    .attacking_great_powers
                    .intersection(&call.opponents)
                    .filter(|s| !t.parties.contains(*s))
                    .count();
                (principal == &call.principal
                    && *posture == call.posture
                    && !call.opponents.is_empty()
                    && call.opponents.is_disjoint(&t.parties)
                    && opponent.as_ref().is_none_or(|o| call.opponents.contains(o))
                    && backed_by.as_ref().is_none_or(|o| call.backers.contains(o))
                    && (!unprovoked || call.unprovoked)
                    && (!on_request || call.requested)
                    && required_fact
                        .as_ref()
                        .is_none_or(|f| call.facts.contains(f))
                    && external >= usize::from(*min_outside_great_powers))
                .then(|| helper.clone())
            })
            .collect()
    }
    /// Importer grants these rights to goods from origin; the reverse is a separate query.
    pub fn commercial_terms(&self, importer: &str, origin: &str) -> CommercialTerms {
        let mut terms = CommercialTerms::default();
        for (_, clause) in self.live() {
            match clause {
                Clause::Mfn { importer: a, origin: b } if a == importer && b == origin => {
                    terms.most_favoured_nation = true;
                    terms.has_commercial_clause = true;
                }
                Clause::DutyFree { importer: a, origin: b, .. }
                | Clause::SpecificCap { importer: a, origin: b, .. }
                | Clause::UnenumeratedCap { importer: a, origin: b, .. }
                    if a == importer && b == origin => terms.has_commercial_clause = true,
                Clause::CustomsUnion { a, b } if pair(a, b, importer, origin) => {
                    terms.has_commercial_clause = true;
                }
                _ => {}
            }
        }
        terms
    }

    pub fn permits(&self, grantor: &str, visitor: &str, right: Right) -> bool {
        self.live().any(|(_,c)|matches!(c,Clause::Access{grantor:g,visitor:v,right:r} if g==grantor&&v==visitor&&*r==right))
    }
    pub fn embargoed(&self, exporter: &str, destination: &str, item: &Export) -> bool {
        self.live().any(|(_,c)|matches!(c,Clause::Embargo{exporter:e,destination:d,item:i} if e==exporter&&d==destination&&i==item))
    }
    pub fn blocked(
        &self,
        issuer: &str,
        target: &str,
        edge: &str,
        mode: Mode,
        at_war: bool,
    ) -> bool {
        at_war&&self.live().any(|(_,c)|matches!(c,Clause::Blockade{issuer:i,target:t,edge:e,mode:m} if i==issuer&&t==target&&e==edge&&*m==mode))
    }
    pub fn tariff(&self, q: &Import<'_>) -> DutyQuote {
        let mut out = DutyQuote {
            ad_valorem_bp: q.base_bp,
            specific_caps: BTreeMap::new(),
        };
        if q.class==TariffClass::DutyFree||self.live().any(|(_,c)|matches!(c,Clause::DutyFree{importer,origin,good} if importer==q.importer&&origin==q.origin&&good==q.good))||q.free_circulation&&self.live().any(|(_,c)|matches!(c,Clause::CustomsUnion{a,b} if pair(a,b,q.importer,q.origin))){out.ad_valorem_bp=Some(0);return out}
        let mut cap = |n: u16| out.ad_valorem_bp = Some(out.ad_valorem_bp.map_or(n, |v| v.min(n)));
        for (_, c) in self.live() {
            match c {
                Clause::UnenumeratedCap {
                    importer,
                    origin,
                    bp,
                } if importer == q.importer
                    && origin == q.origin
                    && q.class == TariffClass::UnenumeratedTaxable =>
                {
                    cap(*bp)
                }
                Clause::Mfn { importer, origin }
                    if importer == q.importer && origin == q.origin =>
                {
                    for o in q.comparisons.iter().filter(|o| {
                        o.ordinary_like_goods
                            && o.as_of == self.day
                            && o.importer == q.importer
                            && o.good == q.good
                            && o.origin != q.origin
                            && o.origin != q.importer
                    }) {
                        cap(o.bp)
                    }
                }
                Clause::SpecificCap {
                    importer,
                    origin,
                    good,
                    grade,
                    unit,
                    amount,
                } if importer == q.importer
                    && origin == q.origin
                    && good == q.good
                    && q.grade == Some(grade) =>
                {
                    out.specific_caps
                        .entry(unit.clone())
                        .and_modify(|v| *v = (*v).min(*amount))
                        .or_insert(*amount);
                }
                _ => {}
            }
        }
        out
    }
    /// Create at most one documentary annual obligation per treaty/calendar year.
    /// Requires the host's due-period event and its reconciled sequence number;
    /// deliberately does not guess opening arrears or convert foreign coin to cash.
    pub fn annual_certificate(
        &mut self,
        id: &str,
        year: u16,
        sequence: u16,
    ) -> Result<Certificate, String> {
        if !self.active(id) || u32::from(year) != self.day / 10000 {
            return Err("not an active current period".into());
        }
        let c = self
            .live()
            .filter(|(t, _)| t.id == id)
            .find_map(|(_, c)| match c {
                Clause::AnnualPayable {
                    payer,
                    payee,
                    denomination,
                    amount,
                    total_installments,
                } if sequence > 0 && sequence <= *total_installments => Some(Certificate {
                    instrument: id.into(),
                    year,
                    sequence,
                    payer: payer.clone(),
                    payee: payee.clone(),
                    denomination: denomination.clone(),
                    amount: *amount,
                }),
                _ => None,
            })
            .ok_or("no installment due")?;
        let paid = self.certificates.entry(id.into()).or_default();
        if paid.contains_key(&year) || paid.values().any(|c| c.sequence >= sequence) {
            return Err("period or installment already certified".into());
        }
        paid.insert(year, c.clone());
        Ok(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GB: &str = "british_isles_1900";
    const DE: &str = "german_empire";
    const FR: &str = "country_fra";
    const IT: &str = "kingdom_of_italy";
    const AH: &str = "austria_hungary";
    const RU: &str = "russian_empire";
    const PT: &str = "kingdom_of_portugal";
    const OT: &str = "ottoman_empire";
    const CN: &str = "qing_empire";
    const US: &str = "united_states_1900";
    const LU: &str = "grand_duchy_of_luxembourg";
    const BE: &str = "kingdom_of_belgium";
    fn set(list: &[&str]) -> Set {
        list.iter().map(|x| x.to_string()).collect()
    }
    fn book() -> Ledger {
        Ledger::opening().unwrap()
    }
    fn call(principal: &str, opponent: &str) -> AidCall {
        AidCall {
            principal: principal.into(),
            opponents: set(&[opponent]),
            backers: Set::new(),
            attacking_great_powers: Set::new(),
            posture: Posture::Defense,
            requested: false,
            unprovoked: true,
            facts: Set::new(),
        }
    }
    fn import<'a>(i: &'a str, o: &'a str, g: &'a str) -> Import<'a> {
        Import {
            importer: i,
            origin: o,
            good: g,
            class: TariffClass::Unknown,
            base_bp: Some(1200),
            grade: None,
            free_circulation: false,
            comparisons: &[],
        }
    }
    fn temp(clauses: Vec<Clause>) -> Treaty {
        Treaty {
            id: "scenario".into(),
            title: "Game scenario".into(),
            signed: OPENING,
            modeled_from: OPENING,
            until_exclusive: Some(19010101),
            parties: set(&[FR, GB]),
            clauses: clauses.into_iter().collect(),
        }
    }
    #[test]
    fn baseline_is_active_and_catalogued() {
        let r = Registry::canonical().unwrap();
        let b = book();
        assert_eq!((r.sovereigns.len(), r.goods.len()), (53, 67));
        assert_eq!(b.records().len(), 11);
        assert_eq!(b.records().values().map(|t| t.clauses.len()).sum::<usize>(), 43);
        assert_eq!(
            b.records()
                .values()
                .flat_map(|t| t.parties.iter())
                .collect::<BTreeSet<_>>()
                .len(),
            13
        );
        for t in b.records().values() {
            assert!(b.active(&t.id));
            assert!(t.validate(&r).is_ok())
        }
    }
    #[test]
    fn runtime_rejects_provenance_and_opening_rejects_presigned_late_terms() {
        let mut v: serde_json::Value = serde_json::from_str(SEED).unwrap();
        v["instruments"][0]["references"] = serde_json::json!(["https://example.invalid"]);
        assert!(Ledger::load_opening(&v.to_string()).is_err());
        let mut v: serde_json::Value = serde_json::from_str(SEED).unwrap();
        v["scope"] = serde_json::json!("editorial note");
        assert!(Ledger::load_opening(&v.to_string()).is_err());
        let mut v: serde_json::Value = serde_json::from_str(SEED).unwrap();
        let t = &mut v["instruments"][0];
        t["id"] = "samoa_partition_1899".into();
        t["signed"] = 18991202.into();
        t["modeled_from"] = 19000216.into();
        assert!(Ledger::load_opening(&v.to_string()).unwrap_err().contains("not in force at opening"));
    }
    #[test]
    fn later_entente_and_anglo_japanese_never_in_opening() {
        let b = book();
        for a in [GB, FR] {
            assert!(!b
                .records()
                .values()
                .any(|t| t.parties == set(&[a, "empire_of_japan"])))
        }
        assert!(!b.records().values().any(|t| t.parties == set(&[GB, FR])));
        for (id, d) in [("anglo_japanese", 19020130), ("entente_cordiale", 19040408)] {
            let mut v: serde_json::Value = serde_json::from_str(SEED).unwrap();
            let t = &mut v["instruments"][0];
            t["id"] = id.into();
            t["signed"] = d.into();
            t["modeled_from"] = d.into();
            assert!(Ledger::load_opening(&v.to_string()).is_err())
        }
    }
    #[test]
    fn invalid_dates_stale_or_duplicate_instruments_are_rejected() {
        let mut b = book();
        assert!(b.advance_to(19000229).is_err());
        assert!(b.advance_to(19040229).is_ok());
        assert!(b.advance_to(19040228).is_err());
        let mut v: serde_json::Value = serde_json::from_str(SEED).unwrap();
        let row = v["instruments"][0].clone();
        v["instruments"].as_array_mut().unwrap().push(row);
        assert!(Ledger::load_opening(&v.to_string()).is_err());
        v["instruments"].as_array_mut().unwrap().pop();
        v["instruments"][0]["until_exclusive"] = 19000101.into();
        assert!(Ledger::load_opening(&v.to_string()).is_err());
    }
    #[test]
    fn invalid_ids_and_unknown_terms_fail_closed() {
        let r = Registry::canonical().unwrap();
        let mut t = temp(vec![Clause::Embargo {
            exporter: GB.into(),
            destination: DE.into(),
            item: Export::Good("fabricated_good".into()),
        }]);
        assert!(t.validate(&r).is_err());
        t.clauses.clear();
        t.clauses.insert(Clause::CustomsUnion {
            a: FR.into(),
            b: "invalid_country".into(),
        });
        assert!(t.validate(&r).is_err());
        let bad = SEED.replacen("\"modeled_from\"", "\"mislabeled_field\"", 1);
        assert!(Ledger::load_opening(&bad).is_err())
    }
    #[test]
    fn franco_russian_defense_depends_on_actual_backer() {
        let b = book();
        let mut x = call(FR, IT);
        assert!(!b.aid_obligations(&x).contains(RU));
        x.backers.insert(DE.into());
        assert!(b.aid_obligations(&x).contains(RU));
        x.posture = Posture::Offense;
        assert!(!b.aid_obligations(&x).contains(RU));
        assert!(b.aid_obligations(&call(RU, DE)).contains(FR));
        assert!(!b.aid_obligations(&call(RU, AH)).contains(FR))
    }
    #[test]
    fn triple_alliance_articles_are_asymmetric() {
        let b = book();
        assert_eq!(b.aid_obligations(&call(IT, FR)), set(&[DE, AH]));
        assert_eq!(b.aid_obligations(&call(DE, FR)), set(&[IT]));
        let mut x = call(IT, FR);
        x.unprovoked = false;
        assert!(b.aid_obligations(&x).is_empty());
    }
    #[test]
    fn two_attackers_must_be_outside_great_powers() {
        let b = book();
        let mut x = call(AH, GB);
        x.opponents.insert(FR.into());
        x.attacking_great_powers = set(&[GB, US]);
        assert!(b.aid_obligations(&x).is_empty());
        x.attacking_great_powers.insert(FR.into());
        assert_eq!(b.aid_obligations(&x), set(&[DE, IT]));
    }
    #[test]
    fn article_x_offense_needs_request_and_causation() {
        let b = book();
        let mut x = call(IT, FR);
        x.posture = Posture::Offense;
        x.requested = true;
        assert!(b.aid_obligations(&x).is_empty());
        x.facts
            .insert("article_x_franco_italian_war_caused_by_french_extension".into());
        assert_eq!(b.aid_obligations(&x), set(&[DE]));
        x.requested = false;
        assert!(b.aid_obligations(&x).is_empty());
    }
    #[test]
    fn windsor_needs_request_no_implicit_border_rights() {
        let b = book();
        let mut x = call(PT, IT);
        assert!(!b.aid_obligations(&x).contains(GB));
        x.requested = true;
        assert!(b.aid_obligations(&x).contains(GB));
        for r in [Right::Transit, Right::Supply] {
            assert!(!b.permits(PT, GB, r));
        }
    }
    #[test]
    fn access_rights_are_directional_and_separate() {
        let mut b = book();
        b.insert(
            temp(vec![Clause::Access {
                grantor: FR.into(),
                visitor: GB.into(),
                right: Right::Transit,
            }]),
            &Registry::canonical().unwrap(),
        )
        .unwrap();
        assert!(b.permits(FR, GB, Right::Transit));
        assert!(!b.permits(GB, FR, Right::Transit));
        assert!(!b.permits(FR, GB, Right::Supply));
    }
    #[test]
    fn qing_rule_i_not_assumed_for_specific_unknown_or_duty_free() {
        let b = book();
        for o in [GB, US] {
            let mut q = import(CN, o, "coal");
            q.class = TariffClass::ScheduleListed;
            assert_eq!(b.tariff(&q).ad_valorem_bp, Some(1200));
            q.base_bp = None;
            q.class = TariffClass::Unknown;
            assert_eq!(b.tariff(&q).ad_valorem_bp, None);
            // A fixture deliberately marked by the caller as assessed under rule I.
            q.good = "electricity_service";
            q.class = TariffClass::UnenumeratedTaxable;
            assert_eq!(b.tariff(&q).ad_valorem_bp, Some(500));
            q.good = "flour";
            assert_eq!(b.tariff(&q).ad_valorem_bp, Some(0));
        }
        let mut q = import(CN, DE, "sugar");
        q.class = TariffClass::UnenumeratedTaxable;
        assert_eq!(b.tariff(&q).ad_valorem_bp, Some(1200));
    }
    #[test]
    fn mfn_rejects_union_only_stale_and_unlike_goods() {
        let b = book();
        let obs = |as_of, good, origin, ordinary_like_goods, bp| ComparableRate {
            importer: DE,
            as_of,
            good,
            origin,
            ordinary_like_goods,
            bp,
        };
        let rates = [
            obs(OPENING, "coal", LU, false, 0),
            obs(18991231, "coal", GB, true, 2),
            obs(OPENING, "sugar", FR, true, 3),
            obs(OPENING, "coal", FR, true, 460),
            obs(OPENING, "coal", BE, true, 0),
        ];
        let mut q = import(DE, BE, "coal");
        q.comparisons = &rates;
        assert_eq!(b.tariff(&q).ad_valorem_bp, Some(460));
        q.base_bp = Some(310);
        assert_eq!(b.tariff(&q).ad_valorem_bp, Some(310));
    }
    #[test]
    fn union_overrides_only_internal_free_circulation() {
        let b = book();
        let mut q = import(DE, LU, "tea");
        assert_eq!(b.tariff(&q).ad_valorem_bp, Some(1200));
        q.free_circulation = true;
        assert_eq!(b.tariff(&q).ad_valorem_bp, Some(0));
        q.origin = GB;
        assert_eq!(b.tariff(&q).ad_valorem_bp, Some(1200));
    }
    #[test]
    fn ottoman_specific_caps_require_units_and_grade() {
        let b = book();
        let mut q = import(OT, DE, "flour");
        assert!(b.tariff(&q).specific_caps.is_empty());
        for (g, grade, n) in [
            ("flour", "wheat", 27),
            ("flour", "other", 18),
            ("sugar", "raw", 48),
            ("sugar", "refined", 60),
        ] {
            q.good = g;
            q.grade = Some(grade);
            assert_eq!(b.tariff(&q).specific_caps["gold_piastres_per_100_kg"], n);
            assert_eq!(b.tariff(&q).ad_valorem_bp, Some(1200));
        }
        q.origin = BE;
        assert!(b.tariff(&q).specific_caps.is_empty());
    }
    #[test]
    fn product_tech_equipment_embargoes_never_alias() {
        let mut b = book();
        let salt = Export::Good("salt".into());
        assert!(b.embargoed(GB, CN, &salt));
        assert!(!b.embargoed(CN, GB, &salt));
        assert!(!b.embargoed(DE, CN, &salt));
        let tech = Export::Technology("pump".into());
        let equip = Export::Equipment("pump".into());
        let mut t = temp(vec![Clause::Embargo {
            exporter: FR.into(),
            destination: DE.into(),
            item: tech.clone(),
        }]);
        b.insert(t.clone(), &Registry::canonical().unwrap())
            .unwrap();
        assert!(b.embargoed(FR, DE, &tech));
        assert!(!b.embargoed(FR, DE, &equip));
        t.id = "equipment_test".into();
        t.clauses = [Clause::Embargo {
            exporter: GB.into(),
            destination: DE.into(),
            item: equip.clone(),
        }]
        .into();
        b.insert(t, &Registry::canonical().unwrap()).unwrap();
        assert!(b.embargoed(GB, DE, &equip));
        assert!(!b.embargoed(GB, DE, &tech));
    }
    #[test]
    fn war_blockade_is_direction_edge_mode_and_war_specific() {
        let mut b = book();
        let mk = |m, e: &str| Clause::Blockade {
            issuer: GB.into(),
            target: DE.into(),
            edge: e.into(),
            mode: m,
        };
        b.insert(
            temp(vec![mk(Mode::Sea, "edge_a"), mk(Mode::Land, "edge_b")]),
            &Registry::canonical().unwrap(),
        )
        .unwrap();
        assert!(b.blocked(GB, DE, "edge_a", Mode::Sea, true));
        assert!(b.blocked(GB, DE, "edge_b", Mode::Land, true));
        assert!(!b.blocked(GB, DE, "edge_a", Mode::Land, true));
        assert!(!b.blocked(GB, DE, "edge_a", Mode::Sea, false));
        assert!(!b.blocked(DE, GB, "edge_a", Mode::Sea, true));
    }
    #[test]
    fn expiry_no_credit_loss_breach_only_once() {
        let mut b = book();
        let id = "german_ottoman_1890";
        b.advance_to(19120312).unwrap();
        assert!(b.active(id));
        b.advance_to(19120313).unwrap();
        assert!(!b.active(id));
        assert!(b.repudiate(id, OT).is_err());
        assert_eq!(b.credit_delta(OT), 0);
        let id = "windsor_1386";
        assert!(b.repudiate(id, US).is_err());
        b.repudiate(id, PT).unwrap();
        assert!(!b.active(id));
        assert!(b.repudiate(id, PT).is_err());
        assert_eq!(b.credit_delta(PT), -10);
        assert_eq!(b.credit_delta(GB), 0);
    }
    #[test]
    fn multilateral_partner_does_not_cancel_others_terms() {
        let mut b = book();
        b.repudiate("triple_alliance_1891", AH).unwrap();
        assert!(b.active("triple_alliance_1891"));
        assert_eq!(b.aid_obligations(&call(IT, FR)), set(&[DE]));
        assert!(b.repudiate("triple_alliance_1891", AH).is_err());
    }
    #[test]
    fn installments_document_obligation_and_never_double_issue() {
        let mut b = book();
        let id = "constantinople_indemnity_1882";
        for seq in [0, 101] {
            assert!(b.annual_certificate(id, 1900, seq).is_err())
        }
        assert!(b.annual_certificate(id, 1899, 18).is_err());
        let c = b.annual_certificate(id, 1900, 18).unwrap();
        assert_eq!(
            (
                c.payer.as_str(),
                c.payee.as_str(),
                c.denomination.as_str(),
                c.amount
            ),
            (OT, RU, "ottoman_pound_historical_unit", 350000)
        );
        assert!(b.annual_certificate(id, 1900, 19).is_err());
        b.advance_to(19010101).unwrap();
        assert!(b.annual_certificate(id, 1901, 18).is_err());
        assert!(b.annual_certificate(id, 1901, 19).is_ok());
    }
    #[test]
    fn canonical_replay_is_byte_stable_with_live_obligations() {
        let mut a = book();
        let mut v: serde_json::Value = serde_json::from_str(SEED).unwrap();
        v["instruments"].as_array_mut().unwrap().reverse();
        let b = Ledger::load_opening(&v.to_string()).unwrap();
        assert_eq!(
            serde_json::to_vec(&a).unwrap(),
            serde_json::to_vec(&b).unwrap()
        );
        a.annual_certificate("constantinople_indemnity_1882", 1900, 18)
            .unwrap();
        a.repudiate("windsor_1386", GB).unwrap();
        let bytes = serde_json::to_vec(&a).unwrap();
        let mut b: Ledger = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&b).unwrap(), bytes);
        assert!(b
            .annual_certificate("constantinople_indemnity_1882", 1900, 18)
            .is_err());
        assert!(!b.active("windsor_1386"));
        assert_eq!(b.credit_delta(GB), -10);
    }
}
