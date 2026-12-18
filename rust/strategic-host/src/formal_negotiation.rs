//! Person-to-person bargaining. Free functions assess a snapshot. Only
//! InitialWorld::settle_negotiation posts a countersigned deal to the ledger.
use crate::{
    formal_bootstrap::{character_actions::LeverageDossier, ideology::Ideology},
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    negotiation_balance::{ChipKind, ChipSensitivity},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub use crate::formal_bootstrap::negotiation::{negotiation_reference, Agreement, Obligation, SignedOffer};

#[cfg(test)]
#[path = "formal_negotiation/world_tests.rs"]
mod world_tests;

// Gameplay points. Dossiers use the same value and lifetime as personal intrigue.
const LEVERAGE_POINTS: i64 = 12;
const BREACH_LIFETIME: i64 = 30 * MINUTES_PER_DAY;
const BREACH_PENALTY: u8 = 10;

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Asset {
    Cash,
    /// Commodity ID, in thousandths of a unit.
    Goods(String),
    /// Enterprise ID, in basis points of its equity.
    Shares(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Power {
    Vote,
    Nominate,
    Appoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Permission {
    TransferCash,
    TransferGoods,
    TransferShares,
    Pledge(Power),
    Endorse,
    UseLeverage,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerPromise {
    /// Fresh ID supplied by the issuing domain, shared by all notices of this promise.
    pub id: u64,
    pub power: Power,
    /// InitialWorld::negotiation_motion_subject for a vote, or "leader"/"minister"
    /// for a nomination or appointment. Ratified motions provide the final proof.
    pub subject: String,
    /// Historical event ID, or negotiation_reference(deal_id) for immediate activation.
    pub condition: String,
    pub due_minute: i64,
    /// Additional people privy to the agreement. The beneficiary always knows.
    pub witnesses: BTreeSet<String>,
}

impl PowerPromise {
    pub(crate) fn valid_at_issue(&self, minute: i64) -> bool {
        minute >= 0
            && self.due_minute > minute
            && self.due_minute < MAX_AMOUNT
            && !self.subject.trim().is_empty()
            && !self.condition.trim().is_empty()
            && self.witnesses.iter().all(|id| !id.trim().is_empty())
    }
}

/// IDs are resolved in the giver's available inventory. A broken promise
/// carries its own provenance since a crisis dossier cannot describe it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum LeverageRef {
    Dossier(u64),
    PromiseBreach(u64),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BreachLeverage {
    pub promise_id: u64,
    pub owner: String,
    pub defaulter: String,
    pub collected_minute: i64,
    pub expires_minute: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NegotiationChip {
    Material {
        asset: Asset,
        amount: i64,
    },
    PowerPromise(PowerPromise),
    /// Cash held against this side's promise. It is not an immediate payment.
    Guarantee { promise_id: u64, amount: i64 },
    /// Resonance alone, or an explicit endorsement of the other party's platform.
    Ideology {
        endorse: bool,
    },
    Leverage(LeverageRef),
}

#[derive(Clone, Debug)]
pub struct Negotiator {
    pub person: String,
    pub organization: String,
    pub permissions: BTreeSet<Permission>,
    pub ideology: Ideology,
    /// Current reliability on a 0..=100 scale.
    pub credit: u8,
    pub available: BTreeMap<Asset, i64>,
    /// Supply only live sources from InitialWorld::character_leverage_available.
    pub dossiers: BTreeMap<u64, LeverageDossier>,
    /// Unspent evidence held by this person, keyed by promise ID.
    pub breaches: BTreeMap<u64, BreachLeverage>,
}

#[derive(Clone, Debug)]
pub struct NegotiationContext {
    pub minute: i64,
    pub proposer: Negotiator,
    pub respondent: Negotiator,
    /// Prohibitions in each issuing organization's charter override personal powers.
    pub charter_bans: BTreeMap<String, BTreeSet<Permission>>,
    pub offered: Vec<NegotiationChip>,
    pub requested: Vec<NegotiationChip>,
    /// Points per whole good or entire enterprise. Cash is the numeraire.
    pub quotes: BTreeMap<Asset, i64>,
    pub sensitivity: ChipSensitivity,
    /// Proposer-side persuasion/golden-finger weight multipliers (in percent, 100 = 1.0x).
    /// Only affects bargaining valuation of offered terms, never mints cash or assets.
    pub proposer_weights: ChipSensitivity,
    pub threshold: i64,
    pub counteroffer_margin: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Side {
    Offered,
    Requested,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockReason {
    MissingPermission(Permission),
    CharterProhibits(Permission),
    InsufficientAssets,
    UnavailableLeverage,
    DuplicateTerm,
    InvalidTerm,
    InvalidContext,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    Accepted,
    Counteroffer { additional_points: i64 },
    Rejected,
    Blocked(BlockReason),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemScore {
    pub side: Side,
    pub index: usize,
    pub kind: ChipKind,
    /// Signed points from the respondent's perspective, after sensitivity.
    pub points: i64,
    pub blocked_by: Option<BlockReason>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NegotiationVerdict {
    pub items: Vec<ItemScore>,
    pub total: i64,
    pub decision: Decision,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingTransfer {
    pub from: String,
    pub to: String,
    pub asset: Asset,
    pub amount: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PromiseStatus {
    Pending,
    Fulfilled,
    Defaulted,
    Expired,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromiseRecord {
    pub terms: PowerPromise,
    pub promisor: String,
    pub beneficiary: String,
    pub organization: String,
    pub issued_minute: i64,
    pub status: PromiseStatus,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreditChange {
    pub person: String,
    pub before: u8,
    pub after: u8,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NegotiationSettlement {
    pub transfers: Vec<PendingTransfer>,
    pub guarantees: BTreeMap<u64, i64>,
    /// Insert fresh pending records. Defaults replace only the matching pending record.
    pub promises: Vec<PromiseRecord>,
    /// (Endorser, beneficiary) pairs.
    pub endorsements: Vec<(String, String)>,
    /// Remove each reference from that holder only.
    pub consumed_leverage: Vec<(String, LeverageRef)>,
    pub new_leverage: Vec<BreachLeverage>,
    pub credit_change: Option<CreditChange>,
}

impl NegotiationContext {
    pub fn apply_character_profiles(
        &mut self,
        proposer: &wwo_character_core::ProposerModifiers,
        respondent: &wwo_character_core::NegotiationAppetite,
    ) {
        self.sensitivity = ChipSensitivity {
            material: respondent.material_pct,
            power_promissory: respondent.power_pct,
            ideology_resonance: respondent.ideology_pct,
            leverage_threat: respondent.leverage_pct,
        };
        self.proposer_weights = ChipSensitivity {
            material: (proposer.material_mul_bps / 100).clamp(50, 300),
            power_promissory: (proposer.power_mul_bps / 100).clamp(50, 300),
            ideology_resonance: (proposer.ideology_mul_bps / 100).clamp(50, 300),
            leverage_threat: (proposer.leverage_mul_bps / 100).clamp(50, 300),
        };
        self.threshold = (self.threshold + respondent.threshold_delta).max(1);
        self.counteroffer_margin = (self.counteroffer_margin + respondent.counteroffer_margin_delta).max(0);
    }

    fn sides(&self) -> [(Side, &Negotiator, &Negotiator, &[NegotiationChip]); 2] {
        [
            (Side::Offered, &self.proposer, &self.respondent, &self.offered),
            (Side::Requested, &self.respondent, &self.proposer, &self.requested),
        ]
    }

    fn valid(&self) -> bool {
        (0..=MAX_AMOUNT).contains(&self.minute)
            && self.threshold > 0
            && self.counteroffer_margin >= 0
            && self.proposer.person != self.respondent.person
            && [&self.proposer, &self.respondent]
                .iter()
                .all(|p| !p.person.trim().is_empty() && !p.organization.trim().is_empty() && p.credit <= 100)
    }
}

impl NegotiationChip {
    fn kind(&self) -> ChipKind {
        match self {
            Self::Material { .. } | Self::Guarantee { .. } => ChipKind::Material,
            Self::PowerPromise(_) => ChipKind::PowerPromissory,
            Self::Ideology { .. } => ChipKind::IdeologyResonance,
            Self::Leverage(_) => ChipKind::LeverageThreat,
        }
    }

    fn permission(&self) -> Option<Permission> {
        Some(match self {
            Self::Material { asset, .. } => match asset {
                Asset::Cash => Permission::TransferCash,
                Asset::Goods(_) => Permission::TransferGoods,
                Asset::Shares(_) => Permission::TransferShares,
            },
            Self::PowerPromise(p) => Permission::Pledge(p.power),
            Self::Guarantee { .. } => Permission::TransferCash,
            Self::Ideology { endorse: true } => Permission::Endorse,
            Self::Ideology { endorse: false } => return None,
            Self::Leverage(_) => Permission::UseLeverage,
        })
    }
}

impl Negotiator {
    fn holds(&self, evidence: LeverageRef, against: &Self, minute: i64) -> bool {
        match evidence {
            LeverageRef::Dossier(id) => self.dossiers.get(&id).is_some_and(|d| {
                d.id == id
                    && d.owner == self.person
                    && d.targets(&against.person, &against.organization)
                    && d.used.is_none()
                    && (d.collected_minute..d.expires_minute).contains(&minute)
            }),
            LeverageRef::PromiseBreach(id) => self.breaches.get(&id).is_some_and(|b| {
                b.promise_id == id
                    && b.owner == self.person
                    && b.defaulter == against.person
                    && (b.collected_minute..b.expires_minute).contains(&minute)
            }),
        }
    }
}

/// Reservations last for one assessment. Incoming assets cannot finance outgoing legs.
#[derive(Default)]
struct Commitments<'a> {
    quantities: BTreeMap<(Side, &'a Asset), i64>,
    promises: BTreeSet<u64>,
    guarantees: BTreeSet<u64>,
    powers: BTreeSet<(Side, Power, &'a str)>,
    ideology: BTreeSet<Side>,
    evidence: BTreeSet<LeverageRef>,
}

impl<'a> Commitments<'a> {
    /// Keep the quote as a fraction until the respondent's weight has been applied.
    fn reserve_material(
        &mut self,
        ctx: &NegotiationContext,
        side: Side,
        giver: &Negotiator,
        asset: &'a Asset,
        amount: i64,
    ) -> Result<(i128, i128), BlockReason> {
        use BlockReason::{InsufficientAssets, InvalidTerm};
        if !(1..=MAX_AMOUNT).contains(&amount) {
            return Err(InvalidTerm);
        }
        let units = match asset {
            Asset::Cash => 1,
            Asset::Goods(id) if !id.trim().is_empty() => 1_000,
            Asset::Shares(id) if !id.trim().is_empty() => 10_000,
            _ => return Err(InvalidTerm),
        };
        let quote = if *asset == Asset::Cash {
            1
        } else {
            ctx.quotes.get(asset).copied().filter(|v| (1..=MAX_AMOUNT).contains(v)).ok_or(InvalidTerm)?
        };
        let reserved = self.quantities.entry((side, asset)).or_default();
        let combined = reserved.checked_add(amount).ok_or(InsufficientAssets)?;
        let limit = if matches!(asset, Asset::Shares(_)) { 10_000 } else { MAX_AMOUNT };
        if combined > limit || combined > giver.available.get(asset).copied().unwrap_or(0) {
            return Err(InsufficientAssets);
        }
        *reserved = combined;
        Ok((i128::from(amount) * i128::from(quote), units))
    }

    fn score(
        &mut self,
        ctx: &NegotiationContext,
        side: Side,
        giver: &Negotiator,
        receiver: &Negotiator,
        chip: &'a NegotiationChip,
    ) -> Result<i64, BlockReason> {
        use BlockReason::*;
        if let Some(p) = chip.permission() {
            if ctx.charter_bans.get(&giver.organization).is_some_and(|bans| bans.contains(&p)) {
                return Err(CharterProhibits(p));
            }
            if !giver.permissions.contains(&p) {
                return Err(MissingPermission(p));
            }
        }

        let weights = ctx.sensitivity;
        let (value, units, percent): (i128, i128, u16) = match chip {
            NegotiationChip::Material { asset, amount } => {
                let (value, units) = self.reserve_material(ctx, side, giver, asset, *amount)?;
                (value, units, weights.material)
            }
            NegotiationChip::Guarantee { promise_id, amount } => {
                let terms = if side == Side::Offered { &ctx.offered } else { &ctx.requested };
                if !terms.iter().any(|term| matches!(term, NegotiationChip::PowerPromise(p) if p.id == *promise_id)) {
                    return Err(InvalidTerm);
                }
                if !self.guarantees.insert(*promise_id) { return Err(DuplicateTerm); }
                self.reserve_material(ctx, side, giver, &Asset::Cash, *amount)?;
                (0, 1, weights.material)
            }
            NegotiationChip::PowerPromise(p) => {
                if !p.valid_at_issue(ctx.minute) {
                    return Err(InvalidTerm);
                }
                if !self.promises.insert(p.id) || !self.powers.insert((side, p.power, &p.subject)) {
                    return Err(DuplicateTerm);
                }
                // Gameplay values. Credit discounts promises received, never the
                // respondent's own cost of performing a requested obligation.
                let face = match p.power {
                    Power::Vote => 12,
                    Power::Nominate => 20,
                    Power::Appoint => 30,
                };
                let credit = if side == Side::Offered { giver.credit } else { 100 };
                (face * i128::from(credit), 100, weights.power_promissory)
            }
            NegotiationChip::Ideology { endorse } => {
                // An endorsement includes the underlying resonance, count it once.
                if !self.ideology.insert(side) {
                    return Err(DuplicateTerm);
                }
                let points = if *endorse { 16 } else { 8 };
                let aligned = giver.ideology == receiver.ideology;
                (if aligned { points } else { -points }, 1, weights.ideology_resonance)
            }
            NegotiationChip::Leverage(reference) => {
                if !giver.holds(*reference, receiver, ctx.minute) {
                    return Err(UnavailableLeverage);
                }
                if !self.evidence.insert(*reference) {
                    return Err(DuplicateTerm);
                }
                (i128::from(LEVERAGE_POINTS), 1, weights.leverage_threat)
            }
        };
        // Round benefits down and costs up so splitting a term cannot improve the deal.
        let effective_pct = if side == Side::Offered {
            let p = u128::from(ctx.proposer_weights.percent(chip.kind()));
            (i128::from(percent) * p as i128 / 100).max(1)
        } else {
            i128::from(percent)
        };
        let numerator = value.abs() * effective_pct;
        let denominator = units * 100;
        let points = if side == Side::Requested || value < 0 {
            -((numerator + denominator - 1) / denominator)
        } else {
            numerator / denominator
        };
        i64::try_from(points).map_err(|_| InvalidTerm)
    }
}

pub fn evaluate_negotiation(ctx: &NegotiationContext) -> NegotiationVerdict {
    let mut commitments = Commitments::default();
    let mut items = Vec::with_capacity(ctx.offered.len() + ctx.requested.len());
    let mut total = 0i64;
    let mut block = (!ctx.valid()).then_some(BlockReason::InvalidContext);
    for (side, giver, receiver, terms) in ctx.sides() {
        for (index, chip) in terms.iter().enumerate() {
            let result = commitments.score(ctx, side, giver, receiver, chip).and_then(|points| {
                total = total.checked_add(points).ok_or(BlockReason::InvalidTerm)?;
                Ok(points)
            });
            block = block.or(result.err());
            items.push(ItemScore {
                side,
                index,
                kind: chip.kind(),
                points: result.unwrap_or(0),
                blocked_by: result.err(),
            });
        }
    }
    let decision = if let Some(reason) = block {
        Decision::Blocked(reason)
    } else if total >= ctx.threshold {
        Decision::Accepted
    } else if total > 0 && ctx.threshold - total <= ctx.counteroffer_margin {
        Decision::Counteroffer { additional_points: ctx.threshold - total }
    } else {
        Decision::Rejected
    };
    NegotiationVerdict { items, total, decision }
}

/// Re-evaluate this exact snapshot so a stale acceptance cannot authorize a new deal.
pub fn settle_negotiation(ctx: &NegotiationContext) -> Option<NegotiationSettlement> {
    prepare_settlement(ctx).ok()
}

pub(crate) fn prepare_settlement(ctx: &NegotiationContext) -> Result<NegotiationSettlement, Decision> {
    let decision = evaluate_negotiation(ctx).decision;
    if decision != Decision::Accepted { return Err(decision); }
    let mut settlement = NegotiationSettlement::default();
    for (_, giver, receiver, terms) in ctx.sides() {
        for chip in terms {
            match chip {
                NegotiationChip::Material { asset, amount } => settlement.transfers.push(PendingTransfer {
                    from: giver.person.clone(),
                    to: receiver.person.clone(),
                    asset: asset.clone(),
                    amount: *amount,
                }),
                NegotiationChip::PowerPromise(terms) => settlement.promises.push(PromiseRecord {
                    terms: terms.clone(),
                    promisor: giver.person.clone(),
                    beneficiary: receiver.person.clone(),
                    organization: giver.organization.clone(),
                    issued_minute: ctx.minute,
                    status: PromiseStatus::Pending,
                }),
                NegotiationChip::Guarantee { promise_id, amount } => {
                    settlement.guarantees.insert(*promise_id, *amount);
                }
                NegotiationChip::Ideology { endorse: true } => {
                    settlement.endorsements.push((giver.person.clone(), receiver.person.clone()));
                }
                NegotiationChip::Ideology { endorse: false } => {}
                NegotiationChip::Leverage(reference) => {
                    settlement.consumed_leverage.push((giver.person.clone(), *reference));
                }
            }
        }
    }
    Ok(settlement)
}

/// The deadline is inclusive. Only an activation observed between issue and
/// deadline makes an unfulfilled promise actionable. Apply the replacement
/// record and its credit/evidence changes together.
pub fn settle_promise_breach(
    record: &PromiseRecord,
    promisor: &Negotiator,
    minute: i64,
    events: &BTreeMap<String, i64>,
) -> Option<NegotiationSettlement> {
    let terms = &record.terms;
    let trigger = events.get(&terms.condition)?;
    if record.promisor != promisor.person { return None; }
    breach_at(record, promisor.credit, minute, *trigger)
}

pub(crate) fn breach_at(
    record: &PromiseRecord, credit: u8, minute: i64, trigger: i64,
) -> Option<NegotiationSettlement> {
    let terms = &record.terms;
    if record.status != PromiseStatus::Pending
        || !terms.valid_at_issue(record.issued_minute)
        || record.promisor == record.beneficiary
        || record.beneficiary.trim().is_empty()
        || record.promisor.trim().is_empty()
        || credit > 100
        || minute <= terms.due_minute
        || minute > MAX_AMOUNT
        || !(record.issued_minute..=terms.due_minute).contains(&trigger)
    {
        return None;
    }
    // A delayed tick must neither renew expired leverage nor forgive the default.
    let collected_minute = terms.due_minute + 1;
    let expires_minute = (collected_minute + BREACH_LIFETIME).min(MAX_AMOUNT);
    let mut new_leverage = Vec::new();
    if minute < expires_minute {
        let mut holders = terms.witnesses.clone();
        holders.insert(record.beneficiary.clone());
        holders.remove(&record.promisor);
        new_leverage.extend(holders.into_iter().map(|owner| BreachLeverage {
            promise_id: terms.id,
            owner,
            defaulter: record.promisor.clone(),
            collected_minute,
            expires_minute,
        }));
    }
    Some(NegotiationSettlement {
        promises: vec![PromiseRecord { status: PromiseStatus::Defaulted, ..record.clone() }],
        credit_change: Some(CreditChange {
            person: record.promisor.clone(),
            before: credit,
            after: credit.saturating_sub(BREACH_PENALTY),
        }),
        new_leverage,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{character_actions::LeverageSource, dynamic_crises::CrisisKind};
    use NegotiationChip::{Leverage, Material};
    use Permission::*;

    fn party(person: &str) -> Negotiator {
        Negotiator {
            person: person.into(),
            organization: format!("org:{person}"),
            permissions: [TransferCash, TransferGoods, TransferShares, Endorse, UseLeverage].into(),
            ideology: Ideology::Liberal,
            credit: 100,
            available: [(Asset::Cash, 100)].into(),
            dossiers: BTreeMap::new(),
            breaches: BTreeMap::new(),
        }
    }

    fn cash(amount: i64) -> NegotiationChip {
        Material { asset: Asset::Cash, amount }
    }

    fn proposal(amount: i64) -> NegotiationContext {
        NegotiationContext {
            minute: 10,
            proposer: party("a"),
            respondent: party("b"),
            charter_bans: BTreeMap::new(),
            offered: vec![cash(amount)],
            requested: vec![],
            quotes: BTreeMap::new(),
            sensitivity: ChipSensitivity::NEUTRAL,
            proposer_weights: ChipSensitivity::NEUTRAL,
            threshold: 50,
            counteroffer_margin: 4,
        }
    }

    fn promise(power: Power) -> NegotiationChip {
        NegotiationChip::PowerPromise(PowerPromise {
            id: 7,
            power,
            subject: "chair".into(),
            condition: "election".into(),
            due_minute: 20,
            witnesses: ["a".into(), "b".into(), "c".into()].into(),
        })
    }

    #[test]
    fn material_trade_preserves_units_directions_and_balances() {
        let mut ctx = proposal(80);
        let grain = Asset::Goods("grain".into());
        let shares = Asset::Shares("mill".into());
        ctx.quotes = [(grain.clone(), 10), (shares.clone(), 100)].into();
        ctx.respondent.available = [(grain.clone(), 2_000), (shares.clone(), 1_000)].into();
        ctx.requested = vec![
            Material { asset: grain.clone(), amount: 2_000 },
            Material { asset: shares.clone(), amount: 1_000 },
        ];
        let verdict = evaluate_negotiation(&ctx);
        assert_eq!(verdict.decision, Decision::Accepted);
        assert_eq!(verdict.items.iter().map(|i| i.points).collect::<Vec<_>>(), [80, -20, -10]);
        assert_eq!(verdict.total, 50);
        let settled = settle_negotiation(&ctx).unwrap();
        assert_eq!(
            settled.transfers,
            [
                PendingTransfer { from: "a".into(), to: "b".into(), asset: Asset::Cash, amount: 80 },
                PendingTransfer { from: "b".into(), to: "a".into(), asset: grain, amount: 2_000 },
                PendingTransfer { from: "b".into(), to: "a".into(), asset: shares, amount: 1_000 },
            ]
        );
        assert!(settled.promises.is_empty());
        assert_eq!(ctx.proposer.available[&Asset::Cash], 100);
        assert_eq!(settle_negotiation(&ctx), Some(settled));
    }

    #[test]
    fn missing_permission_and_charter_ban_override_surplus_on_either_side() {
        let mut ctx = proposal(100);
        let power = Pledge(Power::Appoint);
        ctx.requested.push(promise(Power::Appoint));
        ctx.proposer.permissions.insert(power);
        let verdict = evaluate_negotiation(&ctx);
        assert_eq!(verdict.decision, Decision::Blocked(BlockReason::MissingPermission(power)));
        assert_eq!(verdict.items[1].side, Side::Requested);
        assert!(settle_negotiation(&ctx).is_none());

        ctx.respondent.permissions.insert(power);
        assert_eq!(evaluate_negotiation(&ctx).decision, Decision::Accepted);
        ctx.charter_bans.insert(ctx.respondent.organization.clone(), [power].into());
        assert_eq!(
            evaluate_negotiation(&ctx).decision,
            Decision::Blocked(BlockReason::CharterProhibits(power))
        );
        assert!(settle_negotiation(&ctx).is_none());
        ctx.proposer.permissions.remove(&TransferCash);
        let items = evaluate_negotiation(&ctx).items;
        assert_eq!(items[0].blocked_by, Some(BlockReason::MissingPermission(TransferCash)));
        assert_eq!(items[1].blocked_by, Some(BlockReason::CharterProhibits(power)));
    }

    #[test]
    fn breach_only_reaches_informed_holders_and_debits_the_promisor_once() {
        let mut ctx = proposal(80);
        ctx.respondent.permissions.insert(Pledge(Power::Vote));
        ctx.requested.push(promise(Power::Vote));
        let deal = settle_negotiation(&ctx).unwrap();
        let record = &deal.promises[0];
        assert_eq!(record.promisor, "b");
        assert_eq!(record.beneficiary, "a");
        assert_eq!(record.status, PromiseStatus::Pending);
        assert!(deal.new_leverage.is_empty());
        let events = BTreeMap::from([("election".into(), 15)]);
        let breach = settle_promise_breach(record, &ctx.respondent, 21, &events).unwrap();
        assert_eq!(breach.credit_change, Some(CreditChange { person: "b".into(), before: 100, after: 90 }));
        assert_eq!(breach.new_leverage.iter().map(|b| b.owner.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert!(breach.new_leverage.iter().all(|b| b.defaulter == "b" && b.promise_id == 7));
        assert_eq!(breach.promises[0].status, PromiseStatus::Defaulted);
        assert!(settle_promise_breach(&breach.promises[0], &ctx.respondent, 22, &events).is_none());

        ctx.minute = 22;
        ctx.proposer.breaches.insert(7, breach.new_leverage[0].clone());
        ctx.requested.clear();
        let evidence = LeverageRef::PromiseBreach(7);
        ctx.offered = vec![cash(38), Leverage(evidence)];
        assert_eq!(settle_negotiation(&ctx).unwrap().consumed_leverage, [("a".into(), evidence)]);
    }

    #[test]
    fn delayed_default_cannot_refresh_expired_evidence_or_underflow_credit() {
        let mut ctx = proposal(60);
        ctx.proposer.permissions.insert(Pledge(Power::Vote));
        ctx.offered.push(promise(Power::Vote));
        let deal = settle_negotiation(&ctx).unwrap();
        let record = &deal.promises[0];
        let events = BTreeMap::from([("election".into(), 20)]);
        ctx.proposer.credit = 3;
        let settle_at = |minute| settle_promise_breach(record, &ctx.proposer, minute, &events).unwrap();
        let first = settle_at(21);
        assert_eq!(first, settle_at(22));
        let delayed = settle_at(first.new_leverage[0].expires_minute);
        assert!(delayed.new_leverage.is_empty());
        assert_eq!(delayed.credit_change, Some(CreditChange { person: "a".into(), before: 3, after: 0 }));
        assert_eq!(delayed.promises[0].status, PromiseStatus::Defaulted);
    }

    #[test]
    fn untriggered_pending_and_fulfilled_promises_cannot_default() {
        let mut ctx = proposal(40);
        ctx.proposer.permissions.insert(Pledge(Power::Nominate));
        ctx.proposer.credit = 50;
        ctx.offered.push(promise(Power::Nominate));
        assert_eq!(evaluate_negotiation(&ctx).total, 50);
        let mut record = settle_negotiation(&ctx).unwrap().promises.remove(0);
        let check = |record: &PromiseRecord, now, event| {
            let events = BTreeMap::from([(String::from("election"), event)]);
            settle_promise_breach(record, &ctx.proposer, now, &events)
        };
        assert!(settle_promise_breach(&record, &ctx.proposer, 21, &BTreeMap::new()).is_none());
        assert!(check(&record, 21, 9).is_none());
        assert!(check(&record, 22, 21).is_none());
        assert!(check(&record, 20, 15).is_none());
        record.status = PromiseStatus::Fulfilled;
        assert!(check(&record, 21, 15).is_none());
    }

    #[test]
    fn ideology_conflict_turns_a_sufficient_offer_into_rejection() {
        let mut ctx = proposal(52);
        ctx.offered.push(NegotiationChip::Ideology { endorse: true });
        assert_eq!(settle_negotiation(&ctx).unwrap().endorsements, [("a".into(), "b".into())]);
        ctx.respondent.ideology = Ideology::Conservative;
        let verdict = evaluate_negotiation(&ctx);
        assert_eq!(verdict.items[1].points, -16);
        assert_eq!(verdict.decision, Decision::Rejected);
        assert!(settle_negotiation(&ctx).is_none());
    }

    #[test]
    fn counteroffer_and_overcommitted_assets_never_settle() {
        let mut ctx = proposal(47);
        assert_eq!(evaluate_negotiation(&ctx).decision, Decision::Counteroffer { additional_points: 3 });
        assert!(settle_negotiation(&ctx).is_none());
        ctx.offered.push(cash(54));
        assert_eq!(evaluate_negotiation(&ctx).decision, Decision::Blocked(BlockReason::InsufficientAssets));
        assert!(settle_negotiation(&ctx).is_none());
    }

    #[test]
    fn p75_dossier_desertion_follows_the_person_not_their_former_government() {
        let mut ctx = proposal(38);
        let evidence = LeverageRef::Dossier(7);
        ctx.proposer.dossiers.insert(7, LeverageDossier {
            id: 7, owner: "a".into(), government: "org:former".into(),
            source: LeverageSource::ArmyDesertion {
                person: "b".into(), from: "army:old".into(), to: "army:new".into(),
            },
            collected_minute: 10, expires_minute: 20, used: None,
        });
        ctx.offered.push(Leverage(evidence));
        assert_eq!(settle_negotiation(&ctx).unwrap().consumed_leverage, [("a".into(), evidence)]);
        ctx.respondent.person = "c".into();
        ctx.respondent.organization = "org:former".into();
        assert_eq!(evaluate_negotiation(&ctx).decision, Decision::Blocked(BlockReason::UnavailableLeverage));
        ctx.respondent.person = "b".into();
        ctx.minute = 20;
        assert!(settle_negotiation(&ctx).is_none());
    }

    #[test]
    fn dossier_must_be_live_owned_targeted_and_spent_only_once() {
        let mut ctx = proposal(38);
        let evidence = LeverageRef::Dossier(3);
        ctx.proposer.dossiers.insert(
            3,
            LeverageDossier {
                id: 3,
                owner: "a".into(),
                government: "org:b".into(),
                source: LeverageSource::DynamicCrisis { crisis: 1, kind: CrisisKind::Famine },
                collected_minute: 10,
                expires_minute: 20,
                used: None,
            },
        );
        ctx.offered.push(Leverage(evidence));
        assert_eq!(settle_negotiation(&ctx).unwrap().consumed_leverage, [("a".into(), evidence)]);
        ctx.offered.push(Leverage(evidence));
        assert_eq!(evaluate_negotiation(&ctx).decision, Decision::Blocked(BlockReason::DuplicateTerm));
        ctx.offered.pop();
        ctx.minute = 20;
        assert!(settle_negotiation(&ctx).is_none());
        ctx.minute = 15;
        ctx.respondent.organization = "org:c".into();
        assert!(settle_negotiation(&ctx).is_none());
        ctx.respondent.organization = "org:b".into();
        ctx.proposer.dossiers.get_mut(&3).unwrap().owner = "c".into();
        assert!(settle_negotiation(&ctx).is_none());
    }
}
