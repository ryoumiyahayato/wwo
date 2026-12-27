//! Label the visible monument at its projected bounds, outside the masonry.
use super::{Mesh, intersects};
use crate::formal_ui::Skin;

pub(super) fn draw(
    skin: &Skin,
    name: &str,
    size: [f32; 2],
    anchor: [f32; 4],
    selected: bool,
    occupied: &[[f32; 4]],
    plates: &mut Mesh,
    text: &mut Mesh,
) -> Option<[f32; 4]> {
    callout(skin,name,size,anchor,selected,occupied,None,plates,text).map(|(area,_)| area)
}

pub(super) fn sites(
    skin: &Skin,
    size: [f32; 2],
    sites: &[crate::cold_scene::SiteBounds],
    occupied: &mut Vec<[f32; 4]>,
    badges: &[crate::compact::Vertex],
    plates: &mut Mesh,
    text: &mut Mesh,
) {
    use crate::cold_scene::SiteKind::*;
    // All projected sites, including the ones without room for a caption,
    // obstruct later lettering. Keep these reservations local to this pass.
    let base = occupied.len();
    occupied.extend(sites.iter().map(|&(_,area)| area));
    let mut candidates = Vec::new();
    for &(kind,area @ [x,y,w,h]) in sites {
        let cx = x+w*0.5;
        let cy = y+h*0.5;
        if occupied[..base].iter().any(|&old| intersects([cx-1.,cy-1.,2.,2.],old)) { continue; }
        let distance = ((cx-size[0]*0.5)/size[0]).powi(2) + ((cy-size[1]*0.5)/size[1]).powi(2);
        let score = (w-4.).max(h-4.).min(24.) / (1. + 5.*distance);
        candidates.push((score,kind,area));
    }
    candidates.sort_by(|a,b| b.0.total_cmp(&a.0));
    let mut count = 0;
    for (_,kind,anchor) in candidates {
        let name = match kind {
            Steel => skin.choose("钢厂","Steel mill"),
            Coal => skin.choose("煤矿","Coal mine"),
            Oil => skin.choose("油井","Oil well"),
            Iron => skin.choose("铁矿","Iron mine"),
            Port => skin.choose("海港","Seaport"),
            Wharf => skin.choose("河埠","River wharf"),
            Grain => skin.choose("粮仓示意","Grain store (typical)"),
            Estate => skin.choose("庄园示意","Estate (typical)"),
            Sawmill => skin.choose("锯木厂示意","Sawmill (typical)"),
        };
        if let Some((area,line)) = callout(skin,name,size,anchor,false,occupied,Some(badges),plates,text) {
            occupied.extend([area,line]);
            count += 1;
            if count == 4 { break; }
        }
    }
}

fn callout(
    skin: &Skin,
    name: &str,
    [width, height]: [f32; 2],
    [x, y, w, h]: [f32; 4],
    selected: bool,
    occupied: &[[f32; 4]],
    badges: Option<&[crate::compact::Vertex]>,
    plates: &mut Mesh,
    text: &mut Mesh,
) -> Option<([f32; 4], [f32; 4])> {
    if name.is_empty() { return None; }
    let palette = crate::skin1900::palette();
    let span = skin.width(name, 0);
    let wide = span.ceil() + 13.;
    let high = 21.;
    let mut backing = palette.shade;
    backing[3] = if selected { 248 } else { 216 };
    // Put the elbow on a corner of the projected model. Leave the whole
    // roofline unobscured even in a steeply pitched view.
    for (right, above) in [(true, true), (false, true), (true, false), (false, false)] {
        let from = [if right { x+w } else { x }, if above { y } else { y+h }];
        let elbow = [
            from[0] + if right { 10. } else { -10. },
            from[1] + if above { -11. } else { 11. },
        ];
        let at = [
            elbow[0] + if right { 5. } else { -wide-5. },
            (elbow[1]-high*0.5).round(),
        ];
        let area = [at[0]-2., at[1]-2., wide+4., high+4.];
        if area[0] < 0. || area[1] < 0. || area[0]+area[2] > width || area[1]+area[3] > height
            || occupied.iter().any(|&old| intersects(area, old))
        { continue; }
        let to = [if right { at[0] } else { at[0]+wide }, elbow[1]];
        let line = [from[0].min(to[0])-2.,from[1].min(to[1])-2.,
            (from[0]-to[0]).abs()+4.,(from[1]-to[1]).abs()+4.];
        if let Some(points) = badges {
            if occupied.iter().any(|&old| old != [x,y,w,h] && intersects(line,old)) { continue; }
            // Use only the ink already present in the public overview. The
            // mineral badge can be displaced from the actual model.
            if points.iter().any(|v| {
                let [u,v] = v.position;
                let ink = [u-2.,v-2.,4.,4.];
                intersects(ink,area) || intersects(ink,line)
            }) { continue; }
        }
        for (stroke, color) in [(3., backing), (1.25, palette.gold)] {
            plates.line(from, elbow, stroke, color);
            plates.line(elbow, to, stroke, color);
        }
        plates.rect(at[0], at[1], wide, high, backing);
        plates.rect(to[0]-if right { 0. } else { 2. }, at[1], 2., high, palette.gold);
        if selected { plates.rect(at[0], at[1]+high-1., wide, 1., palette.gold); }
        skin.text(text, name, 0, [at[0]+if right { 8. } else { 5. }, at[1]+3.], span+1., palette.ivory);
        return Some((area,line));
    }
    None
}
