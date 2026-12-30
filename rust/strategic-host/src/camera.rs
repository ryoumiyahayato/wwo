use std::f64::consts::{FRAC_PI_2, PI};

pub const EARTH: f64 = 6_371_008.8;
pub const ENTER: f64 = 5500.;
pub const EXIT: f64 = 7000.;
const LOCAL_ENTER: f64 = 200.;
const LOCAL_EXIT: f64 = 280.;
pub const CITY_INK_MPP: f64 = 900.;
pub const SCALE_TARGET_PIXELS: f64 = 80.;
pub const MIN_MPP: f64 = 25.5;
pub type V3 = [f64; 3];

pub fn dot(a: V3, b: V3) -> f64 { a[0]*b[0] + a[1]*b[1] + a[2]*b[2] }
fn cross(a: V3,b: V3) -> V3 {
    [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
}
fn norm(a: V3) -> f64 { dot(a,a).sqrt() }
fn scale(v: V3,k: f64) -> V3 { v.map(|x| x*k) }
fn add(a: V3,b: V3) -> V3 { std::array::from_fn(|i| a[i]+b[i]) }
fn unit(v: V3) -> V3 { scale(v, 1./norm(v)) }
pub fn frame([lon,lat]: [f64;2]) -> [V3;3] {
    let (sl,cl)=lon.to_radians().sin_cos();
    let (sp,cp)=lat.to_radians().sin_cos();
    [[cl,0.,-sl],[-sl*sp,cp,-cl*sp],[sl*cp,sp,cl*cp]]
}
pub fn geographic(v: V3) -> [f64;2] {
    [v[0].atan2(v[2]).to_degrees(),v[1].clamp(-1.,1.).asin().to_degrees()]
}
pub fn smooth(low:f64,high:f64,x:f64)->f64 {
    let t=((x-low)/(high-low)).clamp(0.,1.);
    t*t*(3.-2.*t)
}
// Invert (1-t) sin(a) + t a. Solve for b = pi/2 - a to retain
// precision at the horizon. Keep in sync with chart_angle in globe.wgsl.
fn chart_angle(r: f64, t: f64) -> f64 {
    if t == 0. { return r.min(1.).asin(); }
    if t == 1. { return r; }
    let d = (1. + t * (FRAC_PI_2 - 1.) - r).max(0.);
    let mut b = 2. * d / (t + (t*t + 2. * (1.-t) * d).sqrt());
    for _ in 0..3 {
        let s = (0.5*b).sin();
        b -= (t*b + 2. * (1.-t)*s*s - d) / (t + (1.-t)*b.sin());
    }
    (FRAC_PI_2 - b).clamp(0., FRAC_PI_2)
}
fn rotation(v: V3,axis:V3,angle:f64)->V3 {
    let (s,c)=angle.sin_cos();
    add(add(scale(v,c),scale(cross(axis,v),s)),scale(axis,dot(axis,v)*(1.-c)))
}

#[derive(Clone,Copy,PartialEq)]
pub enum Level { World, Region, Local }

#[derive(Clone, PartialEq)]
pub struct Camera {
    pub axes: [V3;3],
    pub mpp:f64,
    pub screen_offset_x: f64,
    pub level:Level,
    pub local_models: bool,
    pub oblique: bool,
    region: Option<Region>,
    focus_point: Option<FocusPoint>,
}

// Keep the input before rotation and atan2 can lose its last bit. The axes
// are public, so even a direct replacement must invalidate this provenance.
#[derive(Clone, Copy, PartialEq)]
struct FocusPoint {
    point: [f64;2],
    axes: [V3;3],
    north: bool,
}

#[derive(Clone, PartialEq)]
struct Region {
    axes: [V3;3],
    offset: [f64;2],
    bearing: f64,
}

pub(crate) struct PointProjection {
    pub(crate) axes: [V3; 3],
    pub(crate) center: [f64; 2],
    pub(crate) blend: f64,
    pub(crate) pitch_cos: f64,
    scale: f64,
}

impl PointProjection {
    pub(crate) fn project(&self, v: V3) -> Option<[f64; 2]> {
        let [x, y, z] = self.axes.map(|axis| dot(v, axis));
        if z < 0. { return None; }
        let r = x.hypot(y);
        let a = r.atan2(z);
        let t = self.blend;
        let k = if r > 1e-12 { (1. - t) + t * a / r } else { 1. };
        let scale = self.scale * k;
        Some([self.center[0] + x * scale, self.center[1] - y * scale * self.pitch_cos])
    }
}

impl Region {
    fn basis(&self) -> [V3;3] {
        let axis = self.axes[2];
        self.axes.map(|v| rotation(v, axis, -self.bearing))
    }
}

impl Camera {
    pub fn new(size:[u32;2]) -> Self {
        let mpp=Self::overview(size);
        Self { axes:frame([2.3522,48.8566]),mpp,level:Level::World,screen_offset_x:0.,
            local_models:false,oblique:true,region:None,focus_point:None }
    }
    pub fn overview([width,height]:[u32;2]) -> f64 {
        EARTH / ((f64::from(height)/2.55).min(f64::from(width)*0.49)*1.05)
    }
    pub fn blend(&self) -> f64 { 1. - smooth(ENTER, EXIT, self.mpp) }
    pub fn pitch(&self) -> f64 {
        if self.local_models && self.oblique && self.region.is_some() {
            0.84 * (1. - smooth(30., 150., self.mpp))
        } else { 0. }
    }
    pub fn coordinates(&self) -> [f64;2] { geographic(self.axes[2]) }
    fn centered_focus(&self) -> Option<FocusPoint> {
        self.focus_point.filter(|focus| self.screen_offset_x == 0. && self.axes == focus.axes
            && self.region.as_ref().is_none_or(|region| region.offset == [0.;2]
                && (!focus.north || (region.bearing == 0. && region.axes == self.axes))))
    }
    fn remember_focus(&mut self, point: [f64;2], north: bool) {
        let valid = point[0].abs() < 180. && point[1].abs() < 90. && self.screen_offset_x == 0.
            && self.region.as_ref().is_none_or(|region| region.offset == [0.;2]);
        self.focus_point = valid.then_some(FocusPoint { point, axes: self.axes, north });
        if valid && north {
            // A completed north-up flight can enter a region through update_level,
            // which otherwise rebuilds the same basis via geographic coordinates.
            if let Some(region) = &mut self.region {
                *region = Region { axes: self.axes, offset: [0.;2], bearing: 0. };
            }
        }
    }
    fn screen_center(&self, size: [u32; 2]) -> [f64; 2] {
        [f64::from(size[0]) * (0.5 + self.screen_offset_x), f64::from(size[1]) * 0.5]
    }
    pub fn projection(&self, size: [u32;2]) -> ([V3;3], [f64;2]) {
        let mut center = self.screen_center(size);
        let Some(region) = &self.region else {return (self.axes, center);};
        for (value, offset) in center.iter_mut().zip(region.offset) {*value += offset;}
        (region.basis(), center)
    }
    pub fn vector(&self, p:[f64;2], size:[u32;2]) -> Option<V3> {
        let (axes, center) = self.projection(size);
        let x=(p[0]-center[0])*self.mpp/EARTH;
        let y=(center[1]-p[1])*self.mpp/(EARTH*self.pitch().cos());
        let r=x.hypot(y);
        let t=self.blend();
        if r>1.+t*(FRAC_PI_2-1.) { return None; }
        if r<1e-12 { return Some(axes[2]); }
        let a=chart_angle(r,t);
        let k=a.sin()/r;
        Some(unit(add(add(scale(axes[0],x*k),scale(axes[1],y*k)),scale(axes[2],a.cos()))))
    }
    pub fn geographic_at(&self, p: [f64;2], size: [u32;2]) -> Option<[f64;2]> {
        let v = self.vector(p, size)?;
        let mut point = geographic(v);
        // Only the exact center column of a north-up view follows the input
        // meridian. Beyond a pole that column is on the opposite meridian.
        let forward = self.axes[2];
        if p[0] == self.screen_center(size)[0] && point[1].abs() < 90.
            && v[0]*forward[0] + v[2]*forward[2] > 0. {
            if let Some(focus) = self.centered_focus().filter(|focus| focus.north) {
                point[0] = focus.point[0];
            }
        }
        Some(point)
    }
    pub(crate) fn point_projection(&self, size: [u32; 2]) -> PointProjection {
        let (axes, center) = self.projection(size);
        PointProjection { axes, center, blend: self.blend(), pitch_cos: self.pitch().cos(),
            scale: EARTH / self.mpp }
    }
    pub fn project_vec(&self,v:V3,size:[u32;2]) -> Option<[f64;2]> {
        self.point_projection(size).project(v)
    }
    pub fn project(&self,p:[f64;2],size:[u32;2])->Option<[f64;2]> { self.project_vec(frame(p)[2],size) }
    fn align(&mut self, before:V3,after:V3) {
        let axis=cross(after,before);
        let sine=norm(axis);
        if sine>1e-12 {
            let a=sine.atan2(dot(after,before));
            self.axes=self.axes.map(|v|rotation(v,scale(axis,1./sine),a));
            self.axes[2]=unit(self.axes[2]);
            self.axes[0]=unit(cross(self.axes[1],self.axes[2]));
            self.axes[1]=cross(self.axes[2],self.axes[0]);
        }
    }
    pub fn drag(&mut self, a:[f64;2],b:[f64;2],size:[u32;2]) {
        if a != b { self.focus_point = None; }
        if let Some(region) = &mut self.region {
            for i in 0..2 {region.offset[i] += b[i]-a[i];}
            self.constrain_region(size);
            return;
        }
        if let (Some(first),Some(last))=(self.vector(a,size),self.vector(b,size)) {
            self.align(first,last);
        } else {
            let x=-(b[0]-a[0])*self.mpp/EARTH;
            let y=-(b[1]-a[1])*self.mpp/EARTH;
            self.axes=self.axes.map(|v|rotation(v,self.axes[1],x));
            self.axes=self.axes.map(|v|rotation(v,self.axes[0],y));
        }
    }
    pub fn reset(&mut self,size:[u32;2]) {
        *self=Self::new(size);
    }

    pub fn set_scale(&mut self,mpp:f64) {
        self.mpp=mpp.max(MIN_MPP);
        self.update_level();
    }
    pub fn bearing_drag(&mut self, a:[f64;2],b:[f64;2],size:[u32;2]) {
        if a != b { self.focus_point = None; }
        let compression=self.pitch().cos();
        let mid = self.screen_center(size);
        if let Some(region) = &mut self.region {
            let angle = (b[0]-a[0])*0.008;
            let (sine,cosine) = angle.sin_cos();
            let [x,y] = [mid[0]+region.offset[0]-a[0],(mid[1]+region.offset[1]-a[1])/compression];
            region.offset = [a[0]-mid[0]+x*cosine-y*sine,a[1]-mid[1]+(x*sine+y*cosine)*compression];
            region.bearing += angle;
            self.constrain_region(size);
            return;
        }
        let [x, y] = mid;
        let angle=(a[1]-y).atan2(a[0]-x)-(b[1]-y).atan2(b[0]-x);
        self.axes=self.axes.map(|v|rotation(v,self.axes[2],angle));
    }
    pub fn zoom(&mut self, point:[f64;2],factor:f64,size:[u32;2]) {
        let mpp=(self.mpp*factor).clamp(MIN_MPP,Self::overview(size)/0.74);
        if mpp!=self.mpp {self.scale_at(point,mpp,size);}
    }

    fn scale_at(&mut self,point:[f64;2],mpp:f64,size:[u32;2]) {
        if point != self.screen_center(size) { self.focus_point = None; }
        let before=self.vector(point,size);
        self.mpp=mpp;
        self.update_level();
        if let Some(before)=before {
            if let Some(region) = &mut self.region {
                region.offset=[0.;2];
                if let Some(projected)=self.project_vec(before,size) {
                    self.region.as_mut().unwrap().offset=std::array::from_fn(|i|point[i]-projected[i]);
                }
                self.constrain_region(size);
            } else if let Some(after)=self.vector(point,size) {self.align(before,after);}
            self.update_level();
        }
    }
    pub fn toggle_oblique(&mut self, size:[u32;2]) {
        let center=self.screen_center(size);
        let anchor=self.vector(center,size);
        self.oblique=!self.oblique;
        if let Some(projected)=anchor.and_then(|v|self.project_vec(v,size)) {
            self.drag(projected,center,size);
        }
    }
    pub fn focus(&mut self,point:[f64;2],mpp:f64,_size:[u32;2]) {
        self.region=None;
        let target=frame(point);
        if dot(target[2],self.axes[2])< -0.99999 {self.axes=target;}
        else {self.align(target[2],self.axes[2]);}
        self.set_scale(mpp);
        self.remember_focus(point, self.axes == target);
    }
    pub fn focus_at(&mut self, point:[f64;2], mpp:f64, offset:[f64;2], size:[u32;2]) {
        self.focus_point = None;
        let mpp=mpp.max(MIN_MPP);
        self.axes=frame(point);
        self.mpp=mpp;
        self.region=(mpp<=ENTER).then_some(Region {axes:self.axes,offset,bearing:0.});
        if self.region.is_some() {
            self.constrain_region(size);
        } else {
            let mid=self.screen_center(size);
            self.drag(mid,[mid[0]+offset[0],mid[1]+offset[1]],size);
        }
        self.update_level();
        if offset == [0.;2] { self.remember_focus(point, true); }
    }
    pub fn focus_toward(&mut self, target: [f64; 2], t: f64, destination_scale: f64) {
        self.focus_point = None;
        self.region=None;
        let destination = frame(target);
        let axis = destination[2];
        let start = self.axes[2];
        let angle = dot(start, axis).clamp(-1., 1.).acos();
        let route = cross(start, axis);
        let route_axis = if norm(route) < 1e-9 { self.axes[1] } else { unit(route) };
        self.axes = self.axes.map(|v| rotation(v, route_axis, angle * t));
        if t == 1. {
            self.axes = destination;
        } else {
            let north = frame(self.coordinates())[1];
            let correction = dot(north, self.axes[0]).atan2(dot(north, self.axes[1]));
            self.axes = self.axes.map(|v| rotation(v, self.axes[2], -correction * t));
        }
        let start=self.mpp.ln();
        self.set_scale((start + (destination_scale.max(MIN_MPP).ln() - start) * t).exp());
        if t == 1. { self.remember_focus(target, true); }
    }
    pub fn north_up(&mut self) {
        let focus = self.centered_focus();
        self.axes=frame(focus.map_or_else(|| self.coordinates(), |f| f.point));
        self.focus_point = focus.map(|f| FocusPoint { axes: self.axes, north: true, ..f });
        if let Some(region)=&mut self.region {
            *region=Region {axes:self.axes,offset:[0.;2],bearing:0.};
        }
    }
    pub fn constrain_region(&mut self, size:[u32;2]) {
        let mid = self.screen_center(size);
        let Some(region)=&mut self.region else {return;};
        let half_diagonal = f64::from(size[0]).hypot(f64::from(size[1]))*0.5;
        let limit = (9_000_000./self.mpp-half_diagonal).max(0.);
        let distance = region.offset[0].hypot(region.offset[1]);
        if distance>limit {region.offset=region.offset.map(|value|value*limit/distance);}
        let anchor=region.axes[2];
        let basis=region.basis();
        if let Some(center)=self.vector(mid,size) {
            let path=cross(anchor,center);
            let sine=norm(path);
            self.axes=if sine>1e-12 {
                basis.map(|v| rotation(v,scale(path,1./sine),sine.atan2(dot(anchor,center))))
            } else {basis};
            // Keep small-scale map coordinates close to the viewport for GPU precision.
            if distance> (50_000./self.mpp).max(half_diagonal*4.) {
                self.region=Some(Region {axes:self.axes,offset:[0.;2],bearing:0.});
            }
        }
    }
    pub fn update_level(&mut self) {
        if self.mpp>=EXIT {
            self.region=None;
        } else if self.region.is_none() && self.mpp<=ENTER {
            let axes=frame(self.coordinates());
            let bearing=-dot(axes[1],self.axes[0]).atan2(dot(axes[1],self.axes[1]));
            self.region=Some(Region {axes,offset:[0.;2],bearing});
        }
        self.level=match self.level {
            _ if self.region.is_none() => Level::World,
            Level::Local if self.mpp<LOCAL_EXIT => Level::Local,
            _ if self.mpp<=LOCAL_ENTER => Level::Local,
            _ => Level::Region,
        };
    }
    pub fn extent(&self,size:[u32;2],extra:f64) -> f64 {
        let height=f64::from(size[1])/self.pitch().cos();
        let r=(f64::from(size[0]).hypot(height)*0.5+extra)*self.mpp/EARTH;
        chart_angle(r.min(PI), self.blend())
    }
}

pub fn fit_bounds(bounds:[f64;4],size:[u32;2])->Option<([f64;2],f64)> {
    let [west, south, mut east, north] = bounds;
    if east < west {
        east += 360.;
    }
    if east <= west || east - west > 360. || north <= south {
        return None;
    }
    let lon = (west + east) / 2.;
    let center = [(lon + 180.).rem_euclid(360.) - 180., (south + north) / 2.];
    let axes = frame(center);
    let mut extent = [0f64; 2];
    for i in 0..=12 {
        for j in 0..=12 {
            let unit = frame([west+(east-west)*f64::from(i)/12., south+(north-south)*f64::from(j)/12.])[2];
            let [x, y, z] = axes.map(|axis| dot(axis, unit));
            if z <= 0. {
                return Some((center, Camera::overview(size)));
            }
            let chord = x.hypot(y);
            let factor = if chord > 1e-10 { chord.atan2(z)/chord } else { 1. };
            extent[0] = extent[0].max(x.abs()*factor);
            extent[1] = extent[1].max(y.abs()*factor);
        }
    }
    let viewport = [(f64::from(size[0])-80.).max(180.), (f64::from(size[1])-180.).max(240.)];
    let scale = 2.32*EARTH*(extent[0]/viewport[0]).max(extent[1]/viewport[1]);
    Some((center, scale.clamp(MIN_MPP, Camera::overview(size)/0.74)))
}

pub fn inside([x,y]:[f64;2],[w,s,e,n]:[f64;4])->bool { w<=x && x<=e && s<=y && y<=n }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_projection_round_trip_in_both_levels() {
        let size = [1920, 1080];
        let mut camera = Camera::new(size);
        for start in [EXIT, ENTER] {
            camera.focus([179.9, 63.], start, size);
            for mpp in [5501., 5875., 6250., 6625., 6999.] {
                camera.set_scale(mpp);
                assert!(camera.level == if start == EXIT { Level::World } else { Level::Region });
                let t = camera.blend();
                assert!(t > 0. && t < 1.);
                for a in [0.001_f64, 0.45, 1.2, FRAC_PI_2 - 0.0001] {
                    let [east, _, front] = camera.projection(size).0;
                    let v = add(scale(east, a.sin()), scale(front, a.cos()));
                    let pixel = camera.project_vec(v, size).unwrap();
                    let restored = camera.vector(pixel, size).unwrap();
                    assert!(norm(cross(v, restored)) < 1e-8);
                }
            }
        }
    }

    #[test]
    fn projection_and_zoom_anchor() {
        let size=[1280,720];
        let p=[905.,278.];
        for start in [[2.35,48.86],[179.95,4.],[-170.,89.9],[0.,-89.8]] {
            let mut camera=Camera::new(size);
            camera.focus(start,7300.,size);
            let anchor=camera.vector(p,size).unwrap();
            for _ in 0..20 {
                camera.zoom(p,1./1.22,size);
                let result=camera.project_vec(anchor,size).unwrap();
                assert!((result[0]-p[0]).abs()<0.001 && (result[1]-p[1]).abs()<0.001);
            }
            for _ in 0..20 {camera.zoom(p,1.22,size);}
            let restored=camera.project_vec(anchor,size).unwrap();
            assert!((restored[0]-p[0]).abs()<0.001);
            assert!(camera.level==Level::World);
        }
    }

    #[test]
    fn close_zoom_and_pan_use_the_same_scale_in_city_and_countryside() {
        let ruler_metres = MIN_MPP * SCALE_TARGET_PIXELS;
        assert!((2000.0..5000.0).contains(&ruler_metres));
        let size=[1280,720];
        let pointer=[1040.,445.];
        for start in [[2.46,48.86],[0.11,51.52],[179.98,4.]] {
            let mut camera=Camera::new(size);
            camera.local_models=true;
            camera.focus(start,34.,size);
            let anchor=camera.vector(pointer,size).unwrap();
            for _ in 0..24 { camera.zoom(pointer,1./1.22,size); }
            assert_eq!(camera.mpp,MIN_MPP);
            let result=camera.project_vec(anchor,size).unwrap();
            assert!((result[0]-pointer[0]).abs()<0.001 && (result[1]-pointer[1]).abs()<0.001);

            // Travel far enough to rebase the regional projection at this scale.
            let center=camera.axes[2];
            for _ in 0..140 {
                camera.drag([875.,360.],[535.,360.],size);
                camera.update_level();
                assert_eq!(camera.mpp,MIN_MPP);
            }
            assert!(dot(center,camera.axes[2]).acos()*EARTH > 60_000.);
            let (_,origin)=camera.projection(size);
            assert!(origin[0].abs()*camera.mpp < 50_000.);
            camera.zoom(pointer,1.22,size);
            assert_eq!(camera.mpp,MIN_MPP*1.22);
        }
    }
}
