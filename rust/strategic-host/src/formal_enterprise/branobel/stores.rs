//! The market may price one missing consumable against a paid conversion.
//! A successful inquiry conveys neither ownership nor installation rights.
use super::{InitialWorld, LocalTerms, ProductionMethod};
use crate::formal_macro::LocalMarket;

#[derive(Clone, Copy)]
pub(super) enum Inputs {
    Ready,
    Missing,
    Quote(i64),
}

// Cover the whole first watch and every unpaid input at replacement
// prices. No discount for shelf stock, pipeline promises or future sales.
pub(super) fn can_fund_start(target: &ProductionMethod, terms: &LocalTerms<'_>,
    node: &LocalMarket, cash: i64, usable: Option<&crate::formal_enterprise::IndustrialPlant>) -> bool {
    let Ok(day) = target.daily_account(terms) else { return false };
    let batches = i128::from(target.batches_per_day);
    if batches <= 0 || day.payroll_milli <= 0 { return false; }
    let wages = (day.payroll_milli + batches * 1000 - 1) / (batches * 1000);
    let mut cost = 0.;
    for (id, &q) in &target.inputs_milli {
        let Some(row) = node.goods.get(id) else { return false };
        let price = row.input_price();
        if !price.is_finite() || price <= 0. { return false; }
        let paid = usable.map_or(0, |plant| plant.remaining_material_milli(id)).clamp(0, i64::from(q));
        cost += (i64::from(q) - paid) as f64 * price / 1000.;
    }
    i128::from(cash) >= wages + cost.ceil() as i128
}

impl InitialWorld {
    // Gross shelf gap in thousandths, before the shared auction deducts
    // existing shipments and other purchases for the same destination.
    pub(in crate::formal_bootstrap) fn still_parts_request(&self) -> i64 {
        const ORG: &str = "organization:branobel";
        const FIRM: &str = "firm:branobel";
        if !self.economic_opening.industry_still_stores()
            || self.enterprises.stopped.contains(FIRM)
            || self.org_registry.allocation.stopped(ORG, "production")
            || self.org_registry.allocation.stopped(ORG, "consumables")
            || self.union_shift(ORG).is_some_and(|s| s.striking > 0)
        { return 0; }
        let Some(line) = self.enterprises.lines.get(FIRM) else { return 0 };
        if line.state.retrofit().is_some() || !self.field_owner(&line.plant)
            || self.dynamic_crises.industry_effects(self.clock.current_day()).strikes(line.plant.district_id)
            || self.macro_economy.last_settlement_hour() == 0
        { return 0; }
        let mut request = 0;
        self.assess_equipment(ORG, ORG, None, &mut None, Some(&mut request));
        request
    }
}
