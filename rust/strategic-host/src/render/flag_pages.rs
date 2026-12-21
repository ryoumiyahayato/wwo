//! A bounded, indexed cache of visible SVG fragments. The key is in
//! flag space, so a pan only rasterizes newly exposed parts of the drawing.
use super::*;
use crate::{camera::geographic, flag_territory::TerritoryFrames, politics::FLAG_VECTORS};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct Projection {
    frame: [f32; 4],
    center: f32,
    mid: f32,
    metric: f32,
    height: f32,
    level: u32,
    scale: f32,
    pad: f32,
}

type Batch = Vec<(Key, Vec<u8>)>;

// One raster job per target. The worker owns the SVG trees while busy.
// Only the render thread assigns slots, after rechecking the current view.
type Trees = BTreeMap<usize, resvg::usvg::Tree>;
type Job = mpsc::Receiver<(Trees, Vec<Batch>)>;

// One texel of the same SVG on each side keeps bilinear samples inside
// their own slot even at the join between two independently drawn pages.
const SLOT: u32 = 128;
const SIDE: u32 = SLOT - 2;
const COUNT: usize = 768;
// Rows 0..2 hold poses. Rows 2..36 hold one compact directory for all
// sources, followed by a shared list of at most COUNT (key, slot) pairs.
const HEADER: usize = 258;
const DIRECTORY: usize = 36;
const PACKED: u32 = SLOT / 2;
const ROWS: u32 = PACKED + 4;
const SOLID: u32 = 0xff00_0000;
const RAW: u32 = 1 << 23;
const UNIT: usize = 1024;
const WIDTH: u32 = 2048;

// Palette first. Uniform 8x8 tiles need just an index in the directory.
// Mixed tiles keep their original 2x2 quads. Never expand a dense page.
fn compress_page(pixels: &[u8]) -> (u32, Vec<u8>) {
    let (indices, palette) = pixels.split_at(16 * UNIT);
    let mut data = palette.to_vec();
    data.resize(2 * UNIT, 0);
    for tile in 0..256 {
        let first = tile / 16 * 256 + tile % 16 * 4;
        let quad = |y: usize| &indices[(first + y * 64) * 4..][..16];
        let index = quad(0)[0];
        let tag = if (0..4).all(|y| quad(y).iter().all(|&v| v == index)) {
            u32::from(index)
        } else {
            let pos = data.len() as u32 / 4;
            for y in 0..4 { data.extend_from_slice(quad(y)); }
            pos
        };
        data[UNIT + tile * 4..][..4].copy_from_slice(&tag.to_le_bytes());
    }
    if data.len() >= 16 * UNIT { return (RAW, pixels.to_vec()); }
    data.resize(data.len().next_multiple_of(UNIT), 0);
    (0, data)
}

fn upload_page(queue: &wgpu::Queue, ink: &wgpu::Texture, slot: u32, mut data: &[u8]) {
    let mut pos = (slot & !RAW) * 256;
    while !data.is_empty() {
        let x = pos % WIDTH;
        let y = DIRECTORY as u32 + pos / WIDTH;
        let len = (WIDTH - x).min(data.len() as u32 / 4);
        write_texture_region(queue, ink, [len, 1, 1], 4, &data[..len as usize * 4], 0,
            wgpu::Origin3d { x, y, z: 0 });
        data = &data[len as usize * 4..];
        pos += len;
    }
}

// Preserve every sample position, including the one-pixel gutters. Most
// pages need only a handful of colours. Only intricate artwork can exceed
// 256 distinct RGBA values; map those extra shades to a nearby colour.
fn indexed_page(pixels: &tiny_skia::Pixmap, left: u32, top: u32) -> Vec<u8> {
    let mut data = vec![0; (PACKED * ROWS * 4) as usize];
    let (indices, palette) = data.split_at_mut((SLOT * SLOT) as usize);
    let mut colors = std::collections::HashMap::<[u8; 4], u8>::new();
    let mut last = ([0; 4], 0);
    let mut count = 0;
    let stride = pixels.width() as usize * 4;
    let base = (top * pixels.width() + left) as usize * 4;
    // Seed from the whole page so fine antialiasing at its top cannot
    // crowd out the main colours of an emblem at the bottom.
    for y in (4..SLOT as usize).step_by(8) {
        for x in (4..SLOT as usize).step_by(8) {
            let i = base + y * stride + x * 4;
            let color = <[u8; 4]>::try_from(&pixels.data()[i..i + 4]).unwrap();
            colors.entry(color).or_insert_with(|| {
                palette[count*4..count*4+4].copy_from_slice(&color);
                count += 1;
                (count-1) as u8
            });
        }
    }
    last.0.copy_from_slice(&palette[..4]);
    for y in 0..SLOT as usize {
        let line = &pixels.data()[base + y * stride..][..SLOT as usize * 4];
        for (x, rgba) in line.chunks_exact(4).enumerate() {
            let color = <[u8; 4]>::try_from(rgba).unwrap();
            if color != last.0 {
                let index = *colors.entry(color).or_insert_with(|| {
                    if count < 256 {
                        palette[count*4..count*4+4].copy_from_slice(&color);
                        count += 1;
                        return (count-1) as u8;
                    }
                    palette.chunks_exact(4).enumerate().min_by_key(|(_, p)| {
                        (0..4).map(|i| (i32::from(p[i])-i32::from(color[i])).pow(2)).sum::<i32>()
                    }).unwrap().0 as u8
                });
                last = (color, index);
            }
            indices[((y / 2) * PACKED as usize + x / 2) * 4 + (y % 2) * 2 + x % 2] = last.1;
        }
    }
    data
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    level: u32,
    y: u32,
    x: u32,
}

struct Plan {
    wanted: BTreeSet<Key>,
    required: BTreeSet<Key>,
    bias: u32,
    coverage: Option<[f64; 4]>,
}

#[derive(PartialEq)]
struct ViewKey {
    version: u64,
    size: [u32; 2],
    camera: Camera,
}

impl ViewKey {
    fn covers(&self, other: &Self) -> bool {
        // Keep the original eight-pixel margin for a slowly rotating globe.
        // Regional offsets and bearings, scale and viewport must match exactly.
        self == other || (self.version == other.version && self.size == other.size
            && self.camera.blend() == 0. && self.camera.mpp == other.camera.mpp
            && self.camera.screen_offset_x == other.camera.screen_offset_x
            && self.camera.axes.iter().flatten().zip(other.camera.axes.iter().flatten())
                .all(|(a, b)| (a - b).abs() * EARTH < 8. * self.camera.mpp))
    }
}

pub(super) struct Pages {
    snapshot: Option<(u64, Arc<crate::flag_territory::FlagSpans>)>,
    planning: Option<(ViewKey, mpsc::Receiver<Plan>)>,
    wanted: BTreeSet<Key>,
    required: BTreeSet<Key>,
    bias: u32,
    pub(super) last_complete_scale: f32,
    job: Option<Job>,
    pub(super) ink: wgpu::Texture,
    capacity: usize,
    trees: Trees,
    resident: BTreeMap<Key, u32>,
    packed: BTreeMap<Key, Vec<u8>>,
    recent: BTreeMap<Key, u64>,
    generation: u64,
    last: Option<ViewKey>,
    warming: Option<Camera>,
    coverage: Option<(u64, f64, [f64; 4])>,
}

impl Plan {
    fn build(
        frames: &crate::flag_territory::FlagSpans,
        flags: &[FlagUniform],
        camera: &Camera,
        size: [u32; 2],
        legacy: bool,
        local: bool,
        ink_mpp: f64,
        bounds: [f64; 4],
        ahead: [f64; 4],
    ) -> Self {
        let mut coverage = None;
        let start = crate::flag_territory::FLAG_START_MPP;
        let [w, h] = size.map(f64::from);
        // Conservatively cull hidden globe runs before budgeting SVG ink.
        let (axes, origin) = camera.projection(size);
        let radius = EARTH / camera.mpp;
        let visible = |[a, b, c, d]: [f32; 4]| {
            if camera.blend() == 1. {
                return true;
            }
            let [a, b, c, d] = [a, b, c, d].map(f64::from);
            let v = crate::camera::frame([(a + c) * 0.5, (b + d) * 0.5])[2];
            let [x, y, z] = axes.map(|axis| crate::camera::dot(axis, v));
            let margin = ((c - a) + (d - b)).to_radians() * 0.5 + 40. / radius;
            let px = origin[0] + x * radius;
            let py = origin[1] - y * radius;
            z >= -margin
                && px >= -margin * radius
                && px <= w + margin * radius
                && py >= -margin * radius
                && py <= h + margin * radius
        };
        let mut wanted = BTreeSet::new();
        let mut required = BTreeSet::new();
        // Quantize the SVG scale in quarter octaves. Page coordinates and
        // raster origin never depend on the camera's fractional pixel phase.
        let mut bias = 0u32;
        loop {
            wanted.clear();
            // Adjacent rows of one country often cover the same atlas pages.
            // Reuse only identical geographic frames and fully covered ranges.
            let mut projections = [None::<Projection>; 256];
            let mut covered = [None; 256];

            let mut collect = |area, wanted: &mut BTreeSet<Key>, limit: usize| {
                covered.fill(None);
                let mut emit = |owner: usize,
                                [west, south, mut east, north]: [f32; 4],
                                [a, b, c, d]: [f32; 4]| {
                    let [source, aspect, pennant, stripes] = flags[owner].vector;
                    if source == 0. {
                        return true;
                    }
                    let frame = [west, south, east, north];
                    let Projection {
                        center,
                        mid,
                        metric,
                        height,
                        level,
                        scale,
                        pad,
                        ..
                    } = match projections[owner] {
                        Some(p) if p.frame == frame => p,
                        _ => {
                            if west > east {
                                east += 360.;
                            }
                            let mut mid = (north + south) * 0.5;
                            let mut center = (west + east) * 0.5;
                            let mut height = north - south;
                            let mut width = east - west;
                            // Use the authored home-field placement only on
                            // the component containing its anchor (see fixed_flag).
                            let [sx, sy, ox, oy] = flags[owner].transform;
                            if sx > 1. && sy > 1. {
                                let [w, s, e, n] = flags[owner].bounds;
                                let x = (e + w) * 0.5 - ox * (e - w) / sx;
                                let y = (n + s) * 0.5 + oy * (n - s) / sy;
                                if (west..=east).contains(&x) && (south..=north).contains(&y) {
                                    center = x;
                                    mid = y;
                                    width = (e - w) / sx;
                                    height = (n - s) / sy;
                                }
                            }
                            let metric = mid.to_radians().cos().max(0.001);
                            let width_as_height = width * metric / aspect;
                            let height = if pennant > 0. {
                                mid -= 0.05 * (north - south);
                                0.32 * (north - south).min(width_as_height)
                            } else if stripes > 0. {
                                width_as_height
                            } else if stripes < 0. {
                                height
                            } else {
                                height.max(width_as_height)
                            }
                            .max(0.000001);
                            let pixels = height * 111195. / ink_mpp as f32;
                            let level = ((pixels.log2() * 4.).ceil() as u32)
                                .min(63)
                                .saturating_sub(bias);
                            let scale = (level as f32 * 0.25).exp2();
                            let pad = (scale / pixels.max(1.) * 6.).min(16.);
                            let p = Projection {
                                frame,
                                center,
                                mid,
                                metric,
                                height,
                                level,
                                scale,
                                pad,
                            };
                            projections[owner] = Some(p);
                            p
                        }
                    };
                    let delta = 360. * ((center - (a + c) * 0.5) / 360.).round();
                    let x =
                        |l: f32| ((l + delta - center) * metric / height + aspect * 0.5) * scale;
                    let y = |l: f32| ((mid - l) / height + 0.5) * scale;
                    let pages = |lo: f32, hi: f32, max: f32| {
                        let last = (max.floor() - 1.).max(0.);
                        ((lo - pad).clamp(0., last) as u32 / SIDE)
                            ..=((hi + pad).clamp(0., last) as u32 / SIDE)
                    };
                    let xs = pages(x(a), x(c), aspect * scale);
                    let ys = pages(y(d), y(b), scale);
                    if let Some((z, left, right, top, bottom)) = covered[owner] {
                        if level == z
                            && *xs.start() >= left
                            && *xs.end() <= right
                            && *ys.start() >= top
                            && *ys.end() <= bottom
                        {
                            return true;
                        }
                    }
                    if !visible([a, b, c, d]) { return true; }
                    let mut rect = (level, *xs.start(), *xs.end(), *ys.start(), *ys.end());
                    if let Some((z, left, right, top, bottom)) = covered[owner] {
                        // Merge only complete rectangles. A bounding box across
                        // a gap would suppress requests for unseen flag texels.
                        if level == z
                            && rect.3 == top
                            && rect.4 == bottom
                            && rect.1 <= right + 1
                            && rect.2 + 1 >= left
                        {
                            rect.1 = rect.1.min(left);
                            rect.2 = rect.2.max(right);
                        } else if level == z
                            && rect.1 == left
                            && rect.2 == right
                            && rect.3 <= bottom + 1
                            && rect.4 + 1 >= top
                        {
                            rect.3 = rect.3.min(top);
                            rect.4 = rect.4.max(bottom);
                        }
                    }
                    covered[owner] = Some(rect);
                    for iy in ys {
                        for ix in xs.clone() {
                            wanted.insert(Key {
                                source: source as usize,
                                level,
                                x: ix,
                                y: iy,
                            });
                            if wanted.len() > limit {
                                return false;
                            }
                        }
                    }
                    true
                };
                if legacy {
                    for (owner, pose) in flags.iter().enumerate() {
                        if pose.vector[0] == 0. {
                            continue;
                        }
                        let mut bbox = pose.bounds;
                        if bbox[0] > bbox[2] {
                            bbox[2] += 360.;
                        }
                        if !emit(owner, pose.bounds, bbox) {
                            break;
                        }
                    }
                } else {
                    frames.flag_spans(area, &mut emit);
                }
            };
            collect(bounds, &mut wanted, COUNT);
            if wanted.len() <= COUNT {
                if camera.mpp >= start {
                    required.clone_from(&wanted);
                }
                // Cover all edges symmetrically. On dense coastlines back
                // off the margin instead of dropping the southern rows.
                if local && wanted.len() < COUNT && bias == 0 {
                    let core = wanted.clone();
                    let [w, s, e, n] = bounds;
                    for fraction in [1., 0.4, 0.15] {
                        let area =
                            std::array::from_fn(|i| bounds[i] + fraction * (ahead[i] - bounds[i]));
                        // Extend only the four margins. Rewalking the whole
                        // visible mask on every zoom step stalls dense views.
                        let [a, b, c, d] = area;
                        for strip in [[a,b,c,s], [a,n,c,d], [a,s,w,n], [e,s,c,n]] {
                            if strip[0] < strip[2] && strip[1] < strip[3] {
                                collect(strip, &mut wanted, COUNT);
                            }
                            if wanted.len() > COUNT { break; }
                        }
                        if wanted.len() <= COUNT {
                            coverage = Some(area);
                            break;
                        }
                        wanted.clone_from(&core);
                    }
                }
                break;
            }
            bias += 1;
        }
        Self { wanted, required, bias, coverage }
    }
}

impl Pages {
    pub fn new(texture: &wgpu::Texture) -> Self {
        Self {
            snapshot: None,
            planning: None,
            wanted: BTreeSet::new(),
            required: BTreeSet::new(),
            bias: 0,
            last_complete_scale: 0.,
            job: None,
            ink: texture.clone(),
            capacity: 0,
            trees: BTreeMap::new(),
            resident: BTreeMap::new(),
            packed: BTreeMap::new(),
            recent: BTreeMap::new(),
            generation: 0,
            last: None,
            warming: None,
            coverage: None,
        }
    }

    // Keep only the CPU copy across map modes. The pose-only texture
    // belongs to the renderer and is already needed by the other mode.
    pub fn suspend(&mut self, poses: &wgpu::Texture) {
        self.ink = poses.clone();
        self.invalidate();
    }

    pub fn invalidate(&mut self) {
        self.snapshot = None;
        self.planning = None;
        self.last = None;
        self.warming = None;
        self.coverage = None;
    }

    // Hold a moving target long enough for the asynchronous scan to finish.
    // Coalesce wheel notches, but switch to the actual view immediately at rest.
    pub fn warm_view(&mut self, target: Option<&Camera>) -> Option<Camera> {
        let Some(next) = target else {
            self.warming = None;
            return None;
        };
        if self.warming.as_ref().is_none_or(|old| {
            let band = |mpp: f64| {
                let start = crate::flag_territory::FLAG_START_MPP;
                if mpp < start * 1.5 { 0 } else if mpp < start * 2. { 1 } else { 2 }
            };
            self.planning.is_none() && (!self.missing_visible()
                || band(next.mpp) != band(old.mpp)
                || !(0.625..1.6).contains(&(next.mpp / old.mpp))
                || old.axes[2].iter().zip(next.axes[2]).any(|(a,b)| (a-b).abs()*EARTH > old.mpp*64.))
        }) {
            self.warming = Some(next.clone());
        }
        self.warming.clone()
    }

    pub fn usage(&self) -> [usize; 3] {
        [self.wanted.len(), self.resident.len(), self.bias as usize]
    }

    pub fn missing_visible(&self) -> bool {
        self.planning.is_some() || self.required
            .iter()
            .any(|key| !self.resident.contains_key(key))
    }

    pub fn pending(&self) -> bool {
        self.planning.is_some() || self.wanted
            .iter()
            .any(|key| !self.resident.contains_key(key))
    }

    pub fn remember_complete_scale(&mut self, camera: &Camera, legacy: bool) {
        if self.missing_visible() || camera.mpp < crate::flag_territory::FLAG_START_MPP { return; }
        let start = crate::flag_territory::FLAG_START_MPP;
        let mpp = if camera.blend() == 1. && camera.mpp < 2. * start && !legacy {
            if camera.mpp < 1.5 * start { start } else { 1.5 * start }
        } else { camera.mpp };
        self.last_complete_scale = mpp as f32 * (self.bias as f32 * 0.25).exp2();
    }

    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frames: &TerritoryFrames,
        flags: &[FlagUniform],
        camera: &Camera,
        size: [u32; 2],
        resolved: bool,
        legacy: bool,
    ) {
        let version = frames.political_runs().version.wrapping_mul(4)
            + 2 * u64::from(resolved)
            + u64::from(legacy);
        if flags.is_empty() {
            return;
        }
        let key = ViewKey { version, size, camera: camera.clone() };
        if self.planning.is_none() && self.last.as_ref().is_some_and(|old| old.covers(&key)) {
            if self.pending() {
                self.advance(device, queue, flags, false);
            }
            return;
        }
        let [lon, lat] = camera.coordinates();
        let mut bounds = [lon, lat, lon, lat];
        let [w, h] = size.map(f64::from);
        // Use the finest scale on each side of the fade midpoint.
        // Near the terrain boundary, prepare ink before the first visible tick.
        let start = crate::flag_territory::FLAG_START_MPP;
        let local = camera.blend() == 1. && camera.mpp < start * 2. && !legacy;
        let ink_mpp = if local {
            if camera.mpp < start * 1.5 {
                start
            } else {
                start * 1.5
            }
        } else {
            camera.mpp
        };
        let extent = camera.mpp.max(start);
        let mut ahead = bounds;
        for i in 0..=8 {
            let t = i as f64 / 8.;
            for [x, y] in [[t, 0.], [t, 1.], [0., t], [1., t]] {
                let pixel = |scale: f64| {
                    [
                        w * 0.5 + (x - 0.5) * (w + 64.) * scale / camera.mpp,
                        h * 0.5 + (y - 0.5) * (h + 64.) * scale / camera.mpp,
                    ]
                };
                if local {
                    if let Some(p) = camera.vector(
                        pixel(if ink_mpp == start {
                            start * 1.5
                        } else {
                            start * 2.
                        }),
                        size,
                    ) {
                        let [mut a, b] = geographic(p);
                        a += 360. * ((lon - a) / 360.).round();
                        ahead = [
                            ahead[0].min(a),
                            ahead[1].min(b),
                            ahead[2].max(a),
                            ahead[3].max(b),
                        ];
                    }
                }
                if let Some(p) = camera.vector(pixel(extent), size) {
                    let [mut a, b] = geographic(p);
                    a += 360. * ((lon - a) / 360.).round();
                    bounds = [
                        bounds[0].min(a),
                        bounds[1].min(b),
                        bounds[2].max(a),
                        bounds[3].max(b),
                    ];
                }
            }
        }
        if camera.blend() < 1. {
            // Viewport edges can all be sky. Bound the entire visible cap.
            let reach = camera.extent(size, 40.).to_degrees().min(180.);
            bounds = [
                lon - 180.,
                (lat - reach).min(bounds[1]).max(-90.),
                lon + 180.,
                (lat + reach).max(bounds[3]).min(90.),
            ];
        } else if lat.abs() + camera.extent(size, 40.).to_degrees() >= 90. {
            bounds = [
                lon - 180.,
                bounds[1].min(90. * lat.signum()),
                lon + 180.,
                bounds[3].max(90. * lat.signum()),
            ];
        }
        // A completed, fully covered rectangle remains valid across pans and
        // fractional zooms at this SVG scale. Never reuse a truncated request.
        if local
            && !self.pending()
            && self.coverage.is_some_and(|(v, scale, area)| {
                v == version
                    && scale == ink_mpp
                    && area[0] <= bounds[0]
                    && area[1] <= bounds[1]
                    && area[2] >= bounds[2]
                    && area[3] >= bounds[3]
            })
        {
            self.last = Some(key);
            return;
        }
        // At most one scan at a time. If the camera moved while the worker
        // was scanning, submit only the latest view, discarding any obsolete result.
        let ready = if let Some((requested, rx)) = &self.planning {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(plan) if requested.covers(&key) => Some(plan),
                _ => None,
            }
        } else { None };
        let Some(Plan { wanted, required, bias, coverage }) = ready else {
            if self.snapshot.as_ref().is_none_or(|(v, _)| *v != version) {
                self.snapshot = Some((version, Arc::new(frames.flag_snapshot(resolved))));
            }
            let frames = self.snapshot.as_ref().unwrap().1.clone();
            let flags = flags.to_vec();
            let camera = camera.clone();
            let (tx, rx) = mpsc::channel();
            self.planning = Some((key, rx));
            rayon::spawn(move || {
                let plan = Plan::build(&frames, &flags, &camera, size, legacy, local, ink_mpp, bounds, ahead);
                let _ = tx.send(plan);
            });
            return;
        };
        self.planning = None;
        self.last = Some(key);
        self.coverage = coverage.map(|area| (version, ink_mpp, area));
        self.required = required;
        // Page numbers are logical. Only packed bytes allocate GPU space.
        // Keep hot fragments across a return to the globe or a mode switch.
        let restore = self.ink.width() == 16;
        self.capacity = COUNT;
        if restore {
            self.repack(device, queue, flags, 0);
        }
        if self.wanted != wanted || self.bias != bias || restore {
            self.generation += 1;
            for key in self.resident.keys().filter(|k| wanted.contains(k)) {
                self.recent.insert(*key, self.generation);
            }
            self.wanted = wanted;
            let rebias = self.bias != bias || restore;
            self.bias = bias;
            self.advance(device, queue, flags, rebias);
        } else if self.pending() {
            self.advance(device, queue, flags, false);
        }
    }

    fn repack(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, flags: &[FlagUniform], extra: usize) {
        let units = extra + self.packed.values().map(|p| p.len() / UNIT).sum::<usize>();
        let rows = units.div_ceil(8).max(220);
        let height = (DIRECTORY + rows).next_power_of_two().min(DIRECTORY + self.capacity * 17 / 8) as u32;
        if self.ink.width() != WIDTH || self.ink.height() != height {
            self.ink = super::create_texture(device, [WIDTH, height, 1], wgpu::TextureFormat::Rgba8Unorm);
        }
        write_texture_region(queue, &self.ink, [WIDTH, 2, 1], 4, bytemuck::cast_slice(flags),
            0, wgpu::Origin3d::ZERO);
        // A mode switch can restore hundreds of pages. Stage contiguous
        // rows once instead of issuing a queue write per page fragment.
        let row = WIDTH as usize * 4;
        let mut data = Vec::with_capacity(rows * row);
        for (key, pixels) in &self.packed {
            let slot = self.resident.get_mut(key).unwrap();
            *slot = (*slot & RAW) | (data.len() / UNIT) as u32;
            data.extend_from_slice(pixels);
        }
        if !data.is_empty() {
            data.resize(data.len().next_multiple_of(row), 0);
            write_texture_region(queue, &self.ink, [WIDTH, (data.len() / row) as u32, 1], 4,
                &data, 0, wgpu::Origin3d { x: 0, y: DIRECTORY as u32, z: 0 });
        }
    }

    fn advance(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, flags: &[FlagUniform], rebias: bool) {
        let mut changed = [false; 256];
        if rebias {
            for key in self.resident.keys() {
                changed[key.source] = true;
            }
        }
        if let Some((trees, batches)) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.job = None;
            self.trees = trees;
            // A worker returns many small SVG groups. Compute free ranges
            // once for their combined upload, not once per drawing.
            {
                let batch: Batch = batches.into_iter().flatten().collect();
                // Retain the preceding scale until the incoming pixels actually
                // need those slots. Never evict an exact current-view page.
                let incoming = batch
                    .iter()
                    .filter(|(k, _)| self.wanted.contains(k) && !self.resident.contains_key(k))
                    .count();
                let evict = (self.resident.len() + incoming).saturating_sub(self.capacity);
                if evict > 0 {
                    let mut stale: Vec<_> = self
                        .recent
                        .iter()
                        .filter(|(k, _)| !self.wanted.contains(k))
                        .map(|(&k, &age)| (age, k))
                        .collect();
                    stale.sort_unstable();
                    for (_, key) in stale.into_iter().take(evict) {
                        changed[key.source] = true;
                        self.resident.remove(&key);
                        self.packed.remove(&key);
                        self.recent.remove(&key);
                    }
                }
                let mut holes = Vec::new();
                let mut occupied: Vec<_> = self.packed.iter().map(|(key, bytes)| {
                    let start = (self.resident[key] & !RAW) as usize;
                    start..start + bytes.len() / UNIT
                }).collect();
                occupied.sort_unstable_by_key(|range| range.start);
                let mut end = 0;
                for range in occupied {
                    if end < range.start { holes.push(end..range.start); }
                    end = range.end;
                }
                holes.push(end..(self.ink.height() as usize - DIRECTORY) * 8);
                for (k, pixels) in batch {
                    if !self.wanted.contains(&k) || self.resident.contains_key(&k) {
                        continue;
                    }
                    let (indices, palette) = pixels.split_at((SLOT * SLOT) as usize);
                    let slot = if palette[3] == 255 && indices.iter().all(|&i| i == 0) {
                        u32::from_le_bytes(palette[..4].try_into().unwrap())
                    } else {
                        let (kind, data) = compress_page(&pixels);
                        let n = data.len() / UNIT;
                        if !holes.iter().any(|r| r.len() >= n) {
                            // A repack preserves all logical pages and the current scale.
                            let used = self.packed.values().map(|p| p.len() / UNIT).sum::<usize>();
                            self.repack(device, queue, flags, n);
                            for key in self.resident.keys() { changed[key.source] = true; }
                            holes.clear();
                            holes.push(used..(self.ink.height() as usize - DIRECTORY) * 8);
                        }
                        let range = holes.iter_mut().find(|r| r.len() >= n).unwrap();
                        let slot = kind | range.start as u32;
                        range.start += n;
                        upload_page(queue, &self.ink, slot, &data);
                        self.packed.insert(k, data);
                        slot
                    };
                    self.resident.insert(k, slot);
                    self.recent.insert(k, self.generation);
                    changed[k.source] = true;
                }
            }
        }
        if self.job.is_none() && self.pending() {
            let mut groups = BTreeMap::<_, Vec<_>>::new();
            for &k in &self.wanted {
                if !self.resident.contains_key(&k) {
                    groups
                        .entry((k.source, k.level, k.x / 12, k.y / 12))
                        .or_default()
                        .push(k);
                }
            }
            // A globe can expose a hundred small drawings. Coalesce them
            // without queuing additional jobs for outdated zoom levels.
            let mut groups: Vec<_> = groups.into_iter().collect();
            groups.sort_by_key(|(_, pages)| {
                (
                    !pages.iter().any(|k| self.required.contains(k)),
                    std::cmp::Reverse(pages.len()),
                )
            });
            let (tx, rx) = mpsc::channel();
            self.job = Some(rx);
            let mut trees = std::mem::take(&mut self.trees);
            rayon::spawn(move || {
                use rayon::prelude::*;
                let mut count = 0;
                for ((source, _, _, _), group) in &groups {
                    if count >= 64 {
                        break;
                    }
                    count += group.len();
                    trees.entry(*source).or_insert_with(|| {
                        resvg::usvg::Tree::from_data(
                            FLAG_VECTORS[source - 1].1,
                            &Default::default(),
                        )
                        .expect("validated flag SVG")
                    });
                }
                let mut n = 0;
                let groups: Vec<_> = groups
                    .into_iter()
                    .take_while(|(_, pages)| {
                        let take = n < count;
                        n += pages.len();
                        take
                    })
                    .collect();
                let batches = groups
                    .into_par_iter()
                    .map(|((source, level, _, _), group)| {
                        let tree = &trees[&source];
                        let x = group.iter().map(|k| k.x).min().unwrap();
                        let y = group.iter().map(|k| k.y).min().unwrap();
                        let w = (group.iter().map(|k| k.x).max().unwrap() + 1 - x) * SIDE;
                        let h = (group.iter().map(|k| k.y).max().unwrap() + 1 - y) * SIDE;
                        let mut ink = tiny_skia::Pixmap::new(w + 2, h + 2).unwrap();
                        let s = (level as f32 * 0.25).exp2() / tree.size().height();
                        let tr = tiny_skia::Transform::from_scale(s, s)
                            .post_translate(1. - (x * SIDE) as f32, 1. - (y * SIDE) as f32);
                        resvg::render(tree, tr, &mut ink.as_mut());
                        group.into_iter().map(|k| {
                            (k, indexed_page(&ink, (k.x - x) * SIDE, (k.y - y) * SIDE))
                        }).collect::<Batch>()
                    })
                    .collect();
                let _ = tx.send((trees, batches));
            });
        }
        if !rebias && !changed.contains(&true) {
            return;
        }
        // All sources share one sorted run. A slot in the direct window
        // is relative to its source, zero denotes an empty cell.
        let mut directory = vec![0u32; (DIRECTORY - 2) * WIDTH as usize];
        let mut next = HEADER * 256;
        for (&key, &slot) in &self.resident {
            let base = HEADER * key.source;
            if directory[base] == 0 {
                directory[base] = self.bias << 16;
                directory[base+1] = next as u32;
            }
            directory[base] += 1;
            let direct = base + 2 + ((key.y % 16) * 16 + key.x % 16) as usize;
            if directory[direct] == 0 || self.wanted.contains(&key) {
                directory[direct] = directory[base] & 65535;
            }
            directory[next] = key.level << 18 | key.y << 9 | key.x;
            directory[next+1] = slot;
            next += 2;
        }
        write_texture_region(queue, &self.ink, [WIDTH,DIRECTORY as u32-2,1], 4,
            bytemuck::cast_slice(&directory), 0, wgpu::Origin3d { x:0,y:2,z:0 });
        // Deferred presentation does not submit draws. Flush staged uploads
        // per batch so they don't accumulate behind a long SVG raster job.
        if self.missing_visible() {
            queue.submit([]);
        }
    }
}
