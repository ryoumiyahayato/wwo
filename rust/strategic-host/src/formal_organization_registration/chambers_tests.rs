use super::*;
use crate::formal_bootstrap::WorldBootstrap;

const MILL: &str = "organization:opening_paris_workshop";
const BAKERY: &str = "organization:opening_paris_bakery";
const GROUP: &str = "organization:chamber_bread";
const TERMS: CartelTerms = CartelTerms {
    production_quota: 4,
    price_floor: 15,
    penalty: 7,
    trigger_bp: 6000,
    legal_markup_bp: 2000,
    complaint_limit: 2,
};
const HONOR: MemberConduct = MemberConduct { produced: 4, ask: Some(15) };
const BREAK: MemberConduct = MemberConduct { produced: 5, ask: Some(14) };

fn manager(world: &InitialWorld, firm: &str) -> String {
    world.organization(firm).unwrap().principal().unwrap().to_owned()
}

fn signature<'a>(enterprise: &'a str, representative: &'a str) -> ChamberSignature<'a> {
    ChamberSignature { enterprise, representative, protected_cash: 0, pledge_limit: 1, input_gap: 0 }
}

fn market() -> CartelMarket {
    CartelMarket {
        competitive_price: 10,
        outside_stock: 2,
        member_stock: BTreeMap::from([(MILL.into(), 2), (BAKERY.into(), 1)]),
    }
}

fn conduct(a: MemberConduct, b: MemberConduct) -> BTreeMap<String, MemberConduct> {
    BTreeMap::from([(MILL.into(), a), (BAKERY.into(), b)])
}

fn guild(bootstrap: &WorldBootstrap, protected_cash: i64) -> InitialWorld {
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let mill = manager(&world, MILL);
    let bakery = manager(&world, BAKERY);
    let before = world.ledger.cash_conservation();
    let group = world
        .register_chamber(
            "bread",
            "bread",
            0,
            &[ChamberSignature { protected_cash, ..signature(MILL, &mill) }, signature(BAKERY, &bakery)],
        )
        .unwrap();
    assert_eq!(group, GROUP);
    assert_eq!(world.chamber(GROUP).unwrap().charter, Charter::Guild);
    assert_eq!(world.organization(GROUP).unwrap().kind, OrganizationKind::Syndicate);
    assert_eq!(world.organization_fund(GROUP).unwrap().cash, 0);
    assert!(world.sign_cartel(GROUP, MILL, &bakery, TERMS).is_err());
    world.sign_cartel(GROUP, MILL, &mill, TERMS).unwrap();
    assert!(!world.chamber(GROUP).unwrap().active());
    assert_eq!(world.cartel_guidance(GROUP, MILL, &market()).unwrap(), None);
    assert!(world.sign_cartel(GROUP, BAKERY, &bakery, CartelTerms { penalty: 1, ..TERMS }).is_err());
    world.sign_cartel(GROUP, BAKERY, &bakery, TERMS).unwrap();
    assert!(world.chamber(GROUP).unwrap().active());
    assert_eq!(world.ledger.cash_conservation(), before);
    world
}

#[test]
fn common_industry_incentive_and_separate_consent_are_required() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let mill = manager(&world, MILL);
    let bakery = manager(&world, BAKERY);
    let mut firms = [signature(MILL, &mill), signature(BAKERY, &bakery)];
    assert!(world.register_chamber("bread", "grain", 0, &firms).is_err());
    firms[1].representative = &mill;
    assert!(world.register_chamber("bread", "bread", 0, &firms).is_err());
    firms[1].representative = &bakery;
    for member in &mut firms {
        member.pledge_limit = 0;
        member.input_gap = 2;
    }
    assert!(world.register_chamber("bread", "bread", 0, &firms).is_err());
    assert!(world.organization(GROUP).is_none());
    let before = world.ledger.cash_conservation();
    world.register_chamber("bread", "bread", 1, &firms).unwrap();
    assert!(world.register_chamber("bread", "bread", 1, &firms).is_err());
    assert_eq!(world.chamber(GROUP).unwrap().members().count(), 2);
    assert_eq!(world.chamber(GROUP).unwrap().agreement, None);
    assert_eq!(world.ledger.cash_conservation(), before);
}

#[test]
fn a_signature_cannot_substitute_for_conduct_and_double_breach_costs_one_fine() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = guild(&bootstrap, 0);
    let before = world.ledger.cash_conservation();
    let book = market();
    assert_eq!(world.cartel_guidance(GROUP, MILL, &book).unwrap().unwrap().price_floor, Some(15));
    let actual = conduct(BREAK, HONOR);
    let settled = world.settle_cartel_day(GROUP, &book, &actual).unwrap();
    assert!(settled.results[BAKERY].cooperated());
    assert_eq!(settled.results[BAKERY].collected, 0);
    let breach = settled.results[MILL];
    assert_eq!(breach.actual, BREAK);
    assert!(breach.over_quota && breach.undercut && !breach.cooperated());
    assert_eq!(breach.collected, 7);
    assert_eq!(world.organization_fund(GROUP).unwrap().cash, 7);
    assert_eq!(world.ledger.default_account("firm:opening_paris_workshop").unwrap().cash, 1193);
    assert_eq!(world.ledger.default_account("firm:opening_paris_bakery").unwrap().cash, 600);
    assert!(world.settle_cartel_day(GROUP, &book, &actual).is_err());
    assert_eq!(world.ledger.cash_conservation(), before);
    let mut saved = world.snapshot();
    let mut restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(restored.snapshot() == saved);
    assert!(restored.settle_cartel_day(GROUP, &book, &actual).is_err());
    saved["organization_members"]["chambers"][GROUP]["last_settlement"]["results"][MILL]["collected"] = 6.into();
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
}

#[test]
fn competitive_inventory_and_a_single_stocked_seller_disable_price_coordination() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = guild(&bootstrap, 0);
    let mut book = market();
    book.outside_stock = 3;
    assert_eq!(world.cartel_guidance(GROUP, MILL, &book).unwrap().unwrap().price_floor, None);
    book.outside_stock = 0;
    book.member_stock.insert(MILL.into(), 0);
    assert_eq!(world.cartel_guidance(GROUP, MILL, &book).unwrap().unwrap().price_floor, None);
    let old = world.ledger.snapshot();
    assert!(world.settle_cartel_day(GROUP, &book, &conduct(HONOR, BREAK)).is_err());
    let idle = MemberConduct { produced: 0, ask: None };
    let results =
        &world.settle_cartel_day(GROUP, &book, &conduct(idle, MemberConduct { produced: 1, ..BREAK })).unwrap().results;
    assert!(!results[MILL].cooperated() && !results[MILL].breached());
    assert!(!results[BAKERY].undercut);
    assert!(world.ledger.snapshot() == old);
}

#[test]
fn protected_and_reserved_cash_survive_default_and_exit_ends_coordination() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = guild(&bootstrap, 1195);
    let account = world.enterprise_account(MILL).unwrap();
    world.ledger.reserve("prior_obligation", &account, 3).unwrap();
    let before = world.ledger.cash_conservation();
    let result = world.settle_cartel_day(GROUP, &market(), &conduct(BREAK, HONOR)).unwrap().results[MILL];
    assert_eq!((result.collected, result.expelled), (2, true));
    let balance = world.ledger.default_account("firm:opening_paris_workshop").unwrap();
    assert_eq!((balance.available, balance.reserved), (1195, 3));
    assert_eq!(world.organization_fund(GROUP).unwrap().cash, 2);
    assert!(!world.chamber(GROUP).unwrap().signed(MILL));
    assert_eq!(world.cartel_guidance(GROUP, BAKERY, &market()).unwrap(), None);
    assert!(world.exit_chamber(GROUP, BAKERY, &manager(&world, MILL)).is_err());
    world.exit_chamber(GROUP, BAKERY, &manager(&world, BAKERY)).unwrap();
    assert_eq!(world.chamber(GROUP).unwrap().members().count(), 0);
    assert_eq!(world.ledger.cash_conservation(), before);
}

#[test]
fn conflicting_last_penalty_rolls_back_all_fines_and_conduct() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = guild(&bootstrap, 0);
    let id = format!("cartel:{GROUP}:0:{MILL}");
    let from = world.balance().unwrap().account_id.to_owned();
    let to = world.enterprise_account(BAKERY).unwrap();
    world.ledger.transfer(&id, &from, &to, 1, 0, "service_fee", BAKERY).unwrap();
    let old = world.ledger.snapshot();
    assert!(world.settle_cartel_day(GROUP, &market(), &conduct(BREAK, BREAK)).is_err());
    assert!(world.ledger.snapshot() == old);
    let group = world.chamber(GROUP).unwrap();
    assert!(group.active() && group.last_settlement.is_none());
}

#[test]
fn only_distinct_orders_blocked_by_the_coordinated_markup_trigger_an_order() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = guild(&bootstrap, 0);
    let buyer = world.player.clone();
    let payer = world.balance().unwrap();
    let debit = payer.cash - 10;
    let from = payer.account_id.to_owned();
    let to = world.enterprise_account(MILL).unwrap();
    world.ledger.transfer("other_spending", &from, &to, debit, 0, "service_fee", MILL).unwrap();
    let old = world.ledger.snapshot();
    world.settle_cartel_day(GROUP, &market(), &conduct(HONOR, HONOR)).unwrap();
    assert!(!world.record_cartel_refusal(GROUP, "poor", MILL, "person:opening_london_merchant_manager").unwrap());
    assert!(world.record_cartel_refusal(GROUP, "order1", MILL, &buyer).unwrap());
    assert!(!world.record_cartel_refusal(GROUP, "order1", BAKERY, &buyer).unwrap());
    assert!(!world.chamber(GROUP).unwrap().under_order());
    assert!(world.record_cartel_refusal(GROUP, "order2", BAKERY, &buyer).unwrap());
    assert!(world.chamber(GROUP).unwrap().under_order());
    assert_eq!(world.cartel_guidance(GROUP, MILL, &market()).unwrap().unwrap().price_floor, None);
    assert!(world.ledger.snapshot() == old);
}

#[test]
fn merchant_and_producer_can_share_a_chamber_but_only_the_producer_makes_goods() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let shop = "organization:opening_london_merchant";
    world.accept_organization_partnership(shop).unwrap();
    let merchant = world.player.clone();
    let producer = world
        .industrial_plants()
        .map(|(p, _)| p)
        .find(|p| p.outputs.contains_key("coal") && world.ledger.default_account(&p.firm()).unwrap().available > 0)
        .unwrap()
        .organization();
    let group = world
        .register_chamber("fuel", "coal", 0, &[signature(shop, &merchant), signature(&producer, &producer)])
        .unwrap();
    assert_eq!(world.chamber(&group).unwrap().charter, Charter::Chamber);
    world.sign_cartel(&group, shop, &merchant, TERMS).unwrap();
    world.sign_cartel(&group, &producer, &producer, TERMS).unwrap();
    let book = CartelMarket {
        competitive_price: 10,
        outside_stock: 0,
        member_stock: BTreeMap::from([(shop.into(), 1), (producer.clone(), 1)]),
    };
    let mut actual = BTreeMap::from([(shop.into(), HONOR), (producer, HONOR)]);
    assert!(world.settle_cartel_day(&group, &book, &actual).is_err());
    actual.get_mut(shop).unwrap().produced = 0;
    world.settle_cartel_day(&group, &book, &actual).unwrap();
    world.exit_chamber(&group, shop, &merchant).unwrap();
    assert!(!world.chamber(&group).unwrap().active());
}

#[test]
fn industrial_signers_across_three_continents_use_one_schema_and_real_accounts() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("empire_of_japan").unwrap();
    let mut by_good = BTreeMap::<String, BTreeMap<String, String>>::new();
    for (plant, _) in world.industrial_plants() {
        if plant.polity == "country_fra" || world.ledger.default_account(&plant.firm()).unwrap().available < 7 {
            continue;
        }
        let Some(civic) = world.organization_directory.civic.values().find(|c| c.polity == plant.polity) else {
            continue;
        };
        for good in plant.outputs.keys() {
            by_good.entry(good.clone()).or_default().insert(civic.continent.clone(), plant.organization());
        }
    }
    let (good, firms) = by_good.into_iter().max_by_key(|(_, firms)| firms.len()).unwrap();
    assert!(firms.len() >= 3);
    let before = world.ledger.cash_conservation();
    let signatures = firms.values().map(|id| signature(id, id)).collect::<Vec<_>>();
    let group = world.register_chamber("global", &good, 0, &signatures).unwrap();
    for id in firms.values() {
        world.sign_cartel(&group, id, id, TERMS).unwrap();
    }
    let book = CartelMarket {
        competitive_price: 10,
        outside_stock: 0,
        member_stock: firms.values().map(|id| (id.clone(), 1)).collect(),
    };
    let actual = firms.values().map(|id| (id.clone(), BREAK)).collect();
    let settled = world.settle_cartel_day(&group, &book, &actual).unwrap();
    assert!(settled.results.values().all(|r| r.collected == TERMS.penalty));
    assert_eq!(world.organization_fund(&group).unwrap().cash, 7 * firms.len() as i64);
    assert_eq!(world.ledger.cash_conservation(), before);
    assert_eq!(world.government_scaffolds().len(), 151);
    assert_eq!(world.industrial_plants().count(), 398);
}
