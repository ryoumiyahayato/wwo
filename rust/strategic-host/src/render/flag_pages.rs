//! A bounded, uncompressed cache of visible SVG fragments. The key is in
//! flag space, so a pan only rasterizes newly exposed parts of the drawing.
use super::*;
use crate::{camera::geographic, flag_territory::TerritoryFrames, politics::FLAG_VECTORS};
use std::collections::BTreeMap;

const SIDE: u32 = 128;
const COUNT: usize = 256;
const STRIDE: usize = COUNT + 1;
pub(super) const BYTES: usize = 4 * COUNT * (SIDE as usize * SIDE as usize + STRIDE);

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    source: usize,
    level: u32,
    y: u32,
    x: u32,
}

pub(super) struct Pages {
    pub needs_bitmap: bool,
    pub table: wgpu::Texture,
    pub ink: wgpu::Texture,
    trees: BTreeMap<usize, resvg::usvg::Tree>,
    resident: BTreeMap<Key, u32>,
    last: Option<(u64, Camera)>,
}

impl Pages {
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            needs_bitmap: false,
            table: create_texture(
                device,
                [STRIDE as u32, 256, 1],
                wgpu::TextureFormat::Rgba8Unorm,
            ),
            ink: create_texture(
                device,
                [16 * SIDE, 16 * SIDE, 1],
                wgpu::TextureFormat::Rgba8Unorm,
            ),
            trees: BTreeMap::new(),
            resident: BTreeMap::new(),
            last: None,
        }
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
        let mut wanted = BTreeMap::new();
        // Quantize the SVG scale in quarter octaves. Page coordinates and
        // raster origin never depend on the camera's fractional pixel phase.
        self.needs_bitmap = false;
        let mut bias = 0u32;
        loop {
            wanted.clear();
            frames.flag_spans(
                bounds,
                |owner, [west, south, mut east, north], [a, b, c, d]| {
                    let [source, aspect, ..] = flags[owner].vector;
                    if source == 0. {
                        self.needs_bitmap |= flags[owner].rotation[2] != 0.;
                        return;
                    }
                    if wanted.len() > COUNT {
                        return;
                    }
                    if west > east {
                        east += 360.;
                    }
                    let mid = (north + south) * 0.5;
                    let center = (west + east) * 0.5;
                    let metric = mid.to_radians().cos().max(0.001);
                    let height = (north - south)
                        .max((east - west) * metric / aspect)
                        .max(0.000001);
                    let pixels = height * 111195. / camera.mpp as f32;
                    let level = ((pixels.log2() * 4.).ceil() as u32)
                        .min(63)
                        .saturating_sub(bias);
                    let scale = (level as f32 * 0.25).exp2();
                    let delta = 360. * ((center - (a + c) * 0.5) / 360.).round();
                    let x =
                        |l: f32| ((l + delta - center) * metric / height + aspect * 0.5) * scale;
                    let y = |l: f32| ((mid - l) / height + 0.5) * scale;
                    let pad = (scale / pixels.max(1.) * 6.).min(16.);
                    let pages = |lo: f32, hi: f32, max: f32| {
                        let last = (max.floor() - 1.).max(0.);
                        ((lo - pad).clamp(0., last) as u32 / SIDE)
                            ..=((hi + pad).clamp(0., last) as u32 / SIDE)
                    };
                    for iy in pages(y(d), y(b), scale) {
                        for ix in pages(x(a), x(c), aspect * scale) {
                            wanted.insert(
                                Key {
                                    source: source as usize,
                                    level,
                                    x: ix,
                                    y: iy,
                                },
                                0u32,
                            );
                            if wanted.len() > COUNT {
                                return;
                            }
                        }
                    }
                },
            );
            if wanted.len() <= COUNT {
                break;
            }
            bias += 1;
        }
        let mut used = [false; COUNT];
        for (k, slot) in &mut wanted {
            if let Some(&old) = self.resident.get(k) {
                used[old as usize] = true;
                *slot = old;
            }
        }
        let mut free = (0..COUNT).filter(|&i| !used[i]);
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (&k, slot) in &mut wanted {
            if self.resident.contains_key(&k) {
                continue;
            }
            *slot = free.next().unwrap() as u32;
            // Bound temporary rasters even for disjoint islands at a common scale.
            groups
                .entry((k.source, k.level, k.x / 12, k.y / 12))
                .or_default()
                .push((k, *slot));
        }
        for ((source, level, _, _), group) in groups {
            let tree = self.trees.entry(source).or_insert_with(|| {
                resvg::usvg::Tree::from_data(FLAG_VECTORS[source - 1].1, &Default::default())
                    .expect("validated flag SVG")
            });
            let x = group.iter().map(|(k, _)| k.x).min().unwrap();
            let y = group.iter().map(|(k, _)| k.y).min().unwrap();
            let w = (group.iter().map(|(k, _)| k.x).max().unwrap() + 1 - x) * SIDE;
            let h = (group.iter().map(|(k, _)| k.y).max().unwrap() + 1 - y) * SIDE;
            let mut ink = tiny_skia::Pixmap::new(w, h).unwrap();
            let s = (level as f32 * 0.25).exp2() / tree.size().height();
            let tr = tiny_skia::Transform::from_scale(s, s)
                .post_translate(-((x * SIDE) as f32), -((y * SIDE) as f32));
            resvg::render(tree, tr, &mut ink.as_mut());
            for (k, slot) in group {
                let offset = ((k.y - y) * w + (k.x - x)) * SIDE * 4;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.ink,
                        mip_level: 0,
                        aspect: wgpu::TextureAspect::All,
                        origin: wgpu::Origin3d {
                            x: slot % 16 * SIDE,
                            y: slot / 16 * SIDE,
                            z: 0,
                        },
                    },
                    ink.data(),
                    wgpu::TexelCopyBufferLayout {
                        offset: u64::from(offset),
                        bytes_per_row: Some(w * 4),
                        rows_per_image: None,
                    },
                    extent([SIDE, SIDE, 1]),
                );
            }
        }
        let mut table = vec![0u32; STRIDE * 256];
        for (&k, &slot) in &wanted {
            let row = k.source * STRIDE;
            table[row] += 1;
            let index = row + table[row] as usize;
            table[index] = slot << 24 | k.level << 18 | k.y << 9 | k.x;
        }
        for header in table.iter_mut().step_by(STRIDE) {
            *header |= bias << 16;
        }
        write_texture(
            queue,
            &self.table,
            [STRIDE as u32, 256, 1],
            4,
            bytemuck::cast_slice(&table),
        );
        self.resident = wanted;
    }
}
