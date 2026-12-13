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
    owner: Option<&'a str>,
    occupied: bool,
}

type Point = [f32; 2];

fn middle(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

fn trace<'a>(
    size: [u32; 2],
    sample: impl Fn(Point) -> Cell<'a>,
    mut hostile: impl FnMut(&'a str, &'a str) -> bool,
) -> Mesh {
    let [w, h] = size.map(|x| x as f32);
    // Two rows of samples, at most 200 x 128 squares, even at 4K.
    let d = (w / 200.).max(h / 128.).max(9.).ceil();
    let cols = (w / d).ceil() as usize;
    let rows = (h / d).ceil() as usize;
    let mut upper = vec![Cell::default(); cols + 1];
    let mut lower = upper.clone();
    let mut field = Mesh::default();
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
                    field.line(p[3], p[1], 1.25, [251, 194, 116, 105]);
                }
                let mut crossings = [[0.; 2]; 4];
                let mut n = 0;
                for k in 0..4 {
                    let l = (k + 1) % 4;
                    let (Some(a), Some(b)) = (cells[k].owner, cells[l].owner) else {
                        continue;
                    };
                    if a == b || !hostile(a, b) {
                        continue;
                    }
                    // Refine each crossing. A third controller, missing cell or
                    // strait is not a land border between these two controllers.
                    let (mut start, mut end) = (p[k], p[l]);
                    let mut contact = true;
                    for _ in 0..4 {
                        let m = middle(start, end);
                        match sample(m).owner {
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
                if n == 2 && sample(middle(crossings[0], crossings[1])).owner.is_some() {
                    edges.push((crossings[0], crossings[1]));
                } else if n > 0 {
                    let center = middle(p[0], p[2]);
                    if sample(center).owner.is_some() {
                        for &q in &crossings[..n] {
                            edges.push((q, center));
                        }
                    }
                }
            }
        }
        std::mem::swap(&mut upper, &mut lower);
    }
    for &(a, b) in &edges {
        field.line(a, b, 5., [17, 27, 46, 180]);
    }
    for (a, b) in edges {
        let m = middle(a, b);
        field.line(a, m, 3., [202, 65, 50, 242]);
        field.line(m, b, 3., [80, 146, 212, 242]);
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
            |pt| {
                let Some(ll) = geographic(pt) else {
                    return Cell::default();
                };
                let Some(row) = v.world.staff_district(ll) else {
                    return Cell::default();
                };
                Cell {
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
    fn only_adjacent_belligerents_make_a_front() {
        let map = |gap: f32, war: bool| {
            trace(
                [90, 90],
                |[x, _]| Cell {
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
                |p| Cell {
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
