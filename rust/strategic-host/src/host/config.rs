use crate::terrain;
#[cfg(windows)]
use crate::{desktop_start, native_start};
use std::{io, path::PathBuf};

pub(super) struct Config {
    pub(super) root: PathBuf,
    pub(super) world: Option<PathBuf>,
    pub(super) requests: Option<PathBuf>,
    pub(super) scenario: Option<PathBuf>,
    pub(super) observe: Option<PathBuf>,
    pub(super) audit_output: Option<PathBuf>,
    pub(super) managed: bool,
    pub(super) preferences: Option<PathBuf>,
    pub(super) terrain_candidate: Option<PathBuf>,
    pub(super) background: bool,
    pub(super) terrain_review: bool,
    pub(super) terrain_selection: terrain::LayerSelection,
    pub(super) terrain_layer_candidate: Option<PathBuf>,
    pub(super) terrain_close_sample: Option<PathBuf>,
    pub(super) terrain_detail: Option<PathBuf>,
    pub(super) battlefield_data: Option<PathBuf>,
    #[cfg(windows)]
    pub(super) native: Option<native_start::NativeSession>,
    #[cfg(windows)]
    pub(super) desktop: Option<desktop_start::DesktopSession>,
}

impl Config {
    pub(super) fn offscreen(&self) -> bool {
        self.terrain_review || self.audit_output.is_some()
    }

    pub(super) fn parse()->io::Result<Self> {
        let home=std::env::current_exe()?.parent().unwrap().to_owned();
        let mut result=Self{root:home.join("data"),world:None,requests:None,scenario:None,observe:None,audit_output:None,managed:false,preferences:None,terrain_candidate:None,background:false,
            terrain_review:false,terrain_selection:terrain::LayerSelection::Auto,terrain_layer_candidate:None,
            terrain_close_sample:None,terrain_detail:None,battlefield_data:None,
            #[cfg(windows)] desktop:None,
            #[cfg(windows)] native:None};
        let mut args=std::env::args_os().skip(1).peekable();
        let mut data_override = None;
        #[cfg(windows)]
        let mut start_game=false;
        #[cfg(windows)]
        let mut map_comparison=false;
        #[cfg(windows)]
        let mut r68_comparison=false;
        #[cfg(windows)]
        let mut resume=false;
        while let Some(arg)=args.next() {
            let path=|args:&mut std::iter::Peekable<std::iter::Skip<std::env::ArgsOs>>| args.next().map(PathBuf::from).ok_or_else(||io::Error::other("missing argument path"));
            match arg.to_str() {
                Some("--data")=>data_override=Some(path(&mut args)?),
                Some("--world-state")=>result.world=Some(path(&mut args)?),
                Some("--requests")=>result.requests=Some(path(&mut args)?),
                Some("--observe")=>result.observe=Some(path(&mut args)?),
                #[cfg(all(windows, feature = "visual-audit"))]
                Some("--visual-audit")=>result.audit_output=Some(path(&mut args)?),
                Some("--background")=>result.background=true,
                Some("--preferences")=>result.preferences=Some(path(&mut args)?),
                Some("--terrain-candidate")=>result.terrain_candidate=Some(path(&mut args)?),
                Some("--terrain-review")=>result.terrain_review=true,
                Some("--terrain-layer-candidate")=>result.terrain_layer_candidate=Some(path(&mut args)?),
                Some("--terrain-close-sample")=>result.terrain_close_sample=Some(path(&mut args)?),
                Some("--terrain-detail")=>result.terrain_detail=Some(path(&mut args)?),
                Some("--battlefield-data")=>result.battlefield_data=Some(path(&mut args)?),
                Some(flag @ ("--terrain-level"|"--terrain-max-level"))=>{
                    if !matches!(result.terrain_selection,terrain::LayerSelection::Auto){
                        return Err(io::Error::other("choose one terrain layer option"));
                    }
                    let z=args.next().and_then(|v|v.to_str()?.parse::<u32>().ok()).filter(|&z|z<=7)
                        .ok_or_else(||io::Error::other("terrain level must be an integer from 0 to 7"))?;
                    result.terrain_selection=if flag=="--terrain-level" {terrain::LayerSelection::Exact(z)} else {terrain::LayerSelection::Maximum(z)};
                }
                Some("--land-test")=>result.scenario=Some(home.join("scenario-land-test.json")),
                Some("--formal-menu")=>result.managed=true,
                #[cfg(windows)]
                Some("--play")=>start_game=true,
                #[cfg(windows)]
                Some("--resume")=>{start_game=true;resume=true;},
                #[cfg(windows)]
                Some("--map-comparison")=>map_comparison=true,
                #[cfg(windows)]
                Some("--r68")=>{start_game=true;r68_comparison=true;},
                _=>return Err(io::Error::other(format!("unknown argument {arg:?}"))),
            }
        }
        #[cfg(all(windows, feature = "visual-audit"))]
        if result.audit_output.is_some() && (!start_game || result.observe.is_some() || r68_comparison || resume) {
            return Err(io::Error::other("--visual-audit requires a fresh --play session"));
        }
        #[cfg(all(windows, feature = "visual-audit"))]
        if let Some(output) = &result.audit_output {
            super::visual_audit::initialize_summary(output)?;
        }
        if result.audit_output.is_some() { result.background = true; }
        let has_data_override = data_override.is_some();
        if let Some(path) = data_override { result.root = path; }
        if result.terrain_review {
            #[cfg(windows)]
            if start_game||map_comparison {return Err(io::Error::other("--terrain-review has its own map entry point"));}
            if result.world.is_some()||result.requests.is_some()||result.scenario.is_some()||result.managed||result.preferences.is_some() {
                return Err(io::Error::other("--terrain-review cannot load world sessions or preferences"));
            }
            if result.observe.is_none(){return Err(io::Error::other("--terrain-review requires --observe"));}
            if result.terrain_detail.is_some() && (result.terrain_close_sample.is_some()
                || !matches!(result.terrain_selection,terrain::LayerSelection::Auto)) {
                return Err(io::Error::other("--terrain-detail uses automatic terrain selection"));
            }
            result.background=true;
            if result.terrain_candidate.is_none(){result.terrain_candidate=Some(result.root.join(terrain::COMPACT_VERSION));}
            return Ok(result);
        }
        if !matches!(result.terrain_selection,terrain::LayerSelection::Auto)||result.terrain_layer_candidate.is_some()
            ||result.terrain_close_sample.is_some() {
            return Err(io::Error::other("terrain layer options require --terrain-review"));
        }
        #[cfg(windows)]
        let standalone=map_comparison||result.world.is_some()||result.requests.is_some()||result.scenario.is_some()||result.managed;
        #[cfg(windows)]
        if start_game||!standalone {
            if standalone{return Err(io::Error::other("--play and --r68 manage their own world; standalone map options cannot be combined with them"));}
            result.managed=true;
            if r68_comparison {
                if resume {return Err(io::Error::other("--resume uses the native game save format"));}
                let desktop=desktop_start::DesktopSession::start(&home)?;
                result.world=Some(desktop.state.clone());result.requests=Some(desktop.requests.clone());
                result.preferences=Some(desktop.preferences.clone());
                result.desktop=Some(desktop);
            } else {
                if !has_data_override {
                    if let Some(path) = desktop_start::configured_data()?
                        .or_else(|| std::env::var_os("WWO_DATA_DIR").map(PathBuf::from))
                    {
                        result.root = path;
                    }
                }
                wwo_map_lab::diagnostics::set_data_root(&result.root);
                wwo_map_lab::diagnostics::set_stage("startup.preflight");
                result.validate_resources()?;
                wwo_map_lab::diagnostics::set_stage("startup.world");
                let water_root = result.terrain_candidate.clone().unwrap_or_else(|| result.root.join(terrain::HYDROLOGY_DIRECTORY));
                let native=native_start::NativeSession::start(&result.root,&water_root.join("water-geometry.qwg"),resume)?;
                if result.preferences.is_none(){result.preferences=Some(native.preferences.clone());}
                if let Some(parent) = result.preferences.as_deref().and_then(std::path::Path::parent) {
                    desktop_start::require_writable_directory(if parent.as_os_str().is_empty() { std::path::Path::new(".") } else { parent })?;
                }
                result.native=Some(native);
                return Ok(result);
            }
        }
        if result.world.is_some() && result.scenario.is_some(){return Err(io::Error::other("world input and isolated land test are exclusive"));}
        if result.managed&&(result.world.is_none()||result.requests.is_none()){return Err(io::Error::other("formal menu requires bridge snapshot and requests paths"));}
        Ok(result)
    }

    pub(super) fn terrain_root(&self) -> (PathBuf, bool) {
        if let Some(path)=&self.terrain_candidate {return (path.clone(),true);}
        let hydrology=self.root.join(terrain::HYDROLOGY_DIRECTORY);
        #[cfg(windows)]
        if self.native.is_some() { return (hydrology, true); }
        if terrain::compact_files_present(&hydrology)
            && ["water-geometry.qwg","hydrology-color.qhw"]
                .iter().all(|name|hydrology.join(name).is_file()) {return (hydrology,true);}
        let compact=self.root.join(terrain::COMPACT_VERSION);
        if terrain::compact_files_present(&compact) {return (compact,true);}
        (self.root.join(terrain::VERSION),false)
    }

    #[cfg(windows)]
    fn validate_resources(&mut self) -> io::Result<()> {
        use wwo_map_lab::diagnostics::{self, Diagnostic, DiagnosticReport};
        let mut report = DiagnosticReport::new("startup.preflight");
        let resolved = std::path::absolute(&self.root).and_then(|path| {
            self.root = path;
            self.root.canonicalize()
        }).and_then(|path| {
            if std::fs::metadata(&path)?.is_dir() { Ok(path) }
            else { Err(io::Error::other("资源路径不是目录")) }
        });
        let root_ready = match resolved {
            Ok(path) => { self.root = path; true }
            Err(error) => {
                report.push(Diagnostic::error("DATA_ROOT_UNAVAILABLE", "startup.resources", "preflight",
                    "数据目录内的地图、界面与世界开局资源无法检查或加载", error)
                    .with_path(&self.root).with_expected("readable game data directory"));
                false
            }
        };
        diagnostics::set_data_root(&self.root);
        if root_ready {
            report.extend(super::validate_image_assets(&self.root));
            if let Err(error) = crate::overlay::Atlas::open(&self.root.join("type.json")) {
                report.extend(DiagnosticReport::from_error("preflight", &error).diagnostics);
            }
            if let Err(error) = crate::formal_ui::Skin::open(&self.root) {
                report.extend(DiagnosticReport::from_error("preflight", &error).diagnostics);
            }
            // Skin supports the comparison viewer without this file; native play requires it.
            let symbols = self.root.join("map-symbols.json");
            if let Err(error) = std::fs::File::open(&symbols) {
                if error.kind() == io::ErrorKind::NotFound {
                    report.push(Diagnostic::error("MAP_SYMBOLS_MISSING", "ui.map_symbols", "preflight",
                        "正式地图设施图标无法完整显示", error).with_path(&symbols));
                }
            }
            if let Err(error) = crate::state::EmploymentReference::open(&self.root) {
                report.push(Diagnostic::error("ECONOMIC_STRUCTURE_INVALID", "map.economic_structure", "preflight",
                    "经济结构专题地图无法加载", error).with_path(&self.root.join("economic-structure-r68.json")));
            }
            report.extend(crate::map_release::preflight(&crate::map_release::root(&self.root)).diagnostics);
            report.extend(wwo_map_lab::formal_population::preflight_opening_assets(&self.root));
        }
        // An explicitly supplied terrain/detail package can be checked independently of data/.
        let terrain_root = self.terrain_candidate.clone().unwrap_or_else(|| self.root.join(terrain::HYDROLOGY_DIRECTORY));
        if root_ready || self.terrain_candidate.is_some() {
            report.extend(terrain::preflight(&terrain_root, true, self.terrain_selection,
                self.terrain_layer_candidate.as_deref(), self.terrain_candidate.is_none()).diagnostics);
        }
        if root_ready || self.terrain_candidate.is_some() || self.terrain_detail.is_some() {
            let default = terrain_root.join(crate::terrain_detail::FILE_NAME);
            let detail = self.terrain_detail.as_deref().unwrap_or(&default);
            if let Err(error) = crate::terrain_detail::Catalogue::open(detail) {
                report.push(Diagnostic::warning("TERRAIN_DETAIL_CATALOGUE_LOAD_FAILED", "terrain_detail", "preflight",
                    "近景地形目录不可用；保留较低精度的地形。", error).with_path(detail));
            }
        }
        diagnostics::record_report(&report);
        if report.has_errors() { Err(report.into_io()) } else { Ok(()) }
    }
}
