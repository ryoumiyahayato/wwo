use super::*;
use crate::formal_bootstrap::{WorldBootstrap, OPENINGS};
use crate::formal_save::{read_native_slot, write_native_slot};
use std::{cell::RefCell, time::Instant, path::PathBuf};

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

fn trace_day(world: &mut InitialWorld, day: i64) -> io::Result<()> {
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
    for _ in 0..95 {
        world.advance_migrated_domains(15, &managed)?;
    }
    let other_ticks = afternoon.elapsed().as_secs_f64() * 1000.;
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY - 15);
    let measure = matches!(day, 1 | 2 | 7 | 13 | 15 | 22 | 26 | 28 | 30);
    COUNTS.set([0; 5]);
    if measure { TIMINGS.set(Some((Instant::now(), Vec::with_capacity(24)))); }
    let start = Instant::now();
    world.advance_migrated_domains(15, &managed)?;
    let total = start.elapsed().as_secs_f64() * 1000.;
    mark("refresh");
    assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
    assert_eq!(world.macro_economy.last_settlement_hour(), day * 24);
    let (cash, budget) = world.ledger.cash_conservation();
    assert_eq!(cash - budget, 0, "day {day}");
    let stages = TIMINGS.take().map(|(_, rows)| rows.iter().map(|(id, ms)| format!(" {id}={ms:.3}")).collect::<String>()).unwrap_or_default();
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
fn formal_map_settlement_30_days() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let source = bootstrap.openings().map(|(unit, _)| unit)
        .find(|unit| OPENINGS.iter().any(|(id, _)| id == unit)).unwrap();
    let mut world = bootstrap.create(source)?;
    let size = (world.administrative_opening.market_regions.len(), world.macro_economy.local.len(),
        world.industrial_plants().count());
    eprintln!("source={source} regions/markets/factories={size:?}");
    assert_eq!(size, (9058, 331, 460));
    let suffix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let slot = std::env::temp_dir().join(format!("wwo-formal-day15-{}-{suffix}.json", std::process::id()));
    let mut observed = false;
    for day in 1..=30 {
        trace_day(&mut world, day)?;
        if day == 15 { write_native_slot(&slot, &world)?; }
        observed |= world.industrial_plants().count() == 461;
    }
    assert!(observed, "461 plants not reached during the run");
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
    let replay = serde_json::to_vec(&restored.unwrap().snapshot())?;
    if replay != continuous {
        let at = replay.iter().zip(&continuous).position(|(x, y)| x != y).unwrap_or(replay.len().min(continuous.len()));
        for bytes in [&continuous, &replay] {
            eprintln!("drift at {at}: {}", String::from_utf8_lossy(&bytes[at.saturating_sub(140)..(at+100).min(bytes.len())]));
        }
    }
    assert!(continuous == replay, "15+15 snapshot drift");
    eprintln!("native 15+15 full snapshot identical, {} bytes", replay.len());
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
