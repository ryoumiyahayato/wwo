use super::InitialWorld;
use crate::{formal_clock::GameClock, formal_enterprise::IndustrialPlant};
use std::collections::BTreeMap;

impl InitialWorld {
    pub fn industrial_plants(&self) -> impl Iterator<Item = (&IndustrialPlant, i64)> {
        self.enterprise_opening.industry.iter().map(|(id, plant)| {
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

    pub(crate) fn settle_industrial_plants(&mut self, boundary: GameClock, local: &BTreeMap<String,crate::formal_macro::LocalInputs>) {
        let mut hours: BTreeMap<_,_> = local.iter().map(|(id,node)| (id.as_str(),node.hours)).collect();
        let mut labor = BTreeMap::new();
        let batches = self
            .enterprises
            .industry_batches
            .get_or_insert_with(BTreeMap::new);
        for (firm, plant) in &self.enterprise_opening.industry {
            if self.enterprises.stopped.contains(firm) || self.administrative_state.get(plant.district_id).is_some_and(|s| s.contested) {
                continue;
            }
            let book = self.administrative_market_book.as_ref().expect("opening market catchments");
            let center = book.districts.get(&plant.district_id).map(|(id,_)| id)
                .or_else(|| book.pool_markets.get(&plant.labor_pool))
                .filter(|id| book.nodes[*id].unit == plant.polity)
                .unwrap_or(&self.macro_economy.markets()[&plant.polity].id).clone();
            let remaining = hours.get_mut(center.as_str()).expect("registered industrial catchment");
            let (adults, unclassified) = labor.entry(&plant.labor_pool).or_insert_with(|| {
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
            let capacity = plant
                .daily_capacity
                .min((*adults + documented) / plant.workers_per_batch)
                .min((*remaining / (8 * plant.workers_per_batch) as f64).floor() as i64);
            let completed = self
                .macro_economy
                .process_industrial_materials(plant, &center, prior, capacity);
            if completed > 0 {
                let assigned = completed * plant.workers_per_batch;
                let classified = assigned.min(*adults);
                *remaining -= (assigned * 8) as f64;
                *adults -= classified;
                *unclassified -= assigned - classified;
                batches.insert(firm.clone(), prior + completed);
            }
        }
    }
}
