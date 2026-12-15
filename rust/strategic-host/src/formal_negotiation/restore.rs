//! Reconcile the saved journal against the ledger and constitutional history.
//! Rebuild deadlines, credit and each witness's unspent evidence from facts.
use super::*;
use crate::formal_save::{field, lookup, map, typed_int, typed_map};
use serde_json::{json, Value};

fn ledger_rows<'a>(header: &'a [Value], key: &str) -> io::Result<BTreeMap<&'a str, &'a Value>> {
    let rows = lookup(header, key).map(map).transpose()?.unwrap_or_default();
    Ok(rows.iter().filter_map(|pair| {
        let id = pair[0].as_str().filter(|id| id.starts_with(PREFIX))?;
        Some((id, &pair[1]))
    }).collect())
}

fn check_batch(
    batches: &mut BTreeMap<&str, &Value>, id: &str, minute: i64,
    payments: &[String], release: Option<(String, i64)>,
) -> io::Result<()> {
    let row = batches.remove(id).ok_or_else(|| invalid("missing negotiation batch"))?;
    let fields = map(row)?;
    if field(fields, "minute")? != &typed_int(minute)
        || field(fields, "transactions")? != &json!(["array", payments])
        || field(fields, "releases")? != &typed_map(release.into_iter().map(|(k, v)| (k, typed_int(v)))) {
        return Err(invalid("negotiation batch differs from agreement"));
    }
    Ok(())
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn restore_negotiations(
        &mut self, saved: NegotiationBook, ledger: &Value,
    ) -> io::Result<()> {
        let header = map(ledger)?;
        let mut holds = ledger_rows(header, "r1_reservations")?;
        let mut batches = ledger_rows(header, "payment_batches")?;
        let now = self.clock.snapshot().total_minutes;
        let mut seen = BTreeSet::new();
        for (id, agreement) in saved.deals {
            let people = agreement.parties();
            if id == 0 || people[0] == people[1] || !(0..=now).contains(&agreement.minute)
                || people.iter().any(|&person| !self.identities.contains_key(person))
                || agreement.endorsements.iter().any(|(a, b)| a == b || !people.contains(&a.as_str()) || !people.contains(&b.as_str())) {
                return Err(invalid("invalid negotiation parties or time"));
            }
            if let Some(order)=&agreement.command {
                use crate::formal_bootstrap::army::ArmyMandate;
                use crate::formal_clock::MINUTES_PER_DAY;
                if !self.armies().contains_key(&order.unit) || self.political_organization(&order.employer).is_none()
                    || !agreement.obligations.is_empty() || !agreement.spent_breaches.is_empty()
                    || agreement.requested_cash != 0
                    || order.service_days > (agreement.minute / MINUTES_PER_DAY) as u64
                    || match order.mandate {
                        ArmyMandate::Appoint => order.service_days==0,
                        ArmyMandate::March(cell) => !cell.is_valid() || !matches!(cell.size_km,5|25|50),
                    }
                    || order.arrears_due.is_some_and(|due|due<0 || due>agreement.minute/MINUTES_PER_DAY
                        || agreement.minute/MINUTES_PER_DAY-due>=30
                        || self.military_breach_spent(&agreement.proposer,&order.employer,due)) {
                    return Err(invalid("invalid settled military command"));
                }
            }
            let reference = negotiation_reference(id);
            let accounts = agreement.accounts(&self.ledger)?;
            if let Some(paid) = agreement.settled_cash {
                if paid != agreement.payments() || paid.iter().any(|n| !(0..=MAX_AMOUNT).contains(n))
                    || !self.ledger.before_window(agreement.minute)
                    || agreement.obligations.iter().any(|p| p.record.status == PromiseStatus::Pending) {
                    return Err(invalid("invalid settled agreement"));
                }
            }
            let mut payments = Vec::new();
            for (i, amount) in agreement.payments().into_iter().enumerate() {
                if amount == 0 { continue; }
                let side = if i == 0 { "offered" } else { "requested" };
                let tx = format!("{reference}:{side}");
                if agreement.settled_cash.is_some() {
                    if self.ledger.payment(&tx).is_some() { return Err(invalid("duplicate settled cash")); }
                } else if !self.ledger.has_payment(&tx, &accounts[i], &accounts[1-i], amount, KIND, &reference) {
                    return Err(invalid("negotiated cash does not match receipt"));
                }
                payments.push(tx);
            }
            if agreement.settled_cash.is_none() {
                check_batch(&mut batches, &reference, agreement.minute, &payments, None)?;
            }
            for obligation in &agreement.obligations {
                let r = &obligation.record;
                let terms = &r.terms;
                let i = usize::from(r.promisor == people[1]);
                let gov = self.regime_government(&r.organization).ok_or_else(|| invalid("unknown promise government"))?;
                let cursor = obligation.records_before;
                if terms.id == 0 || !seen.insert(terms.id) || !terms.valid_at_issue(agreement.minute)
                    || r.issued_minute != agreement.minute || r.promisor != people[i] || r.beneficiary != people[1-i]
                    || !(0..=MAX_AMOUNT).contains(&obligation.guarantee)
                    || terms.witnesses.iter().any(|p| !self.identities.contains_key(p))
                    || terms.condition != reference && self.historical_event_definition(&terms.condition).is_none()
                    || self.political_organization(&r.organization).is_none()
                    || cursor > gov.records.len() || gov.founded_minute > r.issued_minute
                    || cursor > 0 && gov.records[cursor-1].minute > r.issued_minute
                    || gov.records.get(cursor).is_some_and(|entry| entry.minute < r.issued_minute)
                    || terms.power != Power::Vote && (!matches!(terms.subject.as_str(), "leader" | "minister")
                        || !self.held_office_at(&r.organization, &r.promisor, r.issued_minute, Some(cursor))) {
                    return Err(invalid("invalid saved negotiation promise"));
                }
                let trigger = self.activation(id, r);
                let proof = trigger.and_then(|at| self.ratification(obligation, at));
                let due = terms.due_minute;
                let valid = match r.status {
                    PromiseStatus::Pending => now <= due && obligation.ratification.is_none(),
                    PromiseStatus::Fulfilled => proof.is_some() && obligation.ratification == proof,
                    PromiseStatus::Defaulted | PromiseStatus::Expired => now > due && proof.is_none()
                        && obligation.ratification.is_none() && trigger.is_some() == (r.status == PromiseStatus::Defaulted),
                };
                if !valid { return Err(invalid("negotiation outcome lacks matching world history")); }
                let amount = obligation.guarantee;
                if r.status == PromiseStatus::Pending && amount > 0 {
                    let key = obligation.hold();
                    let row = holds.remove(key.as_str()).ok_or_else(|| invalid("missing negotiation guarantee"))?;
                    let fields = map(row)?;
                    if field(fields, "account_id")? != &accounts[i] || field(fields, "amount")? != &typed_int(amount) {
                        return Err(invalid("negotiation guarantee differs from reservation"));
                    }
                }
                if r.status == PromiseStatus::Defaulted {
                    if amount > 0 && agreement.settled_cash.is_some() {
                        if !self.ledger.before_window(due + 1) || self.ledger.payment(&obligation.payout()).is_some() {
                            return Err(invalid("invalid settled default payment"));
                        }
                    } else if amount > 0 {
                        let tx = obligation.payout();
                        if !self.ledger.has_payment(&tx, &accounts[i], &accounts[1-i], amount, KIND, &reference) {
                            return Err(invalid("missing negotiation guarantee payment"));
                        }
                        check_batch(&mut batches, &tx, due + 1, std::slice::from_ref(&tx), Some((obligation.hold(), amount)))?;
                    }
                    let pending = PromiseRecord { status: PromiseStatus::Pending, ..r.clone() };
                    let breach = breach_at(&pending, self.negotiation_credit(&r.promisor), due + 1, trigger.unwrap())
                        .ok_or_else(|| invalid("invalid saved breach"))?;
                    self.negotiations.apply_breach(breach);
                }
            }
            self.negotiations.insert(id, agreement);
        }
        if !holds.is_empty() || !batches.is_empty() { return Err(invalid("orphan negotiation ledger entry")); }
        // Deal IDs need not follow chronological order.
        for agreement in self.negotiations.deals.values() {
            for (owner, id) in &agreement.spent_breaches {
                let proof = self.negotiations.evidence.get_mut(owner).and_then(|rows| rows.remove(id))
                    .ok_or_else(|| invalid("missing or repeated breach evidence"))?;
                let parties = agreement.parties();
                let i = usize::from(owner == parties[1]);
                if owner != parties[i] || proof.defaulter != parties[1-i]
                    || !(proof.collected_minute..proof.expires_minute).contains(&agreement.minute) {
                    return Err(invalid("invalid or repeated breach evidence"));
                }
            }
        }
        Ok(())
    }
}
