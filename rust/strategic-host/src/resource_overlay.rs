//! Read-only resource geography projected by the same camera as the terrain.
//!
//! Mineral anchors and opening capacities are stable. Remaining proven reserves
//! come from the current world's mineral book, or the opening book for previews.
use std::{collections::BTreeMap, sync::OnceLock};

use serde::{Deserialize, Serialize};
use wwo_map_lab::{
    mineral_lifecycle::{self, MineralBook},
    resource_geography::{endowments, Bounds, LandGrid, ResourceType},
    resource_layers::contract::{
        MineralSiteLiveState, MineralSiteStatus, ResourceAnchor, ResourceEntry, ResourceLayerKind,
        ResourceStatus,
    },
};

use crate::{camera::{self, Camera}, overlay::Mesh, ui::Mode};

pub const MAX_VERTICES: usize = 16_384;
pub const MAX_LABEL_GLYPHS: usize = 18;
const MAX_LABEL_VERTICES: usize = 24 * MAX_LABEL_GLYPHS * 4;
/// Display selection only, never an economic production coefficient.
const CROPLAND_MIN_CAPACITY_DENSITY: f64 = 1_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceKind {
    Coal, Iron, Oil, Rubber, Cotton, Cropland, Forest, Fishery,
    Copper, Limestone, Nitrate, Phosphate, Salt, Sulfur, Gold, Silver,
}

const KIND_COUNT: usize = ResourceKind::ALL.len();

impl ResourceKind {
    pub const ALL: [Self; 16] = [Self::Coal, Self::Iron, Self::Oil, Self::Rubber,
        Self::Cotton, Self::Cropland, Self::Forest, Self::Fishery, Self::Copper,
        Self::Limestone, Self::Nitrate, Self::Phosphate, Self::Salt, Self::Sulfur,
        Self::Gold, Self::Silver];

    pub fn name(self) -> [&'static str; 2] {
        match self {
            Self::Coal => ["煤炭", "Coal"],
            Self::Iron => ["铁矿", "Iron"],
            Self::Oil => ["石油", "Oil"],
            Self::Copper => ["铜矿", "Copper ore"],
            Self::Limestone => ["石灰石", "Limestone"],
            Self::Nitrate => ["硝石", "Nitrates"],
            Self::Phosphate => ["磷矿与鸟粪肥", "Phosphate/guano"],
            Self::Salt => ["岩盐", "Rock salt"],
            Self::Sulfur => ["硫磺", "Sulfur"],
            Self::Gold => ["金矿", "Gold"],
            Self::Silver => ["银矿", "Silver"],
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
            Self::Copper => [206, 134, 82, 226],
            Self::Limestone => [194, 185, 171, 226],
            Self::Nitrate => [153, 178, 190, 226],
            Self::Phosphate => [137, 170, 155, 226],
            Self::Salt => [212, 220, 225, 226],
            Self::Sulfur => [221, 196, 94, 226],
            Self::Gold => [231, 170, 53, 226],
            Self::Silver => [168, 184, 208, 226],
            Self::Rubber => [134, 163, 139, 226],
            Self::Cotton => [202, 190, 157, 226],
            Self::Cropland => [184, 171, 111, 226],
            Self::Forest => [104, 148, 126, 226],
            Self::Fishery => [113, 165, 184, 226],
        }
    }

    fn mineral_good(self) -> Option<&'static str> {
        match self {
            Self::Coal => Some("coal"),
            Self::Iron => Some("iron_ore"),
            Self::Oil => Some("crude_petroleum"),
            Self::Copper => Some("copper_ore"),
            Self::Limestone => Some("limestone"),
            Self::Nitrate => Some("nitrates"),
            Self::Phosphate => Some("phosphate_guano"),
            Self::Salt => Some("salt"),
            Self::Sulfur => Some("sulfur"),
            Self::Gold => Some("gold"),
            Self::Silver => Some("silver"),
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
    pub visible_kind_counts: [usize; KIND_COUNT],
    pub represented_kind_counts: [usize; KIND_COUNT],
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
    pub kind_counts: [usize; KIND_COUNT],
    pub undeveloped: bool,
}

#[derive(Serialize)]
pub struct Patch {
    pub points: [[f32; 2]; 4],
    pub kind: ResourceKind,
    pub color: [u8; 4],
    pub fraction_bp: u16,
    // Shared corner samples are interpolated by the existing land-mask pipeline.
    pub colors: [[u8; 4]; 4],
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
    pub cluster_count: usize,
    pub cluster_members: Vec<ResourceMembership>,
    pub quantity_scope_zh: &'static str,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_status: Option<MineralSiteStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working_depth: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam_allowance_milli: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extraction_rate_bp: Option<u16>,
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
    // The leading land cells share this batch with unmasked coastal symbols.
    #[serde(skip)]
    pub(crate) land_indices: u32,
}

impl Snapshot {
    pub fn refresh_reserves(&mut self, minerals: &MineralBook) {
        for hit in &mut self.hits {
            hit.reserve_milli = hit.kind.mineral_good()
                .and_then(|good| minerals.get(hit.admin_id?, good))
                .map(|deposit| deposit.reserve_milli());
        }
    }

    pub fn hit_test(&self, [x, y]: [f32; 2]) -> Option<&ResourceHit> {
        if !x.is_finite() || !y.is_finite() { return None; }
        self.hits.iter().rev().find(|hit| {
            let [left, top, width, height] = hit.bounds;
            x >= left && x <= left + width && y >= top && y <= top + height
        })
    }
}

#[derive(Clone, Copy)]
struct LiveMineralMeta {
    status: MineralSiteStatus,
    reserve_milli: u64,
    working_depth: u8,
    seam_allowance_milli: u64,
    extraction_rate_bp: u16,
}

#[derive(Clone)]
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
    from: i32,
    to: i32,
    priority: u8,
    live: Option<LiveMineralMeta>,
}

type District = (u16, String, f64, f64, f64, f64, f64, f64);

#[derive(Deserialize)]
struct DistrictTable {
    districts: Vec<District>,
}

const MINERAL_BASIS: &str = "剩余已探明储量与开局日产能";
const LIVE_MINERAL_BASIS: &str = "实时矿账（按当前视角权限过滤）";
const CAPACITY_BASIS: &str = "1900 情景日产能上限；不是储量、库存或实际产量";
const CROPLAND_BASIS: &str = "命名高潜力麦区或粮食容量密度≥1000毫单位/日/平方公里；情景潜力，不是实测单产";
const PORT_BASIS: &str = "正式港口邻近沿海资源；沿海长度代理，不代表港口捕鱼量";

fn non_mineral_records() -> &'static [Record] {
    static NON_MINERALS: OnceLock<Vec<Record>> = OnceLock::new();
    NON_MINERALS.get_or_init(|| {
        let data: DistrictTable = serde_json::from_str(include_str!(
            "../../../data/world_map/historical/district_resources_1900.json"
        )).expect("embedded district resource overlay");
        let mut rows = Vec::with_capacity(data.districts.len());
        let calibrated = endowments::calibration();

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
                    basis: CAPACITY_BASIS,
                    from: 1900, to: i32::MAX,
                    priority: if profile.is_some() { 2 } else { 0 },
                    live: None,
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
                    basis: CROPLAND_BASIS,
                    from: 1900, to: i32::MAX, priority: u8::from(enhanced_wheat),
                    live: None,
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
                from: 1900, to: i32::MAX, priority: 3,
                live: None,
            });
        }
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    })
}

fn live_mineral_record(site: &MineralSiteLiveState) -> Option<Record> {
    let kind = ResourceKind::ALL.into_iter().find(|k| k.mineral_good() == Some(site.commodity_id.as_str()))?;
    let available = if !site.discovered {
        0
    } else if matches!(site.status, MineralSiteStatus::Active) {
        site.working_capacity_milli
    } else {
        0
    };
    Some(Record {
        id: site.resource_id.clone(),
        name: site.name.clone(),
        kind,
        point: site.anchor,
        admin: Some(site.admin_id.index() as u16),
        capacity: Some(site.working_capacity_milli),
        available: Some(available),
        area: None,
        coast: None,
        basis: LIVE_MINERAL_BASIS,
        from: 1900,
        to: i32::MAX,
        priority: 4,
        live: Some(LiveMineralMeta {
            status: site.status,
            reserve_milli: site.reserve_milli,
            working_depth: site.working_depth,
            seam_allowance_milli: site.seam_allowance_milli,
            extraction_rate_bp: site.extraction_rate_bp,
        }),
    })
}

fn live_records(live_minerals: &[MineralSiteLiveState]) -> Vec<Record> {
    let non_minerals = non_mineral_records();
    let mut rows = Vec::with_capacity(non_minerals.len() + live_minerals.len());
    rows.extend(live_minerals.iter().filter_map(live_mineral_record));
    rows.extend(non_minerals.iter().cloned());
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    rows
}

fn records() -> &'static [Record] {
    static RECORDS: OnceLock<Vec<Record>> = OnceLock::new();
    RECORDS.get_or_init(|| {
        let non_minerals = non_mineral_records();
        let mut rows = Vec::with_capacity(non_minerals.len() + 256);
        // Each district and commodity has one deposit, even with multiple sites.
        for (admin, good, deposit) in mineral_lifecycle::opening().iter() {
            let Some(kind) = ResourceKind::ALL.into_iter().find(|k| k.mineral_good() == Some(good))
                else { continue; };
            rows.push(Record {
                id: deposit.id().to_owned(), name: deposit.name().to_owned(), kind,
                point: deposit.anchor(), admin: Some(admin), capacity: Some(deposit.capacity_milli()),
                available: Some(deposit.opening_capacity_milli()),
                area: None, coast: None, basis: MINERAL_BASIS,
                from: 1900, to: i32::MAX, priority: 4,
                live: None,
            });
        }
        rows.extend(non_minerals.iter().cloned());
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

// Display-only mipmaps of the native 1900 LUH2 raster. Unknown cells have zero
// ink; the original data (including its distinction between zero and unknown)
// remains authoritative for selection, quantities and production.
struct CoverBand {
    span: f64,
    cols: i32,
    rows: i32,
    values: Vec<[u16; 2]>,
}

impl CoverBand {
    fn from_source(level: usize, steps: usize) -> Self {
        let cols = 1440 / steps;
        let rows = 720 / steps;
        let mut values = vec![[0; 2]; cols * rows];
        for (i, kind) in [ResourceType::AgriculturalLand, ResourceType::Forest].into_iter().enumerate() {
            let grid = LandGrid::opening(kind).expect("embedded land fractions");
            for cell in grid.in_view(Bounds::WORLD, level) {
                let index = usize::from(cell.row) / steps * cols + usize::from(cell.col) / steps;
                values[index][i] = cell.fraction_bp.unwrap_or(0);
            }
        }
        Self { span: steps as f64 * 0.25, cols: cols as i32, rows: rows as i32, values }
    }

    fn global(coarse: &Self) -> Self {
        // 12-degree overview: weight the 3x3 four-degree cells by spherical area.
        let cols = coarse.cols / 3;
        let rows = coarse.rows / 3;
        let mut values = Vec::with_capacity((cols * rows) as usize);
        for y in 0..rows {
            for x in 0..cols {
                let mut sum = [0.; 2];
                let mut area = 0.;
                for dy in 0..3 {
                    let yy = 3 * y + dy;
                    let weight = (90. - (f64::from(yy) + 0.5) * coarse.span).to_radians().cos();
                    for dx in 0..3 {
                        let v = coarse.values[(yy * coarse.cols + 3 * x + dx) as usize];
                        for i in 0..2 { sum[i] += f64::from(v[i]) * weight; }
                        area += weight;
                    }
                }
                values.push(sum.map(|s| (s / area).round() as u16));
            }
        }
        Self { span: coarse.span * 3., cols, rows, values }
    }

    fn sample(&self, ll: [f64; 2]) -> [f32; 2] {
        sample_cover(ll, self.span, self.cols, self.rows, |x, y| {
            self.values[(y * self.cols + x) as usize]
        })
    }
}

fn sample_cover(ll: [f64; 2], span: f64, cols: i32, rows: i32,
                get: impl Fn(i32, i32) -> [u16; 2]) -> [f32; 2] {
    // Cells represent areas centered half a sample in from the LUH2 boundary.
    // Interpolation uses a periodic longitude and clamped polar rows.
    let gx = (ll[0] + 180.).rem_euclid(360.) / span - 0.5;
    let gy = (90. - ll[1]) / span - 0.5;
    let (x, y) = (gx.floor() as i32, gy.floor() as i32);
    let (fx, fy) = ((gx - gx.floor()) as f32, (gy - gy.floor()) as f32);
    let mut v = [0.; 2];
    for (yy, wy) in [(y, 1.-fy), (y+1, fy)] {
        for (xx, wx) in [(x, 1.-fx), (x+1, fx)] {
            let raw = get(xx.rem_euclid(cols), yy.clamp(0, rows-1));
            for i in 0..2 { v[i] += wx * wy * f32::from(raw[i]); }
        }
    }
    v
}

struct CoverField {
    // Native 0.25-degree samples stay in LandGrid, not a second global copy.
    fine: [&'static LandGrid; 2],
    bands: [CoverBand; 3],
}

impl CoverField {
    fn opening() -> &'static Self {
        static FIELD: OnceLock<CoverField> = OnceLock::new();
        FIELD.get_or_init(|| {
            let one = CoverBand::from_source(1, 4);
            let four = CoverBand::from_source(2, 16);
            let twelve = CoverBand::global(&four);
            Self { fine: [ResourceType::AgriculturalLand, ResourceType::Forest]
                .map(|kind| LandGrid::opening(kind).expect("embedded land fractions")),
                bands: [one, four, twelve] }
        })
    }

    fn sample(&self, ll: [f64; 2], footprint_deg: f64) -> [f32; 2] {
        let spans = [0.25, 1., 4., 12.];
        let lookup = |level: usize| -> [f32; 2] {
            if level > 0 { return self.bands[level - 1].sample(ll); }
            sample_cover(ll, 0.25, 1440, 720, |x,y| {
                let center = [f64::from(x) * 0.25 - 179.875, 89.875 - f64::from(y) * 0.25];
                self.fine.map(|g| g.at(center).and_then(|c| c.fraction_bp).unwrap_or(0))
            })
        };
        if footprint_deg <= spans[0] { return lookup(0); }
        for level in 0..3 {
            if footprint_deg < spans[level+1] {
                let t = camera::smooth(spans[level], spans[level+1], footprint_deg) as f32;
                let (a,b) = (lookup(level), lookup(level+1));
                return std::array::from_fn(|i| a[i] + t * (b[i] - a[i]));
            }
        }
        lookup(3)
    }
}

fn cover_ink(v: [f32; 2], fade: f32) -> [u8; 4] {
    let total = v[0] + v[1];
    let forest = if total > 0. { v[1] / total } else { 0.5 };
    let crop = ResourceKind::Cropland.color();
    let wood = ResourceKind::Forest.color();
    let mut color = [0; 4];
    for i in 0..3 {
        color[i] = (f32::from(crop[i]) + forest * (f32::from(wood[i])-f32::from(crop[i]))).round() as u8;
    }
    color[3] = (40. * (total / 10_000.).clamp(0., 1.).sqrt() * fade).round() as u8;
    color
}

fn land_patches(camera: &Camera, size: [u32; 2], filter: Option<ResourceKind>, b: Budget) -> Vec<Patch> {
    if camera.mpp <= camera::CITY_INK_MPP
        || !matches!(filter, None | Some(ResourceKind::Forest | ResourceKind::Cropland)) {
        return Vec::new();
    }
    let fade = camera::smooth(camera::CITY_INK_MPP, 1_250., camera.mpp) as f32;
    let center = camera.projection(size).1;
    let pitch = camera.pitch().cos();
    let limb = camera::EARTH / camera.mpp
        * (1. + camera.blend() * (std::f64::consts::FRAC_PI_2 - 1.));
    let (left, right) = ((center[0]-limb).max(0.), (center[0]+limb).min(f64::from(size[0])));
    let (top, bottom) = ((center[1]-limb*pitch).max(0.), (center[1]+limb*pitch).min(f64::from(size[1])));
    if left >= right || top >= bottom { return Vec::new(); }

    // A fixed screen tessellation only interpolates RGBA. The *field*, all four
    // source bands and their coordinates live on the globe. The patch budget
    // reduces sampling resolution uniformly, never drops individual land cells
    // or shifts a row-major stride when the visible record count changes.
    let count = b.patches.min(640);
    let aspect = f64::from(size[0]) / f64::from(size[1]);
    let nx = ((count as f64 * aspect).sqrt().round() as usize).clamp(1, count);
    let ny = (count / nx).max(1);
    let dx = (right - left) / nx as f64;
    let dy = (bottom - top) / ny as f64;
    let footprint = ((dx.max(dy/pitch) * camera.mpp) / camera::EARTH).to_degrees();
    let field = CoverField::opening();
    let mut samples = Vec::with_capacity((nx+1)*(ny+1));
    for row in 0..=ny {
        for col in 0..=nx {
            let p = [left + col as f64 * dx, top + row as f64 * dy];
            let x = p[0] - center[0];
            let y = p[1] - center[1];
            let r = x.hypot(y/pitch) / limb;
            // For triangles straddling the rim, extend the limb value outwards.
            // The shared GPU land-cell pass clips the exact globe and coastline.
            let k = (1. - 1e-9) / r.max(1. - 1e-9);
            let sample = [center[0]+x*k, center[1]+y*k];
            let mut v = camera.vector(sample, size).map(|n| {
                let radial = (1. - r.min(1.).powi(2)).sqrt().max(0.25);
                field.sample(camera::geographic(n), footprint / radial)
            }).unwrap_or([0.; 2]);
            if filter == Some(ResourceKind::Cropland) { v[1] = 0.; }
            if filter == Some(ResourceKind::Forest) { v[0] = 0.; }
            samples.push((p.map(|s| s as f32), v, cover_ink(v, fade)));
        }
    }
    let mut patches = Vec::with_capacity(nx*ny);
    for row in 0..ny {
        for col in 0..nx {
            let p = row*(nx+1)+col;
            let nodes = [p,p+1,p+nx+2,p+nx+1].map(|i| samples[i]);
            let colors = nodes.map(|n| n.2);
            if colors.iter().all(|c| c[3] == 0) { continue; }
            let avg: [f32; 2] = std::array::from_fn(|i| nodes.iter().map(|n| n.1[i]).sum::<f32>()*0.25);
            let (kind, amount) = if avg[0] >= avg[1] { (ResourceKind::Cropland,avg[0]) }
                                 else { (ResourceKind::Forest,avg[1]) };
            patches.push(Patch { points: nodes.map(|n| n.0), kind, color: cover_ink(avg, fade),
                fraction_bp: amount.round().clamp(0., 10_000.) as u16, colors });
        }
    }
    patches
}

struct Cluster<'a> {
    record: &'a Record,
    position: [f32; 2],
    count: usize,
    kinds: [usize; KIND_COUNT],
}

fn stronger(a: &Record, b: &Record) -> bool {
    (a.priority, a.capacity.unwrap_or(0), std::cmp::Reverse(&a.id))
        > (b.priority, b.capacity.unwrap_or(0), std::cmp::Reverse(&b.id))
}

/// Standalone previews read the opening book. The UI reuses the projection
/// and refreshes visible quantities from the active world on each draw.
pub fn snapshot(camera: &Camera, size: [u32; 2], year: i32, filter: Option<ResourceKind>) -> Snapshot {
    build(records(), camera, size, year, filter, true)
}

/// Live-world projection backed exclusively by `ViewerScope`-filtered mineral
/// states and layer entries. Undiscovered deposits absent from `live_minerals`
/// are never rendered.
pub fn snapshot_live(
    camera: &Camera,
    size: [u32; 2],
    year: i32,
    filter: Option<ResourceKind>,
    live_minerals: &[MineralSiteLiveState],
    layer_entries: &[ResourceEntry],
) -> Snapshot {
    let source = live_records(live_minerals);
    let mut result = build(&source, camera, size, year, filter, true);
    if filter.is_none() && camera.mpp < camera::CITY_INK_MPP {
        append_layer_badges(
            &mut result.mesh,
            camera,
            size,
            Mode::Geographic,
            layer_entries,
            MAX_VERTICES.saturating_sub(MAX_LABEL_VERTICES),
        );
        result.stats.vertices = result.mesh.vertices.len();
    }
    result
}

// A sparse layer for the main map. The detailed resource panel alone needs
// land cells, hover records, source strings and labels.
pub fn overview(camera: &Camera, size: [u32; 2], year: i32, mode: Mode) -> Mesh {
    overview_from(records(), camera, size, year, mode, &[])
}

/// Live-world main-map overlay driven by `ViewerScope`-filtered mineral states
/// and sparse close-up salvage/hoard badges (`mpp < 900`).
pub fn overview_live(
    camera: &Camera,
    size: [u32; 2],
    year: i32,
    mode: Mode,
    live_minerals: &[MineralSiteLiveState],
    layer_entries: &[ResourceEntry],
) -> Mesh {
    if mode == Mode::Military {
        let mut mesh = Mesh::default();
        if camera.mpp < camera::CITY_INK_MPP {
            append_layer_badges(&mut mesh, camera, size, mode, layer_entries, MAX_VERTICES);
        }
        return mesh;
    }
    let source = live_records(live_minerals);
    overview_from(&source, camera, size, year, mode, layer_entries)
}

fn overview_from(
    source: &[Record],
    camera: &Camera,
    size: [u32; 2],
    year: i32,
    mode: Mode,
    layer_entries: &[ResourceEntry],
) -> Mesh {
    let mut mesh = Mesh::default();
    let (spacing, radius, limit, alpha) = match mode {
        Mode::Geographic => (42., 3.8, 96, 1. - camera::smooth(900., 2200., camera.mpp)),
        Mode::Political => (64., 3.1, 48, 0.68 * (1. - camera::smooth(1400., 3800., camera.mpp))),
        Mode::Economic => (26., 4.8, 192, 1. - camera::smooth(3800., 8000., camera.mpp)),
        Mode::Military => return mesh,
    };
    if alpha > 0. {
        let mut points: Vec<_> = source.iter().map(|r| (r, camera::frame(r.point)[2])).collect();
        points.sort_by_key(|(r, _)| std::cmp::Reverse((r.priority, r.capacity)));
        let projection = camera.point_projection(size);
        let mut drawn: Vec<[f32; 2]> = Vec::with_capacity(limit);
        for (record, vector) in points {
            if year < record.from || year >= record.to { continue; }
            let mineral = matches!(record.kind, ResourceKind::Coal | ResourceKind::Iron | ResourceKind::Oil);
            let undeveloped = match record.live {
                Some(meta) => meta.status == MineralSiteStatus::Undeveloped,
                None => record.available == Some(0),
            };
            match mode {
                Mode::Geographic if record.kind == ResourceKind::Fishery => continue,
                Mode::Political if record.priority < 2 || record.available == Some(0) => continue,
                Mode::Economic if !mineral => continue,
                _ => {}
            }
            let Some(point) = projection.project(vector) else { continue; };
            let [x, y] = point.map(|v| v as f32);
            if x < 8. || x > size[0] as f32 - 8. || y < 64. || y > size[1] as f32 - 61. { continue; }
            if drawn.iter().any(|p| (p[0] - x).abs() < spacing && (p[1] - y).abs() < spacing) { continue; }
            // This non-interactive overview badge can obscure the entire
            // mine. Leave the anchor and thinning grid at the deposit,
            // not at the dry-ground correction of a nearby miniature.
            let mut badge_y=y;
            if mineral && matches!(mode, Mode::Geographic | Mode::Political) && camera.mpp<125. {
                let near=1.-camera::smooth(96.,125.,camera.mpp) as f32;
                let gap=(9.*25.5/camera.mpp.max(25.5)) as f32;
                badge_y-=(gap+radius+7.)*near;
                badge_y=badge_y.max(64.);
                if (badge_y-y).abs()>gap+radius+1. {
                    let end=[x,y-gap];
                    mesh.line([x,badge_y],end,2.2,[29,38,39,196]);
                    mesh.line([x,badge_y],end,1.,[229,207,160,231]);
                }
            }
            draw_marker(&mut mesh, [x, badge_y], radius, record.kind, undeveloped, record.live.map(|m| m.status));
            drawn.push([x, y]);
            if drawn.len() >= limit { break; }
        }
        for vertex in &mut mesh.vertices {
            vertex.color[3] = (f64::from(vertex.color[3]) * alpha).round() as u8;
        }
    }
    if camera.mpp < camera::CITY_INK_MPP && !layer_entries.is_empty() {
        append_layer_badges(&mut mesh, camera, size, mode, layer_entries, MAX_VERTICES);
    }
    mesh
}

fn build(source: &[Record], camera: &Camera, size: [u32; 2], year: i32,
    filter: Option<ResourceKind>, patches: bool) -> Snapshot {
    let b = budget(camera.mpp);
    let mut result = Snapshot {
        markers: Vec::new(), patches: Vec::new(), labels: Vec::new(), hits: Vec::new(),
        stats: Stats { lod: b.lod, marker_budget: b.markers, label_budget: b.labels,
            vertex_budget: b.vertices, source_records: 0, visible_records: 0,
            visible_kind_counts: [0; KIND_COUNT], represented_kind_counts: [0; KIND_COUNT],
            aggregated_records: 0, thinned_clusters: 0, drawn_markers: 0, drawn_patches: 0,
            vertices: 0, label_vertices_upper_bound: 0 }, mesh: Mesh::default(), land_indices: 0,
    };
    if size[0] < 16 || size[1] < 125 || !camera.mpp.is_finite() || camera.mpp <= 0.
        || !camera.axes.iter().flatten().all(|v| v.is_finite()) { return result; }
    if patches { result.patches = land_patches(camera, size, filter, b); }
    for patch in &result.patches {
        let start = result.mesh.vertices.len();
        result.mesh.shape(&patch.points, patch.color);
        for (vertex, color) in result.mesh.vertices[start..].iter_mut().zip(patch.colors) {
            vertex.color = color;
        }
    }
    result.land_indices = result.mesh.indices.len() as u32;
    let mut occupied: BTreeMap<(i32, i32), Cluster<'_>> = BTreeMap::new();
    for record in source {
        if filter.is_some_and(|kind| record.kind != kind) || year < record.from || year >= record.to { continue; }
        result.stats.source_records += 1;
        let Some(position) = visible_point(camera, size, record.point) else { continue; };
        result.stats.visible_records += 1;
        result.stats.visible_kind_counts[record.kind as usize] += 1;
        let key = ((position[0] / b.cell_px).floor() as i32, (position[1] / b.cell_px).floor() as i32);
        let cluster = occupied.entry(key).or_insert(Cluster { record, position, count: 0, kinds: [0; KIND_COUNT] });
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
        let undeveloped = match record.live {
            Some(meta) => meta.status == MineralSiteStatus::Undeveloped,
            None => record.available == Some(0),
        };
        let live_status = record.live.map(|meta| meta.status);
        let marker = Marker { position: cluster.position, lon_lat: record.point, kind: record.kind,
            radius, cluster_count: cluster.count, kind_counts: cluster.kinds, undeveloped };
        let mut symbol = Mesh::default();
        draw_marker(&mut symbol, marker.position, marker.radius, marker.kind, marker.undeveloped, live_status);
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
            reserve_milli: match record.live {
                Some(meta) => Some(meta.reserve_milli),
                None => record.kind.mineral_good()
                    .and_then(|good| mineral_lifecycle::opening().get(record.admin?, good))
                    .map(|deposit| deposit.reserve_milli()),
            },
            capacity_ceiling_milli_per_day: record.capacity,
            available_1900_milli_per_day: record.available, land_area_km2: record.area,
            coastal_km: record.coast, basis_zh: record.basis,
            cluster_count: cluster.count,
            cluster_members: ResourceKind::ALL.into_iter().zip(cluster.kinds)
                .filter(|(_, count)| *count > 0)
                .map(|(kind, count)| ResourceMembership { kind, resource_name_zh: kind.name()[0], records: count })
                .collect(),
            quantity_scope_zh: "储量、产能、面积和海岸长度仅属代表记录；聚合数为资源记录数",
            live_status,
            working_depth: record.live.map(|meta| meta.working_depth),
            seam_allowance_milli: record.live.map(|meta| meta.seam_allowance_milli),
            extraction_rate_bp: record.live.map(|meta| meta.extraction_rate_bp),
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

fn draw_marker(mesh: &mut Mesh, [x,y]: [f32;2], r: f32, kind: ResourceKind, undeveloped: bool,
    live_status: Option<MineralSiteStatus>) {
    let outline = [24, 38, 42, 218];
    let color = match live_status {
        Some(MineralSiteStatus::Depleted) => [72, 76, 80, 220],
        Some(MineralSiteStatus::Halted { .. }) => {
            let [cr, cg, cb, ca] = kind.color();
            [(u16::from(cr) * 55 / 100) as u8, (u16::from(cg) * 55 / 100) as u8,
             (u16::from(cb) * 55 / 100) as u8, ca]
        }
        _ => kind.color(),
    };
    let diamond = |r: f32| [[x, y-r], [x+r, y], [x, y+r], [x-r, y]];
    // The overview has smaller, count-limited marks. Snapshot markers start
    // above 4 px and must keep the original eight vertices before status ink.
    let crystal = kind==ResourceKind::Salt && r<4.;
    let face = |s:f32| match kind {
        ResourceKind::Salt => [[x-s*0.8,y-s*0.8],[x+s*0.8,y-s*0.8],[x+s*0.8,y+s*0.8],[x-s*0.8,y+s*0.8]],
        ResourceKind::Limestone => [[x-s*0.6,y-s*0.7],[x+s*0.6,y-s*0.7],[x+s,y+s*0.7],[x-s,y+s*0.7]],
        ResourceKind::Phosphate => [[x-s*0.55,y-s*0.8],[x+s,y-s*0.8],[x+s*0.55,y+s*0.8],[x-s,y+s*0.8]],
        ResourceKind::Nitrate => [[x,y-s],[x+s*0.64,y],[x,y+s],[x-s*0.64,y]],
        ResourceKind::Sulfur => [[x,y-s],[x+s,y+s*0.66],[x,y+s*0.9],[x-s,y+s*0.66]],
        _ => diamond(s),
    };
    let cube = |s:f32| [[x,y-s],[x+s*0.86,y-s*0.5],[x+s*0.86,y+s*0.5],
        [x,y+s],[x-s*0.86,y+s*0.5],[x-s*0.86,y-s*0.5]];
    let metal=matches!(kind,ResourceKind::Coal|ResourceKind::Iron|ResourceKind::Copper|ResourceKind::Gold|ResourceKind::Silver);
    if metal {
        mesh.shape(&octagon([x,y],r+1.8),outline);
        mesh.shape(&octagon([x,y],r+0.8),[224,206,158,245]);
    } else if crystal {
        mesh.shape(&cube(r+1.6),outline);
    } else {
        mesh.shape(&face(r+1.6),outline);
    }
    match kind {
        ResourceKind::Coal => {
            mesh.shape(&octagon([x,y],r),color);
            mesh.shape(&[[x-r,y],[x-r*0.3,y-r],[x+r*0.4,y-r],[x+r*0.18,y-r*0.28]], [195,211,215,146]);
            mesh.shape(&[[x-r*0.5,y+r*0.3],[x+r,y-r*0.3],[x+r*0.4,y+r]],outline);
        }
        ResourceKind::Iron|ResourceKind::Copper|ResourceKind::Gold|ResourceKind::Silver => {
            mesh.shape(&octagon([x,y],r),outline);
            mesh.shape(&[[x-r,y+r*0.53],[x-r*0.57,y-r*0.58],[x+r*0.57,y-r*0.58],[x+r,y+r*0.53]],color);
            mesh.line([x-r*0.54,y-r*0.48],[x+r*0.54,y-r*0.48],1.2,[255,233,185,242]);
            mesh.line([x+r*0.42,y-r*0.42],[x+r*0.18,y+r*0.5],1.2,[37,33,35,162]);
        }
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
        ResourceKind::Salt => {
            let [red,green,blue,a]=color;
            let dark=[red/2,green/2,blue/2,a];
            let light=[red.saturating_add(red/6),green.saturating_add(green/6),blue.saturating_add(blue/6),a];
            if crystal {
                let [north,ne,se,south,sw,nw]=cube(r);
                let joint=[x,y];
                mesh.shape(&[north,ne,joint,nw],light);
                mesh.shape(&[nw,joint,south,sw],color);
                mesh.shape(&[joint,ne,se,south],dark);
            } else {
                // Shade opposite corners across the quad's diagonal.
                let start=mesh.vertices.len();
                mesh.shape(&face(r),color);
                mesh.vertices[start+1].color=light;
                mesh.vertices[start+3].color=dark;
            }
        }
        _ => mesh.shape(&face(r), color),
    }
    if undeveloped { mesh.shape(&diamond(r*0.4), outline); }
    if matches!(live_status, Some(MineralSiteStatus::Halted { .. })) {
        let ax = x + r * 0.55;
        let ay = y - r * 0.55;
        mesh.shape(&[[ax, ay - 2.3], [ax + 2.3, ay], [ax, ay + 2.3], [ax - 2.3, ay]], [198, 56, 48, 255]);
    } else if matches!(live_status, Some(MineralSiteStatus::Depleted)) {
        mesh.line([x - r * 0.45, y - r * 0.45], [x + r * 0.45, y + r * 0.45], 1.1, [160, 166, 170, 235]);
        mesh.line([x - r * 0.45, y + r * 0.45], [x + r * 0.45, y - r * 0.45], 1.1, [160, 166, 170, 235]);
    }
}

fn entry_coord(entry: &ResourceEntry) -> Option<[f64; 2]> {
    match &entry.anchor {
        ResourceAnchor::GeoCoord(pt) => Some(*pt),
        ResourceAnchor::Cell25(cell) | ResourceAnchor::Cell5(cell) => Some(cell.center_lon_lat()),
        _ => None,
    }
}

fn octagon([x, y]: [f32; 2], r: f32) -> [[f32; 2]; 8] {
    let k = r * 0.42;
    [
        [x - k, y - r], [x + k, y - r],
        [x + r, y - k], [x + r, y + k],
        [x + k, y + r], [x - k, y + r],
        [x - r, y + k], [x - r, y - k],
    ]
}

fn draw_entry_badge(mesh: &mut Mesh, pos: [f32; 2], r: f32, entry: &ResourceEntry) {
    let outline = [24, 38, 42, 228];
    match entry.kind {
        ResourceLayerKind::UnclearedBattlefield => {
            let fill = match entry.status {
                ResourceStatus::Locked => [156, 70, 62, 235],
                ResourceStatus::Clearing => [216, 178, 86, 235],
                _ => [206, 152, 86, 235],
            };
            mesh.shape(&octagon(pos, r + 1.5), outline);
            mesh.shape(&octagon(pos, r), fill);
            if entry.status == ResourceStatus::Locked {
                let [x, y] = pos;
                mesh.shape(&[[x, y - 2.0], [x + 2.0, y], [x, y + 2.0], [x - 2.0, y]], [238, 220, 210, 255]);
            }
        }
        ResourceLayerKind::PrivateHoards | ResourceLayerKind::LostTreasureAndWreck => {
            mesh.shape(&octagon(pos, r + 1.5), [210, 166, 94, 240]);
            mesh.shape(&octagon(pos, r * 0.72), [20, 26, 30, 240]);
            let [x, y] = pos;
            mesh.shape(&[[x, y - 2.0], [x + 2.0, y], [x, y + 2.0], [x - 2.0, y]], [210, 166, 94, 240]);
        }
        _ => {}
    }
}

fn append_layer_badges(
    mesh: &mut Mesh,
    camera: &Camera,
    size: [u32; 2],
    mode: Mode,
    entries: &[ResourceEntry],
    vertex_budget: usize,
) {
    for entry in entries {
        let allowed = match (mode, entry.kind) {
            (Mode::Military, ResourceLayerKind::UnclearedBattlefield) => true,
            (
                Mode::Geographic,
                ResourceLayerKind::UnclearedBattlefield
                | ResourceLayerKind::PrivateHoards
                | ResourceLayerKind::LostTreasureAndWreck,
            ) => true,
            _ => false,
        };
        if !allowed { continue; }
        let Some(coord) = entry_coord(entry) else { continue; };
        let Some(pos) = visible_point(camera, size, coord) else { continue; };
        let mut badge = Mesh::default();
        draw_entry_badge(&mut badge, pos, 5.2, entry);
        if mesh.vertices.len() + badge.vertices.len() > vertex_budget { break; }
        append(&badge, mesh);
    }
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
            basis: MINERAL_BASIS, from: 1900, to: 2000, priority: 1, live: None }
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

        // Hold the representative glyph constant: coal and iron legitimately
        // use different vertex counts regardless of cluster membership.
        for source in &mut sources { source.kind = ResourceKind::Iron; }
        let homogeneous = build(&sources, &camera, size, 1900, Some(ResourceKind::Iron), false);
        assert_eq!(homogeneous.labels[0].text_zh, "铁矿 ×3");
        assert_eq!(homogeneous.hits[0].kind, hit.kind);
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
    fn resource_opening_uses_book_reserves_and_does_not_invent_fishing_output() {
        let rows = records();
        let opening = mineral_lifecycle::opening();
        for kind in ResourceKind::ALL {
            let row = rows.iter().find(|r| r.kind == kind).unwrap_or_else(|| panic!("{kind:?}"));
            let Some(good) = kind.mineral_good() else { continue; };
            let deposit = opening.get(row.admin.unwrap(), good).unwrap();
            let size = [1280, 720];
            let mut camera = Camera::new(size);
            camera.focus(deposit.anchor(), 100., size);
            let result = snapshot(&camera, size, 1900, Some(kind));
            let hit = result.hits.iter().find(|h| h.resource_id == deposit.id()).unwrap();
            assert_eq!(hit.reserve_milli, Some(deposit.reserve_milli()));
            assert_eq!(hit.capacity_ceiling_milli_per_day, Some(deposit.capacity_milli()));
            assert_eq!(hit.available_1900_milli_per_day, Some(deposit.opening_capacity_milli()));
        }
        assert!(rows.iter().any(|r| r.kind == ResourceKind::Oil && r.available == Some(0)
            && r.capacity.is_some_and(|cap| cap > 0)));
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
            for hit in &result.hits {
                let expected = hit.kind.mineral_good().map(|good|
                    opening.get(hit.admin_id.unwrap(), good).unwrap().reserve_milli());
                assert_eq!(hit.reserve_milli, expected);
            }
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

    #[test]
    fn live_snapshot_gates_undiscovered_minerals_and_draws_closeup_badges() {
        use wwo_map_lab::administrative::AdminId;
        use wwo_map_lab::resource_layers::contract::{
            AccessRequirement, ResourceSummary, ResourceVisibility,
        };
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        let focus = [10.0, 50.0];
        camera.focus(focus, 150., size);
        assert!(camera.mpp < camera::CITY_INK_MPP);

        let admin = AdminId::from_pixel(100).unwrap();
        let active_site = MineralSiteLiveState {
            resource_id: "live:coal:100".into(),
            name: "测试煤矿".into(),
            admin_id: admin,
            commodity_id: "coal".into(),
            anchor: focus,
            status: MineralSiteStatus::Halted {
                reason: wwo_map_lab::resource_layers::contract::MineralHaltReason::Strike,
            },
            discovered: true,
            deep_surveyed: false,
            shallow_remaining_milli: 50_000,
            deep_remaining_milli: 0,
            reserve_milli: 50_000,
            unproven_milli: 0,
            extracted_milli: 1_000,
            working_capacity_milli: 100,
            daily_limit_milli: 0,
            last_extracted_milli: 0,
            last_extraction_day: None,
            extraction_rate_bp: 0,
            hours_factor: 1.0,
            working_depth: 1,
            seam_allowance_milli: 0,
            extraction_today_milli: Some(0),
        };
        let coal_snap = snapshot_live(&camera, size, 1900, Some(ResourceKind::Coal), &[active_site], &[]);
        // Only the single scoped mineral appears — no opening-book coal deposits leak.
        assert_eq!(coal_snap.hits.len(), 1);
        assert_eq!(coal_snap.hits[0].resource_id, "live:coal:100");
        assert_eq!(coal_snap.hits[0].working_depth, Some(1));
        assert!(matches!(coal_snap.hits[0].live_status, Some(MineralSiteStatus::Halted { .. })));
        assert!(coal_snap.patches.is_empty());

        let salvage = ResourceEntry {
            id: "battlefield:test".into(),
            anchor: ResourceAnchor::GeoCoord([10.02, 50.02]),
            kind: ResourceLayerKind::UnclearedBattlefield,
            stacks: Vec::new(),
            status: ResourceStatus::Recoverable,
            decay: None,
            visibility: ResourceVisibility::Public,
            access: AccessRequirement::None,
            regional_admin: None,
            observed_minute: None,
            hover: ResourceSummary { title: "未打扫战场".into(), detail: None },
        };
        let hoard = ResourceEntry {
            id: "hoard:test".into(),
            anchor: ResourceAnchor::GeoCoord([9.98, 49.98]),
            kind: ResourceLayerKind::PrivateHoards,
            stacks: Vec::new(),
            status: ResourceStatus::Locked,
            decay: None,
            visibility: ResourceVisibility::SecretIntel,
            access: AccessRequirement::Intel("hoard:1:dossier:1".into()),
            regional_admin: None,
            observed_minute: Some(0),
            hover: ResourceSummary { title: "私密窖藏".into(), detail: None },
        };
        let mil_empty = overview_live(&camera, size, 1900, Mode::Military, &[], &[]);
        let mil_salvage = overview_live(&camera, size, 1900, Mode::Military, &[], &[salvage.clone(), hoard.clone()]);
        assert_eq!(mil_empty.vertices.len(), 0);
        // Military mode renders battlefield salvage only, never private hoards.
        let geo_both = overview_live(&camera, size, 1900, Mode::Geographic, &[], &[salvage, hoard]);
        assert!(mil_salvage.vertices.len() > 0);
        assert!(geo_both.vertices.len() > mil_salvage.vertices.len());
    }
}
