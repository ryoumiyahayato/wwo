// Only published shipping services have a course. Polyline vertices are
// never new routing nodes. Each water operation has its own QWG check.
use super::*;
use crate::transport::map_data::distance_km;
type Point=[f64;2];
#[path="air_search.rs"]
mod air_search;
pub(in crate::formal_bootstrap) use air_search::SeaWatch;
#[path="surface_fix.rs"]
mod surface_fix;
pub(in crate::formal_bootstrap) use surface_fix::{FleetFix,WaterReport};

struct Course{
    way:Vec<(u64,Point)>,
    length:u64,
}

impl Course{
    fn load(w:&InitialWorld,edge:&str,node:&str)->Option<Self>{
        let net=w.transport.network();
        let seg=net.segment(edge)?;
        if seg.prototype_only || seg.mode!=TransportMode::Shipping || !seg.bidirectional
            || node!=seg.from && node!=seg.to{return None;}
        let track=net.map_geometry().ok()?.tracks.get(&seg.id)?;
        let mut v=track.globe_points().collect::<Vec<_>>();
        if node==seg.to{v.reverse();}
        let mut way=vec![(0,v.first().copied()?)];
        let mut length=0u64;
        for pair in v.windows(2){
            let m=(distance_km(pair[0],pair[1])*1000.).round() as u64;
            if m==0{return None;}
            length=length.checked_add(m)?;
            way.push((length,pair[1]));
        }
        (length>=4000).then_some(Self{way,length})
    }
    fn at(&self,m:u64)->Option<Point>{
        if m>self.length{return None;}
        let i=self.way.partition_point(|p|p.0<m);
        let (b,q)=*self.way.get(i)?;
        if b==m{return Some(q);}
        let (a,p)=self.way[i-1];
        let f=(m-a) as f64/(b-a) as f64;
        // This is the exact short straight segment used by QWG.
        let x=p[0]+((q[0]-p[0]+180.).rem_euclid(360.)-180.)*f;
        Some([(x+180.).rem_euclid(360.)-180.,p[1]+(q[1]-p[1])*f])
    }
    fn clear(&self,w:&InitialWorld,start:u64,end:u64)->Option<bool>{
        let mut p=self.at(start)?;
        for (_,q) in self.way.iter().filter(|(m,_)|start<*m && *m<end){
            if !w.administrative_opening.crossing_water(p,*q).ok()?{return Some(false);}
            p=*q;
        }
        w.administrative_opening.crossing_water(p,self.at(end)?).ok()
    }
}

// A shore record may be on dry land. Use the first wet point of the same
// route within 3 km of the official pier, never a later disconnected bay.
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Approach{
    pub(super) node:String,
    pub(super) total:u64,
    first:u64,
    station:u64,
    pub(super) point:[i32;2],
}
impl Approach{
    pub(super) fn site(w:&InitialWorld,edge:&str,port:&str)->Option<Self>{
        let c=catalogue().ok()?;
        let r=c.routes.get(edge)?;
        if port!=r.from_port_id && port!=r.to_port_id{return None;}
        let p=c.ports.get(port)?;
        let node=&p.transport_node_id;
        let path=Course::load(w,edge,node)?;
        let pier=p.lon_lat.or_else(||w.transport.network().node_coordinates(node))?;
        let mut first=0;
        loop{
            if first>3000{return None;}
            let point=path.at(first)?;
            if w.administrative_opening.crossing_water(point,point).ok()?{
                if distance_km(pier,point)>3.{return None;}
                break;
            }
            first+=100;
        }
        let mut end=first;
        while end+500<=18_000.min(path.length/2) && path.clear(w,end,end+500)?{end+=500;}
        if end<first+2000{return None;}
        // Keep room on both sides for a time-quantized merchant fix.
        let station=end-500;
        Some(Self{node:node.clone(),total:path.length,first,station,point:path.at(station)?.map(|v|(v*1e6).round() as i32)})
    }
    pub(super) fn berth(&self,w:&InitialWorld,edge:&str)->Option<Point>{
        Course::load(w,edge,&self.node)?.at(self.first)
    }
    pub(super) fn travel(&self)->i64{
        // Coastal approach: game speed 12 km/h.
        (self.station-self.first).div_ceil(200) as i64
    }
    pub(super) fn along(&self,w:&InitialWorld,edge:&str,minutes:i64)->Option<Point>{
        if minutes>=self.travel(){return Some(self.point.map(|v|f64::from(v)/1e6));}
        Course::load(w,edge,&self.node)?.at(self.first+minutes.max(0) as u64*200)
    }
    pub(super) fn merchant(&self,w:&InitialWorld,ticket:u64,edge:&str)->Option<Pass>{
        let (a,b,_)=w.transport.convoy_leg(ticket,edge)?;
        let (from,to)=w.transport.merchant_endpoints(ticket,edge)?;
        let duration=b.checked_sub(a)?;
        if duration<=0 || from!=self.node && to!=self.node{return None;}
        let offset=((u128::from(self.station)*duration as u128+u128::from(self.total/2))/u128::from(self.total)) as i64;
        let minute=if from==self.node{a+offset}else{b-offset};
        if !w.transport.coastal_contact_at(ticket,edge,&self.node,minute){return None;}
        let pass=Pass{ticket,start:a,end:b,minute,outward:from==self.node};
        self.valid_pass(&pass).then_some(pass)
    }
    pub(super) fn valid_pass(&self,p:&Pass)->bool{
        if p.ticket==0 || p.start<0 || p.start>=p.minute || p.minute>=p.end{return false;}
        let elapsed=if p.outward{p.minute-p.start}else{p.end-p.minute};
        let span=p.end-p.start;
        let offset=((u128::from(self.station)*span as u128+u128::from(self.total/2))/u128::from(self.total)) as i64;
        let m=(u128::from(self.total)*elapsed as u128/span as u128) as u64;
        elapsed==offset && elapsed<=DAY && m.abs_diff(self.station)<=500
    }
}
#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pass{
    pub(super) ticket:u64,pub(super) start:i64,pub(super) end:i64,pub(super) minute:i64,outward:bool,
}

// A repeatable game model, not observations. Six-hour weather cells move
// eastward. A wet month or winter at high latitudes raises exposure.
pub(super) fn sea_state([x,y]:Point,at:i64)->u8{
    let day=at/DAY;
    let month=crate::calendar::date_at_day(day).1;
    let winter=if y>=0.{matches!(month,11|12|1|2)}else{(5..=8).contains(&month)};
    let lat=((y+90.)/3.).floor() as i64;
    let lon=((x+180.).rem_euclid(360.)/3.).floor() as i64;
    let front=(lon-at/360+3*lat).rem_euclid(12);
    let swell=match front{0=>3,1|11=>2,2..=5=>1,_=>0};
    swell+u8::from(winter && y.abs()>=40.)+u8::from(crate::l0_seasons::wet_road_month([x,y],day.saturating_sub(1).max(0)))
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Wake{
    route:Approach,
    off:i64,
    through:i64,
    underway:i64,
    met:Option<Pass>,
    #[serde(default)]
    early:bool,
}

impl Wake{
    fn new(route:Approach,off:i64)->Self{
        Self{route,off,through:off,underway:0,met:None,early:false}
    }
    pub(super) fn posted(&self)->bool{self.underway==self.route.travel()}
    // Search ends at the original day boundary even if delayed. A blocked
    // approach must return only over the part that was actually travelled.
    fn last(&self)->i64{(self.off/DAY+1)*DAY}
    fn appointment(&self,w:&InitialWorld,o:&str,edge:&str,after:i64)->Option<Pass>{
        if self.met.is_some() || after>=self.last(){return None;}
        let earliest=self.through+self.route.travel()-self.underway;
        w.transport.reserved_legs(edge).filter(|l|l.moving && l.ends>after.max(earliest-1)
            && l.starts<self.last()).filter_map(|l|{
            let p=self.route.merchant(w,l.id,edge)?;
            (p.minute>after && p.minute>=earliest && p.minute<self.last()
                && w.hostile_sailing(o,p.ticket)).then_some(p)
        }).min_by_key(|p|(p.minute,p.ticket))
    }
    pub(super) fn valid(&self,w:&InitialWorld,key:&str,p:&Patrol,port:&str)->bool{
        let now=w.clock.snapshot().total_minutes;
        let lead=if self.early{5}else{0};
        self.off>=0 && self.off/DAY==p.departed && self.off<=now && self.through==now
            && Approach::site(w,&p.edge,port).as_ref()==Some(&self.route)
            && self.off+self.route.travel()<self.last()
            && (0..=self.route.travel()).contains(&self.underway) && self.underway<=now-self.off
            && (!self.early || self.met.is_some())
            && self.met.as_ref().is_none_or(|t|self.route.valid_pass(t) && t.minute-lead<=now
                && t.minute-lead>=self.off+self.route.travel() && t.minute<self.last() && (self.posted() || p.returning)
                && (!self.early || w.paid_air_signal(key,&p.edge,t.ticket,t.minute-lead)))
    }
    pub(super) fn contact(&self)->Option<u64>{self.met.as_ref().map(|p|p.ticket)}
    pub(super) fn back(&self)->bool{self.underway==0}
}

impl InitialWorld{
    pub(super) fn watch_option(&self,owner:&str,port:&str,edge:&str,auto:bool)->Option<Option<Wake>>{
        let now=self.clock.snapshot().total_minutes;
        // Commanders see their own current trade, not the timetable of a
        // prospective enemy. Only the event scheduler inspects other legs.
        if auto && !self.transport.reserved_legs(edge).any(|l|l.moving
            && self.transport.convoy_leg(l.id,edge).is_some() && self.transport.plan(l.id)
                .and_then(|p|self.administrative_opening.station_district(self.transport.network(),p.naval_origin()))
                .and_then(|d|self.jurisdiction_controller(d))==Some(owner))
        {return None;}
        if let Some(route)=Approach::site(self,edge,port){
            let wake=Wake::new(route,now);
            if now+wake.route.travel()>=wake.last(){return None;}
            return Some(Some(wake));
        }
        // No reliable coastal geometry. Preserve the original daily task
        // without adding any coordinate to airborne or surface contacts.
        Some(None)
    }
    pub(in crate::formal_bootstrap) fn next_coastal_minute(&self)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        self.navy.submarines.iter().filter_map(|(key,b)|{
            let p=b.patrol.as_ref()?;
            let wake=p.wake.as_ref()?;
            let (o,port)=self.boat_owner(key).ok()?;
            if !self.passage_open(o,&p.edge) || !self.naval_harbour_access(o,port){return None;}
            if p.returning{return (wake.underway>0).then_some(now+wake.underway);}
            if !wake.posted(){return Some(now+wake.route.travel()-wake.underway);}
            wake.appointment(self,o,&p.edge,now).map(|p|p.minute)
        }).min()
    }
    pub(in crate::formal_bootstrap) fn advance_coastal_clock(&mut self,at:i64){
        if self.transport.migration_clock()!=at{return;}
        let mut shifts=Vec::new();
        for (key,b) in &self.navy.submarines{
            let Some(p)=&b.patrol else{continue;};
            let Some(wake)=&p.wake else{continue;};
            if at<=wake.through{continue;}
            let Ok((o,port))=self.boat_owner(key) else{continue;};
            let access=self.passage_open(o,&p.edge) && self.naval_harbour_access(o,port);
            let elapsed=if access{at-wake.through}else{0};
            let underway=if p.returning{(wake.underway-elapsed).max(0)}else{(wake.underway+elapsed).min(wake.route.travel())};
            let hit=if access && !p.returning && underway==wake.route.travel() && b.fuel>=2*BURN
                && self.public_works_authorized(o,(!p.automatic).then_some(self.player.as_str()))
                && (!p.automatic || !self.license_research_stopped(o)){
                wake.appointment(self,o,&p.edge,at-1).filter(|v|v.minute==at)
            }else{None};
            shifts.push((key.clone(),underway,hit));
        }
        if shifts.iter().any(|(_,_,hit)|hit.is_some()){self.follow_convoys();}
        for (key,underway,hit) in shifts{
            let b=self.navy.submarines.get_mut(&key).unwrap();
            let p=b.patrol.as_mut().unwrap();
            let wake=p.wake.as_mut().unwrap();
            wake.through=at;
            wake.underway=underway;
            let Some(pass)=hit else{continue;};
            let edge=p.edge.clone();
            let zone=p.zone.clone();
            let ticket=pass.ticket;
            let node=wake.route.node.clone();
            let Some((o,_))=self.boat_owner(&key).ok() else{continue;};
            let owner=o.to_owned();
            // Earlier contacts at this minute may already have turned the
            // ship. Never spend a second patrol against the now-closed leg.
            if !self.transport.coastal_contact_at(ticket,&edge,&node,at){continue;}
            self.navy.submarines.get_mut(&key).unwrap().patrol.as_mut().unwrap().wake.as_mut().unwrap().met=Some(pass);
            if self.screen_submarine(&owner,ticket,&edge,&zone,at/DAY){continue;}
            if self.transport.intercept_coastal_merchant(ticket,&edge,&node){
                self.navy.submarines.get_mut(&key).unwrap().last_interception=Some((at/DAY,ticket));
                self.retire_convoys();
            }
        }
    }

    pub fn coastal_fix(&self,key:&str)->Option<([f64;2],u8,Option<(i64,u64)>)>{
        let (o,_)=self.boat_owner(key).ok()?;
        if !self.player_commands_government(o){return None;}
        let p=self.navy.submarines.get(key)?.patrol.as_ref()?;
        let wake=p.wake.as_ref()?;
        let point=wake.route.along(self,&p.edge,wake.underway)?;
        Some((point,sea_state(point,wake.through),wake.met.as_ref().map(|p|(p.minute-if wake.early{5}else{0},p.ticket))))
    }
}

impl InitialWorld{
    // Shared geography and simulated surface state only. A service must
    // check its own access, moorage, machinery and crews at both ends.
    pub(in crate::formal_bootstrap) fn water_surface(&self,point:[f64;2],minute:i64)->u8{sea_state(point,minute)}
    pub(in crate::formal_bootstrap::navy) fn carrier_fix(&self,edge:&str)->Option<[f64;2]>{
        let c=Course::load(self,edge,&self.transport.network().segment(edge)?.from)?;
        let m=c.length/2;
        let point=c.at(m)?;
        if m<90_000 || [c.at(0)?,c.at(c.length)?].into_iter().any(|p|distance_km(point,p)<90.)
            || !c.clear(self,m-5000,m+5000)?{return None;}
        Some(point)
    }
    pub(in crate::formal_bootstrap) fn deck_circuit(&self,port:&str,edge:&str)->Option<[[f64;2];2]>{
        let site=Approach::site(self,edge,port)?;
        let c=Course::load(self,edge,&site.node)?;
        let a=site.berth(self,edge)?;
        let mut m=(site.first+5000).min(site.station);
        while m>=site.first+1000{
            let b=c.at(m)?;
            if distance_km(a,b)>=1. && self.administrative_opening.crossing_water(a,b).ok()?{return Some([a,b]);}
            m-=250;
        }
        None
    }
    pub(in crate::formal_bootstrap) fn water_strip(&self,port:&str,edge:&str,minute:i64)->Option<([f64;2],[f64;2],u8)>{
        if minute<0{return None;}
        let site=Approach::site(self,edge,port)?;
        let course=Course::load(self,edge,&site.node)?;
        let a=site.berth(self,edge)?;
        let mut end=site.first+1000;
        while end<=site.station{
            let b=course.at(end)?;
            if distance_km(a,b)>=1. && self.administrative_opening.crossing_water(a,b).ok()?{
                return Some((a,b,sea_state(a,minute).max(sea_state(b,minute))));
            }
            end+=250;
        }
        None
    }
}
