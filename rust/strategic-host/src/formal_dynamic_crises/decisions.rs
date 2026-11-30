use super::*;
impl CrisisKind {
    pub fn decision_labels(self) -> &'static [&'static str] {
        match self {
            Self::Famine => &["开仓赈灾（购买现粮）", "紧急免税进口（30日）", "强力征粮"],
            Self::GeneralStrike => &["劳资调解涨薪20%", "有限妥协涨薪10%", "军警镇压"],
            Self::BankingPanic => &["国库紧急注资救助", "任由银行倒闭出清"],
            Self::IndustrialMonopoly => &["反托拉斯限价", "特许保护换税收"],
            Self::TechFirstBreakthrough => &[],
            Self::RevolutionaryUpheaval => &["立宪／议会改革提案", "军事戒严镇压"],
        }
    }
    pub(super) fn accepts(self, d: &Decision) -> bool {
        matches!(
            (self, d),
            (
                Self::Famine,
                Decision::Relief { .. } | Decision::DutyHoliday | Decision::Requisition { .. }
            ) | (
                Self::GeneralStrike,
                Decision::MediateWages | Decision::LimitedConcession | Decision::Suppress
            ) | (
                Self::BankingPanic,
                Decision::Rescue { .. } | Decision::WindDown
            ) | (
                Self::IndustrialMonopoly,
                Decision::PriceCap | Decision::Charter { .. }
            ) | (
                Self::RevolutionaryUpheaval,
                Decision::ParliamentaryReform | Decision::MartialLaw
            )
        )
    }
}
impl InitialWorld {
    /// Adjudicated government command, matching fiscal/diplomatic command APIs.
    /// UI callers use the player wrapper. Occurrence IDs reject stale decisions.
    pub fn choose_dynamic_crisis(
        &mut self,
        id: u64,
        government: &str,
        decision: Decision,
    ) -> io::Result<()> {
        self.refresh_crisis_response_governments();
        self.refresh_crisis_reform_choices();
        let index = usize::try_from(id)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .ok_or_else(|| invalid("unknown crisis"))?;
        let row = self
            .dynamic_crises
            .log
            .get(index)
            .ok_or_else(|| invalid("unknown crisis"))?
            .clone();
        if !row.active()
            || row.choice.is_some()
            || row.response_government.as_deref() != Some(government)
            || !row.signal.kind.accepts(&decision)
            || self.political_successor(government).is_some()
        {
            return Err(invalid(
                "crisis decision is stale or government/option is ineligible",
            ));
        }
        if let Scope::District(d) = row.signal.scope {
            if self
                .administration()
                .get(d)
                .and_then(|s| s.controlling_government_org_id.as_deref())
                != Some(government)
            {
                return Err(invalid("government no longer controls crisis district"));
            }
        }
        let minute = self.clock.snapshot().total_minutes;
        let reference = row.reference();
        let paid = match &decision {
            Decision::Relief {
                good,
                quantity_milli,
            }
            | Decision::Requisition {
                good,
                quantity_milli,
            } => {
                let center = row
                    .signal
                    .center
                    .as_deref()
                    .ok_or_else(|| invalid("crisis lacks food market"))?;
                let node = self
                    .macro_economy
                    .local
                    .get(center)
                    .ok_or_else(|| invalid("unknown relief market"))?;
                let unit = node.unit.clone();
                let market = self.macro_economy.markets()[&unit].id.clone();
                let requisition = matches!(decision, Decision::Requisition { .. });
                // A physical requisition needs neither a funded treasury nor a
                // new Ledger account. Paid relief uses the official fiscal owner.
                let from = if requisition {
                    String::new()
                } else {
                    self.ledger.ensure_market_seller(&market)?;
                    self.ledger.treasury_account(government)?
                };
                let to = format!("account:market_receipts:{market}");
                let ledger = &mut self.ledger;
                self.macro_economy.procure_crisis_relief(
                    &unit,
                    center,
                    good,
                    *quantity_milli,
                    requisition,
                    |amount| {
                        ledger.transfer(
                            &reference,
                            &from,
                            &to,
                            amount,
                            minute,
                            "crisis_relief",
                            &reference,
                        )
                    },
                )?
            }
            Decision::Rescue { centimes } => {
                let Scope::Bank(bank) = &row.signal.scope else {
                    return Err(invalid("missing bank"));
                };
                self.rescue_commercial_bank(&reference, bank, government, *centimes)?;
                *centimes
            }
            Decision::WindDown => {
                let Scope::Bank(bank) = &row.signal.scope else {
                    return Err(invalid("missing bank"));
                };
                self.wind_down_commercial_bank(bank)?;
                0
            }
            Decision::Charter { centimes } => {
                let owner = row
                    .signal
                    .leader
                    .as_deref()
                    .ok_or_else(|| invalid("no monopoly operator"))?;
                let from = self
                    .organization(owner)
                    .and_then(|o| o.account.clone())
                    .ok_or_else(|| invalid("operator has no account"))?;
                let to = self.ledger.treasury_account(government)?;
                self.ledger.transfer(
                    &reference,
                    &from,
                    &to,
                    *centimes,
                    minute,
                    "crisis_charter",
                    &reference,
                )?;
                *centimes
            }
            Decision::Suppress | Decision::MartialLaw => {
                if !self.armies().iter().any(|(id, army)| {
                    let district = match row.signal.scope {
                        Scope::District(district) => Some(district),
                        Scope::Government(_) => self.deployed_district(army),
                        _ => None,
                    };
                    district.is_some_and(|district| self.can_garrison(government, district, id))
                }) {
                    return Err(invalid("repression requires a supplied, available garrison deployed in the affected jurisdiction"));
                }
                let unit = self
                    .political_organization(government)
                    .and_then(|o| o.opening_polity_id.as_deref())
                    .and_then(|p| p.strip_prefix("state:"))
                    .ok_or_else(|| invalid("missing jurisdiction"))?;
                let market = self
                    .macro_economy
                    .markets()
                    .get(unit)
                    .ok_or_else(|| invalid("missing enforcement supplier"))?
                    .id
                    .clone();
                self.ledger.ensure_market_seller(&market)?;
                let from = self.ledger.treasury_account(government)?;
                self.ledger.transfer(
                    &reference,
                    &from,
                    &format!("account:market_receipts:{market}"),
                    500,
                    minute,
                    "crisis_enforcement",
                    &reference,
                )?;
                500
            }
            Decision::ParliamentaryReform => {
                self.propose_crisis_reform(government, &reference)?;
                0
            }
            Decision::DutyHoliday
            | Decision::MediateWages
            | Decision::LimitedConcession
            | Decision::PriceCap => 0,
        };
        self.dynamic_crises.log[index].choice = Some(Choice {
            day: self.clock.current_day(),
            government: Some(government.into()),
            reform_motion: (decision == Decision::ParliamentaryReform).then_some(reference),
            reform_enacted_day: None,
            decision,
            paid_centimes: paid,
        });
        self.refresh_crisis_reform_choices();
        self.apply_crisis_price_caps();
        self.administrative_markets = None;
        self.refresh_administrative_markets();
        Ok(())
    }
    pub fn choose_player_dynamic_crisis(&mut self, id: u64, decision: Decision) -> io::Result<()> {
        self.refresh_crisis_response_governments();
        let owner = self
            .dynamic_crises
            .log
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| r.response_government.clone())
            .ok_or_else(|| invalid("unknown crisis"))?;
        if !self.player_directs(&owner) {
            return Err(invalid("player does not direct crisis government"));
        }
        self.choose_dynamic_crisis(id, &owner, decision)
    }
    pub(crate) fn crisis_import_holiday(&self, government: &str) -> bool {
        self.dynamic_crises.log.iter().any(|r| {
            r.choice.as_ref().is_some_and(|c| {
                c.government.as_deref().unwrap_or(&r.signal.government) == government
                    && c.decision == Decision::DutyHoliday
                    && self.clock.current_day() >= c.day
                    && self.clock.current_day() < c.day + 30
            })
        })
    }
    pub(crate) fn crisis_bank_restricted(&self, bank: &str) -> bool {
        self.active_dynamic_crises()
            .any(|r| r.signal.scope == Scope::Bank(bank.into()))
    }
    pub(super) fn apply_crisis_price_caps(&mut self) {
        for row in &self.dynamic_crises.log {
            if row.policy(self.clock.current_day()) != Some(&Decision::PriceCap) {
                continue;
            }
            if let Scope::Commodity { unit, good } = &row.signal.scope {
                if let Some(base) = self.macro_economy.crisis_base_price(good) {
                    self.macro_economy
                        .cap_crisis_price(unit, good, (base * 11 / 10).max(1));
                }
            }
        }
    }
    pub(crate) fn crisis_famine_at(&self, center: &str) -> bool {
        self.active_dynamic_crises().any(|r| {
            r.signal.kind == CrisisKind::Famine && r.signal.center.as_deref() == Some(center)
        })
    }
    pub(crate) fn crisis_ideology_shift(&self, district: AdminId) -> u16 {
        let owner = self
            .administration()
            .get(district)
            .and_then(|s| s.controlling_government_org_id.as_deref());
        if self.dynamic_crises.log.iter().any(|r| {
            (r.signal.scope == Scope::District(district)
                || matches!(&r.signal.scope,Scope::Government(g) if Some(g.as_str())==owner))
                && matches!(
                    r.policy(self.clock.current_day()),
                    Some(Decision::Suppress | Decision::MartialLaw | Decision::Requisition { .. })
                )
        }) {
            800
        } else {
            0
        }
    }
}
