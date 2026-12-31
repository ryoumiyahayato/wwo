//! Read-only opening map. A station reference is not a new stop, and a bend is
//! never a routing node. Keep one track per *canonical* segment, in its direction.
use super::{
    invalid, key, records, MapIdentityKind, MapRows, Maritime, NodeKind, River, Table,
    TransportMode, TransportNetwork, BASELINE, COMPACT, MAP_IDENTITIES, NAMED_RAIL, POSITIONS,
};
use crate::transport::map_data::distance_km;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const GEOMETRY: &[u8] = include_bytes!(
    "../../../../../data/alpha/historical_transport_network_1900/network_geometry.json"
);
// network_geometry.json:sea_basis names this as the authoritative via/approach table.
const SHIPPING: &[u8] =
    include_bytes!("../../../../../tools/world_map/wave1_c_shipping_audit_data.json");
type Point = [f64; 2];

#[derive(Deserialize)]
struct GeometryRows {
    schema_id: String,
    area_reference_points: BTreeMap<String, Point>,
    rail_via: BTreeMap<String, Vec<Point>>,
    river_via: BTreeMap<String, Vec<Point>>,
    river_gaps: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Rail {
    id: String,
    origin_point: Point,
    destination_point: Point,
}

#[derive(Deserialize)]
struct Shipping {
    schema_id: String,
    port_approaches: BTreeMap<String, Vec<Point>>,
    routes: BTreeMap<String, Passage>,
}

#[derive(Deserialize)]
struct Passage {
    origin_approach: Option<Vec<Point>>,
    destination_approach: Option<Vec<Point>>,
    via: Vec<Point>,
}

#[derive(Default)]
pub struct NetworkGeometry {
    /// Includes display-only area references. Never use those to draw domestic access.
    pub stations: BTreeMap<String, Point>,
    external_references: BTreeMap<String, String>,
    pub tracks: BTreeMap<String, Track>,
}

pub struct Track {
    /// Each piece stays on its own side of the date line; adjacent ends coincide on Earth.
    pub parts: Vec<Vec<Point>>,
}

impl Track {
    /// Spherical consumers use the seam vertex exactly once, preserving cumulative distance.
    pub fn globe_points(&self) -> impl Iterator<Item = Point> + '_ {
        self.parts
            .iter()
            .enumerate()
            .flat_map(|(i, piece)| piece.iter().copied().skip(usize::from(i > 0)))
    }
}

fn valid([lon, lat]: Point) -> bool {
    (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat) && [lon, lat] != [0., 0.]
}

fn split_dateline(points: &[Point]) -> Vec<Vec<Point>> {
    let mut parts = Vec::new();
    let mut piece = vec![points[0]];
    for &b in &points[1..] {
        let [x, y] = *piece.last().unwrap();
        if (b[0] - x).abs() > 180. {
            let edge = 180. * x.signum();
            // If a source vertex lies exactly on the seam, don't add a duplicate.
            if b[0] == -edge {
                piece.push([edge, b[1]]);
                continue;
            }
            let t = (edge - x) / (b[0] + 2. * edge - x);
            let latitude = y + t * (b[1] - y);
            if x != edge {
                piece.push([edge, latitude]);
            }
            if piece.len() > 1 {
                parts.push(piece);
            }
            piece = vec![[-edge, latitude]];
        }
        piece.push(b);
    }
    parts.push(piece);
    parts
}

impl TransportNetwork {
    /// Share immutable geographic data across scene and economic overlay rebuilds.
    /// Simulation-only worlds never materialize the map cache.
    pub fn map_geometry(&self) -> io::Result<&NetworkGeometry> {
        let cache = &self.catalogue.map_geometry;
        if let Some(value) = cache.get() {
            return Ok(value);
        }
        let value = NetworkGeometry::load(self)?;
        Ok(cache.get_or_init(|| value))
    }
}

impl NetworkGeometry {
    /// Resolve an operating ID without changing its routing or booking identity.
    pub fn station(&self, id: &str) -> Option<(&str, Point)> {
        let physical = self.external_references.get(id).map_or(id, String::as_str);
        self.stations
            .get_key_value(physical)
            .map(|(id, &point)| (id.as_str(), point))
    }

    fn load(network: &TransportNetwork) -> io::Result<Self> {
        let mut result = Self::default();
        if network.catalogue.domestic.is_empty() {
            return Ok(result); // Prototype maps have no opening catalogue.
        }
        let mut rows: GeometryRows = serde_json::from_slice(GEOMETRY)?;
        let mut shipping: Shipping = serde_json::from_slice(SHIPPING)?;
        if rows.schema_id != "historical_transport_geometry_1900_v1"
            || shipping.schema_id != "wave1_c_shipping_audit_v1"
        {
            return Err(invalid("unknown opening transport geometry schema"));
        }
        // Only active endpoint IDs, excluding retired domestic links and detached identities.
        let mut external = BTreeSet::new();
        for edge in network.segments() {
            for id in [&edge.from, &edge.to] {
                if result.stations.contains_key(id) {
                    continue;
                }
                let point = rows
                    .area_reference_points
                    .get(id)
                    .copied()
                    .or_else(|| network.node_coordinates(id));
                if point.is_none()
                    && edge.mode == TransportMode::Domestic
                    && id.starts_with("hub:external:")
                {
                    external.insert(id);
                    continue;
                }
                let point = point
                    .filter(|&p| valid(p))
                    .ok_or_else(|| invalid(format!("invalid station coordinates: {id}")))?;
                result.stations.insert(id.clone(), point);
            }
        }

        // bind_external runs before AND after named rail import. An early external-only
        // access ID can survive beside a later scoped station. Resolve a unique named
        // city for display only; never invent coordinates, jurisdiction or an extra edge.
        for id in external {
            let slug = id.strip_prefix("hub:external:").unwrap();
            let mut candidates = result.stations.keys().filter(|other| {
                network
                    .node(other)
                    .is_some_and(|node| node.kind == NodeKind::City)
                    && network.unit_at(other).is_some()
                    && network
                        .node_label(other)
                        .is_some_and(|label| key(label) == slug)
            });
            let (Some(city), None) = (candidates.next(), candidates.next()) else {
                return Err(invalid(format!(
                    "missing or ambiguous external gateway: {id}"
                )));
            };
            result.external_references.insert(id.clone(), city.clone());
        }

        for rail in serde_json::from_slice::<Vec<Rail>>(NAMED_RAIL)? {
            let via = rows
                .rail_via
                .remove(&rail.id)
                .ok_or_else(|| invalid(format!("missing rail geometry: {}", rail.id)))?;
            result.insert(
                network,
                &rail.id,
                TransportMode::Rail,
                rail.origin_point,
                via,
                rail.destination_point,
            )?;
        }

        let table: Table = serde_json::from_slice(COMPACT)?;
        for river in records::<River>(table.river_field_order, table.river_rows)? {
            for (i, _) in river.hubs.windows(2).enumerate() {
                let id = format!("{}:{i}", river.corridor_id);
                if rows.river_gaps.remove(&id).is_some() {
                    if network.segment(&id).is_some() {
                        return Err(invalid(format!("navigable segment in recorded gap: {id}")));
                    }
                    continue;
                }
                let edge = network
                    .segment(&id)
                    .ok_or_else(|| invalid(format!("unbound river reach: {id}")))?;
                let via = rows
                    .river_via
                    .remove(&id)
                    .ok_or_else(|| invalid(format!("missing river geometry: {id}")))?;
                result.insert(
                    network,
                    &id,
                    TransportMode::InlandWaterway,
                    result.stations[&edge.from],
                    via,
                    result.stations[&edge.to],
                )?;
            }
        }

        let ports = port_positions()?;
        let endpoint = |port: &str, unit: &str| {
            ports
                .get(&key(port))
                .copied()
                .or_else(|| {
                    // Ports not in the place or gateway tables are scoped capitals.
                    let capital = network.capital_node(unit)?;
                    if key(network.node_label(capital)?) != key(port) {
                        return None;
                    }
                    rows.area_reference_points
                        .get(network.area_node(unit)?)
                        .copied()
                })
                .ok_or_else(|| invalid(format!("unknown maritime endpoint: {unit}/{port}")))
        };
        for sea in records::<Maritime>(table.maritime_field_order, table.maritime_rows)? {
            let id = &sea.corridor_id;
            let route = shipping
                .routes
                .remove(id)
                .filter(|r| !r.via.is_empty())
                .ok_or_else(|| invalid(format!("missing shipping geometry: {id}")))?;
            // Approaches face outwards. An explicit empty override is significant.
            let mut via = route
                .origin_approach
                .or_else(|| shipping.port_approaches.get(&sea.origin_port).cloned())
                .unwrap_or_default();
            via.extend(route.via);
            if let Some(arrival) = route
                .destination_approach
                .as_ref()
                .or_else(|| shipping.port_approaches.get(&sea.destination_port))
            {
                via.extend(arrival.iter().rev().copied());
            }
            result.insert(
                network,
                id,
                TransportMode::Shipping,
                endpoint(&sea.origin_port, &sea.origin_entity_id)?,
                via,
                endpoint(&sea.destination_port, &sea.destination_entity_id)?,
            )?;
        }
        if let Some(edge) = network.segment(super::susu::SEA) {
            result.insert(network, &edge.id, TransportMode::Shipping, result.stations[&edge.from],
                super::susu::VIA.to_vec(), result.stations[&edge.to])?;
        }
        if !shipping.routes.is_empty()
            || !rows.rail_via.is_empty()
            || !rows.river_via.is_empty()
            || !rows.river_gaps.is_empty()
            || rows.area_reference_points.len() != network.catalogue.domestic.len()
            || rows
                .area_reference_points
                .keys()
                .any(|id| !result.stations.contains_key(id))
        {
            return Err(invalid("orphaned transport geometry"));
        }
        Ok(result)
    }

    fn insert(
        &mut self,
        network: &TransportNetwork,
        id: &str,
        mode: TransportMode,
        origin: Point,
        mut via: Vec<Point>,
        destination: Point,
    ) -> io::Result<()> {
        let edge = network
            .segment(id)
            .filter(|edge| edge.mode == mode)
            .ok_or_else(|| invalid(format!("unbound {mode:?} geometry: {id}")))?;
        if via.is_empty() || self.tracks.contains_key(&edge.id) {
            return Err(invalid(format!("empty or duplicate geometry: {id}")));
        }
        via.insert(0, origin);
        via.push(destination);
        if via.iter().any(|&p| !valid(p)) {
            return Err(invalid(format!("invalid coordinates: {id}")));
        }
        // A named service can alias an existing bidirectional leg in reverse order.
        let a = self.stations[&edge.from];
        let b = self.stations[&edge.to];
        if distance_km(origin, b) + distance_km(destination, a)
            < distance_km(origin, a) + distance_km(destination, b)
        {
            via.reverse();
        }
        let parts = split_dateline(&via);
        if parts.iter().any(|part| {
            part.len() < 2
                || part
                    .windows(2)
                    .any(|w| (w[0][0] - w[1][0]).abs() > 180. || distance_km(w[0], w[1]) <= 0.001)
        }) {
            return Err(invalid(format!("degenerate segment: {id}")));
        }
        self.tracks.insert(edge.id.clone(), Track { parts });
        Ok(())
    }
}

// Match the audit's precedence: explicit gateways, dated map places, scoped capitals.
fn port_positions() -> io::Result<BTreeMap<String, Point>> {
    #[derive(Deserialize)]
    struct Positions {
        positions: Vec<(String, String, Point)>,
    }
    let rows: MapRows = serde_json::from_slice(MAP_IDENTITIES)?;
    let mut ports = BTreeMap::new();
    for (_, name, _, point, kind, from, to, _) in rows.places {
        if kind == MapIdentityKind::Place && from.as_str() <= BASELINE && BASELINE < to.as_str() {
            ports.insert(key(&name), point);
        }
    }
    for (name, _, point) in serde_json::from_slice::<Positions>(POSITIONS)?.positions {
        ports.insert(key(&name), point);
    }
    Ok(ports)
}
