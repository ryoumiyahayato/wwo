//! Public local military edges. The 25 km parent and both live marks stay
//! in the globe pass. These lines share its projection and QWG land mask.
use crate::{camera::{self, Camera}, overlay::Mesh};
use std::collections::BTreeSet;
use wwo_map_lab::{formal_bootstrap::{army::StaffSiteIndex, InitialWorld}, military_grid::{GridTopology, MilitaryCell}};

#[derive(Default)]
pub(crate) struct SiteEdges {
    last: Option<(Camera, [u32; 2], GridTopology, u64)>,
    pub(crate) mesh: Mesh,
}

impl SiteEdges {
    pub(crate) fn project(&mut self, camera: &Camera, size: [u32; 2], world: Option<&InitialWorld>,
                          borrowed: Option<&StaffSiteIndex>) -> bool {
        let (topology, revision) = if let Some(world) = world {
            (world.military_grid_topology(), world.city_parcel_revision())
        } else if let Some(sites) = borrowed {
            (sites.topology(), sites.revision())
        } else { return false; };
        if self.last.as_ref().is_some_and(|(view, dims, grid, rev)| view == camera && *dims == size
            && *grid == topology && *rev == revision) {
            return true;
        }
        let [w, h] = size.map(f64::from);
        let Some(center) = camera.vector([w * 0.5, h * 0.5], size) else { return false; };
        // In the local azimuthal chart inverse projection cannot increase
        // ground distances. Include a margin for cells cut by the viewport.
        let radius = 0.5 * w.hypot(h / camera.pitch().cos()) * camera.mpp + 10_000.;
        self.last = None;
        self.mesh.vertices.clear();
        self.mesh.indices.clear();
        let mut drawn = BTreeSet::new();
        let center = camera::geographic(center);
        let visit = |cell: MilitaryCell| {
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
        };
        if let Some(world) = world {
            if !world.staff_map_sites(center, radius, visit) { return false; }
        } else if let Some(sites) = borrowed {
            sites.staff_map_sites(center, radius, visit);
        }
        self.last = Some((camera.clone(), size, topology, revision));
        true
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
