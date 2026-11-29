use super::*;
use crate::{
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind},
        WorldBootstrap,
    },
    transport::TransportMode,
};

const LONDON: &str = "british_isles_1900";
const FRANCE: &str = "country_fra";
const UK_GOVERNMENT: &str = "organization:gov_british_isles_1900";
const FRENCH_GOVERNMENT: &str = "organization:gov_country_fra";
const SHOP: &str = "organization:opening_london_merchant";
const COMPANY: &str = "firm:opening_london_merchant";
const GOOD: &str = "kerosene";
const QUANTITY: i64 = 100;

fn restore(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
    bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap()
}

fn advance_to(world: &mut InitialWorld, minute: i64) {
    let elapsed = minute - world.clock.snapshot().total_minutes;
    world.advance_migrated_domains(elapsed, &BTreeMap::new()).unwrap();
}

fn restriction(world: &mut InitialWorld, issuer: &str, target: &str, treaty: TreatyKind, end: bool) {
    world.apply_diplomatic_order(DiplomaticOrder {
        id: format!("freight_policy_test_{}", world.diplomatic_events().len()),
        issuer: issuer.into(),
        counterparty: target.into(),
        decision: if end { DiplomaticAction::Terminate { treaty } }
            else { DiplomaticAction::Conclude { treaty, until_day: None } },
    }).unwrap();
}

fn london_lot(bootstrap: &WorldBootstrap, company: bool) -> (InitialWorld, u64) {
    let mut world = bootstrap.create(LONDON).unwrap();
    let id = if company {
        world.accept_organization_partnership(SHOP).unwrap();
        // The opening partnership capital pays one clerk shift. Transfer a
        // fixed amount of the player's existing cash to buy this fixed lot.
        world.contribute_to_business(SHOP, 100).unwrap();
        let (quantity, price, _) = world.organization_freight_offer(SHOP, GOOD, Some(QUANTITY)).unwrap();
        assert_eq!(quantity, QUANTITY);
        world.buy_organization_freight(SHOP, GOOD, quantity, price).unwrap()
    } else {
        let price = world.macro_economy.markets()[LONDON].commodities[GOOD].price_centimes;
        world.buy_freight(GOOD, QUANTITY, price).unwrap()
    };
    assert_eq!(world.freight.lots[&id].owner(), if company { COMPANY } else { &world.player });
    (world, id)
}

fn funded_plan(world: &mut InitialWorld, id: u64, destination: &str) -> Plan {
    let plan = world.quote_freight(id, destination, ModeSet::ALL).unwrap();
    let owner = world.freight.lots[&id].owner();
    let available = world.ledger.default_account(owner).unwrap().available;
    if owner == COMPANY && available < plan.fare_centimes() {
        world.contribute_to_business(SHOP, plan.fare_centimes() - available).unwrap();
    }
    assert!(world.ledger.default_account(world.freight.lots[&id].owner()).unwrap().available >= plan.fare_centimes());
    plan
}

fn owner_cash(world: &InitialWorld, id: u64) -> i64 {
    world.ledger.default_account(world.freight.lots[&id].owner()).unwrap().cash
}

#[test]
fn freight_boston_alias_dispatches_and_restores_without_relaxing_the_saved_chain() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let prologue = wwo_character_core::Prologue {
        age: 20,
        family: wwo_character_core::Family::Ordinary,
        education: wwo_character_core::Education::HomeWork,
        youth: wwo_character_core::Youth::Labor,
        temperament: wwo_character_core::Temperament::Practice,
    };
    let mut world = bootstrap.create_at_with_prologue("united_states_1900", "place:boston", prologue, None).unwrap();
    assert_eq!(world.player_current_place(), Some("place:boston"));
    let price = world.macro_economy.markets()["united_states_1900"].commodities["potatoes"].price_centimes;
    let id = world.buy_freight("potatoes", 1000, price).unwrap();
    let plan = world.quote_freight(id, "place:new_york", ModeSet::ALL).unwrap();
    assert_eq!(plan.route().from, "hub:united_states_1900:boston");
    let destination = plan.route().to.clone();
    let arrival = plan.arrival_minute();
    let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
    let mut world = restore(&bootstrap, &world);
    assert_eq!(world.freight.lots[&id].origin, "place:boston");
    assert_eq!(world.freight.lots[&id].state, FreightState::InTransit {
        reservation_id: reservation, destination: destination.clone(),
    });
    advance_to(&mut world, arrival);
    let mut world = restore(&bootstrap, &world);
    assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination: destination.clone() });
    assert_eq!(world.quote_freight(id, "place:boston", ModeSet::ALL).unwrap().route().from, destination);

    // The reservation has already been retired: the dispatch history itself must
    // reject a different, otherwise valid origin, rather than relying on its plan.
    let wrong_hub = world.transport.network().nodes().find(|node| node.id.starts_with("hub:")
        && node.id != "hub:united_states_1900:boston" && node.id != destination).unwrap().id.clone();
    let mut save = world.snapshot();
    save["freight"]["lots"][id.to_string()]["dispatches"][0]["from"] = wrong_hub.into();
    assert!(bootstrap.restore_native(serde_json::from_value(save).unwrap()).is_err());
}

#[test]
fn personal_and_company_freight_reject_restricted_quotes_and_previously_open_quotes_atomically() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for company in [false, true] {
        for treaty in [TreatyKind::Embargo, TreatyKind::Blockade] {
            let (mut world, id) = london_lot(&bootstrap, company);
            let plan = funded_plan(&mut world, id, "place:paris");
            assert!(plan.route().legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
            restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, treaty, false);
            let cash = owner_cash(&world, id);
            let reservations: Vec<_> = world.transport.reservation_ids().collect();
            let lot = serde_json::to_value(&world.freight.lots[&id]).unwrap();
            assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_err(), "{company} {treaty:?}");
            assert!(world.dispatch_quoted_freight(id, plan).is_err(), "{company} {treaty:?}");
            assert_eq!(owner_cash(&world, id), cash);
            assert_eq!(world.transport.reservation_ids().collect::<Vec<_>>(), reservations);
            assert_eq!(serde_json::to_value(&world.freight.lots[&id]).unwrap(), lot);
            let mut world = restore(&bootstrap, &world);
            restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, treaty, true);
            assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_ok());
        }
    }
}

#[test]
fn personal_and_company_freight_are_intercepted_and_refunded_once_before_resuming() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for company in [false, true] {
        for treaty in [TreatyKind::Embargo, TreatyKind::Blockade] {
            let (mut world, id) = london_lot(&bootstrap, company);
            let plan = funded_plan(&mut world, id, "place:paris");
            assert!(plan.route().legs.len() > 1);
            assert!(plan.route().legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
            let first_stop = plan.route().legs[0].to.clone();
            let first_arrival = plan.first_departure_minute() + i64::from(plan.route().legs[0].profile.travel_minutes);
            let fare = plan.fare_centimes();
            let cash = owner_cash(&world, id);
            let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
            assert!(world.transport.moving(reservation));
            restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, treaty, false);
            advance_to(&mut world, first_arrival);
            let lot = &world.freight.lots[&id];
            assert_eq!(lot.state, FreightState::Interrupted { place: first_stop.clone() }, "{company} {treaty:?}");
            assert_eq!(lot.quantity_milli, QUANTITY);
            let refund = lot.dispatches.last().unwrap().refund_centimes;
            assert!(refund > 0 && refund < fare);
            assert_eq!(owner_cash(&world, id), cash - fare + refund);
            assert!(world.transport.plan(reservation).is_none());
            world.settle_freight().unwrap();
            assert_eq!(owner_cash(&world, id), cash - fare + refund);
            let mut world = restore(&bootstrap, &world);
            assert_eq!(world.freight.lots[&id].state, FreightState::Interrupted { place: first_stop });
            assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_err());
            restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, treaty, true);
            let onward = funded_plan(&mut world, id, "place:paris");
            let arrival = onward.arrival_minute();
            world.dispatch_quoted_freight(id, onward).unwrap();
            let mut world = restore(&bootstrap, &world);
            advance_to(&mut world, arrival);
            let world = restore(&bootstrap, &world);
            assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination: "place:paris".into() });
            assert_eq!(world.freight.lots[&id].quantity_milli, QUANTITY);
            assert_eq!(world.freight.lots.len(), 1);
        }
    }
}

#[test]
fn last_sea_leg_restrictions_keep_arrived_cargo_pending_through_restore_until_lifted() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for treaty in [TreatyKind::Embargo, TreatyKind::Blockade] {
        let (mut world, id) = london_lot(&bootstrap, false);
        let plan = funded_plan(&mut world, id, "place:port_le_havre");
        assert_eq!(plan.route().legs.last().unwrap().mode, TransportMode::Shipping);
        let arrival = plan.arrival_minute();
        let destination = plan.route().to.clone();
        let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
        advance_to(&mut world, arrival - 1);
        assert!(world.transport.moving(reservation));
        assert_eq!(world.transport.remaining_modes(reservation).collect::<Vec<_>>(), [TransportMode::Shipping]);
        restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, treaty, false);
        advance_to(&mut world, arrival);
        assert_eq!(world.transport.completed(reservation), Some(destination.as_str()));
        assert_eq!(world.freight.lots[&id].state, FreightState::InTransit {
            reservation_id: reservation, destination: destination.clone(),
        }, "{treaty:?}");
        assert_eq!(world.freight.lots[&id].quantity_milli, QUANTITY);
        assert_eq!(world.freight.lots[&id].dispatches.last().unwrap().refund_centimes, 0);
        let mut world = restore(&bootstrap, &world);
        let cash = owner_cash(&world, id);
        let stock = world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory;
        assert!(world.freight_sale_quote(id).is_err());
        assert!(world.sell_freight(id, 1).is_err());
        assert_eq!(owner_cash(&world, id), cash);
        assert_eq!(world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory, stock);
        restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, treaty, true);
        assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination });
        assert!(world.transport.plan(reservation).is_none());
        assert_eq!(owner_cash(&world, id), cash);
        assert_eq!(world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory, stock);
        let world = restore(&bootstrap, &world);
        assert_eq!(world.freight.lots[&id].quantity_milli, QUANTITY);
    }
}

#[test]
fn blockade_does_not_retroactively_hold_a_sea_leg_that_finished_before_the_restriction() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let (mut world, id) = london_lot(&bootstrap, false);
    let plan = funded_plan(&mut world, id, "place:paris");
    assert!(plan.route().legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
    let final_mode = plan.route().legs.last().unwrap().mode;
    assert_ne!(final_mode, TransportMode::Shipping);
    let arrival = plan.arrival_minute();
    let destination = plan.route().to.clone();
    let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
    advance_to(&mut world, arrival - 1);
    assert!(world.transport.moving(reservation));
    assert_eq!(world.transport.remaining_modes(reservation).collect::<Vec<_>>(), [final_mode]);

    // This lot has already crossed the sea. Like aggregate shipments, only its
    // remaining modes are subject to the newly imposed maritime restriction.
    restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Blockade, false);
    advance_to(&mut world, arrival);
    assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination: destination.clone() });
    assert!(world.transport.plan(reservation).is_none());
    let world = restore(&bootstrap, &world);
    assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination });
    assert_eq!(world.freight.lots[&id].quantity_milli, QUANTITY);
}

#[test]
fn embargo_blocks_sale_of_delivered_personal_and_company_goods_without_losing_ownership() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for company in [false, true] {
        let (mut world, id) = london_lot(&bootstrap, company);
        let plan = funded_plan(&mut world, id, "place:paris");
        let arrival = plan.arrival_minute();
        world.dispatch_quoted_freight(id, plan).unwrap();
        advance_to(&mut world, arrival);
        assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination: "place:paris".into() });
        // Give the buyer a real source of money if intervening production spent
        // its reserve. A policy rejection must not merely be an unfunded bid.
        let center = world.stock_center(FRANCE, "place:paris");
        let bid = world.freight_bid_at(FRANCE, &center, GOOD, QUANTITY).unwrap();
        let funding = (bid.amount_centimes - world.macro_economy.bid_budget(FRANCE, GOOD, &world.ledger)).max(0);
        if funding > 0 {
            let market = world.macro_economy.markets()[FRANCE].id.clone();
            world.ledger.ensure_market_seller(&market).unwrap();
            let from = world.balance().unwrap().account_id.to_owned();
            let to = world.ledger.default_account(&market).unwrap().account_id.to_owned();
            world.ledger.transfer("fixture:freight_policy_buyer", &from, &to, funding,
                world.clock.snapshot().total_minutes, "loan_issue", "fixture:freight_policy_buyer").unwrap();
        }
        let (price, _) = world.freight_sale_quote(id).unwrap();
        restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, false);
        let cash = owner_cash(&world, id);
        let stock = world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory;
        let market = world.macro_economy.markets()[FRANCE].id.clone();
        let buyer_cash = world.ledger.market_cash(&market);
        assert!(world.freight_sale_quote(id).is_err());
        assert!(world.sell_freight(id, price).is_err());
        assert_eq!(owner_cash(&world, id), cash);
        assert_eq!(world.ledger.market_cash(&market), buyer_cash);
        assert_eq!(world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory, stock);
        assert_eq!(world.freight.lots[&id].quantity_milli, QUANTITY);
        assert!(matches!(world.freight.lots[&id].state, FreightState::Delivered { .. }));
        let mut world = restore(&bootstrap, &world);
        assert!(world.sell_freight(id, price).is_err());
        restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, true);
        let (price, revenue) = world.freight_sale_quote(id).unwrap();
        world.sell_freight(id, price).unwrap();
        assert_eq!(owner_cash(&world, id), cash + revenue);
        assert!((world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory - stock - 0.1).abs() < 0.000001);
        assert!(matches!(world.freight.lots[&id].state, FreightState::Sold { .. }));
        // A later restriction must not invalidate an already settled historical sale.
        restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, false);
        let world = restore(&bootstrap, &world);
        assert!(matches!(world.freight.lots[&id].state, FreightState::Sold { .. }));
    }
}

#[test]
fn blockade_keeps_non_maritime_freight_open() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(FRANCE).unwrap();
    let price = world.macro_economy.markets()[FRANCE].commodities["potatoes"].price_centimes;
    let id = world.buy_freight("potatoes", 1000, price).unwrap();
    restriction(&mut world, FRENCH_GOVERNMENT, "organization:gov_kingdom_of_belgium", TreatyKind::Blockade, false);
    let plan = world.quote_freight(id, "place:brussels", ModeSet::ALL).unwrap();
    assert!(!plan.route().legs.is_empty());
    assert!(plan.route().legs.iter().all(|leg| leg.mode != TransportMode::Shipping));
    let destination = plan.route().to.clone();
    let arrival = plan.arrival_minute();
    world.dispatch_quoted_freight(id, plan).unwrap();
    advance_to(&mut world, arrival);
    let world = restore(&bootstrap, &world);
    assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination });
}

#[test]
fn forwarding_through_a_third_country_does_not_erase_either_sources_restrictions() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let (mut world, id) = london_lot(&bootstrap, false);
    let plan = funded_plan(&mut world, id, "place:brussels");
    let arrival = plan.arrival_minute();
    world.dispatch_quoted_freight(id, plan).unwrap();
    advance_to(&mut world, arrival);
    let mut world = restore(&bootstrap, &world);
    assert_eq!(world.freight.lots[&id].origin, "place:london");
    let location = world.freight.lots[&id].delivery().unwrap().to_owned();
    assert_eq!(world.market_unit_at(&location), Some("kingdom_of_belgium"));
    assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_ok());

    // The original UK goods remain subject to the UK restriction even though
    // the new trip starts from Belgium, whose exports to France are still open.
    restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, false);
    assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_err());
    restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, true);
    assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_ok());

    // The current dispatching government's restriction also applies; the
    // preserved UK purchase origin must not bypass Belgium's export decision.
    restriction(&mut world, "organization:gov_kingdom_of_belgium", FRENCH_GOVERNMENT, TreatyKind::Embargo, false);
    assert!(world.quote_freight(id, "place:paris", ModeSet::ALL).is_err());
    assert_eq!(world.freight.lots[&id].quantity_milli, QUANTITY);
}
