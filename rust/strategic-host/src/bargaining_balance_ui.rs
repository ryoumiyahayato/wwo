//! Native WWO HUD adapter for the reusable negotiation scale.
//! The bargaining owner supplies validated weights and owns the component lifecycle.
use crate::{formal_ui::{mirror_avatar::Likeness, Skin}, overlay::Mesh};
use std::f32::consts::TAU;
use wwo_map_lab::negotiation_balance::{
    drawing::{self, Canvas, Color},
    meeting::{self, Meeting, Point},
    tuning::{ARM, DESIGN_SIZE, MAX_TILT_RADIANS},
    ChipKind, Pan,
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
    width: f32,
    scale: f32,
    portrait_top: f32,
    angle: f32,
    pivot: Point,
    pans: [Point; 2],
    shared_foot_offset: f32,
}

impl MeetingLayout {
    fn new(size: [u32; 2], angle: f32) -> Self {
        let [left, top, width, _] = meeting::viewport(size);
        let scale = width / DESIGN_SIZE[0];
        let at = |[x, y]: Point| [left + x * scale, top + y * scale];
        let neutral = [Pan::Left, Pan::Right].map(|pan| meeting::pan_floor(pan, 0.));
        let pivot = at([DESIGN_SIZE[0] * 0.5, neutral[0][1] + 37.]);
        let pans = [Pan::Left, Pan::Right].map(|pan| at(meeting::pan_floor(pan, angle)));
        let shared_foot_offset = 14. * scale * (neutral[1][0] - neutral[0][0]) / (2. * ARM);
        // Allow room below the lowest tilted pan, including its hover ring.
        let lowest_pan = meeting::pan_floor(Pan::Right, MAX_TILT_RADIANS)[1];
        let portrait_top = at([0., lowest_pan + 38.])[1];
        Self { width: size[0] as f32, scale, portrait_top,
            angle, pivot, pans, shared_foot_offset }
    }
}

#[derive(Clone, Copy)]
enum InstrumentPass {
    Waiting,
    Start,
    Casting(Pan),
    Chips(Pan),
    Done,
}

struct HudCanvas<'a> {
    solid: &'a mut Mesh,
    text: &'a mut Mesh,
    skin: &'a Skin,
    meeting: &'a Meeting,
    diplomatic: bool,
    seat_portraits: Option<&'a [Option<Likeness>; 2]>,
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
        self.turned_brass([x, y], &[
            (-10., 13.), (-4., 20.), (4., 19.), (10., 13.), (18., 13.),
            (27., 17.), (34., 21.), (38., 30.), (44., 32.),
        ]);
        self.dial();
        for pan in self.layout.pans {
            self.curved_arm(pan);
        }
        self.oval([x, y], [16. * s, 16. * s], GLEAM, BRASS_SHADOW);
        self.oval([x, y], [12. * s, 12. * s], BRASS_SHADOW, BRASS);
        self.oval([x, y], [7. * s, 7. * s], GLEAM, BRASS);
        self.stroke([x - 3. * s, y + 2. * s], [x + 3. * s, y - 2. * s], s, BRASS_SHADOW);
    }

    fn dial(&mut self) {
        let [x, y] = self.layout.pivot;
        let s = self.layout.scale;
        let point = |angle: f32, radius: f32| {
            let (sine, cosine) = angle.sin_cos();
            [x + radius * s * sine, y - radius * s * cosine]
        };
        // A solid cast sector with an inset dark enamel face and gilt flange.
        for (radius, half_angle, inset, top, bottom) in [
            (91., 0.66, 1., GLEAM, BRASS_SHADOW),
            (86., 0.61, 7., [55, 45, 32, 255], [24, 23, 22, 255]),
        ] {
            let mut sector: [Point; 33] = std::array::from_fn(|i| {
                point(half_angle * (i as f32 / 15.5 - 1.), radius)
            });
            sector[32] = point(0., inset);
            self.shaded(&sector, y - radius * s, y - inset * s, top, bottom);
        }
        let crown = [point(0., 102.), [x + 9. * s, y - 89. * s],
            point(0., 86.), [x - 9. * s, y - 89. * s]];
        self.shaded(&crown, y - 102. * s, y - 86. * s, GLEAM, BRASS);
        for tick in -4i32..=4 {
            let angle = tick as f32 * 0.1275;
            let major = tick % 2 == 0;
            self.stroke(point(angle, if major { 69. } else { 74. }), point(angle, 80.),
                if major { 1.8 * s } else { s }, if major { GLEAM } else { BRASS });
        }
        let index = self.layout.angle / MAX_TILT_RADIANS * 0.51;
        self.stroke(point(index, 56.), point(index, 65.), 3. * s, [255, 226, 151, 255]);
    }

    fn curved_arm(&mut self, [end_x, pan_y]: Point) {
        let [x, y] = self.layout.pivot;
        let s = self.layout.scale;
        let end_y = pan_y + 15. * s;
        let dy = end_y - y;
        let dx = end_x - x;
        // Cast S-profile with an eased shoulder and a raised bearing under the tray.
        let section = |t: f32| {
            let u = 1. - t;
            let rise = (3. * u * u * t * 39. - 3. * u * t * t * 16.) * s;
            let slope = dy + (3. * u * (1. - 3. * t) * 39.
                - 3. * t * (2. - 3. * t) * 16.) * s;
            let half = (11. - 5. * t) * s;
            let normal = [-slope * dx.signum(), dx.abs()];
            let width = half / dx.hypot(slope);
            let center = [x + dx * t, y + dy * t + rise];
            BRASS_BANDS.map(|(fraction, color)| {
                let shift = (fraction * 2. - 1.) * width;
                ([center[0] + normal[0] * shift, center[1] + normal[1] * shift], color)
            })
        };
        let mut previous = section(0.);
        for i in 1..=26 {
            let next = section(i as f32 / 26.);
            for j in 0..BRASS_BANDS.len() - 1 {
                self.colored_quad([previous[j], next[j], next[j + 1], previous[j + 1]]);
            }
            previous = next;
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

    fn shared_tray_foot(&self, points: &[Point], pan: Pan) -> bool {
        // The shared painter's final tray polygon is the little elliptical foot.
        // Its center lets us resume those same animated chip sprites immediately above it.
        let [x, y] = self.layout.pans[pan.index()];
        points.len() == 80
            && ((points[0][0] + points[40][0]) * 0.5 - x).abs() < 0.1 * self.layout.scale
            && ((points[0][1] + points[40][1]) * 0.5 - y - self.layout.shared_foot_offset).abs()
                < 0.1 * self.layout.scale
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
        if let Some(face) = self.seat_portraits.and_then(|p| p[side.index()].as_ref()) {
            // Each engraving follows its own panel and is the only geometry
            // appended since portrait_start. Remove its indices before reuse.
            let start = self.portrait_start;
            let first = self.solid.indices.partition_point(|&i| (i as usize) < start);
            self.solid.indices.truncate(first);
            self.solid.vertices.truncate(start);
            face.draw_in(self.solid, [center - portrait_width * 0.5, portrait_top,
                portrait_width, (bottom - top) * magnification]);
        } else {
            for vertex in vertices {
                let [x, y] = vertex.position;
                vertex.position = [center + (x - (left + right) * 0.5) * magnification,
                    portrait_top + (y - top) * magnification];
                vertex.color[3] = vertex.color[3].saturating_add(vertex.color[3] / 3);
            }
        }

        let person = &self.meeting.people[side.index()];
        let mut y = portrait_top + (bottom - top) * magnification + 8. * scale;
        if self.diplomatic && (!person.name.is_empty() || !person.office.is_empty()) {
            let mut shade = crate::skin1900::palette().shade;
            shade[3] = 223;
            self.solid.rect(center - caption * 0.5 - 3. * scale, y - 2. * scale,
                caption + 6. * scale, 47. * scale, shade);
        }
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
    fn meeting_panel(&mut self, bounds: [f32; 4]) -> bool {
        crate::skin1900::panel(self.solid, bounds);
        // Only the engraving that follows the sidebar is moved by place_portrait.
        self.portrait_start = self.solid.vertices.len();
        true
    }

    fn meeting_button(&mut self, bounds: [f32; 4], highlighted: bool) -> bool {
        crate::skin1900::button(self.solid, bounds, highlighted, true);
        true
    }

    fn meeting_score(&mut self, bounds: [f32; 4], totals: [f64; 2], accepted: bool, message: &str) -> bool {
        if !self.diplomatic { return false; }
        self.instrument = InstrumentPass::Done;
        let [x, y, w, h] = bounds;
        let skin = self.skin;
        let p = crate::skin1900::palette();
        crate::skin1900::panel(self.solid, bounds);
        let row = (h - 14.) * 0.25;
        let top = y + 5.;
        let center = x + w * 0.5;
        self.solid.line([center, top + 3.], [center, top + row - 2.], 1., p.edge);
        for (side, label) in [(Pan::Left, skin.choose("左盘给出", "Left offer")),
                              (Pan::Right, skin.choose("右盘索取", "Right request"))] {
            let i = side.index();
            let sign = if totals[i] == 0. { "" } else if side == Pan::Left { "+" } else { "-" };
            let ink = if self.meeting.click_pan == side { p.gold } else { p.ivory };
            skin.tab_label(self.text, &format!("{label} {sign}{:.1}", totals[i]),
                [x + w * 0.5 * i as f32 + 5., top, w * 0.5 - 10., row], ink);
        }
        let net = totals[0] - totals[1];
        let threshold = self.meeting.threshold;
        let scores = format!("{} {net:+.1}   ·   {} {threshold:.1}",
            skin.choose("净分", "Net"), skin.choose("门槛", "Threshold"));
        let status = if accepted {
            skin.choose("当前达标", "Conditions met").to_owned()
        } else if net < threshold {
            let gap = threshold - net;
            let amount = if gap < 0.05 { "<0.05".to_owned() } else { format!("{gap:.1}") };
            format!("{} {amount}", skin.choose("当前未达标 · 仍差", "Conditions unmet · short by"))
        } else {
            skin.choose("分值达标 · 条件未满足", "Score sufficient · conditions unmet").to_owned()
        };
        let note = if !message.is_empty() { message }
        else if self.meeting.balance.is_animating() {
            skin.choose("砝码摆动中 · 以当前计分为准", "Weights settling · use the current score")
        } else {
            skin.choose("上盘条款计分 · 右盘含门槛配重", "Placed terms count · right pan includes threshold")
        };
        let status_ink = if accepted { p.success } else { p.warning };
        let band_y = top + 2. * row + 1.;
        self.solid.rect(x + 8., band_y, w - 16., row - 2., crate::skin1900::alpha(p.shade, 150));
        for left in [x + 8., x + w - 10.] {
            self.solid.rect(left, band_y, 2., row - 2., status_ink);
        }
        for (line, label, ink) in [(1., scores.as_str(), p.ivory),
                (2., status.as_str(), status_ink),
                (3., note, if message.is_empty() { p.muted } else { p.gold })] {
            skin.tab_label(self.text, label, [x + 8., top + line * row, w - 16., row], ink);
        }
        true
    }

    fn polygon(&mut self, points: &[Point], color: Color) {
        match self.instrument {
            InstrumentPass::Start => {
                // The shadow is the first geometry after the condition cards.
                self.instrument();
                self.instrument = InstrumentPass::Casting(Pan::Left);
            }
            InstrumentPass::Casting(pan) => {
                if self.shared_tray_foot(points, pan) {
                    self.tray(pan);
                    self.instrument = InstrumentPass::Chips(pan);
                }
            }
            _ => self.solid.shape(points, color),
        }
    }

    fn line(&mut self, from: Point, to: Point, width: f32, color: Color) {
        match self.instrument {
            InstrumentPass::Casting(_) => {}
            // All left chip motion stays on its side of the spindle. The
            // first stroke on the right starts its shared tray hardware.
            InstrumentPass::Chips(Pan::Left)
                if from[0].min(to[0]) > self.layout.pivot[0] =>
            {
                self.instrument = InstrumentPass::Casting(Pan::Right);
            }
            _ => self.stroke(from, to, width, color),
        }
    }

    fn wash(&mut self, [x, y, w, h]: [f32; 4], top: Color, bottom: Color) {
        if matches!(self.instrument, InstrumentPass::Casting(_)) { return; }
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
            self.instrument = InstrumentPass::Start;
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
        match self.instrument {
            InstrumentPass::Chips(_) | InstrumentPass::Casting(_) => {
                self.instrument = InstrumentPass::Done;
            }
            InstrumentPass::Waiting if self.portraits == 2 => {
                self.right_cards -= 1;
                if self.right_cards == 0 {
                    self.instrument = InstrumentPass::Start;
                }
            }
            _ => {}
        }
        let (font, em) = font_size(size);
        self.skin.text_scaled(self.text, value, font, [end[0], end[1], width], color, size / em, true);
    }
    fn text(&mut self, value: &str, [x, y]: [f32; 2], size: f32, width: f32, color: Color) {
        let (font, em) = font_size(size);
        if self.diplomatic {
            let scale = (size / em).min(((width - 1.) / self.skin.width(value, font).max(1.)).max(0.));
            self.skin.text_scaled(self.text, value, font,
                [x, y + (size - em * scale) * 0.5, width], color, scale, false);
        } else {
            self.skin.text_scaled(self.text, value, font, [x, y, width], color, size / em, false);
        }
    }
}

pub fn meeting_layers(
    size: [u32; 2],
    skin: &Skin,
    meeting: &Meeting,
    accepted: bool,
    message: &str,
    english: bool,
    diplomatic: bool,
    portraits: &[Option<Likeness>; 2],
) -> crate::ui::Layers {
    use crate::ui::Ink;
    let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
    layers[12].1 = Ink::HudText;
    let (solid, text) = layers.split_at_mut(12);
    // Leave the live map visible under the curtain and its darker sidebars.
    let mut curtain = crate::skin1900::palette().face;
    curtain[3] = 153;
    solid[5].0.rect(0., 0., size[0] as f32, size[1] as f32, curtain);
    let mut canvas = HudCanvas {
        solid: &mut solid[6].0,
        text: &mut text[0].0,
        skin,
        meeting,
        diplomatic,
        seat_portraits: diplomatic.then_some(portraits),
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
