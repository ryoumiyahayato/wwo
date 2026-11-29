use super::*;
use crate::{
    administrative::AdministrativeOpening,
    formal_bootstrap::{organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind}, WorldBootstrap},
    legacy_variant::encode_number,
    transport::{InterruptionCause, SegmentAvailability},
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

fn opening(rail_supply: bool) -> (WorldBootstrap, InitialWorld) {
    let mut b = WorldBootstrap::load().unwrap();
    // Source-only tests use the same place/admin bindings as the global archive.
    if b.administrative_opening.places.is_empty() {
        let rows = [
            (573, BERLIN, "administrative_region:germany_prussia_brandenburg", "german_empire"),
            (9544, TOKYO, "administrative_region:codh_jp_13", "empire_of_japan"),
            (9671, NEW_YORK, "administrative_region:newberry_us_ny_state", "united_states_1900"),
            (4763, ROME, "modern_admin1_fallback:ITA-5422:kingdom_of_italy", "kingdom_of_italy"),
            (2370, ZURICH, "modern_admin1_fallback:CHE-176:swiss_confederation", "swiss_confederation"),
        ];
        let places = rows.iter().map(|(id, place, ..)| (place.to_string(), json!(id))).collect::<serde_json::Map<_,_>>();
        let mut admin = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
            "admin": rows.map(|(id, _, region, polity)| json!({"id":region,"admin_id":id,"level":2,
                "registration":{"polity_id":format!("state:{polity}")}})),
            "admin_state": rows.map(|(id, _, region, polity)| json!({"region_id":region,"admin_id":id,
                "state":{"legal_polity_id":format!("state:{polity}")}})),
            "administrative_places": places
        })).unwrap()).unwrap();
        let governments = &b.organization_directory.governments;
        admin.bind_opening_governments(|p| governments.for_polity(p), |g| governments.contains(g)).unwrap();
        b.administrative_opening = Arc::new(admin);
    }
    let w = b.create("german_empire").unwrap();
    // Set the exporting markets' sugar surplus and deplete import stocks. Keep the opening's population,
    // production, budgets, route profiles and every other commodity.
    let sellers = [w.market_unit_at(NEW_YORK).unwrap(), "swiss_confederation"];
    let mut save = w.snapshot();
    for pair in entry(&mut save["markets"], "market_states")[1].as_array_mut().unwrap() {
        let market = &mut pair[1];
        let unit = entry(market, "source_economic_aggregate_id").as_str().unwrap();
        let stock = if unit == sellers[0] || (rail_supply && unit == sellers[1]) { 100_000_000. } else { 0. };
        *entry(entry(market, "inventory"), SUGAR) = encode_number(stock);
    }
    let w = b.restore_native(serde_json::from_value(save).unwrap()).unwrap();
    (b, w)
}

fn price(w: &InitialWorld, place: &str) -> i64 {
    w.administrative_market_quote(w.administrative_opening.places[place], SUGAR).unwrap().unit_centimes
}

fn sugar_to<'a>(w: &'a InitialWorld, place: &str) -> Option<&'a crate::formal_macro::Shipment> {
    w.macro_economy.shipments().iter().find(|s| s.commodity == SUGAR
        && s.carriage.as_ref().and_then(|c| c.centers.as_ref()).is_some_and(|[_,to]| to == place))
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
fn daily_orders_pay_and_book_intercontinental_shipping_and_rail() {
    let (b, mut w) = opening(true);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let us = w.market_unit_at(NEW_YORK).unwrap();
    for (exporting_unit, place, mode) in [(us, BERLIN, TransportMode::Shipping), (us, TOKYO, TransportMode::Shipping), ("swiss_confederation", ROME, TransportMode::Rail)] {
        let row = w.macro_economy.shipments().iter().find(|s| {
            let Some(c) = &s.carriage else { return false };
            s.commodity == SUGAR && s.origin == exporting_unit && c.centers.as_ref().is_some_and(|[_,to]| to == place)
                && w.transport.plan(c.reservation).unwrap().route().legs.iter().any(|leg| leg.mode == mode)
        }).unwrap_or_else(|| panic!("missing {mode:?} order for {place}"));
        let c = row.carriage.as_ref().unwrap();
        let plan = w.transport.plan(c.reservation).unwrap();
        assert!(plan.route().legs.iter().any(|leg| leg.mode == mode), "{place}: {:?}",plan.route().legs);
        assert!(row.units >= 1. && row.value_centimes > 0 && c.fare_centimes > 0);
        let read = w.trade_shipments().find(|s| s.shipment.id == row.id).unwrap();
        assert!(read.goods_payment.is_some() && read.freight_payment.is_some());
        assert!(w.commodity_carriages(SUGAR).contains(&c.reservation));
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
    assert_eq!(w.macro_economy.shipments(), restored.unwrap().macro_economy.shipments());
}

#[test]
fn directional_blockade_and_embargo_reprice_and_stop_imports() {
    let (b, mut w) = opening(false);
    let base = price(&w, BERLIN);
    restrict(&mut w, BERLIN, NEW_YORK, TreatyKind::Embargo, false);
    assert_eq!(price(&w, BERLIN), base);
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Blockade, false);
    let blocked = price(&w, BERLIN);
    assert!(blocked > base, "{blocked} <= {base}");
    let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(price(&restored, BERLIN), blocked);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(sugar_to(&w, BERLIN).is_none());
    let asia = sugar_to(&w, TOKYO).unwrap();
    let shipment = asia.id.clone();
    let reservation = asia.carriage.as_ref().unwrap().reservation;
    restrict(&mut w, NEW_YORK, TOKYO, TreatyKind::Embargo, false);
    if w.transport.held(reservation).is_none() {
        let next = w.transport.plan(reservation).unwrap().route().legs[0].profile.travel_minutes;
        w.advance_migrated_domains(i64::from(next), &BTreeMap::new()).unwrap();
    }
    let held = w.trade_shipments().find(|s| s.shipment.id == shipment).unwrap();
    assert!(held.shipment.carriage.as_ref().unwrap().held && held.refund.is_some());
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Blockade, true);
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(sugar_to(&w, BERLIN).is_none());
}

#[test]
fn broken_bridge_reprices_rail_import_and_preserves_paid_custody() {
    let (b, mut w) = opening(true);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let row = sugar_to(&w, ROME).unwrap();
    let id = row.id.clone();
    let c = row.carriage.as_ref().unwrap();
    let reservation = c.reservation;
    let plan = w.transport.plan(reservation).unwrap();
    let leg = plan.route().legs.iter().find(|leg| leg.mode == TransportMode::Rail
        && !(w.transport.moving(reservation) && leg.segment_id == plan.route().legs[0].segment_id)).unwrap();
    let bridge = leg.segment_id.clone();
    let before = price(&w, ROME);
    w.apply_segment_availability(&bridge, SegmentAvailability { open:false, capacity_units:0, cause:Some(InterruptionCause::BrokenBridge) }).unwrap();
    assert!(price(&w, ROME) > before, "bridge {bridge}, before {before}, after {}", price(&w, ROME));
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
