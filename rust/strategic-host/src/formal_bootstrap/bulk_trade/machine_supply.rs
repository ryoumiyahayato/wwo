//! Additional output for routine repairs only. A warehouse with a stock lot
//! may still sell it without a factory. No forecast grants title to a lot.
use super::*;

const GOOD: &str = "machinery";

impl InitialWorld {
    pub(super) fn place_shop_orders(&mut self, bids: Vec<(String, String, f64, f64)>,
        book: &InboundBook, assets: &BTreeMap<String, f64>, capital: &mut BTreeMap<String, f64>,
        budgets: &mut BTreeMap<String, i64>, imports: &mut BTreeMap<String, i64>,
        reorders: &mut BTreeMap<String, i64>, routes: &mut BunkerRoutes) -> io::Result<()> {
        let mut supply = Supply::available(self, assets, &book.all, |id| book.upkeep_lot(id, GOOD));
        if supply.rooms.is_empty() { return Ok(()); }
        let next = self.clock.snapshot().total_minutes + MINUTES_PER_DAY;
        let mut assigned = BTreeSet::new();
        for (buyer, source, need, route_units) in bids {
            if assigned.contains(&buyer) || !supply.rooms.contains_key(&source) { continue; }
            let node = &self.macro_economy.local[&buyer];
            let Some(session) = node.repair_parts.as_deref() else { continue };
            if session.forwarded().is_some() { continue; }
            let unit = &node.unit;
            let foreign = self.macro_economy.local[&source].unit != *unit;
            let incoming = book.all.get(&(buyer.clone(), GOOD.into())).copied().unwrap_or_default();
            let (_, open) = self.macro_economy.commodity_orders(&buyer, GOOD);
            let local = open - node.export_bids.get(GOOD).copied().unwrap_or_default()
                + assets.get(&buyer).copied().unwrap_or_default() - node.goods[GOOD].inventory - incoming;
            let parts = book.upkeep_lot(&buyer, GOOD);
            let gap = (local + parts).min(parts).min(need - incoming - local.max(0.)).min(route_units);
            let Some(milli) = supply.limit(&source, (gap * 1000. + 1e-9).floor() as i64) else { continue };
            let cash = capital.entry(buyer.clone()).or_insert_with(|| node.producer_cash.floor());
            let fees = budgets.entry(unit.clone()).or_insert_with(|| self.macro_economy.trade_budget(unit, &self.ledger));
            let own = reorders.entry(buyer.clone()).or_insert_with(|| self.macro_economy.reorder_cash(&buyer));
            let drawer = imports.entry(unit.clone()).or_insert_with(|| self.macro_economy.discretionary_import_budget(unit));
            let separate = if foreign { *drawer } else { MAX_AMOUNT };
            let budget = fees.saturating_add(*own).min(MAX_AMOUNT);
            let Some(lot) = self.requote_parts(&source, &buyer, milli, budget, separate, *cash, next, routes)?
                else { continue };
            if !supply.accept(&source, lot.units) { continue; }
            let session = self.macro_economy.local.get_mut(&buyer).unwrap().repair_parts.as_mut().unwrap();
            session.forward(&source, lot.units, 0.);
            assigned.insert(buyer);
            *cash -= lot.value as f64;
            let dedicated = lot.value.min(separate);
            if foreign { *drawer -= dedicated; }
            let shared = lot.landed - dedicated;
            let local = (shared - *fees).max(0).min(*own);
            *own -= local;
            *fees -= shared - local;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct Supply {
    // Independent alternatives on the same shelf cannot add their capacities.
    // Once selected, the first lot can serve other buyers up to its remainder.
    rooms: BTreeMap<String, Vec<(i64, i64)>>,
}

impl Supply {
    pub(super) fn available(world: &InitialWorld, assets: &BTreeMap<String, f64>, inbound: &Inbound,
        local_parts: impl Fn(&str) -> f64) -> Self {
        let mut supply = Self::default();
        let day = world.clock.current_day();
        let next = (day + 1) * MINUTES_PER_DAY;
        let crisis = world.dynamic_crises.industry_effects(day + 1);
        let economy = &world.macro_economy;
        for (plant, _) in world.industrial_plants().filter(|(p, _)| p.recipe == "machine_works") {
            if plant.registered_key().is_empty() || plant.is_market_opening() { continue; }
            let scheduled = world.machine_shift_batches(plant, &crisis);
            if scheduled <= 0 { continue; }
            let Some((operator, _)) = world.industrial_shift_principal(plant) else { continue };
            if !world.organization_operating(&operator) { continue; }
            let Some((center, line)) = world.industrial_offer_line(plant) else { continue };
            let Some(&lot) = line.outputs.get(GOOD).filter(|&&q| q > 0) else { continue };
            let Some(signal) = world.assess_industrial_line(&line, center.clone(), &crisis) else { continue };
            if !signal.can_restart || signal.margin <= 0. || signal.startup_batches != 1 { continue; }
            let firm = line.firm();
            let staffed = world.stopped_plant_attributions().get(&firm).filter(|s| s.day == day)
                .and_then(|s| s.assessment.as_ref()).filter(|a| a.center == center && a.crew == line.workers_per_batch)
                .map_or_else(|| world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0),
                    |a| a.labor_batches);
            let node = &economy.local[&center];
            let (sales, open) = economy.commissioned_orders(&center, GOOD);
            let reserve = 6. * (sales - node.goods[GOOD].exports).max(0.);
            let incoming = inbound.get(&(center.clone(), GOOD.into())).copied().unwrap_or_default();
            let balance = assets.get(&center).copied().unwrap_or_default() - incoming;
            let pending = balance.max(0.);
            // Local repairs may still go abroad. They cannot help start a
            // seller's batch, but reserve their share if they stay at home.
            let domestic = (balance + local_parts(&center)).max(0.) - pending;
            let gap = sales + open + pending - (node.bulk_inventory(GOOD) - reserve).max(0.)
                - economy.committed_output(&center, GOOD);
            let prior = crate::formal_macro::MacroEconomy::lots_for_shortfall(gap.max(0.), lot);
            let Some(n) = prior.checked_add(1) else { continue };
            if n > scheduled.min(staffed).min(line.shift_capacity()) { continue; }
            let mut spot = 0.;
            if !line.inputs.iter().all(|(id, qty)| {
                let need = qty.saturating_mul(n).saturating_sub(line.paid_charges(id)).max(0);
                spot += line.charge_milli(id, need) * economy.industrial_input_price(&center, id) / 1000.;
                if id == "electricity_service" {
                    return need as u64 <= economy.industrial_supply_kwh(&center, &firm);
                }
                need <= (node.goods[id].inventory * 1000. * line.charges_per_milli(id) as f64).floor() as i64
            }) { continue; }
            let price = node.goods[GOOD].unit_price() * lot as f64 / 1000.;
            let gross = (price * n as f64).round() as i64;
            let wages = signal.batch_wages * n as f64;
            let pay = wages.round() as i64;
            let surplus = gross.saturating_sub(spot.round() as i64).saturating_sub(pay);
            if !(1..=MAX_AMOUNT).contains(&gross) || surplus < 0 { continue; }
            if node.producer_cash < (gross as f64).max(wages + surplus as f64)
                || economy.trade_budget(&line.polity, &world.ledger) < surplus {
                let account = line.account();
                let ceiling = (7. * price * line.shift_capacity() as f64).round() as i64;
                if economy.factory_credit(&center, &line.site()).is_some_and(|(owner, at, _, owed)|
                    owner != account || at >= next || gross > ceiling.saturating_sub(owed)) { continue; }
                let workers = format!("account:cohort:producers:{center}:0");
                let advance = spot.ceil() as i64;
                if pay <= 0 || pay > world.ledger.room_for_receipt(&workers).unwrap_or(0)
                    || advance > world.ledger.room_for_receipt(crate::formal_ledger::SOURCE).unwrap_or(0)
                    || advance.saturating_add(pay) > gross.min(world.ledger.operating_cash(&account, &firm)) {
                    continue;
                }
            }
            // Skip a quote too small to start this lot under the ordinary
            // commission rule. Any prior rounding surplus is already spoken for.
            let free = (n.saturating_mul(lot) as f64 - (gap + domestic) * 1000. + 1e-9).floor() as i64;
            let room = free.min(lot);
            if room <= 0 { continue; }
            let starts = |milli| crate::formal_macro::MacroEconomy::lots_for_shortfall(
                (gap + milli as f64 / 1000.).max(0.), lot) >= n;
            if !starts(room) { continue; }
            let (mut lo, mut hi) = (1, room);
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if starts(mid) { hi = mid; } else { lo = mid + 1; }
            }
            supply.rooms.entry(center).or_default().push((lo, room));
        }
        supply
    }

    pub(super) fn limit(&self, source: &str, amount: i64) -> Option<i64> {
        self.rooms.get(source)?.iter().filter(|&&(min, _)| amount >= min)
            .map(|&(_, max)| amount.min(max)).max()
    }

    pub(super) fn accept(&mut self, source: &str, units: f64) -> bool {
        let amount = (units * 1000.).round() as i64;
        let Some(rows) = self.rooms.get_mut(source) else { return false };
        let Some(cap) = rows.iter().filter(|&&(low, high)| (low..=high).contains(&amount))
            .map(|&(_, high)| high).max() else { return false };
        rows.clear();
        if cap > amount { rows.push((1, cap - amount)); }
        true
    }
}
