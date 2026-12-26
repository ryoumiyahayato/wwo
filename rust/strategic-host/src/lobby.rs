use crate::{formal_ui::{self,Display,Slot},overlay::Mesh,ui::{Action,Hit},world::{Polity,World}};
use serde::Deserialize;
use std::{collections::BTreeMap, sync::LazyLock, time::Instant};
use crate::{camera::Camera, politics::PoliticalVisuals};
use wwo_map_lab::{display_names as names, formal_bootstrap::OpeningSite};

mod home;
use crate::skin1900::{self,Style,palette};

#[derive(Deserialize)]
pub struct Lobby {
    pub ready:bool,pub selection_ready:bool,pub busy:bool,pub status:String,
    #[serde(default)] pub loading:bool,
    #[serde(default)] pub native:bool,
    pub choices:Vec<Opening>,pub slots:Vec<Slot>,
    #[serde(skip)] pub map_bound: bool,
}
#[derive(Deserialize)]
pub struct Opening {
    pub id: String,
    pub label: String,
    #[serde(default)] pub language: Option<wwo_character_core::Language>,
    #[serde(default)] pub sites: Vec<OpeningSite>,
    #[serde(default)] pub default_site: Option<usize>,
    #[serde(default)] pub sovereign: bool,
    #[serde(default)] pub native: bool,
}

impl Opening {
    pub(crate) fn map_site(&self, world: &World, camera: &Camera, size: [u32; 2],
        point: [f64; 2], admin: Option<usize>) -> Option<usize>
    {
        let division = admin.and_then(|i| world.admin.get(i));
        let mut nearest = None;
        let mut candidates = BTreeMap::new();
        for (index, site) in self.sites.iter().enumerate() {
            if site.unavailable.is_some() { continue; }
            let in_division = division.is_some_and(|area| site.path.iter().any(|part| part.id == area.id)
                || area.contains(site.coordinates));
            if division.is_some() && !in_division { continue; }
            let distance = camera.project(site.coordinates, size)
                .map_or(f64::INFINITY, |[x,y]| (x-point[0]).hypot(y-point[1]));
            // Keep the centre easy to pick when zoomed into a city.
            if camera.mpp < 11_000. && distance <= (6_000. / camera.mpp).max(18.)
                && nearest.is_none_or(|(_, best)| distance < best)
            {
                nearest = Some((index, distance));
            }
            if in_division {
                candidates.insert(site.id.as_str(), (index, distance));
            }
        }
        if let Some((index, _)) = nearest { return Some(index); }
        if candidates.len() <= 1 { return candidates.values().next().map(|v| v.0); }
        // Prefer the seat of government, then the largest mapped town.
        world.places.iter().filter_map(|place| {
            let &(index, distance) = candidates.get(place.id.as_str())?;
            let priority = (place.symbol == "capital", place.symbol == "admin_primary",
                place.city_population, std::cmp::Reverse(place.rank));
            Some((index, priority, distance))
        }).max_by(|a,b| a.1.cmp(&b.1).then_with(|| b.2.total_cmp(&a.2)))
            .map(|row| row.0)
            .or_else(|| candidates.values().min_by(|a,b| a.1.total_cmp(&b.1)).map(|row| row.0))
    }
}

impl Lobby {
    pub(crate) fn observer_ready(&self, waiting: bool) -> bool {
        self.native && self.ready && self.selection_ready && !self.loading && !self.busy && !waiting
    }

    pub(crate) fn bind_map_areas(&mut self, world: &World) {
        if self.map_bound || !self.native { return; }
        for opening in &mut self.choices {
            let belongs = |admin: &crate::world::Admin| {
                admin.polity_id().is_some_and(|pid| {
                    pid == opening.id
                        || pid.strip_prefix("state:") == opening.id.strip_prefix("state:")
                })
            };
            let has_l1 = world.admin.iter().any(|admin| belongs(admin) && admin.level() == Some(1));
            let top_level = if has_l1 { 1 } else { 2 };
            for site in &mut opening.sites {
                if let Some(depth) = site.path.iter().position(|area| {
                    world.admin.iter().any(|admin| belongs(admin) && admin.level() == Some(top_level) && admin.id == area.id)
                }) {
                    let area = site.path.remove(depth);
                    site.path.insert(0, area);
                    continue;
                }
                let Some(admin) = world.admin.iter().find(|admin| belongs(admin) && admin.level() == Some(top_level) && admin.contains(site.coordinates)) else { continue; };
                site.path.insert(0, wwo_map_lab::formal_bootstrap::OpeningArea {
                    id: admin.id.clone(), label: admin.name.clone(),
                });
            }
        }
        self.map_bound = true;
    }

    pub fn can_open(&self, opening: &Opening) -> bool {
        !self.native || opening.sovereign || opening.sites.iter().any(|site| site.unavailable.is_none())
    }

    pub fn opening(&self, polity: &Polity) -> Option<&Opening> {
        self.choices.iter().find(|row| row.id.strip_prefix("state:") == Some(polity.id.as_str()))
    }
}

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub enum Page {#[default] Home,Selection,Cloud,Prologue,Load,Settings,Themes}
#[derive(Clone,Copy)]
pub enum Command {
    Page(Page), Country(usize), Back, Drawer, Area(usize, usize), MapArea(usize), Site(usize),
    Up, Search, ClearSearch, ChangePainting, FixPainting(bool), InterfaceTheme(Style), Enter, Observe, Officeholder, PrologueChoice(usize),
    PrologueNext, PrologueBack, ToggleOpeningMotion, Load(u8), Exit,
}

struct BirthplaceRow<'a> {
    command: Command,
    label: &'a str,
    status: &'a str,
}

pub type Rect = [f32;4];
pub(crate) const SELECTION_BACK:Rect=[16.,14.,44.,34.];
pub(crate) fn settings_rect([width,height]:[u32;2])->Rect {
    let w=480.;
    let h=(height as f32-24.).min(596.);
    [(width as f32-w)*0.5,(height as f32-h)*0.5,w,h]
}

pub fn contains([x,y,w,h]: Rect, [px,py]: [f64;2]) -> bool {
    (f64::from(x)..=f64::from(x+w)).contains(&px)
        && (f64::from(y)..=f64::from(y+h)).contains(&py)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SelectionStage {
    #[default]
    Globe,
    Directory,
    Profile,
}

pub struct Selection {
    pub stage: SelectionStage,
    pub drawer: bool,
    pub profile_scroll: usize,
    pub map_area: Option<usize>,
    pub area_note: Option<String>,
    pub path: Vec<String>,
    pub site: Option<usize>,
    pub offset: usize,
    pub drawer_rows: usize,
    pub drawer_drag: Option<DrawerDrag>,
    pub last_input: Instant,
    pub last_animation: Instant,
    pub shift: Option<(Instant, f64, f64)>,
    pub cloud: Option<Instant>,
    pub departure_cloud: Option<Instant>,
    pub arrival_cloud: Option<Instant>,
    pub previous_country: Option<(usize, Instant)>,
}

impl Default for Selection {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            stage: SelectionStage::Globe, drawer: false, profile_scroll: 0, map_area: None, area_note: None, path: Vec::new(),
            site: None, offset: 0, drawer_rows: 5, drawer_drag: None, last_input: now, last_animation: now,
            shift: None, cloud: None, departure_cloud: None, arrival_cloud: None, previous_country: None,
        }
    }
}

impl Selection {
    pub fn reset_place(&mut self) {
        self.close_drawer();
        self.profile_scroll = 0;
        self.site = None;
    }

    pub fn close_drawer(&mut self) {
        self.drawer = false;
        self.map_area = None;
        self.area_note = None;
        self.path.clear();
        self.offset = 0;
        self.drawer_drag = None;
    }

    fn includes_site(&self, site: &OpeningSite, active: Option<&crate::world::Admin>) -> bool {
        if let Some(area) = active.filter(|area| area.level() == Some(2)) {
            return site.path.iter().any(|part| part.id == area.id) || area.contains(site.coordinates);
        }
        site.path.iter().map(|area| &area.id).take(self.path.len()).eq(self.path.iter())
            || (self.path.len() == 1 && active.is_some_and(|area| area.contains(site.coordinates)))
    }

    fn rows<'a>(&self, opening: &'a Opening, query: &str, world: &'a World, skin: &'a formal_ui::Skin)
        -> Vec<BirthplaceRow<'a>>
    {
        let query = query.trim().to_lowercase();
        let matches = |id: &str, original: &str| {
            id.contains(&query) || original.to_lowercase().contains(&query)
                || skin.opening_name(world, id, original).to_lowercase().contains(&query)
        };
        let belongs = |admin: &crate::world::Admin| {
            admin.polity_id().is_some_and(|pid| {
                pid == opening.id
                    || pid.strip_prefix("state:") == opening.id.strip_prefix("state:")
            })
        };
        let active_admin = self.map_area.and_then(|i| world.admin.get(i))
            .filter(|a| a.level() == Some(2) || self.path.last().is_some_and(|id| &a.id == id))
            .or_else(|| self.path.last().and_then(|id| world.admin.iter().find(|a| &a.id == id)));
        let site_in_path = |site: &OpeningSite| self.includes_site(site, active_admin);
        let mut sites = Vec::new();
        if self.path.is_empty() && active_admin.is_none() {
            let has_l1 = world.admin.iter().any(|a| belongs(a) && a.level() == Some(1));
            let top_level = if has_l1 { 1 } else { 2 };
            let mut seen_ids = std::collections::HashSet::new();
            let mut divisions: Vec<(bool, bool, BirthplaceRow<'a>)> = Vec::new();
            for (index, division) in world.admin.iter().enumerate() {
                if !belongs(division) || division.level() != Some(top_level) {
                    continue;
                }
                if !query.is_empty() && !matches(&division.id, &division.name) {
                    continue;
                }
                seen_ids.insert(division.id.as_str());
                let mut has_site = false;
                let mut has_avail = false;
                for site in &opening.sites {
                    if site.path.iter().any(|a| a.id == division.id) || division.contains(site.coordinates) {
                        has_site = true;
                        if site.unavailable.is_none() {
                            has_avail = true;
                            break;
                        }
                    }
                }
                if !has_site && query.is_empty() { continue; }
                divisions.push((has_avail, has_site, BirthplaceRow {
                    command: Command::MapArea(index),
                    label: skin.division_name(division),
                    status: if has_site { "›" } else { "— ›" },
                }));
            }
            let mut path_areas = BTreeMap::new();
            for (index, site) in opening.sites.iter().enumerate() {
                if query.is_empty() {
                    if let Some(area) = site.path.first() {
                        if !seen_ids.contains(area.id.as_str()) {
                            let entry = path_areas.entry(area.id.as_str()).or_insert_with(|| (
                                false,
                                true,
                                BirthplaceRow {
                                    command: Command::Area(index, 0),
                                    label: skin.opening_name(world, &area.id, &area.label),
                                    status: "›",
                                },
                            ));
                            if site.unavailable.is_none() {
                                entry.0 = true;
                            }
                        }
                    } else {
                        sites.push(BirthplaceRow {
                            command: Command::Site(index),
                            label: skin.opening_name(world, &site.id, &site.label),
                            status: site.unavailable.as_deref().unwrap_or(""),
                        });
                    }
                } else if matches(&site.id, &site.label) {
                    sites.push(BirthplaceRow {
                        command: Command::Site(index),
                        label: skin.opening_name(world, &site.id, &site.label),
                        status: site.unavailable.as_deref().unwrap_or(""),
                    });
                }
            }
            divisions.extend(path_areas.into_values());
            divisions.sort_by(|a, b| {
                b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)).then_with(|| a.2.label.cmp(b.2.label))
            });
            let mut rows = Vec::new();
            rows.extend(divisions.into_iter().map(|(_, _, row)| row));
            rows.extend(sites);
            return rows;
        }
        let mut areas = BTreeMap::new();
        for (index, site) in opening.sites.iter().enumerate() {
            if !site_in_path(site) {
                continue;
            }
            let label = skin.opening_name(world, &site.id, &site.label);
            let area_row = |area: &'a wwo_map_lab::formal_bootstrap::OpeningArea, depth| BirthplaceRow {
                command: Command::Area(index, depth),
                label: skin.opening_name(world, &area.id, &area.label),
                status: "›",
            };
            if !query.is_empty() && !matches(&site.id, &site.label) {
                for (depth, area) in site.path.iter().enumerate().skip(self.path.len()) {
                    if matches(&area.id, &area.label) {
                        areas.entry(area.id.as_str()).or_insert_with(|| area_row(area, depth));
                    }
                }
                continue;
            }
            sites.push(BirthplaceRow {
                command: Command::Site(index), label, status: site.unavailable.as_deref().unwrap_or(""),
            });
        }
        if let Some(parent) = active_admin.filter(|a| a.level() == Some(1)) {
            for (index, division) in world.admin.iter().enumerate() {
                if !belongs(division) || division.level() != Some(2) {
                    continue;
                }
                if !query.is_empty() && !matches(&division.id, &division.name) {
                    continue;
                }
                let center = [
                    (division.bounds[0] + division.bounds[2]) * 0.5,
                    (division.bounds[1] + division.bounds[3]) * 0.5,
                ];
                if !parent.contains(center) {
                    continue;
                }
                // The parent already lists its towns. Keep a child only when
                // it exposes another town, including polygon-only matches.
                let mut has_site = false;
                let mut adds_town = false;
                for site in &opening.sites {
                    if site.path.iter().any(|a| a.id == division.id) || division.contains(site.coordinates) {
                        has_site = true;
                        if !site_in_path(site) || (!query.is_empty() && !matches(&site.id, &site.label)) {
                            adds_town = true;
                            break;
                        }
                    }
                }
                if !adds_town && (has_site || query.is_empty()) { continue; }
                areas.entry(division.id.as_str()).or_insert_with(|| BirthplaceRow {
                    command: Command::MapArea(index),
                    label: skin.division_name(division),
                    status: if has_site { "›" } else { "— ›" },
                });
            }
        }
        let mut regions: Vec<_> = areas.into_values().collect();
        regions.sort_by_key(|row| row.label);
        let mut out = sites;
        out.extend(regions);
        out
    }
}

pub struct ProfileLayout {
    pub card: Rect,
    pub summary: Rect,
    settings_height: f32,
    pub drawer: Rect,
    pub visible: usize,
    pub rows: usize,
    pub summary_lines: usize,
    pub title: Rect,
}

#[derive(Clone, Copy)]
pub enum DrawerDrag {
    Resize { top: f64, rows: usize },
    Scroll { grab: f32 },
}

const CURRENT_SITE_HEIGHT: f32 = 32.;
const OFFICEHOLDER_HEIGHT: f32 = 34.;
const DRAWER_HEADER: f32 = 73.;
const DRAWER_FOOTER: f32 = 23.;
const DRAWER_ROW: f32 = 30.;

impl ProfileLayout {
    pub fn new(size: [u32; 2], world: &World, skin: &formal_ui::Skin, p: &Polity, opening: Option<&Opening>,
        directory: &Directory, nav: &Selection) -> Self
    {
        let [width, height] = size.map(|value| value as f32);
        let w = (width * 0.34).clamp(305., 440.).min(width - 24.);
        let x = width - w - 12.;
        let y = 14.;
        let title = polity_label(p, opening, skin.english()).unwrap_or_default();
        let title_width = w - 108.;
        let title_height = skin.wrapped_lines(title, 1, title_width, 0.92).len().max(1) as f32 * 27.;
        let summary_y = y + (title_height + 24.).max(58.);
        let summary_width = w - 32.;
        let summary_lines = skin.wrapped_lines(opening_brief(p), 0, summary_width, 0.92).len();
        let settings_height = CURRENT_SITE_HEIGHT
            + if opening.is_some_and(|o| o.sovereign) { OFFICEHOLDER_HEIGHT } else { 0. };
        let browse = nav.drawer && opening.is_some_and(|o| o.default_site.is_some());
        let drawer_base = settings_height + if browse { DRAWER_HEADER + DRAWER_FOOTER } else { 8. };
        let min_drawer = drawer_base + if browse { DRAWER_ROW } else { 0. };
        let reserve = if nav.drawer && width < 790. { min_drawer + 20. } else { 15. };
        let visible_lines = ((height - summary_y - 54. - reserve) / 21.).floor().max(1.) as usize;
        let summary_height = summary_lines.min(visible_lines) as f32 * 21.;
        let card = [x, y, w, summary_y - y + summary_height + 52.];
        let rows = opening.filter(|_| browse).map_or_else(Vec::new, |o| nav.rows(o, &directory.query, world, skin));
        let below = height - card[1] - card[3] - 20.;
        let side = nav.drawer && below < min_drawer + 2. * DRAWER_ROW && width >= 790.;
        let drawer_width = if side { (width * 0.39).clamp(310., 500.) } else { w };
        let max_height = if side { height - 64. } else { below };
        let max_visible = ((max_height - drawer_base) / DRAWER_ROW).floor().max(1.) as usize;
        let visible = if browse { rows.len().max(1).min(nav.drawer_rows).min(max_visible) } else { 0 };
        let height = drawer_base + visible as f32 * DRAWER_ROW;
        let drawer = if side { [12., 53., drawer_width, height] }
            else { [x, card[1] + card[3] + 8., drawer_width, height] };
        Self { card, summary: [x + 16., summary_y, summary_width, summary_height],
            settings_height, drawer, visible,
            rows: rows.len(), summary_lines, title: [x + 94., y + 11., title_width, title_height] }
    }

    pub fn contains(&self, nav: &Selection, point: [f64; 2]) -> bool {
        contains(self.card, point) || nav.drawer && contains(self.drawer, point)
    }

    pub fn max_scroll(&self) -> usize { self.rows.saturating_sub(self.visible) }

    fn handle(&self) -> Rect {
        let [x, y, w, h] = self.drawer;
        [x + 12., y + h - DRAWER_FOOTER, w - 24., DRAWER_FOOTER - 4.]
    }

    fn scrollbar(&self, offset: usize) -> Option<(Rect, Rect)> {
        let [x, y, w, _] = self.drawer;
        if self.visible == 0 { return None; }
        let height = self.visible as f32 * DRAWER_ROW - 4.;
        formal_ui::drawer_scrollbar([x+8.,y+self.settings_height+DRAWER_HEADER,w-16.,height],self.visible,self.rows,offset)
    }
}

impl Selection {
    pub fn grab_drawer(&mut self, layout: &ProfileLayout, point: [f64; 2]) -> bool {
        if !self.drawer { return false; }
        if layout.rows > 1 && contains(layout.handle(), point) {
            self.drawer_drag = Some(DrawerDrag::Resize { top: point[1], rows: layout.visible });
        } else if let Some((_, thumb)) = layout.scrollbar(self.offset).filter(|(track, _)| contains(*track, point)) {
            let grab = if contains(thumb, point) { point[1] as f32 - thumb[1] } else { thumb[3] * 0.5 };
            self.drawer_drag = Some(DrawerDrag::Scroll { grab });
            self.slide_drawer(layout, point[1]);
        } else { return false; }
        true
    }

    pub fn slide_drawer(&mut self, layout: &ProfileLayout, y: f64) {
        match self.drawer_drag {
            Some(DrawerDrag::Resize { top, rows }) => {
                let change = ((y - top) / f64::from(DRAWER_ROW)).round() as isize;
                self.drawer_rows = rows.saturating_add_signed(change).clamp(1, layout.rows.max(1));
            }
            Some(DrawerDrag::Scroll { grab }) => {
                if let Some((track, thumb)) = layout.scrollbar(self.offset) {
                    let position = ((y as f32 - track[1] - grab) / (track[3] - thumb[3])).clamp(0., 1.);
                    self.offset = (position * layout.max_scroll() as f32).round() as usize;
                }
            }
            None => {}
        }
    }
}

pub fn directory_rect([width, height]: [u32; 2]) -> Rect {
    let (w, h) = (width as f32, height as f32);
    let width = (w * 0.245).clamp(216., 378.).min(w - 24.);
    [w - width - 12., 14., width, (h - 29.).max(85.)]
}

pub fn globe_mpp(size: [u32; 2]) -> f64 { Camera::overview(size) }

pub struct SelectionView<'a> {
    pub navigation: &'a Selection,
    pub camera: &'a Camera,
    pub visuals: &'a PoliticalVisuals,
    pub world: &'a World,
}

#[derive(Deserialize)]
struct HistoricalProfile {
    entity_id: String,
    #[serde(default)] aliases: Vec<String>,
    #[serde(default)]
    opening_brief_zh: String,
    #[serde(default)]
    brief_zh: String,
}

static COUNTRY_PROFILES: LazyLock<Vec<HistoricalProfile>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Profiles { profiles: Vec<HistoricalProfile> }
    let data = include_str!("../../../data/world_map/historical/major_state_profiles_1900.json");
    serde_json::from_str::<Profiles>(data)
        .expect("invalid 1900 historical state profiles").profiles
});

fn opening_brief(polity: &Polity) -> &str {
    COUNTRY_PROFILES.iter().find(|row| row.entity_id == polity.id)
        .map_or("", |row| if row.opening_brief_zh.is_empty() { &row.brief_zh } else { &row.opening_brief_zh })
}

fn polity_label<'a>(p: &'a Polity, opening: Option<&'a Opening>, english: bool) -> Option<&'a str> {
    let opening = opening.map(|row| row.label.as_str());
    let [first, second, third] = if english {
        [Some(p.name.as_str()), Some(p.name_zh.as_str()), opening]
    } else {
        [opening, Some(p.name_zh.as_str()), Some(p.name.as_str())]
    };
    let preferred = names::entity_ref("political_units", &p.id, english);
    let alternate = names::entity_ref("political_units", &p.id, !english);
    [preferred, first, second, third, alternate].into_iter().flatten().map(str::trim)
        .find(|&name| name != p.id.as_str() && !names::is_placeholder(name) && !names::is_machine_id(name))
}

#[derive(Default)]
pub struct Directory {
    pub search_active: bool,
    pub query: String,
    pub drag: Option<f32>,
    offset: f32,
    entries: Vec<usize>,
}

impl Directory {
    pub fn filter(&mut self, world: &World, lobby: Option<&Lobby>, date: &str, english: bool) {
        let query = self.query.trim().to_lowercase();
        let mut items: Vec<_> = world.polities.iter().enumerate().filter_map(|(index, polity)| {
            if !polity.active(date) { return None; }
            let opening = lobby.and_then(|state| state.opening(polity));
            let label = polity_label(polity, opening, english)?.to_lowercase();
            let aliases = COUNTRY_PROFILES.iter().find(|profile| profile.entity_id == polity.id);
            let short = match polity.id.as_str() {
                "country_fra" => "法国 france",
                "british_isles_1900" => "英国 england britain uk",
                "german_empire" => "德国 germany",
                "russian_empire" => "俄国 俄罗斯 russia",
                "qing_empire" => "中国 清朝 china",
                "empire_of_japan" => "日本 japan",
                _ => "",
            };
            let matched = [label.as_str(), &polity.name.to_lowercase(), &polity.name_zh, short]
                .iter().any(|name| name.contains(&query))
                || aliases.is_some_and(|profile| profile.aliases.iter().any(|alias| alias.to_lowercase().contains(&query)));
            let available = opening.is_some_and(|row| lobby.is_some_and(|state| state.can_open(row)));
            matched.then_some((!available, label, index))
        }).collect();
        items.sort_unstable();
        self.entries = items.into_iter().map(|(_,_,index)| index).collect();
        self.offset = 0.;
    }

    pub fn list(&self, size: [u32;2]) -> Rect {
        let [x,y,w,h] = directory_rect(size);
        let top = if size[1] < 560 { 62. } else { 78. };
        let row = Self::row_height(size);
        let height = ((h - top - 8.).max(0.) / row).floor() * row;
        [x+12.,y+top,w-24.,height]
    }

    fn row_height(_size: [u32;2]) -> f32 { 53. }

    fn visible(&self, size: [u32;2]) -> usize {
        (self.list(size)[3] / Self::row_height(size)) as usize
    }

    fn limit(&self, size: [u32;2]) -> f32 {
        self.entries.len().saturating_sub(self.visible(size)) as f32
    }

    pub fn reveal(&mut self, size: [u32;2], selected: usize) {
        let Some(index) = self.entries.iter().position(|&value|value == selected) else {return;};
        let visible = self.visible(size);
        let start = self.offset.floor() as usize;
        if index < start {
            self.offset = index as f32;
        } else if index >= start + visible {
            self.offset = (index + 1 - visible) as f32;
        }
        self.offset = self.offset.min(self.limit(size));
    }

    pub fn scroll(&mut self, size: [u32;2], steps: f32) {
        self.offset = (self.offset - steps * 3.).clamp(0., self.limit(size));
    }

    fn scrollbar(&self, size: [u32;2]) -> Option<(Rect, Rect)> {
        let limit = self.limit(size);
        if limit == 0. { return None; }
        let [x,y,w,h] = self.list(size);
        if h == 0. { return None; }
        let height = (h * self.visible(size) as f32 / self.entries.len() as f32).max(14.);
        let top = y + self.offset.min(limit) / limit * (h - height);
        Some(([x+w-13., y, 13.,h], [x+w-13.,top,13.,height]))
    }

    pub fn grab(&mut self, size: [u32;2], point: [f64;2]) -> bool {
        let Some((track,thumb)) = self.scrollbar(size) else { return false; };
        if !contains(track, point) { return false; }
        self.drag = Some(if contains(thumb, point) {point[1] as f32 - thumb[1]} else {thumb[3] * 0.5});
        self.slide(size, point[1]);
        true
    }

    pub fn slide(&mut self, size: [u32;2], y: f64) {
        if let (Some(grab), Some((track,thumb))) = (self.drag,self.scrollbar(size)) {
            let position = ((y as f32-grab-track[1]) / (track[3]-thumb[3])).clamp(0.,1.);
            self.offset = position * self.limit(size);
        }
    }
}

impl Display<'_> {

    fn painting(&self, mesh:&mut Mesh, aspect:f32, scale:f32, drift:[f32;2]) {
        let [w,h]=self.size.map(|n|n as f32);
        let span=if w/h>aspect {[1.,aspect*h/w]} else {[w/h/aspect,1.]};
        let [u,v]=[0.5+drift[0],0.5+drift[1]];
        let [x,y]=span.map(|n|n*scale*0.5);
        mesh.image([0.,0.,w,h],[u-x,v-y,u+x,v+y],[255;4]);
    }

    pub(crate) fn loading_screen(&self, aspect: f32, seconds: f32, (stage, done): (&str, f32)) -> crate::ui::Layers {
        use crate::ui::Ink;
        let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
        let [w, h] = self.size.map(|n| n as f32);
        let clock = if self.hud.reduce_opening_motion { 0. } else { seconds };
        let phase = clock * std::f32::consts::TAU / 36.;
        let p = palette();
        layers[0].0.rect(0., 0., w, h, p.shade);
        layers[1].1 = Ink::MenuArt;
        self.painting(&mut layers[1].0, aspect, 0.964 + 0.014 * phase.cos(),
            [0.0096 * phase.sin(), 0.00456 * (2. * phase).sin()]);
        let s = (h / 800.).clamp(0.9, 1.8).min(w / 800.);
        let shade = &mut layers[2].0;
        shade.rect(0., 0., w, h, skin1900::alpha(p.shade,45));
        let n = shade.vertices.len();
        shade.rect(0., h - 230. * s, w, 230. * s, [p.shade[0], p.shade[1], p.shade[2], 0]);
        for v in &mut shade.vertices[n + 2..] { v.color = p.shade; }
        skin1900::loading_train(shade, [40. * s, h - 154. * s, 111. * s, 111. * s]);
        let x = (178. * s).round();
        let span = (w - 298. * s).round();
        crate::loading1900::draw(shade, clock, [x, (h - 50. * s).round(), span, (3. * s).round()], done);

        layers[3].1 = Ink::HudText;
        let label = &mut layers[3].0;
        self.skin.text_scaled(label, "WWO · 1900", 2, [x, h - 135. * s, span], p.gold, s, false);
        self.skin.text_scaled(label, stage, 0, [x, h - 92. * s, span], p.ivory, s, false);
        self.skin.text_scaled(label, &format!("{:.0}%", done * 100.), 1,
            [w - 40. * s, h - 92. * s, 76. * s], p.gold, s, true);
        layers
    }

    pub fn lobby(&self,world:&World,state:Option<&Lobby>,page:Page,selection:usize,waiting:bool,directory:&Directory,
        draft:Option<&crate::prologue_ui::Draft>,view:SelectionView<'_>,themes:&crate::menu_theme::Themes)
        -> (crate::ui::Layers,Vec<Hit>)
    {
        use crate::ui::Ink;
        if waiting || state.is_some_and(|s| s.loading || s.busy) {
            return (cloud_cover(self.size, 1., CLOUD_HOLD), Vec::new());
        }
        let [w,h]=self.size.map(|n|n as f32);
        let mut background=Mesh::default();
        let mut panels=Mesh::default();
        let mut scenes=Mesh::default();
        let mut paper=Mesh::default();
        let mut text=Mesh::default();
        let mut flags=Mesh::default();
        let mut hits=Vec::new();
        if matches!(page, Page::Load | Page::Settings | Page::Themes) {
            self.painting(&mut background,themes.aspect,1.,[0.;2]);
            panels.rect(0.,0.,w,h,skin1900::alpha(palette().shade,97));
        }
        let busy=waiting||state.is_some_and(|s|s.busy);
        let ready=state.is_some_and(|s|s.ready);
        // A single footer owns both the globe hint and status text, never both.
        let status=state.map(|s|s.status.as_str()).filter(|s|!s.is_empty()).unwrap_or(if busy{"正在进入世界。"}else if !ready{"正在读取地图资料。"}else{""});
        let status=if self.feedback.is_empty(){status}else{self.feedback};
        match page {
            Page::Home => home::draw(self.skin, self.size, self.cursor, ready, status,
                                    themes.aspect, &mut background, &mut panels, &mut text, &mut hits),
            Page::Selection => {
                let navigation = view.navigation;
                let back = SELECTION_BACK;
                skin1900::back(&mut panels, back, !busy);
                if !busy {hits.push(Hit{area:back,action:action(Command::Back)});}
                match navigation.stage {
                    SelectionStage::Globe => {
                        if state.is_some_and(|s| s.native) {
                            let label = self.skin.choose("观察者模式", "Observer mode");
                            let width = (self.skin.width(label, 0) + 38.).min((w - 112.).max(1.));
                            self.row(&mut panels, &mut text, &mut hits, [w - width - 14., 14., width, 32.], label,
                                state.filter(|s| s.observer_ready(waiting)).map(|_| action(Command::Observe)), false);
                        }
                        if status.is_empty() {
                            let hint = self.skin.choose("点击地球，选择国家", "Click the globe to choose a country");
                            let scale = 0.86;
                            let width = self.skin.width(hint, 0) * scale;
                            self.skin.text_scaled(&mut text, hint, 0, [(w - width) * 0.5, h - 34., width + 2.],
                                palette().ivory, scale, false);
                        }
                    }
                    SelectionStage::Directory => self.country_directory(&mut panels, &mut text, &mut flags,
                        &mut hits, world, state, directory, view.visuals, busy),
                    SelectionStage::Profile => {
                        if let Some(p) = world.polities.get(selection) {
                            self.opening_card(&mut panels, &mut text, &mut flags, &mut hits,
                                p, state.and_then(|s| s.opening(p)), directory, &view, busy);
                        }
                    }
                }
            }
            Page::Cloud => (),
            Page::Prologue => {
                if let Some((draft, opening)) = draft.and_then(|draft| {
                    world.polities.get(draft.country).and_then(|polity| state?.opening(polity)).map(|opening| (draft, opening))
                }) {
                    let elapsed = draft.changed.elapsed();
                    let duration = crate::prologue_ui::CHAPTER_FADE;
                    let previous = draft.previous_stage.filter(|_| !self.hud.reduce_opening_motion && elapsed < duration);
                    if let Some(stage) = previous {
                        let mut previous = (*draft).clone();
                        previous.stage = stage;
                        self.draw_prologue(&mut Mesh::default(), &mut paper, &mut panels, &mut text,
                            &mut Vec::new(), &previous, opening, world);
                    }
                    let previous_lengths = [paper.vertices.len(), panels.vertices.len(), text.vertices.len()];
                    self.draw_prologue(&mut scenes, &mut paper, &mut panels, &mut text, &mut hits, draft, opening, world);
                    if previous.is_some() {
                        let progress = ease_cloud(elapsed.as_secs_f32() / duration.as_secs_f32());
                        for (mesh, length) in [&mut paper, &mut panels, &mut text].into_iter().zip(previous_lengths) {
                            for vertex in &mut mesh.vertices[..length] {
                                vertex.color[3] = (f32::from(vertex.color[3]) * (1. - progress)).round() as u8;
                            }
                            for vertex in &mut mesh.vertices[length..] {
                                vertex.color[3] = (f32::from(vertex.color[3]) * progress).round() as u8;
                            }
                        }
                    }
                }
            }
            Page::Load=>{
                let width=500.;let x=(w-width)*0.5;let y=(h-400.)*0.5;
                formal_ui::panel(&mut panels,[x,y,width,400.],palette().face);
                let back=[x+15.,y+13.,34.,30.];
                skin1900::back(&mut panels,back,!busy);
                if !busy {hits.push(Hit{area:back,action:action(Command::Page(Page::Home))});}
                self.skin.text(&mut text,"加载",1,[x+62.,y+15.],width-82.,palette().ivory);
                if let Some(s)=state {
                    for (i,slot) in s.slots.iter().enumerate(){
                        let top=y+52.+i as f32*55.;
                        let diagnostic=!slot.can_read&&slot.diagnostic.is_some();
                        let label=if diagnostic {format!("{} · 查看诊断",slot.name)}else{slot.name.clone()};
                        let command=if diagnostic {Action::Hud(formal_ui::Command::SlotDiagnostic(slot.slot))}
                            else {action(Command::Load(slot.slot))};
                        self.slot_row(&mut panels,&mut text,&mut hits,[x+20.,top,width-40.,28.],slot,&label,
                            ((slot.can_read||diagnostic)&&!busy).then_some(command));
                    }
                }
            }
            Page::Settings=>{
                let area=settings_rect(self.size);
                skin1900::panel(&mut panels,area);
                self.settings(&mut panels,&mut text,&mut hits,area,formal_ui::Command::Lobby(Command::Page(Page::Home)),true);
            }
            Page::Themes=>{
                let x=(w-540.)*0.5;
                let y=(h-438.)*0.5;
                let p=palette();
                let say=|zh,en|self.skin.choose(zh,en);
                skin1900::panel(&mut panels,[x,y,540.,438.]);
                let back=[x+26.,y+20.,34.,30.];
                skin1900::back(&mut panels,back,true);
                hits.push(Hit{area:back,action:action(Command::Page(Page::Home))});
                let heading=say("主题管理","Themes");
                self.skin.text(&mut text,heading,1,[x+270.-self.skin.width(heading,1)*0.5,y+22.],300.,p.ivory);
                for (i,(style,label)) in [(Style::Staff,say("A · 总参谋部","A · General Staff")),
                    (Style::Walnut,say("B · 条约火漆","B · Treaty Seal")),
                    (Style::Enamel,say("C · 皇家珐琅","C · Royal Enamel"))].into_iter().enumerate(){
                    let left=x+28.+i as f32*165.;
                    let card=[left,y+68.,154.,167.];
                    let chosen=style==skin1900::current();
                    let preview=skin1900::colors(style);
                    skin1900::themed_button(&mut panels,card,style,chosen,true,contains(card,self.cursor));
                    skin1900::emblem(&mut panels,style,left+77.,y+197.,118.,1.);
                    let color=if chosen{preview.gold}else{preview.ivory};
                    let scale=(144./self.skin.width(label,0)).min(1.);
                    let span=self.skin.width(label,0)*scale;
                    self.skin.text_scaled(&mut text,label,0,[left+77.-span*0.5,y+201.,span+1.],color,scale,false);
                    if chosen {
                        let c=[left+135.,y+86.];
                        panels.line([c[0]-6.,c[1]],[c[0]-2.,c[1]+4.],2.,preview.gold);
                        panels.line([c[0]-2.,c[1]+4.],[c[0]+6.,c[1]-5.],2.,preview.gold);
                    }
                    hits.push(Hit{area:card,action:action(Command::InterfaceTheme(style))});
                }
                skin1900::rule(&mut panels,x+28.,y+254.,484.);
                if let Some(title)=themes.title(self.skin.english()) {
                    self.skin.paragraph(&mut text,title,0,[x+30.,y+267.,480.,44.],p.ivory,1.);
                }
                let fixed=themes.preference().0.is_some();
                self.row(&mut panels,&mut text,&mut hits,[x+28.,y+317.,236.,38.],say("随机轮换","Shuffle on startup"),
                    Some(action(Command::FixPainting(false))),!fixed);
                self.row(&mut panels,&mut text,&mut hits,[x+276.,y+317.,236.,38.],say("固定当前","Keep this painting"),
                    themes.title(false).is_some().then_some(action(Command::FixPainting(true))),fixed);
                self.row(&mut panels,&mut text,&mut hits,[x+28.,y+367.,484.,38.],say("更换画作","Next painting"),
                    themes.can_change().then_some(action(Command::ChangePainting)),false);
            }
        }
        if !matches!(page, Page::Home | Page::Cloud) && view.navigation.departure_cloud.is_none() {
            if !status.is_empty() {
                let width = (w - 24.).clamp(40., 640.);
                let left = (w - width) * 0.5;
                formal_ui::panel(&mut panels,[left,h-55.,width,41.],palette().face);
                self.skin.text(&mut text,status,0,[left+16.,h-45.],width-32.,palette().ivory);
            }
        }
        let panel_layers = if page == Page::Prologue {
            [(paper, Ink::ProloguePaper), (panels, Ink::Solid), (flags, Ink::Flag)]
        } else {
            [(panels, Ink::Solid), (flags, Ink::Flag), (paper, Ink::ProloguePaper)]
        };
        let [panel_base, panel_content, panel_finish] = panel_layers;
        let mut matte=Mesh::default();
        if page==Page::Home { matte.rect(0.,0.,w,h,palette().shade); }
        ([(matte,Ink::Solid),(Mesh::default(),Ink::Text),(Mesh::default(),Ink::Instrument),(Mesh::default(),Ink::ClockGears),
          (Mesh::default(),Ink::HudArt),(Mesh::default(),Ink::HudText),
          (background,Ink::MenuArt),(scenes,Ink::PrologueArt),panel_base,panel_content,panel_finish,(Mesh::default(),Ink::CountryText),(text,Ink::HudText)],hits)
    }

    fn opening_card(
        &self, panels: &mut Mesh, text: &mut Mesh, flags: &mut Mesh, hits: &mut Vec<Hit>,
        polity: &Polity, opening: Option<&Opening>, directory: &Directory, view: &SelectionView<'_>, busy: bool,
    ) {
        let nav = view.navigation;
        let layout = ProfileLayout::new(self.size, view.world, self.skin, polity, opening, directory, nav);
        let [x, y, w, h] = layout.card;
        if let Some(opening) = opening.filter(|_| nav.drawer) {
            if opening.default_site.is_some() && view.camera.mpp < 11_000. {
                let mut painted = Vec::<[f64; 2]>::new();
                for (i, site) in opening.sites.iter().enumerate() {
                    if !nav.includes_site(site, nav.map_area.and_then(|i| view.world.admin.get(i))) { continue; }
                    let Some(point) = view.camera.project(site.coordinates, self.size) else { continue; };
                    if layout.contains(nav, point) || point[0] < 0. || point[1] < 0.
                        || point[0] >= f64::from(self.size[0]) || point[1] >= f64::from(self.size[1]) { continue; }
                    if nav.site != Some(i) && painted.iter().any(|prior| (point[0] - prior[0]).hypot(point[1] - prior[1]) < 12.) { continue; }
                    painted.push(point);
                    let [px, py] = point.map(|value| value as f32);
                    let [bx,by,bw,bh]=SELECTION_BACK;
                    if px-6.<=bx+bw && py+12.>=by && py-12.<=by+bh {continue;}
                    let area = [px - 6., py - 6., 12., 12.];
                    let enabled = site.unavailable.is_none();
                    let color = if nav.site == Some(i) { palette().ivory } else if enabled { palette().edge } else { palette().muted };
                    if enabled {
                        panels.shape(&[[px, py - 5.], [px + 5., py], [px, py + 5.], [px - 5., py]], palette().shade);
                    }
                    panels.shape(&[[px, py - 4.], [px + 4., py], [px, py + 4.], [px - 4., py]], color);
                    if enabled && !busy { hits.push(Hit { area, action: action(Command::Site(i)) }); }
                    if contains(area, self.cursor) || nav.site == Some(i) || enabled && nav.map_area.is_some() {
                        let label = self.skin.opening_name(view.world, &site.id, &site.label);
                        let width = self.skin.width(label, 0).min(184.) + 12.;
                        let right = px + 8.;
                        let tx = if right + width > x && py < layout.drawer[1] + layout.drawer[3] {
                            (px - 8. - width).max(2.)
                        } else { right.min(self.size[0] as f32 - width - 2.) };
                        let ty = (py - 12.).clamp(1., (self.size[1] as f32 - 26.).max(1.));
                        panels.rect(tx, ty, width, 24., crate::skin1900::alpha(palette().shade, 232));
                        panels.rect(tx, ty, 2., 24., if nav.site == Some(i) {palette().gold} else {palette().line});
                        self.skin.text(text, label, 0, [tx + 6., ty + 1.], width - 10., palette().ivory);
                    }
                }
            }
            formal_ui::panel(panels, layout.drawer, palette().face);
            self.opening_settings(panels, text, hits, opening, directory, view, &layout, busy);
        }
        formal_ui::panel(panels, layout.card, palette().face);
        if let Some(slot) = self.flags {
            let flag_area = [x + 16., y + 14.5, 60., 30.];
            let fade = nav.previous_country.map_or(1., |(_, at)| (at.elapsed().as_secs_f32() / 0.3).clamp(0., 1.));
            if self.hud.reduce_opening_motion {
                flags.flag(flag_area, slot);
            } else {
                // Settle smoothly before the existing two-second redraw window ends.
                let motion = ((2. - nav.last_input.elapsed().as_secs_f32()) / 0.4).clamp(0., 1.);
                if let Some((index, _)) = nav.previous_country.filter(|_| fade < 1.) {
                    flags.flag_wave(flag_area, view.visuals.record(index).flag, motion, (1. - fade) * 255.);
                }
                flags.flag_wave(flag_area, slot, motion, fade * 255.);
            }
        }
        let say = |zh, en| self.skin.choose(zh, en);
        if let Some(title) = polity_label(polity, opening, self.skin.english()) {
            self.skin.person_name(text, title, 1, layout.title, palette().ivory, 0.92);
        }
        let [left, top, width, height] = layout.summary;
        let lines = self.skin.wrapped_lines(opening_brief(polity), 0, width, 0.92);
        let visible = (height / 21.).floor() as usize;
        let offset = nav.profile_scroll.min(lines.len().saturating_sub(visible));
        for (i, line) in lines.iter().skip(offset).take(visible).enumerate() {
            self.skin.paragraph(text, line, 0, [left, top + i as f32 * 21., width, 22.], palette().ivory, 0.92);
        }
        let legacy = opening.is_some_and(|row| !row.native);
        let can_enter = !busy && (legacy || opening.is_some_and(|o|
            nav.site.and_then(|i| o.sites.get(i)).is_some_and(|site| site.unavailable.is_none())));
        let begin = if legacy { say("开始", "Start") } else { say("开始人生序章", "Begin prologue") };
        let button_width = (self.skin.width(begin, 0) + 24.).min((w - 36.) * 0.56);
        let footer = y + h - 40.;
        if opening.is_some_and(|o| o.native && (o.sovereign || o.default_site.is_some())) {
            let settings = say("开局设置", "Start settings");
            let label_width = self.skin.width(settings, 0);
            let settings_width = (label_width + 36.).min(w - 36. - button_width);
            self.row(panels, text, hits, [x + 14., footer, settings_width, 29.], settings,
                (!busy).then_some(action(Command::Drawer)), nav.drawer);
            if settings_width >= label_width + 33. {
                skin1900::chevron(panels, [x + settings_width - 12., footer, 22., 29.], nav.drawer);
            }
        }
        self.row(panels, text, hits, [x + w - 14. - button_width, footer, button_width, 29.],
            begin, can_enter.then_some(action(Command::Enter)), can_enter);
    }

    fn opening_settings(&self, panels: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>,
        opening: &Opening, directory: &Directory, view: &SelectionView<'_>, layout: &ProfileLayout, busy: bool,
    ) {
        let [x, y, w, _] = layout.drawer;
        let nav = view.navigation;
        let say = |zh, en| self.skin.choose(zh, en);
        let current = nav.site.and_then(|i| opening.sites.get(i))
            .map(|site| {
                let name = self.skin.opening_name(view.world, &site.id, &site.label);
                let path = site.path.iter().map(|area| self.skin.opening_name(view.world, &area.id, &area.label));
                let label = std::iter::once(name).chain(path.rev()).collect::<Vec<_>>().join(" / ");
                format!("{} · {label}", say("出生地", "Birthplace"))
            })
            .unwrap_or_else(|| say("暂无可登记居民的城镇", "No eligible birthplace").to_owned());
        self.skin.text_scaled(text, &current, 0, [x + 13., y + 8., w - 26.], palette().ivory, 0.9, false);
        if opening.sovereign {
            self.row(panels, text, hits, [x + 12., y + CURRENT_SITE_HEIGHT, w - 24., 27.],
                say("以任职人物开局", "Play as officeholder"), (!busy).then_some(action(Command::Officeholder)), false);
        }
        if layout.visible == 0 { return; }
        let y = y + layout.settings_height;
        let rows = nav.rows(opening, &directory.query, view.world, self.skin);
        let start = nav.offset.min(layout.max_scroll());
        let path = nav.path.last().and_then(|id| {
            if let Some(admin) = nav.map_area.and_then(|i| view.world.admin.get(i)).filter(|a| a.id == *id) {
                return Some(self.skin.division_name(admin));
            }
            opening.sites.iter().flat_map(|site| &site.path).find(|area| area.id == *id)
                .map(|area| self.skin.opening_name(view.world, &area.id, &area.label))
        }).or_else(|| {
            nav.map_area.and_then(|i| view.world.admin.get(i))
                .map(|admin| self.skin.division_name(admin))
        }).unwrap_or(&opening.label);
        self.skin.paragraph(text, path, 0, [x + 13., y + 7., w - 90., 35.], palette().ivory, 0.9);
        let up=[x+w-53.,y+7.,36.,25.];
        let enabled=!busy && (!nav.path.is_empty() || nav.map_area.is_some());
        skin1900::back(panels,up,enabled);
        if enabled {hits.push(Hit{area:up,action:action(Command::Up)});}
        self.row(panels, text, hits, [x + 12., y + 38., w - 90., 27.],
            if directory.query.is_empty() { self.skin.choose("搜索地点或行政区", "Search places or areas") } else { &directory.query },
            Some(action(Command::Search)), directory.search_active);
        self.row(panels, text, hits, [x + w - 71., y + 38., 59., 27.], self.skin.choose("清除", "Clear"),
            (!directory.query.is_empty()).then_some(action(Command::ClearSearch)), false);
        let row_width = w - if layout.max_scroll() > 0 { 38. } else { 24. };
        for (row, entry) in rows.iter().skip(start).take(layout.visible).enumerate() {
            let is_location = matches!(entry.command, Command::Site(_));
            let enabled = !busy && (!is_location || entry.status.is_empty());
            let selected = matches!(entry.command, Command::Site(index) if nav.site == Some(index));
            let left = x + 12.;
            let top = y + DRAWER_HEADER + row as f32 * DRAWER_ROW;
            let area = [left, top, row_width, DRAWER_ROW];
            if selected || enabled && contains(area, self.cursor) {
                panels.rect(left, top, row_width, DRAWER_ROW - 1., palette().accent);
            }
            panels.rect(left, top + DRAWER_ROW - 1., row_width, 1., palette().line);
            if enabled { hits.push(Hit { area, action: action(entry.command) }); }
            let status_width = self.skin.width(entry.status, 0).min(row_width * 0.48);
            self.skin.text(text, entry.label, 0, [left + 8., top + 4.], row_width - 22. - status_width, if enabled { palette().ivory } else { palette().muted });
            self.skin.text(text, entry.status, 0, [left + row_width - status_width - 9., top + 4.], status_width + 2., palette().muted);
        }
        if let Some((track, thumb)) = layout.scrollbar(nav.offset) {
            panels.rect(track[0] + 5., track[1], 4., track[3], palette().line);
            panels.rect(thumb[0] + 4., thumb[1], 6., thumb[3], palette().edge);
        }
        if rows.len() > 1 {
            let [gx, gy, gw, gh] = layout.handle();
            let color = if contains(layout.handle(), self.cursor) { palette().ivory } else { palette().muted };
            panels.rect(gx + gw / 2. - 14., gy + gh / 2. - 2., 28., 2., color);
            panels.rect(gx + gw / 2. - 14., gy + gh / 2. + 2., 28., 2., color);
        }
        if rows.is_empty() {
            let label = if directory.query.is_empty() && !nav.path.is_empty() {
                nav.area_note.as_deref().unwrap_or(self.skin.choose("该行政区暂无已登记的开局城镇", "No opening town is registered in this district"))
            } else { self.skin.choose("没有匹配地点", "No matching places") };
            self.skin.paragraph(text, label, 0, [x + 15., y + 74., w - 30., 33.], palette().muted, 0.9);
        }
    }

    fn country_directory(&self, panels: &mut Mesh, text: &mut Mesh, flags: &mut Mesh, hits: &mut Vec<Hit>, world: &World,
        state: Option<&Lobby>, directory: &Directory, visuals: &PoliticalVisuals, busy: bool,
    ) {
        let area = directory_rect(self.size);
        let [x,y,w,_] = area;
        let compact = self.size[1] < 560;
        let (heading_font, search_top, search_height) = if compact { (0, 28., 28.) } else { (1, 40., 30.) };
        formal_ui::panel(panels,area,palette().face);
        self.skin.text(text,self.skin.choose("国家目录", "Countries"),heading_font,[x+18.,y+6.],w-36.,palette().ivory);
        let hint=if directory.query.is_empty() { self.skin.choose("搜索国家或地区", "Search countries") } else { &directory.query };
        let search_width=if directory.query.is_empty(){w-24.}else{w-102.};
        self.row(panels,text,hits,[x+12.,y+search_top,search_width,search_height],hint,
            (!busy).then_some(action(Command::Search)),directory.search_active);
        if !directory.query.is_empty(){
            self.row(panels,text,hits,[x+w-84.,y+search_top,72.,search_height],self.skin.choose("清除", "Clear"),
                (!busy).then_some(action(Command::ClearSearch)),false);
        }
        let [left,top,width,_]=directory.list(self.size);
        let start=directory.offset.min(directory.limit(self.size)).floor() as usize;
        let row_height = Directory::row_height(self.size);
        for (row,&index) in directory.entries.iter().skip(start).take(directory.visible(self.size)).enumerate() {
            let polity=&world.polities[index];
            let opening=state.and_then(|s|s.opening(polity));
            let Some(title) = polity_label(polity, opening, self.skin.english()) else { continue; };
            let row_y=top+row as f32*row_height;
            self.row(panels,text,hits,[left,row_y,width-16.,row_height-3.],"",
                (!busy).then_some(action(Command::Country(index))),false);
            flags.flag([left + 8., row_y + 16.5, 24., 12.], visuals.record(index).flag);
            let eligible = opening.is_some_and(|row| state.is_some_and(|state| state.can_open(row)));
            self.skin.paragraph(text, title, 0, [left + 39., row_y + 6., width - 62., row_height - 11.],
                if eligible { palette().ivory } else { palette().muted }, 0.94);
        }
        if directory.entries.is_empty() {
            self.skin.text(text,self.skin.choose("没有匹配的国家", "No matching countries"),0,[left+9.,top+7.],width-18.,palette().muted);
        }
        if let Some((track,thumb))=directory.scrollbar(self.size) {
            panels.rect(track[0]+5.,track[1],3.,track[3],palette().line);
            panels.rect(thumb[0]+3.,thumb[1],7.,thumb[3],
                if directory.drag.is_some() {palette().gold} else {palette().edge});
        }
    }
}

pub const CLOUD_OPEN_TIME: f32 = 2.75;
pub const CLOUD_SCENE_CUT: f32 = 1.16;
pub const CLOUD_DEPART_TIME: f32 = 0.81;
pub const CLOUD_ARRIVE_TIME: f32 = 1.24;
pub const CLOUD_HOLD: f32 = 0.45;

pub fn ease_cloud(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub fn cloud_cover(size: [u32; 2], coverage: f32, travel: f32) -> crate::ui::Layers {
    use crate::ui::Ink;
    let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
    let [w, h] = size.map(|value| value as f32);
    layers[0].0.rect(0., 0., w, h, [174, 182, 188, (255. * coverage.powi(3)).round() as u8]);
    layers[1].1 = Ink::OpeningCloud;
    for (index, (scale, velocity, drift, tint, strength)) in [
        (1.42, -0.23, 0.05, [228, 237, 250], 0.85),
        (1.58, 0.47, -0.14, [242, 241, 235], 0.95),
        (1.91, -0.88, 0.29, [255, 251, 243], 0.95),
    ].into_iter().enumerate() {
        let span = (w.max(h * 1.5) * scale, h.max(w / 1.5) * scale);
        let x = (w - span.0) * 0.5 + w * (travel - 0.48) * velocity;
        let y = (h - span.1) * 0.5 + h * (travel - 0.48) * drift;
        let uv = if index == 1 { [1., 0., 0., 1.] } else { [0., 0., 1., 1.] };
        let alpha = (coverage.powf(1. + index as f32 * 0.35) * 255. * strength) as u8;
        layers[1].0.image([x, y, span.0, span.1], uv, [tint[0], tint[1], tint[2], alpha]);
    }
    layers
}

#[test]
fn opening_cloud_holds_without_menu_art_then_clears() {
    use crate::ui::Ink;
    let hold = cloud_cover([1920, 1080], 1., CLOUD_HOLD);
    assert!(matches!(hold[0].1, Ink::Solid));
    assert!(hold[0].0.vertices.iter().all(|v| v.color[3] == 255));
    assert!(matches!(hold[1].1, Ink::OpeningCloud));
    assert_eq!(hold[1].0.vertices.len(), 12);
    assert!(!hold.iter().any(|(_, ink)| matches!(ink, Ink::MenuArt)));
    let clear = cloud_cover([1920, 1080], 0., 1.);
    assert!(clear.iter().flat_map(|(m,_)| &m.vertices).all(|v| v.color[3] == 0));
}

pub(crate) fn action(command:Command)->Action {Action::Hud(formal_ui::Command::Lobby(command))}
