use super::InitialWorld;
use crate::{formal_clock::GameClock, formal_enterprise::IndustrialPlant};
use crate::formal_macro::{IndustrialRun, ShiftCapacity, StopReason, StoppedPlantAttribution};
use std::collections::BTreeMap;

#[path = "private_distribution.rs"]
mod private_distribution;
#[path = "still_fuel.rs"]
mod still_fuel;

// Keep actual staffing and completed lots together. A bid or an idle
// roster cannot establish a shift for the education close.
pub(super) fn record_completed_shift(batches: &mut BTreeMap<String, i64>, staffed: &mut BTreeMap<String, i64>,
                                     firm: &str, completed: i64, worked_posts: i64) {
    if completed <= 0 { return; }
    batches.insert(firm.to_owned(), completed);
    staffed.insert(firm.to_owned(), worked_posts);
}

/// A cancelled reservation can return only the post it actually occupied.
pub(super) fn reserve_shift_post(available: &mut i64) -> bool {
    if *available <= 0 { return false; }
    *available -= 1;
    true
}

type ShiftLabor = BTreeMap<String, (i64, i64, i64)>;

// These are overlapping ceilings on one supply. Hiring at the broader
// level does not identify a residence, so never split its hires among children.
#[derive(Default)]
struct AdultScopes(BTreeMap<String, Vec<String>>);

#[must_use]
struct AdultClaim<'a> {
    pool: &'a str,
    parents: &'a [String],
    offered: i64,
    withheld: i64,
}

impl AdultScopes {
    fn available(&self, labor: &ShiftLabor, pool: &str) -> i64 {
        let local = labor.get(pool).map_or(0, |row| row.0);
        self.0.get(pool).into_iter().flatten().fold(local, |n, parent| n.min(labor[parent].0))
    }

    fn begin<'a>(&'a self, labor: &mut ShiftLabor, pool: &'a str) -> AdultClaim<'a> {
        let Some(parents) = self.0.get(pool) else {
            return AdultClaim { pool, parents: &[], offered: 0, withheld: 0 };
        };
        let ceiling = parents.iter().map(|p| labor[p].0).min().unwrap();
        let row = labor.get_mut(pool).unwrap();
        let withheld = (row.0 - ceiling).max(0);
        row.0 -= withheld;
        AdultClaim { pool, parents, offered: row.0, withheld }
    }
}

impl AdultClaim<'_> {
    // Only the net change during this job counts. Earlier reservations, named
    // receipts, and the temporary ceiling must not become new adult charges.
    fn finish(self, labor: &mut ShiftLabor) {
        if self.parents.is_empty() { return; }
        let row = labor.get_mut(self.pool).unwrap();
        let used = self.offered - row.0;
        row.0 += self.withheld;
        if used > 0 {
            for parent in self.parents {
                labor.get_mut(parent).unwrap().0 -= used;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::formal_bootstrap) enum Recruitment {
    HiringBid,
    RepeatOrder,
    NewOrder,
    PreviousShift,
}

fn weekly_factory_split(book: &crate::formal_bootstrap::allocation::AllocationBook)
    -> impl Fn(&str, i64, [i64; 2]) -> [i64; 2] + '_ {
    use crate::formal_bootstrap::allocation::Claim;
    move |operator, cash, [routine, repair]| {
        let parts = book.split(operator, cash,
            &[Claim::new("consumables", routine), Claim::new("upkeep", repair)]);
        [parts[0], parts[1]]
    }
}

impl InitialWorld {
    // A sale can support the next shift only. The new day's stock, paid
    // arrivals and other producers' commitments are netted at each quote.
    fn still_refill_receipt(&self, plant: &IndustrialPlant, center: &str, day: i64) -> bool {
        if !self.economic_opening.industry_still_refill() || plant.unclassified_still_batches <= 0
            || plant.recipe != "oil_refinery" || !plant.outputs.contains_key("kerosene")
            || day <= 1 || self.macro_economy.last_settlement_hour() / 24 != day - 1
            || !self.enterprises.lines.contains_key(&plant.firm()) { return false; }
        self.macro_economy.local.get(center).is_some_and(|node|
            node.closed_volumes(day - 1).is_some() && node.lamp_ticket(day - 1).is_some())
    }

    // Inbound includes near-term carts. Replace that subset with the
    // entire pit and cart balance, including coal still awaiting hire.
    pub(in crate::formal_bootstrap) fn namdang_cover(&self, inbound: &super::bulk_trade::InboundBook) -> f64 {
        use crate::formal_macro::assam::CENTER;
        let waiting = self.macro_economy.local[CENTER].short_legs.off_shelf("coal");
        let incoming = inbound.all.get(&(CENTER.into(), "coal".into())).copied().unwrap_or_default();
        let mut carts = 0.;
        if waiting > 0. && incoming > 0. {
            self.macro_economy.expected_cart_arrivals(self.clock.current_day(),
                self.spot_cutoff() / crate::formal_clock::MINUTES_PER_DAY,
                |center, good, units| if center == CENTER && good == "coal" { carts += units; });
        }
        waiting + (incoming - carts).max(0.)
    }

    pub(in crate::formal_bootstrap) fn industrial_shift_principal(&self, plant: &IndustrialPlant) -> Option<(String, String)> {
        let id = plant.organization();
        if self.finance.private_credit.sites.contains_key(&id) {
            return self.industrial_principal(plant).map(|(operator, firm, _)| (operator, firm));
        }
        let firm = plant.firm();
        if self.enterprises.construction.removed(&firm)
            || self.ledger.default_account(&firm)?.account_id != plant.account() { return None; }
        Some((id, firm))
    }

    // Actual posts on the settled line, independent of player visibility.
    // Sponsored training checks direct employer payroll separately.
    pub(in crate::formal_bootstrap) fn settled_industry_posts(&self, firm: &str, day: i64) -> Option<[i64; 3]> {
        let line = self.enterprises.lines.get(firm)?;
        let plant = &line.plant;
        let method = plant.method.as_deref()?;
        if line.state.operating_id() != Some(method.id.as_str()) || method.recipe != plant.recipe { return None; }
        let batches = *self.enterprises.industry_daily_batches.get(firm)?;
        let actual = *self.enterprises.industry_staffed_positions.get(firm)?;
        let capacity = self.finance.private_credit.sites.get(&plant.organization())
            .map_or(plant.daily_capacity, |site| site.peak_capacity);
        if batches <= 0 || actual <= 0 || batches > capacity.checked_mul(plant.shifts_per_line())? { return None; }
        plant.settled_trade_posts(day, batches, actual)
    }

    // Only the closing watch can be reserved. Earlier relief watches stay
    // with the ordinary workforce. Divide uneven shifts without rounding up.
    pub(in crate::formal_bootstrap) fn industrial_watch(&self, plant: &IndustrialPlant) -> Option<(i64, usize)> {
        let firm = plant.firm();
        let line = self.enterprises.lines.get(&firm);
        if line.is_some_and(|l| l.state.retrofit().is_some()) { return None; }
        let plant = line.map_or(plant, |l| &l.plant);
        if plant.requires_still_market() && self.credit_center(plant).is_err() { return None; }
        let posts = plant.ordinary_posts();
        if posts == 0 || self.enterprises.construction.removed(&firm) { return None; }
        let (operator, payer) = self.industrial_shift_principal(plant)?;
        let state = self.administration().get(plant.district_id)?;
        if state.contested || self.enterprises.stopped.contains(&firm)
            || self.player_directs(&operator) && self.enterprises.stopped.contains(&payer)
            || self.org_registry.allocation.stopped(&operator, "production")
            || self.union_shift(&operator).is_some_and(|s| s.striking > 0)
            || self.dynamic_crises.industry_effects(self.clock.current_day() + 1).strikes(plant.district_id)
        { return None; }
        let act = state.controlling_government_org_id.as_ref()
            .and_then(|id| self.enterprises.insurance.acts.get(id)).map(|r| r.act).unwrap_or_default();
        let hours = plant.shift_hours() / act.watches(plant.shift_hours());
        if plant.salin_original_staff() {
            let funded = self.private_credit().sites.get(&plant.organization());
            let live = plant.shift_stock(None, funded);
            let limit = self.enterprises.industry_restart_limits.get(&firm).copied()
                .unwrap_or(live.shift_capacity()).min(live.shift_capacity());
            let slots = if live.shared_crew() { (live.crew_runs(limit) * posts) as usize }
                else if live.salin_expansion().is_some() { live.salin_watch(limit).0 }
                else { (posts * limit.min(live.daily_capacity)) as usize };
            return (limit > 0 && hours > 0).then_some((hours, slots));
        }
        let capacity = self.enterprises.industry_restart_limits.get(&firm).copied()
            .unwrap_or(plant.daily_capacity).min(plant.daily_capacity);
        (capacity > 0 && hours > 0).then_some((hours, (posts * capacity) as usize))
    }

    // Evidence at application time, never a production grant. A prior
    // completed shift is a fallback; an idle line needs a current order,
    // inputs for one batch and a source of working cash.
    pub(in crate::formal_bootstrap) fn industrial_recruitment(
        &self, plant: &IndustrialPlant, operator: &str, day: i64,
        crisis: &super::dynamic_crises::IndustryEffects,
    ) -> Option<(Recruitment, i64)> {
        let firm = plant.firm();
        let (center, line) = self.industrial_offer_line(plant)?;
        let scheduled = self.org_registry.allocation.target(operator, "production").scheduled(line.shift_capacity(), day);
        let limit = if line.salin_expansion().is_some() { line.shift_capacity() } else { line.daily_capacity };
        let batches = self.finance.auctions.shift_limit(&firm, day, scheduled).min(limit);
        if batches <= 0 { return None; }
        let recent = self.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0);
        let baku_arrivals = self.economic_opening.industry_still_arrivals()
            && firm == "firm:branobel" && center == crate::formal_macro::balakhany::CENTER
            && day > 1 && self.macro_economy.last_settlement_hour() / 24 == day - 1;
        let hiring_refill = (self.still_refill_receipt(&line, &center, day) || baku_arrivals)
            && self.supply_mandate(plant, operator, &center).is_none();
        let signal = self.assess_line_for_shift(&line, center, crisis, hiring_refill)?;
        let market = self.macro_economy.local.get(&signal.center)?;
        let orders = signal.ordered_batches;
        let ready = orders > 0 && batches >= signal.startup_batches && signal.can_restart && {
            let mandate = self.supply_mandate(plant, operator, &signal.center);
            let gross = line.outputs.iter().map(|(good, qty)| {
                let price = mandate.as_ref().filter(|m| m.good == *good)
                    .map_or_else(|| market.goods[good].unit_price(), |m| m.price);
                if line.original_still_batches() > 0 {
                    return price * line.output_lots(good, *qty).total(signal.startup_batches) as f64 / 1000.;
                }
                let sold = if self.macro_economy.metered_output(&line) && mandate.is_none() {
                    self.macro_economy.power_sale_batches(&line, &signal.center).min(signal.startup_batches as f64)
                } else { signal.startup_batches as f64 };
                price * *qty as f64 * sold / 1000.
            }).sum::<f64>().round() as i64;
            let materials = signal.batch_spot_cost;
            let wage = signal.batch_wages.round() as i64;
            let advance = (materials.ceil() as i64).saturating_add(wage);
            let surplus = gross - materials.round() as i64 - wage;
            // A local producer balance alone cannot back a wholesale sale.
            // Check today's free trade funds or the site's own advance. The
            // shared clearing allocation is still decided only at dispatch.
            let draw = (gross as f64).max(signal.batch_wages + surplus as f64);
            let backed = market.producer_cash >= draw
                && self.macro_economy.trade_budget(&line.polity, &self.ledger) >= surplus;
            gross > 0 && (signal.margin > 0. || mandate.is_some())
                && (surplus >= 0 || mandate.as_ref().is_some_and(|m| m.budget >= -surplus))
                && (backed || mandate.is_none() && wage > 0
                    && advance <= gross && self.ledger.operating_cash(&line.account(), &firm) >= advance)
        };
        if !ready && recent <= 0 { return None; }
        let recruiting = ready && private_distribution::hiring_bid(self.enterprises.industry_daily_stops.get(&firm), day)
            && !self.finance.auctions.state_owned(&firm)
            && !self.organization(operator).is_some_and(|o| self.public_business(o));
        let priority = if recruiting { Recruitment::HiringBid }
            else if !ready { Recruitment::PreviousShift }
            else if recent > 0 { Recruitment::RepeatOrder }
            else { Recruitment::NewOrder };
        Some((priority, batches.min(if ready { orders } else { recent })))
    }

    pub(in crate::formal_bootstrap) fn industrial_recruitment_slots(&self, plant: &IndustrialPlant, lots: i64) -> usize {
        if plant.salin_original_staff() {
            let live = plant.shift_stock(None, self.private_credit().sites.get(&plant.organization()));
            if live.shared_crew() { return (live.crew_runs(lots) * live.ordinary_posts()) as usize; }
            if live.salin_expansion().is_some() { return live.salin_watch(lots).0; }
        }
        (lots * plant.ordinary_posts()) as usize
    }

    // Build employment supply once per shift. A residence contributes to
    // itself, its owning unit and its immediate statistical subtotal. Keep
    // the census order and round only after summing each hiring pool.
    fn shift_labor(&self, boundary: GameClock) -> (ShiftLabor, AdultScopes) {
        use crate::formal_population::households::age_share;
        use rayon::prelude::*;
        let pools: Vec<_> = self.population.resident_pools().collect();
        let supply: Vec<_> = pools.into_par_iter().map(|(id, _)| {
            #[cfg(test)] crate::formal_bootstrap::step::settlement_tests::worker(4);
            let mut scopes = vec![id];
            let geography = self.population.opening_geography(id);
            let subtotal = geography.iter().rev().nth(1).map(|&(scope, _)| scope);
            for scope in self.population.parent_unit(id).into_iter().chain(subtotal) {
                if !scopes.contains(&scope) && self.population.pool_in_scope(id, scope) {
                    scopes.push(scope);
                }
            }
            let mut unknown = self.population.unclassified(id).expect("known residence");
            let mut adults = 0_u64;
            let mut fractions = Vec::new();
            for (cohort, definition, members) in self.population.cohorts_in(id) {
                let free = members.saturating_sub(self.service.cohort_serving(id, cohort))
                    .saturating_sub(self.migration_reserved_cohort(id, Some(cohort)));
                let Some(ages) = self.population.cohort_age_at(cohort, definition, boundary)
                    else { unknown += free; continue; };
                if ages.youngest >= 18 && ages.oldest.is_some_and(|max| max <= 64) {
                    adults += free;
                }
                let share = age_share(ages.youngest, ages.oldest, 18, 64);
                if share > 0. && share < 1. { fractions.push(share * free as f64); }
            }
            // Subtract before aggregation so a school cannot lend the same
            // trainee or instructor back through a larger hiring district.
            let day=boundary.current_day();
            let staff=self.population.industrial_school_claims(id,day)+self.research_post(id,day);
            let booked=staff+self.population.reserved_learners(id,day);
            (scopes, adults.saturating_sub(booked), unknown, self.migration_reserved_at(id), fractions)
        }).collect();
        let mut totals = BTreeMap::<&str, (u64, u64, u64, f64)>::new();
        let mut coverage = AdultScopes::default();
        for (scopes, adults, unknown, reserved, fractions) in supply {
            // Reuse exactly the scopes credited below, including a subtotal's
            // owning unit where the census places that subtotal inside it.
            if scopes.len() > 1 {
                coverage.0.insert(scopes[0].to_owned(), scopes[1..].iter().map(|p| (*p).to_owned()).collect());
            }
            if let [_, owner, subtotal] = scopes.as_slice() {
                if !coverage.0.contains_key(*subtotal) && self.population.pool_in_scope(subtotal, owner) {
                    coverage.0.insert((*subtotal).to_owned(), vec![(*owner).to_owned()]);
                }
            }
            for scope in scopes {
                let group = totals.entry(scope).or_default();
                group.0 += adults;
                group.1 += unknown;
                group.2 += reserved;
                // Do not round or pre-sum a pool's fractional recruits.
                for &fraction in &fractions { group.3 += fraction; }
            }
        }
        let labor = totals.into_iter().map(|(scope, (adults, unknown, reserved, recruitable))|
            (scope.to_owned(), (adults as i64, unknown.saturating_sub(reserved) as i64, recruitable.floor() as i64))
        ).collect();
        (labor, coverage)
    }

    #[cfg(test)]
    fn industrial_labor_supply(&self, pool: &str, boundary: GameClock) -> (i64, i64, i64) {
        use crate::formal_population::{households::age_share, ResidentCohort};
        let reserved_unclassified: u64 = self.population.resident_pools()
            .filter(|(resident_pool, _)| self.population.pool_in_scope(resident_pool, pool))
            .map(|(resident_pool, _)| self.migration_reserved_at(resident_pool))
            .sum();
        let Some(structure) = self.population.structure_for_inspection(Some(pool), boundary, false)
            else { return (0, 0, 0) };
        let free = |cohort: &ResidentCohort<'_>| cohort.members
            .saturating_sub(self.service.cohort_serving(cohort.unit_id, cohort.id))
            .saturating_sub(self.migration_reserved_cohort(cohort.unit_id, Some(cohort.id)));
        let coverage = structure.count_cohort_ages(18, 64, free).unwrap();
        // A source band such as 20+ contributes civilian workshop hours but
        // no definite 18–64 crew. Only its modeled adult share can be hired
        // away. Exclude full bands and keep unknown ages under the site cap.
        let recruitable = structure.cohorts.iter().filter_map(|cohort| {
            let ages = cohort.age_years?;
            let share = age_share(ages.youngest, ages.oldest, 18, 64);
            (share > 0. && share < 1.).then(|| share * free(cohort) as f64)
        }).sum::<f64>().floor() as i64;
        (coverage.definitely_in_range as i64,
            coverage.age_unknown.saturating_sub(reserved_unclassified) as i64, recruitable)
    }

    pub fn industrial_plants(&self) -> impl Iterator<Item = (&IndustrialPlant, i64)> {
        self.enterprise_opening.industry.values().chain(self.enterprises.workshops.values().map(|w| &w.plant))
            .chain(self.enterprises.construction.registered_plants()).map(|plant| {
            let plant = self.enterprises.lines.get(&plant.firm()).map_or(plant, |line| &line.plant);
            let completed = self
                .enterprises
                .industry_batches
                .as_ref()
                .and_then(|rows| rows.get(&plant.firm()))
                .copied()
                .unwrap_or(0);
            (plant, completed)
        })
    }

    /// Evidence of a currently operable installation at this exact site, not a
    /// general research, construction, manufacture or import credential. Do not
    /// read this as proof that a shift found inputs, employees, credit or a buyer.
    pub fn installed_industrial_operation(&self, firm: &str, site: &str, method: &str) -> bool {
        !self.enterprises.construction.removed(firm) && self.enterprises.lines.get(firm).is_some_and(|line| {
            line.state.key() == site && line.state.operating_id() == Some(method)
        })
    }

    /// Latest settled shift by plant firm, including sites excluded before bidding.
    pub fn stopped_plant_attributions(&self) -> &BTreeMap<String, StoppedPlantAttribution> {
        &self.enterprises.industry_daily_stops
    }

    /// Internal market detail for economic reporting. The player-facing
    /// query below also checks the current operator and the original payer.
    pub(crate) fn market_repairs(&self, center: &str) -> Option<&[crate::formal_macro::RepairPurchase]> {
        self.ensure_no_incomplete_day().ok()?;
        self.macro_economy.local.get(center)?;
        let book = self.macro_economy.repair_book(self.clock.current_day())?;
        Some(book.get(center).map(Vec::as_slice).unwrap_or_default())
    }

    /// None when no live settlement is available or management has no access.
    pub fn factory_repairs(&self, firm: &str) -> Option<Vec<&crate::formal_macro::RepairPurchase>> {
        let plant = self.funded_site_base(firm)?;
        let (operator, payer, _) = self.industrial_principal(plant)?;
        if !self.player_directs(&operator) { return None; }
        let rows = self.market_repairs(&self.credit_center(plant).ok()?)?;
        Some(rows.iter().filter(|row| row.payer == payer && matches!(&row.buyer,
            crate::formal_macro::RepairBuyer::Factory(site) if site == firm)).collect())
    }

    pub(super) fn factory_roster(&self) -> Vec<(String, String, String)> {
        let mut sites = Vec::new();
        for plant in self.enterprise_opening.industry.values()
            .chain(self.enterprises.workshops.values().map(|w| &w.plant))
            .chain(self.enterprises.construction.registered_plants()) {
            let firm = plant.firm();
            if self.enterprises.construction.removed(&firm) { continue; }
            let id = plant.organization();
            let (operator, owner) = if self.finance.private_credit.sites.contains_key(&id) {
                let Some((operator, owner, _)) = self.industrial_principal(plant) else { continue };
                (operator, owner)
            } else { (id, firm.clone()) };
            sites.push((firm, operator, owner));
        }
        sites
    }

    // Investment rows for physical coal are created only after credit_purchase
    // debits the spot shelf and settles the local seller. A loan alone, a
    // market arrival or a sibling site's payment supplies no timed delivery.
    fn basf_coal_receipts(&self, plant: &IndustrialPlant, center: &str,
        work: &crate::formal_enterprise::IndustryReceipt) -> Vec<(i64, i64)> {
        let org = plant.organization();
        let credit = &self.finance.private_credit;
        let Some(site) = credit.sites.get(&org) else { return Vec::new() };
        if site.site != "site:basf" || site.firm != "firm:basf" || site.organization != org
            || site.settlement_account != plant.account()
            || self.credit_center(plant).ok().as_deref() != Some(center) {
            return Vec::new();
        }
        let seller = format!("account:market_receipts:{}", self.macro_economy.markets()[&plant.polity].id);
        let mut loads = Vec::new();
        for order in credit.investments.values().filter(|i| i.organization == org && !i.expansion
            && i.commodity == "coal" && i.minute >= work.start_minute && i.minute < work.end_minute
            && i.amount > 0 && i.quantity_milli > 0) {
            let key = format!("private_credit:investment:{}", order.id);
            if self.ledger.payment_minute(&key) == Some(order.minute)
                && self.ledger.has_payment(&key, &site.settlement_account, &seller, order.amount, "goods", &order.id) {
                loads.push((order.minute, order.quantity_milli));
            }
        }
        loads.sort_unstable();
        loads
    }

    pub(crate) fn settle_industrial_plants(
        &mut self,
        boundary: GameClock,
        local: &mut BTreeMap<String, crate::formal_macro::LocalInputs>,
    ) -> std::io::Result<BTreeMap<String,i64>> {
        if self.economic_opening.industry_balakhany() {
            self.macro_economy.receive_balakhany(boundary.snapshot().total_minutes);
        }
        if self.economic_opening.industry_grozny_pipe() {
            self.macro_economy.receive_field_pipe(crate::formal_macro::grozny_pipe::GROZNY, boundary.snapshot().total_minutes);
        }
        if self.economic_opening.industry_campina_pipe() {
            self.macro_economy.receive_field_pipe(crate::formal_macro::grozny_pipe::CAMPINA, boundary.snapshot().total_minutes);
        }
        if self.economic_opening.industry_yuzovka_coal() {
            self.macro_economy.receive_central_charge(boundary.snapshot().total_minutes);
        }
        self.refresh_named_restock();
        self.open_local_meters(boundary.current_day(), local)?;
        let day = boundary.current_day();
        let (mut labor, coverage) = self.shift_labor(boundary);
        let mut certified:BTreeMap<_,_>=labor.keys().filter_map(|pool| {
            let workers=self.population.school_qualifications(pool)[0];
            (workers>0).then(||(pool.clone(),workers.saturating_sub(self.migration_reserved_at(pool))
                .saturating_sub(self.population.industrial_school_claims(pool,day))
                .saturating_sub(self.research_post(pool,day)) as i64))
        }).collect();
        for pool in local.values().flat_map(|row| &row.resources.combine_drivers).chain(self.yard_shifts())
            .chain(self.flight_shifts()).chain(self.air_watch_workers(true)) {
            if let Some(available) = certified.get_mut(pool) {
                reserve_shift_post(available);
            }
            for (scope,(adults,_,_)) in &mut labor {
                if self.population.pool_in_scope(pool,scope) { reserve_shift_post(adults); }
            }
        }
        for pool in self.flight_labor().chain(self.air_watch_workers(false)) {
            for (scope,(adults,_,_)) in &mut labor {
                if self.population.pool_in_scope(pool,scope) { reserve_shift_post(adults); }
            }
        }
        // 只返还该预排班实际扣下的各层岗位，不能按目录人数增补。
        let mut phone_claims=BTreeMap::<String,(Vec<String>,i64)>::new();
        for pool in self.phone_shifts(){
            let claim=phone_claims.entry(pool.clone()).or_default();
            if certified.get_mut(pool).is_some_and(reserve_shift_post) { claim.1 += 1; }
            for (scope,(adults,_,_)) in &mut labor{
                if self.population.pool_in_scope(pool,scope) && reserve_shift_post(adults) {
                    claim.0.push(scope.clone());
                }
            }
        }
        crate::formal_bootstrap::step::mark("shift_labor");
        let start = std::time::Instant::now();
        // Only a net adult can be hired for municipal work. Both industrial
        // passes start from the same roster and the same post-hire hours.
        if self.economic_opening.industry_clichy_arcs() {
            use crate::formal_macro::paris_lighting::carbon::{PARIS_POOL, WORKS_POOL};
            let jobs = [PARIS_POOL, WORKS_POOL].map(|pool| coverage.begin(&mut labor, pool));
            self.avenue_job(day, local, &mut labor)?;
            for job in jobs { job.finish(&mut labor); }
        }
        if !matches!(self.economic_opening, super::EconomicOpening::Legacy | super::EconomicOpening::BatchX) {
            self.macro_economy.begin_repairs(boundary.current_day());
        }
        let mut bids = self.macro_economy.capital_bids(&self.ledger);
        let paper=self.paper_orders()?;
        let refinery = self.economic_opening.black_sea_opening();
        let inbound = (refinery || !bids.is_empty() || !paper.is_empty()).then(|| self.inbound_book());
        let namdang_cover = inbound.as_ref().filter(|_| self.economic_opening.industry_namdang())
            .map(|book| self.namdang_cover(book));
        if !bids.is_empty() || !paper.is_empty() {
            let inbound = inbound.as_ref().unwrap();
            if !self.economic_opening.industry_repair_parts() {
                self.macro_economy.offer_machine_work(std::mem::take(&mut bids), &inbound.all);
            }
            self.macro_economy.offer_paper_work(self.clock.current_day(),paper,&inbound.all);
        }
        if self.economic_opening.industry_upkeep() {
            self.offer_upkeep_work(boundary.current_day(), &inbound.as_ref().expect("industrial inbound").all);
        }
        // Before V10 the first shift used only opening production authority.
        let measure_works = self.economic_opening.industry_works();
        let mut ordinary_works = BTreeMap::<String, i64>::new();
        let mut machine_interest = if measure_works {
            BTreeMap::new()
        } else if self.economic_opening.donbas_rail()
            || self.macro_economy.last_settlement_hour() > 0 {
            self.machine_interest_milli(None, boundary.snapshot().total_minutes, None)?
        } else { BTreeMap::new() };
        // Use the same ownership boundary as the six cash pools, including
        // government-sponsored sites and the operator after a takeover.
        let public: std::collections::BTreeSet<_> = self.organizations()
            .filter(|org| org.account.is_some() && self.public_business(org))
            .filter_map(|org| org.account.clone()).collect();
        let mut invoices = BTreeMap::new();
        // This book stays fixed through the shift. A claim on yesterday's
        // net receipts may back a private invoice only after accrued payroll.
        let mut room = self.ledger.producer_budgets(boundary.snapshot().total_minutes);
        for (id, amount) in &mut room {
            let prior = self.macro_economy.local[id].class_accounts.unwrap_or_default()
                .iter().map(|a| i128::from(a.unpaid_income.unwrap_or(a.income).ceil() as i64))
                .sum::<i128>();
            // An oversized accrued household claim blocks the discretionary
            // plant grant, rather than overflowing into spendable cash.
            *amount = (i128::from(*amount) - prior).clamp(0, i128::from(*amount)) as i64;
        }
        let mut distributions = Vec::new();
        let mut service = Vec::new();
        let shop_wear = self.economic_opening.industry_shop_wear();
        let mut shift_receipts=BTreeMap::<String,(i64,i64)>::new();
        let crisis = self.dynamic_crises.industry_effects(boundary.current_day());
        let still_charges = self.still_charges(boundary.current_day());
        self.enterprises.still_fuel.clear();
        self.enterprises.branobel_batch = None;
        self.enterprises.still_cost = None;
        let mine_orders=self.mine_hour_orders(day);
        let mut mine_relief=Vec::new();
        // Bind even idle sites before either direct or deferred production
        // sales can settle. An acquired plant uses the operator's real wallet.
        let sites = self.factory_roster();
        let wage_arrears = self.wages.unpaid_by_account();
        let mut opening = self.ledger.open_factory_day(day, sites, |a|
            wage_arrears.get(a).copied().unwrap_or_default())?;
        drop(wage_arrears);
        if self.economic_opening.industry_repair_parts() {
            let paid = &inbound.as_ref().expect("industrial inbound").all;
            self.offer_repair_parts(day, &mut bids, paid)?;
            self.macro_economy.offer_machine_work(bids, paid);
        }
        self.enterprises.industry_daily_batches.clear();
        let previous_stops = std::mem::take(&mut self.enterprises.industry_daily_stops);
        let review = private_distribution::review_due(day);
        let borrowers: std::collections::BTreeSet<_> = self.finance.private_credit.loans()
            .filter(|loan| !loan.closed).map(|loan| loan.borrower_account.clone()).collect();
        let excluded = |reason| StoppedPlantAttribution { day, reason, assessment: None };
        use crate::formal_macro::{allocate_shift_funding, ShiftBid, ShiftFunding};
        let market_budgets: BTreeMap<_, _> = self.macro_economy.markets().keys().map(|id|
            (id.clone(), self.macro_economy.trade_budget(id, &self.ledger))).collect();
        // Quote every candidate against the same morning snapshot. No
        // deductions, production records, hiring or new claims in this pass.
        let mut bids = Vec::new();
        let mut grants = BTreeMap::new();
        let mut feeders = crate::formal_macro::FeederPlan::default();
        let minute = boundary.snapshot().total_minutes;
        let mut candidates = self.industrial_candidates(minute);
        let mut receipts = Vec::<crate::formal_enterprise::IndustryReceipt>::new();
        let mut grid=self.grid_schedule(day);
        let mut balances = None;
        crate::formal_bootstrap::step::detail_since("industry.prepare", start);
        for (measuring, mut labor, mut certified) in [
            (true, labor.clone(), certified.clone()), (false, labor, certified),
        ] {
        let mut measured_still = None;
        let mut yard = None;
        let mut quoted_resources = Vec::new();
        let mut hours: BTreeMap<_, _> = local
            .iter()
            .map(|(id, node)| (id.clone(), node.hours))
            .collect();
        let mut langkat = self.langkat_crew_limits(boundary);
        let mut assam = self.assam_crew_limits(boundary);
        let mut digboi = None;
        let mut central = None;
        let mut kumazawa = None;
        // None preserves the older market-wide rule. Zero is an explicit
        // refusal until the Margherita still has its own settled run or grant.
        let mut digboi_order = self.economic_opening.industry_digboi_order().then_some(0i64);
        // Reservations remain residents at the origin until arrival. They are
        // absent from its workforce even when another pool supplies market hours.
        let mut shifts = Vec::new();
        for plant in self.enterprise_opening.industry.values()
            .chain(self.enterprises.workshops.values().map(|workshop| &workshop.plant))
            .chain(self.enterprises.construction.registered_plants()) {
            if !labor.contains_key(&plant.labor_pool) { labor.insert(plant.labor_pool.clone(), (0, 0, 0)); }
            if let Some(absence) = self.enterprises.insurance.sites.get(&plant.firm())
                .filter(|s|s.day + 1 == day) {
                let absent = coverage.begin(&mut labor, &plant.labor_pool);
                let pool = labor.get_mut(&plant.labor_pool).unwrap();
                if plant.langkat_site() || plant.assam_site() || plant.namdang_site() {
                    let langkat = if plant.assam_site() || plant.namdang_site() { &mut assam } else { &mut langkat };
                    let adults = absence.absent_next.min(langkat[0]);
                    let unknown = if plant.namdang_site() { 0 } else { (absence.absent_next - adults).min(langkat[1]) };
                    langkat[0] -= adults;
                    langkat[1] -= unknown;
                    pool.0 = (pool.0 - adults).max(0);
                    pool.1 = (pool.1 - unknown).max(0);
                } else {
                    pool.0=pool.0.saturating_sub(absence.absent_next).max(0);
                }
                absent.finish(&mut labor);
            }
            let firm = plant.firm();
            let recruiting = private_distribution::hiring_bid(previous_stops.get(&firm), day)
                && !self.enterprises.stopped.contains(&firm)
                && !self.finance.auctions.state_owned(&firm)
                && match self.finance.private_credit.sites.get(&plant.organization()) {
                    None => !public.contains(&plant.account()),
                    Some(site) => !public.contains(&site.settlement_account),
                };
            let tail = !measuring && ordinary_works.get(&firm) == Some(&0)
                && machine_interest.contains_key(&firm);
            shifts.push((plant, recruiting, tail));
        }
        // A profitable unfilled job bids first next morning. Keep the original
        // ordering on ties and consume the same pool of people and hours.
        // Electricity cannot sit on a shelf waiting for tomorrow. Dispatch
        // generators ahead of manufacturing on this settlement shift.
        // In V13 collect conditional industrial bids before quoting their
        // generators. Live dispatch always runs the generators first.
        let quote_loads = measuring && self.economic_opening.industrial_feeders();
        shifts.sort_by_key(|(p, recruiting, tail)| (*tail, (p.recipe != "thermal_power") ^ quote_loads, !*recruiting));
        self.enterprises.industry_batches.get_or_insert_with(BTreeMap::new);
        let pricing = std::time::Instant::now();
        let mut work_time = [std::time::Duration::ZERO; 4];
        for (plant, recruiting, _) in shifts {
            let start = std::time::Instant::now();
            let pool = plant.labor_pool.as_str();
            let firm = plant.firm();
            // Register stopped generators too. Absence and a zero shift are distinct.
            if !measuring && self.economic_opening.joint_industry_rules()
                && plant.outputs.contains_key("electricity_service") && !self.enterprises.construction.removed(&firm) {
                let book = self.administrative_market_book.as_ref().expect("opening market catchments");
                let domestic = &self.macro_economy.markets()[&plant.polity].id;
                let center = book.plant_market(plant, domestic).unwrap_or(domestic).to_owned();
                if let Some(meter) = self.macro_economy.local.get_mut(&center).and_then(|node| node.power.as_mut()) {
                    meter.generation_milli_mwh.entry(firm.clone()).or_default();
                }
            }
            let line = self.enterprises.lines.get(&firm);
            if line.is_some_and(|l| l.state.retrofit().is_some()) {
                if measuring { continue; }
                self.enterprises.industry_daily_stops.insert(firm, excluded(StopReason::Retrofit));
                if let Some(site) = self.finance.private_credit.sites.get_mut(&plant.organization()) {
                    site.employed = 0;
                }
                continue;
            }
            let plant = line.map_or(plant, |l| &l.plant);
            let original = plant;
            let prior = self.enterprises.industry_batches.as_ref().unwrap().get(&firm).copied().unwrap_or(0);
            let (operator, payer) = if let Some(state) = self.finance.private_credit.sites.get(&plant.organization()) {
                let Some((operator, payer, _)) = self.industrial_principal(plant) else {
                    if !measuring {
                        self.enterprises.industry_restart_limits.remove(&firm);
                        // A self-operated plant under administration is held by its
                        // own credit case, not by a separate inactive operator.
                        let reason = if state.operator == state.organization
                            && state.status == super::finance::private_credit::EnterpriseStatus::Administration {
                            StopReason::CreditSuspension
                        } else { StopReason::InactiveOperator };
                        self.enterprises.industry_daily_stops.insert(firm, excluded(reason));
                    }
                    continue;
                };
                (operator, Some(payer))
            } else { (plant.organization(), None) };
            if !measuring {self.org_registry.allocation.reviewed(&operator,"production",day);}
            // After a takeover, operating decisions belong to the current
            // operator, including decisions to restart its acquired plants.
            let operating_firm = payer.as_deref().unwrap_or(&firm);
            let player_directs = self.player_directs(&operator);
            // An AI operator's own factory can be idle while a separately
            // acquired site can work. A player-directed operator's stop is
            // still binding across its portfolio.
            let stopped = self.enterprises.stopped.contains(&firm)
                || player_directs && self.enterprises.stopped.contains(operating_firm);
            let removed = self.enterprises.construction.removed(&firm);
            if stopped && player_directs || removed || self.org_registry.allocation.stopped(&operator,"production") {
                if !measuring { self.enterprises.industry_restart_limits.remove(&firm); }
                let reason = if removed { StopReason::Removed } else { StopReason::OperatorStopped };
                if !measuring { self.enterprises.industry_daily_stops.insert(firm, excluded(reason)); }
                continue;
            }
            let book = self.administrative_market_book.as_ref().expect("opening market catchments");
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let market = book.plant_market(plant, domestic);
            if plant.requires_still_market() && market.is_none() {
                if !measuring {
                    self.enterprises.industry_restart_limits.remove(&firm);
                    self.enterprises.industry_daily_stops.insert(firm, excluded(StopReason::MissingMarket));
                    if let Some(site) = self.finance.private_credit.sites.get_mut(&plant.organization()) {
                        site.employed = 0;
                    }
                }
                continue;
            }
            let center = market.unwrap_or(domestic).to_owned();
            work_time[0] += start.elapsed();
            let start = std::time::Instant::now();
            let mandate = self.supply_mandate(plant, &operator, &center);
            if self.economic_opening.industry_namdang() && plant.district_id.index() == 4429
                && plant.recipe == "coal_mine" {
                use crate::formal_macro::assam::{CENTER, lease::FIRM};
                let authorized = plant.namdang_site() && center == CENTER && firm == FIRM
                    && operating_firm == FIRM && operator == plant.organization() && mandate.is_none()
                    && plant.shift_capacity() == 1 && self.finance.auctions.last_sale(&firm).is_none()
                    && !self.finance.auctions.state_owned(&firm) && !public.contains(&plant.account())
                    && !self.finance.auctions.active.contains_key(&operator)
                    && self.ledger.default_account(&firm).is_some_and(|a| a.account_id == plant.account())
                    && self.finance.private_credit.sites.get(&operator)
                        .is_none_or(|s| !s.original_equity_extinguished && s.peak_capacity == 1)
                    && book.resource_centers.get(&plant.district_id).is_some_and(|s| s == CENTER);
                if !authorized {
                    if !measuring {
                        self.enterprises.industry_daily_stops.insert(firm, excluded(StopReason::InactiveOperator));
                        if let Some(site) = self.finance.private_credit.sites.get_mut(&plant.organization()) {
                            site.employed = 0;
                        }
                    }
                    continue;
                }
            }
            // A funded mandate can reopen an AI stop. A player's stop, an
            // inactive operator and credit suspension still take precedence.
            let stopped = stopped && mandate.is_none();
            // A funded order can arrive between capital reviews. Allow
            // one trial batch for the active AI operator. The shift below
            // checks net margin with today's productive crew, not the nominal
            // headcount used in capital reviews. Only production reopens it.
            // The capital review checks shelf stock only. A trial may also
            // source a real missing lot at the mine today. The shift enforces
            // contest, crew, resources, margin, demand and payment before
            // extracting anything, and only a completed batch reopens it.
            let trial = stopped && !player_directs
                && !crisis.strikes(plant.district_id)
                && (plant.namdang_site() || self.economic_opening.metered_power() && plant.clichy_meter()
                    || self.industrial_opportunity(plant, &crisis).is_some_and(|s| s.gap > 0.));
            let autonomous = review && !player_directs
                && !self.enterprises.equity.contains_key(&operator)
                && !self.enterprises.industry_restart_limits.contains_key(&firm)
                && operator == plant.organization();
            let delegated = !player_directs;
            let union_shift = self.union_shift(&operator);
            let protected_bay = if mandate.is_none() && !player_directs {
                self.damaged_bay_protected_batches(&firm)
            } else { None };
            let raj_receipt = if refinery && plant.recipe == "oil_refinery"
                && !plant.is_market_opening() && self.enterprises.lines.contains_key(&firm)
                && plant.outputs.contains_key("kerosene") {
                self.raj_lamps(&self.macro_economy.local[&center], "kerosene")
            } else { None };
            let refill_receipt = raj_receipt.is_some() && mandate.is_none()
                && self.still_refill_receipt(plant, &center, day);
            let field_owner = self.field_owner(plant);
            let mut credit = self.finance.private_credit.sites.get_mut(&plant.organization());
            if let Some(state) = credit.as_ref() {
                if !matches!(state.status, super::finance::private_credit::EnterpriseStatus::Operating
                    | super::finance::private_credit::EnterpriseStatus::Acquired) {
                    if !measuring { self.enterprises.industry_daily_stops.insert(firm, excluded(StopReason::CreditSuspension)); }
                    continue;
                }
            }
            // shift_stock uses the site's account, checked against the
            // current operator's wallet above before any wages or sales.
            work_time[1] += start.elapsed();
            let start = std::time::Instant::now();
            let mut line = plant.shift_stock(self.enterprises.material_stock(&firm), credit.as_deref());
            let pipeline = if self.economic_opening.industry_grozny_pipe() && line.grozny_site() {
                Some(crate::formal_macro::grozny_pipe::GROZNY)
            } else if self.economic_opening.industry_campina_pipe() && line.campina_site() {
                Some(crate::formal_macro::grozny_pipe::CAMPINA)
            } else { None };
            let pipeline = pipeline.filter(|pipe| firm == pipe.owner && operator == line.organization()
                && self.administrative_state.get(plant.district_id).is_some_and(|d|
                    !d.contested && d.controlling_government_org_id.is_some())
                && operating_firm == firm && self.finance.auctions.last_sale(&firm).is_none()
                && !self.finance.auctions.state_owned(&firm) && !self.finance.auctions.active.contains_key(&operator)
                && !public.contains(&line.account()) && self.ledger.default_account(&firm).is_some_and(|a|a.account_id==line.account())
                && credit.as_ref().is_none_or(|s| !s.original_equity_extinguished
                    && s.disposed_materials_milli.get("crude_petroleum").copied().unwrap_or_default() == 0));
            let pipe_charge = pipeline.and_then(|pipe| {
                let tank = pipe.pipe(&self.macro_economy.local[&center])?;
                line.offer_private_tank(tank.received()).map(|(prior,kg)|(pipe,prior,kg))
            });
            let works_coke = if self.economic_opening.industry_yuzovka_coke()
                && firm == crate::formal_macro::yuzovka_coal::FIRM
                && center == crate::formal_macro::yuzovka_coal::CENTER && mandate.is_none()
                && operator == line.organization() && operating_firm == firm
                && line.account() == "account:new_russia_yuzovka" && !public.contains(&line.account())
                && self.finance.auctions.last_sale(&firm).is_none() && !self.finance.auctions.state_owned(&firm)
                && !self.finance.auctions.active.contains_key(&operator)
                && credit.as_ref().is_none_or(|s| !s.original_equity_extinguished)
                && self.ledger.default_account(&firm).is_some_and(|a|a.account_id==line.account()) {
                self.macro_economy.local[&center].yuzovka_coke.as_ref()
                    .and_then(|yard|line.offer_works_coke(yard.available()))
            } else { None };
            // Keep private tank receipts outside the opening and credit ledgers.
            // Both passes see the same supply. Only a completed shift can draw it.
            let assam_charge = if self.economic_opening.industry_assam_rail() && line.assam_site()
                && center == crate::formal_macro::assam::CENTER && operator == line.organization()
                && operating_firm == firm && self.finance.auctions.last_sale(&firm).is_none()
                && self.ledger.default_account(&firm).is_some_and(|a| a.account_id == line.account())
                && line.inputs.contains_key("crude_petroleum") {
                let kg = self.macro_economy.local[&center].assam.as_ref().unwrap().received_stock();
                line.offer_assam_tank(kg)
            } else { None };
            // Apply to this shift's working copy only. Tomorrow's capacity,
            // purchases and retrofit decisions retain the installed recipe.
            let charge = still_charges.get(&firm);
            if let Some(charge) = charge { charge.apply(&mut line); }
            let mut own_charge = None;
            let mut field_shift = None;
            if self.economic_opening.industry_balakhany() && firm == "firm:branobel"
                && (!self.economic_opening.industry_field_supply() || field_owner)
                && center == crate::formal_macro::balakhany::CENTER && operator == line.organization()
                && operating_firm == firm && line.account() == "account:branobel"
                && self.ledger.default_account(&firm).is_some_and(|a| a.account_id == line.account())
                && self.finance.auctions.last_sale(&firm).is_none() && !self.finance.auctions.active.contains_key(&operator)
                && credit.as_ref().is_none_or(|s| !s.original_equity_extinguished
                    && s.disposed_materials_milli.get("crude_petroleum").copied().unwrap_or_default() == 0)
                && !public.contains(&line.account()) && !self.finance.auctions.state_owned(&firm)
                && line.labor_pool == "administrative_region:ristat_province_67"
                && line.inputs.get("crude_petroleum").is_some_and(|n| *n > 0) {
                if let Some(pipe) = &self.macro_economy.local[&center].balakhany {
                    own_charge = line.offer_private_tank(pipe.received());
                }
                let district = crate::administrative::AdminId::from_pixel(crate::formal_macro::balakhany::FIELD).unwrap();
                let authority = self.administrative_state.get(plant.district_id)
                    .and_then(|d| d.controlling_government_org_id.as_deref());
                let permitted = authority.is_some() && self.administrative_state.get(district)
                    .is_some_and(|d| !d.contested && d.controlling_government_org_id.as_deref() == authority);
                let revised = self.economic_opening.industry_field_supply();
                let batch = line.inputs["crude_petroleum"];
                let eligible = if revised { field_owner }
                    else { charge.is_some() && line.branobel_original && line.shift_capacity() == 1 && batch == 10_000 };
                if permitted && eligible
                    && !crisis.strikes(district) && !crisis.strikes(plant.district_id)
                    && mandate.is_none() && (!stopped || trial) && union_shift.is_none_or(|u| u.striking == 0)
                    && self.macro_economy.last_settlement_hour() > 0 {
                    let act = authority.and_then(|id| self.enterprises.insurance.acts.get(id))
                        .map(|r| r.act).unwrap_or_default();
                    let opened = self.enterprises.material_stock(&firm).unwrap_or_else(|| original.initial_materials())
                        .get("crude_petroleum").copied().unwrap_or_default() + own_charge.map_or(0,|(_,kg)|kg);
                    if let Some(origin) = book.resource_centers.get(&district) {
                        let bp = crisis.wage_bp(district).max(crisis.wage_bp(plant.district_id));
                        let crew = line.workers_per_batch;
                        let left = hours[&center] - (crew * line.shift_hours()) as f64;
                        let spare = coverage.available(&labor, &line.labor_pool) - crew * act.watches(line.shift_hours());
                        let net = batch.min(10_000);
                        if let Some(q) = local.get(origin).and_then(|input| self.macro_economy.balakhany_quote(
                            input, origin != &center, minute, bp, act.watches(8), &self.ledger, opened, left, spare,
                            net as u64, batch as u64)) {
                            let public = self.macro_economy.local[&center].goods["crude_petroleum"].input_price();
                            line.balakhany_cost = crate::formal_enterprise::branobel::feed::FeedQuote::new(
                                net, q.cost, if revised { q.cart_kg } else { 0 })
                                .filter(|quote| quote.saving_milli(net,public) > 0.);
                            if line.balakhany_cost.is_some() {
                                field_shift = Some((origin.clone(),bp,act.watches(8),opened,q.cart_kg,batch,revised));
                            }
                        }
                    }
                }
            }
            // Daily batches have already been cleared. Preserve only the
            // verified single-shift substitute, never tomorrow's residue.
            if measuring && self.economic_opening.industry_field_supply() && firm == "firm:branobel" {
                measured_still = Some(line.clone());
            } else if measuring && self.economic_opening.industry_shift_fuel()
                && firm == "firm:branobel" && line.branobel_original && charge.is_some()
                && plant.inputs.contains_key("coal") && !line.inputs.contains_key("coal") {
                measured_still = Some(line.clone());
            }
            let plant = &line;
            if self.administrative_state
                    .get(plant.district_id)
                    .is_some_and(|s| s.contested)
            {
                if !measuring { self.enterprises.industry_daily_stops.insert(firm, excluded(StopReason::Contested)); }
                continue;
            }
            let pumped = plant.method.as_ref().is_some_and(|m| matches!(m.id.as_str(), "coal_mine.steam_drainage" | "coal_mine.electric"));
            let resource = plant.resource_lot();
            let remaining = hours
                .get_mut(center.as_str())
                .expect("registered industrial catchment");
            let claim = coverage.begin(&mut labor, &plant.labor_pool);
            let (adults, unclassified, recruitable) = labor.get_mut(plant.labor_pool.as_str())
                .expect("registered industrial labor pool");
            let government = self.administrative_state.get(plant.district_id)
                .and_then(|d| d.controlling_government_org_id.as_deref());
            let act = government.and_then(|g| self.enterprises.insurance.acts.get(g))
                .map(|r| r.act).unwrap_or_default();
            // An age-undocumented crew entry cannot serve as proof of adulthood.
            let local_crew = plant.langkat_site() || plant.assam_site() || plant.namdang_site();
            let langkat = if plant.assam_site() || plant.namdang_site() { &mut assam } else { &mut langkat };
            let available_adults = if local_crew { (*adults).min(langkat[0]) } else { *adults };
            let flexible = if local_crew { 0 } else { *recruitable };
            let documented = if act.certified_adults_only || plant.namdang_site() { 0 }
                else if local_crew { (*unclassified).min(langkat[1]) } else {
                (*unclassified).min(i64::from(plant.crew_from_unclassified)) };

            let inputs = local.get_mut(&center).expect("industrial market");
            let working = !plant.namdang_site() || self.economic_opening.industry_namdang()
                && self.macro_economy.last_settlement_hour() > 0
                && self.macro_economy.local[&center].short_legs.started()
                && self.macro_economy.local[&center].namdang.as_deref().is_some_and(|b| b.available(day))
                && self.macro_economy.commodity_index("coal").is_some_and(|i| inputs.resources.bind_namdang_shift(i));
            let alternative = self.macro_economy.shift_recipe(plant, &center, Some(&inputs.resources));
            let plant = alternative.as_ref().unwrap_or(plant);
            let mut capacity = self.org_registry.allocation.target(&operator,"production")
                .scheduled(plant.shift_capacity(), day);
            let mut crew = plant.workers_per_batch;
            let primary = resource.map(|(id, units)| (self.macro_economy.commodity_index(id).unwrap(), units));
            if resource.is_none() {
                let factor = (1. + inputs.technology.industry_crisis).max(0.);
                if plant.method.is_some() {
                    // An organizational disruption limits shifts, never individual PM posts.
                    capacity = (capacity as f64 * factor.min(1.)).floor() as i64;
                } else if factor > 0. {
                    crew = (crew as f64 / factor).ceil().max(1.) as i64;
                } else { capacity = 0; }
            }
            capacity = self.finance.auctions.shift_limit(&firm, day, capacity);
            let shift_hours = plant.shift_hours();
            // Grade consumes additional hours without changing registered positions.
            let nominal_hours = (shift_hours * crew) as f64;
            let mixed = plant.shared_crew() || plant.salin_expansion().is_some();
            let hours_limit = if mixed {
                plant.batches_for_posts((*remaining / shift_hours as f64).floor().max(0.) as i64, crew)
            } else { primary.map_or(*remaining / nominal_hours, |(good, units)| {
                inputs.resources.mine_batches(plant.district_id, good, units, *remaining, nominal_hours)
            }).floor() as i64 };
            // Graduates can fill a real skilled post without waiting for a wage bid.
            // They still belong to the same catchment and compete for paid hours.
            let eligible = certified.entry(plant.labor_pool.clone()).or_default();
            let skilled_slots=plant.method.as_ref().map_or(0,|m|m.labor.iter()
                .filter(|l|l.occupation_id=="skilled_worker").map(|l|i64::from(l.workers)).sum::<i64>()).clamp(0,crew);
            let watches=act.watches(shift_hours);
            // Only the ordinary share of the actual grade-adjusted hours
            // is covered. Each relief worker shares the existing piece rate.
            // Count additional residents in both bids and final hiring.
            let relief=mine_orders.get(&operator).filter(|(site,_)|*site==plant.site())
                .and_then(|&(_,n)|{
                    let (good,units)=primary?;
                    let actual=inputs.resources.mine_hours(plant.district_id,good,units,nominal_hours);
                    let cap=if act.daily_hours==0 {8} else {i64::from(act.daily_hours.min(8))};
                    let ordinary=plant.ordinary_posts();
                    let required=(actual*ordinary as f64/crew as f64/cap as f64-1e-9).ceil() as i64;
                    let extra=required-ordinary*watches;
                    (extra>0).then_some((n,extra))
                });
            let roster_crew=crew * watches+relief.map_or(0,|(_,extra)|extra);
            let skilled_slots=skilled_slots * watches;
            let classified=available_adults+documented;
            let regular=if plant.shared_crew() {
                let crews = ((classified + (*eligible).min(flexible)) / roster_crew)
                    .min(classified / (roster_crew - skilled_slots).max(1));
                plant.batches_for_posts(crews * crew, crew)
            } else if mixed {
                plant.salin_regular_batches(classified, (*eligible).min(flexible), watches)
            } else if skilled_slots==0 { classified/roster_crew } else {
                let offered=(classified+(*eligible).min(flexible))/roster_crew;
                if roster_crew>skilled_slots {offered.min(classified/(roster_crew-skilled_slots))}else{offered}
            }.min(hours_limit);
            let private = !public.contains(&plant.account()) && !self.finance.auctions.state_owned(&firm);
            let base_bp = crisis.wage_bp(plant.district_id);
            if !measuring && plant.assam_site() && self.economic_opening.industry_assam()
                && center == crate::formal_macro::assam::CENTER && !stopped && private
                && !crisis.strikes(plant.district_id) && capacity > 0 && mandate.is_none()
                && operating_firm == firm && operator == plant.organization()
                && !self.enterprises.stopped.contains(&firm)
                && self.finance.auctions.last_sale(&firm).is_none()
                && self.ledger.default_account(&firm).is_some_and(|a| a.account_id == plant.account()) {
                digboi = Some((plant.clone(), act, base_bp));
            }
            let cash = self.ledger.default_account(operating_firm)
                .filter(|b| b.account_id == plant.account()).map_or(0, |b| b.available);
            let verified_refill = (refill_receipt || self.economic_opening.industry_baku_hiring()
                && firm == "firm:branobel" && center == crate::formal_macro::balakhany::CENTER)
                && raj_receipt.is_some() && mandate.is_none() && capacity > 0
                && self.enterprises.industry_restart_limits.get(&firm).is_none_or(|&n| n > 0);
            // Morning deliveries are already on the shelf. Count outstanding
            // bookings once, and only replace verifiable local paid sales.
            // Spot turnover mixes freight purchases with local use.
            let oil_refill = if refinery && plant.recipe == "oil_refinery"
                && !plant.is_market_opening() && self.enterprises.lines.contains_key(&firm)
                && plant.outputs.contains_key("kerosene") {
                let good = "kerosene";
                let node = &self.macro_economy.local[&center];
                let sold = node.funded_household_orders(good)[0]
                    + node.settled_factory_material_milli(good).max(0) as f64 / 1000.;
                let days = self.macro_economy.target_stock_days(good).unwrap_or_default();
                let produced = node.public_flows(good).1;
                let protected = raj_receipt.as_ref().map_or_else(||
                    super::bulk_trade::available_reserve(good, node.funded_daily_orders(good), produced, days),
                    |oil| oil.reserve(days, produced)).max(node.reserve_shelf(good));
                let book = inbound.as_ref().unwrap();
                let due = book.all.get(&(center.clone(), good.into()))
                    .copied().unwrap_or_default();
                let refill = sold.min((protected - node.bulk_inventory(good) - due).max(0.));
                if verified_refill && self.macro_economy.last_settlement_hour() / 24 == day - 1 {
                    refill.max(raj_receipt.as_ref().map_or(0., |oil| oil.timely_refill(
                        book, &center, node, &line, days, sold, due, self.macro_economy.committed_output(&center, good))))
                } else { refill }
            } else { 0. };
            let hiring_refill = if verified_refill && (!stopped || refill_receipt) && oil_refill > 0. {
                self.macro_economy.oil_refill_batches(plant, &center, oil_refill)
            } else { 0 };
            // The existing stopped-site limit still caps the trial at one
            // actual batch. No wage offer or reopening follows from a quote.
            let trial = trial || stopped && refill_receipt && hiring_refill > 0
                && !player_directs && !crisis.strikes(plant.district_id);
            let offer = if private && delegated && !stopped && resource.is_none() {
                crisis.return_offer_floor(plant.district_id).and_then(|floor|
                    private_distribution::return_offer(&self.macro_economy, plant, &center, crew, base_bp, floor, cash,
                        self.enterprises.industry_restart_limits.get(&firm).copied().unwrap_or(capacity).min(capacity),
                        hiring_refill))
            } else { None };
            let wage_bp = if let Some(offer) = offer { offer }
                else if private && !stopped && !crisis.strikes(plant.district_id) {
                let capacity = self.enterprises.industry_restart_limits.get(&firm)
                    .copied().unwrap_or(capacity).min(capacity);
                private_distribution::bid(&self.macro_economy, plant, &center, crew,
                    base_bp, regular, capacity, recruiting, cash, hiring_refill)
            } else { base_bp };
            // The premium competes for the same pool and market hours.
            let labor_batches = if wage_bp > base_bp {
                if relief.is_some() { ((classified + flexible) / roster_crew).min(hours_limit) }
                else { plant.batches_for_posts((classified + flexible) / watches, crew).min(hours_limit) }
            } else { regular };
            // Review private retained earnings before the scheduling decision.
            // A missed shift is not a cancellation of prior sales. Exclude
            // player/equity decisions, troubled credit, takeovers and debt.
            if !measuring && review && private && !borrowers.contains(&plant.account()) {
                use crate::org_core::Distribution as Rule;
                let rule = self.org_registry.reporting_row(&operator).map(|r| r.charter().distribution);
                let recipient = match rule {
                    Some(Rule::Dividends) if autonomous && inputs.classes[3] > 0. => Some(Rule::Dividends),
                    Some(Rule::ProfitSharing) if operator == plant.organization() && inputs.classes[0] > 0.
                        && !self.enterprises.industry_restart_limits.contains_key(&firm) => Some(Rule::ProfitSharing),
                    _ => None,
                };
                if let Some(rule) = recipient {
                    let plan = private_distribution::Distribution::for_shift(
                        &self.macro_economy, plant, &center, crew, wage_bp, plant.shift_capacity(),
                    );
                    distributions.push((plan, rule));
                }
            }
            let mut shift = ShiftCapacity {
                batches: capacity, crew, labor_batches,
                blocked_by: (capacity <= 0).then_some(StopReason::CapacityLimit),
            };
            shift.limit(labor_batches, StopReason::InsufficientLabor);
            if !working { shift.limit(0, StopReason::ResourceLimit); }
            if let Some(limit) = self.enterprises.industry_restart_limits.get(&firm) {
                shift.limit(*limit, StopReason::CapacityLimit);
            }
            if protected_bay.is_some_and(|prior|capacity>prior) {
                shift.limit(capacity-1,StopReason::CapacityLimit);
            }
            if let Some(state) = credit.as_ref() {
                if state.status == super::finance::private_credit::EnterpriseStatus::Acquired {
                    let case = &self.finance.private_credit.cases[&state.organization];
                    // An acquisition happens after the day's production closes.
                    // Use retained workers for its first shift, then allow hiring.
                    if case.resolved_day.and_then(|day| day.checked_add(1)) == Some(boundary.current_day()) {
                        shift.labor_batches = shift.labor_batches.min(plant.batches_for_posts(case.workers_retained, crew));
                        shift.limit(shift.labor_batches, StopReason::InsufficientLabor);
                    }
                }
            }
            if let Some((good, units)) = primary {
                shift.limit(
                    (inputs.resources.shift_capacity(
                        good,
                        nominal_hours / units,
                        Some(plant.district_id), pumped,
                    ) / units)
                        .floor() as i64,
                    StopReason::ResourceLimit,
                );
            }
            if crisis.strikes(plant.district_id) && offer.is_none() {
                shift.limit(0, StopReason::Strike);
            }
            if let Some(s) = union_shift.filter(|s| s.striking > 0) {
                let limit = if mixed {
                    let workers = s.batch_limit(watches as u64).unwrap_or(0).min(i64::MAX as u64) as i64;
                    plant.batches_for_posts(workers, crew)
                } else { s.batch_limit(roster_crew as u64).unwrap_or(0).min(i64::MAX as u64) as i64 };
                shift.limit(limit, StopReason::Strike);
            }
            if stopped { shift.batches = shift.batches.min(if plant.shared_crew() { plant.salin_first_batches() } else { 1 }); }
            let mut costs = Vec::new();
            let mut ready = false;
            let first_receipt = receipts.len();
            let roster = if measuring || candidates.is_empty() || stopped || crisis.strikes(plant.district_id)
                || union_shift.is_some_and(|s| s.striking > 0) { None } else {
                candidates.remove(&plant.site()).and_then(|mut people| {
                    let hours = shift_hours / watches;
                    let pool = &plant.labor_pool;
                    people.retain(|p| p.operator == operator && p.district == plant.district_id
                        && p.end_minute == minute && p.start_minute == minute - hours * 60
                        && self.population.unit_for_person(&p.person) == Some(p.pool.as_str())
                        && (!local_crew || &p.pool == pool)
                        && self.population.pool_in_scope(&p.pool, pool));
                    // The candidate source is keyed by person, ordered by rank.
                    debug_assert!(people.windows(2).all(|p| p[0].rank <= p[1].rank));
                    (!people.is_empty() && plant.ordinary_posts() > 0 && hours > 0)
                        .then_some(crate::formal_enterprise::IndustryRoster { candidates: people, receipts: &mut receipts, hours })
                })
            };
            let funding = if measuring { ShiftFunding::Measure(&mut costs, &mut ready) }
                else { ShiftFunding::Granted(grants.get(&firm).copied().unwrap_or_default()) };
            // An independent operator can substantiate a longer rubber inquiry.
            // Never count the same wallet for an acquired or shared site.
            let rubber_cover = self.economic_opening.baku_rail() && !measuring && !stopped
                && plant.recipe == "machine_works" && plant.inputs.contains_key("natural_rubber")
                && self.enterprises.lines.contains_key(&firm)
                && operator == plant.organization() && operating_firm == firm.as_str()
                && self.finance.private_credit.operator_assets.get(&operator)
                    .is_none_or(|assets| assets.iter().all(|id| id == &operator))
                && self.ledger.default_account(&firm).is_some_and(|a| a.account_id == plant.account());
            #[cfg(test)]
            let quoted_capacity = shift.batches;
            self.macro_economy.prepare_feeder(&mut feeders, plant, &center,
                if !stopped || trial { shift.batches } else { 0 }, crew, wage_bp, &self.ledger, measuring);
            self.macro_economy.prepare_metered_power(plant, &center, inputs, crew, wage_bp,
                if !stopped || trial { shift.batches } else { 0 }, &mut self.ledger,
                boundary.snapshot().total_minutes, !measuring)?;
            let mut dispatch = None;
            let mut target = machine_interest.get(&firm).copied().unwrap_or(0);
            // Quote the staffed shift once, before choosing a seller. No grant
            // or material withdrawal follows from this provisional upper bound.
            if measuring && measure_works && !stopped && mandate.is_none()
                && plant.recipe == "machine_works" && plant.outputs.len() == 1
                && self.enterprises.lines.contains_key(&firm) && !plant.is_market_opening()
            {
                if let Some(&lot) = plant.outputs.get("machinery").filter(|&&q| q > 0) {
                    let original = if self.macro_economy.last_settlement_hour() == 0 {
                        shift.batches
                    } else { self.macro_economy.plant_commission(plant, &center, "machinery", lot) };
                    ordinary_works.insert(firm.clone(), original.max(0));
                    target = shift.batches.saturating_mul(lot);
                }
            }
            let mut still_cost = None;
            let pipe_order = pipeline.filter(|_| !measuring && !stopped && private && mandate.is_none()
                && plant.unclassified_still_batches == 1 && !crisis.strikes(plant.district_id)
                && union_shift.is_none_or(|u|u.striking == 0)
                && !self.org_registry.allocation.stopped(&operator,"consumables")
                && grants.get(&firm).is_some_and(|g|g.batches > 0))
                .map(|pipe|(pipe,self.macro_economy.pipe_before(&center)));
            let record_still = !measuring && firm == "firm:branobel" && self.economic_opening.industry_still_cost();
            let field_order = (record_still && self.economic_opening.industry_balakhany_order()
                && !stopped && prior > 0 && grants.get(&firm).is_some_and(|g|g.batches > 0)
                && field_shift.as_ref().is_some_and(|q|q.4 == 0 && q.6))
                .then(||self.macro_economy.field_order_start());
            let link=if measuring || stopped && !trial || operating_firm!=firm {None}
                else {grid.reserve(&mut self.macro_economy,&center,plant,shift.batches)};
            work_time[2] += start.elapsed();
            let start = std::time::Instant::now();
            let run = self.macro_economy.process_industrial_shift(
                plant,
                &center,
                shift,
                wage_bp,
                !stopped || trial,
                mandate.as_ref(),
                Some((inputs, remaining)),
                &mut self.ledger,
                boundary.snapshot().total_minutes,
                private.then(|| (invoices.entry(center.clone()).or_default(), base_bp, room.entry(center.clone()).or_default())),
                funding,
                roster,
                rubber_cover,
                target,
                oil_refill,
                namdang_cover,
                &mut dispatch,
                record_still.then_some((operator.as_str(), &mut still_cost)),
            );
            if !measuring {
                let batches=if let Ok(IndustrialRun::Produced(n))=&run {*n} else {0};
                let pending=invoices.get(&center).and_then(|v|v.last()).map(|i|i.reference.as_str());
                grid.finish(&mut self.macro_economy,&self.ledger,day,&center,plant,batches,link,pending);
            }
            work_time[3] += start.elapsed();
            let run=run?;
            if record_still {
                if let (Some(row),Some((prior,kg))) = (still_cost.as_mut(),own_charge) {
                    row.separate_receipts(prior,kg);
                }
                self.enterprises.still_cost = still_cost;
            }
            if let Some(record) = dispatch {
                if let Some(circuits) = self.macro_economy.local.get_mut(&center)
                    .and_then(|node| node.power.as_mut()).and_then(|meter| meter.circuits.as_mut()) {
                    circuits.generator_dispatch.insert(firm.clone(), record);
                }
            }
            if measuring {
                claim.finish(&mut labor);
                feeders.quote(&mut self.macro_economy, &firm, &costs);
                if self.economic_opening.metered_power() && plant.clichy_meter() {
                    if let Some(circuits) = self.macro_economy.local.get_mut(&center)
                        .and_then(|node| node.power.as_mut()).and_then(|meter| meter.circuits.as_mut()) {
                        circuits.contract = None;
                    }
                }
                if !costs.is_empty() {
                    grid.protect(&center,plant,costs.len());
                    if measure_works { quoted_resources.push((pool, plant.account())); }
                    bids.push(ShiftBid { firm, market: plant.polity.clone(), center,
                        recipe: plant.recipe.clone(), costs, ready, clearing: private });
                }
                continue;
            }
            let completed = match run {
                IndustrialRun::Produced(batches) => batches,
                IndustrialRun::Stopped(reason, assessment) => {
                    // The end-of-day market has already consumed orders and repriced stocks.
                    #[cfg(test)]
                    if let Some(quote) = &assessment {
                        assert_eq!(quote.center, center);
                        assert_eq!(quote.crew, crew);
                        if matches!(reason, StopReason::NoFundedDemand | StopReason::MissingMaterials
                            | StopReason::InsufficientWorkingCash) {
                            assert!(quote.replacement_margin > 0. || mandate.is_some()
                                || self.macro_economy.metered_output(plant) && reason == StopReason::NoFundedDemand);
                        }
                        if reason == StopReason::SubsidySuspended { assert!(mandate.is_some()); }
                        self.macro_economy.assert_stop_quote(plant, wage_bp, base_bp, mandate.as_ref(), quote, quoted_capacity,
                            if !stopped || trial { oil_refill } else { 0. }, namdang_cover);
                    }
                    self.enterprises.industry_daily_stops.insert(firm.clone(), StoppedPlantAttribution {
                        day, reason, assessment,
                    });
                    0
                }
            };
            if capacity > 0 && self.org_registry.allocation.pending(&operator,"production") {
                let receipts=shift_receipts.entry(operator.clone()).or_default();
                receipts.0=receipts.0.saturating_add(capacity);
                receipts.1=receipts.1.saturating_add(completed);
            }
            if stopped {
                if completed == 0 {
                    claim.finish(&mut labor);
                    continue;
                }
                self.enterprises.stopped.remove(&firm);
            }
            let worked_posts = plant.assigned_posts(completed, crew);
            if let Some((pipe,prior,kg)) = pipe_charge {
                let used = (completed * plant.inputs["crude_petroleum"] - prior).clamp(0,kg);
                pipe.slot(self.macro_economy.local.get_mut(&center).unwrap()).as_mut().unwrap().consume(&center,used);
            }
            if let Some((pipe,before)) = pipe_order.filter(|_| completed == 0) {
                let assessment = self.enterprises.industry_daily_stops.get(&firm)
                    .filter(|s|s.day == day && s.reason == StopReason::MissingMaterials)
                    .and_then(|s|s.assessment.as_ref()).filter(|a|a.center == center);
                if let (Some(a),Some(book)) = (assessment,inbound.as_ref()) {
                    let due = book.all.get(&(center.clone(),"crude_petroleum".into())).copied().unwrap_or_default();
                    let (people,posts,h) = self.macro_economy.work_field_pipe(pipe,before,a,plant,due,minute,&mut self.ledger,
                        inputs,wage_bp,act.watches(8),*remaining,*adults)?;
                    *remaining -= h;
                    *adults -= people;
                    if posts >= 40 || (shop_wear && posts > 0) {
                        service.push((center.clone(),operating_firm.to_owned(),firm.clone(),posts,operator.clone()));
                    }
                }
            }
            if !measuring && self.economic_opening.industry_kumazawa() && plant.kashiwazaki_site()
                && firm == crate::formal_macro::kumazawa::FIRM && operating_firm == firm
                && operator == plant.organization() && private && mandate.is_none()
                && government.is_some() && self.finance.auctions.last_sale(&firm).is_none()
                && !self.finance.auctions.active.contains_key(&operator)
                && credit.as_ref().is_none_or(|s| !s.original_equity_extinguished)
                && self.ledger.default_account(&firm).is_some_and(|a| a.account_id == plant.account())
            {
                let authorized = !self.org_registry.allocation.stopped(&operator, "consumables")
                    && !crisis.strikes(plant.district_id) && union_shift.is_none_or(|u| u.striking == 0)
                    && grants.get(&firm).is_some_and(|g| g.batches > 0);
                kumazawa = Some((plant.clone(), center.clone(), wage_bp, act.watches(8), authorized, completed));
            }
            // Once a confirmed order has physically entered the chamber,
            // finish it (or clear cold residue) even if outside coke arrives.
            let under_charge = self.economic_opening.industry_yuzovka_coke()
                && firm == crate::formal_macro::yuzovka_coal::FIRM
                && self.macro_economy.local[&center].yuzovka.as_ref().is_some_and(|c|c.charged());
            if self.economic_opening.industry_yuzovka_coal()
                && firm == crate::formal_macro::yuzovka_coal::FIRM
                && center == crate::formal_macro::yuzovka_coal::CENTER
                && (completed == 0 || under_charge) && !stopped && mandate.is_none() && private
                && plant.donbas_site() && plant.salin_original_staff() && plant.recipe == "blast_furnace"
                && plant.district_id.index() == 867 && government.is_some()
                && operator == plant.organization() && operating_firm == firm
                && plant.account() == "account:new_russia_yuzovka"
                && self.ledger.default_account(&firm).is_some_and(|a|a.account_id == plant.account())
                && self.finance.auctions.last_sale(&firm).is_none()
                && !self.finance.auctions.active.contains_key(&operator)
                && credit.as_ref().is_none_or(|s| !s.original_equity_extinguished)
                && !self.org_registry.allocation.stopped(&operator,"consumables")
                && !crisis.strikes(plant.district_id) && union_shift.is_none_or(|u|u.striking==0)
                && (grants.get(&firm).is_some_and(|g|g.batches>0)
                    || under_charge && capacity>0 && !self.org_registry.allocation.stopped(&operator,"production"))
                && (self.macro_economy.local[&center].yuzovka.is_none()
                    || self.economic_opening.industry_yuzovka_coke()) {
                if let Some(origin) = book.resource_centers.get(&plant.district_id) {
                    central = Some((plant.clone(),origin.clone(),wage_bp,act.watches(8),under_charge));
                }
            }
            if let Some(order) = digboi_order.as_mut().filter(|_|digboi.is_some() && plant.assam_site()) {
                let oil = "crude_petroleum";
                let batch = plant.inputs.get(oil).copied().unwrap_or_default();
                // Only completed work earns replacement, or one actual funded
                // restart lot blocked on crude. A forecast cannot open a well.
                let runs = if completed > 0 { completed } else {
                    i64::from(grants.get(&firm).is_some_and(|g|g.batches > 0)
                        && self.enterprises.industry_daily_stops.get(&firm)
                            .filter(|s|s.day == day && s.reason == StopReason::MissingMaterials)
                            .and_then(|s|s.assessment.as_ref()).is_some_and(|a|
                                a.center == center && a.commissioned_batches.is_some_and(|n|n > 0)
                                && a.replacement_margin > 0. && a.rounded_surplus >= 0
                                && a.labor_batches > 0 && a.available_cash.is_some_and(|cash|cash >= a.required_cash)
                                && matches!(a.missing_materials.as_slice(), [m] if m.good == oil && m.required_milli == batch)))
                };
                // The received tank is charged below and re-read after any
                // unloading. Offset only opening and credit stock here.
                let paid = assam_charge.map_or_else(||plant.remaining_material_milli(oil), |(prior,_)|prior);
                let balance = (paid - batch.saturating_mul(completed)).max(0);
                *order = batch.saturating_mul(runs).saturating_sub(balance).max(0);
            }
            if let Some((prior,kg)) = own_charge {
                let used = (completed * plant.inputs.get("crude_petroleum").copied().unwrap_or_default() - prior).clamp(0,kg);
                self.macro_economy.local.get_mut(&center).unwrap().balakhany.as_mut().unwrap().consume(used);
            }
            if let Some((prior,kg)) = works_coke {
                let used = (completed * plant.inputs["coke"] - prior).clamp(0,kg);
                self.macro_economy.local.get_mut(&center).unwrap().yuzovka_coke.as_mut().unwrap().issue(minute,used);
            }
            if let Some((prior,kg)) = assam_charge {
                let used = (completed * plant.inputs["crude_petroleum"] - prior).clamp(0,kg);
                self.macro_economy.local.get_mut(&center).unwrap().assam.as_mut().unwrap().charge_still(used);
            }
            if completed > 0 && mandate.is_none() && self.macro_economy.clichy_dispatch(plant, &center) {
                let line = self.macro_economy.local.get_mut(&center)
                    .and_then(|node| node.power.as_mut()).and_then(|p| p.circuits.as_mut())
                    .and_then(|c| c.contract.as_mut())
                    .ok_or_else(|| crate::formal_save::invalid("missing Clichy dispatch contract"))?;
                let original = plant.salin_first_batches();
                if self.economic_opening.industry_clichy_crew() && completed > original {
                    line.original_batches = Some(original);
                }
                let runs = line.original_batches.map_or(1, |old| 1 + completed - old);
                if worked_posts != 9 * runs || completed > line.batches || line.direct_batches.replace(completed).is_some() {
                    return Err(crate::formal_save::invalid("invalid Clichy shift allocation"));
                }
            } else if completed > 0 && self.economic_opening.industry_clichy_refit()
                && plant.clichy_meter() && !plant.shared_crew() {
                let line = self.macro_economy.local.get_mut(&center)
                    .and_then(|node| node.power.as_mut()).and_then(|p| p.circuits.as_mut())
                    .and_then(|c| c.contract.as_mut())
                    .ok_or_else(|| crate::formal_save::invalid("missing Clichy replacement meter"))?;
                let lot = plant.outputs["electricity_service"] as u64;
                if line.refit_batches.replace((completed, lot)).is_some() {
                    return Err(crate::formal_save::invalid("duplicate Clichy replacement shift"));
                }
            }
            let prepaid_used = if completed > 0 {
                let mut empty = BTreeMap::new();
                let stock = if original.initial_materials().is_empty() { &mut empty } else {
                    self.enterprises.industry_materials_milli.get_or_insert_with(BTreeMap::new)
                        .entry(firm.clone()).or_insert_with(|| original.initial_materials().clone())
                };
                let offset = self.macro_economy.clichy_cement_offset(plant, &center).min(completed);
                let mut prepaid = credit.as_deref_mut().map(|s| &mut s.prepaid_materials_milli);
                if offset == 0 || !plant.inputs.contains_key("cement") {
                    plant.withdraw_prepaid(completed, stock, prepaid)
                } else {
                    let mut first = plant.clone();
                    first.inputs.remove("cement");
                    let mut used = first.withdraw_prepaid(offset, stock, prepaid.as_deref_mut());
                    for (id, qty) in plant.withdraw_prepaid(completed - offset, stock, prepaid) {
                        *used.entry(id).or_default() += qty;
                    }
                    used
                }
            } else { BTreeMap::new() };
            if record_still {
                if let Some(row) = self.enterprises.still_cost.as_mut() {
                    row.credit_stock_used.clone_from(&prepaid_used);
                }
            }
            if let Some(state) = credit {
                state.employed = worked_posts;
                if completed > 0 { state.staffed_positions = state.employed; }
                if completed > 0 {
                    if plant.half_rubber {
                        let issued = prepaid_used.get("natural_rubber").copied().unwrap_or(0);
                        let remaining = 2 * issued + i64::from(state.rubber_offcut) - completed;
                        if remaining > 1 { return Err(crate::formal_save::invalid("excess rubber issue")); }
                        state.rubber_offcut = remaining == 1;
                    }
                    self.finance.private_credit.production.push(super::finance::private_credit::Production {
                        day: boundary.current_day(), organization: original.organization(), batches: completed,
                        prepaid_used, workers: worked_posts, rubber_offcut: state.rubber_offcut,
                    });
                }
            }
            if completed > 0 {
                if mandate.is_some() { self.enterprises.stopped.remove(&firm); }
                if let Some(limit) = self.enterprises.industry_restart_limits.get_mut(&firm) {
                    // Grow only from an actually completed recovery shift. Normal
                    // operating factories have no restart limit.
                    *limit = (*limit).max(completed.saturating_add(1));
                    if *limit >= plant.shift_capacity() {
                        self.enterprises.industry_restart_limits.remove(&firm);
                    }
                }
                record_completed_shift(&mut self.enterprises.industry_daily_batches,
                    &mut self.enterprises.industry_staffed_positions, &firm, completed, worked_posts);
                if let Some(charge) = charge.filter(|_| completed == 1) {
                    self.enterprises.still_fuel.insert(firm.clone(), charge.receipt(plant));
                }
                if plant.branobel_original {
                    let retained = self.enterprises.still_fuel.get(&firm).map_or(0, |s| s.retained_kg);
                    self.enterprises.branobel_batch = crate::formal_enterprise::branobel::OriginalBatch::closed(completed, retained);
                }
                let named = &receipts[first_receipt..];
                let watch_minutes = (shift_hours / watches) * 60;
                if named.iter().any(|r| r.end_minute != minute || r.start_minute != minute - watch_minutes
                    || r.actual_minutes != watch_minutes) {
                    return Err(crate::formal_save::invalid("工业完班工时与实际轮班不符"));
                }
                let named_hours = named.iter().map(|r| r.actual_minutes).sum::<i64>() as f64 / 60.;
                if self.economic_opening.industry_works() && firm == "firm:basf" && plant.recipe == "chemical_works"
                    && self.credit_center(plant).ok().as_deref() == Some(center.as_str()) {
                    // One physical issue per watch, regardless of how many names appear on it.
                    yard = Some((plant.clone(), center.clone(), completed, watches, wage_bp, named.first().cloned(),
                        !self.org_registry.allocation.stopped(&operator, "consumables")));
                }
                let mut worked = if mixed { (worked_posts * shift_hours) as f64 }
                    else { completed as f64 * nominal_hours };
                if let Some((good, units)) = primary {
                    let (taken, cost) = inputs.resources.extract_staffed_shift(
                        good,
                        completed as f64 * units,
                        nominal_hours / units,
                        plant.district_id,
                        *remaining, pumped, named_hours,
                    );
                    if inputs.resources.is_mineral(good) { worked = cost; }
                    if inputs.resources.is_mineral(good) && taken + 1e-8 < completed as f64 * units {
                        return Err(crate::formal_save::invalid("industrial extraction below committed lot"));
                    }
                }
                let assigned = worked_posts;
                // Routine shop supplies are distinct from the major overhaul:
                // a shift of 40 workers wears 1 kg of steel fittings; 350
                // worker-shifts wear 3.5 kg (one milli-unit) of machine parts.
                // Quantize down, never charge for an unworked shift.
                if assigned >= 40 || (shop_wear && assigned > 0) {
                    let book = &self.org_registry.allocation;
                    if !book.stopped(&operator,"consumables") {
                        service.push((center.clone(), operating_firm.to_owned(),firm.clone(),assigned,operator.clone()));
                    }
                }
                let injured = self.enterprises.insurance.sites.entry(firm.clone()).or_default()
                    .record(day, assigned, shift_hours, act);
                if let Some(g) = government.filter(|_| act.accident_cover && injured > 0) {
                    let f=self.enterprises.insurance.funds.entry(center.clone()).or_default().entry(g.into()).or_default();
                    f.injured=f.injured.checked_add(injured).ok_or_else(|| crate::formal_save::invalid("工伤登记数超限。"))?;
                }
                // Named residents are excluded from both shift_labor and
                // local_economic_inputs. Charge only the remaining positions.
                if let Some((n,extra))=relief {mine_relief.push((n,completed*extra));}
                let assigned = worked_posts * watches + relief.map_or(0, |(_, extra)| completed * extra)
                    - named.len() as i64;
                let classified = assigned.min(available_adults);
                let registered = (assigned - classified).min(documented);
                if local_crew {
                    langkat[0] -= classified;
                    langkat[1] -= registered;
                }
                *remaining -= worked - named_hours;
                *adults -= classified;
                *unclassified -= registered;
                let recruited=assigned - classified - registered;
                *recruitable -= recruited;
                *eligible=eligible.saturating_sub(recruited).max(0);
                if let Some((origin,bp,turns,opened,cart,batch,revised)) = field_shift.filter(|&(_,_,_,_,_,_,v50)| (completed == 1 || v50 && completed > 0) && self.enterprises.still_cost.as_ref()
                    .is_some_and(|r| r.commission_batches.is_some_and(|n| n > 0))) {
                    let left = (plant.remaining_material_milli("crude_petroleum") - batch.saturating_mul(completed)).max(0);
                    let net = if revised && cart == 0 {
                        crate::formal_enterprise::branobel::feed::order_kg(batch,left,0,0).unwrap_or(0)
                    } else { batch.min(10_000) };
                    // Re-read the mineral account after direct purchases.
                    if let Some(input) = local.get_mut(&origin).filter(|_| cart > 0 || left < batch) {
                        let mut empty = 0;
                        let opening = self.enterprises.industry_materials_milli.as_mut()
                            .and_then(|s|s.get_mut(&firm)).and_then(|s|s.get_mut("crude_petroleum")).unwrap_or(&mut empty);
                        let (posts,h) = if let Some(q) = self.macro_economy.balakhany_quote(
                            input,origin != center,minute,bp,turns,&self.ledger,opened,*remaining,*adults,
                            net as u64,batch as u64)
                            .filter(|q| q.cart_kg == cart && crate::formal_enterprise::branobel::feed::FeedQuote::new(
                                net, q.cost, if revised { cart } else { 0 }).is_some_and(|quote|
                                (net < batch.min(10_000) || Some(quote) == plant.balakhany_cost)
                                && quote.saving_milli(net,self.macro_economy.local[&center].goods["crude_petroleum"].input_price()) > 0.)) {
                            self.macro_economy.work_balakhany(minute,&mut self.ledger,q,input,opening,None)?
                        } else { (0,0.) };
                        *remaining -= h;
                        *adults -= posts;
                        if posts > 0 && !self.org_registry.allocation.stopped(&operator,"consumables") {
                            if let Some(item) = service.iter_mut().find(|item| item.2 == firm) {
                                item.3 += posts;
                            }
                        }
                    }
                }
                self.enterprises.industry_batches.as_mut().unwrap().insert(firm, prior + completed);
            } else if let (Some(start),Some((origin,bp,turns,_,_,_,_))) = (field_order,field_shift) {
                let assessment = self.enterprises.industry_daily_stops.get(&firm)
                    .filter(|s|s.day == day && s.reason == StopReason::MissingMaterials)
                    .and_then(|s|s.assessment.as_ref());
                if let (Some(a),Some(input),Some(book)) = (assessment,local.get_mut(&origin),inbound.as_ref()) {
                    let due = book.all.get(&(center.clone(),"crude_petroleum".into())).copied().unwrap_or_default();
                    let (posts,h) = self.macro_economy.restart_field(start,a,plant,original,wage_bp,due,minute,
                        &mut self.ledger,input,origin != center,bp,turns,*remaining,*adults)?;
                    *remaining -= h;
                    *adults -= posts;
                    if posts > 0 && !self.org_registry.allocation.stopped(&operator,"consumables") {
                        service.push((center.clone(),operating_firm.to_owned(),firm.clone(),posts,operator.clone()));
                    }
                }
            }
            claim.finish(&mut labor);
        }
            for (stage, time) in ["industry.operator", "industry.mandates", "industry.crew", "industry.process"].into_iter().zip(work_time) {
                crate::formal_bootstrap::step::detail_elapsed(stage, time);
            }
            if measuring {
                if measure_works {
                    let mut measured = BTreeMap::new();
                    // Both passes preserve the recruiting order among factories.
                    // Generators quote last but run first. Protect later ordinary
                    // shifts before selecting a mixed workshop for extra batches.
                    let mut centers = std::collections::BTreeSet::new();
                    let mut pools = std::collections::BTreeSet::new();
                    let mut accounts = std::collections::BTreeSet::new();
                    for (bid, (pool, account)) in bids.iter().zip(quoted_resources).rev() {
                        if bid.recipe == "thermal_power" { continue; }
                        let local = if bid.clearing { room.get(&bid.center).copied().unwrap_or(0) } else { 0 };
                        let cash = local.max(market_budgets.get(&bid.market).copied().unwrap_or(0));
                        let payable = |&q: &i64| q >= 0 && q <= cash;
                        let ordinary = ordinary_works.get(&bid.firm).copied();
                        let base = ordinary.unwrap_or(bid.costs.len() as i64);
                        let mixed = base > 0 && self.macro_economy.last_settlement_hour() > 0;
                        if ordinary.is_some() && !(mixed && (centers.contains(bid.center.as_str())
                            || pools.contains(pool) || accounts.contains(&account))) {
                            if let Some(i) = bid.costs.iter().rposition(payable) {
                                measured.insert(bid.firm.clone(), (if bid.ready { i as i64 + 1 } else { 1 }, bid.ready));
                            }
                        }
                        if bid.costs.iter().take(base as usize).any(payable) {
                            centers.insert(bid.center.as_str());
                            pools.insert(pool);
                            accounts.insert(account);
                        }
                    }
                    machine_interest = self.machine_interest_milli(Some(&measured), minute, measured_still)?;
                    for bid in &mut bids {
                        let Some(&base) = ordinary_works.get(&bid.firm) else { continue };
                        let target = machine_interest.get(&bid.firm).map_or(0, |&q| {
                            let lot = self.enterprises.lines[&bid.firm].plant.outputs["machinery"];
                            q / lot
                        });
                        bid.costs.truncate(base.max(target) as usize);
                    }
                }
                grants = allocate_shift_funding(std::mem::take(&mut bids), market_budgets.clone(), room.clone(),
                    &mut feeders, &ordinary_works);
                feeders.publish(&mut self.macro_economy, &grants);
            } else if let Some((plant, center, batches, watches, wage_bp, work, authorized)) = yard {
                // Only labour left after every ordinary plant and its direct suppliers.
                let available = hours.get_mut(&center).expect("settled BASF market");
                let claim = coverage.begin(&mut labor, &plant.labor_pool);
                let adults = &mut labor.get_mut(&plant.labor_pool).expect("settled BASF workforce").0;
                let loads = work.as_ref().map_or_else(Vec::new, |r| self.basf_coal_receipts(&plant, &center, r));
                self.macro_economy.settle_basf_lighting(&mut self.ledger, minute, &plant, &center,
                    batches, watches, wage_bp, work.as_ref(), &loads, authorized, available, adults)?;
                claim.finish(&mut labor);
            }
            if !measuring && self.economic_opening.industry_field_supply() {
                let claim = coverage.begin(&mut labor, crate::formal_enterprise::branobel::works::POOL);
                if let Some((origin, pool, q, signed)) = self.reopening_field_order(boundary,local,&hours,&labor) {
                    let center = crate::formal_macro::balakhany::CENTER;
                    let (posts,worked) = self.macro_economy.work_balakhany(minute,&mut self.ledger,
                        q, local.get_mut(&origin).unwrap(),&mut 0,Some(signed))?;
                    *hours.get_mut(center).unwrap() -= worked;
                    labor.get_mut(&pool).unwrap().0 -= posts;
                    if posts > 0 && !self.org_registry.allocation.stopped("organization:branobel","consumables") {
                        service.push((center.into(),"firm:branobel".into(),"firm:branobel".into(),
                            posts,"organization:branobel".into()));
                    }
                }
                claim.finish(&mut labor);
            }
            if let Some((plant, act, bp)) = digboi {
                let claim = coverage.begin(&mut labor, &plant.labor_pool);
                let center = crate::formal_macro::assam::CENTER;
                let due = inbound.as_ref().unwrap().all.get(&(center.into(), "crude_petroleum".into()))
                    .copied().unwrap_or_default();
                let handling = self.macro_economy.assam_working(&mut self.transport, &mut self.ledger, minute, &plant,
                    local.get_mut(center).unwrap(), hours.get_mut(center).unwrap(),
                    labor.get_mut(&plant.labor_pool).unwrap(), &mut assam, act.certified_adults_only, bp)?;
                let posts = handling + self.macro_economy.settle_assam_well(&mut self.ledger, minute, &plant,
                    local.get_mut(center).unwrap(), hours.get_mut(center).unwrap(),
                    labor.get_mut(&plant.labor_pool).unwrap(), assam, act.watches(8),
                    act.certified_adults_only, bp, due, digboi_order)?;
                claim.finish(&mut labor);
                if posts > 0 && !self.org_registry.allocation.stopped(&plant.organization(), "consumables") {
                    if let Some(item) = service.iter_mut().find(|item| item.2 == plant.firm()) {
                        item.3 += posts;
                    } else {
                        service.push((center.into(), plant.firm(), plant.firm(), posts, plant.organization()));
                    }
                }
            }
            if let Some((plant,origin,bp,watches,under_charge)) = central {
                let center = crate::formal_macro::yuzovka_coal::CENTER;
                let coke = inbound.as_ref().map(|incoming|incoming.all.get(&(center.into(),"coke".into()))
                    .copied().unwrap_or_default());
                let order = self.enterprises.industry_daily_stops.get(&plant.firm())
                    .filter(|s|s.day==day && s.reason==StopReason::MissingMaterials)
                    .and_then(|s|s.assessment.as_ref()).filter(|a|coke.is_some_and(|due|
                        self.macro_economy.central_order(&plant,a,&self.ledger,due,&self.transport)));
                if let Some(resource) = local.get_mut(&origin).filter(|_|order.is_some() || under_charge) {
                    let protected = order.map_or(0,|a|a.required_cash.ceil().max(0.) as i64);
                    let repeat=self.economic_opening.industry_yuzovka_heat();
                    let plan=order.filter(|_|repeat).map(|a|
                        self.macro_economy.chamber_need(&plant,a,coke.unwrap()));
                    let claim = coverage.begin(&mut labor, &plant.labor_pool);
                    let posts = if self.economic_opening.industry_yuzovka_coke()
                        && self.macro_economy.local[center].yuzovka.is_some() {
                        let weather = self.district_crop_day(plant.district_id,boundary.current_day());
                        let tending=self.macro_economy.work_chamber(minute,&mut self.ledger,bp,watches,
                            hours.get_mut(center).unwrap(),&mut labor.get_mut(&plant.labor_pool).unwrap().0,
                            protected,weather,repeat,plan)?;
                        if let Some(next)=plan.and_then(|p|self.macro_economy.follow_order(minute,p)) {
                            tending+self.macro_economy.work_central_shaft(resource,origin!=center,minute,
                                &mut self.ledger,bp,watches,hours.get_mut(center).unwrap(),
                                &mut labor.get_mut(&plant.labor_pool).unwrap().0,protected,Some(next))?
                        } else {tending}
                    } else {
                        self.macro_economy.work_central_shaft(resource,origin != center,minute,
                            &mut self.ledger,bp,watches,hours.get_mut(center).unwrap(),
                            &mut labor.get_mut(&plant.labor_pool).unwrap().0,protected,plan)?
                    };
                    claim.finish(&mut labor);
                    if posts > 0 {
                        if let Some(item) = service.iter_mut().find(|item| item.2 == plant.firm()) {
                            item.3 += posts;
                        } else if posts >= 40 || shop_wear {
                            service.push((center.into(),plant.firm(),plant.firm(),posts,plant.organization()));
                        }
                    }
                }
            }
            if !measuring && self.economic_opening.industry_kumazawa() {
                self.macro_economy.kumazawa_inquiry = kumazawa.and_then(|(plant, center, bp, watches, authorized, completed)| {
                    let origin = self.administrative_market_book.as_ref()?.resource_centers.get(&plant.district_id)?;
                    let due = inbound.as_ref()?.all.get(&(center.clone(), "crude_petroleum".into()))
                        .copied().unwrap_or_default();
                    let stop = self.enterprises.industry_daily_stops.get(&plant.firm()).filter(|s| s.day == day);
                    let adults = coverage.available(&labor, &plant.labor_pool);
                    let available = hours.get(origin)?.min(*hours.get(&center)?);
                    Some(self.macro_economy.kumazawa_request(&plant, day, origin, &center, stop, due,
                        local.get(origin)?, bp, watches, adults, available, authorized, completed, &self.ledger))
                });
            }
            if !measuring && self.enterprise_opening.black_town.is_some() {
                let center = crate::formal_macro::balakhany::CENTER;
                let pool = crate::formal_enterprise::branobel::works::POOL;
                self.enterprises.black_town_free = labor.get(pool).zip(hours.get(center))
                    .map(|(_,available)|(day,coverage.available(&labor, pool).max(0),available.max(0.).floor() as i64));
            }
            if !measuring && self.economic_opening.industry_halles() {
                let claim = coverage.begin(&mut labor, crate::formal_macro::paris_lighting::carbon::PARIS_POOL);
                self.halles_day_watch(day, local, &mut hours, &mut labor, &crisis)?;
                claim.finish(&mut labor);
            }
            if !measuring {
                balances = Some((labor, certified, hours));
            }
            crate::formal_bootstrap::step::detail_since(if measuring { "industry.meters" } else { "industry.work" }, pricing);
        }
        crate::formal_bootstrap::step::mark("industrial_shifts");
        self.macro_economy.settle_producer_payouts(
            &mut self.ledger, boundary.snapshot().total_minutes, invoices, local,
        )?;
        let (mut labor, mut certified, mut hours) = balances.expect("settled industrial shift");
        self.release_training_hours(boundary, local, &mut labor, &mut certified, &mut hours);
        self.retain_shift_balances(local, labor, certified, hours, phone_claims);
        self.settle_grid(day,grid,local)?;
        self.mark_mine_hours(day,mine_relief);
        for (org,(capacity,completed)) in shift_receipts {
            self.org_registry.allocation.observe(&org,"production",day,capacity,completed,"批");
        }
        crate::formal_bootstrap::step::mark("settle_producer_payouts");
        let minute = boundary.snapshot().total_minutes;
        let mut quotes = BTreeMap::new();
        let service: Vec<_> = service.into_iter().filter_map(|(center, operator, firm, worked, org)| {
            let (worked, [steel, mut parts], prior) = if shop_wear {
                if self.org_registry.allocation.stopped(&org, "consumables") { return None; }
                // Rebuild the count from this day's completed line and paid
                // ancillary shifts. The staffing table also holds idle sites.
                let primary = if self.enterprises.industry_daily_batches.contains_key(&firm) {
                    *self.enterprises.industry_staffed_positions.get(&firm)?
                } else { 0 };
                let extra = if operator == firm {
                    self.funded_site_base(&firm).filter(|p| p.organization() == org)
                        .map_or(0, |p| self.paid_shop_posts(p, &center, minute))
                } else { 0 };
                let total = primary.checked_add(extra)?;
                let account = self.ledger.default_account(&operator)?.account_id.to_owned();
                let (previous, fractions) = self.ledger.accrue_shop_work(&account, &firm, &org, day, total)?;
                let (due, [s, m]) = self.org_registry.allocation.site_shop_lots(&org, total, previous, fractions);
                if due == [0, 0] { return None; }
                if let Some(week) = opening.get_mut(&account) {
                    let base = self.macro_economy.factory_service_budget_quote(&center,
                        &[("steel", s), ("machinery", m)]).unwrap_or(0);
                    week.shop_base(&firm, base);
                }
                (total, due, Some(previous % 350))
            } else { (worked, self.org_registry.allocation.shop_lots(&org, worked), None) };
            if self.clock.current_date().year>=1929 && operator==firm {
                self.technology_v2.spares.issue(&firm,&org,day,&mut parts);
            }
            Some((center, operator, firm, worked, org, [("steel", steel), ("machinery", parts)], prior))
        }).collect();
        for (center, _, firm, _, _, lots, _) in &service {
            let bill = self.macro_economy.factory_service_budget_quote(center,lots);
            if let Some(cost) = bill { quotes.insert(firm.clone(), cost); }
        }
        if opening.is_empty() {
            self.ledger.plan_factory_week(opening, &quotes, &BTreeMap::new())?;
        } else {
            let overhauls = self.factory_overhauls();
            let book = &self.org_registry.allocation;
            let stops = &self.enterprises.industry_daily_stops;
            // A prior shift's consumables forecast cannot reopen a stopped
            // plant. A separate funded repair of idle equipment is allowed.
            let supplies = |operator: &str, firm: &str| !book.stopped(operator, "consumables")
                && !book.stopped(operator, "production")
                && !stops.get(firm).is_some_and(|s| matches!(s.reason,
                    StopReason::OperatorStopped | StopReason::Removed | StopReason::Contested
                    | StopReason::InactiveOperator | StopReason::CreditSuspension | StopReason::Retrofit));
            let split = weekly_factory_split(book);
            self.ledger.plan_factory_week_with(opening, &quotes, &overhauls, supplies, Some(&split))?;
        }
        #[cfg(test)]
        let trace = std::env::var_os("WWO_FACTORY_TRACE").is_some();
        let mut maintenance_grants = BTreeMap::new();
        let mut supply_receipts=BTreeMap::<String,(i64,i64)>::new();
        for (center, operator, firm, _worked, org, mut lots, prior) in service {
            #[cfg(test)]
            let before = trace.then(|| self.ledger.factory_trace(&operator, &firm, minute));
            let bill = quotes.get(&firm).copied().unwrap_or(0);
            let due = self.due_maintenance_bill(&firm,&org,&center);
            let cash = self.ledger.default_account(&operator)
                .map_or(0,|a| self.ledger.factory_limit(a.account_id,&firm,minute));
            use crate::formal_bootstrap::allocation::Claim;
            let mut grants = self.org_registry.allocation.split(&org,cash,
                &[Claim::new("consumables",bill),Claim::new("upkeep",due)]);
            self.apportion_shop_steel(&org,&firm,&center,&mut lots[0].1,&mut grants);
            if due>0 { maintenance_grants.insert(firm.clone(),grants[1]); }
            let reference = format!("facility-service:{firm}:{day}");
            let paid = self.macro_economy.allocated_factory_consumables(&mut self.ledger, &center, &operator,
                &firm, &reference, minute, &lots,grants[0])?;
            if self.economic_opening.industry_repair_parts() {
                self.macro_economy.note_shop_parts(&reference, &org, _worked, lots[1].1, prior);
            }
            if bill>0 && (due>0 || self.org_registry.allocation.pending(&org,"consumables")) {
                let receipts=supply_receipts.entry(org).or_default();
                receipts.0=receipts.0.saturating_add(bill);
                receipts.1=receipts.1.saturating_add(paid);
            }
            #[cfg(test)]
            if let Some([balance,reserved,wages,grant,own,limit]) = before {
                let bill = quotes.get(&firm).copied().unwrap_or(-1);
                eprintln!("FACTORY {day} {firm} {_worked} {bill} {balance} {reserved} {wages} {grant} {own} {limit} {paid}");
            }
        }
        for (org,(bill,paid)) in supply_receipts {
            self.org_registry.allocation.observe(&org,"consumables",day,bill,paid,"分");
        }
        for (payment, rule) in distributions {
            let arrears = i64::try_from(self.wages.unpaid_for(&payment.account)).unwrap_or(i64::MAX);
            payment.settle_under(&mut self.ledger, boundary.snapshot().total_minutes, rule, arrears)?;
        }
        self.macro_economy.price_workshop_shortages();
        self.finish_industrial_attendance(minute, &receipts)?;
        crate::formal_bootstrap::step::mark("price_workshop_shortages");
        Ok(maintenance_grants)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_bootstrap::bulk_trade::tests::three_continent_bootstrap,
        formal_enterprise::{EnterpriseOpening, Workshop},
        formal_population::{CohortBirthYears, CohortDefinition, CohortId, CohortProvenance},
    };
    use std::sync::Arc;

    #[test]
    fn shared_adult_supply_istanbul_and_empire_in_either_order() {
        const CITY: &str = "ottoman_1897_istanbul";
        const EMPIRE: &str = "ottoman_empire";
        let world = three_continent_bootstrap().create("german_empire").unwrap();
        let (_, coverage) = world.shift_labor(world.clock());
        // D244: both cotton plantations saw the same 42 classified adults.
        let opening = ShiftLabor::from([
            (CITY.to_owned(), (42, 12, 352_071)),
            (EMPIRE.to_owned(), (42, 10_137_498, 6_269_705)),
        ]);
        for (first, second) in [(CITY, EMPIRE), (EMPIRE, CITY)] {
            let mut labor = opening.clone();
            let claim = coverage.begin(&mut labor, first);
            assert_eq!(labor[first].0, 42);
            labor.get_mut(first).unwrap().0 -= 42;
            claim.finish(&mut labor);
            let next = coverage.begin(&mut labor, second);
            assert_eq!(labor[second].0, 0);
            next.finish(&mut labor);
            assert_eq!(labor[EMPIRE].0, 0);
            for pool in [CITY, EMPIRE] {
                assert_eq!((labor[pool].1, labor[pool].2), (opening[pool].1, opening[pool].2));
            }
        }
    }

    #[test]
    fn shared_adult_supply_subtotal_limits_only_the_covered_jobs() {
        let coverage = AdultScopes(BTreeMap::from([
            ("a".into(), vec!["unit".into(), "district".into()]),
            ("b".into(), vec!["unit".into(), "district".into()]),
            ("c".into(), vec!["unit".into()]),
            ("district".into(), vec!["unit".into()]),
        ]));
        let mut labor = ShiftLabor::from([
            ("unit".into(), (14, 0, 0)), ("district".into(), (10, 0, 0)),
            ("a".into(), (6, 0, 0)), ("b".into(), (4, 0, 0)),
            ("c".into(), (4, 0, 0)), ("other".into(), (12, 0, 0)),
        ]);
        // A reservation already withheld from all three levels.
        for pool in ["a", "district", "unit"] {
            assert!(reserve_shift_post(&mut labor.get_mut(pool).unwrap().0));
        }
        let district = coverage.begin(&mut labor, "district");
        labor.get_mut("district").unwrap().0 -= 6;
        district.finish(&mut labor);
        assert_eq!(coverage.available(&labor, "a"), 3);
        assert_eq!(coverage.available(&labor, "b"), 3);
        // A quote or named post alone takes no anonymous adult.
        coverage.begin(&mut labor, "a").finish(&mut labor);
        assert_eq!((labor["a"].0, labor["district"].0, labor["unit"].0), (5, 3, 7));
        let job = coverage.begin(&mut labor, "b");
        labor.get_mut("b").unwrap().0 -= 2;
        labor.get_mut("b").unwrap().0 -= 1; // supplementary post
        job.finish(&mut labor);
        assert_eq!(coverage.available(&labor, "a"), 0);
        assert_eq!(coverage.available(&labor, "c"), 4);
        assert_eq!((labor["district"].0, labor["unit"].0, labor["other"].0), (0, 4, 12));
    }

    fn hiring_mills(world: &mut InitialWorld) -> Vec<String> {
        let local = world.local_economic_inputs(&BTreeMap::new());
        let (labor, _) = world.shift_labor(world.clock());
        let mut candidates = Vec::new();
        for (plant, _) in world.industrial_plants() {
            if plant.recipe != "flour_mill" || plant.outputs.get("flour").copied().unwrap_or(0) <= 0
                || plant.inputs.is_empty() || world.industrial_watch(plant).is_none()
                || world.industrial_shift_principal(plant) != Some((plant.organization(), plant.firm()))
                || world.finance.auctions.state_owned(&plant.firm())
                || world.organization(&plant.organization()).is_some_and(|o| world.public_business(o))
            { continue; }
            let center = world.credit_center(plant).unwrap();
            let crew = plant.workers_per_batch;
            let (adults, unknown, recruitable) = labor[&plant.labor_pool];
            let regular = adults + unknown.min(i64::from(plant.crew_from_unclassified));
            if regular + recruitable < crew || local[&center].hours < (plant.shift_hours() * crew) as f64 { continue; }
            // A one-lot bid must be able to pay a whole extra centime at the 5% cap.
            let wage = |bp| world.macro_economy.industrial_wage_bill(plant, &center, crew, bp).round();
            if wage(10_500) <= wage(10_000) { continue; }
            candidates.push((regular >= crew, regular, plant.firm(), plant.polity.clone(), center));
        }
        candidates.sort();
        let mut mills = Vec::new();
        let mut polities = std::collections::BTreeSet::new();
        let mut centers = std::collections::BTreeSet::new();
        for (_, _, firm, polity, center) in candidates {
            if polities.contains(&polity) || centers.contains(&center) { continue; }
            println!("hiring mill={firm} polity={polity} center={center}");
            polities.insert(polity);
            centers.insert(center);
            mills.push(firm);
            if mills.len() == 2 { break; }
        }
        assert_eq!(mills.len(), 2, "need two independent opening flour mills: {mills:?}");
        mills
    }

    // Local inputs require no carriage. Each mill has a paid order and
    // materials for a shift. Only the first day's hours are unavailable.
    fn hiring_fixture(world: &mut InitialWorld) {
        let mut opening = EnterpriseOpening::default();
        let before = world.ledger.cash_conservation();
        for firm in &hiring_mills(world) {
            let plant = world.enterprise_opening.industry[firm].clone();
            let line = world.enterprises.lines.get(firm).map_or(&plant, |l| &l.plant);
            let center = world.credit_center(&plant).unwrap();
            let batches = 1;
            for (good, units) in &line.inputs {
                world.macro_economy.set_test_local_inventory(&center, good, (units * batches) as f64 / 1000.);
            }
            let good = "flour";
            let lot = line.outputs[good];
            let quantity = lot as f64 * batches as f64 / 1000.;
            world.macro_economy.set_test_local_inventory(&center, good, 0.);
            let price = 2_000.;
            let bill = (quantity * price).ceil() as i64;
            world.prepay_test_order(firm, &center, good, bill);
            let minute = world.clock.snapshot().total_minutes;
            assert_eq!(world.ledger.payment(&format!("fixture:advance:{firm}:{minute}")).unwrap().amount, bill);
            let node = world.macro_economy.local.get_mut(&center).unwrap();
            node.goods.get_mut(good).unwrap().set_price(price);
            node.set_test_factory_order(good, quantity);
            assert!(world.macro_economy.commission_batches(&center, good, lot) > 0, "{firm}");
            let payer = world.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
                .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
            world.ledger.transfer(&format!("fixture:payroll:{firm}"), &payer,
                &plant.account(), bill, 0, "goods", firm).unwrap();
            opening.industry.insert(firm.clone(), plant);
        }
        world.enterprise_opening = Arc::new(opening);
        assert_eq!(world.ledger.cash_conservation(), before);
    }

    fn settle_hiring_day(world: &mut InitialWorld, day: i64) {
        world.clock.advance_minutes(crate::formal_clock::MINUTES_PER_DAY).unwrap();
        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        for (plant, _) in world.industrial_plants() {
            let center = world.credit_center(plant).unwrap();
            let available = &mut inputs.get_mut(&center).unwrap().hours;
            if day == 1 {
                *available = 0.;
            } else {
                assert!(*available >= (plant.shift_hours() * plant.workers_per_batch) as f64);
            }
        }
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
    }

    fn vacancies(world: &InitialWorld) -> BTreeMap<String, (String, i64)> {
        let (indexed, _) = world.shift_labor(world.clock());
        let mut vacancies = BTreeMap::new();
        for (plant, _) in world.industrial_plants() {
            let Some(stop) = world.stopped_plant_attributions().get(&plant.firm()) else { continue };
            if stop.reason != StopReason::InsufficientLabor { continue; }
            let q = stop.assessment.as_ref().unwrap();
            let (adults, unknown, recruitable) = world.industrial_labor_supply(&plant.labor_pool, world.clock());
            assert_eq!(indexed[&plant.labor_pool], (adults, unknown, recruitable));
            let economy = &world.macro_economy;
            let quote = |cash| private_distribution::bid(economy, plant, &q.center, q.crew,
                10_000, 0, plant.daily_capacity, true, cash, 0);
            let balance = world.ledger.default_account(&plant.firm()).unwrap().available;
            let bid = quote(balance);
            assert_eq!(quote(0), 10_000);
            let funded = plant.outputs.keys().any(|g| economy.commissioning_shortfall(&q.center, g) > 0.);
            if !funded { assert_eq!(bid, 10_000); }
            println!("vacancy={} crew={} adults={adults} unknown={unknown} recruitable={recruitable} funded={funded} bid={bid}",
                plant.firm(), q.crew);
            vacancies.insert(plant.firm(), (q.center.clone(), balance));
        }
        vacancies
    }

    fn paid_hires(world: &InitialWorld, vacancies: &BTreeMap<String, (String, i64)>) -> std::collections::BTreeSet<String> {
        let minute = 2 * crate::formal_clock::MINUTES_PER_DAY;
        let mut hired = std::collections::BTreeSet::new();
        for (plant, _) in world.industrial_plants() {
            let firm = plant.firm();
            let id = format!("private-wage:{}:{minute}", plant.site());
            let Some(payment) = world.ledger.payment(&id) else { continue };
            assert!(world.enterprises.industry_daily_batches[&firm] > 0);
            let invoice = world.ledger.payment(&plant.production_payment_reference(minute)).unwrap();
            assert!((1..=invoice.amount).contains(&payment.amount));
            let Some((center, balance)) = vacancies.get(&firm) else { continue };
            assert!(*balance >= payment.amount);
            assert!(world.ledger.has_payment(&id, &plant.account(),
                &format!("account:cohort:producers:{center}:0"), payment.amount, "wage", &plant.site()));
            hired.insert(plant.polity.clone());
        }
        println!("day=2 vacancies={} resumed_with_paid_premium={hired:?}", vacancies.len());
        hired
    }

    #[test]
    #[ignore = "natural opening observation, no guaranteed employers"]
    fn observe_small_cohort_hiring() {
        use crate::formal_bootstrap::{WorldBootstrap, MINUTES_PER_DAY};
        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let vacancies = vacancies(&world);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        paid_hires(&world, &vacancies);
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }

    #[test]
    fn small_cohort_hiring_premiums_require_funded_profitable_shifts() {
        use crate::formal_bootstrap::WorldBootstrap;
        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        hiring_fixture(&mut world);
        settle_hiring_day(&mut world, 1);
        let vacancies = vacancies(&world);
        for firm in world.enterprise_opening.industry.keys() {
            assert!(vacancies.contains_key(firm), "{firm}: {:?}", world.stopped_plant_attributions().get(firm));
            assert!(private_distribution::hiring_bid(world.stopped_plant_attributions().get(firm), 2));
            let plant = &world.enterprise_opening.industry[firm];
            let crisis = world.dynamic_crises.industry_effects(2);
            assert!(!world.enterprises.industry_daily_batches.contains_key(firm));
            let offer = world.industrial_recruitment(plant, &plant.organization(), 2, &crisis);
            assert!(matches!(offer, Some((Recruitment::HiringBid, lots)) if lots > 0), "{firm}: {offer:?}");
        }
        settle_hiring_day(&mut world, 2);
        let hired = paid_hires(&world, &vacancies);
        assert!(hired.len() > 1);
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(cash, authorized);
    }

    #[test]
    fn stopped_plant_attribution_thirty_daily_settlements() {
        use crate::formal_bootstrap::{WorldBootstrap, MINUTES_PER_DAY};
        use StopReason::*;

        let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let mut counts = [0_u64; 19];
        let mut observed = [0_u64; 5];
        let mut cloth_sales = 0;
        let mut cloth_batches = 0;
        let mut shifts = 0;
        let mut batches = 0;
        let mut output_milli = 0;
        let mut retail_milli = 0;
        let mut material_milli = 0;
        let mut dispatched_milli = 0_i64;
        let mut paid_freight_batches = 0;
        let mut stopped_firms = std::collections::BTreeSet::new();
        for day in 1..=30 {
            let before: BTreeMap<_, _> = world.industrial_plants()
                .map(|(plant, batches)| (plant.firm(), batches)).collect();
            world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            let (cash, budget) = world.ledger.cash_conservation();
            assert_eq!(cash, budget, "day {day}");
            let (retail, materials) = world.macro_economy.settled_trade_milli();
            retail_milli += retail;
            material_milli += materials;
            // Only new bookings, including short trips already delivered.
            let economy = &world.macro_economy;
            let mut fares = BTreeMap::<String, i64>::new();
            for shipment in economy.shipments().iter().chain(economy.last_arrivals()) {
                if shipment.dispatch_hour != world.clock().current_hour() { continue; }
                dispatched_milli += (shipment.units * 1000.).round() as i64;
                let Some(c) = shipment.carriage.as_ref().filter(|c| !c.held) else { continue };
                let buyer = format!("account:market_receipts:{}", economy.markets()[&shipment.destination].id);
                assert!(world.ledger.has_payment(&format!("carriage:{}", c.reservation), &buyer,
                    crate::formal_ledger::TRANSPORT_ACCOUNT, c.fare_centimes, "freight", &shipment.id));
                *fares.entry(economy.receiving_market(shipment)).or_default() += c.fare_centimes;
            }
            // This opening has no household or material purchases of carriage.
            // Check zero-order centers too, so prior days' voyages cannot recur.
            for (center, node) in &economy.local {
                let paid = fares.get(center).copied().unwrap_or_default();
                let (turnover, _) = economy.commissioned_orders(center, "freight_service");
                assert_eq!(turnover, paid as f64 / node.goods["freight_service"].unit_price(),
                    "{center} day {day}");
            }
            let stops = world.stopped_plant_attributions();
            let produced = &world.enterprises.industry_daily_batches;
            assert_eq!(stops.len() + produced.len(), before.len());
            let (sold, pending) = economy.settled_good_milli("cotton_cloth");
            cloth_sales += sold;
            let mills = world.industrial_plants().filter(|(p, _)| p.outputs.contains_key("cotton_cloth"));
            let daily_cloth = mills.map(|(p, _)| produced.get(&p.firm()).copied().unwrap_or_default()).sum::<i64>();
            cloth_batches += daily_cloth;
            let losses = stops.values().filter(|s| s.reason == NegativeMargin).count();
            println!("day={day} operating={}/{} loss={losses} mill_batches={daily_cloth} cloth_sold_milli={sold} pending_milli={pending}", produced.len(), before.len());
            shifts += before.len();
            for (plant, total) in world.industrial_plants() {
                let firm = plant.firm();
                let Some(prior) = before.get(&firm) else { continue };
                let delta = total - prior;
                batches += delta;
                output_milli += delta * plant.outputs.values().sum::<i64>();
                if day > 1 && plant.outputs.contains_key("freight_service") {
                    paid_freight_batches += delta;
                }
                assert_eq!(delta, produced.get(&firm).copied().unwrap_or_default());
                assert_eq!(stops.contains_key(&firm), delta == 0, "{firm} day {day}");
                let Some(stop) = stops.get(&firm) else { continue };
                stopped_firms.insert(firm.clone());
                assert_eq!(stop.day, day);
                let index = match stop.reason {
                    NoFundedDemand => 0, MissingMaterials => 1, NegativeMargin => 2,
                    InsufficientWorkingCash => 3, InsufficientLabor => 4, OperatorStopped => 5,
                    ZeroMargin => 6, NegativeRoundedSurplus => 7, InactiveOperator => 8,
                    Removed => 9, CreditSuspension => 10, Contested => 11, CapacityLimit => 12,
                    ResourceLimit => 13, Strike => 14, MissingMarket => 15,
                    SubsidySuspended => 16, InsufficientBacking => 17, Retrofit => 18,
                };
                counts[index] += 1;
                let Some(q) = &stop.assessment else {
                    assert!(matches!(stop.reason, InactiveOperator | Removed | CreditSuspension |
                        Contested | OperatorStopped | MissingMarket | Retrofit));
                    continue;
                };
                let shortfalls = [
                    q.commissioned_batches == Some(0), !q.missing_materials.is_empty(),
                    q.replacement_margin < 0., q.available_cash.is_some_and(|cash| cash < q.required_cash),
                    q.labor_batches <= 0,
                ];
                for (sum, short) in observed.iter_mut().zip(shortfalls) {
                    *sum += u64::from(short);
                }
                if index < shortfalls.len() {
                    assert!(shortfalls[index], "{firm} day {day}: {stop:?}");
                }
                if matches!(stop.reason, NoFundedDemand | MissingMaterials | InsufficientWorkingCash) {
                    assert!(q.labor_batches > 0);
                }
                if matches!(stop.reason, MissingMaterials | InsufficientWorkingCash) {
                    assert_ne!(q.commissioned_batches, Some(0));
                }
                if stop.reason == InsufficientBacking {
                    assert!(q.available_cash.is_some_and(|cash| cash >= q.required_cash));
                    assert_ne!(q.commissioned_batches, Some(0));
                    assert!(q.labor_batches > 0);
                }
                if stop.reason == ZeroMargin { assert_eq!(q.replacement_margin, 0.); }
                if stop.reason == NegativeRoundedSurplus { assert!(q.rounded_surplus < 0); }
            }
        }
        assert!(!stopped_firms.is_empty());
        assert!(paid_freight_batches > 0);
        let stops = counts.iter().sum::<u64>();
        let (cash, budget) = world.ledger.cash_conservation();
        println!("30 {shifts} {} {stops} {cash} {budget} {}", stopped_firms.len(), cash - budget);
        println!("cloth_sales_milli={cloth_sales} cloth_batches={cloth_batches}");
        println!("primary={counts:?}");
        println!("{} {} {} {} {}", observed[0], observed[1], observed[2], observed[3], observed[4]);
        println!("batches={batches} output_milli={output_milli} paid_freight_batches={paid_freight_batches}");
        println!("retail_milli={retail_milli} material_milli={material_milli} dispatched_milli={dispatched_milli}");

        let mut saved = serde_json::to_value(&world.enterprises).unwrap();
        let restored: crate::formal_enterprise::Enterprises = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(restored.industry_daily_stops, *world.stopped_plant_attributions());
        saved.as_object_mut().unwrap().remove("industry_daily_stops");
        let legacy: crate::formal_enterprise::Enterprises = serde_json::from_value(saved).unwrap();
        assert!(legacy.industry_daily_stops.is_empty());
    }

    fn shared_market_migration_excludes_factory_crew(known_age: Option<bool>, workshop: bool) {
        let bootstrap = three_continent_bootstrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        let source = world.residence_unit_at("place:washington").unwrap().to_owned();
        let destination = world.residence_unit_at("place:new_york").unwrap().to_owned();
        let center = world.stock_center("united_states_1900", "place:new_york");

        // Pool A has exactly one anonymous worker. Pool B remains populated
        // and supplies the shared market's hours while A's workers are travelling.
        let cohorts: Vec<_> = world.population.cohorts_in(&source)
            .map(|(id, _, members)| (id.clone(), members)).collect();
        for (id, members) in cohorts {
            world.population.record_cohort_deaths(&source, &id, members, 0).unwrap();
        }
        let unclassified = world.population.unclassified(&source).unwrap();
        if unclassified > 0 {
            world.population.record_anonymous_deaths(&source, unclassified, 0).unwrap();
        }
        let donor = world.population.resident_pools()
            .find(|(pool, _)| *pool != source && *pool != destination
                && world.population.unclassified(pool).is_some_and(|n| n >= 1))
            .unwrap().0.to_owned();
        world.population.transfer_unmanaged(&donor, &source, 1, 0, 0).unwrap();
        let cohort = known_age.map(|known| {
            let id = CohortId::new("fixture:industrial_labor", "one_worker").unwrap();
            world.population.alloc_cohort(&source, id.clone(), CohortDefinition {
                provenance: CohortProvenance::Fixture,
                sex: None,
                birth_years: known.then_some(CohortBirthYears { earliest: 1870, latest: 1870 }),
            }, 1, 0).unwrap();
            id
        });
        let book = world.administrative_market_book.as_mut().unwrap();
        book.pool_markets.insert(source.clone(), center.clone());
        book.pool_markets.insert(destination.clone(), center.clone());

        let district = world.administrative_opening.places["place:new_york"];
        let mut plant = if workshop {
            IndustrialPlant::workshop_plant(1, "Migration labor fixture", "united_states_1900",
                world.administrative_opening.region_id(district).unwrap(), district, &source, "oil_refinery").unwrap()
        } else {
            world.industrial_plants().find(|(plant, _)| plant.recipe == "oil_refinery").unwrap().0.clone()
        };
        plant.polity = "united_states_1900".into();
        plant.district_id = district;
        plant.labor_pool = source.clone();
        plant.workers_per_batch = 1;
        plant.daily_capacity = 1;
        plant.crew_from_unclassified = 1;
        let firm = plant.firm();
        let market = world.macro_economy.local.get_mut(&center).unwrap();
        market.producer_cash = 1_000_000_000.;
        for good in plant.inputs.keys() {
            let stock = market.goods.get_mut(good).unwrap();
            stock.inventory = 1_000_000.;
            stock.set_price(1.);
        }
        for good in plant.outputs.keys() {
            let stock = market.goods.get_mut(good).unwrap();
            stock.inventory = 0.;
            stock.demanded = 1_000.;
            stock.set_price(10_000.);
        }
        let mut opening = EnterpriseOpening::default();
        if workshop {
            world.ledger.open_firm(&firm, &plant.account(), 0).unwrap();
            world.enterprises.workshops.insert(firm.clone(), Workshop {
                action_id: 1, founder: world.player.clone(), place: "place:new_york".into(),
                founded_minute: 0, capital: 0, plant,
            });
        } else {
            // Settlement staffs the installed line, so it must use the same
            // one-worker pool as the opening fixture.
            world.enterprises.lines.get_mut(&firm).unwrap().plant = plant.clone();
            opening.industry.insert(firm.clone(), plant);
        }
        world.enterprise_opening = Arc::new(opening);
        world.enterprises.industry_batches = None;
        world.enterprises.stopped.remove(&firm);

        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        assert!(inputs[&center].hours > 8.);
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
        assert_eq!(world.enterprises.industry_batches.as_ref().unwrap()[&firm], 1,
            "the funded plant must complete one batch before departure");
        world.fund_test_migration(&source,&destination,1);
        if let Some(cohort) = cohort {
            world.dispatch_cohort_migration(&source, &destination, &cohort, 1, 0).unwrap();
        } else {
            world.dispatch_background_migration(&source, &destination, 1, 0).unwrap();
        }
        world.clock.advance_minutes(1).unwrap();
        assert!(world.background_migration(&source).unwrap().arrival_minute > 1);
        let mut inputs = world.local_economic_inputs(&BTreeMap::new());
        assert!(inputs[&center].hours > 8., "pool B still supplies the market");
        assert_eq!(world.industrial_labor_supply(&source, world.clock()), (0, 0, 0));
        world.settle_industrial_plants(world.clock(), &mut inputs).unwrap();
        assert_eq!(world.enterprises.industry_batches.as_ref().unwrap()[&firm], 1,
            "zero additional batches: A cannot borrow B's hours to employ its departed crew");
    }

    #[test]
    fn factory_excludes_migrating_adults_in_a_shared_market() {
        shared_market_migration_excludes_factory_crew(Some(true), false);
    }

    #[test]
    fn factory_excludes_migrating_unknown_age_cohorts_in_a_shared_market() {
        shared_market_migration_excludes_factory_crew(Some(false), false);
    }

    #[test]
    fn factory_excludes_migrating_unclassified_crew_in_a_shared_market() {
        shared_market_migration_excludes_factory_crew(None, false);
    }

    #[test]
    fn runtime_workshop_initializes_its_own_pool_and_excludes_migrating_workers() {
        shared_market_migration_excludes_factory_crew(Some(true), true);
    }

    #[test]
    fn acquired_sites_share_weekly_cash_by_operator_priority_and_charter() {
        use crate::formal_bootstrap::{allocation::{AllocationChange, Priority}, WorldBootstrap, MINUTES_PER_DAY};
        let mut b = WorldBootstrap::load().unwrap();
        let investor = "person:formal_generated_country_fra_0001";
        *b.residents.get_mut(investor).unwrap() = 1_000_000;
        let mut w = b.create("german_empire").unwrap();
        w.refresh_administrative_markets();
        let peer = w.enterprise_opening.industry["firm:fried_krupp"].clone();
        let buyer = w.enterprise_opening.industry["firm:carnegie_steel"].clone();
        let org = buyer.organization();
        let account = buyer.account();
        let from = w.ledger.default_account(investor).unwrap().account_id.to_owned();
        w.ledger.transfer("fixture:acquisition-capital", &from, &account, 500_000, 0,
            "capital_equipment", &org).unwrap();
        w.enterprises.stopped.remove(&buyer.firm());
        assert_eq!(w.industrial_shift_principal(&peer), Some((peer.organization(),peer.firm())));
        w.register_financed_plant(&peer.organization(), &peer);
        crate::formal_bootstrap::finance::credit_tests::legacy_administration(&mut w, &peer.organization());
        assert!(w.industrial_shift_principal(&peer).is_none());
        w.acquire_insolvent_enterprise(&peer.organization(), &org).unwrap();
        assert_eq!(w.industrial_shift_principal(&peer), Some((org.clone(),buyer.firm())));
        let roster = w.factory_roster();
        assert!(roster.contains(&(peer.firm(), org.clone(), buyer.firm())));
        let available = w.ledger.default_account(&buyer.firm()).unwrap().available;
        // Leave 80 after both the outside reservation and accrued wages.
        w.ledger.reserve("fixture:other", &account, available - 100).unwrap();
        let supplies = BTreeMap::from([(buyer.firm(), 20)]);
        let repairs = BTreeMap::from([(peer.firm(), 80)]);
        w.apply_player_allocation(&org, AllocationChange::Share("upkeep".into(), Some(3))).unwrap();
        for (day, tier, expected) in [
            (1, Priority::First, [0, 80]),
            (8, Priority::Normal, [20, 60]),
            (15, Priority::Secondary, [80, 0]),
        ] {
            w.apply_player_allocation(&org, AllocationChange::Priority("upkeep".into(), tier)).unwrap();
            let split = weekly_factory_split(&w.org_registry.allocation);
            let opening = w.ledger.open_factory_day(day, roster.clone(), |a| if a == account { 20 } else { 0 }).unwrap();
            w.ledger.plan_factory_week_with(opening, &supplies, &repairs, |_, _| true, Some(&split)).unwrap();
            assert_eq!([buyer.firm(), peer.firm()].map(|firm|
                w.ledger.factory_limit(&account, &firm, day * MINUTES_PER_DAY)), expected);
            assert_eq!(w.ledger.default_account(&buyer.firm()).unwrap().available, 20);
            assert_eq!(w.ledger.factory_limit(&peer.account(), &peer.firm(), day * MINUTES_PER_DAY), 0);
        }
        let (cash, issued) = w.ledger.cash_conservation();
        assert_eq!(cash, issued);
    }

    #[test]
    fn acquired_factory_retains_six_batches_and_their_pm_crews_after_restore() {
        use crate::formal_bootstrap::{WorldBootstrap, MINUTES_PER_DAY};
        use crate::formal_bootstrap::finance::private_credit::{EnterpriseStatus, LoanOrder, LoanPurpose};
        const FIRM: &str = "firm:fried_krupp";
        const BORROWER: &str = "organization:fried_krupp";
        const BUYER: &str = "organization:carnegie_steel";
        const BANK: &str = "organization:civic_us_morgan";
        const INVESTOR: &str = "person:formal_generated_country_fra_0001";

        let mut bootstrap = WorldBootstrap::load().unwrap();
        let plant = Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap().industry.get_mut(FIRM).unwrap();
        plant.daily_capacity = 10;
        *bootstrap.residents.get_mut(INVESTOR).unwrap() = 1_000_000;
        let mut world = bootstrap.create("german_empire").unwrap();
        let plant = world.enterprise_opening.industry[FIRM].clone();
        let center = world.credit_center(&plant).unwrap();
        world.enterprises.stopped.extend(world.enterprise_opening.industry.keys().filter(|id| id.as_str() != FIRM).cloned());
        let fund_orders = |world: &mut InitialWorld| {
            // A statistical producer pool no longer authorizes a cash payment.
            // Back this standing order once per day from a real household.
            let minute = world.clock.snapshot().total_minutes;
            let ticket = format!("fixture:advance:{FIRM}:{minute}");
            if world.ledger.payment(&ticket).is_none() {
                world.prepay_test_order(FIRM, &center, "steel", 1_000_000);
            }
            assert_eq!(world.ledger.payment(&ticket).unwrap().amount, 1_000_000);
            let local = world.macro_economy.local.get_mut(&center).unwrap();
            assert!(local.producer_cash >= 1_000_000., "the existing wholesale pool funds all ten batches");
            for good in plant.inputs.keys() {
                local.goods.get_mut(good).unwrap().set_price(1.);
            }
            for good in plant.outputs.keys() {
                let row = local.goods.get_mut(good).unwrap();
                row.set_price(10_000.);
                row.demanded = 1_000_000.;
                local.set_test_factory_order(good, 1_000_000.);
            }
        };
        fund_orders(&mut world);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.enterprises.industry_daily_batches[FIRM], 10);
        assert_eq!(world.enterprises.industry_staffed_positions[FIRM], 12_000);

        crate::formal_bootstrap::finance::credit_tests::subscribe_opening_bank(
            &mut world, "retained_workers_capital", BANK, INVESTOR, 20_000,
        );
        world.request_enterprise_loan(LoanOrder {
            id: "retained_workers_loan".into(), lender: BANK.into(), borrower: BORROWER.into(),
            principal: 1_000, annual_rate_bp: 1_000, period_days: 1, periods: 2,
            purpose: LoanPurpose::Expansion,
        }).unwrap();
        let investor_account = world.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
        let cash = world.ledger.default_account(FIRM).unwrap().available;
        world.ledger.transfer("retained_workers_spent", &plant.account(), &investor_account, cash,
            MINUTES_PER_DAY, "goods", BORROWER).unwrap();
        world.enterprises.stopped.insert(FIRM.into());
        for day in [2, 3, 4] {
            world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            assert_eq!(world.clock.current_day(), day);
            assert_eq!(world.private_credit().loans["retained_workers_loan"].first_overdue_day, Some(2));
            if day < 4 {
                assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Operating);
            }
        }
        // The six-batch operator contract is specific to pre-auction saves.
        crate::formal_bootstrap::finance::credit_tests::legacy_administration(&mut world, BORROWER);
        assert_eq!(world.private_credit().sites[BORROWER].status, EnterpriseStatus::Administration);
        assert_eq!(world.private_credit().cases[BORROWER].opened_day, 4);
        assert_eq!(world.private_credit().cases[BORROWER].workers_at_filing, 12_000);
        fund_orders(&mut world);
        let buyer_account = world.ledger.default_account("firm:carnegie_steel").unwrap().account_id.to_owned();
        world.ledger.transfer("retained_workers_acquirer_funds", &investor_account, &buyer_account, 200_000,
            4 * MINUTES_PER_DAY, "capital_equipment", BUYER).unwrap();
        world.enterprises.stopped.remove("firm:carnegie_steel");
        world.acquire_insolvent_enterprise(BORROWER, BUYER).unwrap();
        world.enterprises.stopped.remove(FIRM);
        assert_eq!(world.private_credit().sites[BORROWER].daily_capacity, 7);
        assert_eq!(world.private_credit().cases[BORROWER].workers_retained, 7_200);
        assert_eq!(world.private_credit().cases[BORROWER].workers_released, 4_800);
        world.validate_private_credit().unwrap();
        let saved = world.snapshot();
        let mut restored = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        for candidate in [&mut world, &mut restored] {
            fund_orders(candidate);
            candidate.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            assert_eq!(candidate.enterprises.industry_daily_batches[FIRM], 6);
            assert_eq!(candidate.enterprises.industry_staffed_positions[FIRM], 7_200);
            assert_eq!(candidate.private_credit().sites[BORROWER].employed, 7_200);
            assert_eq!(candidate.private_credit().sites[BORROWER].staffed_positions, 7_200);
            let production = candidate.private_credit().production.iter().find(|row| row.organization == BORROWER && row.day == 5).unwrap();
            assert_eq!((production.batches, production.workers), (6, 7_200));
            candidate.validate_private_credit().unwrap();
            bootstrap.restore_native(serde_json::from_value(candidate.snapshot()).unwrap()).unwrap();
        }
        // Retained crew and installed machines differ after the funded sale.
        // The old owner cannot order a new line on the operator's account.
        restored.macro_economy.set_test_local_inventory(&center,"machinery",2.);
        restored.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("machinery").unwrap().set_price(100.);
        let before=restored.ledger.default_account("firm:carnegie_steel").unwrap().cash;
        assert!(restored.expand_with_retained_earnings("old_owner",BORROWER).is_err());
        restored.expand_at_operated_site("new_owner",BUYER,BORROWER).unwrap();
        let amount=restored.private_credit().investments["new_owner"].amount;
        assert_eq!(restored.ledger.default_account("firm:carnegie_steel").unwrap().cash,before-amount);
        let loaded=bootstrap.restore_native(serde_json::from_value(restored.snapshot()).unwrap()).unwrap();
        let site=&loaded.private_credit().sites[BORROWER];
        assert_eq!((site.daily_capacity,site.peak_capacity),(8,11));
        assert_eq!(site.equipment_value,100_000+amount);
    }
}
