pub(crate) mod logistics;
use crate::{
    camera::{self, Camera, EARTH},
    formal_ui::Skin,
    landmarks::{
        ModelBounds, ModelKey, ModelPose, RegionalSource, VisibleModel, MISSISSIPPI, SHARDS,
    },
    map_markers,
    overlay::Mesh,
    transport_ui::ObjectId,
    ui::Mode,
};
use glam::{DVec3, Vec2};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::atomic::{AtomicU64, Ordering},
    sync::Arc,
};
use wwo_map_lab::{
    formal_bootstrap::InitialWorld,
    transport::{
        geometry::NetworkGeometry,
        models::{ModelLod, TransportModel, TRACK_RAILHEAD_M},
        InterruptionCause, NetworkLayer, NodeKind, Route, TransportMode, TransportNetwork,
    },
};

const MODEL_BUDGET: usize = 48;
const MARKER_BUDGET: usize = 48;
const DARK: [u8; 4] = [23, 32, 39, 244];
pub(crate) const BLOCKED: [u8; 4] = [245, 110, 81, 250];
pub(crate) const RESTRICTED: [u8; 4] = [249, 171, 102, 244];
const RIVER: [u8; 4] = [77, 152, 204, 202];
const SELECTED: [u8; 4] = [255, 219, 131, 252];
const FLOW: [u8; 4] = [255, 191, 88, 254];
pub(crate) const SUPPLY_LAND: [u8; 4] = [244, 196, 107, 255];
pub(crate) const SUPPLY_SEA: [u8; 4] = [112, 207, 224, 255];
const SEA_RELATION_INK: [u8; 4] = [183, 154, 110, 126];
const SEA_GEOMETRY: &[u8] = include_bytes!("../../../data/world_map/shipping_geometry.json");
const CELL_COUNT: usize = 12;
static DRAW_REVISION: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
mod geometry_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_map_lab::{formal_bootstrap::WorldBootstrap, transport::map_data::load_world_network};

    #[test]
    fn maritime_identity_ports_are_present_in_the_transport_scene() {
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let bootstrap = WorldBootstrap::load_from(&data).unwrap();
        let network = load_world_network(bootstrap.sources(), 0).unwrap();
        let scene = TransportScene::new(&network).unwrap();
        for (port, point, services) in [
            ("water:khedivate_of_egypt:port_said", [32.290008, 31.25999],
                &["sea:038", "sea:039", "sea:041", "sea:042"][..]),
            ("water:brazil_1900:santos", [-46.328496, -23.961836],
                &["sea:054", "sea:055"][..]),
        ] {
            let (index, terminal) = scene.terminals.iter().enumerate()
                .find(|(_, terminal)| terminal.id == port)
                .unwrap_or_else(|| panic!("operating port {port} is absent from TransportScene"));
            assert_eq!(terminal.kind, NodeKind::Port);
            assert_eq!(network.node_coordinates(port), Some(point));
            assert!(terminal.point.distance(radial(point)) < 1e-12);
            let cell = cell_index(terminal.point.to_array().map(cell_axis));
            assert!(scene.terminal_cells[cell].contains(&index), "{port} is absent from the scene's spatial index");
            for service in services {
                let segment = network.segment(service).unwrap();
                assert_eq!(segment.mode, TransportMode::Shipping);
                assert!(segment.from == port || segment.to == port, "{service} is not attached to {port}");
                assert!(scene.incident[port].contains(&segment.id), "{service} is absent from {port}'s scene connections");
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryEvidence {
    HistoricalCorridor,
    EstimatedCorridor,
    EstimatedSeaTrack,
    SeaRelation,
    Schematic,
    Unmapped,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SeaGeometryKind {
    EstimatedTrack,
    ServiceRelation,
}

#[derive(Deserialize)]
struct SeaGeometryRecord {
    service: String,
    from_port: String,
    to_port: String,
    kind: SeaGeometryKind,
    max_mpp: f64,
    points: Vec<[f64; 2]>,
}

struct SeaGeometry {
    kind: SeaGeometryKind,
    max_mpp: f64,
    path: Path,
}

impl SeaGeometry {
    fn load(network: &TransportNetwork, opening: &NetworkGeometry) -> io::Result<BTreeMap<String, Self>> {
        let records: Vec<SeaGeometryRecord> = serde_json::from_slice(SEA_GEOMETRY)?;
        let mut corridors = BTreeMap::new();
        for (id, track) in &opening.tracks {
            if network.segment(id).is_some_and(|edge| edge.mode == TransportMode::Shipping) {
                corridors.insert(id.clone(), Self {
                    kind: SeaGeometryKind::EstimatedTrack,
                    max_mpp: camera::ENTER,
                    path: Path::new(track.globe_points()),
                });
            }
        }
        // Keep only services without audited waypoints (e.g. additional local channels).
        for record in records {
            let invalid = || io::Error::new(io::ErrorKind::InvalidData,
                format!("invalid sea geometry for {}", record.service));
            let Some(edge) = network.segment(&record.service) else { continue; };
            if opening.tracks.contains_key(&edge.id) { continue; }
            if edge.mode != TransportMode::Shipping || edge.from != record.from_port || edge.to != record.to_port
                || !record.max_mpp.is_finite() || record.max_mpp <= 0.
                || record.points.len() < 2
                || record.points.iter().any(|&[lon, lat]| {
                    !(-180. ..=180.).contains(&lon) || !(-90. ..=90.).contains(&lat)
                })
            {
                return Err(invalid());
            }
            let path = Path::new(record.points.iter().copied());
            if path.spans.len() + 1 != record.points.len() || corridors.contains_key(&record.service) {
                return Err(invalid());
            }
            corridors.insert(record.service, Self { kind: record.kind, max_mpp: record.max_mpp, path });
        }
        Ok(corridors)
    }

    fn navigation_path(&self) -> Option<&Path> {
        (self.kind == SeaGeometryKind::EstimatedTrack).then_some(&self.path)
    }
}

// Cold ground survives a save change. Share only its immutable centre lines,
// never the old world's availability, selection, movement or view state.
pub(crate) struct GroundRails(Vec<(String, Arc<Path>)>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct SupplyRevision {
    pub(crate) topology: wwo_map_lab::military_grid::GridTopology,
    geometry: u64,
    availability: u64,
}

impl SupplyRevision {
    pub(crate) fn read(world: &InitialWorld) -> Self {
        Self { topology: world.military_grid_topology(), geometry: world.network_geometry_revision(),
            availability: world.transport().availability_revision() }
    }
}

// Military supply uses a subset of the existing transport geometry. These
// are the only segment attributes its strokes and terminal diamonds need.
#[derive(Clone, Copy)]
struct LinkInk {
    mode: TransportMode,
    direct: bool,
    status: Option<[u8; 4]>,
}

impl LinkInk {
    fn read(network: &TransportNetwork, id: &str, date: &str) -> Option<Self> {
        let edge = network.segment(id)?;
        let evidence = network.evidence(id).filter(|e| e.applies_on(date))?;
        let access = network.availability(id)?;
        let status = if !access.open || access.capacity_units == 0 { Some(BLOCKED) }
            else if access.capacity_units < edge.profile.capacity_units { Some(RESTRICTED) }
            else { None };
        Some(Self { mode:edge.mode, direct:evidence.layer != NetworkLayer::Domestic, status })
    }
}

struct SupplyInk {
    revision: SupplyRevision,
    date: String,
    // An unavailable record is not evidence of an open corridor.
    segments: BTreeMap<String, Option<LinkInk>>,
}

pub struct TransportScene {
    backbone: BTreeMap<String, Arc<Path>>,
    schematic: BTreeMap<String, Path>,
    // Access to a statistical area is a relation, never a physical course.
    // Only an explicit freight preview may draw these reference points.
    summary_access: BTreeMap<String, Path>,
    sea: BTreeMap<String, SeaGeometry>,
    regions: Vec<Region>,
    incident: BTreeMap<String, Vec<String>>,
    supply: Option<SupplyInk>,
    terminals: Vec<Terminal>,
    terminal_cells: Vec<Vec<usize>>,
    opening_dates: Vec<String>,
    previous_view: Option<MapView>,
    previous_legs: Vec<String>,
    previous_selection: Option<ObjectId>,
    vehicle_segments: Vec<String>,
    vehicle_hits: Vec<VehicleHit>,
    overlay: Mesh,
    revision: u64,
    visible: Vec<VisibleNode>,
    pub(crate) terminal_bounds: Vec<[f32; 4]>,
    paths: Vec<VisiblePath>,
    corridor_page: Option<(usize, usize)>,
}

struct Terminal {
    id: String,
    point: DVec3,
    kind: NodeKind,
}

struct VisibleNode {
    position: Vec2,
    id: String,
    terminal: usize,
    radius: f32,
    port: bool,
    drawn: bool,
}

struct VisiblePath {
    id: String,
    fragments: Vec<(Vec2, Vec2)>,
    dash_strokes: Option<Vec<(Vec2, Vec2)>>,
}

impl VisiblePath {
    fn strokes(&self) -> &[(Vec2, Vec2)] {
        self.dash_strokes.as_deref().unwrap_or(&self.fragments)
    }
}

struct VehicleHit {
    area: [f32; 4],
    id: ObjectId,
}

struct VehiclePose<'a> {
    segment_id: &'a str,
    reservation_id: u64,
    alongside_seaport: Option<&'a str>,
    mode: TransportMode,
    direction: f64,
    freight: bool,
    progress: f64,
}

impl<'a> VehiclePose<'a> {
    fn live(world: &InitialWorld, v: wwo_map_lab::transport::operations::ActiveVehicle<'a>) -> Option<Self> {
        let edge = world.transport().segment(v.segment_id)?;
        if edge.mode != v.mode || !v.progress.is_finite() { return None; }
        let direction = if edge.from == v.from && edge.to == v.to {
            1.
        } else if edge.from == v.to && edge.to == v.from {
            -1.
        } else { return None; };
        Some(Self { segment_id: v.segment_id, reservation_id: v.reservation_id,
            alongside_seaport: v.alongside_seaport, mode: v.mode, direction,
            freight: v.freight, progress: f64::from(v.progress.clamp(0., 1.)) })
    }
}

struct Region {
    source: &'static RegionalSource,
    geometry: io::Result<RegionalGeometry>,
    active: bool,
}

struct RegionalGeometry {
    period: Period,
    routes: BTreeMap<String, Path>,
}

#[derive(PartialEq)]
struct MapView {
    projection: ([[f64; 3]; 3], [f64; 2]),
    size: [u32; 2],
    mpp: f64,
    pitch: f64,
    mode: Mode,
    picking: bool,
    ground_routes: bool,
    date: String,
    availability: u64,
    vehicle_segment: Option<String>,
}

#[derive(Deserialize)]
struct Shard {
    metadata: Period,
    evidence_catalog: Catalogue,
}
#[derive(Deserialize)]
struct Period {
    valid_from: String,
    valid_to: String,
}
impl Period {
    fn contains(&self, date: &str) -> bool {
        self.valid_from.as_str() <= date && date < self.valid_to.as_str()
    }
}
#[derive(Deserialize)]
struct Catalogue {
    facts: Vec<Fact>,
}
#[derive(Deserialize)]
struct Fact {
    value: Reference,
}
#[derive(Deserialize)]
#[serde(tag = "kind")]
enum Reference {
    #[serde(rename = "rail")]
    Rail {
        places: Vec<String>,
        geometry: Line,
        geometry_status: String,
    },
    #[serde(rename = "corridor")]
    Corridor {
        segment_id: String,
        geometry: Line,
        geometry_status: String,
    },
    #[serde(other)]
    Other,
}
#[derive(Deserialize)]
struct Line {
    coordinates: Vec<[f64; 2]>,
}

impl Region {
    fn current(&self) -> Option<&RegionalGeometry> {
        if self.active { self.geometry.as_ref().ok() } else { None }
    }

    fn load(
        source: &RegionalSource,
        network: &TransportNetwork,
        rail_pairs: &BTreeMap<(String, String), Vec<String>>,
    ) -> io::Result<RegionalGeometry> {
        let shard: Shard = serde_json::from_slice(source.bytes)?;
        let mut geometry = RegionalGeometry {
            period: shard.metadata,
            routes: BTreeMap::new(),
        };
        for fact in shard.evidence_catalog.facts {
            match fact.value {
                Reference::Rail {
                    places,
                    geometry: line,
                    geometry_status,
                } if geometry_status == "BOUNDED_HISTORICAL_CORRIDOR_REFERENCE" => {
                    for (i, first) in places.iter().enumerate() {
                        for second in places.iter().skip(i + 1) {
                            let pair = (first.min(second).clone(), first.max(second).clone());
                            for id in rail_pairs.get(&pair).into_iter().flatten() {
                                let edge = network.segment(id).expect("indexed rail segment");
                                let (Some(a), Some(b)) = (
                                    network.node_coordinates(&edge.from),
                                    network.node_coordinates(&edge.to),
                                ) else {
                                    continue;
                                };
                                if let Some(path) = slice_reference(
                                    &places,
                                    &line.coordinates,
                                    [&edge.from, &edge.to],
                                    [a, b],
                                ) {
                                    geometry.routes.entry(edge.id.clone()).or_insert(path);
                                }
                            }
                        }
                    }
                }
                Reference::Corridor {
                    segment_id,
                    geometry: line,
                    geometry_status,
                } if geometry_status == "BOUNDED_HISTORICAL_CORRIDOR_REFERENCE" => {
                    let Some(edge) = network.segment(&segment_id) else {
                        return Err(io::Error::other(format!(
                            "regional geometry has unknown segment {segment_id}"
                        )));
                    };
                    geometry
                        .routes
                        .insert(edge.id.clone(), Path::new(line.coordinates));
                }
                _ => {}
            }
        }
        Ok(geometry)
    }
}

struct Path {
    spans: Vec<Span>,
    part_ends: Vec<f64>,
    chunks: Vec<PathChunk>,
    ground_rail: bool,
    length: f64,
    center: DVec3,
    radius: f64,
}

const SPANS_PER_CHUNK: usize = 32;

struct PathChunk {
    center: DVec3,
    radius: f64,
}

struct ViewReach {
    center: DVec3,
    radius: f64,
}

impl ViewReach {
    fn intersects(&self, center: DVec3, radius: f64) -> bool {
        let angle = (self.radius + radius) / EARTH;
        angle >= std::f64::consts::PI || self.center.dot(center) >= angle.cos()
    }
}

struct Span {
    start: DVec3,
    end: DVec3,
    forward: DVec3,
    start_m: f64,
    end_m: f64,
}

impl Span {
    fn at(&self, distance: f64) -> (DVec3, DVec3) {
        let (sin, cos) = ((distance - self.start_m) / EARTH).sin_cos();
        (
            self.start * cos + self.forward * sin,
            self.forward * cos - self.start * sin,
        )
    }
}

fn radial(point: [f64; 2]) -> DVec3 {
    DVec3::from_array(camera::frame(point)[2])
}

impl Path {
    fn new(points: impl IntoIterator<Item = [f64; 2]>) -> Self {
        Self::from_parts([points])
    }

    fn from_parts<I: IntoIterator<Item = [f64; 2]>>(parts: impl IntoIterator<Item = I>) -> Self {
        let mut spans = Vec::new();
        let mut part_ends = Vec::new();
        let mut length = 0.0;
        for part in parts {
            let mut points = part.into_iter().map(radial);
            let Some(mut start) = points.next() else { continue; };
            if length > 0. { part_ends.push(length); }
            for end in points {
                let normal = start.cross(end);
                let angle = normal.length().atan2(start.dot(end));
                if angle > 1e-10 && angle < std::f64::consts::PI - 1e-10 {
                    let end_m = length + angle * EARTH;
                    spans.push(Span {
                        start,
                        end,
                        forward: normal.cross(start).normalize(),
                        start_m: length,
                        end_m,
                    });
                    length = end_m;
                }
                start = end;
            }
        }
        let extent = |spans: &[Span], center: DVec3| spans.iter().map(|s| {
            let middle = s.at((s.start_m + s.end_m) * 0.5).0;
            center.angle_between(middle) * EARTH + (s.end_m - s.start_m) * 0.5
        }).fold(0., f64::max);
        let center = spans.iter().map(|s| s.start + s.end).sum::<DVec3>().try_normalize().unwrap_or(DVec3::X);
        let radius = extent(&spans, center);
        let chunks = spans.chunks(SPANS_PER_CHUNK).map(|spans| {
            let center = spans[0].start;
            PathChunk { center, radius: extent(spans, center) }
        }).collect();
        Self { spans, part_ends, chunks, length, center, radius, ground_rail: false }
    }

    fn at(&self, distance: f64) -> Option<(DVec3, DVec3)> {
        let distance = distance.clamp(0.0, self.length);
        let index = self.spans.partition_point(|span| span.end_m < distance);
        self.spans.get(index).map(|span| span.at(distance))
    }
}

fn slice_reference(
    places: &[String],
    points: &[[f64; 2]],
    ids: [&str; 2],
    endpoints: [[f64; 2]; 2],
) -> Option<Path> {
    let last = points.len().checked_sub(1)?;
    let nearest = |id: &str, point| {
        let place = places.iter().position(|place| place == id)?;
        if place == 0 {
            return Some(0);
        }
        if place + 1 == places.len() {
            return Some(last);
        }
        let target = radial(point);
        points
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                radial(**a)
                    .distance_squared(target)
                    .total_cmp(&radial(**b).distance_squared(target))
            })
            .map(|(index, _)| index)
    };
    let first = nearest(ids[0], endpoints[0])?;
    let last = nearest(ids[1], endpoints[1])?;
    let path = if first < last {
        Path::new(points[first..=last].iter().copied())
    } else {
        Path::new(points[last..=first].iter().rev().copied())
    };
    (path.length > 0.0).then_some(path)
}

impl TransportScene {
    // The cold ground builder supplies the same station approaches, land
    // chords and bridge joins used by close-up rail. Retain the catalogue
    // path for legacy worlds without a ground layer.
    pub(crate) fn install_rail<I: IntoIterator<Item = [f64; 2]>>(
        &mut self, id: &str, parts: impl IntoIterator<Item = I>,
    ) {
        if !self.backbone.contains_key(id) && !self.schematic.contains_key(id) { return; }
        let mut path = Path::from_parts(parts);
        if !path.spans.is_empty() {
            path.ground_rail = true;
            self.schematic.remove(id);
            self.backbone.insert(id.to_owned(), Arc::new(path));
        }
    }

    pub(crate) fn rail_sample(&self, id:&str, progress:f64, reversed:bool) -> Option<(crate::freight_overlay::PathSample, f64)> {
        let path=self.backbone.get(id).filter(|path|path.ground_rail)?;
        let along=if reversed {1.-progress} else {progress};
        let (unit,tangent)=path.at(along*path.length)?;
        Some((crate::freight_overlay::PathSample {
            lon_lat:camera::geographic(unit.to_array()), unit:unit.to_array(),
            tangent:if reversed { -tangent } else { tangent }.to_array(),
        }, path.length))
    }

    // Only rotate the visible freight body. The centre, mileage and signed
    // tangent used by the timetable and screen clusters stay on the centreline.
    pub(crate) fn freight_rail_heading(&self, id: &str, distance: f64, reversed: bool,
        mpp: f64, sample: crate::freight_overlay::PathSample) -> Option<[f64;3]> {
        let path = self.backbone.get(id).filter(|path| path.ground_rail)?;
        // Match the resident locomotive's longitudinal expansion.
        let half = (15.*mpp).min(540.) * (1. + 0.28*camera::smooth(28.,62.5,mpp));
        let reach = half.min(distance).min(path.length-distance);
        if reach < 0.01 { return None; }
        let first = path.spans.partition_point(|s| s.end_m <= distance-reach);
        let end = path.spans.partition_point(|s| s.start_m < distance+reach);
        if end <= first+1 { return None; }
        let split = path.part_ends.partition_point(|&s| s < distance);
        let clearance = path.part_ends[split.saturating_sub(1)..(split+1).min(path.part_ends.len())]
            .iter().map(|s| (s-distance).abs()).fold(f64::INFINITY, f64::min);
        if clearance <= half { return None; }
        let spans = &path.spans[first..end];
        let mut weight = camera::smooth(half, 2.*half, clearance);
        // Fade the correction before either end reaches a sharp join.
        // Only the body interval contributes to the chord below.
        let guard_start = path.spans.partition_point(|s| s.end_m <= distance-2.*half);
        let guard_end = path.spans.partition_point(|s| s.start_m < distance+2.*half);
        for pair in path.spans[guard_start..guard_end].windows(2) {
            let away = camera::smooth(half, 2.*half, (pair[1].start_m-distance).abs());
            let alignment = pair[0].at(pair[0].end_m).1.dot(pair[1].forward);
            let bend = if pair[0].end.distance(pair[1].start)*EARTH >= 0.01 {
                0.
            } else { camera::smooth(0.94, 0.985, alignment) };
            weight = weight.min(away.max(bend));
            if weight <= 0. { return None; }
        }
        let back = spans.first()?.at(distance-reach).0;
        let front = spans.last()?.at(distance+reach).0;
        let chord = if reversed { back-front } else { front-back };
        let tangent = DVec3::from_array(sample.tangent);
        let side = DVec3::from_array(sample.unit).cross(tangent);
        let along = chord.dot(tangent);
        if along <= 0. { return None; }
        // Limit the change at either end to one screen pixel even on a
        // compound curve. A looping alignment is not a through bend.
        let slope = chord.dot(side)/along;
        let limit = mpp/half;
        weight *= camera::smooth(0.94, 0.985, along/(2.*reach));
        let max = crate::cold_scene::consignments::POLITICAL_MAX;
        weight *= 1. - camera::smooth(0.82*max, max, mpp);
        if slope.abs() < 1e-8 || weight <= 0. { return None; }
        Some((tangent + side * (weight*slope.clamp(-limit,limit))).normalize().to_array())
    }

    pub(crate) fn ground_rails(&self) -> GroundRails {
        GroundRails(self.backbone.iter().filter(|(_, path)| path.ground_rail)
            .map(|(id, path)| (id.clone(), Arc::clone(path))).collect())
    }

    pub(crate) fn reuse_rails(&mut self, rails: &GroundRails) {
        for (id, path) in &rails.0 {
            if self.schematic.remove(id).is_some() || self.backbone.contains_key(id) {
                self.backbone.insert(id.clone(), Arc::clone(path));
            }
        }
    }

    pub fn new(network: &TransportNetwork) -> io::Result<Self> {
        let opening = network.map_geometry()?;
        let mut backbone = BTreeMap::new();
        let mut schematic = BTreeMap::new();
        let mut summary_access = BTreeMap::new();
        let mut incident: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut rail_pairs: BTreeMap<_, Vec<_>> = BTreeMap::new();
        let mut opening_dates = BTreeSet::new();
        for edge in network.segments() {
            if let Some(record) = network.evidence(&edge.id) {
                opening_dates.insert(record.opened_on.as_deref().unwrap_or(record.as_of));
            }
            for id in [&edge.from, &edge.to] {
                incident.entry(id.clone()).or_default().push(edge.id.clone());
            }
            if edge.mode == TransportMode::Domestic && edge.id.starts_with("access:")
                && network.evidence(&edge.id).is_some_and(|e| e.layer == NetworkLayer::Domestic)
                && network.node(&edge.from).is_some_and(|n| n.kind == NodeKind::Area)
            {
                // NetworkGeometry resolves area_reference_points and the
                // existing external gateway mapping without creating stops.
                if let (Some((_, area)), Some((_, city))) =
                    (opening.station(&edge.from), opening.station(&edge.to))
                {
                    summary_access.insert(edge.id.clone(), Path::new([area, city]));
                }
            }
            if let Some(track) = opening.tracks.get(&edge.id) {
                if edge.mode != TransportMode::Shipping {
                    backbone.insert(edge.id.clone(), Arc::new(Path::new(track.globe_points())));
                }
                continue;
            }
            if edge.mode == TransportMode::Rail {
                let pair = (edge.from.clone().min(edge.to.clone()), edge.from.clone().max(edge.to.clone()));
                rail_pairs.entry(pair).or_default().push(edge.id.clone());
            }
            let named_rail = edge.mode == TransportMode::Rail && !edge.prototype_only
                && network.evidence(&edge.id).is_some_and(|e| e.layer == NetworkLayer::Detailed && e.opened_on.is_some());
            if named_rail || edge.mode == TransportMode::Road && edge.prototype_only {
                if let (Some(from), Some(to)) = (
                    network.node_coordinates(&edge.from),
                    network.node_coordinates(&edge.to),
                ) {
                    schematic.insert(edge.id.clone(), Path::new([from, to]));
                }
            }
        }
        for edges in incident.values_mut() {
            edges.sort_by_key(|id| match network.segment(id).map(|s| s.mode) {
                Some(TransportMode::Shipping | TransportMode::InlandWaterway) => 0,
                Some(TransportMode::Rail | TransportMode::Road) => 1,
                Some(TransportMode::PortTransfer) => 2,
                _ => 3,
            });
        }
        let mut terminals = Vec::new();
        let mut terminal_cells = vec![Vec::new(); CELL_COUNT.pow(3)];
        for node in network.nodes() {
            // Area reference points are display anchors, never clickable physical stations.
            if node.kind == NodeKind::Area || !incident.contains_key(&node.id) {
                continue;
            }
            let coords = match opening.station(&node.id) {
                Some((station, _)) if station != node.id => continue, // no duplicate access marker
                Some((_, point)) => point,
                None => {
                    let Some(point) = network.node_coordinates(&node.id) else { continue; };
                    point
                }
            };
            let point = radial(coords);
            terminal_cells[cell_index(point.to_array().map(cell_axis))].push(terminals.len());
            terminals.push(Terminal { id: node.id.clone(), point, kind: node.kind });
        }
        Ok(Self {
            backbone,
            schematic,
            summary_access,
            sea: SeaGeometry::load(network, opening)?,
            terminals,
            terminal_cells,
            incident,
            supply: None,
            // Prepare the fixed embedded corridors once per network. Only the
            // derived paths survive construction, never the parsed catalogues.
            regions: SHARDS
                .iter()
                .chain([&MISSISSIPPI])
                .map(|source| Region {
                    source,
                    geometry: Region::load(source, network, &rail_pairs),
                    active: false,
                })
                .collect(),
            opening_dates: opening_dates.into_iter().map(str::to_owned).collect(),
            previous_view: None,
            previous_legs: Vec::new(),
            previous_selection: None,
            vehicle_segments: Vec::new(),
            vehicle_hits: Vec::new(),
            overlay: Mesh::default(),
            revision: 0,
            visible: Vec::new(),
            terminal_bounds: Vec::new(),
            paths: Vec::new(),
            corridor_page: None,
        })
    }

    fn refresh_supply(&mut self, world: &InitialWorld, date: &str) {
        let revision = SupplyRevision::read(world);
        let network = world.transport();
        if let Some(previous) = self.supply.as_mut().filter(|previous|
            previous.revision.topology == revision.topology)
        {
            if previous.revision == revision && previous.date == date { return; }
            let epoch = |day: &str| self.opening_dates.partition_point(|start| start.as_str() <= day);
            if previous.revision != revision || epoch(&previous.date) != epoch(date) {
                // Capacity projects can change the geometry revision without
                // changing the fixed set of resolved supply endpoints.
                for (id, ink) in &mut previous.segments {
                    *ink = LinkInk::read(network,id,date);
                }
                self.previous_view = None;
            }
            previous.revision = revision;
            previous.date = date.to_owned();
        } else {
            let segments = world.military_supply_segments().into_iter().map(|id| {
                let ink = LinkInk::read(network,&id,date);
                (id, ink)
            }).collect();
            self.supply = Some(SupplyInk { revision, date:date.to_owned(), segments });
            self.previous_view = None;
        }
    }

    pub(crate) fn reproject_supply(&mut self, camera:&Camera, size:[u32;2], date:&str,
        revision:SupplyRevision, ground_routes:bool) -> io::Result<bool> {
        if !self.supply.as_ref().is_some_and(|s|s.revision==revision && s.date==date) {
            return Ok(false);
        }
        self.project_map(camera,size,date,Mode::Military,None,None,None,false,ground_routes)?;
        Ok(true)
    }

    pub fn update_map(
        &mut self,
        camera: &Camera,
        size: [u32; 2],
        date: &str,
        mode: Mode,
        world: &InitialWorld,
        selection: Option<&ObjectId>,
        selected_route: Option<&Route>,
        picking: bool,
        ground_routes: bool,
    ) -> io::Result<()> {
        if mode == Mode::Military { self.refresh_supply(world,date); }
        self.project_map(camera,size,date,mode,Some(world),selection,selected_route,picking,ground_routes)
    }

    fn project_map(&mut self, camera:&Camera, size:[u32;2], date:&str, mode:Mode,
        world:Option<&InitialWorld>, selection:Option<&ObjectId>, selected_route:Option<&Route>,
        picking:bool, ground_routes:bool) -> io::Result<()> {
        let military = mode == Mode::Military;
        let network = world.map(|w| w.transport());
        let supply = self.supply.as_ref().filter(|_|military);
        let availability = match (supply,network) {
            (Some(s),_) => s.revision.availability,
            (_,Some(net)) => net.availability_revision(),
            _ => return Err(io::Error::other("缺少已发布的补给线路")),
        };
        let selected_route = selected_route.filter(|_| !military);
        let selection = selection.filter(|_| !military);
        let selected_leg_ids = || {
            selected_route.into_iter()
                .flat_map(|route| route.legs.iter().map(|leg| leg.segment_id.as_str()))
        };
        let vehicle = match selection {
            Some(ObjectId::Vehicle { reservation, .. }) => world.and_then(|w| w.transport_vehicle(*reservation)),
            _ => None,
        };
        let view = MapView {
            projection: camera.projection(size),
            size,
            mpp: camera.mpp,
            pitch: camera.pitch(),
            mode,
            picking,
            ground_routes,
            date: date.to_owned(),
            availability,
            vehicle_segment: vehicle.as_ref().map(|vehicle| vehicle.segment_id.to_owned()),
        };
        // Keep the projected routes on ordinary midnights. Rebuild on a
        // dated service, regional chart or jurisdiction transition.
        if let Some(previous) = &mut self.previous_view {
            let old = previous.date.as_str();
            let epoch = |day: &str| self.opening_dates.partition_point(|start| start.as_str() <= day);
            if old != date && epoch(old) == epoch(date)
                && self.regions.iter().filter_map(|region| region.geometry.as_ref().ok())
                    .all(|g| g.period.contains(old) == g.period.contains(date))
                && world.is_some_and(|w|w.sources().polities().values().all(|p| {
                    let active = |day: &str| p.valid_from.as_str() <= day && day < p.valid_to.as_str();
                    active(old) == active(date)
                })) {
                previous.date.clone_from(&view.date);
            }
        }
        if self.previous_view.as_ref() == Some(&view)
            && self.previous_selection.as_ref() == selection
            && self.previous_legs.iter().map(String::as_str).eq(selected_leg_ids())
        {
            return Ok(());
        }

        let link = |id: &str| match supply {
            Some(s) => s.segments.get(id).copied().flatten(),
            None => LinkInk::read(network?,id,date),
        };
        let crosses_border = |id:&str| world.is_some_and(|w| w.transport().segment(id)
            .is_some_and(|edge| endpoints_cross_jurisdiction(w,&edge.from,&edge.to,date)));
        let cause = |id:&str| network.and_then(|net| net.availability(id)).and_then(|a| a.cause);
        let selected_segment = match selection {
            Some(ObjectId::Segment(id)) => Some(id.as_str()),
            Some(ObjectId::Vehicle { segment, .. }) =>
                Some(vehicle.as_ref().map_or(segment.as_str(), |vehicle| vehicle.segment_id)),
            _ => None,
        };
        let selected_node = match selection {
            Some(ObjectId::Node(id)) => Some(id.as_str()),
            _ => None,
        };
        let highlighted = |id: &str| selected_segment == Some(id) || selected_leg_ids().any(|leg| leg == id);
        let midpoint = size.map(|dimension| f64::from(dimension) * 0.5);
        let center = DVec3::from_array(camera.vector(midpoint, size).unwrap_or(view.projection.0[2]));
        let reach = camera.extent(size, 0.) * EARTH + camera.mpp * 24.;
        let view_reach = ViewReach { center, radius: reach };
        for region in &mut self.regions {
            let distance = center.angle_between(radial(region.source.center)) * EARTH;
            let in_view = camera.mpp <= camera::ENTER && distance <= reach + region.source.radius_km * 1000.;
            if in_view {
                // Preserve first-use errors without blocking unrelated regions.
                if let Err(error) = &region.geometry {
                    return Err(io::Error::new(error.kind(), error.to_string()));
                }
                region.active = true;
            } else {
                region.active = region.current().is_some_and(|geometry| {
                    selected_segment.is_some_and(|id| geometry.routes.contains_key(id))
                });
            }
        }

        self.overlay.vertices.clear();
        self.overlay.indices.clear();
        self.visible.clear();
        self.terminal_bounds.clear();
        self.paths.clear();
        self.vehicle_segments.clear();
        let current = self.regions.iter()
            .filter_map(Region::current)
            .filter(|r| r.period.contains(date));
        let mut drawn = BTreeSet::new();
        let regional = current.clone().flat_map(|r| r.routes.iter())
            .filter(|(id, _)| !self.backbone.contains_key(*id));
        for (id, path, schematic) in self.backbone.iter().map(|(id, path)| (id, path.as_ref())).chain(regional)
            .map(|(id, path)| (id, path, false))
            .chain(self.schematic.iter().map(|(id, path)| (id, path, true)))
        {
            if !view_reach.intersects(path.center, path.radius) {
                continue;
            }
            let Some(edge) = link(id) else { continue; };
            // Land links are baked into the terrain below the handoff. Keep
            // shipping, river services and terminal interaction independent.
            let ground_rail = ground_routes && path.ground_rail;
            let handoff = if ground_rail { 95. } else { 145. };
            if ground_routes && camera.mpp < handoff
                && matches!(edge.mode, TransportMode::Rail | TransportMode::Road) {
                continue;
            }
            if edge.mode == TransportMode::Shipping || !drawn.insert(id) {
                continue;
            }
            let highlight = highlighted(id);
            let mapped = self.backbone.contains_key(id);
            let mut opacity = if mapped && !highlight {
                let limit = if edge.mode == TransportMode::Rail { 3000. } else { 3800. };
                route_opacity(camera.mpp, limit)
            } else { 1. };
            if mode == Mode::Political && !highlight {
                let end = if edge.mode == TransportMode::Road { 625. } else { 1250. };
                opacity *= 1. - crate::camera::smooth(end * 0.82, end, camera.mpp);
            }
            if ground_rail {
                // Complement the roadbed fade in globe.wgsl on the same centreline.
                opacity *= camera::smooth(95., 145., camera.mpp);
            }
            if opacity == 0. { continue; }
            if mode == Mode::Economic && camera.mpp <= 1200.
                && !schematic && (!ground_rail || camera.mpp >= 145.)
            {
                self.vehicle_segments.push(id.clone());
            }
            let status = edge.status;
            let color = if highlight { SELECTED } else { mode_ink(edge.mode) };
            let named_rail = schematic && edge.mode == TransportMode::Rail;
            if named_rail && camera.mpp > 1200. {
                continue;
            }
            let (mut width, mut ink) = if mode == Mode::Political {
                (1.1, status.map_or([177, 202, 204, 140], |c| with_alpha(c, 180)))
            } else {
                (1.3, status.map_or([161, 179, 175, 130], |c| with_alpha(c, 175)))
            };
            if schematic && !named_rail && (camera.mpp < 100. || (edge.mode == TransportMode::Road
                && (camera.mpp < 1000. || camera.mpp > 5500.)))
            {
                continue;
            }
            if mapped && status.is_none() {
                ink = with_alpha(color, if mode == Mode::Political { 144 } else { 174 });
            }
            if mode == Mode::Political && !highlight && status.is_none()
                && !crosses_border(id)
            {
                if !mapped { continue; }
                // Domestic links emerge only at local scale on the political overview.
                opacity *= route_opacity(camera.mpp, 1500.);
            }
            if military {
                width = SUPPLY_WIDTH;
                ink = status.unwrap_or(if edge.mode == TransportMode::InlandWaterway {
                    SUPPLY_SEA
                } else {
                    SUPPLY_LAND
                });
            } else if highlight {
                width += if mode == Mode::Political { 0.7 } else { 1.5 };
                ink = status.unwrap_or(SELECTED);
            }
            ink[3] = (f64::from(ink[3]) * opacity).round() as u8;
            if ink[3] == 0 { continue; }
            let mut path_hits = VisiblePath { id: id.clone(), fragments: Vec::new(), dash_strokes: schematic.then(Vec::new) };
            let (width, base) = route_base(military, width, ink);
            if ground_rail {
                draw_rail(&mut self.overlay, camera, size, &view_reach, path, width, base, &mut path_hits);
            } else {
                draw_path(&mut self.overlay, camera, size, &view_reach, path, width, base, &mut path_hits);
            }
            if military {
                draw_supply_core(&mut self.overlay, &path_hits, ink);
            } else if mode == Mode::Economic {
                draw_interruption(&mut self.overlay, &path_hits, cause(id), ink);
            }
            if !path_hits.strokes().is_empty() {
                self.paths.push(path_hits);
            }
        }

        for (id, geometry) in self.sea.iter().filter(|_| mode == Mode::Economic || military || picking) {
            let path = &geometry.path;
            let highlight = highlighted(id);
            let opacity = if highlight { 1. } else { route_opacity(camera.mpp, geometry.max_mpp) };
            if opacity == 0. || !view_reach.intersects(path.center, path.radius) {continue;}
            let Some(edge) = link(id) else {continue;};
            let mut path_hits = VisiblePath { id: id.clone(), fragments: Vec::new(), dash_strokes: Some(Vec::new()) };
            let (width, ink) = if military { (SUPPLY_WIDTH, SUPPLY_SEA) }
                else if highlight { (1.65, SELECTED) }
                else if geometry.kind == SeaGeometryKind::EstimatedTrack { (1.1, [90, 199, 190, 165]) }
                else { (0.95, SEA_RELATION_INK) };
            let (width, ink) = if mode == Mode::Economic || military {
                match edge.status {
                    Some(BLOCKED) => (1.8, BLOCKED),
                    Some(RESTRICTED) => (1.6, RESTRICTED),
                    _ => (width, ink),
                }
            } else { (width, ink) };
            let ink = with_alpha(ink, (f64::from(ink[3]) * opacity).round() as u8);
            if ink[3] == 0 { continue; }
            let (width, base) = route_base(military, width, ink);
            draw_path(&mut self.overlay, camera, size, &view_reach, path, width, base, &mut path_hits);
            if camera.mpp <= 1200. && mode == Mode::Economic && geometry.navigation_path().is_some() {
                self.vehicle_segments.push(id.clone());
            }
            if military {
                draw_supply_core(&mut self.overlay, &path_hits, ink);
            } else if mode == Mode::Economic {
                draw_interruption(&mut self.overlay, &path_hits, cause(id), ink);
            }
            if !path_hits.strokes().is_empty() {
                self.paths.push(path_hits);
            }
        }

        // Only reduce ordinary ink on the distant political globe. Leave
        // transport selection and the full hit radii unchanged.
        let distance_fade = if mode == Mode::Political && !picking && camera.level == camera::Level::World {
            camera::smooth(6500., 20500., camera.mpp) as f32
        } else { 0. };
        let mut proximity = TerminalProximity::default();
        let chord = 2. * (reach.min(std::f64::consts::PI * EARTH) / (2. * EARTH)).sin();
        let low = (center - DVec3::splat(chord)).to_array().map(cell_axis);
        let high = (center + DVec3::splat(chord)).to_array().map(cell_axis);
        for x in low[0]..=high[0] {
            for y in low[1]..=high[1] {
                for z in low[2]..=high[2] {
                    for &index in &self.terminal_cells[cell_index([x, y, z])] {
                        let terminal = &self.terminals[index];
                        let Some(position) = project(camera, size, terminal.point).filter(|p| visible(*p, size, 12.))
                            else { continue; };
                        let mut status = None;
                        let mut international = false;
                        let mut water = false;
                        let mut has_direct_link = false;
                        let mut connected = false;
                        let mut highlighted_terminal = selected_node == Some(terminal.id.as_str());
                        for id in self.incident[&terminal.id].iter() {
                            let Some(edge) = link(id) else { continue; };
                            connected = true;
                            highlighted_terminal |= highlighted(id);
                            has_direct_link |= edge.direct;
                            if !edge.direct {
                                continue;
                            }
                            water |= matches!(edge.mode, TransportMode::Shipping | TransportMode::InlandWaterway);
                            if mode == Mode::Political {
                                international |= crosses_border(id);
                            }
                            if status.is_none() || edge.status == Some(BLOCKED) {status = edge.status;}
                        }
                        if !connected && !highlighted_terminal {
                            continue;
                        }
                        let port = terminal.kind == NodeKind::Port;
                        let destination = picking && (port || terminal.kind == NodeKind::City && camera.mpp <= camera::ENTER)
                            && world.is_some_and(|w|w.can_book_transport_to(&terminal.id));
                        let context = destination || match mode {
                            Mode::Political => international || status.is_some() || port && camera.mpp <= 1200.,
                            Mode::Economic => water || camera.mpp <= camera::ENTER,
                            Mode::Military => camera.mpp <= 1200. || port && camera.mpp <= 3000.,
                            Mode::Geographic => false,
                        };
                        let supply_port = military && port;
                        let radius = map_markers::DIAMOND_RADIUS + if supply_port { 2. } else { 0. };
                        if context || highlighted_terminal {
                            let crowd = if distance_fade > 0. {
                                let nearby = if highlighted_terminal { 0. } else { proximity.near(position.to_array()) };
                                proximity.add(position.to_array());
                                nearby * distance_fade
                            } else { 0. };
                            let fade = if !highlighted_terminal && status.is_none() { distance_fade } else { 0. };
                            // Status terminals stay larger and fully opaque, even at orbit.
                            let compact_status = if !highlighted_terminal && status.is_some() {
                                distance_fade
                            } else {0.};
                            let scale = 1. - 0.69 * fade - 0.35 * compact_status;
                            let ink_radius = radius * scale;
                            // Reserve brackets at full size on an active terminal.
                            // A compact caption already adds at least two pixels
                            // around its own frame. Keep the entire pick disc clear.
                            let extent = (ink_radius + 3.7).max(radius);
                            self.terminal_bounds.push([position.x-extent, position.y-extent, extent*2., extent*2.]);
                            if supply_port {
                                map_markers::diamond(&mut self.overlay, position.to_array(), radius, SUPPLY_SEA, true);
                                map_markers::diamond(&mut self.overlay, position.to_array(), 3., [255; 4], true);
                            } else {
                                let first=self.overlay.vertices.len();
                                terminal_marker(&mut self.overlay, position, radius, port, has_direct_link);
                                // Scale the whole glyph about the station. Otherwise the fixed
                                // rim and drop shadow become wider than the blue or gold centre.
                                if fade > 0. || compact_status > 0. {
                                    for v in &mut self.overlay.vertices[first..] {
                                        let mut delta = Vec2::from_array(v.position) - position;
                                        // The opaque diamond carries the port/land colour. Only
                                        // narrow the translucent rim and shadow around that ink.
                                        if crowd > 0. && v.color[3] < 255 {
                                            let shadow = v.color[3] < 160;
                                            let local = delta - if shadow { Vec2::Y * 0.85 } else { Vec2::ZERO };
                                            let extent = local.abs().max_element().max(1.);
                                            let shift = if extent > radius {-0.79} else {0.62};
                                            delta += local * (shift * crowd / extent);
                                            if shadow {
                                                delta.y -= 0.4 * crowd;
                                                v.color[3] = (f32::from(v.color[3]) * (1. - 0.55 * crowd)).round() as u8;
                                            }
                                        }
                                        v.position = (position + delta * scale).to_array();
                                        v.color[3] = (f32::from(v.color[3]) * (1. - 0.58 * fade)).round() as u8;
                                    }
                                }
                                // Keep the original hit envelope and all availability marks.
                                if picking && selected_route.is_some() && !highlighted_terminal {
                                    for v in &mut self.overlay.vertices[first..] {v.color[3]=v.color[3].min(116);}
                                }
                            }
                            if let Some(ink) = status {
                                let d = ink_radius - 0.75 * compact_status - 0.8 * crowd;
                                let x = position.x + d - 1.;
                                let y = position.y - d - 1.;
                                let side = 2.7 + 0.65 * compact_status;
                                if compact_status > 0. {
                                    let rim = 1. - 0.4 * crowd;
                                    self.overlay.rect(x-rim,y-rim,side+2.*rim,side+2.*rim,[15,23,27,(236.*compact_status) as u8]);
                                }
                                self.overlay.rect(x,y,side,side,ink);
                            }
                            if highlighted_terminal {
                                selection_corners(&mut self.overlay, position, radius + 3.);
                            }
                        }
                        if context || highlighted_terminal || mode == Mode::Economic {
                            self.visible.push(VisibleNode {
                                position, id: terminal.id.clone(), terminal: index, radius: radius + 2., port,
                                drawn: context || highlighted_terminal,
                            });
                        }
                    }
                }
            }
        }

        if mode == Mode::Economic && camera.mpp <= 40. {
            for &(port, basin) in DOCK_BASINS {
                if center.angle_between(radial(basin)) * EARTH <= reach {
                    self.vehicle_segments.extend(self.incident.get(port).into_iter().flatten().filter(|id|
                        network.and_then(|net|net.segment(id)).is_some_and(|s| s.mode == TransportMode::PortTransfer)).cloned());
                }
            }
        }
        self.vehicle_segments.sort_unstable();
        self.vehicle_segments.dedup();
        self.previous_view = Some(view);
        self.previous_legs = selected_leg_ids().map(str::to_owned).collect();
        self.previous_selection = selection.cloned();
        self.revision = next_revision();
        Ok(())
    }

    pub fn segment_geometry(&self, id: &str) -> GeometryEvidence {
        if let Some(geometry) = self.sea.get(id) {
            if geometry.navigation_path().is_some() { GeometryEvidence::EstimatedSeaTrack }
            else { GeometryEvidence::SeaRelation }
        } else if self.backbone.contains_key(id) {
            GeometryEvidence::EstimatedCorridor
        } else if self.previous_view.as_ref().is_some_and(|view| self.reference_path(id, &view.date).is_some()) {
            GeometryEvidence::HistoricalCorridor
        } else if self.schematic.contains_key(id) {
            GeometryEvidence::Schematic
        } else {
            GeometryEvidence::Unmapped
        }
    }

    pub fn sea_relation_visible(&self) -> bool {
        self.paths.iter().any(|path| self.sea.get(&path.id)
            .is_some_and(|geometry| geometry.kind == SeaGeometryKind::ServiceRelation))
    }

    pub fn node_corridors(&self, id: &str) -> &[String] {
        self.incident.get(id).map_or(&[], Vec::as_slice)
    }

    fn reference_path(&self, id: &str, date: &str) -> Option<&Path> {
        self.backbone.get(id).map(Arc::as_ref).or_else(|| {
            self.regions.iter().filter_map(Region::current).filter(|r| r.period.contains(date))
                .find_map(|r| r.routes.get(id))
        })
    }

    pub fn pick(&self, cursor: [f64; 2]) -> Option<ObjectId> {
        let [x, y] = cursor.map(|coordinate| coordinate as f32);
        if let Some(hit)=self.vehicle_hits.iter().rev().find(|hit| {
            let [left, top, w, h] = hit.area;
            x >= left && x <= left + w && y >= top && y <= top + h
        }) {return Some(hit.id.clone());}
        let pointer = Vec2::new(x, y);
        if let Some(node) = self.nearest_node(pointer) {
            return Some(ObjectId::Node(node.id.clone()));
        }
        let subtle = self.previous_view.as_ref().is_some_and(|view| view.mode == Mode::Political);
        let hit_radius: f32 = if subtle { 2.4 } else { 4. };
        self.paths.iter().filter_map(|path| {
            let distance = path.strokes().iter().map(|&(a, b)| distance_to_stroke(pointer, a, b))
                .min_by(f32::total_cmp)?;
            (distance <= hit_radius.powi(2)).then_some((distance, &path.id))
        }).min_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, id)| ObjectId::Segment(id.clone()))
    }

    pub fn pick_destination(&self, cursor: [f64; 2], world: &InitialWorld) -> Option<&str> {
        let pointer = Vec2::new(cursor[0] as f32, cursor[1] as f32);
        self.nearest_node_where(pointer, |node| {
            matches!(self.terminals[node.terminal].kind, NodeKind::City | NodeKind::Port)
                && world.can_book_transport_to(&node.id)
        }).map(|node| node.id.as_str())
    }

    fn nearest_node(&self, pointer: Vec2) -> Option<&VisibleNode> {
        self.nearest_node_where(pointer, |_| true)
    }

    fn nearest_node_where(&self, pointer: Vec2, eligible: impl Fn(&VisibleNode) -> bool) -> Option<&VisibleNode> {
        self.visible.iter().filter(|node| {
            node.drawn
                && node.position.distance_squared(pointer) <= node.radius.powi(2)
                && eligible(node)
        }).min_by(|a, b| {
            a.position.distance_squared(pointer).total_cmp(&b.position.distance_squared(pointer))
                .then_with(|| b.port.cmp(&a.port))
        })
    }

    fn nearest_terminal(&self, cursor: [f64; 2]) -> Option<usize> {
        self.nearest_node(Vec2::new(cursor[0] as f32, cursor[1] as f32)).map(|node| node.terminal)
    }

    pub fn next_corridors(&mut self, cursor: [f64; 2]) -> bool {
        let Some(index) = self.nearest_terminal(cursor) else { return false; };
        let page = self.corridor_page.filter(|(i, _)| *i == index).map_or(0, |(_, p)| p);
        self.corridor_page = Some((index, page.wrapping_add(1)));
        true
    }

    pub fn caption(
        &self,
        skin: &Skin,
        cursor: [f64; 2],
        size: [u32; 2],
        world: &wwo_map_lab::formal_bootstrap::InitialWorld,
        meshes: &mut [(Mesh, crate::ui::Ink)],
    ) {
        let network = world.transport();
        if self.visible.is_empty() {
            return;
        }
        // Map panels use a solid surface; text uses the HUD glyph atlas.
        let [(marks, crate::ui::Ink::Solid), _, _, _, _, _, _, (panel, crate::ui::Ink::Solid), _, _, _, _, (text, crate::ui::Ink::HudText), ..] = meshes
            else { return; };
        let mut lines = Vec::new();
        let nearby = self.nearest_terminal(cursor);
        if let Some(idx) = nearby {
            let terminal = &self.terminals[idx];
            lines.push(format!(
                "{} · {}",
                network.node_label(&terminal.id).unwrap_or(&terminal.id),
                skin.choose("占用 / 可用上限", "occupied / operating limit")
            ));
            let date = &self.previous_view.as_ref().expect("visible map").date;
            let corridors: Vec<_> = self.node_corridors(&terminal.id).iter().filter(|id|
                network.evidence(id).is_some_and(|e| e.applies_on(date))).collect();
            let pages = corridors.len().div_ceil(3).max(1);
            let page = self.corridor_page.filter(|(i, _)| *i == idx).map_or(0, |(_, p)| p % pages);
            if pages > 1 {
                lines.push(format!("{}/{}   ] {}", page + 1, pages, skin.choose("下页", "Next")));
            }
            for &id in corridors.iter().skip(page * 3).take(3) {
                let edge = network.segment(id).unwrap();
                let a = network.availability(id).unwrap();
                let other = if terminal.id == edge.from {
                    &edge.to
                } else {
                    &edge.from
                };
                // Highlight the counterpart of a documented relationship. Its course
                // can be unknown even when both terminals are located.
                if let Some(node) = self
                    .visible
                    .iter()
                    .find(|node| &node.id == other && node.drawn)
                {
                    let xy = node.position;
                    let r = 9.;
                    let c = if a.open && a.capacity_units > 0 {
                        [251, 214, 129, 245]
                    } else {
                        BLOCKED
                    };
                    for (dx, dy) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                        let at = [xy.x + dx * r, xy.y + dy * r];
                        marks.line(at, [at[0] - dx * 4., at[1]], 1.4, c);
                        marks.line(at, [at[0], at[1] - dy * 4.], 1.4, c);
                    }
                }
                let mode = match edge.mode {
                    TransportMode::Shipping => skin.choose("海运", "Sea"),
                    TransportMode::InlandWaterway => skin.choose("河运", "River"),
                    TransportMode::Rail => skin.choose("铁路", "Rail"),
                    TransportMode::Road => skin.choose("道路", "Road"),
                    TransportMode::PortTransfer => skin.choose("换装", "Transfer"),
                    _ => skin.choose("地区", "Regional"),
                };
                if let Some(c) = world.transport_service_capacity(id, &terminal.id) {
                    let status = if !a.open || a.capacity_units == 0 { skin.choose(" 停运", " closed") }
                        else if a.capacity_units < edge.profile.capacity_units { skin.choose(" 减容", " restricted") }
                        else { "" };
                    lines.push(format!("{}{} · {} · {} {}/{}", mode, status, network.node_label(other).unwrap_or(other),
                        skin.choose("线路","line"), c.line_used, c.line_limit));
                    lines.push(format!("  {} {}/{} · {} {}/{} · {} {}/{}",
                        skin.choose("班次","service"), c.service_used, c.service_limit,
                        skin.choose("货位","cargo"), c.cargo_used, c.cargo_limit,
                        skin.choose("客座","seats"), c.seats_used, c.seat_limit));
                }
            }
        } else {
            return;
        }
        let width = 350_f32.min(size[0] as f32 - 24.);
        let height = lines.len() as f32 * 19. + 8.;
        let x = 12.;
        let y = (size[1] as f32 - height - 180.).max(4.);
        crate::skin1900::panel(panel, [x, y, width, height]);
        let ink = crate::skin1900::palette().ivory;
        for (i, line) in lines.iter().enumerate() {
            skin.text(
                text,
                line,
                0,
                [x + 7., y + 3. + i as f32 * 19.],
                width - 14.,
                ink,
            );
        }
    }
    pub fn map_overlay(&self) -> Option<(u64, &Mesh)> {
        (!self.overlay.indices.is_empty()).then_some((self.revision, &self.overlay))
    }

    pub(crate) fn clear_vehicle_hits(&mut self) {
        self.vehicle_hits.clear();
    }

    // The resident model already went through track/water and visibility
    // checks. Never draw a second model or hit an invisible cluster member.
    fn freight_center(marker: &crate::freight_overlay::Marker, size:[u32;2]) -> Option<Vec2> {
        let position=Vec2::from_array(marker.position);
        (marker.admitted && marker.selectable && visible(position,size,0.)).then_some(position)
    }

    pub(crate) fn pick_freight(markers:&[crate::freight_overlay::Marker],size:[u32;2],cursor:[f64;2]) -> Option<ObjectId> {
        let [x,y]=cursor.map(|n| n as f32);
        markers.iter().rev().find_map(|marker| {
            let [left,top,w,h]=marker_bounds(Self::freight_center(marker,size)?);
            (x>=left && x<=left+w && y>=top && y<=top+h).then(||ObjectId::Vehicle {
                segment:marker.segment_id.clone(),reservation:marker.representative.reservation_id,
            })
        })
    }

    pub(crate) fn freight_corners(markers:&[crate::freight_overlay::Marker], selected:Option<&ObjectId>,
        size:[u32;2], corners:&mut Mesh) {
        let Some(ObjectId::Vehicle{segment,reservation})=selected else {return;};
        if let Some(position)=markers.iter().find(|marker|marker.representative.reservation_id==*reservation
            && marker.segment_id==*segment).and_then(|marker|Self::freight_center(marker,size)) {
            selection_corners(corners,position,12.);
        }
    }

    pub fn draw_vehicles(
        &mut self,
        camera: &Camera,
        size: [u32; 2],
        date: &str,
        world: Option<&InitialWorld>,
        draw_freight_markers: bool,
        cargo: Option<&logistics::Logistics>,
        models: &mut Vec<VisibleModel>,
        ready: impl Fn(&VisibleModel) -> bool,
    ) -> Mesh {
        self.vehicle_hits.clear();
        let mut hits = Vec::new();
        let mut markers = Mesh::default();
        let mut models_left = MODEL_BUDGET;
        let mut markers_left = MARKER_BUDGET;
        if camera.mpp > 1200. {
            return markers;
        }
        let Some(view) = &self.previous_view else {
            return markers;
        };
        let segments = &self.vehicle_segments;
        let selected_reservation = match &self.previous_selection {
            Some(ObjectId::Vehicle { reservation, .. }) => Some(*reservation),
            _ => None,
        };
        let vehicles = world.into_iter().flat_map(move |w| {
            segments.iter().flat_map(move |id| w.transport_vehicles_on(id)).filter_map(move |v| {
                if selected_reservation != Some(v.reservation_id) && (view.mode == Mode::Political
                    || (view.mode == Mode::Economic && !v.freight)) { return None; }
                VehiclePose::live(w, v)
            })
        });
        for vehicle in vehicles {
            if models_left == 0 && markers_left == 0 {
                break;
            }
            let selected = selected_reservation == Some(vehicle.reservation_id);
            // The resident fleet owns moving trains and hulls only. A
            // passenger, port transfer or road convoy still uses this path.
            if !draw_freight_markers && view.mode == Mode::Political && vehicle.freight
                && vehicle.alongside_seaport.is_none()
                && matches!(vehicle.mode, TransportMode::Rail | TransportMode::Shipping | TransportMode::InlandWaterway)
            {continue;}
            // Wave 9 owns moving freight glyphs in economic mode. Keep
            // close-up models, alongside handling and the selected vehicle.
            let legacy_marker=draw_freight_markers || !vehicle.freight || selected;
            if !legacy_marker && camera.mpp>40. && vehicle.alongside_seaport.is_none() {
                continue;
            }
            let object = || ObjectId::Vehicle {
                segment: vehicle.segment_id.to_owned(),
                reservation: vehicle.reservation_id,
            };
            let direction = vehicle.direction;
            if let Some(port) = vehicle.alongside_seaport {
                if camera.mpp <= 40. && models_left > 0 && view.date.as_str() >= "1900-01-01" && view.date.as_str() < "1901-01-01" {
                    if let Some((_, centre)) = DOCK_BASINS.iter().find(|(id, _)| *id == port) {
                        let point = radial(*centre);
                        if let Some(position) = project(camera, size, point).filter(|p| visible(*p, size, 48.)) {
                            let part = if vehicle.freight { FREIGHTER } else { LINER };
                            let east = DVec3::from_array(camera::frame(*centre)[0]);
                            let scale = (40. * camera.mpp / part.length()).clamp(1., 4.);
                            if let Some(model) = ModelLod::for_screen_extent((part.length() * scale / camera.mpp) as f32)
                                .and_then(|lod| part.project(camera, size, lod, scale, point, east, 0.)) {
                                if ready(&model) {
                                    hits.push(VehicleHit { area: model.screen_bounds, id: object() });
                                } else if markers_left > 0 {
                                    vehicle_marker(&mut markers, position, Vec2::X, TransportMode::Shipping, vehicle.freight);
                                    hits.push(VehicleHit { area: marker_bounds(position), id: object() });
                                    markers_left -= 1;
                                }
                                if selected {
                                    selection_corners(&mut markers, position, 12.);
                                }
                                models.push(model);
                                models_left -= 1;
                            }
                        }
                    }
                }
                continue;
            }
            let path = if vehicle.mode == TransportMode::Shipping {
                self.sea.get(vehicle.segment_id).and_then(SeaGeometry::navigation_path)
            } else {
                self.reference_path(vehicle.segment_id, date)
            };
            let Some(path) = path else {
                continue;
            };
            // Selected models, corners and hit boxes must sample the same
            // authorised leg as the resident freight layer.
            let tracked = cargo.filter(|_| world.is_some() && selected && vehicle.freight)
                .and_then(|layer| layer.selected_progress(vehicle.reservation_id, vehicle.segment_id, direction < 0., path.ground_rail));
            if view.mode == Mode::Political && world.is_some() && cargo.is_some()
                && selected && vehicle.freight && tracked.is_none() { continue; }
            let progress = tracked.unwrap_or(vehicle.progress);
            let distance = if direction > 0.0 {
                progress
            } else {
                1.0 - progress
            } * path.length;
            let Some((point, tangent)) = path.at(distance) else {
                continue;
            };
            let Some(position) = project(camera, size, point).filter(|p| visible(*p, size, 48.0))
            else {
                continue;
            };
            let tangent = tangent * direction;
            let heading = marker_heading(camera, size, point, tangent, position);
            let family = (camera.mpp <= 40.)
                .then(|| VehicleGeometry::for_vehicle(vehicle.mode, vehicle.freight)).flatten();
            let before = models.len();
            let parts_added =
                if let Some(family) = family.filter(|family| family.parts.len() <= models_left) {
                    family.draw(camera, size, path, distance, direction, heading, models)
                } else {
                    0
                };
            models_left -= models.len() - before;
            let first_hit = hits.len();
            for model in models[before..before + parts_added].iter().filter(|model| ready(model)) {
                hits.push(VehicleHit { area: model.screen_bounds, id: object() });
            }
            if legacy_marker && first_hit == hits.len() && markers_left > 0 && visible(position, size, 10.) {
                if camera.mpp > 40. {
                    activity_light(&mut markers, position, vehicle.freight);
                } else {
                    vehicle_marker(&mut markers, position, heading, vehicle.mode, vehicle.freight);
                }
                hits.push(VehicleHit { area: marker_bounds(position), id: object() });
                markers_left -= 1;
            }
            if selected && first_hit != hits.len() {
                selection_corners(&mut markers, position, 12.);
            }
        }
        self.vehicle_hits = hits;
        markers
    }
}

pub(crate) fn next_revision() -> u64 {
    DRAW_REVISION.fetch_add(1, Ordering::Relaxed).wrapping_add(1)
}

fn cell_axis(axis: f64) -> usize {
    (((axis + 1.) * (CELL_COUNT as f64 / 2.)) as usize).min(CELL_COUNT - 1)
}

fn cell_index([x, y, z]: [usize; 3]) -> usize {
    (x * CELL_COUNT + y) * CELL_COUNT + z
}

fn endpoint_polity<'a>(world: &'a InitialWorld, id: &str, date: &str) -> Option<&'a str> {
    let sources = world.sources();
    let polity = sources.place_polity(id).or_else(|| {
        let unit = world.transport().unit_at(id)?;
        sources.polities().get(unit)
    })?;
    (polity.valid_from.as_str() <= date && date < polity.valid_to.as_str()).then_some(polity.id.as_str())
}

fn endpoints_cross_jurisdiction(world: &InitialWorld, from: &str, to: &str, date: &str) -> bool {
    endpoint_polity(world, from, date).zip(endpoint_polity(world, to, date)).is_some_and(|(a, b)| a != b)
}

fn distance_to_stroke(pointer: Vec2, start: Vec2, end: Vec2) -> f32 {
    let span = end - start;
    let t = ((pointer - start).dot(span) / span.length_squared()).clamp(0., 1.);
    (start + span * t).distance_squared(pointer)
}

fn flow_radius(units: u32) -> f32 {
    (3. + (units as f32 + 1.).log10()).min(7.)
}

fn with_alpha(mut color: [u8; 4], alpha: u8) -> [u8; 4] {
    color[3] = alpha;
    color
}

// Fade before projection: no full-world mesh of overlapping services.
fn route_opacity(mpp: f64, limit: f64) -> f64 {
    1. - camera::smooth(limit * 0.4, limit, mpp)
}

fn mode_ink(mode: TransportMode) -> [u8; 4] {
    match mode {
        TransportMode::Shipping => map_markers::BLUE,
        TransportMode::InlandWaterway => RIVER,
        TransportMode::Rail => [209, 161, 99, 201],
        TransportMode::Road => [174, 147, 103, 147],
        _ => [185, 159, 115, 174],
    }
}

fn project(camera: &Camera, size: [u32; 2], point: DVec3) -> Option<Vec2> {
    camera
        .project_vec(point.to_array(), size)
        .map(|p| Vec2::new(p[0] as f32, p[1] as f32))
}

fn visible(point: Vec2, size: [u32; 2], margin: f32) -> bool {
    point.x >= -margin
        && point.x <= size[0] as f32 + margin
        && point.y >= -margin
        && point.y <= size[1] as f32 + margin
}

fn clip_line(start: Vec2, end: Vec2, size: [u32; 2]) -> Option<(f32, f32)> {
    let mut low: f32 = 0.0;
    let mut high: f32 = 1.0;
    let delta = end - start;
    for (start, step, limit) in [(start.x, delta.x, size[0]), (start.y, delta.y, size[1])] {
        if step.abs() < 1e-4 {
            if start < -4.0 || start > limit as f32 + 4.0 {
                return None;
            }
        } else {
            let a = (-4.0 - start) / step;
            let b = (limit as f32 + 4.0 - start) / step;
            low = low.max(a.min(b));
            high = high.min(a.max(b));
        }
    }
    (low < high).then_some((low, high))
}

// Douglas–Peucker on one visible run at a time. The stack depth is bounded
// by SPANS_PER_CHUNK. Keep both endpoints and bends over a quarter pixel.
fn rail_strokes(points: &[Vec2], emit: &mut impl FnMut(Vec2, Vec2)) {
    if points.len() < 2 { return; }
    let first = points[0];
    let last = points[points.len() - 1];
    let mut error = 0.25 * 0.25;
    let mut split = 0;
    for (i, &point) in points.iter().enumerate().take(points.len() - 1).skip(1) {
        let d = if first == last { point.distance_squared(first) }
            else { distance_to_stroke(point, first, last) };
        if d > error {
            error = d;
            split = i;
        }
    }
    if split == 0 {
        emit(first, last);
    } else {
        rail_strokes(&points[..=split], emit);
        rail_strokes(&points[split..], emit);
    }
}

// Reuse the clipped strokes so the dark casing follows even the unconfirmed
// shipping dashes, without projecting a second path or changing hit geometry.
const SUPPLY_WIDTH: f32 = 2.2;

fn route_base(military: bool, width: f32, ink: [u8; 4]) -> (f32, [u8; 4]) {
    if military { (SUPPLY_WIDTH + 1.7, with_alpha(DARK, ink[3])) } else { (width, ink) }
}

fn draw_supply_core(mesh: &mut Mesh, path: &VisiblePath, ink: [u8; 4]) {
    for &(start, end) in path.strokes() {
        mesh.line(start.to_array(), end.to_array(), SUPPLY_WIDTH, ink);
    }
}

fn draw_rail(
    mesh: &mut Mesh, camera: &Camera, size: [u32; 2], reach: &ViewReach,
    path: &Path, width: f32, ink: [u8; 4], projected: &mut VisiblePath,
) {
    let projection = camera.point_projection(size);
    let mut points = [Vec2::ZERO; SPANS_PER_CHUNK + 1];
    let mut emit = |a: Vec2, b: Vec2| {
        if let Some((first, last)) = clip_line(a, b, size) {
            let start = a.lerp(b, first);
            let end = a.lerp(b, last);
            if start.distance_squared(end) < 0.02 * 0.02 { return; }
            mesh.line(start.to_array(), end.to_array(), width, ink);
            projected.fragments.push((start, end));
        }
    };
    for (chunk, spans) in path.chunks.iter().zip(path.spans.chunks(SPANS_PER_CHUNK)) {
        if !reach.intersects(chunk.center, chunk.radius) { continue; }
        for run in spans.chunk_by(|a, b| a.end == b.start) {
            let mut count = 0;
            for p in std::iter::once(run[0].start).chain(run.iter().map(|s| s.end)) {
                if let Some([x, y]) = projection.project(p.to_array()) {
                    points[count] = Vec2::new(x as f32, y as f32);
                    count += 1;
                } else {
                    rail_strokes(&points[..count], &mut emit);
                    count = 0;
                }
            }
            rail_strokes(&points[..count], &mut emit);
        }
    }
}

fn draw_path(
    mesh: &mut Mesh,
    camera: &Camera,
    size: [u32; 2],
    reach: &ViewReach,
    path: &Path,
    width: f32,
    ink: [u8; 4],
    projected: &mut VisiblePath,
) {
    let dashed = projected.dash_strokes.is_some();
    let mut phase: f32 = 0.0;
    let spans = path.chunks.iter().zip(path.spans.chunks(SPANS_PER_CHUNK))
        .filter(|(chunk, _)| dashed || reach.intersects(chunk.center, chunk.radius))
        .flat_map(|(_, spans)| spans);
    for span in spans {
        // Bounded angular interpolation keeps long shipping legs on the globe.
        let steps = ((span.end_m - span.start_m) / 240_000.0).ceil() as u32;
        let mut previous = project(camera, size, span.start);
        for step in 1..=steps {
            let point = if step == steps {
                span.end
            } else {
                let fraction = f64::from(step) / f64::from(steps);
                span.at(span.start_m + (span.end_m - span.start_m) * fraction).0
            };
            let next = project(camera, size, point);
            if let (Some(start), Some(end)) = (previous, next) {
                let delta = end - start;
                let length = delta.length();
                if let Some((first, last)) = clip_line(start, end, size).filter(|_| length > 0.02) {
                    let fragment = (start + delta * first, start + delta * last);
                    projected.fragments.push(fragment);
                    if let Some(strokes) = projected.dash_strokes.as_mut() {
                        let start = start + delta * first;
                        let end_m = (last - first) * length;
                        let unit = delta / length;
                        let mut at = -(phase + first * length).rem_euclid(14.0);
                        while at < end_m {
                            let begin = at.max(0.0);
                            let stop = (at + 8.0).min(end_m);
                            if begin < stop {
                                let first = start + unit * begin;
                                let last = start + unit * stop;
                                mesh.line(first.to_array(), last.to_array(), width, ink);
                                strokes.push((first, last));
                            }
                            at += 14.0;
                        }
                    } else {
                        mesh.line(fragment.0.to_array(), fragment.1.to_array(), width, ink);
                    }
                }
                if dashed {
                    phase = (phase + length).rem_euclid(14.0);
                }
            }
            previous = next;
        }
    }
}

// Label the visible line. A segment interruption does not specify an incident location.
fn draw_interruption(mesh: &mut Mesh, path: &VisiblePath, cause: Option<InterruptionCause>, ink: [u8; 4]) {
    let Some(cause) = cause else { return; };
    let Some(&(a, b)) = path.fragments.get(path.fragments.len() / 2) else { return; };
    let Some(along) = (b - a).try_normalize() else { return; };
    let center = (a + b) * 0.5;
    let cross = along.perp() * 4.;
    let mut bar = |from: Vec2, to: Vec2| {
        mesh.line(from.to_array(), to.to_array(), 3.8, DARK);
        mesh.line(from.to_array(), to.to_array(), 2., ink);
    };
    for offset in [-3., 3.] {
        let base = center + along * offset;
        let skew = match cause {
            InterruptionCause::Blockade => Vec2::ZERO,
            InterruptionCause::BrokenBridge => along * -offset,
        };
        bar(base - cross - skew, base + cross + skew);
    }
}

fn arrow(mesh: &mut Mesh, at: Vec2, direction: Vec2, radius: f32) {
    let side = direction.perp();
    let tip = at + direction * radius;
    let tail = at - direction * radius;
    mesh.line(tail.to_array(), tip.to_array(), 2.8, DARK);
    mesh.line(tail.to_array(), tip.to_array(), 1.3, FLOW);
    mesh.shape(&[
        tip.to_array(),
        (at + side * (radius * 0.58)).to_array(),
        (at - side * (radius * 0.58)).to_array(),
    ], FLOW);
}

fn marker_bounds(position: Vec2) -> [f32; 4] {
    [position.x - 8., position.y - 6., 16., 12.]
}

fn selection_corners(mesh: &mut Mesh, at: Vec2, r: f32) {
    for [dx, dy] in [[-1., -1.], [-1., 1.], [1., -1.], [1., 1.]] {
        let corner = [at.x + dx * r, at.y + dy * r];
        mesh.line(corner, [corner[0] - dx * 4., corner[1]], 1.4, SELECTED);
        mesh.line(corner, [corner[0], corner[1] - dy * 4.], 1.4, SELECTED);
    }
}

// Screen-space samples for ink weight only. Never used for picking or layout.
#[derive(Default)]
pub(crate) struct TerminalProximity(BTreeMap<(i32,i32), Vec2>);

impl TerminalProximity {
    fn key([x,y]: [f32;2]) -> (i32,i32) {
        ((x/16.).floor() as i32, (y/16.).floor() as i32)
    }
    pub(crate) fn add(&mut self, point: [f32;2]) {
        self.0.insert(Self::key(point), Vec2::from_array(point));
    }
    pub(crate) fn near(&self, point: [f32;2]) -> f32 {
        let (x,y) = Self::key(point);
        let p = Vec2::from_array(point);
        let mut nearest = 16_f32;
        for i in x-1..=x+1 {
            for j in y-1..=y+1 {
                if let Some(other) = self.0.get(&(i,j)) {
                    nearest = nearest.min(p.distance(*other));
                }
            }
        }
        ((16. - nearest) / 10.).clamp(0.,1.)
    }
}

fn terminal_marker(mesh: &mut Mesh, point: Vec2, r: f32, port: bool, direct: bool) {
    let ink = if port { map_markers::BLUE } else { map_markers::GOLD };
    map_markers::diamond(mesh, point.to_array(), r, ink, port || direct);
}
fn marker_heading(
    camera: &Camera,
    size: [u32; 2],
    point: DVec3,
    tangent: DVec3,
    position: Vec2,
) -> Vec2 {
    let next = (point + tangent * (camera.mpp * 16.0 / EARTH).min(0.002)).normalize();
    project(camera, size, next)
        .and_then(|next| (next - position).try_normalize())
        .unwrap_or(Vec2::NEG_Y)
}

fn activity_light(mesh: &mut Mesh, position: Vec2, freight: bool) {
    let core=if freight {[250,183,108,255]} else {[253,230,174,255]};
    for (radius,ink) in [(4.,[238,170,89,44]),(2.6,[240,183,101,143]),(1.7,core)] {
        let points = std::array::from_fn::<_,12,_>(|i| {
            let angle=i as f32*std::f32::consts::TAU/12.;
            (position+radius*Vec2::new(angle.cos(),angle.sin())).to_array()
        });
        mesh.shape(&points,ink);
    }
}

fn vehicle_marker(
    mesh: &mut Mesh,
    position: Vec2,
    forward: Vec2,
    mode: TransportMode,
    freight: bool,
) {
    let side = forward.perp();
    let ink = if freight {
        [250, 172, 102, 255]
    } else {
        [242, 229, 172, 255]
    };
    let path = match mode {
        TransportMode::Rail => [[8.0, 0.], [2., 4.], [-7., 4.], [-7., -4.], [2., -4.]],
        TransportMode::Shipping => [[9.0, 0.], [2., 5.], [-7., 3.], [-7., -3.], [2., -5.]],
        _ => [[6.0, 0.], [0., 4.], [-5., 1.], [-5., -1.], [0., -4.]],
    };
    for (scale, color) in [(1.25, DARK), (1.0, ink)] {
        let points = path.map(|[a, b]| (position + (a * forward + b * side) * scale).to_array());
        mesh.shape(&points, color);
    }
}

#[derive(Clone, Copy)]
struct Piece {
    model: TransportModel,
    bounds: ModelBounds,
}

impl Piece {
    const fn centered(
        model: TransportModel,
        length: f64,
        width: f64,
        bottom: f64,
        top: f64,
    ) -> Self {
        Self {
            model,
            bounds: (
                [-width / 2.0, bottom, -length / 2.0],
                [width / 2.0, top, length / 2.0],
            ),
        }
    }

    fn length(self) -> f64 {
        self.bounds.1[2] - self.bounds.0[2]
    }

    fn project(
        self,
        camera: &Camera,
        size: [u32; 2],
        lod: ModelLod,
        scale: f64,
        point: DVec3,
        tangent: DVec3,
        rise: f64,
    ) -> Option<VisibleModel> {
        let anchor = camera::geographic(point.to_array());
        let [east, north, _] = camera::frame(anchor).map(DVec3::from_array);
        let bearing = tangent.dot(east).atan2(tangent.dot(north)).to_degrees();
        ModelPose {
            key: ModelKey::transport(self.model, lod),
            anchor,
            heading: 180.0 - bearing,
            datum: -rise * scale,
            dimensions: [scale; 3],
            bounds: self.bounds,
        }
        .project(None, camera, camera.pitch(), size)
        .filter(|model| {
            let [x, y, w, h] = model.screen_bounds;
            x + w >= 0.0 && y + h >= 0.0 && x <= size[0] as f32 && y <= size[1] as f32
        })
    }
}

const ENGINE: Piece = Piece::centered(TransportModel::SteamLocomotive, 12.8, 3.0, 0.0, 4.6);
const TENDER: Piece = Piece::centered(TransportModel::CoalTender, 7.0, 2.7, 0.0, 3.1);
const COACH: Piece = Piece::centered(TransportModel::PassengerCoach, 17.0, 3.0, 0.0, 3.5);
const WAGON: Piece = Piece::centered(TransportModel::BoxWagon, 8.0, 2.9, 0.0, 3.2);
// Estimated visual anchorage inside the east–west Royal Victoria Dock basin, opened in 1855.
// Source: Historic England, NHLE 1393528, and US Serial Set 7942, plan of the Royal Docks.
// Another port needs a documented basin before close-range port handling can show a ship.
const DOCK_BASINS: &[(&str, [f64; 2])] = &[("place:port_london", [0.0220, 51.5072])];
const LINER: Piece = Piece::centered(TransportModel::PassengerSteamship, 150.0, 17.6, -5.6, 25.3);
const FREIGHTER: Piece = Piece::centered(TransportModel::CargoSteamship, 86.0, 12.0, -4.0, 16.5);
struct VehicleGeometry {
    parts: &'static [Piece],
    max_scale: f64,
    rail: bool,
}

impl VehicleGeometry {
    fn for_vehicle(mode: TransportMode, freight: bool) -> Option<Self> {
        let (parts, max_scale, rail): (&[_], _, _) = match (mode, freight) {
            (TransportMode::Rail, false) => (&[ENGINE, TENDER, COACH], 12.0, true),
            (TransportMode::Rail, true) => (&[ENGINE, TENDER, WAGON, WAGON], 12.0, true),
            (TransportMode::Shipping, false) => (&[LINER], 6.0, false),
            (TransportMode::Shipping, true) => (&[FREIGHTER], 6.0, false),
            _ => return None,
        };
        Some(Self {
            parts,
            max_scale,
            rail,
        })
    }

    fn draw(
        &self,
        camera: &Camera,
        size: [u32; 2],
        path: &Path,
        distance: f64,
        direction: f64,
        heading: Vec2,
        models: &mut Vec<VisibleModel>,
    ) -> usize {
        let length: f64 = self.parts.iter().map(|part| part.length()).sum();
        let compression = f64::from(heading.x).hypot(f64::from(heading.y) * camera.pitch().cos());
        let scale = (54.0 * camera.mpp / (length * compression)).clamp(1.0, self.max_scale);
        let shown_length = length * scale;
        let Some(lod) =
            ModelLod::for_screen_extent((shown_length * compression / camera.mpp) as f32)
        else {
            return 0;
        };
        let half = (shown_length * 0.5).min(path.length * 0.5);
        let distance = distance.clamp(half, path.length - half);
        let mut front = half;
        let rise = if self.rail {
            f64::from(TRACK_RAILHEAD_M)
        } else {
            0.0
        };
        let before = models.len();
        for &part in self.parts {
            let space = part.length() * scale;
            if let Some((point, tangent)) = path.at(distance + (front - space * 0.5) * direction) {
                models.extend(part.project(
                    camera,
                    size,
                    lod,
                    scale,
                    point,
                    tangent * direction,
                    rise,
                ));
            }
            front -= space;
        }
        let added = models.len() - before;
        added
    }
}
