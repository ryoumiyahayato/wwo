//! Transparent `OrgId` compatibility bridge for `StandingRoute` ownership.
//! Keeps `created_by` strictly as an audit field rather than a restore liveness requirement.
use super::*;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct StandingRouteOwner(OrgId);

impl StandingRouteOwner {
    pub fn from_org_id(org_id: OrgId) -> Self {
        Self(org_id)
    }

    pub fn from_legacy_string(raw: impl Into<String>) -> io::Result<Self> {
        Ok(Self(OrgId::new(raw)?))
    }

    pub fn org_id(&self) -> &OrgId {
        &self.0
    }

    pub fn into_org_id(self) -> OrgId {
        self.0
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandingRouteAudit {
    pub owner: StandingRouteOwner,
    /// Audit record of the initial creator; never checked for liveness on restore.
    pub created_by: String,
}

/// Validates standing route ownership strictly against the live organization registry.
pub fn validate_standing_route_owner(
    orgs: &Organizations,
    owner: &StandingRouteOwner,
) -> io::Result<()> {
    orgs.live(owner.org_id()).map(|_| ())
}

/// Evaluates standing route authority solely through `Organizations::can_act_for`.
pub fn can_manage_standing_route(
    orgs: &Organizations,
    actor: Actor<'_>,
    owner: &StandingRouteOwner,
) -> io::Result<PermissionDecision> {
    orgs.can_act_for(actor, owner.org_id(), OrgAction::ManageStandingRoute)
}
