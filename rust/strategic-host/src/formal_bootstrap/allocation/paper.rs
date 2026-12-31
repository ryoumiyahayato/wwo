//! Stock in this register is already printed. It can cover only the named
//! issue, never a sale, refund, or a second withdrawal from the market.
use super::*;
use super::super::organization_registration::OrganizationProcurement;
use crate::formal_household::demand::precise_expense;
use super::super::{ai::REVIEW_DAYS,organization_registration::OrganizationGoodsUse,MINUTES_PER_DAY};

#[derive(Clone,Copy,Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Printed {
    cycle:i64,
    // Hundredths of a gram keep all four authorized targets integral.
    ready:i64,
    issued:i64,
    ordered:i64,
    issued_total:i128,
    // Fractions of a minimum order, not cash or a reservation.
    opening:u8,
    carry:u8,
}

impl Printed {
    pub(super) fn valid(&self,day:i64,pack:i64,received:i128)->bool {
        self.cycle>=0 && self.cycle<=day/REVIEW_DAYS
            && (0..pack).contains(&self.ready) && self.issued>=0
            && i128::from(self.ordered)<=received && self.issued_total>=i128::from(self.issued)
            && received.checked_mul(i128::from(pack))==self.issued_total.checked_add(i128::from(self.ready))
            && (0..=MAX_AMOUNT).contains(&self.ordered) && self.opening<=100 && self.carry<=100
    }
    pub(super) fn detail(&self)->String {
        format!("预印库存 {}.{:02} 克，本期已发 {}.{:02} 克，未满整批额度 {}%",
            self.ready/100,self.ready%100,self.issued/100,self.issued%100,self.carry)
    }
}

impl InitialWorld {
    // Only posted issues count. Re-running the plan here would consume
    // ready stock before a stopped project has actually resumed.
    pub(in crate::formal_bootstrap) fn printed_issue_lines(&self,id:&str,day:i64)->Vec<String> {
        let mut lines=Vec::new();
        let slot=i64::from(crate::formal_population::ethos::regional_review_slot(id));
        let cycle=(day-1-slot).div_euclid(REVIEW_DAYS).max(0);
        for (key,label) in [("office","办公"),("activity","组织活动")] {
            let Some(state)=self.org_registry.allocation.policy(id,key).and_then(|p|p.printed) else {continue};
            let mut detail=Vec::new();
            if state.cycle==cycle && state.issued>0 {
                detail.push(format!("本期已领 {}.{:02} 克",state.issued/100,state.issued%100));
            }
            if state.ready>0 {
                detail.push(format!("待领 {}.{:02} 克",state.ready/100,state.ready%100));
            }
            if !detail.is_empty() {lines.push(format!("{label}预印纸  {}",detail.join("，")));}
        }
        lines
    }

    pub(super) fn paper_pack(&self)->i64 {
        self.macro_economy.household_catalogue_rate("paper")
            .map_or(0,|r|(r.mass_kg as i64).saturating_mul(100))
    }

    fn paper_plan(&self,id:&str,key:&str,day:i64)->(Printed,i64,i64,bool) {
        self.paper_plan_from(id,key,day,self.organization_procurements(id).map(|(_,r)|r))
    }

    fn paper_plan_from<'a>(&self,id:&str,key:&str,day:i64,receipts:impl Iterator<Item=&'a OrganizationProcurement>)
        ->(Printed,i64,i64,bool) {
        let book=&self.org_registry.allocation;
        let mut state=book.policy(id,key).and_then(|p|p.printed).unwrap_or_default();
        let pack=self.paper_pack();
        if pack<=0 {return (state,0,0,false);}
        let slot=i64::from(crate::formal_population::ethos::regional_review_slot(id));
        let cycle=(day-1-slot).div_euclid(REVIEW_DAYS).max(0);
        if state.cycle!=cycle {
            state=Printed{cycle,ready:state.ready,opening:state.carry,issued_total:state.issued_total,..Default::default()};
        }
        let (grams,usage)=if key=="office" {(5,OrganizationGoodsUse::Office)} else {(10,OrganizationGoodsUse::Activity)};
        let mut manual=0i64;
        let mut automatic=0i64;
        let mut today=false;
        for receipt in receipts {
            if receipt.usage!=usage || receipt.quote.commodity!="paper" {continue;}
            let date=receipt.minute/MINUTES_PER_DAY;
            if (date-1-slot).div_euclid(REVIEW_DAYS).max(0)!=cycle {continue;}
            let n=receipt.quote.quantity_milli;
            if receipt.printed {automatic=automatic.saturating_add(n);}
            else {manual=manual.saturating_add(n);}
            today|=date==day;
        }
        // Reconcile each settled invoice once. A direct issue has already
        // been delivered to members and cannot become additional stock.
        state.ready=state.ready.saturating_add((automatic-state.ordered).max(0).saturating_mul(pack));
        state.ordered=automatic;
        let pct=i64::from(book.target(id,key).percent());
        let full=(self.association_size(id).min(i64::MAX as u64) as i64).saturating_mul(grams*100);
        let required=(full/100*pct).saturating_sub(manual.saturating_mul(pack)).max(0);
        let used=state.ready.min((required-state.issued).max(0));
        state.ready-=used;
        state.issued+=used;
        state.issued_total+=i128::from(used);
        let packages=|n:i64|n/pack+i64::from(n%pack>0);
        let approved=packages(full).saturating_mul(pct).saturating_add(i64::from(state.opening));
        let issued=manual.saturating_add(automatic);
        let gap=packages((required-state.issued).max(0)).min((approved/100-issued).max(0));
        // A whole authorized package waiting for funding remains eligible.
        // It can never purchase more than the actual outstanding paper.
        state.carry=if state.issued<required {
            approved.saturating_sub(issued.saturating_mul(100)).clamp(0,100) as u8
        } else if issued>0 {(approved%100) as u8} else {state.opening};
        (state,issued.saturating_add(gap),issued,today)
    }

    // The posted retail ask can inform a vote or a wholesale bid even when
    // the shelf is empty. It is never a purchase or collection invoice.
    pub(in crate::formal_bootstrap) fn paper_ask(&self,unit:&str,center:&str)->Option<u64> {
        let price=self.local_market_quote(unit,center,"paper").ok()?.unit_centimes;
        let node=self.macro_economy.local.get(center)?;
        if price<=0 || node.unit!=unit || !self.macro_economy.purchasable("paper") {return None;}
        let ticks=node.goods.get("paper")?.ask_ticks_at(price);
        (ticks>0).then_some(ticks as u64)
    }

    fn paper_estimate<'a>(&self,id:&str,day:i64,dues:i64,receipts:impl Iterator<Item=&'a OrganizationProcurement>+Clone)
        ->Option<(String,i64,i64,i64)> {
        let fund=self.organization_fund(id)?;
        if !self.paper_eligible(id) || !self.organization_operating(id) {return None;}
        let (unit,_,center)=self.procurement_location(id).ok()?;
        let ticks=self.paper_ask(unit,&center)?;
        let book=&self.org_registry.allocation;
        let mut requests=Vec::new();
        let mut quantities=Vec::new();
        for key in ["office","activity"] {
            if book.stopped(id,key) {continue;}
            let (_,target,issued,today)=self.paper_plan_from(id,key,day,receipts.clone());
            if today || target<=issued {continue;}
            let quantity=(target-issued).min(MAX_AMOUNT);
            let cost=precise_expense(quantity as u64,ticks).min(MAX_AMOUNT as u64) as i64;
            requests.push(Claim::new(key,cost));
            quantities.push(quantity);
        }
        let cost=requests.iter().fold(0i64,|sum,c|sum.saturating_add(c.gap)).min(MAX_AMOUNT);
        let gap=(cost-fund.cash).max(0);
        let budget=fund.available.saturating_add(dues.min(gap));
        let grants=book.split(id,budget,&requests);
        let units=grants.into_iter().zip(quantities).map(|(grant,n)| {
            let affordable=i128::from(grant)*1000*i128::from(crate::formal_macro::PRICE_SCALE)/i128::from(ticks);
            affordable.min(i128::from(n)) as i64
        }).fold(0i64,i64::saturating_add);
        Some((center,gap,units,cost))
    }

    pub(in crate::formal_bootstrap) fn civic_research_senior_cost(&self,id:&str,day:i64)->Option<i64> {
        if !self.paper_eligible(id) {return Some(0);}
        let rows=self.organization_procurements(id).map(|(_,r)|r).collect::<Vec<_>>();
        self.paper_estimate(id,day,0,rows.into_iter()).map(|(_,_,_,cost)|cost)
    }

    pub(in crate::formal_bootstrap) fn paper_budget_gap(&self,id:&str,day:i64)->i64 {
        let rows=self.organization_procurements(id).map(|(_,r)|r).collect::<Vec<_>>();
        self.paper_estimate(id,day,0,rows.into_iter()).map_or(0,|(_,gap,_,_)|gap)
    }

    pub(in crate::formal_bootstrap) fn paper_orders(&self)->io::Result<BTreeMap<String,f64>> {
        let day=self.clock.current_day();
        let limits=self.prospective_dues(day)?;
        let mut orders=BTreeMap::<String,i64>::new();
        let mut receipts=BTreeMap::<&str,Vec<_>>::new();
        for r in self.paper_receipts() {
            receipts.entry(r.quote.organization.as_str()).or_default().push(r);
        }
        for id in self.ledger.organization_fund_ids() {
            let dues=limits.get(id).copied().unwrap_or_default();
            if dues==0 && self.organization_fund(id).is_none_or(|f|f.available<=0) {continue;}
            let rows=receipts.get(id).into_iter().flatten().copied();
            if let Some((center,_,n,_))=self.paper_estimate(id,day,dues,rows) {
                if n>0 {
                    let total=orders.entry(center).or_default();
                    *total=total.saturating_add(n);
                }
            }
        }
        self.add_press_orders(&mut orders);
        Ok(orders.into_iter().map(|(id,n)|(id,n as f64/1000.)).collect())
    }

    pub(in crate::formal_bootstrap) fn association_paper_need(&self,id:&str,key:&str,day:i64)->(i64,i64,bool) {
        let (_,target,issued,today)=self.paper_plan(id,key,day);
        (target,issued,today)
    }

    // The ordinary office roll already allows five grams per member.
    // Count only posted forms this cycle, never planned or unissued stock.
    pub(in crate::formal_bootstrap) fn current_office_forms(&self,id:&str)->usize {
        let book=&self.org_registry.allocation;
        if book.stopped(id,"office") {return 0;}
        let slot=i64::from(crate::formal_population::ethos::regional_review_slot(id));
        let cycle=(self.clock.current_day()-1-slot).div_euclid(REVIEW_DAYS).max(0);
        book.policy(id,"office").and_then(|p|p.printed).filter(|p|p.cycle==cycle)
            .map_or(0,|p|(p.issued/500).max(0) as usize)
    }
    pub(in crate::formal_bootstrap) fn paper_issued_total(&self, id:&str, key:&str) -> i128 {
        self.org_registry.allocation.policy(id,key).and_then(|p|p.printed).map_or(0, |s|s.issued_total)
    }

    pub(super) fn post_printed_issues(&mut self,id:&str,day:i64) {
        for key in ["office","activity"] {
            self.post_printed_issue(id, key, day);
        }
    }

    pub(in crate::formal_bootstrap) fn post_printed_issue(&mut self,id:&str,key:&str,day:i64) {
        if self.org_registry.allocation.stopped(id,key) {return;}
        let previous = self.paper_issued_total(id,key);
        let (state,_,_,_)=self.paper_plan(id,key,day);
        let book=&mut self.org_registry.allocation;
        if state.ordered>0 || state.ready>0 || state.carry>0 || book.policy(id,key).is_some() {
            book.entry(id,key).printed=Some(state);
            if state.issued_total > previous {
                self.observe_civic_issue(id, key, day, state.issued_total);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{WorldBootstrap, organization_registration::FundPayment};

    #[test]
    fn allocation_preprinted_stock_respects_target_and_restores_once()->io::Result<()> {
        let b=WorldBootstrap::load()?;
        let mut w=b.create("british_isles_1900")?;
        let id="organization:opening_london_association";
        let chair=w.appointed_coordinator(id).unwrap().to_owned();
        w.open_organization_fund(id,&chair)?;
        w.join_local_association(id)?;
        let person=w.player.clone();
        let day=w.clock.current_day();
        let (_,_,center)=w.procurement_location(id)?;
        let stock=w.macro_economy.local[&center].goods["paper"].inventory;
        w.macro_economy.set_test_local_inventory(&center,"paper",0.);
        assert!(w.paper_budget_gap(id,day)>0);
        assert_eq!(w.association_invoice_gap(id,day),0);
        let unfunded=w.paper_orders()?.get(&center).copied().unwrap_or_default();
        w.post_organization_payment("print_dues",id,&person,30,FundPayment::Dues)?;
        w.apply_player_allocation(id,AllocationChange::Target("office".into(),Some(Satisfaction::Low)))?;
        let orders=w.paper_orders()?;
        assert!((orders[&center]-unfunded-0.001).abs()<1e-9);
        assert_eq!(w.paper_orders()?,orders);
        assert_eq!(w.organization_fund(id).unwrap().available,30);
        assert_eq!(w.organization_procurements(id).count(),0);
        w.macro_economy.set_test_local_inventory(&center,"paper",stock);
        let before=w.ledger.cash_conservation();
        let q=w.quote_organization_goods(id,"paper",1)?;
        w.purchase_association_supplies(id,day)?;
        w.post_printed_issues(id,day);
        assert_eq!(w.organization_fund(id).unwrap().cash,30-q.amount_centimes);
        assert_eq!(w.organization_procurements(id).count(),1);
        assert_eq!(w.paper_orders()?.get(&center).copied().unwrap_or_default(),unfunded);
        let p=|w:&InitialWorld,key:&str|w.org_registry.allocation.policy(id,key).unwrap().printed.unwrap();
        assert_eq!(p(&w,"office").carry,25);
        let left=p(&w,"activity").ready;
        assert_eq!(left,w.paper_pack()-w.association_size(id) as i64*1000);
        assert_eq!(before,w.ledger.cash_conservation());
        let mut restored=b.restore_native(serde_json::from_value(w.snapshot())?)?;
        restored.purchase_association_supplies(id,day)?;
        restored.post_printed_issues(id,day);
        assert_eq!(restored.organization_procurements(id).count(),1);
        assert_eq!(p(&restored,"activity").ready,left);
        assert_eq!(p(&restored,"office").carry,25);
        restored.apply_player_allocation(id,AllocationChange::Stop("office".into()))?;
        restored.apply_player_allocation(id,AllocationChange::Resume("office".into()))?;
        assert_eq!(p(&restored,"office").carry,25);
        assert_eq!(restored.org_registry.allocation.target(id,"office"), Satisfaction::Low);
        assert_eq!(before,restored.ledger.cash_conservation());
        Ok(())
    }
}
