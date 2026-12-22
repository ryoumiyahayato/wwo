use crate::{
    formal_ui::{Skin, IVORY},
    overlay::Mesh,
    ui::{Ink, Layers},
};
use glam::{Mat4, Vec2, Vec3};
use winit::{event::ElementState, keyboard::{Key, NamedKey}};
use wwo_map_lab::{
    battlefield_terrain::{BattlefieldTerrain, REGION_BOUNDS},
    formal_bootstrap::{army::StrategicArmy, InitialWorld, WorldLandBattle},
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
        camera.fit_grid(if cell.size_km==25 {Scale::Sector} else {Scale::Region}, terrain);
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
        let safe_height = (height as f32 - 176.).max(1.);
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
pub enum Command { View(Scale), Back, End, Next, Order([f32; 2]), Pause, SpeedUp, SpeedDown }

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
    pub pending: Vec<Command>,
    can_command: bool,
    held: Held,
    aim: Option<[f32; 2]>,
    pointer_fire: bool,
    queued_fire: bool,
}

impl View {
    pub fn new(terrain: &BattlefieldTerrain, cell: MilitaryCell, center: [f32; 2], battle_id: u64, can_command: bool) -> Self {
        Self { camera: Camera::new(cell, center, terrain), battle_id, can_command, pending: Vec::new(),
            held: Held::default(), aim: None, pointer_fire: false, queued_fire: false }
    }

    pub fn set_commandable(&mut self, can_command: bool) {
        if !can_command { self.clear_controls(); }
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

    pub fn zoom(&mut self, steps: f64) {
        if self.camera.view == Scale::Vehicle {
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
            Command::Order(point) if self.can_command && battle.outcome.is_none() => {
                battle.order_selected_formation(point);
            }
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
                return (self.can_command || !matches!(command, Command::End | Command::Next)).then_some(command);
            }
        }
        if self.can_command && battlefield_at(pixel, size) && self.camera.view == Scale::Vehicle {
            self.aim = self.camera.point_at(pixel, size, terrain);
            self.pointer_fire = self.aim.is_some();
            self.queued_fire |= self.pointer_fire;
        }
        None
    }

    pub fn aim(&mut self, pixel: [f64; 2], size: [u32; 2], terrain: &BattlefieldTerrain) {
        if !battlefield_at(pixel, size) {
            self.pointer_fire = false;
            self.queued_fire = false;
            return;
        }
        if self.pointer_fire {
            self.aim = self.camera.point_at(pixel, size, terrain);
        }
    }

    pub fn order(&self, pixel: [f64; 2], size: [u32; 2], terrain: &BattlefieldTerrain) -> Option<Command> {
        if !self.can_command || !battlefield_at(pixel, size) { return None; }
        self.camera.point_at(pixel, size, terrain).map(Command::Order)
    }
}

pub fn battlefield_at(pixel: [f64; 2], size: [u32; 2]) -> bool {
    (0.0..f64::from(size[0])).contains(&pixel[0]) && pixel[1] >= 87. && pixel[1] < f64::from(size[1]) - 74.
}

fn buttons([width, _]: [u32; 2]) -> [([f32; 4], &'static str, Command); 7] {
    [
        ([16., 47., 102., 30.], "1  50 km", Command::View(Scale::Region)),
        ([124., 47., 102., 30.], "2  25 km", Command::View(Scale::Sector)),
        ([232., 47., 110., 30.], "3  Vehicle", Command::View(Scale::Vehicle)),
        ([348., 47., 114., 30.], "Tab  Next", Command::Next),
        ([468., 47., 87., 30.], "P  Time", Command::Pause),
        ([width as f32 - 168., 47., 102., 30.], "End battle", Command::End),
        ([width as f32 - 58., 47., 42., 30.], "", Command::Back),
    ]
}

// Keep the last visible battle while its fixed step crosses a world boundary.
pub struct PublishedBattle {
    pub id: u64,
    pub battle: LandBattle,
    exercise: bool,
    sides: [Option<StrategicArmy>; 2],
}

impl PublishedBattle {
    pub fn capture(world: &InitialWorld) -> Option<Self> {
        let record = world.land_battle_record()?;
        let roster = Roster::read(world, record, None);
        Some(Self {
            id: record.id, battle: record.battle.clone(), exercise: roster.exercise,
            sides: roster.sides.map(|army| army.cloned()),
        })
    }

    pub fn roster(&self) -> Roster<'_> {
        Roster { exercise: self.exercise, sides: self.sides.each_ref().map(Option::as_ref) }
    }
}

pub struct Roster<'a> {
    pub exercise: bool,
    sides: [Option<&'a StrategicArmy>; 2],
}

impl<'a> Roster<'a> {
    pub fn read(world: &'a InitialWorld, record: &WorldLandBattle, _session: Option<&crate::formal_ui::Session>) -> Self {
        let sides = [LandTeam::Friendly, LandTeam::Opposing].map(|team| {
            world.staff_contact().filter(|b| b.id == record.id)?;
            world.armies().get(world.staff_force(team)?)
        });
        Self { exercise: record.battle.outcome.is_none() && world.staff_contact().is_none(), sides }
    }

    fn army(&self, team: LandTeam) -> Option<&StrategicArmy> {
        self.sides[usize::from(team == LandTeam::Opposing)]
    }

    fn count(&self, team: LandTeam, battle: &LandBattle, missing: &str) -> String {
        if self.exercise {
            battle.report(team).operational.to_string()
        } else {
            self.army(team).map_or_else(|| missing.to_owned(), |a| a.strength.to_string())
        }
    }
}

fn composition(a: &StrategicArmy, english: bool) -> String {
    let c = a.effective_composition();
    let [i, k, g, t, kit, ammo] = if english {
        ["Inf", "Cav", "Art", "Arm. pers.", "Kit", "Ammo (milli)"]
    } else {
        ["步", "骑", "炮", "装甲兵", "装备", "余弹(毫单位)"]
    };
    format!("{i} {}  {k} {}  {g} {}  {t} {}  {kit} {:.1}%  {ammo} {}",
        c.infantry, c.cavalry, c.artillery, c.armor, f32::from(a.ordnance.equipment_bp) / 100.,
        a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0))
}

pub fn hud(
    size: [u32; 2], skin: &Skin, view: &View, id: u64, battle: &LandBattle, roster: &Roster<'_>,
    terrain: &BattlefieldTerrain, original_model: bool, fps: Option<f64>, clock: Option<&crate::formal_ui::Session>,
) -> Layers {
    let [width, height] = size.map(|value| value as f32);
    let mut layers = std::array::from_fn(|_| (Mesh::default(), Ink::Solid));
    layers[12].1 = Ink::HudText;
    let (solid, text) = layers.split_at_mut(12);
    let solid = &mut solid[6].0;
    let text = &mut text[0].0;
    let theme = crate::skin1900::palette();
    crate::skin1900::panel(solid, [0., 0., width, 87.]);
    crate::skin1900::panel(solid, [0., height - 74., width, 74.]);
    let label = |team| roster.count(team, battle, skin.choose("无可读编制", "No roster"));
    let tactical = battle.elapsed_seconds() as u64;
    let time = clock.map_or_else(String::new, |clock| {
        let speed = if clock.paused { skin.choose("暂停", "Paused").to_owned() } else { format!("{}×", clock.speed) };
        format!("   {:02}:{:02} {speed}", clock.hour, clock.minute)
    });
    let title = if roster.exercise { skin.choose("演习标记", "Exercise markers") }
        else { skin.choose("陆战 · 现役人数", "Battle · personnel") };
    let headline = format!("{title} #{}    {:02}:{:02}{time}    {} {}   {} {}",
        id, tactical / 60, tactical % 60, skin.choose("甲方", "A"), label(LandTeam::Friendly),
        skin.choose("乙方", "B"), label(LandTeam::Opposing));
    let heading = if let Some(fps) = fps { format!("{headline}   {fps:.1} FPS") } else { headline };
    skin.text(text, &heading, 0, [16., 13.], width - 32., theme.gold);
    for ([x, y, w, h], label, command) in buttons(size) {
        if matches!(command, Command::Back) {
            crate::skin1900::back(solid, [x, y, w, h], true);
            continue;
        }
        let selected = matches!(command, Command::View(scale) if scale == view.camera.view);
        crate::skin1900::button(solid, [x, y, w, h], selected, true);
        let label = if !roster.exercise && matches!(command, Command::View(Scale::Vehicle)) {
            skin.choose("3  近景", "3  Detail")
        } else { label };
        skin.text(text, label, 0, [x + 8., y + 5.], w - 12., theme.ivory);
    }
    let status = if let Some(outcome) = battle.outcome {
        match outcome {
            LandBattleOutcome::FriendlyVictory => "Blue victory",
            LandBattleOutcome::OpposingVictory => "Red victory",
            LandBattleOutcome::Disengaged => "Battle ended",
            LandBattleOutcome::Draw => "Draw",
        }.to_owned()
    } else if !roster.exercise {
        roster.army(LandTeam::Friendly).map_or_else(String::new,
            |a| format!("A    {}", composition(a, skin.english())))
    } else if let Some(unit) = battle.selected_unit() {
        format!("Unit {}   Group {}   {:.0} km/h   Health {}   Ammo {}",
            unit.id.0, unit.formation, unit.speed * 3.6, unit.health, unit.ammo)
    } else {
        "No controllable vehicles".into()
    };
    skin.text(text, &status, 0, [16., height - 67.], width - 32., theme.ivory);
    let detail = if !roster.exercise {
        roster.army(LandTeam::Opposing).map_or_else(String::new,
            |a| format!("B    {}", composition(a, skin.english())))
    } else {
        "WASD drive   Q/E turret   Space/left fire   Right order   +/- clock speed   Wheel zoom   Arrows pan".into()
    };
    skin.text(text, &detail, 0, [16., height - 47.], width - 32., theme.muted);
    if !roster.exercise {
        skin.text(text, skin.choose("战术标记代表编组，非车辆数。", "Markers represent groups, not vehicles."),
            0, [16., height - 27.], width - 32., theme.muted);
    } else if !original_model {
        skin.text(text, "Vehicle asset unavailable", 0, [16., height - 27.], width - 32., theme.muted);
    }
    let matrix = view.camera.view_projection(size);
    let current = battle.selected_unit().map(|unit| unit.id);
    for unit in &battle.units {
        if unit.health == 0 { continue; }
        let Some(y) = ground(terrain, Vec2::from_array(unit.position)) else { continue; };
        let ndc = matrix.project_point3(Vec3::new(unit.position[0], y + 4., unit.position[1]));
        let x = (ndc.x + 1.) * width * 0.5;
        let y = (1. - ndc.y) * height * 0.5;
        if !(0.0..=1.).contains(&ndc.z) || !(-1.0..=1.).contains(&ndc.x) || !(89.0..height - 76.).contains(&y) { continue; }
        let color = if unit.team == LandTeam::Friendly { [102, 181, 230, 255] } else { [221, 108, 84, 255] };
        if let Some(army) = roster.army(unit.team) {
            if current == Some(unit.id) { solid.rect(x - 10., y + 10., 20., 2., IVORY); }
            crate::staff_map::tactical_mark(solid, [x, y], color, army.effective_composition());
        } else {
            if current == Some(unit.id) { solid.rect(x - 5., y - 6., 10., 8., IVORY); }
            solid.rect(x - 3., y - 4., 6., 4., color);
        }
    }
    layers
}

#[test]
fn staff_formal_counts_are_neither_exercise_slots_nor_vehicles() {
    let a: StrategicArmy = serde_json::from_value(serde_json::json!({
        "organization":"owner","recruiting_place":"town","district":1,"pool":"pool",
        "strength":143,"morale":61,"supply":"Connected","cell":{"size_km":5,"east":0,"north":0},
        "point":[2.0,4.0],"destination":null,
        "composition":{"infantry":130,"cavalry":9,"artillery":4,"armor":0},
        "ordnance":{"field_stores_milli":{"ammunition":35},"equipment_bp":8700}
    })).unwrap();
    let formal = Roster { exercise:false, sides:[Some(&a),None] };
    let training = Roster { exercise:true, sides:[None,None] };
    let board = LandBattle::new([0., 0.]);
    assert_eq!(formal.count(LandTeam::Friendly, &board, "?"), "143");
    assert_eq!(formal.count(LandTeam::Opposing, &board, "?"), "?");
    assert_ne!(training.count(LandTeam::Friendly, &board, "?"), "143");
    let text = composition(&a, false);
    assert_eq!(text, "步 130  骑 9  炮 4  装甲兵 0  装备 87.0%  余弹(毫单位) 35");
}
