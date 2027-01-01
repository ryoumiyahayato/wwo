//! A failed domestic steel dispatch may avoid one congested physical link.
//! The ordinary auction must still price and reserve the entire new journey.
use super::*;

impl Operations {
    // Follow the one-slot land itinerary in timetable order. Waiting on an
    // earlier link consumes the same queue allowance as a normal bulk quote.
    fn first_land_block(&self, path: &BulkRoute, ready: i64, latest: i64) -> Option<usize> {
        if ready < self.now || ready > latest || path.ceiling < 1 { return None; }
        let mut at = ready;
        let mut deadline = latest;
        for (&line, leg) in path.lines.iter().zip(&path.route.legs) {
            let access = self.network.availability[line];
            if !access.open { return None; }
            let mut limits = self.directional_limits(&leg.segment_id, &leg.from, leg.profile.capacity_units);
            limits.line_limit = access.capacity_units;
            let duration = i64::from(leg.profile.travel_minutes);
            let Some(start) = self.first_slot(line, &leg.from, Traffic::Trade, 1, limits,
                true, at, duration, deadline, true) else { return Some(line) };
            at = start.checked_add(duration)?;
            deadline = deadline.checked_add(duration)?;
        }
        None
    }

    pub(crate) fn steel_detour(&self, path: &BulkRoute, modes: ModeSet, unit: &str,
        ready: i64, latest: i64) -> Option<Arc<BulkRoute>> {
        let net = &self.network;
        let land = modes.intersection(ModeSet::only(TransportMode::Rail)
            .with(TransportMode::Road).with(TransportMode::Domestic));
        if !land.contains(TransportMode::Rail)
            || !path.route.legs.iter().any(|leg| leg.mode == TransportMode::Rail)
            || path.route.legs.iter().any(|leg| !land.contains(leg.mode)) { return None; }
        let skip = self.first_land_block(path, ready, latest)?;
        let start = *path.departures.first()?;
        let end = *net.node_ids.get(&path.route.to)?;
        let blocked = net.blocked_for_trip(&path.route.from, &path.route.to);
        let tree = BulkTree::filtered(net, start, &self.freight_technology, 1, Traffic::Trade, |_, line| {
            let edge = &net.segments[line];
            line != skip && land.contains(edge.mode) && !blocked.contains(&edge.id)
                && net.unit_at(&edge.from) == Some(unit) && net.unit_at(&edge.to) == Some(unit)
        });
        let steps = tree.path(net, start, end)?;
        if !steps.iter().any(|&(_, i, _)| net.segments[i].mode == TransportMode::Rail) { return None; }
        let mut route = net.describe(&TransportRequest { from: path.route.from.clone(),
            to: path.route.to.clone(), allowed_modes: land, capacity_units: 1 }, &steps);
        self.nominal_profiles(&mut route);
        let lines: Vec<_> = steps.iter().map(|&(_, i, _)| i).collect();
        let departures: Vec<_> = steps.iter().map(|&(node, _, _)| node).collect();
        let ceiling = Self::bulk_ceiling(net, &self.freight_technology, &lines, &departures);
        Some(Arc::new(BulkRoute { heavy: BTreeMap::new(), route: Arc::new(route), lines, departures, ceiling }))
    }
}
