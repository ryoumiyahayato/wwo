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
    pub people: f64,
    pub hours: f64,
    pub basket: BTreeMap<&'static str, f64>,
    pub technology: Productivity,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocalMarket {
    pub unit: String,
    pub goods: BTreeMap<String, CommodityState>,
    #[serde(default)]
    pub input_orders: BTreeMap<String, f64>,
    pub producer_cash: f64,
    pub receipts_due: i64,
    pub household_cash: f64,
    pub residents_served: f64,
    pub worked_hours: f64,
    pub income: f64,
    pub sales: f64,
    pub nutrition: f64,
    pub satisfaction: f64,
    pub famine_deaths: u64,
    pub demographic_remainders: BTreeMap<String, [f64; 3]>,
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
                    unit: unit.into(),
                    goods,
                    input_orders: BTreeMap::new(),
                    producer_cash: till,
                    receipts_due: 0,
                    household_cash: 0.,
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

    pub(crate) fn restore_local(&mut self, local: BTreeMap<String, LocalMarket>) -> io::Result<()> {
        if self.local.keys().ne(local.keys()) {
            return Err(invalid("saved market catchments differ"));
        }
        let mut stocks = BTreeMap::<(&str, &str), f64>::new();
        for (id, node) in &local {
            let expected = &self.local[id];
            if !(0..=MAX_AMOUNT).contains(&node.receipts_due)
                || node
                    .demographic_remainders
                    .values()
                    .flatten()
                    .any(|x| !(0. ..1.).contains(x))
                || node
                    .input_orders
                    .iter()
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
            let (commission, withholding) =
                node.settle(catalog, population, &mut rows, &plant, crew);
            // Surplus wholesale float returns to the producers who supplied this market.
            let reserve_target = 7. * node.sales;
            let rebate = commission.min((market.gold_reserve_units - reserve_target).max(0.));
            node.producer_cash += rebate;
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

fn staple(id: &str) -> bool {
    matches!(
        id,
        "bread" | "flour" | "rice" | "maize" | "potatoes" | "rye" | "pulses" | "vegetable_oil"
    )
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
    ) -> (f64, f64) {
        self.residents_served = pop.people;
        let goods = &catalog.commodities;
        let mut household = Vec::with_capacity(goods.len());
        for (row, g) in rows.iter_mut().zip(goods) {
            let quantity = pop
                .basket
                .get(g.commodity_id.as_str())
                .copied()
                .unwrap_or(0.);
            household.push(quantity);
            row.produced = plant.get(&g.commodity_id).copied().unwrap_or(0) as f64 / 1000.;
            row.inventory += row.produced;
        }
        let (wages, input_orders, inputs_used) =
            self.produce(catalog, pop, rows, &household, plant_hours);
        // A wage share of realized work plus smallholders' draw on yesterday's sales.
        // Both are funded by the same till that receives today's retail payments.
        let gross = (wages + 0.28 * self.sales).min(self.producer_cash);
        let withholding = gross * pop.technology.tax;
        self.income = gross - withholding;
        self.producer_cash -= gross;
        self.household_cash += self.income;
        let (consumed, spending) = self.buy_household_basket(goods, rows, &household);
        self.input_orders.clear();
        let mut food = [0.; 2];
        let mut basic = [0.; 2];
        for (i, (row, g)) in rows.iter_mut().zip(goods).enumerate() {
            let q = household[i];
            let unmet = (q - consumed[i]).max(0.);
            row.demanded = q;
            row.consumed = consumed[i];
            row.unmet = unmet;
            if staple(&g.commodity_id) {
                let kcal = f64::from(g.unit_mass_kg)
                    * match g.commodity_id.as_str() {
                        "bread" => 2570.,
                        "flour" | "maize" => 3640.,
                        "rice" => 3560.,
                        "rye" => 3380.,
                        "potatoes" => 770.,
                        "vegetable_oil" => 8840.,
                        _ => 3400.,
                    };
                food[0] += consumed[i] * kcal;
                food[1] += q * kcal;
            }
            if g.category != "luxury" {
                basic[0] += consumed[i] * g.base_price_centimes as f64;
                basic[1] += q * g.base_price_centimes as f64;
            }
            if input_orders[i] > 0. {
                self.input_orders
                    .insert(g.commodity_id.clone(), input_orders[i]);
            }
            let total_orders = q + input_orders[i];
            let target = total_orders * g.target_stock_days;
            let pressure = if target + row.inventory > 0. {
                (target - row.inventory) / (target + row.inventory)
            } else {
                0.
            };
            let lack = if total_orders > 0. {
                (unmet + input_orders[i] - inputs_used[i]).max(0.) / total_orders
            } else {
                0.
            };
            let target_price = g.base_price_centimes as f64 * (1. + 0.55 * lack + 0.55 * pressure);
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
    ) -> (f64, Vec<f64>, Vec<f64>) {
        let goods = &catalog.commodities;
        let country = &catalog.countries[&self.unit];
        let mut requirements: Vec<_> = household
            .iter()
            .zip(rows.iter_mut())
            .map(|(q, row)| q + std::mem::take(&mut row.exports))
            .collect();
        let mut plans = vec![(0., 0.); catalog.processes.len()];
        let mut labor = 0.;
        let mut payroll = 0.;
        // Work backwards from retail and intermediate orders before allocating scarce hours.
        for (process, plan) in catalog.processes.iter().zip(&mut plans).rev() {
            let (i, _) = process.outputs[0];
            let g = &goods[i];
            let capacity = country.production_factor(g)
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
            let batches = orders * capacity.sqrt() * margin.sqrt();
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
            labor_share.min(self.producer_cash / payroll)
        } else {
            labor_share
        };
        let mut input_orders = vec![0.; goods.len()];
        let mut inputs_used = vec![0.; goods.len()];
        self.worked_hours = plant_hours;
        let mut wages = rows
            .iter()
            .map(|r| r.produced * r.price_centimes as f64 * 0.72)
            .sum::<f64>();
        for (process, (batches, hours)) in catalog.processes.iter().zip(plans) {
            if batches <= 0. {
                continue;
            }
            let mut actual = batches * share;
            for &(i, q) in &process.inputs {
                input_orders[i] += batches * share * q;
                actual = actual.min(rows[i].inventory / q);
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

    fn buy_household_basket(
        &mut self,
        goods: &[Commodity],
        rows: &mut [CommodityState],
        household: &[f64],
    ) -> (Vec<f64>, f64) {
        let mut spending = 0.;
        let mut consumed = vec![0.; goods.len()];
        // Ration the cash budget within each tier, paying for physically available goods only.
        for essential in [true, false] {
            let cost: f64 = goods
                .iter()
                .enumerate()
                .filter(|(_, g)| staple(&g.commodity_id) == essential)
                .map(|(i, _)| household[i].min(rows[i].inventory) * rows[i].price_centimes as f64)
                .sum();
            let fraction = if cost > 0. {
                (self.household_cash / cost).min(1.)
            } else {
                0.
            };
            for (i, _) in goods
                .iter()
                .enumerate()
                .filter(|(_, g)| staple(&g.commodity_id) == essential)
            {
                consumed[i] = household[i].min(rows[i].inventory) * fraction;
                rows[i].inventory -= consumed[i];
            }
            spending += cost * fraction;
            self.household_cash = (self.household_cash - cost * fraction).max(0.);
        }
        (consumed, spending)
    }
}
