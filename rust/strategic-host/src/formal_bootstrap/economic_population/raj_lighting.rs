//! De Zwart & Lucassen (2020), table 1. The three northern Indian
//! minimum baskets each allow 2.6 litres of lamp oil per person-year.
//! Applying that earlier basket across the Raj is a proxy. Customs totals
//! include street lights and other non-household use; they are not orders.
use super::{BTreeMap, InitialWorld};
use crate::formal_macro::LocalInputs;
use crate::formal_population::households::DEMAND_YEAR_DAYS;

pub(super) const RAJ: &str = "cshapes_gw_750";
const LAMP_LITRES: f64 = 2.6;
const KG_PER_LITRE: f64 = 0.8;

impl InitialWorld {
    // Apply after the legacy opening valuation, before the first funded
    // requisition and before each subsequent day's household checkout.
    pub(in crate::formal_bootstrap) fn apply_raj_lighting(&self, inputs: &mut BTreeMap<String, LocalInputs>) {
        if !self.economic_opening.industry_raj_lighting() { return; }
        let book = self.administrative_market_book.as_ref().expect("opening markets");
        for (id, node) in &book.nodes {
            if node.unit != RAJ { continue; }
            let local = inputs.get_mut(id).expect("local household inputs");
            // This is already the local background share after deducting
            // managed residents. Do not put named families back into it.
            let tonnes = local.people * LAMP_LITRES * KG_PER_LITRE / (1000. * DEMAND_YEAR_DAYS);
            local.basket.insert("kerosene", tonnes);
        }
    }
}
