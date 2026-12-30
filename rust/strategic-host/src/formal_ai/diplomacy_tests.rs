use super::*;
use crate::{
    formal_bootstrap::{
        finance::{BondOrder, BondPurpose},
        WorldBootstrap,
    },
    formal_clock::MINUTES_PER_DAY,
    negotiation_balance::{Balance, Chip, Pan},
};
use DiplomaticAction::*;
use TreatyKind::*;

const PAIRS: [(&str, &str); 3] = [
    ("organization:gov_german_empire", "organization:gov_kingdom_of_netherlands"),
    ("organization:gov_qing_empire", "organization:gov_korean_empire"),
    ("organization:gov_united_states_1900", "organization:gov_mexican_republic"),
];

fn seed(w: &mut InitialWorld, a: &str, b: &str, decision: DiplomaticAction) {
    w.apply_diplomatic_order(DiplomaticOrder {
        id: w.next_diplomatic_order_id(),
        issuer: a.into(),
        counterparty: b.into(),
        decision,
    })
    .unwrap();
}

fn due(w: &InitialWorld, government: &str) -> i64 {
    w.government_roster().position(|g| g.identity.id == government).unwrap() as i64 % REVIEW_DAYS + 1
}

// Only visit the review dates under test. Each invocation uses the production fiscal,
// diplomatic and enterprise review at the correct world midnight.
fn reviews(w: &mut InitialWorld, dates: BTreeSet<i64>) {
    for day in dates {
        w.clock.advance_minutes((day - w.clock.current_day()) * MINUTES_PER_DAY).unwrap();
        w.review_ai_day().unwrap();
    }
}

fn has(w: &InitialWorld, a: &str, b: &str, kind: TreatyKind) -> bool {
    w.bilateral_relation(a, b).unwrap().treaty_index(kind, a).is_some()
}

#[test]
fn vacancy_blocks_discretionary_diplomacy_but_not_an_adverse_act() {
    use crate::formal_bootstrap::market_party::OrgId;
    use crate::org_core::{OfficeCommand, Percent, Principal};
    let mut w = WorldBootstrap::load().unwrap().create_sovereign("german_empire").unwrap();
    let (government, other) = PAIRS[0];
    let id = OrgId::new(government).unwrap();
    assert!(w.public_works_authorized(government, Some(&w.player)));
    assert!(!w.public_works_authorized(government, None));
    let deputy = w.government_cabinet(government).unwrap().ministers.first().unwrap().clone();
    w.issue_office_command(&id, OfficeCommand::Delegate(Principal::Person(deputy.clone()))).unwrap();
    assert_eq!(w.negotiating_officer(government).unwrap().person, deputy);
    assert!(!w.public_works_authorized(government, None));
    assert!(!w.public_works_authorized(government, Some(&deputy)));
    assert!(w.diplomatic_mandate(government));
    let existing = DiplomaticOrder { id: w.next_diplomatic_order_id(), issuer: government.into(),
        counterparty: other.into(), decision: Conclude { treaty: NonAggression, until_day: None } };
    w.apply_diplomatic_order(existing.clone()).unwrap();
    let offer = DiplomaticOrder { id: w.next_diplomatic_order_id(), issuer: other.into(),
        counterparty: government.into(), decision: Conclude { treaty: Alliance, until_day: None } };
    w.assess_proposal(&offer).unwrap();
    let n = w.org_registry.live(&id).unwrap().factions().len();
    for i in 0..n { w.org_registry.set_discontent(&id, i, Percent::new(100).unwrap()).unwrap(); }
    assert!(!w.diplomatic_mandate(government));
    assert!(w.negotiating_officer(government).is_none());
    assert!(w.government_decision_profile(government).is_none());
    assert!(w.assess_proposal(&offer).is_err());
    assert!(w.apply_diplomatic_order(offer.clone()).is_err());
    assert!(w.apply_diplomatic_order(DiplomaticOrder { id: w.next_diplomatic_order_id(), issuer: government.into(),
        counterparty: other.into(), decision: Conclude { treaty: Embargo, until_day: None } }).is_err());
    w.apply_diplomatic_order(existing).unwrap();
    assert_eq!(w.next_diplomatic_order_id(), offer.id);
    seed(&mut w, other, government, Conclude { treaty: Embargo, until_day: None });
    assert!(has(&w, other, government, Embargo));
    assert!(has(&w, government, other, NonAggression));
    let day = due(&w, government);
    w.clock.advance_minutes(day * MINUTES_PER_DAY).unwrap();
    w.review_diplomacy(day).unwrap();
    assert!(w.diplomatic_events().iter().filter(|e| e.minute == day * MINUTES_PER_DAY)
        .all(|e| e.order.issuer != government));
    for i in 0..n { w.org_registry.set_discontent(&id, i, Percent::new(0).unwrap()).unwrap(); }
    assert!(w.diplomatic_mandate(government));
    w.assess_proposal(&DiplomaticOrder { id: w.next_diplomatic_order_id(), ..offer }).unwrap();
}

#[test]
fn three_continents_conclude_alliances_and_directional_embargoes() {
    let bootstrap = WorldBootstrap::load().unwrap();
    for (score, expected) in [(85, Alliance), (-60, Embargo)] {
        let mut w = bootstrap.create("empire_of_japan").unwrap();
        let borders = w.ai_calendar.borders.current(&w);
        for (a, b) in PAIRS {
            assert!(borders[a].contains(b), "{a} / {b}");
            seed(&mut w, a, b, SetRelation { score });
        }
        assert!(!borders[PAIRS[0].0].contains(PAIRS[2].0));
        let days: BTreeSet<_> = PAIRS.map(|(a, _)| due(&w, a)).into();
        reviews(&mut w, days.clone());
        if expected == Embargo {
            // The historical opening now gives Germany a stronger French rivalry
            // (-65) than this Dutch fixture (-60). Production AI chooses one action
            // per review: verify that priority, then let it address the Dutch pair.
            assert!(has(&w, PAIRS[0].0, "organization:gov_country_fra", Embargo));
            assert!(!has(&w, PAIRS[0].0, PAIRS[0].1, Embargo));
            reviews(&mut w, days.iter().map(|day| day + REVIEW_DAYS).collect());
        }
        for (a, b) in PAIRS {
            assert!(has(&w, a, b, expected), "{a} / {b} / {expected:?}");
            assert!(w.diplomatic_events().iter().any(|e| e.order.id.starts_with("ai_diplomacy_")
                && (e.order.issuer == a && e.order.counterparty == b
                    || expected == Alliance && e.order.issuer == b && e.order.counterparty == a)
                && matches!(e.order.decision, Conclude { treaty, .. } if treaty == expected)));
        }
    }
}

#[test]
fn three_continents_apply_economic_embargo_and_negotiate_peace_after_war_weariness() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let mut w = bootstrap.create("empire_of_japan").unwrap();
    for (a, b) in PAIRS {
        seed(&mut w, a, b, SetRelation { score: -95 });
    }
    let dates: BTreeSet<_> = PAIRS.iter().map(|(a, _)| due(&w, a)).collect();
    reviews(&mut w, dates.clone());
    for (a, b) in PAIRS {
        let relation = w.bilateral_relation(a, b).unwrap();
        assert_eq!(relation.conflict, Conflict::Peace, "{a} / {b}");
        assert!(relation.crisis.is_some(), "{a} / {b}");
    }
    reviews(&mut w, dates.iter().map(|&day| day + REVIEW_DAYS).collect());
    for (a, b) in PAIRS {
        assert_eq!(w.bilateral_relation(a, b).unwrap().conflict, Conflict::War, "{a} / {b}");
    }
    reviews(&mut w, dates.iter().map(|&day| day + 2 * REVIEW_DAYS).collect());
    for (a, b) in PAIRS {
        assert!(w.trade_restrictions(a, b).unwrap().embargo, "{a} / {b}");
        assert!(!has(&w, a, b, Blockade), "diplomatic AI must not invent sea control");
    }
    reviews(&mut w, dates.iter().map(|&day| day + 4 * REVIEW_DAYS).collect());
    for (a, b) in PAIRS {
        assert!(matches!(w.bilateral_relation(a, b).unwrap().conflict, Conflict::Armistice { .. }), "{a} / {b}");
    }
    reviews(&mut w, dates.iter().map(|&day| day + 5 * REVIEW_DAYS).collect());
    for (a, b) in PAIRS {
        assert_eq!(w.bilateral_relation(a, b).unwrap().conflict, Conflict::Peace);
        assert!(!has(&w, a, b, Blockade));
        assert!(w.diplomatic_events().iter().any(|e| e.order.id.starts_with("ai_diplomacy_")
            && e.order.issuer == a
            && e.order.counterparty == b
            && matches!(e.order.decision, MakePeace { .. })));
    }
}

fn fund(w: &mut InitialWorld, government: &str) {
    w.issue_government_bond(BondOrder {
        id: "working_capital".into(),
        government: government.into(),
        investor: "firm:opening_paris_workshop".into(),
        purpose: BondPurpose::Construction,
        principal: 1000,
        coupon_bp: 100,
        period_days: 90,
        periods: 1,
    })
    .unwrap();
}

fn single_chip(valuation: ChipSensitivity, kind: ChipKind) -> bool {
    let mut scale = Balance::new();
    scale.add(Pan::Right, Chip { kind, weight: 10., label: "term".into() }).unwrap();
    scale.accepts_offer(Pan::Right, valuation, 13.)
}

#[test]
fn midnight_decision_replays_and_ai_requires_the_players_assent() {
    let b = WorldBootstrap::load().unwrap();
    let mut w = b.create("empire_of_japan").unwrap();
    let a = "organization:gov_argentina_1900";
    let b_party = "organization:gov_uruguay_1900";
    seed(&mut w, a, b_party, SetRelation { score: 95 });
    assert_eq!(due(&w, a), 1);
    w.advance_migrated_domains(MINUTES_PER_DAY - 1, &BTreeMap::new()).unwrap();
    assert!(!has(&w, a, b_party, Alliance));
    let mut resumed = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    for world in [&mut w, &mut resumed] {
        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        assert!(has(world, a, b_party, Alliance));
    }
    assert_eq!(w.snapshot()["diplomacy_checkpoint"], resumed.snapshot()["diplomacy_checkpoint"]);
    let restored = b.restore_native(serde_json::from_value(w.snapshot()).unwrap()).unwrap();
    assert_eq!(restored.bilateral_relation(a, b_party), w.bilateral_relation(a, b_party));

    w.player = "person:historical_william_mckinley".into();
    let (usa, mexico) = PAIRS[2];
    assert!(w.player_directs(usa));
    seed(&mut w, usa, mexico, SetRelation { score: 95 });
    let dates = [due(&w, usa), due(&w, mexico)].into();
    reviews(&mut w, dates);
    assert!(!has(&w, usa, mexico, Alliance));
    assert!(!w
        .diplomatic_events()
        .iter()
        .any(|event| event.order.id.starts_with("ai_diplomacy_") && event.order.issuer == usa));
}

#[test]
fn four_chip_kinds_change_deals_for_actual_governments() {
    use ChipKind::*;
    let mut w = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
    let (strong, weak) = PAIRS[2];
    let claimant = "organization:gov_orange_free_state";
    let peer = "organization:gov_south_african_republic";
    let stable = w.negotiation_sensitivity(strong, weak).unwrap();
    for kind in [Material, PowerPromissory, IdeologyResonance, LeverageThreat] {
        assert!(!single_chip(stable, kind), "{kind:?}");
    }
    let insecure = w.negotiation_sensitivity(claimant, peer).unwrap();
    assert!(single_chip(insecure, PowerPromissory));
    assert!(single_chip(insecure, IdeologyResonance));
    assert!(single_chip(w.negotiation_sensitivity(weak, strong).unwrap(), LeverageThreat));
    fund(&mut w, strong);
    let account = w.ledger.default_account(strong).unwrap().account_id.to_owned();
    w.ledger.reserve("budget_commitment", &account, 900).unwrap();
    assert!(single_chip(w.negotiation_sensitivity(strong, weak).unwrap(), Material));
}

#[test]
fn registered_armies_reverse_the_same_threat_offer_after_recruitment() {
    use crate::administrative::AdministrativeOpening;
    use crate::formal_bootstrap::organization_registration::historical_offices;
    use serde_json::json;

    let britain = "organization:gov_british_isles_1900";
    let usa = PAIRS[2].0;
    let mut bootstrap = WorldBootstrap::load().unwrap();
    // The source checkout omits the released regional map. Bind the two recruitment
    // sites to their opening owners using the same administrative decoder as the game.
    let london = historical_offices().unwrap().iter().find(|o| o.seat == "place:london").unwrap();
    let district = bootstrap.organization_directory.office_seats[london.seat].0;
    let new_york = "administrative_region:newberry_us_ny_state";
    let regions = json!({
        "admin": [
            {"id":london.district, "admin_id":district, "level":2},
            {"id":new_york, "admin_id":9671, "level":2}
        ],
        "admin_state": [
            {"region_id":london.district, "admin_id":district, "state":{"controlling_government_org_id":britain, "occupation":"unoccupied"}},
            {"region_id":new_york, "admin_id":9671, "state":{"controlling_government_org_id":usa, "occupation":"unoccupied"}}
        ],
        "administrative_places": {"place:london":district, "place:new_york":9671}
    });
    bootstrap.administrative_opening =
        AdministrativeOpening::decode(&serde_json::to_vec(&regions).unwrap()).unwrap().into();
    let mut w = bootstrap.create("empire_of_japan").unwrap();
    let accepts = |w: &InitialWorld, target, sender| {
        single_chip(w.negotiation_sensitivity(target, sender).unwrap(), ChipKind::LeverageThreat)
    };
    for country in [britain, usa] {
        crate::formal_bootstrap::army::settle_opening_fronts(&mut w, country);
    }
    let opening = accepts(&w, britain, usa);
    w.recruit_army("army:london", britain, "place:london", 40, 50).unwrap();
    assert_eq!(accepts(&w, britain, usa), opening);
    w.recruit_army("army:new_york", usa, "place:new_york", 100, 5).unwrap();
    assert!(accepts(&w, britain, usa));
    assert!(!accepts(&w, usa, britain));
    w.recruit_army("army:london_reserve", britain, "place:london", 115, 50).unwrap();
    assert!(!accepts(&w, britain, usa));
    assert!(accepts(&w, usa, britain));
}

#[test]
fn recipient_can_decline_the_same_trade_offer_and_pacts_protect_neighbors() {
    let bootstrap = WorldBootstrap::load().unwrap();
    let proposer = "organization:gov_sultanate_of_zanzibar";
    let recipient = "organization:gov_swiss_confederation";
    for constrained in [false, true] {
        let mut w = bootstrap.create("empire_of_japan").unwrap();
        seed(&mut w, proposer, recipient, SetRelation { score: 20 });
        fund(&mut w, recipient);
        if constrained {
            let account = w.ledger.default_account(recipient).unwrap().account_id.to_owned();
            w.ledger.reserve("budget_commitment", &account, 900).unwrap();
        }
        let (strong, weak) = PAIRS[2];
        seed(&mut w, strong, weak, SetRelation { score: 40 });
        let date = due(&w, strong);
        reviews(&mut w, [date].into());
        assert!(has(&w, strong, weak, NonAggression));
        seed(&mut w, strong, weak, SetRelation { score: -95 });
        let next = due(&w, proposer) + REVIEW_DAYS;
        let again = date + REVIEW_DAYS;
        reviews(&mut w, [next, again].into());
        assert_eq!(
            has(&w, proposer, recipient, TradeAgreement),
            constrained,
            "valuation {:?}; orders {:?}",
            w.negotiation_sensitivity(recipient, proposer),
            w.diplomatic_events().iter().filter(|e| e.order.issuer == proposer).map(|e| &e.order).collect::<Vec<_>>()
        );
        assert_eq!(w.bilateral_relation(strong, weak).unwrap().conflict, Conflict::Peace);
    }
}
