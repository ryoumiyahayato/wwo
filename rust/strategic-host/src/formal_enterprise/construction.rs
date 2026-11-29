use super::{InitialWorld, organization_registration::OrganizationKind};
use crate::formal_save::invalid;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, BufReader, Read},
    path::{Component, Path},
};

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
    pub fn construction_records(&self) -> impl Iterator<Item = &ConstructionRecord> {
        self.enterprises.construction.0.values()
    }

    pub fn city_parcel_revision(&self) -> u64 { self.parcel_revision }

    pub fn start_enterprise_construction(
        &mut self, actor: &str, project: ConstructionStart,
    ) -> io::Result<&ConstructionRecord> {
        let (enterprise, site) = self.construction_mandate(actor, &project.organization)?;
        let projects = &self.enterprises.construction.0;
        if let Some(record) = projects.get(&project.id) {
            if record.project != project || record.transitions[0].actor != actor {
                return Err(invalid("construction ID is already in use"));
            }
            return Ok(&self.enterprises.construction.0[&project.id]);
        }
        if !valid_project_id(&project.id) || project.footprint_m2 == 0
            || projects.values().any(|record| record.phase().holds_parcel() && record.project.parcel == project.parcel)
        {
            return Err(invalid("invalid construction ID, footprint or occupied industrial parcel"));
        }
        let capacity = industrial_capacity(&self.enterprise_opening.city_models, &project.parcel)?;
        if project.footprint_m2 > capacity {
            return Err(invalid("construction footprint exceeds the industrial parcel capacity"));
        }
        let id = project.id.clone();
        let record = ConstructionRecord {
            prior_parcel_events: Some(self.city_parcel_battle_events(&project.parcel).count()),
            enterprise_id: enterprise.to_owned(),
            expansion_site: (project.kind == ConstructionKind::Expansion).then(|| site.to_owned()),
            project,
            transitions: vec![ConstructionTransition {
                phase: ConstructionPhase::Building,
                minute: self.clock().snapshot().total_minutes,
                actor: actor.to_owned(),
            }],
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
        self.construction_mandate(actor, &record.project.organization)?;
        if record.phase() != expected || !expected.allows(next) {
            return Err(invalid("construction phase changed or does not allow this transition"));
        }
        let minute = self.clock().snapshot().total_minutes;
        let record = self.enterprises.construction.0.get_mut(id).expect("validated project");
        record.transitions.push(ConstructionTransition { phase: next, minute, actor: actor.to_owned() });
        self.parcel_revision = super::next_parcel_revision();
        Ok(record)
    }

    fn construction_mandate(&self, actor: &str, organization: &str) -> io::Result<(&str, &str)> {
        self.construction_enterprise(organization)
            .filter(|_| self.organization_can_manage(organization, actor))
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
                    self.city_parcel_battle_events(&project.parcel).take_while(|e| e.at.total_minutes <= start.minute).count())
                || self.person(&start.actor).is_none()
            {
                return Err(invalid("invalid saved construction start or enterprise binding"));
            }
            let mut previous = start;
            for change in rest {
                if !previous.phase.allows(change.phase) || !(previous.minute..=minute).contains(&change.minute)
                    || self.person(&change.actor).is_none()
                {
                    return Err(invalid("invalid saved construction transition"));
                }
                previous = change;
            }
            let parcel_key = (project.parcel.city_id.as_str(), project.parcel.parcel_id);
            let capacity = match capacities.get(&parcel_key) {
                Some(&capacity) => capacity,
                None => {
                    let capacity = industrial_capacity(&self.enterprise_opening.city_models, &project.parcel)?;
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

fn industrial_capacity(root: &Path, parcel: &CityParcel) -> io::Result<u32> {
    reserve_capacity(root, parcel, "reserved_industrial")
}

pub(super) fn reserve_capacity(root: &Path, parcel: &CityParcel, kind: &str) -> io::Result<u32> {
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
    }

    let catalogue: Catalogue = read_asset(&root.join("catalogue.json"), 32 * 1024 * 1024)?;
    let mut cities = catalogue.cities.iter().filter(|city| city.id.as_deref() == Some(parcel.city_id.as_str()));
    let file = cities.next().and_then(|city| city.plan.as_deref())
        .filter(|_| cities.next().is_none())
        .ok_or_else(|| invalid("construction city has no unique installed plan"))?;
    let path = Path::new(file);
    let mut path_parts = path.components();
    if !matches!(path_parts.next(), Some(Component::Normal(_))) || path_parts.next().is_some() {
        return Err(invalid("invalid city plan path"));
    }
    let plan: Plan = read_asset(&root.join(path), 128 * 1024 * 1024)?;
    if plan.wwo.city_id != parcel.city_id {
        return Err(invalid("city plan identity differs from the construction parcel"));
    }
    let mut matches = plan.wwo.reserves.iter().filter(|reserve| reserve.parcel_id == parcel.parcel_id);
    matches.next().filter(|reserve| {
        matches.next().is_none() && reserve.kind == kind
            && reserve.availability == "unallocated" && reserve.capacity_m2 > 0
    }).map(|reserve| reserve.capacity_m2)
        .ok_or_else(|| invalid(format!("city plan has no matching unallocated {kind} parcel")))
}

fn read_asset<T: DeserializeOwned>(path: &Path, max_bytes: u64) -> io::Result<T> {
    let file = File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > max_bytes {
        return Err(invalid(format!("invalid construction asset size for {}", path.display())));
    }
    Ok(serde_json::from_reader(BufReader::new(file.take(max_bytes + 1)))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use serde_json::json;
    use std::{fs, path::PathBuf, sync::Arc};

    const LONDON: &str = "reba:chandler:817";
    const SHOP: &str = "organization:opening_london_merchant";
    const MANAGER: &str = "person:opening_london_merchant_manager";

    struct TestPlans(PathBuf);

    impl Drop for TestPlans {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0.join("catalogue.json"));
            let _ = fs::remove_file(self.0.join("london.geojson"));
            let _ = fs::remove_dir(&self.0);
        }
    }

    #[test]
    fn issue313_records_authorized_construction_on_a_city_parcel() {
        use ConstructionPhase::*;
        let mut bootstrap = WorldBootstrap::load().unwrap();
        let _plans = if bootstrap.enterprise_opening.city_models.join("catalogue.json").is_file() {
            None
        } else {
            let path = std::env::temp_dir().join(format!("wwo-construction-test-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            let plans = TestPlans(path);
            fs::write(plans.0.join("catalogue.json"), json!({"cities": [
                {"name": "legacy entry"}, {"id": LONDON, "plan": "london.geojson"}
            ]}).to_string()).unwrap();
            fs::write(plans.0.join("london.geojson"), json!({"wwo": {"city_id": LONDON, "reserves": [
                {"type": "reserved_industrial", "parcel_id": [-108, -1], "availability": "unallocated", "capacity_m2": 4940},
                {"type": "reserved_military", "parcel_id": [-108, -10], "availability": "unallocated", "capacity_m2": 4940}
            ]}}).to_string()).unwrap();
            Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().city_models = plans.0.clone();
            Some(plans)
        };
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let player = world.player.clone();
        let mut project = ConstructionStart {
            id: "construction:london_expansion".into(),
            organization: SHOP.into(),
            kind: ConstructionKind::Expansion,
            parcel: CityParcel { city_id: LONDON.into(), parcel_id: [-108, -10] },
            footprint_m2: 800,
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
        restored.change_enterprise_construction(MANAGER, &project.id, Building, Completed).unwrap();
        restored.change_enterprise_construction(MANAGER, &project.id, Completed, Removed).unwrap();
        assert_eq!(restored.start_enterprise_construction(MANAGER, factory).unwrap().phase(), Building);
        assert_eq!(restored.construction_records().count(), 2);
    }
}
