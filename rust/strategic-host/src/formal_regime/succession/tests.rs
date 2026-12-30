use super::*;
use crate::formal_bootstrap::{WorldBootstrap, MINUTES_PER_DAY};
use crate::formal_save::{read_native_slot, write_native_slot, NativeSlotSummary};
use serde_json::{json, Value};
use std::{env, fs};

fn restore_with_terminal_disease(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
    let mut slot = world.snapshot();
    let mut characters: Value = serde_json::from_str(slot["character"].as_str().unwrap()).unwrap();
    let health = &mut characters["people"][&world.player]["health"];
    health["current"] = 1.into();
    health["disease"] = json!({"label":"疾病","severity":1000,"until_day":10});
    slot["character"] = Value::String(serde_json::to_string(&characters).unwrap());
    bootstrap.restore_native(serde_json::from_value(slot).unwrap()).unwrap()
}

#[test]
fn legacy_last_resident_can_save_before_and_after_handover() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut w = bootstrap.base_opening("country_fra", None, true).unwrap();
    let original = w.player.clone();
    let local = w.will_deputy().unwrap().to_owned();
    assert!(w.will_faction_members().contains(&local));
    w.regime.succession.deputy = None;
    assert!(w.validate_will_succession(&[]).is_err());
    w.prepare_will_circle().unwrap();
    let die = |w: &mut InitialWorld, id: &str| {
        let character = formal_character::political_death(&w.player, &w.identities, w.character.day,
            &w.character, id, "regression: named casualty").unwrap();
        w.settle_person_death(id, w.clock.snapshot().total_minutes).unwrap();
        w.character = character;
    };
    let others = w.named_people().filter(|&id| id != original && id != local).map(str::to_owned).collect::<Vec<_>>();
    for id in others { die(&mut w, &id); }
    let mut pair = w.snapshot();
    pair.as_object_mut().unwrap().remove("organization_members");
    for (lost, survivor) in [(&local, &original), (&original, &local)] {
        let mut w = bootstrap.restore_native(serde_json::from_value(pair.clone()).unwrap()).unwrap();
        die(&mut w, lost);
        let mut old = w.snapshot();
        old.as_object_mut().unwrap().remove("regime");
        let before = w.ledger.cash_accounts().filter(|(_,role,_)| *role == "personal_cash").count();
        let mut migrated = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
        assert_eq!(migrated.ledger.cash_accounts().filter(|(_,role,_)| *role == "personal_cash").count(), before);
        assert_eq!(&migrated.player, survivor);
        assert_eq!(migrated.will_succession_history().len(), usize::from(lost == &original));
        assert!(migrated.named_people().eq([survivor.as_str()]));
        assert!(migrated.will_deputy().is_none());
        let saved = migrated.snapshot();
        let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert!(saved == restored.snapshot());
        for invalid in [lost.as_str(), survivor.as_str(), "person:missing_deputy"] {
            let mut bad = saved.clone();
            bad["regime"]["succession"]["deputy"] = invalid.into();
            assert!(bootstrap.restore_native(serde_json::from_value(bad).unwrap()).is_err());
        }
        migrated.prepare_will_circle().unwrap();
        assert!(migrated.named_people().eq([survivor.as_str()]));
        die(&mut migrated, survivor);
        migrated.settle_will_succession().unwrap();
        assert!(migrated.player.starts_with("person:will_deputy_"));
        assert_eq!(migrated.named_people().count(), 1);
        assert!(migrated.will_deputy().is_none());
    }
}

#[test]
fn formal_regime_heirs_continue_three_continents_and_migrate_native_slots() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for (index, polity) in ["german_empire", "empire_of_japan", "united_states_1900"].into_iter().enumerate() {
        let world = bootstrap.create_sovereign(polity).unwrap();
        let former = world.player.clone();
        let mut legacy = world.snapshot();
        legacy.as_object_mut().unwrap().remove("regime");
        let mut world = bootstrap.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert_eq!(world.player, former);
        assert!(world.will_succession_history().is_empty());
        let deputy = world.will_deputy().unwrap().to_owned();
        let mut heir = deputy.clone();
        if index != 0 {
            let colleagues = world.will_organization_links().contacts;
            heir = colleagues.iter().find(|person| **person != deputy && world.available_heir(person))
                .cloned().unwrap_or(deputy);
            world.designate_will_heir(Some(&heir)).unwrap();
        }
        assert!(world.designate_will_heir(Some(&former)).is_err());
        // A legitimate disease record settles through the normal midnight entry.
        let mut world = restore_with_terminal_disease(&bootstrap, &world);
        let former_station = world.last_station().to_owned();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.player, heir, "{polity}");
        assert!(world.player_alive() && world.population.known_dead(&former));
        assert_eq!(world.character().id, heir);
        assert!(world.political_legacy().contacts.contains(&former));
        assert!(world.political_legacy().organizations.contains(&format!("organization:gov_{polity}")));
        assert_eq!(world.will_succession_history()[0].cause, SuccessionCause::Death);
        assert_eq!(world.final_journey(&former).unwrap().station, former_station);
        assert_eq!(world.political_prestige(&heir), 0);
        assert!(world.will_deputy().is_some_and(|id| id != heir && id != former));
        let path = env::temp_dir().join(format!("wwo-regime-will-{}-{polity}.json", std::process::id()));
        write_native_slot(&path, &world).unwrap();
        let resumed = read_native_slot(&path, &bootstrap);
        fs::remove_file(path).unwrap();
        let resumed = resumed.unwrap();
        assert_eq!(resumed.player, heir);
        assert_eq!(resumed.snapshot(), world.snapshot(), "{polity}");
    }
}

#[test]
fn formal_regime_berlin_partners_estate_preserves_payer_and_stock_owner() {
    use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create_with_prologue("german_empire", Prologue {
        age: 20, family: Family::Ordinary, education: Education::HomeWork,
        youth: Youth::Apprentice, temperament: Temperament::Practice,
    }).unwrap();
    let former_written_access = world.can_read_opening_language();
    assert!(!former_written_access);
    let former = world.player.clone();
    let shop = "organization:opening_berlin_merchant";
    let firm = "firm:opening_berlin_merchant";
    let capital = world.organization_partnership_offer(shop).unwrap();
    world.accept_organization_partnership(shop).unwrap();
    let contribution = format!("contribution:{}", world.next_living_record);
    world.contribute_to_business(shop, 1).unwrap();
    let lot = format!("personal_life:{}", world.next_living_record);
    let market = &world.macro_economy().markets()["german_empire"];
    let (market_id, quote) = (market.id.clone(), world.quote_stock("coal", 200).unwrap().unit_centimes);
    world.buy_local_stock(&market_id, "coal", 1, quote, "berlin-private-coal").unwrap();
    let offer = world.quote_stock("coal", 200).unwrap();
    let freight = world.buy_freight("coal", 200, offer.unit_centimes).unwrap();
    let cargo = world.freight_lots().find(|lot| lot.id == freight).unwrap();
    assert_eq!(cargo.owner(), former);
    assert_eq!(cargo.good, "coal");
    assert_eq!(cargo.quantity_milli, 200);
    assert_eq!(cargo.purchase_centimes, offer.amount_centimes);
    let freight_receipt = cargo.test_purchase_reference();
    assert!(world.ledger.has_purchase(&former, &freight_receipt));
    let heir = world.will_deputy().unwrap().to_owned();
    let mut world = restore_with_terminal_disease(&bootstrap, &world);
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(world.player, heir);
    assert!(world.population.known_dead(&former));
    assert_eq!(world.will_succession_history()[0].cause, SuccessionCause::Death);

    let path = env::temp_dir().join(format!("wwo-regime-berlin-estate-{}.json", std::process::id()));
    write_native_slot(&path, &world).unwrap();
    let resumed = read_native_slot(&path, &bootstrap);
    fs::remove_file(path).unwrap();
    let resumed = resumed.unwrap();
    let mut saved = resumed.snapshot();
    assert_eq!(saved, world.snapshot());
    let payer = resumed.ledger.default_account(&former).unwrap().account_id;
    let firm_account = resumed.ledger.default_account(firm).unwrap().account_id;
    assert!(resumed.ledger.has_payment(&format!("partnership:{shop}"), payer, firm_account, capital, "equity_issue", shop));
    assert!(resumed.ledger.has_payment(&contribution, payer, firm_account, 1, "equity_issue", shop));
    assert!(resumed.ledger.has_purchase(&former, &lot));
    assert!(!resumed.ledger.has_purchase(&heir, &lot));
    assert_eq!(resumed.person_holding_milli(&former, "coal"), 1);
    assert_eq!(resumed.person_holding_milli(&heir, "coal"), 0);
    assert!(resumed.ledger.has_purchase(&former, &freight_receipt));
    assert!(!resumed.ledger.has_purchase(&heir, &freight_receipt));
    assert!(!resumed.freight_lots().any(|lot| lot.id == freight));
    assert_eq!(saved["freight"]["lots"][freight.to_string()]["owner"], former);

    // Old slots still identified the deceased opening resident. The header
    // stores that resident's literacy; the heir must use their own known ability.
    saved.as_object_mut().unwrap().remove("regime");
    let summary = NativeSlotSummary {
        opening: "german_empire".into(), clock: resumed.clock().snapshot(),
        written_access: Some(former_written_access),
        economic_opening: crate::formal_bootstrap::EconomicOpening::BatchX,
    };
    let mut bytes = serde_json::to_vec(&("wwo_rust_formal_world_v1", summary)).unwrap();
    bytes.push(b'\n');
    let mut legacy_bytes = bytes.clone();
    serde_json::to_writer(&mut bytes, &saved).unwrap();
    let path = env::temp_dir().join(format!("wwo-regime-berlin-legacy-death-{}.json", std::process::id()));
    fs::write(&path, bytes).unwrap();
    // Removing only the regime leaves the v2 named-person language records
    // intact. The actual successor has documented reading access, unlike
    // the predecessor in the header. Neither migration nor inheritance
    // may wipe or copy that person's knowledge.
    let current = read_native_slot(&path, &bootstrap).unwrap();
    fs::remove_file(&path).unwrap();
    assert_ne!(current.player, former);
    assert!(current.player_alive());
    assert_eq!(current.player_literacy().unwrap(), resumed.character.system.literacy(&current.player).unwrap());
    assert!(current.can_read_opening_language());
    assert_eq!(current.will_succession_history().len(), 1);
    assert_eq!(current.will_succession_history()[0].predecessor, former);
    assert_eq!(current.will_succession_history()[0].cause, SuccessionCause::Death);
    write_native_slot(&path, &current).unwrap();
    assert_eq!(read_native_slot(&path, &bootstrap).unwrap().snapshot(), current.snapshot());
    fs::remove_file(&path).unwrap();

    // Now exercise the actual v1 character schema as well. It persisted
    // prologue reading in player.reading, and no NPC literacy field at all.
    let mut old: Value = serde_json::from_str(saved["character"].as_str().unwrap()).unwrap();
    assert_eq!(old["schema"], "formal_character_state_v2");
    old["schema"] = "formal_character_state_v1".into();
    for person in old["people"].as_object_mut().unwrap().values_mut() {
        let literacy = person.as_object_mut().unwrap().remove("literacy").unwrap();
        if let Some(player) = person.get_mut("player").filter(|p| p.is_object()) {
            player["reading"] = literacy["reading"].clone();
        }
    }
    assert!(old["people"][&former]["player"]["reading"].is_object());
    saved["character"] = serde_json::to_string(&old).unwrap().into();
    serde_json::to_writer(&mut legacy_bytes, &saved).unwrap();
    fs::write(&path, legacy_bytes).unwrap();
    let migrated = read_native_slot(&path, &bootstrap);
    fs::remove_file(&path).unwrap();
    let migrated = migrated.unwrap();
    assert_eq!(migrated.player, current.player);
    assert_eq!(migrated.player_literacy().unwrap(), &wwo_character_core::Literacy::default());
    assert_ne!(migrated.player, former);
    assert!(migrated.player_alive());
    assert!(!migrated.can_read_opening_language());
    assert_eq!(migrated.will_succession_history().len(), 1);
    assert_eq!(migrated.will_succession_history()[0].predecessor, former);
    assert_eq!(migrated.will_succession_history()[0].cause, SuccessionCause::Death);
    write_native_slot(&path, &migrated).unwrap();
    let second = read_native_slot(&path, &bootstrap);
    fs::remove_file(path).unwrap();
    assert_eq!(second.unwrap().snapshot(), migrated.snapshot());
}
