//! Read-only economic cargo projection using booked transport segments and the
//! formal transport scene's geographic sources. Service relations remain labeled
//! as relations; interpolation does not turn them into surveyed tracks.
use crate::{camera::{self, Camera, EARTH}, landmarks::SHARDS, overlay::Mesh};
use glam::DVec3;
use crate::hydrology::WaterPages;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};
use wwo_map_lab::{
    formal_bootstrap::{freight::logistics::LogisticsMapSnapshot, InitialWorld},
    formal_clock::{ClockSnapshot, GameClock, MINUTES_PER_HOUR},
    transport::{NodeKind, TransportMode, TransportNetwork},
};

pub const MAX_VERTICES: usize = 24_576;
pub const WARNING_VERTEX_LIMIT: usize = 8_192;
pub const MAX_WARNING_SEGMENTS: usize = 64;
pub const MAX_WARNING_SAMPLES: usize = 256;
pub const TRAIN_RGBA: [u8; 4] = [192, 112, 61, 240];
pub const ROAD_RGBA: [u8; 4] = [180, 128, 77, 235];
pub const SHIP_RGBA: [u8; 4] = [50, 153, 176, 245];
pub const WARNING_RGBA: [u8; 4] = [220, 66, 68, 235];
const EDGE: [u8; 4] = [27, 42, 48, 242];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lod { Far, Middle, Near }
impl Lod {
    pub(crate) fn logistics(camera: &Camera) -> Self {
        let metres = camera.mpp * camera::SCALE_TARGET_PIXELS;
        if metres > 25_000. { Self::Far } else if metres >= 5_000. { Self::Middle } else { Self::Near }
    }
    pub fn for_camera(camera: &Camera) -> Self {
        if camera.mpp >= 9_000. { Self::Far } else if camera.mpp >= 900. { Self::Middle } else { Self::Near }
    }
    pub fn marker_limit(self) -> usize { match self { Self::Far => 96, Self::Middle => 192, Self::Near => 384 } }
    pub fn cell_pixels(self) -> f64 { match self { Self::Far => 56., Self::Middle => 36., Self::Near => 22. } }
}

/// Moving and booked slots have different time horizons. Later legs in a
/// booking must never inflate the present load or generate moving vehicles.
#[derive(Default, Clone, Copy)]
pub(crate) struct DirectionalLoad {
    pub moving: [u64; 2],
    pub booked: [u64; 2],
}

impl DirectionalLoad {
    pub fn total(self) -> u64 { self.moving[0].saturating_add(self.moving[1]) }
    pub fn add(&mut self, reverse: bool, moving: u64, booked: u64) {
        let i = usize::from(reverse);
        self.moving[i] = self.moving[i].saturating_add(moving);
        self.booked[i] = self.booked[i].saturating_add(booked);
    }
}

/// The snapshot is already scoped by actor and commodity. Never expand a
/// visible segment back into all its underlying reservations here.
pub(crate) fn logistics_loads(snapshot: &LogisticsMapSnapshot) -> BTreeMap<String, DirectionalLoad> {
    let mut edges = BTreeMap::<String, DirectionalLoad>::new();
    for flow in &snapshot.flows {
        let Ok(i) = snapshot.edges.binary_search_by(|e| e.id.cmp(&flow.edge_id)) else { continue; };
        let edge = &snapshot.edges[i];
        let reverse = flow.from == edge.to && flow.to == edge.from;
        if !reverse && (flow.from != edge.from || flow.to != edge.to) { continue; }
        edges.entry(flow.edge_id.clone()).or_default().add(reverse, flow.moving_slots, flow.booked_slots);
    }
    edges
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind { Train, Convoy, Ship, RiverBoat }
impl VehicleKind {
    fn for_mode(mode: TransportMode) -> Option<Self> {
        match mode {
            TransportMode::Rail => Some(Self::Train),
            TransportMode::Road => Some(Self::Convoy),
            TransportMode::Shipping => Some(Self::Ship),
            TransportMode::InlandWaterway => Some(Self::RiverBoat),
            // Domestic access is an aggregate relation, not a known train/road.
            // Port transfers are handling, not moving ocean vessels.
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometryEvidence { HistoricalCorridor, EstimatedCorridor, EstimatedSeaTrack, ServiceRelation, RegisteredEndpoints }

#[derive(Serialize)]
pub struct RouteGeometry {
    pub segment_id: String,
    pub from: String,
    pub to: String,
    pub mode: TransportMode,
    pub evidence: GeometryEvidence,
    pub points: Vec<[f64; 2]>,
    #[serde(skip)]
    path: Polyline,
    #[serde(skip)]
    historical: Option<HistoricalChoice>,
}

/// Only alternate source geometry is retained, never another rendered LOD.
struct HistoricalChoice {
    valid_from: String,
    valid_to: String,
    active: bool,
    points: Vec<[f64;2]>,
    path: Polyline,
    evidence: GeometryEvidence,
}
impl RouteGeometry {
    fn tracked(&self, ground_rail: bool) -> bool {
        match self.mode {
            TransportMode::Rail => ground_rail,
            TransportMode::Shipping | TransportMode::InlandWaterway => matches!(self.evidence,
                GeometryEvidence::HistoricalCorridor | GeometryEvidence::EstimatedCorridor | GeometryEvidence::EstimatedSeaTrack),
            _ => false,
        }
    }

    fn select_date(&mut self, date: &str) {
        let Some(choice) = &mut self.historical else { return; };
        let active = choice.valid_from.as_str() <= date && date < choice.valid_to.as_str();
        if active != choice.active {
            std::mem::swap(&mut self.points, &mut choice.points);
            std::mem::swap(&mut self.path, &mut choice.path);
            std::mem::swap(&mut self.evidence, &mut choice.evidence);
            choice.active = active;
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CargoInfo {
    pub reservation_id: u64,
    pub lot_id: Option<String>,
    pub commodity_id: Option<String>,
    pub goods_name_zh: String,
    pub origin_name_zh: String,
    pub destination_name_zh: String,
    pub quantity: Option<f64>,
    pub quantity_unit_zh: Option<String>,
    pub arrival_minute: Option<i64>,
    pub arrival_date: Option<String>,
    pub returning: bool,
    /// Rebooked at a later terminal, or on a booked segment bypassing a shorter
    /// parallel segment that is blocked specifically for this reservation.
    pub rerouted: bool,
    pub blocked_alternative_segments: Vec<String>,
    pub endpoints_are_leg_only: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WaterTurn {
    pub course: [f64; 3],
    pub chord: [f64; 3],
}

#[derive(Clone, Debug, Serialize)]
pub struct Marker {
    pub position: [f32; 2],
    pub tangent: [f32; 2],
    /// Earth-fixed course on the installed bed or stored navigable polyline.
    /// Endpoint-only relations can still have a 2D mark, never a model.
    #[serde(skip)]
    pub(crate) model_heading: Option<[f64; 3]>,
    /// Projected speed of this visible representative, for redraw timing only.
    #[serde(skip)]
    pub(crate) pixels_per_minute: f64,
    /// Keep both directions across redraws. Water pages may change without
    /// reprojecting a paused marker, so the original must stay available.
    #[serde(skip)]
    pub(crate) water_turn: Option<WaterTurn>,
    /// Resident projection and water checks must succeed in this frame.
    #[serde(skip)]
    pub(crate) admitted: bool,
    #[serde(skip)]
    glyph_scale: f32,
    // Frame-local pair key and separation along the installed rail in metres.
    // The key survives filtering out untracked markers before model admission.
    #[serde(skip)]
    pub(crate) rail_meet: Option<(usize, f64)>,
    /// Admitted hull length in metres when this frame required a smaller footprint.
    #[serde(skip)]
    pub(crate) reduced_hull_length: Option<f64>,
    /// Distance aft of the vessel centre to the visible wash, in model metres.
    #[serde(skip)]
    pub(crate) wash_reach: f32,
    /// A logistics observer can see rows that have no public vehicle detail.
    #[serde(skip)]
    pub(crate) selectable: bool,
    pub lon_lat: [f64; 2],
    pub size: f32,
    pub kind: VehicleKind,
    pub segment_id: String,
    pub geometry_evidence: GeometryEvidence,
    pub progress: f64,
    pub aggregate_count: usize,
    pub load_units: u64,
    /// One representative lot; count/load describe the complete cluster.
    pub representative: CargoInfo,
    /// Cargo detour or physical interruption, not a blanket denial of neutrals.
    pub warning: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WarningReason { NavalBlockade, TransportBlockade, DetourAroundBlockade, RebookedAfterInterruption }

#[derive(Clone, Debug, Serialize)]
pub struct Warning {
    pub segment_id: String,
    pub reason: WarningReason,
    pub geometry_evidence: GeometryEvidence,
    /// Actual clipped and dashed strokes submitted to Mesh::line.
    pub strokes: Vec<[[f32; 2]; 2]>,
    pub affected_governments: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    pub moving_cargo: usize,
    pub projected_cargo: usize,
    pub culled_cargo: usize,
    pub unsupported_or_unmapped: usize,
    pub markers: usize,
    pub represented_cargo: usize,
    pub aggregated_cargo: usize,
    pub budget_omitted_cargo: usize,
    pub blocked_segments: usize,
    pub visible_warning_segments: usize,
    pub vertices: usize,
    pub indices: usize,
    pub marker_limit: usize,
    pub vertex_limit: usize,
    pub cell_pixels: f64,
}

#[derive(Serialize)]
pub struct Frame {
    pub minute: i64,
    pub lod: Lod,
    pub markers: Vec<Marker>,
    pub warnings: Vec<Warning>,
    pub stats: Stats,
}
impl Default for Frame {
    fn default() -> Self {
        Self { minute: 0, lod: Lod::Far, markers: Vec::new(), warnings: Vec::new(), stats: Stats::default() }
    }
}

#[derive(Clone)]
struct MovingCargo {
    segment_id: String,
    selectable: bool,
    reversed: bool,
    starts: i64,
    ends: i64,
    return_progress: Option<f64>,
    load_units: u32,
    info: CargoInfo,
}

struct ProjectedCargo<'a> {
    cargo: &'a MovingCargo,
    model_heading: Option<[f64; 3]>,
    pixels_per_minute: f64,
    passing: f32,
    meet: Option<(usize, f64)>,
    rail_metres: Option<f64>,
    position: [f32; 2],
    tangent: [f32; 2],
    lon_lat: [f64; 2],
    kind: VehicleKind,
    evidence: GeometryEvidence,
    progress: f64,
    aggregate_count: usize,
    load_units: u64,
    warning: bool,
}

#[derive(Default)]
struct Snapshot {
    minute: i64,
    // Only position is interpolated. Authorisation and whether a leg is
    // moving always come from the latest published minute.
    display_minute: Option<f64>,
    moving_count: usize,
    unsupported: usize,
    cargo: Vec<MovingCargo>,
    warnings: BTreeMap<(String, WarningReason), Vec<String>>,
}

impl Snapshot {
    fn progress(&self, cargo: &MovingCargo, interpolate: bool) -> Option<f64> {
        if let Some(value) = cargo.return_progress { return Some(value); }
        let value = normalized_progress(self.minute, cargo.starts, cargo.ends)?;
        let Some(display) = self.display_minute.filter(|_| interpolate) else { return Some(value); };
        let duration = (i128::from(cargo.ends) - i128::from(cargo.starts)) as f64;
        // A new booking may have started inside this step. Never extend
        // its motion back through another leg or beyond its arrival.
        Some((value + (display - self.minute as f64) / duration).clamp(0., 1.))
    }
}

pub struct State {
    geometry: BTreeMap<String, RouteGeometry>,
    geometry_day: i64,
    place_names: PlaceNames,
    snapshot: Snapshot,
    revision: Option<u64>,
    mesh_revision: u64,
    water_revision: Option<u64>,
    view: Option<(Camera, [u32; 2])>,
    projection_dirty: bool,
    frame: Frame,
    mesh: Mesh,
}

impl State {
    pub fn new(world: &InitialWorld) -> io::Result<Self> {
        let mut geometry = load_geometry(world.transport())?;
        let date = arrival_date(world.clock().snapshot().total_minutes).expect("valid world clock");
        for path in geometry.values_mut() { path.select_date(&date); }
        Ok(Self { geometry, geometry_day: world.clock().current_day(), place_names: PlaceNames::new(world)?, snapshot: Snapshot::default(),
            revision: None, mesh_revision: 0, water_revision: None, view: None, projection_dirty: true,
            frame: Frame::default(), mesh: Mesh::default() })
    }

    #[cfg(test)]
    pub fn update(&mut self, world: &InitialWorld, camera: &Camera, size: [u32; 2]) {
        use wwo_map_lab::formal_bootstrap::freight::logistics::*;
        let data = world.logistics_map_snapshot(ViewerScope::DebugGlobal, LogisticsQuery {good:world.administration().commodity_id()}).unwrap();
        self.update_map(world,&data,camera,size,None,None,None);
    }

    pub fn update_map(&mut self, world: &InitialWorld, data: &LogisticsMapSnapshot,
        camera: &Camera, size: [u32; 2], scene: Option<&crate::transport_scene::TransportScene>,
        display_minute: Option<f64>, water: Option<&WaterPages>) {
        self.publish_snapshot(world, data);
        self.project_at(camera, size, scene, display_minute, water);
    }

    // A second worker may take the world before a paint. Keep the camera
    // guard intact and invalidate only the projection of the previous rows.
    pub(crate) fn publish_snapshot(&mut self, world: &InitialWorld, data: &LogisticsMapSnapshot) {
        let minute = world.clock().snapshot().total_minutes;
        let day = world.clock().current_day();
        if self.geometry_day != day {
            let date = arrival_date(minute).expect("valid world clock");
            for path in self.geometry.values_mut() { path.select_date(&date); }
            self.geometry_day = day;
            self.projection_dirty = true;
        }
        if self.revision != Some(data.revision) {
            self.snapshot = capture(world, data, &self.geometry, &self.place_names);
            self.revision = Some(data.revision);
            // A revoked or completed booking cannot remain a pick target
            // while the newly published rows wait for their first draw.
            self.frame = Frame::default();
            self.projection_dirty = true;
        }
        if self.snapshot.minute != minute {
            self.snapshot.minute = minute;
            self.projection_dirty = true;
        }
    }

    pub(crate) fn published_at(&self, data: &LogisticsMapSnapshot, minute: u64) -> bool {
        self.revision == Some(data.revision) && u64::try_from(self.snapshot.minute) == Ok(minute)
            && self.snapshot.minute < data.refresh_minute
            && self.geometry_day == self.snapshot.minute / wwo_map_lab::formal_clock::MINUTES_PER_DAY
    }

    pub(crate) fn projected_for(&self, camera: &Camera, size: [u32; 2]) -> bool {
        !self.projection_dirty && self.view.as_ref().is_some_and(|(c,s)| c == camera && *s == size)
    }

    pub(crate) fn reproject_published(&mut self, camera: &Camera, size: [u32; 2],
        scene: &crate::transport_scene::TransportScene, display_minute: Option<f64>, water: Option<&WaterPages>) {
        // The authorised rows contain world-space legs. Pixel bins, marker
        // representatives, headings and hit bounds belong to this camera.
        self.project_at(camera, size, Some(scene), display_minute, water);
    }

    // Geometry, authorisation and leg windows remain at their published
    // values. Only the position within that window may change between ticks.
    fn project_at(&mut self, camera: &Camera, size: [u32; 2],
        scene: Option<&crate::transport_scene::TransportScene>, display_minute: Option<f64>, water: Option<&WaterPages>) {
        let display_minute = display_minute.filter(|_| !self.snapshot.cargo.is_empty());
        let water_revision = water.map(WaterPages::revision);
        if self.water_revision == water_revision && self.snapshot.display_minute == display_minute
            && self.projected_for(camera, size) {return;}
        self.water_revision = water_revision;
        self.projection_dirty = false;
        self.mesh_revision = self.mesh_revision.wrapping_add(1);
        self.snapshot.display_minute = display_minute;
        self.view = Some((camera.clone(), size));
        let alpha = crate::transport_ribbons::logistics_opacity(camera.mpp);
        (self.mesh, self.frame) = project_map(&self.snapshot, &self.geometry, camera, size, scene, water);
        if alpha <= 0.01 {
            self.mesh = Mesh::default();
            // The screen network has faded out. Keep only poses that can
            // hand off to resident meshes; discard hits on faded glyphs.
            self.frame.markers.retain(|m|m.model_heading.is_some());
            self.frame.warnings.clear();
            return;
        }
        for v in &mut self.mesh.vertices {v.color[3] = (f64::from(v.color[3])*alpha).round() as u8;}
    }

    pub fn mesh(&self) -> &Mesh { &self.mesh }
    pub(crate) fn mesh_revision(&self) -> u64 { self.mesh_revision }
    pub fn frame(&self) -> &Frame { &self.frame }
    pub(crate) fn markers_mut(&mut self) -> &mut [Marker] { &mut self.frame.markers }
    pub(crate) fn selected_progress(&self, reservation: u64, edge: &str, reversed: bool, ground_rail: bool) -> Option<f64> {
        // A group representative can change. Always look up the selected
        // reservation in the authorised list, never another member's pose.
        let rows = &self.snapshot.cargo;
        let i = rows.binary_search_by_key(&reservation, |row| row.info.reservation_id).ok()?;
        let row = &rows[i];
        if row.segment_id != edge || row.reversed != reversed
            || !(row.starts..row.ends).contains(&self.snapshot.minute) { return None; }
        let near = self.view.as_ref().is_some_and(|(c,_)| c.mpp < crate::cold_scene::consignments::POLITICAL_MAX);
        self.snapshot.progress(row, near || self.geometry.get(edge)?.tracked(ground_rail))
    }
    /// The static fallback belongs to one registered segment, even when a
    /// dated corridor currently supersedes its endpoint record.
    pub(crate) fn registered_links(&self) -> impl Iterator<Item = (&str, [[f64; 2]; 2])> {
        self.geometry.values().filter_map(|g| {
            if g.mode == TransportMode::Shipping { return None; }
            let points = if g.evidence == GeometryEvidence::RegisteredEndpoints {
                &g.points
            } else {
                &g.historical.as_ref().filter(|h|h.evidence == GeometryEvidence::RegisteredEndpoints)?.points
            };
            Some((g.segment_id.as_str(), points.as_slice().try_into().ok()?))
        })
    }
    #[cfg(test)]
    pub fn geometry(&self) -> impl Iterator<Item = &RouteGeometry> { self.geometry.values() }
    pub fn hit_test(&self, cursor: [f64; 2]) -> Option<&Marker> {
        if cursor.iter().any(|x| !x.is_finite()) { return None; }
        let resident = self.view.as_ref().is_some_and(|(c,_)| c.mpp <= crate::cold_scene::consignments::HANDOFF);
        self.frame.markers.iter().filter_map(|marker| {
            if marker.glyph_scale <= 0. || (resident && marker.model_heading.is_some() && !marker.admitted) { return None; }
            let d = (cursor[0] - f64::from(marker.position[0])).hypot(cursor[1] - f64::from(marker.position[1]));
            (d <= (f64::from(marker.size) * 2.6 + 3.) * f64::from(marker.glyph_scale)).then_some((d, marker))
        }).min_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, marker)| marker)
    }
}

fn chinese_name(label: &str, fallback: &str) -> String {
    if label.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) { label.to_owned() }
    else { fallback.to_owned() }
}

/// Existing display translations, indexed once through authoritative routing
/// aliases. No guessed city spelling or coordinate-nearest name matching.
struct PlaceNames(BTreeMap<String, String>);

impl PlaceNames {
    fn new(world: &InitialWorld) -> io::Result<Self> {
        let mut names = wwo_map_lab::display_names::opening_place_names().clone();
        let network = world.transport();
        let aliases: Vec<_> = names.iter().filter_map(|(id, name)| {
            if !id.starts_with("place:") { return None; }
            let physical = network.routing_node(id)?;
            (network.node(physical)?.kind == NodeKind::City)
                .then(|| (physical.to_owned(), name.clone()))
        }).collect();
        for (id, name) in aliases { names.entry(id).or_insert(name); }
        // Ports inherit their serving city's known name only through an actual
        // registered handling connection, never by rewriting an ID's suffix.
        for edge in network.segments().filter(|edge| edge.mode == TransportMode::PortTransfer) {
            if network.node(&edge.from).is_none_or(|node| node.kind != NodeKind::City)
                || network.node(&edge.to).is_none_or(|node| node.kind != NodeKind::Port) { continue; }
            if let Some(name) = names.get(&edge.from).cloned() {
                names.entry(edge.to.clone()).or_insert_with(|| {
                    let port_name = world.place_name(&edge.to);
                    if port_name == "未知地点" { name } else { chinese_name(port_name, &name) }
                });
            }
        }
        Ok(Self(names))
    }

    fn label(&self, world: &InitialWorld, id: &str, fallback: &str) -> String {
        // Market-center identities use this exact prefix in the formal market
        // book. Carriage.centers already stores the physical contracting places.
        let place = id.strip_prefix("market:center:").unwrap_or(id);
        let routed = world.transport().routing_node(place);
        if let Some(name) = self.0.get(place).or_else(|| routed.and_then(|id| self.0.get(id))) {
            return name.clone();
        }
        let original = world.place_name(place);
        if original != place && !original.is_empty() && original != "未知地点" {
            return Self::source_label(original);
        }
        if let Some((id, name)) = routed.map(|id| (id, world.place_name(id))) {
            if name != id && !name.is_empty() && name != "未知地点" { return Self::source_label(name); }
        }
        fallback.into()
    }

    fn source_label(name: &str) -> String {
        chinese_name(name, &format!("{name}（译名待补）"))
    }
}

fn arrival_date(minute: i64) -> Option<String> {
    if minute < 0 { return None; }
    let date = GameClock::restore(ClockSnapshot { total_minutes: minute,
        minute_remainder: minute % MINUTES_PER_HOUR, subminute_millis: 0 }).ok()?.current_date();
    Some(format!("{:04}-{:02}-{:02}", date.year, date.month, date.day))
}

fn capture(world: &InitialWorld, data: &LogisticsMapSnapshot,
    geometry: &BTreeMap<String, RouteGeometry>, names: &PlaceNames) -> Snapshot {
    let mut snapshot = Snapshot {minute:world.clock().snapshot().total_minutes,
        moving_count:data.cargo.len(), ..Default::default()};
    for (id,targets) in &data.naval_blocks {
        snapshot.warnings.insert((id.clone(),WarningReason::NavalBlockade),targets.clone());
    }
    for id in &data.blocked {
        snapshot.warnings.insert((id.clone(),WarningReason::TransportBlockade),Vec::new());
    }
    for row in &data.cargo {
        if !geometry.get(&row.edge).is_some_and(|g|VehicleKind::for_mode(g.mode).is_some()) {
            snapshot.unsupported += 1;
            continue;
        }
        let (label,_,unit) = world.macro_economy().commodity_info(&row.good).unwrap_or(("货物","",""));
        let mut destination = names.label(world,&row.destination,"到达站");
        if row.returning {destination.push_str("（返航）");}
        let info = CargoInfo { reservation_id:row.reservation, lot_id:Some(row.lot.clone()),
            commodity_id:Some(row.good.clone()), goods_name_zh:chinese_name(label,"货物"),
            origin_name_zh:names.label(world,&row.origin,"出发站"),destination_name_zh:destination,
            quantity:Some(row.quantity),quantity_unit_zh:Some(unit.into()),arrival_minute:Some(row.arrival),
            arrival_date:arrival_date(row.arrival),returning:row.returning,rerouted:row.rerouted,
            blocked_alternative_segments:row.detours.clone(),endpoints_are_leg_only:false };
        if row.rerouted {
            let reason = if row.detours.is_empty() { WarningReason::RebookedAfterInterruption } else { WarningReason::DetourAroundBlockade };
            snapshot.warnings.entry((row.edge.clone(),reason)).or_default();
        }
        let selectable = world.transport_vehicle(row.reservation).is_some_and(|v| {
            v.freight && v.alongside_seaport.is_none() && v.segment_id == row.edge.as_str()
                && v.progress.is_finite() && world.transport().segment(v.segment_id).is_some_and(|edge| {
                    edge.mode == v.mode && if row.reversed { edge.from == v.to && edge.to == v.from }
                        else { edge.from == v.from && edge.to == v.to }
                })
        });
        snapshot.cargo.push(MovingCargo { segment_id:row.edge.clone(), selectable, reversed:row.reversed, starts:row.starts, ends:row.ends,
            return_progress:None, load_units:row.load, info });
    }
    snapshot
}

#[derive(Deserialize)]
struct SeaRecord { service: String, from_port: String, to_port: String, kind: String, points: Vec<[f64; 2]> }

pub(crate) fn load_geometry(network: &TransportNetwork) -> io::Result<BTreeMap<String, RouteGeometry>> {
    let opening = network.map_geometry()?;
    let sea: Vec<SeaRecord> = serde_json::from_slice(include_bytes!("../../../data/world_map/shipping_geometry.json"))?;
    let mut geometries = BTreeMap::new();
    // Handling can join two separate registered sites. Polyline rejects
    // coincident endpoints. VehicleKind still excludes all port transfers.
    for edge in network.segments().filter(|edge| edge.mode == TransportMode::PortTransfer
        || VehicleKind::for_mode(edge.mode).is_some()) {
        let (points, evidence) = if let Some(track) = opening.tracks.get(&edge.id) {
            let evidence = if edge.mode == TransportMode::Shipping { GeometryEvidence::EstimatedSeaTrack }
                else { GeometryEvidence::EstimatedCorridor };
            (track.globe_points().collect(), evidence)
        } else {
            let (Some(a), Some(b)) = (network.node_coordinates(&edge.from), network.node_coordinates(&edge.to)) else { continue; };
            (vec![a, b], GeometryEvidence::RegisteredEndpoints)
        };
        let Some(path) = Polyline::new(&points) else { continue; };
        geometries.insert(edge.id.clone(), RouteGeometry { segment_id: edge.id.clone(), from: edge.from.clone(), to: edge.to.clone(),
            mode: edge.mode, evidence, points, path, historical: None });
    }
    for row in sea {
        let Some(edge) = network.segment(&row.service) else { continue; };
        if opening.tracks.contains_key(&edge.id) { continue; }
        if edge.mode != TransportMode::Shipping || edge.from != row.from_port || edge.to != row.to_port {
            return Err(io::Error::other(format!("shipping geometry does not match registered segment {}", row.service)));
        }
        let evidence = match row.kind.as_str() {
            "estimated_track" => GeometryEvidence::EstimatedSeaTrack,
            "service_relation" => GeometryEvidence::ServiceRelation,
            _ => return Err(io::Error::other(format!("unknown shipping geometry evidence {}", row.service))),
        };
        let path = Polyline::new(&row.points).ok_or_else(|| io::Error::other(format!("invalid shipping geometry {}", row.service)))?;
        geometries.insert(row.service.clone(), RouteGeometry { segment_id: row.service, from: row.from_port, to: row.to_port,
            mode: edge.mode, evidence, points: row.points, path, historical: None });
    }
    // Reuse the formal scene's dated corridor facts and slice the actual leg.
    for source in SHARDS {
        let shard: serde_json::Value = serde_json::from_slice(source.bytes)?;
        let (Some(valid_from), Some(valid_to)) = (shard["metadata"]["valid_from"].as_str(), shard["metadata"]["valid_to"].as_str()) else {
            return Err(io::Error::other("historical transport geometry has no dated validity"));
        };
        let Some(facts) = shard["evidence_catalog"]["facts"].as_array() else { continue; };
        for fact in facts {
            let value = &fact["value"];
            if value["geometry_status"] != "BOUNDED_HISTORICAL_CORRIDOR_REFERENCE" { continue; }
            let Ok(points) = serde_json::from_value::<Vec<[f64;2]>>(value["geometry"]["coordinates"].clone()) else { continue; };
            match value["kind"].as_str() {
                Some("corridor") => {
                    if let Some(path) = value["segment_id"].as_str().and_then(|id| geometries.get_mut(id)) {
                        if !opening.tracks.contains_key(&path.segment_id) {
                            replace_corridor(path, points, valid_from, valid_to);
                        }
                    }
                }
                Some("rail") => {
                    let Ok(places) = serde_json::from_value::<Vec<String>>(value["places"].clone()) else { continue; };
                    for path in geometries.values_mut().filter(|path|
                        path.mode == TransportMode::Rail && !opening.tracks.contains_key(&path.segment_id)) {
                        if let Some(slice) = slice_corridor(&places, &points, [&path.from, &path.to], [path.points[0], *path.points.last().unwrap()]) {
                            replace_corridor(path, slice, valid_from, valid_to);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(geometries)
}

fn replace_corridor(geometry: &mut RouteGeometry, points: Vec<[f64;2]>, valid_from: &str, valid_to: &str) {
    if let Some(path) = Polyline::new(&points) {
        let original_points = std::mem::replace(&mut geometry.points, points);
        let original_path = std::mem::replace(&mut geometry.path, path);
        let old = geometry.historical.take();
        // Superseding a reference must retain registered geometry as fallback.
        let (points,path,evidence) = old.map_or((original_points,original_path,geometry.evidence),
            |old| (old.points,old.path,old.evidence));
        geometry.historical = Some(HistoricalChoice { valid_from: valid_from.into(), valid_to: valid_to.into(),
            active: true, points, path, evidence });
        geometry.evidence = GeometryEvidence::HistoricalCorridor;
    }
}

fn slice_corridor(places: &[String], points: &[[f64;2]], ids: [&str;2], ends: [[f64;2];2]) -> Option<Vec<[f64;2]>> {
    let last = points.len().checked_sub(1)?;
    let nearest = |id, point| {
        let index = places.iter().position(|place| place == id)?;
        if index == 0 { return Some(0); }
        if index + 1 == places.len() { return Some(last); }
        let target = radial(point);
        points.iter().enumerate().min_by(|(_,a),(_,b)| radial(**a).distance_squared(target).total_cmp(&radial(**b).distance_squared(target))).map(|(i,_)| i)
    };
    let (first, last) = (nearest(ids[0], ends[0])?, nearest(ids[1], ends[1])?);
    if first < last { Some(points[first..=last].to_vec()) }
    else if first > last { Some(points[last..=first].iter().rev().copied().collect()) } else { None }
}

fn radial(point: [f64;2]) -> DVec3 { DVec3::from_array(camera::frame(point)[2]) }
fn valid_point(point: [f64;2]) -> bool {
    point.iter().all(|x| x.is_finite()) && point[0].abs() <= 180. && point[1].abs() <= 90.
}
struct Span { start: DVec3, forward: DVec3, from: f64, to: f64 }
struct Polyline { spans: Vec<Span>, length: f64, endpoints: [[f64;2];2] }
#[derive(Clone, Copy, Debug)]
pub struct PathSample { pub lon_lat: [f64;2], pub unit: [f64;3], pub tangent: [f64;3] }
impl Polyline {
    fn new(points: &[[f64;2]]) -> Option<Self> {
        if points.len() < 2 || points.iter().any(|&p| !valid_point(p)) { return None; }
        let mut spans = Vec::with_capacity(points.len() - 1);
        let mut length = 0.;
        for pair in points.windows(2) {
            let (a,b) = (radial(pair[0]), radial(pair[1]));
            let cross = a.cross(b);
            let angle = cross.length().atan2(a.dot(b));
            if angle < 1e-12 { continue; }
            if angle >= std::f64::consts::PI - 1e-10 { return None; }
            let to = length + angle;
            spans.push(Span { start: a, forward: cross.cross(a).normalize(), from: length, to });
            length = to;
        }
        (!spans.is_empty() && length.is_finite()).then(|| Self { spans, length, endpoints: [points[0], *points.last().unwrap()] })
    }
    fn sample(&self, progress: f64, reversed: bool) -> Option<PathSample> {
        if !progress.is_finite() { return None; }
        let t = progress.clamp(0.,1.);
        let along = if reversed { 1. - t } else { t };
        let at = along * self.length;
        let index = self.spans.partition_point(|span| span.to < at).min(self.spans.len() - 1);
        let span = &self.spans[index];
        let (sin,cos) = (at - span.from).sin_cos();
        let unit = span.start * cos + span.forward * sin;
        let tangent = (span.forward * cos - span.start * sin) * if reversed { -1. } else { 1. };
        let lon_lat = if along == 0. { self.endpoints[0] } else if along == 1. { self.endpoints[1] } else { camera::geographic(unit.to_array()) };
        Some(PathSample { lon_lat, unit: unit.to_array(), tangent: tangent.to_array() })
    }

    // Only the visible representative can request a model turn. The two
    // samples stay on this booking's polyline, one on each side of a bend.
    fn water_turn(&self, row: &ProjectedCargo<'_>, mpp: f64) -> Option<WaterTurn> {
        let course = row.model_heading?;
        let reversed = row.cargo.reversed;
        let at = (if reversed { 1. - row.progress } else { row.progress }) * self.length;
        let i = self.spans.partition_point(|span| span.to < at);
        let span = self.spans.get(i)?;
        let joint = if at - span.from < span.to - at { i } else { i + 1 };
        let a = self.spans.get(joint.checked_sub(1)?)?;
        let b = self.spans.get(joint)?;
        // Adjacent turns never overlap. Do not aim across a tight turn,
        // a terminal or a reversal, even when the chord would be nonzero.
        let length = crate::cold_scene::consignments::waterline(row.kind, mpp);
        let arm = 0.5 * (length / EARTH).min(a.to - a.from).min(b.to - b.from);
        if (at - b.from).abs() >= arm { return None; }
        let (sin, cos) = (a.to - a.from).sin_cos();
        let incoming = a.forward * cos - a.start * sin;
        if incoming.dot(b.forward) < std::f64::consts::FRAC_1_SQRT_2 { return None; }
        let point = |span: &Span, d: f64| {
            let (sin, cos) = (d - span.from).sin_cos();
            span.start * cos + span.forward * sin
        };
        let delta = point(b, at + arm) - point(a, at - arm);
        let up = radial(row.lon_lat);
        let chord = (delta - up * delta.dot(up)).try_normalize()?;
        let chord = if reversed { -chord } else { chord };
        (chord.dot(DVec3::from_array(course)) > 0.).then_some(WaterTurn { course, chord: chord.to_array() })
    }
}

/// Arc-length interpolation of the stored polyline, including dateline spans.
#[cfg(test)]
pub fn interpolate_path(points: &[[f64;2]], progress: f64, reversed: bool) -> Option<PathSample> {
    Polyline::new(points)?.sample(progress, reversed)
}

pub fn normalized_progress(now: i64, starts: i64, ends: i64) -> Option<f64> {
    let duration = i128::from(ends) - i128::from(starts);
    if duration <= 0 { return None; }
    Some(((i128::from(now) - i128::from(starts)) as f64 / duration as f64).clamp(0.,1.))
}

fn in_view([x,y]: [f64;2], size: [u32;2], padding: f64) -> bool {
    x.is_finite() && y.is_finite() && x >= -padding && y >= -padding && x <= f64::from(size[0]) + padding && y <= f64::from(size[1]) + padding
}

fn projected_pose(sample: PathSample, camera: &Camera, size: [u32;2]) -> Option<([f32;2],[f32;2],f64)> {
    let position = camera.project_vec(sample.unit, size)?;
    if !in_view(position, size, 22.) { return None; }
    let unit = DVec3::from_array(sample.unit);
    let tangent = DVec3::from_array(sample.tangent);
    let delta = (camera.mpp * 3. / EARTH).clamp(1e-7,0.004);
    let forward = camera.project_vec((unit + tangent * delta).normalize().to_array(), size);
    let (tip, sign) = match forward {
        Some(p) => (p, 1.),
        None => (camera.project_vec((unit - tangent * delta).normalize().to_array(), size)?, -1.),
    };
    let difference = [(tip[0] - position[0]) * sign, (tip[1] - position[1]) * sign];
    let length = difference[0].hypot(difference[1]);
    if !length.is_finite() || length < 1e-9 { return None; }
    // The heading sample also measures local pixels per metre, including
    // pitch and the globe's compression towards the horizon.
    Some((position.map(|v| v as f32), difference.map(|v| (v/length) as f32), length / (delta * EARTH)))
}

#[cfg(test)]
fn project(snapshot: &Snapshot, geometry: &BTreeMap<String, RouteGeometry>, camera: &Camera, size: [u32;2]) -> (Mesh, Frame) {
    project_map(snapshot,geometry,camera,size,None,None)
}

fn project_map(snapshot: &Snapshot, geometry: &BTreeMap<String, RouteGeometry>, camera: &Camera, size: [u32;2],
    scene: Option<&crate::transport_scene::TransportScene>, water: Option<&WaterPages>) -> (Mesh, Frame) {
    use crate::cold_scene::consignments::{HANDOFF, POLITICAL_MAX};
    let near = camera.mpp < POLITICAL_MAX;
    let lod = if scene.is_some() { Lod::logistics(camera) } else { Lod::for_camera(camera) };
    let mut frame = Frame { minute: snapshot.minute, lod,
        stats: Stats { moving_cargo: snapshot.moving_count, unsupported_or_unmapped: snapshot.unsupported,
            blocked_segments: snapshot.warnings.keys().filter(|(_,reason)| matches!(reason, WarningReason::NavalBlockade | WarningReason::TransportBlockade)).count(),
            marker_limit: lod.marker_limit(), vertex_limit: MAX_VERTICES, cell_pixels: lod.cell_pixels(), ..Stats::default() }, ..Frame::default() };
    let mut mesh = Mesh::default();
    if size.contains(&0) || !camera.mpp.is_finite() || camera.mpp <= 0. { return (mesh, frame); }
    let blockades: BTreeSet<_> = snapshot.warnings.keys()
        .filter(|(_, reason)| *reason == WarningReason::TransportBlockade)
        .map(|(id, _)| id.as_str()).collect();
    let mut clustered: BTreeMap<(i32,i32,VehicleKind,u8), ProjectedCargo<'_>> = BTreeMap::new();
    for cargo in &snapshot.cargo {
        if !(cargo.starts..cargo.ends).contains(&snapshot.minute) {continue;}
        let Some(path) = geometry.get(&cargo.segment_id) else { continue; };
        let Some(mut progress) = snapshot.progress(cargo, true)
            .filter(|progress| progress.is_finite()) else { frame.stats.unsupported_or_unmapped += 1; continue; };
        let rail = scene.and_then(|scene| scene.rail_sample(&cargo.segment_id, progress, cargo.reversed));
        let tracked = path.tracked(rail.is_some());
        // At regional scales retain the published position for road and
        // endpoint-only relations, even when another load is animating.
        if !near && !tracked {
            let Some(published) = snapshot.progress(cargo, false) else { continue; };
            progress = published;
        }
        let Some(sample) = rail.map(|(p,_)|p).or_else(||path.path.sample(progress,cargo.reversed)) else { continue; };
        let Some((position,tangent,scale)) = projected_pose(sample, camera, size) else { frame.stats.culled_cargo += 1; continue; };
        let Some(kind) = VehicleKind::for_mode(path.mode) else { continue; };
        let model_heading = tracked.then_some(sample.tangent);
        frame.stats.projected_cargo += 1;
        let bin = ((f64::from(tangent[1]).atan2(f64::from(tangent[0])) + std::f64::consts::TAU) / (std::f64::consts::TAU / 8.)).floor() as u8 % 8;
        let key = ((f64::from(position[0])/lod.cell_pixels()).floor() as i32, (f64::from(position[1])/lod.cell_pixels()).floor() as i32, kind, bin);
        let warning = cargo.info.returning || cargo.info.rerouted
            || blockades.contains(cargo.segment_id.as_str());
        if let Some(marker) = clustered.get_mut(&key) {
            marker.aggregate_count = marker.aggregate_count.saturating_add(1);
            marker.load_units = marker.load_units.saturating_add(u64::from(cargo.load_units));
            marker.warning |= warning;
        } else {
            let pixels_per_minute = if !near && tracked && cargo.return_progress.is_none() && in_view(position.map(f64::from),size,0.) {
                let metres = rail.map_or(path.path.length * EARTH, |(_,length)| length);
                let minutes = (i128::from(cargo.ends) - i128::from(cargo.starts)) as f64;
                metres * scale / minutes
            } else { 0. };
            clustered.insert(key, ProjectedCargo { cargo, position, tangent, model_heading, pixels_per_minute, passing: 0., meet: None, lon_lat: sample.lon_lat, kind,
                rail_metres: rail.map(|(_,length)| length * if cargo.reversed { 1.-progress } else { progress }),
                evidence: path.evidence, progress, aggregate_count: 1, load_units: u64::from(cargo.load_units), warning });
        }
    }
    let mut candidates: Vec<_> = clustered.into_values().collect();
    candidates.sort_by(|a,b| b.warning.cmp(&a.warning).then_with(|| b.load_units.cmp(&a.load_units))
        .then_with(|| a.cargo.info.reservation_id.cmp(&b.cargo.info.reservation_id)));
    for ((id,reason),targets) in &snapshot.warnings {
        if frame.warnings.len() >= MAX_WARNING_SEGMENTS || mesh.vertices.len() + 4 > WARNING_VERTEX_LIMIT { break; }
        let Some(path) = geometry.get(id) else { continue; };
        let mut warning = Warning { segment_id: id.clone(), reason: *reason, geometry_evidence: path.evidence, strokes: Vec::new(), affected_governments: targets.clone() };
        warning_strokes(&mut mesh, &mut warning, &path.path, camera, size);
        if !warning.strokes.is_empty() { frame.warnings.push(warning); }
    }
    let visible=candidates.len().min(lod.marker_limit());
    frame.markers.reserve(visible);
    // Blend only the economic glyph. Never pass a near-glyph chord on
    // to the resident fleet or use it to admit a hull over unknown water.
    let handoff = (scene.is_some() && camera.mpp > HANDOFF && camera.mpp < 60.)
        .then(|| (camera.point_projection(size), camera::smooth(HANDOFF, 60., camera.mpp) as f32));
    if scene.is_some() && near {
        passing_trains(&mut candidates[..visible], size);
    }
    // Only at a meet, paint both engines after the opposing coaches.
    // Use the pairs already identified for the direction arrows.
    let mut fronts = Mesh::default();
    // Only compare markers already in the distant view's draw budget.
    // Preserve positions and load ranking. Only a reduced water symbol
    // contracts its pick radius, without changing the cluster or budget.
    for (index,candidate) in candidates.iter().enumerate() {
        if frame.markers.len() == lod.marker_limit() || mesh.vertices.len() + fronts.vertices.len() + 40 > MAX_VERTICES {
            frame.stats.budget_omitted_cargo += candidate.aggregate_count;
            continue;
        }
        let ship = matches!(candidate.kind, VehicleKind::Ship | VehicleKind::RiverBoat)
            && candidate.model_heading.is_some();
        let water_turn = if ship && (camera.mpp <= HANDOFF || handoff.is_some()) {
            geometry.get(&candidate.cargo.segment_id)
                .and_then(|g| g.path.water_turn(candidate, camera.mpp.min(HANDOFF)))
        } else { None };
        let mut marker = Marker {
            pixels_per_minute: candidate.pixels_per_minute,
            position: candidate.position, tangent: candidate.tangent, lon_lat: candidate.lon_lat,
            model_heading: candidate.model_heading, water_turn: water_turn.filter(|_| camera.mpp <= HANDOFF),
            admitted: false, glyph_scale: 1., reduced_hull_length: None, wash_reach: 0., selectable: candidate.cargo.selectable,
            rail_meet: candidate.meet.and_then(|(j, distance)|
                (candidates[j].meet.map(|p| p.0) == Some(index)).then_some((index.min(j), distance))),
            kind: candidate.kind, segment_id: candidate.cargo.segment_id.clone(),
            geometry_evidence: candidate.evidence, progress: candidate.progress,
            aggregate_count: candidate.aggregate_count, load_units: candidate.load_units,
            representative: candidate.cargo.info.clone(), warning: candidate.warning,
            size: volume_size(candidate.load_units, lod),
        };
        // Only the displayed representative turns. Binning, meeting pairs,
        // cadence and pick centres still use the authoritative point sample.
        if near && marker.kind == VehicleKind::Train {
            if let (Some(scene), Some(metres), Some(tangent)) =
                (scene, candidate.rail_metres, marker.model_heading)
            {
                let sample = PathSample { lon_lat: marker.lon_lat, unit: radial(marker.lon_lat).to_array(), tangent };
                if let Some(heading) = scene.freight_rail_heading(&marker.segment_id, metres,
                    candidate.cargo.reversed, camera.mpp, sample)
                {
                    if let Some((_, projected, _)) = projected_pose(PathSample { tangent: heading, ..sample }, camera, size) {
                        marker.model_heading = Some(heading);
                        marker.tangent = projected;
                    }
                }
            }
        }
        if let (VehicleKind::Train, Some(heading), Some((view, blend))) =
            (marker.kind, marker.model_heading, handoff.as_ref())
        {
            draw_train_glyph(&mut mesh, &mut fronts, &marker, candidate.passing, heading, view, *blend);
        } else if scene.is_none() || camera.mpp > HANDOFF || marker.model_heading.is_none() {
            let compact=matches!(lod,Lod::Far) && !marker.warning
                && matches!(marker.kind,VehicleKind::Train|VehicleKind::Convoy)
                && candidates[..visible].iter().enumerate().any(|(other,near)| {
                    let dx=marker.position[0]-near.position[0];
                    let dy=marker.position[1]-near.position[1];
                    other!=index && dx*dx+dy*dy < 31.*31.
                });
            let glyph = handoff.as_ref().filter(|_| ship).and_then(|(view, blend)|
                ship_glyph(&marker, water_turn, view, *blend));
            let mut opacity = 1.;
            let mut tint_weight = 1.;
            if handoff.is_some() && ship {
                let fit = ship_fit(&marker, glyph.as_ref(), camera, size, water);
                if fit < 1. {
                    // Only the abstract route symbol may return over an
                    // unverified footprint, in the far half of the transition.
                    let middle = (HANDOFF + 60.) * 0.5;
                    let far = camera::smooth(middle, 60., camera.mpp) as f32;
                    tint_weight = 1. - camera::smooth(HANDOFF, middle, camera.mpp) as f32;
                    marker.glyph_scale = fit + (1. - fit) * far;
                    if fit == 0. {
                        opacity = far;
                        if opacity * 245. < 0.5 { marker.glyph_scale = 0.; }
                    }
                }
            }
            draw_marker(&mut mesh, &marker, compact, glyph, opacity, tint_weight);
        } else if marker.kind == VehicleKind::Train {
            draw_train_heading(&mut mesh, &marker, candidate.passing, camera);
        }
        frame.stats.represented_cargo += marker.aggregate_count;
        frame.stats.aggregated_cargo += marker.aggregate_count - 1;
        frame.markers.push(marker);
    }
    if !fronts.indices.is_empty() { mesh.append(&fronts); }
    // Use only spare vertices after admission, so meeting detail never
    // displaces a selectable shipment. The budget admits a sorted prefix.
    if handoff.is_some() {
        let view = camera.point_projection(size);
        for (i, a) in frame.markers.iter().enumerate() {
            let Some((j, _)) = candidates[i].meet else { continue; };
            if j >= i || candidates[j].meet.map(|p| p.0) != Some(i) { continue; }
            if mesh.vertices.len() + 48 > MAX_VERTICES { break; }
            draw_rail_overlap(&mut mesh, a, &frame.markers[j], &view, camera.mpp);
        }
    }
    frame.stats.markers = frame.markers.len();
    frame.stats.visible_warning_segments = frame.warnings.len();
    frame.stats.vertices = mesh.vertices.len();
    frame.stats.indices = mesh.indices.len();
    (mesh, frame)
}

fn volume_size(load: u64, lod: Lod) -> f32 {
    let grade = match load { 0..=4 => 0., 5..=24 => 1.5, 25..=99 => 3., _ => 4.5 };
    (match lod { Lod::Far => 4.5, Lod::Middle => 5.5, Lod::Near => 6.5 }) + grade
}

// Only the authorised representatives of installed rail poses can
// affect each other's chevrons. The padding outside the view is for
// clipping, not evidence of a visible meet.
fn passing_trains(rows: &mut [ProjectedCargo<'_>], size: [u32; 2]) {
    use glam::Vec2;
    let visible = |p: &ProjectedCargo<'_>| p.kind == VehicleKind::Train
        && p.model_heading.is_some() && in_view(p.position.map(f64::from), size, 0.);
    // Also used by the resident fleet below the logistics ink cutoff.
    // Group first so unrelated corridors never enter the pair loop.
    let mut rails: Vec<_> = (0..rows.len()).filter(|&i| visible(&rows[i])).collect();
    rails.sort_unstable_by(|&i,&j| rows[i].cargo.segment_id.cmp(&rows[j].cargo.segment_id).then(i.cmp(&j)));
    let mut start = 0;
    for (at, &i) in rails.iter().enumerate() {
        if rows[rails[start]].cargo.segment_id != rows[i].cargo.segment_id { start = at; }
        let (before, rest) = rows.split_at_mut(i);
        let a = &mut rest[0];
        for &j in &rails[start..at] {
            let b = &mut before[j];
            if a.cargo.reversed == b.cargo.reversed { continue; }
            let delta = Vec2::from_array(b.position) - Vec2::from_array(a.position);
            if delta.length_squared() > 144.*144. { continue; }
            let u = Vec2::from_array(a.tangent);
            let v = Vec2::from_array(b.tangent);
            let opposing = -u.dot(v);
            if opposing <= 0.55 { continue; }
            // A shared axis keeps the signed gap symmetric through a
            // bend or a change of ranking. Reject nearby folded runs.
            let axis = (u-v).normalize();
            let gap = f64::from(delta.dot(axis));
            let across = f64::from(delta.perp_dot(axis).abs());
            // Allow several train lengths on either side of the meet.
            // Evaluate from this frame alone, including paused camera moves.
            let weight = camera::smooth(0.55,0.95,f64::from(opposing))
                * (1.-camera::smooth(6.,16.,across))
                * (1.-camera::smooth(40.,136.,gap)) * camera::smooth(-108.,-4.,gap);
            a.passing = a.passing.max(weight as f32);
            b.passing = b.passing.max(weight as f32);
            // Arrow clearance is deliberately broad. Roofs need a common
            // centreline and a reliable opposite course, even on a bend.
            if opposing > 0.98 && across < 1.5 && gap.abs() < 32. {
                let (Some(sa), Some(sb)) = (a.rail_metres, b.rail_metres) else { continue; };
                let d = (sa-sb).abs();
                if d > 1800. { continue; }
                if a.meet.is_none_or(|p| d < p.1) { a.meet = Some((j, d)); }
                if b.meet.is_none_or(|p| d < p.1) { b.meet = Some((i, d)); }
            }
        }
    }
}

// Repaint only the shared roof interval. Each train keeps its own local
// left half, so reversing the course exchanges sides without moving a pose.
fn draw_rail_overlap(mesh: &mut Mesh, a: &Marker, b: &Marker, view: &camera::PointProjection, mpp: f64) {
    use crate::cold_scene::consignments::HANDOFF;
    use glam::Vec2;
    let (Some(ha), Some(hb)) = (a.model_heading, b.model_heading) else { return; };
    let near = 1. - camera::smooth(HANDOFF, 60., mpp);
    let half = |heading, r: f32| {
        let axis = camera::dot(view.axes[0], heading).hypot(camera::dot(view.axes[1], heading)*view.pitch_cos);
        let scale = camera::smooth(28., 62.5, mpp.min(HANDOFF));
        let length = (1080. / mpp.min(HANDOFF)).min(30.);
        (near * 0.5 * length * (1. + 0.28*scale) * axis + (1.-near)*1.35*f64::from(r)) as f32
    };
    let (la, lb) = (half(ha, a.size), half(hb, b.size));
    let delta = Vec2::from_array(b.position) - Vec2::from_array(a.position);
    let axis = (Vec2::from_array(a.tangent) - Vec2::from_array(b.tangent)).normalize();
    let gap = delta.dot(axis);
    let overlap = la + lb - gap.abs();
    if overlap <= 0. || la.min(lb) < 5. { return; }
    let fade = near
        * camera::smooth(0., 4., f64::from(overlap))
        * (1. - camera::smooth(0.5, 1.5, f64::from(delta.perp_dot(axis).abs())));
    for (row, len, other) in [(a, la, lb), (b, lb, la)] {
        let [x,y] = row.position;
        let [u,v] = row.tangent;
        let point = |s: f32, w: f32| [x + s*u + w*v, y + s*v - w*u];
        let mut band = |lo: f32, hi: f32, inner, outer, mut color: [u8;4]| {
            let l = (lo*len).max(gap-other);
            let h = (hi*len).min(gap+other);
            if l >= h { return; }
            color[3] = (f64::from(color[3])*fade).round() as u8;
            mesh.shape(&[point(l,inner),point(h,inner),point(h,outer),point(l,outer)], color);
        };
        band(-0.81, 0.81, 0., 2.9, EDGE);
        band(-0.78, 0.28, 0.55, 2.55, [107,128,145,255]);
        band(-0.54, -0.45, 0.55, 2.55, [238,208,166,255]);
        band(0.28, 0.53, 0.55, 2.85, [226,127,56,255]);
        band(0.53, 0.84, 0.55, 2.2, [14,21,25,255]);
    }
}

// The rail model owns the centre after handoff. Move only the open tip
// to the same local side on each train, hence opposite sides of the bed.
fn draw_train_heading(mesh: &mut Mesh, marker: &Marker, passing: f32, camera: &Camera) {
    let [x, y] = marker.position;
    let [u, v] = marker.tangent;
    let point = |a: f32, b: f32| [x + a*u - b*v, y + a*v + b*u];
    let tip = 18. + 0.28 * marker.size;
    // A short open chevron leaves the engine, coal tender and coaches
    // visible. Retain the directional tip, aggregate bar and warning.
    for side in [-1., 1.] {
        let wing = |a: f32, b: f32| point(a*(1.-0.38*passing), b*side*(1.-0.5*passing)-11.*passing);
        mesh.shape(&[wing(tip, 0.), wing(13.4, 6.6), wing(11.7, 5.), wing(tip-3.5, 0.)], EDGE);
        mesh.shape(&[wing(tip-1., 0.), wing(13.4, 5.7), wing(12.8, 5.), wing(tip-2.4, 0.)], TRAIN_RGBA);
    }
    if marker.aggregate_count > 1 {
        // A short tab beside the coach denotes multiple consignments.
        // In a tilted view its 1.91-high roof can project onto this side.
        let rise = (1080. / camera.mpp).min(30.) * (1.91 / 15.402)
            * (1.23 + 1.37 * camera::smooth(28.,62.5,camera.mpp)) * camera.pitch().sin();
        let tab = |a, b: f32| point(a, b + (-u).max(0.) * rise as f32);
        mesh.shape(&[tab(-7.6,3.3),tab(-0.4,3.3),tab(-1.4,5.8),tab(-6.6,5.8)], EDGE);
        mesh.shape(&[tab(-6.8,3.9),tab(-1.2,3.9),tab(-1.8,5.2),tab(-6.2,5.2)], TRAIN_RGBA);
    }
    if marker.warning {
        mesh.shape(&[point(-11., -5.), point(-2., -5.), point(-6.5, -12.5)], EDGE);
        mesh.shape(&[point(-9.5, -5.9), point(-3.5, -5.9), point(-6.5, -11.)], WARNING_RGBA);
    }
}

// The near silhouette follows unit_steam_train. Its shoulders converge on
// the original diamond at 60 m/px. The pick radius stays load-based.
fn draw_train_glyph(mesh: &mut Mesh, fronts: &mut Mesh, marker: &Marker, passing: f32, heading: [f64; 3],
    view: &camera::PointProjection, blend: f32) {
    use crate::cold_scene::consignments::HANDOFF;
    let [x,y] = marker.position;
    let [u,v] = marker.tangent;
    let r = marker.size;
    let mix = |a: f32,b: f32| a*(1.-blend) + b*blend;
    let point = |a: f32,b: f32| [x + a*u - b*v, y + a*v + b*u];
    // Match the projected longitudinal scale in View::matrix. Allow a
    // narrow rim around the centre stripe even at the lightest load.
    let scale = camera::smooth(28.,62.5,HANDOFF);
    let axis = camera::dot(view.axes[0],heading)
        .hypot(camera::dot(view.axes[1],heading)*view.pitch_cos);
    let length = (1080./HANDOFF).min(30.);
    let half = (0.5*length*(1.+0.28*scale)*axis) as f32;
    let along = mix(half/1.35,r);
    let across = mix(3.3+0.12*(r-volume_size(0,Lod::Near)),r);
    let body = |a: f32,b: f32| point(a*along,b*across);
    let near = 1.-blend;
    let outline = |end: f32, shoulder: f32, width: f32| {
        let s = shoulder*near;
        [body(end,0.),body(s,width),body(-s,width),body(-end,0.),body(-s,-width),body(s,-width)]
    };
    let mut roof = TRAIN_RGBA;
    for (c,slate) in roof[..3].iter_mut().zip([107.,128.,145.]) {
        *c = mix(slate,f32::from(*c)).round() as u8;
    }
    mesh.shape(&outline(1.35,1.11,0.95),EDGE);
    mesh.shape(&outline(1.1,0.96,0.68),roof);
    let seam = mix(-0.66,-0.3);
    let span = mix(0.65,0.3);
    mesh.line(body(seam,-span),body(seam,span),1.2,[238,208,166,240]);

    // Positive Z is the boiler end. Keep both pieces inside this train's
    // envelope. The network opacity is applied later to the combined mesh.
    let alpha = (250.*near).round() as u8;
    if alpha > 0 {
        let front = if passing > 0. { &mut *fronts } else { &mut *mesh };
        let w = 0.67*near;
        front.shape(&[body(1.29,0.),body(1.04,w),body(0.65,w),body(0.65,-w),body(1.04,-w)],
            [14,21,25,alpha]);
        let cab = 0.85*near;
        front.shape(&[body(0.72,cab),body(0.38,cab),body(0.38,-cab),body(0.72,-cab)],
            [226,127,56,alpha]);
    }

    // Keep the whole arrow parallel to the track. At a meet its tip
    // starts at the matching chevron, on the opposite side to its tab.
    let tip = (18.+0.28*r)*(1.-0.38*passing);
    let side = mix(-11.*passing,0.);
    let base = mix(tip-4.,1.95*r);
    let wing = mix(3.3,0.34*r);
    let mut ink = TRAIN_RGBA;
    for i in 0..3 {
        ink[i] = mix(f32::from(EDGE[i]), f32::from(TRAIN_RGBA[i])).round() as u8;
    }
    mesh.line(point(mix(tip-5.,1.4*r),side),point(mix(tip-2.,2.15*r),side),1.3,ink);
    mesh.shape(&[point(mix(tip,2.55*r),side),point(base,side-wing),point(base,side+wing)],ink);
    if marker.aggregate_count > 1 {
        let rise = length*(1.91/15.402)*(1.23+1.37*scale)*(1.-view.pitch_cos.powi(2)).max(0.).sqrt();
        let tab = mix(4.55+(-u).max(0.)*rise as f32,1.05*r);
        mesh.line(point(mix(-7.6,-1.1*r),tab),point(mix(-0.4,0.65*r),tab),1.8,ink);
    }
    if marker.warning {
        let edge = mix(-5.,-r);
        mesh.shape(&[point(mix(-11.,-1.1*r),edge),point(mix(-2.,-0.3*r),edge),
            point(mix(-6.5,-0.7*r),mix(-12.5,-1.65*r))], WARNING_RGBA);
    }
}

struct ShipGlyph {
    tangent: [f32; 2],
    along: f32,
    beam: f32,
    near: f32,
}

fn ship_glyph(marker: &Marker, turn: Option<WaterTurn>, view: &camera::PointProjection, blend: f32) -> Option<ShipGlyph> {
    use crate::cold_scene::consignments::{waterline, HANDOFF};
    use glam::Vec2;
    let heading = turn.map_or(marker.model_heading?, |t| t.chord);
    let axis = Vec2::new(camera::dot(view.axes[0], heading) as f32,
        (-camera::dot(view.axes[1], heading) * view.pitch_cos) as f32);
    let tangent = axis.try_normalize()?.lerp(Vec2::from_array(marker.tangent), blend).try_normalize()?;
    // The hull spans [-1.3, 1.6] along and +/-0.72 across. Start from
    // its nominal projected waterline, keeping room for the deck and load
    // grades over the ribbon. Check this projected footprint separately.
    let length = (waterline(marker.kind, HANDOFF) / HANDOFF) as f32 * axis.length();
    let along = (length / 2.9).clamp(4.2, marker.size);
    let beam = 5. + 0.2 * (marker.size - volume_size(0, Lod::Near));
    let near = 1. - blend;
    Some(ShipGlyph { tangent: tangent.to_array(), near,
        along: along * near + marker.size * blend, beam: beam * near + marker.size * blend })
}

// Stations of the outer hull, from stern to bow. The two halves share
// their centreline. Sample in screen space to include pitch and glyph yaw.
const HULL: [(f32, f32); 3] = [(-1.3, 0.65), (0.55, 0.72), (1.6, 0.)];

fn ship_fit(marker: &Marker, glyph: Option<&ShipGlyph>, camera: &Camera, size: [u32;2],
    water: Option<&WaterPages>) -> f32 {
    let Some(pages) = water else { return 0.; };
    if pages.point_is_water(marker.lon_lat) != Some(true) { return 0.; }
    let (axis, along, beam, offset) = glyph.map_or((marker.tangent, marker.size, marker.size, 0.),
        |g| (g.tangent, g.along, g.beam, 0.15 * g.near));
    let [u,v] = axis.map(f64::from);
    let [x,y] = marker.position.map(f64::from);
    let vertical = 1. / camera.pitch().cos();
    let steps = camera.mpp / 32.;
    let longitudinal = steps * u.hypot(v * vertical);
    let transverse = steps * v.hypot(u * vertical);
    let mut scale = 1_f32;
    'fit: for _ in 0..4 {
        for pair in HULL.windows(2) {
            let (a,b) = pair[0];
            let (c,d) = pair[1];
            let count = (f64::from((c-a)*along*scale) * longitudinal).ceil().max(1.) as i32;
            for i in 0..=count {
                let t = i as f32 / count as f32;
                let z = f64::from((a + (c-a)*t - offset)*along*scale);
                let width = f64::from((b + (d-b)*t)*beam*scale);
                let lanes = (width * transverse).ceil() as i32;
                for j in -lanes..=lanes {
                    let r = width * f64::from(j) / f64::from(lanes.max(1));
                    let pixel = [x + z*u - r*v, y + z*v + r*u];
                    if camera.geographic_at(pixel,size).and_then(|ll| pages.point_is_water(ll)) != Some(true) {
                        scale *= 0.66;
                        continue 'fit;
                    }
                }
            }
        }
        return scale;
    }
    0.
}

fn draw_marker(mesh: &mut Mesh, marker: &Marker, compact: bool, glyph: Option<ShipGlyph>,
    opacity: f32, tint_weight: f32) {
    let first = mesh.vertices.len();
    let [x,y] = marker.position;
    let r = marker.size;
    let [u,v] = glyph.as_ref().map_or(marker.tangent, |g| g.tangent);
    let point = |a: f32,b: f32| match &glyph {
        Some(g) => {
            let (a,b) = ((a - 0.15 * g.near) * g.along, b * g.beam);
            [x + (a*u-b*v), y+(a*v+b*u)]
        }
        None => [x + (a*u-b*v)*r, y+(a*v+b*u)*r],
    };
    let color = match marker.kind { VehicleKind::Train => TRAIN_RGBA, VehicleKind::Convoy => ROAD_RGBA, _ => SHIP_RGBA };
    if compact {
        mesh.shape(&[point(1.4,0.),point(-0.92,0.79),point(-0.92,-0.79)], EDGE);
        mesh.shape(&[point(0.98,0.),point(-0.65,0.48),point(-0.65,-0.48)],color);
        if marker.aggregate_count > 1 { mesh.line(point(-1.18,-0.52),point(-1.18,0.52),1.5,color); }
        return;
    }
    let mut ink = color;
    if matches!(marker.kind, VehicleKind::Ship | VehicleKind::RiverBoat) {
        // The blue route is visible under the small hull at handoff.
        // Carry the model's wood and canvas into the existing symbol,
        // retaining each part's alpha and the single network fade.
        let tint = |mut far: [u8;4], near: [u8;3]| {
            if let Some(g) = &glyph {
                for i in 0..3 {
                    let c = f32::from(far[i]);
                    far[i] = (c + (f32::from(near[i]) - c) * g.near * tint_weight).round() as u8;
                }
            }
            far
        };
        let edge = tint(EDGE, [5,20,31]);
        let hull = tint(color, [221,143,76]);
        let deck = tint([176,214,218,245], [255,244,215]);
        ink = tint(color, [255,239,188]);
        let [(a,b),(c,d),(e,_)] = HULL;
        mesh.shape(&[point(e,0.),point(c,d),point(a,b),point(a,-b),point(c,-d)], edge);
        mesh.shape(&[point(1.35,0.),point(0.45,0.48),point(-1.05,0.43),point(-1.05,-0.43),point(0.45,-0.48)], hull);
        mesh.shape(&[point(-0.7,-0.24),point(0.05,-0.24),point(0.05,0.24),point(-0.7,0.24)], deck);
    } else {
        mesh.shape(&[point(1.35,0.),point(0.,0.95),point(-1.35,0.),point(0.,-0.95)], EDGE);
        mesh.shape(&[point(1.1,0.),point(0.,0.68),point(-1.1,0.),point(0.,-0.68)], color);
        mesh.line(point(-0.3,-0.3),point(-0.3,0.3),1.2,[238,208,166,240]);
    }
    // Keep the small arrowhead and alert at least as large as on the
    // lightest near load. Their anchors still follow the fitted hull.
    let (dx, dy) = if let Some(g) = &glyph {
        let min = volume_size(0, Lod::Near);
        ((min / g.along - 1.).max(0.), (min / g.beam - 1.).max(0.))
    } else { (0., 0.) };
    let arrow = |a: f32,b: f32| point(a + (a - 1.4) * dx, b + b * dy);
    mesh.line(point(1.4,0.),arrow(2.15,0.),1.3,ink);
    mesh.shape(&[arrow(2.55,0.),arrow(1.95,-0.34),arrow(1.95,0.34)],ink);
    if marker.aggregate_count > 1 { mesh.line(point(-1.1,1.05),point(0.65,1.05),1.8,ink); }
    // Scale the attached arrow and load bar with the hull. Keep warnings
    // separate, including when there is no admissible ship to pick.
    if marker.glyph_scale < 1. {
        for vertex in &mut mesh.vertices[first..] {
            for (p,center) in vertex.position.iter_mut().zip(marker.position) {
                *p = center + (*p - center) * marker.glyph_scale;
            }
            vertex.color[3] = (f32::from(vertex.color[3]) * opacity).round() as u8;
        }
    }
    if marker.warning { mesh.shape(&[point(-1.1-0.4*dx,-1.),point(-0.3+0.4*dx,-1.),point(-0.7,-1.65-0.65*dy)],WARNING_RGBA); }
}

fn clip_segment(a: [f64;2], b: [f64;2], size: [u32;2]) -> Option<[[f32;2];2]> {
    if a.iter().chain(&b).any(|x| !x.is_finite()) { return None; }
    let dx = b[0]-a[0]; let dy=b[1]-a[1];
    let mut lo: f64=0.; let mut hi: f64=1.;
    for (p,q) in [(-dx,a[0]+2.),(dx,f64::from(size[0])+2.-a[0]),(-dy,a[1]+2.),(dy,f64::from(size[1])+2.-a[1])] {
        if p.abs() < 1e-12 { if q < 0. { return None; } continue; }
        let t=q/p;
        if p<0. {lo=lo.max(t);} else {hi=hi.min(t);}
        if lo>hi {return None;}
    }
    Some([[a[0]+dx*lo,a[1]+dy*lo].map(|v|v as f32),[a[0]+dx*hi,a[1]+dy*hi].map(|v|v as f32)])
}

fn warning_strokes(mesh: &mut Mesh, warning: &mut Warning, path: &Polyline, camera: &Camera, size:[u32;2]) {
    let steps = ((path.length*EARTH/camera.mpp/16.).ceil() as usize).clamp(8,MAX_WARNING_SAMPLES);
    let mut previous = None;
    for i in 0..=steps {
        if mesh.vertices.len()+4 > WARNING_VERTEX_LIMIT { break; }
        let point = path.sample(i as f64/steps as f64,false).and_then(|sample|camera.project_vec(sample.unit,size));
        if let (Some(a),Some(b)) = (previous,point) {
            if let Some([a,b])=clip_segment(a,b,size) {
                let length=(b[0]-a[0]).hypot(b[1]-a[1]);
                if length>0.02 {
                    let mut distance=0.;
                    while distance<length && mesh.vertices.len()+4 <= WARNING_VERTEX_LIMIT {
                        let first=distance/length; let last=(distance+7.).min(length)/length;
                        let stroke=[[a[0]+(b[0]-a[0])*first,a[1]+(b[1]-a[1])*first],[a[0]+(b[0]-a[0])*last,a[1]+(b[1]-a[1])*last]];
                        mesh.line(stroke[0],stroke[1],1.8,WARNING_RGBA);
                        warning.strokes.push(stroke);
                        distance+=12.;
                    }
                }
            }
        }
        previous=point;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_map_lab::formal_clock::MINUTES_PER_DAY;

    fn cargo(id:u64,segment:&str,starts:i64,ends:i64)->MovingCargo {
        MovingCargo {segment_id:segment.into(),selectable:false,reversed:false,starts,ends,return_progress:None,load_units:2,
            info:CargoInfo {reservation_id:id,lot_id:Some(format!("test:{id}")),commodity_id:Some("coal".into()),goods_name_zh:"煤炭".into(),
                origin_name_zh:"甲城".into(),destination_name_zh:"乙城".into(),quantity:Some(1.),quantity_unit_zh:Some("吨".into()),arrival_minute:Some(ends),arrival_date:arrival_date(ends),returning:false,rerouted:false,blocked_alternative_segments:Vec::new(),endpoints_are_leg_only:false}}
    }
    fn route(id:&str,mode:TransportMode,points:Vec<[f64;2]>)->RouteGeometry {
        RouteGeometry {segment_id:id.into(),from:"a".into(),to:"b".into(),mode,evidence:GeometryEvidence::RegisteredEndpoints,path:Polyline::new(&points).unwrap(),points,historical:None}
    }
    fn view(center:[f64;2],mpp:f64)->Camera {let mut c=Camera::new([1280,720]);c.focus(center,mpp,[1280,720]);c}

    #[test]
    fn endpoints_dateline_reverse_and_polyline_distance_are_exact() {
        let points=[[170.,10.],[179.,10.],[-175.,10.]];
        assert_eq!(interpolate_path(&points,0.,false).unwrap().lon_lat,points[0]);
        assert_eq!(interpolate_path(&points,1.,false).unwrap().lon_lat,points[2]);
        assert_eq!(interpolate_path(&points,0.,true).unwrap().lon_lat,points[2]);
        let middle=interpolate_path(&points,0.5,false).unwrap();
        assert!(middle.lon_lat[0].abs()>170.);
        let reverse=interpolate_path(&points,0.5,true).unwrap();
        assert!(DVec3::from_array(middle.tangent).dot(DVec3::from_array(reverse.tangent)) < -0.999);
        let bent=[[0.,0.],[1.,0.],[1.,9.]];
        let half=interpolate_path(&bent,0.5,false).unwrap();
        assert!((half.lon_lat[0]-1.).abs()<1e-8 && (half.lon_lat[1]-4.).abs()<1e-8);
    }

    #[test]
    fn invalid_degenerate_and_extreme_times_do_not_make_nan() {
        for points in [vec![[0.,0.],[0.,0.]],vec![[f64::NAN,0.],[1.,0.]],vec![[0.,91.],[1.,0.]],vec![[0.,0.],[180.,0.]]] {
            assert!(interpolate_path(&points,0.5,false).is_none());
        }
        assert!(interpolate_path(&[[0.,0.],[1.,0.]],f64::NAN,false).is_none());
        assert_eq!(normalized_progress(0,0,0),None);
        assert_eq!(normalized_progress(1,2,1),None);
        assert_eq!(normalized_progress(-1,0,60),Some(0.));
        assert_eq!(normalized_progress(61,0,60),Some(1.));
        assert!(normalized_progress(0,i64::MIN,i64::MAX).unwrap().is_finite());
        assert_eq!(arrival_date(180*MINUTES_PER_DAY).as_deref(),Some("1900-06-30"));
    }

    #[test]
    fn horizon_and_bounds_culling_do_not_consume_marker_budget() {
        let geometry=BTreeMap::from([("front".into(),route("front",TransportMode::Rail,vec![[-1.,0.],[1.,0.]])),
            ("back".into(),route("back",TransportMode::Rail,vec![[170.,0.],[179.,0.]])),
            ("outside".into(),route("outside",TransportMode::Rail,vec![[30.,0.],[31.,0.]]))]);
        let snapshot=Snapshot {minute:30,moving_count:3,cargo:vec![cargo(1,"front",0,60),cargo(2,"back",0,60),cargo(3,"outside",0,60)],..Snapshot::default()};
        let (mesh,frame)=project(&snapshot,&geometry,&view([0.,0.],900.),[1280,720]);
        assert_eq!((frame.stats.markers,frame.stats.culled_cargo),(1,2));
        assert!(mesh.vertices.iter().all(|v|v.position.iter().all(|p|p.is_finite())));
    }

    #[test]
    fn lod_aggregation_accounts_for_every_lot_and_bounds_vertices() {
        let geometry=BTreeMap::from([("dense".into(),route("dense",TransportMode::Rail,vec![[-2.,0.],[2.,0.]]))]);
        let snapshot=Snapshot {minute:30,moving_count:20_000,cargo:(1..=20_000).map(|id|cargo(id,"dense",0,60)).collect(),..Snapshot::default()};
        for scale in [12_000.,2_000.,50.] {
            let (mesh,frame)=project(&snapshot,&geometry,&view([0.,0.],scale),[1280,720]);
            assert_eq!(frame.stats.markers,1);
            assert_eq!(frame.stats.represented_cargo,20_000);
            assert_eq!(frame.stats.aggregated_cargo,19_999);
            assert!(mesh.vertices.len()<=MAX_VERTICES && mesh.indices.iter().all(|&i|(i as usize)<mesh.vertices.len()));
        }
        assert!(Lod::Far.marker_limit()<Lod::Middle.marker_limit() && Lod::Middle.marker_limit()<Lod::Near.marker_limit());
    }

    #[test]
    fn opposite_directions_do_not_collapse_into_one_arrow() {
        let geometry=BTreeMap::from([("both".into(),route("both",TransportMode::Shipping,vec![[-2.,0.],[2.,0.]]))]);
        let a=cargo(1,"both",0,60);let mut b=cargo(2,"both",0,60);b.reversed=true;
        let snapshot=Snapshot {minute:30,moving_count:2,cargo:vec![a,b],..Snapshot::default()};
        let (_,frame)=project(&snapshot,&geometry,&view([0.,0.],12_000.),[1280,720]);
        assert_eq!(frame.markers.len(),2);
        assert!(frame.markers[0].tangent[0]*frame.markers[1].tangent[0]<0.);
    }

    #[test]
    fn blockade_without_moving_cargo_still_draws_red_dashed_segment() {
        let geometry=BTreeMap::from([("sea".into(),route("sea",TransportMode::Shipping,vec![[170.,0.],[-170.,0.]]))]);
        let snapshot=Snapshot {warnings:BTreeMap::from([(("sea".into(),WarningReason::NavalBlockade),vec!["belligerent".into()])]),..Snapshot::default()};
        let (mesh,frame)=project(&snapshot,&geometry,&view([180.,0.],12_000.),[1280,720]);
        assert_eq!(frame.stats.blocked_segments,1);
        assert_eq!(frame.warnings.len(),1);
        assert!(!frame.warnings[0].strokes.is_empty());
        assert!(mesh.vertices.iter().all(|v|v.color==WARNING_RGBA && v.position.iter().all(|p|p.is_finite())));
        assert!(mesh.vertices.len()<=WARNING_VERTEX_LIMIT);
    }

    #[test]
    fn dense_warning_routes_cannot_exhaust_the_marker_vertex_allowance() {
        let mut geometry=BTreeMap::new();let mut warnings=BTreeMap::new();
        for i in 0..200 {let id=format!("warning:{i:03}");geometry.insert(id.clone(),route(&id,TransportMode::Shipping,vec![[-70.,i as f64*0.02],[70.,i as f64*0.02]]));warnings.insert((id,WarningReason::NavalBlockade),Vec::new());}
        let snapshot=Snapshot {warnings,minute:30,moving_count:1,cargo:vec![cargo(1,"warning:000",0,60)],..Snapshot::default()};
        let (mesh,frame)=project(&snapshot,&geometry,&view([0.,0.],12_000.),[1280,720]);
        assert!(frame.warnings.len()<=MAX_WARNING_SEGMENTS);
        assert_eq!(frame.stats.markers,1);
        assert!(mesh.vertices.len()<=MAX_VERTICES);
        assert!(mesh.indices.iter().all(|&i|(i as usize)<mesh.vertices.len()));
    }

    #[test]
    fn corridor_is_sliced_and_oriented_to_the_current_leg() {
        let places=vec!["a".into(),"b".into(),"c".into()];
        let points=[[0.,0.],[1.,0.],[2.,0.],[3.,0.]];
        assert_eq!(slice_corridor(&places,&points,["b","c"],[[1.,0.],[3.,0.]]).unwrap(),points[1..]);
        assert_eq!(slice_corridor(&places,&points,["c","b"],[[3.,0.],[1.,0.]]).unwrap(),vec![[3.,0.],[2.,0.],[1.,0.]]);
    }

    #[test]
    fn dispersed_cargo_hits_the_lod_cap_with_all_omissions_accounted_for() {
        let mut geometry=BTreeMap::new();let mut loads=Vec::new();
        for x in 0..50 {for y in 0..30 {
            let id=format!("grid:{x}:{y}");let lon=-70.+x as f64*2.8;let lat=-55.+y as f64*3.7;
            geometry.insert(id.clone(),route(&id,TransportMode::Rail,vec![[lon-0.05,lat],[lon+0.05,lat]]));
            loads.push(cargo((x*30+y+1) as u64,&id,0,60));
        }}
        let snapshot=Snapshot {minute:30,moving_count:loads.len(),cargo:loads,..Snapshot::default()};
        let (mesh,frame)=project(&snapshot,&geometry,&view([0.,0.],12_000.),[1280,720]);
        assert_eq!(frame.markers.len(),Lod::Far.marker_limit());
        assert!(frame.stats.budget_omitted_cargo>0);
        assert_eq!(frame.stats.moving_cargo,frame.stats.represented_cargo+frame.stats.budget_omitted_cargo+frame.stats.culled_cargo+frame.stats.unsupported_or_unmapped);
        assert!(mesh.vertices.len()<=MAX_VERTICES);
    }

    #[test]
    fn invisible_warning_prefix_does_not_hide_a_later_visible_blockade() {
        let mut geometry=BTreeMap::new();let mut warnings=BTreeMap::new();
        for i in 0..=MAX_WARNING_SEGMENTS {
            let id=format!("back:{i:03}");
            geometry.insert(id.clone(),route(&id,TransportMode::Shipping,vec![[160.,0.],[179.,0.]]));
            warnings.insert((id,WarningReason::NavalBlockade),Vec::new());
        }
        geometry.insert("visible".into(),route("visible",TransportMode::Shipping,vec![[-1.,0.],[1.,0.]]));
        warnings.insert(("visible".into(),WarningReason::NavalBlockade),Vec::new());
        let snapshot=Snapshot {warnings,..Snapshot::default()};
        let (_,frame)=project(&snapshot,&geometry,&view([0.,0.],12_000.),[1280,720]);
        assert_eq!(frame.warnings.len(),1);
        assert_eq!(frame.warnings[0].segment_id,"visible");
    }

    #[test]
    fn historical_corridor_expiry_uses_registered_geometry_and_restores_backwards() {
        let endpoints=vec![[0.,0.],[2.,0.]];
        let curve=vec![[0.,0.],[1.,1.],[2.,0.]];
        let mut path=route("dated",TransportMode::Rail,endpoints.clone());
        replace_corridor(&mut path,curve.clone(),"1900-01-01","1901-01-01");
        path.select_date("1900-12-31");
        assert_eq!(path.evidence,GeometryEvidence::HistoricalCorridor);
        assert_eq!(path.points,curve);
        path.select_date("1901-01-01");
        assert_eq!(path.evidence,GeometryEvidence::RegisteredEndpoints);
        assert_eq!(path.points,endpoints);
        assert!(path.path.sample(0.5,false).unwrap().lon_lat[1].abs()<1e-9);
        path.select_date("1900-01-01");
        assert_eq!(path.evidence,GeometryEvidence::HistoricalCorridor);
        assert_eq!(path.points,curve);
        assert!((path.path.sample(0.5,false).unwrap().lon_lat[1]-1.).abs()<1e-8);
    }

    #[test]
    fn intercepted_ships_keep_reverse_pose_filter_and_return_eta_after_native_restore() {
        use wwo_map_lab::{
            formal_bootstrap::{WorldBootstrap, organization_diplomacy::{DiplomaticAction, DiplomaticOrder}},
            formal_save::{read_native_slot, write_native_slot},
            transport::ModeSet,
        };
        const FR: &str = "organization:gov_country_fra";
        const UK: &str = "organization:gov_british_isles_1900";
        const FLEET: &str = "fleet:french_atlantic";
        const EDGE: &str = "sea:031";
        const GOOD: &str = "kerosene";
        let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let bootstrap = WorldBootstrap::load_from(&data).unwrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        // Buy existing local opening stock before the deployment advances days.
        let price = world.quote_stock(GOOD, 100).unwrap().unit_centimes;
        let lot = world.buy_freight(GOOD, 100, price).unwrap();
        world.deploy_naval_fleet(FR, FLEET, EDGE, "north_atlantic").unwrap();
        let fleet_arrival = world.naval_fleets()[FLEET].voyage.as_ref().unwrap().arrival_day * MINUTES_PER_DAY;
        world.advance_migrated_domains(fleet_arrival, &BTreeMap::new()).unwrap();
        let edge = world.transport().segment(EDGE).unwrap();
        let (from, to) = (edge.from.clone(), edge.to.clone());
        assert_eq!(i64::from(edge.profile.travel_minutes), 10 * MINUTES_PER_DAY);
        // Select the real ten-day London service through ordinary access events;
        // no saved contract, clock, cargo, fleet or fuel is fabricated.
        let alternatives: Vec<_> = world.transport().segments().filter(|edge| edge.mode == TransportMode::Shipping
            && edge.id != EDGE && (edge.from == from || edge.to == from))
            .map(|edge| (edge.id.clone(), edge.profile.capacity_units)).collect();
        for (edge, capacity) in alternatives { world.set_segment_access(&edge, false, capacity).unwrap(); }
        let modes = ModeSet::only(TransportMode::Shipping).with(TransportMode::PortTransfer);
        let plan = world.quote_freight(lot, &to, modes).unwrap();
        assert_eq!(plan.route().legs.iter().filter(|leg| leg.mode == TransportMode::Shipping)
            .map(|leg| leg.segment_id.as_str()).collect::<Vec<_>>(), [EDGE]);
        let reservation = world.dispatch_quoted_freight(lot, plan).unwrap();
        let starts = world.transport_economy(EDGE).unwrap().reservations.into_iter()
            .find(|row| row.reservation_id == reservation).unwrap().starts;
        let base = std::env::temp_dir().join(format!("wwo-returning-overlay-{}-base.json", std::process::id()));
        let slot = base.with_file_name(format!("wwo-returning-overlay-{}-return.json", std::process::id()));
        write_native_slot(&base, &world).unwrap();
        for day in [5, 7] {
            let mut world = read_native_slot(&base, &bootstrap).unwrap();
            let interception = starts + day * MINUTES_PER_DAY;
            world.advance_migrated_domains(interception - world.clock().snapshot().total_minutes, &BTreeMap::new()).unwrap();
            assert_eq!(world.clock().snapshot().total_minutes, interception);
            world.apply_diplomatic_order(DiplomaticOrder { id: world.next_diplomatic_order_id(),
                issuer: FR.into(), counterparty: UK.into(), decision: DiplomaticAction::DeclareWar }).unwrap();
            world.set_naval_blockade(FR, FLEET, Some(UK)).unwrap();
            assert!(world.freight_naval_route_blocked(reservation, EDGE));
            let returns = starts + 2 * day * MINUTES_PER_DAY;
            write_native_slot(&slot, &world).unwrap();
            let mut restored = read_native_slot(&slot, &bootstrap).unwrap();
            restored.select_administrative_commodity(GOOD);
            for elapsed_days in [0, 1] {
                if elapsed_days > 0 { restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap(); }
                let flow = restored.economic_transport_on(EDGE).find(|row| row.reservation_id == reservation).unwrap();
                assert_eq!((flow.from, flow.to), (to.as_str(), from.as_str()));
                assert_eq!((flow.starts, flow.ends), (starts, starts + (2 * day).max(10) * MINUTES_PER_DAY));
                assert_eq!(flow.arrival_minute, returns);
                assert!((flow.return_progress.unwrap() - (1. - (day - elapsed_days) as f64 / 10.)).abs() < 0.000001);
                write_native_slot(&slot, &restored).unwrap();
                let before = std::fs::read(&slot).unwrap();
                let mut overlay = State::new(&restored).unwrap();
                let path = &overlay.geometry[EDGE].path;
                let expected = path.sample((day - elapsed_days) as f64 / 10., false).unwrap();
                let camera = view(expected.lon_lat, 2_000.);
                overlay.update(&restored, &camera, [1280, 720]);
                let cargo = overlay.snapshot.cargo.iter().find(|cargo| cargo.info.reservation_id == reservation)
                    .expect("the selected commodity must retain returning cargo metadata").clone();
                assert_eq!(cargo.info.commodity_id.as_deref(), Some(GOOD));
                assert!(cargo.info.returning && cargo.info.destination_name_zh.contains("返航"));
                assert_eq!(cargo.info.arrival_minute, Some(returns));
                assert_eq!(cargo.info.arrival_date, arrival_date(returns));
                // Project this captured lot separately so unrelated aggregation
                // cannot substitute another representative for its exact pose.
                let snapshot = Snapshot { minute: overlay.snapshot.minute, moving_count: 1,
                    cargo: vec![cargo], ..Snapshot::default() };
                let (_, frame) = project(&snapshot, &overlay.geometry, &camera, [1280, 720]);
                assert_eq!(frame.markers.len(), 1);
                let marker = &frame.markers[0];
                assert!(marker.warning);
                assert!(marker.lon_lat.iter().zip(expected.lon_lat).all(|(a,b)| (a-b).abs() < 0.0001));
                let (_, outward, _) = projected_pose(expected, &camera, [1280, 720]).unwrap();
                assert!(marker.tangent[0] * outward[0] + marker.tangent[1] * outward[1] < -0.999);
                overlay.update(&restored, &camera, [1280, 720]);
                write_native_slot(&slot, &restored).unwrap();
                assert!(before == std::fs::read(&slot).unwrap(), "overlay reads changed the native world");
            }
        }
        std::fs::remove_file(base).unwrap();
        std::fs::remove_file(slot).unwrap();
    }

    #[test]
    fn real_naval_access_marks_the_booked_cape_detour_without_mutating_world() {
        use wwo_map_lab::{formal_bootstrap::{WorldBootstrap,organization_diplomacy::{DiplomaticOrder,DiplomaticAction}},transport::ModeSet};
        const FR:&str="organization:gov_country_fra";const UK:&str="organization:gov_british_isles_1900";
        let data=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let bootstrap=WorldBootstrap::load_from(&data).unwrap();
        let mut world=bootstrap.create("british_isles_1900").unwrap();
        let price=world.quote_stock("coal",1).unwrap().unit_centimes;
        let lot=world.buy_freight("coal",1,price).unwrap();
        world.deploy_naval_fleet(FR,"fleet:french_mediterranean","sea:018","suez").unwrap();
        let arrival=world.naval_fleets()["fleet:french_mediterranean"].voyage.as_ref().unwrap().arrival_day;
        for _ in 0..arrival {world.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new()).unwrap();}
        // Hold third-port connections fixed for both quotes. The two parallel
        // London–Bombay services stay physically open throughout the test.
        let direct = world.transport().segment("sea:010").unwrap();
        let cape = world.transport().segment("shipping_cape_bombay").unwrap();
        assert_eq!((&direct.from, &direct.to), (&cape.from, &cape.to));
        assert!(direct.profile.travel_minutes < cape.profile.travel_minutes);
        let alternatives: Vec<_> = world.transport().segments().filter(|edge|
            edge.mode == TransportMode::Shipping && edge.id != direct.id && edge.id != cape.id
                && (edge.from == direct.from || edge.to == direct.from))
            .map(|edge| (edge.id.clone(), edge.profile.capacity_units)).collect();
        for (edge, capacity) in alternatives { world.set_segment_access(&edge, false, capacity).unwrap(); }
        world.apply_diplomatic_order(DiplomaticOrder {id:world.next_diplomatic_order_id(),issuer:FR.into(),counterparty:UK.into(),decision:DiplomaticAction::DeclareWar}).unwrap();
        let sea=ModeSet::only(TransportMode::Shipping).with(TransportMode::PortTransfer);
        let original=world.quote_freight(lot,"water:cshapes_gw_750:bombay",sea).unwrap();
        assert!(original.route().legs.iter().any(|leg|leg.segment_id=="sea:010"),"{:?}",original.route().legs);
        world.set_naval_blockade(FR,"fleet:french_mediterranean",Some(UK)).unwrap();
        assert_eq!(world.sea_control(UK,"suez"),wwo_map_lab::formal_bootstrap::navy::SeaControl::EnemyControl);
        assert!(!world.transport().sea_access_for(UK,"sea:010"));
        assert!(world.transport().sea_access_for(UK,"shipping_cape_bombay"));
        let plan=world.quote_freight(lot,"water:cshapes_gw_750:bombay",sea).unwrap();
        assert!(plan.route().legs.iter().any(|leg|leg.segment_id=="shipping_cape_bombay"),"{:?}",plan.route().legs);
        let reservation=world.dispatch_quoted_freight(lot,plan).unwrap();
        let starts=world.transport_economy("shipping_cape_bombay").unwrap().reservations.into_iter().find(|row|row.reservation_id==reservation).unwrap().starts;
        world.advance_migrated_domains(starts-world.clock().snapshot().total_minutes,&BTreeMap::new()).unwrap();
        assert!(world.freight_naval_route_blocked(reservation,"sea:010"));
        world.select_administrative_commodity("coal");
        // The binary crate uses public observations; complete native snapshot
        // equality is separately asserted in the library's read-interface test.
        let observe=|world:&InitialWorld| serde_json::json!({
            "clock":world.clock().snapshot(),"ledger":world.ledger().snapshot(),
            "trade_lots":world.macro_economy().shipments(),
            "owned_lots":world.freight_lots().collect::<Vec<_>>(),"fleets":world.naval_fleets(),
            "transport_access":world.transport().availability_revision(),
            "freight_movement":world.freight_movement_revision(),
        });
        let before=observe(&world);
        let mut overlay=State::new(&world).unwrap();
        for (id, expected) in [
            ("place:bombay", "孟买"),
            ("hub:cshapes_gw_750:bombay", "孟买"),
            ("water:cshapes_gw_750:bombay", "孟买"),
            ("market:center:hub:cshapes_gw_750:bombay", "孟买"),
            ("hub:british_isles_1900:liverpool", "利物浦"),
            ("hub:qing_empire:shanghai", "上海"),
        ] {
            assert_eq!(overlay.place_names.label(&world, id, "地点资料未覆盖"), expected, "{id}");
        }
        assert_eq!(overlay.place_names.label(&world, "unregistered:place", "地点资料未覆盖"), "地点资料未覆盖");
        assert_eq!(PlaceNames::source_label("Source-only city"), "Source-only city（译名待补）");
        overlay.update(&world,&view([0.,30.],12_000.),[1280,720]);
        let captured=overlay.snapshot.cargo.iter().find(|cargo|cargo.info.reservation_id==reservation).unwrap();
        assert!(captured.info.rerouted);
        assert!(captured.info.blocked_alternative_segments.iter().any(|id|id=="sea:010"));
        assert!(overlay.snapshot.warnings.contains_key(&("sea:010".into(),WarningReason::NavalBlockade)));
        assert!(overlay.snapshot.warnings.contains_key(&("shipping_cape_bombay".into(),WarningReason::DetourAroundBlockade)));
        assert_eq!(before,observe(&world));
        // A global lane warning must not mark unrelated neutral cargo as halted.
        let path="neutral";
        let geometry=BTreeMap::from([(path.into(),route(path,TransportMode::Shipping,vec![[-1.,0.],[1.,0.]]))]);
        let snapshot=Snapshot {minute:30,moving_count:1,cargo:vec![cargo(1,path,0,60)],warnings:BTreeMap::from([((path.into(),WarningReason::NavalBlockade),vec![UK.into()])]),..Snapshot::default()};
        let (_,frame)=project(&snapshot,&geometry,&view([0.,0.],12_000.),[1280,720]);
        assert_eq!(frame.markers.len(),1);
        assert!(!frame.markers[0].warning);
        assert_eq!(frame.warnings.len(),1);
    }
}
