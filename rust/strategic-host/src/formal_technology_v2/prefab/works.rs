use super::*;
use super::super::work_orders::Proof;

impl Report {
    pub(in crate::formal_bootstrap::technology_v2) fn observation_site(&self)->(&str,i64,AdminId){
        (&self.owner,self.day,self.d)
    }
    pub(in crate::formal_bootstrap::technology_v2) fn different_site(&self,old:&Self)->bool{
        self.d!=old.d && self.center!=old.center
    }
}
impl InitialWorld {
    pub(super) fn observe_housing_work(&mut self,r:&Report){
        if self.paid_housing_comparison(r){self.observe_paid_work(Proof::Housing(r.clone()));}
    }
    // Only two or more units from the existing 46 m² specification and
    // a separate repair wage in that district on the same review date.
    pub(in crate::formal_bootstrap::technology_v2) fn paid_housing_comparison(&self,r:&Report)->bool{
        if !(2..=100_000).contains(&r.conventional) || r.conventional as u64>=r.need
            || !(1..=MAX_AMOUNT).contains(&r.rate) || !self.housing_road_record(&r.road,r.d,r.day){return false;}
        let l=&self.ledger;
        let Ok(worker)=l.opening_class_account(&r.center,0) else{return false};
        let Some(pay)=r.rate.checked_mul(240*r.conventional) else{return false};
        let key=r.standard();
        let wage=format!("{key}:construction-pay");
        let repair=format!("{key}:repair");
        let payer=r.payer();
        let minute=r.day*MINUTES_PER_DAY;
        let seller=Ledger::market_account_id(&r.market);
        l.has_payment_batch(&key) && l.payment_minute(&wage)==Some(minute)
            && l.has_payment(&wage,&payer,&worker,pay,"wage",&r.center)
            && l.payment_minute(&repair)==Some(minute)
            && l.posted_amount(&repair,&payer,&worker,"wage",&r.center).is_some_and(|n|n>0 && n%r.rate==0)
            && HOUSING_GOODS.iter().all(|g|{
                let id=format!("{key}:{g}");
                l.payment_minute(&id)==Some(minute) && l.posted_amount(&id,&payer,&seller,"goods",g).is_some_and(|n|n>0)
            })
    }
}
