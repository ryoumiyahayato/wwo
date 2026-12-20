use super::*;
use crate::{
    camera::{dot, frame, EARTH},
    map_release,
};
use serde_json::Value;
use std::{fs::File, io::BufReader, path::PathBuf};

fn data() -> PathBuf {
    std::env::var_os("WWO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("data")
        })
}

fn cities() -> impl Iterator<Item = City<'static>> {
    CITIES
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

fn roster() -> HashMap<String, Value> {
    include_str!("../../../../../data/world_map/historical/city_landscape_1900/candidates.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|c| matches!(c["decision"].as_str(), Some("D" | "P")))
        .map(|c| (c["city_id"].as_str().unwrap().to_owned(), c))
        .collect()
}

fn distance_km(a: [f64; 2], b: [f64; 2]) -> f64 {
    EARTH * dot(frame(a)[2], frame(b)[2]).clamp(-1., 1.).acos() / 1000.
}

#[derive(Deserialize)]
struct GazetteerCity {
    city_key: String,
    longitude: f64,
    latitude: f64,
    population_value: u64,
}

fn gazetteer() -> HashMap<String, GazetteerCity> {
    include_str!("../../../../../data/historical_population_1900/gazetteer/cities.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<GazetteerCity>(line).unwrap())
        .map(|g| (g.city_key.clone(), g))
        .collect()
}

#[derive(Deserialize)]
struct Release {
    places: Vec<Place>,
}

fn original() -> HashMap<String, Place> {
    let path = map_release::root(&data()).join("world.json");
    let release: Release =
        serde_json::from_reader(BufReader::new(File::open(path).unwrap())).unwrap();
    release
        .places
        .into_iter()
        .map(|p| (p.id.clone(), p))
        .collect()
}

#[test]
fn all_opening_capitals_and_roster_cities_have_unique_selectable_symbols() {
    let root = map_release::root(&data());
    let mut world = map_release::open(&root).unwrap();
    crate::landmarks::Landmarks::install(&mut world, Some(&root)).unwrap();
    let original = original();
    let mut capitals: HashMap<_, _> = world
        .polities
        .iter()
        .filter(|p| p.active(POLITICAL_OPENING_DATE) && !p.display_only)
        .map(|p| (p.id.as_str(), p))
        .collect();
    let mut roster = roster();
    let gazetteer = gazetteer();
    assert_eq!((capitals.len(), roster.len()), (148, 300));
    let mut places = HashMap::new();
    let mut names = HashSet::new();
    for p in world.places.iter().filter(|p| !p.reference) {
        assert!(
            places.insert(p.id.as_str(), p).is_none(),
            "duplicate {}",
            p.id
        );
        for english in [true, false] {
            let name = wwo_map_lab::display_names::place_ref(&p.id, english)
                .unwrap_or(if english { &p.name } else { &p.name_zh });
            if !name.is_empty() {
                assert!(
                    names.insert((english, name.to_lowercase())),
                    "duplicate {name}: {}",
                    p.id
                );
            }
        }
    }
    let (mut new_capitals, mut new_cities, mut restored, mut added) = (0, 0, 0, 0);
    let mut gazetteer_hits = 0;
    let mut keys = HashSet::new();
    for city in cities() {
        assert!(keys.insert(city.id));
        let p = places[city.id];
        assert!(
            p.selectable
                && p.display_symbol
                && !p.reference
                && crate::ui::active(POLITICAL_OPENING_DATE, &p.from_date, &p.to_date),
            "{}",
            city.id
        );
        assert_eq!(
            p.symbol,
            if city.capital_of.is_some() {
                "capital"
            } else {
                "city"
            }
        );
        assert_eq!(p.city_population, city.population);
        assert_eq!(p.coordinates, city.coordinates, "{}", city.id);
        assert_eq!(p.name, city.name, "{}", city.id);
        for name in [
            p.name.as_str(),
            p.name_zh.as_str(),
            wwo_map_lab::display_names::place_ref(&p.id, true).unwrap_or(&p.name),
            wwo_map_lab::display_names::place_ref(&p.id, false).unwrap_or(&p.name_zh),
        ] {
            assert!(
                !name.is_empty()
                    && !["仅供参考", "考据", "reference only", "source:"]
                        .iter()
                        .any(|s| name.to_lowercase().contains(s)),
                "{}",
                p.id
            );
        }
        let previous = original.get(city.id);
        added += usize::from(previous.is_none());
        if let Some(id) = city.capital_of {
            let unit = capitals
                .remove(id)
                .expect("unknown or repeated capital assignment");
            let zh = wwo_map_lab::display_names::entity_ref("capitals", id, false).unwrap();
            assert!(
                city.chinese().unwrap().split('（').next() == Some(zh),
                "{id} {}",
                p.name_zh
            );
            assert!(
                distance_km(p.coordinates, unit.capital_coordinates)
                    < if id == "argentina_1900" { 23. } else { 10. },
                "{id}"
            );
            new_capitals += usize::from(previous.is_none());
        }
        if let Some(key) = city.city_id {
            let c = roster.remove(key).expect("unknown or repeated roster city");
            assert_eq!(
                p.city_population,
                c["selected_observation"]["population_value"].as_u64(),
                "{key}"
            );
            let expected_id = match key {
                "landscape:hankou" => Some("place:hankow"),
                "landscape:kyoto" => Some("place:kyoto"),
                _ => c["existing_place_ids"][0].as_str(),
            };
            if let Some(expected_id) = expected_id {
                assert_eq!(p.id, expected_id, "{key}");
            }
            if let Some(old) = previous {
                assert!(expected_id.is_some(), "unexpected reuse for {key}");
                restored += usize::from(!old.display_symbol);
            } else {
                let gazetteer_key = match key {
                    "landscape:nancy" => "reba:chandler:982",
                    "landscape:toulon" => "reba:chandler:1439",
                    _ => key,
                };
                if let Some(g) = gazetteer.get(gazetteer_key) {
                    // The gazetteer points at French Cassel and at a site
                    // west of the historical centre of Rostov-on-Don.
                    if !matches!(key, "reba:chandler:266" | "reba:chandler:1206") {
                        assert!(
                            distance_km(p.coordinates, [g.longitude, g.latitude]) < 10.,
                            "{key}"
                        );
                    }
                    gazetteer_hits += 1;
                }
                let anchor = if key == "reba:chandler:1206" {
                    [39.714, 47.218]
                } else {
                    serde_json::from_value(c["point"].clone()).unwrap()
                };
                assert!(distance_km(p.coordinates, anchor) < 10., "{key} {}", p.id);
                new_cities += 1;
            }
        } else if city.capital_of.is_none() {
            let g = &gazetteer["reba:chandler:1520"];
            assert_eq!(city.id, "place:tsaritsyn");
            assert_eq!(p.name_zh, "察里津");
            assert_eq!(p.city_population, Some(g.population_value));
            assert!(distance_km(p.coordinates, [g.longitude, g.latitude]) < 2.);
        }
    }
    assert!(capitals.is_empty() && roster.is_empty());
    assert_eq!((gazetteer_hits, new_cities - gazetteer_hits), (181, 16));
    assert_eq!(
        (new_capitals, new_cities, restored, added),
        (120, 197, 74, 301)
    );
}

#[test]
fn new_points_are_on_land_in_their_opening_territory() {
    let data = data();
    let world = map_release::open(&map_release::root(&data)).unwrap();
    let original = original();
    let roster = roster();
    let mut points = Vec::new();
    for city in cities().filter(|c| !original.contains_key(c.id)) {
        let place = world.places.iter().find(|p| p.id == city.id).unwrap();
        // Spatial territories are independent of the government served by a
        // seat or the administrative ancestry of an urban population count.
        let expected = match city.id {
            "place:saint_louis_senegal" => "cshapes_gw_433",
            "place:abeokuta" | "place:ibadan" => "cshapes_gw_4781",
            "place:tsaritsyn" => "russian_empire",
            _ => city.capital_of.unwrap_or_else(|| {
                roster[city.city_id.unwrap()]["polity"]["id"]
                    .as_str()
                    .unwrap()
            }),
        };
        points.push((city.id, expected, place.coordinates));
    }
    assert_eq!(points.len(), 301);
    boundaries::check(&data, &world, &points);
}
