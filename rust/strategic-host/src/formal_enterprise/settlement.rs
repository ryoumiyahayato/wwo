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

    pub fn observe_industrial_constraints(&self) {
        for (p, count) in self.industrial_plants() {
            let id = p.firm();
            let center = self.credit_center(p).expect("plant market");
            let n = &self.macro_economy.local[&center];
            let finance = self.private_credit().sites.get(&p.organization());
            let plant = finance.map_or_else(||p.clone(), |s|p.financed(s,count));
            let day = self.clock.current_day();
            let (adults,other)=self.industrial_labor_supply(&plant.labor_pool,self.clock);
            let wages=self.macro_economy.industrial_wage_bill(&plant,plant.workers_per_batch,
                self.dynamic_crises.wage_bp(plant.district_id,day));
            let revenue:f64=plant.outputs.iter().map(|(g,q)|*q as f64/1000.*n.goods[g].price_centimes as f64).sum();
            let cost:f64=plant.inputs.iter().map(|(g,q)|*q as f64/1000.*n.goods[g].price_centimes as f64).sum();
            let inputs:Vec<_>=plant.inputs.iter().map(|(g,q)|(g,((n.goods[g].inventory*1000.+plant.remaining_material_milli(g,count) as f64)/(*q as f64)*10.).round()/10.,n.goods[g].price_centimes)).collect();
            let outputs:Vec<_>=plant.outputs.keys().map(|g|{let r=&n.goods[g];
                (g,r.inventory.round() as i64,(r.demanded+r.exports+n.input_orders.get(g).copied().unwrap_or_default()+n.export_bids.get(g).copied().unwrap_or_default()).round() as i64,r.produced.round() as i64,r.price_centimes)}).collect();
            let arrivals: Vec<_> = plant.inputs.keys().map(|g| (g, self.macro_economy.shipments().iter()
                .filter(|s| s.commodity == *g && self.macro_economy.receiving_market(s) == center && s.carriage.as_ref().is_some_and(|c| !c.held))
                .map(|s| (s.units.round() as i64, s.arrival_hour/24-day)).collect::<Vec<_>>())).collect();
            let liquidity=self.industrial_opportunity(p).map(|a|(a.working_reserve,(100.*a.gap).round() as i64,a.feasible,a.can_restart));
            let deposits:i64=self.private_credit().banks().map(|b|b.deposits.get(&id).copied().unwrap_or_default()).sum();
            let budget=self.macro_economy.markets()[&plant.polity].trade_budget(&self.ledger);
            eprintln!("PLANT liquidity={liquidity:?} deposits={deposits} budget={budget} inbound={arrivals:?} day={day} firm={id} batches={count} today={} stopped={} capacity={} crew={} adults={} unspecified={} documented={} cash={} pool={} margin={:.0} wage={:.0} inputs={inputs:?} outputs={outputs:?} center={center}",
                self.enterprises.industry_daily_batches.get(&id).copied().unwrap_or(0),self.enterprises.stopped.contains(&id),plant.daily_capacity,plant.workers_per_batch,adults,other,plant.crew_from_unclassified,
                self.ledger.default_account(&id).map_or(0,|a|a.available),n.producer_cash.round() as i64,revenue-cost-wages,wages);
        }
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
            let center = book.plant_center(plant)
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
}
