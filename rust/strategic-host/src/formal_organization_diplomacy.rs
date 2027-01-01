//! Bilateral diplomacy between registered political organizations. Day zero is 1900-01-01.
use super::{
    invalid, local_id,
    organization_registration::{InitialController, TerritorialChange, TerritorialEvent, TerritorialOrder},
    InitialWorld, OrganizationDirectory, MINUTES_PER_DAY,
};
use crate::administrative::{AdminId, Occupation};
use crate::negotiation_balance::{meeting::{Choices, Meeting}, ChipKind, Pan};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TreatyKind { Alliance, NonAggression, TradeAgreement, Embargo, Blockade }

use super::organization_registration::{GovernmentScaffold, GovernmentStatus};

impl InitialWorld {
    // Geographic subjects have fiscal identity, not a sovereign diplomatic vote.
    fn subject_parent<'a>(&'a self, child: &GovernmentScaffold) -> Option<&'a GovernmentScaffold> {
        if !child.valid_on("1900-01-01") || !matches!(child.status,
            GovernmentStatus::Dependency | GovernmentStatus::Colony | GovernmentStatus::Dominion) { return None; }
        let parent = self.government_scaffold(child.controller?)?;
        (parent.valid_on("1900-01-01") && parent.status == GovernmentStatus::Sovereign).then_some(parent)
    }

    pub(super) fn fiscal_subject(&self, owner: &str) -> Option<(&GovernmentScaffold, &GovernmentScaffold)> {
        let row = self.government_scaffold_for_polity(owner.strip_prefix("organization:gov_")?)?;
        Some((row, self.subject_parent(row)?))
    }

    pub(super) fn imperial_district(&self, district: AdminId) -> Option<(&GovernmentScaffold, &GovernmentScaffold)> {
        let row = self.district_government_scaffold(district)?;
        let parent = self.subject_parent(row)?;
        let live = self.administration().get(district)?;
        if live.contested || live.occupation == Occupation::Occupied || !self.diplomatic_actor(&parent.organization)
            || live.controlling_government_org_id.as_ref().is_some_and(|id| id != &parent.organization && id != &row.organization)
            || live.legal_polity_id != self.administrative_opening.initial.get(district)?.legal_polity_id {
            return None;
        }
        Some((row, parent))
    }

    pub(super) fn fiscal_district_owner(&self, district: AdminId) -> Option<&str> {
        self.imperial_district(district).map(|(child, _)| child.organization.as_str())
            .or_else(|| self.administration().get(district)?.controlling_government_org_id.as_deref()
                .filter(|g| self.diplomatic_actor(g)))
    }

    pub(super) fn recognized_fiscal_owner(&self, owner: &str) -> bool {
        self.political_organization(owner).is_some() || self.fiscal_subject(owner).is_some()
    }

    /// Civil jurisdiction follows the current district record. Losing a
    /// supply mandate does not cede land or grant a diplomatic vote.
    pub(super) fn jurisdiction_controller(&self, district: AdminId) -> Option<&str> {
        let state = self.administration().get(district)?;
        if state.contested { return None; }
        state.controlling_government_org_id.as_deref().or_else(||
            self.imperial_district(district).map(|(subject, _)| subject.organization.as_str()))
    }

    pub(super) fn supply_controller(&self, district: AdminId) -> Option<&str> {
        let state = self.administration().get(district)?;
        if state.contested { return None; }
        if let Some((subject, parent)) = self.imperial_district(district) {
            return self.fiscal_affiliation(subject, parent)
                .filter(|a| a.obligations.supplies && a.control.get() > 0)
                .map(|_| parent.organization.as_str());
        }
        state.controlling_government_org_id.as_deref()
    }
}

impl TreatyKind {
    fn unilateral(self) -> bool { matches!(self, Self::Embargo | Self::Blockade) }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Treaty {
    pub kind: TreatyKind,
    /// Only unilateral restrictions have an issuer.
    pub issuer: Option<String>,
    /// First day on which the treaty is no longer active.
    pub until_day: Option<u32>,
    /// Present only for an embargo actually imposed by the issuer's wartime review.
    /// An unmarked or legacy instrument never becomes revocable just because war ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wartime_review_day: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Conflict {
    #[default]
    Peace,
    War,
    Armistice { until_day: Option<u32> },
}

// One Boolean fact per side and warring pair is sufficient for the existing
// review. The first deliverable unreviewed report represents it, not a sum of casualties.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct OwnLossReceipt {
    battle: u64,
    filed: i64,
    arrives: i64,
    #[serde(default)]
    reviewed: bool,
}
fn no_loss_receipts(receipts: &[Option<OwnLossReceipt>; 2]) -> bool { receipts == &[None, None] }

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BilateralRelation {
    pub score: i16,
    pub conflict: Conflict,
    /// The last conflict transition; opening conflicts start on world day zero.
    pub conflict_changed_day: Option<i64>,
    #[serde(default, skip_serializing_if = "no_loss_receipts")]
    own_loss_receipts: [Option<OwnLossReceipt>; 2],
    pub crisis: Option<BilateralCrisis>,
    // Only new signed bilateral alliances promise automatic defensive accession.
    // Historical instruments retain their particular conditions.
    defensive_pact: bool,
    peace_mfn: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    port_grants: BTreeMap<String, PortGrant>,
    /// For a tributary relationship, the other party is the subject.
    pub suzerain: Option<String>,
    pub treaties: Vec<Treaty>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PortGrant {
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    host: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::bps")]
    import_cap_bp: u16,
    // No signed factory concession is the only safe legacy default.
    #[serde(default)]
    factories: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BilateralCrisis {
    pub opened_day: i64,
    pub until_day: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PeaceCommerce { ReopenTrade, ReopenTradeWithMfn }

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "payment", rename_all = "snake_case", deny_unknown_fields)]
pub enum PeacePayment {
    LumpSum { centimes: i64 },
    Installments { schedule: super::finance::Reparations },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TradeRestrictions {
    pub embargo: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum DiplomaticAction {
    SetRelation { score: i16 },
    PledgeCustoms { bond: String, share_bp: u16 },
    Conclude { treaty: TreatyKind, until_day: Option<u32> },
    Terminate { treaty: TreatyKind },
    /// Supplement to a live bilateral commercial treaty. The issuer owns the port.
    GrantPortTerms { port: String, import_cap_bp: u16, factories: bool },
    OpenCrisis { until_day: u32 },
    ResolveCrisis,
    DeclareWar,
    DefendAlly { declaration: String, principal: String },
    Armistice { until_day: Option<u32> },
    /// The issuer cedes these administrative IDs to the counterparty.
    MakePeace { cede: BTreeSet<AdminId> },
    MakePeaceWithReparations { cede: BTreeSet<AdminId>, terms: super::finance::Reparations },
    ConcludePeace {
        cede: BTreeSet<AdminId>, payment: Option<PeacePayment>,
        commerce: Option<PeaceCommerce>,
    },
}

/// A concluded diplomatic decision supplied by a simulation domain. Mutual
/// agreements represent both governments' assent.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DiplomaticOrder {
    pub id: String,
    pub issuer: String,
    pub counterparty: String,
    pub decision: DiplomaticAction,
}

const CESSION_PREFIX: &str = "diplomacy:cession:";

impl DiplomaticOrder {
    pub fn missing_cession(&self, choices: Choices) -> bool {
        matches!(&self.decision,
            DiplomaticAction::MakePeace { cede }
            | DiplomaticAction::MakePeaceWithReparations { cede, .. }
            | DiplomaticAction::ConcludePeace { cede, .. } if !cede.is_empty())
            && choices[ChipKind::Material.index()] != Some(Pan::Left)
    }

    pub(super) fn lump_sum(&self) -> Option<i64> {
        if let DiplomaticAction::ConcludePeace { payment: Some(PeacePayment::LumpSum { centimes }), .. } = &self.decision {
            Some(*centimes)
        } else { None }
    }

    pub(super) fn installments(&self) -> Option<&super::finance::Reparations> {
        match &self.decision {
            DiplomaticAction::MakePeaceWithReparations { terms, .. }
            | DiplomaticAction::ConcludePeace { payment: Some(PeacePayment::Installments { schedule: terms }), .. } => Some(terms),
            _ => None,
        }
    }

    fn transfer(&self) -> Option<TerritorialOrder> {
        let cede = match &self.decision {
            DiplomaticAction::MakePeace { cede }
            | DiplomaticAction::MakePeaceWithReparations { cede, .. }
            | DiplomaticAction::ConcludePeace { cede, .. } => cede,
            _ => return None,
        };
        if cede.is_empty() { return None }
        Some(TerritorialOrder {
            id: format!("{CESSION_PREFIX}{}", self.id),
            change: TerritorialChange::Transfer {
                regions: cede.clone(), from: self.issuer.clone(), to: self.counterparty.clone(),
            },
            occupation: Occupation::Unoccupied,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DiplomaticEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sequence: Option<u64>,
    pub minute: i64,
    /// Index of the first territorial outcome after this decision began.
    pub territorial_events_before: usize,
    pub order: DiplomaticOrder,
}

/// A clock-driven diplomatic outcome, reconstructed from the decision journal.
/// Its identity does not depend on polling, archive retention or save/load count.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArmisticeExpiration {
    pub event_id: String,
    pub day: i64,
    pub parties: [String; 2],
}

fn elapsed(until: Option<u32>, day: i64) -> bool {
    until.is_some_and(|end| i64::from(end) <= day)
}

impl BilateralRelation {
    pub(super) fn delivered_own_loss(&self, issuer: &str, other: &str, minute: i64) -> bool {
        self.conflict == Conflict::War && self.own_loss_receipts[usize::from(issuer > other)]
            .is_some_and(|r| !r.reviewed && r.arrives <= minute)
    }
    fn expire(&mut self, day: i64) -> Option<i64> {
        self.treaties.retain(|t| !elapsed(t.until_day, day));
        if self.crisis.is_some_and(|crisis| elapsed(Some(crisis.until_day), day)) { self.crisis = None; }
        if self.treaty_index(TreatyKind::Alliance, "").is_none() { self.defensive_pact = false; }
        if self.treaty_index(TreatyKind::TradeAgreement, "").is_none() { self.peace_mfn = false; self.port_grants.clear(); }
        if let Conflict::Armistice { until_day: Some(end) } = self.conflict {
            if i64::from(end) <= day {
                self.conflict = Conflict::War;
                self.own_loss_receipts = [None; 2];
                self.conflict_changed_day = Some(i64::from(end));
                return Some(i64::from(end));
            }
        }
        None
    }

    pub(super) fn treaty_index(&self, kind: TreatyKind, issuer: &str) -> Option<usize> {
        self.treaties.iter().position(|t| t.kind == kind &&
            (!kind.unilateral() || t.issuer.as_deref() == Some(issuer)))
    }

    pub(super) fn wartime_embargo(&self, issuer: &str) -> bool {
        self.treaty_index(TreatyKind::Embargo, issuer)
            .is_some_and(|i| self.treaties[i].wartime_review_day.is_some())
    }

    pub(super) fn has_peace_mfn(&self) -> bool {
        self.peace_mfn && self.treaty_index(TreatyKind::TradeAgreement, "").is_some()
    }

    fn may_declare(&self) -> bool {
        self.conflict == Conflict::Peace && !self.treaties.iter().any(|t|
            matches!(t.kind, TreatyKind::Alliance | TreatyKind::NonAggression))
    }

    fn apply(&mut self, order: &DiplomaticOrder, day: i64) -> io::Result<()> {
        use DiplomaticAction::*;
        match &order.decision {
            PledgeCustoms {bond, share_bp} if self.conflict != Conflict::War && local_id(bond)
                && bond.len()<=200 && (1..=10_000).contains(share_bp) => {},
            SetRelation { score } if (-100..=100).contains(score) => self.score = *score,
            Conclude { treaty, until_day } => {
                if elapsed(*until_day, day) || self.treaty_index(*treaty, &order.issuer).is_some()
                    || (!treaty.unilateral() && self.conflict != Conflict::Peace)
                    || (*treaty == TreatyKind::TradeAgreement && self.treaties.iter().any(|t| t.kind == TreatyKind::Embargo))
                {
                    return Err(invalid("incompatible diplomatic agreement or expiry"));
                }
                if treaty.unilateral() {
                    self.treaties.retain(|t| t.kind != TreatyKind::TradeAgreement);
                    self.peace_mfn = false;
                    self.port_grants.clear();
                }
                if *treaty == TreatyKind::Alliance { self.defensive_pact = true; }
                self.treaties.push(Treaty {
                    kind: *treaty, issuer: treaty.unilateral().then(|| order.issuer.clone()), until_day: *until_day,
                    wartime_review_day: None,
                });
            }
            GrantPortTerms { port, import_cap_bp, factories }
                if self.conflict == Conflict::Peace && self.treaty_index(TreatyKind::TradeAgreement, "").is_some()
                && *import_cap_bp <= 10_000 && !port.is_empty() && port.len() <= 192
                && (self.port_grants.contains_key(port) || self.port_grants.len() < 64) => {
                self.port_grants.insert(port.clone(), PortGrant {
                    host: order.issuer.clone(), import_cap_bp: *import_cap_bp, factories: *factories,
                });
            }
            Terminate { treaty } => {
                let i = self.treaty_index(*treaty, &order.issuer).ok_or_else(|| invalid("treaty is not in force"))?;
                self.treaties.remove(i);
                if *treaty == TreatyKind::Alliance { self.defensive_pact = false; }
                if *treaty == TreatyKind::TradeAgreement { self.peace_mfn = false; self.port_grants.clear(); }
            }
            OpenCrisis { until_day } if self.may_declare() && self.crisis.is_none()
                && !elapsed(Some(*until_day), day) && i64::from(*until_day) - day <= 90 => {
                self.crisis = Some(BilateralCrisis { opened_day: day, until_day: *until_day });
            }
            ResolveCrisis if self.crisis.is_some() => self.crisis = None,
            DeclareWar | DefendAlly { .. } if self.may_declare() => {
                self.treaties.retain(|t| t.kind.unilateral());
                self.defensive_pact = false;
                self.peace_mfn = false;
                self.port_grants.clear();
                self.crisis = None;
                self.suzerain = None;
                self.conflict = Conflict::War;
                self.own_loss_receipts = [None; 2];
                self.conflict_changed_day = Some(day);
                self.score = -100;
            }
            Armistice { until_day } if self.conflict == Conflict::War && !elapsed(*until_day, day) => {
                self.conflict = Conflict::Armistice { until_day: *until_day };
                self.own_loss_receipts = [None; 2];
                self.conflict_changed_day = Some(day);
            }
            MakePeace { .. } | MakePeaceWithReparations { .. } | ConcludePeace { .. }
                if self.conflict != Conflict::Peace => {
                if let Some(terms) = order.installments() { terms.validate(day)?; }
                if order.lump_sum().is_some_and(|v| !(1..=crate::formal_ledger::MAX_AMOUNT).contains(&v)) {
                    return Err(invalid("无效的一次性战争赔款"));
                }
                self.conflict = Conflict::Peace;
                self.own_loss_receipts = [None; 2];
                self.conflict_changed_day = Some(day);
                self.treaties.retain(|t| t.kind != TreatyKind::Blockade);
                if let ConcludePeace { commerce: Some(commerce), .. } = &order.decision {
                    self.treaties.retain(|t| !matches!(t.kind, TreatyKind::Embargo | TreatyKind::TradeAgreement));
                    self.treaties.push(Treaty { kind: TreatyKind::TradeAgreement, issuer: None, until_day: None, wartime_review_day: None });
                    self.peace_mfn = *commerce == PeaceCommerce::ReopenTradeWithMfn;
                }
            }
            _ => return Err(invalid("invalid bilateral relation or conflict transition")),
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum OpeningTie { Alliance, Suzerainty, TradeAgreement, Rivalry, War }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpeningRow {
    parties: [String; 2],
    tie: OpeningTie,
    score: i16,
    source: String,
}

pub(super) const DIPLOMACY_WINDOW: usize = 60;
const ARMISTICE_WINDOW: usize = 460;
const ORDER_PREFIX: &str = "diplomatic_order_";

// New saves preserve the actual bilateral state, not a log that must be
// replayed to discover whether the parties are still bound by a treaty.
#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Diplomacy {
    pairs: BTreeMap<String, BTreeMap<String, BilateralRelation>>,
    log: Vec<DiplomaticEvent>,
    #[serde(skip)]
    by_id: BTreeMap<String, usize>,
    next_sequence: u64,
    legacy_before_sequence: u64,
    event_count: u64,
    order_owners: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ai_review_day: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    ai_reviewed: BTreeSet<String>,
    expirations: Vec<ArmisticeExpiration>,
    expired_before_window: usize,
}

fn issued_sequence(id: &str) -> Option<u64> {
    let value = id.strip_prefix(ORDER_PREFIX)
        .or_else(|| id.rsplit_once('-').and_then(|(_, serial)| serial.strip_prefix(ORDER_PREFIX)))?;
    let sequence = value.parse::<u64>().ok()?;
    (value == sequence.to_string()).then_some(sequence)
}

fn sorted<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a < b { (a, b) } else { (b, a) }
}

impl Diplomacy {
    pub(super) fn opening(directory: &OrganizationDirectory) -> io::Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Opening { date: String, score_basis: String, relations: Vec<OpeningRow> }
        let seed: Opening = serde_json::from_slice(include_bytes!("../../../data/world_map/historical/diplomacy_1900.json"))?;
        if seed.date != super::START_DATE || seed.score_basis.is_empty() {
            return Err(invalid("invalid diplomacy opening date or score basis"));
        }
        let mut state = Self::default();
        for row in seed.relations {
            let [a, b] = &row.parties;
            if a == b || !directory.governments.contains(a) || !directory.governments.contains(b)
                || !(-100..=100).contains(&row.score) || row.source.is_empty()
            {
                return Err(invalid(format!("invalid opening diplomatic relation between {a} and {b}")));
            }
            let mut pair = BilateralRelation { score: row.score, ..Default::default() };
            match row.tie {
                OpeningTie::Rivalry => {}
                OpeningTie::War => pair.conflict = Conflict::War,
                OpeningTie::Suzerainty => pair.suzerain = Some(a.clone()),
                OpeningTie::Alliance | OpeningTie::TradeAgreement => pair.treaties.push(Treaty {
                    kind: if matches!(row.tie, OpeningTie::Alliance) { TreatyKind::Alliance } else { TreatyKind::TradeAgreement },
                    issuer: None, until_day: None, wartime_review_day: None,
                }),
            }
            let (left, right) = sorted(a, b);
            if state.pairs.entry(left.into()).or_default().insert(right.into(), pair).is_some() {
                return Err(invalid("duplicate opening diplomatic pair"));
            }
        }
        Ok(state)
    }

    fn relation(&self, a: &str, b: &str) -> &BilateralRelation {
        static NEUTRAL: BilateralRelation = BilateralRelation {
            score: 0, conflict: Conflict::Peace, conflict_changed_day: None, own_loss_receipts: [None; 2], crisis: None,
            defensive_pact: false, peace_mfn: false, port_grants: BTreeMap::new(), suzerain: None, treaties: Vec::new(),
        };
        let (left, right) = sorted(a, b);
        self.pairs.get(left).and_then(|r| r.get(right)).unwrap_or(&NEUTRAL)
    }

    pub(super) fn file_own_loss(&mut self, side: &str, opponent: &str, battle: u64, filed: i64, arrives: i64) {
        let (left, right) = sorted(side, opponent);
        let Some(pair) = self.pairs.get_mut(left).and_then(|r| r.get_mut(right)) else { return };
        if pair.conflict != Conflict::War { return; }
        let slot = &mut pair.own_loss_receipts[usize::from(side == right)];
        if slot.is_none_or(|old| battle > old.battle && (old.reviewed || arrives < old.arrives)) {
            *slot = Some(OwnLossReceipt { battle, filed, arrives, reviewed: false });
        }
    }

    pub(super) fn acknowledge_own_loss(&mut self, side: &str, opponent: &str, minute: i64) {
        let (left, right) = sorted(side, opponent);
        if let Some(r) = self.pairs.get_mut(left).and_then(|r| r.get_mut(right))
            .and_then(|p| p.own_loss_receipts[usize::from(side == right)].as_mut()) {
            if r.arrives <= minute { r.reviewed = true; }
        }
    }

    fn next(&self, order: &DiplomaticOrder, minute: i64) -> io::Result<BilateralRelation> {
        self.next_with_declaration(order, minute, None)
    }

    fn next_with_declaration(&self, order: &DiplomaticOrder, minute: i64,
        originating: Option<&DiplomaticEvent>) -> io::Result<BilateralRelation>
    {
        if !local_id(&order.id) || order.id.len() > 200 || order.issuer == order.counterparty {
            return Err(invalid("invalid diplomatic order ID or parties"));
        }
        if let DiplomaticAction::DefendAlly { declaration, principal } = &order.decision {
            let original = originating.filter(|event| &event.order.id == declaration)
                .or_else(|| self.by_id.get(declaration).and_then(|&i| self.log.get(i)));
            if !original.is_some_and(|event| event.minute == minute
                && event.order.issuer == order.counterparty && event.order.counterparty == *principal
                && matches!(event.order.decision, DiplomaticAction::DeclareWar))
                || self.relation(principal, &order.counterparty).conflict != Conflict::War
                || !self.relation(&order.issuer, principal).defensive_pact
            {
                return Err(invalid("同盟参战缺少同日宣战与有效防御承诺"));
            }
        }
        let mut pair = self.relation(&order.issuer, &order.counterparty).clone();
        pair.apply(order, minute / MINUTES_PER_DAY)?;
        Ok(pair)
    }

    fn commit(&mut self, event: DiplomaticEvent, pair: BilateralRelation) {
        let (a, b) = sorted(&event.order.issuer, &event.order.counterparty);
        self.pairs.entry(a.into()).or_default().insert(b.into(), pair);
        self.order_owners.insert(event.order.issuer.clone());
        self.order_owners.insert(event.order.counterparty.clone());
        self.by_id.insert(event.order.id.clone(), self.log.len());
        self.log.push(event);
        self.event_count += 1;
    }

    fn compact_log(&mut self) {
        let discard = self.log.len().saturating_sub(DIPLOMACY_WINDOW);
        if discard != 0 {
            self.log.drain(..discard);
            self.rebuild_index();
        }
    }

    fn rebuild_index(&mut self) {
        self.by_id = self.log.iter().enumerate()
            .map(|(i, event)| (event.order.id.clone(), i)).collect();
    }

    fn retry(&self, order: &DiplomaticOrder) -> io::Result<bool> {
        self.by_id.get(&order.id).map_or(Ok(false), |&i| {
            if self.log[i].order == *order { Ok(true) }
            else { Err(invalid("外交决定编号已占用")) }
        })
    }

    fn fresh_sequence(&self, order: &DiplomaticOrder) -> io::Result<u64> {
        if !local_id(&order.id) || order.id.len() > 200
            || issued_sequence(&order.id) != Some(self.next_sequence)
            || self.next_sequence == u64::MAX
        {
            return Err(invalid("外交决定编号已过期或尚未签发"));
        }
        Ok(self.next_sequence)
    }

    fn commit_live(&mut self, event: DiplomaticEvent, pair: BilateralRelation) {
        // All fallible sequence checks precede transfers and money movements.
        self.next_sequence += 1;
        self.commit(event, pair);
        self.compact_log();
    }

    pub(super) fn expire(&mut self, day: i64, history: &[TerritorialEvent]) {
        let first = self.expirations.len();
        for (a, others) in &mut self.pairs {
            for (b, pair) in others {
                if let Some(expired_day) = pair.expire(day) {
                    // Inactive political shells retain their old relation records.
                    // A merger before the deadline prevents an actual resumption.
                    // Midnight expiry precedes scheduled territory changes at that
                    // same minute; use the same strict boundary during replay.
                    let retired = history.iter().any(|event| !event.rejected
                        && event.minute < expired_day * MINUTES_PER_DAY
                        && matches!(&event.order.change, TerritorialChange::Merge { from, .. }
                            if from == a || from == b));
                    if retired { continue; }
                    self.expirations.push(ArmisticeExpiration {
                        event_id: format!("diplomacy:armistice_expired:{expired_day}:{}:{a}:{}:{b}", a.len(), b.len()),
                        day: expired_day,
                        parties: [a.clone(), b.clone()],
                    });
                }
            }
        }
        // Restore may jump over several deadlines between recorded decisions.
        self.expirations[first..].sort_by(|a, b| (a.day, &a.parties).cmp(&(b.day, &b.parties)));
    }

    /// Only the newspaper's recent records and short wire delay need a
    /// reconstructed event row. Keep the absolute cursor after eviction.
    fn compact_armistice_expirations(&mut self) {
        let discard = self.expirations.len().saturating_sub(ARMISTICE_WINDOW);
        self.expired_before_window += discard;
        self.expirations.drain(..discard);
    }

    pub(super) fn events(&self) -> &[DiplomaticEvent] { &self.log }

    fn event(&self, id: &str) -> Option<&DiplomaticEvent> {
        self.by_id.get(id).and_then(|&i| self.log.get(i))
    }
}

/// Negotiation weights are game rules. Both the preview and the response are
/// derived from current relations and the actual terms submitted to the world.
pub struct ProposalAssessment {
    pub chips: Vec<crate::negotiation_balance::Chip>,
    pub threshold: f64,
    /// Present only while a player is editing this proposal; never persisted or used as valuation input.
    pub meeting: Option<Box<Meeting>>,
    recipient: crate::negotiation_balance::ChipSensitivity,
}

impl ProposalAssessment {
    pub fn value(&self, chip: &crate::negotiation_balance::Chip) -> f64 {
        self.recipient.multiplier(chip.kind) * chip.weight
    }

    pub fn total(&self) -> f64 {
        self.chips.iter().map(|chip| self.value(chip)).sum()
    }

    pub fn accepted(&self) -> bool {
        self.recipient.accepts(self.chips.iter().map(|chip| (chip.kind, chip.weight)), self.threshold)
    }

    pub fn accepts_choices(&self, order: &DiplomaticOrder, choices: Choices) -> bool {
        // Cessions and payments require the issuer's offered material term,
        // even when the remaining terms clear the threshold.
        let requires_material_term = matches!(order.decision,
            DiplomaticAction::GrantPortTerms { .. } | DiplomaticAction::PledgeCustoms { .. })
            || order.lump_sum().is_some() || order.installments().is_some();
        if order.missing_cession(choices)
            || (requires_material_term && choices[ChipKind::Material.index()] != Some(Pan::Left))
        {
            return false;
        }
        self.recipient.accepts(
            self.chips.iter().filter_map(|chip| {
                let sign = match choices[chip.kind.index()]? {
                    Pan::Left => 1.,
                    Pan::Right => -1.,
                };
                Some((chip.kind, sign * chip.weight))
            }),
            self.threshold,
        )
    }

    pub fn balance(&self) -> io::Result<crate::negotiation_balance::Balance> {
        use crate::negotiation_balance::{Balance, Chip, ChipKind, Pan};
        let mut balance = Balance::new();
        for chip in &self.chips {
            balance.add(Pan::Left, Chip { weight: self.value(chip), ..chip.clone() }).map_err(io::Error::other)?;
        }
        balance.add(Pan::Right, Chip { kind: ChipKind::PowerPromissory, weight: self.threshold,
            label: "对方接受条件".into() }).map_err(io::Error::other)?;
        balance.set_reduced_motion(true);
        Ok(balance)
    }
}

impl InitialWorld {
    /// A council can conduct foreign affairs without a named negotiator.
    /// A portrait or personal preference requires the actual signatory.
    pub fn negotiating_officer(
        &self,
        government: &str,
    ) -> Option<super::organization_registration::OrganizationMember<'_>> {
        use super::organization_registration::{OrganizationMember, OrganizationRole};
        let row = self.org_registry.reporting_row(government)?;
        let person = self.org_registry.office_person(row.id())?;
        self.government_signatory(government, person).then(|| OrganizationMember {
            person, role: OrganizationRole::Officeholder, title: self.government_title(government, person),
        })
    }

    pub fn assess_proposal(&self, order: &DiplomaticOrder) -> io::Result<ProposalAssessment> {
        use crate::negotiation_balance::{Chip, ChipKind::*};
        let pair = self.bilateral_relation(&order.issuer, &order.counterparty)
            .ok_or_else(|| invalid("交涉双方须为有效政府"))?;
        self.check_diplomatic_mandates(order)?;
        self.diplomacy.next(order, self.clock.snapshot().total_minutes)?;
        self.validate_customs_offer(order)?;
        let (material, promise, threshold, offer, pledge) = match &order.decision {
            DiplomaticAction::PledgeCustoms { share_bp, .. } =>
                (24., 26., 48., format!("留拨关税万分之{share_bp}"), "优先清偿到期外债"),
            DiplomaticAction::Armistice { .. } => (0., 30., 42., "维持现有边界".into(), "双方停止交战"),
            DiplomaticAction::MakePeace { cede }
            | DiplomaticAction::MakePeaceWithReparations { cede, .. }
            | DiplomaticAction::ConcludePeace { cede, .. } => {
                for id in cede {
                    if self.administration().get(*id).and_then(|a| a.controlling_government_org_id.as_deref())
                        != Some(&order.issuer) { return Err(invalid("割让地区须由提案方实控")); }
                }
                let land = if cede.is_empty() { "维持现有边界".into() } else { format!("割让 {} 个政区", cede.len()) };
                let financial = order.lump_sum().or_else(|| order.installments().map(|r|
                    r.installment.saturating_mul(i64::from(r.periods))));
                let offer = financial.map_or_else(|| land.clone(), |amount| format!("{land}；赔款 {amount} 分"));
                let commerce = matches!(&order.decision, DiplomaticAction::ConcludePeace { commerce: Some(_), .. });
                // Bargaining chips are preferences, not prices. Money remains
                // the validated centime amount on the original signed order.
                let material = (cede.len() as f64 * 25. + if financial.is_some() { 20. } else { 0. }).min(75.);
                (material, if commerce { 36. } else { 24. }, 50., offer, "结束战争状态")
            }
            DiplomaticAction::GrantPortTerms { port, .. } => {
                if !self.valid_port_grant(&order.issuer, port) { return Err(invalid("口岸不归提案方管辖")); }
                (24., 12., 50., "议定口岸商税".into(), "履行口岸商约")
            }
            DiplomaticAction::Conclude { treaty: TreatyKind::TradeAgreement, .. } =>
                (24., 12., 50., "开放双边贸易".into(), "履行通商协定"),
            DiplomaticAction::Conclude { treaty: TreatyKind::NonAggression, .. } =>
                (0., 26., 48., "维持现有边界".into(), "互不侵犯承诺"),
            DiplomaticAction::Conclude { treaty: TreatyKind::Alliance, .. } =>
                (0., 32., 68., "维持现有边界".into(), "缔结双边同盟"),
            _ => return Err(invalid("该决定不是双边提案")),
        };
        let affinity = f64::from(pair.score + 100) / 4.;
        let (leverage, pressure) = if pair.suzerain.as_ref() == Some(&order.issuer) { (22., "宗主权施压") }
            else if self.trade_restrictions(&order.issuer, &order.counterparty).is_some_and(|r| r.embargo) { (16., "现行贸易禁运") }
            else if pair.conflict == Conflict::War { (12., "现有交战压力") } else { (0., "无现行施压条件") };
        let pledge = match order.decision {
            DiplomaticAction::Conclude { until_day, .. } | DiplomaticAction::Armistice { until_day } => {
                match until_day {
                    Some(day) => format!("{pledge} · 第 {day} 日到期"),
                    None => format!("{pledge} · 长期"),
                }
            }
            _ => pledge.into(),
        };
        let chips = [(Material, material, offer), (PowerPromissory, promise, pledge),
            (IdeologyResonance, affinity, format!("双边关系 {:+}", pair.score)), (LeverageThreat, leverage, pressure.into())]
            .map(|(kind, weight, label)| Chip { kind, weight, label }).into();
        let recipient = self.negotiation_sensitivity(&order.counterparty, &order.issuer)
            .ok_or_else(|| invalid("交涉双方须为有效政府"))?;
        Ok(ProposalAssessment { chips, threshold, recipient, meeting: None })
    }

    pub fn submit_proposal(&mut self, order: DiplomaticOrder) -> io::Result<bool> {
        self.submit_placed_proposal(order, [Some(Pan::Left); 4])
    }

    /// A personal command cannot substitute for the counterparty's assent.
    pub fn apply_player_diplomatic_order(&mut self, order: DiplomaticOrder) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.player_commands_government(&order.issuer)
            || !matches!(&order.decision, DiplomaticAction::DeclareWar
                | DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, until_day: None }
                | DiplomaticAction::Terminate { treaty: TreatyKind::Embargo }) {
            return Err(invalid("当前没有单方发布该外交决定的权限"));
        }
        self.apply_diplomatic_order(order)
    }

    pub fn submit_player_proposal(&mut self, order: DiplomaticOrder, choices: Choices) -> io::Result<bool> {
        self.ensure_no_incomplete_day()?;
        if !self.player_commands_government(&order.issuer) {
            return Err(invalid("交涉期间政府签署权已变更"));
        }
        self.submit_placed_proposal(order, choices)
    }

    /// The client submits positions only. Prices, acceptance and land control are checked
    /// again here before applying the original diplomatic order exactly once.
    pub fn submit_placed_proposal(
        &mut self,
        order: DiplomaticOrder,
        choices: Choices,
    ) -> io::Result<bool> {
        if self.diplomacy.retry(&order)? { return Ok(true); }
        self.diplomacy.fresh_sequence(&order)?;
        if !self
            .assess_proposal(&order)?
            .accepts_choices(&order, choices)
        {
            return Ok(false);
        }
        self.apply_diplomatic_order(order)?;
        Ok(true)
    }

    pub(super) fn diplomatic_actor(&self, id: &str) -> bool {
        self.political_organization(id).is_some() && self.political_successor(id).is_none()
    }

    /// Registration keeps treaties, debts and hostile acts addressable
    /// during a vacancy. Only new discretionary decisions need a signer.
    pub(super) fn diplomatic_mandate(&self, id: &str) -> bool {
        let Some(row) = self.org_registry.reporting_row(id) else { return false; };
        if !self.diplomatic_actor(id) || row.status() != crate::org_core::Status::Active
            || self.org_registry.office_control(row.id()) == 0 { return false; }
        self.org_registry.office_person(row.id()).is_none_or(|p| self.government_signatory(id,p))
    }

    fn check_diplomatic_mandates(&self, order: &DiplomaticOrder) -> io::Result<()> {
        use DiplomaticAction::*;
        // A relation update and an already triggered treaty obligation do not
        // purport to bear a new signature. Adverse actions need no target vote.
        if matches!(order.decision, SetRelation {..} | DefendAlly {..}) { return Ok(()); }
        if !self.diplomatic_mandate(&order.issuer) { return Err(invalid("发起政府当前没有可执行的外交签署权")); }
        let bilateral = match &order.decision {
            Conclude { treaty, .. } => !treaty.unilateral(),
            GrantPortTerms {..} | PledgeCustoms {..} | Armistice {..} | MakePeace {..}
                | MakePeaceWithReparations {..} | ConcludePeace {..} => true,
            _ => false,
        };
        if bilateral && !self.diplomatic_mandate(&order.counterparty) {
            return Err(invalid("对方政府当前无权签署新的双边决定"));
        }
        Ok(())
    }

    pub fn bilateral_relation(&self, a: &str, b: &str) -> Option<&BilateralRelation> {
        (a != b && self.diplomatic_actor(a) && self.diplomatic_actor(b)).then(|| self.diplomacy.relation(a, b))
    }

    pub(super) fn declared_opponent(&self, government: &str) -> Option<&str> {
        if !self.diplomatic_actor(government) { return None; }
        for (left, others) in &self.diplomacy.pairs {
            if left == government {
                if let Some((right, _)) = others.iter().find(|(right, pair)|
                    pair.conflict == Conflict::War && self.diplomatic_actor(right)) { return Some(right); }
            } else if others.get(government).is_some_and(|pair| pair.conflict == Conflict::War)
                && self.diplomatic_actor(left) { return Some(left); }
        }
        None
    }

    /// Directional economic sanctions. Physical sea access comes only from fleets.
    /// Legacy Blockade journal entries remain readable but grant no naval control.
    pub fn trade_restrictions(&self, issuer: &str, target: &str) -> Option<TradeRestrictions> {
        if issuer == target { return self.diplomatic_actor(issuer).then(TradeRestrictions::default) }
        let pair = self.bilateral_relation(issuer, target)?;
        Some(TradeRestrictions {
            embargo: pair.treaty_index(TreatyKind::Embargo, issuer).is_some(),
        })
    }

    /// Uses current control at both endpoints, including cessions and occupations.
    pub fn regional_trade_restrictions(&self, issuer: AdminId, target: AdminId) -> Option<TradeRestrictions> {
        self.trade_restrictions(self.jurisdiction_controller(issuer)?, self.jurisdiction_controller(target)?)
    }

    pub(in crate::formal_bootstrap) fn active_trade_restrictions(&self) -> impl Iterator<Item = (&str, &str, TradeRestrictions)> {
        self.diplomacy.pairs.iter().flat_map(|(a, others)| others.keys().flat_map(move |b| {
            [(a.as_str(), b.as_str()), (b.as_str(), a.as_str())]
        })).filter_map(|(a, b)| {
            let restriction = self.trade_restrictions(a, b)?;
            restriction.embargo.then_some((a, b, restriction))
        })
    }

    // The order names an actual routing vertex, never the alias of a whole country.
    fn valid_port_grant(&self, host: &str, port: &str) -> bool {
        let net = self.transport.network();
        let Some(id) = self.administrative_opening.station_district(net, port) else { return false; };
        self.administration().get(id).is_some_and(|r| !r.contested && r.occupation == Occupation::Unoccupied)
            && self.jurisdiction_controller(id) == Some(host) && net.node(port).is_some()
            && net.segments().any(|s| s.mode == crate::transport::TransportMode::Shipping
                && (s.from == port || s.to == port))
    }

    // The port and its physically attached city terminal are the same concession,
    // not every market in the host polity (or even every city in the district).
    pub(super) fn treaty_port_terminals(&self, port: &str) -> Vec<String> {
        let net = self.transport.network();
        let district = self.administrative_opening.station_district(net, port);
        let mut served = vec![port.to_owned()];
        served.extend(net.segments().filter(|s| s.mode == crate::transport::TransportMode::PortTransfer)
            .filter_map(|s| if s.from == port {Some(&s.to)} else if s.to == port {Some(&s.from)} else {None})
            .filter(|n| district.is_some() && self.administrative_opening.station_district(net, n) == district)
            .cloned());
        served
    }

    pub(super) fn commercial_ports(&self) -> impl Iterator<Item=(&str,&str,&str,u16,bool)> {
        self.diplomacy.pairs.iter().flat_map(move |(left, row)| row.iter().flat_map(move |(right, pair)|
            pair.port_grants.iter().filter_map(move |(port, g)| {
                if !self.valid_port_grant(&g.host, port) { return None; }
                let other = if g.host == *left { right } else { left };
                Some((port.as_str(),g.host.as_str(),other.as_str(),g.import_cap_bp,g.factories))
            })))
    }

    pub(super) fn subject_to_suzerainty(&self,owner:&str)->bool{
        self.diplomacy.pairs.iter().any(|(left,row)|row.iter().any(|(right,pair)|
            (left==owner || right==owner) && pair.suzerain.as_deref().is_some_and(|s|s!=owner)))
    }

    pub(super) fn active_trade_agreements(&self) -> impl Iterator<Item = (&str, &str)> {
        self.diplomacy.pairs.iter().flat_map(|(a, row)|
            row.keys().map(move |b| (a.as_str(), b.as_str())))
            .filter(|&(a, b)| self.bilateral_relation(a, b)
                .is_some_and(|r| r.treaty_index(TreatyKind::TradeAgreement, a).is_some()))
    }

    pub fn diplomatic_events(&self) -> &[DiplomaticEvent] { self.diplomacy.events() }

    pub(super) fn diplomatic_event_count(&self) -> u64 { self.diplomacy.event_count }

    /// Drafts do not consume IDs. The next accepted command (or spent dossier)
    /// consumes the number exactly once. Older unseen IDs are never reapplied.
    pub fn next_diplomatic_order_id(&self) -> String {
        format!("{ORDER_PREFIX}{}", self.diplomacy.next_sequence)
    }

    pub(super) fn diplomatic_owners(&self) -> impl Iterator<Item = &str> {
        self.diplomacy.order_owners.iter().map(String::as_str)
    }

    pub(super) fn recent_diplomatic_event(&self, id: &str) -> Option<&DiplomaticEvent> {
        self.diplomacy.event(id)
    }

    pub(super) fn check_diplomatic_draft(&self, order: &DiplomaticOrder) -> io::Result<u64> {
        self.diplomacy.fresh_sequence(order)
    }

    pub(super) fn finalize_unused_diplomatic_draft(&mut self, order: &DiplomaticOrder) -> io::Result<()> {
        let sequence = self.diplomacy.fresh_sequence(order)?;
        self.diplomacy.next_sequence = sequence + 1;
        Ok(())
    }

    pub(super) fn validates_diplomatic_commit(&self, order: &DiplomaticOrder, minute: i64, sequence: u64) -> bool {
        self.validates_final_diplomatic_identity(&order.id, minute, sequence)
            && self.diplomacy.event(&order.id).is_none_or(|event| event.order == *order)
    }

    pub(super) fn validates_final_diplomatic_identity(&self, id: &str, minute: i64, sequence: u64) -> bool {
        let state = &self.diplomacy;
        if !local_id(id) || id.len() > 200 || sequence >= state.next_sequence
            || (sequence >= state.legacy_before_sequence && issued_sequence(id) != Some(sequence))
        { return false; }
        let Some(first) = state.log.first() else { return false; };
        if first.sequence.is_some_and(|first| sequence < first) {
            return minute <= first.minute;
        }
        state.event(id).is_some_and(|event| event.sequence == Some(sequence) && event.minute == minute)
    }

    pub(super) fn reviewed_ai_diplomacy(&self, day: i64, issuer: &str) -> bool {
        self.diplomacy.ai_review_day == Some(day) && self.diplomacy.ai_reviewed.contains(issuer)
    }

    pub(super) fn apply_ai_diplomatic_order(&mut self, day: i64, index: usize, mut order: DiplomaticOrder) -> io::Result<()> {
        if day != self.clock.current_day() { return Err(invalid("invalid AI diplomacy day")); }
        let issuer = order.issuer.clone();
        if self.reviewed_ai_diplomacy(day, &issuer) { return Ok(()); }
        let sequence = self.diplomacy.next_sequence;
        order.id = format!("ai_diplomacy_{day}_{index}-{}", self.next_diplomatic_order_id());
        let war_review = matches!(order.decision, DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, .. })
            && self.diplomacy.relation(&order.issuer, &order.counterparty).conflict == Conflict::War;
        let result = self.apply_diplomatic_order_with_origin(order, war_review);
        // A post-commit hook can report an error. The committed command is
        // still final even if its news or related domain refresh failed.
        if self.diplomacy.next_sequence > sequence {
            if self.diplomacy.ai_review_day != Some(day) {
                self.diplomacy.ai_review_day = Some(day);
                self.diplomacy.ai_reviewed.clear();
            }
            self.diplomacy.ai_reviewed.insert(issuer);
        }
        result
    }

    pub fn armistice_expiration_events(&self) -> &[ArmisticeExpiration] { &self.diplomacy.expirations }

    pub(super) fn armistice_expiration_window_start(&self) -> usize { self.diplomacy.expired_before_window }

    pub(super) fn expire_diplomacy_day(&mut self) {
        let mut state = std::mem::take(&mut self.diplomacy);
        state.expire(self.clock.current_day(), self.territorial_events());
        self.diplomacy = state;
        self.report_armistice_expirations();
        self.diplomacy.compact_armistice_expirations();
    }

    pub fn apply_diplomatic_order(&mut self, order: DiplomaticOrder) -> io::Result<()> {
        self.apply_diplomatic_order_with_origin(order, false)
    }

    fn apply_diplomatic_order_with_origin(&mut self, order: DiplomaticOrder, war_review: bool) -> io::Result<()> {
        if self.diplomacy.retry(&order)? { return Ok(()); }
        let sequence = self.diplomacy.fresh_sequence(&order)?;
        if !self.diplomatic_actor(&order.issuer) || !self.diplomatic_actor(&order.counterparty) {
            return Err(invalid("diplomatic parties must be active political organizations"));
        }
        self.check_diplomatic_mandates(&order)?;
        // Replay still accepts the old journal format, but a new treaty cannot
        // acquire sea control without a deployed, supplied belligerent fleet.
        if matches!(order.decision, DiplomaticAction::Conclude { treaty: TreatyKind::Blockade, .. }) {
            return Err(invalid("军事封锁须由实际舰队执行；经济制裁请使用贸易禁运。"));
        }
        if let DiplomaticAction::GrantPortTerms { port, .. } = &order.decision {
            if !self.valid_port_grant(&order.issuer, port) { return Err(invalid("无权授予该口岸条款")); }
        }
        let minute = self.clock.snapshot().total_minutes;
        let mut pair = self.diplomacy.next(&order, minute)?;
        if war_review {
            let i = pair.treaty_index(TreatyKind::Embargo, &order.issuer)
                .ok_or_else(|| invalid("战时禁运缺少签发方"))?;
            pair.treaties[i].wartime_review_day = Some(minute / MINUTES_PER_DAY);
        }
        self.validate_customs_offer(&order)?;
        let territorial_events_before = self.territorial_events().len();
        let lump_payment = order.lump_sum().map(|amount| {
            let reference = format!("peace:{}", order.id);
            let id = format!("war_reparations:{reference}:{}", minute / MINUTES_PER_DAY);
            self.ledger.preflight_peace_payment(&id, &order.issuer, &order.counterparty, amount, minute)?;
            Ok::<_, io::Error>((id, reference, amount))
        }).transpose()?;
        let demobilize = matches!(order.decision, DiplomaticAction::MakePeace { .. }
            | DiplomaticAction::MakePeaceWithReparations { .. } | DiplomaticAction::ConcludePeace { .. });
        let release_custody = demobilize || matches!(order.decision, DiplomaticAction::Armistice { .. });
        let disengage = release_custody
            && (self.army_contact_between(&order.issuer, &order.counterparty)
                || self.land_battle_record().and_then(|b| b.active_parties()).is_some_and(|(a, b, ..)|
                    sorted(a, b) == sorted(&order.issuer, &order.counterparty)));
        let parties = [order.issuer.clone(), order.counterparty.clone()];
        let withdrawals = release_custody.then(|| self.settle_peace_territory(&parties, &order.id, order.transfer())).transpose()?;
        if let Some((id, reference, amount)) = &lump_payment {
            // Territorial transfer/news updates don't post to this ledger.
            // The debit, recipient bounds, clock and unique receipt were all
            // checked before changing current district control.
            let from = self.ledger.treasury_account(&order.issuer)?;
            let to = self.ledger.treasury_account(&order.counterparty)?;
            self.ledger.transfer(id, &from, &to, *amount, minute, "war_reparations", reference)?;
        }
        self.record_customs_offer(&order, minute, sequence);
        self.finance.record_peace(&order, minute, sequence);
        if let Some((_, reference, amount)) = lump_payment { self.finance.record_funded_peace(&reference, amount); }
        let trade_changed = matches!(order.decision,
            DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, .. }
            | DiplomaticAction::Terminate { treaty: TreatyKind::Embargo }
            | DiplomaticAction::ConcludePeace { commerce: Some(_), .. });
        let event = DiplomaticEvent { sequence: Some(sequence), minute, territorial_events_before, order };
        let declaration = matches!(event.order.decision, DiplomaticAction::DeclareWar).then(|| event.clone());
        self.diplomacy.commit_live(event, pair);
        self.report_diplomacy();
        if let Some(declaration) = declaration {
            self.enforce_defensive_alliances(&declaration, &parties, minute)?;
        }
        if trade_changed {
            self.enforce_trade_restrictions()?;
            self.refresh_administrative_markets();
        }
        self.refresh_naval_access()?;
        if disengage { self.finish_land_battle(); }
        if let Some(withdrawals) = withdrawals {
            self.withdraw_bilateral_duties(&parties, &withdrawals);
            self.repatriate_camps(&parties, demobilize)?;
            if demobilize { self.demobilize_after_peace(&parties)?; }
            self.refresh_administrative_markets();
        }
        Ok(())
    }

    fn enforce_defensive_alliances(&mut self, declaration: &DiplomaticEvent, [aggressor, defender]: &[String; 2], minute: i64) -> io::Result<()> {
        // Only direct commitments of the attacked party are called; accession
        // does not recursively invoke alliances of uninvolved states.
        let allies: Vec<_> = self.government_roster().map(|g| &g.identity.id)
            .filter(|g| self.bilateral_relation(g, defender).is_some_and(|tie|
                tie.conflict == Conflict::Peace && tie.defensive_pact)
                && self.bilateral_relation(g, aggressor).is_some_and(BilateralRelation::may_declare))
            .cloned().collect();
        for ally in allies {
            let id = format!("allied_defense-{}", self.next_diplomatic_order_id());
            let order = DiplomaticOrder { id, issuer: ally, counterparty: aggressor.clone(),
                decision: DiplomaticAction::DefendAlly { declaration: declaration.order.id.clone(), principal: defender.clone() } };
            let sequence = self.diplomacy.fresh_sequence(&order)?;
            let pair = self.diplomacy.next_with_declaration(&order, minute, Some(declaration))?;
            self.diplomacy.commit_live(DiplomaticEvent {
                sequence: Some(sequence), minute, territorial_events_before: self.territorial_events().len(), order,
            }, pair);
            self.report_diplomacy();
        }
        Ok(())
    }

    pub(super) fn restore_diplomacy(&mut self, log: Vec<DiplomaticEvent>,
        mut prior_armistice_sources: BTreeSet<String>,
    ) -> io::Result<()> {
        // Territory already replayed its own outcomes. Use their commit order to check
        // even same-minute foundations, mergers and cessions without performing a second transfer.
        let mut founded = BTreeSet::new();
        let mut retired = BTreeSet::new();
        let mut previous_minute = 0;
        let mut cursor = 0;
        let mut state = std::mem::take(&mut self.diplomacy);
        let history = self.territorial_events();
        let mut expire = |state: &mut Diplomacy, day| {
            let first = state.expirations.len();
            state.expire(day, history);
            for event in &state.expirations[first..] { prior_armistice_sources.remove(&event.event_id); }
            state.compact_armistice_expirations();
        };
        for mut event in log {
            let before = event.territorial_events_before;
            let order = &event.order;
            let prior = history.get(cursor..before).ok_or_else(|| invalid("invalid diplomatic territory cursor"))?;
            if !(previous_minute..=self.clock.snapshot().total_minutes).contains(&event.minute)
                || prior.last().is_some_and(|e| e.minute > event.minute)
                || history.get(before).is_some_and(|e| e.minute < event.minute)
                || state.by_id.contains_key(&order.id) || event.sequence.is_some()
            {
                return Err(invalid("invalid diplomatic event chronology or duplicate ID"));
            }
            for territorial in prior.iter().filter(|e| !e.rejected) {
                match &territorial.order.change {
                    TerritorialChange::Initialize { controller: InitialController::Founded(seed), .. }
                    | TerritorialChange::Secede { founded: seed, .. } => { founded.insert(seed.id.as_str()); }
                    TerritorialChange::Merge { from, .. } => { retired.insert(from.as_str()); }
                    _ => {}
                }
            }
            if [&order.issuer, &order.counterparty].into_iter().any(|party| retired.contains(party.as_str()) ||
                !(self.organization_directory.governments.contains(party) || founded.contains(party.as_str()))) {
                return Err(invalid("diplomatic participant inactive at time of decision"));
            }
            if previous_minute / MINUTES_PER_DAY != event.minute / MINUTES_PER_DAY {
                expire(&mut state, event.minute / MINUTES_PER_DAY);
            }
            if let DiplomaticAction::DefendAlly { principal, .. } = &order.decision {
                if retired.contains(principal.as_str())
                    || !(self.organization_directory.governments.contains(principal) || founded.contains(principal.as_str()))
                {
                    return Err(invalid("同盟参战缺少有效的受援政府"));
                }
            }
            let pair = state.next(order, event.minute)?;
            cursor = before;
            if let Some(transfer) = order.transfer() {
                if !history.get(cursor).is_some_and(|e| !e.rejected && e.minute == event.minute && e.order == transfer) {
                    return Err(invalid("peace terms disagree with committed territorial transfer"));
                }
                cursor += 1;
            }
            previous_minute = event.minute;
            event.sequence = Some(state.next_sequence);
            state.next_sequence = state.next_sequence.checked_add(1)
                .ok_or_else(|| invalid("diplomacy sequence exhausted"))?;
            if event.minute / MINUTES_PER_DAY == self.clock.current_day()
                && event.order.id.strip_prefix(&format!("ai_diplomacy_{}_", self.clock.current_day()))
                    .is_some_and(|index| index.parse::<usize>().is_ok_and(|i| i.to_string() == index))
            {
                state.ai_review_day = Some(self.clock.current_day());
                state.ai_reviewed.insert(event.order.issuer.clone());
            }
            state.commit(event, pair);
        }
        expire(&mut state, self.clock.current_day());
        if !prior_armistice_sources.is_empty() {
            return Err(invalid("telegraph references an unknown armistice expiration"));
        }
        // The old command namespace was arbitrary. Reserve every previously
        // used generated-looking number before admitting the first new ID.
        if let Some(serial) = state.log.iter().filter_map(|e| issued_sequence(&e.order.id)).max() {
            state.next_sequence = state.next_sequence.max(serial.checked_add(1)
                .ok_or_else(|| invalid("legacy diplomatic order sequence exhausted"))?);
        }
        state.legacy_before_sequence = state.next_sequence;
        self.diplomacy = state;
        Ok(())
    }

    pub(super) fn finish_legacy_diplomacy(&mut self) {
        self.diplomacy.compact_log();
    }

    pub(super) fn reserve_legacy_diplomatic_identity(&mut self, id: &str) -> io::Result<()> {
        if let Some(sequence) = issued_sequence(id) {
            let minimum = sequence.checked_add(1)
                .ok_or_else(|| invalid("legacy diplomatic order sequence exhausted"))?;
            self.diplomacy.next_sequence = self.diplomacy.next_sequence.max(minimum);
            self.diplomacy.legacy_before_sequence = self.diplomacy.next_sequence;
        }
        Ok(())
    }

    pub(super) fn restore_diplomacy_checkpoint(&mut self, mut state: Diplomacy) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let day = self.clock.current_day();
        let known = |party: &str, minute: i64| self.political_organization(party)
            .is_some_and(|entry| entry.founded_minute <= minute);
        if state.event_count > state.next_sequence
            || state.log.len() as u64 != state.event_count.min(DIPLOMACY_WINDOW as u64)
            || state.expirations.len() > ARMISTICE_WINDOW
            || state.legacy_before_sequence > state.next_sequence
            || state.expired_before_window.checked_add(2 * ARMISTICE_WINDOW).is_none()
            || state.ai_review_day.is_some_and(|saved| !(0..=day).contains(&saved))
            || state.ai_review_day.is_none() != state.ai_reviewed.is_empty()
            || state.ai_reviewed.iter().any(|party|
                !known(party, state.ai_review_day.unwrap_or_default() * MINUTES_PER_DAY))
            || state.order_owners.iter().any(|party| !known(party, now))
            || self.diplomacy.pairs.iter().any(|(left, row)| row.keys().any(|right|
                !state.pairs.get(left).is_some_and(|saved| saved.contains_key(right))))
        {
            return Err(invalid("invalid diplomacy snapshot bounds or opening pairs"));
        }
        for (left, row) in &state.pairs {
            if row.is_empty() || !known(left, now) { return Err(invalid("unknown bilateral party")); }
            for (right, pair) in row {
                if left >= right || !known(right, now) || !(-100..=100).contains(&pair.score)
                    || pair.suzerain.as_ref().is_some_and(|id| id != left && id != right)
                    || pair.conflict_changed_day.is_some_and(|date| !(0..=day).contains(&date))
                    || pair.own_loss_receipts.iter().flatten().any(|r| pair.conflict != Conflict::War
                        || r.battle == 0 || !(0..=now).contains(&r.filed)
                        || r.filed / MINUTES_PER_DAY < pair.conflict_changed_day.unwrap_or(0)
                        || r.arrives <= r.filed || (r.reviewed && r.arrives > now))
                    || (pair.defensive_pact && pair.treaty_index(TreatyKind::Alliance, "").is_none())
                    || pair.port_grants.len() > 64 || (!pair.port_grants.is_empty() &&
                        (pair.conflict != Conflict::Peace || pair.treaty_index(TreatyKind::TradeAgreement, "").is_none()))
                    || pair.port_grants.iter().any(|(port,g)| self.transport.network().node(port).is_none()
                        || g.import_cap_bp > 10_000 || (&g.host != left && &g.host != right))
                    || (pair.peace_mfn && pair.treaty_index(TreatyKind::TradeAgreement, "").is_none())
                    || (pair.conflict != Conflict::Peace && pair.treaties.iter().any(|t| !t.kind.unilateral()))
                    || (pair.treaty_index(TreatyKind::TradeAgreement, "").is_some()
                        && pair.treaties.iter().any(|t| t.kind == TreatyKind::Embargo))
                    || pair.crisis.is_some_and(|c|
                        !(0..=day).contains(&c.opened_day) || i64::from(c.until_day) <= day
                        || !(1..=90).contains(&(i64::from(c.until_day) - c.opened_day))
                        || pair.conflict != Conflict::Peace)
                    || matches!(pair.conflict, Conflict::Armistice { until_day } if elapsed(until_day, day))
                {
                    return Err(invalid("invalid bilateral relation in diplomacy snapshot"));
                }
                let mut treaties = BTreeSet::new();
                for treaty in &pair.treaties {
                    let issuer = treaty.issuer.as_ref();
                    if elapsed(treaty.until_day, day)
                        || treaty.wartime_review_day.is_some_and(|issued| treaty.kind != TreatyKind::Embargo
                            || !(0..=day).contains(&issued))
                        || (treaty.kind.unilateral() && !issuer.is_some_and(|id| id == left || id == right))
                        || (!treaty.kind.unilateral() && issuer.is_some())
                        || !treaties.insert((treaty.kind as u8, issuer))
                    {
                        return Err(invalid("invalid or duplicate current treaty"));
                    }
                }
            }
        }

        let mut seen = BTreeSet::new();
        let mut prior: Option<(u64, i64, usize)> = None;
        let territory = self.territorial_events();
        for event in &state.log {
            let order = &event.order;
            let sequence = event.sequence.ok_or_else(|| invalid("missing diplomatic report sequence"))?;
            let before = event.territorial_events_before;
            if !(0..=now).contains(&event.minute) || sequence >= state.next_sequence
                || (sequence >= state.legacy_before_sequence && issued_sequence(&order.id) != Some(sequence))
                || prior.is_some_and(|(last, minute, cursor)| last >= sequence || minute > event.minute || cursor > before)
                || !local_id(&order.id) || order.id.len() > 200 || !seen.insert(&order.id)
                || order.issuer == order.counterparty || !known(&order.issuer, event.minute) || !known(&order.counterparty, event.minute)
                || !state.order_owners.contains(&order.issuer) || !state.order_owners.contains(&order.counterparty)
                || before > territory.len() || (before > 0 && territory[before - 1].minute > event.minute)
                || territory.get(before).is_some_and(|e| e.minute < event.minute)
                || order.transfer().is_some_and(|t| !territory.get(before)
                    .is_some_and(|e| !e.rejected && e.minute == event.minute && e.order == t))
            {
                return Err(invalid("invalid diplomatic report or committed cession"));
            }
            prior = Some((sequence, event.minute, before));
        }
        let mut prior_expiration = None;
        for event in &state.expirations {
            let [a, b] = &event.parties;
            let expected = format!("diplomacy:armistice_expired:{}:{}:{a}:{}:{b}", event.day, a.len(), b.len());
            let key = (event.day, &event.parties);
            if a >= b || !(0..=day).contains(&event.day) || event.event_id != expected
                || !known(a, event.day * MINUTES_PER_DAY) || !known(b, event.day * MINUTES_PER_DAY)
                || prior_expiration.is_some_and(|previous| previous >= key)
            {
                return Err(invalid("invalid armistice expiration checkpoint"));
            }
            prior_expiration = Some(key);
        }
        state.rebuild_index();
        self.diplomacy = state;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::WorldBootstrap;
    use DiplomaticAction::*;

    const JAPAN: &str = "organization:gov_empire_of_japan";
    const USA: &str = "organization:gov_united_states_1900";

    #[test]
    fn opening_data_covers_all_registered_governments_without_invalid_pairs() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let source: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../data/world_map/historical/diplomacy_1900.json"
        )).unwrap();
        assert_eq!(source["date"], super::super::START_DATE);
        let rows: Vec<OpeningRow> = serde_json::from_value(source["relations"].clone()).unwrap();
        let expected: BTreeSet<_> = bootstrap.sources().polities().values()
            .filter(|p| p.relationship == "independent_state")
            .map(|p| format!("organization:gov_{}", p.id)).collect();
        assert_eq!(expected.len(), 53);
        let mut pairs = BTreeSet::new();
        let mut covered = BTreeSet::new();
        let opening = Diplomacy::opening(&bootstrap.organization_directory).unwrap();
        for row in &rows {
            let [a, b] = &row.parties;
            assert_ne!(a, b, "self loop");
            assert!(pairs.insert(sorted(a, b)), "duplicate pair: {a} / {b}");
            assert!((-100..=100).contains(&row.score));
            assert!(row.source.contains("https://") && !row.source.trim().is_empty());
            for party in [a, b] {
                assert!(bootstrap.organization_directory.governments.contains(party), "{party}");
                covered.insert(party.clone());
            }
            let pair = opening.relation(a, b);
            assert_eq!(pair, opening.relation(b, a));
            assert_eq!(pair.score, row.score);
            match row.tie {
                OpeningTie::War => {
                    assert_eq!(pair.conflict, Conflict::War);
                    assert_eq!(row.score, -100);
                }
                OpeningTie::Suzerainty => assert_eq!(pair.suzerain.as_ref(), Some(a)),
                OpeningTie::Alliance | OpeningTie::TradeAgreement => {
                    let kind = if matches!(row.tie, OpeningTie::Alliance) {
                        TreatyKind::Alliance
                    } else { TreatyKind::TradeAgreement };
                    assert!(pair.treaties.iter().any(|t| t.kind == kind));
                    assert_eq!(pair.conflict, Conflict::Peace);
                }
                OpeningTie::Rivalry => {
                    assert!(row.score < 0);
                    assert_eq!(pair.conflict, Conflict::Peace);
                    assert!(pair.treaties.is_empty() && pair.suzerain.is_none());
                }
            }
        }
        assert!(expected.is_subset(&covered));
        assert_eq!(covered.difference(&expected).cloned().collect::<BTreeSet<_>>(), [
            "organization:gov_south_african_republic".to_owned(),
            "organization:gov_orange_free_state".to_owned(),
        ].into());
    }

    #[test]
    fn opening_does_not_import_later_alliances_protectorates_or_wars() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let opening = Diplomacy::opening(&bootstrap.organization_directory).unwrap();
        let relation = |a, b| opening.relation(a, b);
        let uk = "organization:gov_british_isles_1900";
        let china = "organization:gov_qing_empire";
        let korea = "organization:gov_korean_empire";
        for (a, b) in [(uk, JAPAN), (uk, "organization:gov_country_fra"),
            (uk, "organization:gov_russian_empire"),
            ("organization:gov_austria_hungary", "organization:gov_kingdom_of_serbia")] {
            assert!(!relation(a, b).treaties.iter().any(|t| t.kind == TreatyKind::Alliance));
            assert_eq!(relation(a, b).conflict, Conflict::Peace);
        }
        for peer in [china, JAPAN, "organization:gov_russian_empire"] {
            assert!(relation(korea, peer).suzerain.is_none());
            assert_eq!(relation(korea, peer).conflict, Conflict::Peace);
        }
        for peer in [uk, JAPAN, USA, "organization:gov_country_fra", "organization:gov_german_empire"] {
            assert_eq!(relation(china, peer).conflict, Conflict::Peace);
        }
        assert_eq!(relation(USA, "organization:gov_kingdom_of_spain").conflict, Conflict::Peace);
        assert_eq!(relation("organization:gov_ethiopian_empire", "organization:gov_kingdom_of_italy").conflict, Conflict::Peace);
        for neutral in ["swiss_confederation", "kingdom_of_belgium", "kingdom_of_netherlands",
            "grand_duchy_of_luxembourg", "kingdom_of_denmark", "sweden_norway_union"] {
            let neutral = format!("organization:gov_{neutral}");
            for a in opening.pairs.keys().chain(opening.pairs.values().flat_map(|r| r.keys())) {
                assert!(!opening.relation(&neutral, a).treaties.iter().any(|t| t.kind == TreatyKind::Alliance));
            }
        }
    }

    // These proposal tests need an unconcluded trade pact. The historical opening
    // now includes the 1864 US-Haiti treaty, so terminate it through the real API.
    fn end_haiti_trade(world: &mut InitialWorld) {
        world.apply_diplomatic_order(DiplomaticOrder {
            id: world.next_diplomatic_order_id(), issuer: "organization:gov_haiti_1900".into(),
            counterparty: USA.into(), decision: Terminate { treaty: TreatyKind::TradeAgreement },
        }).unwrap();
    }

    #[test]
    fn negotiation_balance_placement_controls_execution_and_cession() {
        use crate::administrative::AdministrativeOpening;
        use serde_json::json;

        let mut bootstrap = WorldBootstrap::load().unwrap();
        let tokyo = AdminId::from_pixel(4957).unwrap();
        // Source-only checkouts lack the regional asset. Use its Tokyo row for this test.
        if bootstrap.administrative_opening.initial.is_empty() {
            let region = "modern_admin1_fallback:JPN-1860:empire_of_japan";
            let mut opening = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
                "admin": [{"admin_id": 4957, "id": region}],
                "admin_state": [{"admin_id": 4957, "region_id": region,
                                 "state": {"legal_polity_id": "state:empire_of_japan"}}],
            })).unwrap()).unwrap();
            let governments = &bootstrap.organization_directory.governments;
            opening.bind_opening_governments(
                |polity| governments.for_polity(polity),
                |government| governments.contains(government),
            ).unwrap();
            bootstrap.administrative_opening = std::sync::Arc::new(opening);
        }

        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let order = |id: String, decision| DiplomaticOrder {
            id, issuer: JAPAN.into(), counterparty: USA.into(), decision,
        };
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), DeclareWar)).unwrap();
        let peace = order(world.next_diplomatic_order_id(), MakePeace { cede: [tokyo].into() });
        let offered = [Some(Pan::Left); 4];
        let mut demanded = offered;
        demanded[ChipKind::Material.index()] = Some(Pan::Right);
        assert!(!world.submit_placed_proposal(peace.clone(), demanded).unwrap());
        assert_eq!(world.administration().get(tokyo).unwrap().controlling_government_org_id.as_deref(), Some(JAPAN));
        assert!(world.submit_placed_proposal(peace.clone(), offered).unwrap());
        assert_eq!(world.administration().get(tokyo).unwrap().controlling_government_org_id.as_deref(), Some(USA));
        let count = world.territorial_events().len();
        assert!(world.submit_placed_proposal(peace, offered).unwrap());
        assert_eq!(world.territorial_events().len(), count);
    }

    #[test]
    fn negotiation_balance_rejects_demands_and_executes_the_same_treaty_when_offered() {
        let mut world = WorldBootstrap::load().unwrap().create_sovereign("haiti_1900").unwrap();
        end_haiti_trade(&mut world);
        let representative = world.negotiating_officer(USA).unwrap();
        let office = super::super::organization_registration::opening_office_for(representative.person).unwrap();
        assert_eq!(office.polity, "united_states_1900");
        assert_eq!(world.person_profile(representative.person).unwrap().name, office.name);
        let trade = DiplomaticOrder {
            id: world.next_diplomatic_order_id(), issuer: "organization:gov_haiti_1900".into(), counterparty: USA.into(),
            decision: Conclude { treaty: TreatyKind::TradeAgreement, until_day: None },
        };
        assert!(!world.submit_placed_proposal(trade.clone(), [None; 4]).unwrap());
        assert!(!world.submit_placed_proposal(trade.clone(), [Some(Pan::Right); 4]).unwrap());
        assert!(world.submit_placed_proposal(trade, [Some(Pan::Left); 4]).unwrap());
        assert!(world.bilateral_relation("organization:gov_haiti_1900", USA).unwrap().treaties.iter()
            .any(|t| t.kind == TreatyKind::TradeAgreement));
    }

    #[test]
    fn opening_treaties_in_europe_asia_africa_and_north_america() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("qing_empire").unwrap();
        for (a, b) in [
            ("german_empire", "austria_hungary"),
            ("kingdom_of_italy", "german_empire"),
            ("qing_empire", "russian_empire"),
            ("orange_free_state", "south_african_republic"),
        ] {
            let a = format!("organization:gov_{a}");
            let b = format!("organization:gov_{b}");
            let pair = world.bilateral_relation(&b, &a).unwrap();
            assert_eq!(pair, world.bilateral_relation(&a, &b).unwrap());
            assert!(pair.treaties.iter().any(|t| t.kind == TreatyKind::Alliance));
        }
        let uk = "organization:gov_british_isles_1900";
        assert_eq!(world.bilateral_relation(uk, "organization:gov_orange_free_state").unwrap().conflict, Conflict::War);
        let ottoman = "organization:gov_ottoman_empire";
        assert_eq!(world.bilateral_relation("organization:gov_principality_of_bulgaria", ottoman)
            .unwrap().suzerain.as_deref(), Some(ottoman));
        assert!(world.bilateral_relation(JAPAN, USA).unwrap().treaties.iter().any(|t| t.kind == TreatyKind::TradeAgreement));
        let anglo_japanese = world.bilateral_relation(JAPAN, uk).unwrap();
        assert!(anglo_japanese.treaties.iter().any(|t| t.kind == TreatyKind::TradeAgreement));
        assert!(!anglo_japanese.treaties.iter().any(|t| t.kind == TreatyKind::Alliance));
        let rival = world.bilateral_relation(JAPAN, "organization:gov_russian_empire").unwrap();
        assert!(rival.score < 0 && rival.conflict == Conflict::Peace);
    }

    fn order(id: String, decision: DiplomaticAction) -> DiplomaticOrder {
        DiplomaticOrder { id, issuer: USA.into(), counterparty: JAPAN.into(), decision }
    }

    #[test]
    fn decisions_restrictions_and_armistice_expire_on_the_world_clock() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let relations = world.next_diplomatic_order_id();
        world.apply_diplomatic_order(order(relations.clone(), SetRelation { score: -25 })).unwrap();
        assert_eq!(world.bilateral_relation(JAPAN, USA).unwrap().score, -25);
        assert!(world.apply_diplomatic_order(order(relations, SetRelation { score: 15 })).is_err());
        let pact = Conclude { treaty: TreatyKind::NonAggression, until_day: Some(1) };
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), pact)).unwrap();
        assert!(world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), DeclareWar)).is_err());
        let embargo = Conclude { treaty: TreatyKind::Embargo, until_day: Some(2) };
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), embargo)).unwrap();
        assert!(world.trade_restrictions(USA, JAPAN).unwrap().embargo);
        assert!(!world.trade_restrictions(JAPAN, USA).unwrap().embargo);
        assert!(world.bilateral_relation(USA, JAPAN).unwrap().treaties.iter().all(|t| t.kind != TreatyKind::TradeAgreement));
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), DeclareWar)).unwrap();
        world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), Armistice { until_day: Some(2) })).unwrap();
        let snap = world.snapshot();
        let mut resumed = bootstrap.restore_native(serde_json::from_value(snap).unwrap()).unwrap();
        assert_eq!(resumed.bilateral_relation(JAPAN, USA), world.bilateral_relation(USA, JAPAN));
        resumed.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(resumed.bilateral_relation(JAPAN, USA).unwrap().conflict, Conflict::War);
        assert!(!resumed.trade_restrictions(USA, JAPAN).unwrap().embargo);
        resumed.apply_diplomatic_order(order(resumed.next_diplomatic_order_id(), MakePeace { cede: BTreeSet::new() })).unwrap();
        resumed.apply_diplomatic_order(order(resumed.next_diplomatic_order_id(), Conclude { treaty: TreatyKind::TradeAgreement, until_day: None })).unwrap();
        resumed.apply_diplomatic_order(order(resumed.next_diplomatic_order_id(), Terminate { treaty: TreatyKind::TradeAgreement })).unwrap();
        assert!(resumed.bilateral_relation(USA, JAPAN).unwrap().treaties.is_empty());
    }

    #[test]
    fn sovereign_officer_can_research_negotiate_and_resume() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create_sovereign("haiti_1900").unwrap();
        end_haiti_trade(&mut world);
        let gov = "organization:gov_haiti_1900";
        assert_eq!(world.appointed_government(), Some(gov));
        assert_eq!(world.player().id, "person:historical_tiresias_simon_sam");
        assert_eq!(world.character_for_player().name, "蒂雷西亚·西蒙·桑");
        assert!(world.organization_members(gov).iter().any(|member| member.person == world.player().id));
        assert!(!world.player_event("tokyo_exhibition_catalogue"));
        assert!(world.balance().is_some());
        assert!(world.organizations().any(|org| org.id == gov));
        assert!(world.player_alive() && world.character_for_player().social.positions.unwrap().iter().any(|s|s.contains("总统")));
        assert!(world.player_directs(gov) && !world.player_directs(USA));
        world.fund_research_fixture(gov, 1000);
        let eligible: Vec<_> = world.technologies().keys()
            .filter(|id| world.research_available(gov, id)).take(2).cloned().collect();
        world.switch_research(gov, &eligible[0]).unwrap();
        world.switch_research(gov, &eligible[1]).unwrap();
        assert!(world.switch_research(gov, "absent_project").is_err());
        assert_eq!(world.research_progress(gov).unwrap().technology, eligible[1]);
        world.cancel_research(gov).unwrap();
        assert!(world.research_progress(gov).is_none());
        let propose = |id: String, treaty| DiplomaticOrder {
            issuer: gov.into(), counterparty: USA.into(), id,
            decision: Conclude { treaty, until_day: None },
        };
        assert!(!world.submit_proposal(propose(world.next_diplomatic_order_id(), TreatyKind::Alliance)).unwrap());
        assert!(world.submit_proposal(propose(world.next_diplomatic_order_id(), TreatyKind::TradeAgreement)).unwrap());
        world.advance_migrated_domains(1440, &BTreeMap::new()).unwrap();
        let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.appointed_government(), Some(gov));
        assert_eq!(restored.player().id,world.player().id);
        assert_eq!(restored.opening_source(), "haiti_1900");
        assert_eq!(restored.diplomatic_events().iter().filter(|e| e.order.issuer == gov).count(), 2);
        assert_eq!(restored.bilateral_relation(gov, USA), world.bilateral_relation(gov, USA));
    }

    #[test]
    fn sovereign_officer_exists_for_each_registered_start() {
        let bootstrap = WorldBootstrap::load().unwrap();
        for polity in bootstrap.sources().polities().values().filter(|p| bootstrap.sovereign_opening(&p.id)) {
            let world = bootstrap.create_sovereign(&polity.id).unwrap_or_else(|e| panic!("{}: {e}", polity.id));
            assert!(world.player_alive() && !world.character().name.is_empty(), "{}", polity.id);
            assert_eq!(world.player().polity_id, polity.runtime_id());
            let government = world.appointed_government().unwrap();
            assert!(world.organization_members(government).iter().any(|m| m.person == world.player().id), "{government}");
        }
    }

    #[test]
    fn sovereign_officer_receives_only_related_events() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let tokyo = "tokyo_exhibition_catalogue";
        let denmark = bootstrap.create_sovereign("kingdom_of_denmark").unwrap();
        assert_eq!(denmark.character_for_player().name, "克里斯蒂安九世");
        assert!(denmark.pending_historical_events().any(|(row, _)| row.event == tokyo));
        assert!(!denmark.player_event(tokyo));
        let restored = bootstrap.restore_native(serde_json::from_value(denmark.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.player().id, denmark.player().id);
        assert_eq!(restored.appointed_government(), denmark.appointed_government());
        let japan = bootstrap.create_sovereign("empire_of_japan").unwrap();
        assert!(japan.player_event(tokyo));
        assert!(!japan.player_event("us_census_preparation"));
    }

    #[test]
    fn old_native_slot_seeds_diplomacy_at_its_saved_date() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        world.advance_migrated_domains(5, &BTreeMap::new()).unwrap();
        let mut old = world.legacy_diplomacy_fixture();
        old.as_object_mut().unwrap().remove("diplomacy");
        let restored = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
        assert_eq!(restored.clock(), world.clock());
        assert_eq!(restored.bilateral_relation(USA, JAPAN), world.bilateral_relation(USA, JAPAN));
        assert!(restored.diplomatic_events().is_empty());
    }
}
