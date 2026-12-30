use super::*;
use crate::{
    formal_bootstrap::WorldBootstrap,
    formal_enterprise::EnterpriseOpening,
    formal_save::{read_native_slot, write_native_slot},
};
use std::sync::Arc;

fn conserved(world: &InitialWorld) {
    let (balances, authorized) = world.ledger.cash_conservation();
    assert_eq!(balances - authorized, 0);
}

// Keep opening firms, labor, accounts and local markets. Isolate twenty
// lines with one input outside the repair kit so withdrawals are measurable.
fn fixture(firms: &[&str]) -> InitialWorld {
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    let mut opening = EnterpriseOpening::default();
    for &firm in firms {
        let mut plant = world.enterprise_opening.industry[firm].clone();
        let center = world.credit_center(&plant).unwrap();
        plant.daily_capacity = 20;
        plant.workers_per_batch = 1;
        plant.inputs = BTreeMap::from([("iron_ore".into(), 1000)]);
        plant.outputs = BTreeMap::from([("steel".into(), 1000)]);
        for good in ["coal", "pig_iron", "lumber", "steel", "iron_ore"] {
            world.macro_economy.set_test_local_inventory(&center, good, 5_000.);
            let node = world.macro_economy.local.get_mut(&center).unwrap();
            node.goods.get_mut(good).unwrap().set_price(if good == "steel" { 500. } else { 10. });
        }
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        node.producer_cash = 10_000_000.;
        node.set_test_factory_order("steel", 100.);
        // These isolated shifts do not run the retail cycle. Back the fixture's
        // standing order from existing buyer funds rather than minting a new
        // voucher on each of its 20 lines. Even the longest case spans <100 days.
        world.prepay_test_order(firm, &center, "steel", 1_000_000);
        // The installed line, not just the opening catalogue, supplies the
        // live bill of materials. Keep this isolated 20-line fixture in sync.
        if let Some(line) = world.enterprises.lines.get_mut(firm) {
            line.plant = plant.clone();
        }
        opening.industry.insert(firm.to_owned(), plant);
    }
    world.enterprise_opening = Arc::new(opening);
    world
}

fn shift(world: &mut InitialWorld, local: &mut BTreeMap<String, LocalInputs>) {
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.settle_factory_shifts(world.clock(), local).unwrap();
    conserved(world);
}

const FIRM: &str = "firm:amoskeag";

#[test]
fn allocation_maintenance_retries_only_the_unpaid_target() {
    use crate::formal_bootstrap::allocation::AllocationChange;
    let mut world=fixture(&[FIRM]);
    let org=world.enterprise_opening.industry[FIRM].organization();
    let mut local=world.local_economic_inputs(&BTreeMap::new());
    world.apply_player_allocation(&org,AllocationChange::Target("upkeep".into(),Some(Satisfaction::Low))).unwrap();
    for _ in 0..SERVICE_DAYS {shift(&mut world,&mut local);}
    let wear=world.enterprises.industry_wear[FIRM];
    assert_eq!((wear.overdue_lines,wear.repaired_in_cycle),(15,5));
    let restored:AssetWear=serde_json::from_value(serde_json::to_value(wear).unwrap()).unwrap();
    assert_eq!(restored.outstanding(Satisfaction::Low),0);
    assert_eq!(restored.outstanding(Satisfaction::High),10);
    shift(&mut world,&mut local);
    assert!(!world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:29")));
    assert_eq!(world.enterprises.industry_wear[FIRM].overdue_lines,15);
    world.apply_player_allocation(&org,AllocationChange::Target("upkeep".into(),None)).unwrap();
    shift(&mut world,&mut local);
    assert!(world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:30")));
    assert_eq!(world.enterprises.industry_wear[FIRM].overdue_lines,0);
}

#[test]
fn acquired_site_repairs_debit_the_runtime_operator_only() {
    use crate::formal_bootstrap::{
        finance::private_credit::EnterpriseStatus, organization_registration::Organization,
    };
    let mut world=fixture(&[FIRM]);
    let plant=world.enterprise_opening.industry[FIRM].clone();
    let id=plant.organization();
    let buyer=IndustrialPlant::workshop_plant(1,"Buyer","united_states_1900",
        world.administrative_opening.region_id(plant.district_id).unwrap(),plant.district_id,
        &plant.labor_pool,"oil_refinery").unwrap();
    let row=Organization::runtime_factory(&buyer,"place:new_york",world.organization(&id).unwrap());
    world.ledger.open_firm(&buyer.firm(),&buyer.account(),0).unwrap();
    world.ledger.transfer("fixture:repair",&plant.account(),&buyer.account(),1_000,0,
        "capital_equipment",&buyer.firm()).unwrap();
    world.register_civil_org(&row).unwrap();
    world.runtime_organizations.insert(row.id.clone(),row);
    // Isolate the post-sale state. The site and its wear stay in place.
    world.register_financed_plant(&id,&plant);
    let site=world.finance.private_credit.sites.get_mut(&id).unwrap();
    site.operator=buyer.organization();
    site.status=EnterpriseStatus::Acquired;
    site.settlement_account=buyer.account();
    world.finance.private_credit.rebuild_operator_assets();
    world.clock.advance_minutes(29*MINUTES_PER_DAY).unwrap();
    world.enterprises.industry_wear.insert(FIRM.into(), AssetWear {
        overdue_lines:20,loss_bp:OVERDUE_WEAR_BP,..Default::default()
    });
    let roster=world.factory_roster();
    assert_eq!(roster,vec![(FIRM.to_owned(),buyer.organization(),buyer.firm())]);
    let opening=world.ledger.open_factory_day(29,roster,|_|0).unwrap();
    let quotes=world.factory_overhauls();
    let price=quotes[FIRM];
    assert!(price>0);
    world.ledger.plan_factory_week(opening,&BTreeMap::new(),&quotes).unwrap();
    let original=world.ledger.default_account(FIRM).unwrap().cash;
    world.service_factory_assets(world.clock()).unwrap();
    assert!(world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:29")));
    assert_eq!(world.ledger.default_account(FIRM).unwrap().cash,original);
    assert_eq!(world.ledger.default_account(&buyer.firm()).unwrap().cash,1_000-price);
    assert_eq!(world.enterprises.industry_wear[FIRM],AssetWear::default());
    conserved(&world);
}

#[test]
fn stopped_production_can_service_paid_overdue_lines_without_reopening() {
    use crate::formal_bootstrap::allocation::AllocationChange::{Start, Stop};
    let mut world=fixture(&[FIRM]);
    let plant=world.enterprise_opening.industry[FIRM].clone();
    let org=plant.organization();
    let center=world.credit_center(&plant).unwrap();
    let mut local=world.local_economic_inputs(&BTreeMap::new());
    world.apply_player_allocation(&org,Stop("upkeep".into())).unwrap();
    for _ in 1..SERVICE_DAYS { shift(&mut world,&mut local); }
    assert!(world.apply_player_allocation(&org,Start("upkeep".into())).is_err());
    shift(&mut world,&mut local);
    assert_eq!(world.enterprises.industry_wear[FIRM].overdue_lines,20);
    world.apply_player_allocation(&org,Stop("production".into())).unwrap();
    world.apply_player_allocation(&org,Start("upkeep".into())).unwrap();
    world.macro_economy.set_test_local_inventory(&center,"steel",0.);
    shift(&mut world,&mut local);
    assert!(world.org_registry.allocation.pending(&org,"upkeep"));
    assert!(!world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:29")));
    assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory,5_000.);
    world.macro_economy.set_test_local_inventory(&center,"steel",1.);
    shift(&mut world,&mut local);
    assert!(!world.org_registry.allocation.pending(&org,"upkeep"));
    assert!(world.org_registry.allocation.stopped(&org,"production"));
    assert!(!world.enterprises.industry_daily_batches.contains_key(FIRM));
    assert!(world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:30")));
    assert_eq!(world.enterprises.industry_wear[FIRM],AssetWear::default());
    assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory,4_999.);
}

#[test]
fn three_continents_buy_complete_kits_after_28_working_days_without_profit_review() {
    let firms = [FIRM, "firm:horrockses", "firm:mitsubishi_goshi"];
    let mut world = fixture(&firms);
    let mut local = world.local_economic_inputs(&BTreeMap::new());
    for _ in 1..SERVICE_DAYS {
        shift(&mut world, &mut local);
    }
    for firm in firms {
        assert_eq!(world.enterprises.industry_wear[firm].operating_days, 27);
        assert!(!world.ledger.personal_receipts(firm).any(|r| r.id.starts_with("upkeep:")));
    }
    // Inspect both sides of service separately from the shift's wholesale payout.
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.settle_industrial_plants(world.clock(), &mut local).unwrap();
    let before = firms.map(|firm| {
        let plant = &world.enterprise_opening.industry[firm];
        let center = world.credit_center(plant).unwrap();
        let seller = &world.macro_economy.markets()[&plant.polity].id;
        let stock =
            UPKEEP.map(|(good, _)| world.macro_economy.markets()[&plant.polity].commodities[good].inventory);
        (
            world.ledger.default_account(firm).unwrap().cash,
            world.ledger.market_cash(seller),
            world.macro_economy.local[&center].receipts_due,
            stock,
        )
    });
    let conservation = world.ledger.cash_conservation();
    let vouchers = world.ledger.monetary_vouchers().len();
    world.service_factory_assets(world.clock()).unwrap();
    for (firm, (cash, sales, due, aggregate)) in firms.into_iter().zip(before) {
        let plant = &world.enterprise_opening.industry[firm];
        let center = world.credit_center(plant).unwrap();
        let domestic = &world.macro_economy.markets()[&plant.polity];
        let node = &world.macro_economy.local[&center];
        let mut paid = 0;
        for ((good, milli), stock) in UPKEEP.into_iter().zip(aggregate) {
            let quantity = milli * plant.daily_capacity;
            let (_, bill) = world.macro_economy.credit_spot_quote(&plant.polity, &center, good, quantity).unwrap();
            assert!(world.ledger.has_payment(
                &format!("upkeep:{firm}:28:{good}"),
                &plant.account(),
                &format!("account:market_receipts:{}", domestic.id),
                bill,
                "goods",
                good
            ));
            paid += bill;
            let units = quantity as f64 / 1000.;
            assert!((5_000. - node.goods[good].inventory - units).abs() < 1e-8);
            assert!((stock - domestic.commodities[good].inventory - units).abs() < 1e-8);
        }
        assert!(paid > 0);
        assert_eq!(cash - world.ledger.default_account(firm).unwrap().cash, paid);
        assert_eq!(world.ledger.market_cash(&domestic.id) - sales, paid);
        assert_eq!(node.receipts_due - due, paid);
        assert_eq!(world.enterprises.industry_wear[firm], AssetWear::default());
        assert!(!purchase_upkeep(
            &mut world.ledger,
            &mut world.macro_economy,
            plant,
            firm,
            &center,
            plant.daily_capacity,
            28 * MINUTES_PER_DAY
        )
        .unwrap());
    }
    assert_eq!(world.ledger.monetary_vouchers().len(), vouchers);
    assert_eq!(world.ledger.cash_conservation(), conservation);
    shift(&mut world, &mut local);
    for firm in firms {
        assert_eq!(world.enterprises.industry_daily_batches[firm], 20);
    }
}

#[test]
fn reserved_cash_blocks_the_whole_kit_and_idle_days_do_not_age_equipment() {
    let mut world = fixture(&[FIRM]);
    let mut local = world.local_economic_inputs(&BTreeMap::new());
    let plant = world.enterprise_opening.industry[FIRM].clone();
    let center = world.credit_center(&plant).unwrap();
    for _ in 1..SERVICE_DAYS {
        shift(&mut world, &mut local);
    }
    world.enterprises.set_operating(FIRM, false);
    shift(&mut world, &mut local);
    assert_eq!(world.enterprises.industry_wear[FIRM].operating_days, 27);
    world.enterprises.set_operating(FIRM, true);
    world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    world.settle_industrial_plants(world.clock(), &mut local).unwrap();
    let hold = world.ledger.default_account(FIRM).unwrap().available - 10;
    world.ledger.reserve("test:hold", &plant.account(), hold).unwrap();
    let cash = world.ledger.cash_conservation();
    world.service_factory_assets(world.clock()).unwrap();
    let wear = world.enterprises.industry_wear[FIRM];
    assert_eq!((wear.overdue_lines, wear.loss_bp), (20, OVERDUE_WEAR_BP));
    assert_eq!(world.ledger.default_account(FIRM).unwrap().available, 10);
    for (good, _) in UPKEEP {
        assert_eq!(world.macro_economy.local[&center].goods[good].inventory, 5_000.);
    }
    assert_eq!(world.ledger.cash_conservation(), cash);
    world.ledger.release("test:hold", hold).unwrap();
    shift(&mut world, &mut local);
    assert!(world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:30")));
    assert_eq!(world.enterprises.industry_wear[FIRM].overdue_lines, 0);
}

#[test]
fn missing_steel_reduces_real_batches_then_two_paid_deliveries_restore_the_fleet() {
    let mut world = fixture(&[FIRM]);
    let mut local = world.local_economic_inputs(&BTreeMap::new());
    let plant = world.enterprise_opening.industry[FIRM].clone();
    let center = world.credit_center(&plant).unwrap();
    world.macro_economy.set_test_local_inventory(&center, "steel", 0.);
    let mut actual = 0;
    for day in 1..=56 {
        shift(&mut world, &mut local);
        let wear = world.enterprises.industry_wear[FIRM];
        let batches = world.enterprises.industry_daily_batches[FIRM];
        assert_eq!(wear.loss_bp, (day - 27_i64).max(0) * OVERDUE_WEAR_BP);
        assert_eq!(wear.overdue_lines, day / 28 * 20);
        assert!((18..=20).contains(&batches));
        actual += batches;
        assert!(!world.enterprises.industry_restart_limits.contains_key(FIRM));
    }
    assert_eq!(actual, 56 * 20 - (1..=28).sum::<i64>() * 20 * OVERDUE_WEAR_BP / FULL_BP);
    assert_eq!(world.macro_economy.local[&center].goods["iron_ore"].inventory, 5_000. - actual as f64);
    assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, 5_000.);
    assert!(!world.ledger.personal_receipts(FIRM).any(|r| r.id.starts_with("upkeep:")));
    world.macro_economy.set_test_local_inventory(&center, "steel", 1.);
    shift(&mut world, &mut local);
    assert_eq!(world.enterprises.industry_wear[FIRM].overdue_lines, 20);
    assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, 4_999.);
    shift(&mut world, &mut local);
    let repaired = world.enterprises.industry_wear[FIRM];
    assert_eq!((repaired.overdue_lines, repaired.loss_bp), (0, 725 - REPAIR_BP));
    for day in [57, 58] {
        assert!(world.ledger.has_payment_batch(&format!("upkeep:{FIRM}:{day}")));
    }
    assert!((world.macro_economy.local[&center].goods["steel"].inventory - 0.6).abs() < 1e-9);
    for _ in 0..8 {
        shift(&mut world, &mut local);
    }
    assert_eq!(world.enterprises.industry_wear[FIRM].loss_bp, 0);
    assert_eq!(world.enterprises.industry_daily_batches[FIRM], 20);
    assert_eq!(world.enterprise_opening.industry[FIRM].daily_capacity, 20);
}

#[test]
fn wear_limits_only_the_shift_and_preserves_a_stricter_restart() {
    let mut world = fixture(&[FIRM]);
    let mut local = world.local_economic_inputs(&BTreeMap::new());
    let center = world.credit_center(&world.enterprise_opening.industry[FIRM]).unwrap();
    world.macro_economy.set_test_local_inventory(&center, "steel", 0.);
    world
        .enterprises
        .industry_wear
        .insert(FIRM.into(), AssetWear { loss_bp: MAX_LOSS_BP, overdue_lines: 20, ..Default::default() });
    world.enterprises.industry_restart_limits.insert(FIRM.into(), 1);
    shift(&mut world, &mut local);
    assert_eq!(world.enterprises.industry_daily_batches[FIRM], 1);
    assert_eq!(world.enterprises.industry_restart_limits[FIRM], 2);
    world.enterprises.industry_restart_limits.insert(FIRM.into(), 15);
    shift(&mut world, &mut local);
    assert_eq!(world.enterprises.industry_daily_batches[FIRM], 11);
    assert_eq!(world.enterprises.industry_restart_limits[FIRM], 15);
}

#[test]
fn prolonged_neglect_preserves_55_percent_even_for_indivisible_lines() {
    let mut wear = AssetWear { overdue_lines: 10, ..Default::default() };
    for _ in 0..365 {
        wear.finish_day(true, 0);
    }
    assert_eq!(wear.loss_bp, 4_500);
    assert_eq!(wear.shift_limit(100), 55);
    assert_eq!((0..100).map(|_| wear.shift_limit(1)).sum::<i64>(), 55);
    assert!(!AssetWear { loss_bp: 4_501, ..wear }.valid(365, 10));
    assert!(!AssetWear { operating_days: 28, ..wear }.valid(365, 10));
    assert!(!AssetWear { overdue_lines: 21, ..wear }.valid(56, 10));
}

#[test]
fn native_slot_replays_unpaid_wear_and_rounding_and_legacy_starts_intact() -> io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("united_states_1900")?;
    let center = world.credit_center(&world.enterprise_opening.industry[FIRM])?;
    for day in 1..=30 {
        // Keep the mill commissioned but leave no repair metals on its local shelf.
        for (good, stock, price) in [
            ("raw_cotton", 100., 10.),
            ("coal", 100., 10.),
            ("cotton_cloth", 0., 1_100.),
            ("steel", 0., 100.),
            ("pig_iron", 0., 100.),
        ] {
            world.macro_economy.set_test_local_inventory(&center, good, stock);
            world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(price);
        }
        world.prepay_test_order(FIRM, &center, "cotton_cloth", 100 * 1_100);
        world.macro_economy.local.get_mut(&center).unwrap().set_test_factory_order("cotton_cloth", 100.);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        assert!(world.enterprises.industry_daily_batches.contains_key(FIRM), "day {day}");
        conserved(&world);
    }
    let wear = world.enterprises.industry_wear[FIRM];
    assert!(wear.overdue_lines > 0 && wear.loss_bp > 0 && wear.lost_batch_remainder > 0);
    let path = std::env::temp_dir().join(format!("wwo-wear-{}.json", std::process::id()));
    write_native_slot(&path, &world)?;
    let resumed = read_native_slot(&path, &bootstrap);
    std::fs::remove_file(path)?;
    let mut resumed = resumed?;
    assert_eq!(world.enterprises.industry_wear, resumed.enterprises.industry_wear);
    for game in [&mut world, &mut resumed] {
        for (good, _) in UPKEEP {
            game.macro_economy.set_test_local_inventory(&center, good, 100.);
        }
        game.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        assert!(game.ledger.has_payment_batch(&format!("upkeep:{FIRM}:31")));
        conserved(game);
    }
    let mut saved = world.snapshot();
    assert!(saved == resumed.snapshot(), "native world diverged after the repair");
    drop(resumed);
    saved["enterprises"].as_object_mut().unwrap().remove("industry_wear");
    let legacy = bootstrap.restore_native(serde_json::from_value(saved)?)?;
    assert!(legacy.enterprises.industry_wear.is_empty());
    assert_eq!(legacy.ledger.cash_conservation(), world.ledger.cash_conservation());
    Ok(())
}
