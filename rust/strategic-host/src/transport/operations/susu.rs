use super::*;
use crate::transport::historical::susu::{restricted, LINES, SEA, SINGAPORE, STOPS};
use crate::formal_macro::susu::SHORE;

// The terminal and sea segment have no public routing arcs. Only an actual
// shipment or the remaining part of an existing booking can request this path.
fn itinerary(from: &str, to: &str) -> Option<Vec<(usize,usize,usize)>> {
    let start = STOPS.iter().position(|&s| s == from)?;
    match to {
        SINGAPORE if start > 0 => Some((0..start).rev().map(|i| (i+1,i,i)).collect()),
        SHORE if start < 3 => Some((start..3).map(|i| (i,i,i+1)).collect()),
        _ => None,
    }
}

impl Operations {
    pub(crate) fn susu_route(&self, from: &str, to: &str, good: &str) -> Option<Arc<BulkRoute>> {
        match (from,to,good) {
            (SINGAPORE,SHORE,"coal") | (SHORE,SINGAPORE,"kerosene") =>
                self.susu_path(from, to, from, ModeSet::ALL),
            _ => None,
        }
    }

    fn susu_path(&self, from: &str, to: &str, origin: &str, modes: ModeSet) -> Option<Arc<BulkRoute>> {
        let net = &self.network;
        net.segment(SEA)?;
        let mut blocked = net.blocked_for_trip(from,to);
        blocked.extend(net.blocked_for_trip(origin,to));
        let mut path = Vec::new();
        for (a,i,b) in itinerary(from,to)? {
            let line = *net.segment_ids.get(LINES[i])?;
            let edge = &net.segments[line];
            if !modes.contains(edge.mode) || blocked.contains(&edge.id)
                || edge.mode == TransportMode::PortTransfer && !self.berth_edges.contains_key(&line) {
                return None;
            }
            path.push((*net.node_ids.get(STOPS[a])?,line,*net.node_ids.get(STOPS[b])?));
        }
        let lines: Vec<_> = path.iter().map(|&(_,i,_)| i).collect();
        let departures: Vec<_> = path.iter().map(|&(a,_,_)| a).collect();
        let ceiling = Self::bulk_ceiling(net, &self.freight_technology, &lines, &departures);
        if ceiling == 0 { return None; }
        let mut route = net.describe(&TransportRequest {
            from:from.into(), to:to.into(), allowed_modes:modes, capacity_units:1,
        }, &path);
        self.nominal_profiles(&mut route);
        Some(Arc::new(BulkRoute { heavy: BTreeMap::new(), route: Arc::new(route), lines, departures, ceiling }))
    }

    pub(super) fn susu_held(&self, id:u64, from:&str, to:&str, modes:ModeSet, load:u32, departure:i64) -> io::Result<Plan> {
        let trip = self.state.reservations.get(&id).filter(|r| r.traffic == Traffic::Trade
            && r.status == Status::Held && r.station() == from && r.plan.load == load
            && departure >= self.now).ok_or_else(|| invalid("苏苏港原货票无效。"))?;
        let origin = trip.plan.naval_origin();
        if to != trip.plan.route.to && to != origin { return Err(invalid("苏苏港原货不得改港。")); }
        let path = self.susu_path(from,to,origin,modes).filter(|p| load <= p.ceiling)
            .ok_or_else(|| invalid("苏苏港续运或退运受阻。"))?;
        self.schedule_nominal(Arc::clone(&path.route), load, departure, Traffic::Trade, i64::MAX, Some(origin), Some(&path))
    }

    pub(super) fn validate_susu(&self, plan: &Plan, traffic: Traffic) -> io::Result<()> {
        let route = &plan.route;
        if !route.legs.iter().any(|leg| restricted(&leg.segment_id)) { return Ok(()); }
        let sailing = route.legs.iter().any(|leg| leg.segment_id == SEA);
        if traffic != Traffic::Trade || !plan.tier_berths || !plan.service_limits || !plan.freight_gates
            || sailing != plan.pooled_steam || route.carrier_account_id.is_some()
            || !matches!(plan.naval_origin(),SINGAPORE | SHORE)
            || !itinerary(&route.from,&route.to).is_some_and(|path| path.len() == route.legs.len()
                && path.iter().zip(&route.legs).all(|(&(a,i,b),leg)| leg.from == STOPS[a]
                    && leg.segment_id == LINES[i] && leg.to == STOPS[b])) {
            return Err(invalid("苏苏港运单缺少专用线路、原港或公运燃煤。"));
        }
        Ok(())
    }
}
