// Game calibration uses the existing 12,000-ton slip and 360-day build.
// This is not historical displacement. The Langley reference distinguishes
// 16 deck places from the 22-aircraft complement. Neither creates an airframe.
use super::*;
use crate::transport::map_data::distance_km;
pub(super) const CV:Design=Design{
    subject:"aircraft_carriers",code:"cv",prefix:"fleet:carrier:",
    materials:BB.materials,days:BB.days,ships:||ShipComposition{carriers:1,..Default::default()},
};
impl InitialWorld{
    pub fn commissioned_carrier(&self,id:&str)->bool{
        id.strip_prefix(CV.prefix).is_some_and(|k|self.navy.carriers.contains_key(k)
            && self.navy.shipyards.get(k).is_some_and(|o|o.completed))
    }
    pub fn carrier_capacity(&self,id:&str)->Option<(usize,usize)>{
        self.commissioned_carrier(id).then_some((16,22))
    }
    pub(in crate::formal_bootstrap::navy) fn large_hull(&self,id:&str)->bool{
        self.commissioned_dreadnought(id) || self.commissioned_carrier(id)
    }
    pub(in crate::formal_bootstrap) fn carrier_paid(&self,id:&str)->bool{
        id.strip_prefix(CV.prefix).is_some_and(|k|self.navy.carriers.contains_key(k)
            && !self.ledger.disputed(k) && CV.materials.iter().all(|(g,_)|!self.ledger.disputed(&format!("{k}:{g}"))))
    }
    pub(in crate::formal_bootstrap) fn carrier_home(&self,id:&str,o:&str,day:i64)->Option<&str>{
        let f=self.navy.fleets.get(id)?;
        let key=id.strip_prefix(CV.prefix)?;
        (f.government==o && self.navy.carriers.get(key)?.service.delivered?<day).then_some(&f.home_port_id)
    }
    pub(in crate::formal_bootstrap) fn deck_access(&self,o:&str,edge:&str)->bool{
        self.passage_open(o,edge) && self.transport.network().segment(edge).is_some_and(|s|!s.prototype_only)
    }
    pub(in crate::formal_bootstrap) fn carrier_at_home(&self,id:&str,o:&str)->bool{
        let Some(f)=self.navy.fleets.get(id) else{return false;};
        f.government==o && self.carrier_paid(id) && self.commissioned_carrier(id)
            && f.voyage.is_none() && f.integrity_bp>=7000 && !f.repairing && !self.navy.convoys.contains_key(id)
            && matches!(&f.station,NavalStation::Port(p) if p==&f.home_port_id && self.domestic_yard(o,p))
    }
    fn carrier_field(&self,o:&str,p:&str,day:i64)->bool{
        let Ok(c)=catalogue() else{return false;};
        let Some(port)=c.ports.get(p) else{return false;};
        let Some(end)=port.lon_lat.or_else(||self.transport.network().node_coordinates(&port.transport_node_id)) else{return false;};
        self.military_airfields(o,day+1).iter().any(|b|{
            if distance_km(b.strip[0].map(|v|f64::from(v)/1e6),end)>110.{return false;}
            let Some(lane)=self.military_seaplane_lane(b) else{return false;};
            c.routes.values().any(|r|(r.from_port_id==p || r.to_port_id==p) && self.deck_access(o,&r.id)
                && self.water_strip(p,&r.id,day*MINUTES_PER_DAY).is_some_and(|(a,_,_)|
                    distance_km(lane[0].map(|v|f64::from(v)/1e6),a)<=90.))
        })
    }
    pub(in crate::formal_bootstrap) fn carrier_study(&self,o:&str,day:i64)->bool{
        if crate::calendar::date_at_day(day).0<1922 || !self.completed_air_school(o,day){return false;}
        self.navy.fleets.values().any(|f|f.government==o && f.voyage.is_none() && !f.repairing
            && f.embarked_army.is_none() && !self.serial_escort(&f.id) && !self.navy.convoys.contains_key(&f.id)
            && matches!(&f.station,NavalStation::Port(p) if self.capital_school(o,p) && self.carrier_field(o,p,day)))
    }
    pub fn player_carrier_price(&self,id:&str)->io::Result<i64>{
        self.player_fleet_owner(id)?;
        Ok(self.surface_quote(id,false,CV)?.total)
    }
    pub fn order_player_carrier(&mut self,id:&str,price:i64)->io::Result<()>{
        self.player_fleet_owner(id)?;
        let q=self.surface_quote(id,false,CV)?;
        if price!=q.total{return Err(invalid("航母报价已变化"));}
        self.order_surface(id,q)
    }
    pub(super) fn valid_carrier(&self,k:&str,c:&Commission,o:&ShipyardOrder,owner:&str)->bool{
        let id=format!("{}{k}",CV.prefix);
        self.completed_air_school(owner,c.minute/MINUTES_PER_DAY) && self.capital_port(&o.port_id)
            && o.completed==c.service.delivered.is_some() && c.service.escort.is_none()
            && self.navy.fleets.get(&id).is_none_or(|f|f.fuel_milli<=60*f.daily_coal_milli()
                && f.embarked_army.is_none() && f.blockade_target.is_none()
                && f.voyage.as_ref().is_none_or(|v|self.capital_passage(v))
                && match &f.station{
                    NavalStation::Port(p)=>self.capital_port(p),
                    NavalStation::Sea{route_id,..}=>self.capital_lane(route_id),
                })
    }
    pub(in crate::formal_bootstrap::navy) fn review_carriers(&mut self,day:i64,ids:&[String])->io::Result<()>{
        if crate::calendar::date_at_day(day).0<1922{return Ok(());}
        for id in ids{
            let f=&self.navy.fleets[id];
            let NavalStation::Port(p)=&f.station else{continue;};
            let o=&f.government;
            if self.player_directs(o) || f.voyage.is_some() || f.repairing || f.embarked_army.is_some()
                || !self.technology_known_by(o,CV.subject,day) || !self.public_works_authorized(o,None)
                || !self.capital_port(p) || !self.domestic_yard(o,p)
                || !self.fiscal_standing(o).is_some_and(|s|!s.under_pressure){continue;}
            if self.commissioned_carrier(id){
                if f.readiness_bp<10000 && self.carrier_paid(id){
                    let need=f.daily_coal_milli()*(u64::from(10000-f.readiness_bp).div_ceil(250)+15);
                    let owner=o.clone();
                    let port=p.clone();
                    self.funded_patrol_coaling(&owner,id,&catalogue()?.ports[&port],need)?;
                }
                continue;
            }
            if day.rem_euclid(7)!=5 || self.license_research_stopped(o) || self.serial_escort(id)
                || self.navy.carriers.keys().any(|k|self.navy.fleets[&self.navy.shipyards[k].fleet].government==*o)
                || !self.capital_need(o,p) || !self.carrier_field(o,p,day){continue;}
            let Ok(q)=self.surface_quote(id,true,CV) else{continue;};
            if let Err(e)=self.order_surface(id,q){if !is_veto(&e){return Err(e);}}
        }
        Ok(())
    }
}
