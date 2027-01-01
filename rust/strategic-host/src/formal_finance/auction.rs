//! Factory defaults. Cash stays in the firm's account until paid. Losses are
//! contra-assets of the named creditors, never transfers from a cash reserve.
use super::{invalid, private_credit::*, InitialWorld, MINUTES_PER_DAY};
use super::super::organization_registration::OrganizationKind;
use crate::{
    formal_enterprise::{EnterpriseEquity, IndustrialPlant},
    formal_ledger::{PaymentLeg, MAX_AMOUNT},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

const IDLE_GRACE_DAYS: u8 = 84;

fn unfunded_stop(reason: crate::formal_macro::StopReason) -> bool {
    use crate::formal_macro::StopReason::*;
    matches!(reason, NegativeMargin | ZeroMargin | NegativeRoundedSurplus | OperatorStopped
        | InsufficientBacking | InsufficientWorkingCash | NoFundedDemand)
}

#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Priority {
    #[default]
    Historical1900,
    WagesAfterTax,
}
#[derive(Clone, Copy, Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Law {
    pub priority: Priority,
    pub state_ownership: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ClaimKind {
    Tax,
    Supplier,
    Wage,
}
impl ClaimKind {
    pub(super) fn payment(self) -> &'static str {
        match self {
            Self::Tax => "market_levy",
            Self::Supplier => "goods",
            Self::Wage => "wage",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub kind: ClaimKind,
    pub creditor: String,
    pub amount: i64,
    pub paid: i64,
    pub written_off: i64,
}
impl Claim {
    fn new(kind: ClaimKind, creditor: &str, amount: i64) -> Self {
        Self {
            kind,
            creditor: creditor.into(),
            amount,
            paid: 0,
            written_off: 0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Sale {
    pub buyer: String,
    pub price: i64,
    pub day: i64,
    pub public: bool,
    pub cross_market: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lot {
    pub market: String,
    pub polity: String,
    pub firm: String,
    pub pm: String,
    pub listed: i64,
    pub replacement: i64,
    pub initial_condition: i64,
    pub priority: Priority,
    pub claims: BTreeMap<String, Claim>,
    pub loans: BTreeSet<String>,
    pub inventory: BTreeMap<String, i64>,
    pub prepaid: BTreeMap<String, i64>,
    pub sale: Option<Sale>,
}
impl Lot {
    pub fn rounds(&self, day: i64) -> i64 {
        (self.sale.as_ref().map_or(day, |s| s.day) - self.listed).max(0) / 30
    }
    // Scenario assumptions: reduce ask by 10 points, floor 10% of replacement.
    pub fn ask(&self, day: i64) -> i64 {
        ((self.replacement * (5 - self.rounds(day).min(4)) + 9) / 10).max(1)
    }
    pub fn condition(&self, day: i64) -> i64 {
        (0..self.rounds(day).min(16)).fold(self.initial_condition, |bp, _| (bp * 9 / 10).max(2000))
    }
    pub(super) fn allocate(
        &self,
        mut cash: i64,
        principal: &mut BTreeMap<String, i64>,
        interest: &mut BTreeMap<String, i64>,
    ) -> BTreeMap<String, i64> {
        use ClaimKind::*;
        let order = match self.priority {
            Priority::Historical1900 => [Tax, Supplier, Wage],
            Priority::WagesAfterTax => [Tax, Wage, Supplier],
        };
        let mut awards = BTreeMap::new();
        for kind in order {
            let mut weights: BTreeMap<_, _> = self
                .claims
                .iter()
                .filter(|(_, c)| c.kind == kind)
                .map(|(id, c)| (format!("bill:{id}"), c.amount - c.paid))
                .collect();
            if kind == Supplier {
                for (id, n) in principal.iter() {
                    weights.insert(format!("loan:{id}"), *n + interest[id]);
                }
            }
            for (key, amount) in apportion(&weights, cash) {
                cash -= amount;
                if let Some(id) = key.strip_prefix("loan:") {
                    let p = principal.get_mut(id).unwrap();
                    *p = (*p).min(amount);
                    *interest.get_mut(id).unwrap() = amount - *p;
                } else {
                    awards.insert(key[5..].to_owned(), amount);
                }
            }
        }
        awards
    }
}

#[derive(Default, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AuctionBook {
    /// Only the current consecutive unfunded, unproductive spell per eligible plant.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    idle_reviews: BTreeMap<String, u8>,
    laws: BTreeMap<String, Law>,
    pending: BTreeMap<String, BTreeMap<String, Claim>>,
    pub(crate) active: BTreeMap<String, Lot>,
    pub(crate) sold: Vec<(Lot, BankruptcyCase)>,
    #[serde(default)]
    archive: archive::Archive,
    // Current title index inside the recent journal; older titles live in archive.
    owners: BTreeMap<String, usize>,
}
#[path = "auction_archive.rs"]
mod archive;
impl AuctionBook {
    pub fn listings(&self) -> impl Iterator<Item = (&String, &Lot)> {
        self.active.iter()
    }
    pub fn sales(&self) -> impl Iterator<Item = &(Lot, BankruptcyCase)> {
        self.sold.iter()
    }
    pub fn claims(&self) -> impl Iterator<Item = (&String, &Claim)> {
        self.active
            .values()
            .chain(self.sold.iter().map(|(lot, _)| lot))
            .flat_map(|l| l.claims.iter()).chain(self.archive.losses.iter().map(|(id,(_,c))|(id,c)))
    }
    pub fn supplier_loss(&self, owner: &str) -> i128 {
        self.claims()
            .filter(|(_, c)| c.kind == ClaimKind::Supplier && c.creditor == owner)
            .map(|(_, c)| i128::from(c.written_off))
            .sum()
    }
    pub fn wage_shocks(&self) -> impl Iterator<Item = (&str, &str, i64)> {
        self.claims()
            .filter(|(_, c)| c.kind == ClaimKind::Wage && c.written_off > 0)
            .map(|(id, c)| (id.as_str(), c.creditor.as_str(), c.written_off))
    }
    pub(crate) fn last_sale(&self, firm: &str) -> Option<&Lot> {
        self.owners.get(firm).and_then(|&i| self.sold.get(i)).map(|(l, _)| l).or_else(||self.archive.titles.get(firm).map(|(_,l)|l))
    }
    pub(crate) fn state_owned(&self, firm: &str) -> bool {
        self.last_sale(firm).is_some_and(|l| l.sale.as_ref().unwrap().public)
    }
    pub(crate) fn shift_limit(&self, firm: &str, day: i64, capacity: i64) -> i64 {
        let Some(lot) = self.last_sale(firm) else {
            return capacity;
        };
        // Fractional downtime carries between shifts, even on a one-line site.
        let elapsed = day - lot.sale.as_ref().unwrap().day;
        let loss = capacity * (10_000 - lot.condition(day));
        capacity - (elapsed * loss / 10_000 - (elapsed - 1) * loss / 10_000)
    }
    pub(super) fn archived(&self, id: &str) -> bool {
        self.archive.sites.contains_key(id) || self.sold.iter().any(|(_, c)| c.organization == id)
    }
    pub(super) fn archived_loan(&self, id: &str) -> bool {
        self.archive.loans.contains_key(id) || self.sold.iter().any(|(l, _)| l.loans.contains(id))
    }
}

impl InitialWorld {
    pub fn auctions(&self) -> &AuctionBook {
        &self.finance.auctions
    }
    pub fn set_insolvency_law(&mut self, polity: &str, law: Law) -> io::Result<()> {
        if !self.macro_economy.markets().contains_key(polity) {
            return Err(invalid("unknown jurisdiction"));
        }
        self.finance.auctions.laws.insert(polity.into(), law);
        Ok(())
    }
    // Mature external bills only. Bank contracts and recorded shifts already
    // have authoritative IDs and enter directly from their respective books.
    pub fn submit_default_bill(
        &mut self,
        org: &str,
        id: &str,
        kind: ClaimKind,
        creditor: &str,
        amount: i64,
    ) -> io::Result<()> {
        let plant = self.credit_plant(org)?.clone();
        if id.is_empty()
            || id.len() > 160
            || id.chars().any(char::is_control)
            || id.starts_with("work:")
            || !(1..=MAX_AMOUNT).contains(&amount)
            || self.private_credit().cases.contains_key(org)
            || self.private_credit().banks.contains_key(org)
            || self
                .ledger
                .default_account(creditor)
                .is_none_or(|a| a.account_id == plant.account())
            || self.auctions().pending.values().any(|b| b.contains_key(id))
            || self.auctions().claims().any(|(key, _)| key == id)
            || self.auctions().archive.spent_claims.contains(id)
            || self.ledger.payment_minute(&format!("mature_bill:{id}")).is_some()
            || match kind {
                ClaimKind::Tax => self
                    .government_scaffold_for_polity(&plant.polity)
                    .is_none_or(|g| g.organization != creditor),
                ClaimKind::Supplier => {
                    !creditor.starts_with("firm:") || self.private_credit().banks().any(|b| b.owner() == creditor)
                }
                ClaimKind::Wage => {
                    self.population.unit_for_person(creditor).is_none() && !creditor.starts_with("cohort:")
                }
            }
        {
            return Err(invalid("invalid or duplicate due bill"));
        }
        self.register_financed_plant(org, &plant);
        self.finance
            .auctions
            .pending
            .entry(org.into())
            .or_default()
            .insert(id.into(), Claim::new(kind, creditor, amount));
        Ok(())
    }

    // The physical register survives a sale or demolition. Workshops can have
    // financed assets, but are outside automatic industrial default reviews.
    fn auction_factory(&self, firm: &str) -> Option<&IndustrialPlant> {
        self.enterprise_opening.industry.get(firm)
            .or_else(|| self.enterprises.construction.plant(firm))
    }

    fn operating_factory_debtor(&self, firm: &str, plant: &IndustrialPlant) -> Option<String> {
        let (operator, employer, account) = self.industrial_principal(plant)?;
        (operator == plant.organization() && employer == firm && account == plant.account()
            && self.private_credit().sites.get(&operator).is_none_or(|s|
                s.status == EnterpriseStatus::Operating && s.firm == firm)
            && !self.private_credit().cases.contains_key(&operator)).then_some(operator)
    }

    fn factory_wage_debtor(&self, firm: &str) -> Option<String> {
        let plant = self.auction_factory(firm)?;
        // A shift can mature after the employer has entered liquidation.
        // Its claim belongs to that estate, never to the sponsor or a delegate.
        let org = plant.organization();
        if self.auctions().active.get(&org).is_some_and(|lot| lot.firm == firm) {
            return Some(org);
        }
        self.operating_factory_debtor(firm, plant)
    }

    pub(in crate::formal_bootstrap) fn factory_current_dues(&self, day: i64) -> BTreeMap<String, i128> {
        let mut due: BTreeMap<String, i128> = self
            .auctions()
            .pending
            .iter()
            .map(|(org, bills)| (org.clone(), bills.values().map(|b| i128::from(b.amount)).sum()))
            .collect();
        for (_, firm, _, amount) in self.wages.arrears(day) {
            if let Some(org) = self.factory_wage_debtor(firm) {
                *due.entry(org).or_default() += i128::from(amount);
            }
        }
        due
    }

    fn include_liquidation_claims(&self, due: &mut BTreeMap<String, i128>) {
        for claim in self.private_credit().retrofit_default_claims() {
            *due.entry(claim.loan.borrower.clone()).or_default() +=
                i128::from(claim.principal) + i128::from(claim.unpaid_interest);
        }
    }

    pub(in crate::formal_bootstrap) fn factory_invoice_dues(&self, day: i64) -> BTreeMap<String, i128> {
        let mut due = self.factory_current_dues(day);
        self.include_liquidation_claims(&mut due);
        due
    }

    // The normal shift settlement has already run at this same boundary.
    // Revisit only the supported employers, using the original claim IDs and
    // paid amounts. An external wage invoice is not a recorded shift.
    fn retry_guaranteed_wages(&mut self, day: i64, funded: &BTreeSet<String>,
        bills: &mut BTreeMap<String, BTreeMap<String, Claim>>, due: &mut BTreeMap<String, i128>,
    ) -> io::Result<()> {
        let employers: BTreeSet<_> = funded.iter().filter(|id| bills.contains_key(*id))
            .filter_map(|id| self.private_credit().sites.get(id).filter(|site|
                site.status == EnterpriseStatus::Operating && !self.auctions().active.contains_key(id)
                    && !self.private_credit().cases.contains_key(id)).map(|site| site.firm.clone()))
            .collect();
        if employers.is_empty() { return Ok(()); }
        if self.clock.current_day() != day { return Err(invalid("guaranteed payroll outside current day")); }
        self.wages.settle_due(&mut self.ledger, self.clock, |firm| !employers.contains(firm))?;
        let remaining: BTreeMap<_, _> = self.wages.arrears(day).filter(|(_, firm, _, _)| employers.contains(*firm))
            .map(|(id, _, _, amount)| (id, amount)).collect();
        for org in funded {
            let Some(rows) = bills.get_mut(org) else { continue };
            if !self.private_credit().sites.get(org).is_some_and(|s| employers.contains(&s.firm)) { continue; }
            rows.retain(|key, bill| {
                let unpaid = remaining.get(key.as_str()).copied().unwrap_or(0);
                if let Some(total) = due.get_mut(org) { *total -= i128::from(bill.amount - unpaid); }
                bill.amount = unpaid;
                unpaid > 0
            });
        }
        Ok(())
    }

    fn dormant_estates(&mut self, day: i64) -> Vec<String> {
        let credit = self.private_credit();
        let consecutive = day == credit.insolvency_review_day + 1;
        let mut next = BTreeMap::new();
        let mut filings = Vec::new();
        let crisis = self.dynamic_crises.industry_effects(day);
        for (firm, stop) in self.stopped_plant_attributions() {
            if stop.day != day || !unfunded_stop(stop.reason)
                || self.ledger.default_account(firm).is_none_or(|a| a.cash != 0)
                || self.enterprises.industry_daily_batches.get(firm).is_some_and(|n| *n > 0)
            { continue; }
            let Some(plant) = self.auction_factory(firm) else { continue };
            let Some(org) = self.operating_factory_debtor(firm, plant) else { continue };
            let days = if consecutive { self.auctions().idle_reviews.get(firm).copied().unwrap_or(0) } else { 0 } + 1;
            if days < IDLE_GRACE_DAYS { next.insert(firm.clone(), days); continue }
            // Don't liquidate a player's voluntary closure, a sponsored plant, a
            // positive restart opportunity, a pending conversion or an owned deposit.
            // Debt defaults continue to use their own statutory clock/waterfall.
            if self.player_directs(&org) || self.has_owned_equipment(&org) || self.capital_pending(&org)
                || credit.banks().any(|b| b.deposits.get(firm).is_some_and(|n| *n > 0))
                || credit.loans().any(|l| l.order.borrower == org && !l.closed)
                || credit.retrofit_loans().any(|l| l.borrower == org && l.remaining_principal() > 0)
                || self.industrial_opportunity(plant, &crisis).is_none_or(|s|
                    s.can_restart && s.margin > 0. && s.gap > 0.
                    || self.supply_mandate(plant, &org, &s.center).is_some())
            { continue; }
            filings.push(org);
        }
        self.finance.auctions.idle_reviews = next;
        filings
    }

    pub(super) fn review_factory_defaults(&mut self, day: i64) -> io::Result<()> {
        if day <= self.finance.private_credit.insolvency_review_day { return Ok(()); }
        let mut bills = BTreeMap::<String, BTreeMap<String, Claim>>::new();
        for (id, firm, worker, amount) in self.wages.arrears(day) {
            if let Some(org) = self.factory_wage_debtor(firm) {
                bills
                    .entry(org)
                    .or_default()
                    .insert(id.into(), Claim::new(ClaimKind::Wage, worker, amount));
            }
        }
        // Shifts completed before filing may reach their due date while listed.
        for (org, lot) in &mut self.finance.auctions.active {
            if let Some(matured) = bills.remove(org) {
                lot.claims.extend(matured);
            }
        }
        for org in bills.keys() {
            let plant = self.credit_plant(org)?.clone();
            self.register_financed_plant(org, &plant);
        }
        let mut due = self.factory_current_dues(day);
        let loans = self.private_credit().debts_due(day);
        for (org, amount) in &loans {
            *due.entry(org.clone()).or_default() += *amount;
        }
        let mut frozen = BTreeMap::new();
        self.include_liquidation_claims(&mut frozen);
        let mut partial_limit: BTreeMap<_, _> = self.auctions().pending.iter().map(|(id, invoices)|
            (id.clone(), due[id] - invoices.values().map(|bill| i128::from(bill.amount)).sum::<i128>())).collect();
        for id in self.private_credit().filings_if_short(day) {
            partial_limit.insert(id.clone(), 0);
        }
        // A defaulted kit can only be recovered through the estate. Keep
        // the original solvency test and the complete liquidation waterfall.
        for (id, amount) in &frozen { *due.entry(id.clone()).or_default() += *amount; }
        let funded = self.fund_affiliation_guarantees(day, &due, &frozen, &partial_limit)?;
        // A cured external default pays its invoices exactly once.
        for org in self.auctions().pending.keys().cloned().collect::<Vec<_>>() {
            let from = self
                .ledger
                .default_account(&self.private_credit().sites[&org].firm)
                .unwrap();
            if i128::from(from.available) < due[&org] {
                continue;
            }
            let from = from.account_id.to_owned();
            let rows: Vec<_> = self.finance.auctions.pending[&org]
                .iter()
                .map(|(id, c)| {
                    (
                        format!("mature_bill:{id}"),
                        self.ledger.default_account(&c.creditor).unwrap().account_id.to_owned(),
                        id,
                        c,
                    )
                })
                .collect();
            let legs: Vec<_> = rows
                .iter()
                .map(|(id, to, key, c)| PaymentLeg {
                    id,
                    from: &from,
                    to,
                    amount: c.amount,
                    kind: c.kind.payment(),
                    reference: key,
                })
                .collect();
            self.ledger.batch_payment(
                &format!("mature_bills:{org}:{day}"),
                &legs,
                day * MINUTES_PER_DAY,
                &BTreeMap::new(),
            )?;
            self.finance.auctions.pending.remove(&org);
            due.remove(&org);
        }
        self.retry_guaranteed_wages(day, &funded, &mut bills, &mut due)?;
        let dormant = self.dormant_estates(day);
        let mut opened = self.finance.private_credit.review_arrears(&self.ledger, day, &due);
        for org in dormant {
            if self.private_credit().cases.contains_key(&org) || due.get(&org).is_some_and(|n| *n > 0) { continue; }
            let plant = self.credit_plant(&org)?.clone();
            self.register_financed_plant(&org, &plant);
            let credit = &mut self.finance.private_credit;
            let site = credit.sites.get_mut(&org).unwrap();
            site.status = EnterpriseStatus::Administration;
            site.employed = 0;
            credit.cases.insert(org.clone(), BankruptcyCase {
                dormant_filing: true, organization: org.clone(), opened_day: day,
                workers_at_filing: site.staffed_positions, ..BankruptcyCase::default()
            });
            opened.push(org);
        }
        self.capture_estate_equity()?;
        self.cascade_insolvent_assets()?;
        self.suspend_estate_mandates(&opened, day)?;
        for org in opened {
            let plant = self.credit_plant(&org)?.clone();
            let firm = plant.firm();
            let market = self.credit_center(&plant)?;
            let pm = self
                .enterprises
                .lines
                .get(&firm)
                .map_or_else(|| plant.recipe.clone(), |l| l.state.current_id().into());
            let priority = self
                .auctions()
                .laws
                .get(&plant.polity)
                .copied()
                .unwrap_or_default()
                .priority;
            let initial_condition = self.auctions().last_sale(&firm).map_or(10000, |l| l.condition(day));
            let replacement = self.estate_replacement(&org)?;
            let loans = self
                .private_credit()
                .loans()
                .filter(|l| l.order.borrower == org && !l.closed)
                .map(|l| l.order.id.clone())
                .chain(self.private_credit().retrofit_default_claims()
                    .filter(|c| c.loan.borrower == org).map(|c| c.loan.kit.clone()))
                .collect();
            self.ledger.retire_factory_operator(&org)?;
            self.begin_enterprise_liquidation(&org)?;
            self.finance.auctions.idle_reviews.remove(&firm);
            self.enterprises.industry_staffed_positions.remove(&firm);
            self.enterprises.industry_restart_limits.remove(&firm);
            let mut claims = self.finance.auctions.pending.remove(&org).unwrap_or_default();
            claims.extend(bills.remove(&org).unwrap_or_default());
            self.finance.auctions.active.insert(
                org.clone(),
                Lot {
                    market,
                    polity: plant.polity.clone(),
                    firm,
                    pm,
                    listed: day,
                    replacement,
                    initial_condition,
                    priority,
                    claims,
                    loans,
                    inventory: BTreeMap::new(),
                    prepaid: BTreeMap::new(),
                    sale: None,
                },
            );
            self.report_firm(
                format!("bankruptcy:{org}:{day}"),
                &org,
                None,
                "破产清算",
                if self.private_credit().cases[&org].dormant_filing {
                    "厂务久停，无资复业，厂产挂牌。"
                } else { "连续三十日无力清偿到期款项，工人遣散，厂产挂牌。" }.into(),
            );
        }
        Ok(())
    }
}

impl InitialWorld {
    // Legacy acquisitions stay in the operator's portfolio. Their installed
    // capacity and remaining stocks pass to the new owner with the company.
    fn estate_replacement(&self, org: &str) -> io::Result<i64> {
        let credit = self.private_credit();
        let case = credit.cases.get(org).ok_or_else(|| invalid("missing estate"))?;
        let mut lines = 0;
        for id in std::iter::once(org).chain(case.controlled_sites.iter().map(String::as_str)) {
            let site = credit.sites.get(id).ok_or_else(|| invalid("missing estate asset"))?;
            if !(1..=1000).contains(&site.peak_capacity) {
                return Err(invalid("invalid estate capacity"));
            }
            lines += site.peak_capacity;
        }
        Ok(lines * super::credit_world::EQUIPMENT_PER_BATCH)
    }

    // A plant bids from its operating account. An investment group must use
    // its own funded association purse, never a bank's deposit reserves.
    fn eligible_trade_buyer(&self, lot: &Lot, owner: &str) -> bool {
        if let Some(peer) = self.auction_factory(owner) {
            return owner != lot.firm && self.auction_factory(&lot.firm)
                .is_some_and(|plant| plant.recipe == peer.recipe);
        }
        self.organization_directory.rows.get(owner).is_some_and(|org|
            org.kind == OrganizationKind::Conglomerate
                && self.ledger.org_fund(&crate::formal_bootstrap::market_party::OrgId::new(owner)
                    .expect("registered organization ID")).is_some())
    }

    /// An institutional shareholder's existing funded organization, not a
    /// second account or a new physical factory. Walk only actual transfers;
    /// never confer control on a former proprietor or a circular holding.
    pub(in crate::formal_bootstrap) fn corporate_estate_controller(&self, target: &str)
        -> Option<String> {
        self.ultimate_auction_owner(target, None).filter(|org| org != target)
    }

    pub(in crate::formal_bootstrap) fn direct_estate_owner(&self, org: &str) -> Option<String> {
        if let Some(owners) = self.mixed_capital(org) {
            let total = owners.values().sum::<u64>();
            let owner = owners.iter().find_map(|(key, &weight)| (weight > total / 2 && !key.is_empty()).then_some(key))?;
            return self.auction_factory(owner).map(|p| p.organization())
                .or_else(|| self.org_registry.reporting_row(owner).map(|r| r.id().as_str().to_owned()));
        }
        let equity = self.enterprises.equity.get(org)?;
        let owner = equity.shares.iter().find_map(|(owner, &bp)| (bp > 5000).then_some(owner))?;
        self.auction_factory(owner).map(|p| p.organization())
            .or_else(|| self.org_registry.reporting_row(owner).map(|r| r.id().as_str().to_owned()))
    }

    fn auction_management_parent(&self, org: &str) -> Option<String> {
        let equity = self.enterprises.equity.get(org)?;
        let firm = self.organization(org)?.firm.as_deref()?;
        let sale = self.auctions().last_sale(firm)?.sale.as_ref()?;
        if sale.public || sale.buyer != equity.manager || !equity.shares.contains_key(&sale.buyer) {
            return None;
        }
        self.auction_factory(&sale.buyer).map(|p| p.organization())
            .or_else(|| self.organization_directory.rows.get(&sale.buyer)
                .filter(|o| o.kind == OrganizationKind::Conglomerate).map(|o| o.id.clone()))
    }

    fn ultimate_auction_owner(&self, target: &str, barred: Option<&str>) -> Option<String> {
        let mut org = target.to_owned();
        let mut seen = BTreeSet::new();
        while seen.insert(org.clone()) {
            if barred == Some(org.as_str()) || self.removed_factory(&org) || self.private_credit().sites.get(&org)
                .is_some_and(|s| s.status != EnterpriseStatus::Operating) { return None; }
            let parent = self.auction_management_parent(&org);
            match parent {
                Some(parent) => org = parent,
                None => return Some(org),
            }
        }
        None
    }

    fn trade_bid(&self, borrower: &str, lot: &Lot, day: i64) -> Option<Sale> {
        let credit = self.private_credit();
        let estate = credit.cases.get(borrower)?;
        let ask = lot.ask(day);
        let ceiling = lot.replacement * lot.condition(day) / 10_000;
        let mut bills = self.factory_invoice_dues(day);
        for (org, due) in credit.debts_due(day) {
            *bills.entry(org).or_default() += due;
        }
        let recipe=&self.auction_factory(&lot.firm)?.recipe;
        let peers = self.enterprise_opening.industry.values()
            .chain(self.enterprises.construction.registered_plants()).filter_map(|plant| {
            if &plant.recipe!=recipe { return None; }
            let firm = plant.firm();
            if firm==lot.firm || self.enterprises.stopped.contains(&firm)
                || self.enterprises.construction.removed(&firm) {
                return None;
            }
            let org = plant.organization();
            if !self.organization_operating(&org) || self.player_directs(&org)
                || self.ultimate_auction_owner(&org, Some(borrower)).is_none()
                || credit.sites.get(&org).is_some_and(|s| s.status != EnterpriseStatus::Operating
                    || s.illiquid_days > 0)
                || estate.controlled_sites.contains(&org) { return None; }
            let cash = self.ledger.default_account(&firm)?;
            if cash.account_id != plant.account() { return None; }
            let free = i64::try_from((i128::from(cash.available)
                - bills.get(&org).copied().unwrap_or_default()).max(0)).ok()?;
            Some((firm, free, self.credit_center(plant).ok()? != lot.market))
        });
        let groups = self.organization_directory.rows.values()
            .filter(|org| org.kind == OrganizationKind::Conglomerate)
            .filter_map(|org| {
                let id = org.id.as_str();
                if self.organization(id).is_none() || self.player_directs(id)
                    || self.civic_leader(id) == Some(self.player.as_str())
                    || self.civic_chapter(id).is_some_and(|c| c.state !=
                        super::super::organization_registration::lifecycle::CivicState::Active) {
                    return None;
                }
                let cash = self.organization_fund(id)?;
                let cross = org.unit != lot.polity || self.stock_center(&org.unit, &org.place) != lot.market;
                Some((id.to_owned(), cash.available, cross))
            });
        peers.chain(groups).filter_map(|(buyer, free, cross_market)| {
            if estate.equity_snapshot.as_ref().is_some_and(|s| s.contains_key(&buyer))
                || estate.par_subscriptions.as_ref().is_some_and(|(_, s)| s.contains_key(&buyer)) { return None; }
            // Pay the winning price AND fund the old plant's restart account.
            // The balance left with the buyer still backs its own operations.
            let price = (free / 4).min(ceiling);
            (price >= ask).then(|| Sale { buyer, price, day, public: false, cross_market })
        }).max_by(|a, b| a.price.cmp(&b.price).then_with(|| b.buyer.cmp(&a.buyer)))
    }

    fn best_bid(&self, org: &str, day: i64) -> Option<Sale> {
        let lot = &self.auctions().active[org];
        let ask = lot.ask(day);
        let ceiling = lot.replacement * lot.condition(day) / 10000;
        let old = &self.private_credit().cases[org].equity_snapshot;
        // Household capital puts at most a quarter of free cash at risk.
        // Reserve a further tenth of the winning price for reopening payroll.
        let private = self
            .named_people()
            .filter_map(|person| {
                if person == self.player
                    || self.estates.settled(person)
                    || old.as_ref().is_some_and(|s| s.contains_key(person))
                {
                    return None;
                }
                let cash = self.ledger.default_account(person)?.available;
                let price = (cash / 4).min(ceiling);
                if price < ask || self.person_age_years(person).ok()? < 18 {
                    return None;
                }
                Some(Sale {
                    buyer: person.into(),
                    price,
                    day,
                    public: false,
                    cross_market: self.market_unit_for_person(person) != Some(lot.polity.as_str())
                        || self.stock_center(&lot.polity, self.current_place(person)?) != lot.market,
                })
            })
            .max_by(|a, b| a.price.cmp(&b.price).then_with(|| b.buyer.cmp(&a.buyer)));
        if let Some(best) = private.into_iter().chain(self.trade_bid(org, lot, day))
            .max_by(|a, b| a.price.cmp(&b.price).then_with(|| b.buyer.cmp(&a.buyer))) {
            return Some(best);
        }
        if !self.auctions().laws.get(&lot.polity).is_some_and(|l| l.state_ownership) {
            return None;
        }
        let buyer = &self.government_scaffold_for_polity(&lot.polity)?.organization;
        if self.player_directs(buyer) || self.discretionary_cash(buyer) < ask + ask / 10 {
            return None;
        }
        Some(Sale {
            buyer: buyer.clone(),
            price: ask,
            day,
            public: true,
            cross_market: false,
        })
    }

    pub(super) fn settle_auction(&mut self, org: &str, day: i64) -> io::Result<()> {
        // A previously paid conversion can finish while the plant is idle.
        let firm = &self.finance.auctions.active[org].firm;
        if let Some(line) = self.enterprises.lines.get(firm) {
            self.finance.auctions.active.get_mut(org).unwrap().pm = line.state.current_id().into();
        }
        self.liquidate_enterprise_assets(org, org, day)?;
        let lot = &self.auctions().active[org];
        let firm = lot.firm.clone();
        let listed = lot.listed;
        let account = self.ledger.default_account(&firm).unwrap().account_id.to_owned();
        if day > listed && lot.sale.is_none() {
            if let Some(sale) = self.best_bid(org, day) {
                let from = self.ledger.equity_account(&sale.buyer).unwrap().account_id.to_owned();
                let credit = &mut self.finance.private_credit;
                if credit.cases[org].proceeds > MAX_AMOUNT - sale.price {
                    return Err(invalid("auction exceeds bounds"));
                }
                if !credit.pay(
                    &mut self.ledger,
                    &format!("auction:{org}:{listed}"),
                    &from,
                    &account,
                    sale.price,
                    day * MINUTES_PER_DAY,
                    "asset_trade",
                    org,
                )? {
                    return Err(invalid("duplicate auction"));
                }
                credit.cases.get_mut(org).unwrap().proceeds += sale.price;
                self.finance.auctions.active.get_mut(org).unwrap().sale = Some(sale);
            }
        }
        let lot = self.finance.auctions.active.get_mut(org).unwrap();
        let credit = &mut self.finance.private_credit;
        // Recognize deficiencies now; every later payment reverses exactly
        // the paid portion of that creditor's loss, without new money.
        credit.distribute_claims(&mut self.ledger, org, day, true, Some((lot, &mut self.wages)))?;
        let Some(sale) = lot.sale.clone() else { return Ok(()) };
        credit.return_estate_equity(&mut self.ledger, org, day)?;
        let from = self.ledger.equity_account(&sale.buyer).unwrap().account_id.to_owned();
        credit.pay(
            &mut self.ledger,
            &format!("restart:{org}:{listed}"),
            &from,
            &account,
            sale.price / 10,
            day * MINUTES_PER_DAY,
            "equity_issue",
            org,
        )?;
        let site = credit.sites.get_mut(org).unwrap();
        site.status = EnterpriseStatus::Operating;
        site.illiquid_days = 0;
        site.daily_capacity = site.peak_capacity;
        site.retained_workers_bp = 10000;
        // The local buyer may only have funded part of the offered stock.
        // Transfer unsold inputs with the plant. Retire exactly the sold
        // offsets from opening lots, then from paid purchases.
        lot.inventory = std::mem::take(&mut site.disposed_materials_milli);
        let base = self.enterprise_opening.industry.get(&firm)
            .or_else(|| self.enterprises.workshops.get(&firm).map(|w| &w.plant))
            .or_else(|| self.enterprises.construction.plant(&firm)).ok_or_else(|| invalid("unknown auctioned facility"))?;
        let plant = self.enterprises.lines.get(&firm).map_or(base, |l| &l.plant);
        let mut remaining = self
            .enterprises
            .material_stock(&firm)
            .cloned()
            .unwrap_or_else(|| plant.initial_materials().clone());
        for (good, &sold) in &lot.inventory {
            let mut excess = sold;
            if let Some(opening) = remaining.get_mut(good) {
                let n = excess.min(*opening);
                *opening -= n;
                excess -= n;
            }
            if excess > 0 {
                let prepaid = site
                    .prepaid_materials_milli
                    .get_mut(good)
                    .filter(|q| **q >= excess)
                    .ok_or_else(|| invalid("sale exceeds funded inventory"))?;
                *prepaid -= excess;
                lot.prepaid.insert(good.clone(), excess);
            }
        }
        if !remaining.is_empty() {
            self.enterprises
                .industry_materials_milli
                .get_or_insert_with(BTreeMap::new)
                .insert(firm.clone(), remaining);
        }
        self.enterprises.stopped.remove(&firm);
        self.enterprises.equity.insert(org.into(), sale.equity());
        let mut case = credit.cases.remove(org).unwrap();
        case.resolved_day = Some(day);
        case.acquirer = Some(sale.buyer.clone());
        let book = &mut self.finance.auctions;
        for id in &case.controlled_sites {
            let asset = credit
                .sites
                .get_mut(id)
                .ok_or_else(|| invalid("missing controlled plant"))?;
            asset.status = EnterpriseStatus::Acquired;
            asset.liquidation_estate = None;
            asset.daily_capacity = (asset.peak_capacity * 7 / 10).max(1);
            if let Some(carry) = credit.site_carry.get_mut(id) { carry.takeover_peak = None; }
            asset.retained_workers_bp = 6000;
            self.enterprises.stopped.remove(&asset.firm);
            book.owners.insert(asset.firm.clone(), book.sold.len());
            if let Some(line) = self.enterprises.lines.get_mut(&asset.firm) {
                line.project_salin_transfer(credit, self.economic_opening.industry_still_credit());
            }
        }
        book.owners.insert(firm, book.sold.len());
        book.sold.push((book.active.remove(org).unwrap(), case));
        self.retire_estate_mandate(org, day);
        if sale.buyer.starts_with("person:") {
            self.record_capital_appointment(org, &sale.buyer);
        }
        self.trim_auction_reports()
    }
}

impl Sale {
    pub(crate) fn equity(&self) -> EnterpriseEquity {
        EnterpriseEquity {
            manager: self.buyer.clone(),
            shares: BTreeMap::from([(self.buyer.clone(), 10000)]),
        }
    }
}

impl InitialWorld {
    pub(super) fn validate_auctions(&self) -> io::Result<()> {
        let book = self.auctions();
        let credit = self.private_credit();
        let day = self.clock.current_day();
        let fail = || invalid("invalid factory claims, auction or funded ownership");
        // Daily production precedes commissioning. A new plant's first possible
        // stopped shift is the next day. A later demolition preserves its past.
        use crate::formal_bootstrap::ConstructionPhase::{Completed, Removed};
        let commissioned: BTreeMap<_, _> = self.construction_records().filter_map(|r| {
            let firm = r.economy.as_ref()?.plant.firm();
            let opened = r.transitions.iter().find(|t| t.phase == Completed)?.minute / MINUTES_PER_DAY;
            let removed = r.transitions.last().filter(|t| t.phase == Removed).map(|t| t.minute / MINUTES_PER_DAY);
            Some((firm, (opened, removed)))
        }).collect();
        for (firm, &days) in &book.idle_reviews {
            if !(1..IDLE_GRACE_DAYS).contains(&days) { return Err(fail()); }
            if self.enterprise_opening.industry.contains_key(firm) { continue; }
            let &(opened, removed) = commissioned.get(firm).ok_or_else(fail)?;
            let review = credit.insolvency_review_day;
            if review - opened < i64::from(days) || removed.is_some_and(|d| d < review)
                || self.stopped_plant_attributions().get(firm).is_none_or(|stop|
                    stop.day != review || !unfunded_stop(stop.reason))
                || self.enterprises.industry_daily_batches.get(firm).is_some_and(|n| *n > 0)
            { return Err(fail()); }
        }
        let mut index = BTreeMap::new();
        let mut keys = BTreeSet::new();

        keys.extend(book.archive.spent_claims.iter().chain(book.archive.losses.keys()));
        let mut losses:BTreeMap<_,_> = book.archive.losses.iter().filter(|(key,_)|key.starts_with("work:"))
            .map(|(key,(firm,c))|(key.as_str(),(firm.as_str(),c.creditor.as_str(),c.written_off))).collect();
        if book.laws.keys().any(|p| !self.macro_economy.markets().contains_key(p)) {
            return Err(fail());
        }
        for (org, bills) in &book.pending {
            let site = credit.sites.get(org).ok_or_else(fail)?;
            if site.status != EnterpriseStatus::Operating || bills.is_empty() || site.illiquid_days >= 30 {
                return Err(fail());
            }
            for (key, b) in bills {
                if !keys.insert(key)
                    || key.starts_with("work:")
                    || key.is_empty()
                    || !(1..=MAX_AMOUNT).contains(&b.amount)
                    || b.paid != 0
                    || b.written_off != 0
                    || self.ledger.default_account(&b.creditor).is_none()
                    || b.creditor == site.firm
                {
                    return Err(fail());
                }
            }
        }
        for (i, (l, c)) in book.sold.iter().enumerate() {
            let s = l.sale.as_ref().ok_or_else(fail)?;
            let org = &c.organization;
            let payer = self.ledger.equity_account(&s.buyer).ok_or_else(fail)?;
            let firm = self.ledger.default_account(&l.firm).ok_or_else(fail)?;
            if !(30..=day).contains(&l.listed)
                || s.day <= l.listed
                || s.day > day
                || !(1..=MAX_AMOUNT / 10000).contains(&l.replacement)
                || c.resolved_day != Some(s.day)
                || c.acquirer.as_ref() != Some(&s.buyer)
                || s.price < l.ask(s.day)
                || !(2000..=10000).contains(&l.initial_condition)
                || s.price > l.replacement * l.condition(s.day) / 10000
                || s.public && (s.cross_market || s.price != l.ask(s.day))
                || s.public
                    != self
                        .government_scaffold_for_polity(&l.polity)
                        .is_some_and(|g| g.organization == s.buyer)
                || !s.public && !self.identities.contains_key(&s.buyer) && !self.eligible_trade_buyer(l, &s.buyer)
                || commissioned.get(&s.buyer).is_some_and(|(opened,removed)|
                    *opened>s.day || removed.is_some_and(|d|d<s.day))
                || l.prepaid
                    .iter()
                    .any(|(g, n)| *n < 0 || *n > l.inventory.get(g).copied().unwrap_or(0))
                || l.inventory.values().any(|n| !(1..=MAX_AMOUNT).contains(n))
            {
                return Err(fail());
            }
            for (prefix, amount, kind) in [
                ("auction", s.price, "asset_trade"),
                ("restart", s.price / 10, "equity_issue"),
            ] {
                let id = format!("private_credit:{prefix}:{org}:{}", l.listed);
                if !self
                    .ledger
                    .has_payment(&id, payer.account_id, firm.account_id, amount, kind, org)
                    || self.ledger.payment_minute(&id) != Some(s.day * MINUTES_PER_DAY)
                {
                    return Err(fail());
                }
            }
            for id in &c.controlled_sites {
                let site = credit.sites.get(id).ok_or_else(fail)?;
                if !site.original_equity_extinguished {
                    return Err(fail());
                }
                index.insert(site.firm.clone(), i);
            }
            index.insert(l.firm.clone(), i);
        }
        if index != book.owners {
            return Err(fail());
        }
        for (org, lot) in &book.active {
            let site = credit.sites.get(org).ok_or_else(fail)?;
            let plant = self.credit_plant(org)?;
            if site.status != EnterpriseStatus::Liquidating
                || !lot.inventory.is_empty()
                || !lot.prepaid.is_empty()
                || lot.sale.is_some()
                || !credit.cases.contains_key(org)
                || site.illiquid_days != if credit.cases[org].dormant_filing { 0 } else { 30 }
                || !(1..=1000).contains(&site.peak_capacity)
                || lot.replacement != self.estate_replacement(org)?
                || !site.equipment_disposals.is_empty()
                || lot.market != self.credit_center(plant)?
                || lot.pm
                    != self
                        .enterprises
                        .lines
                        .get(&site.firm)
                        .map_or(plant.recipe.as_str(), |l| l.state.current_id())
            {
                return Err(fail());
            }
        }
        let mut loan_ids:BTreeSet<_> = book.archive.loans.keys().collect();
        let mut condition:BTreeMap<_,_> = book.archive.sites.iter().map(|(org,s)|(org,s.condition)).collect();
        for (lot, case) in book
            .sold
            .iter()
            .map(|(l, c)| (l, c))
            .chain(book.active.iter().map(|(id, l)| (l, &credit.cases[id])))
        {
            let org = &case.organization;
            let plant = self.credit_plant(org)?;
            if case.dormant_filing {
                let opened = if self.enterprise_opening.industry.contains_key(&lot.firm) {
                    0
                } else {
                    let &(opened, removed) = commissioned.get(&lot.firm).ok_or_else(fail)?;
                    if removed.is_some_and(|d| d < lot.listed) { return Err(fail()); }
                    opened
                };
                if lot.listed.saturating_sub(opened) < i64::from(IDLE_GRACE_DAYS) { return Err(fail()); }
            }
            if lot.firm != plant.firm()
                || lot.polity != plant.polity
                || lot.listed != case.opened_day
                || !(30..=day).contains(&lot.listed)
                || case.workers_released != case.workers_at_filing
                || lot.initial_condition != condition.get(org).copied().unwrap_or(10000)
                || !(1..=MAX_AMOUNT / 10000).contains(&lot.replacement)
                || lot.pm.is_empty()
                || lot.market.is_empty()
                || case.workers_retained != 0
                || case.equity_snapshot.is_none()
                || case.workers_at_filing < 0
            {
                return Err(fail());
            }
            condition.insert(org, lot.condition(day));
            let mut loss = 0i128;
            for id in &lot.loans {
                if let Some(kit) = credit.retrofits.get(id) {
                    if !loan_ids.insert(id) || kit.borrower != *org || kit.estate_day != Some(lot.listed)
                        || credit.loans.contains_key(id) { return Err(fail()); }
                    loss += i128::from(kit.written_off());
                    continue;
                }
                let loan = credit.loans.get(id).ok_or_else(fail)?;
                if !loan_ids.insert(id) || loan.order.borrower != *org || !loan.closed {
                    return Err(fail());
                }
                loss += i128::from(loan.written_off);
            }
            if loss != i128::from(case.principal_written_off) {
                return Err(fail());
            }
            for (key, b) in &lot.claims {
                let recipient = self.ledger.default_account(&b.creditor).ok_or_else(fail)?;
                if !keys.insert(key)
                    || !(1..=MAX_AMOUNT).contains(&b.amount)
                    || !(0..=b.amount).contains(&b.paid)
                    || b.written_off != b.amount - b.paid
                    || key.starts_with("work:") && b.kind != ClaimKind::Wage
                {
                    return Err(fail());
                }
                if key.starts_with("work:") && b.written_off > 0 {
                    losses.insert(key.as_str(), (lot.firm.as_str(), b.creditor.as_str(), b.written_off));
                }
                let paid: i128 = credit
                    .flows
                    .values()
                    .filter(|f| {
                        f.id.starts_with("private_credit:claim:")
                            && f.reference == *key
                            && f.from == plant.account()
                            && f.to == recipient.account_id
                            && f.kind == b.kind.payment()
                    })
                    .map(|f| i128::from(f.amount))
                    .sum();
                if paid != i128::from(b.paid) {
                    return Err(fail());
                }
            }
            if let Some(s) = &lot.sale {
                let flows = || {
                    credit.flows.values().filter(|f| {
                        f.reference == *org && (lot.listed..=s.day).contains(&(f.minute / MINUTES_PER_DAY))
                    })
                };
                let recovered: i128 = credit
                    .flows
                    .values()
                    .filter(|f| f.id.starts_with("private_credit:recovery:") && lot.loans.contains(&f.reference))
                    .map(|f| i128::from(f.amount))
                    .sum();
                if recovered != i128::from(case.principal_recovered) {
                    return Err(fail());
                }
                let inventory: i128 = flows()
                    .filter(|f| f.id.starts_with("private_credit:inventory:"))
                    .map(|f| i128::from(f.amount))
                    .sum();
                let equity: i128 = flows()
                    .filter(|f| f.kind == "estate_equity_return")
                    .map(|f| i128::from(f.amount))
                    .sum();
                if inventory + i128::from(s.price) != i128::from(case.proceeds)
                    || equity != i128::from(case.equity_returned) + i128::from(case.unclaimed_equity)
                    || equity > 0 && (loss > 0 || lot.claims.values().any(|c| c.written_off > 0))
                {
                    return Err(fail());
                }
            }
        }
        self.wages.validate_estate_losses(&losses, &book.archive.wage_loss_opening)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "auction_tests.rs"]
mod tests;
