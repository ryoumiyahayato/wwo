use super::*;
use crate::{
    administrative::AdministrativeOpening,
    formal_bootstrap::{organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind}, WorldBootstrap},
    legacy_variant::encode_number,
    transport::{operations::Traffic, InterruptionCause, SegmentAvailability, TransportMode},
};
use serde_json::{json, Value};
use std::sync::Arc;

const BERLIN: &str = "place:berlin";
const TOKYO: &str = "place:tokyo";
const NEW_YORK: &str = "place:new_york";
const ROME: &str = "place:rome";
const ZURICH: &str = "place:zurich";
const SUGAR: &str = "sugar";

fn entry<'a>(map: &'a mut Value, key: &str) -> &'a mut Value {
    &mut map[1].as_array_mut().unwrap().iter_mut().find(|p| p[0] == key).unwrap()[1]
}

pub(in crate::formal_bootstrap) fn three_continent_bootstrap() -> WorldBootstrap {
    three_continent_markets(&[])
}

pub(in crate::formal_bootstrap) fn three_continent_markets(extra: &[(u32, &str, &str, &str, u8)]) -> WorldBootstrap {
    let mut b = WorldBootstrap::load().unwrap();
    // Source-only tests use the same place/admin bindings as the global archive.
    if b.administrative_opening.places.is_empty() {
        let mut rows = vec![
            (573, BERLIN, "administrative_region:germany_prussia_brandenburg", "german_empire", 2),
            (9544, TOKYO, "administrative_region:codh_jp_13", "empire_of_japan", 2),
            (9671, NEW_YORK, "administrative_region:newberry_us_ny_state", "united_states_1900", 2),
            (4763, ROME, "modern_admin1_fallback:ITA-5422:kingdom_of_italy", "kingdom_of_italy", 2),
            (2370, ZURICH, "modern_admin1_fallback:CHE-176:swiss_confederation", "swiss_confederation", 2),
        ];
        rows.extend_from_slice(extra);
        let places = rows.iter().map(|(id, place, ..)| (place.to_string(), json!(id))).collect::<serde_json::Map<_,_>>();
        let mut admin = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
            "admin": rows.iter().map(|(id, _, region, polity, level)| json!({"id":region,"admin_id":id,"level":level,
                "registration":{"polity_id":format!("state:{polity}")}})).collect::<Vec<_>>(),
            "admin_state": rows.iter().map(|(id, _, region, polity, _)| json!({"region_id":region,"admin_id":id,
                "state":{"legal_polity_id":format!("state:{polity}")}})).collect::<Vec<_>>(),
            "administrative_places": places
        })).unwrap()).unwrap();
        let governments = &b.organization_directory.governments;
        admin.bind_opening_governments(|p| governments.for_polity(p), |g| governments.contains(g)).unwrap();
        b.administrative_opening = Arc::new(admin);
    }
    b
}

fn legacy_opening(rail_supply: bool) -> (WorldBootstrap, InitialWorld) {
    let b = three_continent_bootstrap();
    let w = b.create("german_empire").unwrap();
    // Set the exporting markets' sugar surplus and deplete import stocks. Keep the opening's population,
    // production, budgets, route profiles and every other commodity.
    let sellers = [w.market_unit_at(NEW_YORK).unwrap(), "swiss_confederation"];
    let mut save = w.snapshot();
    save.as_object_mut().unwrap().remove("local_markets");
    for pair in entry(&mut save["markets"], "market_states")[1].as_array_mut().unwrap() {
        let market = &mut pair[1];
        let unit = entry(market, "source_economic_aggregate_id").as_str().unwrap();
        let stock = if unit == sellers[0] || (rail_supply && unit == sellers[1]) { 100_000_000. } else { 0. };
        *entry(entry(market, "inventory"), SUGAR) = encode_number(stock);
    }
    let w = b.restore_native(serde_json::from_value(save).unwrap()).unwrap();
    (b, w)
}

// Isolate two exporters of sugar on a common opening date. All other goods,
// routes, capacities and buyers still compete for freight.
fn opening(rail_supply: bool) -> (WorldBootstrap, InitialWorld) {
    opening_with_suppliers(rail_supply, true)
}

fn opening_with_suppliers(rail_supply: bool, sea_supply: bool) -> (WorldBootstrap, InitialWorld) {
    let b = three_continent_bootstrap();
    let w = b.create("german_empire").unwrap();
    let swiss = "swiss_confederation";
    let swiss_stock = &w.macro_economy.markets()[swiss].id;
    let us_stock = w.stock_center(w.market_unit_at(NEW_YORK).unwrap(),NEW_YORK);
    let buyers = [ROME, BERLIN, TOKYO].map(|p| w.stock_center(w.market_unit_at(p).unwrap(),p));
    for (place, center) in [ROME, BERLIN, TOKYO].into_iter().zip(&buyers) {
        assert!(w.macro_economy.local[center].residents_served > 0.,
            "the funded import fixture must serve real residents at {place}: {center}");
    }
    let stocks: Vec<_> = w.macro_economy.local.iter().map(|(center,node)| {
        let surplus = (sea_supply && center == &us_stock) || (rail_supply && center == swiss_stock);
        (node.unit.clone(),center.clone(),if surplus {100_000_000.} else {0.})
    }).collect();
    let mut save = w.snapshot();
    let mut changes = BTreeMap::<(String, &str),f64>::new();
    for (unit,center,units) in &stocks {
        let node = &w.macro_economy.local[center];
        let mut replace = |good: &'static str, next: f64| {
            save["local_markets"][center]["goods"][good]["inventory"] = next.into();
            *changes.entry((unit.clone(),good)).or_default() += next - node.goods[good].inventory;
        };
        replace(SUGAR,*units);
        // These orders exercise discretionary sugar imports from solvent households with food in stock.
        if buyers.contains(center) {
            for good in ["salt","bread","flour","wheat","rice","rye","maize","potatoes","pulses","vegetable_oil","clothing","coal","timber"] {
                replace(good,node.goods[good].inventory + node.residents_served * 0.01);
            }
            save["local_markets"][center]["household_cash"] = (node.household_cash + node.residents_served * 10.).into();
        }
    }
    for ((unit,good),delta) in changes {
        for pair in entry(&mut save["markets"], "market_states")[1].as_array_mut().unwrap() {
            let market = &mut pair[1];
            if entry(market,"source_economic_aggregate_id").as_str() == Some(&unit) {
                *entry(entry(market,"inventory"),good) = encode_number((w.macro_economy.markets()[&unit].commodities[good].inventory + delta).max(0.));
            }
        }
    }
    let mut w = b.restore_native(serde_json::from_value(save).unwrap()).unwrap();
    for (_,center,stock) in stocks {
        if let Some(quote) = w.administrative_market_book().unwrap().nodes[&center].quotes.get(SUGAR) {
            // On this date only the two exporting warehouses have sugar. The new
            // buy orders precede the next harvest; other freight retains its prices.
            let price = if stock > 0. { (quote.unit_centimes / 4).max(1) }
                else if buyers.contains(&center) { 2 * quote.unit_centimes }
                else { quote.unit_centimes };
            let row = w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(SUGAR).unwrap();
            row.price_centimes = price;
            row.demanded = 0.;
        }
    }
    (b,w)
}

fn price(w: &InitialWorld, place: &str) -> i64 {
    // Blockades and damaged bridges change the economic quote even when the
    // current character has no ability to read the local written market record.
    let district = w.administrative_opening.places[place];
    let book = w.administrative_market_book().unwrap();
    let quote = &book.nodes[&book.districts[&district].0].quotes[SUGAR];
    assert!(quote.valid_at(w.clock().snapshot().total_minutes));
    assert!(w.administrative_market_quote(district, SUGAR).is_none());
    quote.unit_centimes
}

fn sugar_to<'a>(w: &'a InitialWorld, origin: &str, place: &str) -> Option<&'a crate::formal_macro::Shipment> {
    let unit = w.market_unit_at(place).expect("fixture buyer's market");
    let target = w.stock_center(unit, place);
    // A city without a finer census/resource binding uses its domestic
    // catchment and area freight endpoint. Follow the actual owned stock,
    // rather than require the display place to be the recorded destination.
    w.macro_economy.shipments().iter().find(|s| s.commodity == SUGAR && s.origin == origin
        && s.destination == unit && s.carriage.is_some()
        && w.macro_economy.receiving_market(s) == target)
}

fn restrict(w: &mut InitialWorld, from: &str, to: &str, treaty: TreatyKind, end: bool) {
    let owner = |p: &str| w.administration().get(w.administrative_opening.places[p]).unwrap()
        .controlling_government_org_id.clone().unwrap();
    w.apply_diplomatic_order(DiplomaticOrder { id: format!("bulk_test_{}", w.diplomatic_events().len()),
        issuer: owner(from), counterparty: owner(to), decision: if end { DiplomaticAction::Terminate { treaty } }
        else { DiplomaticAction::Conclude { treaty, until_day: None } },
    }).unwrap();
}

#[test]
fn embargoed_cargo_keeps_ownership_but_leaves_fulfillable_inbound() {
    let (b, mut w) = opening(false);
    let origin = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    let receiver = w.market_unit_at(BERLIN).unwrap().to_owned();
    let source = w.stock_center(&origin, NEW_YORK);
    let destination = w.stock_center(&receiver, BERLIN);
    let before = w.macro_economy.local[&source].goods[SUGAR].inventory;
    let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
    w.macro_economy.book_trade(&origin, &receiver, SUGAR, 10., 3000, plan,
        Some([NEW_YORK.into(), BERLIN.into()]), Some([source.clone(), destination.clone()]),
        &mut w.transport, &mut w.ledger, 0).unwrap();
    let key = (destination.clone(), SUGAR.to_owned());
    assert_eq!(w.bulk_inbound().get(&key), Some(&10.));
    let shipment = w.macro_economy.shipments()[0].id.clone();

    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);

    let row = w.trade_shipments().find(|row| row.shipment.id == shipment).unwrap();
    assert!(row.shipment.carriage.as_ref().unwrap().held);
    assert_eq!(row.shipment.units, 10.);
    assert!(row.goods_payment.is_some());
    assert_eq!(w.macro_economy.local[&source].goods[SUGAR].inventory, before - 10.);
    assert_eq!(w.macro_economy.local[&destination].goods[SUGAR].inventory, 0.);
    assert!(!w.bulk_inbound().contains_key(&key));

    let loaded = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(loaded.macro_economy.shipments(), w.macro_economy.shipments());
    assert!(!loaded.bulk_inbound().contains_key(&key));
}

#[test]
fn immediate_naval_hold_settles_paid_macro_freight_before_native_save() {
    const FR: &str = "organization:gov_country_fra";
    const DE: &str = "organization:gov_german_empire";
    const FLEET: &str = "fleet:french_atlantic";
    let (b, mut w) = opening(false);
    w.deploy_naval_fleet(FR, FLEET, "sea:031", "north_atlantic").unwrap();
    let departure = w.naval_fleets()[FLEET].voyage.as_ref().unwrap().arrival_day * MINUTES_PER_DAY + 1;
    let origin = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    let receiver = w.market_unit_at(BERLIN).unwrap().to_owned();
    let source = w.stock_center(&origin, NEW_YORK);
    let destination = w.stock_center(&receiver, BERLIN);
    let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 1, departure, Traffic::Trade).unwrap();
    let sea = plan.route().legs.iter().find(|leg| leg.mode == TransportMode::Shipping).unwrap().segment_id.clone();
    let fare = plan.fare_centimes();
    w.macro_economy.book_trade(&origin, &receiver, SUGAR, 1., 300, plan,
        Some([NEW_YORK.into(), BERLIN.into()]), Some([source, destination]),
        &mut w.transport, &mut w.ledger, 0).unwrap();
    let shipment = w.macro_economy.shipments().last().unwrap();
    let id = shipment.id.clone();
    let reservation = shipment.carriage.as_ref().unwrap().reservation;
    let starts = w.transport.reserved_legs(&sea).find(|leg| leg.id == reservation).unwrap().starts;

    // Ordinary inland/harbour legs have finished, but the sea leg has travelled
    // zero minutes. Its unused fare is refundable without undoing those legs.
    w.advance_migrated_domains(starts, &BTreeMap::new()).unwrap();
    assert!(w.naval_fleets()[FLEET].voyage.is_none());
    assert!(w.transport.reserved_legs(&sea).any(|leg|
        leg.id == reservation && leg.moving && leg.starts == w.clock.snapshot().total_minutes));
    w.apply_diplomatic_order(DiplomaticOrder {
        id: "immediate_macro_naval_hold".into(), issuer: FR.into(), counterparty: DE.into(),
        decision: DiplomaticAction::DeclareWar,
    }).unwrap();
    w.set_naval_blockade(FR, FLEET, Some(DE)).unwrap();

    assert!(!w.naval_segment_open(DE, &sea));
    assert!(w.transport.held(reservation).is_some());
    let refund = w.transport.unused_fare(reservation).unwrap();
    assert!(refund > 0 && refund < fare, "completed inland/harbour legs must remain paid");
    let row = w.trade_shipments().find(|row| row.shipment.id == id).unwrap();
    assert!(row.shipment.carriage.as_ref().unwrap().held);
    assert_eq!(row.goods_payment.unwrap().amount, 300);
    assert_eq!(row.freight_payment.unwrap().amount, fare);
    assert_eq!(row.refund.unwrap().amount, refund);
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();

    let ledger = w.ledger.snapshot();
    let mut restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.ledger.snapshot(), ledger);
    assert_eq!(restored.macro_economy.shipments(), w.macro_economy.shipments());
    restored.refresh_naval_access().unwrap();
    restored.refresh_naval_access().unwrap();
    assert_eq!(restored.ledger.snapshot(), ledger);
    restored.macro_economy.validate_transport(&restored.transport, &restored.ledger).unwrap();
}

#[test]
fn held_aggregate_order_does_not_suppress_third_country_replenishment() {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    let origin = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    let receiver = w.market_unit_at(BERLIN).unwrap().to_owned();
    let third_country = "swiss_confederation";
    let source = w.macro_economy.markets()[&origin].id.clone();
    let destination = w.macro_economy.markets()[&receiver].id.clone();
    let alternative = w.macro_economy.markets()[third_country].id.clone();
    // One buyer needs one tonne over the next two days. One paid tonne is held;
    // a third country can supply it. No other good competes in this matching pass.
    for node in w.macro_economy.local.values_mut() {
        node.input_orders.clear();
        for good in node.goods.values_mut() {
            good.inventory = 0.;
            good.demanded = 0.;
            good.produced = 0.;
            good.unmet = 0.;
        }
    }
    for id in [&source, &alternative] {
        let good = w.macro_economy.local.get_mut(id).unwrap().goods.get_mut(SUGAR).unwrap();
        good.inventory = 1.;
        good.price_centimes = 1;
    }
    let buyer = w.macro_economy.local.get_mut(&destination).unwrap();
    buyer.producer_cash = 100_000.;
    let demand = buyer.goods.get_mut(SUGAR).unwrap();
    demand.demanded = 0.5;
    demand.price_centimes = 10_000;
    let from = w.transport.network().area_node(&origin).unwrap().to_owned();
    let to = w.transport.network().area_node(&receiver).unwrap().to_owned();
    let plan = w.transport.quote_service(&from, &to, ModeSet::ALL, 1, 1, Traffic::Trade).unwrap();
    w.macro_economy.book_trade(&origin, &receiver, SUGAR, 1., 1, plan, None, None,
        &mut w.transport, &mut w.ledger, 0).unwrap();
    let held_id = w.macro_economy.shipments()[0].id.clone();
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    assert!(w.macro_economy.shipments()[0].carriage.as_ref().unwrap().held);

    let policy = w.trade_policy();
    w.macro_economy.dispatch_shortages(0, &mut w.transport, &mut w.ledger,
        &policy, &BTreeSet::new(), 0).unwrap();

    let paid = w.macro_economy.shipments().iter().find(|row| row.id == held_id).unwrap();
    assert_eq!(paid.units, 1.);
    assert!(paid.carriage.as_ref().unwrap().held);
    let replacement: Vec<_> = w.macro_economy.fulfillable_shipments().collect();
    assert_eq!(replacement.len(), 1);
    assert_eq!(replacement[0].origin, third_country);
    assert_eq!(replacement[0].destination, receiver);
    assert_eq!(replacement[0].commodity, SUGAR);
    assert_eq!(replacement[0].units, 1.);
    assert_eq!(w.bulk_inbound().get(&(destination, SUGAR.to_owned())), Some(&1.));
    assert_eq!(w.macro_economy.local[&alternative].goods[SUGAR].inventory, 0.);
    assert!(w.trade_shipments().all(|row| row.goods_payment.is_some()));
}

#[test]
fn daily_orders_pay_and_book_intercontinental_shipping_and_rail() {
    let (b, mut w) = opening(true);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    // Lack of literacy hides the player's commodity overlay, not real bookings.
    assert!(w.commodity_carriages(SUGAR).is_empty());
    let us = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    for (exporting_unit, place, mode) in [(us.as_str(), BERLIN, TransportMode::Shipping), (us.as_str(), TOKYO, TransportMode::Shipping), ("swiss_confederation", ROME, TransportMode::Rail)] {
        let buyer = w.market_unit_at(place).unwrap();
        let target = w.stock_center(buyer, place);
        let index = w.macro_economy.shipments().iter().position(|s| {
            let Some(c) = &s.carriage else { return false };
            s.commodity == SUGAR && s.origin == exporting_unit && s.destination == buyer
                && w.macro_economy.receiving_market(s) == target
                && w.transport.plan(c.reservation).unwrap().route().legs.iter().any(|leg| leg.mode == mode)
        }).unwrap_or_else(|| {
            let probe = headless_trade_probes(&mut w, &target, SUGAR, 8);
            panic!("missing {mode:?} order from {exporting_unit} to {place} stock {target}; actual quotes: {probe}");
        });
        let row = &w.macro_economy.shipments()[index];
        let c = row.carriage.as_ref().unwrap();
        let plan = w.transport.plan(c.reservation).unwrap();
        assert!(plan.route().legs.iter().any(|leg| leg.mode == mode), "{place}: {:?}",plan.route().legs);
        assert!(row.units >= 1. && row.value_centimes > 0 && c.fare_centimes > 0);
        let read = w.trade_shipments().find(|s| s.shipment.id == row.id).unwrap();
        assert!(read.goods_payment.is_some() && read.freight_payment.is_some());
        let first = &plan.route().legs[0];
        if w.transport.moving(c.reservation) {
            assert!(w.economic_transport_on(&first.segment_id).any(|flow| flow.reservation_id == c.reservation));
        }
        assert!(w.transport_economy(&first.segment_id).unwrap().trade.iter().any(|s| s.shipment.id == row.id));
    }
    let path = std::env::temp_dir().join(format!("wwo-bulk-trade-{}-{}.json", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    crate::formal_save::write_native_slot(&path, &w).unwrap();
    let restored = crate::formal_save::read_native_slot(&path, &b);
    std::fs::remove_file(path).unwrap();
    let restored = restored.unwrap();
    assert_eq!(w.macro_economy.shipments(), restored.macro_economy.shipments());
    let expected = w.snapshot();
    let actual = restored.snapshot();
    assert_eq!(actual.as_object().unwrap().len(),expected.as_object().unwrap().len());
    for (field,value) in expected.as_object().unwrap() {
        assert!(actual.get(field)==Some(value),"native round-trip changed {field}");
    }
}

#[test]
fn directional_embargo_reprices_and_stops_imports_without_a_treaty_blockade_shortcut() {
    let (b, mut w) = opening(false);
    let base = price(&w, BERLIN);
    restrict(&mut w, BERLIN, NEW_YORK, TreatyKind::Embargo, false);
    assert_eq!(price(&w, BERLIN), base);
    let before = w.snapshot();
    assert!(w.apply_diplomatic_order(DiplomaticOrder {
        id: "rejected_paper_blockade".into(),
        issuer: "organization:gov_united_states_1900".into(),
        counterparty: "organization:gov_german_empire".into(),
        decision: DiplomaticAction::Conclude { treaty: TreatyKind::Blockade, until_day: None },
    }).is_err());
    assert_eq!(w.snapshot(), before);
    assert_eq!(price(&w, BERLIN), base);
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    let blocked = price(&w, BERLIN);
    assert!(blocked > base, "{blocked} <= {base}");
    // The same active-policy quote reaches the retail boundary. Supply a small
    // spot lot only for this query, then restore the depleted-import fixture.
    let unit = w.market_unit_at(BERLIN).unwrap().to_owned();
    let center = w.stock_center(&unit, BERLIN);
    let stock = w.macro_economy.local[&center].goods[SUGAR].inventory;
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(SUGAR).unwrap().inventory = 1.;
    let retail = w.retail_quote_at(&unit, &center, SUGAR, 1000).unwrap();
    assert_eq!((retail.unit_centimes, retail.amount_centimes), (blocked, blocked));
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(SUGAR).unwrap().inventory = stock;
    let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(price(&restored, BERLIN), blocked);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(sugar_to(&w, w.market_unit_at(NEW_YORK).unwrap(), BERLIN).is_none());
    let (shipment, reservation) = sugar_to(&w, w.market_unit_at(NEW_YORK).unwrap(), TOKYO)
        .map(|s| (s.id.clone(), s.carriage.as_ref().unwrap().reservation))
        .unwrap_or_else(|| {
            let target = w.stock_center(w.market_unit_at(TOKYO).unwrap(), TOKYO);
            let probe = headless_trade_probes(&mut w, &target, SUGAR, 8);
            panic!("missing unrestricted Asian order; actual quotes: {probe}");
        });
    restrict(&mut w, NEW_YORK, TOKYO, TreatyKind::Embargo, false);
    if w.transport.held(reservation).is_none() {
        let next = w.transport.plan(reservation).unwrap().route().legs[0].profile.travel_minutes;
        w.advance_migrated_domains(i64::from(next), &BTreeMap::new()).unwrap();
    }
    let held = w.trade_shipments().find(|s| s.shipment.id == shipment).unwrap();
    assert!(held.shipment.carriage.as_ref().unwrap().held && held.refund.is_some());
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, true);
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(sugar_to(&w, w.market_unit_at(NEW_YORK).unwrap(), BERLIN).is_none());
}

#[test]
fn broken_bridge_reprices_rail_import_and_preserves_paid_custody() {
    // This bridge case has one exporting sugar warehouse. Other opening()
    // users retain both suppliers, and all other goods still compete for freight.
    let (b, mut w) = opening_with_suppliers(true, false);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let row = sugar_to(&w, "swiss_confederation", ROME).unwrap();
    let id = row.id.clone();
    let c = row.carriage.as_ref().unwrap();
    let reservation = c.reservation;
    let plan = w.transport.plan(reservation).unwrap();
    let leg = plan.route().legs.iter().find(|leg| leg.mode == TransportMode::Rail
        && !(w.transport.moving(reservation) && leg.segment_id == plan.route().legs[0].segment_id)).unwrap();
    let bridge = leg.segment_id.clone();
    let from = w.transport.freight_station(&plan.route().from).unwrap();
    let to = w.transport.freight_station(&plan.route().to).unwrap();
    let target = w.stock_center(w.market_unit_at(ROME).unwrap(), ROME);
    {
        // An explicit small demand quotation isolates lost access cost. The
        // former country-wide 21,371-unit buffer exceeded both routes' capacity:
        // a slower, more expensive 11,000-tonne sea alternative could beat the
        // original 9,000-tonne rail supply in the premium's volume weighting.
        // Do not manufacture cash, inventory, production or a physical order.
        let node = w.macro_economy.local.get_mut(&target).unwrap();
        assert_eq!(node.input_orders.get(SUGAR).copied().unwrap_or(0.), 0.);
        let quote = node.goods.get_mut(SUGAR).unwrap();
        assert_eq!((quote.inventory, quote.produced, quote.consumed), (0., 0., 0.));
        quote.demanded = 1.;
        quote.unmet = 1.;
    }
    // This is a quotation fixture change, outside a normal settlement. Drop
    // only the derived market book so price() cannot reuse its previous stamp.
    w.administrative_market_book = None;
    w.refresh_administrative_markets();
    let offers_at_rome = |world: &InitialWorld| {
        let mut offers = Vec::new();
        let policy = world.trade_policy();
        match_quotes(world, world.administrative_market_book().unwrap(), &policy,
            Some(SUGAR), Some(&target), Some(&mut offers), None, None);
        offers
    };
    let offers = offers_at_rome(&w);
    assert!(!offers.is_empty() && offers.iter().all(|o| o.seller == "swiss_confederation"),
        "this access-cost fixture requires only the actual Swiss exporter");
    let need = offers.iter().map(|o| o.need).fold(0., f64::max);
    let (mass, _, _) = w.macro_economy.bulk_terms(SUGAR).unwrap();
    let normal = w.transport.freight_rates_from(from, to, ModeSet::ALL, true)[from]
        .map(|r| (r.fare, r.slots)).unwrap();
    let live_before = w.transport.freight_rates_from(from, to, ModeSet::ALL, false)[from]
        .map(|r| (r.fare, r.slots)).unwrap();
    assert_eq!(normal.0, live_before.0, "the quoted rail supply must initially be unrestricted");
    assert!(need > 0. && need <= mass.units_fitting(normal.1)
        && need <= mass.units_fitting(live_before.1),
        "need {need}, nominal {normal:?}, live {live_before:?}");
    let before = price(&w, ROME);
    w.apply_segment_availability(&bridge, SegmentAvailability { open:false, capacity_units:0, cause:Some(InterruptionCause::BrokenBridge) }).unwrap();
    let live_after = w.transport.freight_rates_from(from, to, ModeSet::ALL, false)[from]
        .map(|r| (r.fare, r.slots));
    let after_offers = offers_at_rome(&w);
    assert!(after_offers.iter().all(|o| o.seller == "swiss_confederation"),
        "another real sugar exporter invalidates the isolated bridge-cost premise");
    assert!(live_after.is_none_or(|(fare, slots)| fare > normal.0
        && need <= mass.units_fitting(slots)),
        "closing {bridge} must worsen actual replenishment cost without a capacity-weight reversal: need {need}, nominal {normal:?}, before {live_before:?}, after {live_after:?}");
    let after = price(&w, ROME);
    if after <= before {
        let target = w.stock_center(w.market_unit_at(ROME).unwrap(), ROME);
        let probe = headless_trade_probes(&mut w, &target, SUGAR, 8);
        panic!("bridge {bridge}, before {before}, after {after}; need {need}, nominal {normal:?}, live before {live_before:?}, live after {live_after:?}; actual alternatives: {probe}");
    }
    let crossing = w.transport.reserved_legs(&bridge).find(|leg| leg.id == reservation).unwrap().starts;
    w.advance_migrated_domains(crossing - w.clock.snapshot().total_minutes, &BTreeMap::new()).unwrap();
    assert!(w.transport.held(reservation).is_some());
    let row = w.trade_shipments().find(|s| s.shipment.id == id).unwrap();
    assert!(row.refund.is_some());
    let mut restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    if let Some(c) = restored.macro_economy.shipments().iter().find(|s| s.id == id).and_then(|s| s.carriage.as_ref()) {
        assert!(c.held || restored.transport.plan(c.reservation).unwrap().route().legs.iter().all(|l| l.segment_id != bridge));
    } else {
        assert!(restored.macro_economy.last_arrivals().iter().any(|s| s.id == id));
    }
}

#[test]
fn autonomous_cycle_two_months_and_native_slot() {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    let ids = [BERLIN, TOKYO, NEW_YORK].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    // Households may replace a named staple with another available food. An
    // undemanded bread remainder can stay unchanged while its city eats, works
    // and trades normally; observe the actual demanded staple basket instead.
    let staples = ["wheat", "rice", "potatoes", "pulses", "bread", "flour",
        "maize", "rye", "vegetable_oil"];
    let mut previous: [[_; 9]; 3] = std::array::from_fn(|i|
        std::array::from_fn(|g| w.macro_economy.local[&ids[i]].goods[staples[g]]));
    let mut stock_moved = [false; 3];
    let mut price_moved = [false; 3];
    let mut food_consumed = [0.; 3];
    let mut output_produced = [0.; 3];
    let start = w.population.global_total();
    let mut shipped = false;
    let mut arrived = false;
    for day in 1..=60 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        assert_eq!(w.clock.current_day(), day);
        shipped |= w.macro_economy.shipments().iter().any(|s| {
            s.carriage
                .as_ref()
                .is_some_and(|c| c.stock_markets.is_some())
        });
        arrived |= !w.macro_economy.last_arrivals().is_empty();
        for (i, id) in ids.iter().enumerate() {
            let node = &w.macro_economy.local[id];
            for (g, staple) in staples.iter().enumerate() {
                let current = node.goods[*staple];
                if current.demanded > 0. || previous[i][g].demanded > 0. {
                    stock_moved[i] |= current.inventory != previous[i][g].inventory;
                    price_moved[i] |= current.price_centimes != previous[i][g].price_centimes;
                }
                food_consumed[i] += current.consumed;
                previous[i][g] = current;
            }
            // An importing city need not grow its own food, but it must retain
            // real local output and paid activity rather than just change a quote.
            output_produced[i] += node.goods.values().map(|g| g.produced).sum::<f64>();
        }
        let (cash, budget) = w.ledger.cash_conservation();
        assert_eq!(cash, budget, "day {day} cash ledger");
        if day % 30 == 0 {
            let markets = &w.macro_economy.local;
            let residents: f64 = markets.values().map(|n| n.residents_served).sum();
            let nutrition = markets
                .values()
                .map(|n| n.nutrition * n.residents_served)
                .sum::<f64>()
                / residents;
            let earning = markets
                .values()
                .filter(|n| n.worked_hours > 0. && n.income > 0.)
                .map(|n| n.residents_served)
                .sum::<f64>()
                / residents;
            assert!(
                nutrition > 0.8 && earning > 0.95,
                "day {day} global nutrition {nutrition}, residents in earning catchments {earning}"
            );
            eprintln!("day {day}: global nutritional fulfillment {nutrition:.3}, residents in earning catchments {earning:.3}");
            for (i,id) in ids.iter().enumerate() {
                let n = &w.macro_economy.local[id];
                assert!(
                    n.worked_hours > 0. && n.income > 0. && n.sales > 0. && n.producer_cash > 0.,
                    "{id} day {day}"
                );
                assert!(
                    stock_moved[i] && price_moved[i] && food_consumed[i] > 0. && output_produced[i] > 0.,
                    "{id} day {day}: food consumed {}, all local output {}, demanded staple rows {:?}",
                    food_consumed[i], output_produced[i], previous[i]
                );
                assert!(
                    n.nutrition > 0.80,
                    "{id} day {day} nutrition {} income {} hours {}", n.nutrition, n.income, n.worked_hours
                );
            }
            stock_moved.fill(false);
            price_moved.fill(false);
            food_consumed.fill(0.);
            output_produced.fill(0.);
        }
    }
    assert!(shipped && arrived);
    let end = w.population.global_total();
    assert!(end != start && end > start * 99 / 100, "{start} -> {end}");
    let path = std::env::temp_dir().join(format!("wwo-local-cycle-{}.json", std::process::id()));
    crate::formal_save::write_native_slot(&path, &w).unwrap();
    let loaded = crate::formal_save::read_native_slot(&path, &b);
    std::fs::remove_file(path).unwrap();
    let loaded = loaded.unwrap();
    assert_eq!(loaded.population.global_total(), end);
    assert_eq!(
        loaded.macro_economy.shipments(),
        w.macro_economy.shipments()
    );
    assert_eq!(
        serde_json::to_value(&loaded.macro_economy.local).unwrap(),
        serde_json::to_value(&w.macro_economy.local).unwrap()
    );
}

#[test]
fn autonomous_cycle_shutdown_famine_and_reopening() {
    use crate::administrative::AdminStateTable;
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    let managed = BTreeMap::new();
    w.advance_migrated_domains(MINUTES_PER_DAY, &managed)
        .unwrap();
    let ids = [BERLIN, TOKYO, NEW_YORK].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    let income = ids.each_ref().map(|id| w.macro_economy.local[id].income);
    // Poor households can switch to flour, pulses or other cheaper calories.
    // Check every registered staple, retaining the shortage and above-base price conditions.
    let catalogue: Value = serde_json::from_str(include_str!("../../../../../data/alpha/commodity_market_1900.json")).unwrap();
    let staples: Vec<_> = catalogue["commodities"].as_array().unwrap().iter()
        .filter_map(|row| {
            let id = row["commodity_id"].as_str().unwrap();
            ["bread", "flour", "rice", "wheat", "rye", "maize", "potatoes", "pulses", "vegetable_oil"]
                .contains(&id).then(|| (id, row["base_price_centimes"].as_i64().unwrap()))
        }).collect();
    let districts: Vec<_> = w
        .administrative_market_book()
        .unwrap()
        .districts
        .iter()
        .filter(|(_, (center, _))| ids.contains(center))
        .map(|(&id, _)| id)
        .collect();
    let mut migrants = [0; 3];
    let mut shortages = [false; 3];
    for &district in &districts {
        AdminStateTable::set_contested(&mut w.administrative_state, district, true);
    }
    for day in 2..=30 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &managed)
            .unwrap();
        for (i, center) in ids.iter().enumerate() {
            let n = &w.macro_economy.local[center];
            assert_eq!(n.worked_hours, 0., "{center}");
            shortages[i] |= n.income < income[i]
                && staples.iter().any(|&(g, base_price)| {
                    n.goods[g].unmet > 0. && n.goods[g].price_centimes > base_price
                });
            if day % 7 == 0 {
                let book = w.administrative_market_book().unwrap();
                migrants[i] += w
                    .background_migrations()
                    .filter(|m| book.pool_markets.get(m.source) == Some(center))
                    .map(|m| m.members)
                    .sum::<u32>();
            }
        }
    }
    let distressed = ids.each_ref().map(|id| w.macro_economy.local[id].nutrition);
    for (i, center) in ids.iter().enumerate() {
        let n = &w.macro_economy.local[center];
        assert!(
            shortages[i] && n.famine_deaths > 0 && n.nutrition < 0.8,
            "{center} price/shortage {} deaths {} nutrition {}",
            shortages[i],
            n.famine_deaths,
            n.nutrition
        );
        assert!(
            migrants[i] > 0,
            "{center} did not dispatch famine migrants from {:?}",
            w.administrative_market_book()
                .unwrap()
                .pool_markets
                .iter()
                .filter(|(_, m)| *m == center)
                .map(|(p, _)| (p, w.transport.network().population_node(p)))
                .collect::<Vec<_>>()
        );
        let district = w.administrative_opening.places[[BERLIN, TOKYO, NEW_YORK][i]];
        assert!(w.administration().get(district).unwrap().unrest_bp > 2000);
        let days = w.population.recorded_population_days(None, w.clock, 1);
        assert!(days[0].deaths >= n.famine_deaths);
        eprintln!(
            "{}: nutrition {:.3}, excess deaths {}, passengers observed in weekly migration reservations {}",
            center, n.nutrition, n.famine_deaths, migrants[i]
        );
    }
    for &district in &districts {
        AdminStateTable::set_contested(&mut w.administrative_state, district, false);
    }
    let first_losses = ids
        .each_ref()
        .map(|id| w.macro_economy.local[id].famine_deaths);
    w.advance_migrated_domains(30 * MINUTES_PER_DAY, &managed)
        .unwrap();
    for (i, center) in ids.iter().enumerate() {
        let n = &w.macro_economy.local[center];
        assert!(
            n.famine_deaths - first_losses[i] < first_losses[i],
            "{center} continued famine after reopening"
        );
        assert!(
            n.worked_hours > 0. && n.income > 0. && n.nutrition > distressed[i] + 0.20,
            "{center} reopening {}",
            n.nutrition
        );
    }
}

#[test]
fn autonomous_cycle_physical_delivery_and_legacy_stock() {
    let (b, mut w) = legacy_opening(true);
    let good = SUGAR;
    let from = NEW_YORK;
    let to = BERLIN;
    let origin = w.market_unit_at(from).unwrap().to_owned();
    let receiver = w.market_unit_at(to).unwrap().to_owned();
    let source = w.stock_center(&origin, from);
    let destination = w.stock_center(&receiver, to);
    let before = w.macro_economy.local[&source].goods[good].inventory;
    let at_destination = w.macro_economy.local[&destination].goods[good].inventory;
    let other = w.macro_economy.markets()[&origin].id.clone();
    let elsewhere = w.macro_economy.local[&other].goods[good].inventory;
    let plan = w
        .transport
        .quote_service(from, to, ModeSet::ALL, 1, 0, Traffic::Trade)
        .unwrap();
    let arrival = plan.arrival_minute();
    w.macro_economy
        .book_trade(
            &origin,
            &receiver,
            good,
            1.,
            300,
            plan,
            Some([from.into(), to.into()]),
            Some([source.clone(), destination.clone()]),
            &mut w.transport,
            &mut w.ledger,
            0,
        )
        .unwrap();
    assert_eq!(
        w.macro_economy.local[&source].goods[good].inventory,
        before - 1.
    );
    assert_eq!(
        w.macro_economy.local[&other].goods[good].inventory,
        elsewhere
    );
    assert_eq!(
        w.macro_economy.local[&destination].goods[good].inventory,
        at_destination
    );
    let mut loaded = b
        .restore_native(serde_json::from_value(w.snapshot()).unwrap())
        .unwrap();
    loaded.transport.advance(arrival);
    loaded
        .macro_economy
        .settle_transport(&mut loaded.transport, &mut loaded.ledger, arrival)
        .unwrap();
    assert_eq!(
        loaded.macro_economy.local[&destination].goods[good].inventory,
        at_destination + 1.
    );
    assert_eq!(
        loaded.macro_economy.local[&source].goods[good].inventory,
        before - 1.
    );
    loaded
        .macro_economy
        .settle_transport(&mut loaded.transport, &mut loaded.ledger, arrival)
        .unwrap();
    assert_eq!(
        loaded.macro_economy.local[&destination].goods[good].inventory,
        at_destination + 1.
    );
}

#[path = "tests/district_resources.rs"]
mod district_resources;

fn isolated_sugar_offer(w: &InitialWorld, place: &str) -> Offer {
    let seller = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    let buyer = w.market_unit_at(place).unwrap().to_owned();
    let source_stock = w.stock_center(&seller, NEW_YORK);
    let target_stock = w.stock_center(&buyer, place);
    let from = source_stock.strip_prefix("market:center:").unwrap().to_owned();
    let to = target_stock.strip_prefix("market:center:")
        .or_else(|| w.transport.network().area_node(&buyer)).unwrap().to_owned();
    let source = w.macro_economy.local[&source_stock].goods[SUGAR];
    let target = w.macro_economy.local[&target_stock].goods[SUGAR];
    Offer { source_stock, target_stock, from, to, seller, buyer, good: SUGAR.into(),
        modes: ModeSet::ALL, ask: source.price_centimes, bid: target.price_centimes,
        margin: target.price_centimes - source.price_centimes,
        supply: source.inventory, need: 1000. }
}

fn closed_trade_cash(w: &InitialWorld) -> f64 {
    let (cash, budget) = w.ledger.cash_conservation();
    assert_eq!(cash, budget);
    let source = w.ledger.default_account("scenario:livelihood_r1").unwrap().cash;
    (cash - i128::from(source)) as f64 + w.macro_economy.local.values()
        .map(|n| n.producer_cash + n.household_cash + n.transport_income_pending as f64).sum::<f64>()
        + w.macro_economy.markets().values().map(|m| m.gold_reserve_units).sum::<f64>()
}

fn pay_quoted_lot(
    b: &WorldBootstrap, w: &mut InitialWorld, offer: &Offer,
    quantity: u64, plan: crate::transport::operations::Plan, value: i64,
) {
    let cash = closed_trade_cash(w);
    let source_stock = w.macro_economy.local[&offer.source_stock].goods[&offer.good].inventory;
    let target_cash = w.macro_economy.local[&offer.target_stock].producer_cash;
    let shipment_count = w.macro_economy.shipments().len();
    w.macro_economy.book_trade(&offer.seller, &offer.buyer, &offer.good, quantity as f64, value,
        plan, Some([offer.from.clone(), offer.to.clone()]),
        Some([offer.source_stock.clone(), offer.target_stock.clone()]),
        &mut w.transport, &mut w.ledger, w.clock.current_hour()).unwrap();
    assert_eq!(w.macro_economy.shipments().len(), shipment_count + 1);
    assert_eq!(w.macro_economy.local[&offer.source_stock].goods[&offer.good].inventory,
        source_stock - quantity as f64);
    assert_eq!(w.macro_economy.local[&offer.target_stock].producer_cash, target_cash - value as f64);
    let shipment = w.macro_economy.shipments().last().unwrap();
    let observed = w.trade_shipments().find(|r| r.shipment.id == shipment.id).unwrap();
    assert!(observed.goods_payment.is_some() && observed.freight_payment.is_some());
    assert!((closed_trade_cash(w) - cash).abs() < 1e-5);
    let saved = w.snapshot();
    let loaded = b.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(loaded.macro_economy.shipments(), w.macro_economy.shipments());
    assert_eq!(loaded.ledger.snapshot(), saved["ledger"]);
    assert_eq!(serde_json::to_value(loaded.transport.state()).unwrap(), saved["transport"]);
}

#[test]
fn berlin_partial_lot_funds_the_actual_customs_and_freight_from_existing_cash() {
    let (b, mut w) = opening(false);
    let offer = isolated_sugar_offer(&w, BERLIN);
    let path = w.transport.bulk_route(&offer.from, &offer.to, offer.modes).unwrap();
    let (mass, _, _) = w.macro_economy.bulk_terms(SUGAR).unwrap();
    let full = 100_u64;
    assert!(offer.supply >= full as f64);
    let full_value = trade_goods_value(full * 1000, offer.ask).unwrap();
    let plan = w.transport.quote_bulk(&path, mass.slots_milli((full * 1000) as i64).unwrap(),
        0, MINUTES_PER_DAY - 1).unwrap();
    let duties: i64 = w.import_duties(&offer.seller, &offer.buyer,
        Some((&offer.from, &offer.to)), full_value).into_iter().map(|(_, v)| v).sum();
    assert!(duties > 1);
    // A genuine existing-purse levy leaves enough for all of the bare freight,
    // but not all freight plus customs. It does not grant or edit any balance.
    let budget = plan.fare_centimes() + duties / 2;
    let available = w.macro_economy.markets()[&offer.buyer].trade_budget(&w.ledger);
    assert!(available > budget);
    let owner = w.administration().get(w.administrative_opening.places[BERLIN]).unwrap()
        .controlling_government_org_id.clone().unwrap();
    let treasury = w.ledger.treasury_account(&owner).unwrap();
    let all_cash = closed_trade_cash(&w);
    w.macro_economy.remit_levy(&offer.buyer, &mut w.ledger, &treasury, 0, available - budget).unwrap();
    assert!((closed_trade_cash(&w) - all_cash).abs() < 1e-5);
    assert_eq!(w.macro_economy.markets()[&offer.buyer].trade_budget(&w.ledger), budget);
    assert!(plan.fare_centimes() <= budget && plan.fare_centimes() + duties > budget);
    let ledger = w.ledger.snapshot();
    let bookings = serde_json::to_value(w.transport.state()).unwrap();
    let (quantity, plan, value) = w.quote_funded_center_lot(&offer, &path, full).unwrap();
    assert!((1..full).contains(&quantity));
    let duties: i64 = w.import_duties(&offer.seller, &offer.buyer,
        Some((&offer.from, &offer.to)), value).into_iter().map(|(_, v)| v).sum();
    assert!(plan.fare_centimes() + duties <= budget);
    assert!(i128::from(value + plan.fare_centimes() + duties) < i128::from(offer.bid) * i128::from(quantity));
    assert_eq!(w.ledger.snapshot(), ledger, "rejected quotations must not spend money");
    assert_eq!(serde_json::to_value(w.transport.state()).unwrap(), bookings,
        "rejected quotations must not reserve capacity");
    pay_quoted_lot(&b, &mut w, &offer, quantity, plan, value);
}

#[test]
fn tokyo_partial_lot_uses_the_remaining_real_calendar_slot() {
    let (b, mut w) = opening(false);
    let offer = isolated_sugar_offer(&w, TOKYO);
    let original = w.transport.bulk_route(&offer.from, &offer.to, offer.modes).unwrap();
    let first = &original.route.legs[0];
    let domestic = w.transport.network().area_node(&offer.seller).unwrap().to_owned();
    assert_eq!(first.to, domestic, "the native Pacific route begins with New York's domestic trunk");
    let segment = first.segment_id.clone();
    let minutes = i64::from(first.profile.travel_minutes);
    // One original capacity point remains 1,000 physical tonnes. Two actually
    // paid domestic consignments occupy 999 tonnes in successive trunk windows;
    // they leave one tonne available during the new export's departure day.
    w.set_segment_access(&segment, true, 1).unwrap();
    let destination = w.macro_economy.markets()[&offer.seller].id.clone();
    let (mass, _, _) = w.macro_economy.bulk_terms(SUGAR).unwrap();
    let blocking_units = mass.units_fitting(999).floor();
    let blocking_value = trade_goods_value((blocking_units * 1000.) as u64, offer.ask).unwrap();
    let repeats = (MINUTES_PER_DAY + minutes - 1) / minutes;
    assert!(repeats <= 2, "the published New York trunk takes at least half a day");
    for _ in 0..repeats {
        let plan = w.transport.quote_service(&offer.from, &domestic, ModeSet::ALL, 999, 0, Traffic::Trade).unwrap();
        assert_eq!(plan.route().legs.len(), 1);
        assert_eq!(plan.route().legs[0].segment_id, segment);
        let before = closed_trade_cash(&w);
        w.macro_economy.book_trade(&offer.seller, &offer.seller, SUGAR, blocking_units,
            blocking_value, plan, Some([offer.from.clone(), domestic.clone()]),
            Some([offer.source_stock.clone(), destination.clone()]),
            &mut w.transport, &mut w.ledger, 0).unwrap();
        assert!((closed_trade_cash(&w) - before).abs() < 1e-5);
    }
    let path = w.transport.bulk_route(&offer.from, &offer.to, offer.modes).unwrap();
    assert!(w.transport.quote_bulk(&path, 1000, 0, MINUTES_PER_DAY - 1).is_err());
    assert!(w.transport.quote_bulk(&path, 1, 0, MINUTES_PER_DAY - 1).is_ok());
    let full = mass.units_fitting(1000).floor() as u64;
    let ledger = w.ledger.snapshot();
    let bookings = serde_json::to_value(w.transport.state()).unwrap();
    let (quantity, plan, value) = w.quote_funded_center_lot(&offer, &path, full).unwrap();
    assert_eq!(plan.load_units(), 1);
    assert!(quantity > 0 && quantity < full);
    assert_eq!(w.ledger.snapshot(), ledger);
    assert_eq!(serde_json::to_value(w.transport.state()).unwrap(), bookings);
    pay_quoted_lot(&b, &mut w, &offer, quantity, plan, value);
}

