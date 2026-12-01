//! Fixed-point financial boundary to the existing statistical spot inventory.
//! Only the legacy inventory representation is converted; prices and invoices stay integral.
use super::MacroEconomy;
use crate::{formal_ledger::MAX_AMOUNT, formal_save::invalid};
use std::io;

impl MacroEconomy {
    pub(crate) fn credit_spot_quote(&self, unit: &str, center: &str, good: &str, milli: i64) -> io::Result<(i64, i64)> {
        let node = self.local.get(center).filter(|n| n.unit == unit).ok_or_else(|| invalid("unregistered local credit market"))?;
        let stock = node.goods.get(good).ok_or_else(|| invalid("unregistered commodity"))?;
        if !(1..=1_000_000_000).contains(&milli) || !stock.inventory.is_finite()
            || milli > super::local::available_milli(stock.inventory) as i64 || stock.price_centimes <= 0 {
            return Err(invalid("insufficient local inventory for funded investment"));
        }
        let amount = (i128::from(milli) * i128::from(stock.price_centimes) + 999) / 1000;
        let amount = i64::try_from(amount).ok().filter(|n| (1..=MAX_AMOUNT).contains(n)).ok_or_else(|| invalid("investment invoice exceeds bounds"))?;
        Ok((stock.price_centimes, amount))
    }
    pub(crate) fn credit_purchase(&mut self, unit: &str, center: &str, good: &str, milli: i64,
        pay: impl FnOnce(i64) -> io::Result<()>) -> io::Result<(i64, i64)> {
        let (price, amount) = self.credit_spot_quote(unit, center, good, milli)?;
        let quantity = milli as f64 / 1000.;
        let node = &self.local[center];
        let claims = node.receipts_due.checked_add(amount).filter(|amount| *amount <= MAX_AMOUNT)
            .ok_or_else(|| invalid("producer investment claim exceeds bounds"))?;
        let mut costs = node.cost_book();
        costs.credit_sale(good, node.goods[good].inventory, quantity)?;
        costs.assets()?;
        pay(amount)?;
        let local = self.local.get_mut(center).unwrap();
        local.goods.get_mut(good).unwrap().inventory -= quantity;
        local.receipts_due = claims;
        local.apply_cost_book(costs)?;
        let aggregate = self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap();
        aggregate.inventory = (aggregate.inventory - quantity).max(0.);
        self.stock_revision += 1;
        Ok((price, amount))
    }
    pub(crate) fn credit_liquidation_sale(&mut self, unit: &str, center: &str, good: &str, offered_milli: i64,
        pay: impl FnOnce(i64) -> io::Result<bool>) -> io::Result<(i64, i64)> {
        let node = self.local.get(center).filter(|n| n.unit == unit).ok_or_else(|| invalid("unknown liquidation market"))?;
        let stock = node.goods.get(good).ok_or_else(|| invalid("unknown liquidation commodity"))?;
        let price = stock.price_centimes;
        let aggregate = self.markets.get(unit).and_then(|market| market.commodities.get(good))
            .ok_or_else(|| invalid("unknown aggregate liquidation commodity"))?;
        if !(1..=MAX_AMOUNT).contains(&price) || !(0..=MAX_AMOUNT).contains(&offered_milli)
            || !node.producer_cash.is_finite() || node.producer_cash < 0.
            || !stock.inventory.is_finite() || !aggregate.inventory.is_finite() {
            return Err(invalid("invalid liquidation quote or local reserve"));
        }
        // This purchaser is the plant's local producer pool. National market
        // receipts belong to existing sellers and cannot fund a second purchase.
        let budget = (node.producer_cash.floor() as i64).min(MAX_AMOUNT);
        // 70% of the local quote. A cash-short market buys only the funded part.
        let dust = offered_milli > 0 && i128::from(offered_milli) * i128::from(price) * 7 < 10_000;
        let quantity = if dust { offered_milli } else {
            i128::from(offered_milli).min(i128::from(budget) * 10_000 / (i128::from(price) * 7)) as i64
        };
        let amount = (i128::from(quantity) * i128::from(price) * 7 / 10_000) as i64;
        if quantity == 0 || amount == 0 && !dust { return Ok((0, 0)); }
        // The final sub-minor-unit lot passes to the market at zero cash value.
        // It still leaves the estate's physical inventory; no zero-value receipt
        // or perpetual liquidation is created for unsellable rounding dust.
        // Paid acquisition cost enters only the good actually received.
        // Validate before the callback; a replay changes neither goods nor cost.
        let mut costs = node.cost_book();
        costs.add_stock(good, amount as f64)?;
        costs.assets()?;
        if amount > 0 && !pay(amount)? { return Ok((0, 0)); }
        let local = self.local.get_mut(center).unwrap();
        local.producer_cash -= amount as f64;
        local.apply_cost_book(costs)?;
        local.goods.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.stock_revision += 1;
        Ok((quantity, amount))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_bootstrap::WorldBootstrap, formal_ledger::Ledger};

    #[test]
    fn credit_spot_quantization_cannot_sell_more_than_the_actual_float_shelf() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let player = world.player.clone();
        let clock = world.clock();
        let mut ledger = Ledger::restore(&world.snapshot()["ledger"], true).unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals());
        economy.local = world.macro_economy().local.clone();
        for (unit, market) in world.macro_economy().markets() {
            economy.markets.get_mut(unit).unwrap().commodities = market.commodities.clone();
        }
        let unit = "country_fra";
        let center = economy.local.iter().find(|(_, node)| node.unit == unit).unwrap().0.clone();
        let good = "coal";
        // This value rounds up to 117 when multiplied by 1000, but converting
        // 117 back to the shelf's unit exceeds the material actually present.
        let original = f64::from_bits((117_f64 / 1000.).to_bits() - 1);
        assert_eq!((original * 1000.).floor() as i64, 117);
        assert!(original < 117_f64 / 1000.);
        economy.set_test_local_inventory(&center, good, original);
        let market = economy.markets[unit].id.clone();
        ledger.ensure_market_seller(&market).unwrap();
        let payer = ledger.default_account(&player).unwrap().account_id.to_owned();
        let seller = format!("account:market_receipts:{market}");
        let ledger_before = ledger.snapshot();
        let market_before = (economy.persistent_fields(clock),
            serde_json::to_value(&economy.local).unwrap(), economy.stock_revision());
        let mut payment_attempted = false;

        assert!(economy.credit_spot_quote(unit, &center, good, 117).is_err());
        assert!(economy.credit_purchase(unit, &center, good, 117, |amount| {
            payment_attempted = true;
            ledger.transfer("rounding:rejected", &payer, &seller, amount, 0, "goods", &center)
        }).is_err());
        assert!(!payment_attempted, "an unowned milli-unit must be rejected before payment");
        assert_eq!(ledger.snapshot(), ledger_before);
        assert_eq!((economy.persistent_fields(clock),
            serde_json::to_value(&economy.local).unwrap(), economy.stock_revision()), market_before);

        let quoted = economy.credit_spot_quote(unit, &center, good, 116).unwrap();
        assert!(ledger.default_account(&player).unwrap().available >= quoted.1,
            "the actual opening buyer can fund the small material invoice");
        let payer_before = ledger.default_account(&player).unwrap().cash;
        let seller_before = ledger.market_cash(&market);
        let aggregate_before = economy.markets[unit].commodities[good].inventory;
        let receipts_before = economy.local[&center].receipts_due;
        let conserved = ledger.cash_conservation();
        let bought = economy.credit_purchase(unit, &center, good, 116, |amount| {
            ledger.transfer("rounding:paid", &payer, &seller, amount, 0, "goods", &center)
        }).unwrap();

        assert_eq!(bought, quoted);
        let remaining = economy.local[&center].goods[good].inventory;
        assert!(remaining > 0.);
        assert!((remaining + 116_f64 / 1000. - original).abs() <= f64::EPSILON);
        assert!((aggregate_before - economy.markets[unit].commodities[good].inventory
            - 116_f64 / 1000.).abs() < 1e-7);
        assert_eq!(economy.local[&center].receipts_due, receipts_before + quoted.1);
        assert_eq!(ledger.default_account(&player).unwrap().cash, payer_before - quoted.1);
        assert_eq!(ledger.market_cash(&market),
            seller_before + quoted.1);
        assert_eq!(ledger.cash_conservation(), conserved);
        assert_eq!(Ledger::restore(&ledger.snapshot(), true).unwrap().snapshot(), ledger.snapshot());
    }
}
