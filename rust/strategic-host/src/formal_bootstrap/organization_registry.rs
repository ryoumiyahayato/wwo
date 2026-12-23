use super::{invalid, market_party::{MarketFirm, OrgId}, organization_registration::{Organization, OrganizationKind}, InitialWorld};
use crate::org_core::{Charter, Distribution, EthosBridgeInput, Holdings, Kind, Org, Percent, Power, Succession, OPENING_BANKS, government_charter, opening_factions, opening_organization_charter};
use crate::formal_character::{OrgTagProfile, decisions::DecisionProfile};
use std::{collections::BTreeMap, io};

impl InitialWorld {
    /// Authoritative governance rows. The opening directory and specialized
    /// economic, population and military records retain their own domain data.
    pub fn organization_registry(&self) -> &crate::org_core::Organizations { &self.org_registry }

    pub(super) fn seed_opening_org_registry(&mut self) -> io::Result<()> {
        let governments: Vec<_> = self.government_roster().filter_map(|government| {
            let polity = government.opening_polity_id.as_deref()?.strip_prefix("state:")?;
            Some((government.identity.id.clone(), super::regime::GovernanceClauses::opening(polity)))
        }).collect();
        for (id, clauses) in governments {
            let charter = government_charter(clauses, Percent::new(100)?);
            let row = Org::new(Holdings::Organization(OrgId::new(id)?), Kind::CentralGovernment, charter, opening_factions())?;
            self.org_registry.register_if_missing(row)?;
        }
        for (id, charter) in OPENING_BANKS {
            // Governance identities only. The existing sovereign issuance and
            // commercial-account opening rules remain the sole creators of balances.
            let row = Org::new(Holdings::Organization(OrgId::new(id)?), Kind::Bank, charter, opening_factions())?;
            self.org_registry.register_if_missing(row)?;
        }
        let directory = std::sync::Arc::clone(&self.organization_directory);
        for org in directory.rows.values() { self.register_civil_org(org)?; }
        if let Some(org) = self.avatar_office.as_ref() {
            let row = self.civil_org_row(org)?;
            self.org_registry.register_if_missing(row)?;
        }
        Ok(())
    }

    pub(super) fn restore_civil_org_registry(&mut self) -> io::Result<()> {
        self.org_registry.validate_reform_clock(self.clock.current_day())?;
        self.seed_opening_org_registry()?;
        let rows: Vec<_> = self.runtime_organizations.values()
            .map(|org| self.civil_org_row(org)).collect::<io::Result<_>>()?;
        for row in rows { self.org_registry.register_if_missing(row)?; }
        Ok(())
    }

    pub(super) fn register_civil_org(&mut self, org: &Organization) -> io::Result<()> {
        let row = self.civil_org_row(org)?;
        if org.id == "organization:chilean_state_railways" && self.org_registry.get(row.id()).is_err() {
            let parent = OrgId::new("organization:gov_chile_1900")?;
            return self.org_registry.insert(row, Some((&parent, Percent::new(100)?)));
        }
        self.org_registry.register_if_missing(row)
    }

    fn civil_org_row(&self, org: &Organization) -> io::Result<Org> {
        use OrganizationKind as Existing;
        let kind = match org.kind {
            Existing::Enterprise | Existing::Conglomerate => Kind::Enterprise,
            Existing::Government if self.political_organization(&org.id).is_some() => Kind::CentralGovernment,
            Existing::Government => Kind::Department,
            Existing::PoliticalParty | Existing::ParliamentaryFaction | Existing::SecretSociety
                | Existing::Underground => Kind::Party,
            Existing::MutualAid | Existing::LaborUnion | Existing::Syndicate => Kind::Guild,
        };
        let (power, succession, distribution) = match kind {
            Kind::Enterprise => (Power::Capital, Succession::Appointment, Distribution::Dividends),
            Kind::Guild | Kind::Party => (Power::Members, Succession::Election, Distribution::ProfitSharing),
            _ => (Power::Command, Succession::Appointment, Distribution::Budget { law: None }),
        };
        let openness = if matches!(org.kind, Existing::SecretSociety | Existing::Underground) { 0 } else { 100 };
        let id = OrgId::new(&org.id)?;
        let holdings = if !kind.is_government() { org.firm.as_ref().zip(org.account.as_ref()).map(|(firm, account)|
            Holdings::Firm(MarketFirm { org: id.clone(), firm: firm.clone(), account: account.clone() })) } else { None };
        let fallback = Charter { power, succession, distribution, openness: Percent::new(openness)? };
        let charter = opening_organization_charter(&org.id, kind).unwrap_or(fallback);
        Org::new(holdings.unwrap_or(Holdings::Organization(id)), kind, charter, opening_factions())
            .map_err(|_| invalid("invalid formal organization charter"))
    }

    /// Read the traits of a living, already-authorized decision-maker. No query
    /// draws an NPC, changes a cabinet or exposes hidden tags to a caller.
    fn character_decision_profile(&self, organization: &str, person: &str) -> Option<DecisionProfile> {
        let actor_pool = self.population.unit_for_person(person)?;
        let constituency = self.organization(organization)
            .and_then(|org| self.residence_unit_at(&org.place))
            .unwrap_or(actor_pool);
        let climate = self.population.ethos().profile(constituency)
            .map_or_else(Default::default, |p| p.civic_climate());
        let (tags, has_personal_traits) = if person == self.player && !self.character_engine.player_tags.is_empty() {
            (self.character_engine.player_tags.clone(), true)
        } else if let Some(leader) = self.character_engine.pool.active.get(organization)
            .filter(|leader| leader.alive && leader.bound_person_id.as_deref() == Some(person)) {
            (leader.all_tags(), true)
        } else {
            // Without a known personal tag, use the role's existing catalog
            // affiliations rather than creating or assigning a new persona.
            let (polity, kind, ideology) = self.org_leader_meta(organization)
                .map(|(polity, kind, ideology, _)| (polity, kind, ideology))
                .or_else(|| {
                    let polity = self.political_organization(organization)?.opening_polity_id.clone()?;
                    Some((polity, "government", 0))
                })?;
            (OrgTagProfile::for_org(&polity, kind, ideology).merged(), false)
        };
        Some(DecisionProfile::from_tags(&tags, climate, has_personal_traits))
    }

    pub(in crate::formal_bootstrap) fn government_decision_profile(&self, government: &str) -> Option<DecisionProfile> {
        let officer = self.negotiating_officer(government)?;
        self.character_decision_profile(government, officer.person)
    }

    /// The constituency's read-only social profile, never a production bonus.
    pub fn org_behavior_modifiers(&self, id: &OrgId) -> Option<EthosBridgeInput> {
        self.org_registry.live(id).ok()?;
        let place = self.organization(id.as_str()).map(|org| org.place.as_str())
            .or_else(|| self.armies.units.values().find(|army| &army.organization == id)
                .map(|army| army.recruiting_place.as_str()));
        let profile = place.and_then(|site| self.residence_unit_at(site))
            .and_then(|pool| self.population.ethos().profile(pool));
        Some(profile.map_or_else(EthosBridgeInput::default, |profile|
            EthosBridgeInput::from_profile(profile, Percent::default())))
    }
}

impl InitialWorld {
    /// Start a persistent organizational motion on behalf of the actor's own
    /// registered faction. A political vote or an asset purchase is still a
    /// separate formal transaction under its respective domain.
    pub fn propose_charter_reform(
        &mut self, organization: &str, person: &str, slot: usize, goal: crate::org_core::ReformGoal,
    ) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let id = OrgId::new(organization)?;
        self.org_registry.check_reform_proposal(&id, slot, goal, self.clock.current_day())?;
        if !self.authorize_charter_faction(&id, person, slot)? {
            return Err(invalid("charter motion requires a living faction representative"));
        }
        self.org_registry.propose_reform(&id, slot, goal, self.clock.current_day())
    }

    pub fn pledge_charter_reform(&mut self, organization: &str, person: &str, slot: usize, supports: bool) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let id = OrgId::new(organization)?;
        self.org_registry.check_reform_pledge(&id, slot, supports)?;
        if !self.authorize_charter_faction(&id, person, slot)? {
            return Err(invalid("charter endorsement requires a living faction representative"));
        }
        self.org_registry.pledge_reform(&id, slot, supports)
    }

    fn authorize_charter_faction(&mut self, id: &OrgId, person: &str, slot: usize) -> io::Result<bool> {
        use crate::org_core::Actor;
        use super::organization_registration::OrganizationRole;
        if self.population.unit_for_person(person).is_none() || self.political_successor(id.as_str()).is_some() {
            return Ok(false);
        }
        let actor = if self.player == person { Actor::Player(person) } else { Actor::Person(person) };
        if self.org_registry.represented_reform_faction(id, actor, slot)? { return Ok(true); }
        let row = self.org_registry.live(id)?;
        if slot >= row.factions().len() || row.leader(slot).is_some() { return Ok(false); }
        let ruling = row.ruling_faction() == slot;
        let qualified = if row.kind().is_government() {
            self.serves_government(id.as_str(), person)
                && (!ruling || self.government_cabinet(id.as_str())
                    .and_then(|cabinet| cabinet.leader.as_deref()) == Some(person))
        } else {
            self.organization_members(id.as_str()).into_iter().any(|member| member.person == person
                && (!ruling || matches!(member.role, OrganizationRole::Owner | OrganizationRole::Manager
                    | OrganizationRole::Coordinator | OrganizationRole::Officeholder)))
        };
        if !qualified { return Ok(false); }
        self.org_registry.seat_reform_member(id, person, slot)
    }

    pub(in crate::formal_bootstrap) fn sync_ratified_organization_charter(
        &mut self, id: &str, clauses: super::regime::GovernanceClauses,
    ) -> io::Result<()> {
        let id = OrgId::new(id)?;
        // A territorially founded government need not yet have an army or a
        // directory row. The recorded political identity still owns its charter.
        self.org_registry.register_if_missing(Org::new(Holdings::Organization(id.clone()),
            Kind::CentralGovernment, government_charter(clauses, Percent::new(100)?), opening_factions())?)?;
        self.org_registry.ratified_charter(&id, clauses, self.clock.current_day())
    }

    pub(super) fn advance_charter_reforms(&mut self) -> io::Result<Vec<crate::org_core::CharterReformReceipt>> {
        let pressures = self.org_registry.reform_sponsors().filter_map(|(org, representative, goal)| {
            let person = match representative {
                crate::org_core::Leader::Player => self.player.as_str(),
                crate::org_core::Leader::Historical { person, .. } => person,
                crate::org_core::Leader::Temporary { .. } => return None,
            };
            let profile = self.character_decision_profile(org, person)?;
            Some((org.to_owned(), profile.reform_agenda(goal)))
        }).collect::<BTreeMap<_, _>>();
        // A stoppage bears on the governing faction's open motion, not its
        // endorsements. Subsequent councils and showdowns still decide the result.
        let mut labor_pressure = BTreeMap::<String, i8>::new();
        for row in self.dynamic_crisis_log().iter()
            .filter(|r| r.signal.kind == super::dynamic_crises::CrisisKind::GeneralStrike && r.signal.leader.is_some()) {
            use super::dynamic_crises::Decision;
            let Some(owner) = row.response_government.as_deref() else { continue; };
            let Ok(id) = OrgId::new(owner) else { continue };
            let Some(motion) = self.org_registry.reform_movement(&id) else { continue; };
            use crate::org_core::ReformGoal::*;
            let change = match (row.policy(self.clock.current_day()), motion.goal) {
                (Some(Decision::Suppress), ExecutiveConcentration) => 2,
                (Some(Decision::MediateWages | Decision::LimitedConcession), ConstitutionalGovernment) => -1,
                (None, ConstitutionalGovernment) if row.active() => 1,
                _ => continue,
            };
            let p = labor_pressure.entry(owner.to_owned()).or_default();
            *p = p.saturating_add(change);
        }
        self.org_registry.advance_reform_day(self.clock.current_day(), |org| {
            pressures.get(org).copied().unwrap_or_default()
                .saturating_add(labor_pressure.get(org).copied().unwrap_or_default()).clamp(-2, 2)
        })
    }
}
