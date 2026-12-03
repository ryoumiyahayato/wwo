//! Instrument geometry in logical pixels. The preview and the native scene share the same canvas.
use super::{
    dynamics::Sample,
    meeting::{self, Meeting, Point, Rect},
    tuning::*,
    Balance, ChipKind, Pan,
};
use std::f32::consts::{PI, TAU};

pub type Color = [u8; 4];
pub trait Canvas {
    fn polygon(&mut self, points: &[Point], color: Color);
    fn line(&mut self, from: Point, to: Point, width: f32, color: Color);
    fn text(&mut self, text: &str, origin: Point, size: f32, width: f32, color: Color);
    fn text_right(&mut self, text: &str, end: Point, size: f32, width: f32, color: Color) {
        let advance: f32 = text
            .chars()
            .map(|c| if c.is_ascii() { size * 0.55 } else { size })
            .sum();
        self.text(
            text,
            [end[0] - advance.min(width), end[1]],
            size,
            width,
            color,
        );
    }
    fn wash(&mut self, [x, y, w, h]: Rect, top: Color, bottom: Color) {
        for i in 0..24 {
            let t = i as f32 / 24.;
            let a = y + h * t;
            let b = y + h * (i + 1) as f32 / 24.;
            self.polygon(
                &[[x, a], [x + w, a], [x + w, b], [x, b]],
                mix(top, bottom, t),
            );
        }
    }
}

const INK: Color = [30, 52, 50, 255];
const DARK: Color = [17, 24, 31, 255];
const PAPER: Color = [241, 234, 211, 255];
const BRASS: Color = [173, 135, 73, 255];
const GLEAM: Color = [237, 211, 146, 255];
const PATINA: Color = [107, 79, 43, 255];
const CLARET: Color = [137, 64, 58, 255];
const JADE: Color = [68, 122, 114, 255];
const MIST: Color = [202, 222, 208, 255];
const SLATE: Color = [66, 80, 90, 255];

fn mix(a: Color, b: Color, t: f32) -> Color {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8)
}
fn alpha(mut c: Color, k: f32) -> Color {
    c[3] = (c[3] as f32 * k.clamp(0., 1.)) as u8;
    c
}

pub struct Labels<'a> {
    pub title: &'a str,
    pub left: &'a str,
    pub right: &'a str,
}
impl Default for Labels<'static> {
    fn default() -> Self {
        Self {
            title: "交涉",
            left: "我方",
            right: "对方",
        }
    }
}

struct Paint<'a, C> {
    c: &'a mut C,
    origin: Point,
    s: f32,
}
impl<C: Canvas> Paint<'_, C> {
    fn at(&self, [x, y]: Point) -> Point {
        [self.origin[0] + x * self.s, self.origin[1] + y * self.s]
    }
    fn poly(&mut self, pts: &[Point], c: Color) {
        self.c
            .polygon(&pts.iter().map(|&p| self.at(p)).collect::<Vec<_>>(), c);
    }
    fn line(&mut self, a: Point, b: Point, w: f32, c: Color) {
        self.c.line(self.at(a), self.at(b), w * self.s, c);
    }
    fn rect(&mut self, [x, y, w, h]: Rect, c: Color) {
        self.poly(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], c);
    }
    fn wash(&mut self, [x, y, w, h]: Rect, a: Color, b: Color) {
        let [x, y] = self.at([x, y]);
        self.c.wash([x, y, w * self.s, h * self.s], a, b);
    }
    fn text(&mut self, v: &str, pt: Point, sz: f32, w: f32, c: Color) {
        self.c.text(v, self.at(pt), sz * self.s, w * self.s, c);
    }
    fn aligned_text(
        &mut self,
        text: &str,
        origin: Point,
        size: f32,
        width: f32,
        color: Color,
        right: bool,
    ) {
        if right {
            self.c
                .text_right(text, self.at(origin), size * self.s, width * self.s, color);
        } else {
            self.text(text, origin, size, width, color);
        }
    }
    fn ellipse(&mut self, [x, y]: Point, [rx, ry]: Point, c: Color) {
        let pts: Vec<_> = (0..80)
            .map(|i| {
                let (s, k) = (TAU * i as f32 / 80.).sin_cos();
                [x + rx * k, y + ry * s]
            })
            .collect();
        self.poly(&pts, c);
    }
    fn arc(&mut self, [x, y]: Point, [rx, ry]: Point, from: f32, to: f32, w: f32, c: Color) {
        let n = ((to - from).abs() * 13.).ceil() as usize;
        let at = |i| {
            let (s, k) = (from + (to - from) * i as f32 / n as f32).sin_cos();
            [x + rx * k, y + ry * s]
        };
        for i in 0..n {
            self.line(at(i), at(i + 1), w, c);
        }
    }
    fn ring(&mut self, pt: Point, r: Point, w: f32, c: Color) {
        self.arc(pt, r, 0., TAU, w, c);
    }
}

fn symbol<C: Canvas>(
    p: &mut Paint<C>,
    kind: ChipKind,
    base: Point,
    s: Sample,
    opacity: f32,
    k: f32,
) {
    let (sn, cs) = s.rotation.sin_cos();
    let at = |x: f32, y: f32| {
        [
            base[0] + k * (s.offset[0] + cs * x - sn * y),
            base[1] + k * (s.offset[1] + sn * x + cs * y),
        ]
    };
    let c = |color| alpha(color, opacity);
    match kind {
        ChipKind::Material => {
            p.ellipse(at(0., -3.), [16. * k, 4. * k], c(PATINA));
            p.ellipse(at(0., -7.), [16. * k, 6. * k], c(BRASS));
            p.ellipse(at(0., -10.), [16. * k, 6. * k], c(GLEAM));
            p.ring(at(0., -10.), [12.5 * k, 3.9 * k], k, c(PATINA));
            p.poly(
                &[at(-3., -10.), at(0., -12.5), at(4., -10.), at(0., -8.)],
                c(PATINA),
            );
            for d in [-12., -8., -4., 0., 4., 8., 12.] {
                p.line(at(d, -6.), at(d, -4.), 0.8 * k, c(GLEAM));
            }
        }
        ChipKind::PowerPromissory => {
            p.poly(
                &[at(-16., -3.), at(9., 0.), at(17., -19.), at(-8., -23.)],
                c(PATINA),
            );
            p.poly(
                &[at(-15., -5.), at(8., -2.), at(16., -21.), at(-8., -25.)],
                c(PAPER),
            );
            p.poly(
                &[at(-15., -5.), at(-4., -13.), at(-8., -25.)],
                c([211, 197, 158, 255]),
            );
            p.line(at(-6., -19.), at(10., -17.), 1. * k, c(BRASS));
            p.line(at(-5., -16.), at(6., -14.), 0.8 * k, c(PATINA));
            if s.sealed {
                p.ellipse(at(5., -8.), [4.5 * k, 4. * k], c(CLARET));
                p.ring(at(5., -8.), [2.5 * k, 2.3 * k], 0.8 * k, c(GLEAM));
            }
            if s.stamp_opacity > 0. {
                let [x, y] = at(5., -8. - s.stamp_height);
                let a = opacity * s.stamp_opacity;
                p.rect([x - 7. * k, y - 5. * k, 14. * k, 5. * k], alpha(BRASS, a));
                p.ellipse([x, y - 13. * k], [4. * k, 9. * k], alpha(CLARET, a));
            }
        }
        ChipKind::IdeologyResonance => {
            let pt = at(0., -12.);
            for i in 0..RIPPLE_COUNT {
                let t = (s.ripple_age - i as f64 * RIPPLE_SPACING_SECONDS) / RIPPLE_SECONDS;
                if (0. ..1.).contains(&t) {
                    let r = (9. + (RIPPLE_RADIUS * 0.7) * t as f32) * k;
                    let a = (1. - t as f32) * (t as f32 * 8.).min(1.) * opacity;
                    p.ring(pt, [r, r * 0.42], 4. * k, alpha(JADE, a * 0.12));
                    p.ring(pt, [r, r * 0.42], 1.2 * k, alpha(JADE, a * 0.72));
                }
            }
            p.ellipse(pt, [14. * k, 14. * k], alpha(MIST, 0.72 * opacity));
            p.ring(pt, [13. * k, 13. * k], 2. * k, c(JADE));
            p.arc(pt, [9. * k, 9. * k], -2.7, 2.3, 2. * k, c(BRASS));
            p.ring(pt, [4. * k, 4. * k], 1.5 * k, c(JADE));
        }
        ChipKind::LeverageThreat => {
            p.poly(&[at(0., -30.), at(-13., -5.), at(2., 0.)], c(SLATE));
            p.poly(&[at(0., -30.), at(2., 0.), at(14., -7.)], c(INK));
            p.line(at(0., -29.), at(2., -1.), 1.25 * k, c(MIST));
            p.line(at(-11., -5.), at(2., -1.), 1.6 * k, c(CLARET));
            if s.flash > 0. {
                p.line(
                    at(-13., -5.),
                    at(0., -30.),
                    3. * k,
                    alpha(CLARET, s.flash * opacity),
                );
            }
        }
    }
}

fn instrument<C: Canvas>(p: &mut Paint<C>, balance: &Balance, threshold: f64, hover: Option<Pan>) {
    let angle = balance.frame_with_threshold(threshold).angle;
    let [x, y] = PIVOT;
    p.ellipse([x, 390.], [94., 7.], alpha(INK, 0.11));
    p.ellipse([x, y], [82., 81.], [37, 39, 39, 201]);
    p.arc([x, y], [76., 76.], PI, TAU, 1.3, BRASS);
    p.arc([x, y], [70., 70.], PI, TAU, 0.8, alpha(BRASS, 0.85));
    if threshold > 0. {
        let center = 1.5 * PI;
        p.arc([x, y], [79., 79.], center - 1.02, center, 2.4, JADE);
        p.arc(
            [x, y],
            [79., 79.],
            center,
            center + 1.02,
            2.4,
            alpha(CLARET, 0.72),
        );
    }
    for i in -12..=12 {
        let a = i as f32 * 0.085;
        let pt = |r: f32| [x + a.sin() * r, y - a.cos() * r];
        p.line(
            pt(if i % 4 == 0 { 59. } else { 66. }),
            pt(72.),
            if i % 4 == 0 { 1.8 } else { 0.9 },
            if i == 0 { CLARET } else { BRASS },
        );
    }
    let needle = angle / MAX_TILT_RADIANS;
    p.poly(
        &[
            [x - 3., y],
            [x + 70. * needle.sin(), y - 70. * needle.cos()],
            [x + 3., y],
        ],
        CLARET,
    );
    p.poly(
        &[[x - 4., y], [x + 4., y], [x + 11., 371.], [x - 11., 371.]],
        PATINA,
    );
    p.poly(
        &[[x - 2., y], [x + 2., y], [x + 2., 370.], [x - 6., 370.]],
        GLEAM,
    );
    for (yy, rr) in [(240., 7.), (250., 8.), (347., 12.), (356., 15.)] {
        p.ellipse([x, yy], [rr, 2.8], PATINA);
        p.ellipse([x, yy - 1.3], [rr, 1.9], GLEAM);
    }
    p.ellipse([x, 370.], [24., 5.], BRASS);
    p.poly(
        &[
            [x - 24., 370.],
            [x + 24., 370.],
            [x + 63., 382.],
            [x - 63., 382.],
        ],
        PATINA,
    );
    p.wash([x - 68., 382., 136., 7.], GLEAM, PATINA);
    let anchors = [Pan::Left, Pan::Right].map(|pan| {
        let [a, b] = meeting::instrument_pan_floor(pan, angle);
        [a, b - CHAIN_LENGTH]
    });
    p.line(anchors[0], anchors[1], 7., PATINA);
    p.line(
        [anchors[0][0], anchors[0][1] - 2.],
        [anchors[1][0], anchors[1][1] - 2.],
        2.,
        GLEAM,
    );
    p.ellipse(PIVOT, [9., 9.], PATINA);
    p.ellipse(PIVOT, [6., 6.], GLEAM);
    p.ellipse(PIVOT, [2.3, 2.3], INK);
    for pan in [Pan::Left, Pan::Right] {
        let [a, b] = meeting::instrument_pan_floor(pan, angle);
        let top = b - CHAIN_LENGTH;
        if hover == Some(pan) {
            for (r, w, op) in [(90., 7., 0.14), (83., 3., 0.45), (79., 1.8, 0.98)] {
                p.ring([a, b + 2.], [r, 23.], w, alpha(JADE, op));
            }
        }
        p.ring([a, top + 2.], [4.8, 5.3], 2., BRASS);
        for d in [-70., 0., 70.] {
            p.line(
                [a, top + 6.],
                [a + d, b - 1.],
                if d == 0. { 0.8 } else { 1.6 },
                if d == 0. { alpha(PATINA, 0.4) } else { BRASS },
            );
        }
        p.ellipse([a, b], [74., 9.], PATINA);
        let bowl: Vec<_> = (0..=48)
            .map(|i| {
                let (s, c) = (PI * i as f32 / 48.).sin_cos();
                [a + 72. * c, b + 14. * s]
            })
            .collect();
        p.poly(&bowl, BRASS);
        p.arc([a, b], [72., 14.], 0., PI, 1.6, PATINA);
        p.arc([a, b], [64., 10.], 0.15, PI - 0.15, 1., alpha(GLEAM, 0.75));
        p.ellipse([a, b - 1.], [73., 7.], GLEAM);
        p.ellipse([a, b - 1.], [68., 4.5], BRASS);
        p.ellipse([a, b + 14.], [4., 3.], PATINA);
        for e in balance.entries.iter().filter(|e| e.pan == pan) {
            let (sample, op) = e.pose(balance.reduced_motion);
            let bx = a + [0., -34., 34.][e.slot % 3];
            let by = b - 3. - (e.slot / 3) as f32 * 15.;
            if sample.flash > 0. {
                p.arc(
                    [a, b],
                    [73., 8.],
                    0.,
                    PI,
                    2.8,
                    alpha(
                        if e.chip.kind == ChipKind::LeverageThreat {
                            CLARET
                        } else {
                            GLEAM
                        },
                        sample.flash * op,
                    ),
                );
            }
            symbol(p, e.chip.kind, [bx, by], sample, op, 0.92);
        }
    }
}

fn still(kind: ChipKind) -> Sample {
    super::dynamics::sample(kind, super::dynamics::duration(kind))
}

fn paint<C: Canvas>(c: &mut C, [x, y, w, h]: Rect) -> Option<Paint<'_, C>> {
    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0. || h <= 0. {
        return None;
    }
    let s = (w / DESIGN_SIZE[0]).min(h / DESIGN_SIZE[1]);
    Some(Paint { c, s, origin: [
        x + (w - DESIGN_SIZE[0] * s) / 2.,
        y + (h - DESIGN_SIZE[1] * s) / 2.,
    ] })
}

pub fn draw<C: Canvas>(b: &Balance, c: &mut C, rect: Rect, labels: &Labels<'_>) {
    let Some(mut p) = paint(c, rect) else { return; };
    let quiet = [191, 180, 152, 255];
    let rule = alpha(BRASS, 0.59);
    p.rect([22., 22., 1076., 656.], [16, 23, 30, 172]);
    p.wash([22., 22., 1076., 79.], [17, 23, 30, 151], [17, 23, 30, 77]);
    for y in [22., 100., 407., 678.] {
        p.line([22., y], [1098., y], 1., rule);
    }
    for x in [22., 1098.] { p.line([x, 22.], [x, 678.], 1., rule); }
    for x in [268., 852.] {
        for (dx, weight, tint) in [(-3., 4., alpha(DARK, 0.22)), (0., 1., rule), (2., 1., alpha(GLEAM, 0.22))] {
            p.line([x + dx, 101.], [x + dx, 406.], weight, tint);
        }
    }
    p.text(labels.title, [45., 39.], 32., 650., PAPER);
    p.text("接受门槛", [849., 53.], 15., 121., quiet);
    p.text("0.0", [982., 42.], 28., 91., GLEAM);
    p.text(labels.left, [46., 129.], 14., 197., quiet);
    p.aligned_text(labels.right, [1073., 129.], 14., 197., quiet, true);
    instrument(&mut p, b, 0., None);
    for (i, x, label) in [(0, 324., "给出"), (1, 691., "索取")] {
        p.text(label, [x, 372.], 15., 77., quiet);
        p.text(&format!("{:.1}", b.frame_with_threshold(0.).totals[i]), [x + 61., 366.], 22., 90., PAPER);
    }
    for (i, kind) in ChipKind::ALL.into_iter().enumerate() {
        symbol(&mut p, kind, [128. + i as f32 * 270., 515.], still(kind), 1., 1.6);
    }
    for (i, pan) in [Pan::Left, Pan::Right].into_iter().enumerate() {
        if let Some((_, _, chip)) = b.chips().filter(|entry| entry.1 == pan).last() {
            p.text(&chip.label, [50. + i as f32 * 540., 581.], 20., 485., PAPER);
        }
    }
}

fn engraving<C: Canvas>(p: &mut Paint<C>, [x, y]: Point, facing_right: bool) {
    let facing = if facing_right { 1. } else { -1. };
    let point = |[dx, dy]: Point| [x + facing * dx, y + dy];
    let poly = |p: &mut Paint<C>, points: &[Point], color| {
        p.poly(&points.iter().copied().map(point).collect::<Vec<_>>(), color);
    };
    let shadow = [114, 113, 100, 102];
    let face = [171, 163, 142, 105];
    let lapel = [175, 155, 120, 130];
    p.ellipse([x, y + 4.], [87., 100.], [26, 31, 35, 118]);
    p.ring([x, y + 4.], [87., 100.], 0.9, [183, 151, 96, 99]);
    p.ring([x, y + 4.], [82., 95.], 0.65, [183, 151, 96, 75]);
    poly(p, &[[-66., 70.], [-60., 45.], [-40., 31.], [-15., 21.],
        [19., 21.], [46., 32.], [65., 47.], [68., 70.], [46., 84.], [-43., 84.]], shadow);
    poly(p, &[[-18., 5.], [16., 5.], [18., 27.], [3., 41.], [-16., 29.]], face);
    p.ellipse(point([-5., -29.]), [29., 40.], shadow);
    poly(p, &[[-18., -53.], [4., -59.], [22., -48.], [26., -31.], [34., -19.],
        [26., -14.], [25., -1.], [16., 11.], [0., 15.], [-14., 5.], [-25., -12.], [-25., -36.]], face);
    poly(p, &[[-25., -53.], [-8., -68.], [11., -66.], [22., -56.],
        [13., -47.], [-5., -45.], [-19., -27.], [-28., -31.]], shadow);
    poly(p, &[[-15., 23.], [0., 36.], [-15., 51.], [-25., 34.]], lapel);
    poly(p, &[[2., 36.], [18., 22.], [29., 32.], [18., 49.]], lapel);
    poly(p, &[[-5., 38.], [9., 38.], [12., 67.], [-2., 78.], [-8., 70.]], [81, 63, 53, 147]);
    for (a, b) in [
        ([-49., 46.], [-28., 37.]), ([-53., 54.], [-33., 46.]), ([-57., 62.], [-37., 54.]),
        ([39., 43.], [53., 49.]), ([34., 50.], [55., 57.]), ([30., 58.], [57., 65.]),
        ([-13., -37.], [14., -40.]), ([-17., -31.], [9., -34.]), ([13., -28.], [22., -29.]),
    ] {
        p.line(point(a), point(b), 0.8, [220, 201, 161, 69]);
    }
}

fn gold_button<C: Canvas>(p: &mut Paint<C>, rect: Rect, label: &str, highlighted: bool) {
    let [x, y, w, h] = rect;
    let top = if highlighted { [116, 87, 47, 230] } else { [29, 38, 45, 234] };
    p.wash(rect, top, [13, 21, 29, 239]);
    for inset in [0., 3.] {
        let [l, t, r, b] = [x + inset, y + inset, x + w - inset, y + h - inset];
        let color = if inset == 0. { BRASS } else { alpha(GLEAM, 0.45) };
        for (a, b) in [([l, t], [r, t]), ([r, t], [r, b]), ([r, b], [l, b]), ([l, b], [l, t])] {
            p.line(a, b, 0.95, color);
        }
    }
    p.text(label, [x + 16., y + 9.], 19., w - 32., PAPER);
}

pub fn draw_meeting<C: Canvas>(
    m: &Meeting, c: &mut C, rect: Rect, accepted: bool, message: &str, english: bool,
) {
    let Some(mut p) = paint(c, rect) else { return; };
    let tr = |zh, en| if english { en } else { zh };
    let quiet = [199, 187, 158, 255];
    let gold = alpha(BRASS, 0.64);
    let frame = m.frame();

    p.wash([0., 0., 1120., 104.], [15, 23, 30, 150], [18, 24, 29, 22]);
    p.text(tr("外交谈判", "Negotiation"), [34., 23.], 30., 475., PAPER);
    p.text(&m.subject, [34., 64.], 18., 545., GLEAM);
    p.aligned_text(&format!("{}  {:.1}", tr("接受门槛", "Acceptance threshold"), m.threshold),
        [1086., 42.], 20., 310., GLEAM, true);
    for y in [97., 100., 612., 615.] {
        p.line([34., y], [1086., y], 0.85, gold);
    }
    for x in [277., 843.] {
        p.line([x, 113.], [x, 597.], 0.8, gold);
    }

    for (i, right, x, center) in [(0, false, 42., 148.), (1, true, 1078., 972.)] {
        let person = &m.people[i];
        engraving(&mut p, [center, 242.], !right);
        let name_x = if right { x - 75. } else { x + 75. };
        p.aligned_text(if right { tr("对方代表", "Counterparty") } else { tr("我方代表", "Proposer") },
            [name_x, 114.], 16., 149., GLEAM, right);
        p.aligned_text(&person.polity, [name_x, 137.], 14., 149., quiet, right);
        p.aligned_text(&person.name, [x, 297.], 24., 215., PAPER, right);
        p.aligned_text(&person.office, [x, 325.], 15., 215., quiet, right);
    }

    let hover = m.dragging().and_then(|_| meeting::pan_at(m.cursor, frame.angle));
    let origin = p.at(meeting::INSTRUMENT_OFFSET);
    let mut stage = Paint { c: &mut *p.c, origin, s: p.s * meeting::INSTRUMENT_SCALE };
    instrument(&mut stage, &m.balance, m.threshold, hover);
    for (i, pan, x, label) in [
        (0, Pan::Left, 342., tr("我方给出", "Our offer")),
        (1, Pan::Right, 648., tr("对方诉求", "Their request")),
    ] {
        p.text(label, [x, 493.], 15., 120., quiet);
        p.text(&format!("{:.1}", frame.totals[i]), [x, 520.], 25., 124., PAPER);
        if m.click_pan == pan {
            p.line([x, 551.], [x + 80., 551.], 1.5, BRASS);
        }
    }
    let delta = frame.totals[0] - frame.totals[1];
    let bias = if delta > 0.05 { tr("偏向我方", "Our pan is heavier") }
        else if delta < -0.05 { tr("偏向对方", "Their pan is heavier") }
        else { tr("双方持平", "Pans balanced") };
    p.text(&format!("{}  {delta:+.1}", tr("倾向差值", "Weight difference")),
        [467., 493.], 17., 164., GLEAM);
    p.text(bias, [467., 520.], 15., 164., PAPER);
    p.text(tr("拖动筹码到秤盘，或选中秤盘后点击条款", "Drag offers to a pan, or select a pan and click a term"),
        [342., 566.], 14., 450., quiet);

    p.text(tr("我方筹码 · 条件与把柄", "Our terms and leverage"), [34., 347.], 16., 228., GLEAM);
    p.text(tr("对方诉求 · 条款估值", "Counterparty requests and values"), [858., 347.], 16., 228., GLEAM);
    let choices = m.choices();
    for kind in ChipKind::ALL {
        let i = kind.index();
        let chip = &m.chips[i];
        let area @ [x, y, w, h] = m.card_rect(kind);
        let status = match choices[i] {
            Some(Pan::Left) => tr("我方已给出", "Offered"),
            Some(Pan::Right) => tr("对方盘 · 已索取", "Requested"),
            None => tr("待议", "Unplaced"),
        };
        p.rect(area, if meeting::contains(area, m.cursor) { [76, 62, 41, 207] } else { [22, 34, 43, 181] });
        let marker = [BRASS, CLARET, JADE, SLATE][i];
        p.line([x, y], [x + w, y], 0.85, gold);
        p.line([x, y], [x, y + h], 1.6, marker);
        symbol(&mut p, kind, [x + 22., y + 32.], still(kind), 1., 0.65);
        p.text(&chip.label, [x + 42., y + 3.], 15., w - 51., PAPER);
        p.text(status, [x + 42., y + 24.], 12., 130., quiet);

        if choices[i] == Some(Pan::Left) { continue; }
        let [rx, ry] = [858., 376. + 52. * i as f32];
        p.rect([rx, ry, 228., h], if choices[i] == Some(Pan::Right) { [65, 53, 35, 215] } else { [22, 34, 43, 166] });
        p.line([rx, ry], [rx + 228., ry], 0.85, gold);
        p.text(&chip.label, [rx + 10., ry + 3.], 15., 205., PAPER);
        p.text(status, [rx + 10., ry + 23.], 12., 140., quiet);
        p.aligned_text(&format!("{:.1}", chip.weight), [rx + 215., ry + 21.], 16., 65., GLEAM, true);
    }

    let status = if !message.is_empty() { message }
        else if accepted { tr("可成交", "Acceptable") }
        else { tr("未达门槛", "Below threshold") };
    p.text(status, [647., 646.], 16., 243., if accepted { GLEAM } else { quiet });
    gold_button(&mut p, meeting::BACK, tr("取消", "Cancel"), false);
    gold_button(&mut p, meeting::RESET, tr("重置", "Reset"), false);
    gold_button(&mut p, meeting::SUBMIT, tr("提交提案", "Submit proposal"), accepted);
    if let Some(kind) = m.dragging() {
        let [x, y] = [(m.cursor[0] - 92.).clamp(0., 904.), (m.cursor[1] - 45.).clamp(0., 655.)];
        p.rect([x, y, 216., 35.], [26, 32, 37, 246]);
        p.line([x, y], [x + 216., y], 1.2, GLEAM);
        symbol(&mut p, kind, [x + 20., y + 26.], still(kind), 1., 0.62);
        p.text(&m.chips[kind.index()].label, [x + 39., y + 8.], 15., 168., PAPER);
    }
}
