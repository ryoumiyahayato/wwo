//! Stock in this register is already printed. It can cover only the named
//! issue, never a sale, refund, or a second withdrawal from the market.
use super::*;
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
    pub(super) fn paper_pack(&self)->i64 {
        self.macro_economy.household_catalogue_rate("paper")
            .map_or(0,|r|(r.mass_kg as i64).saturating_mul(100))
    }

    fn paper_plan(&self,id:&str,key:&str,day:i64)->(Printed,i64,i64,bool) {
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
        for (_,receipt) in self.organization_procurements(id) {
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

    pub(in crate::formal_bootstrap) fn association_paper_need(&self,id:&str,key:&str,day:i64)->(i64,i64,bool) {
        let (_,target,issued,today)=self.paper_plan(id,key,day);
        (target,issued,today)
    }

    pub(super) fn post_printed_issues(&mut self,id:&str,day:i64) {
        for key in ["office","activity"] {
            self.post_printed_issue(id, key, day);
        }
    }

    pub(in crate::formal_bootstrap) fn post_printed_issue(&mut self,id:&str,key:&str,day:i64) {
        if self.org_registry.allocation.stopped(id,key) {return;}
        let (state,_,_,_)=self.paper_plan(id,key,day);
        let book=&mut self.org_registry.allocation;
        if state.ordered>0 || state.ready>0 || state.carry>0 || book.policy(id,key).is_some() {
            book.entry(id,key).printed=Some(state);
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
        w.post_organization_payment("print_dues",id,&person,30,FundPayment::Dues)?;
        w.apply_player_allocation(id,AllocationChange::Target("office".into(),Some(Satisfaction::Low)))?;
        let day=w.clock.current_day();
        let before=w.ledger.cash_conservation();
        let q=w.quote_organization_goods(id,"paper",1)?;
        w.purchase_association_supplies(id,day)?;
        w.post_printed_issues(id,day);
        assert_eq!(w.organization_fund(id).unwrap().cash,30-q.amount_centimes);
        assert_eq!(w.organization_procurements(id).count(),1);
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

