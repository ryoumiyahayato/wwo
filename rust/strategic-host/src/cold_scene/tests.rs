use super::*;
use super::{
    placement::Plan,
    traffic::{Axes, Consist, Routes, Track, Traffic},
};
use std::collections::BTreeSet;
use wwo_map_lab::{formal_bootstrap::{InitialWorld, WorldBootstrap}, transport::map_data::load_world_network};

struct AllLand;
impl Surface for AllLand {
    fn land(&self, _: Geo) -> io::Result<bool> {
        Ok(true)
    }
    fn clear(&self, _: Geo, _: Geo, sea: bool) -> io::Result<bool> {
        Ok(!sea)
    }
}

fn with_catalog(test: impl FnOnce(&Catalog)) {
    let rows = crate::glb_cold_loader::scene_fixture();
    let catalog = Catalog(
        rows.iter()
            .map(|(id, bounds, meta)| {
                (
                    meta["id"].as_str().unwrap(),
                    (Asset::new(*id, *bounds, meta["id"].as_str().unwrap()), meta),
                )
            })
            .collect(),
    );
    assert_eq!(catalog.0.len(), 288);
    test(&catalog);
}

#[test]
fn vertex_layout_and_both_instance_shaders_validate() {
    assert_eq!(PackVertex::layout().array_stride, 28);
    assert_eq!(size_of::<Matrix>(), 64);
    let module = wgpu::naga::front::wgsl::parse_str(SHADER).unwrap();
    wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap();
    use wgpu::naga::ShaderStage::{Fragment, Vertex};
    let entries: Vec<_> = module.entry_points.iter().map(|e| (e.name.as_str(), e.stage)).collect();
    assert_eq!(entries, [
        ("vs", Vertex), ("marked_forest", Fragment), ("solid", Fragment), ("wake", Fragment),
        ("base", Vertex), ("shadow", Fragment), ("frontier_vertex", Vertex), ("frontier", Fragment),
    ]);
}

#[test]
fn whole_footprint_rejects_channels_between_land_samples_and_overlaps_at_seam() {
    struct Channel;
    impl Surface for Channel {
        fn land(&self, p: Geo) -> io::Result<bool> {
            Ok(!(0.0001..0.00013).contains(&p[0]))
        }
        fn clear(&self, a: Geo, b: Geo, sea: bool) -> io::Result<bool> {
            // Like QWG, follow the short arc: a footprint straddling ±180°
            // does not also cross the synthetic channel near Greenwich.
            let delta = (b[0] - a[0] + 180.).rem_euclid(360.) - 180.;
            let end = a[0] + delta;
            Ok(!sea && (a[0].max(end) < 0.0001 || a[0].min(end) >= 0.00013))
        }
    }
    with_catalog(|catalog| {
        let block = catalog.get("t1_paris_landmark_core").unwrap();
        for sign in [1., -1.] {
            let mut plan = Plan::new(catalog, &Channel);
            assert!(Channel.land([0., 0.]).unwrap());
            assert!(!plan.place(block, [0., 0.], DVec2::X, 88.).unwrap());
            assert!(plan.instances.is_empty());
            let near = [sign * 179.9999, 0.];
            let opposite = [-sign * 179.9999, 0.];
            assert!(Channel.clear(near, opposite, false).unwrap());
            assert!(plan.place(block, near, DVec2::X, 88.).unwrap());
            assert!(!plan.place(block, opposite, DVec2::Y, 88.).unwrap());
            assert_eq!(plan.instances.len(), 1);
            // The opposite side is legal once outside the occupied radius.
            assert!(plan
                .place(block, [-sign * 179.99, 0.], DVec2::Y, 88.)
                .unwrap());
            assert_eq!(plan.instances.len(), 2);
        }
    });
}

#[test]
fn census_tiers_build_deterministically_with_one_core_per_identity() {
    assert_eq!(placement::opening_cities().unwrap().len(), 1662);
    assert_eq!(
        [99_999, 100_000, 200_000, 500_000].map(placement::tier),
        [5, 4, 3, 2]
    );
    assert_eq!(placement::tier(140_000), 4);
    with_catalog(|catalog| {
        let build = || {
            let mut plan = Plan::new(catalog, &AllLand);
            plan.legacy(
                Some((29, "landmark:eiffel_tower_1900")),
                [2.2945, 48.8584],
                75.,
            );
            plan.cities(&Axes::default(), |_| 2).unwrap();
            check_landmarks(&plan);
            let core = plan.instances[plan.landmarks["beijing_forbidden_city"]];
            let kit = catalog.get("block_east_asia").unwrap();
            let mut headings = BTreeSet::new();
            for pose in plan
                .instances
                .iter()
                .filter(|p| p.asset == kit && (p.up - core.up).length() * EARTH < 4000.)
            {
                let turn = core.forward.dot(pose.forward);
                headings.insert((turn * 100.).round() as i32);
                assert!(pose.scale * 10. <= 272.001);
                assert_ne!(pose.pigment, 0);
            }
            assert!(headings.len() > 24);
            let (words, atlas) = plan.ground.encode().unwrap();
            assert!(atlas.len() / (256 * 256 * 4) + 2 <= 256);
            assert!(words.len() <= crate::terrain::CITY_WORDS);
            assert!(plan.instances.len() < 131_072);
            plan.instances
        };
        assert_eq!(build(), build());
    });
}

fn locks(name: &str, date: [u16; 3]) -> bool {
    let manifest: Value = serde_json::from_slice(include_bytes!(
        "../../../../assets/models/1900/resources_forts/resources_forts_manifest.json"
    ))
    .unwrap();
    crate::glb_cold_loader::lock_allowed(&manifest["history_and_placement"], name, date)
}

#[test]
fn kiel_only_in_1900_suez_never_has_a_lock() {
    with_catalog(|catalog| {
        let gate = catalog.get("canal_lock_gate_1900").unwrap();
        let mut plan = Plan::new(catalog, &AllLand);
        plan.sites(|name| locks(name, [1900, 1, 1])).unwrap();
        let gates: Vec<_> = plan.instances.iter().filter(|p| p.asset == gate).collect();
        assert_eq!(gates.len(), 1);
        assert!(gates[0].up.distance(radial([10.1468, 54.3687])) < 1e-10);
        assert!(!locks("panama", [1914, 8, 14]));
        assert!(locks("panama", [1914, 8, 15]));
        assert!(!locks("suez", [2000, 1, 1]));
    });
}

fn frame(body: &Consist, path: &Track, t: f64) -> Vec<Pose> {
    let mut rows = Vec::new();
    body.visit(path, t, 0.25, |p| rows.push(p));
    rows
}

#[test]
fn paused_ship_and_wake_keep_the_manifest_stern_and_clock_wraps() {
    let path = Track::new(&[[179.9, 0.], [-179.9, 0.]]);
    assert!((22_200. ..22_300.).contains(&path.length));
    assert!(camera::geographic(path.sample(path.length / 2.).0.to_array())[0].abs() > 179.99);
    with_catalog(|catalog| {
        let mut hulls = BTreeSet::new();
        for kind in 0..4 {
            let body = Consist::new(catalog, true, kind).unwrap();
            let mut clock = Clock::default();
            clock.update(99_997., false);
            let a = frame(&body, &path, clock.update(99_998., false));
            assert_eq!(a, frame(&body, &path, clock.update(99_999., true)));
            assert_ne!(a, frame(&body, &path, clock.update(1., false)));
            assert_eq!(clock.elapsed, 3.);
            assert_eq!(a.len(), 2);
            hulls.insert(a[0].asset.id);
            assert_eq!(a[1].asset, catalog.get("ship_wake_plane").unwrap());
            assert!(a[1].lift > 0.);
            let stern = (a[1].up - a[0].up).dot(a[0].forward) * EARTH / a[0].scale;
            assert!((stern - f64::from(a[0].asset.bounds.min[2])).abs() < 0.001);
        }
        assert_eq!(hulls.len(), 4);
    });
}

#[test]
fn train_couplers_meet_on_a_bend_and_cars_follow_individual_tangents() {
    with_catalog(|catalog| {
        let body = Consist::new(catalog, false, 0).unwrap();
        let path = Track::new(&[[0., 0.], [0.02, 0.], [0.041, 0.004]]);
        let mut clock = Clock::default();
        let cars = frame(&body, &path, clock.update(20., false));
        assert_eq!(cars.len(), 5);
        assert_eq!(cars, frame(&body, &path, clock.update(22., true)));
        assert_ne!(cars, frame(&body, &path, clock.update(24., false)));
        assert!(cars[0].forward.dot(cars[4].forward) < 0.999);
        let socket = |car: Pose, side: &str| {
            let meta = catalog
                .0
                .values()
                .find(|(asset, _)| asset.id == car.asset.id)
                .unwrap()
                .1;
            let [x, y, z]: [f64; 3] =
                serde_json::from_value(meta["couplers"][side].clone()).unwrap();
            car.up * EARTH
                + (car.up.cross(car.forward) * x + car.up * y + car.forward * z) * car.scale
        };
        for pair in cars.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let rear = socket(a, "rear");
            let front = socket(b, "front");
            assert!(rear.distance(front) < 0.002);
            assert!(a.up.distance(b.up) * EARTH > 74.);
        }
    });
}

#[test]
fn distance_and_frustum_reject_far_occulted_and_offscreen_models() {
    let size = [1280, 720];
    let mut camera = Camera::new(size);
    camera.axes = camera::frame([0., 0.]);
    let asset = Asset {
        id: GpuMeshId(1),
        architecture: false,
        bounds: MeshBounds {
            min: [-30.; 3],
            max: [30.; 3],
        },
    };
    let pose = |p| Pose::ground(asset, p, DVec2::X, 100.);
    assert!(View::new(&camera, size).matrix(pose([0., 0.])).is_none());
    camera.mpp = 40.;
    let view = View::new(&camera, size);
    assert!(view.matrix(pose([0., 0.])).is_some());
    assert!(view.matrix(pose([180., 0.])).is_none());
    assert!(view.matrix(pose([50., 0.])).is_none());
    let mut center = pose([0., 0.]);
    center.limit_mpp = placement::MAX_MPP;
    let mut opacity = |km: f64| {
        camera.mpp = (km * 1000. / camera::SCALE_TARGET_PIXELS).max(camera::MIN_MPP);
        View::new(&camera, size).matrix(center).map(|m| m.0[1][3])
    };
    assert_eq!(opacity(2.), Some(1.));
    assert_eq!(opacity(10.), Some(1.));
    assert_eq!(opacity(20.), None);
    assert_eq!(opacity(25.), None);
    center.limit_mpp = corridors::VILLAGE_MPP;
    camera.mpp = corridors::VILLAGE_MPP;
    assert!(View::new(&camera, size).matrix(center).is_some());
    camera.mpp += 0.01;
    assert!(View::new(&camera, size).matrix(center).is_none());
}

#[test]
fn opening_network_resolves_evidence_and_suppresses_closed_routes() {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&data).unwrap();
    let mut network = load_world_network(bootstrap.sources(), 0).unwrap();
    let routes = Routes::opening(&network).unwrap();
    println!(
        "canonical routes with geometry: {} rail, {} sea",
        routes.rails.len(),
        routes.sea.len()
    );
    assert!(routes.rails.len() > 200 && routes.sea.len() > 140);
    assert!(routes.axes.nearest([2.3522, 48.8566]).0.is_some());
    let Some(qwg) = std::env::var_os("WWO_SCENE_QWG") else {
        eprintln!(
            "optional QWG fixture not provided; using controlled land mask for route closure"
        );
        with_catalog(|catalog| {
            let plan = Plan::new(catalog, &AllLand);
            let selected = Traffic::build(catalog, &AllLand, routes, &plan).unwrap();
            assert!(selected.paths().count() > 0);
            assert!(selected.paths().all(|(_, sea, _)| !sea));
            verify_closure(&mut network, selected);
        });
        return;
    };
    let path = std::path::Path::new(&qwg);
    let mask = WaterGeometry::open(path).unwrap();
    let root = path.parent().unwrap();
    let elevation = root.join("index.json").is_file().then(|| {
        crate::terrain::Catalogue::open(root, true, crate::terrain::LayerSelection::Auto, None)
            .unwrap()
            .city_elevation()
            .unwrap()
    });
    assert!(mask.water_segment([-30., 40.], [-31., 40.]).unwrap());
    assert!(!mask.water_segment([-6., 50.], [-2., 54.]).unwrap());
    for sign in [-1., 1.] {
        let a = [sign * 179.9999, 0.];
        let b = [-sign * 179.9999, 0.];
        assert!(mask.water_segment(a, b).unwrap());
        assert!(!mask.land_segment(a, b).unwrap());
    }
    with_catalog(|catalog| {
        let bytes =
            zstd::stream::decode_all(&include_bytes!("../historical-city-surface.bin.zst")[..])
                .unwrap();
        let masks = CityMask::read(&bytes);
        let mut plan = Plan::new(catalog, &mask);
        plan.masks = &masks;
        plan.elevation = elevation.as_ref().map(|e| e.sampler());
        let (_, old) = official_landmarks();
        let mut footprint_count = 0;
        old.reserve_footprints(|site, p, r| {
            footprint_count += 1;
            plan.legacy(site, p, r)
        });
        plan.sites(|name| locks(name, [1900, 1, 1])).unwrap();
        plan.cities(&routes.axes, |_| 0).unwrap();
        println!(
            "QWG: {} legacy footprints, {} landmarks, {} / 1662 city cores, T1..T5 {:?}",
            footprint_count,
            plan.landmarks.len(),
            plan.placed.iter().sum::<usize>(),
            plan.placed
        );
        check_landmarks(&plan);
        for (&key, &slot) in &plan.landmarks {
            let pose = plan.instances[slot];
            println!(
                "{key} {:?} scale {:.2}",
                camera::geographic(pose.up.to_array()),
                pose.scale
            );
        }
        assert_eq!(plan.placed[0], 32);
        assert!(plan.placed.iter().sum::<usize>() == 1662);
        plan.resources(&routes).unwrap();
        let mut counts = BTreeMap::new();
        for pose in &plan.instances {
            let p = camera::geographic(pose.up.to_array());
            // Bridge sites include over-water structures. Procedural
            // buildings and unmodified landmarks still require dry ground.
            if catalog.0.values().any(|(a, m)| {
                a.id == pose.asset.id && m.get("anchor").is_some() && m.get("city_key").is_some()
            }) {
                assert_eq!(
                    plan.landmarks
                        .values()
                        .filter(|&&i| plan.instances[i].asset.id == pose.asset.id)
                        .count(),
                    1
                );
            } else {
                assert!(mask.point_is_land(p).unwrap());
            }
            *counts.entry(pose.asset.id).or_insert(0usize) += 1;
        }
        let tally = |prefix: &str| {
            catalog
                .0
                .iter()
                .filter(|(k, _)| k.starts_with(prefix))
                .map(|(_, row)| counts.get(&row.0.id).copied().unwrap_or(0))
                .sum::<usize>()
        };
        println!(
            "QWG: {} land instances, {} distinct meshes, {} special cores, {} locks",
            plan.instances.len(),
            counts.len(),
            plan.landmarks.len(),
            tally("canal_lock")
        );
        for kit in [
            "americas_frontier",
            "east_asia",
            "south_southeast_asia",
            "islamic_mena",
            "eastern_europe",
            "western_europe",
        ] {
            assert!(
                catalog
                    .0
                    .iter()
                    .any(|(key, (asset, _))| key.contains(kit) && counts.contains_key(&asset.id)),
                "unused region {kit}"
            );
        }
        for region in [
            "west_europe",
            "east_europe",
            "east_asia",
            "south_se_asia",
            "mena",
            "americas",
        ] {
            assert!(tally(&format!("block_{region}")) > 0);
        }
        let west = catalog.get("block_west_europe").unwrap();
        // Both banks of the recorded district must survive shoreline clipping.
        for point in [[2.35, 48.88], [2.34, 48.842]] {
            assert!(plan
                .instances
                .iter()
                .any(|p| p.asset == west && p.up.distance(radial(point)) * EARTH < 600.));
        }
        assert_eq!(tally("t1_"), 0);
        assert_eq!(tally("canal_lock"), 1);
        for key in [
            "site_oil_derrick",
            "site_coal_mine",
            "site_iron_quarry",
            "site_heavy_mill",
            "site_river_wharf",
            "site_sea_port",
            "village_east_asia",
            "village_industrial_farm",
            "village_west_europe",
            "village_med_ottoman",
            "timber_sawmill",
            "plantation_estate",
            "grain_elevator",
            "t2_",
            "t3_",
            "t4_",
            "t5_",
        ] {
            assert!(tally(key) > 0, "missing {key}");
        }
        assert_eq!(plan.crossings.models.len(), 10_216);
        let mut traffic = Traffic::build(catalog, &mask, routes, &plan).unwrap();
        let live = live_traffic::LiveTraffic::new(&network);
        let mut opening = Vec::new();
        traffic.visit_services(0., &live, true, |p| opening.push(p));
        let mut running = Vec::new();
        traffic.visit_services(1., &live, true, |p| running.push(p));
        let mut paused = Vec::new();
        traffic.visit_services(1., &live, true, |p| paused.push(p));
        assert_eq!(opening.len(), running.len());
        assert_eq!(running, paused);
        for (a, b) in opening.iter().zip(&running) {
            assert!(a.up.distance(b.up) * EARTH > 1.);
        }
        assert_eq!(traffic.counts().1, 123);
        assert!(running.iter().any(|p| p.pigment == LOCOMOTIVE
            && p.up.distance(radial([2.35, 48.853])) * EARTH < 9000.));
        for hull in ["predreadnought_battleship_1900", "unit_river_barge", "cargo_steamer_1900"] {
            assert!(running.iter().any(|p| p.asset == catalog.get(hull).unwrap()), "{hull}");
        }
        let mut units = BTreeSet::new();
        traffic.catalogue(|p| {
            units.insert(p.asset.id);
        });
        for name in [
            "unit_steam_train",
            "unit_river_barge",
            "cargo_steamer_1900",
            "predreadnought_battleship_1900",
            "unit_cargo_steamer",
        ] {
            assert!(
                units.contains(&catalog.get(name).unwrap().id),
                "missing {name}"
            );
        }
        let ships = traffic.paths().filter(|(_, sea, _)| *sea).count();
        let trains = traffic.paths().count() - ships;
        println!("QWG: {ships} ship patrols, {trains} rail patrols after corridor filtering");
        assert!(ships > 0 && trains > 0);
        for (id, sea, path) in traffic.paths() {
            for n in 1..20 {
                let p =
                    camera::geographic(path.sample(path.length * f64::from(n) / 20.).0.to_array());
                if path.height(path.length * f64::from(n) / 20.) == 0. {
                    assert_ne!(mask.point_is_land(p).unwrap(), sea, "{id} {p:?}");
                }
            }
        }
        verify_closure(&mut network, traffic);
    });
}

fn official_landmarks() -> (crate::world::World, Landmarks) {
    // The registry is populated by production installation, not dummy
    // landmark identities. No GPU, UI session or external map pages needed.
    let mut world: crate::world::World =
        serde_json::from_str(r#"{"places":[],"tiles":[],"polities":[],"admin":[]}"#).unwrap();
    let old = Landmarks::install(&mut world, None).unwrap();
    (world, old)
}

fn check_landmarks(plan: &Plan) {
    assert_eq!(plan.landmarks.len(), 153);
    let mut identities = BTreeSet::new();
    for (&name, &slot) in &plan.landmarks {
        let pose = plan.instances[slot];
        assert!(identities.insert(pose.asset.id));
        let size = pose.asset.extent() * pose.scale;
        let radius = size.x.hypot(size.z);
        if let Some(anchor) = plan.catalog.0[name].1.get("anchor") {
            for crossing in &plan.crossings.models {
                if pose.up.distance_squared(crossing.up) < (1600. / EARTH).powi(2) {
                    assert!(
                        placement::separated(pose, *crossing),
                        "{name} overlaps bridge"
                    );
                }
            }
            let point: Geo = serde_json::from_value(anchor.clone()).unwrap();
            if placement::bridge(name) || plan.water.land(point).unwrap() {
                assert_eq!(pose.up, radial(point));
            } else {
                let actual = camera::geographic(pose.up.to_array());
                assert!(plan.water.land(actual).unwrap(), "{name}");
                let distance = pose.up.distance(radial(point)) * EARTH;
                let limit = match name {
                    "chicago_lake_port" => 353.,
                    "sg_tanjong_pagar" => 550.,
                    _ => 250.,
                };
                assert!(distance <= limit, "{name}: {distance}");
            }
            assert_eq!(pose.roof, 1.);
            assert_eq!(pose.pigment, SITE_PIGMENT);
            let ratio = pose.longest() / pose.nearest_house(&plan.instances).unwrap().longest();
            assert!((1.4..=1.7).contains(&ratio), "{name}: {ratio}");
        } else {
            // Half of the prescribed plan diagonal, by the 1900 gazetteer's
            // four population bands. Kyoto is a separately surveyed tier-3 core.
            let expected = match name {
                "philadelphia" | "tianjin" | "brussels_landmark" => 900.,
                "havana" | "melbourne" | "montreal" | "washington" | "delhi" | "nanjing"
                | "wuhan" | "alexandria" | "prague" | "lisbon_landmark" | "marseille_landmark"
                | "milan_landmark" | "kyoto" => 648.,
                "lima" | "seoul" | "algiers" | "athens" | "baghdad" | "tehran"
                | "venice_landmark" => 468.,
                "cape_town" | "jerusalem" => 378.,
                _ => panic!("unrecognised unanchored city landmark: {name}"),
            };
            assert!((radius - expected).abs() <= 0.1, "{name}: {radius} vs {expected}");
        }
        assert_eq!(pose.lift, 0.);
        for (i, other) in plan.instances.iter().enumerate() {
            if i == slot {
                continue;
            }
            let extent = other.asset.extent() * other.scale;
            let delta = (other.up - pose.up) * EARTH;
            if delta.length() >= radius + extent.x.hypot(extent.z) {
                continue;
            }
            assert!(
                placement::separated(pose, *other),
                "{name} overlaps plot {i}"
            );
        }
    }
}

#[test]
fn new_cores_replace_paired_details_and_leave_unrelated_sites_reserved() {
    with_catalog(|catalog| {
        let (_, old) = official_landmarks();
        let water = std::env::var_os("WWO_SCENE_QWG")
            .map(|path| WaterGeometry::open(std::path::Path::new(&path)).unwrap());
        let surface: &dyn Surface = water.as_ref().map_or(&AllLand as &dyn Surface, |w| w);
        let mut plan = Plan::new(catalog, surface);
        old.reserve_footprints(|site, p, r| plan.legacy(site, p, r));
        assert_eq!(old.opening_details().count(), 6);
        assert!(plan.vacant(radial([-74.0445, 40.68925]), 1.));
        plan.cities(&Axes::default(), |_| 0).unwrap();
        assert_eq!(plan.placed[0], 32);
        check_landmarks(&plan);
        for &(key, old, _) in &crate::glb_cold_loader::SUPERCITIES {
            if let Some(old) = old { assert!(catalog.get(old).is_err()); }
            assert_eq!(
                plan.landmarks
                    .keys()
                    .filter(|&&name| catalog.0[name].1["city_key"] == key)
                    .count(),
                4
            );
        }
        for &(key, name) in &placement::LANDMARKS {
            let pose = plan.instances[plan.landmarks[name]];
            assert_eq!(pose.asset, catalog.get(name).unwrap(), "{key}");
            let mut camera = Camera::new([1280, 720]);
            camera.axes = camera::frame(camera::geographic(pose.up.to_array()));
            for mpp in [camera::MIN_MPP, 40., 110., 155., 250.] {
                camera.mpp = mpp;
                assert_eq!(
                    View::new(&camera, [1280, 720]).matrix(pose).is_some(),
                    mpp < placement::MAX_MPP
                );
            }
        }
    });
}

fn verify_closure(network: &mut TransportNetwork, mut traffic: Traffic) {
    use wwo_map_lab::formal_bootstrap::economy_read::CorridorLoad;
    let loads: wwo_map_lab::formal_bootstrap::economy_read::CorridorLoads = traffic
        .paths()
        .map(|(id, _, _)| {
            (
                id.to_owned(),
                CorridorLoad {
                    moving_units: 1,
                    ..Default::default()
                },
            )
        })
        .collect();
    let mut before = 0;
    traffic.visit(
        2.,
        &live_traffic::LiveTraffic::with_loads(network, loads.clone()),
        |_| before += 1,
    );
    assert!(before > 0);
    let mut after = 0;
    for (id, _, _) in traffic.paths() {
        network.set_availability(id, false, 0).unwrap();
    }
    traffic.visit(
        2.,
        &live_traffic::LiveTraffic::with_loads(network, loads),
        |_| after += 1,
    );
    assert_eq!(after, 0);
}

#[test]
fn p78_live_slots_change_train_barge_and_freighter_instances() {
    use wwo_map_lab::{formal_bootstrap::economy_read::CorridorLoad, transport::TransportMode};
    // Only isolate the shoreline test. Use canonical routes, meshes and scheduling units.
    struct Clear;
    impl Surface for Clear {
        fn land(&self, _: Geo) -> io::Result<bool> {
            Ok(true)
        }
        fn clear(&self, _: Geo, _: Geo, _: bool) -> io::Result<bool> {
            Ok(true)
        }
    }
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let bootstrap = WorldBootstrap::load_from(&data).unwrap();
    let network = load_world_network(bootstrap.sources(), 0).unwrap();
    let routes = Routes::opening(&network).unwrap();
    with_catalog(|catalog| {
        let mut traffic =
            Traffic::build(catalog, &Clear, routes, &Plan::new(catalog, &Clear)).unwrap();
        let edges = [
            TransportMode::Rail,
            TransportMode::InlandWaterway,
            TransportMode::Shipping,
        ]
        .map(|mode| {
            traffic
                .paths()
                .find(|(id, _, path)| {
                    network.segment(id).unwrap().mode == mode && path.length >= 6600.
                })
                .unwrap()
                .0
                .to_owned()
        });
        for (moving_units, detained_units, expected) in [
            (0, 0, 0),
            (1, 0, 1),
            (10, 0, 2),
            (100, 0, 3),
            (0, 100, 0),
            (0, 0, 0),
        ] {
            let loads = edges
                .iter()
                .map(|id| {
                    (
                        id.clone(),
                        CorridorLoad {
                            moving_units,
                            detained_units,
                        },
                    )
                })
                .collect();
            let live = live_traffic::LiveTraffic::with_loads(&network, loads);
            let mut poses = Vec::new();
            traffic.visit(1., &live, |p| poses.push(p));
            assert_eq!(traffic.counts(), (2 * expected, expected));
            assert_eq!(poses.len(), traffic.instances());
            assert!(poses.len() <= traffic.max_instances());
            let mut paused = Vec::new();
            traffic.visit(1., &live, |p| paused.push(p));
            assert_eq!(poses, paused);
        }
    });
}

#[test]
fn p78_booked_rail_lot_appears_only_between_departure_and_delivery() {
    use wwo_map_lab::transport::{ModeSet, TransportMode};
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let mut w = WorldBootstrap::load_from(&data).unwrap().create("country_fra").unwrap();
    // Keep the booking on the mapped intercity track. The faster local
    // service via Mantes has no surveyed polyline in Routes::opening.
    w.close_transport_segment("rail:fr:local:paris:mantes", true).unwrap();
    let price = w.quote_stock("potatoes", 1000).unwrap().unit_centimes;
    let lot = w.buy_freight("potatoes", 1000, price).unwrap();
    let plan = w
        .quote_freight(lot, "place:rouen", ModeSet::only(TransportMode::Rail))
        .unwrap();
    let departure = plan.first_departure_minute();
    let arrival = plan.arrival_minute();
    let mut routes = Routes::opening(w.transport()).unwrap();
    let edge = &plan.route().legs[0].segment_id;
    assert_eq!(edge, "rail_paris_rouen");
    assert!(routes.rails.contains_key(edge));
    routes.rails.retain(|id, _| id == edge);
    routes.rivers.clear();
    routes.sea.clear();
    with_catalog(|catalog| {
        let mut traffic =
            Traffic::build(catalog, &AllLand, routes, &Plan::new(catalog, &AllLand)).unwrap();
        let mut trains = |world: &InitialWorld| {
            let live = live_traffic::LiveTraffic::new(world.map_freight_network());
            traffic.visit(0., &live, |_| {});
            traffic.counts().1
        };
        assert_eq!(trains(&w), 0);
        w.dispatch_quoted_freight(lot, plan).unwrap();
        if departure > 0 {
            w.advance_migrated_domains(departure, &BTreeMap::new())
                .unwrap();
        }
        assert_eq!(trains(&w), 1);
        w.advance_migrated_domains(arrival - departure, &BTreeMap::new())
            .unwrap();
        assert_eq!(trains(&w), 0);
    });
}
