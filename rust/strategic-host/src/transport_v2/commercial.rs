//! Read-only distances between operating terminals. Rail waypoints describe
//! geometry only, just as in the V2 passage query. They are not interchanges.
use super::{validated_books, Position, RAIL_JSON, SEA_JSON};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use wwo_sim::maritime_backhaul::Route;

struct Terminal {
    position: Position,
    links: Vec<(String, u64)>,
}

pub(crate) struct CommercialNetwork(BTreeMap<String, Terminal>);

pub(crate) fn commercial_network() -> &'static CommercialNetwork {
    static NETWORK: OnceLock<CommercialNetwork> = OnceLock::new();
    NETWORK.get_or_init(|| {
        let (rail, water, _) =
            validated_books(RAIL_JSON, SEA_JSON).expect("valid opening transport corridors");
        let positions: BTreeMap<_, _> = rail
            .nodes
            .iter()
            .chain(&water.nodes)
            .map(|n| (n.id.as_str(), n.lon_lat))
            .collect();
        let mut terminals = BTreeMap::new();
        let mut connect = |a: &str, b: &str, km: f64| {
            // Both books are validated to tenths of a kilometre. Keep parallel
            // links (e.g. Rangoon–Mandalay by railway and river) independent.
            let decikm = (km * 10.0).round() as u64;
            for (from, to) in [(a, b), (b, a)] {
                let terminal = terminals
                    .entry(from.to_owned())
                    .or_insert_with(|| Terminal {
                        position: positions[from],
                        links: Vec::new(),
                    });
                terminal.links.push((to.to_owned(), decikm));
            }
        };
        for edge in &rail.edges {
            connect(&edge.path[0], edge.path.last().unwrap(), edge.via_gc_km);
        }
        for edge in &water.edges {
            connect(&edge.from_node, &edge.to_node, edge.via_gc_km);
        }
        CommercialNetwork(terminals)
    })
}

impl CommercialNetwork {
    pub(crate) fn endpoint(&self, id: &str) -> Option<Position> {
        self.0.get(id).map(|terminal| terminal.position)
    }

    /// Minimize distance only. The existing Route.ports field carries the
    /// ordered terminal IDs here, including rail ends. Never used for vessel dispatch.
    pub(crate) fn route(&self, from: &str, to: &str) -> Option<Route> {
        if from == to || !self.0.contains_key(from) || !self.0.contains_key(to) {
            return None;
        }
        let mut queue = BTreeSet::from([(0_u64, from)]);
        let mut best = BTreeMap::from([(from, 0_u64)]);
        let mut previous = BTreeMap::new();
        while let Some((decikm, at)) = queue.pop_first() {
            if at == to {
                let mut ports = vec![at.to_owned()];
                let mut cursor = at;
                while cursor != from {
                    cursor = previous[cursor];
                    ports.push(cursor.to_owned());
                }
                ports.reverse();
                return Some(Route { ports, decikm });
            }
            for (next, weight) in &self.0[at].links {
                let next = next.as_str();
                let cost = decikm.checked_add(*weight)?;
                if let Some(&known) = best.get(next) {
                    if cost >= known {
                        continue;
                    }
                    queue.remove(&(known, next));
                }
                best.insert(next, cost);
                previous.insert(next, at);
                queue.insert((cost, next));
            }
        }
        None
    }
}
