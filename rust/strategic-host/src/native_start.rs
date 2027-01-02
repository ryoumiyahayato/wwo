mod organizations;

use crate::{
    desktop_start::{lock_profile, TICK_INTERVAL},
    formal_ui::{OralWorkFeedback, Session, Slot, SlotDiagnostic, SlotPreview},
    lobby::Lobby,
    state::{Request, State},
    timeline::Date,
};
use serde_json::{json, Value};
use std::{fs::{self, File}, io, path::{Path, PathBuf}, time::Instant};
use wwo_map_lab::{
    display_names as names,
    battlefield_terrain::BattlefieldTerrain,
    diagnostics::{self, Diagnostic, DiagnosticReport, Severity},
    formal_bootstrap::{army::StaffSiteIndex, freight::FreightState, mode_name, DaySettlement, InitialWorld, PersonalActivity, WorldBootstrap},
    formal_clock::{GameClock, TimeControl, MINUTES_PER_DAY},
    formal_save::{native_slot_summary_with_format, read_native_game_slot, write_native_slot},
    land_battle::{self, LandBattleControls},
    military_grid::MilitaryCell,
    transport::{ModeSet, NodeCoverage, Route, operations::Plan},
};

// The worker owns a candidate only. Keep the current game, input, diagnostics
// and graphics on the host until a fully validated world is available.
type RestoredScene = Option<Box<crate::render::opening::RestoredMap>>;
pub(crate) struct OpeningJob {
    worker: std::thread::JoinHandle<io::Result<(InitialWorld, io::Result<RestoredScene>)>>,
    progress: Option<std::sync::Arc<std::sync::atomic::AtomicU32>>,
    displayed: std::cell::Cell<u32>,
    slot: Option<u8>,
    observer: bool,
}

pub(crate) struct OpeningMap {
    pub network: wwo_map_lab::transport::TransportNetwork,
    pub districts: std::collections::BTreeMap<wwo_map_lab::administrative::AdminId, u32>,
    pub scene: crate::transport_scene::TransportScene,
}

impl OpeningJob {
    pub fn ready(&self) -> bool { self.worker.is_finished() }

    pub fn progress(&self) -> Option<u32> {
        self.progress.as_ref().map(|v| v.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub fn progress_changed(&self) -> bool {
        self.progress().is_some_and(|n| self.displayed.replace(n) != n)
    }
}

pub struct NativeSession {
    world_events: Option<winit::event_loop::EventLoopProxy<crate::HostEvent>>,
    closes_day: bool,
    bootstrap: std::sync::Arc<WorldBootstrap>,
    world: Option<InitialWorld>,
    closing: Option<DaySettlement>,
    borrowed_sites: Option<(u64, StaffSiteIndex)>,
    borrowed_supply: Option<BorrowedSupply>,
    pending_view: Option<std::sync::mpsc::Receiver<TickView>>,
    pub(crate) published_battle: Option<crate::battle_view::PublishedBattle>,
    save_after_step: bool,
    pending_save: Option<(u8, std::sync::mpsc::Receiver<io::Result<()>>)>,
    // Session capability, not part of the world or of any save/bridge format.
    observer: bool,
    pub revision: u64,
    save_dir: PathBuf,
    pub preferences: PathBuf,
    _lock: std::sync::Arc<File>,
    slots: Vec<Slot>,
    control: TimeControl,
    next_tick: Instant,
    clock_ack: u64,
    finance_page: usize,
    slot_open: bool,
    slot_error: String,
    lobby_status: String,
    departure: Option<bool>,
    pub exit: bool,
    market: Option<MarketPage>,
    market_serial: u64,
    relations: Option<String>,
    pending_job: Option<String>,
    selected_organization: String,
    property_feedback: String,
    transport: TransportPage,
    work_feedback: String,
    oral_work_feedback: Option<OralWorkFeedback>,
    work_revision: u64,
    session_view_dirty: bool,
}

// Capture the state actually handed to the worker, before it can advance.
// Route geometry and the verified display attributes remain in TransportScene.
struct BorrowedSupply {
    session: u64,
    player: Option<String>,
    date: Date,
    minute: u64,
    revision: crate::transport_scene::SupplyRevision,
}

impl BorrowedSupply {
    fn capture(world:&InitialWorld, session:u64, observer:bool) -> Option<Self> {
        let date=world.clock().current_date();
        Some(Self {
            session, player:(!observer).then(||world.player().id.clone()),
            date:Date::new(i32::try_from(date.year).ok()?,date.month,date.day),
            minute:u64::try_from(world.clock().snapshot().total_minutes).ok()?,
            revision:crate::transport_scene::SupplyRevision::read(world),
        })
    }
}

// These are selection and display inputs. The world is never cloned.
struct ViewInput {
    clock_ack: u64,
    control: TimeControl,
    finance_page: usize,
    slot_open: bool,
    slot_error: String,
    slots: Vec<Slot>,
    property_feedback: String,
    market: Option<MarketPage>,
    relations: Option<String>,
    pending_job: Option<String>,
    selected_organization: String,
    transport: TransportPage,
    work_feedback: String,
    oral_work_feedback: Option<OralWorkFeedback>,
    work_revision: u64,
    departure: Option<bool>,
}

struct TickView {
    administration: crate::state::AdministrationUpdate,
    session: io::Result<Option<Session>>,
    thematic: Option<wwo_map_lab::thematic_overlays::ThematicOverlayCache>,
    logistics: Option<crate::thematic_map::Logistics>,
}

#[derive(Default)]
pub(crate) struct TickPanels<'a> {
    pub full: bool,
    pub thematic: Option<&'a mut crate::thematic_map::State>,
    pub logistics: Option<(&'a mut crate::thematic_map::Logistics, &'a mut crate::logistics_ui::State)>,
    pub palette: Option<&'a mut Option<(Date, u64)>>,
}

#[derive(Clone, Default)]
struct TransportPage {
    destination: String,
    cargo: bool,
    query: String,
    category: usize,
    destinations: Vec<(String, String)>,
    passenger_feedback: String,
    passenger_quote: Option<Plan>,
    lot: Option<u64>,
    freight_quote: Option<(u64, Plan)>,
    sale_quote: Option<(u64, wwo_map_lab::formal_bootstrap::freight::FreightSaleQuote)>,
    freight_feedback: String,
}

#[derive(Clone)]
struct MarketPage {
    scope: &'static str,
    content: &'static str,
    unit: String,
    good: String,
    location: String,
    group: String,
    window: u64,
    chart: &'static str,
    quote: Option<Quote>,
    result: String,
}

#[derive(Clone)]
struct Quote {
    token: u64,
    price: i64,
    quantity: i64,
    amount: Result<i64, String>,
}

fn slot_diagnostic(path: &Path, stage: &str, error: &io::Error) -> SlotDiagnostic {
    let mut report = DiagnosticReport::from_error(stage, error);
    for diagnostic in &mut report.diagnostics {
        diagnostic.severity = Severity::Warning;
        if diagnostic.code == "RUNTIME_FAILURE" {
            diagnostic.code = "save.slot.unreadable".into();
            diagnostic.module = "save.native".into();
            diagnostic.impact = "该槽位无法读取，其他槽位和当前游戏仍可使用".into();
        }
        if diagnostic.source_path.is_none() {
            *diagnostic = diagnostic.clone().with_path(path);
        }
    }
    SlotDiagnostic { report, report_path: None, report_write_errors: Vec::new() }
}

impl NativeSession {
    pub fn active_world(&self) -> Option<&InitialWorld> {
        self.world.as_ref()
    }

    pub(crate) fn borrowed_military_sites(&self) -> Option<&StaffSiteIndex> {
        let (session, sites) = self.borrowed_sites.as_ref()?;
        (self.closing.is_some() && self.world.is_none() && *session == self.revision).then_some(sites)
    }

    pub(crate) fn borrowed_supply(&self, state:&State, published_session:u64)
        -> Option<crate::transport_scene::SupplyRevision> {
        let borrowed=self.borrowed_supply.as_ref()?;
        let viewer=state.session.as_ref()?;
        (self.closing.is_some() && self.world.is_none()
            && published_session==self.revision && borrowed.session==self.revision
            && borrowed.date==state.date && borrowed.minute==viewer.total_minutes
            && self.observer==viewer.observer
            && borrowed.player.as_ref()==(!viewer.observer).then_some(&viewer.player))
            .then_some(borrowed.revision)
    }

    pub fn prepare_opening_map(&self) -> io::Result<std::thread::JoinHandle<io::Result<Box<OpeningMap>>>> {
        let bootstrap = self.bootstrap.clone();
        std::thread::Builder::new().name("opening-map".into()).spawn(move || {
            let (network, districts) = bootstrap.opening_cold_inputs()?;
            let scene = crate::transport_scene::TransportScene::new(&network)?;
            Ok(Box::new(OpeningMap { network, districts, scene }))
        })
    }

    fn saving(&self) -> bool {
        self.save_after_step || self.pending_save.is_some()
    }

    pub fn request_close(&self) {
        // A confirmed save must reach publication before the host can exit.
        if self.saving() { return; }
        if let Some(job) = &self.closing { job.request_close(); }
    }

    pub(crate) fn set_world_events(&mut self, events: winit::event_loop::EventLoopProxy<crate::HostEvent>) {
        self.world_events = Some(events);
    }

    fn world_waker(&self) -> impl FnOnce() + Send + 'static {
        let events = self.world_events.clone();
        move || {
            if let Some(events) = events { let _ = events.send_event(crate::HostEvent::WorldReady); }
        }
    }

    pub(crate) fn worker_finished(&self) -> bool {
        self.closing.as_ref().is_some_and(DaySettlement::finished)
    }

    pub fn read_panel(&mut self, read: impl FnOnce(&InitialWorld) + Send + 'static) -> io::Result<()> {
        let wake = self.world_waker();
        let sites = self.world.as_ref().and_then(InitialWorld::cached_staff_sites);
        let supply = self.world.as_ref().and_then(|w|BorrowedSupply::capture(w,self.revision,self.observer));
        self.closing = Some(DaySettlement::read_and_wake(&mut self.world, read, wake)?);
        self.borrowed_sites = sites.map(|sites| (self.revision, sites));
        self.borrowed_supply = supply;
        Ok(())
    }

    pub fn settling_day(&self) -> bool {
        self.closing.is_some()
    }

    // The same worker also handles ordinary clock steps and panel reads.
    pub(crate) fn closing_market_day(&self) -> bool {
        self.closes_day && self.closing.as_ref().is_some_and(|job| !job.reading)
    }

    // Worker completion has its own wakeup. Expose the existing game clock
    // deadline only while a new step can actually start.
    pub fn tick_deadline(&self) -> Option<Instant> {
        (self.world.is_some() && !self.settling_day() && self.departure.is_none()
            && !self.slot_open && !self.control.paused).then_some(self.next_tick)
    }

    pub fn selected_transport_route(&self) -> Option<&Route> {
        let world = self.active_world()?;
        let page = &self.transport;
        let cargo = page.cargo.then(|| {
            page.freight_quote.as_ref().map(|(_, plan)| plan)
                .or_else(|| page.freight_reservation(world).and_then(|id| world.freight_progress(id).1))
        }).flatten();
        cargo.or_else(|| world.travel_plan()).or_else(|| page.passenger_quote(world)).map(Plan::route)
    }

    pub fn active_world_mut(&mut self) -> Option<&mut InitialWorld> {
        self.world.as_mut().filter(|_| !self.observer)
    }

    pub fn start(data: &Path, water_geometry: &Path, resume:bool) -> io::Result<Self> {
        let (profile, lock) = lock_profile()?;
        if crate::desktop_start::bundled_game()? {
            wwo_map_lab::set_bundled_paths(data, &profile);
        }
        let preferences = profile.join("WWO_R68_Candidate/interface_settings.cfg");
        let save_dir = profile.join("formal-world");
        fs::create_dir_all(&save_dir)
            .map_err(|error| io::Error::other(format!("无法创建存档目录 {} · {error}", save_dir.display())))?;
        crate::desktop_start::require_writable_directory(&save_dir)?;
        let bootstrap = WorldBootstrap::load_current_game(data, water_geometry)
            .map_err(|error| DiagnosticReport::from_error("startup.world", &error).into_io())?;
        let mut session = Self::from_bootstrap(bootstrap, save_dir, preferences, lock);
        session.refresh_slots();
        if resume {
            if let Err(error)=session.load(0) {
                session.lobby_status=format!("无法恢复更新前的自动存档 · {error}");
            }
        }
        Ok(session)
    }

    fn from_bootstrap(bootstrap: impl Into<std::sync::Arc<WorldBootstrap>>, save_dir: PathBuf,
                      preferences: PathBuf, lock: impl Into<std::sync::Arc<File>>) -> Self {
        Self {
            world_events: None, closes_day: false, borrowed_supply: None,
            bootstrap: bootstrap.into(), world: None, closing: None, borrowed_sites: None, pending_view: None, published_battle: None, save_after_step: false, pending_save: None, observer: false, revision: 0, save_dir, preferences, _lock: lock.into(),
            slots: Vec::new(), control: TimeControl::default(), next_tick: Instant::now(),
            clock_ack: 0, finance_page: 0, slot_open: false, slot_error: String::new(),
            lobby_status: String::new(), departure: None, exit: false, market: None, market_serial: 0,
            relations: None, pending_job: None, selected_organization: String::new(), property_feedback: String::new(),
            transport: TransportPage::default(),
            work_feedback: String::new(),
            oral_work_feedback: None,
            work_revision: 0,
            session_view_dirty: false,
        }
    }

    #[cfg(feature = "visual-audit")]
    pub(crate) fn install_visual_audit(&mut self) -> io::Result<wwo_map_lab::formal_bootstrap::visual_audit::AuditContent> {
        let (world, content) = wwo_map_lab::formal_bootstrap::visual_audit::prepare(&self.bootstrap)?;
        self.install(Ok(world))?;
        Ok(content)
    }

    fn install(&mut self, candidate: io::Result<InitialWorld>) -> io::Result<()> {
        // The bootstrap/reader owns validation. Resolve its complete result
        // before touching the installed world or any session state.
        let mut world = candidate?;
        if !world.administrative_markets_cached() {
            world.refresh_administrative_markets();
        }
        self.pending_view = None;
        self.published_battle = None;
        self.borrowed_sites = None;
        self.borrowed_supply = None;
        self.world = Some(world);
        self.observer = false;
        self.revision += 1;
        self.control = TimeControl::default();
        self.finance_page = 0;
        self.departure = None;
        self.slot_open = false;
        self.slot_error.clear();
        self.lobby_status.clear();
        self.market = None;
        self.relations = None;
        self.pending_job = None;
        self.selected_organization.clear();
        self.property_feedback.clear();
        self.transport = TransportPage::default();
        self.work_feedback.clear();
        self.oral_work_feedback = None;
        self.work_revision += 1;
        self.session_view_dirty = false;
        Ok(())
    }

    fn observer_world(bootstrap: &WorldBootstrap) -> io::Result<InitialWorld> {
        // InitialWorld requires an internal person. Reuse a resident already in
        // the common 1900 roll (no new claim, prologue, appointment or money).
        let source = bootstrap.openings().map(|(unit, _)| unit)
            .find(|unit| wwo_map_lab::formal_bootstrap::OPENINGS.iter().any(|(id, _)| id == unit))
            .ok_or_else(|| io::Error::other("未找到已登记的开局居民。"))?;
        bootstrap.create(source)
    }

    fn enter_observer(&mut self) -> io::Result<()> {
        self.install(Self::observer_world(&self.bootstrap))?;
        self.observer = true;
        Ok(())
    }

    fn observer_view(&self, clock: GameClock) -> Session {
        let date = clock.current_date();
        // No personal metadata, map ownership, save slots or player marker.
        Session {
            observer: true, clock_ack: self.clock_ack,
            hour: date.hour as u32, minute: date.minute as u32, paused: self.control.paused,
            speed: self.control.speed as u32, total_minutes: clock.snapshot().total_minutes as u64,
            ..Session::default()
        }
    }

    fn slot_path(&self, slot: u8) -> PathBuf {
        let name = if slot == 0 { "formal_world_1900_auto.json".into() }
            else { format!("formal_world_1900_manual_{slot}.json") };
        self.save_dir.join(name)
    }

    fn refresh_slots(&mut self) {
        let mut slots: Vec<Slot> = (0..=4).map(|slot| {
            let name = if slot == 0 { "自动存档".into() } else { format!("手动存档 {slot}") };
            let path = self.slot_path(slot);
            let preview = native_slot_summary_with_format(&path).and_then(|(row, format)| {
                if !self.bootstrap.matches_slot_economy(&row) {
                    return Err(Diagnostic::error(
                        "save.slot.economic_opening", "save.native", "save.slot",
                        "存档的经济版本与当前游戏不符，请开始新游戏。",
                        "存档与当前游戏使用不同的经济开局数据。",
                    ).with_path(&path).with_record(row.opening.clone()).with_field("economic_opening").into_io());
                }
                let opening_error = |dependency: &str, cause: &str| Diagnostic::error(
                    "save.slot.opening", "save.native", "save.slot", "该槽位的开局在当前构建中不可读取", cause,
                ).with_path(&path).with_record(row.opening.clone())
                    .with_dependency(format!("{dependency} -> {}", row.opening))
                    .with_expected("当前构建已注册且可进入的开局 ID")
                    .with_actual(format!("format={format}; opening={}", row.opening)).into_io();
                let polity = self.bootstrap.sources().polities().get(&row.opening)
                    .ok_or_else(|| opening_error("world.sources.polities", "存档开局 ID 不在当前政体注册表中"))?;
                if !self.bootstrap.sovereign_opening(&row.opening)
                    && self.bootstrap.opening_cash(&row.opening, wwo_character_core::Family::Ordinary).is_none()
                {
                    return Err(opening_error("world.opening", "当前构建未将该政体注册为可用开局"));
                }
                let date = GameClock::restore(row.clock).map_err(|error| Diagnostic::error(
                    "save.slot.clock", "save.native", "save.slot", "无法读取该槽位的时间", error,
                ).with_path(&path).with_record(row.opening.clone()).with_actual(format).into_io())?.current_date();
                let country = names::entity_or("political_units", &row.opening, &polity.name_zh, false);
                let game_time = format!("{}-{:02}-{:02} {:02}:{:02}",
                    date.year, date.month, date.day, date.hour, date.minute);
                // Native headers identify the opening revision, not the writer's
                // build. Never label an old slot with the running executable.
                let economy = row.economy_revision();
                Ok(SlotPreview { game_time, polity: row.opening, country,
                    player_country: false, build: None, economy })
            });
            let (empty, can_read, description, preview, diagnostic) = match preview {
                Ok(info) => (false, true, format!("{} · {}", info.country, info.game_time), Some(info), None),
                Err(error) if error.kind() == io::ErrorKind::NotFound => (true, false, "空".into(), None, None),
                Err(error) => (false, false, "存档文件不可读取 · 点击查看诊断".into(), None,
                    Some(slot_diagnostic(&path, "save.slot", &error))),
            };
            Slot { slot, name, empty, can_read, description, preview, diagnostic }
        }).collect();
        if slots.iter().any(|slot| slot.diagnostic.is_some()) {
            for slot in &slots {
                if let Some(diagnostic) = &slot.diagnostic {
                    for item in &diagnostic.report.diagnostics { diagnostics::record(item.clone()); }
                }
            }
            let saved = diagnostics::persist_current_report();
            for slot in &mut slots {
                if let Some(diagnostic) = &mut slot.diagnostic {
                    diagnostic.report_path = saved.path.as_ref().map(|path| path.display().to_string());
                    diagnostic.report_write_errors = saved.errors.clone();
                }
            }
        }
        self.slots = slots;
    }

    fn load(&mut self, slot: u8) -> io::Result<()> {
        let path = self.slot_path(slot);
        self.finish_load(slot, read_native_game_slot(&path, &self.bootstrap))
    }

    fn finish_load(&mut self, slot: u8, result: io::Result<InitialWorld>) -> io::Result<()> {
        let world = match result {
            Ok(world) => world,
            Err(error) => {
                let path=self.slot_path(slot);
                let mut diagnostic = slot_diagnostic(&path, "save.load", &error);
                for item in &diagnostic.report.diagnostics { diagnostics::record(item.clone()); }
                let saved = diagnostics::persist_current_report();
                diagnostic.report_path = saved.path.map(|path| path.display().to_string());
                diagnostic.report_write_errors = saved.errors;
                let details = diagnostic.details();
                if let Some(row) = self.slots.iter_mut().find(|row| row.slot == slot) {
                    row.can_read = false;
                    row.description = if diagnostic.report.diagnostics.iter()
                        .any(|item| item.code == "save.native.grid_topology")
                    {
                        "旧版格网存档 · 请开始新游戏".into()
                    } else {
                        "存档文件不可读取 · 点击查看诊断".into()
                    };
                    row.diagnostic = Some(diagnostic);
                }
                #[cfg(windows)]
                if !std::env::args_os().any(|arg| arg == "--terrain-review" || arg == "--background") {
                    crate::desktop_start::show_error(&details);
                }
                #[cfg(not(windows))]
                eprintln!("{details}");
                return Err(error);
            }
        };
        self.install(Ok(world))
    }

    pub(crate) fn begin_opening(&self, request: &Request<'_>,
        build_map: impl FnOnce() -> Option<crate::render::opening::ColdBuild>,
    ) -> io::Result<Option<OpeningJob>> {
        if self.observer || self.closing.is_some() { return Ok(None); }
        let slot=match request {
            Request::Lobby {verb:"load", slot, ..} if self.world.is_none() && *slot<=4 => Some(*slot),
            Request::HostAction { action } if self.world.is_some() => action.strip_prefix("slot:load:")
                .and_then(|s|s.parse::<u8>().ok()).filter(|n|*n<=4),
            _=>None,
        };
        let observer=matches!(request, Request::Lobby {verb:"observe",..});
        let bootstrap=self.bootstrap.clone();
        let prepare: Box<dyn FnOnce() -> io::Result<InitialWorld> + Send> = if let Some(index)=slot {
            let path=self.slot_path(index);
            Box::new(move || read_native_game_slot(&path,&bootstrap))
        } else if self.world.is_none() {
            match request {
                Request::Lobby {verb:"observe",..} => Box::new(move || Self::observer_world(&bootstrap)),
                Request::Lobby {verb:"officeholder"|"new", polity, ..} => {
                    let id=polity.trim_start_matches("state:").to_owned();
                    let sovereign=matches!(request, Request::Lobby {verb:"officeholder",..});
                    Box::new(move || if sovereign {bootstrap.create_sovereign(&id)} else {bootstrap.create(&id)})
                }
                Request::NewPlayer {polity,place,prologue,health,quick} => {
                    let id=polity.trim_start_matches("state:").to_owned();
                    let (place,prologue,health,quick)=(place.to_string(),*prologue,*health,quick.cloned());
                    Box::new(move || match quick {
                        Some(cfg) => bootstrap.create_at_with_quick_opening(&cfg),
                        None => bootstrap.create_at_with_prologue(&id,&place,prologue,health),
                    })
                }
                _=>return Ok(None),
            }
        } else { return Ok(None); };
        let build = slot.and_then(|_| build_map());
        let progress = build.as_ref().map(|_| std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)));
        let reporter = progress.as_ref().map(std::sync::Arc::downgrade);
        let worker=std::thread::Builder::new().name("world-opening".into()).stack_size(16*1024*1024).spawn(move || {
            let mut world = std::thread::scope(|scope| {
                // Failure to start this optional reader retains lazy loading.
                let _reader = std::thread::Builder::new().name("road-catalog".into()).spawn_scoped(scope, || {
                    let _span = wwo_map_lab::runtime_perf::span("opening.road_catalog");
                    InitialWorld::preload_road_alignments();
                });
                prepare()
            })?;
            if !world.administrative_markets_cached() {world.refresh_administrative_markets();}
            // Scene errors must not mark a correctly decoded slot as corrupt.
            let scene = build.zip(reporter).map(|(b, p)| b.restore(&world, p)).transpose();
            Ok((world, scene))
        })?;
        Ok(Some(OpeningJob {worker,slot,observer,progress,displayed:Default::default()}))
    }

    pub(crate) fn complete_opening(&mut self, job: OpeningJob, state: &mut State) -> io::Result<RestoredScene> {
        let world=job.worker.join().map_err(|_|io::Error::other("开局读取任务中断"))?;
        // Report a bad slot on the live session. A valid read still has to
        // produce a full UI view before it can replace the running game.
        let mut prepared = None;
        let result=(|| {
            let (world,scene)=match (job.slot,world) {
                (Some(slot),Err(error))=>return self.finish_load(slot,Err(error)),
                (_,result)=>result?,
            };
            prepared = scene?;
            let mut candidate=Self::from_bootstrap(self.bootstrap.clone(),self.save_dir.clone(),
                self.preferences.clone(),self._lock.clone());
            candidate.world_events.clone_from(&self.world_events);
            candidate.slots.clone_from(&self.slots);
            candidate.revision=self.revision;
            candidate.work_revision=self.work_revision;
            candidate.market_serial=self.market_serial;
            candidate.clock_ack=self.clock_ack;
            candidate.install(Ok(world))?;
            candidate.observer=job.observer;
            // update_view performs its fallible conversions before publishing.
            candidate.update_view(state)?;
            candidate.reset_world_tick();
            *self=candidate;
            Ok(())
        })();
        if let Err(error)=result {
            if self.world.is_none() {self.lobby_status=format!("无法进入世界：{error}");}
            else {self.slot_error=error.to_string();}
            self.update_view(state)?;
            return Ok(None);
        }
        Ok(prepared)
    }

    fn save(&mut self, slot: u8) -> io::Result<()> {
        let path = self.slot_path(slot);
        let (tx, rx) = std::sync::mpsc::channel();
        // As with a panel read, the worker holds the only world. No deep copy,
        // new revision or simulation step can overlap the write.
        self.read_panel(move |world| {
            let _span = wwo_map_lab::runtime_perf::span("save.slot");
            let _ = tx.send(write_native_slot(&path, world));
        })?;
        self.pending_save = Some((slot, rx));
        Ok(())
    }

    fn leave(&mut self) {
        self.exit = self.departure.take() == Some(true);
        if let Some(job) = &self.closing { job.cancel(); }
        // A completed reply may already own an entire world. Destructors
        // for the map and ledger must not run inside the close callback.
        self.published_battle = None;
        self.borrowed_supply = None;
        let retired = (self.world.take().map(Box::new), self.closing.take(), self.pending_view.take(),
            self.borrowed_sites.take());
        let _ = std::thread::Builder::new().name("wwo-retire".into()).spawn(move || drop(retired));
        self.save_after_step = false;
        self.observer = false;
        self.slot_error.clear();
    }

    pub fn dispatch(&mut self, request: Request<'_>) -> io::Result<()> {
        // Fail closed for all current and future player commands, including
        // purchases, manual/autosaves and direct office/army actions.
        if self.observer {
            match request {
                Request::HostAction { action: action @ ("system:quit" | "system:main_menu") } => {
                    self.departure = Some(action == "system:quit");
                    self.leave();
                    return Ok(());
                }
                Request::Clock { .. } => (),
                _ => return Ok(()),
            }
        }
        if self.saving() {
            if matches!(request, Request::HostAction { action: "system:quit" }) {
                self.departure = Some(true);
            }
            return Ok(());
        }
        if let (Some(job), Request::HostAction { action }) = (&self.closing, &request) {
            match *action {
                "system:quit" | "system:main_menu" => {
                    job.request_close();
                    self.departure = Some(*action == "system:quit");
                    self.slot_error.clear();
                    return Ok(());
                }
                "departure:discard" if self.departure.is_some() => {
                    job.cancel();
                    self.leave();
                    return Ok(());
                }
                "departure:save" | "departure:cancel" if self.departure.is_some() => {
                    self.save_after_step = *action == "departure:save";
                    if !self.save_after_step { self.departure = None; }
                    job.resume();
                    return Ok(());
                }
                _ => {}
            }
        }
        // Changing the map only dismisses the local market panel. It does not borrow the world.
        if matches!(request, Request::SetMapMode { .. }) {
            self.market = None;
            return Ok(());
        }
        if self.closing.is_some() && !matches!(request, Request::Clock { .. }) {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "正在结算当日，请稍后重试。"));
        }
        match request {
            Request::Lobby { verb, polity, slot } if self.world.is_none() => {
                self.lobby_status.clear();
                let result = match verb {
                    "observe" => self.enter_observer(),
                    "load" if slot <= 4 => self.load(slot),
                    "officeholder" => self.install(self.bootstrap.create_sovereign(polity.strip_prefix("state:").unwrap_or(polity))),
                    "new" => self.install(self.bootstrap.create(polity.strip_prefix("state:").unwrap_or(polity))),
                    "slots" => { self.refresh_slots(); Ok(()) },
                    _ => Ok(()),
                };
                if let Err(error) = result { self.lobby_status = format!("无法进入世界：{error}"); }
            }
            Request::NewPlayer { polity, place, prologue, health, quick } if self.world.is_none() => {
                self.lobby_status.clear();
                let created = match quick {
                    Some(cfg) => self.bootstrap.create_at_with_quick_opening(cfg),
                    None => self.bootstrap.create_at_with_prologue(
                        polity.strip_prefix("state:").unwrap_or(polity), place, prologue, health),
                };
                if let Err(error) = self.install(created) {
                    self.lobby_status = format!("无法进入世界：{error}");
                }
            }
            Request::PersonalActivity { activity } => {
                if let Some(world) = &mut self.world { world.schedule_personal_activity(activity)?; }
            }
            Request::Clock { speed, serial } if self.world.is_some() || self.closing.is_some() => {
                if speed == 0 { self.control.paused = true; }
                else { self.control.set_speed(i64::from(speed)); }
                self.clock_ack = serial;
                self.reset_world_tick();
            }
            Request::HostAction { action } if self.world.is_some() => self.host_action(action),
            Request::OpenSlots { .. } => { self.refresh_slots(); self.slot_open = true; self.slot_error.clear(); }
            Request::CloseSlots => { self.slot_open = false; self.slot_error.clear(); }
            Request::FinancePage { page } => self.finance_page = page.min(100_000),
            Request::Consume { id, quantity } => {
                if let Some(world) = &mut self.world {
                    self.property_feedback = match world.consume_purchased_stock(id, quantity) {
                        Ok(_) => "已消费，持有物已扣除。".into(),
                        Err(error) => error.to_string(),
                    };
                }
            }
            Request::Market { verb, id, site, quantity, token, .. } => self.market_action(verb, id, site, quantity, token)?,
            Request::Relations { verb, id } => self.relations_action(verb, id),
            Request::Transport { verb, id } => self.transport_action(verb, id),
            Request::Training { .. } => return Err(io::Error::other("3D 训练仍需从 R68 对照入口启动。")),
            _ => (),
        }
        if let Some(world) = &mut self.world { world.refresh_administrative_markets(); }
        Ok(())
    }

    fn host_action(&mut self, action: &str) {
        let update = match action {
            "system:quit" | "system:main_menu" => {
                self.departure = Some(action == "system:quit");
                self.slot_error.clear();
                return;
            }
            "departure:cancel" => { self.departure = None; self.slot_error.clear(); return; }
            "departure:discard" if self.departure.is_some() => { self.leave(); return; }
            "departure:save" if self.departure.is_some() => self.save(0),
            _ => {
                let Some((verb, index)) = action.strip_prefix("slot:").and_then(|key| key.split_once(':')) else { return; };
                let Ok(slot) = index.parse::<u8>() else { return; };
                match (verb, slot) {
                    ("save", 1..=4) => self.save(slot),
                    ("load", 0..=4) => self.load(slot),
                    _ => return,
                }
            }
        };
        match update {
            Ok(()) if self.pending_save.is_some() => self.slot_error.clear(),
            Ok(()) => { self.slot_open = false; self.slot_error.clear(); }
            Err(error) => self.slot_error = error.to_string(),
        }
    }

    pub fn reset_world_tick(&mut self) {
        let battle = self.published_battle.is_some() || self.world.as_ref().is_some_and(InitialWorld::land_battle_in_progress);
        self.next_tick = Instant::now() + if battle { land_battle::TICK_INTERVAL } else { TICK_INTERVAL };
    }

    pub fn tick(
        &mut self, now: Instant, terrain: Option<(MilitaryCell, std::sync::Arc<BattlefieldTerrain>)>, controls: LandBattleControls,
        state: &mut State, panels: TickPanels<'_>,
    ) -> io::Result<bool> {
        // Finish an already-started day even if the user pressed pause.
        if let Some(job) = &self.closing {
            let was_traveling = job.was_traveling;
            let previous_day = job.previous_day;
            let reading = job.reading;
            let ready = job.poll(&mut self.world);
            if matches!(ready, Ok(false)) { return Ok(false); }
            self.closing = None;
            self.borrowed_sites = None;
            self.borrowed_supply = None;
            self.published_battle = None;
            let pending = self.pending_view.take();
            let save = std::mem::take(&mut self.save_after_step);
            if let Some((slot, rx)) = self.pending_save.take() {
                // The receipt precedes the world on the worker. Never block the frame.
                let result = ready.and_then(|_| rx.try_recv()
                    .unwrap_or_else(|_| Err(io::Error::other("未收到存档写入结果。"))));
                match result {
                    Ok(()) => {
                        self.refresh_slots();
                        self.slot_open = false;
                        self.slot_error.clear();
                        if slot == 0 { self.leave(); }
                    }
                    Err(error) => {
                        self.control.paused = true;
                        self.slot_error = format!("保存失败：{error}");
                    }
                }
                return Ok(true);
            }
            if let Err(error) = ready {
                self.control.paused = true;
                return Err(error);
            }
            if !reading {
                let day_changed = self.world.as_ref().unwrap().clock().current_day() != previous_day;
                self.finish_tick(was_traveling, day_changed)?;
                // The worker sends this packet before the world. Never wait on a frame.
                let frame = pending.and_then(|rx| rx.try_recv().ok())
                    .ok_or_else(|| io::Error::other("结算视图未送达"))?;
                let world = self.world.as_ref().unwrap();
                let session = frame.session?;
                state.publish_administration(frame.administration);
                if let Some(mut session) = session {
                    // Local controls can change while the worker owns the world.
                    session.clock_ack = self.clock_ack;
                    session.speed = self.control.speed as u32;
                    session.paused = self.control.paused;
                    if self.market.is_none() { session.market = None; }
                    let date = world.clock().current_date();
                    state.date = Date::new(i32::try_from(date.year).map_err(io::Error::other)?, date.month, date.day);
                    state.session = Some(session);
                    self.session_view_dirty = false;
                }
                let mut recolor = false;
                if let (Some(theme), Some(prepared)) = (panels.thematic, frame.thematic) {
                    theme.publish(world, prepared);
                    recolor = true;
                }
                if let (Some((logistics, ui)), Some(prepared)) = (panels.logistics, frame.logistics) {
                    if logistics.publish(prepared, self.observer, ui.good.as_deref()) {
                        ui.invalidate_detail();
                        recolor = true;
                    }
                }
                if recolor {
                    if let Some(palette) = panels.palette { *palette = None; }
                }
            }
            if save { self.host_action("departure:save"); }
            return Ok(true);
        }
        let Some(world) = self.world.as_mut() else { return Ok(false); };
        if self.departure.is_some() || self.slot_open || now < self.next_tick { return Ok(false); }
        let Some(minutes) = self.control.tick() else { return Ok(false); };
        let battle = world.land_battle_in_progress();
        let steps = self.control.speed as u64;
        let before = world.clock();
        let mut target = before;
        if battle { target = before.after_fixed_steps(steps)?; } else { target.advance_minutes(minutes)?; }
        if !battle || target.snapshot().total_minutes != before.snapshot().total_minutes {
            // At whole minutes the tactical clock also runs world events and daily settlement.
            self.next_tick = if battle {
                (self.next_tick + land_battle::TICK_INTERVAL).max(now)
            } else { now + TICK_INTERVAL };
            let traveling = world.passenger_in_transit();
            let closes = target.current_day() != before.current_day();
            let published = if battle && terrain.is_some() {
                crate::battle_view::PublishedBattle::capture(world)
            } else { None };
            let sites = world.cached_staff_sites();
            let supply = BorrowedSupply::capture(world,self.revision,self.observer);
            let advance = move |world: &mut InitialWorld| {
                if battle {
                    world.advance_active_land_battle(steps, terrain.as_ref().map(|(cell, t)| (*cell, t.as_ref())), controls)
                } else {
                    world.advance_migrated_domains(minutes, &Default::default())
                }
            };
            let admin = state.current_administration();
            let revision = state.administration_revision;
            let thematic = panels.thematic.is_some() && closes;
            let logistics = panels.logistics.map(|(map, ui)| map.refresh_job(self.observer, ui.good.clone()));
            let input = (!self.observer && (closes || traveling || panels.full)).then(|| self.view_input());
            let (tx, rx) = std::sync::mpsc::channel();
            let publish = move |world: &InitialWorld| {
                let administration = crate::state::AdministrationUpdate::prepare(&admin, world);
                let day_changed = before.current_day() != world.clock().current_day();
                let session = input.map(|mut input| {
                    if day_changed || traveling != world.passenger_in_transit() {
                        input.work_revision += 1;
                    }
                    if let Some(place) = world.player_current_place().filter(|_| traveling) {
                        input.work_feedback = format!("已抵达{}。", place_label(world, place));
                    }
                    input.build(world)
                }).transpose();
                let thematic = (thematic && day_changed).then(|| {
                    let mut cache = wwo_map_lab::thematic_overlays::ThematicOverlayCache::default();
                    cache.update(world);
                    cache
                });
                let logistics = logistics.and_then(|build| build(world, administration.revision(revision)));
                let _ = tx.send(TickView { administration, session, thematic, logistics });
            };
            let wake = self.world_waker();
            match DaySettlement::start_with_view_and_wake(&mut self.world, advance, publish, wake) {
                Ok(job) => {
                    self.closes_day = closes;
                    self.closing = Some(job);
                    self.borrowed_sites = sites.map(|sites| (self.revision, sites));
                    self.borrowed_supply = supply;
                    self.pending_view = Some(rx);
                    self.published_battle = published;
                }
                Err(error) => {
                    self.control.paused = true;
                    return Err(error);
                }
            }
            return Ok(false);
        }
        let was_traveling = world.passenger_in_transit();
        let previous_day = world.clock().current_day();
        let advanced = world.advance_active_land_battle(steps, terrain.as_ref().map(|(cell, t)| (*cell, t.as_ref())), controls);
        self.next_tick = if battle && world.land_battle_in_progress() {
            (self.next_tick + land_battle::TICK_INTERVAL).max(now)
        } else {
            now + TICK_INTERVAL
        };
        if let Err(error) = advanced {
            self.control.paused = true;
            return Err(error);
        }
        let day_changed = previous_day != world.clock().current_day();
        if !world.administrative_markets_cached() { world.refresh_administrative_markets(); }
        self.finish_tick(was_traveling, day_changed)
    }

    fn finish_tick(&mut self, was_traveling: bool, day_changed: bool) -> io::Result<bool> {
        let world = self.world.as_mut().expect("completed tick");
        if let Some(place) = world.player_current_place().filter(|_| was_traveling) {
            self.work_feedback = format!("已抵达{}。", place_label(world, place));
        }
        if day_changed || was_traveling != world.passenger_in_transit() {
            self.work_revision += 1;
        }
        Ok(true)
    }

    fn relations_action(&mut self, verb: &str, id: &str) {
        let Some(world) = &mut self.world else { return; };
        self.work_revision += 1;
        let work_panel = self.relations.as_deref() == Some("work");
        let oral_panel = self.relations.is_none();
        match verb {
            "open" => { self.relations = Some("relations".into()); self.pending_job = None; self.work_feedback.clear(); }
            "close" => { self.relations = None; self.pending_job = None; self.selected_organization.clear(); }
            "drawer" if matches!(id, "relations" | "local" | "work") => {
                self.relations = Some(id.to_owned());
                self.pending_job = None;
                self.selected_organization.clear();
                self.work_feedback.clear();
            }
            "select" if world.organization(id).is_some_and(|org|
                organizations::accessible(world, org, self.relations.as_deref().unwrap_or_default())) => {
                self.selected_organization = id.into();
                self.pending_job = None;
                self.work_feedback.clear();
            }
            "back" => { self.selected_organization.clear(); self.pending_job = None; self.work_feedback.clear(); }
            "oral_referral" if oral_panel => {
                self.oral_work_feedback = world.request_job_referral(id).err().map(|_| OralWorkFeedback::Unavailable);
                self.pending_job = None;
            }
            "work_action" if !self.selected_organization.is_empty() => {
                let Some(org) = world.organization(&self.selected_organization).filter(|org|
                    organizations::accessible(world, org, self.relations.as_deref().unwrap_or_default())) else { return; };
                let enabled = organizations::details(world,org).iter().filter_map(|row|row["actions"].as_array())
                    .flatten().any(|action|action["enabled"]==true && action["id"]==id);
                if !enabled {self.work_feedback="当前条件已改变。".into(); return;}
                if let Some(job) = id.strip_prefix("person:job_request:") {
                    self.pending_job=Some(job.into());
                    self.work_feedback.clear();
                } else {
                    let result = if let Some(quote) = id.strip_prefix("organization:freight|") {
                        organizations::buy_freight(world, &self.selected_organization, quote).map(|lot| {
                            self.transport.select_lot(Some(lot));
                            self.transport.cargo = true;
                        self.transport.refresh_quote(world);
                            format!("已购入企业货批 #{lot}。从企业账户打开实物货运。")
                        })
                    } else if id.starts_with("organization:") {
                        organizations::act(world,&self.selected_organization,id)
                    } else {perform_work_action(world,id)};
                    self.work_feedback=result.unwrap_or_else(|error|error.to_string());
                }
            }
            "work_action" if work_panel || oral_panel => {
                if let Some(job) = id.strip_prefix("person:job_request:") {
                    let available = if oral_panel {
                        world.oral_work_offer().is_some_and(|(row, spots)| row.id == job && spots > 0)
                    } else {
                        world.employment().is_none() && world.jobs().any(|(row, spots)| row.id == job && spots > 0)
                    };
                    if available {
                        self.pending_job = Some(job.into());
                        if oral_panel { self.oral_work_feedback = None; }
                        else { self.work_feedback.clear(); }
                    } else if oral_panel {
                        self.oral_work_feedback = Some(OralWorkFeedback::Unavailable);
                    } else {
                        self.work_feedback = "该岗位当前无法申请。".into();
                    }
                } else if oral_panel && id == "native:work" && world.oral_work_employment().is_some() {
                    let booked = world.can_book_work() && perform_work_action(world, id).is_ok();
                    self.oral_work_feedback = (!booked).then_some(OralWorkFeedback::Unavailable);
                } else if work_panel {
                    self.work_feedback = match perform_work_action(world, id) {
                        Ok(message) => message,
                        Err(error) => error.to_string(),
                    };
                }
            }
            "work_confirm" if work_panel || oral_panel || !self.selected_organization.is_empty() => {
                if let Some(job) = self.pending_job.take() {
                    if oral_panel {
                        let available = world.oral_work_offer().is_some_and(|(row, spots)| row.id == job && spots > 0);
                        self.oral_work_feedback = Some(if available && world.apply_for_work(&job).is_ok() {
                            OralWorkFeedback::Signed
                        } else {
                            OralWorkFeedback::Unavailable
                        });
                    } else {
                        self.work_feedback = match world.apply_for_work(&job) {
                            Ok(()) => "劳动合同已签订。".into(),
                            Err(error) => error.to_string(),
                        };
                    }
                }
            }
            "work_cancel" => self.pending_job = None,
            _ => (),
        }
    }

    fn transport_action(&mut self, verb: &str, id: &str) {
        let Some(world) = &mut self.world else { return };
        let page = &mut self.transport;
        let result = match verb {
            "city" | "destination" if world.can_book_transport_to(id) => {
                page.destination = id.into();
                page.refresh_quote(world);
                return;
            }
            "search" => {
                let (category, query) = id.split_once('|').unwrap_or(("0", id));
                page.category = category.parse().unwrap_or(0);
                page.query = query.trim().to_lowercase();
                page.search(world);
                return;
            }
            "passenger" | "cargo" | "preview" => {
                if verb != "preview" { page.cargo = verb == "cargo"; }
                if page.cargo && page.lot.is_none() {
                    let id = world.freight_lots().rev().next().map(|lot| lot.id);
                    page.select_lot(id);
                }
                page.refresh_quote(world);
                return;
            }
            "work_trip" => {
                if let Some((job, _, _)) = world.employment() {
                    page.destination = job.place.clone();
                    page.cargo = false;
                }
                page.passenger_quote = None;
                world.quote_work_trip().map(|plan| page.passenger_quote = Some(plan))
            }
            "move_home" => {
                let result = world.move_player_home();
                self.work_revision += 1;
                if result.is_ok() {
                    page.passenger_feedback = "已登记迁居，人口底账同步更新。".into();
                    return;
                }
                result
            }
            "depart" | "report_for_work" => page.depart_passenger(world, verb == "report_for_work"),
            "stop" => world.stop_player(),
            "commute" => world.set_commute(world.commute_base().is_none()),
            "lot" => {
                if let Some(id) = id.parse().ok().filter(|id| world.freight_lots().any(|lot| lot.id == *id)) {
                    page.cargo = true;
                    page.select_lot(Some(id));
                    page.refresh_quote(world);
                }
                return;
            }
            "freight_quote" | "freight_dispatch" | "sale_quote" | "sale_confirm" => {
                let result = page.act_on_freight(world, verb);
                let started = result.is_ok() && verb == "freight_dispatch";
                page.freight_feedback = result.unwrap_or_else(|error| error.to_string());
                if started && self.control.paused {
                    self.control.set_speed(1);
                    self.reset_world_tick();
                }
                return;
            }
            _ => return,
        };
        let started = result.is_ok() && matches!(verb, "depart" | "report_for_work");
        page.passenger_feedback = result.err().map_or_else(String::new, |error| error.to_string());
        if started && self.control.paused {
            self.control.set_speed(1);
            self.reset_world_tick();
        }
    }

    fn market_action(&mut self, verb: &str, id: &str, site: &str, quantity: u64, token: u64) -> io::Result<()> {
        let Some(world) = &mut self.world else { return Ok(()); };
        if verb == "close" { self.market = None; return Ok(()); }
        if verb == "open" {
            let selected = market_unit_for_view(world, id);
            let Some(unit) = selected.or_else(|| world.player_market_unit()) else { self.market=None; return Ok(()); };
            let result = if !id.is_empty() && selected.is_none() {
                "所选地区暂无正式市场。当前显示人物可查询的市场。".into()
            } else { String::new() };
            self.market = Some(MarketPage {
                scope: "domestic", content: "quotes", unit: unit.into(), good: String::new(), location: String::new(),
                group: "all".into(), window: 7, chart: "price", quote: None, result,
            });
        }
        let Some(page) = self.market.as_mut() else { return Ok(()); };
        let market = &world.macro_economy().markets()[&page.unit];
        match verb {
            "scope" => {
                page.scope = if id == "international" { "international" } else { "domestic" };
                page.quote = None;
                page.content = if page.scope == "international" { "transport" } else { "quotes" };
            }
            "view" => {
                page.content = match id { "goods" => "goods", "transport" => "transport", "activity" => "activity", "freight" => "freight", _ => "quotes" };
                page.quote = None;
            }
            "country" => {
                if let Some(unit) = market_unit_for_view(world, id) {
                    page.unit = unit.into();
                    page.quote = None;
                    page.good.clear();
                    page.location.clear();
                    page.content = "quotes";
                    page.scope = "domestic";
                    page.result.clear();
                }
            }
            "good" if market.commodities.contains_key(id)
                || (id == "grain" && world.firm_material_orders(None).any(|order| order.pending > 0)) => {
                page.good = id.into();
                page.location.clear();
                page.content = "good";
                page.quote = None;
                world.select_administrative_commodity(id);
            }
            "location" => {
                if world.market_opportunities(&page.good).iter().any(|row| row.unit == id && row.place == site) {
                    page.unit = id.into();
                    page.location = site.into();
                    page.quote = None;
                    page.result.clear();
                }
            }
            "local_bread" if page.good == "bread" && world.local_bread_offer().is_some() => {
                page.result = match world.buy_local_bread(1) {
                    Ok(amount) => format!("已支付 {} · 面包已交付", world.local_currency().amount(amount)),
                    Err(error) => error.to_string(),
                };
            }
            "trend" if !page.good.is_empty() => page.content = "trend",
            "back_good" if !page.good.is_empty() => page.content = "good",
            "goods_group" => page.group = id.into(),
            "chart" => page.chart = if id == "supply" { "supply" } else { "price" },
            "window" => page.window = id.parse().ok().filter(|days| [7, 30, 90].contains(days)).unwrap_or(7),
            "offer" | "quantity" => {
                let is_offer = verb == "offer";
                if is_offer && (id != page.good || site != market.id) { return Ok(()); }
                if !is_offer && page.quote.is_none() { return Ok(()); }
                let Some(row) = world.player_market_quote(&page.unit, &page.good) else { return Ok(()); };
                let quantity = if is_offer { row.stock_milli().clamp(1, 1000) }
                    else { i64::try_from(quantity).unwrap_or(0) };
                let quoted = if world.market_unit_for_person(&world.player().id) == Some(page.unit.as_str()) {
                    world.quote_stock(&page.good, quantity).map_err(|error| error.to_string())
                        .and_then(|quote| {
                            world.balance().filter(|cash| cash.available >= quote.amount_centimes).map(|_| quote)
                                .ok_or_else(|| "可用现金不足。".into())
                        })
                } else { Err("人物当前无法访问该市场。".into()) };
                let price = quoted.as_ref().map_or(0, |quote| quote.unit_centimes);
                let amount = quoted.map(|quote| quote.amount_centimes);
                self.market_serial += 1;
                page.quote = Some(Quote { token: self.market_serial, price, quantity, amount });
                page.result.clear();
            }
            "quote_back" => page.quote = None,
            "buy" => {
                if !page.quote.as_ref().is_some_and(|quote| quote.token == token && quote.amount.is_ok()) {
                    return Ok(());
                }
                let quote = page.quote.take().unwrap();
                let id = market.id.clone();
                page.result = match world.buy_quoted_stock(&id, &page.good, quote.quantity, quote.price) {
                    Ok(amount) => {
                        let (label,_,unit)=world.macro_economy().commodity_info(&page.good).unwrap_or(("货物","",""));
                        let name=names::entity_or("commodities",&page.good,label,false);
                        format!("现场交付 · {name} {} {unit} · 已付 {}",crate::market_ui::format_quantity(quote.quantity,1000),
                            world.local_currency().amount(amount))
                    }
                    Err(error) => format!("下单失败：{error}"),
                };
            }
            "freight_buy" => {
                if world.market_unit_for_person(&world.player().id) != Some(page.unit.as_str())
                    || !page.quote.as_ref().is_some_and(|quote| quote.token == token && quote.amount.is_ok())
                { return Ok(()); }
                let quote = page.quote.take().unwrap();
                match world.buy_freight(&page.good, quote.quantity, quote.price) {
                    Ok(id) => {
                        page.content = "freight";
                        self.transport.select_lot(Some(id));
                        self.transport.cargo = true;
                        self.transport.refresh_quote(world);
                        let paid = world.freight_lots().find(|lot|lot.id==id)
                            .map(|lot|format!(" · 已付 {}",world.currency_at(&lot.origin).amount(lot.purchase_centimes)))
                            .unwrap_or_default();
                        self.transport.freight_feedback = format!("第 {id} 批已采购{paid} · 请选择目的地查询运费");
                    }
                    Err(error) => page.result = format!("采购失败：{error}"),
                }
            }
            _ => (),
        }
        Ok(())
    }

    pub fn update_view(&self, state: &mut State) -> io::Result<()> {
        if self.closing.is_some() {
            if let Some(view) = &mut state.session {
                view.departure = self.departure.map_or("", |quit| if quit { "quit" } else { "main_menu" }).into();
                view.saving = self.saving();
                if view.saving { view.slot_error.clear(); }
                view.clock_ack = self.clock_ack;
                view.paused = self.control.paused;
                view.speed = self.control.speed as u32;
            }
            return Ok(());
        }
        let Some(world) = self.world.as_ref() else {
            state.date = Date::new(1900, 1, 1);
            state.session = None;
            let mut lobby = match state.lobby.take().filter(|lobby| lobby.native) {
                Some(lobby) => lobby,
                None => Lobby {
                    ready: true, selection_ready: true, busy: false, loading: false, native: true,
                    status: String::new(), slots: Vec::new(), map_bound: false,
                    choices: self.bootstrap.sources().polities().iter().map(|(id, polity)| crate::lobby::Opening {
                        id: polity.runtime_id(), label: names::entity_or("political_units", id, &polity.name_zh, false),
                        language: self.bootstrap.opening_language(id),
                        sites: self.bootstrap.opening_sites(id).to_vec(), native: true,
                        sovereign: self.bootstrap.sovereign_opening(id),
                    }).collect(),
                },
            };
            lobby.selection_ready = true;
            lobby.status.clone_from(&self.lobby_status);
            lobby.slots.clone_from(&self.slots);
            state.lobby = Some(lobby);
            return Ok(());
        };
        let clock = world.clock();
        let date = clock.current_date();
        if self.observer {
            state.date = Date::new(i32::try_from(date.year).map_err(io::Error::other)?, date.month, date.day);
            state.install_native_administration(world);
            state.lobby = None;
            state.session = Some(self.observer_view(clock));
            return Ok(());
        }
        let session = self.view_input().build(world)?;
        state.date = Date::new(i32::try_from(date.year).map_err(io::Error::other)?, date.month, date.day);
        state.install_native_administration(world);
        state.lobby = None;
        state.session = Some(session);
        Ok(())
    }

    fn view_input(&self) -> ViewInput {
        ViewInput {
            clock_ack: self.clock_ack,
            control: TimeControl { paused: self.control.paused, speed: self.control.speed },
            finance_page: self.finance_page, slots: self.slots.clone(), slot_open: self.slot_open,
            slot_error: self.slot_error.clone(), property_feedback: self.property_feedback.clone(),
            market: self.market.clone(), relations: self.relations.clone(), pending_job: self.pending_job.clone(),
            selected_organization: self.selected_organization.clone(), transport: self.transport.clone(),
            work_feedback: self.work_feedback.clone(), oral_work_feedback: self.oral_work_feedback,
            work_revision: self.work_revision, departure: self.departure,
        }
    }

    pub fn clear_view_dirty(&mut self) {
        self.session_view_dirty = false;
    }

    pub fn sync_dirty_view(&mut self, state: &mut State) -> io::Result<()> {
        if self.session_view_dirty && self.world.is_some() {
            self.update_view(state)?;
            self.session_view_dirty = false;
        }
        Ok(())
    }

    pub fn update_after_tick(&mut self, state: &mut State, need_full_view: bool) -> io::Result<()> {
        if self.observer || self.world.is_none() || self.departure.is_some()
            || state.session.as_ref().is_some_and(|s| s.saving || !s.departure.is_empty()) {
            return self.update_view(state);
        }
        let world = self.world.as_ref().unwrap();
        let clock = world.clock();
        state.install_native_administration(world);
        if let Some(view) = state.session.as_mut() {
            let minute = clock.snapshot().total_minutes as u64;
            if view.total_minutes == minute { return Ok(()); }
            let date = clock.current_date();
            let day_changed = view.total_minutes / MINUTES_PER_DAY as u64 != clock.current_day() as u64;
            let place = world.player_current_place().unwrap_or_default();
            let place_changed = view.place != place;
            let in_transit = world.passenger_in_transit();
            if day_changed {
                state.date = Date::new(i32::try_from(date.year).map_err(io::Error::other)?, date.month, date.day);
                self.session_view_dirty = true;
            }
            if !need_full_view && !place_changed && !in_transit {
                view.hour = date.hour as u32;
                view.minute = date.minute as u32;
                view.total_minutes = minute;
                view.clock_ack = self.clock_ack;
                view.paused = self.control.paused;
                view.speed = self.control.speed as u32;
                return Ok(());
            }
            if !day_changed && !place_changed {
                let transport = serde_json::from_value(self.transport.view(world))?;
                if view.transport == Some(transport) {
                    view.hour = date.hour as u32;
                    view.minute = date.minute as u32;
                    view.total_minutes = minute;
                    if let Some(activities) = &mut view.activities {
                        activities.lesson = world.can_schedule_personal_activity(PersonalActivity::Lesson);
                        activities.rest = world.can_schedule_personal_activity(PersonalActivity::Rest);
                        activities.read_notice = world.can_schedule_personal_activity(PersonalActivity::ReadNotice);
                        activities.refresh_oral_work_booking(|| world.can_book_work());
                    }
                    if let Some(market) = view.market.as_mut() {
                        market.minute = view.total_minutes;
                    }
                    if let Some(relations) = view.relations.as_mut().filter(|relations| relations.drawer == "work") {
                        *relations = serde_json::from_value(self.view_input().work_view(world, "work"))?;
                    }
                    return Ok(());
                }
            }
        }
        self.update_view(state)?;
        self.session_view_dirty = false;
        Ok(())
    }

}

impl ViewInput {
    fn build(&self, world: &InitialWorld) -> io::Result<Session> {
        let clock = world.clock();
        let date = clock.current_date();
        let player = world.player();
        let place = world.player_current_place();
        let coordinates = place.and_then(|place| world.place_coordinates(place));
        let country = names::entity_or("political_units", &player.opening_source_id, &world.sources().polities()[&player.opening_source_id].name_zh, false);
        let cash = world.balance().ok_or_else(|| io::Error::other("正式人物账号缺失。"))?;
        let money = world.local_currency();
        let mut receipts = world.ledger().personal_receipts(&player.id).skip(self.finance_page * 6);
        let rows: Vec<_> = receipts.by_ref().take(6).map(|receipt| {
            let kind = match receipt.kind {
                "purchase" if receipt.reference.starts_with("personal_life:") => "个人采购",
                "purchase" if receipt.reference.starts_with("freight-lot:") => "货批采购",
                "opening_cash" => "开局现金", "purchase" => "购买", "wage" => "工资",
                "transport_fare" => "运输费用", "transport_refund" => "运输退款", "freight_sale" => "出售货批",
                "equity_issue" => "企业出资", "service_fee" => "服务费",
                "goods" => "货款", "freight" => "货运费", "dividend" => "分红",
                "estate_equity_return" => "清算股权返还", "research" => "研发支出",
                _ => "其他收支"
            };
            json!({"description":format!("{} · {kind}", minute_text(receipt.minute)),
                   "amount":format!("{}{}", if receipt.incoming { "+" } else { "−" },money.amount(receipt.amount))})
        }).collect();
        let property: Vec<_> = world.goods_held().filter_map(|(good, quantity, consumable)| {
            let (label, _, unit) = world.macro_economy().commodity_info(good)?;
            Some(json!({"id":good,"label":names::entity_or("commodities", good, label, false),"quantity":quantity,"unit":unit,"scale":1000,
                        "consume_quantity":if consumable {Some(quantity.min(1000))} else {None}}))
        }).collect();
        let mut character = serde_json::to_value(world.character_for_player())?;
        character["card"] = serde_json::to_value(crate::formal_ui::CharacterCard::read(world))?;
        character["settled_day"] = json!(clock.current_day());
        character["location"] = json!(world.character_location(&world.player().id).map(|location| {
            character_location_label(world, &location)
        }));
        character["in_transit"] = json!(world.passenger_in_transit());
        character["oral_contacts"] = json!(world.player_referral_contacts());
        let office = world.organizations().find(|org| Some(org.place.as_str()) == place
            && world.available_job_referral(&org.id).is_some());
        character["oral_referral"] = json!(office.map(|org| json!({"id":org.id,"label":names::entity_or("civic_organizations", &org.id, &org.name, false)})));
        let oral_work = world.oral_work_employment().map(|(job, booked)| {
            (job, "native:work".to_owned(), json!({
                "kind":"contract", "booked":booked, "can_book":world.can_book_work(),
                "present":place == Some(job.place.as_str()),
            }))
        }).or_else(|| world.oral_work_offer().map(|(job, vacancies)| {
            (job, format!("person:job_request:{}",job.id), json!({
                "kind":"offer", "vacancies":vacancies,
                "confirming":self.relations.is_none() && self.pending_job.as_deref() == Some(job.id.as_str()),
            }))
        }));
        let oral_work = oral_work.map(|(job, action, state)| json!({
            "employer":employer_label(world, &job.employer),
            "referred":world.player_knows_job_by_referral(&job.id),
            "employer_english":match job.employer.as_str() {
                "firm:opening_paris_workshop" => "Paris workshop",
                "firm:opening_paris_bakery" => "Paris bakery",
                id => employer_label(world,id),
            },
            "hours":job.hours,"wage_per_hour":job.wage_per_hour,"wage_polity":world.market_unit_at(&job.place),"wage_delay":job.wage_delay,
            "action":action,"revision":self.work_revision,"state":state,
        }));
        let activities = json!({
            "scheduled": world.scheduled_activity(),
            "lesson":world.can_schedule_personal_activity(PersonalActivity::Lesson),
            "rest":world.can_schedule_personal_activity(PersonalActivity::Rest),
            "read_notice":world.can_schedule_personal_activity(PersonalActivity::ReadNotice),
            "oral_notice":world.last_read_notice().map(|_| format!("课堂教师口述 · {}", world.lesson_notice())),
            "oral_work":oral_work,
            "oral_work_feedback":self.oral_work_feedback,
        });
        let messages = json!([{
            "source":"本地识字课堂", "received_at":"", "text":world.lesson_notice(), "action":""
        }]);
        let session: Session = serde_json::from_value(json!({
            "player":player.id,"polity":player.polity_id,
            "coordinates":coordinates.map(Vec::from).unwrap_or_default(),"place":place.unwrap_or_default(),
            "clock_ack":self.clock_ack,"hour":date.hour,"minute":date.minute,"paused":self.control.paused,
            "speed":self.control.speed,"total_minutes":clock.snapshot().total_minutes,
            "finance":{"summary":format!("现金 {} · 可用 {} · 预留 {}", money.amount(cash.cash), money.amount(cash.available), money.amount(cash.reserved)),
                       "page":self.finance_page,"more":receipts.next().is_some(),"rows":rows},
            "technology":{"country":country,"public_country":"","foundation":[],
                          "public_foundation":[],"project_active":false,"milestones":[]},
            "messages":messages, "activities":activities,
            "slots":self.slots,"slot_open":self.slot_open,"slot_error":self.slot_error,
            "property":property,"property_feedback":self.property_feedback,
            "market":self.market.as_ref().map(|page| page.view(world)),
            "relations":self.relations.as_ref().map(|drawer| self.work_view(world, drawer)),
            "transport":self.transport.view(world),
            "character":character,
            "departure":self.departure.map_or("", |quit| if quit {"quit"} else {"main_menu"})
        }))?;
        Ok(session)
    }

    fn work_view(&self, world: &InitialWorld, drawer: &str) -> Value {
        let confirmation = self.pending_job.as_ref().map(|_| json!({"title":"确认就业","body":"接受该岗位的工时和工资条件。"}));
        if drawer != "work" {
            let rows = organizations::directory(world, drawer);
            let selected = world.organization(&self.selected_organization).filter(|org|organizations::accessible(world,org,drawer));
            return json!({"selected":selected.map_or("",|org|org.id.as_str()),"rows":rows,"drawer":drawer,
                "has_work":true,"has_local":true,"work_revision":self.work_revision,"work_feedback":self.work_feedback,
                "work":selected.map(|org|organizations::details(world,org)).unwrap_or_default(),"confirmation":confirmation});
        }
        let mut work = Vec::new();
        let current = world.player_current_place();
        let home = place_label(world, world.player_home());
        let location = if let Some((port, arrival)) = world.passenger_return_progress() {
            format!("返航 · {} · 预计 {} 返港", place_label(world, port), minute_text(arrival))
        } else if let Some(plan) = world.travel_plan() {
            format!("在途 · {} → {} · 预计 {} 到达", place_label(world, &plan.route().from),
                place_label(world, &plan.route().to), minute_text(plan.arrival_minute()))
        } else {
            world.character_location(&world.player().id).map_or_else(|| "无活动地点".into(),
                |place| format!("当前 · {}", character_location_label(world, &place)))
        };
        work.push(json!({"label":"所在地与常住地", "details":[location, format!("常住 · {home}")],
            "actions":if world.can_move_player_home() {
                vec![work_action("在此登记迁居", "native:move_home", true)]
            } else { Vec::new() }}));

        for (label,key) in world.boat_menu(){
            work.push(json!({"label":"飞行艇客运","details":[label],
                "actions":if key.is_empty(){Vec::new()}else{vec![work_action("办理",&key,true)]}}));
        }
        if let Some(livelihood) = world.person_livelihood(&world.player().id) {
            let available = livelihood.budget.map_or_else(|| "—".into(), |budget| world.local_currency().amount(budget.available));
            let today = format!("可用现金 {available} · 主食持有 {} 千克 · 今日已食用 {} 千克",
                livelihood.food_held_milli, livelihood.food_received_today_milli);
            let last = livelihood.last_day.map_or_else(|| "暂无已结算日".into(), |day| {
                let outcome = day.food_shortfall.map_or("需求已满足", |reason| reason.label());
                format!("上次结算 {}/{} 千克 · {outcome}", day.food_received_milli, day.food_required_milli)
            });
            let mut details = vec![today, last];
            if let Some(day) = livelihood.last_day {
                details.push(format!("上次自动购粮支出 {}", world.local_currency().amount(day.automatic_food_expense)));
                if let Some(intake) = livelihood.last_food_intake.filter(|i| i.day == day.day) {
                    for portion in &intake.portions {
                        if let Some(issue) = &portion.public_issue {
                            details.push(format!("公粮实领 · {} {} 千克 · 无偿 · {}",
                                names::entity_or("commodities", &portion.commodity, &portion.commodity, false),
                                issue.quantity_milli, issue.center));
                        }
                    }
                }
            }
            if let Some(good) = world.pending_public_meal(&world.player().id) {
                details.push(format!("本站待领 · {} 1 千克 · 下次结算仍缺粮时领取",
                    names::entity_or("commodities", good, good, false)));
            }
            work.push(json!({"label":"每日生计", "details":details}));
            let (care,choice)=world.community_care_status();
            let actions=choice.into_iter().map(|withdraw|if withdraw {
                work_action("撤回候位","native:care_withdraw",true)
            } else {work_action("登记候位","native:care_request",true)}).collect::<Vec<_>>();
            work.push(json!({"label":"社区照护","details":[care],"actions":actions}));
            for status in world.public_hospital_status(){
                work.push(json!({"label":"短住病房","details":[status]}));
            }
            for (label,key) in world.personal_cinema(){
                work.push(json!({"label":"巡回放映","actions":[work_action(&label,&format!("native:cinema:{key}"),true)]}));
            }
            for (label,key) in world.spoken_choices(){
                work.push(json!({"label":"听讲与练说","actions":[work_action(&label,&format!("native:spoken:{key}"),true)]}));
            }
            for line in world.published_radio_accounts(){
                work.push(json!({"label":"当地公共广播账","details":[line]}));
            }
            for (label,key) in world.listening_choices(){
                work.push(json!({"label":"广播共听","actions":[work_action(&label,&format!("native:listen:{key}"),true)]}));
            }
            for (label,key) in world.budget_ballot_actions(){
                work.push(json!({"label":"预算代表改选","actions":[work_action(&label,&format!("native:budget-seat:{key}"),true)]}));
            }
            for (label,key) in world.public_hospital_actions(){
                work.push(json!({"label":"公立短住病房","actions":[work_action(&label,&format!("native:hospital:{key}"),true)]}));
            }
        }

        if let Some((_, household)) = world.household_of(&world.player().id) {
            let detail = format!("{} · {} 人 · 同住时共享余粮", place_label(world, &household.home), household.members.len());
            work.push(json!({"label":"共同住户", "details":[detail],
                "actions":[work_action("退出住户", "native:leave_household", true)]}));
        }

        if let Some(offer) = world.local_bread_offer() {
            let affordable = world.balance().is_some_and(|cash| cash.available >= offer.price);
            let detail = format!("{} · 可交付 {} 千克 · {} / 千克", employer_label(world, offer.firm), offer.quantity, world.local_currency().amount(offer.price));
            let label = if affordable { "买 1 千克" } else { "现金不足" };
            work.push(json!({"label":"本地面包", "details":[detail],
                "actions":[work_action(label, &format!("native:buy_bread|{}|{}", offer.site, offer.price), affordable)]}));
        } else if current.is_some() {
            work.push(json!({"label":"本地面包", "details":["当前没有可交付的本地报价"]}));
        }

        if let Some((job, booked, _)) = world.employment() {
            let can_book = world.can_book_work();
            let status = if booked { "已登记本日工作" }
                else if current != Some(job.place.as_str()) { "劳动合同有效 · 当前不在工作地点" }
                else if can_book { "可登记本日工作" }
                else { "劳动合同有效 · 本日无法登记" };
            work.push(json!({"label":job.label.as_deref().unwrap_or_else(|| employer_label(world, &job.employer)),
                "details":[format!("每班 {} 小时 · 时薪 {} · 日结后 {} 日发薪",job.hours,world.currency_at(&job.place).amount(job.wage_per_hour),job.wage_delay),
                           format!("工作地点 {}", place_label(world, &job.place)),
                           status],
                "actions":[work_action("登记工作", "native:work", can_book),
                           work_action("离职", "native:leave_employment", !booked)]}));
        } else {
            if let Some(label)=world.local_vacancy_panel() {
                work.push(json!({"label":label,"details":[],"actions":[]}));
            }
            let mut jobs = world.jobs().peekable();
            if current.is_some() && jobs.peek().is_none() {
                let consult = world.can_consult_player_work();
                work.push(json!({"label":"工作", "details":[if consult {"当地有可咨询的招聘"} else {"当前地点没有可申请的已知岗位"}],
                    "actions":if consult {vec![work_action("咨询本地招聘", "native:consult_work", true)]} else {Vec::new()}}));
            }
            for (job, vacancies) in jobs {
                work.push(json!({"label":job.label.as_deref().unwrap_or_else(|| employer_label(world, &job.employer)),
                    "details":[format!("空缺 {vacancies} · 每班 {} 小时 · 时薪 {}",job.hours,world.currency_at(&job.place).amount(job.wage_per_hour))],
                    "actions":[work_action("申请", &format!("person:job_request:{}",job.id), vacancies > 0)]}));
            }
        }

        json!({"selected":"","rows":[],"drawer":drawer,"has_work":true,"has_local":true,
            "work_title":"生计、工作与旅行","work_revision":self.work_revision,"work_feedback":self.work_feedback,
            "work":work,"confirmation":confirmation})
    }
}

fn work_action(label: &str, id: &str, enabled: bool) -> Value {
    json!({"label":label,"id":id,"enabled":enabled})
}

fn perform_work_action(world: &mut InitialWorld, action: &str) -> io::Result<String> {
    match action {
        "native:work" => { world.book_work()?; Ok("已登记今日工作。".into()) }
        "native:leave_employment" => { world.leave_employment()?; Ok("已离职。".into()) }
        "native:move_home" => { world.move_player_home()?; Ok("迁居已登记。".into()) }
        k if k.starts_with("native:float:") => world.book_boat(k),
        "native:consult_work" => {
            world.consult_local_work(&world.player().id.clone())?;
            Ok("已查看当地入门岗位。".into())
        }
        s if s.starts_with("native:cinema:")=>world.sign_personal_cinema(&s["native:cinema:".len()..]),
        s if s.starts_with("native:spoken:")=>world.sign_spoken_course(&s["native:spoken:".len()..]),
        s if s.starts_with("native:listen:")=>world.reserve_listening(&s["native:listen:".len()..]),
        s if s.starts_with("native:budget-seat:")=>world.cast_budget_ballot(&s["native:budget-seat:".len()..]),
        s if s.starts_with("native:hospital:")=>world.sign_hospital_order(&s["native:hospital:".len()..]),
        "native:care_request" => { world.request_community_care(false)?; Ok("已登记照护候位。".into()) }
        "native:care_withdraw" => { world.request_community_care(true)?; Ok("已撤回照护申请。".into()) }
        "native:leave_household" => {
            if !world.leave_household(&world.player().id.clone()) {
                return Err(io::Error::other("当前没有共同住户。"));
            }
            Ok("已退出共同住户。".into())
        }
        _ => match action.split_once('|').and_then(|(kind, rest)| {
            let (subject, detail) = rest.split_once('|')?;
            Some((kind, subject, detail))
        }) {
            Some(("native:buy_bread", site, price)) => {
                let price = price.parse::<i64>().ok();
                if !world.local_bread_offer().is_some_and(|offer| offer.site == site && Some(offer.price) == price) {
                    return Err(io::Error::other("当地报价已变动，请查看当前报价。"));
                }
                let paid = world.buy_local_bread(1)?;
                Ok(format!("已支付 {paid}，面包已入持有物。"))
            }
            _ => Err(io::Error::other("无法识别该操作。")),
        },
    }
}

fn place_label<'a>(world: &'a InitialWorld, place: &'a str) -> &'a str {
    world.place_name(place)
}

fn character_location_label(
    world: &InitialWorld, location: &wwo_map_lab::formal_bootstrap::CharacterLocation<'_>,
) -> String {
    let place = place_label(world, location.place);
    let polity = location.polity_id.and_then(|id| world.sources().polities().get(id));
    polity.map_or_else(|| place.into(), |polity| format!("{place} · {}",
        names::entity_or("political_units", location.polity_id.unwrap_or_default(), &polity.name_zh, false)))
}

fn market_unit_for_view<'a>(world: &'a InitialWorld, id: &'a str) -> Option<&'a str> {
    let unit = id.strip_prefix("state:")?;
    let unit = world.sources().polity_population_bindings().get(unit).map_or(unit, String::as_str);
    world.macro_economy().markets().contains_key(unit).then_some(unit)
}

fn employer_label<'a>(world: &'a InitialWorld, id: &'a str) -> &'a str {
    if let Some(label) = names::name_ref(id, false) { return label; }
    if let Some(org) = world.organizations().find(|org| org.firm.as_deref() == Some(id) || org.id == id) {
        return names::name_ref(&org.id, false)
            .unwrap_or_else(|| names::safe_label(&org.name, true, "未载明组织"));
    }
    match id {
        "firm:opening_paris_workshop" => "巴黎工坊",
        "firm:opening_paris_bakery" => "巴黎面包坊",
        "market:legacy_aggregate:empire_of_japan" => "日本地区市场（横滨港）",
        _ => "未载明组织",
    }
}

fn minute_text(minute: i64) -> String {
    let mut clock = GameClock::default();
    let _ = clock.advance_minutes(minute);
    let date = clock.current_date();
    format!("{}-{:02}-{:02} {:02}:{:02}", date.year,date.month,date.day,date.hour,date.minute)
}

impl TransportPage {
    fn search(&mut self, world: &InitialWorld) {
        let net = world.transport();
        self.destinations = (!self.query.is_empty() || self.category != 0).then(|| {
            net.nodes().filter(|node| {
                use wwo_map_lab::transport::NodeKind;
                let category = match self.category {
                    1 => node.kind == NodeKind::City,
                    2 => node.kind == NodeKind::Port,
                    3 => node.kind == NodeKind::Area,
                    _ => matches!(node.kind, NodeKind::City | NodeKind::Port | NodeKind::Area),
                };
                category && node.id != world.last_station() && world.can_book_transport_to(&node.id)
                    && net.coverage(&node.id) == NodeCoverage::Connected
                    && (self.query.is_empty() || world.place_name(&node.id).to_lowercase().contains(&self.query)
                        || node.id.to_lowercase().contains(&self.query))
            }).take(8).map(|node| (node.id.clone(),world.place_name(&node.id).to_owned())).collect()
        }).unwrap_or_default();
    }

    fn passenger_quote(&self, world: &InitialWorld) -> Option<&Plan> {
        self.passenger_quote.as_ref().filter(|_| world.player_alive())
    }

    fn freight_reservation(&self, world: &InitialWorld) -> Option<u64> {
        let id = self.lot?;
        match world.freight_lots().find(|lot| lot.id == id)?.state {
            FreightState::InTransit { reservation_id, .. } => Some(reservation_id),
            _ => None,
        }
    }

    fn select_lot(&mut self, id: Option<u64>) {
        self.lot = id;
        self.passenger_quote = None;
        self.freight_quote = None;
        self.sale_quote = None;
        self.freight_feedback.clear();
    }

    fn refresh_quote(&mut self, world: &mut InitialWorld) {
        self.passenger_quote = None;
        self.freight_quote = None;
        self.passenger_feedback.clear();
        self.freight_feedback.clear();
        if self.cargo {
            if self.freight_reservation(world).is_none() && self.lot.is_some() && !self.destination.is_empty() {
                self.freight_feedback = self.act_on_freight(world, "freight_quote")
                    .err().map_or_else(String::new, |error| error.to_string());
            }
        } else if !self.destination.is_empty() && !world.passenger_in_transit()
            && self.destination != world.last_station() {
            match world.quote_player_travel(&self.destination, ModeSet::ALL) {
                Ok(plan) => self.passenger_quote = Some(plan),
                Err(error) => self.passenger_feedback = error.to_string(),
            }
        }
    }

    fn depart_passenger(&mut self, world: &mut InitialWorld, report_for_work: bool) -> io::Result<()> {
        let mut plan = self.passenger_quote.take()
            .ok_or_else(|| io::Error::other("请选择目的地并查询路线。"))?;
        if plan.departure_minute() < world.clock().snapshot().total_minutes {
            let updated = world.quote_player_travel(&self.destination, ModeSet::ALL)?;
            if !same_service(&plan, &updated) {
                self.passenger_quote = Some(updated);
                return Err(io::Error::other("费用或线路有变动，请确认新报价。"));
            }
            plan = updated;
        }
        if report_for_work { world.report_for_work(plan) } else { world.depart_player(plan) }
    }

    fn act_on_freight(&mut self, world: &mut InitialWorld, verb: &str) -> io::Result<String> {
        let id = self.lot.ok_or_else(|| io::Error::other("请选择货批。"))?;
        let money = world.freight_lots().find(|lot| lot.id == id).and_then(|lot| match &lot.state {
            FreightState::Delivered { destination } => Some(world.currency_at(destination)),
            FreightState::Interrupted { place } => Some(world.currency_at(place)),
            _ => None,
        }).unwrap_or_else(|| world.local_currency());
        match verb {
            "freight_quote" => {
                self.freight_quote = None;
                let plan = world.quote_freight(id, &self.destination, ModeSet::ALL)?;
                self.freight_quote = Some((id, plan));
                Ok(String::new())
            }
            "freight_dispatch" => {
                let (_, mut plan) = self.freight_quote.take().filter(|(lot, _)| *lot == id)
                    .ok_or_else(|| io::Error::other("请查询运输报价。"))?;
                if plan.departure_minute() < world.clock().snapshot().total_minutes {
                    let updated = world.quote_freight(id, &self.destination, ModeSet::ALL)?;
                    if !same_service(&plan, &updated) {
                        self.freight_quote = Some((id, updated));
                        return Err(io::Error::other("费用或线路有变动，请确认新报价。"));
                    }
                    plan = updated;
                }
                world.dispatch_quoted_freight(id, plan)?;
                Ok(FREIGHT_PAID.into())
            }
            "sale_quote" => {
                self.sale_quote = None;
                let quote = world.freight_sale_details(id)?;
                self.sale_quote = Some((id, quote));
                Ok("收购报价待确认 · 成交量和货款以交割时核定为准".into())
            }
            "sale_confirm" => {
                let (_, quote) = self.sale_quote.take().filter(|(lot, _)| *lot == id)
                    .ok_or_else(|| io::Error::other("请获取交割地市场报价。"))?;
                let settled = world.sell_freight(id, quote.unit_centimes)?;
                let complete=world.freight_lots().any(|lot|lot.id==id && matches!(lot.state,FreightState::Sold{..}));
                if complete { Ok(format!("货批售罄 · 累计净收益 {}",money.signed(settled))) }
                else { Ok(format!("部分交割 · 本次货款扣补收运费后 {}",money.signed(settled))) }
            }
            _ => Err(io::Error::other("未知货运操作。")),
        }
    }

    fn view(&self, world: &InitialWorld) -> Value {
        let destinations: Vec<_> = self.destinations.iter()
            .map(|(id, label)| json!({"id":id,"label":label})).collect();
        let preview = self.passenger_quote(world);
        let mut passenger_lines = Vec::new();
        if let Some(plan) = world.travel_plan().or(preview) {
            if let Some((port, arrival)) = world.passenger_return_progress() {
                passenger_lines.push(format!("返航 · {} · 预计 {} 返港", world.place_name(port), minute_text(arrival)));
                passenger_lines.push(format!("原约目的地 {} · 运费 {}", world.place_name(&plan.route().to), world.currency_at(&plan.route().from).amount(plan.fare_centimes())));
            } else {
                let status = if world.passenger_moving() { "在途" } else if world.passenger_in_transit() { "等候发车或换乘" } else { "报价" };
                passenger_lines.push(format!("{status} · {}", world.place_name(&plan.route().to)));
                passenger_lines.extend(describe_plan(world, plan, false));
            }
        }
        let lots: Vec<_> = world.freight_lots().rev().map(|lot| {
            let name = names::entity_or("commodities", &lot.good,
                world.macro_economy().commodity_info(&lot.good).map_or("", |term| term.0), false);
            let status = match lot.state {
                FreightState::InTransit {reservation_id, ..} if world.transport_return_arrival_minute(reservation_id).is_some() => "返航",
                FreightState::Purchased => "待发运", FreightState::InTransit {..} => "在途",
                FreightState::Interrupted {..} => "中断",
                FreightState::Delivered {..} if lot.quantity_milli == 0 => "已抵达 · 无余货",
                FreightState::Delivered {..} => "已抵达",
                FreightState::Sold {..} => "已出售",
            };
            let owner = if lot.owner() == world.player().id {"个人"} else {employer_label(world,lot.owner())};
            let place: &str = match &lot.state {
                FreightState::Purchased => &lot.origin,
                FreightState::Interrupted { place } => place,
                FreightState::InTransit { reservation_id, .. } if world.transport_return_arrival_minute(*reservation_id).is_some() =>
                    world.freight_progress(*reservation_id).0.unwrap_or(&lot.origin),
                FreightState::InTransit { destination, .. } | FreightState::Delivered { destination }
                    | FreightState::Sold { destination, .. } => destination,
            };
            json!({"id":lot.id,"label":format!("第 {} 批 · {name} · {} · {status} · {owner}",lot.id,world.place_name(place)),
                "selected":self.lot==Some(lot.id)})
        }).collect();
        let mut freight_lines = Vec::new();
        let mut freight_actions = Vec::new();
        let mut freight_stops = Vec::new();
        let lot = self.lot.and_then(|id| world.freight_lots().find(|lot| lot.id == id));
        if let Some(lot) = lot {
            let units = lot.quantity_milli as f64 / 1000.0;
            let unit = world.macro_economy().commodity_info(&lot.good).map_or("", |term| term.2);
            let tonnes = world.macro_economy().freight_tonnes(&lot.good, units).unwrap_or_default();
            let name = names::entity_or("commodities", &lot.good,
                world.macro_economy().commodity_info(&lot.good).map_or("", |term| term.0), false);
            let amount = crate::market_ui::format_quantity(lot.quantity_milli, 1000);
            let basis = match lot.state {
                FreightState::InTransit {..} => "在途",
                FreightState::Purchased | FreightState::Sold {..} => "采购",
                _ => "现余",
            };
            let mut quantity = format!("第 {} 批 · {name} · {basis} {amount} {unit}",lot.id);
            if unit != "吨" { quantity.push_str(&format!(" · {tonnes:.3} 吨")); }
            freight_lines.push(quantity);
            match &lot.state {
                FreightState::InTransit {reservation_id, destination} => {
                    let (at, plan) = world.freight_progress(*reservation_id);
                    if let Some(arrival) = world.transport_return_arrival_minute(*reservation_id) {
                        freight_lines.push(format!("返航 · {} · 预计 {} 返港", world.place_name(at.unwrap_or(&lot.origin)), minute_text(arrival)));
                        freight_lines.push(format!("原约目的地 {}", world.place_name(destination)));
                    } else {
                        freight_lines.push(format!("上一站 {} · 目的地 {}", world.place_name(at.unwrap_or(&lot.origin)), world.place_name(destination)));
                        if let Some(plan) = plan {
                            freight_stops=route_stops(plan);
                            freight_lines.extend(describe_plan(world, plan, true));
                        }
                    }
                }
                FreightState::Sold { destination, revenue_centimes, net_centimes } => {
                    freight_lines.push(format!("{} · 售价合计 {} · 净收益 {}",world.place_name(destination), world.currency_at(destination).amount(*revenue_centimes), world.currency_at(destination).signed(*net_centimes)));
                }
                state => {
                    let (place, delivery) = match state {
                        FreightState::Purchased => (lot.origin.as_str(), false),
                        FreightState::Interrupted {place} => (place.as_str(), false),
                        FreightState::Delivered {destination} => (destination.as_str(), true),
                        _ => unreachable!(),
                    };
                    let location = if delivery {"已抵达"} else if matches!(state,FreightState::Interrupted {..}) {"运输中断于"} else {"待发运 · 始发地"};
                    freight_lines.push(format!("{location} {}", world.place_name(place)));
                    if let Some((sent,loss,arrival))=lot.last_dispatch_quantities() {
                        let qty=|n|crate::market_ui::format_quantity(n,1000);
                        freight_lines.push(format!("本段发运 {} {unit} · 登记损耗 {} {unit}",qty(sent),qty(loss)));
                        if let Some(arrival)=arrival {
                            freight_lines.push(format!("到站 {} {unit} · 现余 {amount} {unit}",qty(arrival)));
                        } else if lot.quantity_milli==0 {
                            freight_lines.push("站内过期也计入损耗，抵达时数量未单列。".into());
                        }
                    }
                    if lot.quantity_milli==0 {
                        freight_lines.push("无可售余货，无法继续转运。".into());
                    } else if !self.destination.is_empty() && self.destination != place {
                        if self.freight_quote.is_none() {
                            freight_actions.push(json!({"id":"freight_quote","label":"更新报价"}));
                        }
                    }
                    let plan=self.freight_quote.as_ref().filter(|(id, _)| *id == lot.id && lot.quantity_milli>0);
                    if plan.is_some() {freight_actions.push(json!({"id":"freight_dispatch","label":"确认发运"}));}
                    if delivery && lot.quantity_milli>0 {
                        freight_actions.push(json!({"id":"sale_quote","label":"委托销售报价"}));
                        if let Some((_, quote)) = self.sale_quote.filter(|(id, _)| *id == lot.id) {
                            let currency=world.currency_at(place);
                            freight_lines.push(format!("报价可售 {} {unit} · 成交后预计余量 {} {unit}",
                                crate::market_ui::format_quantity(quote.quantity_milli,1000),
                                crate::market_ui::format_quantity(quote.remaining_milli,1000)));
                            freight_lines.push(format!("收购价 {} / {unit} · 报价收入 {}",
                                currency.amount(quote.unit_centimes),currency.amount(quote.amount_centimes)));
                            freight_actions.push(json!({"id":"sale_confirm","label":"确认出售"}));
                        }
                    }
                    if let Some((_,plan))=plan {
                        freight_stops=route_stops(plan);
                        let mut route=describe_plan(world,plan,true);
                        if let Some(fare)=route.first_mut(){fare.insert_str(0,"运费 "); }
                        freight_lines.extend(route);
                    }
                }
            }
        }
        json!({
            "destinations":destinations, "destination":self.destination,
            "destination_label": if self.destination.is_empty() { "" } else { world.place_name(&self.destination) },
            "cargo": self.cargo, "location":world.place_name(world.last_station()),
            "station_location": character_location_label(world, &world.character_location_at(world.last_station())),
            "can_plan_work_trip":world.employment().is_some_and(|(job, _, _)| world.player_current_place()
                .is_some_and(|place| place != job.place)),
            "can_move_home":world.can_move_player_home(),
            "can_commute":world.commute_base().is_some() || (world.employment().is_some() && world.player_current_place().is_some()),
            "active":world.passenger_in_transit(), "passenger_lines":passenger_lines,
            "passenger_notice":if self.passenger_feedback.is_empty() {passenger_notice(world)}else{self.passenger_feedback.clone()},
            "travel_confirm":preview.is_some() && !world.passenger_in_transit(),
            "report_for_work":preview.is_some_and(|plan| world.can_report_for_work(&plan.route().to)),
            "freight_can_plan":lot.is_some_and(|lot| lot.quantity_milli>0 && matches!(lot.state,
                FreightState::Purchased | FreightState::Interrupted { .. } | FreightState::Delivered { .. })),
            "lots":lots, "freight_lines":freight_lines,
            "freight_notice":if self.freight_feedback == FREIGHT_PAID &&
                !lot.is_some_and(|l|matches!(l.state,FreightState::InTransit{..})) {""} else {self.freight_feedback.as_str()},
            "freight_actions":freight_actions, "freight_stops":freight_stops
        })
    }
}

fn same_service(previous: &Plan, current: &Plan) -> bool {
    previous.fare_centimes() == current.fare_centimes()
        && previous.route().legs.iter().map(|leg| &leg.segment_id)
            .eq(current.route().legs.iter().map(|leg| &leg.segment_id))
}

// Saved travel notices retain their original text, including in older slots.
fn passenger_notice(world: &InitialWorld) -> String {
    let notice = world.travel_notice();
    for prefix in ["已支付 ", "行程在本站停止，已退还 "] {
        if let Some((raw, tail)) = notice.strip_prefix(prefix).and_then(|s| s.split_once(" 生丁")) {
            if let Ok(amount) = raw.parse::<i64>() {
                return format!("{prefix}{}{tail}", world.currency_at(world.last_station()).amount(amount));
            }
        }
    }
    notice.to_owned()
}

const FREIGHT_PAID:&str = "运费已支付。货批保留原货权，按预约分段运输。";

fn route_stops(plan:&Plan)->Vec<&str> {
    let legs=&plan.route().legs;
    let Some(first)=legs.first() else {return Vec::new()};
    std::iter::once(first.from.as_str()).chain(legs.iter().map(|leg|leg.to.as_str())).collect()
}

fn describe_plan(world: &InitialWorld, plan: &Plan, cargo:bool) -> Vec<String> {
    let route = plan.route();
    let mut lines = vec![
        format!("{} · 预计 {} 到达", world.currency_at(&plan.route().from).amount(plan.fare_centimes()), minute_text(plan.arrival_minute())),
    ];
    let mut modes = Vec::new();
    for leg in &route.legs {
        let mode = mode_name(leg.mode);
        if modes.last().copied() != Some(mode) { modes.push(mode); }
    }
    let tide_allowance: i64 = route.legs.iter().map(|leg|
        i64::from(wwo_map_lab::transport::map_data::shipping_delay_minutes(&leg.segment_id))).sum();
    if tide_allowance > 0 {
        lines.push(format!("潮汐可延后 {} 小时", tide_allowance / 60));
    } else {
        lines.push(format!("{} · {} 段", modes.join(" / "), route.legs.len()));
    }
    if cargo {
        let slots=plan.load_units();
        lines.push(format!("{} 出发 · 预约 {slots} 货位（每位最多 1 吨）",minute_text(plan.first_departure_minute())));
        if let [first,second]=route.legs.as_slice() {
            lines.push(format!("始发 {} → 中转 {} → 到达 {}",world.place_name(&first.from),
                world.place_name(&first.to),world.place_name(&second.to)));
        }
    } else {
        lines.push(format!("{} 出发 · 预约 {} 位", minute_text(plan.first_departure_minute()), plan.load_units()));
    }
    for leg in &route.legs {
        lines.push(format!("{} · {} → {}", mode_name(leg.mode), world.place_name(&leg.from), world.place_name(&leg.to)));
    }
    lines
}

impl MarketPage {
    fn view(&self, world: &InitialWorld) -> Value {
        let economy = world.macro_economy();
        let market = &economy.markets()[&self.unit];
        let label = |unit: &str| names::entity_or("political_units", unit,
            world.sources().polities().get(unit).map_or("", |polity| polity.name_zh.as_str()), false);
        let country = label(&self.unit);
        let money = wwo_map_lab::display_currency::currency(&self.unit);
        let minute = world.clock().snapshot().total_minutes;
        let mut book = Vec::new();
        let mut catalog = Vec::new();
        for id in market.commodities.keys() {
            let (name, category, unit) = economy.commodity_info(id).unwrap();
            let quote = world.player_market_quote(&self.unit, id);
            let item = json!({"id":id,"label":names::entity_or("commodities", id, name, false),
                "unit":unit,"category":category,"change_bp":quote.and_then(|q|q.change_bp),
                "observed":quote.map(|q|q.observed_minute),
                "price":quote.map_or_else(|| "—".into(), |q| money.number(q.unit_centimes)),
                "quantity":quote.map_or_else(|| "—".into(), |q| format!("{} {unit}", crate::market_ui::format_quantity(q.stock_milli(), 1000)))});
            if economy.purchasable(id) && quote.is_some_and(|q| !q.out_of_stock()) { book.push(item.clone()); }
            let matches_group = match self.group.as_str() {
                "谷物、薯类与干豆" => category == "agricultural_food",
                "工业制品" => category.starts_with("industrial"),
                "其他初级产品" => category != "agricultural_food" && !category.starts_with("industrial"),
                _ => true,
            };
            if matches_group { catalog.push(item); }
        }
        if matches!(self.group.as_str(),"all" | "谷物、薯类与干豆")
            && economy.commodity_info("grain").is_none() && world.firm_material_orders(None).any(|order| order.pending > 0)
        {
            catalog.push(json!({"id":"grain","label":"企业谷物原料","category":"order","price":"按企业订单","quantity":"—"}));
        }
        let info = economy.commodity_info(&self.good).or_else(||
            (self.good == "grain").then_some(("企业谷物原料","agricultural_food","千克")));
        let local = world.market_unit_for_person(&world.player().id) == Some(self.unit.as_str());
        let place = world.player_current_place().filter(|_| local).unwrap_or_default();
        let opportunities = world.market_opportunities(&self.good);
        let shown = opportunities.iter().find(|row| row.unit == self.unit && row.place == self.location)
            .or_else(|| opportunities.iter().find(|row| row.unit == self.unit));
        let sites: Vec<_> = opportunities.iter().map(|row| json!({
            "unit":row.unit,"place":row.place,"point":row.point,
            "name":world.place_name(row.place),"country":label(row.unit),
            "ask":row.ask,"bid":row.bid,"carrier":row.carrier,"stock":row.stock,
            "production":row.production,"demand":row.demand,"pending_order":row.pending_order
        })).collect();
        let bread = (local && self.good == "bread").then(|| world.local_bread_offer()).flatten()
            .map(|offer| json!({
                "name":employer_label(world, offer.firm),"price":offer.price,"stock":offer.quantity,
                "affordable":world.balance().is_some_and(|cash| cash.available >= offer.price)
            }));
        let published = world.player_market_quote(&self.unit, &self.good);
        let offers = published.filter(|_| local && shown.is_some_and(|r| r.ask.is_some())).map(|row| {
            let (_, _, unit) = info.unwrap();
            json!([{"good":self.good,"commodity":self.good,"site":market.id,"place":place,
                    "seller":"当地市场","price":money.number(row.unit_centimes),
                    "currency":money.name,"unit":unit,"available":row.stock_milli()}])
        }).unwrap_or_else(|| json!([]));
        let quote = self.quote.as_ref().map(|row| json!({
            "token":row.token,"accepted":row.amount.is_ok(),"commodity":self.good,"site":market.id,
            "name":names::entity_or("commodities", &self.good, info.map_or("", |(name, _, _)| name), false),"quantity":row.quantity,"scale":1000,"quoted_quantity":row.quantity,
            "amount":row.amount.as_ref().ok(),"price":row.amount.as_ref().ok().map(|_|row.price),
            "currency":"formal_simulation_minor_v1","currency_name":money.name,
            "unit":info.map_or("", |(_,_,unit)|unit),
            "error":row.amount.as_ref().err().map(String::as_str).unwrap_or(""),"onsite":true
        }));
        let countries: Vec<_> = economy.markets().keys().map(|unit| json!({"id":format!("state:{unit}"),"label":label(unit)})).collect();
        let logistics: Vec<_> = economy.last_arrivals().iter().map(|shipment| (shipment, true))
            .chain(economy.shipments().iter().map(|shipment| (shipment, false))).filter(|(shipment, _)| {
            self.scope == "international" || shipment.origin == self.unit || shipment.destination == self.unit
        }).map(|(shipment, arrived)| {
            // Only the shipments sheet needs the alternate display text. Resolve
            // existing contract identifiers here, before they become labels.
            let bilingual=self.content=="transport";
            fn place<'a>(world:&'a InitialWorld,id:&'a str,en:bool)->&'a str {
                let name=world.place_display_name(id,en);
                if en && names::is_placeholder(name) {world.place_name(id)} else {name}
            }
            let mut timing_en=None;
            let timing = if let Some(c) = &shipment.carriage {
                if let Some(arrival) = world.transport_return_arrival_minute(c.reservation) {
                    let stop = world.transport_stop_for_reservation(c.reservation);
                    let date=minute_text(arrival);
                    if bilingual {timing_en=Some(format!("返航 · {} · 预计 {date} 返港",stop.map(|id|place(world,id,true)).unwrap_or_default()));}
                    format!("返航 · {} · 预计 {date} 返港",stop.map(|id|world.place_name(id)).unwrap_or_default())
                } else if c.held {
                    let stop = world.transport_stop_for_reservation(c.reservation);
                    if bilingual {timing_en=Some(format!("停运待续 · {}",stop.map(|id|place(world,id,true)).unwrap_or_default()));}
                    format!("停运待续 · {}",stop.map(|id|world.place_name(id)).unwrap_or_default())
                } else {
                    format!("{} {}", if arrived {"已交付"} else {"预计到达"}, minute_text(c.arrival_minute))
                }
            } else {
                format!("{} {}", if arrived {"已交付"} else {"旧约到达"}, minute_text(shipment.arrival_hour * 60))
            };
            let relief = if bilingual { world.relief_settlement(shipment) } else { None };
            let info=economy.commodity_info(&shipment.commodity);
            let money=wwo_map_lab::display_currency::currency(&shipment.origin);
            let display=|en:bool| {
                let unit = crate::market_ui::market_unit(info.map_or("", |(_,_,unit)|unit),en);
                let timing=if en {timing_en.as_ref().unwrap_or(&timing)} else {&timing};
                let mut details = format!("{:.3} {unit} · {timing}\n货值 {}", shipment.units, money.localized(shipment.value_centimes,en));
                if let Some(c) = &shipment.carriage {
                    if let Some(slots) = c.mass_slots { details.push_str(&format!(" · {slots} 货位")); }
                    details.push_str(&format!(" · 本次预约运费 {}", money.localized(c.fare_centimes,en)));
                    if let Some(bill) = &relief {
                        let amount = |v| money.localized(v, en);
                        let disposition = if c.returning {
                            if en { "Relief return".to_owned() } else { "公粮退运".to_owned() }
                        } else if c.held {
                            if en { "Relief on hold".to_owned() } else { "公粮待续".to_owned() }
                        } else {
                            let label = match (arrived, en) {
                                (true, false) => "公粮实收", (false, false) => "公粮预计",
                                (true, true) => "Relief received", (false, true) => "Relief ETA qty",
                            };
                            format!("{label} {:.3}", bill.net_units)
                        };
                        let tax = match (c.returning, en) {
                            (true, false) => "退运解冻", (true, true) => "Return release",
                            (false, false) => "自有税解冻", (false, true) => "Own duty released",
                        };
                        let [cover, duty, held, net] = if en { ["Cover", "Duty", "Held", "Net paid"] }
                            else { ["保费", "应计税", "冻结", "国库净付"] };
                        details.push_str(&format!("\n{disposition} · {cover} {} · {net} {}\n{duty} {} · {held} {} · {tax} {}",
                            amount(bill.premium), amount(bill.net_paid), amount(bill.assessed),
                            amount(bill.frozen), amount(bill.released)));
                    }
                }
                // Contracting centers remain the same even when a carrier reroutes or returns.
                let country=|id:&str|if en {
                    names::entity_ref("political_units",id,true).map(str::to_owned).unwrap_or_else(||label(id))
                } else {label(id)};
                let from = country(&shipment.origin);
                let to = country(&shipment.destination);
                let endpoints = match shipment.carriage.as_ref().and_then(|c| c.centers.as_ref()) {
                    Some([a,b]) => {
                        let (start,end)=(place(world,a,en),place(world,b,en));
                        if shipment.origin == shipment.destination {
                            if start==from || end==from {format!("{start} → {end}")}
                            else {format!("{from} · {start} → {end}")}
                        } else {
                            let endpoint=|country:&str,place:&str| if country==place {
                                country.to_owned()
                            } else {format!("{country} {place}")};
                            format!("{} → {}",endpoint(&from,start),endpoint(&to,end))
                        }
                    }
                    None => format!("{from} → {to}"),
                };
                let good=names::entity_or("commodities",&shipment.commodity,info.map_or("",|(name,_,_)|name),en);
                [format!("{endpoints} · {good}"),details]
            };
            let [name,details]=display(false);
            let mut row=json!({"name":name,"details":details});
            if bilingual {row["english"]=json!(display(true));}
            row
        }).collect();
        let chart:Vec<_> = if self.content=="trend" {
            world.player_market_publications(&self.unit,&self.good,self.window as u32).into_iter().map(|row|
                json!({"minute":row.observed_minute,"value":if self.chart=="supply" {row.inventory} else {row.unit_centimes as f64}})
            ).collect()
        } else { Vec::new() };
        let orders: Vec<_> = world.firm_material_orders((self.scope != "international").then_some(self.unit.as_str()))
            .map(|row| {
                let paid = row.goods_payment.as_ref();
                json!({"id":row.reference,"good":"谷物原料","buyer":row.buyer,"seller":row.seller,
                    "from":world.place_name(row.from),"to":world.place_name(row.to),
                    "pending":row.pending,"transit":0,"arrived":0,"delivered":row.delivered,"cancelled":0,
                    "goods_amount":paid.map(|payment| payment.amount),"freight_amount":0,
                    "currency":world.market_unit_at(row.from).unwrap_or(&self.unit),"onsite":true})
            }).collect();
        json!({"scope":self.scope,"content":self.content,"polity":format!("state:{}",self.unit),"country":country,
            "market_id":market.id,"region":"","good":self.good,"site":market.id,"window_days":self.window,
            "chart_kind":self.chart,"minute":minute,"book":book,"offers":offers,"places":[],"countries":countries,
            "observed":published.map(|q|q.observed_minute),"change_bp":published.and_then(|q|q.change_bp),
            "volume":published.and_then(|q|q.volume),"unmet":published.map(|q|q.unmet),
            "quote":quote,"orders":orders,"logistics":logistics,"chart":chart,"result":self.result,"collections":[],"focus":null,
            "catalog":catalog,"goods_group":self.group,"good_label":names::entity_or("commodities", &self.good, info.map_or("", |(name,_,_)| name), false),
            "good_unit":info.map_or("", |(_,_,unit)| unit),"sites":sites,"enterprise_offer":bread,
            "selected_site":shown.map(|site|site.place)})
    }
}

#[cfg(test)]
mod observer_tests {
    use super::*;
    use crate::{formal_ui, pop_debug_ui, world::World};

    #[test]
    #[ignore = "requires WWO_FORMAL_MAP_DATA"]
    fn formal_day_close_keeps_published_view_and_accepts_pause() -> io::Result<()> {
        let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("formal opening data"));
        let bootstrap = WorldBootstrap::load_from(&data)?;
        let lock = File::open(std::env::current_exe()?)?;
        let mut native = NativeSession::from_bootstrap(bootstrap, PathBuf::new(), PathBuf::new(), lock);
        native.enter_observer()?;
        let map: World = serde_json::from_value(json!({"tiles":[],"places":[],"polities":[],"admin":[]}))?;
        let mut state = State::new(&map);
        native.world.as_mut().unwrap().advance_migrated_domains(MINUTES_PER_DAY - 15, &Default::default())?;
        native.dispatch(Request::Clock { speed: 1, serial: 1 })?;
        native.update_view(&mut state)?;
        let start = Instant::now();
        assert!(!native.tick(native.next_tick, None, Default::default(), &mut state, TickPanels::default())?);
        eprintln!("23:45 native tick returned after {:.3} ms", start.elapsed().as_secs_f64() * 1000.);
        assert!(native.settling_day() && native.active_world().is_none());
        native.dispatch(Request::Clock { speed: 0, serial: 2 })?;
        native.update_view(&mut state)?;
        let view = state.session.as_ref().unwrap();
        assert!(view.paused && view.observer && view.clock_ack == 2);
        assert_eq!((view.hour, view.minute), (23, 45));
        while !native.tick(Instant::now(), None, Default::default(), &mut state, TickPanels::default())? {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        native.update_after_tick(&mut state, true)?;
        assert!(!native.settling_day() && native.active_world().is_some());
        assert_eq!(state.date.to_string(), "1900-01-02");
        assert_eq!(state.session.as_ref().unwrap().total_minutes, MINUTES_PER_DAY as u64);
        assert!(!native.tick(native.next_tick, None, Default::default(), &mut state, TickPanels::default())?);
        Ok(())
    }

    #[test]
    fn observer_native_lobby_global_monitor_and_normal_reentry() -> io::Result<()> {
        let data = std::env::var_os("WWO_DATA_DIR").map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"));
        // Exercise the real native dispatcher without a desktop profile, save
        // directory, graphics adapter or game loop.
        let bootstrap = WorldBootstrap::load_from(&data)?;
        let lock = File::open(std::env::current_exe()?)?;
        let mut native = NativeSession::from_bootstrap(bootstrap, PathBuf::new(), PathBuf::new(), lock);
        let map: World = serde_json::from_value(json!({"tiles":[],"places":[],"polities":[],"admin":[]}))?;
        let mut state = State::new(&map);
        native.update_view(&mut state)?;
        let lobby = state.lobby.as_ref().unwrap();
        assert!(lobby.observer_ready(false) && !lobby.observer_ready(true));
        native.dispatch(Request::Lobby { verb: "observe", polity: "", slot: 0 })?;
        assert!(native.observer, "{}", native.lobby_status);
        native.update_view(&mut state)?;
        assert_eq!(state.date.to_string(), "1900-01-01");
        let session = state.session.as_ref().unwrap();
        assert!(session.valid() && session.observer && session.paused);
        assert!(session.character.is_none() && session.activities.is_none() && session.slots.is_empty());
        assert!(native.active_world_mut().is_none());
        let world = native.active_world().unwrap();
        assert!(world.appointed_government().is_none());
        let origin = world.opening_source().to_owned();
        let foreign = world.macro_economy().markets().keys().find(|p| **p != origin).unwrap();
        let global = world.inspect_population_brief("world")?;
        assert_eq!(global.population_total, Some(1_595_074_246));
        let region = world.inspect_population_brief(foreign)?;
        assert!(region.population_total.is_some(), "{foreign}");
        let mut panel = pop_debug_ui::Panel::for_session(session.observer);
        panel.set_report(&region, None, None, None, world.macro_economy(), vec![]);
        assert_eq!(panel.status()["population_total"], json!(region.population_total));
        pop_debug_ui::verify_observer_monitor(&mut panel, world, &data);

        let activity = world.scheduled_activity();
        native.dispatch(Request::PersonalActivity { activity: PersonalActivity::Rest })?;
        native.dispatch(Request::OpenSlots { mode: "save" })?;
        assert!(!native.slot_open && native.active_world().unwrap().scheduled_activity() == activity);
        native.dispatch(Request::Clock { speed: 1, serial: 11 })?;
        native.update_after_tick(&mut state, true)?;
        assert!(state.session.as_ref().is_some_and(|s| s.observer && !s.paused && s.clock_ack == 11));
        native.dispatch(Request::HostAction { action: "system:main_menu" })?;
        native.update_view(&mut state)?;
        assert!(!native.observer && native.active_world().is_none() && state.session.is_none());
        native.dispatch(Request::Lobby { verb: "new", polity: &origin, slot: 0 })?;
        native.update_view(&mut state)?;
        let player = state.session.as_ref().expect("normal opening after observer");
        assert!(player.valid() && !player.observer && !player.polity.is_empty() && player.character.is_some());
        assert!(native.active_world_mut().is_some());
        Ok(())
    }
}
