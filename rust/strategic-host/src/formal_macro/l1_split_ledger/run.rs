use super::*;
use crate::formal_save::{read_native_slot, write_native_slot};
use crate::{formal_bootstrap::{InitialWorld, WorldBootstrap}, formal_clock::MINUTES_PER_DAY};
use std::{env, fs::{self, File}, io::BufWriter, path::{Path, PathBuf}};

fn writer(out: &Path, name: &str) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::new(File::options().create_new(true).write(true).open(out.join(name))?))
}

#[derive(Default)]
struct Metrics {
    checked: usize,
    bad: usize,
    raw_bad: usize,
    transit_bad: usize,
    max: f64,
    raw_max: f64,
    transit_max: f64,
    machine_clamp_max: f64,
    unexplained_clamp_rows: usize,
}

fn record_markets(day: i64, opening: Balances, closing: Balances, tape: &Tape,
    output: &mut impl Write, production: &mut BTreeMap<String, [Exact; 3]>,
    metrics: &mut Metrics) -> io::Result<()> {
    let zero = Row::default();
    assert_eq!(opening.len(), closing.len());
    assert!(tape.rows.keys().all(|k| closing.contains_key(k)), "observed posting has no physical account");
    for ((center, good), before) in opening {
        let key = (center, good);
        let after = *closing.get(&key).expect("known market/good");
        let row = tape.rows.get(&key).unwrap_or(&zero);
        let err = row.error(before, after, true);
        let raw = row.error(before, after, false);
        metrics.checked += 1;
        metrics.bad += usize::from(err.abs() > 1e-12);
        metrics.raw_bad += usize::from(raw.abs() > 1e-12);
        metrics.max = metrics.max.max(err.abs());
        metrics.machine_clamp_max = metrics.machine_clamp_max.max(row.0[Kind::MachineClamp as usize].value());
        metrics.unexplained_clamp_rows += usize::from(row.0[Kind::UnexplainedClamp as usize].value() > 0.);
        metrics.raw_max = metrics.raw_max.max(raw.abs());
        if err.abs() > 1e-12 && metrics.bad <= 20 {
            eprintln!("SPLIT residual: D{day} {key:?} adjusted={err:.17e} raw={raw:.17e}, before={before:?} after={after:?}");
        }
        let [a,b,e0,e1,e2,e3,e4] = before;
        let [c,d,f0,f1,f2,f3,f4] = after;
        write!(output, "{day},{},{},{a:.17e},{b:.17e},{e0:.17e},{e1:.17e},{e2:.17e},{e3:.17e},{e4:.17e}", csv(&key.0), csv(&key.1))?;
        for amount in &row.0 { write!(output, ",{:.17e}", amount.value())?; }
        writeln!(output, ",{c:.17e},{d:.17e},{f0:.17e},{f1:.17e},{f2:.17e},{f3:.17e},{f4:.17e},{raw:.17e},{err:.17e}")?;
        for (total, flow) in production.entry(key.1).or_default().iter_mut().zip(&row.0[..3]) {
            total.combine(flow, 1.);
        }
    }
    Ok(())
}

fn record_transit(day: i64, opening: BTreeMap<Key, Exact>, closing: BTreeMap<Key, Exact>,
    tape: &Tape, out: &mut impl Write, metrics: &mut Metrics) -> io::Result<()> {
    let keys: std::collections::BTreeSet<_> = opening.keys().chain(closing.keys())
        .chain(tape.transit.keys().map(|(k, _)| k)).collect();
    for key in keys {
        let mut gross = Exact::default();
        let mut destination = Exact::default();
        let values = [opening.get(key), tape.transit.get(&(key.clone(), "dispatch")),
            tape.transit.get(&(key.clone(), "closed_gross")), tape.transit.get(&(key.clone(), "arrival")),
            tape.transit.get(&(key.clone(), "loss")), tape.transit.get(&(key.clone(), "recipient_inventory")),
            closing.get(key)];
        let [a, b, c, d, e, f, g] = values.map(|v| v.map_or(0., Exact::value));
        for (entry, sign) in values.into_iter().zip([1., 1., -1., 0., 0., 0., -1.]) {
            if let Some(x) = entry { gross.combine(x, sign); }
        }
        for (entry, sign) in values.into_iter().zip([0., 0., 1., -1., -1., -1., 0.]) {
            if let Some(x) = entry { destination.combine(x, sign); }
        }
        let org_sent = tape.transit.get(&(key.clone(), "explicit_org_dispatch")).map_or(0., Exact::value);
        let org_arrived = tape.transit.get(&(key.clone(), "explicit_org_arrival")).map_or(0., Exact::value);
        let gross_error = gross.value();
        let allocation_error = destination.value();
        let err = gross_error.abs().max(allocation_error.abs());
        metrics.transit_bad += usize::from(err > 1e-12);
        metrics.transit_max = metrics.transit_max.max(err);
        writeln!(out, "{day},{},{},{a:.17e},{b:.17e},{c:.17e},{d:.17e},{e:.17e},{f:.17e},{g:.17e},{gross_error:.17e},{allocation_error:.17e},{org_sent:.17e},{org_arrived:.17e}",
            csv(&key.0), csv(&key.1))?;
    }
    Ok(())
}

fn production_report(world: &InitialWorld, out: &Path, production: BTreeMap<String, [Exact; 3]>) -> io::Result<()> {
    let mut file = writer(out, "production.csv")?;
    let mut tonnes = [Exact::default(), Exact::default(), Exact::default()];
    writeln!(file, "commodity,recipe,explicit_primary,generic,recipe_share,primary_share,generic_share")?;
    for (good, split) in production {
        let amounts = split.map(|n| n.value());
        let total = amounts.iter().sum::<f64>();
        let [a, b, c] = amounts;
        let ratio = |q| if total > 0. { format!("{:.17e}", q / total) } else { String::new() };
        writeln!(file, "{},{a:.17e},{b:.17e},{c:.17e},{},{},{}", csv(&good), ratio(a), ratio(b), ratio(c))?;
        for (mass, amount) in tonnes.iter_mut().zip(amounts) {
            mass.add(world.macro_economy().freight_tonnes(&good, amount).expect("physical commodity mass"));
        }
    }
    file.flush()?;
    let [a, b, c] = tonnes.map(|n| n.value());
    let total = a + b + c;
    assert!(total > 0. && total.is_finite());
    let mut file = writer(out, "production-mass.csv")?;
    writeln!(file, "basis,recipe_tonnes,primary_tonnes,generic_tonnes,recipe_share,primary_share,generic_share")?;
    writeln!(file, "catalogue_mass,{a:.17e},{b:.17e},{c:.17e},{:.17e},{:.17e},{:.17e}", a/total,b/total,c/total)?;
    file.flush()
}

// The complete D90 fixture is explicitly invoked alone with its installed
// atlas; ordinary targeted unit tests are not made atlas-dependent.
#[test]
#[ignore = "requires installed formal map and a fresh WWO_SPLIT_LEDGER_DIR"]
fn d90_formal_split_ledger() -> io::Result<()> {
    let map = PathBuf::from(env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let out = PathBuf::from(env::var_os("WWO_SPLIT_LEDGER_DIR").expect("WWO_SPLIT_LEDGER_DIR"));
    fs::create_dir(&out)?;
    let bootstrap = WorldBootstrap::load_from(&map)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    let d45 = out.join("d45.wwob");
    let d90 = out.join("continuous-d90.wwob");
    let mut global_abs = 0_f64;
    let mut global_rel = 0_f64;
    let mut market_file = writer(&out, "market-goods.csv")?;
    let mut lines = writer(&out, "production-lines.ndjson")?;
    let mut ship_file = writer(&out, "transit.csv")?;
    let mut daily = writer(&out, "daily.csv")?;
    writeln!(market_file, "day,market,commodity,opening_shelf,opening_relief,opening_class0,opening_class1,opening_class2,opening_class3,opening_class4,{},closing_shelf,closing_relief,closing_class0,closing_class1,closing_class2,closing_class3,closing_class4,raw_residual,posted_residual", COLUMNS.join(","))?;
    writeln!(ship_file, "day,origin,commodity,opening_gross,dispatch_gross,settled_gross,arrived_net,loss,private_recipient,closing_gross,gross_residual,allocation_residual,explicit_org_dispatch_memo,explicit_org_arrival_memo")?;
    writeln!(daily, "day,markets,goods,cumulative_rows,rows_over_1e_minus_12,raw_rows_over_1e_minus_12,transit_rows_over_1e_minus_12,max_abs,raw_max_abs,transit_max_abs,machine_clamp_max_abs,unexplained_clamp_rows,cash_delta,global_raw_max,global_relative_max")?;
    let mut production = BTreeMap::<String, [Exact; 3]>::new();
    let mut metrics = Metrics::default();
    let economy = world.macro_economy();
    let good_count = economy.trade_catalogue().iter()
        .filter(|id| economy.commodity_info(id).unwrap().1 != "local_service").count();
    assert_eq!(good_count, 65);
    let opening_centers: std::collections::BTreeSet<_> = economy.local.keys().cloned().collect();
    assert!(!opening_centers.is_empty());
    for day in 1..=90 {
        let opening = balances(world.macro_economy());
        let cargo = in_transit(world.macro_economy());
        start(None);
        let result = world.split_ledger_observed_day(day, "split continuous");
        let tape = finish();
        let (abs, rel) = result?;
        global_abs = global_abs.max(abs);
        global_rel = global_rel.max(rel);
        assert_eq!(world.clock().snapshot().total_minutes, day * MINUTES_PER_DAY);
        let economy = world.macro_economy();
        assert!(economy.local.keys().eq(opening_centers.iter()), "the formal stock-center roster changed on D{day}");
        record_markets(day, opening, balances(economy), &tape, &mut market_file, &mut production, &mut metrics)?;
        record_transit(day, cargo, in_transit(economy), &tape, &mut ship_file, &mut metrics)?;
        for line in tape.lines {
            serde_json::to_writer(&mut lines, &serde_json::json!({
                "day":day, "market":line.center, "line":line.line, "commodity":line.good,
                "origin":line.provenance, "quantity":line.output,
                "labor_hours":line.worked, "actual_inputs":line.materials
            }))?;
            writeln!(lines)?;
        }
        let (cash, authorized) = world.ledger().cash_conservation();
        writeln!(daily, "{day},{},{good_count},{},{},{},{},{:.17e},{:.17e},{:.17e},{:.17e},{},{},{abs:.17e},{rel:.17e}",
            economy.local.len(), metrics.checked, metrics.bad, metrics.raw_bad, metrics.transit_bad,
            metrics.max, metrics.raw_max, metrics.transit_max, metrics.machine_clamp_max,
            metrics.unexplained_clamp_rows, cash-authorized)?;
        assert_eq!(cash, authorized, "cash D{day}");
        // Commit the real midpoint from the uninterrupted timeline before continuing.
        if day == 45 { write_native_slot(&d45, &world)?; }
        for w in [&mut market_file, &mut lines, &mut ship_file, &mut daily] { w.flush()?; }
        eprintln!("L1 posting tape D{day} rows={} bad={} raw_bad={} max={:.17e} transit_max={:.17e}",
            metrics.checked, metrics.bad, metrics.raw_bad, metrics.max, metrics.transit_max);
    }
    write_native_slot(&d90, &world)?;
    production_report(&world, &out, production)?;
    assert_eq!(metrics.checked, 90 * opening_centers.len() * good_count);
    assert_eq!(metrics.bad, 0, "posted shelf+relief unexplained max={:.17e}", metrics.max);
    assert_eq!(metrics.unexplained_clamp_rows, 0, "non-machine stock clipping");
    assert_eq!(metrics.transit_bad, 0, "unexplained transit max={:.17e}", metrics.transit_max);
    let expected = fs::read(&d90)?;
    assert!(expected.starts_with(b"WWOB\x02"));
    drop(world);
    let mut world = read_native_slot(&d45, &bootstrap)?;
    let reread = out.join("d45-reencoded.wwob");
    write_native_slot(&reread, &world)?;
    let midpoint = fs::read(&d45)?;
    assert!(midpoint.starts_with(b"WWOB\x02") && midpoint == fs::read(&reread)?);

    let mut replay_daily = writer(&out, "replay-daily.csv")?;
    writeln!(replay_daily, "day,cash_delta,global_raw_max,global_relative_max")?;
    let mut replay = Metrics::default();
    let mut replay_production = BTreeMap::new();
    for day in 46..=90 {
        let opening = balances(world.macro_economy());
        let cargo = in_transit(world.macro_economy());
        start(None);
        let result = world.split_ledger_observed_day(day, "split replay");
        let tape = finish();
        let (abs, rel) = result?;
        global_abs = global_abs.max(abs);
        global_rel = global_rel.max(rel);
        let economy = world.macro_economy();
        assert!(economy.local.keys().eq(opening_centers.iter()));
        record_markets(day, opening, balances(economy), &tape, &mut io::sink(), &mut replay_production, &mut replay)?;
        record_transit(day, cargo, in_transit(economy), &tape, &mut io::sink(), &mut replay)?;
        let (cash, authorized) = world.ledger().cash_conservation();
        assert_eq!(cash, authorized, "cash replay D{day}");
        writeln!(replay_daily, "{day},{},{abs:.17e},{rel:.17e}", cash-authorized)?;
        replay_daily.flush()?;
    }
    assert_eq!(replay.checked, 45 * opening_centers.len() * good_count);
    assert_eq!(replay.bad, 0, "unexplained replay max={:.17e}", replay.max);
    assert_eq!(replay.unexplained_clamp_rows, 0);
    assert_eq!(replay.transit_bad, 0);
    assert!(global_rel <= 1e-12);
    let resumed = out.join("d45-plus-45.wwob");
    write_native_slot(&resumed, &world)?;
    assert!(expected == fs::read(&resumed)?, "continuous D90 and reloaded D45+45 differ");
    eprintln!("L1 split native D45={} D90={} cash_days=90+45 goods={} raw_global={global_abs:e} relative_global={global_rel:e} direct_rows={} replay_rows={}",
              midpoint.len(), expected.len(), good_count, metrics.checked, replay.checked);
    Ok(())
}

#[test]
fn independent_production_paths_remain_distinct() {
    start(Some("market"));
    let empty = std::iter::empty::<(String, f64)>();
    line(None, "modeled barley", "wheat", 3., 2., empty.clone(), true);
    line(None, "farm", "wheat", 4., 5., empty, false);
    line(None, "mill", "wheat", 5., 6., [("flour".to_owned(), 1.)].into_iter(), false);
    let tape = finish();
    let row = &tape.rows[&("market".to_owned(), "wheat".to_owned())];
    assert_eq!([row.0[0].value(), row.0[1].value(), row.0[2].value()], [5., 4., 3.]);
    assert_eq!(row.error([2., 0.], [14., 0.], true), 0.);
}

#[test]
fn storage_roundoff_cannot_absorb_an_unobserved_withdrawal() {
    start(Some("market"));
    mutation(None, "wheat", Kind::Household, 1e-10, 1e9);
    let tape = finish();
    let row = &tape.rows[&("market".to_owned(), "wheat".to_owned())];
    assert_eq!(row.error([1e9, 0.], [1e9, 0.], false), -1e-10);
    assert_eq!(row.error([1e9, 0.], [1e9, 0.], true), 0.);
    assert_eq!(row.error([1e9, 0.], [1e9 - 0.125, 0.], true), 0.125);
}


#[test]
fn non_machine_clamp_is_never_credited() {
    start(Some("market"));
    mutation(None, "wheat", Kind::Industry, 1., 0.5);
    clamp("wheat", 0.5, 1., 0.5);
    let tape = finish();
    let row = &tape.rows[&("market".to_owned(), "wheat".to_owned())];
    assert_eq!(row.0[Kind::UnexplainedClamp as usize].value(), 0.5);
    assert_eq!(row.error([0.5, 0.], [0., 0.], true), -0.5);
}

#[test]
fn direct_supplier_uses_the_formal_process_origin_not_delivery_mode() -> io::Result<()> {
    let catalog = crate::formal_macro::MarketInputs::load(BTreeMap::new())?;
    for id in ["wool", "oilseeds"] {
        assert!(matches!(catalog.direct_primary_posting(catalog.indexes[id]), Some(Kind::Fallback)));
    }
    assert!(matches!(catalog.direct_primary_posting(catalog.indexes["coal"]), Some(Kind::Primary)));
    assert!(catalog.direct_primary_posting(catalog.indexes["steel"]).is_none());
    Ok(())
}
