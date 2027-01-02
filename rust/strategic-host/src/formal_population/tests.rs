use super::*;

const OPENING: &str = "person:opening";

fn opening() -> Population {
    let mut population = Population::initialize(BTreeMap::from([("a".to_owned(), 8), ("b".to_owned(), 3)]));
    population.claim(OPENING, "a").unwrap();
    population
}

#[test]
fn finality_population_restores_daily_flows_and_named_origins() -> io::Result<()> {
    use crate::formal_clock::MINUTES_PER_DAY as D;
    let mut p = opening();
    p.record_anonymous_births("a", 2, D)?;
    p.transfer_unmanaged("a", "b", 4, 0, 2*D)?;
    p.record_anonymous_deaths("b", 5, 3*D)?;
    p.move_person(OPENING, "b", 4*D)?;
    let mut clock = GameClock::default();
    clock.advance_minutes(10*D)?;
    let stats = |p: &Population| p.recorded_population_days(Some("b"),clock,31).into_iter()
        .map(|d| (d.population,d.immigration,d.deaths,d.net())).collect::<Vec<_>>();
    let before = stats(&p);
    let revision = p.journal_revision();
    p.close_population_history(10)?;
    let loaded = opening().restore_native(serde_json::from_value(serde_json::to_value(p.snapshot())?)?, 10*D)?;
    assert_eq!(stats(&loaded),before);
    assert_eq!(loaded.journal_revision(),revision);
    assert_eq!(loaded.pools,p.pools);
    assert_eq!(loaded.named,p.named);
    p.move_person(OPENING, "a", 12*D)?;
    p.move_person(OPENING, "b", 13*D)?;
    p.close_population_history(45)?;
    let loaded = opening().restore_native(p.snapshot(),45*D)?;
    assert_eq!(loaded.journal_revision(),revision+2);
    assert_eq!(loaded.pools,p.pools);
    assert_eq!(loaded.named,p.named);
    Ok(())
}

#[test]
fn finality_ten_year_pool_base_preserves_ages_transfers_and_fixed_size() -> io::Result<()> {
    use crate::formal_clock::MINUTES_PER_DAY as D;
    use crate::formal_save::binary;
    let world = crate::formal_bootstrap::WorldBootstrap::load()?.create("british_isles_1900")?;
    let mut initial = opening();
    initial.opening = world.population().opening.clone();
    assert!(initial.opening_version().unwrap() >= 2);
    let mut pop = initial.clone();
    let mut sizes = Vec::new();
    for i in 0..=130 {
        let day = 40 + i*365;
        let mut clock = GameClock::default();
        clock.advance_minutes(day*D)?;
        let year = clock.current_date().year;
        let id = CohortId::new("simulation_births_male", year.to_string())?;
        pop.record_anonymous_births("a", 11, day*D)?;
        pop.transfer_cohort("a", "b", &id, 3, day*D+1)?;
        pop.record_cohort_deaths("a", &id, 1, day*D+2)?;
        pop.close_population_history(day+32)?;
        pop.fold_oldest(year);
        assert!(pop.cohorts["a"].len() <= 2 * 126);
        let value = serde_json::to_value(pop.snapshot())?;
        assert!(value["rollup"].get("births").is_none());
        assert!(value["rollup"]["counts"].as_array().unwrap().is_empty());
        if i < 10 { sizes.push(binary::encode(&value)?.len()); }
        let loaded = initial.clone().restore_native(serde_json::from_value(value)?, (day+32)*D)?;
        assert_eq!(loaded.cohorts, pop.cohorts);
        assert_eq!(loaded.pools, pop.pools);
        assert_eq!(loaded.global_total(), 11 + 10*(i as u64 + 1));
        pop = loaded;
    }
    eprintln!("ten annual pool snapshots (bytes)={sizes:?}");
    assert!(sizes.iter().all(|&n| n == sizes[0]));
    Ok(())
}

#[test]
fn daily_population_totals_track_world_gross_migrations_and_local_boundary_crossings() {
    use crate::formal_clock::MINUTES_PER_DAY;

    let mut population = opening();
    population.record_anonymous_births("a", 2, 30).unwrap();
    population.transfer_unmanaged("a", "b", 3, 0, MINUTES_PER_DAY).unwrap();
    population.move_person(OPENING, "b", MINUTES_PER_DAY + 1).unwrap();
    population.record_death(OPENING, MINUTES_PER_DAY + 2).unwrap();
    let mut clock = GameClock::default();
    clock.advance_minutes(MINUTES_PER_DAY + 2).unwrap();
    let days = |scope| population.recorded_population_days(scope, clock, 14);

    let world = days(None);
    assert_eq!(world.len(), 2);
    assert_eq!((world[0].population, world[0].births), (Some(13), 2));
    assert_eq!((world[1].population, world[1].net()), (Some(12), -1));
    assert_eq!((world[1].immigration, world[1].emigration), (4, 4));

    let source = days(Some("a"));
    let destination = days(Some("b"));
    assert_eq!((source[0].population, source[1].population, source[1].emigration), (Some(10), Some(6), 4));
    assert_eq!((destination[0].population, destination[1].population), (Some(3), Some(6)));
    assert_eq!((destination[1].immigration, destination[1].deaths), (4, 1));
}

#[test]
fn native_population_replays_sparse_cohorts_and_resident_changes() {
    let mut population = opening();
    let id = CohortId::new("population-fixture", "group-1").unwrap();
    let definition = CohortDefinition {
        provenance: CohortProvenance::Fixture,
        sex: Some(CohortSex::Female),
        birth_years: Some(CohortBirthYears { earliest: 1870, latest: 1880 }),
    };
    population.alloc_cohort("a", id.clone(), definition, 4, 0).unwrap();
    assert!(population.alloc_cohort("a", id.clone(), definition, 1, 0).is_err());
    assert!(population.transfer_unmanaged("a", "b", 3, 1, 1).is_err());
    population.transfer_unmanaged("a", "b", 2, 1, 1).unwrap();
    population.transfer_cohort("a", "b", &id, 2, 1).unwrap();
    population.materialize_person("person:materialized", "a", Some(&id), 2).unwrap();
    population.move_person("person:materialized", "b", 3).unwrap();
    population.arrive_person("person:arrival", "b", 4).unwrap();
    population.record_named_birth("person:child", "b", 4).unwrap();
    population.record_anonymous_births("a", 3, 5).unwrap();
    population.record_anonymous_deaths("a", 1, 6).unwrap();
    assert!(population.record_cohort_deaths("b", &id, 3, 7).is_err());
    population.record_cohort_deaths("b", &id, 1, 7).unwrap();
    population.record_death(OPENING, 8).unwrap();
    assert!(population.arrive_person(OPENING, "b", 9).is_err());

    let saved = serde_json::to_value(population.snapshot()).unwrap();
    let restored = opening().restore_native(serde_json::from_value(saved.clone()).unwrap(), 8).unwrap();
    assert_eq!(serde_json::to_value(restored.snapshot()).unwrap(), saved);
    assert_eq!(restored.totals(), &BTreeMap::from([("a".to_owned(), 4), ("b".to_owned(), 9)]));
    assert_eq!(restored.cohort_members("a", &id), Some(1));
    assert_eq!(restored.cohorts_in("b").collect::<Vec<_>>(), [(&id, &definition, 1)]);
    assert_eq!(restored.background("b"), Some(6));
    assert_eq!(restored.unclassified("b"), Some(5));
    assert_eq!(restored.unit_for_person("person:materialized"), Some("b"));
    assert_eq!(restored.death_minute(OPENING), Some(8));
    let mut clock = GameClock::default();
    clock.advance_minutes(8).unwrap();
    let source_report = restored.inspect("a", clock).unwrap();
    let destination_report = restored.inspect("b", clock).unwrap();
    assert_eq!(source_report.population_total, Some(4));
    for report in [&source_report, &destination_report] {
        let movement = report.recent_changes.iter().find(|event| event.kind == "move").unwrap();
        assert_eq!((movement.unit_id, movement.destination, movement.members), (Some("a"), Some("b"), Some(1)));
    }
    let death = source_report.recent_changes.first().unwrap();
    assert_eq!((death.kind, death.unit_id, death.minute), ("death", Some("a"), 8));
    assert_eq!(serde_json::to_value(restored.snapshot()).unwrap(), saved);
    assert!(restored.known_dead(OPENING));
    restored.check_identities([
        (OPENING, false), ("person:materialized", true), ("person:arrival", true), ("person:child", true),
    ]).unwrap();
    assert!(restored.check_identities([(OPENING, true)]).is_err());
    let origins = [
        ("person:materialized", "a", 1873, None),
        ("person:arrival", "b", 1880, None),
        ("person:child", "b", 1900, Some(0)),
    ];
    restored.check_runtime_origins(origins).unwrap();
    let mut invalid_origins = origins;
    invalid_origins[0].1 = "b";
    assert!(restored.check_runtime_origins(invalid_origins).is_err());
    invalid_origins = origins;
    invalid_origins[0].2 = 1883;
    assert!(restored.check_runtime_origins(invalid_origins).is_err());
    invalid_origins = origins;
    invalid_origins[2].3 = Some(1);
    assert!(restored.check_runtime_origins(invalid_origins).is_err());
}

#[test]
fn native_population_migrates_flat_totals_and_known_deaths() {
    let totals = BTreeMap::from([("a".to_owned(), 6), ("b".to_owned(), 4)]);
    let mut migrated = opening().migrate_native(totals.clone(), [OPENING].into_iter()).unwrap();
    assert_eq!(migrated.totals(), &totals);
    assert!(migrated.known_dead(OPENING));
    assert_eq!(migrated.death_minute(OPENING), None);
    assert!(migrated.materialize_person(OPENING, "a", None, 5).is_err());
    assert!(opening().migrate_native(totals, ["person:unknown"].into_iter()).is_err());
    migrated.transfer_unmanaged("a", "b", 2, 0, 6).unwrap();

    let restored = opening().restore_native(migrated.snapshot(), 6).unwrap();
    assert_eq!(restored.background("a"), Some(4));
    assert_eq!(restored.background("b"), Some(6));
    assert!(restored.inspect("a", GameClock::default()).unwrap().archived_change_details_unknown);
    assert!(restored.known_dead(OPENING));
    assert!(restored.check_identities([]).is_err());
    restored.check_identities([(OPENING, false)]).unwrap();
}

#[test]
fn native_population_rejects_inconsistent_event_history() {
    let mut population = opening();
    population.transfer_unmanaged("a", "b", 2, 0, 10).unwrap();
    population.record_death(OPENING, 20).unwrap();
    assert!(population.record_anonymous_births("a", 1, 19).is_err());
    assert!(opening().restore_native(population.snapshot(), 19).is_err());
    assert!(population.clone().restore_native(population.snapshot(), 20).is_err());

    let saved = serde_json::to_value(population.snapshot()).unwrap();
    let mut unsupported = saved.clone();
    unsupported["version"] = 2.into();
    assert!(opening().restore_native(serde_json::from_value(unsupported).unwrap(), 20).is_err());
    let mut unordered = saved.clone();
    unordered["journal"].as_array_mut().unwrap().swap(0, 1);
    assert!(opening().restore_native(serde_json::from_value(unordered).unwrap(), 20).is_err());
    let mut overdrawn = saved;
    overdrawn["journal"][0]["change"]["members"] = 8.into();
    assert!(opening().restore_native(serde_json::from_value(overdrawn).unwrap(), 20).is_err());
}

#[test]
fn historical_estimate_keeps_its_source_range_after_resident_transfers() {
    let unit = "country_fra";
    let mut population = Population::initialize(BTreeMap::from([(unit.to_owned(), 40_700_000), ("b".to_owned(), 0)]));
    let estimate = population.opening_estimate(unit).unwrap().unwrap();
    assert_eq!((estimate.lower, estimate.value, estimate.upper), (38_653_141, 39_211_309, 39_769_476));
    assert_eq!(estimate.confidence_bp, 2000);
    assert_eq!(estimate.calibration_date, "1900-01-01");
    let table: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../data/alpha/historical_world_economy_1900/countries_compact.json"
    )).unwrap();
    assert_eq!(estimate.source_method, table["common_methods"]["population"].as_str().unwrap());
    assert_eq!(population.opening_estimate("b").unwrap(), None);
    population.transfer_unmanaged(unit, "b", 2, 0, 1).unwrap();
    assert_eq!(population.totals()[unit], 40_699_998);
    assert_eq!(population.opening_estimate(unit).unwrap(), Some(estimate));
}

#[test]
fn fixture_cohort_matures_and_keeps_its_identity_when_residence_changes() {
    use crate::formal_clock::MINUTES_PER_DAY;

    let mut population = opening();
    let id = CohortId::new("population-fixture", "1882").unwrap();
    let definition = CohortDefinition {
        provenance: CohortProvenance::Fixture,
        sex: None,
        birth_years: Some(CohortBirthYears { earliest: 1882, latest: 1882 }),
    };
    let unsupported = CohortDefinition { provenance: CohortProvenance::Observed, ..definition };
    assert!(population.alloc_cohort("a", id.clone(), unsupported, 3, 0).is_err());
    population.alloc_cohort("a", id.clone(), definition, 3, 0).unwrap();
    let mut clock = GameClock::default();
    assert_eq!(definition.age_bounds(clock), Some((17, 18)));

    clock.advance_minutes(364 * MINUTES_PER_DAY).unwrap();
    let minute = clock.snapshot().total_minutes;
    population.transfer_cohort("a", "b", &id, 3, minute).unwrap();
    let (target_id, target_definition, members) = population.cohorts_in("b").next().unwrap();
    assert_eq!((target_id, target_definition.age_bounds(clock), members), (&id, Some((18, 18)), 3));
    assert_eq!(population.cohort_members("a", &id), None);

    let restored = opening().restore_native(population.snapshot(), minute).unwrap();
    assert_eq!(restored.cohort_members("b", &id), Some(3));
    assert_eq!(restored.totals(), population.totals());
}

#[test]
fn rural_market_population_audit_counts_only_settled_crossings() {
    use crate::formal_clock::MINUTES_PER_DAY as DAY;
    let mut pop = opening();
    pop.record_anonymous_births("a", 2, 1).unwrap();
    pop.record_anonymous_deaths("b", 1, 2).unwrap();
    pop.transfer_unmanaged("a", "b", 3, 0, DAY).unwrap();
    pop.move_person(OPENING, "b", DAY + 1).unwrap();
    let first = pop.settled_migration(DAY, |p| p == "a");
    let second = pop.settled_migration(2 * DAY, |p| p == "a");
    assert_eq!((first.incoming, first.outgoing, first.net()), (0, 3, -3));
    assert_eq!(second.net(), -1);
    assert_eq!(pop.settled_migration(DAY, |p| p == "b").net(), 3);
    assert_eq!(pop.settled_migration(DAY, |_| true), RegionalMigration::default());
}

#[test]
fn p495c_habits_change_market_baskets() {
    for label in ["Muhammadans", "Магометане", "Mahometanos"] {
        assert_eq!(social::habit(label), social::habit("Muslim"), "{label}");
    }
    assert_eq!(social::habit("Hindus"), social::habit("Hindu"));
    for label in ["Unknown", "Non-Muslim", "New Hindu Vedantists"] {
        assert_eq!(social::habit(label), [1.; 5], "{label}");
    }

    let pop = Population::initialize(["empire_of_japan", "kingdom_of_italy",
        "khedivate_of_egypt", "united_states_1900"].map(|id| (id.to_string(), 10000)).into());
    let basket = |id| pop.market_household_inputs(id, 10000, GameClock::default(),0, |_| 0,
        |_| Some(households::HouseholdCommodity { unit:"kg", mass_kg:1, daily_units_per_person:0. })).1;
    let [jp,it,eg,us] = ["empire_of_japan", "kingdom_of_italy", "khedivate_of_egypt", "united_states_1900"].map(basket);
    let q = |rows: &[households::HouseholdNeed<&str>], id: &str| rows.iter().find(|r| r.id == id).unwrap().quantity;
    assert!(q(&jp,"tea") > q(&it,"tea"));
    assert!(q(&it,"coffee") > q(&jp,"coffee"));
    for good in ["fine_wine_spirits","meat"] { assert!(q(&eg,good) < q(&us,good)); }
    assert!(q(&eg,"sugar") > q(&jp,"sugar"));
}

fn test_commodity(id: &str) -> Option<households::HouseholdCommodity<'static>> {
    // Unequal packages expose accidental substitution by raw catalogue units.
    let mass_kg = match id {
        "bread" | "tea" | "cotton_cloth" => 2,
        "rice" | "coffee" | "wool_cloth" => 5,
        "tobacco" | "fine_wine_spirits" | "meat" | "soap" => 1,
        _ => return None,
    };
    Some(households::HouseholdCommodity { unit: "pack", mass_kg, daily_units_per_person: 0.0 })
}

fn quantity(rows: &[households::HouseholdNeed], id: &str) -> f64 {
    rows.iter().find(|row| row.id == id).unwrap().quantity
}

#[test]
fn single_resident_changes_are_exact_through_needs_and_replay() {
    for initial in [0, 1, 9_999, 999_999, 16_777_216, MAX_POPULATION - 1] {
        let seed = || Population::initialize(BTreeMap::from([("a".into(), initial), ("b".into(), 0)]));
        let mut pop = seed();
        let check = |pop: &Population, a: u64, b: u64| {
            assert_eq!(pop.global_total(), a + b);
            for (unit, expected) in [("a", a), ("b", b)] {
                let scope = Some(unit);
                assert_eq!(pop.population_total(unit), Some(expected));
                assert_eq!(pop.unclassified(unit), Some(expected));
                assert_eq!(pop.social_distribution(scope).unwrap().population_total, expected);
                let basket = pop.household_needs_with_preferences(
                    scope, GameClock::default(), &needs::ConsumptionPreferences::default(), test_commodity,
                ).unwrap();
                assert_eq!((basket.residents, basket.unclassified_residents), (expected, expected));
                for row in basket.needs.iter().filter(|row| row.commodity_id.is_some()) {
                    assert_eq!(row.eligible_people, expected);
                }
                if expected > 0 {
                    assert_eq!(quantity(&basket.needs, "tea"), quantity(&basket.unclassified_needs, "tea"));
                }
            }
        };
        check(&pop, initial, 0);
        pop.record_anonymous_births("a", 1, 1).unwrap();
        check(&pop, initial + 1, 0);
        pop.transfer_unmanaged("a", "b", 1, 0, 2).unwrap();
        check(&pop, initial, 1);
        let saved = serde_json::to_vec(&pop.snapshot()).unwrap();
        let mut restored = seed().restore_native(serde_json::from_slice(&saved).unwrap(), 2).unwrap();
        check(&restored, initial, 1);
        restored.record_anonymous_deaths("b", 1, 3).unwrap();
        check(&restored, initial, 0);
    }
}

fn community_basket(preferences: &needs::ConsumptionPreferences, abstaining: u64) -> households::HouseholdNeeds {
    let pop = Population::initialize(BTreeMap::from([("pool".into(), 11)]));
    let mut social = pop.social_distribution(None).unwrap();
    for (key, classification, rows) in [
        ("culture", "affiliation", vec![("A", 6), ("B", 3)]),
        ("religion", "faith", vec![("R", abstaining)]),
        ("class", "opening_household_class_scenario_v44",
            vec![("Manual and service households", 6), ("Salaried and professional households", 4)]),
    ] {
        let dim = social.dimensions.get_mut(key).unwrap();
        dim.assigned_residents = rows.iter().map(|(_, count)| count).sum();
        dim.unknown_residents = 11 - dim.assigned_residents;
        dim.by_classification.insert(classification, rows.into_iter().collect());
    }
    let structure = pop.structure(None, GameClock::default()).unwrap();
    let basket = pop.household_needs_for(None, &structure, Some(&social), test_commodity);
    preferences.adjust(basket, &social, test_commodity)
}

#[test]
fn community_preferences_preserve_neutral_baskets_and_count_unknowns_once() {
    let base = community_basket(&needs::ConsumptionPreferences::default(), 4);
    let neutral = serde_json::from_str(r#"{"culture":{"A":{"tea":10000}},"religion":{"other":{"meat":0}}}"#).unwrap();
    assert_eq!(serde_json::to_value(&base).unwrap(), serde_json::to_value(community_basket(&neutral, 4)).unwrap());

    let rules = serde_json::from_str(r#"{
        "culture":{"A":{"meat":20000},"B":{"meat":5000}},
        "religion":{"R":{"meat":0,"tobacco":0,"fine_wine_spirits":0}},
        "class":{"Manual and service households":{"tobacco":0}}
    }"#).unwrap();
    let weighted = community_basket(&rules, 4);
    let repeat = community_basket(&rules, 4);
    assert_eq!(serde_json::to_value(&weighted).unwrap(), serde_json::to_value(repeat).unwrap());
    assert_eq!(weighted.by_class.iter().map(|c| c.residents).collect::<Vec<_>>(), [6, 4]);
    assert_eq!(weighted.unclassified_residents, 1);
    let ratio = |id| quantity(&weighted.needs, id) / quantity(&base.needs, id);
    assert!((ratio("meat") - (6. * 2. + 3. * 0.5 + 2.) / 11. * 7. / 11.).abs() < 1e-14);
    assert!((ratio("fine_wine_spirits") - 7. / 11.).abs() < 1e-14);
    assert_eq!(quantity(&weighted.by_class[0].needs, "tobacco"), 0.);
    assert!(quantity(&weighted.by_class[1].needs, "tobacco") > 0.);
    assert_eq!(ratio("soap"), 1.);
    assert_eq!(ratio("domestic_water"), 1.);
    for (index, row) in weighted.needs.iter().enumerate() {
        assert_eq!(row.quantity, weighted.by_class.iter().map(|c| c.needs[index].quantity).sum::<f64>()
            + weighted.unclassified_needs[index].quantity);
        assert_eq!(row.eligible_people, base.needs[index].eligible_people);
    }
    let one = community_basket(&rules, 10);
    let none = community_basket(&rules, 11);
    for id in ["meat", "tobacco", "fine_wine_spirits"] {
        assert!((quantity(&one.needs, id) * 7. - quantity(&weighted.needs, id)).abs() < 1e-14);
        assert_eq!(quantity(&none.needs, id), 0.);
    }
}

#[test]
fn preferences_redistribute_staple_energy_and_comparable_mass_per_class() {
    let base = community_basket(&needs::ConsumptionPreferences::default(), 11);
    let rules = serde_json::from_str(r#"{
        "culture":{"A":{"tea":20000,"wool_cloth":5000}},
        "religion":{"R":{"bread":0}}
    }"#).unwrap();
    let weighted = community_basket(&rules, 11);
    fn rows(basket: &households::HouseholdNeeds) -> impl Iterator<Item = &Vec<households::HouseholdNeed>> {
        basket.by_class.iter().map(|c| &c.needs).chain([&basket.unclassified_needs, &basket.needs])
    }
    for (before, after) in rows(&base).zip(rows(&weighted)) {
        assert_eq!(quantity(after, "bread"), 0.);
        assert!(quantity(after, "rice") > quantity(before, "rice"));
        assert!(quantity(after, "tea") > quantity(before, "tea"));
        assert!(quantity(after, "coffee") < quantity(before, "coffee"));
        assert!(quantity(after, "cotton_cloth") > quantity(before, "cotton_cloth"));
        for (a, b, first, second) in [
            ("bread", "rice", 2. * 2570., 5. * 3560.),
            ("tea", "coffee", 2., 5.),
            ("cotton_cloth", "wool_cloth", 2., 5.),
        ] {
            let budget = |items: &[households::HouseholdNeed]| quantity(items, a) * first + quantity(items, b) * second;
            assert!((budget(after) / budget(before) - 1.).abs() < 1e-14);
        }
    }
}

#[test]
fn one_permitted_resident_survives_a_near_total_taboo() {
    let rules: needs::ConsumptionPreferences = serde_json::from_str(
        r#"{"religion":{"R":{"tobacco":0}}}"#,
    ).unwrap();
    let pop = Population::initialize(BTreeMap::from([("pool".into(), MAX_POPULATION)]));
    let mut social = pop.social_distribution(None).unwrap();
    let structure = pop.structure(None, GameClock::default()).unwrap();
    for remaining in [0, 1, 2, 1, 0] {
        let dim = social.dimensions.get_mut("religion").unwrap();
        dim.unknown_residents = remaining;
        dim.assigned_residents = MAX_POPULATION - remaining;
        dim.by_classification.insert("faith", BTreeMap::from([("R", dim.assigned_residents)]));
        let base = pop.household_needs_for(None, &structure, Some(&social), test_commodity);
        let per_person = quantity(&base.needs, "tobacco") / MAX_POPULATION as f64;
        let adjusted = rules.adjust(base, &social, test_commodity);
        assert_eq!(adjusted.residents, MAX_POPULATION);
        assert_eq!(adjusted.unclassified_residents, MAX_POPULATION);
        let implied_people = quantity(&adjusted.needs, "tobacco") / per_person;
        assert!((implied_people - remaining as f64).abs() < 1e-14);
    }
}

#[test]
fn no_substitute_can_reinstate_a_prohibited_good() {
    let rules = serde_json::from_str(r#"{"religion":{"R":{"tea":0,"coffee":0}}}"#).unwrap();
    let basket = community_basket(&rules, 11);
    for row in basket.needs.iter().chain(&basket.unclassified_needs)
        .chain(basket.by_class.iter().flat_map(|class| &class.needs))
    {
        assert!(row.quantity.is_finite() && row.quantity >= 0.0);
        if matches!(row.id, "tea" | "coffee") { assert_eq!(row.quantity, 0.0); }
    }
}
