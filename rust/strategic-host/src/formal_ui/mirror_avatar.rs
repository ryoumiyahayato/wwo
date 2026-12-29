//! The mirror and the meeting share a painted miniature. The outline uses the
//! original glass coordinates. Choosing a picture never changes a world record.
use crate::overlay::Mesh;
use std::f32::consts::TAU;
use wwo_character_core::PersonView;
use wwo_map_lab::{formal_bootstrap::InitialWorld, formal_population::CohortSex};

const GLASS: [f32; 4] = [0.508, 0.533, 0.393, 0.336];

/// A costume set is chosen from the recorded opening place. Travel and a
/// change of office must not change a sitting. These are generic illustrations.
pub(super) fn costume(world: &InitialWorld, id: &str) -> Option<u8> {
    let person = world.person(id)?;
    let place = world.sources().places().get(&person.place_id)?;
    let [lon, lat] = place.lon_lat?;
    let set = if person.opening_source_id == "empire_of_japan"
        || matches!(place.parent_country_id.as_str(), "empire_of_japan" | "japan") {
        3
    } else if (97.0..=153.0).contains(&lon) && (-12.0..=55.0).contains(&lat) {
        2
    } else if (65.0..=97.0).contains(&lon) && (4.0..=36.0).contains(&lat) {
        4
    } else if (-18.0..=52.0).contains(&lon) && (-35.0..=17.0).contains(&lat) {
        6
    } else if ((-18.0..=35.0).contains(&lon) && (17.0..=36.0).contains(&lat))
        || ((26.0..=65.0).contains(&lon) && (6.0..=42.0).contains(&lat)) {
        5
    } else if (-120.0..=-34.0).contains(&lon) && (-56.0..=31.0).contains(&lat) {
        7
    } else if (-13.0..=45.0).contains(&lon) && (35.0..=46.0).contains(&lat) {
        1
    } else { 0 };
    Some(set)
}

fn oval(mesh: &mut Mesh, [cx, cy, rx, ry]: [f32; 4], color: [u8; 4]) {
    let rim: [[f32; 2]; 64] = std::array::from_fn(|i| {
        let (s, c) = (TAU * i as f32 / 64.).sin_cos();
        [cx + rx * c, cy + ry * s]
    });
    mesh.shape(&rim, color);
}

fn glass([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    let [cx, cy, rx, ry] = GLASS;
    [x + w * cx, y + h * cy, w * rx, h * ry]
}

/// An unidentified sitter retains a neutral silver cameo.
pub(super) fn draw_unrecorded(mesh: &mut Mesh, bounds: [f32; 4]) {
    let [cx, cy, rx, ry] = glass(bounds);
    oval(mesh, [cx, cy, rx, ry], [27, 43, 55, 255]);
    oval(mesh, [cx, cy + 0.48 * ry, rx * 0.64, ry * 0.32], [100, 122, 132, 255]);
    oval(mesh, [cx, cy - 0.15 * ry, rx * 0.36, ry * 0.4], [169, 184, 181, 255]);
}

#[derive(Clone, Copy)]
pub(crate) struct Likeness {
    column: u8,
    row: u8,
}

impl Likeness {
    pub(super) fn read(person: &PersonView, sex: Option<CohortSex>, costume: Option<u8>) -> Option<Self> {
        if matches!(person.id.trim(), "" | "person:") || person.age_years < 18 { return None; }
        let set = costume.filter(|n| *n < 8).unwrap_or_default();
        let age = match person.age_years { 18..=32 => 0, 33..=56 => 1, _ => 2 };
        Some(Self {
            // Some adult opening claims come from an undifferentiated pool.
            // In that case use the first costume illustration. This visual
            // choice supplies no demographic or inheritance information.
            column: set % 4 * 2 + u8::from(matches!(sex, Some(CohortSex::Female))),
            row: set / 4 * 3 + age,
        })
    }

    pub(crate) fn recorded(world: &InitialWorld, id: &str) -> Option<Self> {
        let person = world.person_profile(id).ok()?;
        Self::read(&person, world.population().sex_for_person(id), costume(world, id))
    }

    fn paint(&self, mesh: &mut Mesh, [cx, cy, rx, ry]: [f32; 4]) {
        if rx <= 0. || ry <= 0. { return; }
        let start = mesh.vertices.len();
        oval(mesh, [cx, cy, rx, ry], [255; 4]);
        // Fit a 3:4 canvas to the glass without stretching or sampling
        // another sitter. The small crop comes out of the lower coat.
        let width = (2. * rx).max(1.5 * ry);
        let height = 4. * width / 3.;
        let top = cy - ry - (height - 2. * ry) * 0.15;
        for v in &mut mesh.vertices[start..] {
            let u = 0.5 + (v.position[0] - cx) / width;
            let y = (v.position[1] - top) / height;
            v.uv = crate::skin1900::portrait_uv(self.column, self.row, u, y);
        }
    }

    pub(super) fn mirror(&self, mesh: &mut Mesh, bounds: [f32; 4]) {
        self.paint(mesh, glass(bounds));
    }

    pub(crate) fn draw_in(&self, mesh: &mut Mesh, [x, y, w, h]: [f32; 4]) {
        let rx = (w / 2.).min(h * 0.375);
        let ry = 4. * rx / 3.;
        let (cx, cy) = (x + w / 2., y + h / 2.);
        oval(mesh, [cx, cy, rx, ry], crate::skin1900::palette().edge);
        self.paint(mesh, [cx, cy, rx - 1.5, ry - 1.5]);
    }
}
