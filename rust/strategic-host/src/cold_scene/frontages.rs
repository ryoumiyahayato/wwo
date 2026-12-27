//! Recompose existing 1900 street kits within the dry parcel chosen by Plan.
//! Coordinates below refer to half the reserved width and depth.
use super::{camera, io, Catalog, Geo, Matrix, Pose, CORNER, EARTH, PAINT, ROW};

const COURT: u32 = 3 << 24;
const TERRACE: u32 = 4 << 24;
const PAIR: u32 = 5 << 24;
const COMPOUND: u32 = 6 << 24;
const PLATFORM: u32 = 7 << 24;
const HALL: u32 = 8 << 24;

// These bands select construction details on the opening art. They never
// identify the inhabitants or override an individually authored landmark.
pub(super) fn finish(pose: &mut Pose, origin: Geo, tier: u8, outer: bool, roll: f64) {
    let [x, y] = origin;
    let form = pose.pigment & !PAINT;
    let large = tier <= 3;
    let (next, rise) = if (-19. ..52.).contains(&x) && (-35. ..14.).contains(&y) {
        (if roll > 0.56 { COMPOUND } else { form }, if large { 0.83 } else { 0.72 })
    } else if (-118. ..-32.).contains(&x) && (y < 25. || y < 32. && x < -97.) {
        (if form == CORNER || large && roll > 0.67 { COURT } else { form }, 0.88)
    } else if x >= 97. && (20. ..55.).contains(&y) {
        (if form == CORNER { COURT } else if form == ROW { PAIR } else { form }, 0.93)
    } else if x >= 64. && (-12. ..35.).contains(&y) {
        (if form == CORNER { COMPOUND } else if form == ROW && large { PAIR } else { form }, 0.87)
    } else if (-18. ..67.).contains(&x) && (14. ..42.).contains(&y) && (x >= 27. || y < 36.) {
        (if form == CORNER || form == ROW && roll > 0.58 { COURT } else { form }, 0.78)
    } else if large && form == ROW && !outer {
        (TERRACE, 1.)
    } else if !large && form == CORNER {
        (PAIR, 0.89)
    } else {
        (form, 1.)
    };
    pose.pigment = (pose.pigment & PAINT) | next;
    // The model's population band and distance from the core already
    // determine its maximum height. Stay below that silhouette.
    pose.roof *= rise * if outer { 0.83 } else if tier >= 4 { 0.92 } else { 1. };
}

pub(super) fn extra_rows(p: &Pose) -> usize {
    match p.pigment & !PAINT {
        COURT | COMPOUND => 2,
        CORNER | PAIR | TERRACE => 1,
        _ => 0,
    }
}

pub(super) fn draw(pose: Pose, matrix: Matrix, mut emit: impl FnMut(Matrix)) {
    // Keep the same number of wings inside the reserved parcel. Let
    // adjacent rows share a setback while the rear courtyard changes.
    let side = (pose.forward.x - pose.forward.z).clamp(-1., 1.) as f32;
    let mut wing = |cx: f32, cz: f32, half_x: f32, half_z: f32, rise: f32| {
        let mut m = matrix.0;
        for i in 0..3 {
            m[3][i] += m[0][i] * m[0][3] * cx + m[2][i] * m[2][3] * cz;
            m[0][i] *= half_x;
            m[2][i] *= half_z;
            m[1][i] *= rise;
        }
        emit(Matrix(m));
    };
    match pose.pigment & !PAINT {
        ROW => wing(0., 0., 1., 0.48 + 0.15 * pose.forward.y as f32, 1.),
        CORNER => {
            wing(0., -0.61, 1., 0.39, 1.);
            wing(-0.65, 0.39, 0.35, 0.61, 0.87);
        }
        COURT => {
            wing(0., -0.675, 0.98, 0.32, 1.);
            let cut = 0.08 + 0.08 * side;
            wing(-0.73, 0.31 - cut, 0.25, 0.65 - cut, 0.82 - 0.12 * side);
            wing(0.73, 0.15 + cut, 0.25, 0.49 + cut, 0.82 + 0.12 * side);
        }
        PAIR => {
            wing(-0.075, -0.56, 0.86, 0.35, 1.);
            wing(0.075, 0.56, 0.77 + 0.09 * side, 0.32, 0.79 - 0.10 * side);
        }
        TERRACE => {
            wing(0., -0.455, 0.99, 0.53, 1.);
            wing(0.11 * side, 0.635, 0.72 + 0.08 * side, 0.31, 0.77 + 0.09 * side);
        }
        COMPOUND => {
            wing(-0.47, -0.44, 0.49, 0.46, 0.93);
            wing(0.56, -0.53, 0.34, 0.36, 0.74);
            wing(0.31, 0.55, 0.55, 0.33, 0.79);
        }
        PLATFORM => wing(0., 0., 0.56, 1., 1.),
        HALL => wing(0., 0., 0.46, 1., 1.),
        _ => emit(matrix),
    }
}

/// Keep the track centre and both approach endpoints unchanged. The outer
/// 42% of the positive half-width accommodates a local station hall.
pub(super) fn stations(fixed: &mut Vec<Pose>, catalog: &Catalog) -> io::Result<()> {
    let station = catalog.get("railhead_1900")?;
    let mut annexes = Vec::new();
    for head in fixed.iter_mut().filter(|p| p.asset == station) {
        let origin = camera::geographic(head.up.to_array());
        let region = super::placement::kit(origin);
        let hall = catalog.get(&format!("t2_{region}_railway_station"))?;
        let e = head.asset.extent() * head.scale;
        let side = head.up.cross(head.forward);
        let up = (head.up + side * (0.78 * e.x / EARTH)).normalize();
        let size = hall.extent();
        // The hall is elongated parallel to the rails. Its transverse
        // half-width after the wing transform is at most .42 * .46.
        let scale = (0.42 * e.x / size.x).min(0.74 * e.z / size.z);
        head.pigment = PLATFORM | 1;
        annexes.push(Pose {
            asset: hall,
            up,
            scale,
            roof: (e.y / (size.y * scale)).min(1.),
            pigment: HALL,
            ..*head
        });
    }
    fixed.extend(annexes);
    Ok(())
}
