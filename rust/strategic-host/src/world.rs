use crate::{administrative::{AdminId, AdminStateRecord, AdminStateTable},camera::{dot,frame,Camera,V3},compact::Pack};
use serde::Deserialize;
use std::{collections::{HashMap,HashSet},fs::File,io,path::{Path,PathBuf},sync::mpsc,time::Instant};
use winit::event_loop::EventLoopProxy;

pub(crate) mod country_label;
pub(crate) mod opening_cities;

pub const POLITICAL_PIXEL_BYTES: usize = 4;
pub const MIXED_POLITICAL_PIXEL_BYTES: usize = 8;
pub(crate) const POLITICAL_OPENING_DATE: &str = "1900-01-01";
const ADMIN_SUBDIVISION: u32 = 4;

#[derive(Clone, Deserialize)]
pub struct Tile {
    pub path: String,
    pub level:u32,
    pub core:[f64;4],
    pub bounds:[f64;4],
    pub group:[f64;4],
    pub source:String,
    pub size:[u32;2],
    pub cover:bool,
    #[serde(default)]
    pub printed:u8,
    pub city:bool,
    #[serde(skip)]
    pub city_ink_only:bool,
    #[serde(default)]
    pub city_area:bool,
    #[serde(default)]
    pub city_streets:bool,
    #[serde(default)]
    pub city_blocks:bool,
    pub ids:bool,
    #[serde(default)]
    mixed_admin_ids: bool,
    #[serde(default)]
    refined_admin_rows: Option<u32>,
    #[serde(default)]
    pub surface_span:u32,
    #[serde(default)]
    pub surface_max_mpp:f64,
    #[serde(default)]
    pub surface_fade_mpp:f64,
    #[serde(default)]
    pub surface_inset:f64,
}
impl Tile {
    pub fn anchor(&self)->(V3,f64) {
        let [w,s,e,n]=self.core;
        let center=frame([(w+e)*0.5,(s+n)*0.5])[2];
        let radius=[(w,s),(w,n),(e,s),(e,n)].into_iter()
            .map(|(x,y)|dot(center,frame([x,y])[2]).clamp(-1.,1.).acos())
            .fold(0.,f64::max);
        (center,radius+1e-6)
    }
    pub fn weight(&self,mpp:f64)->f32 {
        use crate::camera::smooth;
        if self.surface_span>0 {
            return (1.-smooth(self.surface_fade_mpp,self.surface_max_mpp,mpp)) as f32;
        }
        if self.city_ink_only {
            if self.city_streets { return (1.-smooth(70.,self.city_ink_limit(),mpp)) as f32; }
            if self.city_blocks { return (1.-smooth(125.,self.city_ink_limit(),mpp)) as f32; }
            // The overview shows surveyed built density at the 50 km scale.
            return (1. - smooth(650., self.city_ink_limit(), mpp)) as f32;
        }
        match self.level {
            1 => (1.-smooth(2900.,5900.,mpp)) as f32,
            3 if self.city => (1.-smooth(150.,380.,mpp)) as f32,
            2 if self.source.starts_with("Paris Basin") => (1.-smooth(500.,1350.,mpp)) as f32,
            2 => (1.-smooth(550.,1450.,mpp)) as f32,
            4 => (1.-smooth(78.,180.,mpp)) as f32,
            _ => 1.,
        }
    }

    fn city_ink_limit(&self) -> f64 {
        if self.city_streets { 145. } else if self.city_blocks { 220. }
        else if self.city_area { 950. } else { crate::camera::CITY_INK_MPP }
    }

    pub fn cover_size(&self)->usize {
        let [mut width,mut height]=self.size;
        if !self.cover {return 0;}
        let mut size=(width*height*4) as usize;
        if self.surface_span==0 {return size;}
        while width>1||height>1 {
            width=(width/2).max(1);
            height=(height/2).max(1);
            size+=(width*height*4) as usize;
        }
        size
    }

    pub fn data_size(&self)->usize {
        let pixel_bytes = if self.mixed_admin_ids { MIXED_POLITICAL_PIXEL_BYTES } else { POLITICAL_PIXEL_BYTES };
        self.size.iter().product::<u32>() as usize * 4
            + usize::from(self.ids) * self.political_size().iter().product::<u32>() as usize * pixel_bytes
            + self.cover_size()+self.city_size()
    }

    pub fn political_size(&self) -> [u32; 2] {
        [self.size[0], self.size[1] + self.refined_admin_rows.unwrap_or(0)]
    }

    pub fn city_levels(&self) -> u32 {
        let levels = if self.city_ink_only { 7 } else { 4 };
        (self.size[0].max(self.size[1]).ilog2() + 1).min(levels)
    }

    fn city_size(&self)->usize {
        if !self.city {return 0;}
        (0..self.city_levels()).map(|level| {
            ((self.size[0]>>level).max(1)*(self.size[1]>>level).max(1)*2) as usize
        }).sum()
    }

    fn pixel_at(&self,[lon,lat]:[f64;2],[x,y]:[u32;2])->[usize;2] {
        let [w,s,e,n]=self.bounds;
        let lon = if self.level == 0 && w == -180. && e == 180. { (lon - w).rem_euclid(360.) + w } else { lon };
        let u=(((lon-w)/(e-w))*f64::from(x)).floor().clamp(0.,f64::from(x-1)) as usize;
        let v=(((n-lat)/(n-s))*f64::from(y)).floor().clamp(0.,f64::from(y-1)) as usize;
        [u,v]
    }

    pub fn offset_of(&self, point: [f64;2]) -> usize {
        let [x,y] = self.pixel_at(point, self.size);
        x + y * self.size[0] as usize
    }
}

#[derive(Deserialize)]
pub struct Place {
    pub id:String,
    pub name:String,
    // Selected city observation for symbol priority only. Never a simulation count.
    #[serde(skip)] pub city_population:Option<u64>,
    #[serde(default)] pub name_zh:String,
    #[serde(default)] pub symbol:String,
    #[serde(default)] pub facility:Option<crate::map_facilities::Facility>,
    #[serde(default)] pub facility_active:Option<bool>,
    #[serde(default)] pub military_facility_active:bool,
    #[serde(default)] pub reference:bool,
    #[serde(default)] pub display_symbol:bool,
    #[serde(default="selectable_place")] pub selectable:bool,
    pub coordinates:[f64;2],
    pub rank:u32,
    pub max_mpp:f64,
    pub from_date:String,
    pub to_date:String,
}
impl Place {
    pub fn transport_reference(&self) -> bool {
        self.reference && matches!(self.symbol.as_str(), "station" | "bridge")
            && self.id.starts_with("transport_reference:")
    }
}
fn selectable_place()->bool {true}
#[derive(Deserialize)]
pub struct Polity {
    pub id:String,
    pub name:String,
    #[serde(default)]
    pub name_zh:String,
    pub capital:String,
    pub coordinates:[f64;2],
    pub capital_coordinates:[f64;2],
    pub status:String,
    pub controller_id:String,
    pub from_date:String,
    pub to_date:String,
    pub rank:u32,
    #[serde(default)]
    pub display_only:bool,
    #[serde(default)]
    pub geometry_feature_id:String,
    #[serde(default)]
    pub authority_id:String,
    #[serde(default)]
    pub boundary_kind:String,
    #[serde(default)]
    pub authority_note:String,
    #[serde(default)]
    pub source_geometry_date:String,
    // The released map keeps its historical observation dates. The authoritative
    // opening registry can correct eligibility without rewriting that provenance.
    #[serde(skip)]
    pub(crate) opening_active: Option<bool>,
}
impl Polity {
    pub fn map_id(&self) -> String {
        if self.display_only {self.id.clone()} else {format!("state:{}",self.id)}
    }
    pub fn active(&self,date:&str) -> bool {
        World::active_politics(date) && self.opening_active.unwrap_or_else(||
            crate::ui::active(POLITICAL_OPENING_DATE, &self.from_date, &self.to_date))
    }
}
#[derive(Deserialize)]
pub struct Admin {
    pub id: String,
    pub name: String,
    pub bounds: [f64; 4],
    pub outlines: Vec<Vec<[f64; 2]>>,
    #[serde(default)]
    pub admin_id: Option<AdminId>,
    #[serde(default)]
    level: Option<u8>,
    #[serde(default)]
    pub coverage: Option<AdministrativeCoverage>,
    #[serde(default)]
    legacy_display: bool,
    #[serde(default)]
    registration: Option<AdminRegistration>,
}

#[derive(Deserialize)]
pub struct AdminRegistration {
    #[serde(default)]
    polity_id: String,
    pub source_id: String,
    pub source_title: String,
    // Retain the provenance year for source checks, including fallback registrations.
    #[serde(default, rename = "source_year")]
    pub _source_year: Option<u16>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdministrativeCoverage {
    HistoricalLevel2,
    ModernLevel2Reference,
    DatedLevel2Reference,
    CensusLevel2Reference,
    HistoricalLevel1Fallback,
    HistoricalReferenceFallback,
    ModernLevel1Fallback,
    PoliticalUnitFallback,
}

impl AdministrativeCoverage {
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::ModernLevel2Reference => ("现代省州参考二级（近似）", "Level 2 · modern boundary proxy"),
            Self::DatedLevel2Reference => ("邻近年份参考二级（近似）", "Level 2 · dated boundary proxy"),
            Self::CensusLevel2Reference => ("普查年份参考二级（近似）", "Level 2 · census-year boundary proxy"),
            Self::HistoricalLevel2 => ("1900 年历史二级", "1900 historical level 2"),
            Self::HistoricalLevel1Fallback => ("历史一级兜底", "Historical level 1 fallback"),
            Self::HistoricalReferenceFallback => ("邻近年份历史兜底", "Historical reference fallback"),
            Self::ModernLevel1Fallback => ("现代一级兜底", "Modern level 1 fallback"),
            Self::PoliticalUnitFallback => ("政治单元兜底", "Political unit fallback"),
        }
    }
}

// Older render packages contain outlines and stable IDs but omit their provenance.
#[derive(Deserialize)]
struct HistoricalAdminDirectory {
    units: Vec<HistoricalAdminUnit>,
    sources: Vec<HistoricalAdminSource>,
    boundary_path: String,
}

#[derive(Deserialize)]
struct HistoricalAdminUnit {
    id: String,
    polity_id: String,
    boundary_reference: String,
}

#[derive(Deserialize)]
struct HistoricalAdminSource {
    source_id: String,
    title: String,
    locator: String,
    access_metadata: HistoricalAdminSourceMetadata,
}

#[derive(Deserialize)]
struct HistoricalAdminSourceMetadata {
    doi: Option<String>,
    year: Option<HistoricalAdminSourceYear>,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(untagged)]
enum HistoricalAdminSourceYear {
    Year(u16),
    Description(String),
}

impl HistoricalAdminSourceYear {
    fn numeric_year(&self) -> Option<u16> {
        match self {
            Self::Year(year) => Some(*year),
            // Keep numeric strings compatible without extracting years from prose.
            Self::Description(description) => description.parse().ok(),
        }
    }
}

impl Admin {
    pub fn level(&self) -> Option<u8> {
        self.level
    }

    pub fn polity_id(&self) -> Option<&str> {
        self.registration
            .as_ref()
            .map(|record| record.polity_id.as_str())
            .filter(|id| !id.is_empty())
    }

    pub fn registration(&self) -> Option<&AdminRegistration> {
        self.registration.as_ref().filter(|record| {
            !record.source_id.trim().is_empty() && !record.source_title.trim().is_empty()
        })
    }

    pub fn has_legacy_pixels(&self) -> bool {
        self.admin_id.is_none() || self.legacy_display
    }

    pub fn belongs_to(&self, polity: &Polity) -> bool {
        self.registered_polity_id() == Some(polity.id.as_str())
    }

    pub(crate) fn registered_polity_id(&self) -> Option<&str> {
        let id = &self.registration()?.polity_id;
        // Two unassigned fallback polygons in the opening map. Keep source
        // metadata, boundaries and explicit registrations intact.
        if id.is_empty() {
            return match (self.admin_id.map(AdminId::index), self.id.as_str()) {
                (Some(6527), "modern_admin1_fallback:NLD-903") => Some("kingdom_of_netherlands"),
                (Some(2864), "modern_admin1_fallback:DEU-1580") => Some("german_empire"),
                _ => None,
            };
        }
        Some(id.strip_prefix("state:").unwrap_or(id))
    }

    pub fn contains(&self, point: [f64; 2]) -> bool {
        let [x, y] = point;
        let [west, south, east, north] = self.bounds;
        if y < south || y > north || if east < west { x < west && x > east } else { x < west || x > east } {
            return false;
        }
        self.outlines.iter().any(|ring| {
            let mut inside = false;
            let Some(mut previous) = ring.last().copied() else { return false; };
            for &current in ring {
                let [a, b] = previous;
                let [c, d] = current;
                if (b > y) != (d > y) && x < a + (c - a) * (y - b) / (d - b) { inside = !inside; }
                previous = current;
            }
            inside
        })
    }
}
#[derive(Deserialize)]
pub struct World {
    #[serde(default)]
    pub map_release: String,
    pub tiles:Vec<Tile>,
    pub places:Vec<Place>,
    pub polities:Vec<Polity>,
    pub admin:Vec<Admin>,
    #[serde(default, rename = "admin_state")]
    initial_admin_records: Vec<AdminStateRecord>,
    #[serde(skip)]
    fixed_admin: Vec<Option<usize>>,
    #[serde(skip)]
    pub initial_admin_state: AdminStateTable,
    #[serde(skip)]
    pub(crate) country_labels: Vec<Option<country_label::LabelTerritory>>,
    #[serde(skip)]
    pub(crate) atlas_anchors: Vec<Option<crate::camera::V3>>,
}
pub struct Pixels {
    pub terrain:Vec<u8>,
    pub cover:Vec<u8>,
    pub city:Vec<u8>,
    pub city_blocks:Vec<Vec<u8>>,
    pub ids: PoliticalIds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdministrativeIdDomain {
    HistoricalDisplay,
    FixedLevel2,
    HistoricalAndFixed,
    Refined,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdministrativePixel {
    Unmapped,
    HistoricalDisplay(usize),
    FixedLevel2(AdminId),
}

pub struct PoliticalIds {
    /// Each pixel holds the baseline owner followed by an administrative ID, both u16 LE.
    pub bytes: Vec<u8>,
    pub admin_domain: AdministrativeIdDomain,
}

impl PoliticalIds {
    pub fn pixel_bytes(&self) -> usize {
        match self.admin_domain {
            AdministrativeIdDomain::HistoricalAndFixed | AdministrativeIdDomain::Refined => MIXED_POLITICAL_PIXEL_BYTES,
            _ => POLITICAL_PIXEL_BYTES,
        }
    }

    pub fn historical_at(&self, pixel: usize) -> AdministrativePixel {
        match self.admin_domain {
            AdministrativeIdDomain::HistoricalAndFixed => self.channel(pixel, 2).checked_sub(1)
                .map(usize::from).map_or(AdministrativePixel::Unmapped, AdministrativePixel::HistoricalDisplay),
            AdministrativeIdDomain::HistoricalDisplay => self.at(pixel).1,
            AdministrativeIdDomain::FixedLevel2 => AdministrativePixel::Unmapped,
            AdministrativeIdDomain::Refined => (self.channel(pixel, 0) >> 8).checked_sub(1)
                .map(usize::from).map_or(AdministrativePixel::Unmapped, AdministrativePixel::HistoricalDisplay),
        }
    }

    fn channel(&self, pixel: usize, offset: usize) -> u16 {
        let start = pixel * self.pixel_bytes() + offset;
        u16::from_le_bytes(self.bytes[start..start + 2].try_into().expect("complete political pixel"))
    }

    pub fn at(&self, pixel: usize) -> (Option<usize>, AdministrativePixel) {
        let existing_owner = self.channel(pixel, 0);
        let owner = if self.admin_domain == AdministrativeIdDomain::Refined { existing_owner & 255 } else { existing_owner };
        let owner = owner.checked_sub(1).map(usize::from);
        let admin = match self.admin_domain {
            AdministrativeIdDomain::HistoricalDisplay => self.channel(pixel, 2).checked_sub(1)
                .map(usize::from).map(AdministrativePixel::HistoricalDisplay),
            AdministrativeIdDomain::FixedLevel2 | AdministrativeIdDomain::HistoricalAndFixed | AdministrativeIdDomain::Refined => {
                let offset = if self.admin_domain == AdministrativeIdDomain::HistoricalAndFixed { 4 } else { 2 };
                AdminId::from_pixel(self.channel(pixel, offset)).map(AdministrativePixel::FixedLevel2)
            }
        };
        (owner, admin.unwrap_or(AdministrativePixel::Unmapped))
    }

    pub fn point_at(&self, tile: &Tile, point: [f64; 2]) -> (Option<usize>, AdministrativePixel) {
        if self.admin_domain != AdministrativeIdDomain::Refined {
            return self.at(tile.offset_of(point));
        }
        let [x, y] = tile.pixel_at(point, tile.size.map(|side| side * ADMIN_SUBDIVISION));
        let scale = ADMIN_SUBDIVISION as usize;
        let [width, height] = tile.size.map(|side| side as usize);
        let cell = x / scale + y / scale * width;
        let (owner, fallback) = self.at(cell);
        let pointer = usize::from(self.channel(cell, 4)) | (usize::from(self.channel(cell, 6)) << 16);
        let Some(index) = pointer.checked_sub(1) else { return (owner, fallback); };
        let capacity = width * tile.refined_admin_rows.unwrap_or(0) as usize / scale;
        let id = (index < capacity).then(|| {
            let texel = width * height + index * scale + y % scale;
            AdminId::from_pixel(self.channel(texel, (x % scale) * 2))
        }).flatten();
        (owner, id.map_or(AdministrativePixel::Unmapped, AdministrativePixel::FixedLevel2))
    }

    pub(crate) fn read(pack: &Pack, tile: &Tile, pixels: usize) -> io::Result<Self> {
        use AdministrativeIdDomain::{FixedLevel2, HistoricalAndFixed, HistoricalDisplay, Refined};

        const BLOCK: &str = "render/polity";
        if !tile.ids {
            return Ok(Self { bytes: Vec::new(), admin_domain: HistoricalDisplay });
        }
        let metadata = pack.block_metadata(BLOCK)?;
        let encoding = metadata.get("encoding").and_then(serde_json::Value::as_str);
        if let Some(rows) = tile.refined_admin_rows {
            if !tile.mixed_admin_ids || tile.level != 0 || tile.size[0] == 0 || tile.size[1] == 0
                || tile.size[0] > 4096 || rows > 4096_u32.saturating_sub(tile.size[1])
                || encoding != Some("u16le_owner_historical_admin_refined")
                || metadata.get("extra_rows").and_then(serde_json::Value::as_u64) != Some(u64::from(rows))
            {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid refined administrative page"));
            }
            return Ok(Self { bytes: pack.block(BLOCK, (pixels + rows as usize * tile.size[0] as usize)
                * MIXED_POLITICAL_PIXEL_BYTES)?, admin_domain: Refined });
        }
        if let Some((admin_domain, pixel_bytes)) = match encoding {
            Some("u16le_owner_adm2") => Some((FixedLevel2, POLITICAL_PIXEL_BYTES)),
            Some("u16le_owner_historical_adm2") => Some((HistoricalAndFixed, MIXED_POLITICAL_PIXEL_BYTES)),
            _ => None,
        } {
            return Ok(Self { bytes: pack.block(BLOCK, pixels * pixel_bytes)?, admin_domain });
        }
        if !metadata.is_null() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown render/polity encoding"));
        }

        // The legacy second channel is for historical display. Preserve its IDs without
        // giving them a meaning in the fixed second-level administrative state table.
        let mut bytes = pack.block(BLOCK, pixels * 2)?;
        bytes.resize(pixels * POLITICAL_PIXEL_BYTES, 0);
        for pixel in (0..pixels).rev() {
            let owner = bytes[pixel * 2];
            let admin = bytes[pixel * 2 + 1];
            let start = pixel * POLITICAL_PIXEL_BYTES;
            bytes[start..start + POLITICAL_PIXEL_BYTES].copy_from_slice(&[owner, 0, admin, 0]);
        }
        Ok(Self { bytes, admin_domain: HistoricalDisplay })
    }
}
impl Pixels {
    pub fn read_version(root:&Path,tile:&Tile,signature:Option<&[u8;8]>,cover:bool)->io::Result<Self> {
        let pack=Pack::open_version(&root.join(&tile.path),signature)?;
        let len=(tile.size[0]*tile.size[1]) as usize;
        let optional=|enabled,key,size| if enabled {pack.block(key,size)} else {Ok(Vec::new())};
        let mut city=optional(tile.city,"render/city",len*2)?;
        if tile.city {
            city.reserve(tile.city_size()-city.len());
            let [mut width,mut height]=tile.size.map(|n|n as usize);
            let mut start=0;
            for _ in 1..tile.city_levels() {
                let next_width=(width/2).max(1);
                let next_height=(height/2).max(1);
                for y in 0..next_height {
                    for x in 0..next_width {
                        let x0=x*width/next_width;
                        let x1=(x+1)*width/next_width;
                        let y0=y*height/next_height;
                        let y1=(y+1)*height/next_height;
                        let mut coverage=[0u32;2];
                        for sy in y0..y1 {
                            for sx in x0..x1 {
                                let at=start+(sy*width+sx)*2;
                                coverage[0]+=u32::from(city[at]);
                                coverage[1]+=u32::from(city[at+1]);
                            }
                        }
                        let count=((x1-x0)*(y1-y0)) as u32;
                        city.extend(coverage.map(|sum|((sum+count/2)/count) as u8));
                    }
                }
                start+=width*height*2;
                width=next_width;
                height=next_height;
            }
        }
        let ids = PoliticalIds::read(&pack, tile, len)?;
        if tile.mixed_admin_ids != matches!(ids.admin_domain, AdministrativeIdDomain::HistoricalAndFixed | AdministrativeIdDomain::Refined) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!(
                "political ID schema differs from the catalogue for {}", tile.path,
            )));
        }
        Ok(Self {
            terrain:pack.block("render/terrain",len*4)?,
            cover:optional(cover&&tile.cover,"render/cover",tile.cover_size())?,
            city,
            city_blocks:Vec::new(),
            ids,
        })
    }
}
impl World {
    pub(crate) fn init_country_labels(&mut self, water_path: Option<&Path>) {
        let water = water_path.and_then(|path| wwo_map_lab::water_geometry::WaterGeometry::open(path).ok());
        self.country_labels = country_label::load(self, water.as_ref());
    }

    pub fn open(path: &Path) -> io::Result<Self> {
        let mut world: Self = serde_json::from_reader(io::BufReader::new(File::open(path)?))?;
        crate::politics::restore_opening_politics(&mut world)?;
        if world.map_release == crate::map_release::VERSION {
            opening_cities::install(&mut world)?;
        }
        // Resolve release labels before the selectable place index is built.
        // Keep the simulation's transport and residence identities independent.
        world.places.retain_mut(|place| {
            use wwo_map_lab::display_names as names;
            if names::is_placeholder(&place.id) { return false; }
            if !place.name_zh.is_empty() && names::is_placeholder(&place.name_zh) {
                place.name_zh.clear();
            }
            if names::is_placeholder(&place.name) {
                let Some(name) = names::place_label(&place.id, true, [Some(place.name_zh.as_str())])
                else { return false };
                place.name = name.to_owned();
            }
            true
        });
        if world.admin.iter().any(|admin| admin.registration.is_none()) {
            let directory: HistoricalAdminDirectory = serde_json::from_str(include_str!(
                "../../../data/world_map/historical/france_administrative_identity_1900.json"
            ))?;
            if let Some(source) = directory.sources.into_iter().find(|source| {
                source.locator == directory.boundary_path && source.access_metadata.doi.is_some()
            }) {
                let parent_by_region: HashMap<_, _> = directory.units.into_iter()
                    .filter(|unit| Some(&unit.boundary_reference) == source.access_metadata.doi.as_ref())
                    .map(|unit| (unit.id, unit.polity_id))
                    .collect();
                for admin in &mut world.admin {
                    if let Some(polity_id) = parent_by_region.get(&admin.id).filter(|_| admin.registration.is_none()) {
                        admin.registration = Some(AdminRegistration {
                            polity_id: polity_id.clone(),
                            source_id: source.source_id.clone(),
                            source_title: source.title.clone(),
                            _source_year: source.access_metadata.year.as_ref()
                                .and_then(HistoricalAdminSourceYear::numeric_year),
                        });
                    }
                }
            }
        }
        world.index_fixed_admin()?;
        let records = std::mem::take(&mut world.initial_admin_records);
        world.initial_admin_state = world.load_admin_state(records)?;
        Ok(world)
    }

    fn index_fixed_admin(&mut self) -> io::Result<()> {
        let slots = self.admin.iter().filter_map(|admin| admin.admin_id).map(AdminId::index)
            .max().map_or(0, |last| last + 1);
        let mut fixed_admin = vec![None; slots];
        let polity_ids: HashSet<_> = self.polities.iter().map(|polity| polity.id.as_str()).collect();
        let mut stable_ids = HashSet::new();
        for (index, admin) in self.admin.iter().enumerate() {
            if admin.id.trim().is_empty() || !stable_ids.insert(&admin.id) {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!("invalid or duplicate administrative identity {}", admin.id)));
            }
            let Some(id) = admin.admin_id else { continue; };
            let row = &mut fixed_admin[id.index()];
            let [west, south, east, north] = admin.bounds;
            let valid_level = match admin.coverage {
                Some(AdministrativeCoverage::HistoricalLevel1Fallback | AdministrativeCoverage::ModernLevel1Fallback) => admin.level == Some(1),
                Some(AdministrativeCoverage::PoliticalUnitFallback) => admin.level == Some(0),
                Some(AdministrativeCoverage::HistoricalReferenceFallback) => matches!(admin.level, Some(1 | 2)),
                _ => admin.level == Some(2),
            };
            if !valid_level || row.is_some() || admin.registration().is_none()
                || admin.registered_polity_id().is_some_and(|polity_id| !polity_ids.contains(polity_id))
                || !(-180. ..=180.).contains(&west) || !(-180. ..=180.).contains(&east) || west == east
                || !(-90. ..=90.).contains(&south) || !(-90. ..=90.).contains(&north) || south >= north
                || !admin.outlines.iter().any(|ring| ring.len() >= 3)
            {
                return Err(io::Error::new(io::ErrorKind::InvalidData, format!(
                    "invalid fixed administrative ID {} for {}", id.index(), admin.id,
                )));
            }
            *row = Some(index);
        }
        self.fixed_admin = fixed_admin;
        Ok(())
    }

    pub fn fixed_admin_slots(&self) -> usize {
        self.fixed_admin.len()
    }

    pub fn fixed_admin_index(&self, id: AdminId) -> Option<usize> {
        self.fixed_admin.get(id.index()).copied().flatten()
    }

    pub fn load_admin_state(&self, records: Vec<AdminStateRecord>) -> io::Result<AdminStateTable> {
        AdminStateTable::from_records(records, self.fixed_admin_slots(),
            |id, region| self.fixed_admin_index(id).is_some_and(|index| self.admin[index].id == region))
    }

    pub fn admin_from_pixel(&self, admin: AdministrativePixel, owner: Option<usize>) -> Option<usize> {
        match admin {
            AdministrativePixel::Unmapped => None,
            AdministrativePixel::HistoricalDisplay(index) => self.admin.get(index)
                .filter(|area| area.has_legacy_pixels() && owner.and_then(|index| self.polities.get(index))
                    .is_some_and(|polity| area.belongs_to(polity)))
                .map(|_| index),
            AdministrativePixel::FixedLevel2(id) => self.fixed_admin_index(id),
        }
    }

    pub fn admin_for<'a>(&'a self, polity: &'a Polity) -> impl Iterator<Item = (usize, &'a Admin)> {
        self.admin.iter().enumerate().filter(move |(_, admin)| admin.belongs_to(polity)
            && (admin.level == Some(2) || matches!(admin.coverage, None | Some(AdministrativeCoverage::HistoricalLevel1Fallback))))
    }

    pub fn admin_parent(&self, admin: &Admin) -> Option<&Polity> {
        self.polities.iter().find(|polity| admin.belongs_to(polity))
    }

    // Historical records select the opening map. Their observation end dates do
    // not retire simulation identities; territorial changes come from admin_state.
    pub fn active_politics(date:&str)->bool { date >= POLITICAL_OPENING_DATE }

}
pub struct Index {
    cells:HashMap<(i32,i32),Vec<usize>>,
    anchors:Vec<(V3,f64)>,
}
impl Index {
    pub fn new(tiles:&[Tile])->Self {
        let mut cells=HashMap::<_,Vec<_>>::new();
        let anchors=tiles.iter().map(Tile::anchor).collect();
        for (id,tile) in tiles.iter().enumerate().skip(1) {
            let [w,s,e,n]=tile.core.map(|a|(a/5.).floor() as i32);
            for y in s..=n { for x in w..=e {cells.entry((x,y)).or_default().push(id);} }
        }
        Self {cells,anchors}
    }
    pub fn visible(&self,world:&World,camera:&Camera,size:[u32;2],prefetch:bool)->Vec<usize> {
        let extra=if prefetch {165.} else {0.};
        let angle=camera.extent(size,extra);
        let center=camera.axes[2];
        let [lon,lat]=camera.coordinates();
        let deg=angle.to_degrees();
        let polar=lat.abs()+deg>=90.;
        let dx=if polar {180.} else {(angle.sin()/lat.to_radians().cos()).clamp(0.,1.).asin().to_degrees()};
        let mut candidates=HashSet::new();
        let west=((lon-dx)/5.).floor() as i32;
        let east=((lon+dx)/5.).floor() as i32;
        for y in (((lat-deg).max(-90.))/5.).floor() as i32..=(((lat+deg).min(90.))/5.).floor() as i32 {
            for x in west..=east {
                let x=(x+36).rem_euclid(72)-36;
                if let Some(ids)=self.cells.get(&(x,y)) {candidates.extend(ids.iter().copied());}
            }
        }
        let mut result:Vec<_>=candidates.into_iter().filter_map(|id| {
            let tile=&world.tiles[id];
            let (axis,radius)=self.anchors[id];
            let max=if tile.city_ink_only {tile.city_ink_limit()} else if tile.surface_span>0 {tile.surface_max_mpp} else {
                match tile.level {1=>if prefetch {8500.} else {5900.},3 if tile.city=>if prefetch {650.} else {380.},4=>if prefetch {240.} else {180.},_=>if prefetch {1900.} else {1450.}}
            };
            let proximity=dot(axis,center);
            (camera.mpp<max && proximity>=(radius+angle).min(std::f64::consts::PI).cos()).then_some((id,proximity,tile.level))
        }).collect();
        result.sort_by(|a,b| a.2.cmp(&b.2).then_with(||b.1.total_cmp(&a.1)).then(a.0.cmp(&b.0)));
        let surface=self.region_pages(world,camera,size,&result);
        result.retain(|row|world.tiles[row.0].surface_span==0||surface.contains(&row.0));
        result.into_iter().map(|r|r.0).collect()
    }

    fn region_pages(&self,world:&World,camera:&Camera,size:[u32;2],candidates:&[(usize,f64,u32)])->Vec<usize> {
        if !candidates.iter().any(|row|world.tiles[row.0].surface_span>0) {return Vec::new();}
        let points:Vec<_>=(0..9).flat_map(|row|(0..9).filter_map(move |column|{
            let pixel=[f64::from(size[0])*column as f64/8.,f64::from(size[1])*row as f64/8.];
            camera.vector(pixel,size).map(crate::camera::geographic)
        })).collect();
        let mut best_coverage=0;
        let mut best=Vec::new();
        for span in [2,8,16] {
            let mut visible:Vec<_>=candidates.iter().filter_map(|&(id,_,_)|{
                let tile=&world.tiles[id];
                if tile.surface_span!=span || self.scissor(id,camera,size).is_none() {return None;}
                let covered=points.iter().filter(|&&point|crate::camera::inside(point,tile.core)).count();
                Some((id,covered))
            }).collect();
            visible.sort_by_key(|&(_,covered)|std::cmp::Reverse(covered));
            let count=visible.len();
            visible.truncate(6);
            let coverage=points.iter().filter(|&&point|visible.iter().any(|&(id,_)|
                crate::camera::inside(point,world.tiles[id].core))).count();
            // Keep an overview if cropped fine pages would appear as isolated patches.
            if coverage>best_coverage && (count<=6 || coverage*100>=points.len()*92) {
                best_coverage=coverage;
                best=visible.into_iter().map(|(id,_)|id).collect();
            }
            if best_coverage==points.len() {break;}
        }
        best
    }
    pub fn scissor(&self,id:usize,camera:&Camera,size:[u32;2])->Option<[u32;4]> {
        let (axis,radius)=self.anchors[id];
        let [x,y]=camera.project_vec(axis,size)?;
        let r=radius*crate::camera::EARTH/camera.mpp*1.18+3.;
        let x0=(x-r).floor().clamp(0.,f64::from(size[0])) as u32;
        let y0=(y-r).floor().clamp(0.,f64::from(size[1])) as u32;
        let x1=(x+r).ceil().clamp(0.,f64::from(size[0])) as u32;
        let y1=(y+r).ceil().clamp(0.,f64::from(size[1])) as u32;
        (x1>x0 && y1>y0).then(||[x0,y0,x1-x0,y1-y0])
    }
}

#[cfg(test)]
#[path = "world/historical_map_display.rs"]
mod tests;

#[cfg(test)]
#[test]
fn fixed_admin_raster_reads_full_width_and_keeps_legacy_ids_separate() {
    use AdministrativeIdDomain::{FixedLevel2, HistoricalAndFixed, HistoricalDisplay, Refined};
    use AdministrativePixel::Unmapped;

    let fixed = PoliticalIds { bytes: vec![7, 0, 1, 1, 0, 0, 0, 0], admin_domain: FixedLevel2 };
    let legacy = PoliticalIds { bytes: vec![7, 0, 1, 0], admin_domain: HistoricalDisplay };
    let mixed = PoliticalIds { bytes: vec![7, 0, 1, 0, 1, 1, 0, 0], admin_domain: HistoricalAndFixed };
    let id = AdminId::from_pixel(257).unwrap();
    let selected = (Some(6), AdministrativePixel::FixedLevel2(id));
    assert_eq!(fixed.at(0), selected);
    assert_eq!(fixed.at(1), (None, Unmapped));
    assert_eq!(mixed.at(0), selected);
    assert_eq!(mixed.historical_at(0), legacy.at(0).1);
    assert_eq!(legacy.at(0), (Some(6), AdministrativePixel::HistoricalDisplay(0)));

    let tile: Tile = serde_json::from_value(serde_json::json!({
        "path":"world.wcm", "source":"test", "level":0, "size":[1,1], "ids":true, "city":false, "cover":false,
        "core":[-180,-90,180,90], "bounds":[-180,-90,180,90], "group":[-180,-90,180,90],
        "mixed_admin_ids":true, "refined_admin_rows":4,
    })).unwrap();
    let mut refined = PoliticalIds { bytes: vec![0; 40], admin_domain: Refined };
    refined.bytes[..8].copy_from_slice(&[7, 1, 0, 0, 1, 0, 0, 0]);
    refined.bytes[8..10].copy_from_slice(&257_u16.to_le_bytes());
    assert_eq!(refined.historical_at(0), legacy.at(0).1);
    assert_eq!(refined.point_at(&tile, [-180., 80.]), selected);
    assert_eq!(refined.point_at(&tile, [180., 80.]), selected);
    assert_eq!(refined.point_at(&tile, [-90., 80.]), (Some(6), Unmapped));
}

pub struct Completion {
    pub pieces: crate::flag_territory::Additions,
    pub texture: Option<crate::flag_territory::PieceTexture>,
    pub id:usize,
    pub result:io::Result<Pixels>,
    pub requested:Instant,
}
pub struct Reader {
    sender:mpsc::Sender<(usize,Tile,Instant)>,
    pub inflight:Option<usize>,
    pub cover:bool,
}
impl Reader {
    pub fn new(root:PathBuf, mut pieces:crate::flag_territory::MapPieces, signature:Option<&'static [u8;8]>,cover:bool,proxy:EventLoopProxy<crate::HostEvent>)->Self {
        let (sender,receiver)=mpsc::channel::<(usize,Tile,Instant)>();
        std::thread::Builder::new().name("WWO map streaming".into()).spawn(move || {
            while let Ok((id,tile,requested))=receiver.recv() {
                let result = Pixels::read_version(&root, &tile, signature, cover);
                let (texture, changes) = result.as_ref().ok().map(|p| pieces.read(id, &tile, &p.ids)).unwrap_or_default();
                if proxy.send_event(crate::HostEvent::Map(Completion{id,result,texture,pieces:changes,requested})).is_err(){break;}
            }
        }).expect("map streaming thread");
        Self {sender,inflight:None,cover}
    }
    pub fn request(&mut self,id:usize,tile:&Tile) {
        if self.inflight.is_none() && self.sender.send((id,tile.clone(),Instant::now())).is_ok() {
            self.inflight=Some(id);
        }
    }
}

#[test]
fn fixed_districts_use_their_own_opening_flag_row() {
    use crate::state::{EmploymentReference, State, ADMIN_PALETTE_ROW_BYTES, LEGACY_PALETTE_BYTES};
    let root = std::env::var_os("WWO_DATA_DIR").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data"))
        .join("maps/regional-2026-11-14");
    let mut world = World::open(&root.join("world.json")).unwrap();
    let art = crate::politics::PoliticalVisuals::open(&root, &world).unwrap();
    world.admin = world.polities.iter().enumerate().filter(|(_, p)| p.active("1900-01-01"))
        .map(|(i, p)| serde_json::from_value(serde_json::json!({
            "id": format!("test-region-{}", p.id), "name": p.name, "admin_id": i + 1,
            "level": 2, "coverage": "historical_level2", "bounds": [0,0,1,1], "outlines": [[[0,0],[1,0],[0,1],[0,0]]],
            "registration": {"polity_id": p.id, "source_id":"test","source_title":"Fixture"}
        })).unwrap()).collect();
    world.index_fixed_admin().unwrap();
    let palette = State::new(&world).palette(&world, "1900-01-01", &art,
        &EmploymentReference::default(), &mut crate::flag_territory::TerritoryFrames::default());
    let uk = world.polities.iter().position(|p| p.id == "british_isles_1900").unwrap();
    for area in &world.admin {
        let admin = area.admin_id.unwrap().index();
        let display = usize::from(palette[LEGACY_PALETTE_BYTES + admin * ADMIN_PALETTE_ROW_BYTES + 3]);
        assert_eq!(display, admin, "{}", area.id);
        if art.record(admin - 1).visual != "uk_union_1801" {
            assert_ne!(art.record(display - 1).flag, art.record(uk).flag, "{}", area.id);
        }
    }
}
