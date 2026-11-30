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
    Landed,
    Repelled,
    Intercepted,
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
    pub(in crate::formal_bootstrap) fn navy_army_supplied(&self, id: &str) -> bool {
        self.navy.landings.values().any(|l| {
            l.army == id
                && l.provisions > 0
                && (l.status == LandingStatus::Sailing
                    || l.returning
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
            LandingTarget::Port(_) => MilitaryCell::at(p, 5),
            LandingTarget::CoastalCell { cell, .. } => Some(*cell),
        }
        .filter(|c| {
            matches!(c.size_km, 5 | 25 | 50)
                && c.band.is_some()
                && c.is_valid()
                && MilitaryCell::at(p, c.size_km) == Some(*c)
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
            || self.army_embarked(army_id)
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
            || !self
                .port_owner(origin)
                .is_some_and(|o| self.naval_friend(owner, &o))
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
            .filter(|a| a.organization == owner && a.strength > 0 && !self.armies.engaged(army_id))
            .ok_or_else(|| invalid("army unavailable"))?;
        let members = a.strength + a.condition.wounded;
        let origin_point = from
            .lon_lat
            .ok_or_else(|| invalid("embarkation port has no coordinates"))?;
        if MilitaryCell::at(origin_point, a.cell.size_km) != Some(a.cell) {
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
        if f.ships.transport_capacity() < members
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
        if f.fuel_milli < f.daily_coal_milli() * (days + 1) as u64 {
            return Err(invalid("escort lacks passage fuel"));
        }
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
        self.armies.units.get_mut(army_id).unwrap().destination = None;
        self.armies.pending.retain(|a| a != army_id);
        let f = self.navy.fleets.get_mut(fleet_id).unwrap();
        f.embarked_army = Some(army_id.into());
        f.blockade_target = None;
        f.voyage = Some(FleetVoyage {
            destination: NavalStation::Port(target.port().into()),
            route_ids: routes.clone(),
            departure_day: self.clock.current_day(),
            arrival_day: self.clock.current_day() + days,
        });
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
        self.administrative_opening
            .station_district(self.transport.network(), &p.transport_node_id)
            .or_else(|| {
                p.lon_lat
                    .and_then(|point| self.administrative_opening.district_at(point))
            })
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
                    LandingStatus::Sailing | LandingStatus::Assault | LandingStatus::Landed
                )
            {
                let members = self.armies.units[&l.army].strength
                    + self.armies.units[&l.army].condition.wounded;
                self.navy.landings.get_mut(&id).unwrap().provisions =
                    l.provisions.saturating_sub(members);
            }
            if l.returning {
                if self.navy.fleets[&l.fleet].voyage.is_none()
                    && self.navy.fleets[&l.fleet].station
                        == NavalStation::Port(l.origin_port_id.clone())
                {
                    self.navy.fleets.get_mut(&l.fleet).unwrap().embarked_army = None;
                    self.navy.landings.get_mut(&id).unwrap().returning = false;
                    self.demobilize_after_peace(&[l.government.clone(), l.government.clone()])?;
                } else if self.navy.fleets[&l.fleet].voyage.is_none() {
                    if let Ok(v) =
                        self.fleet_voyage(&l.fleet, NavalStation::Port(l.origin_port_id.clone()))
                    {
                        self.navy.fleets.get_mut(&l.fleet).unwrap().voyage = Some(v);
                    }
                }
                continue;
            }
            if l.status != LandingStatus::Sailing {
                continue;
            }
            if !self
                .port_owner(l.target.port())
                .is_some_and(|o| self.naval_war(&l.government, &o))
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
            f.embarked_army = None;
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
        let (fleet, origin) = (l.fleet.clone(), l.origin_port_id.clone());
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
        let f = self.navy.fleets.get_mut(&fleet).unwrap();
        if f.voyage.is_some() {
            f.station = NavalStation::Sea {
                zone: catalogue()?.routes[&edge].sea_zones[0].clone(),
                route_id: edge,
            };
        }
        f.voyage = None;
        // The unit is absent from the land board throughout the return passage.
        self.navy.landings.get_mut(id).unwrap().returning = true;
        if let Ok(v) = self.fleet_voyage(&fleet, NavalStation::Port(origin)) {
            self.navy.fleets.get_mut(&fleet).unwrap().voyage = Some(v);
        }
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
        for l in self
            .navy
            .landings
            .values_mut()
            .filter(|l| l.army == army && l.status == LandingStatus::Assault)
        {
            l.status = if outcome == LandBattleOutcome::FriendlyVictory && captured {
                LandingStatus::Landed
            } else {
                LandingStatus::Repelled
            };
            if l.status == LandingStatus::Repelled {
                l.beachhead_until_day = None;
            }
        }
    }
    pub(in crate::formal_bootstrap) fn validate_landings(&self) -> io::Result<()> {
        let c = catalogue()?;
        let mut embarked = BTreeSet::new();
        for (id, l) in &self.navy.landings {
            let Some(a) = self.armies.units.get(&l.army) else {
                return Err(invalid("landing references unknown army"));
            };
            let Some(f) = self.navy.fleets.get(&l.fleet) else {
                return Err(invalid("landing references unknown fleet"));
            };
            if id != &l.id
                || a.organization != l.government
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
                || (l.status == LandingStatus::Sailing || l.returning)
                    && (!embarked.insert(&l.army) || f.embarked_army.as_ref() != Some(&l.army))
                || l.status == LandingStatus::Assault
                    && self
                        .land_battle_record()
                        .is_none_or(|b| Some(b.id) != l.battle_id)
            {
                return Err(invalid("invalid saved amphibious landing"));
            }
        }
        for f in self.navy.fleets.values() {
            if let Some(a) = &f.embarked_army {
                if !embarked.contains(a) {
                    return Err(invalid("orphan embarked army"));
                }
            }
        }
        Ok(())
    }
}
const MAX_PROVISIONS: u64 = 1_000_000_000_000;
