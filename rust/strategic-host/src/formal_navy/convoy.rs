//! One outward rendezvous per commissioned hull and per signed merchant leg.
//! The freighter keeps its timetable, fare, capacity and compulsory return.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY as DAY;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mission {
    pub(super) ticket:u64,
    edge:String,
    zone:String,
    starts:i64,
    ends:i64,
    slots:u32,
    pub(super) ordered:i64,
    rendezvous:i64,
    opponent:String,
    automatic:bool,
    assembling:bool,
    #[serde(default,skip_serializing_if="Option::is_none")]
    last_search:Option<i64>,
    #[serde(default)]
    follow:bool,
}

struct Sortie {
    mission:Mission,
    voyage:FleetVoyage,
    coal:u64,
}

impl InitialWorld {
    // Open-water positions interpolate on the unit sphere (no longitude
    // discontinuity at the date line). Both vessel types share the same
    // one-day port approach, even on services shorter than two days.
    pub(in crate::formal_bootstrap) fn merchant_zone(&self,ticket:u64,edge:&str,at:i64)->Option<&'static str>{
        let (start,end,_)=self.transport.convoy_leg(ticket,edge)?;
        if at<start || at>=end {return None;}
        let (from,to)=self.transport.merchant_endpoints(ticket,edge)?;
        let net=self.transport.network();
        let c=catalogue().ok()?;
        let point=|node:&str| {
            let route=c.routes.get(edge)?;
            [&route.from_port_id,&route.to_port_id].into_iter().filter_map(|port|c.ports.get(port))
                .find(|p|p.transport_node_id==node).and_then(|p|p.lon_lat).or_else(||net.node_coordinates(node))
        };
        let a=at-start;
        let b=end-at;
        if a.min(b)<=DAY {return self.nearest_sea_zone(edge,point(if a<=b{from}else{to})?);}
        let xyz=|[lon,lat]:[f64;2]|{
            let (s,c)=lat.to_radians().sin_cos();
            let (y,x)=lon.to_radians().sin_cos();
            [x*c,y*c,s]
        };
        let u=xyz(point(from)?);
        let v=xyz(point(to)?);
        let angle=(u[0]*v[0]+u[1]*v[1]+u[2]*v[2]).clamp(-1.,1.).acos();
        if angle<1e-8 {return self.nearest_sea_zone(edge,point(from)?);}
        let step=angle/(end-start) as f64;
        let [x,y,z]=[0usize,1,2].map(|i|u[i]*(b as f64*step).sin()+v[i]*(a as f64*step).sin());
        self.nearest_sea_zone(edge,[y.atan2(x).to_degrees(),z.atan2(x.hypot(y)).to_degrees()])
    }

    pub(super) fn follow_convoys(&mut self) {
        let now=self.transport.migration_clock();
        let changes:Vec<_>=self.navy.convoys.iter().filter_map(|(id,m)|{
            let f=&self.navy.fleets[id];
            if !m.follow || m.assembling || now<m.rendezvous || f.voyage.is_some() || f.escort_power()==0
                || !self.passage_open(&f.government,&m.edge)
                || !matches!(&f.station,NavalStation::Sea{route_id,zone} if route_id==&m.edge && zone==&m.zone)
            {return None;}
            let z=self.merchant_zone(m.ticket,&m.edge,now)?;
            (z!=m.zone).then(||(id.clone(),z))
        }).collect();
        for (id,z) in changes {
            self.navy.convoys.get_mut(&id).unwrap().zone=z.into();
            if let NavalStation::Sea{zone,..}=&mut self.navy.fleets.get_mut(&id).unwrap().station {*zone=z.into();}
        }
    }

    pub(super) fn record_convoy_service(&mut self) {
        let now=self.transport.migration_clock();
        for (id,m) in &self.navy.convoys {
            let f=&self.navy.fleets[id];
            if m.assembling || now<m.rendezvous || f.escort_power()==0
                || !self.live_merchant(m) || !self.domestic_merchant(&f.government,m.ticket)
                || self.merchant_zone(m.ticket,&m.edge,now)!=Some(m.zone.as_str())
                || !self.passage_open(&f.government,&m.edge)
                || !matches!(&f.station,NavalStation::Sea{route_id,zone} if route_id==&m.edge && zone==&m.zone)
            {continue;}
            if let Some(k)=id.strip_prefix("fleet:destroyer:").filter(|k|
                self.navy.destroyers.get(*k).is_some_and(|d|d.service.delivered.is_some() && self.panel_count(d.section)==2)) {
                self.navy.series_watch.entry(k.into()).or_insert_with(||(now/DAY,m.ticket,m.edge.clone()));
            }
            if let Some(d)=id.strip_prefix("fleet:destroyer:").and_then(|k|self.navy.destroyers.get_mut(k)) {
                d.service.escort=Some((now/DAY,m.ticket,m.edge.clone()));
            }
            if let Some((b,i))=self.serial_position(id) {
                self.navy.series.get_mut(b).unwrap().record(i,now/DAY,m.ticket,&m.edge);
            }
            if let Some(c)=id.strip_prefix("fleet:ocean-cruiser:").and_then(|k|self.navy.cruisers.get_mut(k)) {
                c.service.escort=Some((now/DAY,m.ticket,m.edge.clone()));
            }
        }
    }

    fn live_merchant(&self,m:&Mission)->bool {
        self.transport.convoy_leg(m.ticket,&m.edge)==Some((m.starts,m.ends,m.slots))
    }

    pub(in crate::formal_bootstrap) fn domestic_merchant(&self,owner:&str,ticket:u64)->bool {
        self.transport.plan(ticket).is_some_and(|p|[p.naval_origin(),p.route().to.as_str()].into_iter()
            .any(|node|self.administrative_opening.station_district(self.transport.network(),node)
                .and_then(|d|self.jurisdiction_controller(d))==Some(owner)))
    }

    fn convoy_options(&self,id:&str,automatic:bool)->Vec<Sortie> {
        let mut choices=Vec::new();
        let Some(f)=self.navy.fleets.get(id) else {return choices};
        let owner=&f.government;
        let Some(opponent)=self.declared_opponent(owner) else {return choices};
        let NavalStation::Port(port)=&f.station else {return choices};
        if !self.surface_escort(id) || self.navy.convoys.contains_key(id) || self.section_aboard(id)
            || f.voyage.is_some() || f.repairing || f.embarked_army.is_some() || f.blockade_target.is_some()
            || f.integrity_bp<3500 || f.readiness_bp<2000 || !self.naval_harbour_access(owner,port)
            || !self.public_works_authorized(owner,(!automatic).then_some(self.player.as_str()))
            || !self.technology_known_by(owner,"convoy_escort",self.clock.current_day())
        {return choices;}
        let Ok(c)=catalogue() else {return choices};
        let ordered=self.clock.snapshot().total_minutes;
        for r in c.routes.values().filter(|r|r.from_port_id==*port || r.to_port_id==*port) {
            if self.commissioned_cruiser(id) && !self.cruiser_lane(&r.id) {continue;}
            if !self.passage_open(owner,&r.id) {continue;}
            let Some(origin)=self.coastal_zone(port,&r.id) else {continue};
            let station=NavalStation::Sea{route_id:r.id.clone(),zone:origin.into()};
            let mut sail=None;
            for leg in self.transport.reserved_legs(&r.id).filter(|l|l.moving) {
                let ticket=leg.id;
                let Some((starts,ends,slots))=self.transport.convoy_leg(ticket,&r.id) else {continue};
                // Simulation assumption: one cargo slot per tonne of escort,
                // one extra full day for assembly before making the passage.
                if slots==0 || u64::from(slots)>f.ships.tonnage() || !self.domestic_merchant(owner,ticket)
                    || self.navy.convoys.values().any(|m|m.ticket==ticket) {continue;}
                let Some((voyage,return_coal))=sail.get_or_insert_with(|| {
                    let v=self.fleet_voyage(id,station.clone()).ok()?;
                    let back=self.fleet_voyage_from(id,&station,NavalStation::Port(port.clone())).ok()?;
                    if self.commissioned_cruiser(id) && v.route_ids.iter().chain(&back.route_ids)
                        .any(|e|!self.passage_open(owner,e)) {return None;}
                    if v.route_ids.iter().chain(&back.route_ids).any(|edge|!c.routes.contains_key(edge)){return None;}
                    Some((v,Self::voyage_coal(f,&back).ok()?))
                }).as_ref() else {break};
                let rendezvous=(voyage.arrival_day+1)*DAY;
                if rendezvous>=ends {continue;}
                let days=(ends-ordered).div_euclid(DAY)+2;
                let Some(coal)=(days as u64).checked_mul(f.daily_coal_milli()).and_then(|n|n.checked_add(*return_coal)) else {continue};
                if self.commissioned_cruiser(id) && coal>60*f.daily_coal_milli() {continue;}
                if !automatic && f.fuel_milli<coal {continue;}
                let Some(zone)=self.merchant_zone(ticket,&r.id,rendezvous) else {continue};
                let mut voyage=voyage.clone();
                voyage.destination=NavalStation::Sea{route_id:r.id.clone(),zone:zone.into()};
                choices.push(Sortie{voyage,coal,mission:Mission{
                    ticket,edge:r.id.clone(),zone:zone.into(),starts,ends,slots,ordered,rendezvous,
                    opponent:opponent.into(),automatic,assembling:true,last_search:None,follow:true}});
            }
        }
        choices.sort_by_key(|s|(std::cmp::Reverse(s.mission.slots),s.mission.ticket));
        choices
    }

    pub fn player_convoys(&self,id:&str)->Vec<(u64,String,u32,i64)> {
        if self.player_fleet_owner(id).is_err() {return Vec::new();}
        self.convoy_options(id,false).into_iter().map(|s|{
            let m=s.mission;
            (m.ticket,m.edge,m.slots,m.rendezvous/DAY)
        }).collect()
    }

    pub fn convoy_ticket(&self,id:&str)->Option<u64> {
        self.navy.convoys.get(id).map(|m|m.ticket)
    }
    pub(super) fn air_escort_edge(&self,id:&str,o:&str,day:i64)->Option<&str>{
        let m=self.navy.convoys.get(id)?;
        let f=self.navy.fleets.get(id)?;
        (f.government==o && m.follow && !m.assembling && m.rendezvous/DAY<=day && m.ends>day*DAY
            && self.live_merchant(m) && self.domestic_merchant(o,m.ticket)
            && self.naval_war(o,&m.opponent) && self.passage_open(o,&m.edge)).then_some(m.edge.as_str())
    }
    pub(super) fn recon_escort(&self,id:&str,o:&str,edge:&str,ticket:u64,at:i64)->bool{
        self.air_escort_edge(id,o,at/DAY)==Some(edge)
            && self.navy.convoys.get(id).is_some_and(|m|m.ticket==ticket && m.rendezvous<=at
                && self.navy.fleets.get(id).is_some_and(|f|f.voyage.is_none() && f.escort_power()>0
                    && matches!(&f.station,NavalStation::Sea{route_id,zone} if route_id==edge && zone==&m.zone)))
    }
    pub(super) fn air_escort_available(&self,id:&str,o:&str,edge:&str,ticket:u64,at:i64)->bool{
        self.air_escort_edge(id,o,at/DAY)==Some(edge)
            && self.navy.convoys.get(id).is_some_and(|m|m.ticket==ticket && m.rendezvous<=at
                && m.last_search!=Some(at/DAY))
    }

    pub(super) fn escort_on_station(&self,enemy:&str,ticket:u64,edge:&str,zone:&str)->Option<String> {
        let now=self.transport.migration_clock();
        self.navy.convoys.iter().find_map(|(id,m)|{
            let f=self.navy.fleets.get(id)?;
            (m.ticket==ticket && m.edge==edge && m.zone==zone && !m.assembling && now>=m.rendezvous
                && m.last_search!=Some(now/DAY) && self.live_merchant(m) && f.escort_power()>0
                && self.naval_war(enemy,&f.government) && self.domestic_merchant(&f.government,ticket)
                && matches!(&f.station,NavalStation::Sea{route_id,zone:z} if route_id==edge && z==zone))
                .then(||id.clone())
        })
    }

    pub(super) fn mark_escort_search(&mut self,id:&str,day:i64) {
        self.navy.convoys.get_mut(id).unwrap().last_search=Some(day);
    }

    pub fn order_player_convoy(&mut self,id:&str,ticket:u64,edge:&str)->io::Result<()> {
        self.player_fleet_owner(id)?;
        let sortie=self.convoy_options(id,false).into_iter().find(|s|s.mission.ticket==ticket && s.mission.edge==edge)
            .ok_or_else(||invalid("护航航次、燃煤或指挥权限已变化"))?;
        self.assemble_convoy(id,sortie)?;
        self.navy.ai_patrols.remove(id);
        self.refresh_naval_access()
    }

    pub(super) fn review_convoys(&mut self,ids:&[String])->io::Result<()> {
        let c=catalogue()?;
        for id in ids {
            if !self.surface_escort(id) {continue;}
            let f=&self.navy.fleets[id];
            let NavalStation::Port(port)=&f.station else {continue};
            let owner=f.government.clone();
            if self.player_directs(&owner) || self.license_research_stopped(&owner)
                || self.fiscal_standing(&owner).is_some_and(|s|s.under_pressure)
                || self.navy.ai_patrols.contains_key(id) || f.home_port_id!=*port {continue;}
            let Some(opponent)=self.declared_opponent(&owner).map(str::to_owned) else {continue};
            let Some(s)=self.convoy_options(id,true).into_iter().next() else {continue};
            if !self.funded_patrol_coaling(&owner,id,&c.ports[port],s.coal)? {continue;}
            let return_day=s.mission.ends/DAY+1;
            self.assemble_convoy(id,s)?;
            self.navy.ai_patrols.insert(id.clone(),AiNavalPatrol{opponent,return_day});
        }
        Ok(())
    }

    fn assemble_convoy(&mut self,id:&str,s:Sortie)->io::Result<()> {
        self.check_fleet_voyage_fuel(id,&s.voyage)?;
        let f=self.navy.fleets.get_mut(id).unwrap();
        if f.fuel_milli<s.coal {return Err(invalid("护航燃煤不足"));}
        f.fuel_milli-=f.daily_coal_milli();
        self.navy.convoys.insert(id.into(),s.mission);
        Ok(())
    }

    fn departure_after_muster(&self,id:&str,m:&Mission)->Option<FleetVoyage> {
        let f=self.navy.fleets.get(id)?;
        let owner=&f.government;
        let NavalStation::Port(port)=&f.station else {return None};
        if self.section_aboard(id) || f.repairing || f.voyage.is_some() || f.embarked_army.is_some() || f.blockade_target.is_some()
            || f.integrity_bp<3500 || f.readiness_bp<2000 || !self.naval_harbour_access(owner,port)
            || !self.public_works_authorized(owner,(!m.automatic).then_some(self.player.as_str()))
            || m.automatic && self.license_research_stopped(owner)
            || !self.naval_war(owner,&m.opponent) || !self.naval_segment_open(owner,&m.edge)
            || m.follow && !self.passage_open(owner,&m.edge)
            || !self.live_merchant(m) || !self.domestic_merchant(owner,m.ticket)
        {return None;}
        let voyage=self.fleet_voyage(id,NavalStation::Sea{route_id:m.edge.clone(),zone:m.zone.clone()}).ok()?;
        if voyage.arrival_day!=m.rendezvous/DAY || self.check_fleet_voyage_fuel(id,&voyage).is_err() {return None;}
        Some(voyage)
    }

    pub(super) fn dispatch_assembled_convoys(&mut self,day:i64) {
        let ids:Vec<_>=self.navy.convoys.iter().filter(|(_,m)|m.assembling && m.ordered/DAY<day)
            .map(|(id,_)|id.clone()).collect();
        for id in ids {
            if let Some(v)=self.departure_after_muster(&id,&self.navy.convoys[&id]) {
                self.navy.fleets.get_mut(&id).unwrap().voyage=Some(v);
                self.navy.convoys.get_mut(&id).unwrap().assembling=false;
            } else {
                self.navy.convoys.remove(&id);
                self.navy.ai_patrols.remove(&id);
            }
        }
    }

    pub(super) fn retire_convoys(&mut self) {
        let retired:Vec<_>=self.navy.convoys.iter().filter(|(_,m)|!self.live_merchant(m))
            .map(|(id,_)|id.clone()).collect();
        for id in retired {
            self.navy.convoys.remove(&id);
            if let Some(order)=self.navy.ai_patrols.get_mut(&id) {order.return_day=self.clock.current_day();}
        }
    }

    pub(super) fn convoy_cover(&self,exposure:&BTreeMap<String,BTreeSet<String>>)
        ->Vec<(u64,String,i64,i64,i64)> {
        let now=self.transport.migration_clock();
        self.navy.convoys.iter().filter_map(|(id,m)|{
            let f=self.navy.fleets.get(id)?;
            let owner=&f.government;
            if m.assembling || now<m.rendezvous || !self.live_merchant(m) || f.escort_power()==0
                || !self.domestic_merchant(owner,m.ticket)
                || !exposure.get(owner).is_some_and(|edges|edges.contains(&m.edge))
                || self.sea_control(owner,&m.zone)!=SeaControl::EnemyControl
                || !matches!(&f.station,NavalStation::Sea{route_id,zone} if route_id==&m.edge && zone==&m.zone)
                || !self.navy.fleets.values().any(|enemy|enemy.blockade_target.as_ref()==Some(owner)
                    && self.naval_war(owner,&enemy.government) && enemy.effective_power()>0
                    && matches!(&enemy.station,NavalStation::Sea{zone,..} if zone==&m.zone))
            {return None;}
            Some((m.ticket,m.edge.clone(),m.starts,m.ends,now))
        }).collect()
    }

    pub(super) fn validate_convoys(&self)->io::Result<()> {
        let mut tickets=BTreeSet::new();
        let now=self.clock.snapshot().total_minutes;
        for (id,m) in &self.navy.convoys {
            let f=self.navy.fleets.get(id).ok_or_else(||invalid("缺失护航舰"))?;
            let sea=NavalStation::Sea{route_id:m.edge.clone(),zone:m.zone.clone()};
            if !self.surface_escort(id) || self.section_aboard(id) || !tickets.insert(m.ticket)
                || self.commissioned_cruiser(id) && !self.cruiser_lane(&m.edge)
                || m.ticket==0 || m.slots==0 || u64::from(m.slots)>f.ships.tonnage()
                || !(0..=now).contains(&m.ordered) || m.starts<0 || m.starts>m.ordered
                || m.rendezvous/DAY<m.ordered/DAY+2 || m.rendezvous%DAY!=0 || m.rendezvous>=m.ends
                || m.last_search.is_some_and(|d|m.assembling || d<m.rendezvous/DAY || d>now/DAY)
                || !self.technology_known_by(&f.government,"convoy_escort",m.ordered/DAY)
                || f.repairing || f.embarked_army.is_some() || f.blockade_target.is_some()
                || !catalogue()?.routes.get(&m.edge).is_some_and(|r|r.sea_zones.contains(&m.zone))
                || !self.live_merchant(m) && now<m.ends
                || self.political_organization(&m.opponent).is_none() || m.opponent==f.government
                || !match (&f.voyage,m.assembling) {
                    (None,true)=>matches!(&f.station,NavalStation::Port(p) if catalogue()?.routes.get(&m.edge)
                        .is_some_and(|r|r.from_port_id==*p || r.to_port_id==*p)) && now/DAY<=m.ordered/DAY+1,
                    (Some(v),false)=>v.destination==sea && v.departure_day==m.ordered/DAY+1 && v.arrival_day==m.rendezvous/DAY,
                    (None,false)=>f.station==sea && now>=m.rendezvous,
                    _=>false,
                }
            {return Err(invalid("护航舰、订舱、集结日期或航段不符"));}
        }
        Ok(())
    }
}
