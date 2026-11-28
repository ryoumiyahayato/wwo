use crate::city_models::{model_mesh_bytes, CityLoadMemory};
use crate::landmarks::{ModelMesh, ModelVertex};
use glam::Vec3;
use serde::Deserialize;
use std::sync::LazyLock;

pub(crate) const ROLES: [&str; 8] =
    ["low_home", "street_row", "courtyard_home", "shop", "civic", "warehouse", "workshop", "transport_auxiliary"];

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Roof {
    Flat,
    Gable,
    Hip,
    Mansard,
    Pavilion,
    Sawtooth,
    EndGable,
    Barrel,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Court {
    Side,
    Rear,
    Enclosed,
    Passage,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Front {
    Cornice,
    FrontGable,
    Eaves,
    Veranda,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Shop {
    Fascia,
    Shutters,
    Lattice,
    Awning,
}

#[derive(Clone, Copy, Deserialize)]
struct Streetscape {
    front: Front,
    shop: Shop,
    warehouse_roof: Roof,
    station_roof: Roof,
    trim: [f32; 3],
    stack: bool,
}

#[derive(Deserialize)]
struct Kit {
    id: String,
    streetscape: Option<Streetscape>,
    roof: Roof,
    work_roof: Roof,
    court: Court,
    parapet: bool,
    arcade: bool,
    #[serde(default)]
    shop_airwell: Option<[f32; 2]>,
    eave: f32,
    wall: [f32; 3],
    tile: [f32; 3],
}

static KITS: LazyLock<Vec<Kit>> = LazyLock::new(|| {
    serde_json::from_slice(include_bytes!("../../../assets/settlements/city-kits-1900.json"))
        .expect("embedded city kit definitions")
});

pub(crate) fn index(id: &str) -> Option<usize> {
    KITS.iter().position(|kit| kit.id == id)
}

pub(crate) fn build(index: usize, role: usize, memory: Option<&CityLoadMemory>) -> ModelMesh {
    let (mut model, foundation) = build_parts(index, role, true, memory);
    let start = model.vertices.len() as u32;
    let source = memory.map(|memory| {
        let vertices = foundation.vertices.capacity() * size_of::<ModelVertex>();
        let indices = foundation.indices.capacity() * size_of::<u32>();
        (memory, vertices, indices)
    });
    model.vertices.extend(foundation.vertices);
    if let Some((memory, vertices, indices)) = source {
        let bytes = model_mesh_bytes(&model) + indices;
        memory.pack(bytes, bytes + vertices);
    }
    model.indices.extend(foundation.indices.into_iter().map(|index| start + index));
    if let Some((memory, _, indices)) = source {
        let bytes = model_mesh_bytes(&model);
        memory.pack(bytes, bytes + indices);
    }
    model
}

pub(crate) fn build_parts(
    index: usize,
    role: usize,
    detail: bool,
    memory: Option<&CityLoadMemory>,
) -> (ModelMesh, ModelMesh) {
    let kit = &KITS[index];
    let mut mesh = ModelMesh::default();
    let mut foundation = ModelMesh::default();
    let style = kit.streetscape;
    let front_roof = match style.map(|s| s.front) {
        Some(Front::FrontGable) => Roof::EndGable,
        _ => kit.roof,
    };
    // The same eight shared meshes serve both old and newly generated footprint records.
    let (wall, tile) = match (style, role) {
        (Some(s), 1 | 3) => (mix(kit.wall, s.trim, 0.22), kit.tile),
        (Some(s), 5 | 6) => (mix(kit.wall, s.trim, 0.48), mix(kit.tile, [0.28, 0.26, 0.23], 0.4)),
        (Some(s), 7) => (s.trim, kit.tile),
        _ => (kit.wall, kit.tile),
    };
    let mut wing = |bounds, height, roof, public| {
        volume(
            &mut mesh,
            &mut foundation,
            bounds,
            height,
            roof,
            kit,
            detail,
            public,
            wall,
            tile,
            style.is_none() || !matches!(role, 5 | 6),
        );
        if let Some(memory) = memory {
            let bytes = model_mesh_bytes(&mesh) + model_mesh_bytes(&foundation);
            memory.pack(bytes, bytes);
        }
    };
    match (role, style) {
        (0, _) => {
            wing([-0.5, -0.40, 0.5, 0.5], 1., front_roof, false);
            if matches!(style.map(|s| s.front), Some(Front::Veranda | Front::Eaves)) {
                canopy(&mut mesh, &mut foundation, [-0.48, -0.5, 0.48, -0.40], 0.51, tile, detail);
            } else {
                wing([-0.27, -0.5, 0.27, -0.40], 0.57, Roof::Gable, false);
            }
        }
        (1, Some(s)) => {
            let veranda = matches!(s.front, Front::Veranda | Front::Eaves);
            let front = match s.front {
                Front::Veranda => -0.31,
                Front::Eaves => -0.42,
                _ => -0.5,
            };
            wing([-0.5, front, 0.5, 0.5], 1., front_roof, false);
            if veranda {
                canopy(
                    &mut mesh,
                    &mut foundation,
                    [-0.5, -0.5, 0.5, front],
                    0.50,
                    tile,
                    detail && matches!(s.front, Front::Veranda),
                );
            } else if detail && matches!(s.front, Front::Cornice) {
                panel(&mut mesh, [-0.5, 0.64, 0.5, 0.69], front - 0.002, s.trim);
            }
        }
        (2, _) => {
            let front = match kit.court {
                Court::Rear => 0.,
                Court::Passage => -0.18,
                _ => -0.24,
            };
            if matches!(kit.court, Court::Passage) {
                wing([-0.5, -0.5, -0.08, front], 1., kit.roof, false);
                wing([0.08, -0.5, 0.5, front], 1., kit.roof, false);
            } else {
                wing([-0.5, -0.5, 0.5, front], 1., kit.roof, false);
            }
            wing([-0.5, front, -0.31, 0.5], 0.72, kit.roof, false);
            if !matches!(kit.court, Court::Side) {
                wing([0.31, front, 0.5, 0.5], 0.72, kit.roof, false);
            }
            if matches!(kit.court, Court::Enclosed | Court::Passage) {
                wing([-0.31, 0.28, 0.31, 0.5], 0.65, kit.roof, false);
            }
        }
        (3, _) => {
            let awning = matches!(style.map(|s| s.shop), Some(Shop::Awning)) && !kit.arcade;
            let front = if awning { -0.40 } else { -0.5 };
            if let Some([front_end, rear_start]) = kit.shop_airwell {
                wing([-0.5, front, 0.5, front_end], 1., kit.roof, true);
                wing([-0.5, rear_start, 0.5, 0.5], 0.62, kit.roof, false);
                wing([-0.5, front_end, -0.46, rear_start], 0.42, Roof::Flat, false);
                wing([0.46, front_end, 0.5, rear_start], 0.42, Roof::Flat, false);
            } else {
                wing([-0.5, front, 0.5, 0.5], 1., kit.roof, true);
            }
            if let Some(s) = style.filter(|_| detail) {
                let z = front - 0.002;
                match s.shop {
                    Shop::Awning if awning => {
                        canopy(&mut mesh, &mut foundation, [-0.48, -0.5, 0.48, front], 0.51, s.trim, false)
                    }
                    Shop::Fascia | Shop::Awning => panel(&mut mesh, [-0.47, 0.44, 0.47, 0.55], z, s.trim),
                    Shop::Shutters | Shop::Lattice => {
                        for bay in [-1., 0., 1.] {
                            let x = bay / 3.;
                            if matches!(s.shop, Shop::Lattice) {
                                panel(
                                    &mut mesh,
                                    [x - 0.075, kit.eave * 0.73, x + 0.075, kit.eave * 0.75],
                                    z,
                                    s.trim,
                                );
                            }
                            for side in [-1., 1.] {
                                let left = x + side * 0.082;
                                let width = if matches!(s.shop, Shop::Shutters) { 0.032 } else { 0.012 };
                                panel(
                                    &mut mesh,
                                    [left - width, kit.eave * 0.64, left + width, kit.eave * 0.84],
                                    z,
                                    s.trim,
                                );
                            }
                        }
                    }
                }
            }
        }
        (4, _) => {
            wing([-0.5, -0.38, 0.5, 0.5], 0.75, kit.roof, false);
            wing([-0.26, -0.5, 0.26, -0.38], 1., kit.roof, true);
        }
        (5, Some(s)) => {
            wing([-0.5, -0.36, 0.5, 0.5], 1., s.warehouse_roof, false);
            canopy(&mut mesh, &mut foundation, [-0.5, -0.5, 0.5, -0.36], 0.59, tile, detail);
            if detail {
                for x in [-0.27, 0.19] {
                    panel(&mut mesh, [x - 0.13, 0., x + 0.13, 0.48], -0.361, mix(wall, kit.tile, 0.8));
                }
            }
        }
        (6, _) => {
            let stack = style.is_some_and(|s| s.stack);
            let height = if stack { 0.77 } else { 1. };
            let spans = if matches!(kit.work_roof, Roof::Sawtooth) { 3 } else { 1 };
            for i in 0..spans {
                let x = -0.5 + i as f32 / spans as f32;
                wing([x, -0.5, x + 1. / spans as f32, 0.5], height, kit.work_roof, false);
            }
            if style.is_some() && detail {
                let glass = mix(kit.tile, [0.20, 0.27, 0.28], 0.55);
                for x in [-0.33, 0., 0.33] {
                    panel(&mut mesh, [x - 0.11, height * 0.23, x + 0.11, height * 0.62], -0.501, glass);
                }
            }
            if stack {
                let ring = |y, half: f32| rectangle(0.36 - half, 0.32 - half, 0.36 + half, 0.32 + half, y);
                let top = ring(1., 0.038);
                surface(&mut mesh, ring(height * kit.eave, 0.06), top, wall);
                face(&mut mesh, [top[3], top[2], top[1], top[0]], mix(wall, [0.; 3], 0.67));
            }
        }
        (5, None) => wing([-0.5, -0.5, 0.5, 0.5], 1., kit.work_roof, false),
        (7, _) => {
            let roof = style.map_or(kit.work_roof, |s| s.station_roof);
            wing([-0.5, -0.5, 0.5, 0.23], 1., roof, true);
            if let Some(s) = style {
                canopy(&mut mesh, &mut foundation, [-0.5, 0.5, 0.5, 0.23], 0.54, s.trim, detail);
            } else {
                wing([-0.5, 0.23, 0.5, 0.5], 0.55, Roof::Flat, true);
            }
        }
        _ => wing([-0.5, -0.5, 0.5, 0.5], 1., kit.roof, false),
    }
    if let Some(memory) = memory {
        let bytes = model_mesh_bytes(&mesh) + model_mesh_bytes(&foundation);
        memory.pack(bytes, bytes);
    }
    debug_assert!(mesh.indices.len() / 3 <= if detail { 2_000 } else { 128 });
    (mesh, foundation)
}

fn mix(a: [f32; 3], b: [f32; 3], fraction: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * fraction)
}

fn rectangle(x0: f32, z0: f32, x1: f32, z1: f32, y: f32) -> [[f32; 3]; 4] {
    [[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]]
}

fn panel(mesh: &mut ModelMesh, [l, b, r, t]: [f32; 4], z: f32, color: [f32; 3]) {
    face(mesh, [[l, b, z], [l, t, z], [r, t, z], [r, b, z]], color);
}

fn canopy(
    mesh: &mut ModelMesh,
    foundation: &mut ModelMesh,
    [l, outer, r, inner]: [f32; 4],
    y: f32,
    color: [f32; 3],
    posts: bool,
) {
    let mut roof = [[l, y, outer], [l, y + 0.065, inner], [r, y + 0.065, inner], [r, y, outer]];
    if inner < outer {
        roof.reverse();
    }
    face(mesh, roof, color);
    if posts {
        for x in [l + 0.05, r - 0.05] {
            let z = outer + (inner - outer) * 0.12;
            let post = |y| rectangle(x - 0.012, z - 0.008, x + 0.012, z + 0.008, y);
            footing(foundation, post(0.), color);
            surface(mesh, post(0.), post(y + 0.01), color);
        }
    }
}

fn volume(
    mesh: &mut ModelMesh,
    foundation: &mut ModelMesh,
    [x0, z0, x1, z1]: [f32; 4],
    height: f32,
    roof: Roof,
    kit: &Kit,
    detail: bool,
    arcade: bool,
    wall_color: [f32; 3],
    tile_color: [f32; 3],
    windows: bool,
) {
    let cx = (x0 + x1) * 0.5;
    let cz = (z0 + z1) * 0.5;
    let is_flat = matches!(roof, Roof::Flat);
    let parapet = is_flat && kit.parapet && detail;
    let eave = height
        * if parapet {
            0.95
        } else if is_flat {
            1.
        } else {
            kit.eave
        };
    let ring = |y, x0, z0, x1, z1| [[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]];
    let base = ring(0., x0, z0, x1, z1);
    let wall = ring(eave, x0, z0, x1, z1);
    let cap = match roof {
        Roof::Flat => ring(eave, x0, z0, x1, z1),
        Roof::EndGable => ring(height, cx, z0, cx, z1),
        Roof::Barrel => ring(height, x0, cz - (z1 - z0) * 0.15, x1, cz + (z1 - z0) * 0.15),
        Roof::Gable => ring(height, x0, cz, x1, cz),
        Roof::Hip => ring(height, x0 + (x1 - x0) * 0.22, cz, x1 - (x1 - x0) * 0.22, cz),
        Roof::Pavilion => ring(height, cx, cz, cx, cz),
        Roof::Mansard => ring(
            height * 0.91,
            x0 + (x1 - x0) * 0.12,
            z0 + (z1 - z0) * 0.12,
            x1 - (x1 - x0) * 0.12,
            z1 - (z1 - z0) * 0.12,
        ),
        Roof::Sawtooth => ring(height, x0, z0, x0, z1),
    };
    let arcade = arcade && kit.arcade;
    if arcade {
        let level = eave * 0.48;
        let retreat = z0 + (z1 - z0) * 0.20;
        let recessed = ring(0., x0, retreat, x1, z1);
        footing(foundation, recessed, wall_color);
        surface(mesh, recessed, ring(level, x0, retreat, x1, z1), wall_color);
        surface(mesh, ring(level, x0, z0, x1, z1), wall, wall_color);
        face(mesh, [[x0, level, z0], [x1, level, z0], [x1, level, retreat], [x0, level, retreat]], wall_color);
        for fraction in [0., 0.46, 0.92] {
            let left = x0 + (x1 - x0) * fraction;
            let right = left + (x1 - x0) * 0.08;
            let back = z0 + (retreat - z0) * 0.28;
            let pillar = ring(0., left, z0, right, back);
            footing(foundation, pillar, wall_color);
            surface(mesh, pillar, ring(level, left, z0, right, back), wall_color);
        }
    } else {
        footing(foundation, base, wall_color);
        surface(mesh, base, wall, wall_color);
    }
    if matches!(roof, Roof::Barrel) {
        let shoulders = ring(eave + (height - eave) * 0.65, x0, z0 + (z1 - z0) * 0.12, x1, z1 - (z1 - z0) * 0.12);
        surface(mesh, wall, shoulders, tile_color);
        surface(mesh, shoulders, cap, tile_color);
    } else if matches!(roof, Roof::Sawtooth) && kit.streetscape.is_some() {
        for side in 0..4 {
            let next = (side + 1) % 4;
            let color = if side == 3 { [0.32, 0.37, 0.38] } else { tile_color };
            face(mesh, [wall[side], cap[side], cap[next], wall[next]], color);
        }
    } else {
        surface(mesh, wall, cap, tile_color);
    }
    if matches!(roof, Roof::Mansard) {
        let top = ring(
            height,
            x0 + (x1 - x0) * 0.24,
            z0 + (z1 - z0) * 0.24,
            x1 - (x1 - x0) * 0.24,
            z1 - (z1 - z0) * 0.24,
        );
        surface(mesh, cap, top, tile_color);
        face(mesh, [top[3], top[2], top[1], top[0]], tile_color);
    } else {
        face(mesh, [cap[3], cap[2], cap[1], cap[0]], tile_color);
    }
    if parapet {
        let outer = ring(height, x0, z0, x1, z1);
        let dx = (x1 - x0) * 0.035;
        let dz = (z1 - z0) * 0.035;
        let inner_top = ring(height, x0 + dx, z0 + dz, x1 - dx, z1 - dz);
        let inner_base = ring(eave, x0 + dx, z0 + dz, x1 - dx, z1 - dz);
        surface(mesh, wall, outer, wall_color);
        surface(mesh, inner_top, inner_base, wall_color);
        surface(mesh, outer, inner_top, wall_color);
    }
    if detail && windows {
        let shade = wall_color.map(|value| value * 0.38);
        let bays = if x1 - x0 > 0.38 { 3 } else { 1 };
        for i in 0..bays {
            let spacing = (x1 - x0) / bays as f32;
            let x = x0 + (i as f32 + 0.5) * spacing;
            for (bottom, top) in [(eave * 0.24, eave * 0.45), (eave * 0.65, eave * 0.83)] {
                if arcade && bottom < eave * 0.48 {
                    continue;
                }
                let w = spacing * 0.18;
                let facade = z0 - 0.001;
                face(
                    mesh,
                    [[x - w, bottom, facade], [x - w, top, facade], [x + w, top, facade], [x + w, bottom, facade]],
                    shade,
                );
            }
        }
    }
}

fn footing(mesh: &mut ModelMesh, top: [[f32; 3]; 4], wall: [f32; 3]) {
    // The negative y marks the vertices that attach to the ground chart.
    let [r, g, b] = wall.map(|value| value * 0.64);
    let color = [r, g, b, 1.];
    for i in 0..4 {
        let next = (i + 1) % 4;
        let [a, b] = [top[i], top[next]];
        let normal = Vec3::Y.cross(Vec3::from_array(b) - Vec3::from_array(a)).normalize().to_array();
        let start = mesh.vertices.len() as u32;
        mesh.vertices.extend([[a[0], -1., a[2]], a, b, [b[0], -1., b[2]]].map(|position| ModelVertex {
            position,
            normal,
            color,
        }));
        mesh.indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
}

fn surface(mesh: &mut ModelMesh, lower: [[f32; 3]; 4], upper: [[f32; 3]; 4], color: [f32; 3]) {
    for i in 0..4 {
        let next = (i + 1) % 4;
        face(mesh, [lower[i], upper[i], upper[next], lower[next]], color);
    }
}

fn face(mesh: &mut ModelMesh, points: [[f32; 3]; 4], color: [f32; 3]) {
    let [r, g, b] = color;
    let [p0, p1, p2, p3] = points.map(Vec3::from_array);
    let first = (p1 - p0).cross(p2 - p0);
    let second = (p2 - p0).cross(p3 - p0);
    let normal = (first + second).normalize_or_zero();
    if normal == Vec3::ZERO {
        return;
    }
    let start = mesh.vertices.len() as u32;
    let vertex = |position| ModelVertex { position, normal: normal.to_array(), color: [r, g, b, 1.] };
    // A roof ridge can collapse one edge. Emit only the surviving triangle.
    if first == Vec3::ZERO || second == Vec3::ZERO {
        let ids = if first == Vec3::ZERO { [0, 2, 3] } else { [0, 1, 2] };
        mesh.vertices.extend(ids.map(|i| vertex(points[i])));
        mesh.indices.extend([start, start + 1, start + 2]);
    } else {
        mesh.vertices.extend(points.map(vertex));
        mesh.indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn city_asset_loading_regional_kits() {
        let bindings: std::collections::BTreeMap<String, serde_json::Value> = serde_json::from_slice(
            include_bytes!("../../../data/world_map/historical/city_landscape_1900/procedural-inputs.json"),
        )
        .unwrap();
        for binding in bindings.values() {
            assert!(index(binding["kit"].as_str().unwrap()).is_some());
        }
        let mut peaks = [0; 2];
        for (i, kit) in KITS.iter().enumerate() {
            assert_eq!(index(&kit.id), Some(i));
            for role in 0..ROLES.len() {
                for detail in [false, true] {
                    let (shell, footing) = build_parts(i, role, detail, None);
                    assert!(!shell.indices.is_empty() && !footing.indices.is_empty());
                    for mesh in [&shell, &footing] {
                        assert!(mesh.indices.iter().all(|&index| (index as usize) < mesh.vertices.len()));
                        for v in &mesh.vertices {
                            let [x, y, z] = v.position;
                            assert!(
                                x.abs() <= 0.503 && z.abs() <= 0.503 && (-1.0..=1.00001).contains(&y),
                                "{} {}",
                                kit.id,
                                ROLES[role]
                            );
                            assert!(v.normal.iter().all(|n| n.is_finite()));
                        }
                    }
                    let triangles = shell.indices.len() / 3;
                    assert!(triangles <= if detail { 2000 } else { 128 });
                    peaks[usize::from(detail)] = peaks[usize::from(detail)].max(triangles);
                }
            }
        }
        println!(
            "{} city bindings, {} kits, peak overview/detail shell triangles {peaks:?}",
            bindings.len(),
            KITS.len()
        );
    }
}
