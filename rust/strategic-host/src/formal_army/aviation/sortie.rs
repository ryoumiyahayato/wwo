use super::*;
use crate::l0_seasons::{wet_road_month,crop_day,Shock};

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sight{
    enemy:String,owner:String,point:[f64;2],hundreds:u64,
    seen:i64,delivered:i64,handed:bool,
}

pub(super) fn dry(p:[f64;2],day:i64)->bool{
    !wet_road_month(p,day-1) && crop_day(day-1,p).shock!=Shock::Flood
}
pub(super) fn range(b:&AirBase,p:[f64;2])->Option<i64>{
    let from=b.strip[0].map(|v|f64::from(v)/1_000_000.);
    let n=ground_distance_metres(from,p);
    (n.is_finite() && n<=30_000.).then_some((n/1000.).ceil().max(1.) as i64)
}
impl Job {
    // The field pays at midnight for the new day's roster. Time at target,
    // return and hand delivery are distinct, even on short local circuits.
    fn times(&self)->Option<(i64,i64)>{
        let (_,_,_,km)=self.target()?;
        let seen=self.wheels()?[0]+((km+14)/15)*15;
        if matches!(self.mission,Mission::Board(_)){return Some((seen,self.wheels()?[1]+5));}
        // Include up to 1.5 km from the recruiting desk to the recipient.
        let courier=((km+3)/2)*15;
        Some((seen,seen+15+((km+14)/15)*15+courier))
    }
}
impl Entry{
    pub(super) fn handed_report(&self)->bool{self.sight.as_ref().is_some_and(|s|s.handed)}
    fn current_sight(&self,w:&InitialWorld,o:&str)->Option<&Sight>{
        let s=self.sight.as_ref()?;
        let now=w.clock.snapshot().total_minutes;
        if !s.handed || self.job.owner!=o || now<s.delivered || now>=s.seen+DAY || !self.clear(w)
            || !w.at_war(o,&s.owner){return None;}
        Some(s)
    }
    pub(super) fn report(&self,w:&InitialWorld,o:&str)->Option<String>{
        let s=self.current_sight(w,o)?;
        let (army,station,_,_)=self.job.target()?;
        let recipients=self.patches.iter().cloned().collect::<Vec<_>>().join("、");
        let station=if !recipients.is_empty(){&recipients}else if matches!(self.job.mission,Mission::Support(_)){army}else{station};
        Some(format!("{}附近 · 第{}日 {:02}:{:02} 目视敌军调动，至少{}百人，返场递交 {:02}:{:02}，观察后24小时失效",
            station,self.job.day,s.seen%DAY/60,s.seen%60,s.hundreds,s.delivered%DAY/60,s.delivered%60))
    }
    pub(super) fn valid_sight(&self,w:&InitialWorld,now:i64)->bool{
        let Some((army,station,point,km))=self.job.target() else{return self.sight.is_none();};
        w.armies.units.contains_key(army) && (matches!(self.job.mission,Mission::Support(_)|Mission::Board(_)) || w.place_coordinates(station)==Some(point))
            && range(&self.job.base,point)==Some(km) && dry(point,self.job.day) && w.air_dry(&self.job.base,self.job.day)
            && self.sight.as_ref().is_none_or(|s|s.enemy!=army && s.owner!=self.job.owner && !s.owner.is_empty()
                && w.armies.units.contains_key(&s.enemy) && s.hundreds>0 && s.seen<=now && (!s.handed || s.delivered<=now)
                && (-180. ..=180.).contains(&s.point[0]) && (-90. ..=90.).contains(&s.point[1])
                && ground_distance_metres(point,s.point)<=5000. && self.job.times()==Some((s.seen,s.delivered)))
    }
}
impl InitialWorld{
    pub(super) fn patrol_recipient(&self,id:&str,o:&str)->bool{
        let Some(a)=self.armies.units.get(id) else{return false;};
        a.government==o && a.strength>0 && self.home_commands_army(a) && self.army_supplied_by_home(a)
            && !self.army_unavailable_for_land(id) && !self.military_refuses_orders(id)
            && a.supply==ArmySupply::Connected && self.army_directive(id).posture!=ArmyPosture::Guerrilla
    }
    // A march order alone is not evidence of movement. Record only armies
    // which actually changed position at this day's strategic movement.
    pub(in crate::formal_bootstrap::army) fn mark_air_march(&mut self,id:&str,from:[f64;2]){
        let today=self.clock.current_day();
        if self.armies.air.logs.values().any(|v|v.last().is_some_and(|r|r.job.day==today && r.job.times().is_some()))
            && self.armies.units.get(id).is_some_and(|u|u.strength>=100 && self.military_counter_public(u)
                && ground_distance_metres(from,u.point)>=500.){
            self.armies.air.marches.insert(id.into(),from);
        }
    }
    pub(in crate::formal_bootstrap) fn observe_air_patrols(&mut self,minute:i64){
        self.receive_support(minute);
        self.patch_alerts(minute);
        self.move_watch_aircraft(minute);
        self.sweep_airfields(minute);
        self.engage_air_posts(minute);
        self.encounter_fighters(minute);
        self.receive_deck_aircraft(minute);
        self.deck_reports(minute);
        self.strike_posts(minute);
        self.take_air_plates(minute);
        if self.armies.air.marches.is_empty(){return;}
        let mut hits=Vec::new();
        let mut delivered_reports=Vec::new();
        for (trainer,v) in &self.armies.air.logs{
            let Some(r)=v.last() else{continue;};
            let Some((seen,delivered))=r.job.times() else{continue;};
            if minute!=seen && minute!=delivered || !r.clear(self){continue;}
            let Some((army,_,target,_))=r.job.target() else{continue;};
            let point=&target;
            let o=&r.job.owner;
            if self.jurisdiction_controller(r.job.base.d)!=Some(o.as_str()) || self.supply_controller(r.job.base.d)!=Some(o.as_str())
                || self.administration().get(r.job.base.d).is_none_or(|d|d.contested){continue;}
            if minute==delivered{
                if matches!(r.job.mission,Mission::Board(_)){
                    let lines=self.live_patches(&r.job);
                    if r.returned() && !r.stopped() && r.sight.is_some() && lines.len()>=2 && v.iter().all(|e|e.clear(self)){
                        delivered_reports.push((trainer.clone(),lines));
                    }
                    continue;
                }
                let position=if matches!(r.job.mission,Mission::Support(_)){
                    self.armies.units.get(army).is_some_and(|a|a.point==*point && self.deployed_district(a)==Some(r.job.base.d))
                }else{self.armies.units.get(army).is_some_and(|a|self.supply_controller(a.district)==Some(o.as_str()))};
                if r.returned() && position && r.sight.is_some() && self.patrol_recipient(army,o)
                    && ground_distance_metres(*point,self.armies.units[army].point)<=1500.
                    && self.administrative_opening.land_segment(*point,self.armies.units[army].point).unwrap_or(false){
                    delivered_reports.push((trainer.clone(),BTreeSet::new()));
                }
                continue;
            }
            if !r.flew() || r.sight.is_some() || r.stopped(){continue;}
            let Some((id,a))=self.armies.air.marches.iter().filter_map(|(id,from)|{
                let a=self.armies.units.get(id)?;
                (a.strength>=100 && self.at_war(o,&a.government) && self.military_counter_public(a)
                    && !self.army_unavailable_for_land(id) && self.home_commands_army(a)
                    && ground_distance_metres(*from,a.point)>=500. && ground_distance_metres(*point,a.point)<=5000.
                    && dry(a.point,r.job.day)).then_some((id,a))
            }).max_by_key(|(_,a)|a.strength) else{continue;};
            hits.push((trainer.clone(),Sight{enemy:id.clone(),owner:a.government.clone(),point:a.point,
                hundreds:a.strength/100,seen,delivered,handed:false}));
        }
        for (id,s) in hits{
            self.armies.air.logs.get_mut(&id).unwrap().last_mut().unwrap().sight=Some(s);
        }
        for (id,patches) in delivered_reports{
            let r=self.armies.air.logs.get_mut(&id).unwrap().last_mut().unwrap();
            r.patches=patches;
            r.sight.as_mut().unwrap().handed=true;
        }
    }
    pub(in crate::formal_bootstrap::army) fn air_notice(&self,id:&str)->u64{
        if self.armies.air.logs.is_empty(){return 0;}
        let Some(a)=self.armies.units.get(id) else{return 0;};
        if !self.patrol_recipient(id,&a.government){return 0;}
        self.armies.air.logs.values().filter_map(|v|{
            let r=v.iter().rev().find(|r|r.sight.is_some())?;
            let s=r.current_sight(self,&a.government)?;
            let (army,station,point,_)=r.job.target()?;
            let e=self.armies.units.get(&s.enemy)?;
            let addressed=if matches!(r.job.mission,Mission::Board(_)){
                r.patches.contains(id) && self.live_patches(&r.job).contains(id) && ground_distance_metres(a.point,s.point)<=5000.
            }else{army==id && station==a.recruiting_place.as_str()};
            if !addressed || !self.armies.contact.values().any(|c|
                c.defender.as_ref().is_some_and(|d|c.attacker.id==id && d.id==s.enemy || d.id==id && c.attacker.id==s.enemy))
                || e.point!=s.point || e.government!=s.owner || !self.military_counter_public(e)
                || ground_distance_metres(a.point,point)>5000. || self.supply_controller(r.job.base.d)!=Some(a.government.as_str()){
                return None;
            }
            let hours=(self.clock.snapshot().total_minutes-s.delivered)/60;
            Some((hours as u64).min(4)*6)
        }).max().unwrap_or(0)
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn next_air_watch_minute(&self)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        self.armies.air.logs.values().filter_map(|v|v.last()?.job.times())
            .flat_map(|(a,b)|[a,b]).chain(self.armies.air.logs.values().filter_map(|v|v.last()?.wheels()).flatten())
            .chain(self.armies.air.logs.values().filter_map(|v|v.last()?.patch_time()))
            .chain(self.armies.air.logs.values().filter_map(|v|v.last()?.strike_minute()))
            .chain(self.armies.air.logs.values().filter_map(|v|v.last()?.signal_at()))
            .chain(self.armies.air.logs.values().filter_map(|v|v.last()?.float_times()).flatten())
            .chain(self.armies.air.logs.values().filter_map(|v|v.last()?.transfer_time()).flat_map(|m|[m,m+60]))
            .chain(self.next_plate_minute()).chain(self.next_request_event()).chain(self.next_flak_minute())
            .chain(self.next_fighter_minute()).chain(self.next_radar_minute()).filter(|&t|t>now).min()
    }
}

#[derive(Clone,Copy,Serialize,Deserialize,PartialEq,Eq)]
pub(super) enum Leg{Booked,Grounded,Flying,Returned,Interrupted}

impl Job{
    pub(super) fn wheels(&self)->Option<[i64;2]>{
        let at=self.day*DAY;
        match self.mission{
            Mission::Watch{km,..}=>Some([at+540,at+555+30*((km+14)/15)]),
            Mission::Board(circuit::Work::Relay(_))=>Some([at+540,at+585]),
            Mission::Fighter(ref t)=>t.wheels(self.day),
            Mission::Bomber(ref t)=>t.wheels(self.day),
            Mission::Maritime(ref p)=>Some(p.wheels()),
            Mission::Float(ref p)=>p.wheels(self.day),
            Mission::Deck(ref p)=>p.wheels(self.day),
            Mission::Support(ref q)=>{
                let up=q.takeoff(self.day);
                Some([up,up+15+30*((q.target().3+14)/15)])
            }
            Mission::Survey(survey::Phase::Expose,_)=>Some([at+585,at+615]),
            _=>None
        }
    }
}
impl Entry{
    pub(super) fn flew(&self)->bool{
        self.wheels().is_some() && !matches!(self.leg,Some(Leg::Booked|Leg::Grounded))
    }
    pub(super) fn returned(&self)->bool{
        self.flew() && matches!(self.leg,None|Some(Leg::Returned))
    }
    pub(super) fn valid_leg(&self,now:i64)->bool{
        let Some([start,end])=self.wheels() else{return self.leg.is_none();};
        if self.sight.as_ref().is_some_and(|s|s.handed) && !self.returned(){return false;}
        if !self.flew() && (self.sight.is_some() || self.plates.is_some()){return false;}
        match self.leg{
            None=>matches!(self.job.mission,Mission::Watch{..}),
            Some(Leg::Booked)=>now<start,
            Some(Leg::Grounded)=>now>=start,
            Some(Leg::Flying)=>now>=start && now<end,
            Some(Leg::Returned|Leg::Interrupted)=>now>=end,
        }
    }
}
impl InitialWorld{
    fn move_watch_aircraft(&mut self,minute:i64){
        let mut changed=Vec::new();
        for (key,log) in &self.armies.air.logs{
            let Some(r)=log.last() else{continue;};
            let j=&r.job;
            let Some([from,to])=r.wheels() else{continue;};
            if minute!=from && minute!=to{continue;}
            let d=j.workplace().d;
            let ok=log.iter().all(|e|e.clear(self)) && if j.group().is_some(){r.group_live(self)}else{
                self.jurisdiction_controller(d)==Some(j.owner.as_str()) && self.supply_controller(d)==Some(j.owner.as_str())
                    && self.administration().get(d).is_some_and(|a|!a.contested) && j.field_open(self)
            };
            let leg=if minute==from && r.leg==Some(Leg::Booked){
                let wanted=match &j.mission{
                    Mission::Support(_)=>r.assigned(minute) && self.support_ready(r),
                    Mission::Board(_)=>self.live_patches(j).len()>=2 && self.declared_opponent(&j.owner).is_some(),
                    Mission::Fighter(_) if j.network()=>r.patched && r.net_live(self),
                    Mission::Fighter(_)=>j.fighter_launch(self),
                    Mission::Bomber(_)=>r.bomber_launch(self),
                    Mission::Maritime(p)=>p.watch.live(self,&j.owner),
                    Mission::Float(p)=>p.launch(self,&j.owner),
                    Mission::Deck(p)=>r.stand_down.is_none() && p.live(self,&j.owner),
                    Mission::Watch{army,..}=>self.patrol_recipient(army,&j.owner) && self.declared_opponent(&j.owner).is_some(),
                    _=>true,
                };
                if ok && wanted{Leg::Flying}else{Leg::Grounded}
            }else if minute==to && r.leg==Some(Leg::Flying){
                if ok || r.loaded{Leg::Returned}else{Leg::Interrupted}
            }else{continue;};
            changed.push((key.clone(),leg,(leg==Leg::Flying).then(||r.inspection(self)).flatten()));
        }
        for (key,leg,inspection) in changed{
            let r=self.armies.air.logs.get_mut(&key).unwrap().last_mut().unwrap();
            r.leg=Some(leg);
            if let Some(p)=inspection{r.sign_inspection(p);}
            if leg==Leg::Interrupted{r.plates=None;r.sight=None;}
        }
    }
}
