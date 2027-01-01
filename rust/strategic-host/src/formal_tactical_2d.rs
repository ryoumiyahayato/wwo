//! Deterministic, turn-based resolution of a formal army contact. Only entry
//! samples the terrain. Turns use integer game rules and never advance GameClock.
use super::{
    invalid, AdminStateTable, BattleControlChange, BattlefieldTerrain, ClockSnapshot, InitialWorld,
    LandBattle, LandBattleOutcome, LandTeam, MilitaryCell, WorldLandBattle, BASIS_POINTS,
};
use crate::{
    battlefield_terrain::{GameGround, GameParcel},
    formal_bootstrap::army::{ArmyComposition, ArmyCondition, ArmySupply},
    military_grid::GridTopology,
    land_battle::{BurstRole,FormationTerrain,TankModel},
};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
};

// Read-only inspection uses the same pre-rounding loss divisor, not
// a second set of defence rules or a new fort bonus.
pub(crate) fn cover_divisor(ground: GameParcel) -> u128 {
    if ground.provides_cover() { 2 } else { 1 }
}

const TEAMS: [LandTeam; 2] = [LandTeam::Friendly, LandTeam::Opposing];

fn index(team: LandTeam) -> usize {
    usize::from(team == LandTeam::Opposing)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridScale {
    Grid5x5,
    Grid25x25,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tile {
    cell: MilitaryCell,
    ground: GameParcel,
}

impl Tile {
    fn terrain(self, adjacent: Tile) -> FormationTerrain {
        if self.ground.ground == GameGround::Street || self.ground.provides_cover() {
            FormationTerrain::Urban
        } else if self.ground.elevation_dm.abs_diff(adjacent.ground.elevation_dm) > 150 {
            FormationTerrain::Rough
        } else {
            FormationTerrain::Open
        }
    }
}

/// Route both columns to the same one-kilometre objective. Expand outwards
/// in the grid's stable N/E/S/W order, skipping blocked and clipped cells.
/// The two entry points are the opposite reachable extremes of the board.
fn approaches(
    deployment: MilitaryCell,
    objective: MilitaryCell,
    terrain: &BattlefieldTerrain,
) -> io::Result<[Vec<Tile>; 2]> {
    let sample = |cell: MilitaryCell| {
        let [x, z] = deployment.region().local_at(cell.interior_point()?)?;
        let ground = terrain.parcel_at(f64::from(x), f64::from(z))?;
        ground.passable().then_some(Tile { cell, ground })
    };
    let target = sample(objective).ok_or_else(|| invalid("impassable tactical objective"))?;
    let mut paths = BTreeMap::from([(objective, (target, None))]);
    let mut queue = VecDeque::from([objective]);
    while let Some(cell) = queue.pop_front() {
        let neighbors = match cell.topology() {
            GridTopology::Legacy => cell.same_band_neighbors().map(|c| c.into_iter().collect()),
            GridTopology::EdgeV2 => cell.same_band_edge_neighbors(),
        };
        for next in neighbors.into_iter().flatten() {
            if !super::contains_objective(deployment, next) || paths.contains_key(&next) {
                continue;
            }
            if let Some(tile) = sample(next) {
                paths.insert(next, (tile, Some(cell)));
                queue.push_back(next);
            }
        }
    }
    let first = *paths.keys().next().unwrap();
    let last = *paths.keys().next_back().unwrap();
    Ok([first, last].map(|start| {
        std::iter::successors(Some(start), |cell| paths[cell].1).map(|cell| paths[&cell].0).collect()
    }))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticalForce {
    pub army_id: Option<String>,
    pub composition: ArmyComposition,
    pub strength: u64,
    pub morale: u8,
    pub ammunition_milli: i64,
    pub supplies_milli: BTreeMap<String, i64>,
    // The existing battle roster also limits the number of volleys.
    volleys: u32,
    wound_terms: (u64, u16),
    readiness_bp: u64,
    service_firepower: u64,
    defense: crate::land_battle::FieldDefense,
    rail: bool,
    cut_off: bool,
}

impl TacticalForce {
    fn ordinary_fire(&self)->crate::land_battle::LandCombatModifiers {
        let mut base=self.composition.modifiers(self.rail);
        base.defense=self.defense;
        base.ordinary_fire()
    }
    fn from_contact(state: &WorldLandBattle, world: &InitialWorld, team: LandTeam) -> io::Result<Self> {
        let roster = state.battle.report(team);
        let Some(id) = world.battle_army_id(team) else {
            // A vacant objective has no defending population or supplies.
            if team == LandTeam::Opposing && state.engagement.is_some() && roster.operational == 0 {
                return Ok(Self::default());
            }
            return Err(invalid("tactical contact requires an assigned army"));
        };
        let army = world.battle_army(team).ok_or_else(|| invalid("missing tactical army"))?;
        let composition = army.effective_composition();
        if composition.total() != Some(army.strength)
            || army.strength < roster.operational as u64
            || (army.strength == 0) != (roster.operational == 0)
        {
            return Err(invalid("battle roster and army strength disagree"));
        }
        let mut force=Self::from_army(world, id, roster.ammunition)?;
        if !state.battle.units.iter().any(|u|u.team==team && u.tank && u.health>0) {force.defense.tanks=0;}
        Ok(force)
    }

    fn from_army(world: &InitialWorld, id: &str, volleys: u32) -> io::Result<Self> {
        let army = world.armies().get(id).ok_or_else(|| invalid("missing tactical army"))?;
        let composition = army.effective_composition();
        if composition.total() != Some(army.strength) {
            return Err(invalid("invalid standing army composition"));
        }
        let mut supplies_milli = army.ordnance.field_stores_milli.clone();
        let ammunition_milli = supplies_milli.remove("ammunition").unwrap_or(0);
        Ok(Self {
            army_id: Some(id.to_owned()),
            composition,
            strength: army.strength,
            morale: army.morale,
            ammunition_milli,
            supplies_milli,
            volleys,
            wound_terms: world.battle_wound_terms(id),
            readiness_bp: army.combat_readiness_bp(),
            service_firepower: world.service_firepower_bp(army),
            defense: world.field_defense(id, army),
            rail: army.ordnance.rail_supported,
            cut_off: army.supply == ArmySupply::CutOff,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalEntrySnapshot {
    battle_id: u64,
    at: ClockSnapshot,
    elapsed_steps: u64,
    grid: GridScale,
    objective: MilitaryCell,
    occupation: Option<BattleControlChange>,
    forces: [TacticalForce; 2],
    routes: [Vec<Tile>; 2],
}

pub(in crate::formal_bootstrap) fn field_round(world: &InitialWorld, cell: MilitaryCell, ids: [&str; 2])
    -> io::Result<[TacticalForceState; 2]>
{
    let mut forces=[TacticalForce::from_army(world, ids[0], 1)?, TacticalForce::from_army(world, ids[1], 1)?];
    // One turn, with a second issue for an eligible specialist shot.
    for i in 0..2 {
        if forces[i].ammunition_milli>=2 && (forces[i].defense.guns>0 && forces[1-i].defense.armor_target>0
            || forces[i].defense.semi>0 && forces[1-i].defense.armor_target<BASIS_POINTS
            || forces[i].defense.tanks>0 && (forces[1-i].defense.sheltered>0
                || forces[i].defense.model==TankModel::Destroyer && forces[1-i].defense.armor_target>0)) {
            forces[i].volleys=2;
        }
    }
    let mut battle = TacticalEntrySnapshot {
        battle_id: 0,
        at: world.clock.snapshot(),
        elapsed_steps: 0,
        grid: if cell.size_km == 5 { GridScale::Grid5x5 } else { GridScale::Grid25x25 },
        objective: cell,
        occupation: None,
        forces,
        routes: std::array::from_fn(|_| vec![Tile { cell, ground: GameParcel::default() }]),
    }.start();
    battle.step_turn();
    Ok(battle.sides)
}

impl TacticalEntrySnapshot {
    /// Read exact personnel and the current field issue through the battle's
    /// strategic contact. Training markers alone cannot supply either value.
    pub fn from_world_battle(
        state: &WorldLandBattle,
        world: &InitialWorld,
        terrain: &BattlefieldTerrain,
    ) -> io::Result<Self> {
        if world.land_battle_record().is_none_or(|active| active.id != state.id)
            || world.armies.contact_battle_id() != Some(state.id)
            || state.battle.outcome.is_some()
            || !state.battle.projectiles.is_empty()
            || !state.battle.validate()
        {
            return Err(invalid("expected the current unsettled battle between volleys"));
        }
        let deployment = state.cell();
        let grid = match deployment.size_km {
            5 => GridScale::Grid5x5,
            25 => GridScale::Grid25x25,
            _ => return Err(invalid("tactical deployment requires a 5 or 25 km cell")),
        };
        let at = world.clock.snapshot();
        let occupation = state.engagement.as_ref().map(|e| e.control_change(at));
        let objective = if let Some(change) = &occupation {
            let point = change.objective.interior_point().ok_or_else(|| invalid("invalid objective"))?;
            if terrain.world_site_at(point).and_then(|s| s.admin_id) != Some(change.admin_id)
                || world
                    .administration()
                    .get(change.admin_id)
                    .and_then(|row| row.controlling_government_org_id.as_deref())
                    != Some(change.previous_government_org_id.as_str())
            {
                return Err(invalid("tactical objective no longer matches its district"));
            }
            change.objective
        } else {
            deployment
                .interior_point()
                .and_then(|p| world.world_military_cell_at(p, 1))
                .ok_or_else(|| invalid("missing tactical field centre"))?
        };
        let forces = [
            TacticalForce::from_contact(state, world, LandTeam::Friendly)?,
            TacticalForce::from_contact(state, world, LandTeam::Opposing)?,
        ];
        let mut routes = approaches(deployment, objective, terrain)?;
        for (i, force) in forces.iter().enumerate() {
            // Keep emplaced teams on their actual one-kilometre objective.
            // An approach from elsewhere still abandons all prepared posts.
            if (force.defense.machine_guns || force.defense.guns>0) && world.battle_army(TEAMS[i])
                .is_some_and(|a| world.holds_tactical_objective(a, objective)) {
                let tile = *routes[i].last().unwrap();
                routes[i] = vec![tile];
            }
        }
        Ok(Self {
            battle_id: state.id,
            at,
            elapsed_steps: state.battle.elapsed_steps(),
            grid,
            objective,
            occupation,
            forces,
            routes,
        })
    }

    pub fn grid_scale(&self) -> GridScale {
        self.grid
    }
    pub fn objective(&self) -> MilitaryCell {
        self.objective
    }
    pub fn force(&self, team: LandTeam) -> &TacticalForce {
        &self.forces[index(team)]
    }

    pub fn start(self) -> TacticalBattle {
        let sides = self.forces.each_ref().map(|force| TacticalForceState {
            surviving: force.strength,
            morale: force.morale,
            ammunition_milli: force.ammunition_milli,
            supplies_milli: force.supplies_milli.clone(),
            ..Default::default()
        });
        TacticalBattle { entry: self, sides, turn: 0, outcome: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticalForceState {
    pub(in crate::formal_bootstrap) rocket_spent:bool,
    pub(in crate::formal_bootstrap) assault_spent:bool,
    pub(in crate::formal_bootstrap) tank_lost:bool,
    pub(in crate::formal_bootstrap) tank_sorties:u64,
    relief_committed:bool,
    route_index: usize,
    movement_bp: u64,
    marching: bool,
    moved: bool,
    // A report belongs to this contact and this target cell only.
    last_observation: Option<(MilitaryCell, u32)>,
    arrived: Option<u32>,
    pub surviving: u64,
    pub captured: u64,
    pub morale: u8,
    pub ammunition_milli: i64,
    pub supplies_milli: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalBattle {
    entry: TacticalEntrySnapshot,
    sides: [TacticalForceState; 2],
    turn: u32,
    outcome: Option<LandBattleOutcome>,
}

impl TacticalBattle {
    pub fn turn(&self) -> u32 {
        self.turn
    }

    pub fn force(&self, team: LandTeam) -> &TacticalForceState {
        &self.sides[index(team)]
    }

    fn tile(&self, i: usize) -> Tile {
        self.entry.routes[i][self.sides[i].route_index]
    }

    pub fn position(&self, team: LandTeam) -> MilitaryCell {
        self.tile(index(team)).cell
    }

    fn advance(&mut self, i: usize) {
        let force = &self.entry.forces[i];
        let side = &mut self.sides[i];
        if side.surviving == 0 {
            return;
        }

        // One milli-unit per issued supply line per turn, bounded by the
        // actual issue. An infantry-only order may have no maintenance lines.
        let mut short = force.cut_off;
        for amount in side.supplies_milli.values_mut() {
            if *amount == 0 {
                short = true;
            } else {
                *amount -= 1;
            }
        }
        if short {
            side.morale = side.morale.saturating_sub(1);
        }
        let route = &self.entry.routes[i];
        side.moved=false;
        side.marching = side.route_index + 1 < route.len();
        let Some(next) = route.get(side.route_index + 1) else {
            return;
        };
        let terrain = next.terrain(route[side.route_index]);
        let mobility = force.composition.modifiers(force.rail).mobility_bp(terrain);
        side.movement_bp += if short { mobility / 2 } else { mobility };
        if side.movement_bp >= BASIS_POINTS {
            side.movement_bp -= BASIS_POINTS;
            side.moved=true;
            side.route_index += 1;
            if side.route_index + 1 == route.len() { side.arrived = Some(self.turn); }
        }
    }

    // Abstract game balance. Both sides commit from the same pre-loss state.
    // Each volley requires one remaining roster action AND one field issue unit.
    fn burst(&self,i:usize)->u64 {
        self.burst_order(i).map_or(0,|(_,power)|power)
    }
    fn burst_order(&self,i:usize)->Option<(BurstRole,u64)> {
        let side=&self.sides[i];
        let force=&self.entry.forces[i];
        let left=i64::from(force.volleys)-(force.ammunition_milli-side.ammunition_milli);
        let extra=side.ammunition_milli>=2 && left>=2;
        if side.ammunition_milli<1 || left<1 || force.cut_off
            || !extra && (!force.defense.packet || side.assault_spent)
            || force.supplies_milli.values().any(|&n|n<i64::from(self.turn)) {return None;}
        let (own,target)=(self.tile(i),self.tile(1-i));
        let mut enemy=self.entry.forces[1-i].defense;
        let defender=&self.sides[1-i];
        if defender.surviving==0 {return None;}
        if defender.route_index>0 || self.turn>1 && self.entry.forces[1-i].cut_off {enemy.sheltered=0;}
        let protection=if defender.ammunition_milli>0 && self.entry.forces[1-i].supplies_milli.values()
            .all(|&n|n>=i64::from(self.turn)) {enemy.cover(target.terrain(own),force.ordinary_fire().artillery)} else {0};
        let mut support=force.defense;
        if force.ammunition_milli!=side.ammunition_milli {support.semi=0;}
        support.packet &= !side.assault_spent && (own.cell==target.cell ||
            side.moved && matches!(own.terrain(target),FormationTerrain::Open)
                && matches!(target.terrain(own),FormationTerrain::Open));
        if support.medium_road.is_some_and(|ends|!ends.contains(&own.cell)) {support.medium_road=None;}
        support.rocket &= !side.rocket_spent && side.route_index==0 && !side.marching;
        support.tanks=support.tanks.saturating_sub(side.tank_sorties);
        if support.model==TankModel::Heavy && (side.route_index>0 || side.marching){support.tanks=0;}
        if side.tank_lost {support.tanks=0;}
        if side.route_index>0 || side.marching {support.sheltered=0;support.guns=0;}
        support.burst(side.surviving,side.moved,own.cell==target.cell,target.terrain(own),
            enemy.armor_target,protection,enemy.sheltered>0 && protection>0)
            .filter(|(role,_)|extra || *role==BurstRole::Assault)
    }

    // The reserve stays on the casualty roll and consumes maintenance.
    // It cannot fire from the rear, march into battle or detach a second time.
    fn uncommitted(&self,i:usize)->u64 {
        let side=&self.sides[i];
        let force=&self.entry.forces[i];
        if side.relief_committed || force.defense.reserve==0 || force.cut_off
            || side.route_index!=0 || side.marching || self.tile(i).cell!=self.entry.objective
            || force.volleys<2 || side.ammunition_milli<=0
            || force.supplies_milli.values().any(|&n|n<i64::from(self.turn)) {return 0;}
        force.defense.reserve.min(side.surviving)
    }
    fn volley(&self, i: usize) -> u64 {
        let side = &self.sides[i];
        let force = &self.entry.forces[i];
        if side.surviving == 0
            || side.morale == 0
            || side.ammunition_milli == 0
            || force.ammunition_milli - side.ammunition_milli >= i64::from(force.volleys)
        {
            return 0;
        }
        let terrain = self.tile(i).terrain(self.tile(1 - i));
        let power = force.ordinary_fire().firepower_bp(terrain);
        let cover = cover_divisor(self.tile(1 - i).ground);
        let effect = u128::from(side.surviving-self.uncommitted(i))
            * u128::from(power)
            * u128::from(force.readiness_bp)
            * u128::from(side.morale);
        // advance() consumes this turn's maintenance issue before the volley.
        let target = 1 - i;
        let mut defense = self.entry.forces[target].defense;
        if self.sides[target].route_index > 0 || self.turn>1 && self.entry.forces[target].cut_off { defense.sheltered = 0; }
        if self.sides[target].ammunition_milli == 0 ||
            self.entry.forces[target].supplies_milli.values().any(|&n| n < i64::from(self.turn)) {
            defense = Default::default();
        }
        let terrain = self.tile(target).terrain(self.tile(i));
        let bonus = if force.supplies_milli.values().all(|&n| n >= i64::from(self.turn)) {
            let stationary = !side.marching;
            let mut support = force.defense;
            if side.route_index > 0 { support.sheltered = 0; }
            let observed = side.last_observation.filter(|(cell, _)| *cell == self.tile(target).cell)
                .map_or(0, |(_, turn)| match self.turn.saturating_sub(turn) {
                    0 => BASIS_POINTS, 1 => BASIS_POINTS / 2, _ => 0,
                });
            let assault = side.arrived == self.turn.checked_sub(1) && side.arrived.is_some()
                && self.tile(i).cell == self.entry.objective && self.tile(i).cell == self.tile(target).cell;
            force.service_firepower + self.burst(i) + support.support_delta(side.surviving, stationary,
                self.tile(i).cell == self.tile(target).cell, terrain, defense.sheltered > 0, observed, assault)
        } else { 0 };
        let loss = (effect * u128::from(BASIS_POINTS + bonus))
            .div_ceil(16 * 100 * u128::from(BASIS_POINTS).pow(3) * cover);
        let mut protection = defense.cover(terrain, force.ordinary_fire().artillery);
        if defense.model==TankModel::Medium && self.sides[target].moved
            && defense.medium_road.is_some_and(|ends|ends.contains(&self.tile(target).cell))
            && self.burst_order(target).is_some_and(|(role,_)|role==BurstRole::Tank)
            && !self.burst_order(i).is_some_and(|(role,_)|matches!(role,BurstRole::Gun|BurstRole::Launcher|BurstRole::AntiArmor)
                || role==BurstRole::Tank && force.defense.model==TankModel::Destroyer) {
            protection+=2500*6/self.sides[target].surviving.max(6);
        }
        if defense.model==TankModel::Infantry && self.sides[target].moved
            && self.burst_order(target).is_some_and(|(role,_)|role==BurstRole::Tank) {
            let escorted=self.entry.forces[target].composition.infantry.min(12).min(self.sides[target].surviving.saturating_sub(6));
            protection+=2500*escorted/self.sides[target].surviving.max(1);
        }
        // Apply before rounding; a positive volley always consumes its issue.
        let loss = if protection == 0 { loss } else {
            (effect * u128::from(BASIS_POINTS + bonus) * u128::from(BASIS_POINTS))
                .div_ceil(16 * 100 * u128::from(BASIS_POINTS).pow(3) * cover * u128::from(BASIS_POINTS + protection))
        };
        let alive=self.sides[target].surviving;
        let exposed=loss.min(u128::from(alive)) as u64;
        if self.turn==1 && !self.sides[target].moved && defense.carried>0 && alive>0
            && !self.burst_order(i).is_some_and(|(role,_)|matches!(role,BurstRole::Gun|BurstRole::Launcher|BurstRole::AntiArmor)
                || role==BurstRole::Tank && force.defense.model==TankModel::Destroyer) {
            let aboard=defense.carried.min(alive);
            let hit=(u128::from(exposed)*u128::from(aboard)/u128::from(alive)) as u64;
            return exposed.saturating_sub(hit.div_ceil(2)).max(u64::from(exposed>0));
        }
        exposed
    }

    fn exchange(&mut self) {
        let burst=[0,1].map(|i|self.burst_order(i).map(|(role,_)|role));
        let losses = [self.volley(1), self.volley(0)];
        let held=[self.uncommitted(0),self.uncommitted(1)];
        for i in 0..2 {
            let side = &mut self.sides[i];
            if losses[1 - i] > 0 {
                let rocket=burst[i]==Some(BurstRole::Rocket);
                side.rocket_spent|=rocket;
                let assault=burst[i]==Some(BurstRole::Assault);
                side.assault_spent|=assault;
                side.ammunition_milli -= 1+i64::from(burst[i].is_some() && !rocket && !assault);
                side.tank_sorties+=u64::from(burst[i]==Some(BurstRole::Tank));
            }
            if losses[i] > 0 {
                let vehicle=self.entry.forces[i].defense;
                let hunter=burst[1-i]==Some(BurstRole::Tank) && self.entry.forces[1-i].defense.model==TankModel::Destroyer;
                if vehicle.tanks>0 && side.tank_sorties>0 && !side.tank_lost
                    && (hunter && (vehicle.model==TankModel::Light || vehicle.model.mounted() && losses[i]>=7)
                        || vehicle.model==TankModel::Light && matches!(burst[1-i],Some(BurstRole::Gun|BurstRole::Launcher|BurstRole::AntiArmor))) {
                    side.tank_lost=true;
                }
                let shock = 5 + (100 * u128::from(losses[i]) / u128::from(side.surviving)) as u8;
                side.morale = side.morale.saturating_sub(shock);
                side.surviving -= losses[i];
                let force=&self.entry.forces[i];
                if held[i]>0 && side.surviving>0 && side.ammunition_milli>0
                    && force.ammunition_milli-side.ammunition_milli<i64::from(force.volleys)
                    && (force.strength-side.surviving>=held[i] || side.morale==0) {
                    // At one lost echelon or a broken front, combine only
                    // surviving ranks. The rear brings its entry morale once.
                    // Rear ranks share casualties in proportion to deployment.
                    let fresh=(u128::from(held[i])*u128::from(side.surviving)/u128::from(force.strength.max(1))) as u64;
                    let morale=u128::from(side.surviving-fresh)*u128::from(side.morale)
                        +u128::from(fresh)*u128::from(force.morale);
                    side.morale=(morale/u128::from(side.surviving)) as u8;
                    side.relief_committed=true;
                }
            }
        }
        for i in 0..2 {
            let enemy = &self.sides[1 - i];
            if self.sides[i].morale == 0 && enemy.morale > 0 && enemy.surviving > 0 {
                let side = &mut self.sides[i];
                side.captured = std::mem::take(&mut side.surviving);
            }
        }
    }

    /// One discrete turn. A completed battle cannot consume further resources.
    pub fn step_turn(&mut self) -> Option<LandBattleOutcome> {
        if self.outcome.is_some() {
            return self.outcome;
        }
        self.turn += 1;
        self.advance(0);
        self.advance(1);
        let [a, b] = [self.tile(0).cell, self.tile(1).cell];
        let contact = match (a.topology(), b.topology()) {
            (GridTopology::Legacy, GridTopology::Legacy) => {
                a.east.abs_diff(b.east) + a.north.abs_diff(b.north) <= 1
            }
            (GridTopology::EdgeV2, GridTopology::EdgeV2) => {
                a == b || a.same_band_edge_neighbors().into_iter().flatten().any(|cell| cell == b)
            }
            _ => false,
        };
        if contact && self.sides.iter().all(|s| s.surviving > 0) {
            for i in 0..2 {
                let own = self.tile(i);
                let target = self.tile(1 - i);
                let side = &self.sides[i];
                let force = &self.entry.forces[i];
                // Only an adjacent open sight line or close contact gives
                // a fresh fix. A shaken observer can miss one exchange.
                let patrol=force.defense.model==TankModel::Light && side.moved && !side.tank_lost
                    && force.defense.tanks>side.tank_sorties && side.surviving>=6 && !force.cut_off
                    && !force.defense.wet_approach && matches!(own.terrain(target),FormationTerrain::Open);
                if force.defense.spotting && side.morale >= 50 && (!side.marching || patrol)
                    && side.ammunition_milli > 0 && force.supplies_milli.values().all(|&n| n >= i64::from(self.turn))
                    && (own.cell == target.cell || (matches!(target.terrain(own), FormationTerrain::Open)
                        && matches!(own.terrain(target), FormationTerrain::Open))) {
                    if side.marching {self.sides[i].tank_sorties+=1;}
                    self.sides[i].last_observation = Some((target.cell, self.turn));
                }
            }
            self.exchange();
        }
        use LandBattleOutcome::*;
        self.outcome = match (self.sides[0].surviving, self.sides[1].surviving) {
            (0, 0) => Some(Draw),
            (_, 0) if a == self.entry.objective => Some(FriendlyVictory),
            (0, _) if b == self.entry.objective => Some(OpposingVictory),
            (1.., 1..) if contact && self.volley(0) == 0 && self.volley(1) == 0 => Some(Disengaged),
            _ => None,
        };
        self.outcome
    }

    /// Continue from the current turn. Paths are finite, and every exchange
    /// either spends bounded ammunition or ends the engagement.
    pub fn resolve(mut self) -> TacticalWritebackDelta {
        let outcome = loop {
            if let Some(outcome) = self.step_turn() {
                break outcome;
            }
        };
        let sides = [0, 1].map(|i| {
            let force = &self.entry.forces[i];
            let side = &self.sides[i];
            let casualties = force.strength - side.surviving - side.captured;
            let (wounded, _) = ArmyCondition::battle_wounds(casualties, force.wound_terms);
            TacticalSideDelta {
                rocket_spent:side.rocket_spent,
                assault_spent:side.assault_spent,
                tank_sorties:side.tank_sorties,
                tank_lost:side.tank_lost,
                position: self.tile(i).cell,
                surviving: side.surviving,
                killed: casualties - wounded,
                wounded,
                captured: side.captured,
                morale: side.morale,
                ammunition_used_milli: force.ammunition_milli - side.ammunition_milli,
                supplies_used_milli: force
                    .supplies_milli
                    .iter()
                    .map(|(good, &n)| (good.clone(), n - side.supplies_milli[good]))
                    .collect(),
            }
        });
        TacticalWritebackDelta { entry: self.entry, sides, outcome, turns: self.turn }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalSideDelta {
    rocket_spent:bool,
    assault_spent:bool,
    tank_lost:bool,
    tank_sorties:u64,
    pub position: MilitaryCell,
    pub surviving: u64,
    pub killed: u64,
    pub wounded: u64,
    pub captured: u64,
    pub morale: u8,
    pub ammunition_used_milli: i64,
    pub supplies_used_milli: BTreeMap<String, i64>,
}

/// Only a completed simulation can produce a writeback. Callers may inspect
/// the results but cannot replace the source, casualties or controller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TacticalWritebackDelta {
    entry: TacticalEntrySnapshot,
    sides: [TacticalSideDelta; 2],
    outcome: LandBattleOutcome,
    turns: u32,
}

impl TacticalWritebackDelta {
    pub fn battle_id(&self) -> u64 {
        self.entry.battle_id
    }
    pub fn turns(&self) -> u32 {
        self.turns
    }
    pub fn outcome(&self) -> LandBattleOutcome {
        self.outcome
    }
    pub fn side(&self, team: LandTeam) -> &TacticalSideDelta {
        &self.sides[index(team)]
    }
    pub fn objective(&self) -> MilitaryCell {
        self.entry.objective
    }

    pub fn control_change(&self) -> Option<&BattleControlChange> {
        self.entry.occupation.as_ref().filter(|_| self.outcome == LandBattleOutcome::FriendlyVictory)
    }

    pub fn controller(&self) -> Option<&str> {
        let district = self.entry.occupation.as_ref()?;
        Some(if self.control_change().is_some() {
            &district.controlling_government_org_id
        } else {
            &district.previous_government_org_id
        })
    }

    // Project surviving personnel back to the old roster for its report only.
    // Never feed those rounded slot counts through apply_army_losses again.
    fn settled_roster(&self, state: &WorldLandBattle) -> io::Result<LandBattle> {
        let mut battle = state.battle.clone();
        for team in TEAMS {
            let before = self.entry.force(team);
            let after = self.side(team);
            let position = after
                .position
                .interior_point()
                .and_then(|p| state.region.local_at(p))
                .ok_or_else(|| invalid("tactical position outside the battle region"))?;
            let live = battle.report(team).operational as u128;
            let mut keep = (live * u128::from(after.surviving)).div_ceil(u128::from(before.strength.max(1)));
            let mut spent = after.ammunition_used_milli;
            for unit in battle.units.iter_mut().filter(|u| u.team == team && u.health > 0) {
                let take = spent.min(i64::from(unit.ammo));
                spent -= take;
                unit.ammo -= take as u8;
                unit.speed = 0.;
                if keep > 0 {
                    keep -= 1;
                    unit.position = position;
                } else {
                    unit.health = 0;
                }
            }
            if spent != 0 || keep != 0 {
                return Err(invalid("tactical settlement exceeds battle roster"));
            }
        }
        battle.outcome = Some(self.outcome);
        if !battle.validate() {
            return Err(invalid("invalid settled tactical roster"));
        }
        Ok(battle)
    }

    /// Returns false for an already settled battle, including after a save/load
    /// or promotion to history. Completion is keyed by the world's battle ID.
    pub fn apply(&self, world: &mut InitialWorld) -> io::Result<bool> {
        let id = self.battle_id();
        if world.historic_battle_id(id) {
            return Ok(false);
        }
        let state = world
            .land_battle_record()
            .filter(|b| b.id == id)
            .ok_or_else(|| invalid("different tactical battle"))?;
        if state.battle.outcome.is_some() {
            return Ok(false);
        }
        world.ensure_no_incomplete_day()?;
        let terrain =
            world.active_land_battle_terrain()?.ok_or_else(|| invalid("missing tactical terrain"))?;
        let state = world.land_battle_record().unwrap();
        if self.entry != TacticalEntrySnapshot::from_world_battle(state, world, &terrain)? {
            return Err(invalid("stale tactical entry"));
        }

        // Check both sides and stage the district transition before the first debit.
        let settled = self.settled_roster(state)?;
        let mut admin = world.administrative_state.clone();
        let mut transferred = false;
        if let Some(change) = self.control_change() {
            if !state
                .engagement
                .as_ref()
                .is_some_and(|e| e.attacker_won(self.outcome) && e.objective_is_held(&settled, &terrain))

            {
                return Err(invalid("tactical control transfer rejected"));
            }
            let keys = world.military_district_keys(change.admin_id)?;
            transferred = AdminStateTable::capture_site(&mut admin, change, &keys)
                .ok_or_else(|| invalid("invalid or leased tactical site"))?;
        }
        for team in TEAMS {
            let Some(id) = &self.entry.force(team).army_id else {
                continue;
            };
            let army = &world.armies()[id];
            let target = crate::formal_service::ServiceTarget::Strategic(id.clone());
            let assigned = world.service.assigned_cohorts(&army.pool, &target);
            let mut members = 0u128;
            for (cohort, count) in assigned {
                if world.population.cohort_members(&army.pool, cohort).unwrap_or(0)
                    < world.service.cohort_serving(&army.pool, cohort)
                {
                    return Err(invalid("tactical assignment exceeds resident cohort"));
                }
                members += u128::from(count);
            }
            if members
                != u128::from(army.strength)
                    + u128::from(army.condition.wounded)
                    + u128::from(army.condition.captured)
            {
                return Err(invalid("tactical assignment does not match service roll"));
            }
        }

        for team in TEAMS {
            let Some(id) = &self.entry.force(team).army_id else {
                continue;
            };
            let side = self.side(team);
            let named = world.service.serving_in(id).and_then(|p|world.service.field_duty(p)).map(|d|d.condition);
            if side.rocket_spent {world.spend_rocket(id);}
            if side.assault_spent {world.spend_assault_packet(id);}
            world.record_tactical_losses(id, side.killed + side.wounded, side.captured)?;
            world.record_tank_use(id,side.tank_sorties);
            if side.tank_lost {world.record_tactical_wreck(id,side.position.interior_point());}
            let other = if team == LandTeam::Friendly { LandTeam::Opposing } else { LandTeam::Friendly };
            if let Some(holder) = &self.entry.force(other).army_id {
                world.record_custody_from_report(id, holder, side.captured, named);
            }
            let army = world.armies.units.get_mut(id).unwrap();
            army.morale = side.morale;
            army.ordnance.field_stores_milli.retain(|good, remaining| {
                *remaining -= if good == "ammunition" {
                    side.ammunition_used_milli
                } else {
                    side.supplies_used_milli[good]
                };
                *remaining > 0
            });
        }
        let state = world.land_battle.as_mut().unwrap();
        state.battle = settled;
        state.control_change = self.control_change().filter(|_| transferred).cloned();
        state.record_end(world.clock);
        InitialWorld::clear_battle_contests(state, &mut admin);
        world.administrative_state = admin;
        if transferred {
            world.refresh_crisis_response_governments();
            world.refresh_transport_technology();
        }
        world.finish_army_battle(self.outcome)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battlefield_terrain::BuildingState;

    fn encounter(strength: u64, ammunition: i64) -> TacticalEntrySnapshot {
        let objective = MilitaryCell::at([0.1, 0.1], 1).unwrap();
        let tile = Tile { cell: objective, ground: GameParcel::default() };
        let forces = TEAMS.map(|team| TacticalForce {
            army_id: Some(format!("army:{team:?}")),
            strength,
            composition: ArmyComposition::infantry(strength),
            ammunition_milli: ammunition,
            morale: 100,
            volleys: 12,
            readiness_bp: BASIS_POINTS,
            wound_terms: (5_000, 0),
            ..Default::default()
        });
        TacticalEntrySnapshot {
            battle_id: 1,
            at: ClockSnapshot::default(),
            elapsed_steps: 0,
            grid: GridScale::Grid5x5,
            objective,
            occupation: None,
            forces,
            routes: [vec![tile], vec![tile]],
        }
    }

    #[test]
    fn simultaneous_last_volley_is_reproducible_and_terminal() {
        let entry = encounter(1, 1);
        let mut battle = entry.clone().start();
        assert_eq!(battle.step_turn(), Some(LandBattleOutcome::Draw));
        let finished = battle.clone();
        assert_eq!(battle.step_turn(), Some(LandBattleOutcome::Draw));
        assert_eq!(battle, finished);
        let delta = battle.resolve();
        assert_eq!(delta, entry.clone().start().resolve());
        for team in TEAMS {
            let side = delta.side(team);
            assert_eq!(side.killed, 1);
            assert_eq!(side.ammunition_used_milli, 1);
            assert_eq!(
                side.surviving + side.killed + side.wounded + side.captured,
                entry.force(team).strength
            );
        }
    }

    #[test]
    fn empty_or_limited_stores_never_create_ammunition() {
        for stock in [0, 1, 3, 100] {
            let mut entry = encounter(1003, stock);
            entry.forces[0].volleys = 2;
            entry.forces[1].ammunition_milli = 0;
            let delta = entry.clone().start().resolve();
            assert_eq!(delta.side(LandTeam::Friendly).ammunition_used_milli, stock.min(2));
            assert_eq!(delta.side(LandTeam::Opposing).ammunition_used_milli, 0);
            assert_eq!(delta.side(LandTeam::Friendly).surviving, 1003);
            assert_eq!(delta.outcome(), LandBattleOutcome::Disengaged);
            for team in TEAMS {
                let side = delta.side(team);
                assert!((0..=entry.force(team).ammunition_milli).contains(&side.ammunition_used_milli));
                assert_eq!(side.surviving + side.killed + side.wounded + side.captured, 1003);
            }
        }
    }

    #[test]
    fn tech_service_observations_expire_and_require_a_fresh_assault_order() {
        let mut b = encounter(1400, 8).start();
        b.entry.forces[0].defense = crate::land_battle::FieldDefense {
            strength: 1400, teams: 200, rapid: true, training: BASIS_POINTS,
            spotting: true, coordination: true, ..Default::default()
        };
        b.turn = 3;
        let plain = b.volley(0);
        b.sides[0].last_observation = Some((b.entry.objective, 2));
        let stale = b.volley(0);
        b.sides[0].last_observation = Some((b.entry.objective, 3));
        let corrected = b.volley(0);
        b.sides[0].arrived = Some(2);
        assert!(plain < stale && stale < corrected && corrected < b.volley(0));
        b.turn = 5;
        assert_eq!(b.volley(0), plain);
    }

    #[test]
    fn tech_service_defensive_issue_requires_armor() {
        let mut b=encounter(1_600,4).start();
        b.entry.forces[0].defense=crate::land_battle::FieldDefense {
            strength:1_600,sections:[0,0,200,0],training:BASIS_POINTS,..Default::default()
        };
        assert_eq!(b.burst(0),0);
        b.entry.forces[1].composition=ArmyComposition {armor:1_600,..Default::default()};
        let baseline=b.volley(0);
        b.entry.forces[1].defense.armor_target=BASIS_POINTS;
        assert!(b.volley(0)>baseline);
        b.sides[0].moved=true;
        assert_eq!(b.burst(0),0);
        b.sides[0].moved=false;
        b.exchange();
        assert_eq!(b.sides[0].ammunition_milli,2);
    }

    #[test]
    fn tech_service_moving_sections_pay_for_bursts() {
        let mut b=encounter(1_600,4).start();
        b.entry.forces[0].defense=crate::land_battle::FieldDefense {
            strength:1_600,sections:[200,0,0,0],training:BASIS_POINTS,..Default::default()
        };
        let regular=b.volley(0);
        b.entry.forces[0].volleys=4;
        b.sides[0].moved=true;
        assert!(b.volley(0)>regular);
        b.exchange();
        assert_eq!(b.sides[0].ammunition_milli,2);
        b.sides[0].ammunition_milli=1;
        assert_eq!(b.burst(0),0);
    }

    #[test]
    fn tech_service_crews_replace_ordinary_issue_only_in_position() {
        let mut b = encounter(1_400, 4).start();
        b.entry.forces[0].composition = ArmyComposition { infantry: 1200, artillery: 200, ..Default::default() };
        b.entry.forces[0].service_firepower = 1_142;
        let regular = b.volley(0);
        b.entry.forces[0].defense = crate::land_battle::FieldDefense {
            strength: 1400, teams: 200, linked: 200, training: BASIS_POINTS,
            machine_guns: true, rapid: true, ..Default::default()
        };
        let guns = b.volley(0);
        assert!(guns > regular);
        b.entry.forces[0].defense.sheltered = BASIS_POINTS;
        assert!(b.volley(0) > guns);
        b.sides[0].marching = true;
        assert_eq!(b.volley(0), regular);
        b.sides[0].marching = false;
        b.entry.routes[1][0].ground.building = BuildingState::Damaged;
        let covered = b.volley(0);
        b.entry.forces[0].defense.mortars = true;
        assert!(b.volley(0) > covered);
        b.sides[0].ammunition_milli = 0;
        assert_eq!(b.volley(0), 0);
    }

    #[test]
    fn tech_field_cover_ends_after_moving_and_spacing_requires_concentration() {
        let mut battle = encounter(1_000, 10).start();
        let exposed = battle.volley(0);
        battle.entry.forces[1].defense.sheltered = BASIS_POINTS;
        assert!(battle.volley(0) < exposed);
        let tile = battle.entry.routes[1][0];
        battle.entry.routes[1].push(tile);
        battle.sides[1].route_index = 1;
        assert_eq!(battle.volley(0), exposed);
        battle.entry.forces[1].defense.dispersed = BASIS_POINTS;
        assert_eq!(battle.volley(0), exposed);
        battle.entry.forces[0].composition = ArmyComposition { artillery: 1_000, ..Default::default() };
        let dispersed = battle.volley(0);
        battle.entry.forces[1].defense.dispersed = 0;
        assert!(battle.volley(0) > dispersed);
    }

    #[test]
    fn cover_changes_losses_without_changing_the_committed_volley() {
        let mut entry = encounter(160, 1);
        let exposed = entry.clone().start().resolve();
        entry.routes[1][0].ground.building = BuildingState::Damaged;
        let protected = entry.start().resolve();
        let team = LandTeam::Opposing;
        assert!(protected.side(team).surviving > exposed.side(team).surviving);
        assert_eq!(protected.side(team).ammunition_used_milli, exposed.side(team).ammunition_used_milli);
        assert!(protected.side(team).morale > exposed.side(team).morale);
    }

    #[test]
    fn captured_force_stops_consuming_while_winner_advances() {
        let mut entry = encounter(100, 8);
        let target = entry.routes[0][0];
        let adjacent = target.cell.same_band_neighbors()[0].unwrap();
        let far = adjacent.same_band_neighbors()[0].unwrap();
        entry.routes[0] = vec![Tile { cell: far, ..target }, Tile { cell: adjacent, ..target }, target];
        for force in &mut entry.forces {
            force.supplies_milli.insert("coal".into(), 3);
        }
        entry.forces[1].morale = 1;
        let mut battle = entry.start();
        assert_eq!(battle.step_turn(), None);
        assert!(battle.force(LandTeam::Opposing).captured > 0);
        assert_eq!(battle.force(LandTeam::Opposing).supplies_milli["coal"], 2);
        let delta = battle.resolve();
        assert_eq!(delta.turns(), 2);
        assert_eq!(delta.side(LandTeam::Opposing).supplies_used_milli["coal"], 1);
        assert_eq!(delta.side(LandTeam::Friendly).supplies_used_milli["coal"], 2);
        assert_eq!(delta.side(LandTeam::Friendly).position, target.cell);
    }
}
