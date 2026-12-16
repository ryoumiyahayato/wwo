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
type Job = mpsc::Receiver<(Trees, Batch)>;

// One texel of the same SVG on each side keeps bilinear samples inside
// their own slot even at the join between two independently drawn pages.
const SLOT: u32 = 128;
const SIDE: u32 = SLOT - 2;
const COUNT: usize = 256;
const DIRECT: usize = COUNT + 1 + 64;
const STRIDE: usize = DIRECT + 16 * 16;
pub(super) const BYTES: usize = 4 * COUNT * (SLOT as usize * SLOT as usize + STRIDE);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    level: u32,
    y: u32,
    x: u32,
}

pub(super) struct Pages {
    wanted: BTreeSet<Key>,
    bias: u32,
    job: Option<Job>,
    pub table: wgpu::Texture,
    pub ink: wgpu::Texture,
    trees: Trees,
    resident: BTreeMap<Key, u32>,
    recent: BTreeMap<Key, u64>,
    generation: u64,
    last: Option<(u64, Camera)>,
}

impl Pages {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            wanted: BTreeSet::new(),
            bias: 0,
            job: None,
            table: create_texture(
                device,
                [STRIDE as u32, 256, 1],
                wgpu::TextureFormat::Rgba8Unorm,
            ),
            ink: create_texture(
                device,
                [16 * SLOT, 16 * SLOT, 1],
                wgpu::TextureFormat::Rgba8Unorm,
            ),
            trees: BTreeMap::new(),
            resident: BTreeMap::new(),
            recent: BTreeMap::new(),
            generation: 0,
            last: None,
        }
    }

    pub fn pending(&self) -> bool {
        self.wanted.iter().any(|key| !self.resident.contains_key(key))
    }

    pub fn update(
        &mut self,
        queue: &wgpu::Queue,
        frames: &TerritoryFrames,
        flags: &[FlagUniform],
        camera: &Camera,
        size: [u32; 2],
        changed: bool,
    ) {
        let version = frames.political_runs().version;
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
        for i in 0..=8 {
            let t = i as f64 / 8.;
            for [x, y] in [[t, 0.], [t, 1.], [0., t], [1., t]] {
                if let Some(p) = camera.vector([x * (w + 64.) - 32., y * (h + 64.) - 32.], size) {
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
        if lat.abs() + camera.extent(size, 40.).to_degrees() >= 90. {
            bounds = [
                lon - 180.,
                bounds[1].min(90. * lat.signum()),
                lon + 180.,
                bounds[3].max(90. * lat.signum()),
            ];
        }
        let mut wanted = BTreeSet::new();
        // Quantize the SVG scale in quarter octaves. Page coordinates and
        // raster origin never depend on the camera's fractional pixel phase.
        let mut bias = 0u32;
        loop {
            wanted.clear();
            // Adjacent rows of one country often cover the same atlas pages.
            // Reuse only identical geographic frames and fully covered ranges.
            let mut projections = [None::<Projection>; 256];
            let mut covered = [None; 256];
            frames.flag_spans(
                bounds,
                |owner, [west, south, mut east, north], [a, b, c, d]| {
                    let [source, aspect, pennant, _] = flags[owner].vector;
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
                            let center = (west + east) * 0.5;
                            let metric = mid.to_radians().cos().max(0.001);
                            let width_as_height = (east - west) * metric / aspect;
                            let height = if pennant > 0. {
                                mid -= 0.05 * (north - south);
                                0.32 * (north - south).min(width_as_height)
                            } else {
                                (north - south).max(width_as_height)
                            }.max(0.000001);
                            let pixels = height * 111195. / camera.mpp as f32;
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
                        if level == z && rect.3 == top && rect.4 == bottom
                            && rect.1 <= right + 1 && rect.2 + 1 >= left {
                            rect.1 = rect.1.min(left);
                            rect.2 = rect.2.max(right);
                        } else if level == z && rect.1 == left && rect.2 == right
                            && rect.3 <= bottom + 1 && rect.4 + 1 >= top {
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
                            if wanted.len() > COUNT {
                                return false;
                            }
                        }
                    }
                    true
                },
            );
            if wanted.len() <= COUNT {
                break;
            }
            bias += 1;
        }
        if self.wanted != wanted || self.bias != bias {
            self.generation += 1;
            for key in self.resident.keys().filter(|k| wanted.contains(k)) {
                self.recent.insert(*key, self.generation);
            }
            self.wanted = wanted;
            self.bias = bias;
            self.advance(queue, true);
        } else if self.pending() {
            self.advance(queue, false);
        }
    }

    fn advance(&mut self, queue: &wgpu::Queue, mut dirty: bool) {
        if let Some((trees, batch)) = self.job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.job = None;
            self.trees = trees;
            // Retain the preceding scale until the incoming pixels actually
            // need those slots. Never evict an exact current-view page.
            let incoming = batch.pages.iter().filter(|k| self.wanted.contains(k)).count();
            let evict = (self.resident.len() + incoming).saturating_sub(COUNT);
            if evict > 0 {
                let mut stale: Vec<_> = self.recent.iter()
                    .filter(|(k, _)| !self.wanted.contains(k))
                    .map(|(&k, &age)| (age, k)).collect();
                stale.sort_unstable();
                for (_, key) in stale.into_iter().take(evict) {
                    self.resident.remove(&key);
                    self.recent.remove(&key);
                }
            }
            let mut used = [false; COUNT];
            for &slot in self.resident.values() {
                used[slot as usize] = true;
            }
            let mut free = (0..COUNT).filter(|&i| !used[i]);
            let [x, y] = batch.origin;
            let w = batch.pixels.width();
            for k in batch.pages {
                if !self.wanted.contains(&k) {
                    continue;
                }
                let slot = free.next().unwrap() as u32;
                self.resident.insert(k, slot);
                self.recent.insert(k, self.generation);
                dirty = true;
                let offset = ((k.y - y) * w + (k.x - x)) * SIDE * 4;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.ink,
                        mip_level: 0,
                        aspect: wgpu::TextureAspect::All,
                        origin: wgpu::Origin3d {
                            x: slot % 16 * SLOT,
                            y: slot / 16 * SLOT,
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
            // Re-evaluate demand between groups, so rapid wheel input never
            // queues a backlog of obsolete scales. Fill the largest area first.
            let ((source, level, _, _), group) = groups
                .into_iter()
                .max_by_key(|(_, pages)| pages.len())
                .unwrap();
            let (tx, rx) = mpsc::channel();
            self.job = Some(rx);
            let mut trees = std::mem::take(&mut self.trees);
            rayon::spawn(move || {
                let tree = trees.entry(source).or_insert_with(|| {
                    resvg::usvg::Tree::from_data(FLAG_VECTORS[source - 1].1, &Default::default())
                        .expect("validated flag SVG")
                });
                let x = group.iter().map(|k| k.x).min().unwrap();
                let y = group.iter().map(|k| k.y).min().unwrap();
                let w = (group.iter().map(|k| k.x).max().unwrap() + 1 - x) * SIDE;
                let h = (group.iter().map(|k| k.y).max().unwrap() + 1 - y) * SIDE;
                let mut ink = tiny_skia::Pixmap::new(w + 2, h + 2).unwrap();
                let s = (level as f32 * 0.25).exp2() / tree.size().height();
                let tr = tiny_skia::Transform::from_scale(s, s)
                    .post_translate(1. - (x * SIDE) as f32, 1. - (y * SIDE) as f32);
                resvg::render(tree, tr, &mut ink.as_mut());
                let _ = tx.send((
                    trees,
                    Batch {
                        pixels: ink,
                        origin: [x, y],
                        pages: group,
                    },
                ));
            });
        }
        if !dirty {
            return;
        }
        let mut table = vec![0u32; STRIDE * 256];
        // Cache a 16x16 window of exact page addresses for each drawing.
        // If multiple levels overlap, the sorted directory still covers all.
        for row in table.chunks_exact_mut(STRIDE) {
            row[DIRECT..].fill(u32::MAX);
        }
        for (&k, &slot) in &self.resident {
            let row = k.source * STRIDE;
            table[row] += 1;
            let index = row + table[row] as usize;
            table[index] = slot << 24 | k.level << 18 | k.y << 9 | k.x;
            let direct = row + DIRECT + ((k.y % 16) * 16 + k.x % 16) as usize;
            if table[direct] == u32::MAX || self.wanted.contains(&k) {
                table[direct] = table[index];
            }
        }
        for row in table.chunks_exact_mut(STRIDE) {
            let count = row[0] as usize;
            if count == 0 { continue; }
            // For a missing tile try the closest resident scale of this
            // drawing, never a tile from another flag sharing the texture.
            for level in 0..64u32 {
                let alt = row[1..=count].iter().map(|word| (word >> 18) & 63)
                    .filter(|&z| z != level).min_by_key(|z| z.abs_diff(level));
                row[COUNT + 1 + level as usize] = alt.map_or(0, |z| z + 1);
            }
            row[0] |= self.bias << 16;
        }
        write_texture(
            queue,
            &self.table,
            [STRIDE as u32, 256, 1],
            4,
            bytemuck::cast_slice(&table),
        );
    }
}
