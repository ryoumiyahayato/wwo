//! Physical stocks are owned by catchments. The domestic book is their consolidated report.
use super::*;
use crate::formal_population::workforce::production_recipes;

#[derive(Clone, Copy, Default)]
pub(crate) struct Productivity {
    pub efficiency: f64,
    pub industry: f64,
    pub crops: f64,
    pub health: f64,
    pub tax: f64,
}

pub(crate) struct LocalInputs {
    pub resources: resources::ResourceDay,
    pub people: f64,
    pub classes: [f64; 5],
    pub reserved_household_cash: [f64; 5],
    pub hours: f64,
    pub basket: BTreeMap<&'static str, f64>,
    pub technology: Productivity,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalMarket {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub relief_food: BTreeMap<String,f64>,
    pub unit: String,
    pub goods: BTreeMap<String, CommodityState>,
    #[serde(default)]
    pub input_orders: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub export_bids: BTreeMap<String, f64>,
    /// Paid retail/organizational sales outside anonymous household demand.
    #[serde(default, skip_serializing_if = "PaidReplenishment::is_empty")]
    pub paid_replenishment: PaidReplenishment,
    pub producer_cash: f64,
    /// Remaining recorded asset cost: physical stock, paid goods in transit,
    /// sold goods awaiting cash redemption, plus disclosed legacy-only costs.
    /// It is not spendable cash and never offsets unrelated goods' sales.
    #[serde(default, skip_serializing_if = "no_unrecovered_production_cost")]
    pub unrecovered_production_cost: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production_costs: Option<production_cost::ProductionCosts>,
    pub receipts_due: i64,
    /// Cash already paid for completed transport service, awaiting the next
    /// household income settlement. It is neither producer working capital nor
    /// an unpaid receivable and must be counted once in consolidated cash.
    #[serde(default, skip_serializing_if = "no_pending_transport_income")]
    pub transport_income_pending: i64,
    pub household_cash: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class_accounts: Option<[ClassAccount; 5]>,
    pub residents_served: f64,
    pub worked_hours: f64,
    pub income: f64,
    pub sales: f64,
    pub nutrition: f64,
    pub satisfaction: f64,
    pub famine_deaths: u64,
    pub demographic_remainders: BTreeMap<String, [f64; 3]>,
}

fn no_pending_transport_income(amount: &i64) -> bool { *amount == 0 }
fn no_unrecovered_production_cost(amount: &f64) -> bool { *amount == 0. }

/// Class order follows the population module: manual, smallholder, salaried, proprietor, unclassified.
#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ClassAccount {
    pub cash: f64,
    pub income: f64,
    pub spending: f64,
    /// Last quoted survival basket, centimes. Older native saves omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basic_cost_centimes: Option<u64>,
}

impl LocalMarket {
    pub(crate) fn initialize_household_accounts(&mut self, shares: [f64; 5]) {
        self.class_accounts.get_or_insert_with(|| {
            shares.map(|share| ClassAccount { cash: share * self.household_cash, ..ClassAccount::default() })
        });
    }
}

// Existing price response strengths; scarcity now means unavailable physical
// supply rather than a household's inability to pay. No price band is imposed.
// The existing background-production assumption also allocates the value
// added by completed aggregate carrier service: 72% labor, 28% proprietors.
// This is a scenario income split, not a historical measured payroll ratio.
const VALUE_ADDED_LABOR_SHARE: f64 = 0.72;

const PRICE_SCARCITY_WEIGHT: f64 = 0.55;
const PRICE_STOCK_WEIGHT: f64 = 0.55;
const PRICE_ADJUSTMENT_SHARE: f64 = 0.25;

pub(super) struct Process {
    inputs: Vec<(usize, f64)>,
    outputs: Vec<(usize, f64)>,
    hours: f64,
}

impl Process {
    fn productivity(&self, good: &Commodity, country: &CountryInputs, technology: Productivity) -> f64 {
        // Geological availability is district-local; historical national mineral
        // output is not a workers' efficiency limit.
        let base = if self.inputs.is_empty()
            && matches!(good.category.as_str(), "mineral_raw" | "energy_raw") {
            (country.industry as f64 / 100.).max(0.03)
        } else if good.commodity_id == "timber" {
            (country.agriculture as f64 / 100.).max(0.05)
        } else {
            country.production_factor(good)
        };
        base * (1. + technology.efficiency)
            * (1. + if self.inputs.is_empty() && good.category.starts_with("agricultural") {
                technology.crops
            } else if !self.inputs.is_empty() {
                technology.industry
            } else { 0. })
    }
}

/// Estimate obtainable substitutes with the same recipe hours and productivity
/// used by actual production. These are per-recipe upper bounds, not a shared
/// allocation of the remaining workday. Treating each raw tonne as one worker-hour made
/// coal look plentiful, so households never ordered locally obtainable firewood.
/// This is only an order forecast: it creates no stock and spends no resources.
fn physical_forecast(catalog: &MarketInputs, unit: &str, pop: &LocalInputs,
    rows: &[CommodityState], plant_hours: f64) -> Vec<f64> {
    // The shelf already contains this day's completed industrial output.
    let mut forecast: Vec<_> = rows.iter().map(|row| row.inventory).collect();
    let country = &catalog.countries[unit];
    let remaining_hours = (pop.hours - plant_hours).max(0.);
    for process in &catalog.processes {
        let (i, units) = process.outputs[0];
        let good = &catalog.commodities[i];
        let capacity = process.productivity(good, country, pop.technology);
        if capacity <= 0. { continue; }
        if process.inputs.is_empty() {
            if staple(&good.commodity_id) || matches!(good.commodity_id.as_str(), "timber" | "coal") {
                forecast[i] += pop.resources.capacity(i, process.hours / (capacity * units), None)
                    .min(remaining_hours * capacity * units / process.hours);
            }
        } else if staple(&good.commodity_id) {
            let batches = process.inputs.iter().map(|&(j, q)| forecast[j] / q)
                .fold(f64::INFINITY, f64::min);
            forecast[i] += units * batches.min(remaining_hours * capacity / process.hours);
        }
    }
    forecast
}

pub(super) fn processes(
    goods: &[Commodity],
    index: &BTreeMap<String, usize>,
) -> io::Result<Vec<Process>> {
    let mut recipes = Vec::new();
    let mut covered = vec![false; goods.len()];
    for r in production_recipes() {
        let rows =
            |items: &[crate::formal_population::workforce::RecipeOutput]| -> io::Result<Vec<_>> {
                items
                    .iter()
                    .map(|row| {
                        Ok((
                            *index
                                .get(&row.commodity_id)
                                .ok_or_else(|| invalid("unknown production commodity"))?,
                            row.units,
                        ))
                    })
                    .collect()
            };
        let outputs = rows(&r.outputs)?;
        for &(i, _) in &outputs {
            covered[i] = true;
        }
        recipes.push(Process {
            inputs: rows(&r.inputs)?,
            outputs,
            hours: r.workers_per_batch as f64 * 8.,
        });
    }
    // Untabled smallholder activities are estimated at the farm-wheat recipe's
    // base value added per worker-hour. No input-free substitute for a listed recipe.
    let wheat_index = production_recipes()
        .iter()
        .position(|recipe| recipe.recipe_id == "farm_wheat")
        .ok_or_else(|| invalid("missing reference wheat activity"))?;
    let wheat = &recipes[wheat_index];
    let hourly = wheat
        .outputs
        .iter()
        .map(|&(i, q)| goods[i].base_price_centimes as f64 * q)
        .sum::<f64>()
        / wheat.hours;
    let mut ordered = Vec::new();
    let mut available = vec![false; goods.len()];
    for (i, g) in goods.iter().enumerate().filter(|(i, _)| !covered[*i]) {
        ordered.push(Process {
            inputs: vec![],
            outputs: vec![(i, 1.)],
            hours: g.base_price_centimes as f64 / hourly,
        });
        available[i] = true;
    }
    while !recipes.is_empty() {
        let i = recipes
            .iter()
            .position(|r| r.inputs.iter().all(|&(i, _)| available[i]))
            .ok_or_else(|| invalid("cyclic production recipe"))?;
        let recipe = recipes.remove(i);
        for &(i, _) in &recipe.outputs {
            available[i] = true;
        }
        ordered.push(recipe);
    }
    Ok(ordered)
}

impl MacroEconomy {
    pub(crate) fn household_demand_scales(&self, unit: Option<&str>) -> Option<[[u64;2];5]> {
        use crate::formal_household::demand::{self,Tier};
        let mut totals = [[0u64;3];5];
        let mut observed = false;
        for node in self.local.values().filter(|n| unit.is_none_or(|u| n.unit == u)) {
            let Some(accounts) = node.class_accounts else {continue};
            for (c,a) in accounts.iter().enumerate() {
                let Some(basic) = a.basic_cost_centimes else {continue};
                observed = true;
                for (sum,value) in totals[c].iter_mut().zip([
                    // Reconstruct cash immediately before this day's purchases.
                    (a.cash+a.spending).floor().clamp(0.,MAX_AMOUNT as f64) as u64,
                    a.income.floor().clamp(0.,MAX_AMOUNT as f64) as u64, basic]) {
                    *sum = sum.saturating_add(value);
                }
            }
        }
        observed.then(|| std::array::from_fn(|c| {
            let [cash,income,basic] = totals[c];
            [Tier::Ordinary,Tier::Affluent].map(|tier| demand::scale_bp(&demand::parameters().profiles[c],tier,cash,income,basic,100,100))
        }))
    }

    pub(crate) fn local_good(&self, center: &str, good: &str) -> Option<&CommodityState> {
        self.local.get(center)?.goods.get(good)
    }

    pub(crate) fn open_local<'a>(&mut self, nodes: impl Iterator<Item = (&'a str, &'a str, u64)>) {
        let nodes: Vec<_> = nodes.collect();
        let opened: std::collections::BTreeSet<_> = nodes.iter().map(|(id, _, _)| id.to_string()).collect();
        let mut totals = BTreeMap::new();
        for &(_, unit, n) in &nodes {
            *totals.entry(unit).or_insert(0u64) += n;
        }
        for (id, unit, n) in nodes {
            let market = &self.markets[unit];
            let share = if totals[unit] != 0 {
                n as f64 / totals[unit] as f64
            } else {
                f64::from(id == market.id)
            };
            let goods: BTreeMap<_, _> = market
                .commodities
                .iter()
                .map(|(good, row)| {
                    let mut row = *row;
                    for value in [
                        &mut row.inventory,
                        &mut row.produced,
                        &mut row.demanded,
                        &mut row.consumed,
                        &mut row.unmet,
                        &mut row.imports,
                        &mut row.exports,
                    ] {
                        *value *= share;
                    }
                    (good.clone(), row)
                })
                .collect();
            // One opening working-capital endowment, valued at a week of household purchases.
            let till = self
                .inputs
                .commodities
                .iter()
                .map(|g| {
                    g.daily_demand(n, self.inputs.countries[unit].income)
                        * g.base_price_centimes as f64
                })
                .sum::<f64>()
                * 7.;
            self.local.insert(
                id.into(),
                LocalMarket {
                    relief_food: BTreeMap::new(),
                    unit: unit.into(),
                    goods,
                    input_orders: BTreeMap::new(),
                    export_bids: BTreeMap::new(),
                    producer_cash: till * 6. / 7., unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(),
                    receipts_due: 0, transport_income_pending: 0,
                    household_cash: till / 7.,
                    class_accounts: None,
                    residents_served: n as f64,
                    income: 0.,
                    worked_hours: 0.,
                    sales: 0.,
                    nutrition: 1.,
                    satisfaction: 1.,
                    famine_deaths: 0,
                    demographic_remainders: BTreeMap::new(),
                },
            );
        }
        // Pre-catchment native slots omit local_markets entirely. Their active
        // paid shipments were restored before this physical directory opens,
        // so restore_local will not run. Retain those evidenced goods invoices
        // here as well; a fresh 1900 opening has no shipments and adds no cost.
        let mut transit = BTreeMap::<String, f64>::new();
        for shipment in &self.shipments {
            let receiver = self.receiving_market(shipment);
            if opened.contains(&receiver) {
                *transit.entry(receiver).or_default() += shipment.value_centimes as f64;
            }
        }
        for (receiver, amount) in transit {
            let node = self.local.get_mut(&receiver).expect("opened receiving market");
            let mut costs = node.cost_book();
            costs.dispatch_purchase(amount).expect("validated paid opening consignment");
            node.apply_cost_book(costs).expect("finite opening consignment cost");
        }
    }

    pub(crate) fn restore_local(&mut self, mut local: BTreeMap<String, LocalMarket>, migration: CatalogMigration,
        now: i64) -> io::Result<()> {
        // Seed only catchments belonging to the explicit catalogue additions.
        // Existing stocks and working capital must come entirely from the slot.
        for (id, node) in self.local.iter().filter(|(_, node)| migration.added_units().contains(&node.unit.as_str())) {
            if local.insert(id.clone(), node.clone()).is_some() {
                return Err(invalid("legacy slot already contains an added market catchment"));
            }
        }
        if self.local.keys().ne(local.keys()) {
            return Err(invalid("saved market catchments differ"));
        }
        let mut transit = BTreeMap::<String, f64>::new();
        for shipment in &self.shipments {
            *transit.entry(self.receiving_market(shipment)).or_default() += shipment.value_centimes as f64;
        }
        for (id, node) in &mut local {
            if !node.unrecovered_production_cost.is_finite() || node.unrecovered_production_cost < 0. {
                return Err(invalid("invalid legacy production cost"));
            }
            let known_transit = transit.get(id).copied().unwrap_or(0.);
            if node.production_costs.is_none() {
                // Active shipments contain a real paid goods invoice. Old
                // aggregate U cannot identify any other historical stock cost.
                // Reclassify only this evidenced part, retaining the unknown
                // remainder separately; this conversion never changes cash.
                node.apply_cost_book(production_cost::ProductionCosts {
                    in_transit: known_transit,
                    legacy_unallocated: (node.unrecovered_production_cost - known_transit).max(0.),
                    ..Default::default()
                })?;
            }
            let costs = node.production_costs.as_ref().unwrap();
            costs.validate(&node.goods, node.receipts_due, node.sales)?;
            let total = costs.assets()?;
            if (total - node.unrecovered_production_cost).abs() > total.max(1.) * 1e-9
                || (costs.in_transit - known_transit).abs() > known_transit.max(1.) * 1e-9 {
                return Err(invalid("saved cost assets or paid consignments disagree"));
            }
        }
        let mut stocks = BTreeMap::<(&str, &str), f64>::new();
        for (id, node) in &local {
            let expected = &self.local[id];
            if node.relief_food.iter().any(|(g,q)| energy(g)==0. || !q.is_finite() || !(0. ..=MAX_AMOUNT as f64/1000.).contains(q))
                || node.class_accounts.is_some_and(|accounts| {
                accounts.iter().any(|a| {
                    a.basic_cost_centimes.is_some_and(|q| q > MAX_AMOUNT as u64)
                        || [a.cash, a.income, a.spending]
                        .iter()
                        .any(|q| !q.is_finite() || *q < 0.)
                }) || (accounts.iter().map(|a| a.cash).sum::<f64>() - node.household_cash).abs()
                    > node.household_cash.max(1.) * 1e-9
            }) || !(0..=MAX_AMOUNT).contains(&node.receipts_due)
                || !(0..=MAX_AMOUNT).contains(&node.transport_income_pending)
                || node
                    .demographic_remainders
                    .values()
                    .flatten()
                    .any(|x| !(0. ..1.).contains(x))
                || node
                    .input_orders
                    .iter()
                    .chain(&node.export_bids)
                    .any(|(good, q)| !node.goods.contains_key(good) || !q.is_finite() || *q < 0.)
                || expected.unit != node.unit
                || !self.last_settlement_hour.checked_mul(MINUTES_PER_HOUR)
                    .is_some_and(|settled| node.paid_replenishment.valid(&node.goods, settled, now))
                || node.goods.keys().ne(expected.goods.keys())
                || ![
                    node.producer_cash,
                    node.unrecovered_production_cost,
                    node.household_cash,
                    node.residents_served,
                    node.worked_hours,
                    node.sales,
                    node.income,
                ]
                .into_iter()
                .all(|x| x.is_finite() && x >= 0.)
                || ![node.nutrition, node.satisfaction]
                    .into_iter()
                    .all(|x| (0. ..=1.).contains(&x))
            {
                return Err(invalid("invalid local market accounts"));
            }
            for (id, row) in &node.goods {
                if !(0..=i32::MAX as i64).contains(&row.price_centimes)
                    || ![
                        row.inventory,
                        row.produced,
                        row.demanded,
                        row.consumed,
                        row.unmet,
                        row.imports,
                        row.exports,
                    ]
                    .into_iter()
                    .all(|x| x.is_finite() && x >= 0.)
                {
                    return Err(invalid("invalid local commodity balance"));
                }
                *stocks.entry((&node.unit, id)).or_default() += row.inventory;
            }
        }
        for ((unit, good), sum) in stocks {
            let total = self.markets[unit].commodities[good].inventory;
            if (total - sum).abs() > total.max(1.) * 1e-9 {
                return Err(invalid("local and consolidated stock disagree"));
            }
        }
        self.local = local;
        self.stock_revision += 1;
        Ok(())
    }

    pub(super) fn settle_local_markets(&mut self, inputs: &BTreeMap<String, LocalInputs>) {
        let catalog = &self.inputs;
        let mut weighted = BTreeMap::<String, f64>::new();
        for market in self.markets.values_mut() {
            market.daily_totals = Some(DailyTotals::default());
            for row in market.commodities.values_mut() {
                *row = CommodityState::default();
            }
        }
        let mut prices = BTreeMap::<(&str, usize), f64>::new();
        for (id, node) in &mut self.local {
            let population = &inputs[id];
            let market = self.markets.get_mut(&node.unit).unwrap();
            let plant = self.industrial_output_milli.remove(id).unwrap_or_default();
            let mut rows: Vec<_> = catalog
                .commodities
                .iter()
                .map(|g| node.goods[&g.commodity_id])
                .collect();
            let crew = self.industrial_hours.remove(id).unwrap_or(0.);
            let mut paid_orders = self.paid_investment_orders.remove(id).unwrap_or_default();
            node.paid_replenishment.add_pending_to(&mut paid_orders);
            let (commission, withholding) = node.settle(
                catalog,
                population,
                &mut rows,
                &plant,
                crew,
                self.industrial_payroll.remove(id).unwrap_or(0.),
                self.industrial_orders.remove(id).unwrap_or_default(),
                &paid_orders,
            );
            node.paid_replenishment.finish_settlement(paid_orders);
            // Surplus wholesale float returns to the producers who supplied this market.
            let reserve_target = 7. * node.sales;
            let rebate = commission.min((market.gold_reserve_units - reserve_target).max(0.));
            node.producer_cash += rebate;
            node.sales += rebate;
            market.gold_reserve_units -= rebate;
            market.gold_reserve_units += commission + withholding;
            *weighted.entry(node.unit.clone()).or_default() += population.people;
            let totals = market.daily_totals.as_mut().unwrap();
            for (i, (g, row)) in catalog.commodities.iter().zip(rows).enumerate() {
                let sum = market.commodities.get_mut(&g.commodity_id).unwrap();
                sum.inventory += row.inventory;
                sum.demanded += row.demanded;
                sum.consumed += row.consumed;
                sum.produced += row.produced;
                sum.unmet += row.unmet;
                sum.imports += row.imports;
                totals.demanded += row.demanded;
                totals.consumed += row.consumed;
                totals.produced += row.produced;
                totals.unmet += row.unmet;
                *prices.entry((&node.unit, i)).or_default() +=
                    row.price_centimes as f64 * population.people;
                *node.goods.get_mut(&g.commodity_id).unwrap() = row;
            }
        }
        for (unit, market) in &mut self.markets {
            let totals = market.daily_totals.as_mut().unwrap();
            totals.fulfillment_bp = if totals.demanded > 0. {
                (10000. * totals.consumed / totals.demanded).round() as i64
            } else {
                BASIS_POINTS
            };
            for (i, g) in catalog.commodities.iter().enumerate() {
                market
                    .commodities
                    .get_mut(&g.commodity_id)
                    .unwrap()
                    .price_centimes = if weighted[unit] > 0. {
                    (prices[&(unit.as_str(), i)] / weighted[unit])
                        .round()
                        .max(1.) as i64
                } else {
                    g.base_price_centimes
                };
            }
        }
    }
}

pub(super) fn energy(id: &str) -> f64 {
    match id {
        "bread" => 2570.,
        "flour" | "maize" => 3640.,
        "rice" => 3560.,
        "rye" => 3380.,
        "potatoes" => 770.,
        "vegetable_oil" => 8840.,
        "wheat" | "pulses" => 3400.,
        _ => 0.,
    }
}

fn staple(id: &str) -> bool {
    energy(id) > 0.
}

/// Replace shortages using local, physically obtainable equivalents. The
/// preferred basket persists when none of its alternatives can be supplied. Unavailable fats or pulses can also be replaced on a calorie basis.
fn substitute(catalog: &MarketInputs, rows: &[CommodityState], needs: &mut [f64], supply: &[f64]) {
    let mut foods: Vec<_> = catalog
        .commodities
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let kcal = energy(&g.commodity_id) * f64::from(g.unit_mass_kg);
            (kcal > 0.).then_some((i, kcal))
        })
        .collect();
    foods.sort_by(|&(a, x), &(b, y)| {
        (rows[a].price_centimes as f64 / x).total_cmp(&(rows[b].price_centimes as f64 / y))
    });
    for &(i, kcal) in foods.iter().rev() {
        let mut deficit = (needs[i] - supply[i]).max(0.) * kcal;
        for &(other, equivalent) in &foods {
            if deficit <= 0. {
                break;
            }
            let replaced = deficit.min((supply[other] - needs[other]).max(0.) * equivalent);
            needs[i] = (needs[i] - replaced / kcal).max(0.);
            needs[other] += replaced / equivalent;
            deficit -= replaced;
        }
    }
    let coal = catalog.indexes["coal"];
    let wood = catalog.indexes["timber"];
    // Air-dry wood provides roughly half the heat per tonne of coal.
    let replacement = (needs[coal] - supply[coal])
        .max(0.)
        .min((supply[wood] - needs[wood]).max(0.) / 2.);
    needs[coal] -= replacement;
    needs[wood] += 2. * replacement;
}

/// When the preferred diet exceeds a family's purse, switch food purchases
/// toward cheaper calories on the same shelf before reducing meals.
fn affordable_staples(
    goods: &[Commodity],
    rows: &[CommodityState],
    needs: &mut [f64],
    supply: &[f64],
    cash: f64,
) {
    let expenditure: f64 = goods
        .iter()
        .zip(rows)
        .zip(needs.iter())
        .filter(|((g, _), _)| essential(&g.commodity_id))
        .map(|((_, r), &q)| q * r.price_centimes as f64)
        .sum();
    let mut shortfall = expenditure - cash;
    if shortfall <= 0. {
        return;
    }
    let mut alternatives: Vec<_> = goods
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let energy = energy(&g.commodity_id) * f64::from(g.unit_mass_kg);
            (energy > 0.).then_some((i, energy, rows[i].price_centimes as f64 / energy))
        })
        .collect();
    alternatives.sort_by(|a, b| a.2.total_cmp(&b.2));
    for &(from, kcal, price) in alternatives.iter().rev() {
        for &(to, other, cheaper) in &alternatives {
            if cheaper >= price || needs[from] <= 0. {
                break;
            }
            let switched = (shortfall / (price - cheaper))
                .min(needs[from] * kcal)
                .min((supply[to] - needs[to]).max(0.) * other);
            needs[from] = (needs[from] - switched / kcal).max(0.);
            needs[to] += switched / other;
            shortfall -= switched * (price - cheaper);
            if shortfall <= 1e-8 {
                return;
            }
        }
    }
}

impl LocalMarket {
    pub(crate) fn unrest_bp(&self) -> u16 {
        ((1. - (0.7 * self.nutrition + 0.3 * self.satisfaction)) * 10_000.).round() as u16
    }

    fn settle(
        &mut self,
        catalog: &MarketInputs,
        pop: &LocalInputs,
        rows: &mut [CommodityState],
        plant: &BTreeMap<String, i64>,
        plant_hours: f64,
        plant_wages: f64,
        material_orders: BTreeMap<String, [f64; 2]>,
        paid_orders: &BTreeMap<String, f64>,
    ) -> (f64, f64) {
        self.residents_served = pop.people;
        let goods = &catalog.commodities;
        let paid_plant_wages = plant_wages.min(self.producer_cash);
        let output_weights: Vec<_> = plant.iter().map(|(id, milli)| {
            (id.clone(), *milli as f64 / 1000.
                * rows[catalog.indexes[id]].price_centimes as f64)
        }).collect();
        self.costs_mut().finish_output(paid_plant_wages, &output_weights)
            .expect("funded industrial outputs retain their paid costs");
        let mut household = Vec::with_capacity(goods.len());
        let mut free_meals = Vec::with_capacity(goods.len());
        for (row, g) in rows.iter_mut().zip(goods) {
            let quantity = pop
                .basket
                .get(g.commodity_id.as_str())
                .copied()
                .unwrap_or(0.);
            let store=self.relief_food.entry(g.commodity_id.clone()).or_default();
            let ration=quantity.min(*store);
            *store-=ration;
            free_meals.push(ration);
            household.push(quantity-ration);
            row.produced = plant.get(&g.commodity_id).copied().unwrap_or(0) as f64 / 1000.;
            row.inventory += row.produced;
        }
        // Yesterday's funded discretionary orders guide the next shift and its upstream purchases.
        let forecast = physical_forecast(catalog, &self.unit, pop, rows, plant_hours);
        let mut planned = household.clone();
        substitute(catalog, rows, &mut planned, &forecast);

        let orders: Vec<_> = rows
            .iter()
            .zip(goods)
            .zip(&planned)
            .map(|((row, good), &q)| {
                let households = if essential(&good.commodity_id) {
                    q
                } else {
                    row.demanded
                };
                households
                    + self
                        .export_bids
                        .get(&good.commodity_id)
                        .copied()
                        .unwrap_or(0.)
                    + material_orders.get(&good.commodity_id).map_or(0., |q| q[0])
                    + paid_orders.get(&good.commodity_id).copied().unwrap_or(0.)
            })
            .collect();
        let (smallholder_wages, mut input_orders, mut inputs_used) =
            self.produce(catalog, pop, rows, &orders, plant_hours, plant_wages);
        for (id, [ordered, bought]) in material_orders {
            let i = catalog.indexes[&id];
            input_orders[i] += ordered;
            inputs_used[i] += bought;
        }
        // Actual work is paid first. Each completed process has already
        // assigned its input cost and this funded wage to its real outputs.
        // Only costs of the goods sold for the existing sales window reduce
        // those receipts; another unsold crop or a voyage in transit does not.
        let paid_wages = (smallholder_wages + paid_plant_wages).min(self.producer_cash);
        let sold_cost = std::mem::take(&mut self.costs_mut().realized);
        let proprietor_income = if pop.people > 0. && pop.classes.iter().sum::<f64>() > 0. {
            (self.sales - sold_cost).max(0.)
        } else { 0. };
        let paid_draw = proprietor_income.min((self.producer_cash - paid_wages).max(0.));
        let ordinary_gross = paid_wages + paid_draw;
        // Carriage fees used to accumulate forever in the transport ledger.
        // Only completed, paid service reaches this cash bucket. It cannot be
        // spent on a factory batch/import before its workers and owners are paid.
        // Keep cash pending if no anonymous service households are present.
        let transport_income = if pop.people > 0. && pop.classes.iter().sum::<f64>() > 0. {
            std::mem::take(&mut self.transport_income_pending) as f64
        } else { 0. };
        let gross = ordinary_gross + transport_income;
        let withholding = gross * pop.technology.tax;
        self.income = gross - withholding;
        self.producer_cash -= ordinary_gross;
        let paid_labor_income = paid_wages + VALUE_ADDED_LABOR_SHARE * transport_income;
        let paid_owner_income = paid_draw + (1. - VALUE_ADDED_LABOR_SHARE) * transport_income;
        let shelf: Vec<_> = rows.iter().map(|r| r.inventory).collect();
        substitute(catalog, rows, &mut household, &shelf);
        let (effective, consumed, spending) = self.settle_class_purchases(
            goods,
            rows,
            &household,
            pop.classes,
            pop.reserved_household_cash,
            paid_labor_income,
            paid_owner_income,
        );
        self.relief_food.retain(|_,q|*q>0.);
        self.input_orders.clear();
        let mut food = [0.; 2];
        let mut basic = [0.; 2];
        for (i, (row, g)) in rows.iter_mut().zip(goods).enumerate() {
            let q = effective[i]+free_meals[i];
            let eaten=consumed[i]+free_meals[i];
            let unmet = (q - eaten).max(0.);
            row.demanded = q;
            row.consumed = eaten;
            row.unmet = unmet;
            if staple(&g.commodity_id) {
                let kcal = f64::from(g.unit_mass_kg) * energy(&g.commodity_id);
                food[0] += eaten * kcal;
                food[1] += q * kcal;
            }
            if essential(&g.commodity_id) {
                basic[0] += eaten * g.base_price_centimes as f64;
                basic[1] += q * g.base_price_centimes as f64;
            }
            if input_orders[i] > 0. {
                self.input_orders
                    .insert(g.commodity_id.clone(), input_orders[i]);
            }
            // These business orders were already paid and delivered. They inform
            // today's replenishment and price, never a second debit or unmet meal.
            // Do not retain them in input_orders: dated Investments and the paid
            // stock-sales bucket each enter production once, never another meal.
            let total_orders = q + input_orders[i] + paid_orders.get(&g.commodity_id).copied().unwrap_or(0.);
            let target = total_orders * g.target_stock_days;
            let pressure = if target + row.inventory > 0. {
                (target - row.inventory) / (target + row.inventory)
            } else {
                0.
            };
            // Wave 7-B: unaffordable needs are still unmet meals, but unsold
            // stock is not a physical shortage. Subtract the same remaining
            // shelf once from all unfilled household and intermediate orders.
            // Already-paid investment orders affect replenishment, not scarcity.
            let unfilled = unmet + (input_orders[i] - inputs_used[i]).max(0.);
            let lack = if total_orders > 0. {
                (unfilled - row.inventory).max(0.) / total_orders
            } else {
                0.
            };
            let target_price = g.base_price_centimes as f64
                * (1. + PRICE_SCARCITY_WEIGHT * lack + PRICE_STOCK_WEIGHT * pressure);
            row.price_centimes = ((1. - PRICE_ADJUSTMENT_SHARE) * row.price_centimes as f64
                + PRICE_ADJUSTMENT_SHARE * target_price)
                .round()
                .max(1.) as i64;
        }
        let fulfillment = |[bought, needed]: [f64; 2]| {
            if needed > 0. {
                (bought / needed).clamp(0., 1.)
            } else {
                1.
            }
        };
        self.nutrition += (fulfillment(food) - self.nutrition) / 10.;
        self.satisfaction += (fulfillment(basic) - self.satisfaction) / 10.;
        // The distributor retains its retail commission to finance freight and replenishment.
        let commission = spending * 0.02;
        self.sales = spending - commission;
        self.producer_cash += self.sales;
        (commission, withholding)
    }
    fn produce(
        &mut self,
        catalog: &MarketInputs,
        pop: &LocalInputs,
        rows: &mut [CommodityState],
        household: &[f64],
        plant_hours: f64,
        plant_wages: f64,
    ) -> (f64, Vec<f64>, Vec<f64>) {
        self.produce_observed(catalog, pop, rows, household, plant_hours, plant_wages, None)
    }

    fn produce_observed(
        &mut self,
        catalog: &MarketInputs,
        pop: &LocalInputs,
        rows: &mut [CommodityState],
        household: &[f64],
        plant_hours: f64,
        plant_wages: f64,
        observation: Option<&mut planning_audit::PlanObservation>,
    ) -> (f64, Vec<f64>, Vec<f64>) {
        let goods = &catalog.commodities;
        let country = &catalog.countries[&self.unit];
        let mut requirements: Vec<_> = household
            .iter()
            .zip(rows.iter_mut())
            .map(|(q, row)| q + std::mem::take(&mut row.exports))
            .collect();
        let mut resources = pop.resources.clone();
        let mut plans = vec![(0., 0.); catalog.processes.len()];
        let mut labor = 0.;
        let mut payroll = 0.;
        // Work backwards from retail and intermediate orders before allocating scarce hours.
        for (process, plan) in catalog.processes.iter().zip(&mut plans).rev() {
            let (i, _) = process.outputs[0];
            let g = &goods[i];
            let capacity = process.productivity(g, country, pop.technology);
            if capacity <= 0. {
                continue;
            }
            let value = |items: &[(usize, f64)], current: bool| {
                items
                    .iter()
                    .map(|&(j, q)| {
                        q * if current {
                            rows[j].price_centimes
                        } else {
                            goods[j].base_price_centimes
                        } as f64
                    })
                    .sum::<f64>()
            };
            let revenue = value(&process.outputs, true);
            let cost = value(&process.inputs, true);
            let reference = value(&process.outputs, false);
            let standard_margin = (reference - value(&process.inputs, false)).max(reference * 0.1);
            let margin = ((revenue - cost) / standard_margin).max(0.);
            // Inventories clear gradually. Smoothed spot prices move jobs among profitable lines.
            let orders = process
                .outputs
                .iter()
                .map(|&(j, qty)| {
                    let buffer = goods[j].target_stock_days.max(1.) * requirements[j];
                    let coverage = if buffer > 0. {
                        rows[j].inventory / buffer
                    } else {
                        1.
                    };
                    requirements[j] * (1.4 - 0.4 * coverage).clamp(0., 1.6) / qty
                })
                .fold(0., f64::max);
            // Wave 7-B: productivity belongs in hours per batch below. Multiplying
            // orders by sqrt(productivity) as well cut demand-driven plans a
            // second time even with idle workers, land, inputs and funded
            // payroll. Prices still steer profitable
            // orders; actual output remains limited by all those resources.
            // Wave 7-B: named plants stop once this same physical stock target
            // is filled. Background workshops formerly kept producing above it
            // (up to 3.5 targets), including against unpaid household demand.
            // Keep the existing smooth response and profit incentive, but neither
            // may manufacture stock beyond the remaining recipe-level gap.
            let stock_gap = process.outputs.iter().map(|&(j, qty)| {
                ((goods[j].target_stock_days.max(1.) * requirements[j]
                    - rows[j].inventory).max(0.)) / qty
            }).fold(0., f64::max);
            let mut batches = (orders * margin.sqrt()).min(stock_gap);
            if process.inputs.is_empty() {
                let (primary, units) = process.outputs[0];
                batches = batches.min(
                    resources.capacity(primary, process.hours / (capacity * units), None) / units,
                );
            }
            let hours = batches * process.hours / capacity;
            *plan = (batches, hours);
            labor += hours;
            payroll += VALUE_ADDED_LABOR_SHARE * batches * (revenue - cost).max(0.);
            for &(j, q) in &process.inputs {
                requirements[j] += batches * q;
            }
        }
        let labor_share = if labor > 0. {
            ((pop.hours - plant_hours).max(0.) / labor).min(1.)
        } else {
            0.
        };
        let share = if payroll > 0. {
            labor_share.min((self.producer_cash - plant_wages).max(0.) / payroll)
        } else {
            labor_share
        };
        if let Some(observation) = observation {
            observation.planned_payroll = payroll;
            observation.planned_hours = labor;
            observation.labor_share = labor_share;
            observation.execution_share = share;
            observation.payroll_cash = (self.producer_cash - plant_wages).max(0.);
        }
        let mut input_orders = vec![0.; goods.len()];
        let mut inputs_used = vec![0.; goods.len()];
        self.worked_hours = plant_hours;
        let mut wages = 0.;
        for (process, (batches, hours)) in catalog.processes.iter().zip(plans) {
            if batches <= 0. {
                continue;
            }
            let mut actual = batches * share;
            for &(i, q) in &process.inputs {
                input_orders[i] += batches * share * q;
                actual = actual.min(rows[i].inventory / q);
            }
            if process.inputs.is_empty() {
                let (primary, units) = process.outputs[0];
                actual =
                    resources.extract(primary, actual * units, hours / (batches * units), None)
                        / units;
            }
            if actual <= 0. { continue; }
            let mut added_value = 0.;
            let mut input_cost = 0.;
            for &(i, q) in &process.inputs {
                inputs_used[i] += actual * q;
                input_cost += self.costs_mut().take_stock(&goods[i].commodity_id,
                    rows[i].inventory, actual * q).expect("actual process input is on the shelf");
                rows[i].inventory = (rows[i].inventory - actual * q).max(0.);
                added_value -= actual * q * rows[i].price_centimes as f64;
            }
            let mut output_weights = Vec::with_capacity(process.outputs.len());
            for &(i, q) in &process.outputs {
                rows[i].inventory += actual * q;
                rows[i].produced += actual * q;
                let value = actual * q * rows[i].price_centimes as f64;
                output_weights.push((goods[i].commodity_id.clone(), value));
                added_value += value;
            }
            self.worked_hours += hours * actual / batches;
            // Planning has already funded the work. Clip the floating residue
            // against the same actual till so a cost cannot exceed paid wages.
            let paid = (VALUE_ADDED_LABOR_SHARE * added_value.max(0.))
                .min((self.producer_cash - plant_wages.min(self.producer_cash) - wages).max(0.));
            self.costs_mut().add_output(input_cost + paid, &output_weights)
                .expect("a completed process transfers finite cost to its actual outputs");
            wages += paid;
        }
        self.refresh_cost_balance();
        (wages, input_orders, inputs_used)
    }

    fn settle_class_purchases(
        &mut self,
        goods: &[Commodity],
        rows: &mut [CommodityState],
        needs: &[f64],
        shares: [f64; 5],
        reserved: [f64; 5],
        wages: f64,
        proprietor_income: f64,
    ) -> (Vec<f64>, Vec<f64>, f64) {
        self.initialize_household_accounts(shares);
        let accounts = self.class_accounts.as_mut().unwrap();
        let wages_by_class = [1., 0.85, 1.8, 1.5, 1.];
        let sales_by_class = [0.18, 1.8, 0.55, 7., 1.];
        let labor_weights = std::array::from_fn::<_, 5, _>(|c| shares[c] * wages_by_class[c]);
        let owner_weights = std::array::from_fn::<_, 5, _>(|c| shares[c] * sales_by_class[c]);
        let labor_total: f64 = labor_weights.iter().sum();
        let owner_total: f64 = owner_weights.iter().sum();
        let gross_income = wages + proprietor_income;
        let net_share = if gross_income > 0. { self.income / gross_income } else { 0. };
        // Normalize each funded source separately. Combining raw weights first
        // changed the labor/owner cash split with the local class composition,
        // including the explicit 72/28 split of earned transport service.
        for (c, a) in accounts.iter_mut().enumerate() {
            let labor_income = if labor_total > 0. { wages * labor_weights[c] / labor_total } else { 0. };
            let owner_income = if owner_total > 0. { proprietor_income * owner_weights[c] / owner_total } else { 0. };
            a.income = net_share * (labor_income + owner_income);
            a.cash += a.income;
            a.spending = 0.;
        }
        let class_needs = std::array::from_fn::<_, 5, _>(|c| {
            let mut basket: Vec<_> = needs.iter().map(|q| q * shares[c]).collect();
            let shelf: Vec<_> = rows.iter().map(|r| r.inventory * shares[c]).collect();
            affordable_staples(goods, rows, &mut basket, &shelf, (accounts[c].cash - reserved[c]).max(0.));
            basket
        });
        // The old native market stores doubles. Quantize once at this boundary;
        // all new demand, budgets, stock allocation and payments are integer.
        // Keep existing sub-centime / sub-milli residues in their original owner.
        use crate::formal_household::demand::{self, Account, Good, Tier};
        let quantize = |value: f64| value.floor().clamp(0., MAX_AMOUNT as f64) as u64;
        let fixed_goods: Vec<_> = goods.iter().zip(rows.iter()).map(|(g, r)| Good {
            tier: demand::tier(&g.commodity_id).unwrap_or(Tier::Affluent),
            staple: staple(&g.commodity_id),
            price: r.price_centimes.max(1) as u64,
            reference_price: g.base_price_centimes.max(1) as u64,
        }).collect();
        let baskets = class_needs.map(|basket| basket.into_iter().map(|q| quantize(q * 1000.)).collect());
        let basic: [u64;5] = std::array::from_fn(|c| fixed_goods.iter().zip(&baskets[c])
            .filter(|(g,_)| g.tier == Tier::Survival)
            .fold(0u64, |sum,(g,&q)| sum.saturating_add(demand::expense(q,g.price))));
        let mut stock: Vec<_> = rows.iter().map(|r| available_milli(r.inventory)).collect();
        let mut fixed_accounts = std::array::from_fn(|c| Account {
            cash: quantize((accounts[c].cash - reserved[c]).max(0.)),
            income: quantize(accounts[c].income), spending: 0,
        });
        let purchases = demand::settle(&fixed_goods, &baskets, &mut stock, &mut fixed_accounts);
        let costs = self.production_costs.as_mut().expect("income settlement initializes cost book");
        for (i, row) in rows.iter_mut().enumerate() {
            let bought = purchases.bought[i] as f64 / 1000.;
            costs.cash_sale(&goods[i].commodity_id, row.inventory, bought)
                .expect("households only buy the available physical shelf");
            row.inventory -= bought;
        }
        for (c, (a, fixed)) in accounts.iter_mut().zip(fixed_accounts).enumerate() {
            a.basic_cost_centimes = Some(basic[c]);
            a.spending = fixed.spending as f64;
            a.cash -= a.spending;
        }
        let bought = purchases.bought.into_iter().map(|q| q as f64 / 1000.).collect();
        let demand = purchases.demand.into_iter().map(|q| q as f64 / 1000.).collect();
        self.household_cash = accounts.iter().map(|a| a.cash).sum();
        let spending = accounts.iter().map(|a| a.spending).sum();
        self.refresh_cost_balance();
        (demand, bought, spending)
    }
}

/// Quantize physical stock conservatively. A floating multiplication can round
/// a value just below an integer milli-unit up to that integer (for example
/// next_down(0.117) * 1000 == 117). Keep that remainder with its current owner;
/// never sell more than the original shelf and then hide a negative balance.
pub(super) fn available_milli(inventory: f64) -> u64 {
    let mut milli = (inventory * 1000.).floor().clamp(0., MAX_AMOUNT as f64) as u64;
    while milli > 0 && milli as f64 / 1000. > inventory {
        milli -= 1;
    }
    milli
}

fn essential(id: &str) -> bool {
    staple(id) || matches!(id, "salt" | "coal" | "timber" | "clothing")
}

#[cfg(test)]
mod production_planning_tests {
    use super::*;
    use std::sync::Arc;

    fn bakery(industry: u64, hours: f64, cash: f64, flour: f64) -> (f64, f64, f64) {
        let mut catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry, minerals: [100; 5],
        })])).unwrap();
        let bread = catalog.indexes["bread"];
        catalog.processes.retain(|p| p.outputs[0].0 == bread);
        assert_eq!(catalog.processes.len(), 1);
        let mut rows: Vec<_> = catalog.commodities.iter().map(|g| CommodityState {
            price_centimes: g.base_price_centimes,
            inventory: if g.commodity_id == "flour" { flour }
                else if g.commodity_id == "coal" { 1_000. } else { 0. },
            ..CommodityState::default()
        }).collect();
        let mut market = LocalMarket {
            relief_food: BTreeMap::new(), unit: "fixture".into(), goods: BTreeMap::new(),
            input_orders: BTreeMap::new(), export_bids: BTreeMap::new(), producer_cash: cash, unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(),
            receipts_due: 0, transport_income_pending: 0, household_cash: 0., class_accounts: None, residents_served: 0.,
            worked_hours: 0., income: 0., sales: 0., nutrition: 1., satisfaction: 1.,
            famine_deaths: 0, demographic_remainders: BTreeMap::new(),
        };
        let pop = LocalInputs {
            resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 0., classes: [0.; 5], reserved_household_cash: [0.; 5], hours,
            basket: BTreeMap::new(), technology: Productivity::default(),
        };
        let mut orders = vec![0.; rows.len()];
        orders[bread] = 100.;
        let (wages, _, _) = market.produce(&catalog, &pop, &mut rows, &orders, 0., 0.);
        (rows[bread].produced, market.worked_hours, wages)
    }

    #[test]
    fn substitute_forecast_obeys_real_extraction_hours_and_counts_completed_output_once() {
        let catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry: 10, minerals: [100; 5],
        })])).unwrap();
        let coal = catalog.indexes["coal"];
        let timber = catalog.indexes["timber"];
        let registry = serde_json::from_str(include_str!(
            "../../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let opening = resources::ResourceOpening::load(&catalog, &registry).unwrap();
        let slot = opening.districts.values().find(|slot|
            slot.supports_working_capacity(coal, 1_000) && slot.supports_working_capacity(timber, 1)).unwrap();
        let slots = Arc::new(resources::Catchment::from(vec![Arc::clone(slot)]));
        let resource_day = resources::ResourceDay::new(&slots, 365, 1. / 365., &BTreeMap::new(), |_| true);
        let pop = LocalInputs {
            hours: resource_day.available_labor_hours(), resources: resource_day,
            people: 0., classes: [0.; 5], reserved_household_cash: [0.; 5],
            basket: BTreeMap::new(), technology: Productivity::default(),
        };
        let mut rows: Vec<_> = catalog.commodities.iter().map(|good| CommodityState {
            price_centimes: good.base_price_centimes, ..CommodityState::default()
        }).collect();
        rows[coal].inventory = 10.;
        rows[coal].produced = 10.; // already physically on the shelf
        let process = catalog.processes.iter().find(|p| p.outputs[0].0 == coal).unwrap();
        let productivity = process.productivity(&catalog.commodities[coal],
            &catalog.countries["fixture"], pop.technology);
        let hours_per_tonne = process.hours / (productivity * process.outputs[0].1);
        assert!(hours_per_tonne > 1.);
        let obtainable = pop.resources.capacity(coal, hours_per_tonne, None);
        let forecast = physical_forecast(&catalog, "fixture", &pop, &rows, 0.);
        assert!((forecast[coal] - 10. - obtainable).abs() < 1e-8);
        assert!(obtainable < pop.resources.capacity(coal, 1., None));
        let exhausted = physical_forecast(&catalog, "fixture", &pop, &rows, pop.hours);
        assert_eq!(exhausted[coal], 10., "registered plants already spent the workday");
        assert_eq!(exhausted[timber], rows[timber].inventory);

        let mut heat = vec![0.; rows.len()];
        heat[coal] = forecast[coal] + forecast[timber] / 4.;
        let original = heat[coal];
        substitute(&catalog, &rows, &mut heat, &forecast);
        assert!(heat[coal] < original && heat[timber] > 0.,
            "a constrained coal shift must allow a physically obtainable wood substitute");
    }

    #[test]
    fn named_and_background_cotton_producers_share_a_physical_replenishment_target() {
        use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY, formal_ledger::Ledger};
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let plant = world.industrial_plants().find(|(plant,_)| plant.recipe == "cotton_mill").unwrap().0.clone();
        let center = world.credit_center(&plant).unwrap();
        let country = &world.macro_economy().inputs.countries[&plant.polity];
        let mut catalog = MarketInputs::load(BTreeMap::from([(plant.polity.clone(), CountryInputs {
            income: country.income, confidence: country.confidence, agriculture: country.agriculture,
            industry: country.industry, minerals: country.minerals,
        })])).unwrap();
        // Isolate the two existing producers of the real published cotton recipe.
        // The market, named factory, inputs, yields and payment paths stay native.
        assert_eq!(plant.outputs.len(), 1);
        let (good, &milli_per_batch) = plant.outputs.iter().next().unwrap();
        let output = catalog.indexes[good];
        catalog.processes.retain(|p| p.outputs[0].0 == output);
        assert_eq!(catalog.processes.len(), 1);
        let quantity = milli_per_batch as f64 / 1000.;
        let target = catalog.commodities[output].target_stock_days * quantity;
        let catalog = Arc::new(catalog);
        let mut economy = MacroEconomy::initialize(Arc::clone(&catalog), world.population().totals());
        let mut node = world.macro_economy().local[&center].clone();
        node.producer_cash = 1_000_000.;
        node.household_cash = 0.;
        node.class_accounts = None;
        node.receipts_due = 0;
        node.sales = 0.;
        node.input_orders.clear();
        node.export_bids.clear();
        for g in &catalog.commodities {
            node.goods.insert(g.commodity_id.clone(), CommodityState {
                price_centimes: g.base_price_centimes, ..CommodityState::default()
            });
        }
        for input in plant.inputs.keys() { node.goods.get_mut(input).unwrap().inventory = 1_000.; }
        let row = node.goods.get_mut(good).unwrap();
        row.inventory = target;
        row.demanded = quantity;
        row.price_centimes *= 4; // A high margin must not override a full physical shelf.
        economy.markets.get_mut(&plant.polity).unwrap().commodities = node.goods.clone();
        economy.local.insert(center.clone(), node.clone());
        economy.last_settlement_hour = 24;
        let pop = LocalInputs {
            resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 0., classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
            hours: 10_000_000., basket: BTreeMap::new(), technology: Productivity::default(),
        };
        let mut orders = vec![0.; catalog.commodities.len()];
        orders[output] = quantity;
        let rows: Vec<_> = catalog.commodities.iter().map(|g| node.goods[&g.commodity_id]).collect();
        let mut full_rows = rows.clone();
        let mut full = node.clone();
        let (wages, _, used) = full.produce(&catalog, &pop, &mut full_rows, &orders, 0., 0.);
        assert_eq!((full_rows[output].produced, wages, full.worked_hours), (0., 0., 0.));
        assert!(used.iter().all(|q| *q == 0.));
        assert!(full_rows.iter().zip(&rows).all(|(after,before)| after.inventory == before.inventory));

        let mut short_rows = rows.clone();
        let gap = quantity / 4.;
        short_rows[output].inventory -= gap;
        let mut short = node.clone();
        let (wages, _, used) = short.produce(&catalog, &pop, &mut short_rows, &orders, 0., 0.);
        assert!((short_rows[output].produced-gap).abs() < 1e-8);
        assert!((short_rows[output].inventory-target).abs() < 1e-8);
        assert!(wages > 0. && short.worked_hours > 0.);
        for (input, per_batch) in &plant.inputs {
            let i = catalog.indexes[input];
            let consumed = *per_batch as f64 / 1000. / 4.;
            assert!((rows[i].inventory-short_rows[i].inventory-consumed).abs() < 1e-8);
            assert!((used[i]-consumed).abs() < 1e-8);
        }

        let mut ledger = Ledger::initialize_people([("person:cotton_customer", 1_000_000)]).unwrap();
        ledger.open_firm(&plant.firm(), &plant.account(), 0).unwrap();
        let market = economy.markets[&plant.polity].id.clone();
        let cash_total = |economy: &MacroEconomy, ledger: &Ledger| {
            ledger.cash_conservation().0 as f64 + economy.local[&center].producer_cash
                + economy.local[&center].household_cash + economy.markets[&plant.polity].gold_reserve_units
        };
        let total = cash_total(&economy, &ledger);
        let prior = plant.inputs.iter().map(|(id,q)| plant.remaining_material_milli(id,0)/q).max().unwrap()+1;
        assert_eq!(economy.process_industrial_materials(&plant, &center, prior, 1,
            plant.workers_per_batch, &mut ledger, MINUTES_PER_DAY).unwrap(), 0);

        // A real paid sale clears one batch. It is the only stock withdrawal that
        // creates the next day's named restocking gap; the sale adds no demand or inventory.
        let cash = ledger.cash_conservation();
        let (_, bill) = economy.credit_purchase(&plant.polity, &center, good, milli_per_batch, |amount| {
            ledger.buy_from_market("person:cotton_customer", &market, "cotton_sale", amount, MINUTES_PER_DAY)
        }).unwrap();
        assert_eq!(ledger.cash_conservation(), cash);
        assert_eq!(economy.local[&center].receipts_due, bill);
        assert!((economy.local[&center].goods[good].inventory-target+quantity).abs() < 1e-8);
        assert_eq!(economy.process_industrial_materials(&plant, &center, prior, 1,
            plant.workers_per_batch, &mut ledger, 2*MINUTES_PER_DAY).unwrap(), 1);
        assert_eq!(economy.industrial_output_milli[&center][good], milli_per_batch);

        // Native local settlement places the named output on the shared shelf
        // before the background producer makes its own replenishment decision.
        economy.settle_local_markets(&BTreeMap::from([(center.clone(),pop)]));
        let row = economy.local[&center].goods[good];
        assert!((row.produced-quantity).abs() < 1e-8, "the background must not refill the same gap twice");
        assert!((row.inventory-target).abs() < 1e-8);
        assert_eq!(economy.local[&center].worked_hours, (plant.workers_per_batch*8) as f64);
        for (input, per_batch) in &plant.inputs {
            assert!((economy.local[&center].goods[input].inventory
                - (1_000.-*per_batch as f64/1000.)).abs() < 1e-8);
            assert_eq!(economy.markets[&plant.polity].commodities[input].inventory,
                economy.local[&center].goods[input].inventory);
        }
        assert!((cash_total(&economy,&ledger)-total).abs() < 1e-6);
        let (cash,budget) = ledger.cash_conservation();
        assert_eq!(cash,budget);
    }

    #[test]
    fn idle_labor_can_fill_funded_orders_without_a_second_productivity_haircut() {
        let efficient = bakery(100, 10_000_000., 1_000_000., 1_000.);
        let slower = bakery(10, 10_000_000., 1_000_000., 1_000.);
        // Both fill 100 ordered tonnes plus the existing 40% empty-shelf buffer.
        assert!((efficient.0 - 140.).abs() < 1e-8);
        assert!((slower.0 - efficient.0).abs() < 1e-8);
        assert!((slower.1 / efficient.1 - 10.).abs() < 1e-8);
        assert!((slower.2 - efficient.2).abs() < 1e-8);

        // Scarcity is retained: no inputs/no payroll means no free output, and
        // half the required real working hours produces only half the batches.
        assert_eq!(bakery(10, 10_000_000., 1_000_000., 0.).0, 0.);
        assert_eq!(bakery(10, 10_000_000., 0., 1_000.).0, 0.);
        let labor_limited = bakery(10, slower.1 / 2., 1_000_000., 1_000.);
        assert!((labor_limited.0 - slower.0 / 2.).abs() < 1e-8);
        let cash_limited = bakery(10, 10_000_000., slower.2 / 2., 1_000.);
        assert!((cash_limited.0 - slower.0 / 2.).abs() < 1e-8);
    }
}


#[cfg(test)]
mod investment_demand_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn paid_business_orders_replenish_once_without_becoming_household_or_upstream_demand() {
        let mut catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry: 100, minerals: [100; 5],
        })])).unwrap();
        let machinery = catalog.indexes["machinery"];
        catalog.processes.retain(|p| p.outputs[0].0 == machinery);
        assert_eq!(catalog.processes.len(), 1);
        let mut rows: Vec<_> = catalog.commodities.iter().map(|g| CommodityState {
            price_centimes: g.base_price_centimes,
            inventory: if matches!(g.commodity_id.as_str(), "steel" | "copper" | "coal") { 1_000. } else { 0. },
            ..CommodityState::default()
        }).collect();
        let mut market = LocalMarket {
            relief_food: BTreeMap::new(), unit: "fixture".into(), goods: BTreeMap::new(),
            input_orders: BTreeMap::new(), export_bids: BTreeMap::new(), producer_cash: 1_000_000., unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(),
            receipts_due: 0, transport_income_pending: 0, household_cash: 0., class_accounts: None, residents_served: 0.,
            worked_hours: 0., income: 0., sales: 0., nutrition: 1., satisfaction: 1.,
            famine_deaths: 0, demographic_remainders: BTreeMap::new(),
        };
        let pop = LocalInputs {
            resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 0., classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
            hours: 10_000_000., basket: BTreeMap::new(), technology: Productivity::default(),
        };
        let paid = BTreeMap::from([("machinery".into(), 1.), ("steel".into(), 3.)]);
        market.settle(&catalog, &pop, &mut rows, &BTreeMap::new(), 0., 0., BTreeMap::new(), &paid);
        assert!((rows[machinery].produced - 1.4).abs() < 1e-8,
            "one paid machine plus the existing empty-shelf buffer drives a real recipe");
        assert_eq!(rows[machinery].demanded, 0., "households did not buy machinery");
        assert_eq!(rows[machinery].exports, 0., "domestic investment is not an export");
        assert!(!market.input_orders.contains_key("machinery"));
        assert!((market.input_orders["steel"] - 4.2).abs() < 1e-8,
            "only the recipe's 3 x 1.4 tonnes persist as ordinary input orders, not the extra paid three");
        assert!(rows[machinery].price_centimes >= catalog.commodities[machinery].base_price_centimes);
        assert!((market.producer_cash + market.household_cash - 1_000_000.).abs() < 1e-8);

        market.settle(&catalog, &pop, &mut rows, &BTreeMap::new(), 0., 0., BTreeMap::new(), &BTreeMap::new());
        assert_eq!(rows[machinery].produced, 0., "a used business order cannot replay on the next day");
        assert!(!market.input_orders.contains_key("machinery"));
        assert!(!market.input_orders.contains_key("steel"));
    }
}

#[cfg(test)]
mod migration_cash_tests {
    use super::*;

    #[test]
    fn household_fixed_point_sales_keep_fractional_stock_without_negative_tail() {
        for milli in [117u64, 203, 234] {
            let exact = milli as f64 / 1000.;
            let original = f64::from_bits(exact.to_bits() - 1);
            assert!((original * 1000.).floor() as u64 >= milli - 1);
            assert_eq!(available_milli(original), milli - 1);
            let mut market = LocalMarket {
                relief_food: BTreeMap::new(), unit: "fixture".into(), goods: BTreeMap::new(),
                input_orders: BTreeMap::new(), export_bids: BTreeMap::new(), producer_cash: 0., unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(),
                receipts_due: 0, transport_income_pending: 0, household_cash: 1_000.,
                class_accounts: None, residents_served: 1., worked_hours: 0., income: 0.,
                sales: 0., nutrition: 1., satisfaction: 1., famine_deaths: 0,
                demographic_remainders: BTreeMap::new(),
            };
            let coal = Commodity {
                commodity_id: "coal".into(), name_zh: "煤".into(), category: "fuel".into(),
                unit_name_zh: "吨".into(), unit_mass_kg: 1000, base_price_centimes: 100,
                base_daily_units_per_million: 1., income_elasticity_bp: 0,
                international_liquidity_units: 0, trade_class: "bulk".into(), target_stock_days: 1.,
            };
            let mut rows = [CommodityState { inventory: original, price_centimes: 100,
                ..CommodityState::default() }];
            let (_, bought, spent) = market.settle_class_purchases(&[coal], &mut rows,
                &[1.], [1., 0., 0., 0., 0.], [0.; 5], 0., 0.);
            assert_eq!(bought, [(milli - 1) as f64 / 1000.]);
            assert!(rows[0].inventory >= 0.);
            assert!(bought[0] <= original);
            assert_eq!(rows[0].inventory + bought[0], original);
            assert_eq!(market.household_cash + spent, 1_000.);
        }
    }

    #[test]
    fn household_purchases_cannot_spend_departed_families_savings() {
        let mut market = LocalMarket {
            relief_food: BTreeMap::new(),
            unit: "fixture".into(), goods: BTreeMap::new(), input_orders: BTreeMap::new(), export_bids: BTreeMap::new(),
            producer_cash: 0., unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(), receipts_due: 0, transport_income_pending: 0, household_cash: 100., class_accounts: None,
            residents_served: 1., worked_hours: 0., income: 0., sales: 0., nutrition: 1., satisfaction: 1.,
            famine_deaths: 0, demographic_remainders: BTreeMap::new(),
        };
        let coal = Commodity {
            commodity_id: "coal".into(), name_zh: "煤".into(), category: "fuel".into(), unit_name_zh: "吨".into(),
            unit_mass_kg: 1000, base_price_centimes: 100, base_daily_units_per_million: 1., income_elasticity_bp: 0,
            international_liquidity_units: 0, trade_class: "bulk".into(), target_stock_days: 1.,
        };
        let mut stock = [CommodityState { inventory: 1., price_centimes: 100, ..CommodityState::default() }];
        let (_, bought, spent) = market.settle_class_purchases(&[coal], &mut stock, &[1.], [1., 0., 0., 0., 0.], [40., 0., 0., 0., 0.], 0., 0.);
        assert_eq!(bought, [0.6]);
        assert_eq!(spent, 60.);
        assert_eq!(market.household_cash, 40.);
        assert_eq!(market.class_accounts.unwrap()[0].cash, 40.);
        assert_eq!(stock[0].inventory, 0.4);
    }
}

impl MacroEconomy {
    pub(crate) fn is_staple(&self, good: &str) -> bool { staple(good) }
    pub(crate) fn relief_limit(&self, center: &str, good: &str) -> i64 {
        if !staple(good) { return 0; }
        self.local_good(center, good).map_or(0, |r| {
            (r.unmet.min(r.inventory).max(0.) * 1000.).floor().min(1_000_000_000.) as i64
        })
    }

    /// Distribute a paid lot against the current day's unfilled household meals.
    /// The statistical sale already removed this stock. Amend the same day's
    /// ten-day moving averages by just the incremental fulfilled share.
    pub(crate) fn distribute_relief(&mut self, unit: &str, center: &str, good: &str, milli: i64,
        pay: impl FnOnce(i64) -> io::Result<()>) -> io::Result<(i64,i64)> {
        if milli <= 0 || milli > self.relief_limit(center,good) {
            return Err(invalid("relief exceeds existing staple stock or unsettled household meals"));
        }
        let bill = self.credit_purchase(unit, center, good, milli, pay)?;
        let delivered = milli as f64 / 1000.;
        let node = self.local.get_mut(center).unwrap();
        let item = &self.inputs.commodities[self.inputs.indexes[good]];
        let mut food_target = 0.;
        let mut basic_target = 0.;
        for g in &self.inputs.commodities {
            let demand = node.goods[&g.commodity_id].demanded;
            food_target += demand * energy(&g.commodity_id) * f64::from(g.unit_mass_kg);
            if essential(&g.commodity_id) { basic_target += demand * g.base_price_centimes as f64; }
        }
        if food_target > 0. {
            node.nutrition = (node.nutrition + delivered * energy(good) * f64::from(item.unit_mass_kg) / food_target / 10.).min(1.);
        }
        if basic_target > 0. && essential(good) {
            node.satisfaction = (node.satisfaction + delivered * item.base_price_centimes as f64 / basic_target / 10.).min(1.);
        }
        let domestic = self.markets.get_mut(unit).unwrap().commodities.get_mut(good).unwrap();
        for row in [node.goods.get_mut(good).unwrap(), domestic] {
            row.consumed += delivered;
            row.unmet = (row.unmet - delivered).max(0.);
        }
        Ok(bill)
    }
}

#[cfg(test)]
mod physical_scarcity_price_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn unsold_stock_does_not_turn_poverty_into_a_scarcity_premium() {
        let catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry: 100, minerals: [100; 5],
        })])).unwrap();
        let coal = catalog.indexes["coal"];
        let base = catalog.commodities[coal].base_price_centimes;
        let settle = |inventory: f64, cash: f64, household: f64, industrial: f64| {
            let mut rows: Vec<_> = catalog.commodities.iter().map(|good| CommodityState {
                price_centimes: good.base_price_centimes,
                inventory: if good.commodity_id == "coal" { inventory } else { 0. },
                ..CommodityState::default()
            }).collect();
            let mut market = LocalMarket {
                relief_food: BTreeMap::new(), unit: "fixture".into(), goods: BTreeMap::new(),
                input_orders: BTreeMap::new(), export_bids: BTreeMap::new(), producer_cash: 0., unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(),
                receipts_due: 0, transport_income_pending: 0, household_cash: cash, class_accounts: None, residents_served: 0.,
                worked_hours: 0., income: 0., sales: 0., nutrition: 1., satisfaction: 1.,
                famine_deaths: 0, demographic_remainders: BTreeMap::new(),
            };
            let pop = LocalInputs {
                resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
                people: 100., classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
                hours: 0., basket: BTreeMap::from([("coal".into(), household)]),
                technology: Productivity::default(),
            };
            let materials = if industrial > 0. {
                BTreeMap::from([("coal".into(), [industrial, 0.])])
            } else { BTreeMap::new() };
            let (commission, tax) = market.settle(&catalog, &pop, &mut rows,
                &BTreeMap::new(), 0., 0., materials, &BTreeMap::new());
            assert!((market.producer_cash + market.household_cash + commission + tax - cash).abs() < 1e-8);
            assert_eq!(rows[coal].produced, 0., "zero labor and resources cannot create fuel");
            assert!((rows[coal].inventory + rows[coal].consumed - inventory).abs() < 1e-8);
            rows[coal]
        };
        let stock = 30. * catalog.commodities[coal].target_stock_days;
        let poor = settle(stock, 0., 10., 0.);
        assert_eq!(poor.unmet, 10., "unaffordable heating remains a real household deficit");
        assert_eq!(poor.consumed, 0.);
        assert!(poor.price_centimes < base, "surplus shelves must not raise prices because the buyer has no money");
        let empty = settle(0., 10_000., 10., 0.);
        assert_eq!(empty.unmet, 10.);
        assert!(empty.price_centimes > base, "a genuine empty shelf retains its scarcity response");

        // Six household and six factory units compete for eight on the shelf.
        // They have the same aggregate physical shortfall as twelve household
        // units, not two independent claims that each reuse the same eight.
        let mixed = settle(8., 0., 6., 6.);
        let single = settle(8., 0., 12., 0.);
        let covered = settle(12., 0., 6., 6.);
        assert_eq!(mixed.price_centimes, single.price_centimes);
        assert!(mixed.price_centimes > covered.price_centimes);
    }
}


#[cfg(test)]
mod income_distribution_tests {
    use super::*;
    use std::sync::Arc;

    fn market(cash: f64, sales: f64) -> LocalMarket {
        LocalMarket {
            relief_food: BTreeMap::new(), unit: "fixture".into(), goods: BTreeMap::new(),
            input_orders: BTreeMap::new(), export_bids: BTreeMap::new(),
            producer_cash: cash, unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(), receipts_due: 0, transport_income_pending: 0,
            household_cash: 0., class_accounts: None, residents_served: 100.,
            worked_hours: 0., income: 0., sales, nutrition: 1., satisfaction: 1.,
            famine_deaths: 0, demographic_remainders: BTreeMap::new(),
        }
    }

    #[test]
    fn funded_bakery_wages_precede_optional_draws_without_changing_cash_or_recipe_inputs() {
        let mut catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry: 100, minerals: [100; 5],
        })])).unwrap();
        let bread = catalog.indexes["bread"];
        catalog.processes.retain(|process| process.outputs[0].0 == bread);
        assert_eq!(catalog.processes.len(), 1);
        let recipe = &catalog.processes[0];
        assert_eq!(recipe.outputs.len(), 1);
        assert!(!recipe.inputs.is_empty());
        let materials = recipe.inputs.clone();
        let bread_per_batch = recipe.outputs[0].1;
        let value = |items: &[(usize, f64)]| items.iter()
            .map(|&(i, q)| q * catalog.commodities[i].base_price_centimes as f64).sum::<f64>();
        let wage_per_batch = VALUE_ADDED_LABOR_SHARE * (value(&recipe.outputs) - value(&materials));
        assert!(wage_per_batch > 0.);
        // One real recipe's materials, no household purchase orders. The large
        // previous-sales figure is only a draw request, never additional money.
        for cash_batches in [2_f64, 0.5, 0.] {
            let cash = cash_batches * wage_per_batch;
            let mut node = market(cash, 20. * wage_per_batch);
            let mut rows: Vec<_> = catalog.commodities.iter().enumerate().map(|(i, good)| CommodityState {
                price_centimes: good.base_price_centimes,
                inventory: materials.iter().filter(|&&(j, _)| i == j).map(|&(_, q)| q).sum(),
                ..CommodityState::default()
            }).collect();
            let pop = LocalInputs {
                resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
                people: 100., classes: [0.8, 0., 0., 0.2, 0.], reserved_household_cash: [0.; 5],
                hours: 1_000_000., basket: BTreeMap::new(),
                technology: Productivity { tax: 0.1, ..Default::default() },
            };
            let paid_order = BTreeMap::from([("bread".into(), bread_per_batch)]);
            let (commission, tax) = node.settle(&catalog, &pop, &mut rows, &BTreeMap::new(),
                0., 0., BTreeMap::new(), &paid_order);
            let batches = cash_batches.min(1.);
            let actual_wages = batches * wage_per_batch;
            let owner_draw = cash - actual_wages;
            let tolerance = cash.max(1.) * 1e-9;
            assert!((rows[bread].produced - batches * bread_per_batch).abs() < 1e-8);
            assert!((rows[bread].inventory - rows[bread].produced).abs() < 1e-8);
            for &(i, quantity) in &materials {
                assert!((rows[i].inventory - quantity * (1. - batches)).abs() < 1e-8);
            }
            assert_eq!(node.worked_hours > 0., batches > 0.);
            assert!(rows.iter().all(|row| row.consumed == 0.));
            assert_eq!(commission, 0.);
            assert!(node.producer_cash >= 0.);
            assert!((node.producer_cash + node.household_cash + tax - cash).abs() < tolerance);
            assert!((tax - 0.1 * cash).abs() < tolerance);
            assert!((node.income - 0.9 * cash).abs() < tolerance);
            let accounts = node.class_accounts.unwrap();
            // Each source retains its amount. Labor's class weights are 8:3;
            // owners' are 18:175. With only half a payroll in cash, production
            // itself halves and no optional draw can take its remaining wage.
            let manual = 0.9 * (actual_wages * 8. / 11. + owner_draw * 18. / 193.);
            assert!((accounts[0].income - manual).abs() < tolerance);
            assert!((accounts[3].income - (0.9 * cash - manual)).abs() < tolerance);
            assert!(accounts.iter().enumerate().all(|(i, a)| i == 0 || i == 3 || a.income == 0.));
        }
    }

    #[test]
    fn realized_inventory_sales_pay_income_on_idle_days_once_without_spending_old_capital() {
        let catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry: 100, minerals: [100; 5],
        })])).unwrap();
        let bread = catalog.indexes["bread"];
        let price = catalog.commodities[bread].base_price_centimes as f64;
        let opening_stock = 10.;
        let retained_capital = 1_000.;
        let mut node = market(retained_capital, 0.);
        node.household_cash = price;
        let mut rows: Vec<_> = catalog.commodities.iter().enumerate().map(|(i, good)| CommodityState {
            price_centimes: good.base_price_centimes,
            inventory: if i == bread { opening_stock } else { 0. },
            ..CommodityState::default()
        }).collect();
        let mut pop = LocalInputs {
            resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
            people: 100., classes: [0.8, 0., 0., 0.2, 0.], reserved_household_cash: [0.; 5],
            hours: 1_000_000., basket: BTreeMap::from([("bread", 1.)]),
            technology: Productivity { tax: 0.1, ..Default::default() },
        };
        assert!(opening_stock - 1. > catalog.commodities[bread].target_stock_days);

        // Day one sells one actual unit of old stock. A full shelf needs no new
        // batch despite available labor; the household's payment is the sole
        // source of the recorded sales, not a manually inserted income claim.
        let (commission, first_tax) = node.settle(&catalog, &pop, &mut rows,
            &BTreeMap::new(), 0., 0., BTreeMap::new(), &BTreeMap::new());
        assert_eq!(rows[bread].consumed, 1.);
        assert_eq!(rows[bread].inventory, opening_stock - 1.);
        assert!(rows.iter().all(|row| row.produced == 0.));
        assert_eq!((node.worked_hours, node.income, first_tax), (0., 0., 0.));
        let spent: f64 = node.class_accounts.as_ref().unwrap().iter().map(|a| a.spending).sum();
        assert_eq!(spent, price);
        assert!((commission - 0.02 * price).abs() < 1e-9);
        let paid_sales = price - commission;
        assert!((node.sales - paid_sales).abs() < 1e-9);
        assert!((node.producer_cash - retained_capital - paid_sales).abs() < 1e-9);
        assert!(node.household_cash.abs() < 1e-9);
        let total_cash = retained_capital + price;
        assert!((node.producer_cash + node.household_cash + commission - total_cash).abs() < 1e-9);

        // A departure can leave this paid stock-sale receipt behind. Neither
        // an absent anonymous population nor absent class weights may turn the
        // real cash into tax or income with no recipient.
        for (people, classes) in [(0., pop.classes), (pop.people, [0.; 5])] {
            let mut departed = node.clone();
            let mut idle_rows = rows.clone();
            let absent = LocalInputs {
                resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
                people, classes, reserved_household_cash: [0.; 5],
                hours: 0., basket: BTreeMap::new(),
                technology: Productivity { tax: 0.1, ..Default::default() },
            };
            let payments = departed.settle(&catalog, &absent, &mut idle_rows,
                &BTreeMap::new(), 0., 0., BTreeMap::new(), &BTreeMap::new());
            assert_eq!(payments, (0., 0.));
            assert_eq!((departed.worked_hours, departed.income), (0., 0.));
            assert!((departed.producer_cash - node.producer_cash).abs() < 1e-9);
            assert_eq!(departed.household_cash, node.household_cash);
            assert!(departed.class_accounts.as_ref().unwrap().iter().all(|a| a.income == 0.));
            assert!(idle_rows.iter().all(|row| row.produced == 0. && row.consumed == 0.));
            assert_eq!(idle_rows[bread].inventory, opening_stock - 1.);
            assert!((departed.producer_cash + departed.household_cash + commission - total_cash).abs() < 1e-9);
        }

        // Day two has no further orders or production. Pay only the previous
        // realized receipt, with the existing owner weights and 10% tax.
        pop.basket.clear();
        let (second_commission, second_tax) = node.settle(&catalog, &pop, &mut rows,
            &BTreeMap::new(), 0., 0., BTreeMap::new(), &BTreeMap::new());
        let net_draw = 0.9 * paid_sales;
        assert_eq!((node.worked_hours, second_commission, node.sales), (0., 0., 0.));
        assert!(rows.iter().all(|row| row.produced == 0. && row.consumed == 0.));
        assert_eq!(rows[bread].inventory, opening_stock - 1.);
        assert!((second_tax - 0.1 * paid_sales).abs() < 1e-9);
        assert!((node.producer_cash - retained_capital).abs() < 1e-9);
        assert!((node.income - net_draw).abs() < 1e-9);
        assert!((node.household_cash - net_draw).abs() < 1e-9);
        let accounts = node.class_accounts.as_ref().unwrap();
        // These are owner-income weights 18:175, not new production wages.
        assert!((accounts[0].income - net_draw * 18. / 193.).abs() < 1e-9);
        assert!((accounts[3].income - net_draw * 175. / 193.).abs() < 1e-9);
        assert!((node.producer_cash + node.household_cash + commission + second_tax - total_cash).abs() < 1e-9);

        // Day three cannot pay the same sale again or distribute old working
        // capital merely because it still sits in the producer account.
        let third = node.settle(&catalog, &pop, &mut rows,
            &BTreeMap::new(), 0., 0., BTreeMap::new(), &BTreeMap::new());
        assert_eq!(third, (0., 0.));
        assert_eq!((node.worked_hours, node.income, node.sales), (0., 0., 0.));
        assert!((node.producer_cash - retained_capital).abs() < 1e-9);
        assert!((node.household_cash - net_draw).abs() < 1e-9);
        assert!(node.class_accounts.as_ref().unwrap().iter().all(|a| a.income == 0.));
        assert!(rows.iter().all(|row| row.produced == 0. && row.consumed == 0.));
        assert_eq!(rows[bread].inventory, opening_stock - 1.);
        assert!((node.producer_cash + node.household_cash + commission + second_tax - total_cash).abs() < 1e-9);
    }

    #[test]
    fn a_single_income_source_keeps_existing_weights_and_household_savings() {
        for (wages, owner, manual) in [
            (100., 0., 90. * 8. / 11.),
            (0., 100., 90. * 18. / 193.),
        ] {
            let mut node = market(0., 0.);
            // The preceding income stage has funded 100 and withheld 10.
            // Existing savings must survive this distribution and empty shelf.
            node.income = 90.;
            node.household_cash = 50.;
            let (requested, bought, spent) = node.settle_class_purchases(&[], &mut [], &[],
                [0.8, 0., 0., 0.2, 0.], [0.; 5], wages, owner);
            assert!(requested.is_empty() && bought.is_empty());
            assert_eq!(spent, 0.);
            let accounts = node.class_accounts.unwrap();
            assert!((accounts[0].income - manual).abs() < 1e-9);
            assert!((accounts[3].income - (90. - manual)).abs() < 1e-9);
            assert!((accounts[0].cash - (40. + manual)).abs() < 1e-9);
            assert!((accounts[3].cash - (10. + 90. - manual)).abs() < 1e-9);
            assert!((node.household_cash - 140.).abs() < 1e-9);
            assert_eq!(node.producer_cash, 0.);
        }
    }
}

#[cfg(test)]
mod transport_income_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn earned_service_cash_survives_save_and_pays_income_and_tax_once_without_new_output() {
        let mut catalog = MarketInputs::load(BTreeMap::from([("fixture".into(), CountryInputs {
            income: 2_200, confidence: 5_000, agriculture: 100, industry: 100, minerals: [100; 5],
        })])).unwrap();
        // Isolate the service-to-household cash bridge. Real routes and their
        // paid/completed legs are tested by transport_earnings; no new goods or
        // hours may be attributed to distributing previously earned income.
        catalog.processes.clear();
        let mut market = LocalMarket {
            relief_food: BTreeMap::new(), unit: "fixture".into(), goods: BTreeMap::new(),
            input_orders: BTreeMap::new(), export_bids: BTreeMap::new(), producer_cash: 0., unrecovered_production_cost: 0., production_costs: Some(Default::default()), paid_replenishment: PaidReplenishment::default(),
            receipts_due: 0, transport_income_pending: 1_000, household_cash: 0.,
            class_accounts: None, residents_served: 100., worked_hours: 0., income: 0.,
            sales: 0., nutrition: 1., satisfaction: 1., famine_deaths: 0,
            demographic_remainders: BTreeMap::new(),
        };
        let saved = serde_json::to_value(&market).unwrap();
        market = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(market.transport_income_pending, 1_000);
        let mut old = saved.clone();
        old.as_object_mut().unwrap().remove("transport_income_pending");
        let legacy: LocalMarket = serde_json::from_value(old).unwrap();
        assert_eq!(legacy.transport_income_pending, 0);
        assert!(serde_json::to_value(&legacy).unwrap().get("transport_income_pending").is_none());
        let inputs = |people| LocalInputs {
            resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
            people, classes: [0.8, 0., 0., 0.2, 0.], reserved_household_cash: [0.; 5],
            hours: 0., basket: BTreeMap::new(),
            technology: Productivity { tax: 0.1, ..Default::default() },
        };
        let mut rows: Vec<_> = catalog.commodities.iter().map(|good| CommodityState {
            price_centimes: good.base_price_centimes, ..Default::default()
        }).collect();
        // No anonymous recipient means retained cash, never silent destruction.
        let empty = market.settle(&catalog, &inputs(0.), &mut rows, &BTreeMap::new(),
            0., 0., BTreeMap::new(), &BTreeMap::new());
        assert_eq!(empty, (0., 0.));
        assert_eq!(market.transport_income_pending, 1_000);
        assert_eq!(market.household_cash, 0.);
        let (commission, tax) = market.settle(&catalog, &inputs(100.), &mut rows, &BTreeMap::new(),
            0., 0., BTreeMap::new(), &BTreeMap::new());
        assert_eq!((commission, tax), (0., 100.));
        assert_eq!(market.transport_income_pending, 0);
        assert!((market.income - 900.).abs() < 1e-9);
        assert!((market.household_cash + market.producer_cash + tax - 1_000.).abs() < 1e-9);
        let accounts = market.class_accounts.unwrap();
        // Paid 720 labor and 280 owner income retain their own amounts before
        // the common 10% tax: labor weights 8/11, 3/11; owner weights 18/193,
        // 175/193. A single normalization used to change the 72/28 source split.
        assert!((accounts[0].income - 494.77531794630244).abs() < 1e-8);
        assert!((accounts[3].income - 405.22468205369756).abs() < 1e-8);
        assert!(accounts.iter().enumerate().all(|(i, a)| i == 0 || i == 3 || a.income == 0.));
        assert!((accounts.iter().map(|a| a.income).sum::<f64>() - 900.).abs() < 1e-9);
        assert!(rows.iter().all(|r| r.inventory == 0. && r.produced == 0. && r.consumed == 0.));
        assert_eq!((market.worked_hours, market.sales, market.producer_cash), (0., 0., 0.));
        let income_cash = market.household_cash;
        let second = market.settle(&catalog, &inputs(100.), &mut rows, &BTreeMap::new(),
            0., 0., BTreeMap::new(), &BTreeMap::new());
        assert_eq!(second, (0., 0.));
        assert_eq!(market.income, 0.);
        assert_eq!(market.household_cash, income_cash);
        assert!(market.class_accounts.unwrap().iter().all(|a| a.income == 0.));
    }
}

#[cfg(test)]
mod production_cost_tests {
    use super::*;
    use crate::{
        formal_bootstrap::{WorldBootstrap, WorldSources},
        transport::operations::OperationsState,
    };

    struct Books {
        economy: MacroEconomy,
        ledger: Ledger,
        transport: Operations,
        sources: WorldSources,
        population: BTreeMap<String, u64>,
        clock: GameClock,
        target: String,
        cost: f64,
        original_cash: f64,
        original_stock: f64,
        arrival_day: i64,
        buyer: String,
    }

    fn cash(books: &Books) -> f64 {
        let (cash, budget) = books.ledger.cash_conservation();
        assert_eq!(cash, budget);
        let source = books.ledger.default_account("scenario:livelihood_r1").map_or(0, |a| a.cash);
        (cash - i128::from(source)) as f64
            + books.economy.local.values().map(|n|
                n.producer_cash + n.household_cash + n.transport_income_pending as f64).sum::<f64>()
            + books.economy.markets.values().map(|m| m.gold_reserve_units).sum::<f64>()
        // unrecovered_production_cost is deliberately absent: no new currency.
    }

    fn buy_native_stock(internal: bool) -> Books {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let snapshot = world.snapshot();
        let mut economy = MacroEconomy::restore(Arc::clone(&world.macro_economy().inputs),
            world.population().totals(), &snapshot["markets"], world.clock()).unwrap();
        economy.local = world.macro_economy().local.clone();
        let mut ledger = Ledger::restore(&snapshot["ledger"], true).unwrap();
        let state: OperationsState = serde_json::from_value(snapshot["transport"].clone()).unwrap();
        let mut transport = Operations::restore(world.sources(), 0, state).unwrap();
        let mut sources: Vec<_> = economy.local.iter()
            .filter(|(_, n)| n.unit == "country_fra" && n.goods["wheat"].inventory >= 2.)
            .map(|(id, _)| id.clone()).collect();
        sources.sort_by_key(|id| (id != "market:center:place:paris", id.clone()));
        let source = sources.first().unwrap().clone();
        let origin = economy.local[&source].unit.clone();
        let buyer = if internal { origin.clone() } else { "british_isles_1900".into() };
        let station = |id: &str, unit: &str| id.strip_prefix("market:center:")
            .or_else(|| transport.network().area_node(unit)).map(str::to_owned);
        let from = station(&source, &origin).unwrap();
        let (_, value) = economy.credit_spot_quote(&origin, &source, "wheat", 2_000).unwrap();
        let mut targets: Vec<_> = economy.local.iter()
            .filter(|(id, n)| **id != source && n.unit == buyer && n.producer_cash >= value as f64
                && n.residents_served > 0.
                && n.class_accounts.as_ref().map_or(n.household_cash, |a| a[0].cash) >= 2. * value as f64)
            .filter_map(|(id, n)| station(id, &n.unit).filter(|to| *to != from)
                .map(|to| (id.clone(), to))).collect();
        targets.sort_by_key(|(id, _)| (id != "market:center:place:london", id.clone()));
        let load = economy.freight_mass("wheat").unwrap().slots(2.).unwrap();
        let (target, to, plan) = targets.into_iter().find_map(|(target, to)| {
            let plan = transport.quote_service(&from, &to, ModeSet::ALL, load,
                14 * MINUTES_PER_DAY, Traffic::Trade).ok()?;
            (plan.fare_centimes() <= economy.markets[&buyer].trade_budget(&ledger))
                .then_some((target, to, plan))
        }).expect("the formal opening supplies a funded domestic and international route");
        let original_cash = economy.local[&target].producer_cash;
        let original_stock = economy.local[&target].goods["wheat"].inventory;
        let source_stock = economy.local[&source].goods["wheat"].inventory;
        let source_cost = economy.local[&source].unrecovered_production_cost;
        let arrival_day = (plan.arrival_minute() + MINUTES_PER_DAY - 1) / MINUTES_PER_DAY;
        assert!((15..=60).contains(&arrival_day));
        let mut books = Books {
            economy, ledger, transport, sources: world.sources().clone(),
            population: world.population().totals().iter().filter(|(id, _)| world.macro_economy().markets().contains_key(*id))
                .map(|(id, people)| (id.clone(), *people)).collect(), clock: world.clock(),
            target: target.clone(), cost: value as f64, original_cash, original_stock, arrival_day,
            buyer: world.player.clone(),
        };
        let before = cash(&books);
        books.economy.book_trade(&origin, &buyer, "wheat", 2., value, plan,
            Some([from, to]), Some([source.clone(), target.clone()]),
            &mut books.transport, &mut books.ledger, 0).unwrap();
        assert_eq!(books.economy.local[&target].producer_cash, original_cash - value as f64);
        assert_eq!(books.economy.local[&target].unrecovered_production_cost, value as f64);
        assert_eq!(books.economy.local[&source].unrecovered_production_cost, source_cost);
        assert_eq!(books.economy.local[&source].goods["wheat"].inventory, source_stock - 2.);
        assert_eq!(books.economy.local[&target].goods["wheat"].inventory, original_stock);
        assert!((cash(&books) - before).abs() < 1e-5);
        books
    }

    fn next_day(books: &mut Books, wheat_order: f64) {
        // An idle shift with no resources or assigned hours. These existing
        // households can still buy delivered inventory with their own cash.
        // All catalogue recipes remain enabled; no cash or goods are injected.
        if wheat_order > 0. {
            // A profitable, explicit test quotation: the imported two units
            // cost C, while each is offered at 3C/4. It is not a calibration.
            books.economy.local.get_mut(&books.target).unwrap().goods.get_mut("wheat").unwrap()
                .price_centimes = (books.cost as i64 * 3) / 4;
        }
        let inputs = books.economy.local.iter().map(|(id, n)| {
            let basket = if *id == books.target && wheat_order > 0. {
                BTreeMap::from([("wheat", wheat_order)])
            } else { BTreeMap::new() };
            (id.clone(), LocalInputs {
                resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
                people: n.residents_served, classes: [1., 0., 0., 0., 0.],
                reserved_household_cash: [0.; 5], hours: 0., basket,
                technology: Productivity { tax: 0.1, ..Default::default() },
            })
        }).collect();
        books.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        books.transport.advance(books.clock.snapshot().total_minutes);
        books.economy.settle(books.clock, &books.population, &BTreeMap::new(), &inputs,
            &mut books.transport, &mut books.ledger).unwrap();
    }

    fn native_roundtrip(books: &mut Books) {
        let saved = typed_map(books.economy.persistent_fields(books.clock));
        let locals = serde_json::to_value(&books.economy.local).unwrap();
        let local: BTreeMap<String, LocalMarket> = serde_json::from_value(locals.clone()).unwrap();
        let mut restored = MacroEconomy::restore(Arc::clone(&books.economy.inputs),
            &books.population, &saved, books.clock).unwrap();
        restored.local = books.economy.local.clone();
        restored.restore_local(local, CatalogMigration::for_snapshot(&saved).unwrap(), books.clock.snapshot().total_minutes).unwrap();
        restored.restore_arrivals(serde_json::from_value(serde_json::to_value(
            books.economy.last_arrivals()).unwrap()).unwrap(), books.clock.snapshot().total_minutes).unwrap();
        let state = serde_json::from_value(serde_json::to_value(books.transport.state()).unwrap()).unwrap();
        let transport = Operations::restore(&books.sources, books.clock.snapshot().total_minutes, state).unwrap();
        let ledger = Ledger::restore(&books.ledger.snapshot(), true).unwrap();
        restored.validate_transport(&transport, &ledger).unwrap();
        assert_eq!(serde_json::to_value(&restored.local).unwrap(), locals);
        books.economy = restored;
        books.transport = transport;
        books.ledger = ledger;
    }

    #[test]
    fn funded_import_cost_survives_transit_idle_days_native_restore_and_partial_sales() {
        for (internal, partial) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut books = buy_native_stock(internal);
            let before = cash(&books);
            native_roundtrip(&mut books);
            for day in 1..=books.arrival_day {
                next_day(&mut books, 0.);
                let local = &books.economy.local[&books.target];
                assert_eq!(local.unrecovered_production_cost, books.cost);
                assert_eq!((local.sales, local.income, local.worked_hours), (0., 0., 0.));
                assert_eq!(local.producer_cash, books.original_cash - books.cost);
                if day < 14 { assert_eq!(local.goods["wheat"].inventory, books.original_stock); }
                if day == 7 { native_roundtrip(&mut books); }
            }
            assert!(books.economy.shipments().is_empty());
            let costs = books.economy.local[&books.target].production_costs.as_ref().unwrap();
            assert_eq!(costs.in_transit, 0.);
            assert_eq!(costs.stock["wheat"], books.cost);
            assert_eq!(books.economy.local[&books.target].goods["wheat"].inventory,
                books.original_stock + 2.);
            let mut receipts = 0.;
            let mut paid_draws = 0.;
            let mut sold_cost = 0.;
            let orders: &[f64] = if partial { &[1., 1.] } else { &[2.] };
            for &order in orders {
                let local = &books.economy.local[&books.target];
                let before_cost = local.unrecovered_production_cost;
                let before_stock = local.goods["wheat"].inventory;
                let matched = before_cost * (order / before_stock);
                next_day(&mut books, order);
                let local = &books.economy.local[&books.target];
                let sale = local.sales; // Includes only a rebate actually returned.
                assert_eq!(local.goods["wheat"].consumed, order);
                assert_eq!(local.worked_hours, 0.);
                assert!((local.production_costs.as_ref().unwrap().realized - matched).abs() < 1e-8);
                assert!((local.unrecovered_production_cost - (before_cost - matched)).abs() < 1e-8);
                receipts += sale;
                sold_cost += matched;
                // No receiver means no owner/tax debit. The sold asset's cost
                // was already recognized; no cash is destroyed on an idle day.
                for (people, classes) in [(0., [1., 0., 0., 0., 0.]),
                    (local.residents_served, [0.; 5])] {
                    let mut departed = local.clone();
                    let mut rows: Vec<_> = books.economy.inputs.commodities.iter()
                        .map(|g| departed.goods[&g.commodity_id]).collect();
                    let absent = LocalInputs {
                        resources: resources::ResourceDay::new(&Arc::default(), 0, 1., &BTreeMap::new(), |_| true),
                        people, classes, reserved_household_cash: [0.; 5], hours: 0.,
                        basket: BTreeMap::new(), technology: Productivity { tax: 0.1, ..Default::default() },
                    };
                    let payments = departed.settle(&books.economy.inputs, &absent, &mut rows,
                        &BTreeMap::new(), 0., 0., BTreeMap::new(), &BTreeMap::new());
                    assert_eq!(payments, (0., 0.));
                    assert_eq!((departed.income, departed.worked_hours), (0., 0.));
                    assert_eq!(departed.producer_cash, local.producer_cash);
                    assert_eq!(departed.household_cash, local.household_cash);
                    assert_eq!(departed.unrecovered_production_cost, local.unrecovered_production_cost);
                    assert_eq!(departed.production_costs.as_ref().unwrap().realized, 0.);
                }
                native_roundtrip(&mut books);
                next_day(&mut books, 0.);
                let local = &books.economy.local[&books.target];
                let draw = (sale - matched).max(0.);
                assert!(draw > 0., "a real profitable partial sale is not blocked by unsold stock");
                paid_draws += draw;
                assert!((local.unrecovered_production_cost - (before_cost - matched)).abs() < 1e-8);
                assert!((local.income - 0.9 * draw).abs() < 1e-7);
                assert_eq!(local.production_costs.as_ref().unwrap().realized, 0.);
            }
            assert!((paid_draws - (receipts - sold_cost)).abs() < 1e-7);
            let local = &books.economy.local[&books.target];
            // Unknown opening wheat cost stays zero and is averaged with the
            // newly purchased two units; it is not silently valued at today's quote.
            assert!((local.unrecovered_production_cost - (books.cost - sold_cost)).abs() < 1e-7);
            assert!((local.producer_cash + local.unrecovered_production_cost
                - books.original_cash).abs() < 1e-7);
            assert!((local.goods["wheat"].inventory - books.original_stock).abs() < 1e-7);
            let retained_cash = local.producer_cash;
            let retained_cost = local.unrecovered_production_cost;
            for _ in 0..2 {
                next_day(&mut books, 0.);
                let local = &books.economy.local[&books.target];
                assert_eq!((local.income, local.sales), (0., 0.));
                assert_eq!(local.unrecovered_production_cost, retained_cost);
                assert!((local.producer_cash - retained_cash).abs() < 1e-7);
            }
            native_roundtrip(&mut books);
            assert!((cash(&books) - before).abs() < 1e-5,
                "cost recognition is non-cash; real payments conserve all purses");
        }
    }

    #[test]
    fn paid_spot_claim_and_returned_freight_match_real_goods_cost_without_double_cash() {
        let mut books = buy_native_stock(true);
        for _ in 1..=books.arrival_day { next_day(&mut books, 0.); }
        let center = books.target.clone();
        let unit = books.economy.local[&center].unit.clone();
        let market = books.economy.markets[&unit].id.clone();
        let now = books.clock.snapshot().total_minutes;
        let before_cash = cash(&books);
        let before_stock = books.economy.local[&center].goods["wheat"].inventory;
        let before_basis = books.economy.local[&center].production_costs.as_ref().unwrap().stock["wheat"];
        let price = books.economy.local[&center].goods["wheat"].price_centimes;
        let quote = books.economy.retail_quote(&unit, &center, "wheat", 1_000, price).unwrap();
        assert!(books.ledger.default_account(&books.buyer).unwrap().available >= quote.amount_centimes);
        let untouched = serde_json::to_value(&books.economy.local).unwrap();
        let unchanged_ledger = books.ledger.snapshot();
        assert!(books.economy.sell_existing_stock::<()>(&unit, &market, quote, price, now,
            |_| Err(invalid("rejected payment fixture"))).is_err());
        assert_eq!(serde_json::to_value(&books.economy.local).unwrap(), untouched);
        assert_eq!(books.ledger.snapshot(), unchanged_ledger);

        let quote = books.economy.retail_quote(&unit, &center, "wheat", 1_000, price).unwrap();
        let ledger = &mut books.ledger;
        let buyer = &books.buyer;
        let (paid, ()) = books.economy.sell_existing_stock(&unit, &market, quote, price, now,
            |amount| ledger.buy_from_market(buyer, &market, "cogs:owned-wheat", amount, now)).unwrap();
        let expected_cost = before_basis / before_stock;
        let local = &books.economy.local[&center];
        assert_eq!(local.goods["wheat"].inventory, before_stock - 1.);
        assert_eq!(local.receipts_due, paid);
        assert!((local.production_costs.as_ref().unwrap().receivables - expected_cost).abs() < 1e-8);
        assert_eq!(local.production_costs.as_ref().unwrap().realized, 0.);
        native_roundtrip(&mut books);

        let producer = books.economy.local[&center].producer_cash;
        books.economy.redeem_producer_receipts(&mut books.ledger, now).unwrap();
        let local = &books.economy.local[&center];
        assert_eq!(local.receipts_due, 0);
        assert_eq!(local.producer_cash, producer + paid as f64);
        assert!((local.production_costs.as_ref().unwrap().realized - expected_cost).abs() < 1e-8);
        let cleared = (serde_json::to_value(&books.economy.local).unwrap(), books.ledger.snapshot());
        books.economy.redeem_producer_receipts(&mut books.ledger, now).unwrap();
        assert_eq!((serde_json::to_value(&books.economy.local).unwrap(), books.ledger.snapshot()), cleared);

        // The buyer now owns exactly that paid unit. Return that same physical
        // lot through the normal freight bid, funded by existing market/gold.
        let bid_price = (price / 2).max(1);
        let bid = books.economy.freight_bid(&unit, &center, "wheat", 1_000, bid_price).unwrap();
        let cost = bid.amount_centimes;
        let producer = books.economy.local[&center].producer_cash;
        let basis = books.economy.local[&center].production_costs.as_ref().unwrap().stock["wheat"];
        assert_eq!(books.economy.receive_player_freight(&unit, bid, bid_price, &mut books.ledger,
            &books.buyer, "cogs:returned-owned-wheat", now).unwrap(), cost);
        let local = &books.economy.local[&center];
        assert_eq!(local.goods["wheat"].inventory, before_stock);
        assert_eq!(local.producer_cash, producer, "the national payer does not charge local P twice");
        assert_eq!(local.receipts_due, 0, "a market bid is not another supplier sale receipt");
        assert!((local.production_costs.as_ref().unwrap().stock["wheat"] - basis - cost as f64).abs() < 1e-8);
        let (formal_cash, formal_budget) = books.ledger.cash_conservation();
        assert_eq!(formal_cash, formal_budget);
        let delivered = (serde_json::to_value(&books.economy.local).unwrap(), books.ledger.snapshot());
        let repeated = books.economy.freight_bid(&unit, &center, "wheat", 1_000, bid_price).unwrap();
        assert!(books.economy.receive_player_freight(&unit, repeated, bid_price, &mut books.ledger,
            &books.buyer, "cogs:returned-owned-wheat", now).is_err());
        assert_eq!((serde_json::to_value(&books.economy.local).unwrap(), books.ledger.snapshot()), delivered,
            "a repeated paid lot adds neither physical goods nor cost");
        native_roundtrip(&mut books);
        assert!((cash(&books) - before_cash).abs() < 1e-5);
    }

    #[test]
    fn legacy_slot_without_local_market_rows_restores_paid_transit_cost_before_delivery() {
        let mut books = buy_native_stock(false);
        let saved = typed_map(books.economy.persistent_fields(books.clock));
        let directory: Vec<_> = books.economy.local.iter().map(|(id, node)|
            (id.clone(), node.unit.clone(), node.residents_served as u64)).collect();
        let mut legacy = MacroEconomy::restore(Arc::clone(&books.economy.inputs),
            &books.population, &saved, books.clock).unwrap();
        assert!(legacy.local.is_empty());
        // This is the older native path: national stock and real paid cargo
        // exist, but no local_market rows are available to restore_local.
        legacy.open_local(directory.iter().map(|(id, unit, people)|
            (id.as_str(), unit.as_str(), *people)));
        let node = &legacy.local[&books.target];
        assert_eq!(node.production_costs.as_ref().unwrap().in_transit, books.cost);
        assert_eq!(node.unrecovered_production_cost, books.cost);
        let old_stock = node.goods["wheat"].inventory;
        let unchanged_cash = (node.producer_cash, node.household_cash);
        books.economy = legacy;
        native_roundtrip(&mut books);
        let before = cash(&books);
        for _ in 1..=books.arrival_day { next_day(&mut books, 0.); }
        let node = &books.economy.local[&books.target];
        assert_eq!((node.producer_cash, node.household_cash), unchanged_cash);
        assert_eq!(node.goods["wheat"].inventory, old_stock + 2.);
        assert_eq!(node.production_costs.as_ref().unwrap().in_transit, 0.);
        assert_eq!(node.production_costs.as_ref().unwrap().stock["wheat"], books.cost);
        assert_eq!(node.unrecovered_production_cost, books.cost);
        assert!((cash(&books) - before).abs() < 1e-5);
        native_roundtrip(&mut books);
    }

    #[test]
    fn legacy_costs_are_disclosed_and_known_in_transit_invoices_restore_without_cash() {
        let mut books = buy_native_stock(false);
        let saved = typed_map(books.economy.persistent_fields(books.clock));
        let mut locals = serde_json::to_value(&books.economy.local).unwrap();
        locals[&books.target].as_object_mut().unwrap().remove("production_costs");
        locals[&books.target].as_object_mut().unwrap().remove("unrecovered_production_cost");
        let old: BTreeMap<String, LocalMarket> = serde_json::from_value(locals.clone()).unwrap();
        assert_eq!(old[&books.target].unrecovered_production_cost, 0.);
        assert!(old[&books.target].production_costs.is_none());
        let before = cash(&books);
        books.economy.restore_local(old, CatalogMigration::for_snapshot(&saved).unwrap(), books.clock.snapshot().total_minutes).unwrap();
        let node = &books.economy.local[&books.target];
        assert_eq!(node.production_costs.as_ref().unwrap().in_transit, books.cost);
        assert!(node.production_costs.as_ref().unwrap().stock.is_empty());
        assert_eq!(cash(&books), before, "only the already saved paid consignment has a known basis");

        locals[&books.target]["unrecovered_production_cost"] = json!(books.cost + 25.);
        let aggregate: BTreeMap<String, LocalMarket> = serde_json::from_value(locals.clone()).unwrap();
        books.economy.restore_local(aggregate, CatalogMigration::for_snapshot(&saved).unwrap(), books.clock.snapshot().total_minutes).unwrap();
        assert_eq!(books.economy.local[&books.target].production_costs.as_ref().unwrap().legacy_unallocated, 25.);
        assert_eq!(cash(&books), before);
        locals[&books.target]["unrecovered_production_cost"] = json!(-1.);
        let invalid: BTreeMap<String, LocalMarket> = serde_json::from_value(locals).unwrap();
        assert!(books.economy.restore_local(invalid, CatalogMigration::for_snapshot(&saved).unwrap(), books.clock.snapshot().total_minutes).is_err());
    }

}

#[path = "planning_audit.rs"]
mod planning_audit;
