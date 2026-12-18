//! A bounded, uncompressed cache of visible SVG fragments. The key is in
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

struct Batch {
    pixels: tiny_skia::Pixmap,
    origin: [u32; 2],
    pages: Vec<Key>,
}

// One raster job per target. The worker owns the SVG trees while busy.
// Only the render thread assigns slots, after rechecking the current view.
type Trees = BTreeMap<usize, resvg::usvg::Tree>;
type Job = mpsc::Receiver<(Trees, Vec<Batch>)>;

// One texel of the same SVG on each side keeps bilinear samples inside
// their own slot even at the join between two independently drawn pages.
const SLOT: u32 = 128;
const SIDE: u32 = SLOT - 2;
const COUNT: usize = 768;
// One key and one physical slot per entry, then a direct lookup window.
const DIRECT: usize = COUNT * 2 + 1;
const STRIDE: usize = DIRECT + 16 * 16;
// The first 256 rows hold the directory and 16 exact pose words.
const COLUMNS: u32 = 16;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    level: u32,
    y: u32,
    x: u32,
}

pub(super) struct Pages {
    wanted: BTreeSet<Key>,
    required: BTreeSet<Key>,
    bias: u32,
    job: Option<Job>,
    pub(super) ink: wgpu::Texture,
    capacity: usize,
    trees: Trees,
    resident: BTreeMap<Key, u32>,
    recent: BTreeMap<Key, u64>,
    generation: u64,
    last: Option<(u64, Camera)>,
    coverage: Option<(u64, f64, [f64; 4])>,
}

impl Pages {
    pub fn new(texture: &wgpu::Texture) -> Self {
        Self {
            wanted: BTreeSet::new(),
            required: BTreeSet::new(),
            bias: 0,
            job: None,
            ink: texture.clone(),
            capacity: 0,
            trees: BTreeMap::new(),
            resident: BTreeMap::new(),
            recent: BTreeMap::new(),
            generation: 0,
            last: None,
            coverage: None,
        }
    }

    pub fn usage(&self) -> [usize; 3] {
        [self.wanted.len(), self.resident.len(), self.bias as usize]
    }

    pub fn missing_visible(&self) -> bool {
        self.required
            .iter()
            .any(|key| !self.resident.contains_key(key))
    }

    pub fn pending(&self) -> bool {
        self.wanted
            .iter()
            .any(|key| !self.resident.contains_key(key))
    }

    pub fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frames: &TerritoryFrames,
        flags: &[FlagUniform],
        camera: &Camera,
        size: [u32; 2],
        changed: bool,
        resolved: bool,
        legacy: bool,
    ) {
        let version = frames.political_runs().version.wrapping_mul(4)
            + 2 * u64::from(resolved)
            + u64::from(legacy);
        if flags.is_empty() {
            return;
        }
        if !changed
            && self.last.as_ref().is_some_and(|(v, c)| {
                *v == version
                    && c.mpp == camera.mpp
                    && c.screen_offset_x == camera.screen_offset_x
                    && c.axes.iter().zip(camera.axes).all(|(a, b)| {
                        a.iter()
                            .zip(b)
                            .all(|(x, y)| (x - y).abs() * EARTH < 8. * camera.mpp)
                    })
            })
        {
            if self.pending() {
                self.advance(queue, false);
            }
            return;
        }
        self.last = Some((version, camera.clone()));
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
            && !changed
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
            return;
        }
        self.coverage = None;
        // Conservatively cull hidden globe runs before budgeting SVG ink.
        // The chord to any point of a run is bounded by its angular radius.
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
                    let [source, aspect, pennant, _] = flags[owner].vector;
                    if source == 0. || !visible([a, b, c, d]) {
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
                            let center = (west + east) * 0.5;
                            let metric = mid.to_radians().cos().max(0.001);
                            let width_as_height = (east - west) * metric / aspect;
                            let height = if pennant > 0. {
                                mid -= 0.05 * (north - south);
                                0.32 * (north - south).min(width_as_height)
                            } else {
                                (north - south).max(width_as_height)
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
                    frames.flag_spans(area, resolved, &mut emit);
                }
            };
            collect(bounds, &mut wanted, COUNT);
            if wanted.len() <= COUNT {
                if camera.mpp >= start {
                    required.clone_from(&wanted);
                }
                // Cover all edges symmetrically. On dense coastlines back
                // off the margin instead of dropping the southern rows.
                if local && wanted.len() < 640 && bias == 0 {
                    let core = wanted.clone();
                    for fraction in [1., 0.4, 0.15] {
                        let area =
                            std::array::from_fn(|i| bounds[i] + fraction * (ahead[i] - bounds[i]));
                        collect(area, &mut wanted, 640);
                        if wanted.len() <= 640 {
                            self.coverage = Some((version, ink_mpp, area));
                            break;
                        }
                        wanted.clone_from(&core);
                    }
                }
                break;
            }
            bias += 1;
        }
        self.required = required;
        if wanted.len().max(1) > self.capacity {
            // Grow only on demand, in 4 MiB increments. An overview and
            // a close survey never need simultaneous GPU allocations.
            self.capacity = (wanted.len() + if local { 48 } else { 1 })
                .min(COUNT)
                .next_multiple_of(64);
            let dims = [
                COLUMNS * SLOT,
                256 + self.capacity as u32 / COLUMNS * SLOT,
                1,
            ];
            let next = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Visible SVG pages"),
                size: super::extent(dims),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            if self.ink.width() > 16 {
                let mut encoder = device.create_command_encoder(&Default::default());
                encoder.copy_texture_to_texture(
                    self.ink.as_image_copy(),
                    next.as_image_copy(),
                    self.ink.size(),
                );
                queue.submit([encoder.finish()]);
            }
            self.ink = next;
            write_texture_region(
                queue,
                &self.ink,
                [16, 256, 1],
                4,
                bytemuck::cast_slice(flags),
                0,
                wgpu::Origin3d::ZERO,
            );
        }
        if self.wanted != wanted || self.bias != bias {
            self.generation += 1;
            for key in self.resident.keys().filter(|k| wanted.contains(k)) {
                self.recent.insert(*key, self.generation);
            }
            self.wanted = wanted;
            let rebias = self.bias != bias;
            self.bias = bias;
            self.advance(queue, rebias);
        } else if self.pending() {
            self.advance(queue, false);
        }
    }

    fn advance(&mut self, queue: &wgpu::Queue, rebias: bool) {
        let mut changed = [false; 256];
        if rebias {
            for key in self.resident.keys() {
                changed[key.source] = true;
            }
        }
        if let Some((trees, batches)) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.job = None;
            self.trees = trees;
            for batch in batches {
                // Retain the preceding scale until the incoming pixels actually
                // need those slots. Never evict an exact current-view page.
                let incoming = batch
                    .pages
                    .iter()
                    .filter(|k| self.wanted.contains(k))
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
                        self.recent.remove(&key);
                    }
                }
                let mut used = [false; COUNT];
                for &slot in self.resident.values() {
                    used[slot as usize] = true;
                }
                let mut free = (0..self.capacity).filter(|&i| !used[i]);
                let [x, y] = batch.origin;
                let w = batch.pixels.width();
                for k in batch.pages {
                    if !self.wanted.contains(&k) {
                        continue;
                    }
                    let slot = free.next().unwrap() as u32;
                    self.resident.insert(k, slot);
                    self.recent.insert(k, self.generation);
                    changed[k.source] = true;
                    let offset = ((k.y - y) * w + (k.x - x)) * SIDE * 4;
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.ink,
                            mip_level: 0,
                            aspect: wgpu::TextureAspect::All,
                            origin: wgpu::Origin3d {
                                x: slot % 16 * SLOT,
                                y: 256 + slot / 16 * SLOT,
                                z: 0,
                            },
                        },
                        batch.pixels.data(),
                        wgpu::TexelCopyBufferLayout {
                            offset: u64::from(offset),
                            bytes_per_row: Some(w * 4),
                            rows_per_image: None,
                        },
                        extent([SLOT, SLOT, 1]),
                    );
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
                        Batch {
                            pixels: ink,
                            origin: [x, y],
                            pages: group,
                        }
                    })
                    .collect();
                let _ = tx.send((trees, batches));
            });
        }
        if !changed.contains(&true) {
            return;
        }
        // Only inserted/evicted sources and scale changes invalidate the
        // directory. A direct-window collision falls back to exact search.
        let mut rows = BTreeMap::new();
        for (source, dirty) in changed.iter().enumerate() {
            if !dirty {
                continue;
            }
            let mut row = vec![0u32; STRIDE];
            row[DIRECT..].fill(u32::MAX);
            rows.insert(source, row);
        }
        for (&k, &slot) in &self.resident {
            let Some(row) = rows.get_mut(&k.source) else {
                continue;
            };
            row[0] += 1;
            let i = row[0] as usize;
            row[i] = k.level << 18 | k.y << 9 | k.x;
            row[i + COUNT] = slot;
            let direct = DIRECT + ((k.y % 16) * 16 + k.x % 16) as usize;
            if row[direct] == u32::MAX || self.wanted.contains(&k) {
                row[direct] = row[0];
            }
        }
        for (source, mut row) in rows {
            row[0] |= self.bias << 16;
            write_texture_region(
                queue,
                &self.ink,
                [STRIDE as u32, 1, 1],
                4,
                bytemuck::cast_slice(&row),
                0,
                wgpu::Origin3d {
                    x: 16,
                    y: source as u32,
                    z: 0,
                },
            );
        }
        // Deferred presentation does not submit draws. Flush staged uploads
        // per batch so they don't accumulate behind a long SVG raster job.
        if self.missing_visible() {
            queue.submit([]);
        }
    }
}
