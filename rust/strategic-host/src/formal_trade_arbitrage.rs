//! Daily spot consignments between registered merchants. The receiving merchant
//! contracts the line haul at the network tariff, independently of the market bid.
use super::{FreightLot, FreightState, InitialWorld, Ledger, Plan, TradePolicy, Traffic, TRANSPORT_ACCOUNT};
use crate::{
    formal_ledger::PaymentLeg,
    formal_macro::{RetailQuote, PRICE_SCALE},
    formal_save::invalid,
};
use std::{collections::BTreeMap, io};

struct Merchant {
    firm: String,
    account: String,
    place: String,
    station: String,
    goods: Vec<String>,
}

struct Order {
    good: String,
    quantity: i64,
    terms: Consignment,
    ask: RetailQuote,
    plan: Plan,
    profit: i64,
}

#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Consignment {
    pub(super) ticks: i64,
    pub(super) bid: i64,
}

impl FreightLot {
    pub(super) fn arbitrage_hold(&self) -> Option<(String, i64)> {
        let order = self.arbitrage.as_ref()?;
        (self.dispatches.len() == 1 && matches!(self.state, FreightState::InTransit { .. }))
            .then(|| (format!("arbitrage:{}", self.id), order.bid))
    }

    pub(super) fn auto_sale_pending(&self) -> bool {
        self.arbitrage.is_some()
            && self.dispatches.len() == 1
            && matches!(self.state, FreightState::Delivered { .. })
    }
}

impl Consignment {
    pub(super) fn invoice(&self, lot: &FreightLot, payer: &str, ledger: &Ledger) -> io::Result<i128> {
        let ticks = self.ticks;
        if !(1..=super::MAX_AMOUNT).contains(&self.bid)
            || ticks < PRICE_SCALE
            || (i128::from(ticks) + i128::from(PRICE_SCALE / 2)) / i128::from(PRICE_SCALE)
                != i128::from(lot.purchase_unit_price)
            || !ledger.has_payment_batch(&lot.purchase_reference())
            || lot
                .dispatches
                .first()
                .and_then(|leg| leg.carrier_account_id.as_deref())
                .is_none_or(|id| id == payer)
        {
            return Err(invalid("自动采购的成交价、付款批次或承运人无效。"));
        }
        let scale = 1000 * i128::from(PRICE_SCALE);
        Ok((i128::from(lot.quantity_milli) * i128::from(ticks) + scale - 1) / scale)
    }
}

// The catalogue quotes daily spoilage in basis points. Prorate it over the
// actual schedule, including waits. This is an expected cost, not a second
// inventory write or a payment to an invented loss account.
fn expected_loss(good: &str, value: i64, plan: &Plan) -> Option<i64> {
    #[derive(serde::Deserialize)]
    struct Catalogue {
        commodities: Vec<Commodity>,
    }
    #[derive(serde::Deserialize)]
    struct Commodity {
        commodity_id: String,
        spoilage_bp_per_day: u32,
    }
    static RATES: std::sync::LazyLock<BTreeMap<String, u32>> = std::sync::LazyLock::new(|| {
        let catalogue: Catalogue =
            serde_json::from_slice(include_bytes!("../../../data/alpha/commodity_market_1900.json"))
                .expect("validated commodity catalogue");
        catalogue.commodities.into_iter().map(|row| (row.commodity_id, row.spoilage_bp_per_day)).collect()
    });
    let scale = i128::from(crate::formal_clock::MINUTES_PER_DAY) * 10_000;
    let minutes = i128::from(plan.arrival_minute() - plan.departure_minute());
    let fraction = (minutes * i128::from(*RATES.get(good)?)).min(scale);
    Some(((i128::from(value) * fraction + scale - 1) / scale) as i64)
}

impl InitialWorld {
    fn freight_merchants(&self) -> Vec<Merchant> {
        self.organizations()
            .filter(|org| org.is_merchant() && self.counter_open(&org.id))
            .filter_map(|org| {
                let firm = org.firm.as_deref()?;
                let manager = org.principal()?;
                if self.current_place(manager)? != org.place
                    || !self.organization_can_manage(&org.id, manager)
                    || self.work_opening.organization(firm)? != org.id
                    || !self.transport.has_cargo_service(&org.place)
                {
                    return None;
                }
                let account = self.ledger.default_account(firm)?.account_id;
                if org.account.as_deref()? != account || !self.ledger.is_carrier_account(account) {
                    return None;
                }
                let station = self.transport.network().routing_node(&org.place)?;
                Some(Merchant {
                    firm: firm.into(),
                    account: account.into(),
                    place: org.place.clone(),
                    station: station.into(),
                    goods: org.goods.clone(),
                })
            })
            .collect()
    }

    // A speculative sale may spend posted cash, never convert a wholesale
    // reserve into newly issued money or draw on receipts owed to producers.
    fn spot_cash(&self, unit: &str) -> i64 {
        let market = &self.macro_economy.markets()[unit];
        (self.macro_economy.trade_budget(unit, &self.ledger) - market.gold_reserve_units.floor() as i64).max(0)
    }

    pub(super) fn try_arbitrage_sale(&mut self, id: u64, policy: &TradePolicy) -> io::Result<()> {
        let lot = &self.freight.lots[&id];
        let Ok((price, amount)) = self.lot_sale_quote(lot, policy) else { return Ok(()) };
        let unit = self.market_unit_at(lot.delivery()?).expect("quoted market");
        let cash = self.spot_cash(unit);
        let floor = lot.arbitrage.as_ref().map_or(amount, |order| order.bid);
        if cash >= amount.min(floor) {
            self.settle_lot_sale(id, price, amount.min(cash))?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_trade_arbitrage(&mut self) -> io::Result<()> {
        let policy = self.trade_policy();
        for id in self.freight.awaiting_bid.clone() {
            self.try_arbitrage_sale(id, &policy)?;
        }
        let merchants = self.freight_merchants();
        if merchants.len() < 2 {
            return Ok(());
        }
        let mut incoming = BTreeMap::<(String, String), f64>::new();
        for row in self.macro_economy.fulfillable_shipments() {
            let center = self.macro_economy.receiving_market(row);
            *incoming.entry((center, row.commodity.clone())).or_default() += row.units;
        }
        for &id in self.freight.moving.values().chain(&self.freight.awaiting_bid) {
            let lot = &self.freight.lots[&id];
            if lot.arbitrage.is_none() {
                continue;
            }
            let to = &lot.dispatches.last().expect("consigned lot").to;
            if let Some(unit) = self.market_unit_at(to) {
                *incoming.entry((self.stock_center(unit, to), lot.good.clone())).or_default() +=
                    lot.quantity_milli as f64 / 1000.;
            }
        }
        // One best executable order per shop per day. Quotes and funds are
        // checked again for each shop after earlier reservations have posted.
        for owner in &merchants {
            let cash = self.ledger.default_account(&owner.firm).unwrap().available;
            if cash <= 1 {
                continue;
            }
            let mut best: Option<Order> = None;
            for carrier in &merchants {
                if owner.station == carrier.station || owner.account == carrier.account {
                    continue;
                }
                for good in &owner.goods {
                    if let Some(order) = self.arbitrage_offer(owner, carrier, good, cash, &policy, &incoming) {
                        if best.as_ref().is_none_or(|b| order.profit > b.profit) {
                            best = Some(order);
                        }
                    }
                }
            }
            if let Some(order) = best {
                let to = &order.plan.route().to;
                let center = self.stock_center(self.market_unit_at(to).unwrap(), to);
                *incoming.entry((center, order.good.clone())).or_default() += order.quantity as f64 / 1000.;
                self.book_arbitrage(owner, order)?;
            }
        }
        Ok(())
    }

    fn arbitrage_offer(
        &mut self,
        owner: &Merchant,
        carrier: &Merchant,
        good: &str,
        cash: i64,
        policy: &TradePolicy,
        incoming: &BTreeMap<(String, String), f64>,
    ) -> Option<Order> {
        let to = &carrier.station;
        let modes = policy.modes(&owner.station, to, None)?;
        let source = self.market_unit_at(&owner.place)?.to_owned();
        let target = self.market_unit_at(to)?.to_owned();
        let from_stock = self.stock_center(&source, &owner.place);
        let to_stock = self.stock_center(&target, to);
        if from_stock == to_stock {
            return None;
        }
        let (mass, days, liquidity) = self.macro_economy.freight_terms(good)?;
        let sale = self.local_market_quote(&target, &to_stock, good).ok()?;
        let buy = self.local_market_quote(&source, &from_stock, good).ok()?;
        let need = days * sale.demand_units_per_day
            - sale.allocated_stock_units
            - incoming.get(&(to_stock.clone(), good.into())).copied().unwrap_or_default();
        let supply = buy.allocated_stock_units - 2. * buy.demand_units_per_day;
        if need <= 0. || supply <= 0. {
            return None;
        }
        let ticks = self.macro_economy.local[&from_stock].goods[good].price_ticks_at(buy.unit_centimes);
        let bid_ticks = self.macro_economy.local[&to_stock].goods[good].price_ticks_at(sale.unit_centimes);
        if ticks >= bid_ticks {
            return None;
        }
        let budget = self.spot_cash(&target);
        if budget <= 0 {
            return None;
        }
        let now = self.clock.snapshot().total_minutes;
        let sample = self
            .transport
            .quote_service_from_origin(&owner.place, to, &owner.place, modes, 1, now, Traffic::PlayerFreight)
            .ok()?;
        if sample.fare_centimes() >= cash {
            return None;
        }
        let ceiling = sample
            .route()
            .legs
            .iter()
            .map(|leg| {
                self.transport
                    .service_capacity(&leg.segment_id, &leg.from)
                    .map_or(0, |c| c.cargo_limit.min(c.line_limit))
            })
            .min()?;
        let affordable =
            mass.affordable_units(ceiling, ticks as f64 / PRICE_SCALE as f64, sample.fare_centimes(), cash);
        let units = affordable
            .min(need)
            .min(supply)
            .min(liquidity)
            .min(budget as f64 * PRICE_SCALE as f64 / bid_ticks as f64);
        let quantity = (units * 1000.).floor() as i64;
        let slots = mass.slots_milli(quantity).ok()?;
        let plan = if slots == 1 {
            sample
        } else {
            self.transport
                .quote_service_from_origin(
                    &owner.place,
                    to,
                    &owner.place,
                    modes,
                    slots,
                    now,
                    Traffic::PlayerFreight,
                )
                .ok()?
        };
        let ask = self.retail_quote_at(&source, &from_stock, good, quantity).ok()?;
        let bid = self.freight_bid_at(&target, &to_stock, good, quantity).ok()?;
        let fare = plan.fare_centimes();
        if fare <= 0 || cash < ask.amount_centimes + fare || bid.amount_centimes > budget {
            return None;
        }
        let duties: i64 = self
            .import_duties(&source, &target, Some((&owner.place, to)), bid.amount_centimes)
            .into_iter()
            .map(|(_, fee)| fee)
            .sum();
        let loss = expected_loss(good, bid.amount_centimes, &plan)?;
        let profit = bid.amount_centimes - ask.amount_centimes - fare - duties - loss;
        (profit > 0).then(|| Order {
            good: good.into(),
            quantity,
            terms: Consignment { ticks, bid: bid.amount_centimes },
            ask,
            plan: plan.with_carrier_account(&carrier.account),
            profit,
        })
    }

    fn book_arbitrage(&mut self, owner: &Merchant, order: Order) -> io::Result<()> {
        let Order { good, quantity, terms, ask, plan, .. } = order;
        let target = self.market_unit_at(&plan.route().to).ok_or_else(|| invalid("missing bid market"))?;
        let buyer = format!("account:market_receipts:{}", self.macro_economy.markets()[target].id);
        let bid = terms.bid;
        let unit = self.market_unit_at(&owner.place).ok_or_else(|| invalid("missing merchant market"))?.to_owned();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let id = self.freight.lots.len() as u64 + 1;
        let lot = FreightLot {
            id,
            origin: owner.place.clone(),
            owner: owner.firm.clone(),
            good,
            quantity_milli: quantity,
            purchase_unit_price: ask.unit_centimes,
            arbitrage: Some(terms),
            purchase_centimes: ask.amount_centimes,
            freight_centimes: 0,
            carrier_account_id: None,
            state: FreightState::Purchased,
            dispatches: Vec::new(),
        };
        let reference = lot.purchase_reference();
        let now = self.clock.snapshot().total_minutes;
        let fare = plan.fare_centimes();
        self.ledger.ensure_market_seller(&market)?;
        let reservation = self.transport.reserve_freight(plan)?;
        let hold = format!("arbitrage:{id}");
        if let Err(err) = self.ledger.reserve(&hold, &buyer, bid) {
            self.transport.finish(reservation);
            return Err(err);
        }
        // sell_existing_stock debits inventory only after the entire payment succeeds.
        let purchase =
            self.macro_economy.sell_existing_stock(&unit, &market, ask, lot.purchase_unit_price, |amount| {
                let legs = [
                    PaymentLeg {
                        id: &format!("purchase:{reference}"),
                        from: &owner.account,
                        to: &format!("account:market_receipts:{market}"),
                        amount,
                        kind: "purchase",
                        reference: &reference,
                    },
                    PaymentLeg {
                        id: &format!("transport:fare:{reservation}"),
                        from: &owner.account,
                        to: TRANSPORT_ACCOUNT,
                        amount: fare,
                        kind: "transport_fare",
                        reference: &format!("transport:{reservation}"),
                    },
                ];
                self.ledger.batch_payment(&reference, &legs, now, &BTreeMap::new())
            });
        if let Err(err) = purchase {
            self.transport.finish(reservation);
            self.ledger.release(&hold, bid)?;
            return Err(err);
        }
        self.freight.lots.insert(id, lot);
        self.record_dispatch(id, reservation);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind},
        WorldBootstrap,
    };
    use crate::transport::TransportMode;

    const FROM: &str = "place:london";
    const TO: &str = "place:berlin";
    const SHOP: &str = "organization:opening_london_merchant";
    const OWNER: &str = "firm:opening_london_merchant";
    const CARRIER: &str = "firm:opening_berlin_merchant";
    const GOOD: &str = "kerosene";

    fn advance(w: &mut InitialWorld, minutes: i64) {
        w.advance_migrated_domains(minutes, &BTreeMap::new()).unwrap();
        let (cash, authorized) = w.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }

    fn center(w: &InitialWorld, place: &str) -> String {
        w.stock_center(w.market_unit_at(place).unwrap(), place)
    }

    fn cash(w: &InitialWorld, firm: &str) -> i64 {
        w.ledger.default_account(firm).unwrap().cash
    }

    fn fixture(b: &WorldBootstrap) -> InitialWorld {
        let mut w = b.create("british_isles_1900").unwrap();
        advance(&mut w, 1440);
        w.accept_organization_partnership(SHOP).unwrap();
        w.contribute_to_business(SHOP, 500).unwrap();
        let target = w.market_unit_at(TO).unwrap().to_owned();
        let market = w.macro_economy.markets()[&target].id.clone();
        let payer = w.balance().unwrap().account_id.to_owned();
        w.ledger.ensure_market_seller(&market).unwrap();
        w.ledger
            .transfer(
                "test:market",
                &payer,
                &format!("account:market_receipts:{market}"),
                1200,
                1440,
                "purchase",
                &market,
            )
            .unwrap();
        for (place, inventory, price) in [(FROM, 100000., 120.25), (TO, 0., 800.)] {
            let key = center(&w, place);
            w.macro_economy.set_test_local_inventory(&key, GOOD, inventory);
            let row = w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap();
            row.set_price(price);
            row.demanded = 10.;
        }
        w
    }

    #[test]
    fn headless_carrier_delivery_and_multiday_replay() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        let initial = w.ledger.cash_conservation();
        let carrier = w.ledger.default_account(CARRIER).unwrap().account_id.to_owned();
        let source = center(&w, FROM);
        let target = center(&w, TO);
        let stock = w.macro_economy.local[&source].goods[GOOD].inventory;
        let owner = cash(&w, OWNER);
        w.settle_trade_arbitrage().unwrap();

        assert_eq!(w.freight.lots.len(), 1);
        let lot = &w.freight.lots[&1];
        assert_eq!(lot.owner(), OWNER);
        assert_eq!(lot.good, GOOD);
        let qty = lot.quantity_milli as f64 / 1000.;
        assert_eq!(w.macro_economy.local[&source].goods[GOOD].inventory, stock - qty);
        let FreightState::InTransit { reservation_id, ref destination } = lot.state else { panic!() };
        assert_eq!(destination, TO);
        let plan = w.transport.plan(reservation_id).unwrap();
        assert_eq!(plan.route().carrier_account_id.as_deref(), Some(carrier.as_str()));
        let fare = plan.fare_centimes();
        let arrival = plan.arrival_minute();
        assert!(fare > 0);
        assert_eq!(cash(&w, OWNER), owner - lot.purchase_centimes - fare);
        assert_eq!(w.ledger.cash_conservation(), initial);
        let mut replay = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let credit = format!("transport:carrier:{reservation_id}");
        for world in [&mut w, &mut replay] {
            advance(world, arrival - 1441);
            let before = world.ledger.cash_conservation();
            let on_hand = world.macro_economy.local[&target].goods[GOOD].inventory;
            let payee = cash(world, CARRIER);
            let seller = cash(world, OWNER);
            assert!(world.ledger.payment(&credit).is_none());
            advance(world, 1);
            let FreightState::Sold { revenue_centimes, .. } = world.freight.lots[&1].state else {
                panic!(
                    "{:?} budget={} quote={:?}",
                    world.freight.lots[&1],
                    world.spot_cash(world.market_unit_at(TO).unwrap()),
                    world.freight_sale_quote(1)
                )
            };
            assert_eq!(world.macro_economy.local[&target].goods[GOOD].inventory, on_hand + qty);
            assert_eq!(cash(world, CARRIER), payee + fare);
            assert_eq!(cash(world, OWNER), seller + revenue_centimes);
            assert_eq!(world.ledger.cash_conservation(), before);
            assert_eq!(world.ledger.payment(&credit).unwrap().amount, fare);
            println!(
                "arrival={arrival} before={} after={} fare={} revenue={} quantity_milli={}",
                before.0,
                world.ledger.cash_conservation().0,
                fare,
                revenue_centimes,
                world.freight.lots[&1].quantity_milli
            );
            advance(world, 1440);
        }
        assert_eq!(w.snapshot()["freight"], replay.snapshot()["freight"]);
        assert!(w.ledger.snapshot() == replay.ledger.snapshot());
        let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let (cash, base) = restored.ledger.cash_conservation();
        let (_, sold, payments) = restored.ledger.freight_transaction_counts();
        let received: i64 = restored
            .freight
            .lots
            .values()
            .flat_map(|l| &l.dispatches)
            .filter_map(|d| restored.ledger.payment(&format!("transport:carrier:{}", d.reservation_id)))
            .map(|p| p.amount)
            .sum();
        assert_eq!(sold, payments);
        assert_eq!(cash, base);
        println!(
            "sold={sold} carrier_centimes={received} ledger_cash={cash} authorized={base} delta={}",
            cash - base
        );
    }

    #[test]
    fn daily_matching_compares_funded_bids_across_three_continents() {
        let mut b = WorldBootstrap::load().unwrap();
        let country = "british_isles_1900";
        // A well-capitalized opening customer funds both competing markets
        // and the exporter. No balance is injected after the world opens.
        b.residents.insert(b.opening_people[country].id.clone(), 500_000);
        let mut w = b.create(country).unwrap();
        w.register_arrival_organizations("place:new_york").unwrap();
        advance(&mut w, 1440);
        w.accept_organization_partnership(SHOP).unwrap();
        w.contribute_to_business(SHOP, 10_000).unwrap();
        let source = center(&w, FROM);
        w.macro_economy.set_test_local_inventory(&source, GOOD, 100_000.);
        w.macro_economy.local.get_mut(&source).unwrap().goods.get_mut(GOOD).unwrap().set_price(150.);
        let payer = w.balance().unwrap().account_id.to_owned();
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.firm == OWNER).unwrap();
        let mut accounts = Vec::new();
        for place in ["place:tokyo", "place:new_york"] {
            let carrier = merchants.iter().find(|m| m.place == place).unwrap();
            let unit = w.market_unit_at(&carrier.station).unwrap();
            let market = w.macro_economy.markets()[unit].id.clone();
            let key = center(&w, &carrier.station);
            w.ledger.ensure_market_seller(&market).unwrap();
            w.ledger
                .transfer(
                    &format!("customer:{place}"),
                    &payer,
                    &format!("account:market_receipts:{market}"),
                    200_000,
                    1440,
                    "service_fee",
                    &market,
                )
                .unwrap();
            w.macro_economy.set_test_local_inventory(&key, GOOD, 0.);
            let row = w.macro_economy.local.get_mut(&key).unwrap().goods.get_mut(GOOD).unwrap();
            row.set_price(3500.);
            row.demanded = 50.;
            let offer = w
                .arbitrage_offer(
                    owner,
                    carrier,
                    GOOD,
                    w.ledger.default_account(OWNER).unwrap().available,
                    &w.trade_policy(),
                    &BTreeMap::new(),
                )
                .unwrap_or_else(|| panic!("no funded offer for {place}"));
            assert_eq!(offer.plan.route().carrier_account_id.as_ref(), Some(&carrier.account));
            assert!(offer.profit > 0);
            accounts.push(carrier.account.clone());
        }
        assert!(w.freight.lots.is_empty());
        advance(&mut w, 1440);
        let lots: Vec<_> = w.freight.lots.values().filter(|lot| lot.owner() == OWNER).collect();
        assert_eq!(lots.len(), 1);
        let lot = lots[0];
        assert!(accounts.contains(lot.carrier_account_id.as_ref().unwrap()));
        let FreightState::InTransit { reservation_id, .. } = lot.state else { panic!() };
        assert!(w.ledger.payment(&format!("transport:carrier:{reservation_id}")).is_none());
        let (cash, base) = w.ledger.cash_conservation();
        println!(
            "daily_dispatched={} in_transit=1 carrier_centimes=0 ledger_cash={cash} authorized={base} delta={}",
            lots.len(),
            cash - base
        );
    }

    #[test]
    fn no_order_under_embargo_blockade_unfunded_or_unprofitable() {
        let b = WorldBootstrap::load().unwrap();
        let mut w = fixture(&b);
        let merchants = w.freight_merchants();
        let owner = merchants.iter().find(|m| m.firm == OWNER).unwrap();
        let carrier = merchants.iter().find(|m| m.firm == CARRIER).unwrap();
        let offer = |w: &mut InitialWorld| {
            let available = w.ledger.default_account(OWNER).unwrap().available;
            w.arbitrage_offer(owner, carrier, GOOD, available, &w.trade_policy(), &BTreeMap::new())
        };
        let first = offer(&mut w).unwrap();
        assert!(expected_loss(GOOD, first.terms.bid, &first.plan).unwrap() > 0);
        let cash_before = cash(&w, OWNER);
        let stock_before = w.macro_economy.local[&center(&w, FROM)].goods[GOOD].inventory;
        let hold = cash_before - first.plan.fare_centimes() / i64::from(first.plan.load_units());
        w.ledger.reserve("test:hold", &owner.account, hold).unwrap();
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        w.ledger.release("test:hold", hold).unwrap();
        let target = center(&w, TO);
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(121.);
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        w.macro_economy.local.get_mut(&target).unwrap().goods.get_mut(GOOD).unwrap().set_price(800.);
        let uk = "organization:gov_british_isles_1900";
        let sea = w
            .transport
            .network()
            .segments()
            .filter(|s| s.mode == TransportMode::Shipping)
            .map(|s| s.id.clone())
            .collect();
        w.transport.set_naval_access([(FROM.into(), vec![uk.into()])].into(), [(uk.into(), sea)].into()).unwrap();
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        w.transport.set_naval_access(BTreeMap::new(), BTreeMap::new()).unwrap();
        assert!(offer(&mut w).is_some());
        w.apply_diplomatic_order(DiplomaticOrder {
            id: "test_embargo".into(),
            issuer: uk.into(),
            counterparty: "organization:gov_german_empire".into(),
            decision: DiplomaticAction::Conclude { treaty: TreatyKind::Embargo, until_day: None },
        })
        .unwrap();
        assert!(offer(&mut w).is_none());
        w.settle_trade_arbitrage().unwrap();
        assert!(w.freight.lots.is_empty());
        assert_eq!(cash(&w, OWNER), cash_before);
        assert_eq!(w.macro_economy.local[&center(&w, FROM)].goods[GOOD].inventory, stock_before);
        assert_eq!(w.ledger.freight_transaction_counts(), (0, 0, 0));
    }
}
