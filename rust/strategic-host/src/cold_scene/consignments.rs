//! Resident models for the same authorised, moving loads as the logistics
//! overlay. The representative in a screen cluster owns the pose and heading.
//! Do not redistribute aggregate loads along the corridor.
use super::*;
use crate::freight_overlay::{GeometryEvidence, Marker, VehicleKind};

// A water marker can contribute a hull and one matching wash.
pub(super) const MAX_ROWS: usize = 384 * 2;
pub(crate) const HANDOFF: f64 = 45.;
pub(crate) const POLITICAL_MAX: f64 = 125.;

// Live finishes in instances.wgsl. Only the wider hull needs extra water.
const BARGE: u32 = 6;
const BROAD_BARGE: u32 = 7;
const BARGE_WASH: u32 = 8;
// Matrix tint only. A liner pose would resize the wash in liner_matrix.
const SEA_FOAM_TINT: f32 = 5.;

pub(crate) fn waterline(kind: VehicleKind, mpp: f64) -> f64 {
    if kind == VehicleKind::RiverBoat { (19. * mpp).min(550.) } else { (28. * mpp).min(1090.) }
}

pub(super) struct Fleet {
    locomotive: Asset,
    barge: Asset,
    freighter: traffic::Consist,
}

// Contract towards local +X, which faces opposite sides for opposing trains.
// At full overlap [min,max] maps to [0,min(max,-min)]. Every intermediate
// footprint remains inside the unsplit model, including on bridge decks.
fn share_rail(matrix: &mut Matrix, train: Pose, weight: f32) {
    let bounds = &train.asset.bounds;
    let (lo, hi) = (bounds.min[0], bounds.max[0]);
    if !(lo < 0. && hi > 0.) { return; }
    let half = hi.min(-lo) / (hi-lo);
    let shift = -lo * half * weight;
    for i in 0..3 {
        let across = matrix.0[0][i];
        matrix.0[3][i] += across * shift;
        matrix.0[0][i] = across * (1. - weight * (1. - half));
    }
}

impl Fleet {
    pub(super) fn read(catalog: &Catalog) -> io::Result<Self> {
        Ok(Self {
            locomotive: catalog.get("unit_steam_train")?,
            barge: catalog.get("unit_river_barge")?,
            freighter: traffic::Consist::new(catalog, true, 0)?,
        })
    }

    pub(super) fn project(
        &self,
        markers: &mut [Marker],
        view: &View,
        water: impl Fn(Geo) -> Option<bool>,
        mut draw: impl FnMut(Pose, Option<Matrix>) -> bool,
    ) {
        let mpp = view.mpp;
        let mut pending: BTreeMap<usize, (&mut Marker, Pose, Matrix)> = BTreeMap::new();
        for row in markers.iter_mut().take(MAX_ROWS / 2) {
            row.reduced_hull_length = None;
            row.wash_reach = 0.;
            if let Some(turn) = row.water_turn { row.model_heading = Some(turn.course); }
            let Some(heading) = row.model_heading else { continue; };
            let up = radial(row.lon_lat);
            let direction = DVec3::from_array(heading);
            let Some(forward) = (direction - up * direction.dot(up)).try_normalize() else { continue; };
            let pose = |asset: Asset, length: f64| {
                let span = (asset.extent().z * 2.).max(0.01);
                Pose {
                    asset, up, forward,
                    scale: length / span,
                    roof: 1., lift: 0., pigment: 0,
                    limit_mpp: POLITICAL_MAX,
                }
            };
            match row.kind {
                VehicleKind::Train => {
                    // model_heading for rail comes only from the installed
                    // bed. Keep the train on the same arc, including bridges.
                    let mut train = pose(self.locomotive, (mpp * 30.).min(1080.));
                    train.pigment = LOCOMOTIVE;
                    if let Some((key, gap)) = row.rail_meet {
                        // Use the same longitudinal expansion as View::matrix.
                        let span = (mpp * 30.).min(1080.) * (1. + 0.28 * camera::smooth(28.,62.5,mpp));
                        if gap < span {
                            row.admitted = false;
                            let Some(mut matrix) = view.matrix(train) else { continue; };
                            let Some((other, previous, mut first)) = pending.remove(&key) else {
                                pending.insert(key, (row, train, matrix));
                                continue;
                            };
                            // Reject foreshortened turns that only look parallel on screen.
                            let opposed = -previous.forward.dot(train.forward);
                            let weight = camera::smooth(0.98, 0.999, opposed)
                                * (1. - camera::smooth(0., span, gap));
                            if weight > 0. {
                                share_rail(&mut first, previous, weight as f32);
                                share_rail(&mut matrix, train, weight as f32);
                            }
                            other.admitted = draw(previous, Some(first));
                            row.admitted = draw(train, Some(matrix));
                            continue;
                        }
                    }
                    row.admitted = draw(train, None);
                }
                VehicleKind::Ship | VehicleKind::RiverBoat => {
                    if matches!(row.geometry_evidence,
                        GeometryEvidence::RegisteredEndpoints | GeometryEvidence::ServiceRelation)
                    { continue; }
                    let traffic::Consist::Ship {hull, wake, stern, wake_scale, lift} = self.freighter
                        else { continue; };
                    let river = row.kind == VehicleKind::RiverBoat;
                    let mut vessel = pose(if river { self.barge } else { hull }, waterline(row.kind, mpp));
                    let nominal = vessel.scale;
                    // Near a quay shrink the footprint in place. A missing
                    // page is never evidence of open water.
                    let mut fits = false;
                    for _ in 0..4 {
                        if afloat(vessel, &water) { fits = true; break; }
                        vessel.scale *= 0.66;
                    }
                    if !fits { continue; }
                    let length = 2. * vessel.asset.extent().z * vessel.scale;
                    let close_barge = river && mpp < 60. && length >= 8. * mpp;
                    if close_barge {
                        // Keep the tested length and existing model anchor. A
                        // bank may rule out the extra beam without hiding the load.
                        let half_width = 1.30 * vessel.asset.extent().x * vessel.scale;
                        vessel.pigment = if afloat_width(vessel, half_width, &water) {
                            BROAD_BARGE
                        } else { BARGE };
                    }
                    if river && !close_barge {
                        row.admitted = draw(vessel, None);
                        if row.admitted && vessel.scale < nominal { row.reduced_hull_length = Some(length); }
                        continue;
                    }
                    // The barge's flat stern is at min Z. Both washes start
                    // at the same attachment before and after turning.
                    let aft = (if river { f64::from(vessel.asset.bounds.min[2]) } else { stern }) * vessel.scale;
                    let wash = |ship: Pose| Pose {
                        asset: wake,
                        up: (up + ship.forward * (aft / EARTH)).normalize(),
                        scale: if river { 0.66 * length / wake.extent().z.max(0.01) }
                            else { wake_scale * ship.scale },
                        pigment: if river { BARGE_WASH } else { ship.pigment },
                        lift,
                        ..ship
                    };
                    let mut trail = wash(vessel);
                    let clear = |pose: Pose| {
                        let beam = if pose.pigment == BROAD_BARGE { 1.30 } else { 1. };
                        afloat_width(pose, beam * pose.asset.extent().x * pose.scale, &water)
                    };
                    let mut turned = false;
                    if let Some(turn) = row.water_turn.filter(|_| vessel.scale == nominal && vessel.pigment != BARGE) {
                        // Keep the original pose if either footprint lacks
                        // water. A turn never permits a smaller or new hull.
                        let next = Pose { forward: DVec3::from_array(turn.chord), ..vessel };
                        let next_trail = wash(next);
                        // The broad barge was already checked across its full beam.
                        if (river || clear(vessel)) && clear(trail) && clear(next) && clear(next_trail) {
                            vessel = next;
                            trail = next_trail;
                            row.model_heading = Some(turn.chord);
                            turned = true;
                        }
                    }
                    row.admitted = draw(vessel, None);
                    if !row.admitted { continue; }
                    if vessel.scale < nominal { row.reduced_hull_length = Some(length); }
                    let afloat_trail = turned || if river { clear(trail) } else { afloat(trail, &water) };
                    if !afloat_trail { continue; }
                    // The two foam strips fill more of the envelope, so require
                    // the same intermediate water lanes as a turning ship.
                    let sea_foam = !river && mpp <= HANDOFF && row.progress > 0. && row.progress < 1.
                        && (turned || clear(trail));
                    let mut wash_scale = trail.scale;
                    let matrix = if sea_foam {
                        let Some(mut matrix) = view.matrix(trail) else { continue; };
                        matrix.0[3][3] = SEA_FOAM_TINT;
                        // Check the full longer rectangle on the admitted course.
                        // Only stretch -Z from the stern. Keep the tested beam
                        // and the mesh-space length used for the foam fade.
                        let near = 1. - camera::smooth(28., HANDOFF, mpp);
                        let wash_length = -f64::from(wake.bounds.min[2]) * trail.scale;
                        let target = wash_length + near * (0.50 * length - wash_length).max(0.);
                        if target > wash_length && wash_length > 0. {
                            let factor = target / wash_length;
                            let extended = Pose { scale: trail.scale * factor, ..trail };
                            let half_width = wake.extent().x * trail.scale;
                            if afloat_width(extended, half_width, &water) {
                                for v in &mut matrix.0[2][..3] { *v *= factor as f32; }
                                wash_scale = extended.scale;
                            }
                        }
                        Some(matrix)
                    } else { None };
                    if !draw(trail, matrix) { continue; }
                    if river || sea_foam {
                        // Leave the last, fading third under the route ink.
                        row.wash_reach = (-aft - 0.68 * f64::from(wake.bounds.min[2]) * wash_scale) as f32;
                    }
                }
                // Handling and administrative links have no track. Road
                // convoys retain their original logistics presentation.
                VehicleKind::Convoy => {}
            }
        }
        // A mate may have been culled or omitted by the marker budget.
        for (_, (row, train, matrix)) in pending {
            row.admitted = draw(train, Some(matrix));
        }
    }
}

fn afloat(pose: Pose, water: &impl Fn(Geo) -> Option<bool>) -> bool {
    // Preserve the existing centre and two edge samples for cargo.
    afloat_rows(pose, pose.asset.extent().x * pose.scale, 1, water)
}

pub(super) fn afloat_width(pose: Pose, half_width: f64, water: &impl Fn(Geo) -> Option<bool>) -> bool {
    let lanes = (half_width / 32.).ceil().max(1.) as i32;
    afloat_rows(pose, half_width, lanes, water)
}

fn afloat_rows(pose: Pose, half_width: f64, lanes: i32, water: &impl Fn(Geo) -> Option<bool>) -> bool {
    let side = pose.up.cross(pose.forward);
    let bounds = pose.asset.bounds;
    let start = f64::from(bounds.min[2]) * pose.scale;
    let end = f64::from(bounds.max[2]) * pose.scale;
    let steps = ((end - start) / 32.).ceil().clamp(2., 48.) as i32;
    for i in 0..=steps {
        let along = start + (end - start) * f64::from(i) / f64::from(steps);
        for lane in -lanes..=lanes {
            let across = half_width * f64::from(lane) / f64::from(lanes);
            let unit = (pose.up + (pose.forward * along + side * across) / EARTH).normalize();
            if water(camera::geographic(unit.to_array())) != Some(true) { return false; }
        }
    }
    true
}
