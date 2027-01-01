use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, fs, io, num::NonZeroU16, path::{Path, PathBuf}, sync::Arc};
use crate::{diagnostics::{Diagnostic, DiagnosticReport}, formal_clock::ClockSnapshot, military_grid::MilitaryCell};

#[allow(dead_code)]
#[path = "compact.rs"]
mod map_pack;

pub const REGIONAL_MAP_RELEASE: &str = "regional-2026-11-14";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct AdminId(NonZeroU16);

impl AdminId {
    pub fn from_pixel(value: u16) -> Option<Self> {
        NonZeroU16::new(value).map(Self)
    }

    pub fn index(self) -> usize {
        usize::from(self.0.get())
    }
}

/// Append-only identities include districts absent from the currently active map.
pub(crate) fn registered_district_ids() -> io::Result<&'static BTreeSet<AdminId>> {
    static IDS: std::sync::OnceLock<Result<BTreeSet<AdminId>, Diagnostic>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| serde_json::from_slice::<BTreeMap<String, AdminId>>(include_bytes!(
        "../../../data/world_map/historical/admin_id_registry.json"))
        .map(|rows| rows.into_values().collect())
        .map_err(|error| Diagnostic::error("DISTRICT_REGISTRY_INVALID", "administrative", "world.registry",
            "历史政区引用无法核验", error).with_field("admin_id_registry")
            .embedded("data/world_map/historical/admin_id_registry.json")))
        .as_ref().map_err(|error| error.clone().into_io())
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdminState {
    pub legal_polity_id: Option<String>,
    pub controlling_government_org_id: Option<String>,
    pub occupation: Occupation,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub contested: bool,
    // A victory is not a provincial transfer. Store only the exceptional
    // controller for each occupied local site; never one vote per soldier.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) occupied_sites: Vec<(MilitaryCell, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) concessions: Vec<MilitaryConcession>,
    #[serde(default)]
    pub unrest_bp: u16,
    pub market_id: Option<String>,
    /// Fixed-basket market price index, rebuilt on restore. The baseline is 10,000.
    #[serde(skip)]
    pub(crate) price_index_bp: Option<i64>,
    pub commodity: CommodityState,
    /// Rebuilt from the loaded economy and the current player's access.
    #[serde(skip)]
    pub market_observation: Option<Arc<MarketObservation>>,
    #[serde(skip)]
    pub market_scope: Option<Arc<MarketScope>>,
    #[serde(skip)]
    pub market_quote: Option<Arc<DistrictMarketQuote>>,
    #[serde(skip)]
    quote_expired: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarketLevel {
    District,
    Regional,
    Domestic,
}

#[derive(Debug, PartialEq)]
pub struct MarketScope {
    pub level: MarketLevel,
    pub center_place: Option<String>,
    pub domestic_market_id: String,
}

/// A dated effective local price and balance for a modeled market catchment.
/// Transactions revalidate this price and physical stock against the current world.
#[derive(Clone, Debug, PartialEq)]
pub struct DistrictMarketQuote {
    pub observed_minute: i64,
    pub valid_until_minute: i64,
    pub unit: String,
    pub demand_units_per_day: f64,
    pub production_units_per_day: f64,
    pub allocated_stock_units: f64,
    pub unmet_units_per_day: f64,
    pub unit_centimes: i64,
    pub price_index_bp: i64,
}

impl DistrictMarketQuote {
    pub fn valid_at(&self, minute: i64) -> bool {
        (self.observed_minute..self.valid_until_minute).contains(&minute)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Occupation {
    #[default]
    Unknown,
    Unoccupied,
    Occupied,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BattleControlChange {
    pub admin_id: AdminId,
    pub objective: MilitaryCell,
    pub at: ClockSnapshot,
    pub previous_government_org_id: String,
    pub controlling_government_org_id: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommodityState {
    #[default]
    Unselected,
    NoCoverage {
        commodity_id: String,
    },
    NoQuote {
        commodity_id: String,
    },
    Quoted {
        commodity_id: String,
        quote_ref: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MarketQuote {
    pub quantity_milli: i64,
    pub unit_centimes: i64,
    pub amount_centimes: i64,
}

#[derive(Debug, PartialEq)]
pub struct MarketTerms {
    pub unit: String,
    pub stock_units: f64,
    pub last_settlement_hour: i64,
    pub unmet_units: Option<f64>,
    pub ask: Option<MarketQuote>,
    pub bid: Option<MarketQuote>,
}

#[derive(Debug, PartialEq)]
pub struct MarketObservation {
    pub minute: i64,
    pub terms: MarketTerms,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarketPriceRange {
    pub lowest: i64,
    pub highest: i64,
    pub unit: String,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum MarketDisplay {
    Expired,
    Unselected,
    NoAssociation,
    NoCommodity,
    NoQuote,
    ReferenceOnly,
    BidOnly,
    Modeled(i64),
    Ask(i64),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdminStateRecord {
    pub admin_id: AdminId,
    pub region_id: String,
    pub state: AdminState,
}

#[derive(Clone, Default)]
pub struct AdminStateTable {
    rows: Vec<Option<Arc<AdminState>>>,
    commodity_id: Option<String>,
    market_price_range: Option<MarketPriceRange>,
    battle_control_count: usize,
    battle_control_by_district: BTreeMap<AdminId, usize>,
    retired_governments: BTreeSet<String>,
}

/// Only dated, active fort records from the same asset as administrative districts.
#[derive(Deserialize)]
pub(crate) struct DatedFort {
    #[serde(default)] pub(crate) id: String,
    #[serde(default)] pub(crate) coordinates: Option<[f64; 2]>,
    #[serde(default)] symbol: String,
    #[serde(default)] military_facility_active: bool,
    #[serde(default)] facility_active: Option<bool>,
    #[serde(default)] from_date: String,
    #[serde(default)] to_date: String,
}
impl DatedFort {
    pub(crate) fn active(&self, date: &str) -> bool {
        (self.from_date.is_empty() || self.from_date.as_str() <= date)
            && (self.to_date.is_empty() || date < self.to_date.as_str())
    }
}

#[derive(Default)]
pub(crate) struct AdministrativeOpening {
    pub(crate) report_forts: Vec<DatedFort>,
    geography: Option<DistrictRaster>,
    water: Option<crate::water_geometry::WaterGeometry>,
    water_source: Option<PathBuf>,
    regions: BTreeMap<AdminId, String>,
    pub(crate) market_regions: BTreeMap<AdminId, MarketRegion>,
    pub(crate) places: BTreeMap<String, AdminId>,
    pub(crate) initial: Arc<AdminStateTable>,
}

/// Fixed-ID global political page. QWG water exclusions and refined ID cells
/// are already encoded in this map; historical display indices are not IDs.
struct DistrictRaster {
    size: [usize; 2],
    bounds: [f64; 4],
    bytes: Vec<u8>,
    stride: usize,
    id_offset: usize,
    refined: bool,
}

impl DistrictRaster {
    fn read(directory: &Path, catalogue: &[u8]) -> io::Result<Option<Self>> {
        #[derive(Deserialize)]
        struct Page {
            level: u32, path: String, size: [usize; 2], bounds: [f64; 4], ids: bool,
            #[serde(default)] refined_admin_rows: usize,
        }
        #[derive(Deserialize)]
        struct Catalogue { #[serde(default)] tiles: Vec<Page> }
        let file: Catalogue = serde_json::from_slice(catalogue)?;
        let Some(page) = file.tiles.into_iter().find(|p| p.level == 0 && p.ids) else { return Ok(None) };
        let [width, height] = page.size;
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid global administrative page");
        if page.path != "world.wcm" || width == 0 || height == 0 || width > 4096 || height > 4096
            || page.refined_admin_rows > 4096 - height || page.bounds != [-180., -90., 180., 90.] {
            return Err(invalid());
        }
        let pack = map_pack::Pack::open_version(&directory.join(page.path), Some(b"WWORGN1\0"))?;
        let meta = pack.block_metadata("render/polity")?;
        let (stride, id_offset, refined) = match meta.get("encoding").and_then(|v| v.as_str()) {
            Some("u16le_owner_adm2") => (4, 2, false),
            Some("u16le_owner_historical_adm2") => (8, 4, false),
            Some("u16le_owner_historical_admin_refined")
                if meta["extra_rows"].as_u64() == Some(page.refined_admin_rows as u64) => (8, 2, true),
            None if meta.is_null() => return Ok(None),
            _ => return Err(invalid()),
        };
        if !refined && page.refined_admin_rows != 0 { return Err(invalid()); }
        let bytes = pack.block("render/polity", width * (height + page.refined_admin_rows) * stride)?;
        Ok(Some(Self { size: page.size, bounds: page.bounds, bytes, stride, id_offset, refined }))
    }

    fn at(&self, [lon, lat]: [f64; 2]) -> Option<AdminId> {
        if !(-180. ..=180.).contains(&lon) || !(-90. ..=90.).contains(&lat) { return None; }
        let [w, s, e, n] = self.bounds;
        if lat < s || lat > n || (e-w < 360. && (lon < w || lon >= e)) { return None; }
        let [width, height] = self.size;
        let scale = if self.refined { 4 } else { 1 };
        let x = (((lon - w).rem_euclid(360.) / (e - w) * (width * scale) as f64) as usize).min(width * scale - 1);
        let y = (((n - lat) / (n - s) * (height * scale) as f64) as usize).min(height * scale - 1);
        let i = (x / scale + y / scale * width) * self.stride;
        let word = |i| self.bytes.get(i..i+2).map(|v| u16::from_le_bytes([v[0], v[1]]));
        if self.refined {
            let patch = usize::from(word(i+4)?) | (usize::from(word(i+6)?) << 16);
            if patch > 0 {
                let texel = width * height + (patch - 1) * scale + y % scale;
                return AdminId::from_pixel(word(texel * self.stride + (x % scale) * 2)?);
            }
        }
        AdminId::from_pixel(word(i + self.id_offset)?)
    }
}

pub(crate) struct MarketRegion {
    pub(crate) name: String,
    pub(crate) level: u8,
    pub(crate) bounds: Option<[f64; 4]>,
    dated_fallback: bool,
    registration: RegionRegistration,
}

#[derive(Deserialize, Default)]
struct RegionRegistration {
    #[serde(default)]
    polity_id: String,
    market_polity_id: Option<String>,
}

impl MarketRegion {
    pub(crate) fn polity(&self) -> Option<&str> {
        let id = self.registration.polity_id.as_str();
        (!id.is_empty()).then_some(id)
    }

    pub(crate) fn market_polity(&self) -> Option<&str> {
        self.registration.market_polity_id.as_deref().or_else(|| self.polity())
    }
}

#[derive(PartialEq)]
pub(crate) struct MarketStatus {
    pub(crate) unrest_bp: u16,
    pub(crate) quote_expired: bool,
    pub(crate) market_id: String,
    pub(crate) commodity: CommodityState,
    pub(crate) observation: Option<Arc<MarketObservation>>,
    pub(crate) scope: Option<Arc<MarketScope>>,
    pub(crate) price_index_bp: Option<i64>,
    pub(crate) quote: Option<Arc<DistrictMarketQuote>>,
}

impl AdministrativeOpening {
    #[cfg(test)]
    pub(crate) fn set_district_sample(&mut self, bounds: [f64; 4], width: usize, cells: &[u16]) {
        assert_eq!(cells.len() % width, 0);
        self.geography = Some(DistrictRaster {
            size: [width, cells.len() / width], bounds, stride: 2, id_offset: 0, refined: false,
            bytes: cells.iter().flat_map(|v| v.to_le_bytes()).collect(),
        });
    }

    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        let mut opening = Self::decode(&bytes)?;
        // A source installation may contain just the administrative catalogue.
        // Its explicit place and controller records still apply.
        opening.geography = match DistrictRaster::read(path.parent().unwrap_or(Path::new(".")), &bytes) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            result => result?,
        };
        Ok(opening)
    }

    pub(crate) fn decode(bytes: &[u8]) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Region {
            id: String,
            admin_id: Option<AdminId>,
            #[serde(default)]
            name: String,
            #[serde(default)]
            name_zh: String,
            #[serde(default)]
            level: u8,
            bounds: Option<[f64; 4]>,
            coverage: Option<String>,
            #[serde(default)]
            registration: RegionRegistration,
        }

        #[derive(Deserialize)]
        struct Asset {
            admin: Vec<Region>,
            #[serde(default)] places: Vec<DatedFort>,
            #[serde(default)]
            admin_id_registry: BTreeMap<String, AdminId>,
            #[serde(default)]
            admin_state: Vec<AdminStateRecord>,
            #[serde(default)]
            administrative_places: BTreeMap<String, AdminId>,
        }

        let file: Asset = serde_json::from_slice(bytes)?;
        let mut regions = BTreeMap::new();
        for (name, id) in file.admin_id_registry {
            if regions.insert(id, name).is_some() { return Err(invalid_state(id)); }
        }
        let mut active = BTreeMap::new();
        let mut market_regions = BTreeMap::new();
        for row in file.admin {
            let Some(id) = row.admin_id else { continue; };
            if regions.entry(id).or_insert_with(|| row.id.clone()).as_str() != row.id.as_str()
                || active.insert(id, row.id).is_some()
            { return Err(invalid_state(id)); }
            market_regions.insert(id, MarketRegion {
                name: if row.name_zh.is_empty() { row.name } else { row.name_zh },
                dated_fallback: row.coverage.as_deref() == Some("historical_reference_fallback"),
                level: row.level, bounds: row.bounds, registration: row.registration,
            });
        }
        if let Some(id) = file.administrative_places.values().find(|id| !active.contains_key(*id)) {
            return Err(invalid_state(*id));
        }
        let size = regions.last_key_value().map_or(0, |(id, _)| id.index() + 1);
        let mut records = file.admin_state;
        let recorded: BTreeSet<_> = records.iter().map(|row| row.admin_id).collect();
        records.extend(active.iter().filter(|(id, _)| !recorded.contains(id)).map(|(&admin_id, region_id)| {
            AdminStateRecord { admin_id, region_id: region_id.clone(), state: AdminState::default() }
        }));
        let initial = AdminStateTable::from_records(records, size,
            |id, region| active.get(&id).is_some_and(|name| name == region))?;
        let report_forts = file.places.into_iter().filter(|p| p.symbol == "fort" && p.military_facility_active
            && p.facility_active != Some(false)).collect();
        Ok(Self { report_forts, geography: None, water: None, water_source: None, regions, market_regions, places: file.administrative_places, initial: Arc::new(initial) })
    }

    pub(crate) fn bind_water_geometry(&mut self, path: &Path) -> io::Result<()> {
        self.water_source = Some(path.to_owned());
        self.water = match crate::water_geometry::WaterGeometry::open(path) {
            Ok(water) => Some(water),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(())
    }

    pub(crate) fn water_geometry_path(&self) -> Option<&Path> {
        self.water_source.as_deref()
    }

    pub(crate) fn has_road_geography(&self)->bool {
        self.water.is_some() && self.geography.is_some()
    }

    pub(crate) fn crossing_water(&self,from:[f64;2],to:[f64;2])->io::Result<bool> {
        self.water.as_ref().ok_or_else(||io::Error::new(io::ErrorKind::NotFound,
            "bridge site requires formal QWG water geometry"))?.water_segment(from,to)
    }

    pub(crate) fn land_segment(&self, start: [f64; 2], end: [f64; 2]) -> io::Result<bool> {
        self.water.as_ref().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound,
            "land march requires the formal QWG water geometry"))?.land_segment(start, end)
    }

    pub(crate) fn district_at(&self, point: [f64; 2]) -> Option<AdminId> {
        self.geography.as_ref()?.at(point).filter(|id| self.market_regions.contains_key(id))
    }

    // Supercover of an engineering alignment on the existing administrative
    // grid. Include both sides of a boundary and all cells touching a corner.
    pub(crate) fn districts_on_alignment(&self,points:&[[f64;2]])->Option<BTreeSet<AdminId>> {
        let g=self.geography.as_ref()?;
        let scale=if g.refined {4.} else {1.};
        let [w,s,e,n]=g.bounds;
        let step=[(e-w)/(g.size[0] as f64*scale),(n-s)/(g.size[1] as f64*scale)];
        let grid=|p:[f64;2]|[(p[0]-w)/step[0],(n-p[1])/step[1]];
        let mut result=BTreeSet::new();
        for pair in points.windows(2) {
            if (pair[0][0]-pair[1][0]).abs()>180. {return None;}
            let a=grid(pair[0]);
            let b=grid(pair[1]);
            let mut cuts=vec![0.,1.];
            for k in 0..2 {
                if a[k]==b[k] {continue;}
                for line in a[k].min(b[k]).ceil() as i32..=a[k].max(b[k]).floor() as i32 {
                    cuts.push((f64::from(line)-a[k])/(b[k]-a[k]));
                }
            }
            cuts.sort_by(f64::total_cmp);
            for t in cuts.iter().copied().chain(cuts.windows(2).map(|v|(v[0]+v[1])*0.5)) {
                let x=a[0]+(b[0]-a[0])*t;
                let y=a[1]+(b[1]-a[1])*t;
                for i in (x-1e-9).floor() as i32..=(x+1e-9).floor() as i32 {
                    for j in (y-1e-9).floor() as i32..=(y+1e-9).floor() as i32 {
                        result.insert(self.district_at([w+(f64::from(i)+0.5)*step[0],n-(f64::from(j)+0.5)*step[1]])?);
                    }
                }
            }
        }
        (!result.is_empty()).then_some(result)
    }

    pub(crate) fn district_for_place(&self, place: &str, point: Option<[f64; 2]>) -> Option<AdminId> {
        self.places.get(place).copied().or_else(|| self.district_at(point?))
    }

    /// The dated station register can put a border terminal on the opposite
    /// side of a generalized political pixel. Only a single compatible
    /// registered level-two district with bounds covering that station can
    /// disambiguate it. Ownership is always read separately from live state.
    pub(crate) fn station_district(&self, network: &crate::transport::TransportNetwork, place: &str) -> Option<AdminId> {
        if let Some(&id) = self.places.get(place) { return Some(id); }
        let point = network.node_coordinates(place)?;
        let sampled = self.district_at(point);
        if !network.dated_rail_station(place) { return sampled; }
        let unit = network.unit_at(place)?;
        let same_polity = |r: &MarketRegion| r.polity().map(|p| p.strip_prefix("state:").unwrap_or(p)) == Some(unit);
        if sampled.is_some_and(|id| self.market_regions.get(&id).is_some_and(same_polity)) { return sampled; }
        let [x, y] = point;
        let mut candidates = self.market_regions.iter().filter(|(_, r)| r.level == 2 && same_polity(r)
            && r.bounds.is_some_and(|[w,s,e,n]| (s..=n).contains(&y) && if w <= e { (w..=e).contains(&x) } else { x >= w || x <= e }));
        let (&id, _) = candidates.next()?;
        candidates.next().is_none().then_some(id)
    }

    pub(crate) fn region_id(&self, id: AdminId) -> Option<&str> {
        self.regions.get(&id).map(String::as_str)
    }

    pub(crate) fn merge(&self, current: &AdminStateTable, records: Vec<AdminStateRecord>) -> io::Result<AdminStateTable> {
        let size = self.regions.last_key_value().map_or(0, |(id, _)| id.index() + 1);
        let mut pending = AdminStateTable::from_records(records, size,
            |id, region| self.regions.get(&id).is_some_and(|name| name == region))?;
        let records = self.regions.iter().filter_map(|(&id, region_id)| {
            let state = pending.rows.get_mut(id.index()).and_then(Option::take)
                .map(Arc::unwrap_or_clone)
                .or_else(|| current.get(id).cloned())?;
            Some(AdminStateRecord { admin_id: id, region_id: region_id.clone(), state })
        }).collect();
        let mut merged = AdminStateTable::from_records(records, size, |_, _| true)?;
        merged.battle_control_count = current.battle_control_count;
        merged.battle_control_by_district.clone_from(&current.battle_control_by_district);
        merged.retired_governments = current.retired_governments.clone();
        Ok(merged)
    }

    pub(crate) fn records(&self, table: &AdminStateTable) -> Vec<AdminStateRecord> {
        self.regions.iter().filter_map(|(&id, region_id)| Some(AdminStateRecord {
            admin_id: id, region_id: region_id.clone(), state: table.get(id)?.clone(),
        })).collect()
    }

    /// A registered dependent or belligerent polity need not provide an opening
    /// controller. An absent polity is a different error from that legal case.
    pub(crate) fn opening_polity_diagnostics<'a>(
        &self,
        polity_status: impl Fn(&str) -> Option<bool>,
        government: impl Fn(&str) -> Option<&'a str>,
    ) -> io::Result<Vec<Diagnostic>> {
        let mut diagnostics = Vec::new();
        if self.market_regions.is_empty() { return Ok(diagnostics); }
        #[derive(Deserialize)]
        struct MapRegions { political_map_regions: Vec<MapRegion> }
        #[derive(Deserialize)]
        struct MapRegion { id: String, is_world_map_display_only: bool }
        #[derive(Deserialize)]
        struct Visuals { territories: BTreeMap<String, Territory> }
        #[derive(Deserialize)]
        struct Territory { candidate_only_before: Option<String> }
        let regions: MapRegions = serde_json::from_slice(include_bytes!(
            "../../../data/presentation/arabia_political_map_regions_1900.json"))?;
        let visuals: Visuals = serde_json::from_slice(include_bytes!(
            "../../../data/world_map/historical/political_visuals_1900.json"))?;
        let display_regions: BTreeSet<_> = regions.political_map_regions.iter()
            .filter(|row| row.is_world_map_display_only)
            .map(|row| row.id.as_str())
            .chain(visuals.territories.keys().filter(|id| id.starts_with("map_authority:")).map(String::as_str))
            .collect();
        for (&id, region_id) in &self.regions {
            let state = self.initial.get(id);
            let region = self.market_regions.get(&id);
            let references = [
                ("legal_polity_id", state.and_then(|s| s.legal_polity_id.as_deref())),
                ("registration.polity_id", region.and_then(MarketRegion::polity)),
                ("registration.market_polity_id", region.and_then(|r| r.registration.market_polity_id.as_deref())),
            ];
            for (field, polity) in references {
                let Some(polity) = polity else { continue; };
                // Map-only registrations and dated source crosswalks do not
                // establish opening sovereignty or create a domestic market.
                let geographic_reference = match field {
                    "registration.polity_id" => display_regions.contains(polity),
                    "registration.market_polity_id" => visuals.territories.get(polity)
                        .and_then(|row| row.candidate_only_before.as_deref())
                        .is_some_and(|date| crate::formal_bootstrap::START_DATE < date),
                    _ => false,
                };
                if geographic_reference { continue; }
                match polity_status(polity) {
                    None => diagnostics.push(Diagnostic::error(
                        "ADMIN_POLITY_MISSING", "administrative", "bootstrap.administration",
                        "政区法定归属、政府绑定或市场归属无法解析", "显式政体 ID 未在开局世界登记",
                    ).with_record(region_id.clone()).with_field(field).with_dependency(polity)),
                    Some(true) if field == "legal_polity_id" && government(polity).is_none() => {
                        diagnostics.push(Diagnostic::error(
                            "ADMIN_GOVERNMENT_MISSING", "administrative", "bootstrap.administration",
                            "政区无法绑定法定主权政府；行政与财政权限缺失", "已登记的独立政体缺少开局政府映射",
                        ).with_record(region_id.clone()).with_field("legal_polity_id.government")
                            .with_dependency(polity));
                    }
                    _ => (),
                }
            }
        }
        Ok(diagnostics)
    }

    pub(crate) fn bind_opening_governments<'a>(
        &mut self,
        government: impl Fn(&str) -> Option<&'a str>,
        is_registered: impl Fn(&str) -> bool,
    ) -> io::Result<()> {
        let mut report = DiagnosticReport::new("bootstrap.administration");
        for (index, row) in self.initial.rows.iter().enumerate() {
            let Some(row) = row else { continue; };
            for (field, controller) in [
                ("controlling_government_org_id", row.controlling_government_org_id.as_deref()),
                ("legal_polity_id.government", row.legal_polity_id.as_deref().and_then(&government)),
            ] {
                if let Some(controller) = controller.filter(|id| !is_registered(id)) {
                    let record = AdminId::from_pixel(index as u16).and_then(|id| self.region_id(id))
                        .map(str::to_owned).unwrap_or_else(|| format!("admin:{index}"));
                    report.push(Diagnostic::error(
                        "ADMIN_GOVERNMENT_UNREGISTERED", "administrative", "bootstrap.administration",
                        "政区控制权无法绑定；政府命令与税收归属失效", "显式或法定政体映射的政府 ID 未登记",
                    ).with_record(record).with_field(field).with_dependency(controller));
                }
            }
        }
        if report.has_errors() { return Err(report.into_io()); }
        let table = Arc::make_mut(&mut self.initial);
        for (index, row) in table.rows.iter_mut().enumerate() {
            let Some(row) = row else { continue };
            if row.controlling_government_org_id.is_some() { continue; }
            // A dated boundary can identify the opening administration without
            // establishing legal title. Never infer control from a market alias.
            let controller = row.legal_polity_id.as_deref().and_then(&government).or_else(|| {
                if row.legal_polity_id.is_some() || row.contested || row.occupation == Occupation::Occupied {
                    return None;
                }
                let region = self.market_regions.get(&AdminId::from_pixel(index as u16)?)?;
                if !region.dated_fallback { return None; }
                let polity = region.polity()?;
                government(polity).or_else(|| government(&format!("state:{polity}")))
                    .filter(|org| is_registered(org))
            });
            if let Some(controller) = controller {
                let row = Arc::make_mut(row);
                row.controlling_government_org_id = Some(controller.to_owned());
                if row.occupation == Occupation::Unknown {
                    row.occupation = Occupation::Unoccupied;
                }
            }
        }
        Ok(())
    }
}

impl AdminStateTable {
    pub fn from_records(
        records: Vec<AdminStateRecord>,
        size: usize,
        is_registered: impl Fn(AdminId, &str) -> bool,
    ) -> io::Result<Self> {
        if records.is_empty() {
            return Ok(Self::default());
        }
        let mut rows: Vec<_> = std::iter::repeat_with(|| None).take(size).collect();
        let mut commodity_id = None;
        for AdminStateRecord {
            admin_id,
            region_id,
            mut state,
        } in records
        {
            let Some(row) = rows.get_mut(admin_id.index()).filter(|row| row.is_none()) else {
                return Err(invalid_state(admin_id));
            };
            if !is_registered(admin_id, &region_id) || !state.valid_references() {
                return Err(invalid_state(admin_id));
            }
            if let Some(selected) = state.commodity.id() {
                if commodity_id.get_or_insert_with(|| selected.to_owned()).as_str() != selected {
                    return Err(invalid_state(admin_id));
                }
            }
            state.market_observation = None;
            state.price_index_bp = None;
            state.market_scope = None;
            state.market_quote = None;
            state.quote_expired = false;
            *row = Some(Arc::new(state));
        }
        Ok(Self { rows, commodity_id, ..Self::default() })
    }

    pub fn get(&self, id: AdminId) -> Option<&AdminState> {
        self.rows.get(id.index())?.as_deref()
    }

    pub(crate) fn occupied_districts(&self) -> impl Iterator<Item = (AdminId, &AdminState)> {
        self.rows.iter().enumerate().filter_map(|(i, row)| {
            let state = row.as_deref()?;
            (state.occupation == Occupation::Occupied).then_some((AdminId::from_pixel(i.try_into().ok()?)?, state))
        })
    }

    pub(crate) fn controlled_by<'a>(&'a self, organization: &'a str) -> impl Iterator<Item = AdminId> + 'a {
        self.rows.iter().enumerate().filter_map(move |(index, row)| {
            let row = row.as_deref()?;
            if row.controlling_government_org_id.as_deref() != Some(organization) { return None; }
            AdminId::from_pixel(index as u16)
        })
    }

    pub(crate) fn set_control(&mut self, id: AdminId, organization: &str, occupation: Occupation) {
        let row = Arc::make_mut(self.rows[id.index()].as_mut().expect("validated administrative ID"));
        if row.controlling_government_org_id.as_deref() != Some(organization) {
            row.occupied_sites.clear();
        }
        row.controlling_government_org_id = Some(organization.to_owned());
        row.occupation = occupation;
    }

    /// A bilateral settlement extinguishes only the signatories' local claims.
    /// Neither foreign concessions nor another government's positions are bargained away.
    pub(crate) fn settle_control(&mut self, id: AdminId, from: &str, to: &str) {
        let row = Arc::make_mut(self.rows[id.index()].as_mut().expect("validated administrative ID"));
        row.occupied_sites.retain(|(_, holder)| holder != from && holder != to);
        row.controlling_government_org_id = Some(to.to_owned());
        row.occupation = Occupation::Unoccupied;
    }

    pub(crate) fn withdraw_bilateral_sites(table: &mut Arc<Self>, parties: &[String; 2]) {
        for side in 0..2 {
            let home = &parties[side];
            let other = &parties[1-side];
            let districts: Vec<_> = table.controlled_by(home).filter(|&id| table.get(id)
                .is_some_and(|s| s.occupied_sites.iter().any(|(_, who)| who == other))).collect();
            for id in districts {
                let row = Arc::make_mut(table).rows[id.index()].as_mut().unwrap();
                Arc::make_mut(row).occupied_sites.retain(|(_, who)| who != other);
            }
        }
    }

    pub(crate) fn battle_control_count(&self) -> usize { self.battle_control_count }

    pub(crate) fn battle_control_by_district(&self) -> &BTreeMap<AdminId, usize> { &self.battle_control_by_district }

    pub(crate) fn restore_battle_control_counts(&mut self, counts: BTreeMap<AdminId, usize>) -> bool {
        let total = counts.iter().try_fold(0usize, |sum, (&id, &count)| {
            if count == 0 || self.get(id).is_none() { return None; }
            sum.checked_add(count)
        });
        let Some(total) = total.filter(|&count| count < usize::MAX) else { return false };
        self.battle_control_count = total;
        self.battle_control_by_district = counts;
        true
    }

    pub(crate) fn retire_government(&mut self, organization: &str) {
        self.retired_governments.insert(organization.to_owned());
    }

    pub(crate) fn has_controller(&self, government: &str) -> bool {
        self.rows.iter().flatten().any(|state| {
            state.controlling_government_org_id.as_deref() == Some(government)
        })
    }

    pub(crate) fn set_contested(table: &mut Arc<Self>, id: AdminId, contested: bool) {
        if table.get(id).is_some_and(|row| row.contested != contested) {
            let row = Arc::make_mut(table).rows[id.index()].as_mut().unwrap();
            Arc::make_mut(row).contested = contested;
        }
    }

    pub(crate) fn apply_battle_control(table: &mut Arc<Self>, change: &BattleControlChange) -> bool {
        let id = change.admin_id;
        if table.retired_governments.contains(&change.controlling_government_org_id)
            || table.get(id).and_then(|state| state.controlling_government_org_id.as_deref())
            != Some(change.previous_government_org_id.as_str())
        {
            return false;
        }
        let Some(next) = table.battle_control_count.checked_add(1) else { return false };
        let table = Arc::make_mut(table);
        table.set_control(id, &change.controlling_government_org_id, Occupation::Occupied);
        table.battle_control_count = next;
        *table.battle_control_by_district.entry(id).or_default() += 1;
        true
    }

    pub fn commodity_id(&self) -> Option<&str> {
        self.commodity_id.as_deref()
    }

    pub fn market_price_range(&self) -> Option<&MarketPriceRange> {
        self.market_price_range.as_ref()
    }

    pub fn map_colors_changed(
        &self,
        other: &Self,
        market_color: impl Fn(&Self, &AdminState) -> [u8; 4],
    ) -> bool {
        let same_range = self.market_price_range == other.market_price_range;
        self.rows.len() != other.rows.len()
            || self.rows.iter().zip(&other.rows).any(|(previous, current)| match (previous, current) {
                (None, None) => false,
                (Some(previous), Some(current)) if same_range && Arc::ptr_eq(previous, current) => false,
                (Some(previous), Some(current)) => previous.legal_polity_id != current.legal_polity_id
                    || previous.controlling_government_org_id != current.controlling_government_org_id
                    || previous.occupation != current.occupation
                    || previous.contested != current.contested
                    || market_color(self, previous) != market_color(other, current),
                _ => true,
            })
    }

    pub fn is_empty(&self) -> bool { self.rows.is_empty() }

    pub(crate) fn update_markets(
        &mut self,
        commodity: Option<&str>,
        previous: Option<&BTreeMap<AdminId, Arc<MarketStatus>>>,
        markets: &BTreeMap<AdminId, Arc<MarketStatus>>,
    ) {
        let mut prices = markets.values().filter_map(|market| {
            if market.quote_expired { return None; }
            if let Some(quote) = &market.quote {
                return Some((quote.unit_centimes, quote.unit.as_str()));
            }
            let terms = &market.observation.as_ref()?.terms;
            Some((terms.ask?.unit_centimes, terms.unit.as_str()))
        });
        self.market_price_range = prices.next().map(|(first, unit)| {
            let (lowest, highest) = prices.fold((first, first), |(lowest, highest), (price, _)| {
                (lowest.min(price), highest.max(price))
            });
            MarketPriceRange { lowest, highest, unit: unit.to_owned() }
        });
        if let Some(previous) = previous.filter(|_| self.commodity_id() == commodity) {
            for (&id, market) in markets {
                if previous.get(&id) != Some(market) {
                    self.update_market_row(id, commodity, Some(market.as_ref()));
                }
            }
            for &id in previous.keys() {
                if !markets.contains_key(&id) {
                    self.update_market_row(id, commodity, None);
                }
            }
            return;
        }

        // A new commodity or a restored table can change even rows without a market.
        self.commodity_id = commodity.map(str::to_owned);
        for (index, state) in self.rows.iter_mut().enumerate() {
            let Some(state) = state else { continue; };
            let market = AdminId::from_pixel(index as u16).and_then(|id| markets.get(&id));
            Self::set_market(state, commodity, market.map(Arc::as_ref));
        }
    }

    fn update_market_row(&mut self, id: AdminId, commodity: Option<&str>, market: Option<&MarketStatus>) {
        if let Some(state) = self.rows.get_mut(id.index()).and_then(Option::as_mut) {
            Self::set_market(state, commodity, market);
        }
    }

    fn set_market(state: &mut Arc<AdminState>, commodity: Option<&str>, market: Option<&MarketStatus>) {
        let same_commodity = match market {
            Some(market) => state.commodity == market.commodity,
            None => match (&state.commodity, commodity) {
                (CommodityState::Unselected, None) => true,
                (CommodityState::NoCoverage { commodity_id }, Some(id)) => commodity_id == id,
                _ => false,
            },
        };
        let observation = market.and_then(|market| market.observation.as_ref());
        let scope = market.and_then(|market| market.scope.as_ref());
        let index = market.and_then(|market| market.price_index_bp);
        let quote = market.and_then(|market| market.quote.as_ref());
        let quote_expired = market.is_some_and(|market| market.quote_expired);
        let unrest = market.map_or(0,|m| m.unrest_bp);
        if state.unrest_bp == unrest && state.market_id.as_deref() == market.map(|market| market.market_id.as_str())
            && same_commodity && state.market_observation.as_ref() == observation
            && state.market_scope.as_ref() == scope && state.price_index_bp == index
            && state.market_quote.as_ref() == quote && state.quote_expired == quote_expired
        {
            return;
        }

        let state = Arc::make_mut(state);
        state.unrest_bp = unrest;
        state.market_id = market.map(|market| market.market_id.clone());
        state.commodity = market.map(|market| market.commodity.clone()).unwrap_or_else(|| {
            commodity.map_or(CommodityState::Unselected, |id| CommodityState::NoCoverage { commodity_id: id.to_owned() })
        });
        state.market_observation = observation.cloned();
        state.market_scope = scope.cloned();
        state.price_index_bp = index;
        state.market_quote = quote.cloned();
        state.quote_expired = quote_expired;
    }
}

impl CommodityState {
    fn id(&self) -> Option<&str> {
        match self {
            Self::Unselected => None,
            Self::NoCoverage { commodity_id } | Self::NoQuote { commodity_id }
                | Self::Quoted { commodity_id, .. } => Some(commodity_id),
        }
    }
}

impl AdminState {
    pub fn market_display(&self) -> MarketDisplay {
        if matches!(self.commodity, CommodityState::Unselected) {
            return MarketDisplay::Unselected;
        }
        if self.market_id.is_none() {
            return MarketDisplay::NoAssociation;
        }
        if let Some(quote) = &self.market_quote {
            if self.quote_expired { return MarketDisplay::Expired; }
            return MarketDisplay::Modeled(quote.unit_centimes);
        }
        if let Some(observation) = &self.market_observation {
            if let Some(quote) = observation.terms.ask {
                return MarketDisplay::Ask(quote.unit_centimes);
            }
            if observation.terms.bid.is_some() {
                return MarketDisplay::BidOnly;
            }
        }
        match self.commodity {
            CommodityState::Quoted { .. } => MarketDisplay::ReferenceOnly,
            CommodityState::NoCoverage { .. } => MarketDisplay::NoCommodity,
            _ => MarketDisplay::NoQuote,
        }
    }

    fn valid_references(&self) -> bool {
        let mut seen = BTreeSet::new();
        if self.occupied_sites.iter().any(|(cell, who)| cell.size_km != 5 || !cell.is_valid()
            || who.trim().is_empty() || !seen.insert(*cell)
            || self.controlling_government_org_id.as_ref() == Some(who)) { return false; }
        seen.clear();
        if self.concessions.iter().any(|lease| lease.cell.size_km != 5 || !lease.cell.is_valid()
            || lease.reserve.trim().is_empty() || lease.host.is_empty() || lease.foreign.is_empty()
            || lease.host == lease.foreign || lease.branch.as_str().is_empty() || !seen.insert(lease.cell)) {
            return false;
        }
        [
            &self.legal_polity_id,
            &self.controlling_government_org_id,
            &self.market_id,
        ]
        .into_iter()
        .flatten()
        .all(|id| !id.trim().is_empty())
            && match &self.commodity {
                CommodityState::Unselected => true,
                CommodityState::NoCoverage { commodity_id }
                | CommodityState::NoQuote { commodity_id } => !commodity_id.trim().is_empty(),
                CommodityState::Quoted {
                    commodity_id,
                    quote_ref,
                } => {
                    self.market_id.is_some()
                        && !commodity_id.trim().is_empty()
                        && !quote_ref.trim().is_empty()
                }
            }
    }
}

fn invalid_state(id: AdminId) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("invalid administrative state for ID {}", id.index()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_admin_state_uses_full_ids_and_rejects_invalid_rows() {
        let id = AdminId::from_pixel(257).unwrap();
        let record = |admin_id, region_id: &str| AdminStateRecord {
            admin_id,
            region_id: region_id.to_owned(),
            state: AdminState::default(),
        };
        let build = |rows| {
            AdminStateTable::from_records(rows, 258, |candidate, region| {
                candidate == id && region == "test_area"
            })
        };
        let table = build(vec![record(id, "test_area")]).unwrap();

        assert_eq!(table.get(id).unwrap().occupation, Occupation::Unknown);
        assert!(table.get(AdminId::from_pixel(1).unwrap()).is_none());
        assert!(AdminId::from_pixel(0).is_none());
        assert!(build(vec![record(id, "test_area"), record(id, "test_area")]).is_err());
        assert!(build(vec![record(id, "different_area")]).is_err());
        assert!(build(vec![record(AdminId::from_pixel(256).unwrap(), "test_area")]).is_err());
    }

    #[test]
    fn removing_market_coverage_clears_the_market_and_quote() {
        let id = AdminId::from_pixel(257).unwrap();
        let unbound = AdminId::from_pixel(1).unwrap();
        let mut table = AdminStateTable::from_records(
            vec![
                AdminStateRecord {
                    admin_id: id,
                    region_id: "test_area".into(),
                    state: AdminState {
                        legal_polity_id: Some("polity".into()),
                        ..AdminState::default()
                    },
                },
                AdminStateRecord {
                    admin_id: unbound,
                    region_id: "unbound_area".into(),
                    state: AdminState::default(),
                },
            ],
            258,
            |_, _| true,
        )
        .unwrap();
        let quoted = CommodityState::Quoted {
            commodity_id: "bread".into(),
            quote_ref: "market:test:bread".into(),
        };
        let markets = BTreeMap::from([(
            id,
            Arc::new(MarketStatus {
                unrest_bp: 0,
                market_id: "market:test".into(),
                quote_expired: false,
                commodity: quoted.clone(),
                observation: None,
                scope: None,
                price_index_bp: None,
                quote: None,
            }),
        )]);
        table.update_markets(Some("bread"), None, &markets);
        assert_eq!(table.get(id).unwrap().commodity, quoted);
        assert_eq!(table.get(id).unwrap().market_id.as_deref(), Some("market:test"));

        let previous = table.clone();
        let no_quote = CommodityState::NoQuote { commodity_id: "bread".into() };
        let updated = BTreeMap::from([(
            id,
            Arc::new(MarketStatus {
                unrest_bp: 0,
                market_id: "market:test".into(), commodity: no_quote.clone(), observation: None,
                quote_expired: false,
                scope: None, price_index_bp: None, quote: None,
            }),
        )]);
        table.update_markets(Some("bread"), Some(&markets), &updated);
        assert_eq!(table.get(id).unwrap().commodity, no_quote);
        assert_eq!(table.get(id).unwrap().market_id.as_deref(), Some("market:test"));

        table.update_markets(Some("bread"), Some(&updated), &BTreeMap::new());
        let state = table.get(id).unwrap();
        assert_eq!(state.market_id, None);
        assert_eq!(state.commodity, CommodityState::NoCoverage { commodity_id: "bread".into() });
        assert_eq!(state.legal_polity_id.as_deref(), Some("polity"));
        assert_eq!(previous.get(id).unwrap().commodity, quoted);
        assert!(std::ptr::eq(table.get(unbound).unwrap(), previous.get(unbound).unwrap()));
    }
}

/// Foreign use of an existing host reserve. The district's legal title and
/// controller are not derived from a lease. Its source must still be active.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MilitaryConcession {
    pub(crate) reserve: String,
    pub(crate) cell: MilitaryCell,
    pub(crate) host: String,
    pub(crate) foreign: String,
    pub(crate) branch: crate::formal_bootstrap::market_party::OrgId,
}

impl MilitaryConcession {
    pub(crate) fn permits(&self, mover: &str, cell: MilitaryCell, war: bool) -> bool {
        mover != self.host || cell != self.cell || war
    }
}

impl AdminState {
    pub fn occupation_restricts_recruitment(&self) -> bool {
        self.contested || self.occupation == Occupation::Occupied
    }

    /// Residents are slot zero of a government. Alienation removes only
    /// their share of the local tax base; do not reassign it to another payer.
    pub(crate) fn collectible_share_bp(&self, residents: Option<&crate::org_core::Faction>) -> u16 {
        if self.contested { return 0; }
        if self.occupation != Occupation::Occupied { return 10_000; }
        residents.map_or(0, |f| {
            10_000 - u16::from(f.discontent.get()) * u16::from(f.control.get())
        })
    }
}

impl AdminStateTable {
    pub(crate) fn concessions(&self) -> impl Iterator<Item=(AdminId,&MilitaryConcession)> {
        self.rows.iter().enumerate().filter_map(|(i,row)| {
            Some((AdminId::from_pixel(i.try_into().ok()?)?,row.as_ref()?))
        }).flat_map(|(id,row)| row.concessions.iter().map(move |lease| (id,lease)))
    }

    pub(crate) fn grant_concession(table: &mut Arc<Self>, district: AdminId, lease: MilitaryConcession) -> bool {
        let Some(row) = table.get(district) else { return false };
        if row.controlling_government_org_id.as_ref() != Some(&lease.host) || row.contested
            || row.occupation == Occupation::Occupied || lease.host == lease.foreign
            || lease.cell.size_km != 5 || !lease.cell.is_valid()
            || row.concessions.iter().any(|x| x.cell == lease.cell || x.reserve == lease.reserve) {
            return false;
        }
        let row = Arc::make_mut(table).rows[district.index()].as_mut().unwrap();
        let rows = &mut Arc::make_mut(row).concessions;
        rows.push(lease);
        rows.sort_by_key(|r| r.cell);
        true
    }

    pub(crate) fn release_concession(table: &mut Arc<Self>, id: &str) {
        if !table.rows.iter().flatten().any(|r| r.concessions.iter().any(|x| x.reserve == id)) { return; }
        for row in Arc::make_mut(table).rows.iter_mut().flatten() {
            if row.concessions.iter().any(|x| x.reserve == id) {
                Arc::make_mut(row).concessions.retain(|x| x.reserve != id);
            }
        }
    }

    /// None = invalid claim. Some(false) = recorded a local change only.
    /// Existing native territorial replay accepts only the resulting transfer.
    pub(crate) fn capture_site(table: &mut Arc<Self>, change: &BattleControlChange,
        keys: &BTreeSet<MilitaryCell>) -> Option<bool>
    {
        let district = change.admin_id;
        let cell = match change.objective.size_km {
            5 => change.objective,
            1 => change.objective.parent()?, // legacy active battle only
            _ => return None,
        };
        let claimant = &change.controlling_government_org_id;
        let current = table.get(district)?;
        if current.controlling_government_org_id.as_ref() != Some(&change.previous_government_org_id)
            || claimant == &change.previous_government_org_id || claimant.trim().is_empty()
            || table.retired_governments.contains(claimant) || !cell.is_valid() || !keys.contains(&cell)
            || current.concessions.iter().any(|l| l.cell == cell) { return None; }
        let row = Arc::make_mut(table).rows[district.index()].as_mut()?;
        let sites = &mut Arc::make_mut(row).occupied_sites;
        sites.retain(|(site, _)| *site != cell && keys.contains(site));
        sites.push((cell, claimant.clone()));
        sites.sort_by_key(|(key, _)| *key);
        let held = sites.iter().filter(|(_, who)| who == claimant).count();
        if held <= keys.len() / 2 { return Some(false); }
        Some(Self::apply_battle_control(table, change))
    }
}

#[cfg(test)]
mod p75_occupation {
    use super::*;
    fn table() -> (AdminId, Arc<AdminStateTable>, BTreeSet<MilitaryCell>) {
        let id = AdminId::from_pixel(13).unwrap();
        let state = AdminState {
            legal_polity_id: Some("lawful".into()), occupation: Occupation::Unoccupied,
            controlling_government_org_id: Some("home".into()), ..Default::default()
        };
        let table = AdminStateTable::from_records(vec![AdminStateRecord {
            admin_id: id, region_id: "r".into(), state,
        }], 14, |_,_| true).unwrap();
        let keys = (0..4).map(|x| MilitaryCell::at([10. + f64::from(x)*0.2, 10.], 5).unwrap()).collect();
        (id, Arc::new(table), keys)
    }
    #[test]
    fn p75_site_majority_not_visits_or_loose_coalitions() {
        let (id, mut table, keys) = table();
        let cell: Vec<_> = keys.iter().copied().collect();
        let change = |i:usize, who:&str| BattleControlChange {
            admin_id:id, objective:cell[i], previous_government_org_id:"home".into(),
            controlling_government_org_id:who.into(),
            at:ClockSnapshot{total_minutes:0,minute_remainder:0,subminute_millis:0}
        };
        for (i, who) in [(0,"a"), (0,"a"), (1,"a"), (2,"b")] {
            assert_eq!(AdminStateTable::capture_site(&mut table,&change(i,who),&keys),Some(false));
            assert_eq!(table.battle_control_count(), 0);
        }
        let posted = table.get(id).unwrap();
        assert_eq!(posted.occupied_sites.len(), 3);
        let saved: AdminState = serde_json::from_value(serde_json::to_value(posted).unwrap()).unwrap();
        assert_eq!(posted.occupied_sites, saved.occupied_sites);
        assert_eq!(AdminStateTable::capture_site(&mut table,&change(2,"a"),&keys), Some(true));
        assert_eq!(table.battle_control_count(), 1);
        let taken = table.get(id).unwrap();
        assert!(taken.occupied_sites.is_empty());
        assert_eq!(taken.controlling_government_org_id.as_deref(), Some("a"));
        assert_eq!(taken.legal_polity_id.as_deref(), Some("lawful"));
        assert_eq!(taken.occupation,Occupation::Occupied);
        assert!(taken.occupation_restricts_recruitment());
        assert_eq!(AdminStateTable::capture_site(&mut table,&change(3,"a"),&keys),None);
    }
    #[test]
    fn p75_reserve_lease_cannot_transfer_a_district_and_checks_war() {
        let (id,mut table,keys) = table();
        let cell = *keys.first().unwrap();
        let lease = MilitaryConcession{ reserve:"r01".into(), host:"home".into(), foreign:"other".into(),
            branch:crate::formal_bootstrap::market_party::OrgId::military_unit("army:foreign"), cell };
        assert!(!lease.permits("home",cell,false));
        assert!(lease.permits("home",cell,true));
        assert!(lease.permits("home",*keys.last().unwrap(),false));
        assert!(AdminStateTable::grant_concession(&mut table,id,lease.clone()));
        assert!(!AdminStateTable::grant_concession(&mut table,id,lease));
        let district=table.get(id).unwrap();
        assert_eq!(district.occupation,Occupation::Unoccupied);
        assert_eq!(district.legal_polity_id.as_deref(),Some("lawful"));
        assert_eq!(district.controlling_government_org_id.as_deref(),Some("home"));
        AdminStateTable::release_concession(&mut table,"r01");
        assert!(table.get(id).unwrap().concessions.is_empty());
    }
    #[test]
    fn p75_occupied_resident_faction_and_contested_hours_dont_become_taxable_again() {
        let mut row=AdminState::default();
        use crate::org_core::{Faction, Percent};
        let mut residents=Faction{control:Percent::new(60).unwrap(),discontent:Percent::new(30).unwrap(),traits:Default::default()};
        assert_eq!(row.collectible_share_bp(Some(&residents)),10_000);
        row.occupation=Occupation::Occupied;
        assert_eq!(row.collectible_share_bp(Some(&residents)),8_200);
        residents.discontent=Percent::new(100).unwrap();
        assert_eq!(row.collectible_share_bp(Some(&residents)),4_000);
        row.contested=true;
        assert_eq!(row.collectible_share_bp(Some(&residents)),0);
    }
}
