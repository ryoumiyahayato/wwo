//! Static miniature, in mirror pixels. All geometry is local to the HUD.
//! Neither a portrait nor its visual variations enter the character system.
use crate::overlay::Mesh;
use glam::{vec3, Quat, Vec3};
use std::{
    cell::RefCell,
    f32::consts::{PI, TAU},
};
use wwo_character_core::PersonView;

const W: usize = 88;
const H: usize = 124;
const S: usize = 4;
const SW: usize = W * S;
const SH: usize = H * S;
const GLASS: [f32; 4] = [0.508, 0.533, 0.393, 0.336];
const GLASS_COLOR: [u8; 4] = [27, 43, 55, 255];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Preset {
    Man,
    Woman,
}

#[derive(Clone, Copy, PartialEq)]
enum Whiskers {
    Bare,
    Moustache,
    Trimmed,
    Full,
}

struct Sitter {
    lady: bool,
    mature: f32,
    youth: f32,
    skin: Vec3,
    hair: Vec3,
    brow: Vec3,
    iris: Vec3,
    part: f32,
    coiffure: usize,
    whiskers: Whiskers,
    width: f32,
    jaw: f32,
    eye: f32,
    aperture: f32,
    arch: f32,
    nose: f32,
    nose_width: f32,
    mouth: f32,
    smile: f32,
    turn: f32,
    lean: f32,
    coat: Vec3,
    silk: Vec3,
    cut: usize,
}

impl Sitter {
    fn new(preset: Preset, id: &str, age: u32) -> Self {
        let lady = preset == Preset::Woman;
        let years = age as f32;
        let mature = smooth(32., 73., years);
        let youth = 1. - smooth(10., 26., years);
        // Select each modelling control directly from a character in the stable ID.
        // Skip shared ID scaffolding. No translated labels, offices, places or clock.
        let id = id.strip_prefix("person:").unwrap_or(id);
        let stem = if let Some(generated) = id.strip_prefix("formal_generated_") {
            let source = generated.strip_suffix("_0001").unwrap_or(generated);
            source.strip_prefix("country_").unwrap_or(source)
        } else {
            id.strip_prefix("historical_")
                .or_else(|| id.strip_prefix("opening_"))
                .unwrap_or(id)
        };
        let letters = stem.chars().filter(|ch| ch.is_alphanumeric());
        let slot = |i: usize, n: usize| {
            let ch = if i < 6 {
                letters.clone().cycle().nth(i)
            } else {
                letters.clone().rev().cycle().nth(i - 6)
            };
            ch.unwrap_or('0') as usize % n
        };
        let vary = |i| slot(i, 11) as f32 * 0.2 - 1.;
        let skin = [
            vec3(224., 173., 136.), vec3(196., 139., 102.),
            vec3(225., 167., 128.), vec3(159., 104., 75.),
            vec3(213., 155., 114.), vec3(125., 80., 60.),
            vec3(218., 161., 124.), vec3(190., 132., 92.),
            vec3(228., 179., 147.),
        ][slot(3, 9)];
        let root = [
            vec3(47., 33., 27.), vec3(98., 61., 37.), vec3(38., 29., 29.),
            vec3(131., 93., 55.), vec3(69., 45., 35.), vec3(82., 48., 31.),
        ][slot(6, 6)];
        let silver = smooth(36. + vary(1) * 6., 77., years);
        let hair = root.lerp(vec3(189., 178., 159.), silver * (0.82 + 0.12 * vary(4)));
        let brow = root.lerp(vec3(122., 109., 95.), silver * 0.66) * 0.78;
        let iris = [
            vec3(65., 75., 75.), vec3(69., 47., 31.), vec3(62., 66., 46.),
            vec3(49., 35., 28.), vec3(86., 58., 36.),
        ][slot(4, 5)];
        let coiffure = slot(9, 4);
        let part = if lady && coiffure == 0 { 0. } else {
            (if slot(2, 2) == 0 { -1. } else { 1. }) * (0.46 + 0.14 * vary(7))
        };
        let whiskers = if lady || years < 19. {
            Whiskers::Bare
        } else {
            match slot(2, 5) {
                0 => Whiskers::Bare,
                1 | 2 => Whiskers::Moustache,
                3 => Whiskers::Trimmed,
                _ if years < 28. => Whiskers::Bare,
                _ => Whiskers::Full,
            }
        };
        let coat = if lady {
            [
                vec3(78., 104., 106.), vec3(128., 72., 66.), vec3(87., 77., 99.),
                vec3(171., 143., 106.), vec3(68., 86., 103.),
            ][slot(7, 5)]
        } else {
            [
                vec3(53., 68., 81.), vec3(74., 72., 69.), vec3(73., 58., 51.),
                vec3(48., 70., 70.), vec3(47., 53., 68.),
            ][slot(7, 5)]
        };
        let silk = [
            vec3(118., 46., 43.), vec3(43., 79., 88.), vec3(95., 54., 61.),
            vec3(78., 69., 48.), vec3(49., 52., 64.),
        ][slot(5, 5)];
        Self {
            lady, mature, youth, skin, hair, brow, iris, part, coiffure, whiskers,
            width: (if lady { 0.954 } else { 1. }) + 0.055 * vary(0),
            jaw: (if lady { -1.1 } else { 0.18 }) + 0.92 * vary(1) - 0.46 * youth,
            eye: 5.23 + 0.34 * vary(4),
            aperture: (if lady { 1.12 } else { 1. }) + 0.11 * vary(2)
                - 0.14 * mature + 0.12 * youth,
            arch: 0.31 * vary(6) + if lady { 0.37 } else { 0. },
            nose: (if lady { 6.57 } else { 7.13 }) + 0.56 * vary(5)
                + 0.32 * mature - 0.52 * youth,
            nose_width: 1. + 0.12 * vary(7),
            mouth: 4.56 + 0.47 * vary(3),
            smile: 0.38 + 0.52 * vary(8),
            turn: (if slot(4, 2) == 0 { -1. } else { 1. }) * (0.235 + 0.073 * vary(3)),
            lean: 0.044 * vary(10),
            coat, silk, cut: slot(8, 3),
        }
    }
}

#[derive(Clone, Copy)]
struct Sample {
    xy: [f32; 2],
    reciprocal_depth: f32,
    rgb: Vec3,
}

impl Sample {
    fn project(p: Vec3, rgb: Vec3) -> Self {
        let z = 1. / (1. - p.z / 205.);
        Self {
            xy: [
                S as f32 * (W as f32 * GLASS[0] + p.x * z),
                S as f32 * (50. - p.y * z),
            ],
            reciprocal_depth: z,
            rgb: rgb * z,
        }
    }
}

#[derive(Clone, Copy)]
struct Pose {
    center: Vec3,
    rotation: Quat,
}

type PixelRun = (usize, usize, usize, [u8; 4]);

struct Portrait {
    depth: Box<[f32]>,
    colors: Box<[[u8; 3]]>,
    runs: Vec<PixelRun>,
}

impl Portrait {
    fn new() -> Self {
        Self {
            depth: vec![0.; SW * SH].into_boxed_slice(),
            colors: vec![[0; 3]; SW * SH].into_boxed_slice(),
            runs: Vec::new(),
        }
    }

    // The first parameter travels along a cross-section, the second along
    // its length. Compute the normals after posing, including on open strips.
    fn patch(
        &mut self, pose: Pose, cols: usize, rows: usize,
        point: impl Fn(f32, f32) -> (Vec3, Vec3),
    ) {
        let stride = cols + 1;
        let count = stride * (rows + 1);
        let mut points = Vec::with_capacity(count);
        for i in 0..=rows {
            for j in 0..=cols {
                let (p, albedo) = point(j as f32 / cols as f32, i as f32 / rows as f32);
                points.push((pose.center + pose.rotation * p, albedo));
            }
        }
        let mut samples = Vec::with_capacity(count);
        for i in 0..=rows {
            for j in 0..=cols {
                let k = i * stride + j;
                let (p, color) = points[k];
                let du = points[i * stride + (j + 1).min(cols)].0
                    - points[i * stride + j.saturating_sub(1)].0;
                let dv = points[(i + 1).min(rows) * stride + j].0
                    - points[i.saturating_sub(1) * stride + j].0;
                let n = du.cross(dv).normalize_or_zero();
                let normal = if n.z < 0. { -n } else { n };
                let rgb = studio(color, normal);
                samples.push(Sample::project(p, rgb));
                if i > 0 && j > 0 {
                    let a = samples[k - stride - 1];
                    let b = samples[k - stride];
                    let d = samples[k - 1];
                    self.triangle([a, b, samples[k]]);
                    self.triangle([a, samples[k], d]);
                }
            }
        }
    }

    fn triangle(&mut self, [a, b, c]: [Sample; 3]) {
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
                if s < -1e-5 || t < -1e-5 || w < -1e-5 {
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
                let rgb = (a.rgb * s + b.rgb * t + c.rgb * w) / depth;
                self.depth[index] = depth;
                self.colors[index] = [rgb.x as u8, rgb.y as u8, rgb.z as u8];
            }
        }
    }

    fn bake(mut self, sitter: &Sitter) -> Vec<PixelRun> {
        let head = Pose {
            center: vec3(-4.0 * sitter.turn, 0.65, 0.),
            rotation: Quat::from_rotation_z(sitter.lean)
                * Quat::from_rotation_y(sitter.turn)
                * Quat::from_rotation_x(0.036 + sitter.mature * 0.018),
        };
        let body = Pose {
            center: vec3(0., -22., -1.8),
            rotation: Quat::from_rotation_z(-0.052 * sitter.turn.signum())
                * Quat::from_rotation_y(-sitter.turn * 1.55),
        };
        sitter.clothes(&mut self, body);
        sitter.head(&mut self, head);
        sitter.hairdressing(&mut self, head);
        self.collect_runs();
        self.runs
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

fn studio(color: Vec3, n: Vec3) -> Vec3 {
    // Warm high window, cool return from the glass and a grazing edge light.
    let key = ((n.dot(vec3(-0.565, 0.565, 0.60)) + 0.18) / 1.18).max(0.);
    let fill = n.dot(vec3(0.86, -0.40, 0.31)).max(0.);
    let rim = n.dot(vec3(0.81, 0.42, -0.41)).max(0.).powi(3);
    let glint = n.dot(vec3(-0.315, 0.315, 0.895)).max(0.).powi(21);
    color * (vec3(0.46, 0.405, 0.414) + vec3(0.75, 0.716, 0.65) * key
        + vec3(0.102, 0.146, 0.218) * fill)
        + vec3(81., 90., 97.) * rim + vec3(16., 13., 10.) * glint
}

fn wave(x: f32) -> f32 {
    let f = (1. - x * x).max(0.);
    f * f
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

// Cubic interpolation through horizontal anatomical landmarks.
// Components are half-width and the front and rear depths.
fn skull(y: f32) -> Vec3 {
    const PLANES: &[(f32, Vec3)] = &[
        (-18.4, vec3(0.10, 8.5, 8.4)),
        (-17.6, vec3(4.76, 10.75, 3.3)),
        (-16., vec3(7.35, 11.85, -0.7)),
        (-13.2, vec3(9.85, 11.95, -5.0)),
        (-9.4, vec3(11.26, 12.01, -8.72)),
        (-5.0, vec3(12.20, 12.06, -11.36)),
        (-2.1, vec3(12.52, 11.92, -12.30)),
        (1.4, vec3(12.16, 11.98, -12.78)),
        (4.2, vec3(12.26, 12.36, -13.07)),
        (8.0, vec3(12.27, 12.01, -12.94)),
        (11.7, vec3(11.17, 10.68, -11.61)),
        (15.0, vec3(8.72, 8.12, -9.43)),
        (17.5, vec3(4.60, 4.22, -5.52)),
        (18.5, vec3(0.08, -0.42, -0.57)),
    ];
    let i = PLANES.partition_point(|&(h, _)| h < y).clamp(1, PLANES.len() - 1);
    let (p, a) = PLANES[i - 1];
    let (q, b) = PLANES[i];
    let (prev, l) = PLANES[i.saturating_sub(2)];
    let (next, r) = PLANES[(i + 1).min(PLANES.len() - 1)];
    let t = ((y - p) / (q - p)).clamp(0., 1.);
    let m = (b - l) * ((q - p) / (q - prev));
    let n = (r - a) * ((q - p) / (next - p));
    a.lerp(b, t * t * (3. - 2. * t)) + t * (1. - t) * ((1. - t) * m - t * n)
}

impl Sitter {
    fn section(&self, y: f32) -> Vec3 {
        let mut s = skull(y);
        s.x = s.x * self.width + self.jaw * wave((y + 13.2) / 7.7)
            * smooth(-18.4, -15., y);
        s
    }

    fn lip_line(&self, x: f32) -> f32 {
        let u = x / self.mouth;
        -11.12 - 0.42 * (self.nose - 7.) + self.smile * u * u + 0.13 * wave(u / 0.22)
            - 0.12 * wave((u.abs() - 0.5) / 0.35) + 0.11 * u
    }

    // Depth and pigmentation share the same landmarks, including at the
    // roots of the lids, brows, hair and whiskers.
    fn skin_at(&self, x: f32, y: f32, s: Vec3) -> (Vec3, Vec3) {
        let a = x.abs();
        let front = (1. - (x / s.x).powi(2)).max(0.).sqrt();
        let base = mix(s.z, s.y, 0.5 + 0.5 * front);
        let eye = (a - self.eye) / 4.54;
        let socket = wave(eye) * wave((y - 0.1) / 3.15);
        let brow = wave((a - 5.06) / 5.26) * wave((y - 2.85 - self.arch) / 2.38);
        let cheek = wave((a - 7.47) / 5.33) * wave((y + 4.42) / 4.89);
        let hollow = wave((a - 8.03) / 3.76) * wave((y + 9.68) / 4.76);
        let trough = wave(eye) * wave((y + 2.03 + 0.52 * eye) / 1.06);
        let nx = a / self.nose_width;
        let h = y + self.nose;
        let bridge = wave(nx / (2.68 - 0.86 * smooth(-4., 1., y)))
            * wave((y + 2.81) / 7.16);
        let tip = wave(nx / 2.08) * wave((h - 1.19) / 2.56);
        let wing = wave((nx - 1.93) / 1.51) * wave((h - 0.52) / 1.55);
        let nostril = wave((nx - 1.53) / 0.98) * wave((h + 0.08 - 0.16 * nx) / 0.52);
        let septum = wave(nx / 0.81) * wave((h - 0.04) / 1.15);
        let alar_fold = wave((nx - 3.12) / 0.66) * wave((h - 0.35) / 1.25);
        let fold = wave((a - 3.18 + h * 0.57) / 0.92) * wave((h + 2.5) / 4.57);
        let philtrum = wave((a - 0.79) / 0.66) * wave((h + 2.) / 1.80);
        let muzzle = wave(a / 7.36) * wave((y + 9.67) / 5.11);
        let chin = wave(a / 4.62) * wave((y + 15.55) / 2.74);
        let lip = y - self.lip_line(x);
        let under = wave(a / 3.92) * wave((lip + 1.68) / 1.11);
        let corner = wave((a - self.mouth) / 0.87) * wave(lip / 0.8);
        let relief = -1.11 * socket + 0.86 * brow + 1.24 * cheek
            - (0.28 + 0.52 * self.mature) * hollow - (0.12 + 0.22 * self.mature) * trough
            + (1.96 - 0.34 * self.youth) * bridge + 2.72 * tip + 1.27 * wing
            + 0.81 * septum - 0.28 * nostril - 0.24 * alar_fold
            - (0.13 + 0.29 * self.mature) * fold + 0.21 * philtrum
            + 0.89 * muzzle + 0.88 * chin - 0.38 * under - 0.28 * corner;
        let blush = cheek * (if self.lady { 1. } else { 0.63 }) + 0.67 * (tip + wing);
        let mut color = self.skin + vec3(12., -7., -6.) * blush;
        let crease = wave((y - 6.32 + 0.014 * x * x) / 0.47)
            + 0.78 * wave((y - 8.23 + 0.018 * x * x) / 0.42);
        let occlusion = 0.29 * socket + 0.078 * hollow
            + (0.08 + 0.13 * self.mature) * trough
            + 0.4 * alar_fold + (0.055 + 0.132 * self.mature) * fold
            + 0.22 * under + 0.46 * corner + 0.11 * self.mature * crease * wave(a / 9.2)
            + 0.19 * wave(nx / 3.01) * wave((h + 0.68) / 1.01)
            + 0.16 * wave((x - 2.) / 1.58) * wave((h - 2.11) / 4.56);
        color *= 1. - occlusion;
        color = color.lerp(vec3(45., 22., 18.), nostril * 0.96);
        (vec3(x, y, base + relief * smooth(0.08, 0.56, front)), color)
    }

    fn depth(&self, x: f32, y: f32) -> f32 {
        self.skin_at(x, y, self.section(y)).0.z
    }

    fn head(&self, canvas: &mut Portrait, pose: Pose) {
        canvas.patch(pose, 112, 136, |u, v| {
            let y = mix(-18.4, 18.5, v);
            let s = self.section(y);
            let (sn, cs) = ((u - 0.5) * PI).sin_cos();
            let (p, c) = self.skin_at(s.x * sn, y, s);
            (p, c * (0.86 + 0.14 * smooth(0., 0.48, cs)))
        });
        canvas.patch(pose, 28, 36, |u, v| {
            let y = mix(-18.4, 18.5, v);
            let s = self.section(y);
            let (sn, cs) = ((u + 0.5) * PI).sin_cos();
            (vec3(s.x * sn, y, mix(s.z, s.y, 0.5 + cs * 0.5)), self.skin * 0.76)
        });
        for side in [-1., 1.] {
            // Rolled helix surrounding a recessed concha and a tapered lobe.
            canvas.patch(pose, 36, 14, |u, v| {
                let (sn, cs) = (u * TAU).sin_cos();
                let h = 4.07 * cs * v;
                let a = 12.43 * self.width + (1.76 + h * 0.14) * sn * v + h * 0.13;
                let rim = wave((v - 0.79) / 0.22);
                let bowl = wave((v - 0.31) / 0.35);
                let z = 0.82 + 1.26 * rim + 0.48 * wave((v - 0.45) / 0.14)
                    - 0.32 * sn * v - 0.87 * v.powi(5);
                let skin = self.skin * (0.84 + 0.13 * rim - 0.32 * bowl);
                (vec3(side * a, h - 3.57, z), skin + vec3(11., -5., -6.))
            });
            self.eyes(canvas, pose, side);
        }
        for upper in [false, true] {
            canvas.patch(pose, 36, 9, |u, v| {
                let t = u * 2. - 1.;
                let x = t * self.mouth;
                let taper = 1. - t * t;
                let thickness = if self.lady { 1.13 } else { 0.96 };
                let h = if upper { 0.78 + 0.35 * wave((t.abs() - 0.29) / 0.27) } else { -1.14 };
                let y = self.lip_line(x) + h * thickness * taper * v;
                let z = self.depth(x, y) + 0.04 + taper * (1. - v) * (0.43 + 1.22 * v);
                let pigment = self.skin * vec3(0.87, 0.57, 0.64);
                let lip = pigment * (if upper { 0.82 } else { 1.08 });
                let color = vec3(54., 23., 21.).lerp(lip, smooth(0.06, 0.38, v));
                (vec3(x, y, z), color.lerp(self.skin, smooth(0.68, 1., v)))
            });
        }
    }

    fn eyes(&self, canvas: &mut Portrait, pose: Pose, side: f32) {
        // The eyelids start on the edge of the exposed globe. Their outer
        // edges sink back into the socket. The gaze stays close to the viewer.
        let width = 2.71 + 0.10 * self.youth;
        let outline = |t: f32| {
            let x = side * (self.eye + width * t);
            let span = (1. - t * t).max(0.).powf(0.78);
            let tilt = 0.18 * t + 0.09 * side * t - 0.08 * self.mature;
            let top = tilt + self.aperture * (0.99 - 0.14 * t) * span;
            let low = tilt - self.aperture * (0.72 + 0.10 * t) * span;
            (x, top, low, span)
        };
        let iris_x = self.eye * side - 1.41 * self.turn - 0.095 * side;
        canvas.patch(pose, 32, 14, |u, v| {
            let (x, top, low, span) = outline(2. * u - 1.);
            let y = mix(low, top, v);
            let z = self.depth(x, y) + 0.05 + span * (0.48 + 0.9 * v * (1. - v));
            let r = (x - iris_x).hypot(y - 0.085);
            let shade = 1. - 0.34 * smooth(0.49, 0.97, v);
            let white = vec3(212., 192., 167.) * (0.71 + 0.29 * span);
            let limbus = self.iris * (0.93 - 0.58 * smooth(0.72, 1.03, r));
            let iris = vec3(19., 15., 15.).lerp(limbus, smooth(0.42, 0.69, r));
            let spot = wave((x - iris_x + 0.34) / 0.46) * wave((y - 0.28) / 0.43);
            let rgb = iris.lerp(white, smooth(0.97, 1.11, r)) * shade + Vec3::splat(310. * spot);
            (vec3(x, y, z), rgb)
        });
        for upper in [false, true] {
            canvas.patch(pose, 32, 14, |u, v| {
                let t = u * 2. - 1.;
                let (x, top, low, span) = outline(t);
                let length = if upper { 1.54 } else { -1.17 };
                let y = (if upper { top } else { low }) + length * (0.20 + 0.8 * span) * v;
                let z = self.depth(x, y) + 0.068 + span * (1. - v) * (0.48 + 0.74 * v);
                let seam = if upper { wave((v - 0.72) / 0.24) } else { 0. };
                let inner = if upper { vec3(42., 25., 21.) } else { self.skin * 0.49 };
                let skin = self.skin * (0.82 - 0.38 * seam + 0.16 * wave((v - 0.34) / 0.26));
                let color = inner.lerp(skin, smooth(0.13, 0.35, v));
                (vec3(x, y, z), color)
            });
        }
        canvas.patch(pose, 32, 7, |u, v| {
            let a = self.eye - 3.55 + u * 7.52;
            let x = side * a;
            let arch = (0.9 + self.arch) * (1. - (2. * u - 1.).powi(2));
            let taper = (1. - smooth(0.50, 1., u)) * (0.62 + 0.38 * smooth(0., 0.18, u));
            let width = if self.lady { 0.86 } else { 1.32 };
            let y = 2.23 + arch + (0.20 + 0.12 * side) * u + width * taper * (v - 0.5);
            let z = self.depth(x, y) + 0.095 + 0.14 * taper * (1. - v);
            let color = self.brow.lerp(self.skin, 0.36 * (2. * v - 1.).abs().powi(3));
            (vec3(x, y, z), color)
        });
    }

    fn hairdressing(&self, canvas: &mut Portrait, pose: Pose) {
        let high = self.coiffure == 1 || self.coiffure == 3;
        let lifted = if self.lady { 1.90 } else if high { 1.38 } else { 0.66 };
        let brushed_back = !self.lady && self.coiffure == 2;
        let temples = if self.lady { 0.5 } else { 1.53 + 1.92 * self.mature };
        let recession = if self.lady { 0. } else { 3.56 * self.mature };
        let crown = self.hair;
        canvas.patch(pose, 152, 42, |u, v| {
            let angle = TAU * (u - 0.5);
            let (sn, cs) = angle.sin_cos();
            let part = self.part * (1. - v * 0.26);
            let distance = sn - part;
            let front = smooth(0.04, 0.86, cs);
            let parting = if brushed_back { 0. } else { wave(distance / 0.088) * front };
            let fringe = if brushed_back { 1.05 } else if high {
                -2.04 * wave((sn + self.part * 0.79) / 0.58)
            } else { 0. };
            let boundary = 10.24 + recession + fringe + temples * wave((sn.abs() - 0.65) / 0.41)
                - 0.81 * wave((sn + self.part * 0.35) / 0.41) + 0.47 * parting;
            let side = if self.lady { -3.1 } else { -1.95 };
            let border = mix(side - 5.35 * smooth(0., 0.8, -cs), boundary, front)
                + 0.22 * (17. * angle).sin() + 0.12 * (35. * angle).cos();
            let y = mix(border, 18.49, 1. - (1. - v).powi(2));
            let s = self.section(y);
            let flow = if brushed_back { angle - 0.12 * v } else {
                angle - distance.signum() * (0.58 * v + 0.31 * (v * PI).sin())
            };
            let crest = (flow * 18. + 1.19 * (flow * 5.).sin()).sin();
            let ribs = (flow * 42. + 0.74 * crest).cos();
            let wave_height = (0.14 * crest + 0.078 * ribs) * (1. - v);
            let sweep = wave((distance.abs() - 0.51) / 0.65) * front;
            let lift = lifted * (0.82 + 0.51 * sweep * (1. - v)) * (1. - 0.38 * parting * (1. - v));
            let depth = (0.26 + (lift + wave_height) * smooth(0., 0.17, v))
                * (1. - 0.86 * parting) * (1. - v);
            let mut p = vec3(
                sn * (s.x + depth), y + (lift + wave_height) * smooth(0., 0.5, v),
                mix(s.z, s.y, 0.5 + cs * 0.5) + cs * depth,
            );
            p.x -= 1.47 * self.part * v;
            let silver = smooth(0.70, 0.98, sn.abs()) * (1. - v) * self.mature;
            let streak = wave((v - 0.31 - 0.14 * sn) / 0.21) * front;
            let strands = 0.92 + 0.14 * crest + 0.078 * ribs + 0.22 * streak;
            let color = crown.lerp(vec3(209., 199., 181.), silver * 0.60)
                * strands * (1. - 0.48 * parting);
            (p, color + vec3(15., 11., 8.) * streak)
        });

        if self.lady {
            // Pin the coil behind the temple on the visible side, at the
            // nape or just below the crown. Its centre stays within the glass.
            let center = vec3(
                -self.turn.signum() * (if high { 6.6 } else { 7.7 }),
                if high { 12.5 } else { -2.4 },
                -9.4,
            );
            canvas.patch(pose, 44, 30, |u, v| {
                let (sn, cs) = (TAU * u).sin_cos();
                let (r, h) = (PI * v).sin_cos();
                let coil = (TAU * (8. * u + 1.36 * v)).cos();
                let vol = r * (1. + 0.046 * coil);
                let p = vec3(6.45 * vol * sn, 6.73 * h, 6.18 * vol * cs);
                (center + p, crown * (0.93 + 0.17 * coil))
            });
        } else if self.whiskers != Whiskers::Bare {
            self.beard(canvas, pose);
        }
    }

    fn beard(&self, canvas: &mut Portrait, pose: Pose) {
        let silver = self.hair.lerp(vec3(213., 201., 180.), 0.26 * self.mature);
        let full = self.whiskers == Whiskers::Full;
        if self.whiskers != Whiskers::Moustache {
            canvas.patch(pose, 78, 24, |u, v| {
                let angle = (u - 0.5) * PI;
                let side = angle.sin().abs();
                let root = -13.34 + 2.98 * smooth(0.19, 0.69, side)
                    + 7.91 * smooth(0.74, 1., side);
                let end = -18.28 + 4.99 * side.powi(2);
                let y = mix(root, end, v);
                let section = self.section(y);
                let x = section.x * angle.sin();
                let z = self.skin_at(x, y, section).0.z;
                let lock = (angle * 32. + 2.63 * v).sin();
                let volume = if full { 2.44 } else { 0.84 };
                let d = 0.16 + volume * smooth(0., 0.32, v) * (1. + 0.10 * lock);
                let drop = if full { 5.7 } else { 1.06 };
                let p = vec3(
                    x + angle.sin() * d,
                    y - drop * v.powi(2) * (1. - 0.44 * side) + 0.19 * lock,
                    z + angle.cos() * d,
                );
                let color = silver * (0.78 + 0.16 * lock + 0.14 * angle.cos());
                (p, color.lerp(self.skin, 0.41 * (1. - smooth(0., 0.24, v))))
            });
        }

        // Two curved wings with a shallow central division below the septum.
        for side in [-1., 1.] {
            canvas.patch(pose, 34, 14, |u, v| {
                let a = 0.08 + (self.mouth + 1.69) * u;
                let x = a * side;
                let top = -self.nose - 0.89 - 3.71 * u.powf(1.62);
                let bottom = self.lip_line(x) + 0.36 - 1.35 * u - 0.62 * u.powi(4);
                let h = mix(top, bottom, v);
                let y = mix(h, top, smooth(0.79, 1., u));
                let tuft = (u * 32. - v * 4.).cos();
                let z = self.depth(x, y) + 0.17 + (1.47 + 0.13 * tuft)
                    * (1. - u.powi(3)) * (0.30 + 0.81 * (v * PI).sin());
                let color = silver * (0.88 + 0.12 * tuft + 0.21 * (v * PI).sin() - 0.21 * v);
                (vec3(x, y, z), color)
            });
        }
    }

    fn clothes(&self, canvas: &mut Portrait, body: Pose) {
        let linen = vec3(226., 216., 186.);
        let trim = vec3(206., 163., 91.);
        let fit = if self.lady { 0.88 } else { 1. };
        // The jacket and its revers share one chest profile. The visible
        // sleeve cap is carried forward slightly on the near shoulder.
        let section = |y: f32| {
            let shoulder = smooth(-9., -0.8, y);
            let waist = smooth(-35., -13., y);
            let width = (18.6 + 3.7 * waist - 15.1 * shoulder) * fit;
            let depth = 10.1 + 1.85 * waist - 5.76 * shoulder;
            (width, depth)
        };
        let chest_z = |x: f32, y: f32| {
            let (width, depth) = section(y);
            let t = (x / width).abs().min(1.);
            let crease = wave((t - 0.78) / 0.116) * smooth(-26., -9., y);
            depth * (1. - t * t).sqrt() - crease * 0.96
        };
        canvas.patch(body, 84, 58, |u, v| {
            let y = mix(-43., -0.8, v);
            let (width, depth) = section(y);
            let (sn, cs) = (TAU * (u - 0.5)).sin_cos();
            let x = width * sn;
            let a = x.abs();
            let shoulder = smooth(-16., -4., y);
            let z = if cs > 0. { chest_z(x, y) } else { depth * cs };
            let seam = wave((sn.abs() - 0.8) / 0.061);
            let mut color = self.coat * (1. - seam * 0.34 - 0.12 * shoulder);
            if self.lady && cs > 0. {
                let t = a / (1. - y * 0.029);
                let pleats = (t * 2.36).cos() * (1. - smooth(6., 9., t));
                color *= 1. + 0.12 * pleats;
                color = color.lerp(linen * 0.92, 1. - smooth(0.47, 0.95, a));
                return (vec3(x, y, z + 0.32 * pleats), color);
            }
            (vec3(x, y, z), color)
        });
        for side in [-1., 1.] {
            let near = if self.turn * side > 0. { 1. } else { 0. };
            canvas.patch(body, 44, 36, |u, v| {
                let (sn, cs) = (TAU * u).sin_cos();
                let cap = (1. - (1. - v / 0.22).max(0.).powi(2)).sqrt();
                let sleeve = if self.lady {
                    (1.17 + self.cut as f32 * 0.61) * wave((v - 0.22) / 0.23)
                } else { 0. };
                let reach = 1. - (1. - v).powi(3);
                let tuck = wave((v - 0.61 + sn * 0.1) / 0.075);
                let fold = 0.34 * (9. * u * TAU + 3.2 * v).cos() * (0.41 + 0.49 * sleeve);
                let r = (7.16 - 1.94 * v + fold + sleeve - 0.34 * tuck) * cap;
                let x = side * ((11.76 + 12.74 * reach - 1.98 * v) * fit + r * sn);
                let y = -4.99 - 38. * v + 0.88 * near + sleeve * 0.42;
                let z = 0.67 + 7.85 * v * v + 2.3 * near * reach + r * cs;
                let seam = wave((sn + 0.53 - v * 0.33) / 0.22);
                let cuff = 0.92 + 0.17 * fold - 0.21 * tuck - 0.26 * seam;
                (vec3(x, y, z), self.coat * cuff)
            });
        }

        canvas.patch(body, 44, 18, |u, v| {
            let (sn, cs) = (TAU * u).sin_cos();
            let y = mix(-3.2, 11.5, v);
            let r = (5.2 + 1.62 * (2. * v - 1.).powi(2)) * fit;
            let shade = 0.74 - 0.27 * wave((y - 4.65) / 5.) + 0.09 * sn;
            (vec3(r * sn, y, 0.32 + r * cs), self.skin * shade)
        });
        let collar = |u: f32, v: f32| {
            let (sn, cs) = ((u - 0.5) * TAU).sin_cos();
            let r = 6.67 + 0.62 * (1. - v);
            let y = mix(-4.26, if self.lady { 2.07 } else { 1.28 }, v)
                - cs.max(0.) * (if self.lady { 0.59 } else { 1.47 });
            let mut color = linen * (0.76 + 0.23 * v);
            if self.lady {
                color *= 0.94 + 0.14 * (5. * PI * v).cos();
            }
            (vec3(sn * r * fit, y, cs * r + 1.46), color)
        };
        canvas.patch(body, 52, 18, collar);
        if self.lady {
            // High gathered yoke and a small cabochon pinned at its throat.
            canvas.patch(body, 46, 20, |u, v| {
                let t = 2. * u - 1.;
                let (width, length) = match self.cut {
                    0 => (10.68, 7.36 - 3.12 * t * t),
                    1 => (7.15, 13.31 - 8.71 * t.abs()),
                    _ => (5.20, 9.68 - 1.41 * t * t),
                };
                let x = t * mix(6.6, width, v);
                let y = -2.14 - v * length;
                let fold = (13. * PI * t).cos();
                let z = chest_z(x, y) + 0.48 + 0.16 * fold;
                let trim = wave((v - 0.89) / 0.087);
                let color = linen * (0.79 + 0.074 * fold + 0.19 * v - 0.22 * trim);
                (vec3(x, y, z), color)
            });
            canvas.patch(body, 36, 10, |u, v| {
                let (sn, cs) = (u * TAU).sin_cos();
                let x = sn * 1.99 * v;
                let y = -5.62 + cs * 2.15 * v;
                let z = chest_z(x, y) + 1.83 - 1.06 * v * v;
                let gem = self.silk * 1.11;
                (vec3(x, y, z), gem.lerp(trim, smooth(0.55, 0.72, v)))
            });
            return;
        }

        let plunge = 19.42 + 2.26 * self.cut as f32;
        let opening = |y: f32| 7.47 * (1. + (y + 2.8) / plunge).max(0.);
        canvas.patch(body, 32, 32, |u, v| {
            let y = -2.76 - plunge * v;
            let x = (2. * u - 1.) * opening(y);
            let z = chest_z(x, y) + 0.24;
            let color = linen * (0.86 - 0.23 * v + 0.09 * (x * 3.8).cos());
            (vec3(x, y, z), color)
        });
        for side in [-1., 1.] {
            // Notched revers fold back over the jacket. Light catches the
            // rolling inside edge; a narrow dark line sits under the notch.
            canvas.patch(body, 18, 58, |u, v| {
                let y = -2.75 - (plunge + 4.18) * v;
                let notch = wave((v - 0.245) / 0.048);
                let length = 7.9 + 0.6 * self.cut as f32;
                let breadth = length * (1. - v) * (0.16 + 0.97 * smooth(0., 0.27, v))
                    + 1.27 * wave((v - 0.17) / 0.095) - 2.45 * notch;
                let a = opening(y) - 0.14 + u * breadth;
                let x = side * a;
                let roll = (1. - u) * (1. - v);
                let z = chest_z(x, y) + 0.52 + 1.11 * roll + 0.27 * (u * PI).sin();
                let piping = wave((u - 0.93) / 0.066);
                let seam = wave((v - 0.235 - 0.055 * (1. - u)) / 0.042);
                let color = self.coat * (1.31 + 0.33 * roll - 0.28 * piping - 0.39 * seam);
                (vec3(x, y, z), color)
            });
            canvas.patch(body, 16, 16, |u, v| {
                let x = side * mix(1.48 + 1.78 * v, 6.89 - 3.45 * v, u);
                let y = -0.04 - 2.02 * u - 6.10 * v;
                let z = chest_z(x, y.min(-0.81)) + 0.67 + 0.61 * (1. - u);
                (vec3(x, y, z), linen * (1. - 0.17 * u))
            });
        }
        // Folded bow or long silk tie between the collar points.
        if self.cut == 0 {
            for side in [-1., 1.] {
                canvas.patch(body, 18, 16, |u, v| {
                    let x = side * (0.51 + 4.82 * u);
                    let y = -4.13 + (v - 0.5) * (2.52 + 2.31 * u);
                    let fold = (v * TAU).cos() * (1. - u);
                    let z = chest_z(x, y) + 1.51 + 0.42 * fold + 0.61 * (u * PI).sin();
                    (vec3(x, y, z), self.silk * (0.99 + 0.28 * fold))
                });
            }
        } else {
            canvas.patch(body, 18, 36, |u, v| {
                let y = -4.84 - v * (plunge - 2.);
                let width = (1.09 + 2.47 * v).min(opening(y) + 0.02);
                let x = (2. * u - 1.) * width;
                let fold = (u * 3. * PI + 1.2 * v).sin();
                let z = chest_z(x, y) + 0.66 + 0.12 * fold;
                (vec3(x, y, z), self.silk * (0.92 + 0.19 * fold))
            });
        }
        canvas.patch(body, 22, 12, |u, v| {
            let y = -1.85 - 3.73 * v;
            let x = (2. * u - 1.) * (2.03 - v);
            let z = chest_z(x, y) + 1.63 + 0.93 * (PI * u).sin();
            let color = self.silk * (1.15 - 0.24 * v + 0.18 * (u * PI).sin());
            (vec3(x, y, z), color)
        });
    }
}

#[derive(Clone, Copy)]
struct Vertex {
    p: Vec3,
    n: Vec3,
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

// Keep the anonymous silver relief in its original camera and lighting.
fn cameo() -> Vec<PixelRun> {
    let mut portrait = Portrait::new();
    let turn = Quat::from_rotation_y(-0.14);
    let mut render = |tri: [Vertex; 3], color: Vec3| {
        portrait.triangle(tri.map(|v| {
            let p = turn * v.p;
            let n = turn * v.n;
            let z = 1. / (6.2 - p.z);
            let light = 0.62 + 0.52 * n.dot(vec3(-0.43, 0.49, 0.76)).max(0.);
            Sample {
                xy: [
                    SW as f32 * (GLASS[0] + p.x * 0.52 * 6.2 * z),
                    SH as f32 * (0.665 - p.y * 0.365 * 6.2 * z),
                ],
                reciprocal_depth: z,
                rgb: color * (light * z),
            }
        }));
    };
    let jacket = vec3(99., 121., 131.);
    let face = vec3(170., 186., 187.);
    let mut loft = |rings: &[(f32, f32, f32, f32)], material| {
        let point = |i: usize, a: f32| {
            let (y, x, rx, rz) = rings[i];
            let (s, c) = a.sin_cos();
            Vec3::new(x + rx * s, y, rz * c)
        };
        grid(rings.len(), 28, point, |tri| {
            render(tri, material)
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
    }, |tri| render(tri, face));
    portrait.collect_runs();
    portrait.runs
}

struct CachedPortrait {
    id: String,
    years: u32,
    preset: Option<Preset>,
    runs: Vec<PixelRun>,
}

// Keep just the two most recently displayed miniatures (including anonymous
// reliefs). All depth buffers and tessellation leave scope after baking.
fn draw_cached(
    mesh: &mut Mesh, bounds: [f32; 4], id: &str, years: u32,
    preset: Option<Preset>, bake: impl FnOnce() -> Vec<PixelRun>,
) {
    thread_local! {
        static CACHE: RefCell<[Option<CachedPortrait>; 2]> = const { RefCell::new([None, None]) };
    }
    draw_glass(mesh, bounds);
    CACHE.with(|cache| {
        let mut photos = cache.borrow_mut();
        let matches = |entry: &Option<CachedPortrait>| {
            entry.as_ref().is_some_and(|p| p.id == id && p.years == years && p.preset == preset)
        };
        if !matches(&photos[0]) {
            photos.swap(0, 1);
            if !matches(&photos[0]) {
                photos[0] = None;
                photos[0] = Some(CachedPortrait {
                    id: id.to_owned(), years, preset, runs: bake(),
                });
            }
        }
        if let Some(p) = &photos[0] {
            draw_runs(mesh, bounds, &p.runs);
        }
    });
}

pub(super) fn draw_unrecorded(mesh: &mut Mesh, bounds: [f32; 4]) {
    draw_cached(mesh, bounds, "", 0, None, cameo);
}

fn portrait_id(person: &PersonView) -> Option<&str> {
    let id = match person.id.trim() {
        "" | "person:" => return None,
        "person:player" => person.name.trim(),
        id => id,
    };
    (!id.is_empty()).then_some(id)
}

fn draw_person(mesh: &mut Mesh, bounds: [f32; 4], preset: Preset, id: &str, years: u32) {
    draw_cached(mesh, bounds, id, years, Some(preset), || {
        Portrait::new().bake(&Sitter::new(preset, id, years))
    });
}

pub(super) fn draw(
    mesh: &mut Mesh, bounds: [f32; 4], preset: Preset, person: &PersonView,
) {
    match portrait_id(person) {
        Some(id) => draw_person(mesh, bounds, preset, id, person.age_years),
        None => draw_unrecorded(mesh, bounds),
    }
}

/// Only the mirror inputs travel with a seat. The world owns the profile.
pub(crate) struct Likeness {
    id: String,
    years: u32,
    preset: Preset,
}

impl Likeness {
    pub(super) fn read(person: &PersonView, sex: wwo_map_lab::formal_population::CohortSex) -> Option<Self> {
        use wwo_map_lab::formal_population::CohortSex;
        let preset = match sex {
            CohortSex::Male => Preset::Man,
            CohortSex::Female => Preset::Woman,
        };
        Some(Self { id: portrait_id(person)?.to_owned(), years: person.age_years, preset })
    }

    /// Fit the glass inside the existing engraving without stretching the face.
    pub(crate) fn draw_in(&self, mesh: &mut Mesh, [x, y, w, h]: [f32; 4]) {
        let [cx, cy, rx, ry] = GLASS;
        let scale = (w / (2. * rx * W as f32)).min(h / (2. * ry * H as f32));
        let (width, height) = (W as f32 * scale, H as f32 * scale);
        let frame = [x + w * 0.5 - width * cx, y + h * 0.5 - height * cy, width, height];
        draw_person(mesh, frame, self.preset, &self.id, self.years);
    }
}
