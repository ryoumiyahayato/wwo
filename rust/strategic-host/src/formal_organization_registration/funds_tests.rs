use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use FundPayment::*;

const LONDON: &str = "organization:opening_london_association";
const BERLIN: &str = "organization:opening_berlin_association";
const SHOP: &str = "organization:opening_paris_workshop";

fn open(world: &mut InitialWorld, id: &str) -> String {
    let officer = world.appointed_coordinator(id).or_else(|| world.civic_leader(id)).unwrap().to_owned();
    world.open_organization_fund(id, &officer).unwrap();
    assert_eq!(world.organization_fund(id).unwrap().cash, 0);
    assert!(world.open_organization_fund(id, &officer).is_err());
    officer
}

fn conserved(world: &InitialWorld, before: (i128, i128)) {
    let (actual, authorized) = world.ledger.cash_conservation();
    assert_eq!(actual - authorized, 0);
    assert_eq!((actual, authorized), before);
}

#[test]
fn dues_restricted_relief_and_services_use_only_posted_cash() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let before = world.ledger.cash_conservation();
    let person = world.player.clone();
    let cash = world.balance().unwrap().cash;
    let seller = world.organization(SHOP).unwrap().firm.clone().unwrap();
    let sales = world.ledger.default_account(&seller).unwrap().cash;
    assert!(world.organization_fund(LONDON).is_none());
    assert!(world.open_organization_fund(LONDON, &person).is_err());
    let officer = open(&mut world, LONDON);
    assert!(world.post_organization_payment("dues", LONDON, &person, 30, Dues).is_err());
    world.join_local_association(LONDON).unwrap();
    world.post_organization_payment("dues", LONDON, &person, 30, Dues).unwrap();
    assert_eq!(world.balance().unwrap().cash, cash - 30);
    world.post_organization_payment("strike", LONDON, &officer, 11, Reserve).unwrap();
    let balance = world.organization_fund(LONDON).unwrap();
    assert_eq!((balance.cash, balance.available, balance.reserved), (30, 19, 11));
    conserved(&world, before);

    let prior = world.ledger.snapshot();
    for n in [0, -1, i64::MIN, MAX_AMOUNT + 1, i64::MAX, cash] {
        assert!(world.post_organization_payment("invalid", LONDON, &person, n, Dues).is_err());
    }
    assert!(world.post_organization_payment("dues", LONDON, &person, 30, Dues).is_err());
    assert!(world.post_organization_payment("wrong", LONDON, &person, 1, Reserve).is_err());
    assert!(world.post_organization_payment("bill", LONDON, &officer, 20, Service { enterprise: SHOP }).is_err());
    assert!(world.post_organization_payment("self", LONDON, &officer, 1,
        Relief { reservation: "strike", member: &officer }).is_err());
    assert!(world.post_organization_payment("relief", LONDON, &officer, 12,
        Relief { reservation: "strike", member: &person }).is_err());
    assert!(world.ledger.snapshot() == prior);
    world.post_organization_payment("bill", LONDON, &officer, 19, Service { enterprise: SHOP }).unwrap();
    assert_eq!(world.ledger.default_account(&seller).unwrap().cash, sales + 19);

    let mut world = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    world.post_organization_payment("relief", LONDON, &officer, 10,
        Relief { reservation: "strike", member: &person }).unwrap();
    assert_eq!(world.balance().unwrap().cash, cash - 20);
    let balance = world.organization_fund(LONDON).unwrap();
    assert_eq!((balance.cash, balance.available, balance.reserved), (1, 0, 1));
    conserved(&world, before);
}

#[test]
fn government_grants_require_office_and_settle_all_recipients_or_none() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    let firms = |w: &InitialWorld| w.industrial_plants().map(|(p, _)| (p.organization(), p.firm()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let opening = firms(&world);
    assert_eq!(opening.len(), world.industrial_plants().count());
    assert!(world.industrial_plants().any(|(p, _)| p.is_market_opening()));
    let before = world.ledger.cash_conservation();
    open(&mut world, LONDON);
    open(&mut world, BERLIN);
    let claims = BTreeMap::from([(LONDON.to_owned(), 10), (BERLIN.to_owned(), 10)]);
    let person = world.player.clone();
    let subject = world.government_scaffolds().find(|row| row.controller.is_some()).unwrap().anchor;
    // Exercise the same explicit order through three distinct opening treasuries.
    for polity in ["empire_of_japan", "united_states_1900", "british_isles_1900"] {
        let row = world.government_scaffold_for_polity(polity).unwrap();
        let (anchor, government) = (row.anchor, row.organization.clone());
        let officer = world.government_cabinet(&government).unwrap().members().next().unwrap().to_owned();
        let payer = world.balance().unwrap().account_id.to_owned();
        let treasury = world.ledger.treasury_account(&government).unwrap();
        // A collision on the last leg must leave even the first beneficiary unpaid.
        let conflict = format!("conflict_{polity}");
        let last_id = format!("{}:{LONDON}", reference(&conflict).unwrap());
        world.ledger.transfer(&last_id, &payer, &treasury, 100, 0, "market_levy", polity).unwrap();
        let cash = world.ledger.default_account(&government).unwrap().cash;
        let prior = world.ledger.snapshot();
        assert!(world.grant_organization_funds(polity, anchor, &person, 5, &claims).is_err());
        assert!(world.grant_organization_funds(polity, subject, &officer, 5, &claims).is_err());
        let excess = world.discretionary_cash(&government) + 1;
        assert!(world.grant_organization_funds(polity, anchor, &officer, excess, &claims).is_err());
        let mut missing = claims.clone();
        missing.insert("organization:unknown".into(), 10);
        assert!(world.grant_organization_funds(polity, anchor, &officer, 5, &missing).is_err());
        assert!(world.grant_organization_funds(&conflict, anchor, &officer, 5, &claims).is_err());
        assert!(world.ledger.snapshot() == prior);
        let paid = world.grant_organization_funds(polity, anchor, &officer, 5, &claims).unwrap();
        assert_eq!((paid[BERLIN], paid[LONDON]), (3, 2));
        assert!(world.grant_organization_funds(polity, anchor, &officer, 5, &claims).is_err());
        assert_eq!(world.ledger.default_account(&government).unwrap().cash, cash - 5);
        conserved(&world, before);
    }
    assert_eq!(world.organization_fund(LONDON).unwrap().cash, 6);
    assert_eq!(world.organization_fund(BERLIN).unwrap().cash, 9);
    assert_eq!(firms(&world), opening);
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(firms(&restored), opening);
    assert_eq!(restored.organization_fund(BERLIN).unwrap().cash, 9);
    conserved(&restored, before);
}

#[test]
fn historical_civic_accounts_use_the_existing_officers_without_appointing_members() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("qing_empire").unwrap();
    let before = world.ledger.cash_conservation();
    let mut continents = std::collections::BTreeSet::new();
    let offices: Vec<_> = world.organizations().filter_map(|org| {
        let civic = world.civic_organization(&org.id)?;
        world.civic_leader(&org.id)?;
        continents.insert(civic.continent.clone());
        Some(org.id.clone())
    }).collect();
    assert!(continents.len() >= 3);
    let count = world.named_people().count();
    for id in offices {
        let leader = open(&mut world, &id);
        assert_eq!(world.civic_leader(&id), Some(leader.as_str()));
        assert!(world.organization(&id).unwrap().firm.is_none());
        conserved(&world, before);
    }
    assert_eq!(world.named_people().count(), count);
}

#[test]
fn grant_rounding_never_creates_cash_or_overpays_claims() {
    let claims = BTreeMap::from([("a".into(), 8), ("b".into(), 3), ("c".into(), 1)]);
    let paid = split_grants(7, &claims).unwrap();
    assert_eq!((paid["a"], paid["b"], paid["c"]), (5, 2, 0));
    assert_eq!(split_grants(20, &claims).unwrap(), claims);
    let claims = BTreeMap::from([("a".into(), MAX_AMOUNT), ("b".into(), MAX_AMOUNT)]);
    assert_eq!(split_grants(MAX_AMOUNT, &claims).unwrap().values().sum::<i64>(), MAX_AMOUNT);
    assert!(split_grants(1, &BTreeMap::from([("a".into(), -1)])).is_err());
}

#[test]
fn paid_resale_revokes_a_lost_majority_before_the_next_day() -> io::Result<()> {
    use crate::org_core::{AffiliationAction::Establish, Principal};
    const PARIS: &str = "organization:opening_paris_association";
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("empire_of_japan")?;
    let before = world.ledger.cash_conservation();
    let paris = open(&mut world, PARIS);
    let berlin = open(&mut world, BERLIN);
    let company = OrgId::new(SHOP)?;
    let owner = Principal::Organization(OrgId::new(PARIS)?);
    let par = world.original_par(SHOP).unwrap() as i64;
    let units = par + 12;
    let donor = world.government_scaffold_for_polity("british_isles_1900").unwrap();
    let officer = world.government_cabinet(&donor.organization).unwrap().members()
        .find(|p| world.government_signatory(&donor.organization, p)).unwrap().to_owned();
    let claims = BTreeMap::from([(PARIS.to_owned(), units), (BERLIN.to_owned(), units)]);
    world.grant_organization_funds("funds", donor.anchor, &officer, 2 * units, &claims)?;

    // Exercise the posting and appointment executors after authorization.
    let original = world.org_registry.office_holder(&company);
    // Each placement stays within a quarter of the opening issue.
    for (i, lot) in [par / 4, par / 4, par / 4, par / 4, par % 4 + 12].into_iter().enumerate() {
        world.book_organization_capital(&format!("issue_{i}"), OrganizationCapitalTrade {
            enterprise: SHOP.into(), buyer: PARIS.into(), seller: None, units: lot, unit_price: 1,
        })?;
    }
    assert_eq!(world.org_registry.office_holder(&company), original);
    world.execute_appointment(&company, owner.clone())?;
    world.apply_affiliation_decision(PARIS, SHOP, Establish)?;
    let sell = |units| OrganizationCapitalTrade {
        enterprise: SHOP.into(), buyer: BERLIN.into(), seller: Some(PARIS.into()), units, unit_price: 1,
    };
    world.trade_organization_capital("first", &berlin, &paris, sell(5))?;
    assert_eq!(world.org_registry.office_holder(&company), Some(owner));
    assert_eq!(world.org_registry.live(&company)?.parent().unwrap().as_str(), PARIS);
    world.trade_organization_capital("half", &berlin, &paris, sell(1))?;
    assert_eq!(world.organization_capital(PARIS, SHOP), units - 6);
    assert!(world.org_registry.live(&company)?.parent().is_none());
    assert_eq!(world.org_registry.office_holder(&company), None);
    world.trade_organization_capital("balance", &berlin, &paris, sell(units - 6))?;
    world.check_affiliation_decision(BERLIN, SHOP, Establish)?;
    world.validate_affiliations()?;
    world.validate_offices()?;
    let saved = serde_json::from_value(world.snapshot())?;
    drop(world);
    let restored = bootstrap.restore_native(saved)?;
    assert_eq!(restored.organization_capital(BERLIN, SHOP), units);
    assert_eq!(restored.organization_capital(PARIS, SHOP), 0);
    assert_eq!(restored.organization_fund(PARIS).unwrap().cash, units);
    assert_eq!(restored.organization_fund(BERLIN).unwrap().cash, 0);
    assert_eq!(restored.org_registry.office_holder(&company), None);
    assert!(restored.org_registry.live(&company)?.parent().is_none());
    conserved(&restored, before);
    Ok(())
}

#[test]
fn capital_subscription_and_resale_move_real_cash_and_only_existing_units() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let before = world.ledger.cash_conservation();
    let person = world.player.clone();
    let london = open(&mut world, LONDON);
    let berlin = open(&mut world, BERLIN);
    let manager = world.organization(SHOP).unwrap().principal().unwrap().to_owned();
    let firm = world.organization(SHOP).unwrap().firm.clone().unwrap();
    let initial = world.ledger.default_account(&firm).unwrap().cash;
    world.join_local_association(LONDON).unwrap();
    world.post_organization_payment("dues", LONDON, &person, 50, Dues).unwrap();
    assert!(world.post_organization_payment("self", LONDON, &london, 1, Transfer { recipient: LONDON }).is_err());
    world.post_organization_payment("transfer", LONDON, &london, 20, Transfer { recipient: BERLIN }).unwrap();
    let issue = OrganizationCapitalTrade {
        enterprise: SHOP.into(), buyer: LONDON.into(), seller: None, units: 12, unit_price: 1,
    };
    assert!(world.trade_organization_capital("subscription", &london, &person, issue.clone()).is_err());
    assert!(world.trade_organization_capital("subscription", &london, &manager, issue.clone()).is_err());
    // Test the cash posting routine in isolation. The matching two-chamber
    // authorizations and revocation order are exercised in council::placement.
    world.book_organization_capital("subscription", issue.clone()).unwrap();
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, initial + 12);
    assert_eq!(world.organization_fund(LONDON).unwrap().cash, 18);
    assert_eq!(world.organization_capital(LONDON, SHOP), 12);
    let issuer = OrgId::new(SHOP).unwrap();
    let subscriber = crate::org_core::Principal::Organization(OrgId::new(LONDON).unwrap());
    let power = crate::org_core::Power::Capital;
    assert!(world.constituency(&issuer, power).contains(&(subscriber.clone(), 12)));
    assert_eq!(world.constituency(&issuer, power).iter().map(|(_, n)| *n).sum::<u64>(), 1_212);
    assert!(!world.capital_majority(&issuer, &subscriber));
    assert_eq!(world.dividend_allocations(SHOP, 101).unwrap(), vec![(LONDON.to_owned(), 1)]);
    assert!(!world.org_can_operate(SHOP, &london));
    conserved(&world, before);

    let sale = OrganizationCapitalTrade {
        enterprise: SHOP.into(), buyer: BERLIN.into(), seller: Some(LONDON.into()), units: 4, unit_price: 3,
    };
    let prior = world.ledger.snapshot();
    assert!(world.trade_organization_capital("subscription", &london, &manager, issue).is_err());
    assert!(world.book_organization_capital("subscription", OrganizationCapitalTrade {
        enterprise: SHOP.into(), buyer: LONDON.into(), seller: None, units: 12, unit_price: 1,
    }).is_err());
    assert!(world.trade_organization_capital("sale", &berlin, &person, sale.clone()).is_err());
    for (units, unit_price) in [(13, 1), (8, 3), (0, 1), (1, -1), (12, MAX_AMOUNT)] {
        let invalid = OrganizationCapitalTrade { units, unit_price, ..sale.clone() };
        assert!(world.trade_organization_capital("sale", &berlin, &london, invalid).is_err());
    }
    assert!(world.ledger.snapshot() == prior);
    assert_eq!(world.organization_capital(BERLIN, SHOP), 0);
    assert_eq!(world.organization_capital(LONDON, SHOP), 12);
    world.trade_organization_capital("sale", &berlin, &london, sale).unwrap();
    assert_eq!(world.organization_fund(LONDON).unwrap().cash, 30);
    assert_eq!(world.organization_fund(BERLIN).unwrap().cash, 8);
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, initial + 12);
    assert_eq!((world.organization_capital(LONDON, SHOP), world.organization_capital(BERLIN, SHOP)), (8, 4));
    conserved(&world, before);

    let mut saved = world.snapshot();
    let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(restored.snapshot() == saved);
    assert_eq!((restored.organization_capital(LONDON, SHOP), restored.organization_capital(BERLIN, SHOP)), (8, 4));
    conserved(&restored, before);
    world.advance_migrated_domains(9 * crate::formal_clock::MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert!(world.organization_members.capital_transfers.is_empty());
    assert!(world.ledger.payment("organization_fund:sale").is_none());
    let after = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(after.snapshot(), world.snapshot());
    assert_eq!((after.organization_capital(LONDON, SHOP), after.organization_capital(BERLIN, SHOP)), (8, 4));
    assert!(after.constituency(&issuer, power).contains(&(subscriber, 8)));
    assert!(after.constituency(&issuer, power).contains(&(
        crate::org_core::Principal::Organization(OrgId::new(BERLIN).unwrap()), 4)));
    assert_eq!(after.constituency(&issuer, power).iter().map(|(_, n)| *n).sum::<u64>(), 1_212);
    assert!(world.post_organization_payment("dues", LONDON, &person, 1, Dues).is_err());
    let sale = &mut saved["organization_members"]["capital_transfers"][1]["trade"];
    sale["units"] = 6.into();
    sale["unit_price"] = 2.into();
    assert!(bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).is_err());
    saved["organization_members"].as_object_mut().unwrap().remove("capital_transfers");
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
}
