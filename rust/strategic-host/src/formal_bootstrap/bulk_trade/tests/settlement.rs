use super::*;
use crate::{formal_bootstrap::finance::TaxRates, formal_ledger::{Ledger, TRANSPORT_ACCOUNT}, formal_macro::SettlementMode};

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
    let paid_liner = c.fare_centimes > 0 && plan.pooled_steam();
    let slots = w.macro_economy.freight_mass(SUGAR).unwrap().slots(units).unwrap();
    assert_eq!(plan.load_units(), slots);
    assert!(w.transport.traffic(id) == Some(Traffic::Trade));
    let schedule: Vec<_> = plan.route().legs.iter().map(|leg| {
        let entry = w.transport.reserved_legs(&leg.segment_id).find(|r| r.id == id).unwrap();
        assert_eq!(entry.load_units, slots);
        (leg.segment_id.clone(), entry.starts)
    }).collect();
    for (index, (segment, starts)) in schedule.iter().enumerate() {
        if paid_liner {
            w.advance_paid_transport(*starts);
            w.macro_economy.validate_pooled_bunkers(&w.ledger, &w.transport, id).unwrap();
            // The fuel seller earns only the coal receipt, never the sugar invoice.
            if let Some((_, _, call, _, boarded)) = w.transport.booked_bunker_calls(id)
                .find(|(leg, ..)| *leg == index)
            {
                assert!(boarded);
                let receipt = format!("marine_bunker_call:{id}:{index}");
                let amount = w.ledger.payment(&receipt).unwrap().amount;
                if call.center == source { withdrawn.receipts += amount; }
                if call.center == target { received.receipts += amount; }
            }
        } else {
            w.transport.advance(*starts);
        }
        assert_eq!(w.transport.occupied_units(segment), slots);
        assert_eq!(balance(w, target), received);
    }
    received.local += units;
    received.domestic += units;
    if paid_liner { w.advance_paid_transport(arrival); } else { w.transport.advance(arrival); }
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
fn p70_reference_timeout_reverses_only_the_named_invoice() {
    let (_, mut w) = opening(false);
    let seller = w.market_firm(&w.market_org_id("organization:opening_london_merchant").unwrap()).unwrap();
    let buyer = w.market_firm(&w.market_org_id("organization:opening_berlin_merchant").unwrap()).unwrap();
    w.ledger.issue_currency("test:held-capital", &buyer.account, 100_000, 0).unwrap();
    let accounts = [seller.firm.clone(), buyer.firm.clone()];
    let cash = |w: &InitialWorld| accounts.each_ref().map(|id| w.ledger.default_account(id).unwrap().cash);
    let before = cash(&w);
    let source = stock(&w, NEW_YORK);
    let target = stock(&w, BERLIN);
    let origin = w.macro_economy.local[&source].unit.clone();
    let receiver = w.macro_economy.local[&target].unit.clone();
    let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
    let cargo = crate::formal_macro::Cargo { origin: &origin, receiver: &receiver, commodity: SUGAR, units: 10.,
        centers: Some([NEW_YORK.into(), BERLIN.into()]), stock_markets: Some([source.clone(), target.clone()]) };
    let mode = SettlementMode::InternalReference(Box::new(crate::formal_macro::Agreement { seller, buyer, unit_centimes: 101 }));
    w.macro_economy.dispatch_cargo(cargo, plan, mode, 1010, &mut w.transport, &mut w.ledger, 0).unwrap();
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    assert_eq!(cash(&w), [before[0] + 1010, before[1] - 1010]);
    let policy = w.trade_policy();
    w.macro_economy.retry_held(&mut w.transport, &mut w.ledger, 2 * MINUTES_PER_DAY, &policy).unwrap();
    assert_eq!(cash(&w), before);
    assert!(w.transport.reservation_ids().next().is_none());
    assert!(w.macro_economy.shipments().is_empty());
    let (cash, issued) = w.ledger.cash_conservation();
    assert_eq!(cash, issued);
}

#[test]
fn p70_midroute_detention_routes_home_or_liquidates_in_place() {
    for outcome in ["return", "sale", "damage"] {
        let (_, mut w) = opening(false);
        let source = stock(&w, NEW_YORK);
        let target = stock(&w, BERLIN);
        let origin = w.macro_economy.local[&source].unit.clone();
        let receiver = w.macro_economy.local[&target].unit.clone();
        let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
        let first = plan.first_departure_minute();
        let home = plan.route().from.clone();
        let initial = balance(&w, &source).local;
        w.macro_economy.book_trade(&origin, &receiver, SUGAR, 10., 3000, plan,
            Some([NEW_YORK.into(), BERLIN.into()]), Some([source.clone(), target.clone()]),
            &mut w.transport, &mut w.ledger, 0).unwrap();
        let id = w.macro_economy.shipments()[0].carriage.as_ref().unwrap().reservation;
        w.transport.advance(first);
        w.transport.stop(id).unwrap();
        let at = w.transport.next_event().unwrap();
        w.transport.advance(at);
        w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, at).unwrap();
        let station = w.transport.held(id).unwrap().to_owned();
        assert_ne!(station, home);
        let mut policy = TradePolicy::default();
        for place in [NEW_YORK, BERLIN, &station, &home] {
            policy.owners.insert(place.into(), vec![place.into()]);
        }
        let mut prohibit = |from: &str, to: &str| {
            policy.restrictions.entry(from.into()).or_default().entry(to.into()).or_default().embargo = true;
        };
        prohibit(NEW_YORK, BERLIN);
        if outcome != "return" { prohibit(&station, &home); }
        let local = w.transport.freight_unit(&station).unwrap().to_string();
        let mut shelf = format!("market:center:{station}");
        if !w.macro_economy.local.contains_key(&shelf) { shelf = w.macro_economy.markets()[&local].id.clone(); }
        let prior = balance(&w, &shelf).local;
        if outcome == "damage" { w.macro_economy.local.get_mut(&shelf).unwrap().producer_cash = 0.; }
        let expiry = at + 2 * MINUTES_PER_DAY;
        w.macro_economy.retry_held(&mut w.transport, &mut w.ledger, expiry, &policy).unwrap();
        assert!(w.transport.plan(id).is_none());
        assert!(w.bulk_inbound().is_empty());
        if outcome == "return" {
            let c = w.macro_economy.shipments()[0].carriage.clone().unwrap();
            assert!(c.returning);
            w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
            w.transport.advance(c.arrival_minute);
            w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, c.arrival_minute).unwrap();
            assert_eq!(balance(&w, &source).local, initial);
        } else {
            let sold = outcome == "sale";
            assert_eq!(balance(&w, &shelf).local, prior + if sold { 10. } else { 0. });
            assert_eq!(balance(&w, &target).receipts > 0, sold);
        }
        assert!(w.transport.reservation_ids().next().is_none());
        assert!(w.macro_economy.shipments().is_empty());
        assert!(w.macro_economy.last_arrivals().is_empty());
        let (cash, issued) = w.ledger.cash_conservation();
        assert_eq!(cash, issued);
    }
}

#[test]
fn p70_embargo_timeout_returns_once_and_releases_every_leg() {
    for direct in [false, true] {
        let (b, mut w) = opening(direct);
        let (from, to, source, modes) = if direct {
            let us = stock(&w, NEW_YORK);
            let de = stock(&w, BERLIN);
            let before = [balance(&w, &us), balance(&w, &de)];
            let ledger = w.ledger.snapshot();
            let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
            assert!(plan.route().legs.iter().any(|l| l.mode == TransportMode::Shipping));
            let origin = w.macro_economy.local[&us].unit.clone();
            let receiver = w.macro_economy.local[&de].unit.clone();
            let cargo = crate::formal_macro::Cargo { origin: &origin, receiver: &receiver, commodity: SUGAR, units: 10.,
                centers: Some([NEW_YORK.into(), BERLIN.into()]), stock_markets: Some([us.clone(), de.clone()]) };
            let err = w.macro_economy.dispatch_cargo(cargo, plan, SettlementMode::DirectAllocation, 0,
                &mut w.transport, &mut w.ledger, 0).unwrap_err();
            assert!(err.to_string().contains("海运燃料及运河通行须有实付运费"));
            assert_eq!([balance(&w, &us), balance(&w, &de)], before);
            assert!(w.macro_economy.shipments().is_empty() && w.transport.reservation_ids().next().is_none());
            assert!(w.ledger.snapshot() == ledger);
            let swiss = "swiss_confederation";
            // The national shelf connects to the railway via its domestic
            // feeder. Allow inland transfers, never an unpaid sea passage.
            (w.transport.network().area_node(swiss).unwrap().to_owned(), ROME,
                w.macro_economy.markets()[swiss].id.clone(), ModeSet::ALL.without(TransportMode::Shipping))
        } else {
            (NEW_YORK.to_owned(), BERLIN, stock(&w, NEW_YORK), ModeSet::ALL)
        };
        let target = stock(&w, to);
        let before = [balance(&w, &source), balance(&w, &target)];
        // Both contracts start one minute in the future. An embargo while
        // already moving takes effect only at the next station.
        let origin = w.macro_economy.local[&source].unit.clone();
        let receiver = w.macro_economy.local[&target].unit.clone();
        let plan = w.transport.quote_service(&from, to, modes, 10, 1, Traffic::Trade)
            .unwrap_or_else(|e| panic!("embargo route {from} -> {to}, {modes:?}: {e}"));
        assert_eq!(plan.route().legs.iter().any(|l| l.mode == TransportMode::Shipping), !direct);
        if direct {
            assert!(plan.route().legs.iter().any(|l| matches!(l.mode,
                TransportMode::Rail | TransportMode::Road | TransportMode::InlandWaterway)));
        }
        let cargo = crate::formal_macro::Cargo { origin: &origin, receiver: &receiver, commodity: SUGAR, units: 10.,
            centers: Some([from, to.into()]), stock_markets: Some([source.clone(), target.clone()]) };
        let (mode, invoice) = if direct { (SettlementMode::DirectAllocation, 0) } else { (SettlementMode::OpenMarket, 3000) };
        assert!(w.funded_bunker_calls().is_empty(), "a quote cannot fund a bunker order");
        w.macro_economy.dispatch_cargo(cargo, plan, mode, invoice, &mut w.transport, &mut w.ledger, 0).unwrap();
        assert_eq!(balance(&w, &source).local, before[0].local - 10.);
        let ledger = w.ledger.snapshot();
        let ticket = w.macro_economy.shipments()[0].carriage.as_ref().unwrap().reservation;
        let booked: Vec<_> = w.transport.booked_bunker_calls(ticket)
            .map(|(_,_,call,at,loaded)| { assert!(!loaded); (at,call.center.as_str(),call.kg) }).collect();
        assert_eq!(booked.is_empty(),direct);
        assert_eq!(w.funded_bunker_calls().into_iter()
            .map(|(at,call)|(at,call.center.as_str(),call.kg)).collect::<Vec<_>>(),booked);
        let orders = BunkerOrders::funded(&w);
        for &(_,center,_) in &booked {
            let kg: i64 = booked.iter().filter(|row|row.1==center).map(|row|row.2).sum();
            assert!((orders.target(center,"coal") * 1000. - kg as f64).abs() < 1e-6);
            let mut covered = 0.;
            for &(at,_,kg) in booked.iter().filter(|row|row.1==center) {
                assert_eq!(orders.deadline(center,"coal",covered),Some(at-1));
                covered += kg as f64 / 1000.;
            }
            assert_eq!(orders.deadline(center,"coal",covered),None);
        }
        assert!(w.ledger.snapshot() == ledger);
        restrict(&mut w, if direct { ZURICH } else { NEW_YORK }, to, TreatyKind::Embargo, false);
        assert!(w.macro_economy.shipments()[0].carriage.as_ref().unwrap().held);
        assert!(w.funded_bunker_calls().is_empty());
        let mut w = resume(&b, &w);
        assert!(w.funded_bunker_calls().is_empty());
        let c = w.macro_economy.shipments()[0].carriage.clone().unwrap();
        let id = c.reservation;
        assert_eq!(c.fare_centimes == 0, direct);
        if !direct {
            let payer = Ledger::market_account_id(&w.macro_economy.markets()[&receiver].id);
            let lot = &w.macro_economy.shipments()[0].id;
            assert!(w.ledger.has_payment(&format!("carriage:{id}"), &payer, TRANSPORT_ACCOUNT, c.fare_centimes, "freight", lot));
            assert!(w.ledger.has_payment(&format!("held-refund:{id}"), TRANSPORT_ACCOUNT, &payer, c.fare_centimes, "cargo_refund", lot));
        }
        let legs: Vec<_> = w.transport.plan(id).unwrap().route().legs.iter().map(|leg| leg.segment_id.clone()).collect();
        let expiry = c.held_since.unwrap() + 2 * MINUTES_PER_DAY;
        let policy = w.trade_policy();
        for at in [expiry - 1, expiry, expiry + 1] {
            w.macro_economy.retry_held(&mut w.transport, &mut w.ledger, at, &policy).unwrap();
            assert_eq!(w.transport.plan(id).is_some(), at < expiry);
        }
        for leg in legs {
            assert_eq!(w.transport.occupied_units(&leg), 0);
            assert!(!w.transport.reserved_legs(&leg).any(|r| r.id == id));
        }
        assert!(w.macro_economy.shipments().is_empty());
        assert!(w.macro_economy.last_arrivals().is_empty());
        let after = [balance(&w, &source), balance(&w, &target)];
        assert_eq!(after[0].local, before[0].local);
        assert_eq!(after[1].local, before[1].local);
        assert_eq!(after[0].receipts, before[0].receipts);
        assert_eq!(after[1].capital + after[1].receipts as f64, before[1].capital + before[1].receipts as f64);
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }
}

#[test]
fn p70_duty_enters_weighted_cost_once_before_payment() {
    let (_, mut w) = opening(false);
    let source = stock(&w, NEW_YORK);
    let target = stock(&w, BERLIN);
    let origin = w.macro_economy.local[&source].unit.clone();
    let receiver = w.macro_economy.local[&target].unit.clone();
    w.macro_economy.set_test_local_inventory(&target, SUGAR, 5.);
    w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(SUGAR).unwrap().set_price(1.);
    let mut total = 5.;
    let mut arrival = 0;
    for value in [3000, 4000] {
        let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
        let duty: i64 = w.import_duties(&origin, &receiver, Some((NEW_YORK, BERLIN)), value).iter().map(|x| x.1).sum();
        assert!(duty > 0);
        total += (value + plan.fare_centimes() + duty) as f64;
        arrival = arrival.max(plan.arrival_minute());
        w.macro_economy.book_trade(&origin, &receiver, SUGAR, 10., value, plan,
            Some([NEW_YORK.into(), BERLIN.into()]), Some([source.clone(), target.clone()]),
            &mut w.transport, &mut w.ledger, 0).unwrap();
    }
    w.transport.advance(arrival);
    w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, arrival).unwrap();
    w.assess_arrivals(0).unwrap();
    let cost = |w: &InitialWorld| w.macro_economy.local[&target].goods[SUGAR].input_price();
    assert!((cost(&w) * 25. - total).abs() < 1e-8);
    let funds = w.macro_economy.trade_budget(&receiver, &w.ledger);
    w.settle_customs().unwrap();
    assert!(w.macro_economy.trade_budget(&receiver, &w.ledger) < funds);
    assert!((cost(&w) * 25. - total).abs() < 1e-8);
    let (cash, authorized) = w.ledger.cash_conservation();
    assert_eq!(cash, authorized);
}

#[test]
fn p70_far_inbound_cannot_cancel_spot_or_duplicate_forward_orders() {
    assert_eq!(uncovered(10., 4., 12., 1.), 3.);
    assert_eq!(uncovered(10., 4., 12., 4.), 0.);
    assert_eq!(uncovered(10., 4., 3., 2.), 7.);
    let (_, mut w) = opening(false);
    w.dispatch_allocation(NEW_YORK, BERLIN, SUGAR, 2_500).unwrap();
    let row = &w.macro_economy.shipments()[0];
    let key = (stock(&w, BERLIN), SUGAR.to_owned());
    let eta = row.carriage.as_ref().unwrap().arrival_minute;
    assert_eq!(w.inbound_by(eta - 1).soon.get(&key), None);
    assert_eq!(w.inbound_by(eta).soon[&key], 2.5);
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
    let paid_book = w.macro_economy.commodity_orders(&source, SUGAR);
    let departures = w.macro_economy.local[&source].goods[SUGAR].exports;
    w.dispatch_allocation(NEW_YORK, BERLIN, SUGAR, 2_500).unwrap();
    // A real physical departure is not another paid order at the origin.
    assert_eq!(w.macro_economy.local[&source].goods[SUGAR].exports, departures + 2.5);
    assert_eq!(w.macro_economy.commodity_orders(&source, SUGAR), paid_book);
    let row = &w.macro_economy.shipments()[0];
    let c = row.carriage.as_ref().unwrap();
    assert_eq!(c.settlement, SettlementMode::DirectAllocation);
    assert_eq!((row.value_centimes, c.fare_centimes), (0, 0));
    let id = c.reservation;
    let plan = w.transport.plan(id).unwrap();
    assert!(plan.fare_centimes() > 0);
    assert!(plan.route().legs.iter().any(|l| l.mode == TransportMode::Shipping));
    let mut w = resume(&b, &w);
    assert_eq!(w.macro_economy.commodity_orders(&source, SUGAR), paid_book);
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
    let paid_orders = w.macro_economy.commodity_orders(&source, SUGAR).0;
    w.dispatch_reference(&seller, &buyer, SUGAR, 1_250, 101).unwrap();
    assert!((w.macro_economy.commodity_orders(&source, SUGAR).0 - paid_orders - 1.25).abs() < 1e-8);
    let row = &w.macro_economy.shipments()[0];
    let c = row.carriage.as_ref().unwrap();
    let plan = w.transport.plan(c.reservation).unwrap();
    let fare = plan.fare_centimes();
    assert!(fare > 0);
    assert!(plan.route().legs.iter().any(|l| l.mode == TransportMode::Rail));
    assert_eq!(row.value_centimes, 127);
    assert!(w.ledger.has_payment(&format!("goods:{}", row.id), &payer.account, &payee.account, 127, "goods", &row.id));
    assert!(w.ledger.has_payment(&format!("carriage:{}", c.reservation), &payer.account, TRANSPORT_ACCOUNT, fare, "freight", &row.id));
    assert_eq!(w.ledger.posting_count(), postings + 2);
    assert_eq!(cash(&w, "service:formal_transport"), opening[2] + fare);
    assert!(plan.pooled_steam());
    let calls: Vec<_> = w.transport.booked_bunker_calls(c.reservation).map(|(index, _, call, at, boarded)| {
        assert!(!boarded);
        assert_eq!(call.good, "coal");
        let supplier = Ledger::market_account_id(&w.macro_economy.markets()[&call.unit].id);
        (format!("marine_bunker_call:{}:{index}", c.reservation), supplier, at, call.estimate)
    }).collect();
    assert!(!calls.is_empty());
    let mut w = resume(&b, &w);
    deliver_once(&mut w, &source, &target, before, 1.25);
    let mut fuel = 0;
    for (receipt, supplier, at, amount) in &calls {
        assert!(w.ledger.has_payment(receipt, TRANSPORT_ACCOUNT, supplier, *amount, "goods", "coal"));
        assert_eq!(w.ledger.payment_minute(receipt), Some(*at));
        fuel += *amount;
    }
    assert_eq!(w.ledger.posting_count(), postings + 2 + calls.len());
    assert_eq!(cash(&w, &payer.firm), opening[0] - 127 - fare);
    assert_eq!(cash(&w, &payee.firm), opening[1] + 127);
    assert_eq!(cash(&w, "service:formal_transport"), opening[2] + fare - fuel);
}

#[test]
fn treasury_relief_lands_once_without_warehouse_capital() -> io::Result<()> {
    let (bootstrap, mut w) = opening(false);
    let source = stock(&w, NEW_YORK);
    let target = stock(&w, BERLIN);
    let district = w.administrative_opening.places[BERLIN];
    let owner = w.administration().get(district).unwrap().controlling_government_org_id.clone().unwrap();
    let payer = w.ledger.treasury_account(&owner)?;
    let unit = w.macro_economy.local[&target].unit.clone();
    w.macro_economy.fund_scenario_treasury(&unit, &mut w.ledger, &payer, 0, 100_000)?;
    let good = "wheat";
    w.macro_economy.set_test_local_inventory(&target, good, 0.);
    w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(good).unwrap().demanded = 2.;
    w.macro_economy.local.get_mut(&source).unwrap().goods.get_mut(good).unwrap().set_price(120.25);
    w.refresh_administrative_markets();
    let before = w.ledger.cash_conservation();
    let source_stock = w.macro_economy.local[&source].goods[good].inventory;
    let due = w.macro_economy.local[&source].receipts_due;
    let capital = w.macro_economy.local[&target].producer_cash;
    let available = w.ledger.default_account(&owner).unwrap().available;
    let destination = w.relief_endpoint(&target, Some(&owner))?;
    let policy = w.trade_policy();
    assert_eq!(w.relief_departure(&target, good, &destination, &policy), None);
    assert_eq!(w.relief_departure(&source, good, &destination, &policy),
        Some(w.relief_endpoint(&source, None)?.2));
    let quote = w.quote_relief_freight(&owner, &source, &target, good, 2000, available)?;
    assert_eq!(quote.total, quote.goods + quote.fare + quote.duty + quote.premium);
    assert_eq!(quote.goods, w.retail_quote_at(&w.macro_economy.local[&source].unit, &source, good, 2000)?.amount_centimes);
    assert!(quote.premium > 0 && quote.fare > 0);
    assert!(w.quote_relief_freight(&owner, &source, &target, good, 2000, quote.total-1).is_err());
    let mut altered = quote.clone();
    altered.fare -= 1;
    assert!(w.dispatch_relief_freight(altered).is_err());
    assert_eq!(w.ledger.default_account(&owner).unwrap().available, available);
    let paid_orders = w.macro_economy.commodity_orders(&source, good).0;
    let id = w.dispatch_relief_freight(quote.clone())?;
    assert!((w.macro_economy.commodity_orders(&source, good).0 - paid_orders - 2.).abs() < 1e-8);
    assert!(w.dispatch_relief_freight(quote.clone()).is_err());
    assert_eq!(w.ledger.default_account(&owner).unwrap().available, available - quote.total);
    assert_eq!(w.ledger.held_import_duty(&id, &payer)?, quote.duty);
    assert_eq!(w.macro_economy.local[&source].goods[good].inventory, source_stock - 2.);
    assert_eq!(w.macro_economy.local[&source].receipts_due, due + quote.goods);
    assert_eq!(w.macro_economy.local[&target].producer_cash, capital);
    assert_eq!(w.relief_freight(&owner, &target).next().unwrap().2, quote.total);
    assert!(!w.inbound_by(i64::MAX).all.contains_key(&(target.clone(), good.into())));
    let mut damaged = w.snapshot();
    let shipment = &mut entry(&mut damaged["markets"], "shipments")[1][0];
    entry(entry(shipment, "carriage"), "settlement")["relief"]["cap"] = (available+1).into();
    assert!(bootstrap.restore_native(serde_json::from_value(damaged)?).is_err());
    let mut damaged = w.snapshot();
    let shipment = &mut entry(&mut damaged["markets"], "shipments")[1][0];
    entry(entry(shipment, "carriage"), "settlement")["relief"]["custody_since"] = 0.into();
    assert!(bootstrap.restore_native(serde_json::from_value(damaged)?).is_err());
    let mut w = resume(&bootstrap, &w);
    assert_eq!(w.trade_shipments().find(|r| r.shipment.id == id).unwrap().goods_payment.unwrap().amount, quote.goods);
    let mut blocked = resume(&bootstrap, &w);
    restrict(&mut blocked, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    let policy = blocked.trade_policy();
    assert_eq!(blocked.relief_departure(&source, good, &destination, &policy), None);
    let ticket = blocked.macro_economy.shipments()[0].carriage.as_ref().unwrap().reservation;
    let underway = blocked.transport.moving(ticket);
    let mut spent = 0;
    if underway {
        // An embargo cannot unload a moving train between stations.
        let plan = blocked.transport.plan(ticket).unwrap();
        spent = plan.leg_fare(0);
        let first = blocked.transport.reserved_legs(&plan.route().legs[0].segment_id)
            .find(|leg| leg.id == ticket).unwrap().ends;
        blocked.advance_paid_transport(first);
        blocked.macro_economy.settle_transport(&mut blocked.transport, &mut blocked.ledger, first)?;
    }
    let held = blocked.macro_economy.shipments()[0].carriage.as_ref().unwrap();
    assert!(held.held);
    let expiry = held.held_since.unwrap() + 2 * MINUTES_PER_DAY;
    assert!(blocked.ledger.has_payment(&format!("held-refund:{ticket}"), TRANSPORT_ACCOUNT,
        &payer, quote.fare - spent, "cargo_refund", &id));
    blocked.retry_trade_orders(expiry - 1, &policy)?;
    assert_eq!(blocked.relief_pending_units(&target, good), 2.);
    assert_eq!(blocked.relief_freight(&owner, &target).next().unwrap().2, quote.total - quote.fare + spent);
    assert_eq!(blocked.ledger.held_import_duty(&id, &payer)?, quote.duty);
    blocked.retry_trade_orders(expiry, &policy)?;
    if underway {
        let c = blocked.macro_economy.shipments()[0].carriage.clone().unwrap();
        assert!(c.returning && c.reservation != ticket);
        assert_eq!(blocked.relief_pending_units(&target, good), 0.);
        assert_eq!(blocked.ledger.held_import_duty(&id, &payer)?, 0);
        assert!(blocked.ledger.has_payment(&format!("carriage:{}", c.reservation), &payer,
            TRANSPORT_ACCOUNT, c.fare_centimes, "freight", &id));
        spent += c.fare_centimes;
        blocked.advance_paid_transport(c.arrival_minute);
        blocked.macro_economy.settle_transport(&mut blocked.transport, &mut blocked.ledger, c.arrival_minute)?;
    }
    let (retained, arrived, cost) = blocked.relief_freight(&owner, &target).next().unwrap();
    assert!(!arrived && retained.relief_in_custody() && retained.id == id);
    assert_eq!(cost, quote.goods + quote.premium + spent);
    let retained = retained.reload_relief_invoice()?;
    let receipt = retained.carriage.as_ref().unwrap().reservation;
    let now = if underway { retained.carriage.as_ref().unwrap().arrival_minute } else { expiry };
    assert_eq!(retained.custody_units(now), 2.);
    assert_eq!(blocked.relief_pending_units(&target, good), 0.);
    blocked.macro_economy.validate_transport(&blocked.transport, &blocked.ledger)?;
    blocked.retry_trade_orders(now, &policy)?;
    assert_eq!(&blocked.macro_economy.shipments()[0], &retained);
    assert_eq!(blocked.ledger.held_import_duty(&id, &payer)?, 0);
    assert_eq!(blocked.macro_economy.local[&source].goods[good].inventory, source_stock - 2.);
    assert_eq!(blocked.macro_economy.local[&source].receipts_due, due + quote.goods);
    assert!(blocked.ledger.payment(&format!("return:{id}")).is_none());
    assert_eq!(blocked.ledger.default_account(&owner).unwrap().available, available - cost);

    restrict(&mut blocked, NEW_YORK, BERLIN, TreatyKind::Embargo, true);
    let policy = blocked.trade_policy();
    let cash = blocked.macro_economy.local[&source].producer_cash;
    blocked.macro_economy.local.get_mut(&source).unwrap().producer_cash = 0.;
    blocked.retry_trade_orders(now, &policy)?;
    assert_eq!(&blocked.macro_economy.shipments()[0], &retained);
    assert!(blocked.ledger.payment(&format!("salvage:{id}")).is_none());
    blocked.macro_economy.local.get_mut(&source).unwrap().producer_cash = cash;
    let price = 120; // two tonnes at 120.25, half of the lower whole invoice or spot value
    assert_eq!(blocked.macro_economy.relief_resale_price(&retained, &blocked.ledger, now), Ok(price));
    for _ in 0..2 {
        blocked.retry_trade_orders(now, &policy)?;
        assert!(blocked.relief_freight(&owner, &target).next().is_none());
        assert!(blocked.transport.plan(receipt).is_none());
        let seller = &blocked.macro_economy.markets()[&blocked.macro_economy.local[&source].unit].id;
        assert!(blocked.ledger.has_payment(&format!("salvage:{id}"), &Ledger::market_account_id(seller),
            &payer, price, "goods", &id));
        assert_eq!(blocked.macro_economy.local[&source].goods[good].inventory, source_stock);
        assert_eq!(blocked.macro_economy.local[&source].producer_cash, cash - price as f64);
        assert_eq!(blocked.macro_economy.local[&source].receipts_due, due + quote.goods);
        assert_eq!(blocked.macro_economy.local[&target].producer_cash, capital);
        assert_eq!(blocked.ledger.default_account(&owner).unwrap().available, available - cost + price);
        assert_eq!(blocked.ledger.cash_conservation(), before);
        blocked.macro_economy.validate_transport(&blocked.transport, &blocked.ledger)?;
    }
    w.advance_paid_transport(quote.arrival_minute);
    for _ in 0..2 {
        w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, quote.arrival_minute)?;
        w.assess_arrivals(0)?;
        let local = &w.macro_economy.local[&target];
        assert_eq!(local.goods[good].inventory, 0.);
        assert_eq!(local.relief_food[good], quote.expected_units);
        assert_eq!(local.producer_cash, capital);
        let (row, arrived, net) = w.relief_freight(&owner, &target).next().unwrap();
        assert!(arrived && row.id == id);
        assert_eq!(net, quote.total - quote.own_duty);
        assert_eq!(w.ledger.default_account(&owner).unwrap().available, available - net);
        assert_eq!(w.ledger.held_import_duty(&id, &payer)?, 0);
        assert_eq!(w.ledger.cash_conservation(), before);
        w.macro_economy.validate_transport(&w.transport, &w.ledger)?;
        w.macro_economy.validate_arrival_duties(&w.ledger)?;
    }
    Ok(())
}

#[test]
fn p490_public_dispatch_needs_an_auction_voucher_before_reservation() {
    let (_, mut w) = opening(false);
    let source = stock(&w, NEW_YORK);
    let target = stock(&w, BERLIN);
    let origin = w.macro_economy.local[&source].unit.clone();
    let receiver = w.macro_economy.local[&target].unit.clone();
    let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
    let duties = w.import_duties(&origin, &receiver, Some((NEW_YORK, BERLIN)), 3000);
    let before = w.snapshot();
    let cargo = crate::formal_macro::Cargo { origin: &origin, receiver: &receiver, commodity: SUGAR,
        units: 10., centers: Some([NEW_YORK.into(), BERLIN.into()]), stock_markets: Some([source, target]) };
    let failure = w.macro_economy.dispatch_order(cargo, plan, SettlementMode::OpenMarket,
        3000, &mut w.transport, &mut w.ledger, 0, Some(duties), None).unwrap_err();
    assert!(failure.to_string().contains("buyer voucher"));
    assert_eq!(w.snapshot(), before);
}

fn book_step4_duty_fixture(w: &mut InitialWorld) -> (String, String, String, i64, Vec<(String, i64)>) {
    let source = stock(w, NEW_YORK);
    let target = stock(w, BERLIN);
    let origin = w.macro_economy.local[&source].unit.clone();
    let destination = w.macro_economy.local[&target].unit.clone();
    let market = w.macro_economy.markets()[&destination].id.clone();
    let payer = Ledger::market_account_id(&market);
    let value = 3_000;
    let duties = w.import_duties(&origin, &destination, Some((NEW_YORK, BERLIN)), value);
    assert!(!duties.is_empty());
    w.ledger.ensure_market_seller(&market).unwrap();
    w.ledger.issue_currency("duty-fixture:capital", &payer, 100_000, 0).unwrap();
    let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
    let cargo = crate::formal_macro::Cargo { origin: &origin, receiver: &destination, commodity: SUGAR,
        units: 10., centers: Some([NEW_YORK.into(), BERLIN.into()]), stock_markets: Some([source, target]) };
    w.macro_economy.dispatch_cargo_with_duty(cargo, plan, SettlementMode::OpenMarket,
        value, &mut w.transport, &mut w.ledger, 0, Some(duties.clone())).unwrap();
    let row = &w.macro_economy.shipments()[0];
    let carriage = row.carriage.as_ref().unwrap();
    assert!(w.transport.plan(carriage.reservation).unwrap().pooled_steam());
    (row.id.clone(), payer, destination, carriage.arrival_minute, duties)
}

#[test]
fn step4_macro_duty_survives_reload_and_drained_wallet_and_posts_once_at_quoted_tariff() {
    let (bootstrap, mut w) = opening(false);
    let (id, payer, destination, arrival, duties) = book_step4_duty_fixture(&mut w);
    let amount: i64 = duties.iter().map(|p| p.1).sum();
    assert_eq!(w.ledger.held_import_duty(&id, &payer).unwrap(), amount);
    assert!(!w.ledger.has_settled_import_duty(&id));
    assert!(arrival > MINUTES_PER_DAY);
    assert_eq!(w.macro_economy.markets()[&destination].tariff_revenue_centimes, 0);

    let mut damaged = w.snapshot();
    let ledger_holds = entry(&mut damaged["ledger"], "r1_reservations")[1].as_array_mut().unwrap();
    let key = format!("import-hold:{id}");
    let before = ledger_holds.len();
    ledger_holds.retain(|pair| pair[0].as_str() != Some(key.as_str()));
    assert_eq!(ledger_holds.len() + 1, before);
    assert!(bootstrap.restore_native(serde_json::from_value(damaged).unwrap()).is_err());

    let mut w = resume(&bootstrap, &w);
    let market = &w.macro_economy.markets()[&destination].id;
    assert_eq!(w.ledger.held_import_duty(&id, &payer).unwrap(), amount);
    let free = w.ledger.market_cash(market);
    assert!(free > 0);
    w.ledger.reserve("duty-fixture:other-business", &payer, free).unwrap();
    assert_eq!(w.ledger.market_cash(market), 0);
    for (government, _) in &duties {
        w.set_tax_rates(government, TaxRates { domestic_bp: 0, import_bp: 0 }).unwrap();
    }
    let cash = w.ledger.cash_conservation();
    w.advance_paid_transport(arrival);
    w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, arrival).unwrap();
    assert!(!w.macro_economy.shipment_rows().any(|row| row.id == id));
    assert_eq!(w.macro_economy.last_arrivals().iter().filter(|row| row.id == id).count(), 1);
    assert_eq!(w.ledger.held_import_duty(&id, &payer).unwrap(), amount);
    assert!(!w.ledger.has_settled_import_duty(&id));
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
    assert!(w.macro_economy.validate_arrival_duties(&w.ledger).is_err());
    w.assess_arrivals(0).unwrap();
    w.macro_economy.validate_arrival_duties(&w.ledger).unwrap();
    assert_eq!(w.ledger.held_import_duty(&id, &payer).unwrap(), 0);
    assert_eq!(w.ledger.cash_conservation(), cash);
    assert_eq!(w.macro_economy.markets()[&destination].tariff_revenue_centimes, amount);
    assert!(w.ledger.has_settled_import_duty(&id));
    for (index, (government, due)) in duties.iter().enumerate() {
        let treasury = format!("account:treasury:{government}");
        assert!(w.ledger.has_payment(&format!("arrival-duty:{id}:{index}"), &payer, &treasury, *due,
            "import_duty", &destination));
    }
    let ledger = w.ledger.snapshot();
    let target = stock(&w, BERLIN);
    let landed = w.macro_economy.local[&target].goods[SUGAR].input_price();
    w.assess_arrivals(0).unwrap();
    assert_eq!(w.ledger.snapshot(), ledger);
    assert_eq!(w.macro_economy.local[&target].goods[SUGAR].input_price(), landed);
    assert_eq!(w.macro_economy.markets()[&destination].tariff_revenue_centimes, amount);
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
}

#[test]
fn step4_macro_rejected_shipment_keeps_duty_in_detention_then_returns_it() {
    let (bootstrap, mut w) = opening(false);
    let (id, payer, destination, _, duties) = book_step4_duty_fixture(&mut w);
    let amount: i64 = duties.iter().map(|p| p.1).sum();
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    assert_eq!(w.ledger.held_import_duty(&id, &payer).unwrap(), amount);
    let mut w = resume(&bootstrap, &w);
    let policy = w.trade_policy();
    let since = w.macro_economy.shipments()[0].carriage.as_ref().unwrap().held_since.unwrap();
    w.macro_economy.retry_held(&mut w.transport, &mut w.ledger, since + 2 * MINUTES_PER_DAY, &policy).unwrap();
    assert!(w.macro_economy.shipments().is_empty());
    assert_eq!(w.ledger.held_import_duty(&id, &payer).unwrap(), 0);
    assert_eq!(w.macro_economy.markets()[&destination].tariff_revenue_centimes, 0);
    assert!(!w.ledger.has_settled_import_duty(&id));
    let (cash, anchored) = w.ledger.cash_conservation();
    assert_eq!(cash, anchored);
}
