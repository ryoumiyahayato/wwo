//! Bounded, scripted scenarios using the formal clock, stocks, ledger and roster.
//! Opening stock/cash shocks are test fixtures, not forecasts or historical estimates.
use super::*;
use crate::land_battle::{FormationTerrain, LandCombatModifiers};

// Diagnose the first differing native leaf only after exact equality fails.
// Keep the original roundtrip requirement; do not tolerate or rewrite values.
fn first_native_difference(saved: &serde_json::Value, restored: &serde_json::Value, path: &str) -> Option<String> {
    use serde_json::Value;
    if saved == restored { return None; }
    match (saved, restored) {
        (Value::Object(left), Value::Object(right)) => {
            for (key, value) in left {
                let child = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                let Some(other) = right.get(key) else {
                    return Some(format!("{child}: saved={value}, restored=<missing>"));
                };
                if let Some(difference) = first_native_difference(value, other, &child) {
                    return Some(difference);
                }
            }
            for (key, value) in right {
                if !left.contains_key(key) {
                    let child = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                    return Some(format!("{child}: saved=<missing>, restored={value}"));
                }
            }
            None
        }
        (Value::Array(left), Value::Array(right)) => {
            for (index, (value, other)) in left.iter().zip(right).enumerate() {
                if let Some(difference) = first_native_difference(value, other, &format!("{path}/{index}")) {
                    return Some(difference);
                }
            }
            Some(format!("{path}/length: saved={}, restored={}", left.len(), right.len()))
        }
        (Value::String(left), Value::String(right))
            if left.trim_start().starts_with(['{', '[']) && right.trim_start().starts_with(['{', '[']) => {
            if let (Ok(left_json), Ok(right_json)) = (
                serde_json::from_str::<Value>(left), serde_json::from_str::<Value>(right),
            ) {
                if let Some(difference) = first_native_difference(&left_json, &right_json, &format!("{path}::<json>")) {
                    return Some(difference);
                }
            }
            Some(format!("{path}: saved={saved}, restored={restored}"))
        }
        _ => Some(format!("{path}: saved={saved}, restored={restored}")),
    }
}

fn fund(w: &mut InitialWorld, owner: &str, cash: i64, label: &str) {
    let firm = format!("firm:wave5_{label}");
    let account = format!("account:wave5_{label}");
    w.ledger.open_firm(&firm, &account, cash).unwrap();
    let treasury = w.ledger.treasury_account(owner).unwrap();
    w.ledger.transfer(&format!("wave5-capital:{label}"), &account, &treasury, cash, 0, "opening_cash", owner).unwrap();
}
fn settle_opening_fronts(w: &mut InitialWorld, owner: &str) {
    let others: Vec<_> = w.government_roster().filter(|g| w.bilateral_relation(owner,&g.identity.id)
        .is_some_and(|r| r.conflict != Conflict::Peace)).map(|g|g.identity.id.clone()).collect();
    for (i,other) in others.into_iter().enumerate() {
        diplomacy(w,&format!("wave5_initial_peace_{i}"),owner,&other,DiplomaticAction::MakePeace {cede:BTreeSet::new()});
    }
}
fn ledger_total(w: &InitialWorld) -> i128 {
    use crate::formal_save::{field, integer, map, tagged};
    let snapshot = w.ledger.snapshot();
    tagged(field(map(&snapshot).unwrap(),"accounts").unwrap(),"array").unwrap().iter()
        .map(|a| i128::from(integer(field(map(a).unwrap(),"balance").unwrap()).unwrap())).sum()
}

#[test]
fn composition_store_cash_and_survivors_are_conserved_on_three_continents() {
    let b = opening();
    for (i,(place,owner,_,scale)) in CASES.into_iter().enumerate() {
        let mut w = b.create("empire_of_japan").unwrap();
        let id = "army:combined";
        w.recruit_army(id,owner,place,1000,scale).unwrap();
        let composition = ArmyComposition { infantry: 700, cavalry: 100, artillery: 200, armor: 0 };
        w.set_army_composition(owner,id,composition).unwrap();
        assert!(w.set_army_composition(owner,id,ArmyComposition { infantry: 500, armor:500, ..Default::default() }).is_err());
        assert!(!w.armor_available(owner));
        for good in MILITARY_GOODS { assert!(w.macro_economy.commodity_info(good).is_some(),"{good}"); }
        w.refresh_administrative_markets();
        let unit = w.market_unit_at(place).unwrap().to_owned();
        let center = w.stock_center(&unit,place);
        for good in MILITARY_GOODS { w.macro_economy.set_test_local_inventory(&center,good,100.); }
        fund(&mut w,owner,1_000_000,&format!("case{i}"));
        let total = ledger_total(&w);
        let cash = w.ledger.default_account(owner).unwrap().available;
        let sites = w.army_sites().unwrap();
        w.procure_army_day(id,&sites).unwrap();
        let army = &w.armies()[id];
        assert_eq!(army.ordnance.equipment_bp,10_000);
        assert_eq!(army.ordnance.ammunition_bp,10_000);
        assert_eq!(army.effective_composition().total(),Some(army.strength));
        assert!(army.ordnance.last_spending>0);
        assert_eq!(cash - w.ledger.default_account(owner).unwrap().available,army.ordnance.last_spending);
        assert_eq!(total,ledger_total(&w));
        let before_retry = w.snapshot();
        w.procure_army_day(id,&sites).unwrap();
        assert!(before_retry == w.snapshot(),"purchase retry changed world");
        let resumed = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        assert!(w.snapshot() == resumed.snapshot(),"native military roundtrip changed world");
        let pool = w.armies()[id].pool.clone();
        let population = w.population.resident_pool(&pool).unwrap();
        w.record_battle_casualties(id,100).unwrap();
        assert_eq!(w.armies()[id].strength,900);
        let dead = population - w.population.resident_pool(&pool).unwrap();
        assert!(dead > 0 && dead < 100);
        let living = w.armies()[id].strength + w.armies()[id].condition.wounded;
        assert_eq!(w.disband_army(owner,id).unwrap(),living);
        assert_eq!(w.population.resident_pool(&pool).unwrap(),population-dead);
        assert_eq!(w.service.assigned_cohorts(&pool,&ServiceTarget::Strategic(id.into())).count(),0);
        assert!(w.military_depot(owner).unwrap().values().any(|n|*n>0));
        let depots = w.snapshot()["armies"]["depots"].clone();
        assert_eq!(w.disband_army(owner,id).unwrap(),0);
        assert_eq!(depots,w.snapshot()["armies"]["depots"]);
        b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
        let mut legacy = before_retry;
        let row = legacy["armies"]["units"][id].as_object_mut().unwrap();
        row.remove("composition");row.remove("ordnance");
        legacy["armies"].as_object_mut().unwrap().remove("war");
        legacy["armies"].as_object_mut().unwrap().remove("depots");
        let old = b.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert_eq!(old.armies()[id].effective_composition(),ArmyComposition::infantry(1000));
        let mut bad = w.snapshot();
        bad["armies"]["units"][id]["composition"]["armor"] = 1.into();
        assert!(b.restore_native(serde_json::from_value(bad).unwrap()).is_err());
    }
}

#[test]
fn empty_treasury_or_stock_cannot_buy_full_combat_readiness() {
    let b = opening();
    let (place,owner,_,scale) = CASES[0];
    for funded in [false,true] {
        let mut w = b.create("empire_of_japan").unwrap();
        w.recruit_army("army:short",owner,place,1000,scale).unwrap();
        w.refresh_administrative_markets();
        if funded { fund(&mut w,owner,100_000,"short"); }
        let unit = w.market_unit_at(place).unwrap().to_owned();
        let center = w.stock_center(&unit,place);
        w.macro_economy.set_test_local_inventory(&center,"ammunition",if funded {0.} else {100.});
        let sites=w.army_sites().unwrap();
        w.procure_army_day("army:short",&sites).unwrap();
        let a=&w.armies()["army:short"];
        assert_eq!(a.ordnance.ammunition_bp,0);
        assert!(a.combat_readiness_bp()<=1000);
        assert!(a.morale<100);
        if !funded { assert_eq!(a.ordnance.last_spending,0); }
    }
}

#[test]
fn combined_arms_change_actual_tactical_damage_and_terrain_mobility() {
    use crate::battlefield_terrain::{BattlefieldTerrain, GameParcel, GameGround};
    let choices = [ArmyComposition::infantry(1000),ArmyComposition { infantry:700, artillery:300,..Default::default() },
        ArmyComposition { infantry:500, armor:500,..Default::default() }];
    let mut rows=Vec::new();
    for (name,composition) in ["Infantry","Infantry + artillery","Armor assault"].into_iter().zip(choices) {
        for (terrain_name,kind,ground) in [("Open",FormationTerrain::Open,GameGround::Open),
            ("Rough",FormationTerrain::Rough,GameGround::Open),("Urban",FormationTerrain::Urban,GameGround::Street)] {
            let profile=composition.modifiers(true);
            let board=if terrain_name=="Rough" {
                let parcels=(0..51*51).map(|n| GameParcel {elevation_dm: ((n/51)%2*4000) as i16,..Default::default()}).collect();
                BattlefieldTerrain::from_game_parcels(1000,parcels).unwrap()
            } else { BattlefieldTerrain::from_game_parcels(50_000,vec![GameParcel {ground,..Default::default()};4]).unwrap() };
            let mut battle=LandBattle::new([0.,0.]);
            for u in &mut battle.units { u.health=0; }
            battle.units[0].health=100;battle.units[0].position=[0.,0.];
            battle.units[10].health=100;battle.units[10].position=[0.,30.];battle.units[10].ammo=0;
            battle.advance_reporting(1,&board,Default::default(),[profile,LandCombatModifiers::default()], |_| {});
            battle.advance_reporting(6,&board,Default::default(),[profile,LandCombatModifiers::default()], |_| {});
            rows.push(json!({"composition":name,"terrain":terrain_name,"firepower_bp":profile.firepower_bp(kind),
                "mobility_bp":profile.mobility_bp(kind),"confirmed_damage":100-battle.units[10].health}));
        }
    }
    assert!(rows[3]["confirmed_damage"].as_u64()>rows[0]["confirmed_damage"].as_u64());
    assert!(rows[6]["confirmed_damage"].as_u64()>rows[0]["confirmed_damage"].as_u64());
    let cav=ArmyComposition {cavalry:1000,..Default::default()}.modifiers(false);
    assert!(cav.mobility_bp(FormationTerrain::Open)>choices[0].modifiers(false).mobility_bp(FormationTerrain::Open));
    if let Ok(dir)=std::env::var("WWO_WAVE5_EXPORT") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(std::path::Path::new(&dir).join("composition.json"),serde_json::to_vec_pretty(&rows).unwrap()).unwrap();
    }
}

fn civilian_adults(w: &InitialWorld, pool: &str) -> u64 {
    w.population.cohorts_in(pool).filter(|(_,d,_)| d.age_bounds(w.clock).is_some_and(|(a,b)|a>=18&&b<=64))
        .map(|(c,_,n)| n-w.service.cohort_serving(pool,c)).sum()
}

#[test]
fn wave5_campaign_180_days_exports_formal_market_war_and_demobilization() {
    let b=opening();
    let mut w=b.create_sovereign("british_isles_1900").unwrap();
    let (place,owner,district,scale)=CASES[0];
    let (enemy_place,enemy,_,enemy_scale)=CASES[1];
    assert!(w.player_directs(owner));
    settle_opening_fronts(&mut w,owner);
    let id="army:campaign";
    w.recruit_army(id,owner,place,10_000,scale).unwrap();
    w.set_army_composition(owner,id,ArmyComposition {infantry:7000,artillery:3000,..Default::default()}).unwrap();
    w.set_tax_rates(owner,crate::formal_bootstrap::finance::TaxRates {domestic_bp:0,import_bp:0}).unwrap();
    fund(&mut w,owner,1_000_000,"campaign");fund(&mut w,enemy,1_000_000,"opponent");
    w.refresh_administrative_markets();
    let unit=w.market_unit_at(place).unwrap().to_owned();
    let center=w.stock_center(&unit,place);
    // Cover opening civilian coal demand so the first shortage isolates ammunition.
    for (good,n) in [("small_arms",20.),("ammunition",20.),("coal",100_000.),("coke",100.),("pig_iron",100.),("steel",200.),("crude_petroleum",100.),("machinery",20.)] {
        w.macro_economy.set_test_local_inventory(&center,good,n);
    }
    diplomacy(&mut w,"wave5_war",owner,enemy,DiplomaticAction::DeclareWar);
    let pool=w.armies()[id].pool.clone();
    let district=AdminId::from_pixel(district).unwrap();
    let mut rows=Vec::new();
    let mut peace_labor_gain=0;
    for day in 1..=180 {
        let target=day*MINUTES_PER_DAY;
        w.advance_migrated_domains(target-w.clock.snapshot().total_minutes,&BTreeMap::new()).unwrap();
        assert_eq!(w.clock.current_day(),day);
        // Scripted, funded enemy raids resolve through the same contact and projectile
        // code as play. No manual casualty, fatigue or unrest injection is used.
        if [10,25,40,55,70,85].contains(&day) && w.armies()[id].strength>0 {
            let raid=format!("army:raid_{day}");
            w.recruit_army(&raid,enemy,enemy_place,600,enemy_scale).unwrap();
            let sites=w.army_sites().unwrap();w.procure_army_day(&raid,&sites).unwrap();
            let a=w.armies()[id].clone();
            let r=w.armies.units.get_mut(&raid).unwrap();r.point=a.point;r.cell=a.cell;
            w.deploy_armies(id,Some(&raid),a.cell,None).unwrap();
            w.advance_active_land_battle(6000,None,Default::default()).unwrap();
            w.finish_land_battle();
            w.disband_army(enemy,&raid).unwrap();
        }
        if day==90 {
            let before=civilian_adults(&w,&pool);
            let living=w.armies()[id].strength+w.armies()[id].condition.wounded;
            diplomacy(&mut w,"wave5_peace",owner,enemy,DiplomaticAction::MakePeace {cede:BTreeSet::new()});
            peace_labor_gain=civilian_adults(&w,&pool)-before;
            assert_eq!(peace_labor_gain,living);
            assert_eq!(w.armies()[id].strength,0);
        }
        let a=&w.armies()[id];let country=w.war_exhaustion(owner).unwrap();
        let effects=w.district_war_effects(district).unwrap();
        let stocks:BTreeMap<_,_>=MILITARY_GOODS.into_iter().map(|g| (g,w.macro_economy.local_good(&center,g).unwrap().inventory)).collect();
        rows.push(json!({"day":day,"strength":a.strength,"wounded":a.condition.wounded,"deaths":country.deaths,
            "war_exhaustion":country.war_exhaustion,"district_exhaustion":effects.war_exhaustion,
            "war_unrest":effects.unrest_bp,"antiwar":effects.antiwar_bp,"radicalization":effects.radicalization_bp,
            "civilian_adults":civilian_adults(&w,&pool),"returned":country.demobilized,
            "recruitment_bp":w.recruitment_response_bp(owner,district),"stocks":stocks,
            "purchases":a.ordnance.last_bought_milli,"spending":a.ordnance.last_spending,
            "ammo_bp":a.ordnance.ammunition_bp,"equipment_bp":a.ordnance.equipment_bp,
            "readiness_bp":a.combat_readiness_bp(),"at_war":w.active_opponent(owner).is_some()}));
        if day==45 || day==95 {
            let snapshot=w.snapshot();
            let restored=b.restore_native(serde_json::from_value(snapshot.clone()).unwrap()).unwrap();
            let restored_snapshot=restored.snapshot();
            assert!(snapshot == restored_snapshot,
                "campaign native roundtrip changed world at day {day}: {}",
                first_native_difference(&snapshot, &restored_snapshot, "$").unwrap_or_else(|| "no differing leaf".into()));
            w=restored;
        }
        if day%15==0 { eprintln!("wave5 campaign: day {day}, exhaustion {}, deaths {}",rows.last().unwrap()["war_exhaustion"],rows.last().unwrap()["deaths"]); }
    }
    assert!(peace_labor_gain>0);
    assert!(rows[0]["readiness_bp"].as_u64().unwrap()>8000);
    assert_eq!(rows[5]["ammo_bp"],0);
    assert!(rows[5]["readiness_bp"].as_u64().unwrap()<2000);
    assert!(rows[89]["deaths"].as_u64().unwrap()>0);
    assert!(rows.iter().any(|r|r["war_unrest"].as_u64().unwrap()>0));
    assert!(rows[179]["war_exhaustion"].as_u64()<rows[89]["war_exhaustion"].as_u64());
    assert!(rows[90..].iter().all(|r|r["spending"]==0 && r["strength"]==0));
    assert_eq!(w.service.assigned_cohorts(&pool,&ServiceTarget::Strategic(id.into())).count(),0);
    w.validate_armies().unwrap();
    if let Ok(dir)=std::env::var("WWO_WAVE5_EXPORT") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(std::path::Path::new(&dir).join("campaign.json"),serde_json::to_vec_pretty(&json!({
            "basis":"GENERATED_SIMULATION_ASSUMPTION", "peace_day":90,"rows":rows
        })).unwrap()).unwrap();
    }
}

#[test]
fn demobilization_rejects_zero_release_without_discounting_remaining_wartime_demand() {
    let b = opening();
    let mut w = b.create("empire_of_japan").unwrap();
    let (place, owner, _, scale) = CASES[0];
    let id = "army:partial_wartime";
    w.recruit_army(id, owner, place, 1000, scale).unwrap();
    diplomacy(&mut w, "partial_wartime", owner, CASES[1].1, DiplomaticAction::DeclareWar);
    fund(&mut w, owner, 1_000_000, "partial_wartime");
    w.refresh_administrative_markets();
    let unit = w.market_unit_at(place).unwrap().to_owned();
    let center = w.stock_center(&unit, place);
    for good in MILITARY_GOODS { w.macro_economy.set_test_local_inventory(&center, good, 100.); }
    let sites = w.army_sites().unwrap();
    w.procure_army_day(id, &sites).unwrap();
    assert!(w.armies()[id].ordnance.mobilized);
    let before = w.snapshot();
    // One basis point rounds both active and wounded releases to zero.
    assert!(w.demobilize_army(owner, id, 1).is_err());
    assert_eq!(before, w.snapshot());
    assert_eq!(w.demobilize_army(owner, id, 2500).unwrap(), 250);
    assert!(w.armies()[id].ordnance.mobilized);
    assert!(!w.armies()[id].ordnance.peacetime);
    w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    let remaining = &w.armies()[id];
    assert_eq!(remaining.strength, 750);
    // Existing ammunition rules require 37 milli units for 750 infantry at war,
    // versus 3 at peace. Check the actual purchase, not only the mode flags.
    assert_eq!(remaining.ordnance.last_demand_milli["ammunition"], 37);
    assert_eq!(remaining.ordnance.last_bought_milli["ammunition"], 37);
    let snapshot = w.snapshot();
    let restored = b.restore_native(serde_json::from_value(snapshot.clone()).unwrap()).unwrap();
    assert_eq!(snapshot, restored.snapshot());
}

#[test]
fn partial_demobilization_preserves_a_peaceful_armys_existing_readiness() {
    let b = opening();
    for (mobilized, peacetime) in [(true, false), (false, true)] {
        let mut w = b.create("empire_of_japan").unwrap();
        let (place, owner, _, scale) = CASES[0];
        settle_opening_fronts(&mut w, owner);
        let id = "army:partial_peace";
        w.recruit_army(id, owner, place, 1000, scale).unwrap();
        // Restore either valid readiness state; a peaceful government is not
        // itself authorization to change the surviving formation's posture.
        let mut saved = w.snapshot();
        saved["armies"]["units"][id]["ordnance"]["mobilized"] = json!(mobilized);
        saved["armies"]["units"][id]["ordnance"]["peacetime"] = json!(peacetime);
        let mut w = b.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        assert!(w.active_opponent(owner).is_none());
        assert_eq!(w.demobilize_army(owner, id, 2500).unwrap(), 250);
        let ordnance = &w.armies()[id].ordnance;
        assert_eq!((ordnance.mobilized, ordnance.peacetime), (mobilized, peacetime));
        assert_eq!(w.disband_army(owner, id).unwrap(), 750);
        let before = w.snapshot();
        assert!(w.demobilize_army(owner, id, 10_000).is_err());
        assert_eq!(w.disband_army(owner, id).unwrap(), 0);
        w.demobilize_after_peace(&[owner.into(), owner.into()]).unwrap();
        assert_eq!(before, w.snapshot());
    }
}

#[test]
fn armistice_partial_demobilization_and_multi_front_peace_do_not_duplicate_residents() {
    let b=opening();let mut w=b.create("empire_of_japan").unwrap();
    let (place,owner,_,scale)=CASES[0];
    settle_opening_fronts(&mut w,owner);
    w.recruit_army("army:reserve",owner,place,1000,scale).unwrap();
    let pool=w.armies()["army:reserve"].pool.clone();
    let before=civilian_adults(&w,&pool);
    assert_eq!(w.demobilize_army(owner,"army:reserve",2500).unwrap(),250);
    assert_eq!(civilian_adults(&w,&pool),before+250);
    assert!(!w.armies()["army:reserve"].ordnance.peacetime);
    w.mobilize_army(owner,"army:reserve").unwrap();
    diplomacy(&mut w,"front1",owner,CASES[1].1,DiplomaticAction::DeclareWar);
    diplomacy(&mut w,"front2",owner,CASES[2].1,DiplomaticAction::DeclareWar);
    diplomacy(&mut w,"peace1",owner,CASES[1].1,DiplomaticAction::MakePeace {cede:BTreeSet::new()});
    assert_eq!(w.armies()["army:reserve"].strength,750);
    diplomacy(&mut w,"pause2",owner,CASES[2].1,DiplomaticAction::Armistice {until_day:None});
    assert_eq!(w.armies()["army:reserve"].strength,750);
    diplomacy(&mut w,"peace2",owner,CASES[2].1,DiplomaticAction::MakePeace {cede:BTreeSet::new()});
    assert_eq!(civilian_adults(&w,&pool),before+1000);
    let snapshot=w.snapshot();
    diplomacy(&mut w,"peace2",owner,CASES[2].1,DiplomaticAction::MakePeace {cede:BTreeSet::new()});
    assert!(snapshot==w.snapshot());
    b.restore_native(serde_json::from_value(snapshot).unwrap()).unwrap();
}

#[test]
fn armor_requires_both_calendar_and_registered_industrial_technology() {
    let mut b=opening();
    let (place,owner,_,scale)=CASES[0];
    let mut w=b.create("empire_of_japan").unwrap();
    w.recruit_army("army:armor",owner,place,1000,scale).unwrap();
    let armor=ArmyComposition {infantry:500,armor:500,..Default::default()};
    assert!(w.set_army_composition(owner,"army:armor",armor).is_err());
    // Isolate the calendar gate; no simulated economic history is claimed here.
    w.clock.advance_minutes((16*365+3)*MINUTES_PER_DAY).unwrap();
    assert_eq!(w.clock.current_date().year,1916);
    assert!(w.armor_available(owner));
    w.set_army_composition(owner,"army:armor",armor).unwrap();
    assert!(w.armies()["army:armor"].daily_military_demand(true)["crude_petroleum"]>0);
    let mut catalog:serde_json::Value=serde_json::from_slice(include_bytes!("../../../../data/world_map/historical/tech_tree_1900.json")).unwrap();
    catalog["opening"][owner]["unlocked"]=json!(["ironworks","machine_tools"]);
    catalog["opening"][owner]["agenda"]=json!([]);
    b.technology_catalog=std::sync::Arc::new(serde_json::from_value(catalog).unwrap());
    let mut missing=b.create("empire_of_japan").unwrap();
    missing.clock=w.clock;
    assert!(!missing.armor_available(owner));
}

#[test]
fn abandoned_fighting_districts_recover_without_an_army_remaining() {
    let b=opening();let mut w=b.create("empire_of_japan").unwrap();
    let district=AdminId::from_pixel(CASES[0].2).unwrap();
    w.armies.war.districts.insert(district,DistrictWarEffects {war_exhaustion:4000,
        unrest_bp:1000,antiwar_bp:2000,..Default::default()});
    w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
    w.settle_war_exhaustion().unwrap();
    let effects=w.district_war_effects(district).unwrap();
    assert_eq!(effects.war_exhaustion,3920);
    assert_eq!(effects.unrest_bp,920);
    w.validate_war_state().unwrap();
}

