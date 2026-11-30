//! Noncommitting terminal probes of the existing background production planner.
//! These are endpoint counterfactuals, not reconstructed historical settlements.
use super::*;
use serde_json::{json, Value};

#[derive(Default, Serialize)]
pub(super) struct PlanObservation {
    pub(super) planned_payroll: f64,
    pub(super) planned_hours: f64,
    pub(super) labor_share: f64,
    pub(super) execution_share: f64,
    pub(super) payroll_cash: f64,
}

impl MacroEconomy {
    pub(crate) fn headless_background_plan(&self, center: &str, pop: &LocalInputs) -> Value {
        let Some(node) = self.local.get(center) else {
            return json!({"center": center, "error": "unknown local market"});
        };
        let catalog = &self.inputs;
        let opening: Vec<_> = catalog.commodities.iter().map(|good| {
            let mut row = node.goods[&good.commodity_id];
            // Today's completed output is already on the shelf. A next shift
            // starts its production counter at zero and never credits it twice.
            row.produced = 0.;
            row
        }).collect();
        let preferred: Vec<_> = catalog.commodities.iter().map(|good| {
            let quantity = pop.basket.get(good.commodity_id.as_str()).copied().unwrap_or(0.);
            let ration = node.relief_food.get(&good.commodity_id).copied().unwrap_or(0.).min(quantity);
            quantity - ration
        }).collect();
        let forecast = physical_forecast(catalog, &node.unit, pop, &opening, 0.);
        let mut substituted = preferred.clone();
        substitute(catalog, &opening, &mut substituted, &forecast);

        let replay = |planned: &[f64]| {
            let mut copy = node.clone();
            let mut rows = opening.clone();
            let orders: Vec<_> = catalog.commodities.iter().zip(&opening).zip(planned)
                .map(|((good, row), &quantity)| {
                    let households = if essential(&good.commodity_id) { quantity } else { row.demanded };
                    households + node.export_bids.get(&good.commodity_id).copied().unwrap_or(0.)
                }).collect();
            let mut plan = PlanObservation::default();
            let (wages, input_orders, inputs_used) = copy.produce_observed(
                catalog, pop, &mut rows, &orders, 0., 0., Some(&mut plan));
            let goods: BTreeMap<_, _> = catalog.commodities.iter().enumerate()
                .map(|(i, good)| (good.commodity_id.clone(), json!({
                    "preferred_household_units": preferred[i],
                    "planning_household_units": planned[i],
                    "forecast_inventory_units": forecast[i],
                    "opening_inventory_units": opening[i].inventory,
                    "input_orders_units": input_orders[i],
                    "inputs_used_units": inputs_used[i],
                    "actual_produced_units": rows[i].produced,
                    "inventory_after_production_units": rows[i].inventory,
                    "unit_price_minor": opening[i].price_centimes,
                    "export_bid_units": node.export_bids.get(&good.commodity_id).copied().unwrap_or(0.)
                }))).collect();
            json!({"plan": plan, "actual_worked_hours": copy.worked_hours,
                "actual_background_wage_bill": wages, "goods": goods})
        };
        json!({
            "center": center, "unit": node.unit, "people": pop.people,
            "available_civilian_hours": pop.hours, "producer_cash": node.producer_cash,
            "unrecovered_production_cost": node.unrecovered_production_cost,
            "household_cash": node.household_cash,
            "with_native_forecast_substitution": replay(&substituted),
            "with_preferred_household_plan": replay(&preferred),
            "scope": "Read-only endpoint background-shift counterfactual using cloned local stock and the identical native produce_observed implementation. No arrival, new named-industrial batch, future paid investment, payroll payment, retail consumption, tax, demography or AI decision is executed. Preferred-plan comparison only omits the preproduction substitution; it is not a change to the running simulation."
        })
    }
}
