use super::*;

// The final school roster releases the trainer. Civil flights use separate
// airframes, but share the strip and the local labour pool.
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct AirBase {
    pub works:String,pub center:String,pub market:String,pub pool:String,pub d:AdminId,
    pub strip:[[i32;2];2],pub petrol:bool,
    pub school:String,pub trainer:String,pub roster:String,
    pub training:[i64;3],pub ready:i64,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn civilian_engine_committed(&self,works:&str)->bool{
        self.technology_v2.air.suppliers.contains_key(works)
    }
    pub(in crate::formal_bootstrap) fn completed_air_school(&self,gov:&str,day:i64)->bool{
        self.technology_v2.air.fields.values().any(|f|f.site.owner==gov && f.service()==(30,3)
            && f.log.iter().rev().find(|w|w.task.group()==4).is_some_and(|w|w.day<=day))
    }
    pub(in crate::formal_bootstrap) fn paid_air_base(&self,gov:&str,works:&str,day:i64)->Option<AirBase>{
        let f=self.technology_v2.air.fields.get(works)?;
        let s=&f.site;
        if s.owner!=gov || f.service()!=(30,3) || f.log.binary_search_by_key(&day,|v|v.day).is_ok()
            || self.foreign_slot(works,day){return None;}
        let ready=f.log.iter().rev().find(|v|v.task.group()==4)?.day;
        if ready>=day{return None;}
        let receipt=|task|f.log.iter().find(|v|v.task==task).map(|v|s.batch(v.day));
        let training=f.log.iter().filter(|v|v.day>ready-30 && v.day<=ready
            && matches!(v.task,Training(_)) && v.flight.is_some()).map(|v|v.day).collect::<Vec<_>>().try_into().ok()?;
        Some(AirBase{works:s.works.clone(),center:s.center.clone(),market:s.market.clone(),
            pool:s.pool.clone(),d:s.d,strip:s.strip,petrol:s.petrol,ready,training,
            school:receipt(Academy(15))?,trainer:receipt(Frame(13))?,roster:s.batch(ready)})
    }
    pub(in crate::formal_bootstrap) fn air_dry(&self,base:&AirBase,day:i64)->bool{
        self.technology_v2.air.fields.get(&base.works)
            .is_some_and(|f|f.site.strip==base.strip && f.site.flyable(day))
    }
    pub(in crate::formal_bootstrap) fn military_airfields(&self,gov:&str,day:i64)->Vec<AirBase>{
        let a=&self.technology_v2.air;
        if a.fields.is_empty() || !self.technology_known_by(gov,SCHOOL,day-1){return Vec::new();}
        let Some(book)=self.administrative_market_book() else{return Vec::new()};
        a.fields.values().filter_map(|f|{
            let s=&f.site;
            let b=self.paid_air_base(gov,&s.works,day)?;
            if self.jurisdiction_controller(s.d)!=Some(gov) || self.supply_controller(s.d)!=Some(gov)
                || self.administration().get(s.d)?.contested || !f.clear(&self.ledger)
                || book.pool_markets.get(&s.pool)!=Some(&s.center) || book.fixed_residence_district(&s.pool)!=Some(s.d)
                || self.yard_shifts().chain(self.phone_shifts()).any(|p|p==&s.pool)
                || a.reserved.iter().any(|(r,_)|r.center==s.center || r.pool==s.pool)
                || a.foreign.booked.iter().flat_map(|q|q.crews()).any(|(p,_)|p==&s.pool)
                || a.ground.values().any(|q|q.dest.ground.center==s.center || q.dest.ground.pool==s.pool){
                return None;
            }
            Some(b)
        }).collect()
    }
}
