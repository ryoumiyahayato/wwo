use super::*;
#[test]
fn ideology_transfer_has_independent_integer_expectations() {
    assert_eq!(shift_ideology([2000; 5], Ideology::Socialist, 1000).unwrap(), [1750,1750,1750,3000,1750]);
    assert_eq!(shift_ideology([1,1,1,9996,1], Ideology::Socialist, 100).unwrap(), [0,0,0,10000,0]);
    assert_eq!(shift_ideology([3333,3333,3334,0,0], Ideology::Socialist, 1).unwrap(), [3333,3333,3333,1,0]);
    assert!(shift_ideology([0;5], Ideology::Liberal, 1).is_err());
}

use crate::formal_bootstrap::WorldBootstrap;
use crate::formal_save::{read_native_slot, write_native_slot};
use serde_json::json;

fn advance(world: &mut InitialWorld, minutes: i64) {
    world.advance_migrated_domains(minutes, &BTreeMap::new()).unwrap();
}
fn finish(world: &mut InitialWorld, id: u64) -> bool {
    let end = world.character_action(id).unwrap().end_minute;
    advance(world, end - world.clock.snapshot().total_minutes);
    world.character_action(id).unwrap().outcome == ActionOutcome::Succeeded
}
fn complete_eventually(world: &mut InitialWorld, actor: &str, order: CharacterAction) -> u64 {
    for _ in 0..8 {
        let id = world.start_character_action(actor, order.clone()).unwrap();
        if finish(world, id) { return id; }
    }
    panic!("eight attempts failed: {order:?}");
}
fn assert_restore(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
    let saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    let observed = restored.snapshot();
    if observed != saved {
        // Report the first changed field instead of dumping the entire world.
        use serde_json::Value;
        if let Some((a, b)) = saved["admin_state"].as_array().into_iter().flatten()
            .zip(observed["admin_state"].as_array().into_iter().flatten())
            .find(|(a,b)| a["state"]["unrest_bp"] != b["state"]["unrest_bp"]) {
            let describe = |w: &InitialWorld, entry: &Value| {
                let district = serde_json::from_value(entry["admin_id"].clone()).unwrap();
                let center = entry["state"]["market_id"].as_str().unwrap_or_default();
                let market = w.macro_economy.local.get(center).map(|m| m.unrest_bp()).unwrap_or_default();
                let crisis = w.crisis_unrest_bp(district);
                let expected = w.district_unrest_with_crises(district, market, crisis);
                eprintln!("{} {center} saved {} market {market} crisis {crisis} derived {expected}",
                    entry["region_id"], entry["state"]["unrest_bp"]);
            };
            describe(world, a);
            describe(&restored, b);
        }
        let (mut a, mut b) = (&saved, &observed);
        let mut path = String::new();
        loop {
            match (a, b) {
                (Value::Object(x), Value::Object(y)) => {
                    let key = x.keys().chain(y.keys()).find(|k| x.get(*k) != y.get(*k)).unwrap();
                    path.push_str(&format!("/{key}"));
                    if x.contains_key(key) != y.contains_key(key) { break; }
                    (a, b) = (&x[key], &y[key]);
                }
                (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                    let i = x.iter().zip(y).position(|(v, w)| v != w).unwrap();
                    path.push_str(&format!("/{i}"));
                    (a, b) = (&x[i], &y[i]);
                }
                (Value::Array(x), Value::Array(y)) => panic!("native reload {path} lengths {} / {}", x.len(), y.len()),
                _ => panic!("native reload {path} changed {a} to {b}"),
            }
        }
        panic!("native reload changed the presence of {path}");
    }
    restored
}

#[test]
fn character_actions_pending_native_slot_cancel_fees_and_reject_forgery() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let actor = world.player.clone();
    let before = world.balance().unwrap().cash;
    let order = CharacterAction::FoundWorkshop { name: "Atelier".into(), recipe: "bakery".into(), capital: 100 };
    // Use an existing processor recipe, independently of opening plant identifiers.
    let recipe = world.industrial_plants().find(|(p,_)| !p.inputs.is_empty()).unwrap().0.recipe.clone();
    let order = if let CharacterAction::FoundWorkshop { name, capital, .. } = order {
        CharacterAction::FoundWorkshop { name, recipe, capital }
    } else { unreachable!() };
    let id = world.start_character_action(&actor, order.clone()).unwrap();
    assert_eq!(world.balance().unwrap().cash, before - 50);
    assert_eq!(world.balance().unwrap().reserved, 100);
    assert!(world.start_character_action(&actor, order).is_err());
    assert!(world.travel_person_to(&actor, "place:london", crate::transport::ModeSet::ALL).is_err());
    assert!(world.schedule_personal_activity(super::super::PersonalActivity::Rest).is_err());
    advance(&mut world, 37);
    let path = std::env::temp_dir().join(format!("wwo-wave4-pending-{}.json", std::process::id()));
    write_native_slot(&path, &world).unwrap();
    let mut resumed = read_native_slot(&path, &bootstrap).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(resumed.snapshot(), world.snapshot());
    let saved = resumed.snapshot();
    for pointer in [format!("/character_actions/records/{id}/roll_bps"),
        format!("/character_actions/records/{id}/quote/fee"), format!("/character_actions/people/{actor}/reputation")] {
        let mut bad = saved.clone();
        let old = bad.pointer(&pointer).unwrap().as_u64().unwrap();
        *bad.pointer_mut(&pointer).unwrap() = json!(old + 1);
        assert!(bootstrap.restore_native(serde_json::from_value(bad).unwrap()).is_err(), "{pointer}");
    }
    resumed.cancel_character_action(&actor, id).unwrap();
    assert_eq!(resumed.balance().unwrap().reserved, 0);
    assert_eq!(resumed.balance().unwrap().cash, before - 50);
    assert!(resumed.cancel_character_action(&actor, id).is_err());
    assert_restore(&bootstrap, &resumed);
    let mut old = bootstrap.create("country_fra").unwrap().snapshot();
    old.as_object_mut().unwrap().remove("character_actions");
    for key in ["workshops", "equity"] { old["enterprises"].as_object_mut().unwrap().remove(key); }
    let restored = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert_eq!(restored.character_action_records().count(), 0);
    assert_restore(&bootstrap, &restored);
}

#[test]
fn character_actions_real_workshop_equity_and_dividend_rights() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let owner = world.player.clone();
    // Paris has no coal after the opening supply window; choose an existing fuel-free craft recipe.
    let recipe = "match_and_candle_works".to_owned();
    let id = complete_eventually(&mut world, &owner, CharacterAction::FoundWorkshop { name: "Worker candle workshop".into(), recipe, capital: 100 });
    let org = format!("organization:character_workshop_{id}");
    let firm = format!("firm:character_workshop_{id}");
    assert!(world.org_can_operate(&org, &owner));
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, 100);
    assert!(world.distribute_character_dividend(&owner, &org, 1).is_err(), "paid capital is not profit");
    let investor = "person:formal_generated_british_isles_1900_0001".to_owned();
    world.travel_person_to(&investor, "place:paris", crate::transport::ModeSet::ALL).unwrap();
    advance(&mut world, 4 * MINUTES_PER_DAY);
    assert_eq!(world.current_place(&investor), Some("place:paris"));
    let offer = world.offer_character_equity(&owner, &investor, &org, 100, 6000).unwrap();
    complete_eventually(&mut world, &investor, CharacterAction::Invest { offer });
    assert_eq!(world.enterprise_equity(&org).unwrap().shares, BTreeMap::from([(owner.clone(),4000), (investor.clone(),6000)]));
    assert!(world.org_can_operate(&org, &investor));
    assert!(!world.org_can_operate(&org, &owner));
    advance(&mut world, 10 * MINUTES_PER_DAY);
    // Explicit market fixture: isolate commissioning from the global resource shortages.
    // The 180-day exported story below uses untouched opening markets instead.
    let plant = world.enterprises.workshops[&firm].plant.clone();
    let center = world.stock_center(&plant.polity, "place:paris");
    for (good, price) in [("timber", 95.), ("vegetable_oil", 440.)] {
        world.macro_economy.set_test_local_inventory(&center, good, 1.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    // A 0.01-unit batch invoices 25 before materials and piecework. Only the
    // posted net surplus can fund the five-unit dividend, never the subscription.
    let product = "candles_matches";
    let quantity = plant.outputs[product] as f64 / 1000.;
    world.macro_economy.set_test_local_inventory(&center, product, 0.);
    let node = world.macro_economy.local.get_mut(&center).unwrap();
    node.goods.get_mut(product).unwrap().set_price(2500.);
    assert!(node.producer_cash >= quantity * node.goods[product].unit_price());
    node.set_test_factory_order(product, quantity);
    let before_batch = world.ledger.default_account(&firm).unwrap().cash;
    let prior = world.industrial_plants().find(|(p,_)| p.firm() == firm).unwrap().1;
    advance(&mut world, MINUTES_PER_DAY);
    let batches = world.industrial_plants().find(|(p,_)| p.firm() == firm).unwrap().1;
    assert_eq!(batches, prior + 1, "one workshop batch must use the existing industrial settlement");
    let cash_owner = world.ledger.default_account(&owner).unwrap().cash;
    let cash_investor = world.ledger.default_account(&investor).unwrap().cash;
    let cash_firm = world.ledger.default_account(&firm).unwrap().cash;
    let payment = plant.production_payment_reference(world.clock.current_day() * MINUTES_PER_DAY);
    let surplus = world.ledger.posted_amount(
        &payment,
        &format!("account:market_receipts:{}", world.macro_economy.markets()[&plant.polity].id),
        &plant.account(), "goods", &plant.site(),
    ).expect("the workshop must receive the settled batch surplus");
    let closed = world.clock.current_day() * MINUTES_PER_DAY;
    let mut pay = 0;
    let mut dividends = 0;
    for receipt in world.ledger.personal_receipts(&firm).take_while(|r| r.minute >= closed) {
        match (receipt.incoming, receipt.kind) {
            (true, "goods") => assert_eq!(receipt.id, payment),
            (false, "wage") => pay += receipt.amount,
            (false, "dividend") => {
                assert_eq!(receipt.reference, org);
                dividends += receipt.amount;
            }
            _ => panic!("unexpected workshop payment {} ({})", receipt.id, receipt.kind),
        }
    }
    // Production, the wage premium and an ordinary weekly declaration can
    // share a close. Reconcile each actual leg before a manual declaration.
    assert_eq!(cash_firm - before_batch, surplus - pay - dividends);
    assert!(surplus - pay - dividends >= 5);
    if dividends != 0 {
        assert_eq!(dividends, (surplus - pay) / 2);
        assert!(world.distribute_character_dividend(&investor, &org, 5).is_err());
        advance(&mut world, 1);
    }
    assert!(world.distribute_character_dividend(&owner, &org, 5).is_err());
    world.distribute_character_dividend(&investor, &org, 5).unwrap();
    assert_eq!(world.ledger.default_account(&owner).unwrap().cash, cash_owner + 2);
    assert_eq!(world.ledger.default_account(&investor).unwrap().cash, cash_investor + 3);
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, cash_firm - 5);
    assert_restore(&bootstrap, &world);

    // A third local subscriber is not guaranteed after a month of work and
    // migration. Complete any paid journey before the founder takes office.
    let eligible = |w: &InitialWorld, p: &str| p != owner && p != investor
        && w.person_age_years(p).is_ok_and(|n| n >= 18)
        && w.service.named_target(p).is_none() && !w.character_action_busy(p)
        && w.work.booking(p).is_none() && w.ledger.default_account(p).is_some_and(|a| a.available >= 250)
        && !w.enterprise_equity(&org).unwrap().shares.contains_key(p);
    let mut candidates = world.named_people().filter(|p| eligible(&world, p)).filter_map(|p| {
        let place = world.current_place(p)?;
        let rank = match place { "place:paris" => 0, "place:rouen" | "place:london" => 1,
            "place:berlin" | "place:brussels" => 2, _ => 3 };
        Some((rank, std::cmp::Reverse(world.ledger.default_account(p)?.available), place.to_owned(), p.to_owned()))
    }).collect::<Vec<_>>();
    candidates.sort_unstable();
    let now = world.clock.snapshot().total_minutes;
    let buyer = candidates.into_iter().find_map(|(_, std::cmp::Reverse(cash), from, person)| {
        if from == "place:paris" { return Some(person); }
        let modes = crate::transport::ModeSet::ALL;
        let plan = world.transport.quote(&from, "place:paris", modes, 1, now).ok()?;
        if cash - plan.fare_centimes() < 250 { return None; }
        world.travel_person_to(&person, "place:paris", modes).ok()?;
        advance(&mut world, plan.arrival_minute() - now);
        Some(person)
    }).expect("funded adult civilian with passage to Paris");
    assert_eq!(world.current_place(&buyer), Some("place:paris"));
    assert!(eligible(&world, &buyer));

    // Reappoint the minority founder. The historical equity manager remains
    // the investor. Only the founder's own remaining shares qualify this seat.
    use crate::{formal_bootstrap::market_party::OrgId, org_core::Principal};
    let key = OrgId::new(&org).unwrap();
    world.execute_appointment(&key, Principal::Person(owner.clone())).unwrap();
    advance(&mut world, 1); // Settle between daily office reviews.
    assert_eq!(world.current_place(&buyer), Some("place:paris"));
    assert!(eligible(&world, &buyer));
    for (amount, shares) in [(10, 1_000), (30, 3_000)] {
        assert!(world.org_can_operate(&org, &owner));
        let offer = world.offer_character_equity(&owner, &buyer, &org, amount, shares).unwrap();
        complete_eventually(&mut world, &buyer, CharacterAction::Invest { offer });
        assert_eq!(world.org_registry.office_held_by(&key, &owner), shares == 1_000);
        assert!(!world.org_can_operate(&org, &buyer));
    }
    let equity = world.enterprise_equity(&org).unwrap();
    assert_eq!(equity.manager, investor);
    assert_eq!(equity.shares, BTreeMap::from([(investor, 6_000), (buyer, 4_000)]));
    world.validate_offices().unwrap();
    assert_restore(&bootstrap, &world);
}

#[test]
fn character_actions_global_membership_and_training_three_continents() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for polity in ["british_isles_1900", "empire_of_japan", "united_states_1900"] {
        let mut world = bootstrap.create(polity).unwrap();
        let actor = world.player.clone();
        let civic = world.organizations().filter_map(|o| world.civic_organization(&o.id)).find(|c|
            c.polity == polity && c.legality == super::super::organization_registration::CivicLegality::Legal
                && world.can_join_local_association(&c.id)).unwrap().id.clone();
        complete_eventually(&mut world, &actor, CharacterAction::Join { organization: civic.clone(), covert: false });
        assert!(world.organization_has_member(&civic, &actor));
        complete_eventually(&mut world, &actor, CharacterAction::Train { trait_id: CharacterTrait::LaborOrganizer });
        let order = CharacterAction::Organize { organization: civic.clone() };
        let quote = world.quote_character_action(&actor, &order).unwrap();
        assert_eq!(quote.duration_minutes, 4320);
        assert_eq!(quote.fee, 4);
        complete_eventually(&mut world, &actor, order);
        assert!(world.character_resources(&actor).unwrap().influence[&civic] >= 1300);
        assert_restore(&bootstrap, &world);
    }
}

#[test]
fn american_member_needs_a_faction_vote_for_a_platform_and_a_candidacy() {
    use crate::formal_bootstrap::{council::{Measure, Stage}, market_party::OrgId};
    use crate::org_core::Principal;
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("united_states_1900").unwrap();
    let actor = world.player.clone();
    let civic = world.organizations().filter_map(|o| world.civic_organization(&o.id)).find(|c|
        c.polity == "united_states_1900" && c.legality == super::super::organization_registration::CivicLegality::Legal
        && world.can_join_local_association(&c.id) && world.organization_policy_bps(&c.id).is_some()).unwrap().id.clone();
    let id = OrgId::new(&civic).unwrap();
    let original = world.organization_policy_bps(&civic).unwrap();
    let prior = world.org_registry.office_holder(&id);
    let people = world.named_people().count();
    complete_eventually(&mut world, &actor, CharacterAction::Join { organization: civic.clone(), covert: false });
    let lobby = CharacterAction::Lobby { organization: civic.clone(), ideology: Ideology::Liberal };
    assert!(world.start_character_action(&actor, lobby.clone()).is_err());
    assert!(!world.org_can_operate(&civic, &actor));
    for _ in 0..3 {
        complete_eventually(&mut world, &actor, CharacterAction::Organize { organization: civic.clone() });
    }
    let action = complete_eventually(&mut world, &actor, lobby);
    let number = world.character_action(action).unwrap().council_motion.unwrap();
    let fetch = |w: &InitialWorld, n: u64| w.organization_motions(&id).iter()
        .find(|m| m.number == n).map(|m| (m.stage, m.sponsor, m.measure.clone(), m.tally)).unwrap();
    assert_eq!(fetch(&world, number).0, Stage::Draft);
    assert_eq!(fetch(&world, number).2, Measure::Programme(Ideology::Liberal));
    world = assert_restore(&bootstrap, &world);
    advance(&mut world, 6 * 1440);
    assert_eq!(world.organization_policy_bps(&civic), Some(original));
    println!("USA {civic} platform {:?}", fetch(&world, number));
    assert_eq!(fetch(&world, number).0, Stage::Approved);
    advance(&mut world, 1440);
    assert_eq!(world.organization_policy_bps(&civic), Some(shift_ideology(original, Ideology::Liberal, 250).unwrap()));
    let action = complete_eventually(&mut world, &actor, CharacterAction::Campaign { organization: civic.clone() });
    let number = world.character_action(action).unwrap().council_motion.unwrap();
    assert_eq!(fetch(&world, number).2, Measure::Appoint(Principal::Person(actor.clone())));
    assert_eq!(world.org_registry.office_holder(&id), prior);
    advance(&mut world, 6 * 1440);
    assert_eq!(world.org_registry.office_holder(&id), prior);
    println!("USA {civic} candidacy {:?}", fetch(&world, number));
    advance(&mut world, 1440);
    assert_eq!(fetch(&world, number).0, Stage::Completed);
    assert_eq!(world.org_registry.office_holder(&id), Some(Principal::Person(actor.clone())));
    assert_eq!(world.civic_leader(&civic), Some(actor.as_str()));
    assert!(world.named_people().count() <= people);
    assert_restore(&bootstrap, &world);
}

#[test]
fn character_actions_180_day_lifecycle_exports_real_metrics() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create_with_prologue("country_fra", wwo_character_core::Prologue {
        age: 20, family: wwo_character_core::Family::Poor, education: wwo_character_core::Education::ReadingLessons,
        youth: wwo_character_core::Youth::Labor, temperament: wwo_character_core::Temperament::Practice,
    }).unwrap();
    let actor = world.player.clone();
    let org = "organization:civic_fr_cgt";
    let district = world.civic_organization(org).unwrap().district_id.unwrap();
    let initial = world.district_ideology_bps(district).unwrap();
    let npc = "person:formal_generated_british_isles_1900_0001".to_owned();
    let mut rows = Vec::new();
    let market = world.macro_economy.markets()["country_fra"].id.clone();
    let price = world.quote_stock("potatoes", 180).unwrap().unit_centimes;
    world.buy_local_stock(&market, "potatoes", 180, price, "wave4-food-reserve").unwrap();
    for day in 0..=180 {
        if day % 30 == 0 { eprintln!("wave4 day {day}: cash {}, leader {:?}", world.balance().unwrap().cash, world.civic_leader(org)); }
        for (person, organization) in [(&actor, org), (&npc, "organization:civic_uk_tuc")] {
            if world.character_action_busy(person) { continue; }
            let resources = world.character_resources(person).unwrap();
            let order = if !world.character_is_member(organization, person) {
                Some(CharacterAction::Join { organization: organization.into(), covert: false })
            } else if !resources.traits.contains(&CharacterTrait::ClandestineEditor) {
                Some(CharacterAction::Train { trait_id: CharacterTrait::ClandestineEditor })
            } else if !world.publications().any(|p| p.editor == *person) {
                Some(CharacterAction::FoundPress { organization: organization.into(), district: world.civic_organization(organization).unwrap().district_id.unwrap(), ideology: Ideology::Socialist, underground: true, paper_milli: 10 })
            } else if !resources.traits.contains(&CharacterTrait::Orator) {
                Some(CharacterAction::Train { trait_id: CharacterTrait::Orator })
            } else if world.organization_control_bps(organization, person) < 5500 {
                Some(CharacterAction::Organize { organization: organization.into() })
            } else if world.civic_leader(organization) != Some(person.as_str()) {
                Some(CharacterAction::Campaign { organization: organization.into() })
            } else if day < 100 {
                Some(CharacterAction::Lobby { organization: organization.into(), ideology: Ideology::Socialist })
            } else { None };
            if let Some(order) = order {
                // Rejections are recorded as lack of resources; no seed search or forced success.
                if world.quote_character_action(person, &order).is_ok() { world.start_character_action(person, order).unwrap(); }
            }
        }
        let r = world.character_resources(&actor).unwrap();
        let bps = world.district_ideology_bps(district).unwrap();
        assert_eq!(bps.iter().map(|&n| u32::from(n)).sum::<u32>(), 10000);
        rows.push(json!({"day":day,"actor":actor,"influence":r.influence.get(org).copied().unwrap_or(0),
            "control":world.organization_control_bps(org,&actor),"reputation":r.reputation,"exposure":r.exposure,
            "cash":world.ledger.default_account(&actor).unwrap().cash,"ideologies":bps,
            "leader":world.civic_leader(org)==Some(actor.as_str())}));
        if day == 45 || day == 90 { world = assert_restore(&bootstrap, &world); }
        if day < 180 { advance(&mut world, MINUTES_PER_DAY); }
    }
    assert_eq!(world.civic_leader(org), Some(actor.as_str()));
    assert!(world.world_telegraph().query(Default::default()).any(|r|r.actors.contains(&actor) && r.title.contains("当选")));
    assert!(world.publications().any(|p| p.editor == actor && p.issues.iter().any(|i| i.paper_milli > 0)));
    assert!(world.district_ideology_bps(district).unwrap()[3] > initial[3]);
    assert!(world.character_action_records().any(|r| r.actor == npc && r.outcome == ActionOutcome::Succeeded));
    assert!(world.character_action_records().any(|r| r.outcome == ActionOutcome::Failed));
    assert_restore(&bootstrap, &world);
    if let Some(path) = std::env::var_os("WWO_WAVE4_EXPORT") {
        let path = std::path::PathBuf::from(path); std::fs::create_dir_all(&path).unwrap();
        let matrix: Vec<_> = TRAITS.iter().map(|&t| json!({"trait":t,"effects":
            ([ActionKind::Business, ActionKind::Infiltration, ActionKind::Campaign, ActionKind::Press].map(|k| t.effect(k)))})).collect();
        let payload = json!({"schema":1,"days":180,"actor":actor,"npc":npc,"organization":org,"district":district,
            "assumptions":"Game balance assumptions; no injected cash, inventory, influence, traits or forced outcomes.",
            "series":rows,"actions":world.character_action_records().collect::<Vec<_>>(),
            "publications":world.publications().collect::<Vec<_>>(),"trait_matrix":matrix});
        std::fs::write(path.join("wave4_a_metrics.json"), serde_json::to_vec_pretty(&payload).unwrap()).unwrap();
    }
}

#[test]
fn character_publication_pays_the_local_paper_price_and_consumes_stock_once() {
    let mut world = WorldBootstrap::load().unwrap().create("british_isles_1900").unwrap();
    advance(&mut world, MINUTES_PER_DAY);
    let actor = world.player.clone();
    let organization = "organization:civic_uk_tuc";
    world.join_local_association(organization).unwrap();
    let district = world.civic_organization(organization).unwrap().district_id.unwrap();
    let place = world.current_place(&actor).unwrap().to_owned();
    let unit = world.market_unit_at(&place).unwrap().to_owned();
    let center = world.stock_center(&unit, &place);
    // A fixed paper shelf and settled price isolate the print invoice from daily shortages.
    world.macro_economy.set_test_local_inventory(&center, "paper", 1.0);
    world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("paper").unwrap().set_price(2500.);
    let quote = world.retail_quote_at(&unit, &center, "paper", 4).unwrap();
    let paper = world.macro_economy.local[&center].goods["paper"];
    assert_eq!(paper.unit_price(), 2500.);
    let ticks = paper.ask_ticks_at(quote.unit_centimes);
    let expense = crate::formal_household::demand::precise_expense(4, ticks as u64) as i64;
    assert_eq!(quote.amount_centimes, expense);
    assert!(expense > 0);
    let market = world.macro_economy.markets()[&unit].id.clone();
    let national = world.macro_economy.markets()[&unit].commodities["paper"];
    assert_ne!(national.price_centimes, 2500);
    assert_eq!(world.macro_economy.local[&center].goods["paper"].inventory, 1.0);
    let cash = world.balance().unwrap().cash;
    let market_cash = world.ledger.default_account(&market).unwrap().cash;
    let receipts = world.macro_economy.local[&center].receipts_due;
    let minute = world.clock.snapshot().total_minutes;
    let before = world.district_ideology_bps(district).unwrap();
    let publication = Publication { archived: 0, printed: false, settled_through: 0, action_id: 1, editor: actor, organization: organization.into(), place,
        district, ideology: Ideology::Socialist, underground: false, paper_milli: 4,
        founded_minute: minute, next_issue_minute: minute + ISSUE_INTERVAL, closed: false, issues: Vec::new() };
    let mut demand=BTreeMap::new();
    world.character_actions.publications.insert(publication.action_id,publication.clone());
    world.add_press_orders(&mut demand);
    assert_eq!(demand.get(&center),Some(&4));
    world.character_actions.publications.get_mut(&publication.action_id).unwrap().closed=true;
    world.add_press_orders(&mut demand);
    assert_eq!(demand.get(&center),Some(&4));
    world.character_actions.publications.remove(&publication.action_id);
    assert_eq!(world.balance().unwrap().cash,cash);
    let mut issue = PublicationIssue { minute, paper_milli: 0, paid: 0, exposure: 0, shift_bps: 0,
        reason: String::new(), before, after: before };
    world.print_character_issue(&publication, &mut issue).unwrap();
    assert_eq!((issue.paper_milli, issue.paid), (4, expense));
    assert_eq!(world.balance().unwrap().cash, cash - expense);
    assert_eq!(world.ledger.default_account(&market).unwrap().cash, market_cash + expense);
    assert_eq!(world.macro_economy.local[&center].receipts_due, receipts + expense);
    let reference = format!("character-press:{}:{minute}", publication.action_id);
    assert_eq!(world.ledger.posted_amount(&format!("purchase:{reference}"),
        world.balance().unwrap().account_id, world.ledger.default_account(&market).unwrap().account_id,
        "purchase", &reference), Some(expense));
    assert!((world.macro_economy.local[&center].goods["paper"].inventory - 0.996).abs() < 1e-9);
    assert!((world.macro_economy.markets()[&unit].commodities["paper"].inventory - (national.inventory - 0.004)).abs() < 1e-9);
    assert_eq!(world.macro_economy.markets()[&unit].commodities["paper"].price_centimes, national.price_centimes);
    assert!(issue.shift_bps > 0);
    assert_eq!(world.district_ideology_bps(district).unwrap(), issue.after);
}

#[test]
fn london_clandestine_admission_cannot_register_a_second_membership() {
    use crate::formal_bootstrap::market_party::OrgId;
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let actor = world.player.clone();
    let org = "organization:civic_uk_tuc";
    let id = OrgId::new(org).unwrap();
    assert!(world.can_join_local_association(org));
    complete_eventually(&mut world, &actor, CharacterAction::Join { organization: org.into(), covert: true });
    assert!(world.council_member(&id, &actor));
    assert!(!world.organization_has_member(org, &actor));
    assert!(!world.can_join_local_association(org));
    assert!(world.join_local_association(org).is_err());
    assert!(world.can_leave_association(org));
    let mut restored = assert_restore(&bootstrap, &world);
    assert!(restored.council_member(&id, &actor));
    assert!(!restored.can_join_local_association(org));
    assert!(!restored.org_can_operate(org, &actor));
    let resources = restored.character_resources(&actor).unwrap();
    restored.leave_local_association(org).unwrap();
    assert!(restored.leave_local_association(org).is_err());
    let mut exited = assert_restore(&bootstrap, &restored);
    assert_eq!(exited.character_resources(&actor).unwrap(), resources);
    assert!(!exited.council_member(&id, &actor));
    assert!(!exited.can_leave_association(org));
    assert!(exited.can_join_local_association(org));
    exited.join_local_association(org).unwrap();
    assert!(assert_restore(&bootstrap, &exited).organization_has_member(org, &actor));
}

#[test]
fn character_actions_clandestine_press_stops_without_money_and_replays_minute_boundaries() {
    use crate::formal_bootstrap::{council::{Directory, Request}, market_party::OrgId};
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("russian_empire").unwrap();
    let actor = world.player.clone();
    let org = "organization:civic_ru_struggle";
    let id = OrgId::new(org).unwrap();
    assert_eq!(world.organization_directory_access(org), 0);
    assert!(!world.council_directory(Directory::Here).contains(&id));
    assert!(world.council_partners(&id, 0, &Request::Representation).is_empty());
    assert!(!world.can_join_local_association(org));
    assert!(world.quote_character_action(&actor, &CharacterAction::Join { organization: org.into(), covert: false }).is_err());
    complete_eventually(&mut world, &actor, CharacterAction::Train { trait_id: CharacterTrait::UndergroundCourier });
    let join = CharacterAction::Join { organization: org.into(), covert: true };
    let quote = world.quote_character_action(&actor, &join).unwrap();
    assert_eq!((quote.duration_minutes, quote.fee, quote.exposure), (7560, 18, 440));
    complete_eventually(&mut world, &actor, join);
    assert!(world.character_is_member(org, &actor));
    assert!(!world.organization_has_member(org, &actor), "infiltration must not expose public membership");
    assert_eq!(world.organization_directory_access(org), 100);
    assert!(world.council_member(&id, &actor));
    assert!(!world.represents_faction(&id, 0, &actor));
    assert!(!world.represents_faction(&id, 1, &actor));
    assert!(!world.org_can_operate(org, &actor));
    assert!(!world.can_join_local_association(org));
    let district = world.civic_organization(org).unwrap().district_id.unwrap();
    let mut press = CharacterAction::FoundPress { organization: org.into(), district, ideology: Ideology::Socialist, underground: false, paper_milli: 100 };
    assert!(world.quote_character_action(&actor, &press).is_err());
    if let CharacterAction::FoundPress { underground, .. } = &mut press { *underground = true; }
    let id = complete_eventually(&mut world, &actor, press);
    let before = world.district_ideology_bps(district).unwrap();
    advance(&mut world, ISSUE_INTERVAL - 60);
    let place = &world.character_actions.publications[&id].place;
    let unit = world.market_unit_at(place).unwrap().to_owned();
    let center = world.stock_center(&unit, place);
    let cash = world.ledger.default_account(&actor).unwrap().available;
    let account = world.ledger.default_account(&actor).unwrap().account_id.to_owned();
    let minute = world.clock.snapshot().total_minutes;
    world.ledger.transfer("test-pay-existing-cash", &account, SERVICE_ACCOUNT, cash, minute, "service_fee", "test-expense").unwrap();
    assert_eq!(world.ledger.default_account(&actor).unwrap().available, 0);
    let mut fine = assert_restore(&bootstrap, &world);
    advance(&mut world, 60);
    for _ in 0..60 { advance(&mut fine, 1); }
    assert!(world.snapshot() == fine.snapshot(), "minute and bulk advancement must settle the same issue once");
    let issue = &world.character_actions.publications[&id].issues[0];
    assert_eq!((issue.paper_milli, issue.paid, issue.exposure, issue.shift_bps), (0, 0, 0, 0));
    assert!(world.ledger.payment(&format!("purchase:character-press:{id}:{}", issue.minute)).is_none());
    assert_eq!(world.district_ideology_bps(district).unwrap(), before);
    world = assert_restore(&bootstrap, &world);
    // Return an actual earlier payment; this creates no new money.
    world.ledger.transfer("test-refund-existing-cash", SERVICE_ACCOUNT, &account, cash,
        world.clock.snapshot().total_minutes, "service_fee", "test-refund").unwrap();
    let refunded = world.ledger.default_account(&actor).unwrap().available;
    advance(&mut world, ISSUE_INTERVAL - 1);
    let stock = world.macro_economy.local[&center].goods["paper"].inventory;
    let price = world.local_market_quote(&unit, &center, "paper").unwrap().unit_centimes;
    let quote = world.retail_quote_at(&unit, &center, "paper", 100);
    let available = world.ledger.default_account(&actor).unwrap().available;
    let bill = if stock < 0.1 {
        assert!(quote.is_err());
        None
    } else {
        Some(quote.unwrap().amount_centimes)
    };
    let prior = world.district_ideology_bps(district).unwrap();
    advance(&mut world, 1);
    let issue = &world.character_actions.publications[&id].issues[1];
    eprintln!("俄国地下报第二期 {center} 纸库存 {stock}，需 0.1，单价 {price}，应付 {bill:?}，退款 {cash}，退后可用 {refunded}，印前可用 {available}，结果 {}", issue.reason);
    let (printed, invoice) = if let Some(amount) = bill.filter(|&cost| cost <= available) {
        (1, amount)
    } else {
        let reason = if bill.is_none() { "市场现货不足" } else { "insufficient funds" };
        assert!(issue.reason.contains(reason), "{}", issue.reason);
        assert_eq!((issue.paper_milli, issue.paid, issue.exposure, issue.shift_bps), (0, 0, 0, 0));
        assert_eq!((issue.before, issue.after), (prior, prior));
        assert_eq!(world.district_ideology_bps(district).unwrap(), prior);
        assert!(world.ledger.payment(&format!("purchase:character-press:{id}:{}", issue.minute)).is_none());
        assert!(!world.world_telegraph().query(Default::default()).any(|r| r.source_id == format!("underground-press:{id}")));
        world = assert_restore(&bootstrap, &world);
        advance(&mut world, ISSUE_INTERVAL - 1);
        // Only the third issue can receive a test delivery. Keep the market's
        // current price and use existing stock whenever it covers this run.
        let stock = world.macro_economy.local[&center].goods["paper"].inventory;
        if stock < 0.1 {
            world.macro_economy.set_test_local_inventory(&center, "paper", 0.1);
        }
        let amount = world.retail_quote_at(&unit, &center, "paper", 100).unwrap().amount_centimes;
        let shortfall = (amount - world.ledger.default_account(&actor).unwrap().available).max(0);
        eprintln!("俄国地下报第三期 原库存 {stock}，补纸 {}，应付 {amount}，订户补款 {shortfall}", (0.1 - stock).max(0.));
        if shortfall > 0 {
            let sponsor = world.ledger.cash_accounts().find(|&(payer, role, balance)|
                role == "personal_cash" && payer != account.as_str() && balance >= shortfall
                    && world.ledger.registered_account_owner(payer).and_then(|p| world.ledger.default_account(p))
                        .is_some_and(|a| a.account_id == payer && a.available >= shortfall))
                .expect("no funded subscriber for the paper shortfall").0.to_owned();
            world.ledger.transfer("test-press-subscription", &sponsor, &account, shortfall,
                world.clock.snapshot().total_minutes, "service_fee", "test-press-subscription").unwrap();
        }
        assert!(world.ledger.default_account(&actor).unwrap().available >= amount);
        advance(&mut world, 1);
        (2, amount)
    };
    let issue = &world.character_actions.publications[&id].issues[printed];
    assert_eq!((issue.paper_milli, issue.shift_bps), (100, 60));
    assert_eq!(issue.paid, invoice);
    let reference = format!("character-press:{id}:{}", issue.minute);
    let market = &world.macro_economy.markets()[&unit].id;
    assert!(world.ledger.has_payment(&format!("purchase:{reference}"), &account,
        &crate::formal_ledger::Ledger::market_account_id(market), invoice, "purchase", &reference));
    assert_eq!(world.world_telegraph().query(Default::default()).filter(|r|r.source_id==format!("underground-press:{id}")).count(),1);
    assert!(issue.paid > 0);
    assert_eq!(issue.after.iter().map(|&n| u32::from(n)).sum::<u32>(), 10000);
    assert_restore(&bootstrap, &world);
    let mut corrupt = world.snapshot();
    corrupt["character_actions"]["publications"][id.to_string()]["issues"][printed]["paid"] = json!(0);
    assert!(bootstrap.restore_native(serde_json::from_value(corrupt).unwrap()).is_err());
    advance(&mut world, 35 * MINUTES_PER_DAY);
    let paper = &world.character_actions.publications[&id];
    assert!(paper.archived >= 2 && paper.issues.len() <= 5);
    assert_restore(&bootstrap, &world);
}

#[test]
fn character_actions_trait_modifiers_have_independent_expected_terms() {
    let order = CharacterAction::FoundWorkshop { name: "Atelier".into(), recipe: "bakery".into(), capital: 100 };
    let plain = ActionQuote::for_traits(&order, &CharacterResources::default());
    assert_eq!((plain.duration_minutes, plain.fee, plain.success_bps), (20160, 50, 7500));
    let broker = CharacterResources { traits: BTreeSet::from([CharacterTrait::FinancialBroker]), ..Default::default() };
    let quote = ActionQuote::for_traits(&order, &broker);
    assert_eq!((quote.duration_minutes, quote.fee, quote.exposure, quote.success_bps), (15120, 35, 90, 9300));
    let campaign = CharacterAction::Campaign { organization: "organization:civic_fr_cgt".into() };
    let orator = CharacterResources { traits: BTreeSet::from([CharacterTrait::Orator]), ..Default::default() };
    let quote = ActionQuote::for_traits(&campaign, &orator);
    assert_eq!((quote.duration_minutes, quote.fee, quote.exposure, quote.success_bps), (16128, 30, 270, 7600));
}

#[test]
fn character_actions_existing_enterprise_requires_owner_consent_and_restores_capital() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("german_empire").unwrap();
    let investor = world.player.clone();
    let org = "organization:opening_berlin_merchant";
    let owner = world.organization(org).unwrap().principal().unwrap().to_owned();
    assert!(world.offer_character_equity(&investor, &owner, org, 100, 6000).is_err());
    let offer = world.offer_character_equity(&owner, &investor, org, 100, 6000).unwrap();
    let id = complete_eventually(&mut world, &investor, CharacterAction::Invest { offer });
    assert!(world.org_can_operate(org, &investor));
    assert!(!world.org_can_operate(org, &owner));
    assert!(world.start_character_action(&investor, CharacterAction::Invest { offer }).is_err());
    assert_eq!(world.enterprise_equity(org).unwrap().shares, BTreeMap::from([(owner, 4000), (investor, 6000)]));
    assert_eq!(world.character_action(id).unwrap().quote.capital, 100);
    assert_restore(&bootstrap, &world);
}

#[test]
fn character_actions_npc_death_cancels_work_and_releases_reserved_capital() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("country_fra").unwrap();
    let npc = "person:formal_generated_british_isles_1900_0001";
    let account = world.ledger.default_account(npc).unwrap().account_id.to_owned();
    let counter = |w: &InitialWorld| w.ledger.counter_holds().filter(|(_,p,_)| *p == account.as_str())
        .map(|(id,_,amount)| (id.to_owned(), amount)).collect::<Vec<_>>();
    let opening = counter(&world);
    assert_eq!(opening.len(), 1, "expected this customer's existing counter order");
    let prior = opening[0].1;
    assert!(prior > 0);
    assert_eq!(world.ledger.default_account(npc).unwrap().reserved, prior);
    let id = world.start_character_action(npc, CharacterAction::FoundWorkshop { name: "London workshop".into(), recipe: "bakery".into(), capital: 100 }).unwrap();
    advance(&mut world, 37);
    let action = world.character_action(id).unwrap().hold();
    assert!(world.ledger.character_action_holds().any(|(k,p,n)| k == action && p == account && n == 100));
    assert_eq!(counter(&world), opening);
    assert_eq!(world.ledger.default_account(npc).unwrap().reserved, prior + 100);
    let character = crate::formal_character::political_death(&world.player, &world.identities,
        world.character.day, &world.character, npc, "regression: named casualty").unwrap();
    world.settle_person_death(npc, 37).unwrap();
    world.character = character;
    assert_eq!(world.character_action(id).unwrap().outcome, ActionOutcome::Cancelled);
    assert_eq!(world.character_action(id).unwrap().completed_minute, Some(37));
    assert!(!world.ledger.character_action_holds().any(|(k,_,_)| k == action));
    assert_eq!(counter(&world), opening);
    assert_eq!(world.ledger.default_account(npc).unwrap().reserved, prior);
    assert!(world.next_character_action_minute().is_none());
    assert_restore(&bootstrap, &world);
}
