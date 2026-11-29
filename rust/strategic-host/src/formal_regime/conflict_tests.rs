use super::*;
use crate::administrative::AdministrativeOpening;
use crate::formal_bootstrap::WorldBootstrap;
use serde_json::json;
use std::sync::Arc;

// Registered historical districts and regional-release IDs. The resource-free
// test checkout needs two active districts per polity for a partial #313 split.
const DISTRICTS: [(u16, &str, &str); 6] = [
    (531, "administrative_region:gb_historic_surrey", "british_isles_1900"),
    (1259, "administrative_region:uk_irish_administrative_county_galway", "british_isles_1900"),
    (9544, "administrative_region:codh_jp_13", "empire_of_japan"),
    (4957, "modern_admin1_fallback:JPN-1860:empire_of_japan", "empire_of_japan"),
    (9643, "administrative_region:newberry_us_dc", "united_states_1900"),
    (8964, "modern_admin1_fallback:USA-3556:united_states_1900", "united_states_1900"),
];

#[test]
fn regime_competing_governments_take_districts_under_three_legal_polities() {
    let mut bootstrap = WorldBootstrap::load().unwrap();
    if bootstrap.administrative_opening.initial.is_empty() {
        let mut opening = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
            "admin": DISTRICTS.map(|(id, region, _)| json!({"admin_id":id, "id":region})),
            "admin_state": DISTRICTS.map(|(id, region, polity)| json!({
                "admin_id":id, "region_id":region, "state":{"legal_polity_id":format!("state:{polity}")}
            })),
        })).unwrap()).unwrap();
        let governments = &bootstrap.organization_directory.governments;
        opening.bind_opening_governments(|polity| governments.for_polity(polity), |id| governments.contains(id)).unwrap();
        bootstrap.administrative_opening = Arc::new(opening);
    }
    let mut world = bootstrap.create_sovereign("british_isles_1900").unwrap();
    let original_player = world.player().id.clone();
    for polity in ["british_isles_1900", "empire_of_japan", "united_states_1900"] {
        let incumbent = format!("organization:gov_{polity}");
        let legal = format!("state:{polity}");
        let rival = format!("organization:gov_rival_{polity}");
        let id = format!("challenge_{polity}");
        let areas: Vec<_> = world.administration().controlled_by(&incumbent)
            .filter(|&region| world.administration().get(region).unwrap().legal_polity_id.as_ref() == Some(&legal))
            .take(2).collect();
        assert_eq!(areas.len(), 2);
        let cabinet = world.government_cabinet(&incumbent).unwrap();
        let mut members: Vec<_> = cabinet.ministers.iter().cloned().collect();
        if members.len() < 2 { members.extend(cabinet.leader.clone()); }
        assert!(members.len() >= 2);
        let order = PoliticalChallenge {
            id: id.clone(), kind: if polity == "empire_of_japan" { ChallengeKind::Coup } else { ChallengeKind::Revolution },
            leader: members[0].clone(),
            incumbent: incumbent.clone(), regions: [areas[0]].into(),
            rival: Some(RivalGovernment { id: rival.clone(), name: format!("{polity} competing cabinet") }),
        };
        let mut unsupported = order.clone();
        unsupported.id = format!("unsupported_{polity}");
        world.trigger_regime_challenge(unsupported.clone()).unwrap();
        assert_eq!(world.resolve_regime_challenge(&unsupported.id).unwrap(), ChallengeOutcome::Defeated);
        assert!(world.political_organization(&rival).is_none());
        world.trigger_regime_challenge(order.clone()).unwrap();
        for person in members.iter().skip(1) { world.endorse_regime_challenge(&id, person).unwrap(); }
        if polity == "british_isles_1900" {
            let heir = members.iter().find(|person| **person != original_player).unwrap();
            world.designate_will_heir(Some(heir)).unwrap();
            world.endorse_regime_challenge(&id, &original_player).unwrap();
        }
        assert_eq!(world.resolve_regime_challenge(&id).unwrap(), ChallengeOutcome::RivalGovernment);
        world.trigger_regime_challenge(order).unwrap();
        world.resolve_regime_challenge(&id).unwrap();
        let founded = world.political_organization(&rival).unwrap();
        assert_eq!(founded.identity.kind, PoliticalOrganizationKind::Government);
        assert_eq!(founded.predecessor.as_ref(), Some(&incumbent));
        assert_eq!(world.regime_legal_polity(&rival), Some(legal.as_str()));
        assert_eq!(world.government_rivalry(&id), Some(GovernmentRivalry::Standoff));
        let retained = world.administration().get(areas[1]).unwrap();
        assert_eq!(retained.controlling_government_org_id.as_ref(), Some(&incumbent));
        let split = world.administration().get(areas[0]).unwrap();
        assert_eq!(split.controlling_government_org_id.as_ref(), Some(&rival));
        assert_eq!(split.legal_polity_id.as_ref(), Some(&legal));
        assert_eq!(world.government_cabinet(&rival).unwrap().leader.as_ref(), Some(&members[0]));
        assert!(!world.challenge_cabinet_seat(&incumbent, &members[0]));
        world.escalate_government_rivalry(&id, &members[0]).unwrap();
        assert_eq!(world.government_rivalry(&id), Some(GovernmentRivalry::CivilWar));
        if polity == "british_isles_1900" {
            let heir = world.designated_heir().unwrap().to_owned();
            world.record_regime_struggle_death(&id, &original_player).unwrap();
            world.record_regime_struggle_death(&id, &original_player).unwrap();
            assert_eq!(world.player().id, heir);
            assert_eq!(world.political_prestige(&heir), 1);
            assert_eq!(world.will_succession_history().len(), 1);
        }
    }
    let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
    assert_eq!(world.player().id, restored.player().id);
    assert_eq!(restored.political_prestige(&restored.player().id), 1);
    assert_eq!(restored.regime_casualty_event(&original_player), Some("challenge_british_isles_1900"));
    for polity in ["british_isles_1900", "empire_of_japan", "united_states_1900"] {
        let id = format!("challenge_{polity}");
        let row = restored.regime_challenge(&id).unwrap();
        let region = *row.order.regions.first().unwrap();
        assert_eq!(restored.administration().get(region).unwrap().controlling_government_org_id.as_ref(),
            Some(&row.order.rival.as_ref().unwrap().id));
        assert_eq!(restored.government_rivalry(&id), Some(GovernmentRivalry::CivilWar));
    }
    assert_eq!(restored.territorial_events().iter().filter(|event| event.order.id.starts_with("regime:secession:")).count(), 3);
    let mut contradictory = world.snapshot();
    let mut people: serde_json::Value = serde_json::from_str(contradictory["character"].as_str().unwrap()).unwrap();
    people["people"][&original_player]["health"]["death"]["cause"] = json!("疾病");
    contradictory["character"] = serde_json::Value::String(serde_json::to_string(&people).unwrap());
    assert!(bootstrap.restore_native(serde_json::from_value(contradictory).unwrap()).is_err());
}
