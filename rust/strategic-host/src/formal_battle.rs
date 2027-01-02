use super::{invalid, tech::Modifier, InitialWorld};
use crate::{
    administrative::{AdminId, AdminStateTable, BattleControlChange},
    battlefield_terrain::{BattlefieldTerrain, BattleWorldSite, BuildingState, CityParcelBattleEvent, CityParcelId},
    formal_clock::{ClockSnapshot, GameClock, MINUTES_PER_HOUR},
    land_battle::{LandBattle, LandBattleActivity, LandBattleControls, LandBattleOutcome, LandCombatModifiers, LandTeam, BASIS_POINTS},
    military_grid::MilitaryCell,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};

#[path = "formal_tactical_2d.rs"]
pub mod tactical_2d;

#[derive(Deserialize, Serialize)]
struct BattleTiming {
    clock: ClockSnapshot,
    elapsed_steps: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LandEngagement {
    objective: MilitaryCell,
    admin_id: AdminId,
    attacking_team: LandTeam,
    attacking_government_org_id: String,
    defending_government_org_id: String,
}

impl LandEngagement {
    fn control_change(&self, at: ClockSnapshot) -> BattleControlChange {
        BattleControlChange {
            admin_id: self.admin_id,
            objective: self.objective,
            at,
            previous_government_org_id: self.defending_government_org_id.clone(),
            controlling_government_org_id: self.attacking_government_org_id.clone(),
        }
    }

    fn attacker_won(&self, outcome: LandBattleOutcome) -> bool {
        matches!((self.attacking_team, outcome),
            (LandTeam::Friendly, LandBattleOutcome::FriendlyVictory)
            | (LandTeam::Opposing, LandBattleOutcome::OpposingVictory))
    }

    fn objective_is_held(&self, battle: &LandBattle, terrain: &BattlefieldTerrain) -> bool {
        let region = self.objective.region();
        let mut occupied = false;
        for unit in battle.units.iter().filter(|unit| unit.health > 0) {
            let lon_lat = region.local_to_lon_lat(unit.position.map(f64::from));
            if MilitaryCell::at_with_topology(lon_lat, self.objective.size_km, self.objective.topology()) == Some(self.objective)
                && terrain.world_site_at(lon_lat).and_then(|site| site.admin_id) == Some(self.admin_id)
            {
                if unit.team != self.attacking_team { return false; }
                occupied = true;
            }
        }
        occupied
    }
}

/// A unit's persistent identity pairs the battle ID with its roster ID.
#[derive(Deserialize, Serialize)]
pub struct WorldLandBattle {
    #[serde(default)]
    pub id: u64,
    pub region: MilitaryCell,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deployment_cell: Option<MilitaryCell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_minute: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_minute: Option<i64>,
    #[serde(default, skip_serializing_if = "is_zero_millis")]
    pub ended_subminute_millis: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timing: Option<BattleTiming>,
    #[serde(default, skip_serializing_if = "is_zero_minutes")]
    pending_minutes: i64,
    pub battle: LandBattle,
    // Positions follow the tactical team, not the ordering of diplomatic parties.
    #[serde(default, skip_serializing_if = "no_settled_losses")]
    settled_losses: [bool; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    engagement: Option<LandEngagement>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    contested: BTreeSet<AdminId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    rail_exposed: BTreeSet<AdminId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    control_change: Option<BattleControlChange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    parcel_events: Vec<CityParcelBattleEvent>,
}

fn is_zero_millis(n: &u16) -> bool { *n == 0 }
fn is_zero_minutes(n: &i64) -> bool { *n == 0 }

fn no_settled_losses(losses: &[bool; 2]) -> bool { *losses == [false; 2] }
fn team_index(team: LandTeam) -> usize { usize::from(team == LandTeam::Opposing) }

impl WorldLandBattle {
    pub(super) fn note_settled_loss(&mut self, team: LandTeam) { self.settled_losses[team_index(team)] = true; }
    pub(super) fn has_settled_loss(&self, team: LandTeam) -> bool { self.settled_losses[team_index(team)] }
    pub(super) fn active_parties(&self) -> Option<(&str, &str, LandTeam, MilitaryCell, AdminId)> {
        if self.battle.outcome.is_some() { return None; }
        let e = self.engagement.as_ref()?;
        Some((&e.attacking_government_org_id, &e.defending_government_org_id, e.attacking_team, e.objective, e.admin_id))
    }

    pub fn cell(&self) -> MilitaryCell { self.deployment_cell.unwrap_or(self.region) }

    pub fn occupies_cell(&self, cell: MilitaryCell) -> bool {
        let deployed = self.cell();
        let (inner, outer) = if cell.size_km <= deployed.size_km { (cell, deployed) } else { (deployed, cell) };
        std::iter::successors(Some(inner), |cell| cell.parent()).any(|cell| cell == outer)
    }

    pub fn control_change(&self) -> Option<&BattleControlChange> { self.control_change.as_ref() }

    pub fn parcel_events(&self) -> &[CityParcelBattleEvent] { &self.parcel_events }

    fn record_end(&mut self, clock: GameClock) {
        let end = clock.snapshot();
        self.ended_minute = Some(end.total_minutes);
        self.ended_subminute_millis = end.subminute_millis;
    }

    fn restore(&mut self, expected_id: u64, clock: GameClock) -> bool {
        if self.id == 0 && self.started_minute.is_none() { self.id = expected_id; }
        if self.id != expected_id || !self.region.is_valid() || self.region != self.region.region()
            || !self.cell().is_valid() || self.cell().region() != self.region || !self.battle.restore_elapsed_steps()
        {
            return false;
        }
        let through = if let Some(end) = self.ended_minute {
            let Ok(ended) = GameClock::restore(ClockSnapshot {
                total_minutes: end, minute_remainder: end % MINUTES_PER_HOUR,
                subminute_millis: self.ended_subminute_millis,
            }) else { return false; };
            if self.battle.outcome.is_none() || clock.fixed_steps_since(ended) < 0 { return false; }
            ended
        } else {
            if self.ended_subminute_millis != 0 { return false; }
            clock
        };
        if !self.restore_world_effects(through, clock) { return false; }
        let steps = self.battle.elapsed_steps();
        if let Some(timing) = &self.timing {
            let Ok(anchor) = GameClock::restore(timing.clock) else { return false; };
            return self.pending_minutes == 0
                && self.started_minute.is_none_or(|start| (0..=timing.clock.total_minutes).contains(&start))
                && self.battle.outcome.is_some() == self.ended_minute.is_some()
                && steps.checked_sub(timing.elapsed_steps).map(i128::from) == Some(through.fixed_steps_since(anchor));
        }

        // Preserve the date and combat state of earlier Rust saves. Only new steps use real-time pacing.
        const LEGACY_MINUTES_PER_STEP: i64 = 3;
        if !(0..LEGACY_MINUTES_PER_STEP).contains(&self.pending_minutes) || self.ended_subminute_millis != 0
            || self.started_minute.is_some_and(|start| {
                let old_duration = i64::try_from(steps).ok().and_then(|steps| {
                        steps.checked_mul(LEGACY_MINUTES_PER_STEP)?.checked_add(self.pending_minutes)
                });
                start < 0 || self.battle.outcome.is_some() != self.ended_minute.is_some()
                    || old_duration.is_none() || through.snapshot().total_minutes.checked_sub(start) != old_duration
            })
        {
            return false;
        }
        if self.battle.outcome.is_none() {
            self.timing = Some(BattleTiming { clock: clock.snapshot(), elapsed_steps: steps });
            self.pending_minutes = 0;
        }
        true
    }

    fn restore_world_effects(&self, through: GameClock, clock: GameClock) -> bool {
        if !self.rail_exposed.is_subset(&self.contested) { return false; }
        if !self.contested.is_empty() && (self.engagement.is_none() || self.battle.outcome.is_some()) {
            return false;
        }
        if let Some(engagement) = &self.engagement {
            if !contains_objective(self.cell(), engagement.objective)
                || engagement.attacking_government_org_id.trim().is_empty()
                || engagement.defending_government_org_id.trim().is_empty()
                || engagement.attacking_government_org_id == engagement.defending_government_org_id
            {
                return false;
            }
        }
        if let Some(change) = &self.control_change {
            let Some(engagement) = &self.engagement else { return false; };
            if !self.battle.outcome.is_some_and(|outcome| engagement.attacker_won(outcome))
                || change.at != through.snapshot()
                || change.objective != engagement.objective || change.admin_id != engagement.admin_id
                || change.previous_government_org_id != engagement.defending_government_org_id
                || change.controlling_government_org_id != engagement.attacking_government_org_id
            {
                return false;
            }
        }
        let mut previous = GameClock::default();
        for event in &self.parcel_events {
            let Ok(at) = GameClock::restore(event.at) else { return false; };
            if event.parcel.city_id.trim().is_empty()
                || self.started_minute.is_some_and(|start| event.at.total_minutes < start)
                || at.fixed_steps_since(previous) < 0 || clock.fixed_steps_since(at) < 0
                || match event.building {
                    BuildingState::Damaged => self.engagement.is_none() || through.fixed_steps_since(at) < 0,
                    BuildingState::Standing => false,
                    _ => true,
                }
            {
                return false;
            }
            previous = at;
        }
        true
    }
}

fn contains_objective(deployment: MilitaryCell, objective: MilitaryCell) -> bool {
    matches!(objective.size_km, 1 | 5) && objective.band.is_some() && objective.is_valid()
        && std::iter::successors(Some(objective), |cell| cell.parent()).any(|cell| cell == deployment)
}

const BATTLE_REPORT_WINDOW: usize = 60;

/// Keep causal state after a detailed combat roster leaves the report window.
/// County flips live in current district control, not in report history.
/// Parcel snapshots are keyed by physical parcel; the
/// sparse count checkpoints correspond only to existing occupancy starts.
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct LandBattleArchive {
    through_id: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    parcels: Vec<ParcelBattleSnapshot>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    landings: BTreeMap<u64, ArchivedLandingBattle>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ParcelBattleSnapshot {
    latest: CityParcelBattleEvent,
    events: usize,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    at_occupancy: BTreeMap<i64, usize>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ArchivedLandingBattle {
    pub(super) cell: MilitaryCell,
    pub(super) ended_minute: i64,
}

impl LandBattleArchive {
    pub(super) fn is_empty(&self) -> bool { self.through_id == 0 }

    fn parcel(&self, parcel: &CityParcelId) -> Option<&ParcelBattleSnapshot> {
        self.parcels.binary_search_by(|p| p.latest.parcel.cmp(parcel))
            .ok().map(|index| &self.parcels[index])
    }

    pub(super) fn validate_report_window(&self, history: &[WorldLandBattle]) -> io::Result<()> {
        if history.len() > BATTLE_REPORT_WINDOW || history.iter().any(|b| b.id <= self.through_id) {
            return Err(invalid("checkpointed land battle reports exceed their retained window"));
        }
        Ok(())
    }

    pub(super) fn validate(&self, clock: GameClock) -> io::Result<()> {
        let now = clock.snapshot().total_minutes;
        let valid_time = |at| GameClock::restore(at).is_ok_and(|t| clock.fixed_steps_since(t) >= 0);
        if self.through_id.checked_add(1).is_none()
            || self.is_empty() && (!self.parcels.is_empty() || !self.landings.is_empty())
            || self.parcels.windows(2).any(|w| w[0].latest.parcel >= w[1].latest.parcel)
            || self.parcels.iter().any(|p| p.events == 0 || p.events == usize::MAX || p.latest.parcel.city_id.trim().is_empty()
                || !valid_time(p.latest.at) || !matches!(p.latest.building, BuildingState::Damaged | BuildingState::Standing)
                || p.at_occupancy.iter().any(|(time, count)| !(0..p.latest.at.total_minutes).contains(time)
                    || *count >= p.events)
                || !p.at_occupancy.values().is_sorted())
            || self.landings.iter().any(|(&id, l)| id == 0 || id > self.through_id
                || !l.cell.is_valid() || !(0..=now).contains(&l.ended_minute))
        {
            return Err(invalid("invalid saved retired battle state"));
        }
        Ok(())
    }
}

impl InitialWorld {
    pub fn land_battle_record(&self) -> Option<&WorldLandBattle> { self.land_battle.as_ref() }

    pub fn land_battle(&self) -> Option<&LandBattle> { self.land_battle_record().map(|state| &state.battle) }

    pub fn land_battle_mut(&mut self) -> Option<&mut LandBattle> {
        self.land_battle.as_mut().map(|state| &mut state.battle)
    }

    pub fn land_battle_region(&self) -> Option<MilitaryCell> { self.land_battle_record().map(|state| state.region) }

    pub fn land_battle_history(&self) -> &[WorldLandBattle] { &self.land_battle_history }

    pub fn land_battle_in_progress(&self) -> bool { self.land_battle().is_some_and(|state| state.outcome.is_none()) }

    /// The turn solver works on a detached snapshot of the current army contact.
    pub fn tactical_entry(&mut self) -> io::Result<tactical_2d::TacticalEntrySnapshot> {
        self.ensure_no_incomplete_day()?;
        let terrain = self.active_land_battle_terrain()?
            .ok_or_else(|| invalid("no active land battle"))?;
        tactical_2d::TacticalEntrySnapshot::from_world_battle(
            self.land_battle_record().unwrap(), self, &terrain,
        )
    }

    /// Reuse the same world sites and parcel terrain that advance the active battle.
    pub fn active_land_battle_terrain(&mut self) -> io::Result<Option<Arc<BattlefieldTerrain>>> {
        let Some(active) = self.land_battle.as_ref().filter(|state| state.battle.outcome.is_none()) else { return Ok(None); };
        let region = active.region;
        let objective = active.engagement.as_ref().map(|e| (e.objective, e.admin_id));
        self.army_board(region, objective).map(Some)
    }

    /// A strategic contact deploys one army per side. Its government fields
    /// identify belligerents even after command has passed to somebody else.
    pub(super) fn player_directs_land_team(&self, team: LandTeam) -> bool {
        if let Some(id) = self.battle_army_id(LandTeam::Friendly) {
            // The tactical controller only accepts orders for the friendly side.
            // Keep the opposing side autonomous, including a vacant objective.
            return team == LandTeam::Friendly && self.player_commands_army(id);
        }
        // Older engagements without army rosters use the registered participants.
        self.land_battle_record().and_then(WorldLandBattle::active_parties).is_some_and(
            |(attacker, defender, attacking_team, _, _)| self.player_directs(
                if attacking_team == team { attacker } else { defender },
            ),
        )
    }

    pub fn player_commands_land_battle(&self) -> bool {
        self.land_battle_in_progress() && self.player_directs_land_team(LandTeam::Friendly)
    }

    pub fn needs_land_deployment(&self, cell: MilitaryCell) -> bool {
        self.land_battle_record().is_none_or(|state| state.battle.outcome.is_some() && state.cell() != cell)
    }

    pub fn start_land_battle(&mut self, cell: MilitaryCell, battle: LandBattle) -> io::Result<()> {
        if !self.needs_land_deployment(cell) { return Err(invalid("land exercise already deployed")); }
        self.deploy_land_battle(cell, battle, None)
    }

    pub(super) fn start_army_field_battle(&mut self, cell: MilitaryCell, battle: LandBattle) -> io::Result<()> {
        self.deploy_land_battle(cell, battle, None)
    }

    /// Deploy from the official military selection and the same spatial index
    /// used for the board. Governments must already control a formal district.
    pub fn start_land_engagement(
        &mut self, cell: MilitaryCell, target: [f64; 2], attacking_team: LandTeam,
        attacking_government_org_id: &str, terrain: &BattlefieldTerrain, battle: LandBattle,
    ) -> io::Result<()> {
        let objective = self.world_military_cell_at(target, 1).filter(|objective| contains_objective(cell, *objective))
            .ok_or_else(|| invalid("occupation objective is outside the deployment cell"))?;
        let admin_id = terrain.world_site_at(target).and_then(|site| site.admin_id)
            .ok_or_else(|| invalid("occupation objective has no formal district"))?;
        self.start_registered_land_engagement(cell, objective, admin_id, attacking_team, attacking_government_org_id, battle)
    }

    pub(super) fn start_registered_land_engagement(
        &mut self, cell: MilitaryCell, objective: MilitaryCell, admin_id: AdminId, attacking_team: LandTeam,
        attacking_government_org_id: &str, battle: LandBattle,
    ) -> io::Result<()> {
        if !contains_objective(cell, objective) {
            return Err(invalid("occupation objective is outside the deployment cell"));
        }
        let defender = self.administrative_state.get(admin_id)
            .and_then(|row| row.controlling_government_org_id.as_deref())
            .filter(|controller| *controller != attacking_government_org_id)
            .ok_or_else(|| invalid("occupation objective has no different controlling government"))?;
        if !self.administrative_state.has_controller(attacking_government_org_id) {
            return Err(invalid("attacking government has no formal control record"));
        }
        let engagement = LandEngagement {
            objective, admin_id, attacking_team,
            attacking_government_org_id: attacking_government_org_id.to_owned(),
            defending_government_org_id: defender.to_owned(),
        };
        self.deploy_land_battle(cell, battle, Some(engagement))
    }

    fn deploy_land_battle(
        &mut self, cell: MilitaryCell, battle: LandBattle, engagement: Option<LandEngagement>,
    ) -> io::Result<()> {
        if !cell.is_valid() || !cell.region().is_valid() || self.land_battle_in_progress()
            || (cell.band.is_some() && cell.topology() != self.military_grid_topology())
            || !battle.validate() || battle.elapsed_steps() != 0 || battle.outcome.is_some()
        {
            return Err(io::Error::other("invalid land exercise deployment"));
        }
        let id = self.land_battle.as_ref().map_or(Some(1), |old| old.id.checked_add(1))
            .ok_or_else(|| invalid("land battle identifier overflow"))?;
        if let Some(previous) = self.land_battle.take() {
            self.land_battle_history.push(previous);
            self.compact_land_battle_reports();
        }
        self.land_battle = Some(WorldLandBattle {
            id,
            region: cell.region(),
            deployment_cell: Some(cell),
            settled_losses: [false; 2],
            started_minute: Some(self.clock.snapshot().total_minutes),
            ended_minute: None,
            ended_subminute_millis: 0,
            timing: Some(BattleTiming { clock: self.clock.snapshot(), elapsed_steps: 0 }),
            pending_minutes: 0,
            battle,
            engagement,
            contested: BTreeSet::new(),
            rail_exposed: BTreeSet::new(),
            control_change: None,
            parcel_events: Vec::new(),
        });
        Ok(())
    }

    pub fn finish_land_battle(&mut self) {
        if let Some(state) = &mut self.land_battle {
            if state.battle.outcome.is_none() {
                state.battle.conclude();
                state.record_end(self.clock);
                Self::clear_battle_contests(state, &mut self.administrative_state);
                self.file_bilateral_battle_result();
                self.end_army_contact(LandBattleOutcome::Disengaged);
            }
        }
    }

    pub fn advance_active_land_battle(
        &mut self, steps: u64, terrain: Option<(MilitaryCell, &BattlefieldTerrain)>, mut controls: LandBattleControls,
    ) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let Some(active) = self.land_battle.as_ref().filter(|state| state.battle.outcome.is_none()) else { return Ok(()); };
        let region = active.region;
        let active_id = active.id;
        let objective = active.engagement.as_ref().map(|e| (e.objective, e.admin_id));
        let board;
        let terrain = match terrain {
            Some((cell, terrain)) if cell == region => terrain,
            Some(_) => return Err(invalid("battle terrain belongs to another region")),
            None => {
                board = self.army_board(region, objective)?;
                &board
            }
        };
        if objective.is_some() && !terrain.has_world_sites() {
            return Err(io::Error::other("active land engagement world sites unavailable"));
        }
        let keys = match objective {
            Some((_, district)) => self.military_district_keys(district)?,
            None => BTreeSet::new(),
        };
        let mut modifiers = self.land_combat_modifiers();
        for _ in 0..steps {
            let previous = self.clock;
            let target = previous.after_fixed_steps(1)?;
            let result = if target.snapshot().total_minutes == previous.snapshot().total_minutes {
                self.clock = target;
                Ok(())
            } else {
                self.advance_migrated_domains_to(target, &BTreeMap::new())
            };
            if self.clock == target {
                if self.land_battle_record().is_none_or(|b| b.id != active_id || b.battle.outcome.is_some()) {
                    return result;
                }
                if previous.current_day() != self.clock.current_day() {
                    modifiers = self.land_combat_modifiers();
                }
                // A prior hit in this batch can remove an army's last effective
                // members while shots are still in flight.
                for (side, team) in modifiers.iter_mut().zip([LandTeam::Friendly, LandTeam::Opposing]) {
                    let unit = self.battle_army(team);
                    side.readiness = unit.map_or(BASIS_POINTS, |army| army.combat_readiness_bp());
                    side.service_firepower = unit.map_or(0, |army| self.service_firepower_bp(army));
                    side.defense = self.battle_army_id(team).zip(unit)
                        .map_or_else(Default::default, |(id, a)| self.field_defense(id, a));
                    if let Some(army) = unit {
                        let formation = army.formation_modifiers();
                        side.cavalry = formation.cavalry; side.artillery = formation.artillery;
                        side.armor = formation.armor; side.rail = formation.rail;
                        side.mobility_readiness = formation.mobility_readiness;
                    }
                }
                // A batch can cross a day boundary or lose its field officer
                // before the host has another chance to clear held controls.
                if controls.manual && self.battle_army_id(LandTeam::Friendly)
                    .is_some_and(|id| !self.player_commands_army(id)) {
                    controls = LandBattleControls::default();
                }
                controls = self.apply_land_step(terrain, controls, modifiers, &keys);
                self.apply_army_losses()?;
                if let Some(outcome) = self.land_battle().and_then(|b| b.outcome) {
                    self.finish_army_battle(outcome)?;
                    return result;
                }
            }
            result?;
        }
        Ok(())
    }

    fn finish_army_battle(&mut self, outcome: LandBattleOutcome) -> io::Result<()> {
        self.file_bilateral_battle_result();
        self.report_settled_land_battle(outcome);
        self.record_command_service(outcome);
        let result = match outcome {
            LandBattleOutcome::FriendlyVictory => Some((LandTeam::Opposing, LandTeam::Friendly)),
            LandBattleOutcome::OpposingVictory => Some((LandTeam::Friendly, LandTeam::Opposing)),
            _ => None,
        };
        if let Some((defeated, victorious)) = result {
            if let Some((loser, winner)) = self.battle_army_id(defeated).map(str::to_owned)
                .zip(self.battle_army_id(victorious).map(str::to_owned))
            {
                self.resolve_army_retreat(&loser, &winner)?;
            }
        }
        self.end_army_contact(outcome);
        self.refresh_naval_access()?;
        self.start_pending_army_battle()
    }

    // Only a participating formation can attest to its own settled loss. The
    // player newspaper, the opponent's damage and inactive roster slots are not evidence.
    fn file_bilateral_battle_result(&mut self) {
        let Some(state) = self.land_battle_record() else { return };
        let id = state.id;
        if no_settled_losses(&state.settled_losses) || self.armies.contact_battle_id() != Some(id) { return; }
        let Some((start, end)) = state.started_minute.zip(state.ended_minute) else { return };
        let Some((a, b)) = self.battle_army(LandTeam::Friendly).zip(self.battle_army(LandTeam::Opposing)) else { return };
        let (a, b) = (a.government.clone(), b.government.clone());
        let Some(pair) = self.bilateral_relation(&a, &b) else { return };
        if pair.conflict != super::organization_diplomacy::Conflict::War
            || start / super::MINUTES_PER_DAY < pair.conflict_changed_day.unwrap_or(0) { return; }
        let district = state.engagement.as_ref().map(|e| e.admin_id)
            .or_else(|| self.administrative_opening.district_at(state.cell().center_lon_lat()));
        let Some(from) = district.and_then(|d| self.administration().get(d)?.market_id.as_deref()) else { return };
        let receipts = [(LandTeam::Friendly, &a, &b), (LandTeam::Opposing, &b, &a)].map(|(team, side, other)| {
            if !state.has_settled_loss(team) { return None; }
            let polity = self.political_organization(side)?.opening_polity_id.as_deref()?;
            let capital = self.transport.network().capital_node(polity.trim_start_matches("state:"))?;
            let to = self.market_center_at(capital)?;
            let arrival = end.checked_add(self.market_quote_delay_minutes(&to, from)?.max(1))?;
            Some((side, other, arrival))
        });
        for (side, other, arrival) in receipts.into_iter().flatten() {
            self.diplomacy.file_own_loss(side, other, id, end, arrival);
        }
    }

    fn report_settled_land_battle(&mut self, outcome: LandBattleOutcome) {
        let Some(state) = self.land_battle_record() else { return };
        let id = state.id;
        let captured = state.control_change.is_some();
        let parties = if let Some(e) = &state.engagement {
            Some((Some(e.admin_id), Some(e.objective), e.attacking_government_org_id.clone(), e.defending_government_org_id.clone(), e.attacker_won(outcome)))
        } else {
            self.battle_army(LandTeam::Friendly).zip(self.battle_army(LandTeam::Opposing)).map(|(a,b)| {
                (self.administrative_opening.district_at(state.cell().center_lon_lat()), None,
                    a.government.clone(), b.government.clone(), outcome == LandBattleOutcome::FriendlyVictory)
            })
        };
        if let Some((district,objective,a,b,won)) = parties {
            let city = objective.and_then(|cell| self.administrative_opening.places.iter()
                .find(|(place, district_id)| Some(**district_id) == district && self.place_coordinates(place)
                    .and_then(|point| self.world_military_cell_at(point, cell.size_km)) == Some(cell)).map(|(place,_)|place.clone()));
            self.report_battle(id,district,city,&a,&b,won,captured,outcome);
        }
    }

    fn land_combat_modifiers(&self) -> [LandCombatModifiers; 2] {
        let parties = self.land_battle_record().and_then(WorldLandBattle::active_parties);
        [LandTeam::Friendly, LandTeam::Opposing].map(|team| {
            let army = self.battle_army(team);
            let owner = army.map(|army| army.government.as_str()).or_else(|| {
                parties.map(|(attacker, defender, attacking_team, _, _)| {
                    if team == attacking_team { attacker } else { defender }
                })
            });
            let Some(owner) = owner else { return LandCombatModifiers::default(); };
            let bonus = |target| self.technology_modifier_basis_points(owner, target).unwrap_or(0);
            LandCombatModifiers {
                communications: bonus(Modifier::MilitaryCommunications),
                observation: bonus(Modifier::MilitaryObservation),
                protection: bonus(Modifier::MilitaryProtection),
                service_firepower: army.map_or(0, |a| self.service_firepower_bp(a)),
                defense: self.battle_army_id(team).zip(army)
                    .map_or_else(Default::default, |(id, a)| self.field_defense(id, a)),
                ..army.map_or_else(LandCombatModifiers::default, |a| a.formation_modifiers())
            }
        })
    }

    fn apply_land_step(&mut self, terrain: &BattlefieldTerrain, controls: LandBattleControls,
        modifiers: [LandCombatModifiers; 2], keys: &BTreeSet<MilitaryCell>) -> LandBattleControls {
        self.review_active_engagement(controls.manual);
        let state = self.land_battle.as_mut().expect("active land battle");
        let mut impacts = Vec::new();
        let mut shell_hits=Vec::new();
        let administrative = &mut self.administrative_state;
        let region = state.region;
        let contests = &mut state.contested;
        let exposed = &mut state.rail_exposed;
        let mut rail_disruption = BTreeMap::<AdminId, u8>::new();
        let formal = state.engagement.is_some();
        let objective = state.engagement.as_ref().and_then(|e| {
            let key = match e.objective.size_km {
                1 => e.objective.parent()?,
                5 => e.objective,
                _ => return None,
            };
            Some((key, e.admin_id))
        });
        let mut extra_rounds=[0_i64;2];
        let mut sorties=[0_u64;2];
        let mut rockets=[false;2];
        let mut packets=[false;2];
        let mut wrecks=[None;2];
        let mut left_post = [false; 2];
        let mut in_flight=state.battle.projectiles.len();
        let controls = state.battle.advance_reporting(1, terrain, controls, modifiers, |activity| {
            if matches!(&activity,LandBattleActivity::Fired(_)){in_flight+=1;}
            let (position, impact, contact) = match activity {
                LandBattleActivity::Burst(team) => { extra_rounds[team_index(team)]+=1; return; }
                LandBattleActivity::Tank(team) => { sorties[team_index(team)]+=1; return; }
                LandBattleActivity::Rocket(team) => { rockets[team_index(team)]=true; return; }
                LandBattleActivity::Assault(team) => { packets[team_index(team)]=true; return; }
                LandBattleActivity::TankLost(team,p) => { wrecks[team_index(team)]=Some(region.local_to_lon_lat(p.map(f64::from))); return; }
                LandBattleActivity::LeftPost(team) => { left_post[team_index(team)] = true; return; }
                _ if !formal => return,
                LandBattleActivity::Fired(position) => (position, false, false),
                LandBattleActivity::Impact(position, artillery) => (position, artillery, true),
            };
            let lon_lat = region.local_to_lon_lat(position.map(f64::from));
            if MilitaryCell::at_with_topology(lon_lat, 50, region.topology()) != Some(region) { return; }
            if impact {shell_hits.push(lon_lat);}
            let Some(BattleWorldSite { admin_id, building_parcel }) = terrain.world_site_at(lon_lat) else { return; };
            if let Some(id) = admin_id.filter(|id| administrative.get(*id).is_some()) {
                if contests.insert(id) {
                    AdminStateTable::set_contested(administrative, id, true);
                }
                if contact && exposed.insert(id) { rail_disruption.insert(id, 1); }
            }
            if impact && objective.is_some_and(|(key, district)|
                key.size_km == 5 && keys.contains(&key) && admin_id == Some(district)
                && MilitaryCell::at_with_topology(lon_lat, 5, key.topology()) == Some(key)) {
                if let Some(parcel) = building_parcel.filter(|parcel| !parcel.city_id.trim().is_empty()) {
                    impacts.push(parcel);
                }
            }
        });
        let opening_spent=state.battle.projectiles.len()<in_flight;
        let mut control_changed = false;
        if let Some(outcome) = state.battle.outcome {
            if let Some(engagement) = state.engagement.as_ref().filter(|engagement| {
                engagement.attacker_won(outcome) && engagement.objective_is_held(&state.battle, terrain)
            }) {
                let change = engagement.control_change(self.clock.snapshot());
                if AdminStateTable::capture_site(administrative, &change, keys) == Some(true) {
                    if state.rail_exposed.contains(&change.admin_id) { rail_disruption.insert(change.admin_id, 2); }
                    state.control_change = Some(change);
                    control_changed = true;
                }
            }
            state.record_end(self.clock);
            Self::clear_battle_contests(state, administrative);
        } else if let Some(engagement) = &state.engagement {
            let id = engagement.admin_id;
            if !contests.contains(&id) && engagement.objective_is_held(&state.battle, terrain) {
                contests.insert(id);
                AdminStateTable::set_contested(administrative, id, true);
            }
        }
        for team in [LandTeam::Friendly, LandTeam::Opposing] {
            let used=extra_rounds[team_index(team)];
            if opening_spent {
                if let Some(id)=self.battle_army_id(team).map(str::to_owned){self.end_opening(&id);}
            }
            if rockets[team_index(team)] {
                if let Some(id)=self.battle_army_id(team).map(str::to_owned) {self.spend_rocket(&id);}
            }
            if packets[team_index(team)] {
                if let Some(id)=self.battle_army_id(team).map(str::to_owned) {self.spend_assault_packet(&id);}
            }
            if used>0 || sorties[team_index(team)]>0 {
                if let Some(id)=self.battle_army_id(team).map(str::to_owned) {
                    let stores=&mut self.armies.units.get_mut(&id).unwrap().ordnance.field_stores_milli;
                    if let Some(rounds)=stores.get_mut("ammunition") { *rounds-=used; }
                    self.record_tank_use(&id,sorties[team_index(team)]);
                }
            }
            if let Some(point)=wrecks[team_index(team)] {
                if let Some(id)=self.battle_army_id(team).map(str::to_owned) {
                    self.record_tank_loss(&id,point);
                }
            }
            if left_post[team_index(team)] {
                if let Some(id) = self.battle_army_id(team).map(str::to_owned) {
                    self.armies.units.get_mut(&id).unwrap().leave_post();
                }
            }
        }
        if !rail_disruption.is_empty() { self.record_rail_disruption(&rail_disruption); }
        if !shell_hits.is_empty() {self.record_bridge_hits(&shell_hits);}
        for parcel in impacts {
            if !self.city_parcel_is_damaged(&parcel) {
                self.record_parcel_event(parcel.clone(), BuildingState::Damaged);
                self.note_war_bay(&parcel);
            }
        }
        if control_changed {
            self.refresh_crisis_response_governments();
            self.refresh_transport_technology();
        }
        controls
    }

    fn clear_battle_contests(state: &mut WorldLandBattle, administrative: &mut std::sync::Arc<AdminStateTable>) {
        state.rail_exposed.clear();
        for id in std::mem::take(&mut state.contested) {
            AdminStateTable::set_contested(administrative, id, false);
        }
    }

    fn recent_parcel_battle_events<'a>(&'a self, parcel: &'a CityParcelId)
        -> impl DoubleEndedIterator<Item = &'a CityParcelBattleEvent> {
        self.land_battle_history.iter().chain(self.land_battle.iter())
            .flat_map(|record| record.parcel_events.iter()).filter(move |event| &event.parcel == parcel)
    }

    pub(super) fn city_parcel_battle_event_count(&self, parcel: &CityParcelId, through: Option<i64>) -> usize {
        let retired = self.retired_land_battles.parcel(parcel).map_or(0, |p| match through {
            Some(at) if at < p.latest.at.total_minutes => p.at_occupancy.get(&at).copied().unwrap_or(0),
            _ => p.events,
        });
        retired.saturating_add(self.recent_parcel_battle_events(parcel)
            .take_while(|event| through.is_none_or(|at| event.at.total_minutes <= at)).count())
    }

    pub fn city_parcel_is_damaged(&self, parcel: &CityParcelId) -> bool {
        let occupancy = self.construction_records().find(|record| &record.project.parcel == parcel && record.phase().holds_parcel())
            .map(|record| (record.prior_parcel_events.unwrap_or(0), record.transitions[0].minute))
            .or_else(|| self.military_reserve_uses().find(|(_, row)| &row.parcel == parcel && row.released.is_none())
                .map(|(_, row)| (row.prior_parcel_events, row.occupied_minute)));
        let (skip, start) = occupancy.unwrap_or((0, 0));
        let count = self.city_parcel_battle_event_count(parcel, None);
        count > skip && self.city_parcel_battle_event(parcel).is_some_and(|event|
            event.at.total_minutes >= start && event.building == BuildingState::Damaged)
    }

    pub fn city_parcel_battle_event<'a>(&'a self, parcel: &'a CityParcelId) -> Option<&'a CityParcelBattleEvent> {
        self.recent_parcel_battle_events(parcel).next_back()
            .or_else(|| self.retired_land_battles.parcel(parcel).map(|p| &p.latest))
    }

    pub(super) fn historic_battle_id(&self, id: u64) -> bool {
        id <= self.land_battle_history.last().map_or(self.retired_land_battles.through_id, |b| b.id)
    }

    pub(super) fn archived_landing_battle(&self, id: u64) -> Option<ArchivedLandingBattle> {
        self.retired_land_battles.landings.get(&id).copied()
    }

    pub(super) fn trim_archived_landings(&mut self) {
        if self.retired_land_battles.landings.is_empty() { return; }
        let live: BTreeSet<_> = self.amphibious_landings().values().filter(|row| matches!(
            row.status,
            super::navy::LandingStatus::Withdrawing | super::navy::LandingStatus::Captured | super::navy::LandingStatus::Interned,
        )).filter_map(|row| row.battle_id).collect();
        self.retired_land_battles.landings.retain(|id, _| live.contains(id));
    }

    pub(super) fn compact_land_battle_reports(&mut self) {
        let retired_through = self.retired_land_battles.through_id;
        // Transitional readers retained some previously archived control rows
        // for old territory replay. Native checkpoints already own those effects.
        self.land_battle_history.retain(|b| b.id > retired_through);
        let discard = self.land_battle_history.len().saturating_sub(BATTLE_REPORT_WINDOW);
        if discard == 0 { return; }
        let through_id = self.land_battle_history[discard - 1].id;
        let mut starts = BTreeMap::<CityParcelId, BTreeSet<i64>>::new();
        for record in self.construction_records() {
            if let Some(start) = record.transitions.first() {
                starts.entry(record.project.parcel.clone()).or_default().insert(start.minute);
            }
        }
        for (_, reserve) in self.military_reserve_uses() {
            starts.entry(reserve.parcel.clone()).or_default().insert(reserve.occupied_minute);
        }
        let referenced_landings: BTreeSet<_> = self.amphibious_landings().values().filter(|row| matches!(
            row.status,
            super::navy::LandingStatus::Withdrawing | super::navy::LandingStatus::Captured | super::navy::LandingStatus::Interned,
        )).filter_map(|row| row.battle_id).collect();
        let archive = &mut self.retired_land_battles;
        archive.landings.retain(|id, _| referenced_landings.contains(id));
        for mut battle in self.land_battle_history.drain(..discard) {
            if referenced_landings.contains(&battle.id) && battle.battle.outcome.is_some() && battle.control_change.is_none() {
                archive.landings.insert(battle.id, ArchivedLandingBattle {
                    cell: battle.cell(), ended_minute: battle.ended_minute.unwrap_or(0),
                });
            }
            for event in std::mem::take(&mut battle.parcel_events) {
                let time = event.at.total_minutes;
                let index = archive.parcels.binary_search_by(|p| p.latest.parcel.cmp(&event.parcel));
                match index {
                    Ok(index) => {
                        let p = &mut archive.parcels[index];
                        let keys = starts.get(&event.parcel);
                        p.at_occupancy.retain(|at, _| keys.is_some_and(|keys| keys.contains(at)));
                        if let Some(keys) = keys.filter(|_| p.latest.at.total_minutes <= time) {
                            for &at in keys.range(p.latest.at.total_minutes..time) {
                                p.at_occupancy.insert(at, p.events);
                            }
                        }
                        p.events += 1;
                        p.latest = event;
                    }
                    Err(index) => {
                        // Before the first ever effect, the inferred count is zero.
                        archive.parcels.insert(index, ParcelBattleSnapshot {
                            latest: event, events: 1, at_occupancy: BTreeMap::new(),
                        });
                    }
                }
            }
        }
        archive.through_id = through_id;
    }

    /// Called by the formal construction system after repair work completes.
    /// The damage timestamp identifies the work being repaired across retries.
    pub fn record_city_parcel_repair(&mut self, parcel: &CityParcelId, damaged_at: ClockSnapshot) -> bool {
        self.repair_parcel_at(parcel,damaged_at,self.clock.snapshot())
    }

    // Zero denotes the parcel checkpoint of a retired report. A later battle
    // cannot receive a repair entry from an unrelated engagement.
    fn repair_report(&self,parcel:&CityParcelId,damaged_at:ClockSnapshot)->Option<u64>{
        if !self.city_parcel_is_damaged(parcel) || !self.city_parcel_battle_event(parcel).is_some_and(|event| {
            event.building == BuildingState::Damaged && event.at == damaged_at
        }) {
            return None;
        }
        if let Some(b)=self.land_battle_history.iter().chain(&self.land_battle).rev()
            .find(|b|b.parcel_events.iter().any(|e|e.parcel==*parcel)){
            return Some(b.id);
        }
        self.retired_land_battles.parcel(parcel).filter(|p|p.events<usize::MAX-1).map(|_|0)
    }

    pub(super) fn repair_report_matches(&self,parcel:&CityParcelId,damaged_at:ClockSnapshot,id:u64)->bool{
        self.repair_report(parcel,damaged_at).is_some_and(|b|b==id || b==0 && id<=self.retired_land_battles.through_id)
    }

    pub(super) fn repair_parcel_at(&mut self,parcel:&CityParcelId,damaged_at:ClockSnapshot,at:ClockSnapshot)->bool{
        let Some(id)=self.repair_report(parcel,damaged_at) else{return false};
        let (Ok(finish),Ok(hit))=(GameClock::restore(at),GameClock::restore(damaged_at)) else{return false};
        if finish.fixed_steps_since(hit)<0{return false;}
        let event=CityParcelBattleEvent{parcel:parcel.clone(),at,building:BuildingState::Standing};
        if id!=0{
            let Some(b)=self.land_battle_history.iter_mut().chain(&mut self.land_battle).find(|b|b.id==id) else{return false};
            b.parcel_events.push(event);
        }else{
            // Preserve the same sparse occupancy counts that normal report
            // compaction would have recorded between the two events.
            let starts=self.construction_records().filter(|r|&r.project.parcel==parcel)
                .filter_map(|r|r.transitions.first().map(|t|t.minute))
                .chain(self.military_reserve_uses().filter(|(_,r)|&r.parcel==parcel).map(|(_,r)|r.occupied_minute))
                .filter(|m|(damaged_at.total_minutes..at.total_minutes).contains(m)).collect::<Vec<_>>();
            let rows=&mut self.retired_land_battles.parcels;
            let Ok(i)=rows.binary_search_by(|p|p.latest.parcel.cmp(parcel)) else{return false};
            let p=&mut rows[i];
            for m in starts{p.at_occupancy.insert(m,p.events);}
            p.events+=1;
            p.latest=event;
        }
        self.parcel_revision=super::next_parcel_revision();
        true
    }

    fn record_parcel_event(&mut self, parcel: CityParcelId, building: BuildingState) {
        self.parcel_revision = super::next_parcel_revision();
        let state = self.land_battle.as_mut().expect("land battle with parcel history");
        state.parcel_events.push(CityParcelBattleEvent { parcel, at: self.clock.snapshot(), building });
    }

    pub(super) fn validate_land_battle_grid_topology(&self) -> io::Result<()> {
        let topology = self.military_grid_topology();
        let matches = |cell: MilitaryCell| cell.band.is_some() && cell.topology() == topology;
        let same_grid = |state: &WorldLandBattle| {
            if state.region.band.is_none() {
                // Existing Lambert exercises have no campaign objective, control effect,
                // or versioned cells. Keep their original fixed-metre terrain frame.
                state.cell().band.is_none() && state.engagement.is_none() && state.control_change.is_none()
            } else {
                matches(state.region) && matches(state.cell())
                    && state.engagement.as_ref().is_none_or(|e| matches(e.objective))
                    && state.control_change.as_ref().is_none_or(|c| matches(c.objective))
            }
        };
        if self.land_battle.iter().chain(&self.land_battle_history).any(|state| !same_grid(state))
            // Older saves can have a stale Lambert archive row until orphan trimming.
            // Its type is Legacy; linked coastal landings still validate a banded target.
            || self.retired_land_battles.landings.values().any(|landing| landing.cell.topology() != topology)
        {
            return Err(invalid("saved land battle uses a different military grid topology"));
        }
        Ok(())
    }

    pub(super) fn restore_land_battles(
        &mut self, mut current: Option<WorldLandBattle>, mut history: Vec<WorldLandBattle>,
    ) -> io::Result<()> {
        let through = self.retired_land_battles.through_id;
        let mut previous_control_id = 0;
        let mut last_recent_id = through;
        let historical_count = history.len();
        for (index, battle) in history.iter_mut().chain(current.iter_mut()).enumerate() {
            let expected = if through != 0 && battle.id <= through {
                if index == historical_count || battle.id <= previous_control_id || last_recent_id != through
                    || battle.control_change.is_none() || !battle.parcel_events.is_empty()
                {
                    return Err(invalid("invalid saved retained battle-control record"));
                }
                previous_control_id = battle.id;
                battle.id
            } else {
                last_recent_id = last_recent_id.checked_add(1)
                    .ok_or_else(|| invalid("invalid saved land battle identifier"))?;
                last_recent_id
            };
            if !battle.restore(expected, self.clock) { return Err(invalid("invalid saved land battle")); }
            if battle.engagement.as_ref().is_some_and(|engagement| self.administrative_state.get(engagement.admin_id).is_none())
                || battle.contested.iter().any(|&id| !self.administrative_state.get(id).is_some_and(|row| row.contested))
            {
                return Err(invalid("saved land engagement references inconsistent administration"));
            }
        }
        if history.iter().any(|state| state.battle.outcome.is_none()) || (current.is_none() && (!history.is_empty() || !self.retired_land_battles.is_empty())) {
            return Err(invalid("inconsistent land battle history"));
        }
        self.land_battle = current;
        self.land_battle_history = history;
        Ok(())
    }
}

// Arrange earlier site victories so this test's final engagement crosses
// the occupation threshold, rather than having one battle flip a district.
#[cfg(test)]
pub(super) fn stage_previous_site_victories(
    world: &mut InitialWorld, admin_id: AdminId, objective: MilitaryCell, victor: &str,
) {
    let key = if objective.size_km == 1 { objective.parent().unwrap() } else { objective };
    let keys = world.military_district_keys(admin_id).unwrap();
    assert!(keys.contains(&key), "unregistered final objective: {key:?}; sites: {keys:?}");
    let defender = world.administration().get(admin_id).unwrap()
        .controlling_government_org_id.clone().unwrap();
    for site in keys.iter().copied().filter(|site| *site != key).take(keys.len() / 2) {
        let change = BattleControlChange {
            admin_id, objective: site, previous_government_org_id: defender.clone(),
            controlling_government_org_id: victor.into(), at: world.clock.snapshot(),
        };
        assert_eq!(AdminStateTable::capture_site(&mut world.administrative_state, &change, &keys),
            Some(false), "occupation below majority must not flip the district");
    }
    assert_eq!(world.administration().get(admin_id).unwrap()
        .controlling_government_org_id.as_deref(), Some(defender.as_str()));
}

#[cfg(test)]
#[path = "formal_army/battle_tech_tests.rs"]
mod battle_tech_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{administrative::{AdministrativeOpening, Occupation}, formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};

    #[test]
    fn land_engagement_writes_global_admin_control_and_city_parcel_events() {
        let cases = [
            ("new_york", [-74.006, 40.713], 257, 50),
            ("cairo", [31.235, 30.044], 516, 25),
            ("tokyo", [139.767, 35.681], 9544, 5),
            ("sydney", [151.209, -33.869], 1027, 1),
        ];
        let mut regions = Vec::new();
        let mut rows = Vec::new();
        let attacker = "organization:gov_empire_of_japan";
        // Keep legacy unregistered controllers in the other three fixture districts.
        let defender = |city: &str| if city == "new_york" { "organization:gov_united_states_1900".into() }
            else { format!("government:{city}") };
        let mut register = |name: &str, id: u16, government: &str| {
            // The registered office validates a real seat against its historical district.
            let region = if name == "tokyo" { "administrative_region:codh_jp_13" } else { name };
            regions.push(serde_json::json!({ "id": region, "admin_id": id }));
            rows.push(serde_json::json!({ "region_id": region, "admin_id": id, "state": {
                "legal_polity_id": format!("state:{name}"), "controlling_government_org_id": government,
                "occupation": "unoccupied"
            }}));
        };
        register("attacker_home", 1, attacker);
        for (city, _, id, _) in cases { register(city, id, &defender(city)); }
        let places: BTreeMap<_,_> = cases.iter().map(|(city,_,id,_)| (format!("place:{city}"),*id)).collect();
        let asset = serde_json::json!({ "admin": regions, "admin_state": rows, "administrative_places": places });
        let path = std::env::temp_dir().join(format!("wwo-land-engagement-{}.json", std::process::id()));
        std::fs::write(&path, serde_json::to_vec(&asset).unwrap()).unwrap();
        let opening = AdministrativeOpening::open(&path);
        std::fs::remove_file(&path).unwrap();
        let mut bootstrap = WorldBootstrap::load().unwrap();
        bootstrap.administrative_opening = opening.unwrap().into();

        for (city, coordinates, id, scale) in cases {
            let mut world = bootstrap.create("empire_of_japan").unwrap();
            let coordinates = world.place_coordinates(&format!("place:{city}")).unwrap_or(coordinates);
            // The fixture and formal action must speak the same world's map addresses.
            let topology = world.military_grid_topology();
            let site = world.world_military_cell_at(coordinates, 5).unwrap();
            let target = site.center_lon_lat();
            let objective = world.world_military_cell_at(target, 1).unwrap();
            assert_eq!(objective.parent(), Some(site));
            let cell = world.world_military_cell_at(coordinates, scale.max(5)).unwrap();
            let region = objective.region();
            let id = AdminId::from_pixel(id).unwrap();
            let parcel = CityParcelId { city_id: city.into(), parcel_id: [34, -6] };
            let [x, z] = region.local_at(target).unwrap();
            let site_parcel = parcel.clone();
            let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap()
                .with_world_sites(move |point| BattleWorldSite {
                    admin_id: (MilitaryCell::at_with_topology(point, 5, topology) == Some(site)).then_some(id),
                    building_parcel: region.local_at(point).filter(|[px, pz]| {
                        (px - x).abs() < 10. && (1. ..10.).contains(&(pz - z))
                    }).map(|_| site_parcel.clone()),
                });
            let mut battle = LandBattle::new([x, z]);
            let loser = battle.units.iter().position(|unit| unit.team == LandTeam::Opposing).unwrap();
            for unit in &mut battle.units { unit.health = 0; }
            battle.units[0].position = [x, z];
            battle.units[0].health = 100;
            battle.units[loser].position = [x, z + if z > 25_000. { -1_300. } else { 1_300. }];
            battle.units[loser].health = 30;
            battle.units[loser].ammo = 0;
            let mut ordinary = bootstrap.create("empire_of_japan").unwrap();
            let mut infantry = battle.clone();
            infantry.units[loser].position = [x,z + 8.];
            ordinary.start_land_engagement(cell, target, LandTeam::Friendly, attacker, &terrain, infantry).unwrap();
            ordinary.advance_active_land_battle(1, Some((region, &terrain)), LandBattleControls {
                manual: true, fire_once: true, ..Default::default()
            }).unwrap();
            assert!(ordinary.city_parcel_battle_event(&parcel).is_none());
            // This authored scenario supplies an explicit source identity.
            // Mixed or unidentified strategic forces receive no such label.
            battle.units[0].artillery = true;
            stage_previous_site_victories(&mut world, id, objective, attacker);
            world.start_land_engagement(cell, target, LandTeam::Friendly, attacker, &terrain, battle).unwrap();

            if city == "new_york" {
                use crate::formal_bootstrap::organization_diplomacy::{DiplomaticAction, DiplomaticOrder};
                let order = |id: String, decision| DiplomaticOrder {
                    id, issuer: attacker.into(), counterparty: defender(city), decision,
                };
                let goals = |w: &InitialWorld| serde_json::to_value(w.land_battle().unwrap()).unwrap()["destinations"].clone();
                let initial = goals(&world);
                world.review_active_engagement(false);
                assert_eq!(goals(&world), initial);
                world.apply_diplomatic_order(order(world.next_diplomatic_order_id(), DiplomaticAction::DeclareWar)).unwrap();
                world.review_active_engagement(false);
                assert_ne!(goals(&world), initial);
                assert_eq!(world.active_opponent(attacker), Some(defender(city).as_str()));
                let mut ceasefire = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
                ceasefire.apply_diplomatic_order(order(ceasefire.next_diplomatic_order_id(), DiplomaticAction::Armistice { until_day: None })).unwrap();
                assert_eq!(ceasefire.land_battle().unwrap().outcome, Some(LandBattleOutcome::Disengaged));
                assert!(ceasefire.land_battle_record().unwrap().control_change().is_none());
                assert!(ceasefire.active_opponent(attacker).is_none());
            }
            let idle = LandBattleControls { manual: true, ..Default::default() };
            world.advance_active_land_battle(1, Some((region, &terrain)), idle).unwrap();
            assert!(world.administration().get(id).unwrap().contested, "{city}");
            assert!(world.land_battle_record().unwrap().control_change().is_none());
            assert!(world.city_parcel_battle_event(&parcel).is_none());

            let restore = |world: &InitialWorld| bootstrap.restore_native(
                serde_json::from_value(world.snapshot()).unwrap(),
            ).unwrap();
            let mut world = restore(&world);
            assert!(world.administration().get(id).unwrap().contested, "{city}");
            world.land_battle_mut().unwrap().units[loser].position = [x, z + 8.];
            world.advance_active_land_battle(1, Some((region, &terrain)), LandBattleControls {
                fire_once: true, ..idle
            }).unwrap();

            let state = world.administration().get(id).unwrap();
            assert!(!state.contested, "{city}");
            assert_eq!(state.occupation, Occupation::Occupied);
            assert_eq!(state.legal_polity_id, Some(format!("state:{city}")));
            assert_eq!(state.controlling_government_org_id.as_deref(), Some(attacker));
            let record = world.land_battle_record().unwrap();
            assert_eq!(record.battle.outcome, Some(LandBattleOutcome::FriendlyVictory));
            let changed = record.control_change().unwrap().clone();
            assert_eq!((changed.admin_id, changed.objective), (id, objective));
            assert_eq!(changed.previous_government_org_id, defender(city));
            assert_eq!(record.parcel_events().len(), 1);
            let damage = world.city_parcel_battle_event(&parcel).unwrap();
            assert_eq!(damage.building, BuildingState::Damaged);
            let damaged_at = damage.at;
            assert_eq!(damaged_at, changed.at);

            let mut world = restore(&world);
            assert_eq!(world.land_battle_record().unwrap().control_change(), Some(&changed));
            assert!(world.record_city_parcel_repair(&parcel, damaged_at));
            assert!(!world.record_city_parcel_repair(&parcel, damaged_at));
            let world = restore(&world);
            assert_eq!(world.city_parcel_battle_event(&parcel).unwrap().building, BuildingState::Standing);
            assert_eq!(world.land_battle_record().unwrap().parcel_events().len(), 2);
        }
    }

    #[test]
    fn realtime_battle_steps_cross_midnight_once_and_resume_exactly() {
        let cell = MilitaryCell::at([4.074, 48.297], 50).unwrap();
        let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap();
        let bootstrap = WorldBootstrap::load().unwrap();
        let open = || {
            let mut world = bootstrap.create("country_fra").unwrap();
            world.advance_migrated_domains(MINUTES_PER_DAY - 1, &BTreeMap::new()).unwrap();
            world.clock = world.clock.after_fixed_steps(1_181).unwrap();
            world.start_land_battle(cell, LandBattle::new([0., 0.])).unwrap();
            world
        };
        let controls = LandBattleControls::default();
        let snapshot = |world: &InitialWorld| serde_json::to_vec(world.land_battle_record().unwrap()).unwrap();
        let mut continuous = open();
        continuous.advance_active_land_battle(24, Some((cell, &terrain)), controls).unwrap();
        let mut resumed = open();
        for steps in [1, 2, 4, 4, 4, 3] {
            resumed.advance_active_land_battle(steps, Some((cell, &terrain)), controls).unwrap();
        }
        assert_eq!(resumed.clock.snapshot().subminute_millis, 59_950);
        assert_eq!(resumed.macro_economy().last_settlement_hour(), 0);
        let clock_json = serde_json::to_vec(&resumed.clock.snapshot()).unwrap();
        resumed.clock = GameClock::restore(serde_json::from_slice(&clock_json).unwrap()).unwrap();
        let battle = serde_json::from_slice(&snapshot(&resumed)).unwrap();
        resumed.restore_land_battles(Some(battle), Vec::new()).unwrap();
        resumed.advance_active_land_battle(1, Some((cell, &terrain)), controls).unwrap();
        assert_eq!(resumed.clock.snapshot().total_minutes, MINUTES_PER_DAY);
        assert_eq!(resumed.clock.snapshot().subminute_millis, 0);
        assert_eq!(resumed.macro_economy().last_settlement_hour(), 24);
        let market = |world: &InitialWorld| {
            world.macro_economy().markets()["qing_empire"].commodities["potatoes"].inventory
        };
        let inventory = market(&resumed);
        for steps in [4, 1] {
            resumed.advance_active_land_battle(steps, Some((cell, &terrain)), controls).unwrap();
        }
        assert_eq!(market(&resumed), inventory);
        assert_eq!(market(&continuous), inventory);
        assert_eq!(resumed.clock, continuous.clock);
        assert_eq!(resumed.clock.snapshot().subminute_millis, 250);
        assert_eq!(resumed.land_battle().unwrap().elapsed_steps(), 24);
        assert_eq!(snapshot(&resumed), snapshot(&continuous));
        resumed.finish_land_battle();
        let mut ended: WorldLandBattle = serde_json::from_slice(&snapshot(&resumed)).unwrap();
        assert_eq!(ended.ended_subminute_millis, 250);
        resumed.advance_migrated_domains(15, &BTreeMap::new()).unwrap();
        assert_eq!(resumed.clock.snapshot().subminute_millis, 250);
        assert!(ended.restore(1, resumed.clock));
    }

    #[test]
    fn previous_rust_battle_keeps_elapsed_steps_and_uses_realtime_after_load() {
        let cell = MilitaryCell::at([4.074, 48.297], 50).unwrap();
        let terrain = BattlefieldTerrain::from_game_parcels(50_000, vec![Default::default(); 4]).unwrap();
        let controls = LandBattleControls::default();
        let mut legacy = WorldLandBattle {
            id: 1,
            region: cell,
            deployment_cell: Some(cell),
            settled_losses: [false; 2],
            started_minute: Some(0),
            ended_minute: None,
            ended_subminute_millis: 0,
            timing: None,
            pending_minutes: 2,
            battle: LandBattle::new([0., 0.]),
            engagement: None,
            contested: BTreeSet::new(),
            rail_exposed: BTreeSet::new(),
            control_change: None,
            parcel_events: Vec::new(),
        };
        legacy.battle.advance_steps(20, &terrain, controls);
        let mut old = serde_json::to_value(&legacy).unwrap();
        old.as_object_mut().unwrap().remove("ended_subminute_millis");
        let mut world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        world.advance_migrated_domains(62, &BTreeMap::new()).unwrap();
        world.restore_land_battles(Some(serde_json::from_value(old).unwrap()), vec![]).unwrap();
        world.advance_active_land_battle(4, Some((cell, &terrain)), controls).unwrap();
        assert_eq!(world.clock.snapshot().total_minutes, 62);
        assert_eq!(world.clock.snapshot().subminute_millis, 200);
        assert_eq!(world.land_battle().unwrap().elapsed_steps(), 24);
        let mut resumed: WorldLandBattle = serde_json::from_value(serde_json::to_value(world.land_battle_record()).unwrap()).unwrap();
        assert!(resumed.restore(1, world.clock));
    }
}
