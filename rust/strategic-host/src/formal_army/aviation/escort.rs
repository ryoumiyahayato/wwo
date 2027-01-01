// One strip booking covers two distinct machines. The cover fighter has
// the same route and time on station, and can break one pursuit only.
use super::*;
use bomber::Task::{Escort,Raid};
pub(super) const TOPIC:&str="formation_escort";

impl Job{
    pub(super) fn escorted(&self)->bool{matches!(self.mission,Mission::Bomber(Escort(_)))}
}
impl Entry{
    pub(super) fn screened_hit(&self)->bool{
        self.screened.as_ref().is_some_and(|d|d.damage)
    }
    pub(super) fn valid_screen(&self,w:&InitialWorld,prior:&[Entry])->bool{
        if !self.job.escorted(){return self.screened.is_none();}
        if !fighter::ready(prior){return false;}
        if let Some(d)=&self.screened{
            if !self.airborne_before(w,d.t) || self.recall_time(w)==Some(d.t)
                || !w.armies.air.logs.get(&d.source).is_some_and(|v|v.binary_search_by_key(&self.job.day,Entry::activity_day).ok()
                    .and_then(|i|v[i].challenge.as_ref()).is_some_and(|c|c.target==self.job.base.trainer && c.t==d.t)){
                return false;
            }
        }
        self.intercepted.as_ref().is_none_or(|d|self.screened.as_ref().is_some_and(|s|s.t<d.t))
    }
    pub(super) fn escort_note(&self)->&'static str{
        if self.screened_hit(){" · 护航机交火受损，须另修"}
        else if self.screened.is_some(){" · 护航机已耗弹阻拦一次"}
        else{""}
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn escort_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1917 && self.technology_known_by(o,fighter::TOPIC,day-1)
            && (self.bomber_jobs(o,day,false).iter().any(|j|self.escort_plan(j).is_some())
                || self.escort_record(o,day-1) && self.air_course(o,day,trials::Course::Pair))
    }
    pub(in crate::formal_bootstrap) fn escort_record(&self,o:&str,day:i64)->bool{
        self.armies.air.logs.values().any(|log|{
            let prior=&log[..log.partition_point(|r|r.job.day<=day)];
            prior.first().is_some_and(|r|r.job.owner==o) && prior.iter().any(|r|
                matches!(r.job.mission,Mission::Bomber(bomber::Task::Drill)) && r.returned() && !r.stopped())
                && prior.iter().any(|r|matches!(r.job.mission,Mission::Fighter(fighter::Task::Drill))
                    && r.returned() && !r.stopped())
        })
    }
    pub(super) fn escort_plan(&self,j:&Job)->Option<Job>{
        let Mission::Bomber(Raid(q))=&j.mission else{return None;};
        let log=self.armies.air.logs.get(&j.base.trainer)?;
        if !fighter::ready(log){return None;}
        let pair=Job{mission:Mission::Bomber(Escort(q.clone())),..j.clone()};
        if !self.air_headcount(&j.base.pool,j.day,pair.crew()) || self.air_watch_quote(pair.clone()).is_none(){return None;}
        Some(pair)
    }
    pub(super) fn escort_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|p.job.escorted()){
            out.signed(TOPIC,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                if j.escorted() && r.flew(){
                    out.used(TOPIC,j.day,&j.base.center,1,"次双机实飞护航");
                }
            }
        }
    }
}
