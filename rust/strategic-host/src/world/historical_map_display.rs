use super::*;
use crate::map_release;

impl World {
    /// The 2026-11-14 CI archive predates fixed IDs. These four unmodified
    /// admin and admin_state rows come from plot_wave9_b.py --prepare.
    pub(crate) fn with_flag_districts(mut self) -> Self {
        if self.fixed_admin_slots() == 0 {
            #[derive(Deserialize)]
            struct Districts {
                admin: Vec<Admin>,
                admin_state: Vec<AdminStateRecord>,
            }
            let rows: Districts = serde_json::from_str(include_str!("flag_districts.json")).unwrap();
            let registry: HashMap<String, u16> = serde_json::from_str(include_str!(
                "../../../../data/world_map/historical/admin_id_registry.json"
            )).unwrap();
            for row in &rows.admin {
                assert_eq!(row.admin_id.unwrap().index(), usize::from(registry[&row.id]));
            }
            self.admin.extend(rows.admin);
            self.index_fixed_admin().unwrap();
            self.initial_admin_state = self.load_admin_state(rows.admin_state).unwrap();
        }
        self
    }
}

#[test]
fn historical_source_year_preserves_numeric_dates_and_descriptive_provenance() {
    for (json, expected) in [
        (r#"{"year":1900}"#, Some(1900)),
        (r#"{"year":"1905"}"#, Some(1905)),
        (r#"{"year":"retrospective; events 1796, 1878, 1964"}"#, None),
        (r#"{"year":null}"#, None),
        (r#"{}"#, None),
    ] {
        let source: HistoricalAdminSourceMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(source.year.as_ref()
            .and_then(HistoricalAdminSourceYear::numeric_year), expected);
    }
    for invalid in [r#"{"year":-1}"#, r#"{"year":70000}"#, r#"{"year":{}}"#] {
        assert!(serde_json::from_str::<HistoricalAdminSourceMetadata>(invalid).is_err());
    }
    let directory: HistoricalAdminDirectory = serde_json::from_str(include_str!(
        "../../../../data/world_map/historical/france_administrative_identity_1900.json"
    )).unwrap();
    assert!(directory.sources.iter().any(|source| source.access_metadata.year.as_ref()
        .and_then(HistoricalAdminSourceYear::numeric_year).is_some()));
}

#[test]
fn historical_admin_source_accepts_integer_year() {
    let metadata: HistoricalAdminSourceMetadata =
        serde_json::from_str(r#"{"year":1900}"#).unwrap();
    let year = metadata.year.unwrap();
    assert_eq!(year, HistoricalAdminSourceYear::Year(1900));
    assert_eq!(year.numeric_year(), Some(1900));
}

#[test]
fn historical_admin_source_preserves_descriptive_year() {
    let metadata: HistoricalAdminSourceMetadata = serde_json::from_str(
        r#"{"year":"retrospective; events 1796, 1878, 1964"}"#,
    ).unwrap();
    let year = metadata.year.unwrap();
    assert_eq!(year, HistoricalAdminSourceYear::Description(
        "retrospective; events 1796, 1878, 1964".into(),
    ));
    assert_eq!(year.numeric_year(), None);
}

#[test]
fn historical_map_display_and_pick() {
    let data = std::env::var_os("WWO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../data"));
    let root = map_release::root(&data);
    let world = map_release::open(&root).unwrap();
    let visuals = crate::politics::PoliticalVisuals::open(&root, &world).unwrap();
    let visual_json: serde_json::Value =
        serde_json::from_reader(File::open(root.join("political-flags.json")).unwrap()).unwrap();
    let cases = [
        ([30.3, -18.8], "map_authority:gw_552"),
        ([31.4, -12.], "map_authority:gw_5518"),
        ([24., -14.], "map_authority:gw_5519"),
        ([40.8, 23.], "political_map_region:hejaz"),
        ([44.2, 24.5], "political_map_region:rashidi"),
        ([49.6, 25.], "political_map_region:hasa"),
        ([56., 20.], "political_map_region:oman"),
        ([38., 19.], ""),
    ];
    let mut pages = HashMap::new();
    for (point, expected) in cases {
        let regional = world
            .tiles
            .iter()
            .rposition(|tile| tile.level > 0 && crate::camera::inside(point, tile.core))
            .unwrap();
        for index in [0, regional] {
            let tile = &world.tiles[index];
            let pixels = pages.entry(index).or_insert_with(|| {
                Pixels::read_version(&root, tile, Some(map_release::TILE_SIGNATURE), true).unwrap()
            });
            let at = tile.offset_of(point);
            let owner = if pixels.terrain[at * 4 + 2] >= 192 {
                None
            } else {
                pixels.ids.at(at).0
            };
            if expected.is_empty() {
                assert_eq!(owner, None, "{point:?} {}", tile.path);
                continue;
            }
            let entry = owner.expect(expected);
            let polity = &world.polities[entry];
            assert!(polity.display_only);
            assert_eq!(polity.map_id(), expected);
            for date in ["1900-01-01", "1900-01-28", "1900-01-29", "1900-03-12", "1900-12-31", "1901-01-01"] {
                assert!(polity.active(date), "{expected} {date}");
                assert!(
                    visuals.record(entry).active(date),
                    "{expected} missing material on {date}"
                );
            }
            assert!(!polity.active("1899-12-31"));
            if expected.starts_with("map_authority:") {
                let visual = &visual_json["polities"][entry];
                assert_eq!(visual["visual"], "bsac_company_1893");
                assert_eq!(visual["role"], "COMPANY_FLAG");
                let geometry = expected.strip_prefix("map_authority:").unwrap();
                assert_eq!(polity.geometry_feature_id, geometry);
                assert_eq!(
                    (&*polity.from_date, &*polity.to_date),
                    ("1900-01-01", "1901-01-01")
                );
                assert_eq!(
                    world
                        .polities
                        .iter()
                        .filter(|row| row.geometry_feature_id == geometry)
                        .count(),
                    1
                );
            }
        }
    }
}

#[test]
fn opening_registry_corrects_gis_observation_dates_on_released_territories() {
    let data = std::env::var_os("WWO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../data"));
    let root = map_release::root(&data);
    let world = map_release::open(&root).unwrap();
    let visuals = crate::politics::PoliticalVisuals::open(&root, &world).unwrap();
    let pixels = Pixels::read_version(&root, &world.tiles[0], Some(map_release::TILE_SIGNATURE), false).unwrap();
    let covered: HashSet<_> = pixels.terrain.chunks_exact(4).enumerate()
        .filter(|(_, terrain)| terrain[2] < 192)
        .filter_map(|(at, _)| pixels.ids.at(at).0)
        .collect();
    for (id, flag) in [("cshapes_gw_522", "france_tricolour_1794"), ("cshapes_gw_531", "italy_1861")] {
        let (index, polity) = world.polities.iter().enumerate().find(|(_, p)| p.id == id).unwrap();
        assert!(covered.contains(&index), "{id} must have actual land pixels in the released map");
        assert!(polity.active("1900-01-01"), "{id} must exist before the first GIS observation");
        assert!(!polity.active("1899-12-31"));
        assert!(visuals.record(index).active("1900-01-01"), "{id} must have an opening flag");
        assert_eq!(visuals.record(index).visual, flag);
    }
}

#[test]
fn simulation_calendar_does_not_activate_future_or_expired_opening_records() {
    let mut row = serde_json::json!({
        "id":"fixture:future", "name":"Future historical record", "capital":"",
        "coordinates":[0,0], "capital_coordinates":[0,0], "status":"fixture",
        "controller_id":"", "from_date":"1901-01-01", "to_date":"1902-01-01", "rank":1
    });
    let future: Polity = serde_json::from_value(row.clone()).unwrap();
    assert!(!future.active("1900-01-01"));
    assert!(!future.active("1901-01-01"));
    row["from_date"] = "1898-01-01".into();
    row["to_date"] = "1900-01-01".into();
    let expired: Polity = serde_json::from_value(row.clone()).unwrap();
    assert!(!expired.active("1900-01-01"));
    assert!(!expired.active("1901-01-01"));
    row["to_date"] = "1901-01-01".into();
    let opening: Polity = serde_json::from_value(row).unwrap();
    assert!(!opening.active("1899-12-31"));
    assert!(opening.active("1900-12-31"));
    assert!(opening.active("1901-01-01"));
    assert!(opening.active("1910-01-01"));
    // The historical end date remains available as provenance.
    assert_eq!(opening.to_date, "1901-01-01");
}

#[test]
#[ignore = "requires installed global administrative WCM and opening population"]
fn global_level_two_picks_refresh_district_markets() {
    use wwo_map_lab::{
        administrative::{CommodityState, MarketLevel},
        formal_bootstrap::WorldBootstrap,
    };

    let data = PathBuf::from(std::env::var_os("WWO_DATA_DIR").expect("installed game data"));
    let root = map_release::root(&data);
    let map = map_release::open(&root).unwrap();
    let mut world = WorldBootstrap::load_from(&data)
        .unwrap()
        .create("german_empire")
        .unwrap();
    let cases = [
        (
            "place:chicago",
            [-87.68, 41.85],
            "administrative_region:newberry_us_il_state",
            1900,
            "united_states_1900",
        ),
        (
            "place:sao_paulo",
            [-46.63, -23.55],
            "administrative_region:ibge_br_sao_paulo",
            1900,
            "brazil_1900",
        ),
        (
            "place:cairo",
            [31.27, 30.05],
            "modern_admin1_fallback:EGY-1533:khedivate_of_egypt",
            2022,
            "khedivate_of_egypt",
        ),
        (
            "place:melbourne",
            [144.97, -37.81],
            "administrative_region:colony_gw_904",
            1900,
            "australia_colonies_1900",
        ),
        (
            "place:tokyo",
            [139.75, 35.69],
            "administrative_region:codh_jp_13",
            1920,
            "empire_of_japan",
        ),
        (
            "place:beijing",
            [116.39, 39.90],
            "administrative_region:qing_reference_zhili",
            2022,
            "qing_empire",
        ),
    ];
    let overview = Pixels::read_version(
        &root,
        &map.tiles[0],
        Some(map_release::TILE_SIGNATURE),
        true,
    )
    .unwrap();
    let berlin = AdminId::from_pixel(573).unwrap();
    assert_eq!(
        map.admin[map.fixed_admin_index(berlin).unwrap()].id,
        "administrative_region:germany_prussia_brandenburg"
    );
    let mut picked = Vec::new();
    for (place, point, key, year, unit) in cases {
        let (owner, pixel) = overview.ids.point_at(&map.tiles[0], point);
        let index = map.admin_from_pixel(pixel, owner).expect(place);
        let area = &map.admin[index];
        assert_eq!(area.id, key, "{place}");
        assert_eq!(area.level, Some(2));
        assert_eq!(area.registration().unwrap()._source_year, Some(year));
        if let Some(tile) = map
            .tiles
            .iter()
            .rev()
            .find(|t| t.ids && t.level > 0 && crate::camera::inside(point, t.core))
        {
            let page =
                Pixels::read_version(&root, tile, Some(map_release::TILE_SIGNATURE), true).unwrap();
            let (owner, regional) = page.ids.point_at(tile, point);
            assert_eq!(
                map.admin_from_pixel(regional, owner),
                Some(index),
                "{}",
                tile.path
            );
        }
        picked.push((place, area.admin_id.unwrap(), unit));
    }
    for point in [[-140., 0.], [0., -84.]] {
        assert_eq!(
            overview.ids.point_at(&map.tiles[0], point).1,
            AdministrativePixel::Unmapped
        );
    }
    let previous = world.administration().clone();
    for commodity in ["bread", "coal"] {
        world.select_administrative_commodity(commodity);
        world.refresh_administrative_markets();
        assert_eq!(world.administration().commodity_id(), Some(commodity));
        for &(place, id, unit) in &picked {
            let state = world.administration().get(id).unwrap();
            let scope = state.market_scope.as_ref().expect(place);
            assert_eq!(
                scope.domestic_market_id,
                world.macro_economy().markets()[unit].id,
                "{place}"
            );
            assert_eq!(scope.level, MarketLevel::District, "{place}");
            let center = if place == "place:sao_paulo" {
                "place:santos"
            } else {
                place
            };
            assert_eq!(scope.center_place.as_deref(), Some(center), "{place}");
            assert_eq!(
                state.market_id.as_deref(),
                Some(format!("market:center:{center}").as_str())
            );
            assert!(
                matches!(&state.commodity, CommodityState::Quoted { commodity_id, .. } if commodity_id == commodity),
                "{place} {:?}",
                state.commodity
            );
            assert_eq!(
                previous.get(id).unwrap().commodity,
                CommodityState::Unselected
            );
        }
    }
}
