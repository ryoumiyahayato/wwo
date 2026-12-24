use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn lookup_preserves_sparse_registered_ids_and_static_references() {
    let registry: BTreeMap<String, AdminId> = serde_json::from_slice(include_bytes!(
        "../../../../../data/world_map/historical/admin_id_registry.json"
    ))
    .unwrap();
    // The current atlas keeps all historical regions and polity fallbacks.
    // This pins the aggregate IDs too, independently of the resource table.
    for (name, id) in &registry {
        if name.starts_with("administrative_region:")
            || name.starts_with("political_unit_fallback:")
        {
            assert!(district_natural_traits(*id).is_some(), "{name}");
        }
    }
    let registered: BTreeSet<_> = registry.into_values().collect();
    let mut active = BTreeSet::new();
    for row in all_district_natural_traits() {
        let id = row.admin_id;
        assert!(registered.contains(&id), "unregistered {id:?}");
        assert!(active.insert(id), "duplicate {id:?}");
        let first = district_natural_traits(id).unwrap();
        assert!(std::ptr::eq(first, row));
        assert!(std::ptr::eq(first, district_natural_traits(id).unwrap()));
    }
    assert_eq!(active.len(), 9058);
    assert!(active.last().unwrap().index() > active.len());
    assert!(AdminId::from_pixel(0).is_none());
    for &id in registered.difference(&active) {
        assert!(district_natural_traits(id).is_none(), "{id:?}");
    }
    assert!(district_natural_traits(AdminId::from_pixel(u16::MAX).unwrap()).is_none());
}

#[test]
fn coverage_matches_legacy_districts_including_all_zero_rows() {
    let legacy: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../data/world_map/historical/district_resources_1900.json"
    ))
    .unwrap();
    let mut ids = BTreeSet::new();
    let mut zeros = 0;
    let mut mapped = 0;
    let mut overlap = Vec::new();
    let mut unresolved = 0;
    let rollback = crate::formal_bootstrap::pre_batch_x_zeros().unwrap();
    for entry in legacy["districts"].as_array().unwrap() {
        let columns = entry.as_array().unwrap();
        let id: AdminId = serde_json::from_value(columns[0].clone()).unwrap();
        assert!(ids.insert(id), "duplicate legacy {id:?}");
        let row = district_natural_traits(id).unwrap();
        if rollback.districts.contains(&id) || columns[4..8].iter().all(|v| v.as_f64() == Some(0.0)) {
            zeros += 1;
            match row.coverage {
                Coverage::ZeroMapped => mapped += 1,
                Coverage::ZeroOverlap => overlap.push(id.index()),
                Coverage::ZeroUnresolved => unresolved += 1,
                other => panic!("unexpected coverage {other:?} for {id:?}"),
            }
        } else {
            assert!(
                matches!(
                    row.coverage,
                    Coverage::Resource | Coverage::ResourcePoint | Coverage::ResourceUnresolved
                ),
                "{id:?}"
            );
        }
    }
    assert_eq!((ids.len(), zeros), (8722, 405));
    assert_eq!((mapped, unresolved), (282, 119));
    overlap.sort_unstable();
    assert_eq!(overlap, [554, 555, 556, 557]);
    for row in all_district_natural_traits() {
        assert_eq!(
            row.coverage == Coverage::Aggregate,
            !ids.contains(&row.admin_id),
            "{:?}",
            row.admin_id
        );
    }
}

#[test]
fn field_coverage_matches_the_opening_geography() {
    let mut counts = [0; 13];
    let (mut any, mut complete) = (0, 0);
    for row in all_district_natural_traits() {
        let known = [
            row.soil_fertility_index.is_some(),
            row.mean_elevation_m.is_some(),
            row.mean_slope_deg.is_some(),
            row.climate_zone.is_some(),
            row.annual_precipitation_mm.is_some(),
            row.water_availability_index.is_some(),
            row.desert_fraction.is_some(),
            row.permafrost_fraction.is_some(),
            row.natural_grassland_fraction.is_some(),
            row.forest_fraction.is_some(),
            row.cropland_fraction.is_some(),
            row.pasture_fraction.is_some(),
            row.coastal_fraction.is_some(),
        ];
        any += usize::from(known.contains(&true));
        complete += usize::from(!known.contains(&false));
        for (count, present) in counts.iter_mut().zip(known) {
            *count += usize::from(present);
        }
    }
    assert_eq!((any, complete), (8497, 7064));
    assert_eq!(
        counts,
        [7867, 8377, 7988, 8180, 8180, 8180, 8180, 8180, 7616, 8371, 8244, 8244, 7995]
    );
}

#[test]
fn desert_uses_local_climate_including_wet_tropical_districts() {
    let get = |id| district_natural_traits(AdminId::from_pixel(id).unwrap()).unwrap();
    for id in [2572, 6021, 8657] {
        let row = get(id);
        assert_eq!(row.climate_zone, Some(ClimateZone::Tropical));
        assert!(row.annual_precipitation_mm.unwrap() > 1500.0);
        assert_eq!(row.desert_fraction, Some(0.0), "{id}");
    }
    let aswan = get(3125);
    assert_eq!(aswan.climate_zone, Some(ClimateZone::Arid));
    assert_eq!(aswan.desert_fraction, Some(1.0));
}

#[test]
fn unknown_traits_remain_distinct_from_measured_zero() {
    for row in all_district_natural_traits() {
        let id = row.admin_id;
        let normalized = [
            row.soil_fertility_index,
            row.water_availability_index,
            row.desert_fraction,
            row.permafrost_fraction,
            row.natural_grassland_fraction,
            row.forest_fraction,
            row.cropland_fraction,
            row.pasture_fraction,
            row.coastal_fraction,
        ];
        if matches!(
            row.coverage,
            Coverage::Aggregate
                | Coverage::ZeroOverlap
                | Coverage::ZeroUnresolved
                | Coverage::ResourceUnresolved
        ) {
            assert!(row.climate_zone.is_none(), "{id:?}");
            assert!(normalized.iter().all(Option::is_none), "{id:?}");
            assert!(row.mean_elevation_m.is_none(), "{id:?}");
            assert!(row.mean_slope_deg.is_none(), "{id:?}");
            assert!(row.annual_precipitation_mm.is_none(), "{id:?}");
            continue;
        }
        assert_eq!(
            row.coastal_fraction.is_none(),
            row.coverage == Coverage::ResourcePoint,
            "{id:?}"
        );
        for value in normalized.into_iter().flatten() {
            assert!((0.0..=1.0).contains(&value), "{id:?} {value}");
        }
        if let Some(m) = row.mean_elevation_m {
            assert!((-450.0..=8900.0).contains(&m), "{id:?} {m}");
        }
        if let Some(deg) = row.mean_slope_deg {
            assert!((0.0..=90.0).contains(&deg), "{id:?} {deg}");
        }
        if let Some(mm) = row.annual_precipitation_mm {
            assert!(mm.is_finite() && mm >= 0.0, "{id:?} {mm}");
        }
    }
    let get = |id| district_natural_traits(AdminId::from_pixel(id).unwrap()).unwrap();
    assert_eq!(get(1250).soil_fertility_index, None);
    assert_eq!(get(1250).cropland_fraction, Some(0.0));
    assert_eq!(get(554).cropland_fraction, None);
    assert!(get(520).cropland_fraction.unwrap() > 0.0);
    // A smoothed marine depth at Pukapuka is not a land elevation.
    assert_eq!(get(2641).mean_elevation_m, None);
}
