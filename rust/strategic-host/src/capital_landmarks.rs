use crate::landmarks::{ModelMesh, ModelVertex};
use glam::{Quat, Vec3};

const STONE: [f32; 3] = [0.45, 0.44, 0.40];
const COURT: [f32; 3] = [0.24, 0.22, 0.19];
const BRICK: [f32; 3] = [0.31, 0.18, 0.14];
const LACQUER: [f32; 3] = [0.42, 0.11, 0.065];
const GOLD_TILE: [f32; 3] = [0.58, 0.33, 0.075];
const GRAY_TILE: [f32; 3] = [0.145, 0.15, 0.14];
const WALL_COPING: [f32; 3] = [0.25, 0.19, 0.13];
const WATER: [f32; 3] = [0.085, 0.19, 0.20];
const GARDEN: [f32; 3] = [0.24, 0.28, 0.17];

type Point = [f32; 3];

struct Architecture(ModelMesh);

impl Architecture {
    fn face(&mut self, points: &[Point], color: [f32; 3]) {
        let edge = |i| Vec3::from_array(points[i]) - Vec3::from_array(points[0]);
        let normal = edge(1).cross(edge(2)).normalize().to_array();
        let base = self.0.vertices.len() as u32;
        self.0
            .vertices
            .extend(points.iter().map(|&position| ModelVertex {
                position,
                normal,
                color: [color[0], color[1], color[2], 1.],
            }));
        for i in 1..points.len() as u32 - 1 {
            self.0.indices.extend([base, base + i, base + i + 1]);
        }
    }

    fn surface(&mut self, center: [f32; 2], size: [f32; 2], y: f32, color: [f32; 3]) {
        let [a, b, c, d] = rectangle(center, size, y, 0.);
        self.face(&[a, d, c, b], color);
    }

    fn block(&mut self, center: [f32; 2], size: [f32; 2], base: f32, height: f32, color: [f32; 3]) {
        let bottom = rectangle(center, size, base, 0.);
        let top = rectangle(center, size, base + height, 0.);
        self.band(bottom, top, color);
        self.face(&[top[0], top[3], top[2], top[1]], color);
    }

    fn band(&mut self, lower: [Point; 4], upper: [Point; 4], color: [f32; 3]) {
        for i in 0..4 {
            let next = (i + 1) % 4;
            self.face(&[lower[i], upper[i], upper[next]], color);
            self.face(&[lower[i], upper[next], lower[next]], color);
        }
    }

    // Curved eaves and a hip ridge in local metres. Used for halls, gates and pavilions.
    fn hip_roof(&mut self, center: [f32; 2], [w, d]: [f32; 2], y: f32, h: f32, color: [f32; 3]) {
        let along_z = d > w;
        let (w, d) = if along_z { (d, w) } else { (w, d) };
        let ring = |size, y, lift| {
            rectangle([0.; 2], size, y, lift).map(|[x, y, z]| {
                let [x, z] = if along_z { [z, -x] } else { [x, z] };
                [center[0] + x, y, center[1] + z]
            })
        };
        let eave = ring([w, d], y, h * 0.12);
        let lower_slope = ring([w * 0.92, d * 0.70], y + h * 0.18, 0.);
        let upper_slope = ring([w * 0.80, d * 0.32], y + h * 0.53, 0.);
        let ridge = ring([w * 0.61, d * 0.035], y + h, 0.);
        let lip = ring([w, d], y - 0.38, h * 0.12);
        self.band(lip, eave, color.map(|component| component * 0.62));
        self.band(eave, lower_slope, color);
        self.band(lower_slope, upper_slope, color);
        self.band(upper_slope, ridge, color);
        self.face(&[ridge[0], ridge[3], ridge[2], ridge[1]], color);
    }

    fn hall(
        &mut self,
        center: [f32; 2],
        [w, d]: [f32; 2],
        y: f32,
        h: f32,
        roof: [f32; 3],
        double_eaves: bool,
    ) {
        let wall_top = y + h * 0.56;
        self.block(center, [w * 0.86, d * 0.75], y, h * 0.56, LACQUER);
        if w >= 22. {
            for bay in -4..=4 {
                let x = center[0] + bay as f32 * w * 0.105;
                let column = (w * 0.023).clamp(0.5, 1.6);
                for side in [-1., 1.] {
                    self.block(
                        [x, center[1] + side * d * 0.40],
                        [column; 2],
                        y,
                        h * 0.56,
                        BRICK,
                    );
                }
            }
        }
        if double_eaves {
            self.hip_roof(center, [w, d], wall_top, h * 0.32, roof);
            self.block(center, [w * 0.68, d * 0.52], wall_top, h * 0.23, LACQUER);
            self.hip_roof(center, [w * 0.82, d * 0.68], y + h * 0.79, h * 0.44, roof);
        } else {
            self.hip_roof(center, [w, d], wall_top, h * 0.44, roof);
        }
    }

    fn gate(&mut self, [x, z]: [f32; 2], width: f32, depth: f32, east_west: bool) {
        let rotation = Quat::from_rotation_y(if east_west {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        });
        let start = self.0.vertices.len();
        for side in [-1., 1.] {
            self.block(
                [side * width * 0.32, 0.],
                [width * 0.36, depth],
                0.,
                10.,
                BRICK,
            );
        }
        self.block([0., 0.], [width, depth], 7.3, 2.7, BRICK);
        self.hall(
            [0., 0.],
            [width * 0.87, depth * 1.32],
            10.,
            10.,
            GOLD_TILE,
            true,
        );
        for vertex in &mut self.0.vertices[start..] {
            vertex.position =
                (rotation * Vec3::from_array(vertex.position) + Vec3::new(x, 0., z)).to_array();
            vertex.normal = (rotation * Vec3::from_array(vertex.normal)).to_array();
        }
    }

    fn courtyard(&mut self, [x, z]: [f32; 2], [width, depth]: [f32; 2], roof: [f32; 3]) {
        self.surface([x, z], [width, depth], 0.44, COURT.map(|c| c * 1.19));
        self.hall(
            [x, z - depth * 0.37],
            [width * 0.91, 12.],
            0.6,
            7.,
            roof,
            false,
        );
        for side in [-1., 1.] {
            let edge = x + side * width * 0.40;
            self.block([edge, z], [6., depth * 0.57], 0.6, 4.8, BRICK);
            self.hip_roof([edge, z], [7.4, depth * 0.60], 5.4, 2.2, roof);
        }
        let gate_width = 8.;
        let wall_len = (width - gate_width) * 0.5;
        for end in [-1., 1.] {
            let wall_x = x + end * (wall_len + gate_width) * 0.5;
            self.block([wall_x, z + depth * 0.48], [wall_len, 2.5], 0.4, 3.4, BRICK);
        }
    }

    fn trees(&mut self, placements: impl IntoIterator<Item = [f32; 6]>) {
        let (tree, triangles) = crate::landscape_models::park_tree();
        for [x, y, z, radius, height, tone_offset] in placements {
            let origin = Vec3::new(x, y, z);
            let scale = Vec3::new(radius, height, radius);
            let turn = Quat::from_rotation_y(tone_offset * std::f32::consts::TAU);
            let base = self.0.vertices.len() as u32;
            self.0
                .vertices
                .extend(tree.iter().map(|&(position, normal, tone)| {
                    let color = if tone < 0. {
                        [0.12, 0.09, 0.053]
                    } else {
                        [0.11, 0.19, 0.08].map(|c| c * tone * (0.84 + 0.34 * tone_offset))
                    };
                    ModelVertex {
                        position: (origin + turn * (Vec3::from_array(position) * scale)).to_array(),
                        normal: (turn * (Vec3::from_array(normal) / scale).normalize()).to_array(),
                        color: [color[0], color[1], color[2], 1.],
                    }
                }));
            self.0
                .indices
                .extend(triangles.iter().map(|&i| base + u32::from(i)));
        }
    }
}

fn rectangle([x, z]: [f32; 2], [w, d]: [f32; 2], y: f32, lift: f32) -> [Point; 4] {
    [
        [x - w * 0.5, y + lift, z - d * 0.5],
        [x + w * 0.5, y + lift, z - d * 0.5],
        [x + w * 0.5, y + lift, z + d * 0.5],
        [x - w * 0.5, y + lift, z + d * 0.5],
    ]
}

pub(crate) fn forbidden_city() -> ModelMesh {
    let mut mesh = Architecture(ModelMesh::default());
    let (half_w, half_d, moat) = (376.5, 480.5, 52.);
    let width = 2. * half_w;
    let depth = 2. * half_d;
    mesh.surface([0., 0.], [width, depth], 0.26, COURT);
    for side in [-1., 1.] {
        mesh.surface(
            [0., side * (half_d + moat * 0.5)],
            [width + 2. * moat, moat],
            0.18,
            WATER,
        );
        mesh.surface(
            [side * (half_w + moat * 0.5), 0.],
            [moat, depth],
            0.18,
            WATER,
        );
        mesh.surface([0., side * (half_d + moat * 0.5)], [16., moat], 1., STONE);
        mesh.surface([side * (half_w + moat * 0.5), 51.], [moat, 12.], 1., STONE);

        // Leave gate openings in the perimeter. Meridian Gate's wings sit inside the wall.
        let north_south_gate = if side > 0. { 62. } else { 40. };
        for end in [-1., 1.] {
            let span = half_w - north_south_gate * 0.5;
            let center = end * (half_w - span * 0.5);
            mesh.block([center, side * half_d], [span, 8.], 0., 9.8, BRICK);
            mesh.block([center, side * half_d], [span, 8.3], 9.8, 0.6, WALL_COPING);
            mesh.block([end * half_w, side * half_d], [18., 18.], 0., 9.8, BRICK);
            mesh.hall(
                [end * half_w, side * half_d],
                [21., 20.],
                9.8,
                8.,
                GOLD_TILE,
                true,
            );
        }
        let side_gate_z = 51.;
        let open_half = 18.;
        for [start, end] in [
            [-half_d, side_gate_z - open_half],
            [side_gate_z + open_half, half_d],
        ] {
            let center = [side * half_w, (start + end) * 0.5];
            mesh.block(center, [8., end - start], 0., 9.8, BRICK);
            mesh.block(center, [8.3, end - start], 9.8, 0.6, WALL_COPING);
        }
        mesh.gate([side * half_w, side_gate_z], 36., 12., true);
        mesh.block([side * 34.5, 451.], [13., 57.], 0., 10., BRICK);
        mesh.hall([side * 34.5, 445.], [16., 42.], 10., 8., GOLD_TILE, true);
    }
    mesh.gate([0., 478.], 62., 17., false);
    mesh.gate([0., -477.], 40., 15., false);

    // The ceremonial axis preserves the order and relative scale of the principal halls.
    for [z, w, d] in [
        [362., 188., 126.],
        [185., 211., 169.],
        [-154., 83., 164.],
        [-358., 100., 88.],
    ] {
        mesh.surface([0., z], [w, d], 0.42, STONE);
    }
    mesh.surface([0., 0.], [12., 940.], 0.55, STONE);
    mesh.surface([0., 363.], [188., 13.], 0.68, WATER);
    for x in [-34., -17., 0., 17., 34.] {
        mesh.block([x, 363.], [8., 19.], 0.60, 1.2, STONE);
    }
    mesh.hall([0., 293.], [58., 27.], 1., 16., GOLD_TILE, true);
    // The three-tier marble platform widens at each end of the central terrace.
    for [inset, base] in [[0., 0.6], [4., 3.1], [8., 5.6]] {
        for [z, w, d] in [[121., 120., 62.], [71., 89., 38.], [24., 117., 56.]] {
            mesh.block([0., z], [w - inset, d], base, 2.5, STONE);
        }
    }
    for (z, w, d, y, h, double_eaves) in [
        (125., 64., 37., 8.1, 28., true),
        (69., 25., 23., 8.1, 14., false),
        (24., 50., 31., 8.1, 20., true),
        (-107., 48., 28., 1.6, 21., true),
        (-157., 23., 22., 1.6, 14., false),
        (-199., 47., 23., 1.6, 16., true),
    ] {
        mesh.hall([0., z], [w, d], y, h, GOLD_TILE, double_eaves);
    }

    // Enclosed side courts use smaller halls with grey service roofs and glazed formal roofs.
    for side in [-1., 1.] {
        for [x, z, depth] in [[101., 358., 103.], [109., 195., 150.], [117., 73., 72.]] {
            mesh.block([side * x, z], [7., depth], 0.4, 6., BRICK);
            mesh.hip_roof([side * x, z], [9., depth + 2.], 6.4, 2.4, GOLD_TILE);
        }
        for (x, z, w, d, gold) in [
            (144., 325., 50., 71., false),
            (206., 331., 56., 77., false),
            (282., 315., 66., 81., false),
            (273., 222., 70., 68., false),
            (163., 205., 62., 112., false),
            (227., 96., 68., 110., true),
            (227., 14., 68., 47., true),
            (150., 23., 52., 61., false),
            (81., -113., 37., 54., true),
            (127., -113., 37., 56., true),
            (81., -182., 37., 56., true),
            (127., -185., 37., 59., true),
            (81., -251., 37., 58., true),
            (127., -256., 37., 58., true),
            (174., -90., 46., 57., false),
            (176., -160., 45., 61., true),
            (181., -233., 43., 63., true),
            (174., -310., 45., 54., true),
            (248., -123., 65., 71., true),
            (252., -206., 64., 68., true),
            (254., -286., 59., 67., true),
            (270., -368., 61., 70., false),
        ] {
            mesh.courtyard(
                [x * side, z],
                [w, d],
                if gold { GOLD_TILE } else { GRAY_TILE },
            );
        }
        mesh.surface([side * 47., -366.], [68., 93.], 0.62, GARDEN);
        mesh.surface([side * 47., -367.], [68., 6.], 0.74, STONE);
        mesh.surface([side * 47., -366.], [6., 93.], 0.75, STONE);
        mesh.hall([side * 55., -351.], [16., 15.], 0.8, 8., GOLD_TILE, true);
        mesh.trees(
            [
                [28., -328., 5.7, 11.],
                [67., -334., 5.4, 12.],
                [34., -351., 4.8, 9.],
                [68., -382., 6.1, 14.],
                [29., -389., 5.1, 12.],
                [57., -402., 5.4, 10.],
            ]
            .map(|[x, z, r, h]| [x * side, 0.63, z, r, h, (x / 72.) % 1.]),
        );
    }
    mesh.hall([0., -392.], [27., 20.], 0.7, 13., GOLD_TILE, true);
    jingshan(&mut mesh);
    mesh.0
}

fn jingshan(mesh: &mut Architecture) {
    // The historic garden lies just across the moat from the north gate.
    let depth_center = -799.;
    let hill = |x: f32, z: f32| {
        let east_west = x / 225.;
        let north_south = (z - depth_center) / 117.;
        45.7 * (1. - east_west * east_west - north_south * north_south)
            .max(0.)
            .powf(1.25)
    };
    let ground = |x, z| [x, 0.47 + hill(x, z), z];
    mesh.surface([0., -789.], [582., 395.], 0.43, GARDEN);
    mesh.surface([0., -610.], [20., 156.], 0.54, STONE);
    for x in [-289., 289.] {
        mesh.block([x, -789.], [3.4, 395.], 0.43, 3.1, BRICK);
    }
    mesh.block([0., -985.], [582., 3.4], 0.43, 3.1, BRICK);
    for x in [-151., 151.] {
        mesh.block([x, -592.], [278., 3.4], 0.43, 3.1, BRICK);
    }
    for column in -12..12 {
        for row in -6..6 {
            let x = column as f32 * 20.;
            let z = depth_center + row as f32 * 20.;
            let a = ground(x, z);
            let b = ground(x, z + 20.);
            let c = ground(x + 20., z + 20.);
            let d = ground(x + 20., z);
            let green = (0.71 + (a[1] + c[1]) * 0.003).min(0.95);
            let color = GARDEN.map(|value| value * green);
            mesh.face(&[a, b, c], color);
            mesh.face(&[a, c, d], color);
        }
    }
    // Five Qing pavilions span the crest, with the central one highest on the axis.
    for x in [-170_f32, -83., 0., 83., 170.] {
        let width = if x == 0. { 21. } else { 12. };
        let y = hill(x, depth_center);
        mesh.block([x, depth_center], [width + 6.; 2], y - 2., 4., STONE);
        mesh.hall(
            [x, depth_center],
            [width; 2],
            y + 2.,
            9.,
            if x == 0. { GOLD_TILE } else { GRAY_TILE },
            true,
        );
    }
    mesh.hall([0., -619.], [34., 17.], 0.9, 14., GRAY_TILE, true);
    mesh.courtyard([0., -946.], [123., 77.], GOLD_TILE);
    mesh.trees((-8_i32..=8).flat_map(|column| {
        (-3_i32..=3).filter_map(move |row| {
            let shift = (column * 31 + row * 13).rem_euclid(17) as f32;
            let x = column as f32 * 26. + shift - 8.;
            let z = depth_center + row as f32 * 27. + shift * 0.65;
            (row != 0 && hill(x, z) > 3.).then(|| {
                [
                    x,
                    hill(x, z) + 0.22,
                    z,
                    6.2 + shift * 0.21,
                    11. + shift * 0.34,
                    shift / 17.,
                ]
            })
        })
    }));
}

// Ring profiles in local metres. Each monument is one vertex-colour mesh.
const LIMESTONE: Point = [0.70, 0.60, 0.46];
const LEAD: Point = [0.24, 0.27, 0.29];
const PLASTER: Point = [0.80, 0.75, 0.64];

impl Architecture {
    fn taper(&mut self, from: Point, to: Point, radii: [f32; 2], sides: usize, color: Point) {
        let point = |center: Point, radius: f32, i: usize| {
            let (sin, cos) = (std::f32::consts::TAU * i as f32 / sides as f32).sin_cos();
            [center[0] + radius * cos, center[1], center[2] + radius * sin]
        };
        for i in 0..sides {
            let a = point(from, radii[0], i);
            let b = point(from, radii[0], i + 1);
            let c = point(to, radii[1], i);
            if radii[1] == 0. {
                self.face(&[a, c, b], color);
            } else {
                self.face(&[a, c, point(to, radii[1], i + 1), b], color);
            }
        }
    }

    fn profile(&mut self, [x, z]: [f32; 2], rings: &[[f32; 2]], sides: usize, color: Point) {
        for pair in rings.windows(2) {
            let [[base, r], [top, s]] = [pair[0], pair[1]];
            self.taper([x, base, z], [x, top, z], [r, s], sides, color);
        }
        let &[top, radius] = rings.last().unwrap();
        if radius > 0. {
            let cap: Vec<_> = (0..sides)
                .rev()
                .map(|i| {
                    let (sin, cos) = (std::f32::consts::TAU * i as f32 / sides as f32).sin_cos();
                    [x + radius * cos, top, z + radius * sin]
                })
                .collect();
            self.face(&cap, color);
        }
    }

    fn dome(&mut self, center: [f32; 2], y: f32, r: f32, h: f32, sides: usize, color: Point) {
        self.profile(
            center,
            &[[y, r], [y + h * 0.38, r * 0.92], [y + h * 0.72, r * 0.68], [y + h * 0.94, r * 0.34], [y + h, 0.]],
            sides,
            color,
        );
    }

    fn pitched_roof(&mut self, center: [f32; 2], size: [f32; 2], y: f32, h: f32, color: Point) {
        let eave = rectangle(center, size, y, 0.);
        let ridge_size = if size[0] > size[1] { [size[0] * 0.84, 0.24] } else { [0.24, size[1] * 0.84] };
        let ridge = rectangle(center, ridge_size, y + h, 0.);
        self.band(eave, ridge, color);
        self.face(&[ridge[0], ridge[3], ridge[2], ridge[1]], color);
    }

    fn minaret(&mut self, center: [f32; 2], h: f32, r: f32, color: Point) {
        self.profile(
            center,
            &[
                [0., r * 1.45],
                [h * 0.16, r * 1.4],
                [h * 0.22, r],
                [h * 0.65, r * 0.80],
                [h * 0.67, r * 1.3],
                [h * 0.69, r * 1.3],
                [h * 0.69, r * 0.72],
                [h * 0.82, r * 0.67],
            ],
            8,
            color,
        );
        self.profile(center, &[[h * 0.82, r * 0.85], [h, 0.]], 8, LEAD);
    }
}

pub(crate) fn statue_of_liberty() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // The figure faces local +Z. The raised right arm is on its left in a frontal view.
    let copper = [0.24, 0.29, 0.21];
    m.block([0., 0.], [30., 30.], 0., 7., STONE);
    m.band(rectangle([0., 0.], [26., 26.], 7., 0.), rectangle([0., 0.], [19., 19.], 37., 0.), LIMESTONE);
    m.block([0., 0.], [22., 22.], 37., 3., LIMESTONE);
    m.block([0., 0.], [18., 18.], 40., 6.94, STONE);
    m.taper([0., 46.94, 0.], [0.8, 65., 0.], [7.1, 4.4], 9, copper);
    m.taper([0.8, 65., 0.], [0., 72.8, 0.], [4.4, 5.2], 9, copper);
    m.profile([0., 0.], &[[72.8, 2.2], [74.6, 2.4], [76., 3.35], [80.8, 2.7], [81.5, 1.8]], 9, copper);
    for i in 0..7 {
        let (s, c) = (std::f32::consts::TAU * i as f32 / 7.).sin_cos();
        m.taper([2.6 * c, 79.4, 2.6 * s], [6.1 * c, 82.6, 6.1 * s], [0.70, 0.], 4, copper);
    }
    m.taper([-3.7, 71., 0.], [-7.5, 79., 0.6], [2.6, 1.8], 6, copper);
    m.taper([-7.5, 79., 0.6], [-7.6, 86.5, 1.], [1.8, 1.1], 6, copper);
    m.profile([-7.6, 1.], &[[85., 0.9], [87.8, 1.2], [88.6, 2.3], [89.1, 2.3]], 8, copper);
    m.taper([-7.6, 89.1, 1.], [-7.2, 92.99, 1.], [1.52, 0.], 7, [0.38, 0.27, 0.16]);
    m.taper([3., 64., 1.], [5.6, 69.5, 2.6], [2.3, 2.3], 6, copper);
    m.block([5., 2.4], [2.2, 3.1], 65.5, 7.2, [0.19, 0.23, 0.18]);
    m.0
}

pub(crate) fn ivan_bell_tower() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.profile(
        [0.; 2],
        &[
            [0., 7.5],
            [2., 7.5],
            [2., 7.1],
            [28., 6.8],
            [30., 7.25],
            [31., 7.25],
            [31., 5.6],
            [47., 5.5],
            [48., 6.0],
            [50., 6.0],
            [50., 4.65],
            [59., 4.55],
            [60., 4.9],
            [61., 4.9],
            [61., 4.2],
            [68., 4.1],
        ],
        8,
        PLASTER,
    );
    // Dark belfry openings are flush with the octagon faces.
    for i in 0..8 {
        let angle = std::f32::consts::TAU * (i as f32 + 0.5) / 8.;
        let (sin, cos) = angle.sin_cos();
        for [base, top, r] in [[20., 27.8, 6.43], [40., 46.8, 5.18], [53., 58.8, 4.32]] {
            let point = |side: f32, y| [r * cos - side * sin, y, r * sin + side * cos];
            m.face(
                &[
                    point(-0.95, base),
                    point(-0.95, top - 1.),
                    point(0., top),
                    point(0.95, top - 1.),
                    point(0.95, base),
                ],
                COURT,
            );
        }
    }
    m.profile([0.; 2], &[[68., 3.9], [70.4, 5.0], [72.5, 4.6], [76., 1.3], [77., 0.45]], 12, GOLD_TILE);
    m.block([0.; 2], [0.32, 0.32], 77., 4., GOLD_TILE);
    m.block([0.; 2], [2.4, 0.32], 79.6, 0.34, GOLD_TILE);
    m.0
}

pub(crate) fn winter_palace_south_front() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let ochre = [0.54, 0.32, 0.21];
    // Square-facing wing, with the three carriage passages open to the court.
    for side in [-1., 1.] {
        m.block([side * 61., 0.], [92., 36.], 0., 19.6, ochre);
        m.block([side * 89., 3.], [32., 36.], 0., 22., ochre);
        m.block([side * 89., 3.], [33., 36.4], 22., 1.5, LIMESTONE);
        for bay in 2..=10 {
            m.block([side * bay as f32 * 8., 18.], [1.3, 0.9], 5., 14., LIMESTONE);
        }
    }
    for x in [-14., -4.8, 4.8, 14.] {
        m.block([x, 1.], [3.6, 38.], 0., 7.4, LIMESTONE);
    }
    m.block([0., 1.], [32., 38.], 7.4, 15., ochre);
    for x in [-12., -6., 6., 12.] {
        m.block([x, 20.], [1.3, 1.0], 7.4, 14., LIMESTONE);
    }
    m.block([0., 0.], [215., 36.8], 19.6, 1.1, LIMESTONE);
    m.block([0., 0.], [214., 36.], 20.7, 1.8, LEAD);
    m.block([0., 1.], [33., 39.], 22.4, 2.1, LIMESTONE);
    m.0
}

pub(crate) fn hagia_sophia() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let brick = [0.62, 0.40, 0.31];
    m.block([0.; 2], [75., 69.], 0., 16., brick);
    m.block([0.; 2], [46., 46.], 16., 16., brick);
    for x in [-21., 21.] {
        m.dome([x, 0.], 23., 16.5, 15., 12, LEAD);
        for z in [-19., 19.] {
            m.block([x, z], [8., 10.], 16., 20., brick);
        }
    }
    m.profile([0.; 2], &[[32., 18.5], [40., 17.]], 16, brick);
    m.dome([0.; 2], 40., 17., 15.6, 16, LEAD);
    // Metre offsets from the dome, in its longitudinal frame.
    for [x, z, r] in [[-52., -39., 2.6], [-53., 33., 2.65], [53., -39., 2.3], [44., 33., 2.9]] {
        m.minaret([x, z], 64., r, if x > 0. && z > 0. { brick } else { LIMESTONE });
    }
    m.0
}

pub(crate) fn longhua_pagoda() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for storey in 0..7 {
        let y = storey as f32 * 5.;
        let r = 9.1 - storey as f32 * 0.77;
        m.profile([0.; 2], &[[y, r * 0.75], [y + 2.9, r * 0.75]], 8, LIMESTONE);
        m.profile([0.; 2], &[[y + 2.9, r], [y + 3.25, r], [y + 4., r * 0.78], [y + 5., r * 0.60]], 8, GRAY_TILE);
    }
    m.profile([0.; 2], &[[35., 1.5], [36.3, 0.55], [38., 0.7], [40.4, 0.]], 8, BRICK);
    m.0
}

pub(crate) fn fujimi_yagura() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for (y, w, d, h) in [(0., 16.4, 15.6, 4.9), (4.9, 12.6, 11.8, 4.7), (9.6, 9.6, 9., 6.4)] {
        m.block([0.; 2], [w * 0.82, d * 0.82], y, h * 0.57, PLASTER);
        m.hip_roof([0.; 2], [w, d], y + h * 0.57, h * 0.43, GRAY_TILE);
    }
    m.0
}

pub(crate) fn victoria_terminus() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let ashlar = [0.55, 0.43, 0.28];
    // The original headhouse faces west, with two projecting return wings.
    m.block([0., -4.], [104., 23.], 0., 17., ashlar);
    m.pitched_roof([0., -4.], [104., 23.], 17., 6., [0.37, 0.20, 0.14]);
    for x in [-42., 42.] {
        m.block([x, 5.], [18., 60.], 0., 17., ashlar);
        m.pitched_roof([x, 5.], [18., 60.], 17., 6., [0.37, 0.20, 0.14]);
        for ax in [x - 6., x + 6.] {
            m.profile([ax, 31.], &[[0., 3.3], [21., 3.3], [22., 3.6], [30., 0.]], 8, LIMESTONE);
        }
    }
    m.block([0., -5.], [26., 26.], 17., 7., ashlar);
    m.profile([0., -5.], &[[24., 12.6], [32., 12.6], [33., 13.2], [40., 9.5], [48., 2.0]], 8, LIMESTONE);
    m.profile([0., -5.], &[[48., 2.0], [50., 1.4], [56., 0.]], 8, STONE);
    m.0
}

pub(crate) fn muhammad_ali_mosque() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let hall = [25., 0.];
    m.block(hall, [51., 51.], 0., 17., LIMESTONE);
    for z in [-23.5, 23.5] {
        m.block([-26., z], [52., 4.], 0., 9., LIMESTONE);
    }
    m.block([-50., 0.], [4., 43.], 0., 9., LIMESTONE);
    for [dx, dz] in [[-12., 0.], [12., 0.], [0., -12.], [0., 12.]] {
        m.dome([hall[0] + dx, dz], 17., 10.8, 11.5, 12, LEAD);
    }
    m.profile(hall, &[[17., 12.2], [30., 11.7]], 16, LIMESTONE);
    m.dome(hall, 30., 11.7, 15., 16, LEAD);
    for z in [-24., 24.] {
        m.minaret([0., z], 84., 2.4, LIMESTONE);
    }
    m.0
}

pub(crate) fn candelaria_church() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block([0., 0.], [64., 23.], 0., 13., PLASTER);
    m.block([-12., 0.], [18., 40.], 0., 14., PLASTER);
    m.pitched_roof([0., 0.], [64., 23.], 13., 6., [0.37, 0.20, 0.12]);
    m.profile([-12., 0.], &[[14., 10.], [26., 10.], [27., 10.5]], 12, LIMESTONE);
    m.dome([-12., 0.], 27., 10.5, 16., 12, [0.32, 0.36, 0.32]);
    m.profile([-12., 0.], &[[43., 1.7], [46., 1.4], [49., 0.]], 8, STONE);
    for z in [-12.8, 12.8] {
        m.block([27., z], [12., 9.], 0., 21., LIMESTONE);
        m.block([27., z], [9., 7.5], 21., 6., PLASTER);
        m.profile([27., z], &[[27., 4.7], [29., 4.2], [31., 2.8], [35., 0.]], 8, LEAD);
    }
    m.0
}

const MARBLE: Point = [0.83, 0.81, 0.73];
const SANDSTONE: Point = [0.62, 0.46, 0.28];
const TILE_BLUE: Point = [0.055, 0.14, 0.33];
const COPPER: Point = [0.19, 0.32, 0.27];
const OCHRE: Point = [0.70, 0.49, 0.22];
const ORIGIN: [f32; 2] = [0.; 2];

impl Architecture {
    // Arch in the X/Y plane. Both faces, piers and the curved soffit leave a true opening.
    fn arch(&mut self, [x, z]: [f32; 2], base: f32, size: Point, opening: f32, stone: Point) {
        let [width, height, depth] = size;
        let r = opening * 0.5;
        let spring = base + height - r - (height * 0.12);
        let pier = (width - opening) * 0.5;
        for sign in [-1., 1.] {
            self.block([x + sign * (r + pier * 0.5), z], [pier, depth], base, height, stone);
        }
        let edge = |i: usize| {
            let (s, c) = (std::f32::consts::PI * i as f32 / 10.).sin_cos();
            [x - r * c, spring + r * s]
        };
        let front = z + depth / 2.;
        let back = z - depth / 2.;
        let top = base + height;
        for i in 0..10 {
            let ([a, u], [b, v]) = (edge(i), edge(i + 1));
            self.face(&[[a, u, front], [b, v, front], [b, top, front], [a, top, front]], stone);
            self.face(&[[b, v, back], [a, u, back], [a, top, back], [b, top, back]], stone);
            self.face(&[[a, u, back], [b, v, back], [b, v, front], [a, u, front]], stone);
        }
        self.surface([x, z], [opening, depth], top, stone);
    }

    fn column(&mut self, at: [f32; 2], y: f32, h: f32, r: f32, stone: Point) {
        self.profile(
            at,
            &[
                [y, r * 1.20],
                [y + h * 0.08, r * 1.20],
                [y + h * 0.10, r],
                [y + h * 0.86, r * 0.83],
                [y + h * 0.94, r * 1.25],
                [y + h, r * 1.25],
            ],
            10,
            stone,
        );
    }

    fn onion(&mut self, at: [f32; 2], y: f32, r: f32, h: f32, color: Point) {
        self.profile(
            at,
            &[
                [y, r * 0.74],
                [y + h * 0.18, r],
                [y + h * 0.40, r * 0.94],
                [y + h * 0.63, r * 0.67],
                [y + h * 0.83, r * 0.27],
                [y + h, 0.],
            ],
            20,
            color,
        );
    }

    fn turn(&mut self, start: usize, yaw: f32, x: f32, z: f32) {
        let q = Quat::from_rotation_y(yaw);
        for v in &mut self.0.vertices[start..] {
            v.position = (q * Vec3::from_array(v.position) + Vec3::new(x, 0., z)).to_array();
            v.normal = (q * Vec3::from_array(v.normal)).to_array();
        }
    }

    fn spire(&mut self, at: [f32; 2], y: f32, r: f32, h: f32, stone: Point) {
        self.profile(
            at,
            &[[y, r], [y + h * 0.10, r], [y + h * 0.13, r * 0.70], [y + h * 0.26, r * 0.63], [y + h, 0.]],
            8,
            stone,
        );
    }

    fn portico(&mut self, at: [f32; 2], w: f32, d: f32, y: f32, h: f32, bays: usize) {
        let [x, z] = at;
        if y > 0. {
            self.block(at, [w, d], 0., y, LIMESTONE);
        }
        for i in 0..bays {
            self.column(
                [x + w * 0.88 * (i as f32 / (bays - 1) as f32 - 0.5), z],
                y,
                h,
                w / (bays as f32 * 7.),
                LIMESTONE,
            );
        }
        self.block(at, [w, d], y + h, h * 0.12, LIMESTONE);
        let base = y + h * 1.12;
        for side in [-1., 1.] {
            let front = z + side * d * 0.5;
            let [a, b, c] =
                [[x - w * 0.5, base, front], [x + w * 0.5, base, front], [x, base + h * 0.36, front]];
            if side > 0. {
                self.face(&[a, b, c], LIMESTONE)
            } else {
                self.face(&[b, a, c], LIMESTONE)
            }
        }
        let ridge = [x, base + h * 0.36, z];
        for side in [-1., 1.] {
            let edge = x + side * w * 0.5;
            let surf = [
                [edge, base, z - d * 0.5],
                [ridge[0], ridge[1], z - d * 0.5],
                [ridge[0], ridge[1], z + d * 0.5],
                [edge, base, z + d * 0.5],
            ];
            if side > 0. {
                self.face(&surf, LEAD)
            } else {
                self.face(&[surf[3], surf[2], surf[1], surf[0]], LEAD)
            }
        }
    }

    fn facade(&mut self, [x, z]: [f32; 2], width: f32, height: f32, bays: usize, stone: Point) {
        let step = width / (bays as f32);
        for i in 0..bays {
            let cx = x - width / 2. + step * (i as f32 + 0.5);
            for level in [0.24, 0.63] {
                self.block([cx, z], [step * 0.42, 0.22], height * level, height * 0.19, COURT);
            }
            self.block([cx - step * 0.41, z], [step * 0.11, 0.46], 1., height * 0.92, stone);
        }
    }
}

pub(crate) fn shanhai_pass() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // Zhendong tower over the east-facing gate, with two adjoining wall walks.
    let start = m.0.vertices.len();
    m.arch(ORIGIN, 0., [30., 12., 21.], 6., STONE);
    m.turn(start, std::f32::consts::FRAC_PI_2, 0., 0.);
    for side in [-1., 1.] {
        m.block([0., side * 31.5], [13., 33.], 0., 10.2, STONE);
        for x in [-6., 6.] {
            m.block([x, side * 31.5], [1., 33.], 10.2, 1., STONE);
            for j in 0..11 {
                m.block([x, side * (16.5 + j as f32 * 3.)], [1., 1.5], 11.2, 0.9, STONE);
            }
        }
    }
    m.block(ORIGIN, [14., 28.], 12., 7.2, BRICK);
    m.hip_roof(ORIGIN, [18., 32.], 19.2, 2.7, GRAY_TILE);
    m.block(ORIGIN, [12., 24.], 20., 1.7, LACQUER);
    m.hip_roof(ORIGIN, [16., 29.], 21.7, 3.3, GRAY_TILE);
    m.0
}

pub(crate) fn hall_of_prayer() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for (y, r) in [(0., 45.), (2., 39.5), (4., 34.)] {
        m.profile(ORIGIN, &[[y, r], [y + 1.8, r], [y + 2., r - 0.3]], 48, MARBLE);
    }
    for (y, r, wall, h) in [(6., 16.2, 7.2, 4.6), (17.8, 13.4, 3.0, 4.3), (25.1, 10.6, 2.8, 9.5)] {
        m.profile(ORIGIN, &[[y, r * 0.75], [y + wall, r * 0.75]], 32, LACQUER);
        let e = y + wall;
        m.profile(
            ORIGIN,
            &[[e, r], [e + 0.5, r], [e + h * 0.32, r * 0.75], [e + h, r * 0.32]],
            32,
            TILE_BLUE,
        );
    }
    m.profile(ORIGIN, &[[37.4, 3.4], [37.6, 1.05], [38.2, 0.9], [39., 0.]], 16, GOLD_TILE);
    m.0
}

pub(crate) fn taj_mahal() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block(ORIGIN, [82.; 2], 0., 5., MARBLE);
    m.profile(ORIGIN, &[[5., 27.5], [29., 27.5]], 8, MARBLE);
    for i in 0..4 {
        let start = m.0.vertices.len();
        m.arch([0., 21.], 5., [21., 29., 6.], 13., MARBLE);
        m.turn(start, i as f32 * std::f32::consts::FRAC_PI_2, 0., 0.);
    }
    m.profile(ORIGIN, &[[29., 12.2], [42., 12.2]], 32, MARBLE);
    m.onion(ORIGIN, 42., 15.8, 26., MARBLE);
    m.spire(ORIGIN, 68., 1.5, 6., GOLD_TILE);
    for x in [-1., 1.] {
        for z in [-1., 1.] {
            let kiosk = [x * 15., z * 15.];
            m.profile(kiosk, &[[29., 3.4], [36., 3.4]], 8, MARBLE);
            m.onion(kiosk, 36., 4.1, 6., MARBLE);
            let at = [x * 37., z * 37.];
            m.profile(
                at,
                &[
                    [5., 2.8],
                    [18., 2.2],
                    [18., 2.8],
                    [19., 2.8],
                    [19., 2.1],
                    [31., 1.8],
                    [31., 2.4],
                    [32., 2.4],
                    [32., 1.65],
                    [41., 1.4],
                    [41.3, 2.5],
                    [44., 2.1],
                ],
                16,
                MARBLE,
            );
            m.onion(at, 44., 2.3, 3.8, MARBLE);
        }
    }
    m.0
}

pub(crate) fn angkor_wat() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for (width, depth, y) in [(192., 216., 0.), (132., 150., 4.), (74., 74., 10.)] {
        m.block(ORIGIN, [width, depth], y, if y == 4. { 6. } else { 4. }, SANDSTONE);
        for side in [-1., 1.] {
            for (at, size) in
                [([0., side * (depth / 2. - 3.)], [width, 6.]), ([side * (width / 2. - 3.), 0.], [6., depth])]
            {
                m.block(at, size, y + 4., 4., SANDSTONE);
                m.pitched_roof(at, size, y + 8., 3., STONE);
            }
        }
    }
    for (x, z, h) in [(0., 0., 51.), (-31., -31., 32.), (31., -31., 32.), (-31., 31., 32.), (31., 31., 32.)] {
        let at = [x, z];
        m.block(at, [16.; 2], 14., h * 0.28, SANDSTONE);
        for j in 0..7 {
            let t = j as f32 / 7.;
            let y = 14. + h * (0.28 + 0.72 * t);
            let r = 9. * (1. - t * 0.90);
            m.profile(at, &[[y, r * 0.91], [y + h * 0.034, r], [y + h * 0.102, r * 0.71]], 12, SANDSTONE);
        }
    }
    m.0
}

pub(crate) fn himeji_keep() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.band(rectangle(ORIGIN, [44., 38.], 0., 0.), rectangle(ORIGIN, [32., 28.], 12., 0.), STONE);
    for j in 0..5 {
        let t = j as f32;
        let y = 12. + t * 6.2;
        let size = [36. - 4.7 * t, 32. - 4.2 * t];
        m.block(ORIGIN, [size[0] * 0.84, size[1] * 0.81], y, 4.3, PLASTER);
        m.hip_roof(ORIGIN, size, y + 4.3, if j == 4 { 5.5 } else { 3.5 }, GRAY_TILE);
        if j < 3 {
            m.pitched_roof([0., size[1] * 0.31], [size[0] * 0.33, 7.], y + 4., 3.8, GRAY_TILE);
        }
    }
    m.0
}

pub(crate) fn kiyomizu_dera() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let wood = [0.29, 0.17, 0.095];
    for x in [-25., -15., -5., 5., 15., 25.] {
        for z in [1., 9., 17., 24.] {
            m.block([x, z], [1.6; 2], 0., 12.8, wood);
        }
        for y in [4., 9.] {
            m.block([x, 12.5], [1., 25.], y, 1.1, wood);
        }
    }
    for z in [1., 9., 17., 24.] {
        for y in [4., 9.] {
            m.block([0., z], [52., 1.], y, 1.1, wood);
        }
    }
    m.block([0., -10.], [48., 28.], 0., 13., STONE);
    m.block([0., 12.], [55., 27.], 12.6, 1.1, wood);
    m.block([0., -8.], [44., 26.], 13., 10., wood);
    m.hip_roof([0., -6.], [64., 42.], 23., 13., [0.20, 0.15, 0.11]);
    m.0
}

pub(crate) fn blue_mosque() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let hall = [0., 24.];
    m.block(hall, [68., 64.], 0., 15., LIMESTONE);
    for [dx, dz] in [[0., -17.], [17., 0.], [0., 17.], [-17., 0.]] {
        m.dome([dx, hall[1] + dz], 15., 16., 17., 16, LEAD);
    }
    m.profile(hall, &[[16., 16.], [31., 14.]], 24, LIMESTONE);
    m.dome(hall, 31., 14., 12., 24, LEAD);
    for x in [-32., 32.] {
        m.block([x, -38.], [5., 62.], 0., 7., LIMESTONE);
    }
    m.block([0., -66.], [64., 5.], 0., 7., LIMESTONE);
    for x in [-41., 41.] {
        for z in [-65., -9., 56.] {
            m.minaret([x, z], if z < -10. { 56. } else { 66. }, 2.4, LIMESTONE);
        }
    }
    m.0
}

pub(crate) fn dome_of_the_rock() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.profile(ORIGIN, &[[0., 28.], [10., 28.], [11., 28.2]], 8, [0.21, 0.37, 0.42]);
    m.profile(ORIGIN, &[[11., 12.], [20., 12.]], 32, [0.40, 0.47, 0.47]);
    // The late Ottoman dome was lead covered.
    m.dome(ORIGIN, 20., 11., 13., 32, LEAD);
    m.spire(ORIGIN, 33., 0.65, 3., GOLD_TILE);
    m.0
}

pub(crate) fn chakri_hall() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block(ORIGIN, [90., 26.], 0., 17., PLASTER);
    m.facade([0., 13.], 86., 17., 17, LIMESTONE);
    for x in [-30., 0., 30.] {
        m.block([x, 0.], [24., 34.], 0., 19., PLASTER);
        for (y, w, d) in [(19., 28., 40.), (23., 23., 32.), (26., 16., 23.)] {
            m.hip_roof([x, 0.], [w, d], y, 5., [0.33, 0.16, 0.08]);
        }
        m.spire([x, 0.], 30., 4.6, if x == 0. { 18. } else { 13. }, GOLD_TILE);
    }
    m.0
}

pub(crate) fn colosseum() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let stone = [0.65, 0.54, 0.40];
    // Concentric open arcades. The high outer wall survives along the northern side.
    for i in 0..80 {
        let ang = |j: usize| std::f32::consts::TAU * j as f32 / 80.;
        let (s, c) = ang(i).sin_cos();
        let (t, k) = ang(i + 1).sin_cos();
        for (rx, rz, levels) in [
            (92.8, 76.8, if (s + t) * 0.5 < -0.20 { 4 } else { 0 }),
            (85., 69., if (s + t) * 0.5 < -0.12 { 3 } else { 2 }),
        ] {
            let (dx, dz) = (rx * (k - c), rz * (t - s));
            let width = dx.hypot(dz);
            let start = m.0.vertices.len();
            for level in 0..levels {
                let base = level as f32 * 12.;
                if level == 3 {
                    m.block(ORIGIN, [width, 2.4], base, 12., stone);
                    m.block([0., -1.3], [width * 0.23, 0.4], base + 4., 4.2, COURT);
                } else {
                    m.arch(ORIGIN, base, [width, 11., 2.8], width * 0.62, stone);
                    m.block(ORIGIN, [width, 3.2], base + 11., 1., LIMESTONE);
                }
            }
            m.turn(start, -dz.atan2(dx), rx * (k + c) * 0.5, rz * (s + t) * 0.5);
        }
        for band in 0..7 {
            let f = band as f32;
            let (rx, rz, y) = (44. + f * 5.7, 27. + f * 5.9, 1. + f * 2.6);
            let (bx, bz) = (rx + 5.7, rz + 5.9);
            let a = [rx * c, y, rz * s];
            let b = [rx * k, y, rz * t];
            let u = [bx * c, y, bz * s];
            let v = [bx * k, y, bz * t];
            m.face(&[a, b, v, u], stone);
            m.face(&[u, v, [v[0], y + 2.6, v[2]], [u[0], y + 2.6, u[2]]], STONE);
        }
    }
    m.0
}

pub(crate) fn st_peters() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let drum = [-33., 0.];
    m.block([6., 0.], [182., 54.], 0., 33., LIMESTONE);
    m.block(drum, [47., 131.], 0., 36., LIMESTONE);
    for p in [[-79., 0.], [-33., -57.], [-33., 57.]] {
        m.profile(p, &[[0., 17.], [32., 17.]], 24, LIMESTONE);
        m.dome(p, 32., 16., 9., 20, LEAD);
    }
    m.pitched_roof([24., 0.], [142., 48.], 33., 11., LEAD);
    m.block([91., 0.], [25., 114.], 0., 43., LIMESTONE);
    m.block([104., 0.], [6., 106.], 0., 6., LIMESTONE);
    for z in (-5..=5).map(|i| i as f32 * 9.) {
        m.column([104., z], 6., 31., 1.7, LIMESTONE);
    }
    m.profile(drum, &[[36., 25.], [57., 24.], [69., 23.]], 32, LIMESTONE);
    for i in 0..16 {
        let (s, c) = (std::f32::consts::TAU * i as f32 / 16.).sin_cos();
        m.column([drum[0] + 23.5 * c, 23.5 * s], 54., 15., 1.4, LIMESTONE);
    }
    m.dome(drum, 69., 23.4, 46., 40, LEAD);
    m.profile(drum, &[[115., 4.], [124., 3.8], [130., 2.], [136.5, 0.]], 16, LIMESTONE);
    m.0
}

pub(crate) fn parthenon() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for i in 0..3 {
        let f = i as f32;
        m.block(ORIGIN, [70. - 1.4 * f, 32. - 1.4 * f], 0.45 * f, 0.45, MARBLE);
    }
    for i in 0..17 {
        let x = -31.4 + i as f32 * 3.92;
        for z in [-13.1, 13.1] {
            // The central breach and missing colonnade predate 1900.
            if !(z > 0. && (6..11).contains(&i)) {
                m.column([x, z], 1.35, 10.3, 0.94, MARBLE);
            }
        }
    }
    for x in [-31.4, 31.4] {
        for j in 1..7 {
            m.column([x, -13.1 + j as f32 * 3.74], 1.35, 10.3, 0.94, MARBLE);
        }
        m.block([x, 0.], [2.5, 28.], 11.65, 2.5, MARBLE);
    }
    for z in [-13.1, 13.1] {
        for x in [-23., 23.] {
            m.block([x, z], [18., 2.5], 11.65, 2.5, MARBLE);
        }
    }
    m.block([-18., -4.], [19., 2.], 1.35, 9., LIMESTONE);
    m.0
}

pub(crate) fn arc_de_triomphe() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // Four feet and perpendicular vaulted passages.
    for side in [-1., 1.] {
        let start = m.0.vertices.len();
        m.arch(ORIGIN, 0., [22., 24., 11.], 8., LIMESTONE);
        m.turn(start, std::f32::consts::FRAC_PI_2, side * 15., 0.);
    }
    m.arch(ORIGIN, 24., [41., 17., 22.], 18., LIMESTONE);
    m.block(ORIGIN, [44., 24.], 41., 2., MARBLE);
    m.block(ORIGIN, [42., 22.], 43., 6., LIMESTONE);
    m.block(ORIGIN, [43., 23.], 49., 1., MARBLE);
    for x in [-15., 15.] {
        for z in [-1., 1.] {
            m.block([x, z * 10.7], [7.3, 1.4], 4., 11., STONE);
            m.dome([x, z * 10.15], 14., 1.8, 3.8, 8, LIMESTONE);
        }
    }
    m.0
}

impl Architecture {
    fn roundel(&mut self, [x, y, z]: Point, r: f32, tone: Point) {
        let pts: Vec<_> = (0..20)
            .map(|i| {
                let (s, c) = (std::f32::consts::TAU * i as f32 / 20.).sin_cos();
                [x + c * r, y + s * r, z]
            })
            .collect();
        self.face(&pts, tone);
    }
}

pub(crate) fn notre_dame() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block([-2., 0.], [115., 28.], 0., 24., LIMESTONE);
    m.pitched_roof([2., 0.], [115., 23.], 24., 18., LEAD);
    m.block([7., 0.], [20., 49.], 0., 26., LIMESTONE);
    m.pitched_roof([7., 0.], [19., 49.], 26., 15., LEAD);
    m.profile([48., 0.], &[[0., 16.], [24., 16.]], 16, LIMESTONE);
    m.dome([48., 0.], 24., 16., 12., 16, LEAD);
    for side in [-1., 1.] {
        let z = side * 13.;
        m.block([-53., z], [19., 14.], 0., 45., LIMESTONE);
        for dz in [-4.5, 4.5] {
            m.arch([-53., z + dz], 45., [18., 22., 3.], 8., LIMESTONE);
        }
        m.block([-53., z], [19., 14.], 67., 2., LIMESTONE);
        for x in [-32., -18., -4., 16., 30., 44.] {
            m.block([x, side * 21.], [2.5, 3.], 0., 14., LIMESTONE);
            m.taper([x, 12., side * 21.], [x, 24., side * 12.], [1.5, 1.1], 6, LIMESTONE);
        }
    }
    m.block([-55., 0.], [16., 27.], 0., 39., LIMESTONE);
    let start = m.0.vertices.len();
    m.roundel([0., 28., 0.], 4.5, LEAD);
    m.turn(start, -std::f32::consts::FRAC_PI_2, -63.1, 0.);
    m.spire([7., 0.], 39., 4.9, 57., LEAD);
    m.0
}

pub(crate) fn brandenburg_gate() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for i in 0..6 {
        for z in [-5.4, 5.4] {
            m.column([-14. + i as f32 * 5.6, z], 0., 14., 1.15, LIMESTONE);
        }
    }
    m.block(ORIGIN, [33., 14.], 14., 3., LIMESTONE);
    m.block(ORIGIN, [28., 12.5], 17., 3.1, LIMESTONE);
    for x in [-24.5, 24.5] {
        m.block([x, 0.], [16., 13.], 0., 7., LIMESTONE);
        m.portico([x, 6.8], 17., 4., 0., 6.5, 4);
    }
    for x in [-3., -1., 1., 3.] {
        for z in [-1., 1.] {
            m.block([x, z], [0.52, 0.60], 20.1, 1.55, COPPER);
        }
        m.block([x, 0.], [1.25, 3.2], 21.5, 1.2, COPPER);
        m.taper([x, 22.5, 1.], [x, 24., 1.7], [0.64, 0.39], 6, COPPER);
    }
    m.block([0., -2.8], [3.2, 2.4], 20.1, 2.1, COPPER);
    m.profile([0., -2.8], &[[22.2, 0.7], [24.4, 0.54], [25.3, 0.]], 8, COPPER);
    m.0
}

pub(crate) fn st_basils() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block(ORIGIN, [46., 34.], 0., 8., BRICK);
    for i in 0..8 {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let p = [23. * c, 18. * s];
        let r = if i % 2 == 0 { 7. } else { 5. };
        let y = if i % 2 == 0 { 31. } else { 23. };
        m.profile(
            p,
            &[[0., r * 1.18], [12., r * 1.18], [14., r], [y - 4., r * 0.86], [y, r * 0.68]],
            8,
            BRICK,
        );
        m.onion(p, y, r, 12., [COPPER, TILE_BLUE, OCHRE, LACQUER][i % 4]);
        m.spire(p, y + 12., 0.55, 2., GOLD_TILE);
    }
    m.profile(ORIGIN, &[[8., 9.], [28., 8.], [31., 9.], [54., 2.]], 8, LIMESTONE);
    m.onion(ORIGIN, 54., 2.8, 7., GOLD_TILE);
    m.spire(ORIGIN, 61., 0.5, 5., GOLD_TILE);
    m.0
}

pub(crate) fn schoenbrunn() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block([0., -8.], [181., 34.], 0., 19., OCHRE);
    m.pitched_roof([0., -8.], [183., 35.], 19., 7., LEAD);
    m.facade([0., 9.3], 173., 19., 33, PLASTER);
    for x in [-77., 77.] {
        m.block([x, 5.], [26., 65.], 0., 20., OCHRE);
        m.pitched_roof([x, 5.], [27., 67.], 20., 8., LEAD);
    }
    m.block([0., -4.], [38., 37.], 0., 24., OCHRE);
    m.portico([0., 15.], 34., 3., 9., 14., 8);
    m.pitched_roof([0., -4.], [39., 38.], 24., 8., LEAD);
    m.0
}

pub(crate) fn madrid_palace() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    for side in [-1., 1.] {
        for (at, size) in [([side * 52., 0.], [29., 132.]), ([0., side * 52.], [132., 29.])] {
            m.block(at, size, 0., 27., LIMESTONE);
            m.block(at, [size[0] + 1., size[1] + 1.], 25., 3., MARBLE);
            m.pitched_roof(at, size, 28., 5., LEAD);
        }
        m.facade([0., side * 66.6], 128., 26., 25, MARBLE);
        for z in [-54., 54.] {
            m.block([side * 54., z], [30.; 2], 0., 29., LIMESTONE);
            m.pitched_roof([side * 54., z], [31.; 2], 29., 6., LEAD);
        }
    }
    m.0
}

pub(crate) fn prague_palace() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block([0., -5.], [85., 24.], 0., 18., PLASTER);
    m.pitched_roof([0., -5.], [87., 26.], 18., 14., [0.44, 0.21, 0.14]);
    m.facade([0., 7.2], 76., 18., 11, LIMESTONE);
    m.block([-26., 12.], [18., 27.], 0., 17., PLASTER);
    m.pitched_roof([-26., 12.], [20., 29.], 17., 10., BRICK);
    m.0
}

pub(crate) fn belem_tower() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block([0., -6.], [14., 14.], 0., 24., LIMESTONE);
    for y in [7., 14., 21., 24.] {
        m.block([0., -6.], [14.8; 2], y, 0.65, MARBLE);
    }
    m.block([0., 6.], [20., 13.], 0., 7., LIMESTONE);
    m.profile([0., 9.], &[[0., 6.], [7., 6.]], 8, LIMESTONE);
    for (x, z, y) in [
        (-6.6, -12.6, 23.),
        (6.6, -12.6, 23.),
        (-6.6, 0.6, 23.),
        (6.6, 0.6, 23.),
        (-9., 5., 6.),
        (9., 5., 6.),
        (0., 12., 6.),
    ] {
        m.profile([x, z], &[[y, 0.8], [y + 1., 1.5], [y + 4., 1.5]], 8, LIMESTONE);
        m.dome([x, z], y + 4., 1.5, 1.5, 12, MARBLE);
    }
    for j in -3..=3 {
        for z in [-12.9, 0.9] {
            m.block([j as f32 * 1.9, z], [0.9, 0.8], 24.65, 1.2, LIMESTONE);
        }
    }
    m.0
}

pub(crate) fn great_sphinx() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // Longitudinal sections of the recumbent lion, with its head facing east.
    let sections = [
        (-36., 2., 4.),
        (-31., 7., 7.),
        (-23., 9.4, 9.),
        (-12., 8.4, 8.4),
        (0., 7.1, 8.),
        (10., 8.8, 10.2),
        (15., 7.2, 10.7),
        (20., 4.4, 7.),
    ];
    let contour = |(x, r, h): (f32, f32, f32)| {
        [[x, 0., -r], [x, h * 0.60, -r], [x, h, -r * 0.50], [x, h, r * 0.50], [x, h * 0.60, r], [x, 0., r]]
    };
    for pair in sections.windows(2) {
        let a = contour(pair[0]);
        let b = contour(pair[1]);
        for i in 0..5 {
            m.face(&[a[i], a[i + 1], b[i + 1], b[i]], SANDSTONE);
        }
    }
    let mut rear = contour(sections[0]);
    rear.reverse();
    m.face(&rear, SANDSTONE);
    m.face(&contour(sections[sections.len() - 1]), SANDSTONE);
    for z in [-5., 5.] {
        m.block([23., z], [23., 4.4], 0., 2.8, SANDSTONE);
        m.dome([33., z], 0., 3.1, 3.1, 12, SANDSTONE);
    }
    m.profile([13., 0.], &[[8., 4.], [12., 4.8], [15., 6.2], [18., 4.6], [19.7, 2.8]], 8, SANDSTONE);
    m.block([17., 0.], [3., 5.6], 13., 4.4, SANDSTONE);
    m.0
}

pub(crate) fn karnak_hall() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // Two tall processional rows between lower closed-bud capitals.
    // Eleven northern columns fell in October 1899; their bases survive.
    for side in [-1., 1.] {
        for row in 0..7 {
            let bays = match row {
                0 => 6,
                6 => 11,
                _ => 10,
            };
            for bay in 0..bays {
                let x = if row == 0 {
                    (bay as f32 - 2.5) * 8.1
                } else {
                    (bay as f32 - (bays - 1) as f32 * 0.5) * 4.85
                };
                let z = side * (4.3 + row as f32 * 7.);
                let fallen = side < 0. && ((row == 2 && bay < 6) || (row == 3 && bay < 5));
                let (h, r) = if row == 0 { (21., 2.6) } else { (14., 1.65) };
                let at = [z, x];
                if fallen {
                    m.profile(at, &[[0., r], [1.8, r]], 12, SANDSTONE);
                    continue;
                }
                m.profile(
                    at,
                    &[
                        [0., r * 1.05],
                        [1., r * 1.05],
                        [2., r],
                        [h - 3., r * 0.83],
                        [h - 0.7, if row == 0 { r * 1.53 } else { r }],
                        [h, r],
                    ],
                    16,
                    SANDSTONE,
                );
                if row == 0 && bay % 3 != 2 {
                    m.block([z, x + 4.05], [4., 8.2], h, 2.2, SANDSTONE);
                }
            }
        }
    }
    m.0
}

pub(crate) fn port_said_light() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.profile(
        ORIGIN,
        &[[0., 6.4], [3., 6.4], [4., 5.2], [42., 3.4], [46., 3.3], [47., 4.7], [48., 4.7]],
        8,
        PLASTER,
    );
    m.profile(ORIGIN, &[[48., 2.7], [52., 2.7], [53., 3.2], [55.5, 0.4], [56., 0.]], 12, LEAD);
    for i in 0..8 {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        m.block([2.7 * c, 2.7 * s], [0.25; 2], 48., 4., STONE);
    }
    m.0
}

pub(crate) fn cape_castle() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let corners: [(f32, f32); 5] = [(0., -74.), (78., -22.), (49., 65.), (-49., 65.), (-78., -22.)];
    for i in 0..5 {
        let (x, z) = corners[i];
        let (nx, nz) = corners[(i + 1) % 5];
        let (dx, dz) = (nx - x, nz - z);
        let span = dx.hypot(dz);
        let start = m.0.vertices.len();
        if i == 2 {
            m.arch(ORIGIN, 0., [span, 8., 8.], 6., OCHRE);
        } else {
            m.block(ORIGIN, [span, 8.], 0., 7.8, OCHRE);
        }
        m.block(ORIGIN, [span, 8.4], 7.8, 1., STONE);
        m.turn(start, -dz.atan2(dx), (x + nx) * 0.5, (z + nz) * 0.5);
        // Projecting angular bastions connect each pair of curtain walls.
        let start = m.0.vertices.len();
        m.profile(ORIGIN, &[[0., 21.], [8., 17.], [9., 17.]], 5, STONE);
        m.turn(start, -z.atan2(x), x, z);
    }
    m.block(ORIGIN, [124., 12.], 0., 7., PLASTER);
    m.pitched_roof(ORIGIN, [125., 14.], 7., 5., GRAY_TILE);
    m.profile([0., 65.], &[[8., 3.], [11., 2.4], [13., 2.4], [15., 0.]], 8, LEAD);
    m.0
}

pub(crate) fn koutoubia() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block(ORIGIN, [13.; 2], 0., 55., SANDSTONE);
    for y in [15., 30., 44.] {
        for x in [-3., 0., 3.] {
            m.arch([x, 6.6], y, [2.8, 5., 0.3], 1.9, LIMESTONE);
        }
    }
    m.block(ORIGIN, [14.; 2], 55., 2., [0.22, 0.39, 0.33]);
    for i in -3..=3 {
        for s in [-1., 1.] {
            m.block([i as f32 * 1.9, s * 6.6], [1., 0.8], 57., 1.3, LIMESTONE);
        }
    }
    m.block(ORIGIN, [6.4; 2], 57., 10., SANDSTONE);
    m.dome(ORIGIN, 67., 3.8, 3.5, 16, LEAD);
    m.block(ORIGIN, [0.25; 2], 70.5, 6.5, GOLD_TILE);
    for (y, r) in [(70.5, 1.2), (73., 0.8), (75., 0.5)] {
        m.onion(ORIGIN, y, r, 2. * r, GOLD_TILE);
    }
    m.0
}

pub(crate) fn us_capitol() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // The east portico in its pre-1958 position, between the two legislative wings.
    m.block(ORIGIN, [53., 195.], 0., 18., MARBLE);
    for z in [-81., 81.] {
        m.block([0., z], [82., 61.], 0., 26., MARBLE);
        m.pitched_roof([0., z], [82., 61.], 26., 6., LEAD);
        let start = m.0.vertices.len();
        m.portico(ORIGIN, 48., 8., 4., 19., 8);
        m.turn(start, std::f32::consts::FRAC_PI_2, 42., z);
    }
    let start = m.0.vertices.len();
    m.portico(ORIGIN, 46., 9., 3., 20., 8);
    m.turn(start, std::f32::consts::FRAC_PI_2, 33., 0.);
    m.profile(ORIGIN, &[[18., 18.], [29., 18.], [32., 17.], [46., 16.], [48., 17.]], 32, MARBLE);
    for i in 0..24 {
        let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
        m.column([16.5 * c, 16.5 * s], 30., 15., 0.75, MARBLE);
    }
    m.dome(ORIGIN, 48., 16.5, 27., 32, MARBLE);
    m.profile(ORIGIN, &[[75., 3.], [81., 2.8], [83., 1.1], [87., 0.9], [89., 0.]], 12, STONE);
    m.0
}

pub(crate) fn washington_monument() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let rings = [(0., 16.8), (46., 14.8), (152.4, 10.5), (169.29, 0.)];
    for i in 0..3 {
        let (y, w) = rings[i];
        let (top, width) = rings[i + 1];
        let base = rectangle(ORIGIN, [w; 2], y, 0.);
        if width == 0. {
            for k in 0..4 {
                m.face(&[base[k], [0., top, 0.], base[(k + 1) % 4]], MARBLE);
            }
        } else {
            m.band(base, rectangle(ORIGIN, [width; 2], top, 0.), if i == 0 { LIMESTONE } else { MARBLE });
        }
    }
    m.0
}

pub(crate) fn mexico_cathedral() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block(ORIGIN, [42., 107.], 0., 23., LIMESTONE);
    m.block([0., -11.], [64., 20.], 0., 23., LIMESTONE);
    m.pitched_roof(ORIGIN, [24., 103.], 23., 10., LEAD);
    m.profile([0., -11.], &[[23., 11.], [34., 10.5]], 16, LIMESTONE);
    m.dome([0., -11.], 34., 10.5, 15., 24, OCHRE);
    m.spire([0., -11.], 49., 2., 6., STONE);
    for x in [-23., 23.] {
        m.block([x, 43.], [15.; 2], 0., 30., STONE);
        for (y, w, h) in [(30., 14., 11.), (41., 11., 10.)] {
            for dz in [-4., 4.] {
                m.arch([x, 43. + dz], y, [w, h, 3.], w * 0.50, LIMESTONE);
            }
        }
        m.profile([x, 43.], &[[51., 6.], [53., 6.5], [58., 4.], [63., 2.], [67., 0.]], 8, LEAD);
    }
    m.portico([0., 53.], 23., 5., 0., 20., 6);
    m.0
}

pub(crate) fn qorikancha() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    // Curved Inca terrace beneath the colonial convent, with a returning cloister.
    let basalt = [0.27, 0.26, 0.23];
    m.profile([-12., 14.], &[[0., 18.], [6., 17.]], 24, basalt);
    m.block([3., 0.], [47., 50.], 0., 6., basalt);
    m.block([8., -8.], [17., 57.], 0., 6., basalt);
    m.block([8., -8.], [16., 56.], 6., 12., PLASTER);
    m.pitched_roof([8., -8.], [18., 57.], 18., 6., BRICK);
    for j in 0..5 {
        m.arch([-18. + j as f32 * 6., 16.], 6., [6., 7., 3.], 4., LIMESTONE);
    }
    m.block([9., -29.], [11.; 2], 12., 11., LIMESTONE);
    m.arch([9., -29.], 23., [9., 5., 7.], 4., LIMESTONE);
    m.dome([9., -29.], 28., 4.4, 3.8, 12, BRICK);
    m.0
}

pub(crate) fn casa_rosada() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let rose = [0.65, 0.34, 0.28];
    for side in [-1., 1.] {
        m.block([side * 33., -3.], [55., 88.], 0., 21., rose);
        m.facade([side * 33., 41.2], 51., 20., 9, LIMESTONE);
        for i in 0..7 {
            m.arch([side * 33. + (i as f32 - 3.) * 6.9, 42.], 11., [6.9, 8., 2.], 4.7, LIMESTONE);
        }
        m.pitched_roof([side * 33., -4.], [55., 88.], 21., 5., LEAD);
        m.block([side * 52., 38.], [17., 15.], 21., 2., LIMESTONE);
        m.pitched_roof([side * 52., 38.], [18., 16.], 23., 6., LEAD);
    }
    m.arch([0., 40.], 0., [22., 24., 18.], 12., rose);
    m.block([0., 40.], [23., 19.], 24., 3., LIMESTONE);
    m.pitched_roof([0., 40.], [23., 19.], 27., 5., LEAD);
    m.0
}

pub(crate) fn sydney_hall() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    let wall = [0.59, 0.44, 0.30];
    m.block([-4., 0.], [87., 44.], 0., 17., wall);
    m.pitched_roof([-14., 0.], [67., 43.], 17., 8., LEAD);
    let start = m.0.vertices.len();
    m.portico(ORIGIN, 34., 7., 3., 13., 8);
    m.turn(start, std::f32::consts::FRAC_PI_2, 43., 0.);
    let tower = [33., 0.];
    m.block(tower, [13.; 2], 15., 21., wall);
    m.block(tower, [12.; 2], 36., 9., LIMESTONE);
    for i in 0..4 {
        let start = m.0.vertices.len();
        m.roundel([0., 40.4, 6.1], 2.9, MARBLE);
        m.block([0., 6.2], [0.3, 0.14], 40.2, 2.1, LEAD);
        m.turn(start, i as f32 * std::f32::consts::FRAC_PI_2, 33., 0.);
    }
    m.profile(tower, &[[45., 6.8], [47., 6.3], [50., 4.2], [53., 3.], [56.8, 0.]], 8, LEAD);
    m.0
}

pub(crate) fn melbourne_exhibition() -> ModelMesh {
    let mut m = Architecture(ModelMesh::default());
    m.block(ORIGIN, [149., 36.], 0., 16., PLASTER);
    m.block(ORIGIN, [37., 94.], 0., 17., PLASTER);
    m.pitched_roof(ORIGIN, [150., 36.], 16., 9., LEAD);
    m.pitched_roof(ORIGIN, [37., 94.], 17., 9., LEAD);
    for s in [-1., 1.] {
        m.arch([0., s * 44.], 0., [31., 22., 7.], 18., LIMESTONE);
        m.facade([s * 46., 18.1], 51., 15., 9, LIMESTONE);
    }
    m.profile(ORIGIN, &[[22., 14.], [31., 14.], [40., 13.], [42., 14.]], 8, PLASTER);
    m.dome(ORIGIN, 42., 14., 19., 24, LEAD);
    m.spire(ORIGIN, 61., 2.0, 7., LEAD);
    m.0
}
