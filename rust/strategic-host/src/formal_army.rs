//! Strategic orders and service on the formal world clock.
use super::tech::Modifier;
use super::{invalid, local_id, organization_diplomacy::Conflict, InitialWorld};
use crate::{
    administrative::AdminId,
    formal_bootstrap::market_party::OrgId,
    formal_service::ServiceTarget,
    org_core::Organizations,
    land_battle::{LandBattle, LandBattleOutcome, LandTeam},
    military_grid::{GridTopology, MilitaryCell},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
};

#[path = "formal_army/aviation.rs"]
mod aviation;
#[path = "formal_army/board.rs"]
mod board;
pub use board::StaffSiteIndex;
pub use board::facts::StaffReadings;
#[path = "formal_army/condition.rs"]
mod condition;
#[path = "formal_army/care.rs"]
mod care;
#[path = "formal_army/occupation.rs"]
mod occupation;
#[path = "resource_layers/battlefield_salvage.rs"]
pub mod battlefield_salvage;
#[path = "formal_army/supply.rs"]
mod supply;
pub use condition::{ArmyCondition, TacticalLoss};
#[path = "formal_army/organization.rs"]
mod organization;
#[path = "formal_army/player_service.rs"]
mod player_service;
pub use player_service::{ArmyDirective, ArmyPosture, SupplyPriority, ArmyBargain, ArmyMandate, Desertion};
#[path = "formal_army/composition.rs"]
mod composition;
#[path = "formal_army/formation_orders.rs"]
mod formation_orders;
#[path = "formal_army/arms_trade.rs"]
mod arms_trade;
#[path = "formal_army/ordnance.rs"]
mod ordnance;
#[path = "formal_army/supply_batch.rs"]
mod supply_batch;
#[path = "formal_army/motor.rs"]
mod motor;
#[path = "formal_army/rearm.rs"]
mod rearm;
#[path = "formal_army/service_equipment.rs"]
mod service_equipment;
#[path = "formal_army/adoption.rs"]
mod adoption;
#[path = "formal_army/sections.rs"]
mod sections;
#[path = "formal_army/field_defense.rs"]
mod field_defense;
#[path = "formal_army/opening.rs"]
mod opening;
pub(super) use rearm::{ArsenalOffer, ShiftOffers};
#[path = "formal_army/rations.rs"]
mod rations;
pub use rations::{RationIssue, RationLot};
#[path = "formal_army/exhaustion.rs"]
mod exhaustion;
pub use composition::ArmyComposition;
pub use ordnance::{ArmyOrdnance, MILITARY_GOODS};
pub use exhaustion::{WarExhaustion, DistrictWarEffects};

#[cfg(test)]
#[path = "formal_army/tests.rs"]
mod tests;
#[cfg(test)]
pub(in crate::formal_bootstrap) use tests::wave5::settle_opening_fronts;

#[cfg(test)]
#[path = "formal_army/player_service_tests.rs"]
mod player_service_tests;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ArmySupply {
    Connected,
    CutOff,
    // Old native slots used location flags. Resolve them against the restored world.
    #[serde(skip_serializing)]
    HomeDistrict,
    #[serde(skip_serializing)]
    InField,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StrategicArmy {
    /// Stable military unit identity, separate from the sovereign that commands it.
    #[serde(default = "OrgId::legacy_army", rename = "military_org")]
    pub organization: OrgId,
    /// Preserve the old wire key for the sovereign in legacy saves.
    #[serde(rename = "organization")]
    pub government: String,
    pub recruiting_place: String,
    pub district: AdminId,
    pub pool: String,
    pub strength: u64,
    #[serde(default)]
    pub composition: Option<ArmyComposition>,
    #[serde(default)]
    pub ordnance: ArmyOrdnance,
    pub morale: u8,
    pub supply: ArmySupply,
    #[serde(default)]
    pub condition: ArmyCondition,
    pub cell: MilitaryCell,
    point: [f64; 2],
    pub destination: Option<MilitaryCell>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ArmySide {
    id: String,
    members: u64,
    slots: u8,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Contact {
    pub(super) battle_id: u64,
    attacker: ArmySide,
    defender: Option<ArmySide>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ArmyBook {
    #[serde(default,skip_serializing_if="care::Book::empty")]
    care:care::Book,
    #[serde(default,skip_serializing_if="aviation::AirSection::empty")]
    air:aviation::AirSection,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    formations:BTreeMap<String,formation_orders::Order>,
    #[serde(default,skip_serializing_if="motor::Book::empty")]
    motors:motor::Book,
    pub(super) units: BTreeMap<String, StrategicArmy>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    occupation_duties: BTreeMap<AdminId, occupation::DistrictDuty>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colonial_review_day: Option<i64>,
    #[serde(default, rename = "military_organizations", skip_serializing)]
    pub(super) legacy_organizations: Option<Organizations>,
    #[serde(skip)]
    tactical_losses: VecDeque<TacticalLoss>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    directives: BTreeMap<String, ArmyDirective>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    field_visibility: BTreeMap<String, FieldVisibility>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    troop_transits: BTreeMap<u64, composition::TroopTransit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    desertions: Vec<Desertion>,
    #[serde(default)]
    war: exhaustion::WarBook,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    local_arsenals: BTreeMap<String, BTreeMap<AdminId, rearm::Arsenal>>,
    #[serde(default)]
    depots: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    arms_contracts: BTreeMap<u64, arms_trade::Consignment>,
    #[serde(default, skip_serializing_if = "battlefield_salvage::SalvageBook::is_empty")]
    salvage: battlefield_salvage::SalvageBook,
    pub(super) pending: VecDeque<String>,
    #[serde(default, rename = "contacts", with = "condition::contacts")]
    contact: BTreeMap<MilitaryCell, Contact>,
    #[serde(default, rename = "contact", skip_serializing_if = "Option::is_none")]
    legacy_contact: Option<Contact>,
    #[serde(skip)]
    cache: board::BoardCache,
}

// An explicit field order survives a change to the organization's charter.
// Units without one follow their ordinary public recruiting status.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum FieldVisibility {
    Concealed,
    Announced,
}

impl ArmyBook {
    fn active_contact(&self) -> Option<&Contact> {
        self.contact.values().find(|c| c.battle_id != 0)
    }

    pub(super) fn contact_battle_id(&self) -> Option<u64> {
        self.active_contact().map(|contact| contact.battle_id)
    }

    pub(super) fn contains_target(&self, target: &ServiceTarget) -> bool {
        matches!(target, ServiceTarget::Strategic(id) if self.units.contains_key(id)
            || composition::TroopTransit::target_booking(id).is_some_and(|n| self.troop_transits.contains_key(&n)))
    }

    pub(super) fn engaged(&self, id: &str) -> bool {
        self.contact.values().any(|c| c.attacker.id == id || c.defender.as_ref().is_some_and(|d| d.id == id))
    }
}

fn strategic(cell: MilitaryCell) -> bool {
    cell.band.is_some() && matches!(cell.size_km, 5 | 25 | 50) && cell.is_valid()
}

fn same_space(a: MilitaryCell, b: MilitaryCell) -> bool {
    let (small, large) = if a.size_km < b.size_km {
        (a, b)
    } else {
        (b, a)
    };
    std::iter::successors(Some(small), |c| c.parent()).any(|c| c == large)
}

// Scenario movement assumption: 25 ground kilometres per day before the
// existing communications, formation and equipment modifiers. Display scale
// chooses a destination only; every movement leg has the same physical budget.
const DAILY_MARCH_METRES: u64 = 25_000;
const MARCH_LEG_METRES: u64 = 5_000;

fn ground_distance_metres(start: [f64; 2], end: [f64; 2]) -> f64 {
    let dlon = ((end[0] - start[0] + 180.).rem_euclid(360.) - 180.).to_radians();
    let dlat = (end[1] - start[1]).to_radians();
    let a = (dlat * 0.5).sin().powi(2)
        + start[1].to_radians().cos() * end[1].to_radians().cos() * (dlon * 0.5).sin().powi(2);
    2. * crate::military_grid::GRID_EARTH_RADIUS_M * a.clamp(0., 1.).sqrt().asin()
}

fn march_leg(start: [f64; 2], end: [f64; 2], budget_metres: f64) -> ([f64; 2], bool) {
    let distance = ground_distance_metres(start, end);
    if distance <= budget_metres { return (end, true); }
    let longitude = start[0].to_radians();
    let latitude = start[1].to_radians();
    let target_latitude = end[1].to_radians();
    let dlon = ((end[0] - start[0] + 180.).rem_euclid(360.) - 180.).to_radians();
    let bearing = (dlon.sin() * target_latitude.cos()).atan2(
        latitude.cos() * target_latitude.sin() - latitude.sin() * target_latitude.cos() * dlon.cos());
    let arc = budget_metres / crate::military_grid::GRID_EARTH_RADIUS_M;
    let next_latitude = (latitude.sin() * arc.cos()
        + latitude.cos() * arc.sin() * bearing.cos()).clamp(-1., 1.).asin();
    let next_longitude = longitude + (bearing.sin() * arc.sin() * latitude.cos())
        .atan2(arc.cos() - latitude.sin() * next_latitude.sin());
    ([(next_longitude.to_degrees() + 180.).rem_euclid(360.) - 180., next_latitude.to_degrees()], false)
}

#[cfg(test)]
fn march(army: &mut StrategicArmy) {
    let Some(goal) = army.destination else { return };
    let end = goal.interior_point().expect("validated strategic order");
    let (point, arrived) = march_leg(army.point, end, MARCH_LEG_METRES as f64);
    army.point = point;
    army.cell = MilitaryCell::at(point, goal.size_km).expect("validated land march position");
    if arrived { army.destination = None; }
}

impl InitialWorld {
    pub(super) fn prioritize_affiliated_army(&mut self, id: &str) {
        self.armies.directives.entry(id.to_owned()).or_default().priority = SupplyPriority::High;
    }

    pub(crate) fn world_military_cell_at(&self, point: [f64; 2], size_km: u8) -> Option<MilitaryCell> {
        MilitaryCell::at_with_topology(point, size_km, self.military_grid_topology())
    }

    /// A saved army, destination or contact must belong to its world's selected address space.
    /// Never change a persisted cell by rounding a point into another grid.
    pub(crate) fn validate_military_grid_topology(&self) -> io::Result<()> {
        let topology = self.military_grid_topology();
        let world_cell = |cell: MilitaryCell| cell.band.is_some() && cell.topology() == topology;
        if self.armies.units.values().any(|a| {
            !world_cell(a.cell) || a.destination.is_some_and(|c| !world_cell(c))
        }) || self.armies.contact.keys().any(|&cell| !world_cell(cell)) {
            return Err(invalid("saved army position uses a different military grid topology"));
        }
        if !self.salvage_matches_grid_topology() || !self.landing_targets_match_grid_topology() {
            return Err(invalid("saved salvage or landing uses a different military grid topology"));
        }
        self.validate_land_battle_grid_topology()
    }

    /// Prepare a loyalty change without touching personnel, equipment or their
    /// original service reservations. The caller commits only after paid terms.
    pub(in crate::formal_bootstrap) fn prepare_subverted_army(&mut self, id: &str, government: &str) -> io::Result<StrategicArmy> {
        if self.armies.engaged(id) || self.armies.pending.iter().any(|pending| pending == id)
            || self.amphibious_landings().values().any(|landing| landing.army == id)
            || !self.diplomatic_actor(government) {
            return Err(invalid("军团正交战、候战或涉及海军运输，不能改变效忠"));
        }
        let mut army = self.armies.units.get(id).filter(|army| army.strength > 0 && army.destination.is_none())
            .cloned().ok_or_else(|| invalid("只能策反仍在驻守的现存军团"))?;
        if army.effective_composition().armor > 0 && !self.armor_available(government) {
            return Err(invalid("接收政府尚不能维持该军团的装甲编制"));
        }
        let sites = self.army_sites()?;
        army.leave_post();
        army.ordnance.pattern_issue.sections=Default::default();
        army.government = government.into();
        army.supply = if sites.army_supplied_excluding(self, &army, Some(id)) { ArmySupply::Connected } else { ArmySupply::CutOff };
        Ok(army)
    }

    pub(super) fn deployed_district(&self, army: &StrategicArmy) -> Option<AdminId> {
        let origin = self.place_coordinates(&army.recruiting_place);
        // A named, registered home station owns its precise point. An army
        // that leaves it follows the live raster, not the recruiting district.
        if origin == Some(army.point) && self.administrative_opening.places
            .get(&army.recruiting_place).copied() == Some(army.district)
        {
            return Some(army.district);
        }
        self.administrative_opening.district_at(army.point).or_else(|| {
            let origin = origin?;
            (self.world_military_cell_at(origin, 5)? == self.world_military_cell_at(army.point, 5)?).then_some(army.district)
        })
    }

    pub fn recent_tactical_losses(&self) -> impl Iterator<Item = &TacticalLoss> {
        self.armies.tactical_losses.iter()
    }

    pub fn armies(&self) -> &BTreeMap<String, StrategicArmy> {
        &self.armies.units
    }

    pub fn recruit_player_army(
        &mut self,
        point: [f64; 2],
        cell: MilitaryCell,
        members: u64,
    ) -> io::Result<String> {
        if !strategic(cell) || self.world_military_cell_at(point, cell.size_km) != Some(cell) {
            return Err(invalid("select a strategic grid cell"));
        }
        // A coarse cell can contain multiple settlements. Use its nearest eligible settlement.
        let (place, owner, _) = self
            .administrative_opening
            .places
            .iter()
            .filter_map(|(place, &district)| {
                let owner = self
                    .administration()
                    .get(district)?
                    .controlling_government_org_id
                    .as_deref()?;
                let site = self.place_coordinates(place)?;
                if self.world_military_cell_at(site, cell.size_km) != Some(cell)
                    || !self.player_commands_government(owner)
                    || !self.district_owes_military_service(district, owner)
                    || self.army_recruitment_site(place).is_none()
                {
                    return None;
                }
                let [x, y] = cell.region().local_at(point)?;
                let [sx, sy] = cell.region().local_at(site)?;
                Some((place, owner, (x - sx).hypot(y - sy)))
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))
            .ok_or_else(|| invalid("no controlled recruiting settlement in selected cell"))?;
        let (place, owner) = (place.clone(), owner.to_owned());
        let id = (self.armies.units.len() + 1..)
            .map(|i| format!("army:levy_{i}"))
            .find(|id| !self.armies.units.contains_key(id))
            .unwrap();
        self.recruit_army(&id, &owner, &place, members, cell.size_km)?;
        Ok(id)
    }

    pub fn next_player_army(&self, cell: MilitaryCell, previous: Option<&str>) -> Option<&str> {
        let mut choices = self
            .armies
            .units
            .iter()
            .filter(|(id, a)| {
                a.strength > 0 && same_space(a.cell, cell) && self.player_commands_army(id)
            })
            .map(|(id, _)| id.as_str());
        let first = choices.next()?;
        Some(if previous.is_some_and(|p| first <= p) {
            choices
                .find(|&id| previous.is_some_and(|p| id > p))
                .unwrap_or(first)
        } else {
            first
        })
    }

    pub fn march_player_army(&mut self, id: &str, destination: MilitaryCell) -> io::Result<()> {
        let owner = self
            .armies
            .units
            .get(id)
            .map(|a| &a.government)
            .filter(|_| self.player_commands_army(id))
            .ok_or_else(|| invalid("no direct command: negotiate a march with the commander"))?
            .clone();
        let army = &self.armies.units[id];
        let authority = if self.military_organization(&army.organization).is_some_and(|o| o.commanded_by().is_none()) {
            id
        } else { &owner };
        self.order_army_march(authority, id, destination)
    }

    fn army_recruitment_site(&self, place: &str) -> Option<(AdminId, &str)> {
        let &district = self.administrative_opening.places.get(place)?;
        let population = &self.population;
        let pool_for = |p: &str| {
            population
                .partition_at(p)
                .or_else(|| self.transport.network().population_at(p))
        };
        let pool = pool_for(place)?;
        if population.resident_pool(pool).is_none()
            || population.parent_unit(pool) == Some(pool)
                && self.administrative_opening.region_id(district) != Some(pool)
        {
            return None;
        }
        // Keep the birth register independent of today's control. A change of
        // authority can suspend recruitment but must not invalidate veterans.
        let register = population.joint_register(pool);
        for (other, &id) in &self.administrative_opening.places {
            if id == district || pool_for(other) != Some(pool) { continue; }
            let covered = register?;
            for site in [id, district] {
                let name = self.administrative_opening.region_id(site)?;
                if !covered.iter().any(|r| r == name) { return None; }
            }
        }
        Some((district, pool))
    }

    // A dated administrative boundary can bind an opening government
    // without settling legal title. Use that registration for a shared
    // muster only while the original command still holds the district.
    fn joint_muster_polity(&self, owner: &str, district: AdminId) -> Option<&str> {
        let state = self.administration().get(district)?;
        if state.controlling_government_org_id.as_deref() != Some(owner) { return None; }
        if let Some(polity) = state.legal_polity_id.as_deref() { return Some(polity); }
        let opening = &self.administrative_opening;
        let original = opening.initial.get(district)?;
        if original.legal_polity_id.is_some() || original.controlling_government_org_id.as_deref() != Some(owner) {
            return None;
        }
        let polity = opening.market_regions.get(&district)?.polity()?;
        let governments = &self.organization_directory.governments;
        let controller = governments.for_polity(polity)
            .or_else(|| governments.for_polity(&format!("state:{polity}")))?;
        (controller == owner).then_some(polity)
    }

    /// Separate stations can draw from one census register only while the
    /// whole area owes service to the same command. They share a single
    /// civilian balance and the lowest local response, never additive quotas.
    fn muster_response(&self, owner: &str, district: AdminId, pool: &str) -> Option<u16> {
        let mut response = self.recruitment_response_bp(owner, district);
        self.visit_joint_muster(owner, district, pool, |d| {
            response = response.min(self.recruitment_response_bp(owner, d));
        })?;
        Some(response)
    }

    // A paid intake must retain the register's legal authority en route.
    // Its volunteers have already consented. Do not poll them a second time.
    fn visit_joint_muster(&self, owner: &str, district: AdminId, pool: &str,
        mut visit: impl FnMut(AdminId)) -> Option<()>
    {
        let Some(members) = self.population.joint_register(pool) else { return Some(()) };
        let opening = &self.administrative_opening;
        let shared = opening.places.iter().any(|(p, &d)| d != district && self.population.partition_at(p)
            .or_else(|| self.transport.network().population_at(p)) == Some(pool));
        if !shared { return Some(()); }
        let polity = self.joint_muster_polity(owner, district)?;
        for name in members {
            let &d = self.district_resources.by_region.get(name)?;
            if opening.region_id(d) != Some(name.as_str()) || self.joint_muster_polity(owner, d)? != polity
                || !self.registration_allows_recruitment(d) || !self.district_owes_military_service(d,owner) {
                return None;
            }
            visit(d);
        }
        Some(())
    }

    fn army_volunteers(&self, owner: &str, district: AdminId, pool: &str, limit: u64)
        -> io::Result<(u64, Vec<(crate::formal_population::CohortId, u64, u64)>)>
    {
        let mut remaining = limit;
        let mut assignments = Vec::new();
        let Some(rate) = self.muster_response(owner, district, pool) else { return Ok((0, assignments)) };
        let response = u128::from(rate);
        for (cohort, definition, count) in self.population.cohorts_in(pool) {
            if !definition.age_bounds(self.clock).is_some_and(|(min, max)| min >= 18 && max <= 64) {
                continue;
            }
            let committed = self.migration_reserved_cohort(pool, Some(cohort));
            let free = self.service.civilian_available(&self.population, pool, cohort, count, committed)?;
            let responding = (u128::from(count) * response / 10_000) as u64;
            let take = free.min(responding.saturating_sub(count - free)).min(remaining);
            if take > 0 {
                assignments.push((cohort.clone(), take, committed));
                remaining -= take;
            }
            if remaining == 0 { break; }
        }
        Ok((limit - remaining, assignments))
    }

    /// Book at most a first home reserve for an AI government already at war.
    /// A funding/stock quote is only an admission test, not a purchase or a
    /// promise of future supply. The existing payroll, quartermaster and adult
    /// service books own all actual spending, issues and personnel changes.
    pub(in crate::formal_bootstrap) fn review_first_ai_army(&mut self, owner: &str) -> io::Result<()> {
        const FIRST_RESERVE_MIN: u64 = 100;
        const FIRST_RESERVE_CAP: u64 = 1_000;
        if self.player_directs(owner) || self.declared_opponent(owner).is_none()
            || self.armies.units.values().any(|unit| unit.government == owner && self.home_commands_army(unit)
                && (unit.strength > 0 || unit.condition.wounded > 0 || unit.condition.captured > 0))
        {
            return Ok(());
        }
        // Do not stack replacement orders when this reserve was already raised.
        // The old unit ID may still be referred to by the historical record.
        let tag = owner.bytes().fold(14_695_981_039_346_656_037u64, |hash, byte|
            (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211));
        let id = format!("army:ai_first_{tag:016x}");
        if self.armies.units.contains_key(&id) || self.military_pay_overdue(owner) { return Ok(()); }
        let Some(treasury) = self.ledger.default_account(owner) else { return Ok(()) };
        let pay_priority = i64::try_from(self.wages.unpaid_for(treasury.account_id)).unwrap_or(i64::MAX);
        let cash = self.discretionary_cash(owner).saturating_sub(pay_priority);
        let minimum_pay = crate::formal_work::Job::watch_centimes(FIRST_RESERVE_MIN)?
            * crate::formal_bootstrap::ai::REVIEW_DAYS;
        if cash <= minimum_pay { return Ok(()); }

        let arsenal_districts = self.armies.local_arsenals.get(owner);
        let station = self.depot_service_station(owner);
        let depot_district = station.and_then(|node|
            self.administrative_opening.station_district(self.transport.network(), node));
        let mut best = None;
        // Enumerate only actual muster districts; a national store can only
        // supply its physically mapped station district, never another pool.
        for (place, &district) in &self.administrative_opening.places {
            if depot_district != Some(district) && !arsenal_districts.is_some_and(|rows| rows.contains_key(&district)) {
                continue;
            }
            if self.administration().get(district).is_none_or(|state| state.contested
                || state.controlling_government_org_id.as_deref() != Some(owner))
                || !self.registration_allows_recruitment(district)
                || !self.district_owes_military_service(district, owner)
            { continue; }
            let Some((_, pool)) = self.army_recruitment_site(place) else { continue };
            if !self.place_coordinates(place).and_then(|point| self.world_military_cell_at(point, 5)).is_some_and(strategic) {
                continue;
            }
            let (mut members, _) = self.army_volunteers(owner, district, pool, FIRST_RESERVE_CAP)?;
            while members >= FIRST_RESERVE_MIN {
                if self.muster_issue(owner, district, members).is_ok_and(|issue| issue.is_some())
                    && self.ai_muster_can_feed(place, members, cash)
                {
                    if best.as_ref().is_none_or(|(_, largest)| members > *largest) {
                        best = Some((place.clone(), members));
                    }
                    break;
                }
                if members == FIRST_RESERVE_MIN { break; }
                members = (members / 2).max(FIRST_RESERVE_MIN);
            }
            if best.as_ref().is_some_and(|(_, members)| *members == FIRST_RESERVE_CAP) { break; }
        }
        let Some((place, members)) = best else { return Ok(()) };
        match self.recruit_army(&id, owner, &place, members, 5) {
            Ok(()) => {
                // Like new replacements, a new AI intake does not inherit
                // trained cohesion. Existing supplied-day recovery builds it.
                self.armies.units.get_mut(&id).expect("registered reserve").condition.organization_bp = 0;
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(()), // Budget veto.
            Err(error) => Err(error),
        }
    }

    fn ai_muster_can_feed(&self, place: &str, members: u64, cash: i64) -> bool {
        let Some(unit) = self.market_unit_at(place) else { return false };
        let Some(center) = self.market_center_at(place) else { return false };
        let Some(pay) = crate::formal_work::Job::watch_centimes(members).ok()
            .and_then(|n| n.checked_mul(crate::formal_bootstrap::ai::REVIEW_DAYS)) else { return false };
        let Some(mut food) = i64::try_from(members).ok()
            .and_then(|n| n.checked_mul(self.staple_weight_target())).filter(|n| *n > 0) else { return false };
        let mut remaining = cash.saturating_sub(pay);
        for good in crate::formal_livelihood::STAPLES {
            let Some(stock) = self.macro_economy.local_good(&center, good) else { continue };
            let n = food.min((stock.inventory * 1_000.).floor() as i64);
            if n <= 0 { continue; }
            let Ok(quote) = self.retail_quote_at(unit, &center, good, n) else { continue };
            if !(1..=remaining).contains(&quote.amount_centimes) { continue; }
            food -= n;
            remaining -= quote.amount_centimes;
            if food == 0 { return true; }
        }
        false
    }

    /// An organization command. Recruitment reserves living adult cohorts in their home pool.
    pub fn recruit_army(
        &mut self,
        id: &str,
        owner: &str,
        place: &str,
        members: u64,
        size_km: u8,
    ) -> io::Result<()> {
        if !id.strip_prefix("army:").is_some_and(local_id)
            || id.len() > 128
            || self.armies.units.contains_key(id)
            || members == 0
            || self.political_organization(owner).is_none()
            || self.political_successor(owner).is_some()
        {
            return Err(invalid("invalid strategic army or issuing organization"));
        }
        let (district, pool) = self
            .army_recruitment_site(place)
            .ok_or_else(|| invalid("place lacks a district population pool"))?;
        if !self.registration_allows_recruitment(district) || !self.district_owes_military_service(district, owner) {
            return Err(invalid("cannot recruit in contested or occupied districts"));
        }
        if self
            .administration()
            .get(district)
            .and_then(|r| r.controlling_government_org_id.as_deref())
            != Some(owner)
        {
            return Err(invalid(
                "organization does not control the recruiting district",
            ));
        }
        let pool = pool.to_owned();
        let issue = self.muster_issue(owner, district, members)?;
        let point = self
            .place_coordinates(place)
            .ok_or_else(|| invalid("recruiting place has no grid position"))?;
        let cell = self.world_military_cell_at(point, size_km)
            .filter(|c| strategic(*c))
            .ok_or_else(|| invalid("invalid strategic scale"))?;
        let (eligible, assignments) = self.army_volunteers(owner, district, &pool, members)?;
        if eligible != members {
            return Err(invalid(
                "insufficient unassigned adult residents in district pool",
            ));
        }
        let parent = self.military_parent_id(owner)?;
        self.review_budget_bill(owner, crate::org_core::parliament::Bill::Army(members))?;
        let organization = self.register_military_org(id, parent)?;
        let target = ServiceTarget::Strategic(id.into());
        for (cohort, take, committed) in assignments {
            self.service.enlist_cohort(
                &self.population,
                &pool,
                &cohort,
                target.clone(),
                take,
                committed,
                true,
            )?;
        }
        self.armies.units.insert(
            id.into(),
            StrategicArmy {
                organization,
                government: owner.into(),
                recruiting_place: place.into(),
                district,
                pool,
                strength: members,
                composition: Some(ArmyComposition::infantry(members)),
                ordnance: ArmyOrdnance::default(),
                morale: 100,
                supply: ArmySupply::Connected,
                condition: ArmyCondition::default(),
                cell,
                point,
                destination: None,
            },
        );
        let key = OrgId::military_unit(id);
        if let Some(input) = self.org_behavior_modifiers(&key) {
            self.org_registry.load_faction_traits(&key, input)?;
        }
        if let Some(issue) = issue { self.issue_muster_stock(owner, district, id, issue); }
        self.administrative_market_book = None;
        Ok(())
    }

    /// A district's fiscal identity does not license compulsory recruitment.
    /// Outside dependencies the ordinary territorial checks still apply.
    fn district_owes_military_service(&self, district: AdminId, owner: &str) -> bool {
        self.imperial_district(district).is_none_or(|(subject, parent)|
            owner == parent.organization && self.fiscal_affiliation(subject, parent)
                .is_some_and(|a| a.obligations.military_service && a.can_direct(crate::org_core::SuperiorRight::Command)))
    }

    /// The army's country remains the reference for existing payroll, service,
    /// casualty and battle records. New orders require a live chain of command.
    pub(in crate::formal_bootstrap) fn home_commands_army(&self, army: &StrategicArmy) -> bool {
        self.military_organization(&army.organization).and_then(|o| o.commanded_by())
            .is_some_and(|p| p.as_str() == army.government)
    }

    pub(in crate::formal_bootstrap) fn army_supplied_by_home(&self, army: &StrategicArmy) -> bool {
        self.military_organization(&army.organization).is_some_and(|o|
            o.supplied_by_parent() && o.parent().is_some_and(|p| p.as_str() == army.government))
    }

    /// Command eligibility shared by autonomous planning and the domain order.
    pub(in crate::formal_bootstrap) fn can_order_army_march(&self, owner: &str, id: &str) -> bool {
        self.political_successor(owner).is_none()
            && !self.armies.engaged(id)
            && !self.army_unavailable_for_land(id)
            && (!self.military_refuses_orders(id) || owner == id && self.player_commands_army(id)
                && self.military_organization(&self.armies.units[id].organization)
                    .is_some_and(|o| o.commanded_by().is_none() && o.efficiency_bp() >= 10_000))
            && self.army_directive(id).posture != ArmyPosture::Defend
            && self.armies.units.get(id).is_some_and(|a| a.strength > 0
                && (!id.starts_with("army:ai_first_") || a.condition.organization_bp == 10_000
                    && a.supply == ArmySupply::Connected
                    && a.ordnance.ammunition_bp > 0
                    && a.ordnance.rations.as_ref().is_some_and(|issue| issue.shortfall_milli() == 0))
                && self.military_organization(&a.organization).is_some_and(|o| match o.commanded_by() {
                    Some(parent) => parent.as_str() == owner && a.government == owner,
                    None => owner == id && self.player_commands_army(id),
                }))
    }

    pub fn order_army_march(
        &mut self,
        owner: &str,
        id: &str,
        destination: MilitaryCell,
    ) -> io::Result<()> {
        self.validate_army_march(owner, id, destination)?;
        self.supersede_dispatch(id);
        let army = self.armies.units.get_mut(id).expect("validated military order");
        army.leave_post();
        army.destination = Some(destination);
        Ok(())
    }

    fn validate_army_march(&self, owner: &str, id: &str, destination: MilitaryCell) -> io::Result<()> {
        if !strategic(destination)
            || destination.topology() != self.military_grid_topology()
            || destination.interior_point().is_none()
            || !self.can_order_army_march(owner, id)
        {
            return Err(invalid("unavailable strategic order"));
        }
        let start = self.armies.units[id].point;
        let crosses_water = || invalid("land march crosses water; use an explicit naval transport order");
        let end = self.land_march_point(destination)?.ok_or_else(crosses_water)?;
        self.validate_concession_entry(owner, end)?;
        if !self.land_march_connected(start, end)? {
            return Err(crosses_water());
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn stage_army_on_land(&mut self, id: &str, cell: MilitaryCell) {
        let point = self.land_march_point(cell).unwrap().expect("fixture cell has no dry ground");
        let army = self.armies.units.get_mut(id).unwrap();
        army.leave_post();
        army.point = point;
        army.cell = cell;
    }

    pub(in crate::formal_bootstrap) fn land_march_point(&self, cell: MilitaryCell) -> io::Result<Option<[f64; 2]>> {
        if cell.topology() != self.military_grid_topology() { return Ok(None); }
        let Some(center) = cell.interior_point() else { return Ok(None); };
        let land = |point| self.administrative_opening.land_segment(point, point);
        if land(center)? { return Ok(Some(center)); }
        // A shoreline can cut through the center of a coarse grid cell. Pick
        // a stable land point in that same cell for both orders and restored
        // daily movement. Every leg to that point still needs a dry path.
        let origin = if cell.size_km == 50 { 2_500. } else { 0. };
        let step = cell.step_m() / 10.;
        for radius in 1_i32..=4 {
            for y in -radius..=radius {
                for x in -radius..=radius {
                    if x.abs().max(y.abs()) != radius { continue; }
                    let point = cell.local_to_lon_lat([origin + f64::from(x) * step, origin + f64::from(y) * step]);
                    if self.world_military_cell_at(point, cell.size_km) == Some(cell) && land(point)? {
                        return Ok(Some(point));
                    }
                }
            }
        }
        Ok(None)
    }

    fn land_march_connected(&self, mut start: [f64; 2], end: [f64; 2]) -> io::Result<bool> {
        // These are the same physical legs used in the daily settlement. Check
        // full shoreline intersections inside each leg, not just its endpoints.
        loop {
            let (next, arrived) = march_leg(start, end, MARCH_LEG_METRES as f64);
            if self.world_military_cell_at(next, 5).is_none()
                || !self.administrative_opening.land_segment(start, next)? {
                return Ok(false);
            }
            if arrived { return Ok(true); }
            start = next;
        }
    }

    fn cancel_invalid_army_march(&mut self, id: &str, cause: impl ToString) {
        self.armies.units.get_mut(id).unwrap().destination = None;
        let mut diagnostic = crate::diagnostics::Diagnostic::warning(
            "ARMY_MARCH_CANCELLED", "army.movement", "simulation.army_day",
            "陆军行军命令已取消，部队停留在最后有效位置；其余每日结算继续。", cause,
        ).with_record(id).with_dependency("QWG water geometry");
        if let Some(path) = self.administrative_opening.water_geometry_path() {
            diagnostic = diagnostic.with_path(path);
        }
        crate::diagnostics::record(diagnostic);
    }

    fn at_war(&self, a: &str, b: &str) -> bool {
        self.bilateral_relation(a, b)
            .is_some_and(|r| r.conflict == Conflict::War)
    }

    pub(super) fn army_contact_between(&self, left: &str, right: &str) -> bool {
        self.armies.active_contact().is_some_and(|c| {
            c.defender.as_ref().is_some_and(|d| {
                let a = &self.armies.units[&c.attacker.id].government;
                let b = &self.armies.units[&d.id].government;
                a == left && b == right || b == left && a == right
            })
        })
    }

    pub(super) fn battle_army_id(&self, team: LandTeam) -> Option<&str> {
        let contact = self.armies.active_contact()?;
        let side = match team {
            LandTeam::Friendly => &contact.attacker,
            LandTeam::Opposing => contact.defender.as_ref()?,
        };
        Some(&side.id)
    }

    pub(super) fn battle_army(&self,team:LandTeam) -> Option<&StrategicArmy> {
        self.armies.units.get(self.battle_army_id(team)?)
    }

    fn army_enemy(&self, id: &str) -> Option<String> {
        let army = self.armies.units.get(id)?;
        if !self.home_commands_army(army) { return None; }
        self.armies
            .units
            .iter()
            .find(|(other_id, other)| {
                !self.army_unavailable_for_land(other_id) && !self.armies.engaged(other_id) && other.strength > 0
                    && same_space(army.cell, other.cell)
                    && self.home_commands_army(other)
                    && self.at_war(&army.government, &other.government)
            })
            .map(|(id, _)| id.clone())
    }

    fn enemy_objective(
        &self,
        sites: &board::Sites,
        army: &StrategicArmy,
        cell: MilitaryCell,
        defender: Option<&str>,
    ) -> Option<(MilitaryCell, AdminId)> {
        if !self.home_commands_army(army) || !self.administrative_state.has_controller(&army.government) {
            return None;
        }
        sites.objective_at(cell, |point, id| {
            self.administration()
                .get(id)
                .filter(|r| r.concessions.iter().all(|lease| lease.cell != point)
                    && r.occupied_sites.iter().all(|(site, who)| *site != point || *who != army.government))
                .and_then(|r| r.controlling_government_org_id.as_deref())
                .is_some_and(|owner| {
                    defender.is_none_or(|d| d == owner) && self.at_war(&army.government, owner)
                })
        })
    }

    pub(super) fn advance_army_day(&mut self) -> io::Result<()> {
        if self.armies.units.is_empty() {
            self.armies.formations.clear();
            self.release_motor_duties();
            self.finish_tow_day();
            self.settle_occupation_duties()?;
            self.settle_war_exhaustion()?;
            self.settle_battlefield_salvage();
            return Ok(());
        }
        let sites = self.army_sites()?;
        // Enemy discovery scans the entire roster. Peaceful governments have
        // no possible matching counterpart; retain the normal daily supply,
        // recovery and movement, but do not enter the quadratic search.
        let mut owners = BTreeSet::new();
        for unit in self.armies.units.values() { owners.insert(unit.government.as_str()); }
        let belligerents: BTreeSet<String> = owners.into_iter()
            .filter(|owner| self.declared_opponent(owner).is_some()).map(str::to_owned).collect();
        let ids: Vec<_> = self.armies.units.keys().cloned().collect();
        for duty in self.service.duties.values_mut() { duty.settle(self.clock.current_day()); }
        self.settle_formations(&sites);
        let mut groups = BTreeMap::<_,Vec<String>>::new();
        for id in &ids {
            let army = &self.armies.units[id];
            if !self.army_unavailable_for_land(id) && self.army_supplied_by_home(army) {
                let tier=std::cmp::Reverse(self.army_directive(id).priority);
                groups.entry((tier,army.government.clone())).or_default().push(id.clone());
            }
        }
        for group in groups.values() {
            self.procure_army_group(group,&sites,Some(|world,army,good,limit|{
                let delivered = world.take_army_allocation(army, good, limit);
                let delayed = world.in_transit_army_milli(army, good)
                    .saturating_add(world.missed_army_milli(army, good));
                (delivered, delayed)
            }))?;
        }
        self.release_motor_duties();
        self.close_armory_melts();
        self.deploy_guns()?;
        let mut roll=self.opening_roll(&sites);
        let mut vehicle_marches=Vec::new();
        let mut column_marches=BTreeMap::new();
        for id in &ids {
            let _=self.receive_radio(id,false);
            let army = &self.armies.units[id];
            if self.army_unavailable_for_land(id) || army.strength == 0
                || army.destination.is_none()
                || self.armies.engaged(id)
                || self.armies.pending.contains(id)
            {
                continue;
            }
            let mut goal = army.destination.unwrap();
            let march_start=army.point;
            let mut end = match self.land_march_point(goal) {
                Ok(Some(end)) => end,
                Ok(None) => {
                    self.cancel_invalid_army_march(id, "land march destination has no dry position");
                    continue;
                }
                Err(error) => {
                    self.cancel_invalid_army_march(id, error);
                    continue;
                }
            };
            let communications = self
                .technology_modifier_basis_points(
                    &army.government,
                    Modifier::MilitaryCommunications,
                )
                .unwrap_or(0);
            let army = self.armies.units.get_mut(id).unwrap();
            let mobility = army.formation_modifiers()
                .mobility_bp(crate::land_battle::FormationTerrain::Open);
            let base_metres = army.condition.march_metres(DAILY_MARCH_METRES, communications);
            let mut budget_metres = army.ordnance.march_metres(base_metres, mobility);
            let mut first=true;
            let mut diverted=false;
            while budget_metres > 0 {
                let army = &self.armies.units[id];
                if army.destination.is_none()
                    || belligerents.contains(&army.government) && (self.army_enemy(id).is_some()
                    || self
                        .enemy_objective(&sites, army, army.cell, None)
                        .is_some())
                {
                    break;
                }
                let allowance = budget_metres.min(MARCH_LEG_METRES);
                let (next, arrived) = march_leg(army.point, end, allowance as f64);
                if let Err(error) = self.validate_concession_entry(&army.government, next) {
                    self.cancel_invalid_army_march(id, error);
                    break;
                }
                let Some(cell) = self.world_military_cell_at(next, goal.size_km) else {
                    self.cancel_invalid_army_march(id, "march leaves the supported military map");
                    break;
                };
                // Old slots can contain routes which were never checked against
                // water. A missing/corrupt resource cancels that command once;
                // it must not abort a partially completed global daily settlement.
                match self.administrative_opening.land_segment(army.point, next) {
                    Ok(true) => {}
                    Ok(false) => {
                        self.cancel_invalid_army_march(id, "land march crosses water; explicit naval transport required");
                        break;
                    }
                    Err(error) => {
                        self.cancel_invalid_army_march(id, error);
                        break;
                    }
                }
                let army = self.armies.units.get_mut(id).unwrap();
                roll.last_leg(id,army.point);
                army.leave_post();
                army.point = next;
                army.cell = cell;
                if arrived { army.destination = None; break; }
                budget_metres -= allowance;
                if first && budget_metres>0 && self.expecting_signal(id) && self.army_enemy(id).is_none()
                    && self.enemy_objective(&sites,&self.armies.units[id],cell,None).is_none() {
                    if let Some(target)=self.receive_radio(id,true){
                        goal=target;
                        diverted=true;
                        let Ok(Some(point))=self.land_march_point(goal) else{break;};
                        end=point;
                    }
                }
                first=false;
            }
            // The turn has consumed the original first leg. No second tow,
            // straight-line lift or observation may claim the broken route.
            if diverted {continue;}
            if self.assigned_tank(id) && self.armies.units[id].point!=march_start {
                column_marches.insert(id.clone(),goal);
            }
            if budget_metres==0 {
                self.finish_tow(id,end,base_metres,&sites)?;
            }
            self.observe_motor_march(id,goal,march_start);
            self.mark_air_march(id,march_start);
            let unit=&self.armies.units[id];
            if self.assigned_tank(id) && unit.point!=march_start && (unit.point==end
                || budget_metres==0 && unit.destination==Some(goal)) && self.army_enemy(id).is_none()
                && self.enemy_objective(&sites,unit,unit.cell,None).is_none() {
                vehicle_marches.push((id.clone(),goal,march_start));
            }
        }
        self.close_lifts(&vehicle_marches,&sites);
        let issues=self.opening_issues(&sites,roll);
        self.end_radio_watch();
        self.finish_tow_day();
        // Resolve supply against the day's final positions, including queued and fighting armies.
        for id in ids {
            let army = &self.armies.units[&id];
            if self.army_detained(&id) || army.strength == 0 && army.condition.wounded == 0 {
                self.armies.units.get_mut(&id).unwrap().leave_post();
                continue;
            }
            let supplied = self.army_supplied_by_home(army) &&
                (self.navy_army_supplied(&id) || (!self.army_unavailable_for_land(&id) && sites.army_supplied(self, army)));
            self.settle_army_condition(&id, supplied && !self.army_delivery_delayed(&id))?;
            self.settle_rear(&id)?;
            self.close_field_post(&id);
            self.close_engineer_detail(&id);
            let army = &self.armies.units[&id];
            if army.strength > 0
                && !self.army_unavailable_for_land(&id)
                && !self.armies.engaged(&id)
                && !self.armies.pending.contains(&id)
                && belligerents.contains(&army.government)
                && (self.army_enemy(&id).is_some()
                    || self
                        .enemy_objective(&sites, army, army.cell, None)
                        .is_some())
            {
                self.armies.pending.push_back(id);
            }
        }
        self.start_pending_army_battle()?;
        self.hold_opening_posts(&issues);
        self.close_groups(&column_marches,&issues);
        let field: Vec<_> = self.armies.contact.iter().filter(|(_, c)| c.battle_id == 0)
            .filter_map(|(&cell, c)| Some((cell, c.attacker.id.clone(), c.defender.as_ref()?.id.clone())))
            .collect();
        for (cell, a, b) in field {
            let continuing=self.settle_field_pair(cell, [&a, &b], super::tactical_2d::field_round)?;
            self.end_opening(&a);
            self.end_opening(&b);
            if continuing {
                let ac = self.armies.units[&a].strength;
                let bc = self.armies.units[&b].strength;
                let c = self.armies.contact.get_mut(&cell).expect("known contact");
                c.attacker.members = ac;
                c.defender.as_mut().expect("field defender").members = bc;
            } else {
                self.armies.contact.remove(&cell);
            }
        }
        self.settle_camp_meals()?;
        self.settle_occupation_duties()?;
        self.settle_war_exhaustion()?;
        self.settle_battlefield_salvage();
        Ok(())
    }

    pub(super) fn start_pending_army_battle(&mut self) -> io::Result<()> {
        let mut queued = std::mem::take(&mut self.armies.pending);
        while let Some(id) = queued.pop_front() {
            if self.army_unavailable_for_land(&id) || self.armies.engaged(&id) {
                continue;
            }
            let sites = self.army_sites()?;
            let enemy = self.army_enemy(&id);
            let mut attacker = id.clone();
            let mut defender = enemy;
            let army_cell = self.armies.units[&attacker].cell;
            let contact_cell = defender
                .as_ref()
                .map(|s| self.armies.units[s].cell)
                .filter(|other| other.size_km < army_cell.size_km)
                .unwrap_or(army_cell);
            let point = self.armies.units[&attacker].point;
            let Some(contact_cell) = sites.strategic_cell(point, contact_cell.size_km) else { continue };
            if self.armies.contact.contains_key(&contact_cell) {
                self.armies.pending.push_back(id);
                continue;
            }
            let objective_for = |a: &str, d: Option<&String>| {
                self.enemy_objective(
                    &sites,
                    &self.armies.units[a],
                    contact_cell,
                    d.map(|id| self.armies.units[id].government.as_str()),
                )
            };
            let mut objective = objective_for(&attacker, defender.as_ref());
            if objective.is_none() {
                if let Some(other) = &defender {
                    objective = objective_for(other, Some(&attacker));
                    if objective.is_some() {
                        std::mem::swap(&mut attacker, defender.as_mut().unwrap());
                    }
                }
            }
            if self.armies.units[&attacker].strength > 0
                && (objective.is_some() || defender.is_some())
            {
                if !self.land_battle_in_progress() {
                    self.deploy_armies(&attacker, defender.as_deref(), contact_cell, objective)?;
                } else if let Some(other) = &defender {
                    let side = |id: &str| ArmySide {
                        id: id.to_owned(), members: self.armies.units[id].strength, slots: 0,
                    };
                    let contact = Contact { battle_id: 0, attacker: side(&attacker), defender: Some(side(other)) };
                    self.armies.contact.insert(contact_cell, contact);
                    for id in [&attacker, other] {
                        self.armies.units.get_mut(id).expect("known army").destination = None;
                    }
                } else {
                    self.armies.pending.push_back(id);
                    continue;
                }
                queued.retain(|id| id != &attacker && Some(id) != defender.as_ref());
            }
        }
        Ok(())
    }

    fn deploy_armies(
        &mut self,
        a: &str,
        d: Option<&str>,
        cell: MilitaryCell,
        objective: Option<(MilitaryCell, AdminId)>,
    ) -> io::Result<()> {
        let attacker = &self.armies.units[a];
        let point = objective
            .map_or(cell, |(c, _)| c)
            .interior_point()
            .ok_or_else(|| invalid("contact cell has no interior"))?;
        let local = cell
            .region()
            .local_at(point)
            .ok_or_else(|| invalid("contact is outside deployment region"))?;
        let mut battle = LandBattle::new(local);
        let largest = attacker
            .strength
            .max(d.map_or(0, |id| self.armies.units[id].strength));
        let mut form_side = |id: Option<&str>, team| {
            let force = id.map(|id| &self.armies.units[id]);
            let members = force.map_or(0, |army| army.strength);
            let artillery = force.is_some_and(|army| army.deploys_artillery(self.clock.current_day()));
            let capacity = battle.units.iter().filter(|u| u.team == team).count() as u64;
            let slots = (u128::from(capacity) * u128::from(members))
                .div_ceil(u128::from(largest))
                .min(u128::from(members)) as u8;
            let tank=slots>0 && !artillery && id.is_some_and(|id|if self.tank_model(id)==crate::land_battle::TankModel::Carrier {
                self.carried_now(id)>0
            } else {self.tank_sorties(id)>0});
            let armor=force.map_or(0,|army|army.deployed_armor_bp()*u64::from(slots)/10_000).max(u64::from(tank));
            let gun_crews=force.map_or(0,|army|army.deployed_guns()).min(u64::from(slots)-armor);
            for (i, unit) in battle
                .units
                .iter_mut()
                .filter(|u| u.team == team)
                .enumerate()
            {
                if i >= usize::from(slots) {
                    unit.health = 0;
                } else {
                    unit.artillery = artillery;
                    unit.armored=i<armor as usize;
                    unit.tank=tank && i==0;
                    unit.anti_tank=i>=armor as usize && i<(armor+gun_crews) as usize;
                }
            }
            id.map(|id| ArmySide {
                id: id.into(),
                members,
                slots,
            })
        };
        let attacking = form_side(Some(a), LandTeam::Friendly).unwrap();
        let defending = form_side(d, LandTeam::Opposing);
        let owner = attacker.government.clone();
        // A vacant key has no independent troop pool. Its first occupying marker
        // enters the objective and #316 still checks the outcome and district.
        if d.is_none() {
            battle.units[0].position = local;
        }
        if let Some((key, admin)) = objective.filter(|_| self.administrative_state.has_controller(&owner)) {
            self.start_registered_land_engagement(cell, key, admin, LandTeam::Friendly, &owner, battle)?;
        } else {
            self.start_army_field_battle(cell, battle)?;
        }
        self.armies.contact.insert(cell, Contact {
            battle_id: self.land_battle_record().unwrap().id,
            attacker: attacking,
            defender: defending,
        });
        self.armies.units.get_mut(a).unwrap().destination = None;
        if let Some(id) = d {
            self.armies.units.get_mut(id).unwrap().destination = None;
        }
        Ok(())
    }

    pub(super) fn apply_army_losses(&mut self) -> io::Result<()> {
        let Some(contact) = self.armies.active_contact().cloned() else {
            return Ok(());
        };
        for (team, side) in [
            (LandTeam::Friendly, Some(&contact.attacker)),
            (LandTeam::Opposing, contact.defender.as_ref()),
        ] {
            let Some(side) = side else { continue };
            let live = self.land_battle().unwrap().report(team).operational as u64;
            let survivors = (u128::from(side.members) * u128::from(live))
                .div_ceil(u128::from(side.slots)) as u64;
            let casualties = self.armies.units[&side.id]
                .strength
                .saturating_sub(survivors);
            if casualties > 0 {
                self.record_battle_casualties(&side.id, casualties)?;
                if let Some(state) = self.land_battle.as_mut().filter(|b| b.id == contact.battle_id) {
                    state.note_settled_loss(team);
                }
            }
        }
        Ok(())
    }

    pub(super) fn end_army_contact(&mut self, outcome: LandBattleOutcome) {
        let Some(key) = self.armies.contact.iter().find_map(|(key, c)| (c.battle_id != 0).then_some(*key)) else {
            return;
        };
        let contact = self.armies.contact.remove(&key).expect("active contact");
        self.unload_carrier(&contact.attacker.id);
        if let Some(side)=&contact.defender {self.unload_carrier(&side.id);}
        self.finish_amphibious_battle(&contact.attacker.id, outcome);
        for (side, won) in [
            (
                Some(contact.attacker),
                outcome == LandBattleOutcome::FriendlyVictory,
            ),
            (
                contact.defender,
                outcome == LandBattleOutcome::OpposingVictory,
            ),
        ] {
            if let Some(side) = side {
                let army = self.armies.units.get_mut(&side.id).unwrap();
                army.leave_post();
                army.morale = if army.strength == 0 {
                    0
                } else if won {
                    army.morale.saturating_add(5).min(100)
                } else {
                    army.morale.saturating_sub(10)
                };
            }
        }
    }

    pub(super) fn validate_armies(&self) -> io::Result<()> {
        self.validate_formations()?;
        self.validate_motors()?;
        self.validate_rear()?;
        self.validate_arms_contracts()?;
        self.validate_war_state()?;
        self.validate_occupation_ledger()?;
        self.validate_troop_transits()?;
        self.validate_battlefield_salvage()?;
        let bad = || invalid("invalid strategic army, service assignment or contact");
        let mut counts = BTreeMap::new();
        self.validate_command_history()?;
        for person in self.named_people() {
            if let Some(ServiceTarget::Strategic(id)) = self.service.named_target(person) {
                let Some(army) = self.armies.units.get(id) else { continue; };
                let Some(duty) = self.service.field_duty(person) else { return Err(bad()); };
                if duty.joined_minute > self.clock.snapshot().total_minutes
                    || duty.through_day > self.clock.current_day()
                    || self.work.booking(person).is_some()
                    // A living former player keeps the field appointment
                    // under their own name. Check the titular commission
                    // even while captivity suspends its exercise.
                    || duty.commanding && !self.military_organization(&army.organization).is_some_and(|o| {
                        use crate::org_core::{Leader, Principal};
                        let matches_person = match o.executive() {
                            Some(Leader::Player) => person == self.player.as_str(),
                            Some(Leader::Historical { person: p, .. }) => p == person,
                            _ => false,
                        };
                        matches_person && self.org_registry.office(&army.organization).is_none_or(|seat|
                            matches!(&seat.incumbent, Some(Principal::Person(p)) if p == person))
                    })
                    || player_service::available(army, duty.condition) == 0
                    || counts.insert(id, 1u64).is_some() { return Err(bad()); }
            }
        }
        for (pool, target, n) in self.service.strategic_assignments() {
            let ServiceTarget::Strategic(id) = target else {
                continue;
            };
            if let Some(army) = self.armies.units.get(id) {
                if army.pool != pool {
                    return Err(bad());
                }
                let assigned = counts.entry(id).or_insert(0u64);
                *assigned = assigned.checked_add(n).ok_or_else(bad)?;
            }
        }
        for (id, a) in &self.armies.units {
            if !id.strip_prefix("army:").is_some_and(local_id)
                || id.len() > 128
                || a.morale > 100
                || !a.condition.valid()
                || !self.valid_field_post(id, a) || !self.valid_sections(a)
                || !self.valid_engineer_detail(a)
                || a.composition.is_some_and(|c| c.total() != Some(a.strength) || c.armor > 0 && !self.armor_available(&a.government))
                || !a.ordnance.valid(self.clock.current_day())
                || a.ordnance.rations.as_ref().is_some_and(|r| !r.valid(self, id, &a.ordnance))
                || matches!(a.supply, ArmySupply::HomeDistrict | ArmySupply::InField)
                || self.political_organization(&a.government).is_none()
                || a.organization.as_str() != id
                || self.military_organization(&a.organization).is_none()
                || self.army_recruitment_site(&a.recruiting_place) != Some((a.district, &a.pool))
                || !strategic(a.cell)
                || self.world_military_cell_at(a.point, a.cell.size_km) != Some(a.cell)
                || a.destination.is_some_and(|c| {
                    !strategic(c) || c.topology() != self.military_grid_topology() || c.interior_point().is_none() || a.strength == 0
                })
                || a.strength.checked_add(a.condition.wounded)
                    .and_then(|n| n.checked_add(a.condition.captured))
                    != Some(counts.get(id).copied().unwrap_or(0))
            {
                return Err(bad());
            }
        }
        let mut seen = BTreeSet::new();
        if self.armies.pending.iter().any(|id| {
            !seen.insert(id) || !self.armies.units.contains_key(id) || self.armies.engaged(id)
                || self.army_unavailable_for_land(id)
        }) {
            return Err(bad());
        }
        if self.armies.legacy_contact.is_some() { return Err(bad()); }
        let mut assigned = BTreeSet::new();
        let mut front = false;
        for (&cell, c) in &self.armies.contact {
            if !strategic(cell) || cell.topology() != self.military_grid_topology() || !assigned.insert(c.attacker.id.as_str())
                || c.defender.as_ref().is_some_and(|d| !assigned.insert(d.id.as_str()))
            { return Err(bad()); }
            if c.battle_id == 0 {
                let d = c.defender.as_ref().ok_or_else(bad)?;
                let a_army = self.armies.units.get(&c.attacker.id).ok_or_else(bad)?;
                let d_army = self.armies.units.get(&d.id).ok_or_else(bad)?;
                if !self.at_war(&a_army.government, &d_army.government) {
                    return Err(bad());
                }
                for (side, army) in [(&c.attacker, a_army), (d, d_army)] {
                    if side.slots != 0 || side.members != army.strength || army.strength == 0
                        || army.destination.is_some() || !same_space(cell, army.cell)
                        || self.army_unavailable_for_land(&side.id)
                    { return Err(bad()); }
                }
                continue;
            }
            if front { return Err(bad()); }
            front = true;
            let battle = self
                .land_battle_record()
                .filter(|b| b.id == c.battle_id && b.battle.outcome.is_none())
                .ok_or_else(bad)?;
            if c.defender.as_ref().is_some_and(|d| d.id == c.attacker.id) {
                return Err(bad());
            }
            if let Some((attacker, defender, team, _, _)) = battle.active_parties() {
                if team != LandTeam::Friendly
                    || self
                        .armies
                        .units
                        .get(&c.attacker.id)
                        .is_none_or(|a| a.government != attacker)
                    || c.defender.as_ref().is_some_and(|s| {
                        self.armies
                            .units
                            .get(&s.id)
                            .is_none_or(|a| a.government != defender)
                    })
                {
                    return Err(bad());
                }
            } else if c.defender.is_none() {
                return Err(bad());
            }
            for (side, team) in [
                (Some(&c.attacker), LandTeam::Friendly),
                (c.defender.as_ref(), LandTeam::Opposing),
            ] {
                let live = battle.battle.report(team).operational as u64;
                if let Some(s) = side {
                    let a = self.armies.units.get(&s.id).ok_or_else(bad)?;
                    let capacity = battle
                        .battle
                        .units
                        .iter()
                        .filter(|u| u.team == team)
                        .count();
                    // No new provenance is assigned on load. Older active
                    // battles legitimately have no tags, even for pure units.
                    let tagged = battle.battle.units.iter().any(|u| u.team == team && u.artillery);
                    if s.slots == 0
                        || (tagged && a.strength > 0 && !a.exclusively_artillery())
                        || self.army_unavailable_for_land(&s.id)
                        || usize::from(s.slots) > capacity
                        || live > u64::from(s.slots)
                        || s.members < u64::from(s.slots)
                        || a.destination.is_some()
                        || !same_space(a.cell, battle.cell())
                        || u128::from(a.strength)
                            != (u128::from(s.members) * u128::from(live))
                                .div_ceil(u128::from(s.slots))
                    {
                        return Err(bad());
                    }
                } else if live != 0 {
                    return Err(bad());
                }
            }
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn return_army_to_port(&mut self, id: &str, point: [f64; 2]) -> io::Result<()> {
        if !self.army_embarked(id) {
            return Err(invalid("return to port requires an embarked army"));
        }
        let topology = self.military_grid_topology();
        let army = self.armies.units.get_mut(id).ok_or_else(|| invalid("unknown returning army"))?;
        let cell = MilitaryCell::at_with_topology(point, army.cell.size_km, topology)
            .ok_or_else(|| invalid("invalid return port position"))?;
        army.leave_post();
        army.point = point;
        army.cell = cell;
        army.destination = None;
        self.armies.pending.retain(|pending| pending != id);
        Ok(())
    }
    pub(super) fn record_naval_transport_losses(&mut self, id: &str, losses: u64) -> io::Result<()> {
        let a = self.armies.units.get_mut(id).ok_or_else(|| invalid("unknown embarked army"))?;
        let members = a.strength + a.condition.wounded;
        if losses > members { return Err(invalid("transport losses exceed embarked personnel")); }
        // Drowning removes real service members, including wounded passengers.
        // Reclassify only the doomed wounded for the existing cohort-loss ledger.
        let wounded_losses = (u128::from(losses) * u128::from(a.condition.wounded) / u128::from(members.max(1))) as u64;
        a.condition.wounded -= wounded_losses;
        a.condition.rear=a.condition.rear.min(a.condition.wounded);
        a.strength += wounded_losses;
        self.record_army_deaths(id, losses)
    }
    pub(super) fn disembark_army(&mut self, id: &str, point: [f64;2], cell: MilitaryCell, district: AdminId) -> io::Result<()> {
        if !self.army_embarked(id) {
            return Err(invalid("disembarkation requires an embarked army"));
        }
        // Verify geometric identity before moving the saved army or changing readiness.
        if !strategic(cell) || self.world_military_cell_at(point, cell.size_km) != Some(cell) {
            return Err(invalid("invalid landing position"));
        }
        let objective = self.world_military_cell_at(point, 1).ok_or_else(||invalid("invalid landing objective"))?;
        let army = self.armies.units.get_mut(id).ok_or_else(||invalid("unknown landing army"))?;
        army.leave_post();
        army.point = point; army.cell = cell; army.destination = None;
        // Disembarkation disrupts the formation even with naval superiority.
        army.morale = army.morale.saturating_sub(15);
        army.condition.organization_bp = army.condition.organization_bp.saturating_sub(2000);
        let defender = self.army_enemy(id);
        self.deploy_armies(id, defender.as_deref(), cell, Some((objective, district)))
    }
}
