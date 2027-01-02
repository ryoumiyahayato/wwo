// A named works exit qualifies the section for mobile fire only on that
// approach. No freight journey, free transfer or new bridge is implied.
use super::*;
use crate::transport::TransportMode;

impl InitialWorld {
    fn road_end<'a>(&'a self,center:&str,edge:&str)->Option<(&'a str,&'a str)> {
        let net=self.transport.network();
        let e=net.segment(edge)?;
        if e.prototype_only || !e.bidirectional || e.mode!=TransportMode::Road {return None;}
        let home=center.strip_prefix("market:center:").or_else(||net.area_node(&self.macro_economy.local.get(center)?.unit))?;
        if e.from==home {Some((&e.from,&e.to))}
        else if e.to==home {Some((&e.to,&e.from))}
        else {None}
    }

    fn medium_exit(&self,center:&str,edge:&str,owner:&str,petrol:bool)->Option<(&str,&str)> {
        let (from,to)=self.road_end(center,edge)?;
        let net=self.transport.network();
        if self.supply_controller(self.administrative_opening.station_district(net,to)?)!=Some(owner)
            || self.validate_concession_entry(owner,self.place_coordinates(to)?).is_err() {return None;}
        // Two machine sets, running gear, full kit rather than the latest
        // service parts, fuel and six occupied positions at 80 kg each.
        let kg=self.macro_economy.truck_payload_grams("machinery",1)?*2+STEEL+TankModel::Medium.steel(false)
            +if petrol {100}else{0}+TankModel::Medium.fill()+6*80;
        let load=u32::try_from((kg+999)/1000).ok()?;
        let a=net.availability(edge)?;
        if !a.open || a.capacity_units<load || a.cause==Some(crate::transport::InterruptionCause::BrokenBridge) {return None;}
        self.transport.recovery_road(edge,from,to,load,self.transport.migration_clock())?;
        Some((from,to))
    }

    pub(super) fn medium_order(&self,o:&Order,army:&str,petrol:bool)->Option<String> {
        let a=self.armies.units.get(army)?;
        let d=self.deployed_district(a)?;
        let station=self.controlled_logistics_station(&o.owner,d,a.point)?;
        let signed=self.armies.motors.chassis.permits.get(&o.owner).and_then(|s|s.kit.as_ref()?.exit.as_deref());
        self.transport.network().segments().filter(|e|e.mode==TransportMode::Road
            && (e.from==station || e.to==station) && signed.is_none_or(|id|e.id==id))
            .find(|e|self.medium_exit(&o.center,&e.id,&o.owner,petrol).is_some_and(|(from,_)|from==station))
            .map(|e|e.id.clone())
    }

    pub(in crate::formal_bootstrap::army::motor::chassis) fn valid_exit(&self,t:&Target,center:&str)->bool {
        match &t.exit {
            Some(e)=>t.model==TankModel::Medium && self.road_end(center,e).is_some(),
            None=>t.model!=TankModel::Medium,
        }
    }

    pub(in crate::formal_bootstrap::army) fn medium_approach(&self,army:&str)->Option<[MilitaryCell;2]> {
        let o=self.armies.motors.chassis.tanks.values().find(|v|v.crew()==army)?.jobs.last()?;
        let a=self.armies.units.get(army)?;
        let k=&o.kit.as_ref()?.target;
        let (from,to)=self.medium_exit(&o.center,k.exit.as_deref()?,&o.owner,k.refinery.is_some())?;
        let p=self.place_coordinates(from)?;
        let q=self.place_coordinates(to)?;
        if ground_distance_metres(a.point,p).min(ground_distance_metres(a.point,q))>1500. {return None;}
        Some([self.world_military_cell_at(p,1)?,self.world_military_cell_at(q,1)?])
    }
}
