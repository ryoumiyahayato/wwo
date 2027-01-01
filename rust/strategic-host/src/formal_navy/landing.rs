use super::*;
use crate::{land_battle::LandBattleOutcome, military_grid::MilitaryCell};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LandingTarget {
    Port(String),
    CoastalCell { port_id: String, cell: MilitaryCell },
}
impl LandingTarget {
    fn port(&self) -> &str {
        match self {
            Self::Port(p) => p,
            Self::CoastalCell { port_id, .. } => port_id,
        }
    }
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub enum LandingStatus {
    Sailing,
    Assault,
    Withdrawing,
    Landed,
    Repelled,
    Intercepted,
    Captured,
    Interned,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AmphibiousLanding {
    pub id: String,
    pub army: String,
    pub fleet: String,
    pub government: String,
    pub origin_port_id: String,
    pub target: LandingTarget,
    pub route_ids: Vec<String>,
    pub departure_day: i64,
    pub arrival_day: i64,
    pub status: LandingStatus,
    pub force: bool,
    #[serde(default)]
    pub returning: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detained_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detained_minute: Option<i64>,
    pub battle_id: Option<u64>,
    pub beachhead_until_day: Option<i64>,
    /// Provisions purchased before boarding, in personnel-days.
    pub provisions: u64,
    pub transport_losses: u32,
    pub personnel_losses: u64,
}
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn army_embarked(&self, id: &str) -> bool {
        self.navy
            .landings
            .values()
            .any(|l| l.army == id && (l.status == LandingStatus::Sailing || l.returning))
    }
    pub(in crate::formal_bootstrap) fn army_detained(&self, id: &str) -> bool {
        self.navy.landings.values().any(|l| {
            l.army == id && matches!(l.status, LandingStatus::Captured | LandingStatus::Interned)
        })
    }
    pub(in crate::formal_bootstrap) fn army_unavailable_for_land(&self, id: &str) -> bool {
        self.army_embarked(id) || self.army_detained(id)
            || self.navy.landings.values().any(|l| l.army == id && l.status == LandingStatus::Withdrawing)
    }
    pub(in crate::formal_bootstrap) fn navy_army_supplied(&self, id: &str) -> bool {
        self.navy.landings.values().any(|l| {
            l.army == id
                && l.provisions > 0
                && (l.status == LandingStatus::Sailing
                    || l.returning
                    || l.status == LandingStatus::Withdrawing
                    || matches!(l.status, LandingStatus::Assault | LandingStatus::Landed)
                        && l.beachhead_until_day
                            .is_some_and(|d| self.clock.current_day() < d))
        })
    }
    fn landing_point(&self, target: &LandingTarget) -> io::Result<([f64; 2], MilitaryCell)> {
        let p = catalogue()?
            .ports
            .get(target.port())
            .and_then(|p| p.lon_lat)
            .ok_or_else(|| invalid("landing port has no registered position"))?;
        let cell = match target {
            LandingTarget::Port(_) => MilitaryCell::at_with_topology(p, 5, self.military_grid_topology()),
            LandingTarget::CoastalCell { cell, .. } => Some(*cell),
        }
        .filter(|c| {
            matches!(c.size_km, 5 | 25 | 50)
                && c.band.is_some()
                && c.is_valid()
                && MilitaryCell::at_with_topology(p, c.size_km, self.military_grid_topology()) == Some(*c)
        })
        .ok_or_else(|| invalid("coastal military cell must contain the registered landing port"))?;
        Ok((p, cell))
    }
    pub fn order_amphibious_landing(
        &mut self,
        owner: &str,
        id: &str,
        army_id: &str,
        fleet_id: &str,
        origin: &str,
        target: LandingTarget,
        force: bool,
    ) -> io::Result<()> {
        if !self.diplomatic_actor(owner)
            || id.is_empty()
            || id.len() > 128
            || self.navy.landings.contains_key(id)
            || self.army_unavailable_for_land(army_id)
        {
            return Err(invalid("invalid or duplicate landing order"));
        }
        let c = catalogue()?;
        let from = c
            .ports
            .get(origin)
            .ok_or_else(|| invalid("unknown embarkation port"))?;
        let destination = c
            .ports
            .get(target.port())
            .ok_or_else(|| invalid("unknown landing port"))?;
        let target_owner = self
            .port_owner(target.port())
            .ok_or_else(|| invalid("landing target lacks controller"))?;
        if !self.naval_war(owner, &target_owner)
            || !self.troop_transport_access(owner, origin)
        {
            return Err(invalid(
                "landing requires friendly embarkation and declared enemy coast",
            ));
        }
        let (_, cell) = self.landing_point(&target)?;
        let a = self
            .armies
            .units
            .get(army_id)
            .filter(|a| a.government == owner && a.strength > 0 && !self.armies.engaged(army_id)
                && self.home_commands_army(a))
            .ok_or_else(|| invalid("army unavailable"))?;
        let members = a.strength + a.condition.wounded;
        let origin_point = from
            .lon_lat
            .ok_or_else(|| invalid("embarkation port has no coordinates"))?;
        if MilitaryCell::at_with_topology(origin_point, a.cell.size_km, self.military_grid_topology()) != Some(a.cell) {
            return Err(invalid("army must first march to embarkation port"));
        }
        let f = self
            .navy
            .fleets
            .get(fleet_id)
            .filter(|f| {
                f.government == owner
                    && f.voyage.is_none()
                    && !f.repairing
                    && f.embarked_army.is_none()
                    && f.station == NavalStation::Port(origin.into())
            })
            .ok_or_else(|| invalid("escort fleet must be available in embarkation harbour"))?;
        if self.section_aboard(fleet_id) || f.ships.transport_capacity() < members
            || f.effective_power() == 0
            || f.integrity_bp < 3500
        {
            return Err(invalid(
                "insufficient seaworthy transport or escort capacity",
            ));
        }
        let route = self
            .transport
            .network()
            .naval_route(&TransportRequest {
                from: from.transport_node_id.clone(),
                to: destination.transport_node_id.clone(),
                allowed_modes: ModeSet::only(TransportMode::Shipping),
                capacity_units: 1,
            })
            .map_err(|_| invalid("no sea path to landing coast"))?;
        if route.legs.is_empty() {
            return Err(invalid("landing must cross the sea"));
        }
        let routes: Vec<_> = route.legs.iter().map(|l| l.segment_id.clone()).collect();
        if !force
            && routes.iter().flat_map(|r| &c.routes[r].sea_zones).any(|z| {
                matches!(
                    self.sea_control(owner, z),
                    SeaControl::EnemyControl | SeaControl::Contested
                )
            })
        {
            return Err(invalid(
                "landing route lacks sea superiority; explicit forced landing required",
            ));
        }
        let days = route.travel_minutes.div_ceil(1440).max(1) as i64;
        let voyage = FleetVoyage {
            destination: NavalStation::Port(target.port().into()),
            route_ids: routes.clone(),
            departure_day: self.clock.current_day(),
            arrival_day: self.clock.current_day() + days,
        };
        self.check_fleet_voyage_fuel(fleet_id, &voyage)?;
        // Verify the actual land objective before charging resources or moving units.
        self.landing_district(target.port(), cell)?;
        let provisions = members
            .checked_mul((days + 14) as u64)
            .ok_or_else(|| invalid("landing provisions overflow"))?;
        if provisions > MAX_PROVISIONS
            || !self.naval_purchase(
                owner,
                origin,
                &format!("embark:{id}"),
                &[("wheat", provisions as i64)],
            )?
        {
            return Err(invalid("landing lacks paid local provisions"));
        }
        let army = self.armies.units.get_mut(army_id).unwrap();
        army.leave_post();
        army.destination = None;
        self.armies.pending.retain(|a| a != army_id);
        let f = self.navy.fleets.get_mut(fleet_id).unwrap();
        f.embarked_army = Some(army_id.into());
        f.blockade_target = None;
        self.commit_fleet_voyage(fleet_id, voyage)?;
        self.navy.landings.insert(
            id.into(),
            AmphibiousLanding {
                id: id.into(),
                army: army_id.into(),
                fleet: fleet_id.into(),
                government: owner.into(),
                origin_port_id: origin.into(),
                target,
                route_ids: routes,
                departure_day: self.clock.current_day(),
                arrival_day: self.clock.current_day() + days,
                status: LandingStatus::Sailing,
                force,
                returning: false,
                detained_by: None,
                detained_minute: None,
                battle_id: None,
                beachhead_until_day: None,
                provisions,
                transport_losses: 0,
                personnel_losses: 0,
            },
        );
        self.refresh_naval_access()
    }
    fn landing_district(
        &self,
        port: &str,
        cell: MilitaryCell,
    ) -> io::Result<crate::administrative::AdminId> {
        let p = &catalogue()?.ports[port];
        self.naval_port_district(p)
            .filter(|d| self.administration().get(*d).is_some() && cell.is_valid())
            .ok_or_else(|| invalid("landing coast has no formal administrative district"))
    }
    pub(in crate::formal_bootstrap) fn advance_landings(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let c = catalogue()?;
        let ids: Vec<_> = self.navy.landings.keys().cloned().collect();
        for id in ids {
            let l = self.navy.landings[&id].clone();
            if l.returning
                || matches!(
                    l.status,
                    LandingStatus::Sailing | LandingStatus::Assault | LandingStatus::Withdrawing | LandingStatus::Landed
                )
            {
                let members = self.armies.units[&l.army].strength
                    + self.armies.units[&l.army].condition.wounded;
                self.navy.landings.get_mut(&id).unwrap().provisions =
                    l.provisions.saturating_sub(members);
            }
            if l.status == LandingStatus::Withdrawing {
                if self.start_landing_return(&id).is_ok() {
                    let row = self.navy.landings.get_mut(&id).unwrap();
                    row.status = LandingStatus::Repelled;
                    row.returning = true;
                } else {
                    self.detain_failed_landing(&id)?;
                }
                continue;
            }
            if l.returning {
                let fleet = &self.navy.fleets[&l.fleet];
                if fleet.voyage.is_some() { continue; }
                let berth = match &fleet.station {
                    NavalStation::Port(p) if self.landing_return_access(&l, p) => c.ports[p].lon_lat,
                    _ => None,
                };
                if let Some(point) = berth {
                    self.return_army_to_port(&l.army, point)?;
                    self.navy.fleets.get_mut(&l.fleet).unwrap().embarked_army = None;
                    self.navy.landings.get_mut(&id).unwrap().returning = false;
                    self.demobilize_after_peace(&[l.government.clone(), l.government.clone()])?;
                } else {
                    let _ = self.start_landing_return(&id);
                }
                continue;
            }
            if l.status != LandingStatus::Sailing {
                continue;
            }
            // Command can lapse during the crossing even while the army
            // remains on its home payroll. Keep it aboard for the return.
            let army = &self.armies.units[&l.army];
            if army.government != l.government || !self.home_commands_army(army)
                || !self.port_owner(l.target.port()).is_some_and(|o| self.naval_war(&l.government, &o))
            {
                self.navy.landings.get_mut(&id).unwrap().status = LandingStatus::Repelled;
                self.return_landing(&id)?;
                continue;
            }
            // Interception follows elapsed route legs, never a remote enemy fleet.
            let elapsed = (day - l.departure_day).max(0) as u64 * 1440;
            let mut end = 0u64;
            let edge = l
                .route_ids
                .iter()
                .find(|r| {
                    end += u64::from(
                        self.transport
                            .network()
                            .segment(r)
                            .unwrap()
                            .profile
                            .travel_minutes,
                    );
                    elapsed <= end
                })
                .unwrap_or_else(|| l.route_ids.last().unwrap());
            let hostile = c.routes[edge].sea_zones.iter().any(|z| {
                matches!(
                    self.sea_control(&l.government, z),
                    SeaControl::EnemyControl | SeaControl::Contested
                )
            });
            let fleet = &self.navy.fleets[&l.fleet];
            if hostile || fleet.integrity_bp < 2000 {
                let members = self.armies.units[&l.army].strength
                    + self.armies.units[&l.army].condition.wounded;
                let surviving_lift = u64::from(fleet.ships.transports / 2) * 1000;
                let loss = (members * 60 / 100).max(members.saturating_sub(surviving_lift));
                self.record_naval_transport_losses(&l.army, loss)?;
                let f = self.navy.fleets.get_mut(&l.fleet).unwrap();
                let sunk = f.ships.transports.div_ceil(2);
                f.ships.transports -= sunk;
                f.integrity_bp = f.integrity_bp.saturating_sub(4500);
                // Survivors stay with their transport until its timed return to origin.
                f.embarked_army = Some(l.army.clone());
                f.station = NavalStation::Sea {
                    route_id: edge.clone(),
                    zone: c.routes[edge].sea_zones[0].clone(),
                };
                f.voyage = None;
                let row = self.navy.landings.get_mut(&id).unwrap();
                row.status = LandingStatus::Intercepted;
                row.transport_losses = sunk;
                row.personnel_losses = loss;
                self.return_landing(&id)?;
                continue;
            }
            if day < l.arrival_day || self.land_battle_in_progress() {
                continue;
            }
            let (point, cell) = self.landing_point(&l.target)?;
            let district = self.landing_district(l.target.port(), cell)?;
            self.disembark_army(&l.army, point, cell, district)?;
            let row = self.navy.landings.get_mut(&id).unwrap();
            row.status = LandingStatus::Assault;
            row.battle_id = self.land_battle.as_ref().map(|b| b.id);
            row.beachhead_until_day = Some(day + 14);
            let f = self.navy.fleets.get_mut(&l.fleet).unwrap();
            // Reserve the transports for evacuation while the soldiers fight ashore.
            // army_embarked deliberately excludes Assault.
            f.embarked_army = Some(l.army.clone());
            // Escort waits offshore until the land battle takes the hostile harbour.
            f.station = NavalStation::Sea {
                route_id: edge.clone(),
                zone: c.routes[edge].sea_zones.last().unwrap().clone(),
            };
            f.voyage = None;
        }
        Ok(())
    }
    fn return_landing(&mut self, id: &str) -> io::Result<()> {
        let l = &self.navy.landings[id];
        let fleet = l.fleet.clone();
        let elapsed = (self.clock.current_day() - l.departure_day).max(0) as u64 * 1440;
        let mut end = 0u64;
        let edge = l
            .route_ids
            .iter()
            .find(|r| {
                end += u64::from(
                    self.transport
                        .network()
                        .segment(r)
                        .unwrap()
                        .profile
                        .travel_minutes,
                );
                elapsed <= end
            })
            .unwrap_or_else(|| l.route_ids.last().unwrap())
            .clone();
        let offshore = self.landing_offshore_station(l)?;
        let f = self.navy.fleets.get_mut(&fleet).unwrap();
        if f.voyage.is_some() {
            f.station = NavalStation::Sea {
                zone: catalogue()?.routes[&edge].sea_zones[0].clone(),
                route_id: edge,
            };
        } else if matches!(f.station, NavalStation::Port(_)) {
            f.station = offshore;
            f.repairing = false;
        }
        f.voyage = None;
        // The unit is absent from the land board throughout the return passage.
        self.navy.landings.get_mut(id).unwrap().returning = true;
        // A stranded convoy remains at sea if the route or coal is unavailable;
        // it cannot return until an actual voyage can be paid for.
        let _ = self.start_landing_return(id);
        Ok(())
    }
    pub(super) fn landing_return_access(&self, l: &AmphibiousLanding, port: &str) -> bool {
        (port == l.origin_port_id || self.port_owner(port).as_deref() == Some(l.government.as_str()))
            && self.troop_transport_access(&l.government, port)
    }

    fn start_landing_return(&mut self, id: &str) -> io::Result<()> {
        let l = &self.navy.landings[id];
        let c = catalogue()?;
        let fleet = l.fleet.clone();
        // Retain the original embarkation record. If its access was lost,
        // use an actual home berth reachable on the remaining bunker.
        let passage = |port: &str| {
            if c.ports.get(port)?.lon_lat.is_none() || !self.landing_return_access(l, port) { return None; }
            let v = self.fleet_voyage(&fleet, NavalStation::Port(port.to_owned())).ok()?;
            (v.route_ids.iter().all(|r| c.routes.contains_key(r))
                && self.check_fleet_voyage_fuel(&fleet, &v).is_ok()).then_some(v)
        };
        let voyage = if self.landing_return_access(l, &l.origin_port_id) {
            passage(&l.origin_port_id)
        } else {
            c.ports.keys().filter_map(|port| passage(port)).min_by_key(|v| v.arrival_day)
        }.ok_or_else(|| invalid("no accessible landing return passage"))?;
        self.commit_fleet_voyage(&fleet, voyage)
    }
    fn detain_failed_landing(&mut self, id: &str) -> io::Result<()> {
        let l = &self.navy.landings[id];
        let detainer = self.port_owner(l.target.port())
            .ok_or_else(|| invalid("failed landing coast has no controller"))?;
        let status = if self.naval_war(&l.government, &detainer) {
            LandingStatus::Captured
        } else {
            LandingStatus::Interned
        };
        self.navy.fleets.get_mut(&l.fleet).unwrap().embarked_army = None;
        self.armies.units.get_mut(&l.army).unwrap().destination = None;
        self.armies.pending.retain(|army| army != &l.army);
        let l = self.navy.landings.get_mut(id).unwrap();
        l.status = status;
        l.returning = false;
        l.beachhead_until_day = None;
        l.detained_by = Some(detainer);
        l.detained_minute = Some(self.clock.snapshot().total_minutes);
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn finish_amphibious_battle(
        &mut self,
        army: &str,
        outcome: LandBattleOutcome,
    ) {
        let captured = self
            .land_battle_record()
            .is_some_and(|b| b.control_change().is_some());
        let ids: Vec<_> = self
            .navy
            .landings
            .iter()
            .filter(|(_, l)| l.army == army && l.status == LandingStatus::Assault)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            let l = self.navy.landings.get_mut(&id).unwrap();
            l.status = if outcome == LandBattleOutcome::FriendlyVictory && captured {
                LandingStatus::Landed
            } else {
                LandingStatus::Withdrawing
            };
            if l.status == LandingStatus::Withdrawing {
                l.beachhead_until_day = None;
                let a = self.armies.units.get_mut(army).unwrap();
                a.destination = None;
                if a.strength == 0 && a.condition.wounded == 0 {
                    l.status = LandingStatus::Repelled;
                }
                self.armies.pending.retain(|pending| pending != army);
            }
            if l.status != LandingStatus::Withdrawing {
                self.navy.fleets.get_mut(&l.fleet).unwrap().embarked_army = None;
            }
        }
    }
    fn landing_offshore_station(&self, l: &AmphibiousLanding) -> io::Result<NavalStation> {
        let c = catalogue()?;
        let edge = l.route_ids.last()
            .and_then(|id| c.routes.get(id))
            .ok_or_else(|| invalid("landing has no registered final sea leg"))?;
        let zone = edge.sea_zones.last()
            .ok_or_else(|| invalid("landing sea leg has no registered zone"))?;
        Ok(NavalStation::Sea { route_id: edge.id.clone(), zone: zone.clone() })
    }
    pub(in crate::formal_bootstrap) fn restore_landing_reservations(&mut self) -> io::Result<()> {
        // Old Assault saves released the transport reservation even though the
        // escort was still at the beachhead. Only migrate that exact location;
        // a fleet that has sailed away cannot be teleported back by restoration.
        let ids: Vec<_> = self.navy.landings.iter()
            .filter(|(_, l)| l.status == LandingStatus::Assault)
            .map(|(id, _)| id.clone()).collect();
        for id in ids {
            let l = &self.navy.landings[&id];
            let station = self.landing_offshore_station(l)?;
            let f = self.navy.fleets.get_mut(&l.fleet)
                .ok_or_else(|| invalid("landing references unknown escort"))?;
            if f.station != station || f.voyage.is_some() || f.repairing
                || f.embarked_army.as_ref().is_some_and(|army| army != &l.army)
            {
                return Err(invalid("saved assault escort is not available at its beachhead"));
            }
            f.embarked_army = Some(l.army.clone());
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn landing_targets_match_grid_topology(&self) -> bool {
        let topology = self.military_grid_topology();
        self.navy.landings.values().all(|landing| match &landing.target {
            // A named port stores no cell; landing_point resolves it in this world.
            LandingTarget::Port(_) => true,
            LandingTarget::CoastalCell { cell, .. } =>
                cell.band.is_some() && cell.topology() == topology,
        })
    }

    pub(in crate::formal_bootstrap) fn validate_landings(&self) -> io::Result<()> {
        let c = catalogue()?;
        let mut unavailable = BTreeSet::new();
        let mut reserved = BTreeMap::new();
        for (id, l) in &self.navy.landings {
            let Some(a) = self.armies.units.get(&l.army) else {
                return Err(invalid("landing references unknown army"));
            };
            let Some(f) = self.navy.fleets.get(&l.fleet) else {
                return Err(invalid("landing references unknown fleet"));
            };
            if id != &l.id
                || a.government != l.government
                || f.government != l.government
                || !c.ports.contains_key(&l.origin_port_id)
                || !c.ports.contains_key(l.target.port())
                || l.departure_day < 0
                || l.departure_day > self.clock.current_day()
                || l.arrival_day <= l.departure_day
                || l.route_ids.is_empty()
                || l.route_ids.iter().any(|id| !c.routes.contains_key(id))
                || l.provisions > MAX_PROVISIONS
                || self.landing_point(&l.target).is_err()
                || l.status == LandingStatus::Assault
                    && self
                        .land_battle_record()
                        .is_none_or(|b| Some(b.id) != l.battle_id || b.battle.outcome.is_some())
                || l.returning && !matches!(l.status, LandingStatus::Repelled | LandingStatus::Intercepted)
            {
                return Err(invalid("invalid saved amphibious landing"));
            }
            let detained = matches!(l.status, LandingStatus::Captured | LandingStatus::Interned);
            let needs_transport = l.returning || matches!(l.status,
                LandingStatus::Sailing | LandingStatus::Assault | LandingStatus::Withdrawing);
            if needs_transport {
                if !unavailable.insert(l.army.as_str())
                    || reserved.insert(l.fleet.as_str(), l.army.as_str()).is_some()
                    || f.embarked_army.as_ref() != Some(&l.army) || a.destination.is_some()
                {
                    return Err(invalid("invalid landing transport reservation"));
                }
            }
            if matches!(l.status, LandingStatus::Assault | LandingStatus::Withdrawing)
                && (f.station != self.landing_offshore_station(l)? || f.voyage.is_some() || f.repairing)
            {
                return Err(invalid("landing escort has left its beachhead"));
            }
            if l.status == LandingStatus::Withdrawing || detained {
                let battle = self.land_battle_history().iter().chain(self.land_battle_record())
                    .find(|b| Some(b.id) == l.battle_id);
                let (battle_cell, finished_minute) = if let Some(battle) = battle {
                    if battle.battle.outcome.is_none() || battle.control_change().is_some() {
                        return Err(invalid("failed landing has an invalid land battle outcome"));
                    }
                    (battle.cell(), battle.ended_minute.unwrap_or(0))
                } else {
                    let archived = l.battle_id.and_then(|id| self.archived_landing_battle(id))
                        .ok_or_else(|| invalid("failed landing lacks its land battle"))?;
                    (archived.cell, archived.ended_minute)
                };
                let (point, cell) = self.landing_point(&l.target)?;
                if battle_cell != cell || MilitaryCell::at_with_topology(point, a.cell.size_km, self.military_grid_topology()) != Some(a.cell)
                    || a.destination.is_some() || self.armies.engaged(&l.army)
                    || self.armies.pending.contains(&l.army) || l.beachhead_until_day.is_some() || l.returning
                {
                    return Err(invalid("invalid failed beachhead state"));
                }
                if detained && (!unavailable.insert(l.army.as_str())
                    || f.embarked_army.as_ref() == Some(&l.army)
                    || l.detained_by.as_ref().is_none_or(|owner| self.political_organization(owner).is_none()
                        || l.status == LandingStatus::Captured && owner == &l.government)
                    || l.detained_minute.is_none_or(|minute|
                        !(finished_minute..=self.clock.snapshot().total_minutes).contains(&minute)))
                {
                    return Err(invalid("invalid landing detention record"));
                }
            }
            if !detained && (l.detained_by.is_some() || l.detained_minute.is_some()) {
                return Err(invalid("active landing has an orphan detention record"));
            }
        }
        for f in self.navy.fleets.values() {
            if let Some(a) = &f.embarked_army {
                if reserved.get(f.id.as_str()).copied() != Some(a.as_str()) {
                    return Err(invalid("orphan embarked army"));
                }
            }
        }
        Ok(())
    }
}
const MAX_PROVISIONS: u64 = 1_000_000_000_000;
