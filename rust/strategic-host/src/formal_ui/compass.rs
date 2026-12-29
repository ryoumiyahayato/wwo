use super::{arc, cornered, globe_radius, inset, palette, Action, Command, Display, Hit, Mesh, Mode, Page, Menu};
use std::{f32::consts::{PI, TAU}, time::Instant};

const TRAVEL_SECONDS: f32 = 0.15;
const RADIUS: f32 = 23.;
const GAP: f32 = 3.;
const SEALS: [(Mode, f32); 4] = [
    (Mode::Geographic,-0.78),(Mode::Political,-0.26),(Mode::Economic,0.26),(Mode::Military,0.78),
];

fn center([w,h]: [f32;2], angle: f32, t: f32) -> [f32;2] {
    let reach = globe_radius(w) + 18. + RADIUS + GAP - 40. * (1. - t);
    let (s,c) = angle.sin_cos();
    [w * 0.5 + s * reach, h - c * reach]
}

#[derive(Default)]
pub(crate) struct Compass {
    open: bool,
    travel: f32,
    last: Option<Instant>,
}

impl Compass {
    pub(crate) fn toggle(&mut self, now: Instant) {
        self.advance(now);
        self.open = !self.open;
        self.last = Some(now);
    }

    // One final redraw is needed when the last fraction of the stroke is consumed.
    pub(crate) fn advance(&mut self, now: Instant) -> bool {
        let Some(last) = self.last else { return false };
        let step = now.saturating_duration_since(last).as_secs_f32() / TRAVEL_SECONDS;
        self.travel = (self.travel + if self.open { step } else { -step }).clamp(0., 1.);
        self.last = (self.travel != if self.open { 1. } else { 0. }).then_some(now);
        true
    }

    pub(crate) fn target(&self, button: Mode) -> Option<Mode> {
        if !self.open || self.travel < 0.5 { return None; }
        Some(button)
    }
}

pub(crate) fn contains(hit: &Hit, point: [f64; 2]) -> bool {
    let [x, y, w, h] = hit.area;
    let [px, py] = point.map(|v| v as f32);
    let bottom = match hit.action {
        Action::Hud(Command::Compass) => y + h,
        Action::Hud(Command::MapSeal(_)) | Action::Search => y + h * 0.5,
        _ => return true,
    };
    (px - x - w * 0.5).hypot(py - bottom) <= w * 0.5
}

// The three seals, search lens and inscription share the same inset metalwork.
fn metal(mesh: &mut Mesh, points: &[[f32;2]], y: f32, r: f32, top: [u8;3], base: [u8;3]) {
    let start = mesh.vertices.len();
    mesh.shape(points, [255;4]);
    for v in &mut mesh.vertices[start..] {
        let t = ((v.position[1] - y) / r + 1.) * 0.5;
        for i in 0..3 {
            v.color[i] = (top[i] as f32 * (1.-t) + base[i] as f32 * t) as u8;
        }
    }
}

fn layers(active: bool, hover: bool) -> [(f32, [u8;3], [u8;3]); 5] {
    let p=palette();
    let rgb=|[r,g,b,_]:[u8;4]| [r,g,b];
    let (bright,dark) = if active && p.style==crate::skin1900::Style::Staff { (p.gold,p.edge) }
        else if active { (p.accent,p.face) }
        else if hover { (p.raised,p.face) }
        else { (p.raised,p.shade) };
    [
        (-1.,rgb(p.line),rgb(p.shade)),
        (0.,rgb(if hover {p.ivory} else {p.gold}),rgb(p.edge)),
        (1.5,rgb(p.edge),rgb(p.gold)),
        (3.,rgb(if active {p.gold} else {p.line}),rgb(p.edge)),
        (4.,rgb(bright),rgb(dark)),
    ]
}

pub(super) fn ink(active:bool,hover:bool)->[u8;4] {
    let p=palette();
    if active && p.style==crate::skin1900::Style::Staff {p.shade} else if active || hover {p.ivory} else {p.gold}
}

pub(super) fn roundel(mesh: &mut Mesh, center @ [x,y]: [f32;2], r: f32, active: bool, hover: bool) {
    for (inset,top,base) in layers(active,hover) {
        let cy = if inset < 0. { y+1. } else { y };
        let radius = r-inset;
        let points: [[f32;2];48] = std::array::from_fn(|i| {
            let (s,c) = (i as f32 * TAU / 48.).sin_cos();
            [x + c*radius, cy + s*radius]
        });
        metal(mesh, &points, cy, radius, top, base);
    }
    if active || hover {
        arc(mesh,center,r-1.,PI,TAU,1.5,palette().ivory);
        arc(mesh,center,r-4.5,0.,TAU,1.,palette().gold);
    }
}

impl Display<'_> {
    pub(super) fn compass_plaque(&self, mesh: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>,
        area @ [x,y,w,h]: [f32;4], label: &str, command: Command, active: bool) {
        let [px,py] = self.cursor.map(|v| v as f32);
        let hover = (x..=x+w).contains(&px) && (y..=y+h).contains(&py);
        let cy = y+h*0.5;
        for (n,top,base) in layers(active,hover) {
            let mut rect = inset(area,n);
            if n < 0. { rect[1]+=1.; }
            metal(mesh,&cornered(rect,9.-n*0.5),rect[1]+rect[3]*0.5,rect[3]*0.5,top,base);
        }
        let label_width = self.skin.width(label,0).max(1.);
        let scale = ((w-32.)/label_width).min(1.);
        let ink = ink(active,hover);
        for u in [x+11.,x+w-11.] {
            mesh.shape(&[[u-2.5,cy],[u,cy-3.],[u+2.5,cy],[u,cy+3.]],ink);
        }
        self.skin.text_scaled(text,label,0,[x+(w-label_width*scale)*0.5,cy-11.*scale,w-30.],ink,scale,false);
        Self::hit(hits,area,command);
    }

    fn show_seals(&self) -> bool {
        self.hud.menu == Menu::None && matches!(self.hud.page, Page::Map | Page::Travel)
            && (self.hud.compass.open || self.hud.compass.travel > 0.)
    }

    // Reserve the final footprints throughout the motion so names only reflow once.
    pub(crate) fn reserve_compass_seals(&self, occupied: &mut Vec<[f32;4]>) {
        let [w,h] = self.size.map(|n| n as f32);
        let edge = globe_radius(w) + 20.;
        occupied.push([w*0.5 - edge, h - edge, edge*2., edge]);
        if !self.show_seals() { return; }
        let size = self.size.map(|n| n as f32);
        let r = RADIUS + 2.;
        occupied.extend(SEALS.map(|(_, angle)| {
            let [x,y] = center(size, angle, 1.);
            [x-r, y-r, r*2., r*2.]
        }));
    }

    pub(super) fn draw_compass_seals(&self, mesh: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let drawer = &self.hud.compass;
        if drawer.travel == 0. || !self.show_seals() { return; }
        let [w,h] = self.size.map(|n|n as f32);
        let edge = globe_radius(w) + 18.;
        let t = 1. - (1. - drawer.travel).powi(3);
        let r = RADIUS * (0.78 + 0.22*t);
        // The atlas keeps the full mode names. Size the English inscriptions
        // together so all four seals share one type size throughout the slide.
        let seals = SEALS.map(|(mode, angle)| {
            let short = match mode {
                Mode::Geographic => "Geo.",
                Mode::Political => "Pol.",
                Mode::Economic => "Econ.",
                Mode::Military => "Mil.",
            };
            let (zh, _) = crate::thematic_map::atlas::catalog::root_label(mode);
            let label = self.skin.choose(zh, short);
            (mode, angle, label, self.skin.width(label, 0).max(1.))
        });
        let common = if self.skin.english() {
            seals.iter().map(|seal| seal.3).fold(1_f32, f32::max)
        } else { 1. };
        for (mode, angle, label, width) in seals {
            let center @ [x,y] = center([w,h], angle, t);
            let hit = Hit { area: [x-r,y-r,r*2.,r*2.], action: Action::Hud(Command::MapSeal(mode)) };
            let hover = drawer.open && contains(&hit,self.cursor);
            let active = self.mode == mode;
            let start = mesh.vertices.len();
            roundel(mesh,center,r,active,hover);
            for sign in [-1.,1.] {
                let cy = y + sign*(r-9.);
                let color = ink(active,hover);
                match palette().style {
                    crate::skin1900::Style::Staff => mesh.line([x-4.,cy],[x+4.,cy],1.,color),
                    crate::skin1900::Style::Walnut =>
                        mesh.shape(&[[x-3.,cy],[x,cy-2.],[x+3.,cy],[x,cy+2.]],color),
                    crate::skin1900::Style::Enamel =>
                        arc(mesh,[x,y],r-9.,sign*1.57-0.32,sign*1.57+0.32,1.2,color),
                }
            }
            let scale = ((r*2. - 13.)/width.max(common)).min(1.);
            let text_start = text.vertices.len();
            self.skin.text_scaled(text,label,0,[x-width*scale*0.5,y-11.*scale,width*scale+1.],
                ink(active,hover),scale,false);
            // The instrument is in an earlier render pass. Fade each vertex
            // across its curved lip while the seals slide out from behind it.
            if t < 1. {
                for v in mesh.vertices[start..].iter_mut().chain(&mut text.vertices[text_start..]) {
                    let distance = (v.position[0]-w*0.5).hypot(v.position[1]-h);
                    v.color[3] = (255. * ((distance-edge)/2.).clamp(0.,1.) * t.min(0.5)*2.) as u8;
                }
            }
            if drawer.target(mode).is_some() { hits.push(hit); }
        }
    }
}
