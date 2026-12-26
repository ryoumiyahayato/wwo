//! Gameplay telemetry. Only the consumer thread touches the filesystem.
use crate::formal_clock::{ClockSnapshot, GameClock};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::Path,
    sync::{atomic::{AtomicU64, Ordering::Relaxed}, mpsc::{self, SyncSender}, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const DIRECTORY: &str = r"D:\programs\WWO\logs";
const SPIKE: Duration = Duration::from_millis(30);
static OUT: OnceLock<SyncSender<Message>> = OnceLock::new();
static MINUTE: AtomicU64 = AtomicU64::new(u64::MAX);
static SPEED: AtomicU64 = AtomicU64::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static MAX_FRAME_US: AtomicU64 = AtomicU64::new(0);
static SIM_US: AtomicU64 = AtomicU64::new(0);
static LOST: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub(crate) struct AuctionSummary {
    pub(crate) initial_candidates: u64,
    pub(crate) dequeued: u64,
    pub(crate) early_exits: u64,
    pub(crate) adopted: u64,
    pub(crate) recomputed: u64,
    pub(crate) quote_stock_calls: u64,
    pub(crate) requeued: u64,
    pub(crate) dispatched: u64,
    pub(crate) recompute_heap: u64,
    pub(crate) recompute_sea: u64,
    pub(crate) recompute_budget: u64,
    pub(crate) recompute_stale: u64,
    pub(crate) quote_stock_time: Duration,
    pub(crate) dispatch_order_time: Duration,
}

/// Fixed daily aggregate for one outcome of ordinary equipment-kit quotes.
#[derive(Clone, Copy, Default)]
pub(crate) struct QuoteKitOutcomePerf {
    pub(crate) total: Duration,
    pub(crate) max: Duration,
    /// Supplier enumeration, combination selection, post-selection recheck.
    pub(crate) phases: [Duration; 3],
    /// Entered waves, quantity trials, slot-change quotes, combination candidates.
    pub(crate) work: [u64; 4],
}

/// One completed production-methods pass, never per-site records. Counts are
/// occurrences, not quantities or currency. Durations stay at native precision
/// until the logging thread formats them in milliseconds.
#[derive(Default)]
pub(crate) struct ProductionMethodsSummary {
    pub(crate) factories_reviewed: u64,
    pub(crate) active_retrofits: u64,
    pub(crate) completed_retrofits: u64,
    pub(crate) eligibility_exits: u64,
    pub(crate) evaluated: u64,
    pub(crate) recommended: u64,
    pub(crate) candidate_factories: u64,
    pub(crate) procurement_candidates: u64,
    pub(crate) quote_kit_calls: u64,
    pub(crate) quote_kit_some: u64,
    pub(crate) quote_deadline_calls: u64,
    pub(crate) quote_deadline_some: u64,
    pub(crate) quote_diagnostic_calls: u64,
    pub(crate) quote_diagnostic_some: u64,
    pub(crate) checkout_attempts: u64,
    pub(crate) purchases: u64,
    pub(crate) begin_funded_attempts: u64,
    pub(crate) funded: u64,
    pub(crate) install_attempts: u64,
    pub(crate) installations: u64,
    pub(crate) supplier_index_time: Duration,
    pub(crate) active_retrofit_time: Duration,
    pub(crate) eligibility_time: Duration,
    pub(crate) options_time: Duration,
    pub(crate) budget_select_time: Duration,
    pub(crate) quote_kit_time: Duration,
    pub(crate) quote_deadline_time: Duration,
    pub(crate) quote_diagnostic_time: Duration,
    pub(crate) checkout_time: Duration,
    pub(crate) verify_time: Duration,
    pub(crate) begin_funded_time: Duration,
    pub(crate) install_time: Duration,
    /// Index 0 is Some (a quote, not a sale), index 1 is None.
    pub(crate) quote_kit_outcomes: [QuoteKitOutcomePerf; 2],
}

enum Message {
    DayRolloverUi(SystemTime, u64, String),
    Event(Event),
    ProductionMethods { at: SystemTime, minute: u64, summary: Box<ProductionMethodsSummary> },
    Auction { at: SystemTime, minute: u64, summary: Box<AuctionSummary> },
}

struct Event {
    at: SystemTime,
    minute: u64,
    kind: &'static str,
    stage: &'static str,
    elapsed: Duration,
}

fn prefix(out: &mut impl Write, at: SystemTime, minute: u64) -> io::Result<()> {
    write!(out, "unix_ms={} game=", at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis())?;
    if minute == u64::MAX { return write!(out, "menu"); }
    let total_minutes = minute as i64;
    let date = GameClock::restore(ClockSnapshot {
        total_minutes, minute_remainder: total_minutes % 60, subminute_millis: 0,
    })?.current_date();
    write!(out, "{:04}-{:02}-{:02}T{:02}:{:02}", date.year, date.month, date.day, date.hour, date.minute)
}

impl Event {
    fn write(&self, out: &mut impl Write) -> io::Result<()> {
        prefix(out, self.at, self.minute)?;
        writeln!(out, " {} stage={} ms={:.3}", self.kind, self.stage, self.elapsed.as_secs_f64() * 1000.)
    }
}

impl AuctionSummary {
    fn write(&self, out: &mut impl Write, at: SystemTime, minute: u64) -> io::Result<()> {
        prefix(out, at, minute)?;
        writeln!(out, concat!(
            " auction_summary initial_candidates={} dequeued={} early_exits={} adopted={} recomputed={}",
            " recompute_heap={} recompute_sea={} recompute_budget={} recompute_stale={}",
            " quote_stock_calls={} quote_stock_ms={:.3} requeued={} dispatched={} dispatch_order_ms={:.3}",
        ), self.initial_candidates, self.dequeued, self.early_exits, self.adopted, self.recomputed,
            self.recompute_heap, self.recompute_sea, self.recompute_budget, self.recompute_stale,
            self.quote_stock_calls, self.quote_stock_time.as_secs_f64() * 1000., self.requeued,
            self.dispatched, self.dispatch_order_time.as_secs_f64() * 1000.)
    }
}

impl ProductionMethodsSummary {
    fn write(&self, out: &mut impl Write, at: SystemTime, minute: u64) -> io::Result<()> {
        prefix(out, at, minute)?;
        write!(out, " production_methods_summary")?;
        for (key, count) in [
            ("factories_reviewed", self.factories_reviewed),
            ("active_retrofits", self.active_retrofits),
            ("completed_retrofits", self.completed_retrofits),
            ("eligibility_exits", self.eligibility_exits),
            ("evaluated", self.evaluated),
            ("recommended", self.recommended),
            ("candidate_factories", self.candidate_factories),
            ("procurement_candidates", self.procurement_candidates),
            ("quote_kit_calls", self.quote_kit_calls),
            ("quote_kit_some", self.quote_kit_some),
            ("quote_deadline_calls", self.quote_deadline_calls),
            ("quote_deadline_some", self.quote_deadline_some),
            ("quote_diagnostic_calls", self.quote_diagnostic_calls),
            ("quote_diagnostic_some", self.quote_diagnostic_some),
            ("checkout_attempts", self.checkout_attempts),
            ("purchases", self.purchases),
            ("begin_funded_attempts", self.begin_funded_attempts),
            ("funded", self.funded),
            ("install_attempts", self.install_attempts),
            ("installations", self.installations),
        ] {
            write!(out, " {key}={count}")?;
        }
        for (key, duration) in [
            ("supplier_index_ms", self.supplier_index_time),
            ("active_retrofit_ms", self.active_retrofit_time),
            ("eligibility_ms", self.eligibility_time),
            ("options_ms", self.options_time),
            ("budget_select_ms", self.budget_select_time),
            ("quote_kit_ms", self.quote_kit_time),
            ("quote_deadline_ms", self.quote_deadline_time),
            ("quote_diagnostic_ms", self.quote_diagnostic_time),
            ("checkout_ms", self.checkout_time),
            ("verify_ms", self.verify_time),
            ("begin_funded_ms", self.begin_funded_time),
            ("install_ms", self.install_time),
        ] {
            write!(out, " {key}={:.3}", duration.as_secs_f64() * 1000.)?;
        }
        for ((label, has_calls), group) in [
            ("some", self.quote_kit_some != 0),
            ("none", self.quote_kit_calls > self.quote_kit_some),
        ].into_iter().zip(&self.quote_kit_outcomes) {
            let ms = |d: Duration| d.as_secs_f64() * 1000.;
            write!(out, " quote_kit_{label}_total_ms={:.3} quote_kit_{label}_max_ms=", ms(group.total))?;
            if has_calls {
                write!(out, "{:.3}", ms(group.max))?;
            } else {
                write!(out, "NA")?;
            }
            for (key, duration) in ["supplier", "combination", "recheck"].into_iter().zip(group.phases) {
                write!(out, " quote_kit_{label}_{key}_ms={:.3}", ms(duration))?;
            }
            for (key, count) in ["waves", "trials", "slot_quotes", "combo_candidates"].into_iter().zip(group.work) {
                write!(out, " quote_kit_{label}_{key}={count}")?;
            }
        }
        writeln!(out)
    }
}

fn heartbeat(out: &mut impl Write, threads: usize, elapsed: Duration) -> io::Result<()> {
    prefix(out, SystemTime::now(), MINUTE.load(Relaxed))?;
    writeln!(out, " heartbeat fps={:.1} speed={} sim_ms={:.3} rayon={} max_frame_ms={:.3} dropped={}",
        FRAMES.swap(0, Relaxed) as f64 / elapsed.as_secs_f64(), SPEED.load(Relaxed),
        SIM_US.swap(0, Relaxed) as f64 / 1000., threads,
        MAX_FRAME_US.swap(0, Relaxed) as f64 / 1000., LOST.swap(0, Relaxed))
}

fn consume(rx: mpsc::Receiver<Message>, threads: usize) -> io::Result<()> {
    let directory = Path::new(DIRECTORY);
    fs::create_dir_all(directory)?;
    let latest = directory.join("wwo-perf-latest.log");
    if latest.try_exists()? {
        fs::rename(&latest, directory.join("wwo-perf-previous.log"))?;
    }
    let mut out = io::BufWriter::new(File::create_new(latest)?);
    let mut last = Instant::now();
    loop {
        let timeout = Duration::from_secs(1).saturating_sub(last.elapsed());
        match rx.recv_timeout(timeout) {
            Ok(Message::DayRolloverUi(at, minute, row)) => {
                prefix(&mut out, at, minute)?;
                writeln!(out, " day_rollover_ui {row}")?;
            }
            Ok(Message::Event(event)) => {
                event.write(&mut out)?;
                if event.kind == "spike" || event.stage == "window_close" { out.flush()?; }
            }
            Ok(Message::ProductionMethods { at, minute, summary }) => summary.write(&mut out, at, minute)?,
            Ok(Message::Auction { at, minute, summary }) => summary.write(&mut out, at, minute)?,
            Err(mpsc::RecvTimeoutError::Disconnected) => return out.flush(),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if last.elapsed() >= Duration::from_secs(1) {
            heartbeat(&mut out, threads, last.elapsed())?;
            out.flush()?;
            last = Instant::now();
        }
    }
}

pub fn start_gui() -> io::Result<()> {
    let logical = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = std::env::var("RAYON_NUM_THREADS").ok()
        .and_then(|s| s.parse().ok()).filter(|&n| n > 0)
        .unwrap_or_else(|| logical.saturating_sub(4).clamp(1, 8));
    rayon::ThreadPoolBuilder::new().num_threads(threads).build_global().map_err(io::Error::other)?;
    let (tx, rx) = mpsc::sync_channel(4096);
    std::thread::Builder::new().name("wwo-perf".into()).spawn(move || {
        if let Err(e) = consume(rx, threads) { eprintln!("WWO performance log: {e}"); }
    })?;
    let _ = OUT.set(tx);
    Ok(())
}

/// Small frontend adapter: one fixed-schema row per crossover, same bounded writer as other telemetry.
pub fn rollover_enabled() -> bool { OUT.get().is_some() }
pub fn day_rollover_ui(minute: i64, row: String) {
    if let Some(tx) = OUT.get() {
        try_send(tx, Message::DayRolloverUi(SystemTime::now(), minute as u64, row));
    }
}

pub fn clock(session: Option<(u64, u32)>) {
    let (minute, speed) = session.unwrap_or((u64::MAX, 0));
    MINUTE.store(minute, Relaxed);
    SPEED.store(speed.into(), Relaxed);
}

fn try_send(tx: &SyncSender<Message>, message: Message) {
    if tx.try_send(message).is_err() {
        LOST.fetch_add(1, Relaxed);
    }
}

fn send(kind: &'static str, stage: &'static str, minute: u64, elapsed: Duration) {
    if let Some(tx) = OUT.get() {
        try_send(tx, Message::Event(Event { at: SystemTime::now(), minute, kind, stage, elapsed }));
    }
}

pub(crate) fn auction_summary_enabled() -> bool { OUT.get().is_some() }

pub(crate) fn auction_summary(minute: i64, summary: AuctionSummary) {
    if let Some(tx) = OUT.get() {
        try_send(tx, Message::Auction {
            at: SystemTime::now(), minute: minute as u64, summary: Box::new(summary),
        });
    }
}

pub(crate) fn production_methods_summary_enabled() -> bool { OUT.get().is_some() }

pub(crate) fn production_methods_summary(minute: i64, summary: ProductionMethodsSummary) {
    if let Some(tx) = OUT.get() {
        try_send(tx, Message::ProductionMethods {
            at: SystemTime::now(), minute: minute as u64, summary: Box::new(summary),
        });
    }
}

pub struct Span(&'static str, Instant);

pub fn span(stage: &'static str) -> Span { Span(stage, Instant::now()) }

impl Drop for Span {
    fn drop(&mut self) {
        let elapsed = self.1.elapsed();
        if self.0 == "frame" {
            FRAMES.fetch_add(1, Relaxed);
            MAX_FRAME_US.fetch_max(elapsed.as_micros() as u64, Relaxed);
        }
        if elapsed > SPIKE || self.0 == "window_close" {
            send(if elapsed > SPIKE { "spike" } else { "event" }, self.0, MINUTE.load(Relaxed), elapsed);
        }
    }
}

pub(crate) fn simulation(minute: i64, elapsed: Duration) {
    SIM_US.fetch_add(elapsed.as_micros() as u64, Relaxed);
    send("slot", "advance_migrated_domains", minute as u64, elapsed);
}

pub(crate) fn stage(minute: i64, name: &'static str, elapsed: Duration) {
    send("settlement", name, minute as u64, elapsed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_perf_log_format() {
        let mut out = Vec::new();
        Event { at: UNIX_EPOCH + Duration::from_millis(123), minute: 31 * 1440 + 1425,
            kind: "spike", stage: "region_click", elapsed: Duration::from_micros(30001) }
            .write(&mut out).unwrap();
        heartbeat(&mut out, 8, Duration::from_secs(1)).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.lines().next().unwrap(),
            "unix_ms=123 game=1900-02-01T23:45 spike stage=region_click ms=30.001");
        assert!(text.contains("heartbeat fps=") && text.contains(" speed=") && text.contains(" sim_ms="));
        assert!(text.contains(" rayon=8 max_frame_ms=") && text.contains(" dropped="));
        assert!(DIRECTORY.starts_with(r"D:\"));
    }
}
