use super::*;
use super::organization_registration::OrganizationRole;
use crate::formal_clock::MINUTES_PER_DAY;
use serde_json::{json, Value};
use wwo_character_core::{Education, Family, Temperament, Youth};

fn restore_slot(bootstrap: &WorldBootstrap, saved: Value) -> InitialWorld {
    bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap()
}

fn character_file(saved: &Value) -> Value {
    serde_json::from_str(saved["character"].as_str().unwrap()).unwrap()
}

fn health(world: &InitialWorld, person: &str) -> u16 {
    world.character.system.records().find(|record| record.identity.id == person).unwrap().health.current
}

fn advance_days(world: &mut InitialWorld, days: i64) {
    world.advance_migrated_domains(days * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
}

fn terminal_illness(saved: &mut Value, person: &str, until_day: u32) {
    let mut state = character_file(saved);
    let patient = &mut state["people"][person]["health"];
    patient["current"] = 1.into();
    patient["disease"] = json!({"label":"回归测试的终末疾病","severity":1000,"until_day":until_day});
    saved["character"] = serde_json::to_string(&state).unwrap().into();
}

fn isolate_terminal_mortality(saved: &mut Value) {
    let mut state = character_file(saved);
    // Keep the terminal-age rule certain while removing unrelated random deaths
    // from the population-delta and calendar fixtures. Illness/starvation remain.
    state["rules"]["basis"] = "GENERATED_SIMULATION_ASSUMPTION: terminal-age regression fixture".into();
    state["rules"]["mortality"] = json!([
        {"from_age_years":0,"daily_risk_per_million":0},
        {"from_age_years":125,"daily_risk_per_million":1000000},
    ]);
    saved["character"] = serde_json::to_string(&state).unwrap().into();
}

#[test]
fn terminal_age_npc_dies_and_population_records_the_notice_once() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let elder = "person:lifecycle_terminal_elder";
    world.materialize_resident(elder, "高龄居民".into(), "place:paris", 1775, None).unwrap();
    let mut saved = world.snapshot();
    isolate_terminal_mortality(&mut saved);
    let mut world = restore_slot(&bootstrap, saved);
    assert!(world.character.system.player_development(elder).is_none());
    assert_eq!(world.person_profile(elder).unwrap().age_years, 125);
    let before = world.population.population_total("country_fra").unwrap();

    advance_days(&mut world, 1);

    assert!(world.population.known_dead(elder));
    assert_eq!(world.population.death_minute(elder), Some(MINUTES_PER_DAY));
    assert_eq!(world.population.population_total("country_fra"), Some(before - 1));
    assert_eq!(world.person_profile(elder).unwrap().health_status, "已去世");
    assert_eq!(world.character.system.death(elder).unwrap().day, 1);
    assert!(!world.eligible_for_civil_work(elder));
    let saved = world.snapshot();
    let mut resumed = restore_slot(&bootstrap, saved.clone());
    assert_eq!(resumed.snapshot(), saved);
    advance_days(&mut resumed, 1);
    assert_eq!(resumed.population.death_minute(elder), Some(MINUTES_PER_DAY));
    assert_eq!(resumed.person_profile(elder).unwrap().age_years, 125);
}

#[test]
fn starving_npc_can_recover_physical_employment_after_food_returns() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let patient = "person:lifecycle_refed_resident";
    // This resident has no cash, stock, household food donor or local work contract.
    world.materialize_resident(patient, "待恢复居民".into(), "place:paris", 1870, None).unwrap();
    let mut saved = world.snapshot();
    let mut state = character_file(&saved);
    state["people"][patient]["health"]["current"] = 270.into();
    saved["character"] = serde_json::to_string(&state).unwrap().into();
    let mut world = restore_slot(&bootstrap, saved);
    assert!(world.eligible_for_civil_work(patient));
    assert!(!world.work.has_contract(patient));
    advance_days(&mut world, 3);
    assert!(!world.work.has_contract(patient));
    let unfed = world.person_livelihood(patient).unwrap();
    assert_eq!(unfed.budget.unwrap().cash, 0);
    assert_eq!(unfed.last_day.unwrap().food_received_milli, 0);
    assert_eq!(unfed.last_day.unwrap().consecutive_shortfall_days, 3);
    let low = health(&world, patient);
    assert!(low < 250);
    assert!(!world.eligible_for_civil_work(patient));

    // The player pays for four real meals. Household sharing supplies the NPC
    // for two days without depending on the lost ability to earn wages.
    let donor = world.player.clone();
    let price = world.macro_economy().markets()["country_fra"].commodities["potatoes"].price_centimes;
    world.buy_local_stock("market:legacy_aggregate:country_fra", "potatoes", 4, price,
        "lifecycle_shared_meals").unwrap();
    world.invite_to_household(&donor, patient).unwrap();
    world.accept_household(patient, &donor).unwrap();
    advance_days(&mut world, 2);

    let fed = world.person_livelihood(patient).unwrap();
    assert_eq!(fed.last_day.unwrap().food_received_milli, 1);
    assert_eq!(fed.last_day.unwrap().food_shortfall, None);
    assert_eq!(fed.last_food_intake.unwrap().portions[0].donor.as_deref(), Some(donor.as_str()));
    assert!(health(&world, patient) > low);
    assert!(world.eligible_for_civil_work(patient));
    let saved = world.snapshot();
    let resumed = restore_slot(&bootstrap, saved.clone());
    assert!(resumed.eligible_for_civil_work(patient));
    assert_eq!(resumed.snapshot(), saved);
}

#[test]
fn timed_actions_count_actual_occupied_time_before_rest_and_after_restore() {
    use super::character_actions::{ActionOutcome, CharacterAction, CharacterTrait};

    let bootstrap = WorldBootstrap::load().unwrap();
    let mut opening = bootstrap.create("country_fra").unwrap();
    let actor = opening.player.clone();
    let price = opening.macro_economy().markets()["country_fra"].commodities["potatoes"].price_centimes;
    opening.buy_local_stock("market:legacy_aggregate:country_fra", "potatoes", 6, price,
        "lifecycle_action_meals").unwrap();
    let mut saved = opening.snapshot();
    let mut state = character_file(&saved);
    state["people"][&actor]["health"]["current"] = 500.into();
    saved["character"] = serde_json::to_string(&state).unwrap().into();
    isolate_terminal_mortality(&mut saved);

    for cancel in [true, false] {
        let mut world = restore_slot(&bootstrap, saved.clone());
        world.advance_migrated_domains(12 * MINUTES_PER_HOUR, &BTreeMap::new()).unwrap();
        let id = world.start_character_action(&actor,
            CharacterAction::Train { trait_id: CharacterTrait::FinancialBroker }).unwrap();
        assert!(!world.can_schedule_personal_activity(PersonalActivity::Rest));
        world.advance_migrated_domains(12 * MINUTES_PER_HOUR, &BTreeMap::new()).unwrap();
        assert_eq!(health(&world, &actor), 503, "half a day remained free before training began");
        advance_days(&mut world, 1);
        assert_eq!(health(&world, &actor), 503, "a fully occupied day is not a rest day");

        if cancel {
            world.advance_migrated_domains(12 * MINUTES_PER_HOUR, &BTreeMap::new()).unwrap();
            world.cancel_character_action(&actor, id).unwrap();
            assert_eq!(world.character_action(id).unwrap().outcome, ActionOutcome::Cancelled);
        } else {
            let remaining = world.character_action(id).unwrap().end_minute - world.clock().snapshot().total_minutes;
            world.advance_migrated_domains(remaining, &BTreeMap::new()).unwrap();
            assert!(matches!(world.character_action(id).unwrap().outcome,
                ActionOutcome::Succeeded | ActionOutcome::Failed));
        }
        assert_eq!(world.clock().current_date().hour, 12);
        assert_eq!(health(&world, &actor), 503);
        assert!(world.can_schedule_personal_activity(PersonalActivity::Rest));
        world.schedule_personal_activity(PersonalActivity::Rest).unwrap();
        let saved = world.snapshot();
        let mut resumed = restore_slot(&bootstrap, saved.clone());
        assert_eq!(resumed.snapshot(), saved);
        resumed.advance_migrated_domains(12 * MINUTES_PER_HOUR, &BTreeMap::new()).unwrap();
        assert_eq!(health(&resumed, &actor), 506,
            "booking rest after noon does not erase the completed or cancelled morning action");
    }
}

#[test]
fn no_language_prologue_can_book_rest_and_resume_the_booking() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create_with_prologue("argentina_1900", Prologue {
        age: 20, family: Family::Ordinary, education: Education::HomeWork,
        youth: Youth::Labor, temperament: Temperament::Practice,
    }).unwrap();
    assert_eq!(world.opening_language(), None);
    assert!(!world.can_schedule_personal_activity(PersonalActivity::Lesson));
    assert!(!world.can_schedule_personal_activity(PersonalActivity::ReadNotice));
    assert!(world.can_schedule_personal_activity(PersonalActivity::Rest));
    world.schedule_personal_activity(PersonalActivity::Rest).unwrap();
    let saved = world.snapshot();
    let mut resumed = restore_slot(&bootstrap, saved.clone());
    assert_eq!(resumed.snapshot(), saved);
    assert_eq!(resumed.scheduled_activity(), Some(PersonalActivity::Rest));
    advance_days(&mut resumed, 1);
    assert_eq!(resumed.scheduled_activity(), None);
    assert!(resumed.player_alive());
}

#[test]
fn inherited_unknown_literacy_denies_all_reading_gates_but_allows_rest() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create("country_fra").unwrap();
    let predecessor = world.player.clone();
    let heir = world.will_deputy().unwrap().to_owned();
    let mut saved = world.snapshot();
    terminal_illness(&mut saved, &predecessor, 10);
    let mut world = restore_slot(&bootstrap, saved);
    advance_days(&mut world, 1);
    assert_eq!(world.player, heir);
    assert!(world.character.system.player_development(&heir).is_none());
    assert!(!world.can_read_opening_language());
    for language in [Language::French, Language::English, Language::German,
        Language::Russian, Language::WrittenChinese, Language::Japanese] {
        assert!(!world.can_read_language(language));
    }
    for polity in ["country_fra", "british_isles_1900", "empire_of_japan", "unknown_polity"] {
        assert!(!world.can_read_polity_record(polity));
    }
    for place in ["place:paris", "place:tokyo", "place:unknown"] {
        assert!(!world.can_read_place_record(place));
    }
    assert!(world.can_schedule_personal_activity(PersonalActivity::Rest));
    world.schedule_personal_activity(PersonalActivity::Rest).unwrap();
    let saved = world.snapshot();
    let resumed = restore_slot(&bootstrap, saved.clone());
    assert_eq!(resumed.player, heir);
    assert!(!resumed.can_read_opening_language());
    assert_eq!(resumed.scheduled_activity(), Some(PersonalActivity::Rest));
    assert_eq!(resumed.snapshot(), saved);
}

#[test]
fn inherited_common_literacy_preserves_only_the_recorded_language() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create("country_fra").unwrap();
    let predecessor = world.player.clone();
    let heir = world.will_deputy().unwrap().to_owned();
    let mut saved = world.snapshot();
    let mut state = character_file(&saved);
    assert!(state["people"][&heir].get("player").is_none());
    state["people"][&heir]["literacy"] = json!({
        "language":"French", "reading":{"French":1000}, "sources":[],
    });
    saved["character"] = serde_json::to_string(&state).unwrap().into();
    terminal_illness(&mut saved, &predecessor, 10);
    let mut world = restore_slot(&bootstrap, saved);
    advance_days(&mut world, 1);
    assert_eq!(world.player, heir);
    assert!(world.character.system.player_development(&heir).is_none());
    assert_eq!(world.opening_language(), Some(Language::French));
    assert!(world.can_read_opening_language());
    assert!(world.can_read_language(Language::French));
    assert!(!world.can_read_language(Language::English));
    assert!(world.can_read_polity_record("country_fra"));
    assert!(!world.can_read_polity_record("empire_of_japan"));
    assert!(world.can_read_place_record("place:paris"));
    assert!(!world.can_read_place_record("place:tokyo"));
    let saved = world.snapshot();
    let resumed = restore_slot(&bootstrap, saved.clone());
    assert!(resumed.can_read_language(Language::French));
    assert!(!resumed.can_read_language(Language::English));
    assert_eq!(resumed.snapshot(), saved);
}

#[test]
fn legacy_unrestricted_header_migrates_without_granting_runtime_literacy() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create("country_fra").unwrap();
    assert!(world.character.system.player_development(&world.player).is_none());
    let mut legacy = world.snapshot();
    let mut state = character_file(&legacy);
    state["schema"] = "formal_character_state_v1".into();
    for record in state["people"].as_object_mut().unwrap().values_mut() {
        record.as_object_mut().unwrap().remove("literacy");
    }
    legacy["character"] = serde_json::to_string(&state).unwrap().into();
    // The old writer emitted true for a missing PlayerDevelopment. Accept that
    // historical header only as migration input, without preserving its access.
    let restored = bootstrap.restore_native_with_access(
        serde_json::from_value(legacy).unwrap(), Some(true),
    ).unwrap();
    assert!(!restored.can_read_opening_language());
    assert!(!restored.can_read_language(Language::French));
    assert!(!restored.can_read_polity_record("country_fra"));
    assert!(!restored.can_read_place_record("place:paris"));
    let current = restored.snapshot();
    assert_eq!(character_file(&current)["schema"], "formal_character_state_v2");
    assert!(bootstrap.restore_native_with_access(
        serde_json::from_value(current.clone()).unwrap(), Some(true),
    ).is_err());
    let resumed = bootstrap.restore_native_with_access(
        serde_json::from_value(current.clone()).unwrap(), Some(false),
    ).unwrap();
    assert_eq!(resumed.snapshot(), current);
    assert!(!resumed.can_read_opening_language());
}

#[test]
fn inherited_1883_resident_uses_calendar_age_for_membership_and_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create("country_fra").unwrap();
    let mut saved = world.snapshot();
    isolate_terminal_mortality(&mut saved);
    let mut world = restore_slot(&bootstrap, saved);
    // Keep the controller fed while reaching the concrete date from the report.
    let market = "market:legacy_aggregate:country_fra";
    let price = world.macro_economy().markets()["country_fra"].commodities["potatoes"].price_centimes;
    world.buy_local_stock(market, "potatoes", 370, price, "calendar_regression_food").unwrap();
    advance_days(&mut world, 360);
    let date = world.clock.current_date();
    assert_eq!((date.year, date.month, date.day), (1900, 12, 27));
    let heir = "person:lifecycle_1883_heir";
    world.materialize_resident(heir, "一八八三年出生的继承人".into(), "place:paris", 1883, None).unwrap();
    let predecessor = world.player.clone();
    let mut saved = world.snapshot();
    // The fixture makes the new resident a known faction contact. Handoff itself
    // still follows the normal illness, DeathNotice and succession settlement.
    saved["regime"]["succession"]["circle"].as_array_mut().unwrap().push(heir.into());
    saved["regime"]["succession"]["designated"] = heir.into();
    terminal_illness(&mut saved, &predecessor, 370);
    let mut world = restore_slot(&bootstrap, saved);
    advance_days(&mut world, 1);
    let date = world.clock.current_date();
    assert_eq!((date.year, date.month, date.day), (1900, 12, 28));
    assert_eq!(world.player, heir);
    assert_eq!(world.person_profile(heir).unwrap().age_years, 17);
    assert_eq!(world.character().age_years, 17);
    let association = "organization:civic_fr_cgt";
    assert!(!world.can_join_local_association(association));
    assert!(world.join_local_association(association).is_err());
    let saved = world.snapshot();
    let mut resumed = restore_slot(&bootstrap, saved.clone());
    assert_eq!(resumed.snapshot(), saved);
    assert_eq!(resumed.person_profile(heir).unwrap().age_years, 17);

    advance_days(&mut resumed, 4);
    let date = resumed.clock.current_date();
    assert_eq!((date.year, date.month, date.day), (1901, 1, 1));
    assert_eq!(resumed.person_profile(heir).unwrap().age_years, 18);
    assert!(resumed.can_join_local_association(association));
    resumed.join_local_association(association).unwrap();
    let saved = resumed.snapshot();
    let adult = restore_slot(&bootstrap, saved.clone());
    assert_eq!(adult.snapshot(), saved);
    assert_eq!(adult.person_profile(heir).unwrap().age_years, 18);
    assert_eq!(adult.player_organization_role(association), Some(OrganizationRole::Member));
}

#[test]
fn profile_and_age_queries_read_only_the_typed_person_record() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let person = "person:formal_generated_country_fra_0002";
    let unrelated = world.identities.keys().find(|id| {
        world.market_unit_for_person(id).is_some_and(|unit| unit != "country_fra")
    }).expect("opening contains a named resident outside the queried French market").clone();
    let expected = world.person_profile(person).unwrap();
    let before = world.character.system.clone();
    assert!(world.character.system.identity(&unrelated).is_ok());
    // Deliberately disturb only ancillary host metadata. A read-only query for
    // this resident must not rebuild and revalidate every other saved identity.
    // The complete host roster is restored before exercising the save boundary.
    let identity = world.identities.remove(&unrelated).unwrap();
    let profile = world.person_profile(person).unwrap();
    assert_eq!(profile, expected);
    assert_eq!(world.person_age_years(person).unwrap(), 30);
    let availability = world.resident_age_availability(Some("country_fra"), 18, 60).unwrap();
    assert!(availability.named_in_age_range > 0);
    assert_eq!(world.character.system, before);
    world.identities.insert(unrelated, identity);
    let saved = world.snapshot();
    let resumed = restore_slot(&bootstrap, saved.clone());
    assert_eq!(resumed.person_profile(person).unwrap(), expected);
    assert_eq!(resumed.snapshot(), saved);
}
