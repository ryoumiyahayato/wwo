//! A deterministic in-game negotiation kernel. Monetary amounts remain in the
//! host ledger; the four axes below are comparable *game utility points*, not
//! coins, probabilities, payouts or historical coefficients. The same solver
//! applies regardless of the negotiation's narrative purpose.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const CATALOG: &str = include_str!("../../../../data/character_v2/trait_bargaining_weights.json");
const NEUTRAL_CREDIT: i16 = 60;
type Id = String;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraitWeight {
    pub id: Id,
    pub label_zh: String,
    pub material: u16,
    pub power: u16,
    pub pressure: u16,
    pub affinity: u16,
    pub rejects_private_bribe: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TraitRows {
    version: u16,
    traits: Vec<TraitWeight>,
}

#[derive(Debug, Clone)]
pub struct TraitCatalog(BTreeMap<Id, TraitWeight>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    BadCatalog,
    BadActor,
    BadTerm,
    UnknownTrait,
    InvalidReservation,
    InvalidAuthority,
    DuplicateId,
    UsedReservation,
    Rejected,
    NotCountersigned,
    StaleTime,
    BadReceipt,
    UnsupportedVersion,
    BadSave,
}
type Result<T> = std::result::Result<T, Error>;

fn valid(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s
}
impl TraitCatalog {
    pub fn from_json(json: &str) -> Result<Self> {
        let rows: TraitRows = serde_json::from_str(json).map_err(|_| Error::BadCatalog)?;
        if rows.version != 1 || rows.traits.len() < 40 {
            return Err(Error::BadCatalog);
        }
        let mut m = BTreeMap::new();
        for t in rows.traits {
            if !valid(&t.id)
                || !valid(&t.label_zh)
                || [t.material, t.power, t.pressure, t.affinity]
                    .into_iter()
                    .any(|w| w > 200)
                || m.insert(t.id.clone(), t).is_some()
            {
                return Err(Error::BadCatalog);
            }
        }
        Ok(Self(m))
    }
    pub fn bundled() -> Result<Self> {
        Self::from_json(CATALOG)
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn sensitivity(&self, traits: &BTreeSet<Id>) -> Result<([i64; 4], bool)> {
        if traits.is_empty() {
            return Ok(([100; 4], false));
        }
        let mut sum = [0; 4];
        let mut veto = false;
        for k in traits {
            let t = self.0.get(k).ok_or(Error::UnknownTrait)?;
            for (s, w) in sum
                .iter_mut()
                .zip([t.material, t.power, t.pressure, t.affinity])
            {
                *s += i64::from(w)
            }
            veto |= t.rejects_private_bribe;
        }
        for s in &mut sum {
            *s /= traits.len() as i64
        }
        Ok((sum, veto))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaterialKind {
    Cash,
    Salary,
    Equity,
    Dividend,
    PrivateBribe,
}
/// Host reservation/contract evidence already valued at the same quote date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReservedMaterial {
    pub issuer: Id,
    pub beneficiary: Id,
    pub kind: MaterialKind,
    /// Cash in ledger minor units, a salary/dividend commitment in minor units, or equity units.
    pub amount: u64,
    pub utility: u16,
    pub valid_through: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "subject", rename_all = "snake_case")]
pub enum Grant {
    Office(Id),
    SpendingAuthority(Id),
    Concession(Id),
}
impl Grant {
    fn valid(&self) -> bool {
        match self {
            Self::Office(v) | Self::SpendingAuthority(v) | Self::Concession(v) => valid(v),
        }
    }
}

/// Grant actually issuable by the negotiating person according to the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mandate {
    pub issuer: Id,
    pub grant: Grant,
    pub condition: Id,
    pub utility: u16,
}
/// Immutable eligibility/valuation input, *for this pair*, at the current day.
/// Pressure values refer only to actually available in-game leverage. Affinity
/// values are observed relationships, not automatic bonuses for a nationality.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableFacts {
    pub day: u32,
    pub issuer: Id,
    pub respondent: Id,
    pub respondent_faction: Id,
    pub traits: BTreeSet<Id>,
    pub reservations: BTreeMap<Id, ReservedMaterial>,
    pub mandates: BTreeMap<Id, Mandate>,
    pub force_balance: u8,
    pub documented_leverage: u8,
    pub dismissal_authority: u8,
    pub faction_alignment: i16,
    pub relationship: i16,
    pub religious_affinity: i16,
    pub cultural_affinity: i16,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pledge {
    pub id: Id,
    pub mandate_id: Id,
    pub due_day: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub id: Id,
    pub reservations: BTreeSet<Id>,
    pub promise: Option<Pledge>,
    pub invoke_pressure: bool,
    pub appeal_to_affinity: bool,
    /// Nonzero responder's outside option, not raw currency.
    pub reservation_points: u16,
}
/// Attestation authenticated by the host, including the full bilateral terms.
/// An offer ID alone is not sufficient to authorize changed terms.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assent {
    pub signer: Id,
    pub issuer: Id,
    pub beneficiary: Id,
    pub day: u32,
    pub terms: Offer,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub weighted_axes: [i64; 4],
    pub score: i64,
    pub required_points: i64,
    pub veto_private_bribe: bool,
    pub accepted: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerPromise {
    pub id: Id,
    pub agreement: Id,
    pub issuer: Id,
    pub beneficiary: Id,
    pub faction: Id,
    pub grant: Grant,
    pub condition: Id,
    pub signed_day: u32,
    pub due_day: u32,
    pub status: PromiseStatus,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PromiseStatus {
    Pending,
    Honored { receipt: GrantReceipt },
    Defaulted { day: u32 },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantReceipt {
    pub id: Id,
    pub promise: Id,
    pub issuer: Id,
    pub beneficiary: Id,
    pub grant: Grant,
    /// Attested fact satisfying this exact contract's condition.
    pub condition: Id,
    pub condition_day: u32,
    pub granted_day: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agreement {
    pub id: Id,
    pub issuer: Id,
    pub beneficiary: Id,
    pub signed_day: u32,
    /// References and original terms, not a second wallet or ledger.
    pub reserved: BTreeMap<Id, ReservedMaterial>,
    pub promise_id: Option<Id>,
    pub quote: Quote,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactionFallout {
    pub discontent: u8,
    pub defection_risk: u8,
    pub disclosure_risk: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BargainingBook {
    version: u16,
    day: u32,
    agreements: BTreeMap<Id, Agreement>,
    promises: BTreeMap<Id, PowerPromise>,
    credit: BTreeMap<Id, i16>,
    /// Beneficiary → issuer → change from the host relationship at integration.
    loyalty: BTreeMap<Id, BTreeMap<Id, i16>>,
    factions: BTreeMap<Id, FactionFallout>,
}
impl Default for BargainingBook {
    fn default() -> Self {
        Self {
            version: 1,
            day: 0,
            agreements: BTreeMap::new(),
            promises: BTreeMap::new(),
            credit: BTreeMap::new(),
            loyalty: BTreeMap::new(),
            factions: BTreeMap::new(),
        }
    }
}
impl BargainingBook {
    pub fn day(&self) -> u32 {
        self.day
    }
    pub fn credit(&self, person: &str) -> i16 {
        self.credit.get(person).copied().unwrap_or(NEUTRAL_CREDIT)
    }
    pub fn loyalty_delta(&self, person: &str, issuer: &str) -> i16 {
        self.loyalty
            .get(person)
            .and_then(|r| r.get(issuer))
            .copied()
            .unwrap_or(0)
    }
    pub fn fallout(&self, faction: &str) -> FactionFallout {
        self.factions.get(faction).cloned().unwrap_or_default()
    }
    pub fn promise(&self, id: &str) -> Option<&PowerPromise> {
        self.promises.get(id)
    }
    pub fn agreement(&self, id: &str) -> Option<&Agreement> {
        self.agreements.get(id)
    }
    /// Host-facing pin: multiple outstanding promises retain independently.
    /// Recomputed from canonical state, so no stale ref-count survives reload.
    pub fn is_retained(&self, person: &str) -> bool {
        self.promises.values().any(|p| {
            p.status == PromiseStatus::Pending && (p.beneficiary == person || p.issuer == person)
        })
    }
    /// Quotes never mutate or settle a payment. Only the host ledger can do so.
    pub fn quote(&self, catalog: &TraitCatalog, f: &TableFacts, o: &Offer) -> Result<Quote> {
        if f.day != self.day {
            return Err(Error::StaleTime);
        }
        if !valid(&f.issuer)
            || !valid(&f.respondent)
            || f.issuer == f.respondent
            || !valid(&f.respondent_faction)
        {
            return Err(Error::BadActor);
        }
        if !valid(&o.id)
            || o.reservation_points == 0
            || o.reservations.len() > 32
            || [
                f.force_balance,
                f.documented_leverage,
                f.dismissal_authority,
            ]
            .iter()
            .any(|v| *v > 100)
            || [
                f.faction_alignment,
                f.relationship,
                f.religious_affinity,
                f.cultural_affinity,
            ]
            .iter()
            .any(|v| !(-100..=100).contains(v))
        {
            return Err(Error::BadTerm);
        }
        if self.agreements.contains_key(&o.id) {
            return Err(Error::DuplicateId);
        }
        let (w, clean) = catalog.sensitivity(&f.traits)?;
        let mut axes = [0i64; 4];
        let mut bribe = false;
        for k in &o.reservations {
            let r = f.reservations.get(k).ok_or(Error::InvalidReservation)?;
            if !valid(k)
                || r.issuer != f.issuer
                || r.beneficiary != f.respondent
                || r.amount == 0
                || r.utility == 0
                || r.valid_through < self.day
            {
                return Err(Error::InvalidReservation);
            }
            if self.agreements.values().any(|a| a.reserved.contains_key(k)) {
                return Err(Error::UsedReservation);
            }
            axes[0] += i64::from(r.utility);
            bribe |= r.kind == MaterialKind::PrivateBribe;
        }
        if let Some(p) = &o.promise {
            let m = f
                .mandates
                .get(&p.mandate_id)
                .ok_or(Error::InvalidAuthority)?;
            if !valid(&p.id)
                || !valid(&p.mandate_id)
                || !m.grant.valid()
                || !valid(&m.condition)
                || m.utility == 0
                || m.issuer != f.issuer
                || p.due_day == u32::MAX
                || p.due_day <= self.day
            {
                return Err(Error::InvalidAuthority);
            }
            if self.promises.contains_key(&p.id) {
                return Err(Error::DuplicateId);
            }
            axes[1] = i64::from(m.utility);
        }
        if o.invoke_pressure {
            axes[2] = i64::from(f.force_balance)
                + i64::from(f.documented_leverage)
                + i64::from(f.dismissal_authority)
        }
        if o.appeal_to_affinity {
            axes[3] = i64::from(f.faction_alignment)
                + i64::from(f.relationship)
                + i64::from(f.religious_affinity)
                + i64::from(f.cultural_affinity)
                + i64::from(self.credit(&f.issuer) - NEUTRAL_CREDIT);
        }
        for (x, weight) in axes.iter_mut().zip(w) {
            *x = *x * weight / 100
        }
        // Global premium follows the signer into every table, independent of
        // recipient and type of chip. Round up; a small outside option costs more too.
        let discount = i64::from((NEUTRAL_CREDIT - self.credit(&f.issuer)).max(0));
        let required_points = (i64::from(o.reservation_points) * (100 + discount) + 99) / 100;
        let score = axes.iter().sum();
        let veto_private_bribe = bribe && clean;
        Ok(Quote {
            weighted_axes: axes,
            score,
            required_points,
            veto_private_bribe,
            accepted: !veto_private_bribe && score >= required_points,
        })
    }
    /// Both signatures must be authenticated by the caller and tied to this offer.
    pub fn sign(
        &mut self,
        catalog: &TraitCatalog,
        f: &TableFacts,
        o: &Offer,
        signatures: &[Assent; 2],
    ) -> Result<&Agreement> {
        let q = self.quote(catalog, f, o)?;
        if !q.accepted {
            return Err(Error::Rejected);
        }
        let expected = BTreeSet::from([&f.issuer, &f.respondent]);
        if signatures
            .iter()
            .map(|s| &s.signer)
            .collect::<BTreeSet<_>>()
            != expected
            || signatures.iter().any(|s| {
                s.issuer != f.issuer
                    || s.beneficiary != f.respondent
                    || s.day != self.day
                    || s.terms != *o
            })
        {
            return Err(Error::NotCountersigned);
        }
        let promise_id = o.promise.as_ref().map(|p| p.id.clone());
        let agreement = Agreement {
            id: o.id.clone(),
            issuer: f.issuer.clone(),
            beneficiary: f.respondent.clone(),
            signed_day: self.day,
            reserved: o
                .reservations
                .iter()
                .map(|id| (id.clone(), f.reservations[id].clone()))
                .collect(),
            promise_id,
            quote: q,
        };
        if let Some(p) = &o.promise {
            let m = &f.mandates[&p.mandate_id];
            self.promises.insert(
                p.id.clone(),
                PowerPromise {
                    id: p.id.clone(),
                    agreement: o.id.clone(),
                    issuer: f.issuer.clone(),
                    beneficiary: f.respondent.clone(),
                    faction: f.respondent_faction.clone(),
                    grant: m.grant.clone(),
                    condition: m.condition.clone(),
                    signed_day: self.day,
                    due_day: p.due_day,
                    status: PromiseStatus::Pending,
                },
            );
        }
        self.agreements.insert(o.id.clone(), agreement);
        Ok(&self.agreements[&o.id])
    }
    /// Start from authoritative issuer credit when the host already has history.
    pub fn with_initial_credit(day: u32, credit: BTreeMap<Id, i16>) -> Result<Self> {
        if credit
            .iter()
            .any(|(id, n)| !valid(id) || !(0..=100).contains(n))
        {
            return Err(Error::BadActor);
        }
        Ok(Self {
            day,
            credit,
            ..Self::default()
        })
    }
    /// Close complete days after the host has finalized its grant journal.
    /// Submit *all* grants through `last` before declaring a default. Receipts
    /// from an earlier finalized interval cannot be backdated. Missing clerk
    /// input is not evidence: do not call this before that journal is final.
    /// Exact replays never move credit twice. The return value is the sorted
    /// list of promises transitioned by this call.
    pub fn close_through(&mut self, last: u32, receipts: &[GrantReceipt]) -> Result<Vec<Id>> {
        let next = last.checked_add(1).ok_or(Error::StaleTime)?;
        if next < self.day {
            return Err(Error::StaleTime);
        }
        let mut seen: BTreeMap<&str, &GrantReceipt> = BTreeMap::new();
        let mut winners: BTreeMap<&str, &GrantReceipt> = BTreeMap::new();
        for r in receipts {
            if !valid(&r.id) {
                return Err(Error::BadReceipt);
            }
            let p = self.promises.get(&r.promise).ok_or(Error::BadReceipt)?;
            if let Some(old) = seen.insert(&r.id, r) {
                if old == r {
                    continue;
                } else {
                    return Err(Error::BadReceipt);
                }
            }
            if r.issuer != p.issuer
                || r.beneficiary != p.beneficiary
                || r.grant != p.grant
                || r.condition != p.condition
                || !(p.signed_day..=r.granted_day).contains(&r.condition_day)
                || r.granted_day > p.due_day
                || r.granted_day > last
            {
                return Err(Error::BadReceipt);
            }
            if let PromiseStatus::Honored { receipt } = &p.status {
                if receipt == r {
                    continue;
                }
                return Err(Error::BadReceipt);
            }
            if p.status != PromiseStatus::Pending
                || r.granted_day < self.day
                || self.promises.values().any(
                    |old| matches!(&old.status,PromiseStatus::Honored{receipt} if receipt.id==r.id),
                )
                || winners.insert(&p.id, r).is_some()
            {
                return Err(Error::BadReceipt);
            }
        }
        if next == self.day {
            return Ok(vec![]);
        }
        let mut events: Vec<_> = self
            .promises
            .values()
            .filter(|p| p.status == PromiseStatus::Pending)
            .filter_map(|p| {
                if let Some(r) = winners.get(p.id.as_str()) {
                    Some((r.granted_day, 0, p.id.clone(), Some((*r).clone())))
                } else if p.due_day <= last {
                    Some((p.due_day, 1, p.id.clone(), None))
                } else {
                    None
                }
            })
            .collect();
        events.sort_by(|a, b| (&a.0, &a.1, &a.2).cmp(&(&b.0, &b.1, &b.2)));
        let mut changed = Vec::with_capacity(events.len());
        for (_, _, id, r) in events {
            let p = self
                .promises
                .get_mut(&id)
                .expect("pending promises were collected above");
            let credit = self
                .credit
                .entry(p.issuer.clone())
                .or_insert(NEUTRAL_CREDIT);
            let loyalty = self
                .loyalty
                .entry(p.beneficiary.clone())
                .or_default()
                .entry(p.issuer.clone())
                .or_default();
            if let Some(receipt) = r {
                *credit = (*credit + 5).min(100);
                *loyalty = (*loyalty + 8).min(100);
                p.status = PromiseStatus::Honored { receipt };
            } else {
                *credit = (*credit - 25).max(0);
                *loyalty = (*loyalty - 20).max(-100);
                let f = self.factions.entry(p.faction.clone()).or_default();
                f.discontent = f.discontent.saturating_add(22).min(100);
                f.defection_risk = f.defection_risk.saturating_add(18).min(100);
                f.disclosure_risk = f.disclosure_risk.saturating_add(15).min(100);
                p.status = PromiseStatus::Defaulted { day: p.due_day + 1 };
            }
            changed.push(id);
        }
        self.day = next;
        Ok(changed)
    }
    pub fn restore_json(bytes: &[u8]) -> Result<Self> {
        let b: Self = serde_json::from_slice(bytes).map_err(|_| Error::BadSave)?;
        if b.version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        if b.credit
            .iter()
            .any(|(s, v)| !valid(s) || !(0..=100).contains(v))
            || b.loyalty.iter().any(|(s, row)| {
                !valid(s)
                    || row
                        .iter()
                        .any(|(k, v)| !valid(k) || !(-100..=100).contains(v))
            })
            || b.factions.iter().any(|(k, v)| {
                !valid(k)
                    || [v.discontent, v.defection_risk, v.disclosure_risk]
                        .iter()
                        .any(|x| *x > 100)
            })
        {
            return Err(Error::BadSave);
        }
        let mut reservations = BTreeSet::new();
        let mut grants = BTreeSet::new();
        for (key, a) in &b.agreements {
            if key != &a.id
                || !valid(key)
                || !valid(&a.issuer)
                || !valid(&a.beneficiary)
                || a.issuer == a.beneficiary
                || a.signed_day > b.day
                || !a.quote.accepted
                || a.quote.veto_private_bribe
                || a.quote.required_points < 1
                || a.quote
                    .weighted_axes
                    .iter()
                    .try_fold(0i64, |s, v| s.checked_add(*v))
                    != Some(a.quote.score)
                || a.quote.score < a.quote.required_points
                || a.reserved.iter().any(|(k, r)| {
                    !valid(k)
                        || !reservations.insert(k)
                        || r.issuer != a.issuer
                        || r.beneficiary != a.beneficiary
                        || r.amount == 0
                        || r.utility == 0
                        || r.valid_through < a.signed_day
                })
                || a.promise_id
                    .as_ref()
                    .is_some_and(|k| b.promises.get(k).map(|p| &p.agreement) != Some(key))
            {
                return Err(Error::BadSave);
            }
        }
        for (k, p) in &b.promises {
            let a = b.agreements.get(&p.agreement).ok_or(Error::BadSave)?;
            if k != &p.id
                || !valid(k)
                || a.promise_id.as_ref() != Some(k)
                || p.issuer != a.issuer
                || p.beneficiary != a.beneficiary
                || p.signed_day != a.signed_day
                || !valid(&p.faction)
                || !valid(&p.condition)
                || !p.grant.valid()
                || (p.signed_day >= p.due_day || p.due_day == u32::MAX)
            {
                return Err(Error::BadSave);
            }
            match &p.status {
                PromiseStatus::Pending if p.due_day < b.day => return Err(Error::BadSave),
                PromiseStatus::Defaulted { day }
                    if p.due_day.checked_add(1) != Some(*day) || *day > b.day =>
                {
                    return Err(Error::BadSave)
                }
                PromiseStatus::Honored { receipt: r }
                    if !valid(&r.id)
                        || !grants.insert(&r.id)
                        || r.promise != p.id
                        || r.issuer != p.issuer
                        || r.beneficiary != p.beneficiary
                        || r.grant != p.grant
                        || r.condition != p.condition
                        || r.granted_day >= b.day
                        || r.granted_day > p.due_day
                        || !(p.signed_day..=r.granted_day).contains(&r.condition_day) =>
                {
                    return Err(Error::BadSave)
                }
                _ => {}
            }
        }
        Ok(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn catalog() -> TraitCatalog {
        TraitCatalog::bundled().unwrap()
    }
    fn table() -> TableFacts {
        TableFacts {
            day: 0,
            issuer: "a".into(),
            respondent: "b".into(),
            respondent_faction: "guild".into(),
            reservations: BTreeMap::from([(
                "reserve".into(),
                ReservedMaterial {
                    issuer: "a".into(),
                    beneficiary: "b".into(),
                    kind: MaterialKind::Salary,
                    amount: 40,
                    utility: 25,
                    valid_through: 5,
                },
            )]),
            mandates: BTreeMap::from([(
                "mandate".into(),
                Mandate {
                    issuer: "a".into(),
                    grant: Grant::Office("director".into()),
                    condition: "board_vote".into(),
                    utility: 25,
                },
            )]),
            force_balance: 4,
            documented_leverage: 8,
            dismissal_authority: 13,
            faction_alignment: 10,
            relationship: 8,
            religious_affinity: 3,
            cultural_affinity: 4,
            ..Default::default()
        }
    }
    fn offer() -> Offer {
        Offer {
            id: "deal".into(),
            reservations: BTreeSet::from(["reserve".into()]),
            promise: Some(Pledge {
                id: "pledge".into(),
                mandate_id: "mandate".into(),
                due_day: 5,
            }),
            invoke_pressure: true,
            appeal_to_affinity: true,
            reservation_points: 100,
        }
    }
    fn attest(f: &TableFacts, o: &Offer) -> [Assent; 2] {
        [&f.issuer, &f.respondent].map(|p| Assent {
            signer: p.clone(),
            issuer: f.issuer.clone(),
            beneficiary: f.respondent.clone(),
            day: f.day,
            terms: o.clone(),
        })
    }
    fn signed() -> BargainingBook {
        let mut b = BargainingBook::default();
        b.sign(&catalog(), &table(), &offer(), &attest(&table(), &offer()))
            .unwrap();
        b
    }
    fn receipt() -> GrantReceipt {
        GrantReceipt {
            id: "entry".into(),
            promise: "pledge".into(),
            issuer: "a".into(),
            beneficiary: "b".into(),
            grant: Grant::Office("director".into()),
            condition: "board_vote".into(),
            condition_day: 2,
            granted_day: 5,
        }
    }
    #[test]
    fn catalog_is_specific_and_rejects_duplicates_or_unknown_traits() {
        let c = catalog();
        assert_eq!(c.len(), 44);
        let mut v: serde_json::Value = serde_json::from_str(CATALOG).unwrap();
        v["traits"][1] = v["traits"][0].clone();
        assert!(matches!(
            TraitCatalog::from_json(&v.to_string()),
            Err(Error::BadCatalog)
        ));
        let mut f = table();
        f.traits.insert("missing".into());
        assert_eq!(
            BargainingBook::default().quote(&c, &f, &offer()),
            Err(Error::UnknownTrait)
        );
    }
    #[test]
    fn four_chips_exact_outside_option_and_one_below() {
        let b = BargainingBook::default();
        let mut o = offer();
        let c = catalog();
        let q = b.quote(&c, &table(), &o).unwrap();
        assert_eq!(q.weighted_axes, [25; 4]);
        assert_eq!(q.score, 100);
        assert!(q.accepted);
        o.reservation_points += 1;
        assert!(!b.quote(&c, &table(), &o).unwrap().accepted);
    }
    #[test]
    fn clean_vetoes_bribe_not_salary_or_shared_position_greedy_takes_cash() {
        let mut f = table();
        let b = BargainingBook::default();
        let c = catalog();
        let mut o = offer();
        o.promise = None;
        o.appeal_to_affinity = false;
        o.invoke_pressure = false;
        o.reservation_points = 35;
        f.reservations.get_mut("reserve").unwrap().kind = MaterialKind::PrivateBribe;
        f.traits = BTreeSet::from(["greedy".into()]);
        assert!(b.quote(&c, &f, &o).unwrap().accepted);
        f.traits = BTreeSet::from(["incorruptible".into()]);
        o.reservation_points = 1;
        assert!(b.quote(&c, &f, &o).unwrap().veto_private_bribe);
        f.reservations.get_mut("reserve").unwrap().kind = MaterialKind::Salary;
        assert!(b.quote(&c, &f, &o).unwrap().accepted);
        o.reservations.clear();
        o.appeal_to_affinity = true;
        o.reservation_points = 40;
        assert!(b.quote(&c, &f, &o).unwrap().accepted);
    }
    #[test]
    fn quote_rejects_expired_foreign_or_missing_backing() {
        let b = BargainingBook::default();
        let c = catalog();
        let o = offer();
        let mut f = table();
        f.reservations.get_mut("reserve").unwrap().beneficiary = "else".into();
        assert_eq!(b.quote(&c, &f, &o), Err(Error::InvalidReservation));
        f = table();
        f.mandates.clear();
        assert_eq!(b.quote(&c, &f, &o), Err(Error::InvalidAuthority));
        f = table();
        f.mandates.get_mut("mandate").unwrap().issuer = "else".into();
        assert_eq!(b.quote(&c, &f, &o), Err(Error::InvalidAuthority));
        let mut b = b;
        b.close_through(5, &[]).unwrap();
        f = table();
        f.day = 6;
        assert_eq!(b.quote(&c, &f, &o), Err(Error::InvalidReservation));
    }
    #[test]
    fn countersignatures_bind_parties_day_and_exact_terms_before_mutation() {
        let mut b = BargainingBook::default();
        let f = table();
        let c = catalog();
        let o = offer();
        let before = b.clone();
        let mut s = attest(&f, &o);
        s[1].signer = "a".into();
        assert_eq!(b.sign(&c, &f, &o, &s), Err(Error::NotCountersigned));
        s = attest(&f, &o);
        s[1].terms.reservation_points = 3;
        assert_eq!(b.sign(&c, &f, &o, &s), Err(Error::NotCountersigned));
        s = attest(&f, &o);
        s[0].day = 1;
        assert_eq!(b.sign(&c, &f, &o, &s), Err(Error::NotCountersigned));
        assert_eq!(b, before);
    }
    #[test]
    fn signing_pins_both_parties_without_credit_or_grant_and_no_reuse() {
        let b = signed();
        assert!(b.is_retained("a") && b.is_retained("b"));
        assert!(!b.is_retained("other"));
        assert_eq!(b.credit("a"), 60);
        assert_eq!(b.promise("pledge").unwrap().status, PromiseStatus::Pending);
        let mut o = offer();
        assert_eq!(b.quote(&catalog(), &table(), &o), Err(Error::DuplicateId));
        o.id = "another".into();
        assert_eq!(
            b.quote(&catalog(), &table(), &o),
            Err(Error::UsedReservation)
        );
    }
    #[test]
    fn due_day_receipt_honors_once_and_releases_pin() {
        let mut b = signed();
        b.close_through(4, &[]).unwrap();
        assert!(b.is_retained("b"));
        assert_eq!(
            b.close_through(5, &[receipt(), receipt()]).unwrap(),
            vec!["pledge"]
        );
        assert!(!b.is_retained("b"));
        assert_eq!(b.credit("a"), 65);
        assert_eq!(b.loyalty_delta("b", "a"), 8);
        assert_eq!(b.fallout("guild"), FactionFallout::default());
        let after = b.clone();
        assert!(b.close_through(5, &[receipt()]).unwrap().is_empty());
        assert_eq!(b, after);
    }
    #[test]
    fn honored_receipt_remains_spent_after_save_restore() {
        let mut book = signed();
        let facts = table();
        let mut other = offer();
        other.id = "other-agreement".into();
        other.reservations.clear();
        other.reservation_points = 50;
        let promise = other.promise.as_mut().unwrap();
        promise.id = "other-promise".into();
        promise.due_day = 7;
        book.sign(&catalog(), &facts, &other, &attest(&facts, &other)).unwrap();
        assert_eq!(book.close_through(5, &[receipt()]).unwrap(), ["pledge"]);
        let saved = serde_json::to_vec(&book).unwrap();
        let mut book = BargainingBook::restore_json(&saved).unwrap();
        assert!(book.close_through(5, &[receipt()]).unwrap().is_empty());
        assert_eq!(serde_json::to_vec(&book).unwrap(), saved);
        let mut replay = receipt();
        replay.promise = "other-promise".into();
        replay.granted_day = 6;
        assert_eq!(book.close_through(6, &[replay]), Err(Error::BadReceipt));
        assert_eq!(serde_json::to_vec(&book).unwrap(), saved);
        assert_eq!(book.promise("other-promise").unwrap().status, PromiseStatus::Pending);
    }
    #[test]
    fn promises_do_not_grant_rights_without_qualifying_ledger_fact() {
        let b = signed();
        for i in 0..7 {
            let mut r = receipt();
            match i {
                0 => r.beneficiary = "c".into(),
                1 => r.issuer = "c".into(),
                2 => r.grant = Grant::Office("clerk".into()),
                3 => r.condition = "requested_only".into(),
                4 => r.condition_day = 6,
                5 => r.granted_day = 6,
                _ => r.promise = "unknown".into(),
            }
            let mut copy = b.clone();
            assert_eq!(copy.close_through(7, &[r]), Err(Error::BadReceipt));
            assert_eq!(copy, b);
        }
    }
    #[test]
    fn default_penalizes_all_future_tables_but_not_other_signers() {
        let mut b = signed();
        b.close_through(5, &[]).unwrap();
        assert_eq!(b.credit("a"), 35);
        assert_eq!(b.loyalty_delta("b", "a"), -20);
        assert_eq!(
            b.fallout("guild"),
            FactionFallout {
                discontent: 22,
                defection_risk: 18,
                disclosure_risk: 15
            }
        );
        let mut f = table();
        f.day = 6;
        f.respondent = "other".into();
        let mut o = offer();
        o.reservations.clear();
        o.promise = None;
        o.id = "unrelated".into();
        o.appeal_to_affinity = false;
        o.reservation_points = 25;
        assert_eq!(b.quote(&catalog(), &f, &o).unwrap().required_points, 32);
        assert!(!b.quote(&catalog(), &f, &o).unwrap().accepted);
        f.issuer = "third".into();
        assert!(b.quote(&catalog(), &f, &o).unwrap().accepted);
        assert_eq!(b.close_through(6, &[receipt()]), Err(Error::BadReceipt));
        assert_eq!(b.credit("a"), 35);
    }
    #[test]
    fn multiple_outstanding_promises_release_retention_only_after_last() {
        let mut b = signed();
        let f = table();
        let mut o = offer();
        o.reservations.clear();
        o.id = "second".into();
        o.reservation_points = 50;
        let p = o.promise.as_mut().unwrap();
        p.id = "later".into();
        p.due_day = 7;
        b.sign(&catalog(), &f, &o, &attest(&f, &o)).unwrap();
        b.close_through(5, &[receipt()]).unwrap();
        assert!(b.is_retained("b"));
        b.close_through(7, &[]).unwrap();
        assert!(!b.is_retained("b"));
    }
    #[test]
    fn two_fresh_promises_cannot_spend_the_same_receipt() {
        let mut b = signed();
        let f = table();
        let mut o = offer();
        o.reservations.clear();
        o.id = "second".into();
        o.reservation_points = 50;
        o.promise.as_mut().unwrap().id = "p2".into();
        b.sign(&catalog(), &f, &o, &attest(&f, &o)).unwrap();
        let mut r2 = receipt();
        r2.promise = "p2".into();
        let before = b.clone();
        assert_eq!(b.close_through(5, &[receipt(), r2]), Err(Error::BadReceipt));
        assert_eq!(b, before);
    }
    #[test]
    fn sliced_bulk_and_reversed_journal_yield_identical_save() {
        let mut b = signed();
        let f = table();
        let mut o = offer();
        o.id = "other".into();
        o.reservations.clear();
        o.reservation_points = 50;
        o.promise.as_mut().unwrap().id = "p2".into();
        b.sign(&catalog(), &f, &o, &attest(&f, &o)).unwrap();
        let mut r = receipt();
        r.promise = "p2".into();
        r.id = "summons".into();
        r.granted_day = 3;
        let mut reverse = b.clone();
        let mut split = b.clone();
        b.close_through(7, &[receipt(), r.clone()]).unwrap();
        reverse.close_through(7, &[r.clone(), receipt()]).unwrap();
        split.close_through(3, &[r]).unwrap();
        let bytes = serde_json::to_vec(&split).unwrap();
        split = BargainingBook::restore_json(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&split).unwrap(), bytes);
        split.close_through(7, &[receipt()]).unwrap();
        assert_eq!(b, reverse);
        assert_eq!(
            serde_json::to_vec(&b).unwrap(),
            serde_json::to_vec(&split).unwrap()
        );
    }
    #[test]
    fn loaded_pending_and_defaulted_state_is_canonical_and_corruption_is_rejected() {
        let mut b = signed();
        let pending = BargainingBook::restore_json(&serde_json::to_vec(&b).unwrap()).unwrap();
        assert!(pending.is_retained("b"));
        b.close_through(5, &[]).unwrap();
        let bytes = serde_json::to_vec(&b).unwrap();
        assert_eq!(
            serde_json::to_vec(&BargainingBook::restore_json(&bytes).unwrap()).unwrap(),
            bytes
        );
        let mut v = serde_json::to_value(&b).unwrap();
        v["promises"]["pledge"]["agreement"] = "missing".into();
        assert_eq!(
            BargainingBook::restore_json(&serde_json::to_vec(&v).unwrap()),
            Err(Error::BadSave)
        );
    }
    #[test]
    fn all_three_rights_require_the_corresponding_actual_grant() {
        for grant in [
            Grant::Office("post".into()),
            Grant::SpendingAuthority("repairs".into()),
            Grant::Concession("tram".into()),
        ] {
            let mut b = BargainingBook::default();
            let mut f = table();
            f.mandates.get_mut("mandate").unwrap().grant = grant.clone();
            let o = offer();
            b.sign(&catalog(), &f, &o, &attest(&f, &o)).unwrap();
            let mut r = receipt();
            r.grant = grant;
            assert_eq!(b.close_through(5, &[r]).unwrap(), vec!["pledge"]);
        }
    }
}
