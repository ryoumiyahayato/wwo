use super::super::{lifecycle::Charter, FundPayment};
use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use std::collections::BTreeSet;
use PolicyAction::*;

const BASE: Policy = [2000, 1500, 4500, 3000];
const MARKET: Market = Market { staple_before_duty: 100, normal_landed: 120 };
const GROUP: Group = Group { class: Class::Wage, people: 10003, culture: 80, faith: 80 };
const RULES: AssemblyRules = AssemblyRules {
    classes: [Exposure { tax_tolerance: 1500, staple_share: 7000 }; 5],
    low: [125, 200, 1500, 1800],
    high: [4500, 5500, 9000, 7000],
    step: [55, 100, 75, 80],
    fees: [29, 17, 23, 11],
    campaign_gain: 180,
    absence_bp: 2500,
    influence: [4, 2, 1],
    shock_cap_bp: 30_000,
};
const PLATFORM: Platform = Platform { program: BASE, appeal: [340, 520, 410, 750, 880], culture: 80, faith: 80 };
const SHOP: &str = "organization:opening_paris_workshop";

fn register(world: &mut InitialWorld, key: &str, kind: OrganizationKind, legality: CivicLegality, fee: i64) -> String {
    let player = world.player.clone();
    let loc = world.character_location(&player).unwrap();
    let gov = world.government_scaffold_for_polity(loc.polity_id.unwrap()).unwrap();
    let registration = CivicRegistration {
        anchor: gov.anchor,
        place: loc.place.into(),
        name: key.into(),
        kind,
        legality,
        charter: Charter {
            quorum: 1,
            entry_fee: fee,
            daily_capacity: 1,
            split_bp: 3000,
            reunion_bp: 1000,
            persistence: 2,
        },
        platform: PLATFORM,
    };
    let key = world.register_civic_network(key, registration, BTreeSet::from([player])).unwrap();
    world.civic_chapters(&key).next().unwrap().0.into()
}

fn officer(world: &InitialWorld) -> (GovernmentAnchor, String) {
    let gov = world
        .government_scaffold_for_polity(world.character_location(&world.player).unwrap().polity_id.unwrap())
        .unwrap();
    (gov.anchor, world.government_cabinet(&gov.organization).unwrap().members().next().unwrap().into())
}

#[test]
fn monthly_hearing_counts_a_resident_once_and_does_not_enact_the_platform() -> io::Result<()> {
    let b = WorldBootstrap::load()?;
    let mut w = b.create("british_isles_1900")?;
    let (anchor, signer) = officer(&w);
    let gov = w.government_scaffold(anchor).unwrap().organization.clone();
    let first = register(&mut w, "borough", OrganizationKind::PoliticalParty, CivicLegality::Legal, 5);
    let second = register(&mut w, "federation", OrganizationKind::ParliamentaryFaction, CivicLegality::Legal, 5);
    assert!(w.change_civic_credential(&gov, &first, true).is_err());
    assert!(w.civic_credentials(&gov).is_empty());
    for id in [&first, &second] { w.set_civic_mandate(id, &signer, true)?; }
    assert!(w.last_policy_session(anchor).is_none());
    for _ in 0..28 { w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?; }
    let report = w.last_policy_session(anchor).expect("no hearing on the commercial close").clone();
    assert_eq!(w.chapter_hearing_day(anchor), Some(28));
    assert_eq!((report.population, report.represented, report.voting, report.fees_paid), (1, 1, 1, 0));
    assert_eq!(report.support[&first] + report.support[&second], 1);
    let law = w.statutory_rates(&gov).unwrap();
    assert_ne!(law.import_bp, BASE[0]);
    assert_ne!(law.domestic_bp, BASE[1]);
    w.set_civic_mandate(&first, &signer, false)?;
    w.review_chapter_hearings(28)?;
    assert_eq!(w.last_policy_session(anchor), Some(&report));
    assert_eq!(w.statutory_rates(&gov), Some(law));
    w.validate_policy_sessions()?;
    Ok(())
}

#[test]
fn mandates_paid_actions_and_proposals_use_native_cash_and_restore() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut world = bootstrap.create("british_isles_1900").unwrap();
    let before = world.ledger.cash_conservation();
    let (anchor, officer) = officer(&world);
    let p = world.player.clone();
    let party = register(&mut world, "party", OrganizationKind::PoliticalParty, CivicLegality::Legal, 30);
    let faction = register(&mut world, "caucus", OrganizationKind::ParliamentaryFaction, CivicLegality::Legal, 30);
    let guild = register(&mut world, "society", OrganizationKind::SecretSociety, CivicLegality::Legal, 30);
    let network = register(&mut world, "press", OrganizationKind::Underground, CivicLegality::Underground, 30);
    assert!(world.set_civic_mandate(&party, &p, true).is_err());
    for id in [&party, &faction] {
        world.set_civic_mandate(id, &officer, true).unwrap();
    }
    for id in [&guild, &network] {
        assert!(world.set_civic_mandate(id, &officer, true).is_err());
    }
    assert!(world.propose_civic_policy(&party, &officer, [0; 4]).is_err());
    let mut proposal = BASE;
    proposal[0] = 10_001;
    assert!(world.propose_civic_policy(&party, &p, proposal).is_err());
    assert!(world.propose_civic_policy(&party, &p, [0; 4]).is_err());
    assert!(world.propose_civic_policy(&party, &p, BASE).is_err());
    proposal[0] = 1750;
    world.propose_civic_policy(&party, &p, proposal).unwrap();
    let id = crate::formal_bootstrap::market_party::OrgId::new(party.as_str()).unwrap();
    let motion = world.organization_motions(&id).last().unwrap().number;
    assert_eq!(world.civic_chapter(&party).unwrap().platform.program, BASE);
    assert!(world.propose_civic_policy(&party, &p, proposal).is_err());
    world.post_organization_payment("dues", &party, &p, 9, FundPayment::Dues).unwrap();
    assert!(world.post_organization_payment("outside", &party, &officer, 1, FundPayment::Dues).is_err());
    let orders = [
        PolicyOrder { organization: &party, coordinator: &p, action: Campaign },
        PolicyOrder { organization: &faction, coordinator: &p, action: Whip },
        PolicyOrder { organization: &guild, coordinator: &p, action: Lobby(party.clone()) },
        PolicyOrder { organization: &network, coordinator: &p, action: Bulletin },
    ];
    let firm = world.organization(SHOP).unwrap().firm.clone().unwrap();
    let sales = world.ledger.default_account(&firm).unwrap().cash;
    let report = world.hold_policy_session(anchor, BASE, RULES, &[GROUP], MARKET, Some(SHOP), &orders).unwrap();
    assert_eq!(report.fees_paid, 80);
    assert_eq!(report.voting, report.represented);
    assert_eq!(report.voting + report.support[&guild] + report.support[&network], GROUP.people);
    assert!(report.support[&party] > report.support[&faction]);
    assert_eq!(report.policy, BASE, "a draft cannot change the represented position");
    assert_eq!(world.organization_fund(&party).unwrap().cash, 10);
    assert_eq!(world.ledger.default_account(&firm).unwrap().cash, sales + 80);
    assert_eq!(world.ledger.cash_conservation(), before);
    let mut saved = world.snapshot();
    let mut restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
    assert!(restored.snapshot() == saved);
    assert_eq!(restored.last_policy_session(anchor), Some(&report));
    assert!(restored.hold_policy_session(anchor, report.policy, RULES, &[GROUP], MARKET, None, &[]).is_err());
    saved["organization_members"]["assemblies"][anchor.0.to_string()]["report"]["voting"] = 1.into();
    assert!(bootstrap.restore_native(serde_json::from_value(saved).unwrap()).is_err());
    restored.advance_migrated_domains(6 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(restored.organization_motions(&id).iter().find(|m|m.number == motion).unwrap().stage,
        crate::formal_bootstrap::council::Stage::Approved);
    assert_eq!(restored.civic_chapter(&party).unwrap().platform.program, BASE);
    restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
    assert_eq!(restored.civic_chapter(&party).unwrap().platform.program, proposal);
    let next = restored.hold_policy_session(anchor, BASE, RULES, &[GROUP], MARKET, None, &[]).unwrap();
    assert_eq!(next.policy,[1945, BASE[1], BASE[2], BASE[3]]);
    assert_eq!(restored.ledger.cash_conservation().0, restored.ledger.cash_conservation().1);
}

#[test]
fn invalid_or_underfunded_orders_leave_the_whole_session_unposted() {
    let mut world = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
    let (anchor, officer) = officer(&world);
    let p = world.player.clone();
    let a = register(&mut world, "a", OrganizationKind::PoliticalParty, CivicLegality::Legal, 29);
    let b = register(&mut world, "b", OrganizationKind::PoliticalParty, CivicLegality::Legal, 29);
    world.post_organization_payment("hold", &b, &p, 1, FundPayment::Reserve).unwrap();
    let prior = world.ledger.snapshot();
    for (id, actor, action) in [
        (&b, &p, Campaign),
        (&a, &p, Campaign),
        (&b, &officer, Campaign),
        (&b, &p, Whip),
        (&b, &p, Lobby(a.clone())),
        (&b, &p, Bulletin),
    ] {
        let orders = [
            PolicyOrder { organization: &a, coordinator: &p, action: Campaign },
            PolicyOrder { organization: id, coordinator: actor, action },
        ];
        assert!(world.hold_policy_session(anchor, BASE, RULES, &[GROUP], MARKET, Some(SHOP), &orders).is_err());
    }
    assert!(world
        .hold_policy_session(anchor, BASE, RULES, &[GROUP], Market { normal_landed: 0, ..MARKET }, None, &[])
        .is_err());
    assert!(world.last_policy_session(anchor).is_none());
    assert!(world.ledger.snapshot() == prior);
    let report = world.hold_policy_session(anchor, BASE, RULES, &[GROUP], MARKET, None, &[]).unwrap();
    assert_eq!((report.represented, report.voting, report.policy), (0, 0, BASE));
}

fn poll(group: Group, tax: u16, price: u64) -> u64 {
    let bloc = Bloc {
        kind: OrganizationKind::PoliticalParty,
        legality: CivicLegality::Legal,
        platform: PLATFORM,
        mandate: None,
        action: None,
    };
    let relief = Bloc {
        platform: Platform {
            program: [200, 300, 6800, 5900],
            appeal: [650, 450, 510, 200, 160],
            culture: 160,
            faith: 160,
        },
        ..bloc.clone()
    };
    Ballot {
        rules: RULES,
        opening: [2000, tax, 4500, 3000],
        market: Market { staple_before_duty: price, ..MARKET },
        groups: vec![group],
        blocs: BTreeMap::from([("a".into(), bloc), ("b".into(), relief)]),
    }
    .vote()
    .unwrap()
    .support["b"]
}

#[test]
fn taxes_staples_class_culture_and_faith_change_support_for_relief() {
    let support = poll(GROUP, 1500, 100);
    assert!(poll(GROUP, 4500, 100) > support);
    assert!(poll(GROUP, 1500, 350) > support);
    assert!(poll(Group { culture: 160, ..GROUP }, 1500, 100) > support);
    assert!(poll(Group { faith: 160, ..GROUP }, 1500, 100) > support);
    assert!(poll(Group { class: Class::Owner, ..GROUP }, 1500, 100) < support);
}

#[test]
fn full_width_coalescing_and_stable_ties_conserve_people() {
    let bloc = Bloc {
        kind: OrganizationKind::PoliticalParty,
        legality: CivicLegality::Legal,
        platform: PLATFORM,
        mandate: None,
        action: None,
    };
    let mut ballot = Ballot {
        rules: RULES,
        opening: BASE,
        market: MARKET,
        groups: vec![],
        blocs: BTreeMap::from([("b".into(), bloc.clone()), ("a".into(), bloc)]),
    };
    for n in [1, 2, 101, (1 << 54) + 1, u64::MAX] {
        ballot.groups = coalesce(&[Group { people: 1, ..GROUP }, Group { people: n - 1, ..GROUP }]).unwrap();
        let report = ballot.vote().unwrap();
        assert_eq!((report.support["a"], report.support["b"]), (n / 2 + n % 2, n / 2));
    }
    assert!(coalesce(&[Group { people: u64::MAX, ..GROUP }, GROUP]).is_err());
    ballot.groups.push(Group { class: Class::Merchant, ..GROUP });
    assert!(ballot.vote().is_err());
}

#[test]
fn three_continents_can_vote_and_retire_without_creating_cash() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut continents = BTreeSet::new();
    for polity in ["british_isles_1900", "empire_of_japan", "united_states_1900"] {
        let mut world = bootstrap.create(polity).unwrap();
        let (anchor, actor) = officer(&world);
        let gov = world.government_scaffold(anchor).unwrap();
        continents.insert(
            world.organization_directory.civic.values().find(|o| o.polity == gov.polity).unwrap().continent.clone(),
        );
        let before = world.ledger.cash_conservation();
        let party = register(&mut world, "equal", OrganizationKind::PoliticalParty, CivicLegality::Legal, 10);
        world.set_civic_mandate(&party, &actor, true).unwrap();
        let player = world.player.clone();
        assert!(world.propose_civic_policy(&party, &player, [10_000; 4]).is_err());
        let platform = [1750, 1250, 4750, 3250];
        for axis in 0..4 {
            let mut change = BASE;
            change[axis] = platform[axis];
            world.propose_civic_policy(&party, &player, change).unwrap();
        }
        assert_eq!(world.civic_chapter(&party).unwrap().platform.program, BASE);
        assert_eq!(world.ledger.cash_conservation(), before);
        world.advance_migrated_domains(7 * MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.civic_chapter(&party).unwrap().platform.program, platform);
        let before = world.ledger.cash_conservation();
        assert_eq!(before.0, before.1);
        let r = world.hold_policy_session(anchor, BASE, RULES, &[GROUP], MARKET, None, &[]).unwrap();
        assert_eq!(r.voting, GROUP.people);
        assert_eq!(r.policy, [1945, 1400, 4575, 3080]);
        world.leave_local_association(&party).unwrap();
        assert_eq!(world.organization_fund(&party).unwrap().cash, 0);
        assert_eq!(world.ledger.cash_conservation(), before);
        assert_eq!(world.government_scaffolds().filter(|g| world.last_policy_session(g.anchor).is_some()).count(), 1);
    }
    assert_eq!(continents.len(), 3);
}

#[test]
fn delegations_move_stances_without_seats_and_whips_only_restore_attendance() {
    let faction = Bloc {
        kind: OrganizationKind::ParliamentaryFaction,
        legality: CivicLegality::Legal,
        platform: PLATFORM,
        mandate: Some(Mandate { officer: "chair".into(), minute: 0, history: 0 }),
        action: None,
    };
    let guild = Bloc {
        kind: OrganizationKind::Syndicate,
        legality: CivicLegality::Legal,
        mandate: None,
        platform: Platform { program: [3100, 1500, 3000, 2400], ..PLATFORM },
        action: None,
    };
    let press = Bloc {
        kind: OrganizationKind::PoliticalParty,
        legality: CivicLegality::SemiLegal,
        mandate: None,
        platform: Platform { program: [1000, 1500, 7500, 5500], ..PLATFORM },
        action: None,
    };
    let mut ballot = Ballot {
        rules: RULES,
        opening: BASE,
        market: MARKET,
        groups: vec![GROUP],
        blocs: BTreeMap::from([("a".into(), faction), ("b".into(), guild), ("c".into(), press)]),
    };
    let first = ballot.vote().unwrap();
    assert_eq!(first.policy, BASE);
    assert!(first.voting < first.represented);
    ballot.blocs.get_mut("b").unwrap().action = Some(Lobby("c".into()));
    assert!(ballot.vote().is_err());
    ballot.blocs.get_mut("b").unwrap().action = Some(Lobby("a".into()));
    let lobbied = ballot.vote().unwrap();
    assert_eq!(lobbied.support, first.support);
    assert_eq!(lobbied.voting, first.voting);
    assert!(lobbied.policy[0] > BASE[0] && lobbied.policy[2] < BASE[2]);
    ballot.blocs.get_mut("b").unwrap().action = None;
    ballot.blocs.get_mut("c").unwrap().action = Some(Bulletin);
    ballot.blocs.get_mut("a").unwrap().action = Some(Whip);
    let whipped = ballot.vote().unwrap();
    assert_eq!(whipped.support, first.support);
    assert_eq!(whipped.voting, first.represented);
    assert_eq!(whipped.voting, first.support["a"]);
    assert!(whipped.policy[2] > BASE[2] && whipped.policy[3] > BASE[3]);
}
