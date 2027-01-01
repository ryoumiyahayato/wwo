//! A fully paid tyre pair contributes once. Either the original works
//! encounters a later rubber shortage on that axle, or a different pressure
//! works operates a purchased synthetic pair on its own loaded truck.
use super::*;
const N:usize=5;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Comparison {
    fit:Offer,
    run:Run,
    shortage:Option<Offer>,
}
impl Comparison {
    fn day(&self)->u32{self.shortage.as_ref().map_or(self.run.day,|q|q.day)}
    fn firm(&self)->&str{if self.shortage.is_some(){&self.fit.works}else{&self.run.buyer}}
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_{
        std::iter::once(&self.fit).chain(self.shortage.as_ref()).flat_map(|q|
            [Some(q.shift.clone()),Some(q.source.batch()),Some(q.source.buyer_shift.clone()),
                q.prior.map(|d|format!("tyres:{}:{d}",q.source.buyer))].into_iter().flatten())
            .chain([self.fit.batch(),self.run.batch(),self.run.buyer_shift.clone()])
    }
    fn clear(&self,w:&InitialWorld)->bool{
        // The new day's pay_truck closes before the clock crosses midnight.
        // Validate its posted batch now. Full receipt validation follows on reload.
        let key=self.run.batch();
        let paid=if i64::from(self.run.day)==w.clock.current_day()+1{
            w.ledger.has_payment_batch(&key) && !w.ledger.disputed(&self.run.buyer_shift)
                && !w.ledger.disputed(&format!("{key}:driver")) && !w.ledger.disputed(&format!("{key}:oil"))
        }else{w.clear_haul(&self.run)};
        w.clear_haul(&self.fit.source) && paid && w.clear_tyre(&self.fit)
            && self.shortage.as_ref().is_none_or(|q|w.clear_haul(&q.source) && !w.ledger.disputed(&q.shift))
    }
    fn source(&self,w:&InitialWorld,owner:&str)->bool{
        let Some(p)=w.funded_site_base(self.firm()) else{return false};
        let day=i64::from(self.day());
        let q=&self.fit;
        let r=&self.run;
        if p.organization()!=owner || p.recipe!="chemical_works" || r.buyer!=q.source.buyer
            || r.center!=q.source.center || r.axle!=Some(q.day) || r.day<=q.day
            || !w.valid_truck_run(r,true) || !w.archive_tyre_payment(q)
            || !w.retained_prerequisites(owner,&w.technologies()[TOPIC],i64::from(q.day)-1)
            || !w.retained_prerequisites(owner,&w.technologies()[TOPIC],day-1)
            || crate::calendar::date_at_day(day-1).0<i64::from(w.technologies()[TOPIC].available_from)
            || w.technology_known_by(owner,TOPIC,day-1){return false;}
        if let Some(n)=&self.shortage{
            !q.synthetic && n.synthetic && w.valid_tyre_quote(n) && n.prior==Some(q.day)
                && n.source.buyer==r.buyer && n.source.center==r.center && n.source.day>r.day
                && q.works==n.works && n.shift!=q.shift
        }else{
            let d=r.day.saturating_sub(u32::from(r.morning));
            q.synthetic && q.works!=r.buyer && d>q.day && w.tyre_pressure(p,d)
                && r.buyer_shift==p.production_payment_reference(i64::from(d)*MINUTES_PER_DAY)
                && w.funded_site_base(&q.works).is_some_and(|m|m.organization()!=owner)
        }
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn rubber_learned(&self,owner:&str,id:&str,day:i64)->bool{
        id==TOPIC && self.activity.trucks.tyres.lessons.get(owner)
            .and_then(|v|v.get(N-1)).is_some_and(|c|i64::from(c.day())<=day)
    }
    pub(in crate::formal_bootstrap) fn pending_rubber(&self,owner:&str,id:&str,day:i64)->bool{
        id==TOPIC && self.activity.trucks.tyres.lessons.get(owner).is_some_and(|v|
            v.len()==N-1 && (0..=i64::from(self.tyre_interval())+TERM).contains(&(day-i64::from(v[N-2].day())))
                && v.iter().all(|r|r.clear(self)))
    }
    pub(in crate::formal_bootstrap) fn rubber_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let rows=self.activity.trucks.tyres.lessons.get(owner)?;
        let last=rows.last()?;
        Some((TOPIC,rows.len(),last.day(),(if last.shortage.is_some(){"已售天然胎重载后缺胶复询"}else{"外厂合成胎实购重载"},"批")))
    }
    pub(super) fn validate_tyre_lessons(&self)->io::Result<()>{
        let mut invoices=BTreeSet::new();
        let bad=||invalid("轮胎原装配单、重载工班或缺料复询记录不符");
        for (owner,rows) in &self.activity.trucks.tyres.lessons{
            let paid=self.research_committed_from(owner,TOPIC);
            if rows.is_empty() || rows.len()>N || rows.len()==N && paid.is_some(){return Err(bad());}
            for (i,row) in rows.iter().enumerate(){
                if !invoices.insert(row.fit.batch()) || paid.is_some_and(|day|day<i64::from(row.day()))
                    || !self.tyre_comparable(&rows[..i],row) || !row.source(self,owner){return Err(bad());}
            }
        }
        Ok(())
    }
    // The real pressure works receives the heavy axle from another firm.
    // Count only a new paid heavy trip with its own evidence of production.
    pub(in crate::formal_bootstrap::organization_activity::trucks) fn observe_purchased_tyre(&mut self,r:&Run){
        let Some(day)=r.axle else{return};
        let Some(f)=self.activity.trucks.tyres.fitted.get(&r.buyer) else{return};
        let Some(p)=self.funded_site_base(&r.buyer) else{return};
        let shift_day=r.day.saturating_sub(u32::from(r.morning));
        let prior=i64::from(r.day)-1;
        if !f.q.synthetic || f.q.day!=day || f.q.works==r.buyer || p.recipe!="chemical_works"
            || shift_day<=day || !self.tyre_pressure(p,shift_day)
            || self.funded_site_base(&f.q.works).is_none_or(|m|m.organization()==p.organization())
            || !self.archive_tyre_payment(&f.q)
            || r.buyer_shift!=p.production_payment_reference(i64::from(shift_day)*MINUTES_PER_DAY)
            || !self.retained_prerequisites(&p.organization(),&self.technologies()[TOPIC],prior)
            || crate::calendar::date_at_day(prior).0<i64::from(self.technologies()[TOPIC].available_from){return;}
        self.compare_tyre(Comparison{fit:f.q.clone(),run:r.clone(),shortage:None});
    }
    fn tyre_interval(&self)->u32{
        u32::from(self.technologies()[TOPIC].research_days.div_ceil((N-1) as u16)).max(1)
    }
    fn tyre_comparable(&self,rows:&[Comparison],next:&Comparison)->bool{
        rows.len()<N && rows.last().is_none_or(|r|next.day().saturating_sub(r.day())>=self.tyre_interval())
            && rows.iter().all(|r|r.fit.batch()!=next.fit.batch() && r.run.batch()!=next.run.batch()
                && r.firm()==next.firm() && r.run.center==next.run.center
                && r.shortage.is_some()==next.shortage.is_some())
    }
    fn compare_tyre(&mut self,c:Comparison){
        let Some(p)=self.funded_site_base(c.firm()) else{return};
        let owner=p.organization();
        if !self.truck_site(p) || self.credit_center(p).ok().as_ref()!=Some(&c.run.center)
            || !self.retained_prerequisites(&owner,&self.technologies()[TOPIC],i64::from(c.fit.day)-1)
            || self.research_committed_from(&owner,TOPIC).is_some()
            || self.technology_known_by(&owner,TOPIC,i64::from(c.day())) || !c.clear(self)
            || self.activity.trucks.tyres.lessons.get(&owner).is_some_and(|v|
                !self.tyre_comparable(v,&c) || !v.iter().all(|r|r.clear(self))){return;}
        self.activity.trucks.tyres.lessons.entry(owner).or_default().push(c);
    }
    pub(super) fn compare_tyre_shortage(&mut self,q:&Offer){
        let Some(f)=self.activity.trucks.tyres.fitted.get(&q.source.buyer) else{return};
        let Some(r)=f.runs.last() else{return};
        if f.q.synthetic || !q.synthetic || q.prior!=Some(f.q.day) || f.q.works!=q.works
            || q.source.day<=r.day || q.shift==f.q.shift || !self.archive_tyre_payment(&f.q){return;}
        let org=self.funded_site_base(&q.works).unwrap().organization();
        let d=i64::from(q.day)-1;
        if !self.retained_prerequisites(&org,&self.technologies()[TOPIC],d)
            || crate::calendar::date_at_day(d).0<i64::from(self.technologies()[TOPIC].available_from){return;}
        self.compare_tyre(Comparison{fit:f.q.clone(),run:r.clone(),shortage:Some(q.clone())});
    }
}
