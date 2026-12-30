//! Unified authorization checks for organization governance boundaries.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Actor<'a> {
    Player(&'a str),
    Person(&'a str),
    Mandate(OperatingMandate<'a>),
}

/// A currently verified formal operating appointment, scoped to the organization.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OperatingMandate<'a> {
    pub(crate) person: &'a str,
    pub(crate) organization: &'a OrgId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrgAction {
    Operate,
    ManageStandingRoute,
    BorrowOrTransferAsset,
    WithdrawToPersonal,
    AppointOrDismissExecutive,
    ManageChildBudgetOrSale,
    ManageChildBudget,
    DisposeChildProperty,
    CommandChild,
    InterveneInChild,
    AmendChildCharter,
    FactionActivity,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionDeny {
    OrganizationClosed,
    OrganizationFrozen,
    NotAuthorized,
    OppositionCannotOperate,
    CrossLayerMicroManagementForbidden,
    CharterForbidsPersonalWithdrawal,
    SuccessionForbidsManualDismissal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionDecision {
    Allowed,
    TriggersShowdown,
    Denied(PermissionDeny),
}

fn occupies_seat(actor: Actor<'_>, leader: Option<&Leader>) -> bool {
    match (actor, leader) {
        (Actor::Player(_), Some(Leader::Player)) => true,
        (Actor::Player(id) | Actor::Person(id), Some(Leader::Historical { person, .. })) => {
            !id.is_empty() && person == id
        }
        _ => false,
    }
}

fn is_personal_owner(actor: Actor<'_>, owner: &Owner) -> bool {
    matches!(
        (actor, owner),
        (Actor::Player(id) | Actor::Person(id), Owner::Person(pid)) if !id.is_empty() && pid == id
    )
}

fn is_opposition_leader(actor: Actor<'_>, org: &Org) -> bool {
    org.factions()
        .iter()
        .enumerate()
        .any(|(slot, _)| slot != org.ruling_faction() && occupies_seat(actor, org.leader(slot)))
}

/// Only sole proprietorships, patrimonial command lines, or sovereign-free
/// command budgets allow direct withdrawals from an organization account into
/// a personal wallet. Equity, parliamentary/budgeted, and public entities must
/// keep corporate and personal cash strictly separated.
pub fn allows_direct_personal_withdrawal(org: &Org) -> bool {
    if matches!(org.owner(), Owner::Person(_)) && org.parent().is_none() {
        return true;
    }
    if org.parent().is_some() || org.treasury().is_some() || !matches!(org.owner(), Owner::Independent) {
        return false;
    }
    let charter = org.charter();
    match (charter.power, charter.succession, charter.distribution) {
        (Power::Command, Succession::Inheritance, _) => true,
        (Power::Command, Succession::Appointment, Distribution::Budget { law: None })
            if matches!(org.owner(), Owner::Independent) =>
        {
            true
        }
        _ => false,
    }
}

impl Organizations {
    fn is_executive(&self, actor: Actor<'_>, org: &Org) -> bool {
        if self.office_registered(org.id()) {
            return matches!(actor, Actor::Player(person) | Actor::Person(person)
                if self.office_held_by(org.id(), person) && self.office_control(org.id()) > 0);
        }
        occupies_seat(actor, org.executive())
    }

    fn is_direct_parent_executive(&self, actor: Actor<'_>, org: &Org) -> bool {
        org.parent()
            .and_then(|parent| self.live(parent).ok())
            .is_some_and(|parent| parent.status() == Status::Active && self.is_executive(actor, parent))
    }

    fn is_higher_ancestor_executive(&self, actor: Actor<'_>, org: &Org) -> bool {
        let mut parent = org.parent().and_then(|id| self.live(id).ok());
        let mut steps = 0u8;
        while let Some(current) = parent {
            if steps > 0 && self.is_executive(actor, current) {
                return true;
            }
            steps = steps.saturating_add(1);
            if steps > MAX_HIERARCHY_DEPTH {
                break;
            }
            parent = current.parent().and_then(|id| self.live(id).ok());
        }
        false
    }

    /// Evaluates the five Phase 1 governance boundaries against the authoritative
    /// organization tree without mutating state or reading shadow registries.
    pub fn can_act_for(
        &self,
        actor: Actor<'_>,
        org_id: &OrgId,
        action: OrgAction,
    ) -> io::Result<PermissionDecision> {
        let org = self.get(org_id)?;
        if org.status() == Status::Closed {
            return Ok(PermissionDecision::Denied(PermissionDeny::OrganizationClosed));
        }

        let frozen = matches!(
            org.status(),
            Status::Reorganizing { .. } | Status::Listed { .. }
        ) || org.paralyzed.is_some();
        let delegated = matches!(actor, Actor::Mandate(m) if !m.person.is_empty()
            && m.organization == org_id && (!self.office_registered(org_id) || self.office_control(org_id) > 0)
            && matches!(action,
                OrgAction::Operate | OrgAction::ManageStandingRoute | OrgAction::BorrowOrTransferAsset));
        // The scoped mandate cannot confer a succession, withdrawal or parent right.
        let exec = self.is_executive(actor, org) || delegated;
        let opposition = is_opposition_leader(actor, org);
        let direct_parent_exec = self.is_direct_parent_executive(actor, org);
        let higher_ancestor_exec = self.is_higher_ancestor_executive(actor, org);

        match action {
            OrgAction::FactionActivity => {
                if exec || opposition {
                    Ok(PermissionDecision::Allowed)
                } else {
                    Ok(PermissionDecision::Denied(PermissionDeny::NotAuthorized))
                }
            }
            OrgAction::AppointOrDismissExecutive => {
                if org.charter().succession != Succession::Appointment {
                    Ok(PermissionDecision::Denied(PermissionDeny::SuccessionForbidsManualDismissal))
                } else if is_personal_owner(actor, org.owner())
                    || org.parent().is_none() && matches!(org.owner(), Owner::Independent)
                        && org.charter().power == Power::Command && exec
                    || direct_parent_exec && org.can_direct(SuperiorRight::Personnel) {
                    Ok(PermissionDecision::Allowed)
                } else if direct_parent_exec && org.affiliation().is_some_and(|a|
                    a.terms.grants(SuperiorRight::Personnel) && a.control.get() > 0) {
                    Ok(PermissionDecision::TriggersShowdown)
                } else if higher_ancestor_exec {
                    Ok(PermissionDecision::Denied(PermissionDeny::CrossLayerMicroManagementForbidden))
                } else {
                    Ok(PermissionDecision::Denied(PermissionDeny::NotAuthorized))
                }
            }
            OrgAction::ManageChildBudgetOrSale | OrgAction::ManageChildBudget
            | OrgAction::DisposeChildProperty | OrgAction::CommandChild
            | OrgAction::InterveneInChild | OrgAction::AmendChildCharter => {
                use SuperiorRight::*;
                let permitted = match action {
                    OrgAction::ManageChildBudgetOrSale => org.can_direct(Finance) && org.can_direct(Property),
                    OrgAction::ManageChildBudget => org.can_direct(Finance),
                    OrgAction::DisposeChildProperty => org.can_direct(Property),
                    OrgAction::CommandChild => org.can_direct(Command),
                    OrgAction::InterveneInChild => org.can_direct(Intervention) && org.affiliation_pressure() >= 60,
                    OrgAction::AmendChildCharter => org.can_direct(Charter),
                    _ => false,
                };
                if direct_parent_exec && permitted {
                    Ok(PermissionDecision::Allowed)
                } else if higher_ancestor_exec {
                    Ok(PermissionDecision::Denied(
                        PermissionDeny::CrossLayerMicroManagementForbidden,
                    ))
                } else if opposition {
                    Ok(PermissionDecision::Denied(
                        PermissionDeny::OppositionCannotOperate,
                    ))
                } else {
                    Ok(PermissionDecision::Denied(PermissionDeny::NotAuthorized))
                }
            }
            OrgAction::Operate
            | OrgAction::ManageStandingRoute
            | OrgAction::BorrowOrTransferAsset
            | OrgAction::WithdrawToPersonal => {
                if frozen
                    && matches!(
                        action,
                        OrgAction::ManageStandingRoute
                            | OrgAction::BorrowOrTransferAsset
                            | OrgAction::WithdrawToPersonal
                    )
                {
                    return Ok(PermissionDecision::Denied(PermissionDeny::OrganizationFrozen));
                }
                if exec {
                    if action == OrgAction::WithdrawToPersonal
                        && !allows_direct_personal_withdrawal(org)
                    {
                        Ok(PermissionDecision::Denied(
                            PermissionDeny::CharterForbidsPersonalWithdrawal,
                        ))
                    } else {
                        Ok(PermissionDecision::Allowed)
                    }
                } else if direct_parent_exec || higher_ancestor_exec {
                    Ok(PermissionDecision::Denied(
                        PermissionDeny::CrossLayerMicroManagementForbidden,
                    ))
                } else if opposition {
                    Ok(PermissionDecision::Denied(
                        PermissionDeny::OppositionCannotOperate,
                    ))
                } else {
                    Ok(PermissionDecision::Denied(PermissionDeny::NotAuthorized))
                }
            }
        }
    }
}
