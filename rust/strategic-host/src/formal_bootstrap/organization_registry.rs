use super::{invalid, market_party::{MarketFirm, OrgId}, organization_registration::{Organization, OrganizationKind}, InitialWorld};
use crate::org_core::{Charter, Distribution, EthosBridgeInput, Faction, Holdings, Kind, Org, Percent, Power, Succession};
use std::io;

impl InitialWorld {
    /// Authoritative governance rows. The opening directory and specialized
    /// economic, population and military records retain their own domain data.
    pub fn organization_registry(&self) -> &crate::org_core::Organizations { &self.org_registry }

    pub(super) fn seed_opening_org_registry(&mut self) -> io::Result<()> {
        let directory = std::sync::Arc::clone(&self.organization_directory);
        for org in directory.rows.values() { self.register_civil_org(org)?; }
        if let Some(org) = self.avatar_office.as_ref() {
            let row = self.civil_org_row(org)?;
            self.org_registry.register_if_missing(row)?;
        }
        Ok(())
    }

    pub(super) fn restore_civil_org_registry(&mut self) -> io::Result<()> {
        self.seed_opening_org_registry()?;
        let rows: Vec<_> = self.runtime_organizations.values()
            .map(|org| self.civil_org_row(org)).collect::<io::Result<_>>()?;
        for row in rows { self.org_registry.register_if_missing(row)?; }
        Ok(())
    }

    pub(super) fn register_civil_org(&mut self, org: &Organization) -> io::Result<()> {
        let row = self.civil_org_row(org)?;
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
        let faction = Faction { control: Percent::new(50)?, discontent: Percent::default(), traits: Default::default() };
        let id = OrgId::new(&org.id)?;
        let holdings = if !kind.is_government() { org.firm.as_ref().zip(org.account.as_ref()).map(|(firm, account)|
            Holdings::Firm(MarketFirm { org: id.clone(), firm: firm.clone(), account: account.clone() })) } else { None };
        Org::new(holdings.unwrap_or(Holdings::Organization(id)), kind, Charter {
            power, succession, distribution, openness: Percent::new(openness)?,
        }, vec![faction; 2]).map_err(|_| invalid("invalid formal organization charter"))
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
