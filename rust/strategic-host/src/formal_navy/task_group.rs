// Both ships pay for the ordinary naval passage. A route order to a sea
// station travels half the route, so only its wet midpoint can be used.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY as DAY;
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Screen{
    pub(in crate::formal_bootstrap) escort:String,pub(in crate::formal_bootstrap) edge:String,pub(in crate::formal_bootstrap) point:[f64;2],
    pub(in crate::formal_bootstrap) outward:u8,pub(in crate::formal_bootstrap) homeward:u8,
    port:String,zone:String,hulls:[u16;2],
}
impl Screen{
    fn station(&self)->NavalStation{NavalStation::Sea{route_id:self.edge.clone(),zone:self.zone.clone()}}
    pub(in crate::formal_bootstrap) fn days(&self)->i64{i64::from(self.outward)+i64::from(self.homeward)+2}
    pub(in crate::formal_bootstrap) fn launch(&self,day:i64)->i64{(day+i64::from(self.outward))*DAY+600}
    fn origin(&self)->NavalStation{NavalStation::Port(self.port.clone())}
    fn destroyer_clear(&self,w:&InitialWorld)->bool{
        self.escort.strip_prefix("fleet:destroyer:").is_some_and(|k|!w.ledger.disputed(k)
            && ["steel","coal","machinery"].iter().all(|g|!w.ledger.disputed(&format!("{k}:{g}"))))
    }
    pub(in crate::formal_bootstrap) fn record(&self,w:&InitialWorld,cv:&str,o:&str,day:i64)->bool{
        let Some(k)=self.escort.strip_prefix("fleet:destroyer:") else{return false;};
        let Some(seg)=w.transport.network().segment(&self.edge) else{return false;};
        let Some(home)=catalogue().ok().and_then(|c|c.ports.get(&self.port)) else{return false;};
        // fleet_origin_node starts the return from route.to, with a half
        // segment already owed. A crossing back to route.from adds one leg.
        let minutes=u64::from(seg.profile.travel_minutes);
        let half=minutes/2;
        let back=if home.transport_node_id==seg.to{half}else if home.transport_node_id==seg.from{half+minutes}else{return false;};
        w.carrier_home(cv,o,day)==Some(self.port.as_str()) && w.commissioned_destroyer(&self.escort)
            && w.navy.destroyers.get(k).and_then(|q|q.service.delivered).is_some_and(|d|d<day)
            && w.navy.fleets.get(&self.escort).is_some_and(|f|f.government==o && f.home_port_id==self.port)
            && w.capital_lane(&self.edge) && w.carrier_fix(&self.edge)==Some(self.point)
            && w.nearest_sea_zone(&self.edge,self.point)==Some(self.zone.as_str())
            && self.hulls.iter().all(|n|(7000..=10000).contains(n))
            && half.div_ceil(1440).max(1)==u64::from(self.outward)
            && back.div_ceil(1440).max(1)==u64::from(self.homeward)
            && self.days()<=59 && [0,15,30].into_iter().all(|dt|w.water_surface(self.point,self.launch(day)+dt)<=2)
    }
    pub(in crate::formal_bootstrap) fn together(&self,w:&InitialWorld,cv:&str,o:&str)->bool{
        w.carrier_paid(cv) && self.destroyer_clear(w) && w.deck_access(o,&self.edge)
            && [cv,self.escort.as_str()].into_iter().all(|id|{
                w.navy.fleets.get(id).is_some_and(|f|f.government==o && f.station==self.station()
                    && f.voyage.is_none() && f.integrity_bp>=7000 && f.readiness_bp>=2000 && !f.repairing
                    && f.embarked_army.is_none() && f.blockade_target.is_none() && !w.navy.convoys.contains_key(id)
                    && f.fuel_milli>=(u64::from(self.homeward)+1)*f.daily_coal_milli())
            })
    }
    fn original_visit(&self,w:&InitialWorld,id:&str,day:i64)->bool{
        w.navy.positions.get(id).is_some_and(|p|p.departure==day && p.arrived.is_some()
            && p.arrival==day+i64::from(self.outward) && p.port==self.port
            && p.edge==self.edge && p.zone==self.zone && p.point==self.point)
    }
    pub(in crate::formal_bootstrap) fn status(&self,w:&InitialWorld,cv:&str,o:&str,day:i64)->Option<[u16;2]>{
        (self.original_visit(w,cv,day) && self.original_visit(w,&self.escort,day)
            && self.together(w,cv,o)).then(||[w.navy.fleets[cv].integrity_bp,w.navy.fleets[&self.escort].integrity_bp])
    }
    pub(in crate::formal_bootstrap) fn target(&self,w:&InitialWorld,o:&str,id:&str)->bool{
        w.navy.fleets.get(id).is_some_and(|f|w.naval_war(o,&f.government) && f.station==self.station()
            && f.voyage.is_none() && !w.navy.convoys.contains_key(id) && f.effective_power()>0)
    }
    fn voyage(&self,w:&InitialWorld,id:&str,o:&str,day:i64)->Option<FleetVoyage>{
        let f=w.navy.fleets.get(id)?;
        if f.government!=o || f.station!=self.origin() || f.home_port_id!=self.port
            || f.readiness_bp<2000 || f.integrity_bp<7000 || f.voyage.is_some() || f.repairing
            || f.embarked_army.is_some() || f.blockade_target.is_some() || w.navy.convoys.contains_key(id)
            || w.navy.ai_patrols.contains_key(id) || w.section_aboard(id) || w.deck_locked(id)
            || w.navy.shipyards.values().any(|s|!s.completed && s.fleet==id){return None;}
        let mut v=w.fleet_voyage(id,self.station()).ok()?;
        let back=w.fleet_voyage_from(id,&v.destination,self.origin()).ok()?;
        if v.route_ids!=[self.edge.clone()] || back.route_ids!=[self.edge.clone()]
            || v.arrival_day-v.departure_day!=i64::from(self.outward)
            || back.arrival_day-back.departure_day!=i64::from(self.homeward)
            // Standing retreat orders already fire below five days of coal.
            || f.fuel_milli<InitialWorld::voyage_coal(f,&v).ok()?.checked_add(
                InitialWorld::voyage_coal(f,&back).ok()?.max(5*f.daily_coal_milli()))?
            || !w.deck_access(o,&self.edge) || w.check_fleet_voyage_fuel(id,&v).is_err(){return None;}
        v.departure_day=day;
        v.arrival_day=day+i64::from(self.outward);
        Some(v)
    }
    pub(in crate::formal_bootstrap) fn orders(&self,w:&InitialWorld,cv:&str,o:&str,day:i64)->Option<[FleetVoyage;2]>{
        w.declared_opponent(o)?;
        self.preview(w,cv,o,day)
    }
    fn preview(&self,w:&InitialWorld,cv:&str,o:&str,day:i64)->Option<[FleetVoyage;2]>{
        if !self.record(w,cv,o,day) || !w.carrier_at_home(cv,o) || !self.destroyer_clear(w)
            || !w.diplomatic_actor(o)
            || w.player_directs(o) && !w.player_commands_government(o)
            || self.hulls!=[w.navy.fleets.get(cv)?.integrity_bp,w.navy.fleets.get(&self.escort)?.integrity_bp]{return None;}
        Some([self.voyage(w,cv,o,day)?,self.voyage(w,&self.escort,o,day)?])
    }
    pub(in crate::formal_bootstrap) fn return_orders(&self,w:&mut InitialWorld,o:&str,cv:&str,day:i64){
        for id in [cv,self.escort.as_str()]{
            if !self.original_visit(w,id,day){continue;}
            let Some(f)=w.navy.fleets.get(id) else{continue;};
            if f.voyage.is_none() && f.station==self.station() && f.government==o
                && !w.navy.convoys.contains_key(id) && f.blockade_target.is_none()
                && w.deck_access(o,&self.edge) && w.naval_harbour_access(o,&self.port){
                if let Ok(v)=w.fleet_voyage(id,self.origin()){
                    if v.route_ids.iter().all(|e|w.deck_access(o,e)) && w.check_fleet_voyage_fuel(id,&v).is_ok(){
                        w.navy.positions.remove(id);
                        w.navy.fleets.get_mut(id).unwrap().voyage=Some(v);
                    }
                }
            }
        }
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn screen_options(&self,cv:&str,o:&str,day:i64,study:bool)->Vec<Screen>{
        let mut out=Vec::new();
        let Some(port)=self.carrier_home(cv,o,day) else{return out;};
        let Ok(c)=catalogue() else{return out;};
        if !study && self.declared_opponent(o).is_none() || !self.carrier_at_home(cv,o){return out;}
        for (id,f) in &self.navy.fleets{
            if f.government!=o || f.voyage.is_some() || f.home_port_id!=port
                || !self.commissioned_destroyer(id) || self.navy.convoys.contains_key(id){continue;}
            for r in c.routes.values().filter(|r|r.from_port_id==port || r.to_port_id==port){
                if !self.capital_lane(&r.id) || !self.deck_access(o,&r.id){continue;}
                let Some(point)=self.carrier_fix(&r.id) else{continue;};
                let Some(zone)=self.nearest_sea_zone(&r.id,point) else{continue;};
                let station=NavalStation::Sea{route_id:r.id.clone(),zone:zone.into()};
                let Ok(a)=self.fleet_voyage(cv,station.clone()) else{continue;};
                let Ok(b)=self.fleet_voyage_from(cv,&station,NavalStation::Port(port.into())) else{continue;};
                let (Ok(outward),Ok(homeward))=(u8::try_from(a.arrival_day-a.departure_day),u8::try_from(b.arrival_day-b.departure_day)) else{continue;};
                let q=Screen{escort:id.clone(),port:port.into(),zone:zone.into(),edge:r.id.clone(),point,outward,homeward,
                    hulls:[self.navy.fleets[cv].integrity_bp,f.integrity_bp]};
                if q.preview(self,cv,o,day).is_some(){out.push(q);}
            }
        }
        out
    }
    pub(in crate::formal_bootstrap) fn launch_group(&mut self,cv:&str,q:&Screen,[v,s]:[FleetVoyage;2]){
        // Orders for both hulls were checked before the single air payment.
        // Nothing after that payment performs a fallible second booking.
        self.new_station_pass(cv,&v);
        self.new_station_pass(&q.escort,&s);
        self.navy.fleets.get_mut(cv).unwrap().voyage=Some(v);
        self.navy.fleets.get_mut(&q.escort).unwrap().voyage=Some(s);
    }
}

// One live observation reference per newly dispatched combat ship. No
// legacy station, convoy, diversion or failed port arrival creates one.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct StationPass{
    pub(in crate::formal_bootstrap) ship:String,edge:String,zone:String,point:[f64;2],port:String,
    departure:i64,arrival:i64,bunkers:u64,daily:u64,arrived:Option<u64>,
}
impl StationPass{
    fn new(w:&InitialWorld,id:&str,v:&FleetVoyage)->Option<Self>{
        let NavalStation::Sea{route_id,zone}=&v.destination else{return None;};
        let f=w.navy.fleets.get(id)?;
        let NavalStation::Port(port)=&f.station else{return None;};
        if crate::calendar::date_at_day(v.departure_day).0<1942 || (f.ships.combat_power()==0 && !w.commissioned_carrier(id))
            || w.serial_escort(id) || w.navy.convoys.contains_key(id) || v.route_ids.len()!=1 || v.route_ids[0]!=*route_id
            || !w.deck_access(&f.government,route_id) || !w.capital_lane(route_id){return None;}
        let p=Self{ship:id.into(),edge:route_id.clone(),point:w.carrier_fix(route_id)?,zone:zone.clone(),port:port.clone(),
            departure:v.departure_day,arrival:v.arrival_day,bunkers:f.fuel_milli,daily:f.daily_coal_milli(),arrived:None};
        p.shape(w).then_some(p)
    }
    fn shape(&self,w:&InitialWorld)->bool{
        let Some(seg)=w.transport.network().segment(&self.edge) else{return false;};
        let Some(route)=catalogue().ok().and_then(|c|c.routes.get(&self.edge)) else{return false;};
        let days=(u64::from(seg.profile.travel_minutes)/2).div_ceil(1440).max(1);
        self.departure>=0 && self.departure.checked_add(days as i64)==Some(self.arrival)
            && (route.from_port_id==self.port || route.to_port_id==self.port)
            && w.carrier_fix(&self.edge)==Some(self.point) && w.nearest_sea_zone(&self.edge,self.point)==Some(self.zone.as_str())
            && self.daily>0 && self.daily.checked_mul(days+1).is_some_and(|n|n<=self.bunkers)
            && self.arrived.is_none_or(|b|b>0 && self.bunkers.checked_sub(b).is_some_and(|spent|
                spent==days*self.daily || spent==(days+1)*self.daily))
    }
    fn present(&self,w:&InitialWorld,day:i64)->bool{
        let Some(f)=w.navy.fleets.get(&self.ship) else{return false;};
        let destination=NavalStation::Sea{route_id:self.edge.clone(),zone:self.zone.clone()};
        if self.departure>day || f.fuel_milli<self.daily || f.integrity_bp==0 || w.navy.convoys.contains_key(&self.ship){return false;}
        if let Some(b)=self.arrived{
            self.arrival<=day && f.voyage.is_none() && f.station==destination && f.fuel_milli<=b
        }else{
            day<self.arrival && matches!(&f.station,NavalStation::Port(p) if *p==self.port)
                && f.voyage.as_ref().is_some_and(|v|v.departure_day==self.departure && v.arrival_day==self.arrival
                    && v.destination==destination && v.route_ids==[self.edge.clone()])
        }
    }
    pub(in crate::formal_bootstrap) fn matches(&self,w:&InitialWorld,s:&Screen,day:i64)->bool{
        self.arrived.is_some() && self.arrival<=day && s.edge==self.edge && s.point==self.point && s.zone==self.zone
            && self.shape(w)
    }
}
impl InitialWorld{
    pub(super) fn new_station_pass(&mut self,id:&str,v:&FleetVoyage){
        self.navy.positions.remove(id);
        if let Some(p)=StationPass::new(self,id,v){self.navy.positions.insert(id.into(),p);}
    }
    pub(super) fn arrive_station_passes(&mut self,day:i64){
        let mut positions=std::mem::take(&mut self.navy.positions);
        positions.retain(|id,p|{
            let Some(f)=self.navy.fleets.get(id) else{return false;};
            if !self.deck_access(&f.government,&p.edge){return false;}
            if p.arrival==day && p.arrived.is_none(){
                p.arrived=Some(f.fuel_milli);
                if !p.shape(self){return false;}
            }
            p.present(self,day)
        });
        self.navy.positions=positions;
    }
    pub(super) fn valid_station_passes(&self)->bool{
        self.navy.positions.iter().all(|(id,p)|id==&p.ship && p.shape(self) && p.present(self,self.clock.current_day()))
    }
    pub(in crate::formal_bootstrap) fn observed_warships<'a>(&'a self,s:&'a Screen,o:&'a str)->impl Iterator<Item=&'a StationPass>+'a{
        self.navy.positions.values().filter(move|p|p.arrived.is_some() && p.point==s.point && s.target(self,o,&p.ship))
    }
}
