//! Fixed-point financial boundary to the existing statistical spot inventory.
//! Keep a precise spot rate until the actual invoice is rounded to centimes.
use super::MacroEconomy;
use crate::{
    formal_bootstrap::{ai::REVIEW_DAYS, finance::private_credit::LoanPurpose},
    formal_enterprise::IndustrialPlant, formal_ledger::MAX_AMOUNT, formal_save::invalid,
};
use std::io;

impl MacroEconomy {
    /// Dry-run the same single direct-delivery lot allowed in a shift. No
    /// warehouse credit: the real shift must still source it and pay for it.
    pub(crate) fn can_supply_workshop(&self, center: &str, plant: &IndustrialPlant,
        mut resources: super::resources::ResourceDay, bays: u32, construction: &[(&str, i64)]) -> bool {
        let node = &self.local[center];
        let mut hours = (8 * plant.workers_per_batch * i64::from(bays)) as f64;
        let mut draw: f64 = plant.outputs.iter().map(|(id, n)|
            node.goods[id].unit_price() * *n as f64 * f64::from(bays) / 1000.).sum();
        let available = resources.available_labor_hours();
        for (good, n) in &plant.inputs {
            let reserved = construction.iter().find(|(id, _)| *id == good).map_or(0, |(_, n)| *n);
            let missing = n * i64::from(bays) + reserved - (node.goods[good].inventory * 1000.).floor() as i64;
            if missing <= 0 { continue; }
            // Manufacturing inputs must be on the shelf. Only the registered
            // primary catchment can bridge a raw input shortage, for one bay.
            if bays != 1 { return false; }
            let Some((index, labor)) = self.inputs.primary_labor(
                &self.inputs.countries[&node.unit], Default::default(), good) else { return false };
            let units = missing as f64 / 1000.;
            if resources.extract(index, units, labor, None) < units { return false; }
            hours += labor * units;
            draw += 0.72 * units * node.goods[good].unit_price();
        }
        hours <= available && draw.ceil() <= node.producer_cash
    }

    /// Quote a first facility against the most recent paid shift. Leave the
    /// plant's normal four-week input and payroll budget liquid. Only a gap
    /// after that contribution can be financed.
    pub(crate) fn first_credit_purchase(
        &self, plant: &IndustrialPlant, center: &str, completed: i64, shift: i64,
        wage_bp: u16, cash: i64, limit: i64,
    ) -> Option<(LoanPurpose, String, i64, i64)> {
        let local = self.local.get(center)?;
        let mut cost = self.industrial_wage_bill(plant, center, plant.workers_per_batch, wage_bp);
        let mut revenue = 0.;
        let mut excess_demand = false;
        for (good, qty) in &plant.outputs {
            revenue += local.goods.get(good)?.unit_price() * *qty as f64 / 1000.;
            excess_demand |= self.commissioning_shortfall(center, good) * 1000. >= *qty as f64;
        }
        let mut can_expand = shift == plant.daily_capacity && plant.daily_capacity < 1000
            && excess_demand && !plant.inputs.is_empty();
        for (good, qty) in &plant.inputs {
            cost += self.industrial_input_price(center, good) * *qty as f64 / 1000.;
            let stock = plant.remaining_material_milli(good, completed)
                .saturating_add((local.goods.get(good)?.inventory * 1000.).floor() as i64);
            can_expand &= stock >= *qty * (shift + 1);
        }
        if revenue <= cost { return None; }
        let reserve = (cost * shift as f64 * REVIEW_DAYS as f64).ceil() as i64;
        let contribution = (cash - reserve).max(0);
        if can_expand {
            if let Ok((_, price)) = self.credit_spot_quote(&plant.polity, center, "machinery", 1000) {
                let principal = price - contribution;
                // The extra batch must cover the first weekly installment with headroom.
                if (1..=limit).contains(&principal) && (revenue - cost) * 7. >= principal as f64 * 0.4 {
                    return Some((LoanPurpose::Expansion, "machinery".into(), 1000, principal));
                }
            }
        }
        // Replenish up to one week of actual throughput. Count opening stock
        // before bidding and buy only whole batch requirements available locally.
        plant.inputs.iter().filter_map(|(good, qty)| {
            let stock = plant.remaining_material_milli(good, completed);
            let price = local.goods.get(good)?.price_ticks();
            let affordable = i128::from(limit + contribution) * 1000 * i128::from(crate::formal_macro::PRICE_SCALE)
                / i128::from(price);
            let available = (local.goods[good].inventory * 1000.).floor() as i64;
            let milli = (shift * 7 * qty - stock).min(available)
                .min(affordable.min(1_000_000_000) as i64) / qty * qty;
            if milli <= 0 { return None; }
            let (_, invoice) = self.credit_spot_quote(&plant.polity, center, good, milli).ok()?;
            let principal = invoice - contribution;
            (1..=limit).contains(&principal).then_some((principal, good.clone(), milli))
        }).max().map(|(principal, good, milli)| (LoanPurpose::WorkingCapital, good, milli, principal))
    }

    pub(crate) fn credit_spot_quote(&self, unit: &str, center: &str, good: &str, milli: i64) -> io::Result<(i64, i64)> {
        let node = self.local.get(center).filter(|n| n.unit == unit).ok_or_else(|| invalid("unregistered local credit market"))?;
        let stock = node.goods.get(good).ok_or_else(|| invalid("unregistered commodity"))?;
        if !(1..=1_000_000_000).contains(&milli) || !stock.inventory.is_finite()
            || milli > (stock.inventory.max(0.) * 1000.).floor() as i64 || stock.price_centimes <= 0 {
            return Err(invalid("insufficient local inventory for funded investment"));
        }
        let amount = stock.quote(milli)?;
        Ok((stock.price_centimes, amount))
    }
    pub(crate) fn credit_purchase(&mut self, unit: &str, center: &str, good: &str, milli: i64,
        pay: impl FnOnce(i64) -> io::Result<()>) -> io::Result<(i64, i64)> {
        let (price, amount) = self.credit_spot_quote(unit, center, good, milli)?;
        pay(amount)?;
        self.apply_spot_purchase(unit, center, good, milli, amount);
        Ok((price, amount))
    }

    /// Check the entire order before debiting the payer. Distinct goods make the
    /// withdrawals independent. No fallible operation remains after settlement.
    pub(crate) fn purchase_construction_inputs<const N: usize>(&mut self, unit: &str, center: &str,
        lots: [(&str, i64); N], pay: impl FnOnce([i64; N]) -> io::Result<()>) -> io::Result<()> {
        let mut amounts = [0; N];
        for (i, (good, milli)) in lots.into_iter().enumerate() {
            if lots[..i].iter().any(|(other, _)| *other == good) {
                return Err(invalid("duplicate construction input"));
            }
            amounts[i] = self.construction_input_quote(unit, center, good, milli)?;
        }
        if self.local[center].receipts_due > MAX_AMOUNT - amounts.iter().sum::<i64>() {
            return Err(invalid("construction seller receipts overflow"));
        }
        pay(amounts)?;
        for ((good, milli), amount) in lots.into_iter().zip(amounts) {
            self.apply_spot_purchase(unit, center, good, milli, amount);
        }
        Ok(())
    }

    pub(crate) fn construction_input_quote(&self, unit: &str, center: &str, good: &str, milli: i64) -> io::Result<i64> {
        let missing = || io::Error::new(io::ErrorKind::WouldBlock,
            format!("insufficient construction material: {good} at {center}"));
        let (_, amount) = self.credit_spot_quote(unit, center, good, milli).map_err(|_| missing())?;
        let stock = self.markets[unit].commodities.get(good).ok_or_else(missing)?.inventory;
        if !stock.is_finite() || stock + super::QUANTITY_EPSILON < milli as f64 / 1000. {
            return Err(missing());
        }
        Ok(amount)
    }

    fn apply_spot_purchase(&mut self, unit: &str, center: &str, good: &str, milli: i64, amount: i64) {
        let quantity = milli as f64 / 1000.;
        let local = self.local.get_mut(center).unwrap();
        local.history.fill(&mut self.trade_sequence, self.inputs.indexes[good],
            local.goods[good].unit_price(), quantity);
        local.goods.get_mut(good).unwrap().inventory -= quantity;
        local.record_paid_order(good, quantity);
        Self::update_producer_receipts(&mut self.producer_receipts, local, amount);
        let aggregate = self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap();
        aggregate.inventory = (aggregate.inventory - quantity).max(0.);
        self.stock_revision += 1;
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
        if amount > 0 {
            let units = quantity as f64 / 1000.;
            local.history.fill(&mut self.trade_sequence, self.inputs.indexes[good],
                amount as f64 / units, units);
        }
        local.goods.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.stock_revision += 1;
        Ok((quantity, amount))
    }
}
