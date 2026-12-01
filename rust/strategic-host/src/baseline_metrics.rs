//! Read-only observations for the opt-in Wave 7-B1 native-world run.
//! This module never advances, repairs, funds, or otherwise mutates the world.
use super::{
    finance::private_credit::EnterpriseStatus,
    organization_diplomacy::{Conflict, DiplomaticAction},
    organization_registration::OrganizationKind,
    InitialWorld,
};
use crate::formal_macro::CommodityState;
use crate::formal_save::invalid;
use serde::Serialize;
use std::{collections::BTreeMap, io};

pub const COUNTRIES: [&str; 8] = [
    "british_isles_1900", "german_empire", "country_fra", "russian_empire",
    "united_states_1900", "qing_empire", "empire_of_japan", "swiss_confederation",
];
const PRICE_GROUPS: [&str; 4] = ["staples", "coal", "iron_steel", "textiles"];

#[derive(Clone, Debug, Default, Serialize)]
pub struct EnterpriseMetrics {
    pub total: u64,
    pub operating: u64,
    pub stopped: u64,
    pub bankrupt: u64,
    /// Registered service/retail firms without an observable daily production count.
    pub unobserved: u64,
    pub operating_rate: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct RegionMetrics {
    pub population: u64,
    pub market_count: u64,
    /// Gross daily production, including intermediate goods; this is not GDP.
    pub total_output_constant_centimes: Option<f64>,
    pub total_output_current_centimes: Option<f64>,
    pub price_indices: BTreeMap<String, Option<f64>>,
    pub treasury_cash_centimes: Option<i128>,
    pub treasury_accounts: u64,
    /// Unpaid bond principal plus contractual unpaid war reparations, excluding coupons.
    pub government_debt_centimes: i128,
    pub enterprises: EnterpriseMetrics,
    pub nutrition_mean_bp: Option<f64>,
    pub nutrition_covered_population: f64,
    /// Residents in market catchments whose nutrition ratio is below 0.8.
    /// This is an exposure estimate, not individual diagnoses or famine deaths.
    pub undernourished_population: f64,
    pub famine_deaths_cumulative: u64,
    pub unrest_mean_bp: Option<f64>,
    pub unrest_peak_bp: Option<u16>,
    pub district_count: u64,
    pub active_wars: u64,
    pub active_dynamic_crises: u64,
    pub active_famine_crises: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct IntegrityMetrics {
    pub ledger_cash_centimes: i128,
    pub ledger_budget_centimes: i128,
    pub ledger_difference_centimes: i128,
}

#[derive(Clone, Debug, Serialize)]
pub struct BaselineSample {
    pub day: i64,
    pub date: String,
    pub global: RegionMetrics,
    pub countries: BTreeMap<String, RegionMetrics>,
    pub integrity: IntegrityMetrics,
}

/// Frozen opening prices and equal-weight within-group price relatives. Sampling does not alter
/// any game parameters and does not serialize or clone growing journal histories.
pub struct BaselineObserver {
    population_units: BTreeMap<String, String>,
    opening_population: BTreeMap<String, u64>,
    opening_prices: BTreeMap<String, BTreeMap<String, i64>>,
}

#[derive(Default)]
struct Accumulator {
    metrics: RegionMetrics,
    nutrition_total: f64,
    unrest_total: u64,
    prices: [[f64; 2]; 4],
}

impl Accumulator {
    fn finish(mut self, day: i64, scope: &str) -> io::Result<RegionMetrics> {
        for (name, [current, opening]) in PRICE_GROUPS.into_iter().zip(self.prices) {
            self.metrics.price_indices.insert(name.into(), ratio(current, opening, 100., day, name)?);
        }
        self.metrics.nutrition_mean_bp = ratio(self.nutrition_total,
            self.metrics.nutrition_covered_population, 10_000., day, "nutrition_mean_bp")?;
        self.metrics.unrest_mean_bp = ratio(self.unrest_total as f64,
            self.metrics.district_count as f64, 1., day, "unrest_mean_bp")?;
        let firms = &mut self.metrics.enterprises;
        let observed = firms.operating + firms.stopped + firms.bankrupt;
        firms.operating_rate = (day > 0).then(|| ratio(firms.operating as f64,
            observed as f64, 1., day, "operating_rate")).transpose()?.flatten();
        for (field, value) in [
            ("nutrition_covered_population", self.metrics.nutrition_covered_population),
            ("undernourished_population", self.metrics.undernourished_population),
        ] { finite_at(value, day, || format!("{scope}.{field}"))?; }
        for (field, value) in [
            ("total_output_constant_centimes", self.metrics.total_output_constant_centimes),
            ("total_output_current_centimes", self.metrics.total_output_current_centimes),
        ] {
            if let Some(value) = value { finite_at(value, day, || format!("{scope}.{field}"))?; }
        }
        Ok(self.metrics)
    }
}

impl BaselineObserver {
    pub fn new(world: &InitialWorld) -> io::Result<Self> {
        if world.clock.current_day() != 0 {
            return Err(invalid("Wave 7-B1 baseline must start at native world day zero"));
        }
        // WorldBootstrap permits source-only installations without world.json.
        // They are useful elsewhere, but cannot stand in for this global baseline.
        let mut districts: BTreeMap<&str, u64> = COUNTRIES.into_iter().map(|country| (country, 0)).collect();
        let mut global_districts = 0u64;
        for (&id, region) in &world.administrative_opening.market_regions {
            if region.level != 2 { continue; }
            let Some(state) = world.administration().get(id) else { continue };
            global_districts += 1;
            if let Some(count) = state.legal_polity_id.as_deref()
                .and_then(|polity| polity.strip_prefix("state:"))
                .and_then(|country| districts.get_mut(country)) {
                *count += 1;
            }
        }
        if global_districts == 0 {
            return Err(invalid("baseline lacks registered level-2 administrative state; prepare the full world.json inputs"));
        }
        let missing: Vec<_> = districts.into_iter().filter_map(|(country, count)| (count == 0).then_some(country)).collect();
        if !missing.is_empty() {
            return Err(invalid(format!("baseline lacks level-2 administrative coverage for: {}", missing.join(", "))));
        }
        let mut population_units = BTreeMap::new();
        for country in COUNTRIES {
            let unit = world.sources.polity_population_bindings.get(country)
                .ok_or_else(|| invalid(format!("baseline country lacks population binding: {country}")))?;
            if world.population.population_total(unit).is_none()
                || !world.macro_economy.markets().contains_key(unit) {
                return Err(invalid(format!("baseline country lacks native population/market: {country} -> {unit}")));
            }
            population_units.insert(country.into(), unit.clone());
        }
        let opening_prices = world.macro_economy.markets().iter().map(|(unit, market)| {
            (unit.clone(), market.commodities.iter().map(|(id, row)| (id.clone(), row.price_centimes)).collect())
        }).collect();
        Ok(Self { population_units, opening_population: world.population.totals().clone(), opening_prices })
    }

    pub fn observe(&self, world: &InitialWorld, day: i64) -> io::Result<BaselineSample> {
        if day != world.clock.current_day() {
            return Err(invalid(format!("baseline day mismatch: requested {day}, world {}", world.clock.current_day())));
        }
        let mut global = Accumulator::default();
        global.metrics.population = world.population.global_total();
        let mut countries: BTreeMap<String, Accumulator> = self.population_units.iter().map(|(country, unit)| {
            let mut row = Accumulator::default();
            row.metrics.population = world.population.population_total(unit).ok_or_else(|| invalid(format!(
                "day {day}: country population binding disappeared: {country} -> {unit}")))?;
            Ok((country.clone(), row))
        }).collect::<io::Result<_>>()?;

        for (unit, market) in world.macro_economy.markets() {
            finite_at(market.gold_reserve_units, day, || format!("markets.{unit}.gold_reserve_units"))?;
            let mut constant = 0.;
            let mut nominal = 0.;
            let mut prices = [[0.; 2]; 4];
            let opening = self.opening_prices.get(unit)
                .ok_or_else(|| invalid(format!("day {day}: no frozen opening prices for market {unit}")))?;
            for (good, row) in &market.commodities {
                check_commodity(row, day, || format!("markets.{unit}.{good}"))?;
                let initial = *opening.get(good).ok_or_else(|| invalid(format!(
                    "day {day}: no frozen opening price for {unit}.{good}")))?;
                if initial < 1 {
                    return Err(invalid(format!("day {day}: nonpositive opening price for {unit}.{good}")));
                }
                constant += row.produced * initial as f64;
                nominal += row.produced * row.price_centimes as f64;
                if let Some(group) = price_group(good) {
                    // Intermediate and manufactured goods have zero direct
                    // household catalogue demand. Equal-weight price relatives
                    // keep every named index observable without inventing demand.
                    prices[group][0] += row.price_centimes as f64 / initial as f64;
                    prices[group][1] += 1.;
                }
            }
            finite_at(constant, day, || format!("markets.{unit}.total_output_constant_centimes"))?;
            finite_at(nominal, day, || format!("markets.{unit}.total_output_current_centimes"))?;
            let national = self.country_for_unit(unit).and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut global).chain(national) {
                target.metrics.market_count += 1;
                *target.metrics.total_output_constant_centimes.get_or_insert(0.) += constant;
                *target.metrics.total_output_current_centimes.get_or_insert(0.) += nominal;
            }
            if let Some(target) = self.country_for_unit(unit).and_then(|c| countries.get_mut(c)) {
                target.prices = prices;
            }
            let weight = *self.opening_population.get(unit).ok_or_else(|| invalid(format!(
                "day {day}: no frozen population weight for {unit}")))? as f64;
            for (sum, row) in global.prices.iter_mut().zip(prices) {
                sum[0] += row[0] * weight;
                sum[1] += row[1] * weight;
            }
        }

        for (center, node) in &world.macro_economy.local {
            for (field, value) in [
                ("producer_cash", node.producer_cash), ("household_cash", node.household_cash),
                ("residents_served", node.residents_served), ("worked_hours", node.worked_hours),
                ("income", node.income), ("sales", node.sales), ("nutrition", node.nutrition),
                ("satisfaction", node.satisfaction),
            ] { finite_at(value, day, || format!("local.{center}.{field}"))?; }
            if !(0.0..=1.0).contains(&node.nutrition) || !(0.0..=1.0).contains(&node.satisfaction) {
                return Err(invalid(format!("day {day}: nutrition/satisfaction outside [0,1] at local.{center}")));
            }
            if node.residents_served < 0. {
                return Err(invalid(format!("day {day}: negative local.{center}.residents_served")));
            }
            for (good, row) in &node.goods { check_commodity(row, day, || format!("local.{center}.{good}"))?; }
            for (kind, values) in [("input_orders", &node.input_orders), ("export_bids", &node.export_bids),
                ("relief_food", &node.relief_food)] {
                for (key, &value) in values { finite_at(value, day, || format!("local.{center}.{kind}.{key}"))?; }
            }
            if let Some(accounts) = &node.class_accounts {
                for (i, account) in accounts.iter().enumerate() {
                    for (field, value) in [("cash", account.cash), ("income", account.income), ("spending", account.spending)] {
                        finite_at(value, day, || format!("local.{center}.class_accounts.{i}.{field}"))?;
                    }
                }
            }
            for (pool, values) in &node.demographic_remainders {
                for (i, &value) in values.iter().enumerate() {
                    finite_at(value, day, || format!("local.{center}.demographic_remainders.{pool}.{i}"))?;
                }
            }
            let national = self.country_for_unit(&node.unit).and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut global).chain(national) {
                target.metrics.nutrition_covered_population += node.residents_served;
                target.nutrition_total += node.nutrition * node.residents_served;
                if node.nutrition < 0.8 { target.metrics.undernourished_population += node.residents_served; }
                target.metrics.famine_deaths_cumulative = target.metrics.famine_deaths_cumulative
                    .checked_add(node.famine_deaths).ok_or_else(|| invalid(format!("day {day}: famine deaths overflow")))?;
            }
        }
        for shipment in world.macro_economy.shipments().iter().chain(world.macro_economy.last_arrivals()) {
            finite_at(shipment.units, day, || format!("shipment.{}.units", shipment.id))?;
        }

        // Administrative IDs cover both modeled and currently unmodeled districts.
        // The stored state is authoritative; a zero is not substituted for an absent row.
        for (&id, region) in &world.administrative_opening.market_regions {
            if region.level != 2 { continue; }
            let Some(state) = world.administration().get(id) else { continue };
            let country = state.legal_polity_id.as_deref().and_then(|p| p.strip_prefix("state:"));
            let national = country.and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut global).chain(national) {
                target.metrics.district_count += 1;
                target.unrest_total += u64::from(state.unrest_bp);
                target.metrics.unrest_peak_bp = Some(target.metrics.unrest_peak_bp.unwrap_or(0).max(state.unrest_bp));
            }
        }

        let governments: Vec<_> = world.government_roster().map(|g| g.identity.id.as_str()).collect();
        for government in world.ledger.treasuries() {
            let balance = world.ledger.default_account(government)
                .ok_or_else(|| invalid(format!("day {day}: treasury has no account: {government}")))?;
            let country = government_polity(world, government);
            let national = country.and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut global).chain(national) {
                target.metrics.treasury_accounts += 1;
                let sum = target.metrics.treasury_cash_centimes.get_or_insert(0);
                *sum = sum.checked_add(i128::from(balance.cash)).ok_or_else(|| invalid(format!("day {day}: treasury sum overflow")))?;
            }
        }
        for (i, &government) in governments.iter().enumerate() {
            let mut debt = 0i128;
            for bond in world.government_bonds(government) {
                let paid = world.bond_payments(&bond.id).ok_or_else(|| invalid(format!(
                    "day {day}: missing payment state for government bond {}", bond.id)))?;
                debt += i128::from(bond.principal) - i128::from(paid.principal);
            }
            for event in world.diplomatic_events().iter().filter(|event| event.order.issuer == government) {
                if let DiplomaticAction::MakePeaceWithReparations { terms, .. } = &event.order.decision {
                    let paid = world.reparation_payments(&event.order.id).ok_or_else(|| invalid(format!(
                        "day {day}: missing reparation payment state {}", event.order.id)))?;
                    debt += i128::from(terms.installment) * i128::from(terms.periods) - i128::from(paid);
                }
            }
            let national = government_polity(world, government).and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut global).chain(national) {
                target.metrics.government_debt_centimes = target.metrics.government_debt_centimes
                    .checked_add(debt).ok_or_else(|| invalid(format!("day {day}: government debt sum overflow")))?;
            }
            for &other in &governments[i + 1..] {
                if world.bilateral_relation(government, other).is_some_and(|r| r.conflict == Conflict::War) {
                    global.metrics.active_wars += 1;
                    let a = government_polity(world, government);
                    let b = government_polity(world, other);
                    if let Some(target) = a.and_then(|c| countries.get_mut(c)) { target.metrics.active_wars += 1; }
                    if a != b {
                        if let Some(target) = b.and_then(|c| countries.get_mut(c)) { target.metrics.active_wars += 1; }
                    }
                }
            }
        }

        self.enterprises(world, day, &mut global, &mut countries);
        for crisis in world.active_dynamic_crises() {
            let government = crisis.response_government.as_deref().unwrap_or(&crisis.signal.government);
            let national = government_polity(world, government).and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut global).chain(national) {
                target.metrics.active_dynamic_crises += 1;
                if crisis.signal.kind == super::dynamic_crises::CrisisKind::Famine {
                    target.metrics.active_famine_crises += 1;
                }
            }
        }
        let (cash, budget) = world.ledger.cash_conservation();
        let now = world.clock.current_date();
        Ok(BaselineSample {
            day, date: format!("{:04}-{:02}-{:02}", now.year, now.month, now.day),
            global: global.finish(day, "global")?,
            countries: countries.into_iter().map(|(key, row)| {
                let metrics = row.finish(day, &key)?;
                Ok((key, metrics))
            })
                .collect::<io::Result<_>>()?,
            integrity: IntegrityMetrics { ledger_cash_centimes: cash, ledger_budget_centimes: budget,
                ledger_difference_centimes: cash - budget },
        })
    }

    fn country_for_unit(&self, unit: &str) -> Option<&str> {
        self.population_units.iter().find(|(_, value)| value.as_str() == unit).map(|(key, _)| key.as_str())
    }

    fn enterprises(&self, world: &InitialWorld, day: i64, global: &mut Accumulator,
        countries: &mut BTreeMap<String, Accumulator>) {
        // Deduplicate by the actual firm, not by membership or acquired ownership.
        let mut firms: BTreeMap<String, (String, bool)> = world.organizations()
            .filter(|org| org.kind == OrganizationKind::Enterprise)
            .filter_map(|org| Some((org.firm.clone()?, (org.unit.clone(), false)))).collect();
        for (plant, _) in world.industrial_plants() {
            let unit = world.sources.polity_population_bindings.get(&plant.polity).unwrap_or(&plant.polity);
            firms.insert(plant.firm(), (unit.clone(), true));
        }
        let financed: BTreeMap<_, _> = world.private_credit().sites().map(|site| (site.firm.as_str(), site)).collect();
        for (firm, (unit, industrial)) in firms {
            let status = financed.get(firm.as_str()).map(|site| site.status);
            let bankrupt = status.is_some_and(|state| matches!(state,
                EnterpriseStatus::Administration | EnterpriseStatus::Liquidating | EnterpriseStatus::Closed));
            let stopped = world.enterprises.stopped.contains(&firm) || world.enterprises.construction.removed(&firm);
            let batches = world.enterprises.industry_daily_batches.get(&firm).copied().unwrap_or(0);
            let national = self.country_for_unit(&unit).and_then(|c| countries.get_mut(c));
            for target in std::iter::once(&mut *global).chain(national) {
                let count = &mut target.metrics.enterprises;
                count.total += 1;
                if bankrupt { count.bankrupt += 1; }
                else if stopped || (industrial && day > 0 && batches == 0) { count.stopped += 1; }
                else if industrial && day > 0 && batches > 0 { count.operating += 1; }
                else { count.unobserved += 1; }
            }
        }
    }
}

fn government_polity<'a>(world: &'a InitialWorld, government: &str) -> Option<&'a str> {
    let mut organization = world.political_organization(government)?;
    // A new government/warlord inherits its founder's country attribution.
    // Follow the recorded predecessor, never guess from an organization name.
    for _ in 0..world.government_roster().count() + 1 {
        if let Some(polity) = organization.opening_polity_id.as_deref() {
            return polity.strip_prefix("state:");
        }
        organization = world.political_organization(organization.predecessor.as_deref()?)?;
    }
    None
}

fn price_group(good: &str) -> Option<usize> {
    match good {
        "wheat" | "rye" | "maize" | "rice" | "potatoes" | "pulses" | "flour" | "bread" => Some(0),
        "coal" => Some(1),
        "iron_ore" | "pig_iron" | "steel" => Some(2),
        "cotton_cloth" | "wool_cloth" => Some(3),
        _ => None,
    }
}

fn finite(value: f64, day: i64, path: &str) -> io::Result<()> {
    if value.is_finite() { Ok(()) }
    else { Err(invalid(format!("day {day}: non-finite numeric field {path}: {value}"))) }
}

fn finite_at(value: f64, day: i64, path: impl FnOnce() -> String) -> io::Result<()> {
    // Healthy daily scans allocate no path strings for individual numeric fields.
    if value.is_finite() { Ok(()) } else { finite(value, day, &path()) }
}

fn ratio(numerator: f64, denominator: f64, scale: f64, day: i64, path: &str) -> io::Result<Option<f64>> {
    finite(numerator, day, path)?;
    finite(denominator, day, path)?;
    if denominator <= 0. { return Ok(None); }
    let value = numerator / denominator * scale;
    finite(value, day, path)?;
    Ok(Some(value))
}

fn check_commodity(row: &CommodityState, day: i64, path: impl Fn() -> String) -> io::Result<()> {
    for (field, value) in [("inventory", row.inventory), ("demanded", row.demanded),
        ("produced", row.produced), ("consumed", row.consumed), ("unmet", row.unmet),
        ("imports", row.imports), ("exports", row.exports)] {
        finite_at(value, day, || format!("{}.{field}", path()))?;
        if value < -0.000001 {
            return Err(invalid(format!("day {day}: negative commodity field {}.{field}: {value}", path())));
        }
    }
    if row.price_centimes < 1 {
        return Err(invalid(format!("day {day}: nonpositive commodity price {}.price_centimes", path())));
    }
    Ok(())
}

/// Stored in the JSON so subsequent tuning uses the same interpretation.
pub fn metric_definitions() -> serde_json::Value {
    serde_json::json!({
        "currency": "formal simulation minor units, field suffix centimes; not historical FX or GDP",
        "output": "Gross daily national CommodityState.produced × price; includes intermediate goods and named plants once. Constant prices are frozen on day zero. Day zero has no production settlement; compare output to day one.",
        "prices": "Day-zero=100 arithmetic mean of equally weighted commodity price relatives (current/opening), using consolidated national prices. Global index additionally uses frozen day-zero national populations. This observation basket does not modify household demand or gameplay. Staples=wheat/rye/maize/rice/potatoes/pulses/flour/bread; coal=coal; iron_steel=iron_ore/pig_iron/steel; textiles=cotton_cloth/wool_cloth.",
        "country_scope": "Population/markets use existing polity_population_bindings. District unrest uses legal polity, not occupying controller. Government accounts/crises/war participants use recorded opening polity/predecessor lineage. Colonies are not silently included in a country's domestic series.",
        "population": "Global population uses Population.global_total(), including standalone populations. National populations use the bound statistical unit. Nutrition covers residents_served by actual local markets; uncovered population is not assigned a nutrition score. Global output and prices cover modeled markets only.",
        "treasury": "Sum of existing public_treasury accounts only; no account is null rather than fabricated zero. Government debt is unpaid bond principal plus unpaid contractual war reparations; future interest is excluded.",
        "enterprises": "Unique registered enterprise firms plus industrial plants. Operating=positive actual latest daily plant batches; stopped=explicit shutdown/removed plant or zero daily plant batches. Bankrupt=Administration/Liquidating/Closed credit status; Acquired is not bankruptcy. Firms without daily production observability are unobserved. Operating rate denominator=operating+stopped+bankrupt; day zero=null.",
        "nutrition": "Local-market nutrition weighted by residents_served, on the 0..10000 scale; coverage is explicit. Undernourished_population is catchment exposure where nutrition<0.8, not an individual famine count. Famine deaths are cumulative modeled monthly famine mortality; famine crises count active Famine occurrences separately.",
        "unrest": "Unweighted mean and maximum stored AdminState.unrest_bp across present registered level-2 administrative districts; parent levels and missing districts excluded with district_count exposed.",
        "wars": "Unique unordered active bilateral government pairs; national counts are participation counts and must not be summed to obtain the global count.",
        "ledger": "Daily sum of formal-denomination account balances minus Ledger budget, in i128. Statistical market working capital is outside this ledger and is not falsely included in its conservation identity.",
        "numeric_integrity": "Every sampled local/national commodity and local cash, nutrition, class-account and demographic float is checked before JSON serialization. A non-finite field returns its exact day/path; negative commodity quantity or invalid ratio aborts the observer. Release overflow checks are enabled by the CI command. No numerical repair occurs."
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_index_and_missing_coverage_are_distinct() {
        assert_eq!(ratio(18., 12., 100., 1, "price").unwrap(), Some(150.));
        assert_eq!(ratio(0., 0., 100., 0, "missing").unwrap(), None);
        let opening = Accumulator::default().finish(0, "test").unwrap();
        assert_eq!(opening.enterprises.operating_rate, None);
        assert_eq!(opening.treasury_cash_centimes, None);
        assert_eq!(opening.nutrition_mean_bp, None);
    }

    #[test]
    fn nonfinite_and_overflowing_float_are_rejected_with_day_and_path() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let error = finite(value, 37, "local.berlin.coal.inventory").unwrap_err().to_string();
            assert!(error.contains("day 37"));
            assert!(error.contains("local.berlin.coal.inventory"));
        }
        assert!(ratio(f64::MAX, 0.5, 100., 37, "price").is_err());
    }
}
