use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::Ledger};
use serde_json::{json, Value};

const ARC: &str = "steelworks.electric_arc";

fn prices() -> BTreeMap<String, i64> {
    let market: Value = serde_json::from_str(MARKET).unwrap();
    market["commodities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["commodity_id"].as_str().unwrap().to_string(),
                row["base_price_centimes"].as_i64().unwrap(),
            )
        })
        .collect()
}

fn ledger(cash: i64) -> Ledger {
    let mut ledger = Ledger::initialize_people([]).unwrap();
    ledger.open_firm("firm:mill", "account:mill", cash).unwrap();
    ledger
        .open_firm("firm:builder", "account:builder", 10)
        .unwrap();
    ledger
}

fn mill(c: &ProductionMethodCatalog) -> FacilityPmState {
    FacilityPmState::from_legacy(c, "mill", "steelworks").unwrap()
}

fn closed() -> OldMethodClose<'static> {
    OldMethodClose {
        site_key: "mill",
        method_id: "steelworks",
        through_minute: 0,
        open_batches: 0,
        reserved_input_milli: 0,
        undelivered_output_milli: 0,
        unpaid_centimes: 0,
    }
}

fn funds<'a>(ledger: &'a mut Ledger, stock: &'a mut i64) -> RetrofitResources<'a> {
    RetrofitResources {
        ledger,
        payer: "account:mill",
        contractor: "account:builder",
        free_machinery_milli: stock,
    }
}

#[test]
fn catalogue_rejects_unknown_ids_duplicates_mass_errors_and_inverted_prices() {
    ProductionMethodCatalog::load().unwrap();
    let mut data: Value = serde_json::from_str(DATA).unwrap();
    let first = data["methods"][0].clone();
    for (key, value) in [
        ("requires", json!(["unknown_technology"])),
        ("inputs_milli", json!({"unknown_good":11000})),
        ("residue_kg", json!(3599)),
        ("inputs_milli", json!({"copper":11000})),
        ("id", json!("paper_mill")),
        ("retrofit_days", json!(0)),
        ("output_bonus_bp", json!(1000)),
        ("milk_loss_bp", json!(20)),
        ("equipment_milli", json!({"unlisted":10})),
        (
            "labor",
            json!([{"occupation_id":"laborer","workers":1},{"occupation_id":"unknown","workers":5}]),
        ),
        (
            "labor",
            json!([{"occupation_id":"laborer","workers":1},{"occupation_id":"skilled_worker","skill_id":"unknown","workers":5}]),
        ),
    ] {
        data["methods"][0] = first.clone();
        data["methods"][0][key] = value;
        assert!(
            ProductionMethodCatalog::parse(&data.to_string()).is_err(),
            "{key}"
        );
    }
}

#[test]
fn legacy_plant_projection_preserves_opening_recipe_and_idle_state() {
    let c = ProductionMethodCatalog::load().unwrap();
    let ledger = ledger(0);
    let sites: Value = serde_json::from_str(include_str!(
        "../../../../data/world_map/historical/industrial_enterprises_1900.json"
    ))
    .unwrap();
    let plant = sites["sites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "fried_krupp")
        .unwrap();
    let snapshot =
        serde_json::from_value(json!({"key":plant["key"], "recipe":plant["recipe"]})).unwrap();
    let site = FacilityPmState::restore(&c, snapshot, &ledger, GameClock::default()).unwrap();
    assert_eq!(site.operating_id(), Some("steelworks"));
    let base = c.method(site.current_id()).unwrap();
    assert_eq!(
        (
            base.inputs_milli["pig_iron"],
            base.outputs_milli["steel"],
            base.crew()
        ),
        (8000, 7400, 1200)
    );
    for m in c.methods().filter(|m| m.recipe == m.id) {
        let snapshot = serde_json::from_value(json!({"key":"old", "recipe_id":m.recipe})).unwrap();
        let old = FacilityPmState::restore(&c, snapshot, &ledger, GameClock::default()).unwrap();
        assert_eq!(old.operating_id(), Some(m.id.as_str()));
    }
    assert!(FacilityPmState::from_legacy(&c, "old", ARC).is_err());
    for state in [
        json!({"key":"old","recipe":ARC}),
        json!({"key":"old","recipe":"steelworks","current_id":ARC}),
        json!({"key":"old","current_id":ARC}),
    ] {
        let snapshot = serde_json::from_value(state).unwrap();
        assert!(FacilityPmState::restore(&c, snapshot, &ledger, GameClock::default()).is_err());
    }
}

#[test]
fn rejects_locked_early_cross_sector_unsettled_and_unfunded_orders_atomically() {
    let c = ProductionMethodCatalog::load().unwrap();
    let mut site = mill(&c);
    let mut cash = ledger(100_000);
    let mut stock = 10_000;
    let now = GameClock::default();
    let decision = arc_plan(&c, &site);
    let original = cash.snapshot();
    for (target, missing) in [
        (ARC, "synthetic_graphite"),
        ("steelworks.open_hearth", ""),
        ("paper_mill", ""),
        ("steelworks", ""),
        ("unknown", ""),
    ] {
        assert!(site
            .begin_retrofit(
                &c,
                target,
                &decision,
                now,
                |id| id != missing,
                closed(),
                funds(&mut cash, &mut stock)
            )
            .is_err());
    }
    for close in [
        OldMethodClose {
            site_key: "wrong",
            ..closed()
        },
        OldMethodClose {
            method_id: ARC,
            ..closed()
        },
        OldMethodClose {
            through_minute: -1,
            ..closed()
        },
        OldMethodClose {
            open_batches: 1,
            ..closed()
        },
        OldMethodClose {
            reserved_input_milli: 1,
            ..closed()
        },
        OldMethodClose {
            undelivered_output_milli: 1,
            ..closed()
        },
        OldMethodClose {
            unpaid_centimes: 1,
            ..closed()
        },
    ] {
        assert!(site
            .begin_retrofit(
                &c,
                ARC,
                &decision,
                now,
                |_| true,
                close,
                funds(&mut cash, &mut stock)
            )
            .is_err());
    }
    assert_eq!(cash.snapshot(), original);
    assert_eq!(stock, 10_000);
    let mut scarce = 8999;
    assert!(site
        .begin_retrofit(
            &c,
            ARC,
            &decision,
            now,
            |_| true,
            closed(),
            funds(&mut cash, &mut scarce)
        )
        .is_err());
    assert_eq!(cash.snapshot(), original);
    let mut poor = ledger(71_999);
    let before = poor.snapshot();
    assert!(site
        .begin_retrofit(
            &c,
            ARC,
            &decision,
            now,
            |_| true,
            closed(),
            funds(&mut poor, &mut stock)
        )
        .is_err());
    assert_eq!(poor.snapshot(), before);
    assert_eq!((stock, scarce), (10_000, 8999));
    assert_eq!(site, mill(&c));
}

#[test]
fn retrofit_transfers_once_stops_restores_and_commissions_after_full_days() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let mut site = mill(&c);
    let mut cash = ledger(100_000);
    let mut stock = 10_000;
    let mut now = GameClock::default();
    let decision = arc_plan(&c, &site);
    site.begin_retrofit(
        &c,
        ARC,
        &decision,
        now,
        |_| true,
        closed(),
        funds(&mut cash, &mut stock),
    )?;
    assert_eq!(site.operating_id(), None);
    assert_eq!(site.current_id(), "steelworks");
    assert_eq!(cash.default_account("firm:mill").unwrap().cash, 28_000);
    assert_eq!(cash.default_account("firm:builder").unwrap().cash, 72_010);
    let paid = cash.snapshot();
    assert!(site
        .begin_retrofit(
            &c,
            ARC,
            &decision,
            now,
            |_| true,
            closed(),
            funds(&mut cash, &mut stock)
        )
        .is_err());
    assert!(mill(&c)
        .begin_retrofit(
            &c,
            ARC,
            &decision,
            now,
            |_| true,
            closed(),
            funds(&mut cash, &mut 9000)
        )
        .is_err());
    assert!(c
        .evaluate(&site, now, |_| true, &terms(&|_| Some(1)), 365)
        .is_err());
    now.advance_minutes(32 * MINUTES_PER_DAY + 13)?;
    site.advance(&c, now, |_| true)?;
    site.advance(&c, now, |_| true)?;
    assert_eq!(site.retrofit().unwrap().remaining_days, 33);
    assert!(site.advance(&c, GameClock::default(), |_| true).is_err());
    let saved = serde_json::to_value(&site)?;
    for field in ["paid_centimes", "remaining_days", "machinery_milli"] {
        let mut broken = saved.clone();
        broken["retrofit"][field] = json!(1);
        assert!(FacilityPmState::restore(&c, serde_json::from_value(broken)?, &cash, now).is_err());
    }
    assert!(FacilityPmState::restore(
        &c,
        serde_json::from_value(saved.clone())?,
        &ledger(100_000),
        now
    )
    .is_err());
    let restored = Ledger::restore(&paid, true)?;
    let mut loaded = FacilityPmState::restore(&c, serde_json::from_value(saved)?, &restored, now)?;
    assert_eq!(loaded, site);
    now.advance_minutes(33 * MINUTES_PER_DAY - 14)?;
    loaded.advance(&c, now, |_| true)?;
    assert_eq!(loaded.retrofit().unwrap().remaining_days, 1);
    assert_eq!(loaded.operating_id(), None);
    now.advance_minutes(1)?;
    assert!(loaded.advance(&c, now, |_| false).is_err());
    assert_eq!(loaded.operating_id(), None);
    loaded.advance(&c, now, |_| true)?;
    loaded.advance(&c, now, |_| true)?;
    assert_eq!(loaded.operating_id(), Some(ARC));
    let row = loaded.operating_method(&c)?.unwrap();
    assert!(!row.inputs_milli.contains_key("coke"));
    assert_eq!(row.inputs_milli["electricity_service"], 5200);
    assert_eq!(row.crew(), 480);
    assert_eq!(row.outputs_milli["steel"], 7800);
    assert!(loaded.retrofit().is_none());
    let finished = serde_json::from_value(serde_json::to_value(&loaded)?)?;
    assert_eq!(FacilityPmState::restore(&c, finished, &cash, now)?, loaded);
    assert_eq!(stock, 1000);
    assert_eq!(cash.snapshot(), paid);
    Ok(())
}

fn wage(id: &str, skill: Option<&str>) -> Option<u32> {
    match (id, skill) {
        ("laborer", None) => Some(20),
        ("farmer", None) => Some(25),
        ("skilled_worker", None) => Some(40),
        ("skilled_worker", Some("engineering")) => Some(80),
        _ => None,
    }
}

fn terms(quote: &dyn Fn(&str) -> Option<i64>) -> LocalTerms<'_> {
    LocalTerms {
        unit_centimes: quote,
        hourly_wage_milli: &wage,
        available_electricity_milli: 15600,
    }
}

fn arc_plan<'a>(c: &'a ProductionMethodCatalog, site: &FacilityPmState) -> Decision<'a> {
    let mut p = prices();
    p.insert("electricity_service".into(), 15);
    let plan = c
        .evaluate(
            site,
            GameClock::default(),
            |_| true,
            &terms(&|id| p.get(id).copied()),
            365,
        )
        .unwrap();
    assert_eq!(plan.recommended_id(), ARC);
    plan
}

#[test]
fn local_power_and_skill_prices_change_real_payroll_and_recommendation() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let site = mill(&c);
    let now = GameClock::default();
    // This local tariff is the one used by the hand calculation below.
    // Check the live catalogue separately: P73-B repriced steel and machinery.
    let live = arc_plan(&c, &site);
    let mut p = prices();
    let steel_delta = i128::from(p["steel"] - 430);
    let machine_delta = i128::from(p["machinery"] - 2600);
    p.insert("electricity_service".into(), 15);
    p.insert("steel".into(), 430);
    p.insert("machinery".into(), 2600);
    let cheap = c.evaluate(&site, now, |_| true, &terms(&|id| p.get(id).copied()), 365)?;
    assert_eq!(cheap.recommended_id(), ARC);
    let arc = cheap.estimates.iter().find(|m| m.method_id == ARC).unwrap();
    let old =
        7400 * 430 - 8000 * 260 - 2000 * 145 - 1000 * 38 - (830 * 20 + 340 * 40 + 30 * 80) * 8;
    let new = (7800 * 430
        - 8000 * 260
        - 350 * 38
        - 5200 * 15
        - 10 * 2600
        - (90 * 20 + 280 * 40 + 110 * 80) * 8)
        * 3;
    let cost = 72_000_000 + 9000 * 2600;
    assert_eq!(
        arc.daily.payroll_milli,
        (90 * 20 + 280 * 40 + 110 * 80) * 8 * 3
    );
    assert_eq!(
        (
            arc.daily.margin_milli(),
            arc.daily_gain_milli,
            arc.investment_milli
        ),
        (new, new - old, cost)
    );
    assert_eq!(
        arc.payback_days,
        Some(65 + (cost + 65 * old + (new - old) - 1) / (new - old))
    );
    let live_arc = live.estimates.iter().find(|m| m.method_id == ARC).unwrap();
    let live_new = new + 3 * (7800 * steel_delta - 10 * machine_delta);
    let live_old = old + 7400 * steel_delta;
    assert_eq!(live_arc.daily.margin_milli(), live_new);
    assert_eq!(live_arc.daily_gain_milli, live_new - live_old);
    assert_eq!(live_arc.investment_milli, cost + 9000 * machine_delta);
    let scarce = |id: &str, skill: Option<&str>| {
        if skill == Some("engineering") {
            Some(1000)
        } else {
            wage(id, skill)
        }
    };
    let priced = c.evaluate(
        &site,
        now,
        |_| true,
        &LocalTerms {
            hourly_wage_milli: &scarce,
            ..terms(&|id| p.get(id).copied())
        },
        365,
    )?;
    assert_eq!(priced.recommended_id(), "steelworks.converter");
    let missing = |id: &str, skill: Option<&str>| {
        if skill.is_some() {
            None
        } else {
            wage(id, skill)
        }
    };
    assert!(c
        .evaluate(
            &site,
            now,
            |_| true,
            &LocalTerms {
                hourly_wage_milli: &missing,
                ..terms(&|id| p.get(id).copied())
            },
            365
        )
        .is_err());
    let decide = |p: &BTreeMap<String, i64>, days| {
        c.evaluate(&site, now, |_| true, &terms(&|id| p.get(id).copied()), days)
    };
    assert_eq!(decide(&p, 10)?.recommended_id(), "steelworks");
    p.insert("machinery".into(), 1_000_000);
    assert_eq!(decide(&p, 365)?.recommended_id(), "steelworks");
    p.insert("machinery".into(), 2600);
    p.insert("electricity_service".into(), 900);
    let expensive = decide(&p, 365)?;
    assert_ne!(expensive.recommended_id(), ARC);
    assert_eq!(
        expensive
            .estimates
            .iter()
            .find(|m| m.method_id == ARC)
            .unwrap()
            .payback_days,
        None
    );
    p.remove("electricity_service");
    let no_quote = decide(&p, 365)?;
    assert!(no_quote.unavailable.iter().any(|(id, _)| *id == ARC));
    let locked = c.evaluate(&site, now, |_| false, &terms(&|id| p.get(id).copied()), 365)?;
    assert_eq!(locked.estimates.len(), 1);
    assert_eq!(locked.recommended_id(), "steelworks");
    Ok(())
}

#[test]
fn cannot_force_rejected_unpowered_stale_or_other_site_decision() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let mut site = mill(&c);
    let mut cash = ledger(100_000);
    let mut stock = 10_000;
    let before = cash.snapshot();
    let mut p = prices();
    let mut now = GameClock::default();
    for (price, power) in [(15, 0), (15, 15599), (0, 15600), (900, 15600)] {
        p.insert("electricity_service".into(), price);
        let decision = c.evaluate(
            &site,
            now,
            |_| true,
            &LocalTerms {
                available_electricity_milli: power,
                ..terms(&|id| p.get(id).copied())
            },
            365,
        )?;
        assert_ne!(decision.recommended_id(), ARC);
        assert!(site
            .begin_retrofit(
                &c,
                ARC,
                &decision,
                now,
                |_| true,
                closed(),
                funds(&mut cash, &mut stock)
            )
            .is_err());
    }
    let other = FacilityPmState::from_legacy(&c, "elsewhere", "steelworks")?;
    assert!(site
        .begin_retrofit(
            &c,
            ARC,
            &arc_plan(&c, &other),
            now,
            |_| true,
            closed(),
            funds(&mut cash, &mut stock)
        )
        .is_err());
    let stale = arc_plan(&c, &site);
    now.advance_minutes(1)?;
    assert!(site
        .begin_retrofit(
            &c,
            ARC,
            &stale,
            now,
            |_| true,
            OldMethodClose {
                through_minute: 1,
                ..closed()
            },
            funds(&mut cash, &mut stock)
        )
        .is_err());
    assert_eq!(cash.snapshot(), before);
    assert_eq!(stock, 10_000);
    assert_eq!(site, mill(&c));
    Ok(())
}

#[test]
fn dedicated_dairy_and_beef_do_not_require_each_others_markets() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let dairy = c.method("farm_livestock.dairy")?;
    let cold = c.method("farm_livestock.chilled")?;
    let beef = c.method("farm_livestock.beef")?;
    assert_eq!(
        (dairy.outputs_milli["milk"], cold.outputs_milli["milk"]),
        (5280, 5880)
    );
    for m in [dairy, cold] {
        assert_eq!(m.outputs_milli.len(), 1);
        assert_eq!(m.outputs_milli["milk"] + m.losses_milli["milk"], 6000);
        m.daily_account(&terms(&|id| {
            (!matches!(id, "livestock" | "meat" | "hides")).then_some(100)
        }))?;
    }
    assert_eq!(
        beef.outputs_milli
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["hides", "meat"]
    );
    beef.daily_account(&terms(&|id| (id != "milk").then_some(100)))?;
    let mut now = GameClock::default();
    assert!(!cold.unlocked(now, |_| true));
    now.advance_minutes(25 * 366 * MINUTES_PER_DAY)?;
    assert!(cold.unlocked(now, |_| true));
    let site = FacilityPmState::from_legacy(&c, "ranch", "farm_livestock")?;
    for (missing, expected) in [
        ("hides", "farm_livestock.dairy"),
        ("milk", "farm_livestock.beef"),
    ] {
        let mut p = prices();
        p.remove(missing);
        let decision = c.evaluate(
            &site,
            now,
            |_| true,
            &LocalTerms {
                available_electricity_milli: 0,
                ..terms(&|id| p.get(id).copied())
            },
            365,
        )?;
        assert_eq!(decision.recommended_id(), expected);
        assert!(decision
            .unavailable
            .iter()
            .any(|(id, _)| *id == "farm_livestock"));
    }
    Ok(())
}

#[test]
fn coke_byproducts_and_woven_jute_sacks_are_accounted_once() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let p = prices();
    let q = |id: &str| p.get(id).copied();
    let row = c.method("coke_works.recovery")?;
    assert_eq!(
        row.daily_account(&terms(&q))?.revenue_milli,
        (7400 * 145 + 320 * 680) * 2
    );
    let bags = c.method("cement_works.jute_sacks")?;
    assert_eq!(bags.packaging.as_ref().unwrap().sacks, 160);
    assert_eq!(bags.inputs_milli["jute"], 80);
    assert_eq!(
        bags.daily_account(&terms(&q))?.revenue_milli,
        8000 * 125 * 2
    );
    let mut broken: Value = serde_json::from_str(DATA)?;
    let row = broken["methods"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|m| m["id"] == "cement_works.jute_sacks")
        .unwrap();
    row["packaging"]["sacks"] = json!(159);
    assert!(ProductionMethodCatalog::parse(&broken.to_string()).is_err());
    Ok(())
}

#[test]
fn personal_tech_migration_covers_all_bills_without_bonuses() -> io::Result<()> {
    let catalog = ProductionMethodCatalog::load()?;
    let groups = [
        ("steelworks", "puddling converter open_hearth electric_arc inspected continuous regulated"),
        ("chemical_works", "leblanc solvay haber phosphate_acidulation"),
        ("paper_mill", "electric"),
        ("machine_works", "assembly inspected ground individual_drives"),
        ("coal_mine", "electric steam_drainage"),
        ("iron_mine", "electric"),
        ("copper_mine", "electric flotation"),
        ("farm_wheat", "reaper tractor precision screened spring zoned graded"),
        ("farm_livestock", "dairy chilled beef separated"),
        ("coke_works", "recovery"),
        ("cotton_mill", "electric blended"),
        ("wool_mill", "electric"),
        ("cement_works", "jute_sacks precipitator"),
        ("thermal_power", "turbine diesel"),
        ("oil_refinery", "cracking"),
        ("farm_maize", "hybrid row_crop"),
        ("cotton_plantation", "gin"),
        ("oil_press", "hydraulic"),
        ("flour_mill", "roller"),
        ("freight_network", "compound marine_compound marine_triple marine_oil_boiler"),
        ("arms_factory", "gauges field_sets"),
        ("railway_works", "pneumatic"),
        ("blast_furnace", "hot_blast"),
        ("copper_smelter", "converter"),
        ("glassworks", "tank"),
        ("meat_processing", "rail"),
        ("oil_well", "pump"),
        ("soap_works", "steam"),
        ("timber_camp", "winch"),
        ("sawmill", ""),
        ("preserving", "retort metal_cans"),
    ];
    assert_eq!(groups.len(), 31);
    let legacy:Value=serde_json::from_str(DATA)?;
    let old=legacy["methods"].as_array().unwrap();
    assert_eq!(old.len(),82);
    assert!(old.iter().all(|row| catalog.method(row["id"].as_str().unwrap()).is_ok()));
    assert_eq!(catalog.methods().count(), 82 + 5 + 1 + 5);
    for (group, suffixes) in groups {
        let expected: BTreeSet<_> = suffixes.split_whitespace().map(|s| format!("{group}.{s}"))
            .chain([group.to_string()]).collect();
        let actual: BTreeSet<_> = catalog.methods().filter(|m| m.recipe == group)
            .map(|m| m.id.clone()).collect();
        assert_eq!(actual, expected, "{group}");
    }
    let tree: Value = serde_json::from_str(TECH)?;
    // All 40 production technologies must remain multiplier-free. Meat
    // inspection is a separate public health prerequisite for the beef line.
    let extension: BTreeSet<_> = catalog.methods().flat_map(|m| &m.requires)
        .filter(|id| expansion::trial(id).is_some()).map(String::as_str).collect();
    assert_eq!(extension, BTreeSet::from(["individual_electric_drives", "food_canning", "continuous_rolling", "synthetic_fibres", "automatic_regulators"]));
    let prerequisites: BTreeSet<_> = catalog.methods()
        .filter(|m| !expansion::TRIALS.iter().any(|t| t.method == m.id))
        .flat_map(|m| &m.requires)
        .filter(|id| id.as_str() != "meat_inspection").collect();
    assert_eq!(prerequisites.len(), 40);
    for id in prerequisites {
        assert_eq!(tree["technologies"][id]["modifiers"], json!({}), "{id}");
    }
    let links = [
        ("metric_standards", "machine_works.ground"),
        ("abrasive_wheels", "machine_works.ground"),
        ("froth_flotation", "copper_mine.flotation"),
        ("electrostatic_collection", "cement_works.precipitator"),
        ("refinery_cracking", "oil_refinery.cracking"),
        ("crystal_analysis", "steelworks.inspected"),
        ("mendelian_breeding", "farm_wheat.spring"),
        ("soil_survey", "farm_wheat.zoned"),
        ("seed_testing", "farm_wheat.screened"),
        ("cream_separator", "farm_livestock.separated"),
        ("early_wheat", "farm_wheat.spring"),
        ("farm_extension", "farm_wheat.zoned"),
        ("grain_grading", "farm_wheat.graded"),
        ("double_cross_maize", "farm_maize.hybrid"),
        ("row_crop_tractors", "farm_maize.row_crop"),
        ("petroleum_distillation", "oil_refinery"),
        ("internal_combustion", "farm_maize.row_crop"),
    ];
    assert_eq!(links.iter().map(|p| p.0).collect::<BTreeSet<_>>().len(), 17);
    let mut clock = GameClock::default();
    clock.advance_minutes(25 * 366 * MINUTES_PER_DAY)?;
    for (tech, method) in links {
        assert_eq!(tree["technologies"][tech]["modifiers"], json!({}), "{tech}");
        let m = catalog.method(method)?;
        assert!(m.unlocked(clock, |_| true));
        assert!(!m.unlocked(clock, |id| id != tech), "{method} requires {tech}");
    }
    Ok(())
}

#[test]
fn formal_bridge_catalog_rejects_missing_promoted_link() -> io::Result<()> {
    let catalog = ProductionMethodCatalog::load()?;
    let eligible = catalog.method("cotton_mill.electric")?;
    assert!(!eligible.requires.iter().any(|id| id == "machine_tools"));
    let mut later = GameClock::default();
    later.advance_minutes(8 * 366 * MINUTES_PER_DAY)?;
    assert!(!eligible.unlocked(later, |id| id != "machine_tools"));
    assert!(eligible.unlocked(later, |_| true));
    let mut bridge: Value = serde_json::from_str(crate::tech_v2::catalog_audit::BRIDGE)?;
    let row = bridge["entries"].as_array_mut().unwrap().iter_mut()
        .find(|row| row["tech_id"] == "process_air_control").unwrap();
    row["binding"]["formal_activation"] = false.into();
    let missing = bridge.to_string();
    let row = bridge["entries"].as_array_mut().unwrap().iter_mut()
        .find(|row| row["tech_id"] == "process_air_control").unwrap();
    row["binding"]["formal_activation"] = true.into();
    row["tech_id"] = "machine_tools".into(); // Valid technology but not this direct bridge link.
    assert!(ProductionMethodCatalog::parse_with_bridge(DATA, &missing).is_err());
    assert!(ProductionMethodCatalog::parse_with_bridge(DATA, &bridge.to_string()).is_err());
    Ok(())
}

#[test]
fn batch2_paid_retrofit_stops_and_needs_knowledge_cash_and_equipment_on_all_three_chains() -> io::Result<()> {
    let c=ProductionMethodCatalog::load()?;
    for target in ["coal_mine.steam_drainage","chemical_works.phosphate_acidulation","chemical_works.solvay","freight_network.marine_triple"] {
        let m=c.method(target)?;
        let now=GameClock::default();
        let mut s=FacilityPmState::from_legacy(&c,"private", &m.recipe)?;
        let p=c.evaluate_supplied(&s,now,|_|true,&terms(&|_|Some(1)),365,
            |row| (row.id==target || row.id==m.recipe).then_some(1),
            |row|Ok(DailyAccount{revenue_milli:if row.id==target {10_000_000} else {0},..Default::default()}))?;
        assert_eq!(p.recommended_id(),target);
        let close=OldMethodClose{site_key:"private",method_id:&m.recipe,..closed()};
        let mut money=ledger(i64::from(m.retrofit_centimes)-1);
        let mut parts=i64::from(m.equipment_milli["machinery"]);
        assert!(s.begin_retrofit(&c,target,&p,now,|_|true,close,funds(&mut money,&mut parts)).is_err());
        let mut money=ledger(i64::from(m.retrofit_centimes));
        let opening=money.snapshot();
        let mut short=parts-1;
        assert!(s.begin_retrofit(&c,target,&p,now,|_|true,close,funds(&mut money,&mut short)).is_err());
        assert!(s.begin_retrofit(&c,target,&p,now,|id| id!=m.requires[0],close,funds(&mut money,&mut parts)).is_err());
        assert_eq!(money.snapshot(),opening);
        s.begin_retrofit(&c,target,&p,now,|_|true,close,funds(&mut money,&mut parts))?;
        assert_eq!(parts,0); assert!(s.operating_id().is_none());
        assert_eq!(money.default_account("firm:mill").unwrap().cash,0);
        assert_eq!(money.default_account("firm:builder").unwrap().cash,10+i64::from(m.retrofit_centimes));
        let mut end=now;end.advance_minutes(i64::from(m.retrofit_days)*MINUTES_PER_DAY)?;
        s.advance(&c,end,|_|true)?;
        assert_eq!(s.operating_id(),Some(target));
        let loaded=FacilityPmState::restore(&c,serde_json::from_value(serde_json::to_value(&s)?)?,&money,end)?;
        assert_eq!(s,loaded);
    }
    Ok(())
}

#[test]
fn batch2_coal_stores_and_freight_work_bind_payload_and_range() -> io::Result<()> {
    let c=ProductionMethodCatalog::load()?;
    let mut runs=Vec::new();
    for (id,rate) in [("freight_network.marine_compound",4),("freight_network.marine_triple",3)] {
        let m=c.method(id)?;let hull=industrial::installed_hull(m).unwrap();
        assert!(hull.passage(100,100*rate-1).is_none());
        let passage=hull.passage(100,20000).unwrap();
        assert_eq!(passage.fuel_kg,100*rate);
        assert_eq!(passage.payload_kg,152000-60-passage.fuel_kg);
        assert_eq!(m.outputs_milli["freight_service"],passage.payload_kg);
        assert!(hull.passage(passage.maximum_km+1,u32::MAX).is_none());
        assert!(industrial::site_allows("cunard",id));
        assert!(!industrial::site_allows("canadian_pacific",id));
        runs.push(passage);
    }
    assert!(runs[1].maximum_km>runs[0].maximum_km && runs[1].payload_kg>runs[0].payload_kg);
    Ok(())
}

#[test]
fn batch2_physical_material_balance_and_registered_inputs() -> io::Result<()> {
    let c=ProductionMethodCatalog::load()?;
    let m=c.method("chemical_works.phosphate_acidulation")?;
    assert_eq!(m.inputs_milli["phosphate_guano"],3100);
    assert_eq!(m.inputs_milli["sulfur"],640);
    assert_eq!(3100+640+m.source_kg["air_water"],m.outputs_milli["industrial_chemicals"]);
    assert_eq!(m.inputs_milli["coal"],m.residue_kg);
    let s=c.method("chemical_works.solvay")?;
    assert!(u64::from(s.inputs_milli["salt"])*106>=u64::from(s.outputs_milli["industrial_chemicals"])*117);
    assert!(u64::from(s.inputs_milli["limestone"])*106>=u64::from(s.outputs_milli["industrial_chemicals"])*100);
    let pump=c.method("coal_mine.steam_drainage")?;
    assert_eq!(pump.source_kg["deposit"],pump.outputs_milli["coal"]);
    assert_eq!(pump.inputs_milli["coal"]+pump.inputs_milli["timber"]+pump.inputs_milli["machinery"]*3500/1000,pump.residue_kg);
    Ok(())
}
