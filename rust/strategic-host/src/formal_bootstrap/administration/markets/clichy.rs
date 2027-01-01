//! Bound the registered dwellings by the population actually assigned to
//! both Paris and its market. Other pools sharing the till carry no rights
//! to the Clichy feeder. No new customer is inferred from a street permit.
use super::{AdminId, InitialWorld, MarketBook, MarketPopulation, alignment};
use crate::formal_macro::paris_lighting::{CENTER, carbon::{PARIS, PARIS_POOL}};
use crate::formal_population::households::URBAN_HOUSEHOLD_SIZE;

impl MarketBook {
    pub(super) fn clichy_present(&self, world: &InitialWorld) -> [u64; 5] {
        let Some(city) = self.nodes.get(CENTER) else { return [0; 5] };
        let pop = &city.population;
        let Some(district) = AdminId::from_pixel(PARIS) else { return [0; 5] };
        // Headless worlds can retain the same district in the resource
        // registry. This matches plant_market without a national fallback.
        let at = self.districts.get(&district).map(|(id, _)| id)
            .or_else(|| self.resource_centers.get(&district));
        if pop.residents == 0 || city.unit != "country_fra"
            || !world.population.urban_household_pool(PARIS_POOL)
            || at.map(String::as_str) != Some(CENTER) {
            return [0; 5];
        }
        let Some(primary) = self.pool_markets.get(PARIS_POOL) else { return [0; 5] };
        let residents = world.population.resident_pool(PARIS_POOL).unwrap_or(0);
        if residents == 0 { return [0; 5]; }
        let named = world.population.named_in_pool(PARIS_POOL);
        let moving = world.market_migrations().find_map(|(source, _, count)|
            (source == PARIS_POOL).then_some(count)).unwrap_or(0);
        // Pending groups still reside in their original pool. After arrival
        // the census has already moved them and there is no pending row.
        let present = residents.saturating_sub(named).saturating_sub(moving);
        let mut classes = world.population.market_classes(PARIS_POOL, residents);
        for (center, n, background) in self.resident_portions(PARIS_POOL, primary, residents, named) {
            if n == 0 { continue; }
            let mut local = alignment::split_classes(&mut classes, n);
            if center != CENTER { continue; }
            let remaining = self.portions(PARIS_POOL, primary, present).into_iter()
                .find_map(|(id, count)| (id == CENTER).then_some(count)).unwrap_or(0);
            let attributed = if let Some(rows) = self.district_shares.get(PARIS_POOL)
                .and_then(|markets| markets.get(CENTER)) {
                alignment::district_portions(remaining, rows)
                    .find_map(|(id, count)| (id == district).then_some(count)).unwrap_or(0)
            } else if self.fixed_residence_district(PARIS_POOL) == Some(district) {
                remaining
            } else { 0 };
            // Intersect independent headcounts. Do not subtract the named
            // population, departures or market participation a second time.
            let available = attributed.min(background)
                .min(pop.district_urban_residents.get(&district).copied().unwrap_or(0));
            if available == 0 { return [0; 5]; }
            return alignment::split_classes(&mut local, available);
        }
        [0; 5]
    }
}

impl MarketPopulation {
    // Keep the existing market weights. Never move an absent class's
    // unused subscription or purse to another class.
    pub(in crate::formal_bootstrap) fn clichy_class_coverage(&self, people: f64) -> Option<[f64; 5]> {
        let by_class = self.clichy_present?;
        let served = (self.connected_dwellings.unwrap_or(0) as f64 * URBAN_HOUSEHOLD_SIZE).min(people);
        Some(std::array::from_fn(|i| {
            let share = self.classes[i] as f64 / self.residents.max(1) as f64;
            (served * share).min(by_class[i] as f64)
        }))
    }
}
