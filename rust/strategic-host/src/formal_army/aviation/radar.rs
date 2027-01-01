// The screen reports a sector, not an aircraft identity. The roster keeps
// the opposing serial solely to verify the two real observations on load.
use super::*;
pub(super) const RADAR:&str="air_warning_radar";
const POWER:&str="electricity_service";
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum Stage{Install,Align,Watch}
use Stage::*;
impl Stage{
    pub(super) fn crew(self)->[i64;4]{match self{
        Install=>[2,3,2,8],Align=>[1,2,2,6],Watch=>[1,2,1,8],
    }}
    pub(super) fn lots(self)->Vec<(&'static str,i64)>{match self{
        Install=>vec![("copper",40),("steel",60),("glass",10),("machinery",20)],
        Align=>vec![(POWER,20),("copper",1),("paper",1)],
        Watch=>vec![(POWER,40),("paper",2)],
    }}
    pub(super) fn label(self)->&'static str{match self{
        Install=>"安装预警天线、电子管与接收台",
        Align=>"机场基线通电校准，电20千分单位",
        Watch=>"对空预警07:00至15:00 · 电40千分单位 · 连续接近才报，30分钟过期",
    }}
}
fn next(log:&[Entry])->Stage{
    log.iter().rev().find_map(|r|match r.job.mission{
        Mission::Radar(Install)=>Some(Align),Mission::Radar(Align|Watch)=>Some(Watch),_=>None
    }).unwrap_or(Install)
}
pub(super) fn aligned(log:&[Entry])->bool{next(log)==Watch}
#[derive(Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Alert{
    pub(super) seen:i64,
    pub(super) source:String,
    sector:u8,
    range:u8,
}
fn origin(b:&AirBase)->[f64;2]{b.strip[0].map(|n|f64::from(n)/1_000_000.)}
fn trace(base:&AirBase,j:&Entry,t:i64)->Option<Alert>{
    if t%5!=0 || !(425..900).contains(&(t%DAY)){return None;}
    let p=j.air_position(t-5)?;
    let q=j.air_position(t)?;
    let a=origin(base);
    let before=ground_distance_metres(a,p);
    let distance=ground_distance_metres(a,q);
    // Two five-minute sweeps must both be inside the 40 km game range.
    if before>40_000. || before-distance<500.{return None;}
    let east=((q[0]-a[0]+180.).rem_euclid(360.)-180.)*a[1].to_radians().cos();
    let north=q[1]-a[1];
    let sector=(east.atan2(north).to_degrees()/45.).round() as i32;
    Some(Alert{seen:t,source:j.job.base.trainer.clone(),sector:sector.rem_euclid(8) as u8,
        range:(distance/5000.).ceil().max(1.) as u8})
}
impl Entry{
    pub(super) fn valid_radar(&self,w:&InitialWorld,prior:&[Entry],now:i64)->bool{
        let j=&self.job;
        let stage=match j.mission{Mission::Radar(t)=>t,_ if j.network()=>Watch,_=>return self.alert.is_none()};
        if next(prior)!=stage{return false;}
        let Some(alert)=&self.alert else{return true;};
        let Some(log)=w.armies.air.logs.get(&alert.source) else{return false;};
        let Ok(i)=log.binary_search_by_key(&j.day,Entry::activity_day) else{return false;};
        let r=&log[i];
        stage==Watch && alert.seen<=now && r.airborne_before(w,alert.seen) && r.job.owner!=j.owner
            && trace(&j.base,r,alert.seen).as_ref()==Some(alert)
    }
    pub(super) fn radar_display(&self,w:&InitialWorld)->Option<String>{
        let a=self.alert.as_ref()?;
        let now=w.clock.snapshot().total_minutes;
        if !(a.seen..a.seen+30).contains(&now) || !self.clear(w)
            || w.jurisdiction_controller(self.job.base.d)!=Some(self.job.owner.as_str()){return None;}
        let sector=["北","东北","东","东南","南","西南","西","西北"][a.sector as usize];
        Some(format!("{} · {:02}:{:02} 发现敌机接近，{sector}侧{}公里内 · {:02}:{:02} 失效",
            self.job.base.center,(a.seen%DAY)/60,a.seen%60,a.range*5,((a.seen+30)%DAY)/60,(a.seen+30)%60))
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn radar_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1935 && self.technology_known_by(o,"field_radio",day-1)
            && self.technology_known_by(o,"thermionic_triode",day-1) && !self.radar_jobs(o,day,true).is_empty()
    }
    pub(super) fn radar_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut jobs=Vec::new();
        if !study && !self.technology_known_by(o,RADAR,day-1){return jobs;}
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            let p=origin(&b);
            if log.iter().any(|e|!e.clear(self)) || !self.radar_operator(o,b.d,day)
                || !(self.local_utility_shift(&b.center,day-1) || self.local_utility_shift(&b.center,day))
                || !study && aligned(log) && (self.declared_opponent(o).is_none()
                || !self.player_directs(o) && !self.armies.units.iter().any(|(id,u)|u.government!=o && self.at_war(o,&u.government)
                    && self.military_counter_public(u) && !self.army_unavailable_for_land(id)
                    && ground_distance_metres(p,u.point)<=70_000.)){continue;}
            let job=|t|Job{day,owner:o.into(),base:b.clone(),mission:Mission::Radar(t)};
            let affordable=|t:Stage|self.air_headcount(&b.pool,day,t.crew()) && self.air_watch_quote(job(t)).is_some();
            let stage=next(log);
            if affordable(stage) && (stage!=Install || affordable(Align) && affordable(Watch)){jobs.push(job(stage));}
        }
        jobs
    }
}

impl InitialWorld{
    pub(super) fn next_radar_minute(&self)->Option<i64>{
        let today=self.clock.current_day();
        let t=((self.clock.snapshot().total_minutes/5+1)*5).max(today*DAY+425);
        if t>=today*DAY+900{return None;}
        let mut looking=false;
        let mut contact=false;
        for r in self.armies.air.logs.values().filter_map(|l|l.last()).filter(|r|r.job.day==today){
            looking|=(r.job.network() || matches!(r.job.mission,Mission::Radar(Watch))) && r.alert.is_none();
            contact|=r.leg==Some(sortie::Leg::Flying) && !r.stopped() && r.wheels().is_some_and(|[_,down]|t<down);
        }
        (looking && contact).then_some(t)
    }
    pub(super) fn sweep_airfields(&mut self,t:i64){
        if t%5!=0 || !(425..900).contains(&(t%DAY)){return;}
        let mut messages=Vec::new();
        for (key,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            let j=&r.job;
            if j.day!=t/DAY || !(j.network() || matches!(j.mission,Mission::Radar(Watch))) || r.alert.is_some()
                || self.jurisdiction_controller(j.base.d)!=Some(j.owner.as_str())
                || self.supply_controller(j.base.d)!=Some(j.owner.as_str())
                || self.administration().get(j.base.d).is_none_or(|d|d.contested)
                || log.iter().any(|e|!e.clear(self)){continue;}
            let best=self.armies.air.logs.values().filter_map(|v|{
                let other=v.last()?;
                if other.leg!=Some(sortie::Leg::Flying) || other.stopped() || !other.clear(self)
                    || !self.at_war(&j.owner,&other.job.owner){return None;}
                trace(&j.base,other,t)
            }).min_by_key(|a|a.range);
            if let Some(a)=best{messages.push((key.clone(),a));}
        }
        for (key,msg) in messages{
            let r=self.armies.air.logs.get_mut(&key).unwrap().last_mut().unwrap();
            r.alert=Some(msg);
            if r.job.network() && r.wheels().is_some(){r.leg=Some(sortie::Leg::Booked);}
        }
    }
    pub(super) fn radar_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(RADAR){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Radar(_))){
            out.signed(RADAR,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                match j.mission{
                    Mission::Radar(Align)=>out.installed(RADAR,j.day,&j.base.center,"预警台带电校准"),
                    _ if r.alert.is_some()=>out.used(RADAR,j.day,&j.base.center,1,"次接近通报"),
                    _=>{}
                }
            }
        }
    }
}
