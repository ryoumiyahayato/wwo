use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use crate::formal_ledger::Exception;
use crate::formal_population::{development::{Course, SchoolTerm}, skill_pipeline::TERM};
use crate::org_core::Principal;

const SELLER: &str = "organization:sulzer";
const BUYER: &str = "organization:siemens_halske";
const TECH: &str = "machine_tools";

// Controlled one-batch close. Only existing firms, offices and accounts are used.
fn pay_shift(w: &mut InitialWorld, p: &IndustrialPlant) -> io::Result<()> {
    let center = w.credit_center(p)?;
    let minute = w.clock.snapshot().total_minutes;
    w.ledger.opening_class_account(&center, 0)?;
    w.ledger.fund_factory_shift(&p.account(), &p.firm(), &p.site(), &center, minute, 0, 5)?;
    w.enterprises.industry_daily_batches.insert(p.firm(), 1);
    w.enterprises.industry_staffed_positions.insert(p.firm(), p.assigned_posts(1, p.workers_per_batch));
    assert!(w.paid_commercial_shift(p));
    Ok(())
}

fn direct(w: &mut InitialWorld, id: &str) {
    let key = OrgId::new(id).unwrap();
    w.org_registry.offices.0.get_mut(&key).unwrap()
        .install(Principal::Person(w.player.clone()), w.clock.current_day());
    assert!(w.player_directs(id));
}

#[test]
fn v164_workshop_license_directed_listing_respects_authority_and_saved_withdrawal() -> io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let mut w = bootstrap.create("german_empire")?;
    let key = OrgId::new(SELLER)?;
    let original = w.org_registry.offices.0[&key].clone();
    direct(&mut w, SELLER);
    assert!(w.list_workshop_patent(SELLER, true)?);
    assert!(w.list_workshop_patent(SELLER, false)?);
    w.org_registry.offices.0.insert(key.clone(), original);
    let mut w = bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
    direct(&mut w, SELLER);
    let seller = w.operating_workshop(SELLER).unwrap().clone();
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    pay_shift(&mut w, &seller)?;
    w.review_patent_listing(SELLER);
    assert!(!w.live_patent_listing(SELLER), "withdrawal survives a paid shift and reload");
    assert!(w.list_workshop_patent(SELLER, true)?);
    w.review_patent_listing(SELLER);
    assert!(w.live_patent_listing(SELLER) && !w.automatic_patent(SELLER));
    w.org_registry.offices.0.get_mut(&key).unwrap().vacate(1);
    assert!(!w.live_patent_listing(SELLER));
    assert!(w.list_workshop_patent(SELLER, false).is_err());
    Ok(())
}

#[test]
fn v164_workshop_license_needs_contact_and_a_future_seat_before_any_acceptance() -> io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let mut w = bootstrap.base_opening_version_at("german_empire", None, None, None,
        Some(bootstrap.historical_population.version()))?;
    let buyer = w.operating_workshop(BUYER).unwrap().clone();
    let seller = w.operating_workshop(SELLER).unwrap().clone();
    let pool = &buyer.labor_pool;
    // One qualified engineer teaches today, then returns to the shared pool.
    w.population.enroll_instruction(pool, Course { government: BUYER.into(), graduates: 1,
        due: TERM, paid_centimes: 1, term: Some(SchoolTerm::booked([0; 3], 1)) });
    let mut population = serde_json::to_value(w.population.snapshot())?;
    population["development"][pool]["school"] = serde_json::json!({"qualified":[1,1,0]});
    w.population = w.population.restore_native(serde_json::from_value(population)?, 0)?;
    let mut w = WorldBootstrap::finish_opening(w)?;
    // Isolate the purchase decision from a negative spot margin or a cash shortage.
    let center = w.credit_center(&buyer)?;
    w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("machinery").unwrap().set_price(10_000.);
    let source = w.ledger.cash_accounts().find(|(_, role, cash)| *role == "r1_cohort" && *cash >= 1_000_000)
        .expect("opening cohort with free cash").0.to_owned();
    w.ledger.transfer("fixture:license:capital", &source, &buyer.account(), 1_000_000, 0, "service_fee", BUYER)?;
    direct(&mut w, SELLER);
    direct(&mut w, BUYER);
    w.start_research(BUYER, TECH)?;
    w.mark_automatic_workshop(BUYER, TECH);
    let now = MINUTES_PER_DAY;
    w.clock.advance_minutes(now)?;
    pay_shift(&mut w, &buyer)?;
    pay_shift(&mut w, &seller)?;
    w.review_patent_listing(SELLER);
    assert!(w.automatic_patent(SELLER) && w.live_patent_listing(SELLER));
    let queue = w.workshop_queue(1, None);
    assert!(queue.iter().any(|r| r.1 == buyer.firm()));
    assert!(!queue.iter().any(|r| r.1 == seller.firm()), "opening holder needs no seat");
    // Compare the same close with and without today's teaching reservation.
    // The first acceptance leaves only three shifts and makes a grant redundant.
    let before = serde_json::to_value(&w.technology_v2)?;
    w.verify_exchange_shifts(1, &BTreeSet::new());
    assert_eq!(w.workshop_acceptances(BUYER, TECH), (1, None));
    assert!(!w.open_license_slot(BUYER, Trade::Machine));
    w.technology_v2 = serde_json::from_value(before)?;
    assert_eq!(w.population.reserve_school_teaching(pool, 1, 2), 2);
    assert_eq!((w.workshop_capacity(pool, 1), w.workshop_capacity(pool, 2)), (0, 1));
    w.verify_exchange_shifts(1, &BTreeSet::new());
    w.close_workshop_research(1, &BTreeSet::new());
    assert_eq!(w.workshop_acceptances(BUYER, TECH), (0, None));
    let fee = i64::from(w.technologies()[TECH].research_days);
    let receipt = format!("patent:{TECH}:{BUYER}:grant");
    assert!(w.useful_license(BUYER, SELLER, Trade::Machine, fee, now));
    w.review_delivered_licenses(now, BTreeSet::new())?;
    assert!(w.ledger.payment(&receipt).is_none(), "a listing alone cannot introduce the shops");

    // Exercise the license desk from its delivered-sample boundary. The actual
    // shipment scheduler and arrival recognition are outside this fixture.
    w.ledger.ensure_transport_account()?;
    w.ledger.checkout_cargo("formal_shipment:1", &center, "machinery", &buyer.account(),
        &seller.account(), 7, 20, 5, 0, 25, now)?;
    let shop = w.technology_v2.workshops.get_mut(BUYER).unwrap();
    shop.sample = true;
    shop.delivered = Some(DeliverySeal { seller: SELLER.into(), buyer: BUYER.into(),
        goods: "goods:formal_shipment:1".into(), carriage: "carriage:7".into(), arrived: now });
    let toggle = |w: &mut InitialWorld| {
        let order = w.player_organization_technology(BUYER, w.technologies()[TECH].category)
            .unwrap().after.unwrap();
        w.submit_research_order(&order)
    };
    toggle(&mut w)?;
    w.review_delivered_licenses(now, BTreeSet::new())?;
    assert!(w.ledger.payment(&receipt).is_none(), "explicit stop blocks new fees");
    toggle(&mut w)?;
    for disputed in ["goods:formal_shipment:1".into(), "carriage:7".into(),
        format!("private-wage:{}:{now}", buyer.site())] {
        w.ledger.mark_exception(&disputed, Exception::Dispute)?;
        w.review_delivered_licenses(now, BTreeSet::new())?;
        assert!(w.ledger.payment(&receipt).is_none());
        w.ledger.resolve_exception(&disputed, Exception::Dispute)?;
    }
    let cash = |w: &InitialWorld, p: &IndustrialPlant| w.ledger.default_account(&p.firm()).unwrap().available;
    let balances = (cash(&w, &buyer), cash(&w, &seller));
    w.review_delivered_licenses(now, BTreeSet::new())?;
    assert_eq!(w.ledger.payment(&receipt).unwrap().amount, fee);
    assert_eq!(w.workshop_acceptances(BUYER, TECH), (0, Some(0)));
    w.technology_v2 = serde_json::from_value(serde_json::to_value(&w.technology_v2)?)?;
    w.validate_exchange_workshops()?;
    w.review_delivered_licenses(now, BTreeSet::new())?;
    assert_eq!((cash(&w, &buyer), cash(&w, &seller)), (balances.0 - fee, balances.1 + fee));
    for day in 2..=4 {
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        pay_shift(&mut w, &buyer)?;
        w.verify_exchange_shifts(day, &BTreeSet::new());
        w.close_workshop_research(i64::from(day), &BTreeSet::new());
        assert_eq!(w.technology_known_by(BUYER, TECH, i64::from(day)), day == 4);
    }
    assert!(w.research_progress(BUYER).is_none());
    assert_eq!(w.workshop_acceptances(BUYER, TECH), (3, Some(3)));
    w.validate_exchange_workshops()
}
