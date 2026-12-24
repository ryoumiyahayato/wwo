//! Settled contract detail and journal finality have different horizons.
//! An arbitrary external instruction requires its exact spent key even after
//! its financial detail expires; a stale order is never paid a second time.
use super::*;
use crate::formal_bootstrap::economy_read::BankCreditReconciliation;
use std::collections::BTreeSet;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::formal_bootstrap::finance) struct ClearingArchive {
    spent: BTreeSet<String>,
    // Independent gross contractual obligations. Compare to actual finalized
    // journal cash plus open-window receipts; never infer income from balances.
    count: BTreeMap<String,u64>,
    signed: BTreeMap<String,[i128;2]>,
    // Per account / posting kind, gross debit and credit, not just net.
    cash: BTreeMap<String, BTreeMap<String, [i128; 2]>>,
    // Per dealer/issuing authority: count, principal returned and earned charge.
    endorsements: BTreeMap<String, BTreeMap<String, [i128; 3]>>,
}
impl Contract {
    pub(super) fn final_minute(&self) -> Option<i64> {
        match self { Self::Draft { collected, .. } => *collected, Self::Remittance { opened, .. } => Some(*opened) }
    }
}
impl ClearingArchive {
    pub(super) fn spent(&self, id: &str) -> bool { self.spent.contains(id) }
    pub(in crate::formal_bootstrap::finance) fn incoming(&self, account: &str, kind: &str) -> i128 {
        self.cash.get(account).and_then(|rows| rows.get(kind)).map_or(0, |p| p[1])
    }
    pub(in crate::formal_bootstrap::finance) fn add_sheet(&self, account: &str, s: &mut BankCreditReconciliation) {
        if let Some(kinds) = self.cash.get(account) {
            for (kind, &[outgoing, incoming]) in kinds {
                let net = incoming - outgoing;
                match kind.as_str() {
                    "loan_issue" => { s.loans.principal_issued -= net; s.discounted_bill_principal_net -= net; }
                    "loan_repayment" => { s.loans.principal_repaid += net; s.discounted_bill_principal_net -= net; }
                    "bill_discount_interest" => { s.loans.interest_received += net; s.discounted_bill_interest += net; }
                    "fx_fee" => s.remittance_fees += net,
                    _ => s.other_settlements_net += net,
                }
            }
        }
    }
    pub(super) fn validate(&self, world:&InitialWorld, accrued:&mut BTreeMap<String,i128>)->io::Result<()> {
        let credit=&world.finance.private_credit;
        let bad=||invalid("invalid clearing finality carry");
        if self.spent.iter().any(|id| !local_id(id) || id.len()>100 || credit.clearings.contains_key(id)) { return Err(bad()); }
        // No possible valid legacy archive can exceed this bound.
        let cap=(self.spent.len() as i128)*i128::from(MAX_AMOUNT);
        if self.count.keys().any(|bank|!credit.banks.contains_key(bank)) ||
            self.count.values().map(|n|u128::from(*n)).sum::<u128>()!=self.spent.len() as u128 {return Err(bad());}
        let mut gross=BTreeMap::<String,[i128;2]>::new();
        let mut sums=BTreeMap::<&str,[i128;2]>::new();
        for (account, kinds) in &self.cash {
            if world.ledger.room_for_receipt(account).is_none() || kinds.is_empty() { return Err(bad()); }
            for (kind, &[out, inc]) in kinds {
                if !matches!(kind.as_str(),"loan_issue"|"loan_repayment"|"bill_discount_interest"|"asset_trade"|"service_fee"|"fx_principal"|"fx_fee")
                    || out.min(inc)<0 || out.max(inc)>cap*2 || out+inc==0 {return Err(bad());}
                let n=sums.entry(kind).or_default();
                n[0]=n[0].checked_add(out).ok_or_else(bad)?; n[1]=n[1].checked_add(inc).ok_or_else(bad)?;
                if n[0].max(n[1])>cap*2 {return Err(bad());}
            }
        }
        if sums.values().any(|p| p[0]!=p[1]) {return Err(bad());}
        for (kind,p) in &sums {gross.insert((*kind).to_owned(),*p);}
        for row in credit.flows.values().filter(|f|f.institution_receipt() && self.spent.contains(&f.reference)) {
            if !(1..=MAX_AMOUNT).contains(&row.amount) || !row.id.starts_with(&format!("private_credit:institution:{}:",row.reference)) {return Err(bad());}
            let p=gross.entry(row.kind.clone()).or_default();
            for n in p { *n=n.checked_add(i128::from(row.amount)).ok_or_else(bad)?; }
        }
        if gross!=self.signed {return Err(bad());}
        let mandates=world.rediscount_mandates();
        let mut total=0i128;
        for (bank, authorities) in &self.endorsements {
            let mandate=world.organization(bank).and_then(|o|mandates.get(&o.unit));
            if authorities.is_empty() || !credit.banks.contains_key(bank) { return Err(bad()); }
            for (issuer, &[count, principal, fee]) in authorities {
                if mandate!=Some(issuer) || count<=0 || count>self.spent.len() as i128 || principal<count || principal>count*i128::from(MAX_AMOUNT)
                    || fee<count || fee>i128::from(MAX_AMOUNT) {return Err(bad());}
                total+=count;
                *accrued.entry(bank.clone()).or_default()+=fee;
            }
        }
        if total>self.spent.len() as i128 {return Err(bad());}
        Ok(())
    }
}
use super::super::private_credit::PrivateCredit;
impl PrivateCredit {
    pub(in crate::formal_bootstrap) fn migrate_clearing_history(&mut self)->io::Result<()> {
        self.closed_clearing = self.clearings.iter().filter_map(|(id,c)|Some((c.final_minute()?,id.clone()))).collect();
        self.trim_clearing_history()
    }
    pub(super) fn trim_clearing_history(&mut self)->io::Result<()> {
        while self.closed_clearing.len()>60 {
            let (_,id)=self.closed_clearing.pop_first().unwrap();
            let c=self.clearings.remove(&id).ok_or_else(||invalid("missing final clearing"))?;
            let account=&self.banks.get(c.bank()).ok_or_else(||invalid("missing finalized institution"))?.account;
            let rows=c.flows(&id,account)?;
            for f in rows {
                if self.flows.get(&f.id)!=Some(&f) {return Err(invalid("clearing close differs from posted cash"));}
                let n=self.clearing_archive.signed.entry(f.kind).or_default();
                n[0]+=i128::from(f.amount); n[1]+=i128::from(f.amount);
            }
            *self.clearing_archive.count.entry(c.bank().to_owned()).or_default()+=1;
            if let Contract::Draft{bank,opened,term,collected:Some(_),endorsement:Some(w),..}=c {
                let charge=w.fee(opened/MINUTES_PER_DAY+i64::from(term))?;
                let p=self.clearing_archive.endorsements.entry(bank).or_default().entry(w.issuer).or_default();
                p[0]+=1; p[1]+=i128::from(w.principal); p[2]+=i128::from(charge);
            }
            self.clearing_archive.spent.insert(id);
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn retain_finance_flow(&self, row:&Cashflow)->bool {
        !row.institution_receipt() || !self.clearing_archive.spent(&row.reference)
    }
    pub(in crate::formal_bootstrap) fn finish_clearing_cash(&mut self, ledger:&crate::formal_ledger::Ledger) {
        // Shared/disputed batches stay in both journals until the ledger itself
        // retires them. Never summarize a receipt while it can still be reversed.
        let a=&mut self.clearing_archive;
        self.flows.retain(|id,row| {
            if !row.institution_receipt() || !a.spent.contains(&row.reference) || ledger.payment_minute(id).is_some() {return true;}
            for (account,side) in [(&row.from,0),(&row.to,1)] {
                a.cash.entry(account.clone()).or_default().entry(row.kind.clone()).or_default()[side]+=i128::from(row.amount);
            }
            false
        });
    }
}
