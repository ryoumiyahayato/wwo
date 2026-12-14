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
            base.crew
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
            .begin_retrofit(&c, ARC, now, |_| true, close, funds(&mut cash, &mut stock))
            .is_err());
    }
    assert_eq!(cash.snapshot(), original);
    assert_eq!(stock, 10_000);
    let mut scarce = 8999;
    assert!(site
        .begin_retrofit(
            &c,
            ARC,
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
    site.begin_retrofit(
        &c,
        ARC,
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
            now,
            |_| true,
            closed(),
            funds(&mut cash, &mut 9000)
        )
        .is_err());
    assert!(c
        .evaluate(&site, now, |_| true, |_| Some(1), 0, 365)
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
    assert!(loaded.retrofit().is_none());
    let finished = serde_json::from_value(serde_json::to_value(&loaded)?)?;
    assert_eq!(FacilityPmState::restore(&c, finished, &cash, now)?, loaded);
    assert_eq!(stock, 1000);
    assert_eq!(cash.snapshot(), paid);
    Ok(())
}

#[test]
fn local_electricity_wages_equipment_and_downtime_drive_payback() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let site = mill(&c);
    let mut p = prices();
    let now = GameClock::default();
    let decide = |prices: &BTreeMap<String, i64>, horizon| {
        c.evaluate(
            &site,
            now,
            |_| true,
            |id| prices.get(id).copied(),
            30,
            horizon,
        )
    };
    p.insert("electricity_service".into(), 15);
    let cheap = decide(&p, 365)?;
    assert_eq!(cheap.recommended_id, ARC);
    let arc = cheap.estimates.iter().find(|m| m.method_id == ARC).unwrap();
    let old = 7400 * 430 - 8000 * 260 - 2000 * 145 - 1000 * 38 - 1200 * 8 * 30;
    let new = (7800 * 430 - 8000 * 260 - 350 * 38 - 5200 * 15 - 480 * 8 * 30) * 3;
    let cost = 72_000_000 + 9000 * 2600;
    assert_eq!(
        (
            arc.daily_margin_milli,
            arc.daily_gain_milli,
            arc.investment_milli
        ),
        (new, new - old, cost)
    );
    assert_eq!(
        arc.payback_days,
        Some(65 + (cost + 65 * old + (new - old) - 1) / (new - old))
    );
    assert_eq!(decide(&p, 10)?.recommended_id, "steelworks");
    p.insert("machinery".into(), 1_000_000);
    assert_eq!(decide(&p, 365)?.recommended_id, "steelworks");
    p.insert("machinery".into(), 2600);
    p.insert("electricity_service".into(), 900);
    let expensive = decide(&p, 365)?;
    assert_ne!(expensive.recommended_id, ARC);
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
    assert!(decide(&p, 365).is_err());
    let locked = c.evaluate(&site, now, |_| false, |id| p.get(id).copied(), 30, 365)?;
    assert_eq!(locked.estimates.len(), 1);
    assert_eq!(locked.recommended_id, "steelworks");
    Ok(())
}

#[test]
fn chilling_saves_milk_without_creating_gross_output() -> io::Result<()> {
    let c = ProductionMethodCatalog::load()?;
    let old = c.method("farm_livestock")?;
    let cold = c.method("farm_livestock.chilled")?;
    assert_eq!(cold.outputs_milli, old.outputs_milli);
    assert_eq!(
        (old.saleable_milli("milk"), cold.saleable_milli("milk")),
        (5280, 5880)
    );
    assert_eq!(cold.saleable_milli("hides"), 200);
    assert!(cold.inputs_milli["electricity_service"] > 0);
    let mut now = GameClock::default();
    assert!(!cold.unlocked(now, |_| true));
    now.advance_minutes(25 * 366 * MINUTES_PER_DAY)?;
    assert!(cold.unlocked(now, |_| true));
    Ok(())
}
