//! Read-only population dispositions for organization decisions.
use crate::formal_population::ethos::Bp;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OrganizationSocialSignals {
    civic_organization: Bp,
    civic_mobilization: Bp,
    precautionary_saving: Bp,
    mobility: Bp,
}

impl OrganizationSocialSignals {
    pub(crate) const fn new(
        civic_organization: Bp, civic_mobilization: Bp, precautionary_saving: Bp, mobility: Bp,
    ) -> Self {
        Self { civic_organization, civic_mobilization, precautionary_saving, mobility }
    }

    pub const fn civic_organization(self) -> Bp { self.civic_organization }
    pub const fn civic_mobilization(self) -> Bp { self.civic_mobilization }
    pub const fn precautionary_saving(self) -> Bp { self.precautionary_saving }
    pub const fn mobility(self) -> Bp { self.mobility }
}
