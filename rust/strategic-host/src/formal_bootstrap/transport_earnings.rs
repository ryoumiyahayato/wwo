//! Pay the aggregate carrier's earned service at the actual departure market.
//! A paid route is an advance for all its legs. Only physically completed legs
//! earn income; every uncompleted leg remains available for its native refund.
//! This module does not infer ownership for the unrelated named freight firms.
use super::InitialWorld;
use crate::formal_save::invalid;
use std::io;

impl InitialWorld {
    /// The operating place already carries the source map's administrative and
    /// population bindings, including registered port-transfer aliases. Use that
    /// existing catchment; a missing or empty economic population is not grounds
    /// for distributing the fare to a convenient country or company.
    fn transport_service_center(&self, departure: &str) -> Option<String> {
        let unit = self.transport.network().unit_at(departure)?;
        if !self.macro_economy.markets().contains_key(unit) { return None; }
        let center = self.stock_center(unit, departure);
        let book = self.administrative_market_book()?;
        let node = book.nodes.get(&center)?;
        (node.unit == unit && node.population.residents > 0 && node.population.background > 0
            && self.macro_economy.local.get(&center).is_some_and(|local| local.unit == unit))
            .then_some(center)
    }

    /// Call before macro freight settlement removes an arrived reservation and
    /// before a held consignment is rebooked under its new reservation ID.
    /// The dirty set contains only reservations with newly completed legs.
    /// Native restore rebuilds it once from saved progress; ledger IDs prevent
    /// another payment for any leg already settled before the save.
    pub(super) fn settle_earned_transport_services(&mut self, minute: i64) -> io::Result<()> {
        let dirty: Vec<_> = self.transport.trade_income_reservations().collect();
        if !dirty.is_empty() && self.administrative_market_book.is_none() {
            // Migration/recruitment can invalidate the derived book at midnight.
            // Rebuild once for this event, before deciding a real place is unmapped.
            self.refresh_administrative_markets();
        }
        for reservation in dirty {
            let Some(plan) = self.transport.plan(reservation) else {
                self.transport.clear_trade_income(reservation);
                continue;
            };
            let paid_fare = plan.fare_centimes();
            if paid_fare == 0 {
                // A genuinely free transfer earns no cash and needs no zero-
                // amount ledger receipt. Positive fares still require payment.
                self.transport.clear_trade_income(reservation);
                continue;
            }
            if !self.ledger.paid_trade_fare(reservation, paid_fare) {
                return Err(invalid("completed trade service has no matching paid carriage"));
            }
            let mut payments = Vec::new();
            for leg in self.transport.completed_trade_legs(reservation) {
                if leg.completed_minute > minute {
                    return Err(invalid("transport income cannot precede physical leg completion"));
                }
                if leg.fare_centimes == 0 { continue; }
                // Keep the actual reservation, leg and departure station in the
                // journal ID. Its reference is the receiving economic cashbook.
                let reference = format!("earned-carriage:{reservation}:{}:{}", leg.index, leg.from);
                if self.ledger.earned_transport_service(&reference, leg.fare_centimes)?.is_some() {
                    continue;
                }
                let Some(center) = self.transport_service_center(leg.from) else {
                    // Retain cash in the carrier. The ledger identity
                    // trade receipts - refunds - future service - paid income
                    // exposes this earned but unallocated balance without
                    // retaining finished plans or an unbounded event history.
                    continue;
                };
                payments.push((center, leg.fare_centimes, reference));
            }
            for (center, amount, reference) in payments {
                self.macro_economy.credit_earned_transport_income(
                    &mut self.ledger, &center, amount, &reference, minute)?;
            }
            self.transport.clear_trade_income(reservation);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_bootstrap::WorldBootstrap,
        formal_clock::MINUTES_PER_DAY,
        formal_ledger::TRANSPORT_ACCOUNT,
        transport::{operations::Traffic, ModeSet},
    };
    use std::collections::BTreeMap;

    fn cash(world: &InitialWorld) -> (i128, Vec<f64>) {
        let (total, budget) = world.ledger.cash_conservation();
        assert_eq!(total, budget);
        let source = world.ledger.default_account("scenario:livelihood_r1").unwrap().cash;
        let pools = world.macro_economy.local.values().flat_map(|node|
            [node.producer_cash, node.household_cash, node.transport_income_pending as f64])
            .chain(world.macro_economy.markets().values().map(|market| market.gold_reserve_units))
            .collect();
        (total - i128::from(source), pools)
    }

    fn assert_cash(before: &(i128, Vec<f64>), world: &InitialWorld) {
        let after = cash(world);
        assert_eq!(before.1.len(), after.1.len());
        let delta = (after.0 - before.0) as f64
            + after.1.iter().zip(&before.1).map(|(a,b)| a-b).sum::<f64>();
        assert!(delta.abs() < 1e-7, "earned service changed closed cash by {delta}");
    }

    #[test]
    fn paid_completed_leg_preserves_future_refund_and_native_rebooking() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let origin = world.market_unit_at("place:paris").unwrap().to_owned();
        let buyer = world.market_unit_at("place:london").unwrap().to_owned();
        let source = world.stock_center(&origin, "place:paris");
        let target = world.stock_center(&buyer, "place:london");
        // Source-only checkouts can retain a domestic catchment. Use exactly
        // the same registered station rule as bulk matching and native restore,
        // rather than assigning a city endpoint to aggregate-owned stock.
        let from = source.strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node(&origin)).unwrap().to_owned();
        let to = target.strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node(&buyer)).unwrap().to_owned();
        let quantity = 1.;
        let good = "wheat";
        let inventory = world.macro_economy.local[&source].goods[good].inventory;
        assert!(inventory >= quantity, "the native Paris source {source} owns only {inventory} wheat");
        let (_, value) = world.macro_economy.credit_spot_quote(&origin, &source, good, 1_000).unwrap();
        let load = world.macro_economy.freight_mass(good).unwrap().slots(quantity).unwrap();
        let plan = world.transport.quote_service(&from, &to, ModeSet::ALL, load, 0, Traffic::Trade).unwrap();
        assert!(plan.route().legs.len() > 1);
        let service_center = world.transport_service_center(&plan.route().legs[0].from)
            .expect("the actual first departure has a populated native catchment");
        let pending = world.macro_economy.local[&service_center].transport_income_pending;
        let first_arrival = plan.first_departure_minute() + i64::from(plan.route().legs[0].profile.travel_minutes);
        assert!((1..MINUTES_PER_DAY).contains(&first_arrival));
        let fare = plan.fare_centimes();
        let before = cash(&world);
        let seller_cash = world.macro_economy.local[&source].producer_cash;
        let seller_due = world.macro_economy.local[&source].receipts_due;
        let seller_market = world.macro_economy.markets()[&origin].id.clone();
        let seller_available = world.ledger.market_cash(&seller_market);
        world.macro_economy.book_trade(&origin, &buyer, good, quantity, value, plan,
            Some([from, to]), Some([source.clone(), target.clone()]),
            &mut world.transport, &mut world.ledger, 0).unwrap();
        assert_eq!(world.macro_economy.local[&source].producer_cash, seller_cash + value as f64,
            "the actual goods payment must reach its source producers before later freight orders");
        assert_eq!(world.macro_economy.local[&source].receipts_due, seller_due,
            "a newly paid export must not become another unpaid producer claim");
        assert_eq!(world.ledger.market_cash(&seller_market), seller_available,
            "this sale's settled goods value must not remain available as national freight cash");
        let shipment = world.macro_economy.shipments().last().unwrap().id.clone();
        let reservation = world.macro_economy.shipments().last().unwrap().carriage.as_ref().unwrap().reservation;
        assert_eq!(world.macro_economy.local[&source].goods[good].inventory, inventory - quantity);
        assert_eq!(world.macro_economy.local[&service_center].transport_income_pending, pending);
        world.settle_earned_transport_services(0).unwrap();
        assert_eq!(world.macro_economy.local[&service_center].transport_income_pending, pending,
            "a paid but unfinished leg must not release its fare");

        assert!(world.transport.moving(reservation),
            "this fixture cancels a physically boarded lot at its next stop");
        world.transport.stop(reservation).unwrap();
        // Exercise the real world hook, including its normal refund and clock.
        world.advance_migrated_domains(first_arrival, &BTreeMap::new()).unwrap();
        assert!(world.transport.held(reservation).is_some());
        let completed: Vec<_> = world.transport.completed_trade_legs(reservation)
            .map(|leg| (leg.index, leg.from.to_owned(), leg.fare_centimes)).collect();
        assert_eq!(completed.len(), 1);
        let earned = completed[0].2;
        let reference = format!("earned-carriage:{reservation}:0:{}", completed[0].1);
        assert!(earned > 0 && earned < fare);
        assert_eq!(world.macro_economy.local[&service_center].transport_income_pending, pending + earned);
        assert!(world.ledger.has_earned_transport_service(&service_center, earned, &reference));
        let refund = world.transport.unused_fare(reservation).unwrap();
        assert_eq!(earned + refund, fare);
        let payer = format!("account:market_receipts:{}", world.macro_economy.markets()[&buyer].id);
        assert!(world.ledger.has_payment(&format!("held-refund:{reservation}"), TRANSPORT_ACCOUNT,
            &payer, refund, "cargo_refund", &shipment));
        assert_cash(&before, &world);

        let saved = world.snapshot();
        let mut restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        let receipts = restored.ledger.snapshot();
        let after_pending = restored.macro_economy.local[&service_center].transport_income_pending;
        restored.settle_earned_transport_services(first_arrival).unwrap();
        restored.settle_earned_transport_services(first_arrival).unwrap();
        assert_eq!(restored.ledger.snapshot(), receipts);
        assert_eq!(restored.macro_economy.local[&service_center].transport_income_pending, after_pending,
            "native progress reconstruction cannot pay the same completed leg again");

        let producer = restored.macro_economy.local[&target].producer_cash;
        let original_stock = restored.macro_economy.local[&source].goods[good].inventory;
        let policy = restored.trade_policy();
        restored.macro_economy.retry_held(&mut restored.transport, &mut restored.ledger,
            first_arrival, &policy).unwrap();
        let retried = restored.macro_economy.shipments().iter().find(|row| row.id == shipment)
            .unwrap().carriage.as_ref().unwrap().reservation;
        assert_ne!(retried, reservation);
        assert!(restored.transport.plan(reservation).is_none());
        assert_eq!(restored.macro_economy.local[&target].producer_cash, producer);
        assert_eq!(restored.macro_economy.local[&source].goods[good].inventory, original_stock,
            "rebooking must neither repurchase nor redispatch the goods");
        restored.settle_earned_transport_services(first_arrival).unwrap();
        assert_eq!(restored.macro_economy.local[&service_center].transport_income_pending, after_pending,
            "new reservation ID starts with no completed service");
        assert_cash(&before, &restored);
        bootstrap.restore_native(serde_json::from_value(restored.snapshot()).unwrap()).unwrap();
    }

    #[test]
    fn an_unpaid_positive_fare_cannot_become_local_service_income() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let plan = world.transport.quote_service("place:paris", "place:rouen",
            ModeSet::ALL, 1, 0, Traffic::Trade).unwrap();
        assert!(plan.fare_centimes() > 0);
        let arrival = plan.arrival_minute();
        world.transport.reserve_trade(plan).unwrap();
        world.transport.advance(arrival);
        let ledger = world.ledger.snapshot();
        let before = cash(&world);
        assert!(world.settle_earned_transport_services(arrival).is_err());
        assert_eq!(world.ledger.snapshot(), ledger);
        assert_cash(&before, &world);
    }
}
