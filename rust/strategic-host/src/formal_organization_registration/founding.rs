//! Signatures for a new local roll never debit an opening association's
//! estimated followers. The application is quoted again before payment.
use super::{
    lifecycle::{Charter, CivicRegistration}, parties::Platform, CivicLegality, GovernmentAnchor,
    InitialWorld, OrganizationKind, invalid,
};
use crate::formal_bootstrap::market_party::OrgId;
use std::{collections::BTreeSet, io};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AssociationForm {
    #[default]
    Workers,
    Traders,
    Political,
}

impl AssociationForm {
    pub const ALL: [Self; 3] = [Self::Workers, Self::Traders, Self::Political];
    pub const FEES: [i64; 4] = [5, 15, 30, 60];

    pub fn label(self) -> &'static str {
        match self {
            Self::Workers => "劳工联合会", Self::Traders => "同业协进会", Self::Political => "民政同盟",
        }
    }
    fn kind(self) -> OrganizationKind {
        match self {
            Self::Workers => OrganizationKind::LaborUnion,
            Self::Traders => OrganizationKind::Syndicate,
            Self::Political => OrganizationKind::PoliticalParty,
        }
    }
    fn platform(self, mut current: [u16; 4]) -> Platform {
        // These are the founding signer's declared aims. A change in a
        // programme neither confers an electoral mandate nor amends tax law.
        let appeal = match self {
            Self::Workers => {
                current[2] = current[2].max(7500);
                [600, 200, 380, 90, 50]
            }
            Self::Traders => {
                current[0] = current[0].saturating_sub(250);
                [100, 160, 400, 600, 460]
            }
            Self::Political => {
                current[3] = current[3].max(5000);
                [320, 360, 340, 310, 260]
            }
        };
        Platform { program: current, appeal, culture: 128, faith: 128 }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssociationApplication {
    form: AssociationForm,
    signer: String,
    anchor: GovernmentAnchor,
    place: String,
    key: String,
    name: String,
    jurisdiction: String,
    status: CivicLegality,
    program: [u16; 4],
    fee: i64,
}

impl AssociationApplication {
    pub fn name(&self) -> &str { &self.name }
    pub fn jurisdiction(&self) -> &str { &self.jurisdiction }
    pub fn program(&self) -> [u16; 4] { self.program }
    pub fn public_registration(&self) -> bool { self.status == CivicLegality::Legal }
    pub fn fee(&self) -> i64 { self.fee }
}

impl InitialWorld {
    pub fn association_application(&self, form: AssociationForm, fee: i64) -> io::Result<AssociationApplication> {
        if !self.player_alive() || !self.person_age_years(&self.player).is_ok_and(|a| a >= 18) {
            return Err(invalid("发起登记须由在世的成年人物签署。"));
        }
        let place = self.player_current_place().ok_or_else(|| invalid("请抵达登记地后办理。"))?;
        let location = self.character_location_at(place);
        let home = self.person_home(&self.player).ok_or_else(|| invalid("没有常住地记录。"))?;
        if place != home && !location.admin_id.is_some_and(|a| self.character_location_at(home).admin_id == Some(a)) {
            return Err(invalid("须在常住地所在行政区办理登记。"));
        }
        let gov = location.admin_id.and_then(|a| self.district_government_scaffold(a))
            .or_else(|| self.government_scaffold_for_polity(location.polity_id?))
            .ok_or_else(|| invalid("驻地没有可用的登记辖区。"))?;
        if !self.sources.polity_population_bindings().contains_key(&gov.polity) {
            return Err(invalid("登记辖区缺少人口归属。"));
        }
        let kind = form.kind();
        if self.runtime_organizations.values().any(|o| o.place == place && o.kind == kind
            && self.civic_chapter(&o.id).is_some_and(|ch| ch.members.contains(&self.player))) {
            return Err(invalid("本人已在当地参加同类分会。"));
        }
        if !AssociationForm::FEES.contains(&fee) || !self.ledger.default_account(&self.player)
            .is_some_and(|b| b.available >= fee) {
            return Err(invalid("本人可用现金不足，或会费档位无效。"));
        }
        let prefix = match form {
            AssociationForm::Workers => "workers", AssociationForm::Traders => "traders",
            AssociationForm::Political => "political",
        };
        let key = (1u64..).map(|n| format!("local_{prefix}_{}_{n}", self.clock.current_day()))
            .find(|s| self.civic_registration(&format!("movement_{}_{s}", gov.anchor.0)).is_none())
            .ok_or_else(|| invalid("没有可用的登记编号。"))?;
        // A public local precedent enables open activities. An unrecognized
        // association has no legislative seat or permission to run a campaign.
        let precedent = self.organization_directory.civic.values().any(|o| o.polity == gov.polity
            && o.organization_kind == kind && o.legality == CivicLegality::Legal && !self.civic_retired(&o.id));
        let status = if precedent { CivicLegality::Legal } else { CivicLegality::SemiLegal };
        let mut program = self.last_policy_session(gov.anchor).map(|s| s.policy).unwrap_or([0, 0, 2500, 2500]);
        if let Some(tax) = self.statutory_rates(&gov.organization) {
            program[0] = tax.import_bp;
            program[1] = tax.domestic_bp;
        }
        let name = format!("{}{}", self.place_name(place), form.label());
        Ok(AssociationApplication { form, signer: self.player.clone(), anchor: gov.anchor, place: place.into(),
            key, name, jurisdiction: gov.name.clone(), status, program: form.platform(program).program, fee })
    }

    pub fn sign_association_application(&mut self, app: &AssociationApplication) -> io::Result<OrgId> {
        self.ensure_no_incomplete_day()?;
        if self.association_application(app.form, app.fee)? != *app {
            return Err(invalid("登记地、发起人或政纲已变化。请重新核对。"));
        }
        let id = OrgId::new(format!("organization:movement_{}_{}", app.anchor.0, app.key))?;
        let mut platform = app.form.platform([0; 4]);
        platform.program = app.program;
        let registration = CivicRegistration {
            anchor: app.anchor, place: app.place.clone(), name: app.name.clone(),
            kind: app.form.kind(), legality: app.status, platform,
            charter: Charter { quorum: 1, entry_fee: app.fee, daily_capacity: 4,
                split_bp: 3500, reunion_bp: 1500, persistence: 14 },
        };
        self.register_civic_network(&app.key, registration, BTreeSet::from([self.player.clone()]))?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{WorldBootstrap, council::{Directory, Measure, PolicyAxis}};
    use crate::formal_clock::MINUTES_PER_DAY;
    use std::collections::BTreeMap;

    #[test]
    fn signed_local_roll_charges_once_and_hears_only_one_policy_at_a_time() -> io::Result<()> {
        let data = WorldBootstrap::load()?;
        let mut w = data.create("british_isles_1900")?;
        let actor = w.player.clone();
        let before = w.balance().unwrap().cash;
        let people = w.named_people().count();
        let total = w.ledger.cash_conservation();
        let quote = w.association_application(AssociationForm::Workers, 5)?;
        let id = w.sign_association_application(&quote)?;
        let raw = id.as_str();
        assert!(w.sign_association_application(&quote).is_err());
        assert_eq!(w.balance().unwrap().cash, before - 5);
        assert_eq!(w.organization_fund(raw).unwrap().cash, 5);
        assert_eq!(w.org_registry.office_person(&id), Some(actor.as_str()));
        assert_eq!(w.civic_chapter(raw).unwrap().members, BTreeSet::from([actor.clone()]));
        assert!(w.council_directory(Directory::Mine).contains(&id));
        assert!(!w.chapter_has_mandate(raw));
        assert_eq!(w.named_people().count(), people);
        assert_eq!(w.ledger.cash_conservation(), total);
        let mut program = quote.program();
        program[2] += 250;
        program[3] += 250;
        assert!(w.propose_civic_policy(raw, &actor, program).is_err());
        program[3] -= 250;
        w.propose_civic_policy(raw, &actor, program)?;
        assert_eq!(w.civic_chapter(raw).unwrap().platform.program, quote.program());
        assert!(w.organization_motions(&id).iter().any(|m| m.measure == Measure::Position(PolicyAxis::Labour, program[2])));
        let old = w.association_application(AssociationForm::Political, 5)?;
        let mut w = data.restore_native(serde_json::from_value(w.snapshot())?)?;
        assert_eq!(w.organization_fund(raw).unwrap().cash, 5);
        assert_eq!(w.org_registry.office_person(&id), Some(actor.as_str()));
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        assert!(w.sign_association_application(&old).is_err());
        assert_eq!(w.named_people().count(), people);
        assert!(w.civic_chapter(raw).is_some());
        Ok(())
    }
}

