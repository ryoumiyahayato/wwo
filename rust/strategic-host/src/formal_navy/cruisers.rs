// A 4,000 tonne cruiser follows the standing dockyard schedule. The
// lookout can avoid part of one incoming salvo per actual departure.
use super::*;
pub(super) const CA:Design=Design{
    subject:"ocean_cruisers",code:"ca",prefix:"fleet:ocean-cruiser:",
    materials:[("steel",2_800_000),("coal",800_000),("machinery",40_000)],
    days:180,ships:||ShipComposition{cruisers:1,..Default::default()},
};

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    day:i64, edge:String, zone:String, enemy:String, coal:u64, avoided:u16,
}

impl Contact {
    pub(super) fn valid(&self,w:&InitialWorld,c:&Commission,owner:&str)->bool {
        c.service.delivered.is_some_and(|d|d<=self.day) && c.service.sailed.is_some()
            && self.day<=w.clock.current_day() && self.coal==1000 && (1..=500).contains(&self.avoided)
            && w.navy.fleets.get(&self.enemy).is_some_and(|f|f.government!=owner)
            && catalogue().is_ok_and(|book|book.routes.get(&self.edge).is_some_and(|r|r.sea_zones.contains(&self.zone)))
    }
}

impl InitialWorld {
    pub fn commissioned_cruiser(&self,id:&str)->bool {
        id.strip_prefix(CA.prefix).is_some_and(|k|self.navy.cruisers.contains_key(k)
            && self.navy.shipyards.get(k).is_some_and(|o|o.completed))
    }
    pub(in crate::formal_bootstrap::navy) fn surface_escort(&self,id:&str)->bool {
        self.commissioned_destroyer(id) || self.commissioned_cruiser(id) || self.serial_escort(id)
    }

    pub fn player_cruiser_price(&self,id:&str)->io::Result<i64> {
        self.player_fleet_owner(id)?;
        Ok(self.surface_quote(id,false,CA)?.total)
    }
    pub fn order_player_cruiser(&mut self,id:&str,price:i64)->io::Result<()> {
        self.player_fleet_owner(id)?;
        let q=self.surface_quote(id,false,CA)?;
        if q.total!=price {return Err(invalid("巡洋舰报价已变化"));}
        self.order_surface(id,q)
    }
    pub fn cruiser_contact(&self,id:&str)->Option<(i64,&str,&str,u16)> {
        self.player_fleet_owner(id).ok()?;
        let c=self.navy.cruisers.get(id.strip_prefix(CA.prefix)?)?.lookout.as_ref()?;
        Some((c.day,&c.zone,&c.enemy,c.avoided))
    }

    pub(in crate::formal_bootstrap) fn cruiser_lane(&self,edge:&str)->bool {
        self.transport.network().segment(edge).is_some_and(|e|!e.prototype_only
            && e.mode==crate::transport::TransportMode::Shipping && i64::from(e.profile.travel_minutes)>2*MINUTES_PER_DAY)
    }
    pub(super) fn cruiser_demand(&self,owner:&str,port:Option<&str>)->bool {
        let Ok(c)=catalogue() else {return false};
        c.routes.values().filter(|r|self.cruiser_lane(&r.id)
            && port.is_none_or(|p|r.from_port_id==p || r.to_port_id==p)
            && self.transport.reserved_legs(&r.id).any(|l|l.moving && self.transport.convoy_leg(l.id,&r.id).is_some()
                && self.domestic_merchant(owner,l.id)) && self.passage_open(owner,&r.id)).any(|r|{
            let Some(zone)=r.sea_zones.first() else {return false};
            let station=NavalStation::Sea{route_id:r.id.clone(),zone:zone.clone()};
            self.navy.fleets.values().filter(|f|f.government==owner && !f.repairing && f.voyage.is_none()
                && f.embarked_army.is_none() && !self.navy.convoys.contains_key(&f.id)).any(|f|{
                let NavalStation::Port(p)=&f.station else {return false};
                if port.is_some_and(|s|s!=p) || (p!=&r.from_port_id && p!=&r.to_port_id) || !self.domestic_yard(owner,p) {return false;}
                let Ok(out)=self.fleet_voyage(&f.id,station.clone()) else {return false};
                let Ok(back)=self.fleet_voyage_from(&f.id,&station,f.station.clone()) else {return false};
                out.arrival_day-out.departure_day+back.arrival_day-back.departure_day+4<=60
                    && out.route_ids.iter().chain(&back.route_ids).all(|e|self.passage_open(owner,e))
            })
        })
    }

    pub(in crate::formal_bootstrap::navy) fn review_cruisers(&mut self,day:i64,ids:&[String])->io::Result<()> {
        let mut seen=BTreeSet::new();
        for id in ids {
            let f=&self.navy.fleets[id];
            let NavalStation::Port(port)=&f.station else {continue};
            let owner=f.government.clone();
            if self.player_directs(&owner)
                || !self.technology_known_by(&owner,CA.subject,day) || !self.public_works_authorized(&owner,None)
                || self.fiscal_standing(&owner).is_some_and(|s|s.under_pressure)
                || f.voyage.is_some() || f.repairing || self.navy.convoys.contains_key(id) {continue;}
            if self.commissioned_cruiser(id) {
                if f.readiness_bp<10000 && self.naval_harbour_access(&owner,port) {
                    let need=f.daily_coal_milli()*(u64::from(10000-f.readiness_bp).div_ceil(250)+10);
                    let port=port.clone();
                    self.funded_patrol_coaling(&owner,id,&catalogue()?.ports[&port],need)?;
                }
                continue;
            }
            if day.rem_euclid(7)!=3 || seen.contains(&owner) || self.license_research_stopped(&owner)
                || self.declared_opponent(&owner).is_none()
                || self.navy.cruisers.keys().any(|k|self.navy.shipyards[k].port_id==*port
                    && self.navy.fleets[&self.navy.shipyards[k].fleet].government==owner)
                || !self.cruiser_demand(&owner,Some(port)) {continue;}
            let Ok(q)=self.surface_quote(id,true,CA) else {continue};
            seen.insert(owner);
            if let Err(e)=self.order_surface(id,q) {if !is_veto(&e) {return Err(e);}}
        }
        Ok(())
    }

    // Called only for a confirmed opposing pair in the same sea zone.
    pub(in crate::formal_bootstrap::navy) fn cruiser_evasion(&mut self,id:&str,enemy:&str,day:i64,damage:u16)->u16 {
        let Some(key)=id.strip_prefix(CA.prefix) else {return damage};
        let Some(c)=self.navy.cruisers.get(key) else {return damage};
        let Some(sailed)=c.service.sailed else {return damage};
        let f=&self.navy.fleets[id];
        let NavalStation::Sea{zone,route_id}=&f.station else {return damage};
        if f.readiness_bp<7500 || f.integrity_bp<5000 || !self.cruiser_lane(route_id)
            || c.lookout.as_ref().is_some_and(|l|l.day>=sailed)
            || !self.passage_open(&f.government,route_id)
            || !self.naval_harbour_access(&f.government,&f.home_port_id) {return damage;}
        let Ok(home)=self.fleet_voyage(id,NavalStation::Port(f.home_port_id.clone())) else {return damage};
        let Ok(need)=Self::voyage_coal(f,&home) else {return damage};
        let coal=f.daily_coal_milli().div_ceil(4);
        if need+coal>f.fuel_milli || home.route_ids.iter().any(|e|!self.passage_open(&f.government,e)) {return damage;}
        let avoided=damage/8;
        let sighting=Contact{day,edge:route_id.clone(),zone:zone.clone(),enemy:enemy.into(),coal,avoided};
        self.navy.fleets.get_mut(id).unwrap().fuel_milli-=coal;
        self.navy.cruisers.get_mut(key).unwrap().lookout=Some(sighting);
        damage-avoided
    }
}
