// Ship assignment is permanent. A school builds each serial from its own
// paid shifts. Float test and transfer precede any use of the flight deck.
use super::*;
use crate::formal_bootstrap::navy::catalogue;
const HULL:&str="aircraft_carriers";
#[path="deck_training.rs"]
mod training;
use training::{Duty,Work,TRAIN};
#[path="deck_group.rs"]
mod group;
pub(super) use group::Cruise;
use group::GROUP;
use crate::formal_bootstrap::navy::Screen;
type Lane=[[i32;2];2];
type Point=[f64;2];
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Ferry{edge:String,berth:Point,km:i64}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
enum Task{Survey,Frame(u8),Kit,Trial,Repair,Service,Transfer(Ferry),OnDeck(Duty),Cover(Duty,Screen)}
use Task::*;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Deck{
    ship:String,slot:u8,lane:Lane,task:Task,
}
fn point(p:[i32;2])->Point{p.map(|x|f64::from(x)/1e6)}
fn along(a:Point,z:Point,t:i64,dt:i64)->Point{
    if t>=dt{return z;}
    march_leg(a,z,ground_distance_metres(a,z)*t as f64/dt as f64).0
}
impl Ferry{
    fn plan(w:&InitialWorld,edge:&str,port:&str,lane:Lane,day:i64)->Option<Self>{
        let up=day*DAY+540;
        let start=point(lane[0]);
        let (berth,end,_)=w.water_strip(port,edge,up)?;
        let km=(ground_distance_metres(start,berth)/1000.).ceil().max(1.) as i64;
        if km>90 || [up+km,up+km+60].into_iter().any(|m|
            w.water_surface(berth,m)>2 || w.water_surface(end,m)>2){return None;}
        Some(Self{edge:edge.into(),berth,km})
    }
}
impl Deck{
    pub(super) fn engine(&self)->bool{matches!(self.task,Frame(1))}
    pub(super) fn crew(&self)->[i64;4]{match self.task{
        Cover(ref d,_)|OnDeck(ref d)=>d.work.crew(),
        Survey=>[2,1,1,6],Frame(n)=>frame::hours(n),Kit|Repair=>[2,3,1,8],
        Trial=>[2,2,2,4],Service=>[1,2,1,6],Transfer(_)=>[2,3,2,6],
    }}
    pub(super) fn lots(&self)->Vec<(&'static str,i64)>{match self.task{
        Cover(ref d,_)|OnDeck(ref d)=>d.work.lots(),
        Survey=>vec![("lumber",120),("steel",20),("paper",3)],Frame(n)=>frame::frame(n),
        Kit=>vec![("lumber",46),("steel",28),("copper",3),("glass",2)],
        Trial=>vec![("paper",2)],Repair=>fighter::repair_lots(),
        Service=>vec![("steel",5),("lumber",5),("copper",1)],
        Transfer(_)=>vec![("cotton_cloth",2),("steel",3)],
    }}
    pub(super) fn wheels(&self,day:i64)->Option<[i64;2]>{
        let up=day*DAY+540;
        match &self.task{Trial=>Some([up,up+30]),Transfer(f)=>Some([up,up+2*f.km]),
            Cover(_,s)=>Some([s.launch(day),s.launch(day)+30]),
            OnDeck(d) if d.work.flight()=>Some([up,up+30]),_=>None}
    }
    pub(super) fn fuel(&self,day:i64)->i64{self.wheels(day).map_or(0,|[a,z]|((z-a+15)*12+29)/30)}
    pub(super) fn label(&self,j:&Job)->String{
        let s=match &self.task{
            OnDeck(d)=>d.work.label(),
            Cover(_,s)=>self.screen_label(j,s),
            Survey=>"实测水道和海军坡道".into(),
            Frame(k)=>format!("独立机架第{k}/13班{}",if *k==1{" · 原厂机械38千分组"}else{""}),
            Kit=>"装拆卸浮筒、甲板轮架和着舰钩".into(),
            Trial=>"岸站水面起降试飞30分钟".into(),Repair=>"返场修复".into(),Service=>"三架次检修".into(),
            Transfer(f)=>format!("09:00 转场{}公里，预付返航余油，实到水面吊装一小时，母舰锁泊",f.km),
        };
        let fuel=if j.fuel()>0{format!(" · {}{}公斤，起降限游戏模拟海况≤2",if j.base.petrol{"汽油"}else{"煤油"},j.fuel())}else{String::new()};
        format!("{} · 舰机{}号 · {s}{fuel}",self.ship,self.slot)
    }
    fn arrival(&self,day:i64)->Option<i64>{
        let Transfer(f)=&self.task else{return None;};
        Some(day*DAY+540+f.km)
    }
    fn ready(&self,w:&InitialWorld,j:&Job)->bool{
        let Some(home)=w.carrier_home(&self.ship,&j.owner,j.day) else{return false;};
        if let OnDeck(d)=&self.task{return d.valid(w,home,j.day);}
        if let Cover(d,s)=&self.task{return matches!(d.work,Work::Watch{..}) && d.valid(w,home,j.day)
            && s.record(w,&self.ship,&j.owner,j.day);}
        if let Transfer(f)=&self.task{
            if Ferry::plan(w,&f.edge,home,self.lane,j.day).as_ref()!=Some(f){return false;}
        }
        self.wheels(j.day).is_none_or(|times|w.air_dry(&j.base,j.day)
            && times.iter().all(|&m|self.lane.iter().all(|&p|w.water_surface(point(p),m)<=2)))
    }
    pub(super) fn qualified(&self,w:&InitialWorld,j:&Job)->bool{
        w.technology_known_by(&j.owner,HULL,j.day-1) && self.ready(w,j)
            && (!matches!(self.task,OnDeck(_)) || w.technology_known_by(&j.owner,TRAIN,j.day-1))
            && (!matches!(self.task,Cover(..)) || w.technology_known_by(&j.owner,GROUP,j.day-1))
            && w.carrier_capacity(&self.ship).is_some_and(|(_,n)|self.slot>0 && usize::from(self.slot)<=n)
    }
    pub(super) fn live(&self,w:&InitialWorld,o:&str)->bool{
        if let Cover(_,s)=&self.task{return s.together(w,&self.ship,o);}
        if let OnDeck(d)=&self.task{return w.carrier_at_home(&self.ship,o) && d.live(w,o);}
        let Transfer(f)=&self.task else{return true;};
        w.carrier_at_home(&self.ship,o) && w.deck_access(o,&f.edge)
    }
}
#[derive(Default)]
struct History{
    armed:bool,loaded_gun:bool,
    tests:u8,edge:Option<String>,
    lane:Option<Lane>,built:u8,kit:bool,trial:bool,damage:bool,wear:u8,aboard:bool,
}
impl History{
    fn prior(v:&[Entry],ship:&str,slot:u8)->Self{
        let mut s=Self::default();
        for e in v{
            let Some(p)=e.job.deck().filter(|p|p.ship==ship && p.slot==slot) else{continue;};
            match &p.task{
                Cover(..)=>s.record_watch(e),
                OnDeck(d)=>match d.work{
                    Work::Fix=>s.damage=false,
                    Work::Check=>s.wear=0,
                    Work::Test(_) if e.flew()=>{
                        s.wear+=1;
                        s.damage=e.hit() || e.leg==Some(sortie::Leg::Interrupted);
                        if e.returned() && !e.stopped() && e.stand_down.is_none() && !s.damage{s.tests+=1;}
                    }
                    _=>{}
                },
                Survey=>s.lane=Some(p.lane),Frame(k)=>s.built=*k,Kit=>s.kit=true,
                Service=>s.wear=0,Repair=>s.damage=false,
                Trial|Transfer(_) if e.flew()=>{
                    s.wear+=1;
                    s.damage=e.hit() || e.leg==Some(sortie::Leg::Interrupted);
                    if matches!(p.task,Trial) && e.returned() && !e.stopped(){s.trial=true;}
                    s.aboard=e.loaded;
                    if let Transfer(f)=&p.task{if e.loaded{s.edge=Some(f.edge.clone());}}
                }
                _=>{}
            }
        }
        s
    }
    fn next(&self)->Option<Task>{
        if self.lane.is_none(){Some(Survey)}else if self.built<13{Some(Frame(self.built+1))}
        else if !self.kit{Some(Kit)}else if self.damage{Some(Repair)}
        else if self.wear>=3{Some(Service)}else if !self.trial{Some(Trial)}else{None}
    }
}
impl Job{
    pub(super) fn deck(&self)->Option<&Deck>{match &self.mission{Mission::Deck(p)=>Some(p),_=>None}}
}
impl Entry{
    pub(super) fn transfer_time(&self)->Option<i64>{self.job.deck()?.arrival(self.job.day)}
    pub(super) fn deck_point(&self,t:i64)->Option<Point>{
        let p=self.job.deck()?;
        let a=point(p.lane[0]);
        let up=self.job.day*DAY+540;
        let end=self.stand_down.as_ref().map_or(self.job.wheels()?[1],|s|
            s.at+(s.at-up).max(1));
        let elapsed=if self.loaded{t-up}else{(t-up).min(end-t)};
        match &p.task{
            Cover(_,s)=>Some(s.point),
            OnDeck(d)=>Some(d.position(elapsed)),
            Trial=>Some(along(a,point(p.lane[1]),elapsed,15)),
            Transfer(f)=>Some(along(a,f.berth,elapsed,f.km)),
            _=>None,
        }
    }
    pub(super) fn valid_deck(&self,w:&InitialWorld,v:&[Entry],now:i64)->bool{
        let j=&self.job;
        let Some(p)=j.deck() else{return !self.loaded;};
        let s=History::prior(v,&p.ship,p.slot);
        if let Cover(d,_)=&p.task{
            return !self.loaded && s.lane==Some(p.lane) && s.edge.as_ref()==Some(&d.edge)
                && s.ready_to_sail() && s.watch()==d.work;
        }
        if let OnDeck(d)=&p.task{
            return !self.loaded && s.aboard && s.lane==Some(p.lane) && s.edge.as_ref()==Some(&d.edge)
                && s.duty()==Some(d.work);
        }
        if s.aboard || s.lane.or_else(||w.military_seaplane_lane(&j.base))!=Some(p.lane)
            || !s.next().as_ref().map_or(matches!(p.task,Transfer(_)),|t|t==&p.task){return false;}
        if !self.loaded{return true;}
        let Some(at)=self.transfer_time() else{return false;};
        now>=at && self.flew() && !self.stopped() && self.stand_down.is_none()
            && (if now==at{self.leg==Some(sortie::Leg::Flying)}else{self.returned()})
    }
}
impl InitialWorld{
    fn landing_slot(&self,o:&str,ship:&str)->Option<(u8,Option<&str>)>{
        let (_,cap)=self.carrier_capacity(ship)?;
        let mut slots=BTreeMap::new();
        for (key,v) in &self.armies.air.logs{
            for e in v.iter().filter(|e|e.job.owner==o){
                let Some(p)=e.job.deck().filter(|p|p.ship==ship) else{continue;};
                let s=slots.entry(p.slot).or_insert((key.as_str(),false));
                s.1|=e.loaded;
            }
        }
        for n in 1..=cap as u8{
            match slots.get(&n){
                Some((key,false))=>return Some((n,Some(*key))),
                None=>return Some((n,None)),
                _=>{}
            }
        }
        None
    }
    pub(super) fn deck_jobs(&self,o:&str,day:i64)->Vec<Job>{
        let mut jobs=Vec::new();
        if !self.technology_known_by(o,HULL,day-1){return jobs;}
        if self.technology_known_by(o,TRAIN,day-1){jobs.extend(self.training_jobs(o,day,false));}
        let Ok(c)=catalogue() else{return jobs;};
        for (ship,f) in self.naval_fleets(){
            if f.ships.carriers==0 || !self.carrier_at_home(ship,o){continue;}
            let Some((slot,assigned))=self.landing_slot(o,ship) else{continue;};
            if !self.player_directs(o) && assigned.is_none() && (slot>1 || self.declared_opponent(o).is_none()){continue;}
            let port=&f.home_port_id;
            for b in self.military_airfields(o,day){
                if assigned.is_some_and(|key|key!=b.trainer) || self.water_lane_reserved(&b.center,day){continue;}
                let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
                if !log.iter().all(|e|e.clear(self)){continue;}
                let state=History::prior(log,ship,slot);
                let Some(lane)=state.lane.or_else(||self.military_seaplane_lane(&b)) else{continue;};
                let make=|task|Job{owner:o.into(),day,base:b.clone(),
                    mission:Mission::Deck(Deck{ship:ship.clone(),slot,lane,task})};
                let quote=|j:&Job|j.deck().is_some_and(|p|p.ready(self,j)) && self.air_headcount(&b.pool,day,j.crew())
                    && self.air_watch_quote(j.clone()).is_some();
                let ferry=||c.routes.values().filter(|r|(r.from_port_id==*port || r.to_port_id==*port)
                    && self.deck_access(o,&r.id)).find_map(|r|Ferry::plan(self,&r.id,port,lane,day));
                let task=match state.next(){
                    Some(Survey)=>{
                        let Some(ferry)=ferry() else{continue;};
                        if !self.frame_viable(&b) || ![Frame(1),Kit,Trial,Transfer(ferry)].into_iter().all(|t|quote(&make(t))){continue;}
                        Survey
                    }
                    Some(t)=>t,
                    None=>{let Some(ferry)=ferry() else{continue;};Transfer(ferry)}
                };
                let j=make(task);
                if quote(&j) && (!j.engine() || self.engine_available(&j)){jobs.push(j);}
            }
        }
        jobs
    }
    pub(in crate::formal_bootstrap) fn deck_locked(&self,id:&str)->bool{
        if !self.commissioned_carrier(id){return false;}
        let now=self.clock.snapshot().total_minutes;
        self.armies.air.logs.values().filter_map(|v|v.last()).any(|e|e.job.deck().is_some_and(|p|p.ship==id)
            && (e.on_deck_until().is_some_and(|m|now<m)
                || e.transfer_time().is_some_and(|m|if e.loaded{now<m+60}
                else{now<=m && e.stand_down.is_none() && !e.stopped() && matches!(e.leg,Some(sortie::Leg::Flying|sortie::Leg::Booked))})))
    }
    pub fn planes_aboard(&self,id:&str)->usize{
        let now=self.clock.snapshot().total_minutes;
        self.armies.air.logs.values().flatten().filter(|e|e.loaded && e.job.deck().is_some_and(|p|p.ship==id)
            && e.transfer_time().is_some_and(|m|m+60<=now)).count()
    }
    pub(super) fn receive_deck_aircraft(&mut self,t:i64){
        let mut landed=Vec::new();
        for (key,v) in &self.armies.air.logs{
            let Some(e)=v.last() else{continue;};
            let j=&e.job;
            if e.transfer_time()!=Some(t) || e.loaded || e.stopped() || e.stand_down.is_some()
                || e.leg!=Some(sortie::Leg::Flying) || v.iter().any(|r|!r.clear(self))
                || self.supply_controller(j.base.d)!=Some(j.owner.as_str())
                || self.jurisdiction_controller(j.base.d)!=Some(j.owner.as_str())
                || self.administration().get(j.base.d).is_none_or(|d|d.contested){continue;}
            let Some(p)=j.deck() else{continue;};
            let Transfer(f)=&p.task else{continue;};
            if p.live(self,&j.owner) && e.air_position(t).is_some_and(|a|ground_distance_metres(a,f.berth)<=1.){
                landed.push(key.clone());
            }
        }
        for k in landed{self.armies.air.logs.get_mut(&k).unwrap().last_mut().unwrap().loaded=true;}
    }
    pub(super) fn valid_deck_slots(&self)->bool{
        let mut assigned=BTreeMap::new();
        for (key,v) in &self.armies.air.logs{
            for e in v{
                let Some(p)=e.job.deck() else{continue;};
                if assigned.insert((&p.ship,p.slot),key).is_some_and(|b|b!=key){return false;}
            }
        }
        true
    }
    pub(super) fn deck_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        self.training_adoption(o,out);
        self.group_adoption(o,out);
        if !out.has(HULL){return;}
        let now=self.clock.snapshot().total_minutes;
        for v in self.armies.air.logs.values(){
            for e in v.iter().filter(|e|e.job.owner==o){
                let Some(p)=e.job.deck() else{continue;};
                if !e.clear(self){break;}
                if e.loaded && e.transfer_time().is_some_and(|m|m+60<=now){
                    out.used(HULL,e.job.day,&p.ship,1,"架转场实装");
                }
            }
        }
    }
}
