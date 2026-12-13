use super::*;
use super::super::households::{HouseholdCommodity, HouseholdNeed};
use crate::formal_clock::GameClock;
use std::collections::BTreeSet;

fn economy() -> Population {
    let table: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../data/alpha/historical_world_economy_1900/countries_compact.json"
    )).unwrap();
    assert_eq!(table["field_order"][1], "entity_id");
    assert_eq!(table["field_order"][3], "population_value");
    let rows = table["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 151);
    let population = Population::initialize(rows.iter().map(|row| {
        (row[1].as_str().unwrap().to_owned(), row[3].as_u64().unwrap())
    }).collect());
    assert_eq!(population.totals().len(), rows.len());
    assert_eq!(population.global_total(), 1_595_074_246);
    population
}

#[test]
fn every_economic_root_has_a_diet_without_reassigning_the_population() {
    use Region::*;
    let pop = economy();
    let mut prior = BTreeMap::<_, (usize, u64)>::new();
    let mut reused = BTreeMap::<_, (usize, u64)>::new();
    let mut added = BTreeMap::<_, (usize, u64)>::new();
    for (root, &people) in pop.totals() {
        let profile = pop.basket_profile(root);
        assert_ne!(profile.diet, Diet::Existing(Other), "{root}");
        let stats = match profile.diet {
            Diet::Existing(region) if profile.region == Other => reused.entry(region).or_default(),
            Diet::Existing(region) => {
                assert_eq!(profile.region, region);
                prior.entry(region).or_default()
            }
            Diet::Regional { name, .. } => {
                assert_eq!(profile.region, Other);
                added.entry(name).or_default()
            }
        };
        stats.0 += 1;
        stats.1 += people;
    }
    // Independent opening populations by root profile, before pool subdivision.
    assert_eq!(prior, BTreeMap::from([
        (Atlantic, (13, 97_738_640)),
        (Continental, (10, 261_481_128)),
        (EastAsia, (3, 63_887_062)),
        (LatinAmerica, (9, 51_234_445)),
        (Mediterranean, (4, 59_362_154)),
        (NorthAfrica, (4, 45_692_308)),
        (NorthAmerica, (3, 80_920_745)),
        (SouthAsia, (2, 299_549_105)),
        (SouthChina, (1, 400_629_137)),
        (SouthernAfrica, (4, 3_842_353)),
        (TropicalAsia, (3, 55_646_860)),
    ]));
    assert_eq!(reused, BTreeMap::from([
        (LatinAmerica, (6, 5_889_333)), (Mediterranean, (1, 182_672)),
        (NorthAfrica, (2, 9_606_209)), (SouthernAfrica, (3, 2_003_758)),
        (TropicalAsia, (9, 25_854_194)),
    ]));
    // Independent per-zone totals from 20f0950b catch dropped or swapped roots.
    assert_eq!(added, BTreeMap::from([
        ("AlaskaSubsistence", (1, 62_271)),
        ("AndeanHighlands", (1, 1_100_787)),
        ("ArabianLittoral", (2, 302_964)),
        ("AtlanticMaize", (1, 146_008)),
        ("BalkanMaize", (3, 1_856_547)),
        ("CaribbeanProvision", (11, 4_843_208)),
        ("CongoForest", (6, 19_975_854)),
        ("EastAfricanGrains", (2, 13_101_905)),
        ("GreatLakesBanana", (1, 2_872_764)),
        ("GuaraniCassava", (1, 495_903)),
        ("GuianaRice", (2, 386_251)),
        ("GuineaYam", (6, 8_428_422)),
        ("HawaiiTaroRice", (1, 145_819)),
        ("HimalayanMixed", (2, 5_317_066)),
        ("HornHighlands", (2, 11_710_502)),
        ("HornPastoral", (3, 877_148)),
        ("IndianOceanIslands", (2, 267_250)),
        ("IranianPlateau", (2, 14_050_254)),
        ("MelanesianGardens", (4, 1_592_514)),
        ("SaharanPastoral", (1, 7_342)),
        ("SahelGrains", (4, 29_945_565)),
        ("SouthernDryland", (8, 9_406_442)),
        ("TimorDryland", (1, 346_512)),
        ("TurkestanOasis", (2, 1_778_282)),
        ("UpperGuineaRice", (5, 2_536_563)),
    ]));
    let original = prior.values().map(|v| v.0).sum::<usize>();
    let reuse = reused.values().map(|v| v.0).sum::<usize>();
    let new = added.values().map(|v| v.0).sum::<usize>();
    let people = added.values().chain(reused.values()).map(|v| v.1).sum::<u64>();
    assert_eq!((original, reuse, new, added.len()), (56, 21, 74, 25));
    assert_eq!(people, 175_090_309);
    assert_eq!(pop.global_total(), 1_595_074_246);
    println!("{} roots, {} fallback; unchanged {original}, reused {reuse}, new {new}/{} diets; \
        {people} people mapped, {} global", pop.totals().len(),
        pop.totals().len() - original - reuse - new, added.len(), pop.global_total());
}

#[test]
fn pool_specific_and_unknown_roots_keep_their_original_behavior() {
    use Region::*;
    for (root, pool, expected) in [
        ("qing_empire", "qing_hist_henan", NorthChina),
        ("qing_empire", "qing_hist_anhui", SouthChina),
        ("cshapes_gw_770", "shandong", SouthAsia),
        ("cshapes_gw_790", "pool", SouthAsia),
        ("cshapes_gw_800", "pool", TropicalAsia),
        ("synthetic_root", "shandong", Other),
    ] {
        assert_eq!(household_rules(root, pool), (expected, Diet::Existing(expected)));
    }
    for (root, expected) in [
        ("kingdom_of_siam", TropicalAsia), ("guatemala_1900", LatinAmerica),
        ("moroccan_sultanate", NorthAfrica), ("orange_free_state", SouthernAfrica),
        ("cshapes_gw_338", Mediterranean),
    ] {
        assert_eq!(household_rules(root, "district"), (Other, Diet::Existing(expected)));
    }
}

#[test]
fn all_staple_budgets_are_normalized_before_and_after_home_baking() {
    let pop = economy();
    let mut diets: BTreeSet<_> = pop.totals().keys().map(|k| pop.basket_profile(k).diet).collect();
    diets.insert(household_rules("qing_empire", "qing_hist_henan").1);
    assert_eq!(diets.len(), 37);
    diets.insert(Diet::Existing(Region::Other));
    let mut unique = BTreeSet::new();
    for diet in diets {
        assert!(unique.insert(diet.staples(true).map(f64::to_bits)), "{diet:?}");
        for urban in [true, false] {
            let shares = diet.staples(urban);
            assert!(shares.iter().all(|s| s.is_finite() && (0.0..=1.0).contains(s)));
            assert!((shares.iter().sum::<f64>() - 1.).abs() < 1e-12, "{diet:?}");
        }
    }
}

#[test]
fn cross_continent_calorie_patterns_and_coastal_pastoral_goods_differ() {
    let pop = economy();
    let diet = |root: &str| pop.basket_profile(root).diet;
    for (root, expected) in [
        ("cshapes_gw_4784", [4, 19, 12, 59, 6, 0]), // Sahel
        ("kingdom_of_siam", [1, 4, 75, 14, 6, 0]),
        ("haiti_1900", [6, 17, 24, 22, 31, 0]),
        ("emirate_of_bukhara", [28, 34, 23, 5, 6, 4]),
        ("principality_of_montenegro", [19, 21, 3, 43, 11, 3]),
        ("kingdom_of_romania", [54, 9, 1, 2, 24, 10]),
    ] {
        assert_eq!(diet(root).staples(true), expected.map(|n| f64::from(n) / 100.), "{root}");
    }
    assert!(diet("cshapes_gw_3").companions().0 > diet("cshapes_gw_4784").companions().0);
    assert!(diet("cshapes_gw_521").companions().1 > diet("cshapes_gw_911").companions().1);
}

#[test]
fn market_and_grouped_household_report_use_one_catalogue_energy_budget() {
    let pop = economy();
    let catalog: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../data/alpha/commodity_market_1900.json"
    )).unwrap();
    let goods: BTreeMap<_, _> = catalog["commodities"].as_array().unwrap().iter()
        .map(|g| (g["commodity_id"].as_str().unwrap(), g["unit_mass_kg"].as_u64().unwrap() as u32))
        .collect();
    assert_eq!(goods.len(), 67);
    let catalogue = |id: &str| Some(HouseholdCommodity {
        unit: "pack", mass_kg: goods[id], daily_units_per_person: 0.,
    });
    let kg = |rows: &[HouseholdNeed], id: &str| rows.iter().find(|row| row.id == id)
        .map_or(0., |row| row.quantity * f64::from(goods[id]));
    let clock = GameClock::default();
    let mut world_kg = BTreeMap::new();
    for (root, &people) in pop.totals() {
        let (_, rows) = pop.market_household_inputs(root, people, clock, 0, |_| 0, catalogue);
        let staples = pop.basket_profile(root).diet.staples(false);
        for ((id, kcal), share) in [("bread", 2570.), ("flour", 3640.), ("rice", 3560.),
            ("maize", 3640.), ("potatoes", 770.), ("rye", 3380.)].into_iter().zip(staples)
        {
            // The fixture has no age bands: the normal anonymous-adult equivalent is 0.89.
            let mass = kg(&rows, id);
            let actual = mass * kcal / (people as f64 * 0.89 * 1480.);
            assert!((actual - share).abs() < 1e-12, "{root}/{id}: {actual} vs {share}");
            *world_kg.entry(id).or_insert(0.) += mass;
        }
        for id in ["fish", "milk", "pulses", "vegetable_oil", "tea"] {
            let mass = kg(&rows, id);
            assert!(mass.is_finite() && mass > 0.);
            *world_kg.entry(id).or_insert(0.) += mass;
        }
    }
    let report = pop.household_needs(None, clock, catalogue).unwrap();
    assert_eq!(report.residents, 1_595_074_246);
    for (id, expected) in world_kg {
        assert!((kg(&report.needs, id) / expected - 1.).abs() < 1e-12, "{id}");
    }
}
