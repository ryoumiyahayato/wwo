//! Vector-only renderer: native HUD and preview use these exact same draw functions.
use super::{dynamics::Sample, tuning::*, Balance, ChipKind, Pan};
use std::f32::consts::TAU;

pub type Color = [u8; 4];
pub trait Canvas {
    /// Points form a convex polygon, compatible with overlay::Mesh::shape.
    fn polygon(&mut self, points: &[[f32; 2]], color: Color);
    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color);
    fn text(&mut self, text: &str, origin: [f32; 2], size: f32, width: f32, color: Color);
}

pub struct Labels<'a> { pub title: &'a str, pub left: &'a str, pub right: &'a str }
impl Default for Labels<'static> {
    fn default() -> Self { Self { title: "交涉 · 筹码天平", left: "我方筹码", right: "对方筹码" } }
}

struct Paint<'a, C> { canvas: &'a mut C, origin: [f32; 2], scale: f32 }
impl<C: Canvas> Paint<'_, C> {
    fn point(&self, p: [f32; 2]) -> [f32; 2] {
        [self.origin[0] + p[0] * self.scale, self.origin[1] + p[1] * self.scale]
    }
    fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        let points: Vec<_> = points.iter().map(|&p| self.point(p)).collect();
        self.canvas.polygon(&points, color);
    }
    fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: Color) {
        self.canvas.line(self.point(a), self.point(b), width * self.scale, color);
    }
    fn text(&mut self, text: &str, p: [f32; 2], size: f32, width: f32, color: Color) {
        self.canvas.text(text, self.point(p), size * self.scale, width * self.scale, color);
    }
    fn rect(&mut self, [x,y,w,h]: [f32;4], color: Color) {
        self.polygon(&[[x,y],[x+w,y],[x+w,y+h],[x,y+h]], color);
    }
    fn ellipse(&mut self, center: [f32;2], radius: [f32;2], color: Color) {
        let points: Vec<_> = (0..40).map(|i| {
            let a = i as f32 * TAU / 40.;
            [center[0] + a.cos()*radius[0], center[1] + a.sin()*radius[1]]
        }).collect();
        self.polygon(&points, color);
    }
    fn ring(&mut self, center: [f32;2], radius: [f32;2], width: f32, color: Color) {
        for i in 0..48 {
            let point = |i| {
                let a = i as f32 * TAU / 48.;
                [center[0] + a.cos()*radius[0], center[1] + a.sin()*radius[1]]
            };
            self.line(point(i),point(i+1),width,color);
        }
    }
}

fn alpha(mut color: Color, opacity: f32) -> Color {
    color[3] = (f32::from(color[3]) * opacity.clamp(0.,1.)).round() as u8;
    color
}

/// Fit an 860×520 design inside any finite positive viewport, preserving its aspect ratio.
/// No input or world-state mutation occurs during painting.
pub fn draw<C: Canvas>(balance: &Balance, canvas: &mut C, rect: [f32;4], labels: &Labels<'_>) {
    let [x,y,w,h] = rect;
    if !rect.iter().all(|n| n.is_finite()) || w <= 0. || h <= 0. { return; }
    let scale = (w / DESIGN_SIZE[0]).min(h / DESIGN_SIZE[1]);
    let mut p = Paint { canvas, scale, origin: [x+(w-860.*scale)*0.5,y+(h-520.*scale)*0.5] };
    p.rect([0.,0.,860.,520.], PANEL);
    p.rect([1.,1.,858.,2.], GOLD);
    p.rect([1.,518.,858.,1.], alpha(GOLD,0.4));
    for x in [18.,842.] { p.line([x,17.],[x,503.],1.,alpha(GOLD,0.18)); }
    p.text(labels.title,[35.,20.],22.,650.,IVORY);
    p.text("WWO",[758.,24.],15.,70.,GOLD);
    p.line([35.,61.],[825.,61.],1.,alpha(GOLD,0.35));
    p.text(labels.left,[74.,77.],15.,240.,GOLD);
    p.text(labels.right,[552.,77.],15.,240.,GOLD);
    let frame = balance.frame();
    p.text(&format!("{:.1}",frame.totals[0]),[74.,99.],25.,240.,IVORY);
    p.text(&format!("{:.1}",frame.totals[1]),[552.,99.],25.,240.,IVORY);
    // Quiet concentric dial behind the instrument.
    for r in [87.,105.,125.] { p.ring([430.,286.],[r,r],1.,alpha(GOLD,0.07)); }
    p.line([430.,159.],[430.,429.],1.,alpha(GOLD,0.18));
    p.ellipse([430.,439.],[93.,10.],[0,0,0,65]);
    p.polygon(&[[382.,421.],[478.,421.],[496.,439.],[364.,439.]], [57,48,37,255]);
    p.rect([376.,418.,108.,7.], GOLD);
    p.polygon(&[[420.,211.],[440.,211.],[449.,418.],[411.,418.]], [111,91,61,255]);
    p.line([427.,218.],[423.,411.],3.,[213,183,126,255]);
    p.line([440.,220.],[445.,411.],2.,[64,57,44,255]);
    let anchor = |pan: Pan| [PIVOT[0]+pan.sign()*ARM*frame.angle.cos(),
        PIVOT[1]+pan.sign()*ARM*frame.angle.sin()];
    let left = anchor(Pan::Left);
    let right = anchor(Pan::Right);
    p.line(left,right,10.,[74,61,43,255]);
    p.line([left[0],left[1]-2.],[right[0],right[1]-2.],4.,GOLD);
    p.polygon(&[[430.,174.],[438.,196.],[430.,213.],[422.,196.]],GOLD);
    p.ellipse(PIVOT,[9.,9.],[66,58,45,255]);
    p.ellipse(PIVOT,[4.,4.],IVORY);
    for pan in [Pan::Left, Pan::Right] {
        let a = anchor(pan);
        let floor = [a[0],a[1]+CHAIN_LENGTH];
        p.ellipse(a,[5.,5.],GOLD);
        for dx in [-91.,91.] {
            p.line([a[0],a[1]+5.],[floor[0]+dx,floor[1]-4.],1.6,alpha(GOLD,0.8));
        }
        p.ellipse([floor[0],floor[1]+14.],[97.,12.],[0,0,0,60]);
        p.ellipse(floor,[101.,13.],[58,54,46,255]);
        p.ellipse([floor[0],floor[1]-3.],[96.,9.],[118,98,65,255]);
        p.polygon(&[[floor[0]-100.,floor[1]],[floor[0]+100.,floor[1]],
            [floor[0]+77.,floor[1]+20.],[floor[0]-77.,floor[1]+20.]], [88,72,49,255]);
        p.line([floor[0]-94.,floor[1]+1.],[floor[0]+94.,floor[1]+1.],2.,[218,183,117,255]);
        for e in balance.entries.iter().filter(|e| e.pan == pan) {
            let (sample, opacity) = e.pose(balance.reduced_motion);
            let slot_x = [0., -53., 53.][e.slot % 3];
            let slot_y = (e.slot / 3) as f32 * -19.;
            let base = [floor[0]+slot_x,floor[1]-6.+slot_y];
            if sample.flash > 0. {
                p.ellipse([base[0],floor[1]-4.],[32.,4.],alpha(GOLD,sample.flash*opacity*0.65));
            }
            match e.chip.kind {
                ChipKind::Material => material(&mut p,base,sample,opacity),
                ChipKind::PowerPromissory => power_promissory(&mut p,base,sample,opacity),
                ChipKind::IdeologyResonance => ideology_resonance(&mut p,base,sample,opacity),
                ChipKind::LeverageThreat => leverage_threat(&mut p,base,sample,opacity),
            }
        }
        let mut entries = balance.entries.iter().filter(|e| e.pan == pan && e.departure.is_none());
        if let Some(e) = entries.next_back() {
            let color = match e.chip.kind { ChipKind::Material => GOLD, ChipKind::PowerPromissory => [207,132,127,255],
                ChipKind::IdeologyResonance => LIGHT, ChipKind::LeverageThreat => STEEL };
            p.ellipse([floor[0]-126.,465.],[3.,3.],color);
            p.text(&e.chip.label,[floor[0]-115.,453.],15.,245.,IVORY);
            let count = balance.entries.iter().filter(|e| e.pan == pan && e.departure.is_none()).count();
            p.text(&format!("× {count}"),[floor[0]-115.,479.],12.,245.,alpha(GOLD,0.8));
        }
    }
}

fn transform(base:[f32;2], sample: Sample, point:[f32;2]) -> [f32;2] {
    let (s,c) = sample.rotation.sin_cos();
    [base[0]+sample.offset[0]+c*point[0]-s*point[1],
        base[1]+sample.offset[1]+s*point[0]+c*point[1]]
}
fn shape<C: Canvas>(p:&mut Paint<'_,C>, base:[f32;2], sample:Sample, points:&[[f32;2]], color:Color) {
    p.polygon(&points.iter().map(|&v|transform(base,sample,v)).collect::<Vec<_>>(),color);
}

fn material<C:Canvas>(p:&mut Paint<'_,C>, base:[f32;2], s:Sample, opacity:f32) {
    shape(p,base,s,&[[-20.,-1.],[20.,-1.],[15.,-14.],[-14.,-14.]],alpha([184,128,43,255],opacity));
    shape(p,base,s,&[[-14.,-14.],[15.,-14.],[9.,-21.],[-9.,-21.]],alpha([249,216,132,255],opacity));
    shape(p,base,s,&[[15.,-14.],[20.,-1.],[14.,-5.],[9.,-21.]],alpha([126,83,27,255],opacity));
    p.line(transform(base,s,[-12.,-13.]),transform(base,s,[11.,-13.]),1.5,alpha(IVORY,opacity));
    let c = transform(base,s,[-7.,-4.]);
    p.ellipse(c,[7.,3.],alpha([241,190,83,255],opacity));
    p.ring(c,[5.,2.],0.7,alpha([145,94,30,255],opacity));
}

fn power_promissory<C:Canvas>(p:&mut Paint<'_,C>, base:[f32;2], s:Sample, opacity:f32) {
    shape(p,base,s,&[[-21.,-1.],[19.,-1.],[23.,-30.],[-18.,-32.]],alpha([211,190,147,255],opacity));
    shape(p,base,s,&[[-18.,-32.],[23.,-30.],[20.,-25.],[-19.,-27.]],alpha([244,225,182,255],opacity));
    for y in [-21.,-16.,-11.] {
        p.line(transform(base,s,[-12.,y]),transform(base,s,[12.,y]),1.,alpha([118,94,64,255],opacity*0.6));
    }
    if s.sealed {
        let c = transform(base,s,[9.,-7.]);
        p.ellipse(c,[6.,5.],alpha(RED,opacity));
        p.ring(c,[4.,3.],0.8,alpha([218,144,120,255],opacity));
        p.line([c[0]-2.,c[1]],[c[0]+2.,c[1]],1.,alpha([218,144,120,255],opacity));
    }
    if s.stamp_opacity > 0. {
        let c = [base[0]+9.,base[1]-7.-s.stamp_height];
        let a = opacity*s.stamp_opacity;
        p.rect([c[0]-12.,c[1]-8.,24.,8.],alpha(RED,a));
        p.rect([c[0]-5.,c[1]-27.,10.,19.],alpha([88,35,37,255],a));
        p.ellipse([c[0],c[1]-28.],[9.,7.],alpha([155,58,58,255],a));
        p.line([c[0]-8.,c[1]-6.],[c[0]+8.,c[1]-6.],1.5,alpha([214,123,103,255],a));
    }
}

fn ideology_resonance<C:Canvas>(p:&mut Paint<'_,C>, base:[f32;2], s:Sample, opacity:f32) {
    let c = transform(base,s,[0.,-5.]);
    for i in 0..RIPPLE_COUNT {
        let age = (s.ripple_age-i as f64*RIPPLE_SPACING_SECONDS)/RIPPLE_SECONDS;
        if (0. ..1.).contains(&age) {
            let radius = 12.+RIPPLE_RADIUS*age as f32;
            let a = ((age*8.).min(1.)*(1.-age)) as f32*opacity;
            p.ring(c,[radius,radius*0.4],2.,alpha(LIGHT,a*0.55));
            p.ring(c,[radius+3.,radius*0.4+2.],4.,alpha(LIGHT,a*0.06));
        }
    }
    p.ellipse(c,[17.,17.],alpha(LIGHT,0.04*opacity));
    p.ellipse(c,[10.,10.],alpha(LIGHT,0.12*opacity));
    p.polygon(&[[c[0],c[1]-7.],[c[0]+5.,c[1]],[c[0],c[1]+7.],[c[0]-5.,c[1]]],alpha(LIGHT,opacity));
    p.line([c[0],c[1]+15.],[base[0],base[1]-1.],1.,alpha(LIGHT,0.22*opacity));
}

fn leverage_threat<C:Canvas>(p:&mut Paint<'_,C>, base:[f32;2], s:Sample, opacity:f32) {
    // Stylized period revolver. Separate convex pieces preserve the native fan triangulation.
    shape(p,base,s,&[[-22.,-24.],[15.,-24.],[15.,-17.],[-22.,-17.]],alpha(STEEL,opacity));
    shape(p,base,s,&[[3.,-21.],[17.,-19.],[14.,-10.],[3.,-11.]],alpha([99,116,131,255],opacity));
    shape(p,base,s,&[[11.,-13.],[18.,-15.],[24.,-2.],[15.,0.]],alpha([98,65,49,255],opacity));
    shape(p,base,s,&[[-1.,-22.],[7.,-22.],[7.,-13.],[-1.,-13.]],alpha([188,197,198,255],opacity));
    p.line(transform(base,s,[-20.,-22.]),transform(base,s,[-3.,-22.]),1.4,alpha(IVORY,opacity));
    p.line(transform(base,s,[14.,-24.]),transform(base,s,[17.,-28.]),2.,alpha(STEEL,opacity));
    p.ring(transform(base,s,[7.,-10.]),[5.,3.5],1.5,alpha(STEEL,opacity));
    p.line(transform(base,s,[15.,-9.]),transform(base,s,[19.,-3.]),1.,alpha([160,112,77,255],opacity));
}
