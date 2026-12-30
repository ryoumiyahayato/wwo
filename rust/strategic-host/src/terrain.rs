use crate::{camera::{dot,frame,geographic,smooth,Camera,EARTH},landscape_cover::{CoverPack, RegionalCover, RegionalFrame, REGIONAL_BANKS, REGIONAL_SLOTS},render::write_texture_layer,terrain_detail};
use crate::map_timing::{self, Event as PerfEvent};
use flate2::read::ZlibDecoder;
use serde::Deserialize;
use std::{collections::{HashMap,HashSet,VecDeque},fs,io::{self,Read,Seek,SeekFrom},path::{Path,PathBuf},sync::{atomic::{AtomicBool, Ordering},mpsc,Arc,Mutex,MutexGuard},time::{Duration,Instant}};
use winit::event_loop::EventLoopProxy;
use wwo_map_lab::diagnostics::{Diagnostic, DiagnosticReport};

// Opening-only masks, stored with the existing street and park layers.
pub(crate) const CITY_WORDS: usize = 3_600_000;
#[derive(Default)]
pub(crate) struct CityGround(Vec<District>, pub(crate) Vec<crate::cold_scene::corridors::Leg>);
// sRGB swatches for stone and three roof finishes. The same stone swatch
// travels to the ground mask and the instance shader.
#[derive(Clone, Copy)]
pub(crate) struct TownColors {
    pub stone: [u8; 3],
    pub roofs: [[u8; 3]; 3],
}
impl TownColors {
    fn paving(&self, radius: f64) -> [u8; 3] {
        let edge = smooth(0.75, 1.4, radius);
        let earth = [132., 115., 91.];
        std::array::from_fn(|i| {
            ((1. - edge) * f64::from(self.stone[i]) + edge * earth[i]).round() as u8
        })
    }
    pub(crate) fn pigment(&self, radius: f64, finish: usize) -> u32 {
        // Two RGB triplets in one exactly representable f32 integer.
        let pack = |rgb: [u8; 3]| {
            rgb.into_iter().rev().fold(0u32, |bits, c| {
                (bits << 4) | ((u32::from(c).saturating_sub(48) + 4) / 8).min(15)
            })
        };
        pack(self.paving(radius)) | (pack(self.roofs[finish]) << 12)
    }
}
// All spokes share a radial sampling interval. The GPU only needs the
// segment at the pixel's distance, even in a large, winding road network.
pub(crate) const ROAD_STEPS:usize=24;
pub(crate) struct District {
    pub avenues:Vec<[glam::DVec2;ROAD_STEPS+1]>,
    pub parks:Vec<(glam::DVec2,glam::DVec2)>,
    pub radius:f64,
    pub interval:f64,
    colors: TownColors,
    plazas: Vec<glam::DVec2>,
    origin: [f64; 2],
    step: f64,
    size: usize,
    cells: Vec<[u8; 2]>,
}
impl District {
    pub(crate) fn new(origin: [f64; 2], reach: f64, radius:f64, tier: u8, colors: TownColors) -> Self {
        let size = [0, 128, 64, 48, 40, 32][tier as usize];
        Self {
            colors,
            radius,
            interval:(radius+8500.)/ROAD_STEPS as f64,
            avenues:Vec::new(),
            parks:Vec::new(),
            plazas: Vec::new(),
            origin,
            size,
            step: 2. * (reach + 2950.) / (size - 1) as f64,
            cells: vec![[0; 2]; size * size],
        }
    }
    pub(crate) fn plaza(&mut self, point: glam::DVec2) {
        self.plazas.push(point / self.step);
    }
    pub(crate) fn lot(&mut self, point:glam::DVec2, weight:f64) {
        let center = point/self.step + glam::DVec2::splat((self.size-1) as f64*0.5);
        let bound = |v: f64| v.clamp(0.,(self.size-1) as f64) as usize;
        let reach = 2800./self.step;
        for y in bound(center.y-reach)..=bound(center.y+reach) {
            for x in bound(center.x-reach)..=bound(center.x+reach) {
                let d = center.distance(glam::DVec2::new(x as f64,y as f64))*self.step;
                if d >= 2800. {continue;}
                let v = &mut self.cells[y*self.size+x];
                let density = weight*(1.-smooth(140.,680.,d));
                v[0] = v[0].saturating_add((density*179.) as u8);
                v[1] = v[1].max((255.*weight*(1.-smooth(320.,2600.,d))) as u8);
            }
        }
    }
}
impl CityGround {
    pub(crate) fn add(&mut self, district:District) { self.0.push(district); }
    pub(crate) fn encode(mut self) -> io::Result<(Vec<u32>,Vec<u8>)> {
        // Shelf pack by side so a district stays in one 256-square array layer.
        // Layers 0 and 1 retain the scenario art. Green and alpha encode the
        // two density masks with independent BC3 endpoints.
        self.0.sort_by_key(|d|std::cmp::Reverse(d.size));
        let mut atlas=Vec::<u8>::new();
        let (mut x,mut y,mut row)=(0,0,0);
        // Degree buckets link all overlapping masks, including across 180°.
        let mut words=vec![0u32;360*180+2];
        for district in self.0 {
            let [lon,lat]=district.origin;
            let sx=111195.*lat.to_radians().cos().max(0.01);
            let half=(district.step*district.size as f64*0.5).max(district.radius+8500.);
            let start=words.len() as u32;
            let [r,g,b]=district.colors.stone;
            words.extend([(lon as f32).to_bits(),(lat as f32).to_bits(),
                ((sx/district.step) as f32).to_bits(),((111195./district.step) as f32).to_bits(),
                district.size as u32,u32::from_le_bytes([r,g,b,0]),
                (district.radius as f32).to_bits(),district.plazas.len() as u32,
                district.parks.len() as u32,district.avenues.len() as u32,
                (district.interval as f32).to_bits()]);
            for point in district.plazas {
                words.extend(point.as_vec2().to_array().map(f32::to_bits));
            }
            for (center,axis) in district.parks {
                words.extend(center.as_vec2().to_array().map(f32::to_bits));
                words.extend(axis.as_vec2().to_array().map(f32::to_bits));
            }
            for road in district.avenues {
                for point in road {
                    words.extend(point.as_vec2().to_array().map(f32::to_bits));
                }
            }
            let side=district.size;
            if x+side>256 {x=0;y+=row;row=0;}
            if y+side>256 || atlas.is_empty() {
                x=0;y=0;row=0;
                atlas.resize(atlas.len()+256*256*4,0);
            }
            let layer=atlas.len()/(256*256*4)-1;
            let origin=layer*256*256+y*256+x;
            words.push(origin as u32);
            for (i,[built,edge]) in district.cells.into_iter().enumerate() {
                let at=4*(origin+(i/side)*256+i%side);
                atlas[at+1]=edge;
                atlas[at+3]=built;
            }
            x+=side;
            row=row.max(side);
            for y in ((lat-half/111195.).floor() as i32).max(-90)..=((lat+half/111195.).floor() as i32).min(89) {
                for x in (lon-half/sx).floor() as i32..=(lon+half/sx).floor() as i32 {
                    let cell=((y+90)*360+(x+180).rem_euclid(360)) as usize;
                    let next=words[cell];
                    words[cell]=words.len() as u32;
                    words.extend([start,next]);
                }
            }
        }
        crate::cold_scene::corridors::encode(&mut words,&crate::cold_scene::corridors::Opening,self.1)?;
        if words.len()>CITY_WORDS {return Err(io::Error::other("city ground storage exhausted"));}
        Ok((words,atlas))
    }
}

pub const VERSION: &str = "worldcrs84quad-z4-v3";
pub const PACK_VERSION: &str = "worldcrs84quad-15s-v1";
pub const COMPACT_VERSION: &str = "worldcrs84quad-15s-v2";
pub const HYDROLOGY_DIRECTORY: &str = "worldcrs84quad-15s-v2-hydrology";
const PACK_MAGIC: &[u8;8] = b"WWOQ4PK1";
const COMPACT_MAGIC: &[u8;8] = b"WWOQ4PK2";
const RECORD_HEADER: usize = 16;
const COLOR_MAGIC: &[u8;8] = b"WWOQ3BC7";
const HEIGHT_MAGIC: &[u8;8] = b"WWOQ3I16";
const HEADER_LEN: usize = 20;
const RIVER_REACHES: u64 = 8_477_883;
const TILE_SIZE: u32 = 256;
const GUTTER: u32 = 4;
const PAGE_SIZE: u32 = TILE_SIZE+2*GUTTER;
// Four half-degree climate channels immediately precede the four directory
// words in both the resident and distant versions of the surface buffer.
pub(crate) const CLIMATE_BYTES: usize = 720 * 360 * 4;

pub(crate) fn climate_normals() -> Vec<u8> {
    let bytes = zstd::stream::decode_all(&include_bytes!(
        "../../../data/resource-geography/cru-cl-2.rgba.zst"
    )[..]).expect("CRU CL 2.0 land normals");
    assert_eq!(bytes.len(), CLIMATE_BYTES);
    bytes
}
const MAX_LEVEL: u32 = 7;
const MAX_PAGES: u32 = 160;
const MAX_PACK_PAGES: u32 = 48;
mod ground_art;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bc7RgbaUnorm;
// Native sample spacing at level zero, measured along a meridian.
const LEVEL_ZERO_MPP: f64 = std::f64::consts::PI*EARTH/(TILE_SIZE as f64);
const PAGE_BLEND_COLLAR: f64 = 0.04;
const PAGE_FADE_SECONDS: f32 = 0.22;
const GROUPED_LOD_START: u32 = 1;
const GROUPED_LOD_COUNT: usize = (MAX_LEVEL-GROUPED_LOD_START+1) as usize;
const GROUPED_LOADS_PER_FRAME: u32 = 3;
const DECODE_LANES: usize = 2;
// Z1 + Z2 fit in 40 of the 48 packed slots. Z3 alone needs 128.
const COARSE_CACHE_LEVEL: u32 = 2;
const WARM_PAGES: usize = 9;
// Reuse the last two packed atlas loads on a wheel reversal. CPU only.
const RECENT_PAGES: usize = 2 * MAX_PACK_PAGES as usize;
// Request ahead of the 625 m/px blend in landscape.wgsl.
const REGIONAL_PREFETCH_MPP: f64 = 750.;

pub fn compact_files_present(root: &Path) -> bool {
    root.join("index.json").is_file()
        && root.join("river-topology.u32").is_file()
        && (0..=MAX_LEVEL).all(|z| root.join(format!("{z}.qpk")).is_file())
}

fn grouped_lod(level:u32)->Option<usize> {
    level.checked_sub(GROUPED_LOD_START).map(|index|index as usize).filter(|index|*index<GROUPED_LOD_COUNT)
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,Deserialize,serde::Serialize)]
pub struct Key(pub u32,pub u32,pub u32);

#[derive(Clone,Copy,Default,serde::Serialize)]
#[serde(rename_all="snake_case")]
pub enum LayerSelection {
    #[default]
    Auto,
    Maximum(u32),
    Exact(u32),
}

impl LayerSelection {
    pub fn limit(self)->u32 {
        match self {Self::Auto=>MAX_LEVEL, Self::Maximum(z)|Self::Exact(z)=>z}
    }

    pub fn exact(self)->bool {matches!(self,Self::Exact(_))}
}

// Shared by the close dry-colour and paused pan caches. The azimuthal chart's
// diagonal covers the tilted viewport. Keep the ground_bands margin
// and the four-percent page collar, including across the antimeridian.
pub(crate) struct DryGroundCap {
    longitude: f64,
    latitude: [f64;2],
    min_dot: f64,
}

impl DryGroundCap {
    pub(crate) fn new(camera:&Camera,size:[u32;2],center:[f64;3])->Option<Self> {
        let [x,y,z]=camera.vector(size.map(|n|f64::from(n)*0.5),size)?;
        if [x,y,z]!=center || camera.blend()!=1. {return None;}
        Some(Self{longitude:x.atan2(z).to_degrees(),latitude:[y,x.hypot(z)],
            min_dot:camera.extent(size,192.).cos()})
    }

    pub(crate) fn intersects(&self,key:Key)->bool {
        key.intersects_viewport_cap(self.longitude,self.latitude,self.min_dot)
    }
}

impl Key {
    fn path(self, root:&Path) -> PathBuf {
        let Self(z,x,y)=self;
        root.join(z.to_string()).join(x.to_string()).join(format!("{y}.bc7"))
    }

    fn bounds(self) -> [f64;4] {
        let Self(z,x,y)=self;
        let step=360.0/f64::from(2<<z);
        let west=-180.0+f64::from(x)*step;
        let north=90.0-f64::from(y)*step;
        [west,north-step,west+step,north]
    }

    fn intersects_viewport_cap(self, longitude: f64, [sin_lat, cos_lat]: [f64; 2], min_dot: f64) -> bool {
        let [west, south, east, north] = self.bounds();
        let half_span = (east - west) * 0.5;
        // Include pages needed by the four-percent blend in page_coverage.
        let padding = 2. * half_span * PAGE_BLEND_COLLAR;
        let longitude_offset = (longitude - (west + half_span) + 180.).rem_euclid(360.) - 180.;
        let delta = (longitude_offset.abs() - half_span - padding).max(0.).to_radians();
        let along_longitude = cos_lat * delta.cos();
        let south = (south - padding).max(-90.).to_radians();
        let north = (north + padding).min(90.).to_radians();

        // The nearest longitude maximizes the dot product at every latitude.
        // Its latitude maximum is either stationary or at an endpoint.
        let closest_latitude = sin_lat.atan2(along_longitude);
        let closest = if (south..=north).contains(&closest_latitude) {
            along_longitude.hypot(sin_lat)
        } else {
            let at = |latitude: f64| {
                let (sin, cos) = latitude.sin_cos();
                along_longitude * cos + sin_lat * sin
            };
            at(south).max(at(north))
        };
        closest >= min_dot - 1e-12
    }

    fn texel(self) -> wgpu::Origin3d {
        wgpu::Origin3d {
            x:self.1,
            y:self.2+(1<<self.0)-1,
            z:0,
        }
    }
}

pub struct Catalogue {pages:Vec<Key>, source:Source, max_level:u32, version:&'static str,
    selection:LayerSelection, layer_candidate:Option<PathBuf>, cover_root:Option<PathBuf>,
    river_lines:Option<PathBuf>, water_geometry:Option<PathBuf>}

#[derive(Deserialize)]
struct Manifest {
    version:String,
    tile_matrix_set:String,
    axes:String,
    origin:[i32;2],
    tile_size:u32,
    gutter:u32,
    levels:Vec<Level>,
    river_topology:RiverTopology,
}

#[derive(Clone, Deserialize)]
struct Level {z:u32,width:u32,height:u32,tiles:u32,bytes:u64}

#[derive(Deserialize)]
struct RiverTopology {file:String,reaches:u64,unresolved_downstream_ids:u64}

impl Manifest {
    fn checked_version(&self, packed: bool, selection: LayerSelection, replacement: bool) -> io::Result<&'static str> {
        let version = match (packed, self.version.as_str()) {
            (false, VERSION) => VERSION,
            (true, PACK_VERSION) => PACK_VERSION,
            (true, COMPACT_VERSION) => COMPACT_VERSION,
            _ => return Err(io::Error::other("自然地貌底图库版本不匹配")),
        };
        let levels = self.levels.len();
        let valid_levels = match version {
            COMPACT_VERSION => levels == MAX_LEVEL as usize + 1,
            PACK_VERSION => (6..=MAX_LEVEL as usize + 1).contains(&levels),
            _ => levels == 5,
        };
        if self.tile_matrix_set != "WorldCRS84Quad" || self.axes != "longitude,latitude"
            || self.origin != [-180, 90] || self.tile_size != TILE_SIZE || self.gutter != GUTTER || !valid_levels {
            return Err(io::Error::other("自然地貌底图库版本或坐标不匹配"));
        }
        if !matches!(selection, LayerSelection::Auto) && selection.limit() >= levels as u32 {
            return Err(io::Error::other("指定地貌层级超出资源范围"));
        }
        if replacement && (!selection.exact() || !packed) {
            return Err(io::Error::other("单层候选 QPK 需要指定层级及 QPK 底图库"));
        }
        Ok(version)
    }
}

fn header_length(path: &Path, expected: &[u8; 8]) -> io::Result<u64> {
    let mut file = fs::File::open(path)?;
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    if &header != expected {
        return Err(io::Error::other(format!("expected {}, actual {}",
            String::from_utf8_lossy(expected), String::from_utf8_lossy(&header))));
    }
    Ok(file.metadata()?.len())
}

/// Read manifests and bounded headers/indexes; leave pixel and geometry payloads streamed.
pub(crate) fn preflight(root: &Path, packed: bool, selection: LayerSelection,
    layer_candidate: Option<&Path>, required_hydrology: bool) -> DiagnosticReport {
    let mut report = DiagnosticReport::new("preflight");
    let path = root.join("index.json");
    let manifest = fs::File::open(&path).and_then(|file|
        serde_json::from_reader::<_, Manifest>(file).map_err(io::Error::from));
    let mut checked = HashSet::new();
    let mut lengths = None;
    match manifest {
        Ok(data) => {
            let version = match data.checked_version(packed, selection, layer_candidate.is_some()) {
                Ok(version) => Some(version),
                Err(error) => {
                    report.push(Diagnostic::error("TERRAIN_MANIFEST_INVALID", "terrain.catalogue", "preflight",
                        "地貌层级与坐标系无法绑定", error).with_path(&path)
                        .with_actual(&data.version).with_expected("compatible WorldCRS84Quad terrain catalogue"));
                    None
                }
            };
            let mut declared_lengths = [0; MAX_LEVEL as usize + 1];
            for (z, level) in data.levels.iter().enumerate() {
                if z > MAX_LEVEL as usize || (level.z, level.width, level.height, level.tiles)
                    != (z as u32, 2 << z, 1 << z, (2 << z) * (1 << z)) {
                    report.push(Diagnostic::error("TERRAIN_LEVEL_INVALID", "terrain.catalogue", "preflight",
                        "对应缩放层级无法加载", "地貌分片清单坐标或数量不匹配")
                        .with_path(&path).with_record(format!("Z{z}")));
                    continue;
                }
                declared_lengths[z] = level.bytes;
                if !packed || (selection.exact() && z as u32 != selection.limit()) { continue; }
                let replacement = layer_candidate.filter(|_| z as u32 == selection.limit());
                let page = replacement.map(Path::to_owned).unwrap_or_else(|| root.join(format!("{z}.qpk")));
                checked.insert(page.clone());
                let mut level = level.clone();
                if let Some(version) = version {
                    let result = (|| {
                        if replacement.is_some() { level.bytes = fs::metadata(&page)?.len(); }
                        LevelPack::open(&page, level, version).map(drop)
                    })();
                    if let Err(error) = result {
                        if error.get_ref().is_some_and(|source| source.is::<DiagnosticReport>()) {
                            report.extend(DiagnosticReport::from_error("preflight", &error).diagnostics);
                        } else {
                            report.push(Diagnostic::error("TERRAIN_QPK_UNREADABLE", "terrain.qpk", "preflight",
                                "对应地貌层级无法加载", error).with_path(&page).with_record(format!("Z{z}")));
                        }
                    }
                } else if let Err(error) = fs::File::open(&page) {
                    report.push(Diagnostic::error("TERRAIN_QPK_UNREADABLE", "terrain.qpk", "preflight",
                        "对应地貌层级无法加载", error).with_path(&page).with_record(format!("Z{z}")));
                }
            }
            if version == Some(COMPACT_VERSION) { lengths = Some(declared_lengths); }
            if data.river_topology.file != "river-topology.u32" || data.river_topology.reaches != RIVER_REACHES
                || data.river_topology.unresolved_downstream_ids != 0 {
                report.push(Diagnostic::error("TERRAIN_RIVER_TOPOLOGY_INVALID", "terrain.hydrology", "preflight",
                    "全球河网拓扑无法绑定", "河网清单文件、河段数或未解析依赖不匹配")
                    .with_path(&path).with_record("river_topology")
                    .with_expected(format!("river-topology.u32; {RIVER_REACHES} reaches; no unresolved downstream IDs")));
            }
        }
        Err(error) => report.push(Diagnostic::error("TERRAIN_MANIFEST_UNREADABLE", "terrain.catalogue", "preflight",
            "自然地貌目录无法读取", error).with_path(&path)),
    }
    if required_hydrology {
        for z in 0..=MAX_LEVEL {
            let path = root.join(format!("{z}.qpk"));
            if checked.insert(path.clone()) {
                if let Err(error) = fs::File::open(&path) {
                    report.push(Diagnostic::error("TERRAIN_QPK_UNREADABLE", "terrain.qpk", "preflight",
                        "对应地貌层级无法加载", error).with_path(&path).with_record(format!("Z{z}")));
                }
            }
        }
    }
    let topology = root.join("river-topology.u32");
    if let Err(error) = fs::File::open(&topology).and_then(|file| {
        let actual = file.metadata()?.len();
        if actual == RIVER_REACHES * 8 { Ok(()) }
        else { Err(io::Error::other(format!("expected {} bytes, actual {actual}", RIVER_REACHES * 8))) }
    }) {
        report.push(Diagnostic::error("TERRAIN_RIVER_TOPOLOGY_UNREADABLE", "terrain.hydrology", "preflight",
            "全球河网拓扑不可用", error).with_path(&topology));
    }
    for (name, magic, impact) in [
        ("water-geometry.qwg", b"WWOWAT01", "权威水陆几何不可用"),
        ("river-centrelines.qhl", b"WWORIV01", "河流中心线图层不可用"),
        ("hydrology-color.qhw", b"WWOHYD01", "水文颜色与地貌无法绑定"),
    ] {
        let path = root.join(name);
        if !required_hydrology && !path.exists() { continue; }
        let result = if name == "hydrology-color.qhw" && lengths.is_some() {
            WaterColors::open(&path, lengths.unwrap()).map(|_| ())
        } else {
            header_length(&path, magic).and_then(|length| {
                if name == "river-centrelines.qhl" && length.checked_sub(8).is_none_or(|bytes| bytes % 20 != 0) {
                    Err(io::Error::other("河流中心线记录长度不匹配"))
                } else { Ok(()) }
            })
        };
        if let Err(error) = result {
            let diagnostic = if name != "river-centrelines.qhl" {
                Diagnostic::error("TERRAIN_HYDROLOGY_INVALID", "terrain.hydrology", "preflight", impact, error)
            } else {
                Diagnostic::warning("TERRAIN_HYDROLOGY_INVALID", "terrain.hydrology", "preflight", impact, error)
            };
            report.push(diagnostic.with_path(&path).with_expected(String::from_utf8_lossy(magic).into_owned()));
        }
    }
    let cover = root.join(CoverPack::FILE_NAMES[0]);
    if required_hydrology || cover.exists() {
        if let Err(error) = CoverPack::open(&cover, PAGE_SIZE) {
            let diagnostic = if required_hydrology {
                Diagnostic::error("TERRAIN_COVER_INVALID", "terrain.land_cover", "preflight", "地表覆盖分类不可用", error)
            } else {
                Diagnostic::warning("TERRAIN_COVER_INVALID", "terrain.land_cover", "preflight", "地表覆盖分类不可用", error)
            };
            report.push(diagnostic.with_path(&cover));
        }
    }
    report
}

fn open_global_elevation(root: &Path, replacement: Option<&Path>) -> io::Result<LevelPack> {
    let manifest: Manifest = serde_json::from_reader(fs::File::open(root.join("index.json"))?)?;
    let width = 2 << MAX_LEVEL;
    let height = 1 << MAX_LEVEL;
    let level = manifest.levels.into_iter().find(|level| level.z == MAX_LEVEL)
        .filter(|level| (level.width, level.height, level.tiles) == (width, height, width * height));
    let Some(mut level) = level.filter(|_| manifest.version == COMPACT_VERSION
        && manifest.tile_matrix_set == "WorldCRS84Quad" && manifest.axes == "longitude,latitude"
        && manifest.origin == [-180, 90] && manifest.tile_size == TILE_SIZE && manifest.gutter == GUTTER) else {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "军事格需要有效的 Z7 全球高程资源"));
    };
    let source = root.join(format!("{MAX_LEVEL}.qpk"));
    if let Some(path) = replacement {
        level.bytes = fs::metadata(path)?.len();
    }
    LevelPack::open(replacement.unwrap_or(&source), level, COMPACT_VERSION)
}

fn elevation_location([lon, lat]: [f64; 2]) -> (Key, [f64; 2]) {
    let width = 2 << MAX_LEVEL;
    let height = 1 << MAX_LEVEL;
    let texels_per_degree = f64::from(width * TILE_SIZE) / 360.;
    let tile_size = f64::from(TILE_SIZE);
    let u = ((lon + 180.) * texels_per_degree).rem_euclid(f64::from(width * TILE_SIZE));
    let v = (90. - lat) * texels_per_degree;
    let x = (u / tile_size).floor() as u32;
    let y = ((v / tile_size).floor() as u32).min(height - 1);
    // Source coordinates are pixel centers. Gutters contain adjoining samples.
    (Key(MAX_LEVEL, x, y), [
        u - f64::from(x * TILE_SIZE) + f64::from(GUTTER) - 0.5,
        v - f64::from(y * TILE_SIZE) + f64::from(GUTTER) - 0.5,
    ])
}

fn interpolate_elevation(heights: &[i16], [u, v]: [f64; 2]) -> f64 {
    let page_width = PAGE_SIZE as usize;
    let at = v as usize * page_width + u as usize;
    let [a, b, c, d] = [at, at + 1, at + page_width, at + page_width + 1]
        .map(|index| f64::from(heights[index]));
    let north = a + (b - a) * u.fract();
    let south = c + (d - c) * u.fract();
    north + (south - north) * v.fract()
}

/// Interpolate signed Z7 source elevation for map diagnostics.
pub fn global_point_elevation(root: &Path, candidate: Option<(u32, &Path)>, lon_lat: [f64; 2]) -> io::Result<(Key, f64)> {
    let [lon, lat] = lon_lat;
    if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "高程查询经纬度越界"));
    }
    let (key, uv) = elevation_location(lon_lat);
    let replacement = candidate.filter(|(level, _)| *level == MAX_LEVEL).map(|(_, path)| path);
    let heights = open_global_elevation(root, replacement)?.heights(key)?;
    Ok((key, interpolate_elevation(&heights, uv)))
}

impl Catalogue {
    pub fn open(root:&Path,packed:bool,selection:LayerSelection,layer_candidate:Option<PathBuf>) -> io::Result<Self> {
        let path=root.join("index.json");
        let open=|| {
            let data:Manifest=serde_json::from_reader(fs::File::open(&path)?)?;
            let version=data.checked_version(packed,selection,layer_candidate.is_some())?;
            let levels=data.levels.len();
            let mut pages=Vec::new();
            let mut packs=Vec::new();
            let mut lengths=[0;MAX_LEVEL as usize+1];
            for (z,mut level) in (0..).zip(data.levels) {
                lengths[z as usize]=level.bytes;
                let [width,height]=[2<<z,1<<z];
                if (z,width,height,width*height)!=(level.z,level.width,level.height,level.tiles) {
                    return Err(io::Error::other(format!("Z{z} 全球分片清单不完整")));
                }
                if packed {
                    let replacement=layer_candidate.as_ref().filter(|_|z==selection.limit());
                    let pack=if selection.exact() && z!=selection.limit() {None} else {
                        let path=replacement.cloned().unwrap_or_else(||root.join(format!("{z}.qpk")));
                        if replacement.is_some() {level.bytes=fs::metadata(&path)?.len();}
                        Some(LevelPack::open(&path,level,version)?)
                    };
                    packs.push(pack);
                }
                if z>selection.limit() || selection.exact() && z!=selection.limit() {continue;}
                for y in 0..height {
                    for x in 0..width {
                        let key=Key(z,x,y);
                        if !packed {
                            let path=key.path(root);
                            open_tile(&path,key,COLOR_MAGIC,1)?;
                            open_tile(&path.with_extension("i16"),key,HEIGHT_MAGIC,2)?;
                        }
                        if z>0 {pages.push(key);}
                    }
                }
            }
            let river=data.river_topology;
            if river.file!="river-topology.u32" || river.reaches!=RIVER_REACHES || river.unresolved_downstream_ids!=0
                || fs::metadata(root.join(&river.file))?.len()!=RIVER_REACHES*8 {
                return Err(io::Error::other("全球河网的拓扑资料不完整"));
            }
            let water_path=root.join("hydrology-color.qhw");
            let river_path=root.join("river-centrelines.qhl");
            let geometry_path=root.join("water-geometry.qwg");
            let formal_hydrology=root.file_name().is_some_and(|name|name==HYDROLOGY_DIRECTORY);
            let use_water=layer_candidate.is_none();
            let water=if use_water && (formal_hydrology || water_path.is_file()) {
                if version!=COMPACT_VERSION {
                    return Err(Diagnostic::error("TERRAIN_WATER_COLOR_MISMATCH", "terrain.hydrology", "asset_load",
                        "水文颜色与地貌无法绑定", "水文颜色需要匹配的 QPK 版本")
                        .with_path(&water_path).with_expected(COMPACT_VERSION).with_actual(version).into_io());
                }
                Some(WaterColors::open(&water_path,lengths).map_err(|error|
                    Diagnostic::error("TERRAIN_WATER_COLOR_INVALID", "terrain.hydrology", "asset_load",
                        "水文颜色与地貌无法绑定", error).with_path(&water_path).into_io())?)
            } else {None};
            let river_lines=(use_water&&!selection.exact()&&selection.limit()>=4
                &&(formal_hydrology||river_path.is_file())).then_some(river_path);
            let water_geometry=(use_water&&!selection.exact()&&selection.limit()>=4
                &&version==COMPACT_VERSION&&(formal_hydrology||geometry_path.is_file())).then_some(geometry_path);
            let elevation = if version == COMPACT_VERSION && selection.limit() == MAX_LEVEL && !selection.exact() {
                packs[MAX_LEVEL as usize].take().map(SharedElevation::new)
            } else { None };
            let source=if packed {Source::Packs{levels:packs,water,elevation}} else {Source::Files(root.to_owned())};
            let cover_root=(version==COMPACT_VERSION && selection.limit()>=6).then(||root.to_owned());
            Ok(Self{pages,source,max_level:levels as u32-1,version,selection,layer_candidate,cover_root,river_lines,water_geometry})
        };
        open().map_err(|error: io::Error| {
            if error.get_ref().is_some_and(|source| source.is::<DiagnosticReport>()) { error }
            else { Diagnostic::error("TERRAIN_CATALOGUE_INVALID", "terrain.catalogue", "asset_load",
                "自然地貌底图库无法加载", error).with_path(&path).into_io() }
        })
    }

    pub fn river_lines(&self)->Option<&Path> {self.river_lines.as_deref()}
    pub fn water_geometry(&self)->Option<&Path> {self.water_geometry.as_deref()}

    pub(crate) fn city_elevation(&self) -> Option<SharedElevation> {
        match &self.source {
            Source::Packs { elevation, .. } => elevation.clone(),
            Source::Files(_) => None,
        }
    }
}

enum Source {
    Files(PathBuf),
    Packs { levels: Vec<Option<LevelPack>>, water: Option<WaterColors>, elevation: Option<SharedElevation> },
}

impl Source {
    fn parallel_reader(&self)->io::Result<Self> {
        match self {
            Self::Files(root)=>Ok(Self::Files(root.clone())),
            Self::Packs{levels,water,elevation}=>{
                let mut levels=levels.iter().map(|p|p.as_ref().map(LevelPack::parallel_reader).transpose())
                    .collect::<io::Result<Vec<_>>>()?;
                if let Some(shared)=elevation {
                    levels[MAX_LEVEL as usize]=Some(shared.lock()?.pack.parallel_reader()?);
                }
                Ok(Self::Packs{levels,water:water.as_ref().map(WaterColors::parallel_reader).transpose()?,elevation:None})
            }
        }
    }
    fn read(&mut self,key:Key,cover:Option<&mut CoverPack>,landscape:bool)->io::Result<DecodedTile> {
        match self {
            Self::Files(root)=>{
                let mut file=open_tile(&key.path(root),key,COLOR_MAGIC,1)?;
                let mut bytes=vec![0;(PAGE_SIZE*PAGE_SIZE) as usize];
                file.read_exact(&mut bytes)?;
                Ok(DecodedTile{pixels:bytes,landscape:None,classified:false,decode_time:Duration::ZERO})
            }
            Self::Packs{levels,water,elevation}=>{
                let override_frame=water.as_mut().map(|colors|colors.frame(key)).transpose()?.flatten();
                if let Some(elevation) = elevation.as_ref().filter(|_| key.0 == MAX_LEVEL) {
                    return elevation.lock()?.pack.read(key,cover,landscape,override_frame);
                }
                levels[key.0 as usize].as_mut().ok_or_else(||io::Error::other("地貌层级未打开"))?
                    .read(key,cover,landscape,override_frame)
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct SharedElevation(Arc<Mutex<ElevationPages>>);

struct ElevationPages {
    pack: LevelPack,
    recent: VecDeque<(Key, Arc<[i16]>)>,
}

impl SharedElevation {
    fn new(pack: LevelPack) -> Self {
        Self(Arc::new(Mutex::new(ElevationPages { pack, recent: VecDeque::new() })))
    }

    fn lock(&self) -> io::Result<MutexGuard<'_, ElevationPages>> {
        self.0.lock().map_err(|_| io::Error::other("地貌高程缓存不可用"))
    }

    fn page(&self, key: Key) -> io::Result<Arc<[i16]>> {
        const KEEP_PAGES: usize = 8;
        let mut pages = self.lock()?;
        let heights = match pages.recent.iter().position(|(resident, _)| *resident == key) {
            Some(index) => pages.recent.remove(index).unwrap().1,
            None => pages.pack.heights(key)?.into(),
        };
        pages.recent.push_front((key, heights.clone()));
        pages.recent.truncate(KEEP_PAGES);
        Ok(heights)
    }

    pub(crate) fn sampler(&self) -> ElevationSampler<'_> {
        ElevationSampler { source: self, pages: HashMap::new() }
    }
}

pub(crate) struct ElevationSampler<'a> {
    source: &'a SharedElevation,
    pages: HashMap<Key, Arc<[i16]>>,
}

impl ElevationSampler<'_> {
    pub(crate) fn sample(&mut self, [lon, lat]: [f64; 2]) -> io::Result<f64> {
        let cols = 2 << MAX_LEVEL;
        let rows = 1 << MAX_LEVEL;
        let tile_size = f64::from(TILE_SIZE);
        let units = f64::from(cols * TILE_SIZE) / 360.;
        let u = (lon + 180.).rem_euclid(360.) * units;
        let v = (90. - lat.clamp(-90., 90.)) * units;
        let x = ((u / tile_size) as u32).min(cols - 1);
        let y = ((v / tile_size) as u32).min(rows - 1);
        let key = Key(MAX_LEVEL, x, y);
        let heights = match self.pages.entry(key) {
            std::collections::hash_map::Entry::Occupied(page) => page.into_mut(),
            std::collections::hash_map::Entry::Vacant(page) => page.insert(self.source.page(key)?),
        };
        // QPK texels are at pixel centers and include the neighboring samples in their gutters.
        let local_u = u - f64::from(x * TILE_SIZE) + f64::from(GUTTER) - 0.5;
        let local_v = v - f64::from(y * TILE_SIZE) + f64::from(GUTTER) - 0.5;
        let stride = PAGE_SIZE as usize;
        let at = local_v as usize * stride + local_u as usize;
        let [a, b, c, d] = [at, at + 1, at + stride, at + stride + 1].map(|i| f64::from(heights[i]));
        let north = a + (b - a) * local_u.fract();
        let south = c + (d - c) * local_u.fract();
        Ok(north + (south - north) * local_v.fract())
    }
}

struct WaterColors {file:fs::File, path:PathBuf, offsets:Arc<[u64]>}

impl WaterColors {
    fn parallel_reader(&self)->io::Result<Self> {
        Ok(Self{file:fs::File::open(&self.path)?,path:self.path.clone(),offsets:self.offsets.clone()})
    }
    fn open(path:&Path,lengths:[u64;8])->io::Result<Self> {
        let mut file=fs::File::open(path)?;
        let mut header=[0;72];
        file.read_exact(&mut header)?;
        if &header[..8]!=b"WWOHYD01" || header[8..].chunks_exact(8).zip(lengths)
            .any(|(bytes,len)|bytes!=len.to_le_bytes()) {
            return Err(io::Error::other("水文颜色与此 QPK 版本不匹配"));
        }
        let pages=(0..=MAX_LEVEL).map(|z|2<<(2*z)).sum::<usize>();
        let mut raw=vec![0;(pages+1)*8];
        file.read_exact(&mut raw)?;
        let offsets:Vec<_>=raw.chunks_exact(8).map(|bytes|u64::from_le_bytes(bytes.try_into().unwrap())).collect();
        if offsets[0]!=(header.len()+raw.len()) as u64 || offsets.last()!=Some(&file.metadata()?.len())
            || offsets.windows(2).any(|range|range[1].checked_sub(range[0])
                .is_none_or(|len|len>u64::from(PAGE_SIZE*PAGE_SIZE+1024))) {
            return Err(io::Error::other("水文颜色页索引无效"));
        }
        Ok(Self{file,path:path.to_owned(),offsets:offsets.into()})
    }

    fn frame(&mut self,Key(z,x,y):Key)->io::Result<Option<Vec<u8>>> {
        let preceding=(0..z).map(|level|2<<(2*level)).sum::<u32>();
        let index=(preceding+y*(2<<z)+x) as usize;
        let offset=self.offsets[index];
        let len=self.offsets[index+1]-offset;
        if len==0 {return Ok(None);}
        let mut frame=vec![0;len as usize];
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(&mut frame)?;
        Ok(Some(frame))
    }
}

enum ColorDecoder {
    Deflate,
    Zstandard(zstd::bulk::Decompressor<'static>),
}

struct LevelPack {file:fs::File,path:PathBuf,width:u32,offsets:Arc<[u64]>,decoder:ColorDecoder}

impl LevelPack {
    // File::try_clone shares a seek position. Each lane needs its own cursor and decoder.
    fn parallel_reader(&self)->io::Result<Self> {
        let decoder=match self.decoder {
            ColorDecoder::Deflate=>ColorDecoder::Deflate,
            ColorDecoder::Zstandard(_)=>ColorDecoder::Zstandard(zstd::bulk::Decompressor::new()?),
        };
        Ok(Self{file:fs::File::open(&self.path)?,path:self.path.clone(),width:self.width,offsets:self.offsets.clone(),decoder})
    }
    fn open(path:&Path,level:Level,version:&str)->io::Result<Self> {
        let open = || -> io::Result<Self> {
        let mut file=fs::File::open(path)?;
        let mut header=[0;HEADER_LEN];
        file.read_exact(&mut header)?;
        let magic=if version==COMPACT_VERSION {COMPACT_MAGIC} else {PACK_MAGIC};
        if &header[..8]!=magic || header[8..12]!=level.z.to_le_bytes()
            || header[12..16]!=level.width.to_le_bytes() || header[16..20]!=level.height.to_le_bytes()
            || file.metadata()?.len()!=level.bytes {
            return Err(io::Error::other(format!(
                "QPK header mismatch: magic={}, Z{}, {}x{}, {} bytes; expected magic={}, Z{}, {}x{}, {} bytes",
                String::from_utf8_lossy(&header[..8]), u32::from_le_bytes(header[8..12].try_into().unwrap()),
                u32::from_le_bytes(header[12..16].try_into().unwrap()), u32::from_le_bytes(header[16..20].try_into().unwrap()),
                file.metadata()?.len(), String::from_utf8_lossy(magic), level.z, level.width, level.height, level.bytes)));
        }
        let mut raw=vec![0;(level.tiles as usize+1)*8];
        file.read_exact(&mut raw)?;
        let offsets:Vec<_>=raw.chunks_exact(8).map(|b|u64::from_le_bytes(b.try_into().unwrap())).collect();
        if offsets[0]!=(HEADER_LEN+raw.len()) as u64 || offsets.last()!=Some(&level.bytes)
            || offsets.windows(2).any(|p|p[1].checked_sub(p[0]).is_none_or(|n|!(17..=220_000).contains(&n))) {
            return Err(io::Error::other(format!("Z{} 地貌包索引无效",level.z)));
        }
        let decoder=if version==COMPACT_VERSION {
            ColorDecoder::Zstandard(zstd::bulk::Decompressor::new()?)
        } else {ColorDecoder::Deflate};
        Ok(Self{file,path:path.to_owned(),width:level.width,offsets:offsets.into(),decoder})
        };
        open().map_err(|error| Diagnostic::error("TERRAIN_QPK_INVALID", "terrain.qpk", "asset_load",
            "对应地貌层级无法加载", error).with_path(path).with_record(format!("Z{}", level.z))
            .with_expected(format!("{version}; {}x{}; {} bytes", level.width, level.height, level.bytes)).into_io())
    }

    fn record(&mut self, key: Key) -> io::Result<(u32, usize)> {
        let Key(z,x,y)=key;
        if x>=self.width || y>=self.width/2 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "地貌分片超出范围"));
        }
        let i=(y*self.width+x) as usize;
        let offset=self.offsets[i];
        let mut header=[0;RECORD_HEADER];
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.read_exact(&mut header)?;
        let count=u32::from_le_bytes(header[12..16].try_into().unwrap());
        if header[..4]!=z.to_le_bytes() || header[4..8]!=x.to_le_bytes() || header[8..12]!=y.to_le_bytes()
            || count==0 || offset+RECORD_HEADER as u64+u64::from(count)>=self.offsets[i+1] {
            return Err(io::Error::other(format!("地貌包分片坐标或大小无效 · Z{z}/{x}/{y}")));
        }
        let height_len=(self.offsets[i+1]-offset-RECORD_HEADER as u64-u64::from(count)) as usize;
        Ok((count, height_len))
    }

    fn heights(&mut self, key: Key) -> io::Result<Vec<i16>> {
        let result = (|| -> io::Result<Vec<i16>> {
        let (color_len, height_len) = self.record(key)?;
        let ColorDecoder::Zstandard(decoder) = &mut self.decoder else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "军事格需要 compact QPK 高程"));
        };
        self.file.seek(SeekFrom::Current(i64::from(color_len)))?;
        let mut frame = vec![0; height_len];
        self.file.read_exact(&mut frame)?;
        let size = (PAGE_SIZE * PAGE_SIZE) as usize;
        let residual = decoder.decompress(&frame, size * 2)?;
        let mut heights = Vec::with_capacity(size);
        unpack_heights(&residual, |_, height| heights.push(height as i16))?;
        Ok(heights)
        })();
        result.map_err(|error| Diagnostic::error("TERRAIN_HEIGHT_PAGE_INVALID", "terrain.qpk", "asset_stream",
            "该区域军事格与城市高程无法读取", error).with_path(&self.path)
            .with_record(format!("Z{}/{}/{}", key.0, key.1, key.2)).into_io())
    }

    fn read(&mut self,key:Key,cover:Option<&mut CoverPack>,landscape:bool,override_frame:Option<Vec<u8>>)->io::Result<DecodedTile> {
        let Key(z,x,y)=key;
        let result = (|| -> io::Result<DecodedTile> {
        let (count,height_len)=self.record(key)?;
        let size=(PAGE_SIZE*PAGE_SIZE) as usize;
        let mut frame=if let Some(frame)=override_frame {
            self.file.seek(SeekFrom::Current(i64::from(count)))?;
            frame
        } else {
            let mut frame=vec![0;count as usize];
            self.file.read_exact(&mut frame)?;
            frame
        };
        let started=Instant::now();
        let pixels=match &mut self.decoder {
            ColorDecoder::Deflate=>{
                let mut pixels=Vec::with_capacity(size);
                ZlibDecoder::new(frame.as_slice()).take(size as u64+1).read_to_end(&mut pixels)?;
                pixels
            }
            ColorDecoder::Zstandard(decoder)=>decoder.decompress(&frame,size)?,
        };
        if pixels.len()!=size {
            return Err(io::Error::other(format!("地貌包颜色数据大小无效 · Z{z}/{x}/{y}")));
        }
        let (landscape,classified)=match &mut self.decoder {
            ColorDecoder::Zstandard(decoder) if z>=3&&landscape=>{
                frame.resize(height_len,0);
                self.file.read_exact(&mut frame)?;
                let residual=decoder.decompress(&frame,size*2)?;
                let classes=cover.filter(|_|z>=6).and_then(|cover|match cover.read(z,x,y,size) {
                    Ok(classes)=>Some(classes),
                    Err(error)=>{
                        eprintln!("Landscape cover unavailable at {z}/{x}/{y}: {error}");
                        None
                    }
                });
                let classified=classes.as_ref().is_some_and(|cells|cells.iter().any(|&class|class!=0));
                (Some(landscape_pixels(&residual,classes.as_deref())?),classified)
            }
            _=>(None,false),
        };
        Ok(DecodedTile{pixels,landscape,classified,decode_time:started.elapsed()})
        })();
        result.map_err(|error| Diagnostic::error("TERRAIN_QPK_PAGE_INVALID", "terrain.qpk", "asset_stream",
            "对应区域地貌无法读取", error).with_path(&self.path).with_record(format!("Z{z}/{x}/{y}")).into_io())
    }
}

fn open_tile(path:&Path,key:Key,magic:&[u8;8],bytes_per_pixel:u32) -> io::Result<fs::File> {
    let size=u64::from(PAGE_SIZE*PAGE_SIZE*bytes_per_pixel)+HEADER_LEN as u64;
    let mut file=fs::File::open(path)?;
    if file.metadata()?.len()!=size {
        return Err(io::Error::other(format!("地貌资源大小无效 · {}",path.display())));
    }
    let mut header=[0;HEADER_LEN];
    file.read_exact(&mut header)?;
    if &header[..8]!=magic || header[8..12]!=key.0.to_le_bytes()
        || header[12..16]!=key.1.to_le_bytes() || header[16..20]!=key.2.to_le_bytes() {
        return Err(io::Error::other(format!("地貌资源版本或分片坐标不匹配 · {}",path.display())));
    }
    Ok(file)
}

fn unpack_heights(residual: &[u8], mut sample: impl FnMut(usize, u16)) -> io::Result<()> {
    let width=PAGE_SIZE as usize;
    let size=width*width;
    if residual.len()!=size*2 {
        return Err(io::Error::other("近景地貌高程数据大小无效"));
    }
    let mut above=[0u16;PAGE_SIZE as usize];
    for y in 0..width {
        let mut height=0u16;
        for (x,column) in above.iter_mut().enumerate() {
            let i=y*width+x;
            let zigzag=u16::from_le_bytes([residual[i],residual[i+size]]);
            let delta=(zigzag>>1)^0u16.wrapping_sub(zigzag&1);
            *column=column.wrapping_add(delta);
            height=height.wrapping_add(*column);
            sample(i, height);
        }
    }
    Ok(())
}

fn landscape_pixels(residual:&[u8],classes:Option<&[u8]>)->io::Result<Vec<u8>> {
    // The old blue channel duplicated a predicate on the cover class.
    // Keep both elevation bytes and the original class in adjacent R8 layers.
    let n=(PAGE_SIZE*PAGE_SIZE) as usize;
    let mut pixels=vec![0;3*n];
    unpack_heights(residual, |i, height| {
        let [low,high]=(height^0x8000).to_le_bytes();
        let class=classes.map_or(0,|cells|cells[i]);
        pixels[i]=low;
        pixels[n+i]=high;
        pixels[2*n+i]=class*17;
    })?;
    Ok(pixels)
}

pub struct DecodedTile {
    pixels:Vec<u8>,
    landscape:Option<Vec<u8>>,
    classified:bool,
    pub decode_time:Duration,
}
pub struct Completion {ticket:DecodeTicket,pub key:Key,pub requested:Instant,pub sample:map_timing::DecodeStamp,pub result:io::Result<DecodedTile>}

enum DecodeRequest {
    Page(DecodeTicket, Instant, Option<Instant>),
    Regional(DecodeTicket, Option<Instant>),
    Detail(usize, Arc<terrain_detail::Catalogue>),
}

/// Request identity is per dispatch, not per geographic key. A delayed old result cannot
/// consume a replacement request for the same key, including after renderer recreation.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DecodeKind { Page, Regional }
#[derive(Clone)]
pub(crate) struct DecodeTicket {pub(crate) key:Key, kind:DecodeKind, cancelled:Arc<AtomicBool>}

struct DecodeWindow { active:Vec<DecodeTicket>, lanes:usize }
impl DecodeWindow {
    fn new(lanes:usize)->Self { Self{active:Vec::with_capacity(lanes),lanes} }
    fn next(&self, selected:&[Key], visible:&HashSet<Key>, needs:impl Fn(Key)->Option<DecodeKind>)->Option<(Key,DecodeKind)> {
        if self.active.len()>=self.lanes {return None;}
        let candidate=|key:Key| (!self.active.iter().any(|t|t.key==key)).then(||needs(key)).flatten();
        // Current visible requests lead, preserving selection order within each class.
        // At most one speculative decode, and only after the visible work drains.
        selected.iter().copied().filter(|k|visible.contains(k)).find_map(|k|candidate(k).map(|kind|(k,kind)))
            .or_else(||if self.active.is_empty() {selected.iter().copied().filter(|k|!visible.contains(k))
                .find_map(|k|candidate(k).map(|kind|(k,kind)))} else {None})
    }
    fn supersede(&self, wanted:impl Fn(&DecodeTicket)->bool) {
        for t in &self.active {if !wanted(t) {t.cancelled.store(true,Ordering::Relaxed);}}
    }
    fn finish(&mut self,ticket:&DecodeTicket)->bool {
        let Some(i)=self.active.iter().position(|t|Arc::ptr_eq(&t.cancelled,&ticket.cancelled)) else {return false;};
        self.active.remove(i);
        !ticket.cancelled.load(Ordering::Relaxed)
    }
}

struct DecodeReaders {source:Source, cover:Option<CoverPack>, regional:Option<RegionalCover>}
impl DecodeReaders {
    fn parallel_reader(&self,cover_path:Option<&Path>,regional_path:Option<&Path>)->io::Result<Self> {
        Ok(Self{source:self.source.parallel_reader()?,
            cover:self.cover.as_ref().zip(cover_path).map(|(r,p)|r.parallel_reader(p)).transpose()?,
            regional:self.regional.as_ref().zip(regional_path).map(|(r,p)|r.parallel_reader(p)).transpose()?})
    }
    fn spawn(mut self,n:usize,rx:Arc<Mutex<mpsc::Receiver<DecodeRequest>>>,proxy:EventLoopProxy<crate::HostEvent>,height_enabled:bool)->io::Result<()> {
        std::thread::Builder::new().name(format!("WWO natural terrain {n}")).spawn(move||loop {
            // Do not hold the receiver lock while reading files, decoding, or notifying the UI.
            let request={let Ok(receiver)=rx.lock() else {break;};receiver.recv()};
            let Ok(request)=request else {break;};
            let event=match request {
                DecodeRequest::Page(ticket,requested,sent)=>{
                    let key=ticket.key;
                    let stamp=sent.map(|sent|(sent,Instant::now()));
                    let result=if ticket.cancelled.load(Ordering::Relaxed) {Err(io::ErrorKind::Interrupted.into())}
                        else {self.source.read(key,self.cover.as_mut(),height_enabled)};
                    let sample=stamp.map(|(sent,start)|(sent,start,Instant::now()));
                    crate::HostEvent::Terrain(Completion{ticket,key,requested,sample,result})
                }
                DecodeRequest::Regional(ticket,sent)=>{
                    let stamp=sent.map(|sent|(sent,Instant::now()));
                    let result=if ticket.cancelled.load(Ordering::Relaxed) {Err(io::ErrorKind::Interrupted.into())}
                        else {self.regional.as_mut().ok_or(io::ErrorKind::NotFound.into())
                            .and_then(|cover|cover.read(ticket.key,PAGE_SIZE as usize))};
                    crate::HostEvent::TerrainRegional(ticket,stamp.map(|(sent,start)|(sent,start,Instant::now())),result)
                }
                DecodeRequest::Detail(index,catalogue)=>{
                    let result=catalogue.read(index).map_err(|error|catalogue.load_diagnostic(index,error));
                    crate::HostEvent::TerrainDetail(index,result)
                }
            };
            if proxy.send_event(event).is_err(){break;}
        })?;
        Ok(())
    }
}

struct Page {
    slot:u32,
    regional_slot:Option<u32>,
    regional_fade:u8,
    ready:Option<Instant>,
    used:Instant,
    fade:u8,
    landscape_fade:Option<u8>,
    classified:bool,
}

impl Page {
    fn index(&self)->u64 {
        // Nine bits for the QPK slot, seven for the regional cover slot.
        let slots=(u32::from(self.landscape_fade.unwrap_or(0))<<24)
            | (u32::from(self.fade)<<16) | (self.regional_slot.map_or(0,|slot|slot+1)<<9) | (self.slot+1);
        u64::from(slots) | (u64::from(self.regional_fade)<<32)
    }
}

struct Visible {key:Key,axis:[f64;3],radius:f64}

struct CandidateIndex {
    tiles: Vec<Visible>,
    // Each layer is a complete Y-major WorldCRS84Quad grid, or empty in Exact/Maximum.
    offsets: [usize; MAX_LEVEL as usize + 2],
}

#[derive(Clone, Copy)]
struct CandidateCaps {
    target: u32,
    viewport: f64,
    prefetch: f64,
    parent: f64,
    retreat: f64,
    reserve_coarse: bool,
    polar: bool,
}

fn polar_collar(z: u32) -> f64 {
    std::f64::consts::PI / f64::from(1 << z) * PAGE_BLEND_COLLAR * std::f64::consts::SQRT_2
}

impl CandidateCaps {
    // Union of all admission caps, before each tile's individual radius is added.
    fn reach(self, z: u32) -> f64 {
        if self.reserve_coarse && z <= COARSE_CACHE_LEVEL { return std::f64::consts::PI; }
        let mut cap = self.prefetch;
        if z < self.target { cap = cap.max(self.parent); }
        if z == MAX_LEVEL { cap = cap.max(self.retreat); }
        if self.polar { cap = cap.max(self.viewport + polar_collar(z)); }
        cap
    }
}

impl CandidateIndex {
    fn new(pages: Vec<Key>) -> Self {
        let tiles: Vec<_> = pages.into_iter().map(|key| {
            let [w,s,e,n]=key.bounds();
            let axis=frame([(w+e)*0.5,(s+n)*0.5])[2];
            let radius=[(w,s),(w,n),(e,s),(e,n)].into_iter().map(|(x,y)|
                dot(axis,frame([x,y])[2]).clamp(-1.,1.).acos()).fold(0.,f64::max);
            Visible {key,axis,radius}
        }).collect();
        let offsets = std::array::from_fn(|z| tiles.partition_point(|t| (t.key.0 as usize) < z));
        Self { tiles, offsets }
    }

    // Preserve the original Z/Y/X order, including when the window wraps around X=0:
    // equal priorities/scores reach the unstable sort in precisely the same sequence.
    fn candidates(&self, inspected:u32, location:[f64;2], caps:CandidateCaps) -> impl Iterator<Item=&Visible> {
        self.offsets.windows(2).enumerate().take(inspected as usize + 1)
            .filter(|(_, span)| span[0] != span[1])
            .flat_map(move |(level, span)| {
                let tiles = &self.tiles[span[0]..span[1]];
                let width = 2usize << level;
                let (rows, columns) = candidate_window(level as u32, location, caps.reach(level as u32));
                rows.flat_map(move |row| {
                    let start = row * width;
                    columns.into_iter().flat_map(move |(a,b)| tiles[start+a..start+b].iter())
                })
            })
    }
}

// Bounding box of a spherical cap in geographic coordinates; the per-tile dot products
// and polar geographic test remain authoritative. Row/column edge cells are included.
fn candidate_window(z:u32, [lon,lat]:[f64;2], reach:f64)
    -> (std::ops::Range<usize>, [(usize,usize);2]) {
    use std::f64::consts::{FRAC_PI_2, PI};
    let h = 1usize << z;
    let w = 2*h;
    let step = PI / h as f64;
    // A path from centre to corner along a meridian and parallel is at most one cell step.
    // Guard tiny unit-vector / trig roundoff independently of the pixel size.
    let radius = reach + step + 1e-7;
    if !radius.is_finite() || !lat.is_finite() || !lon.is_finite() || radius >= FRAC_PI_2 {
        return (0..h, [(0,w),(0,0)]);
    }
    let lat = lat.to_radians();
    let lon = (lon.to_radians() + PI).rem_euclid(2.*PI); // offset from west edge
    let edge = |value:f64, max:usize| (value.floor() as usize).min(max);
    let start = edge((FRAC_PI_2-lat-radius)/step,h);
    let end = edge((FRAC_PI_2-lat+radius)/step+1.,h);
    // Cap touches a pole: its longitude range cannot be narrowed.
    if lat.abs()+radius >= FRAC_PI_2 {
        return (start..end, [(0,w),(0,0)]);
    }
    let dx = (radius.sin()/lat.cos()).clamp(0.,1.).asin();
    let low = lon-dx;
    let high = lon+dx;
    let col = |x| edge(x / step,w);
    let after = |x:f64| edge(x / step + 1.,w);
    let columns = if low < 0. { [(0,after(high)), (col(low+2.*PI),w)] }
        else if high >= 2.*PI { [(0,after(high-2.*PI)), (col(low),w)] }
        else { [(col(low),after(high)), (0,0)] };
    (start..end, columns)
}

#[derive(Default)]
struct ViewportTransition {
    visible:Vec<Key>,
    missing:usize,
    mix:f32,
    goal:f32,
    previous:Option<Instant>,
}

impl ViewportTransition {
    fn update(&mut self,pages:&HashMap<Key,Page>,level:u32,target:bool,mpp:f64,now:Instant) {
        let seconds=self.previous.replace(now).map_or(0.,|then|now.saturating_duration_since(then).as_secs_f32());
        self.missing=self.visible.iter().filter(|key|!pages.contains_key(key)).count();
        // One mpp curve per octave; camera latitude, heading and individual
        // tile readiness never change its endpoints. Unready pixels use the parent.
        let spacing=LEVEL_ZERO_MPP/f64::from(1u32<<level);
        self.goal=if target {1.-smooth(spacing*1.1,spacing*1.8,mpp) as f32} else {0.};
        // During a fast retreat, an old level can grow beyond the atlas
        // within a few frames. Hand it back to its parent before the next
        // octave instead of displaying an incomplete ring of old detail.
        let duration=if target {PAGE_FADE_SECONDS} else {0.08};
        let step=seconds.min(1./30.)/duration;
        self.mix+=(self.goal-self.mix).clamp(-step,step);
    }
}

pub struct Terrain {
    base:wgpu::Texture,
    atlas:wgpu::Texture,
    table:wgpu::Texture,
    landscape:Option<wgpu::Texture>,
    regional:Option<wgpu::Texture>,
    regional_slots:Vec<u32>,
    regional_path:Option<PathBuf>,
    regional_index:Option<Arc<HashMap<Key,RegionalFrame>>>,
    regional_wanted:HashSet<Key>,
    regional_failed:HashSet<Key>,
    regional_updated:Option<Instant>,
    height_enabled:bool,
    landscape_cover_path:Option<PathBuf>,
    water_colors:bool,
    landscape_revision:u32,
    ground_revision:u64,
    parent_fade_steps:u64,
    // One uninterrupted run of Z6 colour/relief fade steps (start, end].
    pan_fade:Option<(Key,u64,u64)>,
    keys:CandidateIndex,
    sender:mpsc::SyncSender<DecodeRequest>,
    inflight:DecodeWindow,
    decode_visible:HashSet<Key>,
    warm_keys:Vec<Key>,
    warmed:HashMap<Key,DecodedTile>,
    recent_pages:VecDeque<(Key,DecodedTile)>,
    requests_this_frame:u32,
    pages:HashMap<Key,Page>,
    slots:Vec<u32>,
    selected:Vec<Key>,
    view:Option<([[f64;3];3],[f64;2],f64,f64,f64,[u32;2],[f64;3])>,
    max_level:u32,
    view_max:u32,
    target_level:Option<u32>,
    projected_lod:f64,
    version:&'static str,
    selection:LayerSelection,
    layer_candidate:Option<PathBuf>,
    required_pages:usize,
    viewport_pages:usize,
    transitions:[ViewportTransition;GROUPED_LOD_COUNT],
}

impl Terrain {
    pub fn new(device:&wgpu::Device,queue:&wgpu::Queue,data:Catalogue,
               proxy:EventLoopProxy<crate::HostEvent>) -> io::Result<Self> {
        let Catalogue{pages,mut source,max_level,version,selection,layer_candidate,cover_root,..}=data;
        let water_colors=matches!(&source,Source::Packs{water:Some(_),..});
        let texture=|label,width,height,layers,mips,format| device.create_texture(&wgpu::TextureDescriptor{
            label:Some(label),
            size:wgpu::Extent3d{width,height,depth_or_array_layers:layers},
            mip_level_count:mips,sample_count:1,dimension:wgpu::TextureDimension::D2,
            format,usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::COPY_DST,
            view_formats:&[],
        });
        let base=texture("Z0 and ground variants",PAGE_SIZE,PAGE_SIZE,2+ground_art::LAYERS,1,FORMAT);
        ground_art::upload(queue,&base);
        if !selection.exact() || selection.limit()==0 {
            for x in 0..2 {
                let tile=source.read(Key(0,x,0),None,false)?;
                write_texture_layer(queue,&base,0,x,PAGE_SIZE,&tile.pixels);
            }
        }
        let capacity=if version!=VERSION {MAX_PACK_PAGES.min(device.limits().max_texture_array_layers)} else {MAX_PAGES};
        // Amortize GPU tile alignment across 16 pages. Preserve all four
        // border texels and the full page budget in both catalogue formats.
        let atlas=texture("Natural terrain page cache",PAGE_SIZE*4,PAGE_SIZE*4,capacity.div_ceil(16),1,FORMAT);
        let height_enabled=version==COMPACT_VERSION&&selection.limit()>=6;
        let (regional_path,regional_cover)=cover_root.as_ref().filter(|_|height_enabled)
            .and_then(|root|{
                let path=root.join(RegionalCover::FILE_NAME);
                match RegionalCover::open(&path,PAGE_SIZE) {
                    Ok(cover)=>Some((path,cover)),
                    Err(error) if error.kind()==io::ErrorKind::NotFound=>None,
                    Err(error)=>{eprintln!("Regional landscape unavailable at {}: {error}",path.display());None}
                }
            }).unzip();
        let regional_index=regional_cover.as_ref().map(RegionalCover::index);
        let (landscape_cover_path,cover)=cover_root.filter(|_|height_enabled).and_then(|root|{
            CoverPack::FILE_NAMES.into_iter().find_map(|name|{
                let path=root.join(name);
                match CoverPack::open(&path,PAGE_SIZE) {
                    Ok(cover)=>Some((path,cover)),
                    Err(error) if error.kind()==io::ErrorKind::NotFound=>None,
                    Err(error)=>{eprintln!("Landscape cover unavailable at {}: {error}",path.display());None}
                }
            })
        }).map_or((None,None),|(path,cover)|(Some(path),Some(cover)));
        let [width,height]=[2<<max_level,(2<<max_level)-1];
        let table=texture("Natural terrain page indices",width,height,1,1,wgpu::TextureFormat::Rg32Uint);
        let keys=CandidateIndex::new(pages);
        // Only active page tickets and the existing single close-detail ticket enter the channel.
        // All undispatched candidates remain on the UI side and are replaced with each new view.
        let (sender,receiver)=mpsc::sync_channel(DECODE_LANES+1);
        let receiver=Arc::new(Mutex::new(receiver));
        let readers=DecodeReaders{source,cover,regional:regional_cover};
        let mut lanes=1;
        if std::thread::available_parallelism().is_ok_and(|n|n.get()>=DECODE_LANES) {
            let result=readers.parallel_reader(landscape_cover_path.as_deref(),regional_path.as_deref())
                .and_then(|reader|reader.spawn(1,receiver.clone(),proxy.clone(),height_enabled));
            match result {Ok(())=>lanes=DECODE_LANES,Err(e)=>eprintln!("Terrain using one decode lane: {e}")}
        }
        readers.spawn(0,receiver,proxy,height_enabled)?;
        // A regional slot belongs to exactly one resident terrain page.
        // Even fading pages count against capacity. Eviction returns both
        // slots in the same queue order as the invalidation of the page index.
        let regional_capacity=regional_index.as_ref().map_or(0,|index|
            capacity.min(REGIONAL_SLOTS).min(index.len().min(REGIONAL_SLOTS as usize) as u32));
        Ok(Self{base,atlas,table,landscape:None,regional:None,regional_slots:(0..regional_capacity).rev().collect(),
            regional_path,regional_index,regional_wanted:HashSet::new(),regional_failed:HashSet::new(),regional_updated:None,
            height_enabled,landscape_cover_path,water_colors,landscape_revision:0,ground_revision:0,parent_fade_steps:0,pan_fade:None,
            keys,sender,inflight:DecodeWindow::new(lanes),decode_visible:HashSet::new(),requests_this_frame:0,pages:HashMap::new(),
            slots:(0..capacity).rev().collect(),selected:Vec::new(),warm_keys:Vec::new(),warmed:HashMap::new(),recent_pages:VecDeque::new(),
            view:None,max_level,view_max:0,
            target_level:None,projected_lod:0.,version,selection,layer_candidate,required_pages:0,viewport_pages:0,
            transitions:Default::default()})
    }

    pub fn request_detail(&self, index:usize, catalogue:Arc<terrain_detail::Catalogue>) -> bool {
        self.sender.try_send(DecodeRequest::Detail(index,catalogue)).is_ok()
    }

    pub fn views(&self)->[wgpu::TextureView;3] {
        [self.base.create_view(&Default::default()),self.atlas.create_view(&Default::default()),
            self.table.create_view(&Default::default())]
    }

    pub fn enable_landscape(&mut self, device:&wgpu::Device)->Option<[wgpu::TextureView;2]> {
        if !self.height_enabled || self.landscape.is_some() {return None;}
        let create=|label,width,height,layers,format| device.create_texture(&wgpu::TextureDescriptor{
            label:Some(label),
            size:wgpu::Extent3d{width,height,depth_or_array_layers:layers},
            mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,
            format,usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::COPY_DST,
            view_formats:&[],
        });
        let landscape=create("Z3-Z7 elevation and landscape cover",PAGE_SIZE*4,PAGE_SIZE*4,3*self.atlas.depth_or_array_layers(),wgpu::TextureFormat::R8Unorm);
        let slots=(self.regional_slots.len() as u32).max(1);
        let regional=create("Reconstructed regional landscape cover",PAGE_SIZE*REGIONAL_BANKS,PAGE_SIZE,slots,wgpu::TextureFormat::Rgba8Unorm);
        let views=[&landscape,&regional].map(|texture|texture.create_view(&wgpu::TextureViewDescriptor{
            dimension:Some(wgpu::TextureViewDimension::D2Array),..Default::default()}));
        self.landscape=Some(landscape);
        self.regional=Some(regional);
        Some(views)
    }

    pub fn landscape_cover(&self)->bool {self.landscape_cover_path.is_some()}

    // Includes QPK replacement and every page fade step, not just new meshes.
    pub fn ground_revision(&self)->u64 {self.ground_revision}

    pub(crate) fn pan_cap(&self,camera:&Camera,size:[u32;2])->Option<DryGroundCap> {
        let (axes,origin,mpp,blend,pitch,viewport,center)=self.view?;
        if self.exact() || !self.packed() || self.view_max!=MAX_LEVEL || blend!=1.
            || viewport!=size || camera.mpp!=mpp || camera.pitch()!=pitch || camera.blend()!=blend
            || camera.projection(size)!=(axes,origin)
            || self.transitions.iter().any(|t|t.mix!=t.goal)
            || self.selected.iter().any(|key|key.0<=self.view_max
                && self.pages.get(key).is_none_or(|p|p.ready.is_none())) {return None;}
        DryGroundCap::new(camera,size,center)
    }

    pub(crate) fn pan_fade_outside(&self,previous:u64,baked:&DryGroundCap,current:&DryGroundCap)->bool {
        let Some((key,start,end))=self.pan_fade else {return false;};
        start<=previous && previous<end && end==self.ground_revision
            && !baked.intersects(key) && !current.intersects(key)
    }

    pub fn landscape_revision(&self)->u32 {self.landscape_revision}

    pub fn landscape_dependencies(&self, [x,y,columns,step]:[u32;4], output:&mut Vec<(Key,bool)>) {
        let size=16*step;
        // Representative sites can move by one fine longitude cell.
        let margin=f64::from(step)/f64::from(columns);
        let left=f64::from(x)/f64::from(columns)-margin;
        let right=f64::from(x+size)/f64::from(columns)+margin;
        let top=f64::from(y)/98_304.;
        let bottom=f64::from(y+size)/98_304.;
        output.clear();
        let first=if step==1 && !self.exact() {7}else{6};
        for z in first..=if step==1 || self.exact() {7}else{6} {
            let rows=1i32<<z;
            let cols=2*rows;
            let first_row=((top*f64::from(rows)).floor() as i32).clamp(0,rows-1);
            let last_row=((bottom*f64::from(rows)).floor() as i32).clamp(0,rows-1);
            let first_col=(left*f64::from(cols)).floor() as i32;
            let last_col=(right*f64::from(cols)).floor() as i32;
            for row in first_row..=last_row {
                for col in first_col..=last_col.min(first_col+cols-1) {
                    let key=Key(z,col.rem_euclid(cols) as u32,row as u32);
                    output.push((key,self.pages.get(&key).is_some_and(|page|page.landscape_fade.is_some())));
                }
            }
        }
    }

    pub fn reveal_pages(&mut self,pending:&HashSet<Key>,now:Instant) {
        // Build commands for the other pages are in the current frame. Both
        // channels of their page-table fade start on the following frame.
        for (key,page) in &mut self.pages {
            if page.ready.is_none() && !pending.contains(key) {page.ready=Some(now);}
        }
    }

    pub(crate) fn selected_ready(&self) -> bool {
        self.selected.iter().all(|key|key.0>self.view_max || self.pages.get(key).is_some_and(|p|self.selection.exact()||p.fade==255))
            && self.transitions.iter().all(|transition|transition.mix==transition.goal)
    }

    // A parent page only fades in. A bake therefore either sees its final
    // value or excludes its entire footprint. Slot changes still invalidate
    // the bake, and a pan samples only pixels inside that original image.
    pub(crate) fn dry_ground_revision(&self,camera:&Camera,size:[u32;2])->Option<u64> {
        let revision=self.ground_revision.wrapping_sub(self.parent_fade_steps);
        if self.selected_ready() && !self.fading() {return Some(revision);}
        let (axes,origin,mpp,blend,pitch,viewport,center)=self.view?;
        if self.exact() || !self.packed() || self.view_max!=MAX_LEVEL || blend!=1.
            || viewport!=size || camera.mpp!=mpp || camera.pitch()!=pitch || camera.blend()!=blend
            || camera.projection(size)!=(axes,origin)
            || self.transitions.iter().any(|t|t.mix!=t.goal) {return None;}
        let cap=DryGroundCap::new(camera,size,center)?;
        let outside_parent=|key:Key| (1..=5).contains(&key.0)
            && !self.decode_visible.contains(&key) && !cap.intersects(key);
        for &key in &self.selected {
            if self.pages.contains_key(&key) {continue;}
            // Only an identified live prefetch may be missing. Its upload
            // and any slot eviction still advance the dry revision.
            if !outside_parent(key) || !self.inflight.active.iter().any(|t|
                t.key==key && t.kind==DecodeKind::Page && !t.cancelled.load(Ordering::Relaxed)) {
                return None;
            }
        }
        for (&key,page) in &self.pages {
            if page.regional_slot.is_some() {
                let target=if self.regional_wanted.contains(&key) {255} else {0};
                if page.regional_fade!=target {return None;}
            }
            if page.fade==255 && !page.landscape_fade.is_some_and(|fade|fade<255) {continue;}
            if page.ready.is_none() || !outside_parent(key) {return None;}
        }
        Some(revision)
    }

    pub fn status(&self) -> serde_json::Value {
        let resident_by_level=(1..=self.max_level).map(|z|self.pages.keys().filter(|k|k.0==z).count()).collect::<Vec<_>>();
        let wanted_by_level=(1..=self.max_level).map(|z|self.selected.iter().filter(|k|k.0==z).count()).collect::<Vec<_>>();
        let mut status=serde_json::json!({
            "version": self.version,
            "selection": self.selection,
            "layer_candidate": self.layer_candidate,
            "max_level": self.max_level,
            "view_max_level": self.view_max,
            "draw_max_level": self.view_max(),
            "target_level": self.target_level,
            "projected_lod": self.projected_lod,
            "resident_by_level": resident_by_level,
            "wanted_by_level": wanted_by_level,
            "resident_detail_pages": self.pages.len(),
            "pages_waiting_for_landscape": self.pages.values().filter(|page|page.ready.is_none()).count(),
            "wanted_detail_pages": self.selected.len(),
            "required_detail_pages": self.required_pages,
            "viewport_detail_pages": self.viewport_pages,
            "exact_view_over_capacity": self.selection.exact() && self.required_pages>self.selected.len(),
            "selected_ready": self.selected_ready(),
            "detail_capacity": self.atlas.depth_or_array_layers()*16,
            "loading": !self.inflight.active.is_empty(),
            "decode_lanes":self.inflight.lanes,
            "inflight_count":self.inflight.active.len(),
            "hydrology_colors": self.water_colors,
            "landscape_cover": self.landscape_cover(),
            "landscape_cover_path": self.landscape_cover_path,
            "landscape_height_enabled": self.height_enabled,
            "landscape_cover_classified_pages": self.pages.values().filter(|p|p.classified).count(),
            "landscape_regional_path": self.regional_path,
            "landscape_regional_catalogue_pages": self.regional_index.as_ref().map_or(0,|index|index.len()),
            "landscape_regional_resident_pages": self.pages.values().filter(|p|p.regional_slot.is_some()).count(),
            "landscape_regional_wanted_pages": self.regional_wanted.len(),
            "landscape_regional_pages_by_level": ([6,7].map(|level|[self.selected.iter().filter(|key|key.0==level)
                .filter(|key|self.pages.get(key).is_some_and(|page|page.regional_slot.is_some())).count(),
                self.selected.iter().filter(|key|key.0==level).count()])),
            "landscape_regional_texture_bytes": self.regional.as_ref().map_or(0,|texture|
                texture.width()*texture.height()*texture.depth_or_array_layers()*4),
            "landscape_texture_bytes": self.landscape.as_ref().map_or(0,|texture|
                texture.width()*texture.height()*texture.depth_or_array_layers()),
            "texture_payload_bytes": PAGE_SIZE * PAGE_SIZE * (2 + ground_art::LAYERS + 16*self.atlas.depth_or_array_layers()) + 8 * self.table.width() * self.table.height(),
        });
        for (i,transition) in self.transitions.iter().enumerate() {
            let level=GROUPED_LOD_START+i as u32;
            let weight=if self.exact() && self.view_max==level {1.} else {transition.mix};
            status[format!("z{level}_view_weight")]=weight.into();
            status[format!("z{level}_view_pages")]=transition.visible.len().into();
            status[format!("z{level}_view_missing_pages")]=transition.missing.into();
        }
        status
    }

    pub fn max_level(&self)->u32 {self.max_level}
    pub fn view_max(&self)->u32 {
        if self.exact() {return self.view_max;}
        self.transitions.iter().rposition(|transition|transition.mix>0.)
            .map_or(self.view_max.min(GROUPED_LOD_START-1),|index|GROUPED_LOD_START+index as u32)
    }

    pub fn view_demand(&self)->u32 {self.view_max}
    pub fn viewport_mix(&self)->[[f32;4];2] {
        let mut weights=[[-1.;4];2];
        for (index,transition) in self.transitions.iter().enumerate() {
            let level=GROUPED_LOD_START as usize+index;
            weights[level/4][level%4]=transition.mix;
        }
        weights
    }
    pub fn packed(&self)->bool {self.version!=VERSION}
    pub fn exact(&self)->bool {self.selection.exact()}

    pub fn frame_samples(&self,camera:&Camera,size:[u32;2])->serde_json::Value {
        let [left,top]=[0.5,0.5];
        let [right,bottom]=size.map(|n|f64::from(n)-0.5);
        let [x,y]=size.map(|n|f64::from(n/2)+0.5);
        let points=[("center",[x,y]),("north",[x,top]),("east",[right,y]),("south",[x,bottom]),("west",[left,y]),
            ("northwest",[left,top]),("northeast",[right,top]),("southeast",[right,bottom]),("southwest",[left,bottom])];
        let samples=points.map(|(name,pixel)|{
            let sample=camera.vector(pixel,size).map(geographic).map(|ll|{
                let coordinates=ll.map(|n|n as f32);
                let lon=coordinates[0]/360.+0.5;
                let uv=[(lon-lon.floor()).min(0.99999994),(0.5-coordinates[1]/180.).clamp(0.,0.99999994)];
                let target=cell(uv,self.target_level.unwrap_or(0)).0;
                let mut remaining=1.;
                let mut contributors=Vec::new();
                let mut missing=false;
                for z in (1..=self.view_max()).rev() {
                    let (key,q)=cell(uv,z);
                    let coverage=if self.exact() {f32::from(self.pages.contains_key(&key) as u8)}
                        else if let Some(index)=grouped_lod(z) {
                            self.coverage(key,q)*self.transitions[index].mix
                        }
                        else {self.coverage(key,q)};
                    let weight=remaining*coverage;
                    if weight>0. {contributors.push((key,weight));}
                    remaining-=weight;
                    if self.exact() {missing=coverage==0.;break;}
                    if remaining<0.0001 {break;}
                }
                if !missing && remaining>=0.0001 {contributors.push((cell(uv,0).0,remaining));}
                serde_json::json!({"lon_lat":ll,"target":target,"contributors":contributors,"missing_exact_page":missing})
            });
            serde_json::json!({"name":name,"pixel":pixel,"terrain":sample})
        });
        serde_json::json!({"method":"cpu_projection_and_submitted_gpu_page_table","samples":samples})
    }

    fn coverage(&self,key:Key,q:[f32;2])->f32 {
        let Some(page)=self.pages.get(&key) else {return 0.;};
        let fade=f32::from(page.fade)/255.;
        let rim=q.map(|p|p.min(1.-p));
        let [x,y]=q.map(|p|if p>0.5 {1} else {-1});
        let Key(z,column,row)=key;
        let columns=2i32<<z;
        let rows=1i32<<z;
        let readiness=|dx:i32,dy:i32| {
            let column=(column as i32+dx).rem_euclid(columns) as u32;
            let row=(row as i32+dy).clamp(0,rows-1) as u32;
            self.pages.get(&Key(z,column,row)).map_or(0.,|p|f32::from(p.fade)/255.)
        };
        let collar=PAGE_BLEND_COLLAR as f32;
        let [edge_x,edge_y]=[
            if rim[0]<collar {fade.min(readiness(x,0))} else {fade},
            if rim[1]<collar {fade.min(readiness(0,y))} else {fade},
        ];
        let mut corner=edge_x.min(edge_y);
        if rim[0].max(rim[1])<collar {corner=corner.min(readiness(x,y));}
        let [tx,ty]=rim.map(|p|{let t=(p/collar).clamp(0.,1.);t*t*(3.-2.*t)});
        let mix=|a,b,t|a+(b-a)*t;
        mix(mix(corner,edge_y,tx),mix(edge_x,fade,tx),ty)
    }

    pub fn update(&mut self,queue:&wgpu::Queue,camera:&Camera,size:[u32;2],now:Instant) {
        let middle=size.map(|dimension|f64::from(dimension)*0.5);
        let center=camera.vector(middle,size).unwrap_or(camera.axes[2]);
        let (axes,origin)=camera.projection(size);
        let view=(axes,origin,camera.mpp,camera.blend(),camera.pitch(),size,center);
        if self.view!=Some(view) {
            let previous=self.view.as_ref().map(|(..,center)|*center);
            self.view=Some(view);
            let timer=map_timing::timer();
            self.select(camera,center,previous,size,now);
            self.inflight.supersede(|t|match t.kind {
                DecodeKind::Page=>self.selected.contains(&t.key) || self.warm_keys.contains(&t.key),
                DecodeKind::Regional=>self.regional_wanted.contains(&t.key),
            });
            if let Some(start)=timer { map_timing::sample(|end| PerfEvent::Select{
                cpu_ms:map_timing::delta_ms(end,start),center:camera.coordinates(),mpp:camera.mpp,selected:self.selected.len()}); }
        }
        let previous=self.regional_updated.replace(now);
        let regional_step=previous.map_or(0,|then| {
            (now.saturating_duration_since(then).as_secs_f32().min(1./30.)*255./PAGE_FADE_SECONDS)
                .ceil() as u8
        });
        for (&key,page) in &mut self.pages {
            let before=page.index();
            if page.regional_slot.is_some() {
                page.regional_fade=if self.regional_wanted.contains(&key) {
                    page.regional_fade.saturating_add(regional_step)
                } else {page.regional_fade.saturating_sub(regional_step)};
            }
            if let Some(ready)=page.ready {
                let progress=(now.saturating_duration_since(ready).as_secs_f32()/PAGE_FADE_SECONDS).clamp(0.,1.);
                let fade=(progress*255.).round() as u8;
                page.fade=page.fade.max(fade);
                if let Some(previous)=&mut page.landscape_fade {*previous=(*previous).max(fade);}
            }
            let after=page.index();
            if before!=after {
                // Forest selection reads the visible Z6 or Z7 fade. Refresh even when
                // the camera has stopped before the first nonzero fade.
                if key.0>=6 && page.landscape_fade.is_some() {
                    self.landscape_revision=self.landscape_revision.wrapping_add(1);
                }
                self.ground_revision=self.ground_revision.wrapping_add(1);
                // Only the colour and landscape fade bytes of a Z1–Z5
                // parent can be ignored by the scoped dry-ground check.
                let fades=0xffff_u64<<16;
                // A different page, upload, eviction or regional change leaves
                // a revision gap. Never extend the run across such a gap.
                if key.0==6 && (before^after)&!fades==0 {
                    let prior=self.ground_revision.wrapping_sub(1);
                    let start=match self.pan_fade {
                        Some((page,start,end)) if page==key && end==prior=>start,
                        _=>prior,
                    };
                    self.pan_fade=Some((key,start,self.ground_revision));
                }
                if (1..=5).contains(&key.0) && (before^after)&!fades==0 {
                    self.parent_fade_steps=self.parent_fade_steps.wrapping_add(1);
                }
                Self::write_index(&self.table,queue,key,after);
            }
        }
        let exact=self.exact();
        let forest_level=self.view_max();
        for (index,transition) in self.transitions.iter_mut().enumerate() {
            let level=GROUPED_LOD_START+index as u32;
            transition.update(&self.pages,level,!exact && self.view_max>=level,camera.mpp,now);
        }
        if self.view_max()!=forest_level {
            self.landscape_revision=self.landscape_revision.wrapping_add(1);
        }
    }

    pub(crate) fn stream_pages(&mut self,queue:&wgpu::Queue,now:Instant) {
        self.requests_this_frame=0;
        self.request_page(queue,now);
        map_timing::sample(|_| PerfEvent::Readiness{wanted:self.selected.len(),
            missing:self.selected.iter().filter(|k|!self.pages.contains_key(*k)).count(),
            visible_missing:self.selected.iter().filter(|k|self.decode_visible.contains(*k) && !self.pages.contains_key(*k)).count(),
            // A retreating layer can still be blended after its target hits
            // zero. Include its visible cap, even outside the request list.
            blended_missing:self.transitions.iter().filter(|t|t.mix>0.)
                .flat_map(|t|&t.visible).filter(|k|!self.pages.contains_key(*k)).count(),
            inflight:self.inflight.active.first().map(|t|t.key),selected_ready:self.selected_ready()});
    }

    fn request_page(&mut self,queue:&wgpu::Queue,now:Instant) {
        while self.requests_this_frame<GROUPED_LOADS_PER_FRAME {
            let next=self.inflight.next(&self.selected,&self.decode_visible,|key|match self.pages.get(&key) {
                None=>Some(DecodeKind::Page),
                Some(page) if page.landscape_fade.is_some() && page.regional_slot.is_none()
                    && self.regional_wanted.contains(&key) && !self.regional_failed.contains(&key)=>Some(DecodeKind::Regional),
                _=>None,
            }).or_else(||{
                if !self.inflight.active.is_empty() || self.warmed.len()>=WARM_PAGES {return None;}
                self.warm_keys.iter().copied().find(|k|!self.warmed.contains_key(k)
                    && !self.recent_pages.iter().any(|(id,_)|id==k))
                    .map(|key|(key,DecodeKind::Page))
            });
            let Some((key,kind))=next else {break;};
            let cached=if kind==DecodeKind::Page {
                self.warmed.remove(&key).or_else(||self.take_recent(key))
            } else {None};
            if let Some(tile)=cached {
                self.requests_this_frame+=1;
                self.upload_page(queue,key,tile,true);
                continue;
            }
            let ticket=DecodeTicket{key,kind,cancelled:Arc::new(AtomicBool::new(false))};
            let request=match kind {
                DecodeKind::Page=>DecodeRequest::Page(ticket.clone(),now,map_timing::timer()),
                DecodeKind::Regional=>DecodeRequest::Regional(ticket.clone(),map_timing::timer()),
            };
            if self.sender.try_send(request).is_err(){break;}
            self.inflight.active.push(ticket);
            self.requests_this_frame+=1;
        }
    }

    fn select(&mut self,camera:&Camera,center:[f64;3],previous:Option<[f64;3]>,size:[u32;2],now:Instant) {
        self.projected_lod=(LEVEL_ZERO_MPP/camera.mpp).log2();
        let limit=self.max_level.min(self.selection.limit());
        // Decode one octave ahead. The visible curve starts only after its
        // page crosses 1.8 times native spacing, independent of decode order.
        let target=if self.selection.exact() {limit}
            else {((self.projected_lod+1.).floor() as u32).min(limit)};
        self.target_level=Some(target);
        self.selected.clear();
        self.decode_visible.clear();
        let viewport=camera.extent(size,0.);
        let prefetch=camera.extent(size,180.);
        let ahead=previous.map_or(center,|previous| {
            let movement=std::array::from_fn::<_,3,_>(|i|center[i]-previous[i]);
            let distance=dot(movement,movement).sqrt();
            let fraction=(prefetch-viewport).max(0.)/distance.max(1e-8);
            std::array::from_fn(|i|center[i]+movement[i]*fraction.min(3.))
        });
        let exact=self.selection.exact();
        let capacity=16*self.atlas.depth_or_array_layers() as usize;
        // Keep the coarse globe in spare slots while crossing the two adjacent transitions.
        let coarse_pages=((1usize..=COARSE_CACHE_LEVEL as usize).map(|level|2<<(2*level))).sum::<usize>();
        let reserve_coarse=!exact && (COARSE_CACHE_LEVEL..=COARSE_CACHE_LEVEL+1).contains(&target)
            && capacity>=coarse_pages;
        let half_diagonal=f64::from(size[0]).hypot(f64::from(size[1])/camera.pitch().cos())*0.5;
        // Keep a grouped parent ready for a rapid zoom-out. A mip
        // doubles the span, including the ordinary margin, without adding atlas slots.
        let parent_prefetch=if !exact && target>GROUPED_LOD_START {
            camera.extent(size,half_diagonal+360.)
        } else {0.};
        // Spare slots can retain detail through about three outward wheel steps.
        // Visible pages, the ordinary margin and the immediate parent have priority.
        let retreat_prefetch=if !exact && target==MAX_LEVEL {camera.extent(size,half_diagonal*0.85)}else{0.};
        let mut needed=[false;GROUPED_LOD_COUNT];
        let mut inspected=target;
        for (index,transition) in self.transitions.iter_mut().enumerate() {
            let level=GROUPED_LOD_START+index as u32;
            needed[index]=!exact && (target>=level || transition.mix>0.);
            if needed[index] {inspected=inspected.max(level);}
            transition.visible.clear();
        }
        // Equal angular steps have a local width/height ratio of cos(latitude).
        // From 60 degrees the width is at most half the height. Count the
        // padded footprint, not the much wider cap, against the atlas budget.
        let polar_view = (!exact && inspected >= 5 && center[1].abs() >= 60_f64.to_radians().sin()).then(|| {
            let longitude = center[0].atan2(center[2]).to_degrees();
            let latitude = [center[1], center[0].hypot(center[2])];
            (longitude, latitude, viewport.cos())
        });
        let mut near=Vec::new();
        self.viewport_pages=0;
        let caps = CandidateCaps {target,viewport,prefetch,parent:parent_prefetch,retreat:retreat_prefetch,
            reserve_coarse,polar:polar_view.is_some()};
        for tile in self.keys.candidates(inspected,geographic(center),caps) {
            let proximity=dot(center,tile.axis);
            let near_view=proximity>=(prefetch+tile.radius).min(std::f64::consts::PI).cos();
            // Retain previously seen Z2 pages without requesting the far hemisphere.
            let reserved=(reserve_coarse && tile.key.0<=COARSE_CACHE_LEVEL
                    && (tile.key.0==GROUPED_LOD_START || self.pages.contains_key(&tile.key)))
                || (parent_prefetch>0. && tile.key.0<target
                    && proximity>=(parent_prefetch+tile.radius).min(std::f64::consts::PI).cos());
            let retreat_detail=retreat_prefetch>0. && tile.key.0==MAX_LEVEL
                && proximity>=(retreat_prefetch+tile.radius).min(std::f64::consts::PI).cos();
            let prefetch_page = near_view || reserved || retreat_detail;
            let in_view = if let Some((longitude, latitude, min_dot)) = polar_view {
                // A geographic collar adds at most this angular distance to the tile cap.
                let padding = polar_collar(tile.key.0);
                proximity >= (viewport + tile.radius + padding).min(std::f64::consts::PI).cos()
                    && tile.key.intersects_viewport_cap(longitude, latitude, min_dot)
            } else {
                prefetch_page && proximity >= (viewport + tile.radius).min(std::f64::consts::PI).cos()
            };
            if prefetch_page || in_view {
                if in_view {
                    self.decode_visible.insert(tile.key);
                    if let Some(index)=grouped_lod(tile.key.0).filter(|&index|needed[index]) {
                        self.transitions[index].visible.push(tile.key);
                    }
                }
                if tile.key.0<=target {
                    self.viewport_pages+=usize::from(in_view);
                    let priority=if !exact && in_view {5} else if near_view {3}
                        else if target==MAX_LEVEL && tile.key.0+1==target {2}
                        else {u8::from(retreat_detail)};
                    let score=if in_view {proximity}else{dot(ahead,tile.axis)};
                    near.push((tile.key,score,priority));
                } else if (in_view || (near_view && tile.key.0>=5)) && self.pages.contains_key(&tile.key)
                    && grouped_lod(tile.key.0).is_some_and(|index|needed[index]) {
                    // The shared edge fade also samples resident neighbours.
                    near.push((tile.key,proximity,if in_view {4} else {3}));
                }
            }
        }
        // Keep the normal prefetch ring intact. Reserve the wider view in spare slots.
        near.sort_unstable_by(|(a,x,priority),(b,y,other_priority)|
            other_priority.cmp(priority).then_with(||a.0.cmp(&b.0)).then_with(||y.total_cmp(x)));
        self.view_max=target;
        self.required_pages=near.len();
        if let Some(&(Key(overflow,_,_),_,5))=near.get(capacity) {
            // Keep a complete visible level when the viewport itself exceeds the budget.
            self.view_max=overflow.saturating_sub(1);
            near.retain(|&(key,_,_)|key.0<=self.view_max);
        }
        let visible_count=near.iter().take_while(|(_,_,priority)|*priority==5).count().min(capacity);
        self.selected.extend(near.iter().take(visible_count).map(|&(key,_,_)|key));
        // Warm the centre one octave ahead. Never displace an active parent
        // or trigger the first landscape allocation for speculation alone.
        self.warm_keys.clear();
        if !exact && self.packed() && self.view_max>0 && self.view_max<limit {
            let z=self.view_max+1;
            let rows=1i32<<z;
            let [lon,lat]=geographic(center);
            let x=((lon/180.+1.)*f64::from(rows)).floor() as i32;
            let y=(((0.5-lat/180.)*f64::from(rows)).floor() as i32).clamp(0,rows-1);
            for dy in [0,-1,1] {
                if !(0..rows).contains(&(y+dy)) {continue;}
                for dx in [0,-1,1] {
                    let key=Key(z,(x+dx).rem_euclid(2*rows) as u32,(y+dy) as u32);
                    if self.landscape.is_some() && self.selected.len()<capacity
                        && grouped_lod(z).is_some_and(|i|self.transitions[i].mix==0.) {
                        self.decode_visible.remove(&key);
                        self.selected.push(key);
                    } else if !self.pages.contains_key(&key) {
                        self.warm_keys.push(key);
                    }
                }
            }
        }
        for &(key,_,_) in near.iter().skip(visible_count) {
            if self.selected.len()>=capacity {break;}
            if key.0<=self.view_max || !self.selected.contains(&key) {self.selected.push(key);}
        }
        self.warmed.retain(|key,_|self.selected.contains(key) || self.warm_keys.contains(key));
        self.regional_wanted.clear();
        if let Some(index)=self.regional_index.as_ref().filter(|_|camera.mpp<=REGIONAL_PREFETCH_MPP || exact) {
            self.regional_wanted.extend(self.selected.iter().copied()
                .filter(|key|key.0<=self.view_max && index.contains_key(key) && !self.regional_failed.contains(key))
                .take(REGIONAL_SLOTS as usize));
        }
        for key in &self.selected {
            if let Some(page)=self.pages.get_mut(key){page.used=now;}
        }
    }

    fn write_index(table:&wgpu::Texture,queue:&wgpu::Queue,key:Key,value:u64) {
        queue.write_texture(wgpu::TexelCopyTextureInfo{texture:table,mip_level:0,
            origin:key.texel(),aspect:wgpu::TextureAspect::All},&value.to_le_bytes(),
            wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:None,rows_per_image:None},
            wgpu::Extent3d{width:1,height:1,depth_or_array_layers:1});
    }

    pub fn complete(&mut self,queue:&wgpu::Queue,completion:Completion) -> io::Result<()> {
        if !self.inflight.finish(&completion.ticket){return Ok(());}
        let key=completion.key;
        if self.selected.contains(&key) {
            self.upload_page(queue,key,completion.result?,false);
        } else if self.warm_keys.contains(&key) && self.warmed.len()<WARM_PAGES {
            match completion.result {
                Ok(tile)=>{self.warmed.insert(key,tile);}
                Err(error)=>{
                    self.warm_keys.retain(|&k|k!=key);
                    eprintln!("Terrain prefetch {key:?}: {error}");
                }
            }
        }
        if !self.exact() && self.view_max>=GROUPED_LOD_START && self.requests_this_frame<GROUPED_LOADS_PER_FRAME {
            self.request_page(queue,Instant::now());
        }
        Ok(())
    }

    fn take_recent(&mut self,key:Key)->Option<DecodedTile> {
        let index=self.recent_pages.iter().position(|(id,_)|*id==key)?;
        self.recent_pages.remove(index).map(|(_,page)|page)
    }

    fn upload_page(&mut self,queue:&wgpu::Queue,key:Key,tile:DecodedTile,cached:bool) {
        let slot=if let Some(slot)=self.slots.pop(){slot}else {
            // At close scales leave room for reversing a pan through detailed pages.
            let keep=if self.view_max<=COARSE_CACHE_LEVEL+1 {COARSE_CACHE_LEVEL}else{GROUPED_LOD_START};
            let Some((&key,_))=self.pages.iter().filter(|(key,_)|!self.selected.contains(key))
                .min_by_key(|(key,page)|(key.0<=keep,page.used)) else {return;};
            let page=self.pages.remove(&key).unwrap();
            if let Some(slot)=page.regional_slot {self.regional_slots.push(slot);}
            if page.landscape_fade.is_some() {self.landscape_revision=self.landscape_revision.wrapping_add(1);}
            self.ground_revision=self.ground_revision.wrapping_add(1);
            Self::write_index(&self.table,queue,key,0);
            page.slot
        };
        let origin=wgpu::Origin3d{x:slot%4*PAGE_SIZE,y:slot/4%4*PAGE_SIZE,z:slot/16};
        queue.write_texture(
            wgpu::TexelCopyTextureInfo{texture:&self.atlas,mip_level:0,origin,aspect:wgpu::TextureAspect::All},
            &tile.pixels,wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(PAGE_SIZE*4),rows_per_image:None},
            wgpu::Extent3d{width:PAGE_SIZE,height:PAGE_SIZE,depth_or_array_layers:1},
        );
        let landscape_fade=tile.landscape.as_ref().zip(self.landscape.as_ref()).map(|(pixels,texture)|{
            self.landscape_revision=self.landscape_revision.wrapping_add(1);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo{texture,mip_level:0,
                    origin:wgpu::Origin3d{z:3*origin.z,..origin},aspect:wgpu::TextureAspect::All},
                pixels,wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(PAGE_SIZE),rows_per_image:Some(PAGE_SIZE)},
                wgpu::Extent3d{width:PAGE_SIZE,height:PAGE_SIZE,depth_or_array_layers:3},
            );
            1 // Available to instance builds while the surface fade is still zero.
        });
        let now=Instant::now();
        // A preloaded parent is already covered by the continuous LOD blend.
        // Keep the vegetation readiness barrier for the two finest levels.
        let ready=(key.0<6 || landscape_fade.is_none() || self.exact()).then_some(now);
        let hidden=grouped_lod(key.0).is_some_and(|i|self.transitions[i].mix==0.);
        let preloaded=cached || key.0>self.view_max;
        let fade=if self.exact() || (preloaded && hidden && ready.is_some()) {255} else {0};
        let landscape_fade=landscape_fade.map(|initial|fade.max(initial));
        let page=Page{slot,regional_slot:None,regional_fade:0,ready,used:now,fade,landscape_fade,classified:tile.classified};
        self.ground_revision=self.ground_revision.wrapping_add(1);
        Self::write_index(&self.table,queue,key,page.index());
        self.pages.insert(key,page);
        if !self.exact() && self.packed() {
            if self.recent_pages.len()==RECENT_PAGES {self.recent_pages.pop_front();}
            self.recent_pages.push_back((key,tile));
        }
    }

    pub fn complete_regional(&mut self,queue:&wgpu::Queue,ticket:DecodeTicket,result:io::Result<Vec<u8>>) -> io::Result<()> {
        let key=ticket.key;
        if !self.inflight.finish(&ticket) || !self.regional_wanted.contains(&key){return Ok(());}
        match result {
            Ok(pixels)=>self.upload_regional(queue,key,&pixels),
            Err(error)=>{
                self.regional_failed.insert(key);
                self.regional_wanted.remove(&key);
                self.view=None;
                return Err(error);
            }
        }
        if !self.exact(){self.request_page(queue,Instant::now());}
        Ok(())
    }

    fn upload_regional(&mut self,queue:&wgpu::Queue,key:Key,pixels:&[u8]) {
        let exact=self.exact();
        let Some(texture)=&self.regional else {return;};
        if !self.pages.contains_key(&key){return;}
        let slot=if let Some(slot)=self.regional_slots.pop(){slot}else{
            // A regional page can retire while its terrain page remains resident.
            let Some((&old,_))=self.pages.iter().filter(|(key,page)|
                page.regional_slot.is_some() && page.regional_fade==0 && !self.regional_wanted.contains(key))
                .min_by_key(|(key,page)|(page.used,key.0,key.1,key.2)) else {return;};
            let page=self.pages.get_mut(&old).unwrap();
            let slot=page.regional_slot.take().unwrap();
            self.ground_revision=self.ground_revision.wrapping_add(1);
            Self::write_index(&self.table,queue,old,page.index());
            slot
        };
        let width=PAGE_SIZE*REGIONAL_BANKS;
        queue.write_texture(wgpu::TexelCopyTextureInfo{texture,mip_level:0,
            origin:wgpu::Origin3d{x:0,y:0,z:slot},aspect:wgpu::TextureAspect::All},
            pixels,wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(4*width),rows_per_image:None},
            wgpu::Extent3d{width,height:PAGE_SIZE,depth_or_array_layers:1});
        let page=self.pages.get_mut(&key).unwrap();
        page.regional_slot=Some(slot);
        page.regional_fade=if exact {255} else {0};
        self.ground_revision=self.ground_revision.wrapping_add(1);
        Self::write_index(&self.table,queue,key,page.index());
        self.landscape_revision=self.landscape_revision.wrapping_add(1);
    }

    pub fn fading(&self)->bool {
        // Three synchronous cache hits can exhaust the budget without a
        // worker completion or a fade to wake the paused event loop.
        (self.requests_this_frame>=GROUPED_LOADS_PER_FRAME && self.inflight.active.is_empty()
            && self.selected.iter().any(|k|!self.pages.contains_key(k)))
            || self.transitions.iter().any(|transition|transition.mix!=transition.goal)
            || self.pages.iter().any(|(key,page)|page.fade<255 || page.landscape_fade.is_some_and(|fade|fade<255)
                || page.regional_slot.is_some() && page.regional_fade!=if self.regional_wanted.contains(key) {255} else {0})
    }
}

fn cell(uv:[f32;2],z:u32)->(Key,[f32;2]) {
    let [x,y]=[uv[0]*(2u32<<z) as f32,uv[1]*(1u32<<z) as f32];
    (Key(z,x as u32,y as u32),[x.fract(),y.fract()])
}

#[cfg(test)]
mod indexed_selection_tests {
    use super::*;

    fn grid(levels:std::ops::RangeInclusive<u32>) -> CandidateIndex {
        let mut pages = Vec::new();
        for z in levels.filter(|&z| z != 0) {
            for y in 0..1<<z {
                for x in 0..2<<z { pages.push(Key(z,x,y)); }
            }
        }
        CandidateIndex::new(pages)
    }

    // Independent reference: classify using the original full-scan predicates, not reach().
    // Keeping the complete ordered list + flags checks admission, tie order, and the values
    // that govern priorities, transitioning resident pages, viewport counts and overflow.
    fn accepted<'a>(tiles:impl Iterator<Item=&'a Visible>, center:[f64;3], c:CandidateCaps)
        -> Vec<(Key,[bool;4])> {
        let ll = geographic(center);
        tiles.filter_map(|tile| {
            let z = tile.key.0;
            let dot = dot(center,tile.axis);
            let within = |angle:f64| dot >= (angle+tile.radius).min(std::f64::consts::PI).cos();
            let near = within(c.prefetch);
            let reserved = (c.reserve_coarse && z<=COARSE_CACHE_LEVEL)
                || (c.parent>0. && z<c.target && within(c.parent));
            let retreat = c.retreat>0. && z==MAX_LEVEL && within(c.retreat);
            let prefetch = near || reserved || retreat;
            let visible = if c.polar {
                let pad = std::f64::consts::PI / f64::from(1<<z)
                    * PAGE_BLEND_COLLAR * std::f64::consts::SQRT_2;
                within(c.viewport+pad) && tile.key.intersects_viewport_cap(
                    ll[0], [center[1],center[0].hypot(center[2])],c.viewport.cos())
            } else { prefetch && within(c.viewport) };
            (prefetch || visible).then_some((tile.key,[near,reserved,retreat,visible]))
        }).collect()
    }

    fn compare(index:&CandidateIndex, inspected:u32, ll:[f64;2], c:CandidateCaps) {
        let center = frame(ll)[2];
        let before = accepted(index.tiles.iter().take_while(|t| t.key.0<=inspected),center,c);
        let after = accepted(index.candidates(inspected,geographic(center),c),center,c);
        assert_eq!(before,after,"ll={ll:?}, inspected={inspected}, target={}",c.target);
    }

    #[test]
    fn indexed_selection_matches_full_scan_at_seams_poles_and_transitions() {
        let index = grid(1..=MAX_LEVEL);
        let near = CandidateCaps {target:7,viewport:0.007,prefetch:0.010,parent:0.032,
            retreat:0.023,reserve_coarse:false,polar:false};
        for ll in [[69.2,34.5],[-47.9,-15.8],[13.4,52.5],[0.,0.],[180.,0.],[-180.,60.],
            [179.99,80.],[-179.99,-80.],[45.,89.99],[-135.,-90.],[0.,90.],[0.703125,0.703125]] {
            let polar = ll[1] >= 80. || ll[1] <= -80.;
            compare(&index,7,ll,CandidateCaps {polar,..near});
            // Inspect fading descendants above target; reserve whole low layers.
            compare(&index,7,ll,CandidateCaps {target:3,viewport:0.07,prefetch:0.10,parent:0.2,
                retreat:0.,reserve_coarse:true,polar});
            compare(&index,7,ll,CandidateCaps {viewport:1.52,prefetch:1.58,parent:2.2,
                retreat:2.4,polar,..near});
            compare(&index,4,ll,CandidateCaps {target:4,retreat:0.,..near});
        }
    }

    #[test]
    fn indexed_selection_handles_exact_missing_parents_and_small_windows() {
        let index = grid(7..=7);
        let c = CandidateCaps {target:7,viewport:0.006,prefetch:0.009,parent:0.,
            retreat:0.,reserve_coarse:false,polar:false};
        for ll in [[69.,34.],[-47.,-15.],[13.,52.],[-179.999,0.],[179.999,0.],[80.,89.99]] {
            compare(&index,7,ll,c);
            compare(&index,6,ll,c);
        }
        assert!(index.candidates(7,[69.,34.],c).count()<64, "local exact Z7 must not scan 32768 cells");
        compare(&grid(0..=0),0,[0.,0.],CandidateCaps{target:0,..c});
    }
}

#[cfg(test)]
mod decode_queue_tests {
    use super::*;
    fn ticket(key:Key,kind:DecodeKind)->DecodeTicket {
        DecodeTicket{key,kind,cancelled:Arc::new(AtomicBool::new(false))}
    }
    #[test]
    fn terrain_queue_visible_first_bounded_and_one_prefetch() {
        let [p,a,b,q]=[Key(5,0,0),Key(5,1,0),Key(5,2,0),Key(5,3,0)];
        // Deliberately put prefetch first: exact-layer selection may do this.
        let selected=[p,a,b,q]; let visible=HashSet::from([a,b]);
        let mut win=DecodeWindow::new(2);
        let next=|win:&DecodeWindow|win.next(&selected,&visible,|_|Some(DecodeKind::Page)).map(|r|r.0);
        assert_eq!(next(&win),Some(a));
        let first=ticket(a,DecodeKind::Page); win.active.push(first.clone());
        assert_eq!(next(&win),Some(b));
        let second=ticket(b,DecodeKind::Regional);win.active.push(second.clone());
        assert_eq!(next(&win),None);
        assert!(win.finish(&second));assert!(win.finish(&first));
        let outside=HashSet::new();
        assert_eq!(win.next(&selected,&outside,|_|Some(DecodeKind::Page)).map(|x|x.0),Some(p));
        win.active.push(ticket(p,DecodeKind::Page));
        assert!(win.next(&selected,&outside,|_|Some(DecodeKind::Page)).is_none());
        // Panning exposes a different visible key even with one speculative ticket running.
        assert_eq!(next(&win),Some(a));
    }
    #[test]
    fn terrain_queue_old_errors_and_duplicate_completions_do_not_claim_current_slots() {
        let k=Key(7,88,6);let other=Key(7,1,2);let mut win=DecodeWindow::new(2);
        let old=ticket(k,DecodeKind::Regional);let kept=ticket(other,DecodeKind::Page);
        win.active.extend([old.clone(),kept.clone()]);
        win.supersede(|t|t.key==other);
        win.supersede(|_|true); // Even returning to the same view does not revive the obsolete ticket.
        assert!(!win.finish(&old)); assert_eq!(win.active.len(),1);
        let replacement=ticket(k,DecodeKind::Regional);win.active.push(replacement.clone());
        assert!(!win.finish(&old)); assert_eq!(win.active.len(),2);
        assert!(win.finish(&kept));assert!(win.finish(&replacement));assert!(win.active.is_empty());
    }
    #[test]
    fn terrain_queue_single_lane_fallback_never_issues_a_second_request() {
        let k=Key(4,1,1);let other=Key(4,2,2);let mut win=DecodeWindow::new(1);
        win.active.push(ticket(k,DecodeKind::Regional));
        assert!(win.next(&[other],&HashSet::from([other]),|_|Some(DecodeKind::Page)).is_none());
    }
}
