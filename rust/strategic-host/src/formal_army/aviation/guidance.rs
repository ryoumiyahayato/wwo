// Monthly rainfall is the existing game's visibility proxy, not a
// measurement of cloud or fog. Never extend take-off to a wet runway.
use super::*;
use crate::l0_seasons::{crop_day,Shock,wet_road_month};
use fighter::Task::{FitRadio,Vector};
pub(super) const GUIDE:&str="radar_directed_interception";
fn limited(p:[f64;2],day:i64)->bool{
    wet_road_month(p,day-1) && crop_day(day-1,p).shock!=Shock::Flood
}
fn fitted(log:&[Entry])->bool{
    log.iter().any(|r|matches!(r.job.mission,Mission::Fighter(FitRadio)))
}
fn qualified(log:&[Entry])->bool{
    log.iter().any(|r|matches!(r.job.mission,Mission::Fighter(fighter::Task::Standby(_))))
        && fighter::ready(log)
}
impl Job{
    pub(super) fn vector(&self)->bool{matches!(self.mission,Mission::Fighter(Vector(_)))}
    pub(super) fn guide_qualified(&self,w:&InitialWorld)->bool{
        if !w.technology_known_by(&self.owner,GUIDE,self.day-1){return false;}
        match &self.mission{
            Mission::Fighter(FitRadio)=>true,
            Mission::Fighter(Vector(p))=>p.valid(w,self) && p.km<=20 && limited(p.point,self.day),
            _=>false,
        }
    }
}
impl Entry{
    pub(super) fn guide_valid(&self,prior:&[Entry])->bool{
        match self.job.mission{
            Mission::Fighter(FitRadio)=>!fitted(prior) && qualified(prior),
            Mission::Fighter(Vector(_))=>fitted(prior) && qualified(prior),
            _=>true,
        }
    }
    pub(super) fn can_acquire(&self,w:&InitialWorld,target:&Entry,t:i64,live:bool)->bool{
        let j=&self.job;
        let Some(post)=self.fighter_station(t) else{return false;};
        let Some(point)=target.air_position(t) else{return false;};
        if !j.vector(){return sortie::dry(point,self.activity_day()) && sortie::dry(post,self.activity_day());}
        if !self.patched || self.alert.as_ref().is_none_or(|a|a.source!=target.job.base.trainer)
            || live && !self.net_live(w) || ground_distance_metres(point,post)>3000.
            || crop_day(j.day-1,point).shock==Shock::Flood || !target.airborne_before(w,t-5){return false;}
        let origin=j.base.strip[0].map(|n|f64::from(n)/1_000_000.);
        // A new two-sweep fix, not a stale original warning. Only gate
        // contact. Use the normal one pass, ammunition and damage limits.
        [t-5,t].into_iter().all(|at|target.air_position(at).is_some_and(|p|ground_distance_metres(p,origin)<=20_000.))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn vector_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1944 && (!self.vector_jobs(o,day,true).is_empty()
            || self.vector_record(o,day-1) && self.air_course(o,day,trials::Course::Direction))
    }
    pub(in crate::formal_bootstrap) fn vector_record(&self,o:&str,day:i64)->bool{
        self.armies.air.logs.values().any(|log|{
            let i=log.partition_point(|e|e.job.day<=day);
            log.first().is_some_and(|r|r.job.owner==o) && qualified(&log[..i])
        })
    }
    pub(super) fn vector_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !self.technology_known_by(o,network::NET,day-1) || !self.technology_known_by(o,support::SIGNAL,day-1)
            || !study && !self.technology_known_by(o,GUIDE,day-1){return out;}
        for watch in self.radar_jobs(o,day,false){
            if !matches!(watch.mission,Mission::Radar(radar::Stage::Watch)){continue;}
            let b=&watch.base;
            let Some(log)=self.armies.air.logs.get(&b.trainer) else{continue;};
            if !qualified(log) || !self.air_dry(b,day) || !self.military_phone_bench(o,&b.center,b.d,day,true){continue;}
            let carry=network::stock(log);
            let job=|task|Job{mission:Mission::Fighter(task),..watch.clone()};
            let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
            for (id,a) in &self.armies.units{
                if a.government!=o || a.destination.is_some() || self.deployed_district(a)!=Some(b.d)
                    || !self.patrol_recipient(id,o) || !limited(a.point,day) || self.validate_concession_entry(o,a.point).is_err(){continue;}
                let Some(km)=sortie::range(b,a.point).filter(|n|*n<=20) else{continue;};
                let j=job(Vector(network::Plan{post:id.clone(),point:a.point,km,carry}));
                if !ready(&j){continue;}
                if fitted(log){out.push(j);}
                else{
                    let fit=job(FitRadio);
                    if ready(&fit){out.push(fit);}
                    break;
                }
            }
        }
        out
    }
    pub(super) fn vector_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(GUIDE){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|p.job.vector() || matches!(p.job.mission,Mission::Fighter(FitRadio))){
            out.signed(GUIDE,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                match &j.mission{
                    Mission::Fighter(FitRadio)=>out.installed(GUIDE,j.day,&j.base.center,"地面引导台与战斗机收发机"),
                    Mission::Fighter(Vector(p)) if r.challenge.is_some()=>out.used(GUIDE,j.day,&p.post,1,"次湿区实引导"),
                    _=>{}
                }
            }
        }
    }
}
