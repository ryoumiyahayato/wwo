// A signed standby reserves one converted trainer. The request goes to
// that base only. The type of support and the aircraft are fixed at issue.
use super::*;

pub(super) const SIGNAL:&str="air_ground_radio";

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(super) enum Service{Visual,Close}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Call{
    pub(super) army:String,
    station:String,
    point:[f64;2],
    threat:String,
    km:i64,
    service:Service,
    pub(super) radio:bool,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt{
    sent:i64,
    arrived:i64,
    trainer:String,
    service:Service,
}

impl Call{
    fn times(&self,day:i64)->[i64;3]{
        // Field messenger must reach the front before bringing the request
        // back. The return report always uses a separate paid ground runner.
        let sent=day*DAY+420;
        let arrival=sent+if self.radio{5}else{(self.km*60+7)/8};
        [sent,arrival,arrival+15]
    }
    pub(super) fn label(&self)->String{
        let [_,at,up]=self.times(0);
        format!("{}前沿目视待命 · {} · 07:00 请求，{:02}:{:02} 收令，{:02}:{:02} 起飞 · 单程{}公里",
            self.army,if self.radio{"野战台与机场接收台各一班"}else{"信使往返"},at/60,at%60,up/60,up%60,self.km)
    }
    pub(super) fn qualifying(&self,j:&Job,w:&InitialWorld)->bool{
        w.technology_known_by(&j.owner,RECON,j.day-1)
            && (!self.radio || w.technology_known_by(&j.owner,SIGNAL,j.day-1))
            && w.armies.units.contains_key(&self.army) && w.armies.units.contains_key(&self.threat)
            && self.threat!=self.army && w.place_coordinates(&self.station).is_some_and(|p|ground_distance_metres(p,self.point)>1500.)
            && (-180. ..=180.).contains(&self.point[0]) && (-90. ..=90.).contains(&self.point[1])
            && sortie::range(&j.base,self.point)==Some(self.km) && self.km>=2
            && w.administrative_opening.land_segment(j.base.strip[0].map(|x|f64::from(x)/1_000_000.),self.point).unwrap_or(false)
            && w.air_dry(&j.base,j.day) && sortie::dry(self.point,j.day)
    }
    pub(super) fn takeoff(&self,day:i64)->i64{self.times(day)[2]}
    pub(super) fn target(&self)->(&str,&str,[f64;2],i64){(&self.army,&self.station,self.point,self.km)}
}

impl Job{
    pub(super) fn target(&self)->Option<(&str,&str,[f64;2],i64)>{
        match &self.mission{
            Mission::Watch{army,station,point,km}=>Some((army,station,*point,*km)),
            Mission::Support(q)=>Some(q.target()),
            Mission::Board(t)=>t.target(),
            _=>None,
        }
    }
}
impl Entry{
    // Accept the addressed service once, at the booked take-off. No
    // receipt can launch a second airframe or substitute another service.
    pub(super) fn assigned(&self,t:i64)->bool{
        let Mission::Support(q)=&self.job.mission else{return true;};
        let [sent,arrived,start]=q.times(self.job.day);
        t==start && self.leg==Some(sortie::Leg::Booked) && self.request.as_ref().is_some_and(|r|
            r.sent==sent && r.arrived==arrived && r.trainer==self.job.base.trainer && r.service==q.service)
    }
    pub(super) fn valid_request(&self,log:&[Entry],now:i64)->bool{
        let j=&self.job;
        if j.front_call().is_some(){
            let start=j.day*DAY+420;
            return (!self.sent || now>=start) && (self.sent || self.request.is_none())
                && (!self.flew() || self.request.is_some()) && self.request.as_ref().is_none_or(|r|now>=start+5
                    && r.sent==start && r.arrived==start+5 && r.service==Service::Close && r.trainer==j.base.trainer);
        }
        let Mission::Support(q)=&j.mission else{return self.request.is_none() && !self.sent;};
        if q.radio && !equipped(log){return false;}
        let [sent,arrived,_]=q.times(j.day);
        self.leg.is_some() && (!self.sent || now>=sent) && (self.sent || self.request.is_none())
            && (!self.flew() || self.request.is_some())
            && self.request.as_ref().is_none_or(|r|now>=arrived && r.sent==sent && r.arrived==arrived
                && r.service==q.service && r.trainer==j.base.trainer)
    }
    pub(super) fn request_status(&self)->&'static str{
        if self.job.front_call().is_some(){return if self.request.is_some(){" · 近支请求已收"}else{" · 尚无近支请求"};}
        match &self.job.mission{
            Mission::Support(_) if self.request.is_some()=>" · 请求已交接",
            Mission::Support(_)=>" · 请求未交接",
            _=>"",
        }
    }
}
pub(super) fn equipped(log:&[Entry])->bool{
    log.iter().any(|r|matches!(r.job.mission,Mission::Receiver))
}

impl InitialWorld{
    fn support_position(&self,o:&str,id:&str,point:[f64;2],d:AdminId)->bool{
        let Some(a)=self.armies.units.get(id) else{return false;};
        self.patrol_recipient(id,o) && !self.armies.engaged(id) && a.destination.is_none()
            && a.point==point && self.deployed_district(a)==Some(d) && self.supply_controller(d)==Some(o)
            && self.jurisdiction_controller(d)==Some(o) && self.administration().get(d).is_some_and(|v|!v.contested)
            && self.validate_concession_entry(o,point).is_ok()
    }
    fn support_threat(&self,o:&str,point:[f64;2],id:&str)->bool{
        self.armies.units.get(id).is_some_and(|a|a.strength>=100 && self.at_war(o,&a.government)
            && self.military_counter_public(a) && !self.army_unavailable_for_land(id)
            && self.home_commands_army(a) && ground_distance_metres(a.point,point)<=15_000.)
    }
    pub(super) fn support_jobs(&self,o:&str,day:i64,study:bool)->Vec<Job>{
        let mut out=Vec::new();
        if self.declared_opponent(o).is_none() || !self.technology_known_by(o,RECON,day-1){return out;}
        let known=self.technology_known_by(o,SIGNAL,day-1);
        for b in self.military_airfields(o,day){
            let Some(log)=self.armies.air.logs.get(&b.trainer) else{continue;};
            if !battery::converted(log) || log.iter().any(|r|!r.clear(self)) || !self.air_dry(&b,day){continue;}
            let origin=b.strip[0].map(|x|f64::from(x)/1_000_000.);
            for (id,a) in &self.armies.units{
                if a.government!=o || !self.support_position(o,id,a.point,b.d)
                    || self.player_directs(o)!=self.player_commands_army(id)
                    || !self.player_directs(o) && self.armies.directives.contains_key(id)
                    || self.place_coordinates(&a.recruiting_place).is_none_or(|p|ground_distance_metres(p,a.point)<=1500.)
                    || !sortie::dry(a.point,day) || !self.administrative_opening.land_segment(origin,a.point).unwrap_or(false){continue;}
                let Some(km)=sortie::range(&b,a.point).filter(|k|*k>=2) else{continue;};
                let Some(enemy)=self.armies.units.keys().find(|e|self.support_threat(o,a.point,e)) else{continue;};
                let job=|mission|Job{day,owner:o.into(),base:b.clone(),mission};
                let ready=|j:&Job|self.air_headcount(&b.pool,day,j.crew()) && self.air_watch_quote(j.clone()).is_some();
                for radio in [true,false]{
                    if study && !radio || radio && (!(study || known) || !self.support_set_ready(id,o,day)){continue;}
                    let q=Call{army:id.clone(),station:a.recruiting_place.clone(),point:a.point,threat:enemy.clone(),
                        km,radio,service:Service::Visual};
                    let task=job(Mission::Support(q));
                    if !ready(&task){continue;}
                    let j=if survey::wear(log)>=3{
                        if study{continue;}
                        job(Mission::Overhaul)
                    }else if radio && !equipped(log){job(Mission::Receiver)}else{task};
                    if ready(&j) && !out.contains(&j){out.push(j);}
                }
            }
        }
        out
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn support_study(&self,o:&str)->bool{
        let day=self.clock.current_day()+1;
        crate::calendar::date_at_day(day-1).0>=1941 && self.technology_known_by(o,"field_radio",day-1)
            && (!self.support_jobs(o,day,true).is_empty()
                || self.support_record(o,day-1) && self.air_course(o,day,trials::Course::Link))
    }
    pub(in crate::formal_bootstrap) fn support_record(&self,o:&str,day:i64)->bool{
        self.radio_record(o,SIGNAL,day) && self.armies.air.logs.values().any(|log|
            log.iter().any(|r|r.job.owner==o && r.job.day<=day && matches!(r.job.mission,Mission::Convert)))
    }
    pub(in crate::formal_bootstrap::army) fn air_set_days(&self,id:&str,o:&str)->Vec<i64>{
        let mut days=self.armies.air.logs.values().flatten().filter_map(|e|{
            if let Some((p,_))=e.job.front_call(){return (p.ally==id && e.job.owner==o).then_some(e.job.day);}
            let Mission::Support(q)=&e.job.mission else{return None;};
            (q.radio && q.army==id && e.job.owner==o).then_some(e.job.day)
        }).collect::<Vec<_>>();
        days.sort_unstable();
        days
    }
    pub(super) fn next_request_event(&self)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        self.armies.air.logs.values().filter_map(|l|{
            let j=&l.last()?.job;
            if j.front_call().is_some(){return [j.day*DAY+420,j.day*DAY+425].into_iter().find(|&t|t>now);}
            let Mission::Support(q)=&j.mission else{return None;};
            let [start,arrival,_]=q.times(j.day);
            [start,arrival].into_iter().find(|&t|t>now)
        }).min()
    }
    pub(super) fn support_ready(&self,r:&Entry)->bool{
        let j=&r.job;
        let Mission::Support(q)=&j.mission else{return true;};
        self.support_position(&j.owner,&q.army,q.point,j.base.d)
            && self.support_threat(&j.owner,q.point,&q.threat)
            && (!q.radio || self.support_set_paid(&q.army,&j.owner,j.day))
            && self.air_dry(&j.base,j.day) && sortie::dry(q.point,j.day)
            && j.day==self.clock.current_day() && r.clear(self) && self.ledger.has_payment_batch(&j.batch())
    }
    pub(super) fn receive_support(&mut self,t:i64){
        let mut updates=Vec::new();
        for (serial,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            if r.job.front_call().is_some(){
                let sent=r.job.day*DAY+420;
                let arrived=sent+5;
                if (t==sent || t==arrived) && r.leg==Some(sortie::Leg::Booked) && r.request.is_none()
                    && r.close_live(self) && log.iter().all(|e|e.clear(self)){
                    if t==sent{updates.push((serial.clone(),None));}
                    else if r.sent{updates.push((serial.clone(),Some(Receipt{sent,arrived,trainer:serial.clone(),service:Service::Close})));}
                }
                continue;
            }
            let Mission::Support(q)=&r.job.mission else{continue;};
            let [sent,arrived,_]=q.times(r.job.day);
            if (t!=sent && t!=arrived) || r.leg!=Some(sortie::Leg::Booked) || r.request.is_some()
                || !self.support_ready(r) || log.iter().any(|e|!e.clear(self)){continue;}
            if t==sent{updates.push((serial.clone(),None));}
            else if r.sent{
                updates.push((serial.clone(),Some(Receipt{sent,arrived,trainer:serial.clone(),service:q.service})));
            }
        }
        for (serial,receipt) in updates{
            let r=self.armies.air.logs.get_mut(&serial).unwrap().last_mut().unwrap();
            r.sent=true;
            r.request=receipt;
        }
    }
}

impl InitialWorld{
    pub(super) fn support_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(SIGNAL){return;}
        if let Some(p)=self.armies.air.orders.get(o){
            if matches!(p.job.mission,Mission::Receiver) || matches!(&p.job.mission,Mission::Support(q) if q.radio){
                out.signed(SIGNAL,p.job.day-1,&p.job.base.center,p.job.label());
            }
        }
        for log in self.armies.air.logs.values(){
            for r in log{
                let j=&r.job;
                if j.owner!=o || !r.clear(self){break;}
                match &j.mission{
                    Mission::Receiver=>out.installed(SIGNAL,j.day,&j.base.center,j.label()),
                    Mission::Support(q) if q.radio && r.request.is_some() && self.support_set_record(&q.army,o,j.day)=>
                        out.used(SIGNAL,j.day,&j.base.center,1,"次前沿请求实收"),
                    _=>{}
                }
            }
        }
    }
}
