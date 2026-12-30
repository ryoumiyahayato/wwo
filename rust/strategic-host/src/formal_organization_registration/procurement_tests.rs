use super::super::{
    chambers::ChamberSignature,
    lifecycle::{Charter, CivicRegistration},
    parties::Platform,
    unions::{LivingBasket, UnionPetition},
    CivicLegality, FundPayment, OrganizationKind,
};
use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use OrganizationGoodsUse::*;

const UK: &str = "british_isles_1900";
const SHOP: &str = "organization:opening_london_merchant";
const ASSOCIATION: &str = "organization:opening_london_association";

fn party(world: &mut InitialWorld) -> String {
    let player = world.player.clone();
    let registration = CivicRegistration {
        anchor: world.government_scaffold_for_polity(world.opening_source()).unwrap().anchor,
        place: world.player_current_place().unwrap().into(),
        name: "Print committee".into(),
        kind: OrganizationKind::PoliticalParty,
        legality: CivicLegality::Legal,
        charter: Charter {
            quorum: 1,
            entry_fee: 500,
            daily_capacity: 1,
            split_bp: 3000,
            reunion_bp: 1000,
            persistence: 2,
        },
        platform: Platform { program: [2000; 4], appeal: [300; 5], culture: 80, faith: 80 },
    };
    let key = world.register_civic_network("press", registration, BTreeSet::from([player])).unwrap();
    world.civic_chapters(&key).next().unwrap().0.into()
}

fn conserved(world: &InitialWorld, before: (i128, i128)) {
    assert_eq!(world.ledger.cash_conservation(), before);
    assert_eq!(before.0, before.1);
}

fn trade(
    world: &mut InitialWorld,
    order: &str,
    actor: &str,
    q: OrganizationPurchaseQuote,
    usage: OrganizationGoodsUse,
) {
    let unit = world.organization(q.organization.as_str()).unwrap().unit.clone();
    let local = &world.macro_economy.local[&q.stock_center];
    let aggregate = &world.macro_economy.markets()[&unit];
    assert_eq!(q.market, aggregate.id);
    assert_eq!(local.unit, unit);
    let stock = local.goods[&q.commodity].inventory;
    let total = aggregate.commodities[&q.commodity].inventory;
    let due = local.receipts_due;
    let seller = world.ledger.market_cash(&q.market);
    let buyer = world.organization_fund(q.organization.as_str()).unwrap().cash;
    let before = world.ledger.cash_conservation();
    let paid = world.procure_organization_goods(order, &[actor], q.clone(), usage.clone()).unwrap();
    assert_eq!(paid.quote, q);
    assert_eq!(paid.usage, usage);
    let reference = paid.payment_reference(order);
    let quantity = q.quantity_milli as f64 / 1000.;
    let local = &world.macro_economy.local[&q.stock_center];
    assert_eq!(local.goods[&q.commodity].inventory, stock - quantity);
    assert_eq!(world.macro_economy.markets()[&unit].commodities[&q.commodity].inventory, total - quantity);
    assert_eq!(local.receipts_due, due + q.amount_centimes);
    assert_eq!(world.ledger.market_cash(&q.market), seller + q.amount_centimes);
    assert_eq!(world.organization_fund(q.organization.as_str()).unwrap().cash, buyer - q.amount_centimes);
    assert!(world
        .ledger
        .personal_receipts(&q.market)
        .any(|r| r.incoming && r.reference == reference && r.kind == "purchase" && r.amount == q.amount_centimes));
    conserved(world, before);
}

#[test]
fn mobilization_buys_paper_at_the_local_ask_and_records_paid_demand_once() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let actor = world.player.clone();
    let id = party(&mut world);
    let q = world.quote_organization_goods(&id, "paper", 25).unwrap();
    let local = world.quote_stock("paper", 25).unwrap();
    assert_eq!((q.unit_centimes, q.amount_centimes), (local.unit_centimes, local.amount_centimes));
    assert_eq!(q.stock_center, world.stock_center(UK, &q.place));
    let personal = world.balance().unwrap().cash;
    trade(&mut world, "leaflets", &actor, q.clone(), Mobilization);
    assert_eq!(world.balance().unwrap().cash, personal);
    assert_eq!(world.holding_milli("paper"), 0);
    let saved = world.snapshot();
    assert_eq!(saved["local_markets"][&q.stock_center]["paid_orders"]["paper"][0], 0.025);
    assert!(world.procure_organization_goods("leaflets", &[&actor], q, Mobilization).is_err());
    assert!(world.post_organization_payment("leaflets", &id, &actor, 10, FundPayment::Dues).is_err());
    assert!(world.snapshot() == saved);
}

#[test]
fn insufficient_available_cash_preserves_holds_then_exact_funding_can_retry() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let actor = world.player.clone();
    let id = party(&mut world);
    let (n,issued,_) = world.association_paper_need(&id,"office",0);
    assert_eq!((n,issued),(1,0), "one small chapter needs one pack");
    let q = world.quote_organization_goods(&id, "paper", n).unwrap();
    let hold = world.organization_fund(&id).unwrap().cash - q.amount_centimes + 1;
    world.post_organization_payment("emergency", &id, &actor, hold, FundPayment::Reserve).unwrap();
    let before = world.snapshot();
    let error = world.procure_organization_goods("print", &[&actor], q.clone(), Office).unwrap_err();
    assert_eq!(error.to_string(), "insufficient available organization funds");
    assert!(world.snapshot() == before);
    world.post_organization_payment("topup", &id, &actor, 1, FundPayment::Dues).unwrap();
    trade(&mut world, "print", &actor, q, Office);
    let b = world.organization_fund(&id).unwrap();
    assert_eq!((b.cash, b.available, b.reserved), (hold, 0, hold));
    let retry = world.quote_organization_goods(&id,"paper",1).unwrap();
    world.post_organization_payment("second_dues", &id, &actor, retry.amount_centimes, FundPayment::Dues).unwrap();
    let before = world.snapshot();
    let err = world.procure_organization_goods("print_again",&[&actor],retry,Office).unwrap_err();
    assert!(err.to_string().contains("剩余印刷额度"));
    assert!(world.snapshot()==before);
}

#[test]
fn local_shortage_after_quote_rejects_the_whole_order_even_with_domestic_stock() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let id = party(&mut world);
    let actor = world.player.clone();
    let q = world.quote_organization_goods(&id, "paper", 1).unwrap();
    assert!(world.macro_economy.markets()[UK].commodities["paper"].inventory > 0.01);
    world.macro_economy.local.get_mut(&q.stock_center).unwrap().goods.get_mut("paper").unwrap().inventory = 0.0009;
    let before = world.snapshot();
    let error = world.procure_organization_goods("meeting", &[&actor], q, Activity).unwrap_err();
    assert_eq!(error.to_string(), "insufficient organization market inventory");
    assert!(world.snapshot() == before);
}

#[test]
fn invalid_goods_unauthorized_signatures_forged_quotes_and_ledger_rejection_do_not_sell() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let actor = world.player.clone();
    let id = party(&mut world);
    let q = world.quote_organization_goods(&id, "paper", 1).unwrap();
    let other = world.appointed_coordinator(ASSOCIATION).unwrap().to_owned();
    let before = world.snapshot();
    for n in [i64::MIN, 0, i64::MAX] {
        assert!(world.quote_organization_goods(&id, "paper", n).is_err());
    }
    for good in ["electricity_service", "unknown"] {
        assert!(world.quote_organization_goods(&id, good, 1).is_err());
    }
    assert!(world.procure_organization_goods("books", &[&other], q.clone(), Office).is_err());
    for forged in [
        OrganizationPurchaseQuote { amount_centimes: 0, ..q.clone() },
        OrganizationPurchaseQuote { unit_price_ticks: q.unit_price_ticks + 1, ..q.clone() },
        OrganizationPurchaseQuote { stock_center: q.market.clone(), ..q.clone() },
        OrganizationPurchaseQuote { market: q.stock_center.clone(), ..q.clone() },
    ] {
        assert!(world.procure_organization_goods("books", &[&actor], forged, Office).is_err());
    }
    assert!(world.snapshot() == before);
    // A later Ledger entry makes the current minute inadmissible inside buy_from_market.
    let from = world.balance().unwrap().account_id.to_owned();
    let to = world.ledger.default_account(&other).unwrap().account_id.to_owned();
    world
        .ledger
        .transfer("later", &from, &to, 1, world.clock.snapshot().total_minutes + 1, "service_fee", "later")
        .unwrap();
    let before = world.snapshot();
    let error = world.procure_organization_goods("books", &[&actor], q, Office).unwrap_err();
    assert!(error.to_string().contains("out-of-order"));
    assert!(world.snapshot() == before);
}

#[test]
fn native_restore_keeps_delivery_after_retirement_and_rejects_unbacked_receipts() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(UK).unwrap();
    let id = party(&mut world);
    let actor = world.player.clone();
    let q = world.quote_organization_goods(&id, "paper", 1).unwrap();
    trade(&mut world, "minutes", &actor, q.clone(), Office);
    let saved = world.snapshot();
    let mut world = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(world.snapshot() == saved);
    assert_eq!(world.organization_procurements(&id).next().unwrap().1.quote, q);
    assert!(world.procure_organization_goods("minutes", &[&actor], q.clone(), Office).is_err());
    world.leave_civic_chapter(&id, &actor).unwrap();
    assert!(world.procure_organization_goods("closed", &[&actor], q, Office).is_err());
    let mut saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert_eq!(restored.organization_procurements(&id).count(), 1);
    saved["organization_members"]["procurements"]["minutes"]["quote"]["quantity_milli"] = 6.into();
    assert!(bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).is_err());
    saved["organization_members"].as_object_mut().unwrap().remove("procurements");
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
}

#[test]
fn petition_union_signers_buy_in_kind_relief_for_a_member_only() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(UK).unwrap();
    let actor = world.player.clone();
    let offer = world.organization_counter_offer(SHOP, "coal").unwrap();
    world.order_at_counter(SHOP, "coal", offer.goods_centimes + offer.service_centimes).unwrap();
    let job = world.request_job_referral(ASSOCIATION).unwrap();
    world.apply_for_work(&job).unwrap();
    let contract = world.work.contract(&world.work_opening, &actor).unwrap();
    let daily_wage = contract.hours * contract.wage_per_hour;
    // Local vacancies and incumbent rosters depend on the opening city.
    let enterprise = world.organizations()
        .find(|o| o.firm.as_deref() == Some(contract.employer.as_str()) && o.jobs.contains(&job))
        .expect("signed contract points to a registered employer").id.clone();
    let workers = world.named_people().filter(|p| world.work.contract(&world.work_opening, p)
        .is_some_and(|other| other.employer == contract.employer)).count() as u64;
    assert!(workers > 0);
    let petition = UnionPetition { enterprise, workers, daily_wage, signers: BTreeSet::from([actor.clone()]) };
    let basket = LivingBasket { food: daily_wage, fuel: 1, clothing: 1 };
    let id = world.register_labor_union("clerks", petition, basket).unwrap();
    world.post_organization_payment("dues", &id, &actor, 400, FundPayment::Dues).unwrap();
    let other = world.appointed_coordinator(ASSOCIATION).unwrap().to_owned();
    let member_cash = world.balance().unwrap().cash;
    for good in ["wheat", "cotton_cloth"] {
        let q = world.quote_organization_goods(&id, good, 10).unwrap();
        assert!(world.procure_organization_goods(good, &[&other], q.clone(), Activity).is_err());
        assert!(world
            .procure_organization_goods(good, &[&actor], q.clone(), Relief { member: other.clone() })
            .is_err());
        trade(&mut world, good, &actor, q, Relief { member: actor.clone() });
    }
    assert_eq!(world.balance().unwrap().cash, member_cash);
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.organization_procurements(&id).count(), 2);
}

#[test]
fn chamber_pays_for_office_supplies_only_while_the_coordinator_serves() {
    let mut world = WorldBootstrap::load().unwrap().create(UK).unwrap();
    let actor = world.player.clone();
    world.accept_organization_partnership(SHOP).unwrap();
    let producer = world
        .industrial_plants()
        .map(|(p, _)| p)
        .find(|p| p.outputs.contains_key("coal") && world.ledger.default_account(&p.firm()).unwrap().available > 0)
        .unwrap()
        .organization();
    let merchant =
        ChamberSignature { enterprise: SHOP, representative: &actor, protected_cash: 0, pledge_limit: 1, input_gap: 0 };
    let mine = ChamberSignature { enterprise: &producer, representative: &producer, ..merchant };
    let id = world.register_chamber("coal", "coal", 0, &[merchant, mine]).unwrap();
    world.post_organization_payment("fees", &id, &actor, 100, FundPayment::Dues).unwrap();
    let q = world.quote_organization_goods(&id, "paper", 1).unwrap();
    trade(&mut world, "circular", &actor, q.clone(), Office);
    world.exit_chamber(&id, SHOP, &actor).unwrap();
    assert!(world.procure_organization_goods("second", &[&actor], q, Office).is_err());
}

#[test]
fn historical_organizations_on_three_continents_use_their_own_district_markets() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create(UK).unwrap();
    let donor = party(&mut world);
    let actor = world.player.clone();
    let mut continents = BTreeSet::new();
    let offices: Vec<_> = world
        .organizations()
        .filter_map(|org| {
            let civic = world.civic_organization(&org.id)?;
            let leader = world.civic_leader(&org.id)?;
            if civic.polity == "country_fra" || !continents.insert(civic.continent.clone()) {
                return None;
            }
            Some((org.id.clone(), leader.to_owned(), civic.district_id.unwrap()))
        })
        .collect();
    assert!(continents.len() >= 3, "{continents:?}");
    assert_eq!(world.government_scaffolds().len(), 151);
    let before = world.ledger.cash_conservation();
    for (i, (id, leader, district)) in offices.iter().enumerate() {
        world.open_organization_fund(id, leader).unwrap();
        let (target, issued, _) = world.association_paper_need(id, "activity", world.clock.current_day());
        assert!(target > issued, "{id} has no remaining issue");
        let excess = world.quote_organization_goods(id, "paper", target - issued + 1);
        if let Ok(offer) = excess {
            let cash = world.organization_fund(id).unwrap().cash;
            let err = world.procure_organization_goods(&format!("excess_{i}"), &[leader], offer, Activity)
                .err().expect("a direct issue may not exceed the allowance");
            assert!(err.to_string().contains("印刷额度"), "{err}");
            assert_eq!(world.organization_fund(id).unwrap().cash, cash);
        }
        let q = world.quote_organization_goods(id, "paper", (target - issued).min(2))
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        let book = world.administrative_market_book().unwrap();
        assert_eq!(q.stock_center, book.resource_centers[district]);
        assert_eq!(book.nodes[&q.stock_center].unit, world.civic_organization(id).unwrap().polity);
        world
            .post_organization_payment(
                &format!("support_{i}"),
                &donor,
                &actor,
                q.amount_centimes,
                FundPayment::Transfer { recipient: id },
            )
            .unwrap();
        trade(&mut world, &format!("session_{i}"), leader, q, Activity);
        assert_eq!(world.organization_fund(id).unwrap().cash, 0);
    }
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    conserved(&restored, before);
    for (id, _, _) in offices {
        assert_eq!(restored.organization_procurements(&id).count(), 1);
    }
    println!("organization procurement continents = {continents:?}");
}
