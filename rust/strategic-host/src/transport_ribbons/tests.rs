use super::*;
use cargo_ship_instances::{steamer, MotionClock};
use wwo_map_lab::{formal_bootstrap::WorldBootstrap, transport::map_data::load_world_network};

fn chart(center: [f64; 2], range_m: f64, mpp: f64) -> Chart {
    Chart {
        origin: DVec3::from_array(camera::frame(center)[2]),
        range_m,
        mpp,
    }
}

fn point(chart: Chart, vertex: &RibbonVertex) -> DVec3 {
    DVec3::from_array(vertex.point.map(f64::from)) + chart.origin * EARTH
}

#[test]
fn canonical_catalogue_245_rails_172_ocean_33_river_reaches() {
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let world = WorldBootstrap::load_from(&data).unwrap();
    let network = load_world_network(world.sources(), 0).unwrap();
    let ribbons = TransportRibbons::from_opening(&network).unwrap();
    let tally = [Kind::Rail, Kind::Sea, Kind::River]
        .map(|kind| ribbons.paths.values().filter(|v| v.0 == kind).count());
    assert_eq!(tally, [245, 172, 33]);
    for kind in [Kind::Rail, Kind::Sea, Kind::River] {
        let (id, (_, path)) = ribbons.paths.iter().find(|(_, v)| v.0 == kind).unwrap();
        let centre = camera::geographic(path.sample(path.metres * 0.5).0.to_array());
        let chart = chart(centre, 1700., 25.5);
        let mut local = Ribbons::default();
        local.strip(path, kind, chart, &mut |_, _| Some(0.));
        assert!(!local.indices.is_empty(), "{id}");
        assert!(!local.truncated, "{id}");
    }
    let (id, (_, path)) = ribbons
        .paths
        .iter()
        .find(|(id, v)| {
            v.0 == Kind::Sea
                && network
                    .availability(id)
                    .is_some_and(|state| state.open && state.capacity_units > 0)
        })
        .unwrap();
    let time = MotionClock::at(123_456);
    let global = chart([0., 0.], 4. * EARTH, 25.5);
    assert!(path.metres > 1_000.);
    assert!(ribbons
        .cargo_ships(global, time, &network, |_| false, |_| Some(0.))
        .is_empty());
    assert_eq!(
        ribbons
            .cargo_ships(
                global,
                time,
                &network,
                |active| active == id.as_str(),
                |_| Some(0.)
            )
            .len(),
        1
    );
    assert!(ribbons
        .cargo_ships(
            global,
            time,
            &network,
            |active| active == id.as_str(),
            |_| None
        )
        .is_empty());
    println!(
        "canonical tracks: rail={} shipping={} river={}",
        tally[0], tally[1], tally[2]
    );
}

#[test]
fn each_ribbon_edge_drapes_independently_with_clearance() {
    let track = Path::new([[7., 48.], [7.14, 48.], [7.2, 48.05]]).unwrap();
    let view = chart([7.10, 48.], 19_000., 25.5);
    for kind in [Kind::Rail, Kind::Sea, Kind::River] {
        let mut height = |sample_kind, [lon, lat]: [f64; 2]| {
            assert_eq!(sample_kind, kind);
            Some(if kind == Kind::Rail {
                130. + (lon - 7.) * 800. + (lat - 48.) * 4900.
            } else if kind == Kind::River {
                52. + (lon - 7.) * 4.
            } else {
                0.
            })
        };
        let mut mesh = Ribbons::default();
        mesh.strip(&track, kind, view, &mut height);
        assert!(mesh.indices.len() > 100);
        for v in &mesh.vertices {
            let p = point(view, v);
            let actual_h = p.length() - EARTH;
            let expected_h = height(kind, camera::geographic(p.normalize().to_array())).unwrap();
            let bias = if kind == Kind::Rail { 0.9 } else { 0.38 };
            assert!((actual_h - expected_h - bias).abs() < 0.012);
            assert_eq!(v.kind, kind as u32);
        }
        if kind == Kind::Rail {
            assert!(mesh
                .vertices
                .chunks_exact(2)
                .any(|v| (point(view, &v[0]).length() - point(view, &v[1]).length()).abs() > 0.7));
        }
        for tri in mesh.indices.chunks_exact(3) {
            let a = point(view, &mesh.vertices[tri[0] as usize]);
            let b = point(view, &mesh.vertices[tri[1] as usize]);
            let c = point(view, &mesh.vertices[tri[2] as usize]);
            assert!((b - a).cross(c - a).dot(a) > 0.);
        }
    }
}

#[test]
fn missing_surface_never_bridges_the_gap() {
    let track = Path::new([[11.9, 4.], [12.1, 4.]]).unwrap();
    let view = chart([12., 4.], 20_000., 25.5);
    let mut mesh = Ribbons::default();
    mesh.strip(&track, Kind::Sea, view, &mut |_, p| {
        (!(11.985..=12.015).contains(&p[0])).then_some(0.)
    });
    assert!(!mesh.indices.is_empty());
    for quad in mesh.vertices.chunks_exact(4) {
        let coords: Vec<_> = quad
            .iter()
            .map(|v| camera::geographic(point(view, v).normalize().to_array())[0])
            .collect();
        assert!(coords.iter().all(|v| *v < 11.985) || coords.iter().all(|v| *v > 12.015));
    }
}

#[test]
fn spherical_dateline_and_culling_preserve_local_distance() {
    let p = Path::new([[179.9, 8.], [180., 8.], [-180., 8.], [-179.90, 8.]]).unwrap();
    assert!((21_000. ..23_000.).contains(&p.metres));
    let a = p.sample(p.metres * 0.5 - 30.).0;
    let b = p.sample(p.metres * 0.5 + 30.).0;
    assert!((a.distance(b) * EARTH - 60.).abs() < 0.01);
    assert!(camera::geographic(a.to_array())[0] > 179.9);
    assert!(camera::geographic(b.to_array())[0] < -179.9);
    let view = chart([180., 8.], 3_000., 25.5);
    let mut mesh = Ribbons::default();
    let calls = std::cell::Cell::new(0);
    mesh.strip(&p, Kind::Sea, view, &mut |_, _| {
        calls.set(calls.get() + 1);
        Some(0.)
    });
    assert!(!mesh.indices.is_empty() && calls.get() < 210);
    assert!(mesh
        .vertices
        .iter()
        .all(|v| glam::Vec3::from_array(v.point).length() < 3200.));
    let mut far = Ribbons::default();
    far.strip(&p, Kind::Sea, chart([0., 8.], 3000., 25.5), &mut |_, _| {
        panic!("opposite globe")
    });
    assert!(far.indices.is_empty());
}

#[test]
fn lod_is_monotone_and_culled_before_height_sampling() {
    for (kind, end) in [(Kind::Rail, 1900), (Kind::Sea, 4200), (Kind::River, 1250)] {
        assert_eq!(kind.opacity(25.5), 1.);
        assert!(kind.opacity(f64::from(end) * 0.65) < 1.);
        assert_eq!(kind.opacity(f64::from(end)), 0.);
        assert_eq!(kind.opacity(f64::NAN), 0.);
        assert!((2..end).all(|m| kind.opacity(f64::from(m)) <= kind.opacity(f64::from(m - 1))));
        let p = Path::new([[3., 1.], [3.2, 1.]]).unwrap();
        let mut mesh = Ribbons::default();
        mesh.strip(
            &p,
            kind,
            chart([3.1, 1.], 10_000., f64::from(end)),
            &mut |_, _| panic!("far terrain query"),
        );
        assert!(mesh.indices.is_empty());
    }
    assert!(cargo_ship_instances::opacity(125.) > 0.);
    assert_eq!(cargo_ship_instances::opacity(245.), 0.);
}

#[test]
fn budget_bounds_mesh_even_for_a_whole_globe_near_view() {
    let p = Path::new([[0., 0.], [179., 0.]]).unwrap();
    let mut mesh = Ribbons::default();
    mesh.strip(
        &p,
        Kind::Rail,
        chart([0., 0.], EARTH * 4., 25.5),
        &mut |_, _| Some(0.),
    );
    assert!(mesh.truncated);
    assert_eq!(mesh.indices.len(), MAX_RIBBON_QUADS * 6);
    assert_eq!(mesh.vertices.len(), MAX_RIBBON_QUADS * 4);
}

#[test]
fn steamer_pose_is_byte_deterministic_and_pause_freezes_motion() {
    let path = Path::new([[179., 13.], [179.95, 13.], [-179.9, 13.], [-178.2, 13.3]]).unwrap();
    let chart = chart([180., 13.], EARTH, 25.5);
    let mut time = MotionClock::at(50_000);
    let place = |id, t| cargo_ship_instances::place(id, &path, chart, t, &|_| Some(4.));
    let a = place("sea:test", time).unwrap();
    let b = place("sea:test", time).unwrap();
    assert_eq!(bytemuck::bytes_of(&a), bytemuck::bytes_of(&b));
    assert_ne!(
        bytemuck::bytes_of(&a),
        bytemuck::bytes_of(&place("sea:other", time).unwrap())
    );
    time.advance(900_000, true);
    let held = place("sea:test", time).unwrap();
    assert_eq!(bytemuck::bytes_of(&a), bytemuck::bytes_of(&held));
    time.advance(10_000, false);
    let moving = place("sea:test", time).unwrap();
    let v3 = |a: [f32; 4]| glam::Vec3::new(a[0], a[1], a[2]);
    let moved = v3(moving.position_alpha) - v3(a.position_alpha);
    assert!((54. ..76.).contains(&moved.length()), "{moved:?}");
    assert!(moved.normalize().dot(v3(a.forward_length)) > 0.995);
    assert!(v3(a.right_width).dot(v3(a.forward_length)).abs() < 1e-6);
    assert!(
        (v3(a.right_width)
            .cross(v3(a.up_height))
            .dot(v3(a.forward_length))
            - 1.)
            .abs()
            < 1e-6
    );
    assert!(cargo_ship_instances::place("sea:test", &path, chart, time, &|_| None).is_none());
}

#[test]
fn steamer_mesh_and_wgsl_match_the_gpu_contract() {
    let model = steamer();
    assert!((200..=360).contains(&model.hull.len()));
    assert_eq!(model.wake.len(), 12);
    assert!(model.wake.iter().all(|v| v.position[2] < 0.));
    for v in model.hull.iter().chain(&model.wake) {
        assert!((glam::Vec3::from_array(v.normal).length() - 1.).abs() < 1e-6);
    }
    assert!(model.wake.iter().all(|v| v.normal[1] > 0.99));
    assert_eq!(std::mem::size_of::<ViewUniform>(), 80);
    use wgpu::naga::{self, valid::*};
    let module = naga::front::wgsl::parse_str(SHADER)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    for (name, stage, attributes) in [
        ("ribbon_vertex", naga::ShaderStage::Vertex, 4),
        ("ribbon_fragment", naga::ShaderStage::Fragment, 0),
        ("ship_vertex", naga::ShaderStage::Vertex, 7),
        ("wake_vertex", naga::ShaderStage::Vertex, 7),
        ("ship_fragment", naga::ShaderStage::Fragment, 0),
    ] {
        let entry = module.entry_points.iter().find(|e| e.name == name).unwrap();
        assert_eq!(entry.stage, stage);
        if attributes > 0 {
            let ty = &module.types[entry.function.arguments[0].ty].inner;
            let naga::TypeInner::Struct { members, .. } = ty else {
                panic!("vertex input struct");
            };
            assert_eq!(members.len(), attributes);
            assert!(members.iter().enumerate().all(|(i,m)|
                matches!(m.binding.as_ref(), Some(naga::Binding::Location { location, .. }) if *location == i as u32)));
        }
    }
    assert_eq!(RibbonVertex::layout().array_stride, 28);
    assert_eq!(cargo_ship_instances::Vertex::layout().array_stride, 40);
    assert_eq!(cargo_ship_instances::Instance::layout().array_stride, 64);
    println!(
        "low-poly steamer triangles={} wake={}",
        model.hull.len() / 3,
        model.wake.len() / 3
    );
}
