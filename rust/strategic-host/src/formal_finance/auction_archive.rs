//! Current factory titles, surviving claims and cumulative disposition vouchers.
//! Only the last 60 complete sales are a display journal.
use super::*;
use crate::formal_bootstrap::economy_read::BankCreditReconciliation;

#[derive(Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Archive {
    pub(super) sites: BTreeMap<String, Disposals>,
    // The sale of a group can transfer several physical sites. Each site
    // keeps its own snapshot, even after the parent's next auction.
    pub(super) titles: BTreeMap<String, (String,Lot)>,
    // Only earlier titles necessary for a surviving equity investment.
    anchors: BTreeMap<String,BTreeMap<i64,Lot>>,
    // This small binding lives as long as the authoritative credit contract.
    pub(super) loans: BTreeMap<String,(String,i64,i64)>,
    // Financial loss obligations, not a history of successfully paid bills.
    pub(super) losses: BTreeMap<String,(String,Claim)>,
    pub(super) spent_claims: BTreeSet<String>,
    // Finalized, non-recoverable work losses once the estate is closed AND
    // no live payroll payment/evidence can cite this work. Independent of
    // payroll's carry: both books must agree on payer, worker and exact cents.
    pub(super) wage_loss_opening:crate::formal_wages::WageLossOpening,
    // Old journal legs still in the native ledger's horizon or under dispute.
    pending: BTreeMap<String,(String,u8)>,
    // Finalized auction cash by actual counterparty account.
    account_net: BTreeMap<String,i128>,
}

#[derive(Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Disposals {
    title:Option<Lot>,
    count:u64, last:i64, pub(super) condition:i64, unpaid_principal:i128, recovered:i128,
    // Auction, restart, inventory liquidation, residual equity, paid claims.
    due:[i128;5], posted:[i128;5],
    opening_goods:BTreeMap<String,i64>, prepaid_goods:BTreeMap<String,i64>,
}
impl AuctionBook {
    pub(crate) fn historical_inventory(&self,firm:&str,good:&str)->i128 {
        self.archive.sites.values().find(|s|s.title.as_ref().is_some_and(|l|l.firm==firm))
            .and_then(|c| c.opening_goods.get(good)).map_or(0,|&n|i128::from(n))
    }
    pub(in crate::formal_bootstrap::finance) fn historical_prepaid(&self,org:&str,good:&str)->i64 {
        self.archive.sites.get(org).and_then(|s|s.prepaid_goods.get(good)).copied().unwrap_or(0)
    }
    pub(in crate::formal_bootstrap::finance) fn archived_loan_dates(&self,id:&str)->Option<(&str,i64,i64)> {
        self.archive.loans.get(id).map(|(org,start,end)|(org.as_str(),*start,*end))
    }
    pub(in crate::formal_bootstrap) fn equity_transfers(&self)->Vec<(&str,&Sale)> {
        let mut all:Vec<_>=self.archive.anchors.iter().flat_map(|(org,at)|at.values().filter_map(move|l|Some((org.as_str(),l.sale.as_ref()?))))
            .chain(self.archive.sites.iter().filter_map(|(org,s)|Some((org.as_str(),s.title.as_ref()?.sale.as_ref()?))))
            .chain(self.sold.iter().filter_map(|(l,c)|Some((c.organization.as_str(),l.sale.as_ref()?)))).collect();
        all.sort_by(|a,b|(a.1.day,a.0).cmp(&(b.1.day,b.0))); all.dedup_by(|a,b|a.0==b.0 && a.1.day==b.1.day);
        all
    }
    pub(in crate::formal_bootstrap::finance) fn bank_auction_carry(&self,bank:&str,sheet:&mut BankCreditReconciliation) {
        sheet.other_settlements_net+=self.archive.account_net.get(bank).copied().unwrap_or(0);
    }
    pub(in crate::formal_bootstrap) fn pin_auction_flow(&self,id:&str)->bool { !self.archive.pending.contains_key(id) }
    pub(in crate::formal_bootstrap) fn finish_auction_cash(&mut self,credit:&mut PrivateCredit,ledger:&crate::formal_ledger::Ledger)->io::Result<()> {
        let a=&mut self.archive;
        let ids:Vec<_>=a.pending.keys().filter(|id|ledger.payment_minute(id).is_none()).cloned().collect();
        for id in ids {
            let (org,col)=a.pending.remove(&id).unwrap();
            let f=credit.flows.remove(&id).ok_or_else(||invalid("missing finalized auction posting"))?;
            a.sites.get_mut(&org).ok_or_else(||invalid("missing disposal carry"))?.posted[usize::from(col)]+=i128::from(f.amount);
            for (acct,sign) in [(f.from,-1),(f.to,1)] { *a.account_net.entry(acct).or_default()+=sign*i128::from(f.amount); }
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn close_wage_loss_proofs(&mut self,wages:&crate::formal_wages::WageClaims) -> io::Result<()> {
        let a=&mut self.archive;
        for (_id,(firm,c)) in a.losses.extract_if(..,|id,_| id.starts_with("work:")
            && !wages.claims().contains_key(id) && !wages.evidence().contains_key(id)) {
            let n=a.wage_loss_opening.entry(firm).or_default().entry(c.creditor).or_default();
            *n=n.checked_add(i128::from(c.written_off)).ok_or_else(||invalid("estate wage loss carry overflow"))?;
        }
        Ok(())
    }
    pub fn finalized_worker_loss(&self,firm:&str,worker:&str)->i128 {
        self.archive.wage_loss_opening.get(firm).and_then(|w|w.get(worker)).copied().unwrap_or(0)
    }
    pub(in crate::formal_bootstrap) fn pin_title_proofs(&self, live:&mut crate::formal_ledger::Retention) {
        for (org,l) in self.archive.titles.values().map(|(org,l)|(org,l)).chain(self.archive.sites.iter().filter_map(|(org,s)|Some((org,s.title.as_ref()?)))).chain(
            self.archive.anchors.iter().flat_map(|(org,at)|at.values().map(move|l|(org,l)))) {
            live.ids.insert(format!("private_credit:auction:{org}:{}",l.listed));
        }
    }
}
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn trim_auction_reports(&mut self)->io::Result<()> {
        if self.finance.auctions.sold.len()<=60 {return Ok(());}
        let excess=self.finance.auctions.sold.len()-60;
        let credit=&self.finance.private_credit;
        let book=&mut self.finance.auctions;
        let a=&mut book.archive;
        let mut investments=BTreeMap::<&str,BTreeSet<i64>>::new();
        for o in self.character_actions.offers.values() {
            if let Some(at)=o.accepted_action.and_then(|id|self.character_actions.records.get(&id)).and_then(|r|r.completed_minute) {
                investments.entry(&o.organization).or_default().insert(at);
            }
        }
        for (mut l,c) in book.sold.drain(..excess) {
            let org=c.organization;
            let sale=l.sale.as_ref().ok_or_else(||invalid("unfinished estate in report history"))?;
            let day=sale.day;
            let d=a.sites.entry(org.clone()).or_default();
            d.count+=1; d.last=day; d.condition=l.condition(day);
            d.unpaid_principal+=i128::from(c.principal_written_off); d.recovered+=i128::from(c.principal_recovered);
            d.due[0]+=i128::from(sale.price); d.due[1]+=i128::from(sale.price/10);
            d.due[2]+=i128::from(c.proceeds)-i128::from(sale.price);
            d.due[3]+=i128::from(c.equity_returned)+i128::from(c.unclaimed_equity);
            for (good,amt) in std::mem::take(&mut l.inventory) {
                let prepaid=l.prepaid.remove(&good).unwrap_or(0);
                for (map,n) in [(&mut d.opening_goods,amt-prepaid),(&mut d.prepaid_goods,prepaid)] {
                    let counter=map.entry(good.clone()).or_default(); *counter=counter.checked_add(n).ok_or_else(||invalid("disposal goods overflow"))?;
                }
            }
            for id in std::mem::take(&mut l.loans) {
                if a.loans.insert(id,(org.clone(),l.listed,day)).is_some(){return Err(invalid("estate loan settled twice"));}
            }
            let claims=std::mem::take(&mut l.claims);
            for (id,b) in &claims {
                d.due[4]+=i128::from(b.paid);
                if b.written_off>0 {a.losses.insert(id.clone(),(l.firm.clone(),b.clone()));}
                // work IDs originate only from live, dated payroll obligations;
                // outside parties cannot submit or replay this namespace.
                else if !id.starts_with("work:") {a.spent_claims.insert(id.clone());}
            }
            let price_id=format!("private_credit:auction:{org}:{}",l.listed);
            let restart_id=format!("private_credit:restart:{org}:{}",l.listed);
            for f in credit.flows.values() {
                let col=if f.id==price_id {0} else if f.id==restart_id {1}
                    else if f.reference==org && (l.listed..=day).contains(&(f.minute/MINUTES_PER_DAY)) && f.id.starts_with("private_credit:inventory:") {2}
                    else if f.reference==org && (l.listed..=day).contains(&(f.minute/MINUTES_PER_DAY)) && f.kind=="estate_equity_return" {3}
                    else if f.id.starts_with("private_credit:claim:") && claims.contains_key(&f.reference) {4}
                    else {continue;};
                a.pending.insert(f.id.clone(),(org.clone(),col));
            }
            if let Some(prev)=&d.title {
                let prev_day=prev.sale.as_ref().unwrap().day;
                if investments.get(org.as_str()).is_some_and(|rows|rows.range(prev_day*MINUTES_PER_DAY..day*MINUTES_PER_DAY).next().is_some()) {
                    a.anchors.entry(org.clone()).or_default().insert(prev_day,prev.clone());
                }
            }
            d.title=Some(l.clone());
            a.titles.insert(l.firm.clone(),(org.clone(),l.clone()));
            for id in &c.controlled_sites {
                let site=credit.sites.get(id).ok_or_else(||invalid("missing disposed factory site"))?;
                a.titles.insert(site.firm.clone(),(org.clone(),l.clone()));
            }
        }
        book.owners.retain(|_,idx| if *idx<excess {false} else {*idx-=excess;true});
        Ok(())
    }

    pub(in crate::formal_bootstrap::finance) fn validate_auction_archive(&self)->io::Result<()> {
        let a=&self.auctions().archive; let credit=self.private_credit(); let day=self.clock.current_day();
        let bad=||invalid("invalid archived factory disposition");
        let mut paid=BTreeMap::<&str,[i128;5]>::new();
        for (id,(org,col)) in &a.pending {
            let f=credit.flows.get(id).ok_or_else(bad)?;
            if *col>4 || !a.sites.contains_key(org) || !match *col {
                0=>f.kind=="asset_trade" && id.starts_with("private_credit:auction:") && &f.reference==org,
                1=>f.kind=="equity_issue" && id.starts_with("private_credit:restart:") && &f.reference==org,
                2=>f.kind=="goods" && id.starts_with("private_credit:inventory:") && &f.reference==org,
                3=>f.kind=="estate_equity_return" && &f.reference==org,
                _=>id.starts_with("private_credit:claim:") && (a.spent_claims.contains(&f.reference)||a.losses.contains_key(&f.reference) || f.reference.starts_with("work:") && f.kind=="wage"),
            } {return Err(bad());}
            paid.entry(org).or_default()[usize::from(*col)]+=i128::from(f.amount);
        }
        for (firm,(org,l)) in &a.titles {
            let site=credit.sites.values().find(|s|&s.firm==firm).ok_or_else(bad)?;
            if !a.sites.contains_key(org) || firm!=&l.firm && !site.original_equity_extinguished {return Err(bad());}
        }
        for (org,l) in a.titles.values().map(|(org,l)|(org,l)).chain(a.sites.iter().filter_map(|(org,s)|Some((org,s.title.as_ref()?)))).chain(
            a.anchors.iter().flat_map(|(org,rows)|rows.values().map(move|l|(org,l)))) {
            let p=self.credit_plant(org)?; let s=l.sale.as_ref().ok_or_else(bad)?;
            let from=self.ledger.equity_account(&s.buyer).ok_or_else(bad)?;
            let to=self.ledger.default_account(&l.firm).ok_or_else(bad)?;
            let id=format!("private_credit:auction:{org}:{}",l.listed);
            if l.firm!=p.firm() || l.polity!=p.polity || !(30..s.day).contains(&l.listed) || s.day>day
                || !(1..=MAX_AMOUNT/10000).contains(&l.replacement) || !(2000..=10000).contains(&l.initial_condition) || s.price<l.ask(s.day)
                || s.price>l.replacement*l.condition(day)/10000 || !l.inventory.is_empty() || !l.prepaid.is_empty() || !l.loans.is_empty() || !l.claims.is_empty()
                || s.public!=self.government_scaffold_for_polity(&l.polity).is_some_and(|g|g.organization==s.buyer)
                || s.public && (s.cross_market || s.price!=l.ask(s.day))
                || !self.ledger.has_payment(&id,from.account_id,to.account_id,s.price,"asset_trade",org)
                || self.ledger.payment_minute(&id)!=Some(s.day*MINUTES_PER_DAY) {return Err(bad());}
        }
        if a.wage_loss_opening.iter().any(|(firm,workers)|self.ledger.default_account(firm).is_none() || workers.is_empty()
            || workers.iter().any(|(worker,n)|self.ledger.default_account(worker).is_none() || *n<=0)) {return Err(bad());}
        if a.spent_claims.iter().any(|id| id.is_empty() || a.losses.contains_key(id)) || a.losses.values().any(|(firm,c)|{
            self.ledger.default_account(firm).is_none() || self.ledger.default_account(&c.creditor).is_none() ||
            !(1..=MAX_AMOUNT).contains(&c.amount) || !(0..c.amount).contains(&c.paid) || c.written_off!=c.amount-c.paid
        }) {return Err(bad());}
        let mut loans=BTreeMap::<&str,[i128;2]>::new();
        for (id,(org,start,end)) in &a.loans {
            if !(30..*end).contains(start) || *end>day || !a.sites.contains_key(org) {return Err(bad());}
            let written=if let Some(k)=credit.retrofits.get(id) {
                if k.borrower!=*org || k.estate_day!=Some(*start) || credit.loans.contains_key(id){return Err(bad());} k.written_off()
            }else{
                let l=credit.loans.get(id).ok_or_else(bad)?; if l.order.borrower!=*org || !l.closed {return Err(bad());} l.written_off
            };
            loans.entry(org).or_default()[0]+=i128::from(written);
        }
        for f in credit.flows.values().filter(|f|f.id.starts_with("private_credit:recovery:")) {
            if let Some((org,_,_))=a.loans.get(&f.reference) {loans.entry(org).or_default()[1]+=i128::from(f.amount);}
        }
        let mut gross=0i128;
        for (org,s) in &a.sites {
            self.credit_plant(org)?;
            let l=s.title.as_ref().ok_or_else(bad)?;
            if s.count==0 || s.count>day as u64 || !(31..=day).contains(&s.last) || !(2000..=10000).contains(&s.condition)
                || (s.condition!=l.condition(day) || s.last!=l.sale.as_ref().unwrap().day)
                || loans.get(org.as_str()).copied().unwrap_or_default()!=[s.unpaid_principal,s.recovered]
                || s.opening_goods.iter().chain(&s.prepaid_goods).any(|(g,n)|*n<0 || self.macro_economy.commodity_info(g).is_none())
                || s.due.iter().chain(&s.posted).any(|v| *v<0 || *v>i128::from(MAX_AMOUNT)*i128::from(day)*10_000) {return Err(bad());}
            let live=paid.get(org.as_str()).copied().unwrap_or_default();
            if (0..5).any(|i|live[i]+s.posted[i]!=s.due[i]) {return Err(bad());}
            gross=gross.checked_add(s.posted.iter().sum()).ok_or_else(bad)?;
        }
        let mut pos=0i128; let mut neg=0i128;
        for (acct,n) in &a.account_net {if self.ledger.room_for_receipt(acct).is_none() {return Err(bad());}
            if *n>=0 {pos=pos.checked_add(*n).ok_or_else(bad)?;}else{neg=neg.checked_sub(*n).ok_or_else(bad)?;}}
        if pos!=neg || pos>gross {return Err(bad());}
        Ok(())
    }
}
