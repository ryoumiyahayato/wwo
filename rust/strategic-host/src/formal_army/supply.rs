//! Strategic game supply. Distribution within a district uses connected 5 km land
//! cells under one controller. Crossing into allied territory uses a formal
//! rail or shipping service whose terminals remain under friendly control.
use super::{board::Sites, *};
use crate::{
    formal_bootstrap::organization_diplomacy::TreatyKind,
    military_grid::{MilitaryBand, GRID_EARTH_RADIUS_M},
    transport::{NodeKind, TransportMode},
};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Clone, Copy)]
struct Stop {
    cell: MilitaryCell,
    district: AdminId,
}

#[derive(Default)]
pub(super) struct SupplyNetwork {
    nodes: BTreeMap<String, Stop>,
    stations: BTreeMap<AdminId, Vec<String>>,
    station_cells: BTreeMap<MilitaryCell, Option<AdminId>>,
    incoming: BTreeMap<String, Vec<(String, String, TransportMode)>>,
    land_stops: BTreeMap<MilitaryCell, Vec<String>>,
}

impl SupplyNetwork {
    pub(super) fn strategic_terminals<'a>(&'a self, w:&'a InitialWorld)
        -> impl Iterator<Item=(MilitaryCell,AdminId,bool)> + 'a {
        self.nodes.iter().map(move |(key, stop)| (stop.cell,stop.district,
            w.transport.network().node(key).is_some_and(|n| n.kind==NodeKind::Port)))
    }
    pub(super) fn new(w: &InitialWorld) -> Self {
        let net = w.transport.network();
        let mut graph = Self::default();
        for edge in net.segments().filter(|s| {
            matches!(
                s.mode,
                TransportMode::Rail | TransportMode::PortTransfer | TransportMode::Shipping
            )
        }) {
            graph.incoming.entry(edge.from.clone()).or_default();
            graph.incoming.entry(edge.to.clone()).or_default().push((
                edge.id.clone(),
                edge.from.clone(),
                edge.mode,
            ));
            if edge.bidirectional {
                graph.incoming.entry(edge.from.clone()).or_default().push((
                    edge.id.clone(),
                    edge.to.clone(),
                    edge.mode,
                ));
            }
        }
        for id in graph.incoming.keys() {
            let Some(point) = w.place_coordinates(id) else {
                continue;
            };
            let Some(cell) = w.world_military_cell_at(point, 5) else {
                continue;
            };
            // A terminal in harbour water can use the district of its explicit
            // land-side handling station. A national population pool cannot bind it.
            let district = w
                .administrative_opening
                .station_district(net, id)
                .or_else(|| {
                    if net.node(id)?.kind != NodeKind::Port {
                        return None;
                    }
                    graph.incoming[id].iter().find_map(|(_, station, mode)| {
                        (*mode == TransportMode::PortTransfer)
                            .then(|| {
                                w.administrative_opening
                                    .district_for_place(station, w.place_coordinates(station))
                            })
                            .flatten()
                    })
                });
            if let Some(district) = district {
                graph.nodes.insert(id.clone(), Stop { cell, district });
                if net.node(id).is_some_and(|n| n.kind != NodeKind::Port) {
                    graph
                        .station_cells
                        .entry(cell)
                        .and_modify(|d| {
                            if *d != Some(district) {
                                *d = None;
                            }
                        })
                        .or_insert(Some(district));
                    graph.land_stops.entry(cell).or_default().push(id.clone());
                    graph.stations.entry(district).or_default().push(id.clone());
                }
            }
        }
        graph
    }
}

impl InitialWorld {
    /// Static corridors with two resolved military stops, independent of
    /// any army's access rights, current shipments or procurement decisions.
    pub fn military_supply_segments(&self) -> BTreeSet<String> {
        let graph = SupplyNetwork::new(self);
        let mut segments = BTreeSet::new();
        for (to, incoming) in graph.incoming {
            if !graph.nodes.contains_key(&to) { continue; }
            for (id, from, _) in incoming {
                if graph.nodes.contains_key(&from) {
                    segments.insert(id);
                }
            }
        }
        segments
    }
}

// Across a six-degree meridian the two bands have equal northing and
// opposite easting. Only clipped cells intersecting the seam share a side.
fn legacy_seam_neighbor(cell: MilitaryCell) -> Option<MilitaryCell> {
    let [west, south, east, north] = cell.bounds_m();
    let edge = |y: f64| {
        GRID_EARTH_RADIUS_M * ((y / GRID_EARTH_RADIUS_M).cos() * 3_f64.to_radians().tan()).atan()
    };
    let far = edge(south.abs().max(north.abs()));
    let near = edge(0_f64.clamp(south, north));
    let (lo, hi) = if cell.east >= 0 {
        (west, east)
    } else {
        (-east, -west)
    };
    if near <= lo || far >= hi {
        return None;
    }
    let [left, _, right, _] = cell.band?.geographic_bounds()?;
    let across = if cell.east >= 0 {
        right + 0.01
    } else {
        left - 0.01
    };
    let band = MilitaryBand::at([(across + 180.).rem_euclid(360.) - 180., 0.])?;
    Some(MilitaryCell {
        band: Some(band),
        east: -cell.east - 1,
        ..cell
    })
}

fn supply_neighbors(cell: MilitaryCell) -> impl Iterator<Item = MilitaryCell> {
    let edge = (cell.topology() == GridTopology::EdgeV2).then(|| cell.edge_neighbors());
    let legacy = edge.is_none().then(|| cell.same_band_neighbors());
    edge.into_iter().flatten().flatten()
        .chain(legacy.into_iter().flatten().flatten())
        .chain(legacy.and_then(|_| legacy_seam_neighbor(cell)))
}

fn grid_distance(from: MilitaryCell, to: MilitaryCell) -> u32 {
    if from.topology() == GridTopology::Legacy && from.band == to.band {
        return from.north.abs_diff(to.north) + from.east.abs_diff(to.east);
    }
    let [x, y] = from.center_lon_lat();
    let [lon, lat] = to.center_lon_lat();
    let dx = ((x - lon + 180.).rem_euclid(360.) - 180.) * lat.to_radians().cos();
    (dx.hypot(y - lat) * 111. / 5.) as u32
}

struct SupplySearch<'a> {
    sites: &'a Sites,
    world: &'a InitialWorld,
    owner: &'a str,
    enemies: Vec<MilitaryCell>,
}

impl SupplySearch<'_> {
    fn controller(&self, district: AdminId) -> Option<&str> {
        self.world.supply_controller(district)
    }

    fn friendly(&self, district: AdminId) -> bool {
        self.controller(district).is_some_and(|other| {
            other == self.owner
                || self
                    .world
                    .bilateral_relation(self.owner, other)
                    .is_some_and(|r| r.treaty_index(TreatyKind::Alliance, self.owner).is_some())
        })
    }

    fn occupied(&self, cell: MilitaryCell) -> bool {
        self.enemies.iter().any(|&enemy| same_space(enemy, cell))
    }

    fn district(&self, cell: MilitaryCell) -> Option<AdminId> {
        self.world
            .administrative_opening
            .district_at(cell.interior_point()?)
            .or_else(|| self.sites.supply_cells.get(&cell).copied().flatten())
    }

    // A railway must have a continuous friendly hinterland between its
    // registered stations. The source provides no track geometry between them.
    fn land(&self, from: Stop, to: Stop) -> bool {
        if self.occupied(from.cell)
            || self.occupied(to.cell)
            || !self.friendly(from.district)
            || !self.friendly(to.district)
        {
            return false;
        }
        if from.cell == to.cell {
            return true;
        }
        let distance = |cell: MilitaryCell| grid_distance(cell, to.cell);
        let mut frontier = BinaryHeap::from([Reverse((distance(from.cell), from.cell))]);
        let mut seen = BTreeSet::from([from.cell]);
        while let Some(Reverse((_, cell))) = frontier.pop() {
            for next in supply_neighbors(cell) {
                if !seen.insert(next) || self.occupied(next) {
                    continue;
                }
                if next == to.cell {
                    return true;
                }
                if self.district(next).is_some_and(|d| self.friendly(d)) {
                    frontier.push(Reverse((distance(next), next)));
                }
            }
        }
        false
    }

    fn open(&self, edge: &str) -> bool {
        self.world.naval_segment_open(self.owner, edge) && self.world
            .transport
            .network()
            .availability(edge)
            .is_some_and(|a| a.open && a.capacity_units > 0)
    }

    fn shipping_allowed(&self, from: Stop, to: Stop) -> bool {
        // Port access is checked by the caller; each sea edge passes open(),
        // which consults actual fleet control for this army's government.
        self.controller(from.district).is_some() && self.controller(to.district).is_some()
    }

    fn usable_harbour(&self, port: &str, controller: &str) -> bool {
        self.sites.supply.incoming[port]
            .iter()
            .any(|(edge, city, mode)| {
                *mode == TransportMode::PortTransfer
                    && self.open(edge)
                    && self.sites.supply.nodes.get(city).is_some_and(|land| {
                        self.controller(land.district) == Some(controller)
                            && !self.occupied(land.cell)
                    })
            })
    }

    fn local_port_source(&self, port: &str, here: Stop) -> bool {
        if self.controller(here.district) != Some(self.owner)
            || !self.usable_harbour(port, self.owner)
        {
            return false;
        }
        self.sites.supply.incoming[port]
            .iter()
            .any(|(edge, remote, mode)| {
                if *mode != TransportMode::Shipping || !self.open(edge) {
                    return false;
                }
                let Some(&other) = self.sites.supply.nodes.get(remote) else {
                    return false;
                };
                self.controller(other.district).is_some_and(|controller| {
                    !self.world.at_war(self.owner, controller)
                        && !self.occupied(other.cell)
                        && self.usable_harbour(remote, controller)
                        && self.shipping_allowed(other, here)
                })
            })
    }

    fn connected(&self, start: Stop, home: Option<Stop>, capital: Option<Stop>, exact: bool) -> bool {
        let graph = &self.sites.supply;
        let sources: Vec<_> = [home, capital]
            .into_iter()
            .flatten()
            .filter(|s| self.controller(s.district) == Some(self.owner) && !self.occupied(s.cell))
            .collect();
        if self.controller(start.district) == Some(self.owner)
            && sources.iter().any(|s| s.cell == start.cell)
        {
            return true;
        }
        let mut goals = BTreeMap::<&str, BTreeSet<MilitaryCell>>::new();
        for (id, stations) in &graph.stations {
            let Some(owner) = self.controller(*id).filter(|_| self.friendly(*id)) else {
                continue;
            };
            goals
                .entry(owner)
                .or_default()
                .extend(stations.iter().map(|s| graph.nodes[s].cell));
        }
        goals
            .entry(self.owner)
            .or_default()
            .extend(sources.iter().map(|s| s.cell));
        let mut seen_nodes = BTreeSet::<&str>::new();
        let mut terminals = VecDeque::<&str>::new();
        let mut visited = BTreeSet::new();
        let mut land = BinaryHeap::new();
        let mut rail_passable = BTreeMap::new();
        let mut add_land =
            |land: &mut BinaryHeap<_>,
             stop: Stop,
             goals: &BTreeMap<&str, BTreeSet<MilitaryCell>>| {
                let Some(controller) = self.controller(stop.district) else {
                    return;
                };
                let Some(targets) = goals.get(controller).filter(|s| !s.is_empty()) else {
                    return;
                };
                if !visited.insert((stop.cell, controller)) || self.occupied(stop.cell) {
                    return;
                }
                let distance = targets
                    .iter()
                    .map(|&cell| grid_distance(stop.cell, cell))
                    .min()
                    .unwrap();
                land.push(Reverse((distance, stop.cell, stop.district)));
            };
        add_land(&mut land, start, &goals);
        while !terminals.is_empty() || !land.is_empty() {
            if let Some(id) = terminals.pop_front() {
                let here = graph.nodes[id];
                if self
                    .world
                    .transport
                    .network()
                    .node(id)
                    .is_some_and(|n| n.kind == NodeKind::Port)
                {
                    if !exact && self.local_port_source(id, here) {
                        return true;
                    }
                } else {
                    add_land(&mut land, here, &goals);
                }
                for (edge, prev, mode) in &graph.incoming[id] {
                    if !self.open(edge) {
                        continue;
                    }
                    let Some(upstream) = graph.nodes.get(prev).copied() else {
                        continue;
                    };
                    if !self.friendly(upstream.district) || self.occupied(upstream.cell) {
                        continue;
                    }
                    if *mode == TransportMode::Shipping {
                        if !self.shipping_allowed(upstream, here) {
                            continue;
                        }
                        // An operable sea leg proves the approach to either end.
                        // No return service is required on a one-way route.
                        for (port, stop) in [(id, here), (prev.as_str(), upstream)] {
                            if !exact && self.controller(stop.district) == Some(self.owner)
                                && self.usable_harbour(port, self.owner)
                            {
                                return true;
                            }
                        }
                    }
                    if seen_nodes.contains(prev.as_str()) {
                        continue;
                    }
                    if *mode == TransportMode::Rail
                        && !*rail_passable
                            .entry(edge)
                            .or_insert_with(|| self.land(upstream, here))
                    {
                        continue;
                    }
                    seen_nodes.insert(prev.as_str());
                    terminals.push_back(prev);
                }
                continue;
            }
            let Some(Reverse((_, cell, district))) = land.pop() else {
                break;
            };
            let controller = self.controller(district).unwrap();
            let remaining = goals.get_mut(controller).unwrap();
            if remaining.remove(&cell) {
                if controller == self.owner && sources.iter().any(|s| s.cell == cell) {
                    return true;
                }
                for id in graph.land_stops.get(&cell).into_iter().flatten() {
                    if self.controller(graph.nodes[id].district) == Some(controller)
                        && seen_nodes.insert(id)
                    {
                        terminals.push_back(id);
                    }
                }
            }
            if remaining.is_empty() {
                continue;
            }
            for next in supply_neighbors(cell) {
                // Named land-side stops and sources can lie on a quay in the
                // raster. Admit the exact terminal cell only for its controller.
                let endpoint = goals[controller].contains(&next);
                let candidate = self
                    .district(next)
                    .filter(|d| self.controller(*d) == Some(controller))
                    .or_else(|| endpoint.then_some(district));
                if let Some(district) = candidate {
                    add_land(
                        &mut land,
                        Stop {
                            cell: next,
                            district,
                        },
                        &goals,
                    );
                }
            }
        }
        false
    }
}

impl Sites {
    pub(super) fn procurement_sources(&self, world: &InitialWorld, army: &StrategicArmy) -> Vec<(String, String, bool)> {
        let Some(cell) = world.world_military_cell_at(army.point, 5) else { return Vec::new() };
        let search = SupplySearch { sites: self, world, owner: &army.government,
            enemies: world.armies().iter().filter(|(id,a)| !world.army_unavailable_for_land(id)
                && a.strength > 0 && world.at_war(&army.government, &a.government)
                && world.home_commands_army(a)).map(|(_,a)| a.cell).collect() };
        let district = self.supply.station_cells.get(&cell).copied().flatten()
            .or_else(|| world.administrative_opening.district_at(army.point))
            .or_else(|| self.supply_cells.get(&cell).copied().flatten());
        let Some(district) = district.filter(|d| search.friendly(*d)) else { return Vec::new() };
        if search.occupied(cell) { return Vec::new(); }
        let mut candidates = Vec::new();
        // Each source must itself be reachable: connectivity to an unrelated harbour
        // cannot authorize withdrawal from a remote national stockpile.
        for (place, &d) in &world.administrative_opening.places {
            if search.controller(d) != Some(&army.government) { continue; }
            let Some(point) = world.place_coordinates(place) else { continue };
            let Some(source_cell) = world.world_military_cell_at(point, 5) else { continue };
            let Some(unit) = world.market_unit_at(place) else { continue };
            candidates.push((grid_distance(cell, source_cell), place, unit, Stop { cell: source_cell, district: d }));
        }
        candidates.sort_by(|a,b| (a.0,a.1).cmp(&(b.0,b.1)));
        let mut seen = BTreeSet::new();
        let mut sources = Vec::new();
        for (_, place, unit, source) in candidates {
            let center = world.stock_center(unit, place);
            if seen.contains(&center) || !search.connected(Stop { cell, district }, Some(source), None, true) { continue; }
            seen.insert(center.clone());
            let rail = self.supply.stations.get(&district).into_iter().flatten().any(|id|
                self.supply.incoming[id].iter().any(|(edge,_,mode)| *mode == TransportMode::Rail && search.open(edge)));
            sources.push((unit.into(), center, rail));
            if sources.len() == 4 { break; }
        }
        sources
    }

    pub(super) fn army_supplied(&self, world: &InitialWorld, army: &StrategicArmy) -> bool {
        self.army_supplied_excluding(world, army, None)
    }

    pub(super) fn army_supplied_excluding(&self, world: &InitialWorld, army: &StrategicArmy, exclude: Option<&str>) -> bool {
        self.trace_army_supply(world,army,|id|exclude==Some(id))
    }

    pub(super) fn trace_army_supply(&self, world:&InitialWorld, army:&StrategicArmy, exclude:impl Fn(&str)->bool)->bool {
        let Some(cell) = world.world_military_cell_at(army.point, 5) else {
            return false;
        };
        let search = SupplySearch {
            sites: self,
            world,
            owner: &army.government,
            enemies: world
                .armies()
                .iter()
                .filter(|(id,a)| !exclude(id) && !world.army_unavailable_for_land(id)
                    && a.strength > 0 && world.at_war(&army.government, &a.government)
                    && world.home_commands_army(a))
                .map(|(_,a)| a.cell)
                .collect(),
        };
        let district = self
            .supply
            .station_cells
            .get(&cell)
            .copied()
            .flatten()
            .or_else(|| world.administrative_opening.district_at(army.point))
            .or_else(|| self.supply_cells.get(&cell).copied().flatten());
        let Some(district) = district else {
            return false;
        };
        if !search.friendly(district) || search.occupied(cell) {
            return false;
        }
        let place = |id: &str| {
            let point = world.place_coordinates(id)?;
            Some(Stop {
                cell: world.world_military_cell_at(point, 5)?,
                district: world
                    .administrative_opening
                    .district_for_place(id, Some(point))?,
            })
        };
        let capital = world
            .political_organization(&army.government)
            .and_then(|o| o.opening_polity_id.as_deref())
            .and_then(|p| p.strip_prefix("state:"))
            .and_then(|p| world.transport.network().capital_node(p))
            .and_then(place);
        search.connected(
            Stop { cell, district },
            place(&army.recruiting_place),
            capital,
            false,
        )
    }
}

#[cfg(test)]
#[path = "supply_tests.rs"]
mod tests;
