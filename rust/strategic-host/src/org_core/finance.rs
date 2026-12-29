use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::MAX_AMOUNT};

const REORGANIZATION: i64 = 30 * MINUTES_PER_DAY;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Status {
    Active,
    Reorganizing { since: i64, price: i64 },
    Listed { since: i64, price: i64 },
    Closed,
}

pub enum Buyer<'a> {
    Person(&'a str),
    Organization(&'a OrgId),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Remittance {
    pub paid: i64,
    pub retained: i64,
}

pub struct Payment<'a> {
    pub ledger: &'a mut Ledger,
    pub id: &'a str,
    pub minute: i64,
}

impl Payment<'_> {
    fn validate(&self, amount: i64) -> io::Result<()> {
        if !(1..=MAX_AMOUNT).contains(&amount)
            || !(self.ledger.last_minute()..=MAX_AMOUNT).contains(&self.minute)
            || self.id.is_empty()
            || self.ledger.payment_minute(self.id).is_some()
        {
            return Err(invalid("invalid or repeated organization payment"));
        }
        Ok(())
    }

    fn pay(self, from: &str, to: &str, amount: i64, kind: &str, target: &OrgId) -> io::Result<()> {
        if from == to {
            return Err(invalid("identical settlement accounts"));
        }
        self.ledger.transfer(
            self.id,
            from,
            to,
            amount,
            self.minute,
            kind,
            target.as_str(),
        )
    }
}

impl Organizations {
    /// Round down once at each link. The entire remainder stays in the payer's account.
    pub fn remit(&self, child: &OrgId, due: i64, tx: Payment<'_>) -> io::Result<Remittance> {
        tx.validate(due)?;
        let payer = self.live(child)?;
        let link = payer.affiliation().filter(|a| a.obligations.levy)
            .ok_or_else(|| invalid("no remittance obligation"))?;
        let recipient = self.live(payer.parent().unwrap())?;
        let source = payer.holdings.resolve_account(payer.kind, tx.ledger)?;
        if source.available < due {
            return Err(invalid("unfunded remittance"));
        }
        let paid = link.remittable(due);
        if paid > 0 {
            let from = source.account_id.to_owned();
            let to = recipient
                .holdings
                .resolve_account(recipient.kind, tx.ledger)?
                .account_id
                .to_owned();
            let kind = if recipient.kind.government() {
                "market_levy"
            } else {
                "dividend"
            };
            tx.pay(&from, &to, paid, kind, child)?;
        }
        Ok(Remittance {
            paid,
            retained: due - paid,
        })
    }

    /// Private defaults open a sale at the supplied valuation. Public defaults
    /// debit the existing treasury for the shortfall, never issue new cash.
    pub fn default_on_debt(
        &mut self,
        id: &OrgId,
        shortfall: i64,
        price: i64,
        tx: Payment<'_>,
    ) -> io::Result<()> {
        tx.validate(shortfall)?;
        let org = self.live(id)?;
        if org.kind.government() || org.status != Status::Active {
            return Err(invalid("cannot enter reorganization"));
        }
        if let Some(gov) = org.parent().filter(|_| org.affiliation().is_some_and(|a|
            a.obligations.guarantee && a.control.get() > 0)) {
            let parent = self.live(gov)?;
            let from = parent
                .holdings
                .resolve_account(parent.kind, tx.ledger)?
                .account_id
                .to_owned();
            let to = org
                .holdings
                .resolve_account(org.kind, tx.ledger)?
                .account_id
                .to_owned();
            tx.pay(&from, &to, shortfall, "production_subsidy", id)
        } else {
            if org.treasury.is_some() {
                return Err(invalid("public sale requires an authorized listing"));
            }
            if !(1..=MAX_AMOUNT).contains(&price) {
                return Err(invalid("invalid sale price"));
            }
            self.row(id).status = Status::Reorganizing {
                since: tx.minute,
                price,
            };
            Ok(())
        }
    }

    pub fn list_for_privatization(
        &mut self,
        government: &OrgId,
        id: &OrgId,
        price: i64,
        minute: i64,
    ) -> io::Result<()> {
        let target = self.live(id)?;
        if !self.live(government)?.kind.government()
            || target.treasury.as_ref() != Some(government)
            || target.parent() != Some(government) || !target.can_direct(SuperiorRight::Property)
            || target.kind.government()
            || target.status != Status::Active
            || !(1..=MAX_AMOUNT).contains(&price)
            || !(0..=MAX_AMOUNT).contains(&minute)
        {
            return Err(invalid("unauthorized privatization"));
        }
        self.row(id).status = Status::Listed {
            since: minute,
            price,
        };
        Ok(())
    }

    pub(super) fn change_treasury(&mut self, id: &OrgId, gov: Option<&OrgId>) {
        let mut pending = vec![id.clone()];
        let mut visited = std::collections::BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !visited.insert(id.clone()) { continue; }
            let row = self.row(&id);
            if row.treasury.as_ref() != gov {
                // A new public owner must authorize its own sale.
                row.status = Status::Active;
                row.treasury = gov.cloned();
            }
            pending.extend(self.rows.values().filter(|o|
                matches!(o.owner(), Owner::Organization(owner) if owner == &id)
                || (o.parent() == Some(&id) && matches!(o.kind, Kind::Department | Kind::TaxOffice)
                    && o.affiliation().is_some_and(|a| a.terms.basis == AffiliationBasis::Administration)))
                .map(|o| o.id().clone()));
        }
    }

    pub fn buy(&mut self, id: &OrgId, buyer: Buyer<'_>, tx: Payment<'_>) -> io::Result<()> {
        let target = self.live(id)?;
        let previously_public = target.treasury.is_some();
        let settlement_day = tx.minute / MINUTES_PER_DAY;
        let (price, payee) = match target.status {
            Status::Reorganizing { since, price }
                if target.treasury.is_none()
                    && (since..since + REORGANIZATION).contains(&tx.minute) =>
            {
                (price, target)
            }
            Status::Listed { since, price } if tx.minute >= since
                && target.parent() == target.treasury()
                && target.affiliation().is_some_and(|a| a.can_direct(SuperiorRight::Property)) => {
                let gov = target
                    .treasury
                    .as_ref()
                    .ok_or_else(|| invalid("missing seller"))?;
                (price, self.live(gov)?)
            }
            _ => return Err(invalid("organization is not for sale")),
        };
        tx.validate(price)?;
        let (owner, treasury, source) = match buyer {
            Buyer::Person(person) => {
                let account = tx
                    .ledger
                    .default_account(person)
                    .filter(|a| {
                        person.starts_with("person:")
                            && a.account_id.starts_with("account:personal:")
                    })
                    .ok_or_else(|| invalid("unknown personal account"))?;
                (Owner::Person(person.to_owned()), None, account.account_id)
            }
            Buyer::Organization(parent) => {
                self.check_link(id, parent)?;
                let company = self.live(parent)?;
                let mut cursor = company;
                while let Owner::Organization(owner) = cursor.owner() {
                    if owner == id { return Err(invalid("cyclic acquisition")); }
                    cursor = self.live(owner)?;
                }
                if company.status != Status::Active {
                    return Err(invalid("inactive acquirer"));
                }
                (
                    Owner::Organization(parent.clone()),
                    company.treasury.clone(),
                    company.holdings.resolve_account(company.kind, tx.ledger)?.account_id,
                )
            }
        };
        let from = source.to_owned();
        let to = payee
            .holdings
            .resolve_account(payee.kind, tx.ledger)?
            .account_id
            .to_owned();
        let link = if let Owner::Organization(parent) = &owner {
            let company = self.live(parent)?;
            Some(ReportingLink::new(company, target.founding_basis(company.kind), Percent(100)))
        } else { None };
        // Finish all fallible work before changing ownership or the sale window.
        tx.pay(&from, &to, price, "asset_trade", id)?;
        let row = self.row(id);
        row.owner = owner;
        row.affiliation = link;
        row.ended_affiliation = None;
        row.status = Status::Active;
        self.change_treasury(id, treasury.as_ref());
        self.align_transferred_charter(id, previously_public, settlement_day);
        self.vacate_acquired_office(id, settlement_day);
        Ok(())
    }

    /// The estate account and its assets remain addressable for the ledger.
    /// Children survive as independent organizations.
    pub fn liquidate_if_due(&mut self, id: &OrgId, minute: i64) -> io::Result<bool> {
        let Status::Reorganizing { since, .. } = self.get(id)?.status else {
            return Ok(false);
        };
        if minute < since + REORGANIZATION {
            return Ok(false);
        }
        let mut detached = Vec::new();
        for child in self.rows.values_mut() {
            if matches!(child.owner(), Owner::Organization(owner) if owner == id) {
                child.owner = Owner::Independent;
            }
            if child.parent() == Some(id) {
                child.affiliation = None;
                detached.push(child.id().clone());
                if child.kind == Kind::MilitaryUnit { child.treasury = None; }
            }
        }
        for child in detached { self.withdraw_superior_office(&child, minute / MINUTES_PER_DAY); }
        self.offices.0.remove(id);
        let row = self.row(id);
        row.status = Status::Closed;
        row.owner = Owner::Independent;
        row.affiliation = None;
        row.factions.clear();
        row.demands.fill(None);
        row.seats = None;
        self.charter_movements.remove(id.as_str());
        Ok(true)
    }
}

impl Holdings {
    /// Translate only exact account references attested by the incoming ledger's
    /// account table. Do not alter opaque order keys, receipt references or money.
    pub(crate) fn restore_ledger_aliases(snapshot: &mut serde_json::Value) -> io::Result<()> {
        use serde_json::Value;
        use std::collections::{BTreeMap, BTreeSet};

        fn pairs_mut(value: &mut Value) -> io::Result<&mut Vec<Value>> {
            value.as_array_mut().filter(|v| v.len() == 2 && v[0].as_str() == Some("map"))
                .and_then(|v| v[1].as_array_mut()).ok_or_else(|| invalid("invalid ledger map"))
        }
        fn get_mut<'a>(pairs: &'a mut [Value], key: &str) -> io::Result<&'a mut Value> {
            pairs.iter_mut().find_map(|v| {
                let row = v.as_array_mut()?;
                (row.len() == 2 && row[0].as_str() == Some(key)).then(|| &mut row[1])
            }).ok_or_else(|| invalid("missing ledger alias field"))
        }
        fn rewrite(value: &mut Value, ids: &BTreeMap<String, String>) -> io::Result<()> {
            match value {
                Value::String(id) => {
                    if let Some(new) = ids.get(id) { *id = new.clone(); }
                }
                Value::Array(rows) => rows.iter_mut().try_for_each(|v| rewrite(v, ids))?,
                Value::Object(rows) => {
                    if rows.keys().any(|k| ids.contains_key(k)) {
                        for (key, mut row) in std::mem::take(rows) {
                            rewrite(&mut row, ids)?;
                            let key = ids.get(&key).cloned().unwrap_or(key);
                            if rows.insert(key, row).is_some() {
                                return Err(invalid("legacy organization alias collides in a saved index"));
                            }
                        }
                    } else {
                        rows.values_mut().try_for_each(|v| rewrite(v, ids))?;
                    }
                }
                _ => (),
            }
            Ok(())
        }

        let ledger = snapshot.get_mut("ledger").ok_or_else(|| invalid("missing ledger"))?;
        let raw_accounts = get_mut(pairs_mut(ledger)?, "accounts")?;
        let accounts = raw_accounts.as_array_mut().filter(|v| v.len() == 2 && v[0].as_str() == Some("array"))
            .and_then(|v| v[1].as_array_mut()).ok_or_else(|| invalid("invalid ledger accounts"))?;
        let mut ids = BTreeMap::new();
        let mut occupied = BTreeSet::new();
        for row in accounts {
            let pairs = pairs_mut(row)?;
            let owner = get_mut(pairs, "owner_id")?.as_str().ok_or_else(|| invalid("missing ledger owner"))?.to_owned();
            let id = get_mut(pairs, "account_id")?.as_str().ok_or_else(|| invalid("missing ledger id"))?.to_owned();
            let legacy = [
                ("firm:private_bank:", LegacyAccountPrefix::PrivateBank),
                ("firm:military:", LegacyAccountPrefix::MilitaryFund),
                ("firm:organization_fund:", LegacyAccountPrefix::OrganizationFund),
            ].into_iter().find_map(|(prefix, role)| owner.strip_prefix(prefix).map(|org| (org, role)));
            let id = if let Some((org, domain)) = legacy {
                let org = OrgId::new(org)?;
                let role = get_mut(pairs, "role")?;
                let (expected, old_role, new_role, canonical) = match domain {
                    LegacyAccountPrefix::PrivateBank => (format!("account:private_bank:{}", org.as_str()),
                        "commercial_bank", "commercial_bank", Ledger::org_account_id(&org, false)),
                    LegacyAccountPrefix::MilitaryFund => (format!("account:{owner}"),
                        "r1_firm", "r1_firm", Ledger::org_account_id(&org, false)),
                    LegacyAccountPrefix::OrganizationFund => (format!("account:organization_fund:{}", org.as_str()),
                        "r1_firm", "organization_fund", Ledger::org_fund_account_id(&org)),
                };
                if role.as_str() != Some(old_role) || id != expected
                    || get_mut(pairs, "denomination")?.as_str() != Some(crate::formal_ledger::CURRENCY)
                    || domain == LegacyAccountPrefix::PrivateBank && !org.as_str().starts_with("organization:")
                {
                    return Err(invalid("invalid legacy organization account"));
                }
                *get_mut(pairs, "role")? = Value::String(new_role.into());
                if ids.insert(owner, org.into_string()).is_some() || ids.insert(id, canonical.clone()).is_some() {
                    return Err(invalid("duplicate legacy account alias"));
                }
                canonical
            } else { id };
            if !occupied.insert(id) { return Err(invalid("legacy organization accounts collide")); }
        }
        if !ids.is_empty() {
            // These are persisted accounting domains; identities of unrelated
            // map/character content are not inferred by substring or relabeled.
            for key in ["ledger", "finance", "work", "wages", "organization_members", "armies",
                "estates", "freight", "local_markets", "negotiations", "character_actions",
                "dynamic_crises", "counters", "enterprises", "resource_hoards"]
            {
                if let Some(value) = snapshot.get_mut(key) { rewrite(value, &ids)?; }
            }
        }
        Ok(())
    }
}
