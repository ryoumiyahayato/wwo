use crate::administrative::{AdminId, AdminState, AdminStateRecord, AdminStateTable, MarketDisplay, MarketPriceRange, Occupation};
use crate::{politics::PoliticalVisuals,timeline::{self,Date,Timeline},world::World};
use serde::{Deserialize,Serialize};
use wwo_map_lab::display_names as names;
use std::{collections::BTreeMap,io,path::Path,sync::Arc};

const ECON:[[u8;4];5]=[[221,232,188,255],[171,204,155,255],[113,166,131,255],[62,124,105,255],[35,86,84,255]];
const MARKET_HEAT: [[u8; 4]; 5] = [[63,122,173,255],[133,183,201,255],[228,219,178,255],[223,156,94,255],[182,85,65,255]];
const STRUCTURE:[[u8;4];5]=[[145,164,119,255],[178,126,89,255],[100,143,166,255],[155,128,167,255],[89,100,99,255]];
const MAP_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
const ADMIN_STATE_ROW_BYTES: usize = 1024;
pub const LEGACY_PALETTE_BYTES: usize = 256 * 2 * 4;
pub const ADMIN_PALETTE_ROW_BYTES: usize = 4 * 4;
const ADMIN_MARKET_STATUS: [([u8; 4], &str, &str); 7] = [
    ([147, 147, 131, 255], "未选商品／状态未知", "No selection / unknown"),
    ([119, 116, 109, 255], "市场归属未知", "Market association unknown"),
    ([153, 134, 120, 255], "缺商品记录", "Commodity record missing"),
    ([173, 146, 110, 255], "无可用报价", "No quote"),
    ([135, 139, 157, 255], "存档报价引用 · 时效未知", "Saved quote ref. / age unknown"),
    ([96, 151, 189, 255], "仅有收购价", "Bid only"),
    ([129, 114, 139, 255], "报价已过期", "Expired quote"),
];

fn price_band_start(range: &MarketPriceRange, band: usize) -> i128 {
    let low = i128::from(range.lowest);
    let span = i128::from(range.highest) - low;
    let intervals = (MARKET_HEAT.len() - 1) as i128;
    low + (span * band as i128 + intervals - 1) / intervals
}

pub(crate) fn quote_color(range: &MarketPriceRange, price: i64) -> [u8;4] {
    if range.lowest == range.highest { return MARKET_HEAT[2]; }
    let band = (1..MARKET_HEAT.len()).take_while(|&i| i128::from(price) >= price_band_start(range, i)).count();
    MARKET_HEAT[band]
}

// Inclusive centime intervals. Short ranges can jump over one or more colors.
pub(crate) fn price_bands(range: &MarketPriceRange) -> impl Iterator<Item=(i128, i128, [u8;4])> + '_ {
    (0..MARKET_HEAT.len()).filter_map(move |i| {
        if range.lowest == range.highest && i != 2 { return None; }
        let lower = price_band_start(range, i);
        let upper = if i + 1 == MARKET_HEAT.len() || range.lowest == range.highest {
            i128::from(range.highest)
        } else {
            price_band_start(range, i + 1) - 1
        };
        (lower <= upper).then(|| (lower, upper, quote_color(range, lower as i64)))
    })
}

fn administrative_market_color(table: &AdminStateTable, state: &AdminState) -> [u8; 4] {
    let index = match state.market_display() {
        MarketDisplay::Unselected => 0,
        MarketDisplay::NoAssociation => 1,
        MarketDisplay::NoCommodity => 2,
        MarketDisplay::NoQuote => 3,
        MarketDisplay::ReferenceOnly => 4,
        MarketDisplay::BidOnly => 5,
        MarketDisplay::Expired => 6,
        MarketDisplay::Modeled(price) | MarketDisplay::Ask(price) => {
            if let Some(range) = table.market_price_range() {
                return quote_color(range, price);
            }
            0
        }
    };
    ADMIN_MARKET_STATUS[index].0
}

#[derive(Default,Deserialize)]
pub struct EmploymentReference {rows:BTreeMap<String,Employment>}
#[derive(Deserialize)]
struct Employment {agriculture:u16,industry:u16,services:u16}
impl EmploymentReference {
    pub fn open(root:&Path)->io::Result<Self> {
        let file=std::fs::File::open(root.join("economic-structure-r68.json"))?;
        Ok(serde_json::from_reader(file)?)
    }
    fn color(&self,id:&str)->[u8;4] {
        let Some(row)=self.rows.get(id) else{return STRUCTURE[4];};
        let mut shares=[(row.agriculture,0),(row.industry,1),(row.services,2)];
        if shares.iter().map(|(share,_)|u32::from(*share)).sum::<u32>()!=10000{return STRUCTURE[4];}
        shares.sort_unstable_by_key(|(share,_)|std::cmp::Reverse(*share));
        STRUCTURE[if shares[0].0-shares[1].0<500{3}else{shares[0].1}]
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Economy {
    pub source:String,pub metric:String,pub unit:String,pub date:Date,
    pub thresholds:Vec<f64>,pub values:BTreeMap<String,f64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    schema: u32,
    date: Date,
    economy: Option<Economy>,
    session: Option<crate::formal_ui::Session>,
    lobby: Option<crate::lobby::Lobby>,
    #[serde(default)]
    admin_state: Option<Vec<AdminStateRecord>>,
    #[serde(default)]
    government_display: Option<BTreeMap<String, String>>,
}
pub struct State {
    pub date: Date,
    pub economy: Option<Economy>,
    pub timeline: Option<Timeline>,
    pub session: Option<crate::formal_ui::Session>,
    pub lobby: Option<crate::lobby::Lobby>,
    admin_state: Arc<AdminStateTable>,
    pub administration_revision: u64,
    government_display: BTreeMap<String, String>,
}
#[cfg(windows)]
pub(crate) struct AdministrationUpdate {
    table: Arc<AdminStateTable>,
    governments: Option<BTreeMap<String, String>>,
}

#[cfg(windows)]
impl AdministrationUpdate {
    pub fn prepare(previous: &Arc<AdminStateTable>, world: &wwo_map_lab::formal_bootstrap::InitialWorld) -> Self {
        let table = world.administration();
        let changed = !Arc::ptr_eq(previous, table)
            && previous.map_colors_changed(table, administrative_market_color);
        Self { table: Arc::clone(table), governments: changed.then(|| world.controlling_polities()) }
    }

    pub fn revision(&self, previous: u64) -> u64 {
        previous.wrapping_add(u64::from(self.governments.is_some()))
    }
}

pub(crate) fn flag_polity(registered: u32, opening: u32, controller: u32, government: u32, occupation: u32, legal: u32) -> u32 {
    if occupation == 2 || (government != 0 && controller == 0) { return controller; }
    if registered != 0 && (controller == 0 || controller == opening || controller == registered) {
        return registered;
    }
    if controller != 0 { controller } else { legal }
}

impl State {
    pub fn new(world: &World) -> Self {
        Self {
            date: Date::new(1900, 1, 1),
            economy: None,
            timeline: None,
            session: None,
            lobby: None,
            admin_state: Arc::new(world.initial_admin_state.clone()),
            administration_revision: 0,
            government_display: BTreeMap::new(),
        }
    }
    pub fn input(&mut self,path:&Path,world:&World)->io::Result<()> {
        let limit = MAP_SNAPSHOT_BYTES + world.fixed_admin_slots().saturating_sub(1) * ADMIN_STATE_ROW_BYTES;
        let file: Snapshot = timeline::read(path, limit)?;
        if file.schema!=1 || !file.date.valid() {return Err(io::Error::other("invalid world state"));}
        if let Some(e)=&file.economy {
            if e.source.trim().is_empty() || e.metric.trim().is_empty() || e.unit.trim().is_empty() || !e.date.valid()
                || e.thresholds.len()>4 || e.thresholds.iter().any(|x|!x.is_finite())
                || e.thresholds.windows(2).any(|w|w[0]>=w[1])
                || e.values.iter().any(|(id,v)|!v.is_finite() || !world.polities.iter().any(|p|id.strip_prefix("state:")==Some(&p.id))) {
                return Err(io::Error::other("invalid economic source or entity ID"));
            }
        }
        if file.session.as_ref().is_some_and(|session|!session.valid()) {return Err(io::Error::other("invalid formal session view"));}
        let polity_ids: std::collections::HashSet<_> = world.polities.iter().map(|polity| polity.map_id()).collect();
        if file.government_display.iter().flatten().any(|(org, polity)| org.trim().is_empty() || !polity_ids.contains(polity)) {
            return Err(io::Error::other("invalid government display registration"));
        }
        let admin_state = file.admin_state.map(|records| world.load_admin_state(records)).transpose()?;
        self.date = file.date;
        self.economy = file.economy;
        self.session = file.session;
        self.lobby = file.lobby;
        if let Some(table) = admin_state {
            self.admin_state = Arc::new(table);
            self.administration_revision = self.administration_revision.wrapping_add(1);
        }
        if let Some(government) = file.government_display {
            if self.government_display != government {
                self.government_display = government;
                self.administration_revision = self.administration_revision.wrapping_add(1);
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    pub fn install_native_administration(&mut self, world: &wwo_map_lab::formal_bootstrap::InitialWorld) {
        self.publish_administration(AdministrationUpdate::prepare(&self.admin_state, world));
    }

    pub(crate) fn restore_opening_administration(&mut self, map: &World) {
        // Returning to the lobby must also release the previous day's
        // district quotations and government labels held by the palette.
        self.admin_state = Arc::new(map.initial_admin_state.clone());
        self.government_display.clear();
        self.administration_revision = self.administration_revision.wrapping_add(1);
    }

    #[cfg(windows)]
    pub fn current_administration(&self) -> Arc<AdminStateTable> {
        Arc::clone(&self.admin_state)
    }

    #[cfg(windows)]
    pub fn publish_administration(&mut self, update: AdministrationUpdate) {
        self.administration_revision = update.revision(self.administration_revision);
        if let Some(governments) = update.governments {
            self.government_display = governments;
        }
        self.admin_state = update.table;
    }

    pub fn administration(&self, id: AdminId) -> Option<&AdminState> { self.admin_state.get(id) }

    pub fn palette(&self,world:&World,date:&str,visuals:&PoliticalVisuals,employment:&EmploymentReference, frames:&mut crate::flag_territory::TerritoryFrames)->Vec<u8> {
        let mut rgba=vec![0; LEGACY_PALETTE_BYTES + world.fixed_admin_slots() * ADMIN_PALETTE_ROW_BYTES];
        for (i,p) in world.polities.iter().enumerate() {
            if !p.active(date){continue;}
            let start=(i+1)*4;

            rgba[start..start+4].copy_from_slice(&visuals.record(i).fallback_color());
            if let Some(e)=self.economy.as_ref().filter(|e|e.date==self.date) {
                if let Some(v)=e.values.get(&format!("state:{}",p.id)) {
                    let start=start+1024;
                    rgba[start..start+4].copy_from_slice(&ECON[e.thresholds.partition_point(|n|v>=n)]);
                }
            }else {
                let start=start+1024;
                rgba[start..start+4].copy_from_slice(&employment.color(&p.id));
            }
        }
        if world.fixed_admin_slots() > 0 {
            self.write_administrative_palette(world, date, &mut rgba[LEGACY_PALETTE_BYTES..], frames);
        }
        rgba
    }

    fn write_administrative_palette(&self, world: &World, date: &str, output: &mut [u8], frames:&mut crate::flag_territory::TerritoryFrames) {
        let polity_slots: BTreeMap<_, _> = world.polities.iter().enumerate()
            .filter(|(_, polity)| polity.active(date))
            .map(|(index, polity)| (polity.map_id(), (index + 1) as u32))
            .collect();
        let by_name: BTreeMap<_,_> = world.polities.iter().enumerate().filter(|(_,p)| p.active(date))
            .map(|(i,p)| (p.id.as_str(), (i+1) as u32)).collect();
        let mut historical_controller = BTreeMap::new();
        for polity in world.polities.iter().filter(|p| p.active(date)) {
            if let Some(&slot) = by_name.get(polity.controller_id.as_str()) {
                historical_controller.insert(polity.id.as_str(), slot);
            }
        }
        let opening_governments: BTreeMap<_,_> = self.government_display.iter().filter_map(|(org,polity)| {
            Some((*polity_slots.get(polity)?, frames.organization_key(org)))
        }).collect();
        let mut owners = vec![0;world.fixed_admin_slots()];
        for area in &world.admin {
            let Some(id) = area.admin_id else { continue; };
            let state = self.administration(id);
            let legal = state.and_then(|row| row.legal_polity_id.as_ref())
                .and_then(|polity| polity_slots.get(polity)).copied().unwrap_or(0);
            let registered = area.registered_polity_id().and_then(|id| by_name.get(id)).copied().unwrap_or(0);
            let opening = area.registered_polity_id().and_then(|id| historical_controller.get(id)).copied().unwrap_or(registered);
            let (controller, government) = if let Some(org) = state.and_then(|row| row.controlling_government_org_id.as_deref()) {
                let slot = self.government_display.get(org).and_then(|id| polity_slots.get(id)).copied().unwrap_or(0);
                (slot, frames.organization_key(org))
            } else if state.is_some_and(|row| row.contested || row.occupation == Occupation::Occupied) {
                (0,0)
            } else {
                // Dependencies can have a documented opening controller and no administrative government row.
                let fallback_slot = if legal != 0 { legal } else { registered };
                let slot = area.registered_polity_id().and_then(|id| historical_controller.get(id)).copied()
                    .or_else(|| {
                        let dated = matches!(area.coverage, Some(crate::world::AdministrativeCoverage::HistoricalReferenceFallback));
                        ((self.session.is_none() || dated) && fallback_slot != 0).then_some(fallback_slot)
                    }).unwrap_or(0);
                let group = opening_governments.get(&slot).copied().unwrap_or_else(|| if slot == 0 { 0 } else { (1<<31) | slot });
                (slot, group)
            };
            let occupation = match state {
                Some(row) if row.contested || row.occupation == Occupation::Occupied => 2,
                Some(row) if row.occupation == Occupation::Unoccupied => 1,
                _ => 0,
            };
            let commodity = state.map_or(ADMIN_MARKET_STATUS[0].0, |row| administrative_market_color(&self.admin_state, row));
            let display = flag_polity(registered, opening, controller, government, occupation, legal);
            // Keep registered historical districts without a separate legal_polity_id row (e.g.
            // Baden in Germany or RISTAT Siberian/Far-East provinces in Russia) in the same
            // territory frame group as their surrounding country unless occupied/contested.
            let frame_group = if government != 0 {
                government
            } else if occupation != 2 && display != 0 {
                opening_governments.get(&display).copied().unwrap_or((1<<31) | display)
            } else {
                0
            };
            owners[id.index()] = (u64::from(frame_group) << 32) | u64::from(display);
            let row = [
                legal | (occupation << 16) | (display << 24), controller, government,
                u32::from_le_bytes(commodity),
            ];
            let start = id.index() * ADMIN_PALETTE_ROW_BYTES;
            output[start..start + ADMIN_PALETTE_ROW_BYTES].copy_from_slice(bytemuck::bytes_of(&row));
        }
        frames.update(owners);
    }

    pub fn legend(&self,english:bool,fixed_administrative:bool)->(String,Vec<(String,[u8;4])>) {
        if fixed_administrative {
            let range = self.admin_state.market_price_range();
            let title = match (english, range.is_some()) {
                (true, true) => "Market prices",
                (true, false) => "Associated market quotes",
                (false, true) => "市场物价",
                (false, false) => "关联市场报价",
            };
            let title = self.admin_state.commodity_id().map_or_else(|| title.to_owned(), |id| format!("{title} · {}", names::entity("commodities", id, english)));
            let mut entries = Vec::new();
            if let Some(range) = range {
                let money = wwo_map_lab::display_currency::currency(self.session.as_ref().map_or("", |s| s.polity.as_str()));
                let currency = if english { money.symbol } else { money.name };
                for (lower, upper, color) in price_bands(range) {
                    let label = if lower == upper { money.number(lower) } else { format!("{}–{}", money.number(lower), money.number(upper)) };
                    entries.push((format!("{label} {currency}/{}", range.unit), color));
                }
            }
            entries.extend(ADMIN_MARKET_STATUS.into_iter().map(|(color, zh, en)| {
                (if english { en } else { zh }.to_owned(), color)
            }));
            return (title, entries);
        }
        let unknown=(if english {"No value"} else {"无数值"}.into(),[147,147,131,255]);
        let Some(e)=self.economy.as_ref().filter(|e|e.date==self.date) else {
            let (title,labels)=if english {
                ("Employment structure / circa 1900",["Agriculture","Industry","Services","Mixed","No reference"])
            } else {
                ("约 1900 年就业结构",["农业","工业","服务业","混合","无参考数据"])
            };
            return (title.into(),labels
                .into_iter().zip(STRUCTURE).map(|(name,color)|(name.to_owned(),color)).collect());
        };
        let mut entries=Vec::new();
        for (i,color) in ECON.iter().enumerate().take(e.thresholds.len()+1) {
            let label=match (i.checked_sub(1).map(|n|e.thresholds[n]),e.thresholds.get(i)) {
                (None,None)=>format!("{} {}",if english {"Reported"} else {"已报告"},e.unit),
                (None,Some(b))=>format!("< {b} {}",e.unit),
                (Some(a),None)=>format!("≥ {a} {}",e.unit),(Some(a),Some(b))=>format!("{a} – < {b} {}",e.unit),
            };
            entries.push((label,*color));
        }
        entries.push(unknown);(format!("{} / {}",e.metric,e.source),entries)
    }
}
#[derive(Serialize)]
#[serde(tag="kind",rename_all="snake_case")]
pub enum Request<'a> {
    Inspect { id:&'a str }, Locate { id:&'a str }, SetMapMode { mode:&'static str },
    FinancePage {page:usize}, OpenSlots {mode:&'static str}, CloseSlots, Clock {speed:u32,serial:u64}, HostAction {action:&'a str},
    // Only the thematic map test constructs this legacy request.
    #[cfg(test)]
    ClockTick { world: &'a str, serial: u64, expected_minute: u64, speed: u32, minutes: i64 },
    Interface {volume:f64,locale:&'static str},
    Market {verb:&'a str,id:&'a str,site:&'a str,quantity:u64,token:u64,viewport:[u32;2]},
    Training {verb:&'a str},
    Relations {verb:&'a str,id:&'a str},
    Transport {verb:&'a str,id:&'a str},
    Consume { id: &'a str, quantity: i64 },
    NewPlayer { polity: &'a str, place: &'a str, prologue: wwo_character_core::Prologue, health: Option<wwo_character_core::OpeningHealth> },
    PersonalActivity { activity: wwo_map_lab::formal_bootstrap::PersonalActivity },
    Lobby {verb:&'static str,polity:&'a str,slot:u8},
}
impl Request<'_> {
    pub fn output(&self,path:Option<&Path>)->io::Result<()> {
        if let Some(path)=path {
            use std::io::Write;
            let mut f=std::fs::OpenOptions::new().create(true).append(true).open(path)?;
            let mut record=serde_json::to_vec(self)?;record.push(b'\n');f.write_all(&record)?;
        }
        Ok(())
    }
}
impl crate::ui::Mode {
    pub fn key(self)->&'static str {match self{Self::Geographic=>"geographic",Self::Political=>"political",Self::Economic=>"economic",Self::Military=>"military"}}
}

#[cfg(test)]
#[path = "state/flag_date_tests.rs"]
mod flag_date_tests;
