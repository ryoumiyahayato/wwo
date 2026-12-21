//! Four-week treasury purchases. Food stays in the existing local relief stores.
//! Other lots belong to the paying government, independently of the field armies.
use super::*;
use crate::formal_household::demand::precise_expense;

const STORES: [&str; 3] = ["small_arms", "ammunition", "paper"];

impl InitialWorld {
    // A production mandate is paid at settlement, so no Ledger hold exists for
    // tomorrow's loss. Price the designated shifts at replacement cost for the
    // next review interval. Do not reduce the mandates' own spending authority.
    pub(in crate::formal_bootstrap::ai) fn supply_subsidy_reserve(&self, owner: &str) -> i64 {
        let crisis = self.dynamic_crises.industry_effects(self.clock.current_day());
        let mut daily = 0_i64;
        for (plant, _) in self.industrial_plants() {
            if self.supply_authority(plant) != Some(owner)
                || self.production_method(&plant.firm()).is_some_and(|m| m.retrofit().is_some()) { continue; }
            let operator = plant.organization();
            let credit = self.private_credit();
            let site = credit.sites.get(&operator);
            if site.is_some_and(|s| credit.active_operator(&s.operator) != Some(&operator)) { continue; }
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let center = self.administrative_market_book()
                .and_then(|book| book.plant_market(plant, domestic)).unwrap_or(domestic);
            let Some(policy) = self.supply_mandate(plant, &operator, center) else { continue };
            let shifts = policy.batches.min(site.map_or(plant.daily_capacity, |s| s.daily_capacity) * plant.shifts_per_line());
            let inputs = plant.inputs.iter().map(|(good, qty)| {
                self.macro_economy.industrial_input_price(center, good) * *qty as f64 / 1000.
            }).sum::<f64>();
            let wages = self.macro_economy.industrial_wage_bill(plant, center, plant.workers_per_batch,
                crisis.wage_bp(plant.district_id));
            let sales = plant.outputs.iter().map(|(good, qty)| {
                let price = if *good == policy.good { policy.price }
                    else { self.macro_economy.local[center].goods[good].unit_price() };
                price * *qty as f64 / 1000.
            }).sum::<f64>();
            // The producer rounds the three legs separately for each shift.
            let total = |value: f64| (value * shifts as f64).round() as i64;
            let loss = total(inputs).saturating_add(total(wages)).saturating_sub(total(sales));
            daily = daily.saturating_add(loss.max(0));
        }
        daily.saturating_mul(REVIEW_DAYS)
    }

    pub(super) fn procurement_centers(
        &self, owner: &str, unit: &str, districts: &[AdminId],
    ) -> BTreeSet<(u16, String)> {
        let mut centers = BTreeSet::new();
        let mut add = |id: &str| {
            if let Some(node) = self.macro_economy.local.get(id).filter(|node| node.unit == unit) {
                centers.insert(((node.nutrition * 10_000.).round() as u16, id.to_owned()));
            }
        };
        // Only an unmapped jurisdiction can use its opening tax authority.
        // Its residents and inventory may be at stations outside the root node.
        if self.ai_calendar.jurisdictions[unit].districts.is_empty() && districts.is_empty() {
            if self.customs_shares(unit, None).contains_key(&Some(owner.to_owned())) {
                for (id, node) in &self.macro_economy.local {
                    if node.unit == unit { add(id); }
                }
            }
        } else if let Some(book) = self.administrative_market_book() {
            for &id in districts {
                let Some(state) = self.administration().get(id) else { continue };
                if state.contested || state.controlling_government_org_id.as_deref() != Some(owner) {
                    continue;
                }
                if let Some((center, _)) = book.districts.get(&id) { add(center); }
            }
        }
        centers
    }

    pub fn government_stock_milli(&self, owner: &str, good: &str) -> i64 {
        self.finance.government_stores_milli.get(owner)
            .and_then(|stock| stock.get(good)).copied().unwrap_or_default()
            .saturating_add(self.escheated_stock(owner, good))
    }

    pub(super) fn procure_government_stores(
        &mut self, owner: &str, unit: &str, districts: &[AdminId], mut budget: i64,
    ) -> io::Result<()> {
        let centers = self.procurement_centers(owner, unit, districts);
        if centers.is_empty() { return Ok(()); }
        let market = self.macro_economy.markets()[unit].id.clone();
        let payer = self.ledger.treasury_account(owner)?;
        let seller = format!("account:market_receipts:{market}");
        let now = self.clock.snapshot().total_minutes;
        for (i, good) in STORES.iter().copied().enumerate() {
            if budget <= 0 { break; }
            let id = format!("public_stock:{owner}:{}:{good}", self.clock.current_day());
            // Ledger replays are idempotent. A second delivery would not be.
            if self.ledger.payment(&id).is_some() { continue; }
            let room = MAX_AMOUNT - self.government_stock_milli(owner, good);
            let aggregate = self.macro_economy.markets()[unit].commodities[good].inventory;
            if room <= 0 || !aggregate.is_finite() || aggregate <= 0. { continue; }
            // One funded lot per line. Share the balance across remaining lines,
            // carrying unspent money forward when a seller has insufficient stock.
            let share = budget / (STORES.len() - i) as i64;
            let offer = centers.iter().filter_map(|(_, center)| {
                let node = &self.macro_economy.local[center];
                let row = node.goods.get(good)?;
                if !row.inventory.is_finite() || row.price_centimes <= 0 { return None; }
                let stock = (aggregate.min(row.inventory) * 1000.).floor() as i64;
                let ticks = row.price_ticks();
                let limit = (MAX_AMOUNT - node.receipts_due).min(budget);
                let cap = if affordable_lot(share, ticks, 1) > 0 { share.min(limit) } else { limit };
                let milli = affordable_lot(cap, ticks, stock.min(room));
                if milli <= 0 || milli as f64 / 1000. > row.inventory { return None; }
                Some((ticks, std::cmp::Reverse(milli), center))
            }).min();
            let Some((ticks, std::cmp::Reverse(milli), center)) = offer else { continue };
            self.ledger.ensure_market_seller(&market)?;
            let ledger = &mut self.ledger;
            let reference = format!("{unit}:{milli}:{ticks}:{center}");
            let (_, paid) = self.macro_economy.credit_purchase(unit, center, good, milli, |amount| {
                if amount > budget { return Err(invalid("public purchase exceeds appropriation")); }
                ledger.transfer(&id, &payer, &seller, amount, now, "purchase", &reference)
            })?;
            *self.finance.government_stores_milli.entry(owner.into()).or_default()
                .entry(good.into()).or_default() += milli;
            budget -= paid;
        }
        Ok(())
    }

    // Carried quantities plus still-itemized purchases at the original quote.
    pub(in crate::formal_bootstrap) fn restore_government_stores(
        &self,
    ) -> io::Result<BTreeMap<String, BTreeMap<String, i64>>> {
        let mut stores = self.ledger.carried_stores();
        if stores.iter().any(|(owner, goods)| !self.ledger.treasuries().any(|id| id == owner)
            || goods.iter().any(|(g,n)| !STORES.contains(&g.as_str()) || !(1..=MAX_AMOUNT).contains(n))) {
            return Err(invalid("invalid carried government stores"));
        }
        let bad = || invalid("invalid government procurement receipt");
        for owner in self.ledger.treasuries() {
            for row in self.ledger.personal_receipts(owner).filter(|r| r.id.starts_with("public_stock:")) {
                let day = row.minute / MINUTES_PER_DAY;
                let good = row.id.strip_prefix(&format!("public_stock:{owner}:{day}:"))
                    .filter(|g| STORES.contains(g)).ok_or_else(bad)?;
                let mut fields = row.reference.splitn(4, ':');
                let unit = fields.next().ok_or_else(bad)?;
                let milli = fields.next().and_then(|v| v.parse::<i64>().ok())
                    .filter(|n| (1..=1_000_000_000).contains(n)).ok_or_else(bad)?;
                let ticks = fields.next().and_then(|v| v.parse::<i64>().ok())
                    .filter(|p| (PRICE_SCALE..=i64::from(i32::MAX) * PRICE_SCALE).contains(p)).ok_or_else(bad)?;
                let center = fields.next().ok_or_else(bad)?;
                let market = self.macro_economy.markets().get(unit).ok_or_else(bad)?;
                if center.is_empty() || row.minute > self.clock.snapshot().total_minutes
                    || precise_expense(milli as u64, ticks as u64) != row.amount as u64
                    || !self.ledger.has_payment(row.id, &format!("account:treasury:{owner}"),
                        &format!("account:market_receipts:{}", market.id), row.amount, "purchase", row.reference)
                {
                    return Err(bad());
                }
                let balance = stores.entry(owner.into()).or_default().entry(good.into()).or_default();
                if *balance > MAX_AMOUNT - milli { return Err(bad()); }
                *balance += milli;
            }
        }
        Ok(stores)
    }
}

#[cfg(test)]
#[path = "government_procurement_tests.rs"]
mod tests;
