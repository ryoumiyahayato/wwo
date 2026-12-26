//! Shared loading strip. Only the native startup dialog uses the hourglass.
use crate::overlay::Mesh;
use std::{f32::consts::PI, sync::LazyLock};
use tiny_skia::{
    Color, FillRule::Winding, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder,
    Pixmap, Point, Rect, SpreadMode, Stroke, Transform,
};

const FLOW: f32 = 1.36;
const TURN: f32 = 0.72;
const CYCLE: f32 = FLOW + TURN;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn color(rgb: u32) -> Color {
    Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255)
}

fn solid(rgb: u32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(rgb));
    paint
}

fn gradient(start: [f32; 2], end: [f32; 2], colors: &[u32]) -> Paint<'static> {
    let stops = colors.iter().enumerate().map(|(i, &rgb)| {
        GradientStop::new(i as f32 / (colors.len() - 1) as f32, color(rgb))
    }).collect();
    let shader = LinearGradient::new(
        Point::from_xy(start[0], start[1]), Point::from_xy(end[0], end[1]),
        stops, SpreadMode::Pad, Transform::identity(),
    ).unwrap();
    Paint { shader, ..Paint::default() }
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() }
}

fn glass() -> Path {
    let mut p = PathBuilder::new();
    p.move_to(-12.7, -17.2);
    for side in [-1., 1.] {
        p.cubic_to(side*12.7, side*9.3, side*10.9, side*7.4, side*3.3, side*2.35);
        p.quad_to(side*0.45, 0., side*3.3, -side*2.35);
        p.cubic_to(side*10.9, -side*7.4, side*12.7, -side*9.3, side*12.7, -side*17.2);
        p.line_to(-side*12.7, -side*17.2);
    }
    p.close();
    p.finish().unwrap()
}

// One bulb, with a narrow opening at the origin. The opposite bulb is its half turn.
fn bulb() -> Path {
    let mut p = PathBuilder::new();
    p.move_to(-11.7, 16.7);
    p.cubic_to(-11.8, 10., -9.4, 7.2, -2.9, 3.25);
    p.quad_to(-0.05, 1.15, -0.83, 0.);
    p.line_to(0.83, 0.);
    p.quad_to(0.05, 1.15, 2.9, 3.25);
    p.cubic_to(9.4, 7.2, 11.8, 10., 11.7, 16.7);
    p.close();
    p.finish().unwrap()
}

// Project equal-area samples onto gravity. The quantile keeps the amount of
// sand fixed while the glass turns and its free surface settles horizontally.
fn level(angle: f32, amount: f32, slope: f32) -> f32 {
    static SAMPLES: LazyLock<Vec<[f32; 2]>> = LazyLock::new(|| {
        let mut mask = Mask::new(72, 51).unwrap();
        mask.fill_path(&bulb(), Winding, false, Transform::from_row(3., 0., 0., 3., 36., 0.));
        mask.data().iter().enumerate().filter(|(_, v)| **v != 0).map(|(i, _)| {
            [((i % 72) as f32 + 0.5 - 36.) / 3., ((i / 72) as f32 + 0.5) / 3.]
        }).collect()
    });
    let (s, c) = angle.sin_cos();
    let mut heights: Vec<_> = SAMPLES.iter().map(|&[x, y]| {
        x*s + y*c - slope * (x*c - y*s).abs()
    }).collect();
    let index = (heights.len() as f32 * 0.57 * amount) as usize;
    *heights.select_nth_unstable_by(index, |a, b| b.total_cmp(a)).1
}

fn reservoir(
    image: &mut Pixmap, world: Transform, chamber: Transform, angle: f32,
    amount: f32, slope: f32, frame: f32,
) {
    if amount <= 0. { return; }
    let mut mask = Mask::new(image.width(), image.height()).unwrap();
    mask.fill_path(&bulb(), Winding, true, chamber);
    let y = level(angle, amount, slope);
    let mut fill = PathBuilder::new();
    fill.move_to(-26., y + 26.*slope);
    fill.line_to(0., y);
    fill.line_to(26., y + 26.*slope);
    fill.line_to(26., 36.);
    fill.line_to(-26., 36.);
    fill.close();
    let fill = fill.finish().unwrap();
    let sand = gradient([0., y], [0., y+10.], &[0xffdd80, 0xf69436, 0xcb4a14, 0x94300f]);
    image.fill_path(&fill, &sand, Winding, world, Some(&mask));
    image.stroke_path(&fill, &solid(0xffedb0), &stroke(0.76), world, Some(&mask));
    mask.intersect_path(&fill, Winding, true, world);
    let mut bright = PathBuilder::new();
    let mut dark = PathBuilder::new();
    for i in 0..92 {
        let x = (i as f32 * 31.854).sin()*12.;
        let h = y + x.abs()*slope + (i as f32*1.72 + frame*0.04) % 13.;
        let specks = if i % 3 == 0 { &mut dark } else { &mut bright };
        specks.push_circle(x, h, 0.22 + (i%4) as f32*0.08);
    }
    for (specks, [r,g,b]) in [(bright, [255,234,191]), (dark, [160,43,13])] {
        let mut glint = Paint::default();
        glint.set_color_rgba8(r, g, b, 187);
        image.fill_path(&specks.finish().unwrap(), &glint, Winding, world, Some(&mask));
    }
}

fn hourglass_image(seconds: f32, scale: f32) -> Option<Pixmap> {
    let radius = (scale * 25.).ceil();
    let side = (radius * 2.) as u32;
    let mut image = Pixmap::new(side, side)?;
    let t = seconds.rem_euclid(2.*CYCLE);
    let frame = (t % CYCLE) * 25.;
    let angle = PI * smooth(((t % CYCLE) - FLOW) / TURN);
    let rotation = |a: f32| {
        let (s, c) = a.sin_cos();
        Transform::from_row(c*scale, s*scale, -s*scale, c*scale, radius, radius)
    };
    let world = rotation(0.);
    let shell = rotation(if t >= CYCLE { angle + PI } else { angle });
    let outline = glass();
    let tint = gradient([-13.,0.], [13.,0.], &[
        0x438694, 0xa9d2d0, 0x447589, 0x1c4e5b, 0x477787, 0x154359, 0x3c7574,
    ]);
    let rim = gradient([-10.,0.], [10.,0.], &[0x95c5c9, 0xfff6cd, 0x5c9d9e]);
    image.fill_path(&outline, &tint, Winding, shell, None);
    image.stroke_path(&outline, &solid(0x0b1014), &stroke(2.3), shell, None);
    image.stroke_path(&outline, &rim, &stroke(1.1), shell, None);

    let upper = 1. - ((frame - 1.) / 29.).clamp(0., 1.);
    let lower = ((frame - 3.) / 29.).clamp(0., 1.);
    let pile = 0.38 * smooth(lower/0.15) * (1. - smooth(angle/0.7));
    reservoir(&mut image, world, rotation(angle+PI), angle+PI, upper, -0.10*smooth(frame/5.), frame);
    reservoir(&mut image, world, rotation(angle), angle, lower, pile, frame);
    let start = ((frame - 30.) * 4. - 3.).max(-3.);
    let end = ((frame - 1.) * 6.).min(16.8);
    if end > start && frame < 34. {
        let stream = Rect::from_xywh(-0.48, start, 0.96, end-start)?;
        image.fill_rect(stream, &solid(0xffab40), world, None);
        let mut grains = PathBuilder::new();
        for i in 0..14 {
            let y = (frame*1.72 + i as f32*2.46) % 20. - 3.;
            if (start..=end).contains(&y) {
                grains.push_circle((i as f32+frame).sin()*0.48, y, if i%2==0 { 0.32 } else { 0.51 });
            }
        }
        if let Some(path) = grains.finish() {
            image.fill_path(&path, &solid(0xffeab1), Winding, world, None);
        }
    }

    // Let the glass tint the sand near each edge, leaving the stream clear.
    let wash = LinearGradient::new(
        Point::from_xy(-12., 0.), Point::from_xy(12., 0.),
        vec![
            GradientStop::new(0., Color::from_rgba8(16,45,68,136)),
            GradientStop::new(0.25, Color::from_rgba8(171,227,239,21)),
            GradientStop::new(0.5, Color::TRANSPARENT),
            GradientStop::new(0.75, Color::from_rgba8(6,19,32,28)),
            GradientStop::new(1., Color::from_rgba8(17,41,52,153)),
        ],
        SpreadMode::Pad, Transform::identity(),
    )?;
    let wash = Paint { shader: wash, ..Paint::default() };
    let interior = bulb();
    let mut inside = Mask::new(side, side)?;
    for end in [shell, shell.pre_scale(-1., -1.)] {
        inside.fill_path(&interior, Winding, true, end);
    }
    image.fill_rect(Rect::from_xywh(-14.,-18.,28.,36.)?, &wash, shell, Some(&inside));
    let mut shine = PathBuilder::new();
    shine.move_to(-10.8, -14.6);
    shine.cubic_to(-10.4, -10.5, -9.2, -9.1, -6.5, -7.3);
    shine.move_to(10.6, -14.7);
    shine.quad_to(10.4, -12.4, 9.4, -11.3);
    let shine = shine.finish()?;
    let metal = gradient([-14.,0.], [14.,0.], &[
        0x8b4417, 0xffe297, 0xa76726, 0xffda84, 0xbc7628, 0xffe5a2, 0x7e3814,
    ]);
    let mut cap = PathBuilder::new();
    cap.move_to(-12.9, -19.3);
    cap.line_to(12.9, -19.3);
    cap.quad_to(13.9, -19.3, 13.9, -18.3);
    cap.line_to(13.9, -17.25);
    cap.quad_to(13.9, -16.25, 12.9, -16.25);
    cap.line_to(-12.9, -16.25);
    cap.quad_to(-13.9, -16.25, -13.9, -17.25);
    cap.line_to(-13.9, -18.3);
    cap.quad_to(-13.9, -19.3, -12.9, -19.3);
    cap.close();
    let cap = cap.finish()?;
    for end in [rotation(angle), rotation(angle+PI)] {
        image.stroke_path(&shine, &solid(0xfffcda), &stroke(0.94), end, None);
        image.fill_path(&cap, &metal, Winding, end, None);
        image.stroke_path(&cap, &solid(0x100f0d), &stroke(0.78), end, None);
        image.fill_rect(Rect::from_xywh(-13., -18.95, 26., 0.54)?, &solid(0xffe8a3), end, None);
        image.fill_rect(Rect::from_xywh(-12.4, -16.78, 24.8, 0.76)?, &solid(0x5e331b), end, None);
    }
    Some(image)
}

pub(crate) fn sweep(
    seconds: f32, [x, y, w, h]: [f32; 4], base: [u8; 3],
    mut rect: impl FnMut(i32, i32, i32, i32, [u8; 4]),
) {
    if w <= 0. || h <= 0. { return; }
    let left = x.round() as i32;
    let top = y.round() as i32;
    let height = h.round().max(1.) as i32;
    let width = w.round() as i32;
    rect(left, top, width, height, [base[0], base[1], base[2], 255]);
    let u = ((seconds / (2.*CYCLE) * 1.45 + 0.25).rem_euclid(1.45) - 0.25) * w;
    let radius = 0.21 * w;
    let start = ((u - radius).floor() as i32).max(0);
    let end = ((u + radius).ceil() as i32).min(width);
    for i in start..end {
        let t = (1. - (i as f32 + 0.5 - u).abs()/radius).max(0.);
        let mut rgb = [0, 0, 0, 255];
        for c in 0..3 {
            let gold = [231.,173.,67.][c];
            let light = [255.,221.,148.][c];
            let hue = gold + (light - gold) * (2.*t - 1.).max(0.);
            rgb[c] = (base[c] as f32 * (1.-t) + hue*t).round() as u8;
        }
        rect(left+i, top, 1, height, rgb);
    }
}

/// Smooth bursts of completed work, including a fully cached opening. The
/// caller advances this only after presenting the previous value. Never move
/// beyond the completed batch, even on a slow frame or a window restore.
#[derive(Default)]
pub(crate) struct Progress {
    shown: f32,
    last: Option<std::time::Instant>,
}

impl Progress {
    pub(crate) fn advance(&mut self, completed: u32) {
        let now = std::time::Instant::now();
        let dt = self.last.replace(now).map_or(1. / 60., |last| now.duration_since(last).as_secs_f32());
        let target = completed.min(99) as f32 / 100.;
        self.shown = self.shown.max(target.min(self.shown + (2. * dt).min(0.03)));
    }

    pub(crate) fn fraction(&self) -> f32 { self.shown }
    pub(crate) fn at_fence(&self) -> bool { self.shown >= 0.99 }
}

// The original 1900 strip keeps its full track while the sweep follows completed work.
pub(crate) fn draw(mesh: &mut Mesh, seconds: f32, [x, y, w, h]: [f32; 4], done: f32) {
    let [r, g, b, _] = crate::skin1900::palette().edge;
    mesh.rect(x, y, w, h, crate::skin1900::palette().line);
    sweep(seconds, [x, y, w * done, h], [r, g, b], |x, y, w, h, rgba| {
        mesh.rect(x as f32, y as f32, w as f32, h as f32, rgba);
    });
}

pub(crate) fn sand_pixels(
    seconds: f32, [cx, cy]: [f32; 2], scale: f32, mut pixel: impl FnMut(i32, i32, [u8; 4]),
) {
    if !seconds.is_finite() || !scale.is_finite() || scale <= 0. { return; }
    let Some(image) = hourglass_image(seconds, scale) else { return; };
    let side = image.width() as usize;
    let left = cx.round() as i32 - side as i32 / 2;
    let top = cy.round() as i32 - side as i32 / 2;
    for (y, row) in image.pixels().chunks_exact(side).enumerate() {
        for (x, p) in row.iter().enumerate() {
            if p.alpha() == 0 { continue; }
            let p = p.demultiply();
            pixel(left+x as i32, top+y as i32, [p.red(), p.green(), p.blue(), p.alpha()]);
        }
    }
}
