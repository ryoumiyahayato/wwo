//! Redeem an existing supplier claim from its own market's existing cash.
//! The national clearing account and its gold float back the same market debt.
use super::{Ledger, MacroEconomy};
use std::io;

impl MacroEconomy {
    pub(super) fn redeem_producer_receipts(&mut self, ledger: &mut Ledger, minute: i64) -> io::Result<()> {
        for (id, node) in &mut self.local {
            let market = self.markets.get_mut(&node.unit).expect("registered producer market");
            // market_cash is available cash: active ledger reservations remain protected.
            // Claims are not cash, and a missing float never authorizes a new grant.
            let payable = node.receipts_due.min(market.trade_budget(ledger));
            if payable == 0 { continue; }
            let mut paid = 0;
            market.pay_order(ledger, payable, &format!("producer-clearing:{id}:{minute}"), minute,
                |ledger, market| {
                    paid = ledger.redeem_producer_receipts(market, id, payable, minute)?;
                    Ok(())
                })?;
            // pay_order funded exactly this available-cash shortfall before redemption.
            debug_assert_eq!(paid, payable);
            node.receipts_due -= paid;
            node.producer_cash += paid as f64;
            node.sales += paid as f64;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
    use std::sync::Arc;

    const UNIT: &str = "united_states_1900";

    struct NativeBooks {
        economy: MacroEconomy,
        ledger: Ledger,
        buyer: String,
        market: String,
        center: String,
        treasury: String,
    }

    fn native_books() -> NativeBooks {
        let world = WorldBootstrap::load().unwrap().create(UNIT).unwrap();
        let snapshot = world.snapshot();
        // Copy the actual formal opening books, not synthetic balances or claims.
        let mut economy = MacroEconomy::restore(Arc::clone(&world.macro_economy().inputs),
            world.population().totals(), &snapshot["markets"], world.clock()).unwrap();
        economy.local = world.macro_economy().local.clone();
        let mut ledger = Ledger::restore(&snapshot["ledger"], true).unwrap();
        let market = economy.markets[UNIT].id.clone();
        let center = economy.local.iter().find(|(_, node)| node.unit == UNIT
            && node.goods["wheat"].inventory >= 1.).map(|(id, _)| id.clone()).unwrap();
        let buyer = world.player.clone();
        let price = economy.local[&center].goods["wheat"].price_centimes;
        assert!(ledger.default_account(&buyer).unwrap().available >= price);
        assert_eq!(ledger.market_cash(&market), 0);
        assert!(economy.local.values().all(|node| node.receipts_due == 0));
        assert!(world.organization("organization:gov_united_states_1900").is_some());
        let treasury = ledger.treasury_account("organization:gov_united_states_1900").unwrap();
        NativeBooks { economy, ledger, buyer, market, center, treasury }
    }

    fn paid_stock_sale(books: &mut NativeBooks, minute: i64) -> i64 {
        let price = books.economy.local[&books.center].goods["wheat"].price_centimes;
        let before = books.economy.local[&books.center].goods["wheat"].inventory;
        let quote = books.economy.retail_quote(UNIT, &books.center, "wheat", 1_000, price).unwrap();
        let ledger = &mut books.ledger;
        let buyer = &books.buyer;
        let market = &books.market;
        let (paid, ()) = books.economy.sell_existing_stock(UNIT, &books.market, quote, price,
            |amount| ledger.buy_from_market(buyer, market, "producer-clearing-sale", amount, minute)).unwrap();
        assert_eq!(books.economy.local[&books.center].goods["wheat"].inventory, before - 1.);
        assert_eq!(books.economy.local[&books.center].receipts_due, paid);
        assert!(books.ledger.has_purchase(&books.buyer, "producer-clearing-sale"));
        paid
    }

    struct Cash {
        formal_spendable: i128,
        background: Vec<f64>,
    }

    fn cash(books: &NativeBooks) -> Cash {
        let (total, budget) = books.ledger.cash_conservation();
        assert_eq!(total, budget);
        // SOURCE backs the statistical conversion; it is not a second spendable purse.
        // receipts_due is an unpaid claim, and is intentionally not added here.
        let source = books.ledger.default_account("scenario:livelihood_r1").unwrap().cash;
        let background = books.economy.local.values()
            .flat_map(|node| [node.producer_cash, node.household_cash])
            .chain(books.economy.markets.values().map(|market| market.gold_reserve_units))
            .collect();
        Cash { formal_spendable: total - i128::from(source), background }
    }

    fn assert_conserved(before: &Cash, books: &NativeBooks) {
        let after = cash(books);
        assert_eq!(before.background.len(), after.background.len());
        // Sum changes to avoid cancellation against the much larger global opening.
        let background_change: f64 = after.background.iter().zip(&before.background)
            .map(|(after, before)| after - before).sum();
        let change = (after.formal_spendable - before.formal_spendable) as f64 + background_change;
        assert!(change.abs() < 1e-7, "consolidated spendable cash changed by {change}");
    }

    #[test]
    fn paid_producer_claim_uses_same_country_float_after_clearing_cash_was_spent() {
        let mut books = native_books();
        let paid = paid_stock_sale(&mut books, 0);
        let gold = books.economy.markets[UNIT].gold_reserve_units;
        assert!(gold >= paid as f64);
        // A later native levy spends the clearing cash, leaving the seller's real claim.
        books.economy.remit_levy(UNIT, &mut books.ledger, &books.treasury, 0, paid).unwrap();
        assert_eq!(books.ledger.market_cash(&books.market), 0);
        assert_eq!(books.economy.local[&books.center].receipts_due, paid);
        let producer = books.economy.local[&books.center].producer_cash;
        let stock = books.economy.local[&books.center].goods["wheat"].inventory;
        let others: Vec<_> = books.economy.markets.iter().filter(|(unit, _)| unit.as_str() != UNIT)
            .map(|(unit, market)| (unit.clone(), market.gold_reserve_units)).collect();
        let before = cash(&books);
        books.economy.redeem_producer_receipts(&mut books.ledger, MINUTES_PER_DAY).unwrap();
        assert_eq!(books.economy.local[&books.center].receipts_due, 0);
        assert_eq!(books.economy.local[&books.center].producer_cash, producer + paid as f64);
        assert_eq!(books.economy.markets[UNIT].gold_reserve_units, gold - paid as f64);
        assert_eq!(books.economy.local[&books.center].goods["wheat"].inventory, stock);
        assert!(others.iter().all(|(unit, gold)| books.economy.markets[unit].gold_reserve_units == *gold));
        assert_conserved(&before, &books);
        let restored = Ledger::restore(&books.ledger.snapshot(), true).unwrap();
        assert_eq!(restored.cash_conservation(), books.ledger.cash_conservation());
        assert!(restored.has_purchase(&books.buyer, "producer-clearing-sale"));
    }

    #[test]
    fn producer_redemption_preserves_reservations_and_unfunded_claims() {
        for keep_fraction in [0, 2] {
            let mut books = native_books();
            let price = books.economy.local[&books.center].goods["wheat"].price_centimes;
            let available_float = if keep_fraction == 0 { 0 } else { price / keep_fraction };
            let drain = books.economy.markets[UNIT].trade_budget(&books.ledger) - available_float;
            assert!(drain > 0);
            // Drain existing float through a real payment; never edit cash or add a claim.
            books.economy.remit_levy(UNIT, &mut books.ledger, &books.treasury, 0, drain).unwrap();
            let paid = paid_stock_sale(&mut books, MINUTES_PER_DAY);
            let reserved = paid / 3;
            assert!(reserved > 0);
            books.ledger.reserve("producer-clearing-reserved", &format!("account:market_receipts:{}", books.market), reserved).unwrap();
            books.economy.remit_levy(UNIT, &mut books.ledger, &books.treasury, 1, paid - reserved).unwrap();
            let balance = books.ledger.default_account(&books.market).unwrap();
            assert_eq!((balance.cash, balance.reserved, balance.available), (reserved, reserved, 0));
            let producer = books.economy.local[&books.center].producer_cash;
            let before = cash(&books);
            let before_ledger = books.ledger.snapshot();
            books.economy.redeem_producer_receipts(&mut books.ledger, 2 * MINUTES_PER_DAY).unwrap();
            assert_eq!(books.economy.local[&books.center].receipts_due, paid - available_float);
            assert_eq!(books.economy.local[&books.center].producer_cash, producer + available_float as f64);
            let balance = books.ledger.default_account(&books.market).unwrap();
            assert_eq!((balance.cash, balance.reserved, balance.available), (reserved, reserved, 0));
            assert!(books.economy.markets[UNIT].gold_reserve_units < 1.);
            if available_float == 0 {
                assert_eq!(books.ledger.snapshot(), before_ledger);
            }
            assert_conserved(&before, &books);
            // Having reserved cash cannot make an otherwise unfunded purchase succeed.
            let before_ledger = books.ledger.snapshot();
            assert!(books.economy.markets.get_mut(UNIT).unwrap().pay_order(&mut books.ledger, 1,
                "unfunded-after-clearing", 2 * MINUTES_PER_DAY,
                |_, _| panic!("an unfunded payment must not execute")).is_err());
            assert_eq!(books.ledger.snapshot(), before_ledger);
        }
    }
}

