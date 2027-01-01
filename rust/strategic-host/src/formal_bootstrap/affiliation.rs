//! Organization relationships in the formal world. The district table, sales,
//! construction records, army rolls and Ledger remain their own authorities.
use super::{
    army::{ArmySupply, SupplyPriority},
    finance::private_credit::EnterpriseStatus,
    market_party::OrgId,
    organization_registration::{GovernmentScaffold, GovernmentStatus},
    InitialWorld,
};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_save::invalid,
    org_core::{
        opening_factions, Affiliation, AffiliationAction, AffiliationBasis, Amendment,
        Charter, Distribution, Holdings, Kind, Org, Owner, Percent, Power, Status,
        Succession, SuperiorRight,
    },
};
use std::{collections::{BTreeMap, BTreeSet}, io};

mod holdings;

impl InitialWorld {
    /// Already recognized dependent fiscal authorities keep their original
    /// identity. Only their internal charter is initialized, never a wallet,
    /// diplomatic vote, territory or second roster of residents.
    pub(super) fn seed_affiliations(&mut self) -> io::Result<()> {
        if self.org_registry.affiliation_day.is_some() { return Ok(()); }
        let subjects: Vec<_> = self.government_scaffolds().filter_map(|s| {
            let (child, parent) = self.fiscal_subject(&s.organization)?;
            self.org_registry.reporting_row(&parent.organization)?;
            Some((child.organization.clone(), parent.organization.clone(), child.status))
        }).collect();
        for (id, parent, status) in subjects {
            let id = OrgId::new(id)?;
            let parent = OrgId::new(parent)?;
            let home_rule = status == GovernmentStatus::Dominion;
            let charter = Charter {
                power: if home_rule { Power::Members } else { Power::Command },
                succession: if home_rule { Succession::Election } else { Succession::Appointment },
                distribution: Distribution::Budget { law: None },
                openness: Percent::new(100)?,
            };
            if self.org_registry.get(&id).is_err() {
                self.org_registry.insert(Org::new(Holdings::Organization(id.clone()),
                    Kind::Department, charter, opening_factions())?, None)?;
            }
            let row = self.org_registry.live(&id)?;
            if row.kind() != Kind::Department || row.parent().is_some() { continue; }
            let basis = if home_rule { AffiliationBasis::HomeRule } else { AffiliationBasis::Dependency };
            self.org_registry.attach_affiliation(&id, &parent, basis, Percent::new(100)?)?;
        }
        // Before the first linked save, a historical sovereign could already
        // have been merged. Its old title is not an active command mandate.
        let merged = self.org_registry.iter().filter(|row| row.kind().is_government()
            && self.political_successor(row.id().as_str()).is_some())
            .map(|row| row.id().clone()).collect::<Vec<_>>();
        for parent in merged { self.retire_merged_mandate(&parent); }
        self.org_registry.affiliation_day = Some(self.clock.current_day());
        Ok(())
    }

    pub(super) fn fiscal_affiliation(&self, subject: &GovernmentScaffold,
        parent: &GovernmentScaffold) -> Option<Affiliation> {
        let row = self.org_registry.reporting_row(&subject.organization)?;
        if row.parent()?.as_str() != parent.organization { return None; }
        row.affiliation().filter(|a| matches!(a.terms.basis,
            AffiliationBasis::HomeRule | AffiliationBasis::Dependency))
    }

    /// A hostile occupation can interrupt local supply without ceding the
    /// district. Relief still requires a live protector and direct mandate.
    pub(super) fn dominion_protector(&self, district: crate::administrative::AdminId) -> Option<&str> {
        let subject = self.district_government_scaffold(district)?;
        if subject.status != GovernmentStatus::Dominion { return None; }
        let (_, parent) = self.fiscal_subject(&subject.organization)?;
        let mandate = self.fiscal_affiliation(subject, parent)?;
        let owner = parent.organization.as_str();
        let authority = self.org_registry.reporting_row(owner)?.id();
        if mandate.terms.basis != AffiliationBasis::HomeRule || !mandate.obligations.protection
            || mandate.control.get() == 0 || !self.diplomatic_actor(owner)
            || !self.organization_operating(owner) || !self.organization_operating(&subject.organization)
            || self.org_registry.office_registered(authority) && self.org_registry.office_control(authority) == 0
        { return None; }
        let state = self.administration().get(district)?;
        if state.legal_polity_id != self.administrative_opening.initial.get(district)?.legal_polity_id
            || state.controlling_government_org_id.as_deref().is_some_and(|g|
                g != owner && g != subject.organization && !self.naval_war(owner, g))
        { return None; }
        Some(owner)
    }

    pub(super) fn validate_affiliations(&self) -> io::Result<()> {
        self.org_registry.validate_affiliation_rows(self.clock.current_day())?;
        for subject in self.government_scaffolds() {
            let Some((_, parent)) = self.fiscal_subject(&subject.organization) else { continue };
            if self.org_registry.reporting_row(&parent.organization).is_none() { continue; }
            let row = self.org_registry.reporting_row(&subject.organization)
                .ok_or_else(|| invalid("missing fiscal authority"))?;
            if row.kind() != Kind::Department || row.affiliation().is_some_and(|a|
                !matches!(a.terms.basis, AffiliationBasis::Dependency | AffiliationBasis::HomeRule)) {
                return Err(invalid("invalid fiscal authority"));
            }
        }
        for row in self.org_registry.iter() {
            let Some(link) = row.affiliation() else { continue };
            let child = row.id().as_str();
            let parent = row.parent().unwrap();
            if self.political_successor(parent.as_str()).is_some() && link.control.get() > 0 {
                return Err(invalid("retired political superior retained command"));
            }
            match link.terms.basis {
                AffiliationBasis::Dependency | AffiliationBasis::HomeRule => {
                    let (s, p) = self.fiscal_subject(child)
                        .ok_or_else(|| invalid("unknown dependent treasury"))?;
                    if p.organization != parent.as_str()
                        || (s.status == GovernmentStatus::Dominion) != (link.terms.basis == AffiliationBasis::HomeRule) {
                        return Err(invalid("invalid dependent reporting line"));
                    }
                }
                AffiliationBasis::PublicEnterprise | AffiliationBasis::Subsidiary | AffiliationBasis::Branch => {
                    if self.proprietor(row).as_deref() != Some(parent.as_str())
                        || self.removed_factory(child) || self.removed_factory(parent.as_str())
                        || (link.terms.basis == AffiliationBasis::PublicEnterprise)
                            != (self.org_registry.live(parent)?.kind().is_government()
                                || self.fiscal_subject(parent.as_str()).is_some())
                        || (link.terms.basis == AffiliationBasis::Branch) != self.construction_title(child).is_some() {
                        return Err(invalid("unsupported corporate reporting line"));
                    }
                }
                AffiliationBasis::Military => {
                    if self.armies().get(child).is_none_or(|army| army.government != parent.as_str()) {
                        return Err(invalid("invalid military reporting line"));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    // Filing suspends delegated authority, not shares. Use one pass for a
    // batch of defaults. The court may subsequently sell the operating firm.
    pub(super) fn suspend_estate_mandates(&mut self, opened: &[String], day: i64) -> io::Result<()> {
        if opened.is_empty() { return Ok(()); }
        let estates: std::collections::BTreeSet<_> = opened.iter().map(String::as_str).collect();
        let affected: Vec<_> = self.org_registry.iter().filter(|row| row.parent().is_some_and(|p|
            estates.contains(p.as_str()) || estates.contains(row.id().as_str())))
            .map(|row| row.id().clone()).collect();
        for id in affected {
            self.org_registry.set_parent_control(&id, Percent::default())?;
            self.org_registry.withdraw_superior_office(&id, day);
        }
        self.release_inactive_holders(&estates);
        Ok(())
    }

    // Chamber members and controlling shareholders may hold office without
    // a reporting line. Filing and demolition both end that eligibility.
    fn release_inactive_holders(&mut self, estates: &std::collections::BTreeSet<&str>) {
        let chambers: Vec<_> = self.org_registry.offices.0.iter().filter_map(|(id, office)| {
            let affected = office.incumbent.iter().chain(&office.acting).chain(&office.designated)
                .any(|holder| matches!(holder, crate::org_core::Principal::Organization(firm)
                    if estates.contains(firm.as_str())));
            (affected && (self.chamber(id.as_str()).is_some()
                || self.org_registry.live(id).is_ok_and(|row| row.kind() == Kind::Enterprise
                    && row.charter().power == Power::Capital))).then(|| id.clone())
        }).collect();
        for id in chambers {
            self.release_departed_officers(id.as_str());
        }
    }

    pub(super) fn retire_estate_mandate(&mut self, organization: &str, day: i64) {
        let Some(row) = self.org_registry.reporting_row(organization) else { return };
        if row.kind() != Kind::Enterprise { return; }
        let key = row.id().clone();
        self.org_registry.retire_proprietor(&key, day);
        // A sale of the operating company preserves its own subsidiaries.
        // Purchase of a site alone does not transfer their mandates to the buyer.
        if self.private_credit().sites.get(organization)
            .is_some_and(|s| matches!(s.status, EnterpriseStatus::Acquired | EnterpriseStatus::Closed)) {
            self.retire_branch_delegations(&key, day);
        }
    }

    fn lost_corporate_title(&self, row: &Org, basis: AffiliationBasis, parent: &OrgId) -> bool {
        matches!(basis, AffiliationBasis::Subsidiary | AffiliationBasis::PublicEnterprise | AffiliationBasis::Branch)
            && self.proprietor(row).as_deref() != Some(parent.as_str())
    }

    /// A paid issue or resale can end a majority before the daily review.
    /// Leave the share register and any independently valid appointment intact.
    pub(super) fn review_capital_mandate(&mut self, issuer: &str) {
        let Some(row) = self.org_registry.reporting_row(issuer) else { return };
        if row.affiliation().is_some_and(|a| self.lost_corporate_title(row, a.terms.basis, row.parent().unwrap())) {
            let id = row.id().clone();
            self.org_registry.detach_affiliation(&id);
        }
        self.release_departed_officers(issuer);
    }

    pub(super) fn retire_merged_mandate(&mut self, former: &OrgId) {
        let children: Vec<_> = self.org_registry.iter().filter(|row| row.parent() == Some(former))
            .map(|row| row.id().clone()).collect();
        for child in children {
            self.org_registry.set_parent_control(&child, Percent::default())
                .expect("live direct subordinate");
            self.org_registry.withdraw_superior_office(&child, self.clock.current_day());
            self.cancel_superior_orders(&child);
        }
    }

    /// A procurement counterparty, construction contractor, creditor or local
    /// sovereign does not become the superior of an independent enterprise.
    pub(super) fn proprietor(&self, child: &Org) -> Option<String> {
        if child.kind() != Kind::Enterprise && child.kind() != Kind::Bank
            && child.kind() != Kind::Exchange { return None; }
        let id = child.id().as_str();
        if self.removed_factory(id) || self.private_credit().sites.get(id)
            .is_some_and(|s| matches!(s.status, EnterpriseStatus::Acquired | EnterpriseStatus::Closed)) {
            return None;
        }
        if self.enterprises.equity.contains_key(id) || self.par_register(id).is_some() {
            return self.direct_estate_owner(id);
        }
        if let Owner::Organization(id) = child.owner() { return Some(id.as_str().to_owned()); }
        if matches!(child.owner(), Owner::Person(_)) { return None; }
        self.construction_title(id).map(str::to_owned)
            .or_else(|| child.treasury().map(|id| id.as_str().to_owned()))
    }

    fn construction_title(&self, child: &str) -> Option<&str> {
        let sponsor = self.enterprises.construction.sponsor(child)?;
        (!self.removed_factory(child) && !self.enterprises.equity.contains_key(child)
            && self.org_registry.reporting_row(child).is_some_and(|r| matches!(r.owner(), Owner::Independent)))
            .then_some(sponsor)
    }

    pub(super) fn public_proprietor(&self, row: &Org) -> bool {
        if row.kind().is_government() { return true; }
        if !matches!(row.kind(), Kind::Enterprise | Kind::Bank | Kind::Exchange) {
            return row.treasury().is_some() || self.fiscal_subject(row.id().as_str()).is_some();
        }
        if matches!(row.owner(), Owner::Independent) && row.treasury().is_none()
            && !row.id().as_str().starts_with("organization:construction_")
            && !self.enterprises.equity.contains_key(row.id().as_str()) { return false; }
        let mut next = self.proprietor(row);
        let mut visited = std::collections::BTreeSet::new();
        while let Some(id) = next {
            let Some(owner) = self.org_registry.reporting_row(&id) else { return false };
            if owner.kind().is_government() || self.fiscal_subject(&id).is_some() { return true; }
            if !visited.insert(id) { break; }
            next = self.proprietor(owner);
        }
        false
    }

    pub(super) fn public_business(&self, org: &super::organization_registration::Organization) -> bool {
        org.kind == super::organization_registration::OrganizationKind::Government
            || self.org_registry.reporting_row(&org.id).is_some_and(|row| self.public_proprietor(row))
    }

    // A commissioned branch receives the sponsor's operating mandate, not
    // an extra named manager. Public construction subsidies convey no title.
    pub(super) fn commission_branch_mandate(&mut self, id: &str) -> io::Result<()> {
        let Some(parent) = self.construction_title(id) else { return Ok(()) };
        let Some(child) = self.org_registry.reporting_row(id) else { return Ok(()) };
        if child.ended_affiliation().is_some() || child.parent().is_some()
            || !self.organization_operating(parent) || !self.organization_operating(id)
            || self.check_affiliation_decision(parent, id, AffiliationAction::Establish).is_err() {
            return Ok(());
        }
        let parent = parent.to_owned();
        let key = child.id().clone();
        self.apply_affiliation_decision(&parent, id, AffiliationAction::Establish)?;
        self.org_registry.vacate_acquired_office(&key, self.clock.current_day());
        Ok(())
    }

    pub(super) fn import_commissioned_branches(&mut self) -> io::Result<()> {
        // Legacy saves recorded the estate and the former reporting line
        // separately. Reconcile only documented changes of title or custody.
        let day = self.clock.current_day();
        let removed: Vec<_> = self.runtime_organizations.keys().filter(|id| self.removed_factory(id))
            .cloned().collect();
        if !removed.is_empty() {
            let inactive = removed.iter().map(String::as_str).collect::<std::collections::BTreeSet<_>>();
            let children: Vec<_> = self.org_registry.iter().filter(|row|
                row.parent().is_some_and(|p| inactive.contains(p.as_str())))
                .map(|row| row.id().clone()).collect();
            for child in children {
                self.org_registry.detach_affiliation(&child);
                self.org_registry.withdraw_superior_office(&child, day);
            }
            self.release_inactive_holders(&inactive);
        }
        let superseded: Vec<_> = self.org_registry.iter().filter_map(|row| {
            let id = row.id().as_str();
            let previous = row.parent()?;
            if row.kind() != Kind::Enterprise || self.proprietor(row).as_deref() == Some(previous.as_str()) {
                return None;
            }
            (self.removed_factory(id) || self.enterprises.equity.contains_key(id)
                || self.private_credit().sites.get(id).is_some_and(|s|
                    matches!(s.status, EnterpriseStatus::Acquired | EnterpriseStatus::Closed)))
                .then(|| id.to_owned())
        }).collect();
        for id in superseded {
            self.retire_estate_mandate(&id, day);
            if self.organization_operating(&id) {
                if let Some(person) = self.enterprise_equity(&id).map(|e| e.manager.clone())
                    .filter(|p| self.population.unit_for_person(p).is_some()) {
                    self.record_capital_appointment(&id, &person);
                }
            }
        }
        let inactive: Vec<_> = self.private_credit().sites.iter()
            .filter(|(_, s)| s.status != EnterpriseStatus::Operating)
            .map(|(id, _)| id.clone()).collect();
        self.suspend_estate_mandates(&inactive, day)?;
        let ids = self.runtime_organizations.keys().filter(|id| self.construction_title(id).is_some())
            .cloned().collect::<Vec<_>>();
        for id in ids { self.commission_branch_mandate(&id)?; }
        Ok(())
    }

    pub(super) fn can_remove_factory(&self, id: &str, actor: &str) -> bool {
        let Some(row) = self.org_registry.reporting_row(id) else { return false };
        if !self.organization_operating(id) { return false; }
        if let Some(owner) = self.proprietor(row) {
            return row.parent().is_some_and(|p| p.as_str() == owner)
                && row.can_direct(SuperiorRight::Property) && self.organization_operating(&owner)
                && (actor == owner || self.org_can_borrow_or_transfer_asset(&owner, actor));
        }
        // A manager alone cannot demolish a purchased or jointly held asset.
        self.enterprise_equity(id).is_some()
            && self.capital_majority(row.id(), &crate::org_core::Principal::Person(actor.to_owned()))
            && self.org_can_borrow_or_transfer_asset(id, actor)
    }

    pub(super) fn retire_removed_branch(&mut self, id: &str) {
        let Some(row) = self.org_registry.reporting_row(id) else { return };
        let key = row.id().clone();
        let day = self.clock.current_day();
        self.org_registry.detach_affiliation(&key);
        self.org_registry.vacate_acquired_office(&key, day);
        self.retire_branch_delegations(&key, day);
        self.release_inactive_holders(&std::collections::BTreeSet::from([id]));
    }

    fn retire_branch_delegations(&mut self, key: &OrgId, day: i64) {
        let children = self.org_registry.iter().filter(|r| r.parent() == Some(key))
            .map(|r| r.id().clone()).collect::<Vec<_>>();
        for child in children {
            self.org_registry.detach_affiliation(&child);
            self.org_registry.withdraw_superior_office(&child, day);
        }
    }

    fn establishment_basis(&self, parent: &Org, child: &Org) -> Option<AffiliationBasis> {
        if parent.id() == child.id() || child.parent().is_some() { return None; }
        if child.kind() == Kind::Department && parent.kind() == Kind::CentralGovernment {
            let (subject, superior) = self.fiscal_subject(child.id().as_str())?;
            if superior.organization != parent.id().as_str() || subject.status == GovernmentStatus::Dominion
                || child.charter().power != Power::Command || child.ended_affiliation() != Some(AffiliationAction::Release)
                || !self.administration().controlled_by(parent.id().as_str()).any(|d|
                    self.imperial_district(d).is_some_and(|(s, _)| s.anchor == subject.anchor)) {
                return None;
            }
            return Some(AffiliationBasis::Dependency);
        }
        if self.proprietor(child).as_deref() != Some(parent.id().as_str()) { return None; }
        if self.construction_title(child.id().as_str()).is_some() {
            return (parent.kind() == Kind::Enterprise).then_some(AffiliationBasis::Branch);
        }
        Some(if parent.kind().is_government() || self.fiscal_subject(parent.id().as_str()).is_some() {
            AffiliationBasis::PublicEnterprise }
            else { AffiliationBasis::Subsidiary })
    }

    fn intervention(&self, row: &Org, action: AffiliationAction, phase: MandatePhase) -> Option<Intervention> {
        let a = row.affiliation()?;
        // Approval fixes the decision to intervene. The reporting link and
        // the objective conditions of performance still have to exist.
        let authorized = |right| a.terms.grants(right)
            && (phase == MandatePhase::Enact || a.can_direct(right));
        if !authorized(SuperiorRight::Intervention)
            || a.intervention_day.is_some_and(|last| self.clock.current_day() - last < 7) {
            return None;
        }
        if action == AffiliationAction::PrioritizeSupply && row.kind() == Kind::MilitaryUnit {
            let id = row.id().as_str();
            let unit = self.armies().get(id)?;
            if a.obligations.supplies && authorized(SuperiorRight::Command) && unit.strength > 0 {
                if self.army_directive(id).priority == SupplyPriority::High {
                    return (phase == MandatePhase::Enact).then_some(Intervention::Satisfied);
                }
                if !a.can_direct(SuperiorRight::Command) { return None; }
                if phase == MandatePhase::Enact || unit.supply == ArmySupply::CutOff
                    || unit.ordnance.rations.as_ref().is_some_and(|r| r.shortfall_milli() > 0) {
                    return Some(Intervention::PrioritizeSupply);
                }
            }
        }
        if action == AffiliationAction::FundPayroll && row.kind() == Kind::Enterprise && a.obligations.appropriation {
            // A paid receipt survives a change of owner. A second motion
            // cannot claim an intervention on an earlier sponsor's transfer.
            let receipt = format!("affiliation:payroll:{}:{}", self.clock.current_day(), row.id().as_str());
            if self.ledger.payment_minute(&receipt).is_some() { return None; }
            let firm = self.organization(row.id().as_str())?.firm.as_deref()?;
            if self.private_credit().cases.contains_key(row.id().as_str())
                || self.auctions().active.values().any(|lot| lot.firm == firm) {
                return None;
            }
            let arrears: i128 = self.wages.arrears(self.clock.current_day())
                .filter(|(_, employer, _, _)| *employer == firm)
                .map(|(_, _, _, n)| i128::from(n)).sum();
            if phase == MandatePhase::Enact && (arrears == 0 || row.account_balance(&self.ledger)
                .is_ok_and(|balance| i128::from(balance.available) >= arrears)) {
                return Some(Intervention::Satisfied);
            }
            if let Some(payment) = self.assistance(row, arrears, 0) {
                return Some(Intervention::FundPayroll(firm.to_owned(), payment));
            }
        }
        if action == AffiliationAction::RequireDisclosure && authorized(SuperiorRight::Charter)
            && (phase == MandatePhase::Enact || row.affiliation_pressure() >= 60)
            && row.kind() != Kind::MilitaryUnit {
            if row.charter().openness.get() == 100 {
                return (phase == MandatePhase::Enact).then_some(Intervention::Satisfied);
            }
            if !a.can_direct(SuperiorRight::Charter) || self.org_registry.reform_movement(row.id()).is_some()
                || self.organization_motions(row.id()).iter()
                    .any(|m| matches!(m.measure, super::council::Measure::Disclosure(_)) && m.stage.binding()) {
                return None;
            }
            return Some(Intervention::RequireDisclosure);
        }
        None
    }

    fn affiliation_pair<'a>(&'a self, issuer: &str, target: &str, action: AffiliationAction)
        -> io::Result<(&'a Org, &'a Org)> {
        let live = |id: &str| self.org_registry.reporting_row(id)
            .filter(|o| o.status() == Status::Active && self.convened(o) && self.political_successor(id).is_none()
                && !self.removed_factory(id)
                && self.private_credit().sites.get(id).is_none_or(|s| s.status == EnterpriseStatus::Operating))
            .ok_or_else(|| invalid("组织不存在、已停业或已合并"));
        let pair = match action {
            AffiliationAction::Withdraw | AffiliationAction::Secede => (
                self.org_registry.reporting_row(target).ok_or_else(|| invalid("原上级已不存在"))?,
                live(issuer)?),
            _ => (live(issuer)?, live(target)?),
        };
        if pair.0.id() == pair.1.id() { return Err(invalid("不得隶属于自身")); }
        Ok(pair)
    }

    /// Validate the mandate of the issuing organization. The council or
    /// command path separately authenticates its own faction or officeholder.
    pub(super) fn check_affiliation_decision(&self, issuer: &str, target: &str,
        action: AffiliationAction) -> io::Result<()> {
        self.prepare_affiliation(issuer, target, action, MandatePhase::Authorize).map(|_| ())
    }

    fn prepare_affiliation(&self, issuer: &str, target: &str, action: AffiliationAction,
        phase: MandatePhase) -> io::Result<ReportingChange> {
        use AffiliationAction::*;
        let (parent, child) = self.affiliation_pair(issuer, target, action)?;
        if action == Establish {
            let basis = self.establishment_basis(parent, child)
                .ok_or_else(|| invalid("缺少直接产权、建厂委托或属地行政依据"))?;
            self.org_registry.check_affiliation_link(child.id(), parent.id())?;
            return Ok(ReportingChange::Attach(basis));
        }
        if child.parent() != Some(parent.id()) { return Err(invalid("双方没有直接隶属关系")); }
        let a = child.affiliation().unwrap();
        if !action.is_intervention() && child.kind() == Kind::MilitaryUnit {
            let id = child.id().as_str();
            if self.armies.engaged(id) || self.army_unavailable_for_land(id)
                || self.administration().concessions().any(|(_, lease)| &lease.branch == child.id()) {
                return Err(invalid("交战、在途或驻有租界的部队尚不能解除建制"));
            }
        }
        match action {
            Withdraw if phase == MandatePhase::Authorize && !a.terms.voluntary_exit =>
                Err(invalid("现行制度不允许自主退出")),
            Secede if phase == MandatePhase::Authorize
                && (a.terms.voluntary_exit || a.control.get() >= 50 && child.affiliation_pressure() < 90) =>
                Err(invalid("尚无强行脱离条件")),
            _ if action.is_intervention() => self.intervention(child, action, phase)
                .map(ReportingChange::Intervene)
                .ok_or_else(|| invalid("缺少原定干预权限、必要条件或可动用资源")),
            _ => Ok(ReportingChange::Detach),
        }
    }

    pub(super) fn apply_affiliation_decision(&mut self, issuer: &str, target: &str,
        action: AffiliationAction) -> io::Result<()> {
        self.change_reporting_line(issuer, target, action, MandatePhase::Authorize)
    }

    pub(super) fn enact_approved_affiliation(&mut self, issuer: &str, target: &str,
        action: AffiliationAction) -> io::Result<()> {
        self.change_reporting_line(issuer, target, action, MandatePhase::Enact)
    }

    fn change_reporting_line(&mut self, issuer: &str, target: &str, action: AffiliationAction,
        phase: MandatePhase) -> io::Result<()> {
        let change = self.prepare_affiliation(issuer, target, action, phase)?;
        let (parent, child) = self.affiliation_pair(issuer, target, action)?;
        let parent_id = parent.id().clone();
        let id = child.id().clone();
        let day = self.clock.current_day();
        match change {
            ReportingChange::Attach(basis) => {
                let initial = 100 - child.affiliation_pressure();
                self.org_registry.attach_affiliation(&id, &parent_id, basis, Percent::new(initial)?)?;
                self.release_departed_officers(id.as_str());
            }
            ReportingChange::Detach => {
                if action == AffiliationAction::Secede {
                    // A contested rupture leaves a political claim with the
                    // former superior. It does not transfer the latter's assets.
                    let slot = parent.ruling_faction();
                    let backlash = parent.factions()[slot].discontent.get().saturating_add(15).min(100);
                    self.org_registry.set_discontent(&parent_id, slot, Percent::new(backlash)?)?;
                }
                self.org_registry.end_affiliation(&id, action);
                self.org_registry.withdraw_superior_office(&id, day);
                self.cancel_superior_orders(&id);
            }
            ReportingChange::Intervene(intervention) => {
                match intervention {
                    Intervention::Satisfied => return Ok(()),
                    Intervention::FundPayroll(firm, payment) => {
                        self.post_assistance(&id, day, self.clock.snapshot().total_minutes, payment, "payroll")?;
                        // The ordinary close may already have paid part of these shifts.
                        self.wages.settle_due(&mut self.ledger, self.clock, |employer| employer != firm)?;
                    }
                    Intervention::PrioritizeSupply => self.prioritize_affiliated_army(id.as_str()),
                    Intervention::RequireDisclosure => {
                        self.org_registry.enact_article(&id, Amendment::Openness(Percent::new(100)?), day)?;
                    }
                }
                self.org_registry.mark_intervention(&id, day);
            }
        }
        Ok(())
    }

    fn cancel_superior_orders(&mut self, id: &OrgId) {
        if let Some(army) = self.armies.units.get_mut(id.as_str()) {
            army.leave_post();
            army.destination = None;
            self.armies.pending.retain(|o| o != id.as_str());
        }
    }

    pub fn affiliation_options(&self, issuer: &str) -> Vec<(String, AffiliationAction)> {
        use AffiliationAction::*;
        let Some(org) = self.org_registry.reporting_row(issuer) else { return Vec::new() };
        if self.council_access(org.id()) < 75 { return Vec::new(); }
        let mut actions = Vec::new();
        let mut add = |target: &str, action| {
            if self.check_affiliation_decision(issuer, target, action).is_ok() {
                actions.push((target.to_owned(), action));
            }
        };
        // Withdrawal concerns the issuer's own status. The council can act
        // even when the superior's public name must be withheld.
        if let Some(parent) = org.parent() {
            add(parent.as_str(), Withdraw);
            add(parent.as_str(), Secede);
        }
        for child in self.org_registry.iter() {
            if child.parent() == Some(org.id()) {
                if !self.knows_organization_name(child) { continue; }
                add(child.id().as_str(), Release);
                if self.council_access(child.id()) < 75 { continue; }
                for action in AffiliationAction::INTERVENTIONS { add(child.id().as_str(), action); }
            } else if self.establishment_basis(org, child).is_some() && self.knows_organization_name(child) {
                add(child.id().as_str(), Establish);
            }
        }
        actions
    }

    pub fn affiliation_summary(&self, organization: &str) -> Vec<String> {
        let Some(row) = self.org_registry.reporting_row(organization) else { return Vec::new() };
        if self.council_access(row.id()) < 75 { return Vec::new(); }
        let name = |id: &OrgId| self.holding_party(id.as_str());
        let mut lines = Vec::new();
        if let Some(parent) = row.parent() {
            let a = row.affiliation().unwrap();
            lines.push(format!("直属上级 {} · {} · 实控 {}% · 干预意愿 {}%",
                name(parent), a.terms.basis.label(), a.control.get(), a.willingness.get()));
            let rights = |actual: bool| SuperiorRight::ALL.iter().copied()
                .filter(|&r| if actual { row.can_direct(r) } else { a.terms.grants(r) })
                .map(SuperiorRight::label).collect::<Vec<_>>().join("、");
            let show = |s: String| if s.is_empty() { "无".to_owned() } else { s };
            lines.push(format!("法定权限 {} · 可行使 {}", show(rights(false)), show(rights(true))));
            let o = a.obligations;
            let duties = [(o.levy, "上缴"), (o.appropriation, "拨款"), (o.supplies, "供应"),
                (o.military_service, "服役"), (o.guarantee, "担保"), (o.protection, "保护")]
                .into_iter().filter_map(|(yes, text)| yes.then_some(text)).collect::<Vec<_>>().join("、");
            lines.push(format!("法定义务 {} · {}", show(duties),
                if a.terms.voluntary_exit { "允许自主退出" } else { "须解除或强行脱离" }));
            lines.extend(self.affiliation_payments(row, parent));
            if let Some(day) = a.intervention_day { lines.push(format!("上次干预  {}", super::council::meeting_date(day))); }
        } else if let Some(why) = row.ended_affiliation() {
            lines.push(format!("无直属上级 · 已{}", why.label()));
        } else { lines.push("无直属上级".to_owned()); }
        if (row.kind().is_government() || row.kind() == Kind::MilitaryUnit)
            && (self.council_member(row.id(), &self.player)
                || row.kind().is_government() && self.player_commands_government(organization)) {
            let (earned, overdue) = self.military_pay_totals(organization);
            if earned > 0 || overdue > 0 {
                let currency = self.organization_currency(organization);
                lines.push(format!("本组织应付军饷 · 未到期 {} · 已逾期 {}",
                    currency.ledger_amount(earned), currency.ledger_amount(overdue)));
            }
        }
        if self.removed_factory(organization) {
            lines.push("厂房已拆除 · 生产记录留存".into());
        } else if let Some(site) = self.private_credit().sites.get(organization)
            .filter(|s| s.status != EnterpriseStatus::Operating) {
            lines.push(match site.status {
                EnterpriseStatus::Administration => "司法接管中".into(),
                EnterpriseStatus::Liquidating => "正在清算".into(),
                EnterpriseStatus::Closed => "已停业清算".into(),
                EnterpriseStatus::Acquired => self.funded_site_base(&site.firm)
                    .and_then(|plant| self.industrial_principal(plant))
                    .map(|(id, _, _)| format!("厂产现经营方 {}", self.holding_party(&id)))
                    .unwrap_or_else(|| "厂产暂无有效经营方".into()),
                EnterpriseStatus::Operating => unreachable!(),
            });
        } else {
            lines.extend(self.holding_title(row));
        }
        // Each relationship is read from its own registry, so a change in
        // employer, a trade agreement or an occupation cannot create a link.
        if let Some(unit) = self.armies().get(organization) {
            lines.push(format!("原属军籍 {} · {}",
                self.holding_party(&unit.government),
                if self.home_commands_army(unit) { "接受军令" } else { "独立指挥" }));
        } else if let Some(org) = self.organization(organization) {
            if let Some(district) = self.character_location_at(&org.place).admin_id
                .or_else(|| self.administrative_opening.district_at(self.place_coordinates(&org.place)?)) {
                lines.push(format!("驻地 · {}", self.holding_jurisdiction(district)));
            }
        }
        if let Some(chamber) = self.chamber(organization) {
            lines.push(format!("商会成员企业 {} 家 · 签约 {} 家", chamber.members().count(),
                chamber.members().filter(|id| chamber.signed(id)).count()));
        }
        if let Some(union) = self.labor_union(organization).filter(|u| !u.dissolved()) {
            lines.push(format!("工会会员 {} 人 · 工作单位 {}", union.member_count(),
                self.holding_party(&union.enterprise)));
        }
        let mut children = self.org_registry.iter().filter(|o| o.parent() == Some(row.id())
            && self.convened(o) && self.council_access(o.id()) > 0);
        let first: Vec<_> = children.by_ref().take(4).map(|o| name(o.id())).collect();
        let count = first.len() + children.count();
        if count > 0 {
            lines.push(format!("可查直属下级 {count} 个 · {}{}", first.join("、"), if count > 4 { "等" } else { "" }));
        }
        lines
    }

    // The ledger retains seven days of ordinary receipts. Read the indexed
    // account only, and verify the other party before attributing a transfer
    // to the current pair. A payroll grant is not proof that wages were paid.
    fn affiliation_payments(&self, child: &Org, parent: &OrgId) -> Vec<String> {
        if self.council_access(child.id()) < 75 || self.council_access(parent) < 75 {
            return Vec::new();
        }
        let raw = child.id().as_str();
        let Some(superior) = self.org_registry.reporting_row(parent.as_str()) else { return Vec::new() };
        let military = child.kind() == Kind::MilitaryUnit;
        let owner = if military { parent.as_str() } else {
            self.organization(raw).and_then(|o| o.firm.as_deref()).unwrap_or(raw)
        };
        let from = if superior.kind().is_government() || self.fiscal_subject(parent.as_str()).is_some() {
            format!("account:treasury:{}", parent.as_str())
        } else if let Ok(account) = superior.account_balance(&self.ledger) {
            account.account_id.to_owned()
        } else { return Vec::new(); };
        let to = if military { None } else { child.account_balance(&self.ledger).ok().map(|a| a.account_id) };
        let since = self.clock.snapshot().total_minutes.saturating_sub(crate::formal_ledger::WINDOW);
        let mut paid = BTreeMap::<&str, (i128, i64)>::new();
        for r in self.ledger.personal_receipts(owner).take_while(|r| r.minute >= since) {
            let day = r.minute / MINUTES_PER_DAY;
            let label = if military {
                if r.incoming || r.kind != "wage" || r.reference != raw
                    || !r.id.starts_with(&format!("army-payroll:{day}:{}:{raw}:{}:{}:",
                        raw.len(), parent.as_str().len(), parent.as_str())) { continue; }
                "上级代付军饷"
            } else {
                let Some(to) = to else { continue };
                let label = match (r.incoming, r.kind) {
                    (false, "imperial_remittance") => "实际向上缴款",
                    (true, "production_subsidy") if r.reference == raw
                        && r.id.starts_with("affiliation:guarantee:") => "收到担保补款",
                    (true, "production_subsidy") if r.reference == raw
                        && r.id.starts_with("affiliation:payroll:") => "收到欠薪拨款",
                    (true, "production_subsidy") if r.id.starts_with("subsidy:plant:") => "收到生产补贴",
                    _ => continue,
                };
                let (payer, payee) = if r.incoming { (from.as_str(), to) } else { (to, from.as_str()) };
                if self.ledger.posted_amount(r.id, payer, payee, r.kind, r.reference) != Some(r.amount) { continue; }
                label
            };
            let total = paid.entry(label).or_insert((0, day));
            total.0 += i128::from(r.amount);
        }
        if paid.is_empty() && (military || child.kind() == Kind::Enterprise
            || self.fiscal_subject(raw).is_some()) {
            return vec!["近七日未见上缴、担保补款、欠薪拨款、生产补贴或代付军饷凭证".to_owned()];
        }
        let currency = self.organization_currency(raw);
        paid.into_iter().map(|(kind, (amount, day))|
            format!("近七日{kind} {} · 最近一笔 {}", currency.ledger_amount(amount),
                super::council::meeting_date(day))).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MandatePhase { Authorize, Enact }

enum ReportingChange {
    Attach(AffiliationBasis),
    Detach,
    Intervene(Intervention),
}

enum Intervention {
    Satisfied,
    PrioritizeSupply,
    FundPayroll(String, Assistance),
    RequireDisclosure,
}

pub(super) struct Assistance {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) amount: i64,
}

impl InitialWorld {
    fn assistance(&self, child: &Org, amount_due: i128, parent_due: i128) -> Option<Assistance> {
        if amount_due <= 0 || child.status() != Status::Active || child.kind() != Kind::Enterprise {
            return None;
        }
        let parent = self.org_registry.live(child.parent()?).ok()?;
        if !self.organization_operating(child.id().as_str()) || !self.organization_operating(parent.id().as_str())
            || self.political_successor(parent.id().as_str()).is_some()
            || self.proprietor(child).as_deref() != Some(parent.id().as_str()) { return None; }
        let target = child.account_balance(&self.ledger).ok()?;
        let gap = amount_due - i128::from(target.available);
        if gap <= 0 || self.ledger.is_corridor_bank(target.account_id) { return None; }
        let treasury = parent.kind().is_government() || self.fiscal_subject(parent.id().as_str()).is_some();
        let source = if treasury {
            self.ledger.default_account(parent.id().as_str())
                .filter(|a| a.account_id == format!("account:treasury:{}", parent.id().as_str()))?
        } else { parent.account_balance(&self.ledger).ok()? };
        if source.account_id == target.account_id || source.denomination != target.denomination
            || self.ledger.is_corridor_bank(source.account_id) { return None; }
        let reserve = parent_due.max(i128::from(self.wages.unpaid_for(source.account_id)));
        let available = if treasury {
            self.discretionary_cash(parent.id().as_str()).min(source.available)
        } else { source.available };
        let free = (i128::from(available) - reserve).max(0);
        let amount = gap.min(free).min(i128::from(MAX_AMOUNT - target.cash));
        (amount > 0).then(|| Assistance {
            from: source.account_id.to_owned(), to: target.account_id.to_owned(), amount: amount as i64,
        })
    }

    fn post_assistance(&mut self, child: &OrgId, day: i64, minute: i64,
        payment: Assistance, cause: &str) -> io::Result<()> {
        let receipt = format!("affiliation:{cause}:{day}:{}", child.as_str());
        if self.ledger.payment_minute(&receipt).is_some() { return Ok(()); }
        self.ledger.transfer(&receipt, &payment.from, &payment.to, payment.amount,
            minute, "production_subsidy", child.as_str())
    }

    pub(super) fn guaranteed_enterprise(&self, id: &str) -> Option<&Org> {
        self.org_registry.reporting_row(id).filter(|child| child.kind() == Kind::Enterprise
            && child.affiliation().is_some_and(|link| link.obligations.guarantee && link.control.get() > 0))
    }

    /// The installment is payable from unrestricted funds only. A transfer
    /// that would first replenish someone else's protected budget is ineligible.
    pub(super) fn retrofit_guarantee(&self, child: &Org, account: &str, due: i128,
        guard: i64, parent_due: i128) -> Option<Assistance> {
        let target = child.account_balance(&self.ledger).ok()?;
        if target.account_id != account || target.available < guard { return None; }
        self.assistance(child, due + i128::from(guard), parent_due)
    }

    /// The factory review settles external invoices as a whole. If the
    /// sponsor cannot cure them, only current wages and ordinary installments
    /// can absorb a partial payment, and only if the firm stays in operation.
    pub(super) fn fund_affiliation_guarantees(&mut self, day: i64,
        due: &BTreeMap<String, i128>, frozen: &BTreeMap<String, i128>,
        partial_limit: &BTreeMap<String, i128>) -> io::Result<BTreeSet<String>> {
        let mut funded = BTreeSet::new();
        for (id, &total) in due {
            let Some(child) = self.guaranteed_enterprise(id) else { continue };
            if self.ledger.payment_minute(&format!("affiliation:guarantee:{day}:{id}")).is_some() {
                funded.insert(id.clone());
                continue;
            }
            let senior = due.get(child.parent().unwrap().as_str()).copied().unwrap_or(0);
            let payable = total - frozen.get(id).copied().unwrap_or(0);
            let Some(mut payment) = self.assistance(child, payable, senior) else { continue };
            if let Some(&limit) = partial_limit.get(id) {
                if i128::from(child.account_balance(&self.ledger)?.available) + i128::from(payment.amount) < total {
                    let Some(partial) = self.assistance(child, limit, senior) else { continue };
                    payment = partial;
                }
            }
            let child = child.id().clone();
            self.post_assistance(&child, day, day * MINUTES_PER_DAY, payment, "guarantee")?;
            funded.insert(id.clone());
        }
        Ok(funded)
    }

    /// Return organizations, never a named sponsor. The existing council
    /// chooses which faction can propose each contested change.
    pub(super) fn affiliation_agenda(&self) -> Vec<(String, String, AffiliationAction)> {
        use AffiliationAction::*;
        let mut result = Vec::new();
        let mut suggest = |issuer: &str, target: &str, action| {
            if self.check_affiliation_decision(issuer, target, action).is_ok() {
                result.push((issuer.to_owned(), target.to_owned(), action));
            }
        };
        for row in self.org_registry.iter() {
            let Some(a) = row.affiliation() else { continue };
            let child = row.id().as_str();
            let parent = row.parent().unwrap().as_str();
            if a.control.get() == 0 || a.control.get() <= 20 && row.affiliation_pressure() >= 60 {
                suggest(child, parent, if a.terms.voluntary_exit { Withdraw } else { Secede });
            }
            if a.willingness.get().saturating_add(row.affiliation_pressure()) >= 90
                && self.org_registry.reporting_row(parent).is_some_and(|p| p.charter().power != Power::Command) {
                for action in AffiliationAction::INTERVENTIONS { suggest(parent, child, action); }
            }
        }
        // Only the live stock and construction registers have a commercial
        // title to propose, not every pair of companies in the same market.
        for child in self.enterprises.equity.keys().map(String::as_str)
            .chain(self.runtime_organizations.keys().map(String::as_str)
                .filter(|id| self.enterprises.construction.sponsor(id).is_some()
                    && !self.enterprises.equity.contains_key(*id))) {
            let Some(row) = self.org_registry.reporting_row(child) else { continue };
            if row.parent().is_some() || row.ended_affiliation().is_some() || row.affiliation_pressure() >= 60 { continue; }
            let Some(parent) = self.proprietor(row) else { continue };
            suggest(&parent, child, Establish);
        }
        result
    }

    pub(super) fn advance_affiliations(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.org_registry.affiliation_day.is_some_and(|d| d >= day) { return Ok(()); }
        let troubled = self.troubled_affiliations();
        let mut reviews = Vec::new();
        for row in self.org_registry.iter() {
            let Some(link) = row.affiliation() else { continue };
            let id = row.id().as_str();
            let parent = row.parent().unwrap();
            let obsolete = self.lost_corporate_title(row, link.terms.basis, parent);
            let suspended = [id, parent.as_str()].iter().any(|key| self.private_credit().sites
                .get(*key).is_some_and(|s| s.status != EnterpriseStatus::Operating));
            let mut pressure: u8 = if suspended || self.political_successor(parent.as_str()).is_some() { 100 }
                else { troubled.get(id).map_or(0, |area| area.pressure()) };
            if let Some(army) = self.armies().get(id) {
                if army.condition.arrears_days > 0 {
                    pressure = pressure.max((60 + army.condition.arrears_days.min(40)) as u8);
                }
                if army.supply == ArmySupply::CutOff && army.strength > 0 { pressure = pressure.max(65); }
            }
            reviews.push((row.id().clone(), pressure, obsolete, row.commanded_by().is_some()));
        }
        for (child, pressure, obsolete, was_commanded) in reviews {
            if obsolete {
                self.org_registry.detach_affiliation(&child);
            } else {
                self.org_registry.review_affiliation(&child, pressure)?;
            }
            self.org_registry.withdraw_superior_office(&child, day);
            if was_commanded && self.org_registry.live(&child)?.commanded_by().is_none() {
                self.cancel_superior_orders(&child);
            }
            let row = self.org_registry.live(&child)?;
            let Some(link) = row.affiliation() else { continue };
            let parent = self.org_registry.live(row.parent().unwrap())?;
            // Only a command executive may intervene without a council vote.
            // A financially healthy or adequately supplied unit runs itself.
            if parent.charter().power == Power::Command && parent.efficiency_bp() > 0
                && !self.player_directs(parent.id().as_str())
                && (!self.org_registry.office_registered(parent.id()) || self.org_registry.office_control(parent.id()) > 0)
                && !self.organization_motions(parent.id()).iter().any(|m| (m.stage.open() || m.stage.binding())
                    && matches!(&m.measure, super::council::Measure::Affiliation { other, .. } if other == child.as_str()))
                && link.willingness.get().saturating_add(pressure.max(row.affiliation_pressure())) >= 90 {
                let issuer = parent.id().as_str().to_owned();
                if let Some(action) = AffiliationAction::INTERVENTIONS.into_iter().find(|&action|
                    self.check_affiliation_decision(&issuer, child.as_str(), action).is_ok()) {
                    self.apply_affiliation_decision(&issuer, child.as_str(), action)?;
                }
            }
        }
        self.org_registry.affiliation_day = Some(day);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn approved_disclosure_requires_live_charter_control_only_for_change() -> io::Result<()> {
        let mut w = WorldBootstrap::load()?.create("empire_of_japan")?;
        let state = "organization:gov_chile_1900";
        let line = OrgId::new("organization:chilean_state_railways")?;
        let enact = |w: &mut InitialWorld| w.enact_approved_affiliation(state, line.as_str(),
            AffiliationAction::RequireDisclosure);
        w.org_registry.amend(&line, Amendment::Openness(Percent::new(40)?))?;
        w.org_registry.set_parent_control(&line, Percent::new(69)?)?;
        assert!(enact(&mut w).is_err());
        assert_eq!(w.org_registry.live(&line)?.charter().openness.get(), 40);
        w.org_registry.amend(&line, Amendment::Openness(Percent::new(100)?))?;
        enact(&mut w)?;
        assert_eq!(w.org_registry.live(&line)?.affiliation().unwrap().intervention_day, None);
        w.org_registry.amend(&line, Amendment::Openness(Percent::new(40)?))?;
        w.org_registry.set_parent_control(&line, Percent::new(70)?)?;
        enact(&mut w)?;
        assert_eq!(w.org_registry.live(&line)?.charter().openness.get(), 100);
        Ok(())
    }

    #[test]
    fn payroll_intervention_retries_partial_shift_before_credit_service() -> io::Result<()> {
        let mut w = WorldBootstrap::load()?.create("empire_of_japan")?;
        let state = "organization:gov_chile_1900";
        let line = "organization:chilean_state_railways";
        let firm = w.organization(line).unwrap().firm.clone().unwrap();
        let treasury = w.ledger.treasury_account(state)?;
        w.ledger.open_firm("firm:taxpayer", "account:taxpayer", 1_000_000)?;
        w.ledger.transfer("case:levy", "account:taxpayer", &treasury, 1_000_000, 0, "market_levy", state)?;
        let cash = w.ledger.default_account(&firm).unwrap().available;
        let worker = w.player.clone();
        let mut shift: crate::formal_work::Job = serde_json::from_value(serde_json::json!({
            "id":"case:shift", "employer":firm, "place":"case:station", "positions":1,
            "hours":1, "wage_per_hour":cash + 50, "wage_delay":0, "skill":0
        }))?;
        w.wages.record_shift(&worker, &shift, 1, &w.ledger)?;
        shift.id = "case:later".into();
        shift.wage_delay = 1;
        w.wages.record_shift(&worker, &shift, 1, &w.ledger)?;
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.wages.settle_due(&mut w.ledger, w.clock, |id| id != firm)?;
        let before = w.ledger.default_account(&worker).unwrap().cash;
        assert_eq!(w.wages.arrears(1).filter(|r| r.1 == firm).map(|r| r.3).sum::<i64>(), 50);
        w.enact_approved_affiliation(state, line, AffiliationAction::FundPayroll)?;
        assert_eq!(w.ledger.default_account(&worker).unwrap().cash, before + 50);
        assert_eq!(w.ledger.default_account(&firm).unwrap().available, 0);
        assert!(!w.wages.arrears(1).any(|r| r.1 == firm));
        assert_eq!(w.wages.arrears(2).filter(|r| r.1 == firm).map(|r| r.3).sum::<i64>(), cash + 50);
        assert!(w.enact_approved_affiliation(state, line, AffiliationAction::FundPayroll).is_err());
        Ok(())
    }

    #[test]
    fn funded_dependency_levy_closes_once_and_respects_access_and_control() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let mut w = bootstrap.create("empire_of_japan")?;
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        let day = w.clock.current_day();
        let mut checked = 0;
        // Use real sales still awaiting the staggered fiscal review. The
        // scenario capital below supplies the reserve, never the tax receipt.
        for area in bootstrap.ai_calendar.jurisdictions.values() {
            let unit = &area.unit;
            let Some((child, parent)) = area.districts.iter().find_map(|&d| {
                let (s, p) = w.imperial_district(d)?;
                let link = w.fiscal_affiliation(s, p)?;
                (link.terms.basis == AffiliationBasis::Dependency && link.remittable(100) > 0)
                    .then(|| (s.organization.clone(), p.organization.clone()))
            }) else { continue };
            let child_id = OrgId::new(&child)?;
            let parent_id = OrgId::new(&parent)?;
            if w.council_member(&parent_id, &w.player) { continue; }
            let payer = format!("account:treasury:{child}");
            let tax = format!("levy:{unit}:{payer}:{day}");
            if w.ledger.payment_minute(&tax).is_some() { continue; }
            w.collect_domestic_tax(area, day)?;
            let market = &w.macro_economy.markets()[unit].id;
            let Some(levy) = w.ledger.posted_amount(&tax, &crate::formal_ledger::Ledger::market_account_id(market),
                &payer, "market_levy", unit) else { continue };
            if levy < 10 || w.macro_economy.trade_budget(unit, &w.ledger) < 100 { continue; }
            w.macro_economy.fund_scenario_treasury(unit, &mut w.ledger, &payer, day, 100)?;
            if w.discretionary_cash(&child) < levy + 10 { continue; }
            let receiver = w.ledger.treasury_account(&parent)?;
            let payment = format!("imperial-levy:{unit}:{child}:{day}");
            let before = w.ledger.default_account(&child).unwrap().cash;
            let superior_before = w.ledger.default_account(&parent).unwrap().cash;
            let expected = match checked {
                0 => {
                    w.org_registry.set_parent_control(&child_id, Percent::new(40)?)?;
                    (w.discretionary_cash(&child) - levy).min(levy) * 40 / 100
                },
                1 => {
                    w.org_registry.set_parent_control(&child_id, Percent::default())?;
                    0
                },
                _ => {
                    // A prior posted transfer must survive a retried close.
                    w.ledger.transfer(&payment, &payer, &receiver, 3, day * MINUTES_PER_DAY,
                        "imperial_remittance", unit)?;
                    3
                },
            };
            w.close_imperial_revenue(unit, &child, day, &area.districts)?;
            w.org_registry.set_parent_control(&child_id, Percent::new(100)?)?;
            w.close_imperial_revenue(unit, &child, day, &area.districts)?;
            assert_eq!(before - w.ledger.default_account(&child).unwrap().cash, expected);
            assert_eq!(w.ledger.default_account(&parent).unwrap().cash - superior_before, expected);
            assert_eq!(w.ledger.posted_amount(&payment, &payer, &receiver, "imperial_remittance", unit)
                .unwrap_or(0), expected);
            w.org_registry.amend(&parent_id, Amendment::Openness(Percent::new(100)?))?;
            let shown = |w: &InitialWorld| w.affiliation_summary(&child).iter().any(|s| s.contains("实际向上缴款"));
            assert_eq!(shown(&w), expected > 0);
            w.org_registry.amend(&parent_id, Amendment::Openness(Percent::new(74)?))?;
            assert!(!shown(&w));
            checked += 1;
            if checked == 3 { break; }
        }
        assert_eq!(checked, 3, "expected three funded dependent territories");
        Ok(())
    }

    #[test]
    fn public_title_and_home_rule_survive_independent_exit_decisions() -> io::Result<()> {
        use AffiliationAction::*;
        let mut world = WorldBootstrap::load()?.create("empire_of_japan")?;
        let railway = "organization:chilean_state_railways";
        let state = "organization:gov_chile_1900";
        let other = "organization:gov_british_isles_1900";
        let before = world.ledger.cash_conservation();
        world.validate_affiliations()?;
        assert!(world.check_affiliation_decision(railway, state, Withdraw).is_err());
        let line = OrgId::new(railway)?;
        world.org_registry.set_parent_control(&line, Percent::new(23)?)?;
        world.org_registry.mark_intervention(&line, world.clock.current_day());
        world.apply_affiliation_decision(state, railway, Release)?;
        assert!(world.check_affiliation_decision(other, railway, Establish).is_err());
        assert_eq!(world.org_registry.reporting_row(railway).unwrap().treasury().unwrap().as_str(), state);
        world.apply_affiliation_decision(state, railway, Establish)?;
        let renewed = world.org_registry.live(&line)?.affiliation().unwrap();
        assert_eq!(renewed.control.get(), 23);
        assert_eq!(renewed.intervention_day, Some(world.clock.current_day()));
        assert!(!renewed.can_direct(SuperiorRight::Personnel));
        assert!(world.check_affiliation_decision(state, railway, Establish).is_err());
        world.org_registry.set_parent_control(&line, Percent::default())?;
        world.apply_affiliation_decision(railway, state, Secede)?;
        world.apply_affiliation_decision(state, railway, Establish)?;
        let nominal = world.org_registry.live(&line)?;
        assert_eq!(nominal.parent().unwrap().as_str(), state);
        assert_eq!(nominal.affiliation().unwrap().control.get(), 0);
        assert!(!nominal.can_direct(SuperiorRight::Finance));
        let (subject, parent) = world.org_registry.iter().find_map(|row| {
            (row.affiliation()?.terms.basis == AffiliationBasis::HomeRule)
                .then(|| (row.id().clone(), row.parent().unwrap().clone()))
        }).expect("opening dominion");
        world.org_registry.amend(&parent, Amendment::Openness(Percent::default()))?;
        assert_eq!(world.council_access(&parent), 0);
        assert!(world.affiliation_options(subject.as_str()).contains(&(parent.as_str().to_owned(), Withdraw)));
        let withdrawal = crate::formal_bootstrap::council::Measure::Affiliation {
            other: parent.as_str().into(), action: Withdraw,
        };
        assert!(world.measure_name(&subject, &withdrawal).contains("未公开组织"));
        assert!(world.affiliation_summary(subject.as_str()).iter().any(|s| s.contains("直属上级 未公开组织")));
        world.apply_affiliation_decision(subject.as_str(), parent.as_str(), Withdraw)?;
        world.seed_affiliations()?;
        assert!(world.org_registry.live(&subject)?.parent().is_none());
        assert!(world.fiscal_subject(subject.as_str()).is_some());
        assert_eq!(before, world.ledger.cash_conservation());
        world.validate_affiliations()
    }
}
