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
const DARK: Color = [27, 47, 45, 255];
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
            title: "屏风会谈",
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

/// An inward-facing profile in an etched oval. Smooth horizontal sections describe the
/// brow, nose, lips and collar without relying on a portrait or inventing a likeness.
fn cameo<C: Canvas>(p: &mut Paint<C>, x: f32, y: f32, side: f32, glass: Color) {
    p.ellipse([x, y], [51., 62.], mix(glass, PAPER, 0.40));
    p.ring([x, y], [54., 65.], 0.9, alpha(PATINA, 0.58));
    p.ring([x, y], [49., 60.], 0.8, alpha(BRASS, 0.7));
    let cuts = [
        (-43., -6., 2.),
        (-40., -15., 12.),
        (-34., -22., 17.),
        (-25., -25., 19.),
        (-18., -25., 20.),
        (-13., -24., 18.),
        (-10., -24., 19.),
        (-5., -23., 25.),
        (-2., -22., 25.),
        (0., -20., 20.),
        (3., -18., 21.),
        (5., -15., 19.),
        (7., -12., 20.),
        (12., -11., 17.),
        (14., -11., 10.),
        (18., -12., 8.),
        (23., -15., 9.),
        (28., -26., 17.),
        (33., -33., 23.),
        (38., -32., 29.),
        (44., -26., 29.),
        (50., -17., 22.),
        (54., -4., 9.),
    ];
    let pt = |dx: f32, dy: f32| [x + side * dx, y + dy];
    for row in cuts.windows(2) {
        let [(a, l, r), (b, ll, rr)] = [row[0], row[1]];
        p.poly(
            &[pt(l, a), pt(r, a), pt(rr, b), pt(ll, b)],
            mix(INK, glass, 0.17),
        );
    }
    p.poly(
        &[pt(-13., 21.), pt(8., 16.), pt(11., 25.), pt(2., 32.)],
        mix(glass, PAPER, 0.37),
    );
    p.poly(
        &[pt(-16., 23.), pt(1., 33.), pt(-6., 46.), pt(-27., 31.)],
        mix(INK, glass, 0.36),
    );
    p.line(pt(-26., 30.), pt(-6., 46.), 1., alpha(GLEAM, 0.64));
    p.line(pt(12., -15.), pt(17., -16.), 1.4, glass);
    p.arc(pt(-7., -5.), [3., 5.], 1., 4.8, 0.8, alpha(glass, 0.8));
}

fn screen<C: Canvas>(
    p: &mut Paint<C>,
    x: f32,
    side: f32,
    glass: Color,
    label: &str,
    name: &str,
    office: &str,
) {
    let y = 140.;
    let w = 218.;
    // Backlit glazing, softened outer edges, etched fanlight and two brass glazing bars.
    for n in (1..=5).rev() {
        let d = n as f32 * 2.;
        p.rect([x - d, y + 46., w + 2. * d, 208.], alpha(INK, 0.016));
        p.ellipse(
            [x + w / 2., y + 46.],
            [w / 2. + d, 41. + d],
            alpha(INK, 0.016),
        );
    }
    p.ellipse(
        [x + w / 2., y + 46.],
        [w / 2., 42.],
        alpha(mix(glass, PAPER, 0.35), 0.82),
    );
    // Soft vertical reflections behind translucent glazing.
    for width in [24., 16., 9.] {
        p.rect(
            [x + 43. - width / 2., y + 47., width, 197.],
            alpha(INK, 0.055),
        );
        p.rect(
            [x + w - 46. - width / 2., y + 47., width, 197.],
            alpha(PAPER, 0.24),
        );
    }
    p.wash(
        [x, y + 46., w, 209.],
        alpha(mix(glass, PAPER, 0.35), 0.65),
        alpha(glass, 0.81),
    );
    p.arc([x + w / 2., y + 46.], [w / 2., 42.], PI, TAU, 1.8, BRASS);
    p.arc(
        [x + w / 2., y + 46.],
        [w / 2. - 5., 37.],
        PI,
        TAU,
        0.8,
        alpha(PATINA, 0.6),
    );
    for dx in [0., 18., w - 18., w] {
        p.line(
            [x + dx, y + 46.],
            [x + dx, y + 255.],
            1.5,
            alpha(PATINA, 0.7),
        );
        p.line(
            [x + dx + 1.4, y + 46.],
            [x + dx + 1.4, y + 255.],
            0.9,
            alpha(PAPER, 0.8),
        );
    }
    for i in 0..6 {
        let a = PI + PI * (i as f32 + 0.5) / 6.;
        p.line(
            [x + w / 2., y + 50.],
            [
                x + w / 2. + (w / 2. - 7.) * a.cos(),
                y + 46. + 34. * a.sin(),
            ],
            0.65,
            alpha(BRASS, 0.42),
        );
    }
    p.poly(
        &[
            [x + 28., y + 47.],
            [x + 67., y + 47.],
            [x + 22., y + 197.],
            [x + 22., y + 81.],
        ],
        alpha(PAPER, 0.22),
    );
    cameo(p, x + w / 2., y + 112., side, glass);
    p.rect([x + 2., y + 183., w - 4., 71.], alpha(PAPER, 0.65));
    p.line([x + 3., y + 183.], [x + w - 3., y + 183.], 1., BRASS);
    p.text(label, [x + 17., y + 189.], 12., 190., PATINA);
    p.text(name, [x + 16., y + 205.], 21., w - 32., INK);
    p.text(office, [x + 17., y + 234.], 13., w - 33., INK);
    p.line([x, y + 255.], [x + w, y + 255.], 2., BRASS);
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
    p.ellipse([x, y], [82., 81.], alpha(PAPER, 0.80));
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
            if i == 0 { CLARET } else { PATINA },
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
    p.wash([0., 0., 1120., 700.], DARK, [45, 63, 55, 255]);
    p.wash([12., 12., 1096., 676.], PAPER, [221, 210, 181, 255]);
    p.wash([18., 18., 1084., 69.], [53, 78, 72, 255], DARK);
    p.text(scene.labels.title, [36., 29.], 31., 310., PAPER);
    p.text(
        m.map_or("", |v| v.subject.as_str()),
        [354., 37.],
        22.,
        540.,
        PAPER,
    );
    p.line([328., 33.], [328., 70.], 1., BRASS);
    p.line([21., 90.], [1099., 90.], 1., BRASS);
    p.wash(
        [20., 94., 1080., 322.],
        [228, 225, 202, 255],
        [206, 203, 175, 255],
    );
    // Washes behind the glass soften its silhouette and catch the central light.
    for i in 0..10 {
        let q = i as f32 / 10.;
        p.ellipse(
            [560., 256.],
            [370. - q * 200., 156. - q * 62.],
            alpha(PAPER, 0.075),
        );
    }
    for (i, (px, side, glass, label)) in [
        (38., 1., [168, 192, 181, 255], scene.labels.left),
        (864., -1., [190, 184, 162, 255], scene.labels.right),
    ]
    .into_iter()
    .enumerate()
    {
        let person = m.map(|s| &s.people[i]);
        screen(
            &mut p,
            px,
            side,
            glass,
            label,
            person.map_or("", |u| u.name.as_str()),
            person.map_or("", |u| u.office.as_str()),
        );
    }
    p.text(tr("成交刻度", "Agreement"), [526., 106.], 15., 95., PATINA);
    let hover = m.and_then(|s| {
        s.dragging()
            .and_then(|_| meeting::pan_at(s.cursor, f.angle))
    });
    instrument(&mut p, b, threshold, hover);
    p.text(tr("给出", "Offered"), [325., 376.], 14., 90., INK);
    p.text(&format!("{:.1}", f.totals[0]), [386., 371.], 22., 79., INK);
    p.text(tr("索取", "Requested"), [669., 376.], 14., 85., INK);
    p.text(&format!("{:.1}", f.totals[1]), [750., 371.], 22., 70., INK);
    if let Some(m) = m {
        p.wash([20., 418., 1080., 203.], [55, 78, 70, 255], DARK);
        p.text(tr("交涉条件", "Terms"), [35., 432.], 23., 182., PAPER);
        p.text(
            tr(
                "拖至左盘给出，右盘索取。点击已上盘的条件可撤回。",
                "Drag to offer or request. Click a placed term to withdraw.",
            ),
            [210., 438.],
            15.,
            610.,
            MIST,
        );
        p.text(
            &format!("{}  {:.1}", tr("接受门槛", "Threshold"), threshold),
            [893., 432.],
            19.,
            193.,
            GLEAM,
        );
        for kind in ChipKind::ALL {
            let i = kind.index();
            let chip = &m.chips[i];
            let [cx, cy, cw, ch] = m.card_rect(kind);
            let chosen = m.choices()[i];
            let pigment = [BRASS, CLARET, JADE, SLATE][i];
            p.wash([cx, cy, cw, ch], PAPER, [222, 216, 192, 255]);
            p.rect([cx, cy, 4., ch], pigment);
            p.ellipse([cx + 31., cy + 26.], [20., 20.], alpha(pigment, 0.13));
            symbol(&mut p, kind, [cx + 31., cy + 35.], still(kind), 1., 0.9);
            let name = if scene.english {
                ["Material", "Promissory power", "Resonance", "Leverage"][i]
            } else {
                ["物质筹码", "权力的期票", "理念的共鸣", "威胁的把柄"][i]
            };
            p.text(name, [cx + 61., cy + 4.], 19., 180., INK);
            p.text(&chip.label, [cx + 62., cy + 30.], 13., 250., PATINA);
            p.text(
                &format!("{:.1}", chip.weight),
                [cx + 325., cy + 13.],
                20.,
                77.,
                INK,
            );
            for (j, (pan, name)) in [(Pan::Left, tr("左", "L")), (Pan::Right, tr("右", "R"))]
                .into_iter()
                .enumerate()
            {
                let ax = cx + cw - 94. + j as f32 * 47.;
                if chosen == Some(pan) {
                    p.rect([ax + 3., cy + 7., 40., ch - 14.], JADE);
                }
                p.line([ax, cy + 9.], [ax, cy + ch - 9.], 1., alpha(BRASS, 0.5));
                p.text(
                    name,
                    [ax + 14., cy + 14.],
                    17.,
                    28.,
                    if chosen == Some(pan) { PAPER } else { INK },
                );
            }
        }
        p.rect([20., 621., 1080., 62.], [222, 212, 185, 255]);
        p.rect(meeting::BACK, alpha(BRASS, 0.17));
        p.text(tr("返回", "Back"), [53., 649.], 17., 80., INK);
        let net = f.totals[0] - f.totals[1];
        p.text(
            &format!(
                "{}  {:.1}  /  {:.1}",
                tr("净估值", "Net offer"),
                net,
                threshold
            ),
            [166., 646.],
            20.,
            303.,
            INK,
        );
        let status = if !scene.message.is_empty() {
            scene.message
        } else if scene.accepted {
            tr("对方可接受", "Acceptable")
        } else {
            tr("条件尚未满足", "Terms unmet")
        };
        p.text(
            status,
            [470., 648.],
            16.,
            429.,
            if scene.accepted { JADE } else { CLARET },
        );
        p.rect(meeting::SUBMIT, if scene.accepted { JADE } else { DARK });
        p.text(
            tr("提交提案", "Submit offer"),
            [940., 647.],
            20.,
            140.,
            PAPER,
        );
        if let Some(kind) = m.dragging() {
            let [a, b] = m.cursor;
            let xx = (a - 68.).clamp(20., 940.);
            let yy = (b - 53.).clamp(15., 627.);
            p.rect([xx + 2., yy + 3., 144., 40.], alpha(INK, 0.24));
            p.rect([xx, yy, 144., 40.], DARK);
            p.line([xx, yy], [xx + 144., yy], 2., GLEAM);
            symbol(&mut p, kind, [xx + 23., yy + 31.], still(kind), 1., 0.74);
            let label = match hover {
                Some(Pan::Left) => tr("放入左盘", "Offer"),
                Some(Pan::Right) => tr("放入右盘", "Request"),
                None => tr("拖至秤盘", "Place on pan"),
            };
            p.text(label, [xx + 46., yy + 10.], 16., 94., PAPER);
        }
    } else {
        for (i, kind) in ChipKind::ALL.into_iter().enumerate() {
            let px = 128. + i as f32 * 270.;
            symbol(&mut p, kind, [px, 515.], still(kind), 1., 1.6);
        }
        for (i, pan) in [Pan::Left, Pan::Right].into_iter().enumerate() {
            if let Some((_, _, c)) = b.chips().filter(|v| v.1 == pan).last() {
                p.text(&c.label, [50. + i as f32 * 540., 581.], 20., 485., INK);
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
        title: if english {
            "Negotiation"
        } else {
            "屏风会谈"
        },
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
