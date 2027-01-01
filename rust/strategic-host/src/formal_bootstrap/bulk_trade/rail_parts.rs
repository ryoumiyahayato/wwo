//! Forward offers after the physical market has cleared. No entry reserves
//! freight, cash, labour or materials. Dispatch rechecks the actual shift.
use super::{BTreeMap, InitialWorld, MAX_AMOUNT, MINUTES_PER_DAY};

pub(super) const GOOD: &str = "railway_equipment";

pub(super) fn available(world: &InitialWorld) -> BTreeMap<String, f64> {
    let mut rooms = BTreeMap::<String, f64>::new();
    let day = world.clock.current_day();
    let crisis = world.dynamic_crises.industry_effects(day + 1);
    let economy = &world.macro_economy;
    for (plant, _) in world.industrial_plants().filter(|(p, _)| p.recipe == "railway_works") {
        let scheduled = world.restock_batches(plant, &crisis);
        if scheduled <= 0 { continue; }
        let Some((center, line)) = world.industrial_offer_line(plant) else { continue };
        let Some(signal) = world.assess_industrial_line(&line, center.clone(), &crisis) else { continue };
        if !signal.can_restart || signal.margin <= 0. || signal.startup_batches != 1 { continue; }
        let firm = line.firm();
        // A completed shift proves only the crew it actually used. For an
        // idle shop use the assessed labour ceiling, never the nameplate.
        let staffed = world.stopped_plant_attributions().get(&firm).filter(|s| s.day == day)
            .and_then(|s| s.assessment.as_ref()).filter(|a| a.center == center && a.crew == line.workers_per_batch)
            .map_or_else(|| world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0),
                |a| a.labor_batches);
        let Some(n) = signal.ordered_batches.checked_add(1) else { continue };
        if n > scheduled.min(staffed) { continue; }
        let node = &economy.local[&center];
        let Some(&lot) = line.outputs.get(GOOD) else { continue };
        let mut spot = 0.;
        let enough = line.inputs.iter().all(|(good, qty)| {
            let need = qty.saturating_mul(n).saturating_sub(line.remaining_material_milli(good)).max(0);
            spot += need as f64 * economy.industrial_input_price(&center, good) / 1000.;
            need <= (node.goods[good].inventory * 1000.).floor() as i64
        });
        if !enough { continue; }
        let price = node.goods[GOOD].unit_price() * lot as f64 / 1000.;
        let gross = (price * n as f64).round() as i64;
        let wages = signal.batch_wages * n as f64;
        let pay = wages.round() as i64;
        let surplus = gross - spot.round() as i64 - pay;
        if gross <= 0 || gross > MAX_AMOUNT || surplus < 0 { continue; }
        let backed = node.producer_cash >= (gross as f64).max(wages + surplus as f64)
            && economy.trade_budget(&line.polity, &world.ledger) >= surplus;
        if !backed {
            let account = line.account();
            let ceiling = (7. * price * line.shift_capacity() as f64).round() as i64;
            let next = world.clock.snapshot().total_minutes + MINUTES_PER_DAY;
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
        // Compare independent, feasible starts. Two lines sharing the same
        // shelf cannot both promise its last steel, timber or machine parts.
        let room = rooms.entry(center).or_default();
        *room = room.max(lot as f64 / 1000.);
    }
    rooms
}
