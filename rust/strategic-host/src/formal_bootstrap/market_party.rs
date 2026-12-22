//! Market identities. A firm key is a legacy accounting alias, never an organization ID.
use super::{InitialWorld, invalid};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(transparent)]
pub struct OrgId(String);

impl OrgId {
    pub fn new(id: impl Into<String>) -> io::Result<Self> {
        let id = id.into();
        if id.trim().is_empty() || id.starts_with("person:") {
            return Err(invalid("invalid organization ID"));
        }
        Ok(Self(id))
    }
    pub(crate) fn military_unit(id: &str) -> Self { Self(id.to_owned()) }
    pub(crate) fn legacy_army() -> Self { Self(String::new()) }
    pub fn as_str(&self) -> &str { &self.0 }
    pub(crate) fn into_string(self) -> String { self.0 }
}

/// The registered organization and its unique operating account at contracting time.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MarketFirm {
    pub(crate) org: OrgId,
    pub(crate) firm: String,
    pub(crate) account: String,
}

impl MarketFirm {
    pub fn organization(&self) -> &OrgId { &self.org }
}

/// A background order draws stock and producer capital from one catchment.
/// Its budget is shared by the domestic market of the economic unit.
pub(crate) struct BackgroundPool {
    pub stock: String,
    pub unit: String,
}

/// The five resident class wallets of a catchment, distinct from its producer pool.
#[derive(Clone, Copy)]
pub(crate) struct LocalPopulation<'a> {
    pub center: &'a str,
}

pub(crate) enum FreightOwner {
    Organization(MarketFirm),
    Person(String),
}

impl FreightOwner {
    pub fn ledger_owner(self) -> String {
        match self {
            Self::Organization(org) => org.firm,
            Self::Person(person) => person,
        }
    }
}

impl InitialWorld {
    pub fn market_org_id(&self, id: &str) -> io::Result<OrgId> {
        self.organization(id).map(|org| OrgId(org.id.clone()))
            .ok_or_else(|| invalid("unknown market organization"))
    }

    pub(crate) fn market_firm(&self, id: &OrgId) -> io::Result<MarketFirm> {
        let org = self.organization(id.as_str()).ok_or_else(|| invalid("unknown market organization"))?;
        let firm = org.firm.as_deref().filter(|firm| self.work_opening.organization(firm) == Some(id.as_str()))
            .ok_or_else(|| invalid("invalid organization operating firm"))?;
        let account = self.ledger.default_account(firm).filter(|a| Some(a.account_id) == org.account.as_deref())
            .ok_or_else(|| invalid("organization operating account mismatch"))?;
        Ok(MarketFirm { org: id.clone(), firm: firm.into(), account: account.account_id.into() })
    }

    pub(crate) fn market_firm_by_alias(&self, firm: &str) -> io::Result<MarketFirm> {
        let id = self.work_opening.organization(firm).ok_or_else(|| invalid("unregistered market firm"))?;
        self.market_firm(&self.market_org_id(id)?).and_then(|resolved| {
            if resolved.firm == firm { Ok(resolved) } else { Err(invalid("ambiguous market firm")) }
        })
    }
}
