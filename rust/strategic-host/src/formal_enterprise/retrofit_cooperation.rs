//! A first cash tranche may draw on several workshops. Only a staffed
//! shift is proposed. No future batch, conveyance or buyer funds are held.
use super::*;
use crate::transport::operations::{BunkerCall, Plan};

type CoalKey = (String, String, bool);

#[derive(Clone, Default)]
pub(in crate::formal_bootstrap) struct Use {
    pub(in crate::formal_bootstrap) sources: BTreeSet<String>,
    segments: BTreeSet<String>,
    fuel: BTreeMap<CoalKey, (String, i64, i64)>,
    receipts: BTreeMap<String, i64>,
    materials: BTreeMap<(String, String), i64>,
}

fn coal_key(call: &BunkerCall, shore: &str) -> CoalKey {
    // Aden and Bombay share a ledger, not a bunker pile.
    (call.center.clone(), call.good.clone(), shore == crate::formal_macro::aden::SHORE)
}

impl Use {
    fn inputs(&mut self, world: &InitialWorld, source: &str, seller: &MachineSource, target: i64) {
        let plant = &world.enterprises.lines[&seller.firm].plant;
        let batches = target / seller.lot;
        // Use the same prepaid lots, auction disposals and site holder as
        // the two dispatch passes. No purchase or draw occurs here.
        let paid = world.economic_opening.industry_shift_fuel().then(|| plant.shift_stock(
            world.enterprises.material_stock(&seller.firm), world.private_credit().sites.get(&plant.organization())));
        for (good, qty) in &plant.inputs {
            if good == "electricity_service" { continue; }
            let open = paid.as_ref().map_or_else(|| world.enterprises.opening_balance(plant, good),
                |stock| stock.paid_charges(good));
            let required = qty.saturating_mul(batches).saturating_sub(open);
            // Sum rubber from all lines in 500 g charges, including full-size works.
            let required = if good == "natural_rubber" && plant.charges_per_milli(good) == 1 {
                required.saturating_mul(2)
            } else { required };
            if required > 0 { self.materials.insert((source.into(), good.clone()), required); }
        }
    }

    pub(in crate::formal_bootstrap) fn record(&mut self, world: &InitialWorld, source: &str,
        price: i64, plan: Option<&Plan>) {
        self.sources.insert(source.into());
        let due = self.receipts.entry(source.into()).or_default();
        *due = due.saturating_add(price);
        let Some(plan) = plan else { return };
        self.segments.extend(plan.route().legs.iter().map(|leg| leg.segment_id.clone()));
        for (port, call) in plan.bunker_stops() {
            let shore = world.transport.bunker_shore(port).unwrap_or("");
            let row = self.fuel.entry(coal_key(call, shore)).or_insert((shore.into(), 0, 0));
            row.1 = row.1.saturating_add(call.kg);
            row.2 = row.2.saturating_add(call.estimate);
        }
    }

    fn clear(&self, world: &InitialWorld, occupied: &Self, booked: &BTreeMap<CoalKey,i64>,
        center: &str, installation: i64) -> bool {
        if !self.sources.is_disjoint(&occupied.sources) || !self.segments.is_disjoint(&occupied.segments) {
            return false;
        }
        let mut receipts = self.receipts.clone();
        let mut draws = self.materials.clone();
        for (key, kg) in &occupied.materials {
            let total = draws.entry(key.clone()).or_default();
            *total = total.saturating_add(*kg);
        }
        for ((shelf, good, aden), kg) in booked {
            if !*aden && shelf != crate::formal_macro::susu::CENTER && world.macro_economy.local.contains_key(shelf) {
                let total = draws.entry((shelf.clone(), good.clone())).or_default();
                *total = total.saturating_add(*kg);
            }
        }
        for ((shelf, good, aden), (shore, kg, _)) in self.fuel.iter().chain(&occupied.fuel) {
            if !*aden && shore != crate::formal_macro::susu::SHORE {
                let total = draws.entry((shelf.clone(), good.clone())).or_default();
                *total = total.saturating_add(*kg);
            }
        }
        let mut aggregate = BTreeMap::<(&str, &str), i64>::new();
        let mut relevant = BTreeSet::new();
        for ((shelf, good), qty) in &draws {
            let node = &world.macro_economy.local[shelf];
            let key = (node.unit.as_str(), good.as_str());
            let total = aggregate.entry(key).or_default();
            *total = total.saturating_add(*qty);
            if self.materials.contains_key(&(shelf.clone(), good.clone()))
                || self.fuel.contains_key(&(shelf.clone(), good.clone(), false)) {
                relevant.insert(key);
                let scale = if good == "natural_rubber" { 2000. } else { 1000. };
                if node.bulk_inventory(good) + crate::formal_macro::QUANTITY_EPSILON < *qty as f64 / scale {
                    return false;
                }
            }
        }
        for (unit, good) in relevant {
            let scale = if good == "natural_rubber" { 2000. } else { 1000. };
            if world.macro_economy.markets()[unit].commodities.get(good).is_none_or(|row|
                row.inventory + crate::formal_macro::QUANTITY_EPSILON < aggregate[&(unit, good)] as f64 / scale)
            { return false; }
        }
        let due = receipts.entry(center.into()).or_default();
        *due = due.saturating_add(installation);
        for (key, (shore, kg, price)) in &self.fuel {
            if occupied.fuel.contains_key(key) || shore.is_empty() || *kg <= 0 { return false; }
            let total = kg.saturating_add(booked.get(key).copied().unwrap_or_default());
            if !world.macro_economy.quote_pooled_call(&world.transport, shore, total)
                .is_ok_and(|c| coal_key(&c,shore) == *key) { return false; }
            let due = receipts.entry(key.0.clone()).or_default();
            *due = due.saturating_add(*price);
        }
        receipts.iter().all(|(id, amount)| world.macro_economy.local.get(id)
            .is_some_and(|n| *amount <= MAX_AMOUNT - n.receipts_due))
    }
}

#[derive(Default)]
struct Used {
    traffic: Use,
    accounts: BTreeSet<String>,
    pools: BTreeSet<String>,
    firms: BTreeSet<String>,
}

impl Used {
    fn account(world: &InitialWorld, seller: &MachineSource) -> Option<String> {
        let plant = &world.enterprises.lines.get(&seller.firm)?.plant;
        if !world.economic_opening.industry_shift_fuel() { return Some(plant.account()); }
        let (operator, _, account) = world.industrial_principal(plant)?;
        (operator == seller.operator).then_some(account)
    }

    fn take(&mut self, world: &InitialWorld, seller: &MachineSource, account: String) {
        self.firms.insert(seller.firm.clone());
        self.accounts.insert(account);
        self.pools.insert(world.enterprises.lines[&seller.firm].plant.labor_pool.clone());
    }

    fn merge(&mut self, traffic: &Use) {
        self.traffic.sources.extend(traffic.sources.iter().cloned());
        self.traffic.segments.extend(traffic.segments.iter().cloned());
        self.traffic.fuel.extend(traffic.fuel.clone());
        self.traffic.materials.extend(traffic.materials.clone());
    }
}

pub(super) struct First {
    pub(super) firm: String,
    pub(super) payer: String,
    pub(super) center: String,
    pub(super) method: ProductionMethod,
    pub(super) lines: u32,
    pub(super) budget: i64,
    pub(super) gain: i128,
    pub(super) daily: i128,
}

impl First {
    fn counter_viable(&self, old: i64, old_cost: i64) -> bool {
        let need = i64::from(self.method.equipment_milli["machinery"]);
        let full = (i128::from(old_cost) * i128::from(need) + i128::from(old - 1)) / i128::from(old);
        self.gain > full * 1000 + self.daily.saturating_mul(i128::from((need - 1) / old))
    }

    // The counter remainder can be sold only once. Subsequent shifts
    // can at most repeat their own increment, at a separately rounded rate.
    fn local_increment(&self, old: i64, old_cost: i64, new: i64,
        first_cost: i64, repeat_cost: i64) -> bool {
        let need = i64::from(self.method.equipment_milli["machinery"]);
        if old <= 0 || new <= 0 || old + new >= need || self.daily <= 0
            || old_cost <= 0 || first_cost <= 0 || repeat_cost <= 0 { return false; }
        let projected = |price: i64, amount: i64, quantity: i64|
            (i128::from(price) * i128::from(amount) + i128::from(quantity - 1)) / i128::from(quantity);
        // Immediate old-only pickup has no travel or production delay.
        if self.counter_viable(old, old_cost) { return false; }
        let tail = need - old - new;
        let days = 2 + (tail - 1) / new;
        let full = i128::from(first_cost) + projected(repeat_cost, tail, new);
        days <= i64::from(HORIZON) && full <= i128::from(self.budget)
            && self.gain > full * 1000 + self.daily.saturating_mul(i128::from(days))
    }

    fn feasible(&self, quantity: i64, now: i64, cost: i64, arrival: i64) -> bool {
        let need = i64::from(self.method.equipment_milli["machinery"]);
        if cost <= 0 || quantity <= 0 || quantity > need || arrival < now || self.daily <= 0 {
            return false;
        }
        // Conditional estimate only. Include the producing shift in every
        // interval. Price the entire order at the landed first-wave rate.
        let waves = 1 + (need - 1) / quantity;
        let interval = 1 + (arrival - now).saturating_add(MINUTES_PER_DAY - 1) / MINUTES_PER_DAY;
        let days = interval.saturating_mul(waves);
        let full = (i128::from(cost) * i128::from(need) + i128::from(quantity - 1)) / i128::from(quantity);
        full <= i128::from(self.budget) && days <= i64::from(HORIZON)
            && self.gain > (full * 1000).saturating_add(self.daily.saturating_mul(i128::from(days)))
    }
}

impl InitialWorld {
    pub(super) fn cooperative_shifts(&mut self, book: &mut MachineInterest,
        result: &mut BTreeMap<String,i64>) -> io::Result<()> {
        let Some(now) = book.close else { return Ok(()) };
        let individual = self.economic_opening.industry_shift_fuel();
        if book.first.is_empty() || book.sources.is_empty() || (!individual && book.sources.len() < 2)
            || self.macro_economy.last_settlement_hour() == 0 {
            return Ok(());
        }
        let mut used = Used::default();
        for (payer, prior) in &book.chosen {
            used.accounts.insert(payer.clone());
            let seller = &book.sources[&prior.source];
            let Some(account) = Used::account(self, seller) else { return Ok(()) };
            used.take(self, seller, account);
            used.merge(&prior.traffic);
            used.traffic.inputs(self, &prior.source, seller, result[&seller.firm]);
        }
        let mut booked = BTreeMap::<CoalKey,i64>::new();
        for (id, plan, _) in self.transport.active_bunker_tickets() {
            for (_, leg, call, _, aboard) in self.transport.booked_bunker_calls(id) {
                if aboard || call.good != "coal" { continue; }
                let shore = if plan.pooled_steam() { self.transport.bunker_shore(&leg.from) } else { None };
                let qty = booked.entry(coal_key(call, shore.unwrap_or(""))).or_default();
                *qty = qty.saturating_add(call.kg);
            }
        }
        let mut buyers = std::mem::take(&mut book.first);
        let offset = now.div_euclid(MINUTES_PER_DAY) as usize % buyers.len();
        buyers.rotate_left(offset);
        for buyer in buyers {
            if used.accounts.contains(&buyer.payer) || used.firms.contains(&buyer.firm) { continue; }
            let plant = self.enterprises.lines[&buyer.firm].plant.clone();
            let need = i64::from(buyer.method.equipment_milli["machinery"]);
            // A usable counter lot or payable route goes to normal checkout.
            let Some(gap) = self.machine_shortfall(&plant, &buyer.center, &buyer.method, buyer.lines,
                &buyer.firm, buyer.budget, &book.shelves, Some(now))? else { continue };
            let old = need - gap;
            if old != 0 {
                if !self.economic_opening.industry_local_tranches() || old <= 0
                    || (!self.economic_opening.industry_machine_inquiry() && !book.sources.contains_key(&buyer.center))
                    || self.macro_economy.local[&buyer.center].goods.get("machinery")
                        .is_none_or(|s| self.machine_shelf_milli(s.inventory) != old) { continue; }
            }
            let mut offers = Vec::new();
            let fee = i64::from(buyer.method.retrofit_centimes);
            let mut single = false;
            for (source, seller) in &book.sources {
                if old > 0 && (source != &buyer.center || seller.scheduled != 0) { continue; }
                if !seller.tranche_ready || seller.firm == buyer.firm || used.firms.contains(&seller.firm)
                    || used.traffic.sources.contains(source) { continue; }
                let line = &self.enterprises.lines[&seller.firm].plant;
                let Some(account) = Used::account(self, seller) else { continue };
                let pool = line.labor_pool.clone();
                if account == buyer.payer || used.accounts.contains(&account) || used.pools.contains(&pool) {
                    continue;
                }
                let Some(&shelf) = book.shelves.get(source) else { continue };
                let reserve = if source == &buyer.center { 0 } else {
                    (-shelf.min(0.) * 1000.).ceil() as i64
                };
                let gross = seller.free_batches.saturating_mul(seller.lot);
                let qty = gross.saturating_sub(reserve).min(gap.saturating_sub(seller.scheduled));
                if qty <= 0 || self.machine_output_needed(&book.shelves, &buyer.center, source, qty)
                    .is_none_or(|required| required > gross) { continue; }
                let shares = BTreeMap::from([(source.clone(), qty)]);
                let Some((mut cost, arrival, mut traffic)) = self.machine_joint_forecast(&plant, &buyer.center,
                    &buyer.method, buyer.lines, buyer.budget, now, &shares)? else { continue };
                if old > 0 {
                    if qty >= gap || arrival != now { continue; }
                    let Ok(prior) = self.macro_economy.construction_input_quote(&plant.polity, source,
                        "machinery", old) else { continue };
                    let mut trial = buyer.method.clone();
                    trial.equipment_milli.insert("machinery".into(), (old + qty) as u32);
                    let Some((combined, at, route)) = self.machine_kit_forecast(&plant, &buyer.center,
                        &trial, buyer.lines, &buyer.firm, buyer.budget, fee, &BTreeMap::new(),
                        source, qty, now, old + qty)? else { continue };
                    if at != now || !buyer.local_increment(old, prior, qty, combined, cost) { continue; }
                    cost = combined;
                    traffic = route;
                }
                let target = seller.scheduled + (1 + (qty + reserve - 1) / seller.lot) * seller.lot;
                traffic.inputs(self, source, seller, target);
                if !traffic.clear(self, &used.traffic, &booked, &buyer.center, fee) { continue; }
                if old > 0 || buyer.feasible(qty, now, cost, arrival) {
                    // The full-set inquiry already failed. A payable first
                    // wave justifies only this shift, never the unpaid tail.
                    if individual {
                        used.accounts.insert(buyer.payer.clone());
                        used.merge(&traffic);
                        used.take(self, seller, account);
                        result.insert(seller.firm.clone(), target);
                    }
                    single = true;
                    break;
                }
                offers.push((source, seller, qty, reserve, account, pool, cost, arrival));
            }
            // Preserve the counter-only proposal first. A failed local
            // shift need not disqualify a domestic workshop at another stop.
            if !single && old > 0 && gap > 1 && self.economic_opening.industry_machine_inquiry()
                && !used.traffic.sources.contains(&buyer.center)
                && book.shelves.get(&buyer.center).is_some_and(|&s| self.machine_shelf_milli(
                    s.min(self.macro_economy.unclaimed_machine_stock(&buyer.center))) == old)
            {
                let Ok(prior) = self.macro_economy.construction_input_quote(&plant.polity, &buyer.center,
                    "machinery", old) else { continue };
                if prior <= 0 || prior >= buyer.budget || buyer.daily <= 0 || buyer.counter_viable(old, prior)
                { continue; }
                for (source, seller) in &book.sources {
                    if source == &buyer.center || !source.starts_with("market:center:")
                        || self.macro_economy.local[source].unit != plant.polity
                        || !seller.tranche_ready || seller.scheduled != 0 || seller.firm == buyer.firm
                        || seller.operator == plant.organization() || used.firms.contains(&seller.firm)
                        || used.traffic.sources.contains(source) { continue; }
                    let Some(account) = Used::account(self, seller) else { continue };
                    let line = &self.enterprises.lines[&seller.firm].plant;
                    if account == buyer.payer || used.accounts.contains(&account)
                        || used.pools.contains(&line.labor_pool) { continue; }
                    let Some(&shelf) = book.shelves.get(source) else { continue };
                    if self.machine_shelf_milli(shelf) > 0 { continue; }
                    let balance = shelf.min(self.macro_economy.unclaimed_machine_stock(source));
                    let reserve = (-balance.min(0.) * 1000.).ceil() as i64;
                    let qty = seller.free_batches.saturating_mul(seller.lot).saturating_sub(reserve);
                    if qty <= 0 || qty >= gap { continue; }
                    let mut trial = buyer.method.clone();
                    trial.equipment_milli.insert("machinery".into(), (old + qty) as u32);
                    // Only this counter and the new increment can be used.
                    // No old machine enters the later waves.
                    let shelves = BTreeMap::from([(source.clone(), 0.)]);
                    let Some((cost, arrival, mut traffic)) = self.machine_kit_forecast(&plant, &buyer.center,
                        &trial, buyer.lines, &buyer.firm, buyer.budget, fee, &shelves, source, qty, now, qty)?
                        else { continue };
                    let target = (1 + (qty + reserve - 1) / seller.lot) * seller.lot;
                    traffic.inputs(self, source, seller, target);
                    if !traffic.sources.contains(&buyer.center) || !traffic.sources.contains(source)
                        || !traffic.clear(self, &used.traffic, &booked, &buyer.center, fee)
                        || !buyer.feasible(old + qty, now, cost, arrival)
                        || self.machine_balance_estimate(&plant, &buyer.center, &buyer.method, buyer.lines,
                            source, qty, gap - qty, buyer.budget, cost, now, arrival, now, buyer.gain,
                            buyer.daily)?.is_none() { continue; }
                    used.accounts.insert(buyer.payer.clone());
                    used.merge(&traffic);
                    used.take(self, seller, account);
                    result.insert(seller.firm.clone(), target);
                    break;
                }
            }
            if single || offers.len() < 2 { continue; }
            offers.sort_by_key(|(_, _, qty, _, _, _, cost, arrival)|
                (*arrival, i128::from(*cost) * 1000 / i128::from(*qty), std::cmp::Reverse(*qty)));
            let mut shares = BTreeMap::new();
            let mut accounts = BTreeSet::new();
            let mut pools = BTreeSet::new();
            let mut quantity = 0;
            let mut shifts = Vec::new();
            for (source, seller, qty, reserve, account, pool, _, _) in offers {
                if quantity >= need || accounts.contains(&account) || pools.contains(&pool) { continue; }
                let q = qty.min(need - quantity);
                accounts.insert(account.clone());
                pools.insert(pool);
                quantity += q;
                shares.insert(source.clone(), q);
                let batches = 1 + (q + reserve - 1) / seller.lot;
                shifts.push((source, seller, seller.scheduled + batches * seller.lot, account));
                if shares.len() < 2 { continue; }
                let Some((cost, arrival, mut traffic)) = self.machine_joint_forecast(&plant, &buyer.center,
                    &buyer.method, buyer.lines, buyer.budget, now, &shares)? else { continue };
                for (id, producer, target, _) in &shifts {
                    traffic.inputs(self, id, producer, *target);
                }
                if !buyer.feasible(quantity, now, cost, arrival)
                    || !traffic.clear(self, &used.traffic, &booked, &buyer.center, fee) { continue; }
                used.accounts.insert(buyer.payer.clone());
                used.merge(&traffic);
                for (_, producer, target, wallet) in &shifts {
                    used.take(self, producer, wallet.clone());
                    result.insert(producer.firm.clone(), *target);
                }
                break;
            }
        }
        Ok(())
    }
}
