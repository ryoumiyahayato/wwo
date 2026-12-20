use super::{arc, globe_radius, Action, Command, Display, Hit, Mesh, Mode, Page, Menu};
use std::{f32::consts::{PI, TAU}, time::Instant};

const TRAVEL_SECONDS: f32 = 0.24;
const RADIUS: f32 = 32.;

#[derive(Default)]
pub(crate) struct Compass {
    open: bool,
    travel: f32,
    last: Option<Instant>,
}

impl Compass {
    pub(crate) fn open(&self) -> bool { self.open }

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

    pub(crate) fn target(&self, button: Mode, current: Mode) -> Option<Mode> {
        if !self.open || self.travel < 0.5 { return None; }
        Some(if button == Mode::Political && current == button { Mode::Geographic } else { button })
    }
}

pub(crate) fn contains(hit: &Hit, point: [f64; 2]) -> bool {
    let [x, y, w, h] = hit.area;
    let [px, py] = point.map(|v| v as f32);
    let bottom = match hit.action {
        Action::Hud(Command::Compass) => y + h,
        Action::Hud(Command::MapSeal(_)) => y + h * 0.5,
        _ => return true,
    };
    (px - x - w * 0.5).hypot(py - bottom) <= w * 0.5
}

// A turned metal rim with a lit upper edge. Use the solid HUD pass exclusively.
fn disc(mesh: &mut Mesh, [x,y]: [f32;2], r: f32, top: [u8;3], base: [u8;3]) {
    let points: [[f32;2];48] = std::array::from_fn(|i| {
        let (s,c) = (i as f32 * TAU / 48.).sin_cos();
        [x + c*r, y + s*r]
    });
    let start = mesh.vertices.len();
    mesh.shape(&points, [255;4]);
    for v in &mut mesh.vertices[start..] {
        let t = ((v.position[1] - y) / r + 1.) * 0.5;
        for i in 0..3 {
            v.color[i] = (top[i] as f32 * (1.-t) + base[i] as f32 * t) as u8;
        }
    }
}

impl Display<'_> {
    pub(super) fn draw_compass_seals(&self, mesh: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let drawer = &self.hud.compass;
        if drawer.travel == 0. || self.hud.menu != Menu::None
            || !matches!(self.hud.page, Page::Map | Page::Travel) { return; }
        let [w,h] = self.size.map(|n|n as f32);
        let edge = globe_radius(w) + 18.;
        let t = drawer.travel * drawer.travel * (3. - 2. * drawer.travel);
        let r = RADIUS * (0.60 + 0.40*t);
        let reach = edge - 24. + t * (RADIUS + 69.);
        for (mode, side, zh, en) in [
            (Mode::Political, -1., "政治", "Politics"),
            (Mode::Economic, 0., "经济", "Economy"),
            (Mode::Military, 1., "军事", "Military"),
        ] {
            let angle: f32 = side * (0.61 + 0.35*t);
            let (s,c) = angle.sin_cos();
            let at = |distance| [w*0.5 + s*distance, h - c*distance];
            let center @ [x,y] = at(reach);
            let hit = Hit { area: [x-r,y-r,r*2.,r*2.], action: Action::Hud(Command::MapSeal(mode)) };
            let hover = drawer.open && contains(&hit,self.cursor);
            let active = self.mode == mode;
            let start = mesh.vertices.len();
            if reach-r > edge {
                for (width, color) in [(11.,[48,25,14,255]),(8.,[194,135,65,255]),(3.,[89,48,20,255])] {
                    mesh.line(at(edge),at(reach-r+2.),width,color);
                }
            }
            disc(mesh, [x+1.,y+2.],r+1.5,[51,29,16],[27,14,8]);
            disc(mesh, center,r,[255,225,150],[127,66,26]);
            disc(mesh, center,r-2.,[119,65,28],[246,187,91]);
            disc(mesh, center,r-5.,[255,218,135],[141,81,36]);
            let (bright,dark) = if active { ([160,62,33],[78,19,12]) }
                else if hover { ([140,89,45],[78,39,22]) }
                else { ([93,58,34],[46,24,17]) };
            disc(mesh, center,r-6.5,bright,dark);
            if active || hover {
                arc(mesh,center,r-1.,PI,TAU,2.,[255,241,179,255]);
                arc(mesh,center,r-8.5,0.,TAU,1.,[255,207,116,255]);
            }
            for sign in [-1.,1.] {
                let cy = y + sign*(r-14.);
                mesh.shape(&[[x-3.,cy],[x,cy-2.],[x+3.,cy],[x,cy+2.]], [250,203,119,255]);
            }
            let label = self.skin.choose(zh,en);
            let width = self.skin.width(label,0).max(1.);
            let scale = ((r*2. - 18.)/width).min(1.08);
            let text_start = text.vertices.len();
            self.skin.text_scaled(text,label,0,[x-width*scale*0.5,y-11.*scale,width*scale+1.],
                if active || hover { [255,244,199,255] } else { [248,214,152,255] },scale,false);
            // The instrument is in an earlier render pass. Fade each vertex
            // across its curved lip while the seals slide out from behind it.
            if t < 1. {
                for v in mesh.vertices[start..].iter_mut().chain(&mut text.vertices[text_start..]) {
                    let distance = (v.position[0]-w*0.5).hypot(v.position[1]-h);
                    v.color[3] = (255. * ((distance-edge)/6.).clamp(0.,1.) * t.min(0.5)*2.) as u8;
                }
            }
            if drawer.target(mode,self.mode).is_some() { hits.push(hit); }
        }
    }
}
