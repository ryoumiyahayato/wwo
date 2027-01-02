// Orthogonal survey in local metres. The flight follows the paid strip;
// control uses both ends, a surveyed perpendicular offset and a check at
// the registered recruiting station outside the strip.
use super::*;

pub(super) const MAP:&str="aerial_survey_photography";
pub(super) const READ:&str="aerial_photo_interpretation";

#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(super) enum Phase{
    Office,Instrument,Baseline,Traverse,Expose,Develop,Draw,Check,Interpret,
}
use Phase::*;

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Control{
    station:String,
    // Microdegrees and millimetres, archived before the first exposure.
    marks:[[i32;2];4],
    distances:[u32;5],
}
fn deg(p:[i32;2])->[f64;2]{p.map(|n|f64::from(n)/1_000_000.)}
fn micro(p:[f64;2])->[i32;2]{p.map(|v|(v*1_000_000.).round() as i32)}
fn offset(p:[f64;2],east:f64,north:f64)->[f64;2]{
    [(p[0]+east/(111_320.*p[1].to_radians().cos())+180.).rem_euclid(360.)-180.,p[1]+north/111_320.]
}
fn grid(p:[f64;2],q:[f64;2])->[f64;2]{
    [111_320.*p[1].to_radians().cos()*((q[0]-p[0]+180.).rem_euclid(360.)-180.),111_320.*(q[1]-p[1])]
}
impl Control{
    fn measure(w:&InitialWorld,b:&AirBase)->Option<Self>{
        let station=b.center.strip_prefix("market:center:")?;
        let point=w.transport.network().node_coordinates(station)?;
        let [a,z]=b.strip.map(deg);
        let [x,y]=grid(a,z);
        let len=x.hypot(y);
        if !(495. ..=505.).contains(&len){return None;}
        let cross=micro(offset(a,250.*y/len,-250.*x/len));
        let marks=[b.strip[0],b.strip[1],cross,micro(point)];
        let mut distances=[0;5];
        for (k,(i,j)) in [(0,1),(0,2),(1,2),(0,3),(1,3)].into_iter().enumerate(){
            let p=deg(marks[i]);let q=deg(marks[j]);
            if !w.administrative_opening.land_segment(p,q).ok()?
                || w.administrative_opening.district_at(q)!=Some(b.d){return None;}
            distances[k]=(ground_distance_metres(p,q)*1000.).round() as u32;
        }
        Some(Self{station:station.into(),marks,distances})
    }
    // Two overlapping 2 km plates, quantized to 2 m samples. The station
    // is held out of registration. Reject disagreement over one sample
    // diagonal and sheets lacking an independent station tie.
    fn tie(&self)->bool{
        let [a,z,c,s]=self.marks.map(deg);
        let [x,y]=grid(a,z);
        let len=x.hypot(y);
        let [u,v]=grid(a,c);
        if !(495. ..=505.).contains(&len) || (x*v-y*u).abs()<100_000.{return false;}
        let [u,v]=grid(a,s);
        let along=((x*u+y*v)/len/2.).round()*2.;
        let across=((y*u-x*v)/len/2.).round()*2.;
        let t=offset(a,(x*along+y*across)/len,(y*along-x*across)/len);
        along.abs()<=1000. && across.abs()<=1000. && ground_distance_metres(t,s)<=3.
            && (ground_distance_metres(t,z)*1000.-f64::from(self.distances[4])).abs()<=3000.
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plates{
    // Each plate contains nine rows of nine 250 m samples. A set bit means
    // that the formal water geometry actually reported dry land.
    land:[[u16;9];2],
    forts:BTreeSet<String>,
    columns:BTreeMap<String,u64>,
}
impl Plates{
    fn sample(w:&InitialWorld,c:&Control,day:i64)->Option<Self>{
        let [a,z,_,_]=c.marks.map(deg);
        let [x,y]=grid(a,z);
        let n=x.hypot(y);
        if !c.tie(){return None;}
        let mut land=[[0;9];2];
        for (plate,rows) in land.iter_mut().enumerate(){
            for (i,row) in rows.iter_mut().enumerate(){
                for j in 0..9{
                    let along=(j as f64-4.+2.*plate as f64)*250.;
                    let across=(i as f64-4.)*250.;
                    let p=offset(a,(along*x+across*y)/n,(along*y-across*x)/n);
                    if w.administrative_opening.land_segment(p,p).ok()?{*row|=1<<j;}
                }
            }
        }
        // Seven columns coincide on both exposures.
        if land[0].iter().zip(land[1]).any(|(l,r)|(*l>>2)!=(r&127)){return None;}
        let covered=|p|{
            let [u,v]=grid(a,p);
            (-1000. ..=1500.).contains(&((u*x+v*y)/n)) && ((u*y-v*x)/n).abs()<=1000.
        };
        let (yr,m,d)=crate::calendar::date_at_day(day);
        let date=format!("{yr:04}-{m:02}-{d:02}");
        let forts=w.administrative_opening.report_forts.iter().filter(|f|!f.id.is_empty() && f.active(&date)
            && f.coordinates.is_some_and(covered)).map(|f|f.id.clone()).collect();
        let mut columns=BTreeMap::<String,u64>::new();
        for (id,u) in &w.armies.units{
            if u.strength<100 || w.army_unavailable_for_land(id) || !w.military_counter_public(u) || !covered(u.point){continue;}
            let n=columns.entry(u.government.clone()).or_default();
            *n=n.saturating_add(u.strength/100);
        }
        Some(Self{land,forts,columns})
    }
    fn report(&self,prior:&Self)->String{
        let count=|s:&Self|s.columns.values().copied().fold(0u64,u64::saturating_add);
        format!("同幅公开部队约{}→{}百人，新增工事{}处，消失{}处",
            count(prior),count(self),self.forts.difference(&prior.forts).count(),prior.forts.difference(&self.forts).count())
    }
}

impl Phase{
    pub(super) fn crew(self)->[i64;4]{
        match self{
            Office=>[2,2,1,8],Instrument=>[1,2,1,8],Baseline|Traverse=>[1,1,1,6],
            Expose=>[1,2,2,3],Develop|Draw|Check=>[1,1,1,3],Interpret=>[1,1,2,4],
        }
    }
    pub(super) fn lots(self)->Vec<(&'static str,i64)>{
        match self{
            Office=>vec![("steel",8),("lumber",25),("glass",6),("industrial_chemicals",2)],
            Instrument=>vec![("steel",3),("glass",3),("copper",2),("lumber",1)],
            Baseline|Traverse=>vec![("paper",1),("lumber",2)],
            Expose=>vec![("glass",2)],Develop=>vec![("industrial_chemicals",1)],
            Draw|Check|Interpret=>vec![("paper",1)],
        }
    }
    pub(super) fn label(self)->&'static str{
        match self{
            Office=>"测图室与冲印间",Instrument=>"装载测图相机及相机架",Baseline=>"实测基线与地面标校一班",
            Traverse=>"横测与测绘员二级复核",Expose=>"连拍两幅，实飞返场交片",Develop=>"玻版显影",
            Draw=>"接合七列重叠幅并绘制水陆图",Check=>"独立地面站复核交图",Interpret=>"同幅两期航片判读",
        }
    }
}

impl Plates{
    fn valid(&self)->bool{
        self.land.iter().flatten().all(|r|*r<512)
            && self.land[0].iter().zip(self.land[1]).all(|(l,r)|(*l>>2)==(r&127))
            && self.columns.values().all(|n|*n>0)
    }
    fn sheet(&self,c:&Control)->String{
        let land=self.land[0].iter().zip(self.land[1]).map(|(a,b)|a.count_ones()+(b>>7).count_ones()).sum::<u32>();
        format!("{} · 两幅合图，250米格点，陆{} 水{}，基线{}米，独立站距{}米",
            c.station,land,99-land,c.distances[0]/1000,c.distances[3]/1000)
    }
}

// The initial retrofit and every third-flight overhaul are shared with
// visual patrols. No second trainer is minted when a camera is fitted.
pub(super) fn wear(log:&[Entry])->usize{
    log.iter().rev().take_while(|r|!matches!(r.job.mission,Mission::Overhaul))
        .filter(|r|r.flew() && !matches!(r.job.mission,Mission::Fighter(_)|Mission::Bomber(_)|Mission::Float(_)|Mission::Deck(_))).count()
}

fn strips(log:&[Entry])->impl DoubleEndedIterator<Item=(&Entry,Phase)>{
    log.iter().filter_map(|r|match r.job.mission{
        Mission::Survey(p,_)=>Some((r,p)),_=>None,
    })
}
fn sheets(log:&[Entry])->impl DoubleEndedIterator<Item=(&Entry,&Plates)>{
    log.iter().enumerate().filter_map(move |(i,r)|{
        if !matches!(r.job.mission,Mission::Survey(Check,_)){return None;}
        let (e,_)=strips(&log[..i]).rev().find(|(_,p)|*p==Expose)?;
        Some((r,e.plates.as_ref()?))
    })
}
fn next(log:&[Entry],day:i64,mapped:bool,read:bool)->Option<Phase>{
    let Some((last,p))=strips(log).next_back() else{return Some(Office);};
    if last.job.day>=day{return None;}
    Some(match p{
        Office=>Instrument,Instrument=>Baseline,Baseline=>Traverse,Traverse=>Expose,
        Expose=>if last.returned() && last.plates.is_some(){Develop}else{Expose},Develop=>Draw,Draw=>Check,
        Check|Interpret=>{
            let count=sheets(log).count();
            if p==Check && read && count>=2{return Some(Interpret);}
            if count>=2 && !mapped || day-last.job.day<if count<2{1}else{28}{return None;}
            Expose
        }
    })
}
fn eligible(w:&InitialWorld,o:&str,day:i64)->bool{
    crate::calendar::date_at_day(day-1).0>=1915 && w.technology_known_by(o,"triangulation_mapping",day-1)
        && w.technology_known_by(o,"military_aviation",day-1)
}

impl InitialWorld{
    pub(super) fn photo_jobs(&self,o:&str,day:i64,autonomous:bool)->Vec<Job>{
        let mut out=Vec::new();
        if !eligible(self,o,day){return out;}
        let known=self.technology_known_by(o,MAP,day-1);
        let read=self.technology_known_by(o,READ,day-1);
        for b in self.military_airfields(o,day){
            let log=self.armies.air.logs.get(&b.trainer).map(Vec::as_slice).unwrap_or_default();
            if log.iter().any(|r|!r.clear(self)){continue;}
            let Some(p)=next(log,day,known,read) else{continue;};
            if p==Expose && !self.air_dry(&b,day){continue;}
            if autonomous && (self.autonomous_research_paused(o) && !known ||
                known && self.declared_opponent(o).is_none() && p==Expose && sheets(log).count()>=3){continue;}
            let Some(c)=Control::measure(self,&b).filter(Control::tie) else{continue;};
            let job=|mission|Job{day,owner:o.into(),base:b.clone(),mission};
            if !battery::converted(log) || p==Office || p==Expose{
                if ![Expose,Develop,Draw,Check].into_iter().all(|task|{
                    let j=job(Mission::Survey(task,c.clone()));
                    self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j).is_some()
                }){continue;}
            }
            let j=if !battery::converted(log){job(Mission::Convert)}
                else if p==Expose && wear(log)>=3{job(Mission::Overhaul)}
                else{job(Mission::Survey(p,c))};
            if self.air_headcount(&b.pool,day,j.crew()){out.push(j);}
        }
        out
    }

    pub(in crate::formal_bootstrap) fn photo_study_record(&self,o:&str,day:i64,read:bool,live:bool)->bool{
        self.armies.air.logs.values().any(|log|{
            if log.first().is_none_or(|r|r.job.owner!=o){return false;}
            let n=log.partition_point(|r|r.job.day<=day);
            let valid=&log[..n];
            if live && valid.iter().any(|r|!r.clear(self)){return false;}
            let mut iter=sheets(valid).rev();
            let Some((new,_))=iter.next() else{return false;};
            let Some((old,_))=iter.next() else{return false;};
            // restore_research checks prerequisites against the incoming book;
            // the world's live research state is not installed at that point.
            new.job.day-old.job.day>=4 && (!live || !read || self.technology_known_by(o,MAP,day))
        })
    }

    pub(super) fn photo_rows(&self,o:&str)->Vec<(String,String)>{
        let mut rows=Vec::new();
        for log in self.armies.air.logs.values(){
            if log.first().is_none_or(|r|r.job.owner!=o) || log.iter().any(|r|!r.clear(self)){continue;}
            let mut entries=sheets(log).rev();
            let Some((r,plate))=entries.next() else{continue;};
            let Mission::Survey(Check,c)=&r.job.mission else{continue;};
            rows.push((String::new(),format!("第{}日交图 · {}",r.job.day,plate.sheet(c))));
            if self.technology_known_by(o,MAP,self.clock.current_day()){
                rows.push((String::new(),"横向沿跑道，纵向自左翼至右翼。■ 陆地，≈ 水域。".into()));
                for (a,b) in plate.land[0].iter().zip(plate.land[1]){
                    let bits=*a|((b>>7)<<9);
                    let line=(0..11).map(|i|if bits&(1<<i)!=0{'■'}else{'≈'}).collect::<String>();
                    rows.push((String::new(),line));
                }
            }
            if let Some((prior,other))=entries.next(){
                if strips(log).rev().any(|(e,p)|p==Interpret && e.job.day>r.job.day){
                    rows.push((String::new(),format!("第{}至{}日 · {}",prior.job.day,r.job.day,plate.report(other))));
                }
            }
        }
        rows
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn next_plate_minute(&self)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        self.armies.air.logs.values().filter_map(|log|{
            let e=log.last()?;
            let at=e.job.day*DAY+600;
            (matches!(e.job.mission,Mission::Survey(Expose,_)) && at>now).then_some(at)
        }).min()
    }
    pub(in crate::formal_bootstrap) fn take_air_plates(&mut self,minute:i64){
        if minute%DAY!=600{return;}
        let mut processed=Vec::new();
        for (key,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            let j=&r.job;
            let Mission::Survey(Expose,c)=&j.mission else{continue;};
            if minute!=j.day*DAY+600 || !r.flew() || r.plates.is_some() || r.stopped() || !r.clear(self)
                || self.jurisdiction_controller(j.base.d)!=Some(j.owner.as_str())
                || self.supply_controller(j.base.d)!=Some(j.owner.as_str())
                || self.administration().get(j.base.d).is_none_or(|d|d.contested){continue;}
            if let Some(plates)=Plates::sample(self,c,j.day){processed.push((key.clone(),plates));}
        }
        for (key,p) in processed{self.armies.air.logs.get_mut(&key).unwrap().last_mut().unwrap().plates=Some(p);}
    }
}

impl Entry{
    pub(super) fn valid_survey(&self,w:&InitialWorld,prior:&[Entry])->bool{
        let j=&self.job;
        if self.brief.as_ref().is_some_and(|brief|!matches!(j.mission,Mission::Survey(Interpret,_))
            || Brief::issue(prior).as_ref()!=Some(brief)){return false;}
        let Mission::Survey(p,c)=&j.mission else{return self.plates.is_none();};
        if !eligible(w,&j.owner,j.day) || !battery::converted(prior) || Control::measure(w,&j.base).as_ref()!=Some(c) || !c.tie()
            || next(prior,j.day,w.technology_known_by(&j.owner,MAP,j.day-1),
                w.technology_known_by(&j.owner,READ,j.day-1))!=Some(*p){return false;}
        if *p!=Expose{return self.plates.is_none();}
        w.air_dry(&j.base,j.day) && self.plates.as_ref().is_none_or(|s|
            w.clock.snapshot().total_minutes>=j.day*DAY+600 && s.valid()
            && Plates::sample(w,c,j.day).is_some_and(|other|other.land==s.land && other.forts==s.forts))
    }
}

impl Job{
    pub(super) fn qualified(&self,w:&InitialWorld)->bool{
        let recon=w.technology_known_by(&self.owner,RECON,self.day-1);
        match self.mission{
            Mission::Watch{..}=>recon,
            Mission::Maritime(ref p)=>p.qualified(w,self),
            Mission::Float(ref p)=>p.qualified(w,self),
            Mission::Deck(ref p)=>p.qualified(w,self),
            Mission::Battery(_)=>w.technology_known_by(&self.owner,battery::AA,self.day-1),
            Mission::Radar(_)=>w.technology_known_by(&self.owner,radar::RADAR,self.day-1),
            Mission::Board(ref t)=>t.eligible(w,self),
            Mission::Fighter(fighter::Task::Standby(ref p))=>p.valid(w,self)
                && w.technology_known_by(&self.owner,fighter::TOPIC,self.day-1),
            Mission::Fighter(fighter::Task::FitRadio|fighter::Task::Vector(_))=>self.guide_qualified(w),
            Mission::Fighter(_)=>w.technology_known_by(&self.owner,fighter::TOPIC,self.day-1),
            Mission::Bomber(ref t)=>t.qualified(w,self),
            Mission::RepairTrainer=>recon || eligible(w,&self.owner,self.day),
            Mission::Receiver=>recon && w.technology_known_by(&self.owner,support::SIGNAL,self.day-1),
            Mission::Support(ref q)=>q.qualifying(self,w),
            Mission::Survey(..)=>eligible(w,&self.owner,self.day),
            Mission::Convert|Mission::Overhaul=>recon || eligible(w,&self.owner,self.day),
        }
    }
}
impl InitialWorld{
    pub(super) fn photo_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(MAP) && !out.has(READ){return;}
        if let Some(p)=self.armies.air.orders.get(o){
            if let Mission::Survey(phase,_)=p.job.mission{
                let id=if phase==Interpret{READ}else{MAP};
                if out.has(id) && self.technology_known_by(o,id,p.job.day-1){
                    out.signed(id,p.job.day-1,&p.job.base.center,p.job.label());
                }
            }
        }
        for log in self.armies.air.logs.values(){
            if log.first().is_none_or(|r|r.job.owner!=o){continue;}
            for r in log{
                if !r.clear(self){break;}
                let j=&r.job;
                match j.mission{
                    Mission::Survey(Check,_) if out.has(MAP) && self.technology_known_by(o,MAP,j.day-1)=>
                        out.used(MAP,j.day,&j.base.center,1,"幅实测合图"),
                    Mission::Survey(Interpret,_) if out.has(READ)=>out.used(READ,j.day,&j.base.center,1,"次两期判读"),
                    _=>{}
                }
            }
        }
    }
}

// Only an issued interpretation can guide dispatch. The next roster cannot
// inspect plates, positions or events since the dated exposure.
#[derive(PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Brief{
    exposure:i64,
    growth:BTreeMap<String,u64>,
}
impl Brief{
    pub(super) fn issue(log:&[Entry])->Option<Self>{
        let mut pair=sheets(log).rev();
        let (a,recent)=pair.next()?;
        let (b,prior)=pair.next()?;
        if a.job.mission!=b.job.mission{return None;}
        let (shot,_)=strips(log).rev().find(|(_,p)|*p==Expose)?;
        if !shot.returned(){return None;}
        let growth=recent.columns.iter().filter_map(|(o,n)|{
            let gain=n.saturating_sub(prior.columns.get(o).copied().unwrap_or(0));
            (gain>0).then(||(o.clone(),gain))
        }).collect();
        Some(Self{exposure:shot.job.day,growth})
    }
}

impl InitialWorld{
    pub(super) fn prioritize_air_briefs(&self,o:&str,day:i64,jobs:&mut [Job]){
        let mut alerts=Vec::new();
        for log in self.armies.air.logs.values(){
            let Some(r)=log.iter().rev().find(|r|r.brief.is_some()) else{continue;};
            let Some(b)=&r.brief else{continue;};
            if r.job.owner!=o || !(1..=7).contains(&(day-r.job.day)) || day-b.exposure>11
                || !self.technology_known_by(o,READ,day-1) || log.iter().any(|e|e.job.day<=r.job.day && !e.clear(self)){continue;}
            let Mission::Survey(Interpret,c)=&r.job.mission else{continue;};
            let growth=b.growth.iter().filter(|(enemy,_)|self.at_war(o,enemy)).map(|(_,n)|*n).max().unwrap_or(0);
            if growth>0{alerts.push((deg(c.marks[0]),growth));}
        }
        if alerts.is_empty(){return;}
        // A 2.5 × 2 km sheet fits within 2 km of the first mark.
        // Require the entire sheet to lie inside the 5 km visual patrol.
        jobs.sort_by_key(|j|std::cmp::Reverse(match j.mission{
            Mission::Watch{point,..}=>alerts.iter().filter(|(p,_)|ground_distance_metres(*p,point)<=3000.)
                .map(|(_,n)|*n).max().unwrap_or(0),
            _=>0,
        }));
    }
}
