//! Black Town investment quotes. No reservation, inventory entry or sale.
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
    recurring: f64,
}

pub(in crate::formal_bootstrap) struct Sales {
    oil: Outlet,
    chemicals: Outlet,
    counter: f64,
    backing: i64,
    check_joint: bool,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn black_town_sales(&self, plant: &IndustrialPlant) -> Option<Sales> {
        let economy = &self.macro_economy;
        if !self.economic_opening.industry_baku_sales() || plant.registered_key() != "branobel"
            || economy.last_settlement_hour() == 0 || self.credit_center(plant).ok()?.as_str() != CENTER {
            return None;
        }
        let node = economy.local.get(CENTER)?;
        let inbound = self.inbound_book();
        let outlet = |good: &str| {
            let (stock, target) = economy.joint_position(CENTER, good);
            let arriving = inbound.all.get(&(CENTER.to_owned(), good.to_owned())).copied().unwrap_or(0.);
            let sold = node.funded_household_orders(good)[0]
                + node.settled_factory_material_milli(good).max(0) as f64 / 1000.;
            let ordinary = economy.commissioning_shortfall(CENTER, good);
            // Same kerosene replenishment as dispatch. One household purchase
            // supports one replacement, even when it also appears in ordinary.
            let refill = if good == "kerosene" {
                let protected = crate::formal_bootstrap::bulk_trade::available_reserve(good,
                    node.funded_daily_orders(good), node.public_flows(good).1,
                    economy.target_stock_days(good).unwrap_or_default()).max(node.reserve_shelf(good));
                (sold.min(protected - node.bulk_inventory(good) - arriving)
                    - economy.committed_output(CENTER, good)).max(0.)
            } else { 0. };
            let current = ordinary.max(refill);
            // A dry shelf may hide demand. Only a sustained local funded
            // gap can substitute for missing sales. Exclude foreign inquiries.
            let sustained = self.enterprises.expansion_gaps.get(CENTER)
                .and_then(|gaps| gaps.get(good)) == Some(&7);
            let repeat = if sustained { sold.max(node.funded_daily_orders(good) - node.paid_order_rate(good)) }
                else { sold };
            // A chemical sale can release space on an oil-led run without
            // becoming a separate commission to fire the still.
            let release = if good == "industrial_chemicals" {
                sold.min((target - stock - arriving).max(0.))
            } else { 0. };
            let recurring = (ordinary - arriving).max(refill).max(release).min(repeat);
            Outlet { price: node.goods[good].unit_price(), stock: stock + arriving, target,
                current, recurring }
        };
        Some(Sales { oil: outlet("kerosene"), chemicals: outlet("industrial_chemicals"),
            check_joint: self.economic_opening.industry_baku_joint(),
            counter: node.producer_cash, backing: economy.trade_budget(&plant.polity, &self.ledger) })
    }
}

impl Sales {
    pub(in crate::formal_bootstrap) fn orders(&self, good: &str) -> f64 {
        match good { "kerosene" => self.oil.current, "industrial_chemicals" => self.chemicals.current, _ => 0. }
    }

    // The till and racks must fit the whole run. The slowest outlet limits
    // how often the last indivisible lot can run after earlier commitments.
    pub(in crate::formal_bootstrap) fn run(&self, m: &ProductionMethod, original: bool, n: i64,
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
            let lots = Output::new(original, id, i64::from(q));
            let units = lots.total(n) as f64 / 1000.;
            if units <= 0. { continue; }
            ordered |= lots.funded_batches(outlet.current) >= n;
            // The original single-output batch has no joint storage gate.
            if (!original || n > 1) && outlet.stock + units > (2. * outlet.target).max(f64::from(q) / 1000.) {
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
        catalogue_payroll: i128) -> DailyAccount {
        let batches = i64::from(m.batches_per_day);
        // Only the first run has the original watch. Every subsequent
        // installed line must clear its own full catalogue payroll.
        let extra_wage = catalogue_payroll / i128::from(batches);
        let mut possible = batches;
        let mut materials = 0.;
        for (id, &qty) in &m.inputs_milli {
            let q = i64::from(qty);
            if q <= 0 { continue; }
            let shelf = (node.goods[id].inventory.max(0.) * 1000.).floor() as i64;
            let owned = stock.remaining_material_milli(id);
            let retained = if active && original && id == "coal" && !stock.inputs.contains_key(id) { q } else { 0 };
            possible = possible.min(shelf.saturating_add(owned).saturating_add(retained) / q);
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
            let Some((sales, rate)) = self.run(m, original, n, spot, wages as f64 / 1000.) else { continue };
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
