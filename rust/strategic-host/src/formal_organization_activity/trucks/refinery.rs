//! Compare the refinery's own cracking shifts with the fuel actually
//! purchased for its incoming loads. A market invoice has no named refiner.
use super::*;

const TOPIC:&str="catalytic_refining";
const OBSERVATIONS:usize=5;

impl InitialWorld {
    fn refinery_interval(&self)->i64 {
        i64::from(self.technologies()[TOPIC].research_days.div_ceil((OBSERVATIONS-1) as u16))
    }

    fn refinery_run(&self,r:&Run,p:&IndustrialPlant)->bool {
        let day=i64::from(r.day)-i64::from(r.morning);
        if p.recipe!="oil_refinery" || crate::calendar::date_at_day(day).0<1936
            || r.buyer_shift!=p.production_payment_reference(day*MINUTES_PER_DAY)
            || !shift_present(&self.ledger,p,day as u32,&r.buyer_shift)
            || self.enterprises.lines.get(&r.buyer).and_then(|l|l.method_on(day))
                .is_none_or(|m|m.id!="oil_refinery.cracking" || m.inputs_milli.get(&r.good).is_none_or(|&n|n==0))
            {return false;}
        // An outside supplier counts only after withdrawal from its actual
        // tank. A kerosene purchase is solely evidence of our own operation.
        r.petrol.as_ref().is_none_or(|fuel|fuel.seller!=p.account()
            && self.valid_petrol_delivery(&r.center,r.kilograms(),&fuel.seller,
                &format!("{}:oil",r.batch()),&fuel.reference))
    }

    fn clear_refinery_run(&self,r:&Run)->bool {
        let batch=r.batch();
        !self.ledger.disputed(&r.buyer_shift) && !self.ledger.disputed(&format!("{batch}:oil"))
            && !self.ledger.disputed(&format!("{batch}:driver"))
            && (r.adapter()==0 || !self.ledger.disputed(&format!("{batch}:adapter")))
    }

    // Use the paid run after the vehicle and any conversion are registered.
    pub(super) fn record_refinery_run(&mut self,buyer:&str) {
        let Some(p)=self.funded_site_base(buyer).filter(|p|p.recipe=="oil_refinery") else {return};
        let owner=p.organization();
        let book=&self.activity.trucks;
        let v=&book.fleet[buyer];
        let r=v.latest.as_ref().unwrap_or(&v.purchase);
        let day=i64::from(r.day);
        let shift=day-i64::from(r.morning);
        if !self.refinery_run(r,p) || !self.clear_refinery_run(r)
            || self.research_committed_from(&owner,TOPIC).is_some() || self.technology_known_by(&owner,TOPIC,day)
            || !self.retained_prerequisites(&owner,&self.technologies()[TOPIC],shift-1)
            {return;}
        let mut rows=book.refinery.get(&owner).into_iter().flatten()
            .filter(|prior|self.clear_refinery_run(prior)).cloned().collect::<Vec<_>>();
        if rows.len()>=OBSERVATIONS || rows.last().is_some_and(|last|day-i64::from(last.day)<self.refinery_interval()) {
            return;
        }
        rows.push(r.clone());
        self.activity.trucks.refinery.insert(owner,rows);
    }

    pub(in crate::formal_bootstrap) fn refinery_practice(&self,owner:&str)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(p)=self.funded_site_base(f).filter(|p|p.recipe=="oil_refinery") else {return false};
        let Some(v)=self.activity.trucks.fleet.get(f) else {return false};
        let r=v.latest.as_ref().unwrap_or(&v.purchase);
        (0..=TERM).contains(&(self.clock.current_day()-i64::from(r.day)))
            && p.organization()==owner && self.truck_site(p) && self.clear_refinery_run(r) && self.refinery_run(r,p)
    }

    pub(in crate::formal_bootstrap) fn pending_refinery_run(&self,owner:&str,id:&str)->bool {
        id==TOPIC && self.activity.trucks.refinery.get(owner).is_some_and(|rows|
            rows.len()+1==OBSERVATIONS && rows.iter().all(|r|self.clear_refinery_run(r)))
            && self.refinery_practice(owner)
    }

    pub(in crate::formal_bootstrap) fn refinery_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        id==TOPIC && self.activity.trucks.refinery.get(owner).is_some_and(|rows|
            rows.len()==OBSERVATIONS && i64::from(rows[OBSERVATIONS-1].day)<=day)
    }

    pub(in crate::formal_bootstrap) fn refinery_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))> {
        let rows=self.activity.trucks.refinery.get(owner)?;
        Some((TOPIC,rows.len(),rows.last()?.day,("裂化班与本厂车领油对照","班")))
    }

    pub(super) fn validate_refinery_runs(&self)->io::Result<()> {
        let book=&self.activity.trucks;
        let bad=||invalid("炼厂领油、司机工资与裂化班记录不符");
        for (owner,rows) in &book.refinery {
            let paid=self.research_committed_from(owner,TOPIC);
            if rows.is_empty() || rows.len()>OBSERVATIONS || rows.len()==OBSERVATIONS && paid.is_some() {return Err(bad());}
            let mut prev=None;
            for r in rows {
                let day=i64::from(r.day);
                let Some(v)=book.fleet.get(&r.buyer) else {return Err(bad())};
                let Some(p)=self.funded_site_base(&r.buyer) else {return Err(bad())};
                if p.organization()!=*owner || r.center!=v.purchase.center || r.day<v.purchase.day
                    || r.day>v.latest.as_ref().unwrap_or(&v.purchase).day || r.build.is_some()!=(r.day==v.purchase.day)
                    || prev.is_some_and(|d:i64|day-d<self.refinery_interval())
                    || !self.valid_truck_run(r,true) || !self.refinery_run(r,p)
                    || !self.retained_prerequisites(owner,&self.technologies()[TOPIC],day-i64::from(r.morning)-1)
                    || self.technology_known_by(owner,TOPIC,day-1) || paid.is_some_and(|start|start<day) {return Err(bad());}
                prev=Some(day);
            }
        }
        Ok(())
    }
}
