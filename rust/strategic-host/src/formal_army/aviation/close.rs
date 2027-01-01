// An attack already ordered on the ground can reserve a bomber before the
// march. Pay the field set and the receiving desk even if the march fails.
use super::*;
use bomber::{Plan,Task::{Close,Desk,Drill,Raid,Escort}};

pub(super) const CLOSE:&str="close_air_support";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Advance{origin:[f64;2],goal:MilitaryCell}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct StandDown{pub(super) at:i64,signer:String}

impl Advance{
    pub(super) fn valid(&self,w:&InitialWorld,j:&Job,q:&Plan)->bool{
        strategic(self.goal) && (-180. ..=180.).contains(&self.origin[0]) && (-90. ..=90.).contains(&self.origin[1])
            && sortie::range(&j.base,self.origin).is_some()
            && w.world_military_cell_at(q.point,self.goal.size_km)==Some(self.goal)
            && w.support_set_record(&q.ally,&j.owner,j.day)
    }
}
fn desk(log:&[Entry])->bool{log.iter().any(|r|matches!(r.job.mission,Mission::Bomber(Desk)))}
impl Job{
    pub(super) fn front_call(&self)->Option<(&Plan,&Advance)>{
        match &self.mission{Mission::Bomber(Close(q,a))=>Some((q,a)),_=>None}
    }
}
impl Entry{
    pub(super) fn close_valid(&self,prior:&[Entry])->bool{
        match &self.job.mission{
            Mission::Bomber(Desk)=>!desk(prior) && bomber::ready(prior),
            Mission::Bomber(Close(..))=>desk(prior),
            _=>true
        }
    }
    pub(super) fn close_live(&self,w:&InitialWorld)->bool{
        let j=&self.job;
        let Some((q,a))=j.front_call() else{return true;};
        if !q.live(w,&j.owner) || self.stand_down.is_some(){return false;}
        let u=&w.armies.units[&q.ally];
        u.point!=a.origin && same_space(u.cell,a.goal) && u.destination.is_none_or(|v|v==a.goal)
            && ground_distance_metres(u.point,q.point)<=5000. && sortie::range(&j.base,u.point).is_some()
            && w.army_directive(&q.ally).posture==ArmyPosture::Attack
            && w.close_set_paid(&q.ally,&j.owner,j.day)
            && w.jurisdiction_controller(j.base.d)==Some(j.owner.as_str())
            && w.supply_controller(j.base.d)==Some(j.owner.as_str())
            && w.administration().get(j.base.d).is_some_and(|d|!d.contested)
            && j.day==w.clock.current_day() && self.clear(w)
    }
    pub(super) fn can_stop(&self,w:&InitialWorld,o:&str)->Option<String>{
        let j=&self.job;
        if !(matches!(j.mission,Mission::Bomber(Raid(_)|Close(..)|Escort(_))) || self.deck_recall().is_some())
            || self.stand_down.is_some() || self.release.is_some() || self.stopped()
            || j.owner!=o || !matches!(self.leg,Some(sortie::Leg::Booked|sortie::Leg::Flying))
            || w.clock.snapshot().total_minutes>=self.strike_minute().or_else(||self.deck_recall())?{return None;}
        Some(format!("watch:stop:{}",j.batch()))
    }
    pub(super) fn valid_stop(&self,now:i64)->bool{
        let Some(s)=&self.stand_down else{return true;};
        let Some(t)=self.strike_minute().or_else(||self.deck_recall()) else{return false;};
        !s.signer.is_empty() && s.at>=self.job.day*DAY && s.at<=now && s.at<t && self.release.is_none()
            && self.wheels().is_some_and(|[up,_]|if self.flew(){s.at>=up}else{s.at<up})
    }
}
impl InitialWorld{
    pub(super) fn stop_air_watch(&mut self,o:&str,key:&str)->io::Result<()>{
        let serial=self.armies.air.logs.iter().find(|(_,v)|v.last().and_then(|r|r.can_stop(self,o)).as_deref()==Some(key))
            .map(|(k,_)|k.clone()).ok_or_else(||invalid("已错过停飞或召回时段"))?;
        self.armies.air.logs.get_mut(&serial).unwrap().last_mut().unwrap().stand_down=
            Some(StandDown{at:self.clock.snapshot().total_minutes,signer:self.player.clone()});
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn close_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1939 && (!self.close_jobs(o,day,true).is_empty()
            || self.close_record(o,day-1) && self.air_course(o,day,trials::Course::Forward))
    }
    pub(in crate::formal_bootstrap) fn close_record(&self,o:&str,day:i64)->bool{
        self.radio_record(o,"air_ground_radio",day) && self.armies.air.logs.values().flatten().any(|e|
            e.job.owner==o && e.job.day<=day && matches!(e.job.mission,Mission::Bomber(Drill)) && e.returned() && !e.stopped())
    }
    pub(super) fn close_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut jobs=Vec::new();
        if !study && !self.technology_known_by(o,CLOSE,day-1) || self.declared_opponent(o).is_none(){return jobs;}
        for b in self.military_airfields(o,day){
            let Some(log)=self.armies.air.logs.get(&b.trainer) else{continue;};
            if !bomber::ready(log) || log.iter().any(|r|!r.clear(self)) || !self.air_dry(&b,day){continue;}
            let make=|t|Job{owner:o.into(),day,base:b.clone(),mission:Mission::Bomber(t)};
            let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
            for (id,u) in &self.armies.units{
                let Some(goal)=u.destination else{continue;};
                if u.government!=o || self.army_directive(id).posture!=ArmyPosture::Attack
                    || self.player_directs(o)!=self.player_commands_army(id)
                    || !self.player_directs(o) && self.armies.directives.contains_key(id)
                    || !self.support_set_ready(id,o,day) || sortie::range(&b,u.point).is_none(){continue;}
                for (foe,e) in &self.armies.units{
                    if !self.at_war(o,&e.government) || !self.military_counter_public(e) || e.strength==0
                        || self.army_unavailable_for_land(foe) || !sortie::dry(e.point,day)
                        || self.world_military_cell_at(e.point,goal.size_km)!=Some(goal)
                        || self.validate_concession_entry(o,e.point).is_err(){continue;}
                    let Some(km)=sortie::range(&b,e.point) else{continue;};
                    let q=Plan{ally:id.clone(),foe:foe.clone(),point:e.point,enemy:e.government.clone(),km};
                    let j=make(Close(q,Advance{origin:u.point,goal}));
                    if !ready(&j){continue;}
                    let job=if desk(log){j}else{make(Desk)};
                    if ready(&job) && !jobs.contains(&job){jobs.push(job);}
                }
            }
        }
        jobs
    }
    pub(super) fn close_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(CLOSE){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Bomber(Desk|Close(..)))){
            out.signed(CLOSE,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for e in log{
                let j=&e.job;
                if j.owner!=o || !e.clear(self){break;}
                match &j.mission{
                    Mission::Bomber(Desk)=>out.installed(CLOSE,j.day,&j.base.center,j.label()),
                    Mission::Bomber(Close(q,_)) if e.release.is_some()=>out.used(CLOSE,j.day,&q.ally,1,"次随进攻要求实投"),
                    _=>{}
                }
            }
        }
    }
}
