use super::InitialWorld;
use crate::{formal_clock::GameClock, formal_enterprise::IndustrialPlant};
use std::collections::BTreeMap;

impl InitialWorld {
    pub fn industrial_plants(&self) -> impl Iterator<Item = (&IndustrialPlant, i64)> {
        self.enterprise_opening.industry.iter().chain(self.enterprises.workshops.iter().map(|(id, w)| (id, &w.plant))).map(|(id, plant)| {
            let completed = self
                .enterprises
                .industry_batches
                .as_ref()
                .and_then(|rows| rows.get(id))
                .copied()
                .unwrap_or(0);
            (plant, completed)
        })
    }

    pub(crate) fn settle_industrial_plants(
        &mut self,
        boundary: GameClock,
        local: &mut BTreeMap<String, crate::formal_macro::LocalInputs>,
    ) -> std::io::Result<()> {
        let mut hours: BTreeMap<_, _> = local
            .iter()
            .map(|(id, node)| (id.clone(), node.hours))
            .collect();
        let mut labor = BTreeMap::new();
        let batches = self
            .enterprises
            .industry_batches
            .get_or_insert_with(BTreeMap::new);
        for (firm, plant) in self.enterprise_opening.industry.iter().chain(self.enterprises.workshops.iter().map(|(id, w)| (id, &w.plant))) {
            let original = plant;
            let prior = batches.get(firm).copied().unwrap_or(0);
            let credit = self.finance.private_credit.sites.get_mut(&plant.organization());
            if let Some(state) = credit.as_ref() {
                if !matches!(state.status, super::finance::private_credit::EnterpriseStatus::Operating
                    | super::finance::private_credit::EnterpriseStatus::Acquired) { continue; }
            }
            let financed = credit.as_ref().map(|state| plant.financed(state, prior));
            let plant = financed.as_ref().unwrap_or(plant);
            if self.enterprises.stopped.contains(firm)
                || self
                    .administrative_state
                    .get(plant.district_id)
                    .is_some_and(|s| s.contested)
            {
                continue;
            }
            let book = self
                .administrative_market_book
                .as_ref()
                .expect("opening market catchments");
            let extraction = plant.inputs.is_empty();
            let center = book
                .districts
                .get(&plant.district_id)
                .map(|(id, _)| id)
                .or_else(|| book.resource_centers.get(&plant.district_id))
                .or_else(|| book.pool_markets.get(&plant.labor_pool))
                .filter(|id| book.nodes[*id].unit == plant.polity)
                .unwrap_or(&self.macro_economy.markets()[&plant.polity].id)
                .clone();
            let remaining = hours
                .get_mut(center.as_str())
                .expect("registered industrial catchment");
            let (adults, unclassified) = labor.entry(&original.labor_pool).or_insert_with(|| {
                self.population
                    .structure_for_inspection(Some(&plant.labor_pool), boundary, false)
                    .and_then(|structure| {
                        structure.count_cohort_ages(18, 64, |cohort| {
                            cohort.members.saturating_sub(
                                self.service.cohort_serving(cohort.unit_id, cohort.id),
                            )
                        })
                    })
                    .map_or((0, 0), |coverage| {
                        (
                            coverage.definitely_in_range as i64,
                            coverage.age_unknown as i64,
                        )
                    })
            });
            let prior = batches.get(firm).copied().unwrap_or(0);
            let documented = (*unclassified).min(i64::from(plant.crew_from_unclassified));
            let inputs = local.get_mut(&center).expect("industrial market");
            let crop = extraction && self.macro_economy.agricultural_recipe(&plant.recipe);
            let technology = &inputs.technology;
            let productivity = (1. + technology.efficiency)
                * if crop {
                    1. + technology.crops
                } else if extraction {
                    1.
                } else {
                    1. + technology.industry
                };
            let crew = (plant.workers_per_batch as f64 / productivity)
                .ceil()
                .max(1.) as i64;
            let mut capacity = plant
                .daily_capacity
                .min((*adults + documented) / crew)
                .min((*remaining / (8 * crew) as f64).floor() as i64);
            if let Some(state) = credit.as_ref() {
                capacity = capacity.min((plant.daily_capacity * i64::from(state.retained_workers_bp) / 10_000).max(1));
            }
            let primary = extraction.then(|| {
                let output = &crate::formal_population::workforce::production_recipe(&plant.recipe)
                    .unwrap()
                    .outputs[0];
                (
                    self.macro_economy
                        .commodity_index(&output.commodity_id)
                        .unwrap(),
                    output.units,
                )
            });
            if let Some((good, units)) = primary {
                capacity = capacity.min(
                    (inputs.resources.capacity(
                        good,
                        8. * crew as f64 / units,
                        Some(plant.district_id),
                    ) / units)
                        .floor() as i64,
                );
            }
            let completed = self.macro_economy.process_industrial_materials(
                plant,
                &center,
                prior,
                capacity,
                crew,
                &mut self.ledger,
                boundary.snapshot().total_minutes,
            )?;
            if let Some(state) = credit {
                state.employed = completed * crew;
                if completed > 0 { state.staffed_positions = state.employed; }
                let mut prepaid_used = BTreeMap::new();
                for (good, per_batch) in &original.inputs {
                    let stock = state.prepaid_materials_milli.entry(good.clone()).or_default();
                    let used = (completed * per_batch - original.remaining_material_milli(good, prior)).max(0).min(*stock);
                    *stock -= used;
                    if used > 0 { prepaid_used.insert(good.clone(), used); }
                }
                if completed > 0 {
                    self.finance.private_credit.production.push(super::finance::private_credit::Production {
                        day: boundary.current_day(), organization: original.organization(), batches: completed,
                        prepaid_used, workers: completed * crew,
                    });
                }
            }
            if completed > 0 {
                self.enterprises.industry_staffed_positions.insert(firm.clone(), completed * crew);
                if let Some((good, units)) = primary {
                    inputs.resources.extract(
                        good,
                        completed as f64 * units,
                        8. * crew as f64 / units,
                        Some(plant.district_id),
                    );
                }
                let assigned = completed * crew;
                let classified = assigned.min(*adults);
                *remaining -= (assigned * 8) as f64;
                *adults -= classified;
                *unclassified -= assigned - classified;
                batches.insert(firm.clone(), prior + completed);
            }
        }
        Ok(())
    }
}
