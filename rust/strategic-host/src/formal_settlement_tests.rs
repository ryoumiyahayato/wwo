use super::*;
use crate::formal_bootstrap::{WorldBootstrap, OPENINGS};
use crate::formal_save::{read_native_slot, write_native_slot};
use std::{cell::RefCell, time::Instant, path::PathBuf};

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
static WORKERS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

pub(in crate::formal_bootstrap) fn worker(stage: usize) {
    if let Some(id @ 0..64) = rayon::current_thread_index() {
        let bit = 1 << id;
        if WORKERS[stage].load(Relaxed) & bit == 0 { WORKERS[stage].fetch_or(bit, Relaxed); }
    }
}

thread_local! {
    static TIMINGS: RefCell<Option<(Instant, Vec<(&'static str, f64)>)>> = const { RefCell::new(None) };
    static COUNTS: RefCell<[usize; 5]> = const { RefCell::new([0; 5]) };
}

pub(in crate::formal_bootstrap) fn count(index: usize, total: usize) {
    COUNTS.with_borrow_mut(|counts| counts[index] += total);
}

pub(in crate::formal_bootstrap) fn mark(stage: &'static str) {
    TIMINGS.with_borrow_mut(|active| {
        if let Some((start, stages)) = active {
            let now = Instant::now();
            stages.push((stage, now.duration_since(*start).as_secs_f64() * 1000.));
            *start = now;
        }
    });
}

#[derive(Default)]
struct LogisticsDays {
    streaks: BTreeMap<(String, String), (usize, usize)>,
    orders: [f64; 2],
    steel: BTreeMap<String, BTreeMap<String, usize>>,
    operator_stops: [usize; 4],
}

impl LogisticsDays {
    fn record(&mut self, world: &InitialWorld, day: i64) {
        let economy = world.macro_economy();
        let mut stocks = [0.; 2];
        for (center, node) in &economy.local {
            for (id, row) in &node.goods {
                let (paid, open) = economy.commissioned_orders(center, id);
                let filled = paid - node.paid_order_rate(id);
                if day > 60 {
                    if let Some(i) = ["livestock", "hides"].iter().position(|&g| g == id) {
                        self.orders[i] += filled + open;
                        stocks[i] += row.inventory;
                    }
                }
                let gap = open - node.export_bids.get(id).copied().unwrap_or_default();
                let empty = gap >= 0.001 && filled - row.exports < 0.001 && row.inventory < 0.001;
                let (streak, peak) = self.streaks.entry((center.clone(), id.clone())).or_default();
                *streak = if empty { *streak + 1 } else { 0 };
                *peak = (*peak).max(*streak);
            }
        }
        let held = economy.shipments().iter().filter(|s| s.carriage.as_ref().is_some_and(|c| c.held)).count();
        let mut active = 0;
        for (plant, _) in world.industrial_plants().filter(|(p, _)| p.outputs.contains_key("steel")) {
            let firm = plant.firm();
            let stop = world.stopped_plant_attributions().get(&firm);
            active += usize::from(stop.is_none());
            let reason = stop.map_or_else(|| "Running".to_string(), |s| format!("{:?}", s.reason));
            let counts = self.steel.entry(firm.clone()).or_default();
            if reason == "OperatorStopped" {
                let q = stop.and_then(|s| s.assessment.as_ref());
                let bucket = match q {
                    Some(q) if q.replacement_margin <= 0. => 0,
                    Some(q) if q.commissioned_batches == Some(0) => 1,
                    Some(q) if !q.missing_materials.is_empty() => 2,
                    _ => 3,
                };
                self.operator_stops[bucket] += 1;
            }
            if !counts.contains_key(&reason) || matches!(day, 30 | 60 | 90) {
                eprintln!("steel day={day} firm={firm} reason={reason} data={:?}", stop.and_then(|s| s.assessment.as_ref()));
            }
            *counts.entry(reason).or_default() += 1;
        }
        eprintln!("logistics day={day} held={held} steel={active}/{}", self.steel.len());
        if day == 90 {
            eprintln!("operator stops by margin/orders/inputs/other {:?}", self.operator_stops);
            for limit in [30, 60, 90] {
                let rows = self.streaks.iter().filter(|(_, (_, peak))| *peak >= limit);
                let items = rows.clone().map(|((_, id), _)| id).collect::<std::collections::BTreeSet<_>>();
                eprintln!("outage days={limit} combinations={} commodities={}", rows.count(), items.len());
            }
            for (i, id) in ["livestock", "hides"].iter().enumerate() {
                eprintln!("cover {id} stock={} orders={} days={}", stocks[i], self.orders[i], stocks[i] * 30. / self.orders[i]);
            }
            for (firm, counts) in &self.steel { eprintln!("mill {firm} {counts:?}"); }
        }
    }
}

fn trace_day(world: &mut InitialWorld, day: i64) -> io::Result<()> {
    use crate::formal_bootstrap::market_stability_soak;
    let opening: Vec<_> = world.macro_economy.local.values()
        .flat_map(|node| node.goods.values().map(|row| row.price_ticks())).collect();
    market_stability_soak::begin_market_day(world, day);
    if day == 1 {
        let book = world.administrative_market_book().unwrap();
        let network = world.transport.network();
        let mut quoted = 0;
        let mut routed = 0;
        let mut shared = 0;
        for (key, node) in &book.nodes {
            if node.quotes.is_empty() { continue; }
            quoted += 1;
            let place = key.strip_prefix("market:center:").or_else(|| network.area_node(&node.unit));
            if let Some(p) = place.filter(|p| world.transport.freight_unit(p) == Some(node.unit.as_str())
                && world.transport.freight_station(p).is_some()) {
                routed += 1;
                if network.unit_at(p).is_none() {
                    shared += 1;
                    let terminal = world.transport.freight_terminal(p).unwrap();
                    assert_eq!(network.unit_at(terminal), Some(node.unit.as_str()));
                }
            } else {
                eprintln!("no freight station: {key}, unit={}, place={place:?}, registered={:?}, population={:?}",
                    node.unit, place.and_then(|p| network.unit_at(p)), network.population_node(&node.unit));
            }
        }
        eprintln!("markets={} quoted={quoted} routed={routed} shared={shared}", book.nodes.len());
    }
    let managed = BTreeMap::new();
    let afternoon = Instant::now();
    let mut hours = [0.; 24];
    for tick in 0..95 {
        let t = Instant::now();
        world.advance_migrated_domains(15, &managed)?;
        hours[tick / 4] += t.elapsed().as_secs_f64() * 1000.;
    }
    let other_ticks = afternoon.elapsed().as_secs_f64() * 1000.;
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY - 15);
    let measure = matches!(day, 1 | 2 | 7 | 13 | 15 | 22 | 26 | 28 | 30 | 60 | 90);
    COUNTS.set([0; 5]);
    // The slowest close can fall outside the market snapshot sample.
    TIMINGS.set(Some((Instant::now(), Vec::with_capacity(256))));
    let start = Instant::now();
    world.advance_migrated_domains(15, &managed)?;
    let total = start.elapsed().as_secs_f64() * 1000.;
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
    assert_eq!(world.macro_economy.last_settlement_hour(), day * 24);
    let (cash, budget) = world.ledger.cash_conservation();
    assert_eq!(cash - budget, 0, "day {day}");
    hours[23] += total;
    if matches!(day, 1 | 30 | 60 | 90) {
        eprintln!("day={day} hourly_ms={hours:.3?} day_ms={:.3} 23:45_ms={total:.3}", other_ticks + total);
    }
    let timings = TIMINGS.take();
    market_stability_soak::report_market_day(world, day, &opening);
    let quotes = timings.as_ref().unwrap().1.iter().find(|(name, _)| *name == "quote_snapshots").unwrap().1;
    eprintln!("day={day} close_excluding_quotes_ms={:.4} quote_increment_ms={quotes:.4}", total - quotes);
    let stages = timings.map(|(_, rows)| rows.iter().map(|(id, ms)| format!(" {id}={ms:.3}")).collect::<String>()).unwrap_or_default();
    eprintln!("day={day} 23:45_ms={total:.3} other_ticks_ms={other_ticks:.3} plants={} shipments={} ledger={} cash={}{}",
        world.industrial_plants().count(), world.macro_economy.shipments().len(), world.ledger.posting_count(), cash - budget, stages);
    if measure || day == 12 {
        eprintln!("[policies,premiums,offers,quotes,booked]={:?}", COUNTS.take());
        let shared = world.macro_economy.shipments().iter().filter(|s| s.carriage.as_ref()
            .and_then(|c| c.centers.as_ref()).is_some_and(|pair| pair.iter()
                .any(|p| world.transport.network().unit_at(p).is_none()))).count();
        eprintln!("active shipments using shared stations={shared}");
        let start = Instant::now();
        let snapshot = world.market_debug_snapshot(None)?;
        eprintln!("read_ms={:.3}", start.elapsed().as_secs_f64()*1000.);
        if !matches!(day, 12 | 13) { return Ok(()); }
        for id in ["jute","cigars","nitrates","phosphate_guano","soap","sulfur","crude_petroleum",
            "kerosene","industrial_chemicals","paper_pulp","jewelry_watches"] {
            let q = &snapshot.global[id];
            let mut local = [0.; 8];
            for (key, node) in &world.macro_economy.local {
                let stock = node.goods[id];
                let [sold, pending] = node.funded_household_orders(id);
                let requested = node.input_orders.get(id).copied().unwrap_or_default();
                let bid = node.export_bids.get(id).copied().unwrap_or_default();
                let (_, open) = world.macro_economy.commissioned_orders(key, id);
                for (total, value) in local.iter_mut().zip([sold, pending, requested, bid, stock.exports, stock.imports,
                    stock.inventory.min(open), stock.demanded]) { *total += value; }
            }
            eprintln!("  {id} [sales,missing,inputs,bids,exports,imports,on_site,demand]={local:.3?}");
            eprintln!("{id} stock={} prod={} traded={} open={} pct={:?} days={:?}", q.inventory, q.produced,
                q.traded, q.unfilled_funded, (q.funded_demand > 0.).then(|| 100.*q.unfilled_funded/q.funded_demand), q.stock_days);
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires installed formal map and water assets in WWO_FORMAL_MAP_DATA"]
fn p78_wwob_v2_map_reads_preserve_15_plus_15() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("united_states_1900")?;
    let slot = std::env::temp_dir().join(format!("wwo-p78-{}.bin", std::process::id()));
    let advance = |w: &mut InitialWorld| -> io::Result<()> {
        for _ in 0..96 { w.advance_migrated_domains(15, &BTreeMap::new())?; }
        Ok(())
    };
    for _ in 0..15 { advance(&mut world)?; }
    assert_eq!(world.clock().snapshot().total_minutes, 15 * MINUTES_PER_DAY);
    write_native_slot(&slot, &world)?;
    let mut resumed = read_native_slot(&slot, &bootstrap)?;
    for _ in 0..15 { advance(&mut world)?; }
    write_native_slot(&slot, &world)?;
    let baseline = std::fs::read(&slot)?;
    assert!(baseline.starts_with(b"WWOB\x02"));
    drop(world);
    let mut moving = false;
    for _ in 0..15 {
        advance(&mut resumed)?;
        let loads = resumed.map_freight_network()?.corridor_loads();
        moving |= loads.values().any(|row| row.moving_units > 0);
        for id in resumed.armies().keys() {
            let _ = resumed.staff_unit(id);
            let _ = resumed.staff_readings(id, std::iter::empty());
        }
        let _ = resumed.staff_blockades();
    }
    assert_eq!(resumed.clock().snapshot().total_minutes, 30 * MINUTES_PER_DAY);
    write_native_slot(&slot, &resumed)?;
    let bytes = std::fs::read(&slot)?;
    std::fs::remove_file(slot)?;
    assert!(moving);
    assert!(bytes == baseline, "WWOB v2 changed after resumed map reads");
    eprintln!("WWOB v2 day 30 == 15+15, {} bytes", bytes.len());
    Ok(())
}

#[test]
#[ignore = "requires installed formal map and water assets in WWO_FORMAL_MAP_DATA"]
fn formal_map_settlement_30_days() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let source = bootstrap.openings().map(|(unit, _)| unit)
        .find(|unit| OPENINGS.iter().any(|(id, _)| id == unit)).unwrap();
    let mut world = bootstrap.create(source)?;
    let size = (world.administrative_opening.market_regions.len(), world.macro_economy.local.len(),
        world.industrial_plants().count());
    eprintln!("source={source} regions/markets/factories={size:?} rayon={}", rayon::current_num_threads());
    assert_eq!(size, (9058, 331, 460));
    let suffix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let slot = std::env::temp_dir().join(format!("wwo-formal-day15-{}-{suffix}.json", std::process::id()));
    let mut observed = false;
    let mut logistics = LogisticsDays::default();
    for day in 1..=30 {
        trace_day(&mut world, day)?;
        logistics.record(&world, day);
        if day == 15 {
            write_native_slot(&slot, &world)?;
            let bytes = std::fs::read(&slot)?;
            assert!(bytes.starts_with(b"WWOB\x02"));
            eprintln!("day=15 native WWOB v2 bytes={}", bytes.len());
        }
        observed |= world.industrial_plants().count() == 461;
        let industry = world.market_debug_snapshot(None)?.industry;
        let total = industry.operating + industry.stopped;
        let mut caps = [0usize; 2];
        assert_eq!(world.macro_economy.local.len(), 331);
        for center in world.macro_economy.local.keys() {
            let quotes = world.market_debug_local_quotes(center);
            assert_eq!(quotes.len(), 67);
            for q in quotes.values() {
                caps[0] += usize::from(q.change_bp == 30000);
                caps[1] += usize::from(q.change_bp == -7500);
            }
        }
        eprintln!("day={day} operating={}/{} rate={:.2}% +300%={} -75%={}",
            industry.operating, total, 100. * industry.operating as f64 / total as f64, caps[0], caps[1]);
    }
    assert!(observed, "461 plants not reached during the run");
    let day30 = slot.with_extension("day30.bin");
    write_native_slot(&day30, &world)?;
    let expected_file = std::fs::read(&day30)?;
    std::fs::remove_file(&day30)?;
    let continuous = serde_json::to_vec(&world.snapshot())?;
    drop(world);
    let loaded = read_native_slot(&slot, &bootstrap);
    std::fs::remove_file(&slot)?;
    let mut restored = Some(loaded?);
    assert_eq!(restored.as_ref().unwrap().clock().snapshot().total_minutes, 15 * MINUTES_PER_DAY);
    for day in 16..=30 {
        for _ in 0..95 {
            restored.as_mut().unwrap().advance_migrated_domains(15, &BTreeMap::new())?;
        }
        let start = Instant::now();
        let job = DaySettlement::start(&mut restored, 15)?;
        let submit = start.elapsed().as_secs_f64() * 1000.;
        assert!(restored.is_none());
        while !job.poll(&mut restored)? {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        if matches!(day, 22 | 30) {
            eprintln!("replay day={day} submit_ms={submit:.3} done_ms={:.3}", start.elapsed().as_secs_f64() * 1000.);
        }
        let world = restored.as_ref().unwrap();
        assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
        let (cash, budget) = world.ledger.cash_conservation();
        assert_eq!(cash - budget, 0, "restored day {day}");
    }
    write_native_slot(&day30, restored.as_ref().unwrap())?;
    let resumed_file = std::fs::read(&day30)?;
    std::fs::remove_file(&day30)?;
    assert!(expected_file == resumed_file, "15+15 binary native file drift");
    eprintln!("native 15+15 WWOB v2 full file identical, {} bytes, daily cash difference=0", resumed_file.len());
    let replay = serde_json::to_vec(&restored.as_ref().unwrap().snapshot())?;
    if replay != continuous {
        let at = replay.iter().zip(&continuous).position(|(x, y)| x != y).unwrap_or(replay.len().min(continuous.len()));
        for bytes in [&continuous, &replay] {
            eprintln!("drift at {at}: {}", String::from_utf8_lossy(&bytes[at.saturating_sub(140)..(at+100).min(bytes.len())]));
        }
    }
    assert!(continuous == replay, "15+15 snapshot drift");
    eprintln!("native 15+15 full snapshot identical, {} bytes", replay.len());
    drop((expected_file, resumed_file, replay, continuous));
    for day in 31..=90 {
        trace_day(restored.as_mut().unwrap(), day)?;
        logistics.record(restored.as_ref().unwrap(), day);
    }
    if let Some(path) = std::env::var_os("WWO_DAY90_OUTPUT") {
        write_native_slot(&PathBuf::from(path), restored.as_ref().unwrap())?;
    }
    Ok(())
}

#[test]
fn runtime_perf_window_close() -> io::Result<()> {
    let mut world = Some(WorldBootstrap::load()?.create("british_isles_1900")?);
    let (started, ready) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel();
    let (finished, result) = std::sync::mpsc::channel();
    let job = DaySettlement::read(&mut world, move |_| {
        started.send(()).unwrap();
        wait.recv().unwrap();
        finished.send(checkpoint().unwrap_err().kind()).unwrap();
    })?;
    let timeout = std::time::Duration::from_secs(2);
    ready.recv_timeout(timeout).unwrap();
    job.request_close();
    assert!(job.stop.requested.load(Ordering::Acquire));
    assert!(!job.poll(&mut world)?);
    job.cancel();
    go.send(()).unwrap();
    assert_eq!(result.recv_timeout(timeout).unwrap(), io::ErrorKind::Interrupted);
    assert!(world.is_none());
    Ok(())
}

#[test]
#[ignore = "compare installed opening data to the default market fixture"]
fn market_opening_comparison() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    for source in ["united_states_1900", "country_fra", "qing_empire"] {
        let w = bootstrap.create(source)?;
        let size = (w.administrative_opening.market_regions.len(), w.macro_economy.local.len(), w.industrial_plants().count());
        eprintln!("{source}: {size:?}");
    }
    let mut default = WorldBootstrap::load()?.create("british_isles_1900")?;
    assert_eq!(default.macro_economy.local.len(), 230);
    for day in 1..=13 { trace_day(&mut default, day)?; }
    Ok(())
}

#[test]
#[ignore = "requires installed formal map and water assets in WWO_FORMAL_MAP_DATA"]
fn formal_freight_90_days() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("united_states_1900")?;
    assert_eq!(world.sources().polity_population_bindings().len(), 151);
    assert_eq!(world.macro_economy.local.len(), 331);
    let suffix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let slot = std::env::temp_dir().join(format!("wwo-freight-{}-{suffix}.json", std::process::id()));
    let advance = |w: &mut InitialWorld, day| -> io::Result<()> {
        for _ in 0..96 {
            w.advance_migrated_domains(15, &BTreeMap::new())?;
        }
        assert_eq!(w.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
        let (cash, budget) = w.ledger.cash_conservation();
        assert_eq!(cash - budget, 0, "day {day}");
        Ok(())
    };
    // Keep diagnostics out of the simulated state and native save.
    let mut month = BTreeMap::<String, [f64; 5]>::new();
    let mut quiet = BTreeMap::new();
    let mut prior = BTreeMap::new();
    let mut at_42 = BTreeMap::new();
    let mut days = BTreeMap::new();
    for day in 1..=90 {
        advance(&mut world, day)?;
        let snapshot = world.market_debug_snapshot(None)?;
        assert_eq!(snapshot.global.len(), 67);
        let industry = &snapshot.industry;
        let mut transition = BTreeMap::<_, usize>::new();
        let mut shortages = BTreeMap::<_, usize>::new();
        let mut current = BTreeMap::new();
        let mut reasons = BTreeMap::<_, usize>::new();
        let mut cohorts = BTreeMap::<_, usize>::new();
        for (plant, _) in world.industrial_plants() {
            let firm = plant.firm();
            let stop = world.stopped_plant_attributions().get(&firm);
            let state = stop.map(|s| s.reason);
            if let Some(a) = stop.and_then(|s| s.assessment.as_ref()) {
                if state == Some(crate::formal_macro::StopReason::MissingMaterials) {
                    for m in &a.missing_materials {
                        *shortages.entry(&m.good).or_default() += 1;
                    }
                }
            }
            if prior.get(&firm) != Some(&state) {
                *transition.entry(format!("{:?}->{state:?}", prior.get(&firm))).or_default() += 1;
            }
            if day == 52 && at_42.get(&firm) != Some(&state) {
                *cohorts.entry(format!("{:?}->{state:?}", at_42.get(&firm))).or_default() += 1;
            }
            if let Some(stop) = stop {
                let why = match &stop.assessment {
                    Some(a) if a.replacement_margin <= 0. => "margin",
                    Some(a) if a.commissioned_batches == Some(0) => "orders",
                    Some(a) if a.available_cash.is_some_and(|c| c < a.required_cash) => "cash",
                    Some(a) if !a.missing_materials.is_empty() => "materials",
                    _ => "other",
                };
                *reasons.entry(format!("{:?}/{why}/{}", stop.reason, plant.recipe)).or_default() += 1;
            }
            current.insert(firm, state);
        }
        if day == 42 { at_42 = current.clone(); }
        if day == 52 { eprintln!("COHORT 42-52 {cohorts:?}"); }
        if matches!(day, 30 | 42 | 47 | 52 | 60 | 90) { eprintln!("CAUSE {day} {reasons:?}"); }
        prior = current;
        eprintln!("SHIFT {day} {} {} cash={} {:?} missing={shortages:?} changes={transition:?}",
            industry.operating, industry.stopped, snapshot.cash.conservation_difference, industry.by_reason);
        // Floor subsets: no executions for 30 days, also no funded orders,
        // then the residual stock and never-traded subsets of that intersection.
        let mut totals = BTreeMap::<_, [usize; 6]>::new();
        let mut flows = BTreeMap::<_, [f64; 6]>::new();
        for (center, node) in &world.macro_economy.local {
            for (id, q) in world.market_debug_local_quotes(center) {
                let row = &node.goods[&id];
                let [paid, pending] = node.funded_household_orders(&id);
                let home = node.funded_daily_orders(&id) - node.paid_order_rate(&id);
                let f = flows.entry(id.clone()).or_default();
                for (v, add) in f.iter_mut().zip([home, paid, pending, row.exports, row.demanded]) { *v += add; }
                let idle = quiet.entry((center.clone(), id.clone())).or_insert(0);
                *idle = if q.funded_demand <= 1e-9 { *idle + 1 } else { 0 };
                let counts = totals.entry(id.clone()).or_default();
                counts[0] += usize::from(q.change_bp == 30000);
                if q.change_bp != -7500 { continue; }
                counts[1] += 1;
                if matches!(day, 30 | 60 | 90) {
                    let tape = world.macro_economy.daily_trades(crate::formal_macro::MarketScope::Local(center), &id);
                    if tape.len() >= 30 && tape.iter().rev().take(30).all(|(_, fill)| fill.is_none()) {
                        counts[2] += 1;
                        if *idle >= 30 {
                            counts[3] += 1;
                            counts[4] += usize::from(q.inventory > 0.);
                            counts[5] += usize::from(tape.iter().all(|(_, fill)| fill.is_none()));
                        }
                    }
                }
            }
        }
        if day > 60 {
            for (id, q) in &snapshot.global {
                let [home, paid, pending, exports, ..] = flows[id];
                let sum = month.entry(id.clone()).or_default();
                for (v, add) in sum.iter_mut().zip([q.produced, home, paid, pending, exports]) { *v += add; }
                if day == 90 { eprintln!("MONTH {id} {sum:?}"); }
            }
        }
        if matches!(day, 1 | 30 | 42 | 52 | 60 | 90) {
            for (id, q) in &snapshot.global {
                // Tape includes paid spot withdrawals (e.g. upkeep) omitted from the rolling forecast.
                let tape = world.macro_economy.daily_trades(crate::formal_macro::MarketScope::Global, id);
                flows.get_mut(id).unwrap()[5] = tape.last().and_then(|(_, bar)| *bar).map_or(0., |bar| bar.volume);
                eprintln!("GOOD {day} {id} {:.6} {:.6} {:.6} {:.6} {:.6} {:?} {:?}",
                    q.produced, q.funded_demand, q.inventory, q.traded, q.unfilled_funded, flows[id], totals[id]);
            }
        }
        for (id, q) in &snapshot.global {
            *days.entry(id.clone()).or_insert(0) += i32::from(q.traded > 0.);
        }
        if day == 15 { write_native_slot(&slot, &world)?; }
        if day == 30 {
            let restored = read_native_slot(&slot, &bootstrap);
            std::fs::remove_file(&slot)?;
            let mut replay = restored?;
            for d in 16..=30 { advance(&mut replay, d)?; }
            let expected = serde_json::to_vec(&world.snapshot())?;
            let actual = serde_json::to_vec(&replay.snapshot())?;
            if actual != expected {
                let at = actual.iter().zip(&expected).position(|(a,b)| a != b).unwrap_or(actual.len().min(expected.len()));
                for buf in [&expected, &actual] {
                    eprintln!("drift at {at}: {}", String::from_utf8_lossy(&buf[at.saturating_sub(100)..(at+100).min(buf.len())]));
                }
            }
            assert!(expected == actual, "native day 15+15 drift");
            eprintln!("native 15+15 identical, {} bytes", actual.len());
            let continuous_path = slot.with_extension("continuous.wwob");
            let resumed_path = slot.with_extension("resumed.wwob");
            write_native_slot(&continuous_path, &world)?;
            write_native_slot(&resumed_path, &replay)?;
            let expected_binary = std::fs::read(&continuous_path)?;
            let actual_binary = std::fs::read(&resumed_path)?;
            std::fs::remove_file(&continuous_path)?;
            std::fs::remove_file(&resumed_path)?;
            assert!(expected_binary.starts_with(b"WWOB\x02"), "expected native binary v2");
            assert!(actual_binary == expected_binary, "native WWOB v2 day 15+15 drift");
            eprintln!("WWOB v2 15+15 identical, {} bytes", actual_binary.len());
        }
        if !matches!(day, 30 | 60 | 90) { continue; }
        let mut caps = BTreeMap::new();
        for (center, node) in &world.macro_economy.local {
            let quotes = world.market_debug_local_quotes(center);
            assert_eq!(quotes.len(), 67);
            for (id, q) in quotes {
                let pair = caps.entry(id.clone()).or_insert([0usize; 2]);
                pair[0] += usize::from(q.change_bp == 30000);
                pair[1] += usize::from(q.change_bp == -7500);
                let sample = match node.unit.as_str() {
                    "austria_hungary" => id == "vegetable_oil",
                    "country_fra" | "argentina_1900" => matches!(center.as_str(),
                        "market:center:place:paris" | "market:center:place:lyon" |
                        "market:center:place:buenos_aires" | "market:center:hub:argentina_1900:rosario")
                        && matches!(id.as_str(), "cotton_cloth" | "clothing" | "coal" | "coffee" | "kerosene"),
                    _ => false,
                };
                if sample {
                    eprintln!("{day} {} {center} {id} price={:.2} gap={:?} funded={:.3} stock={:.3} imports={:.3} capital={:.0} fees={}",
                        node.unit, q.price_centimes,
                        (q.funded_demand > 0.).then(|| 100. * q.unfilled_funded / q.funded_demand),
                        q.funded_demand, q.inventory, node.goods[&id].imports, node.producer_cash,
                        world.macro_economy.trade_budget(&node.unit, &world.ledger));
                }
            }
        }
        let totals = caps.values().fold([0, 0], |[a,b], v| [a+v[0], b+v[1]]);
        eprintln!("{day} fleet (expansions, retirements, centimes)={:?}", world.transport.fleet_totals());
        eprintln!("{day} caps={totals:?} goods={caps:?}");
        for id in ["electricity_service", "iron_ore", "steel"] {
            eprintln!("{day} {id} traded_days={} {:?}", days[id], snapshot.global[id]);
        }
    }
    eprintln!("90 daily cash differences zero");
    Ok(())
}

fn timed_ticks(world: &mut InitialWorld, n: usize, sample: bool) -> io::Result<(f64, String)> {
    let managed = BTreeMap::new();
    if sample { TIMINGS.set(Some((Instant::now(), Vec::with_capacity(16384)))); }
    let start = Instant::now();
    for _ in 0..n { world.advance_migrated_domains(15, &managed)?; }
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let mut totals = BTreeMap::new();
    if let Some((_, stages)) = TIMINGS.take() {
        for (name, elapsed) in stages { *totals.entry(name).or_insert(0.0_f64) += elapsed; }
    }
    let mut rows: Vec<_> = totals.into_iter().collect();
    rows.sort_by(|a,b| b.1.total_cmp(&a.1));
    Ok((ms, rows.iter().map(|(k,v)| format!(" {k}={v:.3}")).collect()))
}

#[test]
#[ignore = "installed formal map and pre-v2 native JSON slot"]
fn finality_legacy_json_world() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
    let old = PathBuf::from(std::env::var_os("WWO_LEGACY_SLOT").unwrap());
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let world = read_native_slot(&old, &bootstrap)?;
    let (actual, budget) = world.ledger.cash_conservation();
    assert_eq!((world.clock.current_day(), world.macro_economy.local.len(), actual-budget), (120, 331, 0));
    let dir = PathBuf::from(std::env::var_os("WWO_PERF_DIR").unwrap());
    let converted = dir.join("legacy-converted.bin");
    write_native_slot(&converted, &world)?;
    eprintln!("legacy={} day=120 markets=331 cash=0 converted={}", old.display(), std::fs::metadata(&converted)?.len());
    let loaded = read_native_slot(&converted, &bootstrap)?;
    assert!(loaded.snapshot() == world.snapshot(), "legacy migration lost world state");
    Ok(())
}

#[test]
#[ignore = "installed formal map, 120 days of quarter-hour ticks"]
fn formal_map_four_months() -> io::Result<()> {
    use crate::formal_macro::MarketScope;
    use std::fs;
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
    let dir = PathBuf::from(std::env::var_os("WWO_PERF_DIR").unwrap());
    let run = std::env::var("WWO_PERF_RUN").unwrap();
    assert!(matches!(run.as_str(), "baseline" | "single" | "multi" | "finality"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let source = bootstrap.openings().map(|(unit, _)| unit)
        .find(|unit| OPENINGS.iter().any(|(id, _)| id == unit)).unwrap();
    let mut world = bootstrap.create(source)?;
    let size = (world.administrative_opening.market_regions.len(), world.macro_economy.local.len(),
        world.industrial_plants().count());
    eprintln!("run={run} map={} source={source} regions/markets/factories={size:?}", data.display());
    assert_eq!(size, (9058, 331, 460));
    let threads = rayon::current_num_threads();
    eprintln!("RAYON_NUM_THREADS={:?} rayon_workers={threads}", std::env::var_os("RAYON_NUM_THREADS"));
    if run == "single" { assert_eq!(threads, 1); }
    if run == "multi" { assert!(threads > 1 && std::env::var_os("RAYON_NUM_THREADS").is_none()); }
    let slot = dir.join(format!("native15-{}.json", std::process::id()));
    let original15 = slot.with_extension("snapshot");
    let mut intra = 0.;
    let mut close = 0.;
    for day in 1..=120 {
        let sample = matches!(day, 1 | 30 | 60 | 90 | 120);
        COUNTS.set([0; 5]);
        if sample { for workers in &WORKERS { workers.store(0, Relaxed); } }
        let (a, sa) = timed_ticks(&mut world, 95, sample)?;
        assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY - 15);
        let (b, sb) = timed_ticks(&mut world, 1, sample)?;
        intra += a;
        close += b;
        assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
        assert_eq!(world.macro_economy.last_settlement_hour(), day * 24);
        let (cash, budget) = world.ledger.cash_conservation();
        assert_eq!(cash - budget, 0, "day {day}");
        let econ = &world.macro_economy;
        assert_eq!(econ.local.len(), 331);
        let mut volume = 0.;
        for good in econ.local.values().next().unwrap().goods.keys() {
            let bars = econ.daily_trades(MarketScope::Global, good);
            assert_eq!(bars.last().unwrap().0, day);
            volume += bars.last().unwrap().1.map_or(0., |bar| bar.volume);
        }
        eprintln!("day={day} ticks95_ms={a:.3} close_ms={b:.3} markets={} factories={} volume={volume:?} active={} ledger={} cash={}",
            econ.local.len(), world.industrial_plants().count(), econ.shipments().len(), world.ledger.posting_count(), cash-budget);
        if sample {
            eprintln!("ticks95{sa}\nclose{sb}");
            eprintln!("workers[quotes,match,dispatch,crisis,labor]={:?}", WORKERS.each_ref().map(|m| m.load(Relaxed).count_ones()));
            eprintln!("[policies,premiums,offers,quotes,booked]={:?}", COUNTS.take());
        }
        if run == "finality" {
            if sample || day == 15 {
                let path = dir.join(format!("native-{day}.bin"));
                let start = Instant::now();
                write_native_slot(&path, &world)?;
                let save = start.elapsed().as_secs_f64() * 1000.;
                let file = fs::read(&path)?;
                let body = file.splitn(2, |&c| c == b'\n').nth(1).unwrap();
                assert!(body.starts_with(b"WWOB\x02"));
                let start = Instant::now();
                let loaded = read_native_slot(&path, &bootstrap)?;
                let load = start.elapsed().as_secs_f64() * 1000.;
                let roundtrip = dir.join("roundtrip.bin");
                write_native_slot(&roundtrip, &loaded)?;
                assert!(fs::read(roundtrip)? == file, "binary round trip day={day}");
                assert!(loaded.snapshot() == world.snapshot(), "snapshot drift day={day}");
                eprintln!("native day={day} bytes={} file={} save_ms={save:.3} load_ms={load:.3} equal=true", body.len(), file.len());
            }
            continue;
        }
        if day == 15 && run == "multi" {
            write_native_slot(&slot, &world)?;
            fs::write(&original15, serde_json::to_vec(&world.snapshot())?)?;
        }
        if sample {
            let path = dir.join(format!("baseline-{day}.json"));
            let single = dir.join(format!("single-{day}.json"));
            let bytes = serde_json::to_vec(&world.snapshot())?;
            if run == "baseline" {
                fs::write(path, &bytes)?;
                eprintln!("day={day} baseline snapshot bytes={}", bytes.len());
            } else {
                let expected = fs::read(path)?;
                let at = expected.iter().zip(&bytes).position(|(a,b)| a != b);
                assert!(at.is_none() && expected.len() == bytes.len(), "snapshot drift day={day} at={at:?}");
                eprintln!("day={day} full snapshot == baseline bytes={}", bytes.len());
                drop(expected);
                if run == "single" {
                    fs::write(single, &bytes)?;
                } else {
                    assert!(bytes == fs::read(single)?, "single vs multi drift day={day}");
                    eprintln!("day={day} multi == single bytes={}", bytes.len());
                }
            }
        }
    }
    eprintln!("total ticks95_ms={intra:.3} close_ms={close:.3} sum_ms={:.3}", intra+close);
    drop(world);
    if run == "finality" {
        for half in [15, 60] {
            let mut replay = read_native_slot(&dir.join(format!("native-{half}.bin")), &bootstrap)?;
            for day in half+1..=half*2 {
                timed_ticks(&mut replay, 96, false)?;
                let (cash, base) = replay.ledger.cash_conservation();
                assert_eq!(cash-base, 0, "replay day {day}");
            }
            let expected = fs::read(dir.join(format!("native-{}.bin", half*2)))?;
            let path = dir.join(format!("resumed-{half}.bin"));
            write_native_slot(&path, &replay)?;
            let actual = fs::read(path)?;
            assert!(actual == expected, "{half}+{half} drift at {:?}", actual.iter().zip(&expected).position(|(a,b)| a!=b));
            eprintln!("native {half}+{half} full file == continuous day {} bytes={} daily_cash=0", half*2, expected.len());
        }
    }
    if run == "multi" {
        let mut restored = read_native_slot(&slot, &bootstrap)?;
        let original = fs::read(&original15)?;
        assert!(original == serde_json::to_vec(&restored.snapshot())?, "native day 15 round trip");
        eprintln!("native day 15 full snapshot == before save bytes={}", original.len());
        drop(original);
        fs::remove_file(original15)?;
        for day in 16..=30 {
            timed_ticks(&mut restored, 96, false)?;
            let (cash, budget) = restored.ledger.cash_conservation();
            assert_eq!(cash - budget, 0, "replay day {day}");
        }
        let bytes = serde_json::to_vec(&restored.snapshot())?;
        assert!(bytes == fs::read(dir.join("baseline-30.json"))?, "15+15 drift");
        eprintln!("native 15+15 full snapshot == continuous day 30 bytes={}", bytes.len());
        fs::remove_file(slot)?;
    }
    Ok(())
}
