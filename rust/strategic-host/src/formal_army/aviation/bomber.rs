// Independent, paid airframe. A raid reserves one load. An aborted
// sortie keeps the load at its own field, never in the market.
use super::*;
pub(super) const TOPIC:&str="tactical_bombers";

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan{
    pub(super) ally:String,pub(super) foe:String,pub(super) enemy:String,pub(super) point:[f64;2],pub(super) km:i64,
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Task{Frame(u8),Fit,Drill,Service,Repair,Load,Raid(Plan),Desk,Close(Plan,close::Advance),Escort(Plan)}
use Task::*;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release{at:i64,troops:u64,before:u16,loss:u16}

impl Task{
    pub(super) fn position(&self,start:[f64;2],up:i64,down:i64,t:i64)->[f64;2]{
        let (Raid(q)|Close(q,_)|Escort(q))=self else{return start;};
        let flown=(t-up).min(down-t).min(q.km);
        march_leg(start,q.point,ground_distance_metres(start,q.point)*flown as f64/q.km as f64).0
    }
    pub(super) fn crew(&self)->[i64;4]{match self{
        Frame(n)=>frame::hours(*n),Fit|Repair=>[2,3,1,8],Drill=>[2,2,2,4],
        Service=>[1,2,1,6],Load=>[1,1,1,2],Raid(_)=>[2,2,2,4],
        Desk=>[1,2,1,8],Close(..)=>[2,3,3,4],Escort(_)=>[4,4,3,4],
    }}
    pub(super) fn lots(&self)->Vec<(&'static str,i64)>{match self{
        Frame(n)=>frame::frame(*n),
        Fit=>vec![("steel",22),("lumber",16),("copper",3),("glass",2),("ammunition",1)],
        Service=>vec![("steel",5),("lumber",4),("copper",1)],
        Repair=>fighter::repair_lots(),Load=>vec![("ammunition",1)],
        Drill|Raid(_)=>vec![("paper",2)],
        Desk=>vec![("steel",2),("copper",8),("glass",3),("machinery",10)],
        Close(..)|Escort(_)=>vec![("paper",3)],
    }}
    pub(super) fn wheels(&self,day:i64)->Option<[i64;2]>{
        let start=day*DAY+540;
        match self{Drill=>Some([start,start+30]),Raid(q)|Escort(q)=>Some([start,start+2*q.km+15]),
            Close(q,_)=>Some([start-100,start-100+2*q.km+15]),_=>None}
    }
    pub(super) fn fuel(&self)->i64{
        let one=self.wheels(0).map_or(0,|[a,b]|((b-a+15)*12+29)/30);
        if matches!(self,Escort(_)){one*2}else{one}
    }
    pub(super) fn label(&self)->String{match self{
        Frame(n)=>format!("战术轰炸机独立机架第{n}/13班{}",if *n==1{" · 布22、木130、原厂机械38千分组"}else{""}),
        Fit=>"挂架、瞄准席与一份训练弹".into(),Load=>"机库补一份实弹".into(),
        Drill=>"双人机组带飞投放考核".into(),Service=>"战术机三架次例修".into(),Repair=>"战术机战损与返场检修".into(),
        Raid(q)=>format!("09:00 支援{}对{} · 单程{}公里，临空复核原阵地交战，限投一份，未投保留",q.ally,q.foe,q.km),
        Desk=>"近支值班室另装接收台与发电机".into(),
        Close(q,_)=>format!("随{}进攻{} · 单程{}公里，07:00 到位发报，07:05 收令，07:20 起飞 · 野战台一班，接收台煤油1公斤，目标移动停投",q.ally,q.foe,q.km),
        Escort(q)=>format!("09:00 双机支援{}对{} · 单程{}公里，战斗机全程护航，交火耗一份弹，当日停守本土",q.ally,q.foe,q.km),
    }}
    pub(super) fn qualified(&self,w:&InitialWorld,j:&Job)->bool{
        if !w.technology_known_by(&j.owner,TOPIC,j.day-1)
            || self.wheels(j.day).is_some() && !w.air_dry(&j.base,j.day){return false;}
        match self{
            Frame(n)=>(1..=13).contains(n),
            Desk=>w.technology_known_by(&j.owner,close::CLOSE,j.day-1),
            Raid(q)|Escort(q)|Close(q,_)=>q.ally!=q.foe && q.enemy!=j.owner && !q.enemy.is_empty() && w.armies.units.contains_key(&q.ally)
                && w.armies.units.contains_key(&q.foe) && (-180. ..=180.).contains(&q.point[0])
                && (-90. ..=90.).contains(&q.point[1]) && sortie::range(&j.base,q.point)==Some(q.km)
                && sortie::dry(q.point,j.day) && match self{
                    Close(_,a)=>w.technology_known_by(&j.owner,close::CLOSE,j.day-1) && a.valid(w,j,q),
                    Escort(_)=>w.technology_known_by(&j.owner,escort::TOPIC,j.day-1),
                    _=>true,
                },
            _=>true
        }
    }
}
#[derive(Default)]
struct State{built:u8,rig:bool,trained:bool,loaded:bool,wear:usize,damage:bool}
impl State{
    fn prior(log:&[Entry])->Self{
        let mut s=Self::default();
        for r in log{
            let Mission::Bomber(t)=&r.job.mission else{continue;};
            match t{
                Frame(n)=>s.built=*n,
                Fit=>{s.rig=true;s.loaded=true;}
                Load=>s.loaded=true,Service=>s.wear=0,Repair=>s.damage=false,
                Drill|Raid(_)|Close(..)|Escort(_) if r.flew()=>{
                    s.wear+=1;
                    if matches!(t,Drill) && !r.stopped() && r.returned(){s.trained=true;s.loaded=false;}
                    if r.release.is_some(){s.loaded=false;}
                    s.damage=r.hit() || r.leg==Some(sortie::Leg::Interrupted);
                }
                _=>{}
            }
        }
        s
    }
    fn next(&self)->Option<Task>{
        if self.damage{Some(Repair)}else if self.built<13{Some(Frame(self.built+1))}
        else if !self.rig{Some(Fit)}else if self.wear==3{Some(Service)}
        else if !self.loaded{Some(Load)}else if !self.trained{Some(Drill)}else{None}
    }
}
pub(super) fn ready(log:&[Entry])->bool{State::prior(log).next().is_none()}
impl Plan{
    pub(super) fn live(&self,w:&InitialWorld,o:&str)->bool{
        let Some(a)=w.armies.units.get(&self.ally) else{return false;};
        let Some(b)=w.armies.units.get(&self.foe) else{return false;};
        a.government==o && a.strength>0 && b.government==self.enemy && b.strength>0 && b.point==self.point
            && w.home_commands_army(a) && !w.military_refuses_orders(&self.ally)
            && w.army_directive(&self.ally).posture!=ArmyPosture::Guerrilla
            && w.at_war(o,&self.enemy) && w.military_counter_public(b)
            && !w.army_unavailable_for_land(&self.ally) && !w.army_unavailable_for_land(&self.foe)
            && w.validate_concession_entry(o,self.point).is_ok()
            && w.armies.contact.values().any(|c|c.defender.as_ref().is_some_and(|d|
                c.attacker.id==self.ally && d.id==self.foe || d.id==self.ally && c.attacker.id==self.foe))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn bomber_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1914 && self.technology_known_by(o,"military_aviation",day-1)
            && !self.bomber_jobs(o,day,true).is_empty()
    }
    pub(super) fn bomber_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !study && !self.technology_known_by(o,TOPIC,day-1) || self.declared_opponent(o).is_none(){return out;}
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.iter().any(|e|!e.clear(self)){continue;}
            let job=|t|Job{day,owner:o.into(),base:b.clone(),mission:Mission::Bomber(t)};
            let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
            let state=State::prior(log);
            if let Some(t)=state.next(){
                if matches!(t,Frame(1)) && (!ready(&job(Fit)) || !ready(&job(Drill)) || !self.frame_viable(&b)
                    || !study && !self.engine_available(&job(Frame(1))) || !self.armies.units.iter().any(|(id,u)|
                        u.government==o && u.strength>0 && !self.army_unavailable_for_land(id) && self.home_commands_army(u)
                        && sortie::range(&b,u.point).is_some())){continue;}
                if matches!(t,Drill) && !self.air_dry(&b,day){continue;}
                let j=job(t);
                if ready(&j){out.push(j);}
                continue;
            }
            if !self.air_dry(&b,day){continue;}
            for c in self.armies.contact.values(){
                let Some(d)=&c.defender else{continue;};
                for (id,foe) in [(&c.attacker.id,&d.id),(&d.id,&c.attacker.id)]{
                    let Some(u)=self.armies.units.get(foe) else{continue;};
                    let Some(km)=sortie::range(&b,u.point) else{continue;};
                    let q=Plan{ally:id.clone(),foe:foe.clone(),point:u.point,enemy:u.government.clone(),km};
                    if !q.live(self,o) || !sortie::dry(u.point,day) || self.player_directs(o)!=self.player_commands_army(id)
                        || !self.player_directs(o) && self.armies.directives.contains_key(id){continue;}
                    let j=job(Raid(q));
                    if ready(&j){
                        if self.technology_known_by(o,escort::TOPIC,day-1){
                            if let Some(pair)=self.escort_plan(&j){out.push(pair);}
                        }
                        out.push(j);
                    }
                }
            }
        }
        out
    }
}

fn loss(n:u64,before:u16)->u16{
    // Game calibration. At most one six-person section is disrupted.
    before.min(1500u64.div_ceil(n.max(6)) as u16)
}
impl Entry{
    pub(super) fn strike_minute(&self)->Option<i64>{
        let Mission::Bomber(Raid(q)|Escort(q)|Close(q,_))=&self.job.mission else{return None;};
        Some(self.wheels()?[0]+q.km+5)
    }
    pub(super) fn bomber_launch(&self,w:&InitialWorld)->bool{
        match &self.job.mission{
            Mission::Bomber(Raid(q)|Escort(q))=>self.stand_down.is_none() && q.live(w,&self.job.owner),
            Mission::Bomber(Close(..))=>self.request.is_some() && self.close_live(w),
            _=>true,
        }
    }
    pub(super) fn valid_bomber(&self,w:&InitialWorld,log:&[Entry],now:i64)->bool{
        let Mission::Bomber(t)=&self.job.mission else{return self.release.is_none();};
        if !State::prior(log).next().as_ref().map_or(matches!(t,Raid(_)|Desk|Close(..)|Escort(_)),|next|next==t){return false;}
        let Some(s)=&self.release else{return true;};
        Some(s.at)==self.strike_minute() && s.at<=now && self.airborne_before(w,s.at)
            && self.airborne_before(w,s.at+1) && s.before<=10000 && s.troops>0 && s.loss==loss(s.troops,s.before)
    }
    pub(super) fn strike_note(&self)->String{
        if self.stand_down.is_some(){return " · 已撤令，保留挂弹".into();}
        let mut note=self.release.as_ref().map_or_else(String::new,|s|format!(" · 实投一份，目标组织度下降{}基点",s.loss));
        note.push_str(self.escort_note());
        note
    }
}
impl InitialWorld{
    pub(super) fn strike_posts(&mut self,t:i64){
        let mut hits=Vec::new();
        for (serial,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            let j=&r.job;
            let Mission::Bomber(Raid(q)|Escort(q)|Close(q,_))=&j.mission else{continue;};
            if r.leg!=Some(sortie::Leg::Flying) || r.strike_minute()!=Some(t) || r.stopped() || r.release.is_some()
                || r.stand_down.is_some() || !r.close_live(self) || !q.live(self,&j.owner) || log.iter().any(|e|!e.clear(self))
                || self.jurisdiction_controller(j.base.d)!=Some(j.owner.as_str())
                || self.supply_controller(j.base.d)!=Some(j.owner.as_str())
                || self.administration().get(j.base.d).is_none_or(|d|d.contested){continue;}
            hits.push((serial.clone(),q.foe.clone()));
        }
        for (serial,foe) in hits{
            let a=self.armies.units.get_mut(&foe).unwrap();
            let before=a.condition.organization_bp;
            let loss=loss(a.strength,before);
            a.condition.organization_bp-=loss;
            self.armies.air.logs.get_mut(&serial).unwrap().last_mut().unwrap().release=
                Some(Release{at:t,troops:a.strength,before,loss});
        }
    }
    pub(super) fn bomber_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TOPIC){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Bomber(_))){
            out.signed(TOPIC,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                match &j.mission{
                    Mission::Bomber(Drill) if r.returned() && !r.stopped()=>out.installed(TOPIC,j.day,&j.base.center,
                        format!("独立战术机 bomber:{} 双人机组考核",j.base.works)),
                    Mission::Bomber(Raid(q)|Escort(q)|Close(q,_)) if r.release.is_some()=>out.used(TOPIC,j.day,&q.ally,1,"次实际支援"),
                    _=>{}
                }
            }
        }
    }
}
