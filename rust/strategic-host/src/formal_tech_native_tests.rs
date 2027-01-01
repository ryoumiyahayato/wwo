//! One real close. The native wire must preserve the original factory
//! payment and reject a different receipt even if the study is unfinished.
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
use std::{collections::BTreeMap, io};

#[test]
#[ignore = "requires an isolated V164 batch3_joint_v2_branobel_supply D1 native slot"]
fn v164_native_autonomous_research_continuity() -> io::Result<()> {
    use super::{invalid, InitialWorld};
    use crate::formal_bootstrap::{ai::REVIEW_DAYS, organization_registration::OrganizationKind, EconomicOpening};
    use crate::formal_save::{native_slot_summary, read_native_slot};

    fn close(w: &mut InitialWorld) -> io::Result<()> {
        // No production, payroll, tax, teaching or new workshop acceptances.
        let mut boundary = w.clock;
        boundary.advance_minutes(MINUTES_PER_DAY)?;
        w.settle_research_day(boundary);
        w.clock = boundary;
        let day = boundary.current_day();
        let returns = w.pending_workshop_returns(day);
        w.close_workshop_research(day, &returns);
        Ok(())
    }

    fn firm(w: &InitialWorld, owner: &str) -> bool {
        w.organization(owner).is_some_and(|o| o.kind == OrganizationKind::Enterprise)
    }

    #[derive(Debug, PartialEq)]
    struct PlantState {
        operating: String,
        delivered_milli: i64,
        pending_kit: bool,
        daily_batches: Option<i64>,
        total_batches: Option<i64>,
    }

    fn plant_state(w: &InitialWorld, owner: &str, site: &str) -> PlantState {
        PlantState {
            operating: w.production_method(site).and_then(|m| m.operating_id())
                .expect("operating D1 line").to_owned(),
            delivered_milli: w.delivered_machinery(site),
            pending_kit: w.pending_kit(owner).is_some(),
            daily_batches: w.enterprises.industry_daily_batches.get(site).copied(),
            total_batches: w.enterprises.industry_batches.as_ref().and_then(|rows| rows.get(site)).copied(),
        }
    }

    fn charges(w: &InitialWorld, owner: &str) -> usize {
        let account = if w.political_organization(owner).is_some() { w.ledger.default_account(owner) }
            else if firm(w, owner) { w.organization(owner).and_then(|o| o.firm.as_deref())
                .and_then(|id| w.ledger.default_account(id)) }
            else { w.organization_fund(owner) }.expect("research payer");
        w.ledger.account_receipts(&account).filter(|r| !r.incoming && r.kind == "research").count()
    }

    fn check_start(w: &InitialWorld, owner: &str, source: &str) -> bool {
        let day = w.clock.current_day();
        let p = w.research_progress(owner).unwrap();
        let id = p.technology;
        let s = &w.technology.research[owner];
        let r = &s.appropriations[id];
        assert_eq!((p.start_day, p.elapsed_days), (day, 0), "{owner} {id}");
        assert!(!w.autonomous_research_paused(owner) && !w.technology_known_by(owner, id, day));
        assert!(w.owner_prerequisites(owner, s, &w.technologies()[id], day));
        assert!(w.verify_appropriation(owner, id, r, day), "{owner} {id}");
        let bill = w.ledger.payment(&r.payment).unwrap();
        assert_eq!(bill.minute, day * MINUTES_PER_DAY);
        let [primary, practical] = w.school_research_conditions(owner);
        if id == "public_primary_schools" { assert!(primary); }
        if id == "vocational_education" {
            assert!(practical && w.technology_known_by(owner, "public_primary_schools", day));
        }
        let waiting = if let Some(a) = s.joint() {
            let total = a.parties().into_iter().map(|party| {
                let leg = &w.technology.research[party].appropriations[id];
                assert!(w.verify_joint_leg(party, id, leg, day, a));
                w.ledger.payment(&leg.payment).unwrap().amount
            }).sum::<i64>();
            assert_eq!(total, i64::from(p.required_days));
            Some(w.partnership_status(a))
        } else if s.active.as_ref().unwrap().workshop_required {
            Some(w.workshop_block(owner).unwrap_or("等待新验收班").to_owned())
        } else { None };
        eprintln!("V164 {source} D{day} owner={owner} enterprise={} topic={id} paid={} payer={} progress=0/{} primary={primary} practical={practical} waiting={waiting:?}",
            firm(w, owner), bill.amount, r.payer, p.required_days);
        waiting.is_none()
    }

    fn blocked(w: &InitialWorld, owner: &str) {
        let government = w.political_organization(owner).is_some();
        let cap = if government { Some(w.discretionary_cash(owner) / 2) }
            else if firm(w, owner) { w.workshop_license_budget(owner) }
            else { w.autonomous_civic_research_funds(owner).map(|(_, _, n)| n) };
        let mandate = government.then(|| w.diplomatic_mandate(owner));
        let pressure = government.then(|| w.fiscal_standing(owner).is_some_and(|s| s.under_pressure));
        let routes = (!government).then(|| w.local_research_returns(owner,
            &w.dynamic_crises.industry_effects(w.clock.current_day())).unwrap_or_default());
        let cheapest = w.ranked_research(owner, routes.as_ref()).filter(|(id, _, _)| !w.defer_automatic_study(owner, id))
            .map(|(id, t, _)| (w.study_cost(owner, id, t.research_days), id)).min();
        let proposal = w.open_proposal(owner).map(|p| w.proposal_status(owner, p));
        let school = w.population.invoiced_classes().any(|(_, c)| c.government == owner);
        eprintln!("V164 research-calendar D{} owner={owner} no_start mandate={mandate:?} pressure={pressure:?} paused={} slot={} patent_pending={} cap={cap:?} cheapest_not_deferred={cheapest:?} proposal={proposal:?} paid_school={school}",
            w.clock.current_day(), w.autonomous_research_paused(owner), w.research_slot_available(owner, false),
            w.patent_request(owner).is_some());
    }

    let bad = || invalid("expected WWO_B3_SUPPLY_RESUME under WWO_ISOLATED_LOCAL_ROOT/wwo-b3-joint-<pid>-<stamp>/joint-d1.wwob");
    let path = |key: &str| std::fs::canonicalize(std::env::var_os(key).filter(|p| !p.is_empty()).ok_or_else(bad)?);
    let root = path("WWO_ISOLATED_LOCAL_ROOT")?;
    let slot = path("WWO_B3_SUPPLY_RESUME")?;
    let dir = slot.parent().filter(|p| p.parent() == Some(root.as_path())).ok_or_else(bad)?;
    let (pid, stamp) = dir.file_name().and_then(|n| n.to_str()).and_then(|s| s.strip_prefix("wwo-b3-joint-"))
        .and_then(|s| s.split_once('-')).ok_or_else(bad)?;
    if pid.parse::<u32>().is_err() || stamp.parse::<u128>().is_err()
        || !pid.bytes().chain(stamp.bytes()).all(|b| b.is_ascii_digit())
        || slot.file_name().and_then(|n| n.to_str()) != Some("joint-d1.wwob") { return Err(bad()); }
    let summary = native_slot_summary(&slot)?;
    if summary.economic_opening != EconomicOpening::JointIndustryRetailLamps1900V164
        || summary.clock.total_minutes != MINUTES_PER_DAY || summary.clock.subminute_millis != 0 {
        return Err(invalid("expected V164 D1 at midnight"));
    }
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap = WorldBootstrap::load_current_game(&data, &water)?;
    let mut w = read_native_slot(&slot, &bootstrap)?;
    assert_eq!(w.clock.snapshot(), summary.clock);
    let pump = crate::tech_pm::catalog().method("coal_mine.steam_drainage")?;
    let original = w.enterprises.lines.values().find(|line| line.plant.namdang_site()).expect("Namdang working");
    assert_eq!(original.state.operating_id(), Some("coal_mine"));
    assert!(!w.research_conversion(&original.plant, "coal_mine", pump));
    let ordinary = w.enterprises.lines.values().find(|line|
        line.state.operating_id() == Some("coal_mine") && !line.plant.namdang_site()).expect("ordinary mine");
    assert!(w.research_conversion(&ordinary.plant, "coal_mine", pump));
    let (mut stills, mut chemicals, mut untrained_stills, mut opening_stills) = (0, 0, 0, 0);
    for (firm, &n) in &w.enterprises.industry_daily_batches {
        let Some(line) = w.enterprises.lines.get(firm) else { continue };
        let plant = &line.plant;
        if n <= 0 || !matches!(plant.recipe.as_str(), "oil_refinery" | "chemical_works") { continue; }
        let owner = plant.organization();
        let method = line.method_on(1).expect("D1 production method");
        let expand = w.can_expand_industrial_line(plant);
        let reinstall = w.can_commission_method(&owner, plant, &method.id);
        if method.id == "oil_refinery" && n <= plant.original_still_batches() {
            assert!(!w.industrial_observations_started(&owner, "chemical_processing"), "{firm}");
            if !w.technology_known_by(&owner, "chemical_processing", 0) {
                assert!(!w.technology_known_by(&owner, "chemical_processing", 1), "{firm}");
                let (site, current) = w.research_line(&owner).expect("operating refinery");
                assert_eq!(current, method.id.as_str());
                let path = w.missing_research(&owner, method.required_technologies());
                let topics = ["chemical_processing", "petroleum_distillation"];
                // Opening distillation knowledge stops the prerequisite walk.
                if w.technology_known_by(&owner, "petroleum_distillation", 0) {
                    assert!(path.is_empty(), "{firm} {path:?}");
                    assert!(expand && reinstall, "{firm}");
                    opening_stills += 1;
                } else {
                    assert_eq!(path, std::collections::BTreeSet::from(topics), "{firm}");
                    assert!(!expand && !reinstall, "{firm}");
                    untrained_stills += 1;
                }
                // A paid D1 shift alone cannot sponsor a copy at either check.
                assert!(!w.has_expansion_research_use(&owner, site), "{firm}");
                let returns = w.local_research_returns(&owner, &w.dynamic_crises.industry_effects(1)).unwrap_or_default();
                let ranked = w.ranked_effects(&owner, Some(&returns));
                for id in topics {
                    assert!(!ranked.contains_key(id) && !w.autonomous_research_has_effect(&owner, id), "{firm} {id}");
                }
            }
            stills += 1;
        } else if method.recipe == "chemical_works" { chemicals += 1; }
        else { continue; }
        assert_eq!(w.last_production_close(&owner), Some((1, n)), "{owner}");
        for tech in method.required_technologies() {
            let opening = w.technology_known_by(&owner, tech, 0);
            let known = w.technology_known_by(&owner, tech, 1);
            let observed = w.industrial_observations_started(&owner, tech);
            eprintln!("V164 D1 owner={owner} batches={n} method={} tech={tech} known_d0={opening} known_d1={known} observed={observed} expand={expand} reinstall={reinstall}", method.id);
            assert_eq!(known, opening, "{owner} {tech}");
            assert!(known || (!expand && !reinstall), "{owner} {tech}");
        }
        for target in crate::tech_pm::catalog().methods().filter(|m| m.recipe == method.recipe && m.id != method.id) {
            assert!(!w.can_commission_method(&owner, plant, &target.id)
                || target.unlocked(w.clock, |tech| w.technology_known_by(&owner, tech, 0)), "{owner} {}", target.id);
        }
    }
    assert!(stills > 0, "no settled original refinery shift");
    assert!(untrained_stills > 0, "no original refinery needing distillation and its prerequisite");
    assert!(opening_stills > 0, "no original refinery holding distillation without chemical processing");
    let (mut classes, mut fees, mut taught, mut practice) = (0, 0_i128, 0_u64, 0_u64);
    for (pool, c) in w.population.invoiced_classes() {
        assert!(w.verified_invoice(pool, c, true).is_some(), "{} {pool}", c.government);
        let (theory, practical) = c.term.as_ref().unwrap().adoption_hours();
        classes += 1;
        fees += i128::from(c.paid_centimes);
        taught += theory;
        practice += practical;
    }
    let active = w.technology.research.values().filter(|s| s.active.is_some()).count();
    eprintln!("V164 native D1 active={active} original_still_shifts={stills} chemical_shifts={chemicals} paid_classes={classes} school_paid={fees} theory_hours={taught} practical_hours={practice}");

    // Prefer an enterprise. If the native close only commissioned government
    // work, keep following it while seeking the first firm in this same cycle.
    let mut tracked = BTreeMap::<String, (String, i64, i64)>::new();
    let mut ordinary_d1 = Vec::new();
    let mut commissioning_d1 = BTreeMap::new();
    let mut found = false;
    let mut found_firm = false;
    let mut firm_reviews = 0;
    loop {
        let day = w.clock.current_day();
        let mut renew = Vec::<String>::new();
        for (owner, (id, start, end)) in &tracked {
            assert_eq!(charges(&w, owner), 1, "{owner}");
            if day < *end {
                let p = w.research_progress(owner).expect("paid project lost before maturity");
                assert_eq!((p.technology, p.start_day, p.elapsed_days), (id.as_str(), *start, day - *start));
                assert!(!w.technology_known_by(owner, id, day));
                continue;
            }
            assert_eq!(w.technology.research[owner].completed.get(id), Some(end));
            assert!(w.technology_known_by(owner, id, day) && w.research_progress(owner).is_none());
            if day == *end {
                assert!(!w.eligible_research(owner).any(|(key, _, _)| w.technology_known_by(owner, key, day)));
                eprintln!("V164 research-calendar D{day} owner={owner} completed={id} elapsed={}", end - start);
            }
            renew.push(owner.clone());
        }
        let seek_firm = !found_firm && day <= REVIEW_DAYS;
        let reviewed = if day > 1 && (seek_firm || !renew.is_empty()) {
            w.review_native_research_calendar(&renew, !found && seek_firm, seek_firm)?
        } else { Vec::new() };
        for owner in renew {
            let (id, _, end) = &tracked[&owner];
            if reviewed.contains(&owner) {
                if let Some(next) = w.research_progress(&owner) {
                    assert_ne!(next.technology, id.as_str());
                    assert_eq!(charges(&w, &owner), 2);
                    check_start(&w, &owner, "research-calendar renewal");
                } else {
                    assert_eq!(charges(&w, &owner), 1);
                    blocked(&w, &owner);
                }
            } else if day < *end + REVIEW_DAYS - 1 { continue; }
            else { eprintln!("V164 research-calendar owner={owner} no appointment within {REVIEW_DAYS} days"); }
            tracked.remove(&owner);
        }
        if seek_firm {
            let source = if day == 1 { "native" } else { "research-calendar" };
            let mut candidates = Vec::new();
            for (owner, state) in &w.technology.research {
                let Some(active) = &state.active else { continue };
                if day > 1 && active.start_day != day { continue; }
                let p = w.research_progress(owner).expect("active order missing after restore");
                let enterprise = firm(&w, owner);
                if found && !enterprise { continue; }
                assert_eq!(charges(&w, owner), 1, "{owner}");
                if check_start(&w, owner, source) {
                    if day == 1 {
                        let receipt = &state.appropriations[p.technology];
                        ordinary_d1.push((owner.clone(), p.technology.to_owned(), p.start_day,
                            p.required_days, receipt.payment.clone(), receipt.payer.clone()));
                        // Operator knowledge is only queryable on the current day.
                        if let Some((plant, current)) = w.research_line(owner).filter(|_| enterprise) {
                            assert!(!w.operator_pm_known_on(owner, plant, p.technology, day));
                            let mut rights = Vec::new();
                            for method in crate::tech_pm::catalog().methods().filter(|m| {
                                m.recipe == plant.recipe && m.required_technologies().any(|id| id == p.technology)
                                    && (m.id == current || w.research_conversion(plant, current, m))
                            }) {
                                let allowed = w.can_commission_method(owner, plant, &method.id);
                                assert!(!allowed, "{owner} {} before {}", method.id, p.technology);
                                rights.push((method.id.clone(), allowed));
                            }
                            if !rights.is_empty() {
                                let site = plant.firm();
                                let before = plant_state(&w, owner, &site);
                                commissioning_d1.insert(owner.clone(), (site, before, rights));
                            }
                        }
                    }
                    candidates.push((!enterprise, owner.clone(), p.technology.to_owned(), i64::from(p.required_days)));
                }
            }
            if let Some((other, owner, id, duration)) = candidates.into_iter().min() {
                found = true;
                found_firm = !other;
                tracked.insert(owner, (id, day, day + duration));
            }
            if !found_firm {
                for owner in reviewed.iter().filter(|id| firm(&w, id)) {
                    if firm_reviews < 2 && w.research_progress(owner).is_none() { blocked(&w, owner); }
                    firm_reviews += 1;
                }
                if day == REVIEW_DAYS {
                    eprintln!("V164 research-calendar D{day} no calendar-only enterprise study, D2-D{day} enterprise reviews={firm_reviews}");
                }
            }
        }
        if tracked.is_empty() && (found_firm || day >= REVIEW_DAYS) { break; }
        close(&mut w)?;
    }

    // Only research advanced. Restore just that book into an empty map so
    // restore_research's merge cannot hide an omitted project or receipt.
    let day = w.clock.current_day();
    let saved = serde_json::to_value(&w.technology.research)?;
    let book = serde_json::from_value(saved.clone())?;
    w.technology.research.clear();
    w.restore_research(book)?;
    assert_eq!(serde_json::to_value(&w.technology.research)?, saved);

    let mut unlocked = 0;
    for (owner, id, start, required, payment, payer) in &ordinary_d1 {
        let state = &w.technology.research[owner];
        let receipt = &state.appropriations[id];
        assert_eq!((&receipt.payment, &receipt.payer), (payment, payer), "{owner} {id}");
        assert!(w.verify_appropriation(owner, id, receipt, *start), "{owner} {id}");
        let bill = w.ledger.payment(payment).unwrap();
        let duration = i64::from(*required);
        assert_eq!((bill.minute, bill.amount), (*start * MINUTES_PER_DAY, duration), "{owner} {id}");
        // A scheduled renewal has its own appropriation. The initial order stays paid once.
        assert_eq!(charges(&w, owner), state.appropriations.len(), "{owner} {id}");
        let due = *start + duration;
        let completed = state.completed.get(id).copied();
        let elapsed = if day >= due {
            assert_eq!(completed, Some(due), "{owner} {id}");
            assert!(!w.technology_known_by(owner, id, due - 1) && w.technology_known_by(owner, id, due),
                "{owner} {id}");
            assert!(w.research_progress(owner).is_none_or(|p| p.technology != id.as_str()), "{owner} {id}");
            due - *start
        } else {
            assert!(completed.is_none() && !w.technology_known_by(owner, id, day), "{owner} {id}");
            let p = w.research_progress(owner).expect("unfinished D1 order missing");
            assert_eq!((p.technology, p.start_day, p.elapsed_days, p.required_days),
                (id.as_str(), *start, day - *start, *required), "{owner} {id}");
            p.elapsed_days
        };
        eprintln!("V164 research-calendar D{day} owner={owner} topic={id} start=D{start} due=D{due} completed_day={completed:?} progress={elapsed}/{required} paid={} payer={payer} receipt={payment}", bill.amount);
        let Some((site, before, rights)) = commissioning_d1.get(owner) else { continue };
        assert_eq!(&plant_state(&w, owner, site), before, "{owner} {site} {id}");
        let (plant, current) = w.research_line(owner).expect("D1 research line lost");
        assert_eq!(&plant.firm(), site, "{owner}");
        for (target, was_allowed) in rights {
            let allowed = w.can_commission_method(owner, plant, target);
            if *was_allowed || !allowed { continue; }
            let end = completed.expect("commissioning unlocked before D1 study completed");
            assert!(w.operator_pm_known_on(owner, plant, id, day), "{owner} {id}");
            unlocked += 1;
            eprintln!("V164 research-calendar D{day} owner={owner} topic={id} completed=D{end} firm={site} operating={current} target={target} commission={was_allowed}->{allowed} delivered_milli={} pending_kit={} daily_batches={:?} total_batches={:?}",
                before.delivered_milli, before.pending_kit, before.daily_batches, before.total_batches);
        }
    }
    assert!(unlocked > 0, "no D1 study unlocked commissioning on its original line");
    Ok(())
}

#[test]
fn tech_native_first_close_practice_requires_original_receipt() -> io::Result<()> {
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("german_empire")?;
    world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
    let mut save = world.snapshot();
    let (owner, topics) = save["technology_v2"]["practice"].as_object().unwrap().iter().next()
        .expect("a paid industrial shift at the first close");
    let (subject, samples) = topics.as_object().unwrap().iter().next().unwrap();
    let (owner, subject) = (owner.clone(), subject.clone());
    assert_eq!(samples[0]["day"], 1);
    let receipt = samples[0]["receipt"].as_str().unwrap().to_owned();
    assert_eq!(world.ledger.payment_minute(&receipt), Some(MINUTES_PER_DAY));
    assert!(world.workshop_license_receipts().any(|key| key == receipt));
    drop(world);
    let loaded = bootstrap.restore_native(serde_json::from_value(save.clone())?)?;
    assert_eq!(loaded.ledger.payment_minute(&receipt), Some(MINUTES_PER_DAY));
    assert!(loaded.workshop_license_receipts().any(|key| key == receipt));
    assert!(!loaded.technology_known_by(&owner, &subject, 1));
    drop(loaded);
    save["technology_v2"]["practice"][&owner][&subject][0]["receipt"] = format!("{receipt}:wrong-site").into();
    assert!(bootstrap.restore_native(serde_json::from_value(save)?).is_err());
    Ok(())
}
