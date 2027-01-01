//! Development assumptions: review weekly, retain a week's shift costs
//! plus one machine and never distribute debt or subscribed capital.
//! Hiring remains capped at 5% and a quarter of unit margin.
use crate::{
    formal_clock::MINUTES_PER_DAY, formal_enterprise::IndustrialPlant,
    formal_ledger::Ledger, formal_macro::{MacroEconomy, StopReason, StoppedPlantAttribution},
};
use std::io;

const WEEK: i64 = 7;

pub(super) fn review_due(day: i64) -> bool {
    day >= 2 * WEEK && day % WEEK == 0
}

pub(super) fn hiring_bid(stop: Option<&StoppedPlantAttribution>, day: i64) -> bool {
    stop.is_some_and(|s| s.day == day - 1 && s.reason == StopReason::InsufficientLabor
        && s.assessment.as_ref().is_some_and(|q| q.replacement_margin > 0.
            && q.rounded_surplus > 0 && q.commissioned_batches != Some(0)
            && q.available_cash.is_some_and(|cash| cash >= q.required_cash)))
}

fn wage_offer(base_bp: u16, wage: f64, margin: f64, missing: i64, requested: i64) -> u16 {
    if requested <= 0 || missing <= 0 || wage <= 0. || margin <= 0. { return base_bp; }
    let shortage = missing.min(requested) as f64 / requested as f64;
    let increase = (0.05 * shortage).min(0.25 * margin / wage);
    base_bp.saturating_add((f64::from(base_bp) * increase).floor() as u16)
}

pub(super) fn bid(economy: &MacroEconomy, plant: &IndustrialPlant, center: &str,
    crew: i64, base_bp: u16, labor: i64, capacity: i64, recruiting: bool, free_cash: i64,
    refill_batches: i64) -> u16 {
    if free_cash <= 0 || (!recruiting && labor >= capacity) { return base_bp; }
    let orders = plant.outputs.iter().map(|(id, units)| {
        economy.plant_commission(plant, center, id, *units)
    }).max().unwrap_or_default();
    // An opening capacity allowance by itself is not a funded job.
    let requested = orders.max(refill_batches).min(capacity);
    let missing = if recruiting { requested } else { requested - labor };
    if missing <= 0 { return base_bp; }
    let bill = economy.shift_pay(plant, center, crew, base_bp);
    let still = plant.original_still_batches() > 0;
    let scale = if still { requested }
        else if bill.shared { requested.min(plant.salin_first_batches()).max(1) } else { 1 };
    let wage = bill.total(scale);
    let revenue = plant.outputs.iter().map(|(id, units)|
        economy.local[center].goods[id].unit_price() * plant.output_lots(id, *units).total(if still { scale } else { 1 }) as f64 / 1000.).sum::<f64>();
    let inputs = input_cost(economy, plant, center);
    let revenue = revenue * if still { 1. }
        else if economy.metered_output(plant) { economy.power_sale_batches(plant, center).min(scale as f64) }
        else { scale as f64 };
    let inputs = inputs * scale as f64;
    let offer = wage_offer(base_bp, wage, revenue - inputs - wage, missing, requested);
    if offer == base_bp { return base_bp; }
    let offered = economy.shift_pay(plant, center, crew, offer);
    let raised = offered.total(scale);
    // The firm's free Ledger balance must cover the largest promised
    // premium. Even a partial shift must actually pay an extra centime.
    // Production rechecks the buyer's remaining cash and realized surplus.
    let extra = if still { offered.total(1) - bill.total(1) } else { raised - wage };
    let premium = if bill.added.is_some() || still { offered.total(requested) - bill.total(requested) }
        else { extra * requested as f64 };
    if premium.ceil() > free_cash as f64
        || (1..=requested).take_while(|&n| extra * (n as f64) < 1.)
            .any(|n| offered.total(n).round() <= bill.total(n).round())
        || revenue.round() > economy.local[center].producer_cash
        || revenue.round() - inputs.round() - raised.round() < 0.
    {
        return base_bp;
    }
    offer
}

/// Price an actual return-to-work offer, not a production bonus. Both payroll
/// and inputs must fit the firm's unreserved cash and a funded customer order.
pub(super) fn return_offer(economy: &MacroEconomy, plant: &IndustrialPlant, center: &str,
    crew: i64, base_bp: u16, daily_floor: i64, cash: i64, capacity: i64, refill_batches: i64) -> Option<u16> {
    let floor = daily_floor.checked_mul(crew)?;
    let base = economy.industrial_wage_bill(plant, center, crew, base_bp).round() as i64;
    let target = floor.max(base.checked_add(crew)?);
    if crew <= 0 || daily_floor <= 0 || cash < target || (refill_batches <= 0 && !plant.outputs.iter()
        .any(|(id, qty)| economy.plant_commission(plant, center, id, *qty) > 0)) { return None; }
    let amount = |bp| economy.industrial_wage_bill(plant, center, crew, bp).round() as i64;
    if amount(u16::MAX) < target { return None; }
    // PM job wages round independently; find the first offer actually clearing the floor.
    let (mut lo, mut hi) = (u32::from(base_bp), u32::from(u16::MAX));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if amount(mid as u16) < target { lo = mid + 1; } else { hi = mid; }
    }
    if plant.unclassified_still_batches > 0 && plant.mixed_still() {
        // A profitable added lot cannot be promised without paying for all
        // original lots first. Dispatch still checks actual hires and cash.
        let pay = economy.shift_pay(plant, center, crew, lo as u16);
        let node = &economy.local[center];
        let n = plant.outputs.iter().map(|(id, qty)| economy.plant_commission(plant, center, id, *qty))
            .max()?.max(refill_batches).min(capacity).min(economy.joint_capacity(plant, center, pay.joint_wage(plant)));
        let materials = input_cost(economy, plant, center);
        return (1..=n).find(|&k| {
            let sale = plant.outputs.iter().map(|(id, &qty)|
                node.goods[id].unit_price() * plant.output_lots(id, qty).total(k) as f64 / 1000.).sum::<f64>();
            let wage = pay.total(k);
            let cost = wage.round() + (materials * k as f64).ceil();
            cost <= cash as f64 && sale > wage + materials * k as f64
                && sale.round() > cost && sale.round() <= node.producer_cash.floor()
                && plant.inputs.iter().all(|(id, qty)| plant.remaining_material_milli(id)
                    + (node.goods[id].inventory * 1000.).floor() as i64 >= k * *qty)
        }).map(|_| lo as u16);
    }
    if plant.shared_crew() {
        let retained = economy.clichy_cement_offset(plant, center);
        let n = plant.outputs.iter().map(|(id, qty)| economy.plant_commission(plant, center, id, *qty))
            .max().unwrap_or(0).min(plant.salin_first_batches());
        let revenue = plant.outputs.iter().map(|(id, qty)|
            economy.local[center].goods[id].unit_price() * *qty as f64 / 1000.).sum::<f64>();
        return (1..=n).find(|&k| {
            let sale = (revenue * economy.power_sale_batches(plant, center).min(k as f64)).round() as i64;
            let cost = amount(lo as u16) + (input_cost(economy, plant, center) * k as f64).ceil() as i64;
            cost <= cash && sale > cost && sale <= economy.local[center].producer_cash.floor() as i64
                && plant.inputs.iter().all(|(id, qty)| id == "cement" && k <= retained || plant.remaining_material_milli(id)
                    + (economy.local[center].goods[id].inventory * 1000.).floor() as i64 >= k * *qty)
        }).map(|_| lo as u16);
    }
    let cost = amount(lo as u16).checked_add(input_cost(economy, plant, center).ceil() as i64)?;
    let sold = if economy.metered_output(plant) { economy.power_sale_batches(plant, center).min(1.) } else { 1. };
    let sale = plant.outputs.iter().map(|(id, qty)|
        economy.local[center].goods[id].unit_price() * plant.output_lots(id, *qty).total(1) as f64 / 1000. * sold).sum::<f64>().round() as i64;
    (cost <= cash && sale > cost && sale <= economy.local[center].producer_cash.floor() as i64)
        .then_some(lo as u16)
}

fn input_cost(economy: &MacroEconomy, plant: &IndustrialPlant, center: &str) -> f64 {
    let retained = economy.clichy_cement_offset(plant, center);
    plant.inputs.iter().filter(|(id, _)| retained == 0 || id.as_str() != "cement").map(|(id, units)|
        economy.industrial_input_price(center, id) * *units as f64 / 1000.).sum()
}

pub(super) struct Distribution {
    pub firm: String,
    pub account: String,
    pub center: String,
    pub reserve: i64,
}

impl Distribution {
    pub(super) fn for_shift(economy: &MacroEconomy, plant: &IndustrialPlant,
        center: &str, crew: i64, wage_bp: u16, batches: i64) -> Self {
        let pay = economy.shift_pay(plant, center, crew, wage_bp);
        let materials = input_cost(economy, plant, center);
        let n = batches.max(1);
        let retained = economy.clichy_cement_offset(plant, center);
        let added = if retained > 0 && n > retained {
            let qty = plant.inputs.get("cement").copied().unwrap_or_default();
            economy.industrial_input_price(center, "cement") * ((n - retained) * qty) as f64 / 1000.
        } else { 0. };
        let cost = if pay.added.is_some() { pay.total(n) + materials * n as f64 + added }
            else { (pay.first + materials) * n as f64 };
        let expansion = economy.industrial_input_price(center, "machinery");
        let reserve = (cost * WEEK as f64 + expansion).ceil() as i64;
        Self { firm: plant.firm(), account: plant.account(), center: center.into(), reserve }
    }

    #[cfg(test)]
    pub(super) fn settle(&self, ledger: &mut Ledger, minute: i64) -> io::Result<()> {
        self.settle_under(ledger, minute, crate::org_core::Distribution::Dividends, 0)
    }

    pub(super) fn settle_under(&self, ledger: &mut Ledger, minute: i64,
        rule: crate::org_core::Distribution, arrears: i64) -> io::Result<()> {
        use crate::org_core::Distribution as Rule;
        let day = minute / MINUTES_PER_DAY;
        if !review_due(day) || minute % MINUTES_PER_DAY != 0
            || matches!(rule, Rule::Budget { .. }) { return Ok(()); }
        let Some(cash) = ledger.default_account(&self.firm).filter(|b| b.account_id == self.account)
            else { return Ok(()) };
        let free = cash.available.saturating_sub(self.reserve).saturating_sub(arrears.max(0))
            .saturating_sub(ledger.dividend_guard(&self.account, &self.firm).max(0));
        if free <= 0 { return Ok(()); }
        let week = ledger.operating_result(&self.account, day - WEEK + 1);
        let previous = ledger.operating_result(&self.account, day - 2 * WEEK + 1) - week;
        // Pay only from the real, cumulative operating surplus. Losses,
        // wages, old dividends and reserved cash stay senior. Do not base
        // the size of a distribution solely on last week's production.
        let retained = ledger.retained_for_dividend(&self.account, minute);
        let liquid = i128::from(free).min(retained);
        if liquid <= 0 { return Ok(()); }
        let regular = week.min(previous).max(0) / 2;
        // Every four weeks let older profits return gradually even if the
        // review day is idle. Exclude the two latest weeks; a current loss
        // defers the catch-up, not merely a lack of production.
        let backlog = if day % (4 * WEEK) == 0 && week >= 0 && previous >= 0 {
            (retained - week - previous).max(0) / 2
        } else { 0 };
        let cap = liquid.min(regular + backlog);
        if cap > 0 {
            if rule == Rule::ProfitSharing {
                ledger.pay_worker_surplus(&self.account, &self.center, &self.firm, minute, cap as i64)?;
            } else {
                ledger.pay_private_income(&self.account, &self.center, &self.firm, minute, cap as i64, "dividend")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_ledger::producer_clearing::PlantInvoice;

    #[test]
    fn p73b_idle_review_releases_only_prior_earnings_once() {
        let mut ledger = Ledger::initialize_people([("person:customer", 800)]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 400).unwrap();
        let plan = Distribution { firm: "firm:mill".into(), account: "account:mill".into(),
            center: "town".into(), reserve: 400 };
        let from = ledger.default_account("person:customer").unwrap().account_id.to_owned();
        ledger.transfer("past", &from, &plan.account, 600, MINUTES_PER_DAY, "goods", "mill").unwrap();
        ledger.reserve("materials", &plan.account, 400).unwrap();
        let mark = 28 * MINUTES_PER_DAY;
        let mut coop = Ledger::restore(&ledger.snapshot(), true).unwrap();
        use crate::org_core::Distribution as Rule;
        plan.settle_under(&mut coop, mark, Rule::Budget { law: None }, 0).unwrap();
        assert_eq!(coop.default_account(&plan.firm).unwrap().available, 600);
        plan.settle_under(&mut coop, mark, Rule::ProfitSharing, 60).unwrap();
        assert_eq!(coop.default_account("cohort:producers:town:0").unwrap().cash, 140);
        assert!(coop.default_account("cohort:producers:town:3").is_none());
        let mut next = Ledger::restore(&coop.snapshot(), true).unwrap();
        plan.settle_under(&mut next, mark, Rule::Dividends, 0).unwrap();
        assert_eq!(next.snapshot(), coop.snapshot());
        assert_eq!(next.cash_conservation(), (1200,1200));
        plan.settle(&mut ledger, mark).unwrap();
        assert_eq!(ledger.default_account("cohort:producers:town:3").unwrap().cash,200);
        assert_eq!(ledger.default_account(&plan.firm).unwrap().available,400);
        let mut restored = Ledger::restore(&ledger.snapshot(),true).unwrap();
        plan.settle(&mut restored,mark).unwrap();
        assert_eq!(restored.snapshot(),ledger.snapshot());
        assert_eq!(restored.cash_conservation(),(1200,1200));
    }

    #[test]
    fn resident_payout_requires_two_profitable_weeks_and_preserves_reserves() {
        let mut ledger = Ledger::initialize_people([("person:customer", 1000)]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 500).unwrap();
        let plan = Distribution { firm: "firm:mill".into(), account: "account:mill".into(),
            center: "mill-town".into(), reserve: 720 };
        let buyer = ledger.default_account("person:customer").unwrap().account_id.to_owned();
        let day = MINUTES_PER_DAY;
        let sale = |ledger: &mut Ledger, d: i64, amount| {
            ledger.transfer(&format!("sale:{d}"), &buyer, &plan.account, amount, d * day, "goods", "mill").unwrap();
        };
        sale(&mut ledger, 8, 100);
        plan.settle(&mut ledger, 14 * day).unwrap();
        assert_eq!(ledger.default_account(&plan.firm).unwrap().cash, 600);
        sale(&mut ledger, 16, 200);
        ledger.reserve("materials", &plan.account, 50).unwrap();
        let vouchers = ledger.monetary_vouchers().len();
        plan.settle(&mut ledger, 20 * day).unwrap();
        assert_eq!(ledger.default_account(&plan.firm).unwrap().cash, 800);
        plan.settle(&mut ledger, 21 * day).unwrap();
        let owners = "cohort:producers:mill-town:3";
        assert_eq!(ledger.default_account(owners).unwrap().cash, 30);
        assert_eq!(ledger.default_account(&plan.firm).unwrap().available, 720);
        assert_eq!(ledger.monetary_vouchers().len(), vouchers);
        let saved = ledger.snapshot();
        let mut restored = Ledger::restore(&saved, true).unwrap();
        restored.release("materials", 50).unwrap();
        plan.settle(&mut restored, 21 * day).unwrap();
        assert_eq!(restored.default_account(owners).unwrap().cash, 30);
        assert_eq!(restored.cash_conservation(), (1500, 1500));
    }

    #[test]
    fn resident_payout_wage_elasticity_uses_margin_and_paid_shift_only() {
        let mut stop = StoppedPlantAttribution {
            day: 9, reason: StopReason::InsufficientLabor,
            assessment: Some(crate::formal_macro::PlantAssessment {
                center: "center".into(), crew: 2, labor_batches: 0, commissioned_batches: Some(1),
                missing_materials: vec![], replacement_margin: 50., available_cash: Some(200.),
                required_cash: 150., rounded_surplus: 50,
            }),
        };
        assert!(hiring_bid(Some(&stop), 10));
        assert!(!hiring_bid(Some(&stop), 11));
        stop.reason = StopReason::NoFundedDemand;
        assert!(!hiring_bid(Some(&stop), 10));
        stop.reason = StopReason::InsufficientLabor;
        stop.assessment.as_mut().unwrap().replacement_margin = -1.;
        assert!(!hiring_bid(Some(&stop), 10));
        assert_eq!(wage_offer(10_000, 100., 50., 0, 4), 10_000);
        assert_eq!(wage_offer(10_000, 100., -1., 4, 4), 10_000);
        assert_eq!(wage_offer(10_000, 100., 4., 4, 4), 10_100);
        assert_eq!(wage_offer(10_000, 100., 50., 2, 4), 10_250);
        assert_eq!(wage_offer(10_000, 100., 50., 4, 4), 10_500);
        let mut ledger = Ledger::initialize_people([("person:buyer", 200)]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 0).unwrap();
        ledger.buy_from_market("person:buyer", "market", "sale", 200, 0).unwrap();
        ledger.redeem_producer_receipts("market", "center", 200, MINUTES_PER_DAY).unwrap();
        let vouchers = ledger.monetary_vouchers().len();
        let invoice = PlantInvoice { account: "account:mill".into(), site: "site:mill".into(),
            reference: "plant:mill:shift".into(), surplus: 100, premium: 5 };
        ledger.settle_producer_income("center", "market", 2 * MINUTES_PER_DAY, 100, [0; 5], &[invoice]).unwrap();
        assert_eq!(ledger.default_account("cohort:producers:center:0").unwrap().cash, 5);
        assert_eq!(ledger.operating_result("account:mill", 0), 95);
        assert_eq!(ledger.default_account("firm:mill").unwrap().cash, 95);
        assert_eq!(ledger.monetary_vouchers().len(), vouchers);
        assert_eq!(ledger.cash_conservation(), (200, 200));
    }
}
