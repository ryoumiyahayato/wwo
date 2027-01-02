//! Native research snapshots, paid projects and their original receipts.
use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
use std::{collections::BTreeMap, io};

#[test]
#[ignore = "set WWO_JOINT6_RESEARCH_SLOT to a joint6-month V164 .wwob"]
fn v164_joint6_machine_tools_same_day_selection() -> io::Result<()> {
    use super::invalid;
    use crate::formal_bootstrap::EconomicOpening;
    use crate::formal_save::{native_slot_summary, read_native_slot};

    let slot = std::path::PathBuf::from(std::env::var_os("WWO_JOINT6_RESEARCH_SLOT")
        .ok_or_else(|| invalid("missing WWO_JOINT6_RESEARCH_SLOT"))?);
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap = WorldBootstrap::load_current_game(&data, &water)?;
    let load = |path: &std::path::Path, day: Option<i64>| -> io::Result<_> {
        let summary = native_slot_summary(path)?;
        assert!(summary.economic_opening == EconomicOpening::JointIndustryRetailLamps1900V164);
        if let Some(d) = day {
            assert_eq!((summary.clock.total_minutes, summary.clock.subminute_millis), (d * MINUTES_PER_DAY, 0));
        }
        let w = read_native_slot(path, &bootstrap)?;
        assert_eq!(w.clock.snapshot(), summary.clock);
        Ok(w)
    };
    let payment_days = std::env::var("WWO_JOINT6_PAYMENT_DAYS").as_deref() == Ok("1");
    let w = load(&slot, payment_days.then_some(35))?;
    let mut totals = BTreeMap::new();
    if !payment_days {
        review_joint6_day(&w, None, &mut totals);
    } else {
        // First closing snapshot at or after the receipt. start_day can be one day later.
        let mut days = BTreeMap::<i64, Joint6Receipts>::new();
        for (owner, state) in &w.technology.research {
            let Some(project) = &state.active else { continue };
            let topic = &project.technology;
            let Some(bill) = state.appropriations.get(topic).and_then(|r| w.ledger.payment(&r.payment)) else {
                eprintln!("V164 D35 missing_payment owner={owner} actual={topic}");
                continue;
            };
            let day = bill.minute / MINUTES_PER_DAY + i64::from(bill.minute % MINUTES_PER_DAY != 0);
            days.entry(day).or_default().insert(owner.clone(), (topic.clone(), bill.id.to_owned(), bill.minute, bill.amount));
        }
        eprintln!("V164 D35 payment_days={} receipts={} closing_balances_no_refund vacant_selection_only",
            days.len(), days.values().map(BTreeMap::len).sum::<usize>());
        let mut last = days.contains_key(&35).then_some(w);
        for (day, receipts) in days.into_iter().rev() {
            let snapshot = if day == 35 { last.take().unwrap() }
                else { load(&slot.with_file_name(format!("d{day}.wwob")), Some(day))? };
            review_joint6_day(&snapshot, Some(&receipts), &mut totals);
        }
        for (recipe, counts) in &totals {
            eprintln!("V164 D35 payment_days recipe={recipe} {counts:?}");
        }
    }
    assert!(totals.values().any(|row| row.comparable > 0), "no comparable active V164 plants");
    Ok(())
}

type Joint6Receipts = BTreeMap<String, (String, String, i64, i64)>;

#[derive(Default, Debug)]
struct Joint6Picks {
    old_matches_actual: usize, old_tools: usize, new_tools: usize, changed: usize,
    new_topics: BTreeMap<Option<String>, usize>,
    new_for_matched_tools: BTreeMap<Option<String>, usize>,
}

#[derive(Default, Debug)]
struct Joint6Recipe {
    enterprises: usize, actual_tools: usize, comparable: usize, comparable_tools: usize,
    before_budget: Joint6Picks, after_budget: Joint6Picks,
}

fn review_joint6_day(w: &super::InitialWorld, receipts: Option<&Joint6Receipts>, totals: &mut BTreeMap<String, Joint6Recipe>) {
    use super::{Category, ResearchRank};
    use crate::formal_bootstrap::{ai::REVIEW_DAYS, organization_registration::OrganizationKind};
    use std::cmp::Reverse;

    let day = w.clock.current_day();
    let year = w.clock.current_date().year;
    let crisis = w.dynamic_crises.industry_effects(day);
    let mut active = BTreeMap::<_, usize>::new();
    let mut enterprise_projects = BTreeMap::<_, usize>::new();
    let mut comparison = BTreeMap::<_, usize>::new();
    let mut excluded = BTreeMap::new();
    let (mut changed, mut priced_changes) = (0, 0);
    let (mut tools_before, mut tools_after, mut funded_before, mut funded_after) = (0, 0, 0, 0);
    const TOOLS: &str = "machine_tools";
    let tools = &w.technologies()[TOOLS];
    eprintln!("V164 D{day} year={year} machine_tools from={} days={} prerequisites={:?} government_key=(off_crisis,agenda_index,distance,days,id) MAX=unlisted_or_general",
        tools.available_from, tools.research_days, tools.prerequisites);
    // Count the registered merchants even if none currently hold a project.
    // Their vacant seats can use the normal ranked iterator without changing the book.
    let mut merchants = BTreeMap::<_, usize>::new();
    for org in w.organizations().take_while(|_| receipts.is_none()).filter(|o| o.is_merchant()) {
        let owner = org.id.as_str();
        let actual = w.research_progress(owner).map(|p| p.technology);
        let status = if actual.is_some() { "active" }
            else if !w.organization_operating(owner) { "not_operating" }
            else if w.autonomous_research_paused(owner) || w.patent_request(owner).is_some()
                || !w.research_slot_available(owner, false) { "paused_patent_or_no_slot" }
            else { "vacant" };
        let mut choices = Vec::new();
        let mut cap = None;
        if status == "vacant" {
            let routes = w.local_research_returns(owner, &crisis).unwrap_or_default();
            choices = w.ranked_research(owner, Some(&routes))
                .filter(|(id, _, _)| !w.defer_automatic_study(owner, id))
                .map(|(id, row, rank)| rank.selection_key(row.research_days, id)).collect();
            choices.sort_unstable();
            if !choices.is_empty() {
                cap = w.workshop_license_budget(owner);
            }
        }
        let funded = cap.and_then(|n| choices.iter()
            .find(|&&(_, days, id)| w.study_cost(owner, id, days) <= n).map(|key| key.2));
        let has_cap = (!choices.is_empty()).then_some(cap.is_some());
        *merchants.entry((status, actual, choices, has_cap, funded)).or_insert(0) += 1;
    }
    if receipts.is_none() {
        eprintln!("V164 D{day} registered_merchants={} by_status_actual_vacant_candidates_has_cap_funded={merchants:?}",
            merchants.values().sum::<usize>());
    }
    for (owner, state) in &w.technology.research {
        let Some(project) = &state.active else { continue };
        let topic = project.technology.as_str();
        let expected = receipts.and_then(|rows| rows.get(owner));
        if receipts.is_some() && expected.is_none() { continue; }
        let bill = state.appropriations.get(topic).and_then(|r| w.ledger.payment(&r.payment));
        if let Some((id, payment, minute, amount)) = expected {
            assert_eq!((topic, bill.as_ref().map(|b| (b.id, b.minute, b.amount))),
                (id.as_str(), Some((payment.as_str(), *minute, *amount))), "D{day} {owner} vs D35");
        }
        let start = project.start_day;
        let cohort = if start == day { "today" } else if start < day { "prior" } else { "future" };
        let paid = bill.map(|bill| (bill.minute, bill.amount));
        let org = w.organization(owner);
        let site = org.and_then(|o| o.firm.as_deref()).and_then(|f| w.funded_site_base(f));
        let sector: &str = if w.political_organization(owner).is_some() { "government" }
            else if let Some(p) = site { &p.recipe }
            else if org.is_some_and(|o| o.is_merchant()) { "merchant" }
            else if org.is_some_and(|o| o.kind == OrganizationKind::Enterprise) { "other_enterprise" }
            else { "other" };
        *active.entry((sector, topic)).or_insert(0) += 1;
        if sector == "government" {
            // The receipt's payee is not necessarily the reviewing jurisdiction.
            // Match Calendar::open and the first tax review using current control.
            // Neither the original market gaps nor pre-payment balances are saved.
            let review_day = if receipts.is_some() { day } else { start };
            let unit = w.ai_calendar.jurisdictions.keys().enumerate()
                .filter(|(i, _)| review_day > 0 && *i as i64 % REVIEW_DAYS == (review_day - 1) % REVIEW_DAYS)
                .map(|(_, unit)| unit).find(|unit| w.jurisdiction_shares(unit, None, true)
                    .into_keys().flatten().any(|id| id == *owner));
            let agenda = w.technology.catalog.opening.get(owner).map(|o| &o.agenda);
            let cap = w.discretionary_cash(owner) / 2;
            let pressure = w.fiscal_standing(owner).map(|s| s.under_pressure);
            let origin = if receipts.is_some() { "payment" } else { "start" };
            eprintln!("V164 D{day} government={owner} actual={topic} start={start} paid_minute_amount={paid:?} joint={} agenda={agenda:?} current_review_unit_for_{origin}_slot={unit:?} current_cap={cap} mandate={} pressure={pressure:?} paused={}",
                state.joint().is_some(), w.diplomatic_mandate(owner), w.autonomous_research_paused(owner));
            let Some(area) = unit.and_then(|u| w.macro_economy.markets().get(u)) else { continue };
            // evaluate_research also commissions a payment, so use only its
            // market predicate and commission_government_study's solo ranking.
            let gap = |goods: &[&str]| goods.iter().filter_map(|g| area.commodities.get(*g)).any(|r|
                r.demanded > 0. && (r.unmet > 0.1 * r.demanded
                    || r.inventory < r.demanded && r.produced < 0.75 * r.demanded));
            let target = if w.active_opponent(owner).is_some() { Some(Category::Military) }
                else if gap(&["wheat", "rice", "maize"]) { Some(Category::AgriculturePopulation) }
                else if gap(&["coal", "iron_ore", "steel", "machinery"]) { Some(Category::Industry) }
                else { None };
            let mut candidates: Vec<_> = w.government_routes(owner, target).into_iter()
                .filter(|(id, _)| w.can_study(owner, state, id, day, year) && !w.defer_automatic_study(owner, id))
                .map(|(id, (other, distance))| {
                    let position = agenda.and_then(|a| a.iter().position(|k| k == id)).unwrap_or(usize::MAX);
                    (other, position, distance, w.technologies()[id].research_days, id)
                }).collect();
            candidates.sort_unstable();
            let mut payable = candidates.iter().filter(|key| i64::from(key.3) <= cap);
            let best = payable.next();
            let decision = match (best, payable.next()) {
                (None, _) => "none_funded",
                (_, None) => "only_funded",
                (Some(a), Some(b)) if a.0 != b.0 => "crisis",
                (Some(a), Some(b)) if a.1 != b.1 => "agenda",
                (Some(a), Some(b)) if a.2 != b.2 => "distance",
                (Some(a), Some(b)) if a.3 != b.3 => "days",
                _ => "id",
            };
            eprintln!("V164 D{day} government={owner} current_crisis={target:?} vacant_solo_candidates={candidates:?} vacant_solo_funded={:?} vs_runner_up={decision}", best.map(|key| key.4));
            continue;
        }
        if !org.is_some_and(|o| o.kind == OrganizationKind::Enterprise) { continue; }
        let counts = totals.entry(sector.to_owned()).or_default();
        counts.enterprises += 1;
        counts.actual_tools += usize::from(topic == TOOLS);
        *enterprise_projects.entry((cohort, sector, topic)).or_insert(0) += 1;
        if start == day || receipts.is_some() {
            eprintln!("V164 D{day} enterprise={owner} recipe={sector} actual={topic} start={start} paid_minute_amount={paid:?} joint={}", state.joint().is_some());
        }
        let Some((plant, current)) = w.research_line(owner) else {
            *excluded.entry((cohort, sector, "no_conversion_line")).or_insert(0) += 1;
            continue;
        };
        let Some((center, line)) = w.industrial_offer_line(plant) else {
            *excluded.entry((cohort, sector, "no_offer")).or_insert(0) += 1;
            continue;
        };
        // Uniform books suffice to recover the old zero-revenue branch. Do
        // not infer a margin for mixed outputs or unquoted goods.
        let orders = |goods: &mut dyn Iterator<Item = &String>| {
            let mut book = None;
            for good in goods {
                let price = w.macro_economy.local.get(&center)?.goods.get(good)?.unit_price();
                let (sold, open) = w.macro_economy.commissioned_orders(&center, good);
                let n = sold + open;
                if !price.is_finite() || price <= 0. || !n.is_finite() || n < 0.
                    || book.is_some_and(|positive| positive != (n > 0.)) { return None; }
                book = Some(n > 0.);
            }
            book
        };
        let baseline = orders(&mut line.outputs.iter().filter_map(|(g, &qty)|
            (line.output_lots(g, qty).total(line.shift_capacity()) > 0).then_some(g)));
        let quotes = w.local_research_returns(owner, &crisis).unwrap_or_default();
        let mut prior = BTreeMap::<&str, i128>::new();
        let (mut single, mut empty, mut unknown, mut ambiguous) = (false, false, false, false);
        let mut single_empty = false;
        for target in crate::tech_pm::catalog().methods().filter(|m| w.research_conversion(plant, current, m)) {
            let path = w.missing_research(owner, target.required_technologies());
            if path.is_empty() { continue; }
            let sales = orders(&mut target.outputs_milli.keys());
            let quote = quotes.get(&target.id).copied();
            if path.contains(TOOLS) {
                single |= path.len() == 1;
                if let (Some(false), Some(gain)) = (sales, quote) {
                    assert!(gain < 0, "{owner} {} zero-order conversion", target.id);
                    empty = true;
                    single_empty |= path.len() == 1;
                }
                unknown |= quote.is_none();
            }
            let old_gain = match (baseline, sales) {
                (Some(false), _) | (_, Some(false)) => 0,
                (Some(true), Some(true)) => quote.unwrap_or(0),
                _ => { ambiguous = true; break; }
            };
            for id in path {
                prior.entry(id).and_modify(|g| *g = (*g).max(old_gain)).or_insert(old_gain);
            }
        }
        if ambiguous {
            *excluded.entry((cohort, sector, "mixed_or_unquoted")).or_insert(0) += 1;
            continue;
        }
        // Old: the best subject return authorized the shortest structural
        // path. If every conversion lost money, only independent uses survived
        // in both versions. Reuse the real graph for both cases.
        let mut before = w.ranked_effects(owner, None);
        let after = w.ranked_effects(owner, Some(&quotes));
        before.retain(|id, rank| {
            let Some(&gain) = prior.get(id) else { return true };
            if gain < 0 {
                let Some(&independent) = after.get(id) else { return false };
                *rank = independent;
            } else { rank.gain = Reverse(gain); }
            true
        });
        // Compare only the choice stage as if the slot were vacant today.
        // No refund, reassignment, date change or replay of the original start.
        let cap = w.workshop_license_budget(owner);
        let pick = |effects: &BTreeMap<&str, ResearchRank>, budget: i64| {
            effects.iter().filter_map(|(&id, &rank)| {
                let days = w.technologies()[id].research_days;
                if !w.can_study(owner, state, id, day, year)
                    || w.study_cost(owner, id, days) > budget || w.defer_automatic_study(owner, id) {
                    return None;
                }
                // Opening agendas belong to governments, outside this comparison.
                Some(rank.selection_key(days, id))
            }).min().map(|(_, _, id)| id.to_owned())
        };
        let old = pick(&before, i64::MAX);
        let new = pick(&after, i64::MAX);
        let funded_old = cap.and_then(|n| pick(&before, n));
        let funded_new = cap.and_then(|n| pick(&after, n));
        counts.comparable += 1;
        counts.comparable_tools += usize::from(topic == TOOLS);
        for (picks, previous, next) in [(&mut counts.before_budget, &old, &new),
            (&mut counts.after_budget, &funded_old, &funded_new)] {
            picks.old_matches_actual += usize::from(previous.as_deref() == Some(topic));
            picks.old_tools += usize::from(previous.as_deref() == Some(TOOLS));
            picks.new_tools += usize::from(next.as_deref() == Some(TOOLS));
            picks.changed += usize::from(previous != next);
            *picks.new_topics.entry(next.clone()).or_default() += 1;
            if topic == TOOLS && previous.as_deref() == Some(TOOLS) {
                *picks.new_for_matched_tools.entry(next.clone()).or_default() += 1;
            }
        }
        tools_before += usize::from(old.as_deref() == Some(TOOLS));
        tools_after += usize::from(new.as_deref() == Some(TOOLS));
        funded_before += usize::from(funded_old.as_deref() == Some(TOOLS));
        funded_after += usize::from(funded_new.as_deref() == Some(TOOLS));
        changed += usize::from(old != new);
        priced_changes += usize::from(funded_old != funded_new);
        if old != new || funded_old != funded_new {
            eprintln!("V164 D{day} owner={owner} recipe={sector} actual={topic} start={start} current={current} vacant_cap={cap:?} old={old:?} new={new:?} old_funded={funded_old:?} new_funded={funded_new:?} method_gains={quotes:?} before={before:?} after={after:?}");
        }
        let reason = if single_empty { "zero_orders_single_gap" } else if empty { "zero_orders" }
            else if unknown { "missing_estimate" }
            else if prior.contains_key(TOOLS) { "quoted" } else { "no_tools_conversion" };
        *comparison.entry((cohort, sector, topic, single, reason, old, new, cap.is_some(), funded_old, funded_new))
            .or_insert(0) += 1;
    }
    let total = active.values().sum::<usize>();
    if let Some(expected) = receipts {
        assert_eq!(total, expected.len(), "D{day} missing D35 paid projects");
    }
    let tools = active.iter().filter(|((_, id), _)| *id == TOOLS).map(|(_, n)| n).sum::<usize>();
    let compared = comparison.values().sum::<usize>();
    eprintln!("V164 D{day} active={total} tools={tools} active_by_recipe_topic={active:?} excluded={excluded:?}");
    eprintln!("V164 D{day} actual_enterprises_by_start_recipe_topic={enterprise_projects:?}");
    eprintln!("V164 D{day} compared={compared} tools_before={tools_before} tools_after={tools_after} changed_before_budget={changed} funded_tools_before={funded_before} funded_tools_after={funded_after} changed_after_budget={priced_changes}");
    for ((cohort, sector, topic, single, reason, old, new, cap, funded_old, funded_new), count) in &comparison {
        eprintln!("V164 D{day} recipe={sector} start={cohort} actual={topic} tools_only_gap={single} tools_route={reason} vacant_old={old:?} new={new:?} cap_available={cap} old_funded={funded_old:?} new_funded={funded_new:?} n={count}");
    }
}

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
