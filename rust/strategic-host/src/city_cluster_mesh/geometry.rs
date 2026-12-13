use super::{Kind, ModelMesh, ModelVertex};
use glam::Vec3;

type Point = [f32; 3];
type Color = [f32; 3];
const BRICK: Color = [0.42, 0.20, 0.12];
const STONE: Color = [0.65, 0.55, 0.39];
const SLATE: Color = [0.12, 0.15, 0.17];
const COPPER: Color = [0.10, 0.31, 0.26];
const TIMBER: Color = [0.25, 0.15, 0.08];

/// Convex planar faces, CCW as seen from outside. Split at hard edges
/// (including roof ridges) but share the four corners within each quad.
fn face<const N: usize>(mesh: &mut ModelMesh, points: [Point; N], color: Color) {
    let [a, b, c] = [points[0], points[1], points[2]].map(Vec3::from_array);
    let normal = (b - a).cross(c - a).normalize().to_array();
    let [r, g, b] = color;
    let start = mesh.vertices.len() as u32;
    mesh.vertices.extend(points.map(|position| ModelVertex {
        position,
        normal,
        color: [r, g, b, 1.],
    }));
    for i in 1..N as u32 - 1 {
        mesh.indices.extend([start, start + i, start + i + 1]);
    }
}

// No hidden ground faces. A pitched roof covers its own shell.
fn block(mesh: &mut ModelMesh, lo: Point, hi: Point, color: Color, lid: bool) {
    let [x, y, z] = lo;
    let [r, h, f] = hi;
    let top = [[x, h, z], [x, h, f], [r, h, f], [r, h, z]];
    for i in 0..4 {
        let [a, b] = [top[i], top[(i + 1) % 4]];
        face(mesh, [[a[0], y, a[2]], [b[0], y, b[2]], b, a], color);
    }
    if lid {
        face(mesh, top, color);
    }
}

// A single ridge for a gable; repeated asymmetric sheds with northlight
// glazing for a mill. Each tooth has its own closed triangular ends.
fn roof(mesh: &mut ModelMesh, lo: Point, hi: Point, teeth: u32, wall: Color, tile: Color) {
    let [l, y, back] = lo;
    let [r, peak, front] = hi;
    let pitch = (front - back) / teeth as f32;
    let (split, glass) = if teeth == 1 {
        (0.5, tile)
    } else {
        (0.13, [0.37, 0.55, 0.57])
    };
    for i in 0..teeth {
        let z = back + pitch * i as f32;
        let mid = z + pitch * split;
        let end = z + pitch;
        face(
            mesh,
            [[l, y, z], [l, peak, mid], [r, peak, mid], [r, y, z]],
            glass,
        );
        face(
            mesh,
            [[l, peak, mid], [l, y, end], [r, y, end], [r, peak, mid]],
            tile,
        );
        face(mesh, [[l, y, end], [l, peak, mid], [l, y, z]], wall);
        face(mesh, [[r, y, z], [r, peak, mid], [r, y, end]], wall);
    }
}

// Octagonal courses for the tapered stack, its lip and the copper cupola.
// Profile records contain height, radius and pigment of the next course.
fn courses(mesh: &mut ModelMesh, [x, z]: [f32; 2], profile: &[(f32, f32, Color)]) {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const RING: [[f32; 2]; 8] = [
        [1., 0.],
        [D, D],
        [0., 1.],
        [-D, D],
        [-1., 0.],
        [-D, -D],
        [0., -1.],
        [D, -D],
    ];
    let point = |i: usize, y: f32, r: f32| [x + r * RING[i][0], y, z + r * RING[i][1]];
    for step in profile.windows(2) {
        let (y, r, color) = step[0];
        let (h, t, _) = step[1];
        for i in 0..8 {
            let j = (i + 1) % 8;
            let tri = [point(i, y, r), point(i, h, t), point(j, y, r)];
            if t == 0. {
                face(mesh, tri, color);
            } else {
                face(mesh, [tri[0], tri[1], point(j, h, t), tri[2]], color);
            }
        }
    }
}

/// Build one shared mesh per kind, not one mesh per lot. Pigments are linear.
pub fn mesh(kind: Kind) -> ModelMesh {
    let mut m = ModelMesh::default();
    match kind {
        Kind::House => {
            block(&mut m, [-12., 0., -7.], [12., 1.5, 7.], STONE, false);
            block(&mut m, [-12., 1.5, -7.], [12., 9., 7.], BRICK, false);
            roof(
                &mut m,
                [-12., 9., -7.],
                [12., 13., 7.],
                1,
                BRICK,
                [0.38, 0.105, 0.055],
            );
            block(&mut m, [6., 10., -2.], [8., 15., 0.], STONE, true);
        }
        Kind::Works => {
            block(&mut m, [-22., 0., -13.], [22., 9., 13.], BRICK, false);
            roof(&mut m, [-22., 9., -13.], [22., 14., 13.], 4, BRICK, SLATE);
            courses(
                &mut m,
                [16., 8.],
                &[
                    (9., 2.6, BRICK),
                    (34., 1.6, STONE),
                    (34.8, 2., BRICK),
                    (36., 2., SLATE),
                    (36., 0., SLATE),
                ],
            );
        }
        Kind::Wharf => {
            block(&mut m, [-22., 0., -18.], [22., 2., 9.], STONE, true);
            block(&mut m, [-6., 0., 9.], [6., 2., 21.], TIMBER, true);
            block(&mut m, [-18., 2., -16.], [18., 10., 3.], TIMBER, false);
            roof(&mut m, [-18., 10., -16.], [18., 15., 3.], 1, TIMBER, SLATE);
            for x in [-12., 0., 12.] {
                face(
                    &mut m,
                    [
                        [x - 3., 2., 3.05],
                        [x + 3., 2., 3.05],
                        [x + 3., 8., 3.05],
                        [x - 3., 8., 3.05],
                    ],
                    SLATE,
                );
            }
        }
        Kind::Civic => {
            block(&mut m, [-15., 0., -11.], [15., 12., 11.], STONE, true);
            block(&mut m, [-16., 12., -12.], [16., 14., 12.], SLATE, true);
            courses(
                &mut m,
                [0., 0.],
                &[
                    (14., 9., STONE),
                    (20., 9., COPPER),
                    (24., 8., COPPER),
                    (28., 5., COPPER),
                    (30., 1.5, STONE),
                    (34., 0., STONE),
                ],
            );
        }
    }
    m
}
