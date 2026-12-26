//! Frontier landmarks. Centre lines are reconstructed once, independently
//! of camera scale. Only the visible transforms change after startup.
use super::*;
use crate::terrain::{ElevationSampler, SharedElevation};
use wgpu::util::DeviceExt;

mod masonry;
mod routes;

const INTERVAL: [f64; 2] = [1050., 1480.];
const END_MPP: f64 = 50_000. / camera::SCALE_TARGET_PIXELS;

struct Node {
    up: DVec3,
    connects: bool,
    tower: Option<usize>,
}

// Find a connected crest within the corridor, not the independent maximum
// of each cross section. A lateral step costs height, as does climbing in
// and out of saddles. Pin both ends to the pass/fort.
fn crest(a: Geo, b: Geo, dem: &mut ElevationSampler, roman: bool) -> io::Result<Vec<Geo>> {
    let vector = DVec2::new(
        (b[0] - a[0]) * ((a[1] + b[1]) * 0.5).to_radians().cos(),
        b[1] - a[1],
    ) * (EARTH.to_radians());
    let count = (vector.length() / 360.).ceil().max(1.) as usize;
    let step = vector.perp().normalize() * if roman { 95. } else { 205. };
    const MID: usize = 12;
    const N: usize = MID * 2 + 1;
    let point = |i: usize, j: usize| {
        let t = i as f64 / count as f64;
        shifted(
            std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t),
            step * (j as f64 - MID as f64),
        )
    };
    let mut back = Vec::with_capacity(count);
    let mut score = [f64::NEG_INFINITY; N];
    score[MID] = 0.;
    let mut last = [dem.sample(a)?; N];
    for i in 1..=count {
        let mut heights = [0.; N];
        let mut next = [f64::NEG_INFINITY; N];
        let mut from = [0; N];
        for j in 0..N {
            let h = dem.sample(point(i, j))?;
            heights[j] = h;
            let offset = j.abs_diff(MID) as f64;
            let gain = h - offset * offset * if roman { 2.8 } else { 1.4 };
            for k in j.saturating_sub(1)..=(j + 1).min(N - 1) {
                let candidate = score[k] + gain
                    - 0.56 * (last[k] - h).abs()
                    - if k == j {
                        0.
                    } else if roman {
                        8.
                    } else {
                        43.
                    };
                if candidate > next[j] {
                    next[j] = candidate;
                    from[j] = k;
                }
            }
        }
        back.push(from);
        last = heights;
        score = next;
    }
    let mut offsets = vec![MID; count + 1];
    for i in (0..count).rev() {
        offsets[i] = back[i][offsets[i + 1]];
    }
    let mut line = Vec::with_capacity(count);
    for i in 1..count {
        let p = point(i, offsets[i]);
        let lo = point(i - 1, offsets[i - 1]);
        let hi = point(i + 1, offsets[i + 1]);
        line.push(std::array::from_fn(|k| 0.25 * (lo[k] + hi[k]) + 0.5 * p[k]));
    }
    line.push(b);
    Ok(line)
}

fn trace(
    route: &[Geo],
    dem: &mut ElevationSampler,
    water: &WaterGeometry,
    roman: bool,
) -> io::Result<Vec<Node>> {
    let mut nodes = vec![Node {
        up: radial(route[0]),
        connects: false,
        tower: None,
    }];
    let mut prev = route[0];
    let mut distance = 0.;
    let mut number = 0;
    let interval = INTERVAL[usize::from(roman)];
    for pair in route.windows(2) {
        for p in crest(pair[0], pair[1], dem, roman)? {
            let up = radial(p);
            distance += nodes.last().unwrap().up.distance(up) * EARTH;
            let connects = water.land_segment(prev, p)?;
            let tower = if connects && distance >= interval {
                distance %= interval;
                number += 1;
                Some(number)
            } else {
                None
            };
            nodes.push(Node {
                up,
                connects,
                tower,
            });
            prev = p;
        }
    }
    Ok(nodes)
}

pub(super) struct Walls {
    lines: [Vec<Node>; 2],
    vertices: wgpu::Buffer,
    spans: [Range<u32>; 6],
    instances: wgpu::Buffer,
    batches: [Vec<Matrix>; 6],
    pipeline: wgpu::RenderPipeline,
}

impl Walls {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        grid: &wgpu::BindGroupLayout,
        water: &WaterGeometry,
        elevation: Option<&SharedElevation>,
    ) -> io::Result<Self> {
        let mut lines = [Vec::new(), Vec::new()];
        if let Some(source) = elevation {
            let mut dem = source.sampler();
            lines[0] = trace(routes::MING, &mut dem, water, false)?;
            lines[1] = trace(routes::HADRIAN, &mut dem, water, true)?;
        }
        let (mesh, spans) = masonry::models();
        let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Frontier masonry"),
            contents: bytemuck::cast_slice(&mesh),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let capacity = lines.iter().map(|line| {
            let spans = line.iter().filter(|n| n.connects).count();
            let towers = line.iter().filter(|n| n.tower.is_some()).count();
            let runs = line.windows(2).filter(|w| !w[0].connects && w[1].connects).count();
            spans + towers + 2 * runs
        }).sum::<usize>();
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Frontier spans and towers"),
            size: (capacity.max(1) * size_of::<Matrix>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Self {
            lines,
            vertices,
            spans,
            instances,
            batches: Default::default(),
            pipeline: pipeline(device, format, "frontier", grid, None),
        })
    }

    pub(super) fn visible(&self) -> bool {
        self.batches.iter().any(|b| !b.is_empty())
    }

    pub(super) fn prepare(&mut self, queue: &wgpu::Queue, view: &View, active: bool) {
        for batch in &mut self.batches {
            batch.clear();
        }
        if !active || view.mpp >= END_MPP {
            return;
        }
        let [w, h] = view.size;
        let centre = DVec3::from_array(view.projection.axes[2]);
        let reach = (view.reach + 3000. / EARTH).powi(2);
        let clip = |p: DVec2| {
            [
                2. * p.x / w - 1.,
                1. - 2. * p.y / h,
                0.5 + (0.5 - p.y / h) * view.sin / (4. * view.cos),
            ]
        };
        let axis = |d: DVec2| {
            [
                2. * d.x / w,
                -2. * d.y / h,
                -d.y * view.sin / (4. * h * view.cos),
            ]
        };
        let project = |n: &Node| {
            view.projection
                .project(n.up.to_array())
                .map(DVec2::from_array)
        };
        let alpha = 1. - camera::smooth(440., END_MPP, view.mpp);
        for (kind, line) in self.lines.iter().enumerate() {
            // Exaggerate the cross section at map scale, never the route length.
            let width = if kind == 0 { 5.4 } else { 4.1 };
            let px = width * (1. - 0.48 * camera::smooth(70., 300., view.mpp));
            let rise = px * if kind == 0 { 1.12 } else { 0.82 };
            let vertical = [0., 2. * view.sin * rise / h, -view.cos * rise / (4. * h)];
            for (i, node) in line.iter().enumerate().skip(1) {
                if !node.connects || node.up.distance_squared(centre) > reach {
                    continue;
                }
                let (Some(a), Some(b)) = (project(&line[i - 1]), project(node)) else {
                    continue;
                };
                if a.x.max(b.x) < -20.
                    || a.y.max(b.y) < -60.
                    || a.x.min(b.x) > w + 20.
                    || a.y.min(b.y) > h + 60.
                {
                    continue;
                }
                let flat = |d: DVec2| DVec2::new(d.x, d.y / view.cos);
                let screen = |d: DVec2| axis(DVec2::new(d.x, d.y * view.cos) * px);
                let span = flat(b - a);
                let Some(dir) = span.try_normalize() else { continue; };
                let join = |other: DVec2| {
                    // Bound each corner to its own half of the shorter span.
                    // Both sides compute the same limit, even on a switchback.
                    let unit = other.normalize_or_zero();
                    let m = (dir + unit).normalize_or_zero();
                    let cosine = ((1. + dir.dot(unit)) * 0.5).max(0.).sqrt();
                    let sine = ((1. - dir.dot(unit)) * 0.5).max(0.).sqrt();
                    let limit = 0.96 * span.length().min(other.length());
                    screen(m.perp() / cosine.max(0.65).max(px * sine / limit.max(1e-6)))
                };
                let previous = line[i - 1].connects;
                let next = line.get(i + 1).filter(|n| n.connects);
                let left = if previous {
                    join(flat(a - project(&line[i - 2]).unwrap_or(a)))
                } else {
                    screen(dir.perp())
                };
                let right = if let Some(n) = next {
                    join(flat(project(n).unwrap_or(b) - b))
                } else {
                    screen(dir.perp())
                };
                // Fourth components carry the end miter. Both adjacent
                // spans therefore use identical corners at a bend.
                let row = |[x, y, z]: [f64; 3], v: f64| [x as f32, y as f32, z as f32, v as f32];
                let matrix = |origin, along, first: [f64; 3], last: [f64; 3], fade| {
                    Matrix([
                        row(first, last[0]),
                        row(vertical, last[1]),
                        row(along, last[2]),
                        row(origin, fade),
                    ])
                };
                // Store both absolute clip endpoints. Reconstructing the far one
                // by adding a rounded delta risks a depth seam at every joint.
                let course = |a, b, left, right| {
                    let mut m = matrix(clip(a), clip(b), left, right, alpha);
                    m.0[1][0] = if kind == 0 { view.mpp as f32 } else { -1. };
                    m
                };
                let base = kind * 3;
                self.batches[base].push(course(a, b, left, right));
                if !previous {
                    self.batches[base + 2].push(course(a, a - (b - a), left, left));
                }
                if next.is_none() {
                    self.batches[base + 2].push(course(b, b + (b - a), right, right));
                }
                if let Some(no) = node.tower {
                    // Preserve a legible run of curtain between towers. Fade
                    // alternate nodes as projected intervals fall below 20 px.
                    let interval = INTERVAL[kind];
                    let spacing = interval * (1 << no.trailing_zeros().min(4)) as f64 / view.mpp;
                    let fade = camera::smooth(17., 24., spacing);
                    if fade > 0. {
                        let across = screen(dir.perp());
                        self.batches[base + 1].push(matrix(
                            clip(b),
                            screen(dir),
                            across,
                            across,
                            fade * alpha,
                        ));
                    }
                }
            }
        }
        let mut offset = 0;
        for batch in self.batches.iter().filter(|b| !b.is_empty()) {
            let bytes = bytemuck::cast_slice(batch);
            queue.write_buffer(&self.instances, offset, bytes);
            offset += bytes.len() as u64;
        }
    }

    pub(super) fn warm_draw(&self, pass: &mut wgpu::RenderPass<'_>, scratch: &wgpu::Buffer) {
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, scratch.slice(..));
        pass.draw(self.spans[0].clone(), 0..1);
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        if !self.visible() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        let mut start = 0;
        for (span, batch) in self.spans.iter().zip(&self.batches) {
            let end = start + batch.len() as u32;
            if end > start {
                pass.draw(span.clone(), start..end);
            }
            start = end;
        }
    }
}
