//! Country statistics describe aggregate access. Named corridors supply rail edges.
pub mod geometry;
mod local_stations;
mod baku;
mod black_sea;
mod donbas;
mod rangoon;
pub(super) mod susu;
mod assam;

pub(crate) const BLACK_SEA: &str = "sea:ge_batumi__tr_istanbul";
pub(super) const BATUM_PORT: &str = "water:russian_empire:batumi";

use super::{
    NodeKind, SegmentProfile, TransportMode, TransportNetwork, TransportNode, TransportSegment,
};
use super::profile_history::{HistoricalProfile, ProfileVersion};
use crate::formal_bootstrap::WorldSources;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const COMPACT: &[u8] = include_bytes!(
    "../../../../data/alpha/historical_transport_network_1900/transport_compact.json"
);
const MARITIME_FEEDERS: &[u8] = include_bytes!(
    "../../../../data/alpha/historical_transport_network_1900/maritime_feeders_1900.json"
);
const POSITIONS: &[u8] = include_bytes!(
    "../../../../data/alpha/historical_transport_network_1900/gateway_positions.json"
);
const RIVER_BINDINGS: &[u8] = include_bytes!(
    "../../../../data/alpha/historical_transport_network_1900/river_hub_bindings.json"
);
const MAP_IDENTITIES: &[u8] =
    include_bytes!("../../../../data/alpha/historical_transport_network_1900/map_identities.json");
const BASELINE: &str = "1900-01-01";
const RAIL: &[u8] = include_bytes!(
    "../../../../data/alpha/historical_transport_network_1900/international_rail.json"
);
const NAMED_RAIL: &[u8] = include_bytes!(
    "../../../../data/alpha/historical_transport_network_1900/named_rail.json"
);

type PlaceRow = (
    String,
    String,
    String,
    [f64; 2],
    MapIdentityKind,
    String,
    String,
    Option<String>,
);

#[derive(Deserialize)]
struct MapRows {
    places: Vec<PlaceRow>,
    polities: Vec<(String, String, MapIdentityKind, String, String)>,
}

pub(crate) fn opening_place_jurisdictions() -> io::Result<BTreeMap<String, String>> {
    let rows: MapRows = serde_json::from_slice(MAP_IDENTITIES)?;
    Ok(rows.places.into_iter().filter_map(|(id, _, _, _, kind, from, to, polity)| {
        (kind == MapIdentityKind::Place && from.as_str() <= BASELINE && BASELINE < to.as_str())
            .then_some(polity).flatten().map(|polity| (id, polity))
    }).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkLayer {
    Detailed,
    Domestic,
    Maritime,
    River,
    Transfer,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeCoverage {
    Unknown,
    Unrefined,
    Connected,
    Impassable,
}

#[derive(Debug, Clone)]
pub struct SegmentEvidence {
    pub layer: NetworkLayer,
    pub source: String,
    /// Opening calibration. A missing retirement date continues with the world's operating state.
    pub as_of: &'static str,
    pub opened_on: Option<String>,
    pub confidence_bp: Option<u32>,
}
impl SegmentEvidence {
    pub fn applies_on(&self, iso_date: &str) -> bool {
        iso_date >= self.opened_on.as_deref().unwrap_or(self.as_of)
    }
}

#[derive(Debug, Deserialize)]
pub struct DomesticStatistics {
    pub entity_id: String,
    pub rail_route_km: u32,
    pub rail_lower_km: u32,
    pub rail_upper_km: u32,
    pub waterway_km: u32,
    pub port_capacity_index: u32,
    pub merchant_shipping_index: u32,
    pub network_class: String,
    pub confidence_bp: u32,
    pub gateway_ports: Vec<String>,
}
#[derive(Deserialize)]
struct Maritime {
    corridor_id: String,
    origin_port: String,
    destination_port: String,
    origin_entity_id: String,
    destination_entity_id: String,
    duration_days: u32,
    capacity_index: u32,
    mode: String,
    confidence_bp: u32,
}
#[derive(Deserialize)]
struct River {
    corridor_id: String,
    entity_ids: Vec<String>,
    hubs: Vec<String>,
    capacity_index: u32,
    seasonality_bp: u32,
}
#[derive(Deserialize)]
struct Table {
    schema_id: String,
    domestic_field_order: Vec<String>,
    domestic_rows: Vec<Vec<Value>>,
    maritime_field_order: Vec<String>,
    maritime_rows: Vec<Vec<Value>>,
    river_field_order: Vec<String>,
    river_rows: Vec<Vec<Value>>,
}
fn records<T: DeserializeOwned>(fields: Vec<String>, rows: Vec<Vec<Value>>) -> io::Result<Vec<T>> {
    if fields.iter().collect::<BTreeSet<_>>().len() != fields.len() {
        return Err(invalid("duplicate transport column"));
    }
    rows.into_iter()
        .map(|row| {
            if row.len() != fields.len() {
                return Err(invalid("incomplete transport record"));
            }
            let object = fields.iter().cloned().zip(row).collect();
            Ok(serde_json::from_value(Value::Object(object))?)
        })
        .collect()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapIdentityKind {
    Place,
    Reference,
    Polity,
    DisplayPolity,
}

pub struct MapIdentity {
    pub kind: MapIdentityKind,
    pub from_date: String,
    pub to_date_exclusive: String,
}
impl MapIdentity {
    pub fn applies_on(&self, date: &str) -> bool {
        self.from_date.as_str() <= date && date < self.to_date_exclusive.as_str()
    }
}

#[derive(Default)]
pub(super) struct Catalogue {
    map_geometry: std::sync::OnceLock<geometry::NetworkGeometry>,
    nodes: BTreeMap<String, NodeRecord>,
    map_identities: BTreeMap<String, MapIdentity>,
    map_targets: BTreeMap<String, String>,
    no_transport_evidence: BTreeSet<String>,
    notes: BTreeMap<String, Vec<String>>,
    river_gaps: BTreeMap<(String, String), (NodeCoverage, String)>,
    population_nodes: BTreeSet<String>,
    population_parents: BTreeMap<String, String>,
    population_at: BTreeMap<String, String>,
    areas: BTreeMap<String, String>,
    capitals: BTreeMap<String, String>,
    domestic: BTreeMap<String, DomesticStatistics>,
    evidence: BTreeMap<String, SegmentEvidence>,
    pub(super) former_profiles: BTreeMap<String, Vec<HistoricalProfile>>,
    pub(super) retired_access: BTreeSet<String>,
}
struct NodeRecord {
    label: String,
    unit: Option<String>,
    point: Option<[f64; 2]>,
}
impl Catalogue {
    pub(super) fn remember_profile(&mut self, id: String, historical: HistoricalProfile) {
        let versions = self.former_profiles.entry(id).or_default();
        if !versions.contains(&historical) { versions.push(historical); }
    }

    pub(super) fn has_historical_profile(&self, id: &str, profile: SegmentProfile, prototype_only: bool) -> bool {
        self.former_profiles.get(id).is_some_and(|versions| versions.iter().any(|old|
            old.profile == profile && old.prototype_only == prototype_only))
    }

    pub(super) fn known(&self, id: &str) -> bool {
        self.nodes.contains_key(id)
    }
}

impl TransportNetwork {
    pub fn area_node(&self, unit: &str) -> Option<&str> {
        self.catalogue.areas.get(unit).map(String::as_str)
    }
    /// Stable identity for a formal root or partition. Coverage reports whether it can be routed.
    pub fn population_node(&self, unit: &str) -> Option<&str> {
        self.catalogue
            .population_nodes
            .get(unit)
            .map(String::as_str)
            .or_else(|| self.area_node(unit))
    }
    pub fn population_parent<'a>(&'a self, unit: &str) -> Option<&'a str> {
        self.catalogue
            .population_parents
            .get(unit)
            .map(String::as_str)
            .or_else(|| {
                self.catalogue
                    .areas
                    .get_key_value(unit)
                    .map(|(key, _)| key.as_str())
            })
    }
    pub fn population_at(&self, id: &str) -> Option<&str> {
        self.catalogue
            .population_at
            .get(id)
            .or_else(|| {
                self.routing_node(id)
                    .and_then(|key| self.catalogue.population_at.get(key))
            })
            .map(String::as_str)
            .or_else(|| self.unit_at(id))
    }
    pub fn capital_node(&self, polity: &str) -> Option<&str> {
        self.catalogue.capitals.get(polity).map(String::as_str)
    }
    pub(crate) fn market_capital(&self, unit: &str) -> Option<&str> {
        match unit {
            "kingdom_of_bhutan" => Some("hub:kingdom_of_bhutan:punakha"),
            "moroccan_sultanate" => Some("hub:moroccan_sultanate:fez"),
            _ => self.capital_node(unit),
        }
    }
    pub fn map_identities(&self) -> impl Iterator<Item = (&str, &MapIdentity)> {
        self.catalogue
            .map_identities
            .iter()
            .map(|(k, v)| (k.as_str(), v))
    }
    pub fn notes_at<'a>(&'a self, id: &str) -> impl Iterator<Item = &'a str> {
        let target = self.routing_node(id).filter(|&key| key != id);
        self.catalogue
            .notes
            .get(id)
            .into_iter()
            .chain(target.and_then(|key| self.catalogue.notes.get(key)))
            .flatten()
            .map(String::as_str)
    }
    /// Named river reaches with a documented obstacle or an unidentified endpoint.
    pub fn river_gap(&self, a: &str, b: &str) -> Option<(NodeCoverage, &str)> {
        let a = self.routing_node(a)?;
        let b = self.routing_node(b)?;
        self.catalogue
            .river_gaps
            .get(&(a.min(b).into(), a.max(b).into()))
            .map(|(s, n)| (*s, n.as_str()))
    }
    pub fn routing_node(&self, id: &str) -> Option<&str> {
        if let Some(hub) = self.catalogue.map_targets.get(id) {
            return Some(hub);
        }
        if let Some(capital) = id.strip_prefix("state:").and_then(|p| self.capital_node(p)) {
            return Some(capital);
        }
        self.node(id).map(|n| n.id.as_str())
    }
    pub fn unit_at(&self, node: &str) -> Option<&str> {
        self.catalogue
            .nodes
            .get(node)
            .and_then(|record| record.unit.as_deref())
            .or_else(|| {
                self.catalogue
                    .nodes
                    .get(self.routing_node(node)?)?
                    .unit
                    .as_deref()
            })
    }
    pub fn node_label(&self, node: &str) -> Option<&str> {
        Some(&self.catalogue.nodes.get(&self.node(node)?.id)?.label)
    }
    pub fn node_coordinates(&self, node: &str) -> Option<[f64; 2]> {
        self.catalogue
            .nodes
            .get(node)
            .and_then(|n| n.point)
            .or_else(|| {
                self.catalogue
                    .nodes
                    .get(self.routing_node(node)?)
                    .and_then(|n| n.point)
            })
    }
    pub fn evidence(&self, segment: &str) -> Option<&SegmentEvidence> {
        self.catalogue.evidence.get(&self.segment(segment)?.id)
    }
    pub fn domestic_statistics(&self, unit: &str) -> Option<&DomesticStatistics> {
        self.catalogue.domestic.get(unit)
    }
    pub fn coverage(&self, id: &str) -> NodeCoverage {
        let Some(&index) = self.routing_node(id).and_then(|key| self.node_ids.get(key)) else {
            return NodeCoverage::Unknown;
        };
        if self.catalogue.no_transport_evidence.contains(id) {
            return NodeCoverage::Unknown;
        }
        let arcs = &self.outgoing[index];
        if arcs.is_empty() {
            NodeCoverage::Unrefined
        } else if arcs
            .iter()
            .any(|arc| self.availability[arc.segment].supports(1))
        {
            NodeCoverage::Connected
        } else {
            NodeCoverage::Impassable
        }
    }
}

struct Builder {
    kinds: BTreeMap<String, NodeKind>,
    catalogue: Catalogue,
    segments: Vec<TransportSegment>,
    // Physical city and waterside identities must resolve independently for transfers.
    cities: BTreeMap<(String, String), String>,
    piers: BTreeMap<String, String>,
    positions: BTreeMap<String, [f64; 2]>,
    aliases: BTreeMap<String, String>,
    river_bindings: BTreeMap<(String, String), String>,
    river_seasonality: BTreeMap<String, u32>,
}
fn invalid(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}
fn key(name: &str) -> String {
    let slug = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("_");
    match slug.as_str() {
        "saint_petersburg_petrograd" | "saint_petersburg" => "st_petersburg".into(),
        "constantinople" => "istanbul".into(),
        "calcutta" => "kolkata".into(),
        "canton" => "guangzhou".into(),
        "nanking" => "nanjing".into(),
        "hankow" => "hankou".into(),
        "christiania" => "oslo".into(),
        "saint_louis" => "st_louis".into(),
        _ => slug,
    }
}
fn evidence(layer: NetworkLayer, source: String, confidence_bp: Option<u32>) -> SegmentEvidence {
    SegmentEvidence {
        layer,
        source,
        as_of: BASELINE,
        opened_on: None,
        confidence_bp,
    }
}
impl Builder {
    fn register(
        &mut self,
        id: &str,
        kind: NodeKind,
        label: &str,
        unit: Option<&str>,
        point: Option<[f64; 2]>,
    ) {
        self.kinds.entry(id.into()).or_insert(kind);
        let record = self
            .catalogue
            .nodes
            .entry(id.into())
            .or_insert_with(|| NodeRecord {
                label: label.into(),
                unit: unit.map(str::to_owned),
                point,
            });
        if record.point.is_none() {
            record.point = point;
        }
    }
    fn city(
        &mut self,
        scope: &str,
        unit: Option<&str>,
        name: &str,
        point: Option<[f64; 2]>,
    ) -> String {
        let slug = key(name);
        let id = self
            .cities
            .entry((scope.into(), slug.clone()))
            .or_insert_with(|| format!("hub:{scope}:{slug}"))
            .clone();
        let point = point.or_else(|| self.positions.get(&slug).copied());
        self.register(&id, NodeKind::City, name, unit, point);
        id
    }
    fn add(
        &mut self,
        id: String,
        from: &str,
        to: &str,
        mode: TransportMode,
        profile: SegmentProfile,
        origin: SegmentEvidence,
    ) {
        self.catalogue.evidence.insert(id.clone(), origin);
        self.segments.push(TransportSegment {
            id,
            from: from.into(),
            to: to.into(),
            mode,
            profile,
            bidirectional: true,
            prototype_only: false,
        });
    }
    fn pier(
        &mut self,
        city: &str,
        river: bool,
        capacity: u32,
        source: &str,
        confidence: Option<u32>,
    ) -> String {
        if !river {
            if let Some(id) = self.piers.get(city) {
                return id.clone();
            }
        }
        let prefix = if river { "landing" } else { "water" };
        let base = city
            .strip_prefix("hub:")
            .or_else(|| city.strip_prefix("place:"))
            .unwrap_or(city);
        let id = format!("{prefix}:{base}");
        if !self.kinds.contains_key(&id) {
            let rec = &self.catalogue.nodes[city];
            let (label, unit, point) = (rec.label.clone(), rec.unit.clone(), rec.point);
            // For a port serving several sea corridors, handling cannot depend on row order.
            let (capacity, source, confidence) =
                match unit.as_ref().and_then(|u| self.catalogue.domestic.get(u)) {
                    Some(stats) if !river => (
                        stats.port_capacity_index.max(1),
                        format!(
                            "transport_compact.json/domestic_rows/{} (port handling estimate)",
                            stats.entity_id
                        ),
                        Some(stats.confidence_bp),
                    ),
                    _ => (capacity, source.to_owned(), confidence),
                };
            self.register(&id, NodeKind::Port, &label, unit.as_deref(), point);
            self.add(
                format!("transfer:{id}"),
                city,
                &id,
                TransportMode::PortTransfer,
                SegmentProfile {
                    travel_minutes: 90,
                    cost_units: 4,
                    capacity_units: capacity.max(1),
                    risk_points: 1,
                },
                evidence(NetworkLayer::Transfer, source, confidence),
            );
        }
        id
    }
    fn attach_domestic(&mut self, unit: &str, city: &str, external: bool) {
        let stats = &self.catalogue.domestic[unit];
        // A national total supports a coarse access leg, never a station or a new rail alignment.
        let (hours, land_capacity) = match stats.network_class.as_str() {
            "continental_dense" => (18, 120),
            "national_dense" => (24, 90),
            "developing_trunk" => (36, 60),
            _ => (60, 24),
        };
        let capacity = (land_capacity + stats.port_capacity_index) / 2;
        let hours = if external { hours * 2 } else { hours };
        let source = format!(
            "transport_compact.json/domestic_rows/{unit} ({})",
            stats.network_class
        );
        let origin = evidence(NetworkLayer::Domestic, source, Some(stats.confidence_bp));
        self.add(
            format!("access:{unit}:{city}"),
            &format!("area:{unit}"),
            city,
            TransportMode::Domestic,
            SegmentProfile {
                travel_minutes: hours * 60,
                cost_units: hours / 3 + 1,
                capacity_units: capacity.max(1),
                risk_points: 3,
            },
            origin,
        );
    }
}

pub(super) fn load(
    sources: &WorldSources,
    nodes: Vec<TransportNode>,
    detailed: Vec<TransportSegment>,
    cache_limit: usize,
) -> io::Result<TransportNetwork> {
    let table: Table = serde_json::from_slice(COMPACT)?;
    if table.schema_id != "historical_transport_network_1900_compact_tables_v1" {
        return Err(invalid("unknown historical transport table"));
    }
    let domestic: Vec<DomesticStatistics> =
        records(table.domestic_field_order, table.domestic_rows)?;
    let maritime: Vec<Maritime> = records(table.maritime_field_order, table.maritime_rows)?;
    let rivers: Vec<River> = records(table.river_field_order, table.river_rows)?;
    #[derive(Deserialize)]
    struct Positions {
        positions: Vec<(String, String, [f64; 2])>,
    }
    let positions: Positions = serde_json::from_slice(POSITIONS)?;
    #[derive(Deserialize)]
    struct Bindings {
        bindings: Vec<(String, String, String, String)>,
        sources: BTreeMap<String, String>,
    }
    let bindings: Bindings = serde_json::from_slice(RIVER_BINDINGS)?;
    let mut river_bindings = BTreeMap::new();
    for (corridor, hub, unit, source) in bindings.bindings {
        if !bindings.sources.contains_key(&source)
            || river_bindings.insert((corridor, hub), unit).is_some()
        {
            return Err(invalid("invalid river hub binding"));
        }
    }
    let mut b = Builder {
        kinds: nodes.into_iter().map(|n| (n.id, n.kind)).collect(),
        catalogue: Catalogue::default(),
        segments: detailed,
        cities: BTreeMap::new(),
        piers: BTreeMap::new(),
        positions: positions
            .positions
            .into_iter()
            .map(|(name, _, p)| (key(&name), p))
            .collect(),
        aliases: BTreeMap::new(),
        river_bindings,
        river_seasonality: BTreeMap::new(),
    };
    for seg in &b.segments {
        if seg.mode == TransportMode::PortTransfer {
            b.piers.insert(seg.from.clone(), seg.to.clone());
        }
        b.catalogue.evidence.insert(
            seg.id.clone(),
            evidence(
                NetworkLayer::Detailed,
                format!(
                    "world_map/{}:{}",
                    match seg.mode {
                        TransportMode::Road => "road_segments.json",
                        TransportMode::Rail => "rail_segments.json",
                        TransportMode::Shipping => "shipping_routes.json",
                        _ => "ports.json",
                    },
                    seg.id
                ),
                None,
            ),
        );
    }
    for (id, place) in sources.places() {
        let unit = sources.population_unit_at(id);
        let kind = b.kinds.get(id).copied().unwrap_or(NodeKind::Identity);
        b.register(id, kind, &place.name, unit, place.lon_lat);
        if let (NodeKind::City, Some(unit)) = (kind, unit) {
            b.cities.insert((unit.into(), key(&place.id)), id.clone());
        }
    }
    for unit in sources.population_units() {
        let id = format!("area:{unit}");
        let label = sources
            .polities()
            .get(unit)
            .map(|p| p.name_zh.as_str())
            .unwrap_or(unit);
        b.register(&id, NodeKind::Area, label, Some(unit), None);
        b.catalogue.areas.insert(unit.into(), id);
    }
    for (id, polity) in sources.polities() {
        let unit = sources
            .polity_population_bindings()
            .get(id)
            .map(String::as_str);
        b.register(
            &polity.runtime_id(),
            NodeKind::Identity,
            &polity.name_zh,
            unit,
            None,
        );
        if let Some(capital) = &polity.capital {
            let hub = b.city(
                unit.unwrap_or(id),
                unit,
                &capital.name,
                Some([capital.lon, capital.lat]),
            );
            b.catalogue.capitals.insert(id.clone(), hub);
        }
    }
    // Dated market seats from Build 494 market.json. Keep the political
    // catalogue's separate reference points and domestic access budgets.
    b.city("kingdom_of_bhutan", Some("kingdom_of_bhutan"), "Punakha", Some([89.87743, 27.59137]));
    b.city("moroccan_sultanate", Some("moroccan_sultanate"), "Fez", Some([-5.00028, 34.03313]));
    let mut external = Vec::new();
    for stats in domestic {
        let unit = stats.entity_id.clone();
        if !b.catalogue.areas.contains_key(&unit)
            || stats.rail_lower_km > stats.rail_route_km
            || stats.rail_route_km > stats.rail_upper_km
            || stats.confidence_bp > 10000
            || b.catalogue.domestic.contains_key(&unit)
        {
            return Err(invalid(format!("invalid domestic statistics {unit}")));
        }
        for name in &stats.gateway_ports {
            if let Some(name) = name.strip_suffix(" (external gateway)") {
                external.push((unit.clone(), name.to_owned()));
            } else {
                b.city(&unit, Some(&unit), name, None);
            }
        }
        b.catalogue.domestic.insert(unit, stats);
    }
    for route in maritime {
        b.import_sea(route, "transport_compact.json/maritime_rows")?;
    }
    b.import_naval_extensions()?;
    for river in rivers {
        if sources.rangoon && river.corridor_id == "river:irrawaddy" {
            b.irrawaddy(river)?;
        } else {
            b.import_river(river)?;
        }
    }
    b.import_international_rail(sources, RAIL)?;
    if !b.river_bindings.is_empty() {
        return Err(invalid("unmatched river hub binding"));
    }
    // Capture the previously released access legs before joining land components.
    let access_start = b.segments.len();
    b.bind_domestic();
    b.bind_external(&external);
    b.allocate_national_capacity(false);
    let mut former_access: Vec<_> = b.segments.split_off(access_start).into_iter().map(|segment| {
        let evidence = b.catalogue.evidence.remove(&segment.id).expect("catalogued domestic access");
        (segment, evidence, ProfileVersion::BeforeNamedRail)
    }).collect();

    b.import_international_rail(sources, NAMED_RAIL)?;
    let before_feeders = b.segments.len();
    b.bind_domestic();
    b.bind_external(&external);
    b.allocate_national_capacity(true);
    let former_ports: BTreeMap<_, _> = b.segments.iter().filter(|s| s.mode == TransportMode::PortTransfer)
        .map(|s| (s.id.clone(), s.profile)).collect();
    // Freeze the actual preceding opening, not the later total before redistribution.
    let recent_access: Vec<_> = b.segments.split_off(before_feeders).into_iter().map(|segment| {
        let evidence = b.catalogue.evidence.remove(&segment.id).expect("released domestic access");
        (segment, evidence, ProfileVersion::BeforeMaritimeFeeders)
    }).collect();
    // If a link has become obsolete twice, retain the most recent released shape.
    former_access.splice(0..0, recent_access);

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Feeders {
        ports: Vec<(String, [f64; 2])>,
        routes: Vec<Maritime>,
    }
    let feeders: Feeders = serde_json::from_slice(MARITIME_FEEDERS)?;
    for (name, [lon, lat]) in feeders.ports {
        if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat)
            || b.positions.insert(key(&name), [lon, lat]).is_some()
        {
            return Err(invalid("invalid or repeated maritime feeder port position"));
        }
    }
    for route in feeders.routes {
        b.import_sea(route, "maritime_feeders_1900.json/routes")?;
    }
    if sources.black_sea { b.black_sea()?; }
    if sources.rangoon { b.rangoon()?; }
    let feeder_access_start = b.segments.len();
    b.bind_domestic();
    b.bind_external(&external);
    b.allocate_national_capacity(true);
    for segment in b.segments.iter().filter(|s| s.mode == TransportMode::PortTransfer) {
        if let Some(&profile) = former_ports.get(&segment.id).filter(|&&p| p != segment.profile) {
            b.catalogue.remember_profile(segment.id.clone(), HistoricalProfile {
                version: ProfileVersion::BeforeMaritimeFeeders, profile,
                prototype_only: segment.prototype_only,
            });
        }
    }
    let current_access: BTreeMap<_, _> = b.segments[feeder_access_start..].iter()
        .filter(|segment| segment.mode == TransportMode::Domestic)
        .map(|segment| (segment.id.clone(), segment.profile)).collect();
    let mut retired = Vec::new();
    let mut retired_ids = BTreeSet::new();
    for (segment, origin, version) in former_access {
        match current_access.get(&segment.id) {
            Some(&profile) if profile != segment.profile => {
                b.catalogue.remember_profile(segment.id.clone(), HistoricalProfile {
                    version,
                    profile: segment.profile,
                    prototype_only: false,
                });
            }
            Some(_) => {}
            None if retired_ids.insert(segment.id.clone()) => retired.push((segment, origin)),
            None => {
                b.catalogue.remember_profile(segment.id.clone(), HistoricalProfile {
                    version, profile: segment.profile, prototype_only: segment.prototype_only,
                });
            }
        }
    }
    for (id, historical) in super::profile_history::port_profiles()? {
        b.catalogue.remember_profile(id, historical);
    }
    if sources.black_sea { b.seal_black_sea()?; }
    if sources.rangoon { b.seal_rangoon()?; }
    // Add late to leave previously released port and catchment allocations intact.
    b.import_sea(Maritime {corridor_id:"sea:canal:hamburg_kiel".into(),origin_port:"Hamburg".into(),
        destination_port:"Kiel".into(),origin_entity_id:"german_empire".into(),destination_entity_id:"german_empire".into(),
        duration_days:1,capacity_index:30,mode:"steamship".into(),confidence_bp:6500},"Kaiser-Wilhelm-Kanal")?;
    b.import_gauge_interchanges()?;
    b.import_map_identities(sources)?;
    if sources.rangoon { b.bind_rangoon()?; }
    // Bind census identities to the final physical stops too.
    b.bind_local_stations()?;
    b.bind_population(sources)?;
    // Attach after domestic feeders and census routing. No new area shortcuts.
    if sources.baku_rail { b.baku_rail(sources.donbas_rail)?; }
    if sources.donbas_rail { b.donbas_rail()?; }
    if sources.susu { b.susu()?; }
    if sources.assam_rail { b.assam_rail()?; }
    // Existing plans retain their identifiers and booked capacity. New routes
    // use only the current access legs and cannot bypass a named railway.
    for (segment, origin) in retired {
        b.catalogue.evidence.insert(segment.id.clone(), origin);
        b.catalogue.retired_access.insert(segment.id.clone());
        b.segments.push(segment);
    }
    let nodes = b
        .kinds
        .into_iter()
        .map(|(id, kind)| TransportNode { id, kind })
        .collect();
    let mut network = TransportNetwork::new(nodes, b.segments, cache_limit).map_err(invalid)?;
    for arcs in &mut network.outgoing {
        arcs.retain(|arc| {
            let id = &network.segments[arc.segment].id;
            !b.catalogue.retired_access.contains(id) && !(sources.susu && susu::restricted(id))
                && id != crate::formal_macro::assam::RAIL
        });
    }
    for (unit, id) in &b.catalogue.areas {
        for alias in [unit.clone(), format!("market:legacy_aggregate:{unit}")] {
            network.node_ids.insert(alias, network.node_ids[id]);
        }
    }
    for (alias, id) in b.aliases {
        let index = network.segment_ids[&id];
        if network.segment_ids.insert(alias, index).is_some() {
            return Err(invalid("duplicate historical corridor alias"));
        }
    }
    network.catalogue = b.catalogue;
    network.bind_waterways(&b.river_seasonality)?;
    Ok(network)
}
impl Builder {
    /// Use the observed break and its two terminals; do not turn a long
    /// multi-station corridor into a fictitious direct border crossing.
    fn import_gauge_interchanges(&mut self)->io::Result<()> {
        #[derive(Deserialize)]struct Book{nodes:Vec<Station>,edges:Vec<Edge>}
        #[derive(Deserialize)]struct Station{id:String,name_1900:String,lon_lat:[f64;2]}
        #[derive(Deserialize)]struct Edge{id:String,path:Vec<String>,jurisdictions_1900:Vec<String>,gauge_mm:Vec<u16>,gauge_handling:String,transfer_minutes_model:u32}
        let book:Book=serde_json::from_str(crate::transport_v2::RAIL_JSON)?;
        let mut nodes:BTreeMap<_,_>=book.nodes.into_iter().map(|n|(n.id.clone(),n)).collect();
        // The R4 through-corridor names the Russian transfer terminal but omits the
        // opposite station. Use the actual adjacent border town, not Berlin or Königsberg.
        // Kume delegation diary, 29 March 1873 (A Survey of Russian Railways);
        // town centroid: GeoNames 568533, consistent with the other catalogue nodes.
        let east_prussia=String::from("de_eydtkuhnen");
        nodes.insert(east_prussia.clone(),Station{id:east_prussia.clone(),name_1900:"Eydtkuhnen".into(),lon_lat:[22.73306,54.63889]});
        for e in book.edges {
            if e.gauge_handling!="transship" || e.gauge_mm.windows(2).all(|w|w[0]==w[1]){continue}
            let [a,b]=e.jurisdictions_1900.as_slice() else{continue};
            if !self.catalogue.areas.contains_key(a) || !self.catalogue.areas.contains_key(b){continue}
            let border=match e.path.as_slice() {
                [x,y]=>Some((x,y)),
                _ if e.id=="rail:de_berlin__ru_saint_petersburg"=>e.path.iter().find(|id|*id=="lt_kybartai").map(|id|(&east_prussia,id)),
                _=>e.path.windows(2).find(|w|matches!((w[0].as_str(),w[1].as_str()),
                    ("us_laredo","mx_nuevo_laredo")|("ua_pidvolochysk","ua_volochysk"))).map(|w|(&w[0],&w[1]))
            };
            let Some((x,y))=border else{continue};
            let (Some(x),Some(y))=(nodes.get(x),nodes.get(y)) else{return Err(invalid("跨境换装站资料缺失。"))};
            let has_x=self.cities.contains_key(&(a.clone(),key(&x.name_1900)));
            let has_y=self.cities.contains_key(&(b.clone(),key(&y.name_1900)));
            let from=self.city(a,Some(a),&x.name_1900,Some(x.lon_lat));
            let to=self.city(b,Some(b),&y.name_1900,Some(y.lon_lat));
            if !has_x{self.attach_domestic(a,&from,false)}
            if !has_y{self.attach_domestic(b,&to,false)}
            if self.segments.iter().any(|s|s.mode==TransportMode::Rail && ((s.from==from && s.to==to)||(s.from==to && s.to==from))){continue}
            // One transshipment gang shares both directions. A loaded lot holds
            // the transfer track for the full catalogue handling time, not just a timer.
            self.add(format!("interchange:{}",e.id),&from,&to,TransportMode::Rail,
                SegmentProfile{travel_minutes:e.transfer_minutes_model.max(1),capacity_units:24,cost_units:4,risk_points:2},
                evidence(NetworkLayer::Detailed,"international_rail_1900_expanded.json: gauge interchange".into(),None));
        }
        Ok(())
    }
    fn import_naval_extensions(&mut self) -> io::Result<()> {
        use crate::formal_bootstrap::navy::catalogue;
        let catalogue = catalogue()?;
        for route in catalogue.routes.values().filter(|r| r.naval_extension) {
            let mut ends = Vec::new();
            for id in [&route.from_port_id, &route.to_port_id] {
                let port = &catalogue.ports[id];
                let pier = if self.kinds.contains_key(&port.transport_node_id) {port.transport_node_id.clone()} else {
                    let city = self.city(&port.market_unit, Some(&port.market_unit), &port.name, port.lon_lat);
                    self.pier(&city, false, route.capacity_units, "world_map/shipping_routes.json: modeled naval connection", None)
                };
                if pier != port.transport_node_id { return Err(invalid(format!("naval port {} binds {pier}, expected {}",port.id,port.transport_node_id))); }
                ends.push(pier);
            }
            self.add(route.id.clone(), &ends[0], &ends[1], TransportMode::Shipping,
                SegmentProfile { travel_minutes: route.duration_days * 1440, cost_units: route.duration_days * 8,
                    capacity_units: route.capacity_units, risk_points: 5 },
                evidence(NetworkLayer::Maritime, "world_map/shipping_routes.json: explicit modeled connection".into(), None));
        }
        Ok(())
    }

    fn bind_population(&mut self, sources: &WorldSources) -> io::Result<()> {
        let opening = sources
            .historical_population
            .as_deref()
            .ok_or_else(|| invalid("missing historical population opening"))?;
        let mut places_by_leaf: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (place, leaf) in opening.residence_places() {
            let physical = self
                .catalogue
                .map_targets
                .get(place)
                .map_or(place, String::as_str);
            if !self.kinds.contains_key(physical) {
                return Err(invalid(format!(
                    "unknown population residence point {place}"
                )));
            }
            self.catalogue
                .population_at
                .insert(physical.to_owned(), leaf.to_owned());
            places_by_leaf.entry(leaf).or_default().push(place.into());
        }
        #[derive(Deserialize)]
        struct SiteList {
            sites: Vec<(String, String, String)>,
            #[serde(default)]
            partition_successors: BTreeMap<String, String>,
        }
        let sites: SiteList = serde_json::from_slice(include_bytes!(
            "../../../../data/alpha/historical_transport_network_1900/residence_sites.json"
        ))?;
        let parents: BTreeMap<_, _> = opening
            .partition_identities()
            .map(|(leaf, parent, _)| (leaf, parent))
            .collect();
        let historical_scope_members: BTreeMap<_, _> = opening.statistical_scopes()
            .map(|(id, _, _, members)| (id, members)).collect();
        for (archived_leaf, city, source) in &sites.sites {
            let leaf = if let Some(members) = historical_scope_members.get(archived_leaf.as_str()) {
                // A census city can now have a pool within the archived state account.
                let city_key = key(city);
                opening.partition_identities()
                    .find(|(id, _, name)| members.iter().any(|member| member == id) && key(name) == city_key)
                    .map(|(id, _, _)| id)
                    .unwrap_or_else(|| sites.partition_successors.get(archived_leaf).unwrap_or(archived_leaf))
            } else if parents.contains_key(archived_leaf.as_str()) {
                archived_leaf.as_str()
            } else {
                sites.partition_successors.get(archived_leaf).unwrap_or(archived_leaf).as_str()
            };
            let parent = parents
                .get(leaf)
                .ok_or_else(|| invalid(format!("unknown census partition {leaf}")))?;
            let hub = self
                .cities
                .get(&(parent.to_string(), key(city)))
                .ok_or_else(|| {
                    invalid(format!(
                        "unknown historical settlement {city} ({parent}, {source})"
                    ))
                })?;
            if self
                .catalogue
                .population_at
                .insert(hub.clone(), leaf.to_owned())
                .is_some_and(|before| before != leaf)
            {
                return Err(invalid(format!("conflicting census partition for {hub}")));
            }
            places_by_leaf.entry(leaf).or_default().push(hub.clone());
        }
        for root in opening.standalone_ids() {
            let label = opening.collective_scope_name(root).unwrap_or_else(|| &sources.polities()[root].name_zh);
            self.register(root, NodeKind::Identity, label, None, None);
            self.catalogue.population_nodes.insert(root.into());
            self.catalogue
                .population_parents
                .insert(root.into(), root.into());
            self.catalogue
                .population_at
                .insert(root.into(), root.into());
            if let Some(capital) = self.catalogue.capitals.get(root) {
                self.catalogue
                    .map_targets
                    .insert(root.into(), capital.clone());
                self.catalogue
                    .population_at
                    .entry(capital.clone())
                    .or_insert_with(|| root.into());
            }
            self.catalogue
                .notes
                .entry(root.into())
                .or_default()
                .push("独立人口统计组。开局资料没有为这组人口设置市场。".into());
        }
        // A handling segment joins the city to its own terminal. It cannot establish
        // residence across a shipping, rail or river corridor.
        for seg in self
            .segments
            .iter()
            .filter(|s| s.mode == TransportMode::PortTransfer)
        {
            let from = self.catalogue.population_at.get(&seg.from);
            let to = self.catalogue.population_at.get(&seg.to);
            let missing = match (from, to) {
                (Some(a), Some(b)) if a != b => {
                    return Err(invalid("contradictory port residence binding"))
                }
                (Some(leaf), None) => Some((&seg.to, leaf.clone())),
                (None, Some(leaf)) => Some((&seg.from, leaf.clone())),
                _ => None,
            };
            if let Some((id, leaf)) = missing {
                self.catalogue.population_at.insert(id.clone(), leaf);
            }
        }
        let operational: BTreeSet<_> = self
            .segments
            .iter()
            .flat_map(|s| [s.from.clone(), s.to.clone()])
            .collect();
        // Keep existing provincial routes when a census partition gains district accounts.
        // Only the districts bind residents to the physical stops.
        for (id, _, _, members) in opening.statistical_scopes() {
            let places: Vec<_> = members.iter()
                .filter_map(|child| places_by_leaf.get(child.as_str()))
                .flatten()
                .cloned()
                .collect();
            places_by_leaf.insert(id, places);
        }
        let identities = opening.partition_identities()
            .chain(opening.statistical_scopes().map(|(id, parent, label, _)| (id, parent, label)));
        for (id, parent, label) in identities {
            let market = self.catalogue.areas.contains_key(parent).then_some(parent);
            self.register(id, NodeKind::Identity, label, market, None);
            self.catalogue.population_nodes.insert(id.into());
            self.catalogue
                .population_parents
                .insert(id.into(), parent.into());
            self.catalogue.population_at.insert(id.into(), id.into());
            // Several independently documented places can belong to one census division.
            // Resolve its default stop to one existing city; retain each physical place's account.
            let target = places_by_leaf
                .get(id)
                .into_iter()
                .flatten()
                .map(|p| self.catalogue.map_targets.get(p).unwrap_or(p).as_str())
                .min_by_key(|p| {
                    (
                        !operational.contains(*p),
                        self.kinds[*p] != NodeKind::City,
                        *p,
                    )
                })
                .map(str::to_owned);
            if let Some(place) = target {
                self.catalogue.map_targets.insert(id.into(), place);
            } else {
                self.catalogue
                    .notes
                    .entry(id.into())
                    .or_default()
                    .push(format!(
                        "开局人口分区，归属 {parent}。现有资料未绑定具体运营接入点。"
                    ));
            }
        }
        for (alias, target) in &self.catalogue.map_targets {
            if let Some(leaf) = self.catalogue.population_at.get(target).cloned() {
                self.catalogue
                    .population_at
                    .entry(alias.clone())
                    .or_insert(leaf);
            }
        }
        opening.bind_operating_places(&self.catalogue.population_at);
        Ok(())
    }

    /// The domestic table supplies one estimate per country, with no port-by-port shares.
    fn allocate_national_capacity(&mut self, include_ports: bool) {
        #[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
        enum Pool { Access, Port }
        let mut pools = BTreeMap::<(String, Pool), Vec<usize>>::new();
        for (index, segment) in self.segments.iter().enumerate() {
            let (unit, pool) = match segment.mode {
                TransportMode::Domestic => (segment.from.strip_prefix("area:"), Pool::Access),
                TransportMode::PortTransfer if include_ports && (segment.to.starts_with("water:") || segment.prototype_only) => {
                    (self.catalogue.nodes.get(&segment.from).and_then(|n| n.unit.as_deref()), Pool::Port)
                }
                _ => continue,
            };
            if let Some(unit) = unit.filter(|u| self.catalogue.domestic.contains_key(*u)) {
                pools.entry((unit.to_owned(), pool)).or_default().push(index);
            }
        }
        for ((unit, pool), mut indices) in pools {
            indices.sort_unstable_by(|&a, &b| self.segments[a].id.cmp(&self.segments[b].id));
            let total = match pool {
                Pool::Access => self.segments[indices[0]].profile.capacity_units,
                Pool::Port => self.catalogue.domestic[&unit].port_capacity_index,
            };
            let count = indices.len() as u32;
            for (rank, index) in indices.into_iter().enumerate() {
                let segment = &mut self.segments[index];
                let share = total / count + u32::from((rank as u32) < total % count);
                if share != segment.profile.capacity_units {
                    // Port revisions come from the frozen released catalogues.
                    // Today's unsplit port total is not a previous allocation.
                    if pool == Pool::Access {
                        self.catalogue.remember_profile(segment.id.clone(), HistoricalProfile {
                            version: ProfileVersion::UnsplitNationalAccess,
                            profile: segment.profile,
                            prototype_only: segment.prototype_only,
                        });
                    }
                    segment.profile.capacity_units = share;
                }
                let note = self.catalogue.evidence.get_mut(&segment.id).expect("catalogued capacity source");
                note.source.push_str(&format!("; domestic_rows/{unit}: national estimate {total} shared by {count} links, this link {share} (equal shares; remainders by segment ID)"));
            }
        }
    }

    fn import_map_identities(&mut self, sources: &WorldSources) -> io::Result<()> {
        let rows: MapRows = serde_json::from_slice(MAP_IDENTITIES)?;
        for (id, name, label, point, kind, from_date, to_date_exclusive, polity) in rows.places {
            if !self.kinds.contains_key(&id) {
                let keys = [key(&name), key(id.strip_prefix("place:").unwrap_or(&id))];
                let unit = polity
                    .as_ref()
                    .and_then(|p| sources.polity_population_bindings().get(p));
                let mut matches = self
                    .cities
                    .iter()
                    .filter(|((_, city), node)| {
                        if kind != MapIdentityKind::Place || !keys.contains(city) {
                            return false;
                        }
                        let record = &self.catalogue.nodes[*node];
                        match record.point {
                            Some(p) => super::map_data::distance_km(point, p) <= 20.0,
                            None => unit.is_some() && record.unit.as_ref() == unit,
                        }
                    })
                    .map(|(_, id)| id.clone());
                let candidate = matches.next().filter(|_| matches.next().is_none());
                if let Some(target) = candidate {
                    let record = self.catalogue.nodes.get_mut(&target).unwrap();
                    record.point.get_or_insert(point);
                    self.catalogue.map_targets.insert(id.clone(), target);
                } else {
                    self.catalogue.no_transport_evidence.insert(id.clone());
                    let note = if kind == MapIdentityKind::Reference {
                        "地图参考地点。资料仅给出位置。"
                    } else {
                        "地图登记了该地点，现有交通来源未给出可运营连接。"
                    };
                    self.catalogue
                        .notes
                        .entry(id.clone())
                        .or_default()
                        .push(note.into());
                }
                self.register(&id, NodeKind::Identity, &label, None, Some(point));
            }
            self.catalogue.map_identities.insert(
                id,
                MapIdentity {
                    kind,
                    from_date,
                    to_date_exclusive,
                },
            );
        }
        for (id, label, kind, from_date, to_date_exclusive) in rows.polities {
            if !self.kinds.contains_key(&id) {
                self.register(&id, NodeKind::Identity, &label, None, None);
                self.catalogue.no_transport_evidence.insert(id.clone());
                self.catalogue
                    .notes
                    .entry(id.clone())
                    .or_default()
                    .push("地图登记的政治身份，现有交通来源未给出独立运营节点。".into());
            }
            self.catalogue.map_identities.insert(
                id,
                MapIdentity {
                    kind,
                    from_date,
                    to_date_exclusive,
                },
            );
        }
        // Sea and river terminals are created before the dated map identities
        // can supply their city coordinates. Complete only missing pier points
        // along their existing handling link; keep independently located piers.
        for segment in self.segments.iter().filter(|segment| segment.mode == TransportMode::PortTransfer) {
            if self.kinds.get(&segment.to) != Some(&NodeKind::Port) { continue; }
            if let Some(point) = self.catalogue.nodes.get(&segment.from).and_then(|record| record.point) {
                self.catalogue.nodes.get_mut(&segment.to).expect("registered port terminal")
                    .point.get_or_insert(point);
            }
        }
        Ok(())
    }
    fn import_international_rail(&mut self, sources: &WorldSources, data: &[u8]) -> io::Result<()> {
        #[derive(Deserialize)]
        struct Rail {
            id: String,
            origin_entity_id: String,
            origin_city: String,
            destination_entity_id: String,
            destination_city: String,
            origin_point: Option<[f64; 2]>,
            destination_point: Option<[f64; 2]>,
            station_pair: String,
            opened_on: String,
            source: String,
            profile_basis: String,
            profile: SegmentProfile,
        }
        for row in serde_json::from_slice::<Vec<Rail>>(data)? {
            let invalid_row = || invalid(format!("invalid named rail corridor {}", row.id));
            if !rail_opening_date(&row.opened_on)
                || row.profile.travel_minutes == 0
                || row.profile.capacity_units == 0
                || row.id.trim().is_empty()
                || key(&row.origin_city).is_empty()
                || key(&row.destination_city).is_empty()
                || row.station_pair.trim().is_empty()
                || row.source.trim().is_empty()
                || row.profile_basis.trim().is_empty()
                || ![&row.origin_entity_id, &row.destination_entity_id]
                    .iter()
                    .all(|u| self.catalogue.areas.contains_key(*u) || sources.polities().contains_key(*u))
                || [row.origin_point, row.destination_point].into_iter().flatten().any(|[lon, lat]|
                    !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat))
                || self.aliases.contains_key(&row.id)
            {
                return Err(invalid_row());
            }
            let mut city = |entity: &str, name: &str, point| {
                // A dated polity may operate a railroad without a modeled national market.
                let unit = if self.catalogue.areas.contains_key(entity) {
                    Some(entity)
                } else {
                    sources.polity_population_bindings().get(entity).map(String::as_str)
                };
                self.city(unit.unwrap_or(entity), unit, name, point)
            };
            let from = city(&row.origin_entity_id, &row.origin_city, row.origin_point);
            let to = city(&row.destination_entity_id, &row.destination_city, row.destination_point);
            if from == to {
                return Err(invalid_row());
            }
            let parallel = self.segments.iter().position(|segment| segment.mode == TransportMode::Rail
                && ((segment.from == from && segment.to == to)
                    || (segment.from == to && segment.to == from)));
            if self.segments.iter().enumerate().any(|(index, segment)|
                segment.id == row.id && Some(index) != parallel)
            {
                return Err(invalid_row());
            }
            let source = format!(
                "{}; {}. {}",
                row.station_pair, row.source, row.profile_basis
            );
            let mut origin = evidence(NetworkLayer::Detailed, source, None);
            origin.opened_on = Some(row.opened_on);
            if let Some(index) = parallel {
                let existing = &mut self.segments[index];
                if !existing.prototype_only {
                    return Err(invalid_row());
                }
                self.catalogue.remember_profile(existing.id.clone(), HistoricalProfile {
                    version: ProfileVersion::PrototypeMap,
                    profile: existing.profile,
                    prototype_only: true,
                });
                existing.profile = row.profile;
                existing.prototype_only = false;
                self.catalogue.evidence.insert(existing.id.clone(), origin);
                if row.id != existing.id {
                    self.aliases.insert(row.id, existing.id.clone());
                }
            } else {
                self.add(row.id, &from, &to, TransportMode::Rail, row.profile, origin);
            }
        }
        Ok(())
    }

    fn import_sea(&mut self, sea: Maritime, table: &str) -> io::Result<()> {
        if sea.mode != "steamship"
            || sea.duration_days == 0
            || sea.capacity_index == 0
            || sea.confidence_bp > 10000
            || ![&sea.origin_entity_id, &sea.destination_entity_id]
                .iter()
                .all(|u| self.catalogue.areas.contains_key(*u))
        {
            return Err(invalid(format!(
                "invalid maritime record {}",
                sea.corridor_id
            )));
        }
        let source = format!(
            "{table}/{} ({} days, capacity index {})",
            sea.corridor_id, sea.duration_days, sea.capacity_index
        );
        let origin = evidence(
            NetworkLayer::Maritime,
            source.clone(),
            Some(sea.confidence_bp),
        );
        let capacity = sea
            .capacity_index
            .checked_mul(3)
            .ok_or_else(|| invalid("invalid sea capacity"))?;
        let from = self.city(
            &sea.origin_entity_id,
            Some(&sea.origin_entity_id),
            &sea.origin_port,
            None,
        );
        let to = self.city(
            &sea.destination_entity_id,
            Some(&sea.destination_entity_id),
            &sea.destination_port,
            None,
        );
        let from = self.pier(&from, false, capacity, &source, Some(sea.confidence_bp));
        let to = self.pier(&to, false, capacity, &source, Some(sea.confidence_bp));
        let minutes = sea
            .duration_days
            .checked_mul(1440)
            .ok_or_else(|| invalid("invalid maritime duration"))?;
        let profile = SegmentProfile {
            travel_minutes: minutes,
            cost_units: sea.duration_days * 8,
            capacity_units: capacity,
            risk_points: 5,
        };
        if let Some(existing) = self.segments.iter_mut().find(|s| {
            s.mode == TransportMode::Shipping
                && ((s.from == from && s.to == to)
                    || (s.bidirectional && s.to == from && s.from == to))
        }) {
            // Keep pre-existing committed plan profiles and one physical capacity ledger.
            self.catalogue.remember_profile(existing.id.clone(), HistoricalProfile {
                version: ProfileVersion::PrototypeMap,
                profile: existing.profile,
                prototype_only: existing.prototype_only,
            });
            existing.profile = profile;
            existing.prototype_only = false;
            self.aliases.insert(sea.corridor_id, existing.id.clone());
            let detailed = self.catalogue.evidence.get_mut(&existing.id).unwrap();
            detailed.source.push_str(" + ");
            detailed.source.push_str(&source);
            detailed.confidence_bp = origin.confidence_bp;
        } else {
            self.add(
                sea.corridor_id,
                &from,
                &to,
                TransportMode::Shipping,
                profile,
                origin,
            );
        }
        Ok(())
    }

    fn import_river(&mut self, river: River) -> io::Result<()> {
        if river.hubs.len() < 2
            || river.entity_ids.is_empty()
            || river.capacity_index == 0
            || river.seasonality_bp > 10000
            || !river
                .entity_ids
                .iter()
                .all(|u| self.catalogue.areas.contains_key(u))
        {
            return Err(invalid(format!(
                "invalid river record {}",
                river.corridor_id
            )));
        }
        let source=format!("transport_compact.json/river_rows/{} (capacity {}, seasonality {} bp; modeled duration)", river.corridor_id,river.capacity_index,river.seasonality_bp);
        let capacity = river
            .capacity_index
            .checked_mul(2)
            .ok_or_else(|| invalid("invalid river capacity"))?;
        let mut hubs = Vec::new();
        for name in &river.hubs {
            let slug = key(name);
            let explicit = self
                .river_bindings
                .remove(&(river.corridor_id.clone(), name.clone()));
            if explicit
                .as_ref()
                .is_some_and(|unit| !river.entity_ids.contains(unit))
            {
                return Err(invalid("river hub outside source roster"));
            }
            let bound = if explicit.is_some() {
                explicit
            } else if river.entity_ids.len() == 1 {
                Some(river.entity_ids[0].clone())
            } else {
                let mut candidates = river
                    .entity_ids
                    .iter()
                    .filter(|u| self.cities.contains_key(&((*u).clone(), slug.clone())));
                let first = candidates.next();
                first.filter(|_| candidates.next().is_none()).cloned()
            };
            // Some catalogue labels describe broad reaches or a frontier, rather than a port.
            if name.ends_with(" delta") || name.ends_with(" frontier") {
                let reach = format!("reach:{}:{slug}", river.corridor_id);
                self.register(&reach, NodeKind::Identity, name, bound.as_deref(), None);
                hubs.push(reach);
                continue;
            }
            let scope = bound.as_deref().unwrap_or(&river.corridor_id);
            let city = self.city(scope, bound.as_deref(), name, None);
            hubs.push(city);
        }
        for (index, pair) in hubs.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let gap = if river.corridor_id == "river:congo" && river.hubs[index] == "Stanley Pool" {
                Some((NodeCoverage::Impassable, "刚果河斯坦利池至马塔迪有急流，轮船不能直通。来源：皇家中非博物馆刚果河地质资料。".to_owned()))
            } else if a.starts_with("reach:") || b.starts_with("reach:") {
                Some((
                    NodeCoverage::Unrefined,
                    format!(
                        "{} 至 {} 的资料仅给出边区或三角洲，缺少可定位的航段或换装点。",
                        river.hubs[index],
                        river.hubs[index + 1]
                    ),
                ))
            } else {
                None
            };
            if let Some((status, note)) = gap {
                for id in [a, b] {
                    self.catalogue
                        .notes
                        .entry(id.clone())
                        .or_default()
                        .push(note.clone());
                    let pier = format!(
                        "landing:{}",
                        id.strip_prefix("hub:")
                            .or_else(|| id.strip_prefix("place:"))
                            .unwrap_or(id)
                    );
                    self.catalogue
                        .notes
                        .entry(pier)
                        .or_default()
                        .push(note.clone());
                }
                self.catalogue
                    .river_gaps
                    .insert((a.min(b).clone(), a.max(b).clone()), (status, note));
                continue;
            }
            let from = self.pier(a, true, capacity, &source, None);
            let to = self.pier(b, true, capacity, &source, None);
            // For geolocated reaches, the chord is solely a lower bound on distance. No line
            // geometry is produced. Otherwise divide a modeled three-day corridor across reaches.
            let minutes = match (self.catalogue.nodes[a].point, self.catalogue.nodes[b].point) {
                (Some(p), Some(q)) => (super::map_data::distance_km(p, q) * 1.5 / 12.0 * 60.0)
                    .ceil()
                    .max(60.0) as u32,
                _ => (4320 / (river.hubs.len() - 1) as u32).max(60),
            };
            let profile = SegmentProfile {
                travel_minutes: minutes,
                cost_units: minutes.div_ceil(150) + 2,
                capacity_units: capacity,
                risk_points: 2 + river.seasonality_bp / 1000,
            };
            let id = format!("{}:{index}", river.corridor_id);
            self.river_seasonality.insert(id.clone(), river.seasonality_bp);
            for pier in [&from, &to] {
                self.river_seasonality.insert(format!("transfer:{pier}"), river.seasonality_bp);
            }
            self.add(
                id,
                &from,
                &to,
                TransportMode::InlandWaterway,
                profile,
                evidence(NetworkLayer::River, source.clone(), None),
            );
        }
        Ok(())
    }

    fn bind_domestic(&mut self) {
        // Attach each existing domestic land component once. Its detailed roads and rails
        // keep their capacity and disruptions instead of gaining an aggregate shortcut.
        let mut neighbours: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for seg in &self.segments {
            if matches!(seg.mode, TransportMode::Rail | TransportMode::Road)
                && self.catalogue.nodes[&seg.from].unit == self.catalogue.nodes[&seg.to].unit
            {
                neighbours
                    .entry(seg.from.clone())
                    .or_default()
                    .push(seg.to.clone());
                neighbours
                    .entry(seg.to.clone())
                    .or_default()
                    .push(seg.from.clone());
            }
        }
        let capitals: BTreeSet<_> = self.catalogue.capitals.values().cloned().collect();
        let mut cities: Vec<_> = self
            .cities
            .iter()
            .map(|((unit, _), id)| (unit.clone(), id.clone()))
            .collect();
        cities.sort_by_key(|(_, id)| (!capitals.contains(id), id.clone()));
        let mut seen = BTreeSet::new();
        for (unit, id) in cities {
            if !self.catalogue.domestic.contains_key(&unit) || !seen.insert(id.clone()) {
                continue;
            }
            self.attach_domestic(&unit, &id, false);
            let mut stack = vec![id];
            while let Some(hub) = stack.pop() {
                for next in neighbours.get(&hub).into_iter().flatten() {
                    if seen.insert(next.clone()) {
                        stack.push(next.clone());
                    }
                }
            }
        }
    }

    fn bind_external(&mut self, external: &[(String, String)]) {
        for (unit, name) in external {
            // An external gateway with unknown host jurisdiction stays unknown.
            let slug = key(name);
            let mut matches = self.cities.iter()
                .filter(|((_, n), _)| *n == slug)
                .map(|(_, id)| id.clone());
            let first = matches.next();
            let hub = first.filter(|_| matches.next().is_none())
                .unwrap_or_else(|| self.city("external", None, name, None));
            self.attach_domestic(unit, &hub, true);
        }
    }
}
fn rail_opening_date(date: &str) -> bool {
    fn parse(date: &str) -> Option<(i32, u32, u32)> {
        let (year, rest) = date.split_once('-')?;
        let (month, day) = rest.split_once('-')?;
        Some((year.parse().ok()?, month.parse().ok()?, day.parse().ok()?))
    }
    parse(date).is_some_and(|(year, month, day)| {
        date <= BASELINE && year > 0 && (1..=12).contains(&month)
            && (1..=crate::calendar::month_length(year, month)).contains(&day)
            && date == format!("{year:04}-{month:02}-{day:02}")
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_bootstrap::WorldBootstrap,
        transport::{ModeSet, RouteError, TransportRequest},
    };

    fn query(from: &str, to: &str, allowed_modes: ModeSet) -> TransportRequest {
        TransportRequest {
            from: from.into(),
            to: to.into(),
            allowed_modes,
            capacity_units: 1,
        }
    }

    #[test]
    fn source_rosters_resolve_and_named_corridors_share_one_network() {
        let world = WorldBootstrap::load().unwrap();
        let sources = world.sources();
        let mut net = super::super::map_data::load_world_network(sources, 8).unwrap();
        let opening = sources.historical_population.as_ref().unwrap();
        let bucharest_partition = if opening.version() >= 36 {
            "ro_1899_county_ilfov"
        } else {
            "ro_1899_muntenia"
        };
        let bucharest = net.capital_node("kingdom_of_romania").unwrap();
        assert_eq!(opening.unit_at(bucharest), Some(bucharest_partition));
        assert_eq!(net.population_at(bucharest), Some(bucharest_partition));
        let table: Table = serde_json::from_slice(COMPACT).unwrap();
        for unit in sources.population_units() {
            let node = net.area_node(unit).unwrap();
            assert_eq!(net.unit_at(node), Some(unit));
            assert_eq!(
                net.routing_node(&format!("market:legacy_aggregate:{unit}")),
                Some(node)
            );
        }
        for polity in sources.polities().values() {
            assert!(net.node(&polity.runtime_id()).is_some());
        }
        for id in sources.places().keys() {
            assert!(net.node(id).is_some());
        }
        let domestic: Vec<DomesticStatistics> =
            records(table.domestic_field_order, table.domestic_rows).unwrap();
        let maritime: Vec<Maritime> =
            records(table.maritime_field_order, table.maritime_rows).unwrap();
        let river: Vec<River> = records(table.river_field_order, table.river_rows).unwrap();
        assert_eq!((domestic.len(), maritime.len(), river.len()), (151, 172, 16));
        for row in domestic {
            assert_eq!(
                net.domestic_statistics(&row.entity_id).unwrap().waterway_km,
                row.waterway_km
            );
        }
        for row in maritime {
            assert_eq!(
                net.segment(&row.corridor_id).unwrap().mode,
                TransportMode::Shipping
            );
            assert_eq!(
                net.segment(&row.corridor_id)
                    .unwrap()
                    .profile
                    .travel_minutes,
                row.duration_days * 1440
            );
        }
        for row in river {
            assert!(net
                .segments()
                .any(|s| s.mode == TransportMode::InlandWaterway
                    && s.id.starts_with(&format!("{}:", row.corridor_id))));
        }
        assert_eq!(net.segment("sea:002").unwrap().id, "shipping_atlantic");
        assert_eq!(net.segment("sea:006").unwrap().id, "shipping_mediterranean");
        net.set_availability("sea:002", false, 0).unwrap();
        assert!(!net.availability("shipping_atlantic").unwrap().open);
        let closed_revision = net.availability_revision();
        net.set_availability("shipping_atlantic", false, 0).unwrap();
        assert_eq!(net.availability_revision(), closed_revision);
    }

    #[test]
    fn released_map_identities_and_operating_coverage() {
        let world = WorldBootstrap::load().unwrap();
        let sources = world.sources();
        let mut net = super::super::map_data::load_world_network(sources, 0).unwrap();
        fn counts<'a>(net: &TransportNetwork, ids: impl Iterator<Item = &'a str>) -> [usize; 4] {
            let mut result = [0; 4];
            for id in ids {
                assert!(net.node(id).is_some(), "{id}");
                result[match net.coverage(id) {
                    NodeCoverage::Connected => 0,
                    NodeCoverage::Unrefined => 1,
                    NodeCoverage::Unknown => 2,
                    NodeCoverage::Impassable => 3,
                }] += 1;
            }
            result
        }
        let groups = [
            (MapIdentityKind::Place, 180),
            (MapIdentityKind::Reference, 6),
            (MapIdentityKind::Polity, 148),
            (MapIdentityKind::DisplayPolity, 15),
        ];
        for (kind, total) in groups {
            let c = counts(
                &net,
                net.map_identities()
                    .filter(|(_, m)| m.kind == kind)
                    .map(|(id, _)| id),
            );
            assert_eq!(c.iter().sum::<usize>(), total);
            println!("map {kind:?} {total}: connected/unrefined/unknown/impassable {c:?}");
        }
        for (id, meta) in net.map_identities() {
            assert!(meta.from_date < meta.to_date_exclusive);
            if matches!(
                meta.kind,
                MapIdentityKind::Reference | MapIdentityKind::DisplayPolity
            ) {
                assert_eq!(net.unit_at(id), None, "{id}");
                assert!(net.notes_at(id).next().is_some(), "{id}");
            }
        }
        let c = counts(&net, sources.population_units());
        let markets: Vec<_> = sources
            .population_units()
            .map(|u| format!("market:legacy_aggregate:{u}"))
            .collect();
        assert_eq!(counts(&net, markets.iter().map(String::as_str)), c);
        assert_eq!(c.iter().sum::<usize>(), 61);
        let opening = sources.historical_population.as_ref().unwrap();
        let leaf_counts = counts(&net, opening.partition_identities().map(|(id, _, _)| id));
        let root_counts = counts(&net, opening.standalone_ids());
        assert_eq!(leaf_counts.iter().sum::<usize>(), opening.partition_identities().count());
        let attached = opening.residence_places().count();
        for (place, leaf) in opening.residence_places() {
            assert_eq!(net.population_at(place), Some(leaf));
        }
        for (id, parent, _) in opening.partition_identities() {
            assert_eq!(net.population_node(id), Some(id));
            assert_eq!(net.population_parent(id), Some(parent));
            assert_eq!(net.population_at(id), Some(id));
            assert_eq!(net.unit_at(id), net.area_node(parent).map(|_| parent), "{id}");
        }
        for root in opening.standalone_ids() {
            assert_eq!(net.population_parent(root), Some(root));
            assert_eq!(net.unit_at(root), None);
            assert!(net.area_node(root).is_none());
        }
        println!("population partitions {leaf_counts:?}; standalone {root_counts:?}; explicit places {attached}");
        let seine = "administrative_region:france_seine";
        let paris = "administrative_region:france_arrondissement_751";
        assert_eq!(net.population_at("place:paris"), Some(paris));
        assert_eq!(net.population_at(seine), Some(seine));
        let dest = "us_state_new_york";
        let to = net.routing_node(dest).unwrap().to_owned();
        let physical = net.route(&query("place:paris", &to, ModeSet::ALL)).unwrap();
        assert_eq!(
            net.route(&query(seine, dest, ModeSet::ALL)).unwrap(),
            physical
        );
        assert_eq!(net.route(&query(paris, dest, ModeSet::ALL)).unwrap(), physical);
        assert!(net
            .segments()
            .all(|s| !net.catalogue.population_nodes.contains(&s.from)
                && !net.catalogue.population_nodes.contains(&s.to)));
        assert_eq!(net.coverage("ch_canton_zh"), NodeCoverage::Unrefined);
        for (root, leaf) in [
            ("mexican_republic", "mx_distrito_federal"),
            ("brazil_1900", "br_federal_district_1900"),
            ("dominion_of_canada", "ca_ontario"),
            ("sweden_norway_union", "ft_sweden"),
            ("swiss_confederation", "ch_canton_be"),
            ("cshapes_gw_590", "mu_district_port_louis"),
        ] {
            let actual = net.capital_node(root).unwrap();
            assert_eq!(opening.unit_at(actual), Some(leaf), "{root}/{actual}");
            assert_eq!(net.population_at(actual), Some(leaf));
        }
        for (id, leaf) in [
            ("water:mexican_republic:veracruz", "mx_veracruz"),
            ("place:st_louis", "us_city_missouri_st_louis"),
            ("landing:united_states_1900:st_louis", "us_city_missouri_st_louis"),
        ] {
            assert_eq!(opening.unit_at(id), Some(leaf), "{id}");
        }
        assert_eq!(net.population_at("place:port_new_york"), Some("us_city_new_york_new_york"));
        let formal: Vec<_> = sources
            .polities()
            .values()
            .map(|p| p.runtime_id())
            .collect();
        let p = counts(&net, formal.iter().map(String::as_str));
        let src_places = counts(&net, sources.places().keys().map(String::as_str));
        for (political, unit) in sources.polity_population_bindings() {
            assert_eq!(
                net.unit_at(&format!("state:{political}")),
                Some(unit.as_str())
            );
        }
        println!("areas/markets {c:?}; formal polities {p:?} ({} bound); core places {src_places:?}; total nodes {} segments {}",
            sources.polity_population_bindings().len(),net.nodes().count(),net.segments().count());
        let river = ModeSet::only(TransportMode::InlandWaterway);
        let congo = query(
            "hub:congo_free_state:stanley_pool",
            "hub:congo_free_state:matadi",
            river,
        );
        assert!(matches!(
            net.route(&congo),
            Err(RouteError::RiverGap(NodeCoverage::Impassable, _))
        ));
        assert!(net.notes_at(&congo.to).any(|s| s.contains("急流")));
        let mekong = query(
            "hub:kingdom_of_siam:ayutthaya",
            "reach:river:chao_phraya_mekong:mekong_frontier",
            river,
        );
        assert!(matches!(
            net.route(&mekong),
            Err(RouteError::RiverGap(NodeCoverage::Unrefined, _))
        ));
        assert!(net.notes_at(&mekong.to).any(|s| s.contains("换装")));
        assert_eq!(
            net.coverage("map_reference:barbizon"),
            NodeCoverage::Unknown
        );
        assert_eq!(net.coverage("place:shanghai"), NodeCoverage::Connected);
        assert_eq!(net.unit_at("place:shanghai"), Some("qing_empire"));
        assert!(net
            .route(&query(
                "place:shanghai",
                "area:empire_of_japan",
                ModeSet::ALL
            ))
            .is_ok());
        let access = "access:congo_free_state:hub:congo_free_state:stanley_pool";
        net.set_availability(access, false, 0).unwrap();
        assert_eq!(net.coverage(&congo.from), NodeCoverage::Impassable);
    }

    #[test]
    fn national_estimates_are_divided_between_gateways_and_existing_bookings_keep_their_slot() {
        use super::super::operations::Operations;
        let world = WorldBootstrap::load().unwrap();
        let mut net = super::super::map_data::load_world_network(world.sources(), 0).unwrap();
        let areas = &net.catalogue.areas;
        for (unit, area) in areas {
            let stats = net.catalogue.domestic.get(unit);
            let mut access = Vec::new();
            let mut port = Vec::new();
            for s in net.segments() {
                if s.mode == TransportMode::Domestic && s.from == *area { access.push(s.profile.capacity_units); }
                if s.mode == TransportMode::PortTransfer && (s.to.starts_with("water:") || s.prototype_only)
                    && net.unit_at(&s.from) == Some(unit.as_str()) { port.push(s.profile.capacity_units); }
            }
            let Some(stats) = stats else {
                // Population-only additions have no measured domestic transport
                // allocation. Verify absence rather than inventing capacity.
                assert!(access.is_empty() && port.is_empty(), "{unit}: unregistered domestic capacity");
                continue;
            };
            let land = match stats.network_class.as_str() {
                "continental_dense" => 120, "national_dense" => 90, "developing_trunk" => 60, _ => 24,
            };
            for (shares, total) in [(access, (land + stats.port_capacity_index)/2), (port, stats.port_capacity_index)] {
                if shares.is_empty() { continue; }
                assert_eq!(shares.iter().sum::<u32>(), total, "{unit}");
                assert!(shares.iter().max().unwrap() - shares.iter().min().unwrap() <= 1);
            }
        }
        let japan = "empire_of_japan";
        let area = net.area_node(japan).unwrap().to_owned();
        let city = "hub:empire_of_japan:nagasaki".to_owned();
        let mut old = net.route(&query(&area, &city, ModeSet::only(TransportMode::Domestic))).unwrap();
        let leg = &mut old.legs[0];
        let segment = leg.segment_id.clone();
        let current = leg.profile.capacity_units;
        let old_cap = net.catalogue.former_profiles[&segment].iter()
            .find(|old| old.version == ProfileVersion::UnsplitNationalAccess)
            .unwrap().profile.capacity_units;
        assert!(current < old_cap);
        leg.profile.capacity_units = old_cap;
        old.capacity_units = Some(old_cap);
        let ends = old.travel_minutes as i64;
        let saved = serde_json::json!({
            "next_id":2,"closed":[],"restrictions":{(segment.clone()):{"open":true,"capacity_units":old_cap}},
            "reservations":{"1":{"freight":true,"leg":0,"status":"Moving","stop_at_next":false,
                "plan":{"route":old,"load":old_cap,"departure":0,"windows":[{"starts":0,"ends":ends}]}}}
        });
        let mut ops = Operations::restore(world.sources(), 1, serde_json::from_value(saved).unwrap()).unwrap();
        assert_eq!(ops.plan(1).unwrap().load_units(), old_cap);
        assert_eq!(ops.network().availability(&segment).unwrap().capacity_units, current);
        let next = ops.quote(&area, &city, ModeSet::only(TransportMode::Domestic), 1, 1).unwrap();
        assert_eq!(next.first_departure_minute(), ends);
        ops.advance(ends);
        assert_eq!(ops.completed(1), Some(city.as_str()));
    }

    // Fixed snapshots from the 30-service catalogue at 623bfadcd72d, before #366:
    // Japan's 75 slots were Kobe 38 / Yokohama 37; Britain's 100 were London 50 /
    // Liverpool 50. Neither fixture is built from today's network or former_profiles.
    fn restore_pre_shipping_expansion_port(fixture: &str, old_capacity: u32, current_capacity: u32) {
        use crate::transport::operations::{Operations, Traffic};
        let bootstrap = WorldBootstrap::load().unwrap();
        let saved: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let mut operations = Operations::restore(
            bootstrap.sources(), 1, serde_json::from_value(saved.clone()).unwrap(),
        ).expect("a committed pre-#366 port transfer must remain loadable");
        let plan = operations.plan(1).unwrap();
        let leg = &plan.route().legs[0];
        assert_eq!(plan.load_units(), 1);
        assert_eq!(leg.profile.capacity_units, old_capacity);
        assert_eq!(plan.first_departure_minute(), 0);
        assert_eq!(plan.arrival_minute(), 90);
        assert_eq!(plan.fare_centimes(), 4);
        let (from, to, segment) = (leg.from.clone(), leg.to.clone(), leg.segment_id.clone());
        assert_eq!(operations.network().availability(&segment).unwrap().capacity_units, current_capacity);
        let roundtrip = serde_json::to_value(operations.state()).unwrap();
        assert_eq!(roundtrip["reservations"]["1"]["plan"], saved["reservations"]["1"]["plan"]);
        operations = Operations::restore(
            bootstrap.sources(), 1, serde_json::from_value(roundtrip).unwrap(),
        ).expect("saving the restored reservation must retain its historical profile");
        let fresh = operations.quote_service(
            &from, &to, ModeSet::only(TransportMode::PortTransfer), 1, 1, Traffic::PlayerFreight,
        ).unwrap();
        assert_eq!(fresh.route().legs[0].profile.capacity_units, current_capacity);
        operations.advance(90);
        assert_eq!(operations.completed(1), Some(to.as_str()));
    }

    #[test]
    fn pre_shipping_expansion_yokohama_37_slot_reservation_restores() {
        restore_pre_shipping_expansion_port(include_str!("fixtures/yokohama_30_services.json"), 37, 25);
    }

    #[test]
    fn pre_shipping_expansion_liverpool_50_slot_reservation_restores() {
        restore_pre_shipping_expansion_port(include_str!("fixtures/liverpool_30_services.json"), 50, 33);
    }

    #[test]
    fn released_port_profile_history_retains_each_allocation_generation() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let net = super::super::map_data::load_world_network(bootstrap.sources(), 0).unwrap();
        for (segment, capacities) in [
            ("transfer:water:empire_of_japan:kobe", [75, 38, 25]),
            ("transfer:water:empire_of_japan:yokohama", [75, 37, 25]),
            ("transfer:water:british_isles_1900:liverpool", [100, 50, 33]),
            // The original map's London transfer was an 80-slot prototype.
            ("transfer:port_london", [80, 50, 34]),
        ] {
            for (version, capacity) in [ProfileVersion::UnsplitPorts,
                ProfileVersion::Ports30Services, ProfileVersion::Ports58Services].into_iter().zip(capacities)
            {
                let history = &net.catalogue.former_profiles[segment];
                let profile = history.iter().find(|old| old.version == version).unwrap();
                assert_eq!(profile.profile.capacity_units, capacity, "{segment}/{version:?}");
            }
        }
        // Preserve every #366 profile. The Baltic extension adds St Petersburg:
        // Russia now divides its existing 63-slot budget between three ports.
        let current: Vec<_> = super::super::profile_history::port_profiles().unwrap().into_iter()
            .filter(|(_, old)| old.version == ProfileVersion::Ports58Services).collect();
        assert_eq!(current.len(), 49);
        for (id, old) in current {
            let segment = net.segment(&id).unwrap();
            assert!(net.catalogue.has_historical_profile(&id, old.profile, old.prototype_only), "{id}");
            let mut current_profile = old.profile;
            if matches!(id.as_str(), "transfer:water:russian_empire:odessa" | "transfer:water:russian_empire:vladivostok") {
                current_profile.capacity_units = 21;
            }
            assert_eq!(segment.profile, current_profile, "{id}");
            assert_eq!(segment.prototype_only, old.prototype_only, "{id}");
        }
        assert_eq!(net.segment("transfer:water:st_petersburg").unwrap().profile.capacity_units, 21);
    }

    #[test]
    fn baltic_extension_preserves_existing_russian_port_reservations() {
        let template = include_str!("fixtures/yokohama_30_services.json");
        for (port, former) in [("odessa", 32), ("vladivostok", 31)] {
            let fixture = template.replace("empire_of_japan:yokohama", &format!("russian_empire:{port}"));
            let saved = port_fixture_with_capacity(&fixture, former);
            restore_pre_shipping_expansion_port(&saved.to_string(), former, 21);
        }
    }

    fn port_fixture_with_capacity(fixture: &str, capacity: u32) -> serde_json::Value {
        let mut saved: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let plan = &mut saved["reservations"]["1"]["plan"];
        plan["route"]["capacity_units"] = capacity.into();
        plan["route"]["legs"][0]["profile"]["capacity_units"] = capacity.into();
        for access in saved["restrictions"].as_object_mut().unwrap().values_mut() {
            access["capacity_units"] = capacity.into();
        }
        saved
    }

    #[test]
    fn unallocated_port_profiles_restore_but_cannot_be_used_for_new_bookings() {
        use crate::transport::operations::{Operations, Plan};
        let bootstrap = WorldBootstrap::load().unwrap();
        for (fixture, former, current) in [
            (include_str!("fixtures/yokohama_30_services.json"), 75, 25),
            (include_str!("fixtures/liverpool_30_services.json"), 100, 33),
        ] {
            let saved = port_fixture_with_capacity(fixture, former);
            let mut ops = Operations::restore(bootstrap.sources(), 1,
                serde_json::from_value(saved.clone()).unwrap()).unwrap();
            let leg = &ops.plan(1).unwrap().route().legs[0];
            assert_eq!(leg.profile.capacity_units, former);
            assert_eq!(ops.network().availability(&leg.segment_id).unwrap().capacity_units, current);
            let mut new_plan = saved["reservations"]["1"]["plan"].clone();
            new_plan["departure"] = 100.into();
            new_plan["windows"][0]["starts"] = 100.into();
            new_plan["windows"][0]["ends"] = 190.into();
            let new_plan: Plan = serde_json::from_value(new_plan).unwrap();
            assert!(ops.reserve_freight(new_plan).is_err(), "old limits must not authorize new cargo");
        }
    }

    #[test]
    fn port_profile_history_rejects_nonhistorical_capacity_and_other_profile_changes() {
        use crate::transport::operations::Operations;
        let bootstrap = WorldBootstrap::load().unwrap();
        let fixture = include_str!("fixtures/yokohama_30_services.json");
        // 38 was Kobe's limit, never Yokohama's: accepting a range would be wrong.
        for capacity in [26, 36, 38, 76] {
            let saved = port_fixture_with_capacity(fixture, capacity);
            assert!(Operations::restore(bootstrap.sources(), 1,
                serde_json::from_value(saved).unwrap()).is_err(), "capacity {capacity}");
        }
        // These terminals first appeared after national sharing. Their country's
        // unsplit total was never a released profile for either new terminal.
        for (fixture, old_port, new_port, capacity) in [
            (fixture, "yokohama", "nagasaki", 75),
            (include_str!("fixtures/liverpool_30_services.json"), "liverpool", "southampton", 100),
        ] {
            let saved = port_fixture_with_capacity(&fixture.replace(old_port, new_port), capacity);
            assert!(Operations::restore(bootstrap.sources(), 1,
                serde_json::from_value(saved).unwrap()).is_err(), "invented {new_port} profile");
        }
        for (field, value) in [("travel_minutes", 91), ("cost_units", 5), ("risk_points", 2)] {
            let mut saved = port_fixture_with_capacity(fixture, 37);
            let plan = &mut saved["reservations"]["1"]["plan"];
            plan["route"]["legs"][0]["profile"][field] = value.into();
            plan["route"][field] = value.into();
            if field == "travel_minutes" { plan["windows"][0]["ends"] = value.into(); }
            assert!(Operations::restore(bootstrap.sources(), 1,
                serde_json::from_value(saved).unwrap()).is_err(), "changed {field}");
        }
        let mut saved = port_fixture_with_capacity(fixture, 37);
        saved["reservations"]["1"]["plan"]["route"]["legs"][0]["prototype_only"] = true.into();
        assert!(Operations::restore(bootstrap.sources(), 1,
            serde_json::from_value(saved).unwrap()).is_err());
    }

    #[test]
    fn old_port_booking_keeps_its_load_and_window_while_new_cargo_uses_current_capacity() {
        use crate::transport::operations::{Operations, Traffic};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut saved = port_fixture_with_capacity(include_str!("fixtures/yokohama_30_services.json"), 37);
        // Twenty cargo slots fitted the old 37-slot mixed service (cargo limit 25),
        // but exceed the current 25-slot service's cargo limit of 17.
        saved["reservations"]["1"]["plan"]["load"] = 20.into();
        let mut ops = Operations::restore(bootstrap.sources(), 1,
            serde_json::from_value(saved).unwrap()).unwrap();
        let from = "hub:empire_of_japan:yokohama";
        let to = "water:empire_of_japan:yokohama";
        assert_eq!(ops.plan(1).unwrap().load_units(), 20);
        assert_eq!(ops.plan(1).unwrap().arrival_minute(), 90);
        assert_eq!(ops.plan(1).unwrap().fare_centimes(), 80);
        let next = ops.quote_service(from, to, ModeSet::only(TransportMode::PortTransfer),
            1, 1, Traffic::PlayerFreight).unwrap();
        assert_eq!(next.first_departure_minute(), 90);
        assert_eq!(next.route().legs[0].profile.capacity_units, 25);
        ops.advance(90);
        assert_eq!(ops.completed(1), Some(to));
    }

    #[test]
    fn old_port_booking_scheduled_departure_keeps_its_contract_but_obeys_new_access_cuts() {
        use crate::transport::operations::{Operations, Traffic};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut saved = port_fixture_with_capacity(include_str!("fixtures/yokohama_30_services.json"), 37);
        let reservation = &mut saved["reservations"]["1"];
        reservation["status"] = "Scheduled".into();
        reservation["plan"]["load"] = 20.into();
        reservation["plan"]["departure"] = 10.into();
        reservation["plan"]["windows"][0]["starts"] = 10.into();
        reservation["plan"]["windows"][0]["ends"] = 100.into();
        let restore = || Operations::restore(bootstrap.sources(), 1,
            serde_json::from_value(saved.clone()).unwrap()).unwrap();
        let segment = "transfer:water:empire_of_japan:yokohama";
        let from = "hub:empire_of_japan:yokohama";
        let to = "water:empire_of_japan:yokohama";
        let mut ops = restore();
        assert!(!ops.moving(1));
        let fresh = ops.quote_service(from, to, ModeSet::only(TransportMode::PortTransfer),
            1, 1, Traffic::PlayerFreight).unwrap();
        assert_eq!(fresh.first_departure_minute(), 100);
        assert_eq!(fresh.route().legs[0].profile.capacity_units, 25);
        ops.advance(10);
        assert!(ops.moving(1), "a valid old reservation must not become permanently Held after migration");
        assert_eq!(ops.plan(1).unwrap().load_units(), 20);
        assert_eq!(ops.plan(1).unwrap().arrival_minute(), 100);
        ops.advance(100);
        assert_eq!(ops.completed(1), Some(to));

        let mut closed = restore();
        closed.set_closed(segment, true).unwrap();
        closed.advance(10);
        assert_eq!(closed.held(1), Some(from));

        let mut restricted = restore();
        restricted.set_access(segment, true, 19).unwrap();
        restricted.advance(10);
        assert_eq!(restricted.held(1), Some(from));
    }

    fn restore_old_port_restriction(load: u32, starts: bool) {
        use crate::transport::operations::{Operations, Traffic};
        let bootstrap = WorldBootstrap::load().unwrap();
        // A real restriction below the old 75-slot nominal capacity, imposed
        // after booking. It must not be mistaken for the later 25-slot allocation.
        let mut saved = port_fixture_with_capacity(include_str!("fixtures/yokohama_30_services.json"), 75);
        let segment = "transfer:water:empire_of_japan:yokohama";
        let from = "hub:empire_of_japan:yokohama";
        let to = "water:empire_of_japan:yokohama";
        saved["restrictions"][segment]["capacity_units"] = 37.into();
        let reservation = &mut saved["reservations"]["1"];
        reservation["status"] = "Scheduled".into();
        reservation["plan"]["load"] = load.into();
        reservation["plan"]["departure"] = 10.into();
        reservation["plan"]["windows"][0]["starts"] = 10.into();
        reservation["plan"]["windows"][0]["ends"] = 100.into();
        let first = Operations::restore(bootstrap.sources(), 1,
            serde_json::from_value(saved).unwrap()).unwrap();
        let mut ops = Operations::restore(bootstrap.sources(), 1,
            serde_json::from_value(serde_json::to_value(first.state()).unwrap()).unwrap()).unwrap();
        assert_eq!(ops.network().availability(segment).unwrap().capacity_units, 25);
        assert!(ops.quote_service(from, to, ModeSet::only(TransportMode::PortTransfer),
            30, 1, Traffic::PlayerFreight).is_err(), "new cargo must still use the current allocation");
        ops.advance(10);
        assert_eq!(ops.moving(1), starts, "raw 37-slot restriction with old booked load {load}");
        if !starts { assert_eq!(ops.held(1), Some(from)); }
        let again = serde_json::to_value(ops.state()).unwrap();
        assert_eq!(again["restrictions"][segment]["capacity_units"], 37,
            "the explicit old restriction must survive another save");
        let mut again = Operations::restore(bootstrap.sources(), 10,
            serde_json::from_value(again).unwrap()).unwrap();
        again.advance(100);
        if starts { assert_eq!(again.completed(1), Some(to)); }
        else { assert_eq!(again.held(1), Some(from)); }
    }

    #[test]
    fn old_port_restriction_37_blocks_40_slots_after_repeated_restore() {
        restore_old_port_restriction(40, false);
    }

    #[test]
    fn old_port_restriction_37_preserves_a_valid_30_slot_booking_after_repeated_restore() {
        restore_old_port_restriction(30, true);
    }

    #[test]
    fn legacy_sea_passage_keeps_its_committed_window_on_the_same_physical_lane() {
        use crate::transport::operations::Operations;
        use serde_json::json;
        let world = WorldBootstrap::load().unwrap();
        let mut prototype =
            super::super::map_data::load_prototype_map_network(world.sources(), 0).unwrap();
        let old = prototype
            .route(&query(
                "place:port_le_havre",
                "place:port_new_york",
                ModeSet::only(TransportMode::Shipping),
            ))
            .unwrap();
        let ends = old.travel_minutes as i64;
        let saved = json!({
            "next_id":2,"closed":[],"restrictions":{"shipping_atlantic":{"open":true,"capacity_units":280}},
            "reservations":{"1":{"freight":false,"leg":0,"status":"Moving","stop_at_next":false,
                "plan":{"route":old,"load":1,"departure":0,"windows":[{"starts":0,"ends":ends}]}}}
        });
        let mut ops =
            Operations::restore(world.sources(), 1, serde_json::from_value(saved).unwrap())
                .unwrap();
        let old_plan = ops.plan(1).unwrap();
        assert_eq!(old_plan.arrival_minute(), ends);
        assert!(old_plan.route().legs[0].prototype_only);
        let fresh = ops
            .quote(
                "place:port_le_havre",
                "place:port_new_york",
                ModeSet::only(TransportMode::Shipping),
                1,
                1,
            )
            .unwrap();
        assert_eq!(fresh.route().travel_minutes, 8 * 1440);
        assert_eq!(fresh.route().legs[0].segment_id, "shipping_atlantic");
        assert!(!fresh.route().legs[0].prototype_only);
    }

    #[test]
    fn continental_trips_use_dated_access_transfers_and_water_bottlenecks() {
        let world = WorldBootstrap::load().unwrap();
        let mut net = super::super::map_data::load_world_network(world.sources(), 0).unwrap();
        let describe = |net: &TransportNetwork, route: &crate::transport::Route| {
            let main: Vec<_> = route
                .legs
                .iter()
                .filter(|leg| {
                    matches!(
                        leg.mode,
                        TransportMode::Shipping | TransportMode::InlandWaterway
                    ) || net.unit_at(&leg.from) != net.unit_at(&leg.to)
                })
                .map(|leg| {
                    format!(
                        "{}({}→{})",
                        leg.segment_id,
                        net.node_label(&leg.from).unwrap_or(&leg.from),
                        net.node_label(&leg.to).unwrap_or(&leg.to)
                    )
                })
                .collect();
            println!(
                "{} -> {} | {} | transfers {} capacity {} minutes {} cost {}",
                route.from,
                route.to,
                main.join(", "),
                route
                    .legs
                    .iter()
                    .filter(|l| l.mode == TransportMode::PortTransfer)
                    .count(),
                route.capacity_units.unwrap(),
                route.travel_minutes,
                route.cost_units
            );
        };
        for mode in [
            TransportMode::Road,
            TransportMode::Rail,
            TransportMode::Shipping,
            TransportMode::InlandWaterway,
            TransportMode::Domestic,
            TransportMode::PortTransfer,
        ] {
            println!(
                "{mode:?}: {}",
                net.segments().filter(|s| s.mode == mode).count()
            );
        }
        for status in [NodeCoverage::Impassable, NodeCoverage::Unrefined] {
            println!(
                "river gaps {status:?}: {}",
                net.catalogue
                    .river_gaps
                    .values()
                    .filter(|(s, _)| *s == status)
                    .count()
            );
        }
        for (from, to) in [
            ("place:new_york", "place:le_havre"),
            ("area:australia_colonies_1900", "area:united_states_1900"),
            ("area:empire_of_japan", "area:qing_empire"),
            ("area:khedivate_of_egypt", "area:cshapes_gw_750"),
            ("area:chile_1900", "area:mexican_republic"),
        ] {
            let route = net.route(&query(from, to, ModeSet::ALL)).unwrap();
            describe(&net, &route);
            assert!(route
                .legs
                .iter()
                .any(|leg| leg.mode == TransportMode::Shipping));
            assert!(route
                .legs
                .iter()
                .any(|leg| leg.mode == TransportMode::PortTransfer));
            assert!(route
                .legs
                .iter()
                .all(|leg| net.evidence(&leg.segment_id).unwrap().applies_on(BASELINE)));
        }
        let river = ModeSet::only(TransportMode::InlandWaterway);
        for (first, last) in [
            ("river:yangtze:0", "river:yangtze:2"),
            ("river:ganges_brahmaputra:0", "river:ganges_brahmaputra:1"),
            ("river:nile:0", "river:nile:0"),
        ] {
            let req = query(
                &net.segment(first).unwrap().from,
                &net.segment(last).unwrap().to,
                river,
            );
            let route = net.route(&req).unwrap();
            assert!(route
                .legs
                .iter()
                .all(|l| l.mode == TransportMode::InlandWaterway));
            describe(&net, &route);
        }
        let land = ModeSet::only(TransportMode::Domestic).with(TransportMode::Rail);
        let italy = query("area:swiss_confederation", "area:kingdom_of_italy", land);
        let crossing = "rail:chiasso_como_san_giovanni";
        let trip = net.route(&italy).unwrap();
        describe(&net, &trip);
        assert_eq!(trip.legs.first().unwrap().mode, TransportMode::Domestic);
        assert_eq!(trip.legs.last().unwrap().mode, TransportMode::Domestic);
        assert_eq!(trip.legs.iter().filter(|leg| leg.segment_id == crossing).count(), 1);
        assert!(trip.legs[1..trip.legs.len()-1].iter().all(|leg| leg.mode == TransportMode::Rail));
        assert!(!net.evidence(crossing).unwrap().applies_on("1876-09-27"));
        assert!(net.evidence(crossing).unwrap().applies_on("1876-09-28"));
        net.set_availability(crossing, false, 0).unwrap();
        assert_eq!(net.route(&italy), Err(RouteError::Disrupted));
        let amazon = query(
            "landing:peru_1900:iquitos",
            "landing:brazil_1900:belem",
            river,
        );
        let route = net.route(&amazon).unwrap();
        describe(&net, &route);
        assert_eq!(
            route
                .legs
                .iter()
                .map(|l| l.segment_id.as_str())
                .collect::<Vec<_>>(),
            ["river:amazon:0", "river:amazon:1"]
        );
        assert_eq!(net.unit_at(&route.legs[0].to), Some("brazil_1900"));
        net.set_availability("river:amazon:0", false, 0).unwrap();
        assert_eq!(
            net.coverage("landing:peru_1900:iquitos"),
            NodeCoverage::Connected
        ); // transfer still open
        assert_eq!(net.route(&amazon), Err(RouteError::Disrupted));
        assert!(net.segment("river:congo:0").is_none());
        assert!(net.segment("river:chao_phraya_mekong:1").is_none());
        assert_eq!(net.coverage("place:paris_basin"), NodeCoverage::Unrefined);
        assert_eq!(net.coverage("unregistered"), NodeCoverage::Unknown);
        let unknown = query("place:paris_basin", "place:paris", ModeSet::ALL);
        assert!(matches!(
            net.route(&unknown),
            Err(RouteError::UnrefinedEndpoint(_))
        ));
        assert_eq!(net.unit_at("hub:external:djibouti"), None);
        assert_eq!(
            net.domestic_statistics("ethiopian_empire")
                .unwrap()
                .rail_route_km,
            0
        );
        assert!(net
            .segments()
            .all(|s| !(s.id.starts_with("access:") && s.mode == TransportMode::Rail)));
    }
}
