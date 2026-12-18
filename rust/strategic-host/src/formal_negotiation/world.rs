//! World-side execution. Only people can sign for their own cash. Government
//! powers are checked separately and remain with the constitutional process.
use super::{regime::{GovernmentAction, GovernmentMotion, GovernmentProposal, PowerTransfer}, InitialWorld};
use crate::{
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_negotiation::{
        breach_at, prepare_settlement, Asset, BreachLeverage, LeverageRef, NegotiationContext,
        NegotiationSettlement, Power, PromiseRecord, PromiseStatus,
    },
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[path = "military.rs"]
mod military;
pub use military::ExecutedCommand;
#[path = "restore.rs"]
mod restore;

const PREFIX: &str = "negotiation:";
const KIND: &str = "asset_trade";

/// This posted agreement is itself a valid immediate activation event.
pub fn negotiation_reference(id: u64) -> String { format!("{PREFIX}{id}") }

/// The proposer binds an immutable set of terms. The respondent must sign
/// the same offer in the same world minute. A quote alone is never payable.
pub struct SignedOffer {
    id: u64,
    context: NegotiationContext,
}

impl SignedOffer {
    pub fn terms(&self) -> &NegotiationContext { &self.context }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Obligation {
    pub record: PromiseRecord,
    pub guarantee: i64,
    /// Only subsequent government records can prove this undertaking.
    records_before: usize,
    pub ratification: Option<usize>,
}

impl Obligation {
    fn hold(&self) -> String { format!("{PREFIX}hold:{}", self.record.terms.id) }
    fn payout(&self) -> String { format!("{PREFIX}default:{}", self.record.terms.id) }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agreement {
    pub minute: i64,
    pub proposer: String,
    pub respondent: String,
    /// Gross, in both directions. No netting against expected proceeds.
    pub offered_cash: i64,
    pub requested_cash: i64,
    pub obligations: Vec<Obligation>,
    pub endorsements: Vec<(String, String)>,
    pub spent_breaches: Vec<(String, u64)>,
    /// Completed immediately, not a pending constitutional promise.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub command: Option<ExecutedCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settled_cash: Option<[i64; 2]>,
}

impl Agreement {
    fn parties(&self) -> [&str; 2] { [&self.proposer, &self.respondent] }

    fn payments(&self) -> [i64; 2] { [self.offered_cash, self.requested_cash] }

    fn accounts(&self, ledger: &Ledger) -> io::Result<[String; 2]> {
        Ok([account(ledger, &self.proposer)?, account(ledger, &self.respondent)?])
    }

    fn post(&self, ledger: &mut Ledger, id: u64) -> io::Result<()> {
        let accounts = self.accounts(ledger)?;
        let reference = negotiation_reference(id);
        let ids = [format!("{reference}:offered"), format!("{reference}:requested")];
        let mut legs = Vec::new();
        for (i, amount) in self.payments().into_iter().enumerate() {
            if amount > 0 {
                legs.push(PaymentLeg {
                    id: &ids[i], from: &accounts[i], to: &accounts[1-i], amount,
                    kind: KIND, reference: &reference,
                });
            }
        }

        // The ledger commits all cash legs together. Undo only this attempt's
        // new holds if another hold or the final batch fails.
        let mut held = Vec::new();
        let result = (|| {
            for obligation in self.obligations.iter().filter(|p| p.guarantee > 0) {
                let i = usize::from(obligation.record.promisor == self.respondent);
                let key = obligation.hold();
                ledger.reserve(&key, &accounts[i], obligation.guarantee)?;
                held.push((key, obligation.guarantee));
            }
            ledger.batch_payment(&reference, &legs, self.minute, &BTreeMap::new())
        })();
        if result.is_err() {
            for (key, amount) in held { ledger.release(&key, amount)?; }
        }
        result
    }
}

fn account(ledger: &Ledger, person: &str) -> io::Result<String> {
    ledger.default_account(person).map(|a| a.account_id.to_owned())
        .ok_or_else(|| invalid("negotiator has no personal cash account"))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NegotiationBook {
    deals: BTreeMap<u64, Agreement>,
    // Derived from the journal, never accepted from a slot.
    #[serde(skip)]
    index: BTreeMap<u64, (u64, usize)>,
    #[serde(skip)]
    pending: BTreeSet<(i64, u64)>,
    #[serde(skip)]
    credit: BTreeMap<String, u8>,
    #[serde(skip)]
    evidence: BTreeMap<String, BTreeMap<u64, BreachLeverage>>,
}

impl NegotiationBook {
    pub(super) fn close_payments(&mut self, cutoff: i64, ledger: &Ledger, live: &mut crate::formal_ledger::Retention) {
        for (&id, a) in &mut self.deals {
            if a.settled_cash.is_some() { continue; }
            let key = negotiation_reference(id);
            let open = a.minute >= cutoff || ["offered", "requested"].iter()
                .any(|side| ledger.disputed(&format!("{key}:{side}")))
                || a.obligations.iter().any(|p| p.record.status == PromiseStatus::Pending
                    || p.record.status == PromiseStatus::Defaulted && p.guarantee > 0
                        && (p.record.terms.due_minute + 1 >= cutoff || ledger.disputed(&p.payout())));
            if open {
                live.ids.insert(key.clone()); // includes empty batches
                live.references.insert(key);
            } else {
                a.settled_cash = Some(a.payments());
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool { self.deals.is_empty() }

    fn insert(&mut self, id: u64, agreement: Agreement) {
        for (i, p) in agreement.obligations.iter().enumerate() {
            let terms = &p.record.terms;
            self.index.insert(terms.id, (id, i));
            if p.record.status == PromiseStatus::Pending {
                self.pending.insert((terms.due_minute + 1, terms.id));
            }
        }
        self.deals.insert(id, agreement);
    }

    fn apply_breach(&mut self, settlement: NegotiationSettlement) {
        if let Some(change) = settlement.credit_change {
            self.credit.insert(change.person, change.after);
        }
        for proof in settlement.new_leverage {
            self.evidence.entry(proof.owner.clone()).or_default().insert(proof.promise_id, proof);
        }
    }
}

impl InitialWorld {
    pub fn negotiation_agreement(&self, id: u64) -> Option<&Agreement> {
        self.negotiations.deals.get(&id)
    }

    pub fn negotiation_promise(&self, id: u64) -> Option<&Obligation> {
        let &(deal, i) = self.negotiations.index.get(&id)?;
        Some(&self.negotiations.deals[&deal].obligations[i])
    }

    pub fn negotiation_credit(&self, person: &str) -> u8 {
        self.negotiations.credit.get(person).copied().unwrap_or(100)
    }

    pub fn negotiation_breaches(&self, person: &str) -> impl Iterator<Item = &BreachLeverage> {
        let minute = self.clock.snapshot().total_minutes;
        self.negotiations.evidence.get(person).into_iter().flat_map(|rows| rows.values())
            .filter(move |proof| (proof.collected_minute..proof.expires_minute).contains(&minute))
    }

    fn check_negotiator(&self, person: &str) -> io::Result<()> {
        if self.population.unit_for_person(person).is_none() || self.person_age_years(person)? < 18 {
            return Err(invalid("negotiation requires a living adult account owner"));
        }
        Ok(())
    }

    pub fn propose_negotiation(&self, actor: &str, id: u64, context: NegotiationContext) -> io::Result<SignedOffer> {
        self.ensure_no_incomplete_day()?;
        if actor != context.proposer.person { return Err(invalid("missing proposer authorization")); }
        self.check_negotiator(actor)?;
        if id == 0 || self.negotiations.deals.contains_key(&id) || context.minute != self.clock.snapshot().total_minutes {
            return Err(invalid("stale or repeated negotiation"));
        }
        Ok(SignedOffer { id, context })
    }

    /// Countersign and execute once. Neither snapshot balances, reputation nor
    /// claimed leverage can increase what the world permits at execution.
    pub fn settle_negotiation(&mut self, actor: &str, offer: SignedOffer) -> io::Result<&Agreement> {
        self.ensure_no_incomplete_day()?;
        let SignedOffer { id, mut context } = offer;
        if actor != context.respondent.person { return Err(invalid("missing respondent authorization")); }
        if self.negotiations.deals.contains_key(&id) || context.minute != self.clock.snapshot().total_minutes {
            return Err(invalid("stale or repeated negotiation"));
        }
        for person in [&mut context.proposer, &mut context.respondent] {
            self.check_negotiator(&person.person)?;
            let balance = self.ledger.default_account(&person.person)
                .ok_or_else(|| invalid("missing personal account"))?;
            person.available.insert(Asset::Cash, balance.available);
            person.credit = self.negotiation_credit(&person.person);
            person.breaches = self.negotiation_breaches(&person.person).map(|p| (p.promise_id, p.clone())).collect();
        }
        let plan = prepare_settlement(&context)
            .map_err(|decision| invalid(format!("negotiation not accepted: {decision:?}")))?;
        let mut agreement = Agreement {
            minute: context.minute, proposer: context.proposer.person, respondent: context.respondent.person,
            offered_cash: 0, requested_cash: 0, obligations: Vec::new(),
            endorsements: plan.endorsements, spent_breaches: Vec::new(), settled_cash: None, command: None,
        };
        for transfer in plan.transfers {
            if transfer.asset != Asset::Cash {
                return Err(invalid("goods and equity require delivery by their owning domain"));
            }
            if transfer.from == agreement.proposer { agreement.offered_cash += transfer.amount; }
            else { agreement.requested_cash += transfer.amount; }
        }
        for (owner, evidence) in plan.consumed_leverage {
            let LeverageRef::PromiseBreach(promise) = evidence else {
                return Err(invalid("a crisis dossier must be spent through its owning domain"));
            };
            agreement.spent_breaches.push((owner, promise));
        }
        for record in plan.promises {
            let terms = &record.terms;
            if terms.id == 0 || self.negotiations.index.contains_key(&terms.id)
                || terms.witnesses.iter().any(|p| self.population.unit_for_person(p).is_none())
                || terms.condition != negotiation_reference(id) && self.historical_event_definition(&terms.condition).is_none() {
                return Err(invalid("unknown condition, witness or duplicate promise"));
            }
            let records_before = self.authorize_promise(&record)?;
            let guarantee = plan.guarantees.get(&terms.id).copied().unwrap_or(0);
            agreement.obligations.push(Obligation { record, records_before, guarantee, ratification: None });
        }
        agreement.post(&mut self.ledger, id)?;
        for (owner, promise) in &agreement.spent_breaches {
            self.negotiations.evidence.get_mut(owner).expect("verified evidence holder").remove(promise);
        }
        self.negotiations.insert(id, agreement);
        Ok(&self.negotiations.deals[&id])
    }

    /// Stable subject for a vote on the current motion, excluding mutable votes.
    pub fn negotiation_motion_subject(&self, organization: &str) -> Option<String> {
        self.political_organization(organization)?;
        let motion = self.regime_government(organization)?.motion.as_ref()?;
        Some(motion_subject(organization, motion))
    }

    fn authorize_promise(&self, record: &PromiseRecord) -> io::Result<usize> {
        let org = &record.organization;
        let actor = &record.promisor;
        let terms = &record.terms;
        let gov = self.regime_government(org)
            .filter(|_| self.political_organization(org).is_some() && self.political_successor(org).is_none())
            .ok_or_else(|| invalid("inactive or unknown government"))?;
        let allowed = match terms.power {
            Power::Vote => gov.motion.as_ref().is_some_and(|m| {
                m.electorate.contains(actor) && !m.approvals.contains(actor)
                    && terms.subject == motion_subject(org, m)
            }),
            Power::Nominate | Power::Appoint => {
                self.regime_office_for(actor) == Some(org.as_str())
                    && matches!(terms.subject.as_str(), "leader" | "minister")
                    && !holds_seat(gov.cabinet(), &terms.subject, &record.beneficiary)
                    && (terms.power == Power::Nominate
                        || gov.cabinet().leader.as_ref() == Some(actor)
                            && gov.clauses().permits_transfer(PowerTransfer::RoyalAppointment))
            }
        };
        if !allowed { return Err(invalid("promisor lacks authority over this motion or office")); }
        if self.negotiations.pending.iter().any(|&(_, id)| {
            let prior = &self.negotiation_promise(id).unwrap().record;
            prior.promisor == *actor && prior.organization == *org
                && prior.terms.power == terms.power && prior.terms.subject == terms.subject
        }) {
            return Err(invalid("power already pledged"));
        }
        Ok(gov.records.len())
    }

    fn activation(&self, deal: u64, record: &PromiseRecord) -> Option<i64> {
        let terms = &record.terms;
        if terms.condition == negotiation_reference(deal) { return Some(record.issued_minute); }
        self.historical_event_log().iter().find(|event| {
            event.event == terms.condition && (record.issued_minute..=terms.due_minute).contains(&event.opened)
        }).map(|event| event.opened)
    }

    // Only final, recorded acts count. An approval on a pending motion is
    // revocable, and a promised office cannot be awarded by the negotiation.
    fn ratification(&self, obligation: &Obligation, trigger: i64) -> Option<usize> {
        let r = &obligation.record;
        let gov = self.regime_government(&r.organization)?;
        gov.records.iter().enumerate().skip(obligation.records_before).find_map(|(index, entry)| {
            if !(trigger..=r.terms.due_minute).contains(&entry.minute) { return None; }
            let GovernmentAction::Ratified { motion, enacted_by, .. } = &entry.action else { return None; };
            let performed = match r.terms.power {
                Power::Vote => motion.approvals.contains(&r.promisor)
                    && r.terms.subject == motion_subject(&r.organization, motion),
                Power::Nominate | Power::Appoint => {
                    let GovernmentProposal::Transfer { path, incoming } = &motion.proposal else { return None; };
                    holds_seat(incoming, &r.terms.subject, &r.beneficiary)
                        && if r.terms.power == Power::Nominate {
                            motion.proposer == r.promisor && motion.introduced_minute >= trigger
                        } else {
                            *path == PowerTransfer::RoyalAppointment && enacted_by == &r.promisor
                        }
                }
            };
            performed.then_some(index)
        })
    }

    /// Refresh from authoritative world events. Callers cannot supply either
    /// a backdated trigger or a self-certified fulfillment.
    pub fn settle_negotiation_promise(&mut self, id: u64) -> io::Result<PromiseStatus> {
        let &(deal, index) = self.negotiations.index.get(&id).ok_or_else(|| invalid("unknown promise"))?;
        let obligation = &self.negotiations.deals[&deal].obligations[index];
        let r = &obligation.record;
        if r.status != PromiseStatus::Pending { return Ok(r.status); }
        let now = self.clock.snapshot().total_minutes;
        let trigger = self.activation(deal, r);
        let proof = trigger.and_then(|at| self.ratification(obligation, at));
        let deadline = r.terms.due_minute + 1;
        let mut breach = None;
        let status = if proof.is_some() {
            PromiseStatus::Fulfilled
        } else if now < deadline {
            return Ok(PromiseStatus::Pending);
        } else if let Some(at) = trigger {
            breach = Some(breach_at(r, self.negotiation_credit(&r.promisor), now, at)
                .ok_or_else(|| invalid("invalid activated obligation"))?);
            PromiseStatus::Defaulted
        } else {
            PromiseStatus::Expired
        };

        // A failed payment leaves the pending record and its hold intact.
        let amount = obligation.guarantee;
        if amount > 0 {
            let hold = obligation.hold();
            if status == PromiseStatus::Defaulted {
                let payout = obligation.payout();
                let from = account(&self.ledger, &r.promisor)?;
                let to = account(&self.ledger, &r.beneficiary)?;
                let reference = negotiation_reference(deal);
                let leg = PaymentLeg { id: &payout, from: &from, to: &to, amount, kind: KIND, reference: &reference };
                self.ledger.batch_payment(&payout, &[leg], now, &[(hold.as_str(), amount)].into())?;
            } else {
                self.ledger.release(&hold, amount)?;
            }
        }
        let obligation = &mut self.negotiations.deals.get_mut(&deal).unwrap().obligations[index];
        obligation.record.status = status;
        obligation.ratification = proof;
        self.negotiations.pending.remove(&(deadline, id));
        if let Some(result) = breach { self.negotiations.apply_breach(result); }
        Ok(status)
    }

    pub(super) fn next_negotiation_minute(&self) -> Option<i64> {
        self.negotiations.pending.first().map(|&(minute, _)| minute)
    }

    pub(super) fn settle_due_negotiations(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        while let Some(&(deadline, id)) = self.negotiations.pending.first() {
            if deadline > now { break; }
            self.settle_negotiation_promise(id)?;
        }
        Ok(())
    }

    pub fn character_negotiation_appetite(&self, person: &str) -> wwo_character_core::NegotiationAppetite {
        let ids = self.character.person_trait_ids(person);
        if !ids.is_empty() {
            return self.character.negotiation_appetite(person);
        }
        let age = self.person_age_years(person).unwrap_or(30);
        let role = if self.regime_office_for(person).is_some() {
            wwo_character_core::NpcRoleHint::GovernmentMinister
        } else {
            wwo_character_core::NpcRoleHint::CommonResident
        };
        let fallback = wwo_character_core::deterministic_npc_trait_ids(0, person, role, age);
        let refs: BTreeSet<&str> = fallback.into_iter().collect();
        wwo_character_core::negotiation_appetite_for_ids(&refs)
    }

    pub fn character_proposer_modifiers(&self, person: &str) -> wwo_character_core::ProposerModifiers {
        self.character.proposer_modifiers(person)
    }

    pub fn inspect_negotiation_counterparty(&self, target: &str) -> CounterpartyInsight {
        let reveals = self.character.proposer_modifiers(&self.player).reveals_npc_appetite;
        let traits = self.character.person_trait_ids(target);
        if reveals {
            CounterpartyInsight {
                revealed: true,
                appetite: Some(self.character_negotiation_appetite(target)),
                trait_labels: traits
                    .iter()
                    .filter_map(|id| wwo_character_core::trait_def(id).map(|d| d.label_zh.clone()))
                    .collect(),
            }
        } else {
            CounterpartyInsight {
                revealed: false,
                appetite: None,
                trait_labels: Vec::new(),
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterpartyInsight {
    pub revealed: bool,
    pub appetite: Option<wwo_character_core::NegotiationAppetite>,
    pub trait_labels: Vec<String>,
}

fn motion_subject(org: &str, motion: &GovernmentMotion) -> String {
    serde_json::to_string(&(org, motion.introduced_minute, motion.introduced_record_count,
        &motion.proposer, &motion.proposal, &motion.crisis_reference)).expect("serializable government motion")
}

fn holds_seat(cabinet: &super::regime::Cabinet, subject: &str, person: &str) -> bool {
    match subject {
        "leader" => cabinet.leader.as_deref() == Some(person),
        "minister" => cabinet.ministers.contains(person),
        _ => false,
    }
}
