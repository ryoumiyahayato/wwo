//! V164 audit branch only. The player and simulation use the desktop entry points.
//! DATA EMPTY_OUTPUT LAST_DAY QUICK_JSON [NATIVE_SLOT_FROM_THIS_BUILD] [--sparse[=DAY,DAY,...]]
//! LAST_DAY and optional extra native save days are absolute, including after a restart.
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    path::Path,
    time::Instant,
};
use wwo_map_lab::{
    formal_bootstrap::WorldBootstrap,
    formal_save::{read_native_game_slot, write_native_slot},
};

const MAX_DAY: i64 = 365;

fn sparse_days(option: &str) -> io::Result<BTreeSet<i64>> {
    let mut days = BTreeSet::from([1, 2, 7, 35, 60, 90, 119, 120, 179, 180, 364, 365]);
    if option != "--sparse" {
        let extra = option.strip_prefix("--sparse=")
            .ok_or_else(|| io::Error::other("expected --sparse or --sparse=DAY,DAY,..."))?;
        for value in extra.split(',') {
            let day = value.parse::<i64>().ok().filter(|d| (0..=MAX_DAY).contains(d))
                .ok_or_else(|| io::Error::other("expected native save day 0..365"))?;
            days.insert(day);
        }
    }
    Ok(days)
}

fn main() -> io::Result<()> {
    std::thread::Builder::new()
        .name("world-opening".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(run)?
        .join()
        .map_err(|_| io::Error::other("world worker interrupted"))?
}

fn run() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    if !(5..=7).contains(&args.len()) {
        return Err(io::Error::other(
            "expected DATA EMPTY_OUTPUT LAST_DAY QUICK_JSON [NATIVE_SLOT] [--sparse[=DAY,DAY,...]]",
        ));
    }
    let options = &args[5..];
    let (slot, sparse) = match options {
        [] => (None, None),
        [flag] if flag.to_string_lossy().starts_with("--") =>
            (None, Some(sparse_days(&flag.to_string_lossy())?)),
        [slot] => (Some(Path::new(slot)), None),
        [slot, flag] => (Some(Path::new(slot)), Some(sparse_days(&flag.to_string_lossy())?)),
        _ => unreachable!(),
    };
    let data = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    let last: i64 = args[3]
        .to_string_lossy()
        .parse()
        .map_err(io::Error::other)?;
    if !(0..=MAX_DAY).contains(&last) || fs::read_dir(out)?.next().is_some() {
        return Err(io::Error::other(
            "expected day 0..365 and a new, empty output directory",
        ));
    }
    let config = serde_json::from_slice(&fs::read(&args[4])?).map_err(io::Error::other)?;
    let boot = WorldBootstrap::load_current_game(
        data,
        &data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg"),
    )?;
    let mut world = match slot {
        Some(slot) => read_native_game_slot(slot, &boot)?,
        None => boot.create_at_with_quick_opening(&config)?,
    };
    if !world.administrative_markets_cached() {
        world.refresh_administrative_markets();
    }
    let minute = world.clock().snapshot().total_minutes;
    let first = minute / 1440;
    if minute % 1440 != 0 || first > last || first < 0 || (slot.is_none() && first != 0) {
        return Err(io::Error::other("expected a midnight start"));
    }
    eprintln!(
        "OPENING {} restore={} rayon_threads={} {:?}",
        minute,
        slot.is_some(),
        rayon::current_num_threads(),
        serde_json::to_value(&config).map_err(io::Error::other)?
    );
    let mut prior_midnight = None;
    for day in first..=last {
        let start = Instant::now();
        let mut last_hour = None;
        if day > first {
            // One normal four-speed desktop tick per hour. No requests, grants or overrides.
            for hour in 1..=24 {
                let hour_start = (hour == 24).then(Instant::now);
                world.advance_migrated_domains(60, &Default::default())?;
                if let Some(t) = hour_start {
                    last_hour = Some(t.elapsed().as_secs_f64());
                }
                if world.clock().snapshot().total_minutes != (day - 1) * 1440 + hour * 60 {
                    return Err(io::Error::other("incomplete world tick"));
                }
            }
        }
        let elapsed = start.elapsed().as_secs_f64();
        if let Some(seconds) = last_hour {
            eprintln!("LAST_HOUR {day} {seconds}");
        }
        if day == first || day == last || day % 30 == 0
            || sparse.as_ref().is_none_or(|days| days.contains(&day))
        {
            let tmp = out.join(format!("d{day}.staging"));
            write_native_slot(&tmp, &world)?;
            fs::rename(tmp, out.join(format!("d{day}.wwob")))?;
        }
        let mut state = world.cycle_observe()?;
        // The journal buckets by calendar date. Count (previous midnight, this midnight]
        // once, including intraday events and excluding the previous closing settlement.
        let rows = world.population().recorded_population_days(None, world.clock(), 2);
        let midnight = rows.last().filter(|r| r.journal_covers_day).map(|r| (r.births, r.deaths));
        let vitals = match (prior_midnight, rows.as_slice(), midnight) {
            (Some((births, deaths)), [prev, _], Some((b, d))) if prev.journal_covers_day =>
                prev.births.checked_sub(births).zip(prev.deaths.checked_sub(deaths))
                    .map(|(x, y)| (x + b, y + d)),
            _ => None,
        };
        prior_midnight = midnight;
        state["population"] = serde_json::json!({
            "total": world.population().global_total(),
            "births": vitals.map(|v| v.0), "deaths": vitals.map(|v| v.1)
        });
        let mut file = io::BufWriter::new(fs::File::create_new(out.join(format!("d{day}.json")))?);
        serde_json::to_writer(&mut file, &state).map_err(io::Error::other)?;
        file.flush()?;
        eprintln!(
            "CHECKPOINT {day} {elapsed} {} {} {} {} {}",
            state["minute"],
            state["economic_opening"],
            state["cash_difference_centimes"],
            state["credit_difference_centimes"],
            state["market_debug"]["industry"]
        );
        if state["cash_difference_centimes"] != 0 || state["credit_difference_centimes"] != 0 {
            return Err(io::Error::other("conservation difference"));
        }
    }
    Ok(())
}
