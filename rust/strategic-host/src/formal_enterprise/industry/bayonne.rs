use super::{invalid, EnterpriseOpening, IndustrialPlant};

impl EnterpriseOpening {
    // The 1901 New Jersey industrial directory (p. 28) lists separate
    // chemical works. The original refinery has no verified reagent output.
    pub(crate) fn bind_bayonne(&mut self) -> std::io::Result<()> {
        let plant = self.industry.get_mut("firm:standard_oil_nj")
            .ok_or_else(|| invalid("missing Bayonne refinery"))?;
        let method = crate::tech_pm::catalog().method("oil_refinery")?;
        if plant.key != "standard_oil_nj" || plant.recipe != method.id
            || plant.polity != "united_states_1900"
            || plant.district != "administrative_region:newberry_us_nj_state"
            || plant.labor_pool != "us_state_new_jersey_outside_selected_cities"
            || plant.daily_capacity != 2 || plant.batch_scale() != 1 || method.batches_per_day != 1
            || method.inputs_milli.get("crude_petroleum") != Some(&10_000)
            || method.inputs_milli.get("coal") != Some(&500)
            || method.outputs_milli.len() != 2 || method.outputs_milli.get("kerosene") != Some(&5200)
            || method.outputs_milli.get("industrial_chemicals") != Some(&500) {
            return Err(invalid("unexpected Bayonne site or original stills"));
        }
        plant.bayonne_original = true;
        plant.outputs.remove("industrial_chemicals");
        Ok(())
    }
}

impl IndustrialPlant {
    pub(crate) fn original_still_batches(&self) -> i64 {
        if self.bayonne_original { 2 } else { i64::from(self.branobel_original) }
    }

    pub(crate) fn mixed_still(&self) -> bool {
        let old = self.original_still_batches();
        old > 0 && self.shift_capacity() > old
    }
}
