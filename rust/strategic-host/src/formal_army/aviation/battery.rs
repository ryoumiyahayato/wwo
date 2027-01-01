// Mobile post at a military school. Two field sets and an elevated mount
// are made here, not borrowed a second time from an army's gun register.
use super::*;

pub(super) const AA:&str="anti_aircraft_guns";
const COVER:f64=5000.;
const STOP:f64=2500.;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Post{
    name:String,
    point:[f64;2],
    walk:i64,
    grams:i64,
    kind:Site,
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
enum Site{Strip,Fort,Army}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Battery{Fabricate,Drill,Stock,Duty(Post)}
use Battery::*;

#[derive(Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Fire{
    aircraft:String,
    time:i64,
    point:[f64;2],
    turned:bool,
}

impl Battery{
    pub(super) fn crew(&self)->[i64;4]{
        match self{Fabricate=>[2,3,2,8],Drill|Duty(_)=>[3,3,1,8],Stock=>[1,1,1,2]}
    }
    pub(super) fn lots(&self)->Vec<(&'static str,i64)>{
        match self{
            Fabricate=>vec![("steel",75),("machinery",4),("glass",2),("copper",2)],
            Drill=>vec![("ammunition",4),("paper",1)],Stock=>vec![("ammunition",3)],Duty(_)=>vec![],
        }
    }
    pub(super) fn label(&self)->String{
        match self{
            Fabricate=>"制作高射炮与高角炮架，钢75公斤，机械4千分组".into(),
            Drill=>"七人炮班实训 · 弹药四千分单位，实耗一份，入库三份".into(),
            Stock=>"高射炮补弹三千分单位".into(),
            Duty(p)=>format!("高射炮 · {} · 携装{}公斤，单程{}分钟 · 覆盖5公里，开火耗弹一千分单位",
                p.name,(p.grams+999)/1000,p.walk)
        }
    }
    fn allowed(&self,log:&[Entry])->bool{
        let mut made=false;
        let mut ready=false;
        let mut loads=0;
        for r in log{
            if let Mission::Battery(t)=&r.job.mission{
                match t{
                    Fabricate=>made=true,
                    Drill|Stock=>{ready=true;loads=3;}
                    Duty(_) if r.fire.is_some()=>loads-=1,
                    _=>{}
                }
            }
        }
        match self{Fabricate=>!made,Drill=>made && !ready,Stock=>ready && loads==0,Duty(_)=>ready && loads>0}
    }
}

pub(super) fn converted(log:&[Entry])->bool{
    log.iter().any(|e|matches!(e.job.mission,Mission::Convert))
}
fn origin(b:&AirBase)->[f64;2]{b.strip[0].map(|x|f64::from(x)/1_000_000.)}
fn date(day:i64)->String{
    let (y,m,d)=crate::calendar::date_at_day(day);
    format!("{y:04}-{m:02}-{d:02}")
}
impl Post{
    fn new(w:&InitialWorld,b:&AirBase,kind:Site,name:String,point:[f64;2])->Option<Self>{
        let a=origin(b);
        if name.is_empty() || !w.administrative_opening.land_segment(a,point).ok()?{return None;}
        // Seven paid crew, each with a 20 kg carrying allowance. A single
        // ammunition issue is 1/1000 market unit (22 kg equivalent).
        let grams=Fabricate.lots().into_iter().chain([("ammunition",1)])
            .try_fold(0i64,|n,(g,q)|n.checked_add(w.macro_economy.truck_payload_grams(g,q)?))?;
        let walk=(ground_distance_metres(a,point)*60./4000.).ceil() as i64;
        (walk<=150 && grams<=140_000).then_some(Self{name,point,kind,walk,grams})
    }
    fn valid(&self,w:&InitialWorld,b:&AirBase,day:i64)->bool{
        if Self::new(w,b,self.kind.clone(),self.name.clone(),self.point).as_ref()!=Some(self){return false;}
        match self.kind{
            Site::Strip=>self.name==b.works && self.point==origin(b),
            Site::Fort=>w.administrative_opening.report_forts.iter().any(|f|
                f.id==self.name && f.coordinates==Some(self.point) && f.active(&date(day))),
            Site::Army=>w.armies.units.contains_key(&self.name),
        }
    }
    fn active(&self,w:&InitialWorld,j:&Job)->bool{
        let b=&j.base;
        let o=j.owner.as_str();
        w.jurisdiction_controller(b.d)==Some(o) && w.supply_controller(b.d)==Some(o)
            && w.administration().get(b.d).is_some_and(|x|!x.contested)
            && w.administrative_opening.district_at(self.point)==Some(b.d)
            && w.validate_concession_entry(o,self.point).is_ok()
            && (self.kind!=Site::Army || w.patrol_recipient(&self.name,o)
                && w.armies.units.get(&self.name).is_some_and(|a|a.point==self.point && a.destination.is_none()))
    }
    // Six o'clock muster. Transit in both directions, fifteen minutes for
    // deployment and the same for packing up fall inside the paid shift.
    fn on_station(&self,t:i64)->bool{(375+self.walk..=825-self.walk).contains(&(t%DAY))}
}

impl InitialWorld{
    fn battery_posts(&self,o:&str,b:&AirBase,day:i64,training:bool)->Vec<Post>{
        let mut posts=Vec::new();
        let mut add=|kind:Site,name:&str,point:[f64;2]|{
            if ground_distance_metres(origin(b),point)>10_000. || self.administrative_opening.district_at(point)!=Some(b.d)
                || self.validate_concession_entry(o,point).is_err(){return;}
            if let Some(p)=Post::new(self,b,kind,name.into(),point){posts.push(p);}
        };
        for (id,a) in &self.armies.units{
            if a.government==o && a.destination.is_none() && self.patrol_recipient(id,o)
                && (self.player_directs(o) || !self.player_commands_army(id) && !self.armies.directives.contains_key(id)){
                add(Site::Army,id,a.point);
            }
        }
        let today=date(day);
        for f in &self.administrative_opening.report_forts{
            if let Some(p)=f.coordinates.filter(|_|f.active(&today)){add(Site::Fort,&f.id,p);}
        }
        add(Site::Strip,&b.works,origin(b));
        let distance=|p:&Post|self.armies.units.iter().filter(|(id,u)|u.government!=o && u.strength>=100
            && self.at_war(o,&u.government) && self.military_counter_public(u) && !self.army_unavailable_for_land(id))
            .map(|(_,u)|ground_distance_metres(p.point,u.point) as u64).min().unwrap_or(u64::MAX);
        posts.sort_by_cached_key(distance);
        if !training && !self.player_directs(o){posts.retain(|p|distance(p)<=35_000);}
        posts
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn flak_candidate(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1914 && self.technology_known_by(o,"quick_firing_field_guns",day-1)
            && self.technology_known_by(o,"military_aviation",day-1) && !self.battery_jobs(o,day,true).is_empty()
    }
    pub(super) fn battery_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !study && !self.technology_known_by(o,AA,day-1){return out;}
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.iter().any(|r|!r.clear(self)){continue;}
            let make=|t|Job{owner:o.into(),day,base:b.clone(),mission:Mission::Battery(t)};
            let ready=|t|self.air_headcount(&b.pool,day,make(t).crew());
            let posts=self.battery_posts(o,&b,day,Fabricate.allowed(log) || Drill.allowed(log));
            if posts.is_empty(){continue;}
            if let Some(t)=[Fabricate,Drill,Stock].into_iter().find(|t|t.allowed(log)){
                if t==Stock && self.declared_opponent(o).is_none(){continue;}
                if t==Fabricate && (!ready(Drill) || self.air_watch_quote(make(Drill)).is_none()
                    || !self.armies.units.iter().any(|(id,a)|a.government==o && self.deployed_district(a)==Some(b.d)
                        && a.equipped_personnel().1>0 && self.field_trial_site(id,a).0)){continue;}
                if ready(t.clone()) && self.air_watch_quote(make(t.clone())).is_some(){out.push(make(t));}
                continue;
            }
            if self.declared_opponent(o).is_none(){continue;}
            if !self.player_directs(o) && log.iter().rev().find(|r|matches!(r.job.mission,Mission::Battery(Duty(_))))
                .is_some_and(|r|day-r.job.day<3){continue;}
            for p in posts{
                let t=Duty(p);
                if ready(t.clone()) && t.allowed(log){out.push(make(t));}
            }
        }
        out
    }
}

impl Entry{
    // Use the paid sortie clock in both directions. The search lasts 15
    // minutes. A local plate pass remains over the surveyed strip.
    pub(super) fn air_position(&self,t:i64)->Option<[f64;2]>{
        let [up,down]=self.wheels()?;
        if t<up || t>=down{return None;}
        let start=origin(&self.job.base);
        if let Mission::Float(p)=&self.job.mission{return p.position(up,down,t);}
        if self.job.deck().is_some(){return self.deck_point(t);}
        if let Mission::Maritime(p)=&self.job.mission{
            let target=p.watch.point();
            let leg=(down-up-15)/2;
            let elapsed=(t-up).min(down-t).min(leg);
            if elapsed==leg{return Some(target);}
            return Some(march_leg(start,target,ground_distance_metres(start,target)*elapsed as f64/leg as f64).0);
        }
        if let Mission::Bomber(task)=&self.job.mission{
            return Some(task.position(start,up,down,t));
        }
        if let Mission::Fighter(task)=&self.job.mission{
            let Some((point,km))=task.post() else{return Some(start);};
            let flown=(t-up).min(down-t).min(km);
            return Some(march_leg(start,point,ground_distance_metres(start,point)*flown as f64/km as f64).0);
        }
        if matches!(self.job.mission,Mission::Survey(survey::Phase::Expose,_)){return Some(start);}
        let (_,_,target,_)=self.job.target()?;
        let leg=(down-up-15)/2;
        let elapsed=(t-up).min(down-t).min(leg);
        Some(march_leg(start,target,ground_distance_metres(start,target)*elapsed as f64/leg as f64).0)
    }
}
impl Entry{
    pub(super) fn recall_time(&self,w:&InitialWorld)->Option<i64>{
        let log=w.armies.air.logs.get(self.recalled.as_ref()?)?;
        Some(log[log.binary_search_by_key(&self.activity_day(),Entry::activity_day).ok()?].fire.as_ref()?.time)
    }
    pub(super) fn valid_battery(&self,w:&InitialWorld,prior:&[Entry],now:i64)->bool{
        let j=&self.job;
        if let Some(key)=&self.recalled{
            if !self.flew() || self.sight.is_some() || self.plates.is_some()
                || !w.armies.air.logs.get(key).is_some_and(|v|v.binary_search_by_key(&self.activity_day(),Entry::activity_day).ok()
                    .and_then(|i|v[i].fire.as_ref()).is_some_and(|f|f.turned && f.aircraft==j.base.trainer)){return false;}
        }
        let Mission::Battery(task)=&j.mission else{return self.fire.is_none();};
        if !task.allowed(prior){return false;}
        let Duty(p)=task else{return self.fire.is_none();};
        if !p.valid(w,&j.base,j.day){return false;}
        let Some(f)=&self.fire else{return true;};
        let Some(v)=w.armies.air.logs.get(&f.aircraft) else{return false;};
        let Ok(i)=v.binary_search_by_key(&j.day,Entry::activity_day) else{return false;};
        let target=&v[i];
        let d=ground_distance_metres(p.point,f.point);
        target.job.owner!=j.owner && target.airborne_before(w,f.time) && f.time<=now && f.time%5==0
            && sortie::dry(p.point,j.day) && sortie::dry(f.point,j.day)
            && p.on_station(f.time) && d<=COVER && f.turned==(d<=STOP)
            && target.air_position(f.time)==Some(f.point)
            && (!f.turned || target.recalled.as_ref()==Some(&j.base.trainer))
    }
    pub(super) fn flak_note(&self)->&'static str{
        if self.recalled.is_some() && self.sea_report.as_ref().is_some_and(|n|n.delivered){return " · 递交水侦报告后遭防空拦阻";}
        if self.recalled.is_some(){" · 遭防空拦阻，返航不交侦察结果"}
        else if let Some(f)=&self.fire{if f.turned{" · 开火迫返"}else{" · 已开火，未迫返"}}
        else{""}
    }
}
impl InitialWorld{
    pub(super) fn next_flak_minute(&self)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        let today=self.clock.current_day();
        let mut until=0;
        let mut duty=false;
        for r in self.armies.air.logs.values().filter_map(|v|v.last()).filter(|e|e.activity_day()==today){
            if matches!(r.job.mission,Mission::Battery(Duty(_))) && r.fire.is_none(){duty=true;}
            else if r.flew() && !r.stopped(){if let Some([_,down])=r.wheels(){until=until.max(down);}}
        }
        let next=(now/5+1)*5;
        (duty && next<until).then_some(next)
    }
    pub(super) fn engage_air_posts(&mut self,t:i64){
        if t%5!=0{return;}
        let mut fired=Vec::new();
        let mut stopped=BTreeSet::<String>::new();
        for (key,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            let Mission::Battery(Duty(p))=&r.job.mission else{continue;};
            if r.fire.is_some() || r.job.day!=t/DAY || !p.on_station(t) || !p.active(self,&r.job)
                || log.iter().any(|e|!e.clear(self)) || !sortie::dry(p.point,r.job.day){continue;}
            let target=self.armies.air.logs.iter().filter_map(|(serial,v)|{
                let target=v.last()?;
                let j=&target.job;
                if target.leg!=Some(sortie::Leg::Flying) || target.stopped() || stopped.contains(serial)
                    || !self.at_war(&r.job.owner,&j.owner) || !target.clear(self){return None;}
                let point=target.air_position(t)?;
                let d=ground_distance_metres(p.point,point);
                // Hold fire on an approaching aircraft while it is still
                // beyond the inner zone. Do not use a future waypoint.
                if d>STOP && target.air_position(t-5).is_some_and(|old|ground_distance_metres(p.point,old)>d){return None;}
                (d<=COVER && sortie::dry(point,target.activity_day())).then_some((d,serial,point))
            }).min_by(|a,b|a.0.total_cmp(&b.0));
            if let Some((d,serial,point))=target{
                if d<=STOP{stopped.insert(serial.clone());}
                fired.push((key.clone(),Fire{aircraft:serial.clone(),time:t,point,turned:d<=STOP}));
            }
        }
        let logs=&mut self.armies.air.logs;
        for (key,f) in fired{
            if f.turned{
                let target=logs.get_mut(&f.aircraft).unwrap().last_mut().unwrap();
                target.recalled=Some(key.clone());
                target.sight=None;
                target.plates=None;
            }
            logs.get_mut(&key).unwrap().last_mut().unwrap().fire=Some(f);
        }
    }
}

impl InitialWorld{
    pub(super) fn battery_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(AA){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Battery(_))){
            out.signed(AA,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for e in log{
                let j=&e.job;
                if j.owner!=o || !e.clear(self){break;}
                match &j.mission{
                    Mission::Battery(Drill)=>out.installed(AA,j.day,&j.base.center,"炮位与七人实弹炮班"),
                    Mission::Battery(Duty(p)) if e.fire.is_some()=>out.used(AA,j.day,&p.name,1,"次对空射击"),
                    _=>{}
                }
            }
        }
    }
}
