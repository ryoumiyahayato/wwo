use super::*;
use glam::Vec3;

const TOWN: City = City {
    lon_lat: [12.1, 48.5],
    population: 1_200,
    factories: 0,
    port: false,
};

#[test]
fn identical_input_gives_identical_instance_bytes_and_stable_blocks() {
    // Synthetic densities, with anchors in different hemispheres.
    for lon_lat in [[120.4, 31.2], [-58.4, -34.6], [30.9, -29.9], [-122.3, 47.6]] {
        let city = City {
            lon_lat,
            population: 680_100,
            factories: 80,
            port: true,
        };
        let a = city.layout(None).unwrap();
        let b = city.layout(None).unwrap();
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&a),
            bytemuck::cast_slice::<_, u8>(&b)
        );
        assert_eq!(
            instance_bytes(&a, |_| Some(8.)),
            instance_bytes(&b, |_| Some(8.))
        );
        let inland = City {
            factories: 0,
            port: false,
            ..city
        }
        .layout(None)
        .unwrap();
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&a[..inland.len()]),
            bytemuck::cast_slice::<_, u8>(&inland)
        );
        assert!(a
            .iter()
            .all(|r| r.east_south_m.iter().all(|v| v.is_finite())
                && r.scale.iter().all(|&s| s > 0. && s.is_finite())
                && (0. ..360.).contains(&r.heading_deg)));
    }
    let other = City {
        lon_lat: [12.2, 48.5],
        ..TOWN
    };
    assert_ne!(
        instance_bytes(&other.layout(None).unwrap(), |_| Some(0.)),
        instance_bytes(&TOWN.layout(None).unwrap(), |_| Some(0.))
    );
}

#[test]
fn population_and_facilities_bound_the_districts() {
    assert!(City {
        population: 0,
        ..TOWN
    }
    .layout(None)
    .unwrap()
    .is_empty());
    let town = TOWN.layout(None).unwrap();
    assert!(town.iter().all(|r| r.kind == Kind::House));
    assert_eq!(town.len(), 4);
    let large = City {
        population: 1_000_000,
        factories: 100,
        port: true,
        ..TOWN
    };
    let rows = large.layout(Some(0.)).unwrap();
    let counts = |kind| rows.iter().filter(|r| r.kind == kind).count();
    assert_eq!(rows[0].kind, Kind::Civic);
    assert_eq!(rows[0].east_south_m, [0.; 2]);
    assert_eq!(
        [
            counts(Kind::Civic),
            counts(Kind::House),
            counts(Kind::Works),
            counts(Kind::Wharf)
        ],
        [1, 141, 10, 7]
    );
    let core = rows.iter().filter(|r| r.kind == Kind::House);
    let east = core.clone().map(|r| r.east_south_m[0]).fold(0., f32::max);
    let south = core.map(|r| r.east_south_m[1]).fold(0., f32::max);
    assert!(rows
        .iter()
        .filter(|r| r.kind == Kind::Works)
        .all(|r| r.east_south_m[0] > east));
    assert!(rows
        .iter()
        .filter(|r| r.kind == Kind::Wharf)
        .all(|r| r.east_south_m[1] > south));
    let turned = large.layout(Some(90.)).unwrap();
    assert!(turned
        .iter()
        .filter(|r| r.kind == Kind::Wharf)
        .all(|r| r.east_south_m[0] > south && r.heading_deg == 90.));
    println!(
        "town={} metropolis={} [civic={} house={} works={} wharf={}]",
        town.len(),
        rows.len(),
        counts(Kind::Civic),
        counts(Kind::House),
        counts(Kind::Works),
        counts(Kind::Wharf)
    );
    let max = City {
        population: u64::MAX,
        factories: u32::MAX,
        ..large
    }
    .layout(None)
    .unwrap();
    assert_eq!(max.len(), MAX_INSTANCES);
    assert_eq!(max.chunk_by(|a, b| a.kind == b.kind).count(), 4);
    println!(
        "max instances={} uploaded bytes={}",
        max.len(),
        instance_bytes(&max, |_| Some(0.)).len()
    );
}

#[test]
fn populated_lots_are_disjoint_in_the_city_frame() {
    // All lots share this frame up to a half turn. Use actual mesh bounds,
    // including chimney and pier, so later mesh edits must respect streets.
    for population in [1, 24_999, 25_000, 300_000, u64::MAX] {
        let rows = City {
            population,
            factories: u32::MAX,
            port: true,
            ..TOWN
        }
        .layout(Some(0.))
        .unwrap();
        let rects: Vec<_> = rows
            .iter()
            .map(|row| {
                assert!(matches!(row.heading_deg, 0.0 | 180.0));
                let [x, z] = row.east_south_m;
                let [w, d] = mesh(row.kind)
                    .vertices
                    .iter()
                    .fold([0_f32; 2], |[w, d], v| {
                        [
                            w.max(v.position[0].abs() * row.scale[0]),
                            d.max(v.position[2].abs() * row.scale[2]),
                        ]
                    });
                (x, z, w, d)
            })
            .collect();
        for (i, &(x, z, w, d)) in rects.iter().enumerate() {
            for &(ox, oz, ow, od) in &rects[..i] {
                assert!(
                    (x - ox).abs() >= w + ow || (z - oz).abs() >= d + od,
                    "overlap at {x},{z}"
                );
            }
        }
    }
}

#[test]
fn invalid_anchors_are_rejected_and_dateline_is_canonical() {
    for lon_lat in [[f64::NAN, 0.], [0., 91.], [-181., 0.], [0., f64::INFINITY]] {
        assert!(City { lon_lat, ..TOWN }.layout(None).is_none());
    }
    assert!(TOWN.layout(Some(f32::NAN)).is_none());
    let bytes = |lon| {
        instance_bytes(
            &City {
                lon_lat: [lon, 0.],
                ..TOWN
            }
            .layout(None)
            .unwrap(),
            |_| Some(0.),
        )
    };
    assert_eq!(bytes(180.), bytes(-180.));
}

#[test]
fn low_poly_assets_have_consistent_hard_normals_and_valid_indices() {
    let mut total = 0;
    for kind in [Kind::House, Kind::Works, Kind::Wharf, Kind::Civic] {
        let m = mesh(kind);
        assert!(!m.vertices.is_empty() && m.vertices.len() <= 224);
        total += m.vertices.len();
        assert!(!m.indices.is_empty() && m.indices.len() % 3 == 0);
        for tri in m.indices.chunks_exact(3) {
            let v = [tri[0], tri[1], tri[2]].map(|id| m.vertices[id as usize]);
            let [a, b, c] = v.map(|v| Vec3::from_array(v.position));
            let cross = (b - a).cross(c - a);
            assert!(cross.is_finite() && cross.length_squared() > 1e-6);
            for corner in v {
                let n = Vec3::from_array(corner.normal);
                assert!(n.is_normalized() && n.dot(cross.normalize()) > 0.9999);
                assert!(corner.color.iter().all(|&c| (0. ..=1.).contains(&c)));
            }
        }
        println!(
            "{kind:?}: vertices={} triangles={}",
            m.vertices.len(),
            m.indices.len() / 3
        );
    }
    assert!(total <= 576);
    println!("combined vertices={total}");
}

#[test]
fn instance_upload_uses_existing_footprint_abi_and_can_skip_sites() {
    let rows = TOWN.layout(Some(0.)).unwrap();
    let data = instance_bytes(&rows, |r| {
        (r.east_south_m == rows[0].east_south_m).then_some(12.)
    });
    assert_eq!(data.len(), 40);
    let words: [f32; 10] = bytemuck::pod_read_unaligned(&data);
    assert_eq!(
        &words[4..7],
        &[rows[0].east_south_m[0], 12., rows[0].east_south_m[1]]
    );
    assert_eq!(&words[7..], &rows[0].scale);
    assert!(instance_bytes(&rows, |_| Some(f32::NAN)).is_empty());
}

#[test]
fn shader_validates_and_matches_the_instanced_vertex_contract() {
    use wgpu::naga::{self, valid::*};
    let module = naga::front::wgsl::parse_str(SHADER).unwrap();
    Validator::new(ValidationFlags::all(), Capabilities::empty())
        .validate(&module)
        .unwrap();
    let vertex = module
        .entry_points
        .iter()
        .find(|e| e.stage == naga::ShaderStage::Vertex && e.name == "cluster_vertex")
        .unwrap();
    assert!(module
        .entry_points
        .iter()
        .any(|e| e.stage == naga::ShaderStage::Fragment && e.name == "cluster_fragment"));
    let buffers = buffer_layouts();
    assert_eq!(buffers[0].step_mode, wgpu::VertexStepMode::Vertex);
    assert_eq!(buffers[1].step_mode, wgpu::VertexStepMode::Instance);
    assert!(buffers.iter().all(|b| b.array_stride == 40));
    assert_eq!(vertex.function.arguments.len(), 6);
    for (arg, slot) in vertex
        .function
        .arguments
        .iter()
        .zip(buffers.iter().flat_map(|b| b.attributes))
    {
        let Some(naga::Binding::Location { location, .. }) = &arg.binding else {
            panic!("missing vertex attribute")
        };
        assert_eq!(*location, slot.shader_location);
        let naga::TypeInner::Vector { size, scalar } = &module.types[arg.ty].inner else {
            panic!("expected vector")
        };
        assert_eq!(scalar.kind, naga::ScalarKind::Float);
        assert_eq!(scalar.width, 4);
        assert_eq!(
            slot.format,
            match size {
                naga::VectorSize::Tri => wgpu::VertexFormat::Float32x3,
                naga::VectorSize::Quad => wgpu::VertexFormat::Float32x4,
                _ => panic!("unexpected attribute width"),
            }
        );
    }
}
