//! Independent strategic fleets. All displacement, combat and dockyard rates are
//! explicit game calibration; the source records distinguish them from history.
use super::{
    invalid,
    organization_diplomacy::{Conflict, TreatyKind},
    InitialWorld,
};
use crate::transport::{ModeSet, TransportMode, TransportRequest};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::OnceLock,
};

#[path = "formal_navy/landing.rs"]
mod landing;
#[path = "formal_navy/operations.rs"]
mod operations;
pub use landing::{AmphibiousLanding, LandingStatus, LandingTarget};
#[cfg(test)]
#[path = "formal_navy/tests.rs"]
pub(super) mod tests;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ShipComposition {
    pub battleships: u32,
    pub cruisers: u32,
    pub escorts: u32,
    pub transports: u32,
}
impl ShipComposition {
    pub fn tonnage(&self) -> u64 {
        u64::from(self.battleships) * 12_000
            + u64::from(self.cruisers) * 4_000
            + u64::from(self.escorts) * 500
            + u64::from(self.transports) * 3_000
    }
    pub fn combat_power(&self) -> u64 {
        u64::from(self.battleships) * 100
            + u64::from(self.cruisers) * 35
            + u64::from(self.escorts) * 8
    }
    pub fn transport_capacity(&self) -> u64 {
        u64::from(self.transports) * 1000
    }
    fn count(&self) -> u64 {
        u64::from(self.battleships)
            + u64::from(self.cruisers)
            + u64::from(self.escorts)
            + u64::from(self.transports)
    }
    fn valid(&self) -> bool {
        self.count() > 0 && self.count() <= 100_000
    }
    fn add(&mut self, other: &Self) {
        self.battleships += other.battleships;
        self.cruisers += other.cruisers;
        self.escorts += other.escorts;
        self.transports += other.transports;
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum NavalStation {
    Port(String),
    Sea { route_id: String, zone: String },
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FleetVoyage {
    pub destination: NavalStation,
    pub route_ids: Vec<String>,
    pub departure_day: i64,
    pub arrival_day: i64,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NavalFleet {
    pub id: String,
    pub government: String,
    pub home_port_id: String,
    pub station: NavalStation,
    pub ships: ShipComposition,
    pub integrity_bp: u16,
    pub readiness_bp: u16,
    pub fuel_milli: u64,
    #[serde(default)]
    pub voyage: Option<FleetVoyage>,
    #[serde(default)]
    pub repairing: bool,
    #[serde(default)]
    pub blockade_target: Option<String>,
    #[serde(default)]
    /// Embarked soldiers, or their transport reservation during an assault/withdrawal.
    pub embarked_army: Option<String>,
    #[serde(default)]
    pub opening_theater: String,
}
impl NavalFleet {
    pub fn daily_coal_milli(&self) -> u64 {
        self.ships.tonnage().max(1)
    }
    pub fn effective_power(&self) -> u64 {
        if self.voyage.is_some() || self.repairing || self.fuel_milli < self.daily_coal_milli() {
            return 0;
        }
        (u128::from(self.ships.combat_power())
            * u128::from(self.integrity_bp)
            * u128::from(self.readiness_bp)
            / 100_000_000) as u64
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum SeaControl {
    Unpatrolled,
    FriendlyControl,
    Contested,
    EnemyControl,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NavalEncounter {
    pub day: i64,
    pub zone: String,
    pub fleets: [String; 2],
    pub damage_bp: [u16; 2],
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShipyardOrder {
    pub id: String,
    pub fleet: String,
    pub port_id: String,
    pub ships: ShipComposition,
    pub completes_day: i64,
    pub completed: bool,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct NavyBook {
    pub(super) fleets: BTreeMap<String, NavalFleet>,
    pub(super) encounters: Vec<NavalEncounter>,
    pub(super) shipyards: BTreeMap<String, ShipyardOrder>,
    pub(super) landings: BTreeMap<String, AmphibiousLanding>,
    pub(super) last_day: Option<i64>,
}
impl NavyBook {
    pub(super) fn opening() -> io::Result<Self> {
        Ok(Self {
            fleets: catalogue()?
                .fleets
                .iter()
                .map(|f| (f.id.clone(), f.clone()))
                .collect(),
            ..Default::default()
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct PortRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub transport_node_id: String,
    #[serde(default)]
    pub naval_government: String,
    #[serde(default)]
    pub market_unit: String,
    pub lon_lat: Option<[f64; 2]>,
    #[serde(default)]
    pub dockyard: bool,
}
#[derive(Deserialize)]
pub(crate) struct SeaRouteRecord {
    pub id: String,
    pub from_port_id: String,
    pub to_port_id: String,
    #[serde(default)]
    pub sea_zones: Vec<String>,
    #[serde(default)]
    pub naval_extension: bool,
    #[serde(default)]
    pub duration_days: u32,
    #[serde(default)]
    pub capacity_units: u32,
}
#[derive(Deserialize)]
pub(crate) struct SeaZone {
    pub id: String,
    pub lon_lat: [f64; 2],
    pub open_on: String,
}
pub(crate) struct NavalCatalogue {
    pub ports: BTreeMap<String, PortRecord>,
    pub routes: BTreeMap<String, SeaRouteRecord>,
    pub zones: BTreeMap<String, SeaZone>,
    fleets: Vec<NavalFleet>,
}
pub(crate) fn catalogue() -> io::Result<&'static NavalCatalogue> {
    static DATA: OnceLock<Result<NavalCatalogue, String>> = OnceLock::new();
    DATA.get_or_init(|| {
        let read = || -> io::Result<NavalCatalogue> {
            #[derive(Deserialize)]
            struct Ports {
                ports: Vec<PortRecord>,
            }
            #[derive(Deserialize)]
            struct Routes {
                routes: Vec<SeaRouteRecord>,
            }
            #[derive(Deserialize)]
            struct Opening {
                fleets: Vec<NavalFleet>,
                zones: Vec<SeaZone>,
            }
            let ports: Ports =
                serde_json::from_slice(include_bytes!("../../../data/world_map/ports.json"))?;
            let routes: Routes = serde_json::from_slice(include_bytes!(
                "../../../data/world_map/shipping_routes.json"
            ))?;
            let opening: Opening = serde_json::from_slice(include_bytes!(
                "../../../data/world_map/historical/navies_1900.json"
            ))?;
            let unique = |ids: Vec<&str>| {
                ids.iter().all(|s| !s.is_empty())
                    && ids.iter().collect::<BTreeSet<_>>().len() == ids.len()
            };
            if !unique(ports.ports.iter().map(|p| p.id.as_str()).collect())
                || !unique(routes.routes.iter().map(|r| r.id.as_str()).collect())
                || !unique(opening.fleets.iter().map(|f| f.id.as_str()).collect())
                || !unique(opening.zones.iter().map(|z| z.id.as_str()).collect())
            {
                return Err(invalid("duplicate naval catalogue identity"));
            }
            let c = NavalCatalogue {
                ports: ports.ports.into_iter().map(|p| (p.id.clone(), p)).collect(),
                routes: routes
                    .routes
                    .into_iter()
                    .map(|r| (r.id.clone(), r))
                    .collect(),
                zones: opening
                    .zones
                    .into_iter()
                    .map(|z| (z.id.clone(), z))
                    .collect(),
                fleets: opening.fleets,
            };
            if c.zones.values().any(|z| {
                !z.lon_lat[0].is_finite()
                    || !z.lon_lat[1].is_finite()
                    || z.lon_lat[0].abs() > 180.
                    || z.lon_lat[1].abs() > 90.
            }) {
                return Err(invalid("invalid sea zone coordinates"));
            }
            for r in c.routes.values() {
                if !c.ports.contains_key(&r.from_port_id)
                    || !c.ports.contains_key(&r.to_port_id)
                    || r.sea_zones.iter().any(|z| !c.zones.contains_key(z))
                {
                    return Err(invalid("unregistered naval route port or sea zone"));
                }
            }
            Ok(c)
        };
        read().map_err(|e| e.to_string())
    })
    .as_ref()
    .map_err(|e| invalid(e.clone()))
}
impl InitialWorld {
    pub fn naval_fleets(&self) -> &BTreeMap<String, NavalFleet> {
        &self.navy.fleets
    }
    pub fn naval_encounters(&self) -> &[NavalEncounter] {
        &self.navy.encounters
    }
    pub fn naval_shipyard_orders(&self) -> &BTreeMap<String, ShipyardOrder> {
        &self.navy.shipyards
    }
    pub fn amphibious_landings(&self) -> &BTreeMap<String, AmphibiousLanding> {
        &self.navy.landings
    }
    pub(super) fn naval_war(&self, a: &str, b: &str) -> bool {
        self.bilateral_relation(a, b)
            .is_some_and(|r| r.conflict == Conflict::War)
    }
    fn naval_friend(&self, a: &str, b: &str) -> bool {
        a == b
            || self.bilateral_relation(a, b).is_some_and(|r| {
                r.conflict == Conflict::Peace && r.treaty_index(TreatyKind::Alliance, a).is_some()
            })
    }
    fn port_owner(&self, id: &str) -> Option<String> {
        let p = catalogue().ok()?.ports.get(id)?;
        self.administrative_opening
            .station_district(self.transport.network(), &p.transport_node_id)
            .and_then(|d| {
                self.administration()
                    .get(d)?
                    .controlling_government_org_id
                    .clone()
            })
            .or_else(|| (!p.naval_government.is_empty()).then(|| p.naval_government.clone()))
    }
    fn naval_harbour_access(&self, owner: &str, port: &str) -> bool {
        self.port_owner(port).is_some_and(|controller| {
            self.naval_friend(owner, &controller)
                || catalogue()
                    .ok()
                    .and_then(|c| c.ports.get(port))
                    .is_some_and(|p| {
                        p.naval_government == owner && !self.naval_war(owner, &controller)
                    })
        })
    }
    pub fn sea_control(&self, owner: &str, zone: &str) -> SeaControl {
        let mut friendly = 0u64;
        let mut enemy = 0u64;
        for f in self
            .navy
            .fleets
            .values()
            .filter(|f| matches!(&f.station,NavalStation::Sea {zone:z,..} if z==zone))
        {
            if self.naval_friend(owner, &f.government) {
                friendly += f.effective_power();
            } else if self.naval_war(owner, &f.government) {
                enemy += f.effective_power();
            }
        }
        match (friendly, enemy) {
            (0, 0) => SeaControl::Unpatrolled,
            (a, b) if a > b.saturating_mul(3) / 2 => SeaControl::FriendlyControl,
            (a, b) if b > a.saturating_mul(3) / 2 => SeaControl::EnemyControl,
            _ => SeaControl::Contested,
        }
    }
    pub fn set_naval_blockade(
        &mut self,
        owner: &str,
        fleet: &str,
        target: Option<&str>,
    ) -> io::Result<()> {
        if !self.diplomatic_actor(owner) || target.is_some_and(|t| !self.naval_war(owner, t)) {
            return Err(invalid("naval blockade requires an active declared war"));
        }
        let f = self
            .navy
            .fleets
            .get_mut(fleet)
            .filter(|f| f.government == owner)
            .ok_or_else(|| invalid("fleet command denied"))?;
        f.blockade_target = target.map(str::to_owned);
        self.refresh_naval_access()
    }
    pub(super) fn naval_segment_open(&self, owner: &str, edge: &str) -> bool {
        self.transport.network().sea_access_for(owner, edge)
    }
    pub(super) fn refresh_naval_access(&mut self) -> io::Result<()> {
        let c = catalogue()?;
        let mut restrictions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for f in self.navy.fleets.values() {
            let Some(target) = &f.blockade_target else {
                continue;
            };
            let NavalStation::Sea { zone, .. } = &f.station else {
                continue;
            };
            if !self.naval_war(&f.government, target)
                || f.effective_power() == 0
                || self.sea_control(target, zone) != SeaControl::EnemyControl
            {
                continue;
            }
            for r in c.routes.values().filter(|r| r.sea_zones.contains(zone)) {
                restrictions
                    .entry(target.clone())
                    .or_default()
                    .insert(r.id.clone());
            }
        }
        let mut owners = BTreeMap::new();
        if !restrictions.is_empty() {
            for unit in self.macro_economy.markets().keys() {
                let jurisdictions: Vec<_> = self
                    .customs_shares(unit, None)
                    .into_keys()
                    .flatten()
                    .collect();
                owners.insert(unit.clone(), jurisdictions.clone());
                if let Some(node) = self.transport.network().area_node(unit) {
                    owners.insert(node.into(), jurisdictions);
                }
            }
            for node in self.transport.network().nodes() {
                let exact = self
                    .administrative_opening
                    .station_district(self.transport.network(), &node.id)
                    .and_then(|d| {
                        self.administration()
                            .get(d)?
                            .controlling_government_org_id
                            .clone()
                    });
                if let Some(o) = exact {
                    owners.insert(node.id.clone(), vec![o]);
                } else if let Some(o) = self
                    .transport
                    .network()
                    .unit_at(&node.id)
                    .and_then(|u| owners.get(u))
                    .cloned()
                {
                    owners.insert(node.id.clone(), o);
                }
            }
            for p in c.ports.values() {
                if let Some(o) = self.port_owner(&p.id) {
                    owners.insert(p.transport_node_id.clone(), vec![o]);
                }
            }
        }
        self.transport.set_naval_access(owners, restrictions)?;
        // A command may be followed immediately by a native save. Keep held
        // manifests and refunds consistent without delivering pending arrivals.
        self.macro_economy.settle_held_transport(
            &self.transport, &mut self.ledger, self.clock.snapshot().total_minutes,
        )
    }
    pub(super) fn naval_blockade_pressure(&self, owner: &str) -> bool {
        self.transport.network().has_sea_blockade(owner)
    }
    pub(super) fn validate_navy(&self) -> io::Result<()> {
        let c = catalogue()?;
        let day = self.clock.current_day();
        let station_valid = |s: &NavalStation| match s {
            NavalStation::Port(p) => c.ports.contains_key(p),
            NavalStation::Sea { route_id, zone } => c
                .routes
                .get(route_id)
                .is_some_and(|r| r.sea_zones.contains(zone)),
        };
        for (id, f) in &self.navy.fleets {
            if id != &f.id
                || !id.starts_with("fleet:")
                || self.political_organization(&f.government).is_none()
                || !c.ports.contains_key(&f.home_port_id)
                || !station_valid(&f.station)
                || !f.ships.valid()
                || f.integrity_bp > 10000
                || f.readiness_bp > 10000
                || f.fuel_milli > 1_000_000_000_000
                || f.blockade_target
                    .as_ref()
                    .is_some_and(|o| o == &f.government || self.political_organization(o).is_none())
                || f.voyage.as_ref().is_some_and(|v| {
                    !station_valid(&v.destination)
                        || v.departure_day > day
                        || v.arrival_day <= day
                        || v.departure_day < 0
                        || v.route_ids.is_empty()
                        || v.route_ids.iter().any(|id| !c.routes.contains_key(id))
                })
            {
                return Err(invalid("invalid saved naval fleet"));
            }
        }
        if self.navy.last_day.is_some_and(|d| d < 0 || d > day) {
            return Err(invalid("invalid naval settlement day"));
        }
        for (id, o) in &self.navy.shipyards {
            if id != &o.id
                || !self.navy.fleets.contains_key(&o.fleet)
                || !c.ports.get(&o.port_id).is_some_and(|p| p.dockyard)
                || !o.ships.valid()
                || o.completes_day < 0
            {
                return Err(invalid("invalid shipyard order"));
            }
        }
        self.validate_landings()
    }
}
