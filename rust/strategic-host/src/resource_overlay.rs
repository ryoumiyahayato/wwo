//! Read-only resource geography projected by the same camera as the terrain.
//!
//! District quantities are opening capacity ceilings, never measured reserves,
//! inventory, or production. Source land cells retain their real footprints;
//! district/port anchors are symbols, not invented administrative polygons.
use std::{collections::BTreeMap, sync::OnceLock};

use serde::{Deserialize, Serialize};
use wwo_map_lab::resource_geography::{
    endowments, Bounds, Development, Directory, LandGrid, ResourceType,
};

use crate::{camera::{self, Camera}, overlay::Mesh};

pub const MAX_VERTICES: usize = 16_384;
pub const MAX_LABEL_GLYPHS: usize = 18;
const MAX_LABEL_VERTICES: usize = 24 * MAX_LABEL_GLYPHS * 4;
/// Display selection only, never an economic production coefficient.
const CROPLAND_MIN_CAPACITY_DENSITY: f64 = 1_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind { Coal, Iron, Oil, Rubber, Cotton, Cropland, Forest, Fishery }

impl ResourceKind {
    pub const ALL: [Self; 8] = [Self::Coal, Self::Iron, Self::Oil, Self::Rubber,
        Self::Cotton, Self::Cropland, Self::Forest, Self::Fishery];

    pub fn name(self) -> [&'static str; 2] {
        match self {
            Self::Coal => ["煤炭", "Coal"],
            Self::Iron => ["铁矿", "Iron"],
            Self::Oil => ["石油", "Oil"],
            Self::Rubber => ["橡胶", "Rubber"],
            Self::Cotton => ["棉花", "Cotton"],
            Self::Cropland => ["高产耕地", "Productive cropland"],
            Self::Forest => ["森林", "Forest"],
            Self::Fishery => ["渔港", "Fishing ports"],
        }
    }

    /// Muted colors; large land patches use a separate, much lower alpha.
    pub fn color(self) -> [u8; 4] {
        match self {
            Self::Coal => [137, 143, 151, 226],
            Self::Iron => [177, 129, 111, 226],
            Self::Oil => [152, 133, 166, 226],
            Self::Rubber => [134, 163, 139, 226],
            Self::Cotton => [202, 190, 157, 226],
            Self::Cropland => [184, 171, 111, 226],
            Self::Forest => [104, 148, 126, 226],
            Self::Fishery => [113, 165, 184, 226],
        }
    }

    fn from_good(good: &str) -> Option<Self> {
        match good {
            "coal" => Some(Self::Coal),
            "iron_ore" => Some(Self::Iron),
            "crude_petroleum" => Some(Self::Oil),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Lod { Far, Middle, Near }

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Budget {
    pub lod: Lod,
    pub cell_px: f32,
    pub markers: usize,
    pub labels: usize,
    pub patches: usize,
    pub vertices: usize,
}

pub fn budget(mpp: f64) -> Budget {
    let (lod, cell_px, markers, labels, patches) = if mpp >= 8_000. {
        (Lod::Far, 54., 144, 0, 640)
    } else if mpp >= 1_200. {
        (Lod::Middle, 32., 240, 12, 1_024)
    } else {
        (Lod::Near, 22., 360, 24, 1_280)
    };
    Budget { lod, cell_px, markers, labels, patches, vertices: MAX_VERTICES }
}

#[derive(Serialize)]
pub struct Stats {
    pub lod: Lod,
    pub marker_budget: usize,
    pub label_budget: usize,
    pub vertex_budget: usize,
    pub source_records: usize,
    pub visible_records: usize,
    pub visible_kind_counts: [usize; 8],
    pub represented_kind_counts: [usize; 8],
    pub aggregated_records: usize,
    pub thinned_clusters: usize,
    pub drawn_markers: usize,
    pub drawn_patches: usize,
    pub vertices: usize,
    pub label_vertices_upper_bound: usize,
}

#[derive(Serialize)]
pub struct Marker {
    pub position: [f32; 2],
    pub lon_lat: [f64; 2],
    pub kind: ResourceKind,
    pub radius: f32,
    pub cluster_count: usize,
    pub kind_counts: [usize; 8],
    pub undeveloped: bool,
}

#[derive(Serialize)]
pub struct Patch {
    pub points: [[f32; 2]; 4],
    pub kind: ResourceKind,
    pub color: [u8; 4],
    pub fraction_bp: u16,
}

#[derive(Serialize)]
pub struct Label {
    pub position: [f32; 2],
    pub text_zh: String,
    pub text_en: String,
    pub width: f32,
}

#[derive(Serialize)]
pub struct ResourceMembership {
    pub kind: ResourceKind,
    pub resource_name_zh: &'static str,
    pub records: usize,
}

/// Quantities refer only to the representative record. Membership counts refer
/// to resource records, never reserves, output, or a sum of mixed commodities.
#[derive(Serialize)]
pub struct ResourceHit {
    pub bounds: [f32; 4],
    pub resource_id: String,
    pub kind: ResourceKind,
    pub resource_name_zh: &'static str,
    pub place_name: String,
    pub admin_id: Option<u16>,
    pub lon_lat: [f64; 2],
    pub reserve_milli: Option<u64>,
    pub capacity_ceiling_milli_per_day: Option<u64>,
    pub available_1900_milli_per_day: Option<u64>,
    pub land_area_km2: Option<f64>,
    pub coastal_km: Option<f64>,
    pub basis_zh: &'static str,
    pub source: String,
    pub cluster_count: usize,
    pub cluster_members: Vec<ResourceMembership>,
    pub quantity_scope_zh: &'static str,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub markers: Vec<Marker>,
    pub patches: Vec<Patch>,
    pub labels: Vec<Label>,
    pub hits: Vec<ResourceHit>,
    pub stats: Stats,
    #[serde(skip)]
    mesh: Mesh,
}

impl Snapshot {
    pub fn hit_test(&self, [x, y]: [f32; 2]) -> Option<&ResourceHit> {
        if !x.is_finite() || !y.is_finite() { return None; }
        self.hits.iter().rev().find(|hit| {
            let [left, top, width, height] = hit.bounds;
            x >= left && x <= left + width && y >= top && y <= top + height
        })
    }
}

struct Record {
    id: String,
    name: String,
    kind: ResourceKind,
    point: [f64; 2],
    admin: Option<u16>,
    capacity: Option<u64>,
    available: Option<u64>,
    area: Option<f64>,
    coast: Option<f64>,
    basis: &'static str,
    source: String,
    from: i32,
    to: i32,
    priority: u8,
}

type District = (u16, String, f64, f64, f64, f64, f64, f64);

#[derive(Deserialize)]
struct DistrictTable {
    districts: Vec<District>,
    sites: Vec<(u16, String, String)>,
    site_daily_limits: BTreeMap<String, f64>,
}

const CAPACITY_BASIS: &str = "1900 情景日产能上限；不是储量、库存或实际产量";
const CROPLAND_BASIS: &str = "命名高潜力麦区或粮食容量密度≥1000毫单位/日/平方公里；情景潜力，不是实测单产";
const PORT_BASIS: &str = "正式港口邻近沿海资源；沿海长度代理，不代表港口捕鱼量";

fn records() -> &'static [Record] {
    static RECORDS: OnceLock<Vec<Record>> = OnceLock::new();
    RECORDS.get_or_init(|| {
        let data: DistrictTable = serde_json::from_str(include_str!(
            "../../../data/world_map/historical/district_resources_1900.json"
        )).expect("embedded district resource overlay");
        let mut rows = Vec::with_capacity(data.districts.len());
        let calibrated = endowments::calibration();
        let site_districts: BTreeMap<_, _> = data.sites.iter()
            .map(|(district, good, site)| (site.as_str(), (*district, good.as_str()))).collect();

        // The geography directory is authoritative for real mineral locations.
        for (kind, source_kind) in [(ResourceKind::Coal, ResourceType::Coal),
            (ResourceKind::Iron, ResourceType::Iron), (ResourceKind::Oil, ResourceType::Oil)] {
            for site in Directory::opening().in_view(source_kind, Bounds::WORLD, 1900)
                .filter(|site| published_site(site, 1900)) {
                let binding = site_districts.get(site.resource_id.as_str());
                let calibration = binding.and_then(|(id, good)| calibrated.minerals.iter()
                    .find(|row| row.admin_id == *id && row.commodity_id == *good));
                // Matching calibrated district slots are represented once below.
                if calibration.is_some() { continue; }
                let cap = binding.and_then(|(_, good)| data.site_daily_limits.get(*good))
                    .map(|cap| (cap * 1000.).round() as u64);
                rows.push(Record {
                    id: site.resource_id.clone(),
                    name: site.name_zh.as_ref().unwrap_or(&site.name).clone(),
                    kind, point: site.geometry.anchor(), admin: binding.map(|(id, _)| *id),
                    capacity: cap,
                    available: cap.map(|c| if site.development_status == Development::Working { c } else { 0 }),
                    area: None, coast: None, basis: CAPACITY_BASIS, source: site.source.clone(),
                    from: site.valid_from, to: site.valid_to, priority: 3,
                });
            }
        }
        for mineral in &calibrated.minerals {
            let Some(kind) = ResourceKind::from_good(&mineral.commodity_id) else { continue; };
            rows.push(Record {
                id: format!("district:{}:{}", mineral.admin_id, mineral.commodity_id),
                name: mineral.name.clone(), kind,
                point: [f64::from(mineral.longitude_milli) / 1000., f64::from(mineral.latitude_milli) / 1000.],
                admin: Some(mineral.admin_id), capacity: Some(mineral.capacity_ceiling_milli),
                available: Some((u128::from(mineral.capacity_ceiling_milli)
                    * u128::from(mineral.available_1900_bp) / 10000) as u64),
                area: None, coast: None, basis: CAPACITY_BASIS, source: mineral.source.clone(),
                from: 1900, to: i32::MAX, priority: 4,
            });
        }

        for (id, _, lon, lat, crops, forest, pasture, coast) in &data.districts {
            let limits = endowments::renewable_limits(*id, (lon * 1000.).round() as i32,
                (lat * 1000.).round() as i32,
                [*crops, *forest, *pasture, *coast].map(|a| (a * 100.).round() as u64));
            for (kind, good, area) in [(ResourceKind::Rubber, "natural_rubber", *forest),
                (ResourceKind::Cotton, "raw_cotton", *crops), (ResourceKind::Forest, "timber", *forest)] {
                let Some(&(potential, available)) = limits.get(good) else { continue; };
                let profile = endowments::renewable_profile(*id, good);
                rows.push(Record {
                    id: format!("district:{id}:{good}"), name: format!("{}产区", kind.name()[0]),
                    kind, point: [*lon, *lat], admin: Some(*id), capacity: Some(potential),
                    available: Some(available), area: Some(area), coast: None,
                    basis: CAPACITY_BASIS, source: profile.map_or_else(
                        || "LUH2 1900 / district_resources_1900.json".into(), |p| p.source.clone()),
                    from: 1900, to: i32::MAX,
                    priority: if profile.is_some() { 2 } else { 0 },
                });
            }
            let grain = ["wheat", "rice", "maize", "rye"].into_iter()
                .filter_map(|good| limits.get(good)).fold((0_u64, 0_u64), |sum, value|
                    (sum.0.saturating_add(value.0), sum.1.saturating_add(value.1)));
            let enhanced_wheat = calibrated.renewables.iter().any(|p|
                p.commodity_id == "wheat" && p.capacity_bp > 10000 && p.districts.contains(id));
            if grain.0 > 0 && *crops > 0.
                && (enhanced_wheat || grain.1 as f64 / *crops >= CROPLAND_MIN_CAPACITY_DENSITY) {
                rows.push(Record {
                    id: format!("district:{id}:grain_capacity"), name: "耕地产能".into(),
                    kind: ResourceKind::Cropland, point: [*lon, *lat], admin: Some(*id),
                    capacity: Some(grain.0), available: Some(grain.1), area: Some(*crops), coast: None,
                    basis: CROPLAND_BASIS, source: "LUH2 1900 / district_resources_1900.json".into(),
                    from: 1900, to: i32::MAX, priority: u8::from(enhanced_wheat),
                });
            }
        }

        // Only port identities also admitted to the formal naval/transport catalogue.
        // This adapter explicitly exposes the coastal-resource proxy in hover data.
        #[derive(Deserialize)]
        struct Ports { ports: Vec<Port> }
        #[derive(Deserialize)]
        struct Port {
            id: String, name: String, lon_lat: [f64; 2],
            #[serde(default)] transport_node_id: String,
            #[serde(default)] market_unit: String,
        }
        let ports: Ports = serde_json::from_str(include_str!("../../../data/world_map/ports.json"))
            .expect("embedded formal port identities");
        for port in ports.ports {
            if port.transport_node_id.is_empty() || port.market_unit.is_empty() { continue; }
            let vector = camera::frame(port.lon_lat)[2];
            let closest = data.districts.iter().filter(|r| {
                let polity = calibrated.market_aliases.get(&r.1).unwrap_or(&r.1);
                polity == &port.market_unit && r.7 > 0.
            }).map(|r| {
                let distance = camera::dot(vector, camera::frame([r.2, r.3])[2]).clamp(-1., 1.).acos()
                    * camera::EARTH;
                (r, distance)
            }).min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((district, distance)) = closest else { continue; };
            if distance > 300_000. { continue; }
            rows.push(Record {
                id: port.id, name: port.name, kind: ResourceKind::Fishery, point: port.lon_lat,
                admin: Some(district.0), capacity: None, available: None, area: None,
                coast: Some(district.7), basis: PORT_BASIS,
                source: "ports.json / district_resources_1900.json".into(),
                from: 1900, to: i32::MAX, priority: 3,
            });
        }
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    })
}

fn visible_point(camera: &Camera, size: [u32; 2], point: [f64; 2]) -> Option<[f32; 2]> {
    if !point.iter().all(|v| v.is_finite()) || point[1].abs() > 90. { return None; }
    let p = camera.project(point, size)?;
    if !p.iter().all(|v| v.is_finite()) || p[0] < 8. || p[0] > f64::from(size[0]) - 8.
        || p[1] < 64. || p[1] > f64::from(size[1]) - 61. { return None; }
    Some(p.map(|v| v as f32))
}

fn view(camera: &Camera, size: [u32; 2]) -> Bounds {
    let angle = camera.extent(size, 24.);
    let [lon, lat] = camera.coordinates();
    let degrees = angle.to_degrees();
    let mut result = Bounds { south: (lat - degrees).max(-90.),
        north: (lat + degrees).min(90.), ..Bounds::WORLD };
    if lat.abs() + degrees < 90. {
        let span = (angle.sin() / lat.to_radians().cos()).clamp(0., 1.).asin().to_degrees();
        result.west = (lon - span + 180.).rem_euclid(360.) - 180.;
        result.east = (lon + span + 180.).rem_euclid(360.) - 180.;
    }
    result
}

fn land_patches(camera: &Camera, size: [u32; 2], filter: Option<ResourceKind>, b: Budget) -> Vec<Patch> {
    // At city-model distance only symbols remain; no sheet is painted over roofs.
    if camera.local_models && camera.mpp < camera::CITY_INK_MPP { return Vec::new(); }
    let level = match b.lod { Lod::Far => 2, Lod::Middle => 1, Lod::Near => 0 };
    let mut cells = BTreeMap::new();
    for (kind, source) in [(ResourceKind::Cropland, ResourceType::AgriculturalLand),
        (ResourceKind::Forest, ResourceType::Forest)] {
        if filter.is_some_and(|f| f != kind) { continue; }
        let grid = LandGrid::opening(source).expect("embedded resource land cover");
        for cell in grid.in_view(view(camera, size), level) {
            let Some(fraction) = cell.fraction_bp.filter(|&v| v > 0) else { continue; };
            let old = cells.entry((cell.row, cell.col)).or_insert((kind, cell, fraction));
            if fraction > old.2 { *old = (kind, cell, fraction); }
        }
    }
    let mut projected = Vec::new();
    for (_, (kind, cell, fraction)) in cells {
        let Bounds { west, south, east, north } = cell.bounds();
        let corners = [[west, north], [east, north], [east, south], [west, south]];
        let projected_corners = corners.map(|p| camera.project(p, size));
        let [Some(a), Some(c), Some(d), Some(e)] = projected_corners else { continue; };
        let points = [a, c, d, e].map(|p| p.map(|v| v as f32));
        if !points.iter().flatten().all(|v| v.is_finite()) { continue; }
        let min_x = points.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
        let max_x = points.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_y = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
        let max_y = points.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
        if max_x < 0. || min_x > size[0] as f32 || max_y < 56.
            || min_y > size[1].saturating_sub(53) as f32 { continue; }
        let mut color = kind.color();
        color[3] = (12. + 28. * (f32::from(fraction) / 10_000.).sqrt()) as u8;
        projected.push(Patch { points, kind, color, fraction_bp: fraction });
    }
    // Even sampling avoids a north-to-south truncation wall when capped.
    let stride = projected.len().div_ceil(b.patches).max(1);
    projected.into_iter().step_by(stride).take(b.patches).collect()
}

struct Cluster<'a> {
    record: &'a Record,
    position: [f32; 2],
    count: usize,
    kinds: [usize; 8],
}

fn stronger(a: &Record, b: &Record) -> bool {
    (a.priority, a.capacity.unwrap_or(0), std::cmp::Reverse(&a.id))
        > (b.priority, b.capacity.unwrap_or(0), std::cmp::Reverse(&b.id))
}

/// No formal world state is required or mutated. The live UI caches this result
/// until camera, viewport, year, or resource selection changes.
pub fn snapshot(camera: &Camera, size: [u32; 2], year: i32, filter: Option<ResourceKind>) -> Snapshot {
    build(records(), camera, size, year, filter, true)
}

fn build(source: &[Record], camera: &Camera, size: [u32; 2], year: i32,
    filter: Option<ResourceKind>, patches: bool) -> Snapshot {
    let b = budget(camera.mpp);
    let mut result = Snapshot {
        markers: Vec::new(), patches: Vec::new(), labels: Vec::new(), hits: Vec::new(),
        stats: Stats { lod: b.lod, marker_budget: b.markers, label_budget: b.labels,
            vertex_budget: b.vertices, source_records: 0, visible_records: 0,
            visible_kind_counts: [0; 8], represented_kind_counts: [0; 8],
            aggregated_records: 0, thinned_clusters: 0, drawn_markers: 0, drawn_patches: 0,
            vertices: 0, label_vertices_upper_bound: 0 }, mesh: Mesh::default(),
    };
    if size[0] < 16 || size[1] < 125 || !camera.mpp.is_finite() || camera.mpp <= 0.
        || !camera.axes.iter().flatten().all(|v| v.is_finite()) { return result; }
    if patches { result.patches = land_patches(camera, size, filter, b); }
    for patch in &result.patches { result.mesh.shape(&patch.points, patch.color); }
    let mut occupied: BTreeMap<(i32, i32), Cluster<'_>> = BTreeMap::new();
    for record in source {
        if filter.is_some_and(|kind| record.kind != kind) || year < record.from || year >= record.to { continue; }
        // Opening capacity is not evidence of discovery. Keep the raw calibration
        // for the simulation, but it must not enter public UI counts or hits.
        if record.priority == 4 && record.available == Some(0)
            && matches!(record.kind,ResourceKind::Coal|ResourceKind::Iron|ResourceKind::Oil) { continue; }
        result.stats.source_records += 1;
        let Some(position) = visible_point(camera, size, record.point) else { continue; };
        result.stats.visible_records += 1;
        result.stats.visible_kind_counts[record.kind as usize] += 1;
        let key = ((position[0] / b.cell_px).floor() as i32, (position[1] / b.cell_px).floor() as i32);
        let cluster = occupied.entry(key).or_insert(Cluster { record, position, count: 0, kinds: [0; 8] });
        cluster.count += 1;
        cluster.kinds[record.kind as usize] += 1;
        if stronger(record, cluster.record) { cluster.record = record; cluster.position = position; }
    }
    let total_clusters = occupied.len();
    let mut candidates: Vec<_> = occupied.into_iter().collect();
    candidates.sort_by(|a, c| c.1.record.priority.cmp(&a.1.record.priority)
        .then_with(|| a.1.record.kind.cmp(&c.1.record.kind)).then_with(|| a.0.cmp(&c.0)));
    let mut accepted_positions: Vec<[f32; 2]> = Vec::new();
    let mut label_rects: Vec<[f32; 4]> = Vec::new();
    for (_, cluster) in candidates {
        if result.markers.len() >= b.markers { break; }
        let [x, y] = cluster.position;
        // Neighboring bins can meet at an edge; enforce separation across bins.
        if accepted_positions.iter().any(|p| (p[0] - x).hypot(p[1] - y) < 16.) { continue; }
        let record = cluster.record;
        let radius = match b.lod { Lod::Far => 4., Lod::Middle => 5., Lod::Near => 5.75 }
            + (cluster.count as f32).ln_1p().min(3.) * 0.45;
        let marker = Marker { position: cluster.position, lon_lat: record.point, kind: record.kind,
            radius, cluster_count: cluster.count, kind_counts: cluster.kinds,
            undeveloped: record.available == Some(0) };
        let mut symbol = Mesh::default();
        draw_marker(&marker, &mut symbol);
        if result.mesh.vertices.len() + symbol.vertices.len() > b.vertices - MAX_LABEL_VERTICES { break; }
        append(&symbol, &mut result.mesh);
        accepted_positions.push(cluster.position);
        for (total, count) in result.stats.represented_kind_counts.iter_mut().zip(cluster.kinds) {
            *total += count;
        }
        result.stats.aggregated_records += cluster.count.saturating_sub(1);
        result.hits.push(ResourceHit {
            bounds: [x - radius - 3., y - radius - 3., 2. * radius + 6., 2. * radius + 6.],
            resource_id: record.id.clone(), kind: record.kind, resource_name_zh: record.kind.name()[0],
            place_name: record.name.clone(), admin_id: record.admin, lon_lat: record.point,
            reserve_milli: None, capacity_ceiling_milli_per_day: record.capacity,
            available_1900_milli_per_day: record.available, land_area_km2: record.area,
            coastal_km: record.coast, basis_zh: record.basis, source: record.source.clone(),
            cluster_count: cluster.count,
            cluster_members: ResourceKind::ALL.into_iter().zip(cluster.kinds)
                .filter(|(_, count)| *count > 0)
                .map(|(kind, count)| ResourceMembership { kind, resource_name_zh: kind.name()[0], records: count })
                .collect(),
            quantity_scope_zh: "容量、面积和海岸长度仅属代表记录；聚合数为资源记录数",
        });
        if result.labels.len() < b.labels {
            let rect = [x + radius + 5., y - 10., 108., 22.];
            if rect[0] + rect[2] <= size[0] as f32 - 8. && rect[0] > 336.
                && !label_rects.iter().any(|other| intersects(rect, *other)) {
                let mixed = cluster.kinds.iter().filter(|&&count| count > 0).count() > 1;
                result.labels.push(Label { position: [rect[0], rect[1]],
                    text_zh: if mixed { format!("混合资源 ×{}", cluster.count) }
                        else if cluster.count > 1 { format!("{} ×{}", record.kind.name()[0], cluster.count) }
                        else { record.kind.name()[0].into() },
                    text_en: if mixed { format!("Mixed ×{}", cluster.count) }
                        else if cluster.count > 1 { format!("{} ×{}", record.kind.name()[1], cluster.count) }
                        else { record.kind.name()[1].into() }, width: rect[2] });
                label_rects.push(rect);
            }
        }
        result.markers.push(marker);
    }
    result.stats.drawn_markers = result.markers.len();
    result.stats.drawn_patches = result.patches.len();
    result.stats.thinned_clusters = total_clusters.saturating_sub(result.markers.len());
    result.stats.vertices = result.mesh.vertices.len();
    result.stats.label_vertices_upper_bound = result.labels.len() * MAX_LABEL_GLYPHS * 4;
    result
}

fn intersects(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn draw_marker(marker: &Marker, mesh: &mut Mesh) {
    let [x, y] = marker.position;
    let r = marker.radius;
    let outline = [24, 38, 42, 218];
    let color = marker.kind.color();
    let diamond = |r: f32| [[x, y-r], [x+r, y], [x, y+r], [x-r, y]];
    mesh.shape(&diamond(r + 1.5), outline);
    match marker.kind {
        ResourceKind::Forest | ResourceKind::Rubber => {
            mesh.shape(&[[x,y-r], [x+r,y+r*0.6], [x-r,y+r*0.6]], color);
            mesh.rect(x-0.8, y+r*0.4, 1.6, r*0.65, color);
        }
        ResourceKind::Fishery => {
            mesh.shape(&[[x-r,y-r*0.3], [x+r,y-r*0.3], [x+r*0.6,y+r*0.65],
                [x-r*0.6,y+r*0.65]], color);
            mesh.line([x,y-r*0.3], [x,y-r], 1.2, color);
        }
        ResourceKind::Cropland => {
            mesh.rect(x-r*0.65, y-r*0.65, r*1.3, r*1.3, color);
            mesh.line([x-r*0.55,y], [x+r*0.55,y], 1., outline);
        }
        ResourceKind::Oil => {
            mesh.shape(&[[x,y-r], [x+r*0.65,y], [x+r*0.45,y+r*0.6],
                [x-r*0.45,y+r*0.6], [x-r*0.65,y]], color);
        }
        _ => mesh.shape(&diamond(r), color),
    }
    if marker.undeveloped { mesh.shape(&diamond(r*0.4), outline); }
}

fn append(source: &Mesh, target: &mut Mesh) {
    let Some(last) = target.vertices.len().checked_add(source.vertices.len()) else { return; };
    if last > u32::MAX as usize { return; }
    let offset = target.vertices.len() as u32;
    target.vertices.extend_from_slice(&source.vertices);
    target.indices.extend(source.indices.iter().map(|index| index + offset));
}

pub fn draw(snapshot: &Snapshot, mesh: &mut Mesh) { append(&snapshot.mesh, mesh); }

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: usize, point: [f64; 2]) -> Record {
        Record { id: id.to_string(), name: "煤田".into(), kind: ResourceKind::Coal, point,
            admin: None, capacity: Some(1), available: Some(1), area: None, coast: None,
            basis: CAPACITY_BASIS, source: "test".into(), from: 1900, to: 2000, priority: 1 }
    }

    #[test]
    fn resource_lod_clusters_dense_sources_and_caps_vertices_and_labels() {
        let size = [1920, 1080];
        let mut camera = Camera::new(size);
        camera.focus([15., 48.], 10_000., size);
        let dense: Vec<_> = (0..50_000).map(|i| sample(i,
            [15. + (i % 500) as f64 * 0.025, 43. + (i / 500) as f64 * 0.06])).collect();
        let far = build(&dense, &camera, size, 1900, None, false);
        assert!(far.stats.visible_records > 10_000);
        assert!(far.stats.aggregated_records > far.stats.drawn_markers);
        assert!(far.markers.len() <= 144 && far.labels.is_empty());
        assert!(far.stats.vertices + far.stats.label_vertices_upper_bound <= MAX_VERTICES);
        camera.focus([20., 47.], 1_500., size);
        let middle = build(&dense, &camera, size, 1900, None, false);
        assert!(middle.markers.len() <= 240 && middle.labels.len() <= 12);
        assert!(middle.stats.vertices + middle.stats.label_vertices_upper_bound <= MAX_VERTICES);
        for pair in middle.markers.iter().enumerate() {
            for other in &middle.markers[..pair.0] {
                assert!((pair.1.position[0]-other.position[0]).hypot(pair.1.position[1]-other.position[1]) >= 16.);
            }
        }
        assert!(middle.mesh.indices.iter().all(|&i| (i as usize) < middle.mesh.vertices.len()));
    }

    #[test]
    fn resource_mixed_clusters_disclose_members_without_summing_quantities() {
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.focus([15., 48.], 1_500., size);
        let mut sources = [sample(1, [15., 48.]), sample(2, [15., 48.]), sample(3, [15., 48.])];
        sources[0].capacity = Some(10);
        sources[1].kind = ResourceKind::Iron;
        sources[1].capacity = Some(500);
        sources[1].area = Some(12.);
        sources[2].kind = ResourceKind::Forest;
        sources[2].capacity = Some(90);
        sources[2].area = Some(300.);

        let mixed = build(&sources, &camera, size, 1900, None, false);
        assert_eq!(mixed.markers.len(), 1);
        assert_eq!(mixed.labels[0].text_zh, "混合资源 ×3");
        assert_eq!(mixed.labels[0].text_en, "Mixed ×3");
        let hit = mixed.hit_test(mixed.markers[0].position).unwrap();
        assert_eq!(hit.kind, ResourceKind::Iron);
        assert_eq!(hit.cluster_count, 3);
        let members: Vec<_> = hit.cluster_members.iter()
            .map(|row| (row.kind, row.resource_name_zh, row.records)).collect();
        assert_eq!(members, vec![(ResourceKind::Coal, "煤炭", 1),
            (ResourceKind::Iron, "铁矿", 1), (ResourceKind::Forest, "森林", 1)]);
        assert_eq!(hit.capacity_ceiling_milli_per_day, Some(500));
        assert_eq!(hit.land_area_km2, Some(12.));
        assert!(hit.reserve_milli.is_none());
        assert!(hit.quantity_scope_zh.contains("仅属代表记录"));
        assert_eq!(mixed.stats.represented_kind_counts[ResourceKind::Iron as usize], 1);

        for source in &mut sources { source.kind = ResourceKind::Coal; }
        let homogeneous = build(&sources, &camera, size, 1900, Some(ResourceKind::Coal), false);
        assert_eq!(homogeneous.labels[0].text_zh, "煤炭 ×3");
        assert_eq!(homogeneous.hits[0].cluster_members.len(), 1);
        assert_eq!(homogeneous.hits[0].cluster_members[0].records, 3);
        assert_eq!(homogeneous.hits[0].capacity_ceiling_milli_per_day, Some(500));
        assert_eq!(homogeneous.stats.vertices, mixed.stats.vertices);
        assert!(mixed.stats.vertices + mixed.stats.label_vertices_upper_bound <= MAX_VERTICES);
    }

    #[test]
    fn resource_camera_culls_backside_bounds_and_nonfinite_inputs() {
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.focus([179., 0.], 3_000., size);
        let points = [sample(0, [179., 0.]), sample(1, [-179., 0.]),
            sample(2, [0., 0.]), sample(3, [f64::NAN, 0.]), sample(4, [179., 120.])];
        let result = build(&points, &camera, size, 1900, None, false);
        assert_eq!(result.stats.visible_records, 2);
        assert!(result.mesh.vertices.iter().all(|v| v.position.iter().all(|x| x.is_finite())));
        assert!(result.hit_test([f32::NAN, 0.]).is_none());
        assert!(result.hit_test(result.markers[0].position).is_some());
        camera.mpp = f64::NAN;
        assert_eq!(build(&points, &camera, size, 1900, None, false).stats.vertices, 0);
    }

    #[test]
    fn resource_opening_uses_all_kinds_and_does_not_invent_reserves_or_fishing_output() {
        let rows = records();
        for kind in ResourceKind::ALL { assert!(rows.iter().any(|r| r.kind == kind), "{kind:?}"); }
        let later_oil = rows.iter().find(|r| r.id == "district:7453:crude_petroleum").unwrap();
        assert_eq!(later_oil.available, Some(0));
        assert!(later_oil.capacity.unwrap() > 0);
        assert!(rows.iter().filter(|r| r.kind == ResourceKind::Fishery)
            .all(|r| r.basis == PORT_BASIS && r.capacity.is_none() && r.available.is_none()));
        assert!(rows.iter().filter(|r| r.kind == ResourceKind::Cropland).all(|r|
            r.priority == 1 || r.available.unwrap() as f64 / r.area.unwrap() >= CROPLAND_MIN_CAPACITY_DENSITY));
        for center in [[15.,48.], [118.,32.], [-85.,35.], [28.,-24.]] {
            let size = [1600, 1000];
            let mut camera = Camera::new(size);
            camera.focus(center, 5_000., size);
            let result = snapshot(&camera, size, 1900, None);
            assert!(!result.markers.is_empty());
            assert!(result.stats.vertices + result.stats.label_vertices_upper_bound <= MAX_VERTICES);
            assert!(result.hits.iter().all(|h| h.reserve_milli.is_none()));
            assert!(result.patches.iter().all(|p| p.color[3] <= 40));
            assert!(result.mesh.vertices.iter().all(|v| v.position.iter().all(|x| x.is_finite())));
        }
    }

    #[test]
    fn resource_near_city_view_keeps_models_clear_and_filter_exclusive() {
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.local_models = true;
        camera.focus([2.35,48.86], 100., size);
        let result = snapshot(&camera, size, 1900, Some(ResourceKind::Coal));
        assert!(result.patches.is_empty());
        assert!(result.markers.iter().all(|m| m.kind == ResourceKind::Coal));
        assert!(result.labels.len() <= 24 && result.stats.vertices <= MAX_VERTICES);
    }
}

/// The old directory is still reachable through the catalogue. Never let it
/// bypass survey fog by exposing an undiscovered deposit as a blue marker.
pub(crate) fn published_site(site: &wwo_map_lab::resource_geography::Resource, year: i32) -> bool {
    use wwo_map_lab::resource_geography::Category;
    site.valid_from <= year && year < site.valid_to
        && (site.resource_type.category() == Category::Renewable
            || (matches!(site.development_status, Development::Working | Development::Discovered | Development::Former)
                && site.discovered_on.is_none_or(|date| date <= year)))
}

fn tint(mut rgba: [u8; 4], weight: f32) -> [u8; 4] {
    rgba[3] = (f32::from(rgba[3]) * weight.clamp(0., 1.)).round() as u8;
    rgba
}

fn arc(map: &mut Mesh, [x,y]: [f32; 2], r: f32, fraction: f32, dashed: bool, ink: [u8;4]) {
    use std::f32::consts::TAU;
    let at = |step: f32| {
        let (sn,cs) = (TAU * step / 16.).sin_cos();
        [x + r * sn, y - r * cs]
    };
    let end = fraction.clamp(0.,1.) * 16.;
    for j in 0..16 {
        if j as f32 >= end { break; }
        if dashed && j % 2 == 1 { continue; }
        map.line(at(j as f32),at(((j+1) as f32).min(end)),1.5,ink);
    }
}

/// Screen-space wash tiles deliberately do not pretend to be administrative
/// polygons. An estimate has only its province centroid and a density band.
pub(crate) fn draw_projected(frame: &wwo_map_lab::resource_layers::map_projection::Projection, map: &mut Mesh) {
    use wwo_map_lab::resource_layers::map_projection::{Density, Symbol};
    let zoom = frame.zoom;
    for region in frame.regions.iter().take(256) {
        let [x,y] = region.at;
        let alpha = match region.density { Density::Sparse => 24, Density::Scattered => 42, Density::Dense => 65 };
        map.rect(x-22., y-22., 44.,44., tint([114,155,136,alpha], zoom.wash));
    }
    for marker in &frame.markers {
        let [x,y] = marker.at;
        let size = 9. + 12. * zoom.overview;
        if zoom.wash > 0. {
            let alpha = if marker.count > 1 { 46 } else { 26 };
            map.rect(x-size,y-size,2.*size,2.*size,tint([187,156,96,alpha],zoom.wash));
        }
    }
    for marker in &frame.markers {
        let at @ [x,y] = marker.at;
        let diamond = |r| [[x,y-r],[x+r,y],[x,y+r],[x-r,y]];
        let ink = |color| tint(color,zoom.wash);
        let cluster = marker.count > 1;
        let accent = if marker.includes_mines { [244,197,106,230] } else { [153,197,177,224] };
        if zoom.overview > 0. && !matches!(marker.symbol,Symbol::Battlefield | Symbol::Detained) {
            let radius = if cluster { 6. } else { 4. };
            map.shape(&diamond(radius+2.),tint([19,32,37,238],zoom.overview));
            map.shape(&diamond(radius),tint(accent,zoom.overview));
            if cluster { map.shape(&diamond(2.),tint([31,43,45,255],zoom.overview)); }
            if marker.includes_mines { arc(map,at,radius+5.,1.,true,tint(accent,zoom.overview)); }
            if zoom.overview >= 1. { continue; }
        }
        let mid = |color| tint(ink(color),1.-zoom.overview);
        let cross = |mesh: &mut Mesh, r, color| {
            mesh.line([x-r,y-r],[x+r,y+r],2.,color);
            mesh.line([x-r,y+r],[x+r,y-r],2.,color);
        };
        match marker.symbol {
            Symbol::Working => {
                map.shape(&diamond(7.),mid([42,35,22,230]));
                map.shape(&diamond(5.5),mid([255,209,92,255]));
            }
            Symbol::Discovered => {
                let corners = diamond(7.);
                for i in 0..4 {
                    let a = corners[i];
                    let b = corners[(i+1)%4];
                    let lerp = |t| [a[0]+(b[0]-a[0])*t,a[1]+(b[1]-a[1])*t];
                    let copper = mid([209,139,84,245]);
                    map.line(a,lerp(0.34),2.,copper);
                    map.line(lerp(0.66),b,2.,copper);
                }
            }
            Symbol::Former => cross(map,5.,mid([76,76,76,249])),
            Symbol::Suspended => {
                for x in [x-2.,x+2.] { map.line([x,y-4.],[x,y+4.],2.,mid([154,141,117,238])); }
            }
            Symbol::Detained => {
                map.shape(&diamond(9.),[72,38,30,230]);
                map.line([x,y-5.],[x,y+1.],2.5,[255,202,99,255]);
                map.rect(x-1.25,y+3.,2.5,2.5,[255,202,99,255]);
            }
            Symbol::Battlefield => {
                cross(map,4.,[165,65,48,250]);
                arc(map,at,8.,f32::from(marker.remaining_bp)/10_000.,false,[239,188,119,236]);
            }
            Symbol::Brass => {
                map.shape(&diamond(6.),tint([51,46,35,226],1.-zoom.overview));
                map.shape(&diamond(4.),tint([174,135,76,226],1.-zoom.overview));
                map.shape(&diamond(2.),tint([61,53,40,236],1.-zoom.overview));
            }
            Symbol::Site => map.shape(&diamond(4.),mid(accent)),
        }
    }
}
