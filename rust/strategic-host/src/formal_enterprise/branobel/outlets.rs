//! Refinery investment quotes. No reservation, inventory entry or sale.
use super::InitialWorld;
use crate::{
    formal_enterprise::{IndustrialPlant, branobel::{Output, feed::FeedQuote}},
    formal_macro::{LocalMarket, balakhany::CENTER},
    tech_pm::{DailyAccount, ProductionMethod},
};

struct Outlet {
    price: f64,
    stock: f64,
    target: f64,
    current: f64,
    shift_only: f64,
    recurring: f64,
}

fn on_site(node: &LocalMarket, stock: &IndustrialPlant, good: &str) -> i64 {
    let shelf = node.goods.get(good).map_or(0, |row| (row.inventory.max(0.) * 1000.).floor() as i64);
    shelf.saturating_add(stock.remaining_material_milli(good))
}

pub(in crate::formal_bootstrap) struct Sales {
    oil: Outlet,
    chemicals: Outlet,
    counter: f64,
    backing: i64,
    check_joint: bool,
}

impl InitialWorld {
    // cold_invoice settles one room shift atomically before withdrawing
    // the basket. Custody pays first, then the proprietor pays the balance.
    // Neither the installation nor the separate ship bunker is a room shift.
    fn paid_room_shift(&self, center: &str, seller: &str, day: i64) -> bool {
        use crate::formal_ledger::TRANSPORT_ACCOUNT;
        let minute = day * crate::formal_clock::MINUTES_PER_DAY;
        let order = format!("cold:room:{center}:{minute}");
        let ledger = &self.ledger;
        let Some(ids) = ledger.payment_batch_ids(&order) else { return false };
        let Ok(owner) = ledger.opening_proprietor_account(center) else { return false };
        let Ok(worker) = ledger.opening_class_account(center, 0) else { return false };
        let mut count = 0;
        let mut private = false;
        for (item, to, kind, reference) in [
            ("wage", worker.as_str(), "wage", center),
            ("coal", seller, "goods", "coal"),
            ("industrial_chemicals", seller, "goods", "industrial_chemicals"),
        ] {
            let mut paid = 0_i64;
            for (suffix, payer) in [(":custody", TRANSPORT_ACCOUNT), ("", owner.as_str())] {
                let id = format!("{order}:{item}{suffix}");
                if !ids.iter().any(|v| v.as_str() == Some(id.as_str())) { continue; }
                let Some(amount) = ledger.posted_amount(&id, payer, to, kind, reference)
                    else { return false };
                if amount <= 0 || ledger.disputed(&id) || ledger.payment_minute(&id) != Some(minute)
                    || (private && !suffix.is_empty()) { return false; }
                private |= suffix.is_empty();
                paid = paid.saturating_add(amount);
                count += 1;
            }
            if paid == 0 || (kind == "wage" && paid != 300) { return false; }
        }
        count == ids.len()
    }

    // Call only after the complete paid manifest matches the active and
    // target methods. Installation equipment never enters the shift bill.
    pub(super) fn still_start_gap(&self, plant: &IndustrialPlant, operator: &str, key: &str,
        target: &ProductionMethod, center: &str, paid: Option<&IndustrialPlant>) -> Option<(String, i64)> {
        if !self.economic_opening.industry_still_inputs() || target.id != "oil_refinery.cracking"
            || plant.organization() != operator || !self.field_owner(plant)
            || self.kit_site(key).as_deref() != Some(operator)
            || center != CENTER
        { return None; }
        let node = self.macro_economy.local.get(center)?;
        // Only settled material balances and oil already received at the
        // works. Neither tomorrow's well quote nor the old still's retained
        // fuel is available to start the new unit.
        let mut balances;
        let stock = if let Some(stock) = paid { stock } else {
            balances = plant.shift_stock(self.enterprises.material_stock(&plant.firm()),
                self.private_credit().sites.get(operator));
            self.include_field_stock(&mut balances);
            &balances
        };
        let mut gaps = Vec::new();
        let mut parts = 0;
        for (id, &qty) in &target.inputs_milli {
            let missing = i64::from(qty) - on_site(node, stock, id);
            if missing <= 0 { continue; }
            gaps.push(match id.as_str() {
                "machinery" => {
                    parts = missing;
                    format!("机械 {:.3} 组", missing as f64 / 1000.)
                }
                "coal" => format!("煤 {missing} 千克"),
                "crude_petroleum" => format!("原油 {missing} 千克"),
                _ => continue,
            });
        }
        (!gaps.is_empty()).then(|| (format!("改装套件已到齐，首批开工还缺{}", gaps.join("、")),
            if gaps.len() == 1 { parts } else { 0 }))
    }

    pub(in crate::formal_bootstrap) fn black_town_sales(&self, plant: &IndustrialPlant) -> Option<Sales> {
        let economy = &self.macro_economy;
        if !self.economic_opening.industry_baku_sales() || plant.registered_key() != "branobel"
            || economy.last_settlement_hour() == 0 || self.credit_center(plant).ok()?.as_str() != CENTER {
            return None;
        }
        self.still_sales(plant, CENTER, false)
    }

    pub(in crate::formal_bootstrap) fn still_expansion_sales(&self, plant: &IndustrialPlant,
        center: &str) -> Option<Sales> {
        if plant.unclassified_still_batches <= 0 || plant.recipe != "oil_refinery"
            || self.credit_center(plant).ok()?.as_str() != center
            || self.macro_economy.last_settlement_hour() == 0 { return None; }
        self.still_sales(plant, center, true)
    }

    fn still_sales(&self, plant: &IndustrialPlant, center: &str, added_stills: bool) -> Option<Sales> {
        let economy = &self.macro_economy;
        let node = economy.local.get(center)?;
        let inbound = self.inbound_book();
        let outlet = |good: &str| {
            let (stock, target) = economy.joint_position(center, good);
            let arriving = inbound.all.get(&(center.to_owned(), good.to_owned())).copied().unwrap_or(0.);
            let ordinary = economy.commissioning_shortfall(center, good);
            let cold = good == "industrial_chemicals" && self.economic_opening.industry_cold_draw();
            let mut room_draw = 0.;
            let mut traded = 0.;
            let mut days_traded = 0;
            if good == "industrial_chemicals" && (added_stills || cold) {
                let tape = economy.daily_trades(crate::formal_macro::MarketScope::Local(center), good);
                let seller = crate::formal_ledger::Ledger::market_account_id(&economy.markets()[&node.unit].id);
                let mut shifts = 0;
                for &(day, row) in tape.iter().rev().take(7) {
                    let Some(bar) = row else { continue };
                    if !bar.turnover_centimes().is_some_and(|amount| amount > 0.) { continue; }
                    days_traded += 1;
                    traded += bar.volume;
                    if cold && bar.volume >= 0.002 && self.paid_room_shift(center, &seller, day) {
                        shifts += 1;
                    }
                }
                // Each paid room shift already appears once in the tape and
                // paid orders. It can support turnover, never another order.
                if shifts >= 4 { room_draw = f64::from(shifts) * 0.002 / 7.; }
            }
            if added_stills && good == "industrial_chemicals" {
                // Keep processor draws separate from the paid room tickets.
                // A price, unused stock or a single inquiry earns no turnover.
                let draw = if plant.inputs.contains_key(good) { 0. } else {
                    node.settled_factory_material_milli(good).max(0) as f64 / 1000.
                };
                // Match the four trading days used for sustained sales. Carry
                // the entire shelf, even if an export inquiry is net of stock.
                let physical = node.bulk_inventory(good) + economy.committed_output(center, good) + arriving;
                let repeat = if days_traded >= 4 { (draw + room_draw).min(traded / 7.) } else { 0. };
                let horizon = economy.target_stock_days(good).unwrap_or_default();
                let room = (target.min(repeat * horizon) - physical).max(0.);
                return Outlet { price: node.goods[good].unit_price(), stock: physical, target,
                    current: (ordinary - arriving).max(0.), shift_only: 0., recurring: repeat.min(room) };
            }
            let mut sold = node.funded_household_orders(good)[0]
                + if cold && plant.inputs.contains_key(good) { 0. }
                    else { node.settled_factory_material_milli(good).max(0) as f64 / 1000. };
            if room_draw > 0. {
                sold += room_draw.min((traded / 7. - sold).max(0.));
            }
            // Black Town dispatch already uses this shelf's five checkout
            // receipts. A pantry purchase releases stock once, but only net
            // replacement after private carry supports repeated production.
            let lamps = if added_stills || self.economic_opening.industry_baku_turnover() {
                self.raj_lamps(node, good)
            } else { None };
            let days = economy.target_stock_days(good).unwrap_or_default();
            // Same kerosene replenishment as dispatch. One household purchase
            // supports one replacement, even when it also appears in ordinary.
            let refill = if good == "kerosene" {
                let produced = node.public_flows(good).1;
                let protected = lamps.as_ref().map_or_else(||
                    crate::formal_bootstrap::bulk_trade::available_reserve(good,
                        node.funded_daily_orders(good), produced, days),
                    |oil| oil.reserve(days, produced)).max(node.reserve_shelf(good));
                (sold.min(protected - node.bulk_inventory(good) - arriving)
                    - economy.committed_output(center, good)).max(0.)
            } else { 0. };
            let current = ordinary.max(refill);
            let shift_only = lamps.as_ref().map_or(0., |oil| {
                let committed = economy.committed_output(center, good);
                (oil.timely_refill(&inbound, center, node, plant, days, sold, arriving, committed)
                    - committed).max(0.)
            });
            // A dry shelf may hide demand. Only a sustained local funded
            // gap can substitute for missing sales. Exclude foreign inquiries.
            let sustained = self.enterprises.expansion_gaps.get(center)
                .and_then(|gaps| gaps.get(good)) == Some(&7);
            let repeat = if sustained { sold.max(node.funded_daily_orders(good) - node.paid_order_rate(good)) }
                else { sold };
            // A chemical sale can release space on an oil-led run without
            // becoming a separate commission to fire the still.
            let release = if good == "industrial_chemicals" {
                sold.min((target - stock - arriving).max(0.))
            } else { 0. };
            let recurring = (ordinary - arriving).max(refill).max(release).min(repeat);
            let recurring = lamps.as_ref().map_or(recurring, |oil|
                recurring.min(oil.purchase(days) / days.max(1.)));
            Outlet { price: node.goods[good].unit_price(), stock: stock + arriving, target,
                current, shift_only, recurring }
        };
        Some(Sales { oil: outlet("kerosene"), chemicals: outlet("industrial_chemicals"),
            check_joint: self.economic_opening.industry_baku_joint(),
            counter: node.producer_cash, backing: economy.trade_budget(&plant.polity, &self.ledger) })
    }
}

impl Sales {
    pub(in crate::formal_bootstrap) fn orders(&self, good: &str, hiring_refill: bool) -> f64 {
        if hiring_refill && good == "kerosene" { return self.oil.current.max(self.oil.shift_only); }
        match good { "kerosene" => self.oil.current, "industrial_chemicals" => self.chemicals.current, _ => 0. }
    }

    // The till and racks must fit the whole run. The slowest outlet limits
    // how often the last indivisible lot can run after earlier commitments.
    pub(in crate::formal_bootstrap) fn run(&self, m: &ProductionMethod, original: bool,
        installed: Option<&IndustrialPlant>, n: i64,
        spot: f64, wages: f64) -> Option<(f64, f64)> {
        let mut invoice = 0.;
        let mut rate = 1_f64;
        let mut ordered = false;
        for (id, &q) in &m.outputs_milli {
            let outlet = match id.as_str() {
                "kerosene" => &self.oil,
                "industrial_chemicals" => &self.chemicals,
                _ => return None,
            };
            let lots = installed.map_or_else(|| Output::new(original, id, i64::from(q)),
                |plant| plant.output_lots(id, i64::from(q)));
            let units = lots.total(n) as f64 / 1000.;
            if units <= 0. { continue; }
            ordered |= lots.funded_batches(outlet.current) >= n;
            // The original single-output batches have no joint storage gate.
            let prefix = installed.map_or(i64::from(original), IndustrialPlant::original_still_batches);
            if n > prefix && outlet.stock + units > (2. * outlet.target).max(f64::from(q) / 1000.) {
                return None;
            }
            invoice += units * outlet.price;
            let prior = lots.total(n - 1) as f64 / 1000.;
            if units > prior {
                rate = rate.min(((outlet.recurring - prior) / (units - prior)).clamp(0., 1.));
            }
        }
        // Same two constraints as a cash shift. A mill advance is not revenue.
        let gross = invoice.round();
        let surplus = gross - spot.round() - wages.round();
        (ordered && surplus >= 0. && surplus <= self.backing as f64
            && gross.max(surplus + wages) <= self.counter).then_some((invoice, rate))
    }

    pub(super) fn operating_day(&self, m: &ProductionMethod, original: bool, node: &LocalMarket,
        stock: &IndustrialPlant, active: bool, quote: Option<FeedQuote>, payroll_milli: i128,
        catalogue_payroll: i128, requested_parts: i64) -> DailyAccount {
        let batches = i64::from(m.batches_per_day);
        // Only the first run has the original watch. Every subsequent
        // installed line must clear its own full catalogue payroll.
        let extra_wage = catalogue_payroll / i128::from(batches);
        let mut possible = batches;
        let mut materials = 0.;
        for (id, &qty) in &m.inputs_milli {
            let q = i64::from(qty);
            if q <= 0 { continue; }
            let retained = if active && original && id == "coal" && !stock.inputs.contains_key(id) { q } else { 0 };
            // Only the buyer's conditional valuation can price the missing
            // first lot. It pays full input cost below and owns no new stock.
            let request = if id == "machinery" { requested_parts } else { 0 };
            possible = possible.min(on_site(node, stock, id).saturating_add(retained).saturating_add(request) / q);
            materials += node.goods[id].input_price() * q as f64;
        }
        let mut best = DailyAccount::default();
        for n in 1..=possible {
            if self.check_joint {
                if n > 1 && quote.is_some_and(|q| q.starting()) { break; }
                // The first old still makes no chemicals. Every joint lot must
                // clear dispatch's stock discount before quoting its full invoice.
                if !(original && n == 1) && m.outputs_milli.len() > 1 {
                    let wage = extra_wage as f64 / 1000.;
                    let saving = if n == 1 {
                        quote.zip(m.inputs_milli.get("crude_petroleum")).map_or(0., |(q, &kg)|
                            q.saving_milli(i64::from(kg), node.goods["crude_petroleum"].input_price()))
                    } else { 0. };
                    let rows = [("kerosene", &self.oil), ("industrial_chemicals", &self.chemicals)];
                    if m.outputs_milli.len() != rows.len()
                        || rows.iter().any(|(id, _)| !m.outputs_milli.contains_key(*id)) { break; }
                    let room = crate::formal_macro::joint_limit(rows.into_iter().map(|(id, outlet)| {
                        let qty = m.outputs_milli[id];
                        let prior = Output::new(original, id, i64::from(qty)).total(n - 1);
                        (f64::from(qty) / 1000., outlet.price, outlet.stock + prior as f64 / 1000., outlet.target)
                    }), wage + (materials - saving) / 1000.);
                    if room < 1. { break; }
                }
            }
            let wages = if original && stock.black_town_crew {
                payroll_milli - extra_wage * i128::from(batches - n)
            } else { payroll_milli * i128::from(n) / i128::from(batches) };
            let spot = m.inputs_milli.iter().map(|(id, &q)| {
                let retained = if active && original && id == "coal" && !stock.inputs.contains_key(id) {
                    i64::from(q)
                } else { 0 };
                let kg = (i64::from(q) * n - stock.remaining_material_milli(id) - retained).max(0);
                node.goods[id].input_price() * kg as f64 / 1000.
            }).sum();
            let Some((sales, rate)) = self.run(m, original, None, n, spot, wages as f64 / 1000.) else { continue };
            if rate <= 0. { break; }
            let saving = quote.zip(m.inputs_milli.get("crude_petroleum")).map_or(0., |(field, &kg)|
                field.saving_milli(i64::from(kg) * n, node.goods["crude_petroleum"].input_price()));
            // On days without that marginal lot the best smaller run remains
            // available. No overlap of till, material, crew or well savings.
            let mix = |base: i128, full: f64| (base as f64 + rate * (full - base as f64)).round() as i128;
            let account = DailyAccount {
                revenue_milli: mix(best.revenue_milli, sales * 1000.),
                inputs_milli: mix(best.inputs_milli, materials * n as f64 - saving),
                payroll_milli: mix(best.payroll_milli, wages as f64),
            };
            if account.margin_milli() > best.margin_milli() { best = account; }
            if rate < 1. { break; }
        }
        best
    }
}
