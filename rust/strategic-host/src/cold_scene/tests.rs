use super::*;
use super::{
    placement::Plan,
    traffic::{Axes, Consist, Routes, Track, Traffic},
};
use std::collections::BTreeSet;
use wwo_map_lab::{formal_bootstrap::WorldBootstrap, transport::map_data::load_world_network};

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
                    (
                        Asset {
                            id: *id,
                            bounds: *bounds,
                        },
                        meta,
                    ),
                )
            })
            .collect(),
    );
    assert_eq!(catalog.0.len(), 110);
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
    assert_eq!(module.entry_points.len(), 3);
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
    assert_eq!(placement::opening_cities().unwrap().len(), 624);
    assert_eq!(
        [40_000, 80_000, 170_000, 550_000].map(|n| placement::tier(n, 0)),
        [5, 4, 3, 2]
    );
    assert_eq!(placement::tier(140_000, 3), 3);
    with_catalog(|catalog| {
        let build = || {
            let mut plan = Plan::new(catalog, &AllLand);
            plan.legacy(Some(29), [2.2945, 48.8584], 75.);
            plan.cities(&Axes::default(), |_| 2).unwrap();
            assert_eq!(plan.replaced.len(), 1);
            assert_eq!(plan.replaced[0].0, 29);
            assert_eq!(
                plan.instances[plan.replaced[0].1].asset,
                catalog.get("t1_paris_landmark_core").unwrap()
            );
            let names: BTreeSet<_> = catalog
                .0
                .iter()
                .filter(|(name, _)| name.starts_with("t1_"))
                .map(|(_, row)| row.0.id)
                .collect();
            let cores: Vec<_> = plan
                .instances
                .iter()
                .filter(|p| names.contains(&p.asset.id))
                .collect();
            assert_eq!(cores.len(), 9);
            assert_eq!(
                cores.iter().map(|p| p.asset.id).collect::<BTreeSet<_>>(),
                names
            );
            assert!(plan.instances.len() < 24_000);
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
        for pair in cars.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let rear = a.up * EARTH + a.forward * (a.scale * f64::from(a.asset.bounds.min[2]));
            let front = b.up * EARTH + b.forward * (b.scale * f64::from(b.asset.bounds.max[2]));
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
            verify_closure(&mut network, &selected);
        });
        return;
    };
    let mask = WaterGeometry::open(std::path::Path::new(&qwg)).unwrap();
    assert!(mask.water_segment([-30., 40.], [-31., 40.]).unwrap());
    assert!(!mask.water_segment([-6., 50.], [-2., 54.]).unwrap());
    for sign in [-1., 1.] {
        let a = [sign * 179.9999, 0.];
        let b = [-sign * 179.9999, 0.];
        assert!(mask.water_segment(a, b).unwrap());
        assert!(!mask.land_segment(a, b).unwrap());
    }
    with_catalog(|catalog| {
        let mut plan = Plan::new(catalog, &mask);
        plan.sites(|name| locks(name, [1900, 1, 1])).unwrap();
        plan.cities(&routes.axes, |_| 0).unwrap();
        plan.resources(None).unwrap();
        let mut counts = BTreeMap::new();
        for pose in &plan.instances {
            let p = camera::geographic(pose.up.to_array());
            assert!(mask.point_is_land(p).unwrap());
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
            "QWG: {} land instances, {} distinct meshes, {} special cores, {} trees, {} locks",
            plan.instances.len(),
            counts.len(),
            tally("t1_"),
            tally("global_forest_"),
            tally("canal_lock")
        );
        assert_eq!(tally("t1_"), 9);
        assert_eq!(tally("canal_lock"), 1);
        for key in [
            "oil_derrick",
            "coal_iron_mine",
            "steel_blast",
            "timber_sawmill",
            "plantation_estate",
            "grain_elevator",
            "global_forest_conifer",
            "global_forest_broadleaf",
            "global_forest_tropical",
            "t2_",
            "t3_",
            "t4_",
            "t5_",
        ] {
            assert!(tally(key) > 0, "missing {key}");
        }
        let traffic = Traffic::build(catalog, &mask, routes, &plan).unwrap();
        let ships = traffic.paths().filter(|(_, sea, _)| *sea).count();
        let trains = traffic.paths().count() - ships;
        println!("QWG: {ships} ship patrols, {trains} rail patrols after corridor filtering");
        assert!(ships > 0 && trains > 0);
        for (id, sea, path) in traffic.paths() {
            for n in 1..20 {
                let p =
                    camera::geographic(path.sample(path.length * f64::from(n) / 20.).0.to_array());
                assert_ne!(mask.point_is_land(p).unwrap(), sea, "{id} {p:?}");
            }
        }
        verify_closure(&mut network, &traffic);
    });
}

fn verify_closure(network: &mut TransportNetwork, traffic: &Traffic) {
    let count = |network: &TransportNetwork| {
        let mut n = 0;
        traffic.visit(2., network, |_| n += 1);
        n
    };
    let initial = count(network);
    assert!(initial > 0);
    for (id, _, _) in traffic.paths() {
        network.set_availability(id, false, 0).unwrap();
    }
    assert_eq!(count(network), 0);
}
