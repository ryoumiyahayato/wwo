use std::{cell::{Ref, RefCell}, collections::HashMap, path::Path};

use wwo_map_lab::resource_geography::{
    agriculture::{self, suitability::{self, Scenario}, CellId, Field},
    Bounds, Category, Development, Directory, EntityKind, Evidence, Geometry, GridCell, LandGrid,
    Resource, ResourceType,
};

use wwo_map_lab::resource_layers::{
    contract::{ResourceAnchor, ResourceEntry, ResourceLayerKind},
    map_projection::{self, Observer, Pass, Projection, Zoom},
};

use crate::{
    camera::Camera,
    formal_ui::{Display, Menu, Page},
    map_markers,
    overlay::Mesh,
    resource_overlay::{self, ResourceKind},
    ui::{Action, Hit, Mode},
    world::World,
};

const INK: [u8; 4] = [241, 230, 206, 255];
const SUBTLE: [u8; 4] = [190, 185, 166, 255];
const GOLD: [u8; 4] = [183, 151, 95, 255];
const DARK: [u8; 4] = [13, 23, 31, 250];

#[derive(Clone, Copy)]
pub enum Command {
    Toggle,
    Strategic(Option<ResourceKind>),
    Generalized(Option<ResourceLayerKind>),
    Categories,
    Category(Category),
    Kind(ResourceType),
    Agriculture(Field),
    Crops(usize),
    Suitability(usize, Scenario),
    Site(&'static str),
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    strategic: Option<Option<ResourceKind>>,
    generalized: Option<Option<ResourceLayerKind>>,
    overlay: RefCell<Option<CachedOverlay>>,
    category_offset: usize,
    category: Option<Category>,
    kind: Option<ResourceType>,
    agriculture: Option<Field>,
    suitability: suitability::Directory,
    crop: Option<CropView>,
    selected: Option<Selection>,
}

struct CachedOverlay {
    camera: Camera,
    size: [u32; 2],
    year: i32,
    filter: Option<ResourceKind>,
    snapshot: resource_overlay::Snapshot,
}

enum CropView {
    Directory(usize),
    Map(suitability::Band),
    Unreadable,
}

enum Selection {
    Site(&'static Resource, Option<usize>),
    Grid(GridCell, Option<usize>),
    Agricultural(CellId),
    Unknown,
}

impl State {
    pub fn new(data: &Path) -> Self {
        Self { suitability: suitability::Directory::open(data), strategic: Some(None), ..Self::default() }
    }

    /// A bounded, read-only hover snapshot shared by the renderer and future HUD.
    /// Rebuilding is tied to projection/filter changes, not the frame counter.
    pub fn strategic_snapshot(&self, camera: &Camera, size: [u32; 2], year: i32)
        -> Option<Ref<'_, resource_overlay::Snapshot>> {
        let filter = self.strategic?;
        let changed = self.overlay.borrow().as_ref().is_none_or(|old|
            old.camera != *camera || old.size != size || old.year != year || old.filter != filter);
        if changed {
            *self.overlay.borrow_mut() = Some(CachedOverlay { camera: camera.clone(), size,
                year, filter, snapshot: resource_overlay::snapshot(camera, size, year, filter) });
        }
        Some(Ref::map(self.overlay.borrow(), |cached| &cached.as_ref().unwrap().snapshot))
    }

    pub(crate) fn resource_filter(&self) -> Option<Option<ResourceLayerKind>> {
        self.open.then_some(self.generalized).flatten()
    }

    pub fn command(&mut self, command: Command, polity: Option<usize>) {
        self.overlay.get_mut().take();
        if !matches!(command, Command::Toggle | Command::Generalized(_)) {
            self.generalized = None;
        }
        match command {
            Command::Generalized(filter) => {
                self.generalized = Some(filter);
                self.strategic = None;
                self.category = None;
                self.kind = None;
                self.agriculture = None;
                self.crop = None;
                self.selected = None;
            }
            Command::Toggle => self.open = !self.open,
            Command::Strategic(filter) => {
                self.strategic = Some(filter);
                self.category = None;
                self.kind = None;
                self.agriculture = None;
                self.crop = None;
                self.selected = None;
            }
            Command::Categories => {
                self.strategic = None;
                self.category = None;
                self.kind = None;
                self.agriculture = None;
                self.crop = None;
                self.selected = None;
            }
            Command::Category(category) => {
                self.strategic = None;
                self.category = Some(category);
                self.kind = None;
                self.agriculture = None;
                self.crop = None;
                self.selected = None;
            }
            Command::Kind(kind) => {
                self.strategic = None;
                self.kind = Some(kind);
                self.crop = None;
                self.agriculture = match kind {
                    ResourceType::AgriculturalLand => Some(Field::Cropland),
                    ResourceType::Pasture => Some(Field::Pasture),
                    _ => None,
                };
                self.selected = None;
            }
            Command::Agriculture(field) => {
                self.agriculture = Some(field);
                self.crop = None;
            }
            Command::Crops(page) => self.crop = Some(CropView::Directory(page)),
            Command::Suitability(index, scenario) => {
                self.crop = Some(self.suitability.load(index, scenario).map_or_else(|error| {
                    eprintln!("GAEZ suitability: {error}");
                    CropView::Unreadable
                }, CropView::Map));
            }
            Command::Site(id) => {
                self.selected = Directory::opening().by_id(id).map(|record| Selection::Site(record, polity));
            }
        }
    }

    pub fn scroll_categories(&mut self, size: [u32; 2], point: [f64; 2], steps: f64) -> bool {
        if !self.open || self.category.is_some() || self.strategic.is_some() || self.generalized.is_some() { return false; }
        let (drawer, visible) = category_drawer(size);
        if !crate::lobby::contains(drawer, point) { return false; }
        let max = Category::ALL.len()-visible;
        self.category_offset = self.category_offset.min(max)
            .saturating_add_signed(-steps.signum() as isize).min(max);
        true
    }

    pub fn site(command: Command) -> Option<&'static Resource> {
        let Command::Site(id) = command else { return None; };
        Directory::opening().by_id(id)
    }

    pub fn pick(&mut self, point: [f64; 2], polity: Option<usize>) -> bool {
        let Some(kind) = self.kind else { return false; };
        if self.agriculture.is_some() {
            self.selected = CellId::at(point).map(Selection::Agricultural);
            return true;
        }
        self.selected = Some(LandGrid::opening(kind).and_then(|grid| grid.at(point))
            .map_or(Selection::Unknown, |cell| Selection::Grid(cell, polity)));
        true
    }
}

pub fn available(mode: Mode, page: Page, menu: Menu, market_map: bool, transport: bool) -> bool {
    mode == Mode::Economic && page == Page::Map
        && menu == Menu::None && !market_map && !transport
}

pub fn bounds([width, height]: [u32; 2]) -> [f32; 4] {
    let width = (width as f32 - 30.).clamp(200., 306.);
    [15., 110., width, (height as f32 - 202.).clamp(260., 420.)]
}

fn category_drawer(size: [u32; 2]) -> ([f32; 4], usize) {
    let [x, y, w, h] = bounds(size);
    // Keep the 42 px heading and 42 px footer separate from the scrollable rows.
    let rows = (((h-84.)/29.).floor() as usize).min(Category::ALL.len());
    ([x+12.,y+42.,w-24.,rows as f32*29.-4.],rows)
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn resource_category_rows_leave_the_overview_footer_clear() {
        // Cover the minimum drawer and all row-count transitions to its maximum.
        for height in 360..=720 {
            let size = [640, height];
            let [_, y, _, panel_height] = bounds(size);
            let (drawer, rows) = category_drawer(size);
            assert!((1..=Category::ALL.len()).contains(&rows));
            let footer_top = y + panel_height - 31.;
            assert!(drawer[1] + drawer[3] + 8. <= footer_top);
        }
    }
}

fn view(camera: &Camera, size: [u32; 2]) -> Bounds {
    let angle = camera.extent(size, 24.);
    let [lon, lat] = camera.coordinates();
    let degrees = angle.to_degrees();
    let mut bounds = Bounds::WORLD;
    bounds.south = (lat - degrees).max(-90.);
    bounds.north = (lat + degrees).min(90.);
    if lat.abs() + degrees < 90. {
        let span = (angle.sin() / lat.to_radians().cos()).clamp(0., 1.).asin().to_degrees();
        bounds.west = (lon - span + 180.).rem_euclid(360.) - 180.;
        bounds.east = (lon + span + 180.).rem_euclid(360.) - 180.;
    }
    bounds
}

fn project(camera: &Camera, point: [f64; 2], size: [u32; 2]) -> Option<[f32; 2]> {
    camera.project(point, size).map(|point| point.map(|component| component as f32))
}

fn project_cell(camera: &Camera, size: [u32; 2], bounds: Bounds) -> Option<[[f32; 2]; 4]> {
    let Bounds { west, south, east, north } = bounds;
    let corners = [[west, north], [east, north], [east, south], [west, south]];
    let [Some(a), Some(b), Some(c), Some(d)] = corners.map(|point| project(camera, point, size)) else { return None; };
    Some([a, b, c, d])
}

fn agriculture_color(field: Field) -> [u8; 4] {
    match field {
        Field::Grazing | Field::Pasture => [171, 218, 119, 255],
        Field::Irrigated => [93, 202, 241, 255],
        Field::Rice => [104, 228, 184, 255],
        _ => grid_color(ResourceType::AgriculturalLand),
    }
}

const SUITABILITY_COLORS: [[u8; 4]; 8] = [
    [39, 121, 62, 202], [81, 168, 80, 192], [154, 194, 87, 185], [211, 201, 94, 181],
    [211, 158, 77, 170], [186, 124, 72, 159], [115, 117, 100, 145], [50, 62, 64, 139],
];

fn draw_agriculture(state: &State, field: Field, camera: &Camera, size: [u32; 2], map: &mut Mesh) {
    let level = if camera.mpp > 8_000. { 2 } else if camera.mpp > 1_200. { 1 } else { 0 };
    let bounds = view(camera, size);
    match &state.crop {
        Some(CropView::Map(band)) => {
            for (cell, class) in band.in_view(bounds, level) {
                if let Some(corners) = project_cell(camera, size, cell) {
                    map.shape(&corners, SUITABILITY_COLORS[usize::from(class - 1)]);
                }
            }
        }
        Some(CropView::Unreadable) => return,
        _ => {
            for (cell, fraction) in agriculture::in_view(field, bounds, level) {
                let Some(corners) = project_cell(camera, size, cell) else { continue; };
                let mut ink = agriculture_color(field);
                ink[3] = (26. + 183. * fraction.sqrt()) as u8;
                if fraction == 0. { ink = [39, 55, 62, 85]; }
                map.shape(&corners, ink);
            }
        }
    }
    if let Some(Selection::Agricultural(id)) = state.selected {
        if let Some(corners) = project_cell(camera, size, id.bounds()) {
            for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                map.line(*a, *b, 2., INK);
            }
        }
    }
}

fn grid_color(kind: ResourceType) -> [u8; 4] {
    match kind {
        ResourceType::AgriculturalLand => [235, 192, 93, 255],
        ResourceType::Forest => [66, 181, 133, 255],
        ResourceType::Pasture => [184, 214, 113, 255],
        _ => GOLD,
    }
}

fn draw_grid(map: &mut Mesh, camera: &Camera, size: [u32; 2], grid: &LandGrid, kind: ResourceType) {
    let level = if camera.mpp > 8_000. { 2 } else if camera.mpp > 1_800. { 1 } else { 0 };
    for cell in grid.in_view(view(camera, size), level) {
        let Some(fraction) = cell.fraction_bp else { continue; };
        let Bounds { west, south, east, north } = cell.bounds();
        let corners = [[west, north], [east, north], [east, south], [west, south]];
        let [Some(a), Some(b), Some(c), Some(d)] = corners.map(|point| project(camera, point, size)) else { continue; };
        let mut ink = grid_color(kind);
        ink[3] = (28. + 165. * (f32::from(fraction) / 10_000.).sqrt()) as u8;
        if fraction == 0 { ink = [39, 55, 62, 85]; }
        map.shape(&[a, b, c, d], ink);
    }
}

fn symbol(record: &Resource) -> [u8; 4] {
    match record.development_status {
        Development::Working => [247, 201, 109, 255],
        Development::Discovered | Development::Former => [225, 169, 135, 255],
        Development::Geological | Development::Unknown => [142, 185, 202, 255],
    }
}

fn diamond([x, y]: [f32; 2], radius: f32) -> [[f32; 2]; 4] {
    [[x, y - radius], [x + radius, y], [x, y + radius], [x - radius, y]]
}

fn draw_area(map: &mut Mesh, camera: &Camera, size: [u32; 2], record: &Resource, active: bool, selected: bool) {
    let Geometry::Polygon(rings) = &record.geometry else { return; };
    let index = ResourceType::ALL.iter().position(|&kind| kind == record.resource_type).unwrap_or(0);
    let palette = [[239,182,83],[120,210,216],[194,144,223],[152,212,131],[224,154,139],[183,188,239]];
    let [r,g,b] = palette[index%palette.len()];
    let color = [r,g,b,if selected {255} else if active {220} else {148}];
    let width = if selected {2.0} else {1.15};
    let dash = 4. + (index%4) as f32*1.35;
    let period = dash+4.;
    let [w,h] = size.map(|n| n as f32);
    for ring in rings {
        let mut phase = (index as f32*2.1).rem_euclid(period);
        for (a,b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let (Some(a),Some(b)) = (project(camera,*a,size),project(camera,*b,size)) else {continue;};
            let diff = [b[0]-a[0],b[1]-a[1]];
            let length = diff[0].hypot(diff[1]);
            if length < 0.02 {continue;}
            let mut visible = [0_f32,1.];
            for ((start,delta),limit) in a.into_iter().zip(diff).zip([w,h]) {
                if delta.abs()<0.001 {
                    if start < -4. || start > limit+4. {visible=[1.,0.];}
                    continue;
                }
                let first=(-4.-start)/delta;
                let last=(limit+4.-start)/delta;
                visible[0]=visible[0].max(first.min(last));
                visible[1]=visible[1].min(first.max(last));
            }
            if visible[0]<visible[1] {
                let start=visible[0]*length;
                let end=visible[1]*length;
                let mut tick=((start+phase)/period).floor()*period-phase;
                let at=|distance:f32| [a[0]+diff[0]*distance/length,a[1]+diff[1]*distance/length];
                while tick<end {
                    let lo=tick.max(start);
                    let hi=(tick+dash).min(end);
                    if hi>lo {
                        if selected {map.line(at(lo),at(hi),width+1.5,[24,32,33,205]);}
                        map.line(at(lo),at(hi),width,color);
                    }
                    tick+=period;
                }
            }
            phase=(phase+length).rem_euclid(period);
        }
    }
}

pub fn draw_layer(state: &State, camera: &Camera, size: [u32; 2], year: i32, map: &mut Mesh, hits: &mut Vec<Hit>) {
    if let Some(snapshot) = state.strategic_snapshot(camera, size, year) {
        resource_overlay::draw(&snapshot, map);
        return;
    }
    if let Some(category) = state.category {
        let areas = Directory::opening().areas_in_view(category, view(camera,size), year);
        let selected = |record: &Resource| matches!(state.selected, Some(Selection::Site(site,_)) if site.resource_id==record.resource_id);
        for record in areas.filter(|site| resource_overlay::published_site(site, year)) {
            draw_area(map,camera,size,record,state.kind==Some(record.resource_type),selected(record));
        }
    }
    let Some(kind) = state.kind else { return; };
    if let Some(field) = state.agriculture {
        draw_agriculture(state, field, camera, size, map);
        return;
    }
    if let Some(grid) = LandGrid::opening(kind) {
        draw_grid(map, camera, size, grid, kind);
        if let Some(Selection::Grid(cell, _)) = state.selected {
            let Bounds { west, south, east, north } = cell.bounds();
            let corners = [[west, north], [east, north], [east, south], [west, south]];
            for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                if let (Some(a), Some(b)) = (project(camera, *a, size), project(camera, *b, size)) {
                    map.line(a, b, 2., INK);
                }
            }
        }
        return;
    }
    let span = if camera.mpp > 3_500. { 44. } else { 14. };
    let mut occupied = HashMap::<_, Vec<([f32; 2], &Resource)>>::new();
    let priority = |site: &Resource| (
        site.development_status == Development::Working,
        site.evidence_status == Evidence::Confirmed,
        site.kind == EntityKind::Working,
    );
    for record in Directory::opening().in_view(kind, view(camera, size), year)
        .filter(|site| resource_overlay::published_site(site, year)) {
        let Some([x, y]) = project(camera, record.geometry.anchor(), size) else { continue; };
        if x < 0. || y < 56. || x > size[0] as f32 || y > size[1].saturating_sub(53) as f32 { continue; }
        let key = ((x / span) as i32, (y / span) as i32);
        occupied.entry(key).or_default().push(([x, y], record));
    }
    let mut symbols: Vec<_> = occupied.into_iter().collect();
    symbols.sort_unstable_by_key(|(key, _)| *key);
    for (_, mut group) in symbols {
        group.sort_by(|a, b| priority(b.1).cmp(&priority(a.1)).then_with(|| a.1.resource_id.cmp(&b.1.resource_id)));
        let selected = group.iter().position(|(_, record)| {
            matches!(state.selected, Some(Selection::Site(site, _)) if site.resource_id == record.resource_id)
        });
        let count = group.len();
        let ([x, y], record) = group[selected.unwrap_or(0)];
        let next = selected.map_or(0, |i| (i + 1) % count);
        let working = count == 1 && record.kind == EntityKind::Working;
        let ink = symbol(record);
        let radius = if kind.category() == Category::Renewable {
            let radius = if count > 1 { 9. } else { 6. };
            map.shape(&diamond([x, y], radius + 2.), if selected.is_some() { INK } else { DARK });
            map.shape(&diamond([x, y], radius), ink);
            if !working { map.shape(&diamond([x, y], radius * 0.47), DARK); }
            radius
        } else {
            let radius = map_markers::DIAMOND_RADIUS + 1.;
            if selected.is_some() { map_markers::diamond(map, [x, y], radius + 3., INK, false); }
            map_markers::diamond(map, [x, y], radius, ink, working);
            map_markers::glyph(map, "pick", [x, y], radius * 1.55, if working { DARK } else { ink });
            radius
        };
        hits.push(Hit {
            area: [x - radius - 4., y - radius - 4., radius * 2. + 8., radius * 2. + 8.],
            action: Action::Resources(Command::Site(&group[next].1.resource_id)),
        });
    }
}

pub fn draw_labels(state: &State, camera: &Camera, size: [u32; 2], year: i32,
    formal: &Display<'_>, text: &mut Mesh) {
    let Some(snapshot) = state.strategic_snapshot(camera, size, year) else { return; };
    for label in &snapshot.labels {
        let value = formal.skin.choose(&label.text_zh, &label.text_en);
        let end = value.char_indices().nth(resource_overlay::MAX_LABEL_GLYPHS)
            .map_or(value.len(), |(offset, _)| offset);
        formal.skin.text(text, &value[..end], 0, label.position, label.width, INK);
    }
}

pub fn draw_panel(state: &State, world: &World, formal: &Display<'_>, size: [u32; 2],
    year: i32, panel: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    let [x, y, w, h] = bounds(size);
    panel.rect(x, y, w, h, DARK);
    panel.rect(x, y, w, 1., GOLD);
    panel.rect(x, y + h - 1., w, 1., GOLD);
    let skin = formal.skin;
    let title = |labels: [&str; 2]| skin.choose(labels[0], labels[1]).to_owned();
    let label = |text: &mut Mesh, value: &str, dy: f32, ink| skin.text(text, value, 0, [x + 12., y + dy], w - 24., ink);
    let command = |area, name: &str, action, active, panel: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>|
        formal.row(panel, text, hits, area, name, Some(Action::Resources(action)), active);
    label(text, skin.choose("资源分布", "Resources"), 8., INK);
    command([x + w - 74., y + 7., 62., 25.], skin.choose("关闭", "Close"), Command::Toggle, false, panel, text, hits);
    if let Some(filter) = state.generalized {
        use ResourceLayerKind::*;
        command([x + 12., y + 41., w - 24., 25.], skin.choose("广义资源总览", "Resource layers"),
            Command::Generalized(None), filter.is_none(), panel, text, hits);
        let column = (w - 29.) * 0.5;
        for (i, (kind, names)) in [
            (NaturalBase, ["自然底盘","Land"]),
            (UndergroundDeposit, ["地下矿藏","Mines"]),
            (PublicAndPrivateStock, ["公开与私仓","Stocks"]),
            (InTransitAndDetained, ["在途与滞留","Transit"]),
            (PrivateHoards, ["民间窖藏","Hoards"]),
            (UnclearedBattlefield, ["未扫战场","Salvage"]),
            (LostTreasureAndWreck, ["遗宝与沉船","Wrecks"]),
            (RuinsHeritageAndSoftFactors, ["废墟与人文","Heritage"]),
        ].into_iter().enumerate() {
            let left = x + 12. + (column + 5.) * (i % 2) as f32;
            let top = y + 73. + (i / 2) as f32 * 29.;
            command([left,top,column,25.],&title(names),Command::Generalized(Some(kind)),
                filter == Some(kind),panel,text,hits);
        }
        command([x + 12., y + 194., w - 24., 25.],skin.choose("战略资源总览","Strategic overview"),
            Command::Strategic(None),false,panel,text,hits);
        label(text,skin.choose("外省估算仅显示区域密度", "Regional estimates: density only"),228.,SUBTLE);
        if h >= 284. {
            label(text,skin.choose("金：在采 · 铜：已探明 · 叉：废弃", "Gold: active / copper: known / ×: former"),250.,SUBTLE);
        }
        if h >= 306. {
            label(text,skin.choose("！：滞留货 · 交叉与环：遗留物","! Detained / crossed ring: salvage"),272.,SUBTLE);
        }
        return;
    }
    if let Some(filter) = state.strategic {
        command([x + 12., y + 41., w - 24., 25.], skin.choose("战略资源总览", "Strategic overview"),
            Command::Strategic(None), filter.is_none(), panel, text, hits);
        let column = (w - 29.) * 0.5;
        for (i, kind) in ResourceKind::ALL.into_iter().enumerate() {
            let left = x + 12. + (column + 5.) * (i % 2) as f32;
            let top = y + 73. + (i / 2) as f32 * 29.;
            command([left, top, column, 25.], &title(kind.name()),
                Command::Strategic(Some(kind)), filter == Some(kind), panel, text, hits);
            panel.rect(left + column - 8., top + 7., 3., 11., kind.color());
        }
        command([x + 12., y + 194., column, 25.], skin.choose("广义资源", "Layers"),
            Command::Generalized(None), false, panel, text, hits);
        command([x + 17. + column, y + 194., column, 25.], skin.choose("详细资源目录", "Catalogue"),
            Command::Categories, false, panel, text, hits);
        label(text, skin.choose("色块：土地覆盖 · 图标：产区", "Land cover / resource anchors"), 228., SUBTLE);
        if h >= 290. {
            label(text, skin.choose("容量为情景上限；储量未知", "Capacity ceilings; reserves unknown"), 250., SUBTLE);
        }
        if h >= 312. {
            if let Some(cached) = state.overlay.borrow().as_ref() {
                let stats = &cached.snapshot.stats;
                label(text, &format!("{} {} / {} · {} {}", skin.choose("标记", "Markers"),
                    stats.drawn_markers, stats.marker_budget, skin.choose("标签", "Labels"),
                    cached.snapshot.labels.len()), 272., SUBTLE);
            }
        }
        if h >= 334. {
            label(text, skin.choose("渔港：邻近海岸资源参考", "Ports: nearby coastal potential"), 294., SUBTLE);
        }
        return;
    }
    let Some(category) = state.category else {
        let (drawer, visible) = category_drawer(size);
        let offset = state.category_offset.min(Category::ALL.len()-visible);
        let [left,top,span,_] = drawer;
        let scrollbar = crate::formal_ui::drawer_scrollbar(drawer,visible,Category::ALL.len(),offset);
        for (i, category) in Category::ALL.into_iter().skip(offset).take(visible).enumerate() {
            command([left, top+i as f32*29., span-if scrollbar.is_some() {20.} else {0.}, 25.],
                &title(category.name()), Command::Category(category), false, panel, text, hits);
        }
        if let Some((track,thumb)) = scrollbar {
            panel.rect(track[0],track[1],track[2],track[3],DARK);
            panel.rect(thumb[0]+3.,thumb[1],thumb[2]-6.,thumb[3],GOLD);
        }
        command([x + 12., y + h - 31., w - 24., 25.], skin.choose("战略资源总览", "Strategic overview"),
            Command::Strategic(None), false, panel, text, hits);
        return;
    };
    if let Some(field) = state.agriculture {
        let column = (w - 29.) * 0.5;
        if let Some(crop_view) = &state.crop {
            command([x + 12., y + 41., 105., 25.], skin.choose("农业资源", "Agriculture"), Command::Agriculture(field), false, panel, text, hits);
            skin.text(text, skin.choose("作物适宜性", "Crop suitability"), 0, [x + 127., y + 43.], w - 139., INK);
            match crop_view {
                CropView::Directory(page) => {
                    const PER_PAGE: usize = 8;
                    let available = state.suitability.available();
                    let pages = available.len().div_ceil(PER_PAGE);
                    for (i, &index) in available.iter().skip(page * PER_PAGE).take(PER_PAGE).enumerate() {
                        let crop = &suitability::crops()[index];
                        command([x + 12. + (column + 5.) * (i % 2) as f32, y + 73. + (i / 2) as f32 * 29., column, 25.],
                            skin.choose(&crop.zh, &crop.en), Command::Suitability(index, Scenario::Rainfed), false, panel, text, hits);
                    }
                    if *page > 0 {
                        command([x + 12., y + 193., 75., 25.], skin.choose("上一页", "Previous"), Command::Crops(page - 1), false, panel, text, hits);
                    }
                    if page + 1 < pages {
                        command([x + w - 87., y + 193., 75., 25.], skin.choose("下一页", "Next"), Command::Crops(page + 1), false, panel, text, hits);
                    }
                }
                CropView::Map(band) => {
                    let crop = band.crop();
                    command([x + 12., y + 73., column, 25.], skin.choose(&crop.zh, &crop.en),
                        Command::Crops(0), true, panel, text, hits);
                    let scenarios = [(Scenario::Rainfed, ["雨养", "Rainfed"]), (Scenario::GravityIrrigation, ["重力灌溉", "Gravity irrigation"])];
                    for (i, (scenario, name)) in scenarios.into_iter().enumerate() {
                        if state.suitability.has(crop, scenario) {
                            command([x + 12. + (column + 5.) * i as f32, y + 102., column, 25.],
                                &title(name), Command::Suitability(band.index, scenario), band.scenario == scenario, panel, text, hits);
                        }
                    }
                    label(text, skin.choose("1961–1990 气候 · 低投入", "1961–1990 climate · Low inputs"), 135., SUBTLE);
                    let strip = (w - 24.) / 8.;
                    for (i, color) in SUITABILITY_COLORS.into_iter().enumerate() {
                        panel.rect(x + 12. + i as f32 * strip, y + 160., strip, 8., color);
                    }
                    label(text, skin.choose("1 最高 · 8 不适宜", "1 Highest · 8 Unsuitable"), 174., SUBTLE);
                    label(text, skin.choose("透明 · 无资料或水域", "Clear · Water or no data"), 195., SUBTLE);
                    if let Some(Selection::Agricultural(cell)) = state.selected {
                        let class = match band.class_at(cell) {
                            Some(9) => skin.choose("水域", "Water").to_owned(),
                            Some(class) => format!("{} {class} / 8", skin.choose("适宜性等级", "Suitability class")),
                            None => skin.choose("无资料", "No data").to_owned(),
                        };
                        label(text, &class, 217., INK);
                        if h >= 266. {
                            label(text, &cell.to_string(), 239., SUBTLE);
                        }
                    }
                }
                CropView::Unreadable => {
                    command([x + 12., y + 73., column, 25.], skin.choose("选择作物", "Choose crop"),
                        Command::Crops(0), false, panel, text, hits);
                    label(text, skin.choose("无法读取作物数据", "Crop data could not be read"), 110., SUBTLE);
                }
            }
            return;
        }
        command([x + 12., y + 41., 105., 25.], &title(category.name()), Command::Category(category), false, panel, text, hits);
        skin.text(text, skin.choose("农业资源", "Agriculture"), 0, [x + 127., y + 43.], w - 139., INK);
        let fields = [Field::Cropland, Field::Grazing, Field::Pasture, Field::Irrigated, Field::Rainfed, Field::Rice];
        for (i, choice) in fields.into_iter().enumerate() {
            command([x + 12. + (column + 5.) * (i % 2) as f32, y + 73. + (i / 2) as f32 * 29., column, 25.],
                &title(choice.name()), Command::Agriculture(choice), field == choice, panel, text, hits);
        }
        let offset = if state.suitability.available().is_empty() { 0. } else {
            command([x + 12., y + 160., column, 25.], skin.choose("作物适宜性", "Crop suitability"),
                Command::Crops(0), false, panel, text, hits);
            29.
        };
        label(text, skin.choose("1900 年估算 · 5 角分网格", "1900 estimates · 5 arc-minute cells"), 163. + offset, SUBTLE);
        label(text, skin.choose("深灰 · 零   透明 · 无资料", "Gray · zero   Clear · no data"), 185. + offset, SUBTLE);
        if let Some(Selection::Agricultural(id)) = state.selected {
            let amount = |value: Option<f32>| value.map_or_else(
                || skin.choose("无资料", "No data").to_owned(),
                |area| format!("{area:.2} ha"),
            );
            label(text, &format!("{}  {}", title(field.name()), amount(id.hectares(field))), 208. + offset, INK);
            if h >= 251. + offset {
                label(text, &format!("{}  {}", skin.choose("陆地", "Land"), amount(id.hectares(Field::Land))), 230. + offset, SUBTLE);
            }
            if h >= 298. + offset {
                label(text, &format!("{}  {:.2} ha", skin.choose("网格总面积", "Cell area"), id.area_ha()), 252. + offset, SUBTLE);
                label(text, &id.to_string(), 274. + offset, SUBTLE);
            }
        }
        return;
    }
    command([x + 12., y + 41., 83., 25.], skin.choose("类别", "Categories"), Command::Categories, false, panel, text, hits);
    skin.text(text, &title(category.name()), 0, [x + 106., y + 43.], w - 117., INK);
    let column = (w - 29.) * 0.5;
    let mut count: usize = 0;
    for (i, kind) in ResourceType::ALL.iter().copied().filter(|kind| kind.category() == category).enumerate() {
        command([x + 12. + (column + 5.) * (i % 2) as f32, y + 73. + (i / 2) as f32 * 29., column, 25.],
            &title(kind.name()), Command::Kind(kind), state.kind == Some(kind), panel, text, hits);
        count += 1;
    }
    let Some(kind) = state.kind else { return; };
    let mut dy = 79. + count.div_ceil(2) as f32 * 29.;
    let grid = LandGrid::opening(kind);
    let mut lines = Vec::new();
    if grid.is_some() {
        lines.push(skin.choose("1900 年估算 · 原始网格 0.25°", "1900 estimate · 0.25° source cells").into());
        lines.push(skin.choose("深灰：0% · 透明：无资料", "Gray: 0% · Clear: no data").into());
    } else if Directory::opening().in_view(kind, Bounds::WORLD, year).any(|site| resource_overlay::published_site(site,year)) {
        if kind.category() == Category::Renewable {
            lines.push(skin.choose("空心：区域或汇集点", "Hollow: district or cluster").into());
            lines.push(skin.choose("金色：已开发 · 蓝色：待核实", "Gold: developed · Blue: unverified").into());
        } else {
            lines.push(skin.choose("空心：矿区、矿床或汇集点", "Hollow: district, deposit or cluster").into());
            lines.push(skin.choose("金色：开采 · 棕色：已知", "Gold: active · Brown: known").into());
        }
        lines.push(skin.choose("空白：未核实", "Blank: unverified").into());
    } else {
        lines.push(skin.choose("此时期暂无已纳入的记录", "No mapped records for this period").into());
    }
    let mut owner = None;
    match &state.selected {
        Some(Selection::Site(site, polity)) if resource_overlay::published_site(site,year) => {
            owner = *polity;
            lines.push(skin.choose(site.name_zh.as_deref().unwrap_or(&site.name), &site.name).into());
            let status = match site.development_status {
                Development::Working if kind.category() == Category::Renewable => ["已开发", "Developed"],
                Development::Working => ["开采中", "Active"],
                Development::Former => ["已停采", "Former working"],
                Development::Discovered => ["已发现", "Discovered"],
                Development::Geological => ["地质记录", "Geological occurrence"],
                Development::Unknown => ["开采状态未知", "Working status unknown"],
            };
            let evidence = match site.evidence_status {
                Evidence::Confirmed => ["有史料", "Documented"],
                Evidence::Estimated => ["估算", "Estimated"],
                Evidence::Unknown => ["待核实", "Unverified"],
            };
            lines.push(format!("{} · {}", title(status), title(evidence)));
            if let Some(year) = site.discovered_on {
                lines.push(format!("{} {}", skin.choose("发现", "Discovered"), year));
            }
            if let Some(first) = site.first_production_year {
                let years = site.last_production_year.map_or_else(
                    || first.to_string(),
                    |last| format!("{first} / {last}"),
                );
                lines.push(format!("{} {}", skin.choose("生产记录", "Production records"), years));
            }
            let precision = site.spatial_accuracy_m.map_or_else(
                || skin.choose("位置精度未知", "Position accuracy unknown").to_owned(),
                |m| format!("{} ±{:.1} km", skin.choose("位置精度", "Position accuracy"), f64::from(m) / 1000.),
            );
            lines.push(precision);
            if let Some(variant) = &site.variant { lines.push(variant.clone()); }
            if let Some(attributes) = &site.attributes { lines.push(attributes.clone()); }
        }
        Some(Selection::Grid(cell, polity)) => {
            owner = *polity;
            let b = cell.bounds();
            lines.push(format!("{:.2}° … {:.2}° / {:.2}° … {:.2}°", b.west, b.east, b.south, b.north));
            lines.push(cell.fraction_bp.map_or_else(
                || skin.choose("此网格无资料", "No data for this cell").to_owned(),
                |bp| format!("{} {:.2}%", skin.choose("网格覆盖", "Cell cover"), f64::from(bp) / 100.),
            ));
        }
        Some(Selection::Unknown) => lines.push(skin.choose("此处暂无已核实地点", "No verified site here").into()),
        _ => {}
    }
    if let Some(polity) = owner.and_then(|index| world.polities.get(index)) {
        lines.push(skin.country_name(polity).into());
    } else if matches!(state.selected, Some(Selection::Site(..))) {
        lines.push(skin.choose("地图归属待核实", "Map jurisdiction unverified").into());
    }
    for line in lines {
        if dy + 20. > h { break; }
        label(text, &line, dy, SUBTLE);
        dy += 22.;
    }
}

/// Render hook for the economic page and the military 25/5 km annotation pass.
/// Admin/Place anchors use the host's verified gazetteer. No fallbacks to a
/// parent site, live market, camera centre or nearest visible point.
/// Bind the authorized projection to the two existing map passes. No debug
/// inventory, scene camera location or minimap can confer in-character access.
pub(crate) fn draw_world_projection(
    pass: Pass, simulation: &wwo_map_lab::formal_bootstrap::InitialWorld, world: &crate::world::World,
    camera: &Camera, size: [u32; 2], year: i32, map: &mut Mesh,
) {
    use wwo_map_lab::resource_layers::{contract::StandardCommodity, natural_and_transit as records};
    let player_district = simulation.resource_player_district();
    let region = player_district.filter(|&id| world.fixed_admin_index(id)
        .and_then(|index| world.admin.get(index)).is_some_and(|a| a.level() == Some(2)));
    let mut viewer = Observer::for_player(simulation, region);
    let mut rows = Vec::new();
    let bounds = view(camera, size);
    let accepts = |kind| matches!(pass, Pass::Economic(None))
        || matches!(pass, Pass::Economic(Some(selected)) if selected == kind);
    let army_pass = matches!(pass, Pass::Military(_));
    if army_pass || accepts(ResourceLayerKind::UnclearedBattlefield) {
        rows.extend(simulation.battlefield_resource_entries());
    }
    if army_pass || accepts(ResourceLayerKind::InTransitAndDetained) {
        rows.extend(records::shipments(simulation, |_| records::DetentionOutcome::Unresolved));
    }
    if accepts(ResourceLayerKind::NaturalBase) || accepts(ResourceLayerKind::UndergroundDeposit) {
        let level = if camera.mpp > 8_000. { 2 } else if camera.mpp > 1_800. { 1 } else { 0 };
        rows.extend(records::geography(bounds, level, year,
            |point| simulation.resource_work_at(point), |_| records::MineObservation::default()));
        if accepts(ResourceLayerKind::NaturalBase) {
            rows.extend(simulation.resource_player_fisheries(bounds));
        }
    }
    if accepts(ResourceLayerKind::PublicAndPrivateStock) {
        // Stock rows are sourced only from delayed telegraph snapshots. Wallets
        // or live debug state are never used as a fallback.
        let goods: Vec<_> = ["wheat", "rice", "timber", "coal", "steel", "machinery", "small_arms", "ammunition"]
            .into_iter().filter_map(StandardCommodity::from_id).collect();
        if let Some(source) = simulation.player_current_place().and_then(|place| simulation.market_center_at(place)) {
            rows.extend(records::public_stocks(simulation, &source, player_district, &goods));
        }
        rows.extend(simulation.resource_player_plants());
    }
    if accepts(ResourceLayerKind::PrivateHoards) || accepts(ResourceLayerKind::LostTreasureAndWreck) {
        use wwo_map_lab::resource_layers::contract::AccessRequirement;
        for row in simulation.resource_observed_hoards() {
            if let AccessRequirement::Intel(key) = &row.access {
                if let Some((site, dossier)) = key.strip_prefix("hoard:")
                    .and_then(|s| s.split_once(":dossier:"))
                    .and_then(|(site, dossier)| Some((site.parse::<u64>().ok()?, dossier.parse::<u64>().ok()?)))
                {
                    if viewer.register_dossier(&row.id, site, dossier) { rows.push(row); }
                }
            }
        }
    }
    if accepts(ResourceLayerKind::RuinsHeritageAndSoftFactors) {
        rows.extend(world.places.iter().filter(|place| {
            simulation.can_read_place_record(&place.id)
                && crate::map_facilities::PlaceFilter::Heritage.visible(place, &place.symbol, None)
        }).filter_map(|place| records::heritage(&place.id, &place.name, true)));
    }
    let _projection = draw_projection(pass, &viewer, &rows, camera, size, map, |anchor| match anchor {
        ResourceAnchor::Admin(id) => {
            let area = world.admin.get(world.fixed_admin_index(*id)?)?;
            if area.level() != Some(2) { return None; }
            let [west, south, east, north] = area.bounds;
            let span = (east - west).rem_euclid(360.);
            Some([(west + span / 2. + 180.).rem_euclid(360.) - 180., (south + north) / 2.])
        }
        ResourceAnchor::Place(id) => world.places.iter().find(|place| place.id.as_str() == id)
            .map(|place| place.coordinates),
        _ => None,
    });
}

pub(crate) fn draw_projection(
    pass: Pass, viewer: &Observer<'_>, rows: &[ResourceEntry], camera: &Camera,
    size: [u32; 2], map: &mut Mesh,
    mut resolve: impl FnMut(&ResourceAnchor) -> Option<[f64;2]>,
) -> Projection {
    let Some(zoom) = Zoom::from_mpp(camera.mpp) else {
        return Projection {zoom: Zoom::kilometres(2.).unwrap(), markers: Vec::new(), regions: Vec::new()};
    };
    let frame = map_projection::project(viewer, pass, rows, zoom, size, |anchor| {
        let geo = match anchor {
            ResourceAnchor::Cell25(c) | ResourceAnchor::Cell5(c) => c.center_lon_lat(),
            ResourceAnchor::GeoCoord(point) => *point,
            ResourceAnchor::Admin(_) | ResourceAnchor::Place(_) => resolve(anchor)?,
        };
        if !ResourceAnchor::GeoCoord(geo).is_valid() { return None; }
        let [x,y] = camera.project(geo,size)?.map(|v| v as f32);
        (y >= 55. && y < size[1].saturating_sub(51) as f32).then_some([x,y])
    });
    resource_overlay::draw_projected(&frame,map);
    frame
}

#[cfg(test)]
mod p74_render {
    use super::*;
    use wwo_map_lab::resource_layers::contract::{
        ResourceVisibility, AccessRequirement, ResourceSummary, ResourceStatus,
    };

    #[test]
    fn hidden_points_have_no_mesh_or_hover_and_cannot_trigger_resolver() {
        let size = [1280,720];
        let mut camera = Camera::new(size);
        camera.focus([15.,48.],300.,size);
        let mut mesh = Mesh::default();
        let mut item = ResourceEntry {
            id: "stash".into(), anchor: ResourceAnchor::Place("private".into()),
            kind: ResourceLayerKind::PrivateHoards, stacks: Vec::new(),
            status: ResourceStatus::Frozen, decay:None, visibility:ResourceVisibility::SecretIntel,
            access:AccessRequirement::Intel("hoard:2:dossier:6".into()),
            regional_admin:None, observed_minute:None,
            hover:ResourceSummary {title:"closed".into(),detail:None},
        };
        let viewer = Observer::public(0);
        let hidden = draw_projection(Pass::Economic(None),&viewer,std::slice::from_ref(&item),
            &camera,size,&mut mesh,|_| panic!("resolved hidden site"));
        assert!(hidden.markers.is_empty() && hidden.regions.is_empty());
        assert!(mesh.vertices.is_empty() && mesh.indices.is_empty());
        item.kind = ResourceLayerKind::UndergroundDeposit;
        item.visibility = ResourceVisibility::Public;
        item.access = AccessRequirement::None;
        for status in [ResourceStatus::Working,ResourceStatus::Discovered,ResourceStatus::Former] {
            item.status = status;
            let mut symbol = Mesh::default();
            let visible = draw_projection(Pass::Economic(None),&viewer,std::slice::from_ref(&item),
                &camera,size,&mut symbol,|_| Some([15.,48.]));
            assert_eq!(visible.markers.len(),1);
            assert!(visible.hit_test(visible.markers[0].at).is_some());
            assert!(!symbol.vertices.is_empty() && symbol.vertices.len() < 100);
            assert!(symbol.indices.iter().all(|&i| (i as usize) < symbol.vertices.len()));
        }
    }
}
