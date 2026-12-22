//! Run with WWO_FORMAL_MAP_DATA and a fresh WWO_YEAR_DIR:
//! wwo-cargo.ps1 -Command test -CargoArguments ('--lib p493_formal_year -- --ignored --nocapture'.Split(' '))
use super::*;
use crate::formal_bootstrap::freight::FreightState;
use crate::formal_ledger::MonetaryVoucherKind::*;
use std::io::{BufWriter, Write};

// Main connected eleven more commercial centers after the L1 branches split.
// Check every added address and keep the original roster count independently.
fn check_l1_market_roster(world: &InitialWorld) {
    use crate::formal_bootstrap::MarketLayout;
    let markets = &world.macro_economy.local;
    let added = [
        "san_francisco", "rotterdam", "pittsburgh", "barcelona", "genoa", "sao_paulo",
        "baku", "rangoon", "chongqing", "manila", "havana",
    ].map(|city| format!("market:center:place:{city}"));
    assert!(MarketLayout::COMMERCIAL_CENTERS.iter().all(|&id| markets.contains_key(id)));
    assert!(added.iter().all(|id| markets.contains_key(id)));
    assert_eq!(markets.keys().filter(|id| !added.contains(id)).count(), 333);
    assert_eq!(markets.len(), 344);
}

// Count only the opening roster, including during the autonomous year.
// Round down from the 496 British run (15,591 at D90, 51,572 at D365).
const MIN_D90_PLANT_DAYS: usize = 15_000;
const MIN_YEAR_PLANT_DAYS: usize = 50_000;

#[test]
#[ignore = "installed British opening, 90 days with commodity accounts and native replay"]
fn p495_supply_90_days() -> io::Result<()> {
    formal_days(90)
}

#[test]
#[ignore = "requires installed British opening; run explicitly with WWO_FORMAL_MAP_DATA and WWO_YEAR_DIR"]
fn l1_sugar_primaries_formal_d90() -> io::Result<()> {
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(), 9_058);
    check_l1_market_roster(&world);
    let mut book = YearBook::default();
    let mut abs_error = 0_f64;
    let mut sugar = 0_f64;
    let mut sugar_markets = BTreeSet::new();
    let mut factory = 0_usize;
    for day in 1..=90 {
        // Reuse the native day driver and its independent daily money/stock
        // equations (all postings, not inferred balancing residuals).
        assert_eq!(physical_stocks(&world).len(), 65);
        abs_error = abs_error.max(advance_observed(&mut world, day, "L1 sugar", Some(&mut book))?);
        assert_eq!(physical_stocks(&world).len(), 65);
        world.validate_banknotes()?;
        for (center, node) in &world.macro_economy.local {
            let produced = node.goods["sugar"].produced;
            if produced > 0. {
                sugar_markets.insert(center.clone());
                sugar += produced;
            }
        }
        factory += world.industrial_plants().filter(|(plant, _)| {
            world.enterprises.industry_daily_batches.get(&plant.firm()).is_some_and(|&n| n > 0)
        }).count();
        if day == 45 {
            let direct = out.join("l1-sugar-d45.wwob");
            let replay = out.join("l1-sugar-d45-roundtrip.wwob");
            write_native_slot(&direct, &world)?;
            let restored = read_native_slot(&direct, &bootstrap)?;
            write_native_slot(&replay, &restored)?;
            let expected = std::fs::read(&direct)?;
            assert!(expected.starts_with(b"WWOB\x02"));
            assert_eq!(expected, std::fs::read(&replay)?, "D45 native round-trip");
            world = restored;
        }
    }
    assert!(sugar > 0., "the installed formal scenario never exercised the mill");
    assert!(book.max_relative <= 1e-12);
    eprintln!("L1 D90 cash=90/90 goods=65 max_rel={:e} max_abs={abs_error:e} sugar_tonnes={sugar:.6} sugar_markets={} active_factory_days={factory} D45=byte_identical_then_resumed",
        book.max_relative, sugar_markets.len());
    Ok(())
}

#[test]
#[ignore = "installed British opening, 365 autonomous days"]
fn p493_formal_year() -> io::Result<()> {
    formal_days(365)
}

#[test]
#[ignore = "installed British opening, manager payroll and trade after day 100"]
fn p494_merchant_180_days() -> io::Result<()> {
    formal_days(180)
}

#[test]
#[ignore = "installed British opening, retrofit comparison at 90 and 180 days"]
fn p494_b_formal_retrofits() -> io::Result<()> {
    formal_days(180)
}

#[test]
#[ignore = "installed British opening, 180 autonomous days"]
fn p494_formal_reserves() -> io::Result<()> {
    formal_days(180)
}

#[derive(Default)]
struct AnnualGood {
    produced: f64,
    consumed: f64,
    wholesale: f64,
    merchant: f64,
    equipment: f64,
    unmet: f64,
    shortage_market_days: usize,
    waiting: usize,
    closing: f64,
    factory: f64,
    workshop: f64,
}

#[derive(Default)]
pub(super) struct YearBook {
    goods: BTreeMap<String, AnnualGood>,
    lots: BTreeSet<u64>,
    pub(super) max_relative: f64,
}

impl YearBook {
    pub(super) fn record_sales(&mut self, id: &str, wholesale: f64, factory: f64, workshop: f64) {
        let row = self.goods.entry(id.to_owned()).or_default();
        row.wholesale += wholesale;
        row.factory += factory;
        row.workshop += workshop;
    }

    fn close_day(&mut self, world: &InitialWorld) {
        let economy = world.macro_economy();
        for id in economy.trade_catalogue() {
            let row = self.goods.entry(id.to_owned()).or_default();
            row.closing = 0.;
            row.waiting = 0;
            for n in economy.local.values() {
                let g = n.goods[id];
                row.produced += g.produced;
                row.consumed += g.consumed;
                row.unmet += g.unmet;
                row.shortage_market_days += usize::from(g.unmet > 0.);
                row.closing += g.inventory + n.seasonal.private(id) + n.relief_food.get(id).copied().unwrap_or_default();
            }
        }
        for (lot, quantity, equipment) in world.commercial_dispatches() {
            let row = self.goods.get_mut(&lot.good).unwrap();
            if self.lots.insert(lot.id) {
                let units = quantity as f64 / 1000.;
                if equipment { row.equipment += units; } else { row.merchant += units; }
            }
            if !equipment && matches!(lot.state, FreightState::Delivered { .. }) {
                row.waiting += 1;
            }
        }
    }

    fn export(&self, world: &InitialWorld, out: &std::path::Path) -> io::Result<()> {
        let mut file = BufWriter::new(std::fs::File::create_new(out.join("goods.csv"))?);
        writeln!(file, "\u{feff}commodity_id,name_zh,unit_zh,category,produced,local_consumed,cross_market_dispatch,unmet_units,shortage_market_days,delivered_unsold_lots,closing_stock,wholesale_dispatch,merchant_dispatch,equipment_dispatch,factory_netted_inputs,workshop_inputs")?;
        let economy = world.macro_economy();
        for id in economy.trade_catalogue() {
            let (name, category, unit) = economy.commodity_info(id).unwrap();
            let r = &self.goods[id];
            let escape = |s: &str| s.replace('"', "\"\"");
            writeln!(file, "{id},\"{}\",\"{}\",{category},{},{},{},{},{},{},{},{},{},{},{},{}",
                escape(name), escape(unit), r.produced, r.consumed, r.wholesale + r.merchant + r.equipment,
                r.unmet, r.shortage_market_days, r.waiting, r.closing, r.wholesale, r.merchant, r.equipment,
                r.factory, r.workshop)?;
        }
        file.flush()
    }
}

fn formal_days(days: i64) -> io::Result<()> {
    use crate::formal_household::demand::{tier, Tier};
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let (bootstrap, mut world) = installed()?;
    world.validate_banknotes()?;
    assert_eq!(world.banknote_issuers().count(), 55);
    assert!(world
        .banknote_quote("organization:gov_british_isles_1900")
        .is_some());
    let mut daily = BufWriter::new(std::fs::File::create_new(out.join("daily.csv"))?);
    let mut reserves = BufWriter::new(std::fs::File::create_new(out.join("reserves.csv"))?);
    writeln!(daily, "day,elapsed_s,cash,authorized,net_issue,goods,max_error,famine,bought,sold,bulk,orders,delivered,started,switched")?;
    writeln!(reserves, "day,issuer,gold,silver,outstanding,suspension")?;
    let mut bought = BTreeSet::new();
    let mut sold = BTreeSet::new();
    let mut bulk = 0;
    let managers: Vec<_> = world.organizations().filter(|o| o.is_merchant())
        .map(|o| (o.firm.clone().unwrap(), o.principal().unwrap().to_owned())).collect();
    assert_eq!(managers.len(), 5);
    let mut wages = BTreeMap::<String, i64>::new();
    let mut meals = BTreeMap::<String, usize>::new();
    let mut first_arrival = BTreeMap::new();
    let mut partial = BTreeSet::new();
    let mut post_100_days = 0;
    let mut previous = 0;
    let mut active = 0;

    let roster: BTreeMap<_,_> = world.industrial_plants().map(|(p,_)|
        (p.firm(), p.recipe == "machine_works")).collect();
    assert!(roster.len() >= 503);
    let mut plants = BufWriter::new(std::fs::File::create_new(out.join("plants.csv"))?);
    writeln!(plants,"day,operating,missing_material,machinery_operating")?;
    let mut detail = BufWriter::new(std::fs::File::create_new(out.join("plant-days.csv"))?);
    writeln!(detail, "day,firm,recipe,polity,district_id,batches,stop,missing")?;
    let sites: Vec<_> = world.industrial_plants().map(|(p, _)|
        (p.firm(), p.recipe.clone(), p.polity.clone(), p.district_id.index())).collect();
    let mut plant_days = 0usize;
    let mut book = YearBook::default();
    let prices = world.macro_economy.local.values().next().unwrap().goods.clone();
    let mut tiers = [[0_f64; 2]; 2];
    let mut shifts = BTreeSet::new();
    let mut expansions = BTreeSet::new();
    let mut fresh = BTreeMap::<String, (f64, f64)>::new();
    let mut d90 = 0;
    // Keep the exact D90 and D180 observations. Evaluate the milestone
    // assertions after exporting the complete annual ledger.
    let mut d180 = None;
    eprintln!("Joint run {days} days begins");
    let timer = Instant::now();
    {
        let mut missing = BTreeMap::new();
        for (plant, _) in world.industrial_plants() {
            if world.production_method(&plant.firm()).is_none() {
                *missing.entry(&plant.recipe).or_insert(0usize) += 1;
            }
        }
        eprintln!("P494B missing={missing:?}");
    }
    let mut changed = BTreeSet::new();
    let mut opening_quotes = BTreeMap::new();
    for day in 0..=days {
        let opening = world.ledger.base_money();
        let mut net = 0;
        let mut error = 0.;
        if day > 0 {
            // Some vouchers share midnight with the preceding day.
            let start = (day - 1) * MINUTES_PER_DAY;
            let prior = world
                .ledger
                .monetary_vouchers()
                .iter()
                .rev()
                .take_while(|v| v.minute == start)
                .count();
            error = advance_observed(&mut world, day, "494 joint", Some(&mut book))?;
            book.close_day(&world);
            for (center, node) in &world.macro_economy.local {
                if node.crop_shift_hours() > 0. {
                    shifts.insert(center.clone());
                }
                // Same fixed-price baskets as the 495-C British regression.
                for (id, row) in &node.goods {
                    let t = match tier(id) {
                        _ if world.macro_economy.commodity_info(id).unwrap().1 == "local_service" => 0,
                        Some(Tier::Survival) => continue,
                        Some(Tier::Ordinary) => 0,
                        _ => 1,
                    };
                    tiers[t][0] += row.consumed * prices[id].unit_price();
                    tiers[t][1] += row.demanded * prices[id].unit_price();
                }
            }
            for (id, inv) in &world.private_credit().investments {
                if inv.expansion {
                    expansions.insert(id.clone());
                }
            }
            if days == 90 || days == 365 {
                for row in world.macro_economy.last_arrivals() {
                    if crate::formal_macro::fresh_terms(&row.commodity).is_some() {
                        let total = fresh.entry(row.commodity.clone()).or_default();
                        total.0 += row.units;
                        total.1 += row.received_units();
                    }
                }
            }
            let operating = |firm: &str| world.enterprises.industry_daily_batches.get(firm).is_some_and(|x| *x > 0);
            let live = roster.keys().filter(|k| operating(k)).count();
            plant_days += live;
            for (firm, recipe, polity, district) in &sites {
                let batches = world.enterprises.industry_daily_batches.get(firm).copied().unwrap_or(0);
                write!(detail, "{day},{firm},{recipe},{polity},{district},{batches},")?;
                if let Some(stop) = world.stopped_plant_attributions().get(firm) {
                    write!(detail, "{:?},", stop.reason)?;
                    if let Some(a) = &stop.assessment {
                        for (i, m) in a.missing_materials.iter().enumerate() {
                            if i > 0 { write!(detail, "|")?; }
                            write!(detail, "{}", m.good)?;
                        }
                    }
                } else {
                    write!(detail, ",")?;
                }
                writeln!(detail)?;
            }
            detail.flush()?;
            let machines = roster.iter().filter(|(k,m)| **m && operating(k)).count();
            let missing = world.stopped_plant_attributions().iter().filter(|(k,s)|
                roster.contains_key(k.as_str()) && s.reason == crate::formal_macro::StopReason::MissingMaterials).count();
            writeln!(plants,"{day},{live},{missing},{machines}")?;
            plants.flush()?;
            if day == 90 { d90 = plant_days; }
            for v in world
                .ledger
                .monetary_vouchers()
                .iter()
                .skip_while(|v| v.minute < start)
                .skip(prior)
            {
                match v.kind {
                    CurrencyIssuance => {
                        assert!(v.id.starts_with("issuance:reserve_conversion:"), "{}", v.id);
                        net += v.amount;
                    }
                    CurrencyRetirement => net -= v.amount,
                    BankDepositCreation => {}
                }
            }
            world.validate_banknotes()?;
            assert_eq!(world.banknote_issuers().count(), 55);
        }
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(
            opening + net,
            world.ledger.base_money(),
            "issuance day {day}"
        );
        assert_eq!(cash, i128::from(world.ledger.base_money()));
        assert_eq!(cash, authorized);
        let goods = physical_stocks(&world).len();
        assert_eq!(goods, 65);
        for id in world.banknote_issuers() {
            let q = world.banknote_quote(id).unwrap();
            let first = opening_quotes.entry(id.to_owned()).or_insert(q);
            if q.outstanding != first.outstanding && q.gold_cover_bp != first.gold_cover_bp {
                changed.insert(id.to_owned());
            }
            writeln!(
                reserves,
                "{day},{id},{},{},{},{:?}",
                q.reserves.gold, q.reserves.silver, q.outstanding, q.suspension
            )?;
        }
        for (firm, person) in &managers {
            let earned = world.ledger.personal_receipts(person).filter(|r| r.incoming && r.kind == "wage"
                && r.minute == day * MINUTES_PER_DAY && r.reference.ends_with(&format!(":manager:{firm}")))
                .map(|r| r.amount).sum::<i64>();
            *wages.entry(firm.clone()).or_default() += earned;
            let fed = world.person_livelihood(person).and_then(|p| p.last_day)
                .is_some_and(|d| d.food_received_milli >= d.food_required_milli);
            *meals.entry(firm.clone()).or_default() += usize::from(fed);
        }
        active = managers.iter().filter(|(firm, person)| {
            world.current_place(person).is_some() && world.work.merchant_manager(firm) == Some(person.as_str())
        }).count();
        if day == 100 || day == 180 {
            eprintln!("494A day={day} manager_pay={wages:?} fed_days={meals:?}");
        }
        let mut waiting = 0;
        let mut untouched = 0;
        let mut old = 0;
        for lot in world.arbitrage_lots() {
            if lot.has_partial_sale() { partial.insert(lot.id); }
            if matches!(lot.state, FreightState::Delivered { .. }) {
                waiting += 1;
                untouched += usize::from(!lot.has_partial_sale());
                let arrived = first_arrival.entry(lot.id).or_insert(day);
                old += usize::from(*arrived <= 150);
            }
            bought.insert(lot.id);
            if matches!(lot.state, FreightState::Sold { .. })
                && sold.insert(lot.id)
                && matches!(
                    lot.good.as_str(),
                    "wheat" | "rice" | "sugar" | "coal" | "steel" | "kerosene"
                )
            {
                bulk += 1;
            }
        }
        if day > 100 && bought.len() > previous { post_100_days += 1; }
        previous = bought.len();
        eprintln!("494A day={day} managers={active} bought={} sold={} buying_days_after_100={post_100_days} delivered_unsold={waiting} zero_fills={untouched} waiting_since_150={old} partial_lots={}",
            bought.len(), sold.len(), partial.len());
        let famine = world
            .macro_economy
            .local
            .values()
            .map(|n| n.famine_deaths)
            .sum::<u64>();
        let (orders, delivered, started, switched) = world.retrofit_counts();
        if matches!(day, 0 | 90 | 180 | 365) {
            let mut classes = [0_u64; 5];
            for (pool, count) in world.population.resident_pools() {
                for (sum, n) in classes.iter_mut().zip(world.population.market_classes(pool, count)) {
                    *sum += n;
                }
            }
            let fill = tiers.map(|[q, d]| q / d.max(1.));
            let projects: Vec<_> = world.construction_records()
                .map(|r| (&r.project.id, r.project.kind, r.phase())).collect();
            eprintln!("D{day} classes={classes:?} fill={fill:?} shifted_markets={} equipment_expansions={} projects={projects:?}",
                shifts.len(), expansions.len());
        }
        if day == 15 {
            let slot = out.join("p494_day15.wwob");
            write_native_slot(&slot, &world)?;
        }
        if day == 30 {
            let slot = out.join("p494_day15.wwob");
            eprintln!("WWOB v2 replay begins");
            let mut restored = read_native_slot(&slot, &bootstrap)?;
            for n in 16..=30 { advance(&mut restored,n,"494 replay")?; }
            let direct = out.join("p494_day30.wwob");
            let replay = out.join("p494_day30_replay.wwob");
            write_native_slot(&direct,&world)?;
            write_native_slot(&replay,&restored)?;
            let expected = std::fs::read(&direct)?;
            assert!(expected.starts_with(b"WWOB\x02"));
            assert_eq!(std::fs::read(&replay)?,expected,"15+15 differs");
            eprintln!("WWOB v2 15+15 identical, {} bytes", expected.len());
        }
        if day == 180 {
            world.check_492_reload(&bootstrap)?;
            eprintln!("WWOB D180 full reload OK");
            let eligible = world.banknote_issuers().filter(|id|
                crate::formal_bootstrap::finance::banknotes::subscription_eligible(id))
                .collect::<Vec<_>>();
            let moving = eligible.iter().filter(|&&id| changed.contains(id)).count();
            eprintln!("D180 dynamic issuers={}/55 K/G/Q={moving}/{}", changed.len(), eligible.len());
            d180 = Some((changed.len(), eligible.len(), moving, world.reserve_totals(), active,
                post_100_days, !partial.is_empty(), wages.clone()));
        }
        if matches!(day, 90 | 180 | 365) {
            world.validate_kits()?;
            world.validate_retrofits()?;
            let shares = world.private_credit().retrofit_loans().count();
            let loans = world
                .private_credit()
                .retrofit_loans()
                .map(|l| l.order())
                .collect::<BTreeSet<_>>()
                .len();
            eprintln!("P494B day={day} loans={loans} shares={shares} orders={orders} delivered={delivered} started={started} switched={switched}");
        }
        writeln!(daily, "{day},{:.3},{cash},{authorized},{net},{goods},{error:e},{famine},{},{},{bulk},{orders},{delivered},{started},{switched}",
            timer.elapsed().as_secs_f64(), bought.len(), sold.len())?;
        if day % 30 == 0 || day == days {
            eprintln!("reserves day={day} changed={} (subscribed metal, redeemed metal, cleared, fiscal draws, bank face, personal face)={:?}", changed.len(),world.reserve_totals());
        }
        reserves.flush()?;
        daily.flush()?;
    }
    book.export(&world, &out)?;
    eprintln!("Joint run {days} days ends");
    eprintln!("D90 plant-days={d90} year={plant_days} max_relative={:e}", book.max_relative);
    eprintln!("494A manager_pay={wages:?} fed_days={meals:?}");
    if days == 90 || days == 365 {
        eprintln!("Fresh arrivals (loaded, received) = {fresh:?}");
    }
    assert!(d90 >= MIN_D90_PLANT_DAYS, "D90 operating plant-days {d90} below {MIN_D90_PLANT_DAYS}");
    if days == 90 {
        return Ok(());
    }
    assert!(wages.values().all(|paid| *paid > 0));
    assert_eq!(active, 5);
    assert!(post_100_days > 0);
    assert!(!partial.is_empty());
    let (changed_at_180, eligible, moving, totals, active_at_180, buying, partial_sales, pay) = d180.unwrap();
    assert!(pay.values().all(|paid| *paid > 0));
    assert_eq!(active_at_180, 5);
    assert!(buying > 0);
    assert!(partial_sales);
    let (subscriptions, redemptions, cleared, _, _, _) = totals;
    assert!(subscriptions > 0 && redemptions > 0 && cleared > 0);
    // Only K/G/Q can take subscriptions. Others can move through
    // redemption and clearing, but need not transact within 180 days.
    assert_eq!(eligible, 13);
    assert_eq!(moving, eligible);
    assert!(changed_at_180 >= 35, "D180 dynamic issuers {changed_at_180}/55");
    if days == 365 {
        assert!(plant_days >= MIN_YEAR_PLANT_DAYS,
            "annual operating plant-days {plant_days} below {MIN_YEAR_PLANT_DAYS}");
    }
    Ok(())
}

/// Test the published asset figures against the 493 formal opening, not a
/// made-up light fixture. The legacy quote remains independent of the label.
#[test]
#[ignore = "requires installed formal data; run with WWO_FORMAL_MAP_DATA"]
fn build494_formal_opening_credit() -> io::Result<()> {
    use crate::formal_bootstrap::finance::banknotes::SovereignRating::*;
    let (_, world) = installed()?;
    let table: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../data/formal/build494/credit.json"
    ))?;
    assert_eq!(table.len(),45);
    let mut seen = BTreeSet::new();
    for row in table {
        let key = row["issuer"].as_str().unwrap();
        let id = format!("organization:gov_{key}");
        assert!(seen.insert(id.clone()));
        let quote = world.banknote_quote(&id).expect(key);
        assert_eq!([quote.reserves.gold,quote.reserves.silver,quote.outstanding],
            ["gold","silver","circulating"].map(|k| row[k].as_i64().unwrap()), "{key}");
        let expected = match row["expected"].as_str().unwrap() {
            "AAA"=>Aaa,"AA+"=>AaPlus,"AA"=>Aa,"A+"=>APlus,"A"=>A,"BBB"=>Bbb,
            "B*"=>DomesticB,"NR"=>Nr,_=>panic!("invalid credit fixture"),
        };
        assert_eq!(world.banknote_sovereign_rating(&id), Some(expected), "{key}");
    }
    for id in world.banknote_issuers().filter(|&id| !seen.contains(id)) {
        assert_eq!(world.banknote_sovereign_rating(id), Some(Unissued), "{id}");
    }
    assert_eq!(world.banknote_issuers().count(),55);
    world.validate_banknotes()
}

#[test]
fn build494_opening_plan_data() -> io::Result<()> {
    use serde_json::Value;
    fn check(data: &str, key: &str, n: usize) -> io::Result<Vec<Value>> {
        let rows: Vec<Value> = serde_json::from_str(data)?;
        assert_eq!(rows.len(), n);
        assert_eq!(rows.iter().map(|r| r[key].as_str().unwrap()).collect::<BTreeSet<_>>().len(),n);
        Ok(rows)
    }
    let markets = check(include_str!("../../../data/formal/build494/market.json"),"market_id",331)?;
    let hubs = check(include_str!("../../../data/formal/build494/hubs.json"),"city",77)?;
    let stations = check(include_str!("../../../data/formal/build494/station.json"),"city",42)?;
    let _ = check(include_str!("../../../data/formal/build494/coordinates.json"),"name",9)?;
    let plants = check(include_str!("../../../data/formal/build494/firms.json"),"firm",138)?;
    let budgets = check(include_str!("../../../data/formal/build494/wages.json"),"firm",348)?;
    let nodes: BTreeMap<_,_> = markets.iter().chain(&hubs)
        .map(|row| (row["city"].as_str().unwrap(),row)).collect();
    assert_eq!(nodes.len(),369);
    for (tier,count) in [(1,72),(2,249),(3,48)] {
        assert_eq!(nodes.values().filter(|r| r["tier"] == tier).count(),count);
    }
    for (evidence,count) in [("E",243),("H",68),("U",58)] {
        assert_eq!(nodes.values().filter(|r| r["evidence"] == evidence).count(),count);
    }
    assert!(stations.iter().all(|r| r["dispatch_authorized"] == false));
    assert_eq!(stations.iter().map(|r| r["old_km"].as_f64().unwrap()).fold(0.0,f64::max),197.2);
    assert_eq!(stations.iter().map(|r| r["offset_km"].as_f64().unwrap()).fold(0.0,f64::max),2.10);
    for (group,count) in [("R",29),("D",12),("T",51),("M",9),("U",36),("H",1)] {
        assert_eq!(plants.iter().filter(|r| r["group"] == group).count(),count);
    }
    assert_eq!(plants.iter().filter(|r| r["days"] == 0).count(),80);
    assert_eq!(budgets.iter().filter(|r| r["cash"] == 0).count(),72);
    assert_eq!(budgets.iter().filter(|r| r["cash"] == 0 &&
        r["baseline_d1_batches"].as_i64().unwrap() > 0).count(),63);
    for row in &budgets {
        assert_eq!(row["wage"].as_i64().unwrap() - row["cash"].as_i64().unwrap(),
            row["unbacked_gap"].as_i64().unwrap());
    }
    Ok(())
}

#[test]
#[ignore = "installed 331-market world, 90 autonomous days"]
fn build494_formal_90_days() -> io::Result<()> {
    use crate::formal_macro::StopReason;
    let (bootstrap, mut world) = installed()?;
    print_494_d0_inputs(&world)?;
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let path = out.join("p494_daily.csv");
    let mut report = BufWriter::new(std::fs::File::create_new(path)?);
    writeln!(report,"day,opening_roster,operating,missing_material,machinery_operating,cash,cash_authorized,max_inventory_error")?;
    let roster: BTreeMap<_,_> = world.industrial_plants().map(|(p,_)|
        (p.firm(), p.recipe == "machine_works")).collect();
    assert!(roster.len() >= 503);
    let balances = world.currency_balances();
    let mut save = None;
    let mut operating_plant_days = 0usize;
    for day in 1..=90 {
        let error = advance(&mut world, day, "494")?;
        world.validate_banknotes()?;
        assert_eq!(world.currency_balances(), balances, "currency at {day}");
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(cash, authorized, "cash at {day}");
        assert_eq!(cash, i128::from(world.ledger.base_money()), "base money at {day}");
        assert_eq!(physical_stocks(&world).len(),65, "goods at {day}");
        let operating = |firm: &str| world.enterprises.industry_daily_batches.get(firm).is_some_and(|x| *x > 0);
        let live = roster.keys().filter(|k| operating(k)).count();
        operating_plant_days += live;
        let machines = roster.iter().filter(|(k,m)| **m && operating(k)).count();
        let missing = world.stopped_plant_attributions().iter().filter(|(k,s)|
            roster.contains_key(k.as_str()) && s.reason == StopReason::MissingMaterials).count();
        writeln!(report,"{day},{},{live},{missing},{machines},{cash},{authorized},{error:e}",roster.len())?;
        report.flush()?;
        if day == 15 {
            let slot = out.join("p494_day15.wwob");
            write_native_slot(&slot,&world)?;
            save = Some(slot);
        }
        if day == 30 {
            let slot = save.take().expect("day 15 save");
            let mut restored = read_native_slot(&slot,&bootstrap)?;
            for n in 16..=30 { advance(&mut restored,n,"494 replay")?; }
            let direct = out.join("p494_day30.wwob");
            let replay = out.join("p494_day30_replay.wwob");
            write_native_slot(&direct,&world)?;
            write_native_slot(&replay,&restored)?;
            let expected = std::fs::read(&direct)?;
            assert!(expected.starts_with(b"WWOB\x02"));
            assert_eq!(std::fs::read(&replay)?,expected,"15+15 differs");
        }
    }
    assert!(
        operating_plant_days >= MIN_D90_PLANT_DAYS,
        "D90 operating plant-days {operating_plant_days} below {MIN_D90_PLANT_DAYS}"
    );
    Ok(())
}

#[test]
#[ignore = "requires installed formal data; read-only first-lot probes"]
fn build494_formal_opening_first_lots() -> io::Result<()> {
    let (_, mut world) = installed()?;
    let opening = world.ledger.cash_conservation();
    let metals = world.currency_balances();
    let goods = physical_stocks(&world);
    let rows = world.build494_quote_first_lots()?;
    assert_eq!(rows.len(),13);
    let mut unique = BTreeSet::new();
    for row in rows {
        assert!(unique.insert(row.firm.clone()));
        match row.status {
            "QUOTED_NOT_RESERVED" => {
                assert!(row.seller.is_some());
                assert!(row.cost.is_some_and(|c| c > 0));
                assert!(row.arrival_minute.is_some_and(|t| t > 0));
            }
            _ => assert!(row.seller.is_none() && row.cost.is_none() && row.arrival_minute.is_none()),
        }
        eprintln!("{row:?}");
    }
    assert_eq!(world.ledger.cash_conservation(),opening);
    assert_eq!(world.currency_balances(),metals);
    assert_eq!(physical_stocks(&world),goods);
    Ok(())
}

#[test]
#[ignore = "requires installed formal data; read-only legal payer and senior cash audit"]
fn build494_formal_opening_paychecks() -> io::Result<()> {
    let (_, world) = installed()?;
    let baseline = world.ledger.cash_conservation();
    let capacities = world.build494_opening_paycheck_capacity()?;
    assert_eq!(capacities.len(),348);
    let mut accounts = BTreeMap::<_,i64>::new();
    assert_eq!(capacities.iter().filter(|r|r.historical_zero_cash_but_worked).count(),63);
    let mut firm_keys = BTreeSet::new();
    for r in capacities {
        assert!(firm_keys.insert(r.firm));
        assert!((0..=7).contains(&r.days_observed));
        assert_eq!(r.own_cash_observed_capacity,r.nominal_wage*r.days_observed/7);
        if let Some(payer) = r.payer {
            *accounts.entry(payer).or_default() += r.own_cash_observed_capacity;
        } else {
            assert_eq!(r.own_cash_observed_capacity,0);
        }
    }
    for (account,_,free) in world.ledger.cash_accounts() {
        if let Some(assigned) = accounts.remove(account) {
            assert!(assigned <= free, "{account} duplicated in planning");
        }
    }
    assert!(accounts.is_empty());
    assert_eq!(world.ledger.cash_conservation(),baseline);
    Ok(())
}

fn print_494_d0_inputs(world: &InitialWorld) -> io::Result<()> {
    let root = std::fs::canonicalize(PathBuf::from(
        std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA")
    ))?;
    let catalogue: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../data/world_map/cities.json"
    ))?;
    let city = catalogue["cities"].as_array().expect("city catalogue")
        .iter().find(|row| row["id"].as_str() == Some("istanbul")).expect("Istanbul city");
    let display: [f64; 2] = serde_json::from_value(city["lon_lat"].clone())?;
    let freight = world.transport.network().node_coordinates("place:istanbul");
    let seat = world.administrative_opening.places.get("place:istanbul").map(|id|id.index());
    let bourges = world.transport.freight_terminal("place:bourges");
    let uk = world.banknote_quote("organization:gov_british_isles_1900");
    eprintln!("494 INPUTS root={} Istanbul display={display:?} freight={freight:?} seat={seat:?}; Bourges={bourges:?}; UK old quote={uk:?}", root.display());
    Ok(())
}


#[test]
#[ignore = "installed Build 494 distinctive opening anchors and legacy UK quote"]
fn build494_formal_d0_sentinels() -> io::Result<()> {
    use crate::formal_bootstrap::finance::banknotes::{Rating, SovereignRating};
    let (_, mut world) = installed()?;
    print_494_d0_inputs(&world)?;
    let uk = "organization:gov_british_isles_1900";
    let quote = world.banknote_quote(uk).expect("UK quote");
    assert_eq!((quote.rating, quote.price_bp, quote.reserves.gold, quote.reserves.silver, quote.outstanding),
        (Rating::B, 9579, 5452, 1362, 7904));
    assert_eq!(world.banknote_sovereign_rating(uk),Some(SovereignRating::Aaa));
    assert_eq!(world.administrative_opening.places["place:istanbul"].index(),8459);
    let catalogue: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../data/world_map/cities.json"
    ))?;
    let city = catalogue["cities"].as_array().expect("city catalogue")
        .iter().find(|row| row["id"].as_str() == Some("istanbul")).expect("Istanbul city");
    assert_eq!(city["lon_lat"], serde_json::json!([28.974277, 41.017602]));
    let legacy = Some([28.5, 41.1]);
    assert_eq!(world.sources().places()["place:istanbul"].lon_lat, legacy);
    assert_eq!(world.transport.network().node_coordinates("place:istanbul"), legacy);
    let stations: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../data/formal/build494/station.json"
    ))?;
    let mut cross_city = 0;
    let mut same_city_aliases = 0;
    for row in stations {
        let city = row["city"].as_str().expect("station city");
        let legacy = row["legacy"].as_str().expect("legacy terminal");
        assert_eq!(row["dispatch_authorized"].as_bool(), Some(false), "new connector at {city}");
        let place = format!("place:{city}");
        let terminal = world.transport.freight_terminal(&place).unwrap();
        if city == "cordoba" {
            assert_eq!(terminal, legacy);
        } else {
            assert_eq!(terminal, format!("station:fr:{city}"));
            let net = world.transport.network();
            assert!(crate::transport::map_data::distance_km(
                net.node_coordinates(&place).unwrap(), net.node_coordinates(terminal).unwrap()
            ) <= 5.);
            let rail = crate::transport::ModeSet::only(crate::transport::TransportMode::Rail);
            let trip = world.transport.quote_service(&place, "place:paris", rail, 1, 0,
                crate::transport::operations::Traffic::Trade)
                .unwrap_or_else(|e| panic!("local freight at {city}: {e}"));
            assert!(trip.arrival_minute() > 0);
        }
        if row["old_km"].as_f64().expect("old offset") > 5.0 {
            cross_city += 1;
        } else {
            assert_eq!(city, "cordoba");
            same_city_aliases += 1;
        }
    }
    assert_eq!((cross_city, same_city_aliases), (41, 1));
    assert_eq!(world.industrial_plants().count(), 630);
    let mut upstream = BTreeMap::new();
    for (plant, _) in world.industrial_plants() {
        let firm = plant.firm();
        let pm = world.production_method(&firm).unwrap_or_else(|| panic!("missing PM {firm}"));
        assert_eq!(pm.current_id(), plant.recipe, "{firm}");
        if matches!(plant.recipe.as_str(), "sawmill" | "coke_works" | "cement_works") {
            *upstream.entry(plant.recipe.as_str()).or_insert(0usize) += 1;
        }
    }
    eprintln!("D0 upstream base PMs {upstream:?}");
    let politics: serde_json::Value = serde_json::from_str(include_str!(
        "../../../data/world_map/historical/political_units_1900.json"
    ))?;
    let mut capitals = 0;
    for unit in politics["units"].as_array().unwrap() {
        let id = unit["id"].as_str().unwrap();
        if unit["status"] != "sovereign" && id != "cshapes_gw_850" { continue; }
        let seat = world.transport.network().market_capital(id).unwrap();
        let (key, _, _) = world.observer_local_markets().find(|(key, unit, _)| {
            *unit == id && key.strip_prefix("market:center:").is_some_and(|place| {
                world.transport.network().routing_node(place) == Some(seat)
            })
        }).unwrap_or_else(|| panic!("missing capital {id} {seat}"));
        assert_eq!(world.market_tier(key), Some(1), "{id} {seat}");
        assert!(world.macro_economy.local[key].residents_served > 0., "{key}");
        if id != "cshapes_gw_850" { capitals += 1; }
    }
    assert_eq!(capitals, 53);
    for city in ["kolkata", "bombay", "montreal", "toronto"] {
        assert_eq!(world.market_tier(&format!("market:center:place:{city}")), Some(1));
    }
    assert_eq!(world.observer_local_markets().filter(|(key,unit,_)|
        *unit == "country_fra" && key.starts_with("market:center:")).count(), 26);
    Ok(())
}

// Uses the same installed opening and formal close as the existing year test,
// without the extra factory-throughput acceptance thresholds.
#[test]
#[ignore = "installed British opening: complete wage ledger D45 readback and D90"]
fn l1_wages_formal_90_days() -> io::Result<()> {
    // The old harness's 331-market roster is intentionally unchanged.
    // Run this audit against the full current main catalogue instead.
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(), 9058);
    check_l1_market_roster(&world);
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let slot = out.join("l1_wages_day45.wwob");
    let roundtrip = out.join("l1_wages_day45_roundtrip.wwob");
    let stable = world.ledger.cash_by_other_currency().into_iter()
        .map(|(denomination, balance)| (denomination.to_owned(), balance)).collect::<BTreeMap<_, _>>();
    let foreign = stable.iter().map(|(id, amount)| (id.as_str(), *amount)).collect::<BTreeMap<_, _>>();
    for day in 1..=90 {
        advance(&mut world, day, "l1 wage")?;
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(cash, authorized, "cash versus authorized issuance on day {day}");
        assert_eq!(cash, i128::from(world.ledger.base_money()), "cash versus base on day {day}");
        assert_eq!(world.ledger.cash_by_other_currency(), foreign, "other denominations on day {day}");
        // Validate total specie and each issuer's exact outstanding bearer
        // balances. Legal reserve subscriptions and positions can change.
        world.validate_banknotes()?;
        assert!(world.macro_economy.check_background_wages()? > 0, "no background work on day {day}");
        if day == 45 {
            write_native_slot(&slot, &world)?;
            let restored = read_native_slot(&slot, &bootstrap)?;
            write_native_slot(&roundtrip, &restored)?;
            assert!(std::fs::read(&slot)? == std::fs::read(&roundtrip)?, "D45 save and restore differ");
            eprintln!("L1-3 D45 native roundtrip byte-identical");
            world = restored;
        }
    }
    eprintln!("L1-3: D90 90/90 currency balances; D45 native roundtrip byte-identical");
    Ok(())
}

#[test]
#[ignore = "requires installed opening atlas and WWO_YEAR_DIR for native 45+45 replay"]
fn formal_bridge_wwob_45_plus_45() -> io::Result<()> {
    let root = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let bootstrap = WorldBootstrap::load_from(&root)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    let count = world.macro_economy.local.len();
    assert!(count >= 331, "require installed global markets, found {count}");
    let mut stats = YearBook::default();
    let run = |world: &mut InitialWorld, lo, hi, label, stats: &mut YearBook| -> io::Result<f64> {
        let mut max_abs = 0.0_f64;
        for day in lo..=hi {
            max_abs = max_abs.max(advance_observed(world, day, label, Some(stats))?);
            world.validate_banknotes()?;
            assert_eq!(physical_stocks(world).len(), 65);
        }
        Ok(max_abs)
    };

    let pre = run(&mut world, 1, 45, "PM bridge opening", &mut stats)?;
    let checkpoint = out.join("pm-bridge-d45.wwob");
    write_native_slot(&checkpoint, &world)?;
    let mut resumed = read_native_slot(&checkpoint, &bootstrap)?;
    let immediate = out.join("pm-bridge-d45-readback.wwob");
    write_native_slot(&immediate, &resumed)?;
    let d45 = std::fs::read(&checkpoint)?;
    assert!(d45.starts_with(b"WWOB\x02"));
    assert!(std::fs::read(immediate)? == d45, "D45 re-encode mismatch");

    let direct = run(&mut world, 46, 90, "PM bridge uninterrupted", &mut stats)?;
    let a = out.join("pm-bridge-d90.wwob");
    write_native_slot(&a, &world)?;
    drop(world);
    let replay = run(&mut resumed, 46, 90, "PM bridge read-back", &mut stats)?;
    let b = out.join("pm-bridge-d90-resumed.wwob");
    write_native_slot(&b, &resumed)?;
    let d90 = std::fs::read(&a)?;
    assert!(d90.starts_with(b"WWOB\x02"));
    assert!(std::fs::read(b)? == d90, "D45 + 45 replay differs");
    println!("PM_BRIDGE markets={count} d45_bytes={} d90_bytes={} cash_zero_days=90 replay_zero_days=45 goods=65 max_relative={:e} max_raw={:e}",
        d45.len(), d90.len(), stats.max_relative, pre.max(direct).max(replay));
    Ok(())
}

#[test]
#[ignore = "requires WWO_FORMAL_MAP_DATA and a fresh WWO_YEAR_DIR"]
fn pop_ethos_formal_45_plus_45() -> io::Result<()> {
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut direct = bootstrap.create("british_isles_1900")?;
    let mut measure = YearBook::default();
    let mut raw = 0_f64;
    let mut run = |world: &mut InitialWorld, range: std::ops::RangeInclusive<i64>, path| -> io::Result<()> {
        for day in range {
            assert_eq!(physical_stocks(world).len(), 65, "{path} D{day}");
            raw = raw.max(advance_observed(world, day, path, Some(&mut measure))?);
            let (cash, authorized) = world.ledger.cash_conservation();
            assert_eq!(cash, authorized, "{path} D{day}");
            world.validate_banknotes()?;
        }
        Ok(())
    };
    assert!(direct.population.resident_pools().all(|(pool, _)| direct.population.ethos().profile(pool).is_none()));
    run(&mut direct, 1..=45, "ethos-continuous")?;
    let pool_count = direct.population.resident_pools()
        .filter(|(pool, _)| direct.population.ethos().profile(pool).is_some()).count();
    assert!(pool_count > 0, "monthly population review was not reached");
    for region in ["united_states_1900", "german_empire", "empire_of_japan"] {
        assert!(direct.population.resident_pools().any(|(pool, _)|
            direct.population.pool_in_scope(pool, region)
                && direct.population.ethos().profile(pool).is_some()),
            "no settled ethos in {region}");
    }
    let checkpoint = out.join("ethos_d45.wwob");
    write_native_slot(&checkpoint, &direct)?;
    let mut replay = read_native_slot(&checkpoint, &bootstrap)?;
    assert_eq!(direct.population.ethos(), replay.population.ethos());
    let readback = out.join("ethos_d45_readback.wwob");
    write_native_slot(&readback, &replay)?;
    let original_d45 = std::fs::read(&checkpoint)?;
    assert!(original_d45.starts_with(b"WWOB\x02"));
    assert!(std::fs::read(&readback)? == original_d45, "D45 immediate readback differs");

    run(&mut direct, 46..=90, "ethos-continuous")?;
    run(&mut replay, 46..=90, "ethos-replay")?;
    assert_eq!(direct.population.ethos(), replay.population.ethos());
    let day90 = out.join("ethos_d90.wwob");
    let day90_replay = out.join("ethos_d90_replay.wwob");
    write_native_slot(&day90, &direct)?;
    write_native_slot(&day90_replay, &replay)?;
    let original_d90 = std::fs::read(&day90)?;
    assert!(original_d90.starts_with(b"WWOB\x02"));
    assert!(std::fs::read(&day90_replay)? == original_d90, "D90 continuous and D45+45 replay differ");
    eprintln!("ETHOS FORMAL 135 days, cash difference=0, 65 physical goods, max normalized={:e} max raw={raw:e}; D45 bytes={}, D90 bytes={}, D45 ethos pools={pool_count}",
        measure.max_relative, original_d45.len(), original_d90.len());
    Ok(())
}

#[test]
#[ignore = "installed physical atlas and a fresh WWO_YEAR_DIR"]
fn batch2_installed_d90_plus_45() -> io::Result<()> {
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let data = PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").expect("WWO_FORMAL_MAP_DATA"));
    let bootstrap = WorldBootstrap::load_from(&data)?;
    let mut world = bootstrap.create("british_isles_1900")?;
    assert_eq!(world.administrative_opening.market_regions.len(),9058);
    assert_eq!(world.macro_economy.local.len(),344);
    let metal = world.currency_balances();
    let run = |world: &mut InitialWorld, from, through, label| -> io::Result<()> {
        let mut book = YearBook::default();
        let mut raw = 0.0_f64;
        for day in from..=through {
            raw=raw.max(advance_observed(world,day,label,Some(&mut book))?);
            world.validate_banknotes()?;
            assert_eq!(world.currency_balances(),metal);
            assert_eq!(physical_stocks(world).len(),65);
            let (cash,authorized)=world.ledger.cash_conservation();
            assert_eq!(cash,authorized); assert_eq!(cash,i128::from(world.ledger.base_money()));
        }
        eprintln!("BATCH2 {label} D{from}-D{through} max_relative={:e} max_raw={:e}",book.max_relative,raw);
        Ok(())
    };
    run(&mut world,1,45,"first")?;
    let mid=out.join("batch2_d45.wwob");
    write_native_slot(&mid,&world)?;
    run(&mut world,46,90,"continuous-second")?;
    let direct=out.join("batch2_d90.wwob");
    write_native_slot(&direct,&world)?; drop(world);
    let mut replay=read_native_slot(&mid,&bootstrap)?;
    run(&mut replay,46,90,"continued")?;
    let replayed=out.join("batch2_d90_replayed.wwob"); write_native_slot(&replayed,&replay)?;
    let bytes=std::fs::read(&direct)?;
    assert!(bytes.starts_with(b"WWOB\x02")); assert!(bytes==std::fs::read(&replayed)?,"WWOB 45+45 differs");
    eprintln!("BATCH2 WWOB D90 byte-identical {} bytes",bytes.len()); Ok(())
}
