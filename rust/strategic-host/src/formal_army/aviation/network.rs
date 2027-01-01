// One invoice covers three disjoint crews and one airfield. A missed
// alarm consumes the duty shifts, not a sortie, ammunition or the fuel.
use super::*;
use fighter::Task::{Standby,Vector};
pub(super) const NET:&str="air_defence_network";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan{
    pub(super) post:String,pub(super) point:[f64;2],pub(super) km:i64,pub(super) carry:i64,
}
impl Plan{
    fn required(&self)->i64{((45+2*self.km)*12+29)/30}
    pub(super) fn fill(&self)->i64{(self.required()-self.carry).max(0)}
    pub(super) fn label(&self)->String{
        format!("防空网07至15点 · 守{}，单程{}公里 · 接报5分钟，另5分钟起飞 · 储油{}公斤，另购{}公斤，未飞结存",
            self.post,self.km,self.carry,self.fill())
    }
    pub(super) fn valid(&self,w:&InitialWorld,j:&Job)->bool{
        (1..=30).contains(&self.km) && (0..=42).contains(&self.carry)
            && (-180. ..=180.).contains(&self.point[0]) && (-90. ..=90.).contains(&self.point[1])
            && w.technology_known_by(&j.owner,NET,j.day-1)
            && (if self.post==j.base.works{self.point==origin(&j.base)}else{w.armies.units.contains_key(&self.post)})
            && sortie::range(&j.base,self.point)==Some(self.km)
            && w.air_dry(&j.base,j.day) && (j.vector() || sortie::dry(self.point,j.day))
    }
}
fn origin(b:&AirBase)->[f64;2]{b.strip[0].map(|x|f64::from(x)/1_000_000.)}
pub(super) fn stock(log:&[Entry])->i64{
    log.iter().rev().find_map(|r|r.plan().map(|p|p.carry+p.fill()-if r.flew(){p.required()}else{0})).unwrap_or(0)
}
impl Job{
    pub(super) fn network(&self)->bool{matches!(self.mission,Mission::Fighter(Standby(_)|Vector(_)))}
}
impl Entry{
    pub(super) fn plan(&self)->Option<&Plan>{
        match &self.job.mission{Mission::Fighter(Standby(p)|Vector(p))=>Some(p),_=>None}
    }
    // The paid offer contains the defence post but no prediction of the
    // enemy's time of arrival. Only the actual report starts the clock.
    pub(super) fn wheels(&self)->Option<[i64;2]>{
        if self.loaded{return Some([self.job.wheels()?[0],self.transfer_time()?+1]);}
        if let Some(stop)=&self.stand_down{
            let [up,end]=self.job.wheels()?;
            if (up..end).contains(&stop.at){
                if self.job.deck().is_some(){return Some([up,stop.at+(stop.at-up).max(1)]);}
                let km=(end-up-15)/2;
                return Some([up,stop.at+(stop.at-up).clamp(1,km.max(1))]);
            }
            return Some([up,end]);
        }
        let Some(p)=self.plan() else{return self.job.wheels();};
        let start=self.alert.as_ref()?.seen+10;
        let end=start+30+2*p.km;
        (end<=self.job.day*DAY+900).then_some([start,end])
    }
    pub(super) fn valid_net(&self,w:&InitialWorld,prior:&[Entry],now:i64)->bool{
        let Some(p)=self.plan() else{return !self.patched;};
        if !circuit::installed(prior) || stock(prior)!=p.carry || !p.valid(w,&self.job){return false;}
        if self.patched && self.alert.as_ref().is_none_or(|a|a.seen+5>now || self.wheels().is_none()){return false;}
        (!self.flew() || self.patched) && (self.wheels().is_none() || self.leg.is_some())
    }
    pub(super) fn patch_time(&self)->Option<i64>{
        (self.plan().is_some() && !self.patched).then_some(self.wheels()?[0]-5)
    }
    pub(super) fn net_live(&self,w:&InitialWorld)->bool{
        let j=&self.job;
        let Some(p)=self.plan() else{return false;};
        let Some(alert)=&self.alert else{return false;};
        let Some(target)=w.armies.air.logs.get(&alert.source).and_then(|log|log.last()) else{return false;};
        w.at_war(&j.owner,&target.job.owner) && target.job.day==j.day && target.clear(w)
            && w.military_phone_bench(&j.owner,&j.base.center,j.base.d,j.day,true)
            && w.jurisdiction_controller(j.base.d)==Some(&j.owner) && w.supply_controller(j.base.d)==Some(&j.owner)
            && w.administration().get(j.base.d).is_some_and(|a|!a.contested)
            && (p.post==j.base.works || w.patrol_recipient(&p.post,&j.owner) && w.armies.units.get(&p.post)
                .is_some_and(|u|u.point==p.point && u.destination.is_none() && w.deployed_district(u)==Some(j.base.d)))
            && w.validate_concession_entry(&j.owner,p.point).is_ok()
    }
}
impl InitialWorld{
    pub(super) fn patch_alerts(&mut self,t:i64){
        let mut jobs=Vec::new();
        for (key,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            if r.patch_time()==Some(t) && r.net_live(self) && log.iter().all(|e|e.clear(self)){
                jobs.push(key.clone());
            }
        }
        for k in jobs{self.armies.air.logs.get_mut(&k).unwrap().last_mut().unwrap().patched=true;}
    }
    pub(in crate::formal_bootstrap) fn net_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1940 && self.technology_known_by(o,radar::RADAR,day-1)
            && !self.network_jobs(o,day,true).is_empty()
    }
    pub(in crate::formal_bootstrap) fn net_record(&self,o:&str,day:i64)->bool{
        self.armies.air.logs.values().any(|log|{
            let i=log.partition_point(|r|r.job.day<=day);
            let prior=&log[..i];
            prior.first().is_some_and(|r|r.job.owner==o) && circuit::installed(prior)
                && radar::aligned(prior) && fighter::ready(prior)
        })
    }
    pub(super) fn network_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !study && !self.technology_known_by(o,NET,day-1){return out;}
        if !self.technology_known_by(o,radar::RADAR,day-1){return out;}
        // After commissioning one paid joint watch is enough to train
        // the switchboard and ground controllers. No fictitious alert.
        let training=study || self.declared_opponent(o).is_none();
        for watch in self.radar_jobs(o,day,training){
            if !matches!(watch.mission,Mission::Radar(radar::Stage::Watch)){continue;}
            let b=&watch.base;
            let Some(log)=self.armies.air.logs.get(&b.trainer) else{continue;};
            if training && !study && log.iter().any(|e|matches!(e.job.mission,Mission::Fighter(Standby(_)))){continue;}
            if !circuit::installed(log) || !fighter::ready(log) || !self.air_dry(b,day)
                || !self.military_phone_bench(o,&b.center,b.d,day,true){continue;}
            let carry=stock(log);
            let posts=self.armies.units.iter().filter(|(id,a)|a.government==o && a.destination.is_none()
                && self.deployed_district(a)==Some(b.d) && self.patrol_recipient(id,o))
                .map(|(id,a)|(id,a.point)).chain(std::iter::once((&b.works,origin(b))));
            for (id,point) in posts{
                let Some(km)=sortie::range(b,point) else{continue;};
                if !sortie::dry(point,day) || self.validate_concession_entry(o,point).is_err(){continue;}
                let p=Plan{post:id.clone(),point,km,carry};
                let j=Job{mission:Mission::Fighter(Standby(p)),..watch.clone()};
                if self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some(){out.push(j);}
            }
        }
        out
    }
    pub(super) fn net_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(NET){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|p.job.network()){
            out.signed(NET,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                if !j.network(){continue;}
                out.installed(NET,j.day,&j.base.center,"值班机、接线台与预警站联值");
                if r.flew() && r.patched{out.used(NET,j.day,&j.base.center,1,"次接报起飞");}
            }
        }
    }
}
