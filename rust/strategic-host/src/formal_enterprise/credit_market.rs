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
            || milli > (stock.inventory.max(0.) * 1000.).floor() as i64 || stock.price_centimes <= 0 {
            return Err(invalid("insufficient local inventory for funded investment"));
        }
        let amount = (i128::from(milli) * i128::from(stock.price_centimes) + 999) / 1000;
        let amount = i64::try_from(amount).ok().filter(|n| (1..=MAX_AMOUNT).contains(n)).ok_or_else(|| invalid("investment invoice exceeds bounds"))?;
        Ok((stock.price_centimes, amount))
    }
    pub(crate) fn credit_purchase(&mut self, unit: &str, center: &str, good: &str, milli: i64,
        pay: impl FnOnce(i64) -> io::Result<()>) -> io::Result<(i64, i64)> {
        let (price, amount) = self.credit_spot_quote(unit, center, good, milli)?;
        pay(amount)?;
        let quantity = milli as f64 / 1000.;
        let local = self.local.get_mut(center).unwrap();
        local.goods.get_mut(good).unwrap().inventory -= quantity;
        local.record_paid_order(good, quantity);
        Self::update_producer_receipts(&mut self.producer_receipts, local, amount);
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
        if amount > 0 && !pay(amount)? { return Ok((0, 0)); }
        let local = self.local.get_mut(center).unwrap();
        local.producer_cash -= amount as f64;
        local.goods.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.stock_revision += 1;
        Ok((quantity, amount))
    }
}
