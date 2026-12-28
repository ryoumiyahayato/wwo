//! Recompose existing 1900 street kits within the dry parcel chosen by Plan.
//! Coordinates below refer to half the reserved width and depth.
use super::{camera, io, Catalog, DVec2, Geo, Matrix, Pose, CORNER, EARTH, PAINT, ROW};

const COURT: u32 = 3 << 24;
const TERRACE: u32 = 4 << 24;
const PAIR: u32 = 5 << 24;
const COMPOUND: u32 = 6 << 24;
const PLATFORM: u32 = 7 << 24;
const HALL: u32 = 8 << 24;
const STREET_BLOCK: u32 = 9 << 24;
const FORM: u32 = 15 << 24;
const CROSSWISE: u32 = 1 << 28;
const REVERSE: u32 = 1 << 29;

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

// The front wing lies at local -Z. Select the parcel edge facing the
// closest road. Store its orientation and one of three yard depths in
// the CPU-only high nibble, keeping the original tested pose for packing.
pub(super) fn face_road(pose: &mut Pose, axis: DVec2, away: DVec2, clearance: f64) {
    let extent = pose.asset.extent() * pose.scale;
    if extent.x <= 0. || extent.z <= 0. {
        return;
    }
    let x = away.dot(axis.perp());
    let z = away.dot(axis);
    let (distance, depth) = if x.abs() > z.abs() {
        pose.pigment |= CROSSWISE;
        (x, extent.x)
    } else {
        (z, extent.z)
    };
    if distance < 0. {
        pose.pigment |= REVERSE;
    }
    // Recess only the closest houses. The next row uses the full
    // street edge, so small variations in centre distance level out.
    let inset = (depth + clearance - distance.abs()) / depth;
    let yard = if inset > 0.34 { 3u32 } else if inset > 0.14 { 2 } else { 1 };
    pose.pigment |= yard << 30;
    if pose.pigment & FORM == 0 {
        pose.pigment |= STREET_BLOCK;
    }
}

pub(super) fn extra_rows(p: &Pose) -> usize {
    match p.pigment & FORM {
        COURT | COMPOUND => 2,
        CORNER | PAIR | TERRACE => 1,
        _ => 0,
    }
}

// Four six-bit fields fit exactly in the unused load scalar of a street row.
// Quantise the wash coordinates only, never the placement matrix.
fn parcel_frame(cx: f32, cz: f32, half_x: f32, half_z: f32) -> f32 {
    let center = |v: f32| (31.5 + 31. * v) as u32;
    let span = |v: f32| (0.5 + 63. * v) as u32;
    (center(cx) | center(cz) << 6 | span(half_x) << 12 | span(half_z) << 18) as f32
}

pub(super) fn draw(pose: Pose, mut matrix: Matrix, mut emit: impl FnMut(Matrix, f32)) {
    let form = pose.pigment & FORM;
    if !(ROW..=STREET_BLOCK).contains(&form) {
        return emit(matrix, 0.);
    }
    let yard = pose.pigment >> 30;
    if yard != 0 {
        // Rotate in unit parcel coordinates. A quarter turn trades
        // depth for width without expanding either reserved dimension.
        let sign = if pose.pigment & REVERSE != 0 { -1. } else { 1. };
        let [x, _, z, _] = matrix.0;
        if pose.pigment & CROSSWISE != 0 {
            let width = -sign * z[3] / x[3];
            let depth = sign * x[3] / z[3];
            for i in 0..3 {
                matrix.0[0][i] = z[i] * width;
                matrix.0[2][i] = x[i] * depth;
            }
        } else if sign < 0. {
            for i in 0..3 {
                matrix.0[0][i] = -x[i];
                matrix.0[2][i] = -z[i];
            }
        }
    }
    let front = [-0.94, -0.96, -0.76, -0.56][yard as usize];
    let side = ((pose.pigment >> 12) & 7) as f32 * (2. / 7.) - 1.;
    let mut wing = |cx: f32, cz: f32, half_x: f32, half_z: f32, rise: f32| {
        let mut m = matrix.0;
        for i in 0..3 {
            m[3][i] += m[0][i] * m[0][3] * cx + m[2][i] * m[2][3] * cz;
            m[0][i] *= half_x;
            m[2][i] *= half_z;
            m[1][i] *= rise;
        }
        let parcel = if yard != 0 { parcel_frame(cx, cz, half_x, half_z) } else { 0. };
        emit(Matrix(m), parcel);
    };
    match form {
        STREET_BLOCK => {
            let depth = (1. - front) * 0.5;
            wing(0., 1. - depth, 1., depth, 1.);
        }
        ROW if yard == 0 => wing(0., 0., 1., 0.62, 1.),
        ROW => wing(0., front + 0.69, 1., 0.69, 1.),
        CORNER => {
            wing(0., front + 0.44, 1., 0.44, 1.);
            let back = (1. - front - 0.88) * 0.5;
            wing(if side > 0. { 0.65 } else { -0.65 }, 1. - back, 0.35, back, 0.87);
        }
        COURT => {
            wing(0., front + 0.40, 1., 0.40, 1.);
            let seam = front + 0.80;
            let left = (0.85 - 0.13 * side - seam) * 0.5;
            let right = (0.85 + 0.13 * side - seam) * 0.5;
            wing(-0.72, seam + left, 0.28, left, 0.82 - 0.12 * side);
            wing(0.72, seam + right, 0.28, right, 0.82 + 0.12 * side);
        }
        PAIR => {
            wing(0., front + 0.41, 1., 0.41, 1.);
            wing(0.09 * side, 0.68, 0.82 + 0.08 * side, 0.30, 0.79 - 0.10 * side);
        }
        TERRACE => {
            wing(0., front + 0.48, 1., 0.48, 1.);
            wing(0.11 * side, 0.71, 0.72 + 0.08 * side, 0.27, 0.77 + 0.09 * side);
        }
        COMPOUND => {
            wing(-0.47, front + 0.41, 0.49, 0.41, 0.93);
            wing(0.56, front + 0.36, 0.34, 0.36, 0.74);
            wing(0.31, 0.63, 0.55, 0.33, 0.79);
        }
        PLATFORM => wing(0., 0., 0.56, 1., 1.),
        HALL => wing(0., 0., 0.46, 1., 1.),
        _ => emit(matrix, 0.),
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
