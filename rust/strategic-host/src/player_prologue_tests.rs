use super::*;
use crate::formal_save::{native_slot_summary, read_native_slot, write_native_slot};
use wwo_character_core::{Education, Family, Temperament, Youth};

fn prologue() -> Prologue {
    Prologue {
        age: 18,
        family: Family::Poor,
        education: Education::HomeWork,
        youth: Youth::Apprentice,
        temperament: Temperament::Practice,
    }
}

// Failure-only context: keep the production opening and its acceptance assertions unchanged.
fn opening_failure_context(bootstrap: &WorldBootstrap, source: &str, site: &str, opening: Prologue,
    health: Option<wwo_character_core::OpeningHealth>) -> String {
    let mut world = match bootstrap.base_opening_version_at(source, Some(site), Some(opening), health,
        Some(bootstrap.historical_population.version())) {
        Ok(world) => world,
        Err(error) => return format!("base_opening: {error}"),
    };
    let context = format!("player={}; home={}; pool={:?}; can_reside={}; node_kind={:?}; routing_node={:?}",
        world.player, world.player_home(), world.residence_unit_at(site), world.can_reside_at(site),
        world.transport.network().node(site).map(|node| node.kind), world.transport.network().routing_node(site));
    if let Err(error) = world.initialize_organization_members() { return format!("{context}; organization_members: {error}"); }
    if let Err(error) = world.initialize_historical_offices() { return format!("{context}; historical_offices: {error}"); }
    if let Err(error) = world.initialize_governance() { return format!("{context}; governance: {error}"); }
    if let Err(error) = world.settle_will_succession() { return format!("{context}; will_succession: {error}"); }
    if let Err(error) = world.plan_household_orders() { return format!("{context}; household_orders: {error}"); }
    if let Err(error) = world.settle_organization_employment() { return format!("{context}; employment: {error}"); }
    context
}

fn person_state(world: &InitialWorld) -> Value {
    let state: Value = serde_json::from_str(&world.character.save_state().unwrap()).unwrap();
    state["people"][&world.player].clone()
}

fn advance(world: &mut InitialWorld, days: i64) {
    world
        .advance_migrated_domains(days * MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
}

#[test]
fn dated_birthplaces_register_residents_without_opening_reference_nodes() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let opening = Prologue { age: 20, ..prologue() };
    for (source, site) in [("country_fra", "place:abbeville"), ("argentina_1900", "place:cordoba")] {
        assert!(bootstrap.opening_sites(source).iter().any(|s| s.id == site && s.unavailable.is_none()));
        let mut world = bootstrap.create_at_with_prologue(source, site, opening, None).unwrap();
        assert_eq!(world.transport.network().node(site).unwrap().kind, crate::transport::NodeKind::Identity);
        assert!(world.can_reside_at(site));
        assert_eq!(world.person_home(&world.player), Some(site));
        assert_eq!(world.population.unit_for_person(&world.player), world.residence_unit_at(site));
        let deputy = world.will_deputy().unwrap().to_owned();
        let home = world.person_home(&deputy).unwrap().to_owned();
        let pool = world.population.unit_for_person(&deputy).unwrap().to_owned();
        assert!(world.can_reside_at(&home));
        assert_eq!(world.residence_unit_at(&home), Some(pool.as_str()));
        assert!(!world.named_people().any(|id| id.starts_with("person:will_deputy_")));
        let count = world.named_people().count();
        world.prepare_will_circle().unwrap();
        assert_eq!(world.named_people().count(), count);
        for invalid in [format!("area:{source}"), "map_reference:barbizon".into(), "place:unknown_residence".into()] {
            assert!(!world.can_reside_at(&invalid));
            assert!(world.materialize_resident("person:invalid_residence", "Invalid".into(), &invalid, 1870, None).is_err());
        }
        let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.will_deputy(), Some(deputy.as_str()));
        assert_eq!(restored.person_home(&deputy), Some(home.as_str()));
        assert_eq!(restored.population.unit_for_person(&deputy), Some(pool.as_str()));
        assert!(world.snapshot() == restored.snapshot());
    }
}

#[test]
fn player_prologue_selected_birthplace_survives_native_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let source = "country_fra";
    let mut sites = bootstrap
        .opening_sites(source)
        .iter()
        .filter(|row| row.unavailable.is_none());
    let paris = sites
        .find(|row| row.id == "place:paris")
        .expect("Paris remains available");
    let alternate = bootstrap
        .opening_sites(source)
        .iter()
        .find(|row| row.unavailable.is_none() && row.id != paris.id)
        .expect("another French birthplace");
    let opening = Prologue {
        age: 20,
        ..prologue()
    };
    let health = Some(wwo_character_core::OpeningHealth::OldInjury);
    let mut population_totals = None;
    for site in [paris, alternate] {
        let world = bootstrap
            .create_at_with_prologue(source, &site.id, opening, health)
            .unwrap_or_else(|error| panic!("source={source}, birthplace={}: {error}; {}", site.id, opening_failure_context(&bootstrap, source, &site.id, opening, health)));
        assert_eq!(world.player().place_id, site.id);
        assert_eq!(world.player_current_place(), Some(site.id.as_str()));
        assert_eq!(world.player_home(), site.id);
        assert_eq!(
            world.population.unit_for_person(&world.player),
            world.residence_unit_at(&site.id)
        );
        assert_eq!(world.clock(), GameClock::default());
        assert_eq!(world.player_birth_year(), 1880);
        assert_eq!(world.balance().unwrap().cash, 500);
        assert!(
            world
                .character
                .development
                .as_ref()
                .unwrap()
                .opening_injury()
                > 0
        );
        if let Some(totals) = population_totals.replace(world.population.totals().clone()) {
            assert_eq!(&totals, world.population.totals());
        }
        let restored = bootstrap
            .restore_native(serde_json::from_value(world.snapshot()).unwrap())
            .unwrap();
        assert_eq!(restored.player_current_place(), Some(site.id.as_str()));
        assert_eq!(restored.player_home(), site.id);
        assert_eq!(restored.snapshot(), world.snapshot());
    }
    assert!(
        bootstrap
            .create_at_with_prologue("empire_of_japan", &alternate.id, opening, None)
            .is_err()
    );
    assert!(
        bootstrap
            .create_at_with_prologue(source, &paris.id, prologue(), None)
            .is_err()
    );
}

#[test]
fn every_opening_has_a_local_course_but_an_illiterate_commoner_must_learn() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let (source, site) = bootstrap
        .sources()
        .polities()
        .keys()
        .filter(|source| !OPENINGS.iter().any(|(old, _)| source.as_str() == *old))
        .find_map(|source| {
            Some((
                source,
                bootstrap
                    .opening_sites(source)
                    .iter()
                    .find(|row| row.unavailable.is_none())?,
            ))
        })
        .expect("a non-specialized opening");
    let reading = Prologue {
        age: 20,
        education: Education::ReadingLessons,
        ..prologue()
    };
    assert!(bootstrap.sources().polities().keys().all(|id| bootstrap.opening_language(id).is_some()));
    assert!(bootstrap.opening_language(source).is_some());
    assert_eq!(bootstrap.opening_language("kingdom_of_spain"), Some(wwo_character_core::Language::Spanish));
    assert!(bootstrap.opening_language_options("emirate_of_afghanistan").any(|l| l == wwo_character_core::Language::Pashto));
    let reader = bootstrap.create_at_with_prologue(source, &site.id, reading, None).unwrap();
    assert!(reader.can_read_polity_record("empire_of_japan"));
    assert!(reader.can_read_language(bootstrap.opening_language(source).unwrap()));
    let opening = Prologue {
        education: Education::HomeWork,
        ..reading
    };
    let world = bootstrap
        .create_at_with_prologue(source, &site.id, opening, None)
        .unwrap_or_else(|error| panic!("source={source}, birthplace={}: {error}; {}", site.id, opening_failure_context(&bootstrap, source, &site.id, opening, None)));
    assert_eq!(world.player().place_id, site.id);
    assert_eq!(world.player_birth_year(), 1880);
    assert!(!world.can_read_opening_language());
    assert!(!world.can_read_translated_records());
    assert!(world.can_schedule_personal_activity(PersonalActivity::Lesson));
    let restored = bootstrap
        .restore_native(serde_json::from_value(world.snapshot()).unwrap())
        .unwrap();
    assert_eq!(restored.snapshot(), world.snapshot());
}

#[test]
fn player_prologue_age_cash_npc_and_native_slots() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for (index, &(country, _)) in OPENINGS.iter().enumerate() {
        let age = [18, 20, 25][index % 3];
        let family = [Family::Poor, Family::Ordinary, Family::Wealthy][index % 3];
        let opening = Prologue {
            age,
            family,
            ..prologue()
        };
        let mut world = bootstrap.create_with_prologue(country, opening).unwrap();
        assert_eq!(world.character().age_years, u32::from(age));
        assert_eq!(world.player_birth_year(), 1900 - u16::from(age));
        let apprenticeship = &world.character.development.as_ref().unwrap().history()[2];
        assert_eq!(apprenticeship.end_year - apprenticeship.start_year, 3);
        assert!(apprenticeship.end_year <= 1900);
        assert_eq!(world.balance().unwrap().cash, [500, 2500, 10000][index % 3]);
        assert!(!world.can_read_opening_language());
        assert!(world.player_alive());
        assert_eq!(world.clock(), GameClock::default());
        let state: Value = serde_json::from_str(&world.character.save_state().unwrap()).unwrap();
        assert_eq!(
            state["people"]
                .as_object()
                .unwrap()
                .values()
                .filter(|row| row.get("player").is_some())
                .count(),
            1
        );

        world
            .schedule_personal_activity(PersonalActivity::ReadNotice)
            .unwrap();
        let path =
            std::env::temp_dir().join(format!("wwo-prologue-{}-{index}.json", std::process::id()));
        write_native_slot(&path, &world).unwrap();
        assert_eq!(
            native_slot_summary(&path).unwrap().written_access,
            Some(false)
        );
        let restored = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(&path).unwrap();
        let mut restored = restored.unwrap();
        assert_eq!(world.snapshot(), restored.snapshot());
        advance(&mut restored, 1);
        assert_eq!(restored.last_read_notice(), Some(MINUTES_PER_DAY));
        assert!(!restored.can_read_opening_language());
        assert_eq!(
            restored.oral_work_offer().is_some(),
            country == "country_fra"
        );
    }
    assert!(
        bootstrap
            .create_with_prologue(
                "country_fra",
                Prologue {
                    youth: Youth::CommercialAssistant,
                    education: Education::ReadingLessons,
                    ..prologue()
                }
            )
            .is_err()
    );
    assert!(
        bootstrap
            .create_with_prologue(
                "country_fra",
                Prologue {
                    age: 25,
                    youth: Youth::AdvancedStudy,
                    ..prologue()
                }
            )
            .is_err()
    );

    let mut legacy = bootstrap.create("country_fra").unwrap().snapshot();
    legacy.as_object_mut().unwrap().remove("player_day");
    let restored = bootstrap
        .restore_native(serde_json::from_value(legacy).unwrap())
        .unwrap();
    // Missing legacy day metadata must not grant reading knowledge that the
    // character's common literacy record does not contain.
    assert!(!restored.can_read_opening_language());
    assert_eq!(restored.character().age_years, 30);
    assert_eq!(restored.balance().unwrap().cash, 2500);

    let mut prior_opening = bootstrap
        .create_with_prologue("country_fra", prologue())
        .unwrap()
        .snapshot();
    prior_opening["player_day"]
        .as_object_mut()
        .unwrap()
        .remove("written_job_notice");
    let old = bootstrap
        .restore_native(serde_json::from_value(prior_opening).unwrap())
        .unwrap();
    assert!(
        old.jobs()
            .any(|(job, _)| job.id == "job:opening_paris_workshop")
    );
}

#[test]
fn player_prologue_learning_and_work_apply_combined_modifiers() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut reader = bootstrap
        .create_with_prologue("country_fra", prologue())
        .unwrap();
    let mut slower = bootstrap
        .create_with_prologue(
            "country_fra",
            Prologue {
                temperament: Temperament::Struggle,
                ..prologue()
            },
        )
        .unwrap();
    for world in [&mut reader, &mut slower] {
        for _ in 0..3 {
            world
                .schedule_personal_activity(PersonalActivity::Lesson)
                .unwrap();
            assert!(
                world
                    .schedule_personal_activity(PersonalActivity::Lesson)
                    .is_err()
            );
            advance(world, 1);
        }
    }
    assert!(reader.can_read_opening_language());
    assert!(
        reader
            .jobs()
            .any(|(job, _)| job.id == "job:opening_paris_workshop")
    );
    assert!(reader.can_read_polity_record("country_fra"));
    assert!(reader.can_read_place_record("place:paris"));
    assert!(reader.can_read_polity_record("empire_of_japan"));
    assert!(reader.can_read_place_record("place:tokyo"));
    assert!(!slower.can_read_opening_language());
    assert!(
        !slower
            .jobs()
            .any(|(job, _)| job.id == "job:opening_paris_workshop")
    );
    assert!(
        person_state(&reader)["capabilities"]["literacy"]["knowledge"].as_u64()
            > person_state(&slower)["capabilities"]["literacy"]["knowledge"].as_u64()
    );
    let state = person_state(&reader);
    let sources = state["player"]["sources"].as_array().unwrap();
    assert_eq!(
        sources
            .iter()
            .filter(|source| source.as_str().unwrap().starts_with("reading-room:"))
            .count(),
        3
    );
    assert_eq!(
        reader
            .character()
            .traits
            .iter()
            .filter(|label| *label == "识字")
            .count(),
        1
    );

    let work = |temperament| {
        let mut world = bootstrap
            .create_with_prologue(
                "country_fra",
                Prologue {
                    temperament,
                    ..prologue()
                },
            )
            .unwrap();
        let job = "job:opening_paris_workshop";
        assert!(world.oral_work_offer().is_none());
        assert!(world.apply_for_work(job).is_err());
        world
            .schedule_personal_activity(PersonalActivity::ReadNotice)
            .unwrap();
        advance(&mut world, 1);
        assert_eq!(
            world.oral_work_offer().map(|(offer, _)| offer.id.as_str()),
            Some(job)
        );
        world.apply_for_work(job).unwrap();
        assert!(world.oral_work_offer().is_none());
        world.book_work().unwrap();
        assert_eq!(
            world
                .oral_work_employment()
                .map(|(row, booked)| (row.id.as_str(), booked)),
            Some((job, true))
        );
        assert!(world.book_work().is_err());
        advance(&mut world, 1);
        let record = person_state(&world);
        assert_eq!(
            record["player"]["sources"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|source| source.as_str().unwrap().starts_with("shift:"))
                .count(),
            1
        );
        record["capabilities"]["employment"]["practice"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(work(Temperament::Persist), 152); // 125 + floor(35 × .75 × .875 × 1.10 × 1.10)
    assert_eq!(work(Temperament::Leave), 147);
}

#[test]
fn illiterate_player_understands_job_notice_and_earns_wages() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let opening = Prologue { age: 20, ..prologue() };
    let mut world = bootstrap
        .create_at_with_prologue("country_fra", "place:paris", opening, None)
        .unwrap();
    let worker = world.player().id.clone();
    let notice = world.player_written_job().expect("opening recruitment notice").to_owned();
    assert!(!world.can_read_opening_language());
    assert!(!world.can_read_translated_records());
    assert!(world.oral_work_offer().is_none());
    assert!(!world.jobs().any(|(job, _)| job.id == notice));
    assert!(world.apply_for_work(&notice).is_err());
    assert!(world.employment().is_none());
    assert!(world.book_work().is_err());

    assert!(!world.player_knows_job_by_referral(&notice));
    let office = "organization:opening_paris_association";
    assert_eq!(world.available_job_referral(office).as_deref(), Some(notice.as_str()));
    assert!(world.can_consult_player_work(), "an unread vacancy has a local coordinator");
    world.consult_local_work(&worker).unwrap();
    assert!(world.player_knows_job_by_referral(&notice));
    assert_eq!(world.player_referral_contacts().len(), 1);
    assert!(!world.can_read_opening_language());
    assert!(!world.can_consult_player_work());
    let (job, vacancies) = world.oral_work_offer().unwrap();
    assert_eq!(job.id, notice);
    assert!(vacancies > 0);
    let (firm, hours, delay) = (job.employer.clone(), job.hours, job.wage_delay);
    let wages = hours * job.wage_per_hour;
    assert!(wages > 0 && delay > 0);

    world.apply_for_work(&notice).unwrap();
    let (contract, booked, _) = world.employment().unwrap();
    assert_eq!(contract.id, notice);
    assert_eq!(world.player_current_place(), Some(contract.place.as_str()));
    assert!(!booked);
    assert!(world.can_book_work());
    world.book_work().unwrap();
    assert!(world.employment().unwrap().1);
    assert!(world.book_work().is_err());
    let work_day = world.clock().current_day() + 1;
    assert!(world.completed_firm_work(&firm, work_day).is_err());

    advance(&mut world, 1);
    assert!(!world.employment().unwrap().1);
    let shifts = world.completed_firm_work(&firm, work_day).unwrap();
    let [shift] = shifts.as_slice() else { panic!("expected one completed shift") };
    assert_eq!((shift.worker, shift.job, shift.hours), (worker.as_str(), notice.as_str(), hours));
    assert_eq!((shift.accrued_wages, shift.unpaid_wages, shift.paid_wages), (wages, wages, 0));
    let work_id = shift.work_id.to_owned();
    assert!(!world.ledger().personal_receipts(&worker).any(|r| r.kind == "wage"));

    advance(&mut world, delay);
    let paid = world.completed_firm_work(&firm, work_day).unwrap();
    let [paid] = paid.as_slice() else { panic!("expected the original shift") };
    assert_eq!(paid.work_id, work_id);
    assert_eq!((paid.unpaid_wages, paid.paid_wages), (0, wages));
    let mut receipts = world.ledger().personal_receipts(&worker)
        .filter(|r| r.incoming && r.kind == "wage" && r.reference == work_id);
    let receipt = receipts.next().expect("wages posted to the worker's account");
    assert_eq!((receipt.amount, receipt.minute), (wages, (work_day + delay) * MINUTES_PER_DAY));
    assert!(receipts.next().is_none());
}

#[test]
fn player_prologue_real_injury_recovery_and_death_settle_with_population_and_work() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let after_shift = |temperament| {
        let mut world = bootstrap
            .create_with_prologue(
                "country_fra",
                Prologue {
                    temperament,
                    youth: Youth::Labor,
                    education: Education::ReadingLessons,
                    ..prologue()
                },
            )
            .unwrap();
        let job = world.jobs().next().unwrap().0.id.clone();
        world.apply_for_work(&job).unwrap();
        advance(&mut world, 6);
        world.book_work().unwrap();
        advance(&mut world, 1);
        world
    };
    let mut robust = after_shift(Temperament::Endure);
    let ordinary = after_shift(Temperament::Practice);
    let before = person_state(&robust);
    assert_eq!(before["health"]["permanent_loss"], 31);
    assert_eq!(person_state(&ordinary)["health"]["permanent_loss"], 38);
    let market = "market:legacy_aggregate:country_fra";
    let price = robust.quote_stock("potatoes", 1000).unwrap().unit_centimes;
    robust
        .buy_local_stock(market, "potatoes", 1000, price, "meal")
        .unwrap();
    robust.consume_purchased_stock("potatoes", 1000).unwrap();
    robust
        .schedule_personal_activity(PersonalActivity::Rest)
        .unwrap();
    advance(&mut robust, 1);
    let recovered = person_state(&robust);
    assert_eq!(recovered["health"]["permanent_loss"], 31);
    assert_eq!(
        recovered["health"]["current"].as_u64().unwrap()
            - before["health"]["current"].as_u64().unwrap(),
        7
    );

    // Existing disease state in a native slot can kill a patient at the next day boundary.
    let mut saved = robust.snapshot();
    let mut file: Value = serde_json::from_str(saved["character"].as_str().unwrap()).unwrap();
    let health = &mut file["people"][&robust.player]["health"];
    health["current"] = 1.into();
    health["disease"] = serde_json::json!({"label":"疾病","severity":1000,"until_day":10});
    saved["character"] = serde_json::to_string(&file).unwrap().into();
    let mut world = bootstrap
        .restore_native(serde_json::from_value(saved).unwrap())
        .unwrap();
    let before = world.population_units()["country_fra"];
    let patient = world.player.clone();
    let deputy = world.will_deputy().unwrap().to_owned();
    advance(&mut world, 1);
    assert!(world.player_alive());
    assert_eq!(world.player, deputy);
    assert_eq!(world.population_units()["country_fra"], before - 1);
    let characters: Value = serde_json::from_str(&world.character.save_state().unwrap()).unwrap();
    assert_eq!(characters["people"][&patient]["health"]["current"], 0);
    assert_eq!(world.person_profile(&patient).unwrap().health_status, "已去世");
    assert!(!world.work.has_contract(&patient));
    let restored = bootstrap
        .restore_native(serde_json::from_value(world.snapshot()).unwrap())
        .unwrap();
    assert!(restored.player_alive());
    assert_eq!(restored.player, deputy);
    assert!(restored.population.known_dead(&patient));
    assert_eq!(restored.population_units()["country_fra"], before - 1);
}

#[test]
fn direct_sovereign_has_domestic_skills_and_translated_records() {
    use wwo_character_core::Language;
    let bootstrap = WorldBootstrap::load().unwrap();
    let world = bootstrap.create_sovereign("kingdom_of_spain").unwrap();
    assert!(world.can_read_language(Language::Spanish));
    let literacy = world.player_literacy().unwrap();
    assert!(literacy.can_write(Language::Spanish));
    assert!(literacy.can_listen(Language::Spanish) && literacy.can_speak(Language::Spanish));
    assert!(world.can_read_language(Language::French) && literacy.can_write(Language::French));
    assert!(!world.can_read_language(Language::Japanese));
    assert!(world.can_read_polity_record("empire_of_japan") && world.can_read_place_record("place:tokyo"));
    let saved = world.snapshot();
    let resumed = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(resumed.snapshot(), saved);
}
