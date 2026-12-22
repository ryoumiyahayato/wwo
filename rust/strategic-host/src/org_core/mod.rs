//! Independent organization rules. The world supplies registered identities,
//! the ledger, elapsed game minutes, stock and leadership candidates on demand.
use crate::{
    formal_bootstrap::market_party::{MarketFirm, OrgId},
    formal_ledger::Ledger,
    formal_save::invalid,
};
use std::{collections::BTreeMap, io};

mod charter;
mod demands;
pub mod ethos_bridge;
mod finance;
mod leaders;
mod permissions;
mod standing_route;
pub use charter::*;
pub use demands::*;
pub use ethos_bridge::*;
pub use finance::*;
pub use leaders::*;
pub use permissions::*;
pub use standing_route::*;

pub const MAX_HIERARCHY_DEPTH: u8 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Percent(u8);

impl Percent {
    pub fn new(value: u8) -> io::Result<Self> {
        if value > 100 {
            return Err(invalid("percentage above 100"));
        }
        Ok(Self(value))
    }
    pub fn get(self) -> u8 {
        self.0
    }
}

/// Population occupations and county/town/village units have no organization kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    CentralGovernment,
    ProvincialGovernment,
    Party,
    Department,
    Enterprise,
    Bank,
    Guild,
    MilitaryUnit,
    TaxOffice,
    Exchange,
}

impl Kind {
    pub fn is_government(self) -> bool {
        matches!(self, Self::CentralGovernment | Self::ProvincialGovernment)
    }

    fn government(self) -> bool {
        self.is_government()
    }
}

/// Legacy save-restore ledger aliases isolated inside `Holdings`.
/// Business modules must not construct prefixed account strings directly.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum LegacyAccountPrefix {
    PrivateBank,
    MilitaryFund,
    OrganizationFund,
}

impl LegacyAccountPrefix {
    fn ledger_owner(self, org: &OrgId) -> String {
        match self {
            Self::PrivateBank => format!("firm:private_bank:{}", org.as_str()),
            Self::MilitaryFund => format!("firm:military:{}", org.as_str()),
            Self::OrganizationFund => format!("firm:organization_fund:{}", org.as_str()),
        }
    }

    fn matches_account_id(self, org: &OrgId, owner: &str, account_id: &str) -> bool {
        match self {
            Self::PrivateBank => account_id.starts_with("account:"),
            Self::MilitaryFund => account_id == format!("account:{owner}"),
            Self::OrganizationFund => account_id == format!("account:organization_fund:{}", org.as_str()),
        }
    }
}

/// The identity doubles as the asset reference. Only registered firms and
/// legacy restore aliases carry non-standard ledger keys. Controlled districts
/// (`AdminId`) belong exclusively to `admin_state` jurisdiction and must never
/// be placed in `Holdings`. No inventories, personal records or balances here.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Holdings {
    Organization(OrgId),
    Firm(MarketFirm),
    LegacyAlias { org: OrgId, prefix: LegacyAccountPrefix },
}

impl Holdings {
    pub fn legacy_alias(org: OrgId, prefix: LegacyAccountPrefix) -> Self {
        Self::LegacyAlias { org, prefix }
    }

    pub fn id(&self) -> &OrgId {
        match self {
            Self::Organization(id) => id,
            Self::Firm(f) => f.organization(),
            Self::LegacyAlias { org, .. } => org,
        }
    }

    pub(crate) fn resolve_account<'a>(
        &self,
        kind: Kind,
        ledger: &'a Ledger,
    ) -> io::Result<crate::formal_ledger::Balance<'a>> {
        match self {
            Self::Organization(id) => {
                if let Some(balance) = ledger.org_account(id) {
                    return Ok(balance);
                }
                if kind == Kind::MilitaryUnit {
                    let owner = LegacyAccountPrefix::MilitaryFund.ledger_owner(id);
                    if let Some(balance) = ledger
                        .default_account(&owner)
                        .filter(|a| LegacyAccountPrefix::MilitaryFund.matches_account_id(id, &owner, a.account_id))
                    {
                        return Ok(balance);
                    }
                }
                ledger
                    .default_account(id.as_str())
                    .ok_or_else(|| invalid("unresolved organization account"))
            }
            Self::Firm(f) => ledger
                .default_account(f.firm.as_str())
                .filter(|a| a.account_id == f.account.as_str())
                .ok_or_else(|| invalid("unresolved organization account")),
            Self::LegacyAlias { org, prefix } => {
                let owner = prefix.ledger_owner(org);
                ledger
                    .default_account(&owner)
                    .filter(|a| prefix.matches_account_id(org, &owner, a.account_id))
                    .ok_or_else(|| invalid("unresolved organization account"))
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Owner {
    Independent,
    Parent { org: OrgId, control: Percent },
    Person(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Faction {
    pub control: Percent,
    pub discontent: Percent,
    pub traits: Traits,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Org {
    holdings: Holdings,
    kind: Kind,
    owner: Owner,
    // Retain the public owner even if the reporting link breaks.
    treasury: Option<OrgId>,
    status: Status,
    charter: Charter,
    factions: Vec<Faction>,
    demands: [Option<Demand>; 4],
    ruling: usize,
    paralyzed: Option<usize>,
    seats: Option<Box<Seats>>,
}

impl Org {
    pub fn new(
        holdings: Holdings,
        kind: Kind,
        charter: Charter,
        factions: Vec<Faction>,
    ) -> io::Result<Self> {
        let id = holdings.id();
        if id.as_str().trim().is_empty()
            || id.as_str().starts_with("person:")
            || (kind.government() && matches!(holdings, Holdings::Firm(_)))
        {
            return Err(invalid("invalid organization identity"));
        }
        if !(2..=4).contains(&factions.len())
            || factions.iter().map(|f| u16::from(f.control.0)).sum::<u16>() != 100
        {
            return Err(invalid(
                "expected 2..4 factions controlling exactly 100 percent",
            ));
        }
        charter.validate(kind)?;
        Ok(Self {
            treasury: kind.government().then(|| id.clone()),
            holdings,
            kind,
            owner: Owner::Independent,
            status: Status::Active,
            charter,
            factions,
            demands: [None; 4],
            ruling: 0,
            paralyzed: None,
            seats: None,
        })
    }

    pub fn id(&self) -> &OrgId {
        self.holdings.id()
    }
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn owner(&self) -> &Owner {
        &self.owner
    }
    pub fn status(&self) -> Status {
        self.status
    }
    pub fn treasury(&self) -> Option<&OrgId> {
        self.treasury.as_ref()
    }
    pub fn with_treasury(mut self, gov: Option<OrgId>) -> io::Result<Self> {
        if self.kind.government() && gov.as_ref() != Some(self.id()) {
            return Err(invalid("government must reference its own treasury"));
        }
        if gov.as_ref().is_some_and(|id| id.as_str().trim().is_empty() || id.as_str().starts_with("person:")) {
            return Err(invalid("invalid treasury organization"));
        }
        self.treasury = gov;
        Ok(self)
    }
    pub fn account_balance<'a>(
        &self,
        ledger: &'a Ledger,
    ) -> io::Result<crate::formal_ledger::Balance<'a>> {
        self.holdings.resolve_account(self.kind, ledger)
    }
    pub fn factions(&self) -> &[Faction] {
        &self.factions
    }
    pub fn ruling_faction(&self) -> usize {
        self.ruling
    }
    pub fn parent(&self) -> Option<&OrgId> {
        match &self.owner {
            Owner::Parent { org, .. } => Some(org),
            _ => None,
        }
    }
    /// Slot zero of a government always represents its local residents,
    /// independently of which faction controls the executive.
    pub fn resident_faction(&self) -> Option<&Faction> {
        self.kind
            .government()
            .then(|| self.factions.first())
            .flatten()
    }
    fn set_discontent(&mut self, slot: usize, value: Percent) -> io::Result<()> {
        self.factions
            .get_mut(slot)
            .ok_or_else(|| invalid("unknown faction"))?
            .discontent = value;
        Ok(())
    }
    fn set_control(&mut self, shares: &[Percent]) -> io::Result<()> {
        if self.factions.len() != shares.len()
            || shares.iter().map(|p| u16::from(p.0)).sum::<u16>() != 100
        {
            return Err(invalid("invalid faction shares"));
        }
        for (f, p) in self.factions.iter_mut().zip(shares) {
            f.control = *p;
        }
        Ok(())
    }
    fn set_parent_control(&mut self, value: Percent) -> io::Result<()> {
        let Owner::Parent { control, .. } = &mut self.owner else {
            return Err(invalid("no parent"));
        };
        *control = value;
        Ok(())
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Organizations {
    serial: u64,
    rows: BTreeMap<String, Org>,
}

impl Organizations {
    pub fn get(&self, id: &OrgId) -> io::Result<&Org> {
        self.rows
            .get(id.as_str())
            .ok_or_else(|| invalid("unknown organization"))
    }

    pub fn live(&self, id: &OrgId) -> io::Result<&Org> {
        self.get(id).and_then(|o| {
            if o.status == Status::Closed {
                Err(invalid("organization closed"))
            } else {
                Ok(o)
            }
        })
    }

    pub fn depth(&self, id: &OrgId) -> io::Result<u8> {
        let mut depth = 1;
        let mut row = self.live(id)?;
        while let Some(parent) = row.parent() {
            row = self.live(parent)?;
            depth += 1;
        }
        Ok(depth)
    }

    fn children<'a>(&'a self, id: &'a OrgId) -> impl Iterator<Item = &'a Org> {
        self.rows
            .values()
            .filter(move |row| row.parent() == Some(id))
    }

    fn height(&self, id: &OrgId) -> u8 {
        1 + self
            .children(id)
            .map(|o| self.height(o.id()))
            .max()
            .unwrap_or(0)
    }

    pub fn validate_hierarchy(&self, id: &OrgId) -> io::Result<u8> {
        let mut depth = 0u8;
        let mut seen = std::collections::BTreeSet::new();
        let mut cursor = Some(id);
        while let Some(current) = cursor {
            if !seen.insert(current.as_str()) {
                return Err(invalid("organization cycle"));
            }
            depth += 1;
            if depth > MAX_HIERARCHY_DEPTH {
                return Err(invalid("organization depth exceeds three"));
            }
            cursor = self.live(current)?.parent();
        }
        Ok(depth)
    }

    pub fn set_treasury(&mut self, id: &OrgId, gov: Option<&OrgId>) -> io::Result<()> {
        let kind = self.live(id)?.kind;
        if kind.government() && gov != Some(id) {
            return Err(invalid("government must reference its own treasury"));
        }
        if let Some(treasury) = gov {
            if !kind.government() && self.live(treasury)?.kind != Kind::CentralGovernment {
                return Err(invalid("treasury must be a live central government"));
            }
        }
        self.change_treasury(id, gov);
        Ok(())
    }

    fn check_link(&self, child: &OrgId, parent: &OrgId) -> io::Result<()> {
        let mut ancestor = Some(parent);
        while let Some(id) = ancestor {
            if id == child {
                return Err(invalid("organization cycle"));
            }
            ancestor = self.live(id)?.parent();
        }
        if self.depth(parent)? + self.height(child) > MAX_HIERARCHY_DEPTH {
            return Err(invalid("organization depth exceeds three"));
        }
        Ok(())
    }

    pub fn insert(&mut self, mut org: Org, parent: Option<(&OrgId, Percent)>) -> io::Result<()> {
        if self.rows.contains_key(org.id().as_str()) {
            return Err(invalid("duplicate organization"));
        }
        if org.kind == Kind::ProvincialGovernment
            && !matches!(parent, Some((id, _)) if self.live(id)?.kind == Kind::CentralGovernment)
        {
            return Err(invalid("province requires a central government"));
        }
        if let Some((id, control)) = parent {
            if org.kind == Kind::CentralGovernment {
                return Err(invalid("central government must be a root"));
            }
            if self.depth(id)? >= MAX_HIERARCHY_DEPTH {
                return Err(invalid("organization depth exceeds three"));
            }
            org.owner = Owner::Parent {
                org: id.clone(),
                control,
            };
            if !org.kind.government() {
                org.treasury = self.live(id)?.treasury.clone();
            }
        }
        self.rows.insert(org.id().as_str().to_owned(), org);
        Ok(())
    }

    // No &mut Org escapes the registry: replacing an entire row could bypass
    // identity, parent, depth and public ownership checks.
    fn row(&mut self, id: &OrgId) -> &mut Org {
        self.rows.get_mut(id.as_str()).unwrap()
    }

    pub fn amend(&mut self, id: &OrgId, change: Amendment) -> io::Result<()> {
        let o = self.live(id)?;
        let next = o.charter.amended(o.kind, change)?;
        self.row(id).charter = next;
        Ok(())
    }
    pub fn set_control(&mut self, id: &OrgId, shares: &[Percent]) -> io::Result<()> {
        self.live(id)?;
        self.row(id).set_control(shares)
    }
    pub fn set_discontent(&mut self, id: &OrgId, slot: usize, value: Percent) -> io::Result<()> {
        self.live(id)?;
        self.row(id).set_discontent(slot, value)
    }
    /// Change military command without moving ownership of its ledger assets.
    pub(crate) fn reparent_military(&mut self, unit: &OrgId, government: &OrgId) -> io::Result<()> {
        if self.live(unit)?.kind != Kind::MilitaryUnit || !self.live(government)?.kind.government() {
            return Err(invalid("invalid military command link"));
        }
        self.check_link(unit, government)?;
        let treasury = self.live(government)?.treasury.clone();
        let row = self.row(unit);
        let control = match row.owner { Owner::Parent { control, .. } => control, _ => Percent(100) };
        row.owner = Owner::Parent { org: government.clone(), control };
        row.treasury = treasury;
        Ok(())
    }

    pub fn set_parent_control(&mut self, id: &OrgId, value: Percent) -> io::Result<()> {
        self.live(id)?;
        self.row(id).set_parent_control(value)
    }
}

#[cfg(test)]
mod tests;
