use super::{local_id, InitialWorld, MarketInputs, WorldSources, OPENINGS};
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};

#[path = "formal_organization_registration/directory.rs"]
mod directory;
pub(crate) use directory::OrganizationDirectory;
#[path = "formal_organization_registration/historical_offices.rs"]
mod historical_offices;
pub(super) use historical_offices::{opening_office_for, historical_offices};
use historical_offices::OpeningOffice;
use historical_offices::OPENING_OFFICES;
#[path = "formal_organization_registration/government.rs"]
mod government;
pub use government::{GovernmentAnchor, GovernmentScaffold, GovernmentStatus};
#[path = "formal_organization_registration/funds.rs"]
mod funds;
pub use funds::{FundPayment, OrganizationCapitalTrade};
#[path = "formal_organization_registration/procurement.rs"]
mod procurement;
pub use procurement::{OrganizationGoodsUse, OrganizationProcurement, OrganizationPurchaseQuote};
#[path = "formal_organization_registration/unions.rs"]
pub mod unions;
#[path = "formal_organization_registration/chambers.rs"]
pub mod chambers;
#[path = "formal_organization_registration/parties.rs"]
pub mod parties;
#[path = "formal_organization_registration/lifecycle.rs"]
pub mod lifecycle;
#[path = "formal_organization_registration/founding.rs"]
mod founding;
pub use founding::{AssociationApplication, AssociationForm};
// A collective settlement must fit in one ordinary Ledger::batch_payment.
const MAX_COLLECTIVE_PAYEES: usize = 512;
#[path = "formal_organization_registration/territory.rs"]
mod territory;
pub use territory::{
    InitialController, PoliticalOrganization, PoliticalOrganizationKind, PoliticalOrganizationSeed,
    TerritorialChange, TerritorialDelta, TerritorialEvent, TerritorialOrder,
};

#[path = "formal_organization_registration/civic.rs"]
mod civic;
pub use civic::{CivicCareerTrack, CivicLegality, CivicOrganization, CivicLocation, CivicSource};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum OrganizationKind {
    Enterprise, MutualAid, Government, PoliticalParty, LaborUnion, Conglomerate,
    Syndicate, ParliamentaryFaction, SecretSociety, Underground,
}

impl OrganizationKind {
    pub fn is_civic(self) -> bool {
        matches!(self, Self::PoliticalParty | Self::LaborUnion | Self::Conglomerate | Self::Syndicate
            | Self::ParliamentaryFaction | Self::SecretSociety | Self::Underground)
    }

    pub fn accepts_members(self) -> bool { self == Self::MutualAid || self.is_civic() }

    pub fn label(self) -> &'static str {
        match self {
            Self::Enterprise => "企业", Self::MutualAid => "互助会", Self::Government => "政府",
            Self::PoliticalParty => "政党", Self::LaborUnion => "工会", Self::Conglomerate => "财团",
            Self::Syndicate => "商会与辛迪加", Self::ParliamentaryFaction => "议会与政治派系",
            Self::SecretSociety => "秘密结社", Self::Underground => "地下组织",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrganizationRole { Owner, Manager, Coordinator, Employee, Member, Officeholder }

impl OrganizationRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Owner => "创办人", Self::Manager => "经营负责人", Self::Coordinator => "联络员",
            Self::Employee => "雇员", Self::Member => "会员", Self::Officeholder => "在任官员",
        }
    }
}

pub struct OrganizationMember<'a> {
    pub person: &'a str,
    pub role: OrganizationRole,
    pub title: &'a str,
}

pub struct Organization {
    pub id: String,
    pub name: String,
    pub place: String,
    pub unit: String,
    pub kind: OrganizationKind,
    pub basis: &'static str,
    pub firm: Option<String>,
    pub site: Option<String>,
    pub account: Option<String>,
    pub goods: Vec<String>,
    pub jobs: Vec<String>,
    officer: Option<Officer>,
    opening_member: Option<Officer>,
    // Existing reserve mandates are held by their original opening organizations.
    historical_office: Option<&'static OpeningOffice>,
    pub(crate) terms: Option<RegionalJobTerms>,
}

struct Officer {
    person: String,
    name: String,
    role: OrganizationRole,
}

#[derive(Clone, Copy, Deserialize)]
pub(crate) struct RegionalJobTerms {
    pub positions: usize,
    pub hours: i64,
    pub wage_per_hour: i64,
    pub wage_delay: i64,
    pub skill: u64,
}

impl Organization {
    pub(super) fn avatar_office(id: &str, country: &str, place: &str, unit: &str) -> Self {
        Self {
            id: id.into(), name: country.into(), place: place.into(), unit: unit.into(),
            kind: OrganizationKind::Government, basis: "开局模拟任职", firm: None, site: None,
            account: None, goods: Vec::new(), jobs: Vec::new(), officer: None, opening_member: None,
            historical_office: None, terms: None,
        }
    }

    pub(super) fn principal(&self) -> Option<&str> { self.officer.as_ref().map(|officer| officer.person.as_str()) }

    pub fn is_merchant(&self) -> bool { self.terms.is_some() }

    fn title(&self, person: &str, role: OrganizationRole) -> &'static str {
        if role == OrganizationRole::Officeholder {
            if let Some(office) = opening_office_for(person) { return office.title; }
        }
        if role == OrganizationRole::Officeholder && person.starts_with("person:opening_envoy_") {
            return "政务代表";
        }
        role.label()
    }
}

/// Contracts stay in WorkState and partnership capital stays in the Ledger.
impl OrganizationMembers {
    pub(super) fn retain_current_sessions(&self, ledger: &crate::formal_ledger::Ledger, live: &mut crate::formal_ledger::Retention) {
        self.civic_registry.retain_civic_claims(ledger, live);
        for (id, union) in &self.labor_unions {
            if let Some(s) = &union.last_shift { live.ids.insert(format!("union_shift:{id}:{}", s.day)); }
        }
        for (id, chamber) in &self.chambers {
            if let Some(s) = &chamber.last_settlement { live.ids.insert(format!("cartel:{id}:{}", s.day)); }
        }
        for (&anchor, record) in &self.assemblies {
            live.ids.insert(parties::batch_id(anchor, record.minute / crate::formal_clock::MINUTES_PER_DAY));
        }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrganizationMembers {
    appointments: BTreeSet<String>,
    volunteers: BTreeMap<String, BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    capital_transfers: Vec<funds::CapitalTransfer>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    capital_positions: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    settled_transfers: usize,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    procurements: BTreeMap<String, OrganizationProcurement>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    labor_unions: BTreeMap<String, unions::LaborUnion>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    chambers: BTreeMap<String, chambers::Chamber>,
    #[serde(default, skip_serializing_if = "lifecycle::CivicRegistry::is_empty")]
    civic_registry: lifecycle::CivicRegistry,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    assemblies: BTreeMap<GovernmentAnchor, parties::PolicyRecord>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    visited_cities: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "territory::TerritorialHistory::is_empty")]
    territory: territory::TerritorialHistory,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    territorial_schedule: BTreeMap<i64, Vec<TerritorialOrder>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    military_reserves: BTreeMap<String, MilitaryReserveUse>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MilitaryReserveUse {
    #[serde(default)]
    pub(crate) prior_parcel_events: usize,
    pub parcel: super::CityParcel,
    pub organization: String,
    pub actor: String,
    pub occupied_minute: i64,
    pub released: Option<(String, i64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    governance_at_allocation: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    governance_at_release: Option<usize>,
}

impl InitialWorld {
    pub fn military_reserve_uses(&self) -> impl Iterator<Item = (&str, &MilitaryReserveUse)> {
        self.organization_members.military_reserves.iter().map(|(id, row)| (id.as_str(), row))
    }

    pub(super) fn reserve_authority(&self, organization: &str, actor: &str, parcel: &super::CityParcel) -> io::Result<&str> {
        // The historical ID identifies the issuing government, not a permanent
        // personal mandate. Delegation changes the signature, occupation does
        // not transfer the allocation to the occupying government.
        let office = self.organization(organization).and_then(|org| org.historical_office)
            .ok_or_else(|| invalid("unknown reserve authority"))?;
        let polity = self.sources.polities().get(office.polity).ok_or_else(|| invalid("unknown office polity"))?;
        let issuer = self.organization_directory.governments.for_polity(&polity.runtime_id())
            .ok_or_else(|| invalid("office has no registered government"))?;
        if !self.government_signatory(issuer, actor) {
            return Err(invalid("军用地须由登记政府的现任签署人办理"));
        }
        let district = self.military_reserve_district(&parcel.city_id)?;
        let row = self.administration().get(district).filter(|row|
            row.controlling_government_org_id.as_deref() == Some(issuer)
                && !row.contested && row.occupation != crate::administrative::Occupation::Occupied)
            .ok_or_else(|| invalid("登记政府未实控军用地或属地仍有争议"))?;
        // One captured site need not change control of the whole district.
        if !row.occupied_sites.is_empty() {
            let points = super::enterprise_construction::allocated_reserve_points(
                &self.enterprise_opening.city_models, &BTreeSet::from([parcel.city_id.as_str()]))?;
            let cell = points.into_iter().find(|(key, _)| key == parcel)
                .and_then(|(_, p)| crate::military_grid::MilitaryCell::at_with_topology(p, 5, self.military_grid_topology()))
                .ok_or_else(|| invalid("无法核对军用地所在据点的控制权"))?;
            if row.occupied_sites.iter().any(|(site, _)| *site == cell) {
                return Err(invalid("军用地所在据点已被占领"));
            }
        }
        Ok(issuer)
    }

    pub fn occupy_military_reserve(&mut self, id: &str, organization: &str, actor: &str, parcel: super::CityParcel) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.reserve_authority(organization, actor, &parcel)?;
        let uses = &self.organization_members.military_reserves;
        if let Some(row) = uses.get(id) {
            return if row.parcel == parcel && row.organization == organization && row.actor == actor {
                Ok(())
            } else { Err(invalid("military reserve allocation ID already used")) };
        }
        if !local_id(id) || id.len() > 240 || uses.values().any(|row| row.parcel == parcel && row.released.is_none()) {
            return Err(invalid("invalid allocation ID or military parcel already occupied"));
        }
        super::enterprise_construction::reserve_capacity(&self.enterprise_opening.city_models, &parcel, "reserved_military")?;
        let occupied_minute = self.clock().snapshot().total_minutes;
        let prior_parcel_events = self.city_parcel_battle_event_count(&parcel, None);
        let governance_at_allocation = self.office_history_count(organization);
        self.organization_members.military_reserves.insert(id.to_owned(), MilitaryReserveUse {
            parcel, organization: organization.into(), actor: actor.into(), occupied_minute, prior_parcel_events, released: None,
            governance_at_allocation, governance_at_release: None,
        });
        self.parcel_revision = super::next_parcel_revision();
        Ok(())
    }

    pub fn release_military_reserve(&mut self, id: &str, actor: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let row = self.organization_members.military_reserves.get(id).ok_or_else(|| invalid("unknown military allocation"))?;
        self.reserve_authority(&row.organization, actor, &row.parcel)?;
        if let Some((previous, _)) = &row.released {
            return if previous == actor { Ok(()) } else { Err(invalid("reserve was already released")) };
        }
        let now = self.clock().snapshot().total_minutes;
        let governance_at_release = self.office_history_count(&row.organization);
        let row = self.organization_members.military_reserves.get_mut(id).unwrap();
        row.governance_at_release = governance_at_release;
        row.released = Some((actor.into(), now));
        crate::administrative::AdminStateTable::release_concession(&mut self.administrative_state, id);
        self.parcel_revision = super::next_parcel_revision();
        Ok(())
    }

    fn reserve_city_places(city: &str) -> io::Result<&'static [String]> {
        #[derive(Deserialize)]
        struct CityRef { city_id: String, #[serde(default)] existing_place_ids: Vec<String> }
        static PLACES: std::sync::OnceLock<io::Result<BTreeMap<String, Vec<String>>>> = std::sync::OnceLock::new();
        let places = PLACES.get_or_init(|| {
            include_str!("../../../data/world_map/historical/city_landscape_1900/candidates.jsonl").lines()
                .map(|line| {
                    let city: CityRef = serde_json::from_str(line)?;
                    Ok((city.city_id, city.existing_place_ids))
                }).collect()
        }).as_ref().map_err(|err| invalid(err.to_string()))?;
        Ok(places.get(city).map(Vec::as_slice).unwrap_or_default())
    }

    pub(super) fn military_reserve_place(&self, city: &str) -> Option<&'static str> {
        let mut places = Self::reserve_city_places(city).ok()?.iter()
            .filter(|id| self.administrative_opening.places.contains_key(id.as_str()));
        let first = places.next()?;
        places.all(|p| p == first).then_some(first.as_str())
    }

    pub(super) fn military_reserve_district(&self, city: &str) -> io::Result<crate::administrative::AdminId> {
        let districts: BTreeSet<_> = Self::reserve_city_places(city)?.iter()
            .filter_map(|id| self.administrative_opening.places.get(id).copied()).collect();
        if districts.len() != 1 { return Err(invalid("reserve city has no unambiguous formal district")); }
        Ok(*districts.first().unwrap())
    }

    pub(super) fn validate_military_reserves(&self) -> io::Result<()> {
        let now = self.clock().snapshot().total_minutes;
        let mut intervals: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for (id, row) in self.military_reserve_uses() {
            let office = self.organization(&row.organization).and_then(|org| org.historical_office);
            let served = |actor: &str, minute, cursor| match self.regime_government(&row.organization) {
                Some(_) => self.held_office_at(&row.organization, actor, minute, cursor),
                None => office.is_some_and(|office| office.person == actor) && cursor.is_none(),
            };
            if !local_id(id) || id.len() > 240 || office.is_none()
                || !served(&row.actor, row.occupied_minute, row.governance_at_allocation)
                || !(0..=now).contains(&row.occupied_minute)
                || row.prior_parcel_events > self.city_parcel_battle_event_count(&row.parcel, Some(row.occupied_minute))
                || row.released.is_none() && row.governance_at_release.is_some()
                || row.released.as_ref().is_some_and(|(actor, end)| !served(actor, *end, row.governance_at_release) || !(row.occupied_minute..=now).contains(end)) {
                return Err(invalid("invalid saved military parcel allocation"));
            }
            intervals.entry((&row.parcel.city_id, row.parcel.parcel_id)).or_default()
                .push((row.occupied_minute, row.released.as_ref().map_or(i64::MAX, |(_, end)| *end)));
        }
        for ((city, parcel), mut uses) in intervals {
            uses.sort_unstable();
            if uses.windows(2).any(|w| w[0].1 > w[1].0) { return Err(invalid("overlapping military allocations")); }
            self.military_reserve_district(city)?;
            super::enterprise_construction::reserve_capacity(&self.enterprise_opening.city_models,
                &super::CityParcel { city_id: city.clone(), parcel_id: parcel }, "reserved_military")?;
        }
        Ok(())
    }
}

impl OrganizationMembers {
    fn appoint(&mut self, org: &Organization, resident: &Officer) {
        if resident.role == OrganizationRole::Member {
            self.volunteers.entry(org.id.clone()).or_default().insert(resident.person.clone());
        } else {
            self.appointments.insert(org.id.clone());
        }
    }
}

impl InitialWorld {
    // Only the binding to an existing enterprise is saved. Rebuild public
    // identities from the directory after runtime workshops have been restored.
    fn collective_identity(&self, id: &str, enterprise: &str, kind: OrganizationKind) -> io::Result<Organization> {
        let (prefix, label) = match kind {
            OrganizationKind::LaborUnion => ("organization:union_", "工会"),
            OrganizationKind::Syndicate => ("organization:chamber_", "同业公会"),
            _ => return Err(invalid("invalid collective kind")),
        };
        if !id.strip_prefix(prefix).is_some_and(|key| key.len() <= 128 && local_id(key))
            || self.organization_directory.rows.contains_key(id) || self.organization(id).is_some()
        {
            return Err(invalid("invalid or duplicate collective identity"));
        }
        self.enterprise_account(enterprise)?;
        let anchor = self.organization(enterprise).unwrap();
        Ok(Organization {
            id: id.into(), name: format!("{}{label}", anchor.name), kind,
            place: anchor.place.clone(), unit: anchor.unit.clone(), basis: "企业职工或同业成员联署登记",
            firm: None, site: None, account: None, goods: Vec::new(), jobs: Vec::new(),
            officer: None, opening_member: None, historical_office: None, terms: None,
        })
    }

    pub(super) fn restore_registered_collectives(&mut self) -> io::Result<()> {
        for (id, union) in &self.organization_members.labor_unions {
            let org = self.collective_identity(id, &union.enterprise, OrganizationKind::LaborUnion)?;
            self.runtime_organizations.insert(id.clone(), org);
        }
        for (id, chamber) in &self.organization_members.chambers {
            let org = self.collective_identity(id, &chamber.founder, OrganizationKind::Syndicate)?;
            self.runtime_organizations.insert(id.clone(), org);
        }
        self.restore_civic_registry()?;
        self.validate_labor_unions()?;
        self.validate_chambers()?;
        self.validate_policy_sessions()
    }

    // Opening industrial plants without individual owners act in their own
    // name. Never let an enterprise ID bypass a manager or an insolvency case.
    pub(in crate::formal_bootstrap) fn enterprise_consent(&self, enterprise: &str, actor: &str) -> bool {
        let Some(org) = self.organization(enterprise).filter(|o| o.kind == OrganizationKind::Enterprise) else {
            return false;
        };
        self.org_can_operate(enterprise, actor) || (actor == enterprise && org.principal().is_none()
            && org.firm.as_ref().is_some_and(|firm| self.enterprise_opening.industry.contains_key(firm))
            && super::market_party::OrgId::new(enterprise).is_ok_and(|key|
                self.org_registry.office_control(&key) > 0 && self.org_registry.office_person(&key).is_none())
            && !self.enterprises.equity.contains_key(enterprise)
            && !self.finance.private_credit.sites().any(|s| s.organization == enterprise))
    }

    pub fn organizations(&self) -> impl Iterator<Item = &Organization> {
        self.organization_directory.opening().chain(self.runtime_organizations.values()).chain(self.avatar_office.iter()).chain(self.organization_members.visited_cities.iter()
            .flat_map(|place| self.organization_directory.at(place)))
            .filter(|org| !self.civic_retired(&org.id))
    }

    pub fn organization(&self, id: &str) -> Option<&Organization> {
        if self.civic_retired(id) { return None; }
        self.runtime_organizations.get(id).or_else(|| self.organization_directory.rows.get(id).filter(|org| self.organization_directory.is_opening(id)
            || self.organization_members.visited_cities.contains(&org.place)).or_else(|| self.avatar_office.as_ref().filter(|org| org.id == id)))
    }

    pub(crate) fn appointed_officers(&self) -> impl Iterator<Item = &str> {
        self.appointed_organization_officers().map(|(_, p)| p)
            .chain(self.named_people().filter(|person| self.regime_office_for(person).is_some()))
    }

    pub(in crate::formal_bootstrap) fn appointed_organization_officers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.organization_members.appointments.iter().filter_map(|id| {
            let org = self.organization(id)?;
            if org.kind == OrganizationKind::Government && self.regime_government(id).is_some() { return None; }
            let key = super::market_party::OrgId::new(id).ok()?;
            let person = if self.org_registry.office_registered(&key) {
                self.org_registry.office_person(&key)?
            } else { org.principal()? };
            self.population.unit_for_person(person).map(|_| (id.as_str(), person))
        }).chain(self.org_registry.offices.0.iter().filter_map(|(id, office)| {
            if self.organization_members.appointments.contains(id.as_str()) { return None; }
            let crate::org_core::Principal::Person(p) = office.effective()? else { return None };
            self.population.unit_for_person(p).map(|_| (id.as_str(), p.as_str()))
        }))
    }

    pub(crate) fn referral_members(&self) -> impl Iterator<Item = &str> {
        self.organization_members.volunteers.values().flatten().map(String::as_str)
    }

    pub(crate) fn appointed_coordinator(&self, id: &str) -> Option<&str> {
        let org = self.organization(id)?;
        let officer = org.officer.as_ref()?;
        (officer.role == OrganizationRole::Coordinator && self.organization_members.appointments.contains(id)
        ).then_some(officer.person.as_str())
    }

    pub(crate) fn active_coordinator(&self, id: &str) -> Option<&str> {
        let org = self.organization(id)?;
        let key = super::market_party::OrgId::new(id).ok()?;
        let person = if self.org_registry.office_registered(&key) {
            if self.org_registry.office_control(&key) == 0 || !org.kind.accepts_members() { return None; }
            self.org_registry.office_person(&key)?
        } else { self.appointed_coordinator(id)? };
        (self.current_place(person) == Some(&org.place) && self.eligible_for_civil_work(person)
            && self.work.contract_booking(person).is_none()
            && self.work.dock.get(person).is_none_or(|b| b.rank == 0)).then_some(person)
    }

    pub(crate) fn initialize_organization_members(&mut self) -> io::Result<()> {
        let directory = self.organization_directory.clone();
        self.materialize_organization_members(directory.opening().filter(|org| org.kind != OrganizationKind::Government))
    }

    // A pre-register slot has no evidence of voluntary membership or ordinary
    // appointments. Only the dated historical roster establishes an original
    // office. Current holders and succession remain in their own saved records.
    pub(super) fn legacy_organization_members(&self) -> io::Result<OrganizationMembers> {
        let mut members = OrganizationMembers::default();
        for office in historical_offices()? {
            let Some(row) = self.runtime_people.get(office.person) else { continue };
            if row.name != office.name || row.origin.place_id != office.seat
                || row.origin.birth_year != office.birth_year || row.born_day.is_some() {
                return Err(invalid("historical officeholder differs from the saved resident"));
            }
            let org = &self.organization_directory.rows[office.organization];
            if org.principal() == Some(office.person) {
                members.appointments.insert(org.id.clone());
            }
        }
        Ok(members)
    }

    pub(super) fn initialize_historical_offices(&mut self) -> io::Result<()> {
        let directory = Arc::clone(&self.organization_directory);
        for office in historical_offices()? {
            self.materialize_resident(office.person, office.name.into(), office.seat, office.birth_year, None)
                .map_err(|e| invalid(format!("{} at {}: {e}", office.person, office.seat)))?;
            if let Some(literacy) = office.literacy {
                self.character.system.record_opening_literacy(office.person, literacy.language, literacy.source)
                    .map_err(|e| invalid(format!("{}: {e}", office.person)))?;
            }
            self.activities.register_office_languages(&mut self.character.system, office.person, office.polity)?;
            let org = &directory.rows[office.organization];
            if let Some(principal) = org.officer.as_ref().filter(|p| p.person == office.person) {
                self.organization_members.appoint(org, principal);
            }
        }
        Ok(())
    }

    /// Model a serving official's subsistence, not a historical salary scale.
    /// The allowance is the actual local cost of one daily staple ration.
    pub(super) fn official_food_allowance(&self, person: &str) -> Option<i64> {
        let target = self.activities.meal_milli_for_recovery - self.pending_public_meal(person).is_some() as i64;
        self.official_ration_quote(person, target)
    }

    pub(super) fn official_ration_quote(&self, person: &str, target: i64) -> Option<i64> {
        if target <= 0 { return None; }
        if person != self.player {
            if let Some(offer) = self.local_bread_offer_for(person, target) {
                return offer.price.checked_mul(target);
            }
        }
        let unit = self.market_unit_for_person(person)?;
        let center = self.stock_center(unit, self.current_place(person)?);
        let mut offers = crate::formal_livelihood::MEAL_GOODS.iter().filter_map(|&good| {
            let row = self.macro_economy.local_good(&center, good)?;
            let stock = (row.inventory * 1000.).floor() as i64;
            if stock <= 0 { return None; }
            let price = self.retail_quote_at(unit, &center, good, 1).ok()?.unit_centimes;
            (price > 0).then_some((row.ask_ticks_at(price), price, good, stock))
        }).collect::<Vec<_>>();
        offers.sort_unstable();
        let mut remaining = target;
        let mut cost = 0_i64;
        for (_, price, good, stock) in offers {
            let quantity = remaining.min(stock);
            cost = cost.checked_add(self.macro_economy.retail_quote(unit, &center, good, quantity, price).ok()?.amount_centimes)?;
            remaining -= quantity;
            if remaining == 0 { break; }
        }
        (cost > 0).then_some(cost)
    }

    // Today's unsatisfied meals only. A serving official may draw on the
    // remaining treasury once across all buyers; the bid itself pays nobody.
    pub(super) fn unfilled_meal_bids(&self, day: u32) -> BTreeMap<String, Vec<(u64, u64)>> {
        use crate::formal_livelihood::{FoodShortfall, MEAL_GOODS};
        let mut result = BTreeMap::<String, Vec<_>>::new();
        let mut funds = BTreeMap::new();
        for person in self.named_people() {
            let Some(life) = self.person_livelihood(person) else { continue };
            let Some(last) = life.last_day.filter(|v| v.day == day && matches!(v.food_shortfall,
                Some(FoodShortfall::InsufficientStock | FoodShortfall::InsufficientCash))) else { continue };
            let deficit = last.food_required_milli - last.food_received_milli - life.food_held_milli
                - self.pending_public_meal(person).is_some() as i64;
            if deficit <= 0 { continue; }
            let Some(account) = life.budget else { continue };
            let Some(unit) = self.market_unit_for_person(person) else { continue };
            let Some(place) = self.current_place(person) else { continue };
            let center = self.stock_center(unit, place);
            let Some(node) = self.macro_economy.local.get(&center) else { continue };
            let mut cash = account.available.max(0) as u64;
            if let Some(gov) = self.regime_office_for(person).filter(|g| self.serves_government(g, person)) {
                let treasury = funds.entry(gov).or_insert_with(||
                    self.ledger.default_account(gov).map_or(0, |a| a.available.max(0) as u64));
                let cap = MEAL_GOODS.iter().filter_map(|&good| {
                    let row = node.goods.get(good)?;
                    let ticks = row.ask_ticks_at(row.price_centimes);
                    Some(crate::formal_household::demand::precise_expense(deficit as u64, ticks as u64))
                }).max().unwrap_or(0);
                let top_up = cap.saturating_sub(cash).min(*treasury);
                *treasury -= top_up;
                cash += top_up;
            }
            if cash > 0 { result.entry(center).or_default().push((deficit as u64, cash)); }
        }
        result
    }

    pub(in crate::formal_bootstrap) fn official_support_reserve(&self, government: &str, days: i64) -> i64 {
        self.government_cabinet(government).into_iter().flat_map(|cabinet| cabinet.members())
            .filter(|person| self.serves_government(government, person))
            .filter_map(|person| {
                let cost = self.official_food_allowance(person)?;
                let cash = self.ledger.default_account(person).map_or(0, |account| account.available);
                Some(cost.saturating_mul(days).saturating_sub(cash).max(0))
            }).fold(0_i64, i64::saturating_add)
            .min(crate::formal_ledger::MAX_AMOUNT)
    }

    /// One opening fiscal advance covers the interval before the first scheduled
    /// tax review. Existing market receipts/reserves fund it; no cash is endowed.
    /// This is called only for a new world, never while restoring a save.
    pub(super) fn initialize_official_support(&mut self) -> io::Result<()> {
        // Materializing opening officials changes the population revision.
        // Refresh the shared population inputs once for all their ration quotes.
        self.refresh_administrative_markets();
        let mut appropriations = BTreeMap::<String, i64>::new();
        for person in self.named_people() {
            let Some(government) = self.regime_office_for(person) else { continue; };
            let Some(cost) = self.official_food_allowance(person) else { continue; };
            let amount = appropriations.entry(government.to_owned()).or_default();
            *amount = amount.saturating_add(cost.saturating_mul(super::ai::REVIEW_DAYS + 1))
                .min(crate::formal_ledger::MAX_AMOUNT);
        }
        for (government, budget) in appropriations {
            let Some(unit) = self.political_organization(&government)
                .and_then(|org| org.opening_polity_id.as_deref()).and_then(|id| id.strip_prefix("state:"))
                .and_then(|polity| self.sources.polity_population_bindings().get(polity)).cloned()
                .filter(|unit| self.macro_economy.markets().contains_key(unit)) else { continue };
            let amount = budget.min(self.macro_economy.trade_budget(&unit, &self.ledger));
            if amount > 0 {
                let treasury = self.ledger.treasury_account(&government)?;
                self.macro_economy.remit_opening_official_support(&unit, &mut self.ledger, &treasury, amount)?;
            }
        }
        self.settle_official_support(0)
    }

    /// Fund the first four-week review from settled opening sales only.
    /// The target concerns all fiscal jurisdictions (not just named officeholders).
    pub(super) fn allocate_opening_levies(&mut self) -> io::Result<()> {
        let areas: Vec<_> = self.macro_economy.markets().keys().cloned().collect();
        for unit in areas {
            let shares = self.jurisdiction_shares(&unit, None, true);
            let total: i64 = shares.values().sum();
            if total <= 0 { continue; }
            let mut terms = Vec::new();
            for (owner, weight) in shares {
                let Some(owner) = owner else {continue};
                let Some(rate) = self.tax_rates(&owner).map(|r| i64::from(r.domestic_bp)) else {continue};
                if weight == 0 || rate == 0 {continue;}
                terms.push((self.ledger.treasury_account(&owner)?, weight, rate));
            }
            self.macro_economy.remit_opening_working_levies(&unit, total, &terms, &mut self.ledger)?;
        }
        Ok(())
    }

    pub(super) fn settle_official_support(&mut self, minute: i64) -> io::Result<()> {
        let day = minute / super::MINUTES_PER_DAY;
        let cabinets = self.current_cabinet_seats();
        let claims: Vec<_> = self.named_people().filter_map(|person| {
            let &government = cabinets.get(person)?;
            let budget = self.ledger.default_account(person)?;
            // Deduct today's actual portion only from today's payment. A
            // delivered counter order is stock, not a second claim for cash.
            let life = self.person_livelihood(person)?;
            let target = (self.staple_weight_target() - life.food_received_today_milli
                - i64::from(self.pending_public_meal(person).is_some())).saturating_sub(life.food_held_milli);
            let due = self.official_ration_quote(person, target)?.saturating_sub(budget.available).max(0);
            (due > 0).then(|| (government.to_owned(), person.to_owned(), budget.account_id.to_owned(), due))
        }).collect();
        for (government, person, account, due) in claims {
            let payment = format!("official_support:{government}:{person}:{day}");
            if self.ledger.payment(&payment).is_some() { continue; }
            let Some(treasury) = self.ledger.default_account(&government) else { continue };
            let amount = due.min(treasury.available);
            if amount > 0 {
                let from = treasury.account_id.to_owned();
                self.ledger.transfer(&payment, &from, &account, amount, minute, "wage", &government)?;
            }
        }
        Ok(())
    }

    // A place in this set has a real payroll registry and a zero-balance
    // shop account. Preserve the earlier save key for already visited cities.
    pub(super) fn register_regional_organizations(&mut self) -> io::Result<()> {
        let directory = Arc::clone(&self.organization_directory);
        for place in directory.regional_places() {
            self.register_arrival_organizations(place)?;
        }
        Ok(())
    }

    pub(super) fn register_arrival_organizations(&mut self, place: &str) -> io::Result<()> {
        if self.organization_members.visited_cities.contains(place) { return Ok(()); }
        let directory = &self.organization_directory;
        let Some(shop) = directory.at(place).find(|org| org.is_merchant()) else { return Ok(()) };
        if self.market_unit_at(place) != Some(&shop.unit) || self.residence_unit_at(place).is_none() {
            return Ok(());
        }
        let firm = shop.firm.as_deref().ok_or_else(|| invalid("商号缺少经营登记"))?;
        let account = shop.account.as_deref().ok_or_else(|| invalid("商号缺少结算账户"))?;
        if self.ledger.default_account(firm).is_some() {
            return Err(invalid("重复登记地区商号"));
        }
        Arc::make_mut(&mut self.work_opening).register_regional(directory.at(place))?;
        self.ledger.open_merchant_accounts(firm, account, std::iter::empty())?;
        self.organization_members.visited_cities.insert(place.to_owned());
        Ok(())
    }

    pub(super) fn restore_organization_jobs(&mut self, members: &OrganizationMembers) -> io::Result<()> {
        for place in &members.visited_cities {
            let directory = &self.organization_directory;
            let shop = directory.at(place).find(|org| org.is_merchant()).ok_or_else(|| invalid("unknown visited merchant city"))?;
            if self.market_unit_at(place) != Some(&shop.unit) {
                return Err(invalid("visited merchant city has no statistical market"));
            }
            Arc::make_mut(&mut self.work_opening).register_regional(directory.at(place))?;
        }
        Ok(())
    }

    fn materialize_organization_members<'a>(&mut self, organizations: impl Iterator<Item = &'a Organization>) -> io::Result<()> {
        let birth_year = u16::try_from(self.clock.current_date().year - 30).map_err(io::Error::other)?;
        for org in organizations {
            for resident in org.officer.iter().chain(org.opening_member.as_ref()) {
                // A previous slot may already use this identity or have no unassigned residents.
                if self.person(&resident.person).is_some() || self.residence_unit_at(&org.place)
                    .and_then(|unit| self.materialization_cohort(&self.population, unit, birth_year, None)).is_none() {
                    continue;
                }
                self.materialize_resident(&resident.person, resident.name.clone(), &org.place, birth_year, None)?;
                self.organization_members.appoint(org, resident);
            }
        }
        Ok(())
    }

    pub(crate) fn validate_organization_members(&self) -> io::Result<()> {
        self.validate_organization_capital()?;
        for place in &self.organization_members.visited_cities {
            if self.organization_directory.at(place).any(|org| self.organization_members.appointments.contains(&org.id))
                && self.organization_directory.at(place).any(|org| !self.organization_members.appointments.contains(&org.id)) {
                return Err(invalid("incomplete legacy appointments in registered city"));
            }
        }
        for id in &self.organization_members.appointments {
            let org = self.organization(id).ok_or_else(|| invalid("unknown organization appointment"))?;
            let officer = org.officer.as_ref().ok_or_else(|| invalid("appointment has no registered officer"))?;
            if !self.runtime_people.get(&officer.person).is_some_and(|row| {
                row.name == officer.name && row.origin.place_id == org.place && row.born_day.is_none()
                    && opening_office_for(&officer.person).map_or_else(
                        || (1870..=self.clock.current_date().year - 30).contains(&i64::from(row.origin.birth_year)),
                        |office| row.origin.birth_year == office.birth_year,
                    )
            }) { return Err(invalid("organization officer differs from appointed resident")); }
        }
        for office in historical_offices()? {
            let org = &self.organization_directory.rows[office.organization];
            let present = self.runtime_people.contains_key(office.person);
            let appointed = self.organization_members.appointments.contains(office.organization);
            if (present && !appointed) || (org.principal() == Some(office.person) && present != appointed) {
                return Err(invalid("historical officeholder differs from the opening appointment"));
            }
        }
        for (id, people) in &self.organization_members.volunteers {
            if self.labor_union(id).is_some() || self.chamber(id).is_some() || self.civic_chapter(id).is_some()
                || people.is_empty() || !self.organization(id).is_some_and(|org| {
                org.kind.accepts_members() && people.iter().all(|person| {
                    Some(person.as_str()) != org.principal()
                        && self.person_age_years(person).is_ok_and(|age| age >= 18)
                })
            }) { return Err(invalid("unknown association or member")); }
        }
        let mut partners = BTreeSet::new();
        for org in self.organizations().filter(|org| org.kind == OrganizationKind::Enterprise) {
            let firm = org.firm.as_deref().unwrap();
            if self.ledger.default_account(firm).as_ref().map(|a| a.account_id) != org.account.as_deref() {
                return Err(invalid("organization settlement account differs from its registered firm"));
            }
            if org.is_merchant() {
                if let Some(manager) = self.work.merchant_manager(firm) {
                    if org.principal() != Some(manager) && !self.local_merchant_deputy(org, manager)
                        && !matches!(self.organization_role(org, manager),
                        Some(OrganizationRole::Owner | OrganizationRole::Manager)) {
                        return Err(invalid("商号经理合同与登记权限不符。"));
                    }
                }
                let subscription = format!("partnership:{}", org.id);
                let payer = if let Some(minute) = self.ledger.payment_minute(&subscription) {
                    let owner = self.identities.keys().find(|id| self.was_controller_at(id, minute)
                        && self.ledger.payment_party(&subscription, true) == Some(id.as_str())
                        && self.has_partnership_as(org, self.estate_owner(id)))
                        .ok_or_else(|| invalid("subscription lacks its original personal payment"))?;
                    if !partners.insert(owner) { return Err(invalid("person holds conflicting management appointments")); }
                    Some(owner)
                } else { None };
                let mut subscribed = false;
                for receipt in self.ledger.personal_receipts(firm).filter(|r| r.incoming && r.kind == "equity_issue") {
                    // Timed investments have separate owner consent and full capital validation.
                    if receipt.id.strip_prefix("character-equity:").and_then(|s| s.parse::<u64>().ok())
                        .and_then(|id| self.character_action(id)).is_some_and(|r|
                            r.outcome == super::character_actions::ActionOutcome::Succeeded && r.quote.capital == receipt.amount
                            && matches!(&r.order, super::character_actions::CharacterAction::Invest { offer }
                                if self.character_actions.offers.get(offer).is_some_and(|o| o.organization == org.id))) {
                        continue;
                    }
                    if payer.is_some() && receipt.id == subscription {
                        subscribed = true;
                    } else if subscribed || receipt.reference != org.id || !receipt.id.strip_prefix("contribution:")
                        .is_some_and(|suffix| suffix.parse::<u64>().is_ok_and(|n| (1..self.next_living_record).contains(&n) && n.to_string() == suffix))
                        || !payer.is_some_and(|original| self.ledger.payment_party(receipt.id, true).is_some_and(|id|
                            self.estates.entitled_at(original, id, receipt.minute)
                                && self.ledger.default_account(id).is_some_and(|p| self.ledger.has_payment(receipt.id,
                                    p.account_id, org.account.as_deref().unwrap(), receipt.amount, "equity_issue", &org.id)))) {
                        return Err(invalid("capital payment has no matching subscription or contribution"));
                    }
                }
                if (subscribed || self.ledger.partnership(&subscription).is_some()) != payer.is_some() { return Err(invalid("firm's capital differs from its subscription")); }
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn has_partnership(&self, org: &Organization) -> bool {
        self.has_partnership_as(org, &self.player)
    }

    fn has_partnership_as(&self, org: &Organization, person: &str) -> bool {
        let Some(terms) = org.terms else { return false };
        let subscription = format!("partnership:{}", org.id);
        let Some(payer) = self.ledger.payment_party(&subscription, true) else { return false };
        if self.estate_owner(payer) != person { return false; }
        let Some(from) = self.ledger.default_account(payer) else { return false };
        let Some(to) = org.account.as_deref() else { return false };
        self.ledger.has_payment(&subscription, from.account_id, to,
                                terms.hours * terms.wage_per_hour, "equity_issue", &org.id)
    }

    // Only a vacant independent shop can delegate operations to a resident.
    // Keep the founder's title and all equity, estate and partnership rights.
    fn independent_merchant(&self, org: &Organization) -> bool {
        org.is_merchant() && self.organization_members.appointments.contains(&org.id)
            && !self.enterprises.equity.contains_key(&org.id)
            && self.enterprises.construction.sponsor(&org.id).is_none()
    }

    fn local_merchant_deputy(&self, org: &Organization, person: &str) -> bool {
        self.independent_merchant(org) && self.person_home(person) == Some(&org.place)
            && self.person_age_years(person).is_ok_and(|age| age >= 18)
            && self.ledger.default_account(person).is_some()
    }

    pub(super) fn merchant_operator<'a>(&'a self, org: &'a Organization) -> Option<&'a str> {
        if !self.counter_open(&org.id) || !self.organization_operating(&org.id) { return None; }
        let present = |person: &&str| self.population.unit_for_person(person).is_some()
            && self.current_place(person) == Some(org.place.as_str())
            && self.org_can_operate(&org.id, person);
        let key = super::market_party::OrgId::new(&org.id).ok()?;
        self.org_registry.office_person(&key).filter(present)
            .or_else(|| self.work.merchant_manager(org.firm.as_deref()?).filter(present))
            .or_else(|| org.principal().filter(present))
            .or_else(|| self.ledger.payment_party(&format!("partnership:{}", org.id), true)
                .map(|payer| self.estate_owner(payer)).filter(present))
            // An autonomous order uses the shop's own account. This ID is
            // never accepted by a command which authenticates a person.
            .or(Some(org.id.as_str()))
    }

    pub(super) fn appoint_merchant_managers(&mut self) -> io::Result<()> {
        let shops: Vec<_> = self.organizations().filter(|o| o.is_merchant()
            && (self.organization_members.appointments.contains(&o.id)
                || o.firm.as_deref().is_some_and(|f| self.work.merchant_manager(f).is_some())))
            .map(|o| (o.id.clone(), o.firm.clone().unwrap())).collect();
        for (id, firm) in shops {
            let key = super::market_party::OrgId::new(&id)?;
            let org = self.organization(&id).unwrap();
            if !self.counter_open(&id) || !self.organization_operating(&id) { continue; }
            let operator = self.merchant_operator(org).filter(|p| *p != id.as_str()).map(str::to_owned);
            if let Some(current) = self.work.merchant_manager(&firm).map(str::to_owned) {
                if operator.as_deref() == Some(&current) || self.work.booking(&current).is_some() { continue; }
                // A change of director alone does not cancel a labour contract.
                if self.current_place(&current) == Some(&org.place) {
                    continue;
                }
                self.work.release(&current)?;
                // A shareholder or an heir may hold the office independently
                // of this job. Recheck eligibility after ending the contract.
                self.release_ended_employment_offices(&current);
            }
            // Payroll follows an authorized operator. During a vacancy the
            // shop trades on its own account until the charter fills the seat.
            if let Some(person) = operator.filter(|p| p != &self.player && !self.work.has_contract(p)
                && self.org_registry.office_held_by(&key, p)
                && self.eligible_for_civil_work(p) && self.ledger.default_account(p).is_some()) {
                self.work.appoint_manager(&self.work_opening, &firm, &person)?;
            }
        }
        Ok(())
    }

    pub(super) fn book_merchant_managers(&mut self) -> io::Result<()> {
        self.appoint_merchant_managers()?;
        let wage_arrears = self.wages.unpaid_by_account();
        let managers: Vec<_> = self.organizations().filter(|o| o.is_merchant() && self.counter_open(&o.id))
            .filter_map(|org| {
                let person = self.work.merchant_manager(org.firm.as_deref()?)?;
                let job = self.work.contract(&self.work_opening, person)?;
                let payer = self.ledger.default_account(&job.employer)?;
                // The payroll contract survives a transfer of signing rights.
                // Booking a shift does not grant the employee an operating mandate.
                (self.organization_operating(&org.id) && self.current_place(person) == Some(&org.place)
                    && self.eligible_for_civil_work(person)
                    && !self.character_action_busy(person)
                    && u64::try_from(payer.available - job.hours * job.wage_per_hour)
                        .is_ok_and(|remaining| remaining >= wage_arrears.get(payer.account_id).copied().unwrap_or_default())
                    && self.work.can_book(&self.work_opening, person, Some(&org.place), self.clock))
                    .then(|| (person.to_owned(), org.place.clone()))
            }).collect();
        for (person, place) in managers {
            self.work.book(&self.work_opening, &person, Some(&place), self.clock)?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn registered_site_owner(&self, org:&Organization, person:&str)->bool {
        let subscription=format!("partnership:{}",org.id);
        org.officer.as_ref().is_some_and(|o|o.person==person && o.role==OrganizationRole::Owner)
            && self.ledger.payment_minute(&subscription).is_none() && self.ledger.partnership(&subscription).is_none()
    }

    pub(super) fn organization_role(&self, org: &Organization, person: &str) -> Option<OrganizationRole> {
        self.registered_role_basis(org, person, true)
    }

    // A quote can count a standing membership behind an expiring mandate.
    pub(super) fn registered_role_basis(&self, org: &Organization, person: &str, include_office_and_shift: bool) -> Option<OrganizationRole> {
        self.population.unit_for_person(person)?;
        if let Some(chapter) = self.civic_chapter(&org.id) {
            return chapter.role(person);
        }
        if let Some(union) = self.labor_union(&org.id) {
            return union.is_member(person).then_some(OrganizationRole::Member);
        }
        if let Some(chamber) = self.chamber(&org.id) {
            return chamber.representative_role(self, person);
        }
        if self.registered_civic_leader(&org.id) == Some(person) {
            return Some(OrganizationRole::Coordinator);
        }
        if org.kind == OrganizationKind::Government && self.regime_government(&org.id).is_some() {
            return self.serves_government(&org.id, person).then_some(OrganizationRole::Officeholder);
        }
        if let Some(equity) = self.enterprises.equity.get(&org.id) {
            if include_office_and_shift && equity.manager == person && self.org_registry.reporting_row(&org.id)
                .is_some_and(|row| self.org_registry.office_held_by(row.id(), person)) {
                return Some(OrganizationRole::Manager);
            }
            if self.corporate_estate_controller(&org.id).is_some_and(|parent| {
                // Pass on operating authority, not the parent's fund balance,
                // personal share ownership or a right to liquidate its assets.
                let Ok(key) = super::market_party::OrgId::new(parent.as_str()) else { return false };
                if !self.branch_commanded_by(&org.id, &parent) { return false; }
                self.org_registry.office_held_by(&key, person) && self.org_registry.can_act_for(
                    crate::org_core::Actor::Person(person),
                    &key, crate::org_core::OrgAction::Operate,
                ).is_ok_and(|decision| decision == crate::org_core::PermissionDecision::Allowed)
            }) { return Some(OrganizationRole::Manager); }
            if equity.shares.contains_key(person) { return Some(OrganizationRole::Member); }
        }
        // A commissioned branch is owned by its sponsoring enterprise. Its
        // manager need not move residence or acquire a fictitious local office.
        if !self.enterprises.equity.contains_key(&org.id) && self.enterprises.construction.sponsor(&org.id)
            .is_some_and(|sponsor| self.branch_commanded_by(&org.id, sponsor) && self.org_can_operate(sponsor, person)) {
            return Some(OrganizationRole::Manager);
        }
        if let Some(officer) = org.officer.as_ref().filter(|o| (o.person == person
            || (o.role == OrganizationRole::Owner && self.estate_owner(&o.person) == person))
            && self.organization_members.appointments.contains(&org.id) && !self.enterprises.equity.contains_key(&org.id)) {
            return Some(officer.role);
        }
        if org.kind == OrganizationKind::Government && self.organization_members.appointments.contains(&org.id)
            && opening_office_for(person).is_some_and(|office| office.organization == org.id ||
                (org.id.strip_prefix("organization:gov_") == Some(office.polity)
                    && self.organization_members.appointments.contains(office.organization)))
        {
            return Some(OrganizationRole::Officeholder);
        }
        if !self.enterprises.equity.contains_key(&org.id) && self.has_partnership_as(org, person) {
            return Some(OrganizationRole::Manager);
        }
        if self.work.contract(&self.work_opening, person)
            .is_some_and(|job| org.firm.as_deref() == Some(&job.employer)) {
            if self.work.merchant_manager(org.firm.as_deref()?) == Some(person)
                && self.local_merchant_deputy(org, person)
                && org.principal().and_then(|p| self.current_place(p)) != Some(&org.place) {
                return Some(OrganizationRole::Manager);
            }
            return Some(OrganizationRole::Employee);
        }
        if include_office_and_shift && self.factory_employee(&org.id, person) { return Some(OrganizationRole::Employee); }
        self.organization_members.volunteers.get(&org.id)?.contains(person).then_some(OrganizationRole::Member)
    }

    pub fn organization_members(&self, id: &str) -> Vec<OrganizationMember<'_>> {
        if let Some(gov) = self.regime_government(id) {
            return gov.cabinet().members().filter(|person| self.serves_government(id, person)).map(|person| {
                OrganizationMember { person, role: OrganizationRole::Officeholder, title: self.government_title(id, person) }
            }).collect();
        }
        self.organization(id).into_iter().flat_map(|org| {
            self.named_people().filter_map(move |person| {
                let role = self.effective_organization_role(&org.id, person)?;
                Some(OrganizationMember { person, role, title: org.title(person, role) })
            })
        }).collect()
    }

    pub fn player_organization_role(&self, id: &str) -> Option<OrganizationRole> {
        if self.regime_government(id).is_some() {
            return self.serves_government(id, &self.player).then_some(OrganizationRole::Officeholder);
        }
        self.effective_organization_role(id, &self.player)
    }

    fn branch_commanded_by(&self, id: &str, parent: &str) -> bool {
        use crate::org_core::SuperiorRight;
        self.organization_operating(parent)
            && super::market_party::OrgId::new(id).ok().and_then(|key| self.org_registry.live(&key).ok())
            .is_some_and(|row| row.parent().is_some_and(|p| p.as_str() == parent)
                && row.can_direct(SuperiorRight::Command))
    }

    pub(super) fn effective_organization_role(&self, id: &str, person: &str) -> Option<OrganizationRole> {
        self.population.unit_for_person(person)?;
        let key = super::market_party::OrgId::new(id).ok()?;
        let org = self.organization(id);
        let role = org.and_then(|org| self.organization_role(org, person));
        if let Some(chamber) = self.chamber(id) {
            if let Some(crate::org_core::Principal::Organization(firm)) = self.org_registry.office(&key)
                .and_then(crate::org_core::Office::effective) {
                if chamber.members().any(|m| m == firm.as_str())
                    && self.org_registry.office_held_by(firm, person)
                    && self.org_can_operate(firm.as_str(), person) {
                    return Some(OrganizationRole::Coordinator);
                }
                return role.map(|_| OrganizationRole::Member);
            }
        }
        if !self.org_registry.office_override(&key) { return role; }
        if self.org_registry.office_held_by(&key, person) {
            return Some(match org.map(|o| o.kind) {
                Some(OrganizationKind::Enterprise) => OrganizationRole::Manager,
                Some(kind) if kind.accepts_members() => OrganizationRole::Coordinator,
                _ => OrganizationRole::Officeholder,
            });
        }
        match role {
            Some(OrganizationRole::Manager | OrganizationRole::Coordinator) => Some(OrganizationRole::Member),
            other => other,
        }
    }

    pub fn org_can_operate(&self, id: &str, person: &str) -> bool {
        self.org_can_act(id, person, crate::org_core::OrgAction::Operate)
    }

    pub fn org_can_manage_standing_route(&self, id: &str, person: &str) -> bool {
        self.org_can_act(id, person, crate::org_core::OrgAction::ManageStandingRoute)
    }

    pub fn org_can_borrow_or_transfer_asset(&self, id: &str, person: &str) -> bool {
        self.org_can_act(id, person, crate::org_core::OrgAction::BorrowOrTransferAsset)
    }

    pub(crate) fn org_can_act(&self, id: &str, person: &str, action: crate::org_core::OrgAction) -> bool {
        if self.removed_factory(id) { return false; }
        use crate::org_core::{Actor, OperatingMandate, OrgAction, PermissionDecision, Principal};
        if !self.personal_signature_available(person)
            || self.finance.private_credit.sites().any(|s| s.organization == id
                && s.status != super::finance::private_credit::EnterpriseStatus::Operating)
        { return false; }
        let Some(org) = self.organization(id) else { return false };
        let Ok(key) = super::market_party::OrgId::new(id) else { return false };
        if id.starts_with("organization:historical_") { return false; }
        let registered = self.org_registry.office_registered(&key);
        let actual = self.org_registry.office_held_by(&key, person);
        if registered && self.org_registry.office_control(&key) == 0 { return false; }
        let routine = matches!(action, OrgAction::Operate | OrgAction::ManageStandingRoute);
        if !routine && self.org_registry.office_is_acting(&key) { return false; }
        // A verified shop contract authorizes counter and shipping work only.
        // The employee cannot borrow, dispose of assets or appoint a successor.
        let delegated = !actual && if let Some(Principal::Organization(parent)) =
            self.org_registry.office(&key).and_then(|office| office.effective()) {
            routine && self.branch_commanded_by(id, parent.as_str())
                && self.org_registry.office_held_by(parent, person)
                && self.org_registry.office_control(parent) > 0
        } else if self.org_registry.office_override(&key) {
            false
        } else if !registered {
            self.organization_role(org, person).is_some_and(|role| matches!(role,
                OrganizationRole::Owner | OrganizationRole::Manager) || role == OrganizationRole::Officeholder
                && self.government_cabinet(id).is_some_and(|c| c.leader.as_deref() == Some(person)))
        } else {
            routine && (
                self.independent_merchant(org)
                    && self.ledger.payment_minute(&format!("partnership:{id}")).is_none()
                    && org.firm.as_deref().and_then(|f| self.work.merchant_manager(f)) == Some(person)
                || self.org_registry.live(&key).ok().and_then(|row| row.parent()).is_some_and(|parent|
                    self.branch_commanded_by(id, parent.as_str()) && self.org_registry.office_held_by(parent, person)
                        && self.org_registry.office_control(parent) > 0
                        && self.organization_role(org, person) == Some(OrganizationRole::Manager))
            )
        };
        let actor = if delegated {
            Actor::Mandate(OperatingMandate { person, organization: &key })
        } else if person == self.player {
            Actor::Player(person)
        } else {
            Actor::Person(person)
        };
        self.org_registry.can_act_for(actor, &key, action).is_ok_and(|d| d == PermissionDecision::Allowed)
    }

    pub(super) fn apply_organization_profile(&self, profile: &mut wwo_character_core::PersonView) {
        for org in self.organizations() {
            if org.kind == OrganizationKind::Government && self.regime_government(&org.id).is_some() { continue; }
            let Some(role) = self.effective_organization_role(&org.id, &profile.id) else { continue };
            // Compatibility IDs and the registered government describe one historical office.
            if role == OrganizationRole::Officeholder && opening_office_for(&profile.id).is_some_and(|office| office.organization != org.id) { continue; }
            let mut label = format!("{} · {}", org.name, org.title(&profile.id, role));
            if profile.id == self.player {
                if let Some(standing) = self.org_registry.reporting_row(&org.id)
                    .and_then(|row| self.my_faction_standing(row.id())) {
                    label.push_str(" · ");
                    label.push_str(&standing);
                }
            }
            if matches!(role, OrganizationRole::Employee | OrganizationRole::Manager | OrganizationRole::Owner | OrganizationRole::Officeholder) {
                profile.social.occupation = Some(label.clone());
            }
            if role != OrganizationRole::Member {
                profile.social.positions.get_or_insert_with(Vec::new).push(label.clone());
            }
            profile.social.relationships.get_or_insert_with(Vec::new).push(label);
        }
        if let Some(id) = self.regime_office_for(&profile.id) {
            if let Some(org) = self.political_organization(id) {
                let mut label = format!("{} · {}", org.identity.name, self.government_title(id, &profile.id));
                if profile.id == self.player {
                    if let Some(standing) = self.org_registry.reporting_row(id)
                        .and_then(|row| self.my_faction_standing(row.id())) {
                        label.push_str(" · ");
                        label.push_str(&standing);
                    }
                }
                profile.social.occupation = Some(label.clone());
                profile.social.positions.get_or_insert_with(Vec::new).push(label.clone());
                profile.social.relationships.get_or_insert_with(Vec::new).push(label);
            }
        }
    }

    /// Opening metadata is reconstructed from formal inputs, never copied into the save.
    pub fn civic_organization(&self, id: &str) -> Option<&CivicOrganization> {
        self.organization_directory.civic.get(id)
    }

    pub fn organization_is_local(&self, org: &Organization) -> bool {
        if self.player_current_place() == Some(org.place.as_str()) { return true; }
        let Some(civic) = self.civic_organization(&org.id) else { return false };
        let Some(location) = self.character_location(&self.player) else { return false };
        civic.district_id.is_some() && location.admin_id == civic.district_id
    }

    pub(super) fn accepts_direct_membership(&self, id: &str, covert: bool) -> bool {
        if self.civic_retired(id) || self.labor_union(id).is_some() || self.chamber(id).is_some()
            || self.civic_chapter(id).is_some() { return false; }
        if let Ok(key) = super::market_party::OrgId::new(id) {
            if let Ok(row) = self.org_registry.get(&key) {
                return row.status() == crate::org_core::Status::Active && (covert || row.charter().openness.get() > 0);
            }
        }
        covert || self.organization_directory_access(id) > 0
    }

    pub fn can_join_local_association(&self, id: &str) -> bool {
        let Some(org) = self.organization(id) else { return false };
        self.accepts_direct_membership(id, false)
            && org.kind.accepts_members() && !self.character_is_member(id, &self.player)
            && self.organization_is_local(org)
            && (org.kind.is_civic() || self.active_coordinator(id).is_some()
                || self.organization_members.visited_cities.contains(&org.place))
            && self.civic_organization(id).is_none_or(|c| c.legality != CivicLegality::Underground)
            && self.player_alive() && self.person_age_years(&self.player).is_ok_and(|age| age >= 18)
    }

    pub fn join_local_association(&mut self, id: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.can_join_local_association(id) { return Err(invalid("须由成年居民在组织所在地登记，且尚未加入该组织。")); }
        self.organization_members.volunteers.entry(id.into()).or_default().insert(self.player.clone());
        Ok(())
    }

    pub fn leave_local_association(&mut self, id: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let key = super::market_party::OrgId::new(id)?;
        if self.participation(&key, &self.player).pledged_until > self.clock.current_day() {
            return Err(invalid("支持承诺尚未到期"));
        }
        if !self.player_alive() { return Err(invalid("人物已故。")); }
        if self.civic_chapter(id).is_some() {
            self.leave_civic_chapter(id, &self.player.clone())?;
            self.leave_organization_factions(id, &self.player.clone());
            self.release_organization_officer(id, &self.player.clone());
            return Ok(());
        }
        let covert = self.withdraw_clandestine_membership(id, &self.player.clone())?;
        let public = self.organization_members.volunteers.get_mut(id).is_some_and(|s| s.remove(&self.player));
        if !covert && !public { return Err(invalid("未登记为该会会员。")); }
        if self.organization_members.volunteers.get(id).is_some_and(|s| s.is_empty()) {
            self.organization_members.volunteers.remove(id);
        }
        self.leave_organization_factions(id, &self.player.clone());
        self.release_organization_officer(id, &self.player.clone());
        Ok(())
    }

    /// A local founder can admit the player before the firm's first receipt.
    /// The minimum contribution pays one shift at this employer's written terms.
    pub fn organization_partnership_offer(&self, id: &str) -> Option<i64> {
        let org = self.organization(id)?;
        let terms = org.terms?;
        let row = self.org_registry.reporting_row(id)?;
        let key = row.id();
        // The first subscription carries an operating appointment. Neither a
        // caretaker nor a stale founder can sign over a contested office.
        if !org.is_merchant() || self.proprietor(row).is_some() || self.enterprise_equity(id).is_some()
            || row.status() != crate::org_core::Status::Active
            || row.charter().power != crate::org_core::Power::Capital
            || row.charter().succession != crate::org_core::Succession::Appointment
            || self.appointment_pending(key) || self.org_registry.office_is_acting(key)
            || self.org_registry.office_control(key) == 0
            || row.can_direct(crate::org_core::SuperiorRight::Personnel) {
            return None;
        }
        let investment = terms.hours * terms.wage_per_hour;
        let firm = org.firm.as_deref()?;
        (self.player_current_place() == Some(&org.place) && self.eligible_for_civil_work(&self.player)
            && self.person_age_years(&self.player).is_ok_and(|age| age >= 18) && !self.has_committed_player_day()
            && !self.work.has_contract(&self.player)
            && !self.organizations().any(|other| self.has_partnership(other))
            && (self.organization_members.appointments.contains(id)
                && self.org_registry.office_held_by(key, org.principal()?)
                && self.current_place(org.principal()?) == Some(&org.place)
                && self.eligible_for_civil_work(org.principal()?)
                || self.organization_members.visited_cities.contains(&org.place)
                    && !self.organization_members.appointments.contains(id)
                    && self.org_registry.office_holder(key)
                        .is_some_and(|p| matches!(p, crate::org_core::Principal::Faction(_))))
            && self.ledger.default_account(&self.player)?.available >= investment
            && self.ledger.default_account(firm)?.cash == 0
            && !self.ledger.ever_received(firm)).then_some(investment)
    }

    pub fn accept_organization_partnership(&mut self, id: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let amount = self.organization_partnership_offer(id).ok_or_else(|| invalid("当前不能签署当地商号的出资合伙约定。"))?;
        let from = self.ledger.default_account(&self.player).unwrap().account_id.to_owned();
        let to = self.organization(id).unwrap().account.clone().unwrap();
        self.ledger.transfer(&format!("partnership:{id}"), &from, &to, amount,
                             self.clock.snapshot().total_minutes, "equity_issue", id)?;
        self.record_capital_appointment(id, &self.player.clone());
        if let Some(firm) = self.organization(id).and_then(|org| org.firm.clone()) { self.enterprises.stopped.remove(&firm); }
        Ok(())
    }

    pub fn can_contribute_to_business(&self, shop: &str, amount: i64) -> bool {
        let Some(org) = self.organization(shop) else { return false };
        org.is_merchant() && self.has_partnership(org) && self.player_current_place() == Some(&org.place)
            && self.eligible_for_civil_work(&self.player) && self.next_living_record < crate::formal_ledger::MAX_AMOUNT as u64
            && self.balance().is_some_and(|a| (1..=a.available).contains(&amount))
    }

    pub fn contribute_to_business(&mut self, shop: &str, amount: i64) -> io::Result<()> {
        if !self.can_contribute_to_business(shop, amount) { return Err(invalid("须由在场合伙人使用本人的可用现款追加出资。")); }
        let from = self.balance().unwrap().account_id.to_owned();
        let to = self.organization(shop).unwrap().account.clone().unwrap();
        self.ledger.transfer(&format!("contribution:{}", self.next_living_record), &from, &to, amount,
                             self.clock.snapshot().total_minutes, "equity_issue", shop)?;
        self.next_living_record += 1;
        Ok(())
    }
}

// Historical plants plus market plants seeded from the opening resource districts.
#[cfg(test)]
fn opening_plant_accounts(world: &InitialWorld) -> BTreeSet<String> {
    let registered: BTreeSet<_> = world.ledger.cash_accounts()
        .filter_map(|(id, _, _)| id.starts_with("account:market_opening_").then(|| id.to_owned()))
        .collect();
    let actual: BTreeSet<_> = world.industrial_plants().filter(|(plant, _)| plant.is_market_opening())
        .map(|(plant, _)| plant.account()).collect();
    assert!(!registered.is_empty());
    assert!(actual == registered, "seeded plant sites and their settlement accounts differ");
    assert_eq!(world.industrial_plants().count(), 66 + 6 + registered.len());
    actual
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use crate::formal_ledger::Ledger;
    use crate::formal_save::{field, map, read_native_slot, NativeSlotSummary};
    use crate::formal_work::WorkOpening;

    #[test]
    fn civic_opening_covers_sovereigns_and_preserves_old_kinds() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("country_fra").unwrap();
        let civic: Vec<_> = world.organizations().filter(|o| o.kind.is_civic()).collect();
        assert!((180..=400).contains(&civic.len()));
        let source: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../data/world_map/historical/political_units_1900.json")).unwrap();
        let sovereigns: BTreeSet<_> = source["units"].as_array().unwrap().iter().filter(|p|
            p["status"] == "sovereign" && p["relationship"] == "independent_state"
                && p["valid_from"].as_str().unwrap() <= "1900-01-01"
                && p["valid_to"].as_str().unwrap() >= "1900-01-01")
            .map(|p| p["id"].as_str().unwrap()).collect();
        assert_eq!(sovereigns.len(), 53);
        let covered: BTreeSet<_> = civic.iter().map(|o| world.civic_organization(&o.id).unwrap().polity.as_str()).collect();
        assert!(sovereigns.is_subset(&covered));
        for org in civic {
            assert!(org.firm.is_none() && org.account.is_none() && org.site.is_none());
            assert!(org.officer.is_none() && org.opening_member.is_none() && org.terms.is_none());
            assert!(org.jobs.is_empty() && org.goods.is_empty());
        }
        for (kind, label) in [(OrganizationKind::Enterprise, "企业"), (OrganizationKind::MutualAid, "互助会"), (OrganizationKind::Government, "政府")] {
            assert_eq!(kind.label(), label);
            assert!(!kind.is_civic());
            assert!(world.organizations().any(|o| o.kind == kind));
        }
        for polity in ["country_fra", "british_isles_1900", "german_empire", "russian_empire", "qing_empire", "empire_of_japan"] {
            let local: Vec<_> = world.organization_directory.civic.values().filter(|r| r.polity == polity).collect();
            for track in [CivicCareerTrack::PartyLeader, CivicCareerTrack::Industrialist, CivicCareerTrack::Revolutionary] {
                assert!(local.iter().any(|r| r.career_track.contains(&track)), "{polity}: {track:?}");
            }
            assert!(local.iter().any(|r| matches!(r.organization_kind, OrganizationKind::PoliticalParty | OrganizationKind::ParliamentaryFaction)));
            assert!(local.iter().any(|r| matches!(r.organization_kind, OrganizationKind::LaborUnion | OrganizationKind::Conglomerate | OrganizationKind::Syndicate)));
            assert!(local.iter().any(|r| matches!(r.organization_kind, OrganizationKind::SecretSociety | OrganizationKind::Underground)));
        }
    }

    #[test]
    fn civic_membership_roundtrips_without_granting_capital_or_government() {
        use crate::formal_bootstrap::{character_actions::CharacterAction, market_party::OrgId};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let old = world.snapshot();
        // Pre-civic saves need no new field or version. Static identities load once.
        let restored = bootstrap.restore_native(serde_json::from_value(old.clone()).unwrap()).unwrap();
        assert_eq!(restored.snapshot(), old);
        let totals = world.population.totals().clone();
        let named = world.named_people().count();
        let ledger = world.ledger.snapshot();
        for id in ["organization:civic_fr_pof", "organization:civic_fr_cgt", "organization:civic_fr_rothschild"] {
            assert!(world.can_join_local_association(id), "{id}");
            world.join_local_association(id).unwrap();
            assert_eq!(world.player_organization_role(id), Some(OrganizationRole::Member));
            assert!(world.join_local_association(id).is_err());
            assert!(!world.org_can_operate(id, &world.player));
            assert!(world.regime_government(id).is_none());
        }
        // The Paris network is semi-legal but its underground charter has zero openness.
        let network = "organization:civic_fr_anarchist_temps";
        let key = OrgId::new(network).unwrap();
        let actor = world.player.clone();
        let join = |covert| CharacterAction::Join { organization: network.into(), covert };
        assert!(!world.can_join_local_association(network));
        assert!(world.join_local_association(network).is_err());
        assert!(world.quote_character_action(&actor, &join(false)).is_err());
        assert!(world.quote_character_action(&actor, &join(true)).is_ok());
        assert!(!world.can_join_local_association("organization:civic_jp_mitsui"));
        assert!(!world.can_join_local_association("organization:gov_country_fra"));
        assert_eq!(world.population.totals(), &totals);
        assert_eq!(world.named_people().count(), named);
        assert_eq!(world.ledger.snapshot(), ledger);
        world.validate_organization_members().unwrap();
        let saved = world.snapshot();
        let mut restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert_eq!(restored.snapshot(), saved);
        restored.leave_local_association("organization:civic_fr_cgt").unwrap();
        assert!(restored.can_join_local_association("organization:civic_fr_cgt"));
        restored.join_local_association("organization:civic_fr_cgt").unwrap();
        assert!(!restored.can_join_local_association("organization:civic_fr_cgt"));
        assert_eq!(restored.ledger.snapshot(), ledger);
        let conservative = "organization:civic_cn_court_conservative";
        assert!(restored.organization_members(conservative).iter().any(|m| m.person == "person:historical_cixi" && m.role == OrganizationRole::Coordinator));
        assert!(restored.organization_members("organization:gov_qing_empire").iter().any(|m| m.person == "person:historical_cixi" && m.role == OrganizationRole::Officeholder));

        // Timed entry spends money and advances the world. Keep it separate
        // from the public registrations' unchanged opening balances above.
        for _ in 0..8 {
            let action = restored.start_character_action(&actor, join(true)).unwrap();
            let end = restored.character_action(action).unwrap().end_minute;
            let duration = end - restored.clock.snapshot().total_minutes;
            restored.advance_migrated_domains(duration, &BTreeMap::new()).unwrap();
            if restored.is_clandestine_member(network, &actor) { break; }
        }
        let saved = restored.snapshot();
        let mut member = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert_eq!(member.snapshot(), saved);
        assert!(member.is_clandestine_member(network, &actor));
        assert!(member.council_member(&key, &actor));
        assert!(!member.organization_has_member(network, &actor));
        assert!(!member.org_can_operate(network, &actor));
        assert!(!member.has_capital_mandate(&key));
        assert!(member.regime_government(network).is_none());
        assert!(member.join_local_association(network).is_err());
        assert!(member.quote_character_action(&actor, &join(true)).is_err());
        let resources = member.character_resources(&actor).unwrap();
        member.leave_local_association(network).unwrap();
        assert!(member.leave_local_association(network).is_err());
        let mut exited = bootstrap.restore_native(serde_json::from_value(member.snapshot()).unwrap()).unwrap();
        assert_eq!(exited.character_resources(&actor).unwrap(), resources);
        assert!(!exited.council_member(&key, &actor));
        assert!(!exited.organization_has_member(network, &actor));
        assert!(exited.join_local_association(network).is_err());
        assert!(exited.quote_character_action(&actor, &join(false)).is_err());
        assert!(exited.quote_character_action(&actor, &join(true)).is_ok());
    }

    #[test]
    fn historical_opening_government_members_and_industry_settle() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let registry: BTreeMap<String, crate::administrative::AdminId> = serde_json::from_slice(
            include_bytes!("../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let mut countries = BTreeMap::<&str, usize>::new();
        for office in historical_offices().unwrap() {
            *countries.entry(office.polity).or_default() += 1;
            let government = format!("organization:gov_{}", office.polity);
            assert!(world.organization_members(&government).iter().any(|m| m.person == office.person && m.title == office.title), "{government}");
            let place = world.character_location(office.person).unwrap();
            assert_eq!((place.place, place.polity_id, place.admin_id), (office.seat, Some(office.polity), Some(registry[office.district])));
            assert_eq!(world.person_profile(office.person).unwrap().name, office.name);
            assert!(world.population.sex_for_person(office.person).is_none_or(|sex| sex == office.sex));
            assert_eq!(world.population.unit_for_person(office.person), world.residence_unit_at(office.seat));
        }
        assert_eq!(countries.len(), 54);
        assert_eq!(countries.values().sum::<usize>(), 159);
        assert!(countries.values().all(|n| *n >= 1));
        assert_eq!(world.industrial_plants().filter(|(plant, _)| !plant.is_market_opening()).count(), 66 + 6);
        let subscribed = opening_plant_accounts(&world);
        for (plant, batches) in world.industrial_plants() {
            assert_eq!(batches, 0);
            let org = world.organization(&plant.organization()).unwrap();
            assert_eq!(org.place, plant.district);
            assert_eq!(org.site.as_deref(), Some(plant.site().as_str()));
            assert_eq!(org.goods, plant.outputs.keys().cloned().collect::<Vec<_>>());
            assert_eq!(world.ledger.default_account(&plant.firm()).unwrap().account_id, plant.account());
            assert_eq!(registry[&plant.district], plant.district_id);
            if !world.administrative_opening.market_regions.is_empty() {
                assert_eq!(world.administrative_opening.region_id(plant.district_id), Some(plant.district.as_str()));
            }
        }
        let mut stopped = bootstrap.create("country_fra").unwrap();
        // A plant idled by its last shift can restart against a paid order.
        // A standing stop belongs to the operator and covers all its sites.
        let operators = stopped.industrial_plants().map(|(plant, _)|
            stopped.private_credit().sites.get(&plant.organization())
                .map_or_else(|| plant.organization(), |site| site.operator.clone()))
            .collect::<std::collections::BTreeSet<_>>();
        for operator in operators {
            stopped.apply_allocation(&operator, crate::formal_bootstrap::allocation::AllocationChange::Stop("production".into()))
                .unwrap_or_else(|e| panic!("{operator}: {e}"));
        }
        stopped.advance_migrated_domains(crate::formal_clock::MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        world.advance_migrated_domains(crate::formal_clock::MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let mut outputs = BTreeMap::new();
        let mut spot_inputs = BTreeMap::new();
        let mut historical_purchases = BTreeMap::new();
        for (plant, batches) in world.industrial_plants() {
            assert!((0..=plant.daily_capacity).contains(&batches));
            assert_eq!(stopped.industrial_plants().find(|(p,_)| p.firm() == plant.firm()).unwrap().1, 0, "{}", plant.firm());
            if batches > 0 { assert!(world.ledger.default_account(&plant.firm()).unwrap().cash > 0); }
            for (good, per_batch) in &plant.outputs {
                *outputs.entry((&plant.polity, good)).or_insert(0) += per_batch * batches;
            }
            for (good, per_batch) in &plant.inputs {
                let required = batches * per_batch;
                let opening = plant.remaining_material_milli(good);
                let used = opening - world.enterprises.opening_balance(plant, good);
                assert_eq!(used, required.min(opening), "{} {good}", plant.firm());
                let purchased = required - used;
                // Historical freight firms prepay coal and equipment but buy
                // jute and steel locally. Count only settled factory inputs.
                if plant.is_market_opening() {
                    *spot_inputs.entry(good).or_insert(0) += purchased;
                } else if purchased > 0 {
                    let center = world.credit_center(plant).unwrap();
                    *historical_purchases.entry((center, good)).or_insert(0) += purchased;
                }
            }
        }
        assert!(!historical_purchases.is_empty());
        for ((center, good), milli) in historical_purchases {
            let delivered = world.macro_economy.local[&center].settled_factory_material_milli(good);
            assert!(delivered >= milli, "{center} {good}: {delivered} < {milli}");
        }
        assert!(spot_inputs.values().any(|&milli| milli > 0));
        for (good, milli) in spot_inputs {
            assert!(world.macro_economy.settled_good_milli(good).0 >= milli, "{good}");
        }
        for ((polity, good), milli) in outputs {
            let produced = world.macro_economy.markets()[polity].commodities[good].produced;
            // Background producers compete for the same shifts and extraction ceilings.
            assert!(produced * 1000. + 0.01 >= milli as f64, "{polity} {good}");
        }
        let snapshot = world.snapshot();
        let restored = bootstrap.restore_native(serde_json::from_value(snapshot.clone()).unwrap()).unwrap();
        assert_eq!(restored.industrial_plants().filter(|(plant, _)| !plant.is_market_opening()).count(), 66 + 6);
        assert!(opening_plant_accounts(&restored) == subscribed);
        assert!(snapshot == restored.snapshot());
    }

    #[test]
    fn historical_opening_offices_live_in_the_native_roster() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let opening = wwo_character_core::Prologue {
            age: 20,
            family: wwo_character_core::Family::Ordinary,
            education: wwo_character_core::Education::HomeWork,
            youth: wwo_character_core::Youth::Labor,
            temperament: wwo_character_core::Temperament::Practice,
        };
        for (office, origin, destination) in [
            (&OPENING_OFFICES[0], "place:london", "place:liverpool"),
            (&OPENING_OFFICES[1], "place:yokohama", "place:osaka"),
            (&OPENING_OFFICES[2], "place:new_york", "place:boston"),
        ] {
            let mut world = bootstrap.create_at_with_prologue(office.polity, origin, opening, None).unwrap();
            let plan = world.quote_player_travel(destination, crate::transport::ModeSet::ALL)
                .unwrap_or_else(|error| panic!("{origin} -> {destination}: {error}"));
            let arrival = plan.arrival_minute();
            let destination = plan.route().to.clone();
            world.depart_player(plan).unwrap();
            assert!(world.character_location(&world.player).is_none());
            let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
            world.advance_migrated_domains(arrival, &BTreeMap::new()).unwrap();
            let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
            let org = restored.organization(office.organization).unwrap();
            let members = restored.organization_members(&org.id);
            assert_eq!(members.iter().filter(|member| member.person == office.person).count(), 1);
            let member = members.iter().find(|member| member.person == office.person).unwrap();
            assert_eq!(member.person, office.person);
            assert_eq!(member.role, OrganizationRole::Officeholder);
            assert_eq!(member.title, office.title);
            let profile = restored.person_profile(office.person).unwrap();
            assert_eq!(profile.name, office.name);
            assert!(profile.social.occupation.unwrap().contains(office.title));
            assert_eq!(profile.social.positions.unwrap(), [format!("{} · {}", restored.sources.polities()[office.polity].name_zh, office.title)]);
            let location = restored.character_location(office.person).unwrap();
            assert_eq!((location.place, location.polity_id), (office.seat, Some(office.polity)));
            assert_eq!(restored.player_current_place(), Some(destination.as_str()));
            assert_eq!(restored.player_home(), origin);
            assert!(!restored.org_can_operate(&org.id, &restored.player));
            let legacy = restored.legacy_organization_members().unwrap();
            assert!(legacy.appointments.contains(office.organization));
            assert!(legacy.appointments.iter().all(|id|
                restored.organization(id).is_some_and(|org| org.kind == OrganizationKind::Government)));
            assert!(legacy.volunteers.is_empty());
        }
    }

    #[test]
    fn merchant_registration_precedes_arrival_without_creating_staff_and_survives_a_slot() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let route = "rail_paris_rouen";
        let place = "place:rouen";
        let shop = "organization:opening_rouen_merchant";
        let firm = "firm:opening_rouen_merchant";
        let job = "job:opening_rouen_merchant";
        let pool = world.residence_unit_at(place).unwrap().to_owned();
        let background = world.population.background(&pool).unwrap();
        let national = world.population.totals()["country_fra"];
        let named = world.named_people().count();
        let duration = i64::from(world.transport().segment(route).unwrap().profile.travel_minutes);
        world.travel_player(route, place).unwrap();
        assert!(world.organization(shop).is_some());
        assert!(world.work_opening.job(job).is_some());
        assert_eq!(world.ledger.default_account(firm).unwrap().cash, 0);
        let underway = world.snapshot();
        let mut world = bootstrap.restore_native(serde_json::from_value(underway).unwrap()).unwrap();
        world.advance_migrated_domains(duration, &BTreeMap::new()).unwrap();
        assert_eq!(world.player_current_place(), Some(place));
        assert_eq!(world.organization(shop).unwrap().unit, "country_fra");
        assert_eq!(world.work_opening.job(job).unwrap().place, place);
        assert!(world.organization_members("organization:opening_rouen_association").is_empty());
        assert_eq!(world.ledger.default_account(firm).unwrap().cash, 0);
        assert_eq!(world.population.totals()["country_fra"], national);
        assert_eq!(world.population.background(&pool), Some(background));
        assert_eq!(world.named_people().count(), named);
        assert!(world.organization("organization:opening_lyon_merchant").is_some());
        let capital = world.organization_partnership_offer(shop).expect("group may admit the first capital subscriber");
        let before = world.balance().unwrap().cash;
        world.accept_organization_partnership(shop).unwrap();
        assert_eq!(world.balance().unwrap().cash, before-capital);
        assert!(world.accept_organization_partnership(shop).is_err());
        let key = super::super::market_party::OrgId::new(shop).unwrap();
        assert_eq!(world.constituency(&key,crate::org_core::Power::Capital),
            vec![(crate::org_core::Principal::Person(world.player.clone()),10_000)]);
        let saved = world.snapshot();
        let mut restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert!(restored.snapshot() == saved);
        assert_eq!(restored.ledger.default_account(firm).unwrap().cash, capital);
        restored.travel_player(route, "place:paris").unwrap();
        restored.advance_migrated_domains(duration, &BTreeMap::new()).unwrap();
        restored.travel_player(route, place).unwrap();
        restored.advance_migrated_domains(duration, &BTreeMap::new()).unwrap();
        assert_eq!(restored.named_people().count(), named);
        assert_eq!(restored.population.background(&pool), Some(background));

        let mut other = bootstrap.create("german_empire").unwrap();
        let traveler = "person:formal_generated_country_fra_0001";
        other.travel_person(traveler, route, place).unwrap();
        other.advance_migrated_domains(duration, &BTreeMap::new()).unwrap();
        assert_eq!(other.current_place(traveler), Some(place));
        assert!(other.organization(shop).is_some());
        assert_eq!(other.player_current_place(), Some("place:berlin"));
    }

    #[test]
    fn old_native_slot_registers_residents_and_zero_accounts_once() {
        for historical in [false, true] {
            check_old_native_slot(historical);
        }
    }

    fn check_old_native_slot(historical: bool) {
        let bootstrap = WorldBootstrap::load().unwrap();
        // These pre-organization slots used either aggregate counts or the v1 census partitions.
        // Build the preceding roster before opening markets. As on restore, a ledger
        // without subscriptions must not seed new factories or funded households.
        let mut ledger = Ledger::initialize_people(bootstrap.residents.iter().map(|(person, cash)| (person.as_str(), *cash))).unwrap();
        WorkOpening::load(|unit, place| (unit == "country_fra").then(|| place.to_owned())).unwrap().open_accounts(&mut ledger).unwrap();
        ledger.ensure_transport_account().unwrap();
        let mut old = bootstrap.opening_with_controller("german_empire", None, None, None,
            historical.then_some(1), false, Some(&ledger), crate::formal_bootstrap::MarketLayout::Wave1).unwrap();
        old.ledger = ledger;
        if historical {
            let seine = old.residence_unit_at("place:paris").unwrap().to_owned();
            let anonymous = old.population.unclassified(&seine).unwrap();
            old.transfer_unmanaged_population(&seine, "country_fra", anonymous, 0).unwrap();
        }
        // Date the original purchase within day zero. Current settlement needs
        // the currency book that the native loader opens for this older slot.
        old.clock.advance_minutes(60).unwrap();
        let price = old.quote_stock("bread", 1).unwrap().unit_centimes;
        old.buy_local_stock("market:legacy_aggregate:german_empire", "bread", 1, price, "old-purchase").unwrap();
        assert!(old.ledger.default_account("firm:opening_berlin_merchant").is_none());
        let mut old_snapshot = old.snapshot();
        // This fixture predates shared literacy as well as organizations.
        // Use its actual character schema, rather than attaching an old
        // unrestricted header to a current v2 character payload.
        let mut character: serde_json::Value = serde_json::from_str(old_snapshot["character"].as_str().unwrap()).unwrap();
        character["schema"] = "formal_character_state_v1".into();
        for person in character["people"].as_object_mut().unwrap().values_mut() {
            assert!(person.get("player").is_none());
            person.as_object_mut().unwrap().remove("literacy");
        }
        old_snapshot["character"] = serde_json::to_string(&character).unwrap().into();
        for name in ["organization_members", "activity", "counters", "regime", "character_actions"] {
            old_snapshot.as_object_mut().unwrap().remove(name);
        }
        old_snapshot["work"].as_object_mut().unwrap().remove("referrals");
        old_snapshot["enterprises"].as_object_mut().unwrap().retain(|field, _| matches!(field.as_str(), "settled_day" | "sites"));
        let summary = NativeSlotSummary { opening: "german_empire".into(), clock: old.clock.snapshot(),
            written_access: None, economic_opening: crate::formal_bootstrap::EconomicOpening::BatchX };
        let mut slot = serde_json::to_vec(&("wwo_rust_formal_world_v1", summary)).unwrap();
        slot.push(b'\n');
        serde_json::to_writer(&mut slot, &old_snapshot).unwrap();
        let path = std::env::temp_dir().join(format!("wwo-old-organization-slot-{}.json", std::process::id()));
        std::fs::write(&path, slot).unwrap();
        let migrated = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(path).unwrap();
        let world = migrated.unwrap_or_else(|error| panic!("old slot historical={historical}: {error}"));
        assert_eq!(world.population.totals(), old.population.totals());
        assert_eq!(world.clock(), old.clock());
        assert_eq!(world.holding_milli("bread"), old.holding_milli("bread"));
        assert_eq!(world.balance().unwrap().cash, old.balance().unwrap().cash);
        assert!(!world.can_read_opening_language());
        assert!(!world.can_read_language(wwo_character_core::Language::German));
        assert_eq!(world.ledger.default_account("firm:opening_berlin_merchant").unwrap().cash, 0);
        let ledger = world.ledger.snapshot();
        for key in ["scenario_budget", "transactions"] {
            assert_eq!(field(map(&ledger).unwrap(), key).unwrap(), field(map(&old_snapshot["ledger"]).unwrap(), key).unwrap());
        }
        assert!(world.named_people().eq(old.named_people()), "historical={historical} deputy={:?} added={:?} missing={:?}",
            world.will_deputy(),
            world.named_people().filter(|id| old.population.unit_for_person(id).is_none()).collect::<Vec<_>>(),
            old.named_people().filter(|id| world.population.unit_for_person(id).is_none()).collect::<Vec<_>>());
        assert!(world.will_deputy().is_some_and(|id| old.population.unit_for_person(id).is_some()));
        assert!(world.runtime_people.keys().eq(old.runtime_people.keys()));
        let personal = |ledger: &Ledger| ledger.cash_accounts()
            .filter(|(_, role, _)| *role == "personal_cash")
            .map(|(id, _, cash)| (id.to_owned(), cash)).collect::<BTreeMap<_, _>>();
        assert_eq!(personal(&world.ledger), personal(&old.ledger));
        assert!(world.organization_members("organization:opening_berlin_association").is_empty());
        for id in ["organization:opening_berlin_association", "organization:opening_berlin_merchant"] {
            let org = world.organization(id).unwrap();
            for resident in org.officer.iter().chain(org.opening_member.as_ref()) {
                assert!(world.person(&resident.person).is_none());
                assert!(world.ledger.default_account(&resident.person).is_none());
            }
        }
        let pool = if historical { "administrative_region:germany_preussen" } else { "german_empire" };
        assert_eq!(world.population.unclassified(pool), old.population.unclassified(pool));
        if historical {
            let paris = world.organization("organization:opening_paris_association").unwrap();
            assert!(world.person(&paris.officer.as_ref().unwrap().person).is_none());
            assert_eq!(world.population.unclassified("country_fra"), old.population.unclassified("country_fra"));
        }
        let saved = world.snapshot();
        let character: serde_json::Value = serde_json::from_str(saved["character"].as_str().unwrap()).unwrap();
        assert_eq!(character["schema"], "formal_character_state_v2");
        let resumed = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert!(resumed.snapshot() == saved, "second restore changed the migrated slot");
    }

    #[test]
    fn organization_capital_requires_owner_consent_and_real_cash() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        let shop = "organization:opening_berlin_merchant";
        let firm = "firm:opening_berlin_merchant";
        let cash = world.balance().unwrap().cash;
        let capital = world.organization_partnership_offer(shop).unwrap();
        assert!(world.contribute_to_business(shop, 1).is_err());
        assert!(world.accept_organization_partnership("organization:opening_london_merchant").is_err());
        world.accept_organization_partnership(shop).unwrap();
        assert!(world.accept_organization_partnership(shop).is_err());
        assert!(world.contribute_to_business(shop, cash).is_err());
        world.contribute_to_business(shop, 1).unwrap();
        assert_eq!(world.balance().unwrap().cash, cash - capital - 1);
        assert_eq!(world.ledger.default_account(firm).unwrap().cash, capital + 1);
        let saved = world.snapshot();
        let resumed = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert!(resumed.snapshot() == saved);
        assert!(resumed.org_can_operate(shop, &resumed.player));
    }
}

impl Organization {
    pub(super) fn runtime_factory(plant: &crate::formal_enterprise::IndustrialPlant, place: &str, sponsor: &Self) -> Self {
        Self { id: plant.organization(), name: plant.name.clone(), place: place.into(), unit: plant.polity.clone(),
            kind: OrganizationKind::Enterprise, basis: "企业付费建设并已竣工的生产车间", firm: Some(plant.firm()),
            site: Some(plant.site()), account: Some(plant.account()), goods: plant.outputs.keys().cloned().collect(),
            jobs: Vec::new(), officer: sponsor.officer.as_ref().map(|o| Officer {
                person: o.person.clone(), name: o.name.clone(), role: OrganizationRole::Manager,
            }), opening_member: None, historical_office: None, terms: None }
    }

    pub(super) fn runtime_workshop(workshop: &crate::formal_enterprise::Workshop) -> Self {
        let plant = &workshop.plant;
        Self { id: plant.organization(), name: plant.name.clone(), place: workshop.place.clone(), unit: plant.polity.clone(),
            kind: OrganizationKind::Enterprise, basis: "人物出资设立的生产工坊", firm: Some(plant.firm()), site: Some(plant.site()),
            account: Some(plant.account()), goods: plant.outputs.keys().cloned().collect(), jobs: Vec::new(),
            officer: None, opening_member: None, historical_office: None, terms: None }
    }
}
impl InitialWorld {
    pub(super) fn organization_has_member(&self, id: &str, actor: &str) -> bool {
        self.organization(id).is_some_and(|org| self.organization_role(org, actor).is_some())
    }
    pub(super) fn volunteer_count(&self, id: &str) -> u64 {
        self.organization_members.volunteers.get(id).map_or(0, |s| s.len() as u64)
    }
    pub fn can_leave_association(&self, id: &str) -> bool {
        self.organization_members.volunteers.get(id).is_some_and(|s| s.contains(&self.player))
            || self.is_clandestine_member(id, &self.player)
            || self.civic_chapter(id).is_some_and(|c| c.members.contains(&self.player))
    }
    pub(super) fn admit_character_member(&mut self, id: &str, actor: &str) {
        self.organization_members.volunteers.entry(id.into()).or_default().insert(actor.into());
    }
}
