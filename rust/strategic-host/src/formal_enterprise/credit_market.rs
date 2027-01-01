//! Fixed-point financial boundary to the existing statistical spot inventory.
//! Keep a precise spot rate until the actual invoice is rounded to centimes.
use super::{CommodityState, MacroEconomy};
use crate::{
    formal_bootstrap::{ai::REVIEW_DAYS, finance::private_credit::LoanPurpose},
    formal_enterprise::IndustrialPlant, formal_ledger::MAX_AMOUNT, formal_save::invalid,
};
use std::io;

impl MacroEconomy {
    /// Quote a first facility against the most recent paid shift. Leave the
    /// plant's normal four-week input and payroll budget liquid. Only a gap
    /// after that contribution can be financed.
    pub(crate) fn first_credit_purchase(
        &self, plant: &IndustrialPlant, center: &str, shift: i64,
        wage_bp: u16, cash: i64, expansion_limit: i64, working_limit: i64,
    ) -> Option<(LoanPurpose, String, i64, i64)> {
        self.first_credit_purchase_with_outlet(plant, center, shift, wage_bp, cash, expansion_limit, working_limit, None,
            #[cfg(feature = "cycle-observer")] &mut serde_json::Value::default(),
        )
    }

    pub(crate) fn first_credit_purchase_with_outlet(
        &self, plant: &IndustrialPlant, center: &str, shift: i64,
        wage_bp: u16, cash: i64, expansion_limit: i64, working_limit: i64, still_margin: Option<f64>,
        #[cfg(feature = "cycle-observer")] observed: &mut serde_json::Value,
    ) -> Option<(LoanPurpose, String, i64, i64)> {
        macro_rules! unavailable {
            ($reason:literal) => {{
                #[cfg(feature = "cycle-observer")]
                { observed["outcome"] = $reason.into(); }
                return None;
            }};
        }
        let Some(local) = self.local.get(center) else { unavailable!("missing_market") };
        let pay = self.shift_pay(plant, center, plant.workers_per_batch, wage_bp);
        let mut cost = pay.first;
        let mut revenue = 0.;
        let mut excess_demand = false;
        for (good, qty) in &plant.outputs {
            let output = if plant.original_still_batches() > 0 {
                if shift <= 0 { unavailable!("no_shift"); }
                plant.output_lots(good, *qty).total(shift) as f64 / shift as f64
            } else { *qty as f64 };
            let Some(shelf) = local.goods.get(good) else { unavailable!("missing_output") };
            revenue += shelf.unit_price() * output / 1000.;
            excess_demand |= if self.metered_output(plant) { self.plant_commission(plant, center, good, *qty) > shift }
                else { self.commissioning_shortfall(center, good) * 1000. >= plant.output_lots(good, *qty).interval(shift, 1) as f64 };
        }
        let mut can_expand = expansion_limit > 0 && shift == plant.shift_capacity() && plant.daily_capacity < 1000
            && excess_demand && !plant.inputs.is_empty();
        #[cfg(feature = "cycle-observer")]
        {
            observed["expansion_before_stock"] = can_expand.into();
            observed["excess_demand"] = excess_demand.into();
        }
        let retained = self.clichy_cement_offset(plant, center);
        let lots = |good: &str, n: i64| if good == "cement" && retained > 0 { (n - retained).max(0) } else { n };
        let mut extra_input = 0.;
        for (good, qty) in &plant.inputs {
            let price = self.industrial_input_price(center, good) * plant.charge_milli(good, *qty) / 1000.;
            if good == "cement" && retained > 0 { extra_input = price; } else { cost += price; }
            let paid = plant.paid_charges(good);
            let Some(shelf) = local.goods.get(good) else { unavailable!("missing_input") };
            let stock = paid.saturating_add((shelf.inventory * 1000. * plant.charges_per_milli(good) as f64).floor() as i64);
            let required = *qty * lots(good, shift + plant.shifts_per_line());
            can_expand &= stock >= required;
            #[cfg(feature = "cycle-observer")]
            {
                observed["inputs"][good] = serde_json::json!({
                    "batch_charges": qty, "paid_charges": paid,
                    "expansion_required_charges": required, "total_charges": stock
                });
            }
        }
        #[cfg(feature = "cycle-observer")]
        { observed["can_expand"] = can_expand.into(); }
        if still_margin.is_none() && !pay.shared && revenue <= cost { unavailable!("batch_margin"); }
        let added_cost = pay.added.map_or(cost, |(_, wage)| cost - pay.first + wage) + extra_input;
        let daily = if pay.added.is_some() {
            (cost - pay.first) * shift as f64 + pay.total(shift) + extra_input * lots("cement", shift) as f64
        } else { cost * shift as f64 };
        // Match the output of the last run with the crews of that same run.
        if still_margin.is_some() && revenue * shift as f64 <= daily { unavailable!("still_margin"); }
        let metered = self.inputs.separate_power_circuits && self.metered_output(plant);
        if (pay.shared || metered) && revenue * self.power_sale_batches(plant, center).min(shift as f64) <= daily {
            unavailable!("power_margin");
        }
        let added_revenue = if plant.original_still_batches() > 0 {
            let mut sale = 0.;
            let Some(method) = plant.method.as_ref() else { unavailable!("missing_method") };
            for (id, &qty) in &method.outputs_milli {
                let units = plant.output_lots(id, i64::from(qty)).interval(shift, 1);
                let Some(shelf) = local.goods.get(id) else { unavailable!("missing_added_output") };
                sale += shelf.unit_price() * units as f64 / 1000.;
            }
            sale
        } else if metered {
            revenue * (self.power_sale_batches(plant, center) - shift as f64).clamp(0., 1.)
        } else { revenue };
        let reserve = (daily * REVIEW_DAYS as f64).ceil() as i64;
        let contribution = (cash - reserve).max(0);
        #[cfg(feature = "cycle-observer")]
        {
            observed["reserve"] = reserve.into();
            observed["contribution"] = contribution.into();
            observed["ask_scale"] = crate::formal_macro::PRICE_SCALE.into();
        }
        if can_expand {
            let spot = self.credit_spot_quote(&plant.polity, center, "machinery", 1000);
            #[cfg(feature = "cycle-observer")]
            if let Err(error) = &spot { observed["machine_quote_error"] = error.to_string().into(); }
            if let Ok((_, price)) = spot {
                let principal = price - contribution;
                // The extra batch must cover the first weekly installment with headroom.
                let margin = added_revenue - added_cost;
                let margin = still_margin.map_or(margin, |backed| {
                    if backed.is_finite() { margin.min(backed) } else { 0. }
                });
                #[cfg(feature = "cycle-observer")]
                {
                    observed["machine"] = serde_json::json!({
                        "invoice": price, "net": principal, "margin": margin
                    });
                }
                if (1..=expansion_limit).contains(&principal) && margin * 7. >= principal as f64 * 0.4 {
                    #[cfg(feature = "cycle-observer")]
                    { observed["outcome"] = "expansion".into(); }
                    return Some((LoanPurpose::Expansion, "machinery".into(), 1000, principal));
                }
                #[cfg(feature = "cycle-observer")]
                {
                    observed["machine"]["outcome"] = (if principal <= 0 { "covered_by_contribution" }
                        else if principal > expansion_limit { "over_limit" } else { "margin" }).into();
                }
            }
        }
        // Replenish up to one week of actual throughput. Count opening stock
        // before bidding and buy only whole batch requirements available locally.
        if working_limit <= 0 { unavailable!("no_working_limit"); }
        plant.inputs.iter().filter_map(|(good, qty)| {
            let stock = plant.paid_charges(good);
            // Size the lot at the executable ask used by credit_spot_quote.
            // A binding legal ceiling changes the invoice, not the public index.
            let price = local.goods.get(good)?.ask_ticks();
            let affordable = (i128::from(working_limit) + i128::from(contribution)) * 1000 * i128::from(crate::formal_macro::PRICE_SCALE)
                / i128::from(price);
            let available = (local.goods[good].inventory * 1000.).floor() as i64;
            let runs = lots(good, shift);
            let required = runs * 7 * qty;
            let scale = plant.charges_per_milli(good);
            let needed = (required - stock) / scale;
            let milli = needed.min(available)
                .min(affordable.min(1_000_000_000) as i64) / qty * qty;
            #[cfg(feature = "cycle-observer")]
            let input = &mut observed["inputs"][good];
            #[cfg(feature = "cycle-observer")]
            {
                input["lot"] = serde_json::json!({
                    "runs": runs, "weekly_charges": required, "charges_per_milli": scale,
                    "needed_milli": needed, "available_milli": available, "whole_lots": available / qty,
                    "ask_ticks": price, "affordable_milli": affordable.to_string(), "milli": milli
                });
                // Multiple bounds may bind. Do not assign a single cause or infer an invoice.
                if milli <= 0 {
                    input["outcome"] = "no_whole_lot".into();
                    input["bounds"] = serde_json::json!({
                        "paid_covers_week": stock >= required, "need_below_lot": needed < *qty,
                        "stock_below_lot": available < *qty, "budget_below_lot": affordable < i128::from(*qty),
                        "cap_below_lot": *qty > 1_000_000_000
                    });
                }
            }
            if milli <= 0 { return None; }
            let spot = self.credit_spot_quote(&plant.polity, center, good, milli);
            #[cfg(feature = "cycle-observer")]
            if let Err(error) = &spot {
                input["outcome"] = "quote_error".into();
                input["error"] = error.to_string().into();
            }
            let (_, invoice) = spot.ok()?;
            let principal = invoice - contribution;
            #[cfg(feature = "cycle-observer")]
            {
                input["invoice"] = invoice.into();
                input["net"] = principal.into();
                input["outcome"] = (if principal <= 0 { "covered_by_contribution" }
                    else if principal > working_limit { "over_limit" } else { "eligible" }).into();
            }
            (1..=working_limit).contains(&principal).then_some((principal, good.clone(), milli))
        }).max().map(|(principal, good, milli)| (LoanPurpose::WorkingCapital, good, milli, principal))
    }

    fn credit_stock(&self, unit: &str, center: &str, good: &str) -> io::Result<&CommodityState> {
        let node = self.local.get(center).filter(|n| n.unit == unit).ok_or_else(|| invalid("unregistered local credit market"))?;
        node.goods.get(good).ok_or_else(|| invalid("unregistered commodity"))
    }

    fn credit_stock_limit(stock: &CommodityState) -> i64 {
        if !stock.inventory.is_finite() || stock.price_centimes <= 0 { return 0; }
        ((stock.inventory.max(0.) * 1000.).floor() as i64).min(1_000_000_000)
    }

    fn credit_stock_quote(stock: &CommodityState, milli: i64) -> io::Result<(i64, i64)> {
        if !(1..=Self::credit_stock_limit(stock)).contains(&milli) {
            return Err(invalid("insufficient local inventory for funded investment"));
        }
        let amount = stock.quote(milli)?;
        Ok((stock.ask_cap_centimes.map_or(stock.price_centimes, |cap| cap.min(stock.price_centimes)), amount))
    }
    pub(crate) fn credit_spot_quote(&self, unit: &str, center: &str, good: &str, milli: i64) -> io::Result<(i64, i64)> {
        Self::credit_stock_quote(self.credit_stock(unit, center, good)?, milli)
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
    pub(crate) fn purchase_construction_inputs(&mut self, unit: &str, center: &str,
        lots: &[(&str, i64)], pay: impl FnOnce(&[i64]) -> io::Result<()>) -> io::Result<()> {
        let mut amounts = vec![0; lots.len()];
        for (i, (good, milli)) in lots.iter().copied().enumerate() {
            if lots[..i].iter().any(|(other, _)| *other == good) {
                return Err(invalid("duplicate construction input"));
            }
            amounts[i] = self.construction_input_quote(unit, center, good, milli)?;
        }
        if self.local[center].receipts_due > MAX_AMOUNT - amounts.iter().sum::<i64>() {
            return Err(invalid("construction seller receipts overflow"));
        }
        pay(&amounts)?;
        for ((good, milli), amount) in lots.iter().copied().zip(amounts) {
            self.apply_spot_purchase(unit, center, good, milli, amount);
        }
        Ok(())
    }

    pub(crate) fn construction_input_quote(&self, unit: &str, center: &str, good: &str, milli: i64) -> io::Result<i64> {
        let local = self.credit_stock(unit, center, good).ok();
        self.construction_input_quotes(unit, center, good, local)(milli)
    }

    /// The caller supplies this center's entry for the good in the given unit.
    /// Read aggregate inventory only after the first local invoice succeeds.
    pub(crate) fn construction_input_quotes<'a>(&'a self, unit: &'a str, center: &'a str, good: &'a str,
        local: Option<&'a CommodityState>) -> impl FnMut(i64) -> io::Result<i64> + 'a {
        let limit = local.map_or(0, Self::credit_stock_limit);
        let mut ticks = None;
        let mut aggregate = None;
        move |milli| {
            let missing = || io::Error::new(io::ErrorKind::WouldBlock,
                format!("insufficient construction material: {good} at {center}"));
            if !(1..=limit).contains(&milli) { return Err(missing()); }
            let shelf = local.ok_or_else(missing)?;
            let price = *ticks.get_or_insert_with(|| shelf.ask_ticks());
            let amount = shelf.quote_at(milli, price).map_err(|_| missing())?;
            let stock = (*aggregate.get_or_insert_with(||
                self.markets[unit].commodities.get(good).map(|s| s.inventory))).ok_or_else(missing)?;
            if !stock.is_finite() || stock + super::QUANTITY_EPSILON < milli as f64 / 1000. {
                return Err(missing());
            }
            Ok(amount)
        }
    }

    /// The merchant cargo and the shipowner's bunker may both be coal.
    /// Quote their shared local and aggregate stock before either checkout.
    pub(crate) fn consignment_bunker_quote(&self, unit: &str, port: &str, fuel_good: &str, fuel: i64,
        origin: &str, store: &str, cargo: &str, quantity: i64, invoice: i64) -> Option<i64> {
        let same_pool = unit == origin && cargo == fuel_good;
        let combined = fuel.checked_add(if same_pool {quantity} else {0})?;
        let local = fuel.checked_add(if same_pool && port == store {quantity} else {0})?;
        if self.local.get(port)?.goods.get(fuel_good)?.inventory * 1000. < local as f64
            || self.markets.get(unit)?.commodities.get(fuel_good)?.inventory * 1000. < combined as f64 {
            return None;
        }
        let cost = self.construction_input_quote(unit, port, fuel_good, fuel).ok()?;
        self.local[port].receipts_due.checked_add(cost)?.checked_add(if port == store {invoice} else {0})?
            .le(&MAX_AMOUNT).then_some(cost)
    }

    /// All fallible stock and financial checks have completed in one booking.
    pub(crate) fn withdraw_paid_bunker(&mut self, unit:&str, port:&str, fuel_good:&str, fuel:i64, cost:i64) {
        self.apply_spot_purchase(unit, port, fuel_good, fuel, cost);
    }

    // Both towers have been quoted and paid as one batch. The receiving
    // tower draws from a different market, with one line per commodity.
    pub(crate) fn withdraw_paid_tower_inputs(&mut self,unit:&str,center:&str,lots:&[(&str,i64)],paid:&[i64]){
        for (&(good,milli),&cost) in lots.iter().zip(paid){
            self.apply_spot_purchase(unit,center,good,milli,cost);
        }
    }

    pub(super) fn apply_spot_purchase(&mut self, unit: &str, center: &str, good: &str, milli: i64, amount: i64) {
        let quantity = milli as f64 / 1000.;
        let local = self.local.get_mut(center).unwrap();
        let ticks = local.goods[good].ask_ticks();
        local.history.fill(&mut self.trade_sequence, self.inputs.indexes[good],
            ticks as f64 / super::PRICE_SCALE as f64, quantity);
        #[cfg(test)]
        crate::formal_macro::l1_split_ledger::mutation(Some(center), good,
            crate::formal_macro::l1_split_ledger::Kind::SpotOut, quantity, local.goods[good].inventory);
        local.goods.get_mut(good).unwrap().inventory -= quantity;
        #[cfg(test)]
        super::soak::spot(good, quantity, ticks, amount);
        local.record_paid_order(good, quantity);
        Self::update_producer_receipts(&mut self.producer_receipts, local, amount);
        let aggregate = self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap();
        aggregate.inventory = (aggregate.inventory - quantity).max(0.);
        self.stock_revision += 1;
    }
    pub(crate) fn credit_liquidation_sale(&mut self, unit: &str, center: &str, good: &str, offered_milli: i64,
        ledger: &mut crate::formal_ledger::Ledger,
        pay: impl FnOnce(&mut crate::formal_ledger::Ledger, &mut super::Market, i64, i64)
            -> io::Result<bool>) -> io::Result<(i64, i64)> {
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
        let budget = (node.producer_cash.floor() as i64).min(self.trade_budget(unit, ledger));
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
        let due = Self::producer_receipts_due(&self.producer_receipts, unit);
        if amount > 0 && !pay(ledger, self.markets.get_mut(unit).unwrap(), due, amount)? {
            return Ok((0, 0));
        }
        let local = self.local.get_mut(center).unwrap();
        #[cfg(test)]
        super::soak::resale(good, quantity, amount);
        local.producer_cash -= amount as f64;
        if amount > 0 {
            let units = quantity as f64 / 1000.;
            local.history.fill(&mut self.trade_sequence, self.inputs.indexes[good],
                amount as f64 / units, units);
        }
        #[cfg(test)]
        crate::formal_macro::l1_split_ledger::mutation(Some(center), good,
            crate::formal_macro::l1_split_ledger::Kind::TradeIn, quantity as f64 / 1000.,
            local.goods[good].inventory);
        let received = local.goods.get_mut(good).unwrap();
        received.manufactured_here = false;
        received.inventory += quantity as f64 / 1000.;
        self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
        self.stock_revision += 1;
        Ok((quantity, amount))
    }
}
