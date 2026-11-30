//! cargo run --release --no-default-features --bin wwo-headless-sim -- --years 10 --export-csv decade.csv
use std::{env, fs::File, io::{self, BufWriter, Write}, path::PathBuf, time::{Duration, Instant}};
use wwo_map_lab::{calendar::month_length, formal_bootstrap::{headless::Snapshot, WorldBootstrap}};

const USAGE: &str = "wwo-headless-sim [--years N | --days N] [--seed U64] [--export-csv PATH]";
fn bad(message: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message.into()) }

fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let mut duration = None;
    let mut seed: u64 = 0;
    let mut path = None;
    while let Some(arg) = args.next() {
        if arg == "--help" || arg == "-h" { println!("{USAGE}"); return Ok(()); }
        let v = args.next().ok_or_else(|| bad(USAGE))?;
        match arg.as_str() {
            "--days" | "--years" if duration.is_none() => {
                let n = v.parse::<u32>().map_err(|_| bad(USAGE))?;
                if n == 0 { return Err(bad("duration must be positive")); }
                duration = Some(if arg == "--years" { days_for_years(n)? } else { n });
            }
            "--seed" => seed = v.parse().map_err(|_| bad(USAGE))?,
            "--export-csv" if path.is_none() => path = Some(PathBuf::from(v)),
            _ => return Err(bad(USAGE)),
        }
    }
    let days = duration.unwrap_or(days_for_years(10)?);
    let source_data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let data = env::var_os("WWO_DATA_DIR").map(PathBuf::from).unwrap_or(source_data);
    let boot = WorldBootstrap::load_from(&data)?;
    let mut world = boot.create_seeded("country_fra", seed)?;
    let mut out = path.map(File::create).transpose()?.map(BufWriter::new);
    let mut last = 0;
    let mut dispatches = Vec::<u64>::with_capacity(31);
    let mut productive_sites = std::collections::BTreeSet::new();
    let mut plant_days = 0_u64;
    let mut elapsed = Duration::ZERO;
    let start = Instant::now();
    for day in 0..=days {
        if day != 0 {
            let clock = Instant::now();
            world.advance_headless_day().map_err(|e| io::Error::other(format!("settling day {day}: {e}")))?;
            elapsed += clock.elapsed();
            dispatches.push(world.intercontinental_dispatches()?);
            for site in world.productive_sites() {
                plant_days += 1;
                productive_sites.insert(site.to_owned());
            }
        }
        if matches!(day, 365 | 1095 | 1461) { world.observe_industrial_constraints(); }
        let d = world.clock().current_date();
        if d.day != 1 && day != days { continue; }
        let mut row = world.macro_snapshot()?;
        if day == 0 && days >= 365 && row["districts"] == "0" {
            return Err(bad("the annual run requires the official administrative catalogue in WWO_DATA_DIR/maps"));
        }
        if day == 0 && days >= 3652 && row["construction_parcels"] == "0" {
            return Err(bad("the decade run requires the official city parcel inventory in WWO_DATA_DIR/city-models"));
        }
        row.insert("interval_operating_sites".into(), productive_sites.len().to_string());
        row.insert("interval_plant_days".into(), plant_days.to_string());
        let rss = std::fs::read_to_string("/proc/self/status").ok().and_then(|status| {
            status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?
                .split_whitespace().next().map(str::to_owned)
        });
        row.insert("rss_kib".into(), rss.unwrap_or_default());
        row.insert("date".into(), format!("{:04}-{:02}-{:02}",d.year,d.month,d.day));
        row.insert("day".into(), day.to_string());
        row.insert("seed".into(), seed.to_string());
        row.insert("interval_days".into(), (day-last).to_string());
        row.insert("intercontinental_dispatches".into(), dispatches.iter().sum::<u64>().to_string());
        // Delimit counts within the monthly field without breaking the CSV
        // column structure. Entry 0 is the day after the preceding boundary.
        row.insert("daily_intercontinental_dispatches".into(),
            dispatches.iter().map(u64::to_string).collect::<Vec<_>>().join("|"));
        row.insert("step_ms".into(), (elapsed.as_secs_f64()*1000.).to_string());
        if day == 0 {
            eprintln!("opening: {} sovereigns, {} level-2 districts, {} banks",row["sovereigns"],row["districts"],row["banks"]);
        }
        if let Some(w) = &mut out { write_row(w,&row,day==0)?; }
        eprintln!("{} day={day}/{days} step_ms={:.1} world_population={} entities={}",row["date"],elapsed.as_secs_f64()*1000.,row["population_world"],row["entities"]);
        elapsed = Duration::ZERO;
        dispatches.clear();
        productive_sites.clear();
        plant_days = 0;
        last = day;
    }
    println!("completed {days} days, seed {seed}, wall {:.3}s",start.elapsed().as_secs_f64());
    Ok(())
}

fn write_row(w: &mut impl Write, row: &Snapshot, header: bool) -> io::Result<()> {
    if header { writeln!(w, "{}",row.keys().map(String::as_str).collect::<Vec<_>>().join(","))?; }
    writeln!(w, "{}",row.values().map(String::as_str).collect::<Vec<_>>().join(","))?;
    w.flush()
}

fn days_for_years(years: u32) -> io::Result<u32> {
    // Gregorian leap count in [1900, 1900 + years). Use whole cycles for large inputs.
    let cycles = u64::from(years / 400);
    let remainder = years % 400;
    let days: u64 = (1900..1900 + remainder as i32).map(|y| 365 + u64::from(month_length(y,2)-28)).sum();
    (cycles * 146097 + days).try_into().map_err(|_| bad("duration exceeds supported character dates"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gregorian_decade() {
        assert_eq!(days_for_years(10).unwrap(),3652);
        assert_eq!(days_for_years(400).unwrap(),146097);
    }
    #[test]
    fn ninety_native_days_conserve_cash() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut w = WorldBootstrap::load_from(&root).unwrap().create_seeded("german_empire",42).unwrap();
        for _ in 0..90 { w.advance_headless_day().unwrap(); }
        assert_eq!(w.clock().current_day(),90);
    }
}
