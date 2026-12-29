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

pub(super) struct Fleet {
    locomotive: Asset,
    barge: Asset,
    freighter: traffic::Consist,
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
        mpp: f64,
        water: impl Fn(Geo) -> Option<bool>,
        mut draw: impl FnMut(Pose) -> bool,
    ) {
        for row in markers.iter_mut().take(MAX_ROWS / 2) {
            row.wash_reach = 0.;
            let Some(heading) = row.model_heading else { continue; };
            let up = radial(row.lon_lat);
            let direction = DVec3::from_array(heading);
            let Some(forward) = (direction - up * direction.dot(up)).try_normalize() else { continue; };
            let pose = |asset: Asset, pixels: f64, metres: f64| {
                let span = (asset.extent().z * 2.).max(0.01);
                Pose {
                    asset, up, forward,
                    scale: (mpp * pixels).min(metres) / span,
                    roof: 1., lift: 0., pigment: 0,
                    limit_mpp: POLITICAL_MAX,
                }
            };
            match row.kind {
                VehicleKind::Train => {
                    // model_heading for rail comes only from the installed
                    // bed. Keep the train on the same arc, including bridges.
                    let mut train = pose(self.locomotive, 30., 1080.);
                    train.pigment = LOCOMOTIVE;
                    row.admitted = draw(train);
                }
                VehicleKind::Ship | VehicleKind::RiverBoat => {
                    if matches!(row.geometry_evidence,
                        GeometryEvidence::RegisteredEndpoints | GeometryEvidence::ServiceRelation)
                    { continue; }
                    let traffic::Consist::Ship {hull, wake, stern, wake_scale, lift} = self.freighter
                        else { continue; };
                    let river = row.kind == VehicleKind::RiverBoat;
                    let mut vessel = if river { pose(self.barge, 19., 550.) }
                        else { pose(hull, 28., 1090.) };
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
                    row.admitted = draw(vessel);
                    if row.admitted && close_barge {
                        // The barge's flat stern is at min Z. The shared wake
                        // runs back from Z zero, with no offset at the bow.
                        let aft = f64::from(vessel.asset.bounds.min[2]) * vessel.scale;
                        let wash = Pose {
                            asset: wake,
                            up: (up + forward * (aft / EARTH)).normalize(),
                            scale: 0.66 * length / wake.extent().z.max(0.01),
                            pigment: BARGE_WASH,
                            lift,
                            ..vessel
                        };
                        if afloat_width(wash, wake.extent().x * wash.scale, &water) && draw(wash) {
                            // Leave the last, fading third under the route ink.
                            row.wash_reach = (-aft - 0.68 * f64::from(wake.bounds.min[2]) * wash.scale) as f32;
                        }
                    } else if row.admitted && !river {
                        let wash = Pose {
                            asset: wake,
                            up: (up + forward * (stern * vessel.scale / EARTH)).normalize(),
                            scale: wake_scale * vessel.scale,
                            lift,
                            ..vessel
                        };
                        if afloat(wash, &water) { draw(wash); }
                    }
                }
                // Handling and administrative links have no track. Road
                // convoys retain their original logistics presentation.
                VehicleKind::Convoy => {}
            }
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
