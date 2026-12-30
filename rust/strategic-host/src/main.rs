#![cfg_attr(windows, windows_subsystem = "windows")]
use wwo_map_lab::administrative;
mod mechanical;
mod bargaining_balance_ui;
mod build_identity;
mod camera;
mod capital_landmarks;
mod city_kit;
mod city_models;
mod city_parks;
mod city_plan;
#[cfg(windows)]
mod desktop_start;
#[cfg(windows)]
mod native_start;
mod compact;
mod formal_ui;
mod market_ui;
mod lobby;
mod loading1900;
mod skin1900;
mod prologue_ui;
mod landmarks;
mod map_facilities;
mod map_markers;
mod map_release;
mod menu_theme;
mod interface;
mod overlay;
mod thematic_map;
mod logistics_ui;

#[cfg(test)]
fn load_binary_test_bootstrap() -> std::io::Result<wwo_map_lab::formal_bootstrap::WorldBootstrap> {
    // Binary tests link the normal library: use the repository's population
    // data explicitly without overriding the renderer's separate map fixture.
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    wwo_map_lab::formal_bootstrap::WorldBootstrap::load_from(&data)
}
mod pop_debug_ui;
mod politics;
mod flag_territory;
mod glb_cold_loader;
mod cold_scene;
mod render;
mod state;
mod terrain;
mod map_timing;
mod terrain_detail;
mod cargo_ship_instances;
mod transport_ribbons;
mod transport_scene;
mod transport_ui;
mod hydrology;
mod landscape;
mod landscape_cover;
mod landscape_models;
mod forest_cluster_mesh;
mod timeline;
mod ui;
mod resource_map;
mod resource_overlay;
mod freight_overlay;
mod staff_map;
#[cfg(test)]
mod wave9_overlay_export;
mod world;
mod battle_render;
mod battle_view;
mod host;

use camera::Level;
use host::{decode_rgba, font, Diagnostics, HostEvent};
use wwo_map_lab::diagnostics::{self, Diagnostic, DiagnosticReport, Severity};

fn report_fatal(make_report: impl FnOnce() -> DiagnosticReport) -> ! {
    use std::sync::atomic::{AtomicBool, Ordering};
    static REPORTING: AtomicBool = AtomicBool::new(false);
    if REPORTING.swap(true, Ordering::SeqCst) {
        // Guard report construction too: the panic hook can run while preparing a report.
        // No diagnostic locks, heap allocation, filesystem or renderer on this path.
        #[cfg(windows)]
        desktop_start::show_emergency_error();
        #[cfg(not(windows))]
        {
            use std::io::Write;
            let _ = std::io::stderr().write_all(b"WWO failed while reporting a fatal error; the report may not have been saved.\n");
        }
        std::process::exit(1);
    }
    let report = make_report();
    // Do not record through the mutable context here: the panicking thread may own it.
    let mut complete = diagnostics::current_report();
    complete.stage.clone_from(&report.stage);
    complete.extend(report.diagnostics.iter().cloned());
    #[cfg(windows)]
    desktop_start::report_fatal(&complete);
    #[cfg(not(windows))]
    {
        use std::io::Write;
        let saved = diagnostics::persist_report(&complete);
        let _ = writeln!(std::io::stderr(), "{complete}\n{saved}");
    }
    // This also terminates the process when a detached loader thread panics.
    std::process::exit(1);
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|panic| {
        report_fatal(|| {
            let stage = diagnostics::current_stage();
            let mut diagnostic = Diagnostic::error("UNRECOVERABLE_PANIC", "runtime", &stage,
                "游戏无法继续运行", format!("{panic}\n{}", std::backtrace::Backtrace::force_capture()));
            diagnostic.severity = Severity::Fatal;
            let thread = std::thread::current();
            diagnostic.record_id = Some(format!("{} ({:?})", thread.name().unwrap_or("unnamed"), thread.id()));
            if let Some(location) = panic.location() {
                diagnostic = diagnostic.embedded(location.file())
                    .with_actual(format!("line {}, column {}", location.line(), location.column()));
            }
            let mut report = DiagnosticReport::new(&stage);
            report.push(diagnostic);
            report
        });
    }));
}

fn main() {
    // Apply the isolated build's home before the splash and all worker
    // threads. This also covers double-clicks without an observing launcher.
    #[cfg(windows)]
    if let Some(directory) = option_env!("WWO_ISOLATED_LOCAL_ROOT") {
        std::env::set_var("LOCALAPPDATA", std::path::Path::new(directory).join("profiles"));
        if std::env::var_os("WWO_RUST_PROFILE").is_none() {
            std::env::set_var("WWO_RUST_PROFILE", "OrganizationLocal");
        }
    }
    install_panic_hook();
    diagnostics::set_stage("startup.entry");
    let second = std::env::args_os().nth(1);
    #[cfg(windows)]
    if second.is_some() {
        desktop_start::attach_parent_console();
    }
    if second.is_some_and(|arg| arg == "--version") {
        println!("wwo-map-lab {}", build_identity::display());
        return;
    }
    let result = || -> Result<(), Box<dyn std::error::Error>> {
        #[cfg(windows)]
        let _splash = if !std::env::args_os().any(|arg|arg=="--terrain-review"||arg=="--background"||arg=="--offscreen"||arg=="--audit-output"||arg=="--smoke") {
            diagnostics::set_stage("startup.build_identity");
            build_identity::check()?;
            if desktop_start::focus_existing_or_prelock() {
                return Ok(());
            }
            (!std::env::args_os().any(|arg| matches!(arg.to_str(),
                Some("--world" | "--world-state" | "--observe" | "--resume" | "--formal-menu" |
                    "--land-test" | "--map-comparison" | "--visual-audit")))).then(desktop_start::StartupSplash::show)
        } else {
            None
        };
        #[cfg(windows)]
        if !std::env::args_os().any(|arg| matches!(arg.to_str(), Some("--offscreen" | "--smoke" | "--audit-output" | "--background")))
            || option_env!("WWO_ISOLATED_LOCAL_ROOT").is_some()
                && std::env::var_os("WWO_LOCAL_PERF").is_some_and(|v| v == "1") {
            wwo_map_lab::runtime_perf::start_gui()?;
        }
        host::run()
    };
    if let Err(e)=result(){
        report_fatal(|| DiagnosticReport::from_error(&diagnostics::current_stage(), e.as_ref()));
    }
}
