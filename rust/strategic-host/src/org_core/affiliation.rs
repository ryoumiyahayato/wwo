//! Reporting lines have no asset balances or territorial titles. A link records
//! its legal basis and current reach. Rights follow the *current* charter.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) fn original_mandate(revision: &u64) -> bool { *revision == 0 }

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum AffiliationAction {
    Establish,
    Release,
    Withdraw,
    Secede,
    PrioritizeSupply,
    FundPayroll,
    RequireDisclosure,
}

impl AffiliationAction {
    pub const INTERVENTIONS: [Self; 3] = [
        Self::PrioritizeSupply, Self::FundPayroll, Self::RequireDisclosure,
    ];

    pub fn is_intervention(self) -> bool {
        Self::INTERVENTIONS.contains(&self)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Establish => "建立隶属",
            Self::Release => "解除隶属",
            Self::Withdraw => "自主退出",
            Self::Secede => "强行脱离",
            Self::PrioritizeSupply => "军需提级",
            Self::FundPayroll => "拨付欠薪",
            Self::RequireDisclosure => "公开账目",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum SuperiorRight {
    Personnel,
    Finance,
    Property,
    Command,
    Intervention,
    Charter,
}

impl SuperiorRight {
    pub const ALL: [Self; 6] = [
        Self::Personnel, Self::Finance, Self::Property, Self::Command,
        Self::Intervention, Self::Charter,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Personnel => "人事",
            Self::Finance => "财政",
            Self::Property => "财产",
            Self::Command => "指挥",
            Self::Intervention => "干预",
            Self::Charter => "修章",
        }
    }

    // Gameplay thresholds. Collection can still be partial when the parent
    // can no longer appoint officials, direct operations or dispose of assets.
    fn threshold(self) -> u8 {
        match self {
            Self::Finance => 1,
            Self::Intervention => 30,
            Self::Command | Self::Personnel => 50,
            Self::Property => 60,
            Self::Charter => 70,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AffiliationBasis {
    Administration,
    Dependency,
    HomeRule,
    Military,
    PublicEnterprise,
    Subsidiary,
    Branch,
    Association,
}

impl AffiliationBasis {
    pub fn label(self) -> &'static str {
        match self {
            Self::Administration => "行政委任",
            Self::Dependency => "属地行政",
            Self::HomeRule => "自治领",
            Self::Military => "军事建制",
            Self::PublicEnterprise => "公营委托",
            Self::Subsidiary => "控股委托",
            Self::Branch => "分厂委托",
            Self::Association => "社团联合",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AffiliationTerms {
    pub basis: AffiliationBasis,
    pub voluntary_exit: bool,
    rights: u8,
}

impl AffiliationTerms {
    pub fn grants(self, right: SuperiorRight) -> bool {
        self.rights & (1 << right as u8) != 0
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Obligations {
    /// Only on a duly assessed tax, never on the entire account.
    pub levy: bool,
    pub appropriation: bool,
    pub supplies: bool,
    pub military_service: bool,
    pub guarantee: bool,
    pub protection: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Affiliation {
    pub terms: AffiliationTerms,
    pub obligations: Obligations,
    pub control: Percent,
    pub willingness: Percent,
    pub intervention_day: Option<i64>,
}

impl Affiliation {
    pub fn can_direct(self, right: SuperiorRight) -> bool {
        self.terms.grants(right) && self.control.get() >= right.threshold()
    }

    pub fn remittable(self, assessed: i64) -> i64 {
        if !self.obligations.levy || !self.can_direct(SuperiorRight::Finance) { return 0; }
        (i128::from(assessed.max(0)) * i128::from(self.control.get()) / 100) as i64
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReportingLink {
    pub(super) parent: OrgId,
    basis: AffiliationBasis,
    pub(super) control: Percent,
    willingness: Percent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intervention_day: Option<i64>,
}

// Only the last mandate is needed. A transfer of title discards this
// record. Early saves retained the reason alone and have no reach to restore.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(super) enum EndedAffiliation {
    Legacy(AffiliationAction),
    Recorded { reason: AffiliationAction, previous: ReportingLink },
}

impl ReportingLink {
    pub(super) fn new(parent: &Org, basis: AffiliationBasis, control: Percent) -> Box<Self> {
        Box::new(Self {
            parent: parent.id().clone(),
            basis,
            control,
            willingness: parent.intervention_preference(),
            intervention_day: None,
        })
    }
}

impl Org {
    // Simulation assumptions for routine intervention. This never grants authority.
    fn intervention_preference(&self) -> Percent {
        let base: u8 = match self.charter.power {
            Power::Command => 60,
            Power::Capital => 40,
            Power::Members => 20,
        };
        Percent(base.saturating_add((100 - self.charter.openness.get().min(100)) / 5))
    }

    pub(super) fn founding_basis(&self, parent_kind: Kind) -> AffiliationBasis {
        use AffiliationBasis::*;
        match self.kind {
            Kind::MilitaryUnit => Military,
            Kind::Party | Kind::Guild => Association,
            Kind::Bank | Kind::Exchange | Kind::Enterprise if parent_kind.is_government() => PublicEnterprise,
            Kind::Bank | Kind::Exchange | Kind::Enterprise => Subsidiary,
            _ => Administration,
        }
    }

    pub(crate) fn affiliation_revision(&self) -> u64 { self.affiliation_revision }

    pub(super) fn replace_mandate(&mut self, link: Option<Box<ReportingLink>>) {
        self.affiliation_revision = self.affiliation_revision.wrapping_add(1);
        self.affiliation = link;
        self.ended_affiliation = None;
    }

    pub(super) fn set_founding_link(&mut self, parent: &Org, control: Percent) {
        let basis = self.founding_basis(parent.kind);
        if basis == AffiliationBasis::Subsidiary {
            self.owner = Owner::Organization(parent.id().clone());
        }
        self.affiliation = Some(ReportingLink::new(parent, basis, control));
        self.ended_affiliation = None;
    }

    pub fn affiliation(&self) -> Option<Affiliation> {
        use AffiliationBasis::*;
        use SuperiorRight::*;
        let link = self.affiliation.as_ref()?;
        let basis = link.basis;
        let charter = self.charter();
        let members = charter.power == Power::Members;
        let budget = matches!(charter.distribution, Distribution::Budget { .. });
        let administrative = matches!(basis, Administration | Dependency | Military);
        let corporate = matches!(basis, PublicEnterprise | Subsidiary | Branch);
        let appointed = charter.succession == Succession::Appointment && !members;
        let delegated = charter.power == Power::Command && appointed;
        let levy = administrative;
        let mut terms = AffiliationTerms {
            basis,
            rights: 0,
            voluntary_exit: matches!(basis, Association | HomeRule) || corporate && members,
        };
        for (right, legal) in [
            (Personnel, appointed && (administrative || corporate)),
            (Finance, administrative || corporate && !members),
            (Property, corporate && !members || basis == Administration && budget),
            (Command, basis == Military || basis == Branch && appointed
                || delegated && (administrative || corporate)),
            (Intervention, administrative || corporate && !members),
            (Charter, delegated && !matches!(basis, HomeRule | Association)),
        ] {
            if legal { terms.rights |= 1 << right as u8; }
        }
        let obligations = Obligations {
            levy,
            appropriation: administrative || basis == HomeRule || corporate && (budget || basis == PublicEnterprise),
            supplies: matches!(basis, Dependency | HomeRule | Military),
            military_service: basis == Military || basis == Dependency && delegated,
            guarantee: matches!(basis, PublicEnterprise | Military | Administration)
                || matches!(basis, Subsidiary | Branch) && budget,
            protection: matches!(basis, Dependency | HomeRule),
        };
        Some(Affiliation {
            terms,
            obligations,
            control: link.control,
            willingness: link.willingness,
            intervention_day: link.intervention_day,
        })
    }

    pub fn can_direct(&self, right: SuperiorRight) -> bool {
        self.status == Status::Active && self.affiliation().is_some_and(|a| a.can_direct(right))
    }

    pub fn commanded_by(&self) -> Option<&OrgId> {
        self.parent().filter(|_| self.can_direct(SuperiorRight::Command))
    }

    /// Collecting a levy or issuing emergency relief gives no standing
    /// mandate to start or suspend work in the child's operating budget.
    pub fn operating_budget_superior(&self) -> Option<&OrgId> {
        self.commanded_by().filter(|_| self.can_direct(SuperiorRight::Finance))
    }

    pub fn ended_affiliation(&self) -> Option<AffiliationAction> {
        match self.ended_affiliation.as_deref()? {
            EndedAffiliation::Legacy(reason) | EndedAffiliation::Recorded { reason, .. } => Some(*reason),
        }
    }

    /// Historical evidence only. A former sponsor has no authority over the unit.
    pub(crate) fn former_military_parent(&self) -> Option<&OrgId> {
        match self.ended_affiliation.as_deref()? {
            EndedAffiliation::Recorded { previous, .. } if self.kind == Kind::MilitaryUnit
                && previous.basis == AffiliationBasis::Military => Some(&previous.parent),
            _ => None,
        }
    }

    pub fn supplied_by_parent(&self) -> bool {
        self.affiliation().is_some_and(|a| a.obligations.supplies && a.control.get() > 0)
    }

    pub(crate) fn affiliation_pressure(&self) -> u8 {
        if self.paralyzed.is_some() || self.status != Status::Active { return 100; }
        // Each faction speaks for its actual share. A majority mobilized at
        // either review threshold still reaches it even if the rest is quiet.
        let (mut weighted, mut high, mut extreme) = (0u16, 0u8, 0u8);
        for (i, f) in self.factions.iter().enumerate() {
            let movement = self.demand(i).map_or(0, |d| d.progress.get());
            let pressure = movement.max(f.discontent.get());
            weighted += u16::from(f.control.get()) * u16::from(pressure);
            if pressure >= 60 { high += f.control.get(); }
            if pressure >= 90 { extreme += f.control.get(); }
        }
        let majority = if extreme > 50 { 90 } else if high > 50 { 60 } else { 0 };
        ((weighted / 100) as u8).max(majority)
    }
}

impl Organizations {
    pub(crate) fn reporting_row(&self, id: &str) -> Option<&Org> {
        self.rows.get(id).filter(|o| o.status() != Status::Closed)
    }

    pub(super) fn restore_legacy_affiliations(&mut self) -> io::Result<()> {
        let legacy: Vec<_> = self.rows.iter().filter_map(|(key, row)| {
            let Owner::Parent { org, control } = &row.owner else { return None };
            Some((key.clone(), org.clone(), *control))
        }).collect();
        for (key, parent, control) in legacy {
            let target = &self.rows[&key];
            if self.affiliation_day.is_some() || target.affiliation.is_some() || control.get() > 100 {
                return Err(invalid("conflicting organization reporting lines"));
            }
            let superior = self.live(&parent)?;
            let basis = target.founding_basis(superior.kind);
            let link = ReportingLink::new(superior, basis, control);
            let row = self.rows.get_mut(&key).unwrap();
            row.owner = if basis == AffiliationBasis::Subsidiary {
                Owner::Organization(parent)
            } else { Owner::Independent };
            row.affiliation = Some(link);
        }
        Ok(())
    }

    pub(crate) fn check_affiliation_link(&self, child: &OrgId, parent: &OrgId) -> io::Result<()> {
        let row = self.live(child)?;
        if row.parent().is_some() || row.kind == Kind::CentralGovernment
            || row.status != Status::Active || self.live(parent)?.status != Status::Active {
            return Err(invalid("已有直属上级、主体停业或不得建立上级"));
        }
        self.check_link(child, parent)
    }

    pub(crate) fn attach_affiliation(&mut self, child: &OrgId, parent: &OrgId,
        basis: AffiliationBasis, control: Percent) -> io::Result<()> {
        self.check_affiliation_link(child, parent)?;
        let mut link = ReportingLink::new(self.live(parent)?, basis, control);
        let row = self.row(child);
        if let Some(EndedAffiliation::Recorded { previous, .. }) = row.ended_affiliation.as_deref() {
            if previous.parent == *parent && previous.basis == basis {
                // A renewed legal mandate cannot restore lost practical power
                // or create an extra intervention. New opposition still counts.
                link.control = Percent(control.get().min(previous.control.get()));
                link.intervention_day = previous.intervention_day;
            }
        }
        row.replace_mandate(Some(link));
        if basis == AffiliationBasis::Military { row.treasury = Some(parent.clone()); }
        Ok(())
    }

    pub(crate) fn detach_affiliation(&mut self, child: &OrgId) {
        let row = self.row(child);
        row.replace_mandate(None);
        // Military appropriations are an obligation of command. Civil title
        // stays with the original treasury or shareholder after a withdrawal.
        if row.kind == Kind::MilitaryUnit { row.treasury = None; }
    }

    pub(crate) fn end_affiliation(&mut self, child: &OrgId, reason: AffiliationAction) {
        let previous = self.row(child).affiliation.take().expect("validated reporting line");
        self.detach_affiliation(child);
        self.row(child).ended_affiliation = Some(Box::new(EndedAffiliation::Recorded {
            reason, previous: *previous,
        }));
    }

    /// An external sale replaces any old mandate. Its single authoritative
    /// title is in the equity book, including for a public buyer.
    pub(crate) fn retire_proprietor(&mut self, id: &OrgId, day: i64) {
        let row = self.row(id);
        row.owner = Owner::Independent;
        row.replace_mandate(None);
        if row.treasury.is_some() { self.change_treasury(id, None); }
        self.vacate_acquired_office(id, day);
    }

    pub(crate) fn mark_intervention(&mut self, child: &OrgId, day: i64) {
        self.row(child).affiliation.as_mut().unwrap().intervention_day = Some(day);
    }

    pub(crate) fn review_affiliation(&mut self, child: &OrgId, pressure: u8) -> io::Result<()> {
        let row = self.live(child)?;
        let parent = self.live(row.parent().ok_or_else(|| invalid("missing superior"))?)?;
        let preference = parent.intervention_preference();
        let pressure = pressure.max(row.affiliation_pressure());
        let incapacitated = parent.status != Status::Active || parent.efficiency_bp() == 0;
        let link = self.row(child).affiliation.as_mut().unwrap();
        link.willingness = preference;
        // Persistent noncompliance erodes actual reach, never the legal tie.
        // Recovery is gradual and requires functioning institutions on both sides.
        let next = if incapacitated || pressure >= 90 {
            link.control.get().saturating_sub(10)
        } else if pressure >= 60 {
            link.control.get().saturating_sub(3)
        } else if pressure < 30 {
            link.control.get().saturating_add(1).min(100)
        } else { link.control.get() };
        link.control = Percent(next);
        Ok(())
    }

    pub(crate) fn validate_affiliation_rows(&self, day: i64) -> io::Result<()> {
        if self.affiliation_day.is_none_or(|last| !(0..=day).contains(&last)) {
            return Err(invalid("invalid affiliation review date"));
        }
        for row in self.rows.values() {
            if row.ended_affiliation().is_some_and(|why| row.parent().is_some() ||
                why == AffiliationAction::Establish || why.is_intervention()) {
                return Err(invalid("invalid former affiliation"));
            }
            if let Some(EndedAffiliation::Recorded { previous, .. }) = row.ended_affiliation.as_deref() {
                if &previous.parent == row.id() || !self.rows.contains_key(previous.parent.as_str())
                    || previous.control.get() > 100 || previous.willingness.get() > 100
                    || previous.intervention_day.is_some_and(|d| !(0..=day).contains(&d)) {
                    return Err(invalid("invalid former reporting line"));
                }
            }
            if let Owner::Organization(owner) = row.owner() {
                let mut cursor = self.live(owner)?;
                let mut depth = 1;
                loop {
                    if cursor.id() == row.id() || depth > self.rows.len() {
                        return Err(invalid("cyclic organization ownership"));
                    }
                    let Owner::Organization(next) = cursor.owner() else { break };
                    cursor = self.live(next)?;
                    depth += 1;
                }
            }
            let Some(link) = row.affiliation.as_ref() else { continue };
            let parent = self.live(&link.parent)?;
            let legal = match link.basis {
                AffiliationBasis::Dependency | AffiliationBasis::HomeRule =>
                    row.kind == Kind::Department && parent.kind == Kind::CentralGovernment,
                AffiliationBasis::Branch => row.kind == Kind::Enterprise && parent.kind == Kind::Enterprise,
                AffiliationBasis::PublicEnterprise if parent.kind == Kind::Department =>
                    row.kind == Kind::Enterprise,
                basis => basis == row.founding_basis(parent.kind),
            };
            if !legal || row.status == Status::Closed || link.control.get() > 100
                || link.willingness.get() > 100
                || link.intervention_day.is_some_and(|d| !(0..=day).contains(&d)) {
                return Err(invalid("invalid organization affiliation"));
            }
            self.validate_hierarchy(row.id())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insert(book: &mut Organizations, id: &str, kind: Kind, parent: Option<&OrgId>) -> OrgId {
        let key = OrgId::new(id).unwrap();
        let charter = Charter {
            power: Power::Command,
            succession: Succession::Appointment,
            distribution: Distribution::Budget { law: None },
            openness: Percent(100),
        };
        let org = Org::new(Holdings::Organization(key.clone()), kind, charter, opening_factions()).unwrap();
        book.insert(org, parent.map(|p| (p, Percent(100)))).unwrap();
        key
    }

    #[test]
    fn control_can_collapse_without_a_change_of_title_or_law() {
        let mut book = Organizations::default();
        let govt = insert(&mut book, "organization:state", Kind::CentralGovernment, None);
        let unit = insert(&mut book, "army:guards", Kind::MilitaryUnit, Some(&govt));
        let firm = insert(&mut book, "organization:mill", Kind::Enterprise, Some(&govt));
        book.set_control(&unit, &[Percent(80), Percent(20)]).unwrap();
        book.advance(&unit, 1, DemandKind::Treatment, Percent(100)).unwrap();
        assert_eq!(book.live(&unit).unwrap().affiliation_pressure(), 20);
        book.review_affiliation(&unit, 0).unwrap();
        assert_eq!(book.live(&unit).unwrap().affiliation().unwrap().control.get(), 100);
        book.set_control(&unit, &[Percent(49), Percent(51)]).unwrap();
        assert_eq!(book.live(&unit).unwrap().affiliation_pressure(), 90);
        book.resolve(&unit, 1).unwrap();
        book.set_control(&unit, &[Percent(50), Percent(50)]).unwrap();
        assert!(book.check_affiliation_link(&unit, &firm).is_err());
        assert!(book.check_affiliation_link(&govt, &firm).is_err());
        assert_eq!(book.live(&unit).unwrap().operating_budget_superior(), Some(&govt));
        for _ in 0..6 { book.review_affiliation(&unit, 100).unwrap(); }
        let row = book.live(&unit).unwrap();
        let link = row.affiliation().unwrap();
        assert!(link.terms.grants(SuperiorRight::Command));
        assert_eq!(row.commanded_by(), None);
        assert!(row.can_direct(SuperiorRight::Finance));
        assert!(row.can_direct(SuperiorRight::Intervention));
        assert_eq!(row.operating_budget_superior(), None);
        assert_eq!(link.remittable(101), 40);
        for _ in 0..4 { book.review_affiliation(&unit, 100).unwrap(); }
        let row = book.live(&unit).unwrap();
        assert_eq!(row.parent(), Some(&govt));
        assert_eq!(row.affiliation().unwrap().remittable(101), 0);
        assert!(row.affiliation().unwrap().obligations.appropriation);
        assert!(!row.supplied_by_parent());
        assert!(book.live(&firm).unwrap().can_direct(SuperiorRight::Property));
        book.amend(&firm, Amendment::Power(Power::Members)).unwrap();
        let link = book.live(&firm).unwrap().affiliation().unwrap();
        assert!(!link.terms.grants(SuperiorRight::Property));
        assert!(link.terms.voluntary_exit);
        book.end_affiliation(&firm, AffiliationAction::Withdraw);
        assert_eq!(book.live(&firm).unwrap().treasury(), Some(&govt));
        assert_eq!(book.live(&firm).unwrap().parent(), None);
    }

    #[test]
    fn legacy_parent_is_migrated_once_and_duplicate_or_cyclic_links_fail() {
        let mut book = Organizations::default();
        let group = insert(&mut book, "organization:group", Kind::Enterprise, None);
        let firm = insert(&mut book, "organization:mill", Kind::Enterprise, None);
        book.row(&firm).owner = Owner::Parent { org: group.clone(), control: Percent(43) };
        book.restore_legacy_affiliations().unwrap();
        book.affiliation_day = Some(0);
        book.validate_affiliation_rows(0).unwrap();
        assert_eq!(book.live(&firm).unwrap().affiliation().unwrap().control.get(), 43);
        assert!(book.check_affiliation_link(&group, &firm).is_err());
        book.row(&firm).owner = Owner::Parent { org: group.clone(), control: Percent(90) };
        assert!(book.restore_legacy_affiliations().is_err());
        book.row(&firm).owner = Owner::Organization(group.clone());
        book.mark_intervention(&firm, 0);
        book.end_affiliation(&firm, AffiliationAction::Release);
        assert_eq!(book.live(&firm).unwrap().owner(), &Owner::Organization(group.clone()));
        let mut saved = serde_json::to_value(book.live(&firm).unwrap()).unwrap();
        *book.row(&firm) = serde_json::from_value(saved.clone()).unwrap();
        book.validate_affiliation_rows(0).unwrap();
        book.attach_affiliation(&firm, &group, AffiliationBasis::Subsidiary, Percent(100)).unwrap();
        let renewed = book.live(&firm).unwrap().affiliation().unwrap();
        assert_eq!(renewed.control, Percent(43));
        assert_eq!(renewed.intervention_day, Some(0));
        saved["ended_affiliation"] = serde_json::Value::String("Release".into());
        *book.row(&firm) = serde_json::from_value(saved).unwrap();
        book.validate_affiliation_rows(0).unwrap();
        assert_eq!(book.live(&firm).unwrap().ended_affiliation(), Some(AffiliationAction::Release));
    }
}
