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

#[test]
fn p495_local_quotas_preserve_bulk_cover_and_charge_transit_loss() {
    let mut w = WorldBootstrap::load().unwrap().create("british_isles_1900").unwrap();
    let rail = w.transport.quote_service("place:paris", "station:fr:saint_denis",
        ModeSet::ALL, 1, 0, Traffic::Trade).unwrap();
    let ocean = w.transport.quote_service("place:london", NEW_YORK,
        ModeSet::ALL, 1, 0, Traffic::Trade).unwrap();
    for good in ["bread", "meat", "milk"] {
        assert!(w.macro_economy.center_terms(good).unwrap().2 > 0.);
        assert!(w.macro_economy.freight_terms(good).is_none());
        let ratio = saleable(good, &rail, 0);
        assert!(ratio > 0. && ratio < 1.);
        assert_eq!(saleable(good, &ocean, 0), 0.);
        assert!((fresh_yield(good, 120) - fresh_yield(good, 60).powi(2)).abs() < 1e-12);
    }
    for good in ["coal", "timber"] {
        assert_eq!(available_reserve(good, 10., 20., 45.), 0.);
        assert_eq!(available_reserve(good, 10., 10., 45.), 10.);
        assert_eq!(available_reserve(good, 10., 0., 45.), 20.);
    }
}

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

// Isolate two exporters of sugar on a common opening date. Restock the other
// goods so unrelated industrial shortages do not compete for the same transport.
fn opening(rail_supply: bool) -> (WorldBootstrap, InitialWorld) {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    let swiss = "swiss_confederation";
    let us_stock = w.stock_center(w.market_unit_at(NEW_YORK).unwrap(),NEW_YORK);
    let buyers = [ROME, BERLIN, TOKYO].map(|p| w.stock_center(w.market_unit_at(p).unwrap(),p));
    // Post the fixture's ten centimes per resident to real class wallets.
    // Editing just the statistical total makes the saved opening invalid.
    for center in &buyers {
        let node = w.macro_economy.local.get_mut(center).unwrap();
        let extra = (node.residents_served * 10.).round() as i64;
        let mut left = extra;
        for (c, account) in node.class_accounts.as_mut().unwrap().iter_mut().enumerate() {
            let share = if c == 4 { left } else {
                ((extra as f64 * account.cash / node.household_cash.max(1.)).floor() as i64).min(left)
            };
            if share == 0 { continue; }
            let wallet = format!("account:cohort:producers:{center}:{c}");
            w.ledger.issue_currency(&format!("test:buyer:{center}:{c}"), &wallet, share, 0).unwrap();
            account.cash += share as f64;
            left -= share;
        }
        node.household_cash += extra as f64;
        assert_eq!(node.household_cash, w.ledger.household_wallets(center, 0).unwrap().iter().map(|a| a.cash).sum::<i64>() as f64);
    }
    let swiss_stock = &w.macro_economy.markets()[swiss].id;
    let stocks: Vec<_> = w.macro_economy.local.iter().map(|(center,node)| {
        let surplus = center == &us_stock || (rail_supply && center == swiss_stock);
        (node.unit.clone(),center.clone(),if surplus {100_000_000.} else {0.})
    }).collect();
    let mut save = w.snapshot();
    let mut changes = BTreeMap::<(String, String), f64>::new();
    for (unit,center,units) in &stocks {
        let node = &w.macro_economy.local[center];
        let mut replace = |good: &str, next: f64| {
            save["local_markets"][center]["goods"][good]["inventory"] = next.into();
            *changes.entry((unit.clone(), good.to_owned())).or_default() += next - node.goods[good].inventory;
        };
        replace(SUGAR,*units);
        for commodity in w.macro_economy.district_commodities().filter(|commodity| commodity.id != SUGAR) {
            let buffer = 1_000_000. + node.residents_served * 0.01;
            replace(commodity.id, node.goods[commodity.id].inventory.max(buffer));
        }
    }
    for ((unit,good),delta) in changes {
        for pair in entry(&mut save["markets"], "market_states")[1].as_array_mut().unwrap() {
            let market = &mut pair[1];
            if entry(market,"source_economic_aggregate_id").as_str() == Some(&unit) {
                *entry(entry(market, "inventory"), &good) = encode_number((w.macro_economy.markets()[&unit].commodities[&good].inventory + delta).max(0.));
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
    let market = &book.districts[&district].0;
    let delivered = w.player_quote_center().and_then(|observer|
        w.district_quote_snapshot(book, &observer, market, SUGAR))
        .filter(|_| w.can_read_polity_record(&book.nodes[market].unit));
    assert_eq!(w.administrative_market_report(district, SUGAR)
        .map(|(id, q)| (id, q.observed_minute, q.unit_centimes)),
        delivered.map(|(id, q)| (id, q.observed_minute, q.unit_centimes)));
    quote.unit_centimes
}

fn sugar_to<'a>(w: &'a InitialWorld, origin: &str, place: &str) -> Option<&'a crate::formal_macro::Shipment> {
    w.macro_economy.shipments().iter().find(|s| s.commodity == SUGAR && s.origin == origin
        && s.carriage.as_ref().and_then(|c| c.centers.as_ref()).is_some_and(|[_,to]| to == place))
}

fn restrict(w: &mut InitialWorld, from: &str, to: &str, treaty: TreatyKind, end: bool) {
    let owner = |p: &str| w.administration().get(w.administrative_opening.places[p]).unwrap()
        .controlling_government_org_id.clone().unwrap();
    w.apply_diplomatic_order(DiplomaticOrder { id: w.next_diplomatic_order_id(),
        issuer: owner(from), counterparty: owner(to), decision: if end { DiplomaticAction::Terminate { treaty } }
        else { DiplomaticAction::Conclude { treaty, until_day: None } },
    }).unwrap();
}

// Check the departure calendar and physical bunkers, not just the distance
// tariff. A failed steam quote normally drops out of the commercial auction.
fn freight_terms(w: &mut InitialWorld, offers: &[Offer]) {
    let now = w.clock.snapshot().total_minutes;
    let latest = now + MINUTES_PER_DAY - 1;
    let mut routes = BunkerRoutes::default();
    let before = (w.transport.freight_booking_revision(), w.ledger.cash_conservation());
    for o in offers {
        let Some(path) = w.transport.station_route(o.origin.station, o.destination.station, o.modes, 1) else {
            panic!("no freight route {} to {}", o.origin.place, o.destination.place);
        };
        let probe = |w: &InitialWorld, route: &BulkRoute| {
            let ready = now + w.rail_interchange_wait(&route.route);
            w.transport.quote_bulk(route, 1, ready, latest)
                .and_then(|plan| w.macro_economy.quote_pooled_sea(&w.transport, plan, Traffic::Trade, latest))
        };
        let first = probe(w, &path);
        let original_error = first.as_ref().err().map(ToString::to_string);
        let selected = o.stock_route(w, &mut routes, 1).unwrap_or_else(||
            panic!("no supplied route {} to {} after {original_error:?}", o.origin.place, o.destination.place));
        let plan = probe(w, &selected).unwrap_or_else(|e|
            panic!("{} to {} after {original_error:?}: {e}", o.origin.place, o.destination.place));
        if o.destination.place == TOKYO {
            let shore = "hub:russian_empire:vladivostok";
            if path.route.legs.iter().any(|l| l.mode == TransportMode::Shipping
                && w.transport.bunker_shore(&l.from) == Some(shore))
                && !w.macro_economy.local.contains_key(&format!("market:center:{shore}"))
                && !w.macro_economy.local.contains_key("market:center:place:vladivostok") {
                assert!(original_error.as_ref().is_some_and(|e| e.contains(shore)), "{original_error:?}");
                assert!(plan.bunker_stops().all(|(port,_)| w.transport.bunker_shore(port) != Some(shore)));
            }
            assert!(plan.pooled_steam() && plan.bunker_stops().next().is_some());
        }
        assert!(plan.bunker_stops().all(|(port,call)| w.can_supply_bulk_quay(port, call.kg)));
        assert!(plan.canal_dues_allowed(&w.ledger,true));
        let quote = (plan.fare_centimes(), plan.arrival_minute());
        eprintln!("{} -> {} {} primary error {original_error:?}, one slot fare/arrival {quote:?}, ask {} bid {} need {} capital {} budget {}",
            o.origin.place, o.destination.place, o.good, o.ask, o.bid, o.need,
            w.macro_economy.local[&o.destination.pool.stock].producer_cash,
            w.macro_economy.trade_budget(&o.destination.pool.unit, &w.ledger));
    }
    assert_eq!(before, (w.transport.freight_booking_revision(), w.ledger.cash_conservation()));
}

// Isolate one commodity across three markets. Both buyers can pay,
// but Tokyo offers the larger spread and Berlin has less stock per funded day.
fn competing_quotes(w: &InitialWorld, good: &str) -> Vec<Offer> {
    let mut book = w.administrative_market_book().unwrap().clone();
    let centers = [NEW_YORK, BERLIN, TOKYO].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    book.nodes.retain(|key, _| centers.contains(key));
    for center in &centers {
        let local = &w.macro_economy.local[center];
        let quotes = &mut book.nodes.get_mut(center).unwrap().quotes;
        quotes.retain(|id, _| id == good);
        let quote = Arc::make_mut(quotes.get_mut(good).unwrap());
        quote.allocated_stock_units = local.goods[good].inventory;
        quote.demand_units_per_day = local.input_orders[good];
        quote.production_units_per_day = 0.;
        quote.unit_centimes = local.goods[good].price_centimes;
    }
    let mut offers = Vec::new();
    match_centers(w, &book, &w.trade_policy(), Some(&mut offers), None, None);
    offers
}

fn competing_buyers(w: &mut InitialWorld, good: &str, surplus: f64) -> Vec<Offer> {
    let centers = [NEW_YORK, BERLIN, TOKYO].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    // Opening offers protect both spot demand and the local seasonal grain reserve.
    let keep = SPOT_DAYS.max(w.macro_economy.local[&centers[0]].reserve_shelf(good));
    for (center, (stock, price)) in centers.iter().zip([
        (keep + surplus, 10.), (0.1, 10_000.), (1., 20_000.),
    ]) {
        w.macro_economy.set_test_local_inventory(center, good, stock);
        let local = w.macro_economy.local.get_mut(center).unwrap();
        local.input_orders.insert(good.into(), 1.);
        local.goods.get_mut(good).unwrap().set_price(price);
    }
    let offers = competing_quotes(w, good);
    assert_eq!(offers.len(), 2, "{good}");
    let margin = |to: &str| offers.iter().find(|o| o.destination.place == to).unwrap().margin;
    assert!(margin(TOKYO) > margin(BERLIN));
    offers
}

#[test]
fn net_price_beats_shorter_cover_for_the_last_exportable_tonne() {
    let bootstrap = three_continent_bootstrap();
    for good in ["cotton_cloth", "raw_cotton", "coal", "rice"] {
        let mut w = bootstrap.create("german_empire").unwrap();
        let offers = competing_buyers(&mut w, good, 1.);
        let source = offers[0].origin.pool.stock.clone();
        let opening_stock = w.macro_economy.local[&source].goods[good].inventory;
        assert!(offers.iter().all(|o| o.origin.place == NEW_YORK && o.supply == 1.));
        let buyer = w.market_unit_at(TOKYO).unwrap().to_owned();
        let target = w.stock_center(&buyer, TOKYO);
        let capital = w.macro_economy.local[&target].producer_cash;
        let reserve = w.macro_economy.markets()[&buyer].gold_reserve_units;
        let market = &w.macro_economy.markets()[&buyer];
        let cash = w.macro_economy.trade_budget(&buyer, &w.ledger) - market.convertible();
        let imports = market.import_budget();
        let liquid = w.ledger.market_cash(&market.id);
        let payer = crate::formal_ledger::Ledger::market_account_id(&market.id);
        assert_eq!(w.macro_economy.any_staple_budget(&buyer, &w.ledger), 0);
        assert_eq!(w.macro_economy.reorder_cash(&target), 0);
        let (actual, budget) = w.ledger.cash_conservation();
        assert_eq!(actual, budget);
        let vouchers = w.ledger.monetary_vouchers().len();
        let inbound = w.dispatch_center_offers(offers).unwrap();
        assert_eq!(w.macro_economy.shipments().len(), 1, "{good}");
        assert_eq!(inbound, w.bulk_inbound());
        let seller = &w.macro_economy.local[&source];
        let keep = SPOT_DAYS.max(seller.reserve_shelf(good));
        assert_eq!(seller.goods[good].inventory, opening_stock - 1.);
        assert_eq!(seller.goods[good].inventory, keep);
        assert!(competing_quotes(&w, good).is_empty(), "{good}: protected stock offered twice");
        assert_eq!(w.macro_economy.local[&target].goods[good].inventory, 1.);
        assert_eq!(inbound.get(&(target.clone(), good.into())), Some(&1.));
        let row = w.trade_shipments().next().unwrap();
        let value = row.goods_payment.unwrap().amount;
        let fare = row.freight_payment.unwrap().amount;
        let carriage = row.shipment.carriage.as_ref().unwrap();
        let plan = w.transport.plan(carriage.reservation).unwrap();
        assert!(plan.route().legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
        assert_eq!(value, 10);
        assert_eq!(fare, plan.fare_centimes());
        let premium = crate::formal_macro::marine_premium(w.transport.marine_cover_bp(plan.route()), value);
        assert_eq!(carriage.marine_premium_centimes, Some(premium));
        assert!(premium > 0 && w.ledger.has_payment(&format!("marine-premium:{}", row.shipment.id),
            &payer, crate::formal_ledger::MARINE_MUTUAL, premium, "marine_premium", &row.shipment.id));
        let duty = crate::formal_ledger::Ledger::import_quote_total(carriage.import_duties.as_deref().unwrap()).unwrap();
        assert_eq!(w.ledger.held_import_duty(&row.shipment.id, &payer).unwrap(), duty);
        // Free receipts cover the landed bill first. Import specie only covers goods.
        let bill = value + fare + premium + duty;
        let deficit = (bill - cash).max(0);
        let import = deficit.min(value).min(imports);
        let draw = deficit - import;
        assert_eq!(w.ledger.market_cash(&w.macro_economy.markets()[&buyer].id), liquid - bill + deficit);
        assert_eq!(w.macro_economy.markets()[&buyer].import_budget(), imports - import);
        assert_eq!(w.macro_economy.local[&target].producer_cash, capital - value as f64);
        assert_eq!(w.macro_economy.markets()[&buyer].gold_reserve_units, reserve - draw as f64);
        let converted = &w.ledger.monetary_vouchers()[vouchers..];
        assert!(converted.iter().all(|v| v.kind == crate::formal_ledger::MonetaryVoucherKind::CurrencyIssuance
            && v.id.starts_with("issuance:reserve_conversion:")));
        assert_eq!(converted.iter().map(|v| v.amount).sum::<i64>(), deficit);
        let expected = budget + i128::from(deficit);
        assert_eq!(w.ledger.cash_conservation(), (expected, expected));
    }
}

#[test]
fn net_price_uses_the_paid_slot_and_duty_before_ranking() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let mut offers = competing_buyers(&mut w, "cotton_cloth", 1.);
    let mut costs = Vec::new();
    for o in &offers {
        let route = w.transport.bulk_route(&o.origin.place, &o.destination.place, o.modes).unwrap();
        let mass = w.macro_economy.freight_mass(&o.good).unwrap();
        let plan = w.transport.quote_bulk(&route, mass.slots(1.).unwrap(), 0, MINUTES_PER_DAY - 1).unwrap();
        costs.push(plan.fare_centimes() + o.duties(10));
    }
    assert_ne!(costs[0], costs[1]);
    let cheap = usize::from(costs[0] > costs[1]);
    let winner = offers[cheap].destination.pool.stock.clone();
    for (i, offer) in offers.iter_mut().enumerate() {
        let bid = 10_000. + if i == cheap { 0. } else { 0.5 };
        offer.margin += bid - offer.bid;
        offer.bid = bid;
    }
    let inbound = w.dispatch_center_offers(offers).unwrap();
    assert_eq!(inbound[&(winner, "cotton_cloth".into())], 1.);
}

#[test]
fn freight_capacity_investment_needs_free_earnings_and_physical_equipment() -> io::Result<()> {
    use crate::formal_ledger::TRANSPORT_ACCOUNT;
    let b = WorldBootstrap::load()?;
    let mut w = b.create("united_states_1900")?;
    let edge = "rail_paris_rouen";
    let (from, to) = ("place:paris", "place:rouen");
    // The faster local service via Mantes earns its own fares. Exercise the
    // named line whose retained earnings and fleet we check below.
    w.transport.set_closed("rail:fr:local:paris:mantes", true)?;
    let supplier = w.stock_center(w.market_unit_at(from).unwrap(), from);
    w.macro_economy.set_test_local_inventory(&supplier, "machinery", 10.);
    w.macro_economy.set_test_local_inventory(&supplier, "railway_equipment", 0.);
    let capacity = w.transport.service_capacity(edge, from).unwrap().cargo_limit;
    w.ledger.ensure_transport_account()?;
    let payer = w.ledger.cash_accounts().max_by_key(|(_,_,cash)| *cash).unwrap().0.to_owned();
    let before = w.ledger.cash_conservation();
    let mut pending = Vec::new();
    let mut start = 0;
    for day in 1..=8 {
        let now = day * MINUTES_PER_DAY;
        while start < now {
            let plan = w.transport.quote_service(from, to, ModeSet::only(TransportMode::Rail),
                capacity, start, Traffic::Trade)?;
            assert_eq!(plan.route().legs.len(), 1);
            assert_eq!(plan.route().legs[0].segment_id, edge);
            let fare = plan.fare_centimes();
            start = plan.arrival_minute();
            let id = w.transport.reserve_trade(plan)?;
            w.ledger.transfer(&format!("carriage:{id}"), &payer, TRANSPORT_ACCOUNT, fare,
                (day-1)*MINUTES_PER_DAY, "freight", edge)?;
            pending.push(id);
        }
        w.transport.advance(now);
        pending.retain(|&id| {
            if w.transport.completed(id).is_none() { return true; }
            w.transport.earn_line_fare(id, &supplier);
            w.transport.finish(id);
            false
        });
        let balance = w.ledger.default_account("service:formal_transport").unwrap().available;
        if day == 7 { w.ledger.reserve("test:fleet", TRANSPORT_ACCOUNT, balance)?; }
        w.transport.review_fleet(now, &mut w.macro_economy, &mut w.ledger)?;
        if day == 7 { w.ledger.release("test:fleet", balance)?; }
        let limit = w.transport.service_capacity(edge, from).unwrap().cargo_limit;
        if day < 8 { assert_eq!(limit, capacity); } else { assert!(limit > capacity); }
        assert_eq!(w.ledger.cash_conservation(), before);
    }
    assert!(w.macro_economy.local[&supplier].goods["machinery"].inventory < 10.);
    w.transport.validate_fleet(&w.ledger)?;
    let expanded = w.transport.service_capacity(edge, from).unwrap().cargo_limit;
    let state = serde_json::from_slice(&serde_json::to_vec(w.transport.state())?)?;
    // Use the same booked technology as a native load, including pre-existing trains.
    let tech = w.booked_transport_technology(std::iter::empty());
    w.transport = crate::transport::operations::Operations::restore_with_freight_technology(
        b.sources(), 8 * MINUTES_PER_DAY, state, tech)?;
    w.refresh_transport_technology();
    assert_eq!(w.transport.service_capacity(edge, from).unwrap().cargo_limit, expanded);
    for day in 9..=23 {
        w.transport.advance(day * MINUTES_PER_DAY);
        w.transport.review_fleet(day * MINUTES_PER_DAY, &mut w.macro_economy, &mut w.ledger)?;
    }
    assert_eq!(w.transport.service_capacity(edge, from).unwrap().cargo_limit, expanded - 1);
    assert_eq!(w.ledger.cash_conservation(), before);
    Ok(())
}

#[test]
fn shortage_priority_requires_funded_demand_and_stops_at_the_spot_buffer() {
    let bootstrap = three_continent_bootstrap();
    let good = "cotton_cloth";
    for funded in [false, true] {
        let mut w = bootstrap.create("german_empire").unwrap();
        let offers = competing_buyers(&mut w, good, 2.);
        let berlin = w.stock_center(w.market_unit_at(BERLIN).unwrap(), BERLIN);
        let tokyo = w.stock_center(w.market_unit_at(TOKYO).unwrap(), TOKYO);
        if !funded {
            // Keep the opening demand forecast but withdraw the actual order.
            w.macro_economy.local.get_mut(&berlin).unwrap().input_orders.remove(good);
        }
        w.dispatch_center_offers(offers).unwrap();
        let inbound = w.bulk_inbound();
        // Berlin can use only one whole tonne before exceeding two days.
        let priority = if funded { 1. } else { 0. };
        assert_eq!(inbound.get(&(berlin, good.into())).copied().unwrap_or_default(), priority);
        assert_eq!(inbound[&(tokyo, good.into())], 2. - priority);
    }
}

#[test]
fn inbound_cloth_counts_toward_cover_without_becoming_shelf_stock() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let good = "cotton_cloth";
    let offers = competing_buyers(&mut w, good, 1.);
    freight_terms(&mut w, &offers);
    w.dispatch_center_offers(offers).unwrap();
    assert_eq!(w.macro_economy.shipments().len(), 1);
    // Tokyo's higher net bid is now covered for the spot window.
    let tokyo = w.stock_center(w.market_unit_at(TOKYO).unwrap(), TOKYO);
    assert_eq!(w.bulk_inbound().get(&(tokyo.clone(), good.into())), Some(&1.));
    assert_eq!(w.macro_economy.local[&tokyo].goods[good].inventory, 1.);
    // Its long-term stock target must not displace Berlin's current order.
    let offers = competing_buyers(&mut w, good, 1.);
    let inbound = w.dispatch_center_offers(offers).unwrap();
    assert_eq!(w.macro_economy.shipments().len(), 2);
    assert_eq!(inbound, w.bulk_inbound());
    for place in [BERLIN, TOKYO] {
        let center = w.stock_center(w.market_unit_at(place).unwrap(), place);
        assert_eq!(inbound.get(&(center, good.into())), Some(&1.), "{place}");
    }

    // A single session needs 1.25 tonnes. A quarter tonne is already
    // available. The ocean shipment covers the balance even outside spot.
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let mut book = w.administrative_market_book().unwrap().clone();
    let centers = [NEW_YORK, BERLIN].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    book.nodes.retain(|key, _| centers.contains(key));
    for (center,(stock,price)) in centers.iter().zip([(1.,10),(0.25,10_000)]) {
        w.macro_economy.set_test_local_inventory(center,"paper",stock);
        let node=w.macro_economy.local.get_mut(center).unwrap();
        node.goods.get_mut("paper").unwrap().set_price(price as f64);
        node.input_orders.remove("paper");
        let quotes=&mut book.nodes.get_mut(center).unwrap().quotes;
        quotes.retain(|id,_|id=="paper");
        let q=Arc::make_mut(quotes.get_mut("paper").unwrap());
        q.allocated_stock_units=stock;
        q.demand_units_per_day=0.;
        q.production_units_per_day=0.;
        q.unit_centimes=price;
    }
    let mut orders=w.inbound_book();
    orders.paper.insert(centers[1].clone(),1.25);
    let mut offers=Vec::new();
    match_quotes(&w,&book,&w.trade_policy(),None,None,Some(&mut offers),None,None,Some(&orders));
    assert_eq!(offers.len(),1);
    assert_eq!(offers[0].need,1.);
    w.clear_offers(offers.clone(),&mut orders).unwrap();
    let key=(centers[1].clone(),"paper".to_owned());
    assert_eq!(orders.all.get(&key),Some(&1.));
    assert!(!orders.soon.contains_key(&key));
    assert_eq!(w.macro_economy.local[&centers[1]].goods["paper"].inventory,0.25);
    let shipment=w.trade_shipments().next().unwrap();
    assert!(shipment.goods_payment.unwrap().amount>0);
    assert!(shipment.freight_payment.unwrap().amount>0);
    let cash=w.ledger.cash_conservation();
    w.clear_offers(offers,&mut orders).unwrap();
    assert_eq!(w.macro_economy.shipments().len(),1);
    assert_eq!(w.ledger.cash_conservation(),cash);
}

#[test]
fn opening_freight_exceeds_96_paid_batches_with_real_departures() {
    let mut w = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let rows = w.macro_economy.shipments();
    let centers = rows.iter().filter(|s| s.carriage.as_ref().unwrap().centers.is_some()).count();
    assert!(centers > 96, "{centers} center shipments out of {}", rows.len());
    for row in rows {
        let c = row.carriage.as_ref().unwrap();
        let plan = w.transport.plan(c.reservation).unwrap();
        assert!(plan.first_departure_minute() < 2 * MINUTES_PER_DAY);
        let travel = plan.route().travel_minutes as i64;
        assert!(plan.arrival_minute() - plan.departure_minute() - travel < MINUTES_PER_DAY);
        assert_eq!(plan.load_units(), w.macro_economy.freight_mass(&row.commodity).unwrap().slots(row.units).unwrap());
    }
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(actual, authorized);
}

#[test]
fn paid_cloth_restock_reaches_the_correct_local_warehouse() {
    let mut w = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let good = "cotton_cloth";
    w.advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let economy = &w.macro_economy;
    let inbound = w.bulk_inbound();
    // Isolate the carrier's actual arrival from any intervening factory or retail withdrawals.
    let cloth = || economy.fulfillable_shipments().filter(|s| s.commodity == good);
    let eta = |s: &crate::formal_macro::Shipment| s.carriage.as_ref().unwrap().arrival_minute;
    let first = cloth().map(eta).min().unwrap();
    let mut receipts = BTreeMap::<String, f64>::new();
    for row in cloth().filter(|s| eta(s) == first) {
        *receipts.entry(economy.receiving_market(row)).or_default() += row.units;
    }
    let mut before = BTreeMap::new();
    for key in receipts.keys() {
        before.insert(key.clone(), economy.local[key].goods[good]);
    }
    w.transport.advance(first);
    w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, first).unwrap();
    let after = w.bulk_inbound();
    for (target, quantity) in receipts {
        let row = w.macro_economy.local[&target].goods[good];
        assert!((row.inventory - before[&target].inventory - quantity).abs() < QUANTITY_EPSILON);
        assert!((row.imports - before[&target].imports - quantity).abs() < QUANTITY_EPSILON);
        let key = (target, good.to_owned());
        assert!((inbound[&key] - after.get(&key).copied().unwrap_or_default() - quantity).abs() < QUANTITY_EPSILON);
    }
}

#[test]
fn input_restock_uses_surplus_but_future_production_must_cover_full_delivered_cost() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let good = "cotton_cloth";
    let mut offer = competing_buyers(&mut w, good, 8.).into_iter().find(|o| o.destination.place == BERLIN).unwrap();
    let source = offer.origin.pool.stock.clone();
    let node = w.macro_economy.local.get_mut(&source).unwrap();
    for input in ["raw_cotton", "coal"] { node.goods.get_mut(input).unwrap().set_price(100.); }
    node.goods.get_mut(good).unwrap().set_price(1_000.);
    let discount = w.macro_economy.surplus_input_ask(&source, good, 1_000., 8.);
    let materials = (5. * 100. + 100.) / 4.2;
    assert!(discount >= materials + 0.72 * (1_000. - materials) && discount < 1_000.);
    assert_eq!(w.macro_economy.surplus_input_ask(&source, good, 1_000., 0.), 1_000.);
    let path = w.transport.bulk_route(&offer.origin.place, &offer.destination.place, offer.modes).unwrap();
    let base = w.transport.quote_bulk(&path, 1, MINUTES_PER_DAY, 2 * MINUTES_PER_DAY - 1).unwrap();
    let fare = w.macro_economy.quote_pooled_sea(&w.transport, base, Traffic::Trade, i64::MAX).unwrap().fare_centimes();
    let duty = offer.duties(1_000);
    assert!(duty > 0);
    offer.need = 1.;
    offer.ask = 1_000.;
    offer.bid = (1_000 + fare + duty) as f64;
    let cash = w.ledger.cash_conservation();
    // With no margin after the entry duty there is no funded production bid.
    w.place_restock_bids(vec![offer.clone()], &InboundBook::default()).unwrap();
    assert!(!w.macro_economy.local[&source].export_bids.contains_key(good));
    assert_eq!(w.ledger.cash_conservation(), cash);
    assert!(w.macro_economy.shipments().is_empty());
    // The same buyer can afford a tonne of already produced surplus.
    offer.ask = discount;
    w.dispatch_center_offers(vec![offer]).unwrap();
    let shipment = w.trade_shipments().next().unwrap();
    assert_eq!(shipment.goods_payment.unwrap().amount, discount.ceil() as i64);
    assert_eq!(shipment.freight_payment.unwrap().amount, fare);
    assert_eq!(w.macro_economy.local[&source].goods[good].inventory, 9.);
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(actual, authorized);
}

#[test]
fn freight_lot_shrinks_to_fit_duties_without_charging_for_quotes() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let offer = competing_buyers(&mut w, "cotton_cloth", 2.).into_iter().find(|o| o.destination.place == BERLIN).unwrap();
    let path = w.transport.bulk_route(&offer.origin.place, &offer.destination.place, offer.modes).unwrap();
    let mass = w.macro_economy.freight_mass(&offer.good).unwrap();
    let fare = w.transport.quote_bulk(&path, mass.slots(2.).unwrap(), 0, MINUTES_PER_DAY - 1).unwrap().fare_centimes();
    let budget = fare;
    assert!(offer.duties(200) > 0);
    for value in [1, 99, 100, 200, 10_101] {
        let assessed = w.import_duties(&offer.origin.pool.unit, &offer.destination.pool.unit, Some((&offer.origin.place, &offer.destination.place)), value);
        assert_eq!(offer.duties(value), assessed.iter().map(|(_, amount)| amount).sum::<i64>());
    }
    let limit = LotLimit { mass, amount: 2., ask: 100., capital: 200., budget, separate: 200, whole_units: true };
    let before = w.ledger.cash_conservation();
    let lot = limit.quote(&w, &path, |value| offer.duties(value)).unwrap().unwrap();
    assert_eq!(lot.units, 1.);
    assert_eq!(lot.landed, 100 + lot.plan.fare_centimes() + offer.duties(100));
    let fees = lot.landed - lot.value;
    let exact = LotLimit { budget: fees, capital: 100., ..limit };
    assert_eq!(exact.quote(&w, &path, |value| offer.duties(value)).unwrap().unwrap().units, 1.);
    let fractional = LotLimit { amount: 0.117_f64.next_down(), whole_units: false, ..limit };
    let partial = fractional.quote(&w, &path, |value| offer.duties(value)).unwrap().unwrap();
    assert_eq!(partial.units, 0.116);
    assert!(partial.units <= fractional.amount);
    let unbacked = LotLimit { budget: fees, separate: 0, ..limit };
    assert!(unbacked.quote(&w, &path, |value| offer.duties(value)).unwrap().is_none());
    let insufficient = LotLimit { budget: fees - 1, ..limit };
    assert!(insufficient.quote(&w, &path, |value| offer.duties(value)).unwrap().is_none());
    let unfunded = LotLimit { capital: 99., ..limit };
    assert!(unfunded.quote(&w, &path, |value| offer.duties(value)).unwrap().is_none());
    assert_eq!(w.ledger.cash_conservation(), before);
    assert!(w.macro_economy.shipments().is_empty());
}

#[test]
fn aggregate_shortages_can_use_a_fifth_supplier_and_an_eleventh_good() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let goods = ["cotton_cloth", "raw_cotton", "coal", "rice", "wheat", "sugar",
        "salt", "coffee", "tea", "timber", "paper"];
    let receiver = w.market_unit_at(BERLIN).unwrap().to_owned();
    let target = w.macro_economy.markets()[&receiver].id.clone();
    let to = w.transport.network().area_node(&receiver).unwrap();
    let rates = w.transport.freight_rates(w.transport.freight_station(to).unwrap(), ModeSet::ALL, false);
    let mut sources: Vec<_> = w.macro_economy.markets().iter().filter_map(|(unit, market)| {
        let from = w.transport.network().area_node(unit)?;
        let rate = rates[w.transport.freight_station(from)?]?;
        Some((rate.fare, market.id.clone()))
    }).collect();
    sources.sort();
    // Clear competing forecasts. Keep the opening's actual cash, tariffs and routes.
    for node in w.macro_economy.local.values_mut() {
        node.input_orders.clear();
        for row in node.goods.values_mut() {
            row.demanded = 0.;
            row.unmet = 0.;
            row.produced = 0.;
            row.set_price(10_000.);
        }
    }
    // Keep the opening's funded domestic purchases, paid orders, trade finance,
    // and reservations. Trim genuine source shelves to one saleable lot above
    // their protected stock; do not invent goods to supply a cheaper route.
    let book = w.inbound_book();
    let mut selected = Vec::new();
    let mut shelves = BTreeMap::new();
    for (rate, center) in sources {
        let node = &w.macro_economy.local[&center];
        if node.unit == receiver { continue; }
        let position = selected.len();
        let mut seats = Vec::new();
        for (i, &good) in goods.iter().enumerate() {
            if i != 0 && i % 5 != position { continue; }
            let stock = node.goods[good];
            let funded = node.funded_daily_orders(good);
            let kept = if matches!(good, "coal" | "timber") { funded.max(stock.demanded - stock.produced) }
                else { (crate::formal_macro::SPOT_DAYS * funded).max(10. * stock.demanded) };
            let booked = book.rail_lot(&center, good) + book.upkeep_lot(&center, good)
                + if good == "paper" { book.paper.get(&center).copied().unwrap_or_default() } else { 0. };
            let shelf = (kept + booked).max(book.bunkers.target(&center, good)) + 1.;
            if stock.inventory < shelf || w.distribution_surplus(&node.unit, good) < 1. + booked {
                seats.clear(); break;
            }
            seats.push((good, shelf));
        }
        if seats.is_empty() { continue; }
        for (good, qty) in seats { shelves.insert((center.clone(), good), qty); }
        selected.push((rate, center));
        if selected.len() == 5 { break; }
    }
    assert_eq!(selected.len(), 5, "must find five physically stocked, eligible exporters");
    let sources = &selected;
    for (i, &good) in goods.iter().enumerate() {
        w.macro_economy.set_test_local_inventory(&target, good, 0.);
        let daily = if i == 0 { 2.5 } else { 0.5 };
        w.macro_economy.local.get_mut(&target).unwrap().input_orders.insert(good.into(), daily);
        for (j, (_, center)) in sources.iter().enumerate() {
            if i != 0 && j != i % sources.len() { continue; }
            w.macro_economy.set_test_local_inventory(center, good, shelves[&(center.clone(), good)]);
            w.macro_economy.local.get_mut(center).unwrap().goods.get_mut(good).unwrap().set_price(10.);
        }
    }
    let mut inbound = w.bulk_inbound();
    let policy = w.trade_policy();
    // Preserve the exact contract and report the real pre-existing supply/credit if it fails.
    let before_sources: Vec<_> = sources.iter().map(|(base_fare, source)| {
        let node = &w.macro_economy.local[source];
        (source.clone(), node.unit.clone(), *base_fare, node.goods[goods[0]].inventory,
            w.macro_economy.aggregate_surplus(&node.unit, goods[0]))
    }).collect();
    let mut eligible = Vec::new();
    w.aggregate_offers(&policy, &BTreeSet::new(), &book, &mut eligible);
    for ((center, good), _) in &shelves {
        let feasible = eligible.iter().find(|o| o.origin.pool.stock == *center && o.destination.pool.stock == target
            && o.good.as_str() == *good).unwrap_or_else(|| panic!("no eligible opening offer for {center}/{good}"));
        assert!((feasible.supply - 1.).abs() < QUANTITY_EPSILON && feasible.need >= 1. - QUANTITY_EPSILON,
            "{center}/{good} exportable {} needed {}", feasible.supply, feasible.need);
    }
    let buying = (w.macro_economy.trade_budget(&receiver, &w.ledger),
        w.macro_economy.reorder_cash(&target), w.macro_economy.local[&target].producer_cash);
    w.dispatch_shortages(&policy, &BTreeSet::new(), &mut inbound).unwrap();
    let placed: Vec<_> = w.macro_economy.shipments().iter()
        .map(|s| (&s.origin, &s.destination, &s.commodity, s.units)).collect();
    assert_eq!(inbound[&(target.clone(), goods[0].into())], 5.,
        "target {target}, opening buyer (general/reorder/working) {buying:?}, five candidate sources (id/unit/base fare/stock/exportable) {before_sources:?}, booked {placed:?}");
    assert_eq!(inbound.len(), goods.len());
    assert_eq!(inbound, w.bulk_inbound());
    assert_eq!(w.macro_economy.shipments().len(), 15);
    let existing: BTreeSet<_> = w.macro_economy.shipments().iter().map(|s| s.id.clone()).collect();
    let all_cover = w.bulk_inbound();
    let near_cover = w.inbound_book().soon;
    let cutoff = w.spot_cutoff();
    w.macro_economy.set_test_local_inventory(&sources[0].1, goods[0], shelves[&(sources[0].1.clone(), goods[0])]);
    w.dispatch_shortages(&policy, &BTreeSet::new(), &mut inbound).unwrap();
    let additional: Vec<_> = w.macro_economy.shipments().iter().filter(|s| !existing.contains(&s.id)).map(|s| {
        let key=(target.clone(), s.commodity.clone());
        (&s.id, &s.origin, &s.destination, &s.commodity, s.units, s.value_centimes,
            s.delivery_eta(&w.transport), all_cover.get(&key), near_cover.get(&key))
    }).collect();
    assert_eq!(w.macro_economy.shipments().len(), 15,
        "already covered by inbound cargo; cutoff {cutoff}, added (id/from/to/good/units/value/ETA/all/soon) {additional:?}");
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
    let (actual, authorized) = w.ledger.cash_conservation();
    assert_eq!(actual, authorized);
}

#[test]
fn p73b_cash_only_booking_is_atomic_for_missing_goods_or_unpaid_fare() {
    use crate::formal_bootstrap::market_party::LocalPopulation;
    use crate::formal_ledger::Ledger;
    let (_, mut w) = opening(false);
    let origin = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    let receiver = w.market_unit_at(BERLIN).unwrap().to_owned();
    let source = w.stock_center(&origin, NEW_YORK);
    let destination = w.stock_center(&receiver, BERLIN);
    let market = w.macro_economy.markets()[&receiver].id.clone();
    let quote = |w: &mut InitialWorld| w.transport.quote_service(
        NEW_YORK, BERLIN, ModeSet::ALL, 1, 1, Traffic::Trade).unwrap();
    let plan = quote(&mut w);
    // Reserve exactly the settled carrier fare, including the actual bunkering quote.
    let fare = w.macro_economy.quote_pooled_sea(&w.transport, plan, Traffic::Trade, i64::MAX)
        .unwrap().fare_centimes();
    assert!(fare > 0);
    let proceeds = 300 + fare;
    let held = w.ledger.market_cash(&market);
    if held > 0 {
        w.ledger.reserve("other-claims", &Ledger::market_account_id(&market), held).unwrap();
    }
    let buyers = w.ledger.household_wallets(&destination, 0).unwrap();
    let c = buyers.iter().position(|p| p.cash >= proceeds).unwrap();
    let mut paid = [0; 5];
    paid[c] = proceeds;
    w.ledger.pay_household_orders(LocalPopulation { center: &destination },
        &market, 0, paid).unwrap();
    let local = w.macro_economy.local.get_mut(&destination).unwrap();
    local.class_accounts.as_mut().unwrap()[c].cash -= proceeds as f64;
    local.household_cash -= proceeds as f64;
    w.macro_economy.test_only_reorder_funding(&w.ledger, &destination, proceeds);
    assert_eq!(w.macro_economy.trade_budget(&receiver, &w.ledger), 0);
    let attempt = |w: &mut InitialWorld, value: i64| {
        let plan = quote(w);
        w.macro_economy.book_trade(&origin, &receiver, SUGAR, 1., value, plan,
            Some([NEW_YORK.into(), BERLIN.into()]), Some([source.clone(), destination.clone()]),
            &mut w.transport, &mut w.ledger, 0)
    };
    let funds = w.ledger.cash_conservation();
    let ledger = w.ledger.snapshot();
    let reservations = w.transport.reservation_ids().collect::<Vec<_>>();
    let sales = w.macro_economy.local[&destination].sales;
    let prior_claims = |w: &InitialWorld| {
        let balance = w.ledger.default_account(&market).unwrap();
        let due = w.macro_economy.local.values().filter(|node| node.unit == receiver)
            .map(|node| i128::from(node.receipts_due)).sum::<i128>();
        (balance.cash, balance.reserved, balance.available, due)
    };
    let protected = prior_claims(&w);
    assert_eq!(protected.2, 0);
    assert!(protected.3 > 0);
    for (stock, value) in [(0., 300), (1., 301)] {
        // First no stock, then the buyer can afford the goods but the fare
        // would overdraw actual posted proceeds by one centime.
        w.macro_economy.set_test_local_inventory(&source, SUGAR, stock);
        assert!(attempt(&mut w, value).is_err());
        assert_eq!(w.ledger.snapshot(), ledger);
        assert_eq!(w.transport.reservation_ids().collect::<Vec<_>>(), reservations);
        assert_eq!(w.macro_economy.local[&source].goods[SUGAR].inventory, stock);
        assert_eq!(w.macro_economy.local[&destination].sales, sales);
        assert_eq!(w.macro_economy.reorder_cash(&destination), proceeds);
        assert_eq!(prior_claims(&w), protected);
        assert!(w.macro_economy.shipments().is_empty());
    }
    attempt(&mut w,300).unwrap();
    assert_eq!(prior_claims(&w), protected);
    assert_eq!(w.macro_economy.reorder_cash(&destination), 0);
    assert_eq!(w.macro_economy.local[&destination].sales, sales - proceeds as f64);
    assert_eq!(w.macro_economy.local[&source].goods[SUGAR].inventory, 0.);
    assert_eq!(w.macro_economy.shipments().len(), 1);
    assert_eq!(w.transport.reservation_ids().count(), reservations.len() + 1);
    assert_eq!(w.ledger.cash_conservation(), funds);
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();
}

#[test]
fn logistics_backend_held_bulk_is_counted_only_at_station_for_debug_commodity() {
    use crate::formal_bootstrap::freight::logistics::{LogisticsQuery, ViewerScope};
    let (_, mut w) = opening(false);
    let origin = w.market_unit_at(NEW_YORK).unwrap().to_owned();
    let receiver = w.market_unit_at(BERLIN).unwrap().to_owned();
    let source = w.stock_center(&origin, NEW_YORK);
    let destination = w.stock_center(&receiver, BERLIN);
    let plan = w.transport.quote_service(NEW_YORK, BERLIN, ModeSet::ALL, 10, 1, Traffic::Trade).unwrap();
    w.macro_economy.book_trade(&origin, &receiver, SUGAR, 10., 3000, plan,
        Some([NEW_YORK.into(), BERLIN.into()]), Some([source, destination]),
        &mut w.transport, &mut w.ledger, 0).unwrap();
    let query = LogisticsQuery { good: Some(SUGAR) };
    let debug = ViewerScope::DebugGlobal;
    let before = w.logistics_map_snapshot(debug, query).unwrap();
    assert!(before.nodes.iter().all(|n| n.held_trade_count == 0));
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    let carriage = w.macro_economy.shipments()[0].carriage.as_ref().unwrap();
    assert!(carriage.held);
    let station = w.transport.held(carriage.reservation).unwrap();
    let after = w.logistics_map_snapshot(debug, query).unwrap();
    assert_ne!(before.revision, after.revision);
    assert_eq!(after.nodes.iter().map(|n| n.held_trade_count).sum::<usize>(), 1);
    let node = after.nodes.iter().find(|n| n.id == station).unwrap();
    assert!(node.has_interruption() && node.interrupted_lots.is_empty());
    assert!(after.cargo.iter().all(|c| c.reservation != carriage.reservation));
    let player = ViewerScope::Player { actor_id: &w.player };
    for (scope, filter) in [(player, query), (debug, LogisticsQuery::default()),
        (debug, LogisticsQuery { good: Some("kerosene") })] {
        let other = w.logistics_map_snapshot(scope, filter).unwrap();
        assert!(other.nodes.iter().all(|n| n.held_trade_count == 0 && n.interrupted_lots.is_empty()));
    }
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
        id: w.next_diplomatic_order_id(), issuer: FR.into(), counterparty: DE.into(),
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
    let mut inbound = w.bulk_inbound();
    w.dispatch_shortages(&policy, &BTreeSet::new(), &mut inbound).unwrap();
    assert_eq!(inbound, w.bulk_inbound());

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
    let us = w.market_unit_at(NEW_YORK).unwrap();
    for (exporting_unit, place, mode) in [(us, BERLIN, TransportMode::Shipping), (us, TOKYO, TransportMode::Shipping), ("swiss_confederation", ROME, TransportMode::Rail)] {
        let row = w.macro_economy.shipments().iter().find(|s| {
            let Some(c) = &s.carriage else { return false };
            s.commodity == SUGAR && s.origin == exporting_unit && c.centers.as_ref().is_some_and(|[_,to]| to == place)
                && w.transport.plan(c.reservation).unwrap().route().legs.iter().any(|leg| leg.mode == mode)
        }).unwrap_or_else(|| panic!("missing {mode:?} order from {exporting_unit} to {place}"));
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
    let from=w.transport.freight_terminal(NEW_YORK).unwrap().to_owned();
    let to=w.transport.freight_terminal(BERLIN).unwrap().to_owned();
    let permitted=|world:&InitialWorld| {
        let policy=world.trade_policy();
        let allowed=world.equipment_trade_modes(NEW_YORK,BERLIN,"machinery",&policy).is_some();
        assert_eq!(world.equipment_trade_modes(&from,&to,"machinery",&policy).is_some(),allowed);
        allowed
    };
    assert!(permitted(&w));
    let base = price(&w, BERLIN);
    restrict(&mut w, BERLIN, NEW_YORK, TreatyKind::Embargo, false);
    assert!(permitted(&w));
    assert_eq!(price(&w, BERLIN), base);
    let before = w.snapshot();
    assert!(w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(),
        issuer: "organization:gov_united_states_1900".into(),
        counterparty: "organization:gov_german_empire".into(),
        decision: DiplomaticAction::Conclude { treaty: TreatyKind::Blockade, until_day: None },
    }).is_err());
    assert_eq!(w.snapshot(), before);
    assert_eq!(price(&w, BERLIN), base);
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    assert!(!permitted(&w));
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
    assert!(!permitted(&restored));
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(sugar_to(&w, w.market_unit_at(NEW_YORK).unwrap(), BERLIN).is_none());
    let asia = sugar_to(&w, w.market_unit_at(NEW_YORK).unwrap(), TOKYO).unwrap();
    let shipment = asia.id.clone();
    let reservation = asia.carriage.as_ref().unwrap().reservation;
    restrict(&mut w, NEW_YORK, TOKYO, TreatyKind::Embargo, false);
    if w.transport.held(reservation).is_none() {
        let next = w.transport.plan(reservation).unwrap().route().legs[0].profile.travel_minutes;
        w.advance_migrated_domains(i64::from(next), &BTreeMap::new()).unwrap();
    }
    let held = w.trade_shipments().find(|s| s.shipment.id == shipment).unwrap();
    assert!(held.shipment.carriage.as_ref().unwrap().held && held.refund.is_some());
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, true);
    assert!(permitted(&w));
    restrict(&mut w, NEW_YORK, BERLIN, TreatyKind::Embargo, false);
    assert!(!permitted(&w));
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(sugar_to(&w, w.market_unit_at(NEW_YORK).unwrap(), BERLIN).is_none());
}

#[test]
fn broken_bridge_reprices_rail_import_and_preserves_paid_custody() {
    let (b, mut w) = opening(true);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let row = sugar_to(&w, "swiss_confederation", ROME).unwrap();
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

#[test]
fn autonomous_cycle_two_months_and_native_slot() {
    // Keep New York connected to its domestic grain and fuel markets in
    // source-only runs, as it is in the full administrative opening.
    let b = three_continent_markets(&[
        (9650, "place:chicago", "administrative_region:newberry_us_il_state", "united_states_1900", 2),
        (9675, "place:philadelphia", "administrative_region:newberry_us_pa_state", "united_states_1900", 2),
    ]);
    let mut w = b.create("german_empire").unwrap();
    let ids = [BERLIN, TOKYO, NEW_YORK].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    let staples = ["bread", "rice", "bread"];
    let mut previous: [_; 3] = std::array::from_fn(|i| w.macro_economy.local[&ids[i]].goods[staples[i]]);
    let mut stock_moved = [false; 3];
    let mut price_moved = [false; 3];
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
            let current = w.macro_economy.local[id].goods[staples[i]];
            stock_moved[i] |= current.inventory != previous[i].inventory;
            price_moved[i] |= current.price_centimes != previous[i].price_centimes;
            previous[i] = current;
        }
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
                    stock_moved[i] && price_moved[i],
                    "{id} day {day} {} stock_moved={} price_moved={} {:?}",
                    staples[i], stock_moved[i], price_moved[i], previous[i]
                );
                assert!(
                    n.nutrition > 0.80,
                    "{id} day {day} nutrition {} income {} hours {}", n.nutrition, n.income, n.worked_hours
                );
            }
            stock_moved.fill(false);
            price_moved.fill(false);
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

#[test]
fn surplus_reaches_funded_buyers_and_closes_the_retail_shortfall() {
    let wallets = [(1, 1), (1, 1), (1, 0)];
    let ticks = 1000 * PRICE_SCALE;
    assert_eq!(meal_request(&wallets, ticks + 1, 0., 0.), 0.);
    assert_eq!(meal_request(&wallets, ticks, 0.002, 0.001), 0.);
    assert_eq!(meal_request(&wallets, ticks, 0.001, 0.), 0.001);
    assert_eq!(uncovered(meal_request(&wallets, ticks, 0.001, 0.001), 0., 0.001, 0.), 0.001);
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let good = "clothing";
    let [source, berlin, tokyo] =
        [NEW_YORK, BERLIN, TOKYO].map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    let buyers = [&berlin, &tokyo];
    // A single meal basket survives the forward-order cap. Count same-day
    // clearance, longer crossings and substitute production exactly once.
    let mut meals = InboundBook::default();
    meals.meals.insert(berlin.clone(), wallets.to_vec());
    let forward = |book: &InboundBook, commissioned| {
        let incoming = book.all.get(&(berlin.clone(), "rice".into())).copied().unwrap_or_default();
        let once = book.forward_meal(&berlin, ticks, incoming, commissioned);
        restock_limit(0., 0., 0., incoming, once)
    };
    assert_eq!(forward(&meals, 0.), 0.002);
    for alternative in ["wheat", "flour"] {
        let key = (berlin.clone(), alternative.to_owned());
        meals.all.insert(key.clone(), 0.001);
        assert_eq!(forward(&meals, 0.), 0.001);
        assert_eq!(forward(&meals, 0.001), 0.);
        meals.all.remove(&key);
    }
    meals.all.insert((tokyo.clone(), "rice".into()), 0.002);
    assert_eq!(forward(&meals, 0.), 0.002);
    meals.all.insert((berlin.clone(), "rice".into()), 0.001);
    assert_eq!(forward(&meals, 0.), 0.001);
    assert_eq!(forward(&meals, 0.001), 0.);
    meals.all.insert((berlin.clone(), "maize".into()), 0.001);
    assert_eq!(forward(&meals, 0.), 0.);
    // Keep the opening households and tills. Isolate purchases from local
    // production so the only possible fill is a delivery from the third market.
    let mut inputs = w.local_economic_inputs(&BTreeMap::new());
    for (center, input) in &mut inputs {
        input.hours = 0.;
        input.basket.clear();
        if buyers.contains(&center) { input.basket.insert(good, 4.); }
    }
    for center in buyers { w.macro_economy.set_test_local_inventory(center, good, 0.); }
    w.macro_economy.set_test_local_inventory(&source, good, 100.);
    let clear = |w: &mut InitialWorld| {
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        w.advance_paid_transport(w.clock.snapshot().total_minutes);
        let first = w.macro_economy.begin_settlement(w.clock, w.population.totals(),
            &BTreeMap::new(), &mut w.transport, &mut w.ledger).unwrap();
        w.macro_economy.finish_resident_settlement(w.clock, &inputs, &mut w.ledger).unwrap();
        w.assess_arrivals(first).unwrap();
    };
    clear(&mut w);
    for center in buyers {
        let node = &w.macro_economy.local[center];
        assert!(node.funded_household_orders(good)[1] > 1.);
        assert!(!node.input_orders.contains_key(good));
    }

    // No posted spread. A funded order can still pay a surplus wholesale
    // quote, actual carriage and duties. Keep the buyer's retail price fixed.
    let price = 2_000.;
    for id in [&source, &berlin, &tokyo] {
        w.macro_economy.local.get_mut(id).unwrap().goods.get_mut(good).unwrap().set_price(price);
    }
    let seller = w.macro_economy.local.get_mut(&source).unwrap();
    for material in ["cotton_cloth", "wool_cloth"] {
        seller.goods.get_mut(material).unwrap().set_price(100.);
    }
    w.refresh_administrative_markets();
    let mut book = w.administrative_market_book().unwrap().clone();
    book.nodes.retain(|key, _| key == &source || buyers.contains(&key));
    let mut offers = vec![];
    let mut bids = vec![];
    match_quotes(&w, &book, &w.trade_policy(), Some(&BTreeSet::from([good])), None, Some(&mut offers), None, Some(&mut bids), None);
    assert!(bids.is_empty(), "new output must cover the full posted price");
    freight_terms(&mut w, &offers);
    let inbound = w.dispatch_center_offers(offers).unwrap();
    assert_eq!(inbound.len(), 2, "{inbound:?}");
    let sent: f64 = inbound.values().sum();
    let source_loss = w.macro_economy.warehouse(&source).unwrap().last_day.lost_units[good];
    assert!((w.macro_economy.local[&source].goods[good].inventory - (100. - source_loss - sent)).abs() <= 1e-12);
    let mut arrivals = BTreeMap::<i64, Vec<_>>::new();
    for order in w.trade_shipments() {
        let row = order.shipment;
        let target = w.macro_economy.receiving_market(row);
        assert!(buyers.contains(&&target));
        assert_eq!(w.macro_economy.local[&target].goods[good].inventory, 0.);
        let c = row.carriage.as_ref().unwrap();
        let plan = w.transport.plan(c.reservation).unwrap();
        assert!(!plan.route().legs.is_empty());
        assert_eq!(order.goods_payment.unwrap().amount, row.value_centimes);
        assert_eq!(order.freight_payment.unwrap().amount, plan.fare_centimes());
        let carrier = plan.route().carrier_account_id.clone();
        let calls = w.transport.booked_bunker_calls(c.reservation).map(|(index, _, call, at, _)| {
            let seller = crate::formal_ledger::Ledger::market_account_id(&w.macro_economy.markets()[&call.unit].id);
            (format!("marine_bunker_call:{}:{index}", c.reservation), seller, at, call.estimate)
        }).collect::<Vec<_>>();
        assert_eq!(carrier.is_none(), plan.pooled_steam());
        assert_eq!(!calls.is_empty(), plan.pooled_steam());
        let earned = format!("carriage-earned:{}", c.reservation);
        assert!(w.ledger.payment(&earned).is_none());
        arrivals.entry(c.arrival_minute).or_default()
            .push((target, row.units, carrier, earned, c.fare_centimes, row.id.clone(), calls));
    }
    w.macro_economy.validate_transport(&w.transport, &w.ledger).unwrap();

    // Post arrivals at their actual minutes, including those before midnight.
    // A day close must neither lose their volume nor deposit them a second time.
    // Match dispatch's per-market quantities before its *ordered* sum.
    // Calendar order across different markets is not a stable f64 reduction.
    let mut receipts_by_market = BTreeMap::new();
    while !arrivals.is_empty() {
        let before = buyers.map(|id| w.macro_economy.local[id].goods[good].inventory);
        let end = w.clock.snapshot().total_minutes + MINUTES_PER_DAY;
        let mut received = BTreeMap::<String, f64>::new();
        while let Some((&at, _)) = arrivals.first_key_value().filter(|(&at, _)| at <= end) {
            w.advance_paid_transport(at);
            let first = w.macro_economy.last_arrivals().len();
            w.macro_economy.settle_transport(&mut w.transport, &mut w.ledger, at).unwrap();
            w.assess_arrivals(first).unwrap();
            for (id, units, carrier, earned, fare, order, calls) in arrivals.remove(&at).unwrap() {
                if let Some(carrier) = carrier {
                    assert!(w.ledger.has_payment(&earned, crate::formal_ledger::TRANSPORT_ACCOUNT,
                        &carrier, fare, "freight", &order));
                } else {
                    assert!(w.ledger.payment(&earned).is_none());
                    let mut fuel = 0;
                    for (ticket, seller, minute, ceiling) in calls {
                        let paid = w.ledger.posted_amount(&ticket, crate::formal_ledger::TRANSPORT_ACCOUNT,
                            &seller, "goods", "coal").expect("prepaid pooled steam must load at each quay");
                        assert_eq!(w.ledger.payment_minute(&ticket), Some(minute));
                        assert!((1..=ceiling).contains(&paid));
                        fuel += paid;
                    }
                    assert!((1..=fare).contains(&fuel));
                }
                *received.entry(id).or_default() += units;
            }
        }
        clear(&mut w);
        for (center, opening) in buyers.into_iter().zip(before) {
            let node = &w.macro_economy.local[center];
            let row = node.goods[good];
            assert_eq!(row.imports, received.get(center).copied().unwrap_or_default());
            if row.imports == 0. { continue; }
            *receipts_by_market.entry((center.clone(), good.to_owned())).or_insert(0.) += row.imports;
            let [sold, open] = node.funded_household_orders(good);
            assert!(sold > 0. && open < QUANTITY_EPSILON, "{center} sold={sold} open={open}");
            let loss = node.warehouse.as_ref().unwrap().last_day.lost_units.get(good).copied().unwrap_or(0.);
            assert!((sold + row.inventory + loss - opening - row.imports).abs() < QUANTITY_EPSILON);
        }
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }
    assert_eq!(receipts_by_market, inbound);
    let delivered: f64 = receipts_by_market.values().sum();
    assert_eq!(sent, delivered);
    assert!(w.bulk_inbound().is_empty());
    clear(&mut w);
    for center in buyers { assert_eq!(w.macro_economy.local[center].goods[good].imports, 0.); }
}

#[path = "tests/district_resources.rs"]
mod district_resources;

mod settlement;

// The only offer has genuine transport costs. The exact invoice is eligible,
// a one-centime shortfall and a half machine never are; quoting has no side effects.
#[test]
fn p73b_equipment_import_quotes_one_real_lot_against_its_own_cap() {
    let mut world = three_continent_bootstrap().create("german_empire").unwrap();
    let unit = world.market_unit_at(BERLIN).unwrap().to_owned();
    let destination = world.macro_economy.markets()[&unit].id.clone();
    let (start, buyer) = (world.ledger.cash_conservation(), world.macro_economy.shipments().len());
    let to = world.transport.network().area_node(&unit).unwrap();
    let rates = world.transport.freight_rates(world.transport.freight_station(to).unwrap(), ModeSet::ALL, false);
    let supplier = world.macro_economy.markets().iter().filter_map(|(origin, market)| {
        if origin == &unit { return None; }
        let from = world.transport.network().area_node(origin)?;
        let rate = rates[world.transport.freight_station(from)?]?;
        Some((rate.fare, market.id.clone()))
    }).min().unwrap().1;
    for node in world.macro_economy.local.values_mut() {
        node.input_orders.remove("machinery");
        let row = node.goods.get_mut("machinery").unwrap();
        row.demanded = 0.;
        row.unmet = 0.;
        row.produced = 0.;
        row.inventory = 0.;
        row.set_price(2500.);
    }
    world.macro_economy.set_test_local_inventory(&supplier, "machinery", 0.5);
    assert!(world.quote_equipment_import(&destination, 1_000_000).unwrap().is_none());
    world.macro_economy.set_test_local_inventory(&supplier, "machinery", 1.);
    let quote = world.quote_equipment_import(&destination, 1_000_000).unwrap().unwrap();
    assert_eq!(quote.source, supplier);
    assert_eq!(quote.destination, destination);
    assert!(quote.plan.fare_centimes() > 0);
    assert_eq!(quote.total, quote.value + quote.duty + quote.plan.fare_centimes());
    assert!(world.quote_equipment_import(&destination, quote.total - 1).unwrap().is_none());
    assert_eq!(world.quote_equipment_import(&destination, quote.total).unwrap().unwrap().total, quote.total);
    assert_eq!(world.ledger.cash_conservation(), start);
    assert_eq!(world.macro_economy.shipments().len(), buyer);
    assert_eq!(world.macro_economy.local[&supplier].goods["machinery"].inventory, 1.);
    // Keep the route just quoted. Check the atomic money step in isolation from
    // stock withdrawal, and prove a rejected invoice preserves the whole hold.
    use crate::formal_ledger::{Ledger, TRANSPORT_ACCOUNT};
    let buyer_account = "account:equipment_fixture_buyer";
    world.ledger.open_firm("firm:equipment_fixture_buyer", buyer_account, quote.total + 51).unwrap();
    let supplier_unit = world.macro_economy.local[&supplier].unit.clone();
    let market = world.macro_economy.markets()[&supplier_unit].id.clone();
    world.ledger.ensure_market_seller(&market).unwrap();
    let seller = Ledger::market_account_id(&market);
    let now = world.clock.snapshot().total_minutes;
    let cash_before = world.ledger.cash_conservation();
    let fees_before = world.ledger.posted_amount("transport:fare:999", buyer_account,
        TRANSPORT_ACCOUNT, "transport_fare", "transport:999");
    assert!(fees_before.is_none());
    let hold = "machine-order:0|firm:equipment_fixture_buyer|fixture";
    world.ledger.reserve(hold, buyer_account, quote.total - 1).unwrap();
    let before = world.ledger.snapshot();
    assert!(quote.debit_reserved_invoice(&mut world.ledger, hold, buyer_account, &seller,
        &[], "equipment:fixture", 999, now).is_err());
    assert_eq!(world.ledger.snapshot(), before);
    world.ledger.release(hold, quote.total - 1).unwrap();
    world.ledger.reserve(hold, buyer_account, quote.total + 20).unwrap();
    let duties = if quote.duty > 0 {
        vec![(world.ledger.treasury_account("organization:fixture_equipment_customs").unwrap(), quote.duty)]
    } else { vec![] };
    quote.debit_reserved_invoice(&mut world.ledger, hold, buyer_account, &seller,
        &duties, "equipment:fixture", 999, now).unwrap();
    assert_eq!(world.ledger.cash_conservation(), cash_before);
    assert_eq!(world.ledger.default_account("firm:equipment_fixture_buyer").unwrap().available, 51);
    assert!(world.ledger.has_payment("purchase:equipment:fixture", buyer_account, &seller,
        quote.value, "purchase", "equipment:fixture"));
    let committed = world.ledger.snapshot();
    assert_eq!(Ledger::restore(&committed, true).unwrap().snapshot(), committed);
}


// Test on a real scheduled route with a 1-tonne commodity. The path's
// fixture fare is measured, not assigned to the official market.
fn p490_slot_edge_fixture() -> (InitialWorld, Offer, Arc<BulkRoute>, i64, i64) {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let mut offer = competing_buyers(&mut w, "coal", 2.).into_iter().find(|o| o.destination.place == BERLIN).unwrap();
    let path = w.transport.bulk_route(&offer.origin.place, &offer.destination.place, offer.modes).unwrap();
    let fare = |load| w.transport.quote_bulk(&path, load, 0, MINUTES_PER_DAY - 1).unwrap().fare_centimes();
    let (one, two) = (fare(1), fare(2));
    assert!(one > 0);
    assert_eq!(two, 2 * one);
    assert_eq!(offer.mass.slots(1.).unwrap(), 1);
    assert_eq!(offer.mass.slots(1.05).unwrap(), 2);
    offer.ask = 100.;
    offer.bid = 100. + 1.15 * one as f64;
    offer.duty_bp = Some(0);
    (w, offer, path, one, two)
}

#[test]
fn p490_funded_fraction_above_slot_edge_recovers_profitable_tonne() {
    let (w, offer, route, one, two) = p490_slot_edge_fixture();
    let window = DeliveryWindow { cutoff: i64::MAX, ordinary: 0. };
    let limit = LotLimit { mass: offer.mass, amount: 2., ask: offer.ask, capital: 200.,
        budget: 105 + two, separate: 0, whole_units: false };
    let old = limit.quote(&w, &route, |_| 0).unwrap().unwrap();
    assert_eq!((old.units, old.landed), (1.05, 105 + two));
    assert!(old.landed as f64 >= offer.bid * old.units);
    let exact = offer.quote_path(&w, &limit, &route, &mut false, window).unwrap().unwrap();
    assert_eq!((exact.units, exact.landed, exact.plan.load_units()), (1., 100 + one, 1));
    assert!((exact.landed as f64) < offer.bid * exact.units);
    let bigger = LotLimit { budget: 200 + two, ..limit };
    let max = offer.quote_path(&w, &bigger, &route, &mut false, window).unwrap().unwrap();
    assert_eq!(max.units, 2.);
}

#[test]
fn p490_manually_priced_downsize_preserves_cargo_duties_budgets_and_hold() {
    let (w, mut offer, route, one, two) = p490_slot_edge_fixture();
    offer.duty_bp = Some(1000);
    offer.bid += 10.;
    let window = DeliveryWindow { cutoff: i64::MAX, ordinary: 0. };
    let limit = LotLimit { mass: offer.mass, amount: 1.05, ask: offer.ask, capital: 105.,
        budget: 105 + two + offer.duties(105), separate: 0, whole_units: false };
    let before = w.ledger.snapshot();
    let lot = offer.quote_path(&w, &limit, &route, &mut false, window).unwrap().unwrap();
    assert_eq!(lot.units, 1.);
    assert!(offer.duties(100) > 0);
    assert_eq!(lot.landed, 100 + one + offer.duties(100));
    assert!(lot.landed <= limit.budget);
    let short = LotLimit { budget: one - 1, ..limit };
    assert!(offer.quote_path(&w, &short, &route, &mut false, window).unwrap().is_none());
    let thin = LotLimit { capital: 50., ..limit };
    assert!(offer.quote_path(&w, &thin, &route, &mut false, window).unwrap().is_none());
    assert_eq!(w.ledger.snapshot(), before);
    assert!(w.macro_economy.shipments().is_empty());
}

#[test]
fn p490_slot_fallback_respects_late_window_and_requotes_without_priority_leak() {
    let (w, offer, route, one, two) = p490_slot_edge_fixture();
    let limit = LotLimit { mass: offer.mass, amount: 2., ask: offer.ask, capital: 200.,
        budget: 200 + two, separate: 0, whole_units: false };
    let max = limit.quote(&w, &route, |_| 0).unwrap().unwrap();
    let arrival = max.plan.arrival_minute();
    for reverse in [false, true] {
        let windows = [DeliveryWindow { cutoff: arrival, ordinary: 0. },
            DeliveryWindow { cutoff: 0, ordinary: 1. },
            DeliveryWindow { cutoff: 0, ordinary: 0. }];
        let mut got = [None; 3];
        let order = if reverse { [2,1,0] } else { [0,1,2] };
        let mut closed = false;
        for i in order {
            got[i] = offer.quote_path(&w, &limit, &route, &mut closed, windows[i]).unwrap()
                .map(|lot| (lot.units, lot.landed));
        }
        assert_eq!(got, [Some((2., 200 + two)), Some((1., 100 + one)), None]);
        assert!(!closed);
    }
}

#[test]
fn p496b_funded_coke_forward_order_retries_without_double_counting() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let setup = competing_buyers(&mut w, "cotton_cloth", 8.);
    let mut valid = setup.iter().find(|o| o.destination.place == BERLIN).unwrap().clone();
    let good = "coke";
    valid.good = Arc::new(good.into());
    valid.mass = w.macro_economy.center_terms(good).unwrap().0;
    valid.need = 1.;
    valid.ask = 10.;
    valid.bid = 1_000_000.;
    let origin = valid.origin.pool.stock.clone();
    let dest = valid.destination.pool.stock.clone();
    // A rejected offer from another origin must not use this buyer's order.
    let mut bad = valid.clone();
    bad.origin = Arc::clone(&setup.iter().find(|o| o.destination.place == TOKYO).unwrap().destination);
    bad.bid = bad.ask;
    let rejected_origin = bad.origin.pool.stock.clone();
    for market in [&origin, &rejected_origin, &dest] {
        w.macro_economy.set_test_local_inventory(market, good, 0.);
        let node = w.macro_economy.local.get_mut(market).unwrap();
        node.goods.get_mut(good).unwrap().produced = 0.;
        node.input_orders.remove(good);
    }
    w.macro_economy.local.get_mut(&dest).unwrap().input_orders.insert(good.into(), 1.);
    let b = &InboundBook::default();
    let before = w.ledger.snapshot();
    let posted = |w: &InitialWorld, from: &str| {
        w.macro_economy.local[from].export_bids.get(good).copied().unwrap_or_default()
    };
    w.place_restock_bids(vec![valid.clone()], b).unwrap();
    let once = posted(&w, &origin);
    assert!(once >= 0.001 && once <= 1., "payable coke lot: {once}");
    w.place_restock_bids(vec![bad.clone()], b).unwrap();
    assert_eq!(posted(&w, &rejected_origin), 0.);
    w.place_restock_bids(vec![bad, valid.clone(), valid.clone()], b).unwrap();
    assert_eq!(posted(&w, &origin), once);
    assert_eq!(posted(&w, &rejected_origin), 0.);
    let mut covered = InboundBook::default();
    covered.all.insert((dest.clone(), good.into()), 1.);
    covered.soon.insert((dest.clone(), good.into()), 1.);
    w.place_restock_bids(vec![valid.clone()], &covered).unwrap();
    assert_eq!(posted(&w, &origin), 0.);
    // Reuse the same freight fixture. A coal surplus is insufficient
    // without a registered shift. Prior calls consume its output only once.
    let opening = w.economic_opening;
    w.economic_opening = crate::formal_bootstrap::EconomicOpening::JointIndustryRetailLamps1900V164;
    let seller = &w.macro_economy.local[&origin];
    let coal = seller.goods["coal"].inventory;
    let surplus = (2. * seller.funded_daily_orders("coal")).max(seller.reserve_shelf("coal")) + 10.;
    w.macro_economy.set_test_local_inventory(&origin, "coal", surplus);
    assert!(coke::Charge::at_source(&w, b, &valid, 0., 0.).is_none());
    w.place_restock_bids(vec![valid.clone()], b).unwrap();
    assert_eq!(posted(&w, &origin), 0.);
    let mut quoted = valid.clone();
    quoted.shift_supply = Some(0.25);
    w.macro_economy.local.get_mut(&origin).unwrap().export_bids.insert(good.into(), 0.1);
    let room = coke::Charge::at_source(&w, b, &quoted, 0.2, 0.05).unwrap();
    assert_eq!(room.limit(1.), Some(0.3));
    assert_eq!(room.split(0.3), Some((0.15, 0.15)));
    assert!(room.split(0.301).is_none());
    w.macro_economy.local.get_mut(&origin).unwrap().export_bids.remove(good);
    w.macro_economy.set_test_local_inventory(&origin, "coal", coal);
    w.economic_opening = opening;
    // A paper session goes to the destination book only on acceptance.
    valid.good=Arc::new("paper".into());
    valid.mass=w.macro_economy.center_terms("paper").unwrap().0;
    for center in [&origin,&dest] {
        w.macro_economy.set_test_local_inventory(center,"paper",0.);
    }
    let mut session=InboundBook::default();
    session.paper.insert(dest.clone(),1.);
    w.place_restock_bids(vec![valid],&session).unwrap();
    let day=w.clock.current_day();
    let accepted=w.macro_economy.local[&origin].export_bids["paper"];
    assert!((0.001..=1.).contains(&accepted));
    assert_eq!(w.macro_economy.local[&dest].paper_forwarded,Some((day,accepted)));
    let mut saved=serde_json::to_value(&w.macro_economy.local[&dest]).unwrap();
    let read=|value|serde_json::from_value::<crate::formal_macro::LocalMarket>(value).unwrap().paper_forwarded;
    assert_eq!(read(saved.clone()),Some((day,accepted)));
    saved.as_object_mut().unwrap().remove("paper_forwarded");
    assert_eq!(read(saved),None);
    w.macro_economy.local.get_mut(&dest).unwrap().paper_forwarded=None;
    let base=w.macro_economy.commissioning_shortfall(&dest,"paper");
    w.macro_economy.offer_paper_work(day,session.paper.clone(),&session.all);
    assert_eq!(w.macro_economy.commissioning_shortfall(&dest,"paper"),base);
    w.macro_economy.local.get_mut(&dest).unwrap().paper_forwarded=Some((day,accepted));
    w.macro_economy.offer_paper_work(day,session.paper.clone(),&session.all);
    let pending=w.macro_economy.commissioning_shortfall(&dest,"paper");
    w.place_restock_bids(Vec::new(),&session).unwrap();
    assert_eq!(w.macro_economy.local[&dest].paper_forwarded,None);
    w.macro_economy.offer_paper_work(day,session.paper,&session.all);
    assert!((w.macro_economy.commissioning_shortfall(&dest,"paper")-pending-accepted).abs()<1e-8);
    assert_eq!(w.ledger.snapshot(), before);
    assert!(w.macro_economy.shipments().is_empty());
}

#[test]
fn p492_machine_works_pool_only_payable_uncovered_orders() {
    let mut w = three_continent_bootstrap().create("german_empire").unwrap();
    let good = "machinery";
    let mut bids = competing_buyers(&mut w, good, 8.);
    let source = bids[0].origin.pool.stock.clone();
    w.macro_economy.set_test_local_inventory(&source, good, 0.);
    w.macro_economy.local.get_mut(&source).unwrap().input_orders.remove(good);
    for bid in &mut bids {
        let target = &bid.destination.pool.stock;
        w.macro_economy.set_test_local_inventory(target, good, 0.005);
        let node = w.macro_economy.local.get_mut(target).unwrap();
        node.input_orders.insert(good.into(), 0.021);
        bid.bid = 1_000_000.;
    }
    let cash = w.ledger.cash_conservation();
    let mut inbound = InboundBook::default();
    let key = (bids[0].destination.pool.stock.clone(), good.to_owned());
    inbound.all.insert(key.clone(), 0.016);
    w.place_restock_bids(bids.clone(), &inbound).unwrap();
    assert_eq!(w.macro_economy.commission_batches(&source, good, 1000), 0);
    inbound.all.clear();
    let duplicate = bids[0].clone();
    bids.push(duplicate);
    w.place_restock_bids(bids.clone(), &inbound).unwrap();
    assert!((w.macro_economy.local[&source].export_bids[good] - 0.032).abs() < 1e-9);
    assert_eq!(w.macro_economy.commission_batches(&source, good, 1000), 1);
    w.macro_economy.local.get_mut(&key.0).unwrap().producer_cash = 0.;
    bids[1].bid = bids[1].ask + 1.;
    w.place_restock_bids(bids, &inbound).unwrap();
    assert!(!w.macro_economy.local[&source].export_bids.contains_key(good));
    assert_eq!(w.ledger.cash_conservation(), cash);
    assert!(w.macro_economy.shipments().is_empty());
}
