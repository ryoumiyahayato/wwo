//! Cross-module checks at the public state boundary. Opening holdings are from
//! the checked-in scenario; persons, access grants and daily actions are fixtures.
use super::*;
use acquisition::{Action, Facts, Job, Offer, Outcome, Protection, Settlement};
use blueprints::{Custody, HolderKind::Person};
use serde_json::Value;
use ui_viewmodel::PerspectiveFacts;

const COUNTRY: &str = "argentina_1900";
const POST: &str = "organization:gov_argentina_1900";
const SOUTHERN: &str = "organization:buenos_aires_great_southern";
const UK: &str = "british_isles_1900";
const GWR: &str = "organization:great_western_railway";
const UK_GOV: &str = "organization:gov_british_isles_1900";
const GWR_PAPER: &str = "blueprint:opening:gwr_block_1895";

fn snapshot(s: &TechV2State) -> Vec<u8> {
    serde_json::to_vec(s).unwrap()
}
fn controller(person: &str, org: &str) -> PerspectiveFacts {
    PerspectiveFacts {
        controlled: [(person.into(), [org.into()].into())].into(),
        ..Default::default()
    }
}
fn sees(s: &TechV2State, p: &str, org: &str, tech: &str) -> bool {
    s.build_personal_view(p, &controller(p, org))
        .unwrap()
        .holders[org]
        .knowledge
        .contains(tech)
}

#[test]
fn opening_railway_post_is_personal_not_a_technology_map_of_the_country() {
    let mut s = TechV2State::from_opening_1900().unwrap();
    // Scenario data doesn't fabricate a player; the host supplies the selected person.
    assert!(s
        .build_personal_view("observer", &Default::default())
        .is_err());
    for who in ["postmaster", "operator", "observer"] {
        s.blueprints_mut()
            .register_holder(who, Person, COUNTRY)
            .unwrap();
    }
    assert!(sees(&s, "postmaster", POST, "railway_post"));
    assert!(!sees(&s, "postmaster", POST, "steam_railway"));
    assert!(sees(&s, "operator", SOUTHERN, "steam_railway"));
    let render = |s: &TechV2State| {
        serde_json::to_vec(
            &s.build_personal_view("observer", &Default::default())
                .unwrap(),
        )
        .unwrap()
    };
    let initial = render(&s);
    let view = String::from_utf8(initial.clone()).unwrap();
    for hidden in [POST, SOUTHERN, "railway_post", "steam_railway", GWR_PAPER] {
        assert!(!view.contains(hidden));
    }
    s.blueprints_mut()
        .transcribe(POST, "railway_post", "paper:hidden")
        .unwrap();
    assert_eq!(render(&s), initial);
    assert!(s.chronicle().entries().is_empty());
    assert!(s.pending_comets().is_empty());
}

#[test]
fn real_trial_then_recruitment_preserves_the_inventor_and_informs_only_at_destination() {
    let mut s = TechV2State::from_opening_1900().unwrap();
    let tech = "metric_standards";
    let person = "person:trial-inventor";
    s.blueprints_mut()
        .register_holder(person, Person, COUNTRY)
        .unwrap();
    let p = catalog().unwrap().get(tech).unwrap();
    s.open_trials(
        person,
        Actor::IndividualOrWorkshop,
        prototyping::Site {
            kind: p.site.clone(),
            tools: [p.tool.clone()].into(),
            stock: p
                .materials
                .iter()
                .map(|(k, v)| (k.clone(), v * u64::from(p.repeat_successes)))
                .collect(),
        },
    )
    .unwrap();
    for d in 1..=p.repeat_successes {
        s.begin_trial_day(
            person,
            d.into(),
            [(
                p.skill.clone(),
                Crew {
                    level: p.min_level,
                    qualified_workers: p.min_workers,
                    available_hours: p.labour_hours_per_trial,
                },
            )]
            .into(),
        )
        .unwrap();
        if d == 1 {
            s.propose(person, tech).unwrap();
        }
        s.advance_trial(
            person,
            tech,
            p.labour_hours_per_trial,
            Some(prototyping::Observation::Passed),
            "trial:paper",
        )
        .unwrap();
    }
    assert_eq!(s.trial_progress(person, tech).unwrap(), Some(100));
    // Old employer kept a real archive copy of the engineer's process.
    s.blueprints_mut().teach(person, SOUTHERN, tech).unwrap();
    s.blueprints_mut()
        .transfer(
            "trial:paper",
            person,
            SOUTHERN,
            blueprints::Transfer::Delivery,
        )
        .unwrap();
    s.register_employment(
        person,
        Job {
            employer: SOUTHERN.into(),
            wage: 6,
            loyalty_premium: 2,
        },
    )
    .unwrap();
    let action = Action::Recruit {
        engineer: person.into(),
        from: SOUTHERN.into(),
        to: GWR.into(),
    };
    let offer = Offer {
        engineer: person.into(),
        from: SOUTHERN.into(),
        to: GWR.into(),
        wage: 9,
        shares: None,
        position: None,
        movement_cleared: true,
    };
    let facts = Facts {
        day: 3,
        locations: [
            (person.into(), COUNTRY.into()),
            (SOUTHERN.into(), COUNTRY.into()),
            (GWR.into(), UK.into()),
        ]
        .into(),
        offers: [("hire".into(), offer.clone())].into(),
        ..Default::default()
    };
    assert_eq!(
        s.settle_acquisition("hire", &action, &facts),
        Ok(Settlement::Applied(Outcome::Recruited { contract: offer }))
    );
    assert!(s
        .acquisitions()
        .has_knowhow(GWR, UK, tech, s.blueprints())
        .unwrap());
    assert!(
        s.blueprints()
            .knowledge_eligibility(SOUTHERN, COUNTRY, tech)
            .unwrap()
            .retained_knowledge
    );
    assert!(
        s.blueprints()
            .knowledge_eligibility(person, UK, tech)
            .unwrap()
            .retained_knowledge
    );
    let destination = Site {
        country: 7,
        locality: 81,
    };
    s.bind_country(destination.country, UK).unwrap();
    let one = std::num::NonZeroU32::new(1).unwrap();
    let rules = [(
        tech.into(),
        Thresholds {
            independent: one,
            reverse: one,
            contact: one,
        },
    )]
    .into();
    s.advance_diffusion(
        3,
        &rules,
        &DaySnapshot::default(),
        &[HolderContact {
            event_id: 9,
            at: destination,
            technology: tech,
            holder: person,
            evidence: HolderEvidence::Engineer,
        }],
    )
    .unwrap();
    assert!(s.diffusion().eligible(destination, tech));
    let bytes = snapshot(&s);
    let mut restored: TechV2State = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        restored.settle_acquisition("hire", &action, &facts),
        Ok(Settlement::AlreadySettled)
    );
    assert_eq!(snapshot(&restored), bytes);

    // The engineer moved abroad, but the actual trial output stayed at home.
    // An agent takes that paper from the old employer, then attempts to leave.
    let thief = "person:second-courier";
    restored
        .blueprints_mut()
        .register_holder(thief, Person, COUNTRY)
        .unwrap();
    let mut border = Facts {
        locations: [
            (SOUTHERN.into(), COUNTRY.into()),
            (POST.into(), COUNTRY.into()),
            (thief.into(), COUNTRY.into()),
        ]
        .into(),
        protection: [(
            SOUTHERN.into(),
            Protection {
                security: 0,
                detection: 0,
            },
        )]
        .into(),
        ..Default::default()
    };
    let theft = Action::TakePaper {
        agent: thief.into(),
        target: SOUTHERN.into(),
        paper: "trial:paper".into(),
        concealment: 1,
    };
    assert!(matches!(
        restored.settle_acquisition("raided", &theft, &border),
        Ok(Settlement::Applied(Outcome::Theft {
            took_paper: true,
            ..
        }))
    ));
    // An embargo by itself is insufficient; the host must attest the original site.
    border.customs.insert(POST.into(), 5);
    border
        .embargoes
        .insert((COUNTRY.into(), UK.into(), tech.into()));
    let exit = Action::InspectExit {
        person: thief.into(),
        paper: "trial:paper".into(),
        warehouse: POST.into(),
        destination: UK.into(),
        concealment: 1,
    };
    assert_eq!(
        restored.settle_acquisition("no-local-origin", &exit, &border),
        Ok(Settlement::Applied(Outcome::Passed))
    );
    border.originators.insert((COUNTRY.into(), tech.into()));
    assert!(matches!(
        restored.settle_acquisition("eligible-exit", &exit, &border),
        Ok(Settlement::Applied(Outcome::Seized { .. }))
    ));
    assert!(
        restored
            .blueprints()
            .knowledge_eligibility(person, UK, tech)
            .unwrap()
            .retained_knowledge
    );
    assert!(
        restored
            .blueprints()
            .knowledge_eligibility(SOUTHERN, COUNTRY, tech)
            .unwrap()
            .retained_knowledge
    );
    assert!(!restored
        .blueprints()
        .knowledge_eligibility(thief, COUNTRY, tech)
        .unwrap()
        .may_adopt());
}

#[test]
fn theft_and_customs_change_custody_not_memory_or_the_original_opening_archives() {
    let mut s = TechV2State::from_opening_1900().unwrap();
    let person = "person:courier";
    s.blueprints_mut()
        .register_holder(person, Person, UK)
        .unwrap();
    // Reading a legible opening paper requires actual physical custody;
    // an organization's paper is not automatically a memory for the organization.
    let tech = s
        .blueprints()
        .item(GWR_PAPER)
        .unwrap()
        .technology_id
        .clone();
    let mut facts = Facts {
        locations: [
            (GWR.into(), UK.into()),
            (UK_GOV.into(), UK.into()),
            (person.into(), UK.into()),
        ]
        .into(),
        protection: [(
            GWR.into(),
            Protection {
                security: 2,
                detection: 2,
            },
        )]
        .into(),
        ..Default::default()
    };
    let take = Action::TakePaper {
        agent: person.into(),
        target: GWR.into(),
        paper: GWR_PAPER.into(),
        concealment: 3,
    };
    assert!(matches!(
        s.settle_acquisition("take", &take, &facts),
        Ok(Settlement::Applied(Outcome::Theft {
            took_paper: true,
            ..
        }))
    ));
    let view = s.build_personal_view(person, &Default::default()).unwrap();
    assert!(view.holders[person].papers.contains_key(GWR_PAPER));
    assert!(!view.holders[person].knowledge.contains(tech.as_str()));
    s.blueprints_mut()
        .learn_from_copy(person, GWR_PAPER)
        .unwrap();
    facts.customs.insert(UK_GOV.into(), 8);
    facts.originators.insert((UK.into(), tech.clone()));
    facts
        .embargoes
        .insert((UK.into(), COUNTRY.into(), tech.clone()));
    let seize = Action::InspectExit {
        person: person.into(),
        paper: GWR_PAPER.into(),
        warehouse: UK_GOV.into(),
        destination: COUNTRY.into(),
        concealment: 3,
    };
    assert!(matches!(
        s.settle_acquisition("exit", &seize, &facts),
        Ok(Settlement::Applied(Outcome::Seized { .. }))
    ));
    let bytes = snapshot(&s);
    let mut restored: TechV2State = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(
        restored.settle_acquisition("exit", &seize, &facts),
        Ok(Settlement::AlreadySettled)
    );
    assert_eq!(snapshot(&restored), bytes);
    let visible = restored
        .build_personal_view(person, &controller(person, UK_GOV))
        .unwrap();
    assert!(visible.holders[person].knowledge.contains(tech.as_str()));
    assert!(visible.holders[person].papers.is_empty());
    assert!(visible.holders[UK_GOV].papers[GWR_PAPER].impounded);
    assert_eq!(
        restored.blueprints().item(GWR_PAPER).unwrap().custody,
        Custody::Impounded {
            warehouse_id: UK_GOV.into()
        }
    );
    assert!(
        restored
            .blueprints()
            .knowledge_eligibility(GWR, UK, "steam_railway")
            .unwrap()
            .retained_knowledge
    );
}

#[test]
fn catalog_joint_audit_51_exact_proposed_ids_no_percentage_or_nonstandard_goods() {
    let counts = TechV2State::audit_definitions().unwrap();
    let proposed = pm_expansion_audit::load().unwrap();
    assert_eq!(
        (
            counts.blueprints + counts.fact_links,
            counts.proposed_rows,
            counts.goods
        ),
        (88, 51, 67)
    );
    let bridge: Value = serde_json::from_str(catalog_audit::BRIDGE).unwrap();
    let expected: BTreeSet<_> = bridge["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["binding"]["kind"] == "proposed")
        .map(|r| r["tech_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        proposed.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        expected
    );
    let market = include_str!("../../../../data/alpha/commodity_market_1900.json");
    let tree = include_str!("../../../../data/world_map/historical/tech_tree_1900.json");
    let mut expansion: Value = serde_json::from_str(include_str!(
        "../../../../data/tech_v2/pm_expansion_51.json"
    ))
    .unwrap();
    let old = expansion["entries"][0]["operate"]["inputs"][0]["good"].clone();
    expansion["entries"][0]["operate"]["inputs"][0]["good"] = "invented_68th".into();
    assert!(
        pm_expansion_audit::audit(&expansion.to_string(), catalog_audit::BRIDGE, market, tree)
            .is_err()
    );
    expansion["entries"][0]["operate"]["inputs"][0]["good"] = old;
    expansion["entries"][0]["operate"]["output_percent"] = 5.into();
    assert!(
        pm_expansion_audit::audit(&expansion.to_string(), catalog_audit::BRIDGE, market, tree)
            .is_err()
    );
}

#[test]
fn entire_1900_registry_roundtrips_without_playing_comets_or_regranting_lost_paper() {
    let mut s = TechV2State::from_opening_1900().unwrap();
    let raw = snapshot(&s);
    let independent_seed = opening_loader::load_opening().unwrap();
    assert_eq!(
        serde_json::to_value(s.blueprints()).unwrap(),
        serde_json::to_value(independent_seed.registry).unwrap()
    );
    assert_eq!(independent_seed.coverage.len(), 74);
    let loaded: TechV2State = serde_json::from_slice(&raw).unwrap();
    assert_eq!(snapshot(&loaded), raw);
    assert_eq!(snapshot(&TechV2State::from_opening_1900().unwrap()), raw);
    s.blueprints_mut().lose(GWR_PAPER, GWR).unwrap();
    let mut later: TechV2State = serde_json::from_slice(&snapshot(&s)).unwrap();
    assert!(matches!(
        later.blueprints().item(GWR_PAPER).unwrap().custody,
        Custody::Lost { .. }
    ));
    assert!(ui_viewmodel::take_comet_cues(&mut later).is_empty());
}

#[test]
fn migrates_core_v1_without_manufacturing_opening_holdings_but_never_resets_v2_receipts() {
    let mut old = serde_json::to_value(TechV2State::default()).unwrap();
    old.as_object_mut().unwrap().remove("acquisition");
    assert!(serde_json::from_value::<TechV2State>(old.clone()).is_err());
    old.as_object_mut().unwrap().remove("ship_legs"); // absent in v1
    old.as_object_mut().unwrap().remove("local_services");
    old["version"] = 1.into();
    let migrated: TechV2State = serde_json::from_value(old).unwrap();
    assert!(migrated.blueprints().item(GWR_PAPER).is_err());
    assert_eq!(snapshot(&migrated), snapshot(&TechV2State::default()));
}

#[test]
fn opening_railway_memory_does_not_confirm_a_milestone_only_observed_runs_emit_a_cue() {
    let mut s = TechV2State::from_opening_1900().unwrap();
    let catalog = MilestoneCatalog::historical().unwrap();
    let before = serde_json::to_vec(s.blueprints()).unwrap();
    assert!(s.close_milestone_day(1, &[], &catalog).unwrap().is_empty());
    let fact = milestones::Observation {
        subject_id: "fixture:locomotive".into(),
        origin: milestones::Origin {
            site_id: "fixture:works".into(),
            longitude_e6: 2_352_000,
            latitude_e6: 48_857_000,
        },
        fact: milestones::ObservedFact::FirstWorkingLocomotive {
            unassisted_loaded_rail_runs: 2,
            distinct_operating_days: 2,
        },
    };
    assert!(!s
        .close_milestone_day(2, &[fact], &catalog)
        .unwrap()
        .is_empty());
    assert_eq!(ui_viewmodel::take_comet_cues(&mut s).len(), 1);
    let mut restored: TechV2State = serde_json::from_slice(&snapshot(&s)).unwrap();
    assert!(ui_viewmodel::take_comet_cues(&mut restored).is_empty());
    assert_eq!(
        ui_viewmodel::ChronicleView::build(restored.chronicle(), &catalog, None)
            .unwrap()
            .entries
            .len(),
        1
    );
    assert_eq!(serde_json::to_vec(restored.blueprints()).unwrap(), before);
}
