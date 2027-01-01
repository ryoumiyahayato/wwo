use super::{InitialWorld, organization_registration::OrganizationKind};
use crate::formal_save::invalid;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::{Component, Path},
};

#[path = "construction_economy.rs"]
mod economy;
pub(crate) use economy::ConstructionEconomy;

pub use crate::battlefield_terrain::CityParcelId as CityParcel;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstructionKind {
    Expansion,
    NewFactory,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConstructionPhase {
    Building,
    Suspended,
    Completed,
    Cancelled,
    Removed,
}

impl ConstructionPhase {
    pub fn holds_parcel(self) -> bool {
        matches!(self, Self::Building | Self::Suspended | Self::Completed)
    }

    fn allows(self, next: Self) -> bool {
        matches!((self, next),
            (Self::Building, Self::Suspended | Self::Completed | Self::Cancelled)
            | (Self::Suspended, Self::Building | Self::Cancelled)
            | (Self::Completed, Self::Removed))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstructionStart {
    pub id: String,
    pub organization: String,
    pub kind: ConstructionKind,
    pub parcel: CityParcel,
    pub footprint_m2: u32,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstructionTransition {
    pub phase: ConstructionPhase,
    pub minute: i64,
    pub actor: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConstructionRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) prior_parcel_events: Option<usize>,
    pub project: ConstructionStart,
    pub enterprise_id: String,
    pub expansion_site: Option<String>,
    pub transitions: Vec<ConstructionTransition>,
    /// Older parcel-only projects keep their history. New projects always carry a contract.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) economy: Option<ConstructionEconomy>,
}

impl ConstructionRecord {
    pub fn phase(&self) -> ConstructionPhase {
        self.transitions.last().expect("validated project has a start").phase
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(transparent)]
pub(crate) struct ConstructionBook(BTreeMap<String, ConstructionRecord>);

impl ConstructionBook {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn removed_factory(&self, id: &str) -> bool {
        id.strip_prefix("organization:construction_")
            .and_then(|key| self.enterprises.construction.0.get(&format!("construction:{key}")))
            .is_some_and(|r| r.phase() == ConstructionPhase::Removed)
    }

    pub fn construction_records(&self) -> impl Iterator<Item = &ConstructionRecord> {
        self.enterprises.construction.0.values()
    }

    pub fn city_parcel_revision(&self) -> u64 { self.parcel_revision }

    pub fn start_enterprise_construction(
        &mut self, actor: &str, project: ConstructionStart,
    ) -> io::Result<&ConstructionRecord> {
        self.start_funded_construction(actor, project, None)
    }

    pub(in crate::formal_bootstrap) fn start_funded_construction(
        &mut self, actor: &str, project: ConstructionStart, government: Option<&str>,
    ) -> io::Result<&ConstructionRecord> {
        self.construction_mandate(actor, &project.organization)?;
        self.commit_build(actor, project, government)
    }

    pub(in crate::formal_bootstrap) fn start_organization_construction(
        &mut self, project: ConstructionStart, government: Option<&str>,
    ) -> io::Result<()> {
        let org = project.organization.clone();
        self.commit_build(&org,project,government).map(|_| ())
    }

    // The investor's market unit is not proof of either civil jurisdiction.
    // Existing construction records do not need a new grant to retain their obligations.
    pub(in crate::formal_bootstrap) fn check_build_jurisdiction(&self, origin: &str, destination: &str)
        -> io::Result<()> {
        let authority = |place: &str| self.character_location_at(place).admin_id
            .and_then(|d| self.jurisdiction_controller(d));
        let home = authority(origin).ok_or_else(|| invalid("无法确认投资方属地"))?;
        let host = authority(destination).ok_or_else(|| invalid("无法确认厂址属地"))?;
        if home != host && !self.commercial_ports().any(|(p,h,o,_,factories)| factories && h == host
            && o == home && self.transport.network().routing_node(destination)
                .is_some_and(|station| self.treaty_port_terminals(p).iter().any(|s| s == station))) {
            return Err(invalid("外国厂址未获设厂许可"));
        }
        Ok(())
    }

    fn commit_build(&mut self, actor: &str, project: ConstructionStart, government: Option<&str>)
        -> io::Result<&ConstructionRecord> {
        let (enterprise, site) = self.construction_enterprise(&project.organization)
            .ok_or_else(|| invalid("construction requires a registered enterprise and site"))?;
        let projects = &self.enterprises.construction.0;
        if let Some(record) = projects.get(&project.id) {
            if record.project != project || record.transitions[0].actor != actor {
                return Err(invalid("construction ID is already in use"));
            }
            return Ok(&self.enterprises.construction.0[&project.id]);
        }
        if self.allocation_room(&project.organization) == 0 { return Err(invalid("建设执行名额已满")); }
        if !valid_project_id(&project.id) || project.footprint_m2 == 0
            || projects.values().any(|record| record.phase().holds_parcel() && record.project.parcel == project.parcel)
        {
            return Err(invalid("invalid construction ID, footprint or occupied industrial parcel"));
        }
        let capacity = self.ai_calendar.sites.capacity(&project.parcel)
            .unwrap_or_else(|| industrial_capacity(&self.enterprise_opening.city_models, &project.parcel))?;
        if project.footprint_m2 > capacity {
            return Err(invalid("construction footprint exceeds the industrial parcel capacity"));
        }
        let economy = self.prepare_construction_economy(&project, government)?;
        if !self.can_commission_method(&project.organization,&economy.plant,&economy.plant.recipe) {
            return Err(invalid("建设企业未获拟建生产工艺授权"));
        }
        if let Some(org) = self.organization(&project.organization) {
            if org.place != economy.place {
                self.check_build_jurisdiction(&org.place, &economy.place)?;
            }
        }
        let enterprise_id = enterprise.to_owned();
        let expansion_site = (project.kind == ConstructionKind::Expansion).then(|| site.to_owned());
        // Nothing is registered (including a parcel revision) until the entire order clears.
        self.pay_construction(&project, &economy, true)?;
        let id = project.id.clone();
        let record = ConstructionRecord {
            prior_parcel_events: Some(self.city_parcel_battle_event_count(&project.parcel, None)),
            enterprise_id,
            expansion_site,
            project,
            transitions: vec![ConstructionTransition {
                phase: ConstructionPhase::Building,
                minute: self.clock().snapshot().total_minutes,
                actor: actor.to_owned(),
            }],
            economy: Some(economy),
        };
        self.parcel_revision = super::next_parcel_revision();
        Ok(self.enterprises.construction.0.entry(id).or_insert(record))
    }

    /// Commit an effective project change at the world clock. Project completion
    /// and removal are called by the responsible domain after its work resolves.
    pub fn change_enterprise_construction(
        &mut self, actor: &str, id: &str, expected: ConstructionPhase, next: ConstructionPhase,
    ) -> io::Result<&ConstructionRecord> {
        let record = self.enterprises.construction.0.get(id).ok_or_else(|| invalid("unknown construction project"))?;
        if next != ConstructionPhase::Removed || record.economy.is_none() {
            self.construction_mandate(actor, &record.project.organization)?;
        } else if self.population.unit_for_person(actor).is_none() {
            return Err(invalid("拆除须由现任有权人员办理"));
        }
        self.transition_build(actor,id,expected,next)
    }

    pub(in crate::formal_bootstrap) fn change_organization_construction(&mut self, org: &str, id: &str,
        expected:ConstructionPhase, next:ConstructionPhase) -> io::Result<()> {
        if self.enterprises.construction.0.get(id).is_none_or(|r| r.project.organization != org) {
            return Err(invalid("construction sponsor mismatch"));
        }
        self.transition_build(org,id,expected,next).map(|_| ())
    }

    fn transition_build(&mut self,actor:&str,id:&str,expected:ConstructionPhase,next:ConstructionPhase)
        -> io::Result<&ConstructionRecord> {
        let record = &self.enterprises.construction.0[id];
        if record.phase() != expected || !expected.allows(next) {
            return Err(invalid("construction phase changed or does not allow this transition"));
        }
        let factory = record.economy.as_ref().map(|e| e.plant.organization());
        if next == ConstructionPhase::Removed
            && factory.as_deref().is_some_and(|child| !self.can_remove_factory(child, actor)) {
            return Err(invalid("厂房已转让、接管或无有效处置授权"));
        }
        let minute = self.clock().snapshot().total_minutes;
        if next == ConstructionPhase::Completed {
            if !self.construction_ready(record, minute) {
                return Err(invalid("construction lacks paid capital, delivered materials or active building time"));
            }
            self.commission_constructed_enterprise(id)?;
        }
        let record = self.enterprises.construction.0.get_mut(id).expect("validated project");
        record.transitions.push(ConstructionTransition { phase: next, minute, actor: actor.to_owned() });
        self.parcel_revision = super::next_parcel_revision();
        if let Some(child) = factory {
            match next {
                ConstructionPhase::Completed => {
                    self.commission_branch_mandate(&child)?;
                    self.initialize_organization_office(&child);
                }
                ConstructionPhase::Removed => self.retire_removed_branch(&child),
                _ => {}
            }
        }
        // A completed industrial parcel of at least 1,000 m² merits a short notice.
        let record = &self.enterprises.construction.0[id];
        if next == ConstructionPhase::Completed && record.project.footprint_m2 >= 1_000 {
            let project = record.project.clone();
            self.report_construction(&project);
        }
        Ok(&self.enterprises.construction.0[id])
    }

    fn construction_mandate(&self, actor: &str, organization: &str) -> io::Result<(&str, &str)> {
        self.construction_enterprise(organization)
            .filter(|_| self.org_can_operate(organization, actor))
            .ok_or_else(|| invalid("construction requires an authorized enterprise manager and site"))
    }

    fn construction_enterprise(&self, organization: &str) -> Option<(&str, &str)> {
        let org = self.organization(organization).filter(|org| org.kind == OrganizationKind::Enterprise)?;
        let firm = org.firm.as_deref()?;
        self.ledger.default_account(firm)
            .filter(|account| org.account.as_deref() == Some(account.account_id))?;
        Some((firm, org.site.as_deref()?))
    }

    pub(crate) fn validate_enterprise_construction(&self) -> io::Result<()> {
        let mut active = BTreeSet::new();
        let minute = self.clock().snapshot().total_minutes;
        for (center, gaps) in &self.enterprises.expansion_gaps {
            if gaps.is_empty() || !self.macro_economy.local.get(center).is_some_and(|node|
                gaps.iter().all(|(good, days)| node.goods.contains_key(good)
                    && (1..=7).contains(days) && i64::from(*days) <= self.clock.current_day())) {
                return Err(invalid("invalid factory expansion demand history"));
            }
        }
        let mut capacities = BTreeMap::new();
        for (id, record) in &self.enterprises.construction.0 {
            let project = &record.project;
            let Some((firm, site)) = self.construction_enterprise(&project.organization) else {
                return Err(invalid("saved construction has no registered enterprise"));
            };
            let [start, rest @ ..] = record.transitions.as_slice() else {
                return Err(invalid("saved construction has no start"));
            };
            if project.id != *id || !valid_project_id(id) || firm != record.enterprise_id
                || record.expansion_site.as_deref() != (project.kind == ConstructionKind::Expansion).then_some(site)
                || start.phase != ConstructionPhase::Building || start.minute < 0 || start.minute > minute
                || record.prior_parcel_events.is_some_and(|count| count >
                    self.city_parcel_battle_event_count(&project.parcel, Some(start.minute)))
                || start.actor != project.organization && self.person(&start.actor).is_none()
            {
                return Err(invalid("invalid saved construction start or enterprise binding"));
            }
            let mut previous = start;
            for change in rest {
                if !previous.phase.allows(change.phase) || !(previous.minute..=minute).contains(&change.minute)
                    || change.actor != project.organization && self.person(&change.actor).is_none()
                {
                    return Err(invalid("invalid saved construction transition"));
                }
                previous = change;
            }
            let parcel_key = (project.parcel.city_id.as_str(), project.parcel.parcel_id);
            let capacity = match capacities.get(&parcel_key) {
                Some(&capacity) => capacity,
                None => {
                    let capacity = self.ai_calendar.sites.capacity(&project.parcel)
                        .unwrap_or_else(|| industrial_capacity(&self.enterprise_opening.city_models, &project.parcel))?;
                    capacities.insert(parcel_key, capacity);
                    capacity
                }
            };
            if !(1..=capacity).contains(&project.footprint_m2)
                || record.phase().holds_parcel() && !active.insert(parcel_key)
            {
                return Err(invalid("invalid saved construction parcel allocation"));
            }
        }
        Ok(())
    }
}

fn valid_project_id(id: &str) -> bool {
    id.strip_prefix("construction:").is_some_and(crate::formal_bootstrap::local_id) && id.len() <= 240
}

#[derive(Deserialize)]
struct Catalogue { cities: Vec<City> }
#[derive(Deserialize)]
struct City { id: Option<String>, plan: Option<String> }
#[derive(Deserialize)]
struct Plan { wwo: PlanMetadata }
#[derive(Deserialize)]
struct PlanMetadata {
    city_id: String,
    #[serde(default)]
    reserves: Vec<Reserve>,
}
#[derive(Deserialize)]
struct Reserve {
    #[serde(rename = "type")]
    kind: String,
    parcel_id: [i32; 2],
    availability: String,
    capacity_m2: u32,
    #[serde(default)]
    point: Option<[f64; 2]>,
}

/// Coordinates emitted by the procedural city generator for its game parcels.
pub(super) fn allocated_reserve_points(root: &Path, cities: &BTreeSet<&str>)
    -> io::Result<Vec<(CityParcel, [f64; 2])>> {
    let mut points = Vec::new();
    if cities.is_empty() { return Ok(points); }
    let catalogue: Catalogue = read_asset(&root.join("catalogue.json"), 32 * 1024 * 1024)?;
    for city in catalogue.cities {
        let (Some(id), Some(plan)) = (city.id, city.plan) else { continue; };
        if !cities.contains(id.as_str()) { continue; }
        for reserve in plan_reserves(root, &id, &plan)? {
            if let Some(point) = reserve.point {
                points.push((CityParcel { city_id: id.clone(), parcel_id: reserve.parcel_id }, point));
            }
        }
    }
    Ok(points)
}

fn plan_reserves(root: &Path, city: &str, file: &str) -> io::Result<Vec<Reserve>> {
    let path = Path::new(file);
    let mut path_parts = path.components();
    if !matches!(path_parts.next(), Some(Component::Normal(_))) || path_parts.next().is_some() {
        return Err(invalid("invalid city plan path"));
    }
    let path = root.join(path);
    const MAX_PLAN: u64 = 128 * 1024 * 1024;
    // Published GeoJSON puts wwo before features. Read just its metadata, even for
    // a city with millions of geometry coordinates. Older layouts use the full reader.
    const HEADER: &[u8] = br#"{"type":"FeatureCollection","wwo":"#;
    let file = open_asset(&path, MAX_PLAN)?;
    let mut reader = BufReader::new(file.take(MAX_PLAN));
    let metadata = if reader.fill_buf()?.starts_with(HEADER) {
        reader.consume(HEADER.len());
        PlanMetadata::deserialize(&mut serde_json::Deserializer::from_reader(reader))?
    } else {
        read_asset::<Plan>(&path, MAX_PLAN)?.wwo
    };
    if metadata.city_id != city {
        return Err(invalid("city plan identity differs from the construction parcel"));
    }
    Ok(metadata.reserves)
}

// Keep only industrial IDs and capacities for economic sites in this opening.
// The simulation reads this index without opening the city plan on a day boundary.
#[derive(Default)]
pub(super) struct IndustrialSites {
    pub(super) places: BTreeMap<String, String>,
    pub(super) slots: BTreeMap<String, BTreeMap<[i32; 2], u32>>,
}

impl IndustrialSites {
    pub(super) fn load(root: &Path, firms: &BTreeSet<&str>) -> io::Result<Self> {
        let mut sites = Self::default();
        let catalogue: Catalogue = match read_asset(&root.join("catalogue.json"), 32 * 1024 * 1024) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(sites),
            result => result?,
        };
        #[derive(Deserialize)]
        struct Identity { city_id: String, existing_place_ids: Vec<String> }
        let mut places = BTreeMap::new();
        for line in include_str!("../../../../data/world_map/historical/city_landscape_1900/candidates.jsonl").lines() {
            let row: Identity = serde_json::from_str(line)?;
            for place in row.existing_place_ids.into_iter().filter(|p| firms.contains(p.as_str())) {
                places.entry(row.city_id.clone()).or_insert_with(Vec::new).push(place);
            }
        }
        for row in catalogue.cities {
            let (Some(city), Some(file)) = (row.id, row.plan) else { continue };
            let Some(bound) = places.get(&city) else { continue };
            let mut slots = BTreeMap::new();
            let mut seen = BTreeSet::new();
            let reserves = match plan_reserves(root, &city, &file) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                result => result?,
            };
            for reserve in reserves {
                if !seen.insert(reserve.parcel_id) { return Err(invalid("duplicate city reserve")); }
                if reserve.kind == "reserved_industrial" && reserve.availability == "unallocated" && reserve.capacity_m2 > 0 {
                    slots.insert(reserve.parcel_id, reserve.capacity_m2);
                }
            }
            if sites.slots.insert(city.clone(), slots).is_some() { return Err(invalid("duplicate economic site plan")); }
            for place in bound {
                // Several historical city identities may share a formal place. Skip ambiguous sites.
                sites.places.entry(place.clone()).and_modify(|id| id.clear()).or_insert_with(|| city.clone());
            }
        }
        Ok(sites)
    }

    fn capacity(&self, parcel: &CityParcel) -> Option<io::Result<u32>> {
        Some(self.slots.get(&parcel.city_id)?.get(&parcel.parcel_id).copied()
            .ok_or_else(|| invalid("parcel is not an industrial reserve")))
    }
}

fn industrial_capacity(root: &Path, parcel: &CityParcel) -> io::Result<u32> {
    reserve_capacity(root, parcel, "reserved_industrial")
}

pub(super) fn reserve_capacity(root: &Path, parcel: &CityParcel, kind: &str) -> io::Result<u32> {
    let catalogue: Catalogue = read_asset(&root.join("catalogue.json"), 32 * 1024 * 1024)?;
    let mut cities = catalogue.cities.iter().filter(|city| city.id.as_deref() == Some(parcel.city_id.as_str()));
    let file = cities.next().and_then(|city| city.plan.as_deref())
        .filter(|_| cities.next().is_none())
        .ok_or_else(|| invalid("construction city has no unique installed plan"))?;
    let reserves = plan_reserves(root, &parcel.city_id, file)?;
    let mut matches = reserves.iter().filter(|reserve| reserve.parcel_id == parcel.parcel_id);
    matches.next().filter(|reserve| {
        matches.next().is_none() && reserve.kind == kind
            && reserve.availability == "unallocated" && reserve.capacity_m2 > 0
    }).map(|reserve| reserve.capacity_m2)
        .ok_or_else(|| invalid(format!("city plan has no matching unallocated {kind} parcel")))
}

fn open_asset(path: &Path, max_bytes: u64) -> io::Result<File> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return Err(invalid(format!("invalid construction asset size for {}", path.display())));
    }
    Ok(file)
}

fn read_asset<T: DeserializeOwned>(path: &Path, max_bytes: u64) -> io::Result<T> {
    let file = open_asset(path, max_bytes)?;
    let mut bytes = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes { return Err(invalid("construction asset grew during read")); }
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use serde_json::json;
    use std::{fs, path::PathBuf, sync::Arc};

    const LONDON: &str = "reba:chandler:817";
    const SHOP: &str = "organization:opening_london_merchant";
    const MANAGER: &str = "person:opening_london_merchant_manager";

    pub(in crate::formal_bootstrap) struct TestPlans(PathBuf, Vec<String>);

    impl Drop for TestPlans {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("catalogue.json"));
            for plan in &self.1 { let _ = fs::remove_file(self.0.join(plan)); }
            let _ = fs::remove_dir(&self.0);
        }
    }

    // The opening and the native loader both rebuild the site index from city plans.
    pub(in crate::formal_bootstrap) fn industrial_plans(
        b: &mut WorldBootstrap, cities: &[(&str, &str, u32)],
    ) -> TestPlans {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("wwo-materials-{}-{}", std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        let mut plans = TestPlans(path, Vec::new());
        let mut entries = Vec::new();
        for &(name, city, capacity) in cities {
            let file = format!("{name}.geojson");
            let reserves: Vec<_> = (capacity > 0).then(|| json!({
                "type":"reserved_industrial", "parcel_id":[1,1], "availability":"unallocated", "capacity_m2":capacity
            })).into_iter().collect();
            fs::write(plans.0.join(&file), json!({"wwo":{"city_id":city,"reserves":reserves}}).to_string()).unwrap();
            entries.push(json!({"id":city, "plan":file}));
            plans.1.push(file);
        }
        fs::write(plans.0.join("catalogue.json"), json!({"cities":entries}).to_string()).unwrap();
        Arc::get_mut(&mut b.enterprise_opening).unwrap().city_models = plans.0.clone();
        b.ai_calendar = Arc::new(super::super::ai::Calendar::open(
            &b.organization_directory, &b.world, &b.administrative_opening, &plans.0).unwrap());
        plans
    }

    pub(in crate::formal_bootstrap) fn london_plan(bootstrap: &mut WorldBootstrap, case: &str) -> Option<TestPlans> {
        if bootstrap.enterprise_opening.city_models.join("catalogue.json").is_file() {
            None
        } else {
            let path = std::env::temp_dir().join(format!("wwo-construction-{case}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            let plans = TestPlans(path, vec!["london.geojson".into()]);
            fs::write(plans.0.join("catalogue.json"), json!({"cities": [
                {"name": "legacy entry"}, {"id": LONDON, "plan": "london.geojson"}
            ]}).to_string()).unwrap();
            fs::write(plans.0.join("london.geojson"), json!({"wwo": {"city_id": LONDON, "reserves": [
                {"type": "reserved_industrial", "parcel_id": [-108, -1], "availability": "unallocated", "capacity_m2": 4940},
                {"type": "reserved_military", "parcel_id": [-108, -10], "point": [0.4, 2.1], "availability": "unallocated", "capacity_m2": 4940}
            ]}}).to_string()).unwrap();
            Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().city_models = plans.0.clone();
            bootstrap.ai_calendar = Arc::new(super::super::ai::Calendar::open(
                &bootstrap.organization_directory, &bootstrap.world, &bootstrap.administrative_opening, &plans.0).unwrap());
            Some(plans)
        }
    }

    #[test]
    fn issue313_records_authorized_construction_on_a_city_parcel() {
        use ConstructionPhase::*;
        let mut bootstrap = crate::formal_bootstrap::bulk_trade::tests::three_continent_markets(&[
            (531, "place:london", "administrative_region:gb_historic_surrey", "british_isles_1900", 2)
        ]);
        let _plans = london_plan(&mut bootstrap, "issue313");
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let account = world.organization(SHOP).unwrap().account.clone().unwrap();
        world.ledger.transfer("issue313:fee", "account:opening_paris_workshop", &account, 400, 0, "service_fee", SHOP).unwrap();
        let center = world.stock_center("british_isles_1900", "place:london");
        let supply = |w: &mut InitialWorld| {
            for (good, price) in [("cement", 125.), ("steel", 430.), ("lumber", 180.)] {
                w.macro_economy.set_test_local_inventory(&center, good, 1.);
                w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
            }
        };
        supply(&mut world);
        let player = world.player.clone();
        let mut project = ConstructionStart {
            id: "construction:london_expansion".into(),
            organization: SHOP.into(),
            kind: ConstructionKind::Expansion,
            parcel: CityParcel { city_id: LONDON.into(), parcel_id: [-108, -10] },
            footprint_m2: 36,
        };
        assert!(world.start_enterprise_construction(MANAGER, project.clone()).is_err());
        project.parcel.parcel_id = [-108, -1];
        assert!(world.start_enterprise_construction(&player, project.clone()).is_err());
        let record = world.start_enterprise_construction(MANAGER, project.clone()).unwrap();
        assert_eq!(record.expansion_site.as_deref(), Some("site:opening_london_merchant:london"));
        assert_eq!(record.phase(), Building);
        assert_eq!(world.start_enterprise_construction(MANAGER, project.clone()).unwrap().transitions.len(), 1);
        let mut factory = project.clone();
        factory.id = "construction:london_factory".into();
        factory.kind = ConstructionKind::NewFactory;
        assert!(world.start_enterprise_construction(MANAGER, factory.clone()).is_err());
        world.advance_migrated_domains(5, &BTreeMap::new()).unwrap();
        world.change_enterprise_construction(MANAGER, &project.id, Building, Suspended).unwrap();
        assert!(world.change_enterprise_construction(MANAGER, &project.id, Building, Completed).is_err());

        let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        let record = restored.construction_records().next().unwrap();
        assert_eq!(record.project.parcel, project.parcel);
        assert_eq!(record.phase(), Suspended);
        assert_eq!(record.transitions.last().unwrap().minute, 5);
        assert!(restored.start_enterprise_construction(MANAGER, factory.clone()).is_err());
        restored.change_enterprise_construction(MANAGER, &project.id, Suspended, Building).unwrap();
        assert!(restored.change_enterprise_construction(MANAGER, &project.id, Building, Completed).is_err());
        restored.advance_migrated_domains(crate::formal_clock::MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(restored.construction_records().find(|r| r.project == project).unwrap().phase(), Completed);
        let branch = restored.construction_records().find(|r| r.project == project).unwrap()
            .economy.as_ref().unwrap().plant.organization();
        use crate::org_core::AffiliationAction::{Establish, Release};
        assert!(restored.change_enterprise_construction(SHOP, &project.id, Completed, Removed).is_err());
        let authorized = restored.snapshot();
        // Administration takes the mandate away, never the construction title.
        restored.suspend_estate_mandates(&[SHOP.to_owned()], restored.clock.current_day()).unwrap();
        let held = restored.org_registry.reporting_row(&branch).unwrap();
        assert_eq!(restored.proprietor(held).as_deref(), Some(SHOP));
        assert_eq!(held.parent().unwrap().as_str(), SHOP);
        assert!(!held.can_direct(crate::org_core::SuperiorRight::Personnel));
        assert!(!restored.org_can_operate(&branch, MANAGER));
        assert!(restored.change_enterprise_construction(MANAGER, &project.id, Completed, Removed).is_err());
        restored.apply_affiliation_decision(SHOP, &branch, Release).unwrap();
        assert!(restored.change_enterprise_construction(MANAGER, &project.id, Completed, Removed).is_err());
        restored.apply_affiliation_decision(SHOP, &branch, Establish).unwrap();
        let held = restored.org_registry.reporting_row(&branch).unwrap();
        assert_eq!(held.affiliation().unwrap().control.get(), 0);
        assert_eq!(restored.proprietor(held).as_deref(), Some(SHOP));
        assert!(restored.change_enterprise_construction(MANAGER, &project.id, Completed, Removed).is_err());
        drop(restored);

        // An uninterrupted owner's effective mandate also survives renewal.
        let mut restored = bootstrap.restore_native(serde_json::from_value(authorized).unwrap()).unwrap();
        restored.apply_affiliation_decision(SHOP, &branch, Release).unwrap();
        restored.apply_affiliation_decision(SHOP, &branch, Establish).unwrap();
        restored.change_enterprise_construction(MANAGER, &project.id, Completed, Removed).unwrap();
        assert!(restored.removed_factory(&branch));
        assert!(restored.check_affiliation_decision(SHOP, &branch, Establish).is_err());
        assert!(restored.org_registry.reporting_row(&branch).unwrap().parent().is_none());
        restored.validate_affiliations().unwrap();
        supply(&mut restored);
        // Other operators can commission sites on day one. Check the
        // applicant's register and the exact increment in the world book.
        let count = restored.construction_records().count();
        println!("Before second commission {:?}", restored.construction_records()
            .map(|r| (&r.project.organization, &r.project.id)).collect::<Vec<_>>());
        let local = |w: &InitialWorld| w.construction_records()
            .filter(|r| r.project.organization == SHOP)
            .map(|r| r.project.id.clone()).collect::<Vec<_>>();
        assert_eq!(local(&restored), [project.id.clone()]);
        let new_id = factory.id.clone();
        assert_eq!(restored.start_enterprise_construction(MANAGER, factory).unwrap().phase(), Building);
        assert_eq!(restored.construction_records().count(), count + 1);
        let records = local(&restored);
        assert_eq!(records.len(), 2);
        assert!(records.contains(&new_id) && records.contains(&project.id));
    }
}
