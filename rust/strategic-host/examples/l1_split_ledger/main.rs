//! Read only: feed MAP_DATA and NEW_DIR to the formal-host observer.
mod ledger;
use ledger::{Account, Exact, Reconciliation};
use serde_json::json;
use std::{collections::{BTreeMap, BTreeSet}, env, fs::{self, File}, io::{self, BufWriter, Write}, path::Path};
use wwo_map_lab::{formal_bootstrap::{InitialWorld, WorldBootstrap},
    formal_clock::MINUTES_PER_DAY, formal_macro::Shipment,
    formal_population::workforce::production_recipes};

type Key = (String, String);
const RECIPE: u8 = 1;
const PRIMARY: u8 = 2;
const GENERIC: u8 = 4;

fn lot_key(world: &InitialWorld, lot: &Shipment) -> Key {
    let market = lot.carriage.as_ref().and_then(|c| c.stock_markets.as_ref().map(|a| &a[0]))
        .unwrap_or(&world.macro_economy().markets()[&lot.origin].id);
    (market.clone(), lot.commodity.clone())
}

fn cargo(world: &InitialWorld) -> BTreeMap<Key, Exact> {
    let mut cargo = BTreeMap::<Key, Exact>::new();
    for lot in world.macro_economy().shipments() {
        cargo.entry(lot_key(world, lot)).or_default().add(lot.units);
    }
    cargo
}

#[derive(Default)]
struct Lots {
    booked: BTreeSet<String>,
    delivered: BTreeSet<String>,
    dispatch: BTreeMap<Key, Exact>,
    arrival: BTreeMap<Key, Exact>,
}

impl Lots {
    fn observe(&mut self, world: &InitialWorld) {
        let economy = world.macro_economy();
        for lot in economy.shipments().iter().chain(economy.last_arrivals()) {
            if self.booked.insert(lot.id.clone()) {
                self.dispatch.entry(lot_key(world, lot)).or_default().add(lot.units);
            }
        }
        for lot in economy.last_arrivals() {
            if self.delivered.insert(lot.id.clone()) {
                self.arrival.entry(lot_key(world, lot)).or_default().add(lot.units);
            }
        }
    }
}

fn candidate_sources(world: &InitialWorld) -> BTreeMap<String, u8> {
    let mut table = BTreeMap::<String, u8>::new();
    for recipe in production_recipes() {
        for output in &recipe.outputs {
            // The formal host separates dairy from the shared livestock recipe.
            let no_material = recipe.inputs.is_empty()
                || recipe.recipe_id == "farm_livestock" && output.commodity_id == "milk";
            *table.entry(output.commodity_id.clone()).or_default() |= if no_material { PRIMARY } else { RECIPE };
        }
    }
    if let Some((_, _, goods)) = world.observer_local_markets().next() {
        for id in goods.keys() { table.entry(id.clone()).or_insert(GENERIC); }
    }
    for (plant, _) in world.industrial_plants() {
        for id in plant.outputs.keys() {
            *table.entry(id.clone()).or_default() |= if plant.inputs.is_empty() { PRIMARY } else { RECIPE };
        }
    }
    table
}

fn invalid(msg: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, msg.into()) }

fn write_json(w: &mut impl Write, row: serde_json::Value) -> io::Result<()> {
    serde_json::to_writer(&mut *w, &row)?;
    writeln!(w)
}

fn open(out: &Path, name: &str) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::new(File::options().create_new(true).write(true).open(out.join(name))?))
}

fn sample(map: &Path, out: &Path) -> io::Result<()> {
    fs::create_dir(out)?;
    let mut world = WorldBootstrap::load_from(map)?.create("british_isles_1900")?;
    let mut markets = open(out, "market-goods.ndjson")?;
    let mut plants = open(out, "plant-lines.ndjson")?;
    let mut transit = open(out, "transit.ndjson")?;
    let mut coverage = open(out, "coverage.csv")?;
    writeln!(coverage, "day,markets,goods,rows,incomplete,cash_difference")?;
    let goods: BTreeSet<String> = world.observer_local_markets().next()
        .ok_or_else(|| invalid("no stock centers"))?.2.keys().filter(|g| {
            world.macro_economy().commodity_info(g).is_some_and(|(_, category, _)| category != "local_service")
        }).cloned().collect();
    if goods.len() != 65 { return Err(invalid("expected 65 physical commodities")); }
    let mut previous: BTreeMap<_, _> = world.industrial_plants().map(|(p, n)| (p.firm(), n)).collect();
    let mut gross_by_evidence = BTreeMap::<String, [Exact; 4]>::new();
    let mut lots = Lots::default();
    lots.observe(&world);
    for day in 1..=90 {
        lots.dispatch.clear();
        lots.arrival.clear();
        let opening: BTreeMap<_, _> = world.observer_local_markets().map(|(m, _, rows)| {
            (m.to_owned(), rows.iter().map(|(g, row)| (g.clone(), row.inventory)).collect::<BTreeMap<_, _>>())
        }).collect();
        let cargo_open = cargo(&world);
        for _ in 0..MINUTES_PER_DAY / 15 {
            world.advance_migrated_domains(15, &BTreeMap::new())?;
            lots.observe(&world);
        }
        if world.clock().snapshot().total_minutes != day * MINUTES_PER_DAY {
            return Err(invalid(format!("formal clock did not reach D{day}")));
        }
        let cargo_close = cargo(&world);
        let all_keys: BTreeSet<_> = cargo_open.keys().chain(lots.dispatch.keys())
            .chain(lots.arrival.keys()).chain(cargo_close.keys()).collect();
        for key in all_keys {
            let qty = |table: &BTreeMap<Key, Exact>| table.get(key).map_or(0., Exact::value);
            let [begin, sent, arrived, end] = [&cargo_open, &lots.dispatch, &lots.arrival, &cargo_close].map(qty);
            let mut gap = Exact::default();
            for amount in [begin, sent, -arrived, -end] { gap.add(amount); }
            write_json(&mut transit, json!({
                "day":day, "source":key.0, "commodity":key.1, "opening_gross":begin,
                "observed_dispatch_gross":sent, "observed_arrival_gross":arrived,
                "closing_gross":end, "unexplained_gross":gap.value()
            }))?;
        }
        let candidates = candidate_sources(&world);
        let mut rows_seen = 0;
        let mut incomplete = 0;
        for (center, unit, rows) in world.observer_local_markets() {
            let warehouse = world.macro_economy().warehouse(center).ok_or_else(|| invalid("no local warehouse"))?;
            for id in &goods {
                let state = &rows[id];
                let start = *opening.get(center).and_then(|b| b.get(id)).ok_or_else(|| invalid("stock centers changed"))?;
                let row = Account { opening: Some(start), closing: Some(state.inventory), ..Account::default() };
                let result = match row.reconcile() {
                    Reconciliation::Incomplete => { incomplete += 1; "incomplete" }
                    Reconciliation::InvalidQuantity => return Err(invalid("invalid stock")),
                    Reconciliation::OutOfBalance { .. } => return Err(invalid("stock ledger difference")),
                    Reconciliation::Balanced { .. } => "balanced",
                };
                let kind = candidates[id];
                let evidence = match kind { RECIPE => 0, PRIMARY => 1, GENERIC => 2, _ => 3 };
                gross_by_evidence.entry(id.clone()).or_default()[evidence].add(state.produced);
                let key = (center.to_owned(), id.clone());
                write_json(&mut markets, json!({
                    "day":day, "stock_center":center, "polity":unit, "commodity":id,
                    "opening_shelf":row.opening, "closing_shelf":row.closing,
                    "recipe_output":row.recipe_output, "explicit_primary_output":row.explicit_primary_output,
                    "generic_output":row.generic_output, "observed_gross_output":state.produced,
                    "catalogue_candidate_mask":kind, "transfer_in":row.transfer_in,
                    "transfer_out":row.transfer_out, "dispatch":row.dispatch, "arrival":row.arrivals,
                    "dispatch_observed_macro_cargo":lots.dispatch.get(&key).map_or(0., Exact::value),
                    "host_reported_imports":state.imports, "industrial_consumption":row.industry,
                    "household_consumption":row.households, "host_reported_household_use":state.consumed,
                    "warehouse_loss":row.warehouse_loss,
                    "host_reported_shelf_and_relief_loss":warehouse.last_day.lost_units.get(id).copied().unwrap_or(0.),
                    "reconciliation":result
                }))?;
                rows_seen += 1;
            }
        }
        if rows_seen != opening.len() * goods.len() { return Err(invalid("stock centers changed after close")); }
        for (plant, completed) in world.industrial_plants() {
            let firm = plant.firm();
            let delta = previous.insert(firm.clone(), completed)
                .and_then(|n| completed.checked_sub(n).filter(|&d| d >= 0));
            write_json(&mut plants, json!({
                "day":day, "firm":firm, "district":plant.district_id.index(), "recipe_at_close":plant.recipe,
                "completed_batches_since_opening":completed, "batches_since_previous_close":delta,
                "inputs_milli_per_batch_at_close":plant.inputs, "outputs_milli_per_batch_at_close":plant.outputs
            }))?;
        }
        let cash_difference = world.market_debug_snapshot(None)?.cash.conservation_difference;
        writeln!(coverage, "{day},{},{},{rows_seen},{incomplete},{}", opening.len(), goods.len(), cash_difference)?;
        if cash_difference != 0 { return Err(invalid(format!("cash discrepancy on D{day}"))); }
        for w in [&mut markets, &mut plants, &mut transit, &mut coverage] { w.flush()?; }
        eprintln!("L1 D{day}: {rows_seen} rows, {incomplete} missing independent legs");
    }
    let mut summary = open(out, "production-coverage.csv")?;
    writeln!(summary, "commodity,recipe_eligible_only,explicit_primary_eligible_only,generic_eligible_only,ambiguous")?;
    let mut masses = [Exact::default(), Exact::default(), Exact::default(), Exact::default()];
    for (good, amounts) in gross_by_evidence {
        let amounts = amounts.map(|n| n.value());
        for (mass, units) in masses.iter_mut().zip(amounts) {
            let tonnes = world.macro_economy().freight_tonnes(&good, units)
                .ok_or_else(|| invalid(format!("no physical mass for {good}")))?;
            mass.add(tonnes);
        }
        let [a, b, c, d] = amounts;
        writeln!(summary, "\"{}\",{a:.17e},{b:.17e},{c:.17e},{d:.17e}", good.replace('"', "\"\""))?;
    }
    summary.flush()?;
    let mut mass = open(out, "production-mass-coverage.csv")?;
    writeln!(mass, "classification,tonnes,share_of_gross_physical_mass")?;
    let quantities = masses.map(|n| n.value());
    let total: f64 = quantities.iter().sum();
    if !total.is_finite() || total <= 0. { return Err(invalid("no valid D90 gross production")); }
    for (label, tonnes) in ["recipe_eligible_only", "explicit_primary_eligible_only",
        "generic_eligible_only", "ambiguous"].into_iter().zip(quantities) {
        writeln!(mass, "{label},{tonnes:.17e},{:.17e}", tonnes / total)?;
    }
    mass.flush()
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [map, out] = args.as_slice() else { return Err(invalid("expected MAP_DATA NEW_DIR")); };
    sample(Path::new(map), Path::new(out))
}
