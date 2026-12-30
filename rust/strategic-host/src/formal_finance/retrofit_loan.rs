//! A financed kit is paid in full at dispatch. Its receivable stays outside
//! the ordinary insolvency queue until the liquidation engine takes it over.
use super::{invalid, private_credit::*, InitialWorld, MINUTES_PER_DAY};
use crate::{
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Exception, Ledger, PaymentLeg, MAX_AMOUNT},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

// Scenario terms, using the rolling credit rate and a 365-day year.
pub const PERIODS: i64 = 24;
pub const PERIOD_DAYS: i64 = 30;
pub const RATE_BP: i64 = 800;
const DEN: i128 = 365 * 10_000;
const EQUIPMENT_LTV_BP: i128 = 8_500;

// The installed opening equipment and the machinery paid at closing
// secure the advance. Freight, duties and fuel are not collateral.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentPledge {
    installed_book: i64,
    purchased_machinery: i64,
}

impl EquipmentPledge {
    fn cap(&self) -> i64 {
        ((i128::from(self.installed_book) + i128::from(self.purchased_machinery))
            * EQUIPMENT_LTV_BP / 10_000).min(i128::from(MAX_AMOUNT)) as i64
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RetrofitLoan {
    pub kit: String,
    pub borrower: String,
    pub firm: String,
    pub lender: String,
    pub issued_day: i64,
    pub invoice: i64,
    pub principal: i64,
    pub total_due: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equipment_pledge: Option<EquipmentPledge>,
    pub paid_principal: i64,
    pub paid_interest: i64,
    pub first_overdue_day: Option<i64>,
    pub default_day: Option<i64>,
    /// After filing, unpaid principal is written off, recoverable only by this estate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estate_day: Option<i64>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct RetrofitClaim<'a> {
    pub loan: &'a RetrofitLoan,
    pub principal: i64,
    pub unpaid_interest: i64,
}

fn advance(invoice: i64) -> i64 {
    invoice * 7 / 10
}

// Solve the annuity in minor units. Carry fractional interest across
// coupons and spread centime rounding across the entire payment stream.
fn cumulative(principal: i64, total: i64, periods: i64) -> (i64, i64) {
    let mut interest = 0i128;
    let mut redeemed = 0;
    for n in 1..=periods {
        interest += i128::from(principal - redeemed) * i128::from(PERIOD_DAYS * RATE_BP);
        redeemed = total * n / PERIODS - (interest / DEN) as i64;
    }
    // Moving the schedule by one centime can also shift fractional
    // interest across a whole-centime boundary. Settle that rounding
    // difference in the final coupon, preserving the quoted total.
    if periods == PERIODS && redeemed >= principal {
        (principal, total - principal)
    } else {
        (redeemed, (interest / DEN) as i64)
    }
}

fn annuity(principal: i64) -> i64 {
    let (mut low, mut high) = (principal, principal * 2);
    while low < high {
        let mid = (low + high) / 2;
        if cumulative(principal, mid, PERIODS).0 < principal {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    low
}

impl RetrofitLoan {
    pub(in crate::formal_bootstrap) fn order(&self) -> &str {
        self.kit
            .split_once("|share:")
            .map_or(&self.kit, |(order, _)| order)
    }

    pub(super) fn issue_id(&self) -> String {
        format!("private_credit:issue:{}", self.kit)
    }

    pub fn remaining_principal(&self) -> i64 {
        self.principal - self.paid_principal
    }

    pub fn written_off(&self) -> i64 {
        if self.estate_day.is_some() {
            self.remaining_principal()
        } else {
            0
        }
    }

    pub fn due(&self, day: i64) -> (i64, i64) {
        let elapsed = self
            .default_day
            .unwrap_or(day)
            .min(day)
            .saturating_sub(self.issued_day);
        let (principal, interest) = cumulative(
            self.principal,
            self.total_due,
            (elapsed / PERIOD_DAYS).clamp(0, PERIODS),
        );
        (
            (principal - self.paid_principal).max(0),
            (interest - self.paid_interest).max(0),
        )
    }
}

// Split limited cash by original contributions. A bank already current
// cannot collect a second time. Redistribute any excess to unpaid members.
fn distribute(
    weights: &BTreeMap<String, i64>,
    due: &BTreeMap<String, i64>,
    cash: i64,
) -> BTreeMap<String, i64> {
    if cash >= due.values().sum::<i64>() {
        return due.clone();
    }
    let mut eligible = weights.clone();
    let mut paid = BTreeMap::new();
    let mut remaining = cash;
    loop {
        let split = weighted_split(&eligible, remaining);
        let n = eligible.len();
        eligible.retain(|id, _| {
            if split[id] <= due[id] {
                return true;
            }
            paid.insert(id.clone(), due[id]);
            remaining -= due[id];
            false
        });
        if eligible.len() == n {
            paid.extend(split);
            return paid;
        }
    }
}

// One payment clock per order. Interest clears before principal.
fn settle(shares: &mut [RetrofitLoan], day: i64, cash: i64) -> Vec<(i64, i64)> {
    let mut weights = BTreeMap::new();
    let mut debts = BTreeMap::new();
    let mut coupons = BTreeMap::new();
    for loan in shares.iter() {
        let (p, i) = loan.due(day);
        weights.insert(loan.lender.clone(), loan.principal);
        debts.insert(loan.lender.clone(), p);
        coupons.insert(loan.lender.clone(), i);
    }
    let interest = distribute(&weights, &coupons, cash);
    let principal = distribute(&weights, &debts, cash - interest.values().sum::<i64>());
    let current = principal == debts && interest == coupons;
    shares
        .iter_mut()
        .map(|loan| {
            let p = principal[&loan.lender];
            let i = interest[&loan.lender];
            loan.paid_principal += p;
            loan.paid_interest += i;
            if current {
                loan.first_overdue_day = None;
            } else {
                let start = loan.first_overdue_day.get_or_insert(day);
                if day - *start >= (DEFAULT_PERIODS_IN_ARREARS - 1) * PERIOD_DAYS {
                    loan.default_day = Some(day);
                }
            }
            (p, i)
        })
        .collect()
}

// Nested advances use the ledger's existing rollback for every participating
// bank. Only publish contracts after the last advance and the kit both post.
pub(in crate::formal_bootstrap) fn fund(
    ledger: &mut Ledger,
    issues: &[Cashflow],
    minute: i64,
    checkout: &dyn Fn(&mut Ledger) -> io::Result<()>,
) -> io::Result<()> {
    match issues.split_first() {
        None => checkout(ledger),
        Some((issue, rest)) => ledger.with_retrofit_advance(issue.leg(), minute, |book| {
            fund(book, rest, minute, checkout)
        }),
    }
}

impl PrivateCredit {
    pub fn retrofit_loans(&self) -> impl Iterator<Item = &RetrofitLoan> {
        self.retrofits.values()
    }

    pub fn retrofit_default_claims(&self) -> impl Iterator<Item = RetrofitClaim<'_>> {
        self.retrofit_loans()
            .filter(|l| l.estate_day.is_none())
            .filter_map(|loan| {
                Some(RetrofitClaim {
                    principal: loan.remaining_principal(),
                    unpaid_interest: loan.due(loan.default_day?).1,
                    loan,
                })
            })
    }

    pub(super) fn retrofit_exposure(&self, lender: &str, borrower: &str) -> i64 {
        self.retrofit_loans()
            .filter(|l| l.lender == lender && l.borrower == borrower && l.estate_day.is_none())
            .map(RetrofitLoan::remaining_principal)
            .sum()
    }

    pub(super) fn portfolio(&self, bank: &str) -> (i128, i128) {
        self.loans()
            .filter(|l| l.order.lender == bank && !l.closed)
            .map(|l| (l.remaining_principal, l.first_overdue_day))
            .chain(
                self.retrofit_loans()
                    .filter(|l| l.lender == bank && l.estate_day.is_none())
                    .map(|l| (l.remaining_principal(), l.first_overdue_day)),
            )
            .fold((0, 0), |(all, late), (amount, overdue)| {
                (
                    all + i128::from(amount),
                    late + if overdue.is_some() {
                        i128::from(amount)
                    } else {
                        0
                    },
                )
            })
    }
}

pub(in crate::formal_bootstrap) struct Offer {
    limits: BTreeMap<String, i64>,
    limit: i64,
}

impl Offer {
    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn limit(&self) -> i64 {
        self.limit
    }

    pub(in crate::formal_bootstrap) fn budget(&self, own: i64) -> i64 {
        (own * 10 / 3).min(own + self.limit).min(MAX_AMOUNT)
    }

    pub(in crate::formal_bootstrap) fn contract(
        &self,
        plant: &IndustrialPlant,
        kit: &str,
        day: i64,
        invoice: i64,
        own: i64,
    ) -> Option<Vec<RetrofitLoan>> {
        self.contract_with_pledge(plant, kit, day, invoice, own, None)
    }

    pub(in crate::formal_bootstrap) fn equipment_budget(&self, own: i64) -> i64 {
        (own + self.limit).min(MAX_AMOUNT)
    }

    pub(in crate::formal_bootstrap) fn equipment_contract(
        &self, plant: &IndustrialPlant, kit: &str, day: i64, invoice: i64, own: i64,
        pledge: EquipmentPledge, margin_milli: i128, transit_days: i64,
    ) -> Option<Vec<RetrofitLoan>> {
        if invoice - own <= advance(invoice) { return None; }
        let loans = self.contract_with_pledge(plant, kit, day, invoice, own, Some(pledge))?;
        // Budget first-coupon service even at 50% of the projected margin.
        let paying_days = i128::from(PERIOD_DAYS.checked_sub(transit_days)?);
        let coupon: i128 = loans.iter()
            .map(|loan| i128::from((loan.total_due + PERIODS - 1) / PERIODS))
            .sum();
        (paying_days > 0 && margin_milli > 0
            && margin_milli.checked_mul(paying_days)? >= coupon * 2_000).then_some(loans)
    }

    fn contract_with_pledge(
        &self, plant: &IndustrialPlant, kit: &str, day: i64, invoice: i64, own: i64,
        pledge: Option<EquipmentPledge>,
    ) -> Option<Vec<RetrofitLoan>> {
        let principal = pledge.as_ref().map_or_else(|| advance(invoice), |_| invoice - own);
        let cap = pledge.as_ref().map_or(invoice, EquipmentPledge::cap);
        if principal > self.limit || principal > cap || principal > invoice
            || invoice - principal > own || principal < PERIODS {
            return None;
        }
        let largest = self.limits.iter().max_by_key(|(_, limit)| *limit)?;
        let shares = if *largest.1 >= principal {
            BTreeMap::from([(largest.0.clone(), principal)])
        } else {
            apportion(&self.limits, principal)
        };
        let joint = shares.len() > 1;
        Some(
            shares
                .into_iter()
                .filter(|(_, n)| *n > 0)
                .map(|(lender, principal)| RetrofitLoan {
                    kit: if joint {
                        format!("{kit}|share:{lender}")
                    } else {
                        kit.into()
                    },
                    borrower: plant.organization(),
                    firm: plant.firm(),
                    lender,
                    issued_day: day,
                    invoice,
                    principal,
                    total_due: annuity(principal),
                    equipment_pledge: pledge.clone(),
                    paid_principal: 0,
                    paid_interest: 0,
                    first_overdue_day: None,
                    default_day: None,
                    estate_day: None,
                })
                .collect(),
        )
    }
}

impl InitialWorld {
    fn retrofit_opening_equipment_book(&self, firm: &str) -> Option<i64> {
        self.enterprise_opening.industry.get(firm)?.daily_capacity
            .checked_mul(self.equipment_book_value())
            .filter(|n| (1..=MAX_AMOUNT).contains(n))
    }

    pub(in crate::formal_bootstrap) fn retrofit_unpledged_opening_book(
        &self, plant: &IndustrialPlant,
    ) -> Option<i64> {
        let firm = plant.firm();
        let org = plant.organization();
        // No paper plant or repledge of an impaired/encumbered fixed asset.
        if !self.enterprises.industry_batches.as_ref()
            .and_then(|b| b.get(&firm)).is_some_and(|&n| n > 0)
            || self.private_credit().loans().any(|l| {
                l.order.borrower == org && !l.closed
            })
            || self.private_credit().retrofit_loans().any(|loan| {
                loan.borrower == org && loan.estate_day.is_none() && loan.remaining_principal() > 0
            })
            || self.private_credit().sites.get(&org).is_some_and(|site| {
                site.original_equity_extinguished || site.liquidation_estate.is_some()
                    || !site.equipment_disposals.is_empty()
            })
        {
            return None;
        }
        self.retrofit_opening_equipment_book(&firm)
    }

    pub(in crate::formal_bootstrap) fn retrofit_equipment_pledge(
        &self, plant: &IndustrialPlant, machinery_purchase: i64,
    ) -> Option<EquipmentPledge> {
        if !(1..=MAX_AMOUNT).contains(&machinery_purchase) { return None; }
        Some(EquipmentPledge {
            installed_book: self.retrofit_unpledged_opening_book(plant)?,
            purchased_machinery: machinery_purchase,
        })
    }

    pub(in crate::formal_bootstrap) fn retrofit_pledge_current(
        &self, plant: &IndustrialPlant, machinery_purchase: i64, loans: &[RetrofitLoan],
    ) -> bool {
        let Some(first) = loans.first() else { return false; };
        first.equipment_pledge == self.retrofit_equipment_pledge(plant, machinery_purchase)
            && self.retrofit_offer(plant).is_some_and(|offer| loans.iter().all(|loan| {
                offer.limits.get(&loan.lender).is_some_and(|&cap| loan.principal <= cap)
            }))
    }

    pub(in crate::formal_bootstrap) fn retrofit_contract_principal_valid(
        &self, loans: &[&RetrofitLoan], paid_machinery: Option<i64>,
    ) -> bool {
        let Some(first) = loans.first() else { return false; };
        let total: i128 = loans.iter().map(|l| i128::from(l.principal)).sum();
        if !(1..=MAX_AMOUNT).contains(&first.invoice)
            || !(i128::from(PERIODS)..=i128::from(first.invoice)).contains(&total)
            || loans.iter().any(|l| l.equipment_pledge != first.equipment_pledge
                || l.principal <= 0)
        {
            return false;
        }
        match &first.equipment_pledge {
            None => total == i128::from(advance(first.invoice)),
            Some(pledge) => (1..=first.invoice).contains(&pledge.purchased_machinery)
                && paid_machinery == Some(pledge.purchased_machinery)
                && self.retrofit_opening_equipment_book(&first.firm) == Some(pledge.installed_book)
                && total > i128::from(advance(first.invoice))
                && total <= i128::from(pledge.cap()),
        }
    }

    pub(in crate::formal_bootstrap) fn retrofit_offer(
        &self,
        plant: &IndustrialPlant,
    ) -> Option<Offer> {
        let credit = self.private_credit();
        let org = plant.organization();
        if credit.banks.contains_key(&org)
            || credit.cases.contains_key(&org)
            || credit
                .sites
                .get(&org)
                .is_some_and(|s| s.operator != org || s.status != EnterpriseStatus::Operating)
            || credit.loans().any(|l| {
                l.order.borrower == org && (l.written_off > 0 || l.first_overdue_day.is_some())
            })
            || credit.retrofit_loans().any(|l| {
                l.borrower == org && (l.default_day.is_some() || l.remaining_principal() > 0)
            })
        {
            return None;
        }
        let candidates = credit.banks().filter_map(|bank| {
            let id = &bank.organization;
            if bank.status != BankStatus::Operating
                || self.crisis_bank_restricted(id)
            {
                return None;
            }
            bank.check_reserve(&self.ledger).ok()?;
            let balance = bank.balance(&self.ledger)?;
            let limit = self.bank_approval_room(id,&org,LoanPurpose::Expansion)
                .min(bank.cash_for_new_risk(balance.available))
                .min(balance.cash - bank.reserve_commitment());
            let unit = self.organization(id)?.unit.clone();
            (limit > 0).then(|| (id.clone(), unit, limit))
        });
        let policy = self.trade_policy();
        let destination = self
            .credit_center(plant)
            .ok()
            .and_then(|center| center.strip_prefix("market:center:").map(str::to_owned))
            .or_else(|| {
                self.transport
                    .network()
                    .area_node(&plant.polity)
                    .map(str::to_owned)
            });
        let mut limits = BTreeMap::new();
        for (id, unit, cap) in candidates {
            if unit != plant.polity {
                let Some(to) = &destination else { continue };
                let Some(from) = self.transport.network().area_node(&unit).map(str::to_owned)
                else {
                    continue;
                };
                let Some(modes) =
                    policy.modes(&unit, &plant.polity, Some(&[from.clone(), to.clone()]))
                else {
                    continue;
                };
                // Use the live reverse route tree, including closures and
                // naval restrictions. Looking up credit consumes no slots.
                let (Some(start), Some(end)) = (
                    self.transport.freight_station(&from),
                    self.transport.freight_station(to),
                ) else {
                    continue;
                };
                if start != end
                    && self.transport.freight_rates_from(start, end, modes, false)[start].is_none()
                {
                    continue;
                }
            }
            limits.insert(id, cap);
        }
        let limit = limits
            .values()
            .fold(0i64, |n, cap| (n + cap).min(MAX_AMOUNT));
        (limit >= PERIODS).then_some(Offer { limits, limit })
    }

    pub(in crate::formal_bootstrap) fn service_retrofits(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        let mut groups = BTreeMap::<String, Vec<RetrofitLoan>>::new();
        for l in self.private_credit().retrofit_loans() {
            if l.default_day.is_none()
                && day > l.issued_day
                && (l.first_overdue_day.is_some() || (day - l.issued_day) % PERIOD_DAYS == 0)
            {
                groups.entry(l.order().into()).or_default().push(l.clone());
            }
        }
        // Only senior wage claims stay unchanged across orders; balances and
        // dividend holds must be read again after each batch payment.
        let several_orders = groups.len() > 1;
        let mut senior_wages = None;
        // The daily close services these orders before working credit.
        // Preserve the guarantor's own scheduled claims, including any
        // installment still awaiting its turn in this same collection.
        let mut senior_dues = None;
        for (order, mut loans) in groups {
            let batch = format!("retrofit-service:{order}:{day}");
            if loans.iter().all(|l| l.remaining_principal() == 0)
                || self.ledger.has_payment_batch(&batch)
            {
                continue;
            }
            let loan = &loans[0];
            let balance = self
                .ledger
                .default_account(&loan.firm)
                .ok_or_else(|| invalid("missing retrofit payer"))?;
            let payer = balance.account_id;
            let unpaid = if several_orders {
                senior_wages.get_or_insert_with(|| self.wages.unpaid_by_account())
                    .get(payer).copied().unwrap_or(0)
            } else {
                self.wages.unpaid_for(payer)
            };
            let guard = self.ledger.dividend_guard(payer, &loan.firm);
            let cash = if unpaid > 0 { 0 } else { (balance.available - guard).max(0) };
            let due = loans.iter().map(|l| {
                let (p, i) = l.due(day);
                i128::from(p) + i128::from(i)
            }).sum::<i128>();
            let borrower = loan.borrower.clone();
            let subsidy = if unpaid == 0 && due > i128::from(cash) {
                self.guaranteed_enterprise(&borrower).and_then(|child| {
                    let parent = child.parent()?.as_str();
                    let reserve = senior_dues.get_or_insert_with(|| {
                        let mut totals = self.factory_invoice_dues(day);
                        for (id, amount) in self.private_credit().debts_due(day) {
                            *totals.entry(id).or_default() += amount;
                        }
                        totals
                    });
                    let own = self.private_credit().retrofit_loans().filter(|l|
                        l.borrower == parent && l.default_day.is_none() && l.estate_day.is_none())
                        .map(|l| {
                            let (p, i) = l.due(day);
                            i128::from(p) + i128::from(i)
                        }).sum::<i128>();
                    self.retrofit_guarantee(child, payer, due, guard,
                        reserve.get(parent).copied().unwrap_or(0) + own)
                })
            } else { None };
            let cash = cash + subsidy.as_ref().map_or(0, |g| g.amount);
            let mut flows = Vec::new();
            let paid = settle(&mut loans, day, cash);
            for (loan, &(principal, interest)) in loans.iter().zip(&paid) {
                let key = &loan.kit;
                let bank = &self.private_credit().banks[&loan.lender];
                bank.check_reserve(&self.ledger)?;
                if bank.interest_received > MAX_AMOUNT - interest {
                    return Err(invalid("retrofit interest exceeds bank limits"));
                }
                flows.extend(
                    [
                        ("private_loan_interest", interest),
                        ("loan_repayment", principal),
                    ]
                    .into_iter()
                    .filter(|(_, n)| *n > 0)
                    .map(|(kind, amount)| Cashflow {
                        id: format!("private_credit:{kind}:{key}:{day}"),
                        from: payer.into(),
                        to: bank.account.clone(),
                        amount,
                        minute,
                        kind: kind.into(),
                        reference: key.clone(),
                        external_order: false,
                    }),
                );
            }
            let legs: Vec<_> = flows.iter().map(|f| f.leg()).collect();
            let ledger = self.finance.trade_ledger(&mut self.ledger)?;
            if let Some(grant) = subsidy {
                let id = format!("affiliation:guarantee:retrofit:{day}:{order}");
                ledger.guaranteed_retrofit_payment(PaymentLeg {
                    id: &id, from: &grant.from, to: &grant.to, amount: grant.amount,
                    kind: "production_subsidy", reference: &borrower,
                }, &batch, &legs, minute)?;
            } else {
                ledger.batch_payment(&batch, &legs, minute, &BTreeMap::new())?;
            }
            let credit = &mut self.finance.private_credit;
            for (loan, (_, interest)) in loans.into_iter().zip(paid) {
                if loan.default_day.is_some() {
                    self.ledger
                        .mark_exception(&loan.issue_id(), Exception::Default)?;
                }
                let lender = loan.lender.clone();
                credit.banks.get_mut(&lender).unwrap().interest_received += interest;
                credit.retrofits.insert(loan.kit.clone(), loan);
                credit.update_reserve(&mut self.ledger, &lender)?;
            }
            for f in flows {
                credit.flows.insert(f.id.clone(), f);
            }
        }
        Ok(())
    }

    fn retrofit_pledge_history_clear(&self, loan: &RetrofitLoan) -> bool {
        let credit = self.private_credit();
        // Restore cannot rely on today's outstanding balance: both loans
        // might have been repaid since a historical double pledge.
        let paid_before = |key: &str, issuing_day: i64| {
            credit.flows.values()
                .filter(|flow| flow.funded_loan_ref() == Some(key) && flow.kind == "loan_repayment"
                    && flow.minute / MINUTES_PER_DAY <= issuing_day)
                .map(|flow| i128::from(flow.amount)).sum::<i128>()
        };
        credit.retrofit_loans().filter(|other| {
            other.borrower == loan.borrower && other.order() != loan.order()
        }).all(|other| {
            if other.issued_day < loan.issued_day {
                paid_before(&other.kit, loan.issued_day) == i128::from(other.principal)
            } else if other.issued_day > loan.issued_day {
                paid_before(&loan.kit, other.issued_day) == i128::from(loan.principal)
            } else {
                false
            }
        }) && credit.loans().filter(|other| other.order.borrower == loan.borrower)
            .all(|other| {
                if other.issued_day < loan.issued_day {
                    paid_before(&other.order.id, loan.issued_day) == i128::from(other.order.principal)
                } else if other.issued_day > loan.issued_day {
                    paid_before(&loan.kit, other.issued_day) == i128::from(loan.principal)
                } else {
                    false
                }
            })
    }

    pub(in crate::formal_bootstrap) fn validate_retrofits(&self) -> io::Result<()> {
        let credit = self.private_credit();
        let bad = || invalid("retrofit credit differs from freight, contract or settlement");
        let mut groups = BTreeMap::<&str, Vec<&RetrofitLoan>>::new();
        for (key, loan) in &credit.retrofits {
            if key != &loan.kit {
                return Err(bad());
            }
            groups.entry(loan.order()).or_default().push(loan);
        }
        for (order, loans) in groups {
            let first = loans[0];
            let machinery_purchase = first.equipment_pledge.as_ref().and_then(|_| {
                self.retrofit_machinery_invoice(order, &first.firm, first.issued_day)
            });
            if !self.retrofit_contract_principal_valid(&loans, machinery_purchase) {
                return Err(invalid(format!("改造贷款 {order} 的本金、设备发票或抵押限额不符")));
            }
            for &loan in &loans {
                let key = &loan.kit;
                let bank = credit.banks.get(&loan.lender).ok_or_else(bad)?;
                let plant = &self
                    .enterprises
                    .lines
                    .get(&loan.firm)
                    .ok_or_else(bad)?
                    .plant;
                let payer = plant.account();
                let issue = credit.flows.get(&loan.issue_id()).ok_or_else(bad)?;
                let expected = if loans.len() == 1 {
                    order.to_owned()
                } else {
                    format!("{order}|share:{}", loan.lender)
                };
                if *key != expected
                    || loan.invoice != first.invoice
                    || loan.issued_day != first.issued_day
                    || loan.estate_day != first.estate_day
                    || loan.borrower != plant.organization()
                    || loan.borrower == loan.lender
                    || !self
                        .ledger
                        .has_payment_batch(&format!("retrofit-funding:{key}"))
                    || !(0..=self.clock.current_day()).contains(&loan.issued_day)
                    || !(1..=MAX_AMOUNT).contains(&loan.invoice)
                    || loan.equipment_pledge.is_some() && !self.retrofit_pledge_history_clear(loan)
                    || loan.total_due != annuity(loan.principal)
                    || self.retrofit_invoice(order, &loan.firm, loan.issued_day)
                        != Some(loan.invoice)
                    || issue.from != bank.account
                    || issue.to != payer
                    || issue.kind != "loan_issue"
                    || issue.amount != loan.principal
                    || issue.reference != *key
                    || issue.minute != loan.issued_day * MINUTES_PER_DAY
                {
                    return Err(invalid(format!("改造贷款 {key} 的合同、货批或第 {} 日放款凭证不符", loan.issued_day)));
                }
            }
            let mut replay: Vec<_> = loans
                .iter()
                .map(|&loan| RetrofitLoan {
                    paid_principal: 0,
                    paid_interest: 0,
                    first_overdue_day: None,
                    default_day: None,
                    ..loan.clone()
                })
                .collect();
            let loan = first;
            let mut counts = vec![1usize; loans.len()];
            let last = self
                .clock
                .current_day()
                .min(loan.issued_day + PERIOD_DAYS * (PERIODS + DEFAULT_PERIODS_IN_ARREARS));
            for day in loan.issued_day + PERIOD_DAYS..=last {
                if replay[0].default_day.is_some()
                    || replay.iter().all(|l| l.remaining_principal() == 0)
                {
                    break;
                }
                if replay[0].first_overdue_day.is_none()
                    && (day - loan.issued_day) % PERIOD_DAYS != 0
                {
                    continue;
                }
                let mut actual = Vec::new();
                let mut total = 0i64;
                for (loan, count) in loans.iter().zip(&mut counts) {
                    let key = &loan.kit;
                    let bank = &credit.banks[&loan.lender];
                    let payer = self.enterprises.lines[&loan.firm].plant.account();
                    let mut paid = |kind: &str| -> io::Result<i64> {
                        let id = format!("private_credit:{kind}:{key}:{day}");
                        let Some(f) = credit.flows.get(&id) else {
                            return Ok(0);
                        };
                        if f.kind != kind
                            || f.from != payer
                            || f.to != bank.account
                            || f.reference != *key
                            || f.minute != day * MINUTES_PER_DAY
                        {
                            return Err(invalid(format!("改造贷款收款凭证 {id} 的日期、账户或合同引用不符")));
                        }
                        *count += 1;
                        Ok(f.amount)
                    };
                    let principal = paid("loan_repayment")?;
                    let interest = paid("private_loan_interest")?;
                    total = total
                        .checked_add(principal)
                        .and_then(|v| v.checked_add(interest))
                        .ok_or_else(bad)?;
                    actual.push((principal, interest));
                }
                let expected = settle(&mut replay, day, total);
                if expected != actual {
                    return Err(invalid(format!("改造贷款 {order} 第 {day} 日本息分摊应为 {expected:?}，实收 {actual:?}")));
                }
            }
            for ((loan, mut replay), mut count) in loans.into_iter().zip(replay).zip(counts) {
                let key = &loan.kit;
                let bank = &credit.banks[&loan.lender];
                let payer = self.enterprises.lines[&loan.firm].plant.account();
                let estate = self
                    .auctions()
                    .listings()
                    .map(|(_, lot)| lot)
                    .chain(self.auctions().sales().map(|(lot, _)| lot))
                    .find(|lot| lot.loans.contains(key)).map(|lot| (lot.firm.as_str(),lot.listed,lot.sale.as_ref().map(|s|s.day)))
                    .or_else(|| { let (org,start,end)=self.auctions().archived_loan_dates(key)?;
                        Some((credit.sites.get(org)?.firm.as_str(),start,Some(end))) });
                if loan.estate_day != estate.map(|(_,listed,_)| listed) {
                    return Err(bad());
                }
                if let Some((firm,listed,end)) = estate {
                    let default = replay.default_day.ok_or_else(bad)?;
                    if default > listed || firm != loan.firm {
                        return Err(bad());
                    }
                    for f in credit.flows.values().filter(|f| {
                        f.reference == *key
                            && (f.id.starts_with("private_credit:recovery:")
                                || f.id.starts_with("private_credit:estate_interest:"))
                    }) {
                        let day = f.minute / MINUTES_PER_DAY;
                        if f.from != payer
                            || f.to != bank.account
                            || day < listed
                            || end.is_some_and(|end| day > end)
                        {
                            return Err(bad());
                        }
                        match f.kind.as_str() {
                            "loan_repayment"
                                if f.id.starts_with("private_credit:recovery:")
                                    && f.amount <= replay.remaining_principal() =>
                            {
                                replay.paid_principal += f.amount
                            }
                            "private_loan_interest"
                                if f.id.starts_with("private_credit:estate_interest:")
                                    && f.amount <= replay.due(default).1 =>
                            {
                                replay.paid_interest += f.amount
                            }
                            _ => return Err(bad()),
                        }
                        count += 1;
                    }
                }
                if replay != *loan {
                    return Err(invalid(format!("改造贷款 {key} 截至第 {last} 日重放本息及逾期、违约日 {:?}，存档 {:?}",
                        (replay.paid_principal, replay.paid_interest, replay.first_overdue_day, replay.default_day),
                        (loan.paid_principal, loan.paid_interest, loan.first_overdue_day, loan.default_day))));
                }
                let recorded = credit.flows.values()
                    .filter(|f| f.funded_loan_ref() == Some(key.as_str())).count();
                if count != recorded {
                    return Err(invalid(format!("改造贷款 {key} 重放 {count} 笔，登记 {recorded} 笔")));
                }
                if loan.default_day.is_some() && !self.ledger.has_default(&loan.issue_id()) {
                    return Err(invalid(format!("改造贷款 {key} 缺少违约标记")));
                }
            }
        }
        Ok(())
    }
}

impl Cashflow {
    pub(in crate::formal_bootstrap) fn leg(&self) -> PaymentLeg<'_> {
        PaymentLeg {
            id: &self.id,
            from: &self.from,
            to: &self.to,
            amount: self.amount,
            kind: &self.kind,
            reference: &self.reference,
        }
    }
}

impl RetrofitLoan {
    pub(in crate::formal_bootstrap) fn funding(
        &self,
        credit: &PrivateCredit,
        payer: &str,
    ) -> Cashflow {
        Cashflow {
            id: self.issue_id(),
            from: credit.banks[&self.lender].account.clone(),
            to: payer.into(),
            amount: self.principal,
            minute: self.issued_day * MINUTES_PER_DAY,
            kind: "loan_issue".into(),
            reference: self.kit.clone(),
            external_order: false,
        }
    }
}

#[cfg(test)]
#[test]
fn equipment_pledge_ltv_caps_combined_equipment_and_rounds_down() {
    let pledge = EquipmentPledge { installed_book: 10_000, purchased_machinery: 31_801 };
    assert_eq!(pledge.cap(), 35_530);
}
