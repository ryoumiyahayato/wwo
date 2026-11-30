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
    pub producer_cash: f64,
    pub receipts_due: i64,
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

pub(super) struct Process {
    inputs: Vec<(usize, f64)>,
    outputs: Vec<(usize, f64)>,
    hours: f64,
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

    /// A wholesale export inquiry can induce a real processing shift when its
    /// local inputs and wage float already exist. An inquiry is never stock.
    pub(crate) fn available_export_recipes(&self, center: &str) -> std::collections::BTreeSet<&str> {
        let node = &self.local[center];
        let goods = &self.inputs.commodities;
        let mut exports = std::collections::BTreeSet::new();
        for process in self.inputs.processes.iter().filter(|p| !p.inputs.is_empty()) {
            let at = |index: usize| &node.goods[&goods[index].commodity_id];
            if !process.inputs.iter().all(|&(i, quantity)| at(i).inventory >= quantity) { continue; }
            let value = |items: &[(usize, f64)]| items.iter().map(|&(i, q)| q * at(i).price_centimes as f64).sum::<f64>();
            let margin = value(&process.outputs) - value(&process.inputs);
            if margin <= 0. || node.producer_cash < 0.72 * margin { continue; }
            for &(i, _) in &process.outputs {
                if goods[i].unit_mass_kg > 0 { exports.insert(goods[i].commodity_id.as_str()); }
            }
        }
        exports
    }

    pub(crate) fn local_good(&self, center: &str, good: &str) -> Option<&CommodityState> {
        self.local.get(center)?.goods.get(good)
    }

    pub(crate) fn open_local<'a>(&mut self, nodes: impl Iterator<Item = (&'a str, &'a str, u64)>) {
        let nodes: Vec<_> = nodes.collect();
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
                    producer_cash: till * 6. / 7.,
                    receipts_due: 0,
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
    }

    pub(crate) fn restore_local(&mut self, mut local: BTreeMap<String, LocalMarket>, migration: CatalogMigration) -> io::Result<()> {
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
                || node.goods.keys().ne(expected.goods.keys())
                || ![
                    node.producer_cash,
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
            let (commission, withholding) = node.settle(
                catalog,
                population,
                &mut rows,
                &plant,
                crew,
                self.industrial_payroll.remove(id).unwrap_or(0.),
                self.industrial_orders.remove(id).unwrap_or_default(),
            );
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
    ) -> (f64, f64) {
        self.residents_served = pop.people;
        let goods = &catalog.commodities;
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
            // Yesterday's carrier orders have just settled against yesterday's
            // capacity. The next shift starts with newly produced services.
            if g.expires_each_day() {
                row.inventory = 0.;
            }
            row.produced = plant.get(&g.commodity_id).copied().unwrap_or(0) as f64 / 1000.;
            row.inventory += row.produced;
        }
        // Yesterday's funded discretionary orders guide the next shift and its upstream purchases.
        let mut forecast = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let local = if staple(&goods[i].commodity_id)
                    || matches!(goods[i].commodity_id.as_str(), "timber" | "coal")
                {
                    pop.resources.capacity(i, 1., None)
                } else {
                    0.
                };
                r.inventory + r.produced.max(local)
            })
            .collect::<Vec<_>>();
        for process in catalog.processes.iter().filter(|p| !p.inputs.is_empty()) {
            let (i, qty) = process.outputs[0];
            if staple(&goods[i].commodity_id) {
                let batches = process
                    .inputs
                    .iter()
                    .map(|&(j, q)| forecast[j] / q)
                    .fold(f64::INFINITY, f64::min);
                forecast[i] += qty * batches.min(pop.hours / process.hours);
            }
        }
        let mut planned = household.clone();
        substitute(catalog, rows, &mut planned, &forecast);

        // The historical production chains end at real users of capital goods.
        // Reserve 2% of yesterday's realized sales for replacement of worn tools
        // and equipment. This is a scenario turnover rate, not an opening grant.
        const REPLACEMENT_SHARE: f64 = 0.02;
        let machinery = catalog.indexes["machinery"];
        let replacement_budget = if self.worked_hours > 0. {
            (self.sales * REPLACEMENT_SHARE).min(self.producer_cash)
        } else { 0. };
        let replacement_order = replacement_budget / rows[machinery].price_centimes.max(1) as f64;
        let mut orders: Vec<_> = rows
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
            })
            .collect();
        orders[machinery] += replacement_order;
        let mut resources = pop.resources.clone();
        let (smallholder_wages, mut input_orders, mut inputs_used) =
            self.produce(catalog, pop, rows, &orders, &material_orders, plant_hours, plant_wages, &mut resources);
        let mut next_shift=vec![0.; goods.len()];
        for (id, [ordered, bought]) in material_orders {
            let i = catalog.indexes[&id];
            input_orders[i] += ordered;
            inputs_used[i] += bought;
            // Split the delivered shelf between retail and the already funded
            // next shift. Food remains available first for household meals.
            // No inventory or cash moves until an actual buyer takes delivery.
            if !staple(&id) {
                let available=rows[i].inventory.max(0.);
                let share=if household[i]>0. {0.5} else {1.};
                next_shift[i]=(ordered-bought).max(0.).min(share*available);
            }
        }
        // Wages and physical supplier commitments have priority. A replacement
        // moves machinery off the shelf and is a sale to the domestic trade sector.
        let equipment_quote = rows[machinery].price_centimes.max(1) as f64;
        // Routine maintenance draws on today's deliveries and amortizes the
        // existing warehouse over its catalogue replenishment horizon. Spent
        // revenue alone cannot make the entire capital stock wear out in a day.
        let tools = &rows[machinery];
        let inflow = tools.produced + tools.imports;
        let serviceable = inflow + (tools.inventory - inflow).max(0.)
            / goods[machinery].target_stock_days.max(1.);
        let equipment = replacement_order.min(serviceable).min(tools.inventory.max(0.))
            .min((self.producer_cash - smallholder_wages - plant_wages).max(0.) / equipment_quote);
        let equipment_payment = equipment * equipment_quote;
        rows[machinery].inventory -= equipment;
        self.producer_cash -= equipment_payment;
        input_orders[machinery] += replacement_order;
        inputs_used[machinery] += equipment;
        // A wage share of realized work plus smallholders' draw on yesterday's sales.
        // Both are funded by the same till that receives today's retail payments.
        let wages = smallholder_wages + plant_wages;
        // Imported stock is also sold by resident shopkeepers. Distribute only
        // realized sales, including in a market with no extraction shift today.
        let proprietor_income = (self.sales - wages).max(0.);
        let gross = (wages + proprietor_income).min(self.producer_cash);
        let withholding = gross * pop.technology.tax;
        self.income = gross - withholding;
        self.producer_cash -= gross;
        let shelf: Vec<_> = rows.iter().map(|r| r.inventory).collect();
        substitute(catalog, rows, &mut household, &shelf);
        let (mut effective, mut consumed, spending, farm_calorie_gap, paid_orders) = self.settle_class_purchases(
            goods,
            rows,
            &household,
            pop.classes,
            pop.reserved_household_cash,
            &next_shift,
            wages,
            proprietor_income,
        );
        self.harvest_for_own_use(catalog, pop, rows, &mut effective, &mut consumed, &mut resources, farm_calorie_gap);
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
            // A family's caloric deficit is physical need, but a wholesaler
            // can price only retail sales and bids backed by a remaining purse.
            // Home-grown food and relief have already covered part of that need.
            let (retail_sales, bids) = paid_orders[i];
            let unfilled_bids = bids.min(unmet);
            let total_orders = retail_sales + unfilled_bids + input_orders[i];
            let target = total_orders * g.target_stock_days.max(1.);
            let pressure = if target + row.inventory > 0. {
                (target - row.inventory) / (target + row.inventory)
            } else {
                0.
            };
            let lack = if total_orders > 0. {
                (unfilled_bids + input_orders[i] - inputs_used[i]).max(0.) / total_orders
            } else {
                0.
            };
            // The same missed delivery leaves both an unfilled order and a small
            // warehouse. Count each signal once at its partial price response.
            // The inventory signal can fall as well as rise; paid, unfilled
            // orders add a separate premium. Spot quotes still clear locally.
            const STOCK_RESPONSE: f64 = 0.33;
            const UNFILLED_ORDER_RESPONSE: f64 = 0.20;
            let target_price = g.base_price_centimes as f64
                * (1. + STOCK_RESPONSE * pressure + UNFILLED_ORDER_RESPONSE * lack);
            row.price_centimes = (0.75 * row.price_centimes as f64 + 0.25 * target_price)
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
        self.sales = spending - commission + equipment_payment;
        self.producer_cash += self.sales;
        (commission, withholding)
    }
    /// Households with unused agricultural labor can retain a physical harvest.
    /// The commercial shift has already consumed its district slots and hours.
    /// This only replaces missing calories and never credits a till or bank.
    fn harvest_for_own_use(&mut self, catalog: &MarketInputs, pop: &LocalInputs, rows: &mut [CommodityState],
        demand: &mut [f64], consumed: &mut [f64], resources: &mut super::resources::ResourceDay, farm_calorie_gap: f64) {
        let kcal = |i: usize| energy(&catalog.commodities[i].commodity_id) * f64::from(catalog.commodities[i].unit_mass_kg);
        let missing: f64 = (0..rows.len()).map(|i| (demand[i] - consumed[i]).max(0.) * kcal(i)).sum();
        // Smallholders can work their own plots. For unclassified households the
        // opening gives no occupation, so only actual spare soil and labor count.
        // Casual workers can take an unused shift for food on nearby cultivated
        // plots. Exposure is proportional to actual smallholder presence; in an
        // entirely urban workforce this adds no land or fallback production.
        let casual_share = pop.classes[0] * pop.classes[1];
        let grower_share = (pop.classes[1] + pop.classes[4] + casual_share).clamp(0., 1.);
        let initial_gap = missing.min(farm_calorie_gap);
        let mut remaining = initial_gap;
        let mut hours = (pop.hours - self.worked_hours).max(0.) * grower_share;
        if remaining <= 0. || hours <= 0. { return; }
        let country = &catalog.countries[&self.unit];
        let mut crops = Vec::new();
        for recipe in &catalog.processes {
            let (i, units) = recipe.outputs[0];
            let item = &catalog.commodities[i];
            if !recipe.inputs.is_empty() || !item.category.starts_with("agricultural") || kcal(i) <= 0. { continue; }
            let output = units * country.production_factor(item) * (1. + pop.technology.crops) * (1. + pop.technology.efficiency);
            if output > 0. { crops.push((i, recipe.hours / output)); }
        }
        crops.sort_by(|&(i, a), &(j, b)| (a / kcal(i)).total_cmp(&(b / kcal(j))).then(i.cmp(&j)));
        let mut harvest = Vec::new();
        for (i, hours_per_unit) in crops {
            if remaining <= 0. || hours <= 0. { break; }
            let units = resources.extract(i, (remaining / kcal(i)).min(hours / hours_per_unit), hours_per_unit, None);
            if units > 0. {
                remaining = (remaining - units * kcal(i)).max(0.);
                let worked = units * hours_per_unit;
                hours -= worked;
                self.worked_hours += worked;
                harvest.push((i, units));
            }
        }
        // Replace preferences on an equal-energy basis. The total calorie target
        // stays fixed and the harvest goes directly to consumption without sale.
        let replaced = (initial_gap - remaining) / missing;
        for i in 0..rows.len() {
            if kcal(i) > 0. { demand[i] -= (demand[i] - consumed[i]).max(0.) * replaced; }
        }
        for (i, units) in harvest {
            rows[i].produced += units;
            demand[i] += units;
            consumed[i] += units;
        }
    }

    fn produce(
        &mut self,
        catalog: &MarketInputs,
        pop: &LocalInputs,
        rows: &mut [CommodityState],
        household: &[f64],
        plant_orders: &BTreeMap<String, [f64; 2]>,
        plant_hours: f64,
        plant_wages: f64,
        resources: &mut super::resources::ResourceDay,
    ) -> (f64, Vec<f64>, Vec<f64>) {
        let goods = &catalog.commodities;
        let country = &catalog.countries[&self.unit];
        let mut requirements: Vec<_> = household
            .iter()
            .zip(rows.iter_mut())
            .map(|(q, row)| q + std::mem::take(&mut row.exports))
            .collect();
        // Registered plants clear before the background shifts. Protect their
        // unfilled, funded orders from downstream processors taking every last
        // unit before the buyer's next shift. Stock stays public and physically
        // available to the next settlement; no off-ledger delivery is created.
        let pending: Vec<_> = goods.iter().map(|g| plant_orders.get(&g.commodity_id)
            .map_or(0., |[ordered, bought]| (ordered - bought).max(0.))).collect();
        let mut plans = vec![(0., 0.); catalog.processes.len()];
        let mut labor = 0.;
        let mut payroll = 0.;
        // Work backwards from retail and intermediate orders before allocating scarce hours.
        for (process, plan) in catalog.processes.iter().zip(&mut plans).rev() {
            let (i, _) = process.outputs[0];
            let g = &goods[i];
            // Geological availability is entirely district-local. Historical
            // national output of a mineral is not a limit on its workers' efficiency.
            let productivity = if process.inputs.is_empty()
                && matches!(g.category.as_str(), "mineral_raw" | "energy_raw")
            {
                (country.industry as f64 / 100.).max(0.03)
            } else if g.commodity_id == "timber" {
                (country.agriculture as f64 / 100.).max(0.05)
            } else {
                country.production_factor(g)
            };
            let capacity = productivity
                * (1. + pop.technology.efficiency)
                * (1.
                    + if process.inputs.is_empty() && g.category.starts_with("agricultural") {
                        pop.technology.crops
                    } else if !process.inputs.is_empty() {
                        pop.technology.industry
                    } else {
                        0.
                    });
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
            let mut batches = orders * capacity.sqrt() * margin.sqrt();
            if process.inputs.is_empty() {
                let (primary, units) = process.outputs[0];
                batches = batches.min(
                    resources.capacity(primary, process.hours / (capacity * units), None) / units,
                );
            }
            let hours = batches * process.hours / capacity;
            *plan = (batches, hours);
            labor += hours;
            payroll += 0.72 * batches * (revenue - cost).max(0.);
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
                actual = actual.min((rows[i].inventory - pending[i]).max(0.) / q);
            }
            if process.inputs.is_empty() {
                let (primary, units) = process.outputs[0];
                actual =
                    resources.extract(primary, actual * units, hours / (batches * units), None)
                        / units;
            }
            let mut added_value = 0.;
            for &(i, q) in &process.inputs {
                inputs_used[i] += actual * q;
                rows[i].inventory = (rows[i].inventory - actual * q).max(0.);
                added_value -= actual * q * rows[i].price_centimes as f64;
            }
            for &(i, q) in &process.outputs {
                rows[i].inventory += actual * q;
                rows[i].produced += actual * q;
                added_value += actual * q * rows[i].price_centimes as f64;
            }
            self.worked_hours += hours * actual / batches;
            wages += 0.72 * added_value.max(0.);
        }
        (wages, input_orders, inputs_used)
    }

    fn settle_class_purchases(
        &mut self,
        goods: &[Commodity],
        rows: &mut [CommodityState],
        needs: &[f64],
        shares: [f64; 5],
        reserved: [f64; 5],
        next_shift: &[f64],
        wages: f64,
        proprietor_income: f64,
    ) -> (Vec<f64>, Vec<f64>, f64, f64, Vec<(f64, f64)>) {
        self.initialize_household_accounts(shares);
        let accounts = self.class_accounts.as_mut().unwrap();
        let wages_by_class = [1., 0.85, 1.8, 1.5, 1.];
        let sales_by_class = [0.18, 1.8, 0.55, 7., 1.];
        let claims = std::array::from_fn::<_, 5, _>(|c| {
            shares[c] * (wages_by_class[c] * wages + sales_by_class[c] * proprietor_income)
        });
        let claimed: f64 = claims.iter().sum();
        for (c, a) in accounts.iter_mut().enumerate() {
            a.income = if claimed > 0. {
                self.income * claims[c] / claimed
            } else {
                0.
            };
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
        let mut stock: Vec<_> = rows.iter().zip(next_shift).map(|(r, held)| quantize((r.inventory - held).max(0.) * 1000.)).collect();
        let mut fixed_accounts = std::array::from_fn(|c| Account {
            cash: quantize((accounts[c].cash - reserved[c]).max(0.)),
            income: quantize(accounts[c].income), spending: 0,
        });
        let purchases = demand::settle(&fixed_goods, &baskets, &mut stock, &mut fixed_accounts);
        for (i, row) in rows.iter_mut().enumerate() {
            row.inventory -= purchases.bought[i] as f64 / 1000.;
        }
        for (c, (a, fixed)) in accounts.iter_mut().zip(fixed_accounts).enumerate() {
            a.basic_cost_centimes = Some(basic[c]);
            a.spending = fixed.spending as f64;
            a.cash -= a.spending;
        }
        let farm_calorie_gap = goods.iter().enumerate().filter(|(i,g)| fixed_goods[*i].tier == Tier::Survival && staple(&g.commodity_id))
            .map(|(i,g)| {
                let deficit = |c: usize| baskets[c][i].saturating_sub(purchases.by_class[i][c]) as f64;
                // Only the worker share with access to a cultivating household
                // can earn food in kind. Cash purchases have already cleared.
                let unfilled = deficit(1) + deficit(4) + shares[1] * deficit(0);
                unfilled / 1000. * energy(&g.commodity_id) * f64::from(g.unit_mass_kg)
            }).sum();
        // Price discovery visits each purse once. Remaining cash may bid for
        // missing staples, then for other necessities. It is never debited until
        // a delivery actually settles. Survival and hunger still use full needs.
        let mut paid_orders: Vec<_> = purchases.bought.iter()
            .map(|&q| (q as f64 / 1000., 0.)).collect();
        for (c, purse) in fixed_accounts.iter().enumerate() {
            let mut remaining = purse.cash as f64;
            for food_first in [true, false] {
                if remaining < 1. { break; }
                let missing = |i: usize, g: &Good| {
                    if g.tier == Tier::Survival && g.staple == food_first {
                        baskets[c][i].saturating_sub(purchases.by_class[i][c]) as f64 / 1000.
                    } else { 0. }
                };
                let cost: f64 = fixed_goods.iter().enumerate()
                    .map(|(i,g)| missing(i,g) * g.price as f64).sum();
                if cost <= 0. { continue; }
                let budget = remaining.min(cost);
                for (i,g) in fixed_goods.iter().enumerate() {
                    paid_orders[i].1 += missing(i,g) * (budget / cost);
                }
                remaining -= budget;
            }
        }
        for (i,g) in fixed_goods.iter().enumerate() {
            if g.tier != Tier::Survival {
                // Engel-curve discretionary orders were already budgeted at checkout.
                paid_orders[i].1 = purchases.demand[i].saturating_sub(purchases.bought[i]) as f64 / 1000.;
            }
        }
        let bought = purchases.bought.into_iter().map(|q| q as f64 / 1000.).collect();
        let demand = purchases.demand.into_iter().map(|q| q as f64 / 1000.).collect();
        self.household_cash = accounts.iter().map(|a| a.cash).sum();
        (demand, bought, accounts.iter().map(|a| a.spending).sum(), farm_calorie_gap, paid_orders)
    }
}

fn essential(id: &str) -> bool {
    staple(id) || matches!(id, "salt" | "coal" | "timber" | "clothing")
}

#[cfg(test)]
mod migration_cash_tests {
    use super::*;

    #[test]
    fn household_purchases_cannot_spend_departed_families_savings() {
        let mut market = LocalMarket {
            relief_food: BTreeMap::new(),
            unit: "fixture".into(), goods: BTreeMap::new(), input_orders: BTreeMap::new(), export_bids: BTreeMap::new(),
            producer_cash: 0., receipts_due: 0, household_cash: 100., class_accounts: None,
            residents_served: 1., worked_hours: 0., income: 0., sales: 0., nutrition: 1., satisfaction: 1.,
            famine_deaths: 0, demographic_remainders: BTreeMap::new(),
        };
        let coal = Commodity {
            commodity_id: "coal".into(), name_zh: "煤".into(), category: "fuel".into(), unit_name_zh: "吨".into(),
            unit_mass_kg: 1000, base_price_centimes: 100, base_daily_units_per_million: 1., income_elasticity_bp: 0,
            international_liquidity_units: 0, trade_class: "bulk".into(), target_stock_days: 1.,
        };
        let mut stock = [CommodityState { inventory: 1., price_centimes: 100, ..CommodityState::default() }];
        let (_, bought, spent, _, orders) = market.settle_class_purchases(&[coal], &mut stock, &[1.], [1., 0., 0., 0., 0.], [40., 0., 0., 0., 0.], &[0.], 0., 0.);
        assert_eq!(bought, [0.6]);
        assert_eq!(orders, [(0.6, 0.)]);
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
