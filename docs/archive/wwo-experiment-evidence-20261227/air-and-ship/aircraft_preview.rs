use super::{Lod, ModelAsset, ModelKey, ModelPose, VisibleModel};
use crate::camera::{self, Camera};
use glam::Mat4;
use std::{f64::consts::TAU, sync::OnceLock, time::Instant};

// Exact existing private WWO Aircraft20 Base v1 transport twin LOD2.
pub(super) const GLB: &[u8] =
    include_bytes!("../../../../assets/military-map-preview/transport_twin_19_lod2.glb");

pub(super) const KEY: ModelKey = ModelKey {
    asset: ModelAsset::AircraftPreview,
    lod: Lod::Single,
};

const PARIS: [f64; 2] = [2.3522, 48.8566];
const PERIOD_SECONDS: f64 = 6.0;

pub(crate) fn enabled() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        matches!(
            std::env::var("WWO_AIRCRAFT_MAP_PREVIEW").as_deref(),
            Ok("1" | "flight" | "follow")
        )
    })
}

pub(crate) fn in_view(camera: &Camera, size: [u32; 2]) -> bool {
    if !(0.0..=350.0).contains(&camera.mpp) || camera.mpp == 0.0 {
        return false;
    }
    camera.project(PARIS, size).is_some_and(|[x, y]| {
        x >= 0.0 && y >= 0.0 && x < f64::from(size[0]) && y < f64::from(size[1])
    })
}

pub(crate) fn model(camera: &Camera, size: [u32; 2], seconds: f64) -> Option<VisibleModel> {
    // Paris is a display reference only. No airport, roster or combat state.
    let angle = seconds.rem_euclid(PERIOD_SECONDS) * TAU / PERIOD_SECONDS;
    let (sin, cos) = angle.sin_cos();
    let radius = (camera.mpp * 74.0).clamp(160.0, 26_000.0);
    let [east, north, up] = camera::frame(PARIS);
    let angular = radius / camera::EARTH;
    let pos = std::array::from_fn(|i| {
        up[i] * angular.cos() + (east[i] * cos - north[i] * sin) * angular.sin()
    });
    let scale = camera.mpp * 38.0 / 29.0;
    let mut model = ModelPose {
        key: KEY,
        anchor: camera::geographic(pos),
        heading: 180.0 - angle.to_degrees(),
        datum: -camera.mpp * 18.0,
        dimensions: [scale; 3],
        bounds: ([-16.0, -4.0, -11.0], [16.0, 5.0, 11.0]),
    }
    .project(None, camera, camera.pitch(), size)?;
    model.clip_from_model = (Mat4::from_cols_array_2d(&model.clip_from_model)
        * Mat4::from_rotation_z(8.0_f32.to_radians()))
    .to_cols_array_2d();
    Some(model)
}

pub(super) const CIVIL_GLB: &[u8] =
    include_bytes!("../../../../assets/military-map-preview/civil-four-engine-lod2.glb");
pub(super) const GULL_GLB: &[u8] =
    include_bytes!("../../../../assets/military-map-preview/gull-silhouette-lod2.glb");
const CIVIL: ModelKey = ModelKey {
    asset: ModelAsset::CivilPreview,
    lod: Lod::Single,
};
const GULL: ModelKey = ModelKey {
    asset: ModelAsset::GullPreview,
    lod: Lod::Single,
};
pub(super) fn opening_keys() -> impl Iterator<Item = ModelKey> {
    [
        (enabled() && !flight_enabled()).then_some(KEY),
        flight_enabled().then_some(CIVIL),
        (flight_enabled() && !follow_enabled()).then_some(GULL),
    ]
    .into_iter()
    .flatten()
}
pub(super) fn civil_livery(mesh: &mut super::ModelMesh) {
    // Paint only: white/silver surfaces, navy belly and a muted blue tail.
    // Mesh geometry and original propellers are unchanged.
    for vertex in &mut mesh.vertices {
        let [r, g, b, _] = vertex.color;
        let [x, y, z] = vertex.position;
        if r > 0.43 && (r - g).abs() < 0.14 && (g - b).abs() < 0.14 {
            vertex.color = if (x.abs() < 1.85 && y < -0.30) || (x.abs() < 2.7 && z > 6.5 && y > 1.6)
            {
                [0.12, 0.31, 0.55, 1.0]
            } else {
                [0.87, 0.90, 0.88, 1.0]
            };
        }
    }
}

const BERLIN: [f64; 2] = [13.405, 52.52];
const RURAL_VIEW: [f64; 2] = [3.243, 48.325];
const ARRIVE: [f64; 2] = [2.4042, 48.8566];
const CLOSE_MPP: f64 = 31.25; // native ruler: 31.25 * 80px -> 2,000 m graduation
const ROUTE_SECOND: f64 = 11.5;
const ORBIT_SECOND: f64 = 16.5;
const VFX_SECOND: f64 = 19.5;
pub(crate) const FLIGHT_FPS: u32 = 12;
const FLIGHT_FRAMES: u32 = 318;
const FOLLOW_FRAMES: u32 = 180;
const FOLLOW_MPP: f64 = 420.0;

fn follow_enabled() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        matches!(
            std::env::var("WWO_AIRCRAFT_MAP_PREVIEW").as_deref(),
            Ok("follow")
        )
    })
}
pub(crate) fn frame_count() -> u32 {
    if follow_enabled() {
        FOLLOW_FRAMES
    } else {
        FLIGHT_FRAMES
    }
}
fn follow_pose(seconds: f64) -> [f64; 2] {
    let t = ease((seconds - 1.0) / 12.8);
    curve([BERLIN, [10.8, 52.28], [4.64, 49.68], PARIS], t)
}
fn follow_stage(seconds: f64) -> &'static str {
    if seconds <= 1.0 {
        "Berlin"
    } else if seconds < 13.8 {
        "following"
    } else {
        "Paris"
    }
}

pub(crate) fn flight_enabled() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        matches!(
            std::env::var("WWO_AIRCRAFT_MAP_PREVIEW").as_deref(),
            Ok("flight" | "follow")
        )
    })
}
#[derive(Clone, Copy)]
pub(crate) enum FlightClock {
    Live(Instant),
    Sample(u32),
}
impl FlightClock {
    pub(crate) fn seconds(self, now: Instant) -> f64 {
        let time = match self {
            Self::Live(start) => now.saturating_duration_since(start).as_secs_f64(),
            Self::Sample(index) => (index as f64) / f64::from(FLIGHT_FPS),
        };
        time.min((frame_count() - 1) as f64 / f64::from(FLIGHT_FPS))
    }
    pub(crate) fn running(self, now: Instant) -> bool {
        matches!(self, Self::Live(start)
            if now.saturating_duration_since(start).as_secs_f64() < f64::from(frame_count()) / f64::from(FLIGHT_FPS))
    }
}

struct FlightPose {
    center: [f64; 2],
    mpp: f64,
    plane: [f64; 2],
    height_px: f64,
    bank: f64,
    stage: &'static str,
}
fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn pair(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    std::array::from_fn(|j| mix(a[j], b[j], t))
}
fn curve(points: [[f64; 2]; 4], t: f64) -> [f64; 2] {
    let [a, b, c, d] = points;
    pair(
        pair(pair(a, b, t), pair(b, c, t), t),
        pair(pair(b, c, t), pair(c, d, t), t),
        t,
    )
}
fn flight(seconds: f64) -> FlightPose {
    if seconds >= VFX_SECOND {
        let t = (seconds - VFX_SECOND) / 6.4;
        let a = t * TAU;
        return FlightPose {
            center: RURAL_VIEW,
            mpp: CLOSE_MPP,
            plane: [
                RURAL_VIEW[0] - 0.077 + 0.049 * a.cos(),
                RURAL_VIEW[1] + 0.016 + 0.035 * a.sin(),
            ],
            height_px: 21.,
            bank: 9.0,
            stage: "vfx-demo",
        };
    }
    let takeoff = ((seconds - 0.7) / 2.3).clamp(0.0, 1.0);
    let progress = if seconds < 3.0 {
        0.10 * takeoff * takeoff
    } else {
        mix(
            0.10,
            1.0,
            ((seconds - 3.0) / (ROUTE_SECOND - 3.0)).clamp(0.0, 1.0),
        )
    };
    let approaching = ease((seconds - 8.0) / (ROUTE_SECOND - 8.0));
    let broadening = ease((seconds - 1.45) / 3.5);
    let airborne = 25.0 * ease((seconds - 0.9) / 2.6);
    let base_path = curve([BERLIN, [10.6, 52.52], [2.4042, 48.42], ARRIVE], progress);
    if seconds < ROUTE_SECOND {
        let wide_center = pair(pair(BERLIN, PARIS, 0.49), base_path, 0.45);
        let early_center = pair(BERLIN, base_path, 0.55 * ease((seconds - 0.7) / 0.95));
        let center = pair(
            pair(early_center, wide_center, broadening),
            PARIS,
            approaching,
        );
        return FlightPose {
            center,
            mpp: mix(mix(CLOSE_MPP, 1350., broadening), CLOSE_MPP, approaching),
            plane: base_path,
            height_px: airborne,
            bank: -4.0 * (progress * std::f64::consts::PI).sin(),
            stage: if seconds < 3.0 { "takeoff" } else { "cruise" },
        };
    }
    if seconds < ORBIT_SECOND {
        let t = (seconds - ROUTE_SECOND) / (ORBIT_SECOND - ROUTE_SECOND);
        let angle = t * TAU;
        return FlightPose {
            center: PARIS,
            mpp: CLOSE_MPP,
            plane: [
                PARIS[0] + 0.052 * angle.cos(),
                PARIS[1] + 0.035 * angle.sin(),
            ],
            height_px: 25.,
            bank: 9.0 * ease(t / 0.15) * ease((1.0 - t) / 0.15),
            stage: "arrive-orbit",
        };
    }
    let t = ((seconds - ORBIT_SECOND) / 2.0).clamp(0.0, 1.0);
    FlightPose {
        center: PARIS,
        mpp: CLOSE_MPP,
        plane: curve(
            [ARRIVE, [2.4042, 48.901], [2.37, 48.914], [2.328, 48.868]],
            t,
        ),
        height_px: 25. * (1.0 - ease(t)),
        bank: 0.,
        stage: "land",
    }
}

pub(crate) fn flight_camera(seconds: f64, camera: &mut Camera, size: [u32; 2]) {
    if follow_enabled() {
        camera.focus_at(follow_pose(seconds), FOLLOW_MPP, [0., 0.], size);
        return;
    }
    let p = flight(seconds);
    camera.focus_at(p.center, p.mpp, [0., 0.], size);
}

pub(crate) fn flight_debug(seconds: f64) -> serde_json::Value {
    if follow_enabled() {
        return serde_json::json!({"seconds":seconds,"plane":follow_pose(seconds),
            "stage":follow_stage(seconds),"model":CIVIL.model(),"appearance":"lit-transport-mesh"});
    }
    let p = flight(seconds);
    serde_json::json!({"seconds":seconds,"plane":p.plane,"height_px":p.height_px,"stage":p.stage,
        "model":if seconds >= VFX_SECOND { GULL.model() } else { CIVIL.model() },
        "vfx_phase":(seconds>=VFX_SECOND).then_some(seconds-VFX_SECOND)})
}

pub(crate) fn flight_model(camera: &Camera, size: [u32; 2], seconds: f64) -> Option<VisibleModel> {
    if follow_enabled() {
        return follow_transport(camera, size, seconds);
    }
    let p = flight(seconds);
    let demo = seconds >= VFX_SECOND;
    let (a, b) = if demo {
        (
            flight((seconds - 0.02).max(VFX_SECOND)).plane,
            flight(seconds + 0.02).plane,
        )
    } else {
        (
            flight((seconds - 0.02).clamp(0.7, 18.42)).plane,
            flight((seconds + 0.02).clamp(0.74, 18.48)).plane,
        )
    };
    let east = (b[0] - a[0]) * p.plane[1].to_radians().cos();
    let heading = -east.atan2(b[1] - a[1]).to_degrees();
    let (key, span, bounds, width_px) = if demo {
        (GULL, 12.5, ([-7., -2., -6.], [7., 3., 6.]), 58.)
    } else {
        (
            CIVIL,
            31.6,
            ([-16., -4., -13.], [16., 6., 13.]),
            mix(38., 65., ease((camera.mpp - 53.) / 740.)),
        )
    };
    let scale = camera.mpp * width_px / span;
    let mut model = ModelPose {
        key,
        anchor: p.plane,
        heading,
        datum: -camera.mpp * (14.0 + p.height_px),
        dimensions: [scale; 3],
        bounds,
    }
    .project(None, camera, camera.pitch(), size)?;
    let screen_lift = Mat4::from_translation(glam::Vec3::new(
        0.,
        (2. * p.height_px / f64::from(size[1])) as f32,
        0.,
    ));
    model.clip_from_model = (screen_lift
        * Mat4::from_cols_array_2d(&model.clip_from_model)
        * Mat4::from_rotation_z(p.bank.to_radians() as f32))
    .to_cols_array_2d();
    Some(model)
}

fn soft_disc(mesh: &mut crate::overlay::Mesh, xy: [f32; 2], radius: f32, color: [u8; 4]) {
    let p: Vec<_> = (0..=16)
        .map(|j| {
            let u = j as f32 * std::f32::consts::TAU / 16.;
            [xy[0] + radius * u.cos(), xy[1] + radius * u.sin()]
        })
        .collect();
    mesh.shape(&p, color);
}

pub(crate) fn vfx_layers(
    seconds: f64,
    size: [u32; 2],
    skin: &crate::formal_ui::Skin,
) -> Option<[(crate::overlay::Mesh, crate::ui::Ink); 2]> {
    if follow_enabled() {
        return None;
    }
    if seconds < VFX_SECOND {
        return None;
    }
    // An isolated screen-space swatch, not a map object. Timing is independent
    // of the aircraft and there is no selected place, order, hit, or effect.
    let t = (seconds - VFX_SECOND) as f32;
    let [w, h] = size.map(|v| v as f32);
    let [x, y] = [w * 0.66, h * 0.52];
    let mut solid = crate::overlay::Mesh::default();
    let mut text = crate::overlay::Mesh::default();
    let backdrop = [x - 119., y - 104., 238., 209.];
    crate::skin1900::panel(&mut solid, backdrop);
    solid.line(
        [x - 100., y + 65.],
        [x + 100., y + 65.],
        1.,
        [118, 153, 154, 150],
    );
    skin.text(
        &mut text,
        "VFX SAMPLE / NO TARGET",
        0,
        [x - 98., y - 89.],
        204.,
        [245, 225, 175, 255],
    );
    skin.text(
        &mut text,
        "Light + dust",
        0,
        [x - 98., y + 75.],
        204.,
        [192, 210, 201, 255],
    );
    soft_disc(&mut solid, [x, y + 27.], 6., [118, 189, 186, 180]);
    for start in [0.85_f32, 3.67] {
        let age = t - start;
        if !(0. ..2.6).contains(&age) {
            continue;
        }
        let flash = ((0.37 - age) / 0.37).clamp(0., 1.);
        if flash > 0. {
            for (i, rgba) in [
                [248, 180, 104, 48],
                [255, 210, 111, 87],
                [255, 233, 172, 178],
                [255, 249, 222, 236],
            ]
            .into_iter()
            .enumerate()
            {
                let a = (f32::from(rgba[3]) * flash) as u8;
                soft_disc(
                    &mut solid,
                    [x, y + 21.],
                    (26. - 5.4 * i as f32) * (1.0 + age * 1.3),
                    [rgba[0], rgba[1], rgba[2], a],
                );
            }
        }
        for j in 0..12 {
            let jf = j as f32;
            let tau = (age - jf * 0.018).max(0.);
            if tau == 0. {
                continue;
            }
            let scatter = (jf * 2.40).sin() * 8.0;
            let px = x + scatter * (1.0 + 4.8 * tau) + tau * 8.;
            let py = y + 25.0 - (16. + (jf * 3.12).cos() * 10.) * tau;
            let fade = (1.0 - tau / 2.5).clamp(0., 1.);
            let radius = 3.0 + tau * (8. + jf % 3.);
            soft_disc(
                &mut solid,
                [px, py],
                radius,
                [170, 173, 159, (fade * 83.) as u8],
            );
            soft_disc(
                &mut solid,
                [px - 1.5, py - 2.],
                radius * 0.66,
                [213, 205, 177, (fade * 48.) as u8],
            );
        }
    }
    Some([
        (solid, crate::ui::Ink::Solid),
        (text, crate::ui::Ink::HudText),
    ])
}

// The camera remains flat and fixed-scale. A small presentation tilt on the
// existing silver/navy cargo transport makes its hull and nacelles readable.
fn follow_transport(camera: &Camera, size: [u32; 2], seconds: f64) -> Option<VisibleModel> {
    let anchor = follow_pose(seconds);
    let a = follow_pose((seconds - 0.08).clamp(1., 13.70));
    let b = follow_pose((seconds + 0.08).clamp(1.08, 13.8));
    let east = (b[0] - a[0]) * anchor[1].to_radians().cos();
    let heading = -east.atan2(b[1] - a[1]).to_degrees();
    let scale = camera.mpp * 58. / 31.6;
    let mut pose = ModelPose {
        key: CIVIL,
        anchor,
        heading,
        datum: -camera.mpp * 26.,
        dimensions: [scale; 3],
        bounds: ([-16., -4., -13.], [16., 6., 13.]),
    }
    .project(None, camera, camera.pitch(), size)?;
    let lift = Mat4::from_translation(glam::Vec3::new(0., 55. / size[1] as f32, 0.));
    let hull_angle = Mat4::from_rotation_x(23.0_f32.to_radians())
        * Mat4::from_rotation_z(-13.0_f32.to_radians());
    pose.clip_from_model =
        (lift * Mat4::from_cols_array_2d(&pose.clip_from_model) * hull_angle).to_cols_array_2d();
    Some(pose)
}
