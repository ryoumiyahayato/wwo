//! A single domestic coupon finances only an incremental spot purchase.
//! The previous district invoice and the extra physical delivery remain distinct.
use super::*;
use crate::formal_bootstrap::{ai::REVIEW_DAYS,regime::DistrictAction};
use crate::formal_ledger::PaymentLeg;
use crate::org_core::parliament::{Bill,is_veto};

const TOPIC:&str="effective_demand";
const PREFIX:&str="demand_relief_";

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Purchase {
    source:String, center:String, good:String, milli:i64, ticks:i64, remaining:i64,
    closed:i64, idle:u8, signer:String, history:usize,
}

fn receipt(id:&str)->String{format!("demand-purchase:{id}")}
fn batch(id:&str)->String{format!("demand-batch:{id}")}
fn key(source:&str)->String{format!("{PREFIX}{source}")}

impl Finance {
    pub(in crate::formal_bootstrap) fn funded_relief(&self,source:&str)->bool{
        source.starts_with("ai_policy_") && self.demand.contains_key(&key(source))
    }

    pub(super) fn retain_demand(&mut self,live:&mut crate::formal_ledger::Retention){
        self.demand.retain(|id,_|{
            if !self.bonds.contains_key(id){return false;}
            live.ids.insert(receipt(id));
            true
        });
    }
}

impl InitialWorld {
    fn demand_proposal(&self,owner:&str)->Option<(BondOrder,Purchase)>{
        let day=self.clock.current_day();
        if self.clock.current_date().year<1936 || self.political_organization(owner).is_none()
            || self.player_directs(owner) || self.license_research_stopped(owner)
            || !self.diplomatic_mandate(owner) || self.active_opponent(owner).is_some()
            || self.fiscal_subject(owner).is_some() || self.org_registry.allocation.stopped(owner,"rations")
            || self.org_registry.allocation.pending(owner,"rations")
            || self.org_registry.allocation.last_served(owner,"rations").is_some_and(|d|d==day)
            || !self.diplomatic_actor(owner)
            || self.government_bonds(owner).any(|b|self.finance.debts.get(&format!("bond:{}",b.id))
                .is_none_or(|d|d.paid!=d.contractual_due(d.maturity_day()))){return None;}
        let r=self.current_relief_invoice(owner)?;
        let DistrictAction::GrainRelief{good,..}=&r.order.action else{return None};
        let center=self.original_relief_center(&r.order.id)?;
        let node=self.macro_economy.local.get(center)?;
        let (closed,idle)=node.unplaced_shift?;
        // Same unworked labour balance as the mobility model. These are
        // comparable whole hours from the last close, not a count of people.
        if !(0..=1).contains(&(day-closed)) || idle<8 || self.fiscal_district_owner(r.order.district)!=Some(owner)
            || self.administration().get(r.order.district)?.contested
            || self.macro_economy.markets().get(&node.unit)?.id!=r.market
            || self.ledger.disputed(&format!("district_policy:{}",r.order.id))
            || self.org_registry.allocation.stopped(owner,good){return None;}
        let remaining=self.macro_economy.relief_limit(center,good);
        if remaining<=0{return None;}
        let signer=self.government_cabinet(owner)?.leader.as_deref()?;
        if signer==self.player || !self.government_signatory(owner,signer) || !self.personal_signature_available(signer){return None;}
        let standing=self.fiscal_standing(owner)?;
        if standing.under_pressure || standing.credit_bp<9500 || self.foreign_subscription_suspended(owner){return None;}
        let treasury=self.ledger.default_account(owner)?;
        if treasury.account_id!=format!("account:treasury:{owner}") || self.wages.unpaid_for(treasury.account_id)>0{return None;}
        let since=self.clock.snapshot().total_minutes-REVIEW_DAYS*MINUTES_PER_DAY;
        let history=self.ledger.carried_fiscal(owner,since);
        let (mut tax,mut interest)=(history.income,history.interest);
        for t in self.ledger.personal_receipts(owner).take_while(|t|t.minute>since){
            if t.incoming && matches!(t.kind,"import_duty"|"market_levy") && !self.ledger.disputed(t.id){
                tax=tax.saturating_add(t.amount);
            }else if !t.incoming && t.kind=="bond_interest"{interest=interest.saturating_add(t.amount);}
        }
        // Apply the four-week war subscription limits and the same quarter
        // of net repayment room as a settlement note, after senior debts.
        let room=self.discretionary_cash(owner);
        if tax<200 || interest>=tax/4 || room<400{return None;}
        let (investor,cash)=self.demand_subscriber(owner,&node.unit)?;
        if self.political_successor(&investor).is_some(){return None;}
        let cap=cash.min(tax/2).min(room/4).min(r.paid).min(MAX_AMOUNT-treasury.cash);
        let ticks=node.goods.get(good)?.price_ticks();
        let milli=self.demand_lot(cap,ticks,remaining);
        if milli<=0{return None;}
        let (_,principal)=self.macro_economy.credit_spot_quote(&node.unit,center,good,milli).ok()?;
        if !(100..=cap).contains(&principal){return None;}
        let order=BondOrder{id:key(&r.order.id),government:owner.into(),investor,purpose:BondPurpose::Demand,
            principal,coupon_bp:self.sovereign_coupon(owner,principal,REVIEW_DAYS as u32,100),
            period_days:REVIEW_DAYS as u32,periods:1};
        let debt=order.debt(self.clock.snapshot().total_minutes,&self.ledger).ok()?;
        if debt.interest_per_period<=0 || interest.saturating_add(debt.interest_per_period)>tax/4
            || principal+debt.interest_per_period>room || self.check_foreign_subscription(&order).is_err(){return None;}
        Some((order,Purchase{source:r.order.id.clone(),center:center.into(),good:good.clone(),milli,ticks,remaining,
            closed,idle,signer:signer.into(),history:self.office_history_count(owner)?}))
    }

    pub(in crate::formal_bootstrap) fn demand_study_site(&self,owner:&str)->bool{
        // Appraise a paid relief round even when the spot shortage has
        // cleared. A draw still needs a fresh invoice and a residual gap.
        let day=self.clock.current_day();
        self.demand_proposal(owner).is_some() || self.clock.current_date().year>=1936
            && self.political_organization(owner).is_some() && self.fiscal_subject(owner).is_none()
            && self.diplomatic_mandate(owner) && !self.license_research_stopped(owner)
            && !self.org_registry.allocation.stopped(owner,"rations")
            && self.discretionary_cash(owner)>=400 && !self.foreign_subscription_suspended(owner)
            && self.fiscal_standing(owner).is_some_and(|f|!f.under_pressure && f.credit_bp>=9500)
            && self.relief_study_invoices(owner).any(|r|{
                let DistrictAction::GrainRelief{good,..}=&r.order.action else{return false};
                let Some(node)=self.original_relief_center(&r.order.id).and_then(|c|self.macro_economy.local.get(c)) else{return false};
                self.fiscal_district_owner(r.order.district)==Some(owner)
                    && self.administration().get(r.order.district).is_some_and(|d|!d.contested)
                    && !self.org_registry.allocation.stopped(owner,good)
                    && node.unplaced_shift.is_some_and(|(d,h)|(0..=1).contains(&(day-d)) && h>=8)
                    && self.macro_economy.markets().get(&node.unit).is_some_and(|m|m.id==r.market)
                    && self.demand_subscriber(owner,&node.unit).is_some()
            })
    }

    pub(in crate::formal_bootstrap) fn review_demand_order(&mut self,owner:&str)->io::Result<()>{
        if !self.technology_known_by(owner,TOPIC,self.clock.current_day()){return Ok(());}
        let Some((order,p))=self.demand_proposal(owner) else{return Ok(())};
        let minute=self.clock.snapshot().total_minutes;
        let debt=order.debt(minute,&self.ledger)?;
        let id=&order.id;
        let reference=format!("bond:{id}");
        let issue=format!("issue:{reference}");
        let purchase=receipt(id);
        let invoice=batch(id);
        let treasury=format!("account:treasury:{owner}");
        let unit=self.macro_economy.local[&p.center].unit.clone();
        let market=&self.macro_economy.markets()[&unit].id;
        let seller=format!("account:market_receipts:{market}");
        if self.finance.bonds.contains_key(id) || self.finance.debts.contains_key(&reference)
            || self.ledger.has_payment_batch(&invoice)
            || self.ledger.room_for_receipt(&seller).is_none_or(|room|room<order.principal){return Ok(());}
        if let Err(e)=self.review_budget_bill(owner,Bill::Demand(order.principal)){
            return if is_veto(&e){Ok(())}else{Err(e)};
        }
        let ledger=&mut self.ledger;
        self.macro_economy.distribute_relief(&unit,&p.center,&p.good,p.milli,|amount|{
            if amount!=order.principal{return Err(invalid("追加购粮报价已变动"));}
            ledger.batch_payment(&invoice,&[
                PaymentLeg{id:&issue,from:&debt.creditor_account,to:&treasury,amount,kind:"bond_issue",reference:&reference},
                PaymentLeg{id:&purchase,from:&treasury,to:&seller,amount,kind:"purchase",reference:id},
            ],minute,&BTreeMap::new())
        })?;
        self.finance.demand.insert(id.clone(),p);
        self.finance.debts.insert(reference,debt);
        self.finance.bonds.insert(id.clone(),IssuedBond{order,minute});
        self.administrative_markets=None;
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn validate_demand(&self,book:&Finance)->io::Result<()>{
        let bad=||invalid("追加采购与原粮单、表决权限、认购或付款不符");
        let mut periods=BTreeMap::<&str,Vec<(i64,&str)>>::new();
        for (id,p) in &book.demand{
            let b=book.bonds.get(id).ok_or_else(bad)?;
            let q=&b.order;
            let r=self.original_relief_invoice(&p.source).ok_or_else(bad)?;
            let owner=&q.government;
            let day=b.minute/MINUTES_PER_DAY;
            if q.purpose!=BondPurpose::Demand || !q.investor.starts_with("firm:") || q.coupon_bp==0
                || key(&p.source)!=*id
                || q.period_days!=REVIEW_DAYS as u32 || q.periods!=1 || q.principal<100 || q.principal>r.paid
                || r.order.government!=*owner || r.minute!=b.minute || b.minute<0
                || p.source!=format!("ai_policy_{}_{}_{}",owner.trim_start_matches("organization:"),r.order.district.index(),day)
                || !matches!(&r.order.action,DistrictAction::GrainRelief{good,..} if good==&p.good)
                || self.original_relief_center(&p.source)!=Some(p.center.as_str())
                || !(0..=day).contains(&p.closed) || day-p.closed>1 || !(8..=64).contains(&p.idle) || p.idle%8!=0
                || !(1..=1_000_000_000).contains(&p.remaining) || !(1..=p.remaining).contains(&p.milli)
                || !(crate::formal_macro::PRICE_SCALE..=i64::from(i32::MAX)*crate::formal_macro::PRICE_SCALE).contains(&p.ticks)
                || crate::formal_household::demand::precise_expense(p.milli as u64,p.ticks as u64)!=q.principal as u64
                || !self.held_office_at(owner,&p.signer,b.minute,Some(p.history))
                || self.regime_government(owner).is_none_or(|g|g.cabinet_after(p.history).leader.as_deref()!=Some(p.signer.as_str()))
                || !self.held_before_retirement(owner,TOPIC,day)
                || !self.ledger.has_payment_batch(&batch(id))
                || self.ledger.payment_minute(&receipt(id))!=Some(b.minute)
                || !self.ledger.has_payment(&receipt(id),&format!("account:treasury:{owner}"),
                    &format!("account:market_receipts:{}",r.market),q.principal,"purchase",id){return Err(bad());}
            periods.entry(owner).or_default().push((b.minute,id));
        }
        if periods.values().any(|rows|rows.len()>1){
            let mut last=BTreeMap::new();
            for (reference,kind,_,_,_,minute,_) in self.ledger.debt_receipts(){
                if kind=="bond_issue"{continue;}
                if let Some(id)=reference.strip_prefix("bond:").filter(|id|book.demand.contains_key(*id)){
                    let at=last.entry(id).or_insert(minute);
                    *at=(*at).max(minute);
                }
            }
            for rows in periods.values_mut(){
                rows.sort_unstable();
                for pair in rows.windows(2){
                    let (start,id)=pair[0];
                    let next=pair[1].0;
                    let d=book.debts.get(&format!("bond:{id}")).ok_or_else(bad)?;
                    if next-start<REVIEW_DAYS*MINUTES_PER_DAY || last.get(id).is_none_or(|at|*at>next)
                        || d.paid!=d.contractual_due(d.maturity_day()){return Err(bad());}
                }
            }
        }
        if book.bonds.iter().any(|(id,b)|(b.order.purpose==BondPurpose::Demand || id.starts_with(PREFIX))
            && !book.demand.contains_key(id)){return Err(bad());}
        Ok(())
    }

    pub fn demand_bond_detail(&self,id:&str)->Option<String>{
        let p=self.finance.demand.get(id)?;
        let d=self.finance.debts.get(&format!("bond:{id}"))?;
        let due=d.contractual_due(d.maturity_day());
        let (y,m,day)=crate::calendar::date_at_day(d.maturity_day());
        Some(format!("{} · {} 追加 {} 千分单位 · 未用工时 {} 小时 · 本金 {} 分 · 合约利息 {} 分，已付 {} 分 · {y}-{m:02}-{day:02} 到期",
            self.place_name(&p.center),p.good,p.milli,p.idle,due.principal,due.interest,d.paid.interest))
    }

    pub(in crate::formal_bootstrap) fn demand_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        for (id,p) in &self.finance.demand{
            let b=&self.finance.bonds[id];
            if b.order.government==owner && !self.ledger.disputed(&receipt(id)) && !self.ledger.disputed(&format!("issue:bond:{id}")){
                out.used(TOPIC,b.minute/MINUTES_PER_DAY,format!("{} · {} 追加采购",self.place_name(&p.center),p.good),
                    b.order.principal,"分实付");
            }
        }
    }
}
