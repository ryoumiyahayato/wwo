use super::InitialWorld;
use crate::{formal_clock::GameClock, formal_enterprise::IndustrialPlant};
use std::collections::BTreeMap;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn industrial_labor_supply(&self, pool: &str, boundary: GameClock) -> (i64, i64) {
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
        self.enterprise_opening.industry.values().chain(self.enterprises.workshops.values().map(|w| &w.plant))
            .chain(self.enterprises.construction.registered_plants()).map(|plant| {
            let completed = self
                .enterprises
                .industry_batches
                .as_ref()
                .and_then(|rows| rows.get(&plant.firm()))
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
            .chain(self.enterprises.workshops.values().map(|workshop| &workshop.plant))
            .chain(self.enterprises.construction.registered_plants()) {
            labor.entry(plant.labor_pool.as_str())
                .or_insert_with(|| self.industrial_labor_supply(&plant.labor_pool, boundary));
        }
        let batches = self
            .enterprises
            .industry_batches
            .get_or_insert_with(BTreeMap::new);
        for plant in self.enterprise_opening.industry.values().chain(self.enterprises.workshops.values().map(|w| &w.plant))
            .chain(self.enterprises.construction.registered_plants()) {
            let firm = plant.firm();
            let original = plant;
            let prior = batches.get(&firm).copied().unwrap_or(0);
            // The resolution record fixes actual workers retained at acquisition.
            // staffed_positions changes with daily utilization and is not that baseline.
            let retained_workers = self.finance.private_credit.cases.get(&plant.organization())
                .filter(|case| case.acquirer.is_some()).map(|case| case.workers_retained);
            let operator = if let Some(state) = self.finance.private_credit.sites.get(&plant.organization()) {
                let Some(operator) = self.finance.private_credit.active_operator(&state.operator) else { continue; };
                operator.to_owned()
            } else { plant.organization() };
            let settlement_account = self.organization_directory.rows.get(&operator)
                .and_then(|o| o.account.clone());
            let credit = self.finance.private_credit.sites.get_mut(&plant.organization());
            if let Some(state) = credit.as_ref() {
                if !matches!(state.status, super::finance::private_credit::EnterpriseStatus::Operating
                    | super::finance::private_credit::EnterpriseStatus::Acquired) { continue; }
            }
            let mut financed = credit.as_ref().map(|state| plant.financed(state, prior));
            if let (Some(plant), Some(account)) = (&mut financed, settlement_account) {
                plant.set_settlement_account(account);
            }
            let plant = financed.as_ref().unwrap_or(plant);
            if self.enterprises.stopped.contains(&firm) || self.enterprises.construction.removed(&firm)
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
            let prior = batches.get(&firm).copied().unwrap_or(0);
            let documented = (*unclassified).min(i64::from(plant.crew_from_unclassified));
            let inputs = local.get_mut(&center).expect("industrial market");
            let organization_bonus = self.dynamic_crises.industry_bonus(&operator);
            let crew = self.macro_economy.industrial_crew_per_batch(plant, inputs.technology, organization_bonus);
            let mut capacity = plant
                .daily_capacity
                .min((*adults + documented) / crew)
                .min((*remaining / (8 * crew) as f64).floor() as i64);
            if let Some(state) = credit.as_ref() {
                if state.status == super::finance::private_credit::EnterpriseStatus::Acquired {
                    // Equipment and retained people are independent limits. A
                    // workforce smaller than one real crew cannot staff a batch.
                    let retained = retained_workers.ok_or_else(|| crate::formal_save::invalid(
                        "acquired site has no retained workforce record"))?;
                    capacity = capacity.min(retained / crew);
                }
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
            equipment_disposals: BTreeMap::new(), liquidation_estate: None,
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
            ..BankruptcyCase::default()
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

    #[test]
    fn acquired_factory_retains_six_batches_and_six_hundred_workers_after_restore() {
        use crate::formal_bootstrap::{WorldBootstrap, MINUTES_PER_DAY};
        use crate::formal_bootstrap::finance::private_credit::{BankPolicy, EnterpriseStatus, LoanOrder, LoanPurpose};
        const FIRM: &str = "firm:fried_krupp";
        const BORROWER: &str = "organization:fried_krupp";
        const BUYER: &str = "organization:carnegie_steel";
        const BANK: &str = "organization:civic_us_morgan";
        const INVESTOR: &str = "person:formal_generated_country_fra_0001";

        let mut bootstrap = WorldBootstrap::load().unwrap();
        let plant = Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().industry.get_mut(FIRM).unwrap();
        plant.daily_capacity = 10;
        plant.workers_per_batch = 100;
        // Keep the fixture's 100-person crew independent of historical productivity bonuses.
        let mut technology: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/tech_tree_1900.json")).unwrap();
        for row in technology["technologies"].as_object_mut().unwrap().values_mut() {
            let modifiers = row["modifiers"].as_object_mut().unwrap();
            modifiers.remove("production_efficiency");
            modifiers.remove("industrial_capacity");
        }
        bootstrap.technology_catalog = Arc::new(serde_json::from_value(technology).unwrap());
        *bootstrap.residents.get_mut(INVESTOR).unwrap() = 1_000_000;
        let mut world = bootstrap.create("german_empire").unwrap();
        let plant = world.enterprise_opening.industry[FIRM].clone();
        let center = world.credit_center(&plant).unwrap();
        world.enterprises.stopped.extend(world.enterprise_opening.industry.keys().filter(|id| id.as_str() != FIRM).cloned());
        let fund_orders = |world: &mut InitialWorld| {
            let local = world.macro_economy.local.get_mut(&center).unwrap();
            assert!(local.producer_cash >= 1_000_000., "the existing wholesale pool funds all ten batches");
            for good in plant.inputs.keys() {
                local.goods.get_mut(good).unwrap().price_centimes = 1;
            }
            for good in plant.outputs.keys() {
                let row = local.goods.get_mut(good).unwrap();
                row.price_centimes = 10_000;
                row.demanded = 1_000_000.;
            }
        };
        fund_orders(&mut world);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.enterprises.industry_daily_batches[FIRM], 10);
        assert_eq!(world.enterprises.industry_staffed_positions[FIRM], 1_000);

        world.register_commercial_bank(BANK, BankPolicy::default()).unwrap();
        world.subscribe_bank_capital("retained_workers_capital", BANK, INVESTOR, 20_000).unwrap();
        world.request_enterprise_loan(LoanOrder {
            id: "retained_workers_loan".into(), lender: BANK.into(), borrower: BORROWER.into(),
            principal: 1_000, annual_rate_bp: 1_000, period_days: 1, periods: 2,
            purpose: LoanPurpose::Expansion,
        }).unwrap();
        let investor_account = world.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
        let cash = world.ledger.default_account(FIRM).unwrap().available;
        world.ledger.transfer("retained_workers_spent", &plant.account(), &investor_account, cash,
            MINUTES_PER_DAY, "goods", BORROWER).unwrap();
        world.enterprises.stopped.insert(FIRM.into());
        for day in [2, 3, 4] {
            world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            assert_eq!(world.clock.current_day(), day);
            assert_eq!(world.private_credit().loans["retained_workers_loan"].first_overdue_day, Some(2));
            if day < 4 {
                assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Operating);
            }
        }
        assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Administration);
        assert_eq!(world.private_credit().cases[BORROWER].opened_day, 4);
        assert_eq!(world.private_credit().cases[BORROWER].workers_at_filing, 1_000);
        fund_orders(&mut world);
        let buyer_account = world.ledger.default_account("firm:carnegie_steel").unwrap().account_id.to_owned();
        world.ledger.transfer("retained_workers_acquirer_funds", &investor_account, &buyer_account, 200_000,
            4 * MINUTES_PER_DAY, "capital_equipment", BUYER).unwrap();
        world.enterprises.stopped.remove("firm:carnegie_steel");
        world.acquire_insolvent_enterprise(BORROWER, BUYER).unwrap();
        world.enterprises.stopped.remove(FIRM);
        assert_eq!(world.private_credit().sites[BORROWER].daily_capacity, 7);
        assert_eq!(world.private_credit().cases[BORROWER].workers_retained, 600);
        assert_eq!(world.private_credit().cases[BORROWER].workers_released, 400);
        world.validate_private_credit().unwrap();
        let saved = world.snapshot();
        let mut restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        for candidate in [&mut world, &mut restored] {
            fund_orders(candidate);
            candidate.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            assert_eq!(candidate.enterprises.industry_daily_batches[FIRM], 6);
            assert_eq!(candidate.enterprises.industry_staffed_positions[FIRM], 600);
            assert_eq!(candidate.private_credit().sites[BORROWER].employed, 600);
            assert_eq!(candidate.private_credit().sites[BORROWER].staffed_positions, 600);
            let production = candidate.private_credit().production.iter().find(|row| row.organization == BORROWER && row.day == 5).unwrap();
            assert_eq!((production.batches, production.workers), (6, 600));
            candidate.validate_private_credit().unwrap();
            bootstrap.restore_native(serde_json::from_value(candidate.snapshot()).unwrap()).unwrap();
        }
    }
}
