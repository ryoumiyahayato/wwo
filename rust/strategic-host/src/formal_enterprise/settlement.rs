use super::InitialWorld;
use crate::{formal_clock::GameClock, formal_enterprise::IndustrialPlant};
use std::collections::BTreeMap;

impl InitialWorld {
    fn industrial_labor_supply(&self, pool: &str, boundary: GameClock) -> (i64, i64) {
        let reserved_unclassified: u64 = self.population.resident_pools()
            .filter(|(resident_pool, _)| self.population.pool_in_scope(resident_pool, pool))
            .map(|(resident_pool, _)| self.migration_reserved_at(resident_pool))
            .sum();
        self.population
            .structure_for_inspection(Some(pool), boundary, false)
            .and_then(|structure| {
                structure.count_cohort_ages(18, 64, |cohort| {
                    cohort.members
                        .saturating_sub(self.service.cohort_serving(cohort.unit_id, cohort.id))
                        .saturating_sub(self.migration_reserved_cohort(cohort.unit_id, Some(cohort.id)))
                })
            })
            .map_or((0, 0), |coverage| {
                (coverage.definitely_in_range as i64,
                 coverage.age_unknown.saturating_sub(reserved_unclassified) as i64)
            })
    }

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
        self.enterprises.industry_daily_batches.clear();
        let mut hours: BTreeMap<_, _> = local
            .iter()
            .map(|(id, node)| (id.clone(), node.hours))
            .collect();
        let mut labor = BTreeMap::new();
        // Reservations remain residents at the origin until arrival. They are
        // absent from its workforce even when another pool supplies market hours.
        for plant in self.enterprise_opening.industry.values()
            .chain(self.enterprises.workshops.values().map(|workshop| &workshop.plant)) {
            labor.entry(plant.labor_pool.as_str())
                .or_insert_with(|| self.industrial_labor_supply(&plant.labor_pool, boundary));
        }
        let batches = self
            .enterprises
            .industry_batches
            .get_or_insert_with(BTreeMap::new);
        for (firm, plant) in self.enterprise_opening.industry.iter().chain(self.enterprises.workshops.iter().map(|(id, w)| (id, &w.plant))) {
            let original = plant;
            let prior = batches.get(firm).copied().unwrap_or(0);
            // The resolution record fixes actual workers retained at acquisition.
            // staffed_positions changes with daily utilization and is not that baseline.
            let retained_workers = self.finance.private_credit.cases.get(&plant.organization())
                .filter(|case| case.acquirer.is_some()).map(|case| case.workers_retained);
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
            let (adults, unclassified) = labor.get_mut(plant.labor_pool.as_str())
                .expect("registered industrial labor pool");
            let prior = batches.get(firm).copied().unwrap_or(0);
            let documented = (*unclassified).min(i64::from(plant.crew_from_unclassified));
            let inputs = local.get_mut(&center).expect("industrial market");
            let crop = extraction && self.macro_economy.agricultural_recipe(&plant.recipe);
            let technology = &inputs.technology;
            let operator = credit.as_ref().map_or_else(|| plant.organization(), |s| s.operator.clone());
            let organization_bonus = self.dynamic_crises.industry_bonus(&operator);
            let productivity = (1. + technology.efficiency)
                * if crop {
                    1. + technology.crops
                } else if extraction {
                    1.
                } else {
                    1. + technology.industry + organization_bonus
                };
            let crew = (plant.workers_per_batch as f64 / productivity)
                .ceil()
                .max(1.) as i64;
            let mut capacity = plant
                .daily_capacity
                .min((*adults + documented) / crew)
                .min((*remaining / (8 * crew) as f64).floor() as i64);
            if let Some(state) = credit.as_ref() {
                // Equipment and retained people are independent limits. The
                // capacity already includes the 70% equipment haircut; apply the
                // recorded 60% workforce retention to current crew requirements.
                let staffed_capacity = if state.status == super::finance::private_credit::EnterpriseStatus::Acquired {
                    retained_workers.ok_or_else(|| crate::formal_save::invalid("acquired site has no retained workforce record"))? / crew
                } else {
                    plant.daily_capacity * i64::from(state.retained_workers_bp) / 10_000
                };
                // Preserve the existing minimum whole-batch operating scale.
                // Available adults and hours above still have to staff that batch.
                capacity = capacity.min(staffed_capacity.max(1));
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
            if self.dynamic_crises.strikes(plant.district_id,boundary.current_day()) {capacity/=2;}
            let completed = self.macro_economy.process_industrial_materials_with_wages(
                plant,
                &center,
                prior,
                capacity,
                crew,
                self.dynamic_crises.wage_bp(plant.district_id,boundary.current_day()),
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
                self.enterprises.industry_daily_batches.insert(firm.clone(), completed);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_bootstrap::bulk_trade::tests::three_continent_bootstrap,
        formal_enterprise::{EnterpriseOpening, Workshop},
        formal_population::{CohortBirthYears, CohortDefinition, CohortId, CohortProvenance},
    };
    use std::sync::Arc;

    fn shared_market_migration_excludes_factory_crew(known_age: Option<bool>, workshop: bool) {
        let bootstrap = three_continent_bootstrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        let source = world.residence_unit_at("place:washington").unwrap().to_owned();
        let destination = world.residence_unit_at("place:new_york").unwrap().to_owned();
        let center = world.stock_center("united_states_1900", "place:new_york");

        // Pool A has exactly one anonymous worker. Pool B remains populated
        // and supplies the shared market's hours while A's workers are travelling.
        let cohorts: Vec<_> = world.population.cohorts_in(&source)
            .map(|(id, _, members)| (id.clone(), members)).collect();
        for (id, members) in cohorts {
            world.population.record_cohort_deaths(&source, &id, members, 0).unwrap();
        }
        let unclassified = world.population.unclassified(&source).unwrap();
        if unclassified > 0 {
            world.population.record_anonymous_deaths(&source, unclassified, 0).unwrap();
        }
        let donor = world.population.resident_pools()
            .find(|(pool, _)| *pool != source && *pool != destination
                && world.population.unclassified(pool).is_some_and(|n| n >= 1))
            .unwrap().0.to_owned();
        world.population.transfer_unmanaged(&donor, &source, 1, 0, 0).unwrap();
        let cohort = known_age.map(|known| {
            let id = CohortId::new("fixture:industrial_labor", "one_worker").unwrap();
            world.population.alloc_cohort(&source, id.clone(), CohortDefinition {
                provenance: CohortProvenance::Fixture,
                sex: None,
                birth_years: known.then_some(CohortBirthYears { earliest: 1870, latest: 1870 }),
            }, 1, 0).unwrap();
            id
        });
        let book = world.administrative_market_book.as_mut().unwrap();
        book.pool_markets.insert(source.clone(), center.clone());
        book.pool_markets.insert(destination.clone(), center.clone());

        let district = world.administrative_opening.places["place:new_york"];
        let mut plant = if workshop {
            IndustrialPlant::workshop_plant(1, "Migration labor fixture", "united_states_1900",
                world.administrative_opening.region_id(district).unwrap(), district, &source, "oil_refinery").unwrap()
        } else {
            world.industrial_plants().find(|(plant, _)| plant.recipe == "oil_refinery").unwrap().0.clone()
        };
        plant.polity = "united_states_1900".into();
        plant.district_id = district;
        plant.labor_pool = source.clone();
        plant.workers_per_batch = 1;
        plant.daily_capacity = 1;
        plant.crew_from_unclassified = 1;
        let firm = plant.firm();
        let market = world.macro_economy.local.get_mut(&center).unwrap();
        market.producer_cash = 1_000_000_000.;
        for good in plant.inputs.keys() {
            let stock = market.goods.get_mut(good).unwrap();
            stock.inventory = 1_000_000.;
            stock.price_centimes = 1;
        }
        for good in plant.outputs.keys() {
            let stock = market.goods.get_mut(good).unwrap();
            stock.inventory = 0.;
            stock.demanded = 1_000.;
            stock.price_centimes = 10_000;
        }
        let mut opening = EnterpriseOpening::default();
        if workshop {
            world.ledger.open_firm(&firm, &plant.account(), 0).unwrap();
            world.enterprises.workshops.insert(firm.clone(), Workshop {
                action_id: 1, founder: world.player.clone(), place: "place:new_york".into(),
                founded_minute: 0, capital: 0, plant,
            });
        } else {
            opening.industry.insert(firm.clone(), plant);
        }
        world.enterprise_opening = Arc::new(opening);
        world.enterprises.industry_batches = None;
        world.enterprises.stopped.remove(&firm);

        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        assert!(inputs[&center].hours > 8.);
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
        assert_eq!(world.enterprises.industry_batches.as_ref().unwrap()[&firm], 1,
            "the funded plant must complete one batch before departure");
        if let Some(cohort) = cohort {
            world.dispatch_cohort_migration(&source, &destination, &cohort, 1, 0).unwrap();
        } else {
            world.dispatch_background_migration(&source, &destination, 1, 0).unwrap();
        }
        world.clock.advance_minutes(1).unwrap();
        assert!(world.background_migration(&source).unwrap().arrival_minute > 1);
        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        assert!(inputs[&center].hours > 8., "pool B still supplies the market");
        assert_eq!(world.industrial_labor_supply(&source, world.clock()), (0, 0));
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
        assert_eq!(world.enterprises.industry_batches.as_ref().unwrap()[&firm], 1,
            "zero additional batches: A cannot borrow B's hours to employ its departed crew");
    }

    #[test]
    fn factory_excludes_migrating_adults_in_a_shared_market() {
        shared_market_migration_excludes_factory_crew(Some(true), false);
    }

    #[test]
    fn factory_excludes_migrating_unknown_age_cohorts_in_a_shared_market() {
        shared_market_migration_excludes_factory_crew(Some(false), false);
    }

    #[test]
    fn factory_excludes_migrating_unclassified_crew_in_a_shared_market() {
        shared_market_migration_excludes_factory_crew(None, false);
    }

    #[test]
    fn runtime_workshop_initializes_its_own_pool_and_excludes_migrating_workers() {
        shared_market_migration_excludes_factory_crew(Some(true), true);
    }

    #[test]
    fn acquired_site_applies_equipment_and_retained_labor_as_independent_limits() {
        use crate::formal_bootstrap::{
            finance::private_credit::{BankruptcyCase, EnterpriseStatus, FinancedSite},
            WorldBootstrap,
        };
        use crate::formal_clock::MINUTES_PER_DAY;

        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let mut plant = world.enterprise_opening.industry["firm:carnegie_steel"].clone();
        let center = world.credit_center(&plant).unwrap();
        // Isolate capacity in a funded settlement fixture. The real recipe and
        // material-consumption path remain active, with one worker per batch.
        plant.daily_capacity = 10;
        plant.workers_per_batch = 1;
        plant.crew_from_unclassified = 10;
        let firm = plant.firm();
        let organization = plant.organization();
        let account = plant.account();
        let mut opening = EnterpriseOpening::default();
        opening.industry.insert(firm.clone(), plant.clone());
        world.enterprise_opening = Arc::new(opening);
        world.enterprises.industry_batches = None;
        world.enterprises.stopped.remove(&firm);
        world.finance.private_credit.sites.insert(organization.clone(), FinancedSite {
            organization: organization.clone(), firm: firm.clone(), site: plant.site(),
            operator: "organization:bethlehem_steel".into(), settlement_account: account,
            daily_capacity: 7, peak_capacity: 10, equipment_value: 100_000,
            purchased_materials_milli: BTreeMap::new(), prepaid_materials_milli: BTreeMap::new(),
            disposed_materials_milli: BTreeMap::new(), retained_workers_bp: 6_000,
            employed: 0, staffed_positions: 6, original_equity_extinguished: true,
            status: EnterpriseStatus::Acquired, illiquid_days: 0, enrolled_day: 0, baseline_batches: 0,
        });
        world.finance.private_credit.cases.insert(organization.clone(), BankruptcyCase {
            organization: organization.clone(), opened_day: 0, resolved_day: Some(0),
            acquirer: Some("organization:bethlehem_steel".into()), proceeds: 0,
            principal_recovered: 0, principal_written_off: 0,
            workers_at_filing: 10, workers_retained: 6, workers_released: 4,
        });
        world.macro_economy.local.get_mut(&center).unwrap().producer_cash = 1_000_000_000.;
        for (good, inventory, price) in plant.inputs.keys().map(|g| (g, 1_000_000., 1))
            .chain(plant.outputs.keys().map(|g| (g, 0., 10_000))) {
            world.macro_economy.set_test_local_inventory(&center, good, inventory);
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().price_centimes = price;
        }
        let settle = |world: &mut InitialWorld, hours: f64| {
            world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
            let mut inputs = world.local_economic_inputs(&BTreeMap::new());
            inputs.get_mut(&center).unwrap().hours = hours;
            world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
            let (cash, budget) = world.ledger.cash_conservation();
            assert_eq!(cash, budget);
            world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0)
        };
        assert_eq!(settle(&mut world, 80.), 6,
            "70% of equipment and 60% of the original workforce permit six, not four, batches");
        assert_eq!(settle(&mut world, 8.), 1, "temporary market labor hours still constrain production");
        assert_eq!(settle(&mut world, 80.), 6,
            "one low-utilization day must not repeatedly apply the acquisition retention loss");
        {
            let site = world.finance.private_credit.sites.get_mut(&organization).unwrap();
            site.peak_capacity = 20;
            site.daily_capacity = 14;
        }
        assert_eq!(settle(&mut world, 160.), 6,
            "an earlier expansion or equipment history cannot create more retained workers");
        // The current API rejects a second takeover. If a later resolution is
        // supported, production must use its new actual workforce record.
        {
            let case = world.finance.private_credit.cases.get_mut(&organization).unwrap();
            case.workers_at_filing = 6;
            case.workers_retained = 3;
            case.workers_released = 3;
            world.finance.private_credit.sites.get_mut(&organization).unwrap().daily_capacity = 9;
        }
        assert_eq!(settle(&mut world, 160.), 3,
            "a later resolution retains people from the actual prior workforce, not the historical peak");
        world.finance.private_credit.sites.get_mut(&organization).unwrap().daily_capacity = 2;
        assert_eq!(settle(&mut world, 80.), 2, "equipment can still bind before retained labor");
        assert_eq!(settle(&mut world, 0.), 0, "ownership cannot create missing labor hours");
    }

}
