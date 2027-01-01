// A military-school field may hold one independently built fighter. The
// school's original Frame(13) serial is only the roster key for this site.
use super::*;
pub(super) const TOPIC:&str="fighter_aircraft";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Task{
    Frame(u8),Arm,Drill,Reload,Service,Repair,
    Patrol{post:String,point:[f64;2],km:i64,up:i64},
    Standby(network::Plan),
    FitRadio,Vector(network::Plan),
}
use Task::*;
impl Task{
    pub(super) fn post(&self)->Option<([f64;2],i64)>{
        match self{Patrol{point,km,..}=>Some((*point,*km)),Standby(p)|Vector(p)=>Some((p.point,p.km)),_=>None}
    }
    pub(super) fn crew(&self)->[i64;4]{match self{
        Standby(_)=>[3,6,3,8],
        FitRadio=>[1,3,2,8],Vector(_)=>[3,7,4,8],
        Frame(n)=>frame::hours(*n),Arm|Repair=>[2,3,1,8],Drill=>[1,2,2,4],
        Reload=>[1,1,1,2],Patrol{..}=>[2,2,1,4],Service=>[1,2,1,6],
    }}
    pub(super) fn lots(&self)->Vec<(&'static str,i64)>{match self{
        Standby(_)=>vec![("electricity_service",42),("paper",4)],
        FitRadio=>vec![("glass",7),("copper",20),("machinery",26),("electricity_service",70)],
        Vector(_)=>vec![("electricity_service",57),("paper",5),("glass",1),("copper",1)],
        Frame(n)=>frame::frame(*n),
        // One weapon, an air mount and four 22 kg equivalents, of which
        // the first is reserved for live instructor qualification.
        Arm=>vec![("small_arms",1),("steel",18),("copper",2),("ammunition",4)],
        Drill|Patrol{..}=>vec![("paper",1)],
        Reload=>vec![("ammunition",3)],
        Service=>vec![("steel",4),("lumber",3),("copper",1)],
        Repair=>repair_lots(),
    }}
    pub(super) fn wheels(&self,day:i64)->Option<[i64;2]>{
        let t=day*DAY;
        match self{
            Drill=>Some([t+510,t+540]),
            Patrol{up,km,..}=>Some([t+up,t+up+30+2*km]),
            _=>None,
        }
    }
    pub(super) fn fuel(&self)->i64{
        if let Standby(p)|Vector(p)=self{return p.fill();}
        self.wheels(0).map_or(0,|[up,down]|((down-up+15)*12+29)/30)
    }
    pub(super) fn label(&self)->String{match self{
        Standby(p)=>p.label(),
        FitRadio=>"装地面引导台和战斗机收发机，通电对校".into(),
        Vector(p)=>format!("{} · 月雨近似低能见度，20公里内引导，3公里接敌，禁洪灾",p.label()),
        Frame(n)=>format!("战斗机机架第{n}/13班{}",if *n==1{" · 布22、木130、原厂机械38千分组"}else{""}),
        Arm=>"战斗机加固与装枪，四份弹药".into(),
        Drill=>"战斗机教员带飞与实弹考核".into(),
        Reload=>"战斗机另补三份弹药".into(),
        Service=>"战斗机三架次例修".into(),
        Repair=>"战斗机战损修复".into(),
        Patrol{post,up,km,..}=>format!("战斗机 · {:02}:{:02} 起飞，单程{km}公里，守{post}上空30分钟，5公里内拦截一次",up/60,up%60),
    }}
    fn valid(&self,w:&InitialWorld,j:&Job)->bool{
        if self.wheels(j.day).is_some() && !w.air_dry(&j.base,j.day){return false;}
        match self{
            Frame(n)=>(1..=13).contains(n),
            Patrol{post,point,km,up}=>matches!(*up,420|540|585) && (*post==j.base.works || w.armies.units.contains_key(post))
                && (-180. ..=180.).contains(&point[0]) && (-90. ..=90.).contains(&point[1])
                && sortie::range(&j.base,*point)==Some(*km) && sortie::dry(*point,j.day),
            _=>true,
        }
    }
}
pub(super) fn repair_lots()->Vec<(&'static str,i64)>{vec![("steel",6),("copper",2),("lumber",18),("cotton_cloth",4)]}
#[derive(Default)]
struct State{built:u8,armed:bool,trained:bool,ammo:i32,flights:usize,damaged:bool,trainer_damage:bool}
impl State{
    fn next(&self)->Option<Task>{
        if self.damaged{return Some(Repair);}
        if self.built<13{return Some(Frame(self.built+1));}
        if !self.armed{return Some(Arm);}
        if self.flights==3{return Some(Service);}
        if self.ammo==0{return Some(Reload);}
        if !self.trained{return Some(Drill);}
        None
    }
    fn prior(log:&[Entry])->Self{
        let mut s=Self::default();
        for e in log{
            if let Mission::Fighter(t)=&e.job.mission{
                match t{
                    Frame(n)=>s.built=*n,
                    Arm=>{s.armed=true;s.ammo=4;}
                    Reload=>s.ammo=3,
                    Service=>s.flights=0,
                    Repair=>s.damaged=false,
                    Drill|Patrol{..}|Standby(_)|Vector(_) if e.flew()=>{
                        s.flights+=1;
                        if *t==Drill{
                            s.ammo-=1;
                            s.trained=e.returned() && e.recalled.is_none() && e.intercepted.is_none();
                        }
                        if e.challenge.is_some(){s.ammo-=1;}
                    }
                    _=>{}
                }
                if e.hit(){s.damaged=true;}
            }else if e.job.escorted() && e.flew(){
                s.flights+=1;
                if e.screened.is_some(){s.ammo-=1;}
                if e.screened_hit() || e.leg==Some(sortie::Leg::Interrupted){s.damaged=true;}
            }else if matches!(e.job.mission,Mission::RepairTrainer){s.trainer_damage=false;}
            else if !matches!(e.job.mission,Mission::Bomber(_)|Mission::Float(_)|Mission::Deck(_)) && e.hit(){s.trainer_damage=true;}
        }
        s
    }
}
pub(super) fn trainer_damage(log:&[Entry])->bool{State::prior(log).trainer_damage}
pub(super) fn ready(log:&[Entry])->bool{State::prior(log).next().is_none()}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn fighter_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1915 && self.technology_known_by(o,"military_aviation",day-1)
            && !self.fighter_jobs(o,day,true).is_empty()
    }
    pub(super) fn fighter_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut jobs=Vec::new();
        if !study && !self.technology_known_by(o,TOPIC,day-1){return jobs;}
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.iter().any(|e|!e.clear(self)){continue;}
            let state=State::prior(log);
            let job=|t|Job{day,owner:o.into(),base:b.clone(),mission:Mission::Fighter(t)};
            let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
            if let Some(t)=state.next(){
                if matches!(t,Frame(1)){
                    if self.declared_opponent(o).is_none() || !ready(&job(Arm)) || !ready(&job(Drill))
                        || !self.frame_viable(&b) || !study && !self.engine_available(&job(Frame(1))){continue;}
                }
                if matches!(t,Drill) && !self.air_dry(&b,day){continue;}
                let j=job(t);
                if ready(&j){jobs.push(j);}
                continue;
            }
            if self.declared_opponent(o).is_none() || !self.air_dry(&b,day)
                || !self.player_directs(o) && log.iter().rev().find(|e|matches!(e.job.mission,Mission::Fighter(Patrol{..})))
                    .is_some_and(|e|day-e.job.day<3){continue;}
            let home=b.strip[0].map(|n|f64::from(n)/1_000_000.);
            let posts=self.armies.units.iter().filter(|(id,a)|a.government==o && a.destination.is_none()
                && self.deployed_district(a)==Some(b.d) && self.patrol_recipient(id,o))
                .map(|(id,a)|(id,a.point)).chain(std::iter::once((&b.works,home)));
            for (id,point) in posts{
                let Some(km)=sortie::range(&b,point) else{continue;};
                if !sortie::dry(point,day) || self.validate_concession_entry(o,point).is_err()
                    || !self.player_directs(o) && !self.armies.units.iter().any(|(enemy,a)|
                        self.military_counter_public(a) && self.at_war(o,&a.government) && !self.army_unavailable_for_land(enemy)
                        && ground_distance_metres(a.point,point)<=35_000.){continue;}
                for up in [540,420,585]{
                    let j=job(Patrol{post:id.clone(),point,km,up});
                    if ready(&j){jobs.push(j);}
                }
            }
        }
        jobs
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Challenge{pub(super) t:i64,pub(super) target:String,site:[f64;2]}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Deflected{pub(super) t:i64,pub(super) source:String,pub(super) damage:bool}
impl Entry{
    pub(super) fn fighter_station(&self,t:i64)->Option<[f64;2]>{
        if self.job.group().is_some(){return self.cover_position(t);}
        let Mission::Fighter(task)=&self.job.mission else{return None;};
        let (point,km)=task.post()?;
        let at=self.wheels()?[0]+km;
        (at..at+30).contains(&t).then_some(point)
    }
}
impl Job{
    pub(super) fn fighter_launch(&self,w:&InitialWorld)->bool{
        let Mission::Fighter(Patrol{post,point,..})=&self.mission else{return true;};
        w.declared_opponent(&self.owner).is_some() && (post==&self.base.works || w.patrol_recipient(post,&self.owner)
            && w.armies.units.get(post).is_some_and(|u|u.point==*point && u.destination.is_none()))
    }
}
impl Entry{
    pub(super) fn hit(&self)->bool{self.intercepted.as_ref().is_some_and(|d|d.damage)}
    pub(super) fn stopped(&self)->bool{self.recalled.is_some() || self.intercepted.is_some()}
    pub(super) fn airborne_before(&self,w:&InitialWorld,t:i64)->bool{
        self.flew() && self.leg.is_some() && self.wheels().is_some_and(|[up,down]|(up..down).contains(&t))
            && self.intercepted.as_ref().is_none_or(|d|d.t>=t) && self.recall_time(w).is_none_or(|time|time>=t)
    }
    pub(super) fn fighter_note(&self)->&'static str{
        if self.hit(){" · 拦截受损，需实修"}
        else if self.intercepted.is_some(){" · 遭战斗机迫返"}
        else if self.challenge.is_some(){" · 已拦截，耗一份弹"}
        else if self.patched{" · 空情已接到值班机"}
        else if self.job.network(){" · 尚未接到可用警报"}
        else{""}
    }
    pub(super) fn valid_fighter(&self,w:&InitialWorld,log:&[Entry],now:i64)->bool{
        let j=&self.job;
        let prior=State::prior(log);
        if let Some(d)=&self.intercepted{
            if !self.flew() || self.recalled.is_some() || self.sight.is_some() || self.plates.is_some()
                || !w.armies.air.logs.get(&d.source).is_some_and(|v|v.binary_search_by_key(&self.activity_day(),Entry::activity_day).ok()
                    .and_then(|i|v[i].challenge.as_ref()).is_some_and(|c|c.target==j.base.trainer && c.t==d.t)){return false;}
        }
        if let Some(c)=&self.challenge{
            let Some(p)=self.fighter_station(c.t) else{return false;};
            let Some(v)=w.armies.air.logs.get(&c.target) else{return false;};
            let Ok(i)=v.binary_search_by_key(&self.activity_day(),Entry::activity_day) else{return false;};
            let e=&v[i];
            let distance=ground_distance_metres(c.site,p);
            if c.t>now || c.t%5!=0 || !self.airborne_before(w,c.t) || !e.airborne_before(w,c.t)
                || self.recall_time(w)==Some(c.t) || e.job.owner==j.owner || distance>5000.
                || !self.can_acquire(w,e,c.t,false) || e.air_position(c.t)!=Some(c.site)
                || !e.intercepted.iter().chain(e.screened.iter()).any(|d|d.source==j.base.trainer && d.t==c.t && d.damage==(distance<=1000.)){return false;}
        }
        match &j.mission{
            Mission::Fighter(t)=>t.valid(w,j) && prior.next().as_ref().map_or(matches!(t,Patrol{..}|Standby(_)|Vector(_)|FitRadio),|next|next==t),
            Mission::RepairTrainer=>prior.trainer_damage,
            Mission::Bomber(_)|Mission::Float(_)|Mission::Deck(_)=>true,
            _=>!prior.trainer_damage || j.fuel()==0,
        }
    }
}
impl InitialWorld{
    pub(super) fn next_fighter_minute(&self)->Option<i64>{
        let t=(self.clock.snapshot().total_minutes/5+1)*5;
        self.armies.air.logs.values().filter_map(|v|{
            let e=v.last()?;
            let start=if e.job.group().is_some(){e.wheels()?[0]}else{
                let Mission::Fighter(task)=&e.job.mission else{return None;};
                e.wheels()?[0]+task.post()?.1
            };
            let next=t.max((start+4)/5*5);
            (e.leg==Some(sortie::Leg::Flying) && !e.stopped() && e.challenge.is_none() && next<start+30).then_some(next)
        }).min()
    }
    pub(super) fn encounter_fighters(&mut self,t:i64){
        if t%5!=0{return;}
        // Simultaneous pairings. An aircraft can make one firing pass and
        // can be intercepted only once. Ground recalls have already settled.
        let mut engagements=Vec::new();
        let mut pursued=BTreeSet::<String>::new();
        for (key,log) in &self.armies.air.logs{
            let Some(e)=log.last() else{continue;};
            let Some(p)=e.fighter_station(t) else{continue;};
            if e.embarked() && !e.group_live(self){continue;}
            if e.leg!=Some(sortie::Leg::Flying) || e.stopped() || e.challenge.is_some()
                || log.iter().any(|r|!r.clear(self)){continue;}
            let target=self.armies.air.logs.iter().filter_map(|(k,v)|{
                let a=v.last()?;
                if a.leg!=Some(sortie::Leg::Flying) || a.stopped() || pursued.contains(k)
                    || !self.at_war(&e.job.owner,&a.job.owner) || !a.clear(self){return None;}
                let point=a.air_position(t)?;
                let d=ground_distance_metres(point,p);
                (d<=5000. && e.can_acquire(self,a,t,true)).then_some((d,k,point))
            }).min_by(|a,b|a.0.total_cmp(&b.0));
            if let Some((distance,k,point))=target{
                pursued.insert(k.clone());
                engagements.push((key.clone(),k.clone(),point,distance<=1000.));
            }
        }
        let logs=&mut self.armies.air.logs;
        for (source,target,site,damage) in engagements{
            logs.get_mut(&source).unwrap().last_mut().unwrap().challenge=Some(Challenge{t,target:target.clone(),site});
            let e=logs.get_mut(&target).unwrap().last_mut().unwrap();
            if e.job.escorted() && e.screened.is_none(){
                e.screened=Some(Deflected{t,source,damage});
                continue;
            }
            e.intercepted=Some(Deflected{t,source,damage});
            e.plates=None;
            e.sight=None;
        }
    }
    pub(super) fn fighter_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Fighter(_))){
            out.signed(TOPIC,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for e in log{
                let j=&e.job;
                if j.owner!=o || !e.clear(self){break;}
                match &j.mission{
                    Mission::Fighter(Drill) if e.returned() && !e.stopped()=>out.installed(TOPIC,j.day,&j.base.center,
                        format!("独立战斗机 fighter:{} 带飞合格",j.base.works)),
                    Mission::Fighter(Patrol{post,..}) if e.challenge.is_some()=>out.used(TOPIC,j.day,post,1,"次实机拦截"),
                    Mission::Fighter(Standby(p)|Vector(p)) if e.challenge.is_some()=>out.used(TOPIC,j.day,&p.post,1,"次实机拦截"),
                    Mission::Fighter(Patrol{post,..}) if e.returned() && !e.stopped()=>out.used(TOPIC,j.day,post,1,"次实飞巡逻"),
                    _=>{}
                }
            }
        }
    }
}

impl InitialWorld{
    // Civil and already signed rosters have priority. Among unassigned
    // military days use the least recently paid service, preserving the
    // order of candidate sites and reported targets within each service.
    pub(super) fn sequence_air_jobs(&self,o:&str,jobs:&mut Vec<Job>){
        let mut damaged=BTreeSet::new();
        for j in jobs.iter(){
            if j.fuel()>0 && !matches!(j.mission,Mission::Fighter(_)|Mission::Bomber(_)|Mission::Float(_)|Mission::Deck(_))
                && self.armies.air.logs.get(&j.base.trainer).is_some_and(|v|trainer_damage(v)){
                damaged.insert(j.base.trainer.clone());
            }
        }
        let mut repairs=Vec::new();
        jobs.retain(|j|{
            if !damaged.contains(&j.base.trainer) || j.fuel()==0 || matches!(j.mission,Mission::Fighter(_)|Mission::Bomber(_)|Mission::Float(_)|Mission::Deck(_)){return true;}
            let r=Job{mission:Mission::RepairTrainer,..j.clone()};
            if self.air_headcount(&r.base.pool,r.day,r.crew()) && !repairs.contains(&r){repairs.push(r);}
            false
        });
        jobs.extend(repairs);
        if self.player_directs(o) || jobs.len()<2{return;}
        let family=|m:&Mission|match m{
            Mission::Fighter(Vector(_)|FitRadio)=>7,Mission::Fighter(Standby(_))=>6,Mission::Battery(_)=>0, Mission::Fighter(_)=>1, Mission::Survey(..)=>2,
            Mission::Support(_)|Mission::Receiver=>3,Mission::Radar(_)=>5,Mission::Bomber(_)=>8,Mission::Maritime(_)=>9,Mission::Float(_)=>10,Mission::Deck(_)=>11,_=>4,
        };
        let mut latest=[0i64;12];
        for log in self.armies.air.logs.values(){
            if log.first().is_none_or(|e|e.job.owner!=o){continue;}
            let mut seen=[false;12];
            for e in log.iter().rev(){
                let i=family(&e.job.mission);
                if !seen[i]{latest[i]=latest[i].max(e.job.day);seen[i]=true;}
                if seen.iter().all(|b|*b){break;}
            }
        }
        jobs.sort_by_key(|j|latest[family(&j.mission)]);
    }
}
