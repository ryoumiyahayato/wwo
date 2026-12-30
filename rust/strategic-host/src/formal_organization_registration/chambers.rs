//! Membership, a signed compact and observed conduct are distinct facts.
//! Stock, output and quotes are inputs from the industry, never new inventories
//! or receipts. Only collected penalties move money here.
use super::{InitialWorld, OrganizationKind, OrganizationRole, MAX_COLLECTIVE_PAYEES};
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
#[path = "chambers_tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
pub enum Charter {
    Guild,
    Chamber,
}

/// An opt-in by the firm's manager, or by a self-managed industrial enterprise.
/// Protected cash is additional to any amount already held by the Ledger.
pub struct ChamberSignature<'a> {
    pub enterprise: &'a str,
    pub representative: &'a str,
    pub protected_cash: i64,
    pub pledge_limit: i64,
    pub input_gap: u64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Affiliation {
    representative: String,
    protected_cash: i64,
    signed: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CartelTerms {
    pub production_quota: u64,
    pub price_floor: i64,
    pub penalty: i64,
    pub trigger_bp: u16,
    pub legal_markup_bp: u16,
    pub complaint_limit: u32,
}

impl CartelTerms {
    fn valid(self) -> bool {
        self.production_quota > 0
            && (1..=MAX_AMOUNT).contains(&self.price_floor)
            && (1..=MAX_AMOUNT).contains(&self.penalty)
            && self.trigger_bp <= 10_000
            && self.complaint_limit > 0
    }
}

/// Opening saleable stock in the same good and market. Include non-signing
/// members in the denominator and all nonmembers in outside_stock.
pub struct CartelMarket {
    pub competitive_price: i64,
    pub outside_stock: u64,
    pub member_stock: BTreeMap<String, u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CartelGuidance {
    pub production_quota: u64,
    pub price_floor: Option<i64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MemberConduct {
    pub produced: u64,
    pub ask: Option<i64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MemberResult {
    pub actual: MemberConduct,
    pub over_quota: bool,
    pub undercut: bool,
    pub collected: i64,
    pub expelled: bool,
}

impl MemberResult {
    pub fn breached(self) -> bool {
        self.over_quota || self.undercut
    }

    /// An idle member provides no evidence of actual cooperation.
    pub fn cooperated(self) -> bool {
        !self.breached() && (self.actual.produced > 0 || self.actual.ask.is_some())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CartelSettlement {
    pub day: i64,
    pub competitive_price: i64,
    pub coordinated_floor: Option<i64>,
    pub results: BTreeMap<String, MemberResult>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Chamber {
    pub founder: String,
    pub good: String,
    pub charter: Charter,
    pub agreement: Option<CartelTerms>,
    pub last_settlement: Option<CartelSettlement>,
    members: BTreeMap<String, Affiliation>,
    complaints: BTreeSet<String>,
}

impl Chamber {
    pub fn members(&self) -> impl Iterator<Item = &str> {
        self.members.keys().map(String::as_str)
    }

    pub fn signed(&self, enterprise: &str) -> bool {
        self.members.get(enterprise).is_some_and(|member| member.signed)
    }

    pub fn active(&self) -> bool {
        self.members.values().filter(|member| member.signed).take(2).count() == 2
    }

    pub fn under_order(&self) -> bool {
        self.agreement.is_some_and(|t| self.complaints.len() >= t.complaint_limit as usize)
    }

    pub(super) fn representative_role(&self, world: &InitialWorld, person: &str) -> Option<OrganizationRole> {
        self.members.iter().find_map(|(firm, entry)| {
            (entry.representative == person && world.org_can_operate(firm, person))
                .then_some(if firm == &self.founder { OrganizationRole::Coordinator } else { OrganizationRole::Member })
        })
    }

    fn guidance(&self, market: &CartelMarket) -> io::Result<CartelGuidance> {
        let terms = self.agreement.filter(|_| self.active()).ok_or_else(|| invalid("no active compact"))?;
        if !(1..=MAX_AMOUNT).contains(&market.competitive_price) || !self.members.keys().eq(market.member_stock.keys())
        {
            return Err(invalid("incomplete stock or invalid competitive price"));
        }
        let mut total = u128::from(market.outside_stock);
        let mut controlled = 0_u128;
        let mut sellers = 0;
        for (firm, &stock) in &market.member_stock {
            total += u128::from(stock);
            if stock > 0 && self.signed(firm) {
                sellers += 1;
                controlled += u128::from(stock);
            }
        }
        let dominant = sellers >= 2 && controlled * 10_000 >= total * u128::from(terms.trigger_bp);
        Ok(CartelGuidance {
            production_quota: terms.production_quota,
            price_floor: (dominant && !self.under_order()).then_some(terms.price_floor),
        })
    }
}

impl InitialWorld {
    pub fn chamber(&self, id: &str) -> Option<&Chamber> {
        self.organization_members.chambers.get(id)
    }

    fn chamber_firm(&self, enterprise: &str, good: &str) -> io::Result<&super::Organization> {
        self.organization(enterprise)
            .filter(|org| org.kind == OrganizationKind::Enterprise && org.goods.iter().any(|g| g == good))
            .ok_or_else(|| invalid("enterprise outside chamber industry"))
    }

    /// Signatures require a shared freight saving or at least two feasible
    /// pledges. Pledges convey no cash, ownership or operating authority.
    pub fn register_chamber(
        &mut self,
        key: &str,
        good: &str,
        fixed_freight: i64,
        signatures: &[ChamberSignature<'_>],
    ) -> io::Result<String> {
        let first = signatures.first().ok_or_else(|| invalid("empty chamber"))?;
        let id = format!("organization:chamber_{key}");
        let org = self.collective_identity(&id, first.enterprise, OrganizationKind::Syndicate)?;
        if !(2..=MAX_COLLECTIVE_PAYEES).contains(&signatures.len()) || !(0..=MAX_AMOUNT).contains(&fixed_freight) {
            return Err(invalid("invalid chamber size or freight cost"));
        }
        let mut members = BTreeMap::new();
        let mut charter = Charter::Guild;
        let mut pooling = 0;
        let mut investors = 0;
        for s in signatures {
            let firm = self.chamber_firm(s.enterprise, good)?;
            let funds = self
                .ledger
                .default_account(firm.firm.as_deref().unwrap())
                .ok_or_else(|| invalid("missing firm cash"))?;
            if !self.enterprise_consent(s.enterprise, s.representative)
                || members.contains_key(s.enterprise)
                || !(0..funds.available).contains(&s.protected_cash)
                || !(0..=MAX_AMOUNT).contains(&s.pledge_limit)
            {
                return Err(invalid("duplicate, unauthorized or unfunded chamber signature"));
            }
            if firm.is_merchant() {
                charter = Charter::Chamber;
            }
            if fixed_freight > 0 && s.input_gap > 0 {
                pooling += 1;
            }
            if s.pledge_limit.min(funds.available - s.protected_cash) > 0 {
                investors += 1;
            }
            members.insert(
                s.enterprise.to_owned(),
                Affiliation {
                    representative: s.representative.into(),
                    protected_cash: s.protected_cash,
                    signed: false,
                },
            );
        }
        if signatures.iter().any(|s| !(pooling >= 2 && s.input_gap > 0 || investors >= 2 && s.pledge_limit > 0)) {
            return Err(invalid("no shared freight or investment incentive"));
        }
        let chamber = Chamber {
            founder: first.enterprise.into(),
            good: good.into(),
            charter,
            members,
            agreement: None,
            last_settlement: None,
            complaints: BTreeSet::new(),
        };
        self.create_organization_fund(&id)?;
        self.register_civil_org(&org)?;
        self.runtime_organizations.insert(id.clone(), org);
        self.organization_members.chambers.insert(id.clone(), chamber);
        self.initialize_organization_office(&id);
        Ok(id)
    }

    pub fn sign_cartel(&mut self, id: &str, enterprise: &str, actor: &str, terms: CartelTerms) -> io::Result<()> {
        if !terms.valid() || !self.enterprise_consent(enterprise, actor) {
            return Err(invalid("invalid or unauthorized compact"));
        }
        let chamber = self.organization_members.chambers.get_mut(id).ok_or_else(|| invalid("unknown chamber"))?;
        let member = chamber.members.get_mut(enterprise).ok_or_else(|| invalid("not a chamber member"))?;
        if member.signed || chamber.agreement.is_some_and(|prior| prior != terms) {
            return Err(invalid("repeated signature or incompatible compact"));
        }
        chamber.agreement = Some(terms);
        member.signed = true;
        Ok(())
    }

    pub fn exit_chamber(&mut self, id: &str, enterprise: &str, actor: &str) -> io::Result<()> {
        if !self.enterprise_consent(enterprise, actor) {
            return Err(invalid("unauthorized chamber exit"));
        }
        let chamber = self.organization_members.chambers.get_mut(id).ok_or_else(|| invalid("unknown chamber"))?;
        chamber.members.remove(enterprise).ok_or_else(|| invalid("not a chamber member"))?;
        self.release_departed_officers(id);
        Ok(())
    }

    /// A suggestion for a signer only. No production or market quote is overwritten.
    pub fn cartel_guidance(
        &self,
        id: &str,
        enterprise: &str,
        market: &CartelMarket,
    ) -> io::Result<Option<CartelGuidance>> {
        let chamber = self.chamber(id).ok_or_else(|| invalid("unknown chamber"))?;
        if !chamber.signed(enterprise) || !chamber.active() {
            return Ok(None);
        }
        chamber.guidance(market).map(Some)
    }

    /// Assess all actual signers once per game day. Two breaches cost one fine.
    /// An uncovered fine collects only free cash and ends that membership.
    pub fn settle_cartel_day(
        &mut self,
        id: &str,
        market: &CartelMarket,
        conduct: &BTreeMap<String, MemberConduct>,
    ) -> io::Result<&CartelSettlement> {
        let chamber = self.chamber(id).ok_or_else(|| invalid("unknown chamber"))?;
        let day = self.clock.current_day();
        let guidance = chamber.guidance(market)?;
        let terms = chamber.agreement.unwrap();
        if chamber.last_settlement.as_ref().is_some_and(|s| s.day >= day)
            || !chamber.members().filter(|firm| chamber.signed(firm)).eq(conduct.keys().map(String::as_str))
        {
            return Err(invalid("repeated or incomplete cartel settlement"));
        }
        let batch = format!("cartel:{id}:{day}");
        let mut results = BTreeMap::new();
        let mut charges = Vec::new();
        for (firm, &actual) in conduct {
            let org = self.chamber_firm(firm, &chamber.good)?;
            if (org.is_merchant() && actual.produced != 0)
                || actual.ask.is_some_and(|ask| !(1..=MAX_AMOUNT).contains(&ask) || market.member_stock[firm] == 0)
            {
                return Err(invalid("invalid output or unbacked quote"));
            }
            let over_quota = actual.produced > guidance.production_quota;
            let undercut = actual.ask.zip(guidance.price_floor).is_some_and(|(ask, floor)| ask < floor);
            let mut result = MemberResult { actual, over_quota, undercut, collected: 0, expelled: false };
            if result.breached() {
                let account = self.enterprise_account(firm)?;
                let balance = self.ledger.default_account(org.firm.as_deref().unwrap()).unwrap();
                let member = &chamber.members[firm];
                let free = if self.enterprise_consent(firm, &member.representative) {
                    (balance.available - member.protected_cash).max(0)
                } else {
                    // A prior representative cannot charge a successor's account.
                    0
                };
                result.collected = terms.penalty.min(free);
                result.expelled = result.collected < terms.penalty;
                if result.collected > 0 {
                    charges.push((format!("{batch}:{firm}"), account, result.collected));
                }
            }
            results.insert(firm.clone(), result);
        }
        if !charges.is_empty() {
            let to = self.fund_id(id)?;
            let legs: Vec<_> = charges
                .iter()
                .map(|(key, account, n)| PaymentLeg {
                    id: key,
                    from: account,
                    to: &to,
                    amount: *n,
                    kind: "service_fee",
                    reference: &batch,
                })
                .collect();
            self.ledger.batch_payment(&batch, &legs, self.clock.snapshot().total_minutes, &BTreeMap::new())?;
        }
        let chamber = self.organization_members.chambers.get_mut(id).unwrap();
        for (firm, result) in &results {
            if result.expelled {
                chamber.members.remove(firm);
            }
        }
        chamber.last_settlement = Some(CartelSettlement {
            day,
            competitive_price: market.competitive_price,
            coordinated_floor: guidance.price_floor,
            results,
        });
        self.release_departed_officers(id);
        Ok(self.chamber(id).unwrap().last_settlement.as_ref().unwrap())
    }

    /// Only an actual coordinated markup that blocked an otherwise affordable
    /// order counts. A refusal never pays the seller or consumes goods.
    pub fn record_cartel_refusal(&mut self, id: &str, order: &str, seller: &str, buyer: &str) -> io::Result<bool> {
        let chamber = self.chamber(id).ok_or_else(|| invalid("unknown chamber"))?;
        let settlement = chamber
            .last_settlement
            .as_ref()
            .filter(|s| s.day == self.clock.current_day())
            .ok_or_else(|| invalid("no current price observation"))?;
        let Some(floor) = settlement.coordinated_floor else {
            return Ok(false);
        };
        let ask =
            settlement.results.get(seller).and_then(|r| r.actual.ask).ok_or_else(|| invalid("no seller quote"))?;
        let budget = self.ledger.default_account(buyer).ok_or_else(|| invalid("unknown buyer"))?;
        if !super::local_id(order) || order.len() > 128 || budget.account_id == self.enterprise_account(seller)? {
            return Err(invalid("invalid complaint order or buyer"));
        }
        let price = settlement.competitive_price;
        let terms = chamber.agreement.unwrap();
        if chamber.under_order()
            || ask < floor
            || budget.available < price
            || budget.available >= floor
            || i128::from(floor - price) * 10_000 <= i128::from(price) * i128::from(terms.legal_markup_bp)
        {
            return Ok(false);
        }
        Ok(self.organization_members.chambers.get_mut(id).unwrap().complaints.insert(order.into()))
    }

    pub(super) fn validate_chambers(&self) -> io::Result<()> {
        for (id, chamber) in &self.organization_members.chambers {
            self.chamber_firm(&chamber.founder, &chamber.good)?;
            let to = self.fund_id(id)?;
            if chamber.members.len() > MAX_COLLECTIVE_PAYEES
                || chamber.agreement.is_some_and(|t| !t.valid())
                || chamber.complaints.len() > chamber.agreement.map_or(0, |t| t.complaint_limit as usize)
                || chamber.complaints.iter().any(|o| !super::local_id(o) || o.len() > 128)
            {
                return Err(invalid("invalid saved chamber agreement"));
            }
            for (firm, member) in &chamber.members {
                let org = self.chamber_firm(firm, &chamber.good)?;
                if !(0..MAX_AMOUNT).contains(&member.protected_cash)
                    || (member.signed && chamber.agreement.is_none())
                    || (org.is_merchant() && chamber.charter == Charter::Guild)
                    || member.representative != *firm && !self.identities.contains_key(&member.representative)
                {
                    return Err(invalid("invalid saved chamber member"));
                }
            }
            if let Some(s) = &chamber.last_settlement {
                let terms = chamber.agreement.ok_or_else(|| invalid("settlement without agreement"))?;
                let batch = format!("cartel:{id}:{}", s.day);
                if !(0..=self.clock.current_day()).contains(&s.day)
                    || !(2..=MAX_COLLECTIVE_PAYEES).contains(&s.results.len())
                    || !(1..=MAX_AMOUNT).contains(&s.competitive_price)
                    || s.coordinated_floor.is_some_and(|p| p != terms.price_floor)
                    || s.results.values().any(|r| r.collected > 0) != self.ledger.has_payment_batch(&batch)
                {
                    return Err(invalid("invalid saved cartel settlement"));
                }
                for (firm, r) in &s.results {
                    let org = self.chamber_firm(firm, &chamber.good)?;
                    let from = self.enterprise_account(firm)?;
                    if (org.is_merchant() && r.actual.produced > 0)
                        || r.actual.ask.is_some_and(|p| !(1..=MAX_AMOUNT).contains(&p))
                        || r.over_quota != (r.actual.produced > terms.production_quota)
                        || r.undercut != r.actual.ask.zip(s.coordinated_floor).is_some_and(|(ask, floor)| ask < floor)
                        || !(0..=terms.penalty).contains(&r.collected)
                        || (!r.breached() && r.collected != 0)
                        || r.expelled != (r.breached() && r.collected < terms.penalty)
                        || (r.expelled && chamber.members.contains_key(firm))
                        || self
                            .ledger
                            .posted_amount(&format!("{batch}:{firm}"), &from, &to, "service_fee", &batch)
                            .unwrap_or(0)
                            != r.collected
                    {
                        return Err(invalid("cartel observation differs from Ledger"));
                    }
                }
            }
        }
        Ok(())
    }
}
