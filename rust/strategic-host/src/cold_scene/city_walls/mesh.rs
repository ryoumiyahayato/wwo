//! Unit curtain spans run along local Z. The plinth extends below the DEM.
//! Colours are linear RGBA8, shared with the resident instance pipeline.
use super::*;
use glam::Vec3;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    Brick,
    Gate,
    Rampart,
    Bastion,
    Stone,
    Tower,
}

#[derive(Default)]
struct Mesh(Vec<PackVertex>);

impl Mesh {
    fn quad(&mut self, [a, b, c, d]: [Vec3; 4], rgb: [u8; 3]) {
        let normal = (b - a).cross(c - a).normalize().to_array();
        let vertices = [a, b, c, a, c, d];
        let n = if c == d { 3 } else { 6 };
        for &p in &vertices[..n] {
            self.0.push(PackVertex {
                position: p.to_array(),
                normal,
                color: [rgb[0], rgb[1], rgb[2], 255],
            });
        }
    }

    // Horizontal sections allow battered walls, coping, and hipped roofs.
    fn course(
        &mut self,
        center: [f32; 2],
        y: [f32; 2],
        base: [f32; 2],
        top: [f32; 2],
        rgb: [u8; 3],
    ) {
        let ring = |[x, z]: [f32; 2], h| {
            [[-x, -z], [-x, z], [x, z], [x, -z]]
                .map(|[dx, dz]| Vec3::new(center[0] + dx, h, center[1] + dz))
        };
        let lo = ring(base, y[0]);
        let hi = ring(top, y[1]);
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.quad([lo[i], lo[j], hi[j], hi[i]], rgb);
        }
        self.quad(hi, rgb);
    }
}

impl Part {
    pub(super) fn vertices(self) -> Vec<PackVertex> {
        let mut m = Mesh::default();
        let pale = [181, 165, 133];
        let slate = [9, 15, 21];
        let ashlar = [19, 24, 29];
        let brick = [85, 24, 12];
        let o = [0.; 2];
        match self {
            Self::Brick | Self::Stone | Self::Rampart => {
                let west = self == Self::Stone;
                let french = self == Self::Rampart;
                let body = if west {
                    [86, 49, 27]
                } else if french {
                    [33, 27, 19]
                } else {
                    ashlar
                };
                m.course(o, [-0.22, 0.88], [0.55, 0.5], [0.42, 0.5], body);
                if west {
                    for h in [0.29, 0.63] {
                        m.course(o, [h, h + 0.09], [0.51, 0.5], [0.50, 0.5], brick);
                    }
                }
                m.course(
                    o,
                    [0.88, 0.96],
                    [0.45, 0.5],
                    [0.45, 0.5],
                    if french { [43, 65, 19] } else { pale },
                );
                for side in [-1., 1.] {
                    m.course(
                        [side * 0.39, 0.],
                        [0.96, 1.07],
                        [0.065, 0.5],
                        [0.065, 0.5],
                        body,
                    );
                    if !french {
                        for i in 0..4 {
                            m.course(
                                [side * 0.39, i as f32 * 0.25 - 0.375],
                                [1.07, 1.18],
                                [0.067, 0.072],
                                [0.067, 0.072],
                                pale,
                            );
                        }
                    }
                }
            }
            Self::Gate => {
                // Open portal between the two piers. Keep both eaves above it.
                for s in [-1., 1.] {
                    m.course(
                        [0., s * 0.38],
                        [-0.14, 0.44],
                        [0.34, 0.12],
                        [0.29, 0.12],
                        ashlar,
                    );
                }
                m.course(o, [0.44, 0.56], [0.32, 0.5], [0.32, 0.5], pale);
                for (h, r) in [(0.56, 0.47), (0.79, 0.39)] {
                    m.course(
                        o,
                        [h, h + 0.12],
                        [0.21, r - 0.09],
                        [0.21, r - 0.09],
                        [112, 31, 16],
                    );
                    m.course(
                        o,
                        [h + 0.12, h + 0.25],
                        [0.335, r],
                        [0.035, r - 0.13],
                        slate,
                    );
                }
            }
            Self::Bastion => {
                // Two faces meeting at the outward salient, two flanks
                // returning to the curtain and an earth-filled gorge.
                let ring = |y: f32, r: f32| {
                    [
                        (-0.59_f32, 0_f32),
                        (-0.19, 0.5),
                        (0.46, 0.41),
                        (0.46, -0.41),
                        (-0.19, -0.5),
                    ]
                    .map(|(x, z)| Vec3::new(x * r, y, z * r))
                };
                let lo = ring(-0.2, 1.);
                let hi = ring(1., 0.84);
                for i in 0..5 {
                    let j = (i + 1) % 5;
                    m.quad([lo[i], lo[j], hi[j], hi[i]], [66, 47, 30]);
                }
                let [a, b, c, d, e] = hi;
                m.quad([a, b, c, d], [57, 82, 28]);
                m.quad([a, d, e, e], [57, 82, 28]);
            }
            Self::Tower => {
                m.course(o, [-0.15, 0.88], [0.5, 0.5], [0.43, 0.43], [106, 59, 32]);
                m.course(o, [0.63, 0.72], [0.47, 0.47], [0.47, 0.47], brick);
                m.course(o, [0.88, 0.96], [0.49, 0.49], [0.49, 0.49], pale);
                for x in [-0.38, 0.38] {
                    for z in [-0.38, 0.38] {
                        m.course([x, z], [0.96, 1.1], [0.11, 0.11], [0.11, 0.11], pale);
                    }
                }
            }
        }
        m.0
    }
}
