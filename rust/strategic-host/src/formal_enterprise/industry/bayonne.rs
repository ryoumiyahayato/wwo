use super::{invalid, langkat, rangoon, EnterpriseOpening, IndustrialPlant};

impl EnterpriseOpening {
    // The 1901 New Jersey industrial directory (p. 28) lists separate
    // chemical works. The original refinery has no verified reagent output.
    pub(crate) fn bind_bayonne(&mut self) -> std::io::Result<()> {
        let plant = self.industry.get_mut("firm:standard_oil_nj")
            .ok_or_else(|| invalid("missing Bayonne refinery"))?;
        if plant.key != "standard_oil_nj"
            || plant.polity != "united_states_1900"
            || plant.district != "administrative_region:newberry_us_nj_state"
            || plant.labor_pool != "us_state_new_jersey_outside_selected_cities" {
            return Err(invalid("unexpected Bayonne site"));
        }
        plant.bind_unclassified_stills(2)
    }

    pub(crate) fn bind_eastern_stills(&mut self) -> std::io::Result<()> {
        for key in [rangoon::REFINERY, langkat::REFINERY] {
            let plant = self.industry.get_mut(&format!("firm:{key}"))
                .filter(|p| p.key == key && (p.rangoon_site() || p.langkat_site()))
                .ok_or_else(|| invalid("missing Rangoon or Brandan refinery"))?;
            plant.bind_unclassified_stills(1)?;
        }
        Ok(())
    }
}

impl IndustrialPlant {
    // Keep the catalogue kerosene yield. The remaining 500 kg attributed
    // to reagents have no verified sale, fuel, collateral or stock account.
    fn bind_unclassified_stills(&mut self, batches: i64) -> std::io::Result<()> {
        let method = crate::tech_pm::catalog().method("oil_refinery")?;
        if self.recipe != method.id || self.branobel_original
            || self.daily_capacity != batches || self.batch_scale() != 1 || method.batches_per_day != 1
            || method.inputs_milli.len() != 2
            || method.inputs_milli.get("crude_petroleum") != Some(&10_000)
            || method.inputs_milli.get("coal") != Some(&500)
            || method.outputs_milli.len() != 2 || method.outputs_milli.get("kerosene") != Some(&5200)
            || method.outputs_milli.get("industrial_chemicals") != Some(&500) {
            return Err(invalid("unexpected original distillation equipment"));
        }
        self.unclassified_still_batches = batches;
        self.outputs.remove("industrial_chemicals");
        Ok(())
    }

    pub(crate) fn original_still_batches(&self) -> i64 {
        if self.branobel_original { 1 } else { self.unclassified_still_batches }
    }

    pub(crate) fn mixed_still(&self) -> bool {
        let old = self.original_still_batches();
        old > 0 && self.shift_capacity() > old
    }
}
