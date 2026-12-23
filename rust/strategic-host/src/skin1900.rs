//! Staff, Walnut and Enamel share a single immutable interface sheet.
use crate::overlay::Mesh;
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Staff,
    Walnut,
    Enamel,
}
impl Style {
    pub fn id(self) -> &'static str {
        match self {
            Self::Staff => "staff",
            Self::Walnut => "walnut",
            Self::Enamel => "enamel",
        }
    }
    pub fn from_id(s: &str) -> Self {
        match s.trim().trim_matches('"') {
            "walnut" => Self::Walnut,
            "enamel" => Self::Enamel,
            _ => Self::default(),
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
    pub style: Style,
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
    colors(current())
}
fn colors(style: Style) -> Palette {
    match style {
        Style::Staff => Palette {
            style,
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
            style,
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
        Style::Enamel => Palette {
            style,
            face: [8, 19, 74, 255],
            shade: [4, 9, 46, 255],
            raised: [28, 54, 105, 255],
            accent: [38, 100, 169, 255],
            gold: [249, 213, 135, 255],
            edge: [192, 150, 78, 255],
            ivory: [252, 243, 221, 255],
            muted: [189, 205, 228, 255],
            line: [103, 110, 131, 255],
        },
    }
}

// Pack both embedded RGBA originals at native resolution on the same GPU page.
const KNIGHT: [u32; 2] = [1261, 1247];
// Keep the page on 4x4 boundaries for the normal BC7 upload path.
const SHEET: [u32; 2] = [1264, 1824];
pub(crate) fn sheet() -> std::io::Result<crate::compact::Raster> {
    let base = crate::decode_rgba(&include_bytes!("art1900/interface.png")[..])?;
    let knight = crate::decode_rgba(&include_bytes!("art1900/06-Knight.png")[..])?;
    if base.size != [1024, 576] || knight.size != KNIGHT {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "界面图集或战略骑士尺寸不符"));
    }
    let stride = SHEET[0] as usize * 4;
    let mut pixels = Vec::with_capacity(stride * SHEET[1] as usize);
    for source in [&base, &knight] {
        for row in source.pixels.chunks_exact(source.size[0] as usize * 4) {
            pixels.extend_from_slice(row);
            pixels.resize(pixels.len() + stride - row.len(), 0);
        }
    }
    pixels.resize(stride * SHEET[1] as usize, 0);
    Ok(crate::compact::Raster { size: SHEET, pixels })
}

// hud.wgsl reserves [4,5]² for the chrome sheet in solid UI batches.
fn art(m: &mut Mesh, area: Rect, [x, y, r, b]: Rect) {
    let [w,h] = SHEET.map(|n| n as f32);
    m.image(
        area,
        [4. + x / w, 4. + y / h, 4. + r / w, 4. + b / h],
        [255; 4],
    );
}
pub fn emblem(m: &mut Mesh, style: Style, cx: f32, bottom: f32, width: f32, reveal: f32) {
    let [x,y,w,h] = match style {
        Style::Staff => [608.,0.,288.,288.],
        Style::Walnut => [608.,288.,288.,288.],
        Style::Enamel => [0.,576.,KNIGHT[0] as f32,KNIGHT[1] as f32],
    };
    let height = width * (h / w) * reveal;
    art(
        m,
        [cx - width * 0.5, bottom - height, width, height],
        [x+0.5, y+0.5, x+w-0.5, y+0.5+(h-1.)*reveal],
    );
}
pub fn loading_train(m: &mut Mesh, area: Rect) {
    art(m, area, [896.5, 0.5, 1023.5, 127.5]);
}
pub fn cover(m: &mut Mesh, area: Rect) {
    let x = match current() {
        Style::Staff => 0.,
        Style::Walnut => 304.,
        Style::Enamel => return enamel_frame(m, area, palette()),
    };
    art(m, area, [x + 0.5, 0.5, x + 303.5, 455.5]);
}
// C · 皇家珐琅. Keep the gilt rails and corner leaves at instrument scale.
fn enamel_frame(m: &mut Mesh, area @ [x, y, w, h]: Rect, p: Palette) {
    let unit = (w.min(h) / 180.).clamp(0.65, 1.);
    let inset = |d: f32| [x + d, y + d, w - 2. * d, h - 2. * d];
    bevel(m, area, 0., p.gold, p.edge);
    bevel(m, inset(1.5), 0., p.raised, p.shade);
    bevel(m, inset(5. * unit), 12. * unit, p.edge, p.gold);
    bevel(m, inset(5. * unit + 1.), 11.5 * unit, p.face, p.shade);
    for (cx, sx) in [(x, unit), (x + w, -unit)] {
        for (cy, sy) in [(y, unit), (y + h, -unit)] {
            let pt = |u: f32, v: f32| [cx + u * sx, cy + v * sy];
            m.shape(&[pt(4.,6.),pt(6.,4.),pt(8.,6.),pt(6.,8.)],p.gold);
            for swap in [false,true] {
                let leaf = |u,v| if swap {pt(v,u)} else {pt(u,v)};
                m.shape(&[leaf(8.,5.),leaf(11.,3.),leaf(15.,3.),leaf(12.,5.)],p.edge);
                m.line(leaf(8.,5.),leaf(14.,3.),0.8,p.gold);
            }
        }
    }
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
    let offset = match p.style {
        Style::Staff => 0.,
        Style::Walnut => 304.,
        Style::Enamel => return enamel_frame(m, area, p),
    };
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
    area: Rect,
    active: bool,
    enabled: bool,
    hover: bool,
) {
    themed_button(m, area, current(), active, enabled, hover);
}
pub fn themed_button(
    m: &mut Mesh, area @ [x,y,w,h]: Rect, style: Style, active: bool, enabled: bool, hover: bool,
) {
    let p = colors(style);
    let cut = match style {
        Style::Staff => 0.,
        Style::Walnut => (h * 0.2).min(7.),
        Style::Enamel => (h * 0.22).min(10.),
    };
    let (rim, light, dark) = if !enabled {
        (p.line, p.face, p.shade)
    } else if active || (hover && style == Style::Enamel) {
        match style {
            Style::Staff => (p.gold, p.accent, [56, 43, 29, 255]),
            Style::Walnut => (p.gold, [166, 59, 36, 255], [83, 18, 11, 255]),
            Style::Enamel => (p.gold, p.accent, p.raised),
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interface_theme_enamel_draws_gilt_frame_and_blue_selection() {
        let original = current();
        for style in [Style::Staff, Style::Walnut, Style::Enamel] {
            assert_eq!(Style::from_id(style.id()), style);
            select(style);
            let mut frame = Mesh::default();
            panel(&mut frame, [0., 0., 320., 220.]);
            let mut active = Mesh::default();
            button(&mut active, [0., 0., 270., 36.], true, true);
            let p = palette();
            assert_eq!(p.style, style);
            if style == Style::Enamel {
                assert!(p.face[2] > p.face[0] && p.accent[2] > p.accent[0]);
                for color in [p.gold, p.face, p.shade] {
                    assert!(frame.vertices.iter().any(|v| v.color == color));
                }
                assert!(active.vertices.iter().any(|v| v.color == p.accent));
            } else {
                let u = if style == Style::Staff { 0.5 } else { 304.5 };
                assert_eq!(frame.vertices[0].uv[0], 4. + u / SHEET[0] as f32);
            }
        }
        select(original);
    }

    #[test]
    fn enamel_knight_uses_lower_sheet_and_same_anchor() {
        let image=sheet().unwrap();
        assert_eq!(image.pixels.len(),(SHEET[0]*SHEET[1]*4) as usize);
        for reveal in [0.8,1.] {
            for style in [Style::Staff,Style::Walnut,Style::Enamel] {
                let mut mesh=Mesh::default();
                emblem(&mut mesh,style,160.,200.,120.,reveal);
                assert_eq!(mesh.vertices[2].position,[220.,200.]);
                let knight=mesh.vertices[0].uv[1]>4.+576./SHEET[1] as f32;
                assert_eq!(knight,style==Style::Enamel);
            }
        }
    }
}
