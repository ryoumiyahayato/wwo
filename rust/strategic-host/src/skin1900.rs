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
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub paper: Color,
    pub ink: Color,
    pub faint_ink: Color,
}
pub fn alpha([r, g, b, _]: Color, a: u8) -> Color { [r, g, b, a] }

pub fn palette() -> Palette {
    colors(current())
}
pub fn colors(style: Style) -> Palette {
    match style {
        Style::Staff => Palette {
            style,
            face: [22, 45, 43, 255],
            shade: [9, 24, 25, 255],
            raised: [46, 75, 69, 255],
            accent: [43, 126, 99, 255],
            gold: [240, 212, 149, 255],
            edge: [180, 156, 104, 255],
            ivory: [246, 244, 221, 255],
            muted: [183, 205, 192, 255],
            line: [85, 113, 102, 255],
            success: [159, 223, 172, 255],
            warning: [253, 202, 126, 255],
            danger: [255, 150, 131, 255],
            paper: [226, 242, 229, 242],
            ink: [14, 43, 39, 255],
            faint_ink: [49, 74, 65, 255],
        },
        Style::Walnut => Palette {
            style,
            face: [64, 31, 26, 255],
            shade: [32, 13, 14, 255],
            raised: [107, 57, 39, 255],
            accent: [164, 40, 44, 255],
            gold: [255, 207, 128, 255],
            edge: [203, 139, 79, 255],
            ivory: [255, 239, 213, 255],
            muted: [224, 186, 157, 255],
            line: [132, 78, 53, 255],
            success: [199, 223, 151, 255],
            warning: [255, 195, 108, 255],
            danger: [255, 153, 139, 255],
            paper: [255, 235, 212, 244],
            ink: [63, 22, 15, 255],
            faint_ink: [101, 55, 37, 255],
        },
        Style::Enamel => Palette {
            style,
            face: [14, 34, 81, 255],
            shade: [5, 14, 46, 255],
            raised: [41, 69, 126, 255],
            accent: [17, 102, 183, 255],
            gold: [255, 221, 151, 255],
            edge: [189, 156, 94, 255],
            ivory: [237, 247, 255, 255],
            muted: [182, 206, 239, 255],
            line: [94, 130, 181, 255],
            success: [144, 226, 202, 255],
            warning: [255, 214, 128, 255],
            danger: [255, 155, 157, 255],
            paper: [223, 239, 255, 245],
            ink: [19, 32, 74, 255],
            faint_ink: [54, 66, 105, 255],
        },
    }
}

// Pack the two original illustrations and the painted miniatures on one page.
const KNIGHT: [u32; 2] = [1261, 1247];
// Keep the page on 4x4 boundaries for the normal BC7 upload path.
const PORTRAIT_TOP: u32 = 1824;
const SHEET: [u32; 2] = [1264, PORTRAIT_TOP + 1152];
pub(crate) fn sheet() -> std::io::Result<crate::compact::Raster> {
    let base = crate::decode_rgba(&include_bytes!("art1900/interface.png")[..])?;
    let knight = crate::decode_rgba(&include_bytes!("art1900/06-Knight.png")[..])?;
    let portraits = crate::decode_rgba(&include_bytes!(concat!(env!("OUT_DIR"), "/portrait-sheet.png"))[..])?;
    if base.size != [1024, 576] || knight.size != KNIGHT || portraits.size != [1152; 2] {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "界面图集或战略骑士尺寸不符"));
    }
    let stride = SHEET[0] as usize * 4;
    let mut pixels = Vec::with_capacity(stride * SHEET[1] as usize);
    for (offset, source) in [(0, &base), (576, &knight), (PORTRAIT_TOP, &portraits)] {
        pixels.resize(stride * offset as usize, 0);
        for row in source.pixels.chunks_exact(source.size[0] as usize * 4) {
            pixels.extend_from_slice(row);
            pixels.resize(pixels.len() + stride - row.len(), 0);
        }
    }
    pixels.resize(stride * SHEET[1] as usize, 0);
    Ok(crate::compact::Raster { size: SHEET, pixels })
}

pub(crate) fn portrait_uv(column: u8, row: u8, u: f32, v: f32) -> [f32; 2] {
    let x = f32::from(column) * 144. + 2.5 + 139. * u;
    let y = PORTRAIT_TOP as f32 + f32::from(row) * 192. + 2.5 + 187. * v;
    [4. + x / SHEET[0] as f32, 4. + y / SHEET[1] as f32]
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
    panel(m, area);
    let [x,y,w,h] = area;
    let p = palette();
    if w > 48. && h > 80. {
        for rail in [x+13.,x+w-14.] {
            m.rect(rail,y+29.,1.,h-58.,alpha(p.edge,108));
        }
    }
}

// Place the heading within the existing frame, clear of its corners and rule.
pub(crate) fn heading(m: &mut Mesh, [x,y,w,h]: Rect, bottom: f32) {
    let p = palette();
    let depth = bottom.min(h-10.) - 11.;
    if w < 80. || depth < 12. { return; }
    let strip = [x+12.,y+9.,w-24.,depth];
    match p.style {
        Style::Staff => {
            bevel(m,strip,0.,alpha(p.raised,215),alpha(p.face,210));
            m.rect(x+12.,y+9.,w-24.,1.,alpha(p.edge,146));
        }
        Style::Walnut => {
            bevel(m,strip,5.,alpha(p.raised,129),alpha(p.shade,121));
            m.rect(x+24.,y+bottom-3.,w-48.,1.,alpha(p.edge,105));
        }
        Style::Enamel => {
            surface(m,strip,8.,p.style,p.raised,p.face);
            m.rect(x+22.,y+9.,w-44.,1.,alpha(p.ivory,106));
        }
    }
}
// C · 皇家珐琅. Keep the gilt rails and corner leaves at instrument scale.
fn enamel_frame(m: &mut Mesh, area @ [x, y, w, h]: Rect, p: Palette) {
    let unit = (w.min(h) / 180.).clamp(0.65, 1.);
    let inset = |d: f32| [x + d, y + d, w - 2. * d, h - 2. * d];
    bevel(m, area, 0., p.gold, p.edge);
    bevel(m, inset(1.5), 0., p.raised, p.shade);
    bevel(m, inset(5. * unit), 12. * unit, p.edge, p.gold);
    bevel(m, inset(5. * unit + 1.), 11.5 * unit, p.face, p.shade);
    body(m, inset(6. * unit + 1.), 10. * unit, p.style, p.face, p.shade);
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
        // Short readouts share the body finish, without a raised control rim.
        let cut = match p.style {Style::Staff=>0.,Style::Walnut=>3.,Style::Enamel=>5.};
        bevel(m,area,cut,p.line,p.line);
        if w>2. && h>2. {
            bevel(m,[x+1.,y+1.,w-2.,h-2.],(cut-1.).max(0.),p.face,p.shade);
            if w>24. {m.rect(x+9.,y,w-18.,1.,p.edge);}
        }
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
    // Keep the hardware from the original sheet. The inlay follows the actual
    // panel bounds, including the tall home rail and wide, short report strips.
    let d = inset.min(8.);
    let opacity = if p.style == Style::Staff { 193 } else { 138 };
    body(m, [x+d,y+d,w-2.*d,h-2.*d], 0., p.style,
        alpha(p.face,opacity), alpha(p.shade,opacity));
    for (left, dir) in [(x+d,1.),(x+w-d,-1.)] {
        for (top, dy) in [(y+d,1.),(y+h-d,-1.)] {
            let pt = |u: f32, v: f32| [left+u*dir,top+v*dy];
            if p.style == Style::Staff {
                m.line(pt(0.,0.),pt(14.,0.),1.,p.edge);
                m.line(pt(0.,0.),pt(0.,10.),1.,p.edge);
            } else {
                m.line(pt(0.,6.),pt(6.,0.),1.,p.gold);
                m.shape(&[pt(0.,2.),pt(2.,0.),pt(0.,-2.),pt(-2.,0.)],p.edge);
            }
        }
    }
}

// Body UVs use distance from the lip so a taller window never stretches the highlight.
fn body(m: &mut Mesh, area @ [x,y,w,_]: Rect, cut: f32, style: Style, top: Color, bottom: Color) {
    let base = match style { Style::Staff => 6., Style::Walnut => 8., Style::Enamel => 10. };
    let start = m.vertices.len();
    bevel(m, area, cut, top, bottom);
    for v in &mut m.vertices[start..] {
        v.uv = [base + (v.position[0]-x)/w, 8. + (v.position[1]-y)/48.];
    }
}

// Only the face of a panel or control gets these UV bands. Keep map geometry,
// portraits, flags and the sheet itself on their original sampling paths.
fn surface(m: &mut Mesh, area @ [x,y,w,h]: Rect, cut: f32, style: Style, top: Color, bottom: Color) {
    let base = match style { Style::Staff => 6., Style::Walnut => 8., Style::Enamel => 10. };
    let start = m.vertices.len();
    bevel(m, area, cut, top, bottom);
    for v in &mut m.vertices[start..] {
        v.uv = [base + (v.position[0]-x)/w, 6. + (v.position[1]-y)/h];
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
        for v in &mut m.vertices[n..] {
            let t = ((v.position[1] - y) / h).clamp(0., 1.);
            v.color = std::array::from_fn(|i| (top[i] as f32 * (1.-t) + bottom[i] as f32 * t).round() as u8);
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
    } else if active {
        (p.gold, p.accent, p.face)
    } else if hover {
        (p.ivory, p.raised, p.face)
    } else {
        (p.edge, p.raised, p.shade)
    };
    let rim = if hover && enabled && !active { p.ivory } else { rim };
    let dark = if active && enabled {
        match style {
            Style::Staff => [22,68,59,255],
            Style::Walnut => [88,19,24,255],
            Style::Enamel => [10,50,106,255],
        }
    } else {dark};
    bevel(
        m,
        area,
        cut,
        rim,
        if active && enabled { p.edge } else if hover && enabled {p.ivory} else { p.line },
    );
    let d = if enabled && (active || hover) { 2. } else { 1. };
    if w<=2.*d || h<=2.*d {return;}
    surface(
        m,
        [x + d, y + d, w - d * 2., h - d * 2.],
        (cut - 0.5 * d).max(0.),
        style,
        light,
        dark,
    );
    if enabled && hover && active && w>24. {
        m.rect(x+10.,y+2.,w-20.,1.5,p.ivory);
    }
    if enabled && active && w >= 42. && h >= 16. {
        match style {
            Style::Staff => m.rect(x+3.,y+3.,3.,h-6.,p.gold),
            Style::Walnut => {
                let mid = y+h*0.5;
                m.shape(&[[x+5.,mid-4.],[x+7.5,mid],[x+5.,mid+4.],[x+2.5,mid]],p.gold);
            }
            Style::Enamel => m.rect(x+w*0.18,y+h-4.,w*0.64,2.,p.gold),
        }
    }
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
    match p.style {
        Style::Staff => {
            for i in [-1.,0.,1.] {
                let r=if i==0. { 3. } else { 1.5 };
                m.rect(mid+4.*i-0.75,y-r,1.5,r*2.,p.gold);
            }
        }
        Style::Walnut => {
            m.shape(&[[mid,y-4.],[mid+5.,y],[mid,y+4.],[mid-5.,y]],p.edge);
            m.shape(&[[mid,y-2.],[mid+2.,y],[mid,y+2.],[mid-2.,y]],p.gold);
        }
        Style::Enamel => {
            for i in [-1.,0.,1.] {
                let c=mid+5.*i;
                let r=if i==0. { 3. } else { 1.5 };
                m.shape(&[[c,y-r],[c+r,y],[c,y+r],[c-r,y]],if i==0. {p.ivory} else {p.gold});
            }
        }
    }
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
