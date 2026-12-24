//! Public interchange among the independently developed resource layers.
//! Raw entries are trusted simulation-side data, never UI records. Filter
//! authority before reading coordinates, deriving clusters, or counting entries.

use crate::{administrative::AdminId, formal_bootstrap::market_party::OrgId, military_grid::MilitaryCell};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ResourceForm {
    NaturalEndowment,
    ManagedStock,
    LatentOrRecoverable,
    SiteOrSoftFactor,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ResourceLayerKind {
    NaturalBase,
    UndergroundDeposit,
    PublicAndPrivateStock,
    InTransitAndDetained,
    PrivateHoards,
    UnclearedBattlefield,
    LostTreasureAndWreck,
    RuinsHeritageAndSoftFactors,
}

impl ResourceLayerKind {
    pub const fn form(self) -> ResourceForm {
        use ResourceForm as Form;
        use ResourceLayerKind as Kind;
        match self {
            Kind::NaturalBase | Kind::UndergroundDeposit => Form::NaturalEndowment,
            Kind::PublicAndPrivateStock | Kind::InTransitAndDetained => Form::ManagedStock,
            Kind::PrivateHoards | Kind::UnclearedBattlefield | Kind::LostTreasureAndWreck => Form::LatentOrRecoverable,
            Kind::RuinsHeritageAndSoftFactors => Form::SiteOrSoftFactor,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ResourceAnchor {
    Admin(AdminId),
    Cell25(MilitaryCell),
    Cell5(MilitaryCell),
    Place(String),
    /// Longitude and latitude in degrees (in that order).
    GeoCoord([f64; 2]),
}

impl ResourceAnchor {
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Admin(_) => true,
            Self::Cell25(cell) => cell.size_km == 25 && cell.is_valid(),
            Self::Cell5(cell) => cell.size_km == 5 && cell.is_valid(),
            Self::Place(id) => !id.trim().is_empty(),
            Self::GeoCoord([lon, lat]) =>
                (-180.0..=180.0).contains(lon) && (-90.0..=90.0).contains(lat),
        }
    }
}

/// A canonical existing key, not a new good, asset class, or currency.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct StandardCommodity(&'static str);

#[derive(Deserialize)]
struct CatalogCommodity { commodity_id: String }
#[derive(Deserialize)]
struct Catalog { commodities: Vec<CatalogCommodity> }

impl StandardCommodity {
    pub fn from_id(id: &str) -> Option<Self> {
        static CATALOG: OnceLock<BTreeMap<String, StandardCommodity>> = OnceLock::new();
        CATALOG.get_or_init(|| {
            let catalog = serde_json::from_str::<Catalog>(include_str!(
                "../../../../data/alpha/commodity_market_1900.json"
            )).expect("embedded formal commodity catalog");
            catalog.commodities.into_iter().map(|row| {
                let canonical: &'static str = Box::leak(row.commodity_id.clone().into_boxed_str());
                (row.commodity_id, StandardCommodity(canonical))
            }).collect()
        }).get(id).copied()
    }

    pub const fn as_str(self) -> &'static str { self.0 }
}

impl Serialize for StandardCommodity {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
impl<'de> Deserialize<'de> for StandardCommodity {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Self::from_id(&id).ok_or_else(|| serde::de::Error::custom("unknown formal commodity"))
    }
}

/// Inventory in thousandths of the existing catalog unit, not a price.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CommodityStack {
    pub commodity: StandardCommodity,
    pub quantity_milli: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceVisibility { Public, RegionalEstimate, SecretIntel }

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AccessRequirement {
    None,
    /// Existing formal organization identity, not a display name.
    Organization(OrgId),
    /// A source-specific key verified against the observer's current dossier.
    /// An unrelated dossier, openness or geographic proximity grants nothing.
    Intel(String),
    OrganizationOrIntel { organization: OrgId, intel: String },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResourceStatus {
    Available, Contested, Geological, Discovered, Working, Suspended, Former,
    PublicStock, PrivateStock, InTransit, Detained, Confiscated, Intercepted,
    Frozen, Unclaimed, Locked, Recoverable, Clearing, Recovered, Decaying,
    Damaged, Abandoned, Heritage, SkillPool,
}

/// 0 = no depletion, 10_000 = fully expired. No timestamp inference from privacy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecayProgress(u16);

impl DecayProgress {
    pub const fn from_basis_points(bp: u16) -> Option<Self> {
        if bp <= 10_000 { Some(Self(bp)) } else { None }
    }
    pub const fn basis_points(self) -> u16 { self.0 }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceSummary {
    pub title: String,
    pub detail: Option<String>,
}

/// A projection candidate, never authority to mutate a source world or ledger.
#[derive(Clone, Debug, PartialEq)]
pub struct ResourceEntry {
    /// Stable source-scoped ID. This is also sensitive before access is checked.
    pub id: String,
    pub anchor: ResourceAnchor,
    pub kind: ResourceLayerKind,
    pub stacks: Vec<CommodityStack>,
    pub status: ResourceStatus,
    pub decay: Option<DecayProgress>,
    pub visibility: ResourceVisibility,
    pub access: AccessRequirement,
    /// Verified level-2 administrative region for coarse estimates. Never
    /// infer it from a secret point; missing evidence suppresses the estimate.
    pub regional_admin: Option<AdminId>,
    /// Observation source time; never extrapolate a future telegraph snapshot.
    pub observed_minute: Option<i64>,
    /// Exact detail; never copy this to an estimate or to an unauthorized UI.
    pub hover: ResourceSummary,
}

impl ResourceEntry {
    /// Conservative visibility policy shape, not an authorization decision.
    pub fn is_well_formed(&self) -> bool {
        if self.id.trim().is_empty() || !self.anchor.is_valid() || self.observed_minute.is_some_and(|m| m < 0) {
            return false;
        }
        match (&self.visibility, &self.access) {
            (ResourceVisibility::Public, AccessRequirement::None) => true,
            (ResourceVisibility::RegionalEstimate, _) => self.regional_admin.is_some(),
            (ResourceVisibility::SecretIntel, AccessRequirement::Organization(_)) => true,
            (ResourceVisibility::SecretIntel, AccessRequirement::Intel(key)
                | AccessRequirement::OrganizationOrIntel { intel: key, .. }) => !key.trim().is_empty(),
            _ => false,
        }
    }
}

/// Organization admission policy supplied by the authoritative directory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrganizationOpenness {
    CustodiansOnly,
    Members,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrganizationRole {
    Custodian,
    Member,
    Outsider,
}

/// Observer capability set valid for one actor and simulation instant.
#[derive(Clone, Debug)]
pub struct ResourceObserver {
    actor: Option<String>,
    acting_for: Option<OrgId>,
    now_minute: i64,
    region: Option<AdminId>,
    organizations: BTreeSet<String>,
    intel: BTreeMap<String, BTreeSet<String>>,
}

impl ResourceObserver {
    pub fn public(now_minute: i64) -> Self {
        Self {
            actor: None,
            acting_for: None,
            now_minute,
            region: None,
            organizations: BTreeSet::new(),
            intel: BTreeMap::new(),
        }
    }

    pub fn for_actor(actor: impl Into<String>, now_minute: i64, region: Option<AdminId>) -> Self {
        let actor = actor.into();
        if actor.trim().is_empty() {
            return Self::public(now_minute);
        }
        Self {
            actor: Some(actor),
            acting_for: None,
            now_minute,
            region,
            organizations: BTreeSet::new(),
            intel: BTreeMap::new(),
        }
    }

    pub fn actor(&self) -> Option<&str> {
        self.actor.as_deref()
    }

    pub(crate) fn acting_for(&self) -> Option<&OrgId> { self.acting_for.as_ref() }

    pub(crate) fn set_acting_for(&mut self, organization: Option<OrgId>) {
        self.acting_for = organization;
    }

    pub fn now_minute(&self) -> i64 {
        self.now_minute
    }

    pub fn region(&self) -> Option<AdminId> {
        self.region
    }

    pub(crate) fn register_membership(
        &mut self,
        person: &str,
        organization: &OrgId,
        openness: OrganizationOpenness,
        role: OrganizationRole,
    ) {
        if self.actor.as_deref() != Some(person)
            || person.trim().is_empty()
            || organization.as_str().trim().is_empty()
        {
            return;
        }
        if role == OrganizationRole::Custodian
            || (role == OrganizationRole::Member && openness == OrganizationOpenness::Members)
        {
            self.organizations.insert(organization.as_str().to_owned());
        } else {
            self.organizations.remove(organization.as_str());
        }
    }

    pub(crate) fn register_hoard_dossier(&mut self, site_id: u64, dossier_id: u64) {
        if self.actor.is_none() || site_id == 0 || dossier_id == 0 {
            return;
        }
        self.intel
            .entry(format!("hoard:{site_id}"))
            .or_default()
            .insert(format!("hoard:{site_id}:dossier:{dossier_id}"));
    }

    pub(crate) fn register_field_cache(&mut self, site_id: u64, minute: i64) {
        if self.actor.is_some() && site_id > 0 && (0..=self.now_minute).contains(&minute) {
            self.intel.entry(format!("hoard:{site_id}")).or_default()
                .insert(format!("hoard:{site_id}:survey:{minute}"));
        }
    }

    /// Survey keys apply strictly to geological deposits and never unlock hoards.
    pub(crate) fn register_geological_survey(&mut self, deposit_entry_id: &str, key: &str) {
        if self.actor.is_none()
            || deposit_entry_id.trim().is_empty()
            || key.trim().is_empty()
            || key.starts_with("hoard:")
        {
            return;
        }
        self.intel
            .entry(deposit_entry_id.to_owned())
            .or_default()
            .insert(key.to_owned());
    }

    pub(crate) fn has_intel(&self, entry_id: &str, key: &str) -> bool {
        self.intel.get(entry_id).is_some_and(|keys| keys.contains(key))
    }

    pub fn permits(&self, entry: &ResourceEntry) -> bool {
        if self.now_minute < 0
            || !entry.is_well_formed()
            || entry.observed_minute.is_some_and(|m| m > self.now_minute)
            || entry.decay.is_some_and(|d| d.basis_points() == 10_000)
            || entry.status == ResourceStatus::Recovered
        {
            return false;
        }
        let org = |o: &OrgId| self.organizations.contains(o.as_str());
        let clue = |key: &str| self.intel.get(&entry.id).is_some_and(|keys| keys.contains(key));
        if matches!(
            entry.kind,
            ResourceLayerKind::PrivateHoards | ResourceLayerKind::LostTreasureAndWreck
        ) {
            return entry.visibility == ResourceVisibility::SecretIntel
                && matches!(&entry.access, AccessRequirement::Intel(key) if key.starts_with("hoard:") && clue(key));
        }
        if matches!(entry.status, ResourceStatus::Geological | ResourceStatus::PrivateStock)
            && entry.visibility != ResourceVisibility::SecretIntel
        {
            return false;
        }
        if entry.kind == ResourceLayerKind::UndergroundDeposit && entry.status == ResourceStatus::Geological {
            return entry.visibility == ResourceVisibility::SecretIntel
                && matches!(&entry.access, AccessRequirement::Intel(key) if key == &entry.id)
                && (clue(&entry.id) || entry.id.strip_suffix(":survey")
                    .is_some_and(|id| clue(&format!("{id}:charted"))));
        }
        match &entry.access {
            AccessRequirement::None => entry.visibility != ResourceVisibility::SecretIntel,
            AccessRequirement::Organization(id) => org(id),
            AccessRequirement::Intel(key) => clue(key),
            AccessRequirement::OrganizationOrIntel { organization, intel } => org(organization) || clue(intel),
        }
    }
}

/// A funded overseas reporting appointment, not an entitlement to inspect the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForeignPost { MilitaryAttache, Consul }

/// Only positive local observations are included; silence is never evidence of absence.
/// No positions, unit IDs, strength, itineraries or undisclosed fort sites leave the host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MilitaryBulletin {
    pub district: AdminId,
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    pub government: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::minute")]
    pub observed_minute: i64,
    #[serde(deserialize_with = "crate::formal_save::record_field::minute")]
    pub delivered_minute: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub mobilization: Option<MilitarySignal>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub fleet: Option<MilitarySignal>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub defensive_works: Option<MilitarySignal>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MilitarySignal { ActivityObserved }

/// Top-level visibility scope for resource layer reads. Default player views use
/// `Observer`; only explicit diagnostic callers may pass `DebugGlobal`.
#[derive(Clone, Debug)]
pub enum ViewerScope {
    Public,
    Observer(ResourceObserver),
    DebugGlobal,
}

impl ViewerScope {
    pub const fn is_debug_global(&self) -> bool {
        matches!(self, Self::DebugGlobal)
    }

    pub fn permits(&self, entry: &ResourceEntry) -> bool {
        match self {
            Self::DebugGlobal => {
                entry.is_well_formed()
                    && entry.status != ResourceStatus::Recovered
                    && !entry.decay.is_some_and(|d| d.basis_points() == 10_000)
            }
            Self::Public => ResourceObserver::public(i64::MAX).permits(entry),
            Self::Observer(observer) => observer.permits(entry),
        }
    }

    pub fn filter_entries(&self, entries: Vec<ResourceEntry>) -> Vec<ResourceEntry> {
        entries.into_iter().filter(|entry| self.permits(entry)).collect()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MineralHaltReason {
    Contested,
    Strike,
    Unfunded,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MineralSiteStatus {
    Undeveloped,
    Active,
    Halted { reason: MineralHaltReason },
    Depleted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MineralSiteLiveState {
    pub resource_id: String,
    pub name: String,
    pub admin_id: AdminId,
    pub commodity_id: String,
    pub anchor: [f64; 2],
    pub status: MineralSiteStatus,
    pub discovered: bool,
    pub deep_surveyed: bool,
    pub shallow_remaining_milli: u64,
    pub deep_remaining_milli: u64,
    pub reserve_milli: u64,
    pub unproven_milli: u64,
    pub extracted_milli: u64,
    pub working_capacity_milli: u64,
    pub daily_limit_milli: u64,
    pub last_extracted_milli: u64,
    pub last_extraction_day: Option<i64>,
    pub extraction_rate_bp: u16,
    pub hours_factor: f64,
    #[serde(default)]
    pub working_depth: u8,
    #[serde(default)]
    pub seam_allowance_milli: u64,
    #[serde(default)]
    pub extraction_today_milli: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MineralSurveyKind {
    Initial,
    Deep,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MineralOperationReceipt {
    pub admin_id: AdminId,
    pub commodity_id: String,
    pub sponsor: String,
    pub cost_centimes: i64,
    pub labor_hours: u64,
    pub working_capacity_milli: u64,
    pub reserve_milli: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_catalog_commodities_are_admitted_and_round_trip() {
        let catalog: Catalog = serde_json::from_str(include_str!(
            "../../../../data/alpha/commodity_market_1900.json"
        )).unwrap();
        assert_eq!(catalog.commodities.len(), 67);
        for item in catalog.commodities {
            let key = StandardCommodity::from_id(&item.commodity_id).unwrap();
            assert_eq!(key.as_str(), item.commodity_id);
            assert_eq!(serde_json::from_str::<StandardCommodity>(&serde_json::to_string(&key).unwrap()).unwrap(), key);
        }
        assert!(StandardCommodity::from_id("wwo_non_catalog_test_item").is_none());
        assert!(serde_json::from_str::<StandardCommodity>("\"wwo_non_catalog_test_item\"").is_err());
    }

    #[test]
    fn anchors_and_decay_have_closed_bounds() {
        let point = [8.0, 50.0];
        let c = MilitaryCell::at(point, 5).unwrap();
        assert!(ResourceAnchor::Cell5(c).is_valid());
        assert!(!ResourceAnchor::Cell25(c).is_valid());
        assert!(!ResourceAnchor::GeoCoord([f64::NAN, 0.0]).is_valid());
        assert!(!ResourceAnchor::GeoCoord([0.0, 90.1]).is_valid());
        assert_eq!(DecayProgress::from_basis_points(10_000).unwrap().basis_points(), 10_000);
        assert!(DecayProgress::from_basis_points(10_001).is_none());
    }

    #[test]
    fn secret_without_positive_requirement_and_estimate_without_region_fail_closed() {
        let mut row = ResourceEntry {
            id: "fixture:1".into(), anchor: ResourceAnchor::GeoCoord([8.0, 50.0]),
            kind: ResourceLayerKind::LostTreasureAndWreck, stacks: vec![],
            status: ResourceStatus::Unclaimed, decay: None,
            visibility: ResourceVisibility::SecretIntel, access: AccessRequirement::None,
            regional_admin: None, observed_minute: Some(0),
            hover: ResourceSummary { title: "fixture".into(), detail: None },
        };
        assert!(!row.is_well_formed());
        row.access = AccessRequirement::Intel("fixture:clue".into());
        assert!(row.is_well_formed());
        row.visibility = ResourceVisibility::RegionalEstimate;
        assert!(!row.is_well_formed());
        row.regional_admin = AdminId::from_pixel(1);
        assert!(row.is_well_formed());
    }
}
