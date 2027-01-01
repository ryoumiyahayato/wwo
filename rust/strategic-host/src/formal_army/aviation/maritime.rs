// One patrol follows a single escorted ship. The aircraft signals by
// coloured panel, visible to that vessel within 3 km. No radio is assumed.
use super::*;
use crate::formal_bootstrap::navy::SeaWatch;
pub(super) const TOPIC:&str="maritime_anti_submarine_patrol";

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patrol{pub(super) watch:SeaWatch,pub(super) km:i64}
impl Patrol{
    pub(super) fn wheels(&self)->[i64;2]{
        let at=self.watch.at();
        [at-5-self.km,at+10+self.km]
    }
    pub(super) fn qualified(&self,w:&InitialWorld,j:&Job)->bool{
        let o=&j.owner;
        [TOPIC,RECON,"active_sonar","convoy_escort"].iter().all(|s|w.technology_known_by(o,s,j.day-1))
            && self.watch.fit(w,o,j.day) && sortie::range(&j.base,self.watch.point())==Some(self.km)
    }
    pub(super) fn label(&self)->String{
        let t=self.watch.at()%DAY;
        format!("海空反潜 · 订舱{} · {:02}:{:02}交接 · 单程{}公里 · 游戏模拟海况≤2 · 实遇由{}另耗四分之一日煤",
            self.watch.ticket(),t/60,t%60,self.km,self.watch.escort)
    }
}
impl Entry{
    pub(super) fn signal_at(&self)->Option<i64>{
        match &self.job.mission{Mission::Maritime(p)=>Some(p.watch.at()),_=>None}
    }
    pub(super) fn valid_signal(&self,w:&InitialWorld,now:i64)->bool{
        let Some((key,coal))=&self.signal else{return true;};
        let Mission::Maritime(p)=&self.job.mission else{return false;};
        let at=p.watch.at();
        at<=now && self.airborne_before(w,at) && self.airborne_before(w,at+1)
            && p.watch.consumed(w,key,*coal)
    }
    pub(super) fn sea_note(&self)->String{
        self.signal.as_ref().map_or_else(String::new,|(_,n)|format!(" · 实报接触，舰上另耗煤{n}千克"))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn sea_air_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1943 && (!self.maritime_jobs(o,day,true).is_empty()
            || self.air_course(o,day,trials::Course::Sea))
    }
    pub(super) fn maritime_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut jobs=Vec::new();
        if !study && !self.technology_known_by(o,TOPIC,day-1)
            || ![RECON,"active_sonar","convoy_escort"].iter().all(|s|self.technology_known_by(o,s,day-1))
            || self.declared_opponent(o).is_none(){return jobs;}
        let watches=self.sea_watches(o,day);
        if watches.is_empty(){return jobs;}
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.iter().any(|r|!r.clear(self)) || !self.air_dry(&b,day){continue;}
            for watch in &watches{
                let Some(km)=sortie::range(&b,watch.point()) else{continue;};
                let job=|mission|Job{owner:o.into(),day,base:b.clone(),mission};
                let flight=job(Mission::Maritime(Patrol{watch:watch.clone(),km}));
                let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
                if !ready(&flight){continue;}
                let j=if !battery::converted(log){job(Mission::Convert)}
                    else if survey::wear(log)>=3{job(Mission::Overhaul)}else{flight};
                if ready(&j) && !jobs.contains(&j){jobs.push(j);}
            }
        }
        jobs
    }
    pub(in crate::formal_bootstrap) fn paid_air_signal(&self,key:&str,edge:&str,ticket:u64,at:i64)->bool{
        self.armies.air.logs.values().any(|v|v.binary_search_by_key(&(at/DAY),|r|r.job.day).ok().is_some_and(|i|{
            let e=&v[i];
            matches!(&e.job.mission,Mission::Maritime(p) if p.watch.corresponds(edge,ticket,at))
                && e.signal.as_ref().is_some_and(|s|s.0==key)
        }))
    }
    pub(in crate::formal_bootstrap) fn deliver_sea_signals(&mut self,now:i64){
        self.deliver_float_reports(now);
        let mut ready=Vec::new();
        for (id,v) in &self.armies.air.logs{
            let Some(e)=v.last() else{continue;};
            let Mission::Maritime(p)=&e.job.mission else{continue;};
            if p.watch.at()!=now || e.signal.is_some() || e.leg!=Some(sortie::Leg::Flying)
                || self.supply_controller(e.job.base.d)!=Some(e.job.owner.as_str())
                || self.jurisdiction_controller(e.job.base.d)!=Some(e.job.owner.as_str())
                || self.administration().get(e.job.base.d).is_none_or(|d|d.contested)
                || e.stopped() || v.iter().any(|r|!r.clear(self))
                || e.air_position(now).is_none_or(|x|ground_distance_metres(x,p.watch.point())>1.){continue;}
            ready.push((id.clone(),e.job.owner.clone(),p.watch.clone()));
        }
        for (id,o,w) in ready{
            let report=self.signal_escort(&o,&w);
            self.armies.air.logs.get_mut(&id).unwrap().last_mut().unwrap().signal=report;
        }
    }
    pub(super) fn maritime_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Maritime(_))){
            out.signed(TOPIC,p.job.day,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for e in log.iter().filter(|e|e.job.owner==o && e.clear(self)){
                if let Mission::Maritime(p)=&e.job.mission{
                    if e.signal.is_some(){out.used(TOPIC,e.job.day,&p.watch.escort,1,"次实机递报引导声呐");}
                    else if e.returned() && !e.stopped(){out.used(TOPIC,e.job.day,&p.watch.escort,1,"次随票实飞");}
                }
            }
        }
    }
}
