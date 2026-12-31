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
        for (good, qty) in &plant.inputs {
            if good == "electricity_service" { continue; }
            let open = world.enterprises.opening_balance(plant, good);
            let required = qty.saturating_mul(batches).saturating_sub(open);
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
                if node.bulk_inventory(good) + crate::formal_macro::QUANTITY_EPSILON < *qty as f64 / 1000. {
                    return false;
                }
            }
        }
        for (unit, good) in relevant {
            if world.macro_economy.markets()[unit].commodities.get(good).is_none_or(|row|
                row.inventory + crate::formal_macro::QUANTITY_EPSILON < aggregate[&(unit, good)] as f64 / 1000.)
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
    fn take(&mut self, world: &InitialWorld, firm: &str) {
        if let Some(line) = world.enterprises.lines.get(firm) {
            self.firms.insert(firm.into());
            self.accounts.insert(line.plant.account());
            self.pools.insert(line.plant.labor_pool.clone());
        }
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
        if book.first.is_empty() || book.sources.len() < 2 || self.macro_economy.last_settlement_hour() == 0 {
            return Ok(());
        }
        let mut used = Used::default();
        for (payer, prior) in &book.chosen {
            used.accounts.insert(payer.clone());
            used.take(self, &book.sources[&prior.source].firm);
            used.merge(&prior.traffic);
            let seller = &book.sources[&prior.source];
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
            if self.machine_shortfall(&plant, &buyer.center, &buyer.method, buyer.lines,
                &buyer.firm, buyer.budget, &book.shelves, Some(now))? != Some(need) { continue; }
            let mut offers = Vec::new();
            let fee = i64::from(buyer.method.retrofit_centimes);
            let mut single = false;
            for (source, seller) in &book.sources {
                if !seller.tranche_ready || seller.firm == buyer.firm || used.firms.contains(&seller.firm)
                    || used.traffic.sources.contains(source) { continue; }
                let line = &self.enterprises.lines[&seller.firm].plant;
                let account = line.account();
                let pool = line.labor_pool.clone();
                if account == buyer.payer || used.accounts.contains(&account) || used.pools.contains(&pool) {
                    continue;
                }
                let Some(&shelf) = book.shelves.get(source) else { continue };
                let reserve = if source == &buyer.center { 0 } else {
                    (-shelf.min(0.) * 1000.).ceil() as i64
                };
                let gross = seller.free_batches.saturating_mul(seller.lot);
                let qty = gross.saturating_sub(reserve).min(need.saturating_sub(seller.scheduled));
                if qty <= 0 || self.machine_output_needed(&book.shelves, &buyer.center, source, qty)
                    .is_none_or(|required| required > gross) { continue; }
                let shares = BTreeMap::from([(source.clone(), qty)]);
                let Some((cost, arrival, mut traffic)) = self.machine_joint_forecast(&plant, &buyer.center,
                    &buyer.method, buyer.lines, buyer.budget, now, &shares)? else { continue };
                traffic.inputs(self, source, seller, seller.scheduled + (1 + (qty + reserve - 1) / seller.lot) * seller.lot);
                if !traffic.clear(self, &used.traffic, &booked, &buyer.center, fee) { continue; }
                if buyer.feasible(qty, now, cost, arrival) { single = true; break; }
                offers.push((source, seller, qty, reserve, account, pool, cost, arrival));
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
                accounts.insert(account);
                pools.insert(pool);
                quantity += q;
                shares.insert(source.clone(), q);
                let batches = 1 + (q + reserve - 1) / seller.lot;
                shifts.push((source, seller, seller.scheduled + batches * seller.lot));
                if shares.len() < 2 { continue; }
                let Some((cost, arrival, mut traffic)) = self.machine_joint_forecast(&plant, &buyer.center,
                    &buyer.method, buyer.lines, buyer.budget, now, &shares)? else { continue };
                for &(id, producer, target) in &shifts {
                    traffic.inputs(self, id, producer, target);
                }
                if !buyer.feasible(quantity, now, cost, arrival)
                    || !traffic.clear(self, &used.traffic, &booked, &buyer.center, fee) { continue; }
                used.accounts.insert(buyer.payer.clone());
                used.merge(&traffic);
                for &(_, producer, target) in &shifts {
                    used.take(self, &producer.firm);
                    result.insert(producer.firm.clone(), target);
                }
                break;
            }
        }
        Ok(())
    }
}
