mod config;
mod district_hover;
pub(crate) use district_hover::district_display_name;
mod events;
mod map;
mod menus;
mod gameplay;
mod observe;
mod warmup;
#[cfg(all(windows, feature = "visual-audit"))]
mod visual_audit;

use self::{config::Config, observe::{Observation, Trial}};
use crate::{
    battle_view, camera::{self, Camera}, compact::{self, Raster},
    formal_ui::{self, Command as HudCommand, Hud, Menu as HudMenu, Page as HudPage, Skin},
    hydrology, interface, landmarks, lobby, map_release, market_ui, menu_theme, overlay,
    politics::PoliticalVisuals, pop_debug_ui, prologue_ui,
    render::{self, Edit, Page, Renderer, View}, state::{self, Request, State}, terrain,
    timeline::{self, Date}, transport_scene, transport_ui,
    ui::{self, Action, CountryPanel, Hit, Mode, Object, Ui}, world::{Completion, Index, Reader, World},
};
#[cfg(windows)]
use crate::native_start;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File}, io::{self, Read}, path::{Path, PathBuf},
    sync::Arc, time::{Duration, Instant, SystemTime},
};
use winit::{event_loop::EventLoop, window::Window};
use wwo_map_lab::{battlefield_terrain::BattlefieldTerrain, military_grid::{GridTopology, MilitaryCell}};
use wwo_map_lab::diagnostics::{self, Diagnostic, DiagnosticReport, Severity};

pub(crate) enum HostEvent {
    #[cfg(windows)]
    WorldReady,
    FrameReady(Result<wgpu::SurfaceTexture,wgpu::SurfaceError>,Duration),
    Map(Completion),
    SurveyReady(Completion, Option<Box<crate::flag_territory::TerritoryFrames>>),
    Terrain(terrain::Completion),
    TerrainRegional(terrain::DecodeTicket,crate::map_timing::DecodeStamp,io::Result<Vec<u8>>),
    TerrainDetail(usize,Result<Vec<u8>,Diagnostic>),
    Rivers(Result<hydrology::Rivers, Diagnostic>),
    Model(u64,landmarks::ModelKey, io::Result<landmarks::ModelMesh>, Option<Arc<crate::city_models::CityLoadMemory>>),
    CityTile(u64,usize,io::Result<crate::city_models::CityPage>),
    CityPlan(u64,usize,io::Result<crate::city_plan::Plan>),
    CityPlanGeometry(u64,u64,io::Result<crate::overlay::Mesh>),
    CityCatalogue(io::Result<crate::city_models::Catalogue>),
}

const CACHE_BUDGET:usize=56*1024*1024;
const CACHE_TTL:Duration=Duration::from_secs(2);
const VIEW_SIZE:[u32;2]=[1280,720];
const COUNTRY_DOUBLE_CLICK:Duration=Duration::from_millis(380);

pub(super) struct Diagnostics {
    pub(super) rate: f64,
    pub(super) cpu_ms: f64,
    pub(super) tiles: usize,
    pub(super) visible: usize,
    pub(super) mib: f64,
    pub(super) streaming: bool,
}

struct Resident {page:Page,ready:Instant,used:Instant}
struct Drag {at:[f64;2],origin:[f64;2],last:Instant,bearing:bool,moved:bool}
struct Pose {camera:Camera,object:Option<Object>}
#[derive(Clone, Copy)]
struct SelectedMilitaryCell { cell: MilitaryCell, coordinates: [f64; 2] }

// Inverse projection can approach a shared meridian or the inclusive
// latitude limit from either side. Correct only pointer roundoff, before
// the QWG lookup and any deferred selection, never stored world addresses.
fn military_pointer_coordinates([mut lon, mut lat]: [f64; 2]) -> [f64; 2] {
    use wwo_map_lab::military_grid::{BAND_LONGITUDE_DEGREES, MAX_GRID_LATITUDE_DEGREES};
    const ROUNDING_DEGREES: f64 = 4. * f64::EPSILON * 180.;
    let seam = (lon / BAND_LONGITUDE_DEGREES).round() * BAND_LONGITUDE_DEGREES;
    if (lon - seam).abs() <= ROUNDING_DEGREES { lon = seam; }
    if (lat.abs() - MAX_GRID_LATITUDE_DEGREES).abs() <= ROUNDING_DEGREES {
        lat = MAX_GRID_LATITUDE_DEGREES.copysign(lat);
    }
    [lon, lat]
}

fn military_land_cell(point: [f64; 2], size: u8, topology: GridTopology, water: Option<bool>) -> Option<MilitaryCell> {
    // Keep unresolved QWG pages unpickable until the renderer can draw them.
    if water != Some(false) { return None; }
    MilitaryCell::at_with_topology(point, size, topology)
}

#[test]
fn military_grid_land_mask_preserves_band_and_polar_limits() {
    for topology in [GridTopology::Legacy, GridTopology::EdgeV2] {
        for size in [1, 5, 25, 50] {
            for point in [[5.99999, 38.], [6., 38.], [-180., -79.99], [180., 79.99], [0., 80.]] {
                assert_eq!(military_land_cell(point, size, topology, None), None);
                assert_eq!(military_land_cell(point, size, topology, Some(true)), None);
                let picked = military_land_cell(point, size, topology, Some(false)).unwrap();
                assert_eq!(picked.topology(), topology);
                assert_eq!(Some(picked), MilitaryCell::at_with_topology(point, size, topology));
                if topology == GridTopology::Legacy {
                    assert_eq!(Some(picked), MilitaryCell::at(point, size));
                }
                let tactical = SelectedMilitaryCell { cell: picked, coordinates: point }
                    .tactical_cell().unwrap();
                assert_eq!(tactical.topology(), topology);
            }
            assert_eq!(military_land_cell([6., 80.01], size, topology, Some(false)), None);
            assert_eq!(military_land_cell([6., -80.01], size, topology, Some(false)), None);
        }
    }
}

impl SelectedMilitaryCell {
    fn tactical_cell(self) -> Option<MilitaryCell> {
        MilitaryCell::at_with_topology(self.coordinates, 1, self.cell.topology())
    }
}
struct Focus {start:Instant, elapsed:Duration, camera:Camera, target:[f64;2], mpp:f64}
struct CountryClick {polity:usize,point:[f64;2],deadline:Instant}

fn observer_flag_polity(area: Option<usize>, click: Option<&CountryClick>, selected: Option<Object>) -> Option<usize> {
    // Country clicks wait for a possible double-click. The HUD can respond immediately.
    area.or_else(|| click.map(|c| c.polity))
        .or_else(|| match selected { Some(Object::Polity(i)) => Some(i), _ => None })
}

#[test]
fn observer_flag_follows_country_click_and_population_selection() {
    let click = CountryClick { polity: 2, point: [0., 0.], deadline: Instant::now() };
    let previous = Some(Object::Polity(1));
    assert_eq!(observer_flag_polity(None, None, previous), Some(1));
    assert_eq!(observer_flag_polity(None, Some(&click), previous), Some(2));
    assert_eq!(observer_flag_polity(Some(3), None, previous), Some(3));
    assert_eq!(observer_flag_polity(None, None, Some(Object::Place(1))), None);
}

// Projected overlays are reusable only at the published camera and viewport.
// A worker borrowing the world must not look like leaving a map or a session.
struct PublishedMap {
    camera: Camera,
    size: [u32; 2],
    mode: Mode,
    planning: bool,
    routes_projected: bool,
    #[cfg(windows)]
    supply_session: Option<u64>,
    vehicles: overlay::Mesh,
    vehicle_models: Vec<landmarks::VisibleModel>,
    vehicle_selection: Option<transport_ui::ObjectId>,
    cargo: bool,
    cargo_date: Option<Date>,
    viewer: Option<(String, bool)>,
    staff: Option<(overlay::Mesh, Vec<(overlay::Mesh, ui::Ink)>)>,
}
// Feedback only for frames requested by the regional freight timer. A
// world publication or a long first acquire isn't a measure of GPU load.
#[derive(Default)]
struct GlyphPacing {
    requested: bool,
    samples: u8,
    busy: u8,
    reduced: bool,
    clear_window: bool,
}

impl GlyphPacing {
    fn observe(&mut self, idle: bool) {
        self.samples += 1;
        self.busy += u8::from(!idle);
        // One window spans the maximum number of draws per step. Ignore
        // isolated misses and require two clear windows before speeding up.
        if self.samples < 8 { return; }
        if self.busy >= 3 { self.reduced = true; }
        else if self.busy == 0 && self.clear_window { self.reduced = false; }
        self.clear_window = self.busy == 0;
        self.samples = 0;
        self.busy = 0;
    }
}

struct Host {
    modifiers: winit::keyboard::ModifiersState,
    published_map: Option<PublishedMap>,
    military_edges: ui::SiteEdges,
    published_military_grid_topology: GridTopology,
    natural:Option<(terrain::Catalogue,winit::event_loop::EventLoopProxy<HostEvent>)>,
    events:winit::event_loop::EventLoopProxy<HostEvent>,
    landmarks:Option<landmarks::Landmarks>,
    presented_palaces:Vec<usize>,
    city_roofs:Vec<[f32;4]>,
    city_models:Option<crate::city_models::Catalogue>,
    city_reloading:bool,
    city_elevation:Option<terrain::SharedElevation>,
    transport_scene:Option<transport_scene::TransportScene>,
    traffic_motion: crate::cold_scene::traffic::Motion,
    glyph_interval: Option<Duration>,
    glyph_pacing: GlyphPacing,
    traffic_publication: Option<wwo_map_lab::formal_clock::ClockSnapshot>,
    sky_motion: crate::cold_scene::traffic::Motion,
    sky_interval: Duration,
    transport_selection:Option<transport_ui::ObjectId>,
    transport_detail:Option<(i64, transport_ui::Detail)>,
    resources: crate::resource_map::State,
    logistics: crate::thematic_map::Logistics,
    logistics_ui: crate::logistics_ui::State,
    thematic: crate::thematic_map::State,
    config:Config,window:Option<Arc<Window>>,renderer:Option<Renderer>,
    map_root:PathBuf,map_signature:Option<&'static [u8;8]>,fatal_error:Option<DiagnosticReport>,
    resource_warnings: Vec<String>,
    flag_frames:crate::flag_territory::TerritoryFrames,
    base_pixels:Option<(crate::world::Pixels,Option<crate::flag_territory::PieceTexture>)>,
    world:World,visuals:PoliticalVisuals,index:Index,base:Option<Page>,reader:Reader,cached:HashMap<usize,Resident>,
    failed:HashSet<usize>,candidate:Vec<usize>,visible:Vec<usize>,
    tile_view:Option<(Camera,[u32;2],bool,bool)>,
    camera:Camera,size:[u32;2],mode:Mode,state:State,map_style_theme:interface::MapStyleTheme,labels:bool,
    selected:Option<Object>,details:bool,country:Option<CountryPanel>,country_click:Option<CountryClick>,
    search:Option<String>,history:Vec<Pose>,focus:Option<Focus>,site:usize,
    hits:Vec<Hit>,shown_markers:HashSet<usize>,cursor:[f64;2],drag:Option<Drag>,velocity:[f64;2],moved_at:Instant,
    animate:bool,next_date:Instant,feedback:String,dirty:bool,
    last_input_check:Instant,version:Option<SystemTime>,last_palette:Option<(Date,u64)>,
    atlas:overlay::Atlas,started:Instant,water_phase:f64,last_water_tick:Instant,trial:Trial,
    hud:Hud,skin:Skin,exit_requested:bool,
    prologue: Option<prologue_ui::Draft>,
    opening_nav: lobby::Selection,
    selection_warmup: Option<warmup::Stage>,
    menu_themes:menu_theme::Themes,
    lobby_page:lobby::Page,lobby_country:usize,lobby_request:bool,country_directory:lobby::Directory,
    bridge_wait:Instant,seen_lobby_busy:bool,departure_requested:bool,
    #[cfg(windows)]
    opening_job:Option<native_start::OpeningJob>,
    debug:bool,perf_at:Instant,perf_frames:u32,perf:Diagnostics,
    population_debug:Option<pop_debug_ui::Panel>,
    dashboard_cache: pop_debug_ui::DashboardCache,
    district_hover: district_hover::Cache,
    published_desk: Option<(formal_ui::gameplay::Drawer, [u32; 2], Vec<(crate::overlay::Mesh, ui::Ink)>, Vec<ui::Hit>)>,
    screenshot:Option<PathBuf>,screenshot_status:Option<(Instant,String)>,
    last_frame_start:Instant,last_activity:Instant,jump_started:Option<Instant>,
    surface_hidden:bool,surface_retry_at:Instant,
    last_present:Instant,employment:state::EmploymentReference,market_focus_serial:u64,
    military_pick:Option<[f64;2]>,
    pending_military_pick:Option<[f64;2]>,
    military_notice:Option<formal_ui::MilitaryNotice>,
    last_camera_input:Option<Instant>,
    wheel_zoom:Option<map::WheelZoom>,
    sim_deferred_since:Option<Instant>,
    selected_army:Option<String>,
    pending_army:Option<String>,
    published_cell:Option<SelectedMilitaryCell>,
    staff_map:crate::staff_map::Layer,
    battle_terrain:Option<(MilitaryCell,Arc<BattlefieldTerrain>)>,
    battle_view:Option<battle_view::View>,
    battle_pointer_release:bool,
    map_pointer_release:bool,panel_pointer_press:bool,
}
pub(super) fn font(path:&Path)->io::Result<Raster> {
    let (_, expected) = image_asset_contract(path);
    File::open(path).and_then(|file| decode_rgba_checked(file, expected))
        .map_err(|error| image_asset_error(path, error).into_io())
}
pub(super) fn decode_rgba(source:impl Read)->io::Result<Raster> {
    decode_rgba_checked(source, None)
}
fn image_asset_contract(path: &Path) -> (&'static str, Option<[u32; 2]>) {
    match path.file_name().and_then(|name| name.to_str()) {
        Some("type.png") => ("ui.map_text", Some([1024,1024])),
        Some("hud-art.png") => ("ui.hud_art", Some([1024,1024])),
        Some("hud-type.png") => ("ui.hud_text", Some([
            crate::formal_ui::HUD_TYPE_WIDTH, crate::formal_ui::HUD_TYPE_BASE_HEIGHT,
        ])),
        _ => ("renderer.image", None),
    }
}
fn image_asset_error(path: &Path, cause: impl ToString) -> wwo_map_lab::diagnostics::Diagnostic {
    let (module, size) = image_asset_contract(path);
    let expected = size.map_or_else(|| "RGBA8 PNG".to_owned(), |[w,h]|format!("RGBA8 PNG, {w} x {h}"));
    wwo_map_lab::diagnostics::Diagnostic::error(
        "ui.image.load", module, "asset-load", "图像或字库无法加载", cause,
    ).with_path(path).with_expected(expected)
}
fn validate_png_layout(width:u32, height:u32, color:png::ColorType, depth:png::BitDepth,
    expected:Option<[u32;2]>) -> io::Result<()>
{
    if color != png::ColorType::Rgba || depth != png::BitDepth::Eight {
        return Err(io::Error::new(io::ErrorKind::InvalidData,
            format!("PNG 格式不符：需要 RGBA8，实际 {color:?}/{depth:?}，{width} x {height}")));
    }
    if let Some([w,h]) = expected {
        if [width,height] != [w,h] {
            return Err(io::Error::new(io::ErrorKind::InvalidData,
                format!("PNG 尺寸不符：需要 {w} x {h}，实际 {width} x {height}")));
        }
    }
    Ok(())
}
fn decode_rgba_checked(source:impl Read,expected:Option<[u32;2]>)->io::Result<Raster> {
    let mut reader=png::Decoder::new(source).read_info().map_err(|error|
        io::Error::new(io::ErrorKind::InvalidData,format!("PNG 头部无法解析：{error}")))?;
    let info=reader.info();
    validate_png_layout(info.width,info.height,info.color_type,info.bit_depth,expected)?;
    let mut pixels=vec![0;reader.output_buffer_size()];
    let info=reader.next_frame(&mut pixels).map_err(|error|
        io::Error::new(io::ErrorKind::InvalidData,format!("PNG 像素数据无法解码：{error}")))?;
    validate_png_layout(info.width,info.height,info.color_type,info.bit_depth,expected)?;
    pixels.truncate(info.buffer_size());
    Ok(Raster{size:[info.width,info.height],pixels})
}
pub(super) fn validate_image_assets(root:&Path)->Vec<wwo_map_lab::diagnostics::Diagnostic> {
    let mut diagnostics=Vec::new();
    for name in ["type.png","hud-art.png","hud-type.png"] {
        let path=root.join(name);
        // Check each header independently before allocating any decoded atlas.
        // Pixel stream decoding remains in font(), with the same asset context.
        let result=File::open(&path)
            .and_then(|file|png::Decoder::new(file).read_info().map_err(io::Error::from));
        match result {
            Ok(reader)=>{
                let info=reader.info();
                if let Err(error)=validate_png_layout(info.width,info.height,info.color_type,
                    info.bit_depth,image_asset_contract(&path).1)
                {
                    diagnostics.push(image_asset_error(&path,error).with_actual(format!(
                        "{} x {}, {:?}/{:?}",info.width,info.height,info.color_type,info.bit_depth,
                    )));
                }
            }
            Err(error)=>diagnostics.push(image_asset_error(&path,error)),
        }
    }
    diagnostics
}
fn hud_type_atlas(path: &Path) -> io::Result<Raster> {
    use crate::formal_ui::{HUD_TYPE_BASE_HEIGHT, HUD_TYPE_HEIGHT, HUD_TYPE_WIDTH};
    let mut base = font(path)?;
    let expected=[HUD_TYPE_WIDTH,crate::formal_ui::PACKED_TYPE_HEIGHT-HUD_TYPE_BASE_HEIGHT];
    let supplemental = decode_rgba_checked(&include_bytes!("../../../data/character/hud-glyphs.png")[..],Some(expected))
        .map_err(|error|wwo_map_lab::diagnostics::Diagnostic::error(
            "ui.hud_text.embedded_image","ui.hud_text","asset-load",
            "程序内嵌补充字库无法加载，需要匹配的程序构建",error,
        ).embedded("data/character/hud-glyphs.png")
            .with_expected(format!("RGBA8 PNG, {} x {}",expected[0],expected[1])).into_io())?;
    base.pixels.extend(supplemental.pixels);
    base.pixels.resize((HUD_TYPE_WIDTH * HUD_TYPE_HEIGHT * 4) as usize, 0);
    crate::formal_ui::system_glyphs::reset_uploads();
    base.size[1] = HUD_TYPE_HEIGHT;
    Ok(base)
}

fn ms(t:Instant)->f64 {t.elapsed().as_secs_f64()*1000.}

impl Host {
    fn sync_diagnostics(&mut self) {
        let report = diagnostics::current_report();
        let mut changed = false;
        for diagnostic in &report.diagnostics {
            if diagnostic.severity == Severity::Info { continue; }
            let text = diagnostic.to_string();
            if !self.resource_warnings.contains(&text) {
                self.resource_warnings.push(text);
                changed = true;
            }
        }
        if changed {
            let saved = diagnostics::persist_report(&report).to_string();
            self.resource_warnings.retain(|text| !text.starts_with("诊断报告：") && !text.starts_with("诊断报告未能保存。"));
            self.resource_warnings.insert(0, saved);
            self.dirty = true;
        }
    }

    fn report_diagnostic(&mut self, diagnostic: Diagnostic) {
        diagnostics::record(diagnostic);
        self.sync_diagnostics();
    }

    fn set_fatal(&mut self, stage: &str, error: &(dyn std::error::Error + 'static)) {
        diagnostics::set_stage(stage);
        let report = DiagnosticReport::from_error(stage, error);
        diagnostics::record_report(&report);
        if let Some(previous) = &mut self.fatal_error {
            previous.extend(report.diagnostics);
        } else {
            self.fatal_error = Some(report);
        }
    }

    fn new(config:Config,events:&EventLoop<HostEvent>,started:Instant)->io::Result<Self> {
        diagnostics::set_data_root(&config.root);
        diagnostics::set_stage("startup.host");
        #[cfg(windows)]
        let formal_map=config.native.is_some()||config.terrain_review;
        #[cfg(not(windows))]
        let formal_map=config.terrain_review;
        let use_release_root=formal_map
            ||(!config.root.join("world.json").is_file()
                &&map_release::root(&config.root).join("world.json").is_file());
        let map_root=if use_release_root {map_release::root(&config.root)} else {config.root.clone()};
        let map_signature=use_release_root.then_some(map_release::TILE_SIGNATURE);
        let natural=if formal_map {
            let (natural_root,packed)=config.terrain_root();
            let catalogue=terrain::Catalogue::open(&natural_root,packed,config.terrain_selection,config.terrain_layer_candidate.clone())?;
            if config.observe.is_some() {eprintln!("Terrain catalogue · {}",natural_root.display());}
            Some((catalogue,events.create_proxy()))
        }else{
            if config.terrain_candidate.is_some() || config.terrain_detail.is_some() {
                return Err(io::Error::other("Terrain candidates require the native game"));
            }
            None
        };
        let mut world=if formal_map {map_release::open(&map_root)?}
            else {World::open(&map_root.join("world.json"))?};
        let mut resource_warnings = if formal_map {
            map_release::add_city_ground(&mut world,&config.root).unwrap_or_else(|error|vec![format!("City ground: {error}")])
        } else { Vec::new() };
        let city_elevation = natural.as_ref().and_then(|(catalogue, _)| catalogue.city_elevation());
        let city_models = if formal_map && !config.terrain_review {
            match crate::city_models::Catalogue::open(config.root.join("city-models"), city_elevation.clone()) {
                Ok(catalogue)=>Some(catalogue),
                Err(error)=>{resource_warnings.push(format!("Building models · {error}"));None}
            }
        } else {None};
        let landmarks=if formal_map {
            Some(landmarks::Landmarks::install(&mut world,(!config.terrain_review).then_some(map_root.as_path()))?)
        } else {None};
        let mut camera=Camera::new(VIEW_SIZE);
        camera.local_models=landmarks.is_some();
        if world.tiles.first().is_none_or(|t|t.level!=0) || world.polities.len()>255
            || world.admin.iter().skip(255).any(|area| area.has_legacy_pixels())
        {return Err(io::Error::other("invalid world index"));}
        let atlas=overlay::Atlas::open(&config.root.join("type.json"))?;
        let mut skin=Skin::open(&config.root)?;
        let mut state=State::new(&world);
        #[cfg(windows)]
        if let Some(native)=&config.native {native.update_view(&mut state)?;}
        if let Some(path)=&config.world {
            if !config.managed||path.exists(){state.input(path,&world)?;}
        }
        if let Some(path)=&config.scenario {
            let bounds=compact::REGIONS.map(|region|world.tiles.iter().find(|t|t.path.starts_with(&format!("tiles/{region}-"))).unwrap().group);
            let mut model=timeline::Timeline::load_sites(&config.root.join("land-objects.json"),&bounds)?;
            model.apply(timeline::read(path,512*1024)?)?;
            state.date=model.date;
            state.timeline=Some(model);
        }
        if let Some(lobby) = &mut state.lobby { lobby.bind_map_areas(&world); }
        let connected=state.session.is_some();
        let labels=(formal_map||!connected&&!config.managed)&&!config.terrain_review;
        let lobby_country=world.polities.iter().position(|p|p.id=="country_fra").unwrap_or(0);
        let mode=if config.terrain_review {Mode::Geographic} else {Mode::Political};
        let preferences=config.preferences.as_deref().map(interface::Preferences::load).unwrap_or_default();
        crate::skin1900::select(preferences.interface_theme);
        skin.set_english(preferences.english);
        let menu_themes=menu_theme::Themes::open(&config.root,preferences.fixed_painting,preferences.last_painting);
        let visuals=PoliticalVisuals::open(&map_root,&world)?;
        let employment=state::EmploymentReference::open(&config.root)?;
        let index=Index::new(&world.tiles);
        let legacy_cover=natural.is_none()||config.scenario.is_some();
        let pixels = crate::world::Pixels::read_version(&map_root, &world.tiles[0], map_signature, legacy_cover)?;
        if !config.terrain_review {
            world.init_country_labels(natural.as_ref().and_then(|(catalogue, _)| catalogue.water_geometry()));
        }
        let mut pieces = crate::flag_territory::MapPieces::default();
        let (texture, changes) = pieces.read(0, &world.tiles[0], &pixels.ids);
        world.atlas_anchors = pieces.overview_anchors(world.fixed_admin_slots());
        let mut flag_frames = crate::flag_territory::TerritoryFrames::default();
        flag_frames.use_overview(&pieces);
        flag_frames.extend(changes);
        let reader=Reader::new(map_root.clone(),pieces,map_signature,legacy_cover,events.create_proxy());
        let mut trial = Trial::default();
        trial.last=config.observe.as_ref().filter(|_|!config.terrain_review).and_then(|path|timeline::read::<Observation>(path,128*1024).ok())
            .map(|input|input.id).unwrap_or_default();
        let resources=crate::resource_map::State::new(&config.root);
        let mut host = Self {flag_frames,base_pixels:Some((pixels,texture)),natural,events:events.create_proxy(),landmarks,city_models,city_reloading:false,city_elevation,transport_scene:None,transport_selection:None,transport_detail:None,resources,logistics:Default::default(),logistics_ui:Default::default(),thematic:crate::thematic_map::State::default(),config,map_root,map_signature,fatal_error:None,resource_warnings,world,visuals,index,reader,state,camera,atlas,started,base:None,window:None,renderer:None,
            modifiers: Default::default(),
            city_roofs:Vec::new(),
            cached:HashMap::new(),failed:HashSet::new(),candidate:Vec::new(),visible:Vec::new(),tile_view:None,
            size:VIEW_SIZE,mode,map_style_theme:preferences.map_style_theme,labels,selected:None,details:false,country:None,country_click:None,search:None,history:Vec::new(),focus:None,site:0,
            hits:Vec::new(),shown_markers:HashSet::new(),presented_palaces:Vec::new(),cursor:[640.,360.],drag:None,velocity:[0.;2],moved_at:Instant::now(),
            animate:false,next_date:Instant::now(),feedback:String::new(),dirty:true,last_input_check:Instant::now(),
            traffic_motion:Default::default(),glyph_interval:None,glyph_pacing:Default::default(),traffic_publication:None,
            sky_motion:Default::default(),sky_interval:Duration::ZERO,
            version:None,last_palette:None,water_phase:0.,last_water_tick:started,trial,hud:Hud{fullscreen:preferences.fullscreen,volume:preferences.volume,english:preferences.english,reduce_opening_motion:preferences.reduce_opening_motion,map_style_theme:preferences.map_style_theme,..Hud::default()},skin,exit_requested:false,
            prologue: None,menu_themes,selection_warmup:None,
            opening_nav: lobby::Selection::default(),
            lobby_page:lobby::Page::Home,lobby_country,lobby_request:false,country_directory:lobby::Directory::default(),
            bridge_wait:Instant::now(),seen_lobby_busy:false,departure_requested:false,
            #[cfg(windows)]
            opening_job:None,
            debug:false,perf_at:Instant::now(),perf_frames:0,population_debug:None,dashboard_cache:Default::default(),published_desk:None,
            district_hover:Default::default(),
            perf:Diagnostics{rate:0.,cpu_ms:0.,tiles:0,visible:0,mib:0.,streaming:false},
            screenshot:None,screenshot_status:None,last_frame_start:started,last_activity:started,jump_started:None,last_present:started,employment,market_focus_serial:0,
            surface_hidden:false,surface_retry_at:started,
            military_pick:None,pending_military_pick:None,military_notice:None,last_camera_input:None,wheel_zoom:None,sim_deferred_since:None,
            published_map:None,military_edges:Default::default(),published_military_grid_topology:GridTopology::Legacy,staff_map:Default::default(),selected_army:None,pending_army:None,published_cell:None,battle_terrain:None,battle_view:None,battle_pointer_release:false,
            map_pointer_release:false,panel_pointer_press:false};
        #[cfg(windows)]
        if let Some(native) = &mut host.config.native { native.set_world_events(host.events.clone()); }
        host.sync_diagnostics();
        Ok(host)
    }
    fn emit(&mut self,request:Request<'_>) {
        #[cfg(windows)]
        let changes_thematic=crate::thematic_map::changes_metrics(&request);
        #[cfg(windows)]
        if let Some(native)=&mut self.config.native {
            if self.opening_job.is_some() {return;}
            match native.begin_opening(&request, || {
                let renderer = self.renderer.as_ref().filter(|r| !r.has_cold_scene())?;
                renderer.cold_build(&self.world.places, self.base.as_ref()?, self.world.tiles.first()?,
                    self.landmarks.as_ref(), self.city_elevation.as_ref())
            }) {
                Ok(Some(job))=>{
                    self.opening_job=Some(job);
                    self.opening_nav.departure_cloud=None;
                    self.lobby_request=true;
                    self.feedback.clear();
                    self.bridge_wait=Instant::now();
                    self.dirty=true;
                    return;
                }
                Err(error)=>{
                    self.feedback=format!("无法开始读取：{error}");
                    self.hud.waiting_slot=false;
                    self.lobby_request=false;
                    self.dirty=true;
                    return;
                }
                Ok(None)=>{}
            }
            // Native inspection only selects the local drawer. The bridge still needs its request.
            if matches!(request, Request::Inspect { .. }) {
                self.dirty = true;
                return;
            }
            if !native.settling_day() { self.transport_detail=None; }
            let had_session=self.state.session.is_some();
            let revision=native.revision;
            self.feedback.clear();
            let dispatched=native.dispatch(request);
            let updated=native.update_view(&mut self.state);
            native.clear_view_dirty();
            self.exit_requested|=native.exit;
            let loaded=native.revision!=revision;
            if changes_thematic && dispatched.is_ok() {
                self.thematic.invalidate();
                self.logistics.invalidate();
                self.last_palette=None;
            }
            match updated {
                Ok(())=>{
                    if let Some(lobby) = &mut self.state.lobby { lobby.bind_map_areas(&self.world); }
                    self.world_view_changed(had_session, loaded, Instant::now());
                }
                Err(error)=>self.feedback=error.to_string(),
            }
            if let Err(error)=dispatched {self.feedback=error.to_string();}
            self.sync_diagnostics();
            self.dirty=true;
            return;
        }
        if let Err(e)=request.output(self.config.requests.as_deref()) {self.feedback=format!("Host request: {e}");}
    }
    fn market_command(&mut self,verb:&'static str,index:usize){
        if self.state.session.is_none(){self.feedback="当前没有进行中的游戏".into();return;}
        if verb=="local_market" || (verb=="market_link" && self.mode!=Mode::Economic) {
            self.open_market("");
            return;
        }
        if verb=="inventory" {
            self.hud_action(HudCommand::Page(HudPage::Property));
            return;
        }
        if matches!(verb,"open"|"market_link"){
            if self.mode!=Mode::Economic || self.hud.page==HudPage::Market{return;}
            let selected=self.selected.filter(|o|matches!(o,Object::Polity(i) if !self.world.polities[*i].display_only));
            let id=selected.map(|o|self.id(o)).unwrap_or_default();
            self.open_market(&id);
            return;
        }
        if verb=="close"{
            self.hud.quote_origin=None;
            self.hud.page=HudPage::Map;self.hud.market_chooser=None;self.hud.quantity=None;
            self.hud.market_map=false;self.hud.market_search=None;
            self.focus=None;self.velocity=[0.;2];
            self.emit(Request::Market{verb,id:"",site:"",quantity:0,token:0,viewport:self.size});return;
        }
        let Some(session)=self.state.session.as_ref() else{return;};
        let Some(v)=session.market.as_ref() else{return;};
        let mut id=String::new();let mut site=String::new();let mut quantity=0;let mut token=0;
        let actual=match verb {
            "book_page"=>{
                self.hud.quote_origin=None;
                self.hud.market_offset=index;
                return;
            }
            "map_locations" => {
                self.hud.page=HudPage::Map;
                self.hud.market_map=true;
                self.hud.market_search=None;
                self.select_transport(None);
                self.selected=None;self.country=None;self.details=false;self.search=None;
                return;
            }
            "market_back"|"search_locations" => {
                self.hud.page=HudPage::Market;
                self.hud.market_map=false;
                self.hud.market_offset=0;
                self.hud.market_search=(verb=="search_locations").then(String::new);
                if let Some(window)=&self.window {window.set_ime_allowed(self.hud.market_search.is_some());}
                return;
            }
            "location" => {
                let Some(row)=v.sites.get(index) else{return;};
                id=row.unit.clone();site=row.place.clone();
                self.hud.page=HudPage::Market;
                self.hud.market_map=false;
                verb
            }
            "carrier" => {
                let Some(place)=v.sites.get(index).map(|row|row.place.clone()) else{return;};
                self.choose_transport_destination(&place);
                return;
            }
            "local_bread"|"trend"|"back_good" => verb,
            "places"|"countries"=>{
                self.hud.market_chooser=if self.hud.market_chooser==Some(verb){None}else{Some(verb)};
                self.hud.market_search=None;
                self.hud.market_offset=0;return;
            }
            "regional" if v.region.is_empty()||!v.places.iter().any(|row|row.id==v.region)=>{
                let Some(row)=v.places.iter().find(|row|row.id==session.place).or_else(||v.places.first()) else{return;};
                id=row.id.clone();"region"
            }
            "international"|"domestic"|"regional"=>{id=verb.into();"scope"}
            "freight"=>{
                self.hud.quote_origin=None;
                self.emit(Request::Transport{verb:"cargo",id:""});
                self.hud.page=HudPage::Travel;
                self.hud.market_search=None;
                return;
            }
            "quotes"|"goods"|"transport"|"activity"=>{id=verb.into();"view"}
            "goods_group"=>{
                let Some((group,_))=market_ui::GOODS_GROUPS.get(index) else{return;};
                id=(*group).into();
                verb
            }
            "trends"=>{
                let Some(row)=v.book.iter().find(|row|row.id==v.good).or_else(||v.book.first()) else{return;};
                id=row.id.clone();"good"
            }
            "price"|"supply"=>{id=verb.into();"chart"}
            "window"=>{id=index.to_string();verb}
            "country"|"region"=>{
                let list=if verb=="country"{&v.countries}else{&v.places};
                let Some(row)=list.get(index) else{return;};
                id=row.id.clone();
                verb
            }
            "good"|"catalog_good"=>{
                let rows=if verb=="catalog_good"{&v.catalog}else{&v.book};
                let Some(row)=rows.get(index) else{return;};
                id=row.id.clone();
                if verb=="good" && v.content=="quotes" {
                    let body=formal_ui::page_rect(&self.hud,self.size,Some(session)).map_or(0.,|r|r[3]-194.);
                    let first=v.quote_first(&self.hud,market_ui::book_page_size(body,false));
                    self.hud.quote_origin=Some(formal_ui::QuoteOrigin {
                        scope:v.scope.clone(),polity:v.polity.clone(),market:v.market_id.clone(),
                        region:v.region.clone(),good:row.id.clone(),first,
                    });
                } else {
                    self.hud.quote_origin=None;
                }
                "good"
            }
            "offer"|"seller"=>{
                let Some(row)=v.offers.get(index) else{return;};
                id=if verb=="offer"{row.commodity.clone()}else{row.site.clone()};site=row.site.clone();verb
            }
            "edit"=>{if v.quote.is_some(){self.hud.quantity=Some(String::new());}return;}
            "requote"=>{
                let Some(quote)=&v.quote else{return;};
                let Some(value)=self.hud.quantity.as_deref().and_then(|s|market_ui::parse_quantity(s,quote.scale)) else{
                    self.feedback="请输入符合商品单位的数量。".into();return;
                };
                quantity=value;"quantity"
            }
            "buy"|"freight_buy"=>{
                let Some(quote)=v.quote.as_ref().filter(|q|q.accepted) else{return;};
                if self.hud.purchase_token==Some(quote.token)||self.hud.quantity.is_some(){return;}
                token=quote.token;self.hud.purchase_token=Some(token);verb
            }
            "quote_back"=>verb,
            "collect"=>{
                let Some(row)=v.collections.get(index) else{return;};
                id=row.shipment.clone();quantity=row.quantity;verb
            }
            _=>return,
        };
        if matches!(verb,"international"|"domestic"|"regional"|"country"|"region"|"goods"|"goods_group"|"transport"|"activity")
            || (verb=="quotes" && !matches!(v.content.as_str(),"good"|"trend")) {
            self.hud.quote_origin=None;
        }
        self.hud.quantity=None;self.hud.market_offset=0;self.hud.market_chooser=None;self.hud.market_search=None;
        self.emit(Request::Market{verb:actual,id:&id,site:&site,quantity,token,viewport:self.size});
    }

    fn type_market_search(&mut self, text: &str) {
        if let Some(query)=self.hud.market_search.as_mut() {
            if query.len()+text.len()<=80 {
                query.push_str(text);
                self.hud.market_offset=0;
                self.dirty=true;
            }
        }
    }

    fn open_market(&mut self, id: &str) {
        if self.observing() {
            self.open_overview(pop_debug_ui::Page::Market);
            return;
        }
        self.hud_action(HudCommand::Page(HudPage::Market));
        self.hud.quote_origin=None;
        self.hud.market_chooser=None;
        self.emit(Request::Market{verb:"open",id,site:"",quantity:0,token:0,viewport:self.size});
    }

    fn transport_detail_visible(&self) -> bool {
        self.transport_selection.is_some() && self.hud.page==HudPage::Map
            && self.hud.menu==HudMenu::None && self.country.is_none() && self.search.is_none() && !self.details
            && !self.hud.market_map
    }

    fn select_transport(&mut self, selection: Option<transport_ui::ObjectId>) {
        if self.transport_selection==selection {return;}
        if selection.is_some() {
            self.hud.desk.open(formal_ui::gameplay::Drawer::Closed);
            self.selected=None;
            self.details=false;
            self.country=None;
            self.country_click=None;
            self.feedback.clear();
        }
        self.transport_selection=selection;
        self.transport_detail=None;
        self.hud.transport_detail_expanded=false;
        self.dirty=true;
    }

    fn published_scope_matches(&self, planning: bool) -> bool {
        self.published_map.as_ref().is_some_and(|map| map.mode==self.mode && map.planning==planning
            && map.viewer.as_ref().map(|(id, observer)| (id.as_str(), *observer))
                == self.state.session.as_ref().map(|s| (s.player.as_str(), s.observer))
        )
    }

    fn published_projection_matches(&self, planning: bool) -> bool {
        self.published_scope_matches(planning) && self.published_map.as_ref()
            .is_some_and(|map|map.camera==self.camera && map.size==self.size)
    }

    fn cargo_projection_matches(&self) -> bool {
        let good=if self.mode==Mode::Economic {self.logistics_ui.good.as_deref()} else {None};
        self.published_projection_matches(false)
            && self.published_map.as_ref().is_some_and(|m|m.cargo && m.cargo_date==Some(self.state.date))
            && self.state.session.as_ref().is_some_and(|s|self.logistics.published_for(s,good,self.state.administration_revision))
            && self.logistics.cargo_projected_for(&self.camera,self.size)
    }

    // Before reprojection a retained marker belongs to the previous paint.
    // publish_snapshot clears these representatives when the visible book
    // changes. Any visible representative spanning the step can confirm
    // continuity for the shared clock, regardless of list order.
    fn continuing_freight(&self, minute:i64)->bool {
        let Some(session)=self.state.session.as_ref() else {return false;};
        let good=if self.mode==Mode::Economic {self.logistics_ui.good.as_deref()} else {None};
        if u64::try_from(minute)!=Ok(session.total_minutes)
            || minute % wwo_map_lab::formal_clock::MINUTES_PER_DAY < 15
            || !self.published_map.as_ref().is_some_and(|m|m.cargo && m.cargo_date==Some(self.state.date))
            || !self.logistics.published_for(session,good,self.state.administration_revision) {return false;}
        let Some(data)=self.logistics.snapshot() else {return false;};
        self.logistics.cargo_markers().iter().any(|marker| {
            let [x,y]=marker.position;
            let glyph = self.mode==Mode::Economic && self.camera.mpp>=crate::cold_scene::consignments::POLITICAL_MAX
                && marker.pixels_per_minute>0.;
            if !(marker.admitted || glyph) || !(0.0..self.size[0] as f32).contains(&x)
                || !(0.0..self.size[1] as f32).contains(&y) {return false;}
            let id=&marker.representative;
            let Ok(i)=data.cargo.binary_search_by_key(&id.reservation_id,|row|row.reservation) else {return false;};
            let row=&data.cargo[i];
            row.edge==marker.segment_id && id.lot_id.as_deref()==Some(row.lot.as_str())
                && id.commodity_id.as_deref()==Some(row.good.as_str())
                && row.starts<=minute-15 && minute<row.ends
        })
    }

    fn pick_transport(&mut self, point: [f64; 2]) -> bool {
        if self.mode == Mode::Economic { return false; }
        if !self.published_projection_matches(false) { return false; }
        if !self.mode.transport_overlay() || self.hud.page!=HudPage::Map || self.hud.menu!=HudMenu::None
            || self.search.is_some() || self.details || self.in_lobby() || self.hud.market_map {return false;}
        let selection=self.transport_scene.as_ref().and_then(|scene| {
            let map=self.published_map.as_ref()?;
            if self.mode==Mode::Political && self.camera.mpp<crate::cold_scene::consignments::POLITICAL_MAX
                && self.cargo_projection_matches() {
                if let Some(hit)=transport_scene::TransportScene::pick_freight(self.logistics.cargo_markers(),self.size,point) {
                    return Some(hit);
                }
            }
            if map.routes_projected {scene.pick(point)} else {None}
        });
        if selection.is_none() {return false;}
        self.select_transport(selection);
        true
    }

    fn planning_transport(&self) -> bool {
        let Some(session) = self.state.session.as_ref() else { return false; };
        let form_visible = self.hud.page == HudPage::Travel
            || (self.hud.page == HudPage::Market
                && session.market.as_ref().is_some_and(|market| market.content == "freight"));
        form_visible && self.hud.menu == HudMenu::None
            && self.hud.transport_directory.is_none() && self.search.is_none() && !self.details
            && session.transport.as_ref().is_some_and(transport_ui::TransportView::planning)
    }

    fn pick_transport_destination(&mut self, point: [f64; 2], place: Option<usize>) -> bool {
        if !self.planning_transport() || self.is_panel(point) { return false; }
        if let Some(index) = place {
            let id = self.world.places[index].id.clone();
            if self.choose_transport_destination(&id) { return true; }
        }
        let Some(world) = self.written_world() else { return false; };
        if !self.published_projection_matches(true) { return false; }
        let destination = self.transport_scene.as_ref()
            .and_then(|scene| scene.pick_destination(point, world)).map(str::to_owned);
        destination.is_some_and(|id| self.choose_transport_destination(&id))
    }

    fn transport_detail_action(&mut self, index: usize) {
        use transport_ui::Link;
        if !self.transport_detail_visible() {return;}
        let Some(link)=self.transport_detail.as_ref().and_then(|(_, detail)|detail.links.get(index)).map(|(_,link)|link.clone()) else{return;};
        match link {
            Link::Object(id)=>self.select_transport(Some(id)),
            Link::MapMode(mode)=>self.action(Action::Mode(mode)),
            Link::Travel(id)=>{self.choose_transport_destination(&id);}
            Link::CurrentTravel=>{
                self.hud_action(HudCommand::Page(HudPage::Travel));
                self.emit(Request::Transport{verb:"passenger",id:""});
            }
            Link::Market(unit)=>self.open_market(&format!("state:{unit}")),
            Link::Freight(id)=>{
                self.hud_action(HudCommand::Page(HudPage::Travel));
                self.emit(Request::Transport{verb:"lot",id:&id.to_string()});
            }
        }
    }

    fn choose_transport_destination(&mut self, id: &str) -> bool {
        if !self.written_world().is_some_and(|world|world.can_book_transport_to(id)) {
            return false;
        }
        if self.hud.page != HudPage::Travel {
            self.hud_action(HudCommand::Page(HudPage::Travel));
        }
        self.emit(Request::Transport{verb:"destination",id});
        true
    }

    fn transport_search(&mut self) {
        let query=format!("{}|{}",self.hud.transport_category,self.hud.transport_directory.as_deref().unwrap_or(""));
        self.emit(Request::Transport{verb:"search",id:&query});
    }

    fn type_transport_search(&mut self, text: &str) {
        if let Some(query)=self.hud.transport_directory.as_mut() {
            if query.len()+text.len() <= 96 {
                query.push_str(text);
                self.transport_search();
            }
        }
    }

    fn transport_command(&mut self, verb: &'static str, index: usize) {
        let id = match verb {
            "city" => {
                let Some(place) = self.world.places.get(index) else { return };
                let id = place.id.clone();
                self.choose_transport_destination(&id);
                return;
            }
            "destination" => {
                let Some(place) = self.state.session.as_ref().and_then(|s| s.transport.as_ref())
                    .and_then(|transport| transport.destinations.get(index)) else { return };
                place.id.clone()
            }
            "lot" => {
                let Some(lot) = self.state.session.as_ref().and_then(|s| s.transport.as_ref())
                    .and_then(|transport| transport.lots.get(index)) else { return };
                lot.id.to_string()
            }
            _ => String::new(),
        };
        if verb=="destination" {
            self.hud.transport_directory=None;
            if let Some(window)=&self.window {window.set_ime_allowed(false);}
        }
        if verb=="lot" {self.hud.transport_lots_open=false;}
        self.emit(Request::Transport { verb, id: &id });
    }
    fn apply_market_focus(&mut self,target:market_ui::MarketFocus) {
        if target.serial==self.market_focus_serial || !target.point.into_iter().all(f64::is_finite)
            || !target.mpp.is_finite() || target.mpp<=0. || !target.shift.is_finite() {return;}
        self.market_focus_serial=target.serial;
        self.focus=None;
        self.velocity=[0.;2];
        self.camera.focus_at(target.point,target.mpp,[target.shift,0.],self.size);
    }

    fn request_slot(&mut self,slot:u8,save:bool){
        if self.state.session.is_none(){return;}
        let action=format!("slot:{}:{slot}",if save{"save"}else{"load"});
        self.hud.menu=if save{HudMenu::Save}else{HudMenu::Load};
        self.hud.waiting_slot=true;
        self.emit(Request::HostAction{action:&action});
    }
    fn observing(&self) -> bool {
        self.state.session.as_ref().is_some_and(|s| s.observer)
    }

    fn open_overview(&mut self, page: pop_debug_ui::Page) {
        if self.population_debug.is_some() {
            self.hud.floating.raise(ui::floating::Kind::Dashboard);
        }
        if self.population_debug.is_none() {
            let observer = self.observing();
            let mut panel = pop_debug_ui::Panel::with_cache(observer, self.dashboard_cache.clone());
            panel.load_powers(&self.world, &self.state.date.to_string());
            self.population_debug = Some(panel);
            // Initialise the population scope even when the market opens first.
            if self.selected.is_some() {
                self.initial_population_location(self.selected);
            } else if !observer {
                let id = self.written_world().map(|world| {
                    world.player_current_place().unwrap_or_else(|| world.last_station()).to_owned()
                }).or_else(|| self.state.session.as_ref().map(|s| s.place.clone()).filter(|p| !p.is_empty()))
                    .unwrap_or_else(|| "world".into());
                self.inspect_population(id);
            }
        }
        self.population_page(page);
        self.dirty = true;
    }

    fn player_polity(&self)->Option<usize>{
        let id=&self.state.session.as_ref().filter(|s| !s.observer)?.polity;
        let id=id.strip_prefix("state:").unwrap_or(id);
        self.world.polities.iter().position(|p|p.id==id)
    }
    fn native_session_active(&self) -> bool {
        #[cfg(windows)]
        if let Some(native) = &self.config.native {
            return native.settling_day() || native.active_world().is_some();
        }
        false
    }
    fn written_world(&self) -> Option<&wwo_map_lab::formal_bootstrap::InitialWorld> {
        #[cfg(windows)]
        if let Some(native) = &self.config.native {
            return native.active_world();
        }
        None
    }

    fn military_map_visible(&self) -> bool {
        self.mode == Mode::Military && self.hud.page == HudPage::Map
            && self.hud.menu == HudMenu::None && self.native_session_active()
    }

    fn military_grid_active(&self) -> bool {
        // A district sheet renders political ink even when its menu root is Military.
        self.military_map_visible() && self.thematic.atlas.selected.is_none()
            && self.hud.military_grid && self.camera.mpp < 5000.
    }

    fn military_grid_topology(&self) -> GridTopology {
        if let Some(world) = self.written_world() { return world.military_grid_topology(); }
        // Settlement and panel reads temporarily borrow native worlds. Non-native
        // feeds have no explicit topology and must retain their legacy behavior.
        if self.native_session_active() { self.published_military_grid_topology }
        else { GridTopology::Legacy }
    }

    fn military_pointer_on_map(&self) -> bool {
        self.cursor.into_iter().zip(self.size)
            .all(|(pixel, limit)| pixel >= 0. && pixel < f64::from(limit))
            && !self.is_panel(self.cursor) && self.population_debug.is_none() && self.drag.is_none()
    }

    // Labels and notices still allow the map to pan and zoom beneath them.
    fn military_hover_covered(cursor: [f64; 2], size: [u32; 2], notice: Option<formal_ui::MilitaryNotice>,
                              hits: &[Hit]) -> bool {
        notice.is_some_and(|n| n.contains(cursor, size)) || hits.iter().rev().any(|hit|
            matches!(hit.action, Action::Select(Object::Place(_)))
                && lobby::contains(hit.area, cursor))
    }

    fn military_requested_size(&self) -> u8 {
        if self.camera.mpp < 180. { 5 } else if self.camera.mpp < 800. { 25 } else { 50 }
    }

    fn military_water_at(&self, point: [f64; 2]) -> Option<bool> {
        self.renderer.as_ref()?.military_water_at(&self.camera, self.size, point)
    }

    fn military_cell_at(&self, point: [f64; 2]) -> Option<MilitaryCell> {
        self.military_cell_from_surface(point, self.military_water_at(point), false)
    }

    fn military_cell_from_surface(&self, point: [f64; 2], water: Option<bool>, defer_site: bool) -> Option<MilitaryCell> {
        let cell = military_land_cell(point, self.military_requested_size(), self.military_grid_topology(), water)?;
        if defer_site { return Some(cell); }
        // Only registered sites resolve to 5 km. The world returns the 25 km
        // parent elsewhere. Resolve each point independently of the grid ink.
        if cell.size_km == 5 {
            if let Some(world) = self.written_world() {
                return world.military_site_grid(point, 5);
            }
            #[cfg(windows)]
            if let Some(sites) = self.config.native.as_ref().and_then(native_start::NativeSession::borrowed_military_sites)
                .filter(|sites| sites.topology() == cell.topology()) {
                return sites.cell_at(point);
            }
            return None;
        }
        Some(cell)
    }

    fn military_grid_size(&self) -> u8 {
        // Local sites subdivide only their own area. The pointer never
        // changes the background ruling or the selected order address.
        self.military_requested_size().max(25)
    }

    fn resolve_army_selection(&mut self) {
        if self.pending_army.is_none() { return; }
        let Some(world)=self.written_world() else { return; };
        let allowed=self.pending_army.as_deref().is_some_and(|id|world.player_commands_army(id)
            && world.armies().get(id).is_some_and(|army|world.military_counter_public(army)));
        self.selected_army=self.pending_army.take().filter(|_|allowed);
    }

    fn visible_military_selection(&self) -> Option<SelectedMilitaryCell> {
        if !self.military_grid_active() {
            return None;
        }
        let coordinates = self.military_pick?;
        let topology = self.military_grid_topology();
        let requested = self.military_requested_size();
        // Re-evaluate the original point when the tier changes during a
        // worker step. A previously shown 25 km cell may contain a 5 km site.
        let cell = if let Some(world) = self.written_world().filter(|_| topology == GridTopology::Legacy) {
            world.military_site_grid(coordinates, requested)?
        } else {
            self.military_cell_at(coordinates)?
        };
        Some(SelectedMilitaryCell { cell, coordinates })
    }

    fn military_selection_feedback(&self) -> Option<String> {
        if !self.feedback.is_empty() {
            return None;
        }
        let selection = self.visible_military_selection()?;
        let [lon,lat] = selection.cell.label_anchor().unwrap_or(selection.coordinates);
        let km = selection.cell.size_km;
        let mut message = if self.skin.english() {
            format!("Selected map cell · {km} km · {lon:.2}° lon, {lat:.2}° lat")
        } else {
            format!("地图选格 · {km} 公里 · 经度 {lon:.2}°、纬度 {lat:.2}°")
        };
        let [w,h] = self.size.map(f64::from);
        let in_view = self.camera.project([lon,lat], self.size)
            .is_some_and(|[x,y]| (0.0..w).contains(&x) && (0.0..h).contains(&y));
        if !in_view {
            message.push_str(self.skin.choose("  ·  参考点在屏外", "  ·  Map point off screen"));
        }
        if selection.cell.size_km > 1 && !self.observing() {
            let end_of_cell_label = message.len();
            message.push('\n');
            message.push_str(self.skin.military_keys());
            if let Some((world, id, army)) = self.selected_army.as_ref().and_then(|id| {
                let world = self.written_world()?;
                Some((world, id, world.armies().get(id)?))
            }) {
                let organization = world.organization_display_name(&army.government, self.skin.english());
                let label = self.skin.choose("军团", "army");
                let people = self.skin.choose("人", "troops");
                let serial = if world.player_commands_army(id) && world.military_counter_public(army) {
                    if army.cell.size_km == km && army.cell != selection.cell {
                        let note = self.skin.choose(" · 与军团驻格不同", " · Different from corps cell");
                        message.insert_str(end_of_cell_label, note);
                    }
                    id.strip_prefix("army:levy_").and_then(|s| s.parse::<u64>().ok())
                        .map_or_else(String::new, |n| format!(" #{n}"))
                } else { String::new() };
                message.push_str(&format!("  {organization} · {label}{serial} ({} {people})", army.strength));
            }
        }
        Some(message)
    }

    fn military_cell_label(&self, cell: MilitaryCell) -> String {
        let [lon, lat] = cell.label_anchor().unwrap_or_else(|| cell.center_lon_lat());
        if self.skin.english() {
            format!("{} km military area · longitude {lon:.2}°, latitude {lat:.2}°", cell.size_km)
        } else {
            format!("{} 公里军事地域 · 经度 {lon:.2}°、纬度 {lat:.2}°", cell.size_km)
        }
    }

    #[cfg(windows)]
    fn army_key(&mut self, key: &str, selection: SelectedMilitaryCell) -> bool {
        const RECRUITS:u64=100;
        if !matches!(key,"j"|"k"|"m") { return false; }
        let Some(world) = self.config.native.as_mut().and_then(native_start::NativeSession::active_world_mut) else {
            self.feedback=self.skin.choose("正在结算，请稍后重试","Settlement in progress. Try again shortly.").into();
            self.dirty=true;
            return true;
        };
        let result = match key {
            "j" => world.recruit_player_army(selection.coordinates, selection.cell, RECRUITS).map(Some),
            "k" => Ok(world.next_player_army(selection.cell, self.selected_army.as_deref()).map(str::to_owned)),
            "m" => self.selected_army.as_deref().ok_or_else(|| std::io::Error::other("select an army first"))
                .and_then(|id| world.march_player_army(id, selection.cell)).map(|()| self.selected_army.clone()),
            _ => return false,
        };
        match result {
            Ok(id) => {
                if key!="k" {self.thematic.invalidate();self.last_palette=None;}
                self.selected_army = id;
                self.feedback = if key == "m" {
                    let en = self.skin.english();
                    let mut message = self.skin.choose("已下达行军令", "March ordered").to_owned();
                    if let Some((id,army)) = self.selected_army.as_deref().and_then(|id| {
                        world.armies().get(id).filter(|a|world.player_commands_army(id)
                            && world.military_counter_public(a)).map(|a|(id,a))
                    }) {
                        let owner = world.organization_display_name(&army.government,en);
                        let serial = id.strip_prefix("army:levy_").and_then(|s|s.parse::<u64>().ok())
                            .map_or_else(String::new,|n|format!(" #{n}"));
                        let label = self.skin.choose("军团","Corps");
                        let troops = self.skin.choose("人","troops");
                        message.push_str(&format!(" · {owner} · {label}{serial} ({} {troops})",army.strength));
                        if let Some(goal)=army.destination {
                            let [lon,lat]=goal.center_lon_lat();
                            let km=goal.size_km;
                            message.push_str(&if en {
                                format!("\nTarget · {km} km cell centre · longitude {lon:.2}°, latitude {lat:.2}°")
                            } else {
                                format!("\n目标 · {km} 公里格心 · 经度 {lon:.2}°、纬度 {lat:.2}°")
                            });
                        }
                    }
                    message
                }
                    else if self.selected_army.is_none() { self.skin.choose("此格没有可指挥军团", "No army under your command in this cell").into() }
                    else { String::new() };
            }
            Err(error) => {
                let reason=error.to_string();
                self.feedback=match (key,reason.as_str(),self.skin.english()) {
                    ("j","当地军械库库存不足，暂缓扩编",false)=>format!("当地军械库轻武器库存不足，未能征募 {RECRUITS} 人。"),
                    ("j","当地军械库库存不足，暂缓扩编",true)=>format!("Insufficient local small arms to recruit {RECRUITS} people."),
                    ("j","no controlled recruiting settlement in selected cell",false)=>"所选格内没有可控制的征募点。".into(),
                    ("j","no controlled recruiting settlement in selected cell",true)=>"No controlled recruiting settlement in this cell.".into(),
                    ("m","land march crosses water; use an explicit naval transport order",false)=>"行军路线经过水域，请另行下达海运命令。".into(),
                    _=>reason,
                };
            }
        }
        self.dirty = true;
        true
    }

    fn saved_battle_feedback(&self) -> Option<String> {
        use wwo_map_lab::formal_clock::{ClockSnapshot, GameClock, MINUTES_PER_HOUR};

        if !self.military_map_visible() {
            return None;
        }
        let world = self.written_world()?;
        let record = world.land_battle_record()?;
        let (state, clock) = if record.battle.outcome.is_none() {
            (self.skin.choose("进行中", "In progress"), Some(world.clock()))
        } else {
            let ended = record.ended_minute.and_then(|minute| GameClock::restore(ClockSnapshot {
                total_minutes: minute,
                minute_remainder: minute % MINUTES_PER_HOUR,
                subminute_millis: record.ended_subminute_millis,
            }).ok());
            (self.skin.choose("已结束", "Ended"), ended)
        };
        let label = self.skin.choose("陆战记录", "Land battle");
        let mut text = format!("{label} · {state} · {}", self.military_cell_label(record.cell()));
        if let Some(clock) = clock {
            use std::fmt::Write;
            let date = clock.current_date();
            let _ = write!(text, " · {}-{:02}-{:02} {:02}:{:02}",
                date.year, date.month, date.day, date.hour, date.minute);
        }
        Some(text)
    }

    fn click_military_cell(&mut self, coordinates: [f64; 2], cursor: [f64; 2], has_polity: bool) -> bool {
        if !self.military_grid_active(){return false;}
        let coordinates = military_pointer_coordinates(coordinates);
        self.cursor = cursor;
        // A worker may own the world, but the current projection and QWG
        // are still available. Keep at most one confirmed ground position.
        let pending = self.military_requested_size() == 5 && self.written_world().is_none();
        let water = self.military_water_at(coordinates);
        let land = self.military_cell_from_surface(coordinates, water, pending).is_some();
        // A polity polygon can span a river. Leave open sea to select(None).
        let owned_water = has_polity && water == Some(true)
            && MilitaryCell::at_with_topology(coordinates, self.military_requested_size(), self.military_grid_topology()).is_some();
        if land || owned_water {
            self.pending_military_pick=(pending && land).then_some(coordinates);
            self.military_pick=(!pending && land).then_some(coordinates);
            self.published_cell=None;
            self.country_click=None;
            self.feedback.clear();
            self.dirty=true;
            return true;
        }
        if self.military_pick.take().is_some(){
            self.feedback.clear();
            self.dirty=true;
        }
        false
    }

    fn resolve_military_pick(&mut self) {
        let Some(point) = self.pending_military_pick else { return; };
        if !self.military_grid_active() {
            self.pending_military_pick = None;
            return;
        }
        let Some(world) = self.written_world() else { return; };
        // Resolve the original location once. Cursor motion must not redirect
        // the request. Ordinary zoom changes still use the saved coordinates.
        self.military_pick = world.military_site_grid(point, 5).map(|_| point);
        self.pending_military_pick = None;
        self.dirty = true;
    }

    #[cfg(windows)]
    fn enter_selected_battle(&mut self) {
        let Some(selection) = self.visible_military_selection() else { return; };
        let result = (|| -> io::Result<()> {
            let world = self.config.native.as_mut().and_then(native_start::NativeSession::active_world_mut)
                .ok_or_else(|| io::Error::other("正式世界尚未载入"))?;
            let record = world.land_battle_record()
                .filter(|record| record.battle.outcome.is_none() && record.occupies_cell(selection.cell))
                .ok_or_else(|| io::Error::other("所选军事网格没有进行中的战斗"))?;
            let battle_id = record.id;
            let region = record.region;
            let center = record.battle.selected_unit().or_else(|| record.battle.units.first())
                .map_or([2500.; 2], |unit| unit.position);
            let can_command = world.player_commands_land_battle();
            let terrain = world.active_land_battle_terrain()?
                .ok_or_else(|| io::Error::other("战斗已结束"))?;
            let renderer = self.renderer.as_mut().ok_or_else(|| io::Error::other("渲染器尚未就绪"))?;
            renderer.clear_battle();
            renderer.prepare_battle(&terrain, self.config.battlefield_data.as_deref().unwrap_or(&self.config.root))?;
            self.battle_view = Some(battle_view::View::new(&terrain, selection.cell, center, battle_id, can_command));
            self.battle_terrain = Some((region, terrain));
            self.battle_pointer_release = false;
            self.drag = None;
            self.focus = None;
            self.velocity = [0.; 2];
            self.country_click = None;
            self.hits.clear();
            self.feedback.clear();
            if let Some(native) = &mut self.config.native { native.reset_world_tick(); }
            Ok(())
        })();
        if let Err(error) = result { self.feedback = format!("无法进入战场：{error}"); }
        self.dirty = true;
    }

    fn leave_battle_view(&mut self) {
        self.battle_pointer_release |= self.battle_view.is_some();
        if let Some(view) = &mut self.battle_view { view.clear_controls(); }
        self.battle_view = None;
        self.battle_terrain = None;
        if let Some(renderer) = &mut self.renderer { renderer.clear_battle(); }
        self.drag = None;
        self.velocity = [0.; 2];
        self.country_click = None;
        self.thematic.invalidate();
        self.last_palette = None;
        self.hits.clear();
        self.dirty = true;
    }

    fn battle_command(&mut self, command: battle_view::Command) {
        use battle_view::Command;
        // Resolve tactical orders against the same battle after its minute
        // boundary. A closed/replaced view drops its own pending commands.
        if matches!(command, Command::End | Command::Next | Command::Order(_) | Command::View(_))
            && self.native_session_active() && self.written_world().is_none() {
            if let Some(view) = &mut self.battle_view { view.pending.push(command); }
            return;
        }
        match command {
            Command::Back => self.leave_battle_view(),
            Command::Pause | Command::SpeedUp | Command::SpeedDown => {
                if let Some(clock)=self.state.session.as_ref() {
                    let speed=match command {
                        Command::Pause => if clock.paused { clock.speed } else { 0 },
                        Command::SpeedUp => if clock.paused { 1 } else { (clock.speed * 2).min(4) },
                        _ => if clock.paused { 0 } else { clock.speed / 2 },
                    };
                    if speed==0 {if let Some(view)=&mut self.battle_view {view.clear_controls();}}
                    self.hud_action(HudCommand::Clock(speed));
                }
            }
            Command::End => {
                #[cfg(windows)]
                if let Some(native)=&mut self.config.native {
                    if let Some(world)=native.active_world_mut().filter(|world|
                        world.player_commands_land_battle() && world.land_battle_record().is_some_and(|record|
                            self.battle_view.as_ref().is_some_and(|view| view.battle_id == record.id))) {
                        world.finish_land_battle();
                        native.reset_world_tick();
                        self.thematic.invalidate();
                        self.last_palette=None;
                    }
                }
            }
            _ => {
                #[cfg(windows)]
                if let (Some(view), Some(terrain), Some(world)) = (
                    self.battle_view.as_mut(), self.battle_terrain.as_ref().map(|(_,terrain)|terrain.as_ref()),
                    self.config.native.as_mut().and_then(native_start::NativeSession::active_world_mut),
                ) {
                    if world.land_battle_record().is_some_and(|record| record.id == view.battle_id) {
                        view.set_commandable(world.player_commands_land_battle());
                        if let Some(battle) = world.land_battle_mut() { view.command(command, battle, terrain); }
                    }
                }
            }
        }
        self.dirty = true;
    }
    /// A district choropleth uses the existing fixed-ID political ink,
    /// without changing the user's selected root map or simulation mode.
    fn terrain_ink_mode(&self) -> Mode {
        if !self.in_lobby() && self.thematic.atlas.selected.is_some() {Mode::Political} else {self.mode}
    }
    fn needs_regional_political_tiles(&self) -> bool {
        // Startup transfers the catalogue to Renderer via natural.take().
        // A geographic view must not reload political textures after that.
        (self.natural.is_none() && !self.renderer.as_ref().is_some_and(Renderer::has_near_ground))
            || self.state.timeline.is_some()
            || self.in_lobby()
            || matches!(self.terrain_ink_mode(), Mode::Political | Mode::Economic)
            || (self.mode == Mode::Military && self.military_grid_active())
            || matches!(self.selected, Some(Object::Administration(_) | Object::Polity(_)))
            || self.country.is_some()
    }
    fn picking_only(&self) -> bool {
        // On geographic terrain the only regional draw is city_ink.
        // It reads city_data, never the owner or the cover texture.
        if self.terrain_ink_mode()==Mode::Geographic {
            return !self.needs_regional_political_tiles() && self.trial.road_layer==0
                && self.renderer.as_ref().is_some_and(|r|r.has_near_ground());
        }
        self.camera.mpp<crate::flag_territory::FLAG_END_MPP && self.camera.blend()==1. && self.terrain_ink_mode()==Mode::Political
            && self.map_detail_active() && self.state.timeline.is_none()
            && (self.camera.mpp<crate::flag_territory::FLAG_START_MPP
                || (self.connected_flag_view() && self.country.is_none() && self.opening_nav.map_area.is_none()
                    && !matches!(self.selected,Some(Object::Administration(_)))))
            && self.renderer.as_ref().is_some_and(|r|r.has_near_ground())
    }
    fn refresh_tiles(&mut self,now:Instant) {
        let show_streets=self.trial.road_layer==2;
        let needs_political=self.needs_regional_political_tiles();
        if self.tile_view.as_ref().is_none_or(|(camera,size,streets,political)|
            *camera!=self.camera || *size!=self.size || *streets!=show_streets || *political!=needs_political) {
            self.candidate=self.index.visible(&self.world,&self.camera,self.size,true);
            self.visible=self.index.visible(&self.world,&self.camera,self.size,false);
            let active=|id:&usize| {
                let tile=&self.world.tiles[*id];
                (show_streets || !tile.city_streets) && (needs_political || tile.city_ink_only || tile.city)
            };
            self.candidate.retain(active);
            self.visible.retain(active);
            // The 50 km political view can intersect dozens of city surveys.
            // Upload only pages that can actually contribute at this scale.
            if needs_political && self.camera.mpp>=300. {
                if self.camera.mpp<1450. {
                    self.visible.retain(|&id| self.index.scissor(id,&self.camera,self.size).is_some());
                }
                self.candidate.clone_from(&self.visible);
            }
            self.tile_view=Some((self.camera.clone(),self.size,show_streets,needs_political));
        }
        for id in &self.candidate {if let Some(p)=self.cached.get_mut(id){p.used=now;}}
        // A long jump cannot reuse the previous city's survey textures.
        self.cached.retain(|&id,p|if self.world.tiles[id].city {
            now.duration_since(p.used)<=Duration::from_millis(250)
        } else {now.duration_since(p.used)<=CACHE_TTL});
        if let Some((id, requested, page)) = self.renderer.as_mut()
            .and_then(|renderer| renderer.resolve_regional_upload(&self.candidate))
        {
            self.reader.inflight = None;
            if let Some(page) = page {
                self.cached.insert(id, Resident { page, ready: now, used: now });
                if self.trial.timing {
                    self.trial.loads.push((self.world.tiles[id].path.clone(), ms(requested)));
                    if self.trial.profile_frames { self.trial.load_frames.push(self.trial.frames.len()); }
                }
            }
        }
        let near=self.picking_only();
        if near {
            let renderer=self.renderer.as_ref().unwrap();
            // Non-historic city_ink returns zero at >=180 m/px. Bind
            // ahead of that fade and outside the natural-ground pass.
            let transparent=(230.0..359.0).contains(&self.camera.mpp)
                && self.mode==Mode::Political;
            self.cached.retain(|id,p| {
                if p.page.near_only() {
                    if !transparent && self.candidate.contains(id) {
                        renderer.bind_prefetched_city(&mut p.page);
                    }
                    return true;
                }
                if !self.candidate.contains(id) {return false;}
                let tile=&self.world.tiles[*id];
                if !tile.city_ink_only {
                    renderer.release_regional_politics(&mut p.page,tile.city);
                }
                true
            });
        } else { self.cached.retain(|_,p| !p.page.near_only()); }
        if self.reader.inflight.is_some(){return;}
        let city_first=self.renderer.as_ref().is_some_and(|r|r.terrain_max_level()>0);
        let unloaded=|id:&usize| !self.cached.contains_key(id)&&!self.failed.contains(id);
        let city=self.visible.iter().filter(|&&id|city_first&&self.world.tiles[id].city&&unloaded(&id)
            && self.index.scissor(id,&self.camera,self.size).is_some());
        let Some(i)=city.chain(self.visible.iter()).chain(self.candidate.iter()).copied()
            .find(|i|(!self.world.tiles[*i].city_ink_only||city_first)
                &&unloaded(i))else{return;};
        let tile=&self.world.tiles[i];
        let required=tile.data_size()-if self.reader.cover {0}else{tile.cover_size()};
        let mut occupied=self.cached.values().map(|p|p.page.bytes).sum::<usize>();
        if occupied+required>CACHE_BUDGET {
            // Never evict a requested neighbour to prefetch another one.
            // Otherwise an oversized working set never reaches idle.
            let protected=if self.visible.contains(&i) {&self.visible} else {&self.candidate};
            let mut evict:Vec<_>=self.cached.iter().filter(|(id,_)|!protected.contains(id))
                .map(|(id,p)|(*id,p.used,p.page.bytes)).collect();
            evict.sort_by_key(|row|row.1);
            for (id,_,n) in evict {
                self.cached.remove(&id);occupied-=n;
                if occupied+required<=CACHE_BUDGET{break;}
            }
        }
        if occupied+required<=CACHE_BUDGET{self.reader.request(i,tile);}
    }
    fn draw(&mut self)->io::Result<()> {
        self.draw_with_capture(None).map(|_| ())
    }

    fn draw_with_capture(&mut self, audit_png: Option<&Path>) -> io::Result<bool> {
        let now=Instant::now();
        let dt_water = now.saturating_duration_since(self.last_water_tick).as_secs_f64().min(0.1);
        self.last_water_tick = now;
        let sim_running = !self.in_lobby()
            && (self.state.session.as_ref().is_some_and(|s| !s.paused)
                || (self.state.session.is_none() && self.animate));
        if sim_running {
            let speed_mult = match self.state.session.as_ref().map_or(1, |s| s.speed) {
                0 => 0.0,
                1 => 1.00,
                2 => 1.45,
                3 => 1.82,
                4 => 2.15,
                _ => 2.45,
            };
            self.water_phase = (self.water_phase + dt_water * speed_mult) % 100_000.0;
        }
        if self.battle_view.is_some() {
            if let Some(catalogue)=&mut self.city_models {
                catalogue.idle_pages();
                catalogue.idle_plans();
            }
            return self.draw_battle(now).map(|_| false);
        }
        let mut terrain_updated=false;
        if let Some(start)=self.jump_started.take() {
            // Never hold an interactive gesture or wait forever on broken data.
            if self.drag.is_none() && self.trial.movement.is_none() && self.focus.is_none() && self.wheel_zoom.is_none()
                && now.duration_since(start)<Duration::from_secs(2) && self.config.audit_output.is_none() {
                let renderer=self.renderer.as_mut().unwrap();
                renderer.update_terrain(&self.camera,self.size,now)?;
                terrain_updated=true;
                if !renderer.jump_ready(&self.camera,self.size,now) {
                    self.jump_started=Some(start);
                    self.dirty=true;
                    return Ok(false);
                }
            }
        }
        crate::map_timing::timed("lod_tiles", || self.refresh_tiles(now));
        #[cfg(windows)]
        if (self.thematic.layer(self.mode).is_some() || self.thematic.atlas.selected.is_some()) && !self.in_lobby() {
            if let Some(world)=self.config.native.as_ref().and_then(native_start::NativeSession::active_world) {
                if self.thematic.update(world,&self.world,self.skin.english()) {self.last_palette=None;}
            }
        }
        self.thematic.prepare(&self.camera,self.size,self.mode);
        let date=self.state.date.to_string();
        let mut view=View::new(&self.camera,self.size);
        view.road_layer[0]=self.trial.road_layer;
        view.road_layer[1]=u32::from(self.in_lobby() && !self.selection_globe());
        view.set_plain_political_ground(self.mode==Mode::Political && !self.in_lobby()
            && self.camera.mpp<crate::flag_territory::FLAG_START_MPP
            && self.thematic.layer(self.mode).is_none() && self.thematic.atlas.selected.is_none()
            && self.thematic.atlas.sheet.is_none());
        let active=World::active_politics(&date);
        let fixed_administrative = self.fixed_administrative_view();
        view.administration[0] = u32::from(self.connected_flag_view());
        view.administration[3] = ((state::LEGACY_PALETTE_BYTES + self.world.fixed_admin_slots()*state::ADMIN_PALETTE_ROW_BYTES)/16) as u32;
        if !self.state.session.as_ref().is_some_and(|s| s.observer && s.paused) {
            self.trial.season_preview=None;
        }
        let season=self.trial.season_preview.unwrap_or(self.state.date);
        view.settings=[season.season_day(),self.terrain_ink_mode().index() as f32,u8::from(active) as f32,self.map_style_theme.shader_index()];
        view.set_water_phase(self.water_phase as f32);
        view.set_water_paused(!sim_running);
        view.set_month(season.month_phase());
        view.map_style[1]=self.renderer.as_ref().unwrap().terrain_max_level() as f32;
        let land_detail=self.map_detail_active() && (self.mode==Mode::Geographic || self.camera.mpp<450.);
        if self.config.audit_output.is_none() {
            view.close_sample=self.renderer.as_mut().unwrap().update_close_terrain(&self.camera,self.size,land_detail,now);
        }
        let coord=self.camera.geographic_at(self.cursor,self.size);
        let military_grid_km=self.military_grid_active().then(||self.military_grid_size());
        self.published_military_grid_topology = self.military_grid_topology();
        let mut caption_cell=None;
        let mut military_hover_km=None;
        let mut military_hover=None;
        if military_grid_km.is_some() {
            military_hover=coord.filter(|_|self.military_pointer_on_map()).map(military_pointer_coordinates)
                .and_then(|point|self.military_cell_at(point));
            let hover=military_hover.filter(|_|!Self::military_hover_covered(
                self.cursor,self.size,self.military_notice,&self.hits));
            self.published_cell=self.visible_military_selection();
            let selected=self.published_cell.map(|selection|selection.cell);
            military_hover_km=hover.filter(|cell|Some(*cell)!=selected).map(|cell|cell.size_km);
            // A selection stays fixed while the pointer moves to another cell.
            caption_cell=selected.or(hover).map(|cell|(cell,selected.is_none()));
        }
        view.map_style[0]=if self.in_lobby() {0.} else {self.player_polity().map_or(0.,|i|(i+1) as f32)};
        let lobby_selected = (self.in_lobby()
            && self.lobby_page == lobby::Page::Selection
            && self.opening_nav.stage == lobby::SelectionStage::Profile)
            .then_some(self.lobby_country);
        if let Some(i) = lobby_selected.or(match self.selected { Some(Object::Polity(i)) => Some(i), _ => None }) {
            view.selection[0] = (i + 1) as f32;
        }
        let selected_admin = if self.in_lobby() {
            self.opening_nav.map_area.filter(|_| self.lobby_page == lobby::Page::Selection)
        } else if self.mode == Mode::Political && self.camera.mpp < crate::flag_territory::FLAG_START_MPP {
            // political_opacity is zero below the 50 km tick. Preserve the
            // selected record and panel without disabling the near pass.
            None
        } else if self.mode == Mode::Political {
            self.country.and_then(|panel| match panel.view {
                ui::CountryView::Region { index, .. } => self.skin
                    .admin_record(&self.world, &self.world.polities[panel.polity], index)
                    .and_then(|record| record.boundary),
                _ => None,
            }).or(match self.selected {
                Some(Object::Administration(i)) => Some(i),
                _ => None,
            })
        } else if fixed_administrative {
            match self.selected { Some(Object::Administration(i)) => Some(i), _ => None }
        } else { None };
        if let Some((i, area)) = selected_admin.and_then(|i| self.world.admin.get(i).map(|area| (i, area))) {
            if let Some(id) = area.admin_id.filter(|_| fixed_administrative || !area.has_legacy_pixels()) {
                view.selection[2] = id.index() as f32;
                view.administration[2] = 1;
            } else if let Some(parent) = self.world.polities.iter().position(|polity| area.belongs_to(polity)) {
                view.selection[2] = (i + 1) as f32;
                view.administration[1] = (parent + 1) as u32;
            }
        }
        if let Some(model)=self.state.timeline.as_ref() {
            let mut count=0;
            for (i,s) in model.region_sites("paris") {
                let state=model.at(i).code();
                if state==0. {continue;}
                let [lon,lat]=s.center_lon_lat;
                view.edits[count]=Edit{area:[lon as f32,lat as f32,s.radius_m[0],s.radius_m[1]],state:[state,s.layout as f32,0.,0.]};
                count+=1;
            }
            view.selection[1]=count as f32;
        }
        let center=self.camera.coordinates();
        let (hover_owner, hover_index) = coord.filter(|_| active).map(|point| self.object_at(point)).unwrap_or_default();
        let hover_admin = hover_index.and_then(|index| self.world.admin.get(index));
        let admin = hover_admin.map_or_else(String::new, |area| self.administrative_label(area));
        let mut source=if self.renderer.as_ref().unwrap().packed_terrain() {
            self.skin.choose("SRTM15+ V2.5.5 · ESA · HydroRIVERS（现代参照）","SRTM15+ V2.5.5 · ESA · HydroRIVERS (modern reference)").to_owned()
        } else if view.map_style[1]>0. {self.skin.choose("SRTM15+ · ESA · HydroRIVERS（现代参照）","SRTM15+ · ESA · HydroRIVERS (modern reference)").to_owned()}else{self.visible.iter().rev().find(|&&id|self.cached.contains_key(&id)&&camera::inside(center,self.world.tiles[id].core))
            .map_or("World / R68 ETOPO relief",|&id|self.world.tiles[id].source.as_str()).to_owned()};
        if source=="Paris" {source.push_str(" / APUR, IGN, (c) OpenStreetMap contributors / modern");}
        if self.mode!=Mode::Geographic && !active {source.push_str(" / historical boundaries unavailable");}
        if let Some(model)=&self.state.timeline {source=format!("SIMULATION   {} / {}",model.sites[self.site].label,model.at(self.site).label());}
        let search=self.search_results();
        let flag_index = if self.in_lobby() {
            Some(self.lobby_country)
        } else if self.observing() {
            if let Some(panel) = &self.population_debug {
                panel.observer_polity
            } else {
                observer_flag_polity(None, self.country_click.as_ref(), self.selected)
            }
        } else {
            self.player_polity()
        };
        let flags=flag_index.map(|i|self.visuals.record(i)).filter(|v|v.active(&date)).map(|v|v.flag);
        let country=self.country.map(|panel|{
            let flag=self.visuals.record(panel.polity);
            (&self.world,panel,flag.active(&date).then_some(flag.flag))
        });
        self.perf.tiles=self.cached.len();self.perf.visible=self.visible.len();
        self.perf.mib=self.cached.values().map(|p|p.page.bytes).sum::<usize>() as f64 / 1048576.;
        self.perf.streaming=self.reader.inflight.is_some();
        #[cfg(windows)]
        let written_world = self.config.native.as_ref().and_then(native_start::NativeSession::active_world);
        #[cfg(not(windows))]
        let written_world = None;
        // During native world creation keep presenting the selection globe.
        // Input stays locked until the worker installs the world or reports an error.
        let flying = self.selection_globe() && self.opening_pending();
        let loading = self.loading() && !flying;
        let transport_world=written_world.filter(|_|!loading&&!self.in_lobby()&&!self.hud.menu.modal());
        let planning_transport = self.planning_transport();
        let economic = self.mode==Mode::Economic && self.thematic.atlas.selected.is_none() && !planning_transport;
        let show_routes = self.mode.route_overlay() || planning_transport;
        let routes = transport_world.filter(|_| show_routes);
        let on_map = !loading && !self.in_lobby() && !self.hud.menu.modal() && self.native_session_active();
        let military_supply=on_map && self.mode==Mode::Military && !planning_transport;
        #[cfg(windows)]
        let borrowed_supply=self.published_map.as_ref()
            .filter(|_|military_supply && self.published_scope_matches(false))
            .and_then(|map|self.config.native.as_ref()?.borrowed_supply(&self.state,map.supply_session?))
            .filter(|r|r.topology==self.published_military_grid_topology);
        #[cfg(not(windows))]
        let borrowed_supply=None;
        let camera_changed=!self.published_projection_matches(planning_transport);
        if !on_map || !self.published_scope_matches(planning_transport)
            || (camera_changed && borrowed_supply.is_none()
                && !self.published_map.as_ref().is_some_and(|map|map.cargo_date.is_some())) {
            self.published_map=None;
        } else if camera_changed {
            // Keep only the publication and the identity of an authorised
            // selection. No screen geometry or hit area survives the move.
            if let Some(map)=&mut self.published_map {
                map.camera=self.camera.clone();
                map.size=self.size;
                map.routes_projected=false;
                map.vehicle_models.clear();
                map.vehicles=Default::default();
                map.staff=None;
                map.cargo=false;
            }
        }
        if transport_world.is_some() && self.published_map.is_none() {
            self.published_map=Some(PublishedMap { camera:self.camera.clone(), size:self.size, mode:self.mode,
                vehicle_models:Vec::new(), vehicle_selection:None, cargo:false, cargo_date:None, routes_projected:false,
                #[cfg(windows)]
                supply_session:None,
                viewer:self.state.session.as_ref().map(|s| (s.player.clone(), s.observer)),
                planning:planning_transport, vehicles:Default::default(), staff:None });
        }
        let mut motion = self.traffic_motion;
        let stamp = written_world.map(|w|w.clock().snapshot()).or_else(|| {
            self.traffic_publication.filter(|stamp|on_map && self.state.session.as_ref()
                .is_some_and(|s|u64::try_from(stamp.total_minutes)==Ok(s.total_minutes)))
        });
        if let Some(stamp) = stamp {
            let minute = stamp.total_minutes as f64 + f64::from(stamp.subminute_millis) / 60_000.;
            let normal = on_map && !camera_changed && !self.config.background && !self.meeting_active()
                && self.hud.page==HudPage::Map && self.hud.menu==HudMenu::None && !self.hud.market_map
                && !self.hud.desk.modal.get() && self.window.as_ref().is_some_and(|w|w.has_focus())
                && self.state.session.as_ref().is_some_and(|s|s.speed==1);
            motion.sample_traffic(now, minute, !sim_running, normal, written_world.is_none(), ||
                stamp.subminute_millis==0 && !planning_transport && (economic || self.mode==Mode::Political)
                    && self.continuing_freight(stamp.total_minutes));
        } else if on_map {
            motion.advance_published(now, !sim_running);
        }
        #[cfg(windows)]
        let transport_route = self.config.native.as_ref().and_then(native_start::NativeSession::selected_transport_route);
        #[cfg(not(windows))]
        let transport_route = None;
        if let Some(world)=transport_world {
            if self.transport_scene.is_none() {
                let scene_span = wwo_map_lab::runtime_perf::span("scene.transport");
                let mut scene=transport_scene::TransportScene::new(world.transport())?;
                drop(scene_span);
                let renderer = self.renderer.as_mut().unwrap();
                if renderer.has_cold_scene() {
                    renderer.reuse_cold_rails(&mut scene);
                } else {
                    let _span = wwo_map_lab::runtime_perf::span("scene.cold_upload");
                    let districts=world.district_plant_counts();
                    renderer.startup_cold_upload(
                        world.transport(),&districts,&self.world.places,self.base.as_ref().unwrap(),
                        &self.world.tiles[0],self.landmarks.as_ref(),self.city_elevation.as_ref(),&mut scene)?;
                }
                self.transport_scene=Some(scene);
            }
        }
        let routes_start=crate::map_timing::timer();
        let ground_routes=self.renderer.as_ref().is_some_and(Renderer::has_cold_scene) && self.trial.road_layer==0;
        if let Some(world)=routes {
            let route_mode = if planning_transport { Mode::Political } else { self.mode };
            self.transport_scene.as_mut().unwrap().update_map(&self.camera,self.size,&date,route_mode,world,
                self.transport_selection.as_ref(), transport_route, planning_transport, ground_routes)?;
            if let Some(map)=&mut self.published_map {
                map.routes_projected=true;
                #[cfg(windows)]
                {map.supply_session=self.config.native.as_ref().filter(|_|military_supply).map(|n|n.revision);}
            }
        } else if military_supply {
            // Even an unchanged camera must drop ink from another revision.
            if let Some(map)=&mut self.published_map {
                map.routes_projected=match (borrowed_supply,self.transport_scene.as_mut()) {
                    (Some(revision),Some(scene)) =>
                        scene.reproject_supply(&self.camera,self.size,&date,revision,ground_routes)?,
                    _ => false,
                };
            }
        }
        // The performance HUD is available in ordinary play. Only an
        // observer session may request the global logistics projection.
        let scope_debug = self.observing();
        if self.logistics_ui.debug != scope_debug {
            self.logistics_ui.clear_scope();
            self.logistics_ui.debug = scope_debug;
            self.logistics = Default::default();
            self.last_palette = None;
        }
        let show_logistics = economic && !self.hud.market_map && on_map;
        let close_freight = on_map && self.mode==Mode::Political && !planning_transport
            && self.camera.mpp < crate::cold_scene::consignments::POLITICAL_MAX;
        let near_cargo = self.camera.mpp < crate::cold_scene::consignments::POLITICAL_MAX;
        let display_minute = (near_cargo || show_logistics).then_some(motion.minute);
        let cargo_water = if show_logistics && self.camera.mpp > crate::cold_scene::consignments::HANDOFF
            && self.camera.mpp < 60. { self.renderer.as_ref().and_then(Renderer::cargo_water) } else { None };
        if let Some(world) = transport_world.filter(|_|close_freight) {
            // Use the same actor projection as the economic map. Do not draw
            // network labels or change the economic map's commodity filter.
            self.logistics.update(world,scope_debug,None,self.state.administration_revision);
            if let Some(scene)=self.transport_scene.as_ref() {
                self.logistics.prepare_cargo_at(world,scene,&self.camera,self.size,display_minute,cargo_water)?;
            }
        }
        if let Some(world) = transport_world.filter(|_|show_logistics) {
            self.logistics_ui.sync_viewer(world);
            if self.logistics.update(world,scope_debug,self.logistics_ui.good.as_deref(),self.state.administration_revision) {
                self.logistics_ui.invalidate_detail();
                self.last_palette = None;
            }
            if let Some(scene) = self.transport_scene.as_ref() {
                self.logistics.prepare_cargo_at(world,scene,&self.camera,self.size,display_minute,cargo_water)?;
            }
        }
        let show_cargo = show_logistics || close_freight;
        if let Some(map) = &mut self.published_map {
            if transport_world.is_some() {
                let good = if show_logistics { self.logistics_ui.good.as_deref() } else { None };
                map.cargo = show_cargo && self.state.session.as_ref().is_some_and(|s|
                    self.logistics.published_for(s,good,self.state.administration_revision));
                map.cargo_date = map.cargo.then_some(self.state.date);
            } else {
                // The authorised rows are not clipped to the old viewport.
                // Project the current publication before preparing any ink.
                map.cargo = show_cargo && map.cargo_date == Some(self.state.date)
                    && self.state.session.as_ref().zip(self.transport_scene.as_ref()).is_some_and(|(s, scene)| {
                        let good = if show_logistics { self.logistics_ui.good.as_deref() } else { None };
                        self.logistics.reproject_published(s,good,self.state.administration_revision,
                            &self.camera,self.size,scene,display_minute,cargo_water)
                    });
                if show_cargo && !map.cargo {map.cargo_date=None;}
            }
        }
        let projection_ready=self.published_map.as_ref().is_some_and(|map|map.cargo);
        if show_logistics && !projection_ready {
            self.logistics.discard_projection();
            self.logistics_ui.discard_map_hover(true);
        }
        let show_logistics=show_logistics && projection_ready;
        let show_city_plan=!loading&&self.map_detail_active();
        let resident_map=self.renderer.as_ref().is_some_and(Renderer::has_cold_scene);
        // Release streamed pages before any resident coverage queries.
        if resident_map {
            if let Some(catalogue)=&mut self.city_models { catalogue.idle_pages(); }
        }
        let city_models=&self.city_models;
        let markers=if projection_ready {self.logistics.cargo_markers_mut()} else {&mut []};
        self.renderer.as_mut().unwrap().prepare_cold_instances(&self.camera,self.size,self.mode,show_city_plan && resident_map,
            written_world.filter(|_|show_city_plan && resident_map).map(|w| w.transport()),
            markers,self.water_phase,!sim_running,&mut motion,
            written_world.map(|w| (w,scope_debug)),
            |point|city_models.as_ref().is_some_and(|catalogue|catalogue.covers(point)));
        if show_logistics {
            if let (Some(scene),Some(session))=(self.transport_scene.as_ref(),self.state.session.as_ref()) {
                let preview=if transport_world.is_some() {self.logistics_ui.preview_edges.as_slice()}
                    else {self.logistics_ui.published_preview(session)};
                self.logistics.prepare(scene,&self.camera,self.size,&date,preview);
            }
            let hover = (self.drag.is_none() && self.resources_available() && !self.is_panel(self.cursor))
                .then(||self.logistics.pick(self.cursor)).flatten();
            if matches!(self.logistics_ui.selected.as_ref(),Some(transport_ui::ObjectId::Segment(id)) if !self.logistics.edge_visible(id)) {
                self.logistics_ui.selected=None;
            }
            if let Some(world)=transport_world {
                self.logistics_ui.set_hover(hover.clone(),world);
            } else if camera_changed || self.logistics_ui.hover!=hover {
                self.logistics_ui.discard_map_hover(false);
            }
            self.logistics.highlight(hover.as_ref().or(self.logistics_ui.selected.as_ref()));
        }
        if economic && !(show_logistics && self.logistics_ui.heat && self.logistics_ui.good.is_some()
            && self.logistics.snapshot().is_some()) {
            view.settings[2] = 0.;
        }
        // apply_prices replaces the fixed district palette with delivered
        // trades. The older administrative quote legend no longer describes it.
        let prices_visible = economic && fixed_administrative && view.settings[2] > 0.5;
        let (econ_label,econ_legend) = if prices_visible {
            self.logistics.price_legend(self.hud.english)
        } else if self.mode == Mode::Economic && view.settings[2] > 0.5 {
            self.state.legend(self.hud.english, fixed_administrative)
        } else { Default::default() };
        crate::map_timing::stage_end("transport_map",routes_start);
        let show_transport_detail=!economic && self.transport_detail_visible();
        if let (Some(world),Some(scene),Some(selected))=(transport_world,self.transport_scene.as_ref(),
            self.transport_selection.as_ref().filter(|_|show_transport_detail))
        {
            let minute=world.clock().snapshot().total_minutes;
            if self.transport_detail.as_ref().is_none_or(|(previous,detail)|*previous!=minute || !detail.is_current(world)) {
                let context=transport_ui::Context{skin:&self.skin,world,map:&self.world,mode:self.mode,date:&date,scene,debug:self.debug};
                self.transport_detail=transport_ui::Detail::build(&context,selected).map(|detail|(minute,detail));
            }
        }
        let military_feedback = self.military_selection_feedback();
        let feedback = military_feedback.as_deref().unwrap_or(self.feedback.as_str());
        let saved_battle_feedback = self.saved_battle_feedback();
        let mut shown_markers=std::mem::take(&mut self.shown_markers);
        let ui_start=crate::map_timing::timer();
        let mut windows=ui::floating::Stack::default();
        self.city_roofs.clear();
        let mut landmark_bounds=Vec::new();
        let local_names=self.labels && self.population_debug.is_none() && self.camera.mpp<165.;
        if show_city_plan && self.mode.landmarks() && (self.camera.mpp<=65. || local_names) {
            let roofs=local_names.then_some(&mut self.city_roofs);
            if let Some(r)=self.renderer.as_ref() {
                landmark_bounds=r.landmark_bounds(&self.camera,self.size,|point|
                    self.city_models.as_ref().is_some_and(|catalogue|catalogue.covers(point)),roofs);
            }
        }
        let site_bounds=if on_map && local_names && self.mode.landmarks() && self.camera.mpp<125.
            && show_city_plan && !planning_transport && !self.resources.open
            && self.thematic.layer(self.mode).is_none() && !self.hud.market_map
            && self.hud.page==formal_ui::Page::Map {
            let bounds=self.renderer.as_ref().map(|r|r.site_bounds(&self.camera,self.size,|point|
                self.city_models.as_ref().is_some_and(|catalogue|catalogue.covers(point))))
                .unwrap_or_default();
            // Keep the public model clear even after its caption fades out.
            self.city_roofs.extend(bounds.iter().map(|site|site.area));
            if self.camera.mpp<=65. {bounds} else {Vec::new()}
        } else { Vec::new() };
        let mut projected_sites=if let Some(landmarks)=self.landmarks.as_ref().filter(|_|show_city_plan && self.mode.landmarks()) {
            landmarks.visible_sites(&date,&self.camera,self.size,
                |point|self.city_models.as_ref().is_some_and(|catalogue|catalogue.covers(point)),
                |place,model,point| {
                    let admitted=self.renderer.as_ref().is_some_and(|r|r.isolated_opening_site(model,point));
                    if admitted && self.labels {
                        landmark_bounds.push(ui::LandmarkBounds::Independent(place,model.screen_bounds));
                    }
                    admitted
                })
        } else { Vec::new() };
        // An independent, pickable model can supply its own callout even
        // without a sprite. Its plate and model retain separate hit areas.
        if on_map && local_names && self.camera.mpp<=65. && !planning_transport
            && self.hud.page==formal_ui::Page::Map && !self.hud.market_map && !self.hud.desk.modal.get()
            && self.thematic.layer(self.mode).is_none() && self.thematic.atlas.selected.is_none() {
            for model in &projected_sites {
                let Some(i)=model.place else {continue;};
                if self.world.places[i].id!=landmarks::GIZA
                    || !self.renderer.as_ref().is_some_and(|r|r.has_model(model)) {continue;}
                if let Some(tips)=model.pyramid_tips(self.size) {
                    landmark_bounds.push(ui::LandmarkBounds::ModelCaption(i,model.screen_bounds,tips));
                }
                break;
            }
        }
        // A palace's catalogue footprint may cover unrelated streets.
        // Remove only the one replaced by this frame's resident projection.
        let palace_roofs=landmark_bounds.iter().filter_map(|&bounds| match bounds {
            ui::LandmarkBounds::Resident(_,area,Some(id),_) if crate::cold_scene::registered_palace(id)
                => Some((id,area)),
            _ => None,
        });
        for (id,_) in palace_roofs.clone() {
            projected_sites.retain(|model| !model.place.is_some_and(|i|self.world.places[i].id==id));
        }
        if local_names {
            if let Some(r)=self.renderer.as_ref() {
                // Other paired legacy models retain their pick but the resident
                // composite replaces their geometry in the draw list below.
                self.city_roofs.extend(projected_sites.iter().filter(|model|r.has_model(model)
                    && !(resident_map && model.place.is_some_and(|i|
                        crate::cold_scene::paired_city(&self.world.places[i].id).is_some())))
                    .map(|model|model.screen_bounds));
            }
        }
        #[cfg(windows)]
        let borrowed_sites = self.config.native.as_ref().and_then(native_start::NativeSession::borrowed_military_sites)
            .filter(|sites| sites.topology() == self.published_military_grid_topology);
        #[cfg(not(windows))]
        let borrowed_sites = None;
        let military_edges = (military_grid_km.is_some() && self.military_requested_size() == 5
            && self.military_edges.project(&self.camera, self.size, written_world, borrowed_sites))
            .then_some(&self.military_edges.mesh);
        let formal=formal_ui::Display{skin:&self.skin,hud:&self.hud,native_session:self.native_session_active(),session:self.state.session.as_ref(),date:season,country,
            camera:&self.camera,size:self.size,mode:self.mode,flags,cursor:self.cursor,source:&source,feedback,labels:self.labels,managed:self.config.managed,
            military_grid_km,saved_battle_feedback:saved_battle_feedback.as_deref(),
            written_world, modern_terrain:view.map_style[1]>0.,
            surveyed_terrain:view.close_sample[0]>0. && view.close_sample[2]>0.5,
            sea_relation_visible: on_map && show_routes && self.published_map.as_ref().is_some_and(|map|map.routes_projected)
                && self.transport_scene.as_ref()
                .is_some_and(transport_scene::TransportScene::sea_relation_visible),
            resource_root:&self.config.root,resource_warnings:&self.resource_warnings,
            city_sources:self.city_models.as_ref().map_or(&[],|catalogue|catalogue.sources.as_slice()),
            debug:self.debug.then_some(&self.perf),population_debug:self.population_debug.is_some(),search_open:self.search.is_some()};
        let seconds=self.started.elapsed().as_secs_f32();
        #[cfg(windows)]
        let restoration = self.opening_job.as_ref().and_then(|job| job.progress());
        #[cfg(not(windows))]
        let restoration: Option<u32> = None;
        let (mut meshes,mut hits,reference)=if let Some(stage) = &self.selection_warmup {
            (Vec::from(formal.loading_screen(self.menu_themes.aspect, seconds, stage.progress(&self.skin))), Vec::new(), None)
        }else if let Some(progress) = restoration {
            let label = match progress {
                0..=11 => self.skin.choose("读取存档与市场", "Restoring world and markets"),
                12..=28 => self.skin.choose("恢复交通与聚落", "Restoring transport and settlements"),
                29..=64 => self.skin.choose("铺设道路与街区", "Building roads and districts"),
                65..=78 => self.skin.choose("准备交通与森林", "Preparing traffic and forests"),
                _ => self.skin.choose("上传城市场景", "Uploading cities"),
            };
            (Vec::from(formal.loading_screen(self.menu_themes.aspect, seconds, (label, progress as f32 / 100.))), Vec::new(), None)
        }else if flying {
            (vec![(overlay::Mesh::default(), ui::Ink::Solid)], Vec::new(), None)
        }else if loading {
            (Vec::from(lobby::cloud_cover(self.size,1.,lobby::CLOUD_HOLD)),Vec::new(),None)
        }else if self.in_lobby(){
            let (layers, hits) = formal.lobby(&self.world,self.state.lobby.as_ref(),self.lobby_page,self.lobby_country,self.lobby_request,&self.country_directory,self.prologue.as_ref(),
                lobby::SelectionView { navigation: &self.opening_nav, camera: &self.camera, visuals: &self.visuals, world: &self.world },
                &self.menu_themes);
            (Vec::from(layers), hits, None)
        }else{ui::compose_frame(&self.world,&self.atlas,Ui{
            mode:self.mode,date:&date,camera:&self.camera,size:self.size,selected:self.selected,gameplay_visible:self.gameplay_visible(),admin:&admin,
            details:self.details,country:self.country,
            search:self.search.as_deref(),search_results:&search,econ_label:&econ_label,econ_legend:&econ_legend,
            resources:&self.resources,resource_controls:self.resources_available(),year:self.state.date.year,
            logistics:&self.logistics,logistics_ui:&self.logistics_ui,
            logistics_station_bounds:if show_logistics {self.logistics.station_bounds()} else {&[]},
            caption_cell,military_hover_km,military_edges,
            landmark_bounds:&landmark_bounds,
            city_roofs:&self.city_roofs,
            terminal_bounds:if show_routes && self.published_map.as_ref().is_some_and(|map|map.routes_projected) {
                self.transport_scene.as_ref().map_or(&[][..], |scene|scene.terminal_bounds.as_slice())
            } else {&[]},
            thematic:&self.thematic,
            labels:self.labels,formal,
            transport_detail:self.transport_detail.as_ref().filter(|_|show_transport_detail).map(|(_, detail)|detail),
        },&mut shown_markers,&mut windows,&site_bounds,|point| {
            // Only invoked for a sparse atlas view with no admitted district label.
            if !active || !self.fixed_administrative_view() {return None;}
            let index=self.object_at(point).1?;
            (self.renderer.as_ref()?.political_water_at(point)==Some(false)).then_some(index)
        })};
        // Label placement uses the same occupied areas before the final z-order is known.
        let base_hit_count=hits.len();
        hits.extend(windows.hits());
        crate::map_timing::stage_end("ui_inclusive",ui_start);
        if on_map && matches!(self.terrain_ink_mode(), Mode::Political | Mode::Economic)
            && self.hud.page == HudPage::Map && self.hud.menu == HudMenu::None && !self.hud.messages
            && self.population_debug.is_none() && !self.hud.market_map && !show_transport_detail
            && self.drag.is_none() && self.focus.is_none() && self.wheel_zoom.is_none()
            && !self.hud.floating.moving() && !self.is_panel(self.cursor)
            && self.cursor.into_iter().zip(self.size).all(|(n, limit)| n >= 0. && n < f64::from(limit))
        {
            if let Some(area) = hover_admin {
                let state = area.admin_id.and_then(|id| self.state.administration(id));
                let sheet = self.thematic.atlas.sheet.as_ref();
                self.district_hover.draw(&formal, &self.world, area, state, hover_owner, sheet,
                    scope_debug, reference, if show_logistics {self.logistics.station_bounds()} else {&[]}, &hits, &mut meshes);
            }
        }
        self.shown_markers=shown_markers;
        if !loading && self.map_detail_active() && self.mode!=Mode::Military {
            crate::overlay::canal_reaches(&self.camera,self.size,self.state.date,&mut meshes[0].0);
        }
        // Resolve control changes before tracing lines for the same frame.
        // Political slots use the opening roster. A new date alone cannot
        // change their colours while the roster is active and no dated series is loaded.
        let refresh_palette = self.last_palette.is_none_or(|(day, revision)| {
            revision != self.state.administration_revision || (day != self.state.date &&
                (self.state.economy.is_some() || World::active_politics(&day.to_string()) != active))
        });
        self.last_palette = Some((self.state.date, self.state.administration_revision));
        let palette = refresh_palette.then(|| {
            let mut palette=self.state.palette(&self.world,&date,&self.visuals,&self.employment,&mut self.flag_frames);
            if fixed_administrative {
                if economic {self.logistics.apply_prices(&self.state,&mut palette);}
                else {self.thematic.apply_palette(self.mode,&mut palette);}
            }
            palette
        });
        if !loading && active && self.connected_flag_view() && self.mode==Mode::Political {
            // Keep loading priority distance-based, but use a stable painter's
            // order for the shared vector and integer layers during a drag.
            let mut ids:Vec<_>=self.visible.iter().copied().filter(|id| self.cached.contains_key(id)
                && self.world.tiles[*id].weight(self.camera.mpp)>0.5).collect();
            ids.sort_unstable_by_key(|&i|(self.world.tiles[i].level,i));
            let pages=ids.into_iter();
            crate::map_timing::timed("local_borders",||self.flag_frames.local_borders(&self.camera,self.size,pages,&mut meshes[0].0));
        } else {
            self.flag_frames.cancel_border_refresh();
        }
        if !loading && self.in_lobby() && self.lobby_page == lobby::Page::Selection {
            if let Some(area) = self.opening_nav.map_area.and_then(|i| self.world.admin.get(i)) {
                let projection = self.camera.point_projection(self.size);
                let max_chord = f64::from(self.size[0].max(self.size[1])) * 0.45;
                for ring in &area.outlines {
                    let mut previous = ring.last().copied().and_then(|pt| projection.project(crate::camera::frame(pt)[2]));
                    for &pt in ring {
                        let current = projection.project(crate::camera::frame(pt)[2]);
                        if let (Some(a), Some(b)) = (previous, current) {
                            if (b[0] - a[0]).hypot(b[1] - a[1]) <= max_chord {
                                meshes[0].0.line(a.map(|v| v as f32), b.map(|v| v as f32), 2.0, [248, 196, 86, 225]);
                            }
                        }
                        previous = current;
                    }
                }
            }
        }
        let mut journal = Vec::new();
        if let Some(world)=transport_world.filter(|_| self.staff_visible()) {
            let staff=crate::staff_map::View{world,places:&self.world.places,date:&date,camera:&self.camera,size:self.size,skin:&self.skin,
                selected_army:self.selected_army.as_deref().filter(|_|self.state.session.as_ref().is_some_and(|s|!s.observer)),
                phase:self.water_phase as f32};
            let mut under=overlay::Mesh::default();
            self.staff_map.draw(staff,&hits,&mut under,&mut journal,|id|{
                let i=self.world.polities.iter().position(|p|p.id==id)?;
                let record=self.visuals.record(i);
                record.active(&date).then_some(record.flag)
            },|ll| self.renderer.as_ref()?.political_water_at(ll));
            meshes[0].0.append(&under);
            if let Some(map)=&mut self.published_map {
                map.staff=Some((under,Vec::new()));
            }
        } else if self.staff_visible() && self.published_map.as_ref().is_some_and(|map|map.staff.is_some()) {
            if let Some((under,layers))=self.published_map.as_mut().and_then(|map|map.staff.as_mut()) {
                meshes[0].0.append(under);
                journal=std::mem::take(layers);
            }
        } else if self.staff_visible() && on_map {
            // A new camera invalidates map picks but not the selected unit's screen-space report.
            self.staff_map.detach_projection();
        } else {
            self.staff_map.hide();
            if let Some(map)=&mut self.published_map { map.staff=None; }
        }
        let staff_layers=journal.len();
        // Hover belongs to this presentation, never to a cached simulation frame.
        if let Some(world)=transport_world.filter(|_|self.staff_visible() && self.drag.is_none()
            && !self.is_panel(self.cursor)) {
            self.staff_map.draw_meters(world,&self.skin,self.size,self.cursor,&hits,&mut journal);
        }
        hits.truncate(base_hit_count);
        let show_windows=!loading && !self.in_lobby() && !self.hud.menu.modal();
        if show_windows {
            let mut panel=Vec::new();
            self.staff_map.append_panel(&mut panel,&self.hud,self.size,&mut hits);
            if !panel.is_empty() { windows.capture(panel,&mut hits); }
            if self.hud.messages || self.hud.menu!=HudMenu::None {
                formal.floating_menu(&mut windows,&mut hits);
            }
        }
        if !loading && !self.in_lobby() && self.gameplay_visible() {
            let drawer = self.hud.desk.drawer;
            use formal_ui::gameplay::Drawer;
            let same = self.published_desk.as_ref().is_some_and(|(page, size, _, published)| {
                *page == drawer && *size == self.size && (drawer == Drawer::Closed ||
                    published.iter().any(|hit|matches!(hit.action,Action::Floating(_))
                        && hit.area==self.hud.drawer_bounds(self.size)))
            });
            if written_world.is_none() && (same || self.hud.desk.modal.get()) {
                if let Some((_, _, layers, published)) = &mut self.published_desk {
                    // An event can still be dragged while the simulation owns the world.
                    if self.hud.desk.modal.get() {
                        let kind=ui::floating::Kind::Event;
                        if let Some(old)=published.iter().find(|h|matches!(h.action,Action::Floating(ui::floating::Kind::Event))).map(|h|h.area) {
                            let area=self.hud.floating.bounds(kind,self.size,old);
                            let delta=[area[0]-old[0],area[1]-old[1]];
                            for (mesh,_) in layers {ui::floating::shift(&mut mesh.vertices,delta);}
                            for hit in published.iter_mut() {hit.area[0]+=delta[0]; hit.area[1]+=delta[1];}
                        }
                    }
                }
            } else if written_world.is_none() && drawer == Drawer::Closed {
                self.published_desk = None;
            } else {
                let mut desk_hits=Vec::new();
                let (mut surface,mut text)=(crate::overlay::Mesh::default(),crate::overlay::Mesh::default());
                if let Some(world) = written_world {
                    formal.gameplay(&self.world,world,&self.thematic,&mut surface,&mut text,&mut desk_hits);
                } else {
                    formal.pending_drawer(&self.world, &mut surface, &mut text, &mut desk_hits);
                }
                self.published_desk = Some((drawer, self.size,
                    vec![(surface,ui::Ink::Solid),(text,ui::Ink::HudText)], desk_hits));
            }
        } else {
            self.published_desk = None;
        }
        let mut military_notice=None;
        if show_windows {
            if let Some((_, _, layers, published)) = &self.published_desk {
                hits.extend_from_slice(published);
                let copied=layers.iter().map(|(mesh, ink)| (overlay::Mesh {
                    vertices: mesh.vertices.clone(), indices: mesh.indices.clone()
                }, *ink)).collect();
                windows.capture(copied,&mut hits);
            }
            if let Some(panel)=&self.population_debug {
                let frame=pop_debug_ui::placement(&self.hud,self.size);
                if frame.rect[2]>=240. && frame.rect[3]>=150. {
                    let _draw = wwo_map_lab::runtime_perf::span(if panel.page == pop_debug_ui::Page::Market {
                        "ui_f6_draw"
                    } else { "ui_f7_draw" });
                    let (mut surface,mut text)=(overlay::Mesh::default(),overlay::Mesh::default());
                    panel.draw_placed(self.size,&self.skin,&self.hud,&mut surface,&mut text,written_world);
                    hits.push(Hit{area:frame.rect,action:Action::Floating(ui::floating::Kind::Dashboard)});
                    windows.capture(vec![(surface,ui::Ink::Solid),(text,ui::Ink::HudText)],&mut hits);
                }
            }
            military_notice=formal.military_notice(&windows,&mut journal);
            windows.publish(&mut self.hud.floating,&mut journal,&mut hits);
        }
        if let Some((_,status))=&self.screenshot_status {
            let [w,h]=self.size.map(|n|n as f32);let width=(w-48.).min(940.);let x=(w-width)*0.5;
            let y=if loading||self.in_lobby(){h-98.}else{h-159.};
            if let Some(text_index) = meshes.iter().rposition(|(_, ink)| matches!(ink, ui::Ink::HudText)) {
                let (background_layers, text_layers) = meshes.split_at_mut(text_index);
                if let Some((background, _)) = background_layers.iter_mut().rev()
                    .find(|(_, ink)| matches!(ink, ui::Ink::Solid))
                {
                    crate::skin1900::panel(background,[x,y,width,28.]);
                }
                self.skin.text(&mut text_layers[0].0, status, 0, [x + 9., y + 4.], width - 18., crate::skin1900::palette().ivory);
            }
        }
        let mut fade=None;
        let cloud = if loading { None } else if let Some(start) = self.opening_nav.cloud {
            let time = start.elapsed().as_secs_f32();
            let opacity = lobby::ease_cloud(time / 0.74) *
                (1. - lobby::ease_cloud((time - 1.55) / (lobby::CLOUD_OPEN_TIME - 1.55)));
            Some((opacity, time / lobby::CLOUD_OPEN_TIME))
        } else if let Some(start) = self.opening_nav.departure_cloud {
            let time = start.elapsed().as_secs_f32();
            Some((lobby::ease_cloud(time / 0.70), (time / lobby::CLOUD_DEPART_TIME).min(1.) * lobby::CLOUD_HOLD))
        } else if flying && !self.hud.reduce_opening_motion {
            Some((1., lobby::CLOUD_HOLD))
        } else if let Some(start) = self.opening_nav.arrival_cloud {
            let t = start.elapsed().as_secs_f32() / lobby::CLOUD_ARRIVE_TIME;
            (t < 1.).then(|| (1. - lobby::ease_cloud(t), lobby::CLOUD_HOLD + (1. - lobby::CLOUD_HOLD) * t))
        } else { None };
        if let Some((opacity, travel)) = cloud {
            fade = Some(lobby::cloud_cover(self.size, opacity, travel));
        }
        let needs_overlay=matches!(self.mode,Mode::Political|Mode::Economic)
            ||military_grid_km.is_some();
        let pages:Vec<_>=self.visible.iter().filter_map(|&id| {
            let tile=&self.world.tiles[id];
            if !tile.ids && !tile.city_ink_only && self.mode != Mode::Geographic { return None; }
            if tile.city_ink_only && view.map_style[1]<=0. { return None; }
            if view.map_style[1]>0.&&!needs_overlay&&!tile.city&&view.selection[1]<0.5&&view.selection[2]<0.5{return None;}
            let p=self.cached.get(&id)?;
            if p.page.picking_only { return None; }
            let progress=(now.duration_since(p.ready).as_secs_f32()/0.16).clamp(0.,1.);
            let opacity=progress*progress*(3.-2.*progress)*tile.weight(self.camera.mpp);
            let scissor=self.index.scissor(id,&self.camera,self.size)?;
            (opacity>0.).then_some((&p.page,tile,scissor,opacity))
        }).collect();
        let geographic_detail=self.mode==Mode::Geographic || (self.map_detail_active() && self.camera.mpp<360.);
        if let Some(catalogue)=&mut self.city_models {
            catalogue.begin_view_query();
            if !show_city_plan { catalogue.idle_plans(); }
            if !resident_map && (!show_city_plan || !geographic_detail || self.landmarks.is_none()) { catalogue.idle_pages(); }
        }
        let mut models=if !show_city_plan {Vec::new()} else if let Some(landmarks)=&self.landmarks {
            let mut models=projected_sites;
            if let Some(catalogue)=self.city_models.as_mut().filter(|_|geographic_detail && !resident_map) {
                let mut pages_first=catalogue.visible(&self.camera,self.size,landmarks,&self.events,|[lon,lat]| {
                    pages.iter().filter(|(_,tile,_,_)| {
                        let [west,south,east,north]=tile.core;
                        tile.city_ink_only && !tile.city_area && !tile.city_streets
                            && lon>=west && lon<east && lat>=south && lat<north
                    }).map(|(_,_,_,alpha)|*alpha).next().unwrap_or(0.)
                });
                pages_first.append(&mut models);
                models=pages_first;
            }
            if geographic_detail {
                landmarks.extend_cities(&mut models,&date,&self.camera,self.size,
                    |point|self.city_models.as_ref().is_some_and(|catalogue|catalogue.covers(point)));
            }
            models
        } else {
            Vec::new()
        };
        let scene = self.prologue.as_ref().zip(self.opening_choice())
            .filter(|_| self.lobby_page == lobby::Page::Prologue)
            .map(|(draft, opening)| prologue_ui::scene_index(opening, &draft.place));
        let in_lobby = self.in_lobby();
        let selection_globe = self.selection_globe();
        let sky_active = on_map && sim_running && !self.config.background && !self.meeting_active()
            && self.hud.page==HudPage::Map && self.hud.menu==HudMenu::None && !self.hud.market_map
            && !self.hud.desk.modal.get() && self.window.as_ref().is_some_and(|w|w.has_focus());
        let renderer=self.renderer.as_mut().unwrap();
        if let Some(index) = scene { renderer.show_prologue_scene(index)?; }
        let model_alpha=if self.mode==Mode::Political {
            (1.-camera::smooth(205.,250.,self.camera.mpp)) as f32
        } else {1.};
        if model_alpha==0. {models.clear();}
        let model_hits=!in_lobby && !self.hud.menu.modal()
            && !(self.hud.desk.modal.get() && self.published_desk.is_some());
        self.hits=models.iter().filter(|_|model_hits).filter_map(|model| {
            let place=model.place?;
            renderer.has_model(model).then_some(Hit {
                area:model.screen_bounds,action:Action::Select(Object::Place(place)),
            })
        }).chain(hits).collect();
        // The completed layout can move a plaque under a stationary pointer.
        // Submit only the current frame's hover. Refresh the legend on a
        // coverage transition without composing the map a second time.
        let mut refresh_grid_legend=false;
        if let Some(size)=military_grid_km {
            let selected=self.published_cell.map(|selection|selection.cell);
            let hover=military_hover.filter(|_|!Self::military_hover_covered(
                self.cursor,self.size,military_notice,&self.hits));
            refresh_grid_legend=hover.filter(|cell|Some(*cell)!=selected).map(|cell|cell.size_km)!=military_hover_km;
            match self.published_military_grid_topology {
                GridTopology::Legacy => view.set_military_grid(size,selected,hover,None),
                GridTopology::EdgeV2 => view.set_military_grid_edge_v2(size,selected,hover),
            }
        }
        // Preserve selection of the historical sites, but draw their new
        // resident composites at every scale where the opening layer is active.
        if resident_map {
            models.retain(|model| !model.place.is_some_and(|i|
                crate::cold_scene::paired_city(&self.world.places[i].id).is_some()));
        }
        let cargo = self.published_map.as_ref().filter(|map| map.cargo).map(|_| &self.logistics);
        let civilian_routes = routes.filter(|_| self.mode!=Mode::Military || planning_transport);
        if let (Some(scene),Some(map))=(self.transport_scene.as_mut(),self.published_map.as_mut()) {
            if let Some(world) = civilian_routes.filter(|_| self.debug && !show_transport_detail
                && self.hud.page==HudPage::Map && self.hud.menu==HudMenu::None
                && !self.hud.market_map && self.country.is_none() && self.search.is_none()) {
                scene.caption(&self.skin,self.cursor,self.size,world,&mut meshes);
            }
            let resident_freight=close_freight && show_city_plan && resident_map;
            if civilian_routes.is_some() || resident_freight {
                map.vehicle_models.clear();
                map.vehicle_selection.clone_from(&self.transport_selection);
                map.vehicles=if civilian_routes.is_some() {
                    scene.draw_vehicles(&self.camera,self.size,&date,civilian_routes,!resident_freight,cargo,
                        &mut map.vehicle_models,|model|renderer.has_model(model))
                } else {
                    scene.clear_vehicle_hits();
                    Default::default()
                };
                if let Some(layer)=cargo.filter(|_|resident_freight) {
                    transport_scene::TransportScene::freight_corners(layer.cargo_markers(),self.transport_selection.as_ref(),self.size,
                        &mut map.vehicles);
                }
            }
        }
        if let Some(map) = self.published_map.as_ref().filter(|map|
            show_routes && map.vehicle_selection == self.transport_selection) {
            // Vehicle models have no city page. Retain the unmodified LOD
            // range here so the host fade is applied exactly once per draw.
            models.extend(map.vehicle_models.iter().map(|m| landmarks::VisibleModel { city_page:None, ..*m }));
        }
        let moving=self.drag.is_some() || self.focus.is_some() || self.wheel_zoom.is_some() || self.trial.movement.is_some()
            || self.velocity[0].hypot(self.velocity[1])>9. || self.last_camera_input.is_some_and(|t|now.saturating_duration_since(t)<Duration::from_millis(180));
        let steady_glyphs = sky_active && !camera_changed && !moving;
        let mut glyph_interval = None;
        if let Some(layer) = cargo.filter(|_| show_logistics && self.camera.mpp > crate::cold_scene::consignments::HANDOFF) {
            if near_cargo {
                motion.visible |= layer.cargo_markers().iter().any(|m| m.model_heading.is_some());
            } else if let Some(session) = self.state.session.as_ref() {
                // Only the budgeted representatives on this projection
                // drive redraw. Invisible or subpixel steps sync on publish.
                let rate = layer.cargo_markers().iter().map(|m| m.pixels_per_minute).fold(0., f64::max);
                glyph_interval = motion.glyph_interval(rate, session.speed, steady_glyphs && self.glyph_pacing.reduced);
                motion.visible |= glyph_interval.is_some();
            }
        }
        let transport=if economic {
            cargo.map(|layer|layer.overlay())
        } else {self.published_map.as_ref().zip(self.transport_scene.as_ref())
            .filter(|_| show_routes)
            .map(|(map,scene)|render::TransportOverlay{network:if map.routes_projected {scene.map_overlay()} else {None},economy:None,
                // Political and travel views still build live vehicles on every draw.
                vehicles:(map.vehicle_selection == self.transport_selection && !map.vehicles.indices.is_empty())
                    .then(||(transport_scene::next_revision(),&map.vehicles)),
                logistics:false})};
        if model_alpha<1. {
            for model in &mut models {model.lod_range[1]=model.lod_range[1].min(model_alpha);}
            models.retain(|m|m.lod_range[0]<m.lod_range[1]);
        }
        if !terrain_updated && self.config.audit_output.is_none() {
            renderer.update_terrain(&self.camera,self.size,now)?;
        }
        view.map_style[2]=renderer.terrain_view_level() as f32;
        view.natural_lod=renderer.terrain_viewport_mix();
        view.set_terrain_exact(renderer.terrain_exact());
        // The session minute is the last publication even while the worker
        // owns the world. Keep the sky independent of vehicle visibility.
        let mut sky=self.sky_motion;
        let published=self.state.session.as_ref().map_or(720,|s|s.total_minutes);
        let visible_sky=sky_active && renderer.draws_atmosphere(&view,&self.camera);
        sky.sample(now,published as f64,!visible_sky);
        sky.visible=visible_sky;
        // Midnight is published with the new date, while the tail of this
        // step still belongs to the previous month or even the previous year.
        let sky_date=if sky.minute < (published/1440*1440) as f64 {season.offset(-1)} else {season};
        view.set_solar_time(sky.minute,sky_date);
        let landscape_enabled=!loading&&(!self.config.managed||self.state.session.is_some()||selection_globe);
        if self.config.audit_output.is_none() {
            renderer.prepare_rivers(&self.camera,self.size,landscape_enabled&&!renderer.terrain_exact());
        }
        let changed_frames = crate::map_timing::timed("flag_frames_refresh", || self.flag_frames.refresh());
        if palette.is_some() || changed_frames {
            let prefix = view.administration[3] as usize * 16;
            let mut bytes = palette.unwrap_or_else(|| renderer.political_colors(prefix));
            bytes.extend_from_slice(bytemuck::cast_slice(&self.flag_frames.rows));
            renderer.set_politics(bytes,&self.visuals.uniforms(&date));
        }
        let player_capture=self.screenshot.is_some();
        let capture=audit_png.or_else(|| self.screenshot.as_deref())
            .or_else(|| self.trial.captures.front().map(|request| request.png.as_path()));
        let mut redraw=false;
        let timing_frame=self.trial.timing_frame(capture.is_some());
        let city_plan=self.city_models.as_mut().filter(|_|show_city_plan).and_then(|catalogue|
            catalogue.plan_mesh(&self.camera,self.size,self.mode,geographic_detail,view.road_layer[0]<2,written_world,&self.events));
        // Plan for the queued destination without moving the actual camera.
        // A live observer screenshot must show the same fallback as the player.
        // Ordinary screenshots and audits still require the complete directory.
        let live=audit_png.is_none() && !player_capture && self.trial.captures.front().is_some_and(|r|r.live);
        let settled_capture=capture.is_some() && !live;
        let ink_target = if !settled_capture && !changed_frames && self.mode==Mode::Political {
            self.wheel_zoom.as_ref().map(|z|z.destination(&self.camera,self.size)).or_else(||{
                let focus=self.focus.as_ref()?;
                let mut target=self.camera.clone();
                target.focus_toward(focus.target,1.,focus.mpp);
                Some(target)
            })
        } else { None };
        if ink_target.is_some() { view.road_layer[2]=renderer.previous_ink_scale().to_bits(); }
        crate::map_timing::timed("political_overview", || renderer.update_overview(
            self.base.as_mut().unwrap(),&view,&self.camera,self.size,&self.index,&self.flag_frames,ink_target.as_ref()));
        // Interactive frames may reuse ink from the same flag. Only readbacks
        // need to wait for the complete current directory.
        if !loading && self.config.audit_output.is_none() &&
            (renderer.awaiting_flag_ink() || (settled_capture && self.flag_frames.borders_pending())) {
            if settled_capture {
                crate::map_timing::stage_end("deferred_for_flags",self.trial.timing_frame(false).map(|_|now));
                self.dirty=true;
                return Ok(false);
            }
            view.road_layer[2] = renderer.previous_ink_scale().to_bits();
        }
        let render_time = wwo_map_lab::runtime_perf::span("wgpu_render");
        let rendered = renderer.render(&view,self.base.as_ref().unwrap(),&pages,&meshes,&journal,fade.as_ref(),seconds,!loading,capture,&models,city_plan,transport,
            (&self.camera,landscape_enabled&&geographic_detail&&!self.trial.hide_landscape_models,moving,now),None,timing_frame);
        drop(render_time);
        let rendered=rendered?;
        if let Some((_,layers))=self.published_map.as_mut().and_then(|map|map.staff.as_mut()) {
            journal.truncate(staff_layers);
            *layers=journal;
        }
        if let Some(result) = rendered {
            self.military_notice=military_notice;
            redraw |= refresh_grid_legend;
            #[cfg(windows)]
            if !loading && self.config.native.is_some() {
                crate::desktop_start::notify_program_update("ready");
            }
            let presented=Instant::now();
            self.staff_map.presented(renderer.surface_presented_at().unwrap_or(presented));
            // Require the exact projected roof hit admitted by place_symbols.
            // A search entry, nearby monument or caption cannot grant a pick.
            self.presented_palaces.clear();
            for (id,area) in palace_roofs {
                if let Some(i)=self.hits.iter().find_map(|hit| match hit.action {
                    Action::Select(Object::Place(i)) if hit.area==area && self.world.places[i].id==id => Some(i),
                    _ => None,
                }) {
                    self.presented_palaces.push(i);
                }
            }
            self.traffic_motion = motion;
            self.glyph_interval = glyph_interval;
            if !steady_glyphs || glyph_interval.is_none() {
                self.glyph_pacing = GlyphPacing::default();
            } else if std::mem::take(&mut self.glyph_pacing.requested) && !self.dirty {
                if let Some(idle) = renderer.queue_idle_at_acquire() { self.glyph_pacing.observe(idle); }
            }
            self.sky_motion = sky;
            self.sky_interval = view.sky_interval();
            self.last_present=presented;
            self.trial.presented+=1;
            if self.trial.first.is_none(){self.trial.first=Some(ms(self.started));}
            if audit_png.is_some() {
                return result.map(|_| true);
            } else if player_capture {
                let path=self.screenshot.take().unwrap();
                let status=match result {Ok(())=>format!("F12  Saved: {}",path.display()),Err(e)=>format!("F12  Screenshot failed: {e}")};
                if let Some(window)=&self.window{window.set_title(&format!("{} | {status}",crate::build_identity::window_title()));}
                self.screenshot_status=Some((presented,status));redraw=true;
            }
            else if let Some(request)=self.trial.captures.pop_front() {
                let (id,extra)=request.response(result,||{
                    let samples=renderer.terrain_frame_samples(&self.camera,self.size);
                    let city_pages=pages.iter().filter(|(_,tile,_,_)|tile.city).map(|(_,tile,_,alpha)|
                        serde_json::json!({"path":tile.path,"core":tile.core,"opacity":alpha})).collect::<Vec<_>>();
                    serde_json::json!({"terrain_samples":samples,"city_pages":city_pages})
                });
                let _=self.write_observation(&id,extra);
            }
            else if self.trial.timing {
                let city_query = self.city_models.as_mut().map(crate::city_models::Catalogue::view_query);
                self.trial.record_frame(now,presented,&self.camera,renderer,false,city_query);
                self.trial.record_city_memory(presented,&self.camera,self.city_models.as_ref(),renderer);
            }
            self.trial.drag_frame=false;
            if self.debug {
                self.perf.cpu_ms=ms(now);
                self.perf_frames+=1;
                let dt=presented.duration_since(self.perf_at).as_secs_f64();
                if dt>=1.{self.perf.rate=f64::from(self.perf_frames)/dt;self.perf_frames=0;self.perf_at=presented;}
            }
            if self.selection_warmup.is_some() {
                if let Err(error) = self.advance_selection_warmup(&view) {
                    self.selection_warmup = None;
                    self.lobby_page = lobby::Page::Home;
                    self.feedback = format!("{} · {error}", self.skin.choose("选国地图准备失败", "Cannot prepare the globe"));
                }
                redraw = true;
            }
        }
        self.dirty=redraw || self.selection_warmup.is_some() || self.screenshot.is_some() || !self.trial.captures.is_empty();
        Ok(false)
    }

    fn draw_battle(&mut self, now: Instant) -> io::Result<()> {
        if self.trial.captures.front().is_some_and(|request|request.terrain_samples) {
            let request=self.trial.captures.pop_front().unwrap();
            let _=self.write_observation(&request.id,serde_json::json!({"error":"Terrain sample capture requires the map view"}));
            return Ok(());
        }
        #[cfg(windows)]
        let world = self.config.native.as_ref().and_then(native_start::NativeSession::active_world);
        #[cfg(not(windows))]
        let world: Option<&wwo_map_lab::formal_bootstrap::InitialWorld> = None;
        #[cfg(windows)]
        let published = self.config.native.as_ref().and_then(|native| native.published_battle.as_ref());
        #[cfg(not(windows))]
        let published: Option<&battle_view::PublishedBattle> = None;
        let fixture = world.and_then(|world| {
            let record = world.land_battle_record()?;
            Some((record.id, &record.battle, battle_view::Roster::read(world, record, self.state.session.as_ref())))
        }).or_else(|| published.map(|frame| (frame.id, &frame.battle, frame.roster())));
        let (Some(view), Some(terrain), Some((id, battle, roster))) = (
            self.battle_view.as_ref(), self.battle_terrain.as_ref().map(|(_,terrain)|terrain.as_ref()), fixture,
        ) else {
            self.leave_battle_view();
            return Ok(());
        };
        if view.battle_id != id {
            self.leave_battle_view();
            return Ok(());
        }
        let renderer = self.renderer.as_mut().unwrap();
        let meshes = battle_view::hud(self.size, &self.skin, view, id, battle, &roster, terrain, renderer.battle_uses_original_model(),
            self.debug.then_some(self.perf.rate), self.state.session.as_ref());
        let map_view = View::new(&self.camera, self.size);
        let battle_frame = render::BattleFrame { view: &view.camera, state: battle, terrain, exercise: roster.exercise };
        let capture=self.screenshot.as_ref().or_else(||self.trial.captures.front().map(|request|&request.png))
            .map(PathBuf::as_path);
        let has_capture=capture.is_some();
        let timing_frame=self.trial.timing_frame(has_capture);
        if let Some(result) = renderer.render(&map_view, self.base.as_ref().unwrap(), &[], &meshes, &[], None,
            self.started.elapsed().as_secs_f32(), false, capture, &[], None, None,
            (&self.camera, false, false, now), Some(battle_frame),timing_frame)?
        {
            let presented = Instant::now();
            self.last_present = presented;
            if self.trial.timing && !has_capture {
                self.trial.record_frame(now,presented,&self.camera,renderer,true,None);
            }
            self.trial.drag_frame=false;
            if let Some(path) = self.screenshot.take() {
                let status = match result {
                    Ok(()) => format!("F12  Saved: {}", path.display()),
                    Err(error) => format!("F12  Screenshot failed: {error}"),
                };
                if let Some(window) = &self.window { window.set_title(&format!("{} | {status}",crate::build_identity::window_title())); }
                self.screenshot_status = Some((presented, status));
            } else if let Some(request)=self.trial.captures.pop_front() {
                let (id,extra)=request.response(result,||serde_json::json!({}));
                let _=self.write_observation(&id,extra);
            }
            if self.debug {
                self.perf.cpu_ms = ms(now);
                self.perf_frames += 1;
                let dt = presented.duration_since(self.perf_at).as_secs_f64();
                if dt >= 1. {
                    self.perf.rate = f64::from(self.perf_frames) / dt;
                    self.perf_frames = 0;
                    self.perf_at = presented;
                }
            }
        }
        self.dirty = self.screenshot.is_some()||!self.trial.captures.is_empty();
        Ok(())
    }
}

fn record_error(target:Option<&Path>,text:&str) {
    eprintln!("{text}");
    if let Some(path)=target { let _=fs::write(path,text); }
}
pub(super) fn run() -> Result<(),Box<dyn std::error::Error>> {
    let started=Instant::now();
    diagnostics::set_stage("startup.config");
    let args=Config::parse()?;
    let error_log=args.observe.as_ref().filter(|_|args.background).map(|path|path.with_extension("error.txt"));
    diagnostics::set_stage("startup.event_loop");
    let events=EventLoop::<HostEvent>::with_user_event().build()?;
    let mut app=match Host::new(args,&events,started) {
        Ok(app)=>app,Err(e)=>{record_error(error_log.as_deref(),&e.to_string());return Err(e.into());}
    };
    diagnostics::set_stage("runtime.event_loop");
    events.run_app(&mut app)?;
    if let Some(error)=app.fatal_error {
        record_error(error_log.as_deref(),&error.to_string());
        return Err(error.into_io().into());
    }
    Ok(())
}
