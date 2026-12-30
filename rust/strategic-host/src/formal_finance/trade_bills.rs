//! Documentary export finance: the drawer sells a single already-shipped receivable.
//! Public commodity orders paid in cash on departure are not eligible receivables.
use super::{InitialWorld, invalid, private_credit::BankStatus};
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::{MAX_AMOUNT, PaymentLeg}};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct BillBook {
    last_accepted_lot: u64,
    live: BTreeMap<u64, Bill>,
    by_bank: BTreeMap<String, Turnover>,
}
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Bill {
    bank: String, drawer: String, opened: i64, maturity: i64,
    principal: i64, charge: i64, last_sale: i64, assigned_claim: bool,
}
/// Totals of posted cash plus realized principal impairment; one row per registered bank.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Turnover { issued: i128, repaid: i128, interest: i64, loss: i64 }

impl BillBook {
    pub(super) fn empty(&self) -> bool { self.last_accepted_lot == 0 }
    pub(super) fn exposed(&self, bank: &str) -> bool { self.live.values().any(|b| b.bank == bank) }
    pub(super) fn income(&self, bank:&str)->i64 { self.by_bank.get(bank).map_or(0, |r| r.interest) }
    pub(super) fn loss(&self, bank:&str)->i64 { self.by_bank.get(bank).map_or(0, |r| r.loss) }
    pub(super) fn add_receipts(&self, bank:&str, sheet:&mut crate::formal_bootstrap::economy_read::BankCreditReconciliation) {
        if let Some(r) = self.by_bank.get(bank) {
            sheet.loans.principal_issued += r.issued;
            sheet.loans.principal_repaid += r.repaid;
            sheet.discounted_bill_principal_net += r.issued - r.repaid;
            sheet.discounted_bill_interest += i128::from(r.interest);
            sheet.loans.interest_received += i128::from(r.interest);
        }
    }
}
#[derive(Clone, Copy)]
enum Recovery { Sale(i64), Indemnity, Endorsement }
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn unpaid_cargo_bill(&self,lot:u64)->bool {
        self.finance.private_credit.sea_bills.live.contains_key(&lot)
    }

    pub(in crate::formal_bootstrap) fn pending_ocean_bills(&self) -> std::collections::BTreeSet<u64> {
        self.finance.private_credit.sea_bills.live.keys().copied().collect()
    }

    /// Offer only after physical booking and buyer's funded destination order. Merchant endorses
    /// with recourse; only this same drawer's actual named-cargo indemnity may be assigned.
    pub(in crate::formal_bootstrap) fn offer_sea_discount(&mut self, lot:u64, drawer:&str,
        unit:&str, invoice:i64, bid:i64, arrival:i64) -> io::Result<()> {
        let pc = &self.finance.private_credit;
        if lot <= pc.sea_bills.last_accepted_lot || pc.sea_bills.live.len() >= 60 {return Ok(())}
        let holder = self.ledger.default_account(drawer).ok_or_else(||invalid("货主结算账户缺失"))?;
        if invoice <= 0 || bid <= 0 {return Ok(())}
        let now = self.clock.snapshot().total_minutes.max(self.ledger.last_minute());
        let days = (i128::from(arrival.saturating_sub(now).max(0)) + i128::from(MINUTES_PER_DAY)-1) / i128::from(MINUTES_PER_DAY);
        let term = match days { ..=30 => 30, 31..=60 => 60, 61..=90 => 90, _ => return Ok(()) };
        let mut best = None;
        let mut rediscount = None;
        for (id,b) in &pc.banks {
            let Some(bank_org) = self.organization(id) else {continue};
            if bank_org.unit != unit || b.status != BankStatus::Operating || b.capital() <= 0
                || self.crisis_bank_restricted(id) {continue}
            let Some(cash) = b.balance(&self.ledger) else {continue};
            if cash.denomination != holder.denomination || cash.account_id == holder.account_id {continue}
            let exposure:i128 = pc.sea_bills.live.values().filter(|s| s.drawer==drawer && &s.bank==id)
                .map(|s| i128::from(s.principal)).sum();
            let ceiling = (i128::from(b.single_borrower_limit()) - exposure).max(0) as i64;
            let face = bid.min(invoice).min(ceiling)
                .min(b.cash_for_new_risk(cash.available)).min(MAX_AMOUNT-holder.cash);
            if face <= 1 {continue}
            let rate = *rediscount.get_or_insert_with(|| self.rediscount_quote(unit).map_or(500,|(_,r,_)| r.max(500)));
            let Ok(fee) = wwo_sim::trade_credit_v2::discount_amount(face as u64,term,rate) else {continue};
            let advance = face - fee as i64;
            if fee == 0 || advance <= 0 {continue}
            if best.as_ref().is_none_or(|(n,_,_,_):&(i64,i64,String,String)| advance>*n) {
                best=Some((advance,fee as i64,id.clone(),cash.account_id.to_owned()));
            }
        }
        let Some((principal,charge,bank,from))=best else{return Ok(())};
        let target=holder.account_id.to_owned();
        pc.banks[&bank].check_reserve(&self.ledger)?;
        let reference=format!("ocean-bill:{lot}");
        self.ledger.transfer(&format!("{reference}:advance"), &from,&target,principal,now,"loan_issue",&reference)?;
        let pc=&mut self.finance.private_credit;
        pc.sea_bills.by_bank.entry(bank.clone()).or_default().issued+=i128::from(principal);
        pc.sea_bills.live.insert(lot,Bill { bank:bank.clone(), drawer:drawer.to_owned(), principal,charge,
            opened:now, maturity:now/MINUTES_PER_DAY+i64::from(term), last_sale:0, assigned_claim:false });
        pc.sea_bills.last_accepted_lot=lot;
        pc.update_reserve(&mut self.ledger,&bank)
    }

    pub(in crate::formal_bootstrap) fn collect_sea_sale(&mut self,lot:u64,receipt:&str,
        cumulative:i64, proceeds:i64)->io::Result<()> {
        let Some(bill)=self.finance.private_credit.sea_bills.live.get(&lot) else {return Ok(())};
        if cumulative<=bill.last_sale {return Ok(())}
        if self.ledger.payment_party(&format!("sale:{receipt}"),false)!=Some(bill.drawer.as_str()) {
            // A lawful change of title is not a payment to this drawer. Preserve recourse.
            return Ok(())
        }
        self.collect_sea_bill(lot,proceeds,Recovery::Sale(cumulative))
    }
    pub(super) fn settle_sea_recourse(&mut self,day:i64)->io::Result<()> {
        let due:Vec<_>=self.finance.private_credit.sea_bills.live.iter()
            .filter(|(id,_)|day.rem_euclid(7) as u64==**id%7)
            .map(|(&id,b)|(id,b.maturity)).collect();
        for (id,maturity) in due {
            let b=&self.finance.private_credit.sea_bills.live[&id];
            // Only money already paid for this document to its actual drawer can be assigned.
            // Public-voucher claims paid to a destination market can never cover a merchant.
            let reference=format!("freight-lot:{id}");
            let paid=(!b.assigned_claim).then(||self.ledger.default_account(&b.drawer)).flatten()
                .and_then(|d|self.ledger.posted_amount(&format!("marine-claim:{reference}"),
                    crate::formal_ledger::MARINE_MUTUAL,d.account_id,"marine_claim",&reference));
            if let Some(amount)=paid { self.collect_sea_bill(id,amount,Recovery::Indemnity)?; }
            if day>=maturity && self.finance.private_credit.sea_bills.live.contains_key(&id) {
                self.collect_sea_bill(id,MAX_AMOUNT,Recovery::Endorsement)?;
            }
        }
        Ok(())
    }
    fn collect_sea_bill(&mut self, lot:u64, limit:i64, recovery:Recovery)->io::Result<()> {
        let pc=&self.finance.private_credit;
        let b=pc.sea_bills.live[&lot].clone();
        let bank=&pc.banks[&b.bank];
        let cash=bank.balance(&self.ledger).ok_or_else(||invalid("票据持有行账户不存在"))?;
        let drawer=self.ledger.default_account(&b.drawer).map(|d| (d.account_id.to_owned(),d.available));
        let available=drawer.as_ref().map_or(0,|d| d.1).min(limit).min(MAX_AMOUNT-cash.cash);
        let principal=b.principal.min(available);
        let interest=b.charge.min(available-principal).min(MAX_AMOUNT-bank.interest_received);
        let finality=matches!(recovery,Recovery::Endorsement);
        let loss=if finality { b.principal-principal } else {0};
        if bank.principal_written_off > MAX_AMOUNT-loss {return Err(invalid("银行核销额超限"))}
        bank.check_reserve(&self.ledger)?;
        let reference=format!("ocean-bill:{lot}");
        let batch=match recovery { Recovery::Sale(n)=>format!("{reference}:sale:{n}"),
            Recovery::Indemnity=>format!("{reference}:indemnity"), Recovery::Endorsement=>format!("{reference}:endorsement") };
        let principal_id=format!("{batch}:principal");
        let interest_id=format!("{batch}:interest");
        if let Some(drawer)=drawer.filter(|_|principal+interest>0) {
            let legs=[PaymentLeg{id:&principal_id,from:&drawer.0,to:&bank.account,amount:principal,
                    kind:"loan_repayment",reference:&reference},
                PaymentLeg{id:&interest_id,from:&drawer.0,to:&bank.account,amount:interest,
                    kind:"bill_discount_interest",reference:&reference}];
            let legs:Vec<_>=legs.into_iter().filter(|l|l.amount>0).collect();
            let now=self.clock.snapshot().total_minutes.max(self.ledger.last_minute());
            self.ledger.batch_payment(&batch,&legs,now,&BTreeMap::new())?;
        }
        let pc=&mut self.finance.private_credit;
        let bank=pc.banks.get_mut(&b.bank).unwrap();
        bank.interest_received+=interest;
        bank.principal_written_off+=loss;
        let sum=pc.sea_bills.by_bank.get_mut(&b.bank).unwrap();
        sum.repaid+=i128::from(principal);
        sum.interest+=interest;
        sum.loss+=loss;
        if finality || principal==b.principal && interest==b.charge {
            pc.sea_bills.live.remove(&lot);
        } else {
            let line=pc.sea_bills.live.get_mut(&lot).unwrap();
            line.principal-=principal; line.charge-=interest;
            match recovery { Recovery::Sale(n)=>line.last_sale=n, Recovery::Indemnity=>line.assigned_claim=true,
                Recovery::Endorsement=>unreachable!() }
        }
        pc.update_reserve(&mut self.ledger,&b.bank)
    }
    pub(super) fn validate_sea_bills(&self)->io::Result<()> {
        let pc=&self.finance.private_credit;
        let book=&pc.sea_bills;
        if (book.last_accepted_lot==0) != book.by_bank.is_empty() || book.live.len()>60 || book.by_bank.len()>pc.banks.len() || book.live.iter().any(|(&id,b)| {
            id==0 || id>book.last_accepted_lot || b.opened<0 || b.opened>self.clock.snapshot().total_minutes
            || !matches!(b.maturity.checked_sub(b.opened/MINUTES_PER_DAY),Some(30|60|90))
            || !book.by_bank.contains_key(&b.bank) || pc.banks.get(&b.bank).is_none_or(|bank|bank.status==BankStatus::Closed) || b.drawer.is_empty() || b.last_sale<0
            || !(0..=MAX_AMOUNT).contains(&b.principal) || !(0..=MAX_AMOUNT-b.principal).contains(&b.charge)
            || b.principal+b.charge==0
        }) || book.by_bank.iter().any(|(id,t)| {
            let live:i128=book.live.values().filter(|b| &b.bank==id).map(|b|i128::from(b.principal)).sum();
            pc.banks.get(id).is_none_or(|bank| self.ledger.ocean_bill_receipts(&bank.account)
                != [t.issued,t.repaid,i128::from(t.interest)])
            || t.issued>i128::from(book.last_accepted_lot)*i128::from(MAX_AMOUNT) || t.issued<=0 || t.repaid<0 || t.repaid>t.issued
            || !(0..=MAX_AMOUNT).contains(&t.loss) || !(0..=MAX_AMOUNT).contains(&t.interest)
            || t.issued-t.repaid!=live+i128::from(t.loss)
        }) {return Err(invalid("海运汇票本息与往来账不符"))}
        Ok(())
    }
}
