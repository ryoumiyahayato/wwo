//! Explicit long-run observer. It never changes an opening or submits player orders.
use super::{finance::private_credit::EnterpriseStatus,
    step::day_measurement, InitialWorld, WorldBootstrap};
use crate::{formal_clock::{GameClock, MINUTES_PER_DAY}, formal_ledger::baseline::LedgerCursor};
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, ffi::OsString, fs, io,
    panic::{catch_unwind, AssertUnwindSafe}, path::{Path, PathBuf}, time::Instant};

pub const COUNTRIES: [&str; 8] = ["british_isles_1900", "german_empire", "country_fra",
    "russian_empire", "united_states_1900", "qing_empire", "empire_of_japan", "swiss_confederation"];
const GROUPS: [(&str, &[&str]); 4] = [
    ("staple", &["wheat", "rye", "maize", "rice", "potatoes"]),
    ("coal", &["coal"]), ("iron_steel", &["iron_ore", "pig_iron", "steel"]),
    ("textiles", &["cotton_cloth", "wool_cloth"]),
];
const FALLBACK_DAYS: i64 = 1095;

struct Options { days: i64, every: i64, output: PathBuf, data: Option<PathBuf>, max_seconds: Option<f64> }
impl Options {
    fn parse(args: impl Iterator<Item = OsString>) -> io::Result<Self> {
        let mut args = args;
        let mut options = Self { days: 3650, every: 30,
            output: "local-artifacts/world-data-audit/wave7/wave7_b1_baseline_metrics.json".into(),
            data: None, max_seconds: None };
        while let Some(flag) = args.next() {
            let value = args.next().ok_or_else(|| io::Error::other("baseline flag requires a value"))?;
            let number = || value.to_str().ok_or_else(|| io::Error::other("non-UTF-8 numeric option"));
            match flag.to_str() {
                Some("--days") => options.days = number()?.parse().map_err(io::Error::other)?,
                Some("--sample-every") => options.every = number()?.parse().map_err(io::Error::other)?,
                Some("--output") => options.output = value.into(),
                Some("--data-dir") => options.data = Some(value.into()),
                Some("--max-seconds") => options.max_seconds = Some(number()?.parse().map_err(io::Error::other)?),
                _ => return Err(io::Error::other(format!("unknown baseline flag {flag:?}"))),
            }
        }
        if !(1..=36500).contains(&options.days) || options.every < 1
            || options.max_seconds.is_some_and(|s| !s.is_finite() || s <= 0.) {
            return Err(io::Error::other("baseline requires 1..36500 days, a positive sample interval, and positive finite seconds"));
        }
        Ok(options)
    }
}

#[derive(Default, Serialize)]
struct Enterprises { total: u64, operating: u64, stopped: u64, bankrupt: u64,
    unobserved: u64, operating_rate: Option<f64> }

#[derive(Default, Serialize)]
struct ScopeMetrics {
    output_constant_minor: f64, output_current_minor: f64,
    price_indices: BTreeMap<String, Option<f64>>,
    treasury_cash_minor: i128, government_debt_minor: i128, treasury_accounts: u64,
    enterprises: Enterprises, population: u64,
    nutrition_mean: Option<f64>, nutrition_population_covered: f64,
    undernourished_population: f64, famine_deaths_cumulative: u64,
    unrest_mean_bp: Option<f64>, unrest_peak_bp: Option<u16>, admin_regions: u64,
    admin_regions_with_markets: u64, admin_regions_without_markets: u64,
    active_wars: u64, active_crises: u64, market_count: u64,
    #[serde(skip)] nutrition_sum: f64,
    #[serde(skip)] unrest_sum: u64,
}

struct OpeningPrices {
    quotes: BTreeMap<String, BTreeMap<String, (f64, f64)>>,
    populations: BTreeMap<String, u64>,
}
impl OpeningPrices {
    fn read(world: &InitialWorld) -> Self {
        Self { quotes: world.macro_economy.markets().iter().map(|(unit, market)| (unit.clone(),
            market.commodities.iter().map(|(good, row)| (good.clone(),
                (row.price_centimes as f64, world.macro_economy.resident_daily_milli(unit, good)
                    * world.population.totals()[unit] as f64 / 1000.))).collect())).collect(),
            populations: world.population.totals().clone() }
    }
    fn index(&self, world: &InitialWorld, unit: Option<&str>, group: &str, goods: &[&str]) -> Option<f64> {
        self.index_with_quotes(unit, group, goods, |country, good|
            Some(world.macro_economy.markets().get(country)?.commodities.get(good)?.price_centimes as f64))
    }
    fn index_with_quotes(&self, unit: Option<&str>, group: &str, goods: &[&str],
        quote: impl Fn(&str, &str) -> Option<f64>) -> Option<f64> {
        // Native household demand is zero for these industrial goods. Their
        // observer-only basket averages price relatives, without inventing demand.
        let price_relatives = matches!(group, "iron_steel" | "textiles");
        let mut opening = 0.; let mut current = 0.;
        for (country, rows) in &self.quotes {
            if unit.is_some_and(|u| u != country) { continue; }
            for good in goods {
                let &(base, quantity) = rows.get(*good)?;
                let price = quote(country, good)?;
                if base <= 0. || price <= 0. || !base.is_finite() || !price.is_finite() { return None; }
                if price_relatives {
                    let weight = *self.populations.get(country)? as f64 / goods.len() as f64;
                    opening += weight;
                    current += weight * price / base;
                } else {
                    opening += base * quantity;
                    current += price * quantity;
                }
            }
        }
        let index = 100. * current / opening;
        (opening > 0. && index.is_finite()).then_some(index)
    }
}

fn scopes_mut<'a>(rows: &'a mut BTreeMap<String, ScopeMetrics>, unit: &'a str)
    -> impl Iterator<Item = &'a mut ScopeMetrics> {
    rows.iter_mut().filter_map(move |(key, value)| (key == "global" || key == unit).then_some(value))
}

fn unit_for_polity<'a>(world: &'a InitialWorld, polity: &'a str) -> &'a str {
    let id = polity.strip_prefix("state:").unwrap_or(polity);
    world.sources.polity_population_bindings.get(id).map_or(id, String::as_str)
}

fn government_unit(world: &InitialWorld, government: &str) -> Option<String> {
    let mut government = world.political_organization(government)?;
    for _ in 0..32 {
        if let Some(polity) = &government.opening_polity_id {
            return Some(unit_for_polity(world, polity).to_owned());
        }
        government = world.political_organization(government.predecessor.as_deref()?)?;
    }
    None
}

fn ledger_owner_units(world: &InitialWorld) -> BTreeMap<String, String> {
    let mut units = BTreeMap::new();
    for government in world.government_roster() {
        if let Some(unit) = government_unit(world, &government.identity.id) {
            units.insert(government.identity.id.clone(), unit);
        }
    }
    for organization in world.organizations() {
        units.insert(organization.id.clone(), organization.unit.clone());
        if let Some(firm) = &organization.firm { units.insert(firm.clone(), organization.unit.clone()); }
    }
    for (plant, _) in world.industrial_plants() {
        units.insert(plant.firm(), unit_for_polity(world, &plant.polity).to_owned());
    }
    for bank in world.private_credit().banks() {
        if let Some(unit) = units.get(&bank.organization).cloned() { units.insert(bank.owner(), unit); }
    }
    for (unit, market) in world.macro_economy.markets() { units.insert(market.id.clone(), unit.clone()); }
    for owner in world.ledger.baseline_account_owners() {
        if let Some(unit) = world.population.unit_for_person(owner)
            .and_then(|pool| world.population.parent_unit(pool))
            .or_else(|| world.population.parent_unit(owner)) {
            units.insert(owner.to_owned(), unit.to_owned());
        }
    }
    // Scenario issuance, world transport, deceased/unlocated owners and legacy
    // background payers without a native unit relationship stay unattributed.
    units
}

fn require_finite(world: &InitialWorld) -> io::Result<()> {
    let check = |scope: &str, field: &str, value: f64| {
        if value.is_finite() { Ok(()) }
        else { Err(io::Error::other(format!("non-finite {scope}/{field}: {value}"))) }
    };
    for (unit, market) in world.macro_economy.markets() {
        check(unit, "gold_reserve_units", market.gold_reserve_units)?;
        for (good, row) in &market.commodities {
            for (name, value) in [("inventory", row.inventory), ("produced", row.produced),
                ("demanded", row.demanded), ("consumed", row.consumed), ("unmet", row.unmet),
                ("imports", row.imports), ("exports", row.exports)] {
                check(unit, &format!("{good}/{name}"), value)?;
            }
        }
    }
    for (center, node) in &world.macro_economy.local {
        for (name, value) in [("producer_cash", node.producer_cash), ("household_cash", node.household_cash),
            ("residents_served", node.residents_served), ("worked_hours", node.worked_hours),
            ("income", node.income), ("sales", node.sales), ("nutrition", node.nutrition),
            ("satisfaction", node.satisfaction)] { check(center, name, value)?; }
        for (good, row) in &node.goods {
            for value in [row.inventory, row.produced, row.demanded, row.consumed, row.unmet, row.imports, row.exports] {
                check(center, good, value)?;
            }
        }
        for values in node.demographic_remainders.values() {
            for &value in values { check(center, "demographic_remainder", value)?; }
        }
        for value in node.input_orders.values().chain(node.export_bids.values()).chain(node.relief_food.values()) {
            check(center, "order_or_relief_quantity", *value)?;
        }
        if let Some(accounts) = node.class_accounts {
            for account in accounts {
                for value in [account.cash, account.income, account.spending] { check(center, "class_account", value)?; }
            }
        }
    }
    Ok(())
}

fn read_metrics(world: &InitialWorld, prices: &OpeningPrices) -> io::Result<BTreeMap<String, ScopeMetrics>> {
    require_finite(world)?;
    let mut rows: BTreeMap<_, _> = std::iter::once("global").chain(COUNTRIES)
        .map(|id| (id.to_owned(), ScopeMetrics::default())).collect();
    for (unit, market) in world.macro_economy.markets() {
        let base = prices.quotes.get(unit).ok_or_else(|| io::Error::other("new market lacks an opening price basis"))?;
        for scope in scopes_mut(&mut rows, unit) {
            scope.market_count += 1;
            for (good, commodity) in &market.commodities {
                let &(price, _) = base.get(good).ok_or_else(|| io::Error::other("commodity lacks opening price basis"))?;
                scope.output_constant_minor += commodity.produced * price;
                scope.output_current_minor += commodity.produced * commodity.price_centimes as f64;
            }
        }
    }
    for (unit, population) in world.population.totals().iter().chain(world.population.standalone_totals()) {
        for scope in scopes_mut(&mut rows, unit) {
            scope.population = scope.population.checked_add(*population).ok_or_else(|| io::Error::other("population sum overflow"))?;
        }
    }
    for node in world.macro_economy.local.values() {
        for scope in scopes_mut(&mut rows, &node.unit) {
            scope.nutrition_sum += node.nutrition * node.residents_served;
            scope.nutrition_population_covered += node.residents_served;
            if node.nutrition < 0.8 { scope.undernourished_population += node.residents_served; }
            scope.famine_deaths_cumulative = scope.famine_deaths_cumulative.checked_add(node.famine_deaths)
                .ok_or_else(|| io::Error::other("famine death sum overflow"))?;
        }
    }
    for (&id, region) in &world.administrative_opening.market_regions {
        if region.level != 2 { continue; }
        let Some(state) = world.administrative_state.get(id) else { continue; };
        let Some(polity) = state.legal_polity_id.as_deref().or_else(|| region.polity()) else { continue; };
        let unit = unit_for_polity(world, polity);
        let covered = world.administrative_market_book.as_ref()
            .is_some_and(|book| book.districts.contains_key(&id));
        for scope in scopes_mut(&mut rows, unit) {
            scope.admin_regions += 1;
            if !covered { scope.admin_regions_without_markets += 1; continue; }
            scope.admin_regions_with_markets += 1;
            scope.unrest_sum += u64::from(state.unrest_bp);
            scope.unrest_peak_bp = Some(scope.unrest_peak_bp.unwrap_or(0).max(state.unrest_bp));
        }
    }
    let governments: Vec<_> = world.government_roster().map(|g| g.identity.id.clone()).collect();
    for government in &governments {
        let unit = government_unit(world, government).unwrap_or_default();
        let balance = world.ledger.default_account(government);
        for scope in scopes_mut(&mut rows, &unit) {
            if let Some(balance) = &balance {
                scope.treasury_cash_minor += i128::from(balance.cash);
                scope.treasury_accounts += 1;
            }
            scope.government_debt_minor += world.baseline_debt_principal(government);
        }
    }
    for (left, right) in world.baseline_active_wars() {
        rows.get_mut("global").unwrap().active_wars += 1;
        let units: BTreeSet<_> = [government_unit(world, left), government_unit(world, right)].into_iter().flatten().collect();
        for unit in units {
            if let Some(scope) = rows.get_mut(&unit) { scope.active_wars += 1; }
        }
    }
    for crisis in world.active_dynamic_crises() {
        let government = crisis.response_government.as_deref().unwrap_or(&crisis.signal.government);
        let unit = government_unit(world, government).unwrap_or_default();
        for scope in scopes_mut(&mut rows, &unit) { scope.active_crises += 1; }
    }
    let sites: BTreeMap<_, _> = world.private_credit().sites().map(|s| (s.firm.as_str(), s)).collect();
    let mut firms = BTreeSet::new();
    for (plant, _) in world.industrial_plants() {
        let firm = plant.firm();
        if !firms.insert(firm.clone()) { continue; }
        let unit = unit_for_polity(world, &plant.polity);
        let credit = sites.get(firm.as_str());
        let bankrupt = credit.is_some_and(|s| matches!(s.status,
            EnterpriseStatus::Administration | EnterpriseStatus::Liquidating | EnterpriseStatus::Closed));
        let operating = world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0) > 0;
        for scope in scopes_mut(&mut rows, unit) {
            scope.enterprises.total += 1;
            if world.clock.current_day() == 0 { scope.enterprises.unobserved += 1; }
            else if bankrupt { scope.enterprises.bankrupt += 1; }
            else if operating { scope.enterprises.operating += 1; }
            else { scope.enterprises.stopped += 1; }
        }
    }
    // Opening workshops and services have no daily physical batch counter.
    // Preserve them in coverage as unobserved, rather than calling them idle.
    for organization in world.organizations() {
        let Some(firm) = &organization.firm else { continue; };
        if !firms.insert(firm.clone()) { continue; }
        let bankrupt = sites.get(firm.as_str()).is_some_and(|s| matches!(s.status,
            EnterpriseStatus::Administration | EnterpriseStatus::Liquidating | EnterpriseStatus::Closed));
        for scope in scopes_mut(&mut rows, &organization.unit) {
            scope.enterprises.total += 1;
            if bankrupt { scope.enterprises.bankrupt += 1; }
            else if world.enterprises.stopped.contains(firm) { scope.enterprises.stopped += 1; }
            else { scope.enterprises.unobserved += 1; }
        }
    }
    for (unit, scope) in &mut rows {
        scope.nutrition_mean = (scope.nutrition_population_covered > 0.)
            .then_some(scope.nutrition_sum / scope.nutrition_population_covered);
        scope.unrest_mean_bp = (scope.admin_regions_with_markets > 0).then_some(scope.unrest_sum as f64 / scope.admin_regions_with_markets as f64);
        let observed = scope.enterprises.total - scope.enterprises.unobserved;
        scope.enterprises.operating_rate = (observed > 0).then_some(scope.enterprises.operating as f64 / observed as f64);
        scope.price_indices = GROUPS.iter().map(|&(key, goods)| (key.to_owned(), prices.index(world,
            (unit != "global").then_some(unit.as_str()), key, goods))).collect();
        if !scope.output_constant_minor.is_finite() || !scope.output_current_minor.is_finite()
            || !scope.nutrition_sum.is_finite() || !scope.nutrition_population_covered.is_finite()
            || scope.nutrition_mean.is_some_and(|v| !v.is_finite())
            || !scope.undernourished_population.is_finite()
            || scope.price_indices.values().flatten().any(|v| !v.is_finite()) {
            return Err(io::Error::other(format!("non-finite aggregate in {unit}")));
        }
    }
    Ok(rows)
}

fn record_breaches(day: i64, rows: &BTreeMap<String, ScopeMetrics>, reference: &BTreeMap<String, ScopeMetrics>,
    seen: &mut BTreeSet<String>, output: &mut Vec<Value>) {
    if day == 0 { return; }
    for (country, row) in rows {
        let initial = reference.get(country);
        let mut record = |severity: &str, metric: &str, hit: bool, value: f64, threshold: f64, detail: &str| {
            if hit && seen.insert(format!("{country}:{metric}:{severity}")) {
                output.push(json!({"severity":severity,"day":day,"country":country,"metric":metric,
                    "value":value,"threshold":threshold,"detail":detail}));
            }
        };
        if let Some(base) = initial.filter(|r| r.output_constant_minor > 0.) {
            let ratio = row.output_constant_minor / base.output_constant_minor;
            record("critical", "output_constant_minor", ratio < 0.2, row.output_constant_minor,
                base.output_constant_minor * 0.2, "Daily gross output fell below 20% of the first settled day, at fixed opening prices; this is not GDP.");
            record("high", "output_constant_minor", ratio < 0.5, row.output_constant_minor,
                base.output_constant_minor * 0.5, "Daily gross output fell below 50% of the first settled day, at fixed opening prices.");
        }
        if let Some(nutrition) = row.nutrition_mean {
            record("critical", "nutrition_mean", nutrition < 0.5, nutrition, 0.5, "Population-weighted modeled nutrition below 0.5.");
            record("high", "nutrition_mean", nutrition < 0.8, nutrition, 0.8, "Population-weighted nutrition entered the native excess-mortality range.");
        }
        record("high", "famine_deaths_cumulative", row.famine_deaths_cumulative > 0,
            row.famine_deaths_cumulative as f64, 0., "First recorded native excess famine deaths; deaths settle on 30-day demographic boundaries.");
        if let Some(base) = initial.filter(|r| r.population > 0) {
            record("critical", "population", row.population as f64 / (base.population as f64) < 0.9,
                row.population as f64, base.population as f64 * 0.9, "Population fell more than 10% below the first settled day.");
        }
        if let Some(peak) = row.unrest_peak_bp {
            record("high", "unrest_peak_bp", peak >= 8000, f64::from(peak), 8000., "At least one represented second-level district reached 8000 unrest basis points.");
        }
        if let Some(mean) = row.unrest_mean_bp {
            record("critical", "unrest_mean_bp", mean >= 8000., mean, 8000., "Mean represented second-level district unrest reached 8000 basis points.");
        }
        if let Some(rate) = row.enterprises.operating_rate {
            record("high", "enterprises.operating_rate", rate < 0.2, rate, 0.2,
                "Fewer than 20% of enterprises with observed physical production/status were operating on this settled day.");
        }
        if row.enterprises.total > 0 {
            record("critical", "enterprises.bankrupt", row.enterprises.bankrupt * 2 >= row.enterprises.total,
                row.enterprises.bankrupt as f64, row.enterprises.total as f64 / 2., "At least half of represented enterprises are in administration, liquidation, or closed.");
        }
        for (group, index) in &row.price_indices {
            if let Some(index) = index {
                record("high", &format!("price_indices.{group}"), *index > 200., *index, 200., "Fixed opening-demand basket price index exceeded 200 (opening=100).");
                record("medium", &format!("price_indices.{group}"), *index < 50., *index, 50., "Fixed opening-demand basket price index fell below 50 (opening=100).");
            }
        }
        if let Some(base) = initial.filter(|r| r.treasury_cash_minor > 0) {
            record("high", "treasury_cash_minor", row.treasury_cash_minor == 0,
                0., base.treasury_cash_minor as f64, "A previously funded treasury is exhausted; zero opening treasuries are not classified as collapse.");
        }
        record("high", "government_debt_minor", row.government_debt_minor > 0 && row.treasury_cash_minor == 0,
            row.government_debt_minor as f64, 0., "Outstanding government principal with no treasury cash.");
    }
}

fn date(clock: GameClock) -> String {
    let d = clock.current_date(); format!("{:04}-{:02}-{:02}", d.year, d.month, d.day)
}

fn snapshot(day: i64, clock: GameClock, mut rows: BTreeMap<String, ScopeMetrics>) -> Value {
    let global = rows.remove("global").unwrap();
    json!({"day":day,"date":date(clock),"global":global,"countries":rows})
}

fn write_document(path: &Path, document: &Value) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) { fs::create_dir_all(parent)?; }
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_vec_pretty(document)?)?;
    fs::rename(temporary, path)
}

fn advance_day(world: &mut InitialWorld, day: i64) -> io::Result<()> {
    let mut target = world.clock;
    target.advance_minutes(day * MINUTES_PER_DAY - world.clock.snapshot().total_minutes)?;
    while world.clock.current_day() < day {
        let before = world.clock;
        if world.land_battle_in_progress() {
            let remaining = target.fixed_steps_since(world.clock);
            let steps = u64::try_from(remaining.min(1200)).map_err(io::Error::other)?;
            world.advance_active_land_battle(steps, None, Default::default())?;
        } else {
            world.advance_migrated_domains(day * MINUTES_PER_DAY - world.clock.snapshot().total_minutes, &BTreeMap::new())?;
        }
        if world.clock == before && !world.land_battle_in_progress() {
            return Err(io::Error::other("native clock failed to advance"));
        }
    }
    if world.clock.current_day() != day { return Err(io::Error::other("native clock skipped a requested sample day")); }
    Ok(())
}

fn elapsed_metadata(document: &mut Value, start: Instant, simulation: f64, observation: f64,
    checkpoint: f64, slowest: &[(i64, f64)], domains: [u128; 5]) {
    let elapsed = start.elapsed().as_secs_f64();
    let days = document["metadata"]["completed_days"].as_i64().unwrap_or(0);
    document["metadata"]["elapsed_seconds"] = json!(elapsed);
    document["metadata"]["simulation_seconds"] = json!(simulation);
    document["metadata"]["observation_seconds"] = json!(observation);
    document["metadata"]["days_per_second"] = json!(if elapsed > 0. { days as f64 / elapsed } else { 0. });
    let names = ["wages", "organizations", "livelihood", "characters", "economy_population"];
    let mut stages: BTreeMap<_, _> = names.into_iter().zip(domains.map(|n| n as f64 / 1_000_000.)).collect();
    stages.insert("remaining_day_and_cross_domain", (simulation - stages.values().sum::<f64>()).max(0.));
    document["performance"] = json!({"advance_seconds":simulation,"observation_seconds":observation,
        "checkpoint_seconds":checkpoint,"domain_seconds":stages,
        "slowest_days":slowest.iter().map(|(day,seconds)| json!({"day":day,"seconds":seconds})).collect::<Vec<_>>()});
}

fn simulate(options: &Options, document: &mut Value) -> io::Result<()> {
    let initialization = Instant::now();
    let bootstrap = match &options.data { Some(data) => WorldBootstrap::load_from(data)?, None => WorldBootstrap::load()? };
    let mut world = bootstrap.create("country_fra")?;
    let prices = OpeningPrices::read(&world);
    let opening = read_metrics(&world, &prices)?;
    for (scope, row) in &opening {
        for (group, _) in GROUPS {
            if !row.price_indices.get(group).copied().flatten()
                .is_some_and(|index| index.is_finite() && (index - 100.).abs() < 1e-8) {
                return Err(io::Error::other(format!("missing or invalid native opening price basis for {scope}/{group}")));
            }
        }
    }
    for country in COUNTRIES {
        let row = &opening[country];
        if row.market_count != 1 || row.population == 0 || row.admin_regions_with_markets == 0 {
            return Err(io::Error::other(format!("missing native baseline coverage for {country}: markets={}, population={}, level2_admin_with_markets={}; provide the real global catalogue with --data-dir", row.market_count, row.population, row.admin_regions_with_markets)));
        }
    }
    document["metadata"]["initialization_seconds"] = json!(initialization.elapsed().as_secs_f64());
    document["metadata"]["start_date"] = json!(date(world.clock));
    document["metadata"]["end_date"] = json!(date(world.clock));
    document["samples"].as_array_mut().unwrap().push(snapshot(0, world.clock, opening));
    let mut cursor = LedgerCursor::default();
    let opening_ledger = cursor.observe(&world.ledger)?;
    let opening_invalid = opening_ledger.currencies.values().any(|row| row[2] != 0)
        || opening_ledger.maximum_account_difference != 0 || !opening_ledger.invalid_accounts.is_empty();
    let opening_scopes = world.ledger.baseline_scope_audit(&opening_ledger, &COUNTRIES, &ledger_owner_units(&world));
    document["opening_ledger"] = serde_json::to_value(opening_ledger)?;
    document["opening_ledger"]["scopes"] = serde_json::to_value(opening_scopes)?;
    if opening_invalid {
        document["metadata"]["attempted_day"] = json!(0);
        document["first_breaches"] = json!([{"severity":"critical","day":0,"country":"global",
            "metric":"ledger_reconciliation","value":document["opening_ledger"]["cumulative_difference"],
            "threshold":0,"detail":"Opening formal Ledger cash does not reconcile to authorized currency budgets, or an opening account violates bounds."}]);
        return Err(io::Error::other("opening ledger reconciliation failed"));
    }
    let start = Instant::now();
    let mut simulation = 0.; let mut observation = 0.; let mut checkpoint = 0.;
    let mut domains = [0u128; 5];
    let mut slowest = Vec::new();
    let mut seen = BTreeSet::new();
    let mut reference = BTreeMap::new();
    let mut fallback: Option<Value> = None;
    let mut output = Vec::new();
    write_document(&options.output, document)?;
    for day in 1..=options.days {
        document["metadata"]["attempted_day"] = json!(day);
        let tick = Instant::now();
        day_measurement::enable();
        let result = advance_day(&mut world, day);
        let measured = day_measurement::take();
        for (total, value) in domains.iter_mut().zip(measured) { *total += value; }
        let seconds = tick.elapsed().as_secs_f64(); simulation += seconds;
        slowest.push((day, seconds)); slowest.sort_by(|a,b| b.1.total_cmp(&a.1)); slowest.truncate(10);
        result?;
        let tick = Instant::now();
        let rows = read_metrics(&world, &prices)?;
        if day == 1 { reference = read_metrics(&world, &prices)?; }
        record_breaches(day, &rows, &reference, &mut seen, &mut output);
        let ledger = cursor.observe(&world.ledger)?;
        let invalid = ledger.currencies.values().any(|row| row[2] != 0)
            || ledger.maximum_account_difference != 0 || !ledger.invalid_accounts.is_empty();
        let ledger_scopes = world.ledger.baseline_scope_audit(&ledger, &COUNTRIES, &ledger_owner_units(&world));
        let mut ledger_value = serde_json::to_value(&ledger)?; ledger_value["day"] = json!(day);
        ledger_value["scopes"] = serde_json::to_value(&ledger_scopes)?;
        document["daily_ledger"].as_array_mut().unwrap().push(ledger_value);
        if invalid {
            for (country, scope) in &ledger_scopes {
                if country == "global" || scope.maximum_account_difference.unwrap_or(0) == 0 && scope.invalid_accounts == 0 { continue; }
                output.push(json!({"severity":"critical","day":day,"country":country,"metric":"ledger_reconciliation",
                    "value":scope.maximum_account_difference,"threshold":0,
                    "detail":"Native-unit account group has unposted cash movements or invalid account bounds; jurisdiction uses actual owner relationships."}));
            }
            output.push(json!({"severity":"critical","day":day,"country":"global","metric":"ledger_reconciliation",
                "value":ledger.maximum_account_difference,"threshold":0,
                "detail":"Account cash does not reconcile with newly posted transactions and authorized budget changes, or an account/denomination violates bounds."}));
        }
        document["first_breaches"] = json!(output);
        document["metadata"]["completed_days"] = json!(day);
        document["metadata"]["end_date"] = json!(date(world.clock));
        if day == 1 || day % options.every == 0 || day == options.days || day == FALLBACK_DAYS || invalid {
            document["samples"].as_array_mut().unwrap().push(snapshot(day, world.clock, rows));
        }
        observation += tick.elapsed().as_secs_f64();
        elapsed_metadata(document, start, simulation, observation, checkpoint, &slowest, domains);
        if invalid { return Err(io::Error::other("native daily ledger reconciliation failed")); }
        let predicted = start.elapsed().as_secs_f64() * options.days as f64 / day as f64;
        if day == FALLBACK_DAYS && options.days > FALLBACK_DAYS {
            let path = options.output.parent().unwrap_or(Path::new(".")).join("wave7_b1_baseline_metrics_1095.json");
            let mut saved = document.clone(); saved["metadata"]["status"] = json!("fallback_1095");
            // The projection is diagnostic only. Actually attempt the requested
            // horizon until the wall-clock budget is spent before falling back.
            saved["metadata"]["projected_requested_seconds"] = json!(predicted);
            write_document(&path, &saved)?; fallback = Some(saved);
        }
        if day >= FALLBACK_DAYS && options.max_seconds.is_some_and(|budget| start.elapsed().as_secs_f64() >= budget) && day < options.days {
            if let Some(mut saved) = fallback.take() {
                saved["metadata"]["attempted_completed_days"] = json!(day);
                saved["metadata"]["attempted_elapsed_seconds"] = json!(start.elapsed().as_secs_f64());
                saved["metadata"]["fallback_reason"] = json!("time_budget_reached_after_fallback_checkpoint");
                *document = saved; write_document(&options.output, document)?; return Ok(());
            }
            return Err(io::Error::new(io::ErrorKind::TimedOut, "native time budget reached without a valid fallback checkpoint"));
        }
        if day % options.every == 0 || day == options.days || day == FALLBACK_DAYS {
            let tick = Instant::now(); write_document(&options.output, document)?;
            checkpoint += tick.elapsed().as_secs_f64();
            eprintln!("wave7-b1 native day {day}/{}: {:.3} days/s; {:.2}s elapsed", options.days,
                document["metadata"]["days_per_second"].as_f64().unwrap_or(0.), start.elapsed().as_secs_f64());
        }
    }
    document["metadata"]["status"] = json!("completed");
    elapsed_metadata(document, start, simulation, observation, checkpoint, &slowest, domains);
    write_document(&options.output, document)
}

pub fn run_cli(args: impl Iterator<Item = OsString>) -> io::Result<()> {
    let options = Options::parse(args)?;
    let mut document = json!({"schema_version":1,"metadata":{
        "requested_days":options.days,"completed_days":0,"sample_every":options.every,"status":"running",
        "elapsed_seconds":0.,"days_per_second":0.,"start_date":"1900-01-01","end_date":"1900-01-01",
        "build_profile":if cfg!(debug_assertions) {"debug"} else {"release"},
        "source_commit":std::env::var("WWO_BASELINE_SOURCE_COMMIT").or_else(|_|std::env::var("GITHUB_SHA")).ok(),
        "max_seconds":options.max_seconds,
        "overflow_checks_env":std::env::var("CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS").ok(),
        "overflow_detection":"i128 reconciliation of account cash and new receipts; checked observer population sums; CI sets CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true to trap native integer arithmetic; not a proof against every saturating cast",
        "scenario":"Unmodified WorldBootstrap::create(country_fra) global native opening. No player orders, synthetic wars, cash injections, inventory edits, or forced enterprise registration.",
        "metric_definitions":{
            "output":"Latest daily produced commodity flow, summed once from consolidated national markets. Constant value uses each national commodity opening price; not GDP/value added. Day zero is opening initialization, not a settled day; breach comparisons use day one.",
            "price_indices":"Opening=100. Staples (wheat/rye/maize/rice/potatoes) and coal use Laspeyres fixed opening calibrated native resident demand times opening population. Iron/steel (iron_ore/pig_iron/steel) and textiles (cotton_cloth/wool_cloth) have zero native resident demand: their country index is the equal-weight arithmetic mean of each actual quote divided by its opening quote; the global index weights country indices by fixed opening national population. These industrial reference baskets are observer-only and never alter native demand. All four groups require valid positive opening quotes for global and all eight countries; missing quotes or bases fail before simulation.",
            "currency":"denomination:formal_simulation_minor_v1; common simulation minor units, not historical pounds/francs/marks or exchange-rate conversions.",
            "debt":"Outstanding principal of all native government debt schedules, including bonds and reparations; excludes future interest.",
            "enterprises":"Unique formal physical plants plus actually registered firm organizations. Day-zero physical activity is unobserved because no daily settlement has occurred. Operating means positive native latest daily physical batches; stopped means zero batches or explicit stop; bankrupt means administration/liquidating/closed. Services/workshops without a daily production counter are unobserved, excluded from operating-rate denominator.",
            "population":"Global sum of disjoint national totals plus standalone totals; country means its existing native population unit, excluding overlapping historical aggregates.",
            "nutrition":"Resident-weighted native local-market nutrition, covering only residents served by those catchments; standalone and individually managed residents without this aggregate record are not imputed. Undernourished population is modeled residents in catchments below 0.8, the existing excess-mortality trigger; famine_deaths_cumulative is the native counter, not an estimated death count.",
            "unrest":"Unweighted mean and maximum of level-2 administrative rows actually attached to native market catchments, by current legal polity. admin_regions_with_markets/without_markets expose coverage; unbound default-zero rows do not enter the mean or peak. Absent coverage is null.",
            "ledger":"Only formal Ledger accounts and their journals are reconciled; separate macro LocalMarket floating-point household/producer cash and market gold reserves are scanned for non-finite values, not claimed to be included in this double-entry reconciliation. Each day compares all currency cash totals to authorized budgets and each account's balance change to only the new posted receipts plus authorized source-budget changes. Integer i128 calculations; currencies entries=[cash,budget,difference]. scopes contains global, eight countries, other_countries and unattributed owner groups. daily_account_difference sums per-account receipt reconciliation residuals, not treasury changes; maximum/absolute residuals expose offsetting mistakes. Zero-account groups have null differences. Native government/registered firm/plant/person/population/market links determine jurisdiction; missing links are unattributed.",
            "wars":"Active unordered government pairs with Conflict::War; an armistice is not counted. Country counts include either side.",
            "crises":"Unresolved native dynamic crises, assigned to current response government (trigger government if absent).",
            "diagnostic_thresholds":"Observer-only screening thresholds in record_breaches; they do not change any gameplay rule. Every breach day is checked daily, independent of the 30-day plotted sample interval.",
            "performance":"Monotonic wall-clock timings around native advancement and read-only observation. Existing five settlement stages measured only during this command; remaining time includes subsequent cross-domain settlement, AI, diplomacy, military, and publication. No inferred fine-grained hotspot claims."
        }},"samples":[],"daily_ledger":[],"first_breaches":[],"performance":{}});
    let result = catch_unwind(AssertUnwindSafe(|| simulate(&options, &mut document)));
    let failure = match result {
        Ok(Ok(())) => None,
        Ok(Err(error)) => Some(("error", error.to_string())),
        Err(payload) => Some(("panic", payload.downcast_ref::<String>().cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "native simulation panic with non-string payload".into()))),
    };
    if let Some((kind, message)) = failure {
        document["metadata"]["status"] = json!("failed");
        document["metadata"]["failure"] = json!({"kind":kind,"day":document["metadata"]["attempted_day"],"message":message});
        write_document(&options.output, &document)?;
        return Err(io::Error::other(message));
    }
    println!("{}", document["metadata"]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn baseline_options_reject_nonfinite_budget_and_invalid_intervals() {
        for args in [["--max-seconds", "NaN"], ["--days", "0"], ["--sample-every", "0"]] {
            assert!(Options::parse(args.into_iter().map(OsString::from)).is_err());
        }
        let options = Options::parse(["--days", "1095", "--sample-every", "30"].into_iter().map(OsString::from)).unwrap();
        assert_eq!(options.days, 1095);
    }
    #[test]
    fn baseline_opening_baskets_cover_zero_demand_industrial_quotes() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        assert!(world.macro_economy.markets().values().all(|market|
            market.commodities.values().all(|row| row.demanded == 0.)));
        let prices = OpeningPrices::read(&world);
        for unit in std::iter::once(None).chain(COUNTRIES.map(Some)) {
            for (group, goods) in GROUPS {
                let index = prices.index(&world, unit, group, goods).expect("opening basket must be available");
                assert!((index - 100.).abs() < 1e-10);
            }
        }
        for (group, goods) in [GROUPS[2], GROUPS[3]] {
            assert!(prices.quotes.values().all(|rows| goods.iter().all(|good| rows[*good].1 == 0.)));
            let quote = |country: &str, good: &str| Some(
                world.macro_economy.markets().get(country)?.commodities.get(good)?.price_centimes as f64
                    * if country == "country_fra" && good == goods[0] { 2. } else { 1. });
            // Doubling one French quote changes its equal-weight national index
            // by 100 / basket size, regardless of commodity units or zero demand.
            let country = prices.index_with_quotes(Some("country_fra"), group, goods, quote).unwrap();
            assert!((country - (100. + 100. / goods.len() as f64)).abs() < 1e-10);
            let global = prices.index_with_quotes(None, group, goods, quote).unwrap();
            let population: u64 = prices.quotes.keys().map(|unit| prices.populations[unit]).sum();
            let expected = 100. + 100. / goods.len() as f64 * prices.populations["country_fra"] as f64 / population as f64;
            assert!((global - expected).abs() < 1e-10);
        }
    }
    #[test]
    fn baseline_breaches_preserve_first_actual_day_and_ignore_unsettled_opening() {
        let mut rows = BTreeMap::from([("global".into(), ScopeMetrics { nutrition_mean: Some(0.2), ..Default::default() })]);
        let mut seen = BTreeSet::new(); let mut events = Vec::new();
        record_breaches(0, &rows, &BTreeMap::new(), &mut seen, &mut events);
        assert!(events.is_empty());
        record_breaches(7, &rows, &BTreeMap::new(), &mut seen, &mut events);
        record_breaches(8, &rows, &BTreeMap::new(), &mut seen, &mut events);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event["day"] == 7));
        rows.get_mut("global").unwrap().enterprises.operating_rate = None;
        assert!(events.iter().all(|event| event["metric"] != "enterprises.operating_rate"));
    }
}
