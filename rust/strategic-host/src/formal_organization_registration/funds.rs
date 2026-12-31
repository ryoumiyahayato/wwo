//! Explicit organization orders. Cash and earmarks live only in the native Ledger.
//! A mutual fund can open on an existing member's first paid subscription.
use super::{local_id, GovernmentAnchor, InitialWorld, Organization, OrganizationKind, OrganizationRole};
use crate::{
    formal_bootstrap::market_party::OrgId,
    formal_ledger::{Balance, Ledger, PaymentLeg, MAX_AMOUNT},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[cfg(test)]
#[path = "funds_tests.rs"]
mod tests;

#[path = "capital.rs"]
mod capital;

pub enum FundPayment<'a> {
    Dues,
    Reserve,
    Relief { reservation: &'a str, member: &'a str },
    Service { enterprise: &'a str },
    Transfer { recipient: &'a str },
}

/// One minor unit paid at par. It participates alongside the founding
/// issue without changing its internal share split or appointing a manager.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationCapitalTrade {
    pub enterprise: String,
    pub buyer: String,
    pub units: i64,
    /// None for a primary subscription at par. Secondary trades pay the seller.
    pub seller: Option<String>,
    pub unit_price: i64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CapitalTransfer {
    id: String,
    trade: OrganizationCapitalTrade,
}

fn amount(value: i64) -> io::Result<i64> {
    if !(1..=MAX_AMOUNT).contains(&value) { return Err(invalid("invalid organization amount")); }
    Ok(value)
}

pub(super) fn reference(id: &str) -> io::Result<String> {
    if !local_id(id) || id.len() > 128 { return Err(invalid("invalid organization order")); }
    Ok(format!("organization_fund:{id}"))
}

pub(super) fn fund_account(organization: &str) -> String {
    Ledger::org_fund_account_id(&OrgId::new(organization).expect("validated organization"))
}

fn reserve_id(organization: &str, order: &str) -> io::Result<String> {
    Ok(format!("{}:reserve:{organization}", reference(order)?))
}

impl InitialWorld {
    /// Existing voluntary members may subscribe once per review. Unnamed
    /// population pools never stand in for an individual wallet. Retain a
    /// four-week food reserve and contribute at most 1% of the surplus.
    pub(in crate::formal_bootstrap) fn review_mutual_dues(&mut self,day:i64) -> io::Result<()> {
        use crate::formal_bootstrap::ai::REVIEW_DAYS;
        let minute=self.clock.snapshot().total_minutes;
        let due=self.organization_members.volunteers.iter().filter(|(id,_)|
            i64::from(crate::formal_population::ethos::regional_review_slot(id))==(day-1).rem_euclid(REVIEW_DAYS)
            && self.organization(id).is_some_and(|o|o.kind==OrganizationKind::MutualAid)
            && self.organization_operating(id) && !self.civic_retired(id))
            .map(|(id,members)|(id.clone(),members.clone())).collect::<Vec<_>>();
        let mut sequence=0usize;
        for (org,members) in due {
            let mut requirement=0i64;
            for key in ["office","activity"] {
                if self.org_registry.allocation.stopped(&org,key) {continue;}
                let (target,issued,today)=self.association_paper_need(&org,key,day);
                if !today && target>issued {
                    requirement=requirement.saturating_add(self.paper_invoice(&org,target-issued).unwrap_or(0));
                }
            }
            let mut need=requirement.saturating_sub(self.organization_fund(&org).map_or(0,|a|a.available));
            for person in members {
                if need<=0 {break;}
                if person==self.player || self.member_account(&org,&person).is_err()
                    || self.ledger.personal_receipts(&person).any(|r|!r.incoming
                        && r.minute/crate::formal_clock::MINUTES_PER_DAY==day
                        && r.reference.starts_with("organization_dues:")) {continue;}
                let Some(food)=self.official_food_allowance(&person).filter(|v|*v>0) else {continue};
                let Some(wallet)=self.ledger.default_account(&person) else {continue};
                let amount=need.min((wallet.available-food.saturating_mul(REVIEW_DAYS)).max(0)/100);
                if amount==0 {continue;}
                let (order,id)=loop {
                    sequence+=1;
                    let key=format!("mutual_{day}_{sequence}");
                    if let Ok(id)=self.fund_order(&key) {
                        if !self.ledger.has_payment_batch(&id) && self.ledger.payment(&id).is_none() {break (key,id);}
                    }
                };
                if let Some(fund)=self.organization_fund(&org) {
                    if fund.cash>MAX_AMOUNT-amount {break;}
                    self.post_organization_payment(&order,&org,&person,amount,FundPayment::Dues)?;
                } else {
                    let account=fund_account(&org);
                    let reference=format!("organization_dues:{org}");
                    let payer=wallet.account_id.to_owned();
                    let leg=PaymentLeg{id:&id,from:&payer,to:&account,amount,kind:"service_fee",reference:&reference};
                    self.ledger.open_org_fund_with_payment(&OrgId::new(&org)?,&id,&[leg],minute)?;
                }
                need-=amount;
            }
        }
        Ok(())
    }

    // Spot purchases use Ledger's purchase IDs. Keep their order keys exclusive
    // with the other explicit fund payments, including after a native restore.
    pub(super) fn fund_order(&self, order: &str) -> io::Result<String> {
        let id = reference(order)?;
        if self.organization_members.procurements.contains_key(order) || self.ledger.retired_order(&id) {
            return Err(invalid("organization order already settled"));
        }
        Ok(id)
    }

    fn association(&self, id: &str) -> io::Result<&Organization> {
        self.organization(id).filter(|org| org.kind.accepts_members())
            .ok_or_else(|| invalid("unknown membership organization"))
    }

    pub(in crate::formal_bootstrap) fn require_coordinator(&self, organization: &str, actor: &str) -> io::Result<()> {
        self.association(organization)?;
        let id = OrgId::new(organization)?;
        if !self.personal_signature_available(actor)
            || self.org_registry.office_registered(&id) && self.org_registry.office_control(&id) == 0
            || self.effective_organization_role(organization, actor) != Some(OrganizationRole::Coordinator) {
            return Err(invalid("fund requires a serving coordinator"));
        }
        Ok(())
    }

    /// Use the same non-trading settlement role as a private equity estate.
    /// This creates no enterprise, plant, employment, opening issue or treasury.
    pub fn open_organization_fund(&mut self, organization: &str, actor: &str) -> io::Result<()> {
        self.require_coordinator(organization, actor)?;
        self.create_organization_fund(organization)
    }

    pub(in crate::formal_bootstrap) fn create_organization_fund(&mut self, organization: &str) -> io::Result<()> {
        self.ledger.open_org_fund(&OrgId::new(organization)?).map(|_| ())
    }

    pub fn organization_fund(&self, organization: &str) -> Option<Balance<'_>> {
        if !self.civic_retired(organization) { self.association(organization).ok()?; }
        self.ledger.org_fund(&OrgId::new(organization).ok()?)
    }

    pub(super) fn fund_id(&self, organization: &str) -> io::Result<String> {
        if self.civic_retired(organization) { return Err(invalid("closed civic fund")); }
        if self.labor_union(organization).is_some_and(|union| union.dissolved()) {
            return Err(invalid("dissolved union fund"));
        }
        self.organization_fund(organization).map(|a| a.account_id.to_owned())
            .ok_or_else(|| invalid("organization fund has not been opened"))
    }

    pub(super) fn enterprise_account(&self, organization: &str) -> io::Result<String> {
        let org = self.organization(organization).filter(|org| org.kind == OrganizationKind::Enterprise)
            .ok_or_else(|| invalid("unknown enterprise"))?;
        org.firm.as_deref().and_then(|firm| self.ledger.default_account(firm))
            .filter(|a| Some(a.account_id) == org.account.as_deref()).map(|a| a.account_id.to_owned())
            .ok_or_else(|| invalid("unresolved enterprise account"))
    }

    fn member_account(&self, organization: &str, person: &str) -> io::Result<String> {
        let role = self.organization_role(self.association(organization)?, person);
        if !matches!(role, Some(OrganizationRole::Member | OrganizationRole::Coordinator)) {
            return Err(invalid("payment requires a current member"));
        }
        self.ledger.default_account(person).map(|a| a.account_id.to_owned())
            .ok_or_else(|| invalid("member has no cash account"))
    }

    pub fn post_organization_payment(&mut self, order: &str, organization: &str, actor: &str,
        value: i64, payment: FundPayment<'_>) -> io::Result<()>
    {
        let value = amount(value)?;
        if !self.personal_signature_available(actor) { return Err(invalid("当前无法亲自签署收支单")); }
        let id = self.fund_order(order)?;
        let fund = self.fund_id(organization)?;
        let mut releases = BTreeMap::new();
        let reservation;
        if !matches!(payment, FundPayment::Dues) {
            self.require_coordinator(organization, actor)?;
            if self.civic_chapter(organization).is_some_and(|c| c.state != super::lifecycle::CivicState::Active)
                && !matches!(payment, FundPayment::Relief { .. }) {
                return Err(invalid("inactive chapters can only discharge existing reservations"));
            }
        }
        // Keep the organization purpose in the reference across native saves.
        let (from, to, kind, purpose) = match payment {
            FundPayment::Dues => (self.member_account(organization, actor)?, fund, "service_fee", "dues"),
            FundPayment::Reserve => {
                // A hold reduces available cash without creating a second purse.
                return self.ledger.reserve(&reserve_id(organization, order)?, &fund, value);
            }
            FundPayment::Relief { reservation: hold, member } => {
                // A serving officer cannot authorize their own payout, even
                // from funds set aside by a different officeholder.
                if member == actor { return Err(invalid("经手签发人不能向本人支付救济")); }
                reservation = reserve_id(organization, hold)?;
                releases.insert(reservation.as_str(), value);
                (fund, self.member_account(organization, member)?, "crisis_relief", "relief")
            }
            FundPayment::Service { enterprise } => (fund, self.enterprise_account(enterprise)?, "service_fee", "service"),
            FundPayment::Transfer { recipient } => (fund, self.fund_id(recipient)?, "asset_trade", "transfer"),
        };
        let purpose = format!("organization_{purpose}:{organization}");
        let leg = PaymentLeg { id: &id, from: &from, to: &to, amount: value, kind, reference: &purpose };
        self.ledger.batch_payment(&id, &[leg], self.clock.snapshot().total_minutes, &releases)
    }

    /// The officer supplies approved, capped claims. No parent, occupier or
    /// protector gains a debit right from the historical controller field.
    pub fn grant_organization_funds(&mut self, order: &str, donor: GovernmentAnchor, officer: &str,
        budget: i64, claims: &BTreeMap<String, i64>) -> io::Result<BTreeMap<String, i64>>
    {
        use crate::org_core::{Actor, OrgAction, PermissionDecision};
        let id = self.fund_order(order)?;
        let government = &self.government_scaffold(donor).ok_or_else(|| invalid("unknown grant anchor"))?.organization;
        let authority = OrgId::new(government.as_str())?;
        let actor = Actor::Person(officer);
        if !self.government_signatory(government, officer)
            || self.org_registry.can_act_for(actor, &authority, OrgAction::BorrowOrTransferAsset)?
                != PermissionDecision::Allowed
            || amount(budget)? > self.discretionary_cash(government) {
            return Err(invalid("grant exceeds fiscal authority or free treasury cash"));
        }
        let from = self.ledger.default_account(government)
            .filter(|a| a.account_id == format!("account:treasury:{government}"))
            .ok_or_else(|| invalid("missing grant treasury"))?.account_id.to_owned();
        let shares = split_grants(budget, claims)?;
        let mut payments = Vec::new();
        for (recipient, &share) in &shares {
            let target = self.fund_id(recipient)?;
            // Independent associations may receive relief. A hierarchy does
            // not let a treasury bypass a subordinate's financial autonomy.
            let child = OrgId::new(recipient.as_str())?;
            if self.org_registry.get(&child).is_ok() {
                let row = self.org_registry.live(&child)?;
                let mut superior = row.parent();
                while let Some(parent) = superior {
                    if parent == &authority {
                        if row.parent() != Some(&authority)
                            || self.org_registry.can_act_for(actor, &child, OrgAction::ManageChildBudget)?
                            != PermissionDecision::Allowed {
                            return Err(invalid("grant requires direct financial authority"));
                        }
                        break;
                    }
                    superior = self.org_registry.live(parent)?.parent();
                }
            }
            if share != 0 {
                payments.push((format!("{id}:{recipient}"), target, format!("organization_grant:{recipient}"), share));
            }
        }
        let legs: Vec<_> = payments.iter().map(|(key, to, purpose, share)| PaymentLeg {
            id: key, from: &from, to, amount: *share, kind: "crisis_relief", reference: purpose,
        }).collect();
        self.ledger.batch_payment(&id, &legs, self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        Ok(shares)
    }
}

// Freeze a single budget before any posting. Break remainder ties by stable
// recipient ID and allocate at most one extra minor unit per claimant.
fn split_grants(budget: i64, claims: &BTreeMap<String, i64>) -> io::Result<BTreeMap<String, i64>> {
    if claims.is_empty() { return Err(invalid("empty grant order")); }
    let total = claims.values().try_fold(0_i128, |sum, &n| Ok::<_, io::Error>(sum + i128::from(amount(n)?)))?;
    if total <= i128::from(budget) { return Ok(claims.clone()); }
    let mut left = budget;
    let mut remainder = Vec::new();
    let mut result = BTreeMap::new();
    for (key, &claim) in claims {
        let weighted = i128::from(budget) * i128::from(claim);
        let share = (weighted / total) as i64;
        left -= share;
        result.insert(key.clone(), share);
        remainder.push((std::cmp::Reverse(weighted % total), key));
    }
    remainder.sort_unstable();
    for (_, key) in remainder.into_iter().take(left as usize) {
        *result.get_mut(key).unwrap() += 1;
    }
    Ok(result)
}

impl CapitalTransfer {
    fn payment(&self, world: &InitialWorld) -> io::Result<(String, String, i64, &'static str)> {
        let trade = &self.trade;
        let cost = amount(trade.units)?.checked_mul(amount(trade.unit_price)?)
            .ok_or_else(|| invalid("organization capital price overflow"))?;
        // A retired chapter's historical receipts still refer to its closed account.
        let account = |id: &str| {
            if world.civic_retired(id) { Ok(fund_account(id)) } else { world.fund_id(id) }
        };
        let from = account(&trade.buyer)?;
        let issuer = world.enterprise_account(&trade.enterprise)?;
        let (to, kind) = match &trade.seller {
            Some(seller) => (account(seller)?, "asset_trade"),
            None if trade.unit_price == 1 => (issuer, "equity_issue"),
            None => return Err(invalid("organization subscription must be at par")),
        };
        if from == to { return Err(invalid("capital trade between identical accounts")); }
        Ok((from, to, amount(cost)?, kind))
    }

    fn reference(&self, index: usize) -> String {
        // Bind both the quantity and the issue to the cash receipt. An equal
        // price product with a different unit count is not the same trade.
        format!("organization_capital:{index}:{}:{}", self.trade.enterprise, self.trade.units)
    }
}

impl InitialWorld {
    pub(super) fn has_organization_capital(&self, id: &str) -> bool {
        self.enterprises.equity.values().any(|e| e.shares.get(id).is_some_and(|n| *n > 0))
            || self.organization_members.capital_positions.keys().any(|firm| self.organization_capital(id, firm) != 0)
            || self.organization_members.capital_transfers.iter().any(|row| row.trade.buyer == id
            && self.organization_capital(id, &row.trade.enterprise) != 0)
    }

    pub fn organization_capital(&self, organization: &str, enterprise: &str) -> i64 {
        if self.capital_extinguished(enterprise) { return 0; }
        self.organization_members.capital_positions.get(enterprise)
            .and_then(|owners| owners.get(organization)).copied().unwrap_or_default()
            + self.organization_members.capital_transfers.iter()
            .map(|row| &row.trade).filter(|trade| trade.enterprise == enterprise)
            .map(|trade| {
                if trade.buyer == organization { trade.units }
                else if trade.seller.as_deref() == Some(organization) { -trade.units }
                else { 0 }
            }).sum::<i64>()
    }

    /// A primary issue requires the enterprise's consent. A resale requires
    /// the selling organization's consent and transfers only existing units.
    pub fn trade_organization_capital(&mut self, order: &str, buyer_agent: &str, seller_agent: &str,
        trade: OrganizationCapitalTrade) -> io::Result<()>
    {
        self.require_coordinator(&trade.buyer, buyer_agent)?;
        if buyer_agent == seller_agent {
            return Err(invalid("同一人不能代交易双方签约"));
        }
        if self.civic_chapter(&trade.buyer).is_some_and(|c| c.state != super::lifecycle::CivicState::Active) {
            return Err(invalid("inactive chapter cannot buy capital"));
        }
        if let Some(seller) = &trade.seller {
            self.require_coordinator(seller, seller_agent)?;
            if self.organization_capital(seller, &trade.enterprise) < trade.units {
                return Err(invalid("organization does not own the offered capital"));
            }
        } else if !self.org_can_operate(&trade.enterprise, seller_agent)
            || !self.may_issue_capital(&trade.enterprise, seller_agent)
            || self.organization(&trade.enterprise).is_none_or(|org| org.is_merchant())
        {
            // Local partnerships already have their own consent and contribution path.
            return Err(invalid("missing enterprise consent or conflicting partnership"));
        }
        self.book_organization_capital(order, trade)
    }

    pub(in crate::formal_bootstrap) fn book_organization_capital(&mut self, order: &str,
        trade: OrganizationCapitalTrade) -> io::Result<()>
    {
        self.check_capital_transfer(&trade)?;
        if self.organization_capital(&trade.buyer, &trade.enterprise) > MAX_AMOUNT - amount(trade.units)? {
            return Err(invalid("organization capital holding exceeds limit"));
        }
        let row = CapitalTransfer { id: self.fund_order(order)?, trade };
        let (from, to, amount, kind) = row.payment(self)?;
        let reference = row.reference(self.organization_members.settled_transfers + self.organization_members.capital_transfers.len());
        let leg = PaymentLeg { id: &row.id, from: &from, to: &to, amount, kind, reference: &reference };
        self.ledger.batch_payment(&row.id, &[leg], self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        // Nothing fallible follows the single native cash commit.
        let issuer = row.trade.enterprise.clone();
        self.organization_members.capital_transfers.push(row);
        self.review_capital_mandate(&issuer);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn close_organization_capital(&mut self, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        let book = &mut self.organization_members;
        let count = book.capital_transfers.partition_point(|row|
            self.ledger.payment_minute(&row.id).is_some_and(|m| m < cutoff));
        for row in book.capital_transfers.drain(..count) {
            let trade = row.trade;
            let owners = book.capital_positions.entry(trade.enterprise).or_default();
            if let Some(seller) = trade.seller {
                let units = owners.get_mut(&seller).expect("validated capital sale");
                *units -= trade.units;
                if *units == 0 { owners.remove(&seller); }
            }
            *owners.entry(trade.buyer).or_default() += trade.units;
            book.settled_transfers += 1;
        }
        live.ids.extend(book.capital_transfers.iter().map(|r| r.id.clone()));
    }

    pub(super) fn validate_organization_capital(&self) -> io::Result<()> {
        let mut units = BTreeMap::new();
        let mut recorded = std::collections::BTreeSet::new();
        let book = &self.organization_members;
        if book.settled_transfers > MAX_AMOUNT as usize || (book.settled_transfers == 0) != book.capital_positions.is_empty() {
            return Err(invalid("invalid settled capital sequence"));
        }
        for (firm, owners) in &book.capital_positions {
            self.enterprise_account(firm)?;
            if owners.is_empty() { return Err(invalid("empty settled issue")); }
            for (owner, n) in owners {
                if self.organization_fund(owner).is_none() { return Err(invalid("missing shareholder account")); }
                units.insert((firm, owner), amount(*n)?);
            }
        }
        let mut previous = 0;
        for (index, row) in self.organization_members.capital_transfers.iter().enumerate() {
            let (from, to, cost, kind) = row.payment(self)?;
            let minute = self.ledger.payment_minute(&row.id).ok_or_else(|| invalid("missing capital payment"))?;
            if minute < previous || !row.id.strip_prefix("organization_fund:").is_some_and(local_id)
                || !self.ledger.has_payment_batch(&row.id) || !recorded.insert(row.id.as_str())
                || !self.ledger.has_payment(&row.id, &from, &to, cost, kind, &row.reference(book.settled_transfers + index))
            {
                return Err(invalid("organization capital differs from the native ledger"));
            }
            previous = minute;
            let trade = &row.trade;
            if let Some(seller) = &trade.seller {
                let owned = units.entry((&trade.enterprise, seller)).or_insert(0);
                if *owned < trade.units { return Err(invalid("unfunded organization capital sale")); }
                *owned -= trade.units;
            }
            let owned = units.entry((&trade.enterprise, &trade.buyer)).or_insert(0);
            if *owned > MAX_AMOUNT - trade.units { return Err(invalid("invalid organization capital balance")); }
            *owned += trade.units;
        }
        if units.iter().any(|((issuer, owner), n)| *n != 0 && self.civic_retired(owner)
            && !self.capital_extinguished(issuer)) {
            return Err(invalid("retired organization still holds capital"));
        }
        for id in self.ledger.organization_fund_ids() {
            if self.ledger.org_fund_receipts(&OrgId::new(id)?).any(|r| !r.incoming
                && r.reference.starts_with("organization_capital:") && !recorded.contains(r.id)
                && !(self.ledger.before_window(r.minute) && self.ledger.disputed(r.id)))
            {
                return Err(invalid("unregistered organization capital payment"));
            }
        }
        Ok(())
    }
}
