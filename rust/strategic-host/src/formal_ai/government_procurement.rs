//! Four-week treasury purchases. Food stays in the existing local relief stores.
//! Other lots belong to the paying government, independently of the field armies.
use super::*;
use crate::formal_bootstrap::allocation::Claim;
use crate::formal_bootstrap::army::{ArsenalOffer,ShiftOffers};
use crate::formal_household::demand::precise_expense;

const STORES: [&str; 3] = ["small_arms", "ammunition", "paper"];

impl InitialWorld {
    // A production mandate is paid at settlement, so no Ledger hold exists for
    // tomorrow's loss. Price the designated shifts at replacement cost for the
    // next review interval. Do not reduce the mandates' own spending authority.
    pub(in crate::formal_bootstrap::ai) fn supply_subsidy_reserve(&self, owner: &str) -> i64 {
        let crisis = self.dynamic_crises.industry_effects(self.clock.current_day());
        let mut reserve = 0_i64;
        for (plant, _) in self.industrial_plants() {
            if self.supply_authority(plant) != Some(owner)
                || self.production_method(&plant.firm()).is_some_and(|m| m.retrofit().is_some()) { continue; }
            let operator = plant.organization();
            let allocation = &self.org_registry.allocation;
            if allocation.stopped(&operator, "production") { continue; }
            let credit = self.private_credit();
            let site = credit.sites.get(&operator);
            if site.is_some_and(|s| credit.active_operator(&s.operator) != Some(&operator)) { continue; }
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let center = self.administrative_market_book()
                .and_then(|book| book.plant_market(plant, domestic)).unwrap_or(domestic);
            let Some(policy) = self.supply_mandate(plant, &operator, center) else { continue };
            let capacity = site.map_or(plant.daily_capacity, |s| s.daily_capacity) * plant.shifts_per_line();
            let target = allocation.target(&operator, "production");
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
            // The four target levels repeat every four days. Reserve the
            // authorized shifts in a cycle, including one-line factories.
            for offset in 1..=4 {
                let days = (REVIEW_DAYS + 4 - offset) / 4;
                let shifts = policy.batches.min(target.scheduled(capacity, self.clock.current_day() + offset));
                let total = |value: f64| (value * shifts as f64).round() as i64;
                let loss = total(inputs).saturating_add(total(wages)).saturating_sub(total(sales));
                reserve = reserve.saturating_add(loss.max(0).saturating_mul(days));
            }
        }
        reserve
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

    pub(in crate::formal_bootstrap::ai) fn directed_store_budget(&self, owner:&str) -> i64 {
        (self.discretionary_cash(owner) - self.supply_subsidy_reserve(owner)).max(0)/2
    }

    // Scenario limits: replacement stores cover standing troops or an
    // emergency muster of 1 in 1,000 residents, whichever is greater.
    // Each reservist uses one rifle and five rounds per day for 28 days.
    // The civil ceiling is one 5 g form per resident.
    // The reserve never counts consignments a second time.
    pub(in crate::formal_bootstrap) fn public_store_target(&self, owner:&str, _market_unit:&str, good:&str) -> i64 {
        // The treasury has one reserve across all suppliers. Changing the
        // purchase district changes its quote and stock, never its muster.
        let residents = self.political_organization(owner).and_then(|g|g.opening_polity_id.as_deref())
            .and_then(|p|self.sources.polity_population_bindings().get(p.trim_start_matches("state:")))
            .map(String::as_str).or_else(||self.organization(owner).map(|o|o.unit.as_str()))
            .and_then(|unit|self.population.population_total(unit)).unwrap_or(0);
        let upper = if good == "paper" {
            let mass = self.macro_economy.household_catalogue_rate(good).map_or(0, |g| g.mass_kg);
            if mass == 0 { return 0; }
            (u128::from(residents)*5/u128::from(mass)).min(MAX_AMOUNT as u128) as i64
        } else {
            let muster = (residents/1_000).min(MAX_AMOUNT as u64) as i64;
            let emergency = match good {
                "small_arms"=>muster, "ammunition"=>muster.saturating_mul(5*REVIEW_DAYS)/1000, _=>0,
            };
            // Match procure_army_group. Only active formations in
            // contact consume at battle intensity. The emergency muster is
            // a floor for the same reserve, never a second appropriation.
            let at_war = good == "ammunition" && self.active_opponent(owner).is_some();
            self.armies().iter().filter(|(_,a)| a.government == owner && a.strength>0 && self.army_supplied_by_home(a))
                .map(|(id,a)| if matches!(good,"small_arms"|"machinery") { a.equipment_targets().get(good).copied().unwrap_or(0) }
                    else {
                        let engaged = at_war && !a.ordnance.peacetime && self.armies.engaged(id);
                        a.daily_military_demand(engaged).get(good).copied().unwrap_or(0).saturating_mul(REVIEW_DAYS)
                    })
                .fold(0i64,i64::saturating_add).max(emergency).min(MAX_AMOUNT)
        };
        self.org_registry.allocation.target(owner,good).limit(upper)
    }

    pub(in crate::formal_bootstrap) fn public_stores(&self,owner:&str,good:&str)->i64 {
        let treasury = match good {
            "small_arms" | "ammunition" => self.treasury_arms(owner,good).map(|(_,_,n)| n).sum::<i64>(),
            _ => self.government_stock_milli(owner,good),
        };
        treasury.saturating_add(
            self.military_depot(owner).and_then(|d|d.get(good)).copied().unwrap_or(0))
            .saturating_add(self.available_local_arsenal(owner,good))
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap::ai) fn procure_government_stores(
        &mut self, owner: &str, unit: &str, districts: &[AdminId], budget: i64,
    ) -> io::Result<()> {
        // Standalone ordnance / office orders have no general fiscal review.
        let civic=[Claim::new("housing",0),Claim::new("services",0)];
        self.settle_treasury_batch(owner,Some((unit,districts,budget,0)),budget,0,&civic,Vec::new()).map(|_|())
    }

    pub(in crate::formal_bootstrap::ai) fn procure_government_stores_with_shifts(&mut self, owner:&str, unit:&str,
        districts:&[AdminId], budget:i64, shifts:Vec<ArsenalOffer>) -> io::Result<()> {
        let civic = [Claim::new("housing",0), Claim::new("services",0)];
        let shared=if shifts.is_empty() {budget} else {self.civic_authority(owner).1};
        self.settle_treasury_batch(owner,Some((unit,districts,budget,budget/4)),shared,0,&civic,shifts).map(|_|())
    }

    // On a day without a general assessment there is no authorization for
    // new public-store bids. The same fiscal protection covers shift offers.
    pub(in crate::formal_bootstrap) fn receive_arsenal_batches(&mut self, shifts:ShiftOffers) -> io::Result<()> {
        let civic=[Claim::new("housing",0),Claim::new("services",0)];
        for (owner,offers) in shifts {
            let shared=self.civic_authority(&owner).1;
            self.settle_treasury_batch(&owner,None,shared,0,&civic,offers)?;
        }
        self.review_unquoted_field_sets(self.clock.current_day());
        Ok(())
    }

    pub(in crate::formal_bootstrap::ai) fn settle_treasury_batch(
        &mut self, owner:&str, regular:Option<(&str,&[AdminId],i64,i64)>,
        shared:i64, civic_limit:i64, civic:&[Claim<'_>;2], shifts:Vec<ArsenalOffer>,
    )->io::Result<[i64;2]> {
        let payer = format!("account:treasury:{owner}");
        let mut budget = shared.min(self.ledger.default_account(owner)
            .filter(|a|a.account_id==payer).map_or(0,|a|a.available)).max(0);
        let now = self.clock.snapshot().total_minutes;
        let mut offers = Vec::new();
        let day = self.clock.current_day();
        let arsenal=self.quote_arsenal_batch(owner,day,shifts);
        let store_limit=regular.map_or(0,|r|r.2);
        let centers=regular.map(|(u,d,..)|self.procurement_centers(owner,u,d)).unwrap_or_default();
        let rations=regular.and_then(|r|self.prepare_rations(owner,&centers,r.3.min(store_limit/4)));
        for good in STORES {
            let Some((unit,..))=regular else {break};
            self.org_registry.allocation.reviewed(owner,good,day);
            if self.org_registry.allocation.stopped(owner,good) { continue; }
            let id = format!("public_stock:{owner}:{}:{good}", self.clock.current_day());
            // Ledger replays are idempotent. A second delivery would not be.
            if self.ledger.payment(&id).is_some() { continue; }
            let room = self.public_store_target(owner,unit,good)
                .saturating_sub(self.public_stores(owner,good))
                .saturating_sub(self.arms_inbound(owner,good))
                .min(MAX_AMOUNT.saturating_sub(self.government_stock_milli(owner,good)));
            let remaining=room.saturating_sub(arsenal.lines.get(good).map_or(0,|x|x.1));
            let aggregate = self.macro_economy.markets()[unit].commodities[good].inventory;
            if store_limit<=0 || remaining <= 0 || !aggregate.is_finite() || aggregate <= 0. { continue; }
            let offer = centers.iter().filter_map(|(_, center)| {
                if good != "paper" { self.treasury_armory_site(owner, center)?; }
                let node = &self.macro_economy.local[center];
                let row = node.goods.get(good)?;
                if !row.inventory.is_finite() || row.price_centimes <= 0 { return None; }
                let stock = arsenal.unclaimed(unit,center,good,aggregate,row.inventory);
                let ticks = row.ask_ticks_at(row.price_centimes);
                let cap = MAX_AMOUNT - node.receipts_due;
                let milli = affordable_lot(cap, ticks, stock.min(remaining));
                if milli <= 0 || milli as f64 / 1000. > row.inventory { return None; }
                Some((ticks, std::cmp::Reverse(milli), center))
            }).min();
            let Some((ticks, std::cmp::Reverse(milli), center)) = offer else { continue };
            let cost = precise_expense(milli as u64,ticks as u64) as i64;
            offers.push((good, ticks, milli, center, id, cost, room));
        }
        let regular_claims = offers.iter().map(|x| {
            let unmet=precise_expense(x.6 as u64,x.1 as u64).min(MAX_AMOUNT as u64) as i64;
            Claim::new(x.0,unmet).offered(x.5)
        }).collect::<Vec<_>>();
        // An authorization limits regular orders only. A shift lot and a
        // general bid share one physical gap, one weight and one cash grant.
        let book=&self.org_registry.allocation;
        let mut claims=regular_claims;
        if let Some(batch)=&rations {claims.push(batch.claim());}
        let mut gaps=offers.iter().map(|x|(x.0,x.6)).collect::<BTreeMap<_,_>>();
        let mut retail_caps=BTreeMap::new();
        let mut ceiling=store_limit;
        if !arsenal.lines.is_empty() {
            let caps=book.split_appropriations(owner,store_limit.saturating_add(civic_limit),
                (civic,civic_limit),(&claims,store_limit));
            for (claim,&cap) in claims.iter_mut().zip(&caps[2..]) {
                retail_caps.insert(claim.item,cap);
                *claim=claim.offered(cap);
            }
            ceiling=budget;
            for (&good,&(gap,n,cost)) in &arsenal.lines {
                if gap<=0 {continue;}
                gaps.insert(good,gap);
                if cost<=0 || n<=0 {continue;}
                let extra=if let Some(x)=offers.iter().find(|x|x.0==good) {
                    precise_expense((gap-n) as u64,x.1 as u64).min(MAX_AMOUNT as u64) as i64
                } else {(i128::from(cost)*i128::from(gap-n)/i128::from(n)).min(i128::from(MAX_AMOUNT)) as i64};
                let total=cost.saturating_add(*retail_caps.get(good).unwrap_or(&0));
                let claim=Claim::new(good,cost.saturating_add(extra)).offered(total);
                if let Some(old)=claims.iter_mut().find(|x|x.item==good) {*old=claim;} else {claims.push(claim);}
            }
        }
        let grants=book.split_appropriations(owner,budget,(civic,civic_limit),(&claims,ceiling));
        let mut funds=claims.iter().map(|c|c.item).zip(grants[2..].iter().copied()).collect::<BTreeMap<_,_>>();
        let mut received=self.settle_arsenal_bid(now,arsenal,&mut funds)?;
        if let Some(batch)=rations {
            let grant=funds["rations"].min(retail_caps.get("rations").copied().unwrap_or(store_limit));
            self.settle_rations(owner,batch,grant)?;
        }
        for (good,ticks,limit,center,id,_,_) in offers {
            let (unit,..)=regular.unwrap();
            let market = self.macro_economy.markets()[unit].id.clone();
            let seller = format!("account:market_receipts:{market}");
            let grant=funds[good].min(retail_caps.get(good).copied().unwrap_or(store_limit));
            let node=&self.macro_economy.local[center];
            let available=limit.min((node.goods[good].inventory*1000.).floor() as i64)
                .min((self.macro_economy.markets()[unit].commodities[good].inventory*1000.).floor() as i64);
            let milli = affordable_lot(grant.min(MAX_AMOUNT-node.receipts_due),ticks,available);
            if milli == 0 { continue; }
            self.ledger.ensure_market_seller(&market)?;
            let ledger = &mut self.ledger;
            let reference = format!("{unit}:{milli}:{ticks}:{center}");
            let (_, paid) = self.macro_economy.credit_purchase(unit, center, good, milli, |amount| {
                if amount > grant || amount > budget { return Err(invalid("public purchase exceeds appropriation")); }
                ledger.transfer(&id, &payer, &seller, amount, now, "purchase", &reference)
            })?;
            *self.finance.government_stores_milli.entry(owner.into()).or_default()
                .entry(good.into()).or_default() += milli;
            if good != "paper" {
                let sites = self.finance.treasury_armories.get_or_insert_with(BTreeMap::new);
                sites.entry(owner.into()).or_default().entry(good.into()).or_default()
                    .entry(center.clone()).or_default().on_hand += milli;
            }
            budget -= paid;
            *received.entry(good).or_default()+=milli;
        }
        for (good,gap) in gaps {
            let physical_gap=gap.saturating_add(self.arms_inbound(owner,good));
            let delivered=received.get(good).copied().unwrap_or(0);
            self.org_registry.allocation.observe(owner,good,day,physical_gap,delivered,"千分单位");
        }
        Ok([grants[0],grants[1]])
    }

    // Carried quantities plus still-itemized purchases at the original quote.
    pub(in crate::formal_bootstrap) fn restore_government_stores(
        &self, book: &mut crate::formal_bootstrap::finance::Finance,
    ) -> io::Result<()> {
        let mut stores = self.ledger.carried_stores();
        let mut paid = self.ledger.carried_armories();
        if !paid.is_empty() && book.treasury_armories.is_none() {
            return Err(invalid("missing treasury armory balances"));
        }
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
                let balance = if good != "paper" && center.starts_with("market:center:") {
                    if self.macro_economy.local.get(center).is_none_or(|node| node.unit != unit) {
                        return Err(bad());
                    }
                    paid.entry(owner.into()).or_default().entry(good.into()).or_default()
                        .entry(center.into()).or_default()
                } else {
                    if market.id != center && self.macro_economy.local.get(center).is_none_or(|node| node.unit != unit) {
                        return Err(bad());
                    }
                    stores.entry(owner.into()).or_default().entry(good.into()).or_default()
                };
                if *balance > MAX_AMOUNT - milli { return Err(bad()); }
                *balance += milli;
            }
        }
        book.government_stores_milli = stores;
        self.reconcile_armories(book, paid)
    }
}

#[cfg(test)]
#[path = "government_procurement_tests.rs"]
mod tests;
