//! Independent strategic fleets. All displacement, combat and dockyard rates are
//! explicit game calibration; the source records distinguish them from history.
use super::{
    invalid,
    organization_diplomacy::{Conflict, TreatyKind},
    InitialWorld,
};
use crate::{diagnostics::{Diagnostic, DiagnosticReport}, transport::{ModeSet, TransportMode, TransportRequest}};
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
#[path = "formal_navy/destroyers.rs"]
mod destroyers;
#[path = "formal_navy/fast.rs"]
mod fast;
#[path = "formal_navy/welding.rs"]
mod welding;
#[path = "formal_navy/convoy.rs"]
mod convoy;
#[path = "formal_navy/submarines.rs"]
mod submarines;
pub(super) use submarines::{SeaWatch,FleetFix,WaterReport};
#[path="formal_navy/task_group.rs"]
mod task_group;
pub(super) use task_group::{Screen,StationPass};
#[path = "formal_navy/sonar.rs"]
mod sonar;
#[path = "formal_navy/adoption.rs"]
mod adoption;
pub use landing::{AmphibiousLanding, LandingStatus, LandingTarget};
#[cfg(test)]
#[path = "formal_navy/tests.rs"]
pub(super) mod tests;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ShipComposition {
    #[serde(default)]
    pub carriers: u32,
    pub battleships: u32,
    pub cruisers: u32,
    pub escorts: u32,
    pub transports: u32,
}
impl ShipComposition {
    pub fn tonnage(&self) -> u64 {
        u64::from(self.battleships) * 12_000
            + u64::from(self.carriers) * 12_000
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
            + u64::from(self.carriers)
            + u64::from(self.cruisers)
            + u64::from(self.escorts)
            + u64::from(self.transports)
    }
    fn valid(&self) -> bool {
        self.count() > 0 && self.count() <= 100_000
    }
    fn add(&mut self, other: &Self) {
        self.carriers += other.carriers;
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
        if self.id.starts_with("fleet:series:") {return 0;}
        self.escort_power()
    }
    fn escort_power(&self)->u64 {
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
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct AiNavalPatrol {
    opponent: String,
    return_day: i64,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct NavyBook {
    pub(super) fleets: BTreeMap<String, NavalFleet>,
    pub(super) encounters: Vec<NavalEncounter>,
    pub(super) shipyards: BTreeMap<String, ShipyardOrder>,
    #[serde(default,skip_serializing_if="welding::Book::empty")]
    welding:welding::Book,
    pub(super) landings: BTreeMap<String, AmphibiousLanding>,
    pub(super) last_day: Option<i64>,
    // One current order per existing fleet. No retained history or new ship pool.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ai_patrols: BTreeMap<String, AiNavalPatrol>,
    // Only contracts of the new type create a separately crewed flotilla.
    // Legacy escort orders still join the ordering fleet on delivery.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    destroyers: BTreeMap<String, destroyers::Commission>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    series:BTreeMap<String,destroyers::Batch>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    series_watch:BTreeMap<String,(i64,u64,String)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    cruisers:BTreeMap<String,destroyers::Commission>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    dreadnoughts:BTreeMap<String,destroyers::Commission>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    carriers:BTreeMap<String,destroyers::Commission>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    positions:BTreeMap<String,StationPass>,
    #[serde(skip_serializing_if="fast::Fast::empty")]
    fast:fast::Fast,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    convoys: BTreeMap<String, convoy::Mission>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    submarines: BTreeMap<String, submarines::Boat>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sonar: BTreeMap<String, sonar::Set>,
}
impl NavyBook {
    pub(super) fn trim_encounters(&mut self) {
        const NAVAL_REPORT_WINDOW: usize = 60;
        let discard = self.encounters.len().saturating_sub(NAVAL_REPORT_WINDOW);
        drop(self.encounters.drain(..discard));
    }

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

fn naval_reference_error(record: &str, field: &str, dependency: &str, cause: &str) -> Diagnostic {
    Diagnostic::error("NAVAL_DEPENDENCY_MISSING", "formal_navy", "integrity.navy",
        "舰队调动、港口补给或船坞作业受影响", cause)
        .with_record(record).with_field(field).with_dependency(dependency)
}

fn diagnose_naval_station(c: &NavalCatalogue, record: &str, field: &str, station: &NavalStation, report: &mut DiagnosticReport) {
    match station {
        NavalStation::Port(port) => {
            if !c.ports.contains_key(port) {
                report.push(naval_reference_error(record, field, port, "舰队引用的港口 ID 未登记"));
            }
        }
        NavalStation::Sea { route_id, zone } => {
            match c.routes.get(route_id) {
                None => report.push(naval_reference_error(record, &format!("{field}.route_id"), route_id, "舰队引用的海路 ID 未登记")),
                Some(route) if !route.sea_zones.contains(zone) => {
                    report.push(naval_reference_error(record, &format!("{field}.zone"), zone, "舰队海区不属于引用的海路")
                        .with_expected(format!("海路 {route_id} 登记的海区")));
                }
                _ => (),
            }
            if !c.zones.contains_key(zone) {
                report.push(naval_reference_error(record, &format!("{field}.zone"), zone, "舰队引用的海区 ID 未登记"));
            }
        }
    }
}

impl InitialWorld {
    /// Read-only catalogue choices for the player order form; validation stays in navy orders.
    pub fn naval_port_choices(&self) -> io::Result<impl Iterator<Item = (&str, &str, [f64; 2])>> {
        Ok(catalogue()?.ports.values().filter_map(|port|
            port.lon_lat.map(|point| (port.id.as_str(), port.name.as_str(), point))))
    }
    pub fn naval_patrol_choices(&self) -> io::Result<impl Iterator<Item = (&str, &str)>> {
        Ok(catalogue()?.routes.values().flat_map(|route| route.sea_zones.iter()
            .map(move |zone| (route.id.as_str(), zone.as_str()))))
    }
    pub fn naval_zone_position(&self, zone: &str) -> Option<[f64; 2]> {
        catalogue().ok()?.zones.get(zone).map(|row| row.lon_lat)
    }
    pub fn naval_port_government(&self, port: &str) -> Option<String> { self.port_owner(port) }
    pub fn naval_zone_open(&self, zone: &str) -> bool {
        catalogue().ok().and_then(|c| c.zones.get(zone)).is_some_and(|zone| zone.open_on.as_str() <= "1900-01-01")
    }
    pub fn player_commands_government(&self, owner: &str) -> bool {
        self.player_alive() && self.government_signatory(owner, &self.player)
    }
    pub fn player_naval_blockade_targets<'a>(&'a self, fleet: &str) -> impl Iterator<Item = &'a str> {
        let owner = self.naval_fleets().get(fleet).filter(|f| f.ships.carriers==0 && self.player_commands_government(&f.government))
            .map(|f| f.government.as_str());
        self.government_roster().filter(move |government| owner.is_some_and(|owner|
            self.naval_war(owner, &government.identity.id))).map(|government| government.identity.id.as_str())
    }
    pub fn set_player_naval_blockade(&mut self, fleet: &str, target: Option<&str>) -> io::Result<()> {
        let owner = self.player_fleet_owner(fleet)?;
        self.set_naval_blockade(&owner, fleet, target)
    }
    pub fn deploy_player_naval_fleet(&mut self, fleet: &str, route: &str, zone: &str) -> io::Result<()> {
        let owner = self.player_fleet_owner(fleet)?;
        self.deploy_naval_fleet(&owner, fleet, route, zone)
    }
    pub fn return_player_naval_fleet(&mut self, fleet: &str) -> io::Result<()> {
        let owner = self.player_fleet_owner(fleet)?;
        self.return_naval_fleet(&owner, fleet)
    }
    pub fn order_player_amphibious_landing(&mut self, id: &str, army: &str, fleet: &str,
        origin: &str, target: LandingTarget) -> io::Result<()> {
        let owner = self.player_fleet_owner(fleet)?;
        self.order_amphibious_landing(&owner, id, army, fleet, origin, target, false)
    }
    fn player_fleet_owner(&self, fleet: &str) -> io::Result<String> {
        let owner = &self.naval_fleets().get(fleet).ok_or_else(|| invalid("舰队已不存在"))?.government;
        if !self.player_commands_government(owner) { return Err(invalid("没有该舰队的指挥权限")); }
        Ok(owner.clone())
    }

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
    fn naval_port_district(&self, p: &PortRecord) -> Option<crate::administrative::AdminId> {
        self.administrative_opening.station_district(self.transport.network(), &p.transport_node_id)
            .or_else(|| self.administrative_opening.district_at(p.lon_lat?))
    }
    fn port_owner(&self, id: &str) -> Option<String> {
        let p = catalogue().ok()?.ports.get(id)?;
        if let Some(d) = self.naval_port_district(p) {
            if self.administration().get(d).is_some_and(|row| row.contested) { return None; }
            if let Some(controller) = self.jurisdiction_controller(d) { return Some(controller.to_owned()); }
        }
        (!p.naval_government.is_empty()).then(|| p.naval_government.clone())
    }
    /// A supply agreement can authorize a military berth without changing
    /// the local government. Its loss cannot be bypassed by the opening base.
    fn naval_port_access(&self, owner: &str, port: &str, allow_base: bool) -> bool {
        let Some(p) = catalogue().ok().and_then(|c| c.ports.get(port)) else { return false };
        let district = self.naval_port_district(p);
        if let Some(d) = district {
            if self.imperial_district(d).is_some() {
                return self.supply_controller(d).is_some_and(|g| self.naval_friend(owner, g));
            }
        } else if let Some((subject, parent)) = self.government_scaffold_for_polity(&p.market_unit)
            .and_then(|g| self.fiscal_subject(&g.organization))
        {
            // An unlocated terminal's opening record cannot restore a lost
            // supply right. Its market alone never creates a new berth.
            if p.naval_government == parent.organization && !self.fiscal_affiliation(subject, parent)
                .is_some_and(|a| a.obligations.supplies && a.control.get() > 0) { return false; }
        }
        let Some(controller) = self.port_owner(port) else { return false };
        if self.naval_friend(owner, &controller) { return true; }
        allow_base && p.naval_government == owner && !self.naval_war(owner, &controller)
            && district.is_none_or(|d| {
                let opening = self.administrative_opening.initial.get(d);
                let current = self.administration().get(d);
                opening.zip(current).is_some_and(|(a, b)| a.legal_polity_id == b.legal_polity_id
                    && a.controlling_government_org_id == b.controlling_government_org_id)
            })
    }
    fn naval_harbour_access(&self, owner: &str, port: &str) -> bool {
        self.naval_port_access(owner, port, true)
    }
    fn troop_transport_access(&self, owner: &str, port: &str) -> bool {
        self.naval_port_access(owner, port, false)
    }
    pub fn sea_control(&self, owner: &str, zone: &str) -> SeaControl {
        let mut friendly = 0u64;
        let mut enemy = 0u64;
        for f in self
            .navy
            .fleets
            .values()
            .filter(|f| !self.navy.convoys.contains_key(&f.id)
                && matches!(&f.station,NavalStation::Sea {zone:z,..} if z==zone))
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
        if self.commissioned_carrier(fleet) || self.serial_escort(fleet) || self.navy.convoys.contains_key(fleet) || !self.diplomatic_actor(owner) || target.is_some_and(|t| !self.naval_war(owner, t)) {
            return Err(invalid("naval blockade requires an active declared war"));
        }
        let f = self
            .navy
            .fleets
            .get_mut(fleet)
            .filter(|f| f.government == owner)
            .ok_or_else(|| invalid("fleet command denied"))?;
        f.blockade_target = target.map(str::to_owned);
        self.navy.positions.remove(fleet);
        self.refresh_naval_access()
    }
    pub(super) fn naval_segment_open(&self, owner: &str, edge: &str) -> bool {
        self.transport.network().sea_access_for(owner, edge)
    }
    pub(super) fn rebuild_naval_access(&mut self) -> io::Result<()> {
        self.apply_fleet_access(false)
    }

    fn apply_fleet_access(&mut self, live: bool) -> io::Result<()> {
        let c = catalogue()?;
        let mut exposure: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut protected: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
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
            // The existing control result decides whether a passage closes.
            // An active friendly escort protects the cargo; it does not open the passage.
            let escorted = live && self.navy.fleets.values().any(|e| e.ships.escorts > 0
                && !self.commissioned_destroyer(&e.id)
                && e.effective_power() > 0 && self.naval_friend(target, &e.government)
                && matches!(&e.station, NavalStation::Sea {zone:z,..} if z == zone));
            let susu = (zone == "malacca" && self.economic_opening.industry_susu())
                .then_some(crate::transport::SUSU_SEA);
            for route in c.routes.values().filter(|r| r.sea_zones.contains(zone))
                .map(|r| r.id.as_str()).chain(susu) {
                if live {
                    let table = if escorted { &mut protected } else { &mut exposure };
                    table.entry(target.clone()).or_default().insert(route.to_owned());
                }
                restrictions
                    .entry(target.clone())
                    .or_default()
                    .insert(route.to_owned());
            }
        }
        // Both Black Sea services use the same Constantinople approach.
        // Apply the existing blockade and escort outcome on restore as well.
        if self.economic_opening.black_sea_opening() {
            for table in [&mut restrictions, &mut exposure, &mut protected] {
                for edges in table.values_mut().filter(|edges| edges.contains("sea:013")) {
                    edges.insert(crate::transport::BLACK_SEA.to_owned());
                }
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
                    .and_then(|d| self.jurisdiction_controller(d).map(str::to_owned));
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
        if !live { return self.transport.restore_migration_sea_access(owners, restrictions); }
        for (owner, edges) in protected {
            if let Some(eligible) = exposure.get_mut(&owner) { eligible.retain(|id| !edges.contains(id)); }
        }
        let cover=self.convoy_cover(&exposure);
        self.transport.apply_naval_access(owners, restrictions, &exposure)?;
        for (ticket,edge,start,end,minute) in cover {
            self.transport.cover_new_interception(ticket,&edge,start,end,minute);
        }
        self.retire_convoys();
        Ok(())
    }

    pub(super) fn refresh_naval_access(&mut self) -> io::Result<()> {
        self.apply_fleet_access(true)?;
        // A newly boarded civilian migration may be back at its departure
        // station at the same minute. Retire only already-extinct, safely
        // stopped contracts; this does not settle a living arrival.
        self.finish_extinct_transit(self.transport.migration_clock())?;
        // A command may be followed immediately by a native save. Keep held
        // manifests and refunds consistent without delivering pending arrivals.
        self.macro_economy.settle_held_transport(
            &self.transport, self.finance.trade_ledger(&mut self.ledger)?, self.clock.snapshot().total_minutes,
        )
    }
    pub(super) fn naval_blockade_pressure(&self, owner: &str) -> bool {
        self.transport.network().has_sea_blockade(owner)
    }
    pub(super) fn validate_navy(&self) -> io::Result<()> {
        if !self.valid_station_passes(){return Err(invalid("舰队新航令与实到航迹不符"));}
        self.validate_welding()?;
        self.validate_fast()?;
        let c = catalogue()?;
        let day = self.clock.current_day();
        let mut report = DiagnosticReport::new("integrity.navy");
        let state_error = |record: &str, field: &str, cause: &str| {
            Diagnostic::error("NAVAL_STATE_INVALID", "formal_navy", "integrity.navy",
                "舰队调动、补给或船坞结算无法可靠执行", cause).with_record(record).with_field(field)
        };
        for (id, f) in &self.navy.fleets {
            if id != &f.id || !id.starts_with("fleet:") {
                report.push(state_error(id, "id", "舰队键与记录 ID 不一致或 ID 格式无效").with_actual(&f.id));
            }
            if self.political_organization(&f.government).is_none() {
                report.push(naval_reference_error(id, "government", &f.government, "舰队所属政府 ID 未登记"));
            }
            if !c.ports.contains_key(&f.home_port_id) {
                report.push(naval_reference_error(id, "home_port_id", &f.home_port_id, "舰队母港 ID 未登记"));
            }
            diagnose_naval_station(c, id, "station", &f.station, &mut report);
            if !f.ships.valid() {
                report.push(state_error(id, "ships", "舰艇数量必须为 1 至 100000").with_actual(f.ships.count().to_string()));
            }
            for (field, value, limit) in [("integrity_bp", u64::from(f.integrity_bp), 10000),
                ("readiness_bp", u64::from(f.readiness_bp), 10000), ("fuel_milli", f.fuel_milli, 1_000_000_000_000)] {
                if value > limit {
                    report.push(state_error(id, field, "舰队状态数值超限").with_expected(format!("0..={limit}")).with_actual(value.to_string()));
                }
            }
            if let Some(target) = &f.blockade_target {
                if self.political_organization(target).is_none() {
                    report.push(naval_reference_error(id, "blockade_target", target, "封锁目标政府 ID 未登记"));
                }
                if target == &f.government {
                    report.push(state_error(id, "blockade_target", "舰队不能封锁所属政府").with_dependency(target));
                }
            }
            if let Some(voyage) = &f.voyage {
                diagnose_naval_station(c, id, "voyage.destination", &voyage.destination, &mut report);
                if voyage.departure_day < 0 || voyage.departure_day > day {
                    report.push(state_error(id, "voyage.departure_day", "出航日期不在已发生的世界时间内").with_actual(voyage.departure_day.to_string()));
                }
                if voyage.arrival_day <= day {
                    report.push(state_error(id, "voyage.arrival_day", "未完成航程的到达日期必须晚于当前日").with_actual(voyage.arrival_day.to_string()));
                }
                if voyage.route_ids.is_empty() {
                    report.push(state_error(id, "voyage.route_ids", "航程缺少海路记录"));
                }
                for route in &voyage.route_ids {
                    if !c.routes.contains_key(route) {
                        report.push(naval_reference_error(id, "voyage.route_ids", route, "航程引用的海路 ID 未登记"));
                    }
                }
            }
        }
        if self.navy.last_day.is_some_and(|d| d < 0 || d > day) {
            report.push(state_error("navy", "last_day", "海军结算日期不在已发生的世界时间内"));
        }
        for (id, order) in &self.navy.ai_patrols {
            if self.navy.fleets.get(id).is_none_or(|fleet| fleet.government == order.opponent)
                || self.political_organization(&order.opponent).is_none()
                || order.return_day < 0
            {
                report.push(state_error(id, "ai_patrols", "巡航返令缺少有效舰队、交战方或日期"));
            }
        }
        for (id, o) in &self.navy.shipyards {
            if id != &o.id {
                report.push(state_error(id, "id", "船坞订单键与记录 ID 不一致").with_actual(&o.id));
            }
            if !self.navy.fleets.contains_key(&o.fleet) {
                report.push(naval_reference_error(id, "fleet", &o.fleet, "船坞订单引用的舰队 ID 未登记"));
            }
            if !c.ports.get(&o.port_id).is_some_and(|p| p.dockyard) {
                report.push(naval_reference_error(id, "port_id", &o.port_id, "船坞订单引用的港口不存在或未登记船坞"));
            }
            if !o.ships.valid() {
                report.push(state_error(id, "ships", "船坞订单舰艇数量必须为 1 至 100000"));
            }
            if o.completes_day < 0 {
                report.push(state_error(id, "completes_day", "船坞订单完成日期早于开局"));
            }
        }
        if let Err(error) = self.validate_destroyer_orders() {
            report.push(state_error("navy", "destroyers", &error.to_string()));
        }
        if let Err(error)=self.validate_submarines() {
            report.push(state_error("navy","submarines",&error.to_string()));
        }
        if let Err(error)=self.validate_sonar() {
            report.push(state_error("navy","sonar",&error.to_string()));
        }
        if let Err(error) = self.validate_convoys() {
            report.push(state_error("navy", "convoys", &error.to_string()));
        }
        if let Err(error) = self.validate_landings() {
            report.push(state_error("navy", "landings", &error.to_string()));
        }
        if report.has_errors() { Err(report.into_io()) } else { Ok(()) }
    }
}
