use super::*;
use blueprints::{HolderKind::Person, ProductionReadiness, Transfer as PaperTransfer};
use diffusion::{Contact, ContactChannel, ImportedAccess, Openness, Path, TrialInputs};
use milestones::{ObservedFact, Origin};
use prototyping::Observation::Passed;

const TECH: &str = "metric_standards";
const INVENTOR: &str = "person:inventor";
const PAPER: &str = "paper:trial:1";

fn setup() -> TechV2State {
    let p = catalog().unwrap().get(TECH).unwrap();
    let mut s = TechV2State::default();
    s.blueprints_mut()
        .register_holder(INVENTOR, Person, "FRA")
        .unwrap();
    s.open_trials(
        INVENTOR,
        Actor::IndividualOrWorkshop,
        prototyping::Site {
            kind: p.site.clone(),
            tools: [p.tool.clone()].into(),
            stock: p
                .materials
                .iter()
                .map(|(id, n)| (id.clone(), n * u64::from(p.repeat_successes)))
                .collect(),
        },
    )
    .unwrap();
    s
}
fn day(s: &mut TechV2State, n: u32) {
    let p = catalog().unwrap().get(TECH).unwrap();
    s.begin_trial_day(
        INVENTOR,
        n,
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
}
fn start(s: &mut TechV2State) {
    day(s, 1);
    s.propose(INVENTOR, TECH).unwrap();
}
fn complete(s: &mut TechV2State) {
    start(s);
    assert_eq!(
        s.advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER),
        Ok(Update::RepeatRequired)
    );
    day(s, 2);
    assert_eq!(
        s.advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER),
        Ok(Update::Verified {
            technology_id: TECH.into()
        })
    );
}
fn bytes(s: &TechV2State) -> Vec<u8> {
    serde_json::to_vec(s).unwrap()
}
fn eligible(s: &TechV2State, holder: &str, country: &str) -> blueprints::KnowledgeEligibility {
    s.blueprints()
        .knowledge_eligibility(holder, country, TECH)
        .unwrap()
}
fn site(country: u16, locality: u32) -> Site {
    Site { country, locality }
}
fn rules() -> BTreeMap<String, Thresholds> {
    let units = std::num::NonZeroU32::new(2).unwrap();
    [(
        TECH.into(),
        Thresholds {
            independent: units,
            reverse: units,
            contact: units,
        },
    )]
    .into()
}
fn fact(at: Site, activity: Activity) -> Observation {
    Observation {
        tech: TECH.into(),
        at,
        activity,
    }
}
fn loco(runs: u32) -> milestones::Observation {
    milestones::Observation {
        subject_id: "verified-engine".into(),
        origin: Origin {
            site_id: "works".into(),
            longitude_e6: 2_352_000,
            latitude_e6: 48_857_000,
        },
        fact: ObservedFact::FirstWorkingLocomotive {
            unassisted_loaded_rail_runs: runs,
            distinct_operating_days: 2,
        },
    }
}

#[test]
fn two_paid_trials_publish_one_memory_and_one_item_only_after_verification() {
    let mut s = setup();
    start(&mut s);
    let original = bytes(&s);
    assert_eq!(
        s.advance_trial(INVENTOR, TECH, 1, Some(Passed), PAPER),
        Err(CoreError::Trial(Block::PrematureObservation))
    );
    assert_eq!(bytes(&s), original); // refused observation did not consume the kit
    assert_eq!(
        s.advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER),
        Ok(Update::RepeatRequired)
    );
    assert!(!eligible(&s, INVENTOR, "FRA").may_adopt());
    assert!(s.blueprints().item(PAPER).is_err());
    day(&mut s, 2);
    assert_eq!(
        s.advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER),
        Ok(Update::Verified {
            technology_id: TECH.into()
        })
    );
    assert_eq!(s.trial_progress(INVENTOR, TECH), Ok(Some(100)));
    let proof = eligible(&s, INVENTOR, "FRA");
    assert!(proof.retained_knowledge);
    assert_eq!(proof.legible_copies, BTreeSet::from([PAPER.to_owned()]));
    let engine = s.load_trials(INVENTOR).unwrap();
    assert_eq!(engine.stock()["paper"], 0);
    assert_eq!(engine.stock()["steel"], 0);
    assert_eq!(
        s.advance_trial(INVENTOR, TECH, 0, Some(Passed), "spurious"),
        Err(CoreError::Trial(Block::AlreadyComplete))
    );
    assert!(s.blueprints().item("spurious").is_err());
}

#[test]
fn rejected_publication_is_atomic_and_can_retry_the_same_settled_day() {
    let mut s = setup();
    s.blueprints_mut()
        .record_knowledge(INVENTOR, "other-process")
        .unwrap();
    s.blueprints_mut()
        .transcribe(INVENTOR, "other-process", "occupied")
        .unwrap();
    start(&mut s);
    s.advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER)
        .unwrap();
    day(&mut s, 2);
    let before = bytes(&s);
    for (id, err) in [
        ("occupied", BlueprintError::DuplicateId),
        (" ", BlueprintError::InvalidId),
    ] {
        assert_eq!(
            s.advance_trial(INVENTOR, TECH, 2, Some(Passed), id),
            Err(CoreError::Blueprint(err))
        );
        assert_eq!(before, bytes(&s));
    }
    s.advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER)
        .unwrap();
    assert!(eligible(&s, INVENTOR, "FRA").retained_knowledge);
}

#[test]
fn sold_carried_then_stolen_copy_never_grants_inputs_or_erases_its_inventor() {
    let mut s = setup();
    complete(&mut s);
    s.blueprints_mut()
        .register_holder("courier", Person, "FRA")
        .unwrap();
    s.blueprints_mut()
        .register_holder("buyer", Person, "JPN")
        .unwrap();
    s.blueprints_mut()
        .transfer(PAPER, INVENTOR, "courier", PaperTransfer::SettledSale)
        .unwrap();
    s.blueprints_mut().move_person("courier", "JPN").unwrap();
    assert!(!eligible(&s, "courier", "FRA").may_adopt());
    assert!(eligible(&s, "courier", "JPN").may_adopt());
    assert!(!eligible(&s, "courier", "JPN").retained_knowledge);
    let mut local = ProductionReadiness {
        holder_id: "courier",
        country_id: "JPN",
        technology_id: TECH,
        suitable_site: true,
        required_equipment: false,
        qualified_labor: true,
        first_batch_inputs: false,
        available_funds: true,
    };
    assert_eq!(s.blueprints().can_start_production(&local), Ok(false));
    local.required_equipment = true;
    assert_eq!(s.blueprints().can_start_production(&local), Ok(false));
    local.first_batch_inputs = true;
    assert_eq!(s.blueprints().can_start_production(&local), Ok(true));
    s.blueprints_mut()
        .transfer(PAPER, "courier", "buyer", PaperTransfer::Theft)
        .unwrap();
    assert!(!eligible(&s, "courier", "JPN").may_adopt());
    assert!(eligible(&s, "buyer", "JPN").may_adopt());
    assert!(eligible(&s, INVENTOR, "FRA").retained_knowledge);
}

#[test]
fn embargo_independent_work_and_imported_maintenance_feed_a_direct_port_contact() {
    let mut s = setup();
    // This independent trial has real worker-days, consumed kits and repeat
    // observations. This adapter reports their settled count, not an invoice.
    complete(&mut s);
    let local = site(1, 10);
    let repair = site(2, 20);
    let port = site(3, 31);
    let regional_capital = site(3, 30);
    let mut first = DaySnapshot::default();
    first.border.insert((2, 1), Openness::CLOSED);
    first.events.insert(
        1,
        fact(
            local,
            Activity::Trial {
                inputs: TrialInputs {
                    materials: true,
                    fitted_equipment: true,
                    skilled_people: true,
                },
                validated_work: u32::from(catalog().unwrap().get(TECH).unwrap().repeat_successes),
            },
        ),
    );
    let practice = Activity::ImportedPractice {
        source_country: 1,
        access: ImportedAccess::LocalStock,
        use_units: 0,
        repair_units: 1,
    };
    first.events.insert(2, fact(repair, practice));
    let r = rules();
    let discovers = s.advance_diffusion(1, &r, &first, &[]).unwrap();
    assert!(discovers[&(local, TECH.to_owned())].contains(&Path::IndependentTrial));
    assert!(!s.diffusion().eligible(repair, TECH));
    let mut next = DaySnapshot::default();
    next.events.insert(1, fact(repair, practice));
    next.events.insert(
        2,
        fact(
            port,
            Activity::Encounter(Contact {
                from: local,
                channel: ContactChannel::PortTrade,
                encounters: 2,
                link_capacity: Openness::OPEN,
                local_demand: true,
                can_adopt_locally: true,
            }),
        ),
    );
    let finds = s.advance_diffusion(2, &r, &next, &[]).unwrap();
    assert!(finds[&(repair, TECH.to_owned())].contains(&Path::ReversePractice));
    assert!(finds[&(port, TECH.to_owned())].contains(&Path::DirectContact));
    assert!(!s.diffusion().eligible(regional_capital, TECH));
}

#[test]
fn recruitment_and_paper_diffusion_require_present_qualified_holders() {
    let mut s = setup();
    complete(&mut s);
    s.bind_country(3, "JPN").unwrap();
    s.blueprints_mut()
        .register_holder("migrant", Person, "FRA")
        .unwrap();
    s.blueprints_mut()
        .transfer(PAPER, INVENTOR, "migrant", PaperTransfer::Delivery)
        .unwrap();
    let rules = rules();
    let a = site(3, 20);
    let b = site(3, 21);
    let empty = DaySnapshot::default();
    let engineer = HolderContact {
        event_id: 1,
        at: a,
        technology: TECH,
        holder: INVENTOR,
        evidence: HolderEvidence::Engineer,
    };
    let paper = HolderContact {
        event_id: 2,
        at: b,
        technology: TECH,
        holder: "migrant",
        evidence: HolderEvidence::Paper(PAPER),
    };
    let facts = [engineer, paper];
    let before = bytes(&s);
    assert!(s.advance_diffusion(1, &rules, &empty, &facts).is_err());
    assert_eq!(bytes(&s), before);
    s.blueprints_mut().move_person(INVENTOR, "JPN").unwrap();
    s.blueprints_mut().move_person("migrant", "JPN").unwrap();
    let found = s.advance_diffusion(1, &rules, &empty, &facts).unwrap();
    for place in [a, b] {
        assert_eq!(
            found[&(place, TECH.into())],
            BTreeSet::from([Path::PersonOrCopy])
        );
    }
    s.blueprints_mut().damage(PAPER, "migrant").unwrap();
    assert!(s.advance_diffusion(2, &rules, &empty, &facts).is_err());
    s.advance_diffusion(2, &rules, &empty, &facts[..1]).unwrap();
    assert!(s.diffusion().eligible(a, TECH));
    assert!(!s.diffusion().eligible(b, TECH));
}

#[test]
fn observed_first_generates_only_news_a_chronicle_and_one_consumable_comet() {
    let mut s = setup();
    complete(&mut s);
    let holdings = serde_json::to_vec(s.blueprints()).unwrap();
    let learning = serde_json::to_vec(s.diffusion()).unwrap();
    let trials = serde_json::to_vec(&s.0.trials).unwrap();
    let cat = MilestoneCatalog::historical().unwrap();
    assert!(s
        .close_milestone_day(1, &[loco(1)], &cat)
        .unwrap()
        .is_empty());
    assert!(s.chronicle().entries().is_empty());
    assert!(s.pending_comets().is_empty());
    let signals = s.close_milestone_day(2, &[loco(2)], &cat).unwrap();
    assert_eq!(signals.len(), 1);
    use milestones::AwarenessTopic::*;
    assert_eq!(
        signals[0].topics,
        [
            News,
            Recognition,
            Debate,
            ConsiderImitating,
            ConsiderRestricting
        ]
    );
    assert_eq!(s.take_comets().len(), 1);
    assert_eq!(s.chronicle().entries().len(), 1);
    assert!(s
        .close_milestone_day(3, &[loco(12)], &cat)
        .unwrap()
        .is_empty());
    assert!(s.take_comets().is_empty());
    assert_eq!(s.chronicle().entries().len(), 1);
    assert_eq!(holdings, serde_json::to_vec(s.blueprints()).unwrap());
    assert_eq!(learning, serde_json::to_vec(s.diffusion()).unwrap());
    assert_eq!(trials, serde_json::to_vec(&s.0.trials).unwrap());
}

#[test]
fn nonempty_save_roundtrip_resumes_partial_trials_research_and_pending_comet_exactly() {
    let mut s = setup();
    day(&mut s, 1);
    // Learning by doing auto-proposes from real repeated throughput. It must
    // survive saving in the middle of a day without counting the same work twice.
    let p = catalog().unwrap().get(TECH).unwrap();
    assert!(s
        .record_operation(INVENTOR, &p.activity, p.experience_threshold)
        .unwrap()
        .contains(&TECH.into()));
    s.advance_trial(INVENTOR, TECH, 1, None, PAPER).unwrap();
    s.blueprints_mut()
        .record_knowledge(INVENTOR, "previous")
        .unwrap();
    s.blueprints_mut()
        .transcribe(INVENTOR, "previous", "old-paper")
        .unwrap();
    let site = site(2, 9);
    let rules = rules();
    let sample = DaySnapshot {
        events: [(
            4,
            fact(
                site,
                Activity::ImportedPractice {
                    source_country: 1,
                    access: ImportedAccess::LocalStock,
                    use_units: 1,
                    repair_units: 0,
                },
            ),
        )]
        .into(),
        ..Default::default()
    };
    s.advance_diffusion(1, &rules, &sample, &[]).unwrap();
    let cat = MilestoneCatalog::historical().unwrap();
    s.close_milestone_day(1, &[loco(2)], &cat).unwrap();
    let snapshot = bytes(&s);
    let mut restored: TechV2State = serde_json::from_slice(&snapshot).unwrap();
    assert_eq!(bytes(&restored), snapshot);
    assert_eq!(restored.trial_progress(INVENTOR, TECH), Ok(Some(25)));
    for state in [&mut s, &mut restored] {
        assert_eq!(
            state
                .record_operation(INVENTOR, &p.activity, p.experience_threshold)
                .unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            state.advance_trial(INVENTOR, TECH, 1, Some(Passed), PAPER),
            Err(CoreError::Trial(Block::TrialAlreadyUpdatedToday))
        );
        day(state, 2);
        state
            .advance_trial(INVENTOR, TECH, 1, Some(Passed), PAPER)
            .unwrap();
        day(state, 3);
        state
            .advance_trial(INVENTOR, TECH, 2, Some(Passed), PAPER)
            .unwrap();
        state.advance_diffusion(2, &rules, &sample, &[]).unwrap();
        assert!(state.diffusion().eligible(site, TECH));
        let events = state.take_comets();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].day, 1);
        assert!(state
            .close_milestone_day(2, &[loco(3)], &cat)
            .unwrap()
            .is_empty());
        assert!(state.take_comets().is_empty());
    }
    assert_eq!(bytes(&s), bytes(&restored));
}

#[test]
fn corrupt_version_duplicate_diffusion_rows_and_unattested_pending_comets_are_rejected() {
    let mut s = setup();
    let cat = MilestoneCatalog::historical().unwrap();
    s.close_milestone_day(1, &[loco(2)], &cat).unwrap();
    let q = DaySnapshot {
        events: [(
            1,
            fact(
                site(1, 1),
                Activity::ImportedPractice {
                    source_country: 2,
                    access: ImportedAccess::LocalStock,
                    use_units: 1,
                    repair_units: 0,
                },
            ),
        )]
        .into(),
        ..Default::default()
    };
    s.advance_diffusion(1, &rules(), &q, &[]).unwrap();
    let source = serde_json::to_value(&s).unwrap();
    let mut bad = source.clone();
    bad["version"] = 99.into();
    assert!(serde_json::from_value::<TechV2State>(bad).is_err());
    let mut bad = source.clone();
    let rows = bad["diffusion"]["local"].as_array_mut().unwrap();
    rows.push(rows[0].clone());
    assert!(serde_json::from_value::<TechV2State>(bad).is_err());
    let mut bad = source;
    bad["pending_comets"][0]["title"] = "forged".into();
    assert!(serde_json::from_value::<TechV2State>(bad).is_err());
}

#[test]
fn runtime_catalogs_and_eighty_eight_row_bridge_audit_the_actual_built_in_data() {
    let counts = TechV2State::audit_definitions().unwrap();
    assert_eq!(counts.blueprints + counts.fact_links, 88);
    assert_eq!(counts.goods, 67);
}

#[test]
fn repeated_dye_finishing_stays_at_the_workshop_and_mints_no_upstream_blueprint() {
    let tech = "chemical_processing";
    let p = catalog().unwrap().get(tech).unwrap();
    let mut s = TechV2State::default();
    s.blueprints_mut().register_holder(INVENTOR, Person, "FRA").unwrap();
    let stock = p.materials.iter().map(|(g,n)| (g.clone(), n * u64::from(p.repeat_successes))).collect();
    s.open_trials(INVENTOR, Actor::IndividualOrWorkshop, prototyping::Site {
        kind: p.site.clone(), tools: [p.tool.clone()].into(), stock,
    }).unwrap();
    let mut last = Update::InProgress;
    for i in 0..p.repeat_successes {
        let start = 1 + u32::from(i) * p.minimum_days_per_trial;
        for (day, hours, observed) in [(start, p.labour_hours_per_trial, None),
                                       (start + p.minimum_days_per_trial - 1, 0, Some(Passed))] {
            s.begin_trial_day(INVENTOR, day, [(p.skill.clone(), Crew {
                level: p.min_level, qualified_workers: p.min_workers, available_hours: hours,
            })].into()).unwrap();
            if day == 1 { s.propose(INVENTOR, tech).unwrap(); }
            last = s.advance_trial(INVENTOR, tech, hours, observed, PAPER).unwrap();
        }
    }
    assert_eq!(last, Update::LocalPracticeVerified { practice: prototyping::Completion::LocalClothDyeing });
    let restored: TechV2State = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
    assert_eq!(restored.trial_progress(INVENTOR, tech).unwrap(), Some(100));
    assert!(!restored.blueprints().knowledge_eligibility(INVENTOR, "FRA", tech).unwrap().may_adopt());
    assert!(restored.blueprints().item(PAPER).is_err());
}


#[test]
fn bir_hospital_stays_at_kathmandu_across_restore_without_seeding_older_worlds() {
    use opening_loader::{LocalServiceKind, SiteService};
    let service = SiteService {
        site_id: "bir_hospital".into(), locality_id: "kathmandu".into(),
        service: LocalServiceKind::FixedHospitalCare,
    };
    let s = TechV2State::from_opening_1900().unwrap();
    let mut save = serde_json::to_value(&s).unwrap();
    let restored: TechV2State = serde_json::from_value(save.clone()).unwrap();
    assert!(restored.has_local_service("kingdom_of_nepal", &service));
    assert!(!restored.has_local_service("persia_qajar", &service));
    let mut other = service.clone();
    other.locality_id = "another_town".into();
    assert!(!restored.has_local_service("kingdom_of_nepal", &other));
    let mut forged = save.clone();
    forged["local_services"]["kingdom_of_nepal"][0]["locality_id"] = "another_town".into();
    assert!(serde_json::from_value::<TechV2State>(forged).is_err());
    save.as_object_mut().unwrap().remove("local_services");
    assert!(serde_json::from_value::<TechV2State>(save.clone()).is_err());
    save.as_object_mut().unwrap().remove("ship_legs");
    save["version"] = 2.into();
    assert!(!serde_json::from_value::<TechV2State>(save).unwrap()
        .has_local_service("kingdom_of_nepal", &service));
}
