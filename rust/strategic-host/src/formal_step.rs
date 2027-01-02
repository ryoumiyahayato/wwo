//! The active world's time boundaries and cross-domain settlement order.
use super::{formal_character, invalid, GameClock, InitialWorld, PersonalActivity, MINUTES_PER_DAY};
use crate::formal_character::DayActivity;
use std::{collections::{BTreeMap, BTreeSet}, io};

#[cfg(test)]
#[path = "formal_settlement_tests.rs"]
pub(super) mod settlement_tests;

fn next_day_boundary(clock: GameClock) -> Option<i64> {
    clock.current_day().checked_add(1)?.checked_mul(MINUTES_PER_DAY)
}

use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

#[derive(Default)]
struct Stop {
    requested: AtomicBool,
    discard: AtomicBool,
    finished: AtomicBool,
}

// Drop the reply sender before waking the host, including on early return
// or unwind. A notified receiver must see either a packet or disconnection.
struct Completion {
    stop: Arc<Stop>,
    wake: Option<Box<dyn FnOnce() + Send>>,
}

impl Drop for Completion {
    fn drop(&mut self) {
        self.stop.finished.store(true, Ordering::Release);
        if let Some(wake) = self.wake.take() { wake(); }
    }
}

thread_local! {
    // Sum repeated retail reads on the settlement owner only. This overlaps the
    // enclosing stage and never moves its clock.
    static RETAIL: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    static PROBES: std::cell::Cell<[std::time::Duration; 4]> = const { std::cell::Cell::new([std::time::Duration::ZERO; 4]) };
    static PHASE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("advance.clock") };
    static CONTROL: std::cell::RefCell<Option<Arc<Stop>>> = const { std::cell::RefCell::new(None) };
    static TIMING: std::cell::Cell<Option<(i64, std::time::Instant)>> = const { std::cell::Cell::new(None) };
}

// Enter before the call: a returned error or an unwind must identify the
// failing operation, not the last timing mark that successfully finished.
macro_rules! phase {
    ($stage:literal, $operation:expr) => {{
        PHASE.set($stage);
        $operation
    }};
}

// Child elapsed times overlap their legacy parent mark. Never move its cursor.
// A failing `?` in the body exits settlement before a completion event is sent.
macro_rules! timed_detail {
    ($name:literal, $body:block) => {{
        let timer = TIMING.get().map(|(minute, _)| (minute, std::time::Instant::now()));
        $body
        if let Some((minute, start)) = timer {
            crate::runtime_perf::stage(minute, $name, start.elapsed());
        }
    }};
}

fn stage_error(error: io::Error, minute: i64, incomplete: bool) -> io::Error {
    let stage = PHASE.get();
    let mut report = crate::diagnostics::DiagnosticReport::from_error(stage, &error);
    let (code, impact) = if incomplete {
        ("world.day.incomplete", "本次结算未完成，当前状态不可继续推进或保存；请重新载入上一次有效存档。")
    } else {
        ("world.read.failed", "本次读取未完成；已结算的世界状态未回滚。")
    };
    report.push(crate::diagnostics::Diagnostic::error(code, "world", stage, impact,
        format!("游戏分钟 {minute}，阶段 {stage}。")));
    io::Error::new(error.kind(), report)
}

// Preserve the live stack while the player decides whether to save. Never
// expose or serialize a partially committed batch. Only the worker parks.
pub(super) fn checkpoint() -> io::Result<()> {
    CONTROL.with_borrow(|control| {
        if let Some(stop) = control {
            while stop.requested.load(Ordering::Acquire) {
                if stop.discard.load(Ordering::Acquire) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "session closed"));
                }
                std::thread::park();
            }
        }
        Ok(())
    })
}

/// An interval within a parent stage, without moving the settlement cursor.
pub(super) fn detail_since(stage: &'static str, start: std::time::Instant) {
    if let Some((minute, _)) = TIMING.get() {
        let elapsed = start.elapsed();
        if elapsed >= std::time::Duration::from_millis(1) {
            crate::runtime_perf::stage(minute, stage, elapsed);
        }
    }
}

pub(super) fn observe_retail<T>(read: impl FnOnce() -> T) -> T {
    if TIMING.get().is_none() { return read(); }
    let start = std::time::Instant::now();
    let value = read();
    RETAIL.set(RETAIL.get() + start.elapsed());
    value
}

#[derive(Clone, Copy)]
pub(super) enum Probe { Policy, Premium, Station, Bunkers }

pub(super) fn observe_probe<T>(kind: Probe, read: impl FnOnce() -> T) -> T {
    if TIMING.get().is_none() { return read(); }
    let start = std::time::Instant::now();
    let value = read();
    let mut probes = PROBES.get();
    probes[kind as usize] += start.elapsed();
    PROBES.set(probes);
    value
}

pub(super) fn detail_elapsed(stage: &'static str, elapsed: std::time::Duration) {
    if let Some((minute, _)) = TIMING.get() {
        if elapsed >= std::time::Duration::from_millis(1) {
            crate::runtime_perf::stage(minute, stage, elapsed);
        }
    }
}

pub(super) fn mark(stage: &'static str) {
    #[cfg(test)] settlement_tests::mark(stage);
    if let Some((minute, start)) = TIMING.get() {
        let now = std::time::Instant::now();
        detail_elapsed("markets.retail", RETAIL.take());
        for (name, elapsed) in ["probe.policy", "probe.premium", "probe.station", "probe.bunkers"]
            .into_iter().zip(PROBES.take()) {
            detail_elapsed(name, elapsed);
        }
        // Most transport boundaries cost microseconds. Keep slow events
        // and every close/preparation stage, plus the per-step total.
        if now - start >= std::time::Duration::from_millis(1) || !matches!(stage,
            "boundary" | "transport.advance" | "passengers" | "settle_freight" |
            "settle_transport" | "assess_arrivals" | "settle_background_migrations" |
            "actions_territory" | "settle_historical_events" | "settle_due_negotiations") {
            crate::runtime_perf::stage(minute, stage, now - start);
        }
        TIMING.set(Some((minute, now)));
    }
}

/// Exactly one owner advances the world. The host retains its last published
/// view until the worker publishes its result and wakes the event loop.
pub struct DaySettlement {
    result: std::sync::mpsc::Receiver<(Box<InitialWorld>, io::Result<()>)>,
    pub was_traveling: bool,
    pub previous_day: i64,
    pub reading: bool,
    stop: Arc<Stop>,
    worker: std::thread::Thread,
}

impl DaySettlement {
    pub fn start(slot: &mut Option<InitialWorld>, minutes: i64) -> io::Result<Self> {
        Self::launch(slot, move |world| world.advance_migrated_domains(minutes, &BTreeMap::new()), None, None, None)
    }

    /// Finish the visible snapshot before publishing ownership back to the host.
    pub fn start_with_view(slot: &mut Option<InitialWorld>,
        advance: impl FnOnce(&mut InitialWorld) -> io::Result<()> + Send + 'static,
        publish: impl FnOnce(&InitialWorld) + Send + 'static,
    ) -> io::Result<Self> {
        Self::launch(slot, advance, None, Some(Box::new(publish)), None)
    }

    pub fn start_with_view_and_wake(slot: &mut Option<InitialWorld>,
        advance: impl FnOnce(&mut InitialWorld) -> io::Result<()> + Send + 'static,
        publish: impl FnOnce(&InitialWorld) + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        Self::launch(slot, advance, None, Some(Box::new(publish)), Some(Box::new(wake)))
    }

    pub fn read(slot: &mut Option<InitialWorld>, read: impl FnOnce(&InitialWorld) + Send + 'static) -> io::Result<Self> {
        Self::launch(slot, |_| Ok(()), Some(Box::new(read)), None, None)
    }

    pub fn read_and_wake(slot: &mut Option<InitialWorld>,
        read: impl FnOnce(&InitialWorld) + Send + 'static, wake: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        Self::launch(slot, |_| Ok(()), Some(Box::new(read)), None, Some(Box::new(wake)))
    }

    pub fn finished(&self) -> bool {
        self.stop.finished.load(Ordering::Acquire)
    }

    pub fn request_close(&self) {
        self.stop.requested.store(true, Ordering::Release);
    }

    pub fn resume(&self) {
        self.stop.requested.store(false, Ordering::Release);
        self.worker.unpark();
    }

    pub fn cancel(&self) {
        self.stop.discard.store(true, Ordering::Release);
        self.request_close();
        self.worker.unpark();
    }

    fn launch(slot: &mut Option<InitialWorld>,
        advance: impl FnOnce(&mut InitialWorld) -> io::Result<()> + Send + 'static,
        read: Option<Box<dyn FnOnce(&InitialWorld) + Send>>,
        publish: Option<Box<dyn FnOnce(&InitialWorld) + Send>>,
        wake: Option<Box<dyn FnOnce() + Send>>,
    ) -> io::Result<Self> {
        let world = slot.as_ref().ok_or_else(|| invalid("missing settlement world"))?;
        world.ensure_no_incomplete_day()?;
        let before = world.clock;
        let was_traveling = world.passenger_in_transit();
        let (start, input) = std::sync::mpsc::channel::<Box<InitialWorld>>();
        let (output, result) = std::sync::mpsc::channel();
        // Start before taking ownership so a thread creation failure leaves
        // the old clock and the complete saveable world in the caller's slot.
        let stop = Arc::new(Stop::default());
        let control = Arc::clone(&stop);
        let reading = read.is_some();
        let worker = std::thread::Builder::new().name("wwo-world-step".into()).spawn(move || {
            let _completion = Completion { stop: Arc::clone(&control), wake };
            let reply = output;
            let Ok(mut world) = input.recv() else { return };
            CONTROL.with_borrow_mut(|slot| *slot = Some(control));
            let start = std::time::Instant::now();
            let minute = before.snapshot().total_minutes;
            TIMING.set(Some((minute, start)));
            let mut mutating = false;
            let advanced = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                checkpoint()?;
                if let Some(read) = read {
                    phase!("read.snapshot", read(&world));
                    crate::runtime_perf::stage(minute, "read_panel", start.elapsed());
                    return Ok(());
                }
                mutating = true;
                phase!("advance.clock", advance(&mut world))?;
                mutating = false;
                if let Some(publish) = publish {
                    checkpoint()?;
                    if !world.administrative_markets_cached() {
                        phase!("publish.market_cache", world.refresh_administrative_markets());
                    }
                    phase!("publish.snapshot", publish(&world));
                }
                Ok(())
            })).unwrap_or_else(|payload| {
                let cause = payload.downcast_ref::<String>().map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("日结线程出现非文本异常");
                let when = world.intraday.boundary_target_minute
                    .unwrap_or_else(|| world.clock.snapshot().total_minutes);
                let error = stage_error(io::Error::other(cause.to_owned()), when, mutating);
                if mutating {
                    let start = *world.pending_day_start.get_or_insert(before);
                    world.clock = start;
                    world.intraday.failure = Some(crate::diagnostics::DiagnosticReport::from_error(PHASE.get(), &error));
                }
                Err(error)
            });
            if !reading { crate::runtime_perf::simulation(minute, start.elapsed()); }
            if checkpoint().is_ok() { let _ = reply.send((world, advanced)); }
        })?.thread().clone();
        if let Err(error) = start.send(Box::new(slot.take().unwrap())) {
            *slot = Some(*error.0);
            return Err(invalid("日结线程未能接收世界。"));
        }
        Ok(Self { result, was_traveling, previous_day: before.current_day(), reading, stop, worker })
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

impl Drop for DaySettlement {
    fn drop(&mut self) { self.cancel(); }
}

// Derived inputs only. Never persist a prospective payment, movement, or
// population change. A mid-day restore can always rebuild a missing entry.
#[derive(Default)]
pub(super) struct Intraday {
    // Exact attempted minute even for non-midnight arrivals. Never serialized.
    pub(super) boundary_target_minute: Option<i64>,
    // Midnight customs refusals also bind policy re-entry during this close.
    pub(super) blocked_kits: BTreeSet<u64>,
    // One terminal failure; never serialize transient diagnostics.
    pub(super) failure: Option<crate::diagnostics::DiagnosticReport>,
    // Immutable terminal-to-edge incidence; availability and ownership are read live.
    pub(super) review_edges: Option<(u64, BTreeMap<String, Vec<String>>)>,
    pub(super) migration_links: Option<(u64, BTreeMap<String, std::collections::BTreeSet<String>>)>,
    pub(super) exposure: Option<super::economic_population::ExposurePlan>,
    pub(super) civic: BTreeMap<crate::administrative::AdminId, [u16; 5]>,
    pub(super) receipts: Option<crate::formal_ledger::Retention>,
    pub(super) wages: Option<(usize, Vec<usize>)>,
    pub(super) wear: BTreeMap<String, (super::ai::asset_depreciation::AssetWear, i64,
        super::ai::asset_depreciation::AssetWear, i64)>,
    pub(super) mineral_labor_spent: BTreeMap<crate::administrative::AdminId, f64>,
}

impl InitialWorld {
    fn prepare_hour(&mut self, hour: i64) -> io::Result<()> {
        checkpoint()?;
        let slot = hour % 24;
        if let Some(book) = &self.administrative_market_book {
            let net = self.transport.network();
            let stations = book.nodes.iter().skip(slot as usize).step_by(24).filter_map(|(key, node)| {
                let place = key.strip_prefix("market:center:").or_else(|| net.area_node(&node.unit))?;
                self.transport.freight_station(place).map(|i| (i, 1))
            }).collect::<Vec<_>>();
            self.transport.prepare_bulk_trees(&stations);
        }
        let origins = self.organizations().filter(|org| org.is_merchant()).skip(slot as usize)
            .step_by(24).map(|org| org.place.clone()).collect::<Vec<_>>();
        self.transport.prepare_merchant_trees(&origins);
        mark("prepare_bulk_trees");
        match slot {
            2 => { self.prepare_migration_links(); mark("prepare_migration_links"); }
            4 => {
                let mut midnight = self.clock;
                midnight.advance_minutes(next_day_boundary(self.clock).unwrap() - self.clock.snapshot().total_minutes)?;
                self.prepare_exposure(midnight.minute_boundary());
                mark("prepare_population_exposure");
            }
            8 => { self.prepare_factory_wear(); mark("prepare_factory_wear"); }
            12 => { self.prepare_crisis_baselines(); mark("prepare_crisis_baselines"); }
            16 => { self.transport.prepare_fleet_limits(); mark("prepare_fleet_limits"); }
            19 => {
                self.population.prepare_population_pruning(hour / 24 + 1)?;
                mark("prepare_population_pruning");
            }
            20 => {
                self.intraday.wages = Some(self.ledger.wage_candidates());
                mark("prepare_wage_dependencies");
            }
            21 => {
                self.intraday.receipts = Some(self.ledger.prepare_receipt_history((hour / 24 + 1) * MINUTES_PER_DAY));
                mark("prepare_receipt_history");
            }
            22 => {
                let live = self.intraday.receipts.get_or_insert_with(Default::default);
                self.ledger.prepare_expired_batches((hour / 24 + 1) * MINUTES_PER_DAY, live);
                mark("prepare_expired_batches");
            }
            _ => {}
        }
        Ok(())
    }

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
                let minute = self.intraday.boundary_target_minute.unwrap_or(start.snapshot().total_minutes);
                let error = stage_error(error, minute, true);
                self.intraday.failure = Some(crate::diagnostics::DiagnosticReport::from_error(PHASE.get(), &error));
                self.clock = start;
                return Err(error);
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
        if target.fixed_steps_since(self.clock) < 0 {
            return Err(invalid("formal settlement cannot move the clock backwards"));
        }
        // Outstanding rail splits already have a paid booking. Complete that exact
        // obligation before clocks, arrivals or new bookings move; never buy a second ticket.
        let now = self.clock.snapshot().total_minutes;
        self.pending_day_start = Some(self.clock);
        self.intraday.boundary_target_minute = Some(now);
        self.resume_migration_rail_fares(now)?;
        self.pending_day_start = None;
        self.intraday.boundary_target_minute = None;
        let crossed_day = target.current_day() != self.clock.current_day();
        if crossed_day {
            phase!("check_responsibility", self.macro_economy.check_responsibility(self.population.totals(), &self.managed_residents(managed_population)?))?;
        }
        let through = target.snapshot().total_minutes;
        self.open_historical_events();
        self.initialize_crisis_technology();
        while self.clock.snapshot().total_minutes != through {
            checkpoint()?;
            let day_boundary = next_day_boundary(self.clock);
            let dock_start = day_boundary.map(|end| end - super::MINUTES_PER_HOUR)
                .filter(|start| *start > self.clock.snapshot().total_minutes);
            let minute = self.next_travel_event().into_iter().chain(day_boundary)
                .chain(dock_start)
                .chain(self.next_territorial_minute())
                .chain(self.next_character_action_minute())
                .chain(self.next_negotiation_minute())
                .chain(self.next_telegraph_minute())
                .chain(self.next_inquiry_minute())
                .chain(self.next_phone_call())
                .chain(self.next_runner_minute())
                .chain(self.next_air_watch_minute())
                .chain(self.next_coastal_minute())
                .chain(self.next_historical_boundary())
                .min().map_or(through, |event| event.min(through));
            // Visit every hour in [start, end), including fast-forward and
            // irregular transport boundaries, without inventing a clock event.
            let first = (self.clock.snapshot().total_minutes + 59) / 60;
            for hour in first..(minute + 59) / 60 { self.prepare_hour(hour)?; }
            let mut boundary = self.clock;
            boundary.advance_minutes(minute - boundary.snapshot().total_minutes)?;
            if minute != self.clock.snapshot().total_minutes {
                boundary = boundary.minute_boundary();
            }
            let daily = Some(minute) == day_boundary;
            let close = daily.then(std::time::Instant::now);
            let mut milestone_facts = Vec::new();
            let productive_inputs = if daily {
                // Reject a stale macro close before enabling incomplete-day quarantine.
                if self.macro_economy.last_settlement_hour()
                    .checked_add(MINUTES_PER_DAY / super::MINUTES_PER_HOUR)
                    != Some(boundary.current_hour())
                    || self.p114_committed_day.checked_add(1) != Some(boundary.current_day())
                {
                    return Err(invalid("formal settlement requires the next daily boundary"));
                }
                if TIMING.get().is_some() {
                    TIMING.set(Some((minute - 15, std::time::Instant::now())));
                }
                self.pending_day_start = Some(self.clock);
                self.intraday.boundary_target_minute = Some(minute);
                Some(phase!("settle_day", self.settle_day(boundary, &mut milestone_facts, managed_population))?)
            } else {
                // From the first transport write until every arrival/action at this
                // minute finishes, the only recovery point is a previous complete slot.
                self.pending_day_start = Some(self.clock);
                self.intraday.boundary_target_minute = Some(minute);
                self.clock = boundary;
                mark("boundary");
                self.advance_paid_transport(minute);
                mark("transport.advance");
                phase!("settle_transport_arrivals", self.settle_transport_arrivals(minute, &BTreeSet::new()))?;
                mark("settle_background_migrations");
                phase!("advance_commute", self.advance_commute(minute));
                None
            };
            #[cfg(feature = "baseline-profile")]
            let mut boundary_measure = day_measurement::start_extra();
            phase!("settle_character_actions", self.settle_character_actions())?;
            self.apply_scheduled_territorial_orders();
            mark("actions_territory");
            phase!("settle_historical_events", self.settle_historical_events())?;
            mark("settle_historical_events");
            // Existing orders that take effect at this minute (including
            // treaty restrictions) must be visible to new freight quotes.
            phase!("settle_due_negotiations", self.settle_due_negotiations())?;
            self.deliver_field_orders(minute);
            self.observe_air_patrols(minute);
            self.advance_coastal_clock(minute);
            self.deliver_sea_signals(minute);
            self.advance_boats(minute)?;
            self.connect_calls(minute)?;
            self.close_inquiries(minute)?;
            mark("settle_due_negotiations");
            if Some(minute) == dock_start { self.run_dock_selection(); }
            #[cfg(feature = "baseline-profile")]
            day_measurement::mark_extra(&mut boundary_measure, 6);
            if let Some((mut inputs, shift_offers, payroll_cursor)) = productive_inputs {
                // A landing can start a battle before the army settlement.
                // Stop at that exact boundary, including its subminute clock.
                let already_fighting = self.land_battle_in_progress();
                #[cfg(feature = "baseline-profile")]
                let mut daily_measure = day_measurement::start_extra();
                phase!("advance_navy_day", self.advance_navy_day())?;
                mark("navy");
                self.review_baku_lot();
                let inbound = phase!("settle_market_orders", self.settle_market_orders(&inputs))?;
                self.reserve_trains(boundary.current_day(),&mut inputs);
                mark("place_restock_bids");
                checkpoint()?;
                timed_detail!("arbitrage.spot", {
                    phase!("settle_arbitrage_with", self.settle_arbitrage_with(inbound))?;
                });
                timed_detail!("arbitrage.standing", {
                    phase!("settle_standing_routes", self.settle_standing_routes())?;
                });
                timed_detail!("arbitrage.trains", {
                    self.close_train_shifts(&mut inputs)?;
                });
                timed_detail!("arbitrage.distillate", {
                    self.settle_distillate(boundary.current_day(),&mut inputs)?;
                });
                timed_detail!("arbitrage.inquiries", {
                    self.send_inquiries(minute)?;
                });
                mark("arbitrage");
                checkpoint()?;
                phase!("settle_customs", self.settle_customs())?;
                mark("settle_customs");
                phase!("advance_enterprise_construction_day", self.advance_enterprise_construction_day())?;
                mark("customs_build");
                // The new day's instructions apply prospectively. A previous shift,
                // completed delivery or construction receipt is never reopened.
                #[cfg(test)]
                let mut institutions = day_measurement::start();
                phase!("advance_offices", self.advance_offices())?;
                #[cfg(test)]
                day_measurement::mark_organization(&mut institutions, 0);
                phase!("advance_affiliations", self.advance_affiliations())?;
                #[cfg(test)]
                day_measurement::mark_organization(&mut institutions, 1);
                phase!("advance_councils", self.advance_councils())?;
                self.review_settlement_pacts()?;
                self.refresh_organization_contacts();
                #[cfg(test)]
                day_measurement::mark_organization(&mut institutions, 2);
                mark("organization_councils");
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 1);
                phase!("review_ai_economy_day", self.review_ai_economy_day(shift_offers,&mut inputs))?;
                mark("ai_enterprises");
                checkpoint()?;
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 2);
                // Mature obligations are paid before book close: today's
                // defaults and bank losses must reach today's reserve margin.
                phase!("service_government_debt", self.service_government_debt())?;
                mark("service_government_debt");
                phase!("service_private_credit", self.service_private_credit())?;
                phase!("settle_banknotes", self.settle_banknotes())?;
                mark("credit");
                phase!("settle_population_development_day", self.settle_population_development_day(boundary, &inputs));
                phase!("review_background_migration", self.review_background_migration(managed_population, &inputs))?;
                mark("population_development");
                phase!("close_patent_requests", self.close_patent_requests())?;
                phase!("plan_household_orders", self.plan_household_orders())?;
                mark("plan_household_orders");
                phase!("settle_organization_employment", self.settle_organization_employment())?;
                mark("settle_organization_employment");
                phase!("settle_factory_insurance", self.settle_factory_insurance())?;
                self.review_baku_lot();
                phase!("settle_family_remittances", self.settle_family_remittances())?;
                phase!("settle_civic_closes", self.settle_civic_closes())?;
                mark("settle_civic_closes");
                for reform in phase!("advance_charter_reforms", self.advance_charter_reforms())? {
                    let organization = reform.org.as_str();
                    let reference = format!("charter_reform:{organization}:{}", reform.day);
                    self.report_charter_reform(organization, &reference);
                }
                mark("charter_reforms");
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 3);
                // Voluntary diplomatic decisions use settled fiscal and social
                // facts, and cannot retroactively change completed departures.
                phase!("review_diplomacy", self.review_diplomacy(boundary.current_day()))?;
                mark("review_diplomacy");
                let rear=self.prepare_rear(&mut inputs);
                phase!("advance_army_day", self.advance_army_day())?;
                self.close_rear(&mut inputs,rear);
                mark("advance_army_day");
                phase!("close_technology_v2_milestones", self.close_technology_v2_milestones(boundary, milestone_facts))?;
                #[cfg(test)]
                let mut allocations = day_measurement::start();
                phase!("advance_allocations", self.advance_allocations())?;
                #[cfg(test)]
                day_measurement::mark_organization(&mut allocations, 3);
                mark("organization_allocations");
                phase!("inspect_dynamic_crises", self.inspect_dynamic_crises())?;
                // Newly opened crises carry the signal owner. Reconcile current
                // jurisdiction at the same boundary as native restoration.
                self.refresh_crisis_response_governments();
                mark("inspect_dynamic_crises");
                checkpoint()?;
                // Include post-checkout dispatches and paid orders, only after the day succeeds.
                phase!("close_trade_day", self.macro_economy.close_trade_day(boundary.current_day()));
                mark("close_trade_day");
                phase!("close_population_history", self.population.close_population_history(boundary.current_day()))?;
                let merged = self.population.fold_oldest(boundary.current_date().year);
                if !merged.is_empty() {
                    self.service.merge_cohorts(&merged);
                    self.migration.merge_cohorts(&merged);
                }
                #[cfg(test)]
                let before = self.ledger.cash_conservation();
                mark("close_population_history");
                checkpoint()?;
                // Late payroll, released counter holds, bonds and bank withdrawals keep
                // their original receipts, but the cash belongs to the current heir.
                phase!("file_foreign_reports", self.file_foreign_reports())?;
                phase!("sweep_estate_receipts", self.sweep_estate_receipts(minute))?;
                // The day's retail is closed. Only later posted local payroll/dividends
                // are new household income; already mirrored clinic/school wages stay single.
                for (center, amounts) in self.ledger.later_household_earnings(payroll_cursor, minute)? {
                    let cash = self.ledger.household_wallets(center, minute)?.map(|w| w.cash);
                    let reserved = self.reserved_migration_cash(center);
                    self.macro_economy.local.get_mut(center).ok_or_else(|| invalid("missing late wage market"))?
                        .accept_late_earnings(amounts, cash, reserved)?;
                }
                phase!("close_receipts", self.close_receipts(minute))?;
                mark("close_receipts");
                #[cfg(test)]
                {
                    assert_eq!(before.0 - before.1, 0, "cash before close at {minute}");
                    assert_eq!(before, self.ledger.cash_conservation(), "cash after close at {minute}");
                }
                phase!("file_world_events", self.file_world_event_close(minute));
                phase!("deliver_telegraph", self.deliver_telegraph(minute));
                self.review_baku_lot();
                self.factory_roll_close(minute);
                if let Some(start) = close {
                    crate::runtime_perf::stage(minute - 15, "settle_day", start.elapsed());
                }
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut daily_measure, 4);
                #[cfg(feature = "baseline-profile")]
                let mut refresh_measure = day_measurement::start_extra();
                phase!("sync_market_quotes", self.sync_market_quotes());
                #[cfg(feature = "baseline-profile")]
                day_measurement::mark_extra(&mut refresh_measure, 5);
                self.macro_economy.commit_opening_retail_bids(boundary.current_day());
                // Publish the day marker LAST: population, carry, manifests, wallets,
                // receipts, and transport tails already succeeded. No disk journal,
                // full-world clone, second census pass, or replay on this instance.
                self.p114_committed_day = boundary.current_day();
                self.intraday.blocked_kits.clear();
                self.pending_day_start = None;
                self.intraday.boundary_target_minute = None;
                if !already_fighting && self.land_battle_in_progress() {
                    // Return at contact. The next host tick uses the battle clock.
                    return Ok(());
                }
            } else {
                phase!("deliver_telegraph", self.deliver_telegraph(minute));
                self.review_baku_lot();
                self.pending_day_start = None;
                self.intraday.boundary_target_minute = None;
            }
        }
        self.clock = target;
        #[cfg(feature = "baseline-profile")]
        let mut refresh_measure = day_measurement::start_extra();
        if !crossed_day || through % MINUTES_PER_DAY != 0 {
            phase!("refresh_administrative_markets", self.refresh_administrative_markets());
            mark("refresh");
        }
        #[cfg(feature = "baseline-profile")]
        day_measurement::mark_extra(&mut refresh_measure, 5);
        Ok(())
    }

    fn settle_day(
        &mut self,
        boundary: GameClock,
        milestone_facts: &mut Vec<crate::tech_v2::milestones::Observation>,
        managed_population: &BTreeMap<String, u64>,
    ) -> io::Result<(BTreeMap<String, crate::formal_macro::LocalInputs>,super::army::ShiftOffers, crate::formal_ledger::producer_clearing::HouseholdIncomeCursor)> {
        // Recruiting invalidates catchments; opening registrations can also
        // outdate an existing population snapshot. Refresh once before the first
        // day's counter/livelihood batch, instead of rebuilding per buyer.
        if self.administrative_market_book.is_none()
            || self.macro_economy.last_settlement_hour() == 0 {
            #[cfg(feature = "baseline-profile")]
            let mut refresh_measure = day_measurement::start_extra();
            phase!("refresh_administrative_markets", self.refresh_administrative_markets());
            #[cfg(feature = "baseline-profile")]
            day_measurement::mark_extra(&mut refresh_measure, 5);
        }
        let minute = boundary.snapshot().total_minutes;
        let day = u32::try_from(boundary.current_day()).map_err(|_| invalid("unsupported formal character date"))?;
        #[cfg(any(test, feature = "baseline-profile"))]
        let mut measure = day_measurement::start();
        let booking = self.scheduled_activity();
        let lesson = if booking == Some(PersonalActivity::Lesson) {
            self.lesson_language().map(|language| (language, self.activities.lesson_effort,
                format!("reading-room:{}:{day}", self.player().place_id)))
        } else { None };
        let mut work = BTreeMap::new();
        for worker in self.work.booked_workers() {
            let job = self.work.contract(&self.work_opening, worker).expect("booking has a live contract");
            phase!("record_shift", self.wages.record_shift(worker, job, i64::from(day), &self.ledger))?;
            work.insert(worker.clone(), job.id.clone());
        }
        let period = self.activities.work_injury_interval;
        let injury = (self.opening_language().is_some() && work.contains_key(&self.player)
            && day.wrapping_mul(17).wrapping_add(9) % period == 0)
            .then_some((self.activities.work_injury_damage, self.activities.work_injury_permanent_loss));
        timed_detail!("prep_wages.volunteer_watch", {
            phase!("record_volunteer_watch", self.record_volunteer_watch(i64::from(day), |army| !army.condition.conscripted))?;
        });
        let listed: BTreeSet<_> = self.finance.auctions.active.values()
            .map(|lot| lot.firm.as_str()).collect();
        timed_detail!("prep_wages.settle_due", {
            phase!("settle_due", self.wages.settle_due(&mut self.ledger, boundary, |firm| listed.contains(firm)))?;
        });
        timed_detail!("prep_wages.military_mood", {
            phase!("post_military_mood", self.post_military_mood(i64::from(day)))?;
        });
        mark("prep_wages");
        checkpoint()?;
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 0);
        self.enterprises.settle(&self.enterprise_opening, &self.wages, i64::from(day));
        phase!("settle_counter_orders", self.settle_counter_orders(boundary))?;
        mark("settle_counter_orders");
        phase!("settle_organization_activity", self.settle_organization_activity(boundary))?;
        mark("firms_org");
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 1);
        // Succession can materialize a deputy; include that person in all of
        // the day's livelihood and recovery facts before advancing characters.
        timed_detail!("support.will", {
            phase!("prepare_will_circle", self.prepare_will_circle())?;
        });
        phase!("settle_official_support", self.settle_official_support(minute))?;
        mark("support");
        let player_shortfall = |world: &Self| world.person_livelihood(&world.player)
            .and_then(|life| life.last_day).and_then(|record| record.food_shortfall);
        let previous = player_shortfall(self);
        for book in self.macro_economy.local.values_mut().filter_map(|n| n.public_meals.as_mut()) {
            if book.day < day { book.issued.clear(); }
        }
        let (nutrition_by_person, settled_meal_purchases) =
            phase!("settle_named_livelihood", self.settle_named_livelihood(day, minute, self.activities.meal_milli_for_recovery));
        // Expire uncollected designations before today's warehouse losses.
        // The corresponding stock has never left the warehouse.
        for book in self.macro_economy.local.values_mut().filter_map(|n| n.public_meals.as_mut()) {
            if book.day < day {
                book.pending.clear();
                book.day = day;
                book.reviewed = false;
            }
        }
        if let Some(message) = formal_character::upkeep::food_shortfall_notice(previous, player_shortfall(self)) {
            formal_character::growth::push_short_notice(&mut self.character_engine.notices, day, message);
        }
        mark("livelihood");
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 2);
        // Character health uses the nutrition from meals actually consumed,
        // including shortfalls after an unaffordable local purchase.
        // A completed or cancelled action still occupied part of this day.
        // Aggregate once for the roster rather than scanning history per person.
        let mut action_minutes = BTreeMap::<String, i64>::new();
        for action in self.character_action_records() {
            let start = action.start_minute.max(minute - MINUTES_PER_DAY);
            let end = action.completed_minute.unwrap_or(action.end_minute).min(minute);
            if end > start {
                let occupied = action_minutes.entry(action.actor.clone()).or_default();
                *occupied = (*occupied + (end - start)).min(MINUTES_PER_DAY);
            }
        }
        // Settle civilians' uncommitted time as rest from this day's actual
        // schedule. Travel and active service have no civilian rest allocation.
        // A paid visit completed after last night's health close is
        // credited once. Waiting alone changes only the applicant's time.
        let beds=self.review_ward_queue(i64::from(day));
        let candidates=self.review_care_queue(i64::from(day));
        let mut attendees=BTreeSet::new();
        self.writing_minutes(minute,&mut action_minutes);
        let mut evening = self.settle_evening_classes(minute, &work, &action_minutes);
        self.close_daily_press(minute,&work,&action_minutes,&mut evening.occupied,lesson.is_some());
        self.close_temporary_galleries(minute,&work,&action_minutes,&mut evening)?;
        self.close_local_air(minute,&work,&action_minutes,&mut evening.occupied,lesson.is_some());
        self.close_spoken_classes(minute,&work,&action_minutes,&mut evening,lesson.is_some());
        self.close_recordings(minute,&work,&action_minutes,&mut evening,lesson.is_some());
        self.close_cinema(minute,&work,&action_minutes,&mut evening,lesson.is_some());
        let rest_by_person = self.identities.keys().map(|person| {
            let rest = if self.population.unit_for_person(person).is_none()
                || self.service.named_target(person).is_some() || self.current_place(person).is_none()
            {
                0
            } else {
                let work_minutes = work.get(person).and_then(|_| self.work.contract(&self.work_opening, person))
                    .map_or_else(|| if self.work.dock.contains_key(person) { super::MINUTES_PER_HOUR }
                        else { self.work.industrial.get(person).map_or(0, |b| b.end-b.start) },
                        |job| job.hours * super::MINUTES_PER_HOUR);
                let lesson_minutes = if person == &self.player && lesson.is_some() {
                    self.activities.lesson_hours * super::MINUTES_PER_HOUR
                } else { 0 };
                let committed_action = action_minutes.get(person.as_str()).copied().unwrap_or(0);
                let night = evening.occupied.get(person).copied().unwrap_or(0);
                let mut left=(MINUTES_PER_DAY-work_minutes-lesson_minutes-committed_action-night).clamp(0,MINUTES_PER_DAY);
                let care_minutes=if beds.contains(person){8*super::MINUTES_PER_HOUR}else{super::MINUTES_PER_HOUR};
                if left>=8*super::MINUTES_PER_HOUR+care_minutes && (candidates.contains(person)||beds.contains(person))
                    && !self.work.dock.contains_key(person) && !self.work.industrial.contains_key(person)
                    && (person!=&self.player || booking.is_none()) {
                    attendees.insert(person.clone());
                    left-=care_minutes;
                }
                (left*1000/MINUTES_PER_DAY) as u16
            };
            (person.as_str(), rest)
        }).collect();
        self.character_actions.care.attending=attendees;
        let injury_shift=injury.and_then(|(damage,loss)|(damage>0 || loss>0)
            .then(||self.work.contract_booking(&self.player)).flatten());
        let player_worked = work.contains_key(&self.player);
        let activity = DayActivity {
            work, lesson, injury, evening_lessons: evening.lessons, oral_lessons:evening.oral,
            bilingual_lessons:evening.bilingual,
            nutrition: None,
            nutrition_by_person,
            rest_by_person,
            medical_care_known_zero: true,
            attended_care:self.care_delivered(i64::from(day)),
            inpatient_care:self.completed_stays(i64::from(day)),
            settled_meal_purchases,
        };
        let mut character = phase!("advance_opening_day", formal_character::advance_opening_day(
            &self.player, &self.identities, day, &self.character, activity,
        )).map_err(io::Error::other)?;
        let deaths: BTreeSet<_> = character.deaths.iter().map(|notice| notice.person_id.as_str()).collect();
        for death in &character.deaths {
            phase!("settle_death_with_roll", self.settle_death_with_roll(&death.person_id, minute, |id| deaths.contains(id)))?;
        }
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 3);
        mark("people");
        // Midnight migrations affect the new day's demand. The market closes
        // its previous import window before posting midnight cargo deliveries.
        self.advance_paid_transport(minute);
        mark("midnight_transport");
        phase!("settle_background_migrations", self.settle_background_migrations(minute))?;
        let managed = phase!("managed_residents", self.managed_residents(managed_population))?;
        // Freight already at the midnight boundary and receipts already paid
        // by customers must be available to the shift that starts here.
        let first_arrival = phase!("begin_settlement", self.macro_economy.begin_settlement_with_rail(
            boundary, self.population.totals(), &managed, &mut self.transport, self.finance.trade_ledger(&mut self.ledger)?,
            &mut |plan,ledger,id,carrier,now|self.finance.divide_rail_fares(plan,ledger,id,carrier,now),
        ))?;
        // Capitalize the arrival duty before factories or residents draw stock.
        phase!("assess_arrivals", self.assess_arrivals(first_arrival))?;
        self.close_ration_tickets();
        mark("begin_settlement");
        checkpoint()?;
        let rail_evidence = phase!("settle_technology_v2_contacts", self.settle_technology_v2_contacts(boundary))?;
        mark("technology_diffusion");
        let start = std::time::Instant::now();
        let mut local = phase!("local_economic_inputs", self.local_economic_inputs(&managed));
        detail_since("inputs.local", start);
        timed_detail!("inputs.staff", {
            self.reserve_deck_crews(&mut local);
            self.reserve_school_hours(&mut local);
            self.reserve_research_posts(boundary.current_day(),&mut local);
        });
        timed_detail!("inputs.minerals", {
            phase!("prepare_mineral_shifts", self.prepare_mineral_shifts(boundary.current_day(), &mut local))?;
        });
        let start = std::time::Instant::now();
        phase!("settle_corridor_works", self.settle_corridor_works(boundary.current_day(), minute, &mut local))?;
        detail_since("inputs.corridors", start);
        let start = std::time::Instant::now();
        self.reserve_welding(boundary.current_day(),&mut local)?;
        self.reserve_radio(boundary.current_day(),&mut local);
        self.reserve_phones(boundary.current_day(),&mut local)?;
        self.reserve_flights(boundary.current_day(),&mut local)?;
        self.reserve_air_watches(boundary.current_day(),&mut local);
        self.reserve_boats(boundary.current_day(),&mut local);
        detail_since("inputs.services", start);
        let start = std::time::Instant::now();
        self.dispatch_field_orders(boundary.current_day(),minute,&mut local)?;
        phase!("dispatch_factory_trucks", self.dispatch_factory_trucks(boundary, &mut local))?;
        detail_since("inputs.orders", start);
        timed_detail!("inputs.docks", {
            phase!("collect_short_legs", self.settle_dock_workers(minute, &mut local, &mut character))?;
        });
        if self.economic_opening.industry_susu() {
            if let Some(input)=local.get_mut(crate::formal_macro::susu::CENTER) {
                self.settle_susu_shift(minute,input)?;
            }
        }
        mark("local_economic_inputs");
        self.observe_replacement_costs();
        mark("observe_replacement_costs");
        checkpoint()?;
        self.work.industrial.retain(|who,_| character.work_eligible.contains(who));
        let retail = (|| -> io::Result<_> {
            self.macro_economy.machine_close = self.economic_opening.industry_machine_origin().then(Default::default);
            phase!("settle_factory_shifts", self.settle_factory_shifts(boundary, &mut local))?;
            if self.economic_opening.industry_clichy_arcs() {
                self.macro_economy.close_avenue(&mut self.ledger, minute, &mut local)?;
            }
            self.settle_welding(boundary.current_day(), &mut local)?;
            self.settle_radio(boundary.current_day(), &mut local)?;
            self.settle_phones(boundary.current_day(), &mut local)?;
            let (makers, mut used) = phase!("settle_factory_trucks", self.settle_factory_trucks(boundary, &mut local))?;
            self.settle_flights(boundary.current_day(), &mut local, &mut used)?;
            self.settle_air_watches(boundary.current_day(), &mut local, &mut used)?;
            self.settle_boats(boundary.current_day(), &mut local, &mut used)?;
            self.settle_statistics(boundary.current_day(), &mut local)?;
            self.connect_panels(boundary.current_day())?;
            if boundary.current_date().year >= 1910 {
                self.seal_farm_sets(boundary.current_day() as u32, &makers, &used);
            }
            let mut player_worked = player_worked;
            for (person, b) in &self.work.factory_staff {
                if b.end != minute { continue; }
                character.completed_factory_work(&self.player, person, &b.site).map_err(io::Error::other)?;
                player_worked |= person == &self.player;
            }
            mark("service_factory_assets");
            checkpoint()?;
            let arsenal_offers = self.arsenal_shift_offers();
            for (center, people) in self.public_meal_requests(day) {
                if let Some(inputs) = local.get(&center) {
                    self.macro_economy.share_public_meals(&center, day, inputs, people);
                }
            }
            for (center, orders) in self.unfilled_meal_bids(day) {
                if let Some(node) = self.macro_economy.local.get_mut(&center) { node.meal_bids = orders; }
            }
            self.macro_economy.machine_opening();
            phase!("finish_resident_settlement", self.macro_economy.close_resident_shifts(
                boundary, &mut local, &mut self.ledger, Some(&self.transport)))?;
            self.macro_economy.machine_counter();
            Ok((player_worked, arsenal_offers))
        })();
        let (player_worked, arsenal_offers) = match retail {
            Ok(done) => done,
            Err(error) => {
                if let Err(release) = self.macro_economy.release_metered_power(&mut self.ledger) {
                    return Err(io::Error::new(error.kind(), format!("{error}; meter release failed: {release}")));
                }
                return Err(error);
            }
        };
        // The market posted retail and input-sale money under the current
        // authority. Scheduled territorial orders below cannot reassign it.
        phase!("accrue_domestic_sales_tax", self.accrue_domestic_sales_tax(minute))?;
        // This is an unsigned offer. Retain its original issuer and
        // production ceiling through this boundary's fiscal review.
        let shift_offers=self.closing_arsenal_offers(arsenal_offers);
        mark("residents");
        checkpoint()?;
        phase!("settle_population_day", self.settle_population_day(boundary, managed_population, &local))?;
        #[cfg(any(test, feature = "baseline-profile"))]
        day_measurement::mark(&mut measure, 4);
        mark("settle_population_day");
        // Retail and class mobility have closed. No historical trade scan or
        // saved checkpoint: incomplete daily boundaries are already quarantined.
        let payroll_cursor = self.ledger.household_income_cursor();
        checkpoint()?;
        #[cfg(feature = "baseline-profile")]
        let mut tail_measure = day_measurement::start_extra();
        self.character_actions.evening_sites = evening.sites;
        self.character_actions.local_classes=evening.local_classes.into_iter().filter(|(_,(_,_,_,_,t,p))|
            self.character.system.death(t).is_none() && self.character.system.death(p).is_none()).collect();
        self.work.complete();
        self.character = character;
        self.clinic_hours(&mut local,i64::from(day));
        if booking == Some(PersonalActivity::ReadNotice) && self.player_alive() {
            self.player_day.last_read_notice = Some(minute);
        }
        self.player_day.booking = None;
        self.player_day.food_milli = 0;
        phase!("settle_research_day", self.settle_research_day(boundary));
        mark("settle_research_day");
        self.clock = boundary;
        self.close_evening_study(evening.studies);
        if let Some(start)=injury_shift{ self.settle_injury_cover(start)?; }
        timed_detail!("research_succession.service_retrofits", {
            phase!("service_retrofits", self.service_retrofits())?;
        });
        timed_detail!("research_succession.technology_evidence", {
            *milestone_facts = phase!("close_technology_v2_evidence", self.collect_technology_v2_evidence(boundary, rail_evidence))?;
        });
        // Conversion remains a shift-close decision: use the actual completed
        // shift's inputs, wages, and outputs rather than rewriting them.
        let reviewed_kits = phase!("settle_kit_landings", self.settle_kit_landings())?;
        timed_detail!("research_succession.production_methods", {
            let result = phase!("settle_production_methods", self.settle_production_methods());
            self.finish_machine_sales();
            result?;
            self.release_farm_sets();
        });
        timed_detail!("research_succession.character_to_inheritance", {
            phase!("recover_character_exposure", self.recover_character_exposure());
            phase!("settle_character_engine_day", self.settle_character_engine_day());
            phase!("settle_company_distributions", self.settle_company_distributions(day))?;
            phase!("settle_player_career_day", self.settle_player_career_day(day, player_worked))?;
            phase!("settle_will_succession", self.settle_will_succession())?;
        });
        timed_detail!("research_succession.diplomacy_expiry", {
            phase!("expire_diplomacy_day", self.expire_diplomacy_day());
        });
        mark("research_succession");
        self.publish_baku_lot();
        phase!("settle_transport_arrivals", self.settle_transport_arrivals(minute, &reviewed_kits))?;
        phase!("advance_commute", self.advance_commute(minute));
        #[cfg(feature = "baseline-profile")]
        day_measurement::mark_extra(&mut tail_measure, 0);
        Ok((local,shift_offers,payroll_cursor))
    }

    pub(in crate::formal_bootstrap) fn settle_person_death(&mut self, person: &str, minute: i64) -> io::Result<()> {
        self.settle_death_with_roll(person, minute, |_| false)
    }

    fn settle_death_with_roll(&mut self, person: &str, minute: i64, also_dying: impl Fn(&str) -> bool) -> io::Result<()> {
        if self.population.death_minute(person) == Some(minute) && self.estates.settled(person) {
            return Ok(());
        }
        // Domicile and family links must be resolved before deleting the residence.
        self.cancel_final_boat(person,minute)?;
        let title = phase!("estate_title", self.estate_title(person, minute, also_dying))?;
        phase!("stop_character_actions_on_death", self.stop_character_actions_on_death(person, minute))?;
        phase!("record_death", self.population.record_death(person, minute))?;
        self.identities.get_mut(person).expect("registered resident").record_death();
        self.vacate_government_offices(person, minute);
        self.work.forget_actor(person);
        self.stop_transport_on_death(person);
        self.homes.remove(person);
        self.households.leave(person);
        phase!("remove_deceased_from_ranks", self.remove_deceased_from_ranks(person))?;
        self.service.release_named(person);
        self.org_registry.vacate_person_offices(person, &self.player, self.clock.current_day());
        self.release_faction_memberships(person);
        self.on_person_death_update_leaders(person);
        self.settle_estate(person, title)
    }

    fn settle_transport_arrivals(&mut self, minute: i64, reviewed_kits: &BTreeSet<u64>) -> io::Result<()> {
        phase!("settle_passenger", self.settle_passenger())?;
        phase!("settle_named_passengers", self.settle_named_passengers())?;
        self.deliver_letters(minute);
        mark("passengers");
        phase!("settle_freight", self.settle_freight_after_kits(reviewed_kits))?;
        let first_arrival = self.macro_economy.last_arrivals().len();
        let trade_event=self.transport.trade_event_pending();
        if trade_event { phase!("settle_specie_arrivals", self.settle_specie_arrivals(minute))?; }
        mark("settle_freight");
        phase!("settle_transport", self.macro_economy.settle_transport_with_rail(&mut self.transport, self.finance.trade_ledger(&mut self.ledger)?, minute,
            &mut |plan,ledger,id,carrier,now|self.finance.divide_rail_fares(plan,ledger,id,carrier,now)))?;
        mark("settle_transport");
        phase!("assess_arrivals", self.assess_arrivals(first_arrival))?;
        if trade_event || self.macro_economy.last_arrivals().len()>first_arrival {
            self.close_ration_tickets();
        }
        mark("assess_arrivals");
        phase!("settle_background_migrations", self.settle_background_migrations(minute))
    }

    pub(crate) fn collect_public_meal(&mut self, person: &str, day: u32) -> Option<(String, String)> {
        let center = self.stock_center(self.market_unit_for_person(person)?, self.current_place(person)?);
        let good = self.macro_economy.local.get_mut(&center)?.take_public_meal(&center, person, day)?;
        Some((center, good))
    }

    #[cfg(test)]
    pub(crate) fn requisition_test_meals(&mut self, person: &str) -> String {
        self.refresh_administrative_markets();
        let unit = self.market_unit_for_person(person).unwrap().to_owned();
        let center = self.stock_center(&unit, self.current_place(person).unwrap());
        let managed = self.managed_residents(&BTreeMap::new()).unwrap();
        let local = self.local_economic_inputs(&managed);
        // Draw only from already marketed grain. Leave room for the actual
        // basket, warehouse losses and all current named residents.
        let (good, kg) = ["potatoes", "pulses", "rice", "maize", "rye"].into_iter().find_map(|good| {
            let daily = local[&center].basket.get(good).copied().unwrap_or_default();
            let kg = (daily * 2000.).ceil() as i64 + self.named_people().count() as i64 * 2;
            (daily > 0. && self.macro_economy.credit_spot_quote(&unit, &center, good, kg).is_ok()).then_some((good, kg))
        }).expect("marketed local staple with two days of cover");
        let node = &self.macro_economy.local[&center];
        let before = node.goods[good].inventory + node.relief_food.get(good).copied().unwrap_or_default();
        self.macro_economy.procure_crisis_relief(&unit, &center, good, kg, true, |_| panic!("requisition paid twice")).unwrap();
        let node = &self.macro_economy.local[&center];
        assert!((node.goods[good].inventory + node.relief_food[good] - before).abs() <= 1e-10 * before.max(1.));
        center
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
        #[cfg(test)]
        static ORGANIZATION: Cell<[u128; 4]> = const { Cell::new([0; 4]) };
        #[cfg(feature = "baseline-profile")]
        static EXTRA_TOTALS: Cell<[u128; 7]> = const { Cell::new([0; 7]) };
    }

    pub(in crate::formal_bootstrap) fn enable() {
        TOTALS.set(Some([0; 5]));
        #[cfg(test)]
        ORGANIZATION.set([0; 4]);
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

    #[cfg(test)]
    pub(super) fn mark_organization(previous: &mut Option<Instant>, stage: usize) {
        if let Some(previous) = previous {
            let now = Instant::now();
            let mut elapsed = ORGANIZATION.get();
            elapsed[stage] += now.duration_since(*previous).as_micros();
            ORGANIZATION.set(elapsed);
            *previous = now;
        }
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn take_organization() -> [u128; 4] { ORGANIZATION.take() }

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
