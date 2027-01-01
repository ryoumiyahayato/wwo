// One new serial per academy. No trainer conversion or civilian hull transfer.
use super::*;
use crate::formal_bootstrap::navy::FleetFix;
pub(super) const TOPIC:&str="floatplane_reconnaissance";
type Lane=[[i32;2];2];
type Point=[f64;2];

#[derive(Clone,PartialEq,Debug,Serialize,Deserialize)]
enum Task{Survey,Slip,Frame(u8),Floats,Drill,Repair,Service,Scout(FleetFix)}
use Task::*;
#[derive(Clone,PartialEq,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Patrol{lane:Lane,task:Task}
fn point(x:[i32;2])->Point{x.map(|v|f64::from(v)/1e6)}
fn leg(a:Point,z:Point)->i64{(ground_distance_metres(a,z)/1000.).ceil() as i64}
fn along(a:Point,z:Point,t:i64,dt:i64)->Point{
    if t==dt{return z;}
    march_leg(a,z,ground_distance_metres(a,z)*t as f64/dt as f64).0
}
impl Patrol{
    pub(super) fn engine(&self)->bool{matches!(self.task,Frame(1))}
    pub(super) fn crew(&self)->[i64;4]{match self.task{
        Survey=>[1,1,1,4],Slip=>[3,2,1,8],Frame(n)=>frame::hours(n),
        Floats|Repair=>[2,3,1,8],Service=>[1,2,1,6],Drill|Scout(_)=>[2,2,2,4]
    }}
    pub(super) fn lots(&self)->Vec<(&'static str,i64)>{match self.task{
        Survey=>vec![("paper",3)],Slip=>vec![("lumber",120),("steel",20)],
        Frame(n)=>frame::frame(n),Floats=>vec![("lumber",46),("steel",12),("copper",3),("glass",2)],
        Repair=>fighter::repair_lots(),Service=>vec![("steel",5),("lumber",5),("copper",1)],
        Drill|Scout(_)=>vec![("paper",2),("cotton_cloth",1)],
    }}
    pub(super) fn wheels(&self,day:i64)->Option<[i64;2]>{
        let base=point(self.lane[0]);
        match &self.task{
            Drill=>Some([day*DAY+540,day*DAY+570]),
            Scout(f)=>Some([f.at().checked_sub(5+leg(base,f.point(false)))?,f.at().checked_add(leg(f.point(true),base))?]),
            _=>None,
        }
    }
    pub(super) fn fuel(&self,day:i64)->i64{self.wheels(day).map_or(0,|[a,z]|((z-a+15)*12+29)/30)}
    pub(super) fn position(&self,a:i64,z:i64,t:i64)->Option<Point>{
        let base=point(self.lane[0]);
        match &self.task{
            Drill=>Some(along(base,point(self.lane[1]),(t-a).min(z-t),15)),
            Scout(f)=>{
                let u=f.at()-5;
                let v=f.at();
                let x=f.point(false);
                let y=f.point(true);
                Some(if t<=u{along(base,x,t-a,u-a)}else if t<=v{along(x,y,t-u,v-u)}else{along(y,base,t-v,z-v)})
            }
            _=>None,
        }
    }
    pub(super) fn launch(&self,w:&InitialWorld,o:&str)->bool{
        match &self.task{Drill=>true,Scout(f)=>f.live(w,o),_=>false}
    }
    fn flight_ok(&self,w:&InitialWorld,j:&Job)->bool{
        if let Scout(f)=&self.task{
            let origin=point(self.lane[0]);
            if ![false,true].into_iter().all(|drop|(31..=90).contains(&leg(origin,f.point(drop)))
                && ground_distance_metres(point(j.base.strip[0]),f.point(drop))>30_000.)
                || ground_distance_metres(f.point(false),f.point(true))>5000.
                || !f.fit(w,&j.owner,j.day){return false;}
        }
        if let Some([up,down])=self.wheels(j.day){
            return w.air_dry(&j.base,j.day) && [up,down].iter().all(|&t|
                self.lane.iter().all(|&p|w.water_surface(point(p),t)<=2))
        }
        !matches!(self.task,Scout(_))
    }
    pub(super) fn qualified(&self,w:&InitialWorld,j:&Job)->bool{
        [TOPIC,RECON,"flying_boat_service"].iter().all(|s|w.technology_known_by(&j.owner,s,j.day-1))
            && self.flight_ok(w,j)
    }
    pub(super) fn label(&self,j:&Job)->String{
        let text=match &self.task{
            Survey=>"岸段测量 · 连续水面一公里".into(),Slip=>"水上坡道 · 木120、钢20公斤".into(),
            Frame(n)=>format!("独立机架第{n}/13班{}",if *n==1{" · 原厂机械38千分组"}else{""}),
            Floats=>"浮筒、支架与观察席".into(),Drill=>"水面起降考核30分钟".into(),
            Service=>"三架次例修".into(),Repair=>"返场检修".into(),
            Scout(f)=>{
                let m=f.at()%DAY;
                let home=point(self.lane[0]);
                format!("为{}侦察 · 去{}公里，{:02}:{:02}观察，五分钟内飞{:.1}公里投递，返{}公里",
                    f.escort,leg(home,f.point(false)),(m-5)/60,(m-5)%60,ground_distance_metres(f.point(false),f.point(true))/1000.,leg(f.point(true),home))
            }
        };
        let fuel=if j.fuel()>0{format!(" · {}{}公斤 · 起降限游戏模拟海况≤2",if j.base.petrol{"汽油"}else{"煤油"},j.fuel())}else{String::new()};
        format!("水侦机 {} · {text}{fuel}",j.base.works)
    }
}

#[derive(Default)]
struct State{lane:Option<Lane>,slip:bool,frame:u8,rig:bool,trained:bool,wear:usize,damage:bool}
impl State{
    fn prior(v:&[Entry])->Self{
        let mut s=Self::default();
        for e in v{
            let Mission::Float(p)=&e.job.mission else{continue;};
            match &p.task{
                Survey=>s.lane=Some(p.lane),Slip=>s.slip=true,Frame(n)=>s.frame=*n,Floats=>s.rig=true,
                Service=>s.wear=0,Repair=>s.damage=false,
                Drill|Scout(_) if e.flew()=>{
                    s.wear+=1;
                    s.damage=e.hit() || e.leg==Some(sortie::Leg::Interrupted);
                    if matches!(p.task,Drill) && e.returned() && !e.stopped(){s.trained=true;}
                }
                _=>{}
            }
        }
        s
    }
    fn next(&self)->Option<Task>{
        if self.lane.is_none(){Some(Survey)}else if !self.slip{Some(Slip)}
        else if self.frame<13{Some(Frame(self.frame+1))}else if !self.rig{Some(Floats)}
        else if self.damage{Some(Repair)}else if self.wear>=3{Some(Service)}
        else if !self.trained{Some(Drill)}else{None}
    }
}
impl Entry{
    fn scout(&self)->Option<&FleetFix>{
        match &self.job.mission{Mission::Float(Patrol{task:Scout(f),..})=>Some(f),_=>None}
    }
    pub(super) fn float_times(&self)->Option<[i64;2]>{let at=self.scout()?.at();Some([at-5,at])}
    pub(super) fn float_display(&self,w:&InitialWorld)->Option<String>{
        let report=self.sea_report.as_ref()?;
        if !self.clear(w){return None;}
        self.scout()?.display(w,report)
    }
    pub(super) fn valid_float(&self,w:&InitialWorld,v:&[Entry],now:i64)->bool{
        let Mission::Float(p)=&self.job.mission else{return self.sea_report.is_none();};
        let s=State::prior(v);
        if s.lane.or_else(||w.military_seaplane_lane(&self.job.base))!=Some(p.lane)
            || !s.next().as_ref().map_or(matches!(p.task,Scout(_)),|t|t==&p.task){return false;}
        let Some(n)=&self.sea_report else{return true;};
        let Some(f)=self.scout() else{return false;};
        let t=f.at();
        t-5<=now && self.airborne_before(w,t-4) && (!n.delivered || t<=now && self.airborne_before(w,t+1)) && f.valid_note(w,n)
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn float_study(&self,o:&str)->bool{
        let day=self.clock.current_day();
        crate::calendar::date_at_day(day).0>=1914 && !self.float_jobs(o,day+1,true).is_empty()
    }
    pub(super) fn float_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !study && !self.technology_known_by(o,TOPIC,day-1)
            || ![RECON,"flying_boat_service"].iter().all(|s|self.technology_known_by(o,s,day-1)){return out;}
        let fixes=self.fleet_fixes(o,day);
        if study && fixes.is_empty(){return out;}
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if !log.iter().all(|e|e.clear(self)) || self.water_lane_reserved(&b.center,day){continue;}
            let s=State::prior(log);
            if s.lane.is_none() && fixes.is_empty(){continue;}
            let Some(lane)=s.lane.or_else(||self.military_seaplane_lane(&b)) else{continue;};
            let make=|task|Job{owner:o.into(),base:b.clone(),day,mission:Mission::Float(Patrol{lane,task})};
            let ready=|j:&Job|matches!(&j.mission,Mission::Float(p) if p.flight_ok(self,j))
                && self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
            let mut flights=fixes.iter().map(|f|make(Scout(f.clone()))).filter(|j|ready(j));
            if let Some(t)=s.next(){
                if matches!(t,Survey) && (flights.next().is_none() || !self.frame_viable(&b)
                    || ![Slip,Frame(1),Floats,Drill].into_iter().all(|task|ready(&make(task)))){continue;}
                let j=make(t);
                if ready(&j) && (!j.engine() || self.engine_available(&j)){out.push(j);}
            }else{out.extend(flights);}
        }
        out
    }
    pub(super) fn deliver_float_reports(&mut self,t:i64){
        if self.transport.migration_clock()!=t{return;}
        let mut changes=Vec::new();
        for (k,v) in &self.armies.air.logs{
            let Some(e)=v.last() else{continue;};
            let Some([observe,drop])=e.float_times() else{continue;};
            if t!=observe && t!=drop{continue;}
            let j=&e.job;
            let Some(f)=e.scout() else{continue;};
            if e.leg!=Some(sortie::Leg::Flying) || e.stopped()
                || self.supply_controller(j.base.d)!=Some(j.owner.as_str())
                || self.jurisdiction_controller(j.base.d)!=Some(j.owner.as_str())
                || self.administration().get(j.base.d).is_none_or(|d|d.contested)
                || !v.iter().all(|x|x.clear(self))
                || e.air_position(t).is_none_or(|p|ground_distance_metres(p,f.point(t==drop))>1.){continue;}
            if t==observe && e.sea_report.is_none(){
                if let Some(n)=f.observe(self,&j.owner){changes.push((k.clone(),n));}
            }else if t==drop && f.live(self,&j.owner){
                if let Some(mut n)=e.sea_report.clone().filter(|n|!n.delivered){
                    n.delivered=true;
                    changes.push((k.clone(),n));
                }
            }
        }
        for (k,n) in changes{
            self.armies.air.logs.get_mut(&k).unwrap().last_mut().unwrap().sea_report=Some(n);
        }
    }
    pub(super) fn float_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Float(_))){
            out.signed(TOPIC,p.job.day,&p.job.base.center,p.job.label());
        }
        for v in self.armies.air.logs.values(){
            for r in v.iter().filter(|r|r.job.owner==o && matches!(r.job.mission,Mission::Float(_))){
                if !r.clear(self){break;}
                if matches!(r.job.mission,Mission::Float(Patrol{task:Drill,..})) && r.returned() && !r.stopped(){
                    out.installed(TOPIC,r.job.day,&r.job.base.center,"水上试飞返场");
                }else if let Some(f)=r.scout().filter(|_|r.sea_report.as_ref().is_some_and(|n|n.delivered)){
                    out.used(TOPIC,r.job.day,&f.escort,1,"次舰上实收水侦报告");
                }
            }
        }
    }
}
