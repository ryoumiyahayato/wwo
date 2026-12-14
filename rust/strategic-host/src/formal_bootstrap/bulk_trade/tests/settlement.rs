use super::*;
use crate::{formal_ledger::TRANSPORT_ACCOUNT, formal_macro::SettlementMode};

fn stock(w: &InitialWorld, place: &str) -> String {
    w.stock_center(w.market_unit_at(place).unwrap(), place)
}

#[derive(Debug, PartialEq)]
struct Balance {
    local: f64,
    domestic: f64,
    capital: f64,
    receipts: i64,
    sales: f64,
}

fn balance(w: &InitialWorld, key: &str) -> Balance {
    let node = &w.macro_economy.local[key];
    Balance {
        local: node.goods[SUGAR].inventory,
        domestic: w.macro_economy.markets()[&node.unit].commodities[SUGAR].inventory,
        capital: node.producer_cash, receipts: node.receipts_due, sales: node.sales,
    }
}

fn resume(b: &WorldBootstrap, w: &InitialWorld) -> InitialWorld {
    use crate::formal_save::{read_native_slot, write_native_slot};
    let suffix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let slot = std::env::temp_dir().join(format!("wwo-transfer-{}-{suffix}.bin", std::process::id()));
    write_native_slot(&slot, w).unwrap();
    let loaded = read_native_slot(&slot, b);
    std::fs::remove_file(slot).unwrap();
    let loaded = loaded.unwrap();
    assert_eq!(loaded.macro_economy.shipments(), w.macro_economy.shipments());
    loaded
}

fn deliver_once(w: &mut InitialWorld, source: &str, target: &str, before: [Balance; 2], units: f64) {
    let [mut withdrawn, mut received] = before;
    withdrawn.local -= units;
    withdrawn.domestic -= units;
    let rows = w.macro_economy.shipments();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].units, units);
    assert_eq!(balance(w, source), withdrawn);
    assert_eq!(balance(w, target), received);
    let c = rows[0].carriage.as_ref().unwrap();
    let id = c.reservation;
    let plan = w.transport.plan(id).unwrap();
    let arrival = plan.arrival_minute();
    let slots = w.macro_economy.freight_mass(SUGAR).unwrap().slots(units).unwrap();
    assert_eq!(plan.load_units(), slots);
    assert!(w.transport.traffic(id) == Some(Traffic::Trade));
    let schedule: Vec<_> = plan.route().legs.iter().map(|leg| {
        let entry = w.transport.reserved_legs(&leg.segment_id).find(|r| r.id == id).unwrap();
        assert_eq!(entry.load_units, slots);
        (leg.segment_id.clone(), entry.starts)
    }).collect();
    for (segment, starts) in &schedule {
        w.transport.advance(*starts);
        assert_eq!(w.transport.occupied_units(segment), slots);
        assert_eq!(balance(w, target), received);
    }
    received.local += units;
    received.domestic += units;
    w.transport.advance(arrival);
    for _ in 0..2 {
        w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, arrival).unwrap();
        assert!(w.macro_economy.shipments().is_empty());
        assert_eq!(w.macro_economy.last_arrivals().len(), 1);
        assert_eq!(balance(w, target), received);
        assert_eq!(balance(w, source), withdrawn);
        assert!(w.transport.plan(id).is_none());
        for (segment, _) in &schedule {
            assert_eq!(w.transport.occupied_units(segment), 0);
            assert!(!w.transport.reserved_legs(segment).any(|r| r.id == id));
        }
    }
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
    let (cash, authorized) = w.ledger.cash_conservation();
    assert_eq!(cash, authorized);
}

#[test]
fn direct_allocation_survives_detention_without_fare_or_refund() {
    let (b, mut w) = opening(false);
    let source = stock(&w, NEW_YORK);
    let target = stock(&w, BERLIN);
    let before = [balance(&w, &source), balance(&w, &target)];
    let ledger = w.ledger.snapshot();
    assert!(w.dispatch_allocation(BERLIN, NEW_YORK, SUGAR, 1_000).is_err());
    assert!(w.dispatch_allocation(NEW_YORK, BERLIN, SUGAR, 0).is_err());
    assert!(w.transport.reservation_ids().next().is_none());
    w.dispatch_allocation(NEW_YORK, BERLIN, SUGAR, 2_500).unwrap();
    let row = &w.macro_economy.shipments()[0];
    let c = row.carriage.as_ref().unwrap();
    assert_eq!(c.settlement, SettlementMode::DirectAllocation);
    assert_eq!((row.value_centimes, c.fare_centimes), (0, 0));
    let id = c.reservation;
    let plan = w.transport.plan(id).unwrap();
    assert!(plan.fare_centimes() > 0);
    assert!(plan.route().legs.iter().any(|l| l.mode == TransportMode::Shipping));
    let mut w = resume(&b, &w);
    w.transport.stop(id).unwrap();
    let when = w.transport.next_event().unwrap_or(0);
    w.transport.advance(when);
    w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, when).unwrap();
    assert!(w.transport.held(id).is_some());
    assert!(w.transport.unused_fare(id).unwrap() > 0);
    assert!(w.bulk_inbound().is_empty());
    let policy = w.trade_policy();
    w.macro_economy.retry_held(&mut w.transport, &mut w.ledger, when, &policy).unwrap();
    assert!(w.transport.plan(id).is_none());
    deliver_once(&mut w, &source, &target, before, 2.5);
    w.assess_arrivals(0).unwrap();
    assert!(ledger == w.ledger.snapshot());
}

#[test]
fn internal_reference_uses_only_named_accounts_and_actual_fare() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("british_isles_1900").unwrap();
    let seller = w.market_org_id("organization:opening_london_merchant").unwrap();
    let buyer = w.market_org_id("organization:opening_berlin_merchant").unwrap();
    let payee = w.market_firm(&seller).unwrap();
    let payer = w.market_firm(&buyer).unwrap();
    assert!(w.market_org_id(&payer.firm).is_err());
    let source = stock(&w, "place:london");
    let target = stock(&w, BERLIN);
    let before = [balance(&w, &source), balance(&w, &target)];
    let ledger = w.ledger.snapshot();
    let schedule = serde_json::to_value(w.transport.state()).unwrap();
    assert!(w.dispatch_reference(&seller, &buyer, SUGAR, 1_250, 0).is_err());
    assert!(w.dispatch_reference(&seller, &buyer, SUGAR, 1_250, 101).is_err());
    assert!(w.macro_economy.shipments().is_empty());
    assert!(w.transport.reservation_ids().next().is_none());
    assert_eq!(balance(&w, &source), before[0]);
    assert_eq!(schedule, serde_json::to_value(w.transport.state()).unwrap());
    assert!(ledger == w.ledger.snapshot());

    w.ledger.issue_currency("test:internal-capital", &payer.account, 100_000, 0).unwrap();
    let postings = w.ledger.posting_count();
    let cash = |w: &InitialWorld, firm: &str| w.ledger.default_account(firm).unwrap().cash;
    let opening = [cash(&w, &payer.firm), cash(&w, &payee.firm), cash(&w, "service:formal_transport")];
    w.dispatch_reference(&seller, &buyer, SUGAR, 1_250, 101).unwrap();
    let row = &w.macro_economy.shipments()[0];
    let c = row.carriage.as_ref().unwrap();
    let plan = w.transport.plan(c.reservation).unwrap();
    let fare = plan.fare_centimes();
    assert!(fare > 0);
    assert!(plan.route().legs.iter().any(|l| l.mode == TransportMode::Rail));
    assert_eq!(row.value_centimes, 127);
    assert!(w.ledger.has_payment(&format!("goods:{}", row.id), &payer.account, &payee.account, 127, "goods", &row.id));
    assert!(w.ledger.has_payment(&format!("carriage:{}", c.reservation), &payer.account, TRANSPORT_ACCOUNT, fare, "freight", &row.id));
    let mut w = resume(&b, &w);
    deliver_once(&mut w, &source, &target, before, 1.25);
    assert_eq!(w.ledger.posting_count(), postings + 2);
    assert_eq!(cash(&w, &payer.firm), opening[0] - 127 - fare);
    assert_eq!(cash(&w, &payee.firm), opening[1] + 127);
    assert_eq!(cash(&w, "service:formal_transport"), opening[2] + fare);
}
