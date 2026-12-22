use super::*;
use crate::formal_bootstrap::{
    bulk_trade::tests::three_continent_bootstrap,
    finance::private_credit::{BankPolicy, LoanOrder, LoanPurpose},
    WorldBootstrap,
};
use crate::{administrative::AdminStateTable, formal_clock::MINUTES_PER_DAY};
use serde_json::json;
const BANK: &str = "organization:civic_us_morgan";
const US: &str = "organization:gov_united_states_1900";
const DE: &str = "organization:gov_german_empire";
fn reload(b: &WorldBootstrap, w: &InitialWorld) -> InitialWorld {
    b.restore_native(serde_json::from_value(w.snapshot()).unwrap())
        .unwrap()
}
fn detector_signal(kind: CrisisKind) -> Signal {
    Signal {
        kind,
        scope: Scope::District(AdminId::from_pixel(573).unwrap()),
        government: DE.into(),
        center: None,
        leader: None,
        indicators: Indicators::default(),
        stressed: true,
        recovered: false,
    }
}
#[test]
fn industrial_effects_respect_resolved_wage_policies_and_live_strikes() {
    let signal = detector_signal(CrisisKind::GeneralStrike);
    let Scope::District(district) = signal.scope else { unreachable!() };
    let mut book = CrisisBook::default();
    for day in 1..=3 {
        book.observe(day, signal.clone());
    }

    let effect = |book: &CrisisBook, day| {
        let effects = book.industry_effects(day);
        (effects.strikes(district), effects.wage_bp(district))
    };
    assert_eq!(effect(&book, 3), (true, 10_000));
    book.log[0].choice = Some(Choice {
        day: 3, decision: Decision::MediateWages, paid_centimes: 0, government: None,
        reform_motion: None, reform_enacted_day: None,
    });
    assert_eq!(effect(&book, 3), (false, 12_000));
    book.log[0].resolved_day = Some(4);
    assert_eq!(effect(&book, 62), (false, 12_000));
    assert_eq!(effect(&book, 63), (false, 10_000));
}

#[test]
fn all_six_detectors_require_continuity_recovery_and_full_cooldown() {
    for kind in CrisisKind::ALL {
        let mut b = CrisisBook::default();
        let s = detector_signal(kind);
        let (enter, exit, cool) = kind.timing();
        for day in 1..200 {
            b.observe(day, s.clone());
            b.observe(day, s.clone());
        }
        assert_eq!(b.log.len(), 1, "persistent {kind:?} must not spam");
        assert_eq!(b.log[0].opened_day, i64::from(enter));
        let mut healthy = s.clone();
        healthy.stressed = false;
        healthy.recovered = true;
        for day in 200..200 + i64::from(exit) - 1 {
            b.observe(day, healthy.clone());
            assert!(b.log[0].active());
        }
        let resolved = 199 + i64::from(exit);
        b.observe(resolved, healthy);
        assert_eq!(b.log[0].resolved_day, Some(resolved));
        for day in resolved + 1..resolved + i64::from(cool) + i64::from(enter) - 1 {
            b.observe(day, s.clone());
        }
        assert_eq!(b.log.len(), 1);
        if kind != CrisisKind::TechFirstBreakthrough {
            b.observe(resolved + i64::from(cool) + i64::from(enter) - 1, s);
            assert_eq!(b.log.len(), 2);
        }
    }
    let mut book = CrisisBook::default();
    let s = detector_signal(CrisisKind::Famine);
    for d in [1, 2, 5, 6, 7, 8] {
        book.observe(d, s.clone());
    }
    assert!(book.log.is_empty(), "missing days must break persistence");
}
#[test]
fn old_saves_do_not_reannounce_opening_technology_and_reject_invalid_crisis_state() {
    let b = three_continent_bootstrap();
    let w = b.create("german_empire").unwrap();
    let mut old = w.snapshot();
    old.as_object_mut().unwrap().remove("dynamic_crises");
    for node in old["local_markets"].as_object_mut().unwrap().values_mut() {
        node.as_object_mut().unwrap().remove("relief_food");
    }
    let mut restored = b
        .restore_native(serde_json::from_value(old).unwrap())
        .unwrap();
    restored
        .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    assert!(restored
        .dynamic_crisis_log()
        .iter()
        .all(|r| r.signal.kind != CrisisKind::TechFirstBreakthrough));
    let mut bad = restored.snapshot();
    bad["dynamic_crises"]["last_day"] = json!(1000);
    assert!(b
        .restore_native(serde_json::from_value(bad).unwrap())
        .is_err());
    let mut bad = restored.snapshot();
    bad["dynamic_crises"]["technology_seen"] = json!(["invented"]);
    assert!(b
        .restore_native(serde_json::from_value(bad).unwrap())
        .is_err());
}
#[test]
fn relief_and_requisition_preserve_stock_and_failed_payment_is_atomic() {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    let center = w.stock_center("german_empire", "place:berlin");
    let unit = "german_empire";
    let before = w.macro_economy.local[&center].goods["wheat"].inventory;
    assert!(before > 1.);
    let stock = serde_json::to_value(&w.macro_economy.local).unwrap();
    assert!(w
        .macro_economy
        .procure_crisis_relief(unit, &center, "wheat", 1000, false, |_| Err(invalid(
            "empty treasury"
        )))
        .is_err());
    assert_eq!(stock, serde_json::to_value(&w.macro_economy.local).unwrap());
    w.macro_economy
        .procure_crisis_relief(unit, &center, "wheat", 1000, true, |_| {
            panic!("requisition must not mint income")
        })
        .unwrap();
    assert!(
        (w.macro_economy.local[&center].goods["wheat"].inventory
            + w.macro_economy.local[&center].relief_food["wheat"]
            - before)
            .abs()
            < 1e-8
    );
    reload(&b, &w);
}
fn fund_bank(w: &mut InitialWorld) {
    w.register_commercial_bank(BANK, BankPolicy::default())
        .unwrap();
    let people: Vec<_> = w
        .named_people()
        .filter_map(|id| {
            w.ledger
                .default_account(id)
                .filter(|b| b.available >= 2000)
                .map(|_| id.to_owned())
        })
        .take(6)
        .collect();
    assert_eq!(people.len(), 6);
    for (i, p) in people.iter().enumerate() {
        if i < 4 {
            w.subscribe_bank_capital(&format!("wave6_capital_{i}"), BANK, p, 2000)
                .unwrap();
        } else {
            w.deposit_in_bank(&format!("wave6_deposit_{i}"), BANK, p, 2000)
                .unwrap();
        }
    }
    // Preserve six real loans even when an opening borrower has already suspended production.
    let preferred = ["carnegie_steel", "bethlehem_steel", "baldwin_locomotive", "salts", "henschel", "kawasaki_dockyard"];
    let mut borrowers: Vec<_> = w.industrial_plants()
        .filter(|(plant, _)| !w.enterprises.stopped.contains(&plant.firm()) && w.credit_center(plant).is_ok())
        .map(|(plant, _)| plant.organization())
        .collect();
    borrowers.sort_by_key(|org| preferred.iter().position(|id| org.strip_prefix("organization:") == Some(*id))
        .unwrap_or(preferred.len()));
    borrowers.truncate(6);
    assert_eq!(borrowers.len(), 6);
    for (i, borrower) in borrowers.into_iter().enumerate() {
        w.request_enterprise_loan(LoanOrder {
            id: format!("wave6_loan_{i}"),
            lender: BANK.into(),
            borrower,
            principal: 1600,
            annual_rate_bp: 500,
            period_days: 90,
            periods: 4,
            purpose: LoanPurpose::Expansion,
        })
        .unwrap();
    }
    for p in &people[4..] {
        w.request_bank_withdrawal(BANK, p, 2000).unwrap();
    }
}

#[test]
fn crisis_commands_require_current_authority_and_cannot_apply_twice() {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    w.advance_migrated_domains(5 * MINUTES_PER_DAY, &BTreeMap::new())
        .unwrap();
    let district = AdminId::from_pixel(573).unwrap();
    let mut signal = w
        .dynamic_crisis_signals()
        .into_iter()
        .find(|s| s.kind == CrisisKind::Famine && s.scope == Scope::District(district))
        .unwrap();
    // Command adjudication fixture, separate from the native pressure scenario.
    signal.stressed = true;
    signal.recovered = false;
    w.dynamic_crises = CrisisBook::default();
    w.initialize_crisis_technology();
    for day in 1..=5 {
        w.dynamic_crises.observe(day, signal.clone());
    }
    w.dynamic_crises.last_day = Some(5);
    let before = w.ledger.snapshot();
    assert!(w
        .choose_dynamic_crisis(1, US, Decision::DutyHoliday)
        .is_err());
    assert!(w.choose_dynamic_crisis(1, DE, Decision::PriceCap).is_err());
    assert!(w
        .choose_player_dynamic_crisis(1, Decision::DutyHoliday)
        .is_err());
    assert_eq!(before, w.ledger.snapshot());
    let center = signal.center.unwrap();
    let stock = w.macro_economy.local[&center].goods["wheat"].inventory;
    assert!(
        w.choose_dynamic_crisis(
            1,
            DE,
            Decision::Requisition {
                good: "wheat".into(),
                quantity_milli: (stock * 1000.).ceil() as i64 + 1000,
            },
        )
        .is_err(),
        "a shortage must not be bypassed by a crisis command"
    );
    assert_eq!(
        w.macro_economy.local[&center].goods["wheat"].inventory,
        stock
    );
    assert_eq!(before, w.ledger.snapshot());
    w.choose_dynamic_crisis(1, DE, Decision::DutyHoliday)
        .unwrap();
    assert!(w
        .choose_dynamic_crisis(1, DE, Decision::DutyHoliday)
        .is_err());
    assert_eq!(before, w.ledger.snapshot());
    let restored = reload(&b, &w);
    assert_eq!(restored.dynamic_crisis_log(), w.dynamic_crisis_log());
}
/// 180 observed days after 30 genuine warm-up days. A dated supply interruption
/// is an external scenario input; all crisis detection and recovery use native state.
#[test]
fn dynamic_crises_180_day_native_multiscenario() {
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    w.fund_research_fixture(DE, 1_000);
    w.fund_research_fixture(US, 1_000);
    w.start_research(DE, "mendelian_breeding").unwrap();
    // Same-day independent discovery must yield one bulletin with two recipients.
    w.start_research(US, "mendelian_breeding").unwrap();
    for _ in 0..30 {
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
    }
    let places = ["place:berlin", "place:tokyo", "place:new_york"];
    let centers = places.map(|p| w.stock_center(w.market_unit_at(p).unwrap(), p));
    let affected: Vec<_> = w
        .administrative_market_book
        .as_ref()
        .unwrap()
        .districts
        .iter()
        .filter(|(_, (c, _))| centers.contains(c))
        .map(|(&d, _)| d)
        .collect();
    let mut rows = Vec::new();
    let mut decisions = Vec::new();
    let mut rejected = false;
    for day in 1..=180 {
        if day == 10 {
            fund_bank(&mut w);
        }
        if day == 15 {
            for d in &affected {
                AdminStateTable::set_contested(&mut w.administrative_state, *d, true);
            }
        }
        if day == 55 {
            for d in &affected {
                AdminStateTable::set_contested(&mut w.administrative_state, *d, false);
            }
        }
        w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        assert_eq!(w.clock.current_day(), day + 30);
        // Count threshold-only notices at detection time, before any policy changes
        // the observed state; compare notifications on the same native trajectory.
        let detection_signals = w.dynamic_crisis_signals();
        let pending: Vec<_> = w
            .active_dynamic_crises()
            .filter(|r| r.choice.is_none())
            .cloned()
            .collect();
        for r in pending {
            let decision = match r.signal.kind {
                CrisisKind::BankingPanic if w.clock.current_day() - r.opened_day >= 10 => {
                    // Existing enterprise earnings finance a treasury rescue; no opening grant.
                    let to = w.ledger.treasury_account(&r.signal.government).unwrap();
                    let mut need = (20_000
                        - w.ledger
                            .default_account(&r.signal.government)
                            .unwrap()
                            .available)
                        .max(0);
                    let donors: Vec<_> = w
                        .industrial_plants()
                        .filter(|(p, _)| p.polity == "united_states_1900")
                        .map(|(p, _)| p.firm())
                        .collect();
                    for (i, donor) in donors.iter().enumerate() {
                        let a = w.ledger.default_account(donor).unwrap();
                        let n = a.available.min(need);
                        if n > 0 {
                            let from = a.account_id.to_owned();
                            w.ledger
                                .transfer(
                                    &format!("wave6_rescue_tax_{i}"),
                                    &from,
                                    &to,
                                    n,
                                    w.clock.snapshot().total_minutes,
                                    "tax",
                                    US,
                                )
                                .unwrap();
                            need -= n;
                        }
                        if need == 0 {
                            break;
                        }
                    }
                    assert_eq!(need, 0);
                    Some(Decision::Rescue { centimes: 20_000 })
                }
                CrisisKind::Famine if day >= 55 => Some(Decision::DutyHoliday),
                CrisisKind::GeneralStrike if day >= 55 => Some(Decision::MediateWages),
                CrisisKind::IndustrialMonopoly => Some(Decision::PriceCap),
                _ => None,
            };
            if r.signal.kind == CrisisKind::BankingPanic && !rejected {
                let old = w.ledger.snapshot();
                assert!(w
                    .request_enterprise_loan(LoanOrder {
                        id: "wave6_blocked".into(),
                        lender: BANK.into(),
                        borrower: "organization:amoskeag".into(),
                        principal: 1,
                        annual_rate_bp: 500,
                        period_days: 30,
                        periods: 6,
                        purpose: LoanPurpose::Expansion
                    })
                    .is_err());
                assert_eq!(old, w.ledger.snapshot());
                rejected = true;
            }
            if let Some(d) = decision {
                w.choose_dynamic_crisis(r.id, &r.signal.government, d.clone())
                    .unwrap();
                decisions.push(json!({"day":day,"id":r.id,"decision":d}));
            }
        }
        let signals = w.dynamic_crisis_signals();
        let daily:Vec<_>=CrisisKind::ALL.iter().map(|&kind|json!({"kind":kind,
            "raw":if kind==CrisisKind::TechFirstBreakthrough {
                w.global_technology_completions().values().filter(|(d,_)|*d>0).count()
            } else {detection_signals.iter().filter(|s|s.kind==kind && s.stressed).count()},
            "triggered":w.dynamic_crisis_log().iter().filter(|r|r.signal.kind==kind && r.opened_day==day+30).count(),
            "active":w.active_dynamic_crises().filter(|r|r.signal.kind==kind).count()})).collect();
        let selected: Vec<_> = signals
            .iter()
            .filter(|s| {
                s.center.as_ref().is_some_and(|c| centers.contains(c))
                    || s.scope == Scope::Bank(BANK.into())
            })
            .collect();
        let metrics:Vec<_>=centers.iter().map(|c| {let n=&w.macro_economy.local[c];json!({"center":c,"nutrition":n.nutrition,"deaths":n.famine_deaths,"income":n.income,"hours":n.worked_hours})}).collect();
        let (cash, budget) = w.ledger.cash_conservation();
        assert_eq!(cash, budget);
        rows.push(json!({"day":day,"world_day":day+30,"signals":selected,"counts":daily,"markets":metrics,
            "research_elapsed":w.research_progress(DE).map(|p|p.elapsed_days).unwrap_or(180),"prestige":w.scientific_prestige(DE),"ledger_gap":cash-budget}));
        if day % 30 == 0 {
            eprintln!(
                "wave6 day {day}: {} occurrences, {} active",
                w.dynamic_crisis_log().len(),
                w.active_dynamic_crises().count()
            );
            w = reload(&b, &w);
        }
    }
    let observed: BTreeSet<_> = w
        .dynamic_crisis_log()
        .iter()
        .map(|r| r.signal.kind)
        .collect();
    if let Some(path) = std::env::var_os("WWO_CRISIS_AUDIT_DIR") {
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir_all(&path).unwrap();
        let timing:Vec<_>=CrisisKind::ALL.iter().map(|kind| {
            let (entry,recovery,cooldown)=kind.timing();
            json!({"kind":kind,"entry_days":entry,"recovery_days":recovery,"cooldown_days":cooldown})
        }).collect();
        std::fs::write(path.join("wave6_a_dynamic_crises.json"),serde_json::to_vec(&json!({"days":180,"warmup_days":30,"timing":timing,
            "basis":"native world; external supply shutdown days 15-54; funded deposit run; threshold-only counts resample the same observed state",
            "rows":rows,"decisions":decisions,"occurrences":w.dynamic_crisis_log()})).unwrap()).unwrap();
    }
    eprintln!("observed crisis kinds: {observed:?}");
    for kind in [
        CrisisKind::Famine,
        CrisisKind::GeneralStrike,
        CrisisKind::BankingPanic,
        CrisisKind::TechFirstBreakthrough,
    ] {
        assert!(
            observed.contains(&kind),
            "missing native scenario: {kind:?}"
        );
        assert!(
            w.dynamic_crisis_log()
                .iter()
                .any(|r| r.signal.kind == kind && r.resolved_day.is_some()),
            "no native recovery: {kind:?}"
        );
    }
    assert!(rejected);
    let tech: Vec<_> = w
        .dynamic_crisis_log()
        .iter()
        .filter(|r| r.signal.scope == Scope::Technology("mendelian_breeding".into()))
        .collect();
    assert_eq!(tech.len(), 1);
    assert_eq!(tech[0].opened_day, 180);
    assert_eq!(tech[0].resolved_day, Some(210));
    assert_eq!(w.scientific_prestige(DE), 100);
    assert_eq!(w.scientific_prestige(US), 100);
    let mut discovery_only = CrisisBook::default();
    discovery_only.log.push((*tech[0]).clone());
    assert_eq!(discovery_only.industry_effects(180), IndustryEffects::default());
    // The same native slot resumes without duplicate crises or research awards.
    let count = w.dynamic_crisis_log().len();
    let mut restored = reload(&b, &w);
    restored.inspect_dynamic_crises().unwrap();
    assert_eq!(count, restored.dynamic_crisis_log().len());
    restored.restore_dynamic_crises(None).unwrap();
    assert!(restored
        .dynamic_crises
        .technology_seen
        .contains("mendelian_breeding"));
    assert!(restored.dynamic_crisis_log().is_empty());
}

#[test]
fn l0_seasons_365_day_harvest_warnings_resume_mid_streak() {
    use crate::administrative::AdministrativeOpening;
    use crate::formal_bootstrap::telegraph::{DispatchQuery, Importance, Section, WorldTelegraph};
    use crate::formal_clock::{ClockSnapshot, GameClock};
    use crate::l0_seasons::Shock;
    use crate::transport::operations::{Operations, OperationsState};

    // Keep these registered agricultural districts even in source-only openings.
    let samples = [
        (1472, "modern_admin1_fallback:ARG-1275:argentina_1900", "argentina_1900", Shock::Drought, "旱灾"),
        (9653, "administrative_region:newberry_us_ks_state", "united_states_1900", Shock::Flood, "涝灾"),
        (9532, "administrative_region:codh_jp_01", "empire_of_japan", Shock::Flood, "涝灾"),
    ];
    let mut bootstrap = WorldBootstrap::load().unwrap();
    let mut admin = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
        "admin": samples.iter().map(|(id, region, polity, ..)| json!({
            "id": region, "admin_id": id, "level": 2, "registration": {"polity_id": format!("state:{polity}")}
        })).collect::<Vec<_>>(),
        "admin_state": samples.iter().map(|(id, region, polity, ..)| json!({
            "region_id": region, "admin_id": id, "state": {"legal_polity_id": format!("state:{polity}")}
        })).collect::<Vec<_>>()
    })).unwrap()).unwrap();
    let governments = &bootstrap.organization_directory.governments;
    admin.bind_opening_governments(|p| governments.for_polity(p), |g| governments.contains(g)).unwrap();
    bootstrap.set_test_administration(admin);
    let opening = || {
        let mut world = bootstrap.create("united_states_1900").unwrap();
        // Hold food availability in the warning band all year. Neither input
        // alone crosses the pre-existing acute shortage threshold.
        for (id, ..) in samples {
            let district = AdminId::from_pixel(id).unwrap();
            let center = world.administrative_market_book.as_ref().unwrap().districts[&district].0.clone();
            let economy = &mut world.macro_economy;
            let (days, _) = economy.crisis_food_metrics(&center);
            let node = &economy.local[&center];
            assert!(days > 0. && node.residents_served > 0., "empty opening in {district:?}");
            let stocks: Vec<_> = economy.food_flows(&node.unit).unwrap()
                .map(|f| (f.commodity.to_owned(), node.goods[f.commodity].inventory * 3. / days))
                .collect();
            for (good, quantity) in stocks {
                economy.set_test_local_inventory(&center, &good, quantity);
            }
            economy.local.get_mut(&center).unwrap().nutrition = 0.90;
            assert!((economy.crisis_food_metrics(&center).0 - 3.).abs() < 1e-6);
        }
        world
    };
    let advance = |world: &mut InitialWorld, through| {
        let mut daily = Vec::new();
        while world.clock.current_day() < through {
            let day = world.clock.current_day();
            let crops = samples.map(|(id, ..)| {
                let crop = world.district_crop_day(AdminId::from_pixel(id).unwrap(), day).unwrap();
                (crop.output_bp, crop.season_output_bp, crop.yield_bp, crop.severe_loss)
            });
            let access = ["sea:061", "river:volga_caspian:0"].map(|id|
                world.transport.network().availability(id).unwrap());
            serde_json::to_writer(&mut daily, &(day, crops, access)).unwrap();
            world.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
            let through = world.clock.snapshot().total_minutes;
            world.transport.advance(through);
            world.deliver_telegraph(through);
            world.inspect_dynamic_crises().unwrap();
        }
        daily
    };
    // Only these domains advance in this isolated run. Use their native fields
    // and restore checks without advancing unrelated population or finance clocks.
    let save = |w: &InitialWorld| {
        serde_json::to_vec(&(w.clock.snapshot(), &w.dynamic_crises, &w.telegraph, w.transport.state())).unwrap()
    };
    let mut world = opening();
    advance(&mut world, 245);
    assert!(world.dynamic_crises.watches.values().any(|w| w.bad_days == 2));
    let checkpoint = save(&world);
    let continuation = advance(&mut world, 365);
    for (id, _, _, shock, label) in samples {
        let district = AdminId::from_pixel(id).unwrap();
        let rows: Vec<_> = world.dynamic_crisis_log().iter().filter(|r| {
            r.signal.kind == CrisisKind::Famine && r.signal.scope == Scope::District(district)
        }).collect();
        assert_eq!(rows.len(), 1, "{district:?}");
        let event = rows[0];
        assert!(!event.signal.indicators.acute_food_shortage());
        let first = (0..365).find(|&day| world.district_crop_day(district, day).unwrap().severe_loss).unwrap();
        assert_eq!(event.opened_day, first + i64::from(CrisisKind::Famine.timing().0));
        assert_eq!(world.district_crop_day(district, first).unwrap().shock, shock);
        let reports: Vec<_> = world.player_telegraph(DispatchQuery {
            district: Some(district), section: Some(Section::Society), headlines_only: true,
            ..Default::default()
        }).filter(|r| r.source_id == event.reference()).collect();
        assert_eq!(reports.len(), 1);
        assert!((event.opened_day..=event.opened_day + 4).contains(&reports[0].day));
        assert_eq!(reports[0].importance, Importance::Headline);
        assert!(reports[0].title.contains(label) && reports[0].title.contains("粮荒预警"));
    }
    let expected = save(&world);
    drop(world);
    let (clock, crises, telegraph, transport): (ClockSnapshot, CrisisBook, WorldTelegraph, OperationsState) =
        serde_json::from_slice(&checkpoint).unwrap();
    let mut resumed = opening();
    resumed.clock = GameClock::restore(clock).unwrap();
    resumed.transport = Operations::restore(bootstrap.sources(), clock.total_minutes, transport).unwrap();
    resumed.restore_dynamic_crises(Some(crises)).unwrap();
    resumed.telegraph = telegraph;
    assert!(resumed.telegraph.diagnostics(&resumed).is_empty());
    resumed.inspect_dynamic_crises().unwrap();
    assert!(save(&resumed) == checkpoint);
    assert!(advance(&mut resumed, 365) == continuation);
    assert!(save(&resumed) == expected);
}

#[test]
fn telegraph_publishes_once_on_each_crisis_transition() {
    use crate::formal_bootstrap::telegraph::{DispatchQuery, Importance, Section};
    let b = three_continent_bootstrap();
    let mut w = b.create("german_empire").unwrap();
    for day in 1..=45 {
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        w.deliver_telegraph(w.clock.snapshot().total_minutes);
        for kind in CrisisKind::ALL {
            let mut s = detector_signal(kind);
            s.scope = match kind {
                CrisisKind::BankingPanic => Scope::Bank(BANK.into()),
                CrisisKind::IndustrialMonopoly => Scope::Commodity { unit: "german_empire".into(), good: "steel".into() },
                CrisisKind::TechFirstBreakthrough => Scope::Technology("mendelian_breeding".into()),
                CrisisKind::RevolutionaryUpheaval => Scope::Government(DE.into()),
                _ => s.scope,
            };
            s.stressed = day <= 30;
            s.recovered = !s.stressed;
            w.observe_news(day, s.clone());
            w.observe_news(day, s);
        }
    }
    assert_eq!(w.dynamic_crisis_log().len(), 6);
    for event in w.dynamic_crisis_log() {
        let reports: Vec<_> = w.world_telegraph().query(DispatchQuery::default())
            .filter(|r| r.source_id == event.reference()).collect();
        assert_eq!(reports.len(), 2);
        let lag = if event.signal.kind == CrisisKind::Famine { 4 } else { 0 };
        assert!((event.opened_day..=event.opened_day + lag).contains(&reports[1].day));
        let resolved = event.resolved_day.unwrap();
        assert!((resolved..=resolved + lag).contains(&reports[0].day));
        assert_eq!(reports[1].importance, Importance::Headline);
        assert_eq!(reports[0].importance, Importance::Brief);
        if event.signal.kind == CrisisKind::TechFirstBreakthrough {
            assert_eq!(reports[1].section, Section::Science);
        }
    }
}

#[test]
fn ai_crises_auto_respond_and_expire_without_affecting_player() {
    let b = three_continent_bootstrap();
    let mut w = b.create_sovereign("german_empire").unwrap();
    w.refresh_administrative_markets();
    let book = w.administrative_market_book().unwrap().clone();
    let us_district = *book
        .districts
        .iter()
        .find(|(&id, _)| {
            w.administration()
                .get(id)
                .and_then(|s| s.controlling_government_org_id.as_deref())
                == Some(US)
        })
        .unwrap()
        .0;
    let de_district = *book
        .districts
        .iter()
        .find(|(&id, _)| {
            w.administration()
                .get(id)
                .and_then(|s| s.controlling_government_org_id.as_deref())
                == Some(DE)
        })
        .unwrap()
        .0;
    let entry = i64::from(CrisisKind::Famine.timing().0);
    for day in 1..=entry {
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        let mut us_sig = detector_signal(CrisisKind::Famine);
        us_sig.scope = Scope::District(us_district);
        us_sig.government = US.into();
        w.observe_news(day, us_sig);
        let mut de_sig = detector_signal(CrisisKind::Famine);
        de_sig.scope = Scope::District(de_district);
        de_sig.government = DE.into();
        w.observe_news(day, de_sig);
    }
    w.refresh_crisis_response_governments();
    assert_eq!(w.active_dynamic_crises().count(), 2);

    w.resolve_ai_dynamic_crises(entry + 45);
    let us_row = w.dynamic_crisis_log().iter().find(|r| r.signal.government == US).unwrap();
    let de_row = w.dynamic_crisis_log().iter().find(|r| r.signal.government == DE).unwrap();
    assert_eq!(
        us_row.choice.as_ref().map(|c| c.decision.clone()),
        Some(Decision::DutyHoliday)
    );
    assert!(de_row.choice.is_none());

    w.resolve_ai_dynamic_crises(entry + 120);
    let us_row = w.dynamic_crisis_log().iter().find(|r| r.signal.government == US).unwrap();
    let de_row = w.dynamic_crisis_log().iter().find(|r| r.signal.government == DE).unwrap();
    assert!(!us_row.active());
    assert!(de_row.active());
}

#[test]
fn personal_tech_first_report_grants_no_pm_bonus_and_hides_joint_discoveries() {
    use crate::formal_bootstrap::telegraph::{DispatchQuery, Section};
    let mut w = WorldBootstrap::load().unwrap().create_sovereign("german_empire").unwrap();
    let mut signal = detector_signal(CrisisKind::TechFirstBreakthrough);
    signal.leader = Some(DE.into());
    let mut discoveries = crate::tech_pm::catalog().methods()
        .flat_map(|m| &m.requires).map(String::as_str).collect::<BTreeSet<_>>();
    // These legacy first reports do not gate a PM and used to award the broad buff.
    discoveries.insert("mendelian_breeding");
    for id in discoveries {
        signal.scope = Scope::Technology(id.to_owned());
        let mut book = CrisisBook::default();
        assert!(book.observe(1, signal.clone()).is_some());
        assert_eq!(book.industry_effects(1), IndustryEffects::default(), "{id}");
    }
    let visible = |w: &InitialWorld| w.player_telegraph(DispatchQuery {
        section: Some(Section::Science), ..Default::default()
    }).filter(|r| r.source_id.starts_with("dynamic_crisis:")).count();
    signal.scope = Scope::Technology("ironworks".into());
    w.observe_news(1, signal.clone()).unwrap();
    assert_eq!(visible(&w), 1);
    signal.scope = Scope::Technology("seed_testing".into());
    signal.leader = Some(format!("{DE}|{US}"));
    w.observe_news(1, signal.clone()).unwrap();
    signal.government = US.into();
    signal.scope = Scope::Technology("petroleum_distillation".into());
    signal.leader = Some(US.into());
    w.observe_news(1, signal).unwrap();
    assert_eq!(visible(&w), 1);
    assert!(!w.has_external_public_crises());
    assert_eq!(w.player_active_crises().map(|r| r.signal.leader.as_deref()).collect::<Vec<_>>(), [Some(DE)]);
}
