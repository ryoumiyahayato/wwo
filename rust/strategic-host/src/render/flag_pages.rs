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
// One key and one physical slot per entry, then a direct lookup window.
const DIRECT: usize = COUNT * 2 + 1;
const STRIDE: usize = DIRECT + 16 * 16;
// The first 256 rows hold the directory and 16 exact pose words. Each
// 128² page occupies 64x64 RGBA texels (four indices per texel) and
// four rows of premultiplied colours. Max 14.75 MiB including directory.
const PACKED: u32 = SLOT / 2;
const ROWS: u32 = PACKED + 4;
const COLUMNS: u32 = 32;
const FAR_COUNT: usize = 448;
// The directory stores opaque, uniform pages inline as little-endian RGBA.
// Slot numbers always have a zero high byte.
const SOLID: u32 = 0xff00_0000;
const fn atlas_height(count: usize) -> u32 {
    256 + count as u32 / COLUMNS * ROWS
}
const _: () = assert!(COLUMNS * PACKED * atlas_height(COUNT) * 4 <= 15 * 1024 * 1024);

fn slot_origin(slot: u32) -> wgpu::Origin3d {
    wgpu::Origin3d {
        x: slot % COLUMNS * PACKED,
        y: 256 + slot / COLUMNS * ROWS,
        z: 0,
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
        // Hysteresis keeps a short pan from reallocating the atlas.
        // A return to the whole globe releases the larger allocation.
        let far = camera.mpp >= 10_000. && wanted.len() <= FAR_COUNT;
        let capacity = if far && (self.capacity <= FAR_COUNT || wanted.len() <= FAR_COUNT - 32) {
            FAR_COUNT
        } else {
            COUNT
        };
        let shrinking = capacity < self.capacity;
        if capacity != self.capacity {
            let dims = [COLUMNS * PACKED, atlas_height(capacity), 1];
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
                // Rebuild the directory on shrink. Retain visible pixels
                // even when their old slot lies beyond the new allocation.
                if shrinking {
                    self.resident.retain(|key, _| wanted.contains(key));
                    self.recent.retain(|key, _| wanted.contains(key));
                    for (i, slot) in self.resident.values_mut().filter(|s| **s < SOLID).enumerate() {
                        let mut from = self.ink.as_image_copy();
                        let mut to = next.as_image_copy();
                        from.origin = slot_origin(*slot);
                        *slot = i as u32;
                        to.origin = slot_origin(*slot);
                        encoder.copy_texture_to_texture(from, to, super::extent([PACKED, ROWS, 1]));
                    }
                } else {
                    encoder.copy_texture_to_texture(
                        self.ink.as_image_copy(), next.as_image_copy(), self.ink.size(),
                    );
                }
                queue.submit([encoder.finish()]);
            }
            self.capacity = capacity;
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
        if self.wanted != wanted || self.bias != bias || shrinking {
            self.generation += 1;
            for key in self.resident.keys().filter(|k| wanted.contains(k)) {
                self.recent.insert(*key, self.generation);
            }
            self.wanted = wanted;
            let rebias = self.bias != bias || shrinking;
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
                        self.recent.remove(&key);
                    }
                }
                let mut used = [false; COUNT];
                for &slot in self.resident.values() {
                    if slot < SOLID {
                        used[slot as usize] = true;
                    }
                }
                let mut free = (0..self.capacity).filter(|&i| !used[i]);
                for (k, pixels) in batch {
                    if !self.wanted.contains(&k) || self.resident.contains_key(&k) {
                        continue;
                    }
                    let (indices, palette) = pixels.split_at((SLOT * SLOT) as usize);
                    let slot = if palette[3] == 255 && indices.iter().all(|&i| i == 0) {
                        u32::from_le_bytes(palette[..4].try_into().unwrap())
                    } else {
                        let slot = free.next().unwrap() as u32;
                        write_texture_region(queue, &self.ink, [PACKED, ROWS, 1], 4, &pixels, 0, slot_origin(slot));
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
