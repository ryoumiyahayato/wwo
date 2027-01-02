use super::*;
use crate::formal_bootstrap::{bulk_trade::tests::three_continent_bootstrap, WorldBootstrap};

fn fund(world: &mut InitialWorld, unit: &str, owner: &str) -> io::Result<String> {
    let treasury = world.ledger.treasury_account(owner)?;
    world.macro_economy.fund_scenario_treasury(unit, &mut world.ledger, &treasury, 0, 10_000)?;
    Ok(treasury)
}

fn conserved(world: &InitialWorld) {
    let (cash, authorized) = world.ledger.cash_conservation();
    assert_eq!(cash - authorized, 0);
}

fn buy_arms(w: &mut InitialWorld, owner: &str, unit: &str, place: &str) -> io::Result<String> {
    w.refresh_administrative_markets();
    let district = w.administrative_opening.places[place];
    let center = w.stock_center(unit, place);
    assert_eq!(w.treasury_armory_site(owner, &center), Some(district), "{center}");
    for (good, q) in [("small_arms", 0.25), ("ammunition", 0.5), ("paper", 0.)] {
        w.macro_economy.set_test_local_inventory(&center, good, q);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(100.);
    }
    w.procure_government_stores(owner, unit, &[district], 10_000)?;
    assert_eq!(w.government_stock_milli(owner, "small_arms"), 250);
    assert_eq!(w.government_stock_milli(owner, "ammunition"), 500);
    assert_eq!(w.unlocated_treasury_arms_milli(owner, "small_arms"), 0);
    Ok(center)
}

#[test]
fn treasury_armory_muster_and_daily_draw_survive_receipt_closing() -> io::Result<()> {
    use crate::formal_bootstrap::organization_diplomacy::{DiplomaticAction, DiplomaticOrder};
    let bootstrap = three_continent_bootstrap();
    let mut w = bootstrap.create("country_fra")?;
    let unit = "empire_of_japan";
    let owner = "organization:gov_empire_of_japan";
    let place = "place:tokyo";
    let army = "army:treasury_draw";
    fund(&mut w, unit, owner)?;
    let center = buy_arms(&mut w, owner, unit, place)?;
    // An old save retains the original market on each still-itemized bill.
    let mut legacy = serde_json::to_value(&w.finance)?;
    legacy["treasury_armories"] = serde_json::json!({});
    let mut explicit_empty = serde_json::from_value(legacy.clone())?;
    assert!(w.restore_government_stores(&mut explicit_empty).is_err());
    legacy.as_object_mut().unwrap().remove("treasury_armories");
    let mut from_bills = serde_json::from_value(legacy)?;
    w.restore_government_stores(&mut from_bills)?;
    assert_eq!(from_bills.treasury_armories.unwrap()[owner]["small_arms"][&center].on_hand, 250);
    w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(), issuer: owner.into(),
        counterparty: "organization:gov_united_states_1900".into(), decision: DiplomaticAction::DeclareWar,
    })?;
    assert!(w.recruit_army(army, owner, place, 251, 25).is_err());
    assert_eq!(w.government_stock_milli(owner, "small_arms"), 250);
    w.recruit_army(army, owner, place, 200, 25)?;
    assert_eq!(w.armies()[army].ordnance.equipment_milli["small_arms"], 200);
    assert_eq!(w.government_stock_milli(owner, "small_arms"), 50);
    assert_eq!(w.army_pattern_equipment(army), Some((0, 0)));
    w.refresh_administrative_markets();
    w.advance_army_day()?;
    let issue = &w.armies()[army].ordnance;
    assert_eq!(issue.last_allocated_milli["ammunition"], 1);
    assert!(!issue.last_bought_milli.contains_key("ammunition"));
    assert_eq!(w.government_stock_milli(owner, "ammunition"), 499);
    let mut restored = bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert_eq!(restored.government_stock_milli(owner, "small_arms"), 50);
    assert_eq!(restored.government_stock_milli(owner, "ammunition"), 499);
    let mut wrong = serde_json::from_value::<crate::formal_bootstrap::finance::Finance>(
        serde_json::to_value(&restored.finance)?)?;
    wrong.treasury_armories.as_mut().unwrap().get_mut(owner).unwrap().get_mut("small_arms").unwrap()
        .get_mut(&center).unwrap().on_hand += 1;
    assert!(restored.restore_government_stores(&mut wrong).is_err());
    restored.ledger.close_history(8 * MINUTES_PER_DAY, Default::default())?;
    assert_eq!(restored.ledger.carried_armories()[owner]["small_arms"][&center], 250);
    let mut compact = serde_json::from_value(serde_json::to_value(&restored.finance)?)?;
    restored.restore_government_stores(&mut compact)?;
    assert_eq!(compact.government_stores_milli[owner]["small_arms"], 50);
    assert_eq!(compact.government_stores_milli[owner]["ammunition"], 499);
    conserved(&restored);
    Ok(())
}

#[test]
fn treasury_armory_remote_draw_requires_control_and_paid_freight() -> io::Result<()> {
    use crate::administrative::{AdminStateTable, Occupation};
    let mut w = three_continent_bootstrap().create("united_states_1900")?;
    let owner = "organization:gov_united_states_1900";
    let army = "army:remote_draw";
    let good = "small_arms";
    w.recruit_army(army, owner, "place:new_york", 300, 25)?;
    let treasury = fund(&mut w, "united_states_1900", owner)?;
    let origin = w.administrative_opening.places["place:berlin"];
    Arc::make_mut(&mut w.administrative_state).set_control(origin, owner, Occupation::Unoccupied);
    buy_arms(&mut w, owner, "german_empire", "place:berlin")?;
    AdminStateTable::set_contested(&mut w.administrative_state, origin, true);
    w.preposition_depot_equipment(army)?;
    assert_eq!(w.public_stores(owner, good), 0);
    assert_eq!(w.government_stock_milli(owner, good), 250);
    AdminStateTable::set_contested(&mut w.administrative_state, origin, false);
    let available = w.ledger.default_account(owner).unwrap().available;
    w.ledger.reserve("treasury_freight_hold", &treasury, available)?;
    w.preposition_depot_equipment(army)?;
    assert_eq!(w.military_depot_freight().count(), 0);
    assert_eq!(w.government_stock_milli(owner, good), 250);
    w.ledger.release("treasury_freight_hold", available)?;
    w.preposition_depot_equipment(army)?;
    w.preposition_depot_equipment(army)?;
    let lot = w.military_depot_freight().next().unwrap();
    assert_eq!(lot.owner(), owner);
    assert_eq!(lot.quantity_milli, 250);
    assert_eq!(lot.purchase_centimes, 0);
    assert!(lot.freight_centimes > 0);
    let arrival = w.transport.plan(lot.id).unwrap().arrival_minute();
    assert_eq!(w.government_stock_milli(owner, good), 0);
    assert_eq!(w.in_transit_army_milli(army, good), 250);
    assert_eq!(w.take_army_allocation(army, good, 250), 0);
    w.validate_military_freight()?;
    w.clock.advance_minutes(arrival - w.clock.snapshot().total_minutes)?;
    w.transport.advance(arrival);
    w.settle_freight()?;
    assert_eq!(w.take_army_allocation(army, good, 300), 250);
    assert_eq!(w.take_army_allocation(army, good, 300), 0);
    conserved(&w);
    Ok(())
}

#[test]
fn two_units_share_one_indivisible_treasury_fare() -> io::Result<()> {
    use crate::administrative::Occupation;
    use crate::formal_bootstrap::allocation::{AllocationChange,Priority};
    use crate::formal_livelihood::STAPLES;
    let mut w=three_continent_bootstrap().create("united_states_1900")?;
    let owner="organization:gov_united_states_1900";
    let units=["army:ticket_a","army:ticket_b"];
    let good="small_arms";
    let (from,to)=("place:berlin","place:new_york");
    for id in units {
        w.recruit_army(id,owner,to,300,25)?;
        w.apply_player_allocation(id,AllocationChange::Priority(good.into(),Priority::First))?;
        w.apply_player_allocation(id,AllocationChange::Stop("ammunition".into()))?;
    }
    assert_eq!(w.army_directive(units[0]).priority,w.army_directive(units[1]).priority);
    let treasury=fund(&mut w,"united_states_1900",owner)?;
    let origin=w.administrative_opening.places[from];
    Arc::make_mut(&mut w.administrative_state).set_control(origin,owner,Occupation::Unoccupied);
    buy_arms(&mut w,owner,"german_empire",from)?;
    let center=w.stock_center(w.market_unit_at(to).unwrap(),to);
    for g in STAPLES.into_iter().chain(crate::formal_bootstrap::army::MILITARY_GOODS) {
        w.macro_economy.set_test_local_inventory(&center,g,0.);
    }
    // Two equal claims on the 250 rifles. Reducing the load to a single
    // milli-unit still requires payment for the whole transport slot.
    let (_,plan)=w.quote_depot_freight(owner,units[0],from,to,good,125)?.unwrap();
    let fare=plan.fare_centimes();
    assert!(fare>1);
    assert_eq!(fare,w.quote_depot_freight(owner,units[1],from,to,good,1)?.unwrap().1.fare_centimes());
    let free=w.ledger.default_account(owner).unwrap().available;
    w.ledger.reserve("one_ticket",&treasury,free-fare)?;
    let before=w.ledger.default_account(owner).unwrap().cash;
    w.advance_army_day()?;
    assert_eq!(w.military_depot_freight().count(),1);
    assert_eq!(w.government_stock_milli(owner,good),125);
    assert_eq!(units.iter().map(|id|w.in_transit_army_milli(id,good)).sum::<i64>(),125);
    assert_eq!(w.ledger.default_account(owner).unwrap().cash,before-fare);
    w.ledger.release("one_ticket",free-fare)?;
    w.advance_army_day()?;
    assert_eq!(w.military_depot_freight().count(),1);
    assert_eq!(w.government_stock_milli(owner,good),125);
    assert_eq!(w.ledger.default_account(owner).unwrap().cash,before-fare);
    w.validate_military_freight()?;
    conserved(&w);
    Ok(())
}

#[test]
fn arsenal_shift_shares_the_civil_budget_and_does_not_resell_one_shelf() -> io::Result<()> {
    use crate::formal_bootstrap::{allocation::{AllocationChange as Change,Priority},
        organization_diplomacy::{DiplomaticAction,DiplomaticOrder}};
    let mut w=WorldBootstrap::load()?.create("country_fra")?;
    w.refresh_administrative_markets();
    let good="small_arms";
    // Use a registered arms producer and its actual fiscal district. Limit
    // the fixture to one finished shift and a known stock movement.
    let (owner,plant,center)=w.industrial_plants().find_map(|(p,_)| {
        if p.recipe!="arms_factory" || p.outputs.get(good).copied()?<1000 {return None;}
        let owner=w.supply_authority(p)?;
        if !matches!(p.polity.as_str(),"german_empire"|"united_states_1900"|"british_isles_1900")
            || !w.diplomatic_actor(owner) || w.supply_controller(p.district_id)!=Some(owner)
            || w.public_store_target(owner,"",good)-w.public_stores(owner,good)<2000
            || w.macro_economy.trade_budget(&p.polity,&w.ledger)<10_000 {return None;}
        let center=w.credit_center(p).ok()?;
        if w.treasury_armory_site(owner,&center)!=Some(p.district_id)
            || !w.procurement_centers(owner,&p.polity,&[p.district_id]).iter().any(|(_,c)|c==&center) {
            return None;
        }
        Some((owner.to_owned(),p.clone(),center))
    }).expect("registered domestic arms plant at a treasury market");
    let unit=plant.polity.as_str();
    let payer=fund(&mut w,unit,&owner)?;
    if w.active_opponent(&owner).is_none() {
        w.apply_diplomatic_order(DiplomaticOrder{id:w.next_diplomatic_order_id(),issuer:owner.clone(),
            counterparty:"organization:gov_empire_of_japan".into(),decision:DiplomaticAction::DeclareWar})?;
    }
    for g in STORES {
        w.macro_economy.set_test_local_inventory(&center,g,if g==good {1.} else {0.});
    }
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(100.);
    w.enterprises.industry_daily_batches.insert(plant.firm(),1);
    let shift=w.arsenal_shift_offers();
    w.macro_economy.set_test_local_inventory(&center,good,1.125);
    let shift_bill=w.retail_quote_at(unit,&center,good,125)?.amount_centimes;
    let total=shift_bill+100;
    let mut batches=w.closing_arsenal_offers(shift);
    assert_eq!(batches[&owner].len(),1);
    let day=w.clock.current_day();
    let original=w.ledger.default_account(&owner).unwrap().cash;
    let free=w.ledger.default_account(&owner).unwrap().available;
    let civic=[Claim::new("housing",100),Claim::new("services",0)];
    let districts=[plant.district_id];
    let authority=Some((unit,&districts[..],200,0));
    w.apply_player_allocation(&owner,Change::Priority("housing".into(),Priority::First))?;
    w.apply_player_allocation(&owner,Change::Priority(good.into(),Priority::Secondary))?;
    w.ledger.reserve("shift:prior",&payer,free-100)?;
    let offers=batches.remove(&owner).unwrap();
    let grants=w.settle_treasury_batch(&owner,authority,100,100,&civic,offers.clone())?;
    assert_eq!(grants,[100,0]);
    assert_eq!(w.ledger.default_account(&owner).unwrap().cash,original);
    assert_eq!(w.macro_economy.local[&center].goods[good].inventory,1.125);
    w.ledger.release("shift:prior",free-100)?;
    let opening=w.public_stores(&owner,good);
    let local=w.available_local_arsenal(&owner,good);
    let public=w.government_stock_milli(&owner,good);
    assert!(free>=total+100);
    let grants=w.settle_treasury_batch(&owner,authority,total+100,100,&civic,offers.clone())?;
    assert_eq!(grants,[100,0]);
    assert_eq!(w.available_local_arsenal(&owner,good),local+125);
    assert_eq!(w.government_stock_milli(&owner,good),public+1000);
    assert_eq!(w.public_stores(&owner,good),opening+1125);
    assert_eq!(w.ledger.default_account(&owner).unwrap().cash,original-total);
    assert!(w.ledger.payment(&format!("arsenal:{day}:{}:{good}",plant.firm())).is_some());
    assert_eq!(w.macro_economy.local[&center].goods[good].inventory,0.);
    // A later replenishment cannot be sold under the earlier receipts.
    w.macro_economy.set_test_local_inventory(&center,good,2.);
    w.settle_treasury_batch(&owner,authority,400,100,&civic,offers)?;
    assert_eq!(w.macro_economy.local[&center].goods[good].inventory,2.);
    assert_eq!(w.public_stores(&owner,good),opening+1125);
    assert_eq!(w.ledger.default_account(&owner).unwrap().cash,original-total);
    conserved(&w);
    Ok(())
}

#[test]
fn priority_rations_precede_new_treasury_freight_without_losing_stock() -> io::Result<()> {
    use crate::administrative::Occupation;
    use crate::formal_bootstrap::allocation::{AllocationChange,Priority};
    use crate::formal_livelihood::STAPLES;
    let mut w=three_continent_bootstrap().create("united_states_1900")?;
    let owner="organization:gov_united_states_1900";
    let army="army:priority_draw";
    let place="place:new_york";
    w.recruit_army(army,owner,place,300,25)?;
    let treasury=fund(&mut w,"united_states_1900",owner)?;
    let origin=w.administrative_opening.places["place:berlin"];
    Arc::make_mut(&mut w.administrative_state).set_control(origin,owner,Occupation::Unoccupied);
    buy_arms(&mut w,owner,"german_empire","place:berlin")?;
    w.apply_player_allocation(army,AllocationChange::Priority("preserved_food".into(),Priority::First))?;
    w.apply_player_allocation(army,AllocationChange::Priority("small_arms".into(),Priority::Secondary))?;
    w.apply_player_allocation(army,AllocationChange::Stop("ammunition".into()))?;
    let unit=w.market_unit_at(place).unwrap().to_owned();
    let center=w.stock_center(&unit,place);
    for good in STAPLES.into_iter().chain(crate::formal_bootstrap::army::MILITARY_GOODS) {
        w.macro_economy.set_test_local_inventory(&center,good,0.);
    }
    let demand=300*w.staple_weight_target();
    w.macro_economy.set_test_local_inventory(&center,"bread",demand as f64/1000.+1.);
    let price=w.local_market_quote(&unit,&center,"bread")?.unit_centimes;
    let bill=w.macro_economy.retail_quote(&unit,&center,"bread",demand,price)?.amount_centimes;
    let available=w.ledger.default_account(owner).unwrap().available;
    w.ledger.reserve("priority_draw:other",&treasury,available-bill)?;
    let before=w.ledger.default_account(owner).unwrap().cash;
    w.advance_army_day()?;
    let ration=w.armies()[army].ordnance.rations.as_ref().unwrap();
    assert_eq!((ration.issued_milli(),ration.spending()),(demand,bill));
    assert_eq!(w.ledger.default_account(owner).unwrap().cash,before-bill);
    assert_eq!(w.military_depot_freight().count(),0);
    assert_eq!(w.government_stock_milli(owner,"small_arms"),250);
    // Prove the order was viable and the daily quote made no reservation.
    w.ledger.release("priority_draw:other",available-bill)?;
    w.preposition_depot_equipment(army)?;
    assert_eq!(w.in_transit_army_milli(army,"small_arms"),250);
    assert_eq!(w.government_stock_milli(owner,"small_arms"),0);
    w.validate_military_freight()?;
    conserved(&w);
    Ok(())
}

#[test]
fn treasury_foreign_district_uses_buyer_ceiling_and_local_quote() -> io::Result<()> {
    use crate::administrative::Occupation;
    use crate::formal_bootstrap::allocation::{AllocationChange as Change, Satisfaction};
    let mut w = three_continent_bootstrap().create("country_fra")?;
    let owner = "organization:gov_empire_of_japan";
    let home = "empire_of_japan";
    let unit = "german_empire";
    let good = "small_arms";
    let district = w.administrative_opening.places["place:berlin"];
    Arc::make_mut(&mut w.administrative_state).set_control(district, owner, Occupation::Unoccupied);
    w.refresh_administrative_markets();
    let center = w.stock_center(unit, "place:berlin");
    let payer = fund(&mut w, home, owner)?;
    w.apply_player_allocation(owner, Change::Target(good.into(), Some(Satisfaction::Low)))?;
    let target = w.public_store_target(owner, "", good);
    assert!(target > 0 && target < w.population.population_total(unit).unwrap() as i64 / 4_000);
    assert_eq!(target, w.public_store_target(owner, unit, good));
    for item in STORES {
        w.macro_economy.set_test_local_inventory(&center, item, if item == good { 100. } else { 0. });
    }
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(120.);
    let (_, bill) = w.macro_economy.credit_spot_quote(unit, &center, good, target)?;
    let market = w.macro_economy.markets()[unit].id.clone();
    let receipts = w.ledger.market_cash(&market);
    let balance = w.ledger.default_account(owner).unwrap().cash;
    w.procure_government_stores(owner, unit, &[district], 10_000)?;
    assert_eq!(w.government_stock_milli(owner, good), target);
    assert_eq!(w.ledger.default_account(owner).unwrap().account_id, payer);
    assert_eq!(w.ledger.default_account(owner).unwrap().cash, balance - bill);
    assert_eq!(w.ledger.market_cash(&market), receipts + bill);
    assert!((w.macro_economy.local[&center].goods[good].inventory - (100. - target as f64 / 1_000.)).abs() < 1e-8);
    conserved(&w);
    Ok(())
}

#[test]
fn local_rations_recheck_store_control_before_payment() -> io::Result<()> {
    use crate::administrative::AdminStateTable;
    let mut w=three_continent_bootstrap().create("country_fra")?;
    w.refresh_administrative_markets();
    let unit="german_empire";
    let center=w.stock_center(unit,"place:berlin");
    let district=w.administrative_opening.places["place:berlin"];
    let owner=w.administration().get(district).unwrap().controlling_government_org_id.clone().unwrap();
    fund(&mut w,unit,&owner)?;
    empty_ration_store(&mut w,&center);
    w.macro_economy.local.get_mut(&center).unwrap().residents_served=100.;
    w.macro_economy.set_test_local_inventory(&center,"wheat",8.);
    let centers=w.procurement_centers(&owner,unit,&[district]);
    let (_,place,_)=w.relief_endpoint(&center,Some(&owner))?;
    let warehouse=w.administrative_opening.station_district(w.transport.network(),&place).unwrap_or(district);
    assert!(w.ration_centers(&owner).contains(&center));
    assert!(!w.controls_relief_store(&center,"organization:gov_united_states_1900"));
    let batch=w.prepare_rations(&owner,&centers,2500).expect("local wheat in stock");
    let grant=batch.claim().gap;
    assert!(grant>0);
    let cash=w.ledger.default_account(&owner).unwrap().cash;
    let sales=w.ledger.market_cash(&w.macro_economy.markets()[unit].id);
    AdminStateTable::set_contested(&mut w.administrative_state,warehouse,true);
    assert!(!w.ration_centers(&owner).contains(&center));
    assert!(w.relief_endpoint(&center,Some(&owner)).is_err());
    w.settle_rations(&owner,batch,grant)?;
    assert_eq!(w.ledger.default_account(&owner).unwrap().cash,cash);
    assert_eq!(w.ledger.market_cash(&w.macro_economy.markets()[unit].id),sales);
    assert_eq!(w.macro_economy.local[&center].goods["wheat"].inventory,8.);
    assert!(w.macro_economy.local[&center].relief_food.is_empty());
    AdminStateTable::set_contested(&mut w.administrative_state,warehouse,false);
    assert!(w.ration_centers(&owner).contains(&center));
    conserved(&w);
    Ok(())
}

#[test]
fn government_rations_share_the_treasury_and_hold_the_slot_until_landing() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::{AllocationChange as Change,AllocationPhase,Priority,Satisfaction};
    let b=three_continent_bootstrap();
    let mut w=b.create("country_fra")?;
    w.refresh_administrative_markets();
    let unit="german_empire";
    let center=w.stock_center(unit,"place:berlin");
    let district=w.administrative_opening.places["place:berlin"];
    let owner=w.administration().get(district).unwrap().controlling_government_org_id.clone().unwrap();
    let payer=w.ledger.treasury_account(&owner)?;
    w.macro_economy.fund_scenario_treasury(unit,&mut w.ledger,&payer,0,100_000)?;
    let source=w.stock_center("united_states_1900","place:new_york");
    w.macro_economy.set_test_local_inventory(&source,"wheat",1_000_000.);
    w.macro_economy.set_test_local_inventory(&center,"wheat",0.);
    empty_ration_store(&mut w,&center);
    let buyer=w.macro_economy.local.get_mut(&center).unwrap();
    buyer.goods.get_mut("wheat").unwrap().unmet=2.;
    let capital=buyer.producer_cash;
    w.refresh_administrative_markets();
    let key="rations";
    for other in STORES {w.apply_player_allocation(&owner,Change::Stop(other.into()))?;}
    w.apply_player_allocation(&owner,Change::Target(key.into(),Some(Satisfaction::Low)))?;
    w.apply_allocation(&owner,Change::Target(key.into(),Some(Satisfaction::Full)))?;
    w.apply_player_allocation(&owner,Change::Priority(key.into(),Priority::First))?;
    let before=w.allocation_view(&owner)?.active;
    let available=w.ledger.default_account(&owner).unwrap().available;
    let centers=w.procurement_centers(&owner,unit,&[district]);
    assert!(centers.iter().any(|(_,id)| id==&center));
    assert!(w.ration_demand(&owner), "{center}: no uncovered food demand");
    let batch=w.prepare_rations(&owner,&centers,25_000).unwrap_or_else(|| panic!(
        "{owner}: operating={} mandate={} player={} slots={} residents={}",
        w.organization_operating(&owner),w.diplomatic_mandate(&owner),w.player_directs(&owner),
        w.allocation_room(&owner),w.macro_economy.local[&center].residents_served));
    assert!(batch.claim().gap>0);
    assert_eq!(w.allocation_view(&owner)?.active,before);
    assert_eq!(w.ledger.default_account(&owner).unwrap().available,available);
    w.apply_player_allocation(&owner,Change::Start(key.into()))?;
    let serial=w.allocation_serial(&owner,key).unwrap();
    let buy=|world:&mut InitialWorld|world.procure_government_stores_with_shifts(&owner,unit,&[district],100_000,vec![]);
    buy(&mut w)?;
    let (s,arrived,total)=w.relief_freight(&owner,&center).next().expect("signed paid grain shipment");
    assert!(!arrived && s.units==0.5 && total>s.value_centimes && total<=25_000);
    assert_eq!(w.ledger.default_account(&owner).unwrap().available,available-total);
    let eta=s.carriage.as_ref().unwrap().arrival_minute;
    assert_eq!(w.macro_economy.local[&center].producer_cash,capital);
    assert_eq!(w.macro_economy.local[&center].relief_food.get("wheat").copied().unwrap_or_default(),0.);
    assert_eq!(w.allocation_view(&owner)?.active,before+1);
    assert!(w.apply_player_allocation(&owner,Change::Stop(key.into())).is_err());
    let mut w=b.restore_native(serde_json::from_value(w.snapshot())?)?;
    buy(&mut w)?;
    assert_eq!(w.relief_freight(&owner,&center).count(),1);
    assert_eq!(w.ledger.default_account(&owner).unwrap().available,available-total);
    assert_eq!(w.allocation_phase(&owner,key,serial),Some(AllocationPhase::Waiting));
    assert_eq!(w.relief_pending_units(&center,"wheat"),0.5);
    let excess=w.quote_relief_freight(&owner,&source,&center,"wheat",1501,25_000).err().unwrap();
    assert!(excess.to_string().contains("在途或中断救济货批"),"{excess}");
    w.advance_paid_transport(eta);
    w.macro_economy.settle_transport(&mut w.transport,&mut w.ledger,eta)?;
    w.assess_arrivals(0)?;
    w.close_ration_tickets();
    w.close_ration_tickets();
    let (_,arrived,net)=w.relief_freight(&owner,&center).next().unwrap();
    assert!(arrived);
    assert_eq!(w.ledger.default_account(&owner).unwrap().available,available-net);
    assert_eq!(w.macro_economy.local[&center].relief_food["wheat"],0.5);
    assert_eq!(w.relief_pending_units(&center,"wheat"),0.);
    let delivered=w.macro_economy.local[&center].public_ration_supply("wheat",2.);
    assert_eq!((delivered.free,delivered.locked,delivered.ceiling),(0.5,0.,1.5));
    assert_eq!(w.allocation_phase(&owner,key,serial),Some(AllocationPhase::Completed));
    assert_eq!(w.allocation_view(&owner)?.active,before);
    conserved(&w);
    Ok(())
}

#[test]
fn allocation_treasury_priority_manual_target_and_live_receipt() -> io::Result<()> {
    use crate::formal_bootstrap::allocation::{AllocationChange as Change,AllocationPhase,Priority,Satisfaction};
    let b=three_continent_bootstrap();
    let mut w=b.create("country_fra")?;
    w.refresh_administrative_markets();
    let unit="empire_of_japan";
    let owner=w.ai_calendar.jurisdictions[unit].opening[0].clone();
    let place="place:tokyo";
    let district=w.administrative_opening.places[place];
    let center=w.stock_center(unit,place);
    let payer=fund(&mut w,unit,&owner)?;
    for good in STORES {
        w.macro_economy.set_test_local_inventory(&center,good,10.);
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(100.);
    }
    let full=w.public_store_target(&owner,unit,"paper");
    w.apply_player_allocation(&owner,Change::Target("paper".into(),Some(Satisfaction::Low)))?;
    w.apply_allocation(&owner,Change::Target("paper".into(),Some(Satisfaction::High)))?;
    assert_eq!(w.public_store_target(&owner,unit,"paper"),full/4);
    w.apply_player_allocation(&owner,Change::Priority("paper".into(),Priority::First))?;
    let before=w.allocation_view(&owner)?.active;
    w.apply_player_allocation(&owner,Change::Start("paper".into()))?;
    let serial=w.allocation_serial(&owner,"paper").unwrap();
    assert_eq!(w.allocation_view(&owner)?.active,before+1);
    let free=w.ledger.default_account(&owner).unwrap().available;
    w.ledger.reserve("allocation_treasury_hold",&payer,free-5)?;
    w.procure_government_stores(&owner,unit,&[district],10_000)?;
    assert_eq!(w.government_stock_milli(&owner,"paper"),50);
    assert_eq!(w.government_stock_milli(&owner,"ammunition"),0);
    assert_eq!(w.government_stock_milli(&owner,"small_arms"),0);
    assert_eq!(w.ledger.default_account(&owner).unwrap().available,0);
    assert_eq!(w.allocation_phase(&owner,"paper",serial),Some(AllocationPhase::Waiting));
    w.ledger.release("allocation_treasury_hold",free-5)?;
    w.procure_government_stores(&owner,unit,&[district],10_000)?;
    assert_eq!(w.government_stock_milli(&owner,"paper"),50);
    assert_eq!(w.public_store_target(&owner,unit,"paper"),full/4);
    conserved(&w);
    let mut restored=b.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert_eq!(restored.allocation_phase(&owner,"paper",serial),Some(AllocationPhase::Waiting));
    assert_eq!(restored.allocation_view(&owner)?.active,before+1);
    assert_eq!(restored.public_store_target(&owner,unit,"paper"),full/4);
    restored.apply_player_allocation(&owner,Change::Stop("paper".into()))?;
    assert_eq!(restored.allocation_phase(&owner,"paper",serial),Some(AllocationPhase::Terminated));
    assert_eq!(restored.allocation_view(&owner)?.active,before);
    conserved(&restored);
    Ok(())
}

#[test]
fn three_continents_pay_for_local_stores_and_rations_once_and_restore() -> io::Result<()> {
    let bootstrap = three_continent_bootstrap();
    let mut world = bootstrap.create("country_fra")?;
    world.refresh_administrative_markets();
    let calendar = Arc::clone(&world.ai_calendar);
    let mut purchases = Vec::new();
    for (place, unit) in [
        ("place:tokyo", "empire_of_japan"),
        ("place:berlin", "german_empire"),
        ("place:new_york", "united_states_1900"),
    ] {
        let area = &calendar.jurisdictions[unit];
        let owner = area.opening[0].clone();
        let district = world.administrative_opening.places[place];
        let center = world.stock_center(unit, place);
        let payer = fund(&mut world, unit, &owner)?;
        let market = world.macro_economy.markets()[unit].id.clone();
        let seller = format!("account:market_receipts:{market}");
        let goods = [("small_arms", 250, 121.5), ("ammunition", 500, 81.25), ("paper", 1250, 33.9)];
        empty_ration_store(&mut world, &center);
        world.macro_economy.local.get_mut(&center).unwrap().residents_served = 100.;
        world.macro_economy.set_test_local_inventory(&center, "wheat", 8.);
        let (_, food) = world.macro_economy.credit_spot_quote(unit, &center, "wheat", 2000)?;
        let mut paid = food;
        let mut orders = Vec::new();
        for (good, milli, price) in goods {
            world.macro_economy.set_test_local_inventory(&center, good, milli as f64 / 1000.);
            let node = world.macro_economy.local.get_mut(&center).unwrap();
            node.goods.get_mut(good).unwrap().set_price(price);
            let ticks = node.goods[good].price_ticks();
            let (_, bill) = world.macro_economy.credit_spot_quote(unit, &center, good, milli)?;
            paid += bill;
            orders.push((good, milli, ticks, bill, world.macro_economy.markets()[unit].commodities[good].inventory));
        }
        let before = world.ledger.cash_conservation();
        let vouchers = world.ledger.monetary_vouchers().len();
        let cash = world.ledger.default_account(&owner).unwrap().cash;
        let sales = world.ledger.market_cash(&market);
        let due = world.macro_economy.local[&center].receipts_due;
        world.review_government(&owner, area, &[district, district])?;
        world.review_government(&owner, area, &[district])?;
        let node = &world.macro_economy.local[&center];
        for (good, milli, ticks, bill, national) in orders {
            assert_eq!(world.government_stock_milli(&owner, good), milli, "{unit} {good}");
            assert_eq!(node.goods[good].inventory, 0.);
            let remaining = world.macro_economy.markets()[unit].commodities[good].inventory;
            assert!((national - remaining - milli as f64 / 1000.).abs() < 1e-8);
            assert!(world.ledger.has_payment(&format!("public_stock:{owner}:0:{good}"), &payer,
                &seller, bill, "purchase", &format!("{unit}:{milli}:{ticks}:{center}")));
        }
        assert_eq!(node.goods["wheat"].inventory, 6.);
        assert_eq!(node.relief_food["wheat"], 2.);
        assert_eq!(node.receipts_due - due, paid);
        assert_eq!(world.ledger.default_account(&owner).unwrap().cash, cash - paid);
        assert_eq!(world.ledger.market_cash(&market) - sales, paid);
        assert_eq!(world.ledger.monetary_vouchers().len(), vouchers);
        assert_eq!(world.ledger.cash_conservation(), before);
        conserved(&world);
        purchases.push((owner, center));
    }
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot())?)?;
    for (owner, center) in purchases {
        for good in STORES {
            assert_eq!(restored.government_stock_milli(&owner, good), world.government_stock_milli(&owner, good));
            assert_eq!(restored.macro_economy.local[&center].goods[good].inventory, 0.);
        }
        assert_eq!(restored.macro_economy.local[&center].relief_food["wheat"], 2.);
    }
    conserved(&restored);
    Ok(())
}

#[test]
fn holds_official_pay_and_subsidy_leave_only_a_fractional_order() -> io::Result<()> {
    let mut world = three_continent_bootstrap().create("country_fra")?;
    world.refresh_administrative_markets();
    let calendar = Arc::clone(&world.ai_calendar);
    let (place, unit) = [("place:tokyo", "empire_of_japan"), ("place:berlin", "german_empire"),
        ("place:new_york", "united_states_1900")].into_iter().find(|(_, unit)| {
        world.official_support_reserve(&calendar.jurisdictions[*unit].opening[0], REVIEW_DAYS) > 0
    }).expect("serving cabinet");
    let area = &calendar.jurisdictions[unit];
    let owner = &area.opening[0];
    let district = world.administrative_opening.places[place];
    let center = world.stock_center(unit, place);
    let payer = fund(&mut world, unit, owner)?;
    for good in STORES {
        world.macro_economy.set_test_local_inventory(&center, good, if good == "paper" { 10. } else { 0. });
    }
    let node = world.macro_economy.local.get_mut(&center).unwrap();
    for row in node.goods.values_mut() { row.demanded = 0.; }
    node.goods.get_mut("paper").unwrap().set_price(9.5);
    let firm = world.industrial_plants().find(|(p, _)| p.polity == unit).unwrap().0.account();
    let subsidy = 1000;
    world.ledger.settle_production_subsidy(owner, &firm, &center, "protected_shift", subsidy, 0)?;
    let wages = world.official_support_reserve(owner, REVIEW_DAYS);
    assert!(wages > 0);
    let cash = world.ledger.default_account(owner).unwrap().cash;
    let held = cash - wages - subsidy;
    world.ledger.reserve("existing_commitment", &payer, held)?;
    let before = world.ledger.cash_conservation();
    world.review_government(owner, area, &[district])?;
    assert_eq!(world.ledger.default_account(owner).unwrap().cash, cash);
    assert_eq!(world.government_stock_milli(owner, "paper"), 0);
    world.ledger.release("existing_commitment", 12)?;
    world.review_government(owner, area, &[district])?;
    let treasury = world.ledger.default_account(owner).unwrap();
    assert_eq!(treasury.reserved, held - 12);
    assert_eq!(treasury.available, wages + subsidy + 6);
    assert_eq!(world.government_stock_milli(owner, "paper"), 631);
    assert!((world.macro_economy.local[&center].goods["paper"].inventory - 9.369).abs() < 1e-10);
    for good in ["small_arms", "ammunition"] {
        assert_eq!(world.government_stock_milli(owner, good), 0);
    }
    assert_eq!(world.ledger.cash_conservation(), before);
    conserved(&world);
    Ok(())
}

#[test]
fn active_supply_mandate_protects_the_first_unpaid_shift() -> io::Result<()> {
    let mut world = WorldBootstrap::load()?.create("country_fra")?;
    world.refresh_administrative_markets();
    let mut plant = world.industrial_plants().map(|(p, _)| p).find(|p| {
        p.is_market_opening() && p.polity != "country_fra" && world.supply_authority(p).is_some()
            && world.macro_economy.trade_budget(&p.polity, &world.ledger) >= 10_000
    }).unwrap().clone();
    let center = world.credit_center(&plant)?;
    // A one-batch shortage contract on a real subscribed line, before its first settlement.
    plant.inputs = BTreeMap::from([("wheat".into(), 1000)]);
    plant.outputs = BTreeMap::from([("flour".into(), 1000)]);
    plant.daily_capacity = 1;
    plant.workers_per_batch = 1;
    world.macro_economy.set_test_local_inventory(&center, "flour", 0.);
    let node = world.macro_economy.local.get_mut(&center).unwrap();
    node.input_orders.insert("flour".into(), 1.);
    node.goods.get_mut("flour").unwrap().set_price(240.);
    node.goods.get_mut("wheat").unwrap().set_price(300.);
    let policy = world.supply_mandate(&plant, &plant.organization(), &center).unwrap();
    let owner = &policy.government;
    let unit = &plant.polity;
    let treasury = fund(&mut world, unit, owner)?;
    // This scenario changes the subscribed line, not only its opening catalogue.
    if let Some(line) = world.enterprises.lines.get_mut(&plant.firm()) {
        line.plant = plant.clone();
    }
    if let Some(site) = world.finance.private_credit.sites.get_mut(&plant.organization()) {
        site.daily_capacity = plant.daily_capacity;
    }
    let mut opening = crate::formal_enterprise::EnterpriseOpening::default();
    opening.industry.insert(plant.firm(), plant.clone());
    world.enterprise_opening = Arc::new(opening);
    let wage = world.macro_economy.industrial_wage_bill(&plant, &center, 1, 10_000).round() as i64;
    let reserve = (300 + wage - policy.price.round() as i64) * REVIEW_DAYS;
    assert!(reserve > 0);
    assert_eq!(world.supply_subsidy_reserve(owner), reserve);
    let excess = world.discretionary_cash(owner) - reserve;
    assert!(excess > 0);
    world.ledger.reserve("other_commitment", &treasury, excess)?;
    let before = world.ledger.default_account(owner).unwrap().cash;
    assert_eq!(world.circulate_surplus(owner, unit, &[], 0)?, 0);
    assert_eq!(world.ledger.default_account(owner).unwrap().cash, before);
    assert_eq!(world.supply_mandate(&plant, &plant.organization(), &center).unwrap().budget, reserve);
    use crate::formal_bootstrap::allocation::{AllocationChange, Satisfaction};
    let operator = plant.organization();
    world.apply_player_allocation(&operator, AllocationChange::Target("production".into(), Some(Satisfaction::Low)))?;
    let shifts = plant.shifts_per_line();
    let permitted_days = (1..=REVIEW_DAYS).filter(|day| Satisfaction::Low.scheduled(shifts,*day)>0).count() as i64;
    assert_eq!(world.supply_subsidy_reserve(owner), reserve/REVIEW_DAYS*permitted_days);
    world.apply_player_allocation(&operator, AllocationChange::Stop("production".into()))?;
    assert_eq!(world.supply_subsidy_reserve(owner), 0);
    conserved(&world);
    Ok(())
}

#[test]
fn calendar_covers_all_polities_and_reorders_after_four_weeks() -> io::Result<()> {
    let mut world = three_continent_bootstrap().create("country_fra")?;
    world.refresh_administrative_markets();
    let calendar = Arc::clone(&world.ai_calendar);
    let scheduled: Vec<_> = calendar.days.iter().flat_map(|batch| batch.taxes.iter()).collect();
    assert_eq!(scheduled.len(), 151);
    assert_eq!(scheduled.into_iter().collect::<BTreeSet<_>>(), calendar.jurisdictions.keys().collect());
    let unit = "empire_of_japan";
    let owner = &calendar.jurisdictions[unit].opening[0];
    let center = world.stock_center(unit, "place:tokyo");
    fund(&mut world, unit, owner)?;
    let first = calendar.days.iter().position(|batch| batch.taxes.iter().any(|u| u == unit)).unwrap() as i64 + 1;
    let mut previous = 0;
    for day in [first, first + REVIEW_DAYS] {
        world.clock.advance_minutes((day - world.clock.current_day()) * MINUTES_PER_DAY)?;
        world.macro_economy.set_test_local_inventory(&center, "small_arms", 1.);
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("small_arms").unwrap().set_price(100.);
        world.review_ai_day()?;
        let stored = world.government_stock_milli(owner, "small_arms");
        assert!(stored > previous, "day {day}");
        previous = stored;
        conserved(&world);
    }
    Ok(())
}
