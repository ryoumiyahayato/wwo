use super::super::{
    army::ArmySupply,
    finance::{BondOrder, BondPurpose, TaxRates},
    regime::{Amendment, CentralDecision, DistrictAction, DistrictOrder, GovernmentProposal, LocalGovernance},
};
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, transport::TransportMode};

#[derive(Default)]
struct FiscalPeriod {
    receipts: i64,
    taxes: i64,
    spending: i64,
    relief: i64,
}

impl InitialWorld {
    pub(super) fn discretionary_cash(&self, owner: &str) -> i64 {
        let cash = self.ledger.default_account(owner).map_or(0, |a| a.available);
        let spending = self.war_exhaustion(owner).map_or(0, |s| s.daily_spending);
        let due = self.upcoming_debt(owner, 7);
        (cash - due.min(cash)).saturating_sub(spending.saturating_mul(7)).max(0)
    }

    fn fiscal_periods(&self, owner: &str, now: i64) -> [FiscalPeriod; 2] {
        let mut periods: [FiscalPeriod; 2] = Default::default();
        let span = REVIEW_DAYS * MINUTES_PER_DAY;
        for row in self.ledger.personal_receipts(owner)
            .take_while(|r| r.minute >= now - 2 * span)
        {
            // Closed [start, end) periods include relief paid at the preceding
            // review. The old exclusive lower bound missed that entire payment.
            // Opening cash and newly assessed taxes are not historical surpluses.
            if row.minute >= now || row.kind == "opening_cash" { continue; }
            let index = if row.minute >= now - span { 0 } else { 1 };
            let period = &mut periods[index];
            if row.incoming {
                period.receipts = period.receipts.saturating_add(row.amount);
                if matches!(row.kind, "import_duty" | "market_levy") {
                    period.taxes = period.taxes.saturating_add(row.amount);
                }
            } else {
                period.spending = period.spending.saturating_add(row.amount);
                if row.kind == "crisis_relief"
                    || row.kind == "purchase" && row.id.starts_with("district_policy:")
                {
                    period.relief = period.relief.saturating_add(row.amount);
                }
            }
        }
        periods
    }

    pub(super) fn review_government(&mut self, owner: &str, area: &Assessment, districts: &[AdminId]) -> io::Result<()> {
        let day = self.clock.current_day();
        let now = self.clock.snapshot().total_minutes;
        let market = &self.macro_economy.markets()[&area.unit];
        let mut strategic = 0.;
        let mut food = 0.0_f64;
        for good in [
            "wheat",
            "rice",
            "maize",
            "potatoes",
            "coal",
            "iron_ore",
            "steel",
            "machinery",
            "ammunition",
            "small_arms",
        ] {
            if let Some(row) = market.commodities.get(good).filter(|r| r.demanded > 0.) {
                let gap =
                    (row.unmet.max(row.demanded - row.produced - row.inventory / 7.) / row.demanded).clamp(0., 1.);
                if self.macro_economy.is_staple(good) {
                    food = food.max(gap);
                }
                strategic += gap;
            }
        }
        let district = districts.iter().filter_map(|&id| {
            self.administration().get(id).map(|row| (row.unrest_bp, id))
        }).max();
        let (unrest, district) = district.map_or((0, None), |(u, id)| (u, Some(id)));
        let cash = self.ledger.default_account(owner).map_or(0, |a| a.available);
        let mut income = 0_i64;
        let mut expense = 0_i64;
        let mut interest = 0_i64;
        for row in self
            .ledger
            .personal_receipts(owner)
            .take_while(|r| r.minute > now - REVIEW_DAYS * MINUTES_PER_DAY)
        {
            if row.incoming && matches!(row.kind, "import_duty" | "market_levy") {
                income = income.saturating_add(row.amount);
            }
            if !row.incoming {
                expense = expense.saturating_add(row.amount);
                if row.kind == "bond_interest" {
                    interest = interest.saturating_add(row.amount);
                }
            }
        }
        let due = self.upcoming_debt(owner, REVIEW_DAYS);
        let strain = due > cash || interest > income / 4 || expense > income && cash < expense;
        let periods = self.fiscal_periods(owner, now);
        let falling_reserves = periods.iter().all(|p| p.spending > p.receipts);
        let repeated_relief = periods.iter().all(|p| p.relief > 0)
            && periods[0].spending > periods[0].receipts;
        let deficit = expense > income || periods[0].spending > periods[0].taxes;
        let fiscal_pressure = strain || cash == 0 || deficit || falling_reserves || repeated_relief;
        // Development policy: retain debt due plus one observed review period's
        // spending before discretionary relief. No reserve is created in cash.
        let reserve = due.saturating_add(periods.iter().map(|p| p.spending).max().unwrap_or(0));
        let recovered = day >= 2 * REVIEW_DAYS
            && !deficit && periods.iter().all(|p| p.spending <= p.taxes)
            && cash >= reserve.saturating_mul(2);
        let war = self.active_opponent(owner).is_some();
        let tired = self.war_exhaustion(owner).is_some_and(|w| w.war_exhaustion >= 6000);
        let rates = self.tax_rates(owner).unwrap();
        // The domestic levy is per four-week assessment. Keep the opening 10 bp as its neutral rate.
        let household_stress = district.and_then(|id| self.administration().get(id)).is_some_and(|row| {
            row.price_index_bp.is_some_and(|index| index >= 12_500)
                || row.market_id.as_ref().and_then(|id| self.macro_economy.local.get(id))
                    .is_some_and(|local| local.nutrition < 0.70 || local.satisfaction < 0.65)
        });
        let consumer_stress = household_stress || food > 0.25 || unrest >= 3500;
        // Consumer stress must not permanently veto fiscal recovery at 5 bp.
        // Ease only after two settled periods and a rebuilt spending buffer.
        let target: u16 = if fiscal_pressure || war {
            45
        } else if !recovered {
            rates.domestic_bp.max(10)
        } else if consumer_stress {
            5
        } else {
            10
        };
        let import: u16 = if strategic >= 0.25 {
            100
        } else if strain {
            650
        } else {
            500
        };
        fn step(rate: u16, target: u16, limit: u16) -> u16 {
            if rate < target {
                rate.saturating_add(limit).min(target)
            } else {
                rate.saturating_sub(limit).max(target)
            }
        }
        let next = TaxRates {
            domestic_bp: step(rates.domestic_bp, target,
                if target > rates.domestic_bp { 5 } else { 2 }).max(3),
            import_bp: step(rates.import_bp, import, 100),
        };
        if next != rates {
            self.set_tax_rates(owner, next)?;
        }
        if war
            && expense > cash
            && income > 0
            && due == 0
            && interest <= income / 4
            && !tired
            && self
                .fiscal_standing(owner)
                .is_some_and(|s| !s.under_pressure && s.credit_bp >= 9500)
            && !self
                .government_bonds(owner)
                .any(|b| self.bond_payments(&b.id).is_some_and(|p| p.principal < b.principal))
        {
            let subscriptions = self
                .ai_calendar
                .investors
                .get(&area.unit)
                .into_iter()
                .flatten()
                .filter_map(|org| {
                    if self.player_directs(org) || self.private_credit().sites.contains_key(org) {
                        return None;
                    }
                    let firm = self.organization(org)?.firm.as_deref()?;
                    let balance = self.ledger.bond_investor(firm)?;
                    Some((balance.available / 10, firm.to_owned()))
                })
                .max();
            if let Some((funds, investor)) = subscriptions {
                let principal = (expense - cash).min(income / 2).min(funds);
                if principal >= 100 {
                    self.issue_government_bond(BondOrder {
                        id: format!("ai_war_{}_{}", owner.trim_start_matches("organization:"), day),
                        government: owner.into(),
                        investor,
                        purpose: BondPurpose::War,
                        principal,
                        coupon_bp: 100,
                        period_days: REVIEW_DAYS as u32,
                        periods: 4,
                    })?;
                }
            }
        }
        if let Some(id) = district.filter(|_| unrest >= 3000) {
            let shares = self.district_ideology_bps(id).ok();
            let dominant = shares.and_then(|v| (0..5).max_by_key(|&i| (v[i], std::cmp::Reverse(i))));
            let flexible = strain || tired || matches!(dominant, Some(1 | 3));
            let key = format!(
                "ai_policy_{}_{}_{}",
                owner.trim_start_matches("organization:"),
                id.index(),
                day
            );
            if !flexible || food > 0.25 {
                let relief_cash = self.discretionary_cash(owner)
                    .min(cash.saturating_sub(reserve).max(0)) / 4;
                let relief = self.ai_relief(id, relief_cash);
                if let Some((good, quantity_milli)) = relief {
                    self.apply_district_order(DistrictOrder {
                        id: key.clone(),
                        government: owner.into(),
                        district: id,
                        action: DistrictAction::GrainRelief { good, quantity_milli },
                    })?;
                } else if !flexible && matches!(dominant, Some(0 | 4)) {
                    let army = self
                        .armies()
                        .iter()
                        .find(|(k, a)| {
                            a.organization == owner
                                && self.can_police(owner, id, k)
                                && cash >= 14 * a.strength.min(500) as i64
                        })
                        .map(|(k, _)| k.clone());
                    if let Some(army) = army {
                        self.apply_district_order(DistrictOrder {
                            id: key,
                            government: owner.into(),
                            district: id,
                            action: DistrictAction::PublicOrder { army },
                        })?;
                    }
                }
            }
            if flexible {
                self.ai_reform(owner, dominant == Some(3))?;
            }
        }
        if war {
            self.protect_transport(owner, districts);
        }
        Ok(())
    }

    fn ai_relief(&self, district: AdminId, cash: i64) -> Option<(String, i64)> {
        let book = self.administrative_market_book()?;
        let center = &book.districts.get(&district)?.0;
        let market = self.macro_economy.local.get(center)?;
        if market.nutrition >= 0.8 { return None; }
        market.goods
            .iter()
            .filter_map(|(good, row)| {
                let supply = self.macro_economy.relief_limit(center, good);
                let affordable = (i128::from(cash) * 1000 / i128::from(row.price_centimes.max(1))) as i64;
                let quantity = supply.min(affordable);
                (quantity > 0).then_some((quantity, good.clone()))
            })
            .max()
            .map(|(quantity, good)| (good, quantity))
    }

    fn ai_reform(&mut self, owner: &str, labor: bool) -> io::Result<()> {
        let Some(gov) = self.regime_government(owner) else {
            return Ok(());
        };
        let Some(actor) = gov
            .cabinet()
            .leader
            .clone()
            .filter(|p| self.serves_government(owner, p))
        else {
            return Ok(());
        };
        let desired = if labor {
            LocalGovernance::WorkersPeasantsSoldiers
        } else {
            LocalGovernance::ElectedCouncils
        };
        if gov.motion.is_some() { return Ok(()); }
        let clauses = gov.clauses();
        let amendment = if clauses.local != desired {
            Amendment::Local(desired)
        } else if !labor && clauses.central == CentralDecision::Monarch {
            Amendment::Central(CentralDecision::ParliamentaryMajority)
        } else {
            return Ok(());
        };
        self.propose_government_change(owner, &actor, GovernmentProposal::Amend(amendment))?;
        let motion = self.regime_government(owner).unwrap().motion.as_ref().unwrap();
        // An autocrat may ratify directly; never manufacture electors' votes.
        if motion.approvals.len() > motion.electorate.len() / 2 {
            self.enact_government_change(owner, &actor)?;
        }
        Ok(())
    }

    fn protect_transport(&mut self, owner: &str, districts: &[AdminId]) {
        // Choose one idle army and one controlled, operating terminal. Keep any current march.
        let army = self
            .armies()
            .iter()
            .filter(|(id, a)| {
                a.destination.is_none() && self.can_order_army_march(owner, id)
            })
            .max_by_key(|(_, a)| (a.supply == ArmySupply::CutOff, a.strength));
        let Some((id, a)) = army else { return };
        let net = self.transport.network();
        let target = districts.iter()
            .flat_map(|d| self.ai_calendar.terminals.get(d).into_iter().flatten())
            .filter_map(|place| {
                let mut rail = 0;
                let mut port = false;
                for (_, mode, open) in self.transport.connections(place).filter(|c| c.2) {
                    if open && mode == TransportMode::Rail {
                        rail += 1;
                    }
                    port |= mode == TransportMode::PortTransfer;
                }
                if !port && rail == 0 {
                    return None;
                }
                let point = net.node_coordinates(net.routing_node(place)?)?;
                let cell = MilitaryCell::at(point, a.cell.size_km)?;
                cell.interior_point()?;
                Some(((port, rail), cell))
            })
            .max_by_key(|(rank, _)| *rank);
        if let Some((_, cell)) = target.filter(|(_, c)| *c != a.cell) {
            // This domain command rejects before mutating an army. A rejected
            // autonomous intention must not abort the remaining daily settlements.
            let _ = self.order_army_march(owner, &id.clone(), cell);
        }
    }
}
