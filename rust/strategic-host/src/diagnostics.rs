//! Local, structured diagnostics shared by asset loaders, the host and save readers.
//! Sources compiled into the executable are deliberately distinct from runtime files.
use serde::{Deserialize, Serialize};
use std::{
    error::Error, fmt, fs, io,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering}, Mutex, MutexGuard, OnceLock, TryLockError},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity { Info, Warning, Error, Fatal }

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: Severity,
    pub module: String,
    pub stage: String,
    pub source_path: Option<String>,
    pub record_id: Option<String>,
    #[serde(default)]
    pub field: Option<String>,
    pub dependency_id: Option<String>,
    pub expected: Option<String>,
    pub actual: Option<String>,
    pub impact: String,
    pub cause: String,
}

impl Diagnostic {
    pub fn error(code: &str, module: &str, stage: &str, impact: &str, cause: impl ToString) -> Self {
        Self {
            code: code.into(), severity: Severity::Error, module: module.into(), stage: stage.into(),
            source_path: None, record_id: None, field: None, dependency_id: None, expected: None, actual: None,
            impact: impact.into(), cause: cause.to_string(),
        }
    }

    pub fn warning(code: &str, module: &str, stage: &str, impact: &str, cause: impl ToString) -> Self {
        Self { severity: Severity::Warning, ..Self::error(code, module, stage, impact, cause) }
    }

    pub fn with_path(mut self, path: impl AsRef<Path>) -> Self {
        self.source_path = Some(absolute_path(path.as_ref()).display().to_string()); self
    }
    pub fn with_record(mut self, id: impl Into<String>) -> Self { self.record_id = Some(id.into()); self }
    pub fn with_field(mut self, field: impl Into<String>) -> Self { self.field = Some(field.into()); self }
    pub fn with_dependency(mut self, id: impl Into<String>) -> Self { self.dependency_id = Some(id.into()); self }
    pub fn with_expected(mut self, value: impl Into<String>) -> Self { self.expected = Some(value.into()); self }
    pub fn with_actual(mut self, value: impl Into<String>) -> Self { self.actual = Some(value.into()); self }
    pub fn embedded(mut self, source: &str) -> Self {
        self.source_path = Some(format!("embedded:{source} (build {})", build_version())); self
    }
    pub fn into_io(self) -> io::Error {
        let mut report = DiagnosticReport::new(&self.stage);
        report.push(self);
        report.into_io()
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{:?}/{}] {}", self.severity, self.code, self.module)?;
        if let Some(record) = &self.record_id { write!(f, "/{record}")?; }
        if let Some(field) = &self.field { write!(f, " · {field}")?; }
        if let Some(path) = &self.source_path { write!(f, " → {path}")?; }
        if let Some(dependency) = &self.dependency_id { write!(f, " → {dependency}")?; }
        write!(f, " → {} → {}", self.impact, self.cause)?;
        if let Some(expected) = &self.expected { write!(f, "；预期：{expected}")?; }
        if let Some(actual) = &self.actual { write!(f, "；实际：{actual}")?; }
        write!(f, " [{}]", self.stage)
    }
}
impl Error for Diagnostic {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiagnosticReport {
    pub stage: String,
    pub diagnostics: Vec<Diagnostic>,
}

impl DiagnosticReport {
    pub fn new(stage: &str) -> Self { Self { stage: stage.into(), diagnostics: Vec::new() } }
    pub fn push(&mut self, diagnostic: Diagnostic) {
        if !self.diagnostics.contains(&diagnostic) { self.diagnostics.push(diagnostic); }
    }
    pub fn extend(&mut self, diagnostics: impl IntoIterator<Item = Diagnostic>) {
        for diagnostic in diagnostics { self.push(diagnostic); }
    }
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(|d| matches!(d.severity, Severity::Error | Severity::Fatal))
    }
    pub fn is_empty(&self) -> bool { self.diagnostics.is_empty() }
    pub fn into_io(self) -> io::Error { io::Error::other(self) }

    /// Preserve typed reports through io::Error and other error-source wrappers.
    pub fn from_error(stage: &str, error: &(dyn Error + 'static)) -> Self {
        let mut current = Some(error);
        for _ in 0..32 {
            let Some(error) = current else { break; };
            if let Some(report) = error.downcast_ref::<Self>() { return report.clone(); }
            if let Some(diagnostic) = error.downcast_ref::<Diagnostic>() {
                let mut report = Self::new(stage); report.push(diagnostic.clone()); return report;
            }
            current = if let Some(io) = error.downcast_ref::<io::Error>() {
                io.get_ref().map(|inner| inner as &(dyn Error + 'static))
            } else { error.source() };
        }
        let mut report = Self::new(stage);
        report.push(Diagnostic::error("RUNTIME_FAILURE", "runtime", stage,
            "当前操作无法完成", error));
        report
    }
}

impl fmt::Display for DiagnosticReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "WWO 诊断 · {} · {} 项", self.stage, self.diagnostics.len())?;
        for diagnostic in &self.diagnostics { writeln!(f, "{diagnostic}")?; }
        Ok(())
    }
}
impl Error for DiagnosticReport {}

#[derive(Default)]
struct RuntimeContext { stage: String, data_root: Option<String>, diagnostics: Vec<Diagnostic> }
static CONTEXT: Mutex<RuntimeContext> = Mutex::new(RuntimeContext {
    stage: String::new(), data_root: None, diagnostics: Vec::new(),
});
static INITIAL_DATA_ROOT: OnceLock<String> = OnceLock::new();

fn try_context() -> Option<MutexGuard<'static, RuntimeContext>> {
    match CONTEXT.try_lock() {
        Ok(context) => Some(context),
        Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

pub fn build_version() -> String {
    let raw = include_str!(concat!(env!("OUT_DIR"), "/wwo-build-id.txt")).trim();
    let commit = raw.split('|').nth(1).unwrap_or("unknown");
    let short = commit.get(..9).unwrap_or(commit);
    format!("{} | {short} | {raw}", env!("WWO_DISPLAY_VERSION"))
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() { path.to_owned() }
    else { std::env::current_dir().map_or_else(|_| path.to_owned(), |cwd| cwd.join(path)) }
}

pub fn set_stage(stage: &str) {
    if let Ok(mut context) = CONTEXT.lock() { context.stage = stage.into(); }
}
pub fn set_data_root(root: &Path) {
    let root = absolute_path(root).display().to_string();
    // A fatal snapshot can still identify the configured root while CONTEXT is held.
    let _ = INITIAL_DATA_ROOT.set(root.clone());
    if let Ok(mut context) = CONTEXT.lock() { context.data_root = Some(root); }
}
pub fn current_stage() -> String {
    try_context().map_or_else(|| "runtime.context_unavailable".into(), |context| {
        if context.stage.is_empty() { "startup.entry".into() } else { context.stage.clone() }
    })
}
// These mutations are for normal operation. Fatal reporting uses try_context directly
// and merges the supplied report without attempting to record through a held mutex.
pub fn record(diagnostic: Diagnostic) {
    if let Ok(mut context) = CONTEXT.lock() {
        if !context.diagnostics.contains(&diagnostic) { context.diagnostics.push(diagnostic); }
    }
}
pub fn record_report(report: &DiagnosticReport) {
    if let Ok(mut context) = CONTEXT.lock() {
        for diagnostic in &report.diagnostics {
            if !context.diagnostics.contains(diagnostic) { context.diagnostics.push(diagnostic.clone()); }
        }
    }
}
pub fn current_report() -> DiagnosticReport {
    // A panic can occur while another thread is updating diagnostic context.
    // Never wait on that mutex from the fatal reporting path.
    try_context().map_or_else(|| {
        let mut report = DiagnosticReport::new("runtime.context_unavailable");
        report.push(Diagnostic::warning("DIAGNOSTIC_CONTEXT_UNAVAILABLE", "diagnostics", "runtime.report",
            "先前诊断上下文暂不可读取；本次传入的错误列表仍完整保留。", "diagnostic context is in use"));
        report
    }, |context| DiagnosticReport { stage: context.stage.clone(), diagnostics: context.diagnostics.clone() })
}

#[derive(Debug)]
pub struct ReportWriteResult { pub path: Option<PathBuf>, pub errors: Vec<String> }
impl fmt::Display for ReportWriteResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(path) => writeln!(f, "诊断报告：{}", path.display())?,
            None => writeln!(f, "诊断报告未能保存。")?,
        }
        for error in &self.errors { writeln!(f, "保存位置不可用：{error}")?; }
        Ok(())
    }
}

fn session_id() -> String {
    static SESSION: AtomicU64 = AtomicU64::new(0);
    let now = u64::try_from(unix_millis()).unwrap_or(u64::MAX).max(1);
    let timestamp = SESSION.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed)
        .map_or_else(|existing| existing, |_| now);
    format!("{timestamp}-{}", std::process::id())
}
fn unix_millis() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis()) }

pub fn persist_current_report() -> ReportWriteResult { persist_report(&current_report()) }

/// No GUI, renderer, logger locks or game assets are needed to save a report.
pub fn persist_report(report: &DiagnosticReport) -> ReportWriteResult {
    #[derive(Serialize)]
    struct SavedReport<'a> {
        timestamp_unix_ms: u128, build: String, executable: Option<String>, data_root: Option<String>,
        operating_system: &'static str, process_id: u32, report: &'a DiagnosticReport,
    }
    let saved = SavedReport {
        timestamp_unix_ms: unix_millis(), build: build_version(),
        executable: std::env::current_exe().ok().map(|p| p.display().to_string()),
        data_root: try_context().and_then(|c| c.data_root.clone()).or_else(|| INITIAL_DATA_ROOT.get().cloned()),
        operating_system: std::env::consts::OS, process_id: std::process::id(), report,
    };
    let text = match serde_json::to_string_pretty(&saved) {
        Ok(json) => format!("{report}\n--- structured diagnostic report ---\n{json}\n"),
        Err(error) => format!("{report}\nTimestamp (Unix ms): {}\nBuild: {}\nEXE: {:?}\nData: {:?}\nOS: {}\nProcess: {}\nReport serialization: {error}\n",
            saved.timestamp_unix_ms, saved.build, saved.executable, saved.data_root, saved.operating_system, saved.process_id),
    };
    let mut result = ReportWriteResult { path: None, errors: Vec::new() };
    // A worker panic may race an ordinary warning save. Never block or let the two
    // writes truncate each other's report; the competing writer gets a separate directory.
    static WRITING: Mutex<()> = Mutex::new(());
    static CONCURRENT_REPORT: AtomicU64 = AtomicU64::new(0);
    let writing = WRITING.try_lock().ok();
    let mut session = session_id();
    if writing.is_none() {
        session.push_str(&format!("-{}", CONCURRENT_REPORT.fetch_add(1, Ordering::Relaxed)));
    }
    let mut directories = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()) {
        directories.push(absolute_path(&PathBuf::from(local)).join("WWO-Rust-Candidate/reports").join(&session));
    } else {
        result.errors.push("LOCALAPPDATA 未设置，改用临时目录".into());
    }
    let temporary = std::env::var_os("TEMP").filter(|p| !p.is_empty()).map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let temporary = absolute_path(&temporary).join("WWO-Rust-Candidate/reports").join(&session);
    if !directories.contains(&temporary) { directories.push(temporary); }
    for directory in directories {
        let path = directory.join("wwo-error-report.txt");
        let write = || -> io::Result<()> {
            fs::create_dir_all(&directory)?;
            fs::write(&path, &text)
        };
        match write() {
            Ok(()) => { result.path = Some(path); return result; }
            Err(error) => result.errors.push(format!("{} · {error}", path.display())),
        }
    }
    result
}
