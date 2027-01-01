use crate::battlefield_terrain::{BattlefieldTerrain, REGION_BOUNDS};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

// Fictional training rules. Distances and rates tune the game scenario.
const STEPS_PER_SECOND: u16 = 1000 / crate::formal_clock::FIXED_STEP_MILLIS as u16;
const STEP: f32 = 1.0 / STEPS_PER_SECOND as f32;
pub const TICK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(crate::formal_clock::FIXED_STEP_MILLIS);
const VEHICLES_PER_FORMATION: usize = 5;
const FORMATION_COUNT: usize = 4;
const UNIT_COUNT: usize = FORMATION_COUNT * VEHICLES_PER_FORMATION;
const HEALTH: u8 = 100;
const AMMO: u8 = 12;
const HIT_DAMAGE: u8 = 30;
const FORWARD_SPEED: f32 = 13.0;
const REVERSE_SPEED: f32 = 5.0;
const BODY_TURN_RATE: f32 = 1.2;
const TURRET_TURN_RATE: f32 = 1.8;
const FIRE_INTERVAL: f32 = 2.2;
const SHOT_SPEED: f32 = 145.0;
const SHOT_DURATION: f32 = 4.0;
const ENGAGE_DISTANCE: f32 = 310.0;
const AIM_HEIGHT: f32 = 1.4;
const BODY_RADIUS: f32 = 2.25;
const IDLE_DISENGAGEMENT_STEPS: u16 = 120 * STEPS_PER_SECOND;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct UnitId(pub u32);

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum LandTeam {
    Friendly,
    Opposing,
}

impl LandTeam {
    fn index(self) -> usize { usize::from(self == Self::Opposing) }
}

pub(crate) const BASIS_POINTS: u64 = 10_000;

#[derive(Clone, Copy)]
pub(crate) struct LandCombatModifiers {
    pub defense: FieldDefense,
    pub communications: u64,
    pub observation: u64,
    pub protection: u64,
    pub readiness: u64,
    pub service_firepower: u64,
    pub cavalry: u64,
    pub artillery: u64,
    pub armor: u64,
    pub rail: bool,
    pub mobility_readiness: u64,
}

impl Default for LandCombatModifiers {
    fn default() -> Self {
        Self { defense: FieldDefense::default(), communications: 0, observation: 0, protection: 0, readiness: BASIS_POINTS, service_firepower: 0, cavalry: 0, artillery: 0, armor: 0, rail: false, mobility_readiness: BASIS_POINTS }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum FormationTerrain { Open, Rough, Urban }
#[derive(Clone,Copy,Default,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub(crate) enum TankModel {#[default] Early, Light, Infantry, Medium, Destroyer, Howitzer, Carrier, Heavy, Universal}

impl TankModel {
    pub(crate) fn mounted(self)->bool {matches!(self,Self::Destroyer|Self::Howitzer)}
    pub(crate) fn medium_family(self)->bool {matches!(self,Self::Medium|Self::Universal) || self.mounted()}
    pub(crate) fn needs_plate(self)->bool {self.medium_family() || self==Self::Heavy}
}
// Share of the force actually sheltered or trained and issued rifles.
// Simulation balance: up to 1/4 extra cover for a prepared position;
// skirmishers gain half a frontage in open ground against concentrated fire.
// A soldier uses the better cover, never both for the same impact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FieldDefense {
    pub rocket:bool,
    pub model:TankModel,
    pub medium_road:Option<[crate::military_grid::MilitaryCell;2]>,
    pub wet_approach:bool,
    pub guns:u64,
    pub tanks:u64,
    pub tank_crew:u64,
    pub carried:u64,
    pub reserve:u64,
    pub sheltered: u64,
    pub dispersed: u64,
    pub strength: u64,
    pub sections:[u64;4],
    pub semi:u64,
    pub assault:u64,
    pub packet:bool,
    pub heavy:u64,
    pub detached:u64,
    pub armor_target:u64,
    pub rounds:i64,
    pub teams: u64,
    pub linked: u64,
    pub training: u64,
    pub machine_guns: bool,
    pub mortars: bool,
    pub rapid: bool,
    pub spotting: bool,
    pub coordination: bool,
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Deserialize,Serialize)]
pub(crate) enum BurstRole { Advance, Close, AntiArmor, Launcher, Heavy, Gun, Tank, Rocket, Semi, Assault }

impl FieldDefense {
    // The designated troops have already left the ordinary rifle and
    // heavy-crew counts. Additional ammunition buys one role per burst.
    pub(crate) fn burst(self, remaining:u64, moving:bool, close:bool,
        terrain:FormationTerrain, armored_bp:u64, protection:u64, trench:bool)->Option<(BurstRole,u64)> {
        if self.strength==0 || remaining==0 {return None;}
        // Armored share measures exposure only. Protection attenuates the
        // defensive shot independently; the roster has no model thickness.
        // A covered close assault uses the dedicated issue first. The heavy
        // battery answers a forward call only against prepared infantry.
        let mounted=self.tanks>0 && self.model.mounted() && remaining>=7;
        let (role,n,rate)=if mounted && self.model==TankModel::Destroyer && armored_bp>0
            && !(moving && matches!(terrain,FormationTerrain::Rough)) {
            let rate=70_000u128*u128::from(armored_bp)/(10_000+u128::from(protection));
            (BurstRole::Tank,7,rate)
        } else if mounted && self.model==TankModel::Howitzer && armored_bp<BASIS_POINTS
            && (!close || trench) && (!moving || !matches!(terrain,FormationTerrain::Rough)) {
            (BurstRole::Tank,7,if trench {50_000u128}else{30_000u128})
        } else if self.model==TankModel::Heavy && self.tanks>0 && remaining>=6 && !moving && close && trench && armored_bp<BASIS_POINTS {
            (BurstRole::Tank,6,75_000u128)
        } else if !moving && armored_bp>0 && self.guns>0 {
            let rate=70_000u128*u128::from(armored_bp)/(10_000+u128::from(protection));
            (BurstRole::Gun,self.guns,rate)
        } else if close && !moving && armored_bp>0 && self.sections[3]>0
            && (self.sheltered>0 || !matches!(terrain,FormationTerrain::Open)) {
            let rate=45_000u128*u128::from(armored_bp)/(10_000+u128::from(protection));
            (BurstRole::Launcher,self.sections[3],rate)
        } else if close && !moving && armored_bp>0 && self.sections[2]>0 {
            let rate=7_500u128*u128::from(armored_bp)/(10_000+u128::from(protection));
            (BurstRole::AntiArmor,self.sections[2],rate)
        } else if self.tanks>0 && self.model==TankModel::Medium && self.medium_road.is_some()
            && remaining>=6 && moving && !matches!(terrain,FormationTerrain::Rough) {
            (BurstRole::Tank,6,30_000u128)
        } else if armored_bp==BASIS_POINTS {return None}
        else if self.rocket && !moving && remaining>=7 {
            (BurstRole::Rocket,7,40_000u128)
        }
        else if self.tanks>0 && !self.model.mounted() && !matches!(self.model,TankModel::Carrier|TankModel::Heavy) && remaining>=6 && (if self.model==TankModel::Light {
            matches!(terrain,FormationTerrain::Open) && (moving || !close)
        } else {close && trench}) {
            (BurstRole::Tank,6,30_000u128)
        }
        else if !moving && self.sheltered>0 && trench && self.heavy>0 {
            (BurstRole::Heavy,self.heavy,2*50_000u128)
        }
        else if self.packet && self.assault>0 && (moving || close) && armored_bp<BASIS_POINTS {
            (BurstRole::Assault,self.assault,if close {6_000u128}else{4_500u128})
        }
        else if close && matches!(terrain,FormationTerrain::Urban) && self.sections[1]>0 {
            (BurstRole::Close,self.sections[1],5_000u128)
        } else if self.semi>0 && armored_bp<BASIS_POINTS {
            (BurstRole::Semi,self.semi,4_000u128)
        } else if moving && (close || matches!(terrain,FormationTerrain::Open)) {
            (BurstRole::Advance,self.sections[0],3_500u128)
        } else {return None};
        let crew=u128::from(n)*u128::from(remaining)/u128::from(self.strength);
        let power=(crew*rate*u128::from(self.training)/(u128::from(remaining)*10_000)) as u64;
        let power=if matches!(role,BurstRole::AntiArmor|BurstRole::Launcher|BurstRole::Gun)
            || role==BurstRole::Tank && self.model==TankModel::Destroyer
            || role==BurstRole::Tank && self.model==TankModel::Medium && self.medium_road.is_some() && moving
            {power} else {power*(BASIS_POINTS-armored_bp)/BASIS_POINTS};
        (power>0).then_some((role,power))
    }
    // One volley assigns a team to exactly one job. Replace the ordinary
    // six rifles and one field issue already included in service firepower.
    // Rates are simulation values per crew member, not extra projectiles.
    pub(crate) fn support_delta(self, remaining: u64, stationary: bool, close: bool,
        target: FormationTerrain, trench: bool, observed_bp: u64, assault: bool) -> u64 {
        if !stationary || self.teams == 0 || self.strength == 0 { return 0; }
        let teams = (u128::from(self.teams) * u128::from(remaining) / u128::from(self.strength)) as u64;
        if teams == 0 { return 0; }
        let indirect = self.mortars && close && (trench || !matches!(target, FormationTerrain::Open));
        let gun = self.machine_guns && matches!(target, FormationTerrain::Open);
        // The field battery competes with direct support for the same issue.
        // Fading corrections apply only to the marked target. No fresh timing
        // order can be inferred from an old correction.
        let corrected = if self.spotting && self.rapid {
            let timed = self.coordination && assault && observed_bp == BASIS_POINTS;
            (if timed { 7 * 3_000 } else { 7 * 1_500 }) * u128::from(observed_bp) / 10_000
        } else { 0 };
        if !indirect && !gun && corrected == 0 { return 0; }
        let ordinary = 6 * 1_000 + if self.rapid { 2_000 } else { 0 };
        let replacement = if indirect { 7 * 3_500 } else { 7 * 3_000 };
        let linked = if !indirect && self.sheltered > 0 && self.linked.min(teams) >= 2 {
            self.linked.min(teams)
        } else { 0 };
        let local = if indirect || gun {
            u128::from(teams) * (replacement - ordinary) + u128::from(linked) * 7 * 1_000
        } else { 0 };
        let value = local.max(u128::from(teams) * corrected);
        (value * u128::from(self.training) / (u128::from(remaining) * 10_000)) as u64
    }

    fn frontage(self, terrain: FormationTerrain) -> u64 {
        if matches!(terrain, FormationTerrain::Open) { self.dispersed / 2 } else { 0 }
    }

    pub(crate) fn cover(self, terrain: FormationTerrain, concentrated: u64) -> u64 {
        (self.sheltered / 4).max(self.frontage(terrain) * concentrated.min(BASIS_POINTS) / BASIS_POINTS)
    }
}

impl LandCombatModifiers {
    pub(crate) fn ordinary_fire(mut self)->Self {
        self.artillery=self.artillery.saturating_sub(self.defense.detached);
        self.armor=self.armor.saturating_sub(self.defense.tank_crew);
        self
    }
    pub(crate) fn mobility_bp(self, terrain: FormationTerrain) -> u64 {
        let heavy = if self.rail { 0 } else { self.artillery * 3 / 10 };
        let base = 10_000 + self.cavalry / 2 - heavy - self.armor / 5;
        let terrain_rate = match terrain {
            FormationTerrain::Open => base,
            FormationTerrain::Rough => base * (9000 - (self.cavalry + self.artillery) / 4 - self.armor * 4 / 10) / 10_000,
            FormationTerrain::Urban => base * (10_000 - self.cavalry / 2 - self.armor / 3) / 10_000,
        };
        terrain_rate * self.mobility_readiness / 10_000
    }
    pub(crate) fn firepower_bp(self, terrain: FormationTerrain) -> u64 {
        let artillery = self.artillery * if self.rail { 3 } else { 2 };
        match terrain {
            FormationTerrain::Open => 10_000 + artillery + self.armor * 3,
            FormationTerrain::Rough => 9000 + artillery / 2 + self.armor / 2 - self.cavalry / 4,
            FormationTerrain::Urban => 10_000 + artillery * 2 + self.armor - self.cavalry / 2,
        }
    }
    fn on_terrain(mut self, terrain: FormationTerrain) -> Self {
        self.readiness = self.readiness * self.firepower_bp(terrain) / 10_000;
        self
    }

    fn observation_factor(self) -> f32 {
        1.0 + (self.observation + self.cavalry / 3) as f32 / BASIS_POINTS as f32
    }

    fn command_factor(self) -> f32 {
        (1.0 + self.communications as f32 / BASIS_POINTS as f32)
            * (self.readiness as f32 / BASIS_POINTS as f32)
    }

    fn hit_damage(self, defender: Self, previous_hits: u8) -> u8 {
        let basis = u128::from(BASIS_POINTS);
        let numerator = u128::from(HIT_DAMAGE) * (basis + u128::from(self.observation))
            * u128::from(self.readiness) * (basis + u128::from(self.artillery * defender.cavalry / 10_000));
        let denominator = basis * (basis + u128::from(defender.protection + defender.armor / 2)) * basis;
        // Apply issued equipment only to damage. No change to commands,
        // reload, range or the cumulative rounding of ordinary hits.
        let numerator = numerator * (basis + u128::from(self.service_firepower));
        let denominator = denominator * basis;
        // Spread fractional HP over successive confirmed hits. The shooter's hit
        // count already survives saves, including a save while a shot is in flight.
        let cumulative = |hits| (hits * numerator + denominator / 2) / denominator;
        let previous = u128::from(previous_hits);
        (cumulative(previous + 1) - cumulative(previous)).min(u128::from(u8::MAX)) as u8
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LandUnit {
    pub id: UnitId,
    pub team: LandTeam,
    pub formation: u8,
    // Explicit scenario identity or confirmed homogeneous deployment, never
    // inferred from a percentage of a mixed strategic formation.
    // Unclassified pieces (including older saves) cannot damage city parcels.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) artillery: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) armored:bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) tank:bool,
    #[serde(default)]
    tank_ticks:u16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) anti_tank:bool,
    pub position: [f32; 2],
    pub heading: f32,
    pub turret_heading: f32,
    pub speed: f32,
    pub health: u8,
    pub ammo: u8,
    reload: f32,
    hits: u8,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Correction {
    observer: UnitId,
    target: UnitId,
    // A dropped observation expires in one simulated second.
    ticks: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LandProjectile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    correction: Option<Correction>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    burst_target: Option<UnitId>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    burst_role: Option<BurstRole>,
    pub position: [f32; 3],
    pub previous_position: [f32; 3],
    pub team: LandTeam,
    source: UnitId,
    velocity: [f32; 3],
    remaining: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum LandBattleOutcome {
    FriendlyVictory,
    OpposingVictory,
    Disengaged,
    Draw,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LandBattle {
    pub units: Vec<LandUnit>,
    pub projectiles: Vec<LandProjectile>,
    #[serde(default)]
    elapsed_steps: u64,
    #[serde(default, rename = "elapsed_seconds", skip_serializing_if = "Option::is_none")]
    legacy_elapsed_seconds: Option<f32>,
    pub outcome: Option<LandBattleOutcome>,
    selected: UnitId,
    destinations: [Option<[f32; 2]>; FORMATION_COUNT],
    #[serde(default)]
    idle_steps: u16,
}

#[derive(Clone, Copy, Default)]
pub struct LandBattleControls {
    pub manual: bool,
    pub throttle: f32,
    pub turn: f32,
    pub turret: f32,
    pub aim: Option<[f32; 2]>,
    pub fire_held: bool,
    pub fire_once: bool,
}

pub(crate) enum LandBattleActivity {
    Assault(LandTeam),
    Rocket(LandTeam),
    LeftPost(LandTeam),
    Burst(LandTeam),
    Tank(LandTeam),
    TankLost(LandTeam,[f32;2]),
    Fired([f32; 2]),
    Impact([f32; 2], bool),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LandForceReport {
    pub operational: usize,
    pub destroyed: usize,
    pub ammunition: u32,
    pub shots: u32,
    pub hits: u32,
}

#[derive(Clone, Copy, Default)]
struct UnitOrder {
    throttle: f32,
    turn: f32,
    aim_heading: Option<f32>,
    aim: Option<Vec2>,
    fire: bool,
}

impl LandBattle {
    pub fn new(center: [f32; 2]) -> Self {
        // Leave room for each formation when deployment is near a cell edge.
        let [min_x, min_z, max_x, max_z] = REGION_BOUNDS.map(|edge| edge as f32);
        let center = Vec2::from_array(center);
        let deployment = if center.is_finite() {
            center
        } else {
            Vec2::ZERO
        }
        .clamp(
            Vec2::new(min_x + 300.0, min_z + 300.0),
            Vec2::new(max_x - 300.0, max_z - 300.0),
        );
        let mut units = Vec::with_capacity(UNIT_COUNT);
        for formation in 0..FORMATION_COUNT {
            let team = formation_team(formation);
            let friendly = team == LandTeam::Friendly;
            let heading = if friendly { 0.0 } else { std::f32::consts::PI };
            let center = Vec2::new(
                if formation % 2 == 0 { -105.0 } else { 105.0 },
                if friendly { -245.0 } else { 245.0 },
            );
            for slot in 0..VEHICLES_PER_FORMATION {
                let position = deployment + center + formation_offset(formation, slot);
                units.push(LandUnit {
                    id: UnitId((units.len() + 1) as u32),
                    team,
                    formation: formation as u8,
                    artillery: false,
                    armored:false,
                    tank:false,
                    tank_ticks:0,
                    anti_tank:false,
                    position: position.to_array(),
                    heading,
                    turret_heading: heading,
                    speed: 0.0,
                    health: HEALTH,
                    ammo: AMMO,
                    reload: slot as f32 * 0.2,
                    hits: 0,
                });
            }
        }
        Self {
            units,
            projectiles: Vec::new(),
            elapsed_steps: 0,
            legacy_elapsed_seconds: None,
            outcome: None,
            selected: UnitId(1),
            destinations: [None; FORMATION_COUNT],
            idle_steps: 0,
        }
    }

    pub fn selected_unit(&self) -> Option<&LandUnit> {
        self.units
            .iter()
            .find(|unit| unit.id == self.selected && unit.health > 0)
    }

    pub fn selected_ammunition(&self) -> Option<(UnitId, u8)> {
        self.selected_unit().and_then(|unit| (unit.ammo > 0).then_some((unit.id, unit.ammo)))
    }

    pub fn select_next(&mut self) {
        let available = |unit: &&LandUnit| unit.team == LandTeam::Friendly && unit.health > 0;
        let next = self
            .units
            .iter()
            .filter(available)
            .find(|unit| unit.id.0 > self.selected.0)
            .or_else(|| self.units.iter().find(available));
        if let Some(unit) = next {
            self.selected = unit.id;
        }
    }

    pub fn order_selected_formation(&mut self, at: [f32; 2]) {
        if self.outcome.is_some() || !in_region(at) {
            return;
        }
        if let Some(formation) = self.selected_unit().map(|unit| unit.formation as usize) {
            self.destinations[formation] = Some(at);
        }
    }

    /// Fill unassigned game formations. A player-issued destination takes precedence.
    pub(crate) fn assign_objective(&mut self, team: LandTeam, at: [f32; 2], manual: bool) {
        if self.outcome.is_some() || !in_region(at) { return; }
        let selected = self.selected_unit().filter(|_| manual).map(|u| usize::from(u.formation));
        for (i, destination) in self.destinations.iter_mut().enumerate() {
            if formation_team(i) == team && destination.is_none() && Some(i) != selected { *destination = Some(at); }
        }
    }

    pub fn elapsed_steps(&self) -> u64 { self.elapsed_steps }

    pub fn elapsed_seconds(&self) -> f64 { self.elapsed_steps as f64 / f64::from(STEPS_PER_SECOND) }

    pub(crate) fn restore_elapsed_steps(&mut self) -> bool {
        if let Some(seconds) = self.legacy_elapsed_seconds.take() {
            if !seconds.is_finite() || seconds < 0.0 || self.elapsed_steps != 0 { return false; }
            // Early native saves used a float timer. Keep at least the known idle steps.
            self.elapsed_steps = (f64::from(seconds) * f64::from(STEPS_PER_SECOND)).round() as u64;
            self.elapsed_steps = self.elapsed_steps.max(u64::from(self.idle_steps));
        }
        self.validate()
    }

    #[cfg(test)]
    pub(crate) fn advance_steps(
        &mut self, steps: u64, terrain: &BattlefieldTerrain, controls: LandBattleControls,
    ) -> LandBattleControls {
        self.advance_reporting(steps, terrain, controls, [LandCombatModifiers::default(); 2], |_| {})
    }

    pub(crate) fn advance_reporting(
        &mut self,
        steps: u64,
        terrain: &BattlefieldTerrain,
        mut controls: LandBattleControls,
        modifiers: [LandCombatModifiers; 2],
        mut activity: impl FnMut(LandBattleActivity),
    ) -> LandBattleControls {
        let fire_source = controls.fire_once.then(|| self.selected_ammunition()).flatten();
        for _ in 0..steps {
            if self.outcome.is_some() { break; }
            self.elapsed_steps += 1;
            self.step(terrain, controls, modifiers, &mut activity);
            if controls.fire_once && (fire_source.is_none() || fire_source != self.selected_ammunition()) {
                controls.fire_once = false;
            }
        }
        controls
    }

    pub fn conclude(&mut self) {
        if self.outcome.is_none() {
            self.finish(LandBattleOutcome::Disengaged);
        }
    }

    pub fn report(&self, team: LandTeam) -> LandForceReport {
        let mut report = LandForceReport::default();
        for unit in self.units.iter().filter(|unit| unit.team == team) {
            if unit.health > 0 {
                report.operational += 1;
                report.ammunition += u32::from(unit.ammo);
            } else {
                report.destroyed += 1;
            }
            report.shots += u32::from(AMMO - unit.ammo);
            report.hits += u32::from(unit.hits);
        }
        report
    }

    pub fn validate(&self) -> bool {
        self.units.len() == UNIT_COUNT
            && (1..=UNIT_COUNT as u32 / 2).contains(&self.selected.0)
            && self.idle_steps <= IDLE_DISENGAGEMENT_STEPS
            && (self.idle_steps < IDLE_DISENGAGEMENT_STEPS || self.outcome.is_some())
            && u64::from(self.idle_steps) <= self.elapsed_steps
            && self.destinations.iter().flatten().copied().all(in_region)
            && self.units.iter().enumerate().all(|(index, unit)| {
                let formation = index / VEHICLES_PER_FORMATION;
                unit.id == UnitId((index + 1) as u32)
                    && unit.formation as usize == formation
                    && unit.team == formation_team(formation)
                    && !(unit.artillery && (unit.armored || unit.anti_tank) || unit.armored && unit.anti_tank)
                    && (!unit.tank || unit.armored && !self.units[..index].iter().any(|u|u.team==unit.team && u.tank))
                    && (unit.tank_ticks==0 || unit.tank && unit.tank_ticks<=20*STEPS_PER_SECOND)
                    && in_region(unit.position)
                    && unit.heading.is_finite()
                    && unit.turret_heading.is_finite()
                    && (-REVERSE_SPEED * 1.5..=FORWARD_SPEED * 1.5).contains(&unit.speed)
                    && unit.health <= HEALTH
                    && unit.ammo <= AMMO
                    && unit.hits <= AMMO - unit.ammo
                    && (0.0..=FIRE_INTERVAL).contains(&unit.reload)
                    && (unit.health > 0 || unit.speed == 0.0)
            })
            && self.projectiles.len() <= UNIT_COUNT * usize::from(AMMO)
            && self.projectiles.iter().all(|shot| {
                self.units
                    .iter()
                    .any(|unit| unit.id == shot.source && unit.team == shot.team)
                    && in_region([shot.position[0], shot.position[2]])
                    && shot.position[1].is_finite()
                    && in_region([shot.previous_position[0], shot.previous_position[2]])
                    && shot.previous_position[1].is_finite()
                    && (SHOT_SPEED - 0.1..=SHOT_SPEED + 0.1)
                        .contains(&Vec3::from_array(shot.velocity).length())
                    && (0.0..=SHOT_DURATION).contains(&shot.remaining)
                    && (shot.burst_role.is_none() || shot.burst_target.is_some())
                    && (shot.burst_role!=Some(BurstRole::Tank) || self.units.iter().any(|u|u.id==shot.source && u.tank))
                    && shot.burst_target.is_none_or(|id|
                        self.units.iter().any(|u|u.id==id && u.team!=shot.team)
                        && self.units.iter().any(|u|u.id==shot.source && !u.artillery
                            && u.ammo<=AMMO-(if matches!(shot.burst_role,Some(BurstRole::Rocket|BurstRole::Assault)){1}else{2})))
                    && shot.correction.as_ref().is_none_or(|c| {
                        (1..=STEPS_PER_SECOND).contains(&c.ticks) && c.observer != shot.source
                            && self.units.iter().any(|u| u.id == c.observer && u.team == shot.team && !u.artillery)
                            && self.units.iter().any(|u| u.id == c.target && u.team != shot.team)
                    })
            })
            && self.outcome.is_none_or(|outcome| {
                let friendly = self.report(LandTeam::Friendly);
                let opposing = self.report(LandTeam::Opposing);
                self.projectiles.is_empty() && match outcome {
                        LandBattleOutcome::FriendlyVictory => {
                            friendly.operational > 0 && opposing.operational == 0
                        }
                        LandBattleOutcome::OpposingVictory => {
                            friendly.operational == 0 && opposing.operational > 0
                        }
                        LandBattleOutcome::Disengaged => true,
                        LandBattleOutcome::Draw => {
                            (friendly.operational == 0 && opposing.operational == 0)
                                || (friendly.ammunition == 0 && opposing.ammunition == 0)
                        }
                    }
            })
    }

    fn finish(&mut self, outcome: LandBattleOutcome) {
        self.outcome = Some(outcome);
        self.projectiles.clear();
        for unit in &mut self.units {
            unit.speed = 0.0;
        }
    }

    fn step(
        &mut self, terrain: &BattlefieldTerrain, controls: LandBattleControls,
        modifiers: [LandCombatModifiers; 2],
        activity: &mut impl FnMut(LandBattleActivity),
    ) {
        let mut modifiers = modifiers;
        let mut orders = [UnitOrder::default(); UNIT_COUNT];
        for (index, unit) in self
            .units
            .iter()
            .enumerate()
            .filter(|(_, unit)| unit.health > 0)
        {
            orders[index] = self.unit_order(index, unit, terrain, controls, modifiers[unit.team.index()]);
        }
        let mut moved = false;
        for (index, order) in orders.into_iter().enumerate() {
            if self.units[index].health == 0 {
                continue;
            }
            let team = self.units[index].team;
            self.units[index].tank_ticks=self.units[index].tank_ticks.saturating_sub(1);
            if self.move_unit(index, order, terrain, modifiers[team.index()]) {
                let unit=&mut self.units[index];
                let duty=&mut modifiers[team.index()].defense;
                if unit.tank && duty.model==TankModel::Light && duty.tanks>0 && unit.tank_ticks==0 {
                    duty.tanks-=1;
                    unit.tank_ticks=20*STEPS_PER_SECOND;
                    activity(LandBattleActivity::Tank(team));
                }
                moved = true;
                let leaving_gun=self.units[index].anti_tank && modifiers[team.index()].defense.guns>0;
                self.units[index].anti_tank=false;
                // Infantry may advance while the supporting battery remains in place.
                if modifiers[team.index()].defense.sheltered > 0 || leaving_gun {
                    modifiers[team.index()].defense.sheltered = 0;
                    modifiers[team.index()].defense.guns=0;
                    modifiers[team.index()].defense.rocket=false;
                    activity(LandBattleActivity::LeftPost(team));
                }
            }
            if self.fire(index, order, terrain) {
                let opponent=modifiers[1-team.index()].defense;
                let support=&mut modifiers[team.index()].defense;
                let source=&self.units[index];
                if (support.rounds>=2 || support.packet && support.rounds>0) && source.ammo>0 && !source.artillery {
                    if let Some(target)=order.aim.and_then(|aim|self.units.iter().find(|u|
                        u.team!=team && u.health>0 && Vec2::from_array(u.position).distance(aim)<=BODY_RADIUS)) {
                        let distance=Vec2::from_array(source.position).distance(Vec2::from_array(target.position));
                        let mut crew=*support;
                        crew.packet &= !source.armored && !source.anti_tank && !source.tank
                            && !target.artillery && distance<=ENGAGE_DISTANCE*0.75;
                        // Only the first line element can use its opening shot.
                        // Its magazine persists across saves and cannot reset.
                        if crew.semi>0 && (source.ammo!=AMMO-1 || !self.units.iter()
                            .find(|u|u.team==team && !u.artillery && !u.armored && !u.anti_tank && !u.tank)
                            .is_some_and(|u|u.id==source.id)){crew.semi=0;}
                        if crew.model==TankModel::Medium && !terrain.parcel_at(f64::from(source.position[0]),f64::from(source.position[1]))
                            .is_some_and(|p|p.ground==crate::battlefield_terrain::GameGround::Street) {crew.medium_road=None;}
                        crew.rocket &= !source.armored && !target.artillery;
                        crew.guns=crew.guns.min(u64::from(source.anti_tank));
                        crew.tanks=crew.tanks.min(u64::from(source.tank));
                        if crew.model==TankModel::Howitzer && target.artillery {crew.tanks=0;}
                        let armor=if !target.artillery && (opponent.armor_target==BASIS_POINTS
                            || target.armored && opponent.armor_target>0) {BASIS_POINTS} else {0};
                        if let Some((role,_))=crew.burst(support.strength,source.speed>0.,
                            distance<=ENGAGE_DISTANCE/2.,formation_terrain(terrain,target.position),armor,0,
                            opponent.sheltered>0 && !target.artillery)
                            .filter(|(role,_)|distance<=ENGAGE_DISTANCE && (support.rounds>=2 || *role==BurstRole::Assault)) {
                            let shot=self.projectiles.last_mut().unwrap();
                            shot.burst_target=Some(target.id);
                            shot.burst_role=Some(role);
                            if role==BurstRole::Assault {
                                support.packet=false;
                                activity(LandBattleActivity::Assault(team));
                            }else if role==BurstRole::Rocket {
                                support.rocket=false;
                                activity(LandBattleActivity::Rocket(team));
                            }else{
                                self.units[index].ammo-=1;
                                support.rounds-=1;
                                activity(LandBattleActivity::Burst(team));
                            }
                            if role==BurstRole::Tank {
                                support.tanks-=1;
                                if support.model==TankModel::Infantry {self.units[index].tank_ticks=5*STEPS_PER_SECOND;}
                                if support.model==TankModel::Medium && crew.medium_road.is_some() && self.units[index].speed>0. {
                                    self.units[index].tank_ticks=5*STEPS_PER_SECOND;
                                }
                                activity(LandBattleActivity::Tank(team));
                            }
                        }
                    }
                }
                if modifiers[team.index()].defense.spotting {
                    if let Some(aim) = order.aim {
                        let source = &self.units[index];
                        if let Some(target) = self.units.iter().find(|u| u.team != team && u.health > 0
                            && Vec2::from_array(u.position).distance(aim) <= BODY_RADIUS) {
                            if let Some(observer) = self.units.iter().find(|u| forward_view(terrain, source, u, target)) {
                                self.projectiles.last_mut().unwrap().correction = Some(Correction {
                                    observer: observer.id, target: target.id, ticks: STEPS_PER_SECOND,
                                });
                            }
                        }
                    }
                }
                activity(LandBattleActivity::Fired(self.units[index].position));
            }
        }
        self.idle_steps = if moved || !self.projectiles.is_empty() {
            0
        } else {
            self.idle_steps + 1
        };
        self.update_projectiles(terrain, modifiers, activity);
        if self.selected_unit().is_none() {
            self.select_next();
        }
        let friendly = self.report(LandTeam::Friendly);
        let opposing = self.report(LandTeam::Opposing);
        if self.projectiles.is_empty() {
            match (friendly.operational, opposing.operational) {
                (0, 0) => self.finish(LandBattleOutcome::Draw),
                (_, 0) => self.finish(LandBattleOutcome::FriendlyVictory),
                (0, _) => self.finish(LandBattleOutcome::OpposingVictory),
                _ if friendly.ammunition == 0 && opposing.ammunition == 0 => {
                    self.finish(LandBattleOutcome::Draw)
                }
                _ if self.idle_steps >= IDLE_DISENGAGEMENT_STEPS => {
                    self.finish(LandBattleOutcome::Disengaged)
                }
                _ => {}
            }
        }
    }

    fn unit_order(
        &self,
        index: usize,
        unit: &LandUnit,
        terrain: &BattlefieldTerrain,
        controls: LandBattleControls,
        modifiers: LandCombatModifiers,
    ) -> UnitOrder {
        let position = Vec2::from_array(unit.position);
        let formation = unit.formation as usize;
        let mut offset = formation_offset(formation, index % VEHICLES_PER_FORMATION);
        if modifiers.defense.dispersed > 0 && !unit.artillery {
            let frontage = modifiers.defense.frontage(formation_terrain(terrain, unit.position));
            offset.x *= 1. + frontage as f32 / BASIS_POINTS as f32;
        }
        let ordered = self.destinations[formation].map(|point| {
            let [west, south, east, north] = REGION_BOUNDS.map(|edge| edge as f32);
            (Vec2::from_array(point) + offset).clamp(Vec2::new(west, south), Vec2::new(east, north))
        });
        if controls.manual && unit.id == self.selected {
            let aim = controls
                .aim
                .filter(|point| in_region(*point))
                .map(Vec2::from_array);
            let aim_heading = aim
                .filter(|point| point.distance_squared(position) > 0.25)
                .map(|point| bearing(point - position))
                .or_else(|| {
                    Some(unit.turret_heading + axis(controls.turret) * TURRET_TURN_RATE * STEP
                        * modifiers.observation_factor())
                });
            let mut order = if axis(controls.throttle) != 0.0 || axis(controls.turn) != 0.0 {
                UnitOrder {
                    throttle: axis(controls.throttle),
                    turn: axis(controls.turn),
                    ..Default::default()
                }
            } else {
                ordered.map_or_else(UnitOrder::default, |point| drive_toward(unit, point))
            };
            order.aim_heading = aim_heading;
            order.aim = aim;
            order.fire = controls.fire_held || controls.fire_once;
            return order;
        }

        // Keep the rearmost flank marker of a complete five-slot formation
        // out of the opening volleys. It is still a live, hittable unit.
        // A lost or exhausted forward marker releases this element. Orders
        // and manual fire override the hold, without restoring spent shots.
        if modifiers.defense.reserve>0 && modifiers.defense.sheltered>0 && ordered.is_none()
            && index%VEHICLES_PER_FORMATION==VEHICLES_PER_FORMATION-1
            && !unit.artillery && unit.ammo==AMMO && unit.speed==0.
            && self.units[index+1-VEHICLES_PER_FORMATION..index].iter().all(|front|
                front.health>0 && front.ammo>0 && front.speed==0.) {
            return UnitOrder::default();
        }
        let emplaced=unit.anti_tank && modifiers.defense.guns>0 && ordered.is_none();
        let mounted=unit.tank && modifiers.defense.tanks>0 && ordered.is_none();
        let armor=(emplaced || mounted && modifiers.defense.model==TankModel::Destroyer)
            && self.units.iter().any(|u|u.team!=unit.team && u.health>0 && u.armored);
        let infantry=mounted && modifiers.defense.model==TankModel::Howitzer
            && self.units.iter().any(|u|u.team!=unit.team && u.health>0 && !u.armored && !u.artillery);
        let target = self
            .units
            .iter()
            .filter(|other| other.team != unit.team && other.health > 0 && (!armor || other.armored)
                && (!infantry || !other.armored && !other.artillery))
            .map(|other| Vec2::from_array(other.position))
            .min_by(|left, right| {
                left.distance_squared(position)
                    .total_cmp(&right.distance_squared(position))
            });
        let Some(target) = target else {
            return ordered.map_or_else(UnitOrder::default, |point| drive_toward(unit, point));
        };
        let patrol=unit.tank && unit.tank_ticks>0 && modifiers.defense.model==TankModel::Light;
        let range = ENGAGE_DISTANCE * modifiers.observation_factor()*if patrol {1.2}else{1.};
        let visible = position.distance_squared(target) < range * range
            && clear_shot(terrain, position, target);
        let destination = ordered.or_else(|| (!visible && !emplaced && modifiers.defense.sheltered == 0).then_some(target + offset));
        let mut order =
            destination.map_or_else(UnitOrder::default, |point| drive_toward(unit, point));
        order.aim_heading = Some(bearing(target - position));
        order.aim = Some(target);
        order.fire = visible;
        order
    }

    fn move_unit(&mut self, index: usize, order: UnitOrder, terrain: &BattlefieldTerrain, modifiers: LandCombatModifiers) -> bool {
        let unit = &self.units[index];
        let position = Vec2::from_array(unit.position);
        let heading = wrap(unit.heading + order.turn * BODY_TURN_RATE * STEP);
        let maximum = if order.throttle < 0.0 {
            REVERSE_SPEED
        } else {
            FORWARD_SPEED
        };
        let pace=if !unit.tank {1.} else {match modifiers.defense.model {
            TankModel::Light if unit.tank_ticks>0 || modifiers.defense.tanks>0=>{
                let mud=modifiers.defense.wet_approach && terrain.parcel_at(f64::from(position.x),f64::from(position.y))
                    .is_some_and(|p|p.ground==crate::battlefield_terrain::GameGround::Open && !p.provides_cover());
                if mud {0.5} else {1.35}
            }
            TankModel::Infantry=>0.65,
            TankModel::Heavy=>0.45,
            TankModel::Medium if unit.tank_ticks>0 && modifiers.defense.medium_road.is_some()
                && terrain.parcel_at(f64::from(position.x),f64::from(position.y))
                    .is_some_and(|p|p.ground==crate::battlefield_terrain::GameGround::Street)=>1.15,
            _=>1.,
        }};
        let target_speed = order.throttle * maximum * pace * modifiers.mobility_bp(formation_terrain(terrain, unit.position)) as f32 / 10_000.;
        let speed = approach(unit.speed, target_speed, 7.0 * STEP);
        let next = position + direction(heading) * speed * STEP;
        let ground_clear = terrain.is_passable(f64::from(next.x), f64::from(next.y))
            && height(terrain, position)
                .zip(height(terrain, next))
                .is_some_and(|(from, to)| {
                    (to - from).abs() <= (next - position).length() * 0.75 + 0.12
                });
        let body_clear = self.units.iter().enumerate().all(|(other_index, other)| {
            if other_index == index {
                return true;
            }
            let obstacle = Vec2::from_array(other.position);
            let distance = next.distance_squared(obstacle);
            distance >= (2.0 * BODY_RADIUS).powi(2)
                || distance >= position.distance_squared(obstacle)
        });
        let unit = &mut self.units[index];
        unit.heading = heading;
        unit.reload = (unit.reload - STEP * modifiers.command_factor()).max(0.0);
        if ground_clear && body_clear {
            unit.position = next.to_array();
            unit.speed = speed;
        } else {
            unit.speed = 0.0;
        }
        if let Some(aim) = order.aim_heading {
            let tracking_step = TURRET_TURN_RATE * STEP * modifiers.observation_factor();
            let turn = wrap(aim - unit.turret_heading).clamp(-tracking_step, tracking_step);
            unit.turret_heading = wrap(unit.turret_heading + turn);
        }
        unit.position != position.to_array()
    }

    fn fire(&mut self, index: usize, order: UnitOrder, terrain: &BattlefieldTerrain) -> bool {
        let unit = &mut self.units[index];
        if !order.fire || unit.ammo == 0 || unit.reload > 0.0 {
            return false;
        }
        if order
            .aim_heading
            .is_some_and(|aim| wrap(aim - unit.turret_heading).abs() > 0.025)
        {
            return false;
        }
        let position = Vec2::from_array(unit.position);
        let Some(y) = height(terrain, position) else {
            return false;
        };
        let horizontal = direction(unit.turret_heading);
        let slope = order
            .aim
            .and_then(|target| height(terrain, target).map(|target_y| (target, target_y)))
            .map_or(0.0, |(target, target_y)| {
                (target_y - y) / (target - position).length().max(3.0)
            });
        let velocity = Vec3::new(horizontal.x, slope, horizontal.y).normalize() * SHOT_SPEED;
        let origin = [position.x, y + AIM_HEIGHT, position.y];
        unit.ammo -= 1;
        unit.reload = FIRE_INTERVAL;
        self.projectiles.push(LandProjectile {
            position: origin,
            previous_position: origin,
            team: unit.team,
            source: unit.id,
            velocity: velocity.to_array(),
            remaining: SHOT_DURATION,
            correction: None,
            burst_target: None,
            burst_role: None,
        });
        true
    }

    fn update_projectiles(
        &mut self, terrain: &BattlefieldTerrain, modifiers: [LandCombatModifiers; 2],
        activity: &mut impl FnMut(LandBattleActivity),
    ) {
        let landing=self.elapsed_steps<=u64::from(20*STEPS_PER_SECOND);
        let units = &mut self.units;
        // World strength already includes all earlier ticks. Correct only
        // for additional casualties inside this simultaneous projectile pass.
        let mut live = [0_u64; 2];
        for unit in units.iter().filter(|u| u.health > 0) { live[unit.team.index()] += 1; }
        let entering = live;
        self.projectiles.retain_mut(|shot| {
            let shooter = shot.source.0 as usize - 1;
            if let Some(c) = shot.correction.as_mut() {
                let observer = &units[c.observer.0 as usize - 1];
                let target = &units[c.target.0 as usize - 1];
                if !modifiers[shot.team.index()].defense.spotting || target.health == 0 {
                    c.ticks = 0;
                } else if forward_view(terrain, &units[shooter], observer, target) {
                    c.ticks = STEPS_PER_SECOND;
                } else {
                    c.ticks = c.ticks.saturating_sub(1);
                }
                if c.ticks == 0 { shot.correction = None; }
            }
            let from = Vec3::from_array(shot.position);
            let to = from + Vec3::from_array(shot.velocity) * STEP;
            let obstruction = terrain_intersection(terrain, from, to, 2.0).unwrap_or(1.1);
            let target = units
                .iter()
                .enumerate()
                .filter(|(_, unit)| unit.id != shot.source && unit.health > 0)
                .filter_map(|(index, unit)| {
                    let position = Vec2::from_array(unit.position);
                    let flat = Vec2::new(from.x, from.z);
                    if flat.distance_squared(position) > (SHOT_SPEED * STEP + BODY_RADIUS).powi(2) {
                        return None;
                    }
                    let y = height(terrain, position)? + AIM_HEIGHT;
                    let center = Vec3::new(position.x, y, position.y);
                    segment_body(from, to, center)
                        .filter(|hit| *hit < obstruction)
                        .map(|hit| (index, hit))
                })
                .min_by(|left, right| left.1.total_cmp(&right.1));
            if let Some((index, impact)) = target {
                let point = from.lerp(to, impact);
                activity(LandBattleActivity::Impact([point.x, point.z], shot.source.0.checked_sub(1).and_then(|i| units.get(i as usize)).is_some_and(|unit| unit.artillery)));
                if units[index].team != shot.team {
                    let shooter = shot.source.0 as usize - 1;
                    let mut defender = modifiers[units[index].team.index()];
                    let victim=&units[index];
                    let hunter=shot.burst_role==Some(BurstRole::Tank) && shot.burst_target==Some(victim.id)
                        && modifiers[shot.team.index()].defense.model==TankModel::Destroyer && victim.armored;
                    if victim.tank && defender.defense.model==TankModel::Medium && defender.defense.medium_road.is_some()
                        && !hunter
                        && victim.tank_ticks>0 && victim.speed>0. && terrain.parcel_at(f64::from(victim.position[0]),f64::from(victim.position[1]))
                            .is_some_and(|p|p.ground==crate::battlefield_terrain::GameGround::Street)
                        && !matches!(shot.burst_role,Some(BurstRole::Gun|BurstRole::Launcher|BurstRole::AntiArmor)) {
                        defender.protection+=2500;
                    }
                    if defender.defense.model==TankModel::Infantry && !victim.armored && !victim.artillery
                        && victim.speed!=0. && units.iter().any(|cover|cover.team==victim.team && cover.tank
                            && cover.health>0 && cover.tank_ticks>0
                            && Vec2::from_array(cover.position).distance(Vec2::from_array(victim.position))<=20.
                            && Vec2::from_array(cover.position).distance(Vec2::from_array(units[shooter].position))
                                <Vec2::from_array(victim.position).distance(Vec2::from_array(units[shooter].position))) {
                        defender.protection+=2500;
                    }
                    if !units[index].artillery && defender.defense != FieldDefense::default() {
                        let terrain = formation_terrain(terrain, units[index].position);
                        let concentration = if units[shooter].artillery { BASIS_POINTS }
                            else { modifiers[shot.team.index()].ordinary_fire().artillery };
                        defender.protection += defender.defense.cover(terrain, concentration);
                    }
                    let mut attacker = modifiers[shot.team.index()].ordinary_fire();
                    let source = &units[shooter];
                    if (attacker.defense.teams > 0 || shot.burst_target.is_some() && attacker.defense.strength>0)
                        && !source.artillery && source.health > 0 {
                        let d = Vec2::from_array(source.position).distance(Vec2::from_array(units[index].position));
                        let side = shot.team.index();
                        let remaining = (u128::from(attacker.defense.strength) * u128::from(live[side]))
                            .div_ceil(u128::from(entering[side])) as u64;
                        if shot.burst_target==Some(units[index].id) && d<=ENGAGE_DISTANCE {
                            attacker.defense.guns=attacker.defense.guns.min(u64::from(source.anti_tank));
                            // A shell paid for at launch can land after the last fill runs dry.
                            attacker.defense.tanks=u64::from(source.tank && shot.burst_role==Some(BurstRole::Tank));
                            if attacker.defense.model==TankModel::Medium && source.tank_ticks==0 {attacker.defense.medium_road=None;}
                            attacker.defense.rocket=shot.burst_role==Some(BurstRole::Rocket);
                            attacker.defense.packet=shot.burst_role==Some(BurstRole::Assault) && d<=ENGAGE_DISTANCE*0.75;
                            if shot.burst_role!=Some(BurstRole::Semi){attacker.defense.semi=0;}
                            let armor=if !units[index].artillery && (defender.defense.armor_target==BASIS_POINTS
                                || units[index].armored && defender.defense.armor_target>0) {
                                BASIS_POINTS
                            } else {0};
                            if let Some((role,power))=attacker.defense.burst(remaining,source.speed>0.,
                                d<=ENGAGE_DISTANCE/2.,formation_terrain(terrain,units[index].position),armor,defender.protection,
                                defender.defense.sheltered>0 && !units[index].artillery) {
                                if shot.burst_role.map_or(matches!(role,BurstRole::Advance|BurstRole::Close),|paid|paid==role) {
                                    attacker.service_firepower+=power;
                                }
                            }
                        }
                        let observed = shot.correction.as_ref().filter(|c| c.target == units[index].id);
                        let fresh = observed.map_or(0, |c| u64::from(c.ticks) * BASIS_POINTS / u64::from(STEPS_PER_SECOND));
                        let assault = observed.is_some_and(|c| {
                            let u = &units[c.observer.0 as usize - 1];
                            let to = Vec2::from_array(units[index].position) - Vec2::from_array(u.position);
                            to.dot(direction(u.heading)) * u.speed > 0.
                        });
                        attacker.service_firepower += attacker.defense.support_delta(
                            remaining, source.speed == 0., d <= ENGAGE_DISTANCE / 2.,
                            formation_terrain(terrain, units[index].position), defender.defense.sheltered > 0, fresh, assault);
                    }
                    let mut damage = attacker
                        .on_terrain(formation_terrain(terrain, units[shooter].position))
                        .hit_damage(defender, units[shooter].hits);
                    if units[index].tank && defender.defense.model==TankModel::Light && shot.burst_target==Some(units[index].id)
                        && (hunter || matches!(shot.burst_role,Some(BurstRole::Gun|BurstRole::AntiArmor|BurstRole::Launcher))) {
                        damage=damage.saturating_add(damage/2);
                    }
                    let target = &mut units[index];
                    // Only the carrier piece on initial contact can shelter
                    // its final load. An earlier hit or dismount ends cover.
                    if landing && target.tank && target.health==HEALTH && target.ammo==AMMO && defender.defense.carried>0
                        && defender.defense.model==TankModel::Carrier && !hunter {
                        let crew=defender.defense.carried.min(10);
                        damage=damage.saturating_sub((u64::from(damage)*crew/(2*(crew+6))) as u8);
                    }
                    target.health = target.health.saturating_sub(damage);
                    if target.health == 0 {
                        if target.tank {activity(LandBattleActivity::TankLost(target.team,target.position));}
                        live[target.team.index()] -= 1;
                        target.speed = 0.0;
                    }
                    units[shooter].hits += 1;
                }
                return false;
            }
            if obstruction <= 1.0 {
                let point = from.lerp(to, obstruction);
                activity(LandBattleActivity::Impact([point.x, point.z], shot.source.0.checked_sub(1).and_then(|i| units.get(i as usize)).is_some_and(|unit| unit.artillery)));
            }
            shot.previous_position = shot.position;
            shot.position = to.to_array();
            shot.remaining -= STEP;
            obstruction > 1.0 && shot.remaining > 0.0
        });
    }
}

pub(crate) fn formation_terrain(terrain: &BattlefieldTerrain, [x,z]: [f32;2]) -> FormationTerrain {
    use crate::battlefield_terrain::{BuildingState, GameGround};
    if terrain.parcel_at(f64::from(x),f64::from(z)).is_some_and(|p|
        p.ground == GameGround::Street || matches!(p.building, BuildingState::Standing | BuildingState::Damaged)) {
        return FormationTerrain::Urban;
    }
    let height = |a,b| terrain.sample(a,b).map(|s| s.height_m);
    if let Some(h) = height(f64::from(x),f64::from(z)) {
        if [(100.,0.),(-100.,0.),(0.,100.),(0.,-100.)].into_iter().any(|(dx,dz)|
            height(f64::from(x)+dx,f64::from(z)+dz).is_some_and(|n| (n-h).abs()>15.)) { return FormationTerrain::Rough; }
    }
    FormationTerrain::Open
}

fn formation_team(index: usize) -> LandTeam {
    if index < FORMATION_COUNT / 2 {
        LandTeam::Friendly
    } else {
        LandTeam::Opposing
    }
}

fn formation_offset(formation: usize, slot: usize) -> Vec2 {
    let flank = slot as i32 - (VEHICLES_PER_FORMATION / 2) as i32;
    let direction = if formation_team(formation) == LandTeam::Friendly {
        -1.0
    } else {
        1.0
    };
    Vec2::new(flank as f32 * 14.0, flank.abs() as f32 * 9.0 * direction)
}

fn drive_toward(unit: &LandUnit, target: Vec2) -> UnitOrder {
    let delta = target - Vec2::from_array(unit.position);
    let distance = delta.length();
    if distance < 3.0 {
        return UnitOrder::default();
    }
    let error = wrap(bearing(delta) - unit.heading);
    UnitOrder {
        throttle: error.cos().max(0.0) * (distance / 16.0).min(1.0),
        turn: (error * 1.7).clamp(-1.0, 1.0),
        ..Default::default()
    }
}

fn height(terrain: &BattlefieldTerrain, at: Vec2) -> Option<f32> {
    terrain
        .sample(f64::from(at.x), f64::from(at.y))
        .map(|sample| sample.height_m as f32)
}

fn forward_view(terrain: &BattlefieldTerrain, source: &LandUnit, observer: &LandUnit, target: &LandUnit) -> bool {
    if source.id == observer.id || observer.artillery || observer.health == 0 ||
        observer.team != source.team || target.team == observer.team || target.health == 0 { return false; }
    let from = Vec2::from_array(observer.position);
    let to = Vec2::from_array(target.position);
    from.distance(to) <= ENGAGE_DISTANCE && from.distance_squared(to) < Vec2::from_array(source.position).distance_squared(to)
        && clear_shot(terrain, from, to)
}

fn clear_shot(terrain: &BattlefieldTerrain, from: Vec2, to: Vec2) -> bool {
    height(terrain, from)
        .zip(height(terrain, to))
        .is_some_and(|(a, b)| {
            terrain_intersection(
                terrain,
                Vec3::new(from.x, a + AIM_HEIGHT, from.y),
                Vec3::new(to.x, b + AIM_HEIGHT, to.y),
                7.0,
            )
            .is_none()
        })
}

fn terrain_intersection(
    terrain: &BattlefieldTerrain,
    from: Vec3,
    to: Vec3,
    spacing: f32,
) -> Option<f32> {
    let samples = ((to - from).length() / spacing).ceil().clamp(1.0, 128.0) as u32;
    (1..=samples).find_map(|sample| {
        let fraction = sample as f32 / samples as f32;
        let point = from.lerp(to, fraction);
        let ground = height(terrain, Vec2::new(point.x, point.z));
        ground
            .is_none_or(|elevation| point.y <= elevation)
            .then_some(fraction)
    })
}

fn segment_body(from: Vec3, to: Vec3, center: Vec3) -> Option<f32> {
    let scale = Vec3::new(BODY_RADIUS.recip(), 0.92, BODY_RADIUS.recip());
    let offset = (from - center) * scale;
    let delta = (to - from) * scale;
    let c = offset.length_squared() - 1.0;
    if c <= 0.0 {
        return Some(0.0);
    }
    let a = delta.length_squared();
    let b = offset.dot(delta);
    let discriminant = b * b - a * c;
    if discriminant < 0.0 || a <= 0.0 {
        return None;
    }
    let time = (-b - discriminant.sqrt()) / a;
    (0.0..=1.0).contains(&time).then_some(time)
}

fn in_region([x, z]: [f32; 2]) -> bool {
    let [west, south, east, north] = REGION_BOUNDS.map(|edge| edge as f32);
    (west..=east).contains(&x) && (south..=north).contains(&z)
}

fn bearing(delta: Vec2) -> f32 {
    delta.x.atan2(delta.y)
}

fn direction(heading: f32) -> Vec2 {
    Vec2::new(heading.sin(), heading.cos())
}

fn wrap(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn axis(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn approach(value: f32, target: f32, step: f32) -> f32 {
    value + (target - value).clamp(-step, step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn military_modifiers_change_detection_fire_timing_and_confirmed_damage() {
        let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap();
        let neutral = LandCombatModifiers::default();
        let observe = LandCombatModifiers { observation: 90, ..neutral };
        let protect = LandCombatModifiers { protection: 115, ..neutral };
        let command = LandCombatModifiers { communications: 150, ..neutral };
        let depleted = LandCombatModifiers { readiness: 6_000, ..neutral };
        let shots = |distance, reload, attacker| {
            let mut battle = LandBattle::new([0., 0.]);
            for unit in &mut battle.units { unit.health = 0; }
            battle.units[0].health = HEALTH;
            battle.units[0].position = [0., 0.];
            battle.units[0].reload = reload;
            let enemy = &mut battle.units[UNIT_COUNT / 2];
            enemy.health = HEALTH;
            enemy.position = [0., distance];
            battle.advance_reporting(1, &terrain, Default::default(), [attacker, neutral], |_| {});
            battle.report(LandTeam::Friendly).shots
        };
        assert_eq!(shots(312., 0., neutral), 0);
        assert_eq!(shots(312., 0., observe), 1);
        assert_eq!(shots(30., STEP * 1.01, neutral), 0);
        assert_eq!(shots(30., STEP * 1.01, command), 1);
        assert_eq!(shots(30., STEP * 0.9, depleted), 0);
        let volley = |attacker: LandCombatModifiers, defender| -> u16 {
            (0..AMMO).map(|n| u16::from(attacker.hit_damage(defender, n))).sum()
        };
        assert_eq!(volley(neutral, neutral), 360);
        assert_eq!(volley(observe, neutral), 363);
        assert_eq!(volley(neutral, protect), 356);
        assert_eq!(volley(depleted, neutral), 216);
    }

    fn battle_with_projectile() -> (LandBattle, BattlefieldTerrain) {
        let terrain =
            BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap();
        let mut battle = LandBattle::new([0., 0.]);
        battle.units[0].position = [0., 0.];
        battle.fire(0, UnitOrder { fire: true, ..Default::default() }, &terrain);
        assert_eq!(battle.projectiles.len(), 1);
        (battle, terrain)
    }

    #[test]
    fn tech_service_issued_share_changes_projectile_damage_only() {
        let hit = |service_firepower| {
            let (mut battle, terrain) = battle_with_projectile();
            battle.units[UNIT_COUNT / 2].position = [0., 8.];
            let attacker = LandCombatModifiers { service_firepower, ..Default::default() };
            battle.update_projectiles(&terrain, [attacker, LandCombatModifiers::default()], &mut |_| {});
            assert_eq!(battle.units[0].hits, 1);
            HEALTH - battle.units[UNIT_COUNT / 2].health
        };
        assert_eq!(hit(0), HIT_DAMAGE);
        assert!(hit(0) < hit(500) && hit(500) < hit(1_000));
    }

    #[test]
    fn projectile_hits_friendly_without_damage() {
        let (mut battle, terrain) = battle_with_projectile();
        battle.units[1].position = [0., 3.];

        battle.update_projectiles(&terrain, [LandCombatModifiers::default(); 2], &mut |_| {});

        assert_eq!(battle.units[1].health, HEALTH);
        assert_eq!(battle.units[0].hits, 0);
        assert!(battle.projectiles.is_empty());
    }

    #[test]
    fn friendly_vehicle_shields_enemy_from_projectile() {
        let (mut battle, terrain) = battle_with_projectile();
        battle.units[1].position = [0., 3.];
        battle.units[UNIT_COUNT / 2].position = [0., 8.];

        battle.update_projectiles(&terrain, [LandCombatModifiers::default(); 2], &mut |_| {});

        assert_eq!(battle.units[1].health, HEALTH);
        assert_eq!(battle.units[UNIT_COUNT / 2].health, HEALTH);
        assert_eq!(battle.units[0].hits, 0);
        assert!(battle.projectiles.is_empty());
    }

    #[test]
    fn projectile_damages_unshielded_enemy() {
        let (mut battle, terrain) = battle_with_projectile();
        battle.units[UNIT_COUNT / 2].position = [0., 8.];

        let mut impacts = Vec::new();
        battle.update_projectiles(&terrain, [LandCombatModifiers::default(); 2], &mut |event| {
            if let LandBattleActivity::Impact(point, _) = event { impacts.push(point); }
        });

        assert_eq!(battle.units[UNIT_COUNT / 2].health, HEALTH - HIT_DAMAGE);
        assert_eq!(battle.units[0].hits, 1);
        assert!(battle.projectiles.is_empty());
        assert_eq!(impacts.len(), 1);
        assert_eq!(impacts[0][0], 0.);
        assert!((5.0..7.25).contains(&impacts[0][1]));
    }

    #[test]
    fn single_fire_does_not_transfer_to_replacement_vehicle_in_a_batch() {
        let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap();
        let mut initial = LandBattle::new([0., 0.]);
        initial.units[0].health = HIT_DAMAGE;
        initial.units[1].reload = 0.;
        let source = &mut initial.units[UNIT_COUNT / 2];
        source.ammo -= 1;
        let source = source.id;
        let [x, z] = initial.units[0].position;
        let position = [x + 4., AIM_HEIGHT, z];
        initial.projectiles.push(LandProjectile {
            position,
            previous_position: position,
            team: LandTeam::Opposing,
            source,
            velocity: [-SHOT_SPEED, 0., 0.],
            remaining: SHOT_DURATION,
            correction: None,
            burst_target: None,
            burst_role: None,
        });
        let idle = LandBattleControls { manual: true, ..Default::default() };
        let pulse = LandBattleControls { fire_once: true, ..idle };
        let snapshot = |battle: &LandBattle| serde_json::to_vec(battle).unwrap();
        for (reload, fired) in [(0., 1), (STEP * 2., 0)] {
            let mut batched = initial.clone();
            batched.units[0].reload = reload;
            let mut split = batched.clone();
            batched.advance_steps(4, &terrain, pulse);
            split.advance_steps(1, &terrain, pulse);
            split.advance_steps(3, &terrain, idle);
            assert_eq!(batched.units[0].health, 0);
            assert_eq!(batched.units[0].ammo, AMMO - fired);
            assert_eq!(batched.selected, batched.units[1].id);
            assert_eq!(batched.units[1].ammo, AMMO);
            assert_eq!(snapshot(&batched), snapshot(&split));
        }

        let mut reloading = LandBattle::new([0., 0.]);
        reloading.units[0].reload = STEP * 2.5;
        let mut split = reloading.clone();
        reloading.advance_steps(4, &terrain, pulse);
        split.advance_steps(2, &terrain, pulse);
        assert_eq!(split.units[0].ammo, AMMO);
        split.advance_steps(1, &terrain, pulse);
        split.advance_steps(1, &terrain, idle);
        assert_eq!(reloading.units[0].ammo, AMMO - 1);
        assert_eq!(snapshot(&reloading), snapshot(&split));

        initial.advance_steps(4, &terrain, LandBattleControls { fire_held: true, ..pulse });
        assert_eq!(initial.units[1].ammo, AMMO - 1);
    }
}
