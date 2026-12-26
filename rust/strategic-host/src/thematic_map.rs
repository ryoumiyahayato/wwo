//! Political readings and the scoped economic map projection.
pub(crate) mod atlas;
pub(crate) use crate::transport_scene::logistics::Logistics;
use crate::{
    camera::Camera,
    formal_ui::{Display, Menu, Page},
    overlay::Mesh,
    state::{Request, ADMIN_PALETTE_ROW_BYTES, LEGACY_PALETTE_BYTES},
    ui::Mode,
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
const ATLAS: u32 = 1 << 21;
const RESERVED: u32 = THEMATIC | CRISIS | HEAT | ATLAS;

impl Logistics {
    /// Update only the fourth word in the existing fixed-admin table. Zero
    /// alpha leaves terrain visible where no traded quote was delivered.
    pub(crate) fn apply_prices(&self, state: &crate::state::State, bytes: &mut [u8]) {
        let prices = self.snapshot().map(|s| &s.market_prices);
        for (i, row) in bytes[LEGACY_PALETTE_BYTES..].chunks_exact_mut(ADMIN_PALETTE_ROW_BYTES).enumerate() {
            let price = self.price_range.as_ref().and_then(|range| {
                let id = AdminId::from_pixel(u16::try_from(i).ok()?)?;
                let source = state.administration(id)?.market_id.as_deref()?;
                Some(crate::state::quote_color(range,*prices?.get(source)?))
            });
            row[12..16].copy_from_slice(&price.unwrap_or([0;4]));
        }
    }
}

#[derive(Clone, Copy)]
pub enum Command {
    Atlas(atlas::Choice),
    Select(ThematicLayer),
    Overview,
    Heat,
    Accents,
}

pub struct State {
    pub cache: ThematicOverlayCache,
    pub(crate) atlas: atlas::Atlas,
    political: bool,
    heat: bool,
    accents: bool,
    projection: Option<(Camera, [u32; 2], ThematicLayer)>,
    mesh: Mesh,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cache: ThematicOverlayCache::default(),
            atlas: Default::default(),
            political: false,
            heat: true,
            accents: true,
            projection: None,
            mesh: Mesh::default(),
        }
    }
}

impl State {
    pub fn layer(&self, mode: Mode) -> Option<ThematicLayer> {
        match mode {
            Mode::Political if self.political => Some(ThematicLayer::Unrest),
            _ => None,
        }
    }

    pub fn markers(&self, mode: Mode) -> Option<ThematicLayer> {
        self.layer(mode).filter(|_| self.accents)
    }

    pub(crate) fn heat_layer(&self, mode: Mode) -> Option<ThematicLayer> {
        self.layer(mode).filter(|_| self.heat)
    }

    pub fn command(&mut self, mode: Mode, command: Command) {
        match command {
            Command::Atlas(choice) => {
                if matches!(choice, atlas::Choice::Read(_) | atlas::Choice::Clear) { self.political = false; }
                self.atlas.choose(choice);
            }
            Command::Select(ThematicLayer::Unrest) if mode == Mode::Political => {
                self.atlas.select(None);
                self.atlas.open = false;
                self.political = true;
                self.heat = true;
            }
            Command::Overview => match mode {
                Mode::Political => self.political = false,
                _ => {}
            },
            Command::Heat if self.layer(mode).is_some() => self.heat = !self.heat,
            Command::Accents if mode == Mode::Political && self.political => self.accents = !self.accents,
            _ => {}
        }
        self.projection = None;
    }

    pub fn invalidate(&mut self) {
        self.atlas.invalidate();
        self.cache.invalidate();
        self.projection = None;
    }

    #[cfg(windows)]
    pub fn publish(&mut self, world: &InitialWorld, prepared: ThematicOverlayCache) {
        self.atlas.invalidate();
        self.cache.publish(world, prepared);
        self.projection = None;
    }

    pub(crate) fn needs_snapshot(&self, mode: Mode) -> bool {
        self.layer(mode).is_some() || (mode == Mode::Political &&
            self.atlas.selected.is_some_and(atlas::Topic::market_snapshot))
    }

    pub fn update(&mut self, world: &InitialWorld, map: &crate::world::World, english: bool) -> bool {
        let changed = self.needs_snapshot(Mode::Political) && self.cache.update(world);
        if changed { self.projection = None; }
        self.atlas.update(map, world, self.cache.snapshot(), english) || changed
    }

    /// Called only when uploading a new palette, never from per-pixel or hover code.
    pub fn apply_palette(&self, mode: Mode, bytes: &mut [u8]) {
        if mode == Mode::Political {
            if let Some(sheet) = &self.atlas.sheet {
                sheet.paint(bytes, self.atlas.isolate);
                return;
            }
        }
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
        let Some(layer) = self.markers(mode) else {
            self.projection = None;
            self.mesh = Mesh::default();
            return;
        };
        if self.projection.as_ref().is_some_and(|(old, old_size, old_layer)|
            old == camera && *old_size == size && *old_layer == layer)
        { return; }
        self.projection = Some((camera.clone(), size, layer));
        self.mesh = Mesh::default();
        let Some(snapshot) = self.cache.snapshot() else { return; };
        let screen = |coordinates| camera.project(coordinates, size).map(|p| p.map(|x| x as f32))
            .filter(|p| p.iter().all(|x| x.is_finite()))
            .filter(|p| p[0] >= -20. && p[0] <= size[0] as f32 + 20.
                && p[1] >= 55. && p[1] <= size[1] as f32 - 48.);
        for district in snapshot.districts.iter().filter(|district| !district.active_crises.is_empty()) {
            if let Some(point) = district.coordinates.and_then(screen) {
                warning(&mut self.mesh, point, 7.);
            }
        }
    }

    pub fn draw_layer(&self, formal: &Display<'_>, _occupied: &mut Vec<[f32; 4]>, map: &mut Mesh, _text: &mut Mesh) {
        if self.markers(formal.mode).is_some() {map.append(&self.mesh);}
    }

    pub(crate) fn crisis_controls(&self) -> Vec<(&'static str, Command)> {
        if !self.political {
            return vec![("显示动荡地图", Command::Select(ThematicLayer::Unrest))];
        }
        vec![
            ("政区总览", Command::Overview),
            (if self.heat { "隐藏热力底色" } else { "显示热力底色" }, Command::Heat),
            (if self.accents { "隐藏地图危机标记" } else { "显示地图危机标记" }, Command::Accents),
        ]
    }

}
pub fn available(mode: Mode, page: Page, menu: Menu, market_map: bool, transport_detail: bool) -> bool {
    mode == Mode::Political && page == Page::Map && menu == Menu::None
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

pub(crate) fn rgba8(color: [f32; 4]) -> [u8; 4] {
    color.map(|value| if value.is_finite() { (value.clamp(0., 1.) * 255.).round() as u8 } else { 0 })
}

pub(crate) fn warning(mesh: &mut Mesh, [x, y]: [f32; 2], radius: f32) {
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
