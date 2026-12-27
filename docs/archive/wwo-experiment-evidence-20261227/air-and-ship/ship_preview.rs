//! Optional native maritime visual sample; no route, entity, or economy state.
use super::*;

pub(crate) const FRAME_COUNT: u32 = 180;
pub(crate) const MPP: f64 = 1.25;
const BAY: Geo = [-74.0384, 40.6889];
const HEADING: DVec2 = DVec2::new(0.89, 0.456_0);
const SPEED_MPS: f64 = 6.0;
const STERN_M: f64 = -48.;
const WAKE_LIFT_M: f64 = 0.035;

pub(crate) fn enabled() -> bool {
    static ACTIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIVE.get_or_init(|| std::env::var_os("WWO_STEAMER_VISUAL_PREVIEW").is_some_and(|value| value=="1"))
}

pub(crate) fn seconds(frame: u32) -> f64 { f64::from(frame)/12. }

fn point(m: f64) -> Geo { shifted(BAY, HEADING.normalize() * m) }

fn path_point(time: f64) -> Geo { point((time - 7.5) * SPEED_MPS) }

pub(crate) fn camera(camera: &mut Camera, size:[u32;2]) {
    // The shipping preview alone may magnify the local camera below its regular
    // gameplay minimum; all renderer and ruler math uses this same meter/pixel.
    camera.focus_at(BAY, camera::MIN_MPP, [0.;2], size);
    camera.north_up();
    camera.oblique=false;
    camera.mpp=MPP;
    camera.update_level();
}

#[derive(Clone, Copy)]
pub(super) struct Models {
    hull: Asset,
    wake: Asset,
}

impl Models {
    pub(super) fn new(catalog:&Catalog<'_>, water:&WaterGeometry)->Option<Self> {
        if !enabled() || !water.water_segment(point(-135.), point(110.)).ok()? {
            return None;
        }
        Some(Self {hull:catalog.get("cargo_steamer_1900").ok()?,wake:catalog.get("ship_wake_plane").ok()?})
    }
    pub(super) fn poses(self, time:f64)->[Pose;4] {
        let [east,north,up]=camera::frame(path_point(time)).map(DVec3::from_array);
        let forward=(east*HEADING.x+north*HEADING.y).normalize();
        let hull=Pose {asset:self.hull,up,forward,scale:1.,lift:0.,roof:1.,pigment:0,limit_mpp:traffic::MAX_MPP};
        let wake=Pose {asset:self.wake,up:(up+forward*(STERN_M/EARTH)).normalize(),lift:WAKE_LIFT_M,..hull};
        // Two short slivers of the same blended foam mesh, beside the bow.
        // The forebody hides their inner tips, and the baked alpha dies aft.
        let right=up.cross(forward).normalize();
        let bow=|side:f64|{
            let arc=(forward + right*side*0.24).normalize();
            let fizz=0.023 *(time*3.6+side*0.53).sin();
            Pose {up:(up + (forward*43. + right*side*3.25)/EARTH).normalize(),
                forward:arc,scale:0.37+fizz,..wake}
        };
        [hull,wake,bow(-1.),bow(1.)]
    }
}

pub(super) fn puffs(rows:&mut Vec<Matrix>, source:&Matrix, time:f64, view:&View)->u32 {
    if rows.len()+4>MAX_PUFFS {return 0;}
    let [x,y,z,origin]=source.0;
    // Manifest's cargo_funnel cap, in the unchanged mesh's meters.
    let cap=[0_f32,17.4,-4.451];
    let [w,h]=view.size.map(|n|(n*view.mpp) as f32);
    for slot in 0..4 {
        let age=(time*0.29 + f64::from(slot)*0.25).rem_euclid(1.) as f32;
        // Short trailing plume: at full age its center is just 20 m aft.
        let lateral=6.*age*age+(age*8.+slot as f32).sin()*age*1.6;
        let rise=13.*age;
        let local=[cap[0]+lateral, cap[1]+rise, cap[2]-20.*age];
        let radius=2.4+4.5*age;
        let alpha=0.43*(1.-age).powf(1.55)*(age/0.11).min(1.);
        let mut p=origin;
        for j in 0..3 {p[j]+=x[j]*local[0]+y[j]*local[1]+z[j]*local[2];}
        p[3]=-2.;
        rows.push(Matrix([[2.*radius/w,0.,0.,1.],[0.,0.,0.,alpha],
            [0.,2.*radius/h,0.,1.],p]));
    }
    4
}

pub(crate) fn readback(frame:u32,draws:[u32;2])->Value {
    let time=seconds(frame);
    serde_json::json!({"frame_index":frame,"seconds":time,"center":BAY,"vessel":path_point(time),
        "hull_length_m":96.,"hull_beam_m":15.,"mesh_scale":1.,"wake_length_m":22.,
        "visual_speed_mps":SPEED_MPS,"visible_meshes":draws[0],"smoke_puffs":draws[1]})
}
