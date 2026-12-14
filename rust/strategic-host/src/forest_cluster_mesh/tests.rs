use super::*;

const LAND: TerrainSample = TerrainSample {
    water_mask: WaterMask::DryLand,
    wet_fraction: 0.,
    height_m: 440.,
    snow_fraction: 0.,
    forest_fraction: 0.83,
    grade: 0.23,
};

fn cells() -> Vec<Cell> {
    (0..40)
        .flat_map(|y| {
            (0..40).map(move |x| Cell {
                x: 41_000 + x,
                y: 33_000 + y,
            })
        })
        .collect()
}

#[test]
fn filters_qwg_water_missing_snow_high_peaks_and_unforested_ground() {
    let sites = cells();
    let rejected = [
        TerrainSample {
            water_mask: WaterMask::Wet,
            ..LAND
        },
        TerrainSample {
            water_mask: WaterMask::Unknown,
            ..LAND
        },
        TerrainSample {
            wet_fraction: 0.25,
            ..LAND
        },
        TerrainSample {
            snow_fraction: 0.50,
            ..LAND
        },
        TerrainSample {
            height_m: 5200.,
            ..LAND
        },
        TerrainSample {
            forest_fraction: 0.12,
            ..LAND
        },
        TerrainSample {
            grade: f32::NAN,
            ..LAND
        },
    ];
    for site in rejected {
        assert!(generate(&sites, [0.; 3], 25.5, 100, |_| Some(site)).is_empty());
    }
    assert!(generate(&sites, [0.; 3], 25.5, 100, |_| None).is_empty());
    let mixed = generate(&sites, [0.; 3], 25.5, 100, |[lon, _]| {
        Some(TerrainSample {
            water_mask: if lon < -19.78 {
                WaterMask::Wet
            } else {
                WaterMask::DryLand
            },
            ..LAND
        })
    });
    assert!(!mixed.is_empty());
    for tree in mixed {
        let [x, _, z, _] = tree.centre_height;
        assert!(x.atan2(z).to_degrees() >= -19.78001);
        let centre = DVec3::new(x.into(), tree.centre_height[1].into(), z.into());
        assert!((centre.length() - EARTH_M - 440.).abs() < 0.6);
    }
}

#[test]
fn capped_layout_is_byte_stable_without_changing_when_lod_fades() {
    let sites = cells();
    let sorted = generate(&sites, [0.; 3], 25.5, usize::MAX, |_| Some(LAND));
    let mut reverse = sites.clone();
    reverse.reverse();
    reverse.extend_from_slice(&sites[..31]);
    let shuffled = generate(&reverse, [0.; 3], 52., usize::MAX, |_| Some(LAND));
    assert_eq!(sorted.len(), MAX_FOREST_INSTANCES);
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&sorted),
        bytemuck::cast_slice::<_, u8>(&shuffled)
    );
    let tiny = generate(&sites, [0.; 3], 25.5, 7, |_| Some(LAND));
    assert_eq!(tiny.len(), 7);
    assert_eq!(
        bytemuck::cast_slice::<_, u8>(&sorted[..7]),
        bytemuck::cast_slice::<_, u8>(&tiny)
    );
    let visibility_samples = [25.5, 31., 46., 60., 71., 125., 1250.].map(visibility);
    assert_eq!(visibility_samples[0], 1.);
    assert!(visibility_samples.windows(2).all(|v| v[0] >= v[1]));
    assert_eq!(visibility_samples[4..], [0.; 3]);
    assert!(generate(&sites, [0.; 3], 1250., 42, |_| panic!(
        "far scale cannot sample"
    ))
    .is_empty());
    println!(
        "forest max {}, far samples 0, LOD {visibility_samples:?}",
        sorted.len()
    );
}

#[test]
fn crossed_cards_have_small_vertex_and_upload_budgets() {
    assert_eq!(VERTICES.len(), 10);
    assert_eq!(INDICES.len() / 3, 8);
    for face in INDICES.chunks_exact(3) {
        let [a, b, c] =
            [face[0], face[1], face[2]].map(|i| glam::Vec3::from_array(VERTICES[i as usize].xyz));
        assert!((b - a).cross(c - a).length_squared() > 0.01);
    }
    assert_eq!(std::mem::size_of::<ForestInstance>(), 56);
    assert_eq!(std::mem::size_of::<ForestView>(), 80);
    assert_eq!(layouts()[0].array_stride, 20);
    assert_eq!(layouts()[1].array_stride, 56);
    assert_eq!(layouts()[1].attributes[3].offset, 44);
}

fn validate(shader: &str) -> wgpu::naga::Module {
    use wgpu::naga::{front::wgsl, valid::*};
    let module =
        wgsl::parse_str(shader).unwrap_or_else(|error| panic!("{}", error.emit_to_string(shader)));
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}", error.emit_to_string(shader)));
    module
}

#[test]
fn cards_and_production_farmland_wgsl_validate() {
    let forest = validate(SHADER);
    assert!(forest
        .entry_points
        .iter()
        .any(|entry| entry.name == "forest_card_vertex"));
    assert!(forest
        .entry_points
        .iter()
        .any(|entry| entry.name == "forest_card_fragment"));
    let terrain = [
        include_str!("../globe.wgsl"),
        include_str!("../landscape.wgsl"),
        include_str!("../city_material.wgsl"),
    ]
    .join("\n");
    let terrain = validate(&terrain);
    assert!(terrain
        .functions
        .iter()
        .any(|(_, function)| function.name.as_deref() == Some("field_row_ink")));
}
