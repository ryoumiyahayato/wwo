use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_macro::SettlementMode};

fn id(name: &str) -> OrgId {
    serde_json::from_value(serde_json::json!(format!("org:{name}"))).unwrap()
}
fn faction(control: u8) -> Faction {
    Faction {
        control: Percent(control),
        discontent: Percent(50),
        traits: Traits::default(),
    }
}
fn charter() -> Charter {
    Charter {
        power: Power::Capital,
        succession: Succession::Inheritance,
        distribution: Distribution::Dividends,
        openness: Percent(20),
    }
}
fn firm(name: &str) -> Holdings {
    Holdings::Firm(MarketFirm {
        org: id(name),
        firm: format!("firm:{name}"),
        account: format!("account:{name}"),
    })
}
fn org(name: &str, kind: Kind) -> Org {
    let assets = if kind.government() {
        Holdings::Organization(id(name))
    } else {
        firm(name)
    };
    Org::new(assets, kind, charter(), vec![faction(60), faction(40)]).unwrap()
}
fn add(book: &mut Organizations, name: &str, kind: Kind, parent: Option<&str>) {
    let parent = parent.map(id);
    book.insert(org(name, kind), parent.as_ref().map(|p| (p, Percent(70))))
        .unwrap();
}
fn ledger() -> Ledger {
    let mut l = Ledger::initialize_people([("person:rich", 3000), ("person:poor", 10)]).unwrap();
    for name in ["mill", "group", "branch", "tax"] {
        l.open_firm(&format!("firm:{name}"), &format!("account:{name}"), 1000)
            .unwrap();
    }
    l.treasury_account("org:state").unwrap();
    l
}
fn payment<'a>(l: &'a mut Ledger, id: &'a str, minute: i64) -> Payment<'a> {
    Payment {
        ledger: l,
        id,
        minute,
    }
}
fn cash(l: &Ledger, owner: &str) -> i64 {
    l.default_account(owner).unwrap().cash
}
fn conserved(l: &Ledger) {
    let (actual, budget) = l.cash_conservation();
    assert_eq!((actual, budget), (7010, 7010));
}

#[test]
fn three_layers_resident_default_and_no_fourth_layer() {
    let mut book = Organizations::default();
    add(&mut book, "state", Kind::CentralGovernment, None);
    add(
        &mut book,
        "province",
        Kind::ProvincialGovernment,
        Some("state"),
    );
    add(&mut book, "tax", Kind::TaxOffice, Some("province"));
    for (i, name) in ["state", "province", "tax"].iter().enumerate() {
        assert_eq!(book.depth(&id(name)).unwrap(), i as u8 + 1);
        assert_eq!(
            book.live(&id(name)).unwrap().resident_faction().is_some(),
            i < 2
        );
    }
    for kind in [
        Kind::Department,
        Kind::Enterprise,
        Kind::MilitaryUnit,
        Kind::Exchange,
    ] {
        assert!(book
            .insert(org("fourth", kind), Some((&id("tax"), Percent(0))))
            .is_err());
    }
    assert!(book.get(&id("fourth")).is_err());
    assert!(book
        .insert(org("state", Kind::CentralGovernment), None)
        .is_err());
    assert!(book
        .insert(
            org("foreign", Kind::CentralGovernment),
            Some((&id("state"), Percent(50)))
        )
        .is_err());
}

#[test]
fn faction_count_percent_and_rebalancing_are_atomic() {
    assert!(Percent::new(101).is_err());
    for shares in [&[100][..], &[20, 20, 20, 20, 20], &[49, 50], &[70, 31]] {
        assert!(Org::new(
            firm("mill"),
            Kind::Enterprise,
            charter(),
            shares.iter().copied().map(faction).collect()
        )
        .is_err());
    }
    let mut book = Organizations::default();
    book.insert(
        Org::new(
            firm("mill"),
            Kind::Enterprise,
            charter(),
            vec![faction(25); 4],
        )
        .unwrap(),
        None,
    )
    .unwrap();
    let mill = id("mill");
    assert!(book.set_control(&mill, &[Percent(35); 4]).is_err());
    assert_eq!(book.get(&mill).unwrap().factions(), &[faction(25); 4]);
    book.set_control(&mill, &[Percent(50), Percent(10), Percent(20), Percent(20)])
        .unwrap();
    assert_eq!(book.get(&mill).unwrap().factions()[0].control.get(), 50);
}

#[test]
fn remittances_round_down_at_each_link_without_creating_cash() {
    let mut book = Organizations::default();
    let mut l = ledger();
    add(&mut book, "state", Kind::CentralGovernment, None);
    add(&mut book, "branch", Kind::Department, Some("state"));
    add(&mut book, "tax", Kind::TaxOffice, Some("branch"));
    let tax = id("tax");
    assert_eq!(
        book.remit(&tax, 101, payment(&mut l, "up", 1)).unwrap(),
        Remittance {
            paid: 70,
            retained: 31
        }
    );
    assert!(book.remit(&tax, 101, payment(&mut l, "up", 1)).is_err());
    assert_eq!(
        book.remit(&id("branch"), 70, payment(&mut l, "treasury", 2))
            .unwrap()
            .paid,
        49
    );
    assert_eq!(
        [
            cash(&l, "firm:tax"),
            cash(&l, "firm:branch"),
            cash(&l, "org:state")
        ],
        [930, 1021, 49]
    );
    for pct in [0, 100] {
        book.set_parent_control(&tax, Percent(pct)).unwrap();
        assert_eq!(
            book.remit(&tax, 100, payment(&mut l, "edge", 3))
                .unwrap()
                .paid,
            i64::from(pct)
        );
    }
    assert!(book.remit(&tax, 1000, payment(&mut l, "over", 4)).is_err());
    conserved(&l);
}

#[test]
fn amendment_is_one_cell_and_names_and_terms_follow_actual_clauses() {
    let mut book = Organizations::default();
    let (root, a, b) = (id("group"), id("mill"), id("branch"));
    add(&mut book, "group", Kind::Enterprise, None);
    for name in ["mill", "branch"] {
        add(&mut book, name, Kind::Enterprise, Some("group"));
    }
    let terms = |book: &Organizations, price| book.settlement(&root, &a, &b, price, 1500);
    assert_eq!(terms(&book, 0).unwrap(), SettlementMode::OpenMarket);
    let mut expected = charter();
    assert_eq!(expected.name(), "家族持股制");
    book.amend(&root, Amendment::Openness(Percent(100)))
        .unwrap();
    expected.openness = Percent(100);
    assert_eq!(book.get(&root).unwrap().charter(), expected);
    book.amend(&root, Amendment::Power(Power::Members)).unwrap();
    expected.power = Power::Members;
    assert_eq!(book.get(&root).unwrap().charter(), expected);
    book.amend(&root, Amendment::Succession(Succession::Election))
        .unwrap();
    expected.succession = Succession::Election;
    assert_eq!(book.get(&root).unwrap().charter(), expected);
    assert_eq!(expected.name(), "混合制");
    book.amend(&root, Amendment::Distribution(Distribution::ProfitSharing))
        .unwrap();
    assert_eq!(book.get(&root).unwrap().charter().name(), "合作制");
    assert!(terms(&book, 0).is_err());
    let SettlementMode::InternalReference(agreement) = terms(&book, 7).unwrap() else {
        panic!()
    };
    assert_eq!(agreement.invoice(1500).unwrap(), 11);
    assert_eq!(agreement.seller.organization(), &a);
    assert_eq!(agreement.buyer.organization(), &b);
    book.amend(
        &root,
        Amendment::Distribution(Distribution::Budget { law: None }),
    )
    .unwrap();
    assert_eq!(terms(&book, 0).unwrap(), SettlementMode::DirectAllocation);
    assert!(book.settlement(&a, &a, &b, 1, 1).is_err());
    assert!(book.settlement(&root, &a, &a, 1, 1).is_err());
}

#[test]
fn only_central_government_can_attach_social_law() {
    let mut book = Organizations::default();
    add(&mut book, "state", Kind::CentralGovernment, None);
    add(
        &mut book,
        "province",
        Kind::ProvincialGovernment,
        Some("state"),
    );
    let law = |hours| {
        Amendment::Distribution(Distribution::Budget {
            law: Some(SocialLaw {
                max_daily_hours: Some(hours),
                minimum_work_age: Some(14),
                social_security: Some(Percent(15)),
            }),
        })
    };
    assert!(book.amend(&id("province"), law(8)).is_err());
    assert_eq!(book.get(&id("province")).unwrap().charter(), charter());
    assert!(book.amend(&id("state"), law(25)).is_err());
    book.amend(&id("state"), law(8)).unwrap();
}

fn company() -> (Organizations, OrgId) {
    let mut book = Organizations::default();
    add(&mut book, "mill", Kind::Enterprise, None);
    (book, id("mill"))
}

#[test]
fn treatment_penalty_is_proportional_and_does_not_stack_on_retries() {
    let (mut book, m) = company();
    let efficiency = |b: &Organizations| b.live(&m).unwrap().efficiency_bp();
    book.advance(&m, 1, DemandKind::Treatment, Percent(99))
        .unwrap();
    assert_eq!(efficiency(&book), 10_000);
    assert!(book.advance(&m, 1, DemandKind::Power, Percent(50)).is_err());
    for _ in 0..2 {
        book.advance(&m, 1, DemandKind::Treatment, Percent(10))
            .unwrap();
        assert_eq!(efficiency(&book), 6000);
    }
    book.advance(&m, 0, DemandKind::Treatment, Percent(100))
        .unwrap();
    assert_eq!(efficiency(&book), 0);
    book.resolve(&m, 0).unwrap();
    assert_eq!(efficiency(&book), 6000);
    book.resolve(&m, 1).unwrap();
    assert_eq!(efficiency(&book), 10_000);
}

fn alignment(child: &OrgId, leverage: i8) -> Alignment<'_> {
    Alignment {
        child,
        legitimacy: -20,
        ideology: 10,
        economic_leverage: leverage,
    }
}
fn power(book: &mut Organizations, m: &OrgId) {
    book.advance(m, 1, DemandKind::Power, Percent(100)).unwrap();
}
#[test]
fn unarmed_standoff_paralyzes_until_resolved() {
    let (mut book, m) = company();
    let mut stock = BTreeMap::new();
    book.advance(&m, 1, DemandKind::Power, Percent(99)).unwrap();
    assert!(book
        .showdown(&m, 1, &[], &mut stock, None, || panic!())
        .is_err());
    power(&mut book, &m);
    assert!(book.resolve(&m, 1).is_err());
    assert_eq!(
        book.showdown(&m, 1, &[], &mut stock, None, || panic!())
            .unwrap()
            .outcome,
        Outcome::Paralysis
    );
    assert_eq!(book.get(&m).unwrap().efficiency_bp(), 0);
    book.resolve(&m, 1).unwrap();
    assert_eq!(book.get(&m).unwrap().efficiency_bp(), 10_000);
}

#[test]
fn only_armed_side_wins_even_when_force_is_a_grandchild() {
    for (leverage, winner, office) in [(9, Side::Incumbent, 0), (11, Side::Challenger, 1)] {
        let (mut book, m) = company();
        add(&mut book, "branch", Kind::Department, Some("mill"));
        add(&mut book, "unit", Kind::MilitaryUnit, Some("branch"));
        power(&mut book, &m);
        let mut stock = BTreeMap::from([("ore".into(), 100)]);
        let result = book
            .showdown(
                &m,
                1,
                &[alignment(&id("branch"), leverage)],
                &mut stock,
                None,
                || panic!(),
            )
            .unwrap();
        assert_eq!(result.outcome, Outcome::Suppression { winner });
        assert_eq!(book.get(&m).unwrap().ruling_faction(), office);
        assert_eq!(stock["ore"], 100);
        assert_eq!(book.get(&m).unwrap().demand(1), None);
    }
}

#[test]
fn civil_war_reparents_children_detaches_ties_and_conserves_every_asset() {
    let (mut book, m) = company();
    add(&mut book, "east", Kind::MilitaryUnit, Some("mill"));
    add(&mut book, "west", Kind::MilitaryUnit, Some("mill"));
    add(&mut book, "bank", Kind::Enterprise, Some("mill"));
    let (east, west, bank) = (id("east"), id("west"), id("bank"));
    let sides = [
        alignment(&east, 9),
        alignment(&west, 11),
        alignment(&bank, 10),
    ];
    power(&mut book, &m);
    let mut stock = BTreeMap::from([("a".to_owned(), 100), ("b".into(), 101), ("c".into(), 100)]);
    let before = stock.clone();
    for roster in [&sides[..1], &sides[..]] {
        assert!(book
            .showdown(&m, 1, roster, &mut stock, None, || panic!())
            .is_err());
        assert_eq!(stock, before);
        assert_eq!(book.get(&bank).unwrap().parent(), Some(&m));
    }
    let mut draws = [0, 50, 100].into_iter();
    let r = book
        .showdown(
            &m,
            1,
            &sides,
            &mut stock,
            Some(org("new", Kind::Enterprise)),
            || Percent(draws.next().unwrap()),
        )
        .unwrap();
    assert_eq!(
        r.outcome,
        Outcome::CivilWar {
            breakaway: id("new")
        }
    );
    assert_eq!(
        [r.seceded["a"], r.seceded["b"], r.seceded["c"]],
        [36, 40, 44]
    );
    for (asset, units) in before {
        assert_eq!(stock[&asset] + r.seceded[&asset], units);
    }
    assert_eq!(book.get(&west).unwrap().parent(), Some(&id("new")));
    assert_eq!(book.get(&east).unwrap().parent(), Some(&m));
    assert_eq!(book.get(&bank).unwrap().parent(), None);
    assert!(book
        .showdown(&m, 1, &sides, &mut stock, None, || panic!())
        .is_err());
}

fn default_mill(book: &mut Organizations, l: &mut Ledger) {
    book.default_on_debt(&id("mill"), 100, 500, payment(l, "default", 5))
        .unwrap();
}
#[test]
fn private_sale_charges_person_and_closes_window_exactly_once() {
    let (mut book, m) = company();
    let mut l = ledger();
    default_mill(&mut book, &mut l);
    let end = 5 + 30 * MINUTES_PER_DAY;
    assert!(book
        .buy(&m, Buyer::Person("person:poor"), payment(&mut l, "low", 6))
        .is_err());
    assert!(book
        .buy(&m, Buyer::Person("firm:group"), payment(&mut l, "alias", 6))
        .is_err());
    assert_eq!(book.get(&m).unwrap().owner(), &Owner::Independent);
    assert!(!book.liquidate_if_due(&m, end - 1).unwrap());
    book.buy(
        &m,
        Buyer::Person("person:rich"),
        payment(&mut l, "buy", end - 1),
    )
    .unwrap();
    assert_eq!(
        book.get(&m).unwrap().owner(),
        &Owner::Person("person:rich".into())
    );
    assert_eq!(book.get(&m).unwrap().status(), Status::Active);
    assert_eq!(cash(&l, "person:rich"), 2500);
    assert_eq!(cash(&l, "firm:mill"), 1500);
    assert!(book
        .buy(
            &m,
            Buyer::Person("person:rich"),
            payment(&mut l, "again", end)
        )
        .is_err());
    conserved(&l);
}

#[test]
fn expiration_blocks_purchase_and_closes_only_the_estate() {
    let (mut book, m) = company();
    add(&mut book, "branch", Kind::Department, Some("mill"));
    let mut l = ledger();
    default_mill(&mut book, &mut l);
    let end = 5 + 30 * MINUTES_PER_DAY;
    assert!(book
        .buy(
            &m,
            Buyer::Person("person:rich"),
            payment(&mut l, "late", end)
        )
        .is_err());
    assert!(book.liquidate_if_due(&m, end).unwrap());
    assert!(book.get(&m).unwrap().factions().is_empty());
    assert_eq!(book.depth(&id("branch")).unwrap(), 1);
    assert!(book.live(&m).is_err());
    assert!(!book.liquidate_if_due(&m, end).unwrap());
    conserved(&l);
}

#[test]
fn corporate_takeover_checks_whole_subtree_and_cycles_before_payment() {
    let (mut book, m) = company();
    add(&mut book, "tax", Kind::Department, Some("mill"));
    add(&mut book, "group", Kind::Enterprise, None);
    add(&mut book, "branch", Kind::Enterprise, Some("group"));
    let mut l = ledger();
    default_mill(&mut book, &mut l);
    for bad in ["tax", "branch", "mill"] {
        assert!(book
            .buy(&m, Buyer::Organization(&id(bad)), payment(&mut l, "buy", 6))
            .is_err());
        assert_eq!(cash(&l, "firm:mill"), 1000);
    }
    book.buy(
        &m,
        Buyer::Organization(&id("group")),
        payment(&mut l, "buy", 6),
    )
    .unwrap();
    assert_eq!(book.depth(&id("tax")).unwrap(), 3);
    assert_eq!(book.get(&m).unwrap().parent(), Some(&id("group")));
    assert_eq!(cash(&l, "firm:group"), 500);
    conserved(&l);
}

#[test]
fn state_guarantee_uses_treasury_and_only_its_government_can_list() {
    let mut book = Organizations::default();
    let mut l = ledger();
    add(&mut book, "state", Kind::CentralGovernment, None);
    add(&mut book, "foreign", Kind::CentralGovernment, None);
    add(&mut book, "mill", Kind::Enterprise, Some("state"));
    add(&mut book, "branch", Kind::Department, Some("mill"));
    let m = id("mill");
    assert!(book
        .default_on_debt(&m, 100, 500, payment(&mut l, "empty", 1))
        .is_err());
    l.transfer(
        "fund",
        "account:personal:rich",
        "account:treasury:org:state",
        300,
        2,
        "market_levy",
        "tax",
    )
    .unwrap();
    default_mill(&mut book, &mut l);
    assert_eq!(cash(&l, "org:state"), 200);
    assert_eq!(cash(&l, "firm:mill"), 1100);
    assert!(book
        .buy(
            &m,
            Buyer::Person("person:rich"),
            payment(&mut l, "blocked", 6)
        )
        .is_err());
    assert!(book
        .list_for_privatization(&id("foreign"), &m, 700, 6)
        .is_err());
    book.list_for_privatization(&id("state"), &m, 700, 6)
        .unwrap();
    book.buy(
        &m,
        Buyer::Person("person:rich"),
        payment(&mut l, "approved", 7),
    )
    .unwrap();
    assert_eq!(cash(&l, "org:state"), 900);
    assert_eq!(cash(&l, "person:rich"), 2000);
    assert_eq!(book.get(&id("branch")).unwrap().treasury(), None);
    assert_eq!(book.depth(&m).unwrap(), 1);
    conserved(&l);
}

#[test]
fn temporary_leaders_are_owned_only_by_seats_and_destroyed_on_replacement_or_exit() {
    let (mut book, m) = company();
    assert!(book.get(&m).unwrap().seats.is_none());
    let first = book
        .engage(&m, 0, Engagement::Enter, Percent(20), &[], Traits::default)
        .unwrap()
        .clone();
    assert_eq!(
        &first,
        book.engage(&m, 0, Engagement::Enter, Percent(20), &[], || panic!())
            .unwrap()
    );
    book.engage(
        &m,
        1,
        Engagement::Negotiate,
        Percent(20),
        &[],
        Traits::default,
    )
    .unwrap();
    assert_eq!(book.get(&m).unwrap().executive(), Some(&first));
    book.replace_with_player(&m, 0).unwrap();
    assert_eq!(book.get(&m).unwrap().executive(), Some(&Leader::Player));
    assert_ne!(book.get(&m).unwrap().leader(1), Some(&first));
    book.leave(&m).unwrap();
    assert!(book.get(&m).unwrap().seats.is_none());
    assert_ne!(
        book.engage(&m, 0, Engagement::Enter, Percent(20), &[], Traits::default)
            .unwrap(),
        &first
    );
}

#[test]
fn historical_affinity_and_traits_follow_current_context_without_cloning_a_person() {
    let (mut book, m) = company();
    let greed = Traits {
        greed: Percent(80),
        ..Default::default()
    };
    let zeal = Traits {
        zeal: Percent(40),
        gratitude: Percent(40),
        ..Default::default()
    };
    let candidates = [
        HistoricalCandidate {
            person: "person:a",
            ideology: Percent(90),
            traits: greed,
        },
        HistoricalCandidate {
            person: "person:b",
            ideology: Percent(10),
            traits: zeal,
        },
    ];
    let pick = |b: &mut Organizations, slot, alignment| {
        let leader = b
            .engage(
                &m,
                slot,
                Engagement::Negotiate,
                Percent(alignment),
                &candidates,
                || panic!(),
            )
            .unwrap();
        let Leader::Historical { person, .. } = leader else {
            panic!()
        };
        person.clone()
    };
    assert_eq!(pick(&mut book, 0, 10), "person:b");
    assert_eq!(pick(&mut book, 1, 10), "person:a");
    assert!(book.replace_with_player(&m, 0).is_err());
    book.set_discontent(&m, 0, Percent(0)).unwrap();
    let good = book.get(&m).unwrap().efficiency_bp();
    assert!(good > 10_000);
    book.leave(&m).unwrap();
    assert_eq!(pick(&mut book, 0, 90), "person:a");
    assert!(book.get(&m).unwrap().efficiency_bp() < good);
    book.set_discontent(&m, 0, Percent(100)).unwrap();
    let backlash = book.get(&m).unwrap().efficiency_bp();
    assert!(backlash < 10_000);
    book.leave(&m).unwrap();
    assert!(book.get(&m).unwrap().efficiency_bp() > backlash);
}
