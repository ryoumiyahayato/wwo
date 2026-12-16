//! Screen-space contours of the resident fixed-ID raster; never infer a front
//! from occupied status, generic political borders, or neighbouring unit icons.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};
use wwo_map_lab::{
    administrative::{AdminStateTable, Occupation},
    formal_bootstrap::organization_diplomacy::Conflict,
};

pub(super) struct Contours {
    view: Camera,
    size: [u32; 2],
    states: Weak<AdminStateTable>,
    pairs: Vec<(String, String, bool)>,
    mesh: Mesh,
}

fn war(w: &InitialWorld, a: &str, b: &str) -> bool {
    w.bilateral_relation(a, b)
        .is_some_and(|r| r.conflict == Conflict::War)
}

impl Contours {
    fn valid(&self, v: &View<'_>) -> bool {
        self.size == v.size
            && &self.view == v.camera
            && self
                .states
                .ptr_eq(&Arc::downgrade(v.world.administration()))
            && self
                .pairs
                .iter()
                .all(|(a, b, old)| war(v.world, a, b) == *old)
    }
}

#[derive(Clone, Copy, Default)]
struct Cell<'a> {
    legal: Option<&'a str>,
    owner: Option<&'a str>,
    occupied: bool,
}

type Point = [f32; 2];

fn middle(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

/// The HUD uses an 80-pixel ruler. Hold the city view clear at the
/// camera minimum (2.04 km), then fade up to full weight at 20 km.
#[derive(Clone, Copy)]
struct LineLod {
    alpha: f32,
    border: f32,
    front: f32,
}

impl LineLod {
    fn at(mpp: f64) -> Self {
        let km = mpp * crate::camera::SCALE_TARGET_PIXELS / 1000.;
        let alpha = ((km / 2.1).ln() / (20_f64 / 2.1).ln()).clamp(0., 1.) as f32;
        Self {
            alpha,
            border: 0.75 + 1.25 * alpha,
            front: 1. + 2. * alpha,
        }
    }
    fn tint(self, mut color: Color) -> Color {
        color[3] = (color[3] as f32 * self.alpha).round() as u8;
        color
    }
}

fn trace<'a>(
    size: [u32; 2],
    lod: LineLod,
    sample: impl Fn(Point) -> Cell<'a>,
    mut hostile: impl FnMut(&'a str, &'a str) -> bool,
) -> Mesh {
    if lod.alpha == 0. {
        return Mesh::default();
    }
    let [w, h] = size.map(|x| x as f32);
    // Two rows of samples, at most 200 x 128 squares, even at 4K.
    let d = (w / 200.).max(h / 128.).max(9.).ceil();
    let cols = (w / d).ceil() as usize;
    let rows = (h / d).ceil() as usize;
    let mut upper = vec![Cell::default(); cols + 1];
    let mut lower = upper.clone();
    let mut field = Mesh::default();
    let mut borders = Vec::new();
    let mut edges = Vec::new();
    for j in 0..=rows {
        let y = j as f32 * d;
        for (i, c) in lower.iter_mut().enumerate() {
            *c = sample([i as f32 * d, y]);
        }
        if j > 0 {
            for i in 0..cols {
                let x = i as f32 * d;
                let cells = [upper[i], upper[i + 1], lower[i + 1], lower[i]];
                let p = [[x, y - d], [x + d, y - d], [x + d, y], [x, y]];
                if cells.iter().all(|s| s.occupied) && sample(middle(p[0], p[2])).occupied {
                    field.line(p[3], p[1], 1.25, lod.tint([251, 194, 116, 105]));
                }
                // Legal sovereignty and belligerent control are independent.
                // Reuse both sample rows, and paint fronts above borders.
                for front in [false, true] {
                    let key = |c: Cell<'a>| if front { c.owner } else { c.legal };
                    let lines = if front { &mut edges } else { &mut borders };
                    let mut crossings = [[0.; 2]; 4];
                    let mut n = 0;
                    for k in 0..4 {
                        let l = (k + 1) % 4;
                        let (Some(a), Some(b)) = (key(cells[k]), key(cells[l])) else {
                            continue;
                        };
                        if a == b || (front && !hostile(a, b)) {
                            continue;
                        }
                        // Refine each crossing. A third controller, missing cell or
                        // strait is not a land border between these two controllers.
                        let (mut start, mut end) = (p[k], p[l]);
                        let mut contact = true;
                        for _ in 0..4 {
                            let m = middle(start, end);
                            match key(sample(m)) {
                                Some(c) if c == a => start = m,
                                Some(c) if c == b => end = m,
                                _ => {
                                    contact = false;
                                    break;
                                }
                            }
                        }
                        if contact {
                            crossings[n] = middle(start, end);
                            n += 1;
                        }
                    }
                    if n == 2 && key(sample(middle(crossings[0], crossings[1]))).is_some() {
                        lines.push((crossings[0], crossings[1]));
                    } else if n > 0 {
                        let center = middle(p[0], p[2]);
                        if key(sample(center)).is_some() {
                            for &q in &crossings[..n] {
                                lines.push((q, center));
                            }
                        }
                    }
                }
            }
        }
        std::mem::swap(&mut upper, &mut lower);
    }
    for (a, b) in borders {
        field.line(a, b, lod.border + 1.5, lod.tint([26, 32, 46, 185]));
        field.line(a, b, lod.border, lod.tint([248, 229, 177, 222]));
    }
    for &(a, b) in &edges {
        field.line(a, b, lod.front + 2., lod.tint([17, 27, 46, 180]));
    }
    for (a, b) in edges {
        let m = middle(a, b);
        field.line(a, m, lod.front, lod.tint([202, 65, 50, 242]));
        field.line(m, b, lod.front, lod.tint([80, 146, 212, 242]));
    }
    field
}

pub(super) fn draw(
    v: &View<'_>,
    cache: &mut Option<Contours>,
    under: &mut Mesh,
    water: impl Fn([f64; 2]) -> Option<bool>,
) {
    let geographic = |pt: Point| {
        v.camera
            .vector(pt.map(f64::from), v.size)
            .map(crate::camera::geographic)
    };
    if cache.as_ref().is_none_or(|c| !c.valid(v)) {
        let mut pairs = BTreeMap::new();
        let mesh = trace(
            v.size,
            LineLod::at(v.camera.mpp),
            |pt| {
                let Some(ll) = geographic(pt) else {
                    return Cell::default();
                };
                let Some(row) = v.world.staff_district(ll) else {
                    return Cell::default();
                };
                Cell {
                    legal: row.legal_polity_id.as_deref(),
                    owner: row.controlling_government_org_id.as_deref(),
                    occupied: row.occupation == Occupation::Occupied,
                }
            },
            |a, b| {
                let (a, b) = if a < b { (a, b) } else { (b, a) };
                *pairs.entry((a, b)).or_insert_with(|| war(v.world, a, b))
            },
        );
        *cache = Some(Contours {
            view: v.camera.clone(),
            size: v.size,
            states: Arc::downgrade(v.world.administration()),
            pairs: pairs
                .into_iter()
                .map(|((a, b), value)| (a.to_owned(), b.to_owned(), value))
                .collect(),
            mesh,
        });
    }
    if let Some(c) = cache {
        under.append(&c.mesh);
    }
    for (port, zone) in v.world.staff_blockades() {
        let Some(p) = v.project(port) else { continue };
        let Some(q) = v.camera.project(zone, v.size) else {
            continue;
        };
        let angle = (q[1] as f32 - p[1]).atan2(q[0] as f32 - p[0]);
        let radius = (30. - v.camera.mpp as f32 * 0.003).clamp(15., 30.);
        blockade(under, p, radius, angle, |s| {
            geographic(s).and_then(&water) == Some(true)
        });
    }
}

fn blockade(mesh: &mut Mesh, center: Point, r: f32, angle: f32, sea: impl Fn(Point) -> bool) {
    let point = |i: i32| {
        let a = angle + i as f32 * 0.05;
        [center[0] + r * a.cos(), center[1] + r * a.sin()]
    };
    for i in -24..24 {
        let a = point(i);
        let b = point(i + 1);
        if sea(a) && sea(b) && sea(middle(a, b)) {
            mesh.line(a, b, 2.4, [198, 45, 38, 234]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn p78_border_and_front_fade_independently_of_occupation() {
        let map = |mpp, war| {
            trace(
                [90, 90],
                LineLod::at(mpp),
                |[x, _]| Cell {
                    legal: Some(if x < 23. { "A" } else { "B" }),
                    owner: Some(if x < 68. { "A" } else { "B" }),
                    occupied: false,
                },
                |_, _| war,
            )
        };
        let peace = map(250., false);
        assert!(!peace.vertices.is_empty());
        assert!(peace.vertices.iter().all(|v| v.position[0] < 30.));
        let both = map(250., true);
        assert!(both.vertices.iter().any(|v| v.position[0] > 60.));
        let alpha = |mpp| {
            map(mpp, true)
                .vertices
                .iter()
                .map(|v| v.color[3])
                .max()
                .unwrap_or(0)
        };
        let levels = [crate::camera::MIN_MPP, 62.5, 125., 250.].map(alpha);
        assert_eq!((levels[0], levels[3]), (0, 242));
        assert!(levels.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn only_adjacent_belligerents_make_a_front() {
        let map = |gap: f32, war: bool| {
            trace(
                [90, 90],
                LineLod::at(250.),
                |[x, _]| Cell {
                    legal: None,
                    owner: if (x - 41.).abs() < gap {
                        None
                    } else if x < 41. {
                        Some("A")
                    } else {
                        Some("B")
                    },
                    occupied: false,
                },
                |_, _| war,
            )
        };
        assert!(map(0., false).indices.is_empty());
        assert!(map(2., true).indices.is_empty());
        let m = map(0., true);
        assert_eq!(m.indices.len(), 10 * 3 * 6);
        assert!(m.vertices.iter().all(|v| (v.position[0] - 41.).abs() < 3.));
    }
    #[test]
    fn occupied_hatches_do_not_bridge_a_hole() {
        let map = |unknown: bool| {
            trace(
                [9, 9],
                LineLod::at(250.),
                |p| Cell {
                    legal: None,
                    owner: Some("A"),
                    occupied: !unknown || p != [4.5, 4.5],
                },
                |_, _| false,
            )
        };
        assert!(map(true).indices.is_empty());
        assert_eq!(map(false).indices.len(), 6);
    }
    #[test]
    fn blockade_is_seaward_and_stops_at_land() {
        let draw = |sea: fn(Point) -> bool| {
            let mut m = Mesh::default();
            blockade(&mut m, [40., 40.], 20., 0., sea);
            m
        };
        assert!(draw(|_| false).indices.is_empty());
        let all = draw(|_| true);
        let clipped = draw(|p| p[1] >= 40.);
        assert_eq!(all.indices.len(), 48 * 6);
        assert_eq!(clipped.indices.len(), 24 * 6);
        assert!(clipped
            .vertices
            .iter()
            .all(|v| v.position[0] > 40. && v.position[1] >= 39.));
    }
}
