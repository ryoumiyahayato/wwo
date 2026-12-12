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
const BELGIAN_GOVERNMENT: &str = "organization:gov_kingdom_of_belgium";
const US_GOVERNMENT: &str = "organization:gov_united_states_1900";
const FRENCH_ATLANTIC: &str = "fleet:french_atlantic";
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
        let price = world.quote_stock(GOOD, QUANTITY).unwrap().unit_centimes;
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

fn station_french_fleet(world: &mut InitialWorld, route: &str, zone: &str, target: &str) {
    world.deploy_naval_fleet(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, route, zone).unwrap();
    let arrival = world.naval_fleets()[FRENCH_ATLANTIC].voyage.as_ref().unwrap().arrival_day;
    advance_to(world, arrival * 1440);
    world.apply_diplomatic_order(DiplomaticOrder {
        id: format!("freight_naval_war_{}", world.diplomatic_events().len()),
        issuer: FRENCH_GOVERNMENT.into(),
        counterparty: target.into(),
        decision: DiplomaticAction::DeclareWar,
    }).unwrap();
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
    let price = world.quote_stock("potatoes", 1000).unwrap().unit_centimes;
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
        for treaty in [TreatyKind::Embargo] {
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
        for treaty in [TreatyKind::Embargo] {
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
fn carrier_settlement_waits_for_acceptance_when_delivery_at_the_port_is_refused() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let (mut world, id) = london_lot(&bootstrap, false);
    let plan = funded_plan(&mut world, id, "place:port_le_havre");
    let arrival = plan.arrival_minute();
    let account = world.ledger.default_account(COMPANY).unwrap().account_id.to_owned();
    let reservation = world.dispatch_quoted_freight(id, plan.with_carrier_account(&account)).unwrap();
    let credit = format!("transport:carrier:{reservation}");
    advance_to(&mut world, arrival - 1);
    restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, false);
    advance_to(&mut world, arrival);
    assert!(world.transport.completed(reservation).is_some());
    assert!(world.ledger.payment(&credit).is_none());
    let mut world = restore(&bootstrap, &world);
    assert!(world.sell_freight(id, 1).is_err());
    world.settle_freight().unwrap();
    assert!(world.ledger.payment(&credit).is_none());

    restriction(&mut world, UK_GOVERNMENT, FRENCH_GOVERNMENT, TreatyKind::Embargo, true);
    assert!(matches!(world.freight.lots[&id].state, FreightState::Delivered { .. }));
    let paid = world.ledger.payment(&format!("transport:fare:{reservation}")).unwrap().amount;
    assert!(world.ledger.has_payment(&credit, TRANSPORT_ACCOUNT, &account, paid,
        "freight", &format!("transport:{reservation}")));
}

#[test]
fn last_sea_leg_restrictions_keep_arrived_cargo_pending_through_restore_until_lifted() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for treaty in [TreatyKind::Embargo] {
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
    station_french_fleet(&mut world, "shipping_channel", "channel", UK_GOVERNMENT);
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
    world.set_naval_blockade(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, Some(UK_GOVERNMENT)).unwrap();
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
    // A war can separately embargo the belligerents' trade. Neutral cargo
    // must still reach the blockaded country through a non-maritime route.
    let mut world = bootstrap.create("grand_duchy_of_luxembourg").unwrap();
    let price = world.quote_stock("potatoes", 1000).unwrap().unit_centimes;
    let id = world.buy_freight("potatoes", 1000, price).unwrap();
    assert_eq!(world.market_unit_at(&world.freight.lots[&id].origin), Some("kingdom_of_luxembourg"));
    station_french_fleet(&mut world, "shipping_channel", "channel", BELGIAN_GOVERNMENT);
    world.set_naval_blockade(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, Some(BELGIAN_GOVERNMENT)).unwrap();
    restriction(&mut world, FRENCH_GOVERNMENT, BELGIAN_GOVERNMENT, TreatyKind::Embargo, false);
    assert!(!world.naval_segment_open(BELGIAN_GOVERNMENT, "shipping_channel"));
    // A zone blockade permits unblocked sea routes too. Ask explicitly for
    // non-maritime carriage to prove that the land alternative stays usable.
    let plan = world.quote_freight(id, "place:brussels",
        ModeSet::ALL.without(TransportMode::Shipping)).unwrap();
    assert!(!plan.route().legs.is_empty());
    assert!(plan.route().legs.iter().all(|leg| leg.mode != TransportMode::Shipping));
    let destination = plan.route().to.clone();
    let arrival = plan.arrival_minute();
    world.dispatch_quoted_freight(id, plan).unwrap();
    advance_to(&mut world, arrival);
    let world = restore(&bootstrap, &world);
    assert_eq!(world.freight.lots[&id].state, FreightState::Delivered { destination });
    assert!(!world.naval_segment_open(BELGIAN_GOVERNMENT, "shipping_channel"));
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

#[test]
fn peaceful_fleetless_treaties_cannot_block_shipping_and_old_blockade_journals_are_inert() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("kingdom_of_belgium").unwrap();
    assert!(world.naval_fleets().values().all(|f| f.government != BELGIAN_GOVERNMENT));
    assert_eq!(world.bilateral_relation(BELGIAN_GOVERNMENT, US_GOVERNMENT).unwrap().conflict,
        crate::formal_bootstrap::organization_diplomacy::Conflict::Peace);
    let order = DiplomaticOrder {
        id: "fleetless_paper_blockade".into(),
        issuer: BELGIAN_GOVERNMENT.into(),
        counterparty: US_GOVERNMENT.into(),
        decision: DiplomaticAction::Conclude { treaty: TreatyKind::Blockade, until_day: None },
    };
    let before = world.snapshot();
    assert!(world.apply_diplomatic_order(order.clone()).is_err());
    assert_eq!(world.snapshot(), before);

    // Construct the old, valid journal wire format without reopening the retired
    // public command. Economic embargoes remain a separate, enforceable policy.
    let mut embargo = order.clone();
    embargo.decision = DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, until_day: None };
    world.apply_diplomatic_order(embargo).unwrap();
    assert!(world.trade_restrictions(BELGIAN_GOVERNMENT, US_GOVERNMENT).unwrap().embargo);
    let mut old = world.snapshot();
    old["diplomacy"].as_array_mut().unwrap().last_mut().unwrap()["order"]["decision"]["treaty"] = "blockade".into();
    let mut world = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();
    assert!(!world.trade_restrictions(BELGIAN_GOVERNMENT, US_GOVERNMENT).unwrap().embargo);
    assert!(!world.transport.network().has_sea_blockade(US_GOVERNMENT));
    assert_eq!(world.trade_policy().modes("water:antwerp", "place:port_new_york", None), Some(ModeSet::ALL));
    assert!(world.transport.quote_service("water:antwerp", "place:port_new_york",
        ModeSet::only(TransportMode::Shipping), 1, 0, Traffic::PlayerFreight).is_ok());
    let before = world.snapshot();
    world.apply_diplomatic_order(order).unwrap(); // Historical replay stays idempotent.
    assert_eq!(world.snapshot(), before);
    world.apply_diplomatic_order(DiplomaticOrder {
        id: "trade_after_legacy_blockade".into(),
        issuer: BELGIAN_GOVERNMENT.into(),
        counterparty: US_GOVERNMENT.into(),
        decision: DiplomaticAction::Conclude { treaty: TreatyKind::TradeAgreement, until_day: None },
    }).unwrap();
    let world = restore(&bootstrap, &world);
    assert!(world.bilateral_relation(BELGIAN_GOVERNMENT, US_GOVERNMENT).unwrap().treaties
        .iter().any(|t| t.kind == TreatyKind::TradeAgreement));
}

#[test]
fn real_fleet_blockade_follows_personal_and_company_origins_through_antwerp_and_native_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let shipping = ModeSet::only(TransportMode::Shipping);
    for company in [false, true] {
        let (mut world, id) = london_lot(&bootstrap, company);
        let first = funded_plan(&mut world, id, "water:antwerp");
        let arrival = first.arrival_minute();
        world.dispatch_quoted_freight(id, first).unwrap();
        advance_to(&mut world, arrival);
        let mut world = restore(&bootstrap, &world);
        assert_eq!(world.freight.lots[&id].origin, "place:london");
        assert_eq!(world.freight.lots[&id].delivery().unwrap(), "water:antwerp");
        station_french_fleet(&mut world, "sea:001", "north_atlantic", UK_GOVERNMENT);

        let onward = world.quote_freight(id, "place:port_new_york", shipping).unwrap();
        assert_eq!(onward.naval_origin(), "place:london");
        assert!(onward.route().legs.iter().any(|leg| leg.segment_id == "sea:036"));
        let load = onward.load_units();
        world.set_naval_blockade(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, Some(UK_GOVERNMENT)).unwrap();
        assert!(!world.naval_segment_open(UK_GOVERNMENT, "sea:036"));
        assert!(world.naval_segment_open(BELGIAN_GOVERNMENT, "sea:036"));
        let before = world.snapshot();
        assert!(world.quote_freight(id, "place:port_new_york", shipping).is_err());
        assert!(world.dispatch_quoted_freight(id, onward).is_err());
        assert_eq!(world.snapshot(), before);

        // A neutral Belgian shipment is legal, but that quote cannot be attached
        // to the existing British lot to erase its purchase origin at booking.
        let now = world.clock.snapshot().total_minutes;
        let neutral = world.transport.quote_service("water:antwerp", "place:port_new_york",
            shipping, load, now, Traffic::PlayerFreight).unwrap();
        assert!(world.dispatch_quoted_freight(id, neutral).is_err());
        assert_eq!(world.snapshot(), before);

        world.set_naval_blockade(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, None).unwrap();
        let plan = world.transport.quote_service_from_origin("water:antwerp", "place:port_new_york",
            "place:london", shipping, load, now + 60, Traffic::PlayerFreight).unwrap();
        let available = world.ledger.default_account(world.freight.lots[&id].owner()).unwrap().available;
        if company && available < plan.fare_centimes() {
            world.contribute_to_business(SHOP, plan.fare_centimes() - available).unwrap();
        }
        let fare = plan.fare_centimes();
        let cash = owner_cash(&world, id);
        let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
        let before_blockade = world.snapshot();
        world.set_naval_blockade(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, Some(UK_GOVERNMENT)).unwrap();
        assert_eq!(world.transport.held(reservation), Some("water:antwerp"));

        // Old software saved a scheduled, apparently neutral Antwerp departure
        // despite this real fleet. Restore must bind the validated lot's origin
        // before rebuilding naval access, without editing its fare or route.
        // Keep transport, macro manifests and refunds at the same old boundary.
        let mut legacy = before_blockade;
        legacy["navy"] = world.snapshot()["navy"].clone();
        let saved_plan = &mut legacy["transport"]["reservations"][reservation.to_string()]["plan"];
        saved_plan.as_object_mut().unwrap().remove("naval_origin");
        let mut wrong = legacy.clone();
        wrong["transport"]["reservations"][reservation.to_string()]["plan"]["naval_origin"] = "water:antwerp".into();
        assert!(bootstrap.restore_native(serde_json::from_value(wrong).unwrap()).is_err());
        let mut resumed = bootstrap.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert_eq!(resumed.transport.plan(reservation).unwrap().naval_origin(), "place:london");
        assert_eq!(resumed.transport.plan(reservation).unwrap().fare_centimes(), fare);
        assert_eq!(resumed.transport.held(reservation), Some("water:antwerp"));
        resumed.settle_freight().unwrap();
        assert_eq!(owner_cash(&resumed, id), cash); // Never sailed: the full fare is unused.
        assert_eq!(resumed.freight.lots[&id].state, FreightState::Interrupted { place: "water:antwerp".into() });
        resumed.settle_freight().unwrap();
        assert_eq!(owner_cash(&resumed, id), cash);
        resumed.set_naval_blockade(FRENCH_GOVERNMENT, FRENCH_ATLANTIC, None).unwrap();
        assert!(resumed.quote_freight(id, "place:port_new_york", shipping).is_ok());
        assert_eq!(resumed.freight.lots[&id].quantity_milli, QUANTITY);
    }
}
