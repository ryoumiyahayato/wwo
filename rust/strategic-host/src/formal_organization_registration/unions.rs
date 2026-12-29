//! One petition covers a fixed shift roster. The host supplies local replacement
//! costs and orders before scheduling. This module posts relief, never wages or sales.
use super::{InitialWorld, OrganizationKind, MAX_COLLECTIVE_PAYEES};
use crate::{
    formal_ledger::{PaymentLeg, MAX_AMOUNT},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[cfg(test)]
#[path = "unions_tests.rs"]
mod tests;

/// Required daily quantities valued locally, even when households cannot buy them.
#[derive(Clone, Copy, Debug)]
pub struct LivingBasket {
    pub food: i64,
    pub fuel: i64,
    pub clothing: i64,
}

impl LivingBasket {
    fn cost(self) -> io::Result<i64> {
        [self.food, self.fuel, self.clothing]
            .into_iter()
            .try_fold(0_i64, |sum, n| {
                if !(0..=MAX_AMOUNT - sum).contains(&n) {
                    return Err(invalid("invalid local basket"));
                }
                Ok(sum + n)
            })
            .and_then(|n| if n > 0 { Ok(n) } else { Err(invalid("empty local basket")) })
    }
}

pub struct UnionPetition {
    pub enterprise: String,
    pub workers: u64,
    pub signers: BTreeSet<String>,
    pub daily_wage: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnionLaw {
    Legal,
    Underground,
    Suppressed,
}

#[derive(Clone, Copy, Debug)]
pub enum EmployerResponse<'a> {
    Refuse,
    Offer { representative: &'a str, daily_wage: i64 },
}

/// One shift per worker. Inputs, sale and wages are in minor units per shift.
/// The buyer is a Ledger owner. Quotes alone cannot fund the order.
#[derive(Clone, Copy, Debug)]
pub struct LaborConditions<'a> {
    pub basket: LivingBasket,
    pub law: UnionLaw,
    pub strike_margin_bp: u16,
    pub delivered_input: i64,
    pub sale: i64,
    pub orders: u64,
    pub kits: u64,
    pub buyer: &'a str,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ReturnReason {
    Agreement,
    StandDown,
    Exhaustion,
    Suppression,
    RosterChanged,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum UnionPhase {
    Forming,
    Legal,
    Underground,
    Bargaining,
    Strike,
    Return(ReturnReason),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct UnionShift {
    pub day: i64,
    pub striking: u64,
    pub idle: u64,
    pub working: u64,
    pub signer_shifts: u64,
    pub daily_wage: i64,
    pub relief: i64,
    pub refunded: i64,
}

impl UnionShift {
    pub fn present(&self) -> u64 {
        self.working + self.idle
    }

    /// Apply before booking labor, buying inputs or accruing wages.
    pub fn batch_limit(&self, crew: u64) -> Option<u64> {
        self.working.checked_div(crew)
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LaborUnion {
    pub enterprise: String,
    pub workers: u64,
    pub daily_wage: i64,
    pub phase: UnionPhase,
    pub last_shift: Option<UnionShift>,
    signers: BTreeSet<String>,
    roster_carry: u64,
}

impl LaborUnion {
    pub fn dissolved(&self) -> bool {
        matches!(
            self.phase,
            UnionPhase::Return(ReturnReason::Exhaustion | ReturnReason::Suppression | ReturnReason::RosterChanged)
        )
    }

    pub fn is_member(&self, person: &str) -> bool {
        !self.dissolved() && self.signers.contains(person)
    }

    pub fn member_count(&self) -> u64 {
        if self.dissolved() {
            0
        } else {
            self.signers.len() as u64
        }
    }

    fn shares(&self, payment: i64) -> impl Iterator<Item = (&str, i64)> {
        let count = self.signers.len() as i64;
        self.signers
            .iter()
            .enumerate()
            .map(move |(i, person)| (person.as_str(), payment / count + i64::from((i as i64) < payment % count)))
    }

    fn quorum(&self, law: UnionLaw) -> bool {
        let signed = u128::from(self.member_count());
        let workers = u128::from(self.workers);
        match law {
            UnionLaw::Legal => signed * 2 > workers,
            UnionLaw::Underground => signed * 3 >= workers * 2,
            UnionLaw::Suppressed => false,
        }
    }

    fn schedule(&self, day: i64, phase: UnionPhase, wage: i64, capacity: u64, payment: i64) -> (UnionShift, u64) {
        let signed = self.signers.len() as u64;
        let striking = if phase == UnionPhase::Strike { signed } else { 0 };
        let present = self.workers - striking;
        let working = capacity.min(present);
        // Keep fractional scheduling priority across scarce orders, never
        // fractional workers. Strikers do not spend their rotation priority.
        let (signer_shifts, carry) = if striking > 0 {
            (0, self.roster_carry)
        } else {
            let weight = u128::from(working) * u128::from(signed) + u128::from(self.roster_carry);
            let all = u128::from(self.workers);
            ((weight / all) as u64, (weight % all) as u64)
        };
        (
            UnionShift {
                day,
                striking,
                idle: present - working,
                working,
                signer_shifts,
                daily_wage: wage,
                relief: if striking > 0 { payment } else { 0 },
                refunded: if striking == 0 { payment } else { 0 },
            },
            carry,
        )
    }
}

impl InitialWorld {
    pub fn labor_union(&self, id: &str) -> Option<&LaborUnion> {
        self.organization_members.labor_unions.get(id)
    }

    pub fn union_shift(&self, enterprise: &str) -> Option<UnionShift> {
        self.organization_members
            .labor_unions
            .values()
            .filter(|u| u.enterprise == enterprise)
            .filter_map(|u| u.last_shift)
            .find(|s| s.day == self.clock.current_day())
    }

    pub fn on_union_strike(&self, person: &str) -> bool {
        self.organization_members.labor_unions.values().any(|u| {
            u.is_member(person) && u.last_shift.is_some_and(|s| s.day == self.clock.current_day() && s.striking > 0)
        })
    }

    fn union_roster_matches(&self, union: &LaborUnion, opening: bool) -> bool {
        let Some(org) = self.organization(&union.enterprise) else { return false };
        let Some(firm) = org.firm.as_deref() else { return false };
        // Named contracts and industrial labor pools have different authorities.
        // A petition neither hires people nor materializes statistical workers.
        if org.jobs.is_empty() {
            let Some((plant, _)) = self.industrial_plants().find(|(plant, _)| plant.firm() == firm) else {
                return false;
            };
            let staffed = self.enterprises.industry_staffed_positions.get(firm).copied().unwrap_or(0);
            return union.workers <= staffed.max(0) as u64
                && union.signers.iter().all(|p| {
                    self.population
                        .unit_for_person(p)
                        .is_some_and(|unit| self.population.pool_in_scope(unit, &plant.labor_pool))
                        && !self.work.has_contract(p)
                        && !self.org_can_operate(&org.id, p)
                        && self.eligible_for_civil_work(p)
                });
        }
        let employed = self
            .named_people()
            .filter(|p| self.work.contract(&self.work_opening, p).is_some_and(|job| job.employer == firm))
            .count() as u64;
        employed == union.workers
            && union.signers.iter().all(|p| {
                self.work.contract(&self.work_opening, p).is_some_and(|job| {
                    job.employer == firm && (!opening || job.wage_per_hour * job.hours == union.daily_wage)
                })
            })
    }

    /// The petition itself is the signers' consent. Dues are separate,
    /// individually authorized FundPayment::Dues orders on the new zero account.
    pub fn register_labor_union(
        &mut self,
        key: &str,
        petition: UnionPetition,
        basket: LivingBasket,
    ) -> io::Result<String> {
        let id = format!("organization:union_{key}");
        let org = self.collective_identity(&id, &petition.enterprise, OrganizationKind::LaborUnion)?;
        let union = LaborUnion {
            enterprise: petition.enterprise,
            workers: petition.workers,
            daily_wage: petition.daily_wage,
            signers: petition.signers,
            phase: UnionPhase::Forming,
            last_shift: None,
            roster_carry: 0,
        };
        if !(1..basket.cost()?).contains(&union.daily_wage)
            || union.signers.is_empty()
            || union.member_count() > union.workers
            || union.signers.len() > MAX_COLLECTIVE_PAYEES
            || union.signers.iter().any(|p| {
                self.ledger.default_account(p).is_none() || !self.person_age_years(p).is_ok_and(|age| age >= 18)
            })
            || self
                .organization_members
                .labor_unions
                .values()
                .any(|u| !u.dissolved() && (u.enterprise == union.enterprise || !u.signers.is_disjoint(&union.signers)))
            || self.union_shift(&union.enterprise).is_some()
            || !self.union_roster_matches(&union, true)
        {
            return Err(invalid("invalid union petition or conflicting workforce"));
        }
        self.create_organization_fund(&id)?;
        self.register_civil_org(&org)?;
        self.runtime_organizations.insert(id.clone(), org);
        self.organization_members.labor_unions.insert(id.clone(), union);
        self.initialize_organization_office(&id);
        Ok(id)
    }

    pub fn settle_union_shift(
        &mut self,
        id: &str,
        terms: LaborConditions<'_>,
        response: EmployerResponse<'_>,
    ) -> io::Result<UnionShift> {
        use ReturnReason::*;
        use UnionPhase::*;
        let day = self.clock.current_day();
        let union = self.labor_union(id).ok_or_else(|| invalid("unknown labor union"))?;
        if union.dissolved()
            || union.last_shift.is_some_and(|s| s.day >= day)
            || terms.strike_margin_bp > 10_000
            || !(0..=MAX_AMOUNT).contains(&terms.delivered_input)
            || !(0..=MAX_AMOUNT).contains(&terms.sale)
        {
            return Err(invalid("inactive union, repeated shift or invalid local terms"));
        }
        let basket = terms.basket.cost()?;
        let employer = self.organization(&union.enterprise).unwrap();
        let firm = employer.firm.as_deref().unwrap();
        let operating = !self.enterprises.stopped.contains(firm);
        let cash = self.ledger.default_account(firm).unwrap().available;
        let fund = self.organization_fund(id).ok_or_else(|| invalid("missing strike fund"))?;
        let buyer = self.ledger.default_account(terms.buyer).ok_or_else(|| invalid("unknown commissioning buyer"))?;
        if terms.buyer == firm || buyer.account_id == fund.account_id || fund.reserved != 0 {
            return Err(invalid("invalid strike financing"));
        }
        let capacity = |wage: i64| {
            let cost = terms.delivered_input + wage;
            if !operating || cost >= terms.sale {
                return 0;
            }
            union
                .workers
                .min(terms.kits)
                .min(terms.orders)
                .min((buyer.available / terms.sale) as u64)
                .min((cash / cost) as u64)
        };
        let mut wage = union.daily_wage;
        let mut payment = 0;
        let registered = if terms.law == UnionLaw::Legal { Legal } else { Underground };
        let mandate = wage < basket && union.quorum(terms.law);
        let phase = if terms.law == UnionLaw::Suppressed {
            Return(Suppression)
        } else if !self.union_roster_matches(union, false) {
            Return(RosterChanged)
        } else {
            match union.phase {
                Forming | Return(_) => registered,
                Legal | Underground => {
                    if mandate {
                        Bargaining
                    } else {
                        registered
                    }
                }
                Bargaining | Strike if !mandate => Return(StandDown),
                Bargaining | Strike => {
                    let mut agreed = false;
                    if let EmployerResponse::Offer { representative, daily_wage } = response {
                        if !self.enterprise_consent(&union.enterprise, representative)
                            || !(1..=MAX_AMOUNT).contains(&daily_wage)
                        {
                            return Err(invalid("unauthorized or invalid wage offer"));
                        }
                        if daily_wage >= basket && capacity(daily_wage) > 0 {
                            wage = daily_wage;
                            agreed = true;
                        }
                    }
                    let margin = i128::from(terms.sale - terms.delivered_input - wage);
                    if agreed {
                        Return(Agreement)
                    } else if capacity(wage) == 0
                        || margin * 10_000 < i128::from(terms.strike_margin_bp) * i128::from(terms.sale)
                    {
                        Return(StandDown)
                    } else if fund.available / basket < union.signers.len() as i64 {
                        Return(Exhaustion)
                    } else {
                        if union.signers.iter().any(|p| self.work.booking(p).is_some()) {
                            return Err(invalid("cannot strike after booking labor"));
                        }
                        payment = basket * union.signers.len() as i64;
                        Strike
                    }
                }
            }
        };
        let refund = matches!(phase, Return(Exhaustion | Suppression | RosterChanged));
        if refund {
            payment = fund.available;
        }
        let (shift, carry) = union.schedule(day, phase, wage, capacity(wage), payment);
        if payment > 0 {
            let batch = format!("union_shift:{id}:{day}");
            let purpose = if refund { "union_refund" } else { "strike_relief" };
            // Refund the final minor units in stable signer order.
            let rows = union
                .shares(payment)
                .map(|(person, amount)| {
                    let to = self.ledger.default_account(person).ok_or_else(|| invalid("missing signer account"))?;
                    Ok((format!("{batch}:{person}"), to.account_id.to_owned(), amount))
                })
                .collect::<io::Result<Vec<_>>>()?;
            let from = fund.account_id.to_owned();
            let legs: Vec<_> = rows
                .iter()
                .filter(|(_, _, n)| *n > 0)
                .map(|(key, to, n)| PaymentLeg {
                    id: key,
                    from: &from,
                    to,
                    amount: *n,
                    kind: "crisis_relief",
                    reference: purpose,
                })
                .collect();
            self.ledger.batch_payment(&batch, &legs, self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        }
        let union = self.organization_members.labor_unions.get_mut(id).unwrap();
        union.phase = phase;
        union.daily_wage = wage;
        union.last_shift = Some(shift);
        union.roster_carry = carry;
        if union.dissolved() {
            let key = crate::formal_bootstrap::market_party::OrgId::new(id)?;
            self.org_registry.offices.0.remove(&key);
        }
        Ok(shift)
    }

    pub(super) fn validate_labor_unions(&self) -> io::Result<()> {
        let mut workplaces = BTreeSet::new();
        let mut members = BTreeSet::new();
        for (id, u) in &self.organization_members.labor_unions {
            let fund = self.organization_fund(id).ok_or_else(|| invalid("missing union fund"))?;
            let signed = u.signers.len() as u64;
            if signed == 0
                || u.signers.len() > MAX_COLLECTIVE_PAYEES
                || signed > u.workers
                || u.roster_carry >= u.workers
                || !(1..=MAX_AMOUNT).contains(&u.daily_wage)
                || fund.reserved != 0
                || u.signers
                    .iter()
                    .any(|p| !self.identities.contains_key(p) || self.ledger.default_account(p).is_none())
                || (u.dissolved() && fund.cash != 0)
                || (!u.dissolved()
                    && (!workplaces.insert(&u.enterprise) || u.signers.iter().any(|p| !members.insert(p))))
                || (u.phase == UnionPhase::Forming) != u.last_shift.is_none()
            {
                return Err(invalid("invalid saved union roster or fund"));
            }
            if let Some(s) = u.last_shift {
                if !(0..=self.clock.current_day()).contains(&s.day)
                    || s.daily_wage != u.daily_wage
                    || s.striking != if u.phase == UnionPhase::Strike { signed } else { 0 }
                    || s.working.checked_add(s.idle) != Some(u.workers - s.striking)
                    || s.signer_shifts > s.working
                    || s.signer_shifts > signed - s.striking
                    || s.working - s.signer_shifts > u.workers - signed
                    || !(0..=MAX_AMOUNT).contains(&s.relief)
                    || !(0..=MAX_AMOUNT).contains(&s.refunded)
                    || (s.relief > 0) != (s.striking > 0)
                    || (s.refunded > 0 && !u.dissolved())
                {
                    return Err(invalid("invalid saved union shift"));
                }
                let batch = format!("union_shift:{id}:{}", s.day);
                let paid = s.relief + s.refunded;
                if (paid > 0) != self.ledger.has_payment_batch(&batch) || s.relief % (signed as i64) != 0 {
                    return Err(invalid("unfunded saved union shift"));
                }
                for (person, n) in u.shares(paid) {
                    let to = self.ledger.default_account(person).unwrap();
                    let purpose = if u.dissolved() { "union_refund" } else { "strike_relief" };
                    if n > 0
                        && !self.ledger.has_payment(
                            &format!("{batch}:{person}"),
                            fund.account_id,
                            to.account_id,
                            n,
                            "crisis_relief",
                            purpose,
                        )
                    {
                        return Err(invalid("union shift differs from Ledger"));
                    }
                }
            }
        }
        Ok(())
    }
}
