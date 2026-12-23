//! Opt-in native-world observation. No scenario edits or player orders.
use super::{baseline_metrics::{self, BaselineObserver, BaselineSample}, InitialWorld, WorldBootstrap};
use crate::formal_clock::{ClockSnapshot, GameClock, FIXED_STEP_MILLIS, MINUTES_PER_DAY};
use serde::Serialize;
use std::{collections::BTreeMap, ffi::OsString, fs, io::{self, Write}, panic::{catch_unwind, AssertUnwindSafe}, path::PathBuf, time::Instant};

const DEFAULT_OUTPUT: &str = "local-artifacts/world-data-audit/wave7/wave7_b1_baseline_metrics.json";
const HELP: &str = "wwo-formal-state baseline [--days 3650] [--sample-every 30] [--output PATH] [--time-budget-seconds 1200] [--fallback-days 1095]\nRun from the repository root or set WWO_DATA_DIR to the native data directory. A zero time budget disables the limit. Day zero is the untouched native opening. Long runs are never part of default cargo test.";

#[derive(Debug)]
struct Options {
    days: u32,
    sample_every: u32,
    output: PathBuf,
    time_budget_seconds: u64,
    fallback_days: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self { days: 3650, sample_every: 30, output: DEFAULT_OUTPUT.into(), time_budget_seconds: 1200, fallback_days: 1095 }
    }
}

impl Options {
    fn parse(args: impl Iterator<Item = OsString>) -> io::Result<Option<Self>> {
        let mut result = Self::default();
        let mut args = args.peekable();
        while let Some(flag) = args.next() {
            if flag == "--help" || flag == "-h" { return Ok(None); }
            let value = args.next().ok_or_else(|| invalid(format!("missing value for {}", flag.to_string_lossy())))?;
            if flag == "--output" { result.output = value.into(); continue; }
            let number = value.to_str().and_then(|v| v.parse::<u64>().ok())
                .ok_or_else(|| invalid(format!("invalid value for {}", flag.to_string_lossy())))?;
            match flag.to_str() {
                Some("--days") => result.days = u32::try_from(number).map_err(|_| invalid("days exceed the native clock range"))?,
                Some("--sample-every") => result.sample_every = u32::try_from(number).map_err(|_| invalid("sample interval too large"))?,
                Some("--time-budget-seconds") => result.time_budget_seconds = number,
                Some("--fallback-days") => result.fallback_days = u32::try_from(number).map_err(|_| invalid("fallback days too large"))?,
                _ => return Err(invalid(format!("unknown option {}", flag.to_string_lossy()))),
            }
        }
        if result.days == 0 || result.sample_every == 0 || result.fallback_days == 0 {
            return Err(invalid("days, sample-every and fallback-days must be positive"));
        }
        if result.output.as_os_str().is_empty() { return Err(invalid("output path is empty")); }
        Ok(Some(result))
    }
}

fn invalid(message: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidInput, message.into()) }

#[derive(Serialize)]
struct Failure { day: u32, date: String, phase: String, message: String }

#[derive(Default, Serialize)]
struct Performance {
    elapsed_seconds: f64,
    bootstrap_seconds: f64,
    simulation_seconds: f64,
    observation_seconds: f64,
    output_seconds: f64,
    days_per_second: f64,
    wall_days_per_second: f64,
    slowest_day: u32,
    slowest_day_seconds: f64,
    hotspots: Vec<Hotspot>,
}

#[derive(Serialize)]
struct Hotspot { name: &'static str, seconds: f64 }

#[derive(Serialize)]
struct BaselineRun {
    schema: &'static str,
    source_commit: String,
    base_main_commit: String,
    requested_days: u32,
    completed_days: u32,
    status: &'static str,
    error: Option<Failure>,
    start_date: String,
    end_date: String,
    sample_interval_days: u32,
    time_budget_seconds: u64,
    fallback_days: u32,
    profile: String,
    overflow_checks: String,
    runtime_coverage: serde_json::Value,
    metric_definitions: serde_json::Value,
    performance: Performance,
    samples: Vec<BaselineSample>,
    daily_metrics: Vec<BaselineSample>,
}

fn date(clock: GameClock) -> String {
    let d = clock.current_date();
    format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

fn protected<T>(operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    match catch_unwind(AssertUnwindSafe(operation)) {
        Ok(value) => value,
        Err(payload) => {
            let message = payload.downcast_ref::<String>().map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied()).unwrap_or("non-string panic payload");
            Err(io::Error::other(format!("native panic (including checked integer overflow): {message}")))
        }
    }
}

/// Follow the same clock and battle path as the native host; never conclude a battle here.
fn advance_to_midnight(world: &mut InitialWorld, day: u32, managed: &BTreeMap<String, u64>, started: Instant, budget: u64) -> io::Result<()> {
    let target = i64::from(day) * MINUTES_PER_DAY;
    let target_clock = GameClock::restore(ClockSnapshot { total_minutes: target, minute_remainder: 0, subminute_millis: 0 })?;
    loop {
        let before = world.clock().snapshot();
        if before.total_minutes == target && before.subminute_millis == 0 { return Ok(()); }
        if before.total_minutes >= target { return Err(io::Error::other("native clock overshot the observation boundary")); }
        if budget > 0 && started.elapsed().as_secs_f64() >= budget as f64 {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "observation time budget reached during a native day"));
        }
        let was_fighting = world.land_battle_in_progress();
        if was_fighting {
            let remaining_millis = (target - before.total_minutes) as u64 * 60_000 - u64::from(before.subminute_millis);
            // A one-minute batch retains native 50 ms combat resolution and promptly detects stalls.
            let steps = (remaining_millis / FIXED_STEP_MILLIS).min(60_000 / FIXED_STEP_MILLIS);
            world.advance_active_land_battle(steps, None, Default::default())?;
        } else {
            // Reuse the public entry's pending-battle check, then the native exact
            // target method. Adding integer minutes would retain a battle's partial
            // minute and miss midnight after combat ends between minute boundaries.
            world.start_pending_army_battle()?;
            if !world.land_battle_in_progress() { world.advance_migrated_domains_to(target_clock, managed)?; }
        }
        let after = world.clock().snapshot();
        if after == before && (was_fighting || !world.land_battle_in_progress()) {
            return Err(io::Error::other("native world made no clock progress"));
        }
    }
}

impl BaselineRun {
    fn checkpoint(&mut self, options: &Options, started: Instant, phase_micros: [u128; 12]) -> io::Result<()> {
        self.performance.elapsed_seconds = started.elapsed().as_secs_f64();
        let p = &mut self.performance;
        p.days_per_second = if p.simulation_seconds > 0.0 { f64::from(self.completed_days) / p.simulation_seconds } else { 0.0 };
        let wall = p.simulation_seconds + p.observation_seconds + p.output_seconds;
        p.wall_days_per_second = if wall > 0.0 { f64::from(self.completed_days) / wall } else { 0.0 };
        p.hotspots.clear();
        if cfg!(feature = "baseline-profile") {
            let names = ["wages_and_work", "enterprise_and_organization", "named_livelihood", "character_health_and_actions", "industry_markets_and_monthly_population",
                "settle_day_tail", "daily_navy_orders_construction", "daily_ai_review", "daily_finance_households_organizations",
                "daily_army_crises", "administrative_market_refresh", "boundary_actions_events"];
            for (name, micros) in names.into_iter().zip(phase_micros) {
                p.hotspots.push(Hotspot { name, seconds: micros as f64 / 1_000_000.0 });
            }
        }
        let attributed: f64 = p.hotspots.iter().map(|h| h.seconds).sum();
        p.hotspots.push(Hotspot { name: "unattributed_native", seconds: (p.simulation_seconds - attributed).max(0.0) });
        p.hotspots.push(Hotspot { name: "observation", seconds: p.observation_seconds });
        p.hotspots.push(Hotspot { name: "previous_checkpoint_io", seconds: p.output_seconds });
        let write_started = Instant::now();
        if let Some(parent) = options.output.parent().filter(|p| !p.as_os_str().is_empty()) { fs::create_dir_all(parent)?; }
        let temporary = options.output.with_extension("json.tmp");
        let mut file = io::BufWriter::new(fs::File::create(&temporary)?);
        serde_json::to_writer(&mut file, self)?;
        file.write_all(b"\n")?;
        file.flush()?;
        drop(file);
        fs::rename(&temporary, &options.output)?;
        self.performance.output_seconds += write_started.elapsed().as_secs_f64();
        Ok(())
    }

    fn fail(&mut self, day: u32, clock: GameClock, phase: &str, error: io::Error) {
        self.status = if error.kind() == io::ErrorKind::TimedOut { "time_budget_exceeded" } else { "failed" };
        self.error = Some(Failure { day, date: date(clock), phase: phase.into(), message: error.to_string() });
    }
}

pub fn run_cli(args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let Some(options) = Options::parse(args)? else { println!("{HELP}"); return Ok(()); };
    let started = Instant::now();
    let runtime_coverage = if let Some(path) = std::env::var_os("WWO_BASELINE_PREPARATION") {
        serde_json::from_slice(&fs::read(path)?)?
    } else { serde_json::json!({"preparation": "unreported; inspect the installed native catalogue"}) };
    let mut run = BaselineRun {
        schema: "wwo_wave7_b1_baseline_v1",
        source_commit: std::env::var("WWO_BASELINE_SOURCE_COMMIT").unwrap_or_else(|_| "unreported".into()),
        base_main_commit: std::env::var("WWO_BASELINE_BASE_MAIN").unwrap_or_else(|_| "unreported".into()),
        requested_days: options.days, completed_days: 0, status: "running", error: None,
        start_date: "1900-01-01".into(), end_date: "1900-01-01".into(), sample_interval_days: options.sample_every,
        time_budget_seconds: options.time_budget_seconds, fallback_days: options.fallback_days,
        profile: std::env::var("WWO_BASELINE_BUILD_PROFILE").unwrap_or_else(|_| "unreported".into()),
        overflow_checks: std::env::var("WWO_BASELINE_OVERFLOW_CHECKS").unwrap_or_else(|_| "unreported".into()),
        runtime_coverage,
        metric_definitions: baseline_metrics::metric_definitions(),
        performance: Performance::default(), samples: Vec::new(), daily_metrics: Vec::new(),
    };
    #[cfg(feature = "baseline-profile")]
    let mut phase_micros = [0_u128; 12];
    #[cfg(not(feature = "baseline-profile"))]
    let phase_micros = [0_u128; 12];
    // Personal selection chooses one identity in the unmodified global opening.
    let bootstrap = protected(|| {
        let bootstrap = if std::env::var_os("WWO_DATA_DIR").is_none()
            && std::path::Path::new("data/historical_population_1900/runtime-manifest.json").is_file() {
            WorldBootstrap::load_from(std::path::Path::new("data"))?
        } else { WorldBootstrap::load()? };
        bootstrap.create("country_fra")
    });
    run.performance.bootstrap_seconds = started.elapsed().as_secs_f64();
    let mut world = match bootstrap {
        Ok(world) => world,
        Err(error) => {
            run.fail(0, GameClock::default(), "bootstrap", error);
            run.checkpoint(&options, started, phase_micros)?;
            return Err(io::Error::other("native bootstrap failed; diagnostic JSON saved"));
        }
    };
    let observer = match protected(|| BaselineObserver::new(&world)) {
        Ok(observer) => observer,
        Err(error) => {
            run.fail(0, world.clock(), "opening_observer", error);
            run.checkpoint(&options, started, phase_micros)?;
            return Err(io::Error::other("native opening observation failed; diagnostic JSON saved"));
        }
    };
    let managed = BTreeMap::new();
    let loop_started = Instant::now();
    for day in 0..=options.days {
        if day > 0 {
            #[cfg(feature = "baseline-profile")]
            super::step::day_measurement::enable();
            let tick = Instant::now();
            let outcome = protected(|| advance_to_midnight(&mut world, day, &managed, loop_started, options.time_budget_seconds));
            let seconds = tick.elapsed().as_secs_f64();
            run.performance.simulation_seconds += seconds;
            if seconds > run.performance.slowest_day_seconds {
                run.performance.slowest_day = day;
                run.performance.slowest_day_seconds = seconds;
            }
            #[cfg(feature = "baseline-profile")]
            {
                for (total, micros) in phase_micros[..5].iter_mut().zip(super::step::day_measurement::take()) { *total += micros; }
                for (total, micros) in phase_micros[5..].iter_mut().zip(super::step::day_measurement::take_extra()) { *total += micros; }
            }
            if let Err(error) = outcome { run.fail(day, world.clock(), "native_advance", error); break; }
        }
        let observing = Instant::now();
        let sample = protected(|| observer.observe(&world, i64::from(day)));
        run.performance.observation_seconds += observing.elapsed().as_secs_f64();
        let sample = match sample {
            Ok(sample) => sample,
            Err(error) => { run.fail(day, world.clock(), "daily_observation", error); break; }
        };
        run.completed_days = day;
        run.end_date = date(world.clock());
        let seconds = loop_started.elapsed().as_secs_f64();
        let at_fallback = day == options.fallback_days && day < options.days;
        let budget = options.time_budget_seconds as f64;
        if day == options.days { run.status = "completed"; }
        else if at_fallback && budget > 0.0 && seconds * f64::from(options.days) / f64::from(day) > budget {
            run.status = "fallback_projected_budget";
        } else if budget > 0.0 && seconds >= budget {
            run.status = "time_budget_exceeded";
        }
        let checkpoint = day % options.sample_every == 0 || at_fallback || run.status != "running";
        if checkpoint { run.samples.push(sample.clone()); }
        run.daily_metrics.push(sample);
        if checkpoint {
            run.checkpoint(&options, started, phase_micros)?;
            println!("wave7_b1 day={day}/{} date={} status={} native_days_per_second={:.3} elapsed_seconds={:.3}",
                options.days, run.end_date, run.status, run.performance.days_per_second, run.performance.elapsed_seconds);
        }
        if run.status != "running" { break; }
    }
    if run.error.is_some() {
        if let Some(last) = run.daily_metrics.last() {
            if run.samples.last().is_none_or(|sample| sample.day != last.day) { run.samples.push(last.clone()); }
        }
        run.checkpoint(&options, started, phase_micros)?;
    }
    if run.status == "failed" {
        return Err(io::Error::other(format!("native baseline failed: {}; diagnostic JSON saved", run.error.as_ref().unwrap().message)));
    }
    if run.completed_days < options.days.min(options.fallback_days) {
        return Err(io::Error::other("time budget ended before the requested minimum baseline; partial JSON saved"));
    }
    println!("wave7_b1 metrics={}", options.output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> io::Result<Option<Options>> { Options::parse(args.iter().map(OsString::from)) }

    #[test]
    fn baseline_arguments_reject_invalid_runs() {
        for args in [vec!["--days", "0"], vec!["--days", "-1"], vec!["--sample-every", "0"], vec!["--days"], vec!["--unknown", "2"], vec!["--fallback-days", "0"]] {
            assert!(parse(&args).is_err(), "{args:?}");
        }
        let options = parse(&["--days", "61", "--sample-every", "30", "--time-budget-seconds", "0"]).unwrap().unwrap();
        assert_eq!(options.days, 61);
        assert_eq!(options.time_budget_seconds, 0);
        assert!(parse(&["--help"]).unwrap().is_none());
    }

    #[test]
    fn baseline_panic_is_a_reportable_failure() {
        let error = protected::<()>(|| panic!("overflow on native day")).unwrap_err();
        assert!(error.to_string().contains("overflow on native day"));
    }
}
