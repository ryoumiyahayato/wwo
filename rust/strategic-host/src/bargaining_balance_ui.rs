//! Native WWO HUD adapter for the reusable negotiation scale.
//! The bargaining owner supplies validated weights and owns the component lifecycle.
use crate::{formal_ui::Skin, overlay::Mesh};
use std::f32::consts::TAU;
use wwo_map_lab::negotiation_balance::{
    drawing::{self, Canvas, Color},
    meeting::{self, Meeting, Point},
    tuning::{DESIGN_SIZE, MAX_TILT_RADIANS},
    Pan,
};

const BRASS_SHADOW: Color = [75, 48, 25, 255];
const BRASS: Color = [173, 135, 73, 255];
const GLEAM: Color = [237, 211, 146, 255];
const BRASS_BANDS: [(f32, Color); 6] = [
    (0., BRASS_SHADOW),
    (0.15, [140, 98, 46, 255]),
    (0.33, GLEAM),
    (0.52, BRASS),
    (0.83, [117, 78, 36, 255]),
    (1., BRASS_SHADOW),
];

struct MeetingLayout {
    scale: f32,
    angle: f32,
    pivot: Point,
    pans: [Point; 2],
}

impl MeetingLayout {
    fn new(size: [u32; 2], angle: f32) -> Self {
        let [left, top, width, _] = meeting::viewport(size);
        let scale = width / DESIGN_SIZE[0];
        let at = |[x, y]: Point| [left + x * scale, top + y * scale];
        let neutral = meeting::pan_floor(Pan::Left, 0.);
        let pivot = at([DESIGN_SIZE[0] * 0.5, neutral[1] + BEARING]);
        let pans = [Pan::Left, Pan::Right].map(|pan| at(meeting::pan_floor(pan, angle)));
        Self { scale, angle, pivot, pans }
    }
}

// Measure directly along the descending half of the beam. Every mark is
// a ray from the spindle intersecting the same shallow half ellipse.
const BEARING: f32 = 15.;
const DIAL: Point = [133., 53.];

fn dial_ray(side: Pan, angle: f32, inset: f32) -> Point {
    let (sine, cosine) = angle.sin_cos();
    let r = (cosine / DIAL[0]).hypot(sine / DIAL[1]).recip() - inset;
    [side.sign() * r * cosine, r * sine]
}

struct HudCanvas<'a> {
    solid: &'a mut Mesh,
    text: &'a mut Mesh,
    skin: &'a Skin,
    meeting: &'a Meeting,
    layout: MeetingLayout,
}
/// Select the nearest size already present in the game's Chinese HUD atlas.
fn font_size(size: f32) -> (usize, f32) {
    if size >= 22. {
        (2, 24.)
    } else if size >= 18. {
        (1, 20.)
    } else {
        (0, 15.)
    }
}

impl HudCanvas<'_> {
    fn instrument(&mut self) {
        let [x, y] = self.layout.pivot;
        let s = self.layout.scale;
        self.oval([x, y + 68. * s], [96. * s, 12. * s], [9, 7, 5, 54], [9, 7, 5, 15]);
        for (height, radius, lip) in [(59., 78., 7.), (49., 65., 6.), (41., 48., 5.)] {
            self.brass_disk([x, y + height * s], [radius, radius * 0.13], lip);
        }
        // Engraved leaves follow the round front face of the bottom step.
        for column in -7..=7 {
            let offset = column as f32 * 9.;
            let h = 62. + 6. * (1. - (offset / 72.).powi(2)).sqrt();
            let point = |dx, dy| [x + (offset + dx) * s, y + (h + dy) * s];
            let leaf = [point(-3., 0.), point(0., -3.), point(3., 0.), point(0., 2.)];
            self.solid.shape(&leaf, BRASS_SHADOW);
            self.stroke(leaf[0], leaf[1], s, GLEAM);
        }
        self.dial();
        self.turned_brass([x, y], &[
            (-10., 13.), (-4., 20.), (4., 19.), (10., 13.), (18., 13.),
            (27., 17.), (34., 21.), (38., 30.), (44., 32.),
        ]);
        self.beam();
        self.oval([x, y], [16. * s, 16. * s], GLEAM, BRASS_SHADOW);
        self.oval([x, y], [12. * s, 12. * s], BRASS_SHADOW, BRASS);
        self.oval([x, y], [7. * s, 7. * s], GLEAM, BRASS);
        self.stroke([x - 3. * s, y + 2. * s], [x + 3. * s, y - 2. * s], s, BRASS_SHADOW);
    }

    fn dial(&mut self) {
        let [x, y] = self.layout.pivot;
        let s = self.layout.scale;
        let at = |[dx, dy]: Point| [x + dx * s, y + dy * s];
        for (inset, top, bottom) in [
            (0., GLEAM, BRASS_SHADOW),
            (3., [26, 29, 32, 255], [54, 46, 35, 255]),
        ] {
            let sector: [Point; 65] = std::array::from_fn(|i| {
                let (sin, cos) = (TAU * i as f32 / 128.).sin_cos();
                at([(DIAL[0] - inset) * cos, (DIAL[1] - inset) * sin])
            });
            self.shaded(&sector, y, y + (DIAL[1] - inset) * s, top, bottom);
        }
        for side in [Pan::Left, Pan::Right] {
            for tick in 0..=6 {
                let angle = MAX_TILT_RADIANS * tick as f32 / 6.;
                let major = tick % 3 == 0;
                self.stroke(at(dial_ray(side, angle, if major { 22. } else { 14. })),
                    at(dial_ray(side, angle, 4.)), if major { 1.6 * s } else { s },
                    if major { GLEAM } else { BRASS });
            }
        }
    }

    fn beam(&mut self) {
        let s = self.layout.scale;
        let (sin, cos) = self.layout.angle.sin_cos();
        // Both tray bearings are collinear with the spindle even at full tilt.
        let band = |[x, y]: Point, (t, color): (f32, Color)| {
            let offset = (t - 0.5) * 8. * s;
            ([x - offset * sin, y + BEARING * s + offset * cos], color)
        };
        let [left, right] = self.layout.pans;
        for stops in BRASS_BANDS.windows(2) {
            self.colored_quad([band(left, stops[0]), band(right, stops[0]),
                band(right, stops[1]), band(left, stops[1])]);
        }
    }

    fn tray(&mut self, pan: Pan) {
        let [x, y] = self.layout.pans[pan.index()];
        let s = self.layout.scale;
        if self.meeting.dragging().is_some()
            && meeting::pan_at(self.meeting.cursor, self.layout.angle) == Some(pan)
        {
            for (r, width, color) in [(94., 5., [68, 122, 114, 65]), (89., 1.7, [122, 215, 216, 225])] {
                for step in 0..48 {
                    let point = |i| {
                        let (sine, cosine) = (TAU * i as f32 / 48.).sin_cos();
                        [x + r * s * cosine, y + (3. + 24. * sine) * s]
                    };
                    self.stroke(point(step), point(step + 1), width * s, color);
                }
            }
        }
        self.turned_brass([x, y], &[(3., 12.), (9., 12.), (11., 9.), (19., 9.), (20., 13.)]);
        self.oval([x, y + 17. * s], [11. * s, 5. * s], GLEAM, BRASS_SHADOW);
        self.brass_disk([x, y - s], [82., 8.], 6.);
        self.oval([x, y - s], [76. * s, 5.4 * s], [144, 100, 48, 255], [208, 173, 100, 255]);
        self.oval([x, y], [66. * s, 3.5 * s], BRASS, [199, 161, 91, 255]);
    }

    fn brass_disk(&mut self, [x, y]: Point, [radius, depth]: Point, lip: f32) {
        let s = self.layout.scale;
        let radii = [radius * s, depth * s];
        self.oval([x, y + lip * s], radii, BRASS, BRASS_SHADOW);
        self.turned_brass([x, y], &[(0., radius), (lip, radius)]);
        self.oval([x, y], radii, GLEAM, BRASS);
    }

    fn turned_brass(&mut self, [x, y]: Point, profile: &[(f32, f32)]) {
        let s = self.layout.scale;
        for rows in profile.windows(2) {
            let band = |(height, radius): (f32, f32), (t, color): (f32, Color)| {
                ([x + (2. * t - 1.) * radius * s, y + height * s], color)
            };
            for stops in BRASS_BANDS.windows(2) {
                self.colored_quad([band(rows[0], stops[0]), band(rows[0], stops[1]),
                    band(rows[1], stops[1]), band(rows[1], stops[0])]);
            }
        }
    }

    fn colored_quad(&mut self, quad: [(Point, Color); 4]) {
        let start = self.solid.vertices.len();
        self.solid.shape(&quad.map(|(point, _)| point), BRASS);
        for (vertex, (_, color)) in self.solid.vertices[start..].iter_mut().zip(quad) {
            vertex.color = color;
        }
    }

    fn oval(&mut self, [x, y]: Point, [rx, ry]: Point, top: Color, bottom: Color) {
        let points: [Point; 48] = std::array::from_fn(|i| {
            let (sine, cosine) = (TAU * i as f32 / 48.).sin_cos();
            [x + rx * cosine, y + ry * sine]
        });
        self.shaded(&points, y - ry, y + ry, top, bottom);
    }

    fn shaded(&mut self, points: &[Point], top_y: f32, bottom_y: f32, top: Color, bottom: Color) {
        let start = self.solid.vertices.len();
        self.solid.shape(points, top);
        for vertex in &mut self.solid.vertices[start..] {
            let t = ((vertex.position[1] - top_y) / (bottom_y - top_y)).clamp(0., 1.);
            vertex.color = std::array::from_fn(|i| {
                (f32::from(top[i]) * (1. - t) + f32::from(bottom[i]) * t).round() as u8
            });
        }
    }

    fn stroke(&mut self, from: Point, to: Point, width: f32, color: Color) {
        // A one-physical-pixel coverage fringe keeps the fine brass engravings smooth at any DPI.
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let length = dx.hypot(dy);
        if length < 0.01 {
            return;
        }
        let normal = [-dy / length, dx / length];
        let edge = |p: [f32; 2], d: f32| [p[0] + normal[0] * d, p[1] + normal[1] * d];
        let inner = (width - 0.8).max(0.05) * 0.5;
        let outer = inner + 0.8;
        let mut ink = color;
        ink[3] = (f32::from(ink[3]) * width.clamp(0., 1.)) as u8;
        self.solid.shape(
            &[
                edge(from, inner),
                edge(to, inner),
                edge(to, -inner),
                edge(from, -inner),
            ],
            ink,
        );
        for side in [-1., 1.] {
            let start = self.solid.vertices.len();
            self.solid.shape(
                &[
                    edge(from, side * inner),
                    edge(to, side * inner),
                    edge(to, side * outer),
                    edge(from, side * outer),
                ],
                ink,
            );
            for v in &mut self.solid.vertices[start + 2..] {
                v.color[3] = 0;
            }
        }
    }
}

impl Canvas for HudCanvas<'_> {
    fn meeting_hardware(&mut self) -> bool {
        self.instrument();
        self.tray(Pan::Left);
        self.tray(Pan::Right);
        true
    }

    fn polygon(&mut self, points: &[Point], color: Color) {
        self.solid.shape(points, color);
    }

    fn line(&mut self, from: Point, to: Point, width: f32, color: Color) {
        self.stroke(from, to, width, color);
    }

    fn wash(&mut self, [x, y, w, h]: [f32; 4], top: Color, bottom: Color) {
        let start = self.solid.vertices.len();
        self.solid.rect(x, y, w, h, top);
        for vertex in &mut self.solid.vertices[start..] {
            if vertex.position[1] > y {
                vertex.color = bottom;
            }
        }
    }
    fn person_name(&mut self, name: &str, bounds: [f32; 4], size: f32, color: Color) {
        let (font, em) = font_size(size);
        self.skin.fitted_label(self.text, name, font, bounds, color, size / em, true);
    }
    fn condition_text(&mut self, value: &str, bounds: [f32; 4], size: f32, color: Color) {
        let (font, em) = font_size(size);
        self.skin.fitted_label(self.text, value, font, bounds, color, size / em, false);
    }
    fn text_center(&mut self, value: &str, [x, y]: [f32; 2], size: f32, width: f32, color: Color) {
        let (font, em) = font_size(size);
        let scale = size / em;
        let width = width.min(self.skin.width(value, font) * scale + 1.);
        self.skin.text_scaled(self.text, value, font, [x - width * 0.5, y, width], color, scale, false);
    }
    fn text_right(&mut self, value: &str, end: [f32; 2], size: f32, width: f32, color: Color) {
        let (font, em) = font_size(size);
        self.skin.text_scaled(self.text, value, font, [end[0], end[1], width], color, size / em, true);
    }
    fn text(&mut self, value: &str, [x, y]: [f32; 2], size: f32, width: f32, color: Color) {
        let (font, em) = font_size(size);
        self.skin.text_scaled(self.text, value, font, [x, y, width], color, size / em, false);
    }
}

pub fn meeting_layers(
    size: [u32; 2],
    skin: &Skin,
    meeting: &Meeting,
    accepted: bool,
    message: &str,
    english: bool,
) -> crate::ui::Layers {
    use crate::ui::Ink;
    let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
    layers[12].1 = Ink::HudText;
    let (solid, text) = layers.split_at_mut(12);
    // Leave the live map visible under the curtain and its darker sidebars.
    solid[5].0.rect(0., 0., size[0] as f32, size[1] as f32, [32, 33, 35, 153]);
    let mut canvas = HudCanvas {
        solid: &mut solid[6].0,
        text: &mut text[0].0,
        skin,
        meeting,
        layout: MeetingLayout::new(size, meeting.frame().angle),
    };
    drawing::draw_meeting(
        meeting,
        &mut canvas,
        size,
        accepted,
        message,
        english,
    );
    layers
}

#[test]
fn hud_polish_beam_reads_the_lowered_scale_through_both_bearings() {
    for size in [[800, 480], [1120, 700], [1280, 960], [2560, 1080]] {
        for side in [Pan::Left, Pan::Right] {
            for tick in 0..=6 {
                let angle = MAX_TILT_RADIANS * tick as f32 / 6.;
                let layout = MeetingLayout::new(size, angle * side.sign());
                let [dx, dy] = dial_ray(side, angle, 0.);
                assert!(((dx / DIAL[0]).hypot(dy / DIAL[1]) - 1.).abs() < 0.0001);
                let [x, y] = layout.pans[side.index()];
                let slope = (y + BEARING * layout.scale - layout.pivot[1]) / (x - layout.pivot[0]);
                assert!((slope - dy / dx).abs() < 0.0001);
            }
        }
    }
}
