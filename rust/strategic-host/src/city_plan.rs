use crate::{
    camera::{self, Camera, EARTH},
    city_models::{ActiveCityLoads, CityLoadMemory},
    overlay::Mesh,
    HostEvent,
};
use serde::{de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor}, Deserialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read},
    path::Path,
    sync::{atomic::{AtomicBool, AtomicU64, Ordering}, Arc},
    time::Instant,
};
use winit::event_loop::EventLoopProxy;
use wwo_map_lab::{
    formal_bootstrap::{CityParcel, ConstructionPhase, InitialWorld},
};

const PLAN_BYTES: usize = 128 * 1024 * 1024;
const BUFFERED_PLAN_LIMIT: usize = 32 * 1024 * 1024;
const STREAM_BUFFER_BYTES: usize = 64 * 1024;
pub(crate) const CPU_PLAN_BUDGET: usize = 192 * 1024 * 1024;
const PLAN_MESH_BYTES: usize = 32 * 1024 * 1024;
const MAX_RESIDENT: usize = 4;
const MAX_PENDING: usize = 2;
const MAX_BLOCK_VERTICES: usize = 1024;
const CELL_DEGREES: f64 = 0.005;
const MAX_FEATURE_CELLS: i64 = 64;
const FEATURES_PER_WORD: usize = u64::BITS as usize;
const PREFETCH_METRES: f64 = 1250.;
const METRES_PER_DEGREE: f64 = EARTH * std::f64::consts::PI / 180.0;
static MESH_REVISION: AtomicU64 = AtomicU64::new(0);

type Point = [f64; 2];
type Bounds = [f64; 4];
type Ring = Vec<Point>;
type Cell = (i32, i32);
type Quad = [Point; 4];
type ParcelId = [i32; 2];
type Junction = [i32; 2];

pub(crate) struct PlanPage<'a> {
    pub(crate) file: &'a str,
    pub(crate) bounds: Bounds,
    pub(crate) index: usize,
    pub(crate) rows: usize,
    pub(crate) referenced: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct PageRow {
    pub(crate) page: usize,
    pub(crate) row: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildingFace {
    Frontage(u8),
    Service,
}

impl BuildingFace {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Frontage(side) => ["0", "1", "2", "3"][usize::from(side)],
            Self::Service => "service",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct BuildingId {
    pub(crate) parcel: ParcelId,
    pub(crate) face: BuildingFace,
    pub(crate) lot: usize,
}

#[derive(Deserialize)]
struct FileRun(usize, usize, String, usize);

struct BuildingRun {
    face: BuildingFace,
    first: usize,
    last: usize,
    start: PageRow,
}

#[derive(Clone, Copy)]
pub(crate) struct PlanDraw<'a> {
    pub(crate) revision: u64,
    pub(crate) mesh: &'a Mesh,
    pub(crate) replaces_survey_ink: bool,
}

#[derive(Clone)]
pub(crate) struct PlanSource {
    replaces_survey_ink: bool,
    fringe: Option<crate::city_models::CityFringe>,
    city_id: String,
    file: String,
    extent: PlanExtent,
    pages: Arc<HashMap<String, (usize, usize)>>,
    input_bytes: usize,
}

#[derive(Clone, Copy)]
enum PlanExtent {
    Geometry(Bounds),
    Buildings(Bounds),
}

impl PlanSource {
    pub(crate) fn new<'a>(
        root: &Path,
        city_id: Option<String>,
        file: String,
        plan_bounds: Option<Bounds>,
        replaces_survey_ink: bool,
        pages: impl Iterator<Item = PlanPage<'a>>,
    ) -> io::Result<Self> {
        check_filename(&file)?;
        let city_id = city_id
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| invalid(format!("Missing city ID for {file}")))?;
        let mut bounds = Vec::new();
        let pages: HashMap<_, _> = pages.filter_map(|page| {
            bounds.push(page.bounds);
            page.referenced.then(|| (page.file.to_owned(), (page.index, page.rows)))
        }).collect();
        let extent = match plan_bounds {
            Some([west, south, east, north])
                if valid_point([west, south]) && valid_point([east, north]) && south <= north =>
            {
                PlanExtent::Geometry([west, south, east, north])
            }
            Some(_) => return Err(invalid(format!("Invalid plan bounds for {city_id}"))),
            None => PlanExtent::Buildings(
                building_extent(bounds.into_iter())
                    .ok_or_else(|| invalid(format!("Missing building coverage for {city_id}")))?,
            ),
        };
        let fringe = if !replaces_survey_ink && !pages.is_empty() {
            plan_bounds.and_then(crate::city_models::CityFringe::from_bounds)
        } else { None };
        let input_bytes = plan_input_bytes(&root.join(&file)).unwrap_or(PLAN_BYTES);
        Ok(Self {
            city_id,
            replaces_survey_ink,
            fringe,
            file,
            extent,
            pages: Arc::new(pages),
            input_bytes,
        })
    }

    fn distance_to_view(&self, view: Bounds, camera: &Camera, size: [u32; 2]) -> Option<f64> {
        match self.extent {
            PlanExtent::Geometry(bounds) if intersects_wgs84(view, bounds) => {
                let [west, south, east, north] = bounds;
                let center = [
                    west + longitude_width(west, east) * 0.5,
                    (south + north) * 0.5,
                ];
                let distance = camera
                    .project(center, size)
                    .map_or(f64::INFINITY, |[x, y]| {
                        (x - f64::from(size[0]) * 0.5).hypot(y - f64::from(size[1]) * 0.5)
                    });
                Some(distance)
            }
            PlanExtent::Geometry(_) => None,
            PlanExtent::Buildings(bounds) => {
                crate::city_models::distance_to_view(bounds, camera, size, PREFETCH_METRES)
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct Plans {
    sources: Vec<PlanSource>,
    cache: HashMap<usize, (Arc<Plan>, Instant)>,
    pending: HashMap<usize, PendingPlan>,
    failed: HashSet<usize>,
    wanted: Vec<usize>,
    view: Option<PlanView>,
    requested: Option<u64>,
    building: Option<PendingPlan>,
    mesh: Option<(u64, Mesh)>,
    feature_query_ms: Option<f64>,
}

struct PendingPlan {
    reserved: usize,
    cancelled: Arc<AtomicBool>,
    memory: Option<Arc<CityLoadMemory>>,
}

impl PendingPlan {
    fn new(reserved: usize, loads: Option<&Arc<ActiveCityLoads>>) -> Self {
        Self { reserved, cancelled: Arc::new(AtomicBool::new(false)), memory: CityLoadMemory::start(loads) }
    }
}

#[derive(PartialEq)]
struct PlanView {
    mode: crate::ui::Mode,
    parcel_revision: Option<u64>,
    projection: ([camera::V3; 3], Point),
    size: [u32; 2],
    mpp: f64,
    pitch: f64,
    blend: f64,
    geographic: bool,
    roads: bool,
}

impl Plans {
    pub(crate) fn new(sources: Vec<PlanSource>) -> io::Result<Self> {
        let mut ids = HashSet::new();
        let mut files = HashSet::new();
        for source in &sources {
            if !ids.insert(&source.city_id) || !files.insert(&source.file) {
                return Err(invalid(format!(
                    "Duplicate city plan {} / {}",
                    source.city_id, source.file
                )));
            }
        }
        Ok(Self {
            sources,
            ..Self::default()
        })
    }

    pub(crate) fn ready(&mut self, index: usize, result: io::Result<Plan>) -> io::Result<()> {
        let Some(job) = self.pending.remove(&index) else { return Ok(()); };
        if job.cancelled.load(Ordering::Relaxed) || !self.wanted.contains(&index) { return Ok(()); }
        match result {
            Ok(plan) => {
                if self.wanted.contains(&index) {
                    let now = Instant::now();
                    if self.cache.len() == MAX_RESIDENT {
                        let oldest = self.cache.iter().filter(|(index, (plan, _))| {
                            !self.wanted.contains(index) && Arc::strong_count(plan) == 1
                        })
                            .min_by_key(|(_, (_, used))| *used).map(|(&index, _)| index);
                        let Some(oldest) = oldest else { return Ok(()); };
                        self.cache.remove(&oldest);
                    }
                    self.cache.insert(index, (Arc::new(plan), now));
                    self.view = None;
                }
                Ok(())
            }
            Err(error) => {
                self.failed.insert(index);
                Err(io::Error::other(format!(
                    "City plan {} · {error}",
                    self.sources[index].file
                )))
            }
        }
    }

    pub(crate) fn geometry_ready(&mut self, revision: u64, mesh: io::Result<Mesh>) -> io::Result<()> {
        let Some(job) = self.building.take() else { return Ok(()); };
        if job.cancelled.load(Ordering::Relaxed) { return Ok(()); }
        if self.requested == Some(revision) {
            match mesh {
                Ok(mesh) => {
                    self.feature_query_ms = job.memory.as_deref().and_then(CityLoadMemory::query_ms);
                    self.mesh = Some((revision, mesh));
                }
                Err(error) => {
                    self.requested = None;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn idle(&mut self) {
        self.set_wanted(Vec::new());
        self.view = None;
        self.requested = None;
        self.mesh = None;
        self.cancel_geometry();
    }

    pub(crate) fn maintain(&mut self, now: Instant) {
        self.cache.retain(|index, (plan, used)| self.wanted.contains(index) || Arc::strong_count(plan) > 1
            || now.saturating_duration_since(*used) < crate::city_models::PAGE_RETENTION);
    }

    pub(crate) fn visible_plans(&self) -> impl Iterator<Item = &Plan> + Clone {
        self.wanted.iter().filter_map(|index| self.cache.get(index)).map(|(plan, _)| plan.as_ref())
    }

    pub(crate) fn pick_facility<'a>(&'a self, world: &'a InitialWorld, point: Point,
        drawn_revision: u64) -> Option<FacilitySelection<'a>>
    {
        let view = self.view.as_ref()?;
        if self.mesh.as_ref().map(|(revision, _)| *revision) != Some(drawn_revision)
            || view.parcel_revision != Some(world.city_parcel_revision())
        {
            return None;
        }
        active_facilities(world, self.visible_plans(), view.mode)
            .find(|(_, facility)| contains(&[facility.footprint(Facility::BOUNDS)], point))
            .map(|(selection, _)| selection)
    }

    pub(crate) fn metadata_bytes(&self) -> usize {
        vec_bytes(&self.sources) + self.sources.iter().map(|source| {
            source.file.capacity() + source.city_id.capacity() + map_bytes(&source.pages)
                + source.pages.keys().map(String::capacity).sum::<usize>()
        }).sum::<usize>()
    }

    pub(crate) fn resident_bytes(&self) -> usize {
        self.cache.values().map(|(plan, _)| plan.bytes).sum()
    }

    pub(crate) fn mesh_bytes(&self) -> usize {
        self.mesh.as_ref().map_or(0, |(_, mesh)| mesh_bytes(mesh))
    }

    pub(crate) fn reserved_bytes(&self) -> usize {
        self.pending.values().chain(self.building.iter()).map(|job| job.reserved).sum()
    }

    pub(crate) fn pending_count(&self) -> usize { self.pending.len() }

    pub(crate) fn building_geometry(&self) -> bool { self.building.is_some() }

    pub(crate) fn take_feature_query(&mut self) -> Option<f64> { self.feature_query_ms.take() }

    fn reserve(&mut self, bytes: usize) -> bool {
        while self.resident_bytes() + self.mesh_bytes() + self.reserved_bytes() + bytes > CPU_PLAN_BUDGET {
            let oldest = self.cache.iter().filter(|(index, _)| !self.wanted.contains(index))
                .filter(|(_, (plan, _))| Arc::strong_count(plan) == 1)
                .min_by_key(|(_, (_, used))| *used).map(|(&index, _)| index);
            let Some(oldest) = oldest else { return false; };
            self.cache.remove(&oldest);
        }
        true
    }

    fn cancel_geometry(&self) {
        if let Some(job) = &self.building { job.cancelled.store(true, Ordering::Relaxed); }
    }

    fn set_wanted(&mut self, wanted: Vec<usize>) {
        let now = Instant::now();
        for index in &self.wanted {
            if !wanted.contains(index) {
                if let Some((_, used)) = self.cache.get_mut(index) { *used = now; }
            }
        }
        for (index, job) in &self.pending {
            if !wanted.contains(index) { job.cancelled.store(true, Ordering::Relaxed); }
        }
        self.wanted = wanted;
    }

    pub(crate) fn mesh(
        &mut self,
        root: &Path,
        catalogue_revision: u64,
        camera: &Camera,
        size: [u32; 2],
        mode: crate::ui::Mode,
        geographic: bool,
        roads: bool,
        opacity: f32,
        world: Option<&InitialWorld>,
        events: &EventLoopProxy<HostEvent>,
        loads: Option<&Arc<ActiveCityLoads>>,
        query_ms: &mut Option<f64>,
    ) -> Option<PlanDraw<'_>> {
        if self.sources.is_empty() {
            return None;
        }
        let view = PlanView {
            mode,
            // A simulation worker can temporarily own the live world. Keep the
            // published parcels until the next revision or session reset.
            parcel_revision: world.map(InitialWorld::city_parcel_revision)
                .or_else(||self.view.as_ref()?.parcel_revision),
            projection: camera.projection(size),
            size,
            mpp: camera.mpp,
            pitch: camera.pitch(),
            blend: camera.blend(),
            geographic,
            roads,
        };
        if self.view.as_ref() != Some(&view) {
            let started = loads.is_some().then(Instant::now);
            self.view = Some(view);
            let prefetch = view_bounds(camera, size, 2. + PREFETCH_METRES / camera.mpp);
            let mut visible: Vec<_> = self
                .sources
                .iter()
                .enumerate()
                .filter_map(|(index, source)| {
                    source
                        .distance_to_view(prefetch, camera, size)
                        .map(|distance| (index, distance))
                })
                .collect();
            visible.sort_by(|a, b| a.1.total_cmp(&b.1));
            *query_ms = started.map(|start| start.elapsed().as_secs_f64() * 1000.);
            self.set_wanted(visible
                .into_iter()
                .take(MAX_RESIDENT)
                .map(|(index, _)| index)
                .collect());
            self.mesh = None;
            self.cancel_geometry();
            self.requested = self.wanted.iter().any(|index| self.cache.contains_key(index))
                .then(|| MESH_REVISION.fetch_add(1, Ordering::Relaxed));
        }
        if let Some(revision) = self.requested.filter(|_| self.building.is_none() && self.mesh.is_none()
            && (world.is_some() || self.view.as_ref().is_none_or(|v|v.parcel_revision.is_none()))
            && self.reserve(PLAN_MESH_BYTES))
        {
            let plans: Vec<_> = self.wanted.iter().filter_map(|index| self.cache.get(index))
                .map(|(plan, _)| Arc::clone(plan)).collect();
            let camera = camera.clone();
            let facilities: Vec<_> = world.map(|world| {
                active_facilities(world, plans.iter().map(Arc::as_ref), mode).map(|(_, facility)| facility).collect()
            }).unwrap_or_default();
            let proxy = events.clone();
            let job = PendingPlan::new(PLAN_MESH_BYTES, loads);
            let cancelled = Arc::clone(&job.cancelled);
            let memory = job.memory.clone();
            self.building = Some(job);
            if let Err(error) = std::thread::Builder::new().name("WWO city plan geometry".into()).spawn(move || {
                let result = build_plan_mesh(&plans, &facilities, &camera, size, geographic, roads, opacity, &cancelled, memory.as_deref());
                drop(plans);
                if let Some(memory) = &memory { memory.queued(result.as_ref().map_or(0, mesh_bytes)); }
                let _ = proxy.send_event(HostEvent::CityPlanGeometry(catalogue_revision, revision, result));
            }) {
                let _ = events.send_event(HostEvent::CityPlanGeometry(catalogue_revision, revision, Err(error)));
            }
        }
        for index in self.wanted.clone() {
            if self.pending.len() >= MAX_PENDING {
                break;
            }
            if self.cache.contains_key(&index)
                || self.failed.contains(&index)
                || self.pending.contains_key(&index)
            {
                continue;
            }
            let source = self.sources[index].clone();
            let input_bytes = source.input_bytes;
            let reserved = plan_load_reservation(input_bytes);
            if !self.reserve(reserved) { continue; }
            let job = PendingPlan::new(reserved, loads);
            let cancelled = Arc::clone(&job.cancelled);
            let memory = job.memory.clone();
            self.pending.insert(index, job);
            let root = root.to_path_buf();
            let proxy = events.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("WWO city plan".into())
                .spawn(move || {
                    let result = Plan::open(&root, &source, input_bytes, reserved, &cancelled, memory.as_deref());
                    if let Some(memory) = &memory { memory.queued(result.as_ref().map_or(0, |plan| plan.bytes)); }
                    let _ =
                        proxy.send_event(HostEvent::CityPlan(catalogue_revision, index, result));
                })
            {
                let _ =
                    events.send_event(HostEvent::CityPlan(catalogue_revision, index, Err(error)));
            }
        }
        self.mesh.as_ref().filter(|(_, mesh)| !mesh.indices.is_empty()).map(|(revision, mesh)| PlanDraw {
            revision: *revision,
            mesh,
            replaces_survey_ink: self.wanted.iter().any(|&i| self.sources[i].replaces_survey_ink),
        })
    }
}

struct PlanFile {
    kind: CollectionType,
    crs: Option<IgnoredAny>,
    wwo: PlanIdentity,
    features: Vec<PlanFeature>,
}

#[derive(Clone, Copy)]
struct PlanDecoder<'a> {
    reserved: usize,
    buffer_bytes: usize,
    cancelled: &'a AtomicBool,
    memory: Option<&'a CityLoadMemory>,
}

impl<'de> DeserializeSeed<'de> for PlanDecoder<'_> {
    type Value = PlanFile;
    fn deserialize<D: serde::Deserializer<'de>>(self, decoder: D) -> Result<PlanFile, D::Error> {
        decoder.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for PlanDecoder<'_> {
    type Value = PlanFile;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a city plan feature collection")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<PlanFile, M::Error> {
        let (mut kind, mut crs, mut wwo, mut features) = (None, None, None, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "type" if kind.is_none() => kind = Some(map.next_value()?),
                "crs" if crs.is_none() => crs = Some(map.next_value()?),
                "wwo" if wwo.is_none() => wwo = Some(map.next_value()?),
                "features" if features.is_none() => {
                    let buffer_bytes = self.buffer_bytes + wwo.as_ref().map_or(0, |identity: &PlanIdentity| {
                        identity.city_id.capacity() + identity.transport_bytes()
                    });
                    features = Some(map.next_value_seed(FeatureDecoder(PlanDecoder { buffer_bytes, ..self }))?);
                }
                "type" => return Err(de::Error::duplicate_field("type")),
                "crs" => return Err(de::Error::duplicate_field("crs")),
                "wwo" => return Err(de::Error::duplicate_field("wwo")),
                "features" => return Err(de::Error::duplicate_field("features")),
                _ => { map.next_value::<IgnoredAny>()?; }
            }
        }
        Ok(PlanFile {
            kind: kind.ok_or_else(|| de::Error::missing_field("type"))?,
            crs: crs.flatten(),
            wwo: wwo.ok_or_else(|| de::Error::missing_field("wwo"))?,
            features: features.ok_or_else(|| de::Error::missing_field("features"))?,
        })
    }
}

struct FeatureDecoder<'a>(PlanDecoder<'a>);

impl<'de> DeserializeSeed<'de> for FeatureDecoder<'_> {
    type Value = Vec<PlanFeature>;
    fn deserialize<D: serde::Deserializer<'de>>(self, decoder: D) -> Result<Self::Value, D::Error> {
        decoder.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for FeatureDecoder<'_> {
    type Value = Vec<PlanFeature>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("city plan features within the load reservation")
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut rows: S) -> Result<Self::Value, S::Error> {
        let PlanDecoder { reserved, buffer_bytes, cancelled, memory } = self.0;
        let mut result = Vec::new();
        let mut payload_bytes = buffer_bytes;
        loop {
            check_cancelled(cancelled).map_err(de::Error::custom)?;
            let Some(row) = rows.next_element::<PlanFeature>()? else { break; };
            payload_bytes += row.payload_bytes();
            if result.len() == result.capacity() {
                let increment = (result.capacity() / 2).max(16);
                if payload_bytes + (result.capacity() + increment) * size_of::<PlanFeature>() > reserved {
                    return Err(de::Error::custom(plan_over_budget()));
                }
                result.try_reserve_exact(increment).map_err(de::Error::custom)?;
            }
            let occupied = payload_bytes + vec_bytes(&result);
            if occupied > reserved {
                return Err(de::Error::custom(plan_over_budget()));
            }
            if result.len() % 512 == 0 {
                if let Some(memory) = memory { memory.decode(occupied); }
            }
            result.push(row);
        }
        if let Some(memory) = memory { memory.decode(payload_bytes + vec_bytes(&result)); }
        Ok(result)
    }
}

#[derive(Deserialize)]
enum CollectionType {
    FeatureCollection,
}

#[derive(Deserialize)]
struct PlanIdentity {
    city_id: String,
    origin: Point,
    transport: Option<PlanTransport>,
    #[serde(default)]
    reserves: Vec<ReserveSite>,
}

#[derive(Clone, Copy, Deserialize)]
struct ReserveSite {
    parcel_id: ParcelId,
    point: Point,
    heading_degrees: f64,
    capacity_m2: u32,
}

#[derive(Clone, Copy)]
pub(crate) enum FacilityUse { Industrial(ConstructionPhase), Military }

pub(crate) struct FacilitySelection<'a> {
    pub(crate) id: &'a str,
    pub(crate) parcel: &'a CityParcel,
    pub(crate) kind: FacilityUse,
    pub(crate) damaged: bool,
}

struct Facility {
    replaces_survey_ink: bool,
    site: ReserveSite,
    area_m2: u32,
    use_: FacilityUse,
    damaged: bool,
}

fn active_facilities<'a>(world: &'a InitialWorld, plans: impl Iterator<Item = &'a Plan> + Clone + 'a,
    mode: crate::ui::Mode)
    -> impl Iterator<Item = (FacilitySelection<'a>, Facility)> + 'a
{
    use crate::ui::Mode;
    let industrial = world.construction_records()
        .filter(move |record| matches!(mode, Mode::Political | Mode::Economic) && record.phase().holds_parcel())
        .map(|record| (record.project.id.as_str(), &record.project.parcel, Some(record.project.footprint_m2),
            FacilityUse::Industrial(record.phase())));
    let military = world.military_reserve_uses()
        .filter(move |(_, row)| matches!(mode, Mode::Political | Mode::Military) && row.released.is_none())
        .map(|(id, row)| (id, &row.parcel, None, FacilityUse::Military));
    industrial.chain(military).filter_map(move |(id, parcel, area, kind)| {
        let plan = plans.clone().find(|plan| plan.city_id == parcel.city_id)?;
        let site = plan.reserves.iter().find(|site| site.parcel_id == parcel.parcel_id)?;
        let damaged = world.city_parcel_is_damaged(parcel);
        Some((FacilitySelection { id, parcel, kind, damaged },
            Facility { site: *site, area_m2: area.unwrap_or(site.capacity_m2), use_: kind,
                damaged, replaces_survey_ink: plan.replaces_survey_ink }))
    })
}

impl Facility {
    const BOUNDS: Bounds = [-0.5, -0.5, 0.5, 0.5];

    fn footprint(&self, [w, s, e, n]: Bounds) -> Quad {
        let [lon, lat] = self.site.point;
        let (sin, cos) = self.site.heading_degrees.to_radians().sin_cos();
        let side = f64::from(self.area_m2).sqrt();
        [[w, s], [e, s], [e, n], [w, n]].map(|[east, north]| [
            lon + side * (east * cos + north * sin) / (METRES_PER_DEGREE * lat.to_radians().cos().max(0.01)),
            lat + side * (north * cos - east * sin) / METRES_PER_DEGREE,
        ])
    }

    fn draw(&self, mesh: &mut Mesh, camera: &Camera, size: [u32; 2], opacity: f32, query_bytes: usize) -> io::Result<()> {
        let mut footprint = |bounds: [f64; 4], mut color: [u8; 4]| -> io::Result<()> {
            let projected = self.footprint(bounds).map(|point| camera.project(point, size).map(|p| p.map(|v| v as f32)));
            if let [Some(a), Some(b), Some(c), Some(d)] = projected {
                color[3] = (f32::from(color[3]) * opacity) as u8;
                if !quad_fits(mesh, query_bytes) { return Err(plan_over_budget()); }
                let start = mesh.vertices.len();
                mesh.shape(&[a,b,c,d], color);
                if self.replaces_survey_ink {
                    for vertex in &mut mesh.vertices[start..] { vertex.uv[0] = opacity; }
                }
            }
            Ok(())
        };
        footprint(Self::BOUNDS, [95,84,73,195])?;
        if self.damaged {
            footprint([-0.38,-0.35,0.0,0.12], [67,62,57,255])?;
            return footprint([0.10,0.17,0.39,0.37], [119,104,89,255]);
        }
        match self.use_ {
            FacilityUse::Military => {
                for south in [-0.36, 0.0, 0.27] { footprint([-0.38,south,0.38,south+0.13], [121,133,106,255])?; }
            }
            FacilityUse::Industrial(ConstructionPhase::Completed) => {
                footprint([-0.40,-0.33,0.37,0.18], [174,132,100,255])?;
                footprint([-0.40,0.22,-0.08,0.38], [126,111,99,255])?;
            }
            FacilityUse::Industrial(phase) => {
                let color = if phase == ConstructionPhase::Suspended { [130,127,119,255] } else { [204,172,119,255] };
                for west in [-0.36,-0.06,0.24] { footprint([west,-0.30,west+0.08,0.32], color)?; }
            }
        }
        Ok(())
    }
}

impl PlanIdentity {
    fn transport_bytes(&self) -> usize {
        vec_bytes(&self.reserves) + self.transport.as_ref().map_or(0, |transport| {
            vec_bytes(&transport.civilian_ports)
                + vec_bytes(&transport.network_nodes)
                + transport.civilian_ports.iter().chain(&transport.network_nodes)
                    .map(CivilianApproach::payload_bytes).sum::<usize>()
        })
    }
}

#[derive(Deserialize)]
struct PlanTransport {
    #[serde(default)]
    civilian_ports: Vec<CivilianApproach>,
    #[serde(default)]
    network_nodes: Vec<CivilianApproach>,
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CityTransportMode { Rail, Port, MainRoad, #[serde(other)] Other }

#[derive(Clone, Default, Deserialize)]
pub(crate) struct CivilianApproach {
    #[serde(rename = "id", alias = "node_id")]
    pub(crate) anchor_id: Option<String>,
    #[serde(alias = "segment_id")]
    pub(crate) network_segment_id: Option<String>,
    pub(crate) network_peer_port: Option<String>,
    pub(crate) mode: Option<CityTransportMode>,
    pub(crate) coordinate_role: Option<String>,
    #[serde(default)]
    pub(crate) prototype_only: bool,
}

impl CivilianApproach {
    fn payload_bytes(&self) -> usize {
        [&self.anchor_id, &self.network_segment_id, &self.network_peer_port, &self.coordinate_role]
            .into_iter().flatten().map(String::capacity).sum()
    }
}

#[derive(Deserialize)]
struct PlanFeature {
    #[serde(rename = "type")]
    kind: FeatureType,
    geometry: Geometry,
    properties: Properties,
}

impl PlanFeature {
    fn payload_bytes(&self) -> usize {
        let geometry = match &self.geometry {
            Geometry::LineString { coordinates } => vec_bytes(coordinates),
            Geometry::Polygon { coordinates } => vec_bytes(coordinates)
                + coordinates.iter().map(vec_bytes).sum::<usize>(),
            Geometry::MultiPolygon { coordinates } => vec_bytes(coordinates) + coordinates.iter().map(|polygon| {
                vec_bytes(polygon) + polygon.iter().map(vec_bytes).sum::<usize>()
            }).sum::<usize>(),
            Geometry::Other => 0,
        };
        let properties = &self.properties;
        geometry + vec_bytes(&properties.junctions) + map_bytes(&properties.building_runs)
            + properties.role.as_ref().map_or(0, String::capacity)
            + properties.street_id.as_ref().map_or(0, String::capacity)
            + properties.anchor_id.as_ref().map_or(0, String::capacity)
            + properties.building_runs.iter().map(|(face, runs)| {
                face.capacity() + vec_bytes(runs) + runs.iter().map(|run| run.2.capacity()).sum::<usize>()
            }).sum::<usize>()
    }
}

#[derive(Deserialize)]
enum FeatureType {
    Feature,
}

#[derive(Deserialize)]
struct Properties {
    kind: FeatureKind,
    width_m: Option<f64>,
    role: Option<String>,
    anchor_id: Option<String>,
    mode: Option<CityTransportMode>,
    access: Option<RoadAccess>,
    parcel_id: Option<ParcelId>,
    street_id: Option<String>,
    #[serde(default)]
    building_runs: HashMap<String, Vec<FileRun>>,
    #[serde(default)]
    junctions: Vec<Junction>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum RoadAccess {
    Civilian,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FeatureKind {
    Road,
    Block,
    Landuse,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Geometry {
    LineString {
        coordinates: Vec<Point>,
    },
    Polygon {
        coordinates: Vec<Ring>,
    },
    MultiPolygon {
        coordinates: Vec<Vec<Ring>>,
    },
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RoadRole {
    LayoutAxis,
    District,
    Local,
    TransportApproach,
}

struct Road {
    role: RoadRole,
    quads: Vec<Quad>,
    street: Option<Arc<str>>,
    junctions: Vec<Junction>,
    civilian_approach: Option<Box<CivilianApproach>>,
}

pub(crate) enum RoadReference<'a> {
    Street(&'a str),
    CivilianApproach(&'a CivilianApproach),
}

enum Feature {
    Road(Road),
    Parcel {
        quads: Vec<Quad>,
        id: Option<ParcelId>,
        draw: bool,
    },
}

pub(crate) struct Plan {
    reserves: Vec<ReserveSite>,
    replaces_survey_ink: bool,
    fringe: Option<crate::city_models::CityFringe>,
    pub(crate) city_id: String,
    longitude: f64,
    bounds: Option<Bounds>,
    features: Vec<Feature>,
    feature_bounds: Vec<Bounds>,
    word_bounds: Vec<Bounds>,
    cells: HashMap<Cell, Vec<usize>>,
    wide: Vec<usize>,
    parcels: HashMap<ParcelId, Vec<BuildingRun>>,
    streets: HashMap<Arc<str>, usize>,
    junctions: HashMap<Junction, Vec<usize>>,
    bytes: usize,
}

impl Plan {
    fn open(root: &Path, source: &PlanSource, input_bytes: usize, reserved: usize,
        cancelled: &AtomicBool, memory: Option<&CityLoadMemory>) -> io::Result<Self>
    {
        let file = &source.file;
        let PlanFile {
            kind: CollectionType::FeatureCollection,
            crs,
            wwo,
            features,
        } = read_json(&root.join(file), input_bytes, reserved, cancelled, memory)?;
        if crs.is_some() || wwo.city_id != source.city_id || !valid_point(wwo.origin) {
            return Err(invalid(format!(
                "Invalid city plan identity or coordinates in {file}"
            )));
        }

        let metadata_bytes = wwo.transport_bytes();
        let transport = wwo.transport;
        if wwo
            .reserves
            .iter()
            .any(|s| !valid_point(s.point) || !s.heading_degrees.is_finite())
        {
            return Err(invalid(format!("Invalid reserve in {file}")));
        }
        let mut reserves = wwo.reserves;
        reserves.retain(|s| s.capacity_m2 > 0);
        let mut plan = Self {
            reserves,
            city_id: wwo.city_id,
            replaces_survey_ink: source.replaces_survey_ink,
            fringe: source.fringe,
            longitude: wwo.origin[0],
            bounds: None,
            features: Vec::new(),
            feature_bounds: Vec::new(),
            word_bounds: Vec::new(),
            cells: HashMap::new(),
            wide: Vec::new(),
            parcels: HashMap::new(),
            streets: HashMap::new(),
            junctions: HashMap::new(),
            bytes: 0,
        };
        let features_storage = vec_bytes(&features);
        let mut occupied = features.iter().map(PlanFeature::payload_bytes).sum::<usize>()
            + features_storage + metadata_bytes;
        let decoded_bytes = occupied + plan.city_id.capacity();
        if decoded_bytes > reserved { return Err(plan_over_budget()); }
        if let Some(memory) = memory { memory.decode(decoded_bytes); }
        for (index, row) in features.into_iter().enumerate() {
            check_cancelled(cancelled)?;
            occupied -= row.payload_bytes();
            let PlanFeature {
                kind: FeatureType::Feature,
                geometry,
                properties,
            } = row;
            let invalid_feature =
                |error: io::Error| invalid(format!("{file}, feature {index}: {error}"));
            match (properties.kind, geometry) {
                (FeatureKind::Road, Geometry::LineString { coordinates }) => {
                    let mut road =
                        Road::new(coordinates, properties.width_m, properties.role.as_deref())
                            .map_err(&invalid_feature)?;
                    if road.role == RoadRole::TransportApproach {
                        let anchor_id = properties.anchor_id.filter(|id| !id.trim().is_empty());
                        let reference = transport.as_ref().zip(anchor_id.as_ref()).and_then(|(transport, id)| {
                            let references = if properties.mode.is_some() { &transport.network_nodes } else { &transport.civilian_ports };
                            let mut matches = references.iter()
                                .filter(|node| node.mode == properties.mode && node.anchor_id.as_ref() == Some(id));
                            let node = matches.next()?;
                            matches.next().is_none().then_some(node)
                        });
                        if let Some(reference) = reference {
                            road.civilian_approach = Some(Box::new(reference.clone()));
                        } else if matches!(properties.access, Some(RoadAccess::Civilian)) {
                            road.civilian_approach = Some(Box::new(CivilianApproach {
                                anchor_id, mode: properties.mode, ..CivilianApproach::default()
                            }));
                        }
                    }
                    if let Some(street) = properties.street_id {
                        let street: Arc<str> = street.into();
                        let index = plan.features.len();
                        if street.is_empty() || properties.junctions.len() > 2
                            || plan.streets.insert(street.clone(), index).is_some()
                        {
                            return Err(invalid_feature(invalid("Invalid or duplicate generated street")));
                        }
                        for &junction in &properties.junctions {
                            plan.junctions.entry(junction).or_default().push(index);
                        }
                        road.street = Some(street);
                        road.junctions = properties.junctions;
                    }
                    let bounds = plan.envelope(road.quads.iter().flatten().copied());
                    plan.insert(bounds, Feature::Road(road));
                }
                (kind @ (FeatureKind::Block | FeatureKind::Landuse), geometry) => {
                    let draw = matches!(kind, FeatureKind::Block);
                    let id = if properties.building_runs.is_empty() {
                        None
                    } else {
                        let id = properties.parcel_id.ok_or_else(|| invalid_feature(invalid("Missing parcel ID for building runs")))?;
                        let runs = read_building_runs(properties.building_runs, &source.pages).map_err(&invalid_feature)?;
                        if plan.parcels.insert(id, runs).is_some() {
                            return Err(invalid_feature(invalid("Duplicate generated parcel")));
                        }
                        Some(id)
                    };
                    if !draw && id.is_none() { continue; }
                    match geometry {
                        Geometry::Polygon { coordinates } => {
                            plan.insert_parcel(coordinates, id, draw).map_err(invalid_feature)?;
                        }
                        Geometry::MultiPolygon { coordinates } if !coordinates.is_empty() => {
                            for polygon in coordinates {
                                plan.insert_parcel(polygon, id, draw).map_err(&invalid_feature)?;
                            }
                        }
                        _ => return Err(invalid_feature(invalid("Wrong geometry for city parcel"))),
                    }
                }
                (FeatureKind::Other, _) => {}
                _ => return Err(invalid_feature(invalid("Wrong geometry for city feature"))),
            }
            if index % 512 == 0 {
                let used = plan.payload_bytes() + occupied;
                if used > reserved { return Err(plan_over_budget()); }
                if let Some(memory) = memory { memory.pack(used, used); }
            }
        }
        plan.bytes = plan.payload_bytes();
        if plan.bytes + features_storage + metadata_bytes > reserved { return Err(plan_over_budget()); }
        Ok(plan)
    }

    fn payload_bytes(&self) -> usize {
        size_of::<Self>() + self.city_id.capacity() + vec_bytes(&self.reserves)
            + vec_bytes(&self.features) + vec_bytes(&self.feature_bounds) + vec_bytes(&self.word_bounds)
            + vec_bytes(&self.wide) + map_bytes(&self.parcels)
            + map_bytes(&self.cells) + map_bytes(&self.streets) + map_bytes(&self.junctions)
            + self.cells.values().map(vec_bytes).sum::<usize>()
            + self.parcels.values().map(vec_bytes).sum::<usize>()
            + self.junctions.values().map(vec_bytes).sum::<usize>()
            + self.features.iter().map(|feature| match feature {
                Feature::Parcel { quads, .. } => vec_bytes(quads),
                Feature::Road(road) => vec_bytes(&road.quads) + vec_bytes(&road.junctions)
                    + road.street.as_ref().map_or(0, |street| street.len())
                    + road.civilian_approach.as_deref().map_or(0, |approach| {
                        size_of::<CivilianApproach>() + approach.payload_bytes()
                    }),
            }).sum::<usize>()
    }

    pub(crate) fn building(&self, id: BuildingId) -> Option<PageRow> {
        self.parcels.get(&id.parcel)?.iter().find_map(|run| {
            (run.face == id.face && (run.first..=run.last).contains(&id.lot)).then(|| PageRow {
                page: run.start.page,
                row: run.start.row + (id.lot - run.first),
            })
        })
    }

    pub(crate) fn buildings_at(&self, point: Point) -> impl Iterator<Item = BuildingId> + '_ {
        let [lon, lat] = point;
        self.visible([lon, lat, lon, lat]).filter_map(move |feature| match feature {
            Feature::Parcel { quads, id: Some(id), .. } if contains(quads, point) => Some(*id),
            _ => None,
        }).flat_map(move |parcel| self.parcels[&parcel].iter().flat_map(move |run| {
            (run.first..=run.last).map(move |lot| BuildingId { parcel, face: run.face, lot })
        }))
    }

    pub(crate) fn road_at(&self, point: Point) -> Option<RoadReference<'_>> {
        let [lon, lat] = point;
        let mut approach = None;
        for feature in self.visible([lon, lat, lon, lat]) {
            let Feature::Road(road) = feature else { continue; };
            if (road.street.is_some() || road.civilian_approach.is_some()) && contains(&road.quads, point) {
                if let Some(street) = road.street.as_deref() {
                    return Some(RoadReference::Street(street));
                }
                approach = approach.or(road.civilian_approach.as_deref());
            }
        }
        approach.map(RoadReference::CivilianApproach)
    }

    pub(crate) fn street_neighbours(&self, street: &str) -> Option<Vec<&str>> {
        let index = *self.streets.get(street)?;
        let Feature::Road(road) = &self.features[index] else { return None; };
        let mut adjacent: Vec<_> = road.junctions.iter().flat_map(|junction| &self.junctions[junction])
            .copied().filter(|&other| other != index).collect();
        adjacent.sort_unstable();
        adjacent.dedup();
        Some(adjacent.into_iter().filter_map(|other| match &self.features[other] {
            Feature::Road(road) => road.street.as_deref(),
            _ => None,
        }).collect())
    }

    fn visible(&self, bounds: Bounds) -> impl Iterator<Item = &Feature> {
        let mut ids = Vec::new();
        self.visit_views(bounds, |view| self.visit_cell_candidates(view, |id| ids.push(id)));
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().map(|id| &self.features[id])
    }

    /// Map a wrapped WGS84 viewport into the plan's local longitude intervals.
    fn visit_views(&self, [west, south, east, north]: Bounds, mut visit: impl FnMut(Bounds)) {
        if valid_point([west, south]) && valid_point([east, north]) && south <= north {
            let start = relative_longitude(west, self.longitude);
            let width = longitude_width(west, east);
            for offset in [-360., 0., 360.] {
                let view = [start + offset, south, start + offset + width, north];
                if self.bounds.is_some_and(|bounds| intersects(view, bounds)) {
                    visit(view);
                }
            }
        }
    }

    fn mesh_visibility(&self, bounds: Bounds) -> Vec<u64> {
        let mut visible = vec![0; self.word_bounds.len()];
        self.visit_views(bounds, |view| {
            for (word, (&extent, bits)) in self.word_bounds.iter().zip(&mut visible).enumerate() {
                if !intersects(view, extent) { continue; }
                let start = word * FEATURES_PER_WORD;
                let count = (self.features.len() - start).min(FEATURES_PER_WORD);
                if view[0] <= extent[0] && view[1] <= extent[1]
                    && view[2] >= extent[2] && view[3] >= extent[3]
                {
                    *bits |= u64::MAX >> (FEATURES_PER_WORD - count);
                    continue;
                }
                for (bit, &envelope) in self.feature_bounds[start..start + count].iter().enumerate() {
                    if intersects(view, envelope) { *bits |= 1 << bit; }
                }
            }
        });
        visible
    }

    fn append(
        &self,
        mesh: &mut Mesh,
        camera: &Camera,
        size: [u32; 2],
        visibility: &[u64],
        geographic: bool,
        opacity: f32,
        blocks: bool,
        cancelled: &AtomicBool,
        memory: Option<&CityLoadMemory>,
        query_bytes: usize,
    ) -> io::Result<()> {
        let ordered = visibility.iter().enumerate().flat_map(|(word, &bits)| {
            let mut remaining = bits;
            std::iter::from_fn(move || {
                if remaining == 0 { return None; }
                let bit = remaining.trailing_zeros() as usize;
                remaining &= remaining - 1;
                Some(word * FEATURES_PER_WORD + bit)
            })
        });
        for id in ordered {
            check_cancelled(cancelled)?;
            let (quads, mut color) = match &self.features[id] {
                Feature::Parcel { quads, draw: true, .. } if blocks => (
                    quads,
                    if geographic {
                        [133, 116, 98, 78]
                    } else {
                        [128, 118, 108, 38]
                    },
                ),
                Feature::Road(road) if !blocks => (
                    &road.quads,
                    match road.role {
                        RoadRole::LayoutAxis => [165, 141, 111, 164],
                        RoadRole::District => [158, 140, 119, 112],
                        RoadRole::Local | RoadRole::TransportApproach if geographic => {
                            [162, 147, 128, 90]
                        }
                        _ => continue,
                    },
                ),
                _ => continue,
            };
            color[3] = (f32::from(color[3]) * opacity).round() as u8;
            if color[3] == 0 {
                continue;
            }
            for quad in quads {
                let [Some(a), Some(b), Some(c), Some(d)] =
                    quad.map(|point| camera.project(point, size))
                else {
                    continue;
                };
                let projected = [a, b, c, d];
                if (0..2).any(|axis| {
                    projected.iter().all(|point| point[axis] < 0.)
                        || projected
                            .iter()
                            .all(|point| point[axis] > f64::from(size[axis]))
                }) {
                    continue;
                }
                if !quad_fits(mesh, query_bytes) { return Err(plan_over_budget()); }
                let start = mesh.vertices.len();
                mesh.shape(
                    &projected.map(|point| point.map(|value| value as f32)),
                    color,
                );
                if let Some(fringe) = self.fringe.filter(|_| blocks) {
                    let fade = camera::smooth(5., 20., camera.mpp);
                    for (vertex, point) in mesh.vertices[start..].iter_mut().zip(quad) {
                        let coverage = 1. - (1. - fringe.coverage(*point)) * fade;
                        vertex.color[3] = (f64::from(color[3]) * coverage).round() as u8;
                    }
                }
                if self.replaces_survey_ink {
                    for vertex in &mut mesh.vertices[start..] { vertex.uv[0] = opacity; }
                }
            }
            if let Some(memory) = memory {
                let bytes = query_bytes + mesh_bytes(mesh);
                memory.pack(bytes, bytes);
            }
        }
        Ok(())
    }

    fn visit_cell_candidates(&self, view: Bounds, visit: impl FnMut(usize)) {
        let cells = cell_bounds(view);
        if cell_count(cells) >= self.cells.len() as i64 {
            self.feature_bounds.iter().enumerate()
                .filter_map(|(id, &bounds)| intersects(view, bounds).then_some(id))
                .for_each(visit);
            return;
        }
        let [west, south, east, north] = cells;
        let candidates = (south..=north)
            .flat_map(|y| (west..=east).filter_map(move |x| self.cells.get(&(x, y))))
            .flatten()
            .chain(&self.wide);
        candidates.copied().filter(|&id| intersects(view, self.feature_bounds[id]))
            .for_each(visit);
    }

    fn insert_parcel(&mut self, coordinates: Vec<Ring>, id: Option<ParcelId>, draw: bool) -> io::Result<()> {
        let (shell, holes) = coordinates
            .split_first()
            .ok_or_else(|| invalid("Missing polygon shell"))?;
        if coordinates.iter().map(Vec::len).sum::<usize>() > MAX_BLOCK_VERTICES {
            return Err(invalid("Too many vertices in city block polygon"));
        }
        let bounds = self.ring_bounds(shell)?;
        for hole in holes {
            let inside = self.ring_bounds(hole)?;
            if union(bounds, inside) != bounds {
                return Err(invalid("Polygon hole lies outside its shell bounds"));
            }
        }
        let quads = block_quads(&coordinates, self.longitude)?;
        self.insert(bounds, Feature::Parcel { quads, id, draw });
        Ok(())
    }

    fn ring_bounds(&self, ring: &[Point]) -> io::Result<Bounds> {
        if ring.len() < 4 || ring.first() != ring.last() || ring.iter().any(|&p| !valid_point(p)) {
            return Err(invalid("Expected a closed WGS84 polygon ring"));
        }
        let [x0, y0] = ring[0];
        let local = |[x, y]: Point| [relative_longitude(x, x0), y - y0];
        let area: f64 = ring
            .windows(2)
            .map(|pair| {
                let [ax, ay] = local(pair[0]);
                let [bx, by] = local(pair[1]);
                ax * by - bx * ay
            })
            .sum();
        if area == 0. {
            return Err(invalid("Polygon ring has zero signed area"));
        }
        Ok(self.envelope(ring.iter().copied()))
    }

    fn envelope(&self, points: impl Iterator<Item = Point>) -> Bounds {
        points
            .map(|[x, y]| {
                let x = relative_longitude(x, self.longitude);
                [x, y, x, y]
            })
            .reduce(union)
            .unwrap()
    }

    fn insert(&mut self, bounds: Bounds, feature: Feature) {
        let id = self.features.len();
        self.bounds = Some(self.bounds.map_or(bounds, |extent| union(extent, bounds)));
        self.features.push(feature);
        self.feature_bounds.push(bounds);
        if id % FEATURES_PER_WORD == 0 {
            self.word_bounds.push(bounds);
        } else if let Some(extent) = self.word_bounds.last_mut() {
            *extent = union(*extent, bounds);
        }
        let cells = cell_bounds(bounds);
        if cell_count(cells) > MAX_FEATURE_CELLS {
            self.wide.push(id);
            return;
        }
        let [west, south, east, north] = cells;
        for y in south..=north {
            for x in west..=east {
                self.cells.entry((x, y)).or_default().push(id);
            }
        }
    }
}

impl Road {
    fn new(centreline: Vec<Point>, width_m: Option<f64>, role: Option<&str>) -> io::Result<Self> {
        let width_m = width_m
            .filter(|width| width.is_finite() && *width > 0.)
            .ok_or_else(|| invalid("Expected a positive road width in metres"))?;
        let role = match role {
            Some("layout_axis") => RoadRole::LayoutAxis,
            Some("district") => RoadRole::District,
            Some("local") => RoadRole::Local,
            Some("transport_approach") => RoadRole::TransportApproach,
            _ => return Err(invalid("Unknown city road role")),
        };
        if centreline.len() < 2 || centreline.iter().any(|&point| !valid_point(point)) {
            return Err(invalid("Expected a WGS84 road line"));
        }
        let quads = centreline
            .windows(2)
            .map(|pair| road_quad(pair[0], pair[1], width_m))
            .collect::<io::Result<_>>()?;
        Ok(Self { role, quads, street: None, junctions: Vec::new(), civilian_approach: None })
    }
}

fn read_building_runs(files: HashMap<String, Vec<FileRun>>, pages: &HashMap<String, (usize, usize)>) -> io::Result<Vec<BuildingRun>> {
    let mut runs = Vec::new();
    for (face, mut entries) in files {
        let face = match face.as_str() {
            "service" => BuildingFace::Service,
            "0" | "1" | "2" | "3" => BuildingFace::Frontage(face.as_bytes()[0] - b'0'),
            _ => return Err(invalid("Unknown building frontage side")),
        };
        let mut next = 0;
        entries.sort_unstable_by_key(|entry| entry.0);
        for FileRun(first, last, file, row) in entries {
            let &(page, count) = pages.get(&file).ok_or_else(|| invalid(format!("Unknown WCB page {file}")))?;
            if first < next || last < first || row >= count || last - first >= count - row || last == usize::MAX {
                return Err(invalid("Invalid building run range"));
            }
            next = last + 1;
            runs.push(BuildingRun { face, first, last, start: PageRow { page, row } });
        }
    }
    Ok(runs)
}

fn contains(quads: &[Quad], [lon, lat]: Point) -> bool {
    quads.iter().any(|quad| {
        let corners = quad.map(|[x, y]| [relative_longitude(x, lon), y - lat]);
        let sides = (0..4).map(|index| {
            let [x, y] = corners[index];
            let [a, b] = corners[(index + 1) % 4];
            x * b - a * y
        });
        sides.clone().all(|side| side >= 0.) || sides.into_iter().all(|side| side <= 0.)
    })
}

fn view_bounds(camera: &Camera, size: [u32; 2], padding_pixels: f64) -> Bounds {
    let center = size.map(|px| f64::from(px) * 0.5);
    let Some(center) = camera.vector(center, size) else {
        return [-180., -90., 180., 90.];
    };
    let [lon, lat] = camera::geographic(center);
    let radius = camera.extent(size, padding_pixels);
    let degrees = radius.to_degrees();
    let south = (lat - degrees).max(-90.);
    let north = (lat + degrees).min(90.);
    if south == -90. || north == 90. {
        return [-180., south, 180., north];
    }
    let width = (radius.sin() / lat.to_radians().cos())
        .clamp(-1., 1.)
        .asin()
        .to_degrees();
    [
        relative_longitude(lon - width, 0.),
        south,
        relative_longitude(lon + width, 0.),
        north,
    ]
}

fn block_quads(rings: &[Ring], longitude: f64) -> io::Result<Vec<Quad>> {
    let mut levels: Vec<_> = rings.iter().flatten().map(|point| point[1]).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let edges: Vec<_> = rings
        .iter()
        .flat_map(|ring| ring.windows(2))
        .filter(|edge| edge[0][1] != edge[1][1])
        .map(|edge| [edge[0], edge[1]].map(|[lon, lat]| [relative_longitude(lon, longitude), lat]))
        .collect();
    let mut quads = Vec::new();
    let mut crossings = Vec::new();
    for band in levels.windows(2) {
        let [south, north] = [band[0], band[1]];
        crossings.clear();
        // Crossing pairs fill the exterior and leave interior rings empty,
        // regardless of ring orientation.
        for &[[x0, y0], [x1, y1]] in &edges {
            if y0.min(y1) > south || y0.max(y1) < north {
                continue;
            }
            let x_at = |y| {
                if y == y0 {
                    x0
                } else if y == y1 {
                    x1
                } else {
                    x0 + (y - y0) * (x1 - x0) / (y1 - y0)
                }
            };
            crossings.push([x_at(south), x_at(north)]);
        }
        crossings.sort_unstable_by(|a, b| (a[0] + a[1]).total_cmp(&(b[0] + b[1])));
        if crossings.len() % 2 != 0 {
            return Err(invalid("Unpaired intersections in city block polygon"));
        }
        let wrap = |x| relative_longitude(x + longitude, 0.);
        for pair in crossings.chunks_exact(2) {
            let [[left_s, left_n], [right_s, right_n]] = [pair[0], pair[1]];
            if left_s > right_s || left_n > right_n {
                return Err(invalid("Crossing edges in city block polygon"));
            }
            quads.push([
                [wrap(left_s), south],
                [wrap(right_s), south],
                [wrap(right_n), north],
                [wrap(left_n), north],
            ]);
        }
    }
    Ok(quads)
}

fn road_quad(a: Point, b: Point, width_m: f64) -> io::Result<[Point; 4]> {
    let lon_metres = METRES_PER_DEGREE * ((a[1] + b[1]) * 0.5).to_radians().cos();
    let east = relative_longitude(b[0], a[0]) * lon_metres;
    let north = (b[1] - a[1]) * METRES_PER_DEGREE;
    let length = east.hypot(north);
    if lon_metres < 0.001 || length < 0.001 {
        return Err(invalid("Road segment is degenerate or lies at the pole"));
    }
    let half_width = width_m * 0.5;
    let offset = [
        -north / length * half_width / lon_metres,
        east / length * half_width / METRES_PER_DEGREE,
    ];
    let corner = |[lon, lat]: [f64; 2], sign: f64| {
        [
            relative_longitude(lon + sign * offset[0], 0.),
            lat + sign * offset[1],
        ]
    };
    let quad = [corner(a, 1.), corner(b, 1.), corner(b, -1.), corner(a, -1.)];
    if quad.iter().any(|&point| !valid_point(point)) || offset[0].abs() >= 180. {
        return Err(invalid("Road width extends outside WGS84 bounds"));
    }
    Ok(quad)
}

fn check_filename(file: &str) -> io::Result<()> {
    if !file.ends_with(".geojson")
        || !file
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return Err(invalid(format!("Invalid city plan filename {file}")));
    }
    Ok(())
}

fn valid_point([lon, lat]: Point) -> bool {
    (-180. ..=180.).contains(&lon) && (-90. ..=90.).contains(&lat)
}

fn relative_longitude(lon: f64, origin: f64) -> f64 {
    (lon - origin + 180.).rem_euclid(360.) - 180.
}

fn longitude_width(west: f64, east: f64) -> f64 {
    if west <= east {
        east - west
    } else {
        360. + east - west
    }
}

fn building_extent(building_bounds: impl Iterator<Item = Bounds>) -> Option<Bounds> {
    // WCB pages are local. Their sorted endpoints can span 360° at the antimeridian.
    let mut pages = building_bounds.map(|[west, south, east, north]| {
        if east - west > 180. {
            [east, south, west, north]
        } else {
            [west, south, east, north]
        }
    });
    let first = pages.next()?;
    let origin = first[0] + longitude_width(first[0], first[2]) * 0.5;
    let unwrap = |[west, south, east, north]: [f64; 4]| {
        let start = origin + relative_longitude(west, origin);
        [start, south, start + longitude_width(west, east), north]
    };
    Some(pages.map(unwrap).fold(unwrap(first), union))
}

fn intersects_wgs84(a: Bounds, b: Bounds) -> bool {
    a[1] <= b[3]
        && b[1] <= a[3]
        && ((b[0] - a[0]).rem_euclid(360.) <= longitude_width(a[0], a[2])
            || (a[0] - b[0]).rem_euclid(360.) <= longitude_width(b[0], b[2]))
}

fn union(a: Bounds, b: Bounds) -> Bounds {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

fn intersects(a: Bounds, b: Bounds) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

fn cell_bounds(bounds: Bounds) -> [i32; 4] {
    bounds.map(|degree| (degree / CELL_DEGREES).floor() as i32)
}

fn cell_count([west, south, east, north]: [i32; 4]) -> i64 {
    i64::from(east - west + 1) * i64::from(north - south + 1)
}

fn vec_bytes<T>(rows: &Vec<T>) -> usize {
    rows.capacity() * size_of::<T>()
}

fn map_bytes<K, V>(rows: &HashMap<K, V>) -> usize {
    rows.capacity() * (size_of::<(K, V)>() + 1)
}

fn mesh_bytes(mesh: &Mesh) -> usize {
    vec_bytes(&mesh.vertices) + vec_bytes(&mesh.indices)
}

fn quad_fits(mesh: &Mesh, query_bytes: usize) -> bool {
    fn growth<T>(rows: &Vec<T>, count: usize) -> usize {
        let needed = rows.len() + count;
        if needed <= rows.capacity() { return rows.capacity() * size_of::<T>(); }
        needed.max(rows.capacity() * 2) * size_of::<T>()
    }
    query_bytes + growth(&mesh.vertices, 4) + growth(&mesh.indices, 6) <= PLAN_MESH_BYTES
}

fn plan_over_budget() -> io::Error {
    invalid("City plan exceeds its CPU memory reservation")
}

fn check_cancelled(cancelled: &AtomicBool) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "City plan no longer requested"));
    }
    Ok(())
}

fn build_plan_mesh(plans: &[Arc<Plan>], facilities: &[Facility], camera: &Camera, size: [u32; 2], geographic: bool, roads: bool,
    opacity: f32, cancelled: &AtomicBool, memory: Option<&CityLoadMemory>) -> io::Result<Mesh>
{
    let mut mesh = Mesh::default();
    let bounds = view_bounds(camera, size, 2.);
    let mut visible = Vec::with_capacity(plans.len());
    let mut query_bytes = vec_bytes(&visible);
    for plan in plans {
        check_cancelled(cancelled)?;
        let started = memory.map(|_| Instant::now());
        let visibility = plan.mesh_visibility(bounds);
        if let Some((memory, started)) = memory.zip(started) {
            memory.record_query(started.elapsed());
        }
        query_bytes += vec_bytes(&visibility);
        if let Some(memory) = memory { memory.pack(query_bytes, query_bytes); }
        visible.push(visibility);
    }
    // The synthetic parcel and layout-axis ink forms a bright orthogonal
    // lattice at street scale. Keep selection, facilities and surveyed roads.
    let layout_opacity = opacity * camera::smooth(68.,115.,camera.mpp) as f32;
    // Reuse one visibility query while drawing all blocks before any roads.
    for blocks in [true, false] {
        if layout_opacity == 0. || (!blocks && !roads) { continue; }
        for (plan, visibility) in plans.iter().zip(&visible) {
            check_cancelled(cancelled)?;
            plan.append(&mut mesh, camera, size, visibility, geographic, layout_opacity, blocks,
                cancelled, memory, query_bytes)?;
        }
    }
    for facility in facilities {
        check_cancelled(cancelled)?;
        facility.draw(&mut mesh, camera, size, opacity, query_bytes)?;
    }
    Ok(mesh)
}

fn plan_load_reservation(input_bytes: usize) -> usize {
    let decode = input_bytes * 3 + 4 * 1024 * 1024;
    (decode + read_buffer_bytes(input_bytes)).min(CPU_PLAN_BUDGET - PLAN_MESH_BYTES)
}

fn read_buffer_bytes(input_bytes: usize) -> usize {
    if input_bytes <= BUFFERED_PLAN_LIMIT { input_bytes } else { STREAM_BUFFER_BYTES }
}

fn plan_input_bytes(path: &Path) -> io::Result<usize> {
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() || metadata.len() > PLAN_BYTES as u64 {
        return Err(invalid(format!("Expected a file of at most {PLAN_BYTES} bytes at {}", path.display())));
    }
    Ok(metadata.len() as usize)
}

fn read_json(path: &Path, limit: usize, reserved: usize, cancelled: &AtomicBool,
    memory: Option<&CityLoadMemory>) -> io::Result<PlanFile> {
    check_cancelled(cancelled)?;
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return Err(invalid(format!(
            "Expected a file of at most {limit} bytes at {}",
            path.display()
        )));
    }
    let size = metadata.len() as usize;
    let buffer_bytes = read_buffer_bytes(size);
    let decoder = PlanDecoder { reserved, buffer_bytes, cancelled, memory };
    let decode_error = |error| invalid(format!("{}: {error}", path.display()));
    if let Some(memory) = memory { memory.decode(buffer_bytes); }
    if size > BUFFERED_PLAN_LIMIT {
        let mut input = file.take(size as u64 + 1);
        let reader = io::BufReader::with_capacity(buffer_bytes, &mut input);
        let mut json = serde_json::Deserializer::from_reader(reader);
        let plan = decoder.deserialize(&mut json).map_err(decode_error)?;
        json.end().map_err(decode_error)?;
        if input.limit() != 1 { return Err(invalid(format!("{} changed while reading", path.display()))); }
        return Ok(plan);
    }
    let mut bytes = vec![0; size];
    for chunk in bytes.chunks_mut(64 * 1024) {
        check_cancelled(cancelled)?;
        file.read_exact(chunk)?;
    }
    if file.read(&mut [0; 1])? != 0 { return Err(invalid(format!("{} changed while reading", path.display()))); }
    check_cancelled(cancelled)?;
    let mut json = serde_json::Deserializer::from_slice(&bytes);
    let plan = decoder.deserialize(&mut json).map_err(decode_error)?;
    json.end().map_err(decode_error)?;
    Ok(plan)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_plan_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("wwo_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_test_plan(path: &Path, reserves_json: &str) {
        let payload = format!(
            r#"{{
  "type": "FeatureCollection",
  "wwo": {{
    "city_id": "test-city",
    "origin": [0.1, 49.5],
    "reserves": {reserves_json}
  }},
  "features": []
}}"#
        );
        std::fs::write(path, payload).unwrap();
    }

    #[test]
    fn zero_capacity_reserve_is_filtered_while_invalid_coords_fail() {
        let dir = test_plan_dir("city_plan_reserves");
        let file = "sample.geojson";
        let path = dir.join(file);
        write_test_plan(
            &path,
            r#"[
              {"parcel_id": [1, 0], "point": [0.1, 49.5], "heading_degrees": 90.0, "capacity_m2": 0},
              {"parcel_id": [2, 0], "point": [0.11, 49.5], "heading_degrees": 45.0, "capacity_m2": 120}
            ]"#,
        );
        let source = PlanSource {
            replaces_survey_ink: false,
            fringe: None,
            city_id: "test-city".into(),
            file: file.into(),
            extent: PlanExtent::Geometry([0.0, 49.0, 1.0, 50.0]),
            pages: Arc::new(HashMap::new()),
            input_bytes: plan_input_bytes(&path).unwrap(),
        };
        let cancelled = AtomicBool::new(false);
        let plan = Plan::open(
            &dir,
            &source,
            source.input_bytes,
            plan_load_reservation(source.input_bytes),
            &cancelled,
            None,
        )
        .expect("zero-capacity reserve placeholder should be filtered cleanly");
        assert_eq!(plan.reserves.len(), 1);
        assert_eq!(plan.reserves[0].parcel_id, [2, 0]);

        write_test_plan(
            &path,
            r#"[{"parcel_id": [3, 0], "point": [999.0, 49.5], "heading_degrees": 90.0, "capacity_m2": 120}]"#,
        );
        let err = Plan::open(
            &dir,
            &source,
            source.input_bytes,
            plan_load_reservation(source.input_bytes),
            &cancelled,
            None,
        )
        .err()
        .expect("out-of-range coordinate reserve must still fail");
        assert!(err.to_string().contains("Invalid reserve"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
