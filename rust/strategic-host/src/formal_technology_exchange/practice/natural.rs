use super::{subjects, InitialWorld, MINUTES_PER_DAY, OBSERVATIONS};
use super::super::DailyRailEvidence;
use crate::{formal_bootstrap::WorldBootstrap, formal_enterprise::EnterpriseOpening, tech_pm};
use std::{collections::BTreeMap, io, sync::Arc};

const CHEMISTRY: &str = "chemical_processing";

#[test]
fn tech_practice_chemical_process_needs_feed_heat_and_product() -> io::Result<()> {
    let catalog = tech_pm::catalog();
    for id in ["soap_works", "soap_works.steam", "glassworks", "glassworks.tank", "coke_works.recovery"] {
        let method = catalog.method(id)?;
        assert_eq!(subjects(method), &[CHEMISTRY], "{id}");
        for good in method.inputs_milli.keys() {
            let mut incomplete = method.clone();
            incomplete.inputs_milli.remove(good);
            assert!(subjects(&incomplete).is_empty(), "{id} without {good}");
        }
        for good in method.outputs_milli.keys() {
            let mut incomplete = method.clone();
            incomplete.outputs_milli.insert(good.clone(), 0);
            assert!(subjects(&incomplete).is_empty(), "{id} without {good}");
        }
    }
    for id in ["coke_works", "oil_press", "oil_well", "machine_works"] {
        let topics = subjects(catalog.method(id)?);
        assert!(!topics.contains(&CHEMISTRY) && !topics.contains(&"machine_tools"));
    }
    Ok(())
}

// Use the hiring fixture's prepaid wholesale order. Keep the opening plant,
// materials, workforce and accounts. No named worker or study is assigned.
fn ordered_plant(firm: &str, good: &str) -> io::Result<(InitialWorld, String)> {
    let mut w = WorldBootstrap::load()?.create("united_states_1900")?;
    let plant = w.enterprise_opening.industry[firm].clone();
    let center = w.credit_center(&plant)?;
    let quantity = (plant.outputs[good] * OBSERVATIONS as i64) as f64 / 1000.;
    let price = 2_000.;
    w.prepay_test_order(firm, &center, good, (quantity * price).ceil() as i64);
    w.macro_economy.set_test_local_inventory(&center, good, 0.);
    let node = w.macro_economy.local.get_mut(&center).unwrap();
    node.goods.get_mut(good).unwrap().set_price(price);
    node.set_test_factory_order(good, quantity);
    let mut opening = EnterpriseOpening::default();
    opening.industry.insert(firm.to_owned(), plant);
    w.enterprise_opening = Arc::new(opening);
    Ok((w, center))
}

// Isolate production and its technology close on the selected dates. No
// intervening world days, incoming trade, research calendars or PM reviews.
fn close_shift(w: &mut InitialWorld, day: i64, idle: Option<&str>) -> io::Result<()> {
    w.clock.advance_minutes((day - w.clock.current_day()) * MINUTES_PER_DAY)?;
    let mut local = w.local_economic_inputs(&BTreeMap::new());
    if let Some(center) = idle {
        local.get_mut(center).unwrap().hours = 0.;
    }
    assert!(w.work.industrial.is_empty());
    w.settle_industrial_plants(w.clock, &mut local)?;
    assert!(w.work.factory_staff.is_empty());
    Ok(())
}

fn close_practice(w: &mut InitialWorld) -> io::Result<()> {
    w.close_technology_v2_evidence(w.clock, DailyRailEvidence(BTreeMap::new(), Default::default()))
}

#[test]
fn tech_practice_soap_five_paid_shifts_allow_copy_without_installation() -> io::Result<()> {
    let (firm, owner) = ("firm:lever_brothers", "organization:lever_brothers");
    let (mut w, center) = ordered_plant(firm, "soap")?;
    let plant = w.enterprises.lines[firm].plant.clone();
    assert!(!w.player_controls_research(owner));
    assert!(!w.technology_known_by(owner, CHEMISTRY, 0));
    assert!(!w.can_commission_method(owner, &plant, "soap_works"));
    close_shift(&mut w, 1, Some(&center))?;
    close_practice(&mut w)?;
    assert!(!w.enterprises.industry_daily_batches.contains_key(firm));
    assert!(!w.industrial_observations_started(owner, CHEMISTRY));

    let gap = i64::from(super::spacing(w.technologies()[CHEMISTRY].research_days));
    for i in 0..OBSERVATIONS {
        let day = 8 + i as i64 * gap;
        let output = w.macro_economy.pending_factory_output(&center, "soap").0;
        close_shift(&mut w, day, None)?;
        assert_eq!(w.enterprises.industry_daily_batches.get(firm), Some(&1),
            "day {day}: {:?}", w.stopped_plant_attributions().get(firm));
        let balances = w.enterprises.material_stock(firm).unwrap();
        for (good, amount) in &plant.inputs {
            assert_eq!(balances[good], plant.remaining_material_milli(good) - *amount * (i as i64 + 1));
        }
        assert_eq!(w.macro_economy.pending_factory_output(&center, "soap").0 - output, plant.outputs["soap"]);
        let physical = |w: &InitialWorld| {
            let line = &w.enterprises.lines[firm].state;
            (line.current_id().to_owned(), line.retrofit().is_some(), line.contracts().count(),
                w.enterprises.material_stock(firm).cloned(),
                ["soap", "machinery"].map(|good| (w.macro_economy.local[&center].goods[good].inventory,
                    w.macro_economy.pending_factory_output(&center, good))))
        };
        let before = physical(&w);
        assert!(!w.can_commission_method(owner, &plant, "soap_works"));
        close_practice(&mut w)?;
        w.observe_industrial_practice(day as u32, &Default::default());
        assert_eq!(w.technology_v2.practice.0[owner][CHEMISTRY].len(), i + 1);
        let observations = w.industrial_practice_sources(owner, CHEMISTRY);
        assert_eq!(observations[i].day, day as u32);
        assert_eq!(observations[i].contacts.as_deref(), Some(&[][..]));
        assert_eq!(w.industrial_practice_assisted(owner, CHEMISTRY), (i + 1 == OBSERVATIONS).then_some(false));
        assert_eq!(w.research_committed_from(owner, CHEMISTRY), None);
        assert!(!w.technology_known_by(owner, CHEMISTRY, day - 1));
        assert_eq!(w.technology_known_by(owner, CHEMISTRY, day), i + 1 == OBSERVATIONS);
        assert_eq!(w.can_commission_method(owner, &plant, "soap_works"), i + 1 == OBSERVATIONS);
        assert_eq!(physical(&w), before);
        w.validate_industrial_practice()?;
    }
    let day = w.clock.current_day();
    assert!(!w.practice_prerequisites(owner, "petroleum_distillation", day as u32));
    assert!(w.practice_prerequisites(owner, "petroleum_distillation", day as u32 + 1));
    assert!(!w.technology_known_by("organization:saint_gobain", CHEMISTRY, day));
    let saved = serde_json::to_vec(&w.technology_v2.practice)?;
    w.technology_v2.practice = serde_json::from_slice(&saved)?;
    w.validate_industrial_practice()?;
    assert!(w.can_commission_method(owner, &plant, "soap_works"));
    assert!(!w.can_commission_method(owner, &plant, "soap_works.steam"));
    assert_eq!(w.industrial_practice_assisted(owner, CHEMISTRY), Some(false));

    // Restore variants of these same five paid shifts. Missing source data
    // cannot prove independence, or remove mastery earned from the receipts.
    let mut legacy = serde_json::to_value(&w.technology_v2.practice)?;
    for seal in legacy[owner][CHEMISTRY].as_array_mut().unwrap() {
        seal.as_object_mut().unwrap().remove("contacts");
    }
    w.technology_v2.practice = serde_json::from_value(legacy.clone())?;
    w.validate_industrial_practice()?;
    assert_eq!(w.industrial_practice_assisted(owner, CHEMISTRY), None);
    assert!(w.industrial_practice_sources(owner, CHEMISTRY).iter().all(|s| s.contacts.is_none()));
    assert_eq!(serde_json::to_value(&w.technology_v2.practice)?, legacy);
    assert!(w.technology_known_by(owner, CHEMISTRY, day));
    legacy[owner][CHEMISTRY][4]["contacts"] = serde_json::json!([]);
    w.technology_v2.practice = serde_json::from_value(legacy.clone())?;
    assert_eq!(w.industrial_practice_assisted(owner, CHEMISTRY), None);
    legacy[owner][CHEMISTRY][4]["contacts"] = serde_json::json!(["worker_transfer", "named_materials"]);
    w.technology_v2.practice = serde_json::from_value(legacy.clone())?;
    w.validate_industrial_practice()?;
    assert_eq!(w.industrial_practice_assisted(owner, CHEMISTRY), Some(true));
    assert_eq!(serde_json::to_value(&w.technology_v2.practice)?, legacy);
    legacy[owner][CHEMISTRY][4]["contacts"] = serde_json::json!(["named_equipment"]);
    w.technology_v2.practice = serde_json::from_value(legacy)?;
    assert!(w.validate_industrial_practice().is_err());
    Ok(())
}

#[test]
fn tech_practice_soap_copy_buys_machinery_and_runs_two_batches() -> io::Result<()> {
    let (firm, owner) = ("firm:lever_brothers", "organization:lever_brothers");
    let (mut w, center) = ordered_plant(firm, "soap")?;
    let plant = w.enterprises.lines[firm].plant.clone();
    assert_eq!(plant.shift_capacity(), 1);
    assert!(!w.player_directs(owner));
    assert!(!w.technology_known_by(owner, CHEMISTRY, 0));

    // The workshop buys spare parts from the same shelf as the expansion.
    // Allow up to two milli-units per 450-worker shift beside the whole machine.
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    let lot = plant.outputs["soap"] as f64 / 1000.;
    let price = w.macro_economy.local[&center].goods["soap"].unit_price();
    w.prepay_test_order(firm, &center, "soap", (2. * lot * price).ceil() as i64);
    let opening_machinery = 1. + 2. * OBSERVATIONS as f64 / 1000.;
    w.macro_economy.set_test_local_inventory(&center, "machinery", opening_machinery);
    let node = w.macro_economy.local.get_mut(&center).unwrap();
    node.goods.get_mut("machinery").unwrap().set_price(100.);
    node.set_test_factory_order("soap", (OBSERVATIONS + 2) as f64 * lot);

    let gap = i64::from(super::spacing(w.technologies()[CHEMISTRY].research_days));
    for i in 0..OBSERVATIONS {
        close_shift(&mut w, 8 + i as i64 * gap, None)?;
        assert_eq!(w.enterprises.industry_daily_batches.get(firm), Some(&1));
        assert_eq!(w.research_committed_from(owner, CHEMISTRY), None);
        let balances = w.enterprises.material_stock(firm).unwrap();
        for (good, amount) in &plant.inputs {
            assert_eq!(balances[good], plant.remaining_material_milli(good) - *amount * (i as i64 + 1));
        }
        if i + 1 < OBSERVATIONS { close_practice(&mut w)?; }
    }
    let day = w.clock.current_day();
    assert_eq!(w.credit_center(w.credit_plant(owner)?)?, center);
    let before_purchase = w.macro_economy.local[&center].goods["machinery"].inventory;
    assert!((1.0..opening_machinery).contains(&before_purchase));
    let market = w.macro_economy.markets()[&plant.polity].id.clone();
    let seller = crate::formal_ledger::Ledger::market_account_id(&market);
    let (_, cost) = w.macro_economy.credit_spot_quote(&plant.polity, &center, "machinery", 1000)?;
    let buyer_cash = w.ledger.default_account(firm).unwrap().available;
    let seller_cash = w.ledger.market_cash(&market);
    let conservation = w.ledger.cash_conservation();
    let stock = w.enterprises.material_stock(firm).unwrap().clone();
    let made = w.macro_economy.pending_factory_output(&center, "soap").0;
    assert_eq!(made, OBSERVATIONS as i64 * plant.outputs["soap"]);
    assert!(cost > 0 && buyer_cash >= cost);

    // Submit the same self-financed order as the AI. Its timing is controlled
    // here. The ordinary operator, knowledge, stock and cash checks all run.
    let order = "soap_copy";
    let receipt = format!("private_credit:investment:{order}");
    assert_eq!(w.industrial_practice_sources(owner, CHEMISTRY).len(), OBSERVATIONS - 1);
    assert!(!w.can_expand_industrial_line(&plant));
    let denied = w.expand_at_operated_site(order, owner, owner).unwrap_err();
    assert!(denied.to_string().contains("未获当前工艺的扩建授权"), "{denied}");
    close_practice(&mut w)?;
    assert_eq!(w.industrial_practice_assisted(owner, CHEMISTRY), Some(false));
    assert_eq!(w.research_committed_from(owner, CHEMISTRY), None);
    assert!(w.technology_known_by(owner, CHEMISTRY, day));
    assert!(w.can_expand_industrial_line(&plant));
    assert!(!w.can_commission_method(owner, &plant, "soap_works.steam"));
    assert!(!w.private_credit().investments.contains_key(order));
    assert!(w.ledger.payment(&receipt).is_none());
    assert_eq!(w.ledger.default_account(firm).unwrap().available, buyer_cash);
    assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory, before_purchase);

    w.expand_at_operated_site(order, owner, owner)?;
    let purchase = &w.private_credit().investments[order];
    assert!(purchase.expansion && purchase.organization == owner && purchase.commodity == "machinery");
    assert_eq!((purchase.quantity_milli, purchase.amount, purchase.minute), (1000, cost, day * MINUTES_PER_DAY));
    assert!(w.ledger.has_payment(&receipt, &plant.account(), &seller, cost, "capital_equipment", order));
    assert_eq!(w.ledger.default_account(firm).unwrap().available, buyer_cash - cost);
    assert_eq!(w.ledger.market_cash(&market), seller_cash + cost);
    assert_eq!(w.ledger.cash_conservation(), conservation);
    assert_eq!(w.macro_economy.local[&center].goods["machinery"].inventory, before_purchase - 1.);
    let site = &w.private_credit().sites[owner];
    assert_eq!((site.daily_capacity, site.peak_capacity), (2, 2));
    assert_eq!(site.equipment_value, w.equipment_book_value() + cost);
    assert_eq!(w.enterprises.lines[firm].state.operating_id(), Some("soap_works"));
    assert_eq!(w.macro_economy.pending_factory_output(&center, "soap").0, made);

    close_shift(&mut w, day + 1, Some(&center))?;
    assert!(!w.enterprises.industry_daily_batches.contains_key(firm));
    assert_eq!(w.private_credit().sites[owner].employed, 0);
    assert_eq!(w.enterprises.material_stock(firm), Some(&stock));
    assert_eq!(w.macro_economy.pending_factory_output(&center, "soap").0, made);
    close_shift(&mut w, day + 2, None)?;
    assert_eq!(w.enterprises.industry_daily_batches.get(firm), Some(&2),
        "{:?}", w.stopped_plant_attributions().get(firm));
    let shift = w.private_credit().production.iter().find(|p| p.organization == owner && p.day == day + 2).unwrap();
    assert_eq!((shift.batches, shift.workers), (2, 2 * plant.workers_per_batch));
    assert!(super::super::exchange::shift_receipts(&plant, (day + 2) * MINUTES_PER_DAY).iter()
        .any(|id| super::shift_present(&w.ledger, &plant, (day + 2) as u32, id)));
    for (good, amount) in &plant.inputs {
        assert_eq!(stock[good] - w.enterprises.material_stock(firm).unwrap()[good], 2 * amount);
    }
    assert_eq!(w.macro_economy.pending_factory_output(&center, "soap").0 - made, 2 * plant.outputs["soap"]);
    w.validate_industrial_practice()
}

#[test]
fn tech_practice_paid_chemistry_blocks_further_observations() -> io::Result<()> {
    let (firm, owner) = ("firm:bayer", "organization:bayer");
    let (mut w, _) = ordered_plant(firm, "industrial_chemicals")?;
    close_shift(&mut w, 1, None)?;
    close_practice(&mut w)?;
    assert_eq!(w.technology_v2.practice.0[owner][CHEMISTRY].len(), 1);
    w.start_research(owner, CHEMISTRY)?;
    assert!(w.research_committed_from(owner, CHEMISTRY).is_some());
    let next = 1 + i64::from(super::spacing(w.technologies()[CHEMISTRY].research_days));
    close_shift(&mut w, next, None)?;
    assert_eq!(w.enterprises.industry_daily_batches.get(firm), Some(&1));
    close_practice(&mut w)?;
    assert_eq!(w.technology_v2.practice.0[owner][CHEMISTRY].len(), 1);
    assert!(!w.technology_known_by(owner, CHEMISTRY, next));
    w.validate_industrial_practice()
}
