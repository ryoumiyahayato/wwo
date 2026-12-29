//! Public local military edges. The 25 km parent and both live marks stay
//! in the globe pass. These lines share its projection and QWG land mask.
use crate::{camera::{self, Camera}, overlay::Mesh};
use std::collections::BTreeSet;
use wwo_map_lab::{formal_bootstrap::InitialWorld, military_grid::MilitaryCell};

#[derive(Default)]
pub(crate) struct SiteEdges {
    last: Option<(Camera, [u32; 2], u64)>,
    pub(crate) mesh: Mesh,
}

impl SiteEdges {
    pub(crate) fn project(&mut self, camera: &Camera, size: [u32; 2], world: Option<&InitialWorld>) -> bool {
        if self.last.as_ref().is_some_and(|(view, dims, rev)| view == camera && *dims == size
            && world.is_none_or(|w| w.city_parcel_revision() == *rev)) {
            return true;
        }
        let Some(world) = world else { return false; };
        let [w, h] = size.map(f64::from);
        let Some(center) = camera.vector([w * 0.5, h * 0.5], size) else { return false; };
        // In the local azimuthal chart inverse projection cannot increase
        // ground distances. Include a margin for cells cut by the viewport.
        let radius = 0.5 * w.hypot(h / camera.pitch().cos()) * camera.mpp + 10_000.;
        self.last = None;
        self.mesh.vertices.clear();
        self.mesh.indices.clear();
        let mut drawn = BTreeSet::new();
        let ready = world.staff_map_sites(camera::geographic(center), radius, |cell| {
            let Some(band) = cell.band else { return; };
            let Some(corners) = corners(camera, size, cell) else { return; };
            if corners.iter().all(|p| p[0] < -2.) || corners.iter().all(|p| p[0] > w as f32 + 2.)
                || corners.iter().all(|p| p[1] < -2.) || corners.iter().all(|p| p[1] > h as f32 + 2.) {
                return;
            }
            // Canonical edge by its SW endpoint. Every fifth boundary,
            // including every mother-row join, is already in the base pass.
            let (x, y) = (cell.east, cell.north);
            for (i, (east, north, vertical)) in [
                (x, y + 1, false), (x + 1, y, true), (x, y, false), (x, y, true),
            ].into_iter().enumerate() {
                if (if vertical { east } else { north }) % 5 == 0
                    || !drawn.insert((band, east, north, vertical)) { continue; }
                edge(&mut self.mesh, corners[i], corners[(i + 1) % 4], band.index());
            }
        });
        if ready { self.last = Some((camera.clone(), size, world.city_parcel_revision())); }
        ready
    }
}

fn corners(camera: &Camera, size: [u32; 2], cell: MilitaryCell) -> Option<[[f32; 2]; 4]> {
    let half = cell.step_m() * 0.5;
    let project = |x, z| camera.project(cell.local_to_lon_lat([x, z]), size)
        .map(|p| p.map(|value| value as f32));
    Some([project(-half, -half)?, project(half, -half)?, project(half, half)?, project(-half, half)?])
}

fn edge(mesh: &mut Mesh, [x, y]: [f32; 2], [a, b]: [f32; 2], band: u8) {
    let (dx, dy) = (a - x, b - y);
    let length = dx.hypot(dy);
    if length < 0.01 { return; }
    let (u, v) = (-dy * 1.6 / length, dx * 1.6 / length);
    // river_stroke interpolates the sign across the line and passes the
    // zero-based band through runs.x for clipping legacy band remnants.
    let chart = f32::from(band) + 1.;
    mesh.image_quad([[x + u, y + v], [x - u, y - v], [a - u, b - v], [a + u, b + v]],
        [-chart, 0., chart, 0.], [189, 234, 176, 225]);
}
