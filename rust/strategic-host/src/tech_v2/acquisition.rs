//! Deterministic settlement for the four in-game acquisition actions. This is an
//! isolated host adapter: no clock, RNG, ledger writes, automatic research,
//! office appointments or production grants. Call once per authoritative action,
//! not per render. Facts are server snapshots, never claims from a player/UI.
//! The caller persists the book and the *same* BlueprintRegistry together.
//!
//! Cross-border recruitment needs completed movement clearance. Paper inspections
//! are per physical item, before departure: they never move a person themselves.
//! Licensed copies must be delivered in person or to a co-located representative;
//! cross-border movement of that paper is a separate stage.

use super::blueprints::{BlueprintError, BlueprintRegistry, Custody, HolderKind, Transfer};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    pub employer: String,
    /// Same accounting unit per day for wages and the *engineer's valuation*
    /// of loyalty, offered equity and the position warrant; not actual payments.
    pub wage: u64,
    pub loyalty_premium: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareGrant {
    pub share_bps: u16,
    pub daily_value: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionWarrant {
    pub promise_id: String,
    pub due_day: u32,
    pub daily_value: u64,
}

/// Ratified terms from the host bargaining table. Its authority, charter,
/// stock, funding and movement checks run upstream. A promise is not an office.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub engineer: String,
    pub from: String,
    pub to: String,
    pub wage: u64,
    pub shares: Option<ShareGrant>,
    pub position: Option<PositionWarrant>,
    pub movement_cleared: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Terms {
    pub currency: String,
    pub upfront: u64,
    /// Payable per future licensed unit, not prepaid cash.
    pub royalty_per_unit: u64,
    /// Exclusive upper bound of the license period.
    pub until_day: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaidFee {
    pub deal: String,
    pub payer: String,
    pub payee: String,
    pub currency: String,
    pub amount: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Protection {
    /// Fitted by the host to the organization's current access/publicity.
    /// Only abstract game scores are consumed by this module.
    pub security: u16,
    pub detection: u16,
}

/// Authoritative, current snapshot. Locations match the supplied registry.
/// Empty/absent entries do not supply a capability.
#[derive(Default)]
pub struct Facts {
    pub day: u32,
    pub locations: BTreeMap<String, String>,
    /// By signed acquisition action ID, not a global headline offer.
    pub offers: BTreeMap<String, Offer>,
    pub paid_fees: BTreeMap<String, PaidFee>,
    pub may_license: BTreeSet<(String, String)>,
    pub protection: BTreeMap<String, Protection>,
    /// Authorized customs warehouse -> current abstract detection score.
    pub customs: BTreeMap<String, u16>,
    /// Independently verified technology origin(s), including co-origins.
    pub originators: BTreeSet<(String, String)>, // (country, technology)
    /// (departure country, destination country, technology) export restrictions.
    pub embargoes: BTreeSet<(String, String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    Recruit {
        engineer: String,
        from: String,
        to: String,
    },
    License {
        seller: String,
        buyer: String,
        technology: String,
        new_copy: String,
        terms: Terms,
        paid_receipt: Option<String>,
    },
    TakePaper {
        agent: String,
        target: String,
        paper: String,
        concealment: u16,
    },
    InspectExit {
        person: String,
        paper: String,
        warehouse: String,
        destination: String,
        concealment: u16,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlertKind {
    Judicial,
    Diplomatic,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    pub kind: AlertKind,
    /// No identity is disclosed solely because the access attempt failed.
    pub subject: Option<String>,
    pub investigating_organization: String,
    pub paper: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Stayed,
    Recruited {
        contract: Offer,
    },
    /// The terms and parties remain in the saved action. No royalty posted.
    LicenseDelivered,
    Theft {
        took_paper: bool,
        alert: Option<Alert>,
    },
    Passed,
    Seized {
        alert: Alert,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settlement {
    Applied(Outcome),
    /// No new claim, payment, warning or move should be dispatched.
    AlreadySettled,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    MissingFact,
    WrongParty,
    DifferentPlace,
    NotAuthorized,
    Unpaid,
    DuplicateSettlement,
    WrongCustody,
    Blueprint(BlueprintError),
}
impl From<BlueprintError> for Error {
    fn from(e: BlueprintError) -> Self {
        Self::Blueprint(e)
    }
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct AcquisitionBook {
    /// Employment only. Personal memory and organizational archives belong
    /// solely to BlueprintRegistry. Do not copy memory into this roster.
    pub staff: BTreeMap<String, Job>,
    receipts: BTreeMap<String, (Action, Outcome)>,
    consumed_fees: BTreeSet<String>,
}

fn id(s: &str) -> Result<(), Error> {
    if s.is_empty() || s.trim() != s {
        Err(Error::Invalid)
    } else {
        Ok(())
    }
}
fn place<'a>(facts: &'a Facts, holder: &str) -> Result<&'a str, Error> {
    let p = facts.locations.get(holder).ok_or(Error::MissingFact)?;
    id(p)?;
    Ok(p)
}
fn kind(r: &BlueprintRegistry, holder: &str, wanted: HolderKind) -> Result<(), Error> {
    if r.kind(holder)? != wanted {
        Err(Error::WrongParty)
    } else {
        Ok(())
    }
}
fn held<'a>(r: &'a BlueprintRegistry, holder: &str, paper: &str) -> Result<&'a str, Error> {
    let p = r.item(paper)?;
    if !matches!(&p.custody, Custody::Held { holder_id } if holder_id == holder) {
        return Err(Error::WrongCustody);
    }
    Ok(&p.technology_id)
}

impl AcquisitionBook {
    pub fn receipt(&self, action_id: &str) -> Option<&(Action, Outcome)> {
        self.receipts.get(action_id)
    }

    /// Retained archival knowledge OR a presently employed, locally resident
    /// practitioner. Paper alone is not organizational memory.
    pub fn has_knowhow(
        &self,
        org: &str,
        country: &str,
        tech: &str,
        registry: &BlueprintRegistry,
    ) -> Result<bool, Error> {
        kind(registry, org, HolderKind::OrganizationWarehouse)?;
        if registry
            .knowledge_eligibility(org, country, tech)?
            .retained_knowledge
        {
            return Ok(true);
        }
        for (person, job) in &self.staff {
            if job.employer == org
                && registry
                    .knowledge_eligibility(person, country, tech)?
                    .retained_knowledge
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Applies to caller-owned snapshots only. All failure paths leave both
    /// snapshots unchanged. The journal deduplicates across serialization.
    pub fn settle(
        &mut self,
        key: &str,
        action: &Action,
        facts: &Facts,
        registry: &mut BlueprintRegistry,
    ) -> Result<Settlement, Error> {
        id(key)?;
        if let Some((prior, _)) = self.receipts.get(key) {
            return if prior == action {
                Ok(Settlement::AlreadySettled)
            } else {
                Err(Error::DuplicateSettlement)
            };
        }
        let out = match action {
            Action::Recruit { engineer, from, to } => {
                if from == to {
                    return Err(Error::WrongParty);
                }
                kind(registry, engineer, HolderKind::Person)?;
                for org in [from, to] {
                    kind(registry, org, HolderKind::OrganizationWarehouse)?;
                }
                let origin = place(facts, from)?;
                let dest = place(facts, to)?;
                if place(facts, engineer)? != origin {
                    return Err(Error::DifferentPlace);
                }
                let job = self.staff.get_mut(engineer).ok_or(Error::MissingFact)?;
                let offer = facts.offers.get(key).ok_or(Error::NotAuthorized)?;
                if &job.employer != from
                    || (&offer.engineer, &offer.from, &offer.to) != (engineer, from, to)
                {
                    return Err(Error::WrongParty);
                }
                let shares = match &offer.shares {
                    Some(s) if (1..=10_000).contains(&s.share_bps) => s.daily_value,
                    None => 0,
                    _ => return Err(Error::Invalid),
                };
                let power = match &offer.position {
                    Some(w) => {
                        id(&w.promise_id)?;
                        if w.due_day <= facts.day {
                            return Err(Error::Invalid);
                        }
                        w.daily_value
                    }
                    None => 0,
                };
                let benefit = u128::from(offer.wage) + u128::from(shares) + u128::from(power);
                if benefit <= u128::from(job.wage) + u128::from(job.loyalty_premium) {
                    Outcome::Stayed
                } else {
                    if origin != dest && !offer.movement_cleared {
                        return Err(Error::NotAuthorized);
                    }
                    registry.move_person(engineer, dest)?;
                    job.employer = to.clone();
                    job.wage = offer.wage;
                    // Loyalty was a reservation value for the *old* employer.
                    job.loyalty_premium = 0;
                    Outcome::Recruited {
                        contract: offer.clone(),
                    }
                }
            }
            Action::License {
                seller,
                buyer,
                technology,
                new_copy,
                terms,
                paid_receipt,
            } => {
                id(&terms.currency)?;
                id(technology)?;
                id(new_copy)?;
                if seller == buyer
                    || terms.until_day <= facts.day
                    || (terms.upfront == 0 && terms.royalty_per_unit == 0)
                {
                    return Err(Error::Invalid);
                }
                if place(facts, seller)? != place(facts, buyer)? {
                    return Err(Error::DifferentPlace);
                }
                if !facts
                    .may_license
                    .contains(&(seller.clone(), technology.clone()))
                {
                    return Err(Error::NotAuthorized);
                }
                if terms.upfront > 0 {
                    let rid = paid_receipt.as_ref().ok_or(Error::Unpaid)?;
                    id(rid)?;
                    let fee = facts.paid_fees.get(rid).ok_or(Error::Unpaid)?;
                    if self.consumed_fees.contains(rid)
                        || fee.deal != key
                        || &fee.payer != buyer
                        || &fee.payee != seller
                        || fee.amount != terms.upfront
                        || fee.currency != terms.currency
                    {
                        return Err(Error::Unpaid);
                    }
                } else if paid_receipt.is_some() {
                    return Err(Error::Invalid);
                }
                // The existing registry exposes transcription and delivery as
                // two fallible operations. Publish neither if delivery fails.
                let mut staged = registry.clone();
                staged.transcribe(seller, technology, new_copy)?;
                staged.transfer(new_copy, seller, buyer, Transfer::SettledSale)?;
                *registry = staged;
                if let Some(rid) = paid_receipt {
                    self.consumed_fees.insert(rid.clone());
                }
                Outcome::LicenseDelivered
            }
            Action::TakePaper {
                agent,
                target,
                paper,
                concealment,
            } => {
                kind(registry, agent, HolderKind::Person)?;
                kind(registry, target, HolderKind::OrganizationWarehouse)?;
                held(registry, target, paper)?;
                if place(facts, agent)? != place(facts, target)? {
                    return Err(Error::DifferentPlace);
                }
                let p = facts.protection.get(target).ok_or(Error::MissingFact)?;
                let took = *concealment > p.security;
                let trace = *concealment <= p.detection;
                let alert = (!took || trace).then(|| Alert {
                    kind: AlertKind::Judicial,
                    subject: trace.then(|| agent.clone()),
                    investigating_organization: target.clone(),
                    paper: paper.clone(),
                });
                if took {
                    registry.transfer(paper, target, agent, Transfer::Theft)?;
                }
                Outcome::Theft {
                    took_paper: took,
                    alert,
                }
            }
            Action::InspectExit {
                person,
                paper,
                warehouse,
                destination,
                concealment,
            } => {
                id(destination)?;
                kind(registry, person, HolderKind::Person)?;
                kind(registry, warehouse, HolderKind::OrganizationWarehouse)?;
                let tech = held(registry, person, paper)?;
                let origin = place(facts, person)?;
                if place(facts, warehouse)? != origin || destination == origin {
                    return Err(Error::DifferentPlace);
                }
                let score = facts.customs.get(warehouse).ok_or(Error::NotAuthorized)?;
                if *score > *concealment
                    && facts.originators.contains(&(origin.into(), tech.into()))
                    && facts
                        .embargoes
                        .contains(&(origin.into(), destination.clone(), tech.into()))
                {
                    registry.impound(paper, person, warehouse)?;
                    Outcome::Seized {
                        alert: Alert {
                            kind: AlertKind::Diplomatic,
                            subject: Some(person.clone()),
                            investigating_organization: warehouse.clone(),
                            paper: paper.clone(),
                        },
                    }
                } else {
                    Outcome::Passed
                }
            }
        };
        self.receipts
            .insert(key.to_owned(), (action.clone(), out.clone()));
        Ok(Settlement::Applied(out))
    }
}

#[cfg(test)]
mod tests {
    use super::super::blueprints::PaperCondition;
    use super::*;
    const TECH: &str = "process:loom";

    fn setup() -> (AcquisitionBook, Facts, BlueprintRegistry) {
        let mut b = AcquisitionBook::default();
        let mut r = BlueprintRegistry::default();
        let mut f = Facts {
            day: 9,
            ..Facts::default()
        };
        for (name, k, country) in [
            ("engineer", HolderKind::Person, "A"),
            ("apprentice", HolderKind::Person, "A"),
            ("traveller", HolderKind::Person, "A"),
            ("old", HolderKind::OrganizationWarehouse, "A"),
            ("buyer", HolderKind::OrganizationWarehouse, "A"),
            ("customs", HolderKind::OrganizationWarehouse, "A"),
            ("new", HolderKind::OrganizationWarehouse, "B"),
        ] {
            r.register_holder(name, k, country).unwrap();
            f.locations.insert(name.into(), country.into());
        }
        for who in ["engineer", "old"] {
            r.record_knowledge(who, TECH).unwrap();
        }
        r.transcribe("old", TECH, "sheet").unwrap();
        b.staff.insert(
            "engineer".into(),
            Job {
                employer: "old".into(),
                wage: 8,
                loyalty_premium: 4,
            },
        );
        f.protection.insert(
            "old".into(),
            Protection {
                security: 3,
                detection: 6,
            },
        );
        f.may_license.insert(("old".into(), TECH.into()));
        f.originators.insert(("A".into(), TECH.into()));
        f.embargoes.insert(("A".into(), "B".into(), TECH.into()));
        f.customs.insert("customs".into(), 8);
        (b, f, r)
    }
    fn action_recruit() -> Action {
        Action::Recruit {
            engineer: "engineer".into(),
            from: "old".into(),
            to: "new".into(),
        }
    }
    fn offer() -> Offer {
        Offer {
            engineer: "engineer".into(),
            from: "old".into(),
            to: "new".into(),
            wage: 9,
            shares: Some(ShareGrant {
                share_bps: 100,
                daily_value: 2,
            }),
            position: Some(PositionWarrant {
                promise_id: "promise-1".into(),
                due_day: 20,
                daily_value: 2,
            }),
            movement_cleared: true,
        }
    }
    fn action_license() -> Action {
        Action::License {
            seller: "old".into(),
            buyer: "buyer".into(),
            technology: TECH.into(),
            new_copy: "copy".into(),
            terms: Terms {
                currency: "coalition-note".into(),
                upfront: 7,
                royalty_per_unit: 2,
                until_day: 40,
            },
            paid_receipt: Some("paid-1".into()),
        }
    }
    fn paid() -> PaidFee {
        PaidFee {
            deal: "license".into(),
            payer: "buyer".into(),
            payee: "old".into(),
            currency: "coalition-note".into(),
            amount: 7,
        }
    }
    fn take(n: u16) -> Action {
        Action::TakePaper {
            agent: "traveller".into(),
            target: "old".into(),
            paper: "sheet".into(),
            concealment: n,
        }
    }
    fn exit(n: u16) -> Action {
        Action::InspectExit {
            person: "traveller".into(),
            paper: "sheet".into(),
            warehouse: "customs".into(),
            destination: "B".into(),
            concealment: n,
        }
    }
    fn bytes(b: &AcquisitionBook, r: &BlueprintRegistry) -> Vec<u8> {
        serde_json::to_vec(&(b, r)).unwrap()
    }
    fn memory(r: &BlueprintRegistry, who: &str, country: &str) -> bool {
        r.knowledge_eligibility(who, country, TECH)
            .unwrap()
            .retained_knowledge
    }

    #[test]
    fn wage_equity_and_warrant_beat_loyalty_without_minting_org_knowledge() {
        let (mut b, mut f, mut r) = setup();
        f.offers.insert("hire".into(), offer());
        assert!(matches!(
            b.settle("hire", &action_recruit(), &f, &mut r),
            Ok(Settlement::Applied(Outcome::Recruited { .. }))
        ));
        assert_eq!(b.staff["engineer"].employer, "new");
        assert!(memory(&r, "engineer", "B") && !memory(&r, "engineer", "A"));
        assert!(
            b.has_knowhow("new", "B", TECH, &r).unwrap()
                && b.has_knowhow("old", "A", TECH, &r).unwrap()
        );
        assert!(!memory(&r, "new", "B") && memory(&r, "old", "A"));
    }
    #[test]
    fn a_tie_stays_and_unissued_warrant_does_not_count() {
        let (mut b, mut f, mut r) = setup();
        let mut o = offer();
        o.wage -= 1;
        f.offers.insert("tie".into(), o.clone());
        assert_eq!(
            b.settle("tie", &action_recruit(), &f, &mut r),
            Ok(Settlement::Applied(Outcome::Stayed))
        );
        o.position.as_mut().unwrap().due_day = f.day;
        f.offers.insert("expired".into(), o);
        assert_eq!(
            b.settle("expired", &action_recruit(), &f, &mut r),
            Err(Error::Invalid)
        );
        assert_eq!(b.staff["engineer"].employer, "old");
    }
    #[test]
    fn unsigned_misaddressed_or_border_blocked_offer_cannot_move_worker() {
        let (mut b, mut f, mut r) = setup();
        let prior = bytes(&b, &r);
        assert_eq!(
            b.settle("hire", &action_recruit(), &f, &mut r),
            Err(Error::NotAuthorized)
        );
        let mut o = offer();
        o.engineer = "apprentice".into();
        f.offers.insert("hire".into(), o);
        assert_eq!(
            b.settle("hire", &action_recruit(), &f, &mut r),
            Err(Error::WrongParty)
        );
        let mut o = offer();
        o.movement_cleared = false;
        f.offers.insert("hire".into(), o);
        assert_eq!(
            b.settle("hire", &action_recruit(), &f, &mut r),
            Err(Error::NotAuthorized)
        );
        assert_eq!(prior, bytes(&b, &r));
    }
    #[test]
    fn another_skilled_employee_remains_but_a_lone_departure_leaves_no_free_archive() {
        let (mut b, mut f, mut r) = setup();
        let other = "process:cutting";
        r.record_knowledge("engineer", other).unwrap();
        f.offers.insert("hire".into(), offer());
        b.settle("hire", &action_recruit(), &f, &mut r).unwrap();
        assert!(!b.has_knowhow("old", "A", other, &r).unwrap());
        r.record_knowledge("apprentice", other).unwrap();
        b.staff.insert(
            "apprentice".into(),
            Job {
                employer: "old".into(),
                wage: 1,
                loyalty_premium: 0,
            },
        );
        assert!(b.has_knowhow("old", "A", other, &r).unwrap());
        assert!(
            !r.knowledge_eligibility("old", "A", other)
                .unwrap()
                .retained_knowledge
        );
    }
    #[test]
    fn license_delivers_one_new_paper_and_keeps_rights_and_future_terms() {
        let (mut b, mut f, mut r) = setup();
        f.paid_fees.insert("paid-1".into(), paid());
        let act = action_license();
        b.settle("license", &act, &f, &mut r).unwrap();
        let buyer = r.knowledge_eligibility("buyer", "A", TECH).unwrap();
        assert!(!buyer.retained_knowledge);
        assert_eq!(buyer.legible_copies, ["copy".to_string()].into());
        assert!(memory(&r, "old", "A"));
        assert!(held(&r, "old", "sheet").is_ok());
        assert_eq!(
            b.receipt("license"),
            Some(&(act.clone(), Outcome::LicenseDelivered))
        );
        assert_eq!(
            b.settle("license", &act, &f, &mut r),
            Ok(Settlement::AlreadySettled)
        );
        assert_eq!(b.consumed_fees.len(), 1);
    }
    #[test]
    fn unpaid_missing_rights_wrong_payer_currency_or_amount_never_create_a_copy() {
        let (mut b, mut f, mut r) = setup();
        let initial = bytes(&b, &r);
        let act = action_license();
        assert_eq!(b.settle("license", &act, &f, &mut r), Err(Error::Unpaid));
        for fee in [
            PaidFee {
                payer: "engineer".into(),
                ..paid()
            },
            PaidFee {
                currency: "other".into(),
                ..paid()
            },
            PaidFee {
                amount: 6,
                ..paid()
            },
            PaidFee {
                deal: "wrong".into(),
                ..paid()
            },
        ] {
            f.paid_fees.insert("paid-1".into(), fee);
            assert_eq!(b.settle("license", &act, &f, &mut r), Err(Error::Unpaid));
        }
        f.paid_fees.insert("paid-1".into(), paid());
        f.may_license.clear();
        assert_eq!(
            b.settle("license", &act, &f, &mut r),
            Err(Error::NotAuthorized)
        );
        assert_eq!(bytes(&b, &r), initial);
    }
    #[test]
    fn failed_delivery_rolls_back_transcription_and_does_not_burn_receipt() {
        let (mut b, mut f, mut r) = setup();
        f.paid_fees.insert("paid-1".into(), paid());
        // Stale host location: canonical registry rejects the delivery.
        f.locations.insert("new".into(), "A".into());
        let mut a = action_license();
        if let Action::License { buyer, .. } = &mut a {
            *buyer = "new".into();
        }
        f.paid_fees.get_mut("paid-1").unwrap().payer = "new".into();
        let old = bytes(&b, &r);
        assert_eq!(
            b.settle("license", &a, &f, &mut r),
            Err(Error::Blueprint(BlueprintError::DifferentCountry))
        );
        assert_eq!(old, bytes(&b, &r));
    }
    #[test]
    fn royalty_only_license_is_a_term_not_a_fabricated_payment() {
        let (mut b, f, mut r) = setup();
        let mut a = action_license();
        if let Action::License {
            terms,
            paid_receipt,
            ..
        } = &mut a
        {
            terms.upfront = 0;
            *paid_receipt = None;
        }
        assert_eq!(
            b.settle("royalty", &a, &f, &mut r),
            Ok(Settlement::Applied(Outcome::LicenseDelivered))
        );
        assert!(b.consumed_fees.is_empty());
        assert!(held(&r, "buyer", "copy").is_ok());
    }
    #[test]
    fn blocked_theft_and_traced_success_emit_once_clean_success_emits_nothing() {
        for (score, took, alert, identified) in [
            (3, false, true, true),
            (6, true, true, true),
            (7, true, false, false),
        ] {
            let (mut b, f, mut r) = setup();
            let Settlement::Applied(Outcome::Theft {
                took_paper,
                alert: notice,
            }) = b.settle("attempt", &take(score), &f, &mut r).unwrap()
            else {
                panic!()
            };
            assert_eq!(took_paper, took);
            assert_eq!(notice.is_some(), alert);
            assert_eq!(
                notice.as_ref().and_then(|a| a.subject.as_ref()).is_some(),
                identified
            );
            assert!(held(&r, if took { "traveller" } else { "old" }, "sheet").is_ok());
            assert!(memory(&r, "old", "A"));
            assert_eq!(
                b.settle("attempt", &take(score), &f, &mut r),
                Ok(Settlement::AlreadySettled)
            );
        }
    }
    #[test]
    fn neither_mistaken_target_nor_an_undetected_actor_is_exposed_as_a_known_suspect() {
        let (mut b, mut f, mut r) = setup();
        f.protection.get_mut("old").unwrap().detection = 0;
        let Settlement::Applied(Outcome::Theft {
            alert: Some(notice),
            ..
        }) = b.settle("attempt", &take(1), &f, &mut r).unwrap()
        else {
            panic!()
        };
        assert_eq!(notice.subject, None);
        r.transfer("sheet", "old", "engineer", Transfer::Delivery)
            .unwrap();
        assert_eq!(
            b.settle("wrong", &take(1), &f, &mut r),
            Err(Error::WrongCustody)
        );
        assert!(b.receipt("wrong").is_none());
    }
    #[test]
    fn customs_only_seizes_an_actual_carried_paper_not_memory_or_mere_suspicion() {
        let (mut b, mut f, mut r) = setup();
        assert_eq!(
            b.settle("not-carried", &exit(0), &f, &mut r),
            Err(Error::WrongCustody)
        );
        r.transfer("sheet", "old", "traveller", Transfer::Delivery)
            .unwrap();
        r.learn_from_copy("traveller", "sheet").unwrap();
        r.damage("sheet", "traveller").unwrap();
        assert_eq!(
            r.item("sheet").unwrap().condition,
            PaperCondition::Unreadable
        );
        for (key, score, origin, embargo) in [
            ("tie", 8, true, true),
            ("no-origin", 0, false, true),
            ("no-ban", 0, true, false),
        ] {
            f.originators.clear();
            f.embargoes.clear();
            if origin {
                f.originators.insert(("A".into(), TECH.into()));
            }
            if embargo {
                f.embargoes.insert(("A".into(), "B".into(), TECH.into()));
            }
            assert_eq!(
                b.settle(key, &exit(score), &f, &mut r),
                Ok(Settlement::Applied(Outcome::Passed))
            );
            assert!(held(&r, "traveller", "sheet").is_ok());
        }
        f.embargoes.insert(("A".into(), "B".into(), TECH.into()));
        assert!(matches!(
            b.settle("seize", &exit(7), &f, &mut r),
            Ok(Settlement::Applied(Outcome::Seized { .. }))
        ));
        assert!(matches!(
            r.item("sheet").unwrap().custody,
            Custody::Impounded { .. }
        ));
        assert!(memory(&r, "traveller", "A") && memory(&r, "old", "A"));
        assert!(!memory(&r, "customs", "A"));
    }
    #[test]
    fn a_wrong_post_or_domestic_movement_cannot_trigger_export_confiscation() {
        let (mut b, mut f, mut r) = setup();
        r.transfer("sheet", "old", "traveller", Transfer::Delivery)
            .unwrap();
        let mut a = exit(0);
        if let Action::InspectExit { destination, .. } = &mut a {
            *destination = "A".into();
        }
        assert_eq!(b.settle("home", &a, &f, &mut r), Err(Error::DifferentPlace));
        f.customs.clear();
        assert_eq!(
            b.settle("fake", &exit(0), &f, &mut r),
            Err(Error::NotAuthorized)
        );
        assert!(held(&r, "traveller", "sheet").is_ok());
    }
    #[test]
    fn conflicting_id_rejected_and_replay_after_reload_is_byte_identical() {
        let (mut b, mut f, mut r) = setup();
        f.paid_fees.insert("paid-1".into(), paid());
        b.settle("license", &action_license(), &f, &mut r).unwrap();
        b.settle("theft", &take(6), &f, &mut r).unwrap();
        let saved = bytes(&b, &r);
        let (mut b2, mut r2): (AcquisitionBook, BlueprintRegistry) =
            serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            b2.settle("theft", &take(6), &f, &mut r2),
            Ok(Settlement::AlreadySettled)
        );
        assert_eq!(
            b2.settle("theft", &take(7), &f, &mut r2),
            Err(Error::DuplicateSettlement)
        );
        assert_eq!(saved, bytes(&b2, &r2));
        for (book, reg) in [(&mut b, &mut r), (&mut b2, &mut r2)] {
            book.settle("border", &exit(2), &f, reg).unwrap();
        }
        assert_eq!(bytes(&b, &r), bytes(&b2, &r2));
    }
}
