use crate::{
    formal_ui::{Skin, BRASS, IVORY, MUTED},
    overlay::Mesh,
    ui::{Ink, Layers},
};
use glam::{Mat4, Vec2, Vec3};
use winit::{event::ElementState, keyboard::{Key, NamedKey}};
use wwo_map_lab::{
    battlefield_terrain::{BattlefieldTerrain, REGION_BOUNDS},
    land_battle::{LandBattle, LandBattleControls, LandBattleOutcome, LandTeam, UnitId},
    military_grid::MilitaryCell,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scale { Region, Sector, Vehicle }

pub struct Camera {
    pub center: Vec2,
    pub span: f32,
    pub view: Scale,
    height: f32,
}

impl Camera {
    fn new(cell: MilitaryCell, center: [f32; 2], terrain: &BattlefieldTerrain) -> Self {
        let mut camera = Self { center: Vec2::from_array(center), span: 120., view: Scale::Vehicle, height: 0. };
        camera.fit_grid(match cell.size_km { 1 | 5 => Scale::Vehicle, 25 => Scale::Sector, _ => Scale::Region }, terrain);
        camera
    }

    fn fit_grid(&mut self, scale: Scale, terrain: &BattlefieldTerrain) {
        self.view = scale;
        self.span = match scale { Scale::Region => 50_000., Scale::Sector => 25_000., Scale::Vehicle => 120. };
        let center=match scale {
            Scale::Region => Vec2::splat(2500.),
            Scale::Sector => {
                let midpoint=|value|if value<2500. {-10_000.}else{15_000.};
                Vec2::new(midpoint(self.center.x),midpoint(self.center.y))
            }
            Scale::Vehicle => self.center,
        };
        self.set_center(center, terrain);
    }

    fn set_scale(&mut self, scale: Scale, battle: &LandBattle, terrain: &BattlefieldTerrain) {
        if scale==Scale::Vehicle || self.view!=Scale::Sector {
            if let Some(unit)=battle.selected_unit().or_else(||battle.units.first()) {
                self.center=Vec2::from_array(unit.position);
            }
        }
        self.fit_grid(scale, terrain);
    }

    fn set_center(&mut self, center: Vec2, terrain: &BattlefieldTerrain) {
        let [west, south, east, north] = REGION_BOUNDS.map(|value| value as f32);
        let margin = if self.view == Scale::Vehicle { 0. } else { self.span * 0.5 };
        self.center = center.clamp(Vec2::new(west + margin, south + margin), Vec2::new(east - margin, north - margin));
        self.height = ground(terrain, self.center).unwrap_or(0.);
    }

    pub fn view_projection(&self, [width, height]: [u32; 2]) -> Mat4 {
        let aspect = width.max(1) as f32 / height.max(1) as f32;
        let target = Vec3::new(self.center.x, self.height, self.center.y);
        if self.view == Scale::Vehicle {
            let fov = 48_f32.to_radians();
            let distance = self.span / (2. * (fov * 0.5).tan());
            let offset = Vec3::new(0., 0.56, 0.83) * distance;
            return Mat4::perspective_rh(fov, aspect, 0.65, self.span * 8.)
                * Mat4::look_at_rh(target + offset, target, Vec3::Y);
        }
        let [top, bottom] = chrome([width, height]);
        let safe_height = (height as f32 - top - bottom).max(1.);
        let half = self.span * 0.51 * height as f32 / safe_height;
        let (x, y) = (half * aspect.max(1.), half / aspect.min(1.));
        let offset = Vec3::new(0., 1.2, 0.10) * self.span;
        Mat4::orthographic_rh(-x, x, -y, y, 1., self.span * 3.) * Mat4::look_at_rh(target + offset, target, Vec3::Y)
    }

    fn point_at(&self, pixel: [f64; 2], size: [u32; 2], terrain: &BattlefieldTerrain) -> Option<[f32; 2]> {
        let [x, y] = pixel.map(|value| value as f32);
        let ndc = Vec2::new(2. * x / size[0] as f32 - 1., 1. - 2. * y / size[1] as f32);
        let inverse = self.view_projection(size).inverse();
        let top = inverse.project_point3(ndc.extend(0.));
        let bottom = inverse.project_point3(ndc.extend(1.));
        let mut previous = 0.;
        for step in 0..=64 {
            let progress = step as f32 / 64.;
            let point = top.lerp(bottom, progress);
            if ground(terrain, Vec2::new(point.x, point.z)).is_some_and(|height| point.y <= height) {
                let mut low = previous;
                let mut high = progress;
                for _ in 0..8 {
                    let middle = (low + high) * 0.5;
                    let point = top.lerp(bottom, middle);
                    if ground(terrain, Vec2::new(point.x, point.z)).is_some_and(|height| point.y <= height) {
                        high = middle;
                    } else {
                        low = middle;
                    }
                }
                let hit = top.lerp(bottom, high);
                return Some([hit.x, hit.z]);
            }
            previous = progress;
        }
        None
    }
}

fn ground(terrain: &BattlefieldTerrain, point: Vec2) -> Option<f32> {
    terrain.sample(f64::from(point.x), f64::from(point.y)).map(|sample| sample.height_m as f32)
}

#[derive(Clone, Copy)]
pub enum Command { View(Scale), Back, End, Next, Pause, SpeedUp, SpeedDown }

#[derive(Default)]
struct Held {
    forward: bool,
    reverse: bool,
    left: bool,
    right: bool,
    gun_left: bool,
    gun_right: bool,
    fire: bool,
}

pub struct View {
    pub camera: Camera,
    pub battle_id: u64,
    can_command: bool,
    held: Held,
    aim: Option<[f32; 2]>,
    pointer_fire: bool,
    queued_fire: bool,
}

impl View {
    pub fn new(terrain: &BattlefieldTerrain, cell: MilitaryCell, center: [f32; 2], battle_id: u64, can_command: bool) -> Self {
        Self { camera: Camera::new(cell, center, terrain), battle_id, can_command,
            held: Held::default(), aim: None, pointer_fire: false, queued_fire: false }
    }

    pub fn set_commandable(&mut self, can_command: bool) {
        if self.can_command && !can_command { self.clear_controls(); }
        self.can_command = can_command;
    }

    pub fn clear_controls(&mut self) {
        self.held = Held::default();
        self.pointer_fire = false;
        self.queued_fire = false;
        self.aim = None;
    }

    pub fn controls(&self) -> LandBattleControls {
        if !self.can_command { return LandBattleControls::default(); }
        let axis = |positive, negative| f32::from(u8::from(positive)) - f32::from(u8::from(negative));
        LandBattleControls {
            manual: true,
            throttle: axis(self.held.forward, self.held.reverse),
            turn: axis(self.held.right, self.held.left),
            turret: axis(self.held.gun_right, self.held.gun_left),
            aim: self.aim,
            fire_held: self.pointer_fire || self.held.fire,
            fire_once: self.queued_fire,
        }
    }

    pub fn after_step(&mut self, battle: &LandBattle, terrain: &BattlefieldTerrain, before: Option<(UnitId, u8)>) {
        if before.is_none() || before != battle.selected_ammunition() {
            self.queued_fire = false;
        }
        self.follow(battle, terrain);
    }

    fn follow(&mut self, battle: &LandBattle, terrain: &BattlefieldTerrain) {
        if self.camera.view == Scale::Vehicle {
            if let Some(unit) = battle.selected_unit() {
                self.camera.set_center(Vec2::from_array(unit.position), terrain);
            }
        }
    }

    pub fn zoom(&mut self, steps: f64, pixel: [f64; 2], size: [u32; 2]) {
        if !over_chrome(pixel, size) && self.camera.view == Scale::Vehicle {
            self.camera.span = (self.camera.span * 0.82_f32.powf(steps as f32)).clamp(45., 1800.);
        }
    }

    pub fn key(&mut self, key: Key, state: ElementState, repeat: bool, terrain: &BattlefieldTerrain) -> Option<Command> {
        let down = state == ElementState::Pressed;
        match key.as_ref() {
            Key::Character("w" | "W") if self.can_command => self.held.forward = down,
            Key::Character("s" | "S") if self.can_command => self.held.reverse = down,
            Key::Character("a" | "A") if self.can_command => self.held.left = down,
            Key::Character("d" | "D") if self.can_command => self.held.right = down,
            Key::Character("q" | "Q") if self.can_command => { self.aim = None; self.held.gun_left = down; }
            Key::Character("e" | "E") if self.can_command => { self.aim = None; self.held.gun_right = down; }
            Key::Named(NamedKey::Space) if self.can_command => { self.held.fire = down; self.queued_fire |= down && !repeat; }
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::ArrowUp | NamedKey::ArrowDown) if down => {
                let direction = match key {
                    Key::Named(NamedKey::ArrowLeft) => Vec2::NEG_X,
                    Key::Named(NamedKey::ArrowRight) => Vec2::X,
                    Key::Named(NamedKey::ArrowUp) => Vec2::NEG_Y,
                    _ => Vec2::Y,
                };
                if self.camera.view == Scale::Sector {
                    self.camera.set_center(self.camera.center + direction * 25_000., terrain);
                }
            }
            _ if !down || repeat => (),
            Key::Named(NamedKey::Escape) => return Some(Command::Back),
            Key::Named(NamedKey::Tab) if self.can_command => return Some(Command::Next),
            Key::Character("p" | "P") => return Some(Command::Pause),
            Key::Character("+" | "=") => return Some(Command::SpeedUp),
            Key::Character("-") => return Some(Command::SpeedDown),
            Key::Character("1") => return Some(Command::View(Scale::Region)),
            Key::Character("2") => return Some(Command::View(Scale::Sector)),
            Key::Character("3") => return Some(Command::View(Scale::Vehicle)),
            _ => (),
        }
        None
    }

    pub fn command(&mut self, command: Command, battle: &mut LandBattle, terrain: &BattlefieldTerrain) {
        match command {
            Command::View(scale) => self.camera.set_scale(scale, battle, terrain),
            Command::Next if self.can_command && battle.outcome.is_none() => {
                battle.select_next();
                self.aim = None;
                self.queued_fire = false;
                self.follow(battle, terrain);
            }
            _ => (),
        }
    }

    pub fn left_button(&mut self, down: bool, pixel: [f64; 2], size: [u32; 2], terrain: &BattlefieldTerrain) -> Option<Command> {
        if !down {
            self.pointer_fire = false;
            return None;
        }
        let [x, y] = pixel.map(|value| value as f32);
        for ([left, top, width, height], _, command) in buttons(size) {
            if (left..=left + width).contains(&x) && (top..=top + height).contains(&y) {
                return self.command_enabled(command).then_some(command);
            }
        }
        if self.can_command && !over_chrome(pixel, size) && self.camera.view == Scale::Vehicle {
            self.aim = self.camera.point_at(pixel, size, terrain);
            self.pointer_fire = self.aim.is_some();
            self.queued_fire |= self.pointer_fire;
        }
        None
    }

    pub fn aim(&mut self, pixel: [f64; 2], size: [u32; 2], terrain: &BattlefieldTerrain) {
        if over_chrome(pixel, size) {
            self.pointer_fire = false;
            self.queued_fire = false;
            return;
        }
        if self.pointer_fire {
            self.aim = self.camera.point_at(pixel, size, terrain);
        }
    }

    pub fn order(&self, pixel: [f64; 2], size: [u32; 2], battle: &mut LandBattle, terrain: &BattlefieldTerrain) {
        if self.can_command && !over_chrome(pixel, size) {
            if let Some(point) = self.camera.point_at(pixel, size, terrain) {
                battle.order_selected_formation(point);
            }
        }
    }

    fn command_enabled(&self, command: Command) -> bool {
        !matches!(command, Command::End | Command::Next) || self.can_command
    }
}

fn chrome(size: [u32; 2]) -> [f32; 2] {
    let height = size[1] as f32;
    [(height * 0.10).clamp(86., 108.), (height * 0.10).clamp(82., 108.)]
}

fn over_chrome(pixel: [f64; 2], size: [u32; 2]) -> bool {
    let [top, bottom] = chrome(size);
    pixel[1] <= f64::from(top) || pixel[1] >= f64::from(size[1]) - f64::from(bottom)
}

fn buttons(size: [u32; 2]) -> [([f32; 4], &'static str, Command); 7] {
    let width = size[0] as f32;
    let margin = (width * 0.012).clamp(10., 24.);
    let gap = (width * 0.005).clamp(4., 10.);
    let button_width = (width - margin * 2. - gap * 6.) / 7.;
    let y = chrome(size)[0] - 40.;
    let items = [
        ("50公里战区", Command::View(Scale::Region)),
        ("25公里战区", Command::View(Scale::Sector)),
        ("战术视角", Command::View(Scale::Vehicle)),
        ("切换单位", Command::Next),
        ("暂停／继续", Command::Pause),
        ("结束战斗", Command::End),
        ("返回地图", Command::Back),
    ];
    std::array::from_fn(|index| {
        let (label, command) = items[index];
        ([margin + index as f32 * (button_width + gap), y, button_width, 30.], label, command)
    })
}

pub fn hud(
    size: [u32; 2], skin: &Skin, view: &View, fixture: &wwo_map_lab::formal_bootstrap::WorldLandBattle,
    terrain: &BattlefieldTerrain, original_model: bool, fps: Option<f64>, clock: Option<&crate::formal_ui::Session>, cursor: [f64; 2],
) -> Layers {
    let battle = &fixture.battle;
    let [width, height] = size.map(|value| value as f32);
    let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
    layers[12].1 = Ink::HudText;
    let (solid, text) = layers.split_at_mut(12);
    let solid = &mut solid[6].0;
    let text = &mut text[0].0;
    let panel = [24, 20, 25, 241];
    let [top, bottom] = chrome(size);
    let footer = height - bottom;
    solid.rect(0., 0., width, top, panel);
    solid.rect(0., footer, width, bottom, panel);
    solid.rect(0., top - 1., width, 1., BRASS);
    solid.rect(0., footer, width, 1., BRASS);
    let blue = battle.report(LandTeam::Friendly);
    let red = battle.report(LandTeam::Opposing);
    let tactical = battle.elapsed_seconds() as u64;
    let time = clock.map_or_else(String::new, |clock| {
        let speed = if clock.paused { "暂停".to_owned() } else { format!("{}倍速", clock.speed) };
        format!("   世界时钟 {:02}:{:02} {speed}", clock.hour, clock.minute)
    });
    let headline = format!("战场    {:02}:{:02}    进攻方 {} · 防守方 {}{time}",
        tactical / 60, tactical % 60, blue.operational, red.operational);
    let heading = if let Some(fps) = fps { format!("{headline}   {fps:.1} 帧") } else { headline };
    skin.text(text, &heading, 0, [16., 13.], width - 32., IVORY);
    for ([x, y, w, h], label, command) in buttons(size) {
        let enabled = view.command_enabled(command);
        let hovered = (f64::from(x)..=f64::from(x+w)).contains(&cursor[0])
            && (f64::from(y)..=f64::from(y+h)).contains(&cursor[1]);
        let color = if !enabled { [39, 37, 40, 255] }
            else if hovered { [143, 83, 72, 255] }
            else if matches!(command, Command::View(scale) if scale == view.camera.view) { [120, 59, 53, 255] }
            else { [60, 49, 51, 255] };
        solid.rect(x, y, w, h, color);
        skin.text(text, label, 0, [x + 8., y + 5.], w - 12., if enabled {IVORY} else {MUTED});
    }
    let status = if let Some(outcome) = battle.outcome {
        match outcome {
            LandBattleOutcome::FriendlyVictory => "战斗结束 · 进攻方获胜",
            LandBattleOutcome::OpposingVictory => "战斗结束 · 防守方获胜",
            LandBattleOutcome::Disengaged => "战斗结束 · 双方脱离接触",
            LandBattleOutcome::Draw => "战斗结束 · 双方未分胜负",
        }.to_owned()
    } else if let Some(unit) = battle.selected_unit() {
        format!("当前单位 {} · 第{}编组   速度 {:.0} 公里／时   完好度 {}   弹药 {}",
            unit.id.0, u16::from(unit.formation) + 1, unit.speed * 3.6, unit.health, unit.ammo)
    } else {
        "当前没有可操作单位".into()
    };
    skin.text(text, &status, 0, [16., footer + 8.], width - 32., IVORY);
    let detail = if battle.outcome.is_some() {
        format!("进攻方损失 {} · 余弹 {} · 命中 {}    防守方损失 {} · 余弹 {} · 命中 {}",
            blue.destroyed, blue.ammunition, blue.hits, red.destroyed, red.ammunition, red.hits)
    } else if !view.can_command {
        "观战模式：当前没有可操作部队的指挥权，作战指令已禁用。".into()
    } else {
        "移动 WASD · 转向 Q/E · 空格／左键开火 · 右键编组行军 · 滚轮缩放 · 方向键切换分区".into()
    };
    skin.text(text, &detail, 0, [16., footer + 31.], width - 32., MUTED);
    let help = if original_model { "数字键切换视角 · 加减键调整倍速 · 退出键返回战略地图" }
        else { "数字键切换视角 · 退出键返回地图 · 本战场使用简化单位模型" };
    skin.text(text, help, 0, [16., footer + 54.], width - 32., MUTED);
    let matrix = view.camera.view_projection(size);
    let current = battle.selected_unit().map(|unit| unit.id);
    for unit in &battle.units {
        if unit.health == 0 { continue; }
        let Some(y) = ground(terrain, Vec2::from_array(unit.position)) else { continue; };
        let ndc = matrix.project_point3(Vec3::new(unit.position[0], y + 4., unit.position[1]));
        let x = (ndc.x + 1.) * width * 0.5;
        let y = (1. - ndc.y) * height * 0.5;
        if !(0.0..=1.).contains(&ndc.z) || !(-1.0..=1.).contains(&ndc.x) || !(top + 2.0..footer - 2.).contains(&y) { continue; }
        let color = if unit.team == LandTeam::Friendly { [102, 181, 230, 255] } else { [221, 108, 84, 255] };
        if current == Some(unit.id) { solid.rect(x - 5., y - 6., 10., 8., IVORY); }
        solid.rect(x - 3., y - 4., 6., 4., color);
    }
    layers
}
