//! Development assumptions: review weekly, pay at most half the weaker of
//! two positive operating weeks, and reserve a week's shift costs plus one
//! machine. The hiring premium is capped at 5% and a quarter of unit margin.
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
    crew: i64, base_bp: u16, labor: i64, capacity: i64, recruiting: bool, free_cash: i64) -> u16 {
    if free_cash <= 0 || (!recruiting && labor >= capacity) { return base_bp; }
    let orders = plant.outputs.iter().map(|(id, units)| {
        (economy.commissioning_shortfall(center, id) * 1000. / *units as f64).ceil() as i64
    }).max().unwrap_or_default();
    // An opening capacity allowance by itself is not a funded job.
    let requested = orders.min(capacity);
    let missing = if recruiting { requested } else { requested - labor };
    if missing <= 0 { return base_bp; }
    let wage = economy.industrial_wage_bill(plant, center, crew, base_bp);
    let revenue = plant.outputs.iter().map(|(id, units)|
        economy.local[center].goods[id].unit_price() * *units as f64 / 1000.).sum::<f64>();
    let inputs = input_cost(economy, plant, center);
    let offer = wage_offer(base_bp, wage, revenue - inputs - wage, missing, requested);
    if offer == base_bp { return base_bp; }
    let raised = economy.industrial_wage_bill(plant, center, crew, offer);
    // The firm's free Ledger balance must cover the largest promised
    // premium. Even a partial shift must actually pay an extra centime.
    // Production rechecks the buyer's remaining cash and realized surplus.
    let extra = raised - wage;
    if (extra * requested as f64).ceil() > free_cash as f64
        || (1..=requested).take_while(|&n| extra * (n as f64) < 1.)
            .any(|n| (raised * n as f64).round() <= (wage * n as f64).round())
        || revenue.round() > economy.local[center].producer_cash
        || revenue.round() - inputs.round() - raised.round() < 0.
    {
        return base_bp;
    }
    offer
}

fn input_cost(economy: &MacroEconomy, plant: &IndustrialPlant, center: &str) -> f64 {
    plant.inputs.iter().map(|(id, units)|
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
        let cost = economy.industrial_wage_bill(plant, center, crew, wage_bp)
            + input_cost(economy, plant, center);
        let expansion = economy.industrial_input_price(center, "machinery");
        let reserve = (cost * batches.max(1) as f64 * WEEK as f64 + expansion).ceil() as i64;
        Self { firm: plant.firm(), account: plant.account(), center: center.into(), reserve }
    }

    pub(super) fn settle(&self, ledger: &mut Ledger, minute: i64) -> io::Result<()> {
        let day = minute / MINUTES_PER_DAY;
        if !review_due(day) || minute % MINUTES_PER_DAY != 0 { return Ok(()); }
        let Some(cash) = ledger.default_account(&self.firm).filter(|b| b.account_id == self.account)
            else { return Ok(()) };
        let free = cash.available - self.reserve;
        if free <= 0 { return Ok(()); }
        let week = ledger.operating_result(&self.account, day - WEEK + 1);
        let previous = ledger.operating_result(&self.account, day - 2 * WEEK + 1) - week;
        let cap = (week.min(previous) / 2).min(i128::from(free));
        if cap <= 0 { return Ok(()); }
        // Exclude opening subscriptions, borrowings and subsequent capital
        // raises. Past payouts and losses reduce retained profit on replay.
        let mut retained = 0i128;
        for r in ledger.personal_receipts(&self.firm) {
            if r.kind == "dividend" && !r.incoming && r.minute == minute { return Ok(()); }
            if matches!(r.kind, "goods" | "purchase" | "wage" | "freight" | "freight_sale"
                | "service_fee" | "lease_rent" | "dividend" | "market_levy" | "import_duty"
                | "private_loan_interest" | "bond_interest" | "fx_fee" | "transport_fare"
                | "transport_refund" | "person_travel" | "cargo_refund" | "cargo_damages"
                | "cargo_extra_freight" | "research" | "war_reparations")
            {
                retained += i128::from(if r.incoming { r.amount } else { -r.amount });
            }
        }
        if retained > 0 {
            ledger.pay_private_income(&self.account, &self.center, &self.firm, minute,
                cap.min(retained) as i64, "dividend")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_ledger::producer_clearing::PlantInvoice;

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
