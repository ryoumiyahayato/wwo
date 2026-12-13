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
static OUT: OnceLock<SyncSender<Event>> = OnceLock::new();
static MINUTE: AtomicU64 = AtomicU64::new(u64::MAX);
static SPEED: AtomicU64 = AtomicU64::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static MAX_FRAME_US: AtomicU64 = AtomicU64::new(0);
static SIM_US: AtomicU64 = AtomicU64::new(0);
static LOST: AtomicU64 = AtomicU64::new(0);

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

fn heartbeat(out: &mut impl Write, threads: usize, elapsed: Duration) -> io::Result<()> {
    prefix(out, SystemTime::now(), MINUTE.load(Relaxed))?;
    writeln!(out, " heartbeat fps={:.1} speed={} sim_ms={:.3} rayon={} max_frame_ms={:.3} dropped={}",
        FRAMES.swap(0, Relaxed) as f64 / elapsed.as_secs_f64(), SPEED.load(Relaxed),
        SIM_US.swap(0, Relaxed) as f64 / 1000., threads,
        MAX_FRAME_US.swap(0, Relaxed) as f64 / 1000., LOST.swap(0, Relaxed))
}

fn consume(rx: mpsc::Receiver<Event>, threads: usize) -> io::Result<()> {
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
            Ok(event) => {
                event.write(&mut out)?;
                if event.kind == "spike" || event.stage == "window_close" { out.flush()?; }
            }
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

pub fn clock(session: Option<(u64, u32)>) {
    let (minute, speed) = session.unwrap_or((u64::MAX, 0));
    MINUTE.store(minute, Relaxed);
    SPEED.store(speed.into(), Relaxed);
}

fn send(kind: &'static str, stage: &'static str, minute: u64, elapsed: Duration) {
    if let Some(tx) = OUT.get() {
        if tx.try_send(Event { at: SystemTime::now(), minute, kind, stage, elapsed }).is_err() {
            LOST.fetch_add(1, Relaxed);
        }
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
