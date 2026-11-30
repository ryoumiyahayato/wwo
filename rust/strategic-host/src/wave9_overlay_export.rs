//! No-GPU acceptance export. Projection and overlay triangles come from the live
//! builders; matplotlib only composites these already projected primitives.
//! Set WWO_WAVE9_EXPORT_DIR to run the explicit 180-day acceptance scenario.
use crate::{camera::{self, Camera}, compact::Pack, freight_overlay, overlay::Mesh, resource_overlay};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io, path::{Path, PathBuf}};
use wwo_map_lab::{formal_bootstrap::{InitialWorld, WorldBootstrap, organization_diplomacy::{DiplomaticAction, DiplomaticOrder}}, transport::TransportMode};

const SIZE: [u32; 2] = [1440, 1120];
const UK: &str = "organization:gov_british_isles_1900";
const FR: &str = "organization:gov_country_fra";
const FLEET: &str = "fleet:french_mediterranean";
const BLOCKADE_ORDER_DAY: i64 = 168;

fn mesh_json(mesh: &Mesh) -> Value {
    assert!(mesh.vertices.iter().all(|v| v.position.iter().all(|n| n.is_finite())));
    assert!(mesh.indices.iter().all(|&n| (n as usize) < mesh.vertices.len()));
    assert_eq!(mesh.indices.len() % 3, 0);
    json!({
        "positions": mesh.vertices.iter().map(|v| v.position).collect::<Vec<_>>(),
        "colors": mesh.vertices.iter().map(|v| v.color).collect::<Vec<_>>(),
        "indices": mesh.indices,
    })
}

fn projected_path(camera: &Camera, points: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
    let mut result = Vec::new();
    let mut current = Vec::new();
    for point in points {
        let projected = camera.project(*point, SIZE).filter(|p| p.iter().all(|x| x.is_finite()));
        if let Some(p) = projected {
            if current.last().is_some_and(|q: &[f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]) > 300.) {
                if current.len() > 1 { result.push(std::mem::take(&mut current)); }
                current.clear();
            }
            current.push(p);
        } else {
            if current.len() > 1 { result.push(std::mem::take(&mut current)); }
            current.clear();
        }
    }
    if current.len() > 1 { result.push(current); }
    result
}

fn graticule(camera: &Camera) -> Vec<Vec<[f64; 2]>> {
    let mut lines = Vec::new();
    for lon in (-180..180).step_by(30) {
        let points: Vec<_> = (-90..=90).map(|lat| [f64::from(lon), f64::from(lat)]).collect();
        lines.extend(projected_path(camera, &points));
    }
    for lat in (-60..=60).step_by(30) {
        let points: Vec<_> = (-180..=180).map(|lon| [f64::from(lon), f64::from(lat)]).collect();
        lines.extend(projected_path(camera, &points));
    }
    lines
}

fn projected_route(camera: &Camera, points: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
    let mut sampled = Vec::new();
    for pair in points.windows(2) {
        let angle = camera::dot(camera::frame(pair[0])[2], camera::frame(pair[1])[2]).clamp(-1., 1.).acos();
        let steps = (angle.to_degrees() / 1.5).ceil().clamp(1., 120.) as usize;
        for step in 0..steps {
            if let Some(sample) = freight_overlay::interpolate_path(pair, step as f64 / steps as f64, false) {
                sampled.push(sample.lon_lat);
            }
        }
    }
    if let Some(last) = points.last() { sampled.push(*last); }
    projected_path(camera, &sampled)
}

/// Optional, existing ETOPO package supplies visual context only. This export
/// does not replace QWG, the production terrain shader, or the city renderer.
struct ReferenceRelief { tile: crate::world::Tile, bytes: Vec<u8> }
impl ReferenceRelief {
    fn open(root: &Path) -> io::Result<Self> {
        let catalogue: Value = serde_json::from_slice(&fs::read(root.join("world.json"))?)?;
        let tile: crate::world::Tile = serde_json::from_value(catalogue["tiles"][0].clone())?;
        let pack = Pack::open_version(&root.join(&tile.path), Some(b"WWORGN1\0"))?;
        let bytes = pack.block("render/terrain", tile.size.iter().product::<u32>() as usize * 4)?;
        Ok(Self { tile, bytes })
    }
    fn write(&self, camera: &Camera, path: &Path) -> io::Result<()> {
        let [width, height] = SIZE;
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height {
            for x in 0..width {
                let Some(vector) = camera.vector([f64::from(x) + 0.5, f64::from(y) + 0.5], SIZE) else {
                    rgb.extend([14, 24, 30]);
                    continue;
                };
                let point = camera::geographic(vector);
                let offset = self.tile.offset_of(point) * 4;
                let z = i32::from(self.bytes[offset]) + 256 * i32::from(self.bytes[offset + 1]) - 32768;
                let water = f64::from(self.bytes[offset + 3]) / 255.;
                let height_shade = (f64::from(z.max(0)) / 4500.).clamp(0., 1.);
                let land = [79. + 43. * height_shade, 92. + 34. * height_shade, 88. + 25. * height_shade];
                let ocean = [26., 50., 63.];
                for channel in 0..3 { rgb.push((land[channel] * (1. - water) + ocean[channel] * water).round() as u8); }
            }
        }
        let mut encoder = png::Encoder::new(fs::File::create(path)?, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&rgb)?;
        Ok(())
    }
}

fn view_base(name: &str, center: [f64; 2], mpp: f64, dir: &Path, reference: Option<&ReferenceRelief>) -> io::Result<(Camera, Value)> {
    let mut camera = Camera::new(SIZE);
    camera.focus_at(center, mpp, [0.; 2], SIZE);
    let backdrop = reference.map(|reference| {
        let filename = format!("{name}_reference_relief.png");
        reference.write(&camera, &dir.join(&filename))?;
        Ok::<_, io::Error>(filename)
    }).transpose()?;
    Ok((camera.clone(), json!({
        "id": name, "size": SIZE, "center_lon_lat": center, "mpp": camera.mpp,
        "projection": "production Camera::project / Camera::vector",
        "reference_relief": backdrop, "graticule": graticule(&camera),
        "reference_relief_note": "Existing ETOPO context only; no QWG, GPU terrain, or city-model acceptance is implied.",
    })))
}

fn export_resources(dir: &Path, reference: Option<&ReferenceRelief>) -> io::Result<Value> {
    let mut views = Vec::new();
    for (name, center, mpp) in [
        ("resources_world", [28., 25.], Camera::overview(SIZE)),
        ("resources_europe", [14., 49.], 4500.),
    ] {
        let (camera, mut view) = view_base(name, center, mpp, dir, reference)?;
        let snapshot = resource_overlay::snapshot(&camera, SIZE, 1900, None);
        let mut mesh = Mesh::default();
        resource_overlay::draw(&snapshot, &mut mesh);
        view["snapshot"] = serde_json::to_value(&snapshot)?;
        view["mesh"] = mesh_json(&mesh);
        views.push(view);
    }
    use resource_overlay::ResourceKind;
    let legend: Vec<_> = [ResourceKind::Coal, ResourceKind::Iron, ResourceKind::Oil,
        ResourceKind::Rubber, ResourceKind::Cotton, ResourceKind::Cropland,
        ResourceKind::Forest, ResourceKind::Fishery].into_iter()
        .map(|kind| json!({"kind":kind,"name":kind.name(),"color":kind.color()})).collect();
    Ok(json!({"views":views,"legend":legend}))
}

fn export_freight(world: &InitialWorld, dir: &Path, reference: Option<&ReferenceRelief>) -> io::Result<Value> {
    let mut overlay = freight_overlay::State::new(world)?;
    let mut views = Vec::new();
    let mut visible_trains = 0;
    let mut visible_ships = 0;
    let mut visible_warnings = 0;
    for (name, center, mpp) in [
        ("freight_atlantic", [-30., 32.], Camera::overview(SIZE)),
        ("freight_eurasia", [80., 32.], Camera::overview(SIZE)),
        ("freight_europe", [13., 47.], 4200.),
    ] {
        let (camera, mut view) = view_base(name, center, mpp, dir, reference)?;
        overlay.update(world, &camera, SIZE);
        visible_trains += overlay.frame().markers.iter()
            .filter(|marker| matches!(marker.kind, freight_overlay::VehicleKind::Train)).count();
        visible_ships += overlay.frame().markers.iter()
            .filter(|marker| matches!(marker.kind, freight_overlay::VehicleKind::Ship)).count();
        visible_warnings += overlay.frame().warnings.len();
        view["snapshot"] = serde_json::to_value(overlay.frame())?;
        view["mesh"] = mesh_json(overlay.mesh());
        let routes: Vec<_> = overlay.geometry().filter(|route| matches!(route.mode, TransportMode::Rail | TransportMode::Shipping))
            .map(|route| json!({
                "segment_id":route.segment_id,"mode":route.mode,"evidence":route.evidence,
                "paths":projected_route(&camera, &route.points),
            })).collect();
        view["routes"] = json!(routes);
        views.push(view);
    }
    assert!(visible_trains > 0 && visible_ships > 0 && visible_warnings > 0,
        "native acceptance views must show real trains, ships and warnings: trains={visible_trains}, ships={visible_ships}, warnings={visible_warnings}; movement={}",
        movement_counts(world));
    Ok(json!({"minute":world.clock().snapshot().total_minutes,"date":world.clock().current_date(),"views":views,
        "palette":{"train":freight_overlay::TRAIN_RGBA,"road":freight_overlay::ROAD_RGBA,
            "ship":freight_overlay::SHIP_RGBA,"warning":freight_overlay::WARNING_RGBA}}))
}

fn movement_counts(world: &InitialWorld) -> Value {
    let mut counts = BTreeMap::<String, usize>::new();
    for segment in world.moving_transport_segments() {
        let Some(edge) = world.transport().segment(segment) else { continue; };
        let count = world.economic_transport_on(segment).count();
        *counts.entry(format!("{:?}", edge.mode)).or_default() += count;
    }
    json!({"day":world.clock().current_day(),"minute":world.clock().snapshot().total_minutes,
        "active_freight_legs":counts,"macro_lots":world.macro_economy().shipments().len(),
        "british_sea_blockade":world.transport().has_sea_blockade(UK)})
}

#[test]
fn wave9_overlay_headless_export() -> Result<(), Box<dyn std::error::Error>> {
    // Binary tests link the library without cfg(test), so its default location
    // is beside the executable. Use the repository's real opening assets.
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("empire_of_japan")?;
    let output = std::env::var_os("WWO_WAVE9_EXPORT_DIR").map(PathBuf::from);
    // The normal unit test checks the identical builders without running a
    // second long campaign. Setting the output directory explicitly requests
    // the 180-day run and writes the actual rendering data for acceptance.
    if output.is_none() {
        let camera = Camera::new(SIZE);
        let snapshot = resource_overlay::snapshot(&camera, SIZE, 1900, None);
        let mut mesh = Mesh::default();
        resource_overlay::draw(&snapshot, &mut mesh);
        assert!(!mesh.vertices.is_empty());
        mesh_json(&mesh);
        let mut overlay = freight_overlay::State::new(&world)?;
        overlay.update(&world, &camera, SIZE);
        mesh_json(overlay.mesh());
        assert_eq!(world.clock().snapshot().total_minutes, 0);
        return Ok(());
    }
    let dir = output.unwrap();
    fs::create_dir_all(&dir)?;
    let reference = std::env::var_os("WWO_WAVE9_BASEMAP_DIR")
        .map(|path| ReferenceRelief::open(Path::new(&path))).transpose()?;
    let resources = export_resources(&dir, reference.as_ref())?;
    let mut daily = Vec::new();
    let mut events = Vec::new();
    let start = world.clock().current_day();
    for day in 1..=180i64 {
        let target = (start + day) * 1440;
        world.advance_migrated_domains(target - world.clock().snapshot().total_minutes, &BTreeMap::new())?;
        assert_eq!(world.clock().current_day(), start + day, "campaign paused before day boundary");
        daily.push(movement_counts(&world));
        if day == BLOCKADE_ORDER_DAY {
            world.apply_diplomatic_order(DiplomaticOrder {
                id: "wave9_visual_blockade_scenario".into(), issuer: FR.into(), counterparty: UK.into(),
                decision: DiplomaticAction::DeclareWar,
            })?;
            world.deploy_naval_fleet(FR, FLEET, "sea:018", "suez")?;
            world.set_naval_blockade(FR, FLEET, Some(UK))?;
            events.push(json!({"day":day,"kind":"explicit_acceptance_scenario",
                "description":"Existing French Mediterranean fleet deployed to Suez against Britain through normal diplomatic/naval commands; no cash, cargo or fuel injected.",
                "fleet":world.naval_fleets()[FLEET]}));
        }
        if day % 30 == 0 || day >= BLOCKADE_ORDER_DAY { eprintln!("wave9 day {day}: {}", daily.last().unwrap()); }
    }
    assert!(world.transport().has_sea_blockade(UK),
        "the native blockade must be active at day 180; actual fleet={}",
        serde_json::to_string(&world.naval_fleets()[FLEET])?);
    let freight = export_freight(&world, &dir, reference.as_ref())?;
    assert_eq!(world.clock().current_day(), start + 180);
    let payload = json!({
        "schema":"wwo_wave9_actual_overlay_projection_v1", "simulated_days":180,
        "source":"production read-only overlay builders and native InitialWorld daily settlement",
        "scenario_events":events,"daily":daily,"resources":resources,"freight":freight,
        "limitations":["Reference relief is the existing ETOPO package, not a GPU/QWG/city-model screenshot.",
            "Routes retain their source evidence; endpoint service relations are not asserted to be surveyed tracks."]
    });
    fs::write(dir.join("wave9_overlay_projection.json"), serde_json::to_vec(&payload)?)?;
    eprintln!("wave9 real projection exported to {}",dir.display());
    Ok(())
}
