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
        let [a, b] = meeting::pan_floor(pan, angle);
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
        let [a, b] = meeting::pan_floor(pan, angle);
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

struct Scene<'a> {
    labels: &'a Labels<'a>,
    meeting: Option<&'a Meeting>,
    accepted: bool,
    message: &'a str,
    english: bool,
}
fn paint<C: Canvas>(b: &Balance, c: &mut C, [x, y, w, h]: Rect, scene: Scene<'_>) {
    if ![x, y, w, h].iter().all(|v| v.is_finite()) || w <= 0. || h <= 0. {
        return;
    }
    let s = (w / DESIGN_SIZE[0]).min(h / DESIGN_SIZE[1]);
    let mut p = Paint {
        c,
        s,
        origin: [
            x + (w - DESIGN_SIZE[0] * s) / 2.,
            y + (h - DESIGN_SIZE[1] * s) / 2.,
        ],
    };
    let tr = |zh, en| if scene.english { en } else { zh };
    let m = scene.meeting;
    let threshold = m.map_or(0., |v| v.threshold);
    let f = b.frame_with_threshold(threshold);
    let glass = [16, 23, 30, 172];
    let quiet = [191, 180, 152, 255];
    let line = alpha(BRASS, 0.59);
    p.rect([22., 22., 1076., 656.], glass);
    // A single glazed screen spans both seats. The upper and lower rails meet the mullions.
    p.wash([22., 22., 1076., 79.], [17, 23, 30, 151], [17, 23, 30, 77]);
    for (a, b) in [
        ([22., 22.], [1098., 22.]),
        ([22., 678.], [1098., 678.]),
        ([22., 22.], [22., 678.]),
        ([1098., 22.], [1098., 678.]),
        ([22., 100.], [1098., 100.]),
        ([22., 407.], [1098., 407.]),
    ] {
        p.line(a, b, 1., line);
    }
    p.text(scene.labels.title, [45., 39.], 32., 650., PAPER);
    p.text(
        tr("接受门槛", "Acceptance threshold"),
        [849., 53.],
        15.,
        121.,
        quiet,
    );
    p.text(&format!("{threshold:.1}"), [982., 42.], 28., 91., GLEAM);
    for x in [268., 852.] {
        for (dx, weight, tint) in [
            (-3., 4., alpha(DARK, 0.22)),
            (0., 1., line),
            (2., 1., alpha(GLEAM, 0.22)),
        ] {
            p.line([x + dx, 101.], [x + dx, 406.], weight, tint);
        }
    }
    for (i, x, label) in [(0, 46., scene.labels.left), (1, 1073., scene.labels.right)] {
        let right = i == 1;
        p.aligned_text(label, [x, 129.], 14., 197., quiet, right);
        if let Some(person) = m.map(|v| &v.people[i]) {
            p.aligned_text(&person.polity, [x, 242.], 17., 194., GLEAM, right);
            p.aligned_text(&person.name, [x, 267.], 26., 199., PAPER, right);
            p.aligned_text(&person.office, [x, 309.], 16., 198., quiet, right);
        }
    }
    let hover = m.and_then(|s| {
        s.dragging()
            .and_then(|_| meeting::pan_at(s.cursor, f.angle))
    });
    instrument(&mut p, b, threshold, hover);
    for (i, pan, x, label) in [
        (0, Pan::Left, 324., tr("给出", "Offer")),
        (1, Pan::Right, 691., tr("索取", "Request")),
    ] {
        p.text(label, [x, 372.], 15., 77., quiet);
        p.text(
            &format!("{:.1}", f.totals[i]),
            [x + 61., 366.],
            22.,
            90.,
            PAPER,
        );
        if m.is_some_and(|v| v.click_pan == pan) {
            p.line([x, 397.], [x + 27., 397.], 1.3, BRASS);
        }
    }
    if let Some(m) = m {
        p.wash(
            [23., 408., 1074., 269.],
            [16, 23, 29, 145],
            [14, 21, 27, 232],
        );
        p.text(
            tr("提案条款", "Proposal terms"),
            [43., 418.],
            20.,
            165.,
            PAPER,
        );
        p.text(
            tr(
                "拖至秤盘，或先选盘再点击条款。再次点击可撤回。",
                "Drag to a pan, or select a pan and click a term. Click again to withdraw.",
            ),
            [227., 424.],
            13.,
            565.,
            quiet,
        );
        p.text(
            tr("对方估值", "Value to recipient"),
            [978., 422.],
            14.,
            97.,
            quiet,
        );
        for kind in ChipKind::ALL {
            let i = kind.index();
            let chip = &m.chips[i];
            let [cx, cy, cw, ch] = m.card_rect(kind);
            let chosen = m.choices()[i];
            let under_cursor = meeting::contains([cx, cy, cw, ch], m.cursor);
            let pigment = [BRASS, CLARET, JADE, SLATE][i];
            p.rect(
                [cx, cy, cw, ch],
                if under_cursor {
                    [73, 63, 48, 178]
                } else {
                    [46, 51, 54, 145]
                },
            );
            p.line([cx, cy + ch], [cx + cw, cy + ch], 0.8, alpha(BRASS, 0.38));
            if chosen.is_some() {
                p.rect([cx, cy, 2., ch], BRASS);
            }
            symbol(&mut p, kind, [cx + 24., cy + 29.], still(kind), 1., 0.69);
            let subtype = if scene.english {
                ["Material", "Promise", "Accord", "Leverage"][i]
            } else {
                ["物质", "期票", "共鸣", "把柄"][i]
            };
            p.text(subtype, [cx + 48., cy + 10.], 14., 81., quiet);
            p.line(
                [cx + 140., cy + 9.],
                [cx + 140., cy + ch - 9.],
                0.9,
                alpha(pigment, 0.7),
            );
            p.text(&chip.label, [cx + 158., cy + 6.], 19., 554., PAPER);
            if let Some(pan) = chosen {
                let label = if pan == Pan::Left {
                    tr("已给出", "Offered")
                } else {
                    tr("已索取", "Requested")
                };
                p.text(label, [cx + 760., cy + 10.], 15., 116., GLEAM);
            }
            p.text(
                &format!("{:.1}", chip.weight),
                [cx + 939., cy + 6.],
                20.,
                88.,
                GLEAM,
            );
        }
        p.line([43., 631.], [1077., 631.], 1., line);
        p.text(tr("返回", "Back"), [52., 647.], 17., 78., quiet);
        let net = f.totals[0] - f.totals[1];
        p.text(
            &format!(
                "{}  {:.1} / {:.1}",
                tr("净估值", "Net value"),
                net,
                threshold
            ),
            [201., 643.],
            20.,
            303.,
            PAPER,
        );
        let status = if !scene.message.is_empty() {
            scene.message
        } else if scene.accepted {
            tr("可成交", "Acceptable")
        } else {
            tr("未达门槛", "Below threshold")
        };
        p.text(
            status,
            [545., 646.],
            16.,
            340.,
            if scene.accepted { GLEAM } else { quiet },
        );
        p.rect(
            meeting::SUBMIT,
            if scene.accepted {
                [115, 87, 48, 210]
            } else {
                [59, 54, 47, 183]
            },
        );
        let [sx, sy, sw, _] = meeting::SUBMIT;
        p.line([sx, sy], [sx + sw, sy], 1., BRASS);
        p.text(
            tr("提交提案", "Submit proposal"),
            [sx + 29., sy + 7.],
            18.,
            sw - 40.,
            PAPER,
        );
        if let Some(kind) = m.dragging() {
            let xx = (m.cursor[0] - 99.).clamp(22., 875.);
            let yy = (m.cursor[1] - 48.).clamp(24., 625.);
            p.rect([xx, yy, 222., 37.], [26, 32, 37, 246]);
            p.line([xx, yy], [xx + 222., yy], 1.5, GLEAM);
            symbol(&mut p, kind, [xx + 21., yy + 27.], still(kind), 1., 0.67);
            p.text(
                &m.chips[kind.index()].label,
                [xx + 43., yy + 8.],
                16.,
                168.,
                PAPER,
            );
        }
    } else {
        for (i, kind) in ChipKind::ALL.into_iter().enumerate() {
            let px = 128. + i as f32 * 270.;
            symbol(&mut p, kind, [px, 515.], still(kind), 1., 1.6);
        }
        for (i, pan) in [Pan::Left, Pan::Right].into_iter().enumerate() {
            if let Some((_, _, c)) = b.chips().filter(|v| v.1 == pan).last() {
                p.text(&c.label, [50. + i as f32 * 540., 581.], 20., 485., PAPER);
            }
        }
    }
}

pub fn draw<C: Canvas>(b: &Balance, c: &mut C, rect: Rect, labels: &Labels<'_>) {
    paint(
        b,
        c,
        rect,
        Scene {
            labels,
            meeting: None,
            accepted: false,
            message: "",
            english: false,
        },
    );
}
pub fn draw_meeting<C: Canvas>(
    m: &Meeting,
    c: &mut C,
    rect: Rect,
    accepted: bool,
    message: &str,
    english: bool,
) {
    let labels = Labels {
        title: &m.subject,
        left: if english {
            "Proposer"
        } else {
            "我方 · 提案人"
        },
        right: if english {
            "Counterparty"
        } else {
            "对方 · 交涉代表"
        },
    };
    paint(
        &m.balance,
        c,
        rect,
        Scene {
            labels: &labels,
            meeting: Some(m),
            accepted,
            message,
            english,
        },
    );
}
