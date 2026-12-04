//! Native WWO HUD adapter for the reusable negotiation scale.
//! The bargaining owner supplies validated weights and owns the component lifecycle.
use crate::{formal_ui::Skin, overlay::Mesh};
use std::f32::consts::PI;
use wwo_map_lab::negotiation_balance::{
    drawing::{self, Canvas, Color},
    meeting::{self, Meeting, Point},
    tuning::{ARM, CHAIN_LENGTH, DESIGN_SIZE, MAX_TILT_RADIANS},
    ChipKind, Pan,
};

const BEAM_RISE: f32 = 38.;
const BASE_DROP: f32 = 14.;

struct MeetingLayout {
    width: f32,
    height: f32,
    scale: f32,
    portrait_top: f32,
    pivot: Point,
    hangers: [Point; 2],
}

impl MeetingLayout {
    fn new(size: [u32; 2], angle: f32) -> Self {
        let [left, top, width, _] = meeting::viewport(size);
        let scale = width / DESIGN_SIZE[0];
        let at = |[x, y]: Point| [left + x * scale, top + y * scale];
        let neutral = [Pan::Left, Pan::Right].map(|pan| meeting::pan_floor(pan, 0.));
        let instrument_scale = (neutral[1][0] - neutral[0][0]) / (2. * ARM);
        let chain = CHAIN_LENGTH * instrument_scale;
        let pivot = at([(neutral[0][0] + neutral[1][0]) * 0.5, neutral[0][1] - chain]);
        let hangers = [Pan::Left, Pan::Right].map(|pan| {
            let [x, y] = meeting::pan_floor(pan, angle);
            at([x, y - chain])
        });
        // Allow room below the lowest tilted pan, including its hover ring.
        let lowest_pan = meeting::pan_floor(Pan::Right, MAX_TILT_RADIANS)[1];
        let portrait_top = at([0., lowest_pan + 38.])[1];
        Self { width: size[0] as f32, height: size[1] as f32, scale, portrait_top, pivot, hangers }
    }

    fn pedestal_y(&self, y: f32) -> f32 {
        let fraction = ((y - self.pivot[1]) / (200. * self.scale)).min(1.);
        y + (fraction * (BEAM_RISE + BASE_DROP) - BEAM_RISE) * self.scale
    }

    fn lift_hanger(&self, point: Point) -> Point {
        let [x, y] = point;
        // The beam ends, rings and upper ends of the ropes move together.
        // Their lower ends and the animated chips stay with the interactive pans.
        let lift = self.hangers.iter().any(|&[hx, hy]| {
            (x - hx).abs() <= 10. * self.scale && (y - hy).abs() <= 10. * self.scale
        });
        [x, y - if lift { BEAM_RISE * self.scale } else { 0. }]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum InstrumentPass {
    Waiting,
    Shadow,
    Dial,
    Hardware,
    Done,
}

struct HudCanvas<'a> {
    solid: &'a mut Mesh,
    text: &'a mut Mesh,
    skin: &'a Skin,
    meeting: &'a Meeting,
    layout: MeetingLayout,
    portrait_start: usize,
    portraits: usize,
    right_cards: usize,
    instrument: InstrumentPass,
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
    fn dial(&mut self) {
        let [x, y] = self.layout.pivot;
        let scale = self.layout.scale;
        let center_y = y - BEAM_RISE * scale;
        let point = |angle: f32, radius: f32| {
            let (sine, cosine) = angle.sin_cos();
            [x + radius * scale * cosine, center_y - radius * scale * sine]
        };
        let brass = [173, 135, 73, 255];
        let radius = 94.;
        for step in 0..72 {
            let a = PI * step as f32 / 72.;
            let b = PI * (step + 1) as f32 / 72.;
            self.stroke(point(a, radius), point(b, radius), 1.7 * scale, brass);
        }
        // The raised end of the beam points at the graduations on its side.
        for step in 0..=6 {
            let angle = MAX_TILT_RADIANS * step as f32 / 6.;
            let major = step % 3 == 0;
            let (length, color) = if major { (12., [237, 211, 146, 255]) } else { (7., brass) };
            for angle in [angle, PI - angle] {
                self.stroke(point(angle, radius - length), point(angle, radius), 1.25 * scale, color);
            }
        }
    }

    fn place_portrait(&mut self, side: Pan, color: Color) {
        let vertices = &mut self.solid.vertices[self.portrait_start..];
        let ([left, top], [right, bottom]) = vertices.iter().fold(
            ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]),
            |([left, top], [right, bottom]), vertex| {
                let [x, y] = vertex.position;
                ([left.min(x), top.min(y)], [right.max(x), bottom.max(y)])
            },
        );
        if right <= left || bottom <= top {
            return;
        }
        let scale = self.layout.scale;
        let sidebar = self.layout.width / 6.;
        let caption = (sidebar - 10. * scale).min(176. * scale);
        let inset = 12. * scale + caption * 0.5;
        let center = if side == Pan::Left { sidebar + inset } else { 5. * sidebar - inset };
        let portrait_width = (88. * scale).min(caption);
        let magnification = portrait_width / (right - left);
        let portrait_top = self.layout.portrait_top;
        for vertex in vertices {
            let [x, y] = vertex.position;
            vertex.position = [center + (x - (left + right) * 0.5) * magnification,
                portrait_top + (y - top) * magnification];
            vertex.color[3] = vertex.color[3].saturating_add(vertex.color[3] / 3);
        }

        let person = &self.meeting.people[side.index()];
        let mut y = portrait_top + (bottom - top) * magnification + 8. * scale;
        for value in [person.name.trim(), person.office.trim()] {
            if value.is_empty() { continue; }
            let font = 1;
            let width = self.skin.width(value, font);
            let text_scale = (0.92 * scale).min((caption - 1.) / width.max(1.));
            let left = center - width * text_scale * 0.5;
            self.skin.text_scaled(self.text, value, font, [left, y, caption], color, text_scale, false);
            y += 23. * text_scale;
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
    fn polygon(&mut self, points: &[Point], color: Color) {
        // The shared painter draws the shadow, dial strokes, then the brass casting.
        if self.instrument == InstrumentPass::Dial {
            self.dial();
            self.instrument = InstrumentPass::Hardware;
        }
        if self.instrument == InstrumentPass::Shadow
            || self.instrument == InstrumentPass::Hardware
                && points.iter().all(|p| (p[0] - self.layout.pivot[0]).abs() <= 82. * self.layout.scale)
        {
            let points: Vec<_> = points.iter().map(|&[x, y]| [x, self.layout.pedestal_y(y)]).collect();
            self.solid.shape(&points, color);
            if self.instrument == InstrumentPass::Shadow {
                self.instrument = InstrumentPass::Dial;
            }
        } else {
            self.solid.shape(points, color);
            // The full-height sidebar immediately precedes its engraving.
            if self.portraits < 2 && points.len() == 4
                && points.iter().any(|p| p[1].abs() < 0.5)
                && points.iter().any(|p| (p[1] - self.layout.height).abs() < 0.5)
            {
                self.portrait_start = self.solid.vertices.len();
            }
        }
    }

    fn line(&mut self, mut from: Point, mut to: Point, width: f32, color: Color) {
        if self.instrument == InstrumentPass::Dial { return; }
        if self.instrument == InstrumentPass::Hardware {
            from = self.layout.lift_hanger(from);
            to = self.layout.lift_hanger(to);
        }
        self.stroke(from, to, width, color);
    }

    fn wash(&mut self, [x, y, w, h]: [f32; 4], top: Color, bottom: Color) {
        let (y, h) = if self.instrument == InstrumentPass::Hardware {
            let top = self.layout.pedestal_y(y);
            (top, self.layout.pedestal_y(y + h) - top)
        } else {
            (y, h)
        };
        let start = self.solid.vertices.len();
        self.solid.rect(x, y, w, h, top);
        for vertex in &mut self.solid.vertices[start..] {
            if vertex.position[1] > y {
                vertex.color = bottom;
            }
        }
    }
    fn person_name(&mut self, _: &str, _: [f32; 4], _: f32, color: Color) {
        let side = [Pan::Left, Pan::Right][self.portraits];
        self.place_portrait(side, color);
        self.portraits += 1;
        if side == Pan::Right && self.right_cards == 0 {
            self.instrument = InstrumentPass::Shadow;
        }
    }
    fn text_center(&mut self, value: &str, [x, y]: [f32; 2], size: f32, width: f32, color: Color) {
        let (font, em) = font_size(size);
        let scale = size / em;
        let width = width.min(self.skin.width(value, font) * scale + 1.);
        self.skin.text_scaled(self.text, value, font, [x - width * 0.5, y, width], color, scale, false);
    }
    fn text_right(&mut self, value: &str, end: [f32; 2], size: f32, width: f32, color: Color) {
        // Right-side cards each end with their weight. The next right-aligned
        // text after the hardware belongs to the pan totals.
        if self.instrument == InstrumentPass::Hardware {
            self.instrument = InstrumentPass::Done;
        } else if self.instrument == InstrumentPass::Waiting && self.portraits == 2 {
            self.right_cards -= 1;
            if self.right_cards == 0 {
                self.instrument = InstrumentPass::Shadow;
            }
        }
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
        portrait_start: 0,
        portraits: 0,
        right_cards: ChipKind::ALL.into_iter()
            .filter(|kind| meeting.choices()[kind.index()] != Some(Pan::Left)).count(),
        instrument: InstrumentPass::Waiting,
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
