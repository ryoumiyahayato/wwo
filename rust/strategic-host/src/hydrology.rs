use crate::{
    camera::{dot, frame, smooth, Camera, EARTH, V3},
    overlay::Mesh,
};
use std::{
    collections::{HashMap, HashSet},
    f64::consts::FRAC_PI_2,
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use wwo_map_lab::diagnostics::{Diagnostic, DiagnosticReport};

use wwo_map_lab::water_geometry::{
    page_point_class, page_point_is_water, valid_water_page, WaterGeometry, MAX_PAGE_BYTES, WATER_COLUMNS, WATER_ROWS, WATER_PAGES,
};
// Detailed water stays in a single bounded store. Backends with a smaller
// storage binding limit retain the same page selection and fallback.
const WATER_BUFFER_BYTES: u32 = 12 * 1024 * 1024;
pub const WATER_MPP: f64 = 4200.;
const WATER_PREFETCH_MPP: f64 = 5000.;
const WATER_PREFETCH: f64 = 320.;
const WATER_VIEW_MARGIN: f64 = 96.;
const HANDOFF: Duration = Duration::from_millis(80);
const HANDOFF_TICK_LIMIT: u32 = 1 << 30;
const WATER_BATCH: usize = 32;

struct WaterPage {
    index: usize,
    axis: V3,
    radius: f64,
    latitude_bands: Option<[(V3, f64); 4]>,
    range: std::ops::Range<u64>,
}

// Large military views can cover more mixed QWG pages than fit on the GPU.
// Sample only those pages on a worker, using the same archive and camera.
// One unused bit per existing screen sample carries this dry-ground mask.
struct GridView {
    camera: Camera,
    size: [u32; 2],
    revision: u64,
}

struct GridCoverage {
    view: GridView,
    dry: Vec<u8>,
}

impl GridCoverage {
    fn matches(&self, camera: &Camera, size: [u32; 2], revision: u64) -> bool {
        self.view.camera == *camera && self.view.size == size && self.view.revision == revision
    }

    fn draw_page(&mut self, index: usize, axis: V3, radius: f64,
                 land: impl Fn([f64; 2]) -> io::Result<bool>) -> io::Result<()> {
        let camera = &self.view.camera;
        let size = self.view.size;
        // Maximum stretch on a hemisphere in the regional projection is π/2.
        let projection = camera.point_projection(size);
        let mut pad = (radius * FRAC_PI_2 * EARTH / camera.mpp).ceil() + 1.;
        let center = if let Some(p) = projection.project(axis) { p } else {
            // Only the rim of a page whose centre is behind the horizon
            // can be visible. Bound it from the closest point on the limb.
            let [x, y, z] = projection.axes.map(|v| dot(v, axis));
            if z < -radius.sin() { return Ok(()); }
            let edge = (1. + projection.blend * (FRAC_PI_2 - 1.)) * EARTH / camera.mpp / x.hypot(y);
            pad *= 2.;
            [projection.center[0] + x * edge, projection.center[1] - y * edge * projection.pitch_cos]
        };
        let range = |i: usize| (center[i]-pad).floor() as u32..size[i].min((center[i]+pad).ceil() as u32);
        let stride = size[0].next_multiple_of(4) as usize;
        for y in range(1) {
            for x in range(0) {
                let Some(v) = camera.vector([x as f64 + 0.5, y as f64 + 0.5], size) else { continue; };
                let point = crate::camera::geographic(v);
                let col = ((point[0] + 180.).rem_euclid(360.) * WATER_COLUMNS as f64 / 360.) as usize;
                let row = ((90. - point[1]) * WATER_ROWS as f64 / 180.) as usize;
                if row * WATER_COLUMNS + col == index && land(point)? {
                    self.dry[y as usize * stride + x as usize] = 0x80;
                }
            }
        }
        Ok(())
    }

    fn dry_at(&self, point: [f64; 2]) -> Option<bool> {
        let size = self.view.size;
        let [x, y] = self.view.camera.project(point, size)?;
        if x < 0. || y < 0. || x >= size[0] as f64 || y >= size[1] as f64 { return None; }
        self.dry.get(y as usize * size[0].next_multiple_of(4) as usize + x as usize).map(|&b| b != 0)
    }
}

#[derive(Default)]
struct GridCache {
    path: std::path::PathBuf,
    overflow: Vec<usize>,
    worker: Option<mpsc::Sender<GridRequest>>,
    active: bool,
    deferred: bool,
    result: Option<GridCoverage>,
    pending: Option<mpsc::Receiver<io::Result<GridCoverage>>>,
}

struct GridRequest {
    view: GridView,
    pages: Vec<(usize, V3, f64)>,
    reply: mpsc::Sender<io::Result<GridCoverage>>,
}

impl GridRequest {
    fn sample(self, water: &WaterGeometry) {
        let size = self.view.size;
        let mut mask = GridCoverage { view: self.view,
            dry: vec![0; size[0].next_multiple_of(4) as usize * size[1] as usize] };
        let result = self.pages.into_iter().try_for_each(|(index, axis, radius)|
            mask.draw_page(index, axis, radius, |p|water.point_is_land(p)));
        let _ = self.reply.send(result.map(|_| mask));
    }
}

// One bit per 1/32 page (~4.9 km at the equator). Keep this independent of
// evictable shoreline detail. A pan never needs to read an overview twice.
type LakeMask = [u32; 32];
type WaterBatch = Vec<(usize, io::Result<(Vec<u32>, Option<LakeMask>)>)>;

struct WaterRead {
    index: usize,
    range: std::ops::Range<u64>,
    detail: bool,
    overview: bool,
}

fn lake_mask(page: &[u32]) -> io::Result<LakeMask> {
    let mut mask = [0; 32];
    for (y, row) in mask.iter_mut().enumerate() {
        for x in 0..32 {
            let q = [(x as f64 + 0.5) / 32., (y as f64 + 0.5) / 32.];
            if page_point_class(page, q).ok_or_else(|| io::Error::other("无效的水域几何页"))? == 3 {
                *row |= 1 << x;
            }
        }
    }
    Ok(mask)
}

// A large lake has uniform inland cells. Include adjacent mixed pages for
// its banks, even if only a sliver of the lake crosses the page boundary.
fn near_lake(file: &mut fs::File, index: usize, offsets: &[u64], known: &mut [Option<bool>]) -> io::Result<bool> {
    let (x, y) = (index % WATER_COLUMNS, index / WATER_COLUMNS);
    for row in y.saturating_sub(1)..=(y + 1).min(WATER_ROWS - 1) {
        for col in [x, (x + 1) % WATER_COLUMNS, (x + WATER_COLUMNS - 1) % WATER_COLUMNS] {
            let i = row * WATER_COLUMNS + col;
            if known[i].is_none() {
                let mut header = [0u32; 64];
                file.seek(SeekFrom::Start(offsets[i]))?;
                file.read_exact(bytemuck::cast_slice_mut(&mut header))?;
                known[i] = Some(header.contains(&3u32.to_le()));
            }
            if known[i] == Some(true) { return Ok(true); }
        }
    }
    Ok(false)
}

struct ResidentWaterPage {
    used: Instant,
    words: Vec<u32>,
}

struct WaterSelection {
    center: V3,
    ahead: V3,
    east: V3,
    radius: f64,
    mpp: f64,
    size: [u32; 2],
}

struct WaterViewport {
    axis: V3,
    axes: [V3; 3],
    origin: [f64; 2],
    size: [u32; 2],
    radius: f64,
    pixel_scale: f64,
    pitch: f64,
    blend: f64,
}

impl WaterViewport {
    fn priority(&self, page: &WaterPage) -> u8 {
        let coarse = self.cap_priority(page.axis, page.radius);
        if coarse == 0 { return 0; }
        page.latitude_bands.as_ref().map_or(coarse, |bands| {
            bands.iter().map(|&(axis, radius)| self.cap_priority(axis, radius))
                .max().unwrap_or(0)
        })
    }

    fn cap_priority(&self, axis: V3, radius: f64) -> u8 {
        if dot(self.axis, axis) < (self.radius + radius).cos() {
            return 0;
        }
        let [x, y, z] = self.axes.map(|direction| dot(direction, axis));
        let radial = x.hypot(y);
        let angle = radial.atan2(z);
        let furthest = angle + radius;
        if furthest >= FRAC_PI_2 {
            return 2;
        }
        let factor = if self.blend > 0. && radial > 1e-12 {
            1. - self.blend + self.blend * angle / radial
        } else { 1. };
        let screen = [self.origin[0] + x * factor * self.pixel_scale,
                      self.origin[1] - y * factor * self.pixel_scale * self.pitch];
        // Bound the projected page by its angular cap, including regional stretch.
        let stretch = if self.blend > 0. && furthest > 1e-12 {
            1. - self.blend + self.blend * furthest / furthest.sin()
        } else { 1. };
        let pad = radius * stretch * self.pixel_scale;
        let outside_x = (-screen[0]).max(screen[0] - f64::from(self.size[0])) - pad;
        let outside_y = (-screen[1]).max(screen[1] - f64::from(self.size[1])) - pad * self.pitch;
        let outside = outside_x.max(outside_y);
        if outside <= 0. { 2 } else if outside <= WATER_VIEW_MARGIN { 1 } else { 0 }
    }
}

pub struct WaterPages {
    grid: GridCache,
    lake_masks: HashMap<usize, Option<LakeMask>>,
    lake_wanted: Vec<usize>,
    lake_offsets: Vec<u32>,
    lake_inflight: bool,
    classes: Vec<u32>,
    table: Vec<u32>,
    pages: Vec<WaterPage>,
    desired: Vec<(usize, bool)>,
    viewport: Option<WaterViewport>,
    resident: HashMap<usize, ResidentWaterPage>,
    used_words: usize,
    capacity_words: usize,
    request: mpsc::Sender<Vec<WaterRead>>,
    ready: mpsc::Receiver<WaterBatch>,
    unavailable: HashSet<usize>,
    inflight: bool,
    selection: Option<WaterSelection>,
    previous_view: Option<(V3, Instant)>,
    epoch: Instant,
    handoff_until: Instant,
    revision: u64,
    pub upload: WaterUpload,
}

#[derive(Clone, Copy, Default, serde::Serialize)]
pub struct WaterUpload {
    pages: usize,
    bytes: usize,
    repacked: bool,
    evicted: usize,
}

pub fn water_buffer(device: &wgpu::Device, enabled: bool) -> wgpu::Buffer {
    let limits = device.limits();
    let capacity = limits.max_storage_buffer_binding_size.min(WATER_BUFFER_BYTES);
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Viewport water geometry"),
        size: if enabled { u64::from(capacity) } else { 4 },
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn water_cap(lon: f64, lat: f64, half_width: f64, half_height: f64) -> (V3, f64) {
    let axis = frame([lon, lat])[2];
    let radius = [-half_height, half_height].into_iter()
        .map(|dy| dot(axis, frame([lon + half_width, lat + dy])[2]).clamp(-1., 1.).acos())
        .fold(0., f64::max);
    (axis, radius)
}

// Reorder only complete XOR edges in a validated QWG band. Each group
// starts with the highest upper endpoint. The other lower endpoints remain
// sorted, including across groups. The CPU point query uses the same triples.
fn order_water_edges(words: &mut [u32]) -> io::Result<()> {
    let mut cells: Vec<_> = words[..64].iter().copied().filter(|&v| v > 3)
        .map(|v| v as usize - 4).collect();
    cells.sort_unstable();
    cells.dedup();
    // No header may be overwritten while processing a different cell.
    if cells.windows(2).any(|pair| pair[0] + words[pair[0] + 9] as usize > pair[1]) {
        return Err(io::Error::other("Overlapping QWG cell records"));
    }
    for at in cells {
        for band in 1..=8 {
            let start = at + words[at + band] as usize;
            let end = at + words[at + band + 1] as usize;
            let edges: &mut [[u32; 3]] = bytemuck::cast_slice_mut(&mut words[start..end]);
            edges.sort_unstable_by_key(|e| e[0] >> 16);
            for group in edges.chunks_mut(16) {
                let highest = group.iter().enumerate().max_by_key(|(_, e)| e[1] >> 16).unwrap().0;
                group[..=highest].rotate_right(1);
            }
        }
    }
    Ok(())
}

impl WaterPages {
    pub fn grid_water_at(&self, camera: &Camera, size: [u32; 2], point: [f64; 2]) -> Option<bool> {
        self.point_is_water(point).or_else(|| {
            let mask = self.grid.result.as_ref().filter(|m|m.matches(camera, size, self.revision))?;
            mask.dry_at(point).map(|dry| !dry)
        })
    }

    pub fn update_grid(&mut self, camera: &Camera, size: [u32; 2], enabled: bool, moving: bool) -> io::Result<()> {
        self.grid.active = enabled && !self.grid.overflow.is_empty();
        self.grid.deferred = self.grid.active && moving;
        if !self.grid.active || moving { return Ok(()); }
        if let Some(rx) = &self.grid.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.grid.pending = None;
                    self.grid.result = Some(result?);
                }
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => return Err(io::Error::other("军格水陆分片读取中断")),
            }
        }
        if self.inflight || self.grid.result.as_ref().is_some_and(|m| m.matches(camera, size, self.revision)) {
            return Ok(());
        }
        let Some(viewport) = &self.viewport else { return Ok(()); };
        let missing: Vec<_> = self.grid.overflow.iter().map(|&i| &self.pages[i])
            .filter(|p| viewport.priority(p) == 2 && !self.resident.contains_key(&p.index))
            .map(|p| (p.index, p.axis, p.radius)).collect();
        let view = GridView { camera: camera.clone(), size, revision: self.revision };
        if missing.is_empty() {
            self.grid.result = Some(GridCoverage { view, dry: Vec::new() });
            return Ok(());
        }
        // One lazy worker, one job in flight. Obsolete views are discarded
        // without ever publishing their screen coordinates to the GPU.
        if self.grid.worker.is_none() {
            let path = self.grid.path.clone();
            let (sender, jobs) = mpsc::channel::<GridRequest>();
            std::thread::Builder::new().name("WWO military QWG".into()).spawn(move || {
                let water = WaterGeometry::open(&path);
                for job in jobs {
                    match &water {
                        Ok(water) => job.sample(water),
                        Err(e) => { let _ = job.reply.send(Err(io::Error::new(e.kind(), e.to_string()))); }
                    }
                }
            })?;
            self.grid.worker = Some(sender);
        }
        let (tx, rx) = mpsc::channel();
        self.grid.worker.as_ref().unwrap().send(GridRequest { view, pages: missing, reply: tx })
            .map_err(|_|io::Error::other("军格水陆分片读取中断"))?;
        self.grid.pending = Some(rx);
        Ok(())
    }

    pub fn grid_mask(&self, camera: &Camera, size: [u32; 2]) -> Option<&[u8]> {
        if !self.grid.active { return None; }
        self.grid.result.as_ref().filter(|m| !m.dry.is_empty() && m.matches(camera, size, self.revision))
            .map(|m| m.dry.as_slice())
    }

    pub fn point_is_water(&self, point: [f64; 2]) -> Option<bool> {
        self.sample_water(point, false)
    }

    pub fn political_water_at(&self, point: [f64; 2]) -> Option<bool> {
        self.sample_water(point, true)
    }

    fn sample_water(&self, [lon, lat]: [f64; 2], overview: bool) -> Option<bool> {
        let x = ((lon as f32 / 360. + 0.5).rem_euclid(1.)).min(0.99999994) * WATER_COLUMNS as f32;
        let y = (0.5 - lat as f32 / 180.).clamp(0., 0.99999994) * WATER_ROWS as f32;
        let key = y as usize * WATER_COLUMNS + x as usize;
        let global = *self.classes.get(key)?;
        if global != 0 {
            return Some(global > 1);
        }

        let (u, v) = (x.fract(), (1. - y.fract()).min(0.99999994));
        if let Some(page) = self.resident.get(&key) {
            return page_point_is_water(&page.words[1..], [f64::from(u), f64::from(v)]);
        }
        // Never use a generalised political pixel for a military or transport query.
        if !overview || self.selection.as_ref()?.mpp < crate::flag_territory::FLAG_START_MPP {
            return None;
        }
        let mask = self.lake_masks.get(&key)?.as_ref()?;
        (mask[(v * 32.) as usize] & (1 << (u * 32.) as usize) != 0).then_some(true)
    }

    pub fn open(path: &Path, queue: &wgpu::Queue, buffer: &wgpu::Buffer) -> io::Result<Self> {
        let mut file = fs::File::open(path)?;
        let length = file.metadata()?.len();
        let mut header = vec![0; 8 + (WATER_PAGES + 1) * 8];
        file.read_exact(&mut header)?;
        let mut classes = vec![0; WATER_PAGES];
        file.read_exact(&mut classes)?;
        let offsets: Vec<_> = header[8..]
            .chunks_exact(8)
            .map(|offset| u64::from_le_bytes(offset.try_into().unwrap()))
            .collect();
        if &header[..8] != b"WWOWAT01"
            || offsets[0] != (header.len() + classes.len()) as u64
            || offsets[WATER_PAGES] != length
            || classes.iter().enumerate().any(|(index, &class)| {
                let size = offsets[index + 1].checked_sub(offsets[index]);
                !matches!((class, size), (1..=3, Some(0)))
                    && !(class == 0
                        && size.is_some_and(|bytes| {
                            (256..=MAX_PAGE_BYTES).contains(&bytes) && bytes % 4 == 0
                        }))
            })
        {
            return Err(io::Error::other("无效的 WGS84 水域几何页表"));
        }
        let step = 360. / WATER_COLUMNS as f64;
        let pages: Vec<_> = classes
            .iter()
            .enumerate()
            .filter_map(|(index, &class)| {
                if class != 0 {
                    return None;
                }
                let lon = (index % WATER_COLUMNS) as f64 * step - 180. + step * 0.5;
                let lat = 90. - ((index / WATER_COLUMNS) as f64 + 0.5) * step;
                let half = step * 0.5;
                let (axis, radius) = water_cap(lon, lat, half, half);
                // At high latitudes a page is much narrower east-west.
                // One spherical cap overestimates visibility around its sides.
                let latitude_bands = (lat.abs() > 60.).then(|| {
                    std::array::from_fn(|i| water_cap(lon, lat + (i as f64 - 1.5) * step / 4., half, half / 4.))
                });
                Some(WaterPage {
                    index,
                    axis,
                    radius,
                    latitude_bands,
                    range: offsets[index]..offsets[index + 1],
                })
            })
            .collect();
        let classes: Vec<u32> = classes.into_iter().map(u32::from).collect();
        queue.write_buffer(buffer, 0, bytemuck::cast_slice(&classes));
        // The last directory indexes one immutable mask per mixed page.
        // The detail allocator can compact its own span without moving these.
        let end = (buffer.size() / 4) as usize;
        let capacity_words = end.checked_sub(WATER_PAGES + pages.len() * 32)
            .filter(|&n| n > WATER_PAGES + MAX_PAGE_BYTES as usize / 4)
            .ok_or_else(|| io::Error::other("水域几何缓冲区不足"))?;
        let mut lake_offsets = vec![0u32; WATER_PAGES];
        for (i, page) in pages.iter().enumerate() {
            lake_offsets[page.index] = (capacity_words + i * 32) as u32;
        }
        queue.write_buffer(buffer, ((end - WATER_PAGES) * 4) as u64, bytemuck::cast_slice(&lake_offsets));
        let mut known: Vec<_> = classes.iter().map(|&c| (c != 0).then_some(c == 3)).collect();
        let (request, work) = mpsc::channel::<Vec<WaterRead>>();
        let (done, ready) = mpsc::channel();
        let source = path.to_owned();
        std::thread::Builder::new()
            .name("WWO water pages".into())
            .spawn(move || {
                while let Ok(pages) = work.recv() {
                    let result = pages
                        .into_iter()
                        .map(|WaterRead { index, range, detail, overview }| {
                            let result = (|| {
                                if !detail && !near_lake(&mut file, index, &offsets, &mut known)? {
                                    return Ok((Vec::new(), Some([0; 32])));
                                }
                                let mut words =
                                    vec![0u32; 1 + ((range.end - range.start) / 4) as usize];
                                file.seek(SeekFrom::Start(range.start))?;
                                file.read_exact(bytemuck::cast_slice_mut(&mut words[1..]))?;
                                words
                                    .iter_mut()
                                    .for_each(|word| *word = u32::from_le(*word));
                                if !valid_water_page(&words[1..]) {
                                    return Err(io::Error::other("无效的水域几何页"));
                                }
                                known[index] = Some(words[1..65].contains(&3));
                                let mask = overview.then(|| lake_mask(&words[1..])).transpose()?;
                                if detail { order_water_edges(&mut words[1..])?; }
                                else { words = Vec::new(); }
                                Ok((words, mask))
                            })();
                            let result = result.map_err(|error| {
                                Diagnostic::error("QWG_PAGE_LOAD_FAILED", "hydrology", "runtime.load",
                                    "全球水陆边界分片不可用，无法继续显示地图。", error)
                                    .with_path(&source)
                                    .with_record(format!("pages[{index}]"))
                                    .with_dependency("QWG water geometry").into_io()
                            });
                            (index, result)
                        })
                        .collect();
                    if done.send(result).is_err() {
                        break;
                    }
                }
            })?;
        let epoch = Instant::now();
        Ok(Self {
            grid: GridCache { path: path.to_owned(), ..Default::default() },
            lake_masks: HashMap::new(),
            lake_wanted: Vec::new(),
            lake_offsets,
            lake_inflight: false,
            table: classes.clone(),
            classes,
            pages,
            desired: Vec::new(),
            viewport: None,
            resident: HashMap::new(),
            used_words: WATER_PAGES,
            capacity_words,
            request,
            ready,
            unavailable: HashSet::new(),
            inflight: false,
            selection: None,
            previous_view: None,
            epoch,
            handoff_until: epoch,
            revision: 0,
            upload: WaterUpload::default(),
        })
    }

    pub fn update(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        camera: &Camera,
        size: [u32; 2],
        now: Instant,
    ) -> io::Result<()> {
        self.upload = WaterUpload::default();
        self.select(camera, size, now);
        if camera.mpp < WATER_PREFETCH_MPP {
            // A page prefetched outside the viewport has stamp 0. Start its
            // normal handoff when it first enters the visible footprint,
            // rather than exposing a hard rectangular water/land transition.
            let stamp = self.tick(now);
            let mut activated = false;
            for &(i, visible) in &self.desired {
                if !visible {
                    continue;
                }
                let key = self.pages[i].index;
                if let Some(page) = self.resident.get_mut(&key) {
                    page.used = now;
                    if page.words[0] == 0 && stamp != 0 {
                        page.words[0] = stamp;
                        queue.write_buffer(
                            buffer,
                            u64::from(self.table[key]) * 4,
                            bytemuck::bytes_of(&stamp),
                        );
                        activated = true;
                    }
                }
            }
            if activated {
                self.revision += 1;
                self.handoff_until = now + HANDOFF;
            }
        }

        if let Ok(results) = self.ready.try_recv() {
            self.inflight = false;
            self.lake_inflight = false;
            let stamp = self.tick(now);
            let mut touches_view = false;
            let mut failures = DiagnosticReport::new("hydrology.stream");
            let arrivals: Vec<_> = results
                .into_iter()
                .filter_map(|(key, result)| match result {
                    Ok((mut words, mask)) => {
                        if let Some(rows) = mask {
                            let wet = rows.iter().any(|&row| row != 0);
                            if wet {
                                queue.write_buffer(buffer, u64::from(self.lake_offsets[key]) * 4, bytemuck::cast_slice(&rows));
                                self.upload.bytes += std::mem::size_of::<LakeMask>();
                                self.revision += 1;
                            }
                            self.lake_masks.insert(key, wet.then_some(rows));
                        }
                        if words.is_empty() { return None; }
                        let visible = self
                            .desired
                            .iter()
                            .any(|&(i, visible)| visible && self.pages[i].index == key);
                        touches_view |= visible;
                        // Keep off-screen prefetches resident after a reversal.
                        // Their handoff stamp starts when the page first becomes visible.
                        words[0] = if visible { stamp } else { 0 };
                        Some((key, words))
                    }
                    Err(error) => {
                        self.unavailable.insert(key);
                        failures.extend(DiagnosticReport::from_error("hydrology.stream", &error).diagnostics);
                        None
                    }
                })
                .collect();
            if !failures.is_empty() { return Err(failures.into_io()); }
            if !arrivals.is_empty() {
                self.publish(queue, buffer, arrivals);
                if touches_view {
                    self.revision += 1;
                    self.handoff_until = now + HANDOFF;
                } else if self.upload.evicted != 0 {
                    // A rejected page may still have been sampled by this view.
                    self.revision += 1;
                }
            }
        }
        if !self.inflight && !self.lake_inflight {
            let pending: Vec<_> = self
                .desired
                .iter()
                .map(|&(i, _)| &self.pages[i])
                .filter(|page| {
                    !self.resident.contains_key(&page.index)
                        && !self.unavailable.contains(&page.index)
                })
                .take(WATER_BATCH)
                .map(|page| WaterRead { index: page.index, range: page.range.clone(),
                    detail: true, overview: !self.lake_masks.contains_key(&page.index) })
                .collect();
            self.inflight = !pending.is_empty() && self.request.send(pending).is_ok();
            if !self.inflight && !self.lake_wanted.is_empty() {
                // The camera may have reselected a page while its previous
                // request was in flight. Skip that page before any disk I/O.
                let pending: Vec<_> = std::iter::from_fn(|| self.lake_wanted.pop()).filter_map(|i| {
                    let page = &self.pages[i];
                    (!self.lake_masks.contains_key(&page.index)).then(|| WaterRead {
                        index: page.index, range: page.range.clone(), detail: false, overview: true,
                    })
                }).take(WATER_BATCH * 4).collect();
                self.lake_inflight = !pending.is_empty() && self.request.send(pending).is_ok();
            }
        }
        Ok(())
    }

    fn select(&mut self, camera: &Camera, size: [u32; 2], now: Instant) {
        let center = size.map(|value| f64::from(value) * 0.5);
        let (axes, origin) = camera.projection(size);
        let axis = camera.vector(center, size).unwrap_or(axes[2]);
        let mut ahead = axis;
        if let Some((previous, time)) = self.previous_view.replace((axis, now)) {
            let elapsed = now.saturating_duration_since(time).as_secs_f64();
            if let Some(point) = camera.project_vec(previous, size) {
                let dx = center[0] - point[0];
                let dy = center[1] - point[1];
                let distance = dx.hypot(dy);
                if elapsed > 0. && elapsed < 0.25 && distance > 0.1 && distance < 170. {
                    let lead = (0.14 / elapsed).min(490. / distance);
                    ahead = camera
                        .vector([center[0] + dx * lead, center[1] + dy * lead], size)
                        .unwrap_or(axis);
                }
            }
        }
        let offset = (origin[0] - center[0]).hypot((origin[1] - center[1]) / camera.pitch().cos());
        // Include selection slack so prefetch-only uploads cannot alter the current raster.
        let viewport = WaterViewport {
            axis, axes, origin, size,
            radius: camera.extent(size, offset + WATER_VIEW_MARGIN),
            pixel_scale: EARTH / camera.mpp,
            pitch: camera.pitch().cos(),
            blend: camera.blend(),
        };
        let radius = camera.extent(size, offset + WATER_PREFETCH);
        let slack = (camera.mpp * 48. / EARTH).cos();
        let ahead_slack = (camera.mpp * 110. / EARTH).cos();
        let roll_slack = (48. / center[0].hypot(center[1]).max(48.)).cos();
        if self.selection.as_ref().is_some_and(|previous| {
            previous.size == size
                && (previous.mpp < WATER_PREFETCH_MPP) == (camera.mpp < WATER_PREFETCH_MPP)
                && (previous.mpp < crate::flag_territory::FLAG_START_MPP) == (camera.mpp < crate::flag_territory::FLAG_START_MPP)
                && dot(previous.center, axis) >= slack
                && dot(previous.ahead, ahead) >= ahead_slack
                && dot(previous.east, axes[0]) >= roll_slack
                && (radius - previous.radius).abs() <= camera.mpp * 40. / EARTH
                && (previous.mpp / camera.mpp - 1.).abs() <= 0.10
        }) {
            // Camera movement inside the selection slack can still expose a
            // prefetched page. Refresh visibility without a global reselect.
            for (i, visible) in &mut self.desired {
                *visible = viewport.priority(&self.pages[*i]) > 0;
            }
            self.viewport = Some(viewport);
            return;
        }
        self.selection = Some(WaterSelection {
            center: axis,
            ahead,
            east: axes[0],
            radius,
            mpp: camera.mpp,
            size,
        });
        let mut nearby: Vec<_> = self
            .pages
            .iter()
            .enumerate()
            .filter_map(|(i, page)| {
                let center = dot(axis, page.axis);
                let lead = dot(ahead, page.axis);
                (center.max(lead) >= (radius + page.radius).cos()).then(|| {
                    let priority = viewport.priority(page);
                    (i, priority, if priority > 0 { center } else { lead.max(center) })
                })
            })
            .collect();
        nearby.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)));
        self.desired.clear();
        self.grid.overflow.clear();
        self.lake_wanted.clear();
        let mut budget = self.capacity_words - WATER_PAGES;
        for (i, priority, _) in nearby {
            let visible = priority > 0;
            let page = &self.pages[i];
            let words = 1 + ((page.range.end - page.range.start) / 4) as usize;
            if camera.mpp < WATER_PREFETCH_MPP && words <= budget {
                budget -= words;
                self.desired.push((i, visible));
            } else if visible {
                if camera.mpp < WATER_PREFETCH_MPP { self.grid.overflow.push(i); }
                if camera.mpp >= crate::flag_territory::FLAG_START_MPP && !self.lake_masks.contains_key(&page.index) {
                    self.lake_wanted.push(i);
                }
            }
        }
        self.lake_wanted.reverse();
        self.viewport = Some(viewport);
    }

    fn publish(
        &mut self,
        queue: &wgpu::Queue,
        buffer: &wgpu::Buffer,
        mut arrivals: Vec<(usize, Vec<u32>)>,
    ) {
        let wanted: HashSet<_> = self.desired.iter().map(|&(i, _)| self.pages[i].index).collect();
        // A read started before a pan must not displace visible shorelines.
        arrivals.retain(|(key, _)| wanted.contains(key) && !self.resident.contains_key(key));
        if arrivals.is_empty() { return; }
        let added: usize = arrivals.iter().map(|(_, words)| words.len()).sum();
        let mut live = WATER_PAGES + added + self.resident.values().map(|p| p.words.len()).sum::<usize>();
        let mut cold: Vec<_> = self.resident.iter().filter(|(key, _)| !wanted.contains(*key))
            .map(|(&key, page)| (page.used, key)).collect();
        cold.sort_unstable();
        // Keep a short tail for reversing direction. Both limits apply even
        // when previously freed spans leave holes below the high-water mark.
        for (_, key) in cold {
            if live <= self.capacity_words && self.resident.len() + arrivals.len() <= wanted.len() + 4 { break; }
            live -= self.resident.remove(&key).unwrap().words.len();
            self.table[key] = self.classes[key];
            self.upload.evicted += 1;
        }
        if self.upload.evicted == 0 && self.used_words + added <= self.capacity_words {
            for (key, words) in arrivals {
                self.write_page(queue, buffer, key, self.used_words, words);
            }
        } else {
            let mut spans: Vec<_> = self.resident.iter().map(|(&key, page)| {
                let offset = self.table[key] as usize;
                (offset, offset + page.words.len(), key)
            }).collect();
            spans.sort_unstable();
            let mut end = WATER_PAGES;
            let mut free = Vec::new();
            for &(start, next, _) in &spans {
                if start > end { free.push(end..start); }
                end = next;
            }
            free.push(end..self.capacity_words);
            self.used_words = end;
            arrivals.sort_unstable_by_key(|(key, words)| (std::cmp::Reverse(words.len()), *key));
            let offsets: Option<Vec<_>> = arrivals.iter()
                .map(|(_, words)| allocate_span(&mut free, words.len()))
                .collect();
            if let Some(offsets) = offsets {
                for ((key, words), offset) in arrivals.into_iter().zip(offsets) {
                    self.write_page(queue, buffer, key, offset, words);
                }
            } else {
                // Only fragmentation requires moving selected pages. Preserve
                // their address order and upload only the ones that move.
                self.upload.repacked = true;
                self.used_words = WATER_PAGES;
                for (offset, _, key) in spans {
                    let page = &self.resident[&key];
                    if self.used_words != offset {
                        self.table[key] = self.used_words as u32;
                        queue.write_buffer(buffer, (self.used_words * 4) as u64, bytemuck::cast_slice(&page.words));
                        self.upload.bytes += page.words.len() * 4;
                    }
                    self.used_words += page.words.len();
                }
                for (key, words) in arrivals {
                    self.write_page(queue, buffer, key, self.used_words, words);
                }
            }
        }
        self.upload.bytes += WATER_PAGES * 4;
        queue.write_buffer(buffer, 0, bytemuck::cast_slice(&self.table));
    }

    fn write_page(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer,
                  key: usize, offset: usize, words: Vec<u32>) {
        self.table[key] = offset as u32;
        queue.write_buffer(buffer, (offset * 4) as u64, bytemuck::cast_slice(&words));
        self.used_words = self.used_words.max(offset + words.len());
        self.upload.bytes += words.len() * 4;
        self.upload.pages += 1;
        self.resident.insert(key, ResidentWaterPage { words, used: Instant::now() });
    }

    pub fn cached_pages(&self) -> usize { self.resident.len() }

    fn tick(&self, now: Instant) -> u32 {
        let elapsed = now.saturating_duration_since(self.epoch).as_millis() / 4 + 1;
        if elapsed < u128::from(HANDOFF_TICK_LIMIT) {
            elapsed as u32
        } else {
            0
        }
    }

    pub fn shader_clock(&self, now: Instant) -> u32 {
        let tick = self.tick(now);
        if tick == 0 { HANDOFF_TICK_LIMIT } else { tick }
    }

    pub fn jump_pending(&self) -> bool {
        // Grid coverage can only advance in the draw that follows the jump.
        self.inflight || self.handoff_active()
    }

    // A page's broad selection cap can start its handoff far outside
    // the chart. Only dry colour can use the tighter geographic bounds.
    pub(crate) fn dry_ground_ready(&self, camera: &Camera, size: [u32; 2], now: Instant) -> bool {
        if self.inflight { return false; }
        if now >= self.handoff_until { return true; }
        let Some(view) = &self.viewport else { return false; };
        let clock = self.tick(now);
        if clock == 0 || self.lake_inflight || self.upload.evicted != 0 || self.upload.repacked
            || (WATER_COLUMNS, WATER_ROWS) != (256, 128)
            || view.size != size || view.pixel_scale != EARTH / camera.mpp
            || view.pitch != camera.pitch().cos() || view.blend != 1.
            || (view.axes, view.origin) != camera.projection(size) {
            return false;
        }
        let Some(cap) = crate::terrain::DryGroundCap::new(camera, size, view.axis) else { return false; };
        // Include pages that left the selection ring during the handoff.
        // Zero marks a prefetch. Include the twentieth tick as the 80 ms
        // deadline can fall anywhere inside its quantized clock interval.
        let mut found = false;
        for (&index, page) in &self.resident {
            let Some(&stamp) = page.words.first() else { return false; };
            if stamp > clock || index >= WATER_PAGES { return false; }
            if stamp == 0 || clock - stamp > 20 { continue; }
            let key = crate::terrain::Key(7, (index % WATER_COLUMNS) as u32, (index / WATER_COLUMNS) as u32);
            if cap.intersects(key) { return false; }
            found = true;
        }
        found
    }

    pub fn pending(&self) -> bool {
        self.jump_pending() || self.lake_inflight || self.grid.deferred ||
            (self.grid.active && self.grid.pending.is_some())
    }

    pub fn handoff_active(&self) -> bool {
        Instant::now() < self.handoff_until
    }

    pub fn status(&self) -> ([usize; 2], [usize; 2]) {
        let mut loaded = [0; 2];
        let mut wanted = [0; 2];
        for &(index, visible) in &self.desired {
            let ready = usize::from(self.resident.contains_key(&self.pages[index].index));
            wanted[0] += 1;
            loaded[0] += ready;
            if visible {
                wanted[1] += 1;
                loaded[1] += ready;
            }
        }
        (loaded, wanted)
    }

    pub fn missing_view_pages_outside_budget(&self) -> usize {
        let Some(viewport) = &self.viewport else { return 0; };
        let desired: HashSet<_> = self.desired.iter().map(|&(index, _)| index).collect();
        // Observation only. A reused selection keeps its admission order, while
        // a rejected page can enter or leave the current screen.
        self.pages.iter().enumerate()
            .filter(|&(index, page)| !desired.contains(&index)
                && !self.resident.contains_key(&page.index)
                && viewport.priority(page) == 2)
            .count()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

fn allocate_span(free: &mut [std::ops::Range<usize>], words: usize) -> Option<usize> {
    let span = free.iter_mut().filter(|span| span.len() >= words).min_by_key(|span| span.len())?;
    let offset = span.start;
    span.start += words;
    Some(offset)
}

#[cfg(test)]
mod water_page_tests {
    use super::*;

    #[test]
    fn military_grid_overflow_uses_screen_centers_and_rejects_stale_views() {
        let size = [19, 11];
        let center = [14.4, 38.4];
        let mut camera = Camera::new(size);
        camera.axes = frame(center);
        camera.mpp = 1480.;
        let mut coverage = GridCoverage {
            view: GridView { camera: camera.clone(), size, revision: 3 },
            dry: vec![0; 20 * 11],
        };
        let (axis, radius) = water_cap(14.765625, 38.671875, 0.703125, 0.703125);
        coverage.draw_page(36 * WATER_COLUMNS + 138, axis, radius, |p| Ok(p[0] < center[0])).unwrap();
        for (x, dry) in [(0, true), (7, true), (11, false), (18, false)] {
            let point = crate::camera::geographic(camera.vector([x as f64 + 0.5, 5.5], size).unwrap());
            assert_eq!(coverage.dry_at(point), Some(dry));
            assert_eq!(coverage.dry[5 * 20 + x], if dry { 0x80 } else { 0 });
        }
        assert!(coverage.matches(&camera, size, 3));
        assert!(!coverage.matches(&camera, size, 4));
        assert!(!coverage.matches(&camera, [20, 11], 3));
        camera.mpp += 0.1;
        assert!(!coverage.matches(&camera, size, 3));
    }

    #[test]
    fn rejected_water_page_is_counted_when_reused_view_reaches_it() {
        let capacity_words = 9 * 1024 * 1024;
        let size = [640, 400];
        let mut camera = Camera::new(size);
        camera.axes = frame([0., 0.]);
        camera.mpp = 1000.;
        let pages = vec![
            WaterPage {
                index: 3,
                axis: camera.vector([320., 200.], size).unwrap(),
                radius: 1e-8,
                latitude_bands: None,
                range: 0..4 * (capacity_words - WATER_PAGES - 1) as u64,
            },
            WaterPage {
                index: 4,
                axis: camera.vector([654., 200.], size).unwrap(),
                radius: 1e-8,
                latitude_bands: None,
                range: 0..256,
            },
        ];
        let now = Instant::now();
        let mut water = WaterPages {
            grid: GridCache::default(),
            lake_masks: HashMap::new(),
            lake_wanted: Vec::new(),
            lake_offsets: Vec::new(),
            lake_inflight: false,
            classes: Vec::new(),
            table: Vec::new(),
            pages,
            desired: Vec::new(),
            viewport: None,
            resident: HashMap::new(),
            used_words: WATER_PAGES,
            capacity_words,
            request: mpsc::channel().0,
            ready: mpsc::channel().1,
            unavailable: HashSet::new(),
            inflight: false,
            selection: None,
            previous_view: None,
            epoch: now,
            handoff_until: now,
            revision: 0,
            upload: WaterUpload::default(),
        };

        water.select(&camera, size, now);
        let selection_center = water.selection.as_ref().unwrap().center;
        assert_eq!(water.missing_view_pages_outside_budget(), 0);
        assert_eq!(water.status(), ([0, 0], [1, 1]));

        camera.axes = frame([0.2, 0.]);
        water.select(&camera, size, now);
        assert_eq!(water.selection.as_ref().unwrap().center, selection_center);
        assert_eq!(water.missing_view_pages_outside_budget(), 1);
        assert_eq!(water.grid.overflow, vec![1]);
        water.update_grid(&camera, size, true, true).unwrap();
        assert!(water.grid.worker.is_none() && water.grid.deferred);
        assert!(water.pending() && !water.jump_pending());
        water.grid.deferred = false;
        let (_sender, receiver) = mpsc::channel();
        water.grid.pending = Some(receiver);
        assert!(water.pending() && !water.jump_pending());
        water.inflight = true;
        assert!(water.jump_pending());
        water.inflight = false;
        water.grid.pending = None;
        water.update_grid(&camera, size, false, false).unwrap();
        assert!(water.grid.worker.is_none() && !water.grid.deferred);

        camera.axes = frame([0., 0.]);
        water.select(&camera, size, now);
        assert_eq!(water.selection.as_ref().unwrap().center, selection_center);
        assert_eq!(water.missing_view_pages_outside_budget(), 0);
    }
}

const CELL: f64 = 1.;
const COLUMNS: usize = 360;
const ROWS: usize = 180;
const START_MPP: f64 = 650.;
const END_MPP: f64 = 1450.;
const ROUND_END_MPP: f64 = 165.;
const ROUND_LIMIT: usize = 384;

type Segment = [[f32; 3]; 2];

// Only the screen symbol changes. Keep the original legs for crossing
// rejection even if a preceding corner on this reach has been rounded.
type ProjectedLeg = [[f64; 2]; 2];

fn round_river_joins(
    mesh: &mut Mesh,
    legs: &[ProjectedLeg],
    view: RiverView,
    width: f32,
    color: [u8; 4],
) {
    let pitch = view.pitch.cos();
    let [w, h] = view.size.map(f64::from);
    // Bound both the crossing search and the extra quads. Fade before
    // dropping to the original shader joins in a dense or regional view.
    let gain = (1. - smooth(95., ROUND_END_MPP, view.mpp))
        * (1. - smooth(192., ROUND_LIMIT as f64, legs.len() as f64));
    for i in 1..legs.len() {
        let start = 4 * i;
        // Excess side magnitude survives the endpoint veto only for a
        // consecutive same-cell, same-reach pair with an exact shared node.
        if mesh.vertices[start].uv[0] <= 1. {
            continue;
        }
        let [[x, y], [bx, by]] = legs[i];
        let [ax, ay] = legs[i - 1][0];
        let (px, py) = (x - ax, y - ay);
        let (dx, dy) = (bx - x, by - y);
        let a = px.hypot(py / pitch);
        let b = dx.hypot(dy / pitch);
        let cosine = (px * dx + py * dy / (pitch * pitch)) / (a * b);
        // Undo pitch before distinguishing grid diagonals from reversals.
        if !(-0.025..0.97).contains(&cosine) {
            continue;
        }
        let edge = x.min(w - x).min(y).min(h - y);
        let run = (0.42 * a.min(b)).min(220. / view.mpp)
            * gain * smooth(0., 12., edge);
        let incoming = [px * run / a, py * run / a];
        let outgoing = [dx * run / b, dy * run / b];
        let short = incoming[0].hypot(incoming[1]).min(outgoing[0].hypot(outgoing[1]));
        if short < 1.15 {
            continue;
        }
        // The entire quadratic stays inside this box. Conservatively keep
        // the source join if any other visible leg can cross it, including
        // one from another cell without a node at the intersection.
        let margin = 0.5 * f64::from(width);
        let left = x + (-incoming[0]).min(outgoing[0]).min(0.) - margin;
        let right = x + (-incoming[0]).max(outgoing[0]).max(0.) + margin;
        let top = y + (-incoming[1]).min(outgoing[1]).min(0.) - margin;
        let bottom = y + (-incoming[1]).max(outgoing[1]).max(0.) + margin;
        if legs.iter().enumerate().any(|(j, &[[u, v], [s, t]])| {
            j != i && j != i - 1 && u.min(s) <= right && u.max(s) >= left
                && v.min(t) <= bottom && v.max(t) >= top
        }) {
            continue;
        }
        // For an equal-t quadratic chord the maximum normal error is
        // |incoming x outgoing| / (4 * steps^2 * |T(mid)|), where 2T
        // is the projected derivative. Bound all chords using the minimum
        // speed on this arc, including the camera's vertical compression.
        let [vx, vy] = incoming;
        let [cx, cy] = [outgoing[0] - vx, outgoing[1] - vy];
        let closest = (-(vx * cx + vy * cy) / (cx * cx + cy * cy)).clamp(0., 1.);
        let speed = (vx + closest * cx).hypot(vy + closest * cy);
        let turn = (vx * cy - vy * cx).abs() / speed;
        // Shared normals avoid double ink at each extra chord. Keep the
        // previous capped quads on tight bends where their inner edges
        // could fold (minimum radius = 2 * speed^2 / turn).
        let ribbon = 2. * speed * speed > 1.25 * margin * turn;
        let steps = if ribbon {
            (turn / (4. * 0.125)).sqrt().ceil().clamp(2., 5.) as usize
        } else if short > 4. { 3 } else { 2 };
        // Trim just the two touching caps. Their opposite ends can still
        // share the existing shader tangent with the next unmodified leg.
        for k in [start - 3, start - 2, start, start + 3] {
            let vertex = &mut mesh.vertices[k];
            let (delta, sign) = if k < start { (incoming, -1.) } else { (outgoing, 1.) };
            for (component, offset) in vertex.position.iter_mut().zip(delta) {
                *component += (sign * offset) as f32;
            }
            vertex.uv = [vertex.uv[0].signum(), -2. * sign as f32];
        }
        // The original node controls a short quadratic. Preserve the
        // regular river UVs so water and survey masking still run per pixel.
        let arc_start = mesh.vertices.len();
        let mut from = [x - incoming[0], y - incoming[1]];
        for step in 1..=steps {
            let t = step as f64 / steps as f64;
            let u = 1. - t;
            let to = [
                x - u * u * incoming[0] + t * t * outgoing[0],
                y - u * u * incoming[1] + t * t * outgoing[1],
            ];
            let next = mesh.vertices.len();
            river_quad(mesh, from, to, width, color, 2.);
            if ribbon && step > 1 && mesh.vertices.len() == arc_start + 4 * step {
                // Match the previous end and this start exactly. Leave
                // both outer caps against the source legs unchanged.
                let s = (step - 1) as f64 / steps as f64;
                let (tx, ty) = (vx + s * cx, vy + s * cy);
                let scale = margin / tx.hypot(ty);
                let left = [(from[0] - ty * scale) as f32, (from[1] + tx * scale) as f32];
                let right = [(from[0] + ty * scale) as f32, (from[1] - tx * scale) as f32];
                mesh.vertices[next - 3].position = left;
                mesh.vertices[next].position = left;
                mesh.vertices[next - 2].position = right;
                mesh.vertices[next + 3].position = right;
            }
            from = to;
        }
    }
}

fn river_quad(
    mesh: &mut Mesh,
    a: [f64; 2],
    b: [f64; 2],
    width: f32,
    color: [u8; 4],
    cap: f32,
) -> f64 {
    let start = mesh.vertices.len();
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    let overlap = 0.32 / length.max(0.64);
    mesh.line(
        [a[0] - dx * overlap, a[1] - dy * overlap].map(|v| v as f32),
        [b[0] + dx * overlap, b[1] + dy * overlap].map(|v| v as f32),
        width,
        color,
    );
    for (vertex, uv) in mesh.vertices[start..].iter_mut()
        .zip([[1., -cap], [1., cap], [-1., cap], [-1., -cap]])
    {
        vertex.uv = uv;
    }
    length
}

struct ReachCell {
    normal: V3,
    segments: Vec<Segment>,
    // One bit per segment. Check adjacency before cell grouping and f32
    // projection can make unrelated records appear to share an endpoint.
    continues: Vec<u64>,
}

#[derive(Clone, Copy, PartialEq)]
struct RiverView {
    axes: [V3; 3],
    center: [f64; 2],
    size: [u32; 2],
    mpp: f64,
    pitch: f64,
    blend: f64,
}

pub struct Rivers {
    cells: Vec<ReachCell>,
    mesh: Mesh,
    previous: Option<RiverView>,
}

impl Rivers {
    pub fn open(path: &Path) -> io::Result<Self> {
        let data = fs::read(path)?;
        let geometry = data
            .strip_prefix(b"WWORIV01")
            .filter(|bytes| bytes.len() % 20 == 0)
            .ok_or_else(|| io::Error::other("河流中心线格式不匹配"))?;
        let mut cells = vec![(Vec::new(), Vec::<u64>::new()); COLUMNS * ROWS];
        let mut previous = None;
        for (index, bytes) in geometry.chunks_exact(20).enumerate() {
            let coordinate = |offset| {
                f64::from(f32::from_le_bytes(
                    bytes[offset..offset + 4].try_into().unwrap(),
                ))
            };
            let from = [coordinate(4), coordinate(8)];
            let to = [coordinate(12), coordinate(16)];
            if !from.into_iter().chain(to).all(f64::is_finite)
                || from[1].abs() > 90.
                || to[1].abs() > 90.
                || (from[0] - to[0]).abs().max((from[1] - to[1]).abs()) > 2.
            {
                return Err(io::Error::other(Diagnostic::warning(
                    "RIVER_CENTRELINES_LOAD_FAILED", "hydrology", "runtime.load",
                    "河流中心线不可用；保留 QWG 水陆边界。", "无效的 WGS84 河段",
                ).with_path(path).with_record(format!("segments[{index}]"))
                    .with_dependency("QHL river centrelines")
                    .with_expected("有限坐标、纬度在 -90..90 范围内、相邻端点差不超过 2 度")
                    .with_actual(format!("from={from:?}; to={to:?}"))));
            }
            let lon = (from[0] + to[0]) * 0.5;
            let lat = (from[1] + to[1]) * 0.5;
            let x = ((lon + 180.).rem_euclid(360.) / CELL) as usize;
            let y = (((lat + 90.) / CELL) as usize).min(ROWS - 1);
            let slot = y * COLUMNS + x;
            let reach = u32::from_le_bytes(bytes[..4].try_into().unwrap());
            let (segments, continues) = &mut cells[slot];
            let i = segments.len();
            if i % 64 == 0 {
                continues.push(0);
            }
            if reach != 0 && previous == Some((slot, reach, from)) {
                continues[i / 64] |= 1u64 << (i % 64);
            }
            previous = Some((slot, reach, to));
            segments.push([from, to].map(|ll| frame(ll)[2].map(|component| component as f32)));
        }
        let cells = cells
            .into_iter()
            .enumerate()
            .filter(|(_, (segments, _))| !segments.is_empty())
            .map(|(index, (segments, continues))| {
                let lon = (index % COLUMNS) as f64 * CELL - 180. + CELL * 0.5;
                let lat = (index / COLUMNS) as f64 * CELL - 90. + CELL * 0.5;
                ReachCell {
                    normal: frame([lon, lat])[2],
                    segments,
                    continues,
                }
            })
            .collect();
        Ok(Self {
            cells,
            mesh: Mesh::default(),
            previous: None,
        })
    }

    pub fn project(&mut self, camera: &Camera, size: [u32; 2], enabled: bool) -> Option<&Mesh> {
        if !enabled || camera.mpp >= END_MPP {
            self.previous = None;
            return None;
        }
        let (axes, center) = camera.projection(size);
        let view = RiverView {
            axes,
            center,
            size,
            mpp: camera.mpp,
            pitch: camera.pitch(),
            blend: camera.blend(),
        };
        if self.previous == Some(view) {
            return None;
        }
        self.previous = Some(view);
        self.mesh.vertices.clear();
        self.mesh.indices.clear();
        // The cell owns the segment midpoint. Include both its half-diagonal
        // and the maximum endpoint distance permitted by the sidecar format.
        let [w, h] = size.map(f64::from);
        let pitch = view.pitch.cos();
        let offset = (center[0] - w * 0.5).hypot((center[1] - h * 0.5) / pitch);
        let radius = camera.extent(size, 4. + offset) + (1.45 * (CELL + 2.) * 0.5).to_radians();
        let cosine = radius.cos();
        let t = ((camera.mpp - START_MPP) / (END_MPP - START_MPP)).clamp(0., 1.);
        let opacity = (1. - t * t * (3. - 2. * t)) * 0.91;
        let color = [48, 112, 135, (opacity * 255.).round() as u8];
        let width = 1.82 + 0.36 * (1. - camera.mpp / START_MPP).clamp(0., 1.) as f32;
        let scale = EARTH / camera.mpp;
        // The azimuthal correction expands offsets from the origin. Reject
        // segments already beyond the same edge in orthographic space before
        // evaluating two hypot/atan2 pairs. Include the origin for shifted
        // viewports, plus a pixel for the f32 source coordinates.
        let left = (-3. - center[0]).min(0.) / scale;
        let right = (w + 3. - center[0]).max(0.) / scale;
        let bottom = (center[1] - h - 3.).min(0.) / (scale * pitch);
        let top = (center[1] + 3.).max(0.) / (scale * pitch);
        let project = |point, x: f64, y: f64| {
            let z = dot(point, axes[2]);
            if z <= 0. {
                return None;
            }
            let r = x.hypot(y);
            let k = if r > 1e-12 {
                1. - view.blend + view.blend * r.atan2(z) / r
            } else {
                1.
            };
            Some([center[0] + x * k * scale, center[1] - y * k * scale * pitch])
        };
        // A bin can veto an ambiguous join, never create one. Quantise the
        // two tangential axes in world metres so a pan does not move a
        // shared point between bins. Collisions retain the original caps.
        // The regional ink tapers out at 280 m/px. The water search keeps
        // its own close-view cutoff in river_ink.
        let mark_bends = camera.mpp < 280.;
        let round = camera.mpp < ROUND_END_MPP;
        let mut legs = Vec::new();
        let cap = if mark_bends { 2. } else { 0. };
        let mut endpoints = [0u8; 128 * 128];
        let bin = |[a, b, c]: [f32; 3]| {
            let (u, v) = if a.abs() >= b.abs().max(c.abs()) {
                (b, c)
            } else if b.abs() > c.abs() {
                (a, c)
            } else {
                (a, b)
            };
            let x = (u * (EARTH / 165.) as f32) as i32 as usize & 127;
            let y = (v * (EARTH / 165.) as f32) as i32 as usize & 127;
            y * 128 + x
        };
        for cell in &self.cells {
            if dot(cell.normal, axes[2]) < cosine {
                continue;
            }
            let mut previous: Option<(usize, f64, f64, f64)> = None;
            for (index, &[a, b]) in cell.segments.iter().enumerate() {
                let (a, b) = (a.map(f64::from), b.map(f64::from));
                let (ax, bx) = (dot(a, axes[0]), dot(b, axes[0]));
                if (ax < left && bx < left) || (ax > right && bx > right) {
                    continue;
                }
                let (ay, by) = (dot(a, axes[1]), dot(b, axes[1]));
                if (ay < bottom && by < bottom) || (ay > top && by > top) {
                    continue;
                }
                let (Some(a), Some(b)) = (project(a, ax, ay), project(b, bx, by))
                else {
                    continue;
                };
                if a[0].min(b[0]) > w + 2.
                    || a[0].max(b[0]) < -2.
                    || a[1].min(b[1]) > h + 2.
                    || a[1].max(b[1]) < -2.
                {
                    continue;
                }
                let start = self.mesh.vertices.len();
                // Overlap the butt caps inside the ink radius to close pinholes
                // at bends. The underlying route and water mask stay unchanged.
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let length = river_quad(&mut self.mesh, a, b, width, color, cap);
                if !mark_bends || self.mesh.vertices.len() == start {
                    continue;
                }
                if round && legs.len() < ROUND_LIMIT {
                    legs.push([a, b]);
                }
                let joint = bin(cell.segments[index][0]);
                let end = bin(cell.segments[index][1]);
                endpoints[joint] = endpoints[joint].saturating_add(1);
                endpoints[end] = endpoints[end].saturating_add(1);
                // Only consecutive records with the identical source anchor
                // qualify. Do not round a reversal or a subpixel segment.
                if let Some((last, px, py, len)) = previous {
                    if index == last + 1 && cell.segments[last][1] == cell.segments[index][0]
                        && length > 3. && len > 3.
                    {
                        let cosine = (px * dx + py * dy) / (len * length);
                        // Pitch can make a right angle between diagonal reaches
                        // look obtuse. Undo the vertical compression for this
                        // check only. Leave extreme screen folds unrounded.
                        let ground_corner = cosine <= -0.025 && cosine > -0.60
                            && px * dx * pitch * pitch + py * dy
                                > -0.025 * (px * pitch).hypot(py) * (dx * pitch).hypot(dy);
                        if (cosine > -0.025 || ground_corner) && cosine < 0.997 {
                            let cross = px * dy - py * dx;
                            let tangent = cross / (len * length * (1. + cosine));
                            // Preserve the search bisector below .86. Pack
                            // ink-only tangents (magnitude < 2) above .90
                            // without reaching the vertex cap marker at 1.
                            let turn = if cosine > 0.15 {
                                tangent
                            } else {
                                (0.91 + 0.04 * tangent.abs()).copysign(cross)
                            };
                            // Temporary slots in this quad survive until all
                            // visible branches have contributed their ends.
                            self.mesh.vertices[start].uv[1] = (joint + 1) as f32;
                            self.mesh.vertices[start + 3].uv[1] = turn as f32;
                            if cell.continues[index / 64] & (1u64 << (index % 64)) != 0 {
                                // Both legs must agree on the same tangent run.
                                // Limit its inner offset to .44 half-widths.
                                let limit = 0.22 * f64::from(width) * (2. + tangent * tangent);
                                let run = (0.47 * len.min(length)).min(4.8).min(limit / tangent.abs());
                                self.mesh.vertices[start].uv[0] = 1. + run as f32;
                            }
                        }
                    }
                }
                previous = Some((index, dx, dy, length));
            }
        }
        if mark_bends {
            // Only candidates replaced the negative start cap with a bin.
            // Leave all ordinary quads untouched in this pass.
            let vertices = &mut self.mesh.vertices;
            for start in (0..vertices.len()).step_by(4) {
                let code = vertices[start].uv[1];
                if code <= 0. {
                    continue;
                }
                let mut turn = 0.;
                if endpoints[code as usize - 1] == 2 {
                    turn = vertices[start + 3].uv[1];
                    vertices[start - 3].uv[1] = 2. + turn;
                    vertices[start - 2].uv[1] = 2. + turn;
                    // The sign is the original side, the excess magnitude
                    // carries the common run. No extra geometry or cap.
                    let side = vertices[start].uv[0];
                    vertices[start - 3].uv[0] = side;
                    vertices[start - 2].uv[0] = -side;
                    vertices[start + 3].uv[0] = -side;
                } else {
                    vertices[start].uv[0] = 1.;
                }
                vertices[start].uv[1] = -2. + turn;
                vertices[start + 3].uv[1] = -2. + turn;
            }
        }
        if round && legs.len() < ROUND_LIMIT {
            round_river_joins(&mut self.mesh, &legs, view, width, color);
        }
        Some(&self.mesh)
    }

    pub fn visible(&self) -> bool {
        self.previous.is_some()
    }
}
