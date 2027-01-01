//! V164 audit branch only. The player and simulation use the desktop entry points.
//! DATA EMPTY_OUTPUT LAST_DAY QUICK_JSON [NATIVE_SLOT_FROM_THIS_BUILD]
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Instant,
};
use wwo_map_lab::{
    formal_bootstrap::WorldBootstrap,
    formal_save::{read_native_game_slot, write_native_slot},
};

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
    if !(5..=6).contains(&args.len()) {
        return Err(io::Error::other(
            "expected DATA EMPTY_OUTPUT LAST_DAY QUICK_JSON [NATIVE_SLOT]",
        ));
    }
    let data = Path::new(&args[1]);
    let out = Path::new(&args[2]);
    let last: i64 = args[3]
        .to_string_lossy()
        .parse()
        .map_err(io::Error::other)?;
    if !(0..=35).contains(&last) || fs::read_dir(out)?.next().is_some() {
        return Err(io::Error::other(
            "expected day 0..35 and a new, empty output directory",
        ));
    }
    let config = serde_json::from_slice(&fs::read(&args[4])?).map_err(io::Error::other)?;
    let boot = WorldBootstrap::load_current_game(
        data,
        &data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg"),
    )?;
    let mut world = match args.get(5) {
        Some(slot) => read_native_game_slot(Path::new(slot), &boot)?,
        None => boot.create_at_with_quick_opening(&config)?,
    };
    if !world.administrative_markets_cached() {
        world.refresh_administrative_markets();
    }
    let minute = world.clock().snapshot().total_minutes;
    let first = minute / 1440;
    if minute % 1440 != 0 || first > last || first < 0 || (args.len() == 5 && first != 0) {
        return Err(io::Error::other("expected a midnight start"));
    }
    eprintln!(
        "OPENING {} restore={} rayon_threads={} {:?}",
        minute,
        args.len() == 6,
        rayon::current_num_threads(),
        serde_json::to_value(&config).map_err(io::Error::other)?
    );
    for day in first..=last {
        let start = Instant::now();
        if day > first {
            // One normal four-speed desktop tick per hour. No requests, grants or overrides.
            for hour in 1..=24 {
                world.advance_migrated_domains(60, &Default::default())?;
                if world.clock().snapshot().total_minutes != (day - 1) * 1440 + hour * 60 {
                    return Err(io::Error::other("incomplete world tick"));
                }
            }
        }
        let elapsed = start.elapsed().as_secs_f64();
        let tmp = out.join(format!("d{day}.staging"));
        write_native_slot(&tmp, &world)?;
        fs::rename(tmp, out.join(format!("d{day}.wwob")))?;
        let state = world.cycle_observe()?;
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
