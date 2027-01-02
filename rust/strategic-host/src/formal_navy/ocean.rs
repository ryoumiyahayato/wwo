//! A new deep-sea boat has two slips' displacement, radio, additional
//! machine sets and a larger tank. Old coastal contracts never acquire it.
use super::*;
#[path="ocean_boost.rs"]
mod boost;

pub(super) const DEEP:[(&str,i64);3]=[("steel",700_000),("machinery",18_000),("copper",8_000)];
pub(super) const DEEP_TANK:i64=48_000;
const DAILY:i64=1000;
pub(super) fn deep_slip()->ShipComposition {ShipComposition{escorts:2,..Default::default()}}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sailing {
    edge:String,
    from:String,
    to:String,
    minutes:i64,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Expedition {
    outward:Vec<Sailing>,
    homeward:Vec<Sailing>,
    departed:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    searched:Option<i64>,
    days_sailed:i64,
    departure_fuel:i64,
    #[serde(default)]
    boost:bool,
    automatic:bool,
}

fn duration(legs:&[Sailing])->i64 {
    legs.iter().fold(0i64,|sum,l|sum.saturating_add(l.minutes)).saturating_add(DAY-1)/DAY
}

impl Expedition {
    fn outbound(&self)->i64 {self.leg_days(&self.outward)}
    fn total(&self)->i64 {self.outbound()+self.leg_days(&self.homeward)}
    pub(super) fn edge(&self)->&str {&self.outward.last().unwrap().edge}
}

impl Boat {
    pub(super) fn tank(&self)->i64 {if self.ocean {DEEP_TANK}else{TANK}}
    pub(super) fn daily(&self)->i64 {if self.ocean {DAILY}else{BURN}}
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::navy) fn ocean_demand(&self,owner:&str,port:Option<&str>)->bool {
        let Ok(c)=catalogue() else{return false};
        let ports:BTreeSet<&str>=self.navy.fleets.values().filter(|f|f.government==owner).filter_map(|f|{
            let NavalStation::Port(p)=&f.station else{return None};
            (port.is_none_or(|id|id==p) && f.voyage.is_none() && !f.repairing && f.embarked_army.is_none()
                && !self.navy.convoys.contains_key(&f.id) && self.domestic_yard(owner,p)
                && !self.navy.shipyards.values().any(|o|!o.completed && o.port_id==*p))
                .then_some(p.as_str())
        }).collect();
        if ports.is_empty(){return false;}
        c.routes.keys().filter(|edge|self.transport.network().segment(edge).is_some_and(|s|
            i64::from(s.profile.travel_minutes)>2*DAY && self.transport.reserved_legs(edge).any(|l|
                l.moving && self.transport.convoy_leg(l.id,edge).is_some() &&
                    (self.hostile_sailing(owner,l.id) || port.is_none() && self.domestic_merchant(owner,l.id)))))
            .any(|edge|ports.iter().any(|&p|self.ocean_passage(owner,&c.ports[p].transport_node_id,edge,true)
                .is_some_and(|e|(e.total()+1)*DAILY<=DEEP_TANK)))
    }

    pub fn ocean_progress(&self,key:&str)->Option<(i64,i64,i64)>{
        let (owner,_)=self.boat_owner(key).ok()?;
        if !self.player_commands_government(owner){return None;}
        let e=self.navy.submarines[key].expedition.as_ref()?;
        Some((e.days_sailed,e.outbound(),e.total()))
    }

    pub(in crate::formal_bootstrap::navy) fn passage_open(&self,owner:&str,edge:&str)->bool {
        self.naval_segment_open(owner,edge)
            && self.transport.network().availability(edge).is_some_and(|s|s.open && s.capacity_units>0)
            && catalogue().ok().and_then(|c|c.routes.get(edge)).is_some_and(|r|
                !r.sea_zones.is_empty() && r.sea_zones.iter().all(|z|self.naval_zone_open(z)))
    }

    fn ocean_passage(&self,owner:&str,home:&str,edge:&str,auto:bool)->Option<Expedition>{
        let net=self.transport.network();
        let c=catalogue().ok()?;
        let segment=net.segment(edge)?;
        if !self.passage_open(owner,edge) || segment.mode!=TransportMode::Shipping
            || segment.prototype_only || i64::from(segment.profile.travel_minutes)<=2*DAY {return None;}
        let path=|from:&str,to:&str|->Option<Vec<Sailing>>{
            if from==to{return Some(vec![]);}
            let r=net.naval_route(&TransportRequest{from:from.into(),to:to.into(),
                allowed_modes:ModeSet::only(TransportMode::Shipping),capacity_units:1}).ok()?;
            r.legs.iter().map(|l|{
                if l.segment_id==edge || l.prototype_only || !self.passage_open(owner,&l.segment_id)
                    || !c.routes.contains_key(&l.segment_id){return None;}
                Some(Sailing{edge:l.segment_id.clone(),from:l.from.clone(),to:l.to.clone(),
                    minutes:i64::from(net.segment(&l.segment_id)?.profile.travel_minutes)})
            }).collect()
        };
        // Approach a midpoint from one end and leave by a navigable half.
        // A one-way passage must continue forward before making for home.
        let minutes=i64::from(segment.profile.travel_minutes);
        let mut approaches=Vec::new();
        let mut returns=Vec::new();
        for (from,to) in [(&segment.from,&segment.to),(&segment.to,&segment.from)] {
            if from!=&segment.from && !segment.bidirectional {continue;}
            if let Some(mut legs)=path(home,from){
                legs.push(Sailing{edge:edge.into(),from:from.clone(),to:to.clone(),minutes:minutes/2});
                approaches.push(legs);
            }
            if let Some(mut legs)=path(to,home){
                legs.insert(0,Sailing{edge:edge.into(),from:from.clone(),to:to.clone(),minutes:minutes-minutes/2});
                returns.push(legs);
            }
        }
        let outward=approaches.into_iter().min_by_key(|a|duration(a))?;
        let homeward=returns.into_iter().min_by_key(|a|duration(a))?;
        Some(Expedition{outward,homeward,departed:self.clock.current_day(),searched:None,days_sailed:0,departure_fuel:0,automatic:auto,boost:false})
    }

    fn ocean_options(&self,key:&str,auto:bool,only:Option<&str>)->Vec<Expedition>{
        let Ok((owner,port))=self.boat_owner(key) else{return vec![]};
        let b=&self.navy.submarines[key];
        if !b.ocean || b.expedition.is_some() || b.patrol.is_some() || b.readiness<7500
            || !self.domestic_yard(owner,port) || self.declared_opponent(owner).is_none()
            || !self.public_works_authorized(owner,(!auto).then_some(self.player.as_str()))
            || auto && (self.player_directs(owner) || self.license_research_stopped(owner))
            || !auto && !self.player_commands_government(owner)
        {return vec![];}
        let Ok(c)=catalogue() else{return vec![]};
        let home=&c.ports[port].transport_node_id;
        let mut options=Vec::new();
        let mut sightings=Vec::new();
        for edge in c.routes.keys() {
            if only.is_some_and(|id|id!=edge) {continue;}
            if auto && (!self.transport.reserved_legs(edge).any(|l|l.moving && self.transport.convoy_leg(l.id,edge).is_some()
                && self.hostile_sailing(owner,l.id))
                || self.navy.submarines.iter().any(|(k,boat)|boat.expedition.as_ref().is_some_and(|e|e.edge()==edge)
                    && self.boat_owner(k).is_ok_and(|(o,_)|o==owner))) {continue;}
            let Some(mut e)=self.ocean_passage(owner,home,edge,auto) else{continue};
            e.departure_fuel=b.fuel;
            let boosted=if self.boost_ready(key,e.departed){e.faster()}else{None};
            for e in boosted.into_iter().chain(std::iter::once(e)) {
                if e.required()>b.fuel {continue;}
                let at=(e.departed+e.outbound())*DAY;
                if auto && !self.transport.reserved_legs(edge).any(|l|l.moving
                    && self.transport.ocean_contact_at(l.id,edge,at) && self.hostile_sailing(owner,l.id)) {
                    sightings.push(e);
                }else{options.push(e);}
            }
        }
        options.sort_by_key(Expedition::total);
        sightings.sort_by_key(Expedition::total);
        options.extend(sightings);
        options
    }

    pub fn ocean_boat(&self,key:&str)->bool {self.navy.submarines.get(key).is_some_and(|b|b.ocean)}
    pub fn player_ocean_routes(&self,key:&str)->Vec<(String,i64,i64,i64)>{
        self.ocean_options(key,false,None).into_iter().map(|e|
            (e.edge().into(),e.outbound(),e.total(),e.total()*e.burn())).collect()
    }
    pub fn order_player_ocean(&mut self,key:&str,edge:&str,out:i64,total:i64)->io::Result<()>{
        let e=self.ocean_options(key,false,Some(edge)).into_iter().find(|e|e.outbound()==out && e.total()==total)
            .ok_or_else(||invalid("航路、往返用油或出航条件改变"))?;
        self.navy.submarines.get_mut(key).unwrap().expedition=Some(e);
        Ok(())
    }

    pub(super) fn send_ocean_boat(&mut self,key:&str)->bool {
        let Some(e)=self.ocean_options(key,true,None).into_iter().next() else{return false};
        self.navy.submarines.get_mut(key).unwrap().expedition=Some(e);
        true
    }

    pub(super) fn ocean_refuel_needed(&self,key:&str)->bool {
        let Ok((owner,port))=self.boat_owner(key) else{return false};
        let Ok(c)=catalogue() else{return false};
        let b=&self.navy.submarines[key];
        if b.readiness<7500 && b.fuel>=DAILY{return false;}
        c.routes.keys().filter(|edge|self.transport.reserved_legs(edge).any(|l|l.moving
            && self.transport.convoy_leg(l.id,edge).is_some() && self.hostile_sailing(owner,l.id)))
            .any(|edge|self.ocean_passage(owner,&c.ports[port].transport_node_id,edge,true)
                .is_some_and(|e|e.required()<=DEEP_TANK && e.required()>b.fuel
                    || self.boost_ready(key,e.departed) && e.faster().is_some_and(|f|f.required()>b.fuel)))
    }

    pub(super) fn advance_expedition(&mut self,key:&str,day:i64)->io::Result<()> {
        let (owner,port)=self.boat_owner(key)?;
        let b=&self.navy.submarines[key];
        let e=b.expedition.as_ref().unwrap();
        if day<=e.departed{return Ok(());}
        let out=e.outbound();
        let days=e.days_sailed;
        let done=days+1==e.total();
        let span=e.progress_minutes();
        let burn=e.burn();
        let (legs,offset)=if days<out {(&e.outward,days*span)}else{(&e.homeward,(days-out)*span)};
        let mut start=0;
        let pass=legs.iter().all(|l|{
            let end=start+l.minutes;
            let open=end<=offset || start>=offset+span || self.passage_open(owner,&l.edge);
            start=end;
            open
        });
        // A closed leg stops the clock on the passage. The crew conserves
        // its return bunkers and cannot conduct another search while waiting.
        if !pass || done && !self.naval_harbour_access(owner,port) {
            let b=self.navy.submarines.get_mut(key).unwrap();
            b.readiness=b.readiness.saturating_sub(250);
            return Ok(());
        }
        let edge=e.edge().to_owned();
        let at=self.transport.migration_clock();
        let searched=days+1==out && b.readiness>=5000
            && self.public_works_authorized(owner,(!e.automatic).then_some(self.player.as_str()))
            && (!e.automatic || !self.license_research_stopped(owner));
        let contact=if searched {
            self.transport.reserved_legs(&edge).filter(|l|l.moving).find_map(|l|{
                if !self.transport.ocean_contact_at(l.id,&edge,at) || !self.hostile_sailing(owner,l.id){return None;}
                Some((l.id,owner.to_owned(),self.merchant_zone(l.id,&edge,at)?))
            })
        }else{None};
        if days==0 && e.boost {self.boost_departed(key,e.departed,day)?;}
        let b=self.navy.submarines.get_mut(key).unwrap();
        b.fuel-=burn;
        if days==0 {b.service.sailed=Some(day);}
        let e=b.expedition.as_mut().unwrap();
        e.days_sailed+=1;
        if searched {e.searched=Some(day);}
        if done {
            let e=b.expedition.take().unwrap();
            b.record_return(&self.navy.shipyards[key],e.departed,e.searched,day);
        }
        if days+1==out || done {b.readiness=b.readiness.saturating_sub(1000);}
        if let Some((ticket,owner,zone))=contact {
            if !self.screen_submarine(&owner,ticket,&edge,zone,day) && self.transport.intercept_ocean_merchant(ticket,&edge){
                self.navy.submarines.get_mut(key).unwrap().last_interception=Some((day,ticket));
                self.retire_convoys();
            }
        }
        Ok(())
    }

    pub(super) fn valid_expedition(&self,o:&ShipyardOrder,b:&Boat)->bool {
        let Some(e)=&b.expedition else{return true};
        let net=self.transport.network();
        let Ok(c)=catalogue() else{return false};
        let Some(home)=c.ports.get(&o.port_id).map(|p|&p.transport_node_id) else{return false};
        let (Some(a),Some(r))=(e.outward.last(),e.homeward.first()) else{return false};
        if !b.ocean || b.patrol.is_some() || b.fill.is_none() || !o.completed || a.edge!=r.edge
            || e.outward[0].from!=*home || e.homeward.last().unwrap().to!=*home
            || e.departed<o.completes_day || e.departed>self.clock.current_day()
            || b.fill.as_ref().is_some_and(|p|p.minute/DAY>e.departed)
            || !(0..e.total()).contains(&e.days_sailed) || e.days_sailed>self.clock.current_day()-e.departed
            || e.searched.is_some_and(|d|e.days_sailed<e.outbound() || d<e.departed+e.outbound()
                || d>self.clock.current_day()-(e.days_sailed-e.outbound())
                || b.service.sailed.is_none_or(|s|s<=e.departed || s>d))
            || !(1..DEEP_TANK/DAILY).contains(&e.total())
            || !(e.required()..=DEEP_TANK).contains(&e.departure_fuel)
            || e.departure_fuel-e.days_sailed*e.burn()!=b.fuel
            || e.boost && (!self.valid_boost(&b.build.batch,e.departed,e.days_sailed,b.service.sailed)
                || e.total()>=duration(&e.outward).saturating_add(duration(&e.homeward)))
        {return false;}
        for legs in [&e.outward,&e.homeward] {
            if legs.windows(2).any(|w|w[0].to!=w[1].from){return false;}
            for l in legs {
                let Some(s)=net.segment(&l.edge) else{return false};
                let mins=i64::from(s.profile.travel_minutes);
                if !c.routes.contains_key(&l.edge) || s.prototype_only || s.mode!=TransportMode::Shipping
                    || !(s.from==l.from && s.to==l.to || s.bidirectional && s.to==l.from && s.from==l.to)
                    || l.minutes<=0 || l.minutes!=if std::ptr::eq(l,a){mins/2}
                        else if std::ptr::eq(l,r){mins-mins/2}else{mins}
                {return false;}
            }
        }
        a.minutes>=DAY && r.minutes>DAY
    }
}
