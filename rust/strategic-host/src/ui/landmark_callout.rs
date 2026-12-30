//! Label the visible monument at its projected bounds, outside the masonry.
use super::{LandmarkTips, Mesh, intersects};
use crate::cold_scene::SiteKind;
use crate::formal_ui::Skin;

const ELBOW: [f32;2] = [10.,11.];

fn approach([x,y,w,h]: [f32;4], right: bool, above: bool) -> ([f32;2], [f32;2]) {
    let corner = [if right { x+w } else { x }, if above { y } else { y+h }];
    let elbow = [
        corner[0] + if right { ELBOW[0] } else { -ELBOW[0] },
        corner[1] + if above { -ELBOW[1] } else { ELBOW[1] },
    ];
    (corner, elbow)
}

impl LandmarkTips {
    // Each slot has a different outward normal. Project each candidate
    // once and keep the supporting vertex in each approach direction.
    pub(crate) fn projected(
        points: impl Iterator<Item=[f32;2]>, area: [f32;4], pitch_sin: f32,
    ) -> Option<Self> {
        let mut tips = [[0.;2];4];
        let mut scores = [f32::NEG_INFINITY;4];
        let mut lo = [f32::INFINITY;2];
        let mut hi = [f32::NEG_INFINITY;2];
        for p @ [u,v] in points {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            let x = u*ELBOW[0];
            let y = v*ELBOW[1];
            for (i,d) in [-x+y,x+y,-x-y,x-y].into_iter().enumerate() {
                if d > scores[i] {
                    scores[i] = d;
                    tips[i] = p;
                }
            }
        }
        if !scores.iter().all(|s| s.is_finite()) { return None; }
        // A thin summit can fall between samples. Follow the projection
        // back into its own outline: the diagonal to the label can leave
        // the tower entirely. At nadir retain the exact support vertex.
        let overlap = (pitch_sin * 1.3).clamp(0.,1.);
        if overlap > 0. {
            for (i, tip) in tips.iter_mut().enumerate() {
                let inward = [(lo[0]+hi[0])*0.5-tip[0], (lo[1]+hi[1])*0.5-tip[1]];
                let axis = usize::from(inward[1].abs() > inward[0].abs());
                let reach = inward[axis].abs();
                if reach < 1. { continue; }
                // Skip the apex's partial pixel. Find the first sample
                // centre a full pixel inward on the dominant screen axis.
                let phase = tip[axis]*inward[axis].signum();
                let depth = (1. + (0.5-phase).rem_euclid(1.)).min(reach);
                let sample = [0usize,1].map(|k| (tip[k]+inward[k]*depth/reach).floor()+0.5);
                let (_, elbow) = approach(area, i & 1 != 0, i & 2 != 0);
                // End the butt cap on the far edge of that sample's cell,
                // so the gold stroke covers its centre even on a diagonal.
                let ray = [sample[0]-elbow[0],sample[1]-elbow[1]];
                let cap = 0.5 / ray[0].abs().max(ray[1].abs()).max(1.);
                for k in 0..2 {
                    tip[k] += (sample[k]+ray[k]*cap-tip[k])*overlap;
                }
            }
        }
        Some(Self(tips))
    }

    fn toward(self, right: bool, above: bool) -> [f32;2] {
        self.0[right as usize + 2 * above as usize]
    }
}

enum Attachment {
    Landmark(Option<LandmarkTips>),
    Side(LandmarkTips),
    Site(Option<[f32;2]>),
    Sheaves([[f32;2];2]),
}

pub(super) fn draw(
    skin: &Skin,
    name: &str,
    size: [f32; 2],
    anchor: [f32; 4],
    tips: Option<LandmarkTips>,
    selected: bool,
    occupied: &[[f32; 4]],
    plates: &mut Mesh,
    text: &mut Mesh,
) -> Option<([f32; 4], [f32; 4])> {
    callout(skin,name,size,anchor,Attachment::Landmark(tips),selected,occupied,None,plates,text).map(|(area,line,_)| (area,line))
}

pub(super) fn side(
    skin: &Skin, name: &str, size: [f32;2], anchor: [f32;4], tips: LandmarkTips,
    selected: bool, occupied: &[[f32;4]], plates: &mut Mesh, text: &mut Mesh,
) -> Option<([f32;4],[f32;4])> {
    callout(skin,name,size,anchor,Attachment::Side(tips),selected,occupied,None,plates,text)
        .map(|(area,line,_)| (area,line))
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
    use SiteKind::*;
    // Public site rectangles already form part of the projected roofs.
    // Keep them clear even if the site itself has no room for a caption.
    let base = occupied.len();
    let mut candidates = Vec::new();
    for site in sites {
        let area @ [x,y,w,h] = site.area;
        let cx = x+w*0.5;
        let cy = y+h*0.5;
        if occupied[..base].iter().any(|&old| old!=area && intersects([cx-1.,cy-1.,2.,2.],old)) { continue; }
        let distance = ((cx-size[0]*0.5)/size[0]).powi(2) + ((cy-size[1]*0.5)/size[1]).powi(2);
        let score = (w-4.).max(h-4.).min(24.) / (1. + 5.*distance);
        candidates.push((score,site));
    }
    candidates.sort_by(|a,b| b.0.total_cmp(&a.0));
    let mut marks = [None; 4];
    let mut count = 0;
    for (_,site) in candidates {
        let kind = site.kind;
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
        let attachment = site.sheaves.map_or(Attachment::Site(site.tip), Attachment::Sheaves);
        if let Some((area,line,space)) = callout(skin,name,size,site.area,attachment,false,occupied,Some(badges),plates,text) {
            occupied.extend([area,line]);
            marks[count] = space.map(|extra| (kind,extra,extra[0] > area[0]));
            count += 1;
            if count == marks.len() { break; }
        }
    }
    // Fit the ornament last. It cannot displace even the lowest-ranked
    // caption or shorten a "typical" designation. Keep the original 2px
    // clearance on the new outer edge, opposite the leader.
    let palette = crate::skin1900::palette();
    for (kind, extension @ [left,y,w,h], right) in marks.into_iter().flatten() {
        if occupied.iter().any(|&old| intersects(extension,old)) { continue; }
        occupied.push(extension);
        let edge = left + if right { -2. } else { 2. };
        backing_strip(plates, [edge,y+2.,w,h-4.], palette.face, palette);
        let divider=if right {edge} else {edge+w-1.};
        plates.rect(divider,y+6.,1.,h-12.,palette.edge);
        site_mark(plates,kind,[edge.round()+3.,y+5.],palette);
    }
}

// A single 21 px strip, including the optional end piece. Keep the bevel
// inside the existing ink rectangle and leave the hit padding untouched.
fn backing_strip(m:&mut Mesh, [x,y,w,h]:[f32;4], fill:[u8;4], p:crate::skin1900::Palette) {
    m.rect(x,y,w,h,fill);
    m.rect(x,y,w,1.,crate::skin1900::alpha(p.edge,148));
    m.rect(x,y+h-1.,w,1.,p.shade);
}

// Fifteen-pixel silhouettes printed in the same two inks as the lettering
// and rule. The marks encode the existing asset type, never production.
fn site_mark(m: &mut Mesh, kind: SiteKind, [x,y]: [f32;2], palette: crate::skin1900::Palette) {
    use SiteKind::*;
    let gold = palette.gold;
    let light = palette.ivory;
    let dark = palette.shade;
    let p = |u: f32, v: f32| [x+u,y+v];
    match kind {
        Steel => {
            m.rect(x+1.,y+1.,3.,12.,gold);
            m.rect(x+1.,y+9.,13.,5.,gold);
            for u in [4.,9.] {
                m.shape(&[p(u,9.),p(u+5.,5.),p(u+5.,9.)],light);
            }
            for u in [3.,7.,11.] { m.rect(x+u,y+10.,2.,2.,dark); }
        }
        Coal => {
            m.shape(&[p(2.,6.),p(6.,2.),p(10.,2.),p(13.,6.)],light);
            m.shape(&[p(0.,6.),p(15.,6.),p(13.,11.),p(2.,11.)],gold);
            m.rect(x+2.,y+6.,11.,1.,dark);
            for u in [3.,10.] { m.rect(x+u,y+12.,2.,2.,light); }
        }
        Oil => {
            m.line(p(2.,14.),p(7.,1.),2.,gold);
            m.line(p(13.,14.),p(8.,1.),2.,gold);
            m.rect(x+5.,y+1.,5.,2.,light);
            m.rect(x+4.,y+6.,7.,2.,light);
            m.rect(x+2.,y+10.,11.,2.,gold);
        }
        Iron => {
            m.line(p(2.,14.),p(11.,3.),2.5,gold);
            m.shape(&[p(3.,1.),p(10.,2.),p(14.,6.),p(15.,11.)],light);
            m.shape(&[p(8.,14.),p(11.,10.),p(15.,14.)],gold);
        }
        Port => {
            m.rect(x+6.,y,3.,3.,light);
            m.rect(x+6.,y+3.,3.,10.,gold);
            m.rect(x+3.,y+4.,9.,2.,light);
            for s in [-1.,1.] {
                m.line(p(7.5,13.),p(7.5+6.*s,9.),2.,gold);
                m.shape(&[p(7.5+7.*s,7.),p(7.5+7.*s,11.),p(7.5+3.*s,9.)],gold);
            }
        }
        Wharf => {
            m.rect(x+2.,y+2.,3.,10.,gold);
            m.line(p(4.,7.),p(13.,2.),2.,gold);
            m.rect(x+2.,y+1.,12.,2.,light);
            m.rect(x+12.,y+3.,2.,7.,light);
            m.rect(x+9.,y+8.,4.,2.,gold);
            m.rect(x+9.,y+6.,2.,2.,gold);
            m.rect(x,y+12.,15.,2.,light);
        }
        Grain => {
            m.rect(x+7.,y+3.,1.5,12.,gold);
            m.shape(&[p(5.5,3.),p(7.5,0.),p(9.5,3.),p(7.5,6.)],light);
            for v in [3.,7.] {
                for s in [-1.,1.] {
                    m.line(p(7.5+5.*s,v),p(7.5+1.5*s,v+3.5),2.6,gold);
                }
            }
        }
        Estate => {
            m.shape(&[p(0.,8.),p(5.,3.),p(10.,8.)],gold);
            m.rect(x+1.,y+8.,8.,6.,light);
            m.rect(x+4.,y+10.,2.,4.,dark);
            m.rect(x+12.,y+6.,1.5,8.,gold);
            m.shape(&[p(10.,6.),p(12.5,0.),p(15.,6.),p(12.5,10.)],gold);
        }
        Sawmill => {
            m.shape(&[p(0.,2.),p(12.,2.),p(12.,6.),p(0.,4.)],light);
            m.rect(x+12.,y+1.,3.,6.,gold);
            for u in [3.,7.,11.] {
                m.shape(&[p(u-2.,4.),p(u,8.),p(u+1.,4.)],light);
            }
            m.rect(x+1.,y+10.,13.,4.,gold);
            m.rect(x+3.,y+10.,1.,4.,dark);
        }
    }
}

fn callout(
    skin: &Skin,
    name: &str,
    [width, height]: [f32; 2],
    [x, y, w, h]: [f32; 4],
    attachment: Attachment,
    selected: bool,
    occupied: &[[f32; 4]],
    badges: Option<&[crate::compact::Vertex]>,
    plates: &mut Mesh,
    text: &mut Mesh,
) -> Option<([f32; 4], [f32; 4], Option<[f32; 4]>)> {
    if name.is_empty() { return None; }
    let palette = crate::skin1900::palette();
    let span = skin.width(name, 0);
    let wide = span.ceil() + 13.;
    let high = 21.;
    let mut backing = palette.shade;
    backing[3] = if selected { 248 } else { 232 };
    // Keep the same four label slots outside the whole roof. Approach a
    // known fitting from its own side first so the line clears the building.
    let (r,t) = match attachment {
        Attachment::Site(Some([u,v])) => (u>=x+w*0.5,v<=y+h*0.5),
        _ => (true,true),
    };
    for (right, above) in [(r,t), (!r,t), (r,!t), (!r,!t)] {
        let (corner, mut elbow) = approach([x,y,w,h], right, above);
        // After all ordinary captions, a nearly horizontal approach
        // can clear a neighbouring roof. Retain the same outward reach,
        // two-pixel clearance and projected support on the masonry.
        if matches!(attachment, Attachment::Side(_)) {
            elbow[1]=corner[1]+if above {-3.} else {3.};
        }
        let at = [
            elbow[0] + if right { 5. } else { -wide-5. },
            (elbow[1]-high*0.5).round(),
        ];
        let area = [at[0]-2., at[1]-2., wide+4., high+4.];
        if area[0] < 0. || area[1] < 0. || area[0]+area[2] > width || area[1]+area[3] > height
            || occupied.iter().any(|&old| intersects(area, old))
        { continue; }
        let to = [if right { at[0] } else { at[0]+wide }, elbow[1]];
        // If both axes would cross the roof, retain the outside corner.
        let fitting = match attachment {
            Attachment::Site(tip) => tip.filter(|_| right==r || above==t),
            Attachment::Sheaves([a,b]) => {
                let distance = |[u,v]: [f32;2]| (elbow[0]-u).powi(2)+(elbow[1]-v).powi(2);
                let point = if distance(a)<=distance(b) { a } else { b };
                // A lower slot approaching from the opposite side
                // must not strike across the winding house.
                (above || right==(point[0]>=x+w*0.5)).then_some(point)
            }
            Attachment::Landmark(tips) => tips.map(|points| points.toward(right,above)),
            Attachment::Side(tips) => Some(tips.toward(right,above)),
        };
        // Keep the original clearance rectangle and neck position. Only
        // the narrow end of the ink reaches the projected fitting.
        let from = fitting.map_or(corner,|[u,v]| {
            let (dx,dy) = (elbow[0]-u,elbow[1]-v);
            let margin = 2./dx.hypot(dy);
            [u+dx*margin,v+dy*margin]
        });
        let line = [from[0].min(to[0])-2.,from[1].min(to[1])-2.,
            (from[0]-to[0]).abs()+4.,(from[1]-to[1]).abs()+4.];
        if occupied.iter().any(|&old| old != [x,y,w,h] && intersects(line,old)) { continue; }
        let mut space = None;
        if let Some(points) = badges {
            let left = if right { area[0]+area[2] } else { area[0]-21. };
            let extension = [left,area[1],21.,area[3]];
            let mut fits = left >= 0. && left+21. <= width;
            // Use only the ink already present in the public overview. The
            // mineral badge can be displaced from the actual model. Test
            // the optional end piece in the same pass as the lettering.
            if points.iter().any(|v| {
                let [u,v] = v.position;
                let ink = [u-2.,v-2.,4.,4.];
                fits = fits && !intersects(ink,extension);
                intersects(ink,area) || intersects(ink,line)
            }) { continue; }
            space = fits.then_some(extension);
        }
        // A longer diagonal still needs a short, narrow taper.
        let (vx,vy) = (elbow[0]-from[0],elbow[1]-from[1]);
        let (dx,dy,neck) = if fitting.is_some() {
            let scale=1./vx.hypot(vy);
            (vx*scale,vy*scale,[from[0]+6.*vx*scale,from[1]+6.*vy*scale])
        } else {
            (vx/ELBOW[0],vy/ELBOW[1],[from[0]+0.4*vx,from[1]+0.4*vy])
        };
        for (stroke, color, tip) in [(3., backing, 0.65), (1.25, palette.gold, 0.5)] {
            let d=stroke*0.45;
            let a=[neck[0]-dy*d,neck[1]+dx*d];
            let b=[neck[0]+dy*d,neck[1]-dx*d];
            if let Some([u,v]) = fitting {
                // A zero-width point can miss several single-sample pixels.
                plates.shape(&[[u-dy*tip,v+dx*tip],a,b,[u+dy*tip,v-dx*tip]],color);
            } else {
                plates.shape(&[from,a,b],color);
            }
            plates.line(neck, elbow, stroke, color);
            plates.line(elbow, to, stroke, color);
        }
        backing_strip(plates,[at[0],at[1],wide,high],backing,palette);
        plates.rect(to[0]-if right { 0. } else { 2. }, at[1]+2., 2., high-4., palette.gold);
        if selected { plates.rect(at[0], at[1]+high-1., wide, 1., palette.gold); }
        // Centre the font's ink, including its own top bearing, on the mark.
        skin.text(text, name, 0, [at[0].round()+if right { 8. } else { 5. }, at[1]], span+1., palette.ivory);
        return Some((area,line,space));
    }
    None
}
