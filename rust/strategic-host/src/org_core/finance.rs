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
        let Owner::Parent { org, control } = &payer.owner else {
            return Err(invalid("no superior"));
        };
        let recipient = self.live(org)?;
        let source = if payer.kind == Kind::MilitaryUnit && matches!(payer.holdings, Holdings::Organization(_)) {
            let owner = military_fund(child);
            tx.ledger.default_account(&owner)
                .filter(|balance| balance.account_id == format!("account:{owner}"))
                .ok_or_else(|| invalid("unregistered military collection account"))?
        } else {
            payer.holdings.account(tx.ledger)?
        };
        if source.available < due {
            return Err(invalid("unfunded remittance"));
        }
        let paid = due * i64::from(control.0) / 100;
        if paid > 0 {
            let from = source.account_id.to_owned();
            let to = recipient.holdings.account(tx.ledger)?.account_id.to_owned();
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
        if let Some(gov) = &org.treasury {
            let from = self
                .live(gov)?
                .holdings
                .account(tx.ledger)?
                .account_id
                .to_owned();
            let to = org.holdings.account(tx.ledger)?.account_id.to_owned();
            tx.pay(&from, &to, shortfall, "production_subsidy", id)
        } else {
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
        let row = self.row(id);
        if row.treasury.as_ref() != gov {
            // A new public owner must authorize its own sale. State takeover ends private distress.
            row.status = Status::Active;
            row.treasury = gov.cloned();
        }
        let children: Vec<_> = self.children(id).map(|o| o.id().clone()).collect();
        for child in children {
            self.change_treasury(&child, gov);
        }
    }

    pub fn buy(&mut self, id: &OrgId, buyer: Buyer<'_>, tx: Payment<'_>) -> io::Result<()> {
        let target = self.live(id)?;
        let (price, payee) = match target.status {
            Status::Reorganizing { since, price }
                if target.treasury.is_none()
                    && (since..since + REORGANIZATION).contains(&tx.minute) =>
            {
                (price, target)
            }
            Status::Listed { since, price } if tx.minute >= since => {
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
                if company.status != Status::Active {
                    return Err(invalid("inactive acquirer"));
                }
                (
                    Owner::Parent {
                        org: parent.clone(),
                        control: Percent(100),
                    },
                    company.treasury.clone(),
                    company.holdings.account(tx.ledger)?.account_id,
                )
            }
        };
        let from = source.to_owned();
        let to = payee.holdings.account(tx.ledger)?.account_id.to_owned();
        // Finish all fallible work before changing ownership or the sale window.
        tx.pay(&from, &to, price, "asset_trade", id)?;
        let row = self.row(id);
        row.owner = owner;
        row.status = Status::Active;
        self.change_treasury(id, treasury.as_ref());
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
        for child in self.rows.values_mut().filter(|o| o.parent() == Some(id)) {
            child.owner = Owner::Independent;
        }
        let row = self.row(id);
        row.status = Status::Closed;
        row.owner = Owner::Independent;
        row.factions.clear();
        row.demands.fill(None);
        row.seats = None;
        Ok(true)
    }
}

/// Same zero-opening operating-account convention as organization funds.
/// Never use a second treasury or create a fictitious political government.
pub(crate) fn military_fund(unit: &OrgId) -> String {
    format!("firm:military:{}", unit.as_str())
}
