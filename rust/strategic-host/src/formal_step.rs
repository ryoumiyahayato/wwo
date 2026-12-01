//! The active world's time boundaries and cross-domain settlement order.
use super::{formal_character, invalid, GameClock, InitialWorld, PersonalActivity, MINUTES_PER_DAY};
use crate::formal_character::DayActivity;
use std::{collections::BTreeMap, io};

fn next_day_boundary(clock: GameClock) -> Option<i64> {
    (clock.current_day() + 1).checked_mul(MINUTES_PER_DAY)
}

impl InitialWorld {
    pub fn advance_migrated_domains(
        &mut self,
        minutes: i64,
        managed_population: &BTreeMap<String, u64>,
    ) -> io::Result<()> {
        let mut target = self.clock;
        target.advance_minutes(minutes)?;
        if self.land_battle_in_progress() && minutes > 0 {
            return Err(invalid("advance the active battle on the fixed-step clock"));
        }
        self.start_pending_army_battle()?;
        if self.land_battle_in_progress() { return Ok(()); }
        self.advance_migrated_domains_to(target, managed_population)
    }

    pub(super) fn advance_migrated_domains_to(
        &mut self,
        target: GameClock,
        managed_population: &BTreeMap<String, u64>,
    ) -> io::Result<()> {
        u32::try_from(target.current_day()).map_err(|_| invalid("unsupported formal character date"))?;
        if target.current_day() != self.clock.current_day() {
            self.macro_economy.check_responsibility(self.population.totals(), &self.managed_residents(managed_population)?)?;
        }
        let through = target.snapshot().total_minutes;
        self.open_historical_events();
        self.initialize_crisis_technology();
        while self.clock.snapshot().total_minutes != through {
            let day_boundary = next_day_boundary(self.clock);
            let minute = self.next_travel_event().into_iter().chain(day_boundary)
                .chain(self.next_territorial_minute())
                .chain(self.next_character_action_minute())
                .chain(self.next_historical_boundary())
                .min().map_or(through, |event| event.min(through));
            let mut boundary = self.clock;
            boundary.advance_minutes(minute - boundary.snapshot().total_minutes)?;
            if minute != self.clock.snapshot().total_minutes {
                boundary = boundary.minute_boundary();
            }
            if Some(minute) != day_boundary {
                self.clock = boundary;
                self.transport.advance(minute);
                self.settle_transport_arrivals(minute)?;
                self.advance_commute(minute);
            } else {
                self.settle_day(boundary, managed_population)?;
            }
            self.settle_character_actions()?;
            self.apply_scheduled_territorial_orders();
            self.settle_historical_events()?;
            if Some(minute) == day_boundary {
                // A landing can start a battle before the army settlement.
                // Stop at that exact boundary, including its subminute clock.
                let already_fighting = self.land_battle_in_progress();
                self.advance_navy_day()?;
                self.settle_market_orders()?;
                self.settle_customs()?;
                self.advance_enterprise_construction_day()?;
                self.review_ai_day()?;
                self.service_government_debt()?;
                self.service_private_credit()?;
                self.plan_household_orders()?;
                self.settle_organization_employment()?;
                self.advance_army_day()?;
                self.inspect_dynamic_crises()?;
                if !already_fighting && self.land_battle_in_progress() {
                    // Return at contact. The next host tick uses the battle clock.
                    self.refresh_administrative_markets();
                    return Ok(());
                }
            }
        }
        self.clock = target;
        self.refresh_administrative_markets();
        Ok(())
    }

    fn settle_day(&mut self, boundary: GameClock, managed_population: &BTreeMap<String, u64>) -> io::Result<()> {
        // Recruiting invalidates catchments; opening registrations can also
        // outdate an existing population snapshot. Refresh once before the first
        // day's counter/livelihood batch, instead of rebuilding per buyer.
        if self.administrative_market_book.is_none()
            || self.macro_economy.last_settlement_hour() == 0 {
            self.refresh_administrative_markets();
        }
        let minute = boundary.snapshot().total_minutes;
        let day = u32::try_from(boundary.current_day()).map_err(|_| invalid("unsupported formal character date"))?;
        #[cfg(test)]
        let mut measure = day_measurement::start();
        let work = self.work.booked_workers().map(|person| {
            let job = self.work.contract(&self.work_opening, person).expect("booking has a live contract");
            (person.clone(), job.id.clone())
        }).collect::<BTreeMap<_, _>>();
        let period = self.activities.work_injury_interval;
        let injury = (self.opening_language().is_some() && work.contains_key(&self.player)
            && day.wrapping_mul(17).wrapping_add(9) % period == 0)
            .then_some((self.activities.work_injury_damage, self.activities.work_injury_permanent_loss));
        let booking = self.scheduled_activity();
        let lesson = if booking == Some(PersonalActivity::Lesson) {
            self.opening_language().map(|language| (language, self.activities.lesson_effort,
                format!("reading-room:{}:{day}", self.player().place_id)))
        } else { None };
        for worker in self.work.booked_workers() {
            let job = self.work.contract(&self.work_opening, worker).expect("booking has a live contract");
            self.wages.record_shift(worker, job, i64::from(day), &self.ledger)?;
        }
        // A market employer owns its clearing cash and reserve float. Supplier
        // redemption must not make that same employer appear insolvent.
        self.macro_economy.fund_market_payroll(&mut self.ledger, &self.wages, boundary)?;
        self.wages.settle_due(&mut self.ledger, boundary, |_| false)?;
        #[cfg(test)]
        day_measurement::mark(&mut measure, 0);
        self.enterprises.settle(&self.enterprise_opening, &self.wages, i64::from(day));
        self.settle_counter_orders(boundary)?;
        self.settle_organization_activity(boundary)?;
        #[cfg(test)]
        day_measurement::mark(&mut measure, 1);
        // Succession can materialize a deputy; include that person in all of
        // the day's livelihood and recovery facts before advancing characters.
        self.prepare_will_circle()?;
        let (mut nutrition_by_person, settled_meal_purchases) =
            self.settle_named_livelihood(day, minute, self.activities.meal_milli_for_recovery);
        #[cfg(test)]
        day_measurement::mark(&mut measure, 2);
        if self.player_day.food_milli > 0 {
            nutrition_by_person.insert(self.player.clone(), 1000);
        }
        // A completed or cancelled action still occupied part of this day.
        // Aggregate once for the roster rather than scanning history per person.
        let mut action_minutes = BTreeMap::<String, i64>::new();
        for action in self.character_action_records() {
            let start = action.start_minute.max(minute - MINUTES_PER_DAY);
            let end = action.completed_minute.unwrap_or(action.end_minute).min(minute);
            if end > start {
                *action_minutes.entry(action.actor.clone()).or_default() += end - start;
            }
        }
        // Settle civilians' uncommitted time as rest from this day's actual
        // schedule. Travel and active service have no civilian rest allocation.
        // The current host has no treatment action, so care is known to be zero,
        // rather than missing (which would suppress even food/rest recovery).
        let rest_by_person = self.identities.keys().map(|person| {
            let rest = if self.population.unit_for_person(person).is_none()
                || self.service.named_target(person).is_some() || self.current_place(person).is_none()
            {
                0
            } else {
                let work_minutes = work.get(person).and_then(|_| self.work.contract(&self.work_opening, person))
                    .map_or(0, |job| job.hours * super::MINUTES_PER_HOUR);
                let lesson_minutes = if person == &self.player && lesson.is_some() {
                    self.activities.lesson_hours * super::MINUTES_PER_HOUR
                } else { 0 };
                let committed_action = action_minutes.get(person).copied().unwrap_or(0);
                ((MINUTES_PER_DAY - work_minutes - lesson_minutes - committed_action).clamp(0, MINUTES_PER_DAY)
                    * 1000 / MINUTES_PER_DAY) as u16
            };
            (person.clone(), rest)
        }).collect();
        let medical_care_by_person = self.identities.keys().map(|person| (person.clone(), 0)).collect();
        let activity = DayActivity {
            work, lesson, injury,
            nutrition: None,
            nutrition_by_person,
            rest_by_person,
            medical_care_by_person,
            settled_meal_purchases,
        };
        let character = formal_character::advance_opening_day(
            &self.player, &self.identities, day, &self.character, activity,
        ).map_err(io::Error::other)?;
        for death in &character.deaths {
            self.settle_person_death(&death.person_id, minute)?;
        }
        #[cfg(test)]
        day_measurement::mark(&mut measure, 3);
        // Midnight migrations affect the new day's demand. The market closes
        // its previous import window before posting midnight cargo deliveries.
        self.transport.advance(minute);
        self.settle_background_migrations(minute)?;
        let managed = self.managed_residents(managed_population)?;
        let mut local = self.local_economic_inputs(&managed);
        let since = self.macro_economy.last_settlement_hour()
            .checked_mul(crate::formal_clock::MINUTES_PER_HOUR)
            .ok_or_else(|| invalid("investment demand interval exceeds world clock"))?;
        let paid_orders = self.paid_investment_orders(since, minute)?;
        self.macro_economy.set_paid_investment_orders(paid_orders);
        // Cargo completing at this midnight and redeemed sales receipts must
        // be available to the same shift as existing local stocks.
        self.settle_earned_transport_services(minute)?;
        let first_arrival = self.macro_economy.prepare_daily_settlement(
            boundary, self.population.totals(), &managed, &mut self.transport, &mut self.ledger)?;
        self.settle_industrial_plants(boundary,&mut local)?;
        self.macro_economy.finish_daily_settlement(boundary, &local);
        self.assess_arrivals(first_arrival)?;
        if boundary.current_day() % 30 == 0 {
            self.settle_population_month(boundary, managed_population, &local)?;
        }
        #[cfg(test)]
        day_measurement::mark(&mut measure, 4);
        self.work.complete();
        self.character = character;
        if booking == Some(PersonalActivity::ReadNotice) && self.player_alive() {
            self.player_day.last_read_notice = Some(minute);
        }
        self.player_day.booking = None;
        self.player_day.food_milli = 0;
        self.settle_research_day(boundary);
        self.clock = boundary;
        self.recover_character_exposure();
        self.settle_will_succession()?;
        self.expire_diplomacy_day();
        self.settle_transport_arrivals(minute)?;
        self.advance_commute(minute);
        self.review_background_migration(managed_population);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_person_death(&mut self, person: &str, minute: i64) -> io::Result<()> {
        self.stop_character_actions_on_death(person, minute)?;
        self.population.record_death(person, minute)?;
        self.identities.get_mut(person).expect("registered resident").record_death();
        self.work.forget_actor(person);
        self.stop_transport_on_death(person);
        self.homes.remove(person);
        self.households.leave(person);
        self.service.release_named(person);
        Ok(())
    }

    fn settle_transport_arrivals(&mut self, minute: i64) -> io::Result<()> {
        self.settle_passenger()?;
        self.settle_named_passengers()?;
        self.settle_freight()?;
        let first_arrival = self.macro_economy.last_arrivals().len();
        self.settle_earned_transport_services(minute)?;
        self.macro_economy.settle_transport(&mut self.transport, &mut self.ledger, minute)?;
        self.assess_arrivals(first_arrival)?;
        self.settle_background_migrations(minute)
    }

    fn managed_residents(&self, external: &BTreeMap<String, u64>) -> io::Result<BTreeMap<String, u64>> {
        let mut managed = external.clone();
        for (unit, &named) in self.population.named_counts() {
            if !self.population.totals().contains_key(unit) { continue; }
            let count = managed.entry(unit.clone()).or_default();
            *count = count.checked_add(named).ok_or_else(|| invalid("invalid managed population"))?;
        }
        Ok(managed)
    }
}

#[cfg(test)]
pub(super) mod day_measurement {
    use std::{cell::Cell, time::Instant};

    thread_local! {
        static TOTALS: Cell<Option<[u128; 5]>> = const { Cell::new(None) };
    }

    pub(in crate::formal_bootstrap) fn enable() { TOTALS.set(Some([0; 5])); }

    pub(super) fn start() -> Option<Instant> {
        TOTALS.get().map(|_| Instant::now())
    }

    pub(super) fn mark(measure: &mut Option<Instant>, stage: usize) {
        if let Some(previous) = measure {
            let now = Instant::now();
            let mut totals = TOTALS.get().expect("measurement is active");
            totals[stage] += now.duration_since(*previous).as_micros();
            TOTALS.set(Some(totals));
            *previous = now;
        }
    }

    pub(in crate::formal_bootstrap) fn take() -> [u128; 5] { TOTALS.take().expect("measurement is active") }
}

#[cfg(test)]
mod midnight_delivery_tests {
    use super::*;
    use crate::formal_bootstrap::{
        bulk_trade::tests::three_continent_bootstrap, headless::Measurements,
    };
    use crate::transport::{operations::Traffic, ModeSet};
    use std::sync::Arc;

    // Read the existing production gates; this does not quote a different
    // recipe, post an order, pay a wage or consume any of the delivered fuel.
    fn industrial_shift_diagnostic(world: &InitialWorld,
        plant: &crate::formal_enterprise::IndustrialPlant, center: &str) -> serde_json::Value
    {
        use serde_json::json;
        let node = &world.macro_economy.local[center];
        let prior = world.industrial_plants().find(|(p, _)| p.firm() == plant.firm()).unwrap().1;
        let site = world.private_credit().sites.get(&plant.organization());
        let operator = site.map_or_else(|| plant.organization(), |state| state.operator.clone());
        let crew = world.macro_economy.industrial_crew_per_batch(plant,
            world.catchment_productivity(&plant.polity, center),
            world.dynamic_crises.industry_bonus(&operator));
        let wage_bp = world.dynamic_crises.wage_bp(plant.district_id, world.clock.current_day());
        let wage = world.macro_economy.industrial_wage_bill(plant, crew, wage_bp);
        let value = |rows: &BTreeMap<String, i64>| rows.iter()
            .map(|(good, quantity)| node.goods[good].price_centimes as f64 * *quantity as f64 / 1000.)
            .sum::<f64>();
        let inputs = plant.inputs.iter().map(|(good, quantity)| (good, json!({
            "required_milli": quantity, "plant_owned_milli": plant.remaining_material_milli(good, prior),
            "market": node.goods.get(good), "input_orders": node.input_orders.get(good)})))
            .collect::<BTreeMap<_, _>>();
        let outputs = plant.outputs.iter().map(|(good, quantity)| (good, json!({
            "batch_milli": quantity, "market": node.goods.get(good),
            "input_orders": node.input_orders.get(good), "export_bids": node.export_bids.get(good),
            "paid_orders": world.macro_economy.paid_investment_order_at(center, good)})))
            .collect::<BTreeMap<_, _>>();
        let opportunity = world.industrial_opportunity(plant).map(|signal| json!({
            "margin": signal.margin, "needs_replenishment": signal.needs_replenishment,
            "can_restart": signal.can_restart, "expansion_feasible": signal.feasible,
            "glut": signal.glut, "gap": signal.gap}));
        let population = world.administrative_market_book().and_then(|book| book.nodes.get(center))
            .map(|market| json!({"residents": market.population.residents,
                "annual_civilian_labor_hours": market.population.annual_civilian_labor_hours}));
        json!({"minute": world.clock.snapshot().total_minutes, "firm": plant.firm(), "center": center,
            "prior_batches": prior, "daily_batches": world.enterprises.industry_daily_batches.get(&plant.firm()),
            "stopped": world.enterprises.stopped.contains(&plant.firm()),
            "credit_status": site.map(|state| state.status),
            "contested": world.administration().get(plant.district_id).is_some_and(|state| state.contested),
            "strike": world.dynamic_crises.strikes(plant.district_id, world.clock.current_day()),
            "capacity": plant.daily_capacity, "crew_per_batch": crew, "wage_bp": wage_bp,
            "wage_per_batch": wage, "revenue_per_batch": value(&plant.outputs),
            "materials_per_batch": value(&plant.inputs),
            "producer_cash": node.producer_cash, "worked_hours": node.worked_hours,
            "population": population, "inputs": inputs, "outputs": outputs, "opportunity": opportunity})
    }

    #[test]
    fn paid_midnight_coke_arrival_supplies_the_same_industrial_shift_once() {
        let mut bootstrap = three_continent_bootstrap();
        // Deplete this registered plant's owned coke only; retain its actual
        // opening pig iron and limestone. One commissioned batch isolates the
        // arrival/production boundary without inventing another material supply.
        let opening = Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap();
        let plant = opening.industry.get_mut("firm:fried_krupp").unwrap();
        let mut definition = serde_json::to_value(&*plant).unwrap();
        definition["opening_stock_milli"].as_object_mut().unwrap().remove("coke");
        *plant = serde_json::from_value(definition).unwrap();
        plant.daily_capacity = 1;
        let plant = plant.clone();
        let mut world = bootstrap.create("german_empire").unwrap();
        let source = world.stock_center("british_isles_1900", "place:london");
        let destination = world.credit_center(&plant).unwrap();
        // Use the same inventory endpoint rule as native bulk orders: a city
        // catchment uses its registered place; an aggregate uses its area's
        // actual station. Source-only fixtures need not bind London as a city.
        let from = source.strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node("british_isles_1900")).unwrap().to_owned();
        let to = destination.strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node("german_empire")).unwrap().to_owned();
        let units = plant.inputs["coke"] as f64 / 1000.;
        let slots = world.macro_economy.freight_mass("coke").unwrap().slots(units).unwrap();
        let probe = world.transport.quote_service(&from, &to,
            ModeSet::ALL, slots, 0, Traffic::Trade).unwrap();
        // No reservation has been made yet. Translate the real route's departure
        // so its final physical leg ends exactly on a daily boundary.
        let departure = (MINUTES_PER_DAY - probe.arrival_minute().rem_euclid(MINUTES_PER_DAY))
            .rem_euclid(MINUTES_PER_DAY);
        let plan = world.transport.quote_service(&from, &to,
            ModeSet::ALL, slots, departure, Traffic::Trade).unwrap();
        let arrival = plan.arrival_minute();
        assert_eq!(arrival % MINUTES_PER_DAY, 0);
        assert!(arrival > 0 && arrival <= 7 * MINUTES_PER_DAY);
        let price = world.macro_economy.local[&source].goods["coke"].price_centimes;
        let invoice = (units * price as f64).ceil().max(1.) as i64;
        let source_stock = world.macro_economy.local[&source].goods["coke"].inventory;
        assert!(source_stock >= units, "the real exporting warehouse must own the recipe fuel");
        let measurements = Measurements::new(&world).unwrap();
        world.macro_economy.book_trade("british_isles_1900", "german_empire", "coke",
            units, invoice, plan, Some([from, to]),
            Some([source.clone(), destination.clone()]),
            &mut world.transport, &mut world.ledger, 0).unwrap();
        let shipment = world.macro_economy.shipments().last().unwrap().id.clone();
        assert_eq!(world.macro_economy.local[&source].goods["coke"].inventory,
            source_stock - units);

        world.advance_migrated_domains(arrival - 1, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.snapshot().total_minutes, arrival - 1);
        assert!(world.macro_economy.shipments().iter().any(|s| s.id == shipment));
        // The wholesaler has no coke left just before the ship/rail consignment
        // arrives. Its other physical inputs and existing till fund the order.
        world.macro_economy.set_test_local_inventory(&destination, "coke", 0.);
        let completed = world.industrial_plants().find(|(p, _)| p.firm() == plant.firm()).unwrap().1;
        for (good, quantity) in &plant.inputs {
            if good != "coke" {
                let owned = plant.remaining_material_milli(good, completed) as f64 / 1000.;
                assert!(owned + world.macro_economy.local[&destination].goods[good].inventory
                    >= *quantity as f64 / 1000., "missing non-coke input {good}");
            }
        }
        // Isolate delivery order from the independent profitability gate. The
        // actual pre-midnight quote in this fixture can leave a steel batch just
        // below break-even once its real crew is paid. An explicit profitable
        // buyer bid and quantity do not create inventory, wages or cash.
        assert_eq!(plant.outputs.len(), 1);
        let crew = world.macro_economy.industrial_crew_per_batch(&plant,
            world.catchment_productivity(&plant.polity, &destination),
            world.dynamic_crises.industry_bonus(&plant.organization()));
        let wage_bp = world.dynamic_crises.wage_bp(plant.district_id, world.clock.current_day());
        let batch_cost = world.macro_economy.industrial_wage_bill(&plant, crew, wage_bp)
            + plant.inputs.iter().map(|(good, quantity)|
                world.macro_economy.local[&destination].goods[good].price_centimes as f64
                    * *quantity as f64 / 1000.).sum::<f64>();
        for (good, quantity) in &plant.outputs {
            let units = *quantity as f64 / 1000.;
            let row = world.macro_economy.local.get_mut(&destination).unwrap().goods.get_mut(good).unwrap();
            row.demanded = row.inventory + units;
            row.price_centimes = row.price_centimes.max((batch_cost * 1.25 / units).ceil() as i64);
            assert!(row.price_centimes as f64 * units > batch_cost,
                "the paid-arrival fixture needs a profitable native production bid");
        }
        let before_midnight = industrial_shift_diagnostic(&world, &plant, &destination);
        let mut restored = bootstrap.restore_native(
            serde_json::from_value(world.snapshot()).unwrap()).unwrap();

        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        restored.advance_headless_day().unwrap();
        assert_eq!(world.enterprises.industry_daily_batches.get(&plant.firm()), Some(&1),
            "midnight imports must be available before the registered plant buys fuel; before: {}; after: {}",
            before_midnight, industrial_shift_diagnostic(&world, &plant, &destination));
        assert_eq!(world.macro_economy.last_arrivals().iter().filter(|s| s.id == shipment).count(), 1);
        assert!(!world.macro_economy.shipments().iter().any(|s| s.id == shipment));
        let buyer = format!("account:market_receipts:{}", world.macro_economy.markets()["german_empire"].id);
        let seller = format!("account:market_receipts:{}", world.macro_economy.markets()["british_isles_1900"].id);
        assert!(world.ledger.has_payment(&format!("goods:{shipment}"), &buyer, &seller,
            invoice, "goods", &shipment));
        world.macro_economy.validate_transport(&world.transport, &world.ledger).unwrap();
        let endpoint = measurements.sample(&world).unwrap();
        assert!(endpoint["consolidated_cash_relative_error"].as_f64().unwrap().abs() < 1e-9);
        assert_eq!(world.ledger.snapshot(), restored.ledger.snapshot());
        assert_eq!(world.enterprises.industry_daily_batches, restored.enterprises.industry_daily_batches);
        assert!(world.macro_economy.markets().iter().all(|(unit, market)|
            market.commodities == restored.macro_economy.markets()[unit].commodities));
        let once = world.snapshot();
        world.advance_migrated_domains(0, &BTreeMap::new()).unwrap();
        assert_eq!(world.snapshot(), once, "closing the same boundary must not repost the delivery");
    }
}
