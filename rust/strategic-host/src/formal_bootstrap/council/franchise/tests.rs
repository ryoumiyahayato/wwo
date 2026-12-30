use super::*;
use crate::formal_bootstrap::WorldBootstrap;
use crate::formal_clock::MINUTES_PER_DAY;
use crate::transport::ModeSet;

// Pick a nearby residential station on the other side of the border from
// the live network. Use the regular fare, scheduled arrival and world clock.
fn cross_border(w: &mut InitialWorld, polity: &str) -> io::Result<()> {
    let [x, y] = w.place_coordinates(w.last_station()).expect("opening station");
    let mut destinations = w.transport_destinations().filter_map(|place| {
        if w.transport().unit_at(place) != Some(polity) || !w.can_reside_at(place) { return None; }
        if w.population.parent_unit(w.residence_unit_at(place)?) != Some(polity) { return None; }
        let district = w.character_location_at(place).admin_id.or_else(||
            w.administrative_opening.station_district(w.transport(), place))?;
        if w.district_government_scaffold(district)?.polity != polity { return None; }
        let [lon, lat] = w.place_coordinates(place)?;
        let distance = ((lon - x) * y.to_radians().cos()).powi(2) + (lat - y).powi(2);
        Some((distance, place.to_owned()))
    }).collect::<Vec<_>>();
    destinations.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let plan = destinations.into_iter().find_map(|(_, place)| {
        let plan = w.quote_player_travel(&place, ModeSet::ALL).ok()?;
        (w.can_reside_at(&plan.route().to) && w.balance()?.available >= plan.fare_centimes())
            .then_some(plan)
    }).ok_or_else(|| invalid(format!("无可负担的跨境客运线路至 {polity}")))?;
    let minutes = plan.arrival_minute() - w.clock.snapshot().total_minutes;
    let destination = plan.route().to.clone();
    w.depart_player(plan)?;
    w.advance_migrated_domains(minutes, &BTreeMap::new())?;
    assert_eq!(w.player_current_place(), Some(destination.as_str()));
    assert!(w.can_move_player_home());
    Ok(())
}

#[test]
fn bank_rescue_preserves_subscription_votes_after_reload() -> io::Result<()> {
    let data = WorldBootstrap::load()?;
    let mut w = data.create("united_states_1900")?;
    let id = OrgId::new("organization:civic_us_morgan")?;
    let treasury = "organization:gov_united_states_1900";
    let subscriber = w.named_people().find(|p| w.ledger.default_account(p)
        .is_some_and(|a| a.available >= 2_000)).unwrap().to_owned();
    w.subscribe_bank_capital("franchise_subscription", id.as_str(), &subscriber, 2_000)?;
    let before = w.constituency(&id, Power::Capital);
    assert!(before.iter().any(|(p, n)| p == &Principal::Person(subscriber.clone()) && *n >= 2_000));
    let paid = w.private_credit().banks[id.as_str()].capital_paid;
    let public_cash = w.ledger.default_account(treasury).unwrap().available;
    assert!(public_cash >= 1, "rescue requires funded opening treasury cash");
    w.rescue_commercial_bank("franchise_rescue", id.as_str(), treasury, 1)?;
    assert_eq!(w.ledger.default_account(treasury).unwrap().available, public_cash - 1);
    assert_eq!(w.private_credit().banks[id.as_str()].capital_paid, paid + 1);
    assert_eq!(w.constituency(&id, Power::Capital), before);
    let restored = data.restore_native(serde_json::from_value(w.snapshot())?)?;
    assert_eq!(restored.constituency(&id, Power::Capital), before);
    Ok(())
}

#[test]
fn canada_resident_mandate_ends_on_resettlement_not_travel() -> io::Result<()> {
    let data = WorldBootstrap::load()?;
    let canada = "dominion_of_canada";
    let mut w = data.create(canada)?;
    let actor = w.player.clone();
    let id = OrgId::new("organization:gov_dominion_of_canada")?;
    let parent = w.org_registry.live(&id)?.parent().expect("Canadian home rule").clone();
    let measure = Measure::Affiliation { other: parent.as_str().into(), action: AffiliationAction::Withdraw };
    let principal = Principal::Person(actor.clone());
    let bloc = Principal::Faction(1);
    assert!(w.domiciled_elector(&id, &actor));
    assert!(w.council_member(&id, &actor));
    assert!(w.player_voices(&id, Power::Members).is_empty());
    w.support_faction(&id, Some(1))?;
    w.join_faction(&id, Some(1))?;
    assert!(w.propose_organization_measure(&id, 1, measure.clone()).is_err());
    assert!(!w.office_candidates(&id).contains(&principal));

    w.advance_migrated_domains(7 * MINUTES_PER_DAY, &BTreeMap::new())?;
    let offer = Negotiation { counterpart: bloc.clone(), faction: 1, return_vote: None,
        days: 90, dues: 0, request: Request::Representation };
    w.settle_council_offer(&id, offer.clone())?;
    assert!(w.office_candidates(&id).contains(&principal));
    assert!(w.player_voices(&id, Power::Members).iter().any(|(p, _)| p == &bloc));

    // Win a real term before moving. If the office itself were sufficient
    // for requalification, migration could never remove this mandate.
    let election = w.propose_organization_measure(&id, 1, Measure::Appoint(principal.clone()))?;
    w.advance_migrated_domains(DRAFT_DAYS * MINUTES_PER_DAY, &BTreeMap::new())?;
    w.cast_organization_vote(&id, election, bloc.clone(), Ballot::Support)?;
    w.advance_migrated_domains((REVIEW_DAYS + 1) * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, election)?.stage, Stage::Completed);
    assert!(w.org_registry.office_held_by(&id, &actor));
    let mandate = w.participation(&id, &actor);

    cross_border(&mut w, "united_states_1900")?;
    assert!(w.domiciled_elector(&id, &actor));
    assert!(w.org_registry.office_held_by(&id, &actor));
    assert_eq!(w.participation(&id, &actor), mandate);
    let n = w.propose_organization_measure(&id, 1, measure.clone())?;
    w.advance_migrated_domains(DRAFT_DAYS * MINUTES_PER_DAY, &BTreeMap::new())?;
    assert_eq!(w.motion(&id, n)?.basis, Power::Members);
    w.cast_organization_vote(&id, n, bloc.clone(), Ballot::Support)?;
    assert!(w.motion(&id, n)?.stances.iter().any(|s| s.author.as_ref() == Some(&actor)));

    w.move_player_home()?;
    assert!(!w.council_member(&id, &actor));
    assert!(!w.org_registry.office_held_by(&id, &actor));
    assert_eq!(w.motion(&id, election)?.stage, Stage::Completed);
    assert!(!w.office_candidates(&id).contains(&principal));
    assert!(!w.represents_faction(&id, 1, &actor));
    assert!(!w.org_registry.councils.sessions[&id].participation.contains_key(&actor));
    assert!(!w.motion(&id, n)?.stances.iter().any(|s| s.author.as_ref() == Some(&actor)));
    assert!(w.cast_organization_vote(&id, n, bloc, Ballot::Oppose).is_err());
    assert!(w.support_faction(&id, Some(0)).is_err());
    w.validate_councils()?;
    w.validate_offices()?;

    cross_border(&mut w, canada)?;
    assert!(!w.domiciled_elector(&id, &actor));
    assert!(w.join_faction(&id, Some(1)).is_err());
    w.move_player_home()?;
    assert!(w.domiciled_elector(&id, &actor));
    assert!(!w.org_registry.office_held_by(&id, &actor));
    let returned = w.participation(&id, &actor);
    assert_eq!(returned.joined_day, None);
    assert_eq!(returned.representative_until, 0);
    assert_eq!(returned.chair_until, 0);
    assert!(w.player_voices(&id, Power::Members).is_empty());
    if mandate.pledged_until > w.clock.current_day() {
        assert_eq!(returned.support, Some(1));
        assert_eq!(returned.pledged_until, mandate.pledged_until);
        assert!(w.support_faction(&id, None).is_err());
    } else {
        assert_eq!(returned, Participation::default());
        w.support_faction(&id, Some(1))?;
    }
    w.join_faction(&id, Some(1))?;
    assert!(w.settle_council_offer(&id, offer).is_err());
    assert!(w.propose_organization_measure(&id, 1, measure).is_err());
    w.validate_councils()
}
