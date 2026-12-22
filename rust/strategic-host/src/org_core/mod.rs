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
pub use charter::*;
pub use demands::*;
pub use finance::*;
pub use leaders::*;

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
    MilitaryUnit,
    TaxOffice,
    Exchange,
}

impl Kind {
    fn government(self) -> bool {
        matches!(self, Self::CentralGovernment | Self::ProvincialGovernment)
    }
}

/// The identity doubles as the asset reference. Only registered firms need
/// a legacy ledger alias. No inventories, personal records or balances here.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Holdings {
    Organization(OrgId),
    Firm(MarketFirm),
}

impl Holdings {
    pub fn id(&self) -> &OrgId {
        match self {
            Self::Organization(id) => id,
            Self::Firm(f) => f.organization(),
        }
    }
    fn account<'a>(&self, ledger: &'a Ledger) -> io::Result<crate::formal_ledger::Balance<'a>> {
        let (owner, account) = match self {
            Self::Organization(id) => (id.as_str(), None),
            Self::Firm(f) => (f.firm.as_str(), Some(f.account.as_str())),
        };
        ledger
            .default_account(owner)
            .filter(|a| account.is_none_or(|id| id == a.account_id))
            .ok_or_else(|| invalid("unresolved organization account"))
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

    fn check_link(&self, child: &OrgId, parent: &OrgId) -> io::Result<()> {
        let mut ancestor = Some(parent);
        while let Some(id) = ancestor {
            if id == child {
                return Err(invalid("organization cycle"));
            }
            ancestor = self.live(id)?.parent();
        }
        if self.depth(parent)? + self.height(child) > 3 {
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
            if self.depth(id)? >= 3 {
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
