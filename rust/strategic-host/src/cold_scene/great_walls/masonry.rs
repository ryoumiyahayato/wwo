use super::{PackVertex, Range};

type Paint = [u8; 3];

// Local axes: across, up and along. Use shared span ends (z=0,1) and
// sink the foot below the drape to close the skirt between DEM samples.
fn block(mesh: &mut Vec<PackVertex>, lo: [f32; 3], hi: [f32; 3], paint: Paint) {
    for (axis, positive) in [(0, false), (0, true), (1, true), (2, false), (2, true)] {
        let mut normal = [0.; 3];
        normal[axis] = if positive { 1. } else { -1. };
        for i in [0, 1, 3, 3, 2, 0] {
            let mut position = lo;
            if positive {
                position[axis] = hi[axis];
            }
            for k in 1..=2 {
                let dim = (axis + k) % 3;
                if i & (1 << (k - 1)) != 0 {
                    position[dim] = hi[dim];
                }
            }
            let [r, g, b] = paint;
            mesh.push(PackVertex {
                position,
                normal,
                color: [r, g, b, 255],
            });
        }
    }
}

pub(super) fn models() -> (Vec<PackVertex>, [Range<u32>; 4]) {
    let mut mesh = Vec::new();
    let spans = std::array::from_fn(|i| {
        let start = mesh.len() as u32;
        let roman = i >= 2;
        let stone = if roman { [102, 91, 66] } else { [96, 89, 78] };
        let cap = if roman {
            [190, 168, 119]
        } else {
            [166, 154, 135]
        };
        let dark = [36, 30, 26];
        // A draped contact strip at the base. Its transparent outer edge
        // follows the same join vectors as the stone courses.
        if i % 2 == 0 {
            for side in [-1., 1.] {
                for j in 0..4 {
                    for (x, dz, alpha) in [
                        (0.46, 0., 166),
                        (1., 0., 0),
                        (1., 1., 0),
                        (1., 1., 0),
                        (0.46, 1., 166),
                        (0.46, 0., 166),
                    ] {
                        mesh.push(PackVertex {
                            position: [side * x, 0.015, (j as f32 + dz) * 0.25],
                            normal: [0., 1., 0.],
                            color: [3, 2, 1, alpha],
                        });
                    }
                }
            }
        }
        let mut add = |lo, hi, paint| block(&mut mesh, lo, hi, paint);
        if i % 2 == 0 {
            for j in 0..4 {
                let z = j as f32 / 4.;
                add([-0.5, -1., z], [0.5, 0.83, z + 0.25], stone);
                for x in [-0.5, 0.33] {
                    add([x, 0.83, z], [x + 0.17, 1., z + 0.25], cap);
                    if !roman {
                        add([x, 1., z], [x + 0.17, 1.16, z + 0.12], cap);
                    }
                }
            }
        } else if roman {
            // Open milecastle court, two gate towers and a tiled barrack.
            add([-1.35, -1., -1.4], [1.35, 0.64, 1.4], dark);
            for x in [-1.35, 1.03] {
                add([x, 0.64, -1.4], [x + 0.32, 1.23, 1.4], cap);
            }
            for z in [-1.4, 1.08] {
                add([-1.03, 0.64, z], [1.03, 1.18, z + 0.32], stone);
                add([-0.4, 1.18, z - 0.14], [0.4, 1.68, z + 0.46], cap);
            }
            add([0.2, 0.64, -0.86], [0.91, 1.04, 0.86], [131, 48, 24]);
        } else {
            // Battered plinth, gallery, recessed embrasures and parapet.
            add([-1.22, -1., -1.22], [1.22, 0.88, 1.22], dark);
            add([-1.09, 0.88, -1.09], [1.09, 1.95, 1.09], stone);
            for s in [-1., 1.] {
                for x in [-0.62, 0., 0.62] {
                    add(
                        [x - 0.13, 1.19, 1.10 * s - 0.01],
                        [x + 0.13, 1.68, 1.10 * s + 0.01],
                        dark,
                    );
                    add(
                        [1.10 * s - 0.01, 1.19, x - 0.13],
                        [1.10 * s + 0.01, 1.68, x + 0.13],
                        dark,
                    );
                }
            }
            add([-1.19, 1.95, -1.19], [1.19, 2.1, 1.19], cap);
            add([-0.85, 2.1, -0.85], [0.85, 2.14, 0.85], dark);
            for x in [-1.17, 0.83] {
                for z in [-1.17, -0.5, 0.16, 0.83] {
                    add([x, 2.1, z], [x + 0.34, 2.38, z + 0.34], cap);
                }
                for z in [-0.5, 0.16] {
                    add([z, 2.1, x], [z + 0.34, 2.38, x + 0.34], cap);
                }
            }
        }
        start..mesh.len() as u32
    });
    (mesh, spans)
}
