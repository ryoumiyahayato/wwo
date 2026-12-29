//! Weekly settlements are obligations of the firm. Capital rights survive a
//! change of management. Budget institutions retain their operating surplus.
use super::{InitialWorld, MINUTES_PER_DAY};
use crate::{formal_ledger::PaymentLeg, org_core::Distribution};
use std::{collections::BTreeMap, io};

impl InitialWorld {
    pub(super) fn settle_company_distributions(&mut self, day: u32) -> io::Result<()> {
        if day == 0 || day % 7 != 0 { return Ok(()); }
        let minute = self.clock.snapshot().total_minutes;
        let start = i64::from(day) - 6;
        let debtors = self.finance.private_credit.loans().filter(|loan| !loan.closed)
            .map(|loan| loan.borrower_account.clone()).collect::<std::collections::BTreeSet<_>>();
        // The earnings carry and the ledger's last distribution minute exclude
        // paid-in capital, frozen funds and a second charge after restoring.
        let declared: Vec<_> = self.enterprises.equity.iter().filter_map(|(id, equity)| {
            let (from, available) = self.distribution_room(id, minute)?;
            if debtors.contains(&from) || equity.shares.is_empty() { return None; }
            let earned = self.ledger.operating_result(&from, start);
            let amount = i128::from(available).min(earned.max(0) / 2) as i64;
            if amount == 0 || equity.shares.iter().any(|(owner, &share)| {
                let Some(to) = self.ledger.equity_account(owner) else { return true };
                let due = (i128::from(amount) * i128::from(share) + 9_999) / 10_000;
                from == to.account_id || self.ledger.room_for_receipt(to.account_id)
                    .is_none_or(|room| i128::from(room) < due)
            }) { return None; }
            Some((id.clone(), amount))
        }).collect();
        for (id, amount) in declared { self.post_company_dividend(&id, amount)?; }

        // Industrial workers are paid to their market's worker cohort in the
        // shift ledger. A shop has a named payroll instead. It must have
        // actually paid a wage during this period to give anyone a share.
        let shops = self.organizations().filter(|o| o.is_merchant() &&
            self.org_registry.reporting_row(&o.id).is_some_and(|r| r.charter().distribution == Distribution::ProfitSharing))
            .filter_map(|o| Some((o.id.clone(), o.firm.clone()?))).collect::<Vec<_>>();
        for (id, firm) in shops {
            let Some((from, available)) = self.earned_surplus(&id, minute) else { continue };
            if debtors.contains(&from) { continue; }
            let total = i128::from(available).min(self.ledger.operating_result(&from, start) / 2);
            if total <= 0 { continue; }
            let mut wages = BTreeMap::<String, i128>::new();
            for r in self.ledger.personal_receipts(&firm).take_while(|r| r.minute >= start * MINUTES_PER_DAY) {
                if r.incoming || r.kind != "wage" { continue; }
                if let Some(worker) = self.ledger.payment_party(r.id, false).filter(|p| p.starts_with("person:")) {
                    let beneficiary = self.estate_owner(worker);
                    *wages.entry(beneficiary.to_owned()).or_default() += i128::from(r.amount);
                }
            }
            let paid: i128 = wages.values().sum();
            if paid <= 0 { continue; }
            let batch = format!("work-share:{id}:{day}");
            let mut credited = 0;
            let mut cumulative = 0;
            let mut entries = Vec::new();
            for (holder, weight) in wages {
                cumulative += weight;
                let due = (total * cumulative / paid) as i64 - credited;
                if due == 0 { continue; }
                let Some(to) = self.ledger.equity_account(&holder) else { break };
                if from == to.account_id || self.ledger.room_for_receipt(to.account_id).is_none_or(|r| r < due) {
                    break;
                }
                entries.push((format!("{batch}:{holder}"), to.account_id.to_owned(), due));
                credited += due;
            }
            if i128::from(credited) == total {
                let legs = entries.iter().map(|(key, to, amount)| PaymentLeg {
                    id: key, from: &from, to, amount: *amount, kind: "dividend", reference: &id,
                }).collect::<Vec<_>>();
                self.ledger.batch_payment(&batch, &legs, minute, &BTreeMap::new())?;
            }
        }
        Ok(())
    }
}
