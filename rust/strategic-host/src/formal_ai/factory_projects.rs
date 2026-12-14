//! Paid private workshops. Every decision is made at a daily close; an order
//! is not capacity. The construction ledger and the normal factory settlement
//! own delivery, time on site, hiring, wages, throughput and goods.
use super::super::finance::private_credit::{BankStatus, EnterpriseStatus, LoanOrder, LoanPurpose};
use super::*;
use crate::{formal_enterprise::IndustrialPlant, formal_population::workforce};
use serde::{Deserialize, Serialize};

const DAYS: u8 = 5;
const MAX_BAYS: u32 = 7;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct ProjectBook {
    day: i64,
    // One bounded counter per investible catchment/recipe/output; no price history.
    signals: Vec<(String, String, String, u8)>,
    insolvent: BTreeMap<String, u8>,
    #[cfg(test)]
    #[serde(skip)]
    baseline: bool,
}

impl ProjectBook {
    pub(in crate::formal_bootstrap) fn valid(&self, world: &InitialWorld) -> bool {
        let mut unique = BTreeSet::new();
        (0..=world.clock.current_day()).contains(&self.day)
            && self.signals.iter().all(|(center, recipe, good, n)| {
                (1..=DAYS).contains(n)
                    && i64::from(*n) <= self.day
                    && unique.insert((center, recipe, good))
                    && world.macro_economy.local.get(center).is_some_and(|m| m.goods.contains_key(good))
                    && workforce::production_recipe(recipe)
                        .is_some_and(|r| !r.inputs.is_empty() && r.outputs.iter().any(|g| g.commodity_id == *good))
            })
            && self.insolvent.iter().all(|(firm, n)| {
                (1..=28).contains(n)
                    && i64::from(*n) <= self.day
                    && world.enterprise_opening.industry.contains_key(firm)
            })
    }
}

struct Bid {
    center: String,
    parcel: CityParcel,
    plant: IndustrialPlant,
    bays: u32,
    profit: f64,
    backlog: f64,
    score: f64,
}

struct Investor {
    id: String,
    funds: i64,
    bankable: bool,
    same_line: bool,
    local: bool,
}

// This runs AFTER the local clearing, when the temporary output ledger has
// already been drained. Real open orders are net of deliveries. Add only
// turnover that depleted stocks faster than current production replaces them.
fn investment_gap(paid: f64, open: f64, supplied: f64, stock: f64) -> f64 {
    open + (paid - supplied - stock / 7.).max(0.)
}

impl InitialWorld {
    // Price a future shift against the catchment's real extraction rights,
    // district closures and normal daily civilian labor. A quotation never
    // changes a resource slot, a wage or a stock in the world.
    fn works_resources(&self, center: &str) -> Option<crate::formal_macro::resources::ResourceDay> {
        let node = self.administrative_market_book.as_ref()?.nodes.get(center)?;
        let pop = &node.population;
        Some(crate::formal_macro::resources::ResourceDay::new(
            &node.resources,
            pop.annual_civilian_labor_hours,
            1. / 365.,
            &pop.district_hours,
            |id| self.administration().get(id).is_none_or(|s| !s.contested),
        ))
    }

    pub(super) fn review_factory_projects(&mut self, day: i64) -> io::Result<()> {
        #[cfg(test)]
        if self.finance.factory_projects.baseline {
            return Ok(());
        }
        if day <= self.finance.factory_projects.day {
            return Ok(());
        }
        let mut next = ProjectBook { day, ..Default::default() };
        let mut parcels = ReservedParcels::current(self);
        let mut bids = self.private_bids(day, &parcels, &mut next);
        self.review_underwater_plants(day, &mut next)?;
        bids.sort_by(|a, b| {
            // Prefer production covered by unfilled, funded orders over
            // replenishing speculative stock. Break ties by net return.
            b.backlog
                .total_cmp(&a.backlog)
                .then(b.score.total_cmp(&a.score))
                .then(a.center.cmp(&b.center))
                .then(a.plant.recipe.cmp(&b.plant.recipe))
        });
        let mut awarded = BTreeSet::new();
        for bid in bids {
            // No two subscribers bid against the same unfilled demand on this close.
            if awarded.contains(&bid.center) {
                continue;
            }
            if self.subscribe_workshop(day, &bid, &mut parcels)? {
                next.signals.retain(|(center, recipe, ..)| *center != bid.center || *recipe != bid.plant.recipe);
                awarded.insert(bid.center);
            }
        }
        self.finance.factory_projects = next;
        Ok(())
    }

    fn private_bids(&self, day: i64, parcels: &ReservedParcels, next: &mut ProjectBook) -> Vec<Bid> {
        let previous = &self.finance.factory_projects;
        let old: BTreeMap<_, _> = previous
            .signals
            .iter()
            .filter(|_| previous.day == day - 1)
            .map(|(c, r, g, n)| ((c.as_str(), r.as_str(), g.as_str()), *n))
            .collect();
        let mut bids = Vec::new();
        let crisis = self.dynamic_crises.industry_effects(day);
        let sites = &self.ai_calendar.sites;
        let mut seen = BTreeSet::new();
        let pending: BTreeSet<_> = self
            .construction_records()
            .filter(|r| matches!(r.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended))
            .filter_map(|r| {
                let e = r.economy.as_ref()?;
                Some((self.credit_center(&e.plant).ok()?, e.plant.recipe.as_str()))
            })
            .collect();
        for (place, city) in &sites.places {
            let Some((parcel, &area)) = sites.slots.get(city).and_then(|slots| {
                slots
                    .iter()
                    .filter(|(p, a)| **a >= 36 && parcels.occupied.get(city).is_none_or(|set| !set.contains(*p)))
                    .max_by_key(|(_, a)| **a)
            }) else {
                continue;
            };
            let Some(unit) = self.market_unit_at(place) else { continue };
            let Some(pool) = self.residence_unit_at(place) else { continue };
            let Some(district) = self.character_location_at(place).admin_id else { continue };
            if self.administration().get(district).is_some_and(|s| s.contested) || crisis.strikes(district) {
                continue;
            }
            let center = self.stock_center(unit, place);
            if !seen.insert(center.clone()) {
                continue;
            }
            let Some(node) = self.macro_economy.local.get(&center) else { continue };
            let Some(resources) = self.works_resources(&center) else { continue };
            for recipe in workforce::production_recipes().iter().filter(|r| !r.inputs.is_empty()) {
                if pending.contains(&(center.clone(), recipe.recipe_id.as_str())) {
                    continue;
                }
                let Ok(plant) =
                    IndustrialPlant::workshop_plant(0, "works", unit, place, district, pool, &recipe.recipe_id)
                else {
                    continue;
                };
                if plant.inputs.keys().chain(plant.outputs.keys()).any(|g| !node.goods.contains_key(g)) {
                    continue;
                }
                // The installed recipe remains unchanged. Quote the bill the
                // operating branch would actually select (including heating).
                let plant = self.macro_economy.shift_recipe(&plant, &center, 0, Some(&resources)).unwrap_or(plant);
                let sales: f64 =
                    plant.outputs.iter().map(|(g, n)| node.goods[g].unit_price() * *n as f64 / 1000.).sum();
                let inputs: f64 = plant
                    .inputs
                    .iter()
                    .map(|(g, n)| self.macro_economy.industrial_input_price(&center, g) * *n as f64 / 1000.)
                    .sum();
                let profit = sales
                    - inputs
                    - self.macro_economy.industrial_wage_bill(
                        &plant,
                        &center,
                        plant.workers_per_batch,
                        crisis.wage_bp(district),
                    );
                // A 25% material margin AND positive net margin after piecework.
                // Input cost is landed replacement cost, not the opening valuation.
                if !(sales > 0. && sales - inputs >= sales * 0.25 && profit >= sales * 0.05) {
                    continue;
                }
                let mut wanted = 0;
                let mut backlog = 0_f64;
                for (good, &milli) in &plant.outputs {
                    let (turnover, open) = self.macro_economy.commissioned_orders(&center, good);
                    // Match F6: a trailing spot-sale forecast isn't fresh money.
                    let paid = (turnover - node.paid_order_rate(good)).max(0.);
                    let row = &node.goods[good];
                    let unsupplied = investment_gap(paid, open, row.produced, row.inventory);
                    if unsupplied * 1000. < milli as f64 {
                        continue;
                    }
                    let key = (center.as_str(), plant.recipe.as_str(), good.as_str());
                    let count = (old.get(&key).copied().unwrap_or(0) + 1).min(DAYS);
                    next.signals.push((center.clone(), plant.recipe.clone(), good.clone(), count));
                    if count == DAYS {
                        wanted = wanted.max((unsupplied * 1000. / milli as f64).floor() as u32);
                        backlog = backlog.max(open / (paid + open));
                    }
                }
                if wanted == 0 {
                    continue;
                }
                let bays = wanted.min(MAX_BAYS).min(area / 36);
                bids.push(Bid {
                    center: center.clone(),
                    parcel: CityParcel { city_id: city.clone(), parcel_id: *parcel },
                    plant,
                    bays,
                    profit,
                    backlog,
                    score: profit * f64::from(bays),
                });
            }
        }
        bids
    }

    fn works_quote(&self, bid: &Bid, bays: u32) -> Option<i64> {
        let area = 36 * bays;
        let amounts = Self::works_inputs(area);
        let node = &self.macro_economy.local[&bid.center];
        let cost = amounts.iter().try_fold(i64::from(area), |total, (good, q)| {
            total.checked_add(
                self.macro_economy.construction_input_quote(&bid.plant.polity, &bid.center, good, *q).ok()?,
            )
        })?;
        if node.receipts_due > crate::formal_ledger::MAX_AMOUNT - cost {
            return None;
        }
        // Do not commission a line when building would consume the last steel
        // needed to run it. The normal dispatcher will still buy actual inputs.
        if !self.macro_economy.can_supply_workshop(
            &bid.center,
            &bid.plant,
            self.works_resources(&bid.center)?,
            bays,
            &amounts,
        ) {
            return None;
        }
        (bid.profit * f64::from(bays) * 365. >= cost as f64).then_some(cost)
    }

    fn investors_for(&self, day: i64, bid: &Bid, parcels: &ReservedParcels) -> Vec<Investor> {
        let mut investors = Vec::new();
        let crisis = self.dynamic_crises.industry_effects(day);
        let firms = self
            .ai_calendar
            .investors
            .get(&bid.plant.polity)
            .into_iter()
            .flatten()
            .chain(self.ai_calendar.days.iter().flat_map(|batch| &batch.enterprises));
        for id in firms {
            let Some(org) = self.organization(id) else { continue };
            if org.unit != bid.plant.polity
                || parcels.active.contains(id)
                || self.player_directs(id)
                || self.private_credit().banks.contains_key(id)
                || self
                    .private_credit()
                    .sites
                    .get(id)
                    .is_some_and(|s| s.status != EnterpriseStatus::Operating || s.operator != *id)
                || self.private_credit().loans().any(|l| !l.closed && l.order.borrower == *id)
                || org.principal().is_some_and(|actor| !self.organization_can_manage(id, actor))
            {
                continue;
            }
            let Some(firm) = org.firm.as_ref() else { continue };
            let Some(balance) = self.ledger.default_account(firm) else { continue };
            let earnings = self.ledger.operating_result(balance.account_id, (day - 27).max(0));
            if self.enterprises.stopped.contains(firm) || earnings < 0 || balance.available < 2 {
                continue;
            }
            let parent = self.enterprise_opening.industry.get(firm);
            // Domestic capital may finance a branch elsewhere in the same
            // polity. The parcel, four physical lots and all payroll remain
            // at the destination. Never withdraw from the parent's shelf.
            let (reserve, home) = if let Some(p) = parent {
                let Some(signal) = self.industrial_opportunity(p, &crisis) else { continue };
                if self.supply_mandate(p, id, &signal.center).is_some() {
                    continue;
                }
                // Protect a week's replacement inputs and payroll at the parent.
                (signal.working_reserve / 4, signal.center)
            } else {
                (0, self.stock_center(&org.unit, &org.place))
            };
            let funds = (balance.available - reserve).min(balance.available / 2);
            if funds <= 0 {
                continue;
            }
            investors.push(Investor {
                id: id.clone(),
                funds,
                bankable: parent.is_some() && earnings > 0,
                local: home == bid.center,
                same_line: home == bid.center
                    && parent.is_some_and(|p| p.recipe == bid.plant.recipe && p.district_id == bid.plant.district_id),
            });
        }
        investors.sort_by(|a, b| {
            b.same_line
                .cmp(&a.same_line)
                .then(b.local.cmp(&a.local))
                .then(b.funds.cmp(&a.funds))
                .then(a.id.cmp(&b.id))
        });
        investors
    }

    fn subscribe_workshop(&mut self, day: i64, bid: &Bid, parcels: &mut ReservedParcels) -> io::Result<bool> {
        if self.works_quote(bid, 1).is_none() {
            return Ok(false);
        }
        let investors = self.investors_for(day, bid, parcels);
        if investors.is_empty() {
            return Ok(false);
        }
        let lenders: Vec<_> = self
            .private_credit()
            .banks()
            .filter(|b| {
                b.status == BankStatus::Operating
                    && !self.player_directs(&b.organization)
                    && self.organization(&b.organization).is_some_and(|o| o.unit == bid.plant.polity)
            })
            .map(|b| b.organization.clone())
            .collect();
        for bays in (1..=bid.bays).rev() {
            let Some(cost) = self.works_quote(bid, bays) else { continue };
            for investor in &investors {
                let principal = (cost - investor.funds).max(0);
                // At least 25% equity and 1.5x first-period debt service before taking a loan.
                if principal > 0
                    && (!investor.bankable
                        || principal > cost * 3 / 4
                        || bid.profit * f64::from(bays) * 28. < principal as f64 * 0.40)
                {
                    continue;
                }
                let key = format!(
                    "works66_{}__{day}_{}",
                    bid.plant.recipe,
                    investor.id.trim_start_matches("organization:")
                );
                let order = ConstructionStart {
                    id: format!("construction:{key}"),
                    organization: investor.id.clone(),
                    kind: if investor.same_line { ConstructionKind::Expansion } else { ConstructionKind::NewFactory },
                    parcel: bid.parcel.clone(),
                    footprint_m2: 36 * bays,
                };
                if key.len() > 160
                    || self.ledger.payment_minute(&order.id).is_some()
                    || self.prepare_construction_economy(&order, None).is_err()
                {
                    continue;
                }
                if principal > 0 {
                    let mut funded = false;
                    for lender in &lenders {
                        let loan = LoanOrder {
                            id: key.clone(),
                            lender: lender.clone(),
                            borrower: investor.id.clone(),
                            principal,
                            annual_rate_bp: 800,
                            period_days: 28,
                            periods: 4,
                            purpose: LoanPurpose::Expansion,
                        };
                        if self.request_enterprise_loan(loan).is_ok() {
                            funded = true;
                            break;
                        }
                    }
                    if !funded {
                        continue;
                    }
                }
                // Same-thread close: no price update or competing order can
                // intervene between the whole-order quote, loan and payment.
                self.start_private_works(order.clone())?;
                parcels.observe(&order, true);
                return Ok(true);
            }
        }
        Ok(false)
    }

    // Trailing losses alone are not bankruptcy. Price the *remaining* stock
    // and equipment at the estate dispatcher's 70% bid, count deposit claims,
    // then compare with unpaid principal and accrued interest. Skip parents
    // with other sites rather than ignoring assets in their consolidated NAV.
    fn review_underwater_plants(&mut self, day: i64, next: &mut ProjectBook) -> io::Result<()> {
        let old = &self.finance.factory_projects;
        let mut failures = Vec::new();
        let credit = self.private_credit();
        for (id, site) in &credit.sites {
            if site.status != EnterpriseStatus::Operating
                || site.operator != *id
                || self.player_directs(id)
                || credit.sites.values().any(|s| s.operator == *id && s.organization != *id)
                || self.construction_records().any(|r| r.project.organization == *id && r.phase().holds_parcel())
            {
                continue;
            }
            let owed: i128 = credit
                .loans()
                .filter(|l| !l.closed && l.order.borrower == *id)
                .map(|l| i128::from(l.remaining_principal) + i128::from(l.accrued_interest - l.paid_interest))
                .sum();
            let Some(account) = self.ledger.default_account(&site.firm) else { continue };
            if owed <= i128::from(account.cash) {
                continue;
            }
            let Some(plant) = self.enterprise_opening.industry.get(&site.firm) else { continue };
            let center = self.credit_center(plant)?;
            if self.supply_mandate(plant, id, &center).is_some() {
                continue;
            }
            let local = &self.macro_economy.local[&center].goods;
            let prior =
                self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&site.firm)).copied().unwrap_or(0);
            let mut assets = i128::from(account.cash)
                + credit.banks().map(|b| i128::from(*b.deposits.get(&site.firm).unwrap_or(&0))).sum::<i128>();
            let bid =
                |good: &str, milli: i64| i128::from(local[good].price_centimes) * i128::from(milli) * 7 / 10_000;
            assets += bid("machinery", site.peak_capacity * 1000);
            for g in plant.inputs.keys() {
                assets += bid(
                    g,
                    plant.remaining_material_milli(g, prior)
                        + site.prepaid_materials_milli.get(g).copied().unwrap_or(0)
                        - site.disposed_materials_milli.get(g).copied().unwrap_or(0),
                );
            }
            if assets >= owed {
                continue;
            }
            let n = if old.day == day - 1 { old.insolvent.get(&site.firm).copied().unwrap_or(0) } else { 0 };
            next.insolvent.insert(site.firm.clone(), (n + 1).min(28));
            if n < 27 || day < 2 * REVIEW_DAYS {
                continue;
            }
            let result = self.ledger.operating_result(account.account_id, day - REVIEW_DAYS + 1);
            let previous = self.ledger.operating_result(account.account_id, day - 2 * REVIEW_DAYS + 1) - result;
            if let Some(loss) = self.uncovered_losses(&site.firm, previous, result) {
                failures.push((plant.clone(), loss));
            }
        }
        for (plant, loss) in failures {
            // The credit service tries funded withdrawals and an underwritten
            // local renewal before handing inventory and payroll to the estate.
            self.resolve_private_distress(&plant, loss, false)?;
            next.insolvent.remove(&plant.firm());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "factory_projects_tests.rs"]
mod tests;
