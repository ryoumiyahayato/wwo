//! Constitutional offices, competing governments and the player's political succession.
use serde::{Deserialize, Serialize};

#[path = "formal_regime/governance.rs"]
pub mod governance;
#[path = "formal_regime/conflict.rs"]
pub mod conflict;
#[path = "formal_regime/succession.rs"]
pub mod succession;

#[path = "formal_regime/district_policy.rs"]
mod district_policy;
pub use district_policy::{DistrictOrder, DistrictAction, DistrictDecision};
pub use governance::*;
pub use conflict::*;
pub use succession::*;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegimeState {
    #[serde(default, skip_serializing_if = "district_policy::DistrictPolicy::is_empty")]
    pub(super) district_policy: district_policy::DistrictPolicy,
    pub(super) governance: governance::Governance,
    pub(super) conflict: conflict::ConflictBook,
    pub(super) succession: succession::SuccessionBook,
}
