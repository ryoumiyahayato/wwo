use super::*;
use crate::tech_v2::milestones::ObservedFact;

#[test]
fn tech_armour_two_paid_breaches_seal_once_and_restore() -> io::Result<()> {
    const OWNER: &str = "organization:gov_british_isles_1900";
    const STATION: &str = "place:london";
    const LEAD: &str = "army:column_lead";
    const WING: &str = "army:column_wing";
    const ENEMY: &str = "army:column_target";
    const EVENT: &str = "mechanized_formation";

    // Controlled vehicle and contact fixtures. Exercise the real radio
    // payment and post-confirmation writeback, not AI planning or combat.
    let mut bootstrap = crate::formal_bootstrap::army::tests::opening();
    let mut catalog: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../../data/world_map/historical/tech_tree_1900.json"
    ))?;
    catalog["opening"][OWNER]["unlocked"] = serde_json::json!([COLUMN, VEHICLE]);
    catalog["opening"][OWNER]["agenda"] = serde_json::json!([]);
    bootstrap.technology_catalog = std::sync::Arc::new(serde_json::from_value(catalog)?);
    let mut w = bootstrap.create("empire_of_japan")?;
    // London opens at war. Buy local stock before either muster and
    // leave the four radio shifts' wages and electricity in the treasury.
    w.refresh_administrative_markets();
    let district = w.administrative_opening.places[STATION];
    let unit = w.market_unit_at(STATION).unwrap().to_owned();
    let center = w.stock_center(&unit, STATION);
    let market = w.macro_economy.markets()[&unit].id.clone();
    let payer = w.ledger.treasury_account(OWNER)?;
    let day = w.clock.current_day();
    let budget = 10_000;
    let required = budget + 4 * (8 + 1);
    let available = w.ledger.default_account(OWNER).unwrap().available;
    if available < required {
        w.macro_economy.fund_scenario_treasury(&unit, &mut w.ledger, &payer, day, required - available)?;
    }
    assert_eq!(w.treasury_armory_site(OWNER, &center), Some(district));
    for (good, quantity) in [("small_arms", 0.25), ("ammunition", 0.5), ("paper", 0.)] {
        w.macro_economy.set_test_local_inventory(&center, good, quantity);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(100.);
    }
    w.procure_government_stores(OWNER, &unit, &[district], budget)?;
    let on_hand = |world: &InitialWorld, good: &str| world.treasury_arms(OWNER, good)
        .filter(|(site, _, _)| *site == center.as_str()).map(|(_, _, n)| n).sum::<i64>();
    let rifles = on_hand(&w, "small_arms");
    let rounds = on_hand(&w, "ammunition");
    assert!(rifles >= 200 && rounds >= 8, "London rifles={rifles}, rounds={rounds}");
    for good in ["small_arms", "ammunition"] {
        assert!(w.ledger.payment(&format!("public_stock:{OWNER}:{day}:{good}")).unwrap().amount > 0);
    }
    for id in [LEAD, WING] {
        w.recruit_army(id, OWNER, STATION, 100, 5)?;
        assert_eq!(w.armies.units[id].ordnance.equipment_milli["small_arms"], 100);
        assert!(w.treasury_issue_authorized(id, "ammunition"));
        w.draw_treasury_arms(OWNER, "ammunition", &center, id, 4,
            crate::formal_bootstrap::finance::armories::Draw::Supply);
        let unit = w.armies.units.get_mut(id).unwrap();
        unit.composition = Some(ArmyComposition { infantry: 94, armor: 6, ..Default::default() });
        unit.ordnance.field_stores_milli.insert("ammunition".into(), 4);
        w.fixture_group_tank(id, id);
    }
    assert_eq!(on_hand(&w, "small_arms"), rifles - 200);
    assert_eq!(on_hand(&w, "ammunition"), rounds - 8);
    w.recruit_army(ENEMY, "organization:gov_empire_of_japan", "place:tokyo", 100, 5)?;
    w.refresh_administrative_markets();
    if w.ledger.opening_class_account(&center, 0).is_err() {
        w.ledger.open_household_accounts(&center, [0; 5])?;
    }
    let worker = w.ledger.opening_class_account(&center, 0)?;
    let seller = Ledger::market_account_id(&market);
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    let rail = w.settle_technology_v2_contacts(w.clock)?;
    w.close_technology_v2_evidence(w.clock, rail)?;
    for day in 2..=5 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        let rail = w.settle_technology_v2_contacts(w.clock)?;
        let facts = w.collect_technology_v2_evidence(w.clock, rail)?;
        let [x, y] = w.armies.units[LEAD].point;
        let target = [x + 0.01, y];
        let goal = MilitaryCell::at(target, 5).unwrap();
        let group = Group {
            wing: WING.into(), serial: w.group_hull(WING, day).unwrap(), enemy: ENEMY.into(),
            goal, start: [x, y], other: w.armies.units[WING].point, target, lift: None, signer: None,
        };
        let job = Job {
            day, owner: OWNER.into(), army: LEAD.into(), station: STATION.into(), center: center.clone(),
            task: Task::Rally, vehicle: w.group_hull(LEAD, day), group: Some(group.clone()),
            message: None, patrol: None, contact: None,
        };
        let batch = job.batch();
        let pool = w.armies.units[LEAD].pool.clone();
        let reference = format!("{job:?}:{pool}");
        let legs = [
            PaymentLeg { id: &format!("{batch}:pay"), from: &payer, to: &worker, amount: 8, kind: "wage", reference: &reference },
            PaymentLeg { id: &format!("{batch}:electricity_service"), from: &payer, to: &seller, amount: 1, kind: "goods", reference: "electricity_service" },
        ];
        w.ledger.with_market_seller(&market, |ledger|
            ledger.batch_payment(&batch, &legs, day * MINUTES_PER_DAY, &BTreeMap::new()))?;
        let watch = Shift { job, market: market.clone(), pool, rate: 1, prices: vec![1],
            received: None, scout_minute: None, breach: None };
        w.armies.motors.orders.radio.log.entry(LEAD.into()).or_default().push(watch);
        assert!(w.completed_armoured_formations(day).next().is_none());
        if day != 3 {
            for id in [LEAD, WING, ENEMY] {
                let unit = w.armies.units.get_mut(id).unwrap();
                unit.point = target;
                unit.cell = goal;
            }
            w.record_breach(LEAD, group, Breach { second: target, places: 6, combined: false });
            let n = if day == 2 { 1 } else { day - 2 };
            for id in [LEAD, WING] { assert_eq!(ammo(&w.armies.units[id]), 4 - n); }
            assert_eq!(w.completed_armoured_formations(day).next().unwrap().4, n as u32);
            if day == 2 {
                let duplicate = serde_json::from_slice(&serde_json::to_vec(&w.radios().log[LEAD][0])?)?;
                w.armies.motors.orders.radio.log.get_mut(LEAD).unwrap().push(duplicate);
                assert_eq!(w.completed_armoured_formations(day).next().unwrap().4, 1);
                w.armies.motors.orders.radio.log.get_mut(LEAD).unwrap().pop();
            }
        }
        w.close_technology_v2_milestones(w.clock, facts)?;
        let entries: Vec<_> = w.live_technology_v2().chronicle().entries().iter()
            .filter(|e| e.milestone_id == EVENT).collect();
        assert_eq!(entries.len(), usize::from(day >= 4));
        assert_eq!(w.live_technology_v2().pending_comets().iter().filter(|e| e.milestone_id == EVENT).count(), entries.len());
        if day == 4 {
            assert_eq!(entries[0].day, 4);
            assert_eq!(entries[0].subject_id, OWNER);
            assert_eq!(entries[0].origin.site_id, format!("rally:{LEAD}:{WING}"));
            assert_eq!(entries[0].origin.longitude_e6, (target[0] * 1_000_000.).round() as i32);
            assert_eq!(entries[0].evidence, ObservedFact::MechanizedFormation {
                active_armored_units_in_formation: 2, completed_formation_assignments: 2,
            });
            let history = w.live_technology_v2().chronicle().clone();
            w.technology_v2 = serde_json::from_slice(&serde_json::to_vec(&w.technology_v2)?)?;
            w.technology_v2.validate_clock(w.clock, &w.sources)?;
            assert_eq!(w.live_technology_v2().chronicle(), &history);
            assert!(w.close_technology_v2_milestones(w.clock, Vec::new()).is_err());
        }
    }
    Ok(())
}
