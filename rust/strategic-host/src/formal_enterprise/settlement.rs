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

    pub(crate) fn settle_industrial_plants(&mut self, boundary: GameClock) {
        let mut labor = BTreeMap::new();
        let batches = self
            .enterprises
            .industry_batches
            .get_or_insert_with(BTreeMap::new);
        for (firm, plant) in &self.enterprise_opening.industry {
            if self.enterprises.stopped.contains(firm) {
                continue;
            }
            let (adults, unclassified) = labor.entry(&plant.labor_pool).or_insert_with(|| {
                self.population
                    .structure(Some(&plant.labor_pool), boundary)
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
                .min((*adults + documented) / plant.workers_per_batch);
            let completed = self
                .macro_economy
                .process_industrial_materials(plant, prior, capacity);
            if completed > 0 {
                let assigned = completed * plant.workers_per_batch;
                let classified = assigned.min(*adults);
                *adults -= classified;
                *unclassified -= assigned - classified;
                batches.insert(firm.clone(), prior + completed);
            }
        }
    }
}
