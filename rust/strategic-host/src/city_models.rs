use crate::{camera::{self, Camera}, city_kit, landmarks::{FootprintModel, Landmarks, ModelBounds, ModelKey, ModelMesh, ModelPose, ModelVertex, VisibleModel}, HostEvent};
use crate::{city_plan::{BuildingId, CivilianApproach, FacilitySelection, PageRow, Plan, PlanDraw, PlanPage, PlanSource, Plans, RoadReference}, overlay::Mesh};
use crate::terrain::{ElevationSampler, SharedElevation};
use glam::{Vec3, Vec4};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    f64::consts::FRAC_PI_2,
    fs::File,
    io::{self, BufReader, Read},
    ops::Range,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering}, Arc},
    time::{Duration, Instant},
};
use winit::event_loop::EventLoopProxy;

const COVERAGE_MPP: f64 = 24.;
const MAX_MPP: f64 = 155.;
const DETAIL_MPP: f64 = 3.1;
pub(crate) const MAX_RESIDENT: usize = 192;
pub(crate) const MODULES: usize = city_kit::ROLES.len();
const MAX_PENDING: usize = 6;
const RECORD: usize = 18;
const MAX_BUILDINGS: usize = 12000;
pub(crate) const CPU_PAGE_BUDGET: usize = (1024 - 32) * 1024 * 1024 - crate::city_plan::CPU_PLAN_BUDGET;
pub(crate) const PAGE_RETENTION: Duration = Duration::from_secs(2);
const TILE_APRON_METRES: f64 = 250.;
const METRES_PER_DEGREE:f64=camera::EARTH*std::f64::consts::PI/180.;
const BLOCK_METRES:f64=96.;
pub(crate) const MAX_INSTANCE_RUNS: usize = 12;

#[derive(Clone, Copy)]
pub(crate) struct CityFringe {
    center: [f64; 2],
    longitude_scale: f64,
    radius: f64,
}

impl CityFringe {
    pub(crate) fn from_bounds([west, south, east, north]: [f64; 4]) -> Option<Self> {
        let span = (east - west).rem_euclid(360.);
        let lat = (south + north) * 0.5;
        let longitude_scale = lat.to_radians().cos();
        let radius = (span * longitude_scale).min(north - south) * 0.5;
        (radius > 0. && span < 180.).then_some(Self {
            center: [west + span * 0.5, lat], longitude_scale, radius,
        })
    }

    pub(crate) fn coverage(self, [lon, lat]: [f64; 2]) -> f64 {
        let delta = (lon - self.center[0] + 180.).rem_euclid(360.) - 180.;
        let east = delta * self.longitude_scale / self.radius;
        let north = (lat - self.center[1]) / self.radius;
        // One continuous field per settlement, including across city pages.
        let noise_at = |x: i64, y: i64| {
            let key = (x as u32).wrapping_mul(0x9e37_79b9) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
            let key = (key ^ (key >> 16)).wrapping_mul(0x7feb_352d);
            f64::from(key ^ (key >> 15)) / f64::from(u32::MAX)
        };
        let x = east * 4. + 3.7;
        let y = north * 4. + 8.3;
        let ix = x.floor() as i64;
        let iy = y.floor() as i64;
        let u = camera::smooth(0., 1., x - ix as f64);
        let v = camera::smooth(0., 1., y - iy as f64);
        let a = noise_at(ix, iy) * (1. - u) + noise_at(ix + 1, iy) * u;
        let b = noise_at(ix, iy + 1) * (1. - u) + noise_at(ix + 1, iy + 1) * u;
        let contour = east.hypot(north) + 0.20 * (a * (1. - v) + b * v);
        1. - camera::smooth(0.45, 0.98, contour)
    }
}

#[derive(Deserialize)]
struct Header {
    version: String,
    cities: Vec<City>,
}

#[derive(Deserialize)]
struct City {
    id: Option<String>,
    plan: Option<String>,
    plan_bounds: Option<[f64; 4]>,
    #[serde(default)]
    replaces_survey_ink: bool,
    name: String,
    source: String,
    attribution: String,
    kit: Option<String>,
    tiles: Vec<Tile>,
}

#[derive(Clone, Deserialize)]
struct Tile {
    file: String,
    bounds: [f64; 4],
    buildings: usize,
    #[serde(default)]
    regional_coverage: bool,
    #[serde(skip)]
    kit: Option<usize>,
    #[serde(skip)]
    reservation: usize,
    #[serde(skip)]
    referenced: bool,
    #[serde(skip)]
    fringe: Option<CityFringe>,
}

impl Tile {
    fn anchor(&self)->[f64;2] {
        let [w,s,e,n]=self.bounds;
        [(w+e)*0.5,(s+n)*0.5]
    }

    fn load(&self, root: &Path, elevation: Option<&SharedElevation>, cancelled: &AtomicBool,
        memory: Option<&CityLoadMemory>) -> io::Result<CityPage>
    {
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                Err(io::Error::new(io::ErrorKind::Interrupted, "City page no longer requested"))
            } else {
                Ok(())
            }
        };
        check()?;
        let rows = read_tile(File::open(root.join(&self.file))?, self.buildings, self.kit, memory)?;
        check()?;
        CityPage::pack(rows, self, elevation, check, memory)
    }
}

fn view_margin_metres(bounds: [f64; 4], apron: f64) -> f64 {
    let [west, south, east, north] = bounds;
    let longitude = (east - west) * ((south + north) * 0.5).to_radians().cos();
    let latitude = north - south;
    longitude.hypot(latitude) * 56_000. + apron
}

pub(crate) fn distance_to_view(bounds:[f64;4],camera:&Camera,[width,height]:[u32;2],apron:f64)->Option<f64> {
    let [west, south, east, north] = bounds;
    let center = [(west + east) * 0.5, (south + north) * 0.5];
    let projected = camera.project(center, [width, height])?;
    let margin = view_margin_metres(bounds, apron) / camera.mpp;
    distance_in_view(projected, [f64::from(width), f64::from(height)], margin)
}

fn distance_in_view([x, y]: [f64; 2], [width, height]: [f64; 2], margin: f64) -> Option<f64> {
    (x >= -margin && x <= width + margin && y >= -margin && y <= height + margin)
        .then(|| (x - width * 0.5).hypot(y - height * 0.5))
}

struct TileCandidate {
    index: usize,
    direction: camera::V3,
    margin_metres: f64,
}

type TileCells = HashMap<(i32, i32), Vec<TileCandidate>>;

struct TileIndex {
    cells_by_margin: BTreeMap<u32, TileCells>,
}

fn wrap_longitude_cell(cell: i32) -> i32 {
    (cell + 180).rem_euclid(360) - 180
}

impl TileIndex {
    fn new(tiles: &[Tile]) -> Self {
        let mut cells_by_margin = BTreeMap::<u32, TileCells>::new();
        for (index, tile) in tiles.iter().enumerate() {
            let anchor = tile.anchor();
            let [longitude, latitude] = anchor.map(|degrees| degrees.floor() as i32);
            let cell = (wrap_longitude_cell(longitude), latitude);
            // Keep wide pages from inflating the search for ordinary one-kilometre pages.
            let margin_metres = view_margin_metres(tile.bounds, TILE_APRON_METRES);
            let margin = (margin_metres.ceil() as u32).next_power_of_two();
            cells_by_margin
                .entry(margin)
                .or_default()
                .entry(cell)
                .or_default()
                .push(TileCandidate { index, direction: camera::frame(anchor)[2], margin_metres });
        }
        Self { cells_by_margin }
    }

    fn visible(&self, camera: &Camera, size: [u32; 2]) -> Vec<usize> {
        let projection = camera.point_projection(size);
        let [x, y, z] = projection.axes[2];
        let center = projection.center;
        let lon = x.atan2(z).to_degrees();
        let lat = y.atan2(x.hypot(z)).to_degrees();
        let [width, height] = size.map(f64::from);
        let horizontal = center[0].abs().max((width - center[0]).abs());
        let vertical = center[1].abs().max((height - center[1]).abs());
        let pitch_scale = 1. / projection.pitch_cos;
        let local = projection.blend == 1.;
        let mut visible = Vec::new();

        for (&margin, cells) in &self.cells_by_margin {
            // The farthest corner of the padded viewport bounds the projected anchor radius.
            let pad = f64::from(margin) / camera.mpp;
            let radius = (horizontal + pad).hypot((vertical + pad) * pitch_scale)
                * camera.mpp / camera::EARTH;
            let angle = if local { radius.min(FRAC_PI_2) } else { radius.min(1.).asin() };
            let angle = angle + 1e-10;
            let degrees = angle.to_degrees();
            let half_longitude = if lat.abs() + degrees >= 90. {
                180.
            } else {
                (angle.sin() / lat.to_radians().cos()).clamp(0., 1.).asin().to_degrees()
            };
            let west = (lon - half_longitude).floor() as i32;
            let east = (lon + half_longitude).floor() as i32;
            let south = (lat - degrees).max(-90.).floor() as i32;
            let north = (lat + degrees).min(90.).floor() as i32;
            let longitude_count = (east - west + 1).min(360);
            let mut include = |candidates: &[TileCandidate]| {
                visible.extend(candidates.iter().filter_map(|candidate| {
                    let projected = projection.project(candidate.direction)?;
                    let distance = distance_in_view(projected, [width, height],
                        candidate.margin_metres / camera.mpp)?;
                    Some((candidate.index, distance))
                }));
            };
            if ((north - south + 1) * longitude_count) as usize <= cells.len() {
                for x in west..west + longitude_count {
                    let longitude = wrap_longitude_cell(x);
                    for latitude in south..=north {
                        if let Some(indices) = cells.get(&(longitude, latitude)) {
                            include(indices);
                        }
                    }
                }
            } else {
                // A sparse band with a wide apron can span many empty cells.
                for (&(longitude, latitude), indices) in cells {
                    if (south..=north).contains(&latitude)
                        && (longitude - west).rem_euclid(360) < longitude_count
                    {
                        include(indices);
                    }
                }
            }
        }

        visible.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        visible.truncate(MAX_RESIDENT);
        visible.into_iter().map(|(index, _)| index).collect()
    }
}

struct Building {
    coordinates: [i32; 2],
    offset: [f64; 2],
    heading: f64,
    dimensions: [f64; 3],
    module: usize,
    foundation: f32,
}

struct BuildingFootprint {
    center: [i32; 2],
    size: [f32; 2],
    heading: f32,
    module: usize,
}

impl BuildingFootprint {
    fn contains(&self, [lon, lat]: [f64; 2], longitude_metres: f64) -> bool {
        let [x, y] = self.center.map(|coord| f64::from(coord) / 1_000_000.);
        let east = ((lon - x + 180.).rem_euclid(360.) - 180.) * longitude_metres;
        let south = (y - lat) * METRES_PER_DEGREE;
        let (sin, cos) = f64::from(self.heading).to_radians().sin_cos();
        (east * cos - south * sin).abs() <= f64::from(self.size[0]) * 0.5
            && (east * sin + south * cos).abs() <= f64::from(self.size[1]) * 0.5
    }
}

pub(crate) enum CitySelection<'a> {
    Facility(FacilitySelection<'a>),
    Building { city_id: &'a str, id: BuildingId, role: &'static str },
    Street { city_id: &'a str, id: &'a str, adjacent: usize },
    CivilianApproach(&'a CivilianApproach),
}

struct Block {
    center: Vec3,
    half_extent: Vec3,
    overview_indices: Range<u32>,
    instances: [Range<u32>;MODULES],
    max_depth: [f32; MODULES],
}

struct OverviewView {
    clip_from_page: [[f32; 4]; 4],
    indices: Range<u32>,
}

struct BlockProjection {
    axes: [Vec4; 2],
    absolute: [Vec3; 2],
}

impl BlockProjection {
    fn new(clip_from_page: [[f32; 4]; 4]) -> Self {
        // City vertices use the same affine map with w = 1.
        let axes = [0, 1].map(|axis| Vec4::from_array(clip_from_page.map(|column| column[axis])));
        Self { axes, absolute: axes.map(|axis| axis.truncate().abs()) }
    }

    fn extents(&self, center: Vec3, half_extent: Vec3) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.axes.iter().zip(self.absolute).map(move |(axis, absolute)| {
            let extent = absolute.dot(half_extent);
            let roundoff = (absolute.dot(center.abs()) + axis.w.abs()) * (8. * f32::EPSILON);
            (axis.dot(center.extend(1.)).abs(), extent + roundoff)
        })
    }

    fn intersects(&self, block: &Block) -> bool {
        !self.extents(block.center, block.half_extent)
            .any(|(center, extent)| center > 1.001 + extent)
    }
}

pub(crate) struct CityPage {
    blocks: Vec<Block>,
    row_footprints: Vec<BuildingFootprint>,
    mesh: Arc<CityGeometry>,
    mesh_bounds: ModelBounds,
    overview_view: Option<OverviewView>,
    paris: bool,
    kit: Option<usize>,
}

pub(crate) struct CityGeometry {
    pub(crate) mesh: ModelMesh,
    pub(crate) instances: [Vec<FootprintModel>;MODULES],
}

pub(crate) struct CityBatch {
    pub(crate) instances: [Range<u32>; MAX_INSTANCE_RUNS],
    pub(crate) max_depth: [f32; MAX_INSTANCE_RUNS],
    pub(crate) fit: [[f32;4];4],
    pub(crate) inverse_size: [f32;3],
}

pub(crate) struct CityDraw {
    pub(crate) geometry: Arc<CityGeometry>,
    pub(crate) overview_indices: Range<u32>,
    pub(crate) preload: bool,
    pub(crate) paris: bool,
    pub(crate) kit: Option<usize>,
    pub(crate) batches: [Option<CityBatch>;MODULES],
}

impl CityPage {
    fn bytes(&self) -> usize {
        size_of::<Option<OverviewView>>() + self.blocks.capacity() * size_of::<Block>()
            + self.row_footprints.capacity() * size_of::<BuildingFootprint>()
            + self.mesh.mesh.vertices.capacity() * size_of::<ModelVertex>()
            + self.mesh.mesh.indices.capacity() * size_of::<u32>()
            + self.mesh.instances.iter().map(|rows| rows.capacity() * size_of::<FootprintModel>()).sum::<usize>()
    }

    fn pack(mut rows: Vec<Building>, tile: &Tile,
        elevation: Option<&SharedElevation>, check: impl Fn() -> io::Result<()>,
        memory: Option<&CityLoadMemory>) -> io::Result<Self>
    {
        let anchor = tile.anchor();
        let kit = tile.kit;
        let paris = kit.is_none() && rows.first().is_some_and(|row| row.module > 2);
        // GeoJSON references the original WCB order. Rendering later groups by spatial block.
        let row_footprints = if tile.referenced {
            rows.iter().map(|row| BuildingFootprint {
                center: row.coordinates,
                size: [row.dimensions[0] as f32, row.dimensions[2] as f32],
                heading: row.heading as f32,
                module: row.module,
            }).collect()
        } else { Vec::new() };
        let row_bytes = rows.capacity() * size_of::<Building>();
        let longitude_metres=METRES_PER_DEGREE*anchor[1].to_radians().cos().max(0.01);
        let mut modules: [Option<(ModelMesh, ModelMesh)>; MODULES] = Default::default();
        let mut counts = [0; MODULES];
        let mut mesh = ModelMesh::default();
        if let Some(kit) = kit {
            if let Some(elevation) = elevation {
                let mut sampler = elevation.sampler();
                for (index, row) in rows.iter_mut().enumerate() {
                    if index % 64 == 0 { check()?; }
                    row.sample_foundation(longitude_metres, &mut sampler)?;
                }
            }
            let mut foundations = [0; MODULES];
            for row in &rows {
                counts[row.module - 1] += 1;
                foundations[row.module - 1] += usize::from(row.foundation > 0.);
            }
            let mut vertices = 0;
            let mut indices = 0;
            for (role, count) in counts.into_iter().enumerate().filter(|(_, count)| *count != 0) {
                let (module, foundation) = city_kit::build_parts(kit, role, false, None);
                vertices += module.vertices.len() * count + foundation.vertices.len() * foundations[role];
                indices += module.indices.len() * count + foundation.indices.len() * foundations[role];
                modules[role] = Some((module, foundation));
            }
            mesh.vertices.reserve_exact(vertices);
            mesh.indices.reserve_exact(indices);
        }
        let offset=|point:[f64;2]| [(point[0]-anchor[0])*longitude_metres,(anchor[1]-point[1])*METRES_PER_DEGREE];
        let mut grouped=BTreeMap::<[i32;2],Vec<_>>::new();
        for mut row in rows {
            row.offset=offset(row.anchor());
            let cell=row.offset.map(|metres|(metres/BLOCK_METRES).floor() as i32);
            grouped.entry(cell).or_default().push(row);
        }
        let mut blocks=Vec::with_capacity(grouped.len());
        let mut instances = counts.map(Vec::with_capacity);
        let mut mesh_min = Vec3::splat(f32::INFINITY);
        let mut mesh_max = Vec3::splat(f32::NEG_INFINITY);
        if let Some(memory) = memory {
            let group_bytes = grouped.values().map(|rows| rows.capacity() * size_of::<Building>()).sum::<usize>();
            let module_bytes = modules.iter().flatten().map(|(shell, foundation)| {
                model_mesh_bytes(shell) + model_mesh_bytes(foundation)
            }).sum::<usize>();
            let prepared = model_mesh_bytes(&mesh) + blocks.capacity() * size_of::<Block>()
                + row_footprints.capacity() * size_of::<BuildingFootprint>()
                + instances.iter().map(|rows| rows.capacity() * size_of::<FootprintModel>()).sum::<usize>();
            memory.pack(prepared + module_bytes + group_bytes, row_bytes + group_bytes);
        }
        for buildings in grouped.into_values() {
            check()?;
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            let mut max_depth = [0.0_f32; MODULES];
            let index_start = mesh.indices.len() as u32;
            let vertex_start = mesh.vertices.len();
            let starts=instances.each_ref().map(|rows|rows.len() as u32);
            for row in buildings {
                let module = row.module - 1;
                let first_vertex = mesh.vertices.len();
                let [east, south] = row.offset.map(|value| value as f32);
                let [width, height, depth] = row.dimensions.map(|value| value as f32);
                max_depth[module] = max_depth[module].max(depth);
                // Include rotated footprints, the kit's window faces and the full foundation.
                let radius = width.hypot(depth) * 0.502;
                min = min.min(Vec3::new(east - radius, 0., south - radius));
                max = max.max(Vec3::new(east + radius, row.foundation + height, south + radius));
                if let Some((shell, foundation)) = &modules[module] {
                    row.place(shell, &mut mesh);
                    if row.foundation > 0. {
                        row.place(foundation, &mut mesh);
                    }
                } else {
                    row.extrude(row.offset, &mut mesh);
                }
                if let Some(fringe) = tile.fringe {
                    let coverage = fringe.coverage(row.anchor()) as f32;
                    for vertex in &mut mesh.vertices[first_vertex..] { vertex.color[3] *= coverage; }
                }
                instances[module].push(FootprintModel::new(row.offset,row.heading,row.dimensions,row.foundation));
            }
            // Use the actual overview vertices, including foundations, in the shared block bound.
            let mut overview_min = Vec3::splat(f32::INFINITY);
            let mut overview_max = Vec3::splat(f32::NEG_INFINITY);
            for vertex in &mesh.vertices[vertex_start..] {
                let point = Vec3::from_array(vertex.position);
                overview_min = overview_min.min(point);
                overview_max = overview_max.max(point);
            }
            mesh_min = mesh_min.min(overview_min);
            mesh_max = mesh_max.max(overview_max);
            min = min.min(overview_min);
            max = max.max(overview_max);
            let ranges=std::array::from_fn(|module|starts[module]..instances[module].len() as u32);
            blocks.push(Block {
                center: (min + max) * 0.5,
                half_extent: (max - min) * 0.5,
                overview_indices: index_start..mesh.indices.len() as u32,
                instances: ranges,
                max_depth,
            });
        }
        let mesh_bounds = (mesh_min.to_array().map(f64::from), mesh_max.to_array().map(f64::from));
        let page = Self { blocks,row_footprints,mesh:Arc::new(CityGeometry{mesh,instances}),mesh_bounds,
            overview_view:None,paris,kit };
        if let Some(memory) = memory { memory.queued(page.bytes()); }
        Ok(page)
    }

    fn visible_geometry(&mut self, clip_from_page: [[f32; 4]; 4], landmarks: &Landmarks, detail: bool)
        -> (Range<u32>, [Option<CityBatch>; MODULES])
    {
        let cached = self.overview_view.as_ref().filter(|view| view.clip_from_page == clip_from_page);
        if let Some(cached) = cached.filter(|_| !detail) {
            return (cached.indices.clone(), Default::default());
        }
        let projection = BlockProjection::new(clip_from_page);
        let mut overview = 0..0;
        let batches = if detail {
            self.visible_batches(&projection, landmarks, cached.is_none().then_some(&mut overview))
        } else {
            overview = self.visible_overview(&projection);
            Default::default()
        };
        if let Some(cached) = cached {
            overview = cached.indices.clone();
        } else {
            self.overview_view = Some(OverviewView { clip_from_page, indices: overview.clone() });
        }
        (overview, batches)
    }

    fn visible_overview(&self, projection: &BlockProjection) -> Range<u32> {
        let (min, max) = self.mesh_bounds;
        let min = Vec3::from_array(min.map(|value| value as f32));
        let max = Vec3::from_array(max.map(|value| value as f32));
        let mut inside = true;
        for (center, extent) in projection.extents((min + max) * 0.5, (max - min) * 0.5) {
            if center > 1.001 + extent { return 0..0; }
            inside &= center + extent <= 1.001;
        }
        if inside { return 0..self.mesh.mesh.indices.len() as u32; }
        let mut blocks = self.blocks.iter()
            .filter(|block| !block.overview_indices.is_empty() && projection.intersects(block));
        let Some(first) = blocks.next() else { return 0..0; };
        first.overview_indices.start..blocks.next_back().unwrap_or(first).overview_indices.end
    }

    fn visible_batches(&self, projection: &BlockProjection, landmarks: &Landmarks,
        mut overview: Option<&mut Range<u32>>) -> [Option<CityBatch>; MODULES]
    {
        let mut visible: [[Range<u32>; MAX_INSTANCE_RUNS]; MODULES] = Default::default();
        let mut max_depth = [[0.0_f32; MAX_INSTANCE_RUNS]; MODULES];
        let mut current = [0; MODULES];
        for block in &self.blocks {
            if !projection.intersects(block) { continue; }
            if let Some(indices) = overview.as_deref_mut().filter(|_| !block.overview_indices.is_empty()) {
                // Keep one draw and the original index order, including any intervening blocks.
                if indices.start == indices.end { indices.start = block.overview_indices.start; }
                indices.end = block.overview_indices.end;
            }
            for (module, rows) in block.instances.iter().enumerate().filter(|(_, rows)| !rows.is_empty()) {
                let runs = &mut visible[module];
                let slot = &mut current[module];
                let last = &mut runs[*slot];
                if last.is_empty() {
                    *last = rows.clone();
                } else if rows.start.saturating_sub(last.end) <= 8 || *slot + 1 == MAX_INSTANCE_RUNS {
                    last.end = rows.end;
                } else {
                    *slot += 1;
                    runs[*slot] = rows.clone();
                }
                max_depth[module][*slot] = max_depth[module][*slot].max(block.max_depth[module]);
            }
        }
        // Join short gaps and extend the final run if the fixed draw limit is reached.
        std::array::from_fn(|module| {
            let instances = &visible[module];
            (!instances[0].is_empty()).then(|| {
                let (fit, inverse_size) = if self.kit.is_some() {
                    (glam::Mat4::IDENTITY.to_cols_array_2d(), [1.; 3])
                } else {
                    landmarks.footprint_fit(module + 1)
                };
                CityBatch { instances: instances.clone(), max_depth: max_depth[module], fit, inverse_size }
            })
        })
    }
}

impl Building {
    fn anchor(&self) -> [f64; 2] {
        self.coordinates.map(|part|f64::from(part)/1_000_000.)
    }

    fn sample_foundation(&mut self, longitude_metres: f64, relief: &mut ElevationSampler<'_>) -> io::Result<()> {
        let [lon, lat] = self.anchor();
        let [width, _, depth] = self.dimensions;
        let (sin, cos) = self.heading.to_radians().sin_cos();
        let ground = relief.sample([lon, lat])?;
        let mut platform = ground;
        for [x, z] in [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]] {
            let east = x * width * cos + z * depth * sin;
            let south = -x * width * sin + z * depth * cos;
            platform = platform.max(relief.sample([lon + east / longitude_metres, lat - south / METRES_PER_DEGREE])?);
        }
        // The chart is flat. Use the ground at the building anchor as its datum
        // and keep the floor and roof shape rigid above the projected footing.
        self.foundation = (platform - ground) as f32;
        Ok(())
    }

    fn place(&self, module: &ModelMesh, page: &mut ModelMesh) {
        use glam::{Quat, Vec3};
        let [east, south] = self.offset.map(|value| value as f32);
        let shift = Vec3::new(east, self.foundation, south);
        let rotation = Quat::from_rotation_y(self.heading.to_radians() as f32);
        let size = Vec3::from_array(self.dimensions.map(|value| value as f32));
        let start = page.vertices.len() as u32;
        page.vertices.extend(module.vertices.iter().map(|vertex| {
            let mut point = shift + rotation * (size * Vec3::from_array(vertex.position));
            let normal = Vec3::from_array(vertex.normal) / size;
            if vertex.position[1] < 0. {
                point.y = 0.;
            }
            ModelVertex {
                position: point.to_array(),
                normal: (rotation * normal).normalize_or_zero().to_array(),
                color: vertex.color,
            }
        }));
        page.indices.extend(module.indices.iter().map(|&index| start + index));
    }

    fn extrude(&self, [east,south]:[f64;2],mesh:&mut ModelMesh) {
        let [half_w,height,half_d]=[self.dimensions[0]*0.5,self.dimensions[1],self.dimensions[2]*0.5];
        let (sin,cos)=self.heading.to_radians().sin_cos();
        let position=|x:f64,y:f64,z:f64| [(east+x*cos+z*sin) as f32,y as f32,(south-x*sin+z*cos) as f32];
        let base=[[-half_w,-half_d],[half_w,-half_d],[half_w,half_d],[-half_w,half_d]];
        let eave=height*0.81;
        let london=self.module<=2;
        let roof_inset=if london {
            if half_w>half_d {[1.,0.]} else {[0.,1.]}
        } else {[0.69,0.69]};
        let lower=base.map(|[x,z]|position(x,0.,z));
        let wall=base.map(|[x,z]|position(x,eave,z));
        let crown=base.map(|[x,z]|position(x*roof_inset[0],height,z*roof_inset[1]));
        let shade=f64::from(self.coordinates[0].wrapping_add(self.coordinates[1]).rem_euclid(53)) as f32/53.;
        let wall_color=if london {[0.36,0.29,0.23,1.]} else {[0.54,0.46,0.37,1.]};
        let roof_color=if london {[0.23,0.19,0.17,1.]} else {[0.29,0.27,0.25,1.]};
        let mut quad=|points:[[f32;3];4],mut color:[f32;4]| {
            let p=points.map(glam::Vec3::from_array);
            let normal=(p[1]-p[0]).cross(p[2]-p[0]).normalize_or_zero();
            let normal=if normal.length_squared()>0.5 {normal} else {(p[2]-p[0]).cross(p[3]-p[0]).normalize_or_zero()};
            if normal.length_squared()<0.5 {return;}
            color[..3].iter_mut().for_each(|c|*c*=0.91+shade*0.18);
            let start=mesh.vertices.len() as u32;
            mesh.vertices.extend(points.map(|position|ModelVertex{position,normal:normal.to_array(),color}));
            mesh.indices.extend([start,start+1,start+2,start,start+2,start+3]);
        };
        for i in 0..4 {
            let next=(i+1)%4;
            quad([lower[i],wall[i],wall[next],lower[next]],wall_color);
            quad([wall[i],crown[i],crown[next],wall[next]],roof_color);
        }
        if !london {quad([crown[3],crown[2],crown[1],crown[0]],roof_color);}
    }
}

struct CachedPage {
    page: CityPage,
    used: Instant,
}

struct PendingPage {
    bytes: usize,
    cancelled: Arc<AtomicBool>,
    _memory: Option<Arc<CityLoadMemory>>,
}

pub(crate) fn model_mesh_bytes(mesh: &ModelMesh) -> usize {
    mesh.vertices.capacity() * size_of::<ModelVertex>() + mesh.indices.capacity() * size_of::<u32>()
}

#[derive(Default)]
pub(crate) struct ActiveCityLoads {
    bytes: AtomicUsize,
    peak_bytes: AtomicUsize,
    largest_decode_bytes: AtomicUsize,
    largest_pack_bytes: AtomicUsize,
}

pub(crate) struct CityLoadMemory {
    loads: Arc<ActiveCityLoads>,
    bytes: AtomicUsize,
    query_ns: AtomicU64,
}

impl CityLoadMemory {
    pub(crate) fn start(loads: Option<&Arc<ActiveCityLoads>>) -> Option<Arc<Self>> {
        loads.map(|loads| Arc::new(Self {
            loads: Arc::clone(loads), bytes: AtomicUsize::new(0), query_ns: AtomicU64::new(0),
        }))
    }

    fn update(&self, bytes: usize) {
        let previous = self.bytes.swap(bytes, Ordering::Relaxed);
        if bytes >= previous {
            let increase = bytes - previous;
            let total = self.loads.bytes.fetch_add(increase, Ordering::Relaxed) + increase;
            self.loads.peak_bytes.fetch_max(total, Ordering::Relaxed);
        } else {
            self.loads.bytes.fetch_sub(previous - bytes, Ordering::Relaxed);
        }
    }

    pub(crate) fn decode(&self, bytes: usize) {
        self.loads.largest_decode_bytes.fetch_max(bytes, Ordering::Relaxed);
        self.update(bytes);
    }

    pub(crate) fn pack(&self, bytes: usize, transition_bytes: usize) {
        let peak = bytes.max(transition_bytes);
        self.loads.largest_pack_bytes.fetch_max(peak, Ordering::Relaxed);
        self.update(peak);
        self.update(bytes);
    }

    pub(crate) fn queued(&self, bytes: usize) {
        self.update(bytes);
    }

    pub(crate) fn record_query(&self, elapsed: Duration) {
        self.query_ns.fetch_add(elapsed.as_nanos() as u64, Ordering::Relaxed);
    }

    pub(crate) fn query_ms(&self) -> Option<f64> {
        let ns = self.query_ns.load(Ordering::Relaxed);
        (ns > 0).then_some(ns as f64 / 1_000_000.)
    }
}

impl Drop for CityLoadMemory {
    fn drop(&mut self) { self.update(0); }
}

#[derive(serde::Serialize)]
pub(crate) struct CityPageMemory {
    catalogue_bytes: usize,
    resident_page_bytes: usize,
    reserved_load_bytes: usize,
    cancelled_load_reservation_bytes: usize,
    worker_buffer_bytes: usize,
    worker_buffer_peak_bytes: usize,
    largest_worker_decode_bytes: usize,
    largest_worker_pack_bytes: usize,
    resident_plan_bytes: usize,
    resident_plan_mesh_bytes: usize,
    reserved_plan_load_bytes: usize,
    pending_pages: usize,
    pending_plans: usize,
    building_plan_geometry: bool,
}

#[derive(Clone, Copy, Default, serde::Serialize)]
pub(crate) struct CityViewQuery {
    pub(crate) page_index_ms: Option<f64>,
    pub(crate) plan_index_ms: Option<f64>,
    pub(crate) plan_features_ms: Option<f64>,
}

struct PageView {
    camera: Camera,
    size: [u32; 2],
    indices: Vec<usize>,
}

// Historical survey dates describe the source map, not the lifetime of the
// city's geometry. Formal facilities are selected from the current world by Plans.
pub(crate) struct Catalogue {
    root: PathBuf,
    elevation: Option<SharedElevation>,
    tiles: Vec<Tile>,
    index: TileIndex,
    page_view: Option<PageView>,
    pub(crate) sources: Vec<String>,
    cache: HashMap<usize, CachedPage>,
    pending: HashMap<usize, PendingPage>,
    wanted: HashSet<usize>,
    failed: HashSet<usize>,
    plans: Plans,
    revision: u64,
    reloading: bool,
    measured_loads: Option<Arc<ActiveCityLoads>>,
    view_query: CityViewQuery,
}

impl Catalogue {
    pub(crate) fn open(root: PathBuf, elevation: Option<SharedElevation>) -> io::Result<Self> {
        let path = root.join("catalogue.json");
        let file = File::open(&path).map_err(|e| io::Error::other(format!("{} · {e}",path.display())))?;
        let catalog: Header = serde_json::from_reader(io::BufReader::new(file))?;
        if !matches!(catalog.version.as_str(), "wwo-city-models-v1" | "wwo-city-models-v2") || catalog.cities.is_empty() {
            return Err(io::Error::other("Unsupported city model catalogue"));
        }
        let mut tiles = Vec::new();
        let mut sources = Vec::new();
        let mut files = HashSet::new();
        let mut plans = Vec::new();
        let mut kit_costs = HashMap::new();
        for city in catalog.cities {
            let kit = city.kit.as_deref().map(|kit| city_kit::index(kit)
                .ok_or_else(|| io::Error::other(format!("Unknown city kit {kit} for {}", city.name)))).transpose()?;
            let mesh_per_row = kit.map_or(2 * (36 * size_of::<ModelVertex>() + 54 * size_of::<u32>()), |kit| {
                *kit_costs.entry(kit).or_insert_with(|| (0..MODULES).map(|role| {
                    let (shell, foundation) = city_kit::build_parts(kit, role, false, None);
                    (shell.vertices.len() + foundation.vertices.len()) * size_of::<ModelVertex>()
                        + (shell.indices.len() + foundation.indices.len()) * size_of::<u32>()
                }).max().unwrap_or(0))
            });
            sources.push(format!("{} · {} {}", city.name, city.source, city.attribution));
            let first = tiles.len();
            let referenced = kit.is_some() && city.plan.is_some();
            let fringe = if referenced && !city.replaces_survey_ink {
                city.plan_bounds.and_then(CityFringe::from_bounds)
            } else { None };
            for mut tile in city.tiles {
                let [w,s,e,n] = tile.bounds;
                if !tile.file.ends_with(".wcb") || !tile.file.bytes().all(|c|c.is_ascii_alphanumeric()||b"-_.".contains(&c))
                    || !files.insert(tile.file.clone()) || !(1..=MAX_BUILDINGS).contains(&tile.buildings)
                    || !(-180. ..=e).contains(&w) || e>180. || !(-90. ..=n).contains(&s) || n>90. {
                    return Err(io::Error::other(format!("Invalid city model tile {}",tile.file)));
                }
                tile.kit = kit;
                tile.referenced = referenced;
                tile.fringe = fringe;
                // Includes the capped decode window, grouped rows, block ranges and footprint buffers.
                tile.reservation = 12 * 1024 * 1024 + tile.buildings
                    * (mesh_per_row + 8 * size_of::<Building>() + size_of::<Block>() + 2 * size_of::<FootprintModel>()
                        + if referenced { size_of::<BuildingFootprint>() } else { 0 });
                tiles.push(tile);
            }
            if let Some(file) = city.plan {
                plans.push(PlanSource::new(&root, city.id, file, city.plan_bounds, city.replaces_survey_ink,
                    tiles[first..].iter().enumerate().map(|(offset, tile)| PlanPage {
                        file: &tile.file, bounds: tile.bounds, index: first + offset, rows: tile.buildings,
                        referenced: tile.referenced,
                    }))?);
            }
        }
        if tiles.is_empty() {return Err(io::Error::other("City model catalogue has no tiles"));}
        let index = TileIndex::new(&tiles);
        Ok(Self { root, elevation, tiles, index, page_view:None, sources, cache:HashMap::new(),pending:HashMap::new(),wanted:HashSet::new(),failed:HashSet::new(),
            plans:Plans::new(plans)?,revision:0,reloading:false,measured_loads:None,view_query:CityViewQuery::default() })
    }

    pub(crate) fn reload(root: PathBuf, revision: u64, camera:&Camera, size:[u32;2],
        elevation: Option<SharedElevation>, mut capacity: usize) -> io::Result<Self>
    {
        let mut candidate=Self::open(root, elevation)?;
        candidate.revision=revision;
        if camera.mpp<=MAX_MPP {
            let cancelled=AtomicBool::new(false);
            for index in candidate.index.visible(camera, size) {
                let tile=&candidate.tiles[index];
                if tile.reservation > capacity { continue; }
                let page=tile.load(&candidate.root,candidate.elevation.as_ref(),&cancelled,None)
                    .map_err(|error|io::Error::other(format!("{} · {error}",tile.file)))?;
                capacity = capacity.saturating_sub(page.bytes());
                candidate.cache.insert(index,CachedPage { page, used:Instant::now() });
            }
        }
        Ok(candidate)
    }

    pub(crate) fn reserve_reload(&mut self) -> io::Result<(u64, usize)> {
        if !self.pending.is_empty() {
            return Err(io::Error::other("City pages are still loading"));
        }
        self.reloading = true;
        Ok((self.revision+1, CPU_PAGE_BUDGET.saturating_sub(self.bytes())))
    }

    pub(crate) fn resume(&mut self) {
        self.reloading = false;
        self.page_view = None;
    }

    fn bytes(&self) -> usize {
        self.resident_bytes() + self.reserved_bytes()
    }

    fn resident_bytes(&self) -> usize {
        self.cache.values().map(|cached| cached.page.bytes()).sum()
    }

    fn reserved_bytes(&self) -> usize {
        self.pending.values().map(|job| job.bytes).sum()
    }

    pub(crate) fn measure_loads(&mut self, loads: Option<Arc<ActiveCityLoads>>) {
        self.measured_loads = loads;
    }

    pub(crate) fn pending_view(&self) -> bool {
        self.reloading || !self.pending.is_empty() || self.plans.pending_count()!=0
    }

    pub(crate) fn memory(&self) -> CityPageMemory {
        let tracked = |value: fn(&ActiveCityLoads) -> &AtomicUsize| self.measured_loads.as_deref()
            .map_or(0, |loads| value(loads).load(Ordering::Relaxed));
        let catalogue_bytes = size_of::<Self>() + self.root.capacity()
            + self.tiles.capacity() * size_of::<Tile>()
            + self.tiles.iter().map(|tile| tile.file.capacity()).sum::<usize>()
            + self.sources.capacity() * size_of::<String>()
            + self.sources.iter().map(String::capacity).sum::<usize>()
            + self.wanted.capacity() * size_of::<usize>()
            + self.page_view.as_ref().map_or(0, |view| view.indices.capacity() * size_of::<usize>())
            + self.index.cells_by_margin.values().map(|cells| {
                cells.capacity() * size_of::<((i32, i32), Vec<TileCandidate>)>()
                    + cells.values().map(|tiles| tiles.capacity() * size_of::<TileCandidate>()).sum::<usize>()
            }).sum::<usize>() + self.plans.metadata_bytes();
        CityPageMemory {
            catalogue_bytes,
            resident_page_bytes: self.resident_bytes(),
            reserved_load_bytes: self.reserved_bytes(),
            cancelled_load_reservation_bytes: self.pending.values()
                .filter(|job| job.cancelled.load(Ordering::Relaxed)).map(|job| job.bytes).sum(),
            worker_buffer_bytes: tracked(|loads| &loads.bytes),
            worker_buffer_peak_bytes: tracked(|loads| &loads.peak_bytes),
            largest_worker_decode_bytes: tracked(|loads| &loads.largest_decode_bytes),
            largest_worker_pack_bytes: tracked(|loads| &loads.largest_pack_bytes),
            resident_plan_bytes: self.plans.resident_bytes(),
            resident_plan_mesh_bytes: self.plans.mesh_bytes(),
            reserved_plan_load_bytes: self.plans.reserved_bytes(),
            pending_pages: self.pending.len(),
            pending_plans: self.plans.pending_count(),
            building_plan_geometry: self.plans.building_geometry(),
        }
    }

    pub(crate) fn begin_view_query(&mut self) { self.view_query = CityViewQuery::default(); }

    pub(crate) fn view_query(&mut self) -> CityViewQuery {
        CityViewQuery { plan_features_ms: self.plans.take_feature_query(), ..self.view_query }
    }

    pub(crate) fn maintain(&mut self, now: Instant) {
        self.cache.retain(|index, cached| self.wanted.contains(index)
            || now.saturating_duration_since(cached.used) < PAGE_RETENTION);
        self.plans.maintain(now);
    }

    pub(crate) fn idle_pages(&mut self) {
        self.page_view = None;
        self.set_wanted(HashSet::new(), Instant::now());
    }

    pub(crate) fn idle_plans(&mut self) {
        self.plans.idle();
    }

    fn set_wanted(&mut self, wanted: HashSet<usize>, now: Instant) {
        for index in self.wanted.difference(&wanted) {
            if let Some(cached) = self.cache.get_mut(index) { cached.used = now; }
        }
        self.wanted = wanted;
        for (index, job) in &self.pending {
            if !self.wanted.contains(index) { job.cancelled.store(true, Ordering::Relaxed); }
        }
    }

    pub(crate) fn ready(&mut self, revision: u64, index: usize, result: io::Result<CityPage>) -> io::Result<()> {
        if revision!=self.revision {return Ok(());}
        let Some(job) = self.pending.remove(&index) else { return Ok(()); };
        if job.cancelled.load(Ordering::Relaxed) || !self.wanted.contains(&index) { return Ok(()); }
        match result {
            Ok(page) => { self.cache.insert(index,CachedPage { page, used:Instant::now() }); Ok(()) }
            Err(error) => {
                self.failed.insert(index);
                Err(io::Error::other(format!("City tile {} · {error}",self.tiles[index].file)))
            }
        }
    }

    pub(crate) fn plan_ready(&mut self, revision: u64, index: usize, result: io::Result<Plan>) -> io::Result<()> {
        if revision != self.revision { return Ok(()); }
        self.plans.ready(index, result)
    }

    pub(crate) fn plan_geometry_ready(&mut self, revision: u64, mesh_revision: u64, result: io::Result<Mesh>) -> io::Result<()> {
        if revision != self.revision { return Ok(()); }
        self.plans.geometry_ready(mesh_revision, result)
    }

    pub(crate) fn pick<'a>(&'a self, mpp: f64, point: [f64; 2], geographic: bool, roads: bool,
        world: Option<&'a wwo_map_lab::formal_bootstrap::InitialWorld>, plan_revision: Option<u64>,
        page_ready: impl Fn(u64, usize) -> bool) -> Option<CitySelection<'a>>
    {
        if let Some((world, revision)) = world.zip(plan_revision) {
            if let Some(facility) = self.plans.pick_facility(world, point, revision) {
                return Some(CitySelection::Facility(facility));
            }
        }
        if !geographic || mpp > DETAIL_MPP { return None; }
        for plan in self.plans.visible_plans() {
            for id in plan.buildings_at(point) {
                let Some(PageRow { page, row }) = plan.building(id) else { continue; };
                let Some(cached) = self.cache.get(&page).filter(|_|self.wanted.contains(&page)) else { continue; };
                let Some(footprint) = cached.page.row_footprints.get(row) else { continue; };
                let scale = METRES_PER_DEGREE * self.tiles[page].anchor()[1].to_radians().cos().max(0.01);
                if footprint.contains(point, scale) && page_ready(self.revision, page) {
                    return Some(CitySelection::Building {
                        city_id: &plan.city_id, id, role: city_kit::ROLES[footprint.module - 1],
                    });
                }
            }
        }
        if roads && plan_revision.is_some() {
            for plan in self.plans.visible_plans() {
                match plan.road_at(point) {
                    Some(RoadReference::Street(id)) => {
                        return Some(CitySelection::Street {
                            city_id: &plan.city_id, id, adjacent: plan.street_neighbours(id)?.len(),
                        });
                    }
                    Some(RoadReference::CivilianApproach(approach)) => {
                        return Some(CitySelection::CivilianApproach(approach));
                    }
                    None => {}
                }
            }
        }
        None
    }

    pub(crate) fn plan_mesh(&mut self, camera:&Camera, size:[u32;2], mode:crate::ui::Mode, geographic:bool, roads:bool,
        world:Option<&wwo_map_lab::formal_bootstrap::InitialWorld>, events:&EventLoopProxy<HostEvent>) -> Option<PlanDraw<'_>>
    {
        if camera.mpp >= MAX_MPP {
            self.idle_plans();
            return None;
        }
        let opacity = (1. - camera::smooth(115., MAX_MPP, camera.mpp)) as f32;
        self.plans.mesh(&self.root, self.revision, camera, size, mode, geographic, roads, opacity, world, events,
            self.measured_loads.as_ref(), &mut self.view_query.plan_index_ms)
    }

    pub(crate) fn covers(&self, [lon,lat]: [f64;2]) -> bool {
        self.wanted.iter().filter(|&&index| self.cache.contains_key(&index) && !self.tiles[index].regional_coverage).any(|&index| {
            let [w,s,e,n]=self.tiles[index].bounds;
            (w..=e).contains(&lon) && (s..=n).contains(&lat)
        })
    }

    pub(crate) fn visible(&mut self, camera: &Camera, size: [u32;2],
        landmarks: &Landmarks, events: &EventLoopProxy<HostEvent>,
        footprint_coverage: impl Fn([f64;2]) -> f32) -> Vec<VisibleModel>
    {
        if camera.mpp > MAX_MPP {
            self.idle_pages();
            return Vec::new();
        }
        let now = if self.page_view.as_ref().is_none_or(|view| &view.camera != camera || view.size != size) {
            let started = self.measured_loads.is_some().then(Instant::now);
            let indices = self.index.visible(camera, size);
            self.view_query.page_index_ms = started.map(|start| start.elapsed().as_secs_f64()*1000.);
            let now = Instant::now();
            self.set_wanted(indices.iter().copied().collect(), now);
            self.page_view = Some(PageView { camera: camera.clone(), size, indices });
            now
        } else {
            Instant::now()
        };
        let mut admission_bytes = None;
        let mut models = Vec::new();
        let middle=camera::smooth(8.,COVERAGE_MPP,camera.mpp) as f32;
        let fallback=(1.-camera::smooth(115.,MAX_MPP,camera.mpp)) as f32;
        let details=(1.-camera::smooth(1.7,DETAIL_MPP,camera.mpp)) as f32;
        for &index in &self.page_view.as_ref().unwrap().indices {
            let tile=&self.tiles[index];
            let anchor=tile.anchor();
            // Keep the mesh while the matching footprint or block page streams in.
            let opacity=if tile.regional_coverage {
                // Regional areas give settlement bounds. The mesh carries individual roof coverage.
                (1.-camera::smooth(34.,92.,camera.mpp)) as f32
            } else {
                (1.-middle*footprint_coverage(anchor))*fallback
            };
            if opacity<=0.03 {continue;}
            let detail=details*opacity;
            if let Some(cached) = self.cache.get_mut(&index) {
                cached.used = now;
                let page = &mut cached.page;
                let key=ModelKey::city_page(self.revision,index);
                let pose=ModelPose{key,anchor,heading:0.,datum:0.,dimensions:[1.;3],bounds:page.mesh_bounds};
                let Some(mut block_model)=pose.project(None,camera,camera.pitch(),size) else {continue;};
                let (overview_indices, batches) = page.visible_geometry(block_model.clip_from_model, landmarks, detail > 0.);
                let has_details=batches.iter().any(Option::is_some);
                block_model.lod_range=[if has_details {detail} else {0.},opacity];
                block_model.city_page=Some(CityDraw{geometry:Arc::clone(&page.mesh),overview_indices,preload:camera.mpp<6.,
                    paris:page.paris,kit:page.kit,batches});
                models.push(block_model);
            } else if !self.reloading && self.pending.len()<MAX_PENDING && !self.failed.contains(&index) && !self.pending.contains_key(&index) {
                let reservation = tile.reservation;
                let bytes = admission_bytes.get_or_insert_with(|| self.bytes());
                while self.cache.len() + self.pending.len() >= MAX_RESIDENT || *bytes + reservation > CPU_PAGE_BUDGET {
                    let oldest = self.cache.iter().filter(|(index, _)| !self.wanted.contains(*index))
                        .min_by_key(|(_, cached)| cached.used).map(|(&index, _)| index);
                    let Some(oldest) = oldest else { break; };
                    *bytes -= self.cache.remove(&oldest).unwrap().page.bytes();
                }
                if self.cache.len() + self.pending.len() >= MAX_RESIDENT || *bytes + reservation > CPU_PAGE_BUDGET { continue; }
                let cancelled = Arc::new(AtomicBool::new(false));
                let memory = CityLoadMemory::start(self.measured_loads.as_ref());
                self.pending.insert(index, PendingPage { bytes:reservation, cancelled:Arc::clone(&cancelled), _memory:memory.clone() });
                *bytes += reservation;
                let root=self.root.clone();
                let tile=tile.clone();
                let elevation=self.elevation.clone();
                let proxy=events.clone();
                let revision=self.revision;
                if let Err(error)=std::thread::Builder::new().name("WWO city tile".into()).spawn(move || {
                    let result = tile.load(&root,elevation.as_ref(),&cancelled,memory.as_deref());
                    if result.is_err() {
                        if let Some(memory) = &memory { memory.queued(0); }
                    }
                    let _=proxy.send_event(HostEvent::CityTile(revision,index,result));
                }) {
                    let _=events.send_event(HostEvent::CityTile(revision,index,Err(error)));
                }
            }
        }
        models
    }
}

fn read_tile(mut file: impl Read, count: usize, kit: Option<usize>, memory: Option<&CityLoadMemory>) -> io::Result<Vec<Building>> {
    let mut header = [0;12];
    file.read_exact(&mut header)?;
    let (magic, module_count) = if kit.is_some() { (b"WWOWCB02", MODULES) } else { (b"WWOWCB01", 4) };
    if &header[..8]!=magic || u32::from_le_bytes(header[8..].try_into().unwrap()) as usize != count {
        return Err(io::Error::other("Invalid building page header"));
    }
    let wanted=count*RECORD;
    let mut bytes=Vec::with_capacity(wanted);
    if let Some(memory) = memory {
        use zstd::zstd_safe::DCtx;

        let mut context = DCtx::try_create()
            .ok_or_else(|| io::Error::other("Cannot allocate city page decoder"))?;
        let reader = BufReader::with_capacity(DCtx::in_size(), file);
        memory.decode(context.sizeof() + reader.capacity() + bytes.capacity());
        let mut decoder = zstd::stream::read::Decoder::with_context(reader, &mut context);
        decoder.window_log_max(23)?;
        let result = decoder.by_ref().take((wanted + 1) as u64).read_to_end(&mut bytes);
        let reader = decoder.finish();
        memory.decode(context.sizeof() + reader.capacity() + bytes.capacity());
        drop(reader);
        drop(context);
        memory.queued(bytes.capacity());
        result?;
    } else {
        let mut decoder = zstd::stream::read::Decoder::new(file)?;
        decoder.window_log_max(23)?;
        decoder.take((wanted + 1) as u64).read_to_end(&mut bytes)?;
    }
    if bytes.len()!=wanted {return Err(io::Error::other("Invalid building page length"));}
    let rows = bytes.chunks_exact(RECORD).map(|part| {
        let signed=|at| i32::from_le_bytes(part[at..at+4].try_into().unwrap());
        let decimetres=|at| f64::from(u16::from_le_bytes(part[at..at+2].try_into().unwrap()))/10.;
        let coordinates=[signed(0),signed(4)];
        let module=usize::from(part[16]);
        let dimensions=[decimetres(10),decimetres(14),decimetres(12)];
        if !(-180_000_000..=180_000_000).contains(&coordinates[0])
            || !(-90_000_000..=90_000_000).contains(&coordinates[1])
            || dimensions.iter().any(|v|*v<=0.||*v>320.) || !(1..=module_count).contains(&module) || part[17]!=0 {
            return Err(io::Error::other("Invalid building dimensions or location"));
        }
        let heading=f64::from(i16::from_le_bytes(part[8..10].try_into().unwrap()))/100.;
        Ok(Building{coordinates,offset:[0.;2],heading,dimensions,module,foundation:0.})
    }).collect::<io::Result<Vec<_>>>()?;
    if let Some(memory) = memory {
        let row_bytes = rows.capacity() * size_of::<Building>();
        memory.decode(bytes.capacity() + row_bytes);
        memory.queued(row_bytes);
    }
    Ok(rows)
}
