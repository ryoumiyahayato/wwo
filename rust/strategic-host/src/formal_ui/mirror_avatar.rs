//! Light portrait-only mesh and camera. No simulation or frame wakeup.
use crate::overlay::Mesh;
use glam::{Quat, Vec3};
use std::{
    cell::RefCell,
    f32::consts::{PI, TAU},
    sync::OnceLock,
    time::Instant,
};

const W: usize = 88;
const H: usize = 124;
const S: usize = 2;
const SW: usize = W * S;
const SH: usize = H * S;
const GLASS: [f32; 4] = [0.508, 0.533, 0.393, 0.336];
const GLASS_COLOR: [u8; 4] = [27, 43, 55, 255];

const SKIN: Vec3 = Vec3::new(183., 144., 120.);
const HAIR: Vec3 = Vec3::new(69., 57., 49.);
const COAT: Vec3 = Vec3::new(70., 91., 100.);
const SHIRT: Vec3 = Vec3::new(163., 160., 143.);
const LAPEL: Vec3 = Vec3::new(81., 100., 107.);
const TIE: Vec3 = Vec3::new(113., 60., 51.);
const BLOUSE: Vec3 = Vec3::new(172., 153., 122.);
const BUN: Vec3 = Vec3::new(99., 62., 44.);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Preset {
    Man,
    Woman,
}

impl Preset {
    fn scale(self) -> Vec3 {
        match self {
            Self::Man => Vec3::new(1.21, 1.08, 1.08),
            Self::Woman => Vec3::new(1.12, 1.14, 0.98),
        }
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    p: Vec3,
    n: Vec3,
}

#[derive(Clone, Copy)]
enum Surface {
    Face { blink: f32, preset: Preset },
    Coat,
    Blouse,
    Hair(Preset),
    Plain(Vec3),
}

#[derive(Clone, Copy)]
struct Sample {
    xy: [f32; 2],
    reciprocal_depth: f32,
    light: f32,
    model: Vec3,
}

type PixelRun = (usize, usize, usize, [u8; 4]);

struct Portrait {
    pose: Option<(u128, Preset)>,
    depth: Box<[f32]>,
    colors: Box<[[u8; 3]]>,
    runs: Vec<PixelRun>,
}

impl Portrait {
    fn new() -> Self {
        Self {
            pose: None,
            depth: vec![0.; SW * SH].into_boxed_slice(),
            colors: vec![[0; 3]; SW * SH].into_boxed_slice(),
            runs: Vec::new(),
        }
    }

    fn triangle(
        &mut self,
        vertices: [Vertex; 3],
        surface: Surface,
        transform: impl Fn(Vertex) -> Vertex,
    ) {
        let key = Vec3::new(-0.43, 0.49, 0.76);
        let [a, b, c] = vertices.map(|local| {
            let v = transform(local);
            let z = 1. / (6.2 - v.p.z);
            let perspective = 6.2 * z; // Fixed portrait camera; no game camera coupling.
            Sample {
                xy: [
                    SW as f32 * (GLASS[0] + v.p.x * 0.52 * perspective),
                    SH as f32 * (0.665 - v.p.y * 0.365 * perspective),
                ],
                reciprocal_depth: z,
                light: 0.62 + 0.52 * v.n.dot(key).max(0.),
                model: local.p,
            }
        });
        let edge = |[ax, ay]: [f32; 2], [bx, by]: [f32; 2], [px, py]: [f32; 2]| {
            (bx - ax) * (py - ay) - (by - ay) * (px - ax)
        };
        let area = edge(a.xy, b.xy, c.xy);
        if area.abs() < 0.01 {
            return;
        }
        let span = |dim: usize, limit: usize| {
            let low = a.xy[dim].min(b.xy[dim]).min(c.xy[dim]).floor();
            let high = a.xy[dim].max(b.xy[dim]).max(c.xy[dim]).ceil();
            low.max(0.) as usize..high.min(limit as f32) as usize
        };
        for y in span(1, SH) {
            for x in span(0, SW) {
                let [px, py] = [x as f32 + 0.5, y as f32 + 0.5];
                let [cx, cy, rx, ry] = GLASS;
                let u = (px / SW as f32 - cx) / rx;
                let v = (py / SH as f32 - cy) / ry;
                if u * u + v * v > 0.985 {
                    continue;
                }
                let p = [px, py];
                let s = edge(b.xy, c.xy, p) / area;
                let t = edge(c.xy, a.xy, p) / area;
                let w = 1. - s - t;
                if s < 0. || t < 0. || w < 0. {
                    continue;
                }
                let weights = [
                    s * a.reciprocal_depth,
                    t * b.reciprocal_depth,
                    w * c.reciprocal_depth,
                ];
                let depth = weights.iter().sum::<f32>();
                let index = y * SW + x;
                if depth <= self.depth[index] {
                    continue;
                }
                let model =
                    (a.model * weights[0] + b.model * weights[1] + c.model * weights[2]) / depth;
                let light =
                    (a.light * weights[0] + b.light * weights[1] + c.light * weights[2]) / depth;
                let rgb = surface.color(model) * light;
                self.depth[index] = depth;
                self.colors[index] = [rgb.x as u8, rgb.y as u8, rgb.z as u8];
            }
        }
    }

    fn bake(&mut self, tick: u128, preset: Preset) {
        self.depth.fill(0.);
        let t = (tick % 2800) as f32 / 20.;
        let breathe = (t * TAU / 4.0).sin();
        let settle = (t * TAU / 7.0).sin();
        let blink_phase = (t % 7.0 - 4.63).abs();
        let blink = 1. - 0.80 * (1. - blink_phase / 0.14).clamp(0., 1.);
        let base_turn = Quat::from_rotation_y(-0.34 + 0.026 * settle);
        let clavicle_lift = 0.018 * breathe;
        let lady = preset == Preset::Woman;
        let scale = preset.scale();
        let shoulder_fit = if lady { 0.91 } else { 1.0 };
        let sleeve_surface = if lady { Surface::Blouse } else { Surface::Coat };
        let hair_tone = if lady { BUN } else { HAIR };

        let body = |v: Vertex| {
            let weight = ((v.p.y + 0.32) / 0.72).clamp(0., 1.);
            let shoulder_shift = 0.014 * settle * weight;
            let p = v.p
                + Vec3::new(
                    shoulder_shift,
                    weight * (clavicle_lift - (0.022 - 0.015 * settle) * v.p.x),
                    weight * 0.011 * breathe,
                );
            Vertex {
                p: base_turn * p,
                n: base_turn * v.n,
            }
        };
        let chest = [
            (-0.73, 0.414, 0.175),
            (-0.51, 0.465, 0.187),
            (-0.32, 0.510, 0.201),
            (-0.13, 0.548, 0.215),
            (0.07, 0.569, 0.210),
            (0.20, 0.548, 0.186),
            (0.27, 0.490, 0.170),
            (0.33, 0.385, 0.149),
            (0.371, 0.256, 0.117),
            (0.405, 0.164, 0.093),
            (0.411, 0.090, 0.068),
            (0.402, 0.031, 0.040),
        ];
        let coat = |row: usize, a: f32| {
            let (y, width, depth) = chest[row];
            let (sn, cs) = a.sin_cos();
            let x = width * sn * shoulder_fit;
            // One shoulder-to-sleeve shell, with the arm bearing in the
            // cross-section. A shallow cloth fold replaces a separate shoulder cap.
            let fade = smooth(0.09, 0.22, width);
            let fold = wave((sn.abs() - 0.73) / 0.105) * fade * 0.027 * cs.max(0.);
            Vec3::new(
                x,
                y - sn.abs().powi(2) * fade * (if lady { 0.037 } else { 0.019 }),
                cs * depth - fold,
            )
        };
        grid(chest.len(), 32, coat, |tri| {
            self.triangle(tri, sleeve_surface, body)
        });

        // Forearm lofts continue down from the shared sleeve cross-sections;
        // they leave the image through the aperture, not a visible flat edge.
        for side in [-1., 1.] {
            let arm = [
                (Vec3::new(side * 0.391, -0.177, -0.003), 0.147, 0.142),
                (Vec3::new(side * 0.407, -0.315, 0.033), 0.123, 0.112),
                (Vec3::new(side * 0.397, -0.536, 0.061), 0.105, 0.093),
                (Vec3::new(side * 0.374, -0.765, 0.091), 0.072, 0.070),
            ];
            let cuff = |i: usize, a: f32| {
                let (p, x, z) = arm[i];
                Vec3::new(p.x * shoulder_fit, p.y, p.z)
                    + Vec3::new(shoulder_fit * x * a.sin(), 0., z * a.cos())
            };
            grid(arm.len(), 16, cuff, |tri| {
                self.triangle(tri, sleeve_surface, body)
            });
        }

        // The neck is accepted into both the collar and lower jaw. What
        // remains above the stand collar is deliberately only a short transition.
        let neck = [
            (0.340, 0.134, 0.085, 0.101),
            (0.393, 0.122, 0.099, 0.097),
            (0.438, 0.109, 0.095, 0.095),
            (0.541, 0.124, 0.091, 0.091),
        ];
        let throat = |i: usize, a: f32| {
            let (y, x, z, center_z) = neck[i];
            Vec3::new(x * a.sin(), y, center_z + z * a.cos())
        };
        grid(neck.len(), 24, throat, |tri| {
            self.triangle(tri, Surface::Plain(SKIN * 0.88), body)
        });
        let band = |i: usize, a: f32| {
            let y = if lady {
                [0.385, 0.422, 0.443][i]
            } else {
                [0.376, 0.412, 0.423][i]
            };
            Vec3::new(
                (if lady { 0.111 } else { 0.128 }) * a.sin(),
                y - 0.016 * a.cos().max(0.),
                0.088 + 0.104 * a.cos(),
            )
        };
        grid(3, 24, band, |tri| {
            self.triangle(
                tri,
                Surface::Plain(if lady { BLOUSE * 1.10 } else { SHIRT }),
                body,
            )
        });

        let head_center = Vec3::new(0.010 * settle, 0.685 + clavicle_lift, 0.065);
        let glance = Quat::from_rotation_y((if lady { 0.160 } else { 0.032 }) + 0.048 * settle)
            * Quat::from_rotation_x(-0.018 + 0.018 * breathe)
            * Quat::from_rotation_z(0.023 * settle);
        let head_transform = |v: Vertex| Vertex {
            p: base_turn * (head_center + glance * v.p),
            n: base_turn * (glance * v.n),
        };
        // Smooth ring topology. The cheekbone, socket, nose and chin are
        // sculpted into that one surface rather than built from bead shapes.
        let head =
            |i: usize, a: f32| face_point(PI * (0.001 + 0.998 * i as f32 / 18.), a, preset) * scale;
        grid(19, 40, head, |tri| {
            self.triangle(tri, Surface::Face { blink, preset }, head_transform)
        });

        let hair = |i: usize, a: f32| {
            let forward = a.cos().max(0.);
            let side = a.sin();
            let border = if lady {
                2.03 - 1.03 * forward.powf(1.8) - 0.21 * forward * (2.5 * side - 0.4).sin()
            } else {
                1.68 - 0.66 * forward.powf(2.2) + 0.14 * forward * (2.5 * side + 0.55).sin()
            };
            let phi = 0.001 + border * i as f32 / 11.;
            let puff = if lady { 1.11 } else { 1.04 };
            let mut p = face_point(phi, a, preset) * scale * Vec3::new(puff, 1.04, 1.09);
            p.y += 0.009
                + (if lady { 0.033 } else { 0.025 }) * forward * phi.sin() * (1. - side.abs());
            p.x += (if lady { -0.020 } else { 0.017 }) * forward * phi.sin();
            p
        };
        grid(12, 40, hair, |tri| {
            self.triangle(tri, Surface::Hair(preset), head_transform)
        });
        if lady {
            // Pinned rear volume is actually behind the crown, not a flat hair icon.
            let bun = |i: usize, a: f32| {
                let (s, c) = (PI * (0.001 + 0.998 * i as f32 / 7.)).sin_cos();
                Vec3::new(
                    0.147 + 0.118 * s * a.sin(),
                    0.289 + 0.098 * c,
                    -0.130 + 0.096 * s * a.cos(),
                )
            };
            grid(8, 20, bun, |tri| {
                self.triangle(tri, Surface::Plain(hair_tone), head_transform)
            });
        }
        for side in [-1., 1.] {
            let ear = |i: usize, a: f32| {
                let (s, c) = (PI * (0.001 + 0.998 * i as f32 / 6.)).sin_cos();
                Vec3::new(
                    side * 0.214 * scale.x + 0.027 * s * a.sin(),
                    -0.026 + 0.060 * c,
                    0.004 + 0.042 * s * a.cos(),
                )
            };
            grid(7, 16, ear, |tri| {
                self.triangle(tri, Surface::Plain(SKIN * 0.84), head_transform)
            });
        }

        self.collect_runs();
        self.pose = Some((tick, preset));
    }

    fn collect_runs(&mut self) {
        self.runs.clear();
        for y in 0..H {
            let mut start = 0;
            while start < W {
                let color = self.resolve(start, y);
                let mut end = start + 1;
                while end < W && self.resolve(end, y) == color {
                    end += 1;
                }
                if color[3] > 0 {
                    self.runs.push((start, end, y, color));
                }
                start = end;
            }
        }
    }

    fn resolve(&self, x: usize, y: usize) -> [u8; 4] {
        let mut coverage = 0u16;
        let mut rgb = [0u16; 3];
        for dy in 0..S {
            for dx in 0..S {
                let i = (y * S + dy) * SW + x * S + dx;
                if self.depth[i] > 0. {
                    coverage += 1;
                    for (total, pixel) in rgb.iter_mut().zip(self.colors[i]) {
                        *total += u16::from(pixel);
                    }
                }
            }
        }
        if coverage == 0 {
            return [0; 4];
        }
        let [r, g, b] = rgb.map(|n| {
            let shade = n / coverage;
            ((shade + 2) & !3).min(255) as u8
        });
        [r, g, b, (255 * coverage / (S * S) as u16) as u8]
    }
}

fn face_point(phi: f32, a: f32, preset: Preset) -> Vec3 {
    let (sn, cs) = phi.sin_cos();
    let (sa, ca) = a.sin_cos();
    let y = 0.310 * cs;
    let jaw = smooth(-0.26, -0.03, y);
    let jaw_fit = if preset == Preset::Man { 0.93 } else { 0.75 };
    let x = 0.233 * sn * sa * (jaw_fit + (1. - jaw_fit) * jaw);
    let front = ca.max(0.).powi(3);
    let mut z = 0.188 * sn * ca;
    let eyes = wave((x.abs() - 0.085) / 0.042) * wave((y - 0.019) / 0.035);
    let cheek = wave((x.abs() - 0.132) / 0.061) * wave((y + 0.073) / 0.055);
    let bridge = wave(x / 0.044) * wave((y + 0.030) / 0.091);
    let tip = wave(x / 0.036) * wave((y + 0.080) / 0.040);
    let chin = wave(x / 0.095) * wave((y + 0.236) / 0.040);
    z += front * (0.020 * cheek - 0.015 * eyes + 0.024 * bridge + 0.036 * tip + 0.027 * chin);
    Vec3::new(x, y, z)
}

impl Surface {
    fn color(self, p: Vec3) -> Vec3 {
        match self {
            Self::Plain(rgb) => rgb,
            Self::Face { blink, preset } if p.z > 0.065 => {
                let p = p / preset.scale();
                let lady = preset == Preset::Woman;
                let x = p.x.abs();
                let cheek = wave((x - 0.143) / 0.065) * wave((p.y + 0.077) / 0.064);
                let upper_lid = 0.012 + 0.14 * (x - 0.085);
                let eye_open =
                    wave((x - 0.085) / 0.052) * wave((p.y - upper_lid) / (0.014 + 0.011 * blink));
                let brow =
                    wave((x - 0.084) / 0.052) * wave((p.y - 0.054 - 0.16 * (x - 0.085)) / 0.022);
                let iris =
                    wave((x - 0.081) / 0.020) * wave((p.y - upper_lid) / (0.017 * blink + 0.007));
                let lip = wave(p.x / 0.075) * wave((p.y + 0.149 + 0.04 * p.x) / 0.018);
                let skin = if lady {
                    SKIN + cheek * Vec3::new(10., -5., -4.)
                } else {
                    SKIN - Vec3::new(5., 4., 2.)
                };
                let beard = if lady {
                    0.
                } else {
                    0.79 * wave(p.x / 0.074) * wave((p.y + 0.132 + p.x.abs() * 0.15) / 0.025)
                };
                let nostril = wave((x - 0.023) / 0.032) * wave((p.y + 0.103) / 0.017);
                skin.lerp(Vec3::new(88., 67., 60.), 0.72 * brow)
                    .lerp(Vec3::new(97., 76., 69.), 0.75 * eye_open)
                    .lerp(Vec3::new(79., 67., 63.), 0.82 * eye_open * iris)
                    .lerp(Vec3::new(127., 83., 75.), 0.53 * nostril)
                    .lerp(Vec3::new(121., 78., 73.), 0.68 * lip)
                    .lerp(Vec3::new(65., 47., 40.), beard)
            }
            Self::Face { .. } => SKIN,
            Self::Coat if p.z > 0.045 => {
                let a = p.x.abs();
                // Collar, tie and lapel follow surface coordinates so that the
                // fold goes with the fabric; nothing floats above the jacket.
                let opening = 0.021 + 0.52 * (p.y - 0.10).max(0.);
                let shirt =
                    smooth(0.05, 0.10, p.y) * (1. - smooth(opening - 0.013, opening + 0.011, a));
                let lapel = smooth(0.05, 0.18, p.y) * wave((a - opening - 0.037) / 0.059);
                let tie = smooth(0.055, 0.12, p.y)
                    * (1. - smooth(0.02, 0.040, a))
                    * (1. - smooth(0.34, 0.38, p.y));
                let seam = wave((a - (0.358 + 0.13 * p.y)) / 0.028) * smooth(0.055, 0.11, p.z);
                (COAT * (1. - 0.17 * seam))
                    .lerp(LAPEL * 1.15, 0.78 * lapel)
                    .lerp(SHIRT * 0.86, 0.86 * shirt)
                    .lerp(TIE, shirt * tie)
            }
            Self::Coat => COAT,
            Self::Blouse => {
                if p.z <= 0.03 {
                    return BLOUSE * 0.92;
                }
                let x = p.x.abs();
                let gathers = wave((x - 0.075) / 0.023) + 0.65 * wave((x - 0.153) / 0.032);
                let placket = wave(x / 0.029) * smooth(0.08, 0.20, p.y);
                let brooch = wave(p.x / 0.037) * wave((p.y - 0.322) / 0.036);
                (BLOUSE * (0.99 - 0.19 * gathers))
                    .lerp(BLOUSE * 1.15, placket)
                    .lerp(TIE * 1.12, 0.87 * brooch)
            }
            Self::Hair(preset) => {
                let lady = preset == Preset::Woman;
                let offset = if lady { 0.064 } else { -0.064 };
                let sweep = wave((p.x + offset + (p.y - 0.31) * 0.94) / 0.15);
                (if lady { BUN } else { HAIR })
                    + Vec3::new(25., 18., 13.) * sweep * smooth(0.045, 0.15, p.z)
            }
        }
    }
}

fn wave(x: f32) -> f32 {
    let f = (1. - x * x).max(0.);
    f * f
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Smooth normals come from the actual joined surface, not per-part shading.
fn grid(
    rows: usize,
    cols: usize,
    point: impl Fn(usize, f32) -> Vec3,
    mut emit: impl FnMut([Vertex; 3]),
) {
    let mut vertices = Vec::with_capacity(rows * cols);
    let da = TAU / cols as f32;
    for i in 0..rows {
        for j in 0..cols {
            let a = da * j as f32;
            let p = point(i, a);
            let dy = point((i + 1).min(rows - 1), a) - point(i.saturating_sub(1), a);
            let dr = point(i, a + da * 0.125) - point(i, a - da * 0.125);
            let n = dr.cross(dy).normalize_or_zero();
            let outward = Vec3::new(a.sin(), 0., a.cos());
            let n = if n.dot(outward) < 0. { -n } else { n };
            vertices.push(Vertex { p, n });
        }
    }
    for i in 0..rows - 1 {
        for j in 0..cols {
            let k = (j + 1) % cols;
            let [a, b, c, d] = [
                vertices[i * cols + j],
                vertices[i * cols + k],
                vertices[(i + 1) * cols + k],
                vertices[(i + 1) * cols + j],
            ];
            emit([a, b, c]);
            emit([a, c, d]);
        }
    }
}

fn draw_glass(mesh: &mut Mesh, [x, y, w, h]: [f32; 4]) {
    let [cx, cy, rx, ry] = GLASS;
    let rim: [[f32; 2]; 48] = std::array::from_fn(|i| {
        let (s, c) = (TAU * i as f32 / 48.).sin_cos();
        [x + w * (cx + rx * c), y + h * (cy + ry * s)]
    });
    mesh.shape(&rim, GLASS_COLOR);
}

fn draw_runs(mesh: &mut Mesh, [x, y, w, h]: [f32; 4], runs: &[PixelRun]) {
    let dx = w / W as f32;
    let dy = h / H as f32;
    for &(start, end, row, color) in runs {
        mesh.rect(
            x + start as f32 * dx,
            y + row as f32 * dy,
            (end - start) as f32 * dx,
            dy,
            color,
        );
    }
}

/// A silver-toned cameo explicitly stands for an anonymous portrait. It uses
/// the same real 3D projection and glass mask, but has no identity or sex
/// and never substitutes one of the two recorded-person presets.
pub(super) fn draw_unrecorded(mesh: &mut Mesh, bounds: [f32; 4]) {
    static CAMEO: OnceLock<Vec<PixelRun>> = OnceLock::new();
    draw_glass(mesh, bounds);
    let runs = CAMEO.get_or_init(|| {
        let mut portrait = Portrait::new();
        let turn = Quat::from_rotation_y(-0.14);
        let transform = |v: Vertex| Vertex {
            p: turn * v.p,
            n: turn * v.n,
        };
        let jacket = Surface::Plain(Vec3::new(99., 121., 131.));
        let face = Surface::Plain(Vec3::new(170., 186., 187.));
        let mut loft = |rings: &[(f32, f32, f32, f32)], material| {
            let point = |i: usize, a: f32| {
                let (y, x, rx, rz) = rings[i];
                let (s, c) = a.sin_cos();
                Vec3::new(x + rx * s, y, rz * c)
            };
            grid(rings.len(), 28, point, |tri| {
                portrait.triangle(tri, material, transform)
            });
        };
        loft(
            &[
                (-0.73, 0., 0.42, 0.175),
                (-0.18, 0., 0.46, 0.203),
                (0.13, 0., 0.52, 0.204),
                (0.27, 0., 0.50, 0.180),
                (0.38, 0., 0.29, 0.150),
                (0.42, 0., 0.117, 0.106),
            ],
            jacket,
        );
        for side in [-1., 1.] {
            loft(
                &[
                    (-0.75, side * 0.42, 0.079, 0.085),
                    (-0.30, side * 0.44, 0.110, 0.111),
                    (0.03, side * 0.44, 0.137, 0.144),
                    (0.29, side * 0.35, 0.101, 0.121),
                ],
                jacket,
            );
        }
        loft(
            &[
                (0.385, 0., 0.109, 0.103),
                (0.46, 0., 0.089, 0.091),
                (0.58, 0., 0.104, 0.106),
            ],
            face,
        );
        grid(19, 36, |i, a| {
            let phi = PI * (0.001 + 0.998 * i as f32 / 18.);
            let (s, c) = phi.sin_cos();
            let (sa, ca) = a.sin_cos();
            let y = 0.238 * c;
            let x = 0.184 * s * sa * (0.88 + 0.12 * smooth(-0.21, 0., y));
            let front = ca.max(0.).powi(3);
            let z = 0.153 * s * ca
                + front * 0.034 * wave(x / 0.06) * wave((y + 0.037) / 0.08);
            Vec3::new(x, 0.736 + y, 0.025 + z)
        }, |tri| portrait.triangle(tri, face, transform));
        portrait.collect_runs();
        portrait.runs
    });
    draw_runs(mesh, bounds, runs);
}

pub(super) fn draw_at(mesh: &mut Mesh, bounds: [f32; 4], tick: u128, preset: Preset) {
    thread_local! { static CACHE: RefCell<Portrait> = RefCell::new(Portrait::new()); }
    draw_glass(mesh, bounds);
    CACHE.with(|cache| {
        let mut portrait = cache.borrow_mut();
        if portrait.pose != Some((tick, preset)) {
            portrait.bake(tick, preset)
        }
        draw_runs(mesh, bounds, &portrait.runs);
    });
}

pub(super) fn draw(mesh: &mut Mesh, bounds: [f32; 4], preset: Preset) {
    static START: OnceLock<Instant> = OnceLock::new();
    let tick = START.get_or_init(Instant::now).elapsed().as_millis() / 50;
    draw_at(mesh, bounds, tick, preset);
}
