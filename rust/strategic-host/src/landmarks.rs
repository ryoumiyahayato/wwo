use crate::{camera::{self, Camera}, world::{Place, World}};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Quat, Vec3};
use serde::Deserialize;
use std::{collections::BTreeMap, io, path::Path};
use wwo_map_lab::transport::models::{self as transport_models, ModelLod, TransportModel};

const R40_MODELS: &[u8] = include_bytes!("../../../assets/settlements/urban_landscape_r40.glb");
const R40_MODULES: &[&str] = &[
    "civic_hall", "london_gabled", "london_terrace", "paris_corner", "paris_mansard",
    "quay_platform", "sawtooth_workshop", "warehouse",
];

pub(crate) struct RegionalSource {
    pub center: [f64; 2],
    pub radius_km: f64,
    pub bytes: &'static [u8],
}

pub(crate) const SHARDS: &[RegionalSource] = &[
    RegionalSource { center: [2.3522, 48.8566], radius_km: 550., bytes: include_bytes!("../../../data/local/paris_northern_france_1900.json") },
    RegionalSource { center: [-0.1246, 51.5007], radius_km: 15., bytes: include_bytes!("../../../data/local/london_westminster_1900.json") },
    RegionalSource { center: [13.388, 52.5219], radius_km: 20., bytes: include_bytes!("../../../data/local/berlin_transport_1900.json") },
    RegionalSource { center: [31.1316, 29.9761], radius_km: 20., bytes: include_bytes!("../../../data/local/giza_pyramids_1900.json") },
];
const BEIJING_LANDMARKS: &[u8] = include_bytes!("../../../data/local/beijing_forbidden_city_1900.json");
const GLOBAL_CITY_LANDMARKS: &[u8] = include_bytes!("../../../data/local/global_city_landmarks_1900.json");
pub(crate) const MISSISSIPPI: RegionalSource = RegionalSource {
    center: [-90., 34.4], radius_km: 550., bytes: include_bytes!("../../../data/local/mississippi_steamboat_1900.json")
};

macro_rules! model {
    ($name:literal, $file:literal, $symbol:literal) => {
        Asset {
            name: $name, symbol: $symbol, site: None,
            path: concat!("res://assets/landmarks/", $file),
            mesh: LandmarkMesh::Glb(include_bytes!(concat!("../../../assets/landmarks/", $file))),
        }
    };
}

macro_rules! procedural {
    ($builder:ident, $name:literal, $symbol:literal) => {
        Asset {
            name: $name, symbol: $symbol, site: None,
            path: concat!("procedural:", stringify!($builder), "_1900"),
            mesh: LandmarkMesh::Original(crate::capital_landmarks::$builder),
        }
    };
}

// Dimensions are the authored metre envelopes (width, depth, height).
// The matching exclusion polygons in protected-places.json use the same axes.
macro_rules! wonder {
    ($builder:ident, $en:literal, $zh:literal, $symbol:literal, $anchor:expr, $size:expr, $heading:expr) => {
        Asset {
            site: Some(Site {
                id: concat!("landmark:", stringify!($builder), "_1900"), name_zh: $zh,
                anchor: $anchor, size: $size, heading: $heading,
            }),
            ..procedural!($builder, $en, $symbol)
        }
    };
}

static ASSETS: &[Asset] = &[
    model!("Eiffel Tower", "eiffel_tower_1900.glb", "eiffel"),
    model!("Gare du Nord", "gare_du_nord_r41.glb", "station"),
    model!("Pont d’Iéna", "pont_iena_r41.glb", "bridge"),
    model!("Westminster Clock Tower", "westminster_clock_tower_1900.glb", "clock_tower"),
    model!("Westminster Bridge", "westminster_bridge_r41.glb", "bridge"),
    model!("Friedrichstraße station", "friedrichstrasse_1882_r41.glb", "station"),
    model!("Giza pyramids", "giza_pyramids_1900.glb", "pyramids"),
    procedural!(forbidden_city, "Forbidden City", "government"),
    procedural!(statue_of_liberty, "Statue of Liberty", "monument"),
    procedural!(ivan_bell_tower, "Ivan the Great Bell Tower", "clock_tower"),
    procedural!(winter_palace_south_front, "Winter Palace (Palace Square front)", "government"),
    procedural!(hagia_sophia, "Hagia Sophia", "religious"),
    procedural!(longhua_pagoda, "Longhua Pagoda", "religious"),
    procedural!(fujimi_yagura, "Fujimi-yagura", "government"),
    procedural!(victoria_terminus, "Victoria Terminus", "station"),
    procedural!(muhammad_ali_mosque, "Mosque of Muhammad Ali", "religious"),
    procedural!(candelaria_church, "Church of Our Lady of Candelária", "religious"),
    wonder!(shanhai_pass, "Shanhai Pass (East Gate)", "山海关镇东楼", "government",
        [119.75412, 40.00943], [44., 96., 25.], 3.),
    wonder!(hall_of_prayer, "Hall of Prayer for Good Harvests", "天坛祈年殿", "religious",
        [116.40662, 39.88225], [92., 92., 39.], 0.),
    wonder!(taj_mahal, "Taj Mahal", "泰姬陵", "religious",
        [78.04214, 27.17510], [82., 82., 74.], 0.),
    wonder!(angkor_wat, "Angkor Wat (central sanctuary)", "吴哥窟中央寺院", "religious",
        [103.8670, 13.4125], [195., 220., 65.], 0.),
    wonder!(himeji_keep, "Himeji Castle (main keep)", "姬路城大天守", "government",
        [134.69346, 34.83942], [44., 38., 47.], 8.),
    wonder!(kiyomizu_dera, "Kiyomizu-dera (main hall and stage)", "清水寺本堂与舞台", "religious",
        [135.7850, 34.99486], [64., 55., 36.], -12.),
    wonder!(blue_mosque, "Sultan Ahmed Mosque", "苏丹艾哈迈德清真寺", "religious",
        [28.97683, 41.00564], [96., 155., 66.], 40.),
    wonder!(dome_of_the_rock, "Dome of the Rock", "圆顶清真寺", "religious",
        [35.23543, 31.77809], [57., 57., 36.], 0.),
    wonder!(chakri_hall, "Grand Palace (Chakri Maha Prasat)", "曼谷大皇宫节基殿", "government",
        [100.49131, 13.75006], [92., 42., 48.], 0.),
    wonder!(colosseum, "Colosseum", "罗马斗兽场", "monument",
        [12.49223, 41.89021], [189., 157., 49.], -36.),
    wonder!(st_peters, "Saint Peter’s Basilica", "圣彼得大教堂", "religious",
        [12.45433, 41.90215], [216., 152., 137.], -1.),
    wonder!(parthenon, "Parthenon", "帕特农神庙", "religious",
        [23.72671, 37.97153], [70., 32., 15.], 12.),
    wonder!(arc_de_triomphe, "Arc de Triomphe", "巴黎凯旋门", "monument",
        [2.29503, 48.87378], [45., 24., 50.], 58.),
    wonder!(notre_dame, "Notre-Dame de Paris", "巴黎圣母院", "religious",
        [2.34949, 48.85298], [132., 52., 97.], -26.),
    wonder!(brandenburg_gate, "Brandenburg Gate", "勃兰登堡门", "monument",
        [13.37770, 52.51628], [67., 22., 26.], 79.),
    wonder!(st_basils, "Saint Basil’s Cathedral", "圣瓦西里大教堂", "religious",
        [37.62305, 55.75252], [67., 55., 66.], 18.),
    wonder!(schoenbrunn, "Schönbrunn Palace", "美泉宫", "government",
        [16.31223, 48.18452], [184., 78., 33.], 10.),
    wonder!(madrid_palace, "Royal Palace of Madrid", "马德里皇宫", "government",
        [-3.71432, 40.41795], [140., 140., 36.], 1.),
    wonder!(prague_palace, "Prague Castle (Old Royal Palace)", "布拉格城堡旧王宫", "government",
        [14.40106, 50.09055], [88., 54., 33.], -9.),
    wonder!(belem_tower, "Tower of Belém", "贝伦塔", "monument",
        [-9.215939, 38.69161], [24., 30., 31.], 10.),
    wonder!(great_sphinx, "Great Sphinx of Giza", "吉萨狮身人面像", "monument",
        [31.13758, 29.97530], [74., 21., 20.], 0.),
    wonder!(karnak_hall, "Karnak (Great Hypostyle Hall)", "卡纳克神庙大柱厅", "religious",
        [32.65790, 25.71859], [105., 54., 24.], -63.),
    wonder!(port_said_light, "Port Said Lighthouse", "塞得港灯塔", "monument",
        [32.31330, 31.26409], [14., 14., 56.], 0.),
    wonder!(cape_castle, "Castle of Good Hope", "好望堡", "government",
        [18.42896, -33.92589], [205., 194., 15.], -4.),
    wonder!(koutoubia, "Koutoubia Mosque (minaret)", "库图比亚清真寺宣礼塔", "religious",
        [-7.99346, 31.62413], [15., 15., 77.], 28.),
    wonder!(us_capitol, "United States Capitol", "美国国会大厦", "government",
        [-77.00905, 38.88983], [108., 229., 89.], 0.),
    wonder!(washington_monument, "Washington Monument", "华盛顿纪念碑", "monument",
        [-77.03528, 38.88947], [17., 17., 169.3], 0.),
    wonder!(mexico_cathedral, "Mexico City Metropolitan Cathedral", "墨西哥城大都会主教座堂", "religious",
        [-99.13305, 19.43439], [65., 112., 68.], -6.),
    wonder!(qorikancha, "Qorikancha and Santo Domingo", "库斯科太阳神殿遗址", "religious",
        [-71.97424, -13.52018], [61., 74., 32.], -25.),
    wonder!(casa_rosada, "Casa Rosada", "布宜诺斯艾利斯玫瑰宫", "government",
        [-58.37026, -34.60805], [125., 103., 32.], 84.),
    wonder!(sydney_hall, "Sydney Town Hall", "悉尼市政厅", "government",
        [151.20691, -33.87353], [98., 56., 57.], 2.),
    wonder!(melbourne_exhibition, "Royal Exhibition Building", "墨尔本皇家展览馆", "monument",
        [144.97178, -37.80482], [151., 96., 68.], 8.),
];

enum LandmarkMesh {
    Glb(&'static [u8]),
    Original(fn() -> ModelMesh),
}

struct Site {
    id: &'static str,
    name_zh: &'static str,
    anchor: [f64; 2],
    size: [f64; 3],
    heading: f64,
}

struct Asset {
    site: Option<Site>,
    name: &'static str,
    symbol: &'static str,
    path: &'static str,
    mesh: LandmarkMesh,
}

#[derive(Deserialize)]
struct Shard {
    metadata: Metadata,
    evidence_catalog: EvidenceCatalog,
}
#[derive(Deserialize)]
struct EvidenceCatalog { facts: Vec<Evidence> }
#[derive(Deserialize)]
struct Evidence { value: serde_json::Value }
#[derive(Deserialize)]
struct Metadata { landmark_visuals: Vec<Landmark> }
#[derive(Deserialize)]
struct Point { coordinates: [f64; 2] }

#[derive(Deserialize)]
struct TransportPlace {
    id: String,
    display_name: String,
    transport_symbol: String,
    geometry: Point,
    valid_from: String,
    valid_to: String,
    max_mpp: f64,
    rank: u32,
}

#[derive(Deserialize)]
struct Landmark {
    id: String,
    display_name: String,
    geometry: Point,
    valid_from: String,
    valid_to: String,
    model_path: String,
    model_height_m: f64,
    model_base_width_m: f64,
    model_footprint_m: Option<[f64; 2]>,
    model_heading_degrees: f64,
    model_max_mpp: f64,
    model_admission_mpp: Option<f64>,
    model_lod_switch_mpp: Option<f64>,
    display_lon_lat: Option<[f64; 2]>,
    #[serde(default)]
    model_ground_datum_m: f64,
    symbol_max_mpp: f64,
    rank: u32,
}

impl Site {
    fn landmark(&self, path: &str) -> Landmark {
        let [w, d, h] = self.size;
        Landmark {
            id: self.id.into(), display_name: self.name_zh.into(),
            geometry: Point { coordinates: self.anchor }, display_lon_lat: None,
            valid_from: "1900-01-01".into(), valid_to: "1901-01-01".into(),
            model_path: path.into(), model_height_m: h, model_base_width_m: w.max(d),
            model_footprint_m: Some([w, d]), model_heading_degrees: self.heading,
            model_ground_datum_m: 0., model_max_mpp: 18., model_admission_mpp: None,
            model_lod_switch_mpp: None, symbol_max_mpp: 220., rank: 1,
        }
    }
}

#[derive(Deserialize)]
struct Settlement {
    id: String,
    display_name: String,
    geometry: Point,
    valid_from: String,
    valid_to: String,
    miniature_layout: SettlementLayout,
}

#[derive(Deserialize)]
struct SettlementLayout {
    max_mpp: f64,
    lod_switch_mpp: f64,
    placements: Vec<SettlementPlacement>,
}

#[derive(Deserialize)]
struct SettlementPlacement {
    module: String,
    offset_m: [f64; 2],
    reference_anchor_lon_lat: Option<[f64; 2]>,
    heading_degrees: f64,
    scale: [f64; 3],
}

struct CityModel {
    module: usize,
    anchor: [f64; 2],
    heading: f64,
    scale: [f64; 3],
}

struct CityLayout {
    center: [f64; 2],
    search_mpp: f64,
    from: String,
    to: String,
    max_mpp: f64,
    lod_mpp: f64,
    models: Vec<CityModel>,
}

pub struct Landmarks {
    landmarks: Vec<(usize, usize, Landmark)>,
    cities: BTreeMap<usize, CityLayout>,
    city_bounds: Vec<[ModelBounds; 2]>,
}

pub(crate) type ModelBounds = ([f64; 3], [f64; 3]);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct FootprintModel {
    horizontal_axes: [f32; 4],
    origin: [f32; 3],
    dimensions: [f32; 3],
}

impl FootprintModel {
    pub(crate) fn new([east,south]: [f64; 2], heading: f64, dimensions: [f64; 3], foundation: f32) -> Self {
        let dimensions=dimensions.map(|value|value as f32);
        let (sin, cos) = (heading.to_radians() as f32).sin_cos();
        Self {
            horizontal_axes: [cos * dimensions[0], -sin * dimensions[0],
                sin * dimensions[2], cos * dimensions[2]],
            origin: [east as f32, foundation, south as f32],
            dimensions,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Lod { Single, Far, Near }

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum ModelAsset { Landmark(usize), City(usize), CityKit(usize,usize), CityPage(u64,usize), Park(usize), Transport(TransportModel, ModelLod) }

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ModelKey { asset: ModelAsset, lod: Lod }

pub(crate) const GIZA: &str = "landmark:giza_pyramids_1900";
// One immutable, single-LOD GLB. Store only its triangle centres at the
// normal mesh decode, never a camera projection or a second copy of the mesh.
static GIZA_FACES: std::sync::OnceLock<Box<[Vec3]>> = std::sync::OnceLock::new();

impl ModelKey {
    fn giza(self) -> bool {
        matches!(self.asset, ModelAsset::Landmark(i)
            if self.lod==Lod::Single && ASSETS[i].path=="res://assets/landmarks/giza_pyramids_1900.glb")
    }

    pub fn transport(model: TransportModel, lod: ModelLod) -> Self {
        Self { asset: ModelAsset::Transport(model, lod), lod: match lod {
            ModelLod::Near => Lod::Near,
            ModelLod::Far => Lod::Far,
        }}
    }

    pub fn model(self) -> &'static str {
        match self.asset {
            ModelAsset::Landmark(asset) => ASSETS[asset].name,
            ModelAsset::City(module) => R40_MODULES[module],
            ModelAsset::CityKit(_,role) => crate::city_kit::ROLES[role],
            ModelAsset::CityPage(..) => "City block page",
            ModelAsset::Park(_) => "Park trees",
            ModelAsset::Transport(model, _) => model.id(),
        }
    }

    pub fn is_city(self) -> bool {
        matches!(self.asset, ModelAsset::City(_) | ModelAsset::CityKit(..) | ModelAsset::CityPage(..))
    }
    pub(crate) fn is_landmark(self) -> bool { matches!(self.asset, ModelAsset::Landmark(_)) }
    pub fn city_page(revision:u64,index:usize)->Self {
        Self {asset:ModelAsset::CityPage(revision,index),lod:Lod::Far}
    }
    pub(crate) fn is_city_page(self) -> bool {
        matches!(self.asset, ModelAsset::CityPage(..))
    }
    pub(crate) fn city_detail(kit: Option<usize>, role: usize) -> Self {
        let asset = kit.map_or(ModelAsset::City(role+1), |kit| ModelAsset::CityKit(kit,role));
        Self { asset, lod: Lod::Near }
    }
    pub(crate) fn park(site:usize)->Self {
        Self {asset:ModelAsset::Park(site),lod:Lod::Single}
    }
    pub fn is_transport(self) -> bool { matches!(self.asset, ModelAsset::Transport(..)) }
    pub fn clips_at_waterline(self) -> bool {
        matches!(self.asset, ModelAsset::Transport(
            TransportModel::PassengerSteamship | TransportModel::CargoSteamship
            | TransportModel::CoastalPaddleSteamer, _
        ))
    }

    pub fn lod(self) -> &'static str {
        match self.lod { Lod::Single => "Single", Lod::Far => "Far", Lod::Near => "Near" }
    }
}

pub struct VisibleModel {
    pub model_scale: [f32;3],
    pub key: ModelKey,
    pub place: Option<usize>,
    pub screen_bounds: [f32; 4],
    pub clip_from_model: [[f32; 4]; 4],
    pub lod_range: [f32; 2],
    pub alternate: Option<(ModelKey, f32)>,
    pub city_page: Option<crate::city_models::CityDraw>,
}

impl VisibleModel {
    pub(crate) fn pyramid_tips(&self, size: [u32;2]) -> Option<crate::ui::LandmarkTips> {
        if !self.key.giza() { return None; }
        let [w,h]=size.map(|n|n as f32);
        let [x,y,a,b]=self.screen_bounds;
        if x<0. || y<0. || x+a>w || y+b>h { return None; }
        let matrix=Mat4::from_cols_array_2d(&self.clip_from_model);
        let points=GIZA_FACES.get()?.iter().map(|&point| {
            let p=matrix.transform_point3(point);
            [(1.+p.x)*w*0.5,(1.-p.y)*h*0.5]
        });
        // These points are already inside individual faces. Moving them
        // toward the centre of all three pyramids could land on empty sand.
        crate::ui::LandmarkTips::projected(points,self.screen_bounds,0.)
    }
}

impl Landmarks {
    pub fn install(world: &mut World, ground_root: Option<&Path>) -> io::Result<Self> {
        let mut models = Vec::new();
        let mut cities = BTreeMap::new();
        let mut visuals = Vec::new();
        for bytes in SHARDS.iter().map(|source| source.bytes).chain([BEIJING_LANDMARKS, GLOBAL_CITY_LANDMARKS]) {
            let shard: Shard = serde_json::from_slice(bytes)?;
            for fact in shard.evidence_catalog.facts {
                if fact.value.get("display_kind").and_then(serde_json::Value::as_str) == Some("transport_node")
                    && matches!(fact.value.get("transport_symbol").and_then(serde_json::Value::as_str), Some("station"|"bridge"))
                {
                    let site: TransportPlace = serde_json::from_value(fact.value)?;
                    if !world.places.iter().any(|place| place.id == site.id) {
                        let (name, name_zh) = site.display_name.split_once(" · ")
                            .unwrap_or((&site.display_name, &site.display_name));
                        world.places.push(Place {
                            id:site.id, name:name.into(), name_zh:name_zh.into(), symbol:site.transport_symbol, city_population:None,
                            facility:None, facility_active:None, military_facility_active:false,
                            reference:true, display_symbol:true, selectable:true, coordinates:site.geometry.coordinates,
                            rank:site.rank, max_mpp:site.max_mpp, from_date:site.valid_from, to_date:site.valid_to,
                        });
                    }
                    continue;
                }
                let Some(layout) = fact.value.get("miniature_layout") else { continue; };
                if layout.get("model_path").and_then(serde_json::Value::as_str)
                    != Some("res://assets/settlements/urban_landscape_r40.glb") {
                    continue;
                }
                let city: Settlement = serde_json::from_value(fact.value)?;
                let index = install_place(world, Place {
                    id: city.id, name: city.display_name.clone(), name_zh: city.display_name, city_population: None,
                    symbol: "city".into(), facility:None, facility_active:None, military_facility_active:false,
                    reference: true, display_symbol: false, selectable: true,
                    coordinates: city.geometry.coordinates, rank: 1, max_mpp: city.miniature_layout.max_mpp,
                    from_date: city.valid_from.clone(), to_date: city.valid_to.clone(),
                });
                cities.insert(index, CityLayout::from_source(city.geometry.coordinates, city.valid_from, city.valid_to, city.miniature_layout)?);
            }
            visuals.extend(shard.metadata.landmark_visuals);
        }
        visuals.extend(ASSETS.iter().filter_map(|asset| Some(asset.site.as_ref()?.landmark(asset.path))));
        for mut landmark in visuals {
            let Some(asset) = ASSETS.iter().position(|asset| asset.path == landmark.model_path)
                else { continue };
            let model = &ASSETS[asset];
            let has_city_ground=ground_root.is_some_and(|root|world.tiles.iter().any(|tile|
                tile.city && camera::inside(landmark.anchor(),tile.core) && root.join(&tile.path).is_file()));
            if !has_city_ground {
                landmark.model_max_mpp=landmark.model_admission_mpp.unwrap_or(landmark.model_max_mpp);
            }
            let place = Place {
                id: landmark.id.clone(), name: model.name.into(), city_population: None,
                name_zh: landmark.display_name.clone(), symbol: model.symbol.into(),
                facility:None, facility_active:None, military_facility_active:false,
                reference: true, display_symbol: true, selectable: true,
                coordinates: landmark.geometry.coordinates, rank: landmark.rank,
                max_mpp: landmark.symbol_max_mpp, from_date: landmark.valid_from.clone(),
                to_date: landmark.valid_to.clone(),
            };
            let index = install_place(world, place);
            models.push((index, asset, landmark));
        }
        if models.len() != ASSETS.len() {
            return Err(io::Error::other("R68 landmark catalogue and models differ"));
        }
        let city_bounds = city_module_bounds(R40_MODELS)?;
        for city in cities.values_mut() {
            let [lon,lat]=city.center;
            let metres=camera::EARTH*std::f64::consts::PI/180.;
            let mut radius=[80_f64;2];
            for model in &city.models {
                let delta=(model.anchor[0]-lon+180.).rem_euclid(360.)-180.;
                let offset=[delta*metres*lat.to_radians().cos(),(model.anchor[1]-lat)*metres];
                let (min,max)=city_bounds[model.module][0];
                let width=model.scale[0]*min[0].abs().max(max[0].abs());
                let depth=model.scale[2]*min[2].abs().max(max[2].abs());
                let reach=width.hypot(depth)+85.;
                for i in 0..2 {radius[i]=radius[i].max(offset[i].abs()+reach);}
            }
            city.search_mpp=(radius[0].max(radius[1])/65.).clamp(city.lod_mpp*0.82,city.max_mpp*0.62);
        }
        Ok(Self { landmarks: models, cities, city_bounds })
    }

    pub fn contains(&self, place: usize) -> bool {
        self.cities.contains_key(&place) || self.landmarks.iter().any(|(i, _, _)| *i == place)
    }

    // Project once before symbol layout. Draw-only landmarks keep their
    // catalogue place for the caption, never for a second model hit box.
    pub(crate) fn visible_sites(&self, date: &str, camera: &Camera, size: [u32; 2],
        covered: impl Fn([f64;2])->bool,
        mut isolated: impl FnMut(usize, &VisibleModel, [f64;2])->bool) -> Vec<VisibleModel> {
        let pitch = camera.pitch();
        self.landmarks.iter().filter_map(|(place, asset, row)| {
            let model = row.project(*place, *asset, date, camera, pitch, size)?;
            // Only query the small resident landmark index after frustum and
            // footprint culling of a draw-only site.
            if model.place.is_none() && (covered(row.anchor()) || !isolated(*place, &model, row.anchor())) { return None; }
            Some(model)
        }).collect()
    }

    pub(crate) fn extend_cities(&self, visible: &mut Vec<VisibleModel>, date: &str,
        camera: &Camera, size: [u32; 2], covered: impl Fn([f64;2])->bool) {
        let pitch = camera.pitch();
        for (&place, city) in &self.cities {
            let opacity=city.opacity(date,camera.mpp);
            if opacity <= 0. { continue; }
            let far=camera::smooth(city.lod_mpp*0.8,city.lod_mpp*1.2,camera.mpp);
            let crossover=(opacity*(1.-far)) as f32;
            let opacity=opacity as f32;
            for model in &city.models {
                if covered(model.anchor) {continue;}
                let [near,far]=self.city_bounds[model.module];
                let bounds=(std::array::from_fn(|i|near.0[i].min(far.0[i])),
                            std::array::from_fn(|i|near.1[i].max(far.1[i])));
                // The mesh, placement offsets and both LODs use the same metre scale.
                let key=|lod|ModelKey { asset:ModelAsset::City(model.module),lod };
                let Some(mut high)= (ModelPose {
                    key:key(Lod::Near),anchor:model.anchor,heading:model.heading,
                    datum:bounds.0[1]*model.scale[1],dimensions:model.scale,bounds,
                }).project(Some(place),camera,pitch,size) else {continue;};
                let low=VisibleModel{key:key(Lod::Far),lod_range:[crossover,opacity],
                    alternate:Some((high.key,opacity)),city_page:None,..high};
                high.lod_range=[0.,crossover];
                high.alternate=Some((low.key,opacity));
                visible.extend([high,low]);
            }
        }
        visible.extend(crate::city_parks::visible(camera, size));
    }

    pub(crate) fn footprint_fit(&self, module: usize) -> ([[f32;4];4],[f32;3]) {
        let bounds = self.city_bounds[module][0];
        let scale=Vec3::from_array(std::array::from_fn(|i| (1./(bounds.1[i]-bounds.0[i]).max(0.001)) as f32));
        let center=Vec3::new(((bounds.0[0]+bounds.1[0])*0.5) as f32,bounds.0[1] as f32,
            ((bounds.0[2]+bounds.1[2])*0.5) as f32)*scale;
        (Mat4::from_scale_rotation_translation(scale,Quat::IDENTITY,-center).to_cols_array_2d(),scale.to_array())
    }

    /// Reserve existing authored footprints before placing the opening layer.
    /// A shared anchor is identified by source ID, never by nearest distance.
    pub(crate) fn reserve_footprints(&self, mut emit: impl FnMut(Option<(usize, &str)>, [f64; 2], f64)) {
        for (place, _, row) in &self.landmarks {
            let [w, d] = row.model_footprint_m.unwrap_or([row.model_base_width_m; 2]);
            emit(Some((*place, &row.id)), row.anchor(), 0.5 * w.hypot(d));
        }
        for row in self.cities.values().flat_map(|city| &city.models) {
            let radius = self.city_bounds[row.module].iter().map(|(min, max)| {
                let extent = |i: usize| min[i].abs().max(max[i].abs()) * row.scale[i];
                extent(0).hypot(extent(2))
            }).fold(0., f64::max);
            emit(None, row.anchor, radius);
        }
    }

    // Pin both LODs before the first map frame. The native map uses resident
    // district kits in place of the streamed WCB overview geometry.
    pub(crate) fn opening_models(&self) -> impl Iterator<Item = ModelKey> + '_ {
        let landmarks = self.landmarks.iter().flat_map(|(_, asset, row)| {
            let lods: &[Lod] = if row.model_lod_switch_mpp.is_some() {
                &[Lod::Near,Lod::Far]
            } else { &[Lod::Single] };
            lods.iter().map(move |&lod| ModelKey { asset:ModelAsset::Landmark(*asset),lod })
        });
        let cities = (0..R40_MODULES.len()).flat_map(|module| [Lod::Near,Lod::Far].map(|lod|
            ModelKey { asset:ModelAsset::City(module),lod }));
        let transport = TransportModel::ALL.into_iter().flat_map(|model|
            [ModelLod::Near,ModelLod::Far].map(|lod| ModelKey::transport(model,lod)));
        landmarks.chain(cities).chain(transport)
    }

    #[cfg(test)]
    pub(crate) fn opening_details(&self) -> impl Iterator<Item = ModelKey> + '_ {
        self.landmarks.iter().filter(|(_, _, row)| row.opening_detail()
            && row.model_lod_switch_mpp.is_none()).map(|(_, asset, _)| ModelKey {
                asset: ModelAsset::Landmark(*asset), lod: Lod::Single,
            })
    }

    pub fn focus(&self, place: usize) -> Option<([f64; 2], f64)> {
        if let Some(city) = self.cities.get(&place) {
            return Some((city.center,city.search_mpp));
        }
        let (_, _, row) = self.landmarks.iter().find(|(i, _, _)| *i == place)?;
        let size = row.model_height_m.max(row.model_base_width_m);
        // Leave context around the authored footprint when jumping to a landmark.
        let mpp=(size/84.).clamp(1.8,8.).min(row.model_lod_switch_mpp.unwrap_or(8.));
        Some((row.anchor(),mpp))
    }
}

fn install_place(world: &mut World, place: Place) -> usize {
    if let Some(index) = world.places.iter().position(|row| row.id == place.id) {
        let saved=&world.places[index];
        world.places[index] = Place { facility:saved.facility, facility_active:saved.facility_active,
            military_facility_active:saved.military_facility_active,..place };
        index
    } else {
        world.places.push(place);
        world.places.len() - 1
    }
}

impl CityLayout {
    fn opacity(&self,date:&str,mpp:f64)->f64 {
        if !crate::ui::active(date,&self.from,&self.to) { return 0.; }
        let close=camera::smooth(self.lod_mpp*0.30,self.lod_mpp*0.65,mpp);
        let distant=1.-camera::smooth(self.max_mpp*0.75,self.max_mpp,mpp);
        close*distant
    }

    fn from_source(center: [f64; 2], from: String, to: String, layout: SettlementLayout) -> io::Result<Self> {
        let models = layout.placements.into_iter().map(|row| {
            let module = R40_MODULES.iter().position(|name| **name == row.module)
                .ok_or_else(|| io::Error::other("unknown R40 city module"))?;
            let reference = row.reference_anchor_lon_lat.unwrap_or(center);
            let [east_m, north_m] = row.offset_m;
            let radius = east_m.hypot(north_m);
            let [east, north, normal] = camera::frame(reference);
            let (sin, cos) = (radius / camera::EARTH).sin_cos();
            let per_meter = if radius > 0. { sin / radius } else { 0. };
            let anchor = camera::geographic(std::array::from_fn(|i| {
                normal[i] * cos + (east[i] * east_m + north[i] * north_m) * per_meter
            }));
            Ok(CityModel { module, anchor, heading: row.heading_degrees,
                scale: row.scale })
        }).collect::<io::Result<_>>()?;
        Ok(Self { center, search_mpp:layout.lod_switch_mpp, from, to,
            max_mpp: layout.max_mpp, lod_mpp: layout.lod_switch_mpp, models })
    }
}

impl Landmark {
    fn anchor(&self) -> [f64; 2] { self.display_lon_lat.unwrap_or(self.geometry.coordinates) }

    fn opening_detail(&self) -> bool {
        self.id == "landmark:statue_of_liberty_1900" || crate::cold_scene::paired_city(&self.id).is_some()
    }

    fn project(&self, place: usize, asset: usize, date: &str, camera: &Camera, pitch: f64, size: [u32; 2]) -> Option<VisibleModel> {
        // Some 1900 landmark thresholds predate the current camera floor.
        if (camera.mpp > self.model_max_mpp && camera.mpp > camera::MIN_MPP * 1.5)
            || !crate::ui::active(date, &self.valid_from, &self.valid_to) {
            return None;
        }
        let isolated_site = camera.mpp > self.model_max_mpp && !self.opening_detail();
        let [width, depth] = self.model_footprint_m.unwrap_or([self.model_base_width_m; 2]);
        if isolated_site {
            // Limit the exception to authored, dated Site models with an
            // unreachable old threshold. A thin sliver is still just a marker.
            let site = ASSETS[asset].site.as_ref()?;
            if self.model_max_mpp >= camera::MIN_MPP || self.id != site.id || self.anchor() != site.anchor
                || width.min(depth) < 1.5 * camera.mpp || width.max(depth) < 3. * camera.mpp {
                return None;
            }
        }
        let lod = match self.model_lod_switch_mpp {
            Some(limit) if camera.mpp <= limit => Lod::Near,
            Some(_) => Lod::Far,
            None => Lod::Single,
        };
        let mut projected = ModelPose {
            key: ModelKey { asset: ModelAsset::Landmark(asset), lod },
            anchor: self.anchor(), heading: self.model_heading_degrees, datum: self.model_ground_datum_m,
            dimensions: [1.; 3],
            bounds: ([-width * 0.5, 0., -depth * 0.5], [width * 0.5, self.model_height_m, depth * 0.5]),
        }.project(Some(place), camera, pitch, size)?;
        if isolated_site {
            // Remove ModelPose's three-pixel pick padding on both sides.
            let [_, _, w, h] = projected.screen_bounds;
            if (w-6.).min(h-6.) < 2. || (w-6.).max(h-6.) < 3. { return None; }
            // Preserve the old marker's hit target. No new model hit box.
            projected.place = None;
        }
        Some(projected)
    }
}

pub(crate) struct ModelPose {
    pub key: ModelKey,
    pub anchor: [f64; 2],
    pub heading: f64,
    pub datum: f64,
    pub dimensions: [f64; 3],
    pub bounds: ModelBounds,
}

impl ModelPose {
    pub(crate) fn project(&self, place: Option<usize>, camera: &Camera, pitch: f64, size: [u32; 2]) -> Option<VisibleModel> {
        let [x, y] = camera.project(self.anchor, size)?;
        let (min, max) = self.bounds;
        let margin = (0..3).map(|i| max[i].abs().max(min[i].abs()) * self.dimensions[i]).sum::<f64>() / camera.mpp;
        let [w, h] = size.map(f64::from);
        if x < -margin || x > w + margin || y < -margin || y > h + margin {
            return None;
        }

        // Meter axes on the same chart as the map and its selection markers.
        let (chart, _) = camera.projection(size);
        let [east, north, _] = camera::frame(self.anchor);
        let (sin, cos) = pitch.sin_cos();
        let screen_depth = h * camera.mpp;
        let scale = |axis| Vec3::new(
            (camera::dot(axis, chart[0]) * 2. / (w * camera.mpp)) as f32,
            (camera::dot(axis, chart[1]) * cos * 2. / screen_depth) as f32,
            (camera::dot(axis, chart[1]) * sin / (screen_depth * 4.)) as f32,
        );
        let up = Vec3::new(0., (sin * 2. / screen_depth) as f32, (-cos / (screen_depth * 4.)) as f32);
        let ground_depth = 0.5 + ((h * 0.5 - y) / h) * pitch.tan() / 4.;
        let origin = Vec3::new((x / w * 2. - 1.) as f32, (1. - y / h * 2.) as f32, ground_depth as f32)
            - up * self.datum as f32;
        let chart_from_model = Mat4::from_cols(
            scale(east).extend(0.), up.extend(0.), scale(north.map(|n| -n)).extend(0.), origin.extend(1.),
        );
        let heading = Mat4::from_rotation_y(self.heading.to_radians() as f32);
        let scale = Mat4::from_scale(Vec3::from_array(self.dimensions.map(|n| n as f32)));
        let transform = chart_from_model * heading * scale;
        let screen_bounds=if place.is_some() {
            let [left, top, right, bottom] = [min[0], max[0]].into_iter().flat_map(|x| {
            [min[2], max[2]].into_iter().flat_map(move |z| {
                [min[1], max[1]].into_iter().map(move |y| {
                    let p = transform.transform_point3(Vec3::new(x as f32, y as f32, z as f32));
                    [(1. + p.x) * w as f32 * 0.5, (1. - p.y) * h as f32 * 0.5]
                })
            })
        }).fold([f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY], |[l, t, r, b], [x, y]| {
            [l.min(x), t.min(y), r.max(x), b.max(y)]
            });
            [left - 3., top - 3., right - left + 6., bottom - top + 6.]
        } else {[0.;4]};
        Some(VisibleModel {
            key: self.key, place,
            model_scale: self.dimensions.map(|n|n as f32),
            clip_from_model: transform.to_cols_array_2d(),
            screen_bounds,
            lod_range: [0.,1.],
            alternate: None,
            city_page: None,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct ModelVertex {
    pub(crate) position: [f32; 3],
    pub(crate) normal: [f32; 3],
    pub(crate) color: [f32; 4],
}

#[derive(Default)]
pub struct ModelMesh {
    pub vertices: Vec<ModelVertex>,
    pub indices: Vec<u32>,
    pub(crate) facade_lod: Option<FacadeLod>,
}

#[derive(Clone, Copy)]
pub(crate) struct FacadeLod {
    pub(crate) start: u32,
    pub(crate) relief_metres: f32,
}

impl ModelMesh {
    fn add_r40_facade_lod(&mut self) -> Option<FacadeLod> {
        // The bundled R40 mansard meshes start with a base, three bands and a
        // loft, followed by the 204 closed boxes from the authored facade.
        const START: usize = (4 * 12 + 20) * 3;
        const END: usize = START + 204 * 36;
        let facade = self.indices.get(START..END)?;
        let mut reduced = self.indices[..START].to_vec();
        let mut relief_metres = 0.0_f32;
        for solid in facade.chunks_exact(36) {
            let z = |index: u32| self.vertices[index as usize].position[2];
            let near = solid.iter().copied().map(z).reduce(f32::min)?;
            let far = solid.iter().copied().map(z).reduce(f32::max)?;
            let thickness = far - near;
            if near * far <= 0.0 || thickness > 0.251 {
                reduced.extend_from_slice(solid);
                continue;
            }
            let outer = if near < 0.0 { near } else { far };
            let before = reduced.len();
            for face in solid.chunks_exact(3) {
                if face.iter().all(|&index| z(index) == outer) {
                    reduced.extend_from_slice(face);
                }
            }
            if reduced.len() - before != 6 {
                return None;
            }
            relief_metres = relief_metres.max(thickness);
        }
        if relief_metres == 0.0 {
            return None;
        }
        reduced.extend_from_slice(&self.indices[END..]);
        let start = self.indices.len() as u32;
        self.indices.extend(reduced);
        Some(FacadeLod { start, relief_metres })
    }
}

impl Landmarks {
    pub(crate) fn reload_city_models(&mut self, bytes:&[u8]) -> io::Result<()> {
        let bounds=city_module_bounds(bytes)?;
        for module in 0..R40_MODULES.len() {
            for lod in [Lod::Far,Lod::Near] {
                decode(ModelKey{asset:ModelAsset::City(module),lod},Some(bytes),None)?;
            }
        }
        self.city_bounds=bounds;
        Ok(())
    }
}

fn city_module_bounds(bytes:&[u8]) -> io::Result<Vec<[ModelBounds;2]>> {
    let glb=gltf::Gltf::from_slice(bytes).map_err(io::Error::other)?;
    (0..R40_MODULES.len()).map(|module| {
        Ok([city_bounds(&glb,module,Lod::Near)?,city_bounds(&glb,module,Lod::Far)?])
    }).collect()
}

pub(crate) fn decode(
    key: ModelKey,
    city_override: Option<&[u8]>,
    memory: Option<&crate::city_models::CityLoadMemory>,
) -> io::Result<ModelMesh> {
    let bytes = match key.asset {
        ModelAsset::Landmark(asset) => match ASSETS[asset].mesh {
            LandmarkMesh::Glb(bytes) => bytes,
            LandmarkMesh::Original(build) => return Ok(build()),
        },
        ModelAsset::City(_) => city_override.unwrap_or(R40_MODELS),
        ModelAsset::CityKit(kit,role) => return Ok(crate::city_kit::build(kit,role,memory)),
        ModelAsset::CityPage(..) => return Err(io::Error::other("City page mesh was not loaded")),
        ModelAsset::Park(site) => return Ok(crate::city_parks::mesh(site)),
        ModelAsset::Transport(model, lod) => {
            let mesh = transport_models::decode(model, lod)?;
            return Ok(ModelMesh {
                vertices: mesh.vertices.into_iter().map(|vertex| ModelVertex {
                    position: vertex.position, normal: vertex.normal, color: vertex.color,
                }).collect(),
                indices: mesh.indices,
                facade_lod: None,
            });
        }
    };
    let glb = gltf::Gltf::from_slice(bytes).map_err(io::Error::other)?;
    let blob = glb.blob.as_deref().ok_or_else(|| io::Error::other("GLB has no mesh buffer"))?;
    let decoded_bytes = glb.blob.as_ref().map_or(0, Vec::capacity);
    if let Some(memory) = memory { memory.decode(decoded_bytes); }
    let mut model = ModelMesh::default();
    match key.asset {
        ModelAsset::Landmark(_) => {
            let scene = glb.default_scene().or_else(|| glb.scenes().next())
                .ok_or_else(|| io::Error::other("GLB has no scene"))?;
            for node in scene.nodes() {
                append(node, Mat4::IDENTITY, blob, key.lod, &mut model)?;
            }
        }
        ModelAsset::City(module) => {
            append(city_node(&glb, module, key.lod)?, Mat4::IDENTITY, blob, key.lod, &mut model)?;
            if city_override.is_none() && key.lod == Lod::Near
                && matches!(R40_MODULES[module], "paris_mansard" | "paris_corner")
            {
                model.facade_lod = model.add_r40_facade_lod();
            }
        }
        ModelAsset::Transport(..) | ModelAsset::CityKit(..) | ModelAsset::CityPage(..) | ModelAsset::Park(_) => unreachable!(),
    }
    if model.indices.is_empty() {
        return Err(io::Error::other(format!("{} has no static triangles", key.model())));
    }
    if key.giza() {
        GIZA_FACES.get_or_init(|| model.indices.chunks_exact(3).map(|tri| {
            let vertex=|i:usize|Vec3::from_array(model.vertices[tri[i] as usize].position);
            (vertex(0)+vertex(1)+vertex(2))/3.
        }).collect());
    }
    if let Some(memory) = memory {
        let mesh_bytes = crate::city_models::model_mesh_bytes(&model);
        memory.pack(mesh_bytes, decoded_bytes + mesh_bytes);
    }
    Ok(model)
}

fn city_node(glb: &gltf::Gltf, module: usize, lod: Lod) -> io::Result<gltf::Node<'_>> {
    let name = R40_MODULES[module];
    let node_name = if lod == Lod::Far { format!("{name}_far") } else { name.to_owned() };
    glb.nodes().find(|node| node.name() == Some(&node_name))
        .ok_or_else(|| io::Error::other(format!("R40 city model {node_name} missing")))
}

fn city_bounds(glb: &gltf::Gltf, module: usize, lod: Lod) -> io::Result<ModelBounds> {
    let node = city_node(glb, module, lod)?;
    let mesh = node.mesh().ok_or_else(|| io::Error::other("R40 city model has no mesh"))?;
    let transform = Mat4::from_cols_array_2d(&node.transform().matrix());
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for primitive in mesh.primitives() {
        let bounds = primitive.bounding_box();
        for x in [bounds.min[0], bounds.max[0]] {
            for y in [bounds.min[1], bounds.max[1]] {
                for z in [bounds.min[2], bounds.max[2]] {
                    let vertex = transform.transform_point3(Vec3::new(x, y, z));
                    min = min.min(vertex);
                    max = max.max(vertex);
                }
            }
        }
    }
    Ok((min.to_array().map(f64::from), max.to_array().map(f64::from)))
}

fn append(node: gltf::Node<'_>, parent: Mat4, blob: &[u8], lod: Lod, model: &mut ModelMesh) -> io::Result<()> {
    if matches!((node.name(), lod), (Some("Near"), Lod::Far) | (Some("Far"), Lod::Near)) {
        return Ok(());
    }
    let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    let normal_transform = Mat3::from_mat4(transform).inverse().transpose();
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|buffer| matches!(buffer.source(), gltf::buffer::Source::Bin).then_some(blob));
            let material = primitive.material().pbr_metallic_roughness();
            if primitive.mode() != gltf::mesh::Mode::Triangles || material.base_color_texture().is_some() {
                return Err(io::Error::other("expected the R68 static vertex-color material"));
            }
            let factor = material.base_color_factor();
            let positions = reader.read_positions().ok_or_else(|| io::Error::other("missing GLB positions"))?;
            let normals = reader.read_normals().ok_or_else(|| io::Error::other("missing GLB normals"))?;
            let mut colors = reader.read_colors(0).map(|c| c.into_rgba_f32());
            let count = positions.len() as u32;
            let base = model.vertices.len() as u32;
            for (position, normal) in positions.zip(normals) {
                let tint = colors.as_mut().and_then(Iterator::next).unwrap_or([1.; 4]);
                model.vertices.push(ModelVertex {
                    position: transform.transform_point3(position.into()).to_array(),
                    normal: (normal_transform * Vec3::from(normal)).normalize_or_zero().to_array(),
                    color: std::array::from_fn(|i| factor[i] * tint[i]),
                });
            }
            if let Some(indices) = reader.read_indices() {
                for index in indices.into_u32() {
                    if index >= count { return Err(io::Error::other("GLB index exceeds its primitive")); }
                    model.indices.push(base + index);
                }
            } else {
                model.indices.extend(base..base + count);
            }
        }
    }
    for child in node.children() {
        append(child, transform, blob, lod, model)?;
    }
    Ok(())
}

#[cfg(test)]
mod city_asset_tests {
    use super::*;

    #[test]
    fn city_asset_loading_global_landmarks() {
        let mut world: World =
            serde_json::from_str(r#"{"places":[], "tiles":[], "polities":[], "admin":[]}"#).unwrap();
        let catalogue = Landmarks::install(&mut world, None).unwrap();
        let shard: Shard = serde_json::from_slice(GLOBAL_CITY_LANDMARKS).unwrap();
        for row in shard.metadata.landmark_visuals.into_iter().chain(
            ASSETS.iter().filter_map(|asset| Some(asset.site.as_ref()?.landmark(asset.path)))
        ) {
            let (place, asset, _) = catalogue.landmarks.iter().find(|(_, _, r)| r.id == row.id).unwrap();
            assert_eq!(world.places[*place].coordinates, row.anchor());
            let key = ModelKey { asset: ModelAsset::Landmark(*asset), lod: Lod::Single };
            let mesh = decode(key, None, None).unwrap();
            let [w, d] = row.model_footprint_m.unwrap();
            assert!(!mesh.indices.is_empty());
            let mut base = f64::INFINITY;
            for v in &mesh.vertices {
                let [x, y, z] = v.position.map(f64::from);
                assert!(
                    x.abs() <= w / 2. + 0.001 && z.abs() <= d / 2. + 0.001 && y <= row.model_height_m + 0.001,
                    "{} {:?}",
                    row.id,
                    v.position
                );
                assert!(v.normal.iter().all(|c| c.is_finite()), "{}", row.id);
                base = base.min(y);
            }
            assert_eq!(base, row.model_ground_datum_m, "{}", row.id);
            println!("{}: {} triangles", key.model(), mesh.indices.len() / 3);
        }
    }
}
