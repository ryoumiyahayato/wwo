//! The active world's time boundaries and cross-domain settlement order.
use super::{formal_character, invalid, GameClock, InitialWorld, PersonalActivity, MINUTES_PER_DAY};
use crate::formal_character::DayActivity;
use std::{collections::BTreeMap, io};

#[cfg(test)]
#[path = "formal_settlement_tests.rs"]
pub(super) mod settlement_tests;

fn next_day_boundary(clock: GameClock) -> Option<i64> {
    (clock.current_day() + 1).checked_mul(MINUTES_PER_DAY)
}

/// Exactly one owner advances the world. The host retains its last published
/// view and polls for completion without waiting on a lock or a thread join.
pub struct DaySettlement {
    result: std::sync::mpsc::Receiver<(Box<InitialWorld>, io::Result<()>)>,
    pub was_traveling: bool,
}

impl DaySettlement {
    pub fn start(slot: &mut Option<InitialWorld>, minutes: i64) -> io::Result<Self> {
        let world = slot.as_ref().ok_or_else(|| invalid("missing settlement world"))?;
        world.ensure_no_incomplete_day()?;
        let before = world.clock;
        let was_traveling = world.passenger_in_transit();
        let (start, input) = std::sync::mpsc::channel::<Box<InitialWorld>>();
        let (output, result) = std::sync::mpsc::channel();
        // Start before taking ownership so a thread creation failure leaves
        // the old clock and the complete saveable world in the caller's slot.
        std::thread::Builder::new().name("wwo-day-close".into()).spawn(move || {
            let Ok(mut world) = input.recv() else { return };
            let advanced = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                world.advance_migrated_domains(minutes, &BTreeMap::new())
            })).unwrap_or_else(|_| {
                world.pending_day_start = Some(before);
                world.clock = before;
                Err(invalid("日结线程异常，当前状态已隔离，请重新载入存档。"))
            });
            let _ = output.send((world, advanced));
        })?;
        if let Err(error) = start.send(Box::new(slot.take().unwrap())) {
            *slot = Some(*error.0);
            return Err(invalid("日结线程未能接收世界。"));
        }
        Ok(Self { result, was_traveling })
    }

    pub fn poll(&self, slot: &mut Option<InitialWorld>) -> io::Result<bool> {
        match self.result.try_recv() {
            Ok((world, advanced)) => {
                *slot = Some(*world);
                advanced.map(|()| true)
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => Ok(false),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(invalid("日结线程异常退出。")),
        }
    }
}

impl InitialWorld {
    pub fn advance_migrated_domains(
        &mut self,
        minutes: i64,
        managed_population: &BTreeMap<String, u64>,
    ) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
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
        self.ensure_no_incomplete_day()?;
        let result = self.advance_domain_boundaries(target, managed_population);
        if let Err(error) = result {
            if let Some(start) = self.pending_day_start {
                // Other domains may already have posted receipts. Keep this
                // state quarantined; restoring the clock alone is not rollback.
                self.clock = start;
                let mut report = crate::diagnostics::DiagnosticReport::from_error("world.day_settlement", &error);
                report.push(crate::diagnostics::Diagnostic::error("world.day.incomplete", "world", "world.day_settlement",
                    "当日日结未完成，当前状态不可继续推进或保存；请重新载入上一次有效存档。",
                    "部分领域可能已结算，已保留此前时钟并阻止半结算状态覆盖存档。"));
                return Err(io::Error::new(error.kind(), report));
            }
            return Err(error);
        }
        Ok(())
    }

    fn advance_domain_boundaries(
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
                .chain(self.next_negotiation_minute())
                .chain(self.next_historical_boundary())
                .min().map_or(through, |event| event.min(through));
            let mut boundary = self.clock;
            boundary.advance_minutes(minute - boundary.snapshot().total_minutes)?;
            if minute != self.clock.snapshot().total_minutes {
                boundary = boundary.minute_boundary();
            }
            if Some(minute) != day_boundary {
                self.clock = boundary;
                #[cfg(test)] settlement_tests::mark("boundary");
                self.transport.advance(minute);
                #[cfg(test)] settlement_tests::mark("transport.advance");
                self.settle_transport_arrivals(minute)?;
                #[cfg(test)] settlement_tests::mark("settle_background_migrations");
                self.advance_commute(minute);
            } else {
                self.pending_day_start = Some(self.clock);
                self.settle_day(boundary, managed_population)?;
            }
            #[cfg(feature = "baseline-profile")]
            let mut boundary_measure = day_measurement::start_extra();
            self.settle_character_actions()?;
            self.apply_scheduled_territorial_orders();
            #[cfg(test)] settlement_tests::mark("actions_territory");
            self.settle_historical_events()?;
            #[cfg(test)] settlement_tests::mark("settle_historical_events");
            self.settle_due_negotiations()?;
            #[cfg(test)] settlement_tests::mark("settle_due_negotiations");
            #[cfg(feature = "baseline-profile")]
            day_measurement::mark_extra(&mut boundary_measure, 6);
            if Some(minute) == day_boundary {
                // A landing can start a battle before the army settlement.
                // Stop at that exact boundary, including its subminute clock.
                let already_fighting = self.land_battle_in_progress();
                #[cfg(feature = "baseline-profile")]
                let mut daily_measure = day_measurement::start_extra();
                self.advance_navy_day()?;
                #[cfg(test)] settlement_tests::mark("navy");
                self.settle_market_orders()?;
                #[cfg(test)] settlement_tests::mark("place_restock_bids");
                self.settle_trade_arbitrage()?;
                #[cfg(test)] settlement_tests::mark("arbitrage");
                self.settle_customs()?;
                #[cfg(test)] settlement_tests::mark("settle_customs");
                self.advance_enterprise_construction_day()?;
                #[cfg(test)] settlement_tests::mark("customs_build");
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 1);
                self.review_ai_day()?;
                #[cfg(test)] settlement_tests::mark("ai_enterprises");
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 2);
                self.service_government_debt()?;
                #[cfg(test)] settlement_tests::mark("service_government_debt");
                self.service_private_credit()?;
                #[cfg(test)] settlement_tests::mark("credit");
                self.plan_household_orders()?;
                #[cfg(test)] settlement_tests::mark("plan_household_orders");
                self.settle_organization_employment()?;
                #[cfg(test)] settlement_tests::mark("settle_organization_employment");
                self.settle_civic_closes()?;
                #[cfg(test)] settlement_tests::mark("settle_civic_closes");
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 3);
                self.advance_army_day()?;
                #[cfg(test)] settlement_tests::mark("advance_army_day");
                self.inspect_dynamic_crises()?;
                // Newly opened crises carry the signal owner. Reconcile current
                // jurisdiction at the same boundary as native restoration.
                self.refresh_crisis_response_governments();
                #[cfg(test)] settlement_tests::mark("inspect_dynamic_crises");
                // Include post-checkout dispatches and paid orders, only after the day succeeds.
                self.macro_economy.close_trade_day(boundary.current_day());
                #[cfg(test)] settlement_tests::mark("close_trade_day");
                self.population.close_population_history(boundary.current_day())?;
                let merged = self.population.fold_oldest(boundary.current_date().year);
                if !merged.is_empty() {
                    self.service.merge_cohorts(&merged);
                    self.migration.merge_cohorts(&merged);
                }
                #[cfg(test)]
                let before = self.ledger.cash_conservation();
                self.close_receipts(minute)?;
                #[cfg(test)]
                {
                    assert_eq!(before.0 - before.1, 0, "cash before close at {minute}");
                    assert_eq!(before, self.ledger.cash_conservation(), "cash after close at {minute}");
                }
                self.pending_day_start = None;
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 4);
                if !already_fighting && self.land_battle_in_progress() {
                    // Return at contact. The next host tick uses the battle clock.
                    #[cfg(feature = "baseline-profile")]
                    let mut refresh_measure = day_measurement::start_extra();
                    self.refresh_administrative_markets();
                    #[cfg(feature = "baseline-profile")]
                    day_measurement::mark_extra(&mut refresh_measure, 5);
                    return Ok(());
                }
            }
        }
        self.clock = target;
        #[cfg(feature = "baseline-profile")]
        let mut refresh_measure = day_measurement::start_extra();
        self.refresh_administrative_markets();
        #[cfg(test)] settlement_tests::mark("refresh");
        #[cfg(feature = "baseline-profile")]
        day_measurement::mark_extra(&mut refresh_measure, 5);
        Ok(())
    }

    fn settle_day(&mut self, boundary: GameClock, managed_population: &BTreeMap<String, u64>) -> io::Result<()> {
        // Recruiting invalidates catchments; opening registrations can also
        // outdate an existing population snapshot. Refresh once before the first
        // day's counter/livelihood batch, instead of rebuilding per buyer.
        if self.administrative_market_book.is_none()
            || self.macro_economy.last_settlement_hour() == 0 {
            #[cfg(feature = "baseline-profile")]
            let mut refresh_measure = day_measurement::start_extra();
            self.refresh_administrative_markets();
            #[cfg(feature = "baseline-profile")]
            day_measurement::mark_extra(&mut refresh_measure, 5);
        }
        let minute = boundary.snapshot().total_minutes;
        let day = u32::try_from(boundary.current_day()).map_err(|_| invalid("unsupported formal character date"))?;
        #[cfg(any(test, feature = "baseline-profile"))]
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
            self.lesson_language().map(|language| (language, self.activities.lesson_effort,
                format!("reading-room:{}:{day}", self.player().place_id)))
        } else { None };
        for worker in self.work.booked_workers() {
            let job = self.work.contract(&self.work_opening, worker).expect("booking has a live contract");
            self.wages.record_shift(worker, job, i64::from(day), &self.ledger)?;
        }
        self.wages.settle_due(&mut self.ledger, boundary, |_| false)?;
        #[cfg(test)] settlement_tests::mark("prep_wages");
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 0);
        self.enterprises.settle(&self.enterprise_opening, &self.wages, i64::from(day));
        self.settle_counter_orders(boundary)?;
        #[cfg(test)] settlement_tests::mark("settle_counter_orders");
        self.settle_organization_activity(boundary)?;
        #[cfg(test)] settlement_tests::mark("firms_org");
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 1);
        // Succession can materialize a deputy; include that person in all of
        // the day's livelihood and recovery facts before advancing characters.
        self.prepare_will_circle()?;
        self.settle_official_support(minute)?;
        #[cfg(test)] settlement_tests::mark("support");
        let (mut nutrition_by_person, settled_meal_purchases) =
            self.settle_named_livelihood(day, minute, self.activities.meal_milli_for_recovery);
        #[cfg(test)] settlement_tests::mark("livelihood");
        #[cfg(any(test, feature = "baseline-profile"))]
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
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 3);
        #[cfg(test)] settlement_tests::mark("people");
        // Midnight migrations affect the new day's demand. The market closes
        // its previous import window before posting midnight cargo deliveries.
        self.transport.advance(minute);
        #[cfg(test)] settlement_tests::mark("midnight_transport");
        self.settle_background_migrations(minute)?;
        let managed = self.managed_residents(managed_population)?;
        // Freight already at the midnight boundary and receipts already paid
        // by customers must be available to the shift that starts here.
        let first_arrival = self.macro_economy.begin_settlement(
            boundary, self.population.totals(), &managed, &mut self.transport, &mut self.ledger,
        )?;
        #[cfg(test)] settlement_tests::mark("begin_settlement");
        let mut local = self.local_economic_inputs(&managed);
        #[cfg(test)] settlement_tests::mark("local_economic_inputs");
        self.observe_replacement_costs();
        #[cfg(test)] settlement_tests::mark("arrivals_inputs");
        self.settle_factory_shifts(boundary, &mut local)?;
        #[cfg(test)] settlement_tests::mark("service_factory_assets");
        self.macro_economy.finish_resident_settlement(boundary, &local, &mut self.ledger)?;
        #[cfg(test)] settlement_tests::mark("residents");
        self.assess_arrivals(first_arrival)?;
        self.settle_population_day(boundary, managed_population, &local)?;
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 4);
        #[cfg(test)] settlement_tests::mark("settle_population_day");
        #[cfg(feature = "baseline-profile")]
        let mut tail_measure = day_measurement::start_extra();
        self.work.complete();
        self.character = character;
        if booking == Some(PersonalActivity::ReadNotice) && self.player_alive() {
            self.player_day.last_read_notice = Some(minute);
        }
        self.player_day.booking = None;
        self.player_day.food_milli = 0;
        self.settle_research_day(boundary);
        #[cfg(test)] settlement_tests::mark("settle_research_day");
        self.clock = boundary;
        self.recover_character_exposure();
        self.settle_will_succession()?;
        self.expire_diplomacy_day();
        #[cfg(test)] settlement_tests::mark("research_succession");
        self.settle_transport_arrivals(minute)?;
        self.advance_commute(minute);
        self.review_background_migration(managed_population);
        #[cfg(test)] settlement_tests::mark("review_background_migration");
        #[cfg(feature = "baseline-profile")]
        day_measurement::mark_extra(&mut tail_measure, 0);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_person_death(&mut self, person: &str, minute: i64) -> io::Result<()> {
        self.stop_character_actions_on_death(person, minute)?;
        self.population.record_death(person, minute)?;
        self.identities.get_mut(person).expect("registered resident").record_death();
        self.vacate_government_offices(person, minute);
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
        #[cfg(test)] settlement_tests::mark("passengers");
        self.settle_freight()?;
        let first_arrival = self.macro_economy.last_arrivals().len();
        #[cfg(test)] settlement_tests::mark("settle_freight");
        self.macro_economy.settle_transport(&mut self.transport, &mut self.ledger, minute)?;
        #[cfg(test)] settlement_tests::mark("settle_transport");
        self.assess_arrivals(first_arrival)?;
        #[cfg(test)] settlement_tests::mark("assess_arrivals");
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

#[cfg(any(test, feature = "baseline-profile"))]
pub(super) mod day_measurement {
    use std::{cell::Cell, time::Instant};

    thread_local! {
        static TOTALS: Cell<Option<[u128; 5]>> = const { Cell::new(None) };
        #[cfg(feature = "baseline-profile")]
        static EXTRA_TOTALS: Cell<[u128; 7]> = const { Cell::new([0; 7]) };
    }

    pub(in crate::formal_bootstrap) fn enable() {
        TOTALS.set(Some([0; 5]));
        #[cfg(feature = "baseline-profile")]
        EXTRA_TOTALS.set([0; 7]);
    }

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

    #[cfg(feature = "baseline-profile")]
    pub(super) fn start_extra() -> Option<Instant> { start() }

    #[cfg(feature = "baseline-profile")]
    pub(super) fn mark_extra(measure: &mut Option<Instant>, stage: usize) {
        if let Some(previous) = measure {
            let now = Instant::now();
            let mut totals = EXTRA_TOTALS.get();
            totals[stage] += now.duration_since(*previous).as_micros();
            EXTRA_TOTALS.set(totals);
            *previous = now;
        }
    }

    /// Extra, nonoverlapping microsecond buckets: day tail; navy/orders/construction;
    /// AI review; finance/households/employment; army/crises; administrative refresh;
    /// boundary actions/events. The original five-bucket test API stays unchanged.
    #[cfg(feature = "baseline-profile")]
    pub(in crate::formal_bootstrap) fn take_extra() -> [u128; 7] { EXTRA_TOTALS.take() }
}

#[cfg(test)]
mod wholesale_reserve_tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use crate::formal_macro::{WholesaleReserveAudit, PRICE_SCALE};

    const UNIT: &str = "united_states_1900";

    // The native snapshot/restore path is crate-private. Run the real headless
    // day loop and reconcile both the local window and the entire day.
    fn advance(world: &mut InitialWorld) -> (WholesaleReserveAudit, i64, f64, i64) {
        let day = world.clock().current_day() + 1;
        let market = &world.macro_economy().markets()[UNIT];
        let opening = market.gold_reserve_units;
        let mut cash = world.ledger().default_account(&market.id).map_or(0, |a| a.cash);
        let last = world.ledger().personal_receipts(&market.id).next().map(|r| r.id.to_owned());

        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock().current_day(), day);
        let market = &world.macro_economy().markets()[UNIT];
        let audit = market.wholesale_reserve_audit.unwrap();
        assert_eq!(audit.opening + audit.inflow - audit.rebate - audit.working_capital, audit.closing);
        assert!(audit.inflow > 0);

        let ledger = world.ledger();
        let mut converted = 0;
        let prefix = format!("reserve_conversion:{}:", market.id);
        for row in ledger.personal_receipts(&market.id).take_while(|r| Some(r.id) != last.as_deref()) {
            cash += if row.incoming { row.amount } else { -row.amount };
            if row.incoming && row.kind == "reserve_conversion" {
                // Goods and plant invoices convert producer cash, not gold.
                let source = row.id.strip_prefix(&prefix).unwrap();
                if !source.starts_with("goods:formal_shipment:") && !source.starts_with("plant:") {
                    converted += row.amount;
                }
            }
        }
        assert_eq!(cash, ledger.default_account(&market.id).unwrap().cash);
        let (total, budget) = ledger.cash_conservation();
        assert_eq!(total, budget);
        let closing = market.gold_reserve_units;
        assert_eq!(WholesaleReserveAudit::ticks(opening) + audit.inflow - audit.rebate
            - audit.working_capital - i128::from(converted) * i128::from(PRICE_SCALE),
            WholesaleReserveAudit::ticks(closing), "{UNIT} day {day}");
        println!("{UNIT} day={day} {audit:?} day_open={opening} converted={converted} day_close={closing} cash={cash}");
        (audit, converted, closing, cash)
    }

    #[test]
    fn wholesale_reserve_replays_daily_market_settlements() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("qing_empire").unwrap();
        let first = advance(&mut world);
        assert!(first.0.rebate > 0 && first.1 > 0);

        // Opening inventories normally cover several days. Concentrate one
        // catchment's till and stock in a peer to exercise a genuine shortfall
        // on replay without changing market-wide stock, cash or reserves.
        let local = &mut world.macro_economy.local;
        let mut centers = local.values_mut().filter(|n| n.unit == UNIT && n.residents_served > 0.);
        let peer = centers.next().unwrap();
        let short = centers.max_by(|a, b| a.residents_served.total_cmp(&b.residents_served)).unwrap();
        peer.producer_cash += std::mem::take(&mut short.producer_cash);
        for (id, row) in &mut short.goods {
            peer.goods.get_mut(id).unwrap().inventory += std::mem::take(&mut row.inventory);
        }

        let saved = world.snapshot();
        let second = advance(&mut world);
        assert!(second.0.working_capital > 0);
        let third = advance(&mut world);
        drop(world);
        let mut restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        assert_eq!(restored.macro_economy().markets()[UNIT].gold_reserve_units, first.2);
        assert_eq!(advance(&mut restored), second);
        assert_eq!(advance(&mut restored), third);
    }
}
