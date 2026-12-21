//! Shared chrome. Both styles live on the same immutable sheet; changing the
//! selection only changes UVs and vertex colours on the UI thread.
use crate::overlay::Mesh;
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Staff,
    Walnut,
}
impl Style {
    pub fn id(self) -> &'static str {
        match self {
            Self::Staff => "staff",
            Self::Walnut => "walnut",
        }
    }
    pub fn from_id(s: &str) -> Self {
        if s.trim_matches('"') == "walnut" {
            Self::Walnut
        } else {
            Self::default()
        }
    }
}
thread_local! { static STYLE:Cell<Style>=Cell::new(Style::default()); }
pub fn current() -> Style {
    STYLE.with(Cell::get)
}
pub fn select(v: Style) {
    STYLE.with(|s| s.set(v));
}

type Color = [u8; 4];
type Rect = [f32; 4];
#[derive(Clone, Copy)]
pub struct Palette {
    pub walnut: bool,
    pub face: Color,
    pub shade: Color,
    pub raised: Color,
    pub accent: Color,
    pub gold: Color,
    pub edge: Color,
    pub ivory: Color,
    pub muted: Color,
    pub line: Color,
}
pub fn palette() -> Palette {
    match current() {
        Style::Staff => Palette {
            walnut: false,
            face: [32, 33, 34, 255],
            shade: [19, 20, 21, 255],
            raised: [55, 56, 56, 255],
            accent: [99, 77, 46, 255],
            gold: [234, 205, 147, 255],
            edge: [164, 139, 94, 255],
            ivory: [247, 238, 214, 255],
            muted: [203, 192, 169, 255],
            line: [103, 91, 71, 255],
        },
        Style::Walnut => Palette {
            walnut: true,
            face: [61, 27, 16, 255],
            shade: [36, 13, 8, 255],
            raised: [100, 48, 24, 255],
            accent: [139, 42, 27, 255],
            gold: [255, 211, 127, 255],
            edge: [190, 123, 56, 255],
            ivory: [255, 235, 201, 255],
            muted: [222, 183, 143, 255],
            line: [128, 73, 37, 255],
        },
    }
}

// hud.wgsl reserves [4,5]² for the chrome sheet in solid UI batches.
fn art(m: &mut Mesh, area: Rect, [x, y, r, b]: Rect) {
    m.image(
        area,
        [4. + x / 1024., 4. + y / 576., 4. + r / 1024., 4. + b / 576.],
        [255; 4],
    );
}
pub fn emblem(m: &mut Mesh, style: Style, cx: f32, bottom: f32, width: f32, reveal: f32) {
    let y = if style == Style::Walnut { 288. } else { 0. };
    let h = width * reveal;
    art(
        m,
        [cx - width * 0.5, bottom - h, width, h],
        [608.5, y + 0.5, 895.5, y + 0.5 + 287. * reveal],
    );
}
pub fn loading_train(m: &mut Mesh, area: Rect) {
    art(m, area, [896.5, 0.5, 1023.5, 127.5]);
}
pub fn cover(m: &mut Mesh, area: Rect) {
    let x = if palette().walnut { 304. } else { 0. };
    art(m, area, [x + 0.5, 0.5, x + 303.5, 455.5]);
}
pub fn panel(m: &mut Mesh, area @ [x, y, w, h]: Rect) {
    if w <= 0. || h <= 0. {
        return;
    }
    let p = palette();
    if w.min(h) < 60. {
        button(m, area, false, true);
        return;
    }
    // Nine slices preserve the cast corner hardware on both narrow and wide panels.
    let inset = (w.min(h) * 0.09).min(24.);
    let xs = [x, x + inset, x + w - inset, x + w];
    let ys = [y, y + inset, y + h - inset, y + h];
    let offset = if p.walnut { 304. } else { 0. };
    let u = [0.5, 44., 260., 303.5].map(|v| v + offset);
    let v = [0.5, 44., 412., 455.5];
    for j in 0..3 {
        for i in 0..3 {
            art(
                m,
                [xs[i], ys[j], xs[i + 1] - xs[i], ys[j + 1] - ys[j]],
                [u[i], v[j], u[i + 1], v[j + 1]],
            );
        }
    }
}

fn bevel(m: &mut Mesh, [x, y, w, h]: Rect, cut: f32, top: Color, bottom: Color) {
    if w <= 0. || h <= 0. {
        return;
    }
    let n = m.vertices.len();
    let c = cut.min(w.min(h) * 0.4);
    if c > 0. {
        m.shape(
            &[
                [x + c, y],
                [x + w - c, y],
                [x + w, y + c],
                [x + w, y + h - c],
                [x + w - c, y + h],
                [x + c, y + h],
                [x, y + h - c],
                [x, y + c],
            ],
            top,
        );
        for v in &mut m.vertices[n + 3..n + 7] {
            v.color = bottom;
        }
    } else {
        m.rect(x, y, w, h, top);
        for v in &mut m.vertices[n + 2..] {
            v.color = bottom;
        }
    }
}
pub fn button(m: &mut Mesh, area: Rect, active: bool, enabled: bool) {
    button_state(m, area, active, enabled, false)
}
pub fn button_state(
    m: &mut Mesh,
    area @ [x, y, w, h]: Rect,
    active: bool,
    enabled: bool,
    hover: bool,
) {
    let p = palette();
    let cut = if p.walnut { (h * 0.2).min(7.) } else { 0. };
    let (rim, light, dark) = if !enabled {
        (p.line, p.face, p.shade)
    } else if active && p.walnut {
        (p.gold, [166, 59, 36, 255], [83, 18, 11, 255])
    } else if active {
        (p.gold, p.accent, [56, 43, 29, 255])
    } else {
        (p.edge, p.raised, p.shade)
    };
    let rim = if hover && enabled { p.ivory } else { rim };
    bevel(
        m,
        area,
        cut,
        rim,
        if active || hover { p.edge } else { p.line },
    );
    let d = if active || hover { 2. } else { 1. };
    bevel(
        m,
        [x + d, y + d, w - d * 2., h - d * 2.],
        (cut - 0.5 * d).max(0.),
        light,
        dark,
    );
}
fn icon(m: &mut Mesh, [x, y, w, h]: Rect, enabled: bool, back: bool) {
    let p = palette();
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    let s = w.min(h).min(36.);
    button(m, [cx - s * 0.5, cy - s * 0.5, s, s], false, enabled);
    let r = s * 0.205;
    let ink = if enabled { p.gold } else { p.line };
    let mut stroke = |a, b| m.line(a, b, (s * 0.06).max(1.5), ink);
    if back {
        stroke([cx - r * 1.25, cy], [cx + r * 1.3, cy]);
        for side in [-1., 1.] {
            stroke([cx - r * 1.25, cy], [cx - r * 0.18, cy + side * r]);
        }
    } else {
        for side in [-1., 1.] {
            stroke(
                [cx - r * 0.88, cy - side * r * 0.88],
                [cx + r * 0.88, cy + side * r * 0.88],
            );
        }
    }
}
pub fn back(m: &mut Mesh, area: Rect, enabled: bool) {
    icon(m, area, enabled, true);
}
pub fn close(m: &mut Mesh, area: Rect, enabled: bool) {
    icon(m, area, enabled, false);
}
pub fn chevron(m: &mut Mesh, [x, y, w, h]: Rect, expanded: bool) {
    let (cx, cy) = (x + w * 0.5, y + h * 0.5);
    let d = if expanded { -3. } else { 3. };
    for side in [-1., 1.] {
        m.line([cx + side * 6., cy - d], [cx, cy + d], 2., palette().gold);
    }
}
pub fn rule(m: &mut Mesh, x: f32, y: f32, w: f32) {
    let p = palette();
    let mid = x + 0.5 * w;
    if w < 18. {
        return;
    }
    for a in [x, mid + 8.] {
        m.rect(a, y, w * 0.5 - 8., 1., p.edge);
    }
    m.shape(
        &[[mid, y - 3.], [mid + 3.5, y], [mid, y + 3.], [mid - 3.5, y]],
        p.gold,
    );
}
