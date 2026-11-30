//! Pure backend execution of the same formal world used by the graphical host.
//! Measurements read authoritative state. They do not replenish, cap, skip or
//! otherwise repair any subsystem. Prices use fixed opening population weights.
use super::{invalid, InitialWorld, WorldBootstrap};
use super::finance::private_credit::EnterpriseStatus;
use crate::formal_clock::{ClockSnapshot, GameClock, MINUTES_PER_DAY};
use crate::land_battle::LandBattleControls;
use serde::Serialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, fs::File, io::{self, BufWriter, Write}, path::Path, time::Instant};

pub const MAJOR_POWERS: [(&str, &str); 7] = [
    ("gbr", "british_isles_1900"), ("fra", "country_fra"), ("deu", "german_empire"),
    ("rus", "russian_empire"), ("qing", "qing_empire"), ("jpn", "empire_of_japan"),
    ("usa", "united_states_1900"),
];
const GOODS: [(&str, &str); 4] = [("grain", "wheat"), ("coal", "coal"), ("iron", "iron_ore"), ("cloth", "cotton_cloth")];
const CONTINENTS: [&str; 6] = ["africa", "asia", "europe", "north_america", "south_america", "oceania"];

pub type Snapshot = BTreeMap<String, Value>;

pub fn days_in_years(years: u32) -> io::Result<u32> {
    if years == 0 || years > 100 { return Err(invalid("--years must be in 1..=100")); }
    Ok((1900..1900 + years).map(|year| 365 + crate::calendar::month_length(year as i32, 2) - 28).sum())
}

impl InitialWorld {
    /// Seed both existing stochastic streams. The original main uses zero.
    /// Restrict this to opening so already-recorded draws remain valid on restore.
    pub fn set_opening_seed(&mut self, seed: u64) -> io::Result<()> {
        if self.clock != GameClock::default() || !self.character_actions.records.is_empty() {
            return Err(invalid("world seed must be selected before advancing or recording actions"));
        }
        crate::formal_character::set_opening_seed(&self.player, &self.identities, &mut self.character, seed)
            .map_err(io::Error::other)?;
        self.character_actions.world_seed = seed;
        Ok(())
    }

    /// Run exactly through the next midnight, including real fixed-step battles.
    /// No window, terrain renderer, alternate battle result or skipped domain.
    pub fn advance_headless_day(&mut self) -> io::Result<()> {
        let minute = (self.clock.current_day() + 1).checked_mul(MINUTES_PER_DAY)
            .ok_or_else(|| invalid("headless clock overflow"))?;
        let target = GameClock::restore(ClockSnapshot { total_minutes: minute, minute_remainder: 0, subminute_millis: 0 })?;
        let managed = BTreeMap::new();
        while self.clock != target {
            let previous = self.clock;
            self.start_pending_army_battle()?;
            if self.land_battle_in_progress() {
                let steps = u64::try_from(target.fixed_steps_since(self.clock))
                    .map_err(|_| invalid("headless simulation overran midnight"))?.min(1_200);
                self.advance_active_land_battle(steps, None, LandBattleControls::default())?;
            } else {
                self.advance_migrated_domains_to(target, &managed)?;
            }
            if self.clock == previous { return Err(invalid("headless simulation did not advance")); }
        }
        Ok(())
    }
}

pub struct Measurements {
    weights: BTreeMap<String, u64>,
    opening_populations: BTreeMap<String, u64>,
    initial_prices: BTreeMap<String, f64>,
    continents: BTreeMap<String, String>,
    initial_cash_total: f64,
    pub initial: Snapshot,
}

fn number(row: &mut Snapshot, key: impl Into<String>, value: impl Into<Value>) { row.insert(key.into(), value.into()); }
fn fraction_percent(numerator: f64, denominator: f64) -> f64 { if denominator > 0. { 100. * numerator / denominator } else { 0. } }

/// Regional labels follow the repository's existing political statistical units
/// and COW/GW catalogue codes. Cross-continent empires remain in their catalogue
/// region; no invented subdivision of their population is performed.
pub(super) fn continent_codes(world: &InitialWorld) -> io::Result<BTreeMap<String, String>> {
    let source: Value = serde_json::from_slice(include_bytes!("../../../../data/world_map/historical/political_units_1900.json"))?;
    let mut result = BTreeMap::new();
    for row in source["units"].as_array().ok_or_else(|| invalid("political unit catalogue missing"))? {
        let (Some(id), Some(code)) = (row["id"].as_str(), row["gwcode"].as_u64()) else { continue };
        let code = if code >= 1_000 { code / 10 } else { code };
        let region = match code { 1..=99 => "north_america", 100..=199 => "south_america", 200..=399 => "europe",
            400..=629 => "africa", 630..=899 => "asia", 900..=999 => "oceania", _ => continue };
        result.insert(id.to_owned(), region.to_owned());
    }
    for (polity, unit) in world.sources.polity_population_bindings() {
        if !result.contains_key(unit) {
            if let Some(region) = result.get(polity).cloned() { result.insert(unit.clone(), region); }
        }
    }
    // Population aliases absent from the political GIS are explicit statistical roots.
    for (id, region) in [("british_isles_1900", "europe"), ("austria_hungary", "europe"),
        ("australia_colonies_1900", "oceania"), ("colony_of_newfoundland", "north_america"),
        ("iceland_under_denmark", "europe"), ("taiwan_under_japan", "asia")] {
        result.insert(id.into(), region.into());
    }
    // Prefer the existing population catalogue's regional attribution. Its
    // "America" is split by the GW identity above; Egypt and Hawaii therefore
    // retain Africa/Oceania despite political code ranges.
    let coverage: Value = serde_json::from_reader(File::open(
        crate::formal_population::default_data_directory()?.join("historical_population_1900/structure_coverage_1900.json"))?)?;
    if let Some(roots) = coverage["opening_roots"].as_object() {
        for (unit, row) in roots {
            let Some(regions) = row["research_regions"].as_array().filter(|r| r.len() == 1) else { continue };
            let region = match regions[0].as_str() {
                Some("Africa") => "africa", Some("Asia") => "asia", Some("Europe") => "europe",
                Some("Oceania") => "oceania", _ => continue,
            };
            result.insert(unit.clone(), region.into());
        }
    }
    Ok(result)
}

impl Measurements {
    pub fn new(world: &InitialWorld) -> io::Result<Self> {
        let weights = world.population.totals().clone();
        let opening_populations = world.population.totals().iter().chain(world.population.standalone_totals())
            .map(|(unit, count)| (unit.clone(), *count)).collect();
        let mut result = Self { weights, opening_populations, initial_prices: BTreeMap::new(), continents: continent_codes(world)?,
            initial_cash_total: consolidated_cash(world)?, initial: BTreeMap::new() };
        for (label, good) in GOODS { result.initial_prices.insert(label.into(), result.weighted_price(world, good)); }
        result.initial = result.sample(world)?;
        Ok(result)
    }

    fn weighted_price(&self, world: &InitialWorld, good: &str) -> f64 {
        let (total, weights) = world.macro_economy.markets().iter().filter_map(|(unit, market)| {
            Some((market.commodities.get(good)?.price_centimes as f64, *self.weights.get(unit)? as f64))
        }).fold((0., 0.), |(total, weights), (price, weight)| (total + price * weight, weights + weight));
        if weights > 0. { total / weights } else { 0. }
    }

    fn continent<'a>(&'a self, unit: &str) -> Option<&'a str> {
        self.continents.get(unit.strip_prefix("opening_avatar:").unwrap_or(unit)).map(String::as_str)
    }

    /// Endpoint diagnostics include every nonoverlapping statistical root, even
    /// when it has no national market. Missing economic coverage stays explicit.
    fn population_unit_endpoints(&self, world: &InitialWorld) -> BTreeMap<String, Value> {
        let units: BTreeSet<_> = self.opening_populations.keys()
            .chain(world.population.totals().keys()).chain(world.population.standalone_totals().keys())
            .cloned().collect();
        units.into_iter().map(|unit| {
            let population = world.population.population_total(&unit).unwrap_or(0);
            let mapped: u64 = world.administrative_market_book.as_ref().into_iter()
                .flat_map(|book| book.pool_markets.keys())
                .filter(|pool| world.population.pool_in_scope(pool, &unit))
                .filter_map(|pool| world.population.resident_pool(pool)).sum();
            let (markets, served, nutrition, worked) = world.macro_economy.local.values()
                .filter(|local| local.unit == unit)
                .fold((0_usize, 0_f64, 0_f64, 0_f64), |(markets, served, nutrition, worked), local|
                    (markets + 1, served + local.residents_served,
                     nutrition + local.nutrition * local.residents_served, worked + local.worked_hours));
            let locals: Vec<_> = world.macro_economy.local.values().filter(|local| local.unit == unit).collect();
            let national = world.macro_economy.markets().get(&unit);
            let civilian_hours: f64 = world.administrative_market_book.as_ref().into_iter()
                .flat_map(|book| book.nodes.values()).filter(|node| node.unit == unit)
                .map(|node| node.population.annual_civilian_labor_hours as f64 / 365.).sum();
            let local_markets: Vec<_> = world.macro_economy.local.iter().filter(|(_, local)| local.unit == unit)
                .map(|(center, local)| {
                    let node = world.administrative_market_book.as_ref().and_then(|book| book.nodes.get(center));
                    let resource = node.map(|node| node.resources.headless_resource_totals());
                    let [stock_cost, transit_cost, receipt_cost, realized_cost, legacy_cost, written_off_cost, cost_assets]
                        = local.production_cost_totals();
                    json!({
                        "center": center, "residents": local.residents_served,
                        "annual_civilian_labor_hours": node.map(|node| node.population.annual_civilian_labor_hours),
                        "resource_slot_count": resource.map(|(count, _)| count),
                        "resource_land_weight": resource.map(|(_, land)| land),
                        "producer_cash": local.producer_cash, "household_cash": local.household_cash,
                        "unrecovered_production_cost": local.unrecovered_production_cost,
                        "production_costs": {"stock": stock_cost, "in_transit": transit_cost,
                            "receivables": receipt_cost, "realized": realized_cost,
                            "legacy_unallocated": legacy_cost, "written_off": written_off_cost,
                            "assets": cost_assets},
                        "transport_income_pending": local.transport_income_pending,
                        "receipts_due": local.receipts_due, "nutrition_percent": 100. * local.nutrition,
                        "worked_hours": local.worked_hours, "sales": local.sales, "income": local.income,
                        "class_accounts": local.class_accounts,
                        "input_orders": local.input_orders,
                        "export_bids": local.export_bids,
                        // The paid investment forecast is consumed during the
                        // local settlement, not retained as outstanding demand.
                        "paid_orders": Value::Null,
                        "goods": local.goods.iter().filter(|(good, _)| [
                            "wheat", "rice", "potatoes", "pulses", "coal", "timber", "clothing",
                            "raw_cotton", "cotton_cloth", "iron_ore", "pig_iron", "steel", "machinery",
                            "bread", "flour", "maize", "rye", "vegetable_oil",
                            "paper", "paper_pulp", "industrial_chemicals", "coke", "limestone",
                        ].contains(&good.as_str())).collect::<BTreeMap<_, _>>(),
                    })
                }).collect();
            let endpoint = json!({
                "opening_population": self.opening_populations.get(&unit).copied().unwrap_or(0),
                "final_population": population,
                "final_nutrition_percent": (served > 0.).then(|| fraction_percent(nutrition, served)),
                "final_worked_hours": (markets > 0).then_some(worked),
                "final_civilian_labor_hours_daily": (markets > 0).then_some(civilian_hours),
                "final_producer_cash": (markets > 0).then(|| locals.iter().map(|local| local.producer_cash).sum::<f64>()),
                "final_household_cash": (markets > 0).then(|| locals.iter().map(|local| local.household_cash).sum::<f64>()),
                "final_unrecovered_production_cost": (markets > 0).then(|| locals.iter()
                    .map(|local| local.unrecovered_production_cost).sum::<f64>()),
                "final_transport_income_pending": (markets > 0).then(|| locals.iter().map(|local| i128::from(local.transport_income_pending)).sum::<i128>()),
                "final_receipts_due": (markets > 0).then(|| locals.iter().map(|local| i128::from(local.receipts_due)).sum::<i128>() as f64),
                "final_gold_reserve": national.map(|market| market.gold_reserve_units),
                "final_sales": (markets > 0).then(|| locals.iter().map(|local| local.sales).sum::<f64>()),
                "final_income": (markets > 0).then(|| locals.iter().map(|local| local.income).sum::<f64>()),
                "final_goods": national.map(|market| &market.commodities),
                "final_local_markets": (markets > 0).then_some(local_markets),
                "final_population_economically_served": served,
                "final_population_mapped_to_markets": mapped,
                "final_population_market_coverage_percent": (population > 0).then(|| fraction_percent(mapped as f64, population as f64)),
            });
            (unit, endpoint)
        }).collect()
    }

    pub fn sample(&self, world: &InitialWorld) -> io::Result<Snapshot> {
        let mut row = Snapshot::new();
        let day = world.clock.current_day();
        let date = world.clock.current_date();
        number(&mut row, "day", day);
        number(&mut row, "date", format!("{:04}-{:02}-{:02}", date.year, date.month, date.day));
        number(&mut row, "population_world", world.population.global_total());
        let mut regions = BTreeMap::<&str, u64>::new();
        for (unit, &count) in world.population.totals().iter().chain(world.population.standalone_totals()) {
            *regions.entry(self.continent(unit).unwrap_or("unassigned")).or_default() += count;
        }
        for region in CONTINENTS.into_iter().chain(["unassigned"]) {
            number(&mut row, format!("population_{region}"), regions.get(region).copied().unwrap_or(0));
        }
        for (label, unit) in MAJOR_POWERS {
            number(&mut row, format!("population_{label}"), world.population.population_total(unit).unwrap_or(0));
        }
        for (label, good) in GOODS {
            let initial = self.initial_prices[label];
            if initial <= 0. { return Err(invalid(format!("missing opening price for {good}"))); }
            number(&mut row, format!("price_index_{label}"), 100. * self.weighted_price(world, good) / initial);
            let prices = world.macro_economy.local.values().filter_map(|m| m.goods.get(good)).map(|g| g.price_centimes);
            number(&mut row, format!("price_min_{label}"), prices.clone().min().unwrap_or(0));
            number(&mut row, format!("price_max_{label}"), prices.max().unwrap_or(0));
        }
        let governments: Vec<_> = world.government_roster().filter(|o| world.political_successor(&o.identity.id).is_none()).collect();
        let mut cash_total = 0_i128;
        let mut debt_total = 0_i128;
        let mut zero_cash = 0;
        let mut defaulted = 0;
        let mut majors = BTreeMap::<String, (i128, i128)>::new();
        let mut exhaustion = 0_u64;
        let (mut sovereigns, mut sovereign_zero, mut sovereign_default) = (0_usize, 0_usize, 0_usize);
        for government in &governments {
            let id = &government.identity.id;
            let cash = i128::from(world.ledger.default_account(id).map_or(0, |b| b.cash));
            let (debt, default) = world.government_debt_metrics(id);
            cash_total += cash; debt_total += debt; zero_cash += usize::from(cash == 0); defaulted += usize::from(default);
            exhaustion += u64::from(world.war_exhaustion(id).map_or(0, |w| w.war_exhaustion));
            if let Some(polity) = government.opening_polity_id.as_deref().map(|id| id.strip_prefix("state:").unwrap_or(id)) {
                if world.sources.polities().get(polity).is_some_and(|p| matches!(p.relationship.as_str(), "independent_state" | "belligerent_state")) {
                    sovereigns += 1; sovereign_zero += usize::from(cash == 0); sovereign_default += usize::from(default);
                }
                let unit = world.sources.polity_population_bindings().get(polity).map(String::as_str).unwrap_or(polity);
                let current = majors.entry(unit.to_owned()).or_default(); current.0 += cash; current.1 += debt;
            }
        }
        number(&mut row, "government_count", governments.len());
        number(&mut row, "sovereign_government_count", sovereigns);
        number(&mut row, "sovereign_zero_cash_share", fraction_percent(sovereign_zero as f64, sovereigns as f64));
        number(&mut row, "sovereign_default_count", sovereign_default);
        number(&mut row, "government_zero_cash_share", fraction_percent(zero_cash as f64, governments.len() as f64));
        number(&mut row, "government_default_count", defaulted);
        number(&mut row, "treasury_cash_world", cash_total as f64);
        number(&mut row, "government_debt_world", debt_total as f64);
        number(&mut row, "war_exhaustion_mean", exhaustion as f64 / governments.len().max(1) as f64 / 100.);
        for (label, unit) in MAJOR_POWERS {
            let (cash, debt) = majors.get(unit).copied().unwrap_or_default();
            number(&mut row, format!("treasury_cash_{label}"), cash as f64);
            number(&mut row, format!("government_debt_{label}"), debt as f64);
            number(&mut row, format!("debt_ratio_{label}"), fraction_percent(debt as f64, (cash + debt) as f64));
        }
        let plants: Vec<_> = world.industrial_plants().collect();
        let credit = world.private_credit();
        let mut capacity = 0_i64;
        let mut alive = 0;
        let mut active = 0;
        let (mut administration, mut liquidating, mut closed) = (0_usize, 0_usize, 0_usize);
        for (plant, _) in &plants {
            let organization = plant.organization();
            let state = credit.sites.get(&organization);
            if let Some(site) = state {
                match site.status {
                    EnterpriseStatus::Administration => administration += 1,
                    EnterpriseStatus::Liquidating => liquidating += 1,
                    EnterpriseStatus::Closed => closed += 1,
                    EnterpriseStatus::Operating | EnterpriseStatus::Acquired => {},
                }
            }
            if state.is_none_or(|s| matches!(s.status, EnterpriseStatus::Operating | EnterpriseStatus::Acquired)) {
                alive += 1;
                capacity += state.map_or(plant.daily_capacity, |s| s.daily_capacity);
            }
            active += usize::from(world.enterprises.industry_daily_batches.get(&plant.firm()).copied().unwrap_or(0) > 0);
        }
        let batches: i64 = world.enterprises.industry_daily_batches.values().sum();
        number(&mut row, "enterprises_total", plants.len());
        number(&mut row, "enterprises_alive", alive);
        number(&mut row, "enterprises_active", active);
        // Compatibility total: reorganization/liquidation are not permanent closure.
        number(&mut row, "enterprises_bankrupt", plants.len() - alive);
        number(&mut row, "enterprises_administration", administration);
        number(&mut row, "enterprises_liquidating", liquidating);
        number(&mut row, "enterprises_closed", closed);
        number(&mut row, "bankruptcy_cases_total", credit.cases.len());
        number(&mut row, "enterprise_utilization", fraction_percent(batches as f64, capacity as f64));
        let loans: i128 = credit.loans.values().filter(|l| !l.closed).map(|l| i128::from(l.remaining_principal)).sum();
        let late: i128 = credit.loans.values().filter(|l| l.overdue(day)).map(|l| i128::from(l.remaining_principal)).sum();
        let mut bank_cash = 0_i128;
        let mut reserves = 0_i128;
        let mut bank_capital = 0_i128;
        let mut bank_deposits = 0_i128;
        let mut negative_capital_banks = 0_usize;
        for bank in credit.banks.values() {
            let balance = world.ledger.default_account(&bank.owner()).ok_or_else(|| invalid("bank has no ledger account"))?;
            bank_cash += i128::from(balance.cash); reserves += i128::from(balance.reserved);
            let capital = i128::from(bank.capital());
            let deposits = i128::from(bank.deposit_total());
            bank_capital += capital; bank_deposits += deposits;
            negative_capital_banks += usize::from(capital < 0);
            let portfolio: i128 = credit.loans.values().filter(|l| l.order.lender == bank.organization && !l.closed)
                .map(|l| i128::from(l.remaining_principal)).sum();
            if bank_cash < 0 || i128::from(balance.cash) + portfolio != capital + deposits {
                return Err(invalid(format!("bank cash + loans != equity + deposits: {}", bank.organization)));
            }
        }
        for loan in credit.loans.values() {
            if i128::from(loan.order.principal) != i128::from(loan.remaining_principal) + i128::from(loan.paid_principal) + i128::from(loan.written_off)
                || loan.remaining_principal < 0 { return Err(invalid("private loan principal conservation failure")); }
        }
        number(&mut row, "private_bank_count", credit.banks.len());
        number(&mut row, "private_loans_total", loans as f64);
        number(&mut row, "private_loan_contracts", credit.loans.len());
        number(&mut row, "private_bank_cash", bank_cash as f64);
        number(&mut row, "private_bank_capital_total", bank_capital as f64);
        number(&mut row, "private_bank_deposits_total", bank_deposits as f64);
        number(&mut row, "private_banks_negative_capital", negative_capital_banks);
        number(&mut row, "private_reserves_total", reserves as f64);
        number(&mut row, "npl_ratio", fraction_percent(late as f64, loans as f64));
        number(&mut row, "credit_production_records", credit.production.len());
        number(&mut row, "credit_flow_records", credit.flows.len());
        // Daily orders are booked at the ending midnight. Include same-day
        // arrivals, which have already left the in-transit container.
        let shipments = world.macro_economy.shipments().iter().chain(world.macro_economy.last_arrivals());
        let dispatched: BTreeSet<_> = shipments.clone().filter(|s| day > 0 && s.dispatch_hour / 24 == day)
            .map(|s| &s.id).collect();
        let intercontinental: BTreeSet<_> = shipments.filter(|s| dispatched.contains(&s.id)
            && self.continent(&s.origin).zip(self.continent(&s.destination)).is_some_and(|(a,b)| a != b))
            .map(|s| &s.id).collect();
        number(&mut row, "trade_batches_daily", dispatched.len());
        number(&mut row, "trade_batches_cross_continent_daily", intercontinental.len());
        number(&mut row, "trade_batches_in_transit", world.macro_economy.shipments().len());
        // Smaller funded lots may raise the count without raising real cargo.
        // Use the same daily dispatch IDs and their catalogue mass; do not sum
        // unlike market units or count one shipment twice during arrival handoff.
        let physical_shipments: BTreeMap<_, _> = world.macro_economy.shipments().iter()
            .chain(world.macro_economy.last_arrivals()).map(|shipment| (&shipment.id, shipment)).collect();
        let (tonnes, cross_continent_tonnes) = physical_shipments.values()
            .filter(|shipment| dispatched.contains(&shipment.id))
            .try_fold((0., 0.), |(total, cross), shipment| {
                let mass = world.macro_economy.freight_tonnes(&shipment.commodity, shipment.units)
                    .filter(|mass| mass.is_finite() && *mass >= 0.)
                    .ok_or_else(|| invalid("dispatched shipment has no valid physical mass"))?;
                Ok::<_, io::Error>((total + mass,
                    cross + if intercontinental.contains(&shipment.id) { mass } else { 0. }))
            })?;
        if !tonnes.is_finite() || !cross_continent_tonnes.is_finite() {
            return Err(invalid("daily physical freight mass exceeds numeric bounds"));
        }
        number(&mut row, "trade_tonnes_daily", tonnes);
        number(&mut row, "trade_tonnes_cross_continent_daily", cross_continent_tonnes);
        let (districts, unrest) = world.administration().states().fold((0_usize, 0_u64), |(count, unrest), district|
            (count + 1, unrest + u64::from(district.unrest_bp)));
        number(&mut row, "admin_count", districts);
        number(&mut row, "turmoil_mean", unrest as f64 / districts.max(1) as f64 / 100.);
        let mapped_population: u64 = world.administrative_market_book.as_ref().into_iter()
            .flat_map(|book| book.pool_markets.keys()).filter_map(|pool| world.population.resident_pool(pool)).sum();
        number(&mut row, "population_mapped_to_markets", mapped_population);
        number(&mut row, "population_economically_served", world.macro_economy.local.values().map(|m| m.residents_served).sum::<f64>());
        number(&mut row, "population_market_coverage", fraction_percent(mapped_population as f64, world.population.global_total() as f64));
        number(&mut row, "market_count", world.macro_economy.markets().len());
        number(&mut row, "construction_city_plans", world.ai_calendar.sites.slots.len());
        number(&mut row, "construction_bound_places", world.ai_calendar.sites.places.len());
        number(&mut row, "industrial_reserve_slots", world.ai_calendar.sites.slots.values().map(BTreeMap::len).sum::<usize>());
        number(&mut row, "local_market_count", world.macro_economy.local.len());
        number(&mut row, "population_pool_count", world.population.resident_pools().count());
        number(&mut row, "named_person_count", world.identities.len());
        number(&mut row, "crises_active", world.active_dynamic_crises().count());
        number(&mut row, "crisis_history_records", world.dynamic_crisis_log().len());
        let (cash, budget, accounts, transactions) = world.ledger.headless_audit()?;
        number(&mut row, "ledger_cash_total", cash as f64);
        number(&mut row, "ledger_declared_budget", budget as f64);
        let closed_cash = consolidated_cash(world)?;
        number(&mut row, "consolidated_cash_total", closed_cash);
        number(&mut row, "consolidated_cash_delta", closed_cash - self.initial_cash_total);
        number(&mut row, "consolidated_cash_relative_error", (closed_cash - self.initial_cash_total) / self.initial_cash_total.max(1.));
        number(&mut row, "ledger_cash_error", (cash - budget) as f64);
        number(&mut row, "ledger_transactions", transactions);
        number(&mut row, "ledger_accounts", accounts);
        let role_cash = world.ledger.headless_cash_by_role();
        for (label, role) in [("named", "personal_cash"), ("firm", "r1_firm"), ("market_receipts", "market_receipts"),
            ("transport", "transport_receipts"), ("treasury", "public_treasury"), ("bank", "commercial_bank"), ("clearing", "opening_source")] {
            number(&mut row, format!("ledger_cash_{label}"), role_cash.get(role).copied().unwrap_or(0) as f64);
        }
        number(&mut row, "macro_producer_cash", world.macro_economy.local.values().map(|m| m.producer_cash).sum::<f64>());
        number(&mut row, "macro_household_cash", world.macro_economy.local.values().map(|m| m.household_cash).sum::<f64>());
        // Cost assets are noncash. Retain the legacy column name, with its new
        // physical-inventory basis explicitly versioned in metric_notes below.
        number(&mut row, "macro_unrecovered_production_cost", world.macro_economy.local.values()
            .map(|m| m.unrecovered_production_cost).sum::<f64>());
        let mut cost_totals = [0.; 7];
        for local in world.macro_economy.local.values() {
            for (sum, value) in cost_totals.iter_mut().zip(local.production_cost_totals()) { *sum += value; }
        }
        let paid_goods_in_transit = world.macro_economy.shipments().iter()
            .map(|s| i128::from(s.value_centimes)).sum::<i128>() as f64;
        let transit_cost_delta = cost_totals[1] - paid_goods_in_transit;
        if cost_totals.into_iter().any(|n| !n.is_finite() || n < 0.)
            || transit_cost_delta.abs() > paid_goods_in_transit.max(1.) * 1e-9 {
            return Err(invalid("daily cost assets disagree with actual paid consignments"));
        }
        number(&mut row, "macro_cost_in_transit_delta", transit_cost_delta);
        for (label, total) in ["stock", "in_transit", "receivables", "realized", "legacy_unallocated", "written_off"]
            .into_iter().zip(cost_totals) {
            number(&mut row, format!("macro_cost_{label}"), total);
        }
        number(&mut row, "macro_income", world.macro_economy.local.values().map(|m| m.income).sum::<f64>());
        number(&mut row, "macro_sales", world.macro_economy.local.values().map(|m| m.sales).sum::<f64>());
        number(&mut row, "macro_transport_income_pending", world.macro_economy.local.values()
            .map(|m| i128::from(m.transport_income_pending)).sum::<i128>() as f64);
        number(&mut row, "macro_gold_reserve_units", world.macro_economy.markets().values().map(|m| m.gold_reserve_units).sum::<f64>());
        // Receivables are claims on already-booked money, never additional cash.
        number(&mut row, "macro_producer_receipts_due", world.macro_economy.local.values()
            .map(|m| i128::from(m.receipts_due)).sum::<i128>() as f64);
        number(&mut row, "macro_worked_hours", world.macro_economy.local.values().map(|m| m.worked_hours).sum::<f64>());
        let entities = world.population.resident_pools().count() + world.identities.len() + world.macro_economy.local.len()
            + plants.len() + world.armies().len() + world.naval_fleets().len() + credit.banks.len()
            + credit.loans.values().filter(|l| !l.closed).count() + world.transport.reservation_ids().count();
        number(&mut row, "entity_count", entities);
        number(&mut row, "rss_kib", resident_memory_kib());
        let mut famine_deaths = 0_u64;
        let mut nutrition = 0.;
        let mut residents = 0.;
        for local in world.macro_economy.local.values() {
            local.validate_production_costs()
                .map_err(|e| invalid(format!("invalid daily inventory cost state in {}: {e}", local.unit)))?;
            let scalars = [local.producer_cash, local.household_cash, local.residents_served, local.worked_hours,
                local.income, local.sales, local.nutrition, local.satisfaction, local.unrecovered_production_cost];
            if scalars.into_iter().any(|n| !n.is_finite() || n < -1e-6)
                || !(0..=crate::formal_ledger::MAX_AMOUNT).contains(&local.transport_income_pending)
                || local.goods.values().any(|g| [g.inventory, g.demanded, g.produced, g.consumed, g.unmet, g.imports, g.exports]
                    .into_iter().any(|n| !n.is_finite() || n < -1e-6) || g.price_centimes <= 0)
                || local.class_accounts.is_some_and(|accounts| accounts.into_iter().any(|a|
                    [a.cash, a.income, a.spending].into_iter().any(|n| !n.is_finite() || n < -1e-6))) {
                return Err(invalid(format!("nonfinite, negative or zero-price local state: {}", local.unit)));
            }
            famine_deaths += local.famine_deaths;
            nutrition += local.nutrition * local.residents_served;
            residents += local.residents_served;
        }
        number(&mut row, "famine_deaths_total", famine_deaths);
        number(&mut row, "nutrition_mean", fraction_percent(nutrition, residents));
        for market in world.macro_economy.markets().values() {
            if !market.gold_reserve_units.is_finite() || market.gold_reserve_units < 0.
                || market.commodities.values().any(|g| g.price_centimes <= 0
                    || [g.inventory, g.demanded, g.produced, g.consumed, g.unmet, g.imports, g.exports]
                        .into_iter().any(|n| !n.is_finite() || n < -1e-6)) {
                return Err(invalid(format!("nonfinite or negative national market state: {}", market.id)));
            }
        }
        if world.macro_economy.shipments().iter().any(|s| !s.units.is_finite() || s.units <= 0. || s.value_centimes < 0) {
            return Err(invalid("invalid in-transit physical shipment"));
        }
        if row.values().any(|v| v.is_null() || v.is_number() && v.as_f64().is_none_or(|n| !n.is_finite())) {
            return Err(invalid("nonfinite headless measurement"));
        }
        Ok(row)
    }
}

/// The scenario SOURCE is a conversion clearing account, not spendable wealth.
/// A producer redemption moves ledger money there and credits the statistical
/// cashbook. Migration holds remain in their origin household until arrival;
/// receipts_due are claims on money already counted in the formal ledger.
fn consolidated_cash(world: &InitialWorld) -> io::Result<f64> {
    let ledger_cash = world.ledger.headless_audit()?.0;
    let role_cash = world.ledger.headless_cash_by_role();
    let clearing = role_cash.get("opening_source").copied().unwrap_or(0);
    Ok((ledger_cash - clearing) as f64
        + world.macro_economy.local.values().map(|m| m.producer_cash + m.household_cash
            + m.transport_income_pending as f64).sum::<f64>()
        + world.macro_economy.markets().values().map(|m| m.gold_reserve_units).sum::<f64>())
}

/// Read the same opportunity assessment used by the AI; never reimplement its
/// feasibility/profit rules or change operating, credit or purchase decisions.
fn background_planning_diagnostics(world: &mut InitialWorld) -> BTreeMap<String, Value> {
    let managed: BTreeMap<_, _> = world.population.named_counts().iter()
        .filter_map(|(unit, &named)| world.population.totals().contains_key(unit)
            .then_some((unit.clone(), named))).collect();
    let inputs = world.local_economic_inputs(&managed);
    [
        "market:legacy_aggregate:swiss_confederation",
        "market:legacy_aggregate:kingdom_of_romania",
        "market:legacy_aggregate:khedivate_of_egypt",
        "market:legacy_aggregate:qing_empire",
        "market:legacy_aggregate:cshapes_gw_750",
        "market:center:place:riga",
        "market:center:place:london",
        "market:center:place:paris",
        "market:center:place:saint_denis",
        "market:center:place:argentan",
        "market:center:place:arras",
    ].into_iter().filter_map(|center| {
        Some((center.to_owned(), world.macro_economy.headless_background_plan(center, inputs.get(center)?)))
    }).collect()
}

fn industrial_diagnostics(world: &InitialWorld) -> Vec<Value> {
    let cutoff = world.clock.current_day() - super::ai::REVIEW_DAYS + 1;
    world.industrial_plants().map(|(plant, completed)| {
        let firm = plant.firm();
        let organization = plant.organization();
        let signal = world.industrial_opportunity(plant);
        let center = signal.as_ref().map(|signal| signal.center.as_str());
        let site = world.private_credit().sites.get(&organization);
        let financed = site.map(|site| plant.financed(site, completed));
        let effective = financed.as_ref().unwrap_or(plant);
        let operator = site.map_or(organization.as_str(), |site| site.operator.as_str());
        let actual_crew = center.map(|center| world.macro_economy.industrial_crew_per_batch(
            effective, world.catchment_productivity(&plant.polity, center),
            world.dynamic_crises.industry_bonus(operator)));
        let local = center.and_then(|id| world.macro_economy.local.get(id));
        let node = center.and_then(|id| world.administrative_market_book.as_ref()?.nodes.get(id));
        let cash = world.ledger.default_account(&firm);
        let machinery = center.map(|center| match world.macro_economy
            .credit_spot_quote(&plant.polity, center, "machinery", 1000) {
                Ok((unit_price, price)) => json!({"available": true,
                    "unit_price_minor": unit_price, "invoice_minor": price, "error": null}),
                Err(error) => json!({"available": false,
                    "unit_price_minor": null, "invoice_minor": null, "error": error.to_string()}),
            });
        json!({
            "firm": firm, "organization": organization, "unit": plant.polity, "recipe": plant.recipe,
            "center": center,
            "nominal_workers": effective.workers_per_batch,
            "actual_crew": actual_crew,
            "operator": operator,
            "opportunity": signal.as_ref().map(|signal| json!({
                "feasible": signal.feasible, "operating_feasible": signal.can_restart,
                "needs_replenishment": signal.needs_replenishment,
                "gap": signal.gap, "margin": signal.margin,
                "premium": signal.premium, "glut": signal.glut,
                "working_reserve": signal.working_reserve,
            })),
            "stopped": world.enterprises.stopped.contains(&plant.firm()),
            "operating_result_last_28_days": world.ledger.operating_result(&plant.account(), cutoff),
            "firm_cash": cash.as_ref().map(|balance| balance.cash),
            "firm_available_cash": cash.as_ref().map(|balance| balance.available),
            "machinery_1000_milli_quote": machinery,
            "daily_batches": world.enterprises.industry_daily_batches.get(&plant.firm()).copied().unwrap_or(0),
            "center_residents": local.map(|local| local.residents_served),
            "center_worked_hours": local.map(|local| local.worked_hours),
            "center_annual_civilian_labor_hours": node.map(|node| node.population.annual_civilian_labor_hours),
        })
    }).collect()
}

fn memory_and_transport_diagnostics(world: &InitialWorld) -> Value {
    let (population_capacity, population_event_bytes, population_string_bytes) = world.population.headless_history_storage();
    let mut held = 0_usize;
    let mut moving = 0_usize;
    let mut scheduled = 0_usize;
    let mut completed = 0_usize;
    let mut remaining = Vec::new();
    let mut queued = Vec::new();
    let now = world.clock.snapshot().total_minutes;
    for shipment in world.macro_economy.shipments() {
        let Some(carriage) = &shipment.carriage else { continue };
        let id = carriage.reservation;
        if world.transport.held(id).is_some() { held += 1; }
        else if world.transport.moving(id) { moving += 1; }
        else if world.transport.completed(id).is_some() { completed += 1; }
        else if world.transport.plan(id).is_some() { scheduled += 1; }
        if let Some(plan) = world.transport.plan(id) {
            remaining.push((plan.arrival_minute() - now).max(0) as f64 / MINUTES_PER_DAY as f64);
            queued.push((plan.arrival_minute() - plan.departure_minute()
                - plan.route().travel_minutes as i64).max(0) as f64 / MINUTES_PER_DAY as f64);
        }
    }
    remaining.sort_by(f64::total_cmp);
    queued.sort_by(f64::total_cmp);
    let percentile = |rows: &[f64], percent: usize| rows.get((rows.len() * percent / 100)
        .min(rows.len().saturating_sub(1))).copied();
    json!({
        "ledger_journal_owned_payload_bytes": world.ledger.headless_journal_payload_bytes(),
        "population_history_records": world.population.journal_revision(),
        "population_history_vector_capacity": population_capacity,
        "population_history_event_size_bytes": population_event_bytes,
        "population_history_string_bytes": population_string_bytes,
        "population_history_owned_payload_bytes": population_capacity * population_event_bytes + population_string_bytes,
        "trade_held": held, "trade_moving": moving, "trade_scheduled": scheduled,
        "trade_completed_pending_delivery": completed,
        "trade_remaining_days_median": percentile(&remaining, 50),
        "trade_remaining_days_p95": percentile(&remaining, 95),
        "trade_remaining_days_max": remaining.last(),
        "trade_booked_queue_days_median": percentile(&queued, 50),
        "trade_booked_queue_days_p95": percentile(&queued, 95),
        "trade_booked_queue_days_max": queued.last(),
        "notes": "Journal bytes count owned receipt storage and string buffers; population bytes count the event vector capacity plus string buffers. Both exclude allocator metadata and derived indexes; neither is total RSS. Shipment horizons use current booked plans and may change after disruption; queue days exclude nominal physical travel. No records are deleted."
    })
}

/// Reconcile the shared transport cash account with original paid contracts.
/// Read the immutable receipt journal only once at the endpoint. An unfinished
/// leg keeps its entire original fare, including a moving leg held by blockade.
fn transport_accounting_diagnostics(world: &InitialWorld) -> Value {
    use crate::formal_ledger::TRANSPORT_ACCOUNT;
    use crate::transport::operations::Traffic;
    let mut incoming_by_kind = BTreeMap::<&str, i128>::new();
    let mut outgoing_by_kind = BTreeMap::<&str, i128>::new();
    let mut trade_fares = 0_i128;
    let mut trade_refunds = 0_i128;
    let mut trade_service_income = 0_i128;
    let mut other_incoming = 0_i128;
    let mut other_outgoing = 0_i128;
    let mut receipt_count = 0_usize;
    let mut errors = Vec::new();
    let source = world.ledger.default_account("scenario:livelihood_r1");
    for receipt in world.ledger.personal_receipts("service:formal_transport") {
        receipt_count += 1;
        let amount = i128::from(receipt.amount);
        if receipt.incoming {
            *incoming_by_kind.entry(receipt.kind).or_default() += amount;
            if receipt.kind == "freight" && receipt.reference.starts_with("formal_shipment:") {
                trade_fares += amount;
            } else {
                other_incoming += amount;
            }
        } else {
            *outgoing_by_kind.entry(receipt.kind).or_default() += amount;
            if receipt.kind == "cargo_refund" && receipt.reference.starts_with("formal_shipment:") {
                trade_refunds += amount;
            } else if receipt.kind == "transport_service_income" {
                // The dedicated earned-trade-service path retains the recipient
                // center as its reference; the original contract is in its ID.
                if !receipt.id.starts_with("earned-carriage:") || !source.as_ref().is_some_and(|source|
                    world.ledger.has_payment(receipt.id, TRANSPORT_ACCOUNT, source.account_id,
                        receipt.amount, receipt.kind, receipt.reference)) {
                    errors.push(format!("unrecognized transport service allocation: {}", receipt.id));
                }
                trade_service_income += amount;
            } else {
                other_outgoing += amount;
            }
        }
    }

    let mut trade_reservations = BTreeSet::new();
    let mut current_trade_contract_fares = 0_i128;
    let mut current_trade_completed_fares = 0_i128;
    let mut refundable_trade_fares = 0_i128;
    let mut held_already_refunded = 0_i128;
    for shipment in world.macro_economy.shipments() {
        let Some(carriage) = &shipment.carriage else { continue };
        let id = carriage.reservation;
        if !trade_reservations.insert(id) {
            errors.push(format!("duplicate trade reservation {id}"));
            continue;
        }
        let Some(plan) = world.transport.plan(id) else {
            errors.push(format!("missing trade reservation {id}"));
            continue;
        };
        let fare = plan.fare_centimes();
        let buyer = world.macro_economy.markets().get(&shipment.destination)
            .map(|market| format!("account:market_receipts:{}", market.id));
        if world.transport.traffic(id) != Some(Traffic::Trade)
            || fare != carriage.fare_centimes || fare < 0 || buyer.is_none()
            || fare > 0 && !buyer.as_ref().is_some_and(|buyer| world.ledger.has_payment(
                &format!("carriage:{id}"), buyer, TRANSPORT_ACCOUNT, fare, "freight", &shipment.id)) {
            errors.push(format!("trade reservation {id} lacks its matching original payment"));
        }
        let completed: i128 = world.transport.completed_trade_legs(id)
            .map(|leg| i128::from(leg.fare_centimes)).sum();
        let unused = i128::from(fare) - completed;
        current_trade_contract_fares += i128::from(fare);
        current_trade_completed_fares += completed;
        if unused < 0 || carriage.held != world.transport.held(id).is_some() {
            errors.push(format!("trade reservation {id} has inconsistent completed/held progress"));
        }
        if carriage.held {
            // Held cargo remains in the shipment list after its unused fare has
            // already been refunded. Its retained Plan is not a second claim.
            if unused > 0 && !buyer.as_ref().is_some_and(|buyer| world.ledger.has_payment(
                &format!("held-refund:{id}"), TRANSPORT_ACCOUNT, buyer,
                unused.try_into().unwrap_or(-1), "cargo_refund", &shipment.id)) {
                errors.push(format!("held trade reservation {id} lacks its recorded unused-fare refund"));
            }
            held_already_refunded += unused;
        } else {
            if world.ledger.payment_minute(&format!("held-refund:{id}")).is_some() {
                errors.push(format!("active trade reservation {id} was already refunded"));
            }
            refundable_trade_fares += unused;
        }
    }
    let mut non_trade_contracts = 0_usize;
    let mut non_trade_full_fare_upper_bound = 0_i128;
    for id in world.transport.reservation_ids() {
        if world.transport.traffic(id) == Some(Traffic::Trade) {
            if !trade_reservations.contains(&id) {
                errors.push(format!("trade reservation {id} has no shipment"));
            }
        } else if let Some(plan) = world.transport.plan(id) {
            non_trade_contracts += 1;
            // Conservative only: this includes every still-retained plan's full
            // original fare, even legacy unpaid or partly completed contracts.
            non_trade_full_fare_upper_bound += i128::from(plan.fare_centimes());
        }
    }
    let balance = world.ledger.default_account("service:formal_transport")
        .map_or(0, |account| i128::from(account.cash));
    let trade_retained_cash = trade_fares - trade_refunds - trade_service_income;
    let other_net_cash = other_incoming - other_outgoing;
    let reconciliation_error = balance - trade_retained_cash - other_net_cash;
    if reconciliation_error != 0 {
        errors.push("transport cash differs from its zero-opening-balance receipt history".to_owned());
    }
    let unallocated_earned = trade_retained_cash - refundable_trade_fares;
    if unallocated_earned < 0 {
        errors.push("trade refundable fare exceeds its retained paid cash".to_owned());
    }
    let verified = errors.is_empty();
    json!({
        "status": if verified { "reconciled" } else { "unverified" },
        "errors": errors,
        "ledger_cash": balance,
        "receipt_count": receipt_count,
        "incoming_by_kind": incoming_by_kind,
        "outgoing_by_kind": outgoing_by_kind,
        "cash_reconciliation_error": reconciliation_error,
        "trade_fares_received_cumulative": trade_fares,
        "trade_unused_fares_refunded_cumulative": trade_refunds,
        "trade_earned_service_allocations_cumulative": trade_service_income,
        "trade_retained_cash": trade_retained_cash,
        "trade_current_contract_fares": current_trade_contract_fares,
        "trade_current_completed_original_leg_fares": current_trade_completed_fares,
        "trade_active_uncompleted_unrefunded_fares": verified.then_some(refundable_trade_fares),
        "trade_held_fares_already_refunded": held_already_refunded,
        "trade_unallocated_earned_cash": verified.then_some(unallocated_earned),
        "non_trade_receipts_cumulative": other_incoming,
        "non_trade_outflows_cumulative": other_outgoing,
        "non_trade_net_cash": other_net_cash,
        "non_trade_retained_contracts": non_trade_contracts,
        "non_trade_full_original_fare_liability_upper_bound": non_trade_full_fare_upper_bound,
        "notes": "Trade is identified by original freight/cargo_refund receipts referencing formal_shipment IDs. The dedicated transport_service_income outflow is checked against TRANSPORT-to-SOURCE payments and keeps the recipient center as reference. Outstanding Trade liability uses original frozen Plan leg fares from current progress to the end, including a moving leg; held fares already refunded are excluded. Unallocated earned Trade cash is cumulative fares minus refunds, outstanding liability and service allocations. Old deleted contracts may leave earned cash without a surviving route attribution; this observation does not distribute it. Non-Trade full-fare liability is only an upper bound and may include unpaid legacy plans; no non-Trade income is released by this measurement."
    })
}

fn resident_memory_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|text| text.lines()
        .find(|line| line.starts_with("VmRSS:"))?.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0)
}

fn write_row(writer: &mut impl Write, columns: &[String], row: &Snapshot) -> io::Result<()> {
    for (i, name) in columns.iter().enumerate() {
        if i > 0 { write!(writer, ",")?; }
        match row.get(name) {
            Some(Value::String(s)) => write!(writer, "{}", s)?,
            Some(value) => write!(writer, "{value}")?,
            None => return Err(invalid(format!("missing CSV metric {name}"))),
        }
    }
    writeln!(writer)
}

#[derive(Default, Serialize)]
struct YearPerformance {
    year: i64, days: usize, mean_ms_per_day: f64, p95_ms_per_day: f64,
    entity_count: u64, ledger_transactions: u64, rss_kib: u64,
    #[serde(skip)] samples: Vec<f64>,
}
impl YearPerformance {
    fn finish(&mut self, row: &Snapshot) {
        self.days = self.samples.len();
        self.mean_ms_per_day = self.samples.iter().sum::<f64>() / self.days.max(1) as f64;
        self.samples.sort_by(f64::total_cmp);
        self.p95_ms_per_day = self.samples.get((self.days * 95 / 100).min(self.days.saturating_sub(1))).copied().unwrap_or(0.);
        self.entity_count = row["entity_count"].as_u64().unwrap();
        self.ledger_transactions = row["ledger_transactions"].as_u64().unwrap();
        self.rss_kib = row["rss_kib"].as_u64().unwrap();
    }
}

/// CSV is streamed daily. A failure preserves every completed day's measurements.
pub fn run(days: u32, seed: u64, output: &Path) -> io::Result<()> {
    let maximum_days = days_in_years(100)?;
    if !(1..=maximum_days).contains(&days) {
        return Err(invalid(format!("--days must be in 1..={maximum_days} (the supported 1900-2000 runner horizon)")));
    }
    if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) { std::fs::create_dir_all(parent)?; }
    let startup = Instant::now();
    let bootstrap = WorldBootstrap::load()?;
    let mut world = bootstrap.create("country_fra")?;
    world.set_opening_seed(seed)?;
    let measurements = Measurements::new(&world)?;
    let startup_ms = startup.elapsed().as_secs_f64() * 1000.;
    let mut writer = BufWriter::new(File::create(output)?);
    let columns: Vec<_> = measurements.initial.keys().cloned().collect();
    writeln!(writer, "{}", columns.join(","))?;
    write_row(&mut writer, &columns, &measurements.initial)?;
    writer.flush()?;
    eprintln!("HEADLESS start=1900-01-01 days={days} seed={seed} startup_ms={startup_ms:.1} markets={} admin={} plants={} banks={}",
        measurements.initial["market_count"], measurements.initial["admin_count"], measurements.initial["enterprises_total"], measurements.initial["private_bank_count"]);
    if measurements.initial["admin_count"] == 0 { eprintln!("COVERAGE WARNING: no administrative map loaded; this run cannot certify district-dependent crises/AI."); }
    if measurements.initial["construction_city_plans"] == 0 { eprintln!("COVERAGE WARNING: no economic city plans loaded; new-factory/expansion AI has no installed reserve slots."); }
    let wall = Instant::now();
    let mut years = Vec::new();
    let mut year = YearPerformance { year: 1900, ..Default::default() };
    let mut row = measurements.initial.clone();
    for day in 1..=days {
        let sim = Instant::now();
        world.advance_headless_day().map_err(|e| io::Error::new(e.kind(), format!("simulation day {day}: {e}")))?;
        year.samples.push(sim.elapsed().as_secs_f64() * 1000.);
        row = measurements.sample(&world).map_err(|e| io::Error::new(e.kind(), format!("invariant day {day}: {e}")))?;
        write_row(&mut writer, &columns, &row)?;
        if day % 14 == 0 {
            writer.flush()?;
            if days <= 365 {
                eprintln!("HEADLESS progress day={day}/{days} date={} wall_s={:.3} rss_mib={:.1}",
                    row["date"], wall.elapsed().as_secs_f64(), row["rss_kib"].as_u64().unwrap_or(0) as f64 / 1024.);
            }
        }
        if world.clock.current_date().year != year.year || day == days {
            year.finish(&row);
            eprintln!("HEADLESS year={} days={} ms/day={:.3} p95={:.3} entities={} rss_mib={:.1} population={} ledger_error={}",
                year.year, year.days, year.mean_ms_per_day, year.p95_ms_per_day, year.entity_count, year.rss_kib as f64 / 1024., row["population_world"], row["ledger_cash_error"]);
            years.push(year);
            year = YearPerformance { year: world.clock.current_date().year, ..Default::default() };
        }
    }
    writer.flush()?;
    let validation = Instant::now();
    let mut validation_errors = Vec::new();
    if let Err(error) = world.macro_economy.validate_native_market_state(world.population.totals(), world.clock) {
        validation_errors.push(format!("native_markets: {error}"));
    }
    if let Err(error) = world.macro_economy.validate_transport(&world.transport, &world.ledger) {
        validation_errors.push(format!("market_transport: {error}"));
    }
    if let Err(error) = world.validate_private_credit() {
        validation_errors.push(format!("private_credit: {error}"));
    }
    if let Err(error) = world.validate_character_actions() {
        validation_errors.push(format!("character_actions: {error}"));
    }
    let validation_ok = validation_errors.is_empty();
    let validation_error = validation_errors.join("; ");
    let validation_ms = validation.elapsed().as_secs_f64() * 1000.;
    let total_sim_ms: f64 = years.iter().map(|y| y.mean_ms_per_day * y.days as f64).sum();
    let perf = output.with_extension("performance.csv");
    let mut performance = BufWriter::new(File::create(&perf)?);
    writeln!(performance, "year,days,mean_ms_per_day,p95_ms_per_day,entity_count,ledger_transactions,rss_kib")?;
    for y in &years { writeln!(performance, "{},{},{:.6},{:.6},{},{},{}", y.year, y.days, y.mean_ms_per_day, y.p95_ms_per_day, y.entity_count, y.ledger_transactions, y.rss_kib)?; }
    performance.flush()?;
    let mut coverage_issues = Vec::new();
    if row["admin_count"] == 0 { coverage_issues.push("No administrative map: district crises, control and dependent AI cannot be certified"); }
    if row["construction_city_plans"] == 0 { coverage_issues.push("No bound city plans: construction AI has no installed industrial sites"); }
    if row["population_unassigned"].as_u64().unwrap_or(0) > 0 { coverage_issues.push("Some population roots have no regional assignment; six-region coverage is partial"); }
    if row["population_market_coverage"].as_f64().unwrap_or(0.) < 99.999 {
        coverage_issues.push("Some resident pools have no macro market; these populations are outside market-driven monthly demography");
    }
    let review_status = if days < 3652 || !coverage_issues.is_empty() { "not_evaluated" } else { "requires_metric_review" };
    let redlines = json!({
        "prices": {"status": review_status, "reason": "Inspect full time series, local min/max and persistent plateaus; no unverified historical band is imposed"},
        "fiscal": {"status": review_status, "reason": "Inspect seven major powers and sovereign cash/default shares throughout the decade"},
        "population": {"status": review_status, "reason": "Inspect global and six-region trajectories, famine mortality and economically covered population"},
        "activity_credit": {"status": review_status, "reason": "Inspect enterprise utilization, actual cross-continent shipments, bank portfolios and NPL"},
        "conservation_performance": {"status": if validation_ok { review_status } else { "failed" },
            "daily_ledger_and_credit_identities": if validation_ok { "passed" } else { "completed_but_terminal_validation_failed" },
            "reason": "Consolidated cash drift, memory growth and yearly timing still require review; successful execution alone is not a numeric health certificate"}
    });
    let population_unit_endpoints = measurements.population_unit_endpoints(&world);
    let background_plan_probes = background_planning_diagnostics(&mut world);
    let mut trade_terminal_diagnostics = json!({
        "boston_coal": super::bulk_trade::headless_trade_probes(&mut world,
            "market:center:place:boston", "coal", 4),
        "brazil_coal": super::bulk_trade::headless_trade_probes(&mut world,
            "market:legacy_aggregate:brazil_1900", "coal", 4),
        "liverpool_raw_cotton": super::bulk_trade::headless_trade_probes(&mut world,
            "market:center:place:liverpool", "raw_cotton", 4),
        "saint_denis_wheat": super::bulk_trade::headless_trade_probes(&mut world,
            "market:center:place:saint_denis", "wheat", 4),
        "usa_domestic_wheat": super::bulk_trade::headless_trade_probes(&mut world,
            "market:legacy_aggregate:united_states_1900", "wheat", 4),
        "swiss_wheat": super::bulk_trade::headless_trade_probes(&mut world,
            "market:legacy_aggregate:swiss_confederation", "wheat", 4),
        "riga_wheat": super::bulk_trade::headless_trade_probes(&mut world,
            "market:center:place:riga", "wheat", 4),
        "london_wheat": super::bulk_trade::headless_trade_probes(&mut world,
            "market:center:place:london", "wheat", 4),
        "romania_wheat": super::bulk_trade::headless_trade_probes(&mut world,
            "market:legacy_aggregate:kingdom_of_romania", "wheat", 4),
    });
    for diagnostic in trade_terminal_diagnostics.as_object_mut().expect("trade diagnostic map").values_mut() {
        let stock_need = diagnostic["target"]["requested_stock_units"].as_f64();
        let inbound = diagnostic["fulfillable_inbound_units"].as_f64();
        if let (Some(stock_need), Some(inbound)) = (stock_need, inbound) {
            diagnostic["inventory_and_inbound_cover_stock_target"] = json!(stock_need <= inbound);
            diagnostic["full_lot_interpretation"] = json!(if stock_need <= inbound {
                "Stock and fulfillable inbound cover the current target; a zero-load quote is not a rejected order"
            } else {
                "An uncovered stock target remains; read each funded requested load, landed price and live-calendar quote separately"
            });
        }
    }
    let metric_notes = json!({"prices": "Opening-population-weighted national quotes, opening=100; grain=wheat, iron=iron_ore, cloth=cotton_cloth",
        "trade_tonnes_daily": "Catalogue mass of the same deduplicated daily dispatch IDs as trade_batches_daily, including same-day arrivals; mass is not rounded to capacity slots. Cross-continent mass uses the same region mapping as its lot count. Earlier runs did not export this field and must not be backfilled with zero.",
        "money": "denomination:formal_simulation_minor_v1", "debt_ratio": "100*debt/(cash+debt), not debt/GDP",
        "producer_receipts_due": "Outstanding producer receivables, a claim excluded from consolidated cash",
        "bank_capital": "Signed formal bank equity; deposits are liabilities. Negative-equity banks are counted separately without changing ledger validation",
        "macro_worked_hours": "Sum of local markets' worked_hours for the final settled day",
        "unrecovered_production_cost": "Cost schema physical_weighted_average_v1. This retained column is now remaining noncash asset basis: actual paid stock + in-transit goods + costs attached to unredeemed sales + separately disclosed legacy-unallocated costs. It is NOT comparable as the same measure to round7 pooled cash-recovery U. Only matched realized COGS reduces the corresponding sales window before an owner draw. Opening stock has no invented historical basis; an old active Shipment invoice is evidence of paid in-transit basis. All costs are excluded from consolidated cash",
        "production_cost_components": "macro_cost_stock, in_transit, receivables and legacy_unallocated sum to remaining cost assets. macro_cost_realized matches the actual macro_sales cash window awaiting the next income close; written_off is cumulative noncash asset loss. Every daily measurement validates finite nonnegative components, stock/claim consistency, empty atomic output staging, the component-to-asset identity and total in-transit cost against actual active Shipment invoices. macro_income is the last completed household income net of withholding; macro_sales is the current realized producer receipts window. Missing fields in earlier CSVs are unavailable, never inferred as zero",
        "background_plan_probes": "Read-only background-shift counterfactuals at the terminal state, with cloned stocks and the same production planner. Compare native preproduction substitution with the preferred basket; no future arrival or named batch is assumed, no payment or consumer purchase is executed, and these are not reconstructed historical observations",
        "industrial_opportunities": "Endpoint observations from the existing AI industrial_opportunity assessment; stopped state, trailing 28-day ledger operating result, available firm cash and the actual local credit_spot_quote for 1000 milligoods of machinery. These observations do not execute an AI decision or purchase",
        "industrial_crew": "nominal_workers is the effective plant recipe staffing; actual_crew uses the shared native industrial_crew_per_batch helper with current catchment technology and the current operator's industry bonus. It is the endpoint requirement for a batch, not a retained count of workers employed in the last shift",
        "local_class_accounts": "Array order: manual, smallholder, salaried, proprietor, unclassified; original cash/income/spending and recorded survival-basket cost. Null means class accounts are absent",
        "local_goods": "Selected existing CommodityState rows at each local market, copied without recomputing demand/production; commodity IDs absent from the catalogue are omitted, not reported as zero",
        "local_orders": "input_orders and export_bids are the retained native maps at the endpoint. paid_orders is null: the paid investment forecast was consumed by local settlement and is not an outstanding order book. It must not be inferred as zero purchases from a cleared forecast",
        "trade_terminal_quotes": "Native unbooked quotes after the day's dispatches. Zero requested load may mean inventory and fulfillable inbound already cover the stock target, or another funded-lot limit; a zero-load error is not evidence of a rejected purchase. Positive-lot capacity failures describe the current calendar, not all departures during the day",
        "country_economy_endpoints": "Cash, receivable claims and last settled daily sales/income aggregate local markets. Goods use the existing consolidated national commodity report. Civilian labor hours are the last collected annual civilian capacity divided by 365, before contested/managed labor adjustments; missing markets remain null. Local resource land is the existing catchment allocation weight, not a new area estimate",
        "rates": "All ratio/utilization/unrest/exhaustion fields are percentages",
        "population_regions": "Existing population research-region attribution, with GW regional range fallback and North/South America split; nonoverlapping roots only. Cross-continent empires retain one region; unassigned is explicit",
        "population_unit_endpoints": "Nonoverlapping statistical country roots, including unserved standalone units; nutrition weights current national local-market residents, work hours are the final settled day, population coverage counts mapped resident pools. Null nutrition/work hours means no applicable market observation",
        "trade_daily": "Distinct actual shipments dispatched at the ending midnight; including newly arrived shipments",
        "performance": "Advance through full formal day including battles; excludes startup, measurements, CSV, terminal full-history validation",
        "terminal_native_markets": "Strict original readers validate national and local numeric rows, class/pending cash and stock reconciliation, active shipments and last arrivals; the existing transport validator checks actual payment and reservation references. Only current market payloads are copied, never population or ledger journals",
        "entity_count": "population pools + named people + local markets + industrial plants + armies + fleets + banks + active loans + transport reservations",
        "cash_consolidation": "Formal ledger cash excluding scenario SOURCE clearing + local producer/household cash + separately held transport_income_pending + national gold reserves (same minor unit conversion); migration reservations and receipts_due are not double-counted",
        "transport_income_pending": "Cash from earned transport service receipts converted through SOURCE, awaiting local household allocation. It is a separate cash bucket, excluded from producer working capital and household cash until distributed; it is included once in consolidated cash. Uncompleted/refundable carriage fares stay in the transport ledger account",
        "history": "Ledger and credit journals reported separately, never counted as live entities"});
    let summary = json!({"days_completed": days, "seed": seed, "start_date": "1900-01-01", "end_date": row["date"],
        "startup_ms": startup_ms, "simulation_ms": total_sim_ms, "mean_ms_per_day": total_sim_ms / f64::from(days),
        "wall_ms": wall.elapsed().as_secs_f64() * 1000., "terminal_validation_ms": validation_ms,
        "terminal_validation": {"status": if validation_ok { "passed" } else { "failed" }, "errors": validation_errors},
        "initial": measurements.initial, "final": row, "yearly_performance": years,
        "population_unit_endpoints": population_unit_endpoints,
        "trade_terminal_diagnostics": trade_terminal_diagnostics,
        "background_plan_probes": background_plan_probes,
        "memory_and_transport": memory_and_transport_diagnostics(&world),
        "transport_accounting": transport_accounting_diagnostics(&world),
        "industrial_opportunities": industrial_diagnostics(&world),
        "coverage": {"status": if coverage_issues.is_empty() { "available" } else { "partial" }, "issues": coverage_issues},
        "redlines": redlines,
        "metric_notes": metric_notes});
    serde_json::to_writer_pretty(File::create(output.with_extension("summary.json"))?, &summary)?;
    if !validation_ok {
        eprintln!("HEADLESS TERMINAL_VALIDATION_FAILED days={days} end={} csv={} error={validation_error}",
            summary["end_date"], output.display());
        return Err(invalid(format!("headless terminal validation failed after {days} completed days: {validation_error}")));
    }
    eprintln!("HEADLESS COMPLETE days={days} end={} simulation_ms={total_sim_ms:.3} mean_ms/day={:.3} csv={}",
        summary["end_date"], total_sim_ms / f64::from(days), output.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_year_calendar_is_exactly_3652_days() {
        assert_eq!(days_in_years(10).unwrap(), 3652);
        assert_eq!(days_in_years(100).unwrap(), 36_524);
        assert!(days_in_years(0).is_err());
        assert!(days_in_years(u32::MAX).is_err());
        let mut clock = GameClock::default();
        clock.advance_minutes(3652 * MINUTES_PER_DAY).unwrap();
        let date = clock.current_date();
        assert_eq!((date.year, date.month, date.day), (1910, 1, 1));
    }

    #[test]
    fn ninety_day_formal_world_preserves_cash_and_finite_stocks() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        world.set_opening_seed(0).unwrap();
        let measurement = Measurements::new(&world).unwrap();
        for _ in 0..90 { world.advance_headless_day().unwrap(); measurement.sample(&world).unwrap(); }
        assert_eq!(world.clock.current_day(), 90);
        world.macro_economy.validate_native_market_state(world.population.totals(), world.clock).unwrap();
        world.macro_economy.validate_transport(&world.transport, &world.ledger).unwrap();
        world.validate_private_credit().unwrap();
    }

    #[test]
    fn strict_terminal_market_reader_rejects_a_negative_float_remainder() {
        let mut world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        world.macro_economy.validate_native_market_state(world.population.totals(), world.clock).unwrap();
        let (center, node) = world.macro_economy.local.iter_mut().next().unwrap();
        let center = center.clone();
        let original = node.goods["coal"].inventory;
        // This is within the daily diagnostic's arithmetic tolerance, but a
        // native slot must never contain negative physical stock.
        node.goods.get_mut("coal").unwrap().inventory = -1e-17;
        let error = world.macro_economy
            .validate_native_market_state(world.population.totals(), world.clock).unwrap_err();
        assert!(error.to_string().contains("invalid local commodity balance"), "{error}");
        assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, -1e-17,
            "validation must neither clamp nor mutate the invalid shelf");
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("coal").unwrap().inventory = original;
        world.macro_economy.validate_native_market_state(world.population.totals(), world.clock).unwrap();
    }

    #[test]
    fn same_seed_reproduces_thirty_native_days() {
        // Independent bootstraps also reconstruct the transport lookup maps.
        // Native payloads exclude wall-clock save envelopes, RSS and timings.
        // Thirty days include the first monthly demography and 28-day AI review.
        let first_bootstrap = WorldBootstrap::load().unwrap();
        let second_bootstrap = WorldBootstrap::load().unwrap();
        let mut first = first_bootstrap.create("country_fra").unwrap();
        let mut second = second_bootstrap.create("country_fra").unwrap();
        first.set_opening_seed(0x7b_1900_1910).unwrap();
        second.set_opening_seed(0x7b_1900_1910).unwrap();
        for day in 0..=30 {
            if day > 0 {
                first.advance_headless_day().unwrap();
                second.advance_headless_day().unwrap();
            }
            let left = first.snapshot();
            let right = second.snapshot();
            assert!(left == right, "same seed diverged on day {day}; differing native domains: {:?}",
                left.as_object().unwrap().keys().chain(right.as_object().unwrap().keys())
                    .collect::<BTreeSet<_>>().into_iter()
                    .filter(|key| left.get(*key) != right.get(*key)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn seed_survives_native_save_and_default_zero_stays_backward_compatible() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        world.set_opening_seed(u64::MAX).unwrap();
        let saved: Value = serde_json::from_str(&world.character.save_state().unwrap()).unwrap();
        assert_eq!(saved["seed"].as_u64(), Some(u64::MAX));
        assert_eq!(world.character_actions.world_seed, u64::MAX);
        let restored = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
        assert_eq!(restored.character.system.snapshot().seed, u64::MAX);
        assert_eq!(restored.character_actions.world_seed, u64::MAX);
        let mut original = bootstrap.create("country_fra").unwrap();
        let unseeded_snapshot = original.snapshot();
        original.set_opening_seed(0).unwrap();
        assert_eq!(original.snapshot(), unseeded_snapshot, "seed zero must preserve the exact main opening state");
        let old_state: Value = serde_json::from_str(&original.character.save_state().unwrap()).unwrap();
        assert!(old_state.get("seed").is_none());
        let old_restored = bootstrap.restore_native(serde_json::from_value(unseeded_snapshot).unwrap()).unwrap();
        assert_eq!(old_restored.character.system.snapshot().seed, 0);
        assert_eq!(old_restored.character_actions.world_seed, 0);
        world.advance_headless_day().unwrap();
        assert!(world.set_opening_seed(1).is_err());
    }
}
