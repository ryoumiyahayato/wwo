use super::*;
mod trade_tests {
    use super::*;
    use crate::{
        character_v2::bargaining_engine as b,
        diplomacy_v2::treaties as t,
        intel_v2::covert as i,
        tech_v2::{
            acquisition as a,
            blueprints::{Custody, HolderKind, Transfer},
            diffusion as d, prototyping as p, HolderContact, HolderEvidence,
        },
    };
    use std::{collections::BTreeMap, num::NonZeroU32};

    const A: &str = "british_isles_1900";
    const B: &str = "argentina_1900";
    const OLD: &str = "organization:great_western_railway";
    const NEW: &str = "organization:buenos_aires_great_southern";
    const ENGINEER: &str = "person:bundle-engineer";
    const RESEARCHER: &str = "person:bundle-researcher";
    const SIGNER: &str = "person:bundle-signer";
    const METRIC: &str = "metric_standards";
    const PAPER: &str = "paper:bundle-trial";
    const KNOW: &str = "steam_railway";

    fn embargo(s: &mut V2SystemsBundle) {
        let day = s.diplomacy.day();
        s.diplomacy
            .insert(
                t::Treaty {
                    id: "scenario:test-export-order".into(),
                    title: "Fictional test order".into(),
                    signed: day,
                    modeled_from: day,
                    until_exclusive: None,
                    parties: [A.into(), B.into()].into(),
                    clauses: [t::Clause::Embargo {
                        exporter: A.into(),
                        destination: B.into(),
                        item: t::Export::Technology(METRIC.into()),
                    }]
                    .into(),
                },
                &t::Registry::canonical().unwrap(),
            )
            .unwrap();
    }

    fn trial_day(s: &mut V2SystemsBundle, day: u32) -> p::Update {
        let c = p::Catalogue::built_in().unwrap();
        let def = c.get(METRIC).unwrap();
        if day == 1 {
            s.tech
                .blueprints_mut()
                .register_holder(RESEARCHER, HolderKind::Person, B)
                .unwrap();
            s.tech
                .open_trials(
                    RESEARCHER,
                    p::Actor::IndividualOrWorkshop,
                    p::Site {
                        kind: def.site.clone(),
                        tools: [def.tool.clone()].into(),
                        stock: def
                            .materials
                            .iter()
                            .map(|(k, n)| (k.clone(), n * u64::from(def.repeat_successes)))
                            .collect(),
                    },
                )
                .unwrap();
        }
        s.tech
            .begin_trial_day(
                RESEARCHER,
                day,
                [(
                    def.skill.clone(),
                    p::Crew {
                        level: def.min_level,
                        qualified_workers: def.min_workers,
                        available_hours: def.labour_hours_per_trial,
                    },
                )]
                .into(),
            )
            .unwrap();
        if day == 1 {
            s.tech.propose(RESEARCHER, METRIC).unwrap();
        }
        s.tech
            .advance_trial(
                RESEARCHER,
                METRIC,
                def.labour_hours_per_trial,
                Some(p::Observation::Passed),
                PAPER,
            )
            .unwrap()
    }

    fn prepare_staff(s: &mut V2SystemsBundle) {
        s.tech
            .blueprints_mut()
            .register_holder(ENGINEER, HolderKind::Person, A)
            .unwrap();
        // A real process archived by the railway and retained by its engineer.
        s.tech.blueprints_mut().record_knowledge(OLD, KNOW).unwrap();
        s.tech.blueprints_mut().teach(OLD, ENGINEER, KNOW).unwrap();
        s.tech
            .register_employment(
                ENGINEER,
                a::Job {
                    employer: OLD.into(),
                    wage: 5,
                    loyalty_premium: 3,
                },
            )
            .unwrap();
    }
    fn terms(day: u32) -> (b::TableFacts, b::Offer, [b::Assent; 2], RecruitmentEvidence) {
        let f = b::TableFacts {
            day,
            issuer: SIGNER.into(),
            respondent: ENGINEER.into(),
            respondent_faction: "workshop".into(),
            reservations: [(
                "salary:slot".into(),
                b::ReservedMaterial {
                    issuer: SIGNER.into(),
                    beneficiary: ENGINEER.into(),
                    kind: b::MaterialKind::Salary,
                    amount: 9,
                    utility: 5,
                    valid_through: day,
                },
            )]
            .into(),
            mandates: [(
                "mandate".into(),
                b::Mandate {
                    issuer: SIGNER.into(),
                    grant: b::Grant::Office("workshop-chair".into()),
                    condition: "accepted".into(),
                    utility: 3,
                },
            )]
            .into(),
            documented_leverage: 2,
            ..Default::default()
        };
        let o = b::Offer {
            id: "bundle:hire".into(),
            reservations: ["salary:slot".into()].into(),
            promise: Some(b::Pledge {
                id: "bundle:warrant".into(),
                mandate_id: "mandate".into(),
                due_day: day + 4,
            }),
            invoke_pressure: true,
            appeal_to_affinity: true,
            reservation_points: 20,
        };
        let signs = [SIGNER, ENGINEER].map(|p| b::Assent {
            signer: p.into(),
            issuer: SIGNER.into(),
            beneficiary: ENGINEER.into(),
            day,
            terms: o.clone(),
        });
        let host = RecruitmentEvidence {
            employer_for_signer: [(SIGNER.into(), NEW.into())].into(),
            locations: [
                (ENGINEER.into(), A.into()),
                (OLD.into(), A.into()),
                (NEW.into(), B.into()),
            ]
            .into(),
            sphere_pair: Some(("british_dominions".into(), "north_american".into())),
            faith_pair: None,
            movement_cleared: true,
        };
        (f, o, signs, host)
    }
    fn signed_hire(s: &mut V2SystemsBundle) {
        prepare_staff(s);
        let (f, o, sigs, mut host) = terms(s.bargaining.day());
        // The two groups have documented 5500bp affinity. A neutral 5000bp
        // alternative makes this exactly-on-the-margin offer fail.
        host.sphere_pair = Some(("british_dominions".into(), "latin_american".into()));
        let before = serde_json::to_vec(&s).unwrap();
        assert!(s.recruit_at_table(&f, &o, &sigs, &host).is_err());
        assert_eq!(before, serde_json::to_vec(&s).unwrap());
        host.sphere_pair = Some(("british_dominions".into(), "north_american".into()));
        host.movement_cleared = false;
        assert!(s.recruit_at_table(&f, &o, &sigs, &host).is_err());
        assert_eq!(before, serde_json::to_vec(&s).unwrap());
        host.movement_cleared = true;
        let agreement = s.recruit_at_table(&f, &o, &sigs, &host).unwrap();
        assert_eq!(agreement.quote.weighted_axes, [5, 3, 2, 10]);
        assert_eq!(s.tech.acquisitions().staff[ENGINEER].employer, NEW);
        assert!(
            s.tech
                .blueprints()
                .knowledge_eligibility(OLD, A, KNOW)
                .unwrap()
                .retained_knowledge
        );
        assert!(
            s.tech
                .blueprints()
                .knowledge_eligibility(ENGINEER, B, KNOW)
                .unwrap()
                .retained_knowledge
        );
        assert!(s.bargaining.is_retained(ENGINEER));
        let signed = serde_json::to_vec(&s).unwrap();
        assert!(s.recruit_at_table(&f, &o, &sigs, &host).is_err());
        assert_eq!(signed, serde_json::to_vec(&s).unwrap());
    }
    pub(super) fn pending(s: &mut V2SystemsBundle) {
        signed_hire(s);
        assert_eq!(trial_day(s, 1), p::Update::RepeatRequired);
        assert!(s.tech.blueprints().item(PAPER).is_err());
        assert_eq!(
            s.bargaining.promise("bundle:warrant").unwrap().status,
            b::PromiseStatus::Pending
        );
    }
    pub(super) fn continue_pending(s: &mut V2SystemsBundle) {
        assert_eq!(
            trial_day(s, 2),
            p::Update::Verified {
                technology_id: METRIC.into()
            }
        );
        let receipt = {
            let w = s.bargaining.promise("bundle:warrant").unwrap();
            b::GrantReceipt {
                id: "bundle:grant".into(),
                promise: w.id.clone(),
                issuer: w.issuer.clone(),
                beneficiary: w.beneficiary.clone(),
                grant: w.grant.clone(),
                condition: w.condition.clone(),
                condition_day: w.signed_day,
                granted_day: w.due_day,
            }
        };
        let date = receipt.granted_day;
        assert_eq!(
            s.bargaining
                .close_through(date, std::slice::from_ref(&receipt))
                .unwrap(),
            ["bundle:warrant"]
        );
        let done = serde_json::to_vec(&s).unwrap();
        assert!(s
            .bargaining
            .close_through(date, &[receipt])
            .unwrap()
            .is_empty());
        assert!(s
            .tech
            .advance_trial(RESEARCHER, METRIC, 2, Some(p::Observation::Passed), PAPER)
            .is_err());
        assert_eq!(serde_json::to_vec(&s).unwrap(), done);
    }

    #[test]
    fn treaty_denies_only_that_service_and_process_then_local_trial_and_signed_hire_still_work() {
        let mut s = V2SystemsBundle::from_opening_1900().unwrap();
        let ctx: BTreeMap<_, _> = [(1, A.into()), (2, B.into())].into();
        let dst = d::Site {
            country: 2,
            locality: 7,
        };
        let input = |tech: &str, access| d::Observation {
            tech: tech.into(),
            at: dst,
            activity: d::Activity::ImportedPractice {
                source_country: 1,
                access,
                use_units: 0,
                repair_units: 1,
            },
        };
        let inbound = d::ImportedAccess::InboundService {
            link_capacity: d::Openness::OPEN,
        };
        let day = d::DaySnapshot {
            events: [(1, input(METRIC, inbound)), (2, input(KNOW, inbound))].into(),
            ..Default::default()
        };
        let one = NonZeroU32::new(1).unwrap();
        let t = d::Thresholds {
            independent: one,
            reverse: one,
            contact: one,
        };
        let rules = [(METRIC.into(), t), (KNOW.into(), t)].into();
        let mut without = s.clone();
        without
            .diffuse_under_treaties(1, &ctx, &rules, &day, &[])
            .unwrap();
        assert!(without.tech.diffusion().eligible(dst, METRIC));
        embargo(&mut s);
        s.diffuse_under_treaties(1, &ctx, &rules, &day, &[])
            .unwrap();
        assert!(!s.tech.diffusion().eligible(dst, METRIC));
        assert!(s.tech.diffusion().eligible(dst, KNOW));
        assert!(s
            .diplomacy
            .embargoed(A, B, &t::Export::Technology(METRIC.into())));
        // The recipient actually consumes local stock and labor twice; it does
        // not get the research via an announcement or the closed service.
        pending(&mut s);
        continue_pending(&mut s);
        assert!(
            s.tech
                .blueprints()
                .knowledge_eligibility(RESEARCHER, B, METRIC)
                .unwrap()
                .retained_knowledge
        );
        assert_eq!(
            s.tech.blueprints().item(PAPER).unwrap().custody,
            Custody::Held {
                holder_id: RESEARCHER.into()
            }
        );
        let other = d::Site {
            country: 2,
            locality: 21,
        };
        s.diffuse_under_treaties(
            2,
            &ctx,
            &rules,
            &Default::default(),
            &[
                HolderContact {
                    event_id: 7,
                    at: other,
                    technology: KNOW,
                    holder: ENGINEER,
                    evidence: HolderEvidence::Engineer,
                },
                HolderContact {
                    event_id: 8,
                    at: dst,
                    technology: METRIC,
                    holder: RESEARCHER,
                    evidence: HolderEvidence::Paper(PAPER),
                },
            ],
        )
        .unwrap();
        assert!(s.tech.diffusion().eligible(other, KNOW));
        assert!(s.tech.diffusion().eligible(dst, METRIC));
    }

    #[test]
    fn dated_inquiry_blocks_custody_while_equality_allows_only_the_paper_to_move() {
        let mut initial = V2SystemsBundle::from_opening_1900().unwrap();
        prepare_staff(&mut initial);
        let agent = "person:bundle-courier";
        let paper = "paper:bundle-depot";
        initial
            .tech
            .blueprints_mut()
            .register_holder(agent, HolderKind::Person, A)
            .unwrap();
        initial
            .tech
            .blueprints_mut()
            .transcribe(ENGINEER, KNOW, paper)
            .unwrap();
        initial
            .tech
            .blueprints_mut()
            .transfer(paper, ENGINEER, OLD, Transfer::Delivery)
            .unwrap();
        let host = PaperDayEvidence {
            organization_for_agent: [(agent.into(), "cell".into())].into(),
            district_for_holder: [(agent.into(), "ward".into()), (OLD.into(), "ward".into())]
                .into(),
            custody_facts: a::Facts {
                day: 1,
                locations: [(agent.into(), A.into()), (OLD.into(), A.into())].into(),
                protection: [(
                    OLD.into(),
                    a::Protection {
                        security: 2,
                        detection: 1,
                    },
                )]
                .into(),
                ..Default::default()
            },
        };
        let attempts = [(
            "copy".into(),
            PaperAttempt {
                day: 1,
                agent: agent.into(),
                target: OLD.into(),
                paper: paper.into(),
            },
        )]
        .into();
        for (points, detected) in [(3, false), (4, true)] {
            let mut s = initial.clone();
            let world = i::WorldDay {
                day: 1,
                districts: [(
                    "ward".into(),
                    i::District {
                        investigating_authority: "court".into(),
                        invested_points: points,
                    },
                )]
                .into(),
                organizations: [(
                    "cell".into(),
                    i::OrganizationSnapshot {
                        district: "ward".into(),
                        openness_bp: 4000,
                        action_marks: i::ActionMarks {
                            missing_paper: 1,
                            ..Default::default()
                        },
                        concealment: 4,
                        holdings: Default::default(),
                    },
                )]
                .into(),
                ..Default::default()
            };
            assert!(world.public_counters().unwrap().is_empty());
            let results = s.resolve_paper_day(&world, &host, &attempts).unwrap();
            if detected {
                let PaperDecision::Case(r) = &results["copy"] else {
                    panic!("no inquiry")
                };
                assert_eq!(r.organization, "cell");
                assert_eq!(r.located_district, "ward");
                assert_eq!(s.intel.case_receipts("court"), std::slice::from_ref(r));
                assert!(s.tech.acquisitions().receipt("paper-day:1:copy").is_none());
            } else {
                assert_eq!(
                    results["copy"],
                    PaperDecision::Custody(a::Settlement::Applied(a::Outcome::Theft {
                        took_paper: true,
                        alert: None
                    }))
                );
                assert!(s.intel.case_receipts("court").is_empty());
            }
            assert_eq!(
                s.tech.blueprints().item(paper).unwrap().custody,
                Custody::Held {
                    holder_id: (if detected { OLD } else { agent }).into()
                }
            );
            assert!(
                s.tech
                    .blueprints()
                    .knowledge_eligibility(ENGINEER, A, KNOW)
                    .unwrap()
                    .retained_knowledge
            );
            assert!(
                !s.tech
                    .blueprints()
                    .knowledge_eligibility(agent, A, KNOW)
                    .unwrap()
                    .retained_knowledge
            );
            let after = serde_json::to_vec(&s).unwrap();
            assert!(s.resolve_paper_day(&world, &host, &attempts).is_err());
            assert_eq!(after, serde_json::to_vec(&s).unwrap());
        }
    }
}

mod civic_tests {
    use super::V2SystemsBundle;
    use crate::{gov_amendments as gov, media_v2::press as media, tech_v2::milestones as ms};
    use std::{collections::BTreeMap, num::NonZeroU32};

    const STATE: &str = "civic:polity-A";
    const ORIGIN: &str = "civic:A:capital";
    const RELAY: &str = "civic:A:relay";
    const ABROAD: &str = "civic:B:port";
    const ISOLATED: &str = "civic:B:unconnected";
    const ROOM: &str = "civic:B:press";
    const PRINTER: &str = "civic:B:printer";
    const STORY: &str = "milestone:constitutional_settlement";

    fn register(b: &mut V2SystemsBundle, regimes: &gov::Catalog) {
        let issuer = gov::Authority::Incumbent("civic:issuer".into());
        b.government
            .register(
                STATE,
                issuer.clone(),
                gov::GovernanceClauses {
                    local: gov::LocalGovernance::Gentry,
                    property: gov::PropertySystem::PrivateMarket,
                    central: gov::CentralDecision::Monarch,
                    head: gov::HeadOfState::Hereditary,
                },
                true,
                regimes,
            )
            .unwrap();
        for amendment in [
            gov::Amendment::Local(gov::LocalGovernance::WorkersPeasantsSoldiers),
            gov::Amendment::Property(gov::PropertySystem::PublicRationing),
            gov::Amendment::Central(gov::CentralDecision::VanguardParty),
            gov::Amendment::Head(gov::HeadOfState::CommitteeNominee),
        ] {
            b.government
                .enact(1, STATE, &issuer, amendment, &BTreeMap::new())
                .unwrap();
        }
        let nz = |value| NonZeroU32::new(value).unwrap();
        for market in [ORIGIN, RELAY, ABROAD, ISOLATED] {
            b.press
                .add_market(
                    market,
                    media::Market {
                        population: 100,
                        literacy_bp: 5000,
                        censorship: media::Censorship::Open,
                    },
                )
                .unwrap();
        }
        for (from, to, medium, days) in [
            (ORIGIN, RELAY, media::Medium::LandTelegraph, 1),
            (RELAY, ABROAD, media::Medium::MailSteamer, 2),
            (ORIGIN, ABROAD, media::Medium::MailSteamer, 6),
        ] {
            b.press
                .add_link(
                    from,
                    media::Link {
                        to: to.into(),
                        medium,
                        days: nz(days),
                    },
                )
                .unwrap();
        }
        b.press
            .add_newsroom(media::Newsroom {
                organization: ROOM.into(),
                market: ABROAD.into(),
                printer_payee: PRINTER.into(),
                stance: media::Stance::Conservative,
                paper_g_per_copy: nz(8),
                fee_per_copy: nz(2),
            })
            .unwrap();
        b.print_accounts.paper_grams.insert(ROOM.into(), 100);
        b.print_accounts.cash_minor.insert(ROOM.into(), 100);
        b.print_accounts.cash_minor.insert(PRINTER.into(), 4);
    }

    fn settled() -> BTreeMap<String, gov::DailySettlement> {
        BTreeMap::from([(
            STATE.into(),
            gov::DailySettlement {
                active_civil_war: false,
                active_rebellion: false,
                tax_due: 13,
                tax_settled: 13,
                payroll_due: 7,
                payroll_settled: 7,
            },
        )])
    }

    fn locations() -> BTreeMap<String, ms::Origin> {
        BTreeMap::from([(
            STATE.into(),
            ms::Origin {
                site_id: ORIGIN.into(),
                longitude_e6: 30_000_000,
                latitude_e6: 55_000_000,
            },
        )])
    }

    /// At D180 the comet is still unconsumed and a story is *actually in transit*.
    pub(super) fn pending(b: &mut V2SystemsBundle) {
        let regimes = gov::Catalog::opening_1900().unwrap();
        let milestones = ms::MilestoneCatalog::historical().unwrap();
        register(b, &regimes);
        let settlements = settled();
        let sites = locations();
        let blueprints_before = serde_json::to_vec(b.tech.blueprints()).unwrap();
        for day in 1..=180 {
            if day == 180 {
                // A bad press origin fails *after* government + tech calculation. A real
                // retry of the same day must still succeed without consuming either fact.
                let mut invalid = sites.clone();
                invalid.get_mut(STATE).unwrap().site_id = "civic:unknown-market".into();
                let snapshot = serde_json::to_vec(&*b).unwrap();
                assert!(b
                    .close_civic_and_milestone_day(
                        day,
                        &settlements,
                        &invalid,
                        &[],
                        &regimes,
                        &milestones
                    )
                    .is_err());
                assert_eq!(snapshot, serde_json::to_vec(&*b).unwrap());
            }
            let closed = b
                .close_civic_and_milestone_day(
                    day,
                    &settlements,
                    &sites,
                    &[],
                    &regimes,
                    &milestones,
                )
                .unwrap();
            if day == 30 {
                assert_eq!(closed.regime_firsts.len(), 1);
                assert_eq!(
                    closed.regime_firsts[0].identity.name_zh.as_deref(),
                    Some("苏维埃共和制")
                );
                assert!(closed.regime_firsts[0].origins.contains_key(STATE));
            } else {
                assert!(closed.regime_firsts.is_empty());
            }
            if day < 30 {
                assert!(b
                    .government
                    .polity(STATE)
                    .unwrap()
                    .mature_identity()
                    .is_none());
            }
            if day < 180 {
                assert!(closed.news_dispatched.is_empty() && closed.awareness.is_empty());
                assert!(b.tech.pending_comets().is_empty());
            } else {
                assert_eq!(closed.awareness.len(), 1);
                assert_eq!(closed.news_dispatched, vec![STORY.to_string()]);
            }
        }
        assert_eq!(b.tech.chronicle().entries().len(), 1);
        let e = &b.tech.chronicle().entries()[0];
        assert_eq!(
            (&e.subject_id[..], e.day, e.color),
            (STATE, 180, ms::CometColor::Red)
        );
        assert_eq!(
            e.evidence,
            ms::ObservedFact::ConstitutionalSettlement {
                enacted_regime_changing_amendments: 4,
                consecutive_days_new_regime_in_force: 180,
            }
        );
        assert_eq!(
            blueprints_before,
            serde_json::to_vec(b.tech.blueprints()).unwrap()
        );
        assert_eq!(b.tech.pending_comets().len(), 1);
        assert_eq!(b.press.arrived_at(STORY, ORIGIN), Some(180));
        assert_eq!(b.press.arrived_at(STORY, ABROAD), None);
        assert_eq!(
            b.publish_local_issue(ROOM, STORY, media::Edition::Newspaper, 5),
            Err(media::Error::NotArrived)
        );
        assert_eq!(b.print_accounts.paper_grams[ROOM], 100);
    }

    /// Continue from a D180 save. Arrival, animation and publication each get their
    /// own receipt; none implies the others, and the second route cannot settle twice.
    pub(super) fn finish(b: &mut V2SystemsBundle) {
        let cs = b.tech.take_comets();
        assert_eq!(cs.len(), 1);
        assert_eq!(
            (cs[0].color, cs[0].origin.site_id.as_str()),
            (ms::CometColor::Red, ORIGIN)
        );
        assert!(b.tech.take_comets().is_empty());
        b.press.advance_to(181).unwrap();
        assert_eq!(b.press.arrived_at(STORY, RELAY), Some(181));
        b.press.advance_to(182).unwrap();
        assert_eq!(b.press.arrived_at(STORY, ABROAD), None);
        b.press.advance_to(183).unwrap();
        let dispatch = b.press.local_dispatch(STORY, ABROAD).unwrap();
        assert_eq!(dispatch.headline, b.tech.chronicle().entries()[0].title);
        assert!(b
            .press
            .local_opinion(ABROAD, media::Topic::RegimeChange)
            .is_none());
        assert_eq!(b.print_accounts.paper_grams[ROOM], 100);
        let issue = media::Edition::Newspaper;
        assert_eq!(
            b.publish_local_issue(ROOM, STORY, issue, 5),
            Ok(media::Outcome::Printed {
                day: 183,
                market: ABROAD.into(),
                copies: 5,
                paper_g: 40,
                paid: 10,
                payee: PRINTER.into(),
            })
        );
        let reaction = b
            .press
            .local_opinion(ABROAD, media::Topic::RegimeChange)
            .unwrap();
        assert_eq!(
            (
                reaction.attention,
                reaction.debate,
                reaction.hidden_discontent
            ),
            (5, 5, 0)
        );
        assert!(b
            .press
            .local_opinion(ORIGIN, media::Topic::RegimeChange)
            .is_none());
        assert!(b
            .press
            .local_opinion(ISOLATED, media::Topic::RegimeChange)
            .is_none());
        assert_eq!(b.press.arrived_at(STORY, ISOLATED), None);
        assert_eq!(
            (
                b.print_accounts.paper_grams[ROOM],
                b.print_accounts.cash_minor[ROOM],
                b.print_accounts.cash_minor[PRINTER]
            ),
            (60, 90, 14)
        );
        let paid_once = b.print_accounts.clone();
        b.press.advance_to(186).unwrap();
        assert_eq!(b.press.arrived_at(STORY, ABROAD), Some(183));
        assert_eq!(
            b.publish_local_issue(ROOM, STORY, issue, 5),
            Err(media::Error::Duplicate)
        );
        assert_eq!(paid_once, b.print_accounts);
        assert_eq!(b.tech.chronicle().entries().len(), 1);
    }

    #[test]
    fn daily_settlements_name_regime_before_red_comet_then_press_pays_on_local_arrival() {
        let mut b = V2SystemsBundle::from_opening_1900().unwrap();
        pending(&mut b);
        finish(&mut b);
    }

    #[test]
    fn missed_payroll_after_naming_restarts_the_milestone_evidence_not_the_constitution() {
        let mut b = V2SystemsBundle::from_opening_1900().unwrap();
        let regimes = gov::Catalog::opening_1900().unwrap();
        let milestones = ms::MilestoneCatalog::historical().unwrap();
        register(&mut b, &regimes);
        let sites = locations();
        for day in 1..=211 {
            let mut settlements = settled();
            if day == 31 {
                settlements.get_mut(STATE).unwrap().payroll_settled -= 1;
            }
            let closed = b
                .close_civic_and_milestone_day(
                    day,
                    &settlements,
                    &sites,
                    &[],
                    &regimes,
                    &milestones,
                )
                .unwrap();
            assert_eq!(closed.regime_firsts.len(), usize::from(day == 30));
            if day >= 30 {
                assert!(b
                    .government
                    .polity(STATE)
                    .unwrap()
                    .mature_identity()
                    .is_some());
            }
            assert_eq!(closed.awareness.len(), usize::from(day == 211));
        }
        assert_eq!(b.tech.chronicle().entries()[0].day, 211);
    }
}

// Receipt-bound use of the actual historical catalogue and the real organization kernel.
mod event_tests {
    use super::*;
    use crate::{events_v2 as ev, org_v2::showdown as org};
    use std::collections::BTreeMap;
    const ORG: &str = "district-board";
    const ACTOR: &str = "district-mandate";
    const REGION: &str = "transvaal_reconstruction";
    const FIRST: &str = "british_reconstruction.agenda";
    const NEXT: &str = "british_reconstruction.accord";

    fn snapshot() -> ev::Snapshot {
        ev::Snapshot {
            year: 1902,
            day: 10,
            scopes: BTreeMap::from([(
                REGION.into(),
                ev::District {
                    authority: ACTOR.into(),
                    faction: Some((ORG.into(), 17)),
                    facts: [
                        (ev::Metric::PeaceInForce, 1),
                        (ev::Metric::Petitions, 2),
                        (ev::Metric::FoodShortfall, 0),
                    ]
                    .into(),
                    ..Default::default()
                },
            )]),
        }
    }
    fn contest() -> EventShowdown {
        let claim = |bp| org::AssetClaim {
            control_bp: bp,
            realization_bp: 10000,
        };
        EventShowdown {
            contest: org::Contest {
                challenger: org::Strength {
                    armed: 30,
                    economic_supply: 80,
                },
                incumbent: org::Strength {
                    armed: 40,
                    economic_supply: 20,
                },
            },
            split: Some(org::Split {
                new_center: "second-board".into(),
                by_asset: [
                    ("cash:notes".into(), claim(5000)),
                    ("cash:silver".into(), claim(2000)),
                    ("lot:paper".into(), claim(3000)),
                    ("asset:press".into(), claim(10000)),
                ]
                .into(),
            }),
        }
    }
    /// Leaves real journal, slots, available asset ledger and organization kernel nonempty.
    pub(super) fn seed_event_assets(b: &mut V2SystemsBundle) -> ev::Snapshot {
        let f = |bp| org::Faction::new(bp, org::Camp::RivalCenter).unwrap();
        b.organizations
            .insert(
                ORG,
                org::Organization::new(
                    org::Owner::Independent,
                    [
                        ("farmers".into(), f(3000)),
                        ("delegates".into(), f(4500)),
                        ("administration".into(), f(2500)),
                    ]
                    .into(),
                )
                .unwrap(),
            )
            .unwrap();
        b.bind_event_faction_slot(ORG, 17, "farmers").unwrap();
        b.bind_event_faction_slot(ORG, 4, "delegates").unwrap();
        b.organizations
            .advance(ORG, "farmers", org::DemandKind::Treatment, 9500)
            .unwrap();
        b.organizations
            .advance(ORG, "delegates", org::DemandKind::Power, 9700)
            .unwrap();
        b.holdings.insert(
            ORG.into(),
            [
                ("cash:notes".into(), 202),
                ("cash:silver".into(), 150),
                ("lot:paper".into(), 110),
                ("asset:press".into(), 1),
            ]
            .into(),
        );
        let mut w = snapshot();
        let first = b
            .choose_faction_event(&w, ACTOR, FIRST, "local", None)
            .unwrap();
        assert_eq!(
            (
                first.faction.as_str(),
                first.efficiency_bp,
                first.demand.progress_bp
            ),
            ("farmers", 7000, 10000)
        );
        assert_eq!(first.outcome, None);
        w.day += 1;
        w.scopes.get_mut(REGION).unwrap().faction = Some((ORG.into(), 4));
        w
    }

    pub(super) fn populate(b: &mut V2SystemsBundle) {
        let _ = seed_event_assets(b);
    }

    #[test]
    fn observed_event_branch_stalls_operations_then_reallocates_real_portfolios_once() {
        let mut b = V2SystemsBundle::from_opening_1900().unwrap();
        let mut w = seed_event_assets(&mut b);
        let c = ev::Catalog::embedded().unwrap();
        let original = b.holdings[ORG].clone();
        assert_eq!(b.organizations.get(ORG).unwrap().efficiency_bp(), 7000);
        w.scopes
            .get_mut(REGION)
            .unwrap()
            .facts
            .insert(ev::Metric::FoodShortfall, 1);
        assert!(!c.offers(&w, &b.events, ACTOR).contains_key(NEXT));
        assert!(b
            .choose_faction_event(&w, ACTOR, NEXT, "local", Some(&contest()))
            .is_err());
        w.scopes
            .get_mut(REGION)
            .unwrap()
            .facts
            .insert(ev::Metric::FoodShortfall, 0);
        assert!(c.offers(&w, &b.events, ACTOR).contains_key(NEXT));
        let r = b
            .choose_faction_event(&w, ACTOR, NEXT, "local", Some(&contest()))
            .unwrap();
        let org::Outcome::Breakaway {
            new_center,
            transferred,
        } = r.outcome.unwrap()
        else {
            panic!("no breakaway");
        };
        assert_eq!(
            r.demand,
            org::Demand {
                kind: org::DemandKind::Power,
                progress_bp: org::FULL
            }
        );
        assert_eq!(new_center, "second-board");
        assert_eq!(transferred, b.holdings["second-board"]);
        assert_eq!(
            (
                transferred["cash:notes"],
                transferred["cash:silver"],
                transferred["lot:paper"],
                transferred["asset:press"]
            ),
            (101, 30, 33, 1)
        );
        for (asset, amount) in &original {
            assert_eq!(
                b.holdings[ORG][asset] + b.holdings["second-board"][asset],
                *amount
            );
        }
        assert!(!b
            .organizations
            .get(ORG)
            .unwrap()
            .factions()
            .contains_key("delegates"));
        assert_eq!(
            b.organizations.get("second-board").unwrap().factions()["delegates"].control_bp(),
            org::FULL
        );
        assert!(!b.faction_slots[ORG].contains_key(&4));
        assert_eq!(b.events.decisions()[NEXT].receipt, r.receipt);
        let bytes = serde_json::to_vec(&b).unwrap();
        let mut loaded: V2SystemsBundle = serde_json::from_slice(&bytes).unwrap();
        assert!(loaded
            .choose_faction_event(&w, ACTOR, NEXT, "local", Some(&contest()))
            .is_err());
        assert_eq!(serde_json::to_vec(&loaded).unwrap(), bytes);
    }
    #[test]
    fn incomplete_showdown_cannot_partially_advance_an_event_or_move_an_asset() {
        let mut b = V2SystemsBundle::from_opening_1900().unwrap();
        let w = seed_event_assets(&mut b);
        let mut bad = contest();
        bad.split.as_mut().unwrap().by_asset.remove("cash:silver");
        let old = serde_json::to_vec(&b).unwrap();
        assert!(b
            .choose_faction_event(&w, ACTOR, NEXT, "local", Some(&bad))
            .is_err());
        assert!(b
            .choose_faction_event(&w, "no-mandate", NEXT, "local", Some(&contest()))
            .is_err());
        assert!(b
            .choose_faction_event(&w, ACTOR, NEXT, "local", None)
            .is_err());
        assert!(b.bind_event_faction_slot(ORG, 4, "administration").is_err());
        assert_eq!(serde_json::to_vec(&b).unwrap(), old);
    }
}

mod route_tests {
    use super::*;
    use crate::diplomacy_v2::{Clause, Mode, Registry, Right, Treaty};
    const FR: &str = "country_fra";
    const UK: &str = "british_isles_1900";
    const BE: &str = "kingdom_of_belgium";
    const DE: &str = "german_empire";
    const RAIL: &str = "rail:fr_paris__be_brussels";
    const SEA: &str = "sea:gb_dover__fr_calais";
    fn leg(id: &str) -> RouteLeg<'_> {
        RouteLeg {
            corridor: id,
            reverse: false,
        }
    }
    pub(super) fn populate(b: &mut V2SystemsBundle) {
        b.routes.set_port_authority("gb_dover", UK).unwrap();
        b.routes.set_port_authority("fr_calais", FR).unwrap();
        b.routes.set_war(FR, DE, true).unwrap();
    }
    // A hypothetical in-game decision, not an invented 1900 opening treaty.
    fn instrument(b: &mut V2SystemsBundle, id: &str, parties: &[&str], clauses: &[Clause]) {
        let t = Treaty {
            id: id.into(),
            title: format!("Scenario fixture {id}"),
            signed: 19000101,
            modeled_from: 19000101,
            until_exclusive: Some(19000110),
            parties: parties.iter().map(|s| (*s).to_string()).collect(),
            clauses: clauses.iter().cloned().collect(),
        };
        b.diplomacy
            .insert(t, &Registry::canonical().unwrap())
            .unwrap();
    }
    fn grant(a: &str, b: &str, r: Right) -> Clause {
        Clause::Access {
            grantor: a.into(),
            visitor: b.into(),
            right: r,
        }
    }
    fn closure(e: &str, m: Mode) -> Clause {
        Clause::Blockade {
            issuer: DE.into(),
            target: FR.into(),
            edge: e.into(),
            mode: m,
        }
    }
    #[test]
    fn real_land_and_sea_links_obey_active_passage_and_matched_wartime_blockade() {
        use RouteGate::*;
        use RoutePurpose::*;
        let mut b = V2SystemsBundle::from_opening_1900().unwrap();
        let open = Reachable {
            gauge_handling_minutes: 0,
        };
        assert_eq!(
            b.route_gate(FR, &[leg(RAIL)], OrdinaryConnection).unwrap(),
            open
        );
        assert_eq!(
            b.route_gate(FR, &[leg(SEA)], OrdinaryConnection).unwrap(),
            open
        );
        assert_eq!(
            b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(),
            MissingRight { grantor: BE.into() }
        );
        assert!(matches!(
            b.route_gate(FR, &[leg(SEA)], TreatyTransit).unwrap(),
            UnknownPortAuthority { .. }
        ));
        b.routes.set_port_authority("gb_dover", UK).unwrap();
        b.routes.set_port_authority("fr_calais", FR).unwrap();
        assert_eq!(
            b.route_gate(FR, &[leg(SEA)], TreatyTransit).unwrap(),
            MissingRight { grantor: UK.into() }
        );
        instrument(
            &mut b,
            "bundle.fixture.rights",
            &[FR, BE, UK],
            &[grant(BE, FR, Right::Transit), grant(UK, FR, Right::Transit)],
        );
        assert_eq!(b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(), open);
        assert_eq!(b.route_gate(FR, &[leg(SEA)], TreatyTransit).unwrap(), open);
        assert_eq!(
            b.route_gate(FR, &[leg(RAIL)], TreatySupply).unwrap(),
            MissingRight { grantor: BE.into() }
        );
        instrument(
            &mut b,
            "bundle.fixture.block",
            &[DE, UK],
            &[closure(RAIL, Mode::Land), closure(SEA, Mode::Land)],
        );
        // A signed blockade clause is inert until the matching pair is at war.
        assert_eq!(b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(), open);
        b.routes.set_war(DE, FR, true).unwrap();
        assert_eq!(
            b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(),
            Blocked {
                issuer: DE.into(),
                corridor: RAIL.into()
            }
        );
        assert_eq!(b.route_gate(FR, &[leg(SEA)], TreatyTransit).unwrap(), open); // wrong mode
        assert_eq!(
            b.route_gate(BE, &[leg(RAIL)], OrdinaryConnection).unwrap(),
            open
        ); // other target
        instrument(
            &mut b,
            "bundle.fixture.sea",
            &[DE, UK],
            &[closure(SEA, Mode::Sea)],
        );
        assert_eq!(
            b.route_gate(FR, &[leg(SEA)], TreatyTransit).unwrap(),
            Blocked {
                issuer: DE.into(),
                corridor: SEA.into()
            }
        );
        b.diplomacy.repudiate("bundle.fixture.sea", DE).unwrap();
        assert_eq!(b.route_gate(FR, &[leg(SEA)], TreatyTransit).unwrap(), open);
        assert!(matches!(
            b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(),
            Blocked { .. }
        ));
        b.routes.set_war(FR, DE, false).unwrap();
        assert_eq!(b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(), open);
        b.diplomacy.advance_to(19000110).unwrap();
        assert_eq!(
            b.route_gate(FR, &[leg(RAIL)], TreatyTransit).unwrap(),
            MissingRight { grantor: BE.into() }
        );
    }
    #[test]
    fn route_topology_and_unopened_panama_cannot_be_overridden_by_paper_rights() {
        let mut b = V2SystemsBundle::from_opening_1900().unwrap();
        use RouteGate::*;
        use RoutePurpose::*;
        instrument(
            &mut b,
            "bundle.fixture.transit",
            &[UK, FR],
            &[grant(UK, FR, Right::Transit)],
        );
        assert_eq!(
            b.route_gate(FR, &[leg("panama_canal")], TreatyTransit)
                .unwrap(),
            NotOperating {
                corridor: "panama_canal".into()
            }
        );
        let atlantic = "sea:us_new_york_city__pa_colon";
        let pacific = "sea:pa_panama_city__ec_guayaquil";
        for edge in [atlantic, pacific] {
            assert_eq!(
                b.route_gate(FR, &[leg(edge)], OrdinaryConnection).unwrap(),
                Reachable {
                    gauge_handling_minutes: 0
                }
            );
        }
        assert_eq!(
            b.route_gate(FR, &[leg(atlantic), leg(pacific)], OrdinaryConnection)
                .unwrap(),
            Disconnected {
                corridor: pacific.into()
            }
        );
        let berlin = leg("rail:de_berlin__pl_warsaw");
        let petersburg = leg("rail:pl_warsaw__ru_saint_petersburg");
        assert_eq!(
            b.route_gate(FR, &[berlin], OrdinaryConnection).unwrap(),
            Reachable {
                gauge_handling_minutes: 0
            }
        );
        assert_eq!(
            b.route_gate(FR, &[berlin, petersburg], OrdinaryConnection)
                .unwrap(),
            Reachable {
                gauge_handling_minutes: 120
            }
        );
        assert_eq!(
            b.route_gate(
                FR,
                &[
                    RouteLeg {
                        reverse: true,
                        ..petersburg
                    },
                    RouteLeg {
                        reverse: true,
                        ..berlin
                    }
                ],
                OrdinaryConnection
            )
            .unwrap(),
            Reachable {
                gauge_handling_minutes: 120
            }
        );
        assert_eq!(
            b.route_gate(
                FR,
                &[leg("rail:de_berlin__ru_saint_petersburg")],
                OrdinaryConnection
            )
            .unwrap(),
            Reachable {
                gauge_handling_minutes: 120
            }
        );
    }
}

#[test]
fn live_ten_domain_archive_is_canonical_and_continues_each_pending_obligation_once() {
    use crate::intel_v2::covert as i;
    let mut original = V2SystemsBundle::from_opening_1900().unwrap();
    event_tests::populate(&mut original);
    route_tests::populate(&mut original);
    trade_tests::pending(&mut original);
    civic_tests::pending(&mut original);
    let inquiry = i::WorldDay {
        day: 180,
        districts: [(
            "ward".into(),
            i::District {
                investigating_authority: "registry".into(),
                invested_points: 4,
            },
        )]
        .into(),
        organizations: [(
            "group".into(),
            i::OrganizationSnapshot {
                district: "ward".into(),
                openness_bp: 1000,
                action_marks: i::ActionMarks {
                    missing_paper: 1,
                    ..Default::default()
                },
                concealment: 1,
                holdings: Default::default(),
            },
        )]
        .into(),
        ..Default::default()
    };
    original.intel.advance(&inquiry).unwrap();
    assert_eq!(original.intel.case_receipts("registry").len(), 1);
    assert!(!original.signed_cultural_contacts().is_empty());
    assert!(!original.treaties().records().is_empty());
    assert!(!original.holdings.is_empty());
    let bytes = serde_json::to_vec(&original).unwrap();
    let mut restored: V2SystemsBundle = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(bytes, serde_json::to_vec(&restored).unwrap());
    for s in [&mut original, &mut restored] {
        trade_tests::continue_pending(s);
        civic_tests::finish(s);
        assert_eq!(s.intel.case_receipts("registry").len(), 1);
    }
    let final_bytes = serde_json::to_vec(&original).unwrap();
    assert_ne!(bytes, final_bytes);
    assert_eq!(final_bytes, serde_json::to_vec(&restored).unwrap());
    let reread: V2SystemsBundle = serde_json::from_slice(&final_bytes).unwrap();
    assert_eq!(final_bytes, serde_json::to_vec(&reread).unwrap());
}
#[test]
fn archive_rejects_unknown_version_and_broken_native_contract_book() {
    let b = V2SystemsBundle::from_opening_1900().unwrap();
    let clean = serde_json::to_value(&b).unwrap();
    for (path, value) in [
        ("/format", serde_json::json!("future")),
        ("/bargaining/version", serde_json::json!(999)),
    ] {
        let mut damaged = clean.clone();
        *damaged.pointer_mut(path).unwrap() = value;
        assert!(serde_json::from_value::<V2SystemsBundle>(damaged).is_err());
    }
}

mod nine_pillars_immersion {
    use serde_json::Value;
    use std::{fs, path::{Path, PathBuf}};

    const MODULES: [&str; 9] = [
        "gov_amendments", "character_v2", "events_v2", "transport_v2", "intel_v2",
        "media_v2", "org_v2", "diplomacy_v2", "culture_v2",
    ];
    const FORBIDDEN_KEYS: &[&str] = &[
        "historical_basis", "historical_context", "source", "sources", "source_title",
        "citation", "citations", "reference", "references", "dev_note", "audit_note",
        "coordinate_source", "scope_note", "route_note", "evidence", "provenance", "calibration",
    ];
    const FORBIDDEN_COPY: &[&str] = &[
        "仅供参考", "模型估计", "待人工复核", "史实原型", "按原始普查", "未强行细分",
        "按当年资料", "待核", "开发备注", "测试口径",
    ];
    fn files(dir: &Path, extension: &str, output: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                files(&path, extension, output);
            } else if path.extension().and_then(|s| s.to_str()) == Some(extension) {
                output.push(path);
            }
        }
    }
    fn no_copy(text: &str, path: &str) {
        for term in FORBIDDEN_COPY {
            assert!(!text.contains(term), "{path}: runtime text contains {term}");
        }
    }
    fn check_json(value: &Value, path: &str) {
        match value {
            Value::Object(map) => {
                for (key, value) in map {
                    let key_path = format!("{path}/{key}");
                    assert!(
                        !FORBIDDEN_KEYS.contains(&key.to_ascii_lowercase().as_str()),
                        "{key_path}: move editorial metadata to the offline archive"
                    );
                    check_json(value, &key_path);
                }
            }
            Value::Array(items) => {
                for (index, value) in items.iter().enumerate() {
                    check_json(value, &format!("{path}/{index}"));
                }
            }
            Value::String(s) => no_copy(s, path),
            _ => {}
        }
    }
    #[test]
    fn opening_catalogues_have_no_runtime_provenance_or_editorial_copy() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let mut catalogues = Vec::new();
        for module in MODULES {
            let dir = data.join(module);
            if dir.exists() {
                files(&dir, "json", &mut catalogues);
            } else {
                assert!(matches!(module, "intel_v2" | "media_v2" | "org_v2"));
            }
        }
        assert!(catalogues.len() >= 7, "all baseline catalogues must be present");
        catalogues.sort();
        for path in catalogues {
            let parsed: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            check_json(&parsed, &path.display().to_string());
        }
    }
    #[test]
    fn migrated_references_still_cover_every_treaty_edge_and_exclusion() {
        const ARCHIVE: &str = include_str!("../../../../docs/v2_9pillars_provenance_archive.md");
        fn archived(name: &str) -> Value {
            let heading = format!("### `{name}`");
            let normalized = ARCHIVE.replace("\r\n", "\n");
            let after = normalized.split_once(&heading).unwrap().1;
            let json = after.split_once("```json\n").unwrap().1.split_once("\n```").unwrap().0;
            serde_json::from_str(json).unwrap()
        }
        let treaty_archive = archived("data/diplomacy_v2/treaties_1900.json");
        let catalogue: Value = serde_json::from_str(include_str!(
            "../../../../data/diplomacy_v2/treaties_1900.json"
        )).unwrap();
        for treaty in catalogue["instruments"].as_array().unwrap() {
            let id = treaty["id"].as_str().unwrap();
            let references = treaty_archive["instruments"][id]["references"].as_array().unwrap();
            assert!(!references.is_empty());
            assert!(references.iter().all(|r| r.as_str().unwrap().starts_with("https://")));
        }
        for (file, text) in [
            ("data/transport_v2/international_rail_1900_expanded.json", include_str!(
                "../../../../data/transport_v2/international_rail_1900_expanded.json"
            )),
            ("data/transport_v2/maritime_corridors_1900.json", include_str!(
                "../../../../data/transport_v2/maritime_corridors_1900.json"
            )),
        ] {
            let catalogue: Value = serde_json::from_str(text).unwrap();
            let offline = archived(file);
            let sources = offline["sources"].as_array().unwrap();
            assert!(!sources.is_empty());
            for group in ["edges", "excluded"] {
                for row in catalogue[group].as_array().unwrap() {
                    let id = row["id"].as_str().unwrap();
                    let evidence = &offline[group][id]["evidence"];
                    let refs: Vec<&Value> = match evidence {
                        Value::Array(list) => list.iter().collect(),
                        Value::String(_) => vec![evidence],
                        _ => Vec::new(),
                    };
                    assert!(!refs.is_empty(), "{file}: {id} has no offline evidence");
                    assert!(refs.iter().all(|id| sources.iter().any(|s| &s["id"] == *id)));
                }
            }
        }
    }
    #[test]
    fn nine_module_runtime_text_has_no_editorial_markers() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for module in MODULES {
            let mut scope = Vec::new();
            files(&src.join(module), "rs", &mut scope);
            assert!(!scope.is_empty(), "missing module {module}");
            scope.sort();
            for path in scope {
                let text = fs::read_to_string(&path).unwrap();
                for line in text.lines() {
                    if line.trim() == "#[cfg(test)]" && !line.starts_with(char::is_whitespace) {
                        break;
                    }
                    if !line.trim_start().starts_with("//") {
                        no_copy(line, &path.display().to_string());
                    }
                }
            }
        }
    }
}
