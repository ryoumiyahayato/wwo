use std::{cell::{Ref, RefCell}, collections::HashMap, path::Path};

use wwo_map_lab::formal_bootstrap::InitialWorld;
use wwo_map_lab::mineral_lifecycle::{self, MineralBook};
use wwo_map_lab::resource_layers::contract::{MineralHaltReason, MineralSiteStatus};
use wwo_map_lab::resource_geography::{
    agriculture::{self, suitability::{self, Scenario}, CellId, Field},
    Bounds, Category, Development, Directory, EntityKind, Evidence, Geometry, GridCell, LandGrid,
    Resource, ResourceType,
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
const GOLD: [u8; 4] = [183, 151, 95, 255];
const DARK: [u8; 4] = [13, 23, 31, 250];

#[derive(Clone, Copy)]
pub enum Command {
    Toggle,
    Strategic(Option<ResourceKind>),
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
    strategic_offset: usize,
    overlay: RefCell<Option<CachedOverlay>>,
    overview: RefCell<Option<(Camera, [u32; 2], i32, Mode, Option<i64>, Mesh)>>,
    category_offset: usize,
    // Current draw only: marker count and whether a group represents the selection.
    projected_groups: std::cell::Cell<Option<(usize, bool)>>,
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
    world_minute: Option<i64>,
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
    pub fn invalidate(&mut self) {
        self.overlay.get_mut().take();
        self.overview.get_mut().take();
    }

    pub fn draw_overview(
        &self,
        camera: &Camera,
        size: [u32; 2],
        year: i32,
        mode: Mode,
        world: Option<&InitialWorld>,
        map: &mut Mesh,
    ) {
        let minute = world.map(|w| w.clock().snapshot().total_minutes);
        let mut cache = self.overview.borrow_mut();
        if let Some((previous, viewport, date, layer, cached_minute, mesh)) = cache.as_ref() {
            if previous == camera && *viewport == size && *date == year && *layer == mode && *cached_minute == minute {
                map.append(mesh);
                return;
            }
        }
        let mesh = match world {
            Some(world) => {
                let scope = world.resource_viewer_for_player();
                let live_minerals = world.mineral_site_live_states(&scope);
                let layer_entries = world.resource_layer_entries(&scope);
                resource_overlay::overview_live(camera, size, year, mode, &live_minerals, &layer_entries)
            }
            None => resource_overlay::overview(camera, size, year, mode),
        };
        map.append(&mesh);
        *cache = Some((camera.clone(), size, year, mode, minute, mesh));
    }

    pub fn new(data: &Path) -> Self {
        Self { suitability: suitability::Directory::open(data), strategic: Some(None), ..Self::default() }
    }

    fn strategic_snapshot_world(
        &self,
        camera: &Camera,
        size: [u32; 2],
        year: i32,
        world: &InitialWorld,
    ) -> Option<Ref<'_, resource_overlay::Snapshot>> {
        let filter = self.strategic?;
        let minute = Some(world.clock().snapshot().total_minutes);
        let changed = self.overlay.borrow().as_ref().is_none_or(|old| {
            old.camera != *camera || old.size != size || old.year != year
                || old.filter != filter || old.world_minute != minute
        });
        if changed {
            let scope = world.resource_viewer_for_player();
            let live_minerals = world.mineral_site_live_states(&scope);
            let layer_entries = world.resource_layer_entries(&scope);
            *self.overlay.borrow_mut() = Some(CachedOverlay {
                camera: camera.clone(),
                size,
                year,
                filter,
                world_minute: minute,
                snapshot: resource_overlay::snapshot_live(camera, size, year, filter, &live_minerals, &layer_entries),
            });
        }
        Some(Ref::map(self.overlay.borrow(), |cached| &cached.as_ref().unwrap().snapshot))
    }

    /// Project only on view changes. A settlement or reload can change reserves
    /// within the same year, so refresh the bounded list of visible hits.
    fn strategic_snapshot(&self, camera: &Camera, size: [u32; 2], year: i32, minerals: Option<&MineralBook>)
        -> Option<Ref<'_, resource_overlay::Snapshot>> {
        let filter = self.strategic?;
        let changed = self.overlay.borrow().as_ref().is_none_or(|old|
            old.camera != *camera || old.size != size || old.year != year
                || old.filter != filter || old.world_minute.is_some());
        if changed {
            *self.overlay.borrow_mut() = Some(CachedOverlay { camera: camera.clone(), size,
                year, filter, world_minute: None, snapshot: resource_overlay::snapshot(camera, size, year, filter) });
        }
        if !changed || minerals.is_some() {
            self.overlay.borrow_mut().as_mut().unwrap().snapshot
                .refresh_reserves(minerals.unwrap_or_else(|| mineral_lifecycle::opening()));
        }
        Some(Ref::map(self.overlay.borrow(), |cached| &cached.as_ref().unwrap().snapshot))
    }

    pub fn command(&mut self, command: Command, polity: Option<usize>) {
        self.projected_groups.set(None);
        self.overlay.get_mut().take();
        match command {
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
        if !self.open || self.category.is_some() { return false; }
        let ((drawer, visible), rows, offset) = if self.strategic.is_some() {
            (strategic_drawer(size), STRATEGIC_ROWS, &mut self.strategic_offset)
        } else {
            (category_drawer(size), Category::ALL.len(), &mut self.category_offset)
        };
        if !crate::lobby::contains(drawer, point) { return false; }
        let max = rows-visible;
        *offset = (*offset).min(max)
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
    matches!(mode, Mode::Geographic | Mode::Economic) && page == Page::Map
        && menu == Menu::None && !market_map && !transport
}

pub fn bounds([width, height]: [u32; 2]) -> [f32; 4] {
    let width = (width as f32 - 30.).clamp(200., 306.);
    [15., 110., width, (height as f32 - 202.).clamp(260., 420.)]
}

fn scroll_height(size: [u32; 2]) -> f32 {
    // Between the flag (80) and the portrait, including its 8 px margin.
    bounds(size)[3].min((size[1] as f32 - 181. - 80.).max(154.))
}

pub(crate) fn panel_bounds(state:&State,hud: &crate::formal_ui::Hud, size: [u32; 2]) -> [f32; 4] {
    panel_layout(state,hud,size).0
}

fn panel_layout(state:&State,hud:&crate::formal_ui::Hud,size:[u32;2])->([f32;4],f32,bool) {
    let mut area=bounds(size);
    let mut foot=0_f32;
    let mut compact=false;
    if state.strategic.is_some() || state.category.is_none() {
        area[3]=scroll_height(size);
    }
    if state.strategic.is_none() && state.agriculture.is_none() && state.kind.is_none() {
        let height=if let Some(category)=state.category {
            let n=ResourceType::ALL.iter().filter(|kind|kind.category()==category).count();
            85.+29.*n.div_ceil(2) as f32
        } else {84.+29.*category_drawer(size).1 as f32};
        area[3]=area[3].min(height);
    }
    // The default floating origin adds 27 px. Keep an 8 px gap above
    // the map character card (h - 173). Saved positions still win.
    area[1]=area[1].min(size[1] as f32-173.-8.-area[3]-27.);
    // A pick without a site adds a message inside the existing catalogue.
    let catalogue_only = matches!(state.selected, None | Some(Selection::Unknown));
    if state.strategic.is_none() && state.agriculture.is_none() && catalogue_only {
        if let (Some(category), Some(_)) = (state.category, state.kind) {
            let count = ResourceType::ALL.iter().filter(|kind| kind.category() == category).count();
            let notes = 79. + 29. * count.div_ceil(2) as f32;
            // Reserve the largest opening legend, independent of survey coverage.
            area[3] = area[3].min(notes + 3. * 22. + 12.);
            area[1] = area[1].max(53_f32.min(size[1] as f32-181.-area[3]-27.));
        }
    }
    if state.strategic.is_none() && state.agriculture.is_none() {
        if let Some(category) = state.category.filter(|c|state.kind.is_some() || *c!=Category::Renewable) {
            let [sw,sh]=size.map(|v|v as f32);
            let count=ResourceType::ALL.iter().filter(|kind| kind.category()==category).count();
            let notes=79.+29.*count.div_ceil(2) as f32;
            let site=match &state.selected {
                Some(Selection::Site(record,_)) => Some(record),
                _ => None,
            };
            // Reserve the full mineral detail, including its optional variant,
            // jurisdiction and three key lines. Renewable records vary in length.
            if let Some(record)=site.filter(|_|category!=Category::Renewable) {
                let rows=if record.variant.is_some() {10.} else {9.};
                area[3]=area[3].min(notes+rows*22.+10.);
            }
            // On short screens use the strip beside the portrait, below research
            // and left of the centre marker. The resource origin adds (54,27).
            let width=(sw*0.5-148.-24.).min(area[2]);
            let height=sh-64.-((sw*0.056).clamp(52.,78.)+74.);
            if sh-181.-bounds(size)[3]<80. && width>=224. && height>=bounds(size)[3]
                && (catalogue_only || site.is_some()) {
                area[0]=148.-54.;
                area[1]=64.-27.;
                area[2]=width;
                if site.is_some() {
                    area[3]=height.min(area[3]+10.);
                }
                if category!=Category::Renewable {
                    // Use the same header and button origins before and after picking a mineral.
                    compact=true;
                    if state.kind.is_none() {area[3]-=32.;}
                    area[1]-=10.;
                    if site.is_some() {foot=10.;}
                }
            }
        }
    }
    // Resolve any saved drag position before adding the lower frame margin.
    let mut rect=hud.floating.bounds(crate::ui::floating::Kind::Resources,size,area);
    let content_height=rect[3];
    rect[3]+=foot.min((size[1] as f32-rect[1]-content_height).max(0.));
    if foot > 0. && rect[0] >= 148. && rect[0]+rect[2] <= size[0] as f32*0.5-24. {
        // Grow down only in the clear strip. Keep the expanded compass
        // buttons clear even when the user has moved the panel.
        let bottom = size[1] as f32 - (size[0] as f32*0.056).clamp(52.,78.) - 70.;
        rect[3] += (bottom - rect[1] - rect[3]).clamp(0.,4.);
    }
    (rect,content_height,compact)
}

const STRATEGIC_ROWS: usize = ResourceKind::ALL.len().div_ceil(2);

fn strategic_drawer(size: [u32; 2]) -> ([f32; 4], usize) {
    let [x, y, w, _] = bounds(size);
    let h = scroll_height(size);
    // Two rows below the filters show the hovered deposit and its reserve.
    let rows = (((h - 73. - 52.) / 29.).floor() as usize).min(STRATEGIC_ROWS);
    ([x + 12., y + 73., w - 24., rows as f32 * 29. - 4.], rows)
}

fn category_drawer(size: [u32; 2]) -> ([f32; 4], usize) {
    let [x, y, w, _] = bounds(size);
    let h = scroll_height(size);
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
            let (drawer, rows) = strategic_drawer(size);
            assert!((1..=STRATEGIC_ROWS).contains(&rows));
            assert!(drawer[1] + drawer[3] + 52. <= y + panel_height);
        }
    }

    #[test]
    fn resource_reserves_use_precious_metal_grams_and_bulk_tonnes() {
        assert_eq!(reserve_text(ResourceKind::Gold, 1, false), "0.001 克");
        assert_eq!(reserve_text(ResourceKind::Silver, 1001, true), "1.001 g");
        assert_eq!(reserve_text(ResourceKind::Coal, 0, false), "0.000 吨");
        assert_eq!(reserve_text(ResourceKind::Oil, 20_125, true), "20.125 t");
    }

    #[test]
    fn resource_cached_projection_reads_extraction_and_returns_to_opening_preview() {
        let opening = mineral_lifecycle::opening();
        let (admin, good, deposit) = opening.iter().find(|(_, good, deposit)|
            *good == "coal" && deposit.reserve_milli() > 0 && deposit.opening_capacity_milli() > 0).unwrap();
        let mut live = opening.clone();
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.focus(deposit.anchor(), 100., size);
        let state = State { strategic: Some(Some(ResourceKind::Coal)), ..State::default() };
        let read = |book: Option<&MineralBook>| {
            let snapshot = state.strategic_snapshot(&camera, size, 1900, book).unwrap();
            snapshot.hits.iter().find(|h| h.admin_id == Some(admin)).unwrap().reserve_milli
        };
        let initial = deposit.reserve_milli();
        assert_eq!(read(Some(&live)), Some(initial));
        live.extract(admin, good, 1, 1).unwrap();
        assert_eq!(read(Some(&live)), Some(initial - 1));
        assert_eq!(read(None), Some(initial));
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

fn draw_agriculture(state: &State, field: Field, camera: &Camera, size: [u32; 2], map: &mut Mesh) -> u32 {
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
        Some(CropView::Unreadable) => return map.indices.len() as u32,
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
    let end = map.indices.len() as u32;
    if let Some(Selection::Agricultural(id)) = state.selected {
        if let Some(corners) = project_cell(camera, size, id.bounds()) {
            for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                map.line(*a, *b, 2., INK);
            }
        }
    }
    end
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
    development_ink(&record.development_status)
}

fn development_ink(status: &Development) -> [u8; 4] {
    match status {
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

fn pointed_deposit<'a>(snapshot: &'a resource_overlay::Snapshot, formal: &Display<'_>, panel: [f32;4])
    -> Option<&'a resource_overlay::ResourceHit> {
    if crate::lobby::contains(panel,formal.cursor) {return None;}
    snapshot.hit_test(formal.cursor.map(|v|v as f32))
        .filter(|hit|hit.reserve_milli.is_some() || hit.live_status.is_some())
}

// Keep the corners inside the same exclusion box used for resource captions.
fn deposit_corners(map: &mut Mesh, [x,y,w,h]: [f32;4], occupied: &[[f32;4]]) {
    let p=crate::skin1900::palette();
    let arm=(w.min(h)*0.27).min(5.);
    for (left,dx) in [(x+1.5,1.),(x+w-1.5,-1.)] {
        for (top,dy) in [(y+1.5,1.),(y+h-1.5,-1.)] {
            let end_x=left+arm*dx;
            let end_y=top+arm*dy;
            if occupied.iter().any(|&[a,b,c,d]|a<left.max(end_x)+1.5 && a+c>left.min(end_x)-1.5
                && b<top.max(end_y)+1.5 && b+d>top.min(end_y)-1.5) {continue;}
            for (stroke,ink) in [(3.,p.shade),(1.5,p.gold)] {
                map.line([left,top],[end_x,top],stroke,ink);
                map.line([left,top],[left,end_y],stroke,ink);
            }
        }
    }
}

// Only the filled land cells participate in shoreline masking. Keep catalogue
// polygons, selection outlines, labels and port symbols in their original order.
pub fn draw_layer(state: &State, formal: &Display<'_>, year: i32, map: &mut Mesh, text: &mut Mesh,
                  hits: &mut Vec<Hit>, occupied: &mut Vec<[f32;4]>) -> std::ops::Range<u32> {
    let (camera, size) = (formal.camera, formal.size);
    state.projected_groups.set(None);
    let snapshot = match formal.written_world {
        Some(world) => state.strategic_snapshot_world(camera, size, year, world),
        None => state.strategic_snapshot(camera, size, year, None),
    };
    if let Some(snapshot) = snapshot {
        let start = map.indices.len() as u32;
        resource_overlay::draw(&snapshot, map);
        draw_labels(&snapshot, formal, map, text, occupied);
        if let Some(hit)=pointed_deposit(&snapshot,formal,panel_bounds(state,formal.hud,size)) {
            deposit_corners(map,hit.bounds,occupied);
        }
        return start..start + snapshot.land_indices;
    }
    if let Some(category) = state.category {
        let areas = Directory::opening().areas_in_view(category, view(camera,size), year);
        let selected = |record: &Resource| matches!(state.selected, Some(Selection::Site(site,_)) if site.resource_id==record.resource_id);
        for record in areas {
            draw_area(map,camera,size,record,state.kind==Some(record.resource_type),selected(record));
        }
    }
    let Some(kind) = state.kind else { return 0..0; };
    let start = map.indices.len() as u32;
    if let Some(field) = state.agriculture {
        return start..draw_agriculture(state, field, camera, size, map);
    }
    if let Some(grid) = LandGrid::opening(kind) {
        draw_grid(map, camera, size, grid, kind);
        let end = map.indices.len() as u32;
        if let Some(Selection::Grid(cell, _)) = state.selected {
            let Bounds { west, south, east, north } = cell.bounds();
            let corners = [[west, north], [east, north], [east, south], [west, south]];
            for (a, b) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                if let (Some(a), Some(b)) = (project(camera, *a, size), project(camera, *b, size)) {
                    map.line(a, b, 2., INK);
                }
            }
        }
        return start..end;
    }
    let span = if camera.mpp > 3_500. { 44. } else { 14. };
    let mut occupied = HashMap::<_, Vec<([f32; 2], &Resource)>>::new();
    let priority = |site: &Resource| (
        site.development_status == Development::Working,
        kind.category() == Category::Renewable && site.evidence_status == Evidence::Confirmed,
        site.kind == EntityKind::Working,
    );
    for record in Directory::opening().in_view(kind, view(camera, size), year) {
        let Some([x, y]) = project(camera, record.geometry.anchor(), size) else { continue; };
        if x < 0. || y < 56. || x > size[0] as f32 || y > size[1].saturating_sub(53) as f32 { continue; }
        let key = ((x / span) as i32, (y / span) as i32);
        occupied.entry(key).or_default().push(([x, y], record));
    }
    // One projected marker per group, including those behind floating panels.
    let marker_count = occupied.len();
    let mut selected_marker = false;
    let mut symbols: Vec<_> = occupied.into_iter().collect();
    symbols.sort_unstable_by_key(|(key, _)| *key);
    for (_, mut group) in symbols {
        group.sort_by(|a, b| priority(b.1).cmp(&priority(a.1)).then_with(|| a.1.resource_id.cmp(&b.1.resource_id)));
        let selected = group.iter().position(|(_, record)| {
            matches!(state.selected, Some(Selection::Site(site, _)) if site.resource_id == record.resource_id)
        });
        selected_marker |= selected.is_some();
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
            map.shape(&diamond([x,y], radius + 2.5), DARK);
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
    state.projected_groups.set(Some((marker_count, selected_marker)));
    0..0
}

fn draw_labels(snapshot: &resource_overlay::Snapshot, formal: &Display<'_>, map: &mut Mesh, text: &mut Mesh, occupied: &mut Vec<[f32;4]>) {
    let p=crate::skin1900::palette();
    for label in &snapshot.labels {
        let value = formal.skin.choose(&label.text_zh, &label.text_en);
        let end = value.char_indices().nth(resource_overlay::MAX_LABEL_GLYPHS)
            .map_or(value.len(), |(offset, _)| offset);
        let caption=&value[..end];
        let width=(formal.skin.width(caption,0)+1.).min(label.width)+8.;
        // Match the actual accepted cluster by its original caption origin.
        // The complete snapshot includes symbols accepted after this label.
        let Some(marker)=snapshot.markers.iter().find(|m|
            [m.position[0]+m.radius+5.,m.position[1]-10.]==label.position) else {continue;};
        let [cx,cy]=marker.position;
        let gap=marker.radius+4.;
        let options=[[cx+gap,cy-12.],[cx-gap-width,cy-12.],
            [cx-width*0.5,cy-gap-24.],[cx-width*0.5,cy+gap]];
        let Some([x,y])=options.into_iter().find(|&[x,y]| {
            let overlaps=|[a,b,w,h]:[f32;4]|a<x+width && a+w>x && b<y+24. && b+h>y;
            x>=4. && y>=4. && x+width<=formal.size[0] as f32-4. && y+24.<=formal.size[1] as f32-4.
                && !occupied.iter().copied().any(overlaps)
                && !snapshot.markers.iter().any(|m| {
                    let r=m.radius+3.;
                    overlaps([m.position[0]-r,m.position[1]-r,2.*r,2.*r])
                })
        }) else {continue;};
        occupied.push([x,y,width,24.]);
        map.rect(x,y,width,24.,crate::skin1900::alpha(p.shade,234));
        map.rect(x,y+23.,width,1.,p.edge);
        formal.skin.text(text,caption,0,[x+4.,y+3.],width-8.,p.ivory);
    }
}

fn reserve_text(kind: ResourceKind, milli: u64, english: bool) -> String {
    format_reserve(matches!(kind, ResourceKind::Gold | ResourceKind::Silver), milli, english)
}

fn mineral_status_label(status: MineralSiteStatus, english: bool) -> &'static str {
    match (status, english) {
        (MineralSiteStatus::Active, false) => "开采中",
        (MineralSiteStatus::Active, true) => "Active",
        (MineralSiteStatus::Undeveloped, false) => "待开发",
        (MineralSiteStatus::Undeveloped, true) => "Undeveloped",
        (MineralSiteStatus::Depleted, false) => "已枯竭",
        (MineralSiteStatus::Depleted, true) => "Depleted",
        (MineralSiteStatus::Halted { reason: MineralHaltReason::Contested }, false) => "交战停工",
        (MineralSiteStatus::Halted { reason: MineralHaltReason::Contested }, true) => "Contested halt",
        (MineralSiteStatus::Halted { reason: MineralHaltReason::Strike }, false) => "罢工停工",
        (MineralSiteStatus::Halted { reason: MineralHaltReason::Strike }, true) => "Strike halt",
        (MineralSiteStatus::Halted { reason: MineralHaltReason::Unfunded }, false) => "资金不足停工",
        (MineralSiteStatus::Halted { reason: MineralHaltReason::Unfunded }, true) => "Unfunded halt",
    }
}

fn mineral_depth_label(depth: u8, english: bool) -> &'static str {
    match (depth, english) {
        (0, false) => "浅层",
        (0, true) => "Shallow",
        (1, false) => "中浅层",
        (1, true) => "Mid seam",
        (_, false) => "深层",
        (_, true) => "Deep seam",
    }
}

fn format_reserve(precious: bool, milli: u64, english: bool) -> String {
    let unit = match (precious, english) {
        (true, true) => "g",
        (true, false) => "克",
        (_, true) => "t",
        (_, false) => "吨",
    };
    let mut whole = (milli / 1000).to_string();
    for index in (1..whole.len()).rev().skip(2).step_by(3) {
        whole.insert(index, ',');
    }
    format!("{whole}.{:03} {unit}", milli % 1000)
}

pub fn draw_panel(state: &State, world: &World, formal: &Display<'_>, size: [u32; 2],
    year: i32, panel: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    // Extra frame space must not split the compact status into another row.
    let (area @ [x, y, w, frame_height],h,compact) = panel_layout(state,formal.hud,size);
    hits.push(Hit{area,action:Action::Floating(crate::ui::floating::Kind::Resources)});
    let moved = |([left,top,width,height],rows):([f32;4],usize)| {
        let [ox,oy,_,_]=bounds(size);
        ([left+x-ox,top+y-oy,width,height],rows)
    };
    let theme = crate::skin1900::palette();
    crate::skin1900::panel(panel, [x, y, w, frame_height]);
    let skin = formal.skin;
    let title = |labels: [&str; 2]| skin.choose(labels[0], labels[1]).to_owned();
    let label = |text: &mut Mesh, value: &str, dy: f32, ink| skin.text(text, value, 0, [x + 12., y + dy], w - 24., ink);
    let command = |area, name: &str, action, active, panel: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>|
        formal.row(panel, text, hits, area, name, Some(Action::Resources(action)), active);
    let back = |panel: &mut Mesh, hits: &mut Vec<Hit>, top, action| {
        crate::formal_ui::back_button(panel, hits, [x + 12., top, 38., 25.], Action::Resources(action));
    };
    let heading = if state.strategic.is_some() {
        skin.choose("资源分布 · 战略资源", "Resources · Strategic")
    } else {
        skin.choose("资源分布 · 详细目录", "Resources · Catalogue")
    };
    if let Some(category)=state.category.filter(|_|compact) {
        back(panel,hits,y+7.,Command::Categories);
        let crumb=format!("{} · {}",skin.choose("资源目录","Resources"),title(category.name()));
        let span=w-98.;
        let scale=(span/(skin.width(&crumb,0)+1.)).min(1.);
        skin.text_scaled(text,&crumb,0,[x+54.,y+10.+9.*(1.-scale),span],theme.gold,scale,false);
    } else if w < bounds(size)[2] {
        let scale=((w-62.)/(skin.width(heading,0)+1.)).min(1.);
        skin.text_scaled(text,heading,0,[x+12.,y+8.,w-62.],theme.gold,scale,false);
    } else {
        skin.text(text, heading, 0, [x + 12., y + 8.], w - 62., theme.gold);
    }
    crate::formal_ui::close_button(panel, hits, [x + w - 12., y + 7.], Action::Resources(Command::Toggle));
    crate::skin1900::rule(panel, x + 12., y + 36., w - 24.);
    if let Some(filter) = state.strategic {
        let half = (w - 29.) * 0.5;
        command([x + 12., y + 41., half, 25.], skin.choose("战略资源总览", "Overview"),
            Command::Strategic(None), filter.is_none(), panel, text, hits);
        command([x + 17. + half, y + 41., half, 25.], skin.choose("详细资源目录", "Catalogue"),
            Command::Categories, false, panel, text, hits);
        let (drawer, rows) = moved(strategic_drawer(size));
        let offset = state.strategic_offset.min(STRATEGIC_ROWS - rows);
        let scrollbar = crate::formal_ui::drawer_scrollbar(drawer, rows, STRATEGIC_ROWS, offset);
        let column = half - if scrollbar.is_some() { 10. } else { 0. };
        for (i, kind) in ResourceKind::ALL.into_iter().skip(offset * 2).take(rows * 2).enumerate() {
            let left = drawer[0] + (column + 5.) * (i % 2) as f32;
            let top = drawer[1] + (i / 2) as f32 * 29.;
            command([left, top, column, 25.], "",
                Command::Strategic(Some(kind)), filter == Some(kind), panel, text, hits);
            let name = title(kind.name());
            let span = column - 34.;
            let scale = (span / (skin.width(&name, 0) + 1.)).min(1.);
            let ink = if filter == Some(kind) {theme.gold} else {theme.ivory};
            skin.text_scaled(text, &name, 0, [left + 9., top + 2. + 9.*(1.-scale), span], ink, scale, false);
            panel.rect(left + column - 21., top + 5., 14., 15., theme.shade);
            panel.rect(left + column - 20., top + 6., 12., 13., kind.color());
        }
        if let Some((track, thumb)) = scrollbar {
            panel.rect(track[0], track[1], track[2], track[3], theme.shade);
            panel.rect(thumb[0] + 3., thumb[1], thumb[2] - 6., thumb[3], theme.gold);
        }
        let footer = drawer[1] + drawer[3] - y + 8.;
        panel.rect(x + 12., y + footer - 4., w - 24., 1., theme.line);
        let cached = state.overlay.borrow();
        let hovered = cached.as_ref().and_then(|c|pointed_deposit(&c.snapshot,formal,area));
        let room = h - footer;
        let extras = usize::from(room >= 66.) + usize::from(room >= 88.);
        let separate = hovered.is_some() && room >= 19. * (3 + extras) as f32 + 5.;
        let info_rows = if separate { 3 } else { 2 };
        let inset = if extras==2 {12.} else {5.};
        let pitch = ((room - inset) / (info_rows + extras) as f32).min(22.);
        let line = |text: &mut Mesh, index: usize, value: &str, ink| {
            let scale = ((w - 24.) / (skin.width(value, 0) + 1.)).min(1.);
            skin.text_scaled(text, value, 0, [x + 12., y + footer + index as f32 * pitch, w - 24.], ink, scale, false);
        };
        if let Some(hit) = hovered {
            let scope = if hit.cluster_count > 1 {
                if skin.english() {
                    format!("Rep. of {} records", hit.cluster_count)
                } else if separate {
                    format!("{} 条记录 · 代表矿藏", hit.cluster_count)
                } else {
                    format!("{}条记录·代表", hit.cluster_count)
                }
            } else {
                skin.choose("单条记录", "Single record").to_owned()
            };
            let status = hit.live_status.map(|s| mineral_status_label(s, skin.english()))
                .unwrap_or(skin.choose("开采状态未知", "Status unknown"));
            let depth = hit.working_depth.map(|d| mineral_depth_label(d, skin.english()))
                .unwrap_or(skin.choose("层位未知", "Seam unknown"));
            let name = format!("{} · {}", title(hit.kind.name()), hit.place_name);
            let amount = hit.reserve_milli.map_or_else(
                || skin.choose("暂无储量资料", "No reserve data").to_owned(),
                |reserve| format!("{}  {}", skin.choose("本条剩余已探明储量", "Record's proven reserves left"),
                    reserve_text(hit.kind, reserve, skin.english())));
            if separate {
                line(text, 0, &name, theme.ivory);
                line(text, 1, &format!("{scope} · {status} · {depth}"), theme.ivory);
                line(text, 2, &amount, theme.gold);
            } else {
                line(text, 0, &format!("{name} · {scope} · {status}"), theme.ivory);
                line(text, 1, &format!("{amount} · {depth}"), theme.gold);
            }
        } else {
            line(text, 0, skin.choose("色块为土地覆盖，空心为开局未开发", "Land cover · Hollow if idle in 1900"), theme.ivory);
            line(text, 1, skin.choose("悬停矿藏查看剩余已探明储量", "Hover a deposit for proven reserves"), theme.ivory);
        }
        if let Some(cached) = cached.as_ref().filter(|_| extras >= 1) {
            let stats = &cached.snapshot.stats;
            line(text, info_rows, &format!("{} {} / {} · {} {}", skin.choose("标记", "Markers"),
                stats.drawn_markers, stats.marker_budget, skin.choose("标签", "Labels"),
                cached.snapshot.labels.len()), theme.muted);
        }
        if extras == 2 {
            line(text, info_rows + 1, skin.choose("渔港显示邻近海岸资源", "Ports show nearby coastal potential"), theme.muted);
        }
        return;
    }
    let Some(category) = state.category else {
        let (drawer, visible) = moved(category_drawer(size));
        let offset = state.category_offset.min(Category::ALL.len()-visible);
        let [left,top,span,_] = drawer;
        let scrollbar = crate::formal_ui::drawer_scrollbar(drawer,visible,Category::ALL.len(),offset);
        for (i, category) in Category::ALL.into_iter().skip(offset).take(visible).enumerate() {
            command([left, top+i as f32*29., span-if scrollbar.is_some() {20.} else {0.}, 25.],
                &title(category.name()), Command::Category(category), false, panel, text, hits);
        }
        if let Some((track,thumb)) = scrollbar {
            panel.rect(track[0],track[1],track[2],track[3],theme.shade);
            panel.rect(thumb[0]+3.,thumb[1],thumb[2]-6.,thumb[3],theme.gold);
        }
        back(panel, hits, y + h - 31., Command::Strategic(None));
        skin.text(text, skin.choose("返回战略资源总览", "Back to overview"), 0, [x + 58., y + h - 29.], w - 70., theme.muted);
        return;
    };
    if let Some(field) = state.agriculture {
        let column = (w - 29.) * 0.5;
        if let Some(crop_view) = &state.crop {
            back(panel, hits, y + 41., Command::Agriculture(field));
            skin.text(text, skin.choose("作物适宜性", "Crop suitability"), 0, [x + 58., y + 43.], w - 70., theme.ivory);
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
                    label(text, skin.choose("1961–1990 气候 · 低投入", "1961–1990 climate · Low inputs"), 135., theme.muted);
                    let strip = (w - 24.) / 8.;
                    for (i, color) in SUITABILITY_COLORS.into_iter().enumerate() {
                        panel.rect(x + 12. + i as f32 * strip, y + 160., strip, 8., color);
                    }
                    label(text, skin.choose("1 最高 · 8 不适宜", "1 Highest · 8 Unsuitable"), 174., theme.muted);
                    label(text, skin.choose("透明 · 无资料或水域", "Clear · Water or no data"), 195., theme.muted);
                    if let Some(Selection::Agricultural(cell)) = state.selected {
                        let class = match band.class_at(cell) {
                            Some(9) => skin.choose("水域", "Water").to_owned(),
                            Some(class) => format!("{} {class} / 8", skin.choose("适宜性等级", "Suitability class")),
                            None => skin.choose("无资料", "No data").to_owned(),
                        };
                        label(text, &class, 217., theme.ivory);
                        if h >= 266. {
                            label(text, &cell.to_string(), 239., theme.muted);
                        }
                    }
                }
                CropView::Unreadable => {
                    command([x + 12., y + 73., column, 25.], skin.choose("选择作物", "Choose crop"),
                        Command::Crops(0), false, panel, text, hits);
                    label(text, skin.choose("无法读取作物数据", "Crop data could not be read"), 110., theme.muted);
                }
            }
            return;
        }
        back(panel, hits, y + 41., Command::Category(category));
        skin.text(text, skin.choose("农业资源", "Agriculture"), 0, [x + 58., y + 43.], w - 70., theme.ivory);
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
        label(text, skin.choose("HYDE 1900 历史重建 · 5 角分", "HYDE 1900 reconstruction · 5′"), 163. + offset, theme.muted);
        label(text, skin.choose("深灰 · 零   透明 · 无资料", "Gray · zero   Clear · no data"), 185. + offset, theme.muted);
        if let Some(Selection::Agricultural(id)) = state.selected {
            let amount = |value: Option<f32>| value.map_or_else(
                || skin.choose("无资料", "No data").to_owned(),
                |area| format!("{area:.2} ha"),
            );
            label(text, &format!("{}  {}", title(field.name()), amount(id.hectares(field))), 208. + offset, theme.ivory);
            if h >= 251. + offset {
                label(text, &format!("{}  {}", skin.choose("陆地", "Land"), amount(id.hectares(Field::Land))), 230. + offset, theme.muted);
            }
            if h >= 298. + offset {
                label(text, &format!("{}  {:.2} ha", skin.choose("网格总面积", "Cell area"), id.area_ha()), 252. + offset, theme.muted);
                label(text, &id.to_string(), 274. + offset, theme.muted);
            }
        }
        return;
    }
    let first_row=if compact {41.} else {
        back(panel, hits, y + 41., Command::Categories);
        skin.text(text, &title(category.name()), 0, [x + 58., y + 43.], w - 70., theme.ivory);
        73.
    };
    let column = (w - 29.) * 0.5;
    let mut count: usize = 0;
    for (i, kind) in ResourceType::ALL.iter().copied().filter(|kind| kind.category() == category).enumerate() {
        let left = x + 12. + (column + 5.) * (i % 2) as f32;
        let top = y + first_row + (i / 2) as f32 * 29.;
        command([left, top, column, 25.], "",
            Command::Kind(kind), state.kind == Some(kind), panel, text, hits);
        let name = title(kind.name());
        let span = column - 18.;
        let scale = (span / (skin.width(&name, 0) + 1.)).min(1.);
        skin.text_scaled(text, &name, 0, [left + 9., top + 2. + 9.*(1.-scale), span],
            theme.ivory, scale, false);
        count += 1;
    }
    let Some(kind) = state.kind else { return; };
    let mut dy = first_row + 6. + count.div_ceil(2) as f32 * 29.;
    let grid = LandGrid::opening(kind);
    let mut lines = Vec::new();
    let mut legend = Vec::new();
    let mut hint = false;
    let mut mineral_key = false;
    let mut reserve_row = None;
    let mut quantities = None;
    if grid.is_some() {
        lines.push(skin.choose("LUH2 1900 历史重建 · 0.25°", "LUH2 1900 reconstruction · 0.25°").into());
        lines.push(skin.choose("深灰：0% · 透明：无资料", "Gray: 0% · Clear: no data").into());
    } else if Directory::opening().in_view(kind, Bounds::WORLD, year).next().is_some() {
        let projection = state.projected_groups.get().map(|(count, _)| {
            if count == 0 {
                skin.choose("开局目录 · 当前视野无目录标记", "Opening catalogue · No markers in view").to_owned()
            } else if !matches!(state.selected, Some(Selection::Site(..))) {
                hint = true;
                if skin.english() {
                    format!("Opening · {count} projected · Click a marker")
                } else {
                    format!("开局目录 · 屏内投影标记 {count} · 点标记看详情")
                }
            } else {
                format!("{} {count}", skin.choose("开局目录 · 屏内投影标记共", "Opening · Projected markers in view"))
            }
        });
        if kind.category() == Category::Renewable {
            lines.push(projection.unwrap_or_else(|| skin.choose("开局目录", "Opening catalogue").into()));
            lines.push(skin.choose("金色：已开发 · 蓝色：待核实", "Gold: developed · Blue: unverified").into());
            lines.push(skin.choose("空心：区域或汇集点 · 空白：未核实", "Hollow: area or group · Blank: unverified").into());
        } else {
            mineral_key = true;
            lines.push(projection.unwrap_or_else(|| skin.choose("开局目录", "Opening catalogue").into()));
            lines.push(skin.choose("空心标记表示矿区、矿床或汇集点", "Hollow: area, deposit or group").into());
            if skin.english() {
                // The second colour is drawn alongside this label below.
                lines.push("Gold: active".into());
                lines.push("Blue: occurrence or status unknown".into());
            } else {
                lines.push("金开采 · 棕已知 · 蓝地质点或状态未知".into());
            }
        }
    } else {
        lines.push(skin.choose("此时期暂无已纳入的记录", "No mapped records for this period").into());
    }
    let mut owner = None;
    let mut site_marker = None;
    let mut variant_row = None;
    match &state.selected {
        Some(Selection::Site(site, polity)) if site.valid_from <= year && year < site.valid_to => {
            owner = *polity;
            legend = std::mem::take(&mut lines);
            let name = skin.choose(site.name_zh.as_deref().unwrap_or(&site.name), &site.name);
            lines.push(name.to_owned());
            // This flag belongs to the selected record, not the projected group count.
            site_marker = state.projected_groups.get().map(|(_, marked)| {
                if compact {
                    return if marked { skin.choose("所选点本屏已标记", "Marked in view") }
                        else { skin.choose("所选点本屏未标记", "Unmarked in view") };
                }
                if marked { skin.choose("所选点已标记", "Selection marked") }
                else { skin.choose("所选点本屏未标记", "Selection unmarked in view") }
            });
            let status = match site.development_status {
                Development::Working if kind.category() == Category::Renewable => ["已开发", "Developed"],
                Development::Working => ["开采中", "Active"],
                Development::Former => ["已停采", "Former working"],
                Development::Discovered => ["已发现", "Discovered"],
                Development::Geological => ["地质记录", "Geological occurrence"],
                Development::Unknown => ["开采状态未知", "Working status unknown"],
            };
            if kind.category() == Category::Renewable {
                let evidence = match site.evidence_status {
                    Evidence::Confirmed => ["有史料", "Documented"],
                    Evidence::Estimated => ["间接推断", "Inferred"],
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
            } else {
                let opening = format!("{} · {}", skin.choose("开局状态", "Opening"), title(status));
                if let Some(world) = formal.written_world {
                    let scope = world.resource_viewer_for_player();
                    if let Some(live) = world.mineral_site_live_states(&scope).into_iter()
                        .find(|s| s.resource_id == site.resource_id)
                    {
                        let precious = matches!(live.commodity_id.as_str(), "gold" | "silver");
                        let status_text = mineral_status_label(live.status, skin.english());
                        if live.discovered || live.reserve_milli > 0 {
                            let depth_text = mineral_depth_label(live.working_depth, skin.english());
                            lines.push(format!("{} · {status_text} · {depth_text}", skin.choose("当前", "Now")));
                            let amount = format_reserve(precious, live.reserve_milli, skin.english());
                            reserve_row = Some(lines.len());
                            lines.push(skin.choose("剩余已探明储量",
                                if compact {"Proven res. left"} else {"Proven reserves left"}).into());
                            let seam = format_reserve(precious, live.seam_allowance_milli, skin.english());
                            lines.push(skin.choose("本层当日可采上限",
                                if compact {"Seam cap today"} else {"Daily seam cap"}).into());
                            quantities = Some([amount, seam]);
                        } else {
                            lines.push(format!("{} · {status_text} · {}", skin.choose("当前", "Now"),
                                skin.choose("待勘探", "Unsurveyed")));
                            lines.push(skin.choose("储量及可采上限未知", "Reserves and cap unknown").into());
                        }
                    } else {
                        lines.push(skin.choose("暂无可见的勘探资料", "No visible survey data").into());
                        lines.push(skin.choose("储量及可采上限未知", "Reserves and cap unknown").into());
                    }
                    lines.push(opening);
                } else {
                    lines.push(opening);
                    let book = mineral_lifecycle::opening();
                    if let Some((_, good, mine)) = book.iter().find(|(_, _, m)| m.id() == site.resource_id) {
                        let state = if !mine.discovered() {
                            skin.choose("待勘探", "Unsurveyed")
                        } else if mine.reserve_milli() == 0 && mine.unproven_milli() == 0 {
                            skin.choose("已枯竭", "Depleted")
                        } else if mine.reserve_milli() == 0 {
                            skin.choose("待深勘", "Deep survey needed")
                        } else { skin.choose("剩余已探明储量", "Proven reserves left") };
                        if mine.discovered() || mine.reserve_milli() > 0 {
                            let amount = format_reserve(matches!(good, "gold" | "silver"), mine.reserve_milli(), skin.english());
                            reserve_row = Some(lines.len());
                            lines.push(format!("{state} · {amount}"));
                        } else {
                            lines.push(state.into());
                        }
                        lines.push(skin.choose("当日可采上限未知", "Daily seam cap unknown").into());
                    } else {
                        lines.push(skin.choose("储量及可采上限未知", "Reserves and cap unknown").into());
                    }
                }
                if let Some(variant) = &site.variant {
                    let label=if compact && kind==ResourceType::Coal && variant=="无烟煤 / Anthracite" {
                        skin.choose("无烟煤","Anthracite")
                    } else {variant.as_str()};
                    variant_row=Some(lines.len());
                    lines.push(label.to_owned());
                }
            }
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
        Some(Selection::Unknown) => {
            let message=if grid.is_some() || kind.category()==Category::Renewable {
                skin.choose("此处无地点", "No site here")
            } else if mineral_key {
                skin.choose("未点中目录标记", "No marker selected")
            } else {
                skin.choose("该品种暂无可选标记", "No markers for this resource")
            };
            lines.push(message.into());
        }
        _ => {}
    }
    if !legend.is_empty() && !lines.is_empty() {
        // A short variant can share the marker note instead of a long jurisdiction.
        let jurisdiction = owner.and_then(|index| world.polities.get(index))
            .map(|polity| skin.country_name(polity).to_owned())
            .unwrap_or_else(|| skin.choose("地图归属未知", "Unknown jurisdiction").to_owned());
        lines.insert(1, jurisdiction);
        variant_row = variant_row.map(|row| row + 1);
        reserve_row = reserve_row.map(|row| row + 1);
    } else if let Some(polity) = owner.and_then(|index| world.polities.get(index)) {
        lines.push(skin.country_name(polity).into());
    } else if matches!(state.selected, Some(Selection::Site(..))) {
        lines.push(skin.choose("地图归属未知", "Unknown jurisdiction").into());
    }
    let details = if legend.is_empty() { 0 } else { lines.len() };
    let marker_row=variant_row.filter(|&i| compact && site_marker.is_some() && details>i
        && skin.width(&lines[i],0)<skin.width(&lines[1],0)).unwrap_or(1);
    let mineral = details > 0 && category != Category::Renewable;
    let (detail_stride, key_stride, gap) = if mineral {
        // Fit both status rows and the complete key inside the existing frame.
        let gap = 6.;
        // Shift the text block away from the lower corners without shrinking values.
        dy -= 3.;
        let space = (frame_height - dy - 10. - gap).max(0.);
        let even = space / (details + legend.len()) as f32;
        let key = (even - 1.5).clamp(15., 22.).min(even);
        let body = ((space - key * legend.len() as f32) / details as f32).min(22.);
        (body, key, gap)
    } else if details > 0 {
        let stride = ((h-dy-7.)/(details+legend.len()) as f32).clamp(16.,22.);
        (stride, stride, 0.)
    } else if mineral_key || matches!(state.selected, Some(Selection::Unknown)) {
        // Leave room for the pick result below the complete key.
        let stride = ((frame_height - dy - 10.) / lines.len() as f32).clamp(0., 22.);
        (stride, stride, 0.)
    } else { (22., 22., 0.) };
    let value_column = quantities.as_ref().map(|values| {
        let width = values.iter().map(|v| skin.width(v, 0) + 2.).fold(0_f32, f32::max);
        let scale = (detail_stride / 20.).min(1.).min((w - 30.) * 0.57 / width);
        (width * scale, scale)
    });
    for (index, line) in lines.into_iter().chain(legend).enumerate() {
        let stride = if index < details { detail_stride } else { key_stride };
        if index == details { dy += gap; }
        if dy + stride.min(20.) > frame_height { break; }
        let name = index == 0 && details > 0;
        if name {
            panel.rect(x + 12., y + dy + 2., 3., (stride-4.).min(16.), theme.gold);
        } else if details > 0 && index == details {
            panel.rect(x + 12., y + dy - 2. - gap * 0.5, w - 24., 1., theme.line);
        }
        let ink = if name || reserve_row == Some(index) || (hint && index == 0) {
            theme.gold
        } else if index < details {
            theme.ivory
        } else {
            theme.muted
        };
        let inset = if name { 8. } else { 0. };
        let span = w - 24. - inset;
        if mineral_key && skin.english() && index==details+2 {
            let active=line.as_str();
            let known="Brown: known";
            let first=skin.width(active,0)+2.;
            let second=skin.width(known,0)+2.;
            let scale=((span-10.)/(first+second)).min(stride/21.).min(1.);
            skin.text_scaled(text,active,0,[x+12.,y+dy,first*scale],
                development_ink(&Development::Working),scale,false);
            skin.text_scaled(text,known,0,[x+22.+first*scale,y+dy,second*scale],
                development_ink(&Development::Discovered),scale,false);
            dy+=stride;
            continue;
        }
        let ink=if mineral_key && skin.english() && index==details+3 {
            development_ink(&Development::Geological)
        } else {ink};
        if let (Some(first), Some(values), Some((width, scale))) = (reserve_row, &quantities, value_column) {
            if (first..first + values.len()).contains(&index) {
                let left = span - width - 6.;
                let label_scale = (left / (skin.width(&line, 0) + 1.)).min(stride / 21.).min(1.);
                skin.text_scaled(text, &line, 0, [x + 12., y + dy + 9. * (scale - label_scale), left],
                    theme.ivory, label_scale, false);
                skin.text_scaled(text, &values[index - first], 0, [x + w - 12., y + dy, width],
                    ink, scale, true);
                dy += stride;
                continue;
            }
        }
        if let Some(marker) = site_marker.filter(|_| index == marker_row && details > 1) {
            let gap = 6.;
            let limit = (stride / 21.).min(1.);
            let marker_width = skin.width(marker, 0) + 2.;
            let owner_width = skin.width(&line, 0) + 2.;
            let available = span - gap;
            let marker_span = marker_width * (available / (marker_width + owner_width)).min(limit);
            let owner_span = available - marker_span;
            let owner_scale = (owner_span / owner_width).min(limit);
            let marker_scale = (marker_span / marker_width).min(limit);
            skin.text_scaled(text, &line, 0, [x + 12., y + dy + 9. * (limit - owner_scale), owner_span],
                theme.ivory, owner_scale, false);
            skin.text_scaled(text, marker, 0, [x + w - 12., y + dy + 9. * (limit - marker_scale), marker_span],
                theme.gold, marker_scale, true);
            dy += stride;
            continue;
        }
        let scale = (span / (skin.width(&line, 0) + 1.)).min(stride/21.).min(1.);
        skin.text_scaled(text, &line, 0, [x + 12. + inset, y + dy, span], ink, scale, false);
        dy += stride;
    }
}
