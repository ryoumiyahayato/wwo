//! Validate the city coordinate itself. QWG supplies the coastline, independently
//! of the political raster (whose coastal pixels can have no owner).
use crate::{
    compact::Pack,
    map_release, terrain,
    world::{PoliticalIds, World, POLITICAL_OPENING_DATE},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};
use wwo_map_lab::water_geometry::WaterGeometry;

type Polygon = Vec<Vec<[f64; 2]>>;

#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Polygon(Polygon),
    MultiPolygon(Vec<Polygon>),
}

impl Geometry {
    fn contains(&self, [x, y]: [f64; 2]) -> bool {
        let in_ring = |ring: &Vec<[f64; 2]>| {
            ring.windows(2)
                .filter(|edge| {
                    let [a, b] = edge[0];
                    let [c, d] = edge[1];
                    (b > y) != (d > y) && x < a + (c - a) * (y - b) / (d - b)
                })
                .count()
                % 2
                == 1
        };
        let inside = |poly: &Polygon| in_ring(&poly[0]) && !poly[1..].iter().any(in_ring);
        match self {
            Self::Polygon(poly) => inside(poly),
            Self::MultiPolygon(polys) => polys.iter().any(inside),
        }
    }
}

#[derive(Deserialize)]
struct Feature {
    id: String,
    geometry: Geometry,
}

#[derive(Deserialize)]
struct Snapshot {
    features: Vec<Feature>,
}

// These two historical polygons miss the QWG town site. Check the
// local outline separately, with the dated seat or roster as authority.
fn local_outline(city: &str) -> Option<&'static str> {
    match city {
        "place:cadiz" => Some("ESP-5812"),
        "place:male" => Some("MDV-5234"),
        _ => None,
    }
}

pub(super) fn check(data: &Path, world: &World, points: &[(&str, &str, [f64; 2])]) {
    let historical = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/world_map/historical");
    let snapshot = |name: &str| {
        serde_json::from_slice::<Snapshot>(&std::fs::read(historical.join(name)).unwrap())
            .unwrap()
            .features
    };
    let mut borders = snapshot("cshapes_1900_snapshot.json");
    borders.extend(snapshot("cshapes_1900_coastal_cells.json"));
    borders.extend(snapshot("britain_historic_counties_coastal_cells.json"));
    let registry: HashMap<String, u32> =
        serde_json::from_slice(&std::fs::read(historical.join("admin_id_registry.json")).unwrap())
            .unwrap();
    let local: HashMap<String, Geometry> = serde_json::from_slice(
        &std::fs::read(historical.join("global_admin2_reference.json")).unwrap(),
    )
    .unwrap();
    // The published binary-test bundle separates rust/data/maps from data/QWG.
    let water_root =
        if data.ends_with("rust/data") && !data.join(terrain::HYDROLOGY_DIRECTORY).exists() {
            data.join("../../data")
        } else {
            data.to_owned()
        };
    let water = WaterGeometry::open(
        &water_root
            .join(terrain::HYDROLOGY_DIRECTORY)
            .join("water-geometry.qwg"),
    )
    .unwrap();
    let mut local_points = Vec::new();
    for &(id, expected, point) in points {
        let p = world
            .polities
            .iter()
            .find(|p| p.id == expected && !p.display_only && p.active(POLITICAL_OPENING_DATE))
            .unwrap();
        assert!(
            water.point_is_land(point).unwrap(),
            "{id} {point:?} in water"
        );
        if let Some(key) = local_outline(id) {
            assert!(registry.contains_key(&format!("modern_admin1_fallback:{key}:{expected}")));
            assert!(local[key].contains(point), "{id} {point:?} outside {key}");
            local_points.push(id);
        } else {
            assert!(
                borders
                    .iter()
                    .any(|f| f.id == p.geometry_feature_id && f.geometry.contains(point)),
                "{id} {point:?} outside {expected}"
            );
        }
    }
    local_points.sort_unstable();
    assert_eq!(local_points, ["place:cadiz", "place:male"]);
    println!(
        "{} QWG land points, {} historical polygons, local outlines for {local_points:?}",
        points.len(),
        points.len() - local_points.len()
    );
    // CI's old display-only raster has no fixed administrative IDs. Only
    // the full pack can cross-check against the current playable districts.
    if world.fixed_admin_slots() > 0 {
        check_registered_pixels(data, world, points);
    }
}

fn check_registered_pixels(data: &Path, world: &World, points: &[(&str, &str, [f64; 2])]) {
    let root = map_release::root(data);
    let mut pages = BTreeMap::new();
    for &(id, expected, point) in points {
        let [lon, lat] = point;
        let index = world
            .tiles
            .iter()
            .enumerate()
            .filter(|(_, tile)| {
                let [w, s, e, n] = tile.core;
                tile.ids && w <= lon && lon < e && s <= lat && lat < n
            })
            .max_by_key(|(_, tile)| tile.level)
            .unwrap()
            .0;
        pages
            .entry(index)
            .or_insert_with(Vec::new)
            .push((id, expected, point));
    }

    // Check mapped pixels against the independently validated territory.
    // Decode the political block once per page, never the terrain or artwork.
    let mut mapped = 0;
    for (index, cities) in pages {
        let tile = &world.tiles[index];
        let pack =
            Pack::open_version(&root.join(&tile.path), Some(map_release::TILE_SIGNATURE)).unwrap();
        let ids = PoliticalIds::read(&pack, tile, (tile.size[0] * tile.size[1]) as usize).unwrap();
        for (id, expected, point) in cities {
            let (owner, pixel) = ids.point_at(tile, point);
            let registered = world
                .admin_from_pixel(pixel, owner)
                .and_then(|i| world.admin[i].registered_polity_id());
            if let Some(actual) =
                registered.or_else(|| owner.map(|i| world.polities[i].id.as_str()))
            {
                let p = world.polities.iter().find(|p| p.id == actual).unwrap();
                assert!(p.active(POLITICAL_OPENING_DATE));
                let authority = if p.display_only {
                    p.authority_id.as_str()
                } else {
                    actual
                };
                assert_eq!(authority, expected, "{id} {point:?} {}", tile.path);
                mapped += 1;
            }
        }
    }
    println!(
        "{mapped} of {} also have a political pixel in the full release",
        points.len()
    );
}
