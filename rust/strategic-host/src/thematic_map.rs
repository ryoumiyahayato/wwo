//! Render-only thematic views. Daily values come exclusively from the native world cache.
use crate::{
    camera::{Camera, Level},
    formal_ui::{Display, Menu, Page},
    overlay::Mesh,
    state::{Request, ADMIN_PALETTE_ROW_BYTES, LEGACY_PALETTE_BYTES},
    ui::{Action, Hit, Mode},
};
use wwo_map_lab::{
    administrative::AdminId,
    formal_bootstrap::InitialWorld,
    thematic_overlays::{ThematicLayer, ThematicOverlayCache},
};

// The first word's high byte is the #384 national display slot. Only the unused
// occupation bits are available; occupation itself remains in bits 16..17.
const THEMATIC: u32 = 1 << 18;
const CRISIS: u32 = 1 << 19;
const HEAT: u32 = 1 << 20;
const RESERVED: u32 = THEMATIC | CRISIS | HEAT;

pub(crate) fn panel_left(width: f32) -> f32 {
    width - (width - 34.).clamp(180., 326.) - 17.
}

#[derive(Clone, Copy)]
pub enum Command {
    Select(ThematicLayer),
    Overview,
    Heat,
    Accents,
}

struct MarkerLabel {
    name: String,
    point: [f32; 2],
    radius: f32,
    capacity: u16,
}

pub struct State {
    pub cache: ThematicOverlayCache,
    political: bool,
    economic: bool,
    heat: bool,
    accents: bool,
    projection: Option<(Camera, [u32; 2], ThematicLayer)>,
    mesh: Mesh,
    labels: Vec<MarkerLabel>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cache: ThematicOverlayCache::default(),
            political: false,
            economic: false,
            heat: true,
            accents: true,
            projection: None,
            mesh: Mesh::default(),
            labels: Vec::new(),
        }
    }
}

impl State {
    pub fn layer(&self, mode: Mode) -> Option<ThematicLayer> {
        match mode {
            Mode::Political if self.political => Some(ThematicLayer::Unrest),
            Mode::Economic if self.economic => Some(ThematicLayer::MarketCapacity),
            _ => None,
        }
    }

    pub fn command(&mut self, mode: Mode, command: Command) {
        match command {
            Command::Select(ThematicLayer::Unrest) if mode == Mode::Political => self.political = true,
            Command::Select(ThematicLayer::MarketCapacity) if mode == Mode::Economic => self.economic = true,
            Command::Overview => match mode {
                Mode::Political => self.political = false,
                Mode::Economic => self.economic = false,
                _ => {}
            },
            Command::Heat if self.layer(mode).is_some() => self.heat = !self.heat,
            Command::Accents if self.layer(mode).is_some() => self.accents = !self.accents,
            _ => {}
        }
        self.projection = None;
    }

    pub fn invalidate(&mut self) {
        self.cache.invalidate();
        self.projection = None;
    }

    pub fn update(&mut self, world: &InitialWorld) -> bool {
        let changed = self.cache.update(world);
        if changed { self.projection = None; }
        changed
    }

    /// Called only when uploading a new palette, never from per-pixel or hover code.
    pub fn apply_palette(&self, mode: Mode, bytes: &mut [u8]) {
        let Some(layer) = self.layer(mode) else { return; };
        let Some(snapshot) = self.cache.snapshot() else { return; };
        for district in &snapshot.districts {
            let start = LEGACY_PALETTE_BYTES + district.admin_id.index() * ADMIN_PALETTE_ROW_BYTES;
            let Some(row) = bytes.get_mut(start..start + ADMIN_PALETTE_ROW_BYTES) else { continue; };
            let color = match layer {
                ThematicLayer::Unrest => district.unrest_rgba,
                ThematicLayer::MarketCapacity => district.market_rgba,
            };
            let crisis = layer == ThematicLayer::Unrest && self.accents && !district.active_crises.is_empty();
            paint_row(row, color, self.heat, crisis);
        }
    }

    /// The camera cache avoids projecting every district at 60 fps as well.
    pub fn prepare(&mut self, camera: &Camera, size: [u32; 2], mode: Mode) {
        let Some(layer) = self.layer(mode) else {
            self.projection = None;
            self.mesh = Mesh::default();
            self.labels.clear();
            return;
        };
        if self.projection.as_ref().is_some_and(|(old, old_size, old_layer)|
            old == camera && *old_size == size && *old_layer == layer)
        { return; }
        self.projection = Some((camera.clone(), size, layer));
        self.mesh = Mesh::default();
        self.labels.clear();
        if !self.accents { return; }
        let Some(snapshot) = self.cache.snapshot() else { return; };
        let screen = |coordinates| camera.project(coordinates, size).map(|p| p.map(|x| x as f32))
            .filter(|p| p.iter().all(|x| x.is_finite()))
            .filter(|p| p[0] >= -20. && p[0] <= size[0] as f32 + 20.
                && p[1] >= 55. && p[1] <= size[1] as f32 - 48.);
        match layer {
            ThematicLayer::Unrest => {
                for district in snapshot.districts.iter().filter(|district| !district.active_crises.is_empty()) {
                    if let Some(point) = district.coordinates.and_then(screen) {
                        warning(&mut self.mesh, point, 7.);
                    }
                }
            }
            ThematicLayer::MarketCapacity => {
                let projected: Vec<_> = snapshot.hubs.iter().map(|hub| screen(hub.coordinates)).collect();
                let limit = if camera.level == Level::World { 384 } else { 1536 };
                // Fair sampling across visible hubs keeps later administrative IDs
                // represented. This work runs only when the projection cache changes.
                let mut groups: Vec<Vec<([f32; 2], [f32; 2], f32, [u8; 4])>> =
                    (0..projected.len()).map(|_| Vec::new()).collect();
                for link in &snapshot.supply_links {
                    let Some(from) = projected.get(link.hub_index).copied().flatten() else { continue; };
                    let Some(to) = screen(link.to) else { continue; };
                    let length = (from[0] - to[0]).hypot(from[1] - to[1]);
                    if length < 3. || length > size[0] as f32 * 0.75 { continue; }
                    let alpha = if link.coverage_bps >= 6000 { 72 } else { 48 };
                    groups[link.hub_index].push((from, to,
                        0.65 + f32::from(link.capacity_bps) / 20000., [137, 188, 174, alpha]));
                }
                let mut drawn = 0;
                let mut round = 0;
                'rounds: loop {
                    let mut any = false;
                    for group in &groups {
                        let Some(&(from, to, width, color)) = group.get(round) else { continue; };
                        self.mesh.line(from, to, width, color);
                        any = true;
                        drawn += 1;
                        if drawn >= limit { break 'rounds; }
                    }
                    if !any { break; }
                    round += 1;
                }
                for (hub, point) in snapshot.hubs.iter().zip(projected) {
                    let Some(point) = point else { continue; };
                    let radius = 5. + (f32::from(hub.capacity_bps) / 10000.).sqrt() * 12.;
                    let color = if hub.capacity_bps >= 6500 { [218, 184, 95, 220] } else { [96, 185, 153, 205] };
                    ring(&mut self.mesh, point, radius + 1.5, 2.6, [19, 36, 44, 145]);
                    ring(&mut self.mesh, point, radius, 1.5, color);
                    if hub.shortage_bps >= 4000 {
                        warning(&mut self.mesh, [point[0] + radius * 0.72, point[1] - radius * 0.72], 5.);
                    }
                    self.labels.push(MarkerLabel { name: hub.name_zh.clone(), point, radius, capacity: hub.capacity_bps });
                }
                self.labels.sort_by(|a, b| b.capacity.cmp(&a.capacity).then(a.name.cmp(&b.name)));
            }
        }
    }

    pub fn draw_layer(&self, formal: &Display<'_>, occupied: &mut Vec<[f32; 4]>, map: &mut Mesh, text: &mut Mesh) {
        if self.layer(formal.mode).is_none() { return; }
        let offset = map.vertices.len() as u32;
        map.vertices.extend(self.mesh.vertices.iter().copied());
        map.indices.extend(self.mesh.indices.iter().map(|i| i + offset));
        let mut count = 0;
        for label in &self.labels {
            let width = formal.skin.width(&label.name, 0);
            let [x, y] = [label.point[0] + label.radius + 4., label.point[1] - 8.];
            let area = [x - 2., y - 2., width + 4., 20.];
            if x + width > formal.size[0] as f32 - 8. || occupied.iter().any(|&old| intersects(area, old)) { continue; }
            occupied.push(area);
            for [dx, dy] in [[-1., 0.], [1., 0.], [0., -1.], [0., 1.]] {
                formal.skin.text(text, &label.name, 0, [x + dx, y + dy], width + 1., [18, 32, 40, 235]);
            }
            formal.skin.text(text, &label.name, 0, [x, y], width + 1., [237, 224, 186, 245]);
            count += 1;
            if count >= 32 { break; }
        }
    }

    pub fn bounds(&self, size: [u32; 2], mode: Mode) -> [f32; 4] {
        let left = panel_left(size[0] as f32);
        [left, 82., size[0] as f32 - left - 17., if self.layer(mode).is_some() { 268. } else { 39. }]
    }

    pub(crate) fn crisis_controls(&self) -> Vec<(&'static str, Command)> {
        if !self.political {
            return vec![("显示动荡地图", Command::Select(ThematicLayer::Unrest))];
        }
        vec![
            ("返回政区总览", Command::Overview),
            (if self.heat { "隐藏热力底色" } else { "显示热力底色" }, Command::Heat),
            (if self.accents { "隐藏地图危机标记" } else { "显示地图危机标记" }, Command::Accents),
        ]
    }

    pub fn interaction_bounds(&self, size: [u32; 2], mode: Mode) -> Option<[f32; 4]> {
        if mode != Mode::Economic { return None; }
        let mut bounds = self.bounds(size, mode);
        if self.layer(mode).is_some() { bounds[3] = (size[1] as f32 - bounds[1] - 65.).max(bounds[3]); }
        Some(bounds)
    }

    pub fn draw_panel(&self, formal: &Display<'_>, hover: Option<AdminId>, panels: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
        let mode = formal.mode;
        if mode != Mode::Economic { return; }
        let [x, y, width, height] = self.bounds(formal.size, mode);
        let layer = self.layer(mode);
        panels.rect(x, y, width, height, [15, 25, 34, 240]);
        panels.rect(x, y, width, 1., [183, 151, 95, 255]);
        let half = (width - 24.) / 2.;
        formal.row(panels, text, hits, [x + 8., y + 6., half, 27.], "商品物价",
            Some(Action::Thematic(Command::Overview)), layer.is_none());
        formal.row(panels, text, hits, [x + 16. + half, y + 6., half, 27.], "市场能力",
            Some(Action::Thematic(Command::Select(ThematicLayer::MarketCapacity))), layer.is_some());
        let Some(layer) = layer else { return; };
        formal.row(panels, text, hits, [x + 8., y + 42., half, 25.], "热力底色",
            Some(Action::Thematic(Command::Heat)), self.heat);
        formal.row(panels, text, hits, [x + 16. + half, y + 42., half, 25.],
            if layer == ThematicLayer::Unrest { "危机警示" } else { "枢纽与辐射" },
            Some(Action::Thematic(Command::Accents)), self.accents);
        let Some(snapshot) = self.cache.snapshot() else {
            formal.skin.text(text, "正式世界未连接，暂无专题读数", 0, [x + 12., y + 80.], width - 24., [220, 211, 189, 255]);
            return;
        };
        formal.skin.text(text, &format!("{} · 每日更新", snapshot.date_zh), 0, [x + 12., y + 77.], width - 24., [220, 211, 189, 255]);
        for (i, entry) in snapshot.legend(layer).iter().enumerate() {
            let top = y + 103. + i as f32 * 21.;
            let mut color = rgba8(entry.rgba);
            color[3] = 255;
            panels.rect(x + 12., top + 4., 14., 11., color);
            formal.skin.text(text, &format!("{}  {}—{}", entry.label_zh, entry.min_bps, entry.max_bps),
                0, [x + 35., top], width - 47., [231, 222, 202, 255]);
        }
        let unknown = snapshot.no_data_legend();
        let mut color = rgba8(unknown.rgba);
        color[3] = 255;
        panels.rect(x + 12., y + 212., 14., 11., color);
        formal.skin.text(text, unknown.label_zh, 0, [x + 35., y + 208.], width - 47., [198, 196, 181, 255]);
        let note = if layer == ThematicLayer::Unrest { "指数为万分比；斜线与红框标示活跃危机" }
            else if snapshot.day == 0 { "圆环大小为能级；红菱形表示储粮不足风险" }
            else { "圆环大小为能级；红菱形表示严重缺货" };
        for (i, line) in note.split('；').enumerate() {
            formal.skin.text(text, line, 0, [x + 12., y + 233. + i as f32 * 18.], width - 24., [193, 192, 174, 255]);
        }
        let Some(id) = hover else { return; };
        let Some(district) = snapshot.district(id) else { return; };
        let fields = if layer == ThematicLayer::Unrest { &district.unrest_components } else { &district.market_components };
        let mut lines = snapshot.hover(id, layer);
        lines.truncate(lines.len().saturating_sub(fields.len()));
        let field_lines: Vec<_> = fields.iter().map(|field| {
            let name = field.label_zh.strip_prefix("所属市场").unwrap_or(field.label_zh);
            let value = field.value_bps.map(|value| format!("{:.1}%", f32::from(value) / 100.))
                .unwrap_or_else(|| "资料不足".to_owned());
            format!("{name}：{value} × {}%", field.weight_bps / 100)
        }).collect();
        let top = y + height + 8.;
        let max_lines = ((formal.size[1] as f32 - top - 70.) / 19.).floor().max(0.) as usize;
        if lines.len() + field_lines.len() > max_lines {
            lines.truncate(max_lines.saturating_sub(field_lines.len()));
        }
        lines.extend(field_lines);
        if max_lines == 0 { return; }
        panels.rect(x, top, width, (lines.len().min(max_lines) as f32 * 19. + 12.).max(25.), [12, 23, 32, 244]);
        for (i, line) in lines.iter().take(max_lines).enumerate() {
            formal.skin.text(text, line, 0, [x + 10., top + 5. + i as f32 * 19.], width - 20.,
                if i == 0 { [237, 220, 177, 255] } else { [218, 214, 198, 255] });
        }
    }
}

pub fn available(mode: Mode, page: Page, menu: Menu, market_map: bool, transport_detail: bool) -> bool {
    matches!(mode, Mode::Political | Mode::Economic) && page == Page::Map && menu == Menu::None
        && !market_map && !transport_detail
}

pub fn changes_metrics(request: &Request<'_>) -> bool {
    matches!(request,
        Request::Consume { .. }
        | Request::Market { verb: "buy" | "local_bread" | "freight_buy" | "collect", .. }
        | Request::Transport { verb: "move_home" | "freight_dispatch" | "sale_confirm", .. })
}

fn paint_row(row: &mut [u8], color: [f32; 4], heat: bool, crisis: bool) {
    let old = u32::from_le_bytes(row[..4].try_into().unwrap());
    let flags = THEMATIC | if heat { HEAT } else { 0 } | if crisis { CRISIS } else { 0 };
    row[..4].copy_from_slice(&((old & !RESERVED) | flags).to_le_bytes());
    // With heat disabled the fresh ordinary palette must retain its commodity color.
    if heat { row[12..16].copy_from_slice(&rgba8(color)); }
}

fn rgba8(color: [f32; 4]) -> [u8; 4] {
    color.map(|value| if value.is_finite() { (value.clamp(0., 1.) * 255.).round() as u8 } else { 0 })
}

fn intersects([x, y, w, h]: [f32; 4], [a, b, c, d]: [f32; 4]) -> bool {
    x < a + c && x + w > a && y < b + d && y + h > b
}

fn ring(mesh: &mut Mesh, center: [f32; 2], radius: f32, width: f32, color: [u8; 4]) {
    let point = |i: usize| {
        let angle = i as f32 * std::f32::consts::TAU / 32.;
        [center[0] + radius * angle.cos(), center[1] + radius * angle.sin()]
    };
    for i in 0..32 { mesh.line(point(i), point(i + 1), width, color); }
}

fn warning(mesh: &mut Mesh, [x, y]: [f32; 2], radius: f32) {
    mesh.shape(&[[x, y - radius], [x + radius, y], [x, y + radius], [x - radius, y]], [211, 73, 57, 240]);
    mesh.line([x, y - radius * 0.48], [x, y + radius * 0.12], 1.4, [255, 237, 192, 255]);
    mesh.rect(x - 0.8, y + radius * 0.35, 1.6, 1.6, [255, 237, 192, 255]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thematic_payload_preserves_every_flag_slot_and_occupation() {
        for display in 0..=255u32 {
            for occupation in 0..=2u32 {
                let original = [17300 | (occupation << 16) | (display << 24), 24, 359, 0x85452112];
                let bytes: Vec<_> = original.into_iter().flat_map(u32::to_le_bytes).collect();
                let mut row = bytes.clone();
                paint_row(&mut row, [0.2, 0.4, 0.6, 0.8], true, true);
                let first = u32::from_le_bytes(row[..4].try_into().unwrap());
                assert_eq!(first & !RESERVED, original[0]);
                assert_eq!(first >> 24, display);
                assert_eq!((first >> 16) & 3, occupation);
                assert_eq!(&row[4..12], &bytes[4..12]);
                assert_eq!(&row[12..], &[51, 102, 153, 204]);
                let mut without_heat = bytes.clone();
                paint_row(&mut without_heat, [1.; 4], false, false);
                assert_eq!(&without_heat[4..], &bytes[4..]);
            }
        }
        assert_eq!(rgba8([f32::NAN, -1., 2., 0.5]), [0, 0, 255, 128]);
    }

    #[test]
    fn main_modes_and_thematic_toggles_are_independent() {
        let mut state = State::default();
        state.command(Mode::Political, Command::Select(ThematicLayer::Unrest));
        assert_eq!(state.layer(Mode::Political), Some(ThematicLayer::Unrest));
        assert_eq!(state.layer(Mode::Geographic), None);
        assert_eq!(state.layer(Mode::Military), None);
        assert_eq!(state.layer(Mode::Economic), None);
        state.command(Mode::Economic, Command::Select(ThematicLayer::MarketCapacity));
        state.command(Mode::Economic, Command::Overview);
        assert_eq!(state.layer(Mode::Economic), None);
        assert_eq!(state.layer(Mode::Political), Some(ThematicLayer::Unrest));
        assert!(available(Mode::Political, Page::Map, Menu::None, false, false));
        assert!(!available(Mode::Military, Page::Map, Menu::None, false, false));
    }

    #[test]
    fn clock_and_view_reads_do_not_dirty_daily_metrics_but_trades_do() {
        assert!(!changes_metrics(&Request::ClockTick { world: "world:test", serial: 1, expected_minute: 0, speed: 1, minutes: 1 }));
        assert!(!changes_metrics(&Request::SetMapMode { mode: "political" }));
        assert!(!changes_metrics(&Request::Market { verb: "good", id: "", site: "", quantity: 0, token: 0, viewport: [1280, 720] }));
        assert!(changes_metrics(&Request::Market { verb: "buy", id: "", site: "", quantity: 1, token: 0, viewport: [1280, 720] }));
        assert!(changes_metrics(&Request::Consume { id: "bread", quantity: 1 }));
        assert!(changes_metrics(&Request::Transport { verb: "freight_dispatch", id: "" }));
    }

    #[test]
    fn globe_thematic_shader_parses_and_validates_with_its_real_dependencies() {
        // Exactly render::map_shader's dependency order; no GPU or new dependency.
        let source = format!("{}\n{}\n{}", include_str!("globe.wgsl"),
            include_str!("landscape.wgsl"), include_str!("city_material.wgsl"));
        let module = wgpu::naga::front::wgsl::parse_str(&source).unwrap();
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all()).validate(&module).unwrap();
    }
}

/// A filter under the existing economic page, or an annotation in the two
/// supported military grids. It is not another primary map or a palette mode.
pub(crate) fn resource_pass(
    mode: Mode, resources: Option<&crate::resource_map::State>, grid_km: Option<u8>,
) -> Option<wwo_map_lab::resource_layers::map_projection::Pass> {
    use wwo_map_lab::resource_layers::map_projection::Pass;
    match (mode,grid_km) {
        (Mode::Economic,_) => resources?.resource_filter().map(Pass::Economic),
        (Mode::Military,Some(grid @ (25 | 5))) => Some(Pass::Military(grid)),
        _ => None,
    }
}

#[cfg(test)]
mod p74_routing {
    use super::*;
    use crate::resource_map::{Command as ResourceCommand,State as Resources};
    use wwo_map_lab::resource_layers::{contract::ResourceLayerKind as Kind, map_projection::Pass};

    #[test]
    fn resource_pages_never_capture_political_geographic_or_inactive_grids() {
        let mut resources = Resources::default();
        resources.command(ResourceCommand::Generalized(Some(Kind::NaturalBase)),None);
        assert_eq!(resource_pass(Mode::Economic,Some(&resources),None),None);
        resources.command(ResourceCommand::Toggle,None);
        assert_eq!(resource_pass(Mode::Economic,Some(&resources),None),Some(Pass::Economic(Some(Kind::NaturalBase))));
        for mode in [Mode::Political, Mode::Geographic] {
            assert!(resource_pass(mode,Some(&resources),Some(5)).is_none());
        }
        for grid in [1,5,25,50] {
            assert_eq!(resource_pass(Mode::Military,None,Some(grid)),
                matches!(grid,5|25).then_some(Pass::Military(grid)));
        }
        resources.command(ResourceCommand::Strategic(None),None);
        assert_eq!(resource_pass(Mode::Economic,Some(&resources),None),None);
        resources.command(ResourceCommand::Generalized(None),None);
        resources.command(ResourceCommand::Toggle,None);
        assert!(resource_pass(Mode::Economic,Some(&resources),None).is_none());
    }
}
