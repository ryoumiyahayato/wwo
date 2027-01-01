//! Government receipts and debt service in the formal ledger's minor denomination.
use super::{
    ai::Assessment,
    bulk_trade::TradePolicy,
    invalid, local_id,
    organization_diplomacy::{DiplomaticOrder, PeacePayment, DIPLOMACY_WINDOW},
    InitialWorld, MINUTES_PER_DAY,
};
use crate::formal_ledger::{producer_clearing::wide_tax_amount, Ledger, MAX_AMOUNT};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

const BP: i64 = 10_000;

#[path = "formal_currency/banknotes.rs"]
pub mod banknotes;
#[path = "formal_finance/corridor_works.rs"]
pub mod corridor_works;
#[path = "formal_finance/sovereign_spread.rs"]
mod sovereign_spread;
#[path = "formal_finance/settlement_pacts.rs"]
mod settlement_pacts;
#[path = "formal_finance/effective_demand.rs"]
mod effective_demand;
#[path = "formal_finance/private_credit.rs"]
pub mod private_credit;
#[path = "formal_finance/retrofit_loan.rs"]
pub mod retrofit_loan;
#[path = "formal_finance/personal_market.rs"]
pub mod personal_market;
#[path = "formal_finance/auction.rs"]
pub mod auction;
#[path = "formal_finance/armories.rs"]
pub(super) mod armories;
#[path = "formal_finance/bankruptcy.rs"]
mod bankruptcy;
#[path = "formal_finance/institution_clearing.rs"]
pub mod institution_clearing;
#[path = "formal_finance/trade_bills.rs"]
mod trade_bills;
#[path = "formal_finance/credit_world.rs"]
mod credit_world;
#[path = "formal_finance/rolling_credit.rs"]
mod rolling_credit;
#[path = "formal_finance/labor_insurance.rs"]
mod labor_insurance;
#[path = "formal_finance/parliament.rs"]
mod parliament;
#[path = "formal_finance/credit_liquidation.rs"]
mod credit_liquidation;
#[path = "formal_finance/credit_resolution.rs"]
mod credit_resolution;
#[path = "formal_finance/credit_validation.rs"]
mod credit_validation;
#[path = "formal_finance/credit_orders.rs"]
mod credit_orders;
pub use credit_orders::PrivateFinanceOrder;
#[cfg(test)]
#[path = "formal_finance/credit_tests.rs"]
pub(super) mod credit_tests;
#[cfg(test)]
#[path = "formal_finance/credit_audit_investment_tests.rs"]
mod credit_audit_investment_tests;
#[cfg(test)]
#[path = "formal_finance/credit_audit_estate_tests.rs"]
mod credit_audit_estate_tests;
#[cfg(test)]
#[path = "formal_finance/credit_audit_operator_tests.rs"]
mod credit_audit_operator_tests;
#[cfg(test)]
#[path = "formal_finance/credit_stress.rs"]
pub(in crate::formal_bootstrap) mod credit_stress;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TaxRates {
    pub domestic_bp: u16,
    pub import_bp: u16,
}

impl Default for TaxRates {
    // Simulation assumptions per assessment, not historical statutory rates.
    fn default() -> Self {
        Self {
            domestic_bp: 10,
            import_bp: 500,
        }
    }
}

impl TaxRates {
    fn valid(self) -> bool {
        self.domestic_bp <= 10_000 && self.import_bp <= 10_000
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BondPurpose {
    War,
    Construction,
    Settlement,
    Demand,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BondOrder {
    pub id: String,
    pub government: String,
    pub investor: String,
    pub purpose: BondPurpose,
    pub principal: i64,
    /// Simple coupon per period. Principal is payable on the final coupon date.
    pub coupon_bp: u16,
    pub period_days: u32,
    pub periods: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reparations {
    pub installment: i64,
    pub period_days: u32,
    pub periods: u32,
}

fn schedule_valid(day: i64, interval: u32, periods: u32) -> bool {
    interval > 0
        && periods > 0
        && u64::try_from(day)
            .ok()
            .and_then(|start| start.checked_add(u64::from(interval) * u64::from(periods)))
            .is_some_and(|end| end <= u64::from(u32::MAX))
}

impl Reparations {
    pub(super) fn validate(&self, day: i64) -> io::Result<()> {
        if self.installment <= 0
            || !schedule_valid(day, self.period_days, self.periods)
            || i128::from(self.installment) * i128::from(self.periods) > i128::from(MAX_AMOUNT)
        {
            return Err(invalid("invalid peace reparation schedule"));
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct IssuedBond {
    order: BondOrder,
    minute: i64,
}

/// The signed obligation is independent of the bounded diplomatic news window.
/// Principal already paid is proved by retained treasury receipts, not this row.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct PeaceTerm {
    sequence: u64,
    minute: i64,
    payer: String,
    payee: String,
    payment: PeacePayment,
}

/// Minimal evidence that a still-displayed peace term has already closed.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ClosedPeace {
    reference: String,
    signed_minute: i64,
    expired_unpaid: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Finance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    currency: Option<banknotes::Book>,
    // Net fiscal assets include older unlocated balances. Only verified
    // warehouse stock may satisfy a military request.
    #[serde(skip)]
    pub(super) government_stores_milli: BTreeMap<String, BTreeMap<String, i64>>,
    // None is a save predating issue records. Only its itemized bills can
    // establish locations. An empty current book is still serialized.
    #[serde(default)]
    pub(super) treasury_armories: Option<armories::Armories>,
    #[serde(default)]
    pub(crate) private_credit: private_credit::PrivateCredit,
    #[serde(default)]
    pub(crate) auctions: auction::AuctionBook,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weekly_shortages: Option<rolling_credit::WeeklyShortages>,
    // One close per economic unit and dependent treasury, never one row per day.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    imperial_closes: BTreeMap<String, BTreeMap<String, ImperialClose>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    works: BTreeMap<String, corridor_works::CorridorWork>,
    #[serde(default,skip_serializing_if="corridor_works::roads::Book::empty")]
    roads:corridor_works::roads::Book,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    displaced_works: Vec<corridor_works::DisplacedWork>,
    #[serde(default, skip_serializing_if = "super::minerals::development::Development::is_empty")]
    pub(super) resource_works: super::minerals::development::Development,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    customs_pledges: BTreeMap<String, sovereign_spread::CustomsPledge>,
    rates: BTreeMap<String, TaxRates>,
    bonds: BTreeMap<String, IssuedBond>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pacts: BTreeMap<u64, settlement_pacts::Pact>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    demand:BTreeMap<String,effective_demand::Purchase>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    past_defaults: BTreeMap<String, u16>,
    // Legacy only. New saves retain terms and receipts together until closure.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    paid_peace: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    peace_terms: Option<BTreeMap<String, PeaceTerm>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    closed_peace: BTreeMap<u64, ClosedPeace>,
    // Assessed at entry. Unpaid duty retains the jurisdiction and rate at entry.
    customs_due: BTreeMap<String, BTreeMap<String, i64>>,
    // Durable turnover checkpoints and change-of-jurisdiction-safe claims.
    // None identifies a pre-turnover-tax save, not an unassessed opening day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    domestic_tax: Option<DomesticTaxes>,
    // The world cannot be saved between retail close and the day's funding.
    #[serde(skip)]
    domestic_sales_to_fund: BTreeMap<String, i128>,
    // Terms come from funded issues and concluded peace orders. Payments and
    // defaults are reconstructed from the formal ledger and the world clock.
    #[serde(skip)]
    debts: BTreeMap<String, Debt>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct DomesticTaxes {
    accrued_through: i64,
    centers: BTreeMap<String, DomesticTaxCenter>,
    closed_through: BTreeMap<String, i64>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct DomesticTaxCenter {
    #[serde(default, with = "wide_tax_amount")]
    posted_sales: i128,
    claims: BTreeMap<String, DomesticTaxClaim>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct DomesticTaxClaim {
    #[serde(default, with = "wide_tax_amount")]
    payable: i128,
    // A's tax cash may never be redirected to B after B takes the district.
    #[serde(default)]
    escrowed: i64,
    remainder_bp: u16,
}

impl DomesticTaxCenter {
    fn due(&self) -> Option<i128> {
        self.claims.values().try_fold(0_i128, |sum, claim| sum.checked_add(claim.payable))
    }

    fn escrowed(&self) -> i128 {
        self.claims.values().map(|claim| i128::from(claim.escrowed)).sum::<i128>()
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct ImperialClose {
    #[serde(default)] day: i64,
    #[serde(default)] remitted: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")] locally_retained: Option<i64>,
}

impl Default for Finance {
    fn default() -> Self {
        Self {
            currency: None,
            government_stores_milli: BTreeMap::new(),
            treasury_armories: Some(BTreeMap::new()),
            private_credit: Default::default(),
            auctions: Default::default(),
            weekly_shortages: None,
            imperial_closes: BTreeMap::new(),
            works: BTreeMap::new(),
            roads:Default::default(),
            displaced_works: Vec::new(),
            resource_works: Default::default(),
            customs_pledges: BTreeMap::new(),
            rates: BTreeMap::new(),
            bonds: BTreeMap::new(),
            pacts: BTreeMap::new(),
            demand:BTreeMap::new(),
            past_defaults: BTreeMap::new(),
            paid_peace: BTreeMap::new(),
            peace_terms: Some(BTreeMap::new()),
            closed_peace: BTreeMap::new(),
            customs_due: BTreeMap::new(),
            domestic_tax: Some(DomesticTaxes::default()),
            domestic_sales_to_fund: BTreeMap::new(),
            debts: BTreeMap::new(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct FiscalStanding {
    pub credit_bp: u16,
    pub under_pressure: bool,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct DebtPayments {
    pub interest: i64,
    pub principal: i64,
}

/// Deferred principal and coupon keep their original creditor and kind.
const BOND_WORKOUT_GRACE_DAYS: i64 = 90;
const BOND_WORKOUT_INSTALLMENT_DAYS: i64 = 90;
const BOND_WORKOUT_INSTALLMENTS: i64 = 4;

#[derive(Clone, Copy)]
struct BondWorkout {
    starts: i64,
    paid_at_start: DebtPayments,
}

struct Debt {
    government: String,
    creditor_account: String,
    start_day: i64,
    interval: u32,
    periods: u32,
    interest_per_period: i64,
    principal_per_period: i64,
    maturity_principal: i64,
    paid: DebtPayments,
    defaulted: bool,
    workout: Option<BondWorkout>,
}

impl Debt {
    fn contractual_due(&self, day: i64) -> DebtPayments {
        let n = if self.interval == 0 {
            // Only funded immediate peace payments use a zero interval.
            i64::from(day >= self.start_day)
        } else {
            ((day - self.start_day).max(0) / i64::from(self.interval)).min(i64::from(self.periods))
        };
        DebtPayments {
            interest: self.interest_per_period * n,
            principal: self.principal_per_period * n
                + if n == i64::from(self.periods) {
                    self.maturity_principal
                } else {
                    0
                },
        }
    }

    fn maturity_day(&self) -> i64 {
        self.start_day + i64::from(self.interval) * i64::from(self.periods)
    }

    fn begin_workout(&mut self, day: i64) {
        let starts = self.maturity_day() + BOND_WORKOUT_GRACE_DAYS;
        if self.maturity_principal > 0
            && self.defaulted
            && day >= starts
            && self.workout.is_none()
            && self.paid != self.contractual_due(self.maturity_day())
        {
            // The live debt index is not serialized. Restore reconstructs this
            // same opening balance from the original terms and funded receipts.
            self.workout = Some(BondWorkout { starts, paid_at_start: self.paid });
        }
    }

    fn due(&self, day: i64) -> DebtPayments {
        if let Some(plan) = self.workout.filter(|plan| day >= plan.starts) {
            let installments = ((day - plan.starts) / BOND_WORKOUT_INSTALLMENT_DAYS)
                .min(BOND_WORKOUT_INSTALLMENTS);
            let original = self.contractual_due(self.maturity_day());
            return DebtPayments {
                interest: plan.paid_at_start.interest + fraction(
                    original.interest - plan.paid_at_start.interest,
                    installments, BOND_WORKOUT_INSTALLMENTS,
                ),
                principal: plan.paid_at_start.principal + fraction(
                    original.principal - plan.paid_at_start.principal,
                    installments, BOND_WORKOUT_INSTALLMENTS,
                ),
            };
        }
        self.contractual_due(day)
    }

    fn arrears(&self, day: i64) -> bool {
        let due = self.due(day);
        self.paid.interest < due.interest || self.paid.principal < due.principal
    }

    fn inactive_reparation(&self, day: i64) -> bool {
        self.maturity_principal == 0 && self.defaulted && day >= self.maturity_day() + 90
    }

    fn late(&self, day: i64) -> bool {
        !self.inactive_reparation(day) && self.arrears(day)
    }

    fn principal_kind(&self) -> &'static str {
        if self.maturity_principal > 0 {
            "bond_principal"
        } else {
            "war_reparations"
        }
    }
}

pub(super) struct CustomsEndpoint {
    pub(super) local_station: Option<String>,
    pub(super) local_fabrics: [bool; 2],
    located: bool,
    shares: BTreeMap<Option<String>, (i64, u16)>,
    total: i64,
    known: i64,
}

/// One immutable quote, used unchanged for the bid and treasury split.
pub(super) struct TreatyDutySchedule {
    total_export: i64,
    total_import: i64,
    // Importing controller, destination share, and grouped source shares by rate.
    rows: Vec<(String, i64, BTreeMap<u16, i64>)>,
}

impl TreatyDutySchedule {
    fn amounts(&self, value: i64) -> impl Iterator<Item = (&String, i64)> {
        self.rows.iter().map(move |(owner, share, rates)| {
            let local = fraction(value, *share, self.total_import);
            let duty = rates.iter().map(|(&rate, &units)|
                CustomsEndpoint::duty(fraction(local, units, self.total_export), rate)).sum();
            (owner, duty)
        })
    }

    pub(super) fn total(&self, value: i64) -> i64 {
        self.amounts(value).map(|(_, duty)| duty).sum()
    }

    pub(super) fn assess(&self, value: i64) -> Vec<(String, i64)> {
        self.amounts(value).filter_map(|(owner, duty)|
            (duty > 0).then(|| (owner.clone(), duty))).collect()
    }
}

impl CustomsEndpoint {
    pub(super) fn uniform_rate(&self, source: &Self, domestic: bool) -> Option<u16> {
        if self.total == 0 || source.total == 0 || domestic && !(self.located && source.located) { return Some(0); }
        if self.shares.len() != 1 || source.shares.len() != 1 { return None; }
        let (owner, &(_, rate)) = self.shares.first_key_value().unwrap();
        Some(if source.known == 0 || source.shares.contains_key(owner) { 0 } else { rate })
    }

    pub(super) fn duty_from(&self, source: &Self, domestic: bool, value: i64) -> i64 {
        if let Some(rate) = self.uniform_rate(source, domestic) { return Self::duty(value, rate); }
        self.shares.iter().map(|(owner, &(share, rate))| {
            if rate == 0 { return 0; }
            let foreign = source.known - source.shares.get(owner).map_or(0, |(n, _)| *n);
            let imported = fraction(fraction(value, share, self.total), foreign, source.total);
            Self::duty(imported, rate)
        }).sum()
    }

    pub(super) fn assess_from(&self, source: &Self, domestic: bool, value: i64) -> Vec<(String, i64)> {
        if self.total == 0 || source.total == 0 || (domestic && !(self.located && source.located)) {
            return Vec::new();
        }
        self.shares.iter().filter_map(|(owner, &(share, rate))| {
            let foreign = source.known - source.shares.get(owner).map_or(0, |(n, _)| *n);
            let imported = fraction(fraction(value, share, self.total), foreign, source.total);
            let owner = owner.as_ref()?;
            let duty = Self::duty(imported, rate);
            (duty > 0).then(|| (owner.clone(), duty))
        }).collect()
    }

    pub(super) fn treaty_schedule(
        &self, source: &Self, domestic: bool,
        rate_for: impl Fn(&str, &str, u16) -> u16,
    ) -> Option<TreatyDutySchedule> {
        if self.total == 0 || source.total == 0 || (domestic && !(self.located && source.located)) {
            return None;
        }
        let adjusted = self.shares.iter().any(|(owner, &(_, base))| {
            owner.as_deref().is_some_and(|owner| source.shares.keys().any(|issuer|
                issuer.as_deref().is_some_and(|issuer|
                    issuer != owner && rate_for(owner, issuer, base) != base)))
        });
        if !adjusted { return None; }
        let rows = self.shares.iter().filter_map(|(owner, &(share, base))| {
            let owner = owner.as_deref()?;
            let mut rates = BTreeMap::new();
            for (issuer, &(units, _)) in &source.shares {
                let Some(issuer) = issuer.as_deref() else { continue };
                if issuer == owner { continue; }
                let rate = rate_for(owner, issuer, base);
                *rates.entry(rate).or_insert(0i64) += units;
            }
            Some((owner.to_owned(), share, rates))
        }).collect();
        Some(TreatyDutySchedule {
            total_export: source.total, total_import: self.total, rows,
        })
    }

    pub(super) fn duty(value: i64, rate: u16) -> i64 {
        fraction(value, i64::from(rate), BP)
    }
}

fn fraction(value: i64, numerator: i64, denominator: i64) -> i64 {
    (i128::from(value) * i128::from(numerator) / i128::from(denominator)) as i64
}

impl BondOrder {
    fn debt(&self, minute: i64, ledger: &Ledger) -> io::Result<Debt> {
        let day = minute / MINUTES_PER_DAY;
        let interest = fraction(self.principal, i64::from(self.coupon_bp), BP);
        if !local_id(&self.id)
            || self.id.len() > 200
            || self.government == self.investor
            || !(1..=MAX_AMOUNT).contains(&self.principal)
            || self.coupon_bp > 10_000
            || minute < 0
            || !schedule_valid(day, self.period_days, self.periods)
            || i128::from(interest) * i128::from(self.periods) > i128::from(MAX_AMOUNT)
        {
            return Err(invalid("invalid government bond terms"));
        }
        let investor = if self.purpose==BondPurpose::Construction && self.id.starts_with("corridor_"){
            crate::formal_bootstrap::market_party::OrgId::new(&self.investor).ok().and_then(|id|ledger.org_account(&id))
                .filter(|a|ledger.is_corridor_bank(a.account_id))
        } else {ledger.bond_investor(&self.investor)}
            .ok_or_else(|| invalid("unknown bond investor"))?;
        Ok(Debt {
            government: self.government.clone(),
            creditor_account: investor.account_id.into(),
            start_day: day,
            interval: self.period_days,
            periods: self.periods,
            interest_per_period: interest,
            principal_per_period: 0,
            maturity_principal: self.principal,
            paid: Default::default(),
            defaulted: false,
            workout: None,
        })
    }
}

impl PeaceTerm {
    fn from_order(order: &DiplomaticOrder, minute: i64, sequence: u64) -> Option<Self> {
        let payment = order.installments().map(|terms| PeacePayment::Installments {
            schedule: terms.clone(),
        }).or_else(|| order.lump_sum().map(|centimes| PeacePayment::LumpSum { centimes }))?;
        Some(Self { sequence, minute, payer: order.issuer.clone(), payee: order.counterparty.clone(), payment })
    }

    fn validate(&self, reference: &str, world: &InitialWorld, now: i64) -> io::Result<()> {
        if !reference.strip_prefix("peace:").is_some_and(|id| local_id(id) && id.len() <= 200
            && world.validates_final_diplomatic_identity(id, self.minute, self.sequence))
            || self.payer == self.payee
            || self.minute < 0
            || [&self.payer, &self.payee].into_iter().any(|party| {
                world.political_organization(party)
                    .is_none_or(|g| !(g.founded_minute..=now).contains(&self.minute))
            })
        {
            return Err(invalid("invalid peace reparation identity or commitment date"));
        }
        match &self.payment {
            PeacePayment::LumpSum { centimes } if (1..=MAX_AMOUNT).contains(centimes) => Ok(()),
            PeacePayment::LumpSum { .. } => Err(invalid("invalid immediate peace reparation amount")),
            PeacePayment::Installments { schedule } => schedule.validate(self.minute / MINUTES_PER_DAY),
        }
    }

    fn debt(&self) -> Debt {
        let (interval, periods, principal_per_period) = match &self.payment {
            PeacePayment::LumpSum { centimes } => (0, 1, *centimes),
            PeacePayment::Installments { schedule } => (schedule.period_days, schedule.periods, schedule.installment),
        };
        Debt {
            government: self.payer.clone(),
            creditor_account: format!("account:treasury:{}", self.payee),
            start_day: self.minute / MINUTES_PER_DAY,
            interval,
            periods,
            interest_per_period: 0,
            principal_per_period,
            maturity_principal: 0,
            paid: Default::default(),
            defaulted: false,
            workout: None,
        }
    }
}

fn carry_default(defaults: &mut BTreeMap<String, u16>, debt: &Debt) {
    if debt.defaulted {
        let count = defaults.entry(debt.government.clone()).or_default();
        *count = count.saturating_add(1).min(20);
    }
}

fn remember_closed_peace(closed: &mut BTreeMap<u64, ClosedPeace>, reference: String, term: PeaceTerm, expired_unpaid: bool) {
    closed.insert(term.sequence, ClosedPeace { reference, signed_minute: term.minute, expired_unpaid });
    // Any closed term still displayed must rank in the highest 60 closed
    // sequences: newer closed terms are a subset of newer displayed decisions.
    if closed.len() > DIPLOMACY_WINDOW { closed.pop_first(); }
}

impl Finance {
    pub(super) fn legacy_default() -> Self {
        Self { peace_terms: None, domestic_tax: None, treasury_armories: None, ..Self::default() }
    }

    pub(super) fn finalize_reserve_history(&mut self, ledger: &Ledger) -> io::Result<()> {
        if let Some(book) = &mut self.currency { book.finalize_fiscal_receipts(ledger)?; }
        Ok(())
    }

    pub(super) fn close_debts(&mut self, ledger: &Ledger, cutoff: i64, live: &mut crate::formal_ledger::Retention) {
        self.retain_corridor_receipts(ledger, live);
        // A disputed purchase retains its paired issue and service history.
        for id in self.demand.keys(){
            if ledger.disputed(&format!("demand-purchase:{id}")){
                live.references.insert(format!("bond:{id}"));
            }
        }
        for (reference, _, id, _, _, minute, _) in ledger.debt_receipts() {
            if minute >= cutoff || ledger.disputed(id) || live.ids.contains(id) {
                live.references.insert(reference.to_owned());
            }
        }
        let today = (cutoff + crate::formal_ledger::WINDOW) / MINUTES_PER_DAY;
        self.debts.retain(|reference, debt| {
            // Retain the whole proof when even one receipt is live. A
            // reparation abandoned by the existing maturity/default rule has
            // no future service; its permanent credit effect survives below.
            let fully_paid = debt.paid == debt.contractual_due(debt.maturity_day());
            if (!fully_paid && !debt.inactive_reparation(today)) || live.references.contains(reference) {
                live.references.insert(reference.clone());
                return true;
            }
            if let Some(id) = reference.strip_prefix("bond:") {
                if self.customs_pledges.get(&debt.government).is_some_and(|p|p.bond==id) {
                    self.customs_pledges.remove(&debt.government);
                }
                if let Some(issued)=self.bonds.remove(id) {
                    if let Some(bank)=self.private_credit.banks.get_mut(&issued.order.investor).filter(|b|b.account==debt.creditor_account) {
                        bank.closed_corridor_coupons+=debt.paid.interest;
                    }
                }
            } else {
                let term = self.peace_terms.as_mut().expect("live peace terms").remove(reference)
                    .expect("a reparation debt has signed terms");
                remember_closed_peace(&mut self.closed_peace, reference.clone(), term, !fully_paid);
            }
            carry_default(&mut self.past_defaults, debt);
            false
        });
        self.retain_pacts(cutoff,live);
        self.retain_demand(live);
    }

    pub(super) fn record_funded_peace(&mut self, reference: &str, amount: i64) {
        let debt = self.debts.get_mut(reference).expect("committed immediate peace terms");
        debug_assert_eq!(debt.interval, 0);
        debt.paid.principal = amount;
    }

    pub(super) fn record_peace(&mut self, order: &DiplomaticOrder, minute: i64, sequence: u64) {
        if let Some(term) = PeaceTerm::from_order(order, minute, sequence) {
            let reference = format!("peace:{}", order.id);
            self.debts.insert(reference.clone(), term.debt());
            self.peace_terms.as_mut().expect("live peace terms").insert(reference, term);
        }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn close_imperial_revenue(
        &mut self, unit: &str, subject: &str, day: i64, district_ids: &[crate::administrative::AdminId],
    ) -> io::Result<()> {
        if self.finance.imperial_closes.get(unit).and_then(|m| m.get(subject))
            .is_some_and(|last| last.day >= day) { return Ok(()); }
        let Some((child, parent)) = district_ids.iter().find_map(|&d| self.imperial_district(d)
            .filter(|(child, _)| child.organization == subject)) else { return Ok(()); };
        // A dominion keeps its own budget. Directly administered territories can remit
        // only this review's collected levy after retaining local services and one tax cycle.
        if child.status == super::organization_registration::GovernmentStatus::Dominion { return Ok(()); }
        let link = self.fiscal_affiliation(child, parent);
        let parent = parent.organization.clone();
        let market = &self.macro_economy.markets()[unit].id;
        let payer = format!("account:treasury:{subject}");
        let levy_id = format!("levy:{unit}:{payer}:{day}");
        let levy = self.ledger.posted_amount(&levy_id, &Ledger::market_account_id(market), &payer, "market_levy", unit)
            .unwrap_or(0);
        let receiver = format!("account:treasury:{parent}");
        let payment = format!("imperial-levy:{unit}:{subject}:{day}");
        // Close even a detached territory's funded assessment. Reattaching
        // later that day cannot reach an already settled local tax cycle.
        let remit = if let Some(paid) = self.ledger.posted_amount(&payment, &payer, &receiver,
            "imperial_remittance", unit) {
            if paid > levy { return Err(invalid("remittance exceeds the collected levy")); }
            paid
        } else {
            let amount = link.map_or(0, |a| {
                let available = self.ledger.default_account(subject)
                    .filter(|account| account.account_id == payer).map_or(0, |account| account.available);
                let free = self.discretionary_cash(subject).min(available).saturating_sub(levy);
                a.remittable(free.max(0).min(levy))
                    .min(self.ledger.room_for_receipt(&receiver).unwrap_or(MAX_AMOUNT))
            });
            if amount > 0 {
                let receiver = self.ledger.treasury_account(&parent)?;
                self.ledger.transfer(&payment, &payer, &receiver, amount,
                    self.clock.snapshot().total_minutes, "imperial_remittance", unit)?;
            }
            amount
        };
        self.finance.imperial_closes.entry(unit.to_owned()).or_default()
            .insert(subject.to_owned(), ImperialClose {day, remitted: remit, locally_retained: Some(levy - remit)});
        Ok(())
    }

    pub(super) fn excessive_colonial_remittance(&self, unit: &str, subject: &str, day: i64) -> bool {
        self.finance.imperial_closes.get(unit).and_then(|r| r.get(subject)).is_some_and(|c|
            (0..28).contains(&(day - c.day)) && c.remitted > 0
            && c.locally_retained.is_some_and(|retained| c.remitted > retained.saturating_mul(2)))
    }

    pub fn statutory_rates(&self, government: &str) -> Option<TaxRates> {
        (self.diplomatic_actor(government) || self.fiscal_subject(government).is_some())
            .then(|| self.finance.rates.get(government).copied().unwrap_or_default())
    }

    pub fn tax_rates(&self, government: &str) -> Option<TaxRates> {
        let mut rates = self.statutory_rates(government)?;
        if self.crisis_import_holiday(government) { rates.import_bp = 0; }
        Some(rates)
    }

    /// Change just the authorised source, preserving the other levy and any
    /// temporary exemptions recorded on the separate emergency calendar.
    pub(in crate::formal_bootstrap) fn enact_rate(&mut self, government: &str, axis: super::council::Levy,
        before: u16, after: u16) -> io::Result<()> {
        let mut rates = self.statutory_rates(government).ok_or_else(|| invalid("没有有效财政辖区"))?;
        if !self.diplomatic_actor(government) || axis.rate(rates) != before || after > 10_000 || before == after {
            return Err(invalid("税则已变更或税率无效"));
        }
        axis.write(&mut rates, after);
        self.finance.rates.insert(government.into(), rates);
        Ok(())
    }

    /// Existing finance fixtures set their starting assessment before play.
    #[cfg(test)]
    pub(crate) fn set_tax_rates(&mut self, government: &str, rates: TaxRates) -> io::Result<()> {
        if !self.diplomatic_actor(government) || !rates.valid() {
            return Err(invalid("invalid government or tax rates"));
        }
        let prior = self.finance.rates.get(government).copied().unwrap_or_default();
        if prior == rates { return Ok(()); }
        self.review_budget_bill(government, crate::org_core::parliament::Bill::Rates {
            domestic_delta: i32::from(rates.domestic_bp) - i32::from(prior.domestic_bp),
            customs_delta: i32::from(rates.import_bp) - i32::from(prior.import_bp),
        })?;
        self.finance.rates.insert(government.into(), rates);
        Ok(())
    }

    pub fn issue_government_bond(&mut self, order: BondOrder) -> io::Result<()> {
        if order.purpose==BondPurpose::Demand || order.id.starts_with("demand_relief_"){
            return Err(invalid("追加采购须在预算议决后同时认购并付货款"));
        }
        if order.purpose==BondPurpose::Settlement || order.id.starts_with("settle_relief_"){
            return Err(invalid("公粮结算短券须经双边签约"));
        }
        self.issue_checked_bond(order)
    }

    fn issue_checked_bond(&mut self, order: BondOrder) -> io::Result<()> {
        if order.id.starts_with("corridor_") { return Err(invalid("银行承销须按已批准的工程额度办理。")); }
        if let Some(issued) = self.finance.bonds.get(&order.id) {
            return if issued.order == order {
                Ok(())
            } else {
                Err(invalid("bond ID already used"))
            };
        }
        if !self.diplomatic_actor(&order.government) || self.political_successor(&order.investor).is_some() {
            return Err(invalid("inactive bond party"));
        }
        let minute = self.clock.snapshot().total_minutes;
        let debt = order.debt(minute, &self.ledger)?;
        self.check_foreign_subscription(&order)?;
        if self.ledger.bond_investor(&order.investor).unwrap().available < order.principal {
            return Err(invalid("insufficient unreserved subscription funds"));
        }
        if order.purpose == BondPurpose::War {
            self.review_budget_bill(&order.government, crate::org_core::parliament::Bill::WarDebt(order.principal))?;
        }
        let account = self.ledger.treasury_account(&order.government)?;
        let reference = format!("bond:{}", order.id);
        self.ledger.transfer(
            &format!("issue:{reference}"),
            &debt.creditor_account,
            &account,
            order.principal,
            minute,
            "bond_issue",
            &reference,
        )?;
        self.finance.debts.insert(reference, debt);
        self.finance
            .bonds
            .insert(order.id.clone(), IssuedBond { order, minute });
        Ok(())
    }

    pub fn government_bonds<'a>(&'a self, government: &'a str) -> impl Iterator<Item = &'a BondOrder> {
        self.finance
            .bonds
            .values()
            .map(|issued| &issued.order)
            .filter(move |order| order.government == government)
    }

    pub fn bond_payments(&self, id: &str) -> Option<DebtPayments> {
        self.finance.debts.get(&format!("bond:{id}")).map(|d| d.paid)
    }

    pub fn reparation_payments(&self, peace_order: &str) -> Option<i64> {
        self.finance
            .debts
            .get(&format!("peace:{peace_order}"))
            .map(|d| d.paid.principal)
    }

    pub(super) fn outstanding_reparations(&self, government: &str) -> i128 {
        self.finance.debts.values()
            .filter(|d| d.government == government && d.maturity_principal == 0
                && !d.inactive_reparation(self.clock.current_day()))
            .map(|d| i128::from(d.contractual_due(d.maturity_day()).principal - d.paid.principal))
            .sum()
    }

    pub(super) fn upcoming_debt(&self, government: &str, days: i64) -> i64 {
        let today = self.clock.current_day();
        self.finance.debts.iter()
            .filter(|(_, d)| d.government == government && !d.inactive_reparation(today))
            .fold(0i64, |total, (reference, d)| {
                let due = d.due(today.saturating_add(days));
                let unpaid = (due.interest - d.paid.interest).max(0)
                    .saturating_add((due.principal - d.paid.principal).max(0));
                if unpaid == 0 { return total; }
                // Available treasury cash already excludes all liens. Only this
                // contract's uncovered part needs a second, discretionary reserve.
                let held = reference.strip_prefix("bond:").map_or(0, |id| {
                    let customs = self.finance.customs_pledges.get(government)
                        .filter(|p| p.bond == id).map_or(0, |p| p.held);
                    let corridor = if d.defaulted && id.starts_with("corridor_") {
                        self.finance.works.values().filter(|w| w.government == government)
                            .find_map(|w| w.earmarked.get(id)).copied().unwrap_or(0)
                    } else { 0 };
                    customs + corridor
                });
                total.saturating_add((unpaid - held).max(0))
            })
    }

    pub fn fiscal_standing(&self, government: &str) -> Option<FiscalStanding> {
        self.political_organization(government)?;
        let mut standing = FiscalStanding {
            credit_bp: 10_000 - 500 * self.finance.past_defaults.get(government).copied().unwrap_or(0),
            under_pressure: false,
        };
        for d in self.finance.debts.values().filter(|d| d.government == government) {
            // Simulation assumption: one permanent 5 percentage point loss per defaulted contract.
            if d.defaulted {
                standing.credit_bp = standing.credit_bp.saturating_sub(500);
            }
            standing.under_pressure |= d.late(self.clock.current_day());
        }
        Some(standing)
    }

    pub(super) fn service_government_debt(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let minute = day * MINUTES_PER_DAY;
        for debt in self.finance.debts.values_mut() {
            debt.begin_workout(day);
        }
        let secured=self.finance.works.iter().flat_map(|(edge,w)|w.earmarked.iter()
            .map(move |(id,&n)|(format!("bond:{id}"),(edge.clone(),id.clone(),n)))).collect::<BTreeMap<_,_>>();
        let mut dues = BTreeMap::<String, i64>::new();
        for (reference, debt) in self.finance.debts.iter().filter(|(_, d)| d.late(day)) {
            let due = debt.due(day);
            // Each dated interest/principal leg has a single receipt, including
            // partial payments. A retry may not fund or post that leg twice.
            let from = format!("account:treasury:{}", debt.government);
            let remaining = |kind: &str, amount| {
                if self.ledger.posted_amount(&format!("{kind}:{reference}:{day}"),
                    &from, &debt.creditor_account, kind, reference).is_some() { 0 } else { amount }
            };
            let interest = remaining("bond_interest", due.interest - debt.paid.interest);
            let principal = remaining(debt.principal_kind(), due.principal - debt.paid.principal);
            let bond = reference.strip_prefix("bond:");
            let bank = bond.and_then(|id| self.finance.bonds.get(id))
                .and_then(|b| self.finance.private_credit.banks.get(&b.order.investor))
                .filter(|b| b.account == debt.creditor_account);
            let capacity = bank.map_or(interest + principal, |b| {
                interest.min(MAX_AMOUNT - b.interest_received) + principal.min(b.corridor_face)
            }).min(self.ledger.room_for_receipt(&debt.creditor_account)
                .unwrap_or(if debt.creditor_account.starts_with("account:treasury:") { MAX_AMOUNT } else { 0 }));
            let customs = self.finance.customs_pledges.get(&debt.government)
                .filter(|p| bond == Some(p.bond.as_str())).map_or(0, |p| p.held);
            let carrier = secured.get(reference).map_or(0, |(_, _, n)| *n);
            let need = (capacity - customs - carrier).max(0);
            let total = dues.entry(debt.government.clone()).or_default();
            *total = total.saturating_add(need);
        }
        for (issuer, amount) in dues {
            self.finance_shortfall(&issuer, amount, minute, "debt", false)?;
        }
        let mut defaults = Vec::new();
        let mut repaid_banks = BTreeSet::new();
        // Keep the original reference order for every senior contract.
        // An incremental relief note must not take cash from those creditors.
        let mut due_today=self.finance.debts.iter_mut().filter(|(_,d)|d.late(day)).collect::<Vec<_>>();
        if !self.finance.demand.is_empty(){
            due_today.sort_by_key(|(reference,_)|reference.strip_prefix("bond:")
                .is_some_and(|id|self.finance.demand.contains_key(id)));
        }
        for (reference, debt) in due_today {
            let due = debt.due(day);
            let mut pledge = self.finance.customs_pledges.get_mut(&debt.government)
                .filter(|p|reference.strip_prefix("bond:")==Some(&*p.bond));
            let mut carrier = secured.get(reference).map_or(0, |(_,_,n)| *n);
            let mut cash = self.ledger.default_account(&debt.government).map_or(0, |a| a.available);
            let from = format!("account:treasury:{}", debt.government);
            for (kind, outstanding) in [
                ("bond_interest", due.interest - debt.paid.interest),
                (debt.principal_kind(), due.principal - debt.paid.principal),
            ] {
                if outstanding == 0 { continue; }
                let receipt = format!("{kind}:{reference}:{day}");
                if self.ledger.posted_amount(&receipt, &from, &debt.creditor_account, kind, reference).is_some() { continue; }
                let bank=self.finance.bonds.get(reference.strip_prefix("bond:").unwrap_or(""))
                    .and_then(|issued|self.finance.private_credit.banks.get_mut(&issued.order.investor)).filter(|b|b.account==debt.creditor_account);
                let customs = pledge.as_ref().map_or(0, |p| p.held);
                let room = self.ledger.room_for_receipt(&debt.creditor_account)
                    .unwrap_or(if debt.creditor_account.starts_with("account:treasury:") { MAX_AMOUNT } else { 0 });
                let amount=outstanding.min(cash + carrier + customs).min(room).min(bank.as_ref().map_or(MAX_AMOUNT,|b| if kind=="bond_interest" {MAX_AMOUNT-b.interest_received} else {b.corridor_face}));
                if amount == 0 {
                    continue;
                }
                if let Some(owner) = debt.creditor_account.strip_prefix("account:treasury:") {
                    self.ledger.treasury_account(owner)?;
                }
                let from_carrier = amount.min(carrier);
                let from_customs = (amount - from_carrier).min(customs);
                if from_carrier > 0 || from_customs > 0 {
                    // Any release is exactly covered by a same-batch debit
                    // to the contract's creditor; the unused lien stays reserved.
                    let bond = reference.strip_prefix("bond:").expect("named secured bond");
                    let customs_hold = format!("customs-lien:{bond}");
                    let carrier_hold = format!("corridor-lien:{bond}");
                    let mut releases = BTreeMap::new();
                    if from_carrier > 0 { releases.insert(carrier_hold.as_str(), from_carrier); }
                    if from_customs > 0 { releases.insert(customs_hold.as_str(), from_customs); }
                    self.ledger.batch_payment(&format!("secured-service:{receipt}"),
                        &[crate::formal_ledger::PaymentLeg {
                            id:&receipt, from:&from, to:&debt.creditor_account, amount, kind, reference,
                        }], minute, &releases)?;
                    if from_customs > 0 { pledge.as_mut().unwrap().held -= from_customs; }
                    if from_carrier > 0 {
                        let (edge,id,_) = &secured[reference];
                        let row = &mut self.finance.works.get_mut(edge).unwrap().earmarked;
                        carrier -= from_carrier;
                        if carrier == 0 { row.remove(id); } else { row.insert(id.clone(),carrier); }
                    }
                } else {
                    self.ledger.transfer(&receipt,&from,&debt.creditor_account,amount,minute,kind,reference)?;
                }
                if let Some(bank)=bank {
                    repaid_banks.insert(bank.organization.clone());
                    if kind=="bond_interest" { bank.interest_received+=amount; } else { bank.corridor_face-=amount; }
                }
                if kind == "bond_interest" {
                    debt.paid.interest += amount;
                } else {
                    debt.paid.principal += amount;
                }
                cash -= amount - from_carrier - from_customs;
            }
            if !debt.defaulted && debt.late(day) {
                debt.defaulted = true;
                defaults.push((debt.government.clone(), reference.clone()));
            }
        }
        for bank in repaid_banks {
            self.finance.private_credit.update_reserve(&mut self.ledger,&bank)?;
        }
        for (government, reference) in defaults {
            self.report_sovereign_default(&government, &reference, minute);
        }
        Ok(())
    }
}

impl InitialWorld {
    #[cfg(test)]
    pub(super) fn restore_finance(&mut self, book: Finance) -> io::Result<()> {
        let compact = book.peace_terms.is_some();
        self.restore_finance_mode(book, compact)
    }

    pub(super) fn restore_finance_mode(&mut self, mut book: Finance, compact_diplomacy: bool) -> io::Result<()> {
        for (unit, subjects) in &book.imperial_closes {
            if subjects.is_empty() || !self.macro_economy.markets().contains_key(unit) {
                return Err(invalid("unknown colonial revenue district"));
            }
            for (subject, row) in subjects {
                let Some((child, parent)) = self.fiscal_subject(subject) else { return Err(invalid("unknown colonial treasury")); };
                if child.status == super::organization_registration::GovernmentStatus::Dominion
                    || !(0..=self.clock.current_day()).contains(&row.day) || !(0..=MAX_AMOUNT).contains(&row.remitted) || row.locally_retained.is_some_and(|n| n < 0 || n > MAX_AMOUNT - row.remitted) {
                    return Err(invalid("invalid colonial revenue close"));
                }
                if !self.ledger.before_window(row.day * MINUTES_PER_DAY) {
                    let paid = self.ledger.posted_amount(&format!("imperial-levy:{unit}:{subject}:{}", row.day),
                        &format!("account:treasury:{subject}"), &format!("account:treasury:{}", parent.organization),
                        "imperial_remittance", unit).unwrap_or(0);
                    if paid != row.remitted { return Err(invalid("colonial revenue differs from payment")); }
                }
            }
        }
        self.restore_domestic_tax(&mut book)?;
        self.validate_factory_insurance()?;
        self.validate_corridor_works(&book)?;
        self.validate_roads(&book.roads)?;
        self.validate_resource_development(&book.resource_works)?;
        self.restore_government_stores(&mut book)?;
        if book.weekly_shortages.as_ref().is_some_and(|review| !review.valid(self)) {
            return Err(invalid("invalid weekly industrial credit observation"));
        }
        if book
            .rates
            .iter()
            .any(|(owner, rates)| self.political_organization(owner).is_none() || !rates.valid())
            || book.customs_due.iter().any(|(unit, rows)| {
                !self.macro_economy.markets().contains_key(unit)
                    || rows.is_empty()
                    || rows
                        .iter()
                        .any(|(owner, &v)| !self.recognized_fiscal_owner(owner) || v <= 0)
            })
        {
            return Err(invalid("invalid fiscal jurisdiction, assessment or policy"));
        }
        let now = self.clock.snapshot().total_minutes;
        let mut peace = match (compact_diplomacy, book.peace_terms.take()) {
            (true, Some(terms)) if book.paid_peace.is_empty() => terms,
            (false, None) if book.closed_peace.is_empty() => BTreeMap::new(),
            _ => return Err(invalid("mixed legacy and compact peace validation state")),
        };
        if book.closed_peace.len() > DIPLOMACY_WINDOW || book.closed_peace.iter().any(|(&sequence, closed)| {
            !self.ledger.before_window(closed.signed_minute) || !closed.reference.strip_prefix("peace:")
                .is_some_and(|id| local_id(id) && id.len() <= 200
                    && self.validates_final_diplomatic_identity(id, closed.signed_minute, sequence))
        }) {
            return Err(invalid("invalid bounded evidence of closed reparations"));
        }
        // Legacy read already validated chronological diplomacy and cessions.
        // Its old journal supplies terms once, never in a new save. In compact
        // mode retained display rows only provide optional consistency checks.
        for event in self.diplomatic_events() {
            let reference = format!("peace:{}", event.order.id);
            let sequence = event.sequence.ok_or_else(|| invalid("unsequenced diplomatic event"))?;
            let term = PeaceTerm::from_order(&event.order, event.minute, sequence);
            if !compact_diplomacy {
                if let Some(term) = term {
                    peace.insert(reference, term);
                }
            } else if let Some(proof) = peace.get(&reference) {
                if term.as_ref() != Some(proof) {
                    return Err(invalid("peace terms disagree with the retained diplomatic event"));
                }
            } else if let Some(term) = term {
                term.validate(&reference, self, now)?;
                let closed = book.closed_peace.get(&sequence)
                    .filter(|closed| closed.reference == reference && closed.signed_minute == term.minute)
                    .ok_or_else(|| invalid("retained diplomatic event has no current peace terms"))?;
                let debt = term.debt();
                let final_due = if debt.interval == 0 { term.minute } else { debt.maturity_day() * MINUTES_PER_DAY };
                if !self.ledger.before_window(final_due) || (closed.expired_unpaid && (debt.interval == 0
                    || self.clock.current_day() < debt.maturity_day() + 90
                    || !book.past_defaults.contains_key(&term.payer)))
                {
                    return Err(invalid("retained diplomatic event was not yet eligible to retire"));
                }
            } else if book.closed_peace.contains_key(&sequence) {
                return Err(invalid("closed peace evidence cites a decision without payments"));
            }
        }
        if book.past_defaults.iter().any(|(g, count)|
            self.political_organization(g).is_none() || !(1..=20).contains(count)) {
            return Err(invalid("invalid carried government credit history"));
        }
        for (reference, defaulted) in std::mem::take(&mut book.paid_peace) {
            let term = peace.remove(&reference)
                .ok_or_else(|| invalid("unknown or premature settlement of reparations"))?;
            term.validate(&reference, self, now)?;
            let mut debt = term.debt();
            let final_due = if debt.interval == 0 { term.minute } else { debt.maturity_day() * MINUTES_PER_DAY };
            if !self.ledger.before_window(final_due) || (debt.interval == 0 && defaulted) {
                return Err(invalid("unknown or premature settlement of reparations"));
            }
            // The old closure marker is valid only after the monetary journal
            // carried all its completed payments. A surviving row would be
            // rejected as orphaned below, not silently counted twice.
            debt.defaulted = defaulted;
            carry_default(&mut book.past_defaults, &debt);
            remember_closed_peace(&mut book.closed_peace, reference, term, false);
        }
        let mut immediate = BTreeMap::new();
        let mut sequences: BTreeSet<_> = book.closed_peace.keys().copied().collect();
        for (reference, term) in &peace {
            term.validate(reference, self, now)?;
            if !sequences.insert(term.sequence) {
                return Err(invalid("duplicate signed peace decision"));
            }
            if let PeacePayment::LumpSum { centimes } = &term.payment {
                immediate.insert(reference.clone(), (term.minute, *centimes));
            }
            book.debts.insert(reference.clone(), term.debt());
        }
        self.validate_settlement_pacts(&book)?;
        for (id, issued) in &book.bonds {
            let order = &issued.order;
            let government = self
                .political_organization(&order.government)
                .ok_or_else(|| invalid("unknown bond issuer"))?;
            if id != &order.id || !(government.founded_minute..=now).contains(&issued.minute) {
                return Err(invalid("invalid bond identity or issue date"));
            }
            let reference = format!("bond:{id}");
            let debt = order.debt(issued.minute, &self.ledger)?;
            let issue = format!("issue:{reference}");
            if self.ledger.payment_minute(&issue) != Some(issued.minute)
                || !self.ledger.has_payment(
                    &issue,
                    &debt.creditor_account,
                    &format!("account:treasury:{}", order.government),
                    order.principal,
                    "bond_issue",
                    &reference,
                )
            {
                return Err(invalid("bond has no matching funded subscription"));
            }
            book.debts.insert(reference, debt);
        }
        for (reference, kind, id, from, to, minute, amount) in self.ledger.debt_receipts() {
            let debt = book
                .debts
                .get_mut(reference)
                .ok_or_else(|| invalid("orphaned government debt payment"))?;
            if kind == "bond_issue" {
                if debt.maturity_principal == 0 || id != format!("issue:{reference}") {
                    return Err(invalid("unexpected bond issue"));
                }
                continue;
            }
            let day = minute / MINUTES_PER_DAY;
            if let Some(&(expected_minute, expected_amount)) = immediate.get(reference) {
                if minute != expected_minute || amount != expected_amount || kind != "war_reparations"
                    || id != format!("war_reparations:{reference}:{day}")
                    || from != format!("account:treasury:{}", debt.government)
                    || to != debt.creditor_account || debt.paid.principal != 0
                {
                    return Err(invalid("invalid funded peace receipt"));
                }
                debt.paid.principal = amount;
                continue;
            }
            if minute % MINUTES_PER_DAY != 0
                || id != format!("{kind}:{reference}:{day}")
                || from != format!("account:treasury:{}", debt.government)
                || to != debt.creditor_account
            {
                return Err(invalid("invalid debt service receipt"));
            }
            debt.defaulted |= debt.arrears(day - 1);
            debt.begin_workout(day);
            let due = debt.due(day);
            match kind {
                "bond_interest" if amount <= due.interest - debt.paid.interest => debt.paid.interest += amount,
                k if k == debt.principal_kind() && amount <= due.principal - debt.paid.principal => {
                    debt.paid.principal += amount
                }
                _ => return Err(invalid("debt service exceeds its contractual schedule")),
            }
        }
        for (reference, (_, amount)) in immediate {
            let debt = book.debts.get(&reference).expect("restored immediate peace terms");
            if debt.paid.principal != amount || debt.defaulted {
                return Err(invalid("immediate peace requires a matching treasury payment"));
            }
        }
        for debt in book.debts.values_mut() {
            debt.defaulted |= debt.arrears(self.clock.current_day());
            debt.begin_workout(self.clock.current_day());
        }
        self.validate_demand(&book)?;
        self.validate_customs_pledges(&book)?;
        book.peace_terms = Some(peace);
        self.finance = book;
        self.validate_road_learning()?;
        self.validate_engineer_road_jobs()?;
        self.validate_road_studies()?;
        self.close_legacy_displaced_works()?;
        self.restore_clearing_index()?;
        self.restore_banknotes()?;
        self.restore_private_credit_resolution()
    }

    fn district_owner(&self, id: crate::administrative::AdminId) -> Option<&str> {
        self.administration()
            .get(id)?
            .controlling_government_org_id
            .as_deref()
            .filter(|g| self.diplomatic_actor(g))
    }

    // With only a market of origin/destination, use fractions of its level-two
    // jurisdictions. Unknown shares carry no claim. Place-specific freight uses its district.
    pub(super) fn customs_shares(&self, unit: &str, place: Option<&str>) -> BTreeMap<Option<String>, i64> {
        self.jurisdiction_shares(unit, place, false)
    }

    pub(super) fn jurisdiction_shares(&self, unit: &str, place: Option<&str>, fiscal: bool) -> BTreeMap<Option<String>, i64> {
        let owner = |id| if fiscal { self.fiscal_district_owner(id) } else { self.district_owner(id) };
        let mut shares = BTreeMap::new();
        if let Some(id) = place.and_then(|p| self.administrative_opening.places.get(p).copied()
            .or_else(|| fiscal.then(|| self.administrative_opening.station_district(self.transport.network(), p)).flatten())) {
            shares.insert(owner(id).map(str::to_owned), 1);
        } else if let Some(area) = self.ai_calendar.jurisdictions.get(unit) {
            if area.districts.is_empty() {
                for opening in &area.opening {
                    let mut owner = opening.as_str();
                    while let Some(successor) = self.political_successor(owner) {
                        owner = successor;
                    }
                    *shares.entry(Some(owner.into())).or_default() += 1;
                }
            } else {
                for &id in &area.districts {
                    *shares.entry(owner(id).map(str::to_owned)).or_default() += 1;
                }
            }
        }
        shares
    }

    // Assign each catchment's completed sales to the taxing authority that
    // actually held it at close, including the part not collectible under
    // occupation. This stages accounts only; it does not run a government's AI.
    fn domestic_tax_jurisdictions(&self, area: &Assessment)
        -> (BTreeMap<String, BTreeMap<Option<String>, i64>>, BTreeMap<Option<String>, i64>) {
        let market = &self.macro_economy.markets()[&area.unit].id;
        let mut centers = BTreeMap::<String, BTreeMap<Option<String>, i64>>::new();
        let mut fallback = BTreeMap::<Option<String>, i64>::new();
        for &id in &area.districts {
            let center = self.administrative_market_book().and_then(|b| b.districts.get(&id))
                .map_or(market.as_str(), |(c,_)| c.as_str());
            let weights = centers.entry(center.into()).or_default();
            let owner = self.fiscal_district_owner(id).map(str::to_owned);
            let share = i64::from(self.occupation_tax_share_bp(id));
            for (beneficiary, weight) in [(owner, share), (None, BP - share)] {
                if weight == 0 { continue; }
                *weights.entry(beneficiary.clone()).or_default() += weight;
                *fallback.entry(beneficiary).or_default() += weight;
            }
        }
        if area.districts.is_empty() {
            fallback = self.customs_shares(&area.unit, None);
        }
        (centers, fallback)
    }

    fn restore_domestic_tax(&self, book: &mut Finance) -> io::Result<()> {
        let day = self.clock.current_day();
        if book.domestic_tax.is_none() {
            // An old snapshot has no sale-time tax/occupation proof. Do not
            // charge it again or reconstruct old liabilities from balances.
            let centers = self.macro_economy.local.keys().filter_map(|center| {
                let posted_sales = self.ledger.domestic_sales(center);
                (posted_sales > 0).then(|| (center.clone(), DomesticTaxCenter { posted_sales, ..Default::default() }))
            }).collect();
            book.domestic_tax = Some(DomesticTaxes { accrued_through: day * MINUTES_PER_DAY,
                centers, ..Default::default() });
        }
        let taxes = book.domestic_tax.as_ref().unwrap();
        if taxes.accrued_through != day * MINUTES_PER_DAY
            || taxes.closed_through.iter().any(|(unit, &close)| {
                !self.ai_calendar.jurisdictions.contains_key(unit) || !(1..=day).contains(&close)
            })
            || self.ledger.domestic_tax_hold_centers().any(|center| !taxes.centers.contains_key(center)) {
            return Err(invalid("invalid domestic tax closing watermarks"));
        }
        for (center, row) in &taxes.centers {
            let node = self.macro_economy.local.get(center)
                .ok_or_else(|| invalid("domestic tax references an unknown market center"))?;
            let market = &self.macro_economy.markets()[&node.unit].id;
            let held = self.ledger.domestic_tax_held(center, market)?;
            if row.posted_sales <= 0 || row.posted_sales != self.ledger.domestic_sales(center)
                || row.escrowed() != i128::from(held)
                || row.due().is_none_or(|n| n < i128::from(held) || n > row.posted_sales)
                || row.claims.iter().any(|(owner, claim)| {
                    claim.escrowed < 0 || i128::from(claim.escrowed) > claim.payable
                        || claim.payable < 0 || i64::from(claim.remainder_bp) >= BP
                        || (claim.payable == 0 && claim.remainder_bp == 0)
                        || !self.recognized_fiscal_owner(owner)
                }) {
                return Err(invalid("domestic tax differs from posted turnover or held cash"));
            }
        }
        // A present snapshot must not omit a seller and charge it twice later.
        if self.macro_economy.local.keys().any(|center| {
            let posted = self.ledger.domestic_sales(center);
            posted < 0 || (posted > 0 && !taxes.centers.contains_key(center))
        }) {
            return Err(invalid("domestic tax is missing a posted turnover watermark"));
        }
        Ok(())
    }

    /// Daily turnover cut, before scheduled territorial events. Store only
    /// the cumulative cursor and unpaid/sub-cent state, never a daily log.
    pub(super) fn accrue_domestic_sales_tax(&mut self, minute: i64) -> io::Result<()> {
        let taxes = self.finance.domestic_tax.as_ref().expect("initialized domestic tax book");
        if minute == taxes.accrued_through { return Ok(()); }
        if minute != taxes.accrued_through.checked_add(MINUTES_PER_DAY).unwrap_or(i64::MAX) {
            return Err(invalid("out-of-order domestic tax accrual"));
        }
        let mut weights = BTreeMap::new();
        let mut increments = BTreeMap::new();
        let mut updates = BTreeMap::new();
        for (center, node) in &self.macro_economy.local {
            let prior = taxes.centers.get(center);
            let posted = self.ledger.domestic_sales(center);
            let gross = posted.checked_sub(prior.map_or(0, |row| row.posted_sales))
                .filter(|&delta| delta >= 0)
                .ok_or_else(|| invalid("domestic sales turnover went backwards"))?;
            if gross == 0 { continue; }
            let mut row = prior.cloned().unwrap_or_default();
            row.posted_sales = posted;
            if let Some(area) = self.ai_calendar.jurisdictions.get(&node.unit) {
                let (located, fallback) = weights.entry(node.unit.as_str())
                    .or_insert_with(|| self.domestic_tax_jurisdictions(area));
                let split = located.get(center).unwrap_or(fallback);
                let divisor = split.values().sum::<i64>();
                if divisor > 0 {
                    // Allocate already posted integer cents, exactly once,
                    // including non-taxable occupation shares. The running
                    // end point makes allocated bases sum to gross. Carry
                    // the precise fractional-cent tax across days and rates.
                    let (mut covered, mut assigned) = (0_i64, 0_i128);
                    for (owner, share) in split {
                        covered += share;
                        let target = gross.checked_mul(i128::from(covered))
                            .ok_or_else(|| invalid("domestic sale allocation overflow"))? / i128::from(divisor);
                        let base = target - assigned;
                        assigned = target;
                        let Some(owner) = owner else { continue; };
                        if base == 0 || !self.recognized_fiscal_owner(owner) { continue; }
                        let rate = self.finance.rates.get(owner).copied().unwrap_or_default().domestic_bp;
                        if rate == 0 { continue; }
                        let claim = row.claims.entry(owner.clone()).or_default();
                        let numerator = base.checked_mul(i128::from(rate))
                            .and_then(|n| n.checked_add(i128::from(claim.remainder_bp)))
                            .ok_or_else(|| invalid("domestic assessment overflow"))?;
                        claim.remainder_bp = (numerator % i128::from(BP)) as u16;
                        claim.payable = claim.payable.checked_add(numerator / i128::from(BP))
                            .ok_or_else(|| invalid("domestic arrears overflow"))?;
                    }
                }
            }
            if !row.claims.is_empty() { increments.insert(center.clone(), gross); }
            updates.insert(center.clone(), row);
        }
        let taxes = self.finance.domestic_tax.as_mut().unwrap();
        taxes.centers.extend(updates);
        taxes.accrued_through = minute;
        self.finance.domestic_sales_to_fund = increments;
        Ok(())
    }

    /// Fund only the part of today's actual turnover left after the senior
    /// producer wage claim. The unpaid remainder is a liability, not cash.
    pub(super) fn fund_domestic_sales_tax(&mut self, minute: i64) -> io::Result<()> {
        // Keep each funding post and its attribution together. A retry after
        // an unrelated center fails visits only the centers not yet funded.
        let centers: Vec<_> = self.finance.domestic_sales_to_fund.keys().cloned().collect();
        for center in centers {
            let gross = self.finance.domestic_sales_to_fund[&center];
            let node = &self.macro_economy.local[&center];
            let market = &self.macro_economy.markets()[&node.unit].id;
            let row = self.finance.domestic_tax.as_mut().unwrap().centers.get_mut(&center).unwrap();
            let assessed = row.due().ok_or_else(|| invalid("domestic arrears overflow"))?;
            let held = self.ledger.domestic_tax_held(&center, market)?;
            if row.escrowed() != i128::from(held) {
                return Err(invalid("domestic tax hold and creditor backing differ"));
            }
            if assessed > i128::from(held) {
                let senior = node.class_accounts.unwrap_or_default().iter()
                    .map(|a| a.unpaid_income.unwrap_or(a.income).ceil()).sum::<f64>()
                    .clamp(0., MAX_AMOUNT as f64) as i64;
                // Apportion to unfunded claims, not total claims. Each
                // weight caps at one possible payment; no claimant can be
                // credited above its own liability.
                let unfunded = |claim: &DomesticTaxClaim| {
                    (claim.payable - i128::from(claim.escrowed)).min(i128::from(MAX_AMOUNT))
                };
                let total = row.claims.values().map(unfunded).sum::<i128>();
                if total > i128::MAX / i128::from(MAX_AMOUNT) {
                    return Err(invalid("domestic escrow allocation overflow"));
                }
                let cash = self.ledger.fund_sales_levy(&center, market, minute, gross, assessed, senior)?;
                if cash > 0 {
                    let (mut cumulative, mut assigned) = (0_i128, 0_i128);
                    for claim in row.claims.values_mut() {
                        cumulative += unfunded(claim);
                        let next = i128::from(cash) * cumulative / total;
                        claim.escrowed += (next - assigned) as i64;
                        assigned = next;
                    }
                    debug_assert_eq!(assigned, i128::from(cash));
                }
            }
            self.finance.domestic_sales_to_fund.remove(&center);
        }
        Ok(())
    }

    /// The four-week policy review remits held cash without assessing again.
    /// Previously accrued claims are not reassigned merely because a district
    /// has changed hands or the rate changed since the sale.
    pub(super) fn collect_domestic_tax(&mut self, area: &Assessment, day: i64) -> io::Result<Vec<String>> {
        let market = self.macro_economy.markets()[&area.unit].id.clone();
        let (_, current) = self.domestic_tax_jurisdictions(area);
        let mut owners: BTreeSet<_> = current.into_keys().flatten().collect();
        owners.extend(area.districts.iter().filter_map(|&id| self.fiscal_district_owner(id).map(str::to_owned)));
        let owners: Vec<_> = owners.into_iter().collect();
        let taxes = self.finance.domestic_tax.as_ref().unwrap();
        if taxes.closed_through.get(&area.unit).is_some_and(|&closed| closed >= day) {
            return Ok(owners);
        }
        let mut treasury_room = BTreeMap::<String, i64>::new();
        let mut proceeds = BTreeMap::<String, i64>::new();
        let mut releases = BTreeMap::new();
        let mut paid = Vec::new();
        for (center, _) in self.macro_economy.local.iter().filter(|(_, n)| n.unit == area.unit) {
            let Some(row) = taxes.centers.get(center) else { continue; };
            let held = self.ledger.domestic_tax_held(center, &market)?;
            if held == 0 { continue; }
            if row.escrowed() != i128::from(held) {
                return Err(invalid("domestic tax hold and creditor backing differ"));
            }
            let mut cash = 0_i64;
            for (owner, claim) in &row.claims {
                if claim.escrowed == 0 || !self.recognized_fiscal_owner(owner) { continue; }
                let room = treasury_room.entry(owner.clone()).or_insert_with(|| {
                    let account = format!("account:treasury:{owner}");
                    self.ledger.room_for_receipt(&account).unwrap_or(MAX_AMOUNT)
                });
                let part = claim.escrowed.min(*room);
                if part == 0 { continue; }
                *room -= part;
                *proceeds.entry(owner.clone()).or_default() += part;
                paid.push((center.clone(), owner.clone(), part));
                cash += part;
            }
            if cash > 0 { releases.insert(center.clone(), cash); }
        }
        let mut recipients = BTreeMap::<String, i64>::new();
        for (owner, amount) in proceeds {
            self.split_funded_garrison_levy(&area.districts, &owner, amount, &mut recipients)?;
        }
        self.ledger.remit_domestic_sales_tax(&area.unit, &market, day, &releases, &recipients)?;
        let taxes = self.finance.domestic_tax.as_mut().unwrap();
        for (center, owner, amount) in paid {
            let claims = &mut taxes.centers.get_mut(&center).unwrap().claims;
            let claim = claims.get_mut(&owner).unwrap();
            claim.payable -= i128::from(amount);
            claim.escrowed -= amount;
            if claim.payable == 0 && claim.remainder_bp == 0 { claims.remove(&owner); }
        }
        taxes.closed_through.insert(area.unit.clone(), day);
        Ok(owners)
    }

    // Cache the controllers and rates, preserving both fractional rounding
    // steps for mixed jurisdictions. Settlement still assesses the actual lot.
    pub(super) fn customs_endpoint(&self, unit: &str, place: &str) -> CustomsEndpoint {
        self.cached_customs_endpoint(unit, place, &mut BTreeMap::new())
    }

    pub(super) fn cached_customs_endpoint(&self, unit: &str, place: &str,
        rates: &mut BTreeMap<String, u16>) -> CustomsEndpoint {
        let shares = self.jurisdiction_shares(unit, Some(place), true);
        let total = shares.values().sum();
        let known = total - shares.get(&None).copied().unwrap_or(0);
        let shares = shares.into_iter().map(|(owner, n)| {
            let rate = owner.as_ref().map_or(0, |id| *rates.entry(id.clone())
                .or_insert_with(|| self.tax_rates(id).map_or(0, |rates| rates.import_bp)));
            (owner, (n, rate))
        }).collect();
        let district = self.administrative_opening.station_district(self.transport.network(), place);
        // Do not issue an origin certificate for a pooled or geographically unresolved offer.
        let shelf = district.and_then(|id| self.administrative_market_book()?.districts.get(&id))
            .and_then(|(center, _)| self.macro_economy.local.get(center));
        let local_fabrics = ["cotton_cloth","wool_cloth"].map(|good|
            shelf.and_then(|node| node.goods.get(good)).is_some_and(|s| s.inventory > 0. && s.manufactured_here));
        CustomsEndpoint { shares, total, known, located: district.is_some(), local_fabrics,
            local_station: district.and_then(|_| self.transport.network().routing_node(place)).map(str::to_owned) }
    }

    pub(super) fn import_duties(
        &self,
        origin: &str,
        destination: &str,
        places: Option<(&str, &str)>,
        value: i64,
    ) -> Vec<(String, i64)> {
        self.import_duties_with_policy(None, origin, destination, places, value)
    }

    /// Reuse only a policy read in this live quote; resolve the actual lot's endpoints below.
    pub(super) fn import_duties_with_policy(&self, policy: Option<&TradePolicy>,
        origin: &str, destination: &str, places: Option<(&str, &str)>, value: i64,
    ) -> Vec<(String, i64)> {
        if origin == destination
            && !places.is_some_and(|(a, b)| {
                a != b
                    && self.administrative_opening.places.contains_key(a)
                    && self.administrative_opening.places.contains_key(b)
            })
        {
            return Vec::new();
        }
        self.assess_import_duties_at(policy, origin, destination, places, None, value)
    }

    pub(super) fn import_duties_at(&self, origin: &str, destination: &str,
        places: Option<(&str, &str)>, good: Option<&str>, value: i64,
    ) -> Vec<(String, i64)> {
        self.assess_import_duties_at(None, origin, destination, places, good, value)
    }

    fn assess_import_duties_at(&self, policy: Option<&TradePolicy>, origin: &str, destination: &str,
        places: Option<(&str, &str)>, good: Option<&str>, value: i64,
    ) -> Vec<(String, i64)> {
        let mut rates = BTreeMap::new();
        let (from, to) = places.unwrap_or(("", ""));
        let sources = self.cached_customs_endpoint(origin, from, &mut rates);
        let receivers = self.cached_customs_endpoint(destination, to, &mut rates);
        let fresh;
        let policy = match policy {
            Some(policy) => policy,
            None => { fresh = self.trade_policy(); &fresh }
        };
        policy.assess_duty(&sources, &receivers, origin == destination, good, value)
    }

    fn assessed_balances(&self, destination: &str, dues: Vec<(String, i64)>) -> io::Result<Vec<(String, i64)>> {
        dues.into_iter()
            .map(|(owner, duty)| {
                let unpaid = self
                    .finance
                    .customs_due
                    .get(destination)
                    .and_then(|rows| rows.get(&owner))
                    .copied()
                    .unwrap_or(0);
                Ok((
                    owner,
                    unpaid
                        .checked_add(duty)
                        .ok_or_else(|| invalid("outstanding import duty overflow"))?,
                ))
            })
            .collect()
    }

    pub(super) fn freight_duties(
        &self,
        origin: &str,
        destination: &str,
        unit: &str,
        good: &str,
        value: i64,
    ) -> io::Result<Vec<(String, i64)>> {
        let source = self
            .market_unit_at(origin)
            .ok_or_else(|| invalid("unknown freight origin market"))?;
        self.assessed_balances(
            unit,
            self.import_duties_at(source, unit, Some((origin, destination)), Some(good), value),
        )
    }

    pub(super) fn record_duties(&mut self, destination: &str, dues: Vec<(String, i64)>) {
        if !dues.is_empty() {
            self.finance
                .customs_due
                .entry(destination.into())
                .or_default()
                .extend(dues);
        }
    }

    /// Treat the tariff quoted at dispatch as part of the closed purchase.
    /// Only an older consignment without contracted terms enters customs_due.
    /// Return the amount to capitalize now; a repeated confirmation adds zero.
    pub(super) fn book_arrival_duty(
        &mut self, id: &str, payer: &str, unit: &str, dispatch_hold: Option<i64>,
        dues: Vec<(String, i64)>, now: i64,
    ) -> io::Result<i64> {
        let duty = dues.iter().try_fold(0i64, |sum, (government, amount)| {
            sum.checked_add(*amount).filter(|n| *amount > 0 && *n <= MAX_AMOUNT
                && self.recognized_fiscal_owner(government))
                .ok_or_else(|| invalid("invalid import duty terms"))
        })?;
        let Some(expected) = dispatch_hold else {
            let balances = self.assessed_balances(unit, dues)?;
            self.record_duties(unit, balances);
            return Ok(duty);
        };
        if duty != expected { return Err(invalid("contracted duties and hold differ")); }
        let held = self.ledger.held_import_duty(id, payer)?;
        if self.ledger.has_settled_import_duty(id) {
            if held != 0 { return Err(invalid("settled import retains a duty hold")); }
            return Ok(0);
        }
        if held != duty { return Err(invalid("missing or inconsistent import duty hold")); }
        if duty == 0 { return Ok(0); }
        let receipts = dues.iter().filter(|(g, _)| payer != format!("account:treasury:{g}"))
            .map(|(_, amount)| *amount).sum::<i64>();
        self.macro_economy.markets().get(unit)
            .and_then(|m| m.tariff_revenue_centimes.checked_add(receipts))
            .ok_or_else(|| invalid("tariff total overflow or unknown fiscal market"))?;
        // The complete invoice was frozen, so no treasury is paid a partial
        // share and no centime can be charged to a sibling budget or reserve.
        let paid = self.finance.trade_ledger(&mut self.ledger)?.settle_import_duty(id, payer, unit, &dues, now)?;
        assert!(paid.iter().eq(dues.iter().filter(|(g, _)| payer != format!("account:treasury:{g}"))));
        for (government, cents) in &paid { self.earmark_customs_income(government, *cents)?; }
        self.macro_economy.credit_import_duty_revenue(unit, receipts);
        Ok(receipts)
    }

    pub(super) fn assess_arrivals(&mut self, first: usize) -> io::Result<()> {
        for i in first..self.macro_economy.last_arrivals().len() {
            let row = &self.macro_economy.last_arrivals()[i];
            if matches!(row.settlement(), crate::formal_macro::SettlementMode::DirectAllocation) { continue; }
            let destination = row.destination.clone();
            let duty = if let Some((c, dues)) = row.carriage.as_ref()
                .and_then(|c| c.import_duties.as_ref().map(|dues| (c, dues))) {
                let payer = row.settlement().payer(&self.macro_economy.markets()[&destination].id)
                    .ok_or_else(|| invalid("no payer for duty-bearing cargo"))?.into_owned();
                let id = row.id.clone();
                let expected = dues.iter().try_fold(0i64, |n, (_, d)| n.checked_add(*d))
                    .ok_or_else(|| invalid("import duty total overflow"))?;
                // At midnight begin_settlement runs before self.clock
                // advances. The ledger and the freight event carry that time.
                let now = self.clock.snapshot().total_minutes.max(self.ledger.last_minute()).max(c.arrival_minute);
                self.book_arrival_duty(&id, &payer, &destination, Some(expected), dues.clone(), now)?
            } else {
                let places = row.carriage.as_ref().and_then(|c| c.centers.as_ref()).map(|[a,b]| (a.as_str(), b.as_str()));
                let dues = self.import_duties_at(&row.origin, &destination, places, Some(&row.commodity), row.value_centimes);
                let duty = dues.iter().map(|(_, value)| *value).sum::<i64>();
                let balances = self.assessed_balances(&destination, dues)?;
                self.record_duties(&destination, balances);
                duty
            };
            if duty > 0 { self.macro_economy.capitalize_duty(i, duty); }
        }
        Ok(())
    }

    pub(super) fn settle_customs(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let mut receipts = BTreeMap::<String, i128>::new();
        for (unit, claims) in &mut self.finance.customs_due {
            for (government, due) in claims.iter_mut() {
                if self
                    .ledger
                    .payment_minute(&format!("customs:{unit}:account:treasury:{government}:{day}"))
                    .is_some()
                {
                    continue;
                }
                let paid = (*due).min(self.macro_economy.trade_budget(unit, &self.ledger));
                if paid > 0 {
                    let treasury = self.ledger.treasury_account(government)?;
                    self.macro_economy
                        .remit_tax(unit, &mut self.ledger, &treasury, day, paid, true)?;
                    *due -= paid;
                    if self.finance.customs_pledges.contains_key(government) {
                        *receipts.entry(government.clone()).or_default() += i128::from(paid);
                    }
                }
            }
            claims.retain(|_, due| *due > 0);
        }
        self.finance.customs_due.retain(|_, claims| !claims.is_empty());
        for (government, cents) in receipts { self.earmark_customs_income(&government, cents.min(i128::from(MAX_AMOUNT)) as i64)?; }
        Ok(())
    }
}

#[cfg(test)]
#[path = "formal_finance/tests.rs"]
mod tests;
