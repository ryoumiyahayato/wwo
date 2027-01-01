// A road truck uses two ordinary one-leg freight reservations. The outward
// movement starts now. The second leg cannot take a slot until loading ends.
use super::*;

impl Operations {
    // Only a dated, through named line. Exclude modelled access stubs,
    // transhipment links and ore-only payload allowances.
    pub(crate) fn flatcar_route(&self,edge:&str,from:&str,to:&str,at:i64,kg:u32)->Option<Plan> {
        let e=self.network.segment(edge)?;
        if e.id!=edge || e.mode!=TransportMode::Rail || e.prototype_only || !e.bidirectional
            || !((from==e.from && to==e.to)||(from==e.to && to==e.from))
            || self.network.evidence(edge)?.opened_on.is_none() || at<self.now || kg==0
            || self.network.catalogue.retired_access.contains(edge)
            || self.state.rail_out_of_service.contains_key(edge) {return None;}
        let load=kg.div_ceil(1000);
        if !self.network.availability(edge)?.supports(load) {return None;}
        let route=self.direct_route(edge,from,to).ok()?;
        let p=self.schedule(route,load,at,Traffic::Trade,at,None).ok()?;
        (p.first_departure_minute()==at && p.fare_centimes()>0 && p.arrival_minute()>at).then_some(p)
    }

    pub(crate) fn recovery_road(&self,edge:&str,from:&str,to:&str,load:u32,at:i64,gross_kg:u32)->Option<Plan> {
        if !self.vehicle_fits(edge,gross_kg) {return None;}
        let road=self.network.segment(edge)?;
        if !road.bidirectional || road.prototype_only || road.mode!=TransportMode::Road
            || !((from==road.from && to==road.to) || (from==road.to && to==road.from))
            || self.network.catalogue.retired_access.contains(edge)
            || self.state.rail_out_of_service.contains_key(edge) || at<self.now
            || !self.network.availability(edge)?.supports(load) {return None;}
        let route=self.direct_route(edge,from,to).ok()?;
        let mut p=self.schedule(route,load,at,Traffic::Trade,at,None).ok()?;
        p.crossing=Some(decks::Crossing::VehicleKg(gross_kg));
        (p.first_departure_minute()==at && p.fare_centimes()>0 && p.arrival_minute()>at).then_some(p)
    }

    pub(crate) fn book_recovery(&mut self,out:Option<Plan>,back:Plan,
        pay:impl FnOnce(Option<u64>,u64)->io::Result<()>)->io::Result<(Option<u64>,u64)> {
        self.book_service_pair(TransportMode::Road,out,back,pay)
    }

    pub(crate) fn book_service_pair(&mut self,mode:TransportMode,out:Option<Plan>,back:Plan,
        pay:impl FnOnce(Option<u64>,u64)->io::Result<()>)->io::Result<(Option<u64>,u64)> {
        let first=self.state.next_id;
        let outward=out.is_some();
        if first>u64::MAX-1-u64::from(outward) || back.route.legs.len()!=1
            || !matches!(mode,TransportMode::Road|TransportMode::Rail)
            || back.route.legs[0].mode!=mode
            || out.as_ref().is_some_and(|p|p.first_departure_minute()!=self.now || p.route.legs.len()!=1
                || p.route.legs[0].mode!=mode
                || p.route.legs[0].segment_id!=back.route.legs[0].segment_id
                || p.route.from!=back.route.to || p.route.to!=back.route.from
                || p.arrival_minute()>=back.first_departure_minute()) {
            return Err(invalid("勤务车去返时段无效"));
        }
        // Preflight both disjoint windows before authorizing any debit.
        let out=if let Some(p)=out {
            let PendingBooking{plan,status,..}=self.prepare_trade(p)?;
            if status!=Status::Moving || plan.windows[0].ends>back.first_departure_minute() {
                return Err(invalid("勤务车去程尚未释放运力"));
            }
            Some(plan)
        }else{None};
        let PendingBooking{plan:back,status,..}=self.prepare_trade(back)?;
        let ids=(outward.then_some(first),first+u64::from(outward));
        pay(ids.0,ids.1)?;
        if let Some(p)=out {self.insert(p,Traffic::Trade,Status::Moving);}
        self.insert(back,Traffic::Trade,status);
        Ok(ids)
    }
}
