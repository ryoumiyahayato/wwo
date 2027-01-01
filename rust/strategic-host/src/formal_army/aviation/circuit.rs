// Each board belongs to one paid military school site. Office tools and
// instructors stay at that site. New field loops are costed per deployment.
use super::*;
pub(super) const BOARD:&str="military_switchboards";
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
pub(super) enum Work { Fit(u8), Proof(u8), Relay(Vec<Line>) }
use Work::*;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Line { army:String, station:String, point:[f64;2], km:i64 }
impl Work {
    pub(super) fn crew(&self)->[i64;4]{
        match self { Fit(_)=>[1,2,1,6], Proof(_)=>[0,2,1,8],
            // Flight roster, operators and two line workers per terminal.
            Relay(v)=>[2+v.len() as i64,4+v.len() as i64,3,8] }
    }
    pub(super) fn lots(&self)->Vec<(&'static str,i64)>{
        match self {
            Fit(k)=>vec![("copper",8),("lumber",if *k==1{4}else{3}),("machinery",if *k==3{2}else{3})],
            // The office supplies one tested pair. Buy the other pair
            // once, in addition to the three units of trial copper.
            Proof(1)=>vec![("copper",21),("leather_goods",2),("machinery",8),("electricity_service",4),("paper",1)],
            Proof(_)=>vec![("copper",3),("electricity_service",4),("paper",1)],
            Relay(v)=>{
                let n=v.len() as i64;
                let km=v.iter().map(|r|r.km).sum::<i64>();
                vec![("electricity_service",2),("paper",3),("copper",9*n+4*km),("leather_goods",n),("machinery",4*n)]
            }
        }
    }
    pub(super) fn label(&self)->String{
        match self {
            Fit(k)=>format!("军用交换台装配 {k}/3 · 4人各6小时"),
            Proof(k)=>format!("军用交换台两路回线公开试呼 {k}/2 · 24人时"),
            Relay(v)=>format!("目视返场后并接{}路，实敷回线 · {}",v.len(),
                v.iter().map(|r|r.army.as_str()).collect::<Vec<_>>().join("、")),
        }
    }
    pub(super) fn target(&self)->Option<(&str,&str,[f64;2],i64)>{
        let Relay(v)=self else{return None;};
        let r=v.first()?;
        Some((&r.army,&r.station,r.point,r.km))
    }
    pub(super) fn eligible(&self,w:&InitialWorld,j:&Job)->bool{
        let b=&j.base;
        if !w.technology_known_by(&j.owner,BOARD,j.day-1){return false;}
        let Relay(v)=self else{return true;};
        let mut ids=BTreeSet::new();
        (2..=16).contains(&v.len()) && w.technology_known_by(&j.owner,RECON,j.day-1)
            && v.iter().all(|r|ids.insert(&r.army) && w.armies.units.contains_key(&r.army)
                && !r.station.is_empty() && r.point.iter().all(|x|x.is_finite())
                && sortie::range(b,r.point)==Some(r.km) && r.km<=5
                && ground_distance_metres(r.point,v[0].point)<=5000.
                && w.administrative_opening.land_segment(origin(b),r.point).unwrap_or(false))
    }
}
fn origin(b:&AirBase)->[f64;2]{b.strip[0].map(|v|f64::from(v)/1_000_000.)}
fn last(log:&[Entry])->Option<(&Work,i64)>{
    log.iter().rev().find_map(|r|match &r.job.mission{Mission::Board(t)=>Some((t,r.job.day)),_=>None})
}
pub(super) fn installed(log:&[Entry])->bool{
    matches!(last(log),Some((Proof(2)|Relay(_),_)))
}
fn next(log:&[Entry],day:i64)->Option<Work>{
    match last(log){
        None=>Some(Fit(1)),
        Some((Fit(1),_))=>Some(Fit(2)),
        Some((Fit(2),_))=>Some(Fit(3)),
        Some((Fit(3),d)) if day-d>=4=>Some(Proof(1)),
        Some((Proof(1),d)) if day-d>=4=>Some(Proof(2)),
        _=>None,
    }
}
impl Entry {
    pub(super) fn valid_board(&self,log:&[Entry])->bool{
        match &self.job.mission{
            Mission::Board(Relay(v))=>installed(log) && self.patches.len()<=v.len() && self.patches.len()!=1
                && self.patches.iter().all(|id|v.iter().any(|r|r.army==*id))
                && self.patches.is_empty()!=self.handed_report(),
            Mission::Board(t)=>next(log,self.job.day).as_ref()==Some(t) && self.patches.is_empty(),
            _=>self.patches.is_empty(),
        }
    }
}
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn validate_military_boards(&self)->io::Result<()>{
        self.validate_board_studies()?;
        for j in self.armies.air.logs.values().flatten().map(|r|&r.job).chain(self.armies.air.orders.values().map(|p|&p.job)){
            if (matches!(j.mission,Mission::Board(_)) || j.network()) && !self.military_phone_bench(&j.owner,&j.base.center,j.base.d,j.day,false){
                return Err(invalid("军用接线台缺少本地带电回线实付记录"));
            }
        }
        Ok(())
    }
    fn connected_patch(&self,j:&Job,r:&Line)->bool{
        self.patrol_recipient(&r.army,&j.owner) && self.armies.units.get(&r.army).is_some_and(|u|
            u.destination.is_none() && u.recruiting_place==r.station && u.point==r.point
            && self.deployed_district(u)==Some(j.base.d))
            && self.validate_concession_entry(&j.owner,r.point).is_ok()
    }
    pub(super) fn live_patches(&self,j:&Job)->BTreeSet<String>{
        let Mission::Board(Relay(lines))=&j.mission else{return BTreeSet::new();};
        lines.iter().filter(|r|self.connected_patch(j,r)).map(|r|r.army.clone()).collect()
    }
    pub(in crate::formal_bootstrap) fn board_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1918 && self.technology_known_by(o,"field_telephone",day-1)
            && !self.board_opportunities(o,day).is_empty()
    }
    pub(in crate::formal_bootstrap) fn board_record(&self,o:&str,day:i64)->bool{
        self.armies.air.logs.values().flatten().any(|r|{
            let j=&r.job;
            j.owner==o && j.day<=day && matches!(j.mission,Mission::Convert)
                && self.military_phone_bench(o,&j.base.center,j.base.d,day+1,false)
        })
    }
    pub(super) fn board_jobs(&self,o:&str,day:i64)->Vec<Job>{
        if self.technology_known_by(o,BOARD,day-1){self.board_opportunities(o,day)}else{Vec::new()}
    }
    fn board_opportunities(&self,o:&str,day:i64)->Vec<Job>{
        let mut out=Vec::new();
        if !self.technology_known_by(o,RECON,day-1)
            || self.declared_opponent(o).is_none(){return out;}
        for b in self.military_airfields(o,day){
            let Some(log)=self.armies.air.logs.get(&b.trainer) else{continue;};
            if !battery::converted(log) || log.iter().any(|r|!r.clear(self))
                || !self.military_phone_bench(o,&b.center,b.d,day,true)
                || !(self.local_utility_shift(&b.center,day-1) || self.local_utility_shift(&b.center,day)){continue;}
            let make=|t|Job{base:b.clone(),owner:o.into(),day,mission:Mission::Board(t)};
            let mut v=Vec::<Line>::new();
            for (id,u) in &self.armies.units{
                if u.government!=o || self.player_directs(o)!=self.player_commands_army(id)
                    || !self.player_directs(o) && self.armies.directives.contains_key(id){continue;}
                let Some(km)=sortie::range(&b,u.point).filter(|n|*n<=5) else{continue;};
                let r=Line{army:id.clone(),point:u.point,station:u.recruiting_place.clone(),km};
                if self.connected_patch(&make(Fit(1)),&r) && self.administrative_opening.land_segment(origin(&b),u.point).unwrap_or(false)
                    && v.first().is_none_or(|p|ground_distance_metres(p.point,u.point)<=5000.){v.push(r);}
                if v.len()==16{break;}
            }
            if v.len()<2 || !self.armies.units.iter().any(|(id,u)|self.at_war(o,&u.government)
                && self.military_counter_public(u) && !self.army_unavailable_for_land(id)
                && ground_distance_metres(v[0].point,u.point)<=15_000.){continue;}
            let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
            let flight=loop{
                let j=make(Relay(v.clone()));
                if ready(&j){break Some(j);}
                v.pop();
                if v.len()<2{break None;}
            };
            let Some(mut j)=flight else{continue;};
            if let Some(t)=next(log,day){
                if !ready(&make(Proof(1))){continue;}
                j=make(t);
            }else if !installed(log){continue;}
            else if survey::wear(log)>=3{j.mission=Mission::Overhaul;}
            else if !self.air_dry(&b,day) || !sortie::dry(v[0].point,day){continue;}
            if ready(&j){out.push(j);}
        }
        out
    }
    pub(super) fn board_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(BOARD){return;}
        if let Some(p)=self.armies.air.orders.get(o).filter(|p|matches!(p.job.mission,Mission::Board(_))){
            out.signed(BOARD,p.job.day-1,&p.job.base.center,p.job.label());
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                match &j.mission{
                    Mission::Board(Proof(2))=>out.installed(BOARD,j.day,&j.base.center,"军用交换台两轮接线考核"),
                    Mission::Board(Relay(_)) if r.patches.len()>1=>out.used(BOARD,j.day,&j.base.center,r.patches.len() as i64,"路并行接通"),
                    _ if r.patched=>out.used(BOARD,j.day,&j.base.center,2,"路空情接通"),
                    _=>{}
                }
            }
        }
    }
}
