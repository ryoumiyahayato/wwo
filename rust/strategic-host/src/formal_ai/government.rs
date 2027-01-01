use super::super::{
    army::ArmySupply,
    dynamic_crises::{Decision, Scope},
    finance::{private_credit::BankStatus, BondOrder, BondPurpose, TaxRates},
    regime::{Amendment, CentralDecision, DistrictAction, DistrictOrder, LocalGovernance},
};
use super::*;
use super::enterprise_lifecycle::SupplyMandate;
use crate::formal_enterprise::IndustrialPlant;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::MAX_AMOUNT, formal_macro::PRICE_SCALE, transport::TransportMode};

#[path = "government_procurement.rs"]
mod government_procurement;
#[path = "government_rations.rs"]
mod government_rations;
pub(in crate::formal_bootstrap) use government_rations::RationSources;

// Invert the spot invoice before rounding. The market rounds the total up,
// so a rounded per-unit price can otherwise overrun a small appropriation.
pub(super) fn affordable_lot(cash: i64, price_ticks: i64, stock_milli: i64) -> i64 {
    let limit = i128::from(cash.max(0)) * 1000 * i128::from(PRICE_SCALE) / i128::from(price_ticks.max(1));
    limit.min(i128::from(stock_milli.clamp(0, 1_000_000_000))) as i64
}

impl InitialWorld {
    // A government can commission an essential line for a local shortage.
    // A market subscription establishes eligibility for designation, not public ownership.
    pub(in crate::formal_bootstrap) fn supply_mandate(
        &self, plant: &IndustrialPlant, operator: &str, center: &str,
    ) -> Option<SupplyMandate> {
        if self.removed_factory(operator) { return None; }
        let entity = self.org_registry.reporting_row(operator);
        let public = entity.is_some_and(|r| self.public_proprietor(r));
        if !public && (!plant.is_market_opening() || self.enterprise_equity(operator).is_some()) {
            return None;
        }
        let node = self.macro_economy.local.get(center)?;
        let (good, quantity, shortage) = plant.outputs.iter().find_map(|(good, &qty)| {
            if !self.macro_economy.is_staple(good)
                && !matches!(good.as_str(), "coal" | "crude_oil" | "electricity" | "iron_ore" | "copper_ore") {
                return None;
            }
            let gap = self.macro_economy.domestic_supply_shortfall(center, good);
            (gap > 0.).then_some((good, qty, gap))
        })?;
        if operator != plant.organization() || self.player_directs(operator) || node.unit != plant.polity {
            return None;
        }
        if !public {
            let market = &self.macro_economy.markets()[&plant.polity].id;
            self.ledger.posted_amount(&format!("market_subscription:{}", plant.firm()),
                &format!("account:market_receipts:{market}"), &plant.account(), "equity_issue", center)
                .or_else(|| self.ledger.carried_opening(&plant.account(), center, None))?;
        }
        let government = self.supply_authority(plant)?;
        // A territorial authority may not dictate a price solely because the
        // operator is publicly owned, including by another government.
        if public && !entity.is_some_and(|r| r.parent().is_some_and(|p| p.as_str() == government)
                && r.can_direct(crate::org_core::SuperiorRight::Intervention)
                && r.can_direct(crate::org_core::SuperiorRight::Finance))
            || self.political_organization(government).is_none()
            || self.player_directs(government) {
            return None;
        }
        // Simulation policy: cap the shortage lot at 90% of the catalogue price.
        // Never raise a cheaper quote or discount yesterday's discount again.
        let ceiling = (self.macro_economy.crisis_base_price(good)? as f64 * 0.9).max(1.);
        let mut quote = node.goods[good];
        quote.set_price(quote.unit_price().min(ceiling));
        Some(SupplyMandate {
            government: government.into(),
            budget: self.discretionary_cash(government),
            good: good.clone(),
            price: quote.unit_price(),
            batches: (shortage * 1000. / quantity as f64).ceil() as i64,
        })
    }

    fn supply_authority(&self, plant: &IndustrialPlant) -> Option<&str> {
        match self.administration().get(plant.district_id) {
            Some(district) if !district.contested => district.controlling_government_org_id.as_deref(),
            Some(_) => return None,
            // Unlocated processing plants may have only the economic unit's jurisdiction.
            None => {
                let area = self.ai_calendar.jurisdictions.get(&plant.polity)?;
                let [owner] = area.opening.as_slice() else { return None };
                if !area.districts.is_empty() { return None; }
                self.government_at(None, Some(owner))
            }
        }
    }

    pub(in crate::formal_bootstrap) fn discretionary_cash(&self, owner: &str) -> i64 {
        let cash = self.ledger.default_account(owner).map_or(0, |a| a.available);
        let spending = self.war_exhaustion(owner).map_or(0, |s| s.daily_spending);
        let due = self.upcoming_debt(owner, REVIEW_DAYS);
        let subsistence = self.official_support_reserve(owner, REVIEW_DAYS);
        (cash - due.min(cash)).saturating_sub(spending.saturating_mul(REVIEW_DAYS))
            .saturating_sub(subsistence).max(0)
    }

    fn field_fiscal_reserve(&self, owner: &str) -> i64 {
        self.upcoming_debt(owner, 1)
            .saturating_add(self.official_support_reserve(owner, 1))
            .min(MAX_AMOUNT)
    }

    // The clearing price and stock limit come from the current market quote.
    // A wartime funding gap may be covered by one actually subscribed bond;
    // it does not authorize a negative treasury or the sale of issuer specie.
    pub(in crate::formal_bootstrap) fn field_purchase_cash(
        &mut self, owner: &str, market_unit: &str, invoice: i64, purpose: &str,
    ) -> io::Result<i64> {
        let now = self.clock.snapshot().total_minutes;
        let available = |world: &Self| world.ledger.default_account(owner).map_or(0, |a| a.available);
        if self.active_opponent(owner).is_none() {
            self.finance_shortfall(owner, invoice, now, purpose, false)?;
            return Ok(available(self));
        }
        let protected = self.field_fiscal_reserve(owner);
        let free = available(self).saturating_sub(protected).max(0);
        let gap = invoice.saturating_sub(free);
        if gap < 100 || available(self) < protected || self.player_directs(owner)
            || self.war_exhaustion(owner).is_some_and(|w| w.war_exhaustion >= 6000)
            || !self.fiscal_standing(owner).is_some_and(|s| !s.under_pressure && s.credit_bp >= 9500)
            || self.government_bonds(owner).any(|b| self.bond_payments(&b.id)
                .is_none_or(|paid| paid.principal < b.principal))
        {
            return Ok(free);
        }

        let since = now - REVIEW_DAYS * MINUTES_PER_DAY;
        let prior = self.ledger.carried_fiscal(owner, since);
        let mut income = prior.income;
        let mut interest = prior.interest;
        for row in self.ledger.personal_receipts(owner).take_while(|r| r.minute > since) {
            if row.incoming && matches!(row.kind, "import_duty" | "market_levy") {
                income = income.saturating_add(row.amount);
            } else if !row.incoming && row.kind == "bond_interest" {
                interest = interest.saturating_add(row.amount);
            }
        }
        if income <= 0 || interest > income / 4 { return Ok(free); }
        let home = self.political_organization(owner)
            .and_then(|g| g.opening_polity_id.as_deref())
            .and_then(|p| self.sources.polity_population_bindings().get(p.strip_prefix("state:").unwrap_or(p)))
            .map_or(market_unit, String::as_str);
        let opening = self.ai_calendar.jurisdictions.get(home)
            .and_then(|a| a.opening.first().filter(|_| a.opening.len() == 1)).map(String::as_str);
        let Some(treasury) = self.ledger.default_account(owner) else { return Ok(free); };
        let investor = self.ai_calendar.investors.get(home).into_iter().flatten()
            .filter_map(|id| {
                if self.player_directs(id) || self.private_credit().sites.contains_key(id) {
                    return None;
                }
                let org = self.organization(id)?;
                if self.government_at(Some(&org.place), opening) != Some(owner) { return None; }
                let firm = org.firm.as_deref()?;
                let balance = self.ledger.bond_investor(firm)?;
                if balance.denomination != treasury.denomination { return None; }
                let funds = balance.available / 10;
                Some((funds, firm))
            }).max();
        let Some((funds, investor)) = investor else { return Ok(free); };
        let principal = gap.min(income / 2).min(funds).min(MAX_AMOUNT - treasury.cash);
        if principal < 100 { return Ok(free); }
        let result = self.issue_government_bond(BondOrder {
            id: format!("ai_war_{}_{}", owner.trim_start_matches("organization:"), self.clock.current_day()),
            government: owner.into(),
            investor: investor.into(),
            purpose: BondPurpose::War,
            principal,
            coupon_bp: self.sovereign_coupon(owner,principal,REVIEW_DAYS as u32,100),
            period_days: REVIEW_DAYS as u32,
            periods: 4,
        });
        if let Err(error) = result {
            if crate::org_core::parliament::is_veto(&error) { return Ok(free); }
            return Err(error);
        }
        Ok(available(self).saturating_sub(protected).max(0))
    }

    #[cfg(test)]
    pub(super) fn review_government(&mut self, owner: &str, area: &Assessment, districts: &[AdminId]) -> io::Result<()> {
        let budget=self.review_government_budget(owner,area,districts,0)?;
        self.procure_government_stores_with_shifts(owner,&area.unit,districts,budget,vec![])
    }

    pub(super) fn review_government_budget(&mut self, owner: &str, area: &Assessment, districts: &[AdminId], petition:i8) -> io::Result<i64> {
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
        let prior = self.ledger.carried_fiscal(owner, now - REVIEW_DAYS * MINUTES_PER_DAY);
        let (mut income, mut expense, mut interest) = (prior.income, prior.expense, prior.interest);
        for row in self
            .ledger
            .personal_receipts(owner)
            .take_while(|r| r.minute > now - REVIEW_DAYS * MINUTES_PER_DAY)
        {
            if row.incoming && matches!(row.kind, "import_duty" | "market_levy") {
                income += row.amount;
            }
            if !row.incoming {
                expense += row.amount;
                if row.kind == "bond_interest" {
                    interest += row.amount;
                }
            }
        }
        let due = self.upcoming_debt(owner, REVIEW_DAYS);
        let under_pressure = self.fiscal_standing(owner).is_some_and(|s| s.under_pressure);
        let strain = under_pressure || due > cash || interest > income / 4 || expense > income && cash < expense;
        let war = self.active_opponent(owner).is_some();
        let tired = self.war_exhaustion(owner).is_some_and(|w| w.war_exhaustion >= 6000);
        let rates = self.statutory_rates(owner).unwrap();
        // The domestic levy is per four-week assessment. Keep the opening 10 bp as its neutral rate.
        let household_stress = district.and_then(|id| self.administration().get(id)).is_some_and(|row| {
            row.price_index_bp.is_some_and(|index| index >= 12_500)
                || row.market_id.as_ref().and_then(|id| self.macro_economy.local.get(id))
                    .is_some_and(|local| local.nutrition < 0.70 || local.satisfaction < 0.65)
        });
        let consumer_stress = household_stress || food > 0.25 || unrest >= 3500;
        // Leave at least the last cycle's outgoings or known commitments, whichever is larger.
        let surplus = !war && !strain && cash.saturating_sub(expense) >= 2 && self.discretionary_cash(owner) >= 2
            && !self.government_bonds(owner).any(|b| {
                self.bond_payments(&b.id).is_some_and(|p| p.principal < b.principal)
            });
        #[cfg(test)]
        self.observe_fiscal_review(owner,if war {"war"} else if under_pressure {"pressure"}
            else if due>cash {"debt"} else if interest>income/4 {"interest"} else if strain {"outgoings"}
            else if cash.saturating_sub(expense)<2 {"cash"} else if self.discretionary_cash(owner)<2 {"protected"}
            else if !surplus {"bonds"} else {"surplus"});
        let target: u16 = if surplus {
            3
        } else if consumer_stress {
            5
        } else if (strain || cash == 0) && unrest >= 2500 {
            25
        } else if strain || cash == 0 || war {
            45
        } else {
            10
        };
        let import: u16 = if surplus || strategic >= 0.25 {
            100
        } else if strain {
            650
        } else {
            500
        };
        // Move only the proposed import target, by one existing review step.
        // Direct orders, emergency exemptions and senior needs prevail.
        let import=if war || strain || consumer_stress || strategic>=0.25 || cash<=0
            || self.crisis_import_holiday(owner) || self.player_directs(owner) {import}
            else {match petition {
                1=>import.saturating_add(100).min(10_000),
                -1=>import.saturating_sub(100).max(100),
                _=>import,
            }};
        fn step(rate: u16, target: u16, limit: u16) -> u16 {
            if rate < target {
                rate.saturating_add(limit).min(target)
            } else {
                rate.saturating_sub(limit).max(target)
            }
        }
        let next = TaxRates {
            domestic_bp: step(rates.domestic_bp, target, 10).max(3),
            import_bp: step(rates.import_bp, import, 100),
        };
        if next != rates {
            self.refer_budget_rates(owner, next)?;
        }
        // War borrowing follows an actual outstanding field quote rather than
        // capitalizing yesterday's already settled expenditures.
        // A hungry catchment need not yet have unrest, and the district with
        // the highest unrest need not be the one whose residents lack food.
        // Keep one policy review, prioritizing an existing famine or the worst
        // observed nutrition among districts this government actually controls.
        let food_emergency = self.administrative_market_book().and_then(|book| {
            districts.iter().filter_map(|&id| {
                let center = &book.districts.get(&id)?.0;
                let local = self.macro_economy.local.get(center)?;
                let famine = self.crisis_famine_at(center);
                let nutrition = (local.nutrition.clamp(0., 1.) * 10_000.).round() as u16;
                (local.residents_served > 0. && (local.nutrition < 0.8 || famine))
                    .then_some((famine, 10_000 - nutrition, id))
            }).max().map(|(_, _, id)| id)
        });
        if let Some(id) = food_emergency.or_else(|| district.filter(|_| unrest >= 3000)) {
            let unsettled = self.administration().get(id).is_some_and(|row| row.unrest_bp >= 3000);
            let shares = self.district_ideology_bps(id).ok();
            let dominant = shares.and_then(|v| (0..5).max_by_key(|&i| (v[i], std::cmp::Reverse(i))));
            let flexible = strain || tired || matches!(dominant, Some(1 | 3));
            let key = format!(
                "ai_policy_{}_{}_{}",
                owner.trim_start_matches("organization:"),
                id.index(),
                day
            );
            if food_emergency == Some(id) || !flexible || food > 0.25 {
                let relief = self.ai_relief(owner, id);
                if let Some((good, quantity_milli)) = relief {
                    self.apply_district_order(DistrictOrder {
                        id: key.clone(),
                        government: owner.into(),
                        district: id,
                        action: DistrictAction::GrainRelief { good, quantity_milli },
                    })?;
                } else if unsettled && !flexible && matches!(dominant, Some(0 | 4)) {
                    let available = self.ledger.default_account(owner).map_or(0, |a| a.available);
                    let army = self
                        .armies()
                        .iter()
                        .find(|(k, a)| {
                            a.government == owner
                                && available >= 14 * a.strength.min(500) as i64
                                && self.can_police(owner, id, k)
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
            if flexible && unsettled {
                self.ai_reform(owner, dominant == Some(3))?;
            }
        }
        if war {
            self.protect_transport(owner, districts);
        } else if surplus {
            return self.circulate_surplus(owner, &area.unit, districts, expense);
        }
        Ok(0)
    }

    // One budget per government, even if it taxes several markets on different days.
    // Do not spend bond proceeds as a surplus. Retain half the uncommitted balance
    // for mid-cycle shocks and other projects (simulation policy).
    fn circulate_surplus(&mut self, owner: &str, _unit: &str, _districts: &[AdminId], prior_expense: i64) -> io::Result<i64> {
        let cash = self.ledger.default_account(owner).map_or(0, |a| a.available);
        let free = self.discretionary_cash(owner);
        if free < 2 || cash <= prior_expense { return Ok(0); }
        let now = self.clock.snapshot().total_minutes;
        let since = now - REVIEW_DAYS * MINUTES_PER_DAY;
        let prior = self.ledger.carried_fiscal(owner, since);
        if prior.committed || self.org_registry.allocation.last_served(owner,"rations")
            .is_some_and(|day| day > self.clock.current_day() - REVIEW_DAYS) { return Ok(0); }
        let mut subsidies = prior.subsidies;
        for row in self.ledger.personal_receipts(owner).take_while(|r| r.minute > since).filter(|r| !r.incoming) {
            if row.id.starts_with("public_rations:") || row.id.starts_with("public_stock:") || row.kind == "bank_rescue" {
                return Ok(0);
            }
            if row.kind == "production_subsidy" {
                subsidies = subsidies.saturating_add(row.amount);
            }
        }
        let protected = subsidies.max(self.supply_subsidy_reserve(owner));
        let mut budget = free.saturating_sub(protected).min(cash - prior_expense).max(0) / 2;
        if budget == 0 { return Ok(0); }

        // Use the existing crisis decision so a rescue can only cover a registered
        // domestic panic. A partial injection would consume its one response.
        let rescue = self.active_dynamic_crises().find_map(|crisis| {
            let Scope::Bank(id) = &crisis.signal.scope else { return None };
            if crisis.choice.is_some() || crisis.signal.government != owner || self.player_directs(id) { return None; }
            let bank = self.private_credit().banks.get(id)?;
            if bank.status != BankStatus::LiquidityCrisis { return None; }
            let gap = bank.reserve_commitment() - self.ledger.default_account(&bank.owner())?.cash;
            (gap > 0 && gap <= budget && bank.capital_paid <= MAX_AMOUNT - gap)
                .then_some((crisis.id, gap))
        });
        if let Some((id, centimes)) = rescue {
            self.choose_dynamic_crisis(id, owner, Decision::Rescue { centimes })?;
            budget -= centimes;
        }
        if budget == 0 { return Ok(0); }

        // Quote food alongside civic and stores claims before spending.
        Ok(budget)
    }

    pub(in crate::formal_bootstrap) fn demand_lot(&self,cash:i64,ticks:i64,remaining:i64)->i64{
        affordable_lot(cash,ticks,remaining)
    }

    // Use the existing domestic subscription register. Exclude controlled,
    // insolvent and credit-funded enterprises, and reserve a payroll cycle.
    pub(in crate::formal_bootstrap) fn demand_subscriber(&self,owner:&str,unit:&str)->Option<(String,i64)>{
        let treasury=self.ledger.default_account(owner)?;
        let crisis=self.dynamic_crises.industry_effects(self.clock.current_day());
        self.ai_calendar.investors.get(unit)?.iter().filter_map(|id|{
            let org=self.organization(id)?;
            let firm=org.firm.as_deref()?;
            if !firm.starts_with("firm:") || self.player_directs(id) || !self.organization_operating(id) || self.private_credit().sites.contains_key(id)
                || self.government_at(Some(&org.place),None)!=Some(owner)
                || self.enterprises.stopped.contains(firm) || self.org_registry.allocation.stopped(id,"production"){return None;}
            let row=self.org_registry.reporting_row(id)?;
            let actor=self.org_registry.office_person(row.id()).unwrap_or(id.as_str());
            if self.org_registry.office_control(row.id())==0 || actor==self.player
                || !self.enterprise_consent(id,actor)
                || actor!=id.as_str() && !self.personal_signature_available(actor){return None;}
            let balance=self.ledger.bond_investor(firm)?;
            if balance.denomination!=treasury.denomination || org.account.as_deref()!=Some(balance.account_id)
                || self.wages.unpaid_for(balance.account_id)>0{return None;}
            let reserve=if let Some(plant)=self.funded_site_base(firm){
                let (operator,payer,account)=self.industrial_principal(plant)?;
                if operator!=id.as_str() || payer!=firm || account!=balance.account_id
                    || self.enterprises.industry_restart_limits.contains_key(firm){return None;}
                let signal=self.industrial_opportunity(plant,&crisis)?;
                if signal.margin<=0. || self.supply_mandate(plant,id,&signal.center).is_some(){return None;}
                signal.working_reserve
            }else if let Some(t)=org.terms{
                i64::try_from(t.positions).ok()?.checked_mul(t.hours)?.checked_mul(t.wage_per_hour)?.checked_mul(REVIEW_DAYS)?
            }else if !org.jobs.is_empty(){
                org.jobs.iter().try_fold(0i64,|sum,k|{
                    let job=self.work_opening.job(k)?;
                    sum.checked_add(i64::try_from(job.positions).ok()?.checked_mul(job.hours)?.checked_mul(job.wage_per_hour)?)
                })?.checked_mul(REVIEW_DAYS)?
            }else{return None;};
            let free=balance.available.saturating_sub(reserve.max(self.ledger.dividend_guard(balance.account_id,firm)));
            (free>=1000).then_some((firm.to_owned(),free/10))
        }).max_by_key(|(_,cash)|*cash)
    }

    fn ai_relief(&self, owner: &str, district: AdminId) -> Option<(String, i64)> {
        let book = self.administrative_market_book()?;
        let center = &book.districts.get(&district)?.0;
        let cash = self.discretionary_cash(owner) / 4;
        let market = self.macro_economy.local.get(center)?;
        if market.nutrition >= 0.8 && !self.crisis_famine_at(center) { return None; }
        market.goods
            .iter()
            .filter_map(|(good, row)| {
                let supply = self.macro_economy.relief_limit(center, good);
                let quantity = affordable_lot(cash, row.price_ticks(), supply);
                (quantity > 0).then_some((quantity, good.clone()))
            })
            .max()
            .map(|(quantity, good)| (good, quantity))
    }

    fn ai_reform(&mut self, owner: &str, labor: bool) -> io::Result<()> {
        let Some(gov) = self.regime_government(owner) else {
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
        self.autonomous_reform(owner, amendment)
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
                let cell = MilitaryCell::at_with_topology(point, a.cell.size_km, self.military_grid_topology())?;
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

// The opening harvest can already cover this small order in another staple.
// Model an exhausted public store before setting the shelf and treasury.
#[cfg(test)]
fn empty_ration_store(world: &mut InitialWorld, center: &str) {
    let node = world.macro_economy.local.get_mut(center).unwrap();
    assert!(node.public_meals.is_none(), "{center}: outstanding household shares");
    node.seasonal.granary.clear();
    node.relief_food.clear();
    for row in node.goods.values_mut() {
        row.demanded = 0.;
        row.unmet = 0.;
    }
    node.goods.get_mut("wheat").unwrap().demanded = 2.;
    assert_eq!(node.reserve_bid("wheat", 2.), 0., "{center}: separate winter order");
}

#[cfg(test)]
mod treasury_circulation {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn fractional_quotes_never_overrun_the_appropriation() {
        let price = 3 * PRICE_SCALE / 2;
        assert_eq!(affordable_lot(1, price, 1000), 666);
        assert_eq!(affordable_lot(1, price, -1), 0);
        assert_eq!(affordable_lot(MAX_AMOUNT, price, i64::MAX), 1_000_000_000);
    }

    #[test]
    fn surplus_buys_local_rations_once_and_respects_holds() -> io::Result<()> {
        let bootstrap = crate::formal_bootstrap::bulk_trade::tests::three_continent_bootstrap();
        let mut world = bootstrap.create("country_fra")?;
        world.refresh_administrative_markets();
        for (place, unit) in [
            ("place:tokyo", "empire_of_japan"),
            ("place:berlin", "german_empire"),
            ("place:new_york", "united_states_1900"),
        ] {
            let owner = format!("organization:gov_{unit}");
            let district = world.administrative_opening.places[place];
            let center = world.stock_center(unit, place);
            empty_ration_store(&mut world, &center);
            world.macro_economy.local.get_mut(&center).unwrap().residents_served = 100.;
            for other in ["paper","small_arms","ammunition"] {
                world.macro_economy.set_test_local_inventory(&center,other,0.);
            }
            world.macro_economy.set_test_local_inventory(&center, "wheat", 8.);
            let treasury = world.ledger.treasury_account(&owner)?;
            world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &treasury, 0, 10_000)?;
            let cash = world.ledger.default_account(&owner).unwrap().available;
            let hold = format!("hold:{owner}");
            world.ledger.reserve(&hold, &treasury, cash)?;
            let review=|w:&mut InitialWorld, districts:&[AdminId]|->io::Result<()> {
                let budget=w.circulate_surplus(&owner,unit,districts,0)?;
                w.procure_government_stores_with_shifts(&owner,unit,districts,budget,vec![])
            };
            review(&mut world,&[district])?;
            assert_eq!(world.macro_economy.local[&center].goods["wheat"].inventory, 8.);
            world.ledger.release(&hold, cash)?;
            let before = world.ledger.cash_conservation();
            let market = world.macro_economy.markets()[unit].id.clone();
            let seller = world.ledger.market_cash(&market);
            let (_, cost) = world.macro_economy.credit_spot_quote(unit, &center, "wheat", 2000)?;
            let vouchers = world.ledger.monetary_vouchers().len();
            review(&mut world,&[district,district])?;
            review(&mut world,&[district])?;
            let local = &world.macro_economy.local[&center];
            assert_eq!(local.goods["wheat"].inventory, 6., "{unit}");
            assert_eq!(local.relief_food["wheat"], 2.);
            let view=world.allocation_view(&owner)?;
            let item=view.items.iter().find(|i|i.id=="rations").unwrap();
            assert!(!item.active && item.serial>0);
            assert!(item.detail.contains(&world.organization_currency(&owner).ledger_amount(i128::from(cost))));
            assert_eq!(world.ledger.default_account(&owner).unwrap().available, cash - cost);
            assert_eq!(world.ledger.market_cash(&market), seller + cost);
            assert_eq!(world.ledger.monetary_vouchers().len(), vouchers);
            assert_eq!(world.ledger.cash_conservation(), before);
            assert_eq!(before.0, before.1);
        }
        Ok(())
    }

    #[test]
    fn reserve_covers_next_review_and_borrowing_is_not_recycled() -> io::Result<()> {
        let mut world = WorldBootstrap::load()?.create("united_states_1900")?;
        let unit = "empire_of_japan";
        let owner = "organization:gov_empire_of_japan";
        let treasury = world.ledger.treasury_account(owner)?;
        world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &treasury, 0, 10_000)?;
        let free = world.discretionary_cash(owner);
        assert!(free > 0);
        world.issue_government_bond(BondOrder {
            id: "test_treasury_reserve".into(), government: owner.into(),
            investor: "firm:opening_paris_workshop".into(), purpose: BondPurpose::Construction,
            principal: 100, coupon_bp: 100, period_days: REVIEW_DAYS as u32, periods: 1,
        })?;
        assert_eq!(world.discretionary_cash(owner), free - 1);
        let calendar = Arc::clone(&world.ai_calendar);
        let cash = world.ledger.default_account(owner).unwrap().available;
        world.review_government(owner, &calendar.jurisdictions[unit], &[])?;
        assert_eq!(world.ledger.default_account(owner).unwrap().available, cash);
        assert_ne!(world.tax_rates(owner).unwrap().domestic_bp, 3);
        Ok(())
    }

    #[test]
    fn banking_panic_only_receives_its_reserve_gap() -> io::Result<()> {
        let unit = "united_states_1900";
        let owner = "organization:gov_united_states_1900";
        let bank = "organization:civic_us_morgan";
        let mut world = WorldBootstrap::load()?.create(unit)?;
        let treasury = world.ledger.treasury_account(owner)?;
        world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &treasury, 0, 10_000)?;
        world.register_commercial_bank(bank, Default::default())?;
        let investor = world.named_people().find(|id| world.ledger.default_account(id)
            .is_some_and(|a| a.available > 1)).unwrap().to_owned();
        world.subscribe_bank_capital("test_subscription", bank, &investor, 1)?;
        for _ in 0..3 {
            world.clock.advance_minutes(MINUTES_PER_DAY)?;
            world.inspect_dynamic_crises()?;
        }
        let row = &world.private_credit().banks[bank];
        assert_eq!(row.status, BankStatus::LiquidityCrisis);
        let gap = row.reserve_commitment() - 1;
        let before = world.ledger.cash_conservation();
        let cash = world.ledger.default_account(owner).unwrap().available;
        world.circulate_surplus(owner, unit, &[], cash)?;
        assert_eq!(world.ledger.default_account(owner).unwrap().available, cash);
        world.circulate_surplus(owner, unit, &[], 0)?;
        let row = &world.private_credit().banks[bank];
        assert_eq!(row.status, BankStatus::Operating);
        assert_eq!(world.ledger.default_account(&row.owner()).unwrap().cash, gap + 1);
        assert_eq!(world.ledger.default_account(owner).unwrap().available, cash - gap);
        assert_eq!(world.ledger.cash_conservation(), before);
        Ok(())
    }

    // Split the monitor's public pool into its actual treasury, clearing and firm balances.
    fn report(world: &InitialWorld) -> io::Result<()> {
        let snapshot = world.market_debug_snapshot(None)?;
        let cash = snapshot.cash;
        assert_eq!(cash.pools.total(), cash.ledger_cash);
        assert_eq!(cash.conservation_difference, 0);
        let treasury: i128 = world.ledger.treasuries()
            .map(|owner| i128::from(world.ledger.default_account(owner).unwrap().cash)).sum();
        let clearing = i128::from(world.ledger.default_account("scenario:livelihood_r1").unwrap().cash);
        let public_firms = cash.pools.treasury_and_public_business - treasury - clearing;
        let wallets: f64 = world.macro_economy.local.values().map(|node| node.household_cash).sum();
        let orders = world.ledger.treasuries().flat_map(|owner| world.ledger.personal_receipts(owner))
            .filter(|r| !r.incoming && r.id.starts_with("public_rations:"))
            .fold((0, 0_i128), |(n, total), r| (n + 1, total + i128::from(r.amount)));
        eprintln!("day={} treasury={treasury} clearing={clearing} public_firms={public_firms} \
            household_wallets={wallets:.2} rations={orders:?} {cash:?}", snapshot.day);
        Ok(())
    }

    #[test]
    #[ignore = "30-day headless comparison"]
    fn headless_30_days() -> io::Result<()> {
        let mut world = WorldBootstrap::load()?.create("united_states_1900")?;
        report(&world)?;
        for day in 1..=30 {
            world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
            assert_eq!(world.clock.current_day(), day);
            let (cash, authorized) = world.ledger.cash_conservation();
            assert_eq!(cash, authorized, "day {day}");
            if matches!(day, 1 | 7 | 14 | 21 | 28 | 30) {
                report(&world)?;
            }
        }
        Ok(())
    }
}
