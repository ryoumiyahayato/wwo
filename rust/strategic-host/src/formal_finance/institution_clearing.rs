//! Registered institutions use the native bank and ledger; contracts are not parallel cash balances.
use super::{invalid, local_id, InitialWorld, MINUTES_PER_DAY};
use super::private_credit::{BankStatus, Cashflow};
use crate::formal_ledger::{PaymentLeg, MAX_AMOUNT};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[path = "rediscount.rs"]
mod window;
#[path = "clearing_archive.rs"]
mod finality;
pub(super) use finality::ClearingArchive;
use window::Endorsement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstitutionKind { Bank, Guild }
#[derive(Clone, Copy, Debug)]
pub struct ReservePosition {
    pub kind: InstitutionKind, pub minimum_ratio_bp: u16, pub deposits: i64,
    pub cash: i64, pub held: i64, pub required: i64, pub available: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Contract {
    Draft { bank: String, from: String, to: String, face: i64, term: u16, rate: u16,
        opened: i64, collected: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")] endorsement: Option<Endorsement> },
    Remittance { bank: String, from: String, to: String, principal: i64, rate: u16, opened: i64 },
}
impl Contract {
    fn bank(&self) -> &str {
        match self { Self::Draft {bank,..} | Self::Remittance {bank,..} => bank }
    }
    pub(super) fn unmatured_for(&self, id: &str) -> bool {
        matches!(self, Self::Draft{bank, collected:None,..} if bank == id)
    }
    fn flows(&self, id: &str, account: &str) -> io::Result<Vec<Cashflow>> {
        if !local_id(id) || id.len()>100 { return Err(invalid("invalid clearing identifier")); }
        let mut rows = Vec::new();
        let mut add = |suffix:&str, from:&str, to:&str, amount:i64, minute:i64, kind:&str| {
            if amount != 0 { rows.push(Cashflow {id:format!("private_credit:institution:{id}:{suffix}"),
                from:from.into(),to:to.into(),amount,minute,kind:kind.into(),reference:id.into(),external_order:false}); }
        };
        match self {
            Self::Draft{from,to,face,term,rate,opened,collected,endorsement,..} => {
                if !(1..=MAX_AMOUNT).contains(face) || !matches!(term,30|60|90) || from==to || from==account || to==account
                    || !(0..=MAX_AMOUNT).contains(opened) {return Err(invalid("invalid covered acceptance terms"));}
                let fee=wwo_sim::trade_credit_v2::discount_amount(*face as u64,u32::from(*term),*rate)
                    .map_err(|_|invalid("invalid commercial discount rate"))? as i64;
                add("advance",account,to,*face-fee,*opened,"loan_issue");
                let due = opened/MINUTES_PER_DAY + i64::from(*term);
                let counter = super::banknotes::window_counter();
                let (advance, charge) = if let Some(w) = endorsement {
                    let charge = w.fee(due)?;
                    if w.minute < *opened || w.issuer.is_empty()
                        || i128::from(w.principal + charge) * 10 > i128::from(*face-fee) * 8 {
                        return Err(invalid("invalid rediscount endorsement"));
                    }
                    add("rediscount", &counter,account,w.principal,w.minute,"asset_trade");
                    (w.principal,charge)
                } else { (0,0) };
                if let Some(minute)=collected {
                    if minute / MINUTES_PER_DAY < opened/MINUTES_PER_DAY + i64::from(*term) {
                        return Err(invalid("acceptance collected before maturity"));
                    }
                    add("principal",from,account,*face-fee-advance-charge,*minute,"loan_repayment");
                    if let Some(w) = endorsement {
                        add("window_return",from,&counter,advance,*minute,"asset_trade");
                        add("window_charge",from,&format!("account:treasury:{}",w.issuer),charge,*minute,"service_fee");
                    }
                    add("interest",from,account,fee,*minute,"bill_discount_interest");
                }
            },
            Self::Remittance{from,to,principal,rate,opened,..}=>{
                if !(1..=MAX_AMOUNT).contains(principal) || *rate>10_000 || from==to || from==account || to==account
                    || !(0..=MAX_AMOUNT).contains(opened) {return Err(invalid("invalid transfer instruction"));}
                let fee=(i128::from(*principal)*i128::from(*rate)/10_000) as i64;
                add("remit",from,to,*principal,*opened,"fx_principal");
                add("fee",from,account,fee,*opened,"fx_fee");
            }
        }
        Ok(rows)
    }
}
fn leg(row:&Cashflow)->PaymentLeg<'_> {
    PaymentLeg{id:&row.id,from:&row.from,to:&row.to,amount:row.amount,kind:&row.kind,reference:&row.reference}
}
impl InitialWorld {
    /// Merchant and AI command entry. A holder cannot debit someone else's
    /// acceptance without its mandate, or write an order for an unrelated bank.
    pub fn submit_merchant_clearing(&mut self, order: super::PrivateFinanceOrder,
        merchant_actor: &str, bank_actor: &str, acceptor_actor: Option<&str>) -> io::Result<()> {
        use crate::org_core::OrgAction::BorrowOrTransferAsset;
        use super::PrivateFinanceOrder::{DiscountCoveredBill, RemitAcrossRegions};
        let permitted = |org: &str, actor: &str| self.org_can_act(org, actor, BorrowOrTransferAsset);
        let allowed = match &order {
            DiscountCoveredBill { bank, acceptor, holder, .. } =>
                permitted(holder, merchant_actor) && permitted(bank, bank_actor)
                && acceptor_actor.is_some_and(|actor| permitted(acceptor, actor)),
            RemitAcrossRegions { bank, payer, .. } =>
                acceptor_actor.is_none() && permitted(payer, merchant_actor) && permitted(bank, bank_actor),
            _ => false,
        };
        if !allowed { return Err(invalid("票据或汇款缺少相应主体的经办授权")); }
        self.apply_private_finance_order(order)
    }
    pub(in crate::formal_bootstrap) fn has_institution_clearing(&self, id: &str) -> bool {
        self.finance.private_credit.clearings.contains_key(id) || self.finance.private_credit.clearing_archive.spent(id)
    }

    pub fn institution_reserves(&self, id: &str) -> Option<ReservePosition> {
        let bank=self.finance.private_credit.banks.get(id)?;
        let cash=bank.balance(&self.ledger)?;
        let guild=self.chamber(id).is_some_and(|c|c.charter==super::super::organization_registration::chambers::Charter::Guild);
        Some(ReservePosition{kind:if guild {InstitutionKind::Guild}else{InstitutionKind::Bank},
            minimum_ratio_bp:bank.policy.reserve_bp,deposits:bank.deposit_total(),cash:cash.cash,
            held:cash.reserved,required:bank.reserve_commitment(),available:cash.available})
    }
    pub(in crate::formal_bootstrap) fn institution_order(&self,id:&str,bank:&str) -> io::Result<String> {
        if self.has_institution_clearing(id) {return Err(invalid("duplicate clearing order"));}
        let b=self.finance.private_credit.banks.get(bank).ok_or_else(||invalid("unknown institution"))?;
        if b.status!=BankStatus::Operating || b.capital()<=0 || self.crisis_bank_restricted(bank) {
            return Err(invalid("institution unavailable for new business"));
        }
        b.check_reserve(&self.ledger)?;
        Ok(b.account.clone())
    }
    fn clearing_party(&self,org:&str)->io::Result<(String,String)> {
        let org=self.organization(org).ok_or_else(||invalid("unregistered clearing party"))?;
        let firm=org.firm.as_deref().ok_or_else(||invalid("clearing party needs an operating firm"))?;
        let balance=self.ledger.default_account(firm).ok_or_else(||invalid("firm has no settlement account"))?;
        let region=org.site.as_deref().and_then(|_|self.credit_plant(&org.id).ok()).and_then(|p|self.credit_center(p).ok())
            .unwrap_or_else(||org.place.clone());
        Ok((balance.account_id.into(),region))
    }
    fn clearing_terms_for_party(&self, org: &str) -> Option<(String, u16)> {
        self.clearing_currency_terms(&self.organization(org)?.unit)
    }

    /// Covered private acceptance; reserves the acceptor's funds and buys only from the named holder.
    pub fn discount_covered_bill(&mut self,id:&str,bank:&str,acceptor:&str,holder:&str,face:i64,term:u16,rate:u16)->io::Result<()> {
        let account=self.institution_order(id,bank)?;
        if bank==acceptor || bank==holder {return Err(invalid("self discount is not permitted"));}
        if rate > 10_000 { return Err(invalid("invalid commercial discount rate")); }
        let (from,_) = self.clearing_party(acceptor)?;
        let (to,_) = self.clearing_party(holder)?;
        let risk = [bank, acceptor, holder].into_iter()
            .filter_map(|org| self.clearing_terms_for_party(org).map(|(_, bp)| bp))
            .max().unwrap_or_default();
        // Fix the actual rate in the accepted draft. Collection remains
        // at these agreed terms, not whatever rate a later crisis produces.
        let floor = self.organization(bank).and_then(|o| self.rediscount_quote(&o.unit))
            .map_or(0, |(_, rate, _)| rate);
        let rate = rate.max(floor).saturating_add(risk).min(10_000);
        let opened=self.clock.snapshot().total_minutes;
        let c=Contract::Draft {bank:bank.into(),from:from.clone(),to,face,term,rate,opened,collected:None,endorsement:None};
        let rows=c.flows(id,&account)?;
        let institution = &self.finance.private_credit.banks[bank];
        if institution.balance(&self.ledger).is_none_or(|cash|
            rows.first().is_none_or(|advance| advance.amount > institution.cash_for_new_risk(cash.available))) {
            return Err(invalid("discount exceeds usable bank reserve"));
        }
        self.ledger.buy_covered_draft(id,&from,face,&leg(&rows[0]),opened)?;
        self.post_institution(id,bank,c,rows)
    }
    /// Same-denomination interregional transfer; the fee is paid separately by the originator.
    pub fn remit_across_regions(&mut self,id:&str,bank:&str,payer:&str,payee:&str,principal:i64,rate:u16)->io::Result<()> {
        let account=self.institution_order(id,bank)?;
        let (from,origin)=self.clearing_party(payer)?;
        let (to,destination)=self.clearing_party(payee)?;
        if origin.is_empty() || destination.is_empty() || origin==destination || payer==bank || payee==bank {
            return Err(invalid("interregional order requires distinct regions and counterparties"));
        }
        if rate > 10_000 { return Err(invalid("invalid transfer instruction")); }
        let terms = [payer, payee, bank].map(|org| self.clearing_terms_for_party(org));
        let foreign = terms.iter().flatten().map(|(id, _)| id).next().is_some_and(|first| {
            terms.iter().flatten().any(|(id, _)| id != first)
        });
        let risk = if foreign {
            terms.iter().flatten().map(|(_, bp)| *bp).max().unwrap_or_default()
        } else { 0 };
        // Settlement remains in the original denomination: only the funded
        // service fee changes; the recipient is credited the same principal.
        let rate = rate.saturating_add(risk).min(10_000);
        let opened=self.clock.snapshot().total_minutes;
        let c=Contract::Remittance{bank:bank.into(),from,to,principal,rate,opened};
        let rows=c.flows(id,&account)?;
        let fee=rows.get(1).map_or(0, |r|r.amount);
        if self.finance.private_credit.banks[bank].remittance_fees>MAX_AMOUNT-fee {return Err(invalid("fee balance exceeds limit"));}
        let legs=rows.iter().map(leg).collect::<Vec<_>>();
        self.ledger.batch_payment(&format!("institution-remit:{id}"),&legs,opened,&BTreeMap::new())?;
        self.finance.private_credit.banks.get_mut(bank).unwrap().remittance_fees+=fee;
        self.post_institution(id,bank,c,rows)
    }
    fn post_institution(&mut self,id:&str,bank:&str,c:Contract,rows:Vec<Cashflow>)->io::Result<()> {
        let book=&mut self.finance.private_credit;
        for r in rows {book.flows.insert(r.id.clone(),r);}
        if let Some(minute)=c.final_minute() { book.closed_clearing.insert((minute,id.into())); }
        book.clearings.insert(id.into(),c);
        book.trim_clearing_history()?;
        book.update_reserve(&mut self.ledger,bank)
    }
    pub(super) fn settle_time_drafts(&mut self,day:i64)->io::Result<()> {
        self.settle_sea_recourse(day)?;
        let due:Vec<_>=self.finance.private_credit.clearings.iter().filter_map(|(id,c)|match c {
            Contract::Draft{opened,term,collected:None,..} if opened/MINUTES_PER_DAY+i64::from(*term)<=day=>Some((id.clone(),c.clone())),_=>None
        }).collect();
        for (id,mut c) in due {
            let minute=self.ledger.last_minute().max(day*MINUTES_PER_DAY);
            let Contract::Draft{bank,face,collected,endorsement,from,..}=&mut c else{unreachable!()};
            *collected=Some(minute);
            let (bank,face,window,acceptor)=(bank.clone(),*face,endorsement.clone(),from.clone());
            let b=&self.finance.private_credit.banks[&bank];
            b.check_reserve(&self.ledger)?;
            let rows:Vec<_>=c.flows(&id,&b.account)?.into_iter().filter(|r| r.from == acceptor).collect();
            let income=rows.iter().find(|r| r.kind == "bill_discount_interest").map_or(0,|r|r.amount);
            if b.interest_received>MAX_AMOUNT-income {return Err(invalid("discount income exceeds limit"));}
            if let Some(w) = &window {
                self.preflight_window_return(&w.issuer,w.principal)?;
                self.ledger.treasury_account(&w.issuer)?;
            }
            self.ledger.collect_covered_draft(&id,face,&rows.iter().map(leg).collect::<Vec<_>>(),minute)?;
            if let Some(w) = &window { self.post_window_gold(&w.issuer,w.principal); }
            self.finance.private_credit.banks.get_mut(&bank).unwrap().interest_received+=income;
            self.post_institution(&id,&bank,c,rows)?;
        }
        Ok(())
    }
    /// Older compactors could remove a clearing leg from the credit index
    /// when an unrelated, identically named loan closed. Re-index only an
    /// actual ledger receipt that matches the signed terms in every field.
    /// Never post a transfer on load or backsolve a missing cash leg.
    pub(super) fn restore_clearing_index(&mut self) -> io::Result<()> {
        let credit = &mut self.finance.private_credit;
        for (id, c) in &credit.clearings {
            let Contract::Draft { bank, .. } = c else { continue };
            let account = &credit.banks.get(bank).ok_or_else(|| invalid("unknown acceptance bank"))?.account;
            for row in c.flows(id, account)? {
                if !matches!(row.kind.as_str(), "loan_issue" | "loan_repayment") || credit.flows.contains_key(&row.id) {
                    continue;
                }
                if self.ledger.payment_minute(&row.id) != Some(row.minute)
                    || !self.ledger.has_payment(&row.id, &row.from, &row.to, row.amount, &row.kind, &row.reference) {
                    return Err(invalid("acceptance has no matching historical ledger payment"));
                }
                credit.flows.insert(row.id.clone(), row);
            }
        }
        Ok(())
    }
    pub(super) fn validate_institution_clearing(&self)->io::Result<()> {
        let book=&self.finance.private_credit;
        let mut count=0;
        let mut accrued = BTreeMap::<String,i128>::new();
        book.clearing_archive.validate(self,&mut accrued)?;
        let units = self.rediscount_mandates();
        let mut holds=BTreeMap::new();
        for (id,c) in &book.clearings {
            let b=book.banks.get(c.bank()).ok_or_else(||invalid("unknown institution in clearing"))?;
            if let Contract::Draft{endorsement:Some(w),opened,term,..}=c {
                let eligible = self.organization(c.bank()).and_then(|org| units.get(&org.unit));
                if eligible != Some(&w.issuer) { return Err(invalid("unknown domestic rediscount authority")); }
                *accrued.entry(c.bank().into()).or_default() += i128::from(w.fee(opened/MINUTES_PER_DAY+i64::from(*term))?);
            }
            for row in c.flows(id,&b.account)? {
                if book.flows.get(&row.id)!=Some(&row){return Err(invalid("clearing receipt differs from terms"));}
                count+=1;
            }
            if let Contract::Draft{from,face,opened,term,collected:None,..}=c {
                if b.status==BankStatus::Closed || opened/MINUTES_PER_DAY+i64::from(*term)<=book.settled_day {
                    return Err(invalid("overdue covered acceptance"));
                }
                holds.insert(format!("covered-draft:{id}"),(from.as_str(),*face));
            }
        }
        if book.banks.iter().any(|(id,b)| !(0..=MAX_AMOUNT).contains(&b.rediscount_charges)
            || accrued.get(id.as_str()).copied().unwrap_or(0) != i128::from(b.rediscount_charges))
            || count!=book.flows.values().filter(|r| r.institution_receipt() && !book.clearing_archive.spent(&r.reference)).count()
            || holds!=self.ledger.covered_draft_holds().map(|(id,a,n)|(id.into(),(a,n))).collect() {
            return Err(invalid("unmatched clearing receipt or acceptance cover"));
        }
        Ok(())
    }
}
