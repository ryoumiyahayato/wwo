use super::{FeederPlan, IndustrialBid, MacroEconomy};
use crate::formal_bootstrap::ai::enterprise_lifecycle::SupplyMandate;
use crate::formal_enterprise::IndustrialPlant;
use crate::formal_ledger::producer_clearing::PlantInvoice;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShiftGrant {
    pub batches: i64,
    pub ceiling: i64,
    pub market: bool,
}

pub(crate) enum ShiftFunding<'a> {
    #[cfg(test)]
    Unscheduled,
    Measure(&'a mut Vec<i64>, &'a mut bool),
    Granted(ShiftGrant),
}

pub(crate) struct ShiftBid {
    pub firm: String,
    pub market: String,
    pub center: String,
    pub recipe: String,
    pub costs: Vec<i64>,
    pub ready: bool,
    pub clearing: bool,
}

// Benefit from a first working batch in each recipe before scaling incumbents.
// Round in whole batches; choose canonical recipe and firm keys only on a
// true tie. Local clearing cash is never transferred across catchments.
pub(crate) fn allocate_shift_funding(
    bids: Vec<ShiftBid>, mut markets: BTreeMap<String, i64>, mut till: BTreeMap<String, i64>,
    feeders: &mut FeederPlan, ordinary_works: &BTreeMap<String, i64>,
) -> BTreeMap<String, ShiftGrant> {
    let mut grouped = BTreeMap::<String, Vec<ShiftBid>>::new();
    for bid in bids {
        if !bid.costs.is_empty() { grouped.entry(bid.market.clone()).or_default().push(bid); }
    }
    let mut grants = BTreeMap::<String, ShiftGrant>::new();
    for (market, bids) in grouped {
        let mut batches_by_recipe = BTreeMap::<&str, i64>::new();
        let budget = markets.entry(market).or_default();
        // Exhaust the original competition, including conditional restarts,
        // before extending a grant. A plant's first ordinary lot cannot
        // carry its extra machinery lots ahead of another ordinary bid.
        let mut extension = false;
        let has_extension = !ordinary_works.is_empty() && bids.iter().any(|bid|
            ordinary_works.get(&bid.firm).is_some_and(|&n| bid.costs.len() as i64 > n));
        loop {
            let feasible = |bid: &ShiftBid| -> Option<(ShiftGrant, ShiftGrant)> {
                let old = grants.get(&bid.firm).copied().unwrap_or_default();
                // A fixed crew can require several commissioned lots before
                // the first solvent run. Never award a loss-making prefix.
                let (index, &next) = bid.costs.iter().enumerate().skip(old.batches as usize)
                    .find(|(_, cost)| **cost >= 0)?;
                if has_extension && extension != ordinary_works.get(&bid.firm).is_some_and(|&n| index as i64 >= n) {
                    return None;
                }
                if !feeders.permits(&bid.firm, index as i64 + 1 - old.batches, &grants) { return None; }
                let local = till.get(&bid.center).copied().unwrap_or(0);
                let from_till = bid.clearing && next <= local + if old.market { 0 } else { old.ceiling };
                let from_market = next <= *budget + if old.market { old.ceiling } else { 0 };
                if !from_till && !from_market { return None; }
                Some((old, ShiftGrant { batches: index as i64 + 1, ceiling: next, market: !from_till }))
            };
            let next = bids.iter().filter_map(|bid| feasible(bid).map(|(old, award)| (bid, old, award)))
                .min_by(|(a, old_a, grant_a), (b, old_b, grant_b)| {
                    (!a.ready, batches_by_recipe.get(a.recipe.as_str()).copied().unwrap_or(0), old_a.batches,
                        grant_a.ceiling, a.recipe.as_str(), a.firm.as_str())
                        .cmp(&(!b.ready, batches_by_recipe.get(b.recipe.as_str()).copied().unwrap_or(0), old_b.batches,
                            grant_b.ceiling, b.recipe.as_str(), b.firm.as_str()))
                });
            let Some((bid, old, grant)) = next else {
                if extension || !has_extension { break; }
                extension = true;
                continue;
            };
            let local = till.entry(bid.center.clone()).or_default();
            if old.market { *budget += old.ceiling; } else { *local += old.ceiling; }
            if grant.market { *budget -= grant.ceiling; } else { *local -= grant.ceiling; }
            *batches_by_recipe.entry(&bid.recipe).or_default() += grant.batches - old.batches;
            feeders.assign(&bid.firm, grant.batches - old.batches);
            grants.insert(bid.firm.clone(), grant);
        }
    }
    grants
}

use serde::{Deserialize, Serialize};

pub(crate) const CARRIAGE: &str = "freight_service";

pub(super) fn weekly_restock(id: &str) -> bool {
    matches!(id, "steel" | "machinery" | "railway_equipment")
}

// Industrial staples can be ordered in weekly lots. Only realized domestic
// turnover builds a buffer, never a forecast, export or unfilled bid.
pub(super) fn industrial_buffer(id: &str) -> bool {
    weekly_restock(id) || matches!(id, "coal" | "raw_cotton" | "cotton_cloth" | "wool_cloth"
        | "iron_ore" | "coke" | "pig_iron" | "lumber" | "cement")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopReason {
    Retrofit,
    NoFundedDemand,
    MissingMaterials,
    NegativeMargin,
    ZeroMargin,
    InsufficientWorkingCash,
    InsufficientLabor,
    NegativeRoundedSurplus,
    OperatorStopped,
    InactiveOperator,
    Removed,
    CreditSuspension,
    Contested,
    CapacityLimit,
    ResourceLimit,
    Strike,
    MissingMarket,
    SubsidySuspended,
    InsufficientBacking,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct MaterialShortfall {
    pub good: String,
    pub required_milli: i64,
    pub reserve_milli: i64,
    pub local_milli: i64,
}

/// One-batch observations at dispatch, before market clearing changes prices and balances.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct PlantAssessment {
    pub center: String,
    pub crew: i64,
    pub labor_batches: i64,
    /// None when the opening shift bypasses the commission gate.
    pub commissioned_batches: Option<i64>,
    pub missing_materials: Vec<MaterialShortfall>,
    pub replacement_margin: f64,
    pub available_cash: Option<f64>,
    pub required_cash: f64,
    pub rounded_surplus: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct StoppedPlantAttribution {
    pub day: i64,
    /// The binding gate. Other simultaneous shortfalls remain measurable in assessment.
    pub reason: StopReason,
    /// None for sites excluded before a market quote was taken.
    pub assessment: Option<PlantAssessment>,
}

pub(crate) enum IndustrialRun {
    Produced(i64),
    Stopped(StopReason, Option<PlantAssessment>),
}

pub(crate) struct ShiftCapacity {
    pub batches: i64,
    pub crew: i64,
    pub labor_batches: i64,
    pub blocked_by: Option<StopReason>,
}

impl ShiftCapacity {
    pub fn limit(&mut self, limit: i64, reason: StopReason) {
        if self.batches > 0 && limit <= 0 {
            self.blocked_by = Some(reason);
        }
        self.batches = self.batches.min(limit);
    }
}

impl super::MarketInputs {
    pub(crate) fn commodity_index(&self, id: &str) -> Option<usize> {
        self.indexes.get(id).copied()
    }

    // Mirror LocalMarket::produce for direct, single-output extraction.
    // Joint products must go through the ordinary clearing of all outputs.
    pub(super) fn primary_labor(
        &self,
        country: &super::CountryInputs,
        id: &str,
    ) -> Option<(usize, f64)> {
        let index = self.indexes[id];
        // Untabled smallholders use the very same labor estimate as in
        // workshop clearing. A direct order does not create a new source.
        let hours = self.processes.iter().find_map(|p| p.primary_hours(index))?;
        let good = &self.commodities[index];
        let factor = match good.category.as_str() {
            "mineral_raw" | "energy_raw" => (country.industry as f64 / 100.).max(0.03),
            _ if id == "timber" => (country.agriculture as f64 / 100.).max(0.05),
            _ => country.production_factor(good),
        };
        (factor > 0.).then(|| (index, hours / factor))
    }

    pub(crate) fn lists_industrial_good(&self, id: &str) -> bool {
        self.commodities.iter().any(|good| good.commodity_id == id)
    }
}

// Only one closing watch per parallel post. Grade changes actual labor
// hours, while each completed batch retains its original weighted payroll.
fn closing_watch(posts:i64, parallel:i64, crew:i64, batches:i64, shift:i64,
    actual_hours:f64, watch:i64) -> (usize, f64, f64) {
    if posts <= 0 || posts > crew || batches <= 0 || watch <= 0 || watch > shift
        || !actual_hours.is_finite() || actual_hours <= 0. { return (0,0.,0.); }
    let ordinary = actual_hours * (posts as f64 / crew as f64);
    let slots = (posts * batches.min(parallel)).min(((ordinary + 1e-8) / watch as f64).floor() as i64);
    let weighted_hours = watch as f64 * (batches * crew * shift) as f64 / actual_hours;
    (slots.max(0) as usize, ordinary, weighted_hours)
}

impl MacroEconomy {
    pub(crate) fn request_upkeep(&mut self, center: &str, missing: Vec<(&str, i64)>) {
        let orders = self.industrial_orders.entry(center.to_owned()).or_default();
        for (id, milli) in missing {
            orders.entry(id.to_owned()).or_default().ordered += milli as f64 / 1000.;
        }
    }

    /// Choose the shift's actual bill of materials before quoting wages,
    /// replacement margin or freight. The plant and its prepaid lots stay intact.
    pub(crate) fn shift_recipe(&self, plant: &IndustrialPlant, center: &str,
        resources: Option<&super::resources::ResourceDay>) -> Option<IndustrialPlant> {
        if self.clichy_dispatch(plant, center) {
            // The catalogue rounds a fraction of a construction input to a
            // whole kg per lot. River-water treatment did not consume cement.
            let mut line = plant.clone();
            if self.clichy_cement_offset(plant, center) == 0 || plant.shift_capacity() <= plant.salin_first_batches() {
                line.inputs.remove("cement");
            }
            return Some(line);
        }
        if let (Some(resources), Some((id, units))) = (resources, plant.resource_lot()) {
            let idx = *self.inputs.indexes.get(id)?;
            let rates = resources.named_lift_cost(plant.district_id, idx, units);
            if rates != [0; 2] {
                let mut line = plant.clone();
                for (name, qty) in ["coal", "machinery"].into_iter().zip(rates) {
                    if qty > 0 { *line.inputs.entry(name.to_owned()).or_default() += qty; }
                }
                return Some(line);
            }
        }
        if plant.recipe == "preserving" && plant.outputs.contains_key("preserved_food") {
            let node = self.local.get(center)?;
            let meat = *plant.inputs.get("meat")?;
            let fish = *plant.inputs.get("fish")?;
            let total = meat.checked_add(fish)?;
            let stock = |good: &str| -> Option<i64> {
                let shelf = (node.goods.get(good)?.inventory.max(0.) * 1000.).floor() as i64;
                Some(shelf.saturating_add(plant.remaining_material_milli(good)))
            };
            let feed = super::single_preserving_feed(meat, fish, total, stock("meat")?, stock("fish")?)?;
            let omitted = if feed == "fish" { "meat" } else { "fish" };
            if plant.remaining_material_milli(omitted) > 0 { return None; }
            let mut line = plant.clone();
            line.inputs.remove(omitted);
            line.inputs.insert(feed.into(), total);
            return Some(line);
        }
        // Base steam mills can fire the same boiler with purchased wood.
        // Upgraded methods retain their own specified fuel and equipment.
        if plant.method.as_ref().is_some_and(|m| !matches!(m.id.as_str(),
            "flour_mill" | "oil_press" | "cotton_mill" | "wool_mill")) {
            return None;
        }
        let node = self.local.get(center)?;
        let recipe = crate::formal_population::workforce::production_recipe(&plant.recipe)?;
        if plant.recipe == "farm_livestock" {
            // Keep the registered pasture requirement while specializing the
            // output before wage, invoice and stock calculations.
            let mut line = plant.clone();
            let dairy = self.commission_batches(center, "milk", plant.outputs["milk"]) > 0;
            line.outputs.retain(|id, _| (id == "milk") == dairy);
            return Some(line);
        }
        let feed = &recipe.inputs.first()?.commodity_id;
        let mut changed = None;
        // A full by-product bin cannot block a funded primary order. Discard
        // that output at zero value before calculating margin or invoicing.
        if self.last_settlement_hour > 0 && plant.outputs.len() > 1
            && plant.outputs.iter().any(|(id, q)| self.commission_batches(center, id, *q) > 0) {
            let mut line = plant.clone();
            line.outputs.retain(|id, q| {
                let (stock, target) = self.joint_position(center, id);
                let lot = *q as f64 / 1000.;
                stock + lot <= (2. * target).max(lot)
            });
            if !line.outputs.is_empty() && line.outputs.len() < plant.outputs.len() {
                changed = Some(line);
            }
        }
        let catalog = &self.inputs;
        let product = &recipe.outputs.first()?.commodity_id;
        let output = catalog.indexes[product];
        let available = |id: &str, milli: i64| {
            let short = milli as f64 / 1000. - node.goods[id].inventory;
            short <= 0. || resources.is_some_and(|r| {
                if id == "crude_petroleum" && r.named_oil_only() { return false; }
                catalog.primary_labor(&catalog.countries[&node.unit], id)
                    .is_some_and(|(i,h)| r.capacity(i, h, None) >= short)
            })
        };
        // A mill can grind other locally deliverable cereals. Keep
        // the original yield and pay for the actual grain by mass.
        if catalog.milling_grains.contains(feed) && plant.outputs.len() == 1
            && catalog.commodities[output].category == "processed_food"
            && plant.remaining_material_milli(feed) == 0 {
            let qty = *plant.inputs.get(feed)?;
            if !available(feed, qty) || node.goods[feed].input_price() * qty as f64
                >= node.goods[product].unit_price() * plant.outputs[product] as f64 {
                let alternative = catalog.milling_grains.iter().filter(|id| {
                    !plant.inputs.contains_key(*id) && available(id, qty)
                        && (!available(feed, qty) || node.goods[*id].input_price() < node.goods[feed].input_price())
                        && catalog.commodities[catalog.indexes[*id]].unit_mass_kg
                            == catalog.commodities[catalog.indexes[feed]].unit_mass_kg
                }).min_by(|a,b| node.goods[*a].input_price().total_cmp(&node.goods[*b].input_price()));
                if let Some(id) = alternative {
                    let mut line = plant.clone();
                    line.inputs.remove(feed);
                    line.inputs.insert(id.clone(), qty);
                    changed = Some(line);
                }
            }
        }
        for rule in &catalog.heating {
            if !recipe.inputs.iter().skip(1).any(|i| i.commodity_id == rule.fuel)
                || plant.remaining_material_milli(&rule.fuel) > 0
                || plant.remaining_material_milli(&rule.alternative) > 0 {
                continue;
            }
            let Some(&qty) = plant.inputs.get(&rule.fuel) else { continue };
            if node.goods[&rule.fuel].inventory * 1000. >= qty as f64 { continue; }
            if plant.inputs.len() == 2 && plant.outputs.len() == 1
                && rule.covers_heat(catalog, catalog.indexes[feed], plant.inputs[feed] as f64,
                    output, plant.outputs[product] as f64, qty as f64) {
                changed.get_or_insert_with(|| plant.clone()).inputs.remove(&rule.fuel);
                break;
            }
            let alt = &rule.alternative;
            let required = rule.required_milli(qty)?
                .checked_add(plant.inputs.get(alt).copied().unwrap_or_default())?;
            if !available(alt, required) { continue; }
            let line = changed.get_or_insert_with(|| plant.clone());
            line.inputs.remove(&rule.fuel);
            line.inputs.insert(alt.clone(), required);
            break;
        }
        changed
    }

    pub(crate) fn commodity_index(&self, id: &str) -> Option<usize> {
        self.inputs.commodity_index(id)
    }

    // Development wage weights. Calibrate to the local workshop rate for
    // the base crew, keeping that same pay scale across candidate methods.
    pub(crate) fn pm_wages(&self, center: &str, recipe: &str, wage_bp: u16)
        -> impl Fn(&str, Option<&str>) -> Option<u32> {
        let base = crate::tech_pm::catalog().method(recipe).unwrap();
        let weight = |occupation: &str, skill: Option<&str>| match (occupation, skill) {
            ("farmer" | "laborer", None) => Some(1.),
            ("skilled_worker", None) => Some(1.5),
            ("skilled_worker", Some("engineering")) => Some(2.),
            _ => None,
        };
        let node = self.local.get(center);
        let value = |rows: &std::collections::BTreeMap<String, u32>, local: bool| {
            rows.iter().map(|(id, &q)| {
                let price = if local { node.unwrap().goods[id].unit_price() }
                    else { self.inputs.commodities[self.inputs.indexes[id]].base_price_centimes as f64 };
                price * f64::from(q) / 1000.
            }).sum::<f64>()
        };
        let piecework = |local| {
            let sales = value(&base.outputs_milli, local);
            0.72 * (sales - value(&base.inputs_milli, local)).max(0.10 * sales)
        };
        let reference = node.and_then(|n| n.workshop_hourly_wages.get(recipe))
            .map_or_else(|| piecework(false), |rate| rate * base.daily_hours() as f64);
        let payroll = if self.last_settlement_hour > 0 && node.is_some() {
            reference.min(piecework(true))
        } else { reference };
        let weighted = base.labor.iter().map(|j| f64::from(j.workers)
            * weight(&j.occupation_id, j.skill_id.as_deref()).unwrap()).sum::<f64>();
        let hourly = payroll * f64::from(wage_bp) / (10. * weighted * f64::from(base.hours_per_worker));
        move |job, skill| weight(job, skill).map(|w| (hourly * w).round().max(1.) as u32)
    }

    pub(crate) fn industrial_wage_bill(&self, plant: &IndustrialPlant, center: &str, crew: i64, wage_bp: u16) -> f64 {
        if let Some(m) = &plant.method {
            let wages = self.pm_wages(center, &plant.recipe, wage_bp);
            return m.labor.iter().map(|j| {
                let rate = wages(&j.occupation_id, j.skill_id.as_deref()).expect("catalogue occupation");
                f64::from(rate) * f64::from(j.workers) * f64::from(m.hours_per_worker)
            }).sum::<f64>() / 1000.;
        }
        let wage_multiplier = f64::from(wage_bp) / 10_000.;
        let local = self.local.get(center);
        let value = |rows: &std::collections::BTreeMap<String, i64>, spot: Option<&super::LocalMarket>| {
            rows.iter().map(|(id, qty)| {
                let price = if let Some(node) = spot {
                    node.goods[id].unit_price()
                } else {
                    self.inputs.commodities[self.inputs.indexes[id]].base_price_centimes as f64
                };
                price * *qty as f64 / 1000.
            }).sum::<f64>()
        };
        // Workshop rates include their own productivity and past product prices.
        // Price piecework on this line at current spot value added. Preserve the
        // opening minimum share, and charge landed premiums to the firm, not labor.
        let piecework = |spot| {
            let sale = value(&plant.outputs, spot);
            0.72 * crew as f64 / plant.workers_per_batch as f64
                * (sale - value(&plant.inputs, spot)).max(0.10 * sale)
        };
        let reference = local.and_then(|node| node.workshop_hourly_wages.get(&plant.recipe))
            .map_or_else(|| piecework(None), |hourly| hourly * (crew * 8) as f64);
        let wage = if self.last_settlement_hour > 0 && local.is_some() {
            reference.min(piecework(local))
        } else {
            reference
        };
        wage_multiplier * wage
    }

    // A processor may bid above spot for missing inputs only to
    // the extent that its other ingredients and funded sales cover the lot.
    // Add no new demand: the bulk matcher checks the actual order book again.
    pub(crate) fn price_workshop_shortages(&mut self) {
        use crate::formal_population::workforce::opening_recipes;
        for (center, node) in &self.local {
            if node.input_orders.is_empty() { continue; }
            let named_oil = self.named_oil_center(center);
            let mut cash = node.producer_cash - self.industrial_payroll.get(center).copied().unwrap_or_default();
            let open = |id: &str| {
                let requested = node.input_orders.get(id).copied().unwrap_or_default();
                let taken = node.material_turnover.get(id).copied().unwrap_or_default();
                (requested - taken).max(0.)
            };
            for recipe in opening_recipes().iter().filter(|r|
                !r.inputs.is_empty() && self.inputs.anonymous_quote_permitted(&r.recipe_id)
                    && !(named_oil && r.recipe_id == "oil_refinery")) {
                if cash <= 0. { break; }
                // A joint process can replenish any deficient product.
                // Count receipts only for the part of each output already
                // covered by orders, never for an unsold co-product.
                let supported = |product: &crate::formal_population::workforce::RecipeOutput| {
                    let id = &product.commodity_id;
                    let [paid, pending] = node.funded_household_orders(id);
                    let demand = open(id) + paid + pending + node.paid_order_rate(id)
                        + node.workshop_exports(id);
                    let committed = self.industrial_output_milli.get(center).and_then(|rows| rows.get(id))
                        .copied().unwrap_or_default() as f64 / 1000.;
                    (demand - committed - node.bulk_inventory(id)).max(0.) / product.units
                };
                let needed = recipe.outputs.iter().map(supported).fold(0., f64::max);
                if needed <= 0. { continue; }
                let sale = recipe.outputs.iter().map(|p| {
                    node.goods[&p.commodity_id].unit_price() * p.units * (supported(p) / needed)
                }).sum::<f64>();
                let cost = recipe.inputs.iter().map(|i| node.goods[&i.commodity_id].input_price() * i.units).sum::<f64>();
                if cost >= sale { continue; }
                let batches = needed.min(cash / sale);
                let short = |i: &crate::formal_population::workforce::RecipeOutput| {
                    let good = &i.commodity_id;
                    (batches * i.units - node.goods[good].inventory).min(open(good)).max(0.)
                };
                let missing = recipe.inputs.iter().filter(|i| short(i) > 0.).count();
                if missing == 0 { continue; }
                let allowance = 0.5 * (1. - 0.72) * (sale - cost) / missing as f64;
                let bids = self.industrial_bids.entry(center.clone()).or_default();
                for input in &recipe.inputs {
                    let quantity = short(input);
                    let good = &input.commodity_id;
                    if quantity <= 0. || bids.contains_key(good) { continue; }
                    let limit = node.goods[good].input_price() + allowance / input.units;
                    bids.insert(good.clone(), vec![IndustrialBid { units_per_day: quantity, landed_limit: limit, cover: None, rail_milli: None }]);
                    cash -= quantity * limit;
                }
            }
        }
    }

    // book_trade pays the carrier outside the retail book. Use that turnover
    // once at the paying catchment, including trips completed before dispatch
    // of the next shift. It predicts orders, never credits the producer till.
    pub(crate) fn carriage_fares(&self) -> std::collections::BTreeMap<String, f64> {
        let mut fares = std::collections::BTreeMap::new();
        for row in self.fulfillable_shipments().chain(&self.last_arrivals)
            .filter(|s| s.dispatch_hour == self.last_settlement_hour) {
            if let Some(carriage) = &row.carriage {
                *fares.entry(self.receiving_market(row)).or_default() += carriage.fare_centimes as f64;
            }
        }
        fares
    }

    fn paid_carriage_units(&self, center: &str, good: &str) -> f64 {
        if good != CARRIAGE { return 0.; }
        let node = &self.local[center];
        let fares = self.fulfillable_shipments().chain(&self.last_arrivals)
            .filter(|s| s.dispatch_hour == self.last_settlement_hour && s.destination == node.unit)
            .filter(|s| self.receiving_market(s) == center)
            .filter_map(|s| s.carriage.as_ref())
            .map(|c| c.fare_centimes as f64)
            .sum::<f64>();
        fares / node.goods[good].unit_price()
    }

    pub(crate) fn commissioned_orders(&self, center: &str, good: &str) -> (f64, f64) {
        let (sales, open) = self.commodity_orders(center, good);
        (sales + self.paid_carriage_units(center, good), open)
    }

    pub(crate) fn commodity_orders(&self, center: &str, good: &str) -> (f64, f64) {
        let node = &self.local[center];
        let [retail, pending] = node.funded_household_orders(good);
        let materials = node.material_turnover.get(good).copied().unwrap_or_default();
        let requested = node.input_orders.get(good).copied().unwrap_or_default();
        let turnover = retail + materials + node.paid_order_rate(good) + node.funded_export_turnover(good);
        let open = pending + (requested - materials).max(0.)
            + node.export_bids.get(good).copied().unwrap_or_default();
        (turnover, open)
    }

    pub(crate) fn offer_paper_work(&mut self, day:i64, orders:BTreeMap<String,f64>,
        inbound:&BTreeMap<(String,String),f64>) {
        for row in self.industrial_orders.values_mut().filter_map(|goods|goods.get_mut("paper")) {
            row.pending_assets=0.;
        }
        if orders.is_empty() {return;}
        // Old saves record accepted export requests only on the supplier.
        // Wait for one complete clearing if their recipients are unknown.
        let mut exports=0.;
        let mut forwarded=0.;
        for node in self.local.values() {
            exports+=node.export_bids.get("paper").copied().unwrap_or_default();
            if let Some((date,q))=node.paper_forwarded {
                if date!=day {return;}
                forwarded+=q;
            }
        }
        if (exports-forwarded).abs()>1e-9*exports.max(1.) {return;}
        for (center,quantity) in orders {
            let Some(node)=self.local.get(&center) else {continue};
            let placed=node.paper_forwarded.map_or(0.,|(_,q)|q);
            let arriving=inbound.get(&(center.clone(),"paper".into())).copied().unwrap_or_default();
            // Today's shelf and undelivered batches are netted at the plant,
            // jointly with ordinary sales. This order earns no turnover.
            let pending=(quantity-placed-arriving).max(0.);
            if pending>0. {
                self.industrial_orders.entry(center).or_default().entry("paper".into())
                    .or_default().pending_assets=pending;
            }
        }
    }

    // One-off print and overhaul orders share the session book. Equipment
    // remains on its own capital path and is never annualized here.
    fn paper_session(&self,center:&str,good:&str)->f64 {
        if !matches!(good, "paper" | "coal" | "pig_iron" | "lumber" | "steel") {return 0.;}
        self.industrial_orders.get(center).and_then(|rows|rows.get(good)).map_or(0.,|q|q.pending_assets)
    }

    pub(crate) fn committed_output(&self, center: &str, good: &str) -> f64 {
        self.industrial_output_milli.get(center).and_then(|goods| goods.get(good))
            .copied().unwrap_or_default() as f64 / 1000.
    }

    pub(crate) fn domestic_supply_shortfall(&self, center: &str, good: &str) -> f64 {
        let node = &self.local[center];
        (node.funded_daily_orders(good) + node.shift_shelf_credit(good) - node.bulk_inventory(good) - self.committed_output(center, good)).max(0.)
    }

    // Free counter balance before any hypothetical output. A negative
    // balance must be covered by the workshop before it can offer a lot.
    pub(crate) fn unclaimed_machine_stock(&self, center: &str) -> f64 {
        let good = "machinery";
        let node = &self.local[center];
        let (turnover, open) = self.commissioned_orders(center, good);
        let pending = self.industrial_orders.get(center).and_then(|rows| rows.get(good))
            .map_or(0., |order| order.pending_assets);
        let reserve = if industrial_buffer(good) {
            6. * (turnover - node.funded_export_turnover(good)).max(0.)
        } else { 0. };
        node.bulk_inventory(good) - reserve - turnover - open - pending - node.shift_shelf_credit(good)
    }

    pub(crate) fn commissioning_shortfall(&self, center: &str, good: &str) -> f64 {
        let (turnover, open) = self.commissioned_orders(center, good);
        // Services expire at clearing. Physical stock and today's undelivered
        // production are disjoint until the local settlement adds the latter.
        let shelf = if self.target_stock_days(good) == Some(0.) { 0. }
            else { self.local[center].bulk_inventory(good).max(0.) };
        // Industrial inputs and equipment are bought in lots. Reserve up to six
        // more days of local consumption. Count exports only once. Refill
        // at most one day's sales plus the uncovered open book per shift.
        let reserve = if industrial_buffer(good) {
            6. * (turnover - self.local[center].funded_export_turnover(good)).max(0.)
        } else { 0. };
        let available = (shelf - reserve).max(0.);
        let pending = self.industrial_orders.get(center).and_then(|orders| orders.get(good))
            .map_or(0., |order| order.pending_assets);
        // Equipment and individual paper orders are one-off lots. They must not enter the
        // seven-day sales multiplier or compete a second time with cargo.
        let node = &self.local[center];
        let committed = self.committed_output(center, good);
        // Open workshop bids are net of that shift's original shelf, whereas
        // daily turnover, retail orders and equipment commitments are not.
        let pending = pending + node.shift_shelf_credit(good);
        if node.net_restock.contains(good) {
            // The freight clearing already used all unprotected stock once
            // across buyers. Only domestic replacement still nets the shelf.
            let export = node.export_bids.get(good).copied().unwrap_or_default();
            let domestic = (turnover + open - export + pending - available).max(0.);
            return (domestic + export - committed).max(0.);
        }
        (turnover + open + pending - available - committed).max(0.)
    }

    pub(crate) fn commission_batches(&self, center: &str, good: &str, lot_milli: i64) -> i64 {
        Self::lots_for_shortfall(self.commissioning_shortfall(center, good), lot_milli)
    }

    /// Gross and uncovered orders in MWh. New sites have no residential concession.
    pub(crate) fn circuit_orders(&self, plant: Option<&IndustrialPlant>, center: &str, good: &str) -> Option<(f64, f64)> {
        if !self.inputs.separate_power_circuits || good != "electricity_service" { return None; }
        let node = &self.local[center];
        let residential = node.power.as_ref().filter(|p| !p.released)
            .and_then(|p| p.generation_milli_mwh.get("firm:paris_clichy_1890"))
            .copied().unwrap_or_default();
        let (orders, supplied) = if plant.is_some_and(IndustrialPlant::clichy_meter) {
            let [paid, pending] = node.funded_household_orders(good);
            let total = plant.and_then(|p| self.metered_contract(p, center))
                .map_or(paid + pending, |(units, _)| units as f64 / 1000.);
            (total, residential)
        } else {
            if self.inputs.industrial_feeders {
                if let Some(p) = plant { return Some(self.station_orders(center, &p.firm())); }
            }
            let used = node.material_turnover.get(good).copied().unwrap_or_default();
            let requested = node.input_orders.get(good).copied().unwrap_or_default();
            let total = self.industrial_output_milli.get(center).and_then(|goods| goods.get(good))
                .copied().unwrap_or_default();
            (used.max(requested), total - residential)
        };
        Some((orders, (orders - supplied as f64 / 1000.).max(0.)))
    }

    pub(crate) fn plant_shortfall(&self, plant: &IndustrialPlant, center: &str, good: &str) -> f64 {
        self.circuit_orders(Some(plant), center, good)
            .map_or_else(|| self.commissioning_shortfall(center, good), |(_, missing)| missing)
    }

    pub(crate) fn oil_refill_batches(&self, plant: &IndustrialPlant, center: &str, oil_refill: f64) -> i64 {
        let good = "kerosene";
        let Some(&qty) = plant.outputs.get(good) else { return 0 };
        let left = (oil_refill - self.committed_output(center, good)).max(0.);
        if plant.original_still_batches() > 0 { plant.output_lots(good, qty).funded_batches(left) }
        else { Self::lots_for_shortfall(left, qty) }
    }

    pub(crate) fn plant_commission(&self, plant: &IndustrialPlant, center: &str, good: &str, lot: i64) -> i64 {
        if plant.original_still_batches() > 0 {
            return plant.output_lots(good, lot).funded_batches(self.plant_shortfall(plant, center, good));
        }
        if !plant.clichy_meter() || good != "electricity_service" {
            return Self::lots_for_shortfall(self.plant_shortfall(plant, center, good), lot);
        }
        Self::lots_for_shortfall(self.power_sale_batches(plant, center) * lot as f64 / 1000., lot)
    }

    pub(crate) fn metered_output(&self, plant: &IndustrialPlant) -> bool {
        plant.clichy_meter() || self.inputs.separate_power_circuits && plant.outputs.contains_key("electricity_service")
    }

    pub(crate) fn power_sale_batches(&self, plant: &IndustrialPlant, center: &str) -> f64 {
        let good = "electricity_service";
        if let Some((_, missing)) = self.circuit_orders(Some(plant), center, good) {
            return missing * 1000. / plant.outputs[good] as f64;
        }
        // Only paid household turnover and still-funded household bids reach
        // this residential circuit. Other generators serve a different bus.
        let node = &self.local[center];
        let [paid, open] = node.funded_household_orders(good);
        let generated = node.power.as_ref().filter(|p| !p.released)
            .and_then(|p| p.generation_milli_mwh.get("firm:paris_clichy_1890")).copied().unwrap_or(0);
        (1000. * (paid + open) - generated as f64).max(0.) / plant.outputs[good] as f64
    }

    pub(crate) fn lots_for_shortfall(shortfall: f64, lot_milli: i64) -> i64 {
        let net = shortfall * 1000.;
        // Scenario assumption: leave residuals below 2.5% of a lot to fractional
        // workshops. Apply the threshold to the last lot, not just the first.
        let lot = lot_milli as f64;
        let whole = (net / lot).floor();
        whole as i64 + i64::from(net - whole * lot >= (lot * 0.025).max(1.))
    }

    pub(crate) fn joint_position(&self, center: &str, good: &str) -> (f64, f64) {
        let node = &self.local[center];
        let (paid, open) = self.commissioned_orders(center, good);
        let days = self.target_stock_days(good).unwrap_or_default().max(1.);
        let stock = node.bulk_inventory(good);
        let committed = self.committed_output(center, good);
        let credit = node.shift_shelf_credit(good);
        if self.inputs.industry_lamp_room && good == "kerosene" {
            if let Some(household) = node.joint_lamp_window(&self.inputs, self.last_settlement_hour / 24, days) {
                let [sold, pending] = node.funded_household_orders(good);
                let export = if node.net_restock.contains(good) {
                    node.export_bids.get(good).copied().unwrap_or_default()
                } else { 0. };
                // Today's paid refill still releases the shelf once. Only
                // the multi-day joint-output ceiling uses the burn window.
                let domestic = household + (paid + open - sold - pending - export).max(0.) * days + credit;
                let used = if node.net_restock.contains(good) { stock.min(domestic) } else { stock };
                return (used + committed, domestic + export);
            }
        }
        if node.net_restock.contains(good) {
            // A net inquiry is a single lot, not a recurring daily order.
            // Existing stock cannot cover it again at the joint-output gate.
            let export = node.export_bids.get(good).copied().unwrap_or_default();
            let domestic = (paid + open - export).max(0.) * days + self.paper_session(center, good) + credit;
            return (stock.min(domestic) + committed, domestic + export);
        }
        (stock + committed, (paid + open) * days + self.paper_session(center, good) + credit)
    }

    pub(crate) fn joint_capacity(&self, plant: &IndustrialPlant, center: &str, wages: f64) -> i64 {
        let original = plant.original_still_batches();
        if original > 0 && self.last_settlement_hour > 0 {
            let Some(node) = self.local.get(center) else { return 0 };
            let Some(method) = &plant.method else { return original };
            // The original batch has no chemical output. Price the expansion
            // against the room left after the original kerosene is received.
            let materials = plant.inputs.iter().map(|(id, q)| node.goods[id].input_price() * *q as f64 / 1000.).sum::<f64>();
            return original + super::local::joint_limit(method.outputs_milli.iter().map(|(id, &qty)| {
                let (stock, target) = self.joint_position(center, id);
                let lots = plant.output_lots(id, i64::from(qty));
                (lots.interval(original, 1) as f64 / 1000., node.goods[id].unit_price(),
                    stock + lots.total(original) as f64 / 1000., target)
            }), wages + materials).floor() as i64;
        }
        if plant.outputs.len() < 2 || self.last_settlement_hour == 0 { return i64::MAX; }
        let Some(node) = self.local.get(center) else { return i64::MAX };
        let materials = plant.inputs.iter().map(|(id, q)| node.goods[id].input_price() * *q as f64 / 1000.).sum::<f64>();
        let limit = |cost| super::local::joint_limit(plant.outputs.iter().map(|(id, q)| {
            let (stock, target) = self.joint_position(center, id);
            (*q as f64 / 1000., node.goods[id].unit_price(), stock, target)
        }), wages + cost).floor() as i64;
        let public = limit(materials);
        if self.inputs.industry_field_supply && public == 0 {
            if let Some(quote) = plant.balakhany_cost {
                let kg = plant.inputs["crude_petroleum"];
                let saving = quote.saving_milli(kg,node.goods["crude_petroleum"].input_price());
                return limit(materials - saving / 1000.).min(1);
            }
        }
        public
    }

    pub(crate) fn industrial_input_price(&self, center: &str, good: &str) -> f64 {
        self.local[center].goods[good].input_price()
    }

    /// Opening materials belong to the plant. Further inputs are processed from
    /// the plant’s local spot market, which receives the finished goods and by-products.
    #[cfg(test)]
    pub(crate) fn process_industrial_materials(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        prior: i64,
        capacity: i64,
        crew: i64,
        ledger: &mut crate::formal_ledger::Ledger,
        minute: i64,
    ) -> std::io::Result<i64> {
        let shift = ShiftCapacity { batches: capacity, crew, labor_batches: capacity, blocked_by: None };
        // Standalone fixtures describe a historical opening at a known batch.
        let stock = plant.legacy_materials(prior);
        let line = plant.shift_stock(Some(&stock), None);
        let alternative = self.shift_recipe(&line, center, None);
        let line = alternative.as_ref().unwrap_or(&line);
        Ok(match self.process_industrial_materials_with_wages(line, center, shift, 10_000, true, None, None, ledger, minute, None)? {
            IndustrialRun::Produced(batches) => batches,
            IndustrialRun::Stopped(..) => 0,
        })
    }
    #[cfg(test)]
    pub(crate) fn process_industrial_materials_with_wages(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        shift: ShiftCapacity,
        wage_bp: u16,
        operating: bool,
        mandate: Option<&SupplyMandate>,
        suppliers: Option<(&mut super::LocalInputs, &mut f64)>,
        ledger: &mut crate::formal_ledger::Ledger,
        minute: i64,
        clearing: Option<(&mut Vec<PlantInvoice>, u16, &mut i64)>,
    ) -> std::io::Result<IndustrialRun> {
        self.process_industrial_shift(plant, center, shift, wage_bp, operating, mandate,
            suppliers, ledger, minute, clearing, ShiftFunding::Unscheduled, None, false, 0, 0., None, &mut None, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_industrial_shift(
        &mut self,
        plant: &IndustrialPlant,
        center: &str,
        mut shift: ShiftCapacity,
        wage_bp: u16,
        operating: bool,
        mandate: Option<&SupplyMandate>,
        suppliers: Option<(&mut super::LocalInputs, &mut f64)>,
        ledger: &mut crate::formal_ledger::Ledger,
        minute: i64,
        clearing: Option<(&mut Vec<PlantInvoice>, u16, &mut i64)>,
        funding: ShiftFunding<'_>,
        roster: Option<crate::formal_enterprise::IndustryRoster<'_>>,
        rubber_cover: bool,
        machine_interest_milli: i64,
        oil_refill: f64,
        namdang_cover: Option<f64>,
        dispatch: &mut Option<super::local::GeneratorDispatch>,
        mut still: Option<(&str, &mut Option<crate::formal_enterprise::still_cost::StillCost>)>,
    ) -> std::io::Result<IndustrialRun> {
        let crew = shift.crew;
        let pay = self.shift_pay(plant, center, crew, wage_bp);
        let wages = pay.first;
        let joint_capacity = self.joint_capacity(plant, center, pay.joint_wage(plant));
        let ordinary = clearing.as_ref().filter(|(_, base, _)| *base < wage_bp)
            .map_or(pay, |(_, base, _)| self.shift_pay(plant, center, crew, *base));
        let staffing = roster.and_then(|r| {
            let base = clearing.as_ref().map_or(wage_bp, |(_, bp, _)| (*bp).min(wage_bp));
            let job = plant.method.as_ref()?.labor.iter().find(|j| j.skill_id.is_none()
                && matches!(j.occupation_id.as_str(), "farmer" | "laborer"))?;
            let rate = |bp| self.pm_wages(center, &plant.recipe, bp)(&job.occupation_id, None).map(f64::from);
            Some((r, rate(base)?, rate(wage_bp)?))
        });
        let metered = self.metered_output(plant);
        // The target includes ordinary commissions. A preceding workshop
        // can cover it between the funding pass and this shift.
        let machine_batches = if machine_interest_milli > 0 && operating && mandate.is_none() {
            plant.outputs.get("machinery").filter(|&&lot| lot > 0).map_or(0, |&lot| {
                let produced = self.industrial_output_milli.get(center)
                    .and_then(|rows| rows.get("machinery")).copied().unwrap_or_default();
                let missing = machine_interest_milli.saturating_sub(produced);
                if missing > 0 { 1 + (missing - 1) / lot } else { 0 }
            })
        } else { 0 };
        let commission = ((self.last_settlement_hour > 0 || metered) && self.local.contains_key(center)).then(|| {
            if plant.namdang_site() {
                return i64::from(namdang_cover.is_some_and(|cover| self.namdang_order(cover)));
            }
            plant.outputs.iter().map(|(good, qty)| {
                let ordinary = self.plant_commission(plant, center, good, *qty);
                if oil_refill > 0. && good == "kerosene" && operating && mandate.is_none() {
                    // Ordinary domestic and net export commissions count toward
                    // the same target. Prior plants' unposted output covers both.
                    return ordinary.max(self.oil_refill_batches(plant, center, oil_refill));
                }
                if good == "machinery" { ordinary.max(machine_batches) } else { ordinary }
            }).max().unwrap_or_default()
        });
        // Inspect the real shift, after earlier plants have committed their output.
        // Funding probes must not add a second observation of the same factory.
        #[cfg(feature = "cycle-observer")]
        if !matches!(&funding, ShiftFunding::Measure(..)) && self.local.contains_key(center) {
            let node = &self.local[center];
            for (good, &lot) in &plant.outputs {
                let (turnover, open) = self.commissioned_orders(center, good);
                let pending = self.industrial_orders.get(center).and_then(|q| q.get(good))
                    .map_or(0., |q| q.pending_assets);
                let shelf = node.bulk_inventory(good);
                let eligible = if self.target_stock_days(good) == Some(0.) { 0. } else { shelf.max(0.) };
                let credit = node.shift_shelf_credit(good);
                let paid_exports = node.funded_export_turnover(good);
                let reserve = if industrial_buffer(good) { 6. * (turnover - paid_exports).max(0.) } else { 0. };
                let circuit = self.circuit_orders(Some(plant), center, good);
                let rules = serde_json::json!({
                    "metered": metered, "circuit": circuit, "namdang": plant.namdang_site(),
                    "namdang_cover": namdang_cover, "still": plant.original_still_batches() > 0,
                    "machine_interest_milli": machine_interest_milli, "machine_batches": machine_batches,
                    "oil_refill": oil_refill, "mandate": mandate.is_some(), "operating": operating,
                    "joint_capacity": joint_capacity, "last_settlement_hour": self.last_settlement_hour
                });
                eprintln!("{}", format!("CYCLE_DEMAND {}", serde_json::json!({
                    "minute": minute, "center": center, "firm": plant.firm(), "site": plant.site(),
                    "good": good, "lot_milli": lot, "turnover": turnover, "open": open,
                    "pending_assets": pending, "raw_orders": turnover + open + pending,
                    "shift_shelf_credit": credit, "inventory": node.goods[good].inventory,
                    "shelf": shelf, "eligible": eligible, "reserve": reserve, "protected": eligible.min(reserve),
                    "available": (eligible - reserve).max(0.), "committed": self.committed_output(center, good),
                    "export_bids": node.export_bids.get(good).copied().unwrap_or_default(),
                    "net_restock": node.net_restock.contains(good), "exports": node.goods[good].exports,
                    "funded_exports": paid_exports, "generic_shortfall": self.commissioning_shortfall(center, good),
                    "shortfall": self.plant_shortfall(plant, center, good),
                    "ordinary_batches": self.plant_commission(plant, center, good, lot),
                    "commission": commission, "rules": rules
                })));
            }
        }
        // A shortage mandate still needs collection from the named source
        // in both passes. An explicit zero commission remains a demand stop.
        // Namdang uses its own order and dedicated coal route.
        if self.last_settlement_hour > 0 && commission.is_none_or(|n| n > 0)
            && !plant.namdang_site() && plant.outputs.len() == 1
            && self.local.get(center).is_some_and(|node| node.short_legs.started())
            && plant.outputs.first_key_value().is_some_and(|(good, &qty)| {
                qty > 0 && matches!(good.as_str(), "timber" | "coal" | "iron_ore")
                    && mandate.map_or(commission.is_some(), |m| m.good == *good && m.batches > 0)
                    && plant.resource_lot().is_some_and(|(source, _)| source == good.as_str())
                    && self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg > 0
                    && suppliers.as_ref().is_some_and(|(input, _)| input.resources.short_legs_active()
                        && input.resources.collection_leg(plant.district_id, good).is_none())
            })
        {
            shift.limit(0, StopReason::CapacityLimit);
        }
        let sale_limit = if metered && mandate.is_none() && commission.is_some() {
            self.power_sale_batches(plant, center)
        } else { f64::INFINITY };
        let contract = self.metered_contract(plant, center);
        let limited_dispatch = self.clichy_dispatch(plant, center) && mandate.is_none();
        let retained = self.clichy_cement_offset(plant, center);
        let skip = |id: &str| if id == "cement" { retained } else { 0 };
        let input_lots = |id: &str, n: i64| (n - skip(id)).max(0);
        let avenue = if metered && mandate.is_none() && commission.is_some() {
            self.avenue_terms(plant, center)
        } else { None };
        let feeder = plant.inputs.contains_key("electricity_service").then(||
            self.feeder_limit(center, &plant.firm(), matches!(&funding, ShiftFunding::Measure(..)))).flatten();
        let Some(market) = self.markets.get_mut(&plant.polity) else {
            return Ok(IndustrialRun::Stopped(StopReason::MissingMarket, None));
        };
        // The local wholesaler finances commissioned batches. Material purchases
        // return to its producers; the value added funds wages and proprietor income.
        let local = self.local.get(center);
        let due = Self::producer_receipts_due(&self.producer_receipts, &plant.polity);
        // An indivisible invoice needs a solvent buyer. Do not pre-sell
        // today's output to finance itself or count the same till twice.
        let market_cash = market.available_trade_budget(ledger, due);
        let clearing_cash = clearing.as_ref().map_or(0, |(_, _, room)| **room);
        let grant = if let ShiftFunding::Granted(grant) = &funding { Some(*grant) } else { None };
        let buyer = grant.map_or(market_cash.max(clearing_cash), |q| {
            q.ceiling.min(if q.market { market_cash } else { clearing_cash })
        });
        let stock = |good: &str| local.map_or(&market.commodities[good], |node| &node.goods[good]);
        let market_stock_milli = |good: &str| {
            let shelf = (stock(good).inventory.max(0.) * 1000. * plant.charges_per_milli(good) as f64).floor() as i64;
            if good != "electricity_service" { return shelf; }
            if local.is_none() { return 0; }
            feeder.map_or(shelf, |limit| if grant.is_none() { limit } else { shelf.min(limit) })
        };
        let revenue = plant.outputs.iter().map(|(good, qty)| {
            let price = mandate.filter(|m| m.good == *good).map_or_else(||
                contract.map_or_else(|| stock(good).unit_price(), |(_, price)| price), |m| m.price);
            price * *qty as f64 / 1000.
        }).sum::<f64>();
        let replacement_price = |good: &str, n:i64| {
            if good == "crude_petroleum" && commission.is_some_and(|n| n > 0) {
                if let Some(q) = plant.balakhany_cost {
                    return q.average_price(plant.inputs[good].saturating_mul(n),stock(good).input_price());
                }
            }
            stock(good).input_price()
        };
        let unit_materials = |n| plant.inputs.iter().filter(|(id, _)| skip(id) == 0)
            .map(|(good, qty)| replacement_price(good,n) * plant.charge_milli(good, *qty) / 1000.).sum::<f64>();
        let materials = unit_materials(1);
        let added = if retained > 0 {
            plant.inputs.get("cement").map_or(0., |q| stock("cement").input_price() * *q as f64 / 1000.)
        } else { 0. };
        let budget = |n: i64| if n > 1 && plant.balakhany_cost.is_some() { unit_materials(n) }
            else if retained > 0 && n > retained { materials + added * (n - retained) as f64 / n as f64 }
            else { materials };
        let mixed_still = plant.mixed_still();
        let shared = (pay.shared || mixed_still) && mandate.is_none();
        let gross_sale = |n: i64| {
            if mixed_still {
                plant.outputs.iter().map(|(good, qty)| {
                    let price = mandate.filter(|m| m.good == *good)
                        .map_or_else(|| stock(good).unit_price(), |m| m.price);
                    price * plant.output_lots(good, *qty).total(n) as f64 / 1000.
                }).sum::<f64>()
            } else if let Some(orders) = avenue {
                let lot = plant.outputs["electricity_service"] as u64;
                let generated = (n.max(0) as u64).saturating_mul(lot);
                let domestic = revenue * (generated.min(orders.home) as f64 / lot as f64);
                domestic + orders.supply(generated).1 as f64
            } else { revenue * sale_limit.min(n as f64) }
        };
        let mut cap = commission.unwrap_or(i64::MAX);
        // An unlit field may back only the first working, on already
        // available material. Keep the next lot and the cart's oil intact.
        if self.inputs.industry_field_supply && plant.balakhany_cost.is_some_and(|q|q.starting()) {
            cap = cap.min(1);
        }
        if self.inputs.industry_field_supply && plant.balakhany_cost.is_some() && cap > 1 {
            let public = plant.inputs.iter().map(|(good,qty)|stock(good).input_price() * *qty as f64 / 1000.).sum::<f64>();
            if gross_sale(2) - gross_sale(1) <= public + pay.total(2) - pay.total(1) { cap = 1; }
        }
        if cap > 1 && sale_limit < cap as f64
            && gross_sale(cap) - gross_sale(cap - 1) <= materials + (if cap > retained { added } else { 0. })
                + pay.total(cap) - pay.total(cap - 1) {
            cap -= 1;
        }
        let priced = shift.batches.min(cap).min(if mixed_still { joint_capacity } else { i64::MAX })
            .min(pay.added.filter(|_| !mixed_still).map_or(i64::MAX, |(limit, _)| limit)).max(1);
        let replacement_margin = if shared {
            gross_sale(priced) / priced as f64 - budget(priced) - pay.total(priced) / priced as f64
        } else { gross_sale(1) - materials - wages };
        let viable = |n: i64| !shared || (n > 0 && gross_sale(n) > budget(n) * n as f64 + pay.total(n));
        let minimum = if shared { (1..=priced).find(|&n| viable(n)).unwrap_or(1) } else { 1 };
        let available = local.map(|node| {
            (node.producer_cash - self.industrial_payroll.get(center).copied().unwrap_or(0.))
                .max(0.)
        });
        let spot_value = |batches: i64| plant.inputs.iter().map(|(id, qty)| {
            let spot = (input_lots(id, batches).saturating_mul(*qty) - plant.paid_charges(id)).max(0);
            plant.charge_milli(id, spot) / 1000. * stock(id).input_price()
        }).sum::<f64>();
        let settlement = |batches: i64| {
            let purchase = spot_value(batches).round() as i64;
            let payroll = pay.total(batches);
            let invoice = gross_sale(batches).round() as i64;
            let surplus = invoice - purchase - payroll.round() as i64;
            let base_pay = ordinary.total(batches);
            let draw = base_pay + (invoice - purchase - base_pay.round() as i64) as f64;
            (invoice, draw.max(payroll + surplus as f64), surplus)
        };
        let still_bill = |n: i64, direct: Option<&BTreeMap<String,i64>>| crate::formal_enterprise::still_cost::Bill::at_dispatch(
            plant, n, crew, |good| replacement_price(good,n),
            |id| mandate.filter(|m| m.good == id).map_or_else(|| stock(id).unit_price(), |m| m.price),
            direct, gross_sale(n), budget(n) * n as f64, spot_value(n), pay.total(n), settlement(n).2);
        if let Some((operator, dst)) = still.as_mut() {
            **dst = Some(crate::formal_enterprise::still_cost::StillCost {
                field_quote: plant.balakhany_cost,
                minute, prior_close_hour: self.last_settlement_hour, account: plant.account(), operator: (*operator).to_owned(),
                method: plant.method.as_ref().map_or_else(|| plant.recipe.clone(), |m| m.id.clone()),
                original: plant.branobel_original, commission_batches: commission, mandate: mandate.is_some(),
                quote: still_bill(if shared { priced } else { 1 }, None),
                executed: None, advanced: false, credit_stock_used: BTreeMap::new(),
            });
        }
        let site = plant.site();
        let account = plant.account();
        if metered && self.inputs.separate_power_circuits && !matches!(&funding, ShiftFunding::Measure(..)) {
            let n = if shared { priced } else { 1 };
            *dispatch = Some(super::local::GeneratorDispatch {
                account: account.clone(),
                priced_batches: n,
                quoted_sale_centimes: gross_sale(n),
                quoted_payroll_centimes: pay.total(n),
                replacement_centimes: materials * n as f64,
                quoted_spot_centimes: spot_value(n),
                materials: plant.inputs.iter().map(|(id, qty)| {
                    let row = stock(id);
                    (id.clone(), super::local::GeneratorMaterial {
                        shelf_centimes_per_unit: row.unit_price(),
                        landed_centimes_per_unit: row.landed_unit_cost.filter(|_| row.inventory > super::QUANTITY_EPSILON),
                        replacement_centimes_per_unit: row.input_price(),
                        quoted_milli: input_lots(id, n) * qty,
                        spot_withdrawn_milli: 0,
                        direct_milli: 0,
                    })
                }).collect(),
                ..Default::default()
            });
        }
        let field_pay = if self.inputs.industry_field_supply { plant.balakhany_cost.map_or(0,|q|q.payroll()) } else { 0 };
        let own_cash = ledger.operating_cash(&account, &plant.firm()).saturating_sub(field_pay).max(0);
        let workers_room = ledger.room_for_receipt(&format!("account:cohort:producers:{center}:0"))
            .unwrap_or(0).saturating_sub(field_pay).max(0);
        let sellers_room = ledger.room_for_receipt(crate::formal_ledger::SOURCE).unwrap_or(0);
        let pending = local.and_then(|node| node.factory_payables.get(&site));
        let outstanding = pending.map_or(0, |bill| bill.remaining);
        // An unpaid centime must not veto tomorrow's independently funded shift.
        // Supplier credit is finite, non-transferable, and never spendable cash.
        let full_invoice = if mixed_still { gross_sale(plant.shift_capacity()) }
            else { revenue * plant.shift_capacity().max(1) as f64 };
        let invoice_ceiling = (full_invoice * 7.)
            .round().clamp(0., super::MAX_AMOUNT as f64) as i64;
        let may_front = operating && mandate.is_none() && commission.is_some_and(|n| n > 0)
            && local.is_some_and(|node| pending.map_or(node.factory_payables.len() < 4096,
                |bill| bill.account == account && bill.minute < minute))
            && workers_room > 0;
        let outlay = |n:i64| {
            let materials = spot_value(n).ceil() as i64;
            (materials, pay.total(n).round() as i64)
        };
        let can_front = |n:i64| {
            if !may_front || n <= 0 { return false; }
            let (materials,pay) = outlay(n);
            let gross = settlement(n).0;
            gross > 0 && gross <= invoice_ceiling.saturating_sub(outstanding)
                && pay > 0 && pay <= workers_room && (0..=sellers_room).contains(&materials) && materials.checked_add(pay).is_some_and(|cost|
                cost <= own_cash && cost <= gross && gross <= super::MAX_AMOUNT)
                && plant.inputs.iter().all(|(id,q)| input_lots(id, n).saturating_mul(*q) <=
                    plant.paid_charges(id).saturating_add(market_stock_milli(id)))
        };
        // Evaluate evidence lazily only for zero output. Include simultaneous
        // constraints even when the first rejection precludes placing bids.
        let stopped = |reason| {
            let (invoice, draw, rounded_surplus) = settlement(if shared { priced } else { 1 });
            let missing_materials = plant.inputs.iter().filter_map(|(good, &required_milli)| {
                let required_milli = required_milli * input_lots(good, minimum);
                let reserve_milli = plant.paid_charges(good);
                let local_milli = market_stock_milli(good);
                (reserve_milli.saturating_add(local_milli) < required_milli).then(|| MaterialShortfall {
                    good: good.clone(), required_milli, reserve_milli, local_milli,
                })
            }).collect();
            let assessment = PlantAssessment {
                center: center.to_owned(), crew, labor_batches: shift.labor_batches,
                commissioned_batches: commission, missing_materials, replacement_margin,
                available_cash: available, required_cash: (invoice as f64).max(draw), rounded_surplus,
            };
            let reason = if operating { shift.blocked_by.unwrap_or(reason) } else { StopReason::OperatorStopped };
            IndustrialRun::Stopped(reason, Some(assessment))
        };
        if metered && commission == Some(0) {
            return Ok(stopped(StopReason::NoFundedDemand));
        }
        if replacement_margin <= 0. && mandate.is_none() {
            return Ok(stopped(if replacement_margin < 0. { StopReason::NegativeMargin } else { StopReason::ZeroMargin }));
        }
        // The original section cannot subsidize an unprofitable added batch.
        let marginal_limit = pay.added.filter(|(_, wage)| mandate.is_none() && revenue - materials - added <= *wage)
            .map_or(i64::MAX, |(first, _)| first);
        let demand = shift.batches.max(0).min(marginal_limit).min(joint_capacity).min(cap)
            .min(mandate.map_or(i64::MAX, |m| m.batches));
        if let ShiftFunding::Measure(costs, ready) = funding {
            if feeder == Some(0) { return Ok(IndustrialRun::Produced(0)); }
            if operating && local.is_some() && demand > 0 {
                let on_shelf = plant.inputs.iter().fold(demand, |limit, (id, qty)| {
                    limit.min((plant.paid_charges(id).saturating_add(market_stock_milli(id)) / qty).saturating_add(skip(id)))
                });
                *ready = on_shelf > 0 && viable(on_shelf);
                // A physically missing ingredient can get one conditional
                // restart/ordering slot, but never before a ready shift.
                let maximum = if feeder.is_some() { on_shelf } else { on_shelf.max(minimum) };
                for n in 1..=maximum {
                    if !viable(n) {
                        costs.push(-1);
                        continue;
                    }
                    let (gross, draw, profit) = settlement(n);
                    let premium = pay.total(n).round() as i64 - ordinary.total(n).round() as i64;
                    if can_front(n) {
                        // This site's cash is not an offer against the public grant pool.
                        costs.push(0);
                    } else if available.is_none_or(|cash| (gross as f64).max(draw) <= cash)
                        && (profit >= 0 || mandate.is_some_and(|m| profit >= -m.budget)) {
                        costs.push((profit + premium).max(0));
                    } else if shared { costs.push(-1); } else { break; }
                }
            }
            return Ok(IndustrialRun::Produced(0));
        }
        let mut rejected = None;
        let mut affordable = |mut batches: i64| {
            // Check funds for the gross commission before netting the inputs.
            while batches > 0 {
                if !viable(batches) {
                    rejected = Some(StopReason::NegativeMargin);
                    return 0;
                }
                let (invoice, cash_draw, profit) = settlement(batches);
                let premium = (pay.total(batches)).round() as i64 - (ordinary.total(batches)).round() as i64;
                if can_front(batches) || (profit >= 0 || mandate.is_some()) && available.is_none_or(|cash|
                    (invoice as f64).max(cash_draw) <= cash && profit + premium <= buyer) {
                    break;
                }
                if batches == 1 {
                    rejected = Some(if profit < 0 && mandate.is_none() {
                        StopReason::NegativeRoundedSurplus
                    } else if profit + premium > buyer && available.is_some_and(|cash| (invoice as f64).max(cash_draw) <= cash) {
                        StopReason::InsufficientBacking
                    } else {
                        StopReason::InsufficientWorkingCash
                    });
                }
                batches -= 1;
            }
            batches
        };
        let mut batches = demand;
        if let Some(grant) = grant {
            if demand > 0 && grant.batches == 0 && operating {
                // An exhausted public allocation cannot veto private capital, but
                // zero granted batches must never spend even a cent from that pool.
                if !shared && !can_front(1) {
                    // Measure never bids for a loss-making ordinary lot. With
                    // only one commissioned lot, no larger run can offset it.
                    if demand == 1 && commission.is_some() && mandate.is_none() {
                        let (invoice, draw, profit) = settlement(1);
                        let premium = pay.total(1).round() as i64 - ordinary.total(1).round() as i64;
                        if profit < 0 && profit + premium <= buyer
                            && available.is_some_and(|cash| (invoice as f64).max(draw) <= cash) {
                            return Ok(stopped(StopReason::NegativeRoundedSurplus));
                        }
                    }
                    return Ok(stopped(StopReason::InsufficientBacking));
                }
                while batches > 0 && !(viable(batches) && can_front(batches)) { batches -= 1; }
                if shared && batches == 0 { return Ok(stopped(StopReason::InsufficientBacking)); }
            } else {
                batches = batches.min(grant.batches);
            }
        }
        batches = affordable(batches);
        if let Some(policy) = mandate.filter(|_| batches > 0) {
            // Don't post unfunded procurement bids. Check the physical run, or
            // the single direct-delivery lot if local materials are missing.
            batches = plant.inputs.iter().fold(batches, |limit, (id, qty)| {
                let reserve = plant.paid_charges(id);
                limit.min((reserve.saturating_add(market_stock_milli(id)) / qty).saturating_add(skip(id)))
            }).max(1);
            if settlement(batches).2 < -policy.budget {
                return Ok(stopped(StopReason::SubsidySuspended));
            }
        }
        let funded = batches;
        // Spend the freight allowance on inputs that actually need
        // replenishment over the same horizon as the bulk matcher.
        // A longer inquiry is supported by cash left after this shift, not
        // by repeating today's grant. The wholesale auction still pays for
        // actual cargo under its shared, independently allocated budget.
        // The opening shift has no previous commission book. Its funded
        // machine interest may support the longer inquiry without capping
        // opening output or authorizing an advance against a future sale.
        let spare = if rubber_cover && operating && mandate.is_none() && replacement_margin > 0.
            && funded > 0 && commission.unwrap_or(machine_batches) >= funded
            && grant.is_some_and(|g| g.batches >= funded)
        {
            let (materials, payroll) = outlay(funded);
            let (invoice, draw, _) = settlement(funded);
            let local_room = (available.unwrap_or(0.) - draw.max(invoice as f64)).floor() as i64;
            own_cash.saturating_sub(materials).saturating_sub(payroll)
                .min(local_room).min(market_cash.saturating_sub(invoice)).max(0)
        } else { 0 };
        let horizon = |id: &str, extend: bool| {
            let days = self.inputs.commodities[self.inputs.indexes[id]].target_stock_days.max(1.);
            if extend && spare > 0 && id == "natural_rubber" { days } else { days.min(7.) }
        };
        let needs_import = |id: &str, qty: i64, extend: bool| {
            (input_lots(id, funded) * qty) as f64 * horizon(id, extend) > market_stock_milli(id) as f64
        };
        let scarce = plant.inputs.iter().filter(|(id, qty)| needs_import(id, **qty, false)).count();
        let fallback = self.inputs.industry_supply && spare > 0 && !shared
            && plant.recipe == "machine_works" && plant.method.as_ref().is_some_and(|m| m.id == plant.opening_method_id());
        let ceiling = |id: &str, qty: i64| {
            let split = scarce + usize::from(!needs_import(id, qty, false));
            stock(id).input_price() + 500. * replacement_margin.max(0.) / (split as f64 * plant.charge_milli(id, qty))
        };
        // Preserve the established rubber inquiry first. The second input may
        // use only the remainder, including when live operating cash falls.
        let rubber_first = if fallback {
            plant.inputs.get("natural_rubber").map_or(0, |&qty| {
                let id = "natural_rubber";
                if !needs_import(id, qty, true) { return 0; }
                let days = horizon(id, true);
                let daily = ((funded * qty) as f64 - plant.paid_charges(id) as f64 / days).max(0.)
                    / (1000. * plant.charges_per_milli(id) as f64);
                (daily * (days - horizon(id, false)) * ceiling(id, qty)).ceil() as i64
            })
        } else { 0 };
        let working_centimes = if fallback {
            let (materials, payroll) = outlay(funded);
            materials.saturating_add(payroll)
        } else { 0 };
        let mut rail_bid = None;
        let mut watch_coal = None;
        let orders = self.industrial_orders.entry(center.into()).or_default();
        for (good, per_batch) in &plant.inputs {
            let reserve = plant.paid_charges(good);
            // The opening buffer belongs to the factory. It covers today's
            // input, but withdrawing it must not hide orders until it runs dry.
            let days = self.inputs.commodities[self.inputs.indexes[good]].target_stock_days.max(1.);
            let committed = (input_lots(good, funded) * per_batch) as f64;
            let covered = reserve as f64 / days;
            let market_milli = market_stock_milli(good);
            let order = if operating || reserve.saturating_add(market_milli) < *per_batch {
                (committed - covered).max(0.) / (1000. * plant.charges_per_milli(good) as f64)
            } else {
                0.
            };
            if order > 0. {
                if self.inputs.industry_supply && rubber_cover && operating
                    && matches!(good.as_str(), "steel" | "natural_rubber")
                    && plant.method.as_ref().is_some_and(|m| m.id == plant.opening_method_id()) {
                    self.input_inquiries.entry(center.to_owned()).or_default().entry(good.clone())
                        .or_default().buyers.insert(plant.firm(), account.clone());
                }
                let book = orders.entry(good.clone()).or_default();
                book.ordered += order;
                let mut protected = 0.;
                if operating && reserve < input_lots(good, funded).saturating_mul(*per_batch)
                    && !(self.inputs.industrial_feeders && good == "electricity_service") {
                    protected = order.min(plant.charge_milli(good, *per_batch) / 1000.);
                    book.next_batch += protected;
                }
                if self.inputs.industry_clichy_coal_cover && limited_dispatch && good == "coal" {
                    watch_coal = Some((order, protected));
                }
            }
            if order > 0. && !(self.inputs.industrial_feeders && good == "electricity_service")
                && needs_import(good, *per_batch, true) {
                // Reserve half the prospective margin for the factory. The other
                // half may cover freight and duties even above the local quote.
                let weekly = needs_import(good, *per_batch, false);
                let landed_limit = ceiling(good, *per_batch);
                let steel = fallback && good == "steel";
                let prior = if steel { rubber_first } else { 0 };
                let days = if steel { days } else { horizon(good, true) };
                let cover = (days > horizon(good, false) && landed_limit > 0.
                    && spare.saturating_sub(prior) as f64 >= (landed_limit / 1000.).ceil())
                    .then(|| super::InputCover { account: account.clone(), firm: plant.firm(), days, cash: spare,
                        steel: (steel && weekly).then_some(super::steel_request::SteelShift {
                            daily_milli: funded.saturating_mul(*per_batch),
                            prepaid_milli: reserve, working_centimes,
                        }), prior, fallback: fallback && weekly });
                if weekly || cover.is_some() {
                    let bids = self.industrial_bids.entry(center.to_owned()).or_default().entry(good.clone()).or_default();
                    bids.push(IndustrialBid { units_per_day: order, landed_limit, cover, rail_milli: None });
                    if weekly && operating && mandate.is_none() && grant.is_some_and(|g| g.batches > 0)
                        && commission.is_some_and(|n| n > 0) && replacement_margin > 0. && minimum == 1
                        && reserve.saturating_add(market_milli) < *per_batch
                        && (matches!(good.as_str(), "coal" | "salt" | "limestone")
                            && plant.salin_site() && plant.salin_original_staff() && plant.salin_first_batches() > 0
                            || good == "iron_ore" && center == super::yuzovka_coal::CENTER
                            && plant.firm() == super::yuzovka_coal::FIRM && plant.recipe == "blast_furnace"
                            && plant.donbas_site() && plant.district_id.index() == 867
                            && plant.outputs.contains_key("pig_iron")) {
                        rail_bid = Some((good, bids.len() - 1));
                    }
                }
            }
            batches = batches.min((reserve.saturating_add(market_milli) / per_batch).saturating_add(skip(good)));
        }
        // A smaller material-constrained batch can use more prepaid stock per
        // unit, so recompute its net payout instead of assuming cash scales linearly.
        if shared && operating && funded >= minimum && batches < minimum {
            return Ok(stopped(StopReason::MissingMaterials));
        }
        batches = affordable(batches);
        // A stopped firm can seek one funded restart lot. Only its normal AI
        // review may authorize production; the materials must actually arrive.
        if !operating { return Ok(stopped(StopReason::OperatorStopped)); }
        // A funded shift can buy a short raw-material lot directly from
        // local producers before the general workshop/retail clearing. Trial
        // the whole kit on a copy, including competing district labor.
        let mut direct = std::collections::BTreeMap::new();
        let mut supplier_work = BTreeMap::new();
        let mut supplier_hours = 0.;
        let mut supplier_wages = 0.;
        let mut delivery = None;
        let mining_hours = plant.resource_lot().and_then(|(id, units)| {
            let (input, _) = suppliers.as_ref()?;
            let index = *self.inputs.indexes.get(id)?;
            (batches > 0).then(|| input.resources.mine_hours(plant.district_id, index,
                batches as f64 * units, (plant.assigned_posts(batches, crew) * plant.shift_hours()) as f64))
        });
        if batches == 0 && funded > 0 && viable(1) && commission.is_some() && rejected.is_none() && plant.resource_lot().is_none() {
            if let (Some((inputs, remaining)), Some(node)) = (suppliers, local) {
                let mut resources = inputs.resources.clone();
                let country = &self.inputs.countries[&node.unit];
                let complete = plant.inputs.iter().all(|(id, &qty)| {
                    let missing = (input_lots(id, 1) * qty - plant.paid_charges(id)).max(0) - market_stock_milli(id);
                    if missing <= 0 { return true; }
                    if self.inputs.industrial_feeders && id == "electricity_service" { return false; }
                    if id == "crude_petroleum" && (plant.requires_still_market() || resources.named_oil_only()) { return false; }
                    let Some((index, hours)) = self.inputs.primary_labor(country, id)
                    else { return false };
                    let units = plant.charge_milli(id, missing) / 1000.;
                    let on_site = resources.short_legs_active().then_some(plant.district_id);
                    // A local direct-delivery lot has no separate mine-kit invoice.
                    let (supplied, worked, _) = resources.extract_equipped(
                        index, units, hours, on_site, *remaining - supplier_hours, [0.; 2]);
                    if supplied < units { return false; }
                    direct.insert(id.clone(), missing);
                    supplier_hours += worked;
                    let pay = 0.72 * units * stock(id).unit_price();
                    supplier_wages += pay;
                    supplier_work.insert(id.clone(), [worked, pay]);
                    true
                });
                let (_, draw, profit) = settlement(1);
                if complete && (profit >= 0 || mandate.is_some()) && supplier_hours + (crew * plant.shift_hours()) as f64 <= *remaining
                    && available.is_some_and(|cash| cash >= draw + supplier_wages)
                {
                    delivery = Some((inputs, remaining, resources));
                    batches = 1;
                }
            }
        }
        if batches == 0 {
            let reason = if let Some(reason) = rejected {
                reason
            } else if shift.batches <= 0 || joint_capacity == 0 {
                StopReason::CapacityLimit
            } else if commission == Some(0) {
                StopReason::NoFundedDemand
            } else {
                debug_assert!(funded > 0);
                StopReason::MissingMaterials
            };
            let run = stopped(reason);
            // Only the final failed run signs this week's existing bid. A
            // successful local direct delivery above needs no rail retry.
            if let (Some((good, i)), IndustrialRun::Stopped(StopReason::MissingMaterials, Some(a))) = (rail_bid, &run) {
                // The Central shaft itself requires ore or a paid ore shipment.
                // Coke may therefore still be missing when ore is ordered.
                if let Some(m) = a.missing_materials.iter().find(|m| &m.good == good) {
                    let eligible = if good == "iron_ore" {
                        a.labor_batches > 0 && a.rounded_surplus >= 0
                            && a.missing_materials.iter().all(|r| matches!(r.good.as_str(), "iron_ore" | "coke"))
                    } else { a.missing_materials.len() == 1 };
                    if eligible && a.available_cash.is_some_and(|cash| cash >= a.required_cash) {
                        let net = m.required_milli - m.reserve_milli;
                        if let Some(bid) = self.industrial_bids.get_mut(center).and_then(|b| b.get_mut(good))
                            .and_then(|rows| rows.get_mut(i)) {
                            bid.rail_milli = Some((net, net - m.local_milli));
                        }
                    }
                }
            }
            return Ok(run);
        }
        let (_, _, surplus) = settlement(batches);
        // Split the original net invoice, rounding the two payrolls on the
        // completed lot. The premium is paid by the firm, not by a second
        // withdrawal from the workshop till.
        let premium = (pay.total(batches)).round() as i64 - (ordinary.total(batches)).round() as i64;
        let surplus = surplus + premium;
        if plant.outputs.keys().any(|id| !market.commodities.contains_key(id)) {
            return Ok(stopped(StopReason::MissingMarket));
        }
        let own_funded = can_front(batches) && direct.is_empty();
        if let Some(record) = dispatch {
            record.wholesale_invoice_centimes = settlement(batches).0;
            if self.inputs.industrial_feeders {
                record.actual_payroll_centimes = Some(pay.total(batches));
            }
            if own_funded {
                (record.advanced_material_centimes, record.advanced_payroll_centimes) = outlay(batches);
                record.new_receivable_centimes = record.wholesale_invoice_centimes;
            } else {
                record.netted_material_centimes = spot_value(batches).round() as i64;
            }
        }
        let plant_hours = mining_hours.unwrap_or((plant.assigned_posts(batches, crew) * plant.shift_hours()) as f64);
        let has_local = local.is_some();
        let advance = if own_funded {
            let (materials, pay) = outlay(batches);
            let receivable = outstanding.checked_add(settlement(batches).0)
                .filter(|v| (1..=invoice_ceiling).contains(v))
                .ok_or_else(|| crate::formal_save::invalid("factory receivable ceiling exceeded"))?;
            Some((materials, pay, receivable))
        } else { None };
        if !own_funded && has_local && surplus < 0
            && -surplus > mandate.expect("negative settlements require a supply mandate").budget {
            return Ok(stopped(StopReason::SubsidySuspended));
        }
        if let Some((_, Some(row))) = still {
            row.executed = Some(still_bill(batches, Some(&direct)));
            row.advanced = own_funded;
        }
        let mut named_hours = 0.;
        if let Some((roster, base_rate, current_rate)) = staffing.filter(|_| has_local) {
            let (capacity,ordinary_hours,weighted_hours) = if plant.shared_crew() {
                let posts = plant.ordinary_posts() * plant.crew_runs(batches);
                (posts as usize, (posts * plant.shift_hours()) as f64, roster.hours as f64)
            } else if plant.salin_expansion().is_some() {
                let (slots, hours) = plant.salin_watch(batches);
                (slots, hours, roster.hours as f64)
            } else {
                closing_watch(plant.ordinary_posts(), plant.daily_capacity, crew, batches,
                    plant.shift_hours(), plant_hours, roster.hours)
            };
            let mut workers = Vec::new();
            for p in roster.candidates.iter().take(capacity) {
                if p.end_minute != minute || p.start_minute != minute - roster.hours * 60 {
                    return Err(crate::formal_save::invalid("工业工人未完成收盘轮班"));
                }
                let hours = (p.end_minute - p.start_minute) as f64 / 60.;
                named_hours += hours;
                workers.push(super::IndustryWorker {
                    person:p.person.clone(), start_minute:p.start_minute, end_minute:p.end_minute,
                    base_weight:base_rate * weighted_hours, current_weight:current_rate * weighted_hours,
                });
            }
            if !workers.is_empty() {
                let attendance = super::IndustryAttendance {
                    site:site.clone(), operator:roster.candidates[0].operator.clone(), minute,
                    plant_hours, ordinary_hours, base_weight:ordinary.total(batches) * 1000.,
                    current_weight:pay.total(batches) * 1000., workers,
                };
                roster.receipts.extend(attendance.workers.iter().map(|w| crate::formal_enterprise::IndustryReceipt {
                    person:w.person.clone(), center:center.into(), site:site.clone(),
                    start_minute:w.start_minute, end_minute:w.end_minute, actual_minutes:w.end_minute-w.start_minute,
                }));
                self.local.get_mut(center).unwrap().register_factory_attendance(ledger, attendance)?;
            }
        }
        if let Some((materials, pay, receivable)) = advance {
            let node = self.local.get_mut(center).expect("self-funded local plant");
            node.fund_owner_wages(ledger, center, minute, &account, &plant.firm(), &site, materials, pay)?;
            node.factory_payables.insert(site.clone(), super::local::FactoryPayable {
                account, minute, remaining: receivable, prior: outstanding,
            });
        } else if has_local {
            let reference = plant.production_payment_reference(minute);
            if surplus < 0 {
                let policy = mandate.expect("negative settlements require a supply mandate");
                let loss = -surplus;
                ledger.settle_production_subsidy(&policy.government, &plant.account(), center, &reference, loss, minute)?;
                self.local.get_mut(center).unwrap().producer_cash += loss as f64;
            } else if surplus > 0 {
                let invoice = PlantInvoice { account: plant.account(), site: plant.site(), reference, surplus, premium };
                let market_draw = grant.map_or_else(|| clearing_cash < surplus || clearing.is_none(), |q| q.market);
                if market_draw {
                    // Finalize cash or genuinely backed specie before stock
                    // mutation. No delayed invoice may fall back to issuance.
                    let order = format!("industrial:{}", invoice.reference);
                    market.pay_order(ledger, surplus, due, &order, minute, |ledger, market| {
                        invoice.pay(ledger, market, minute, surplus)
                    })?;
                }
                if let Some((pending, _, room)) = clearing {
                    if !market_draw { *room -= surplus; }
                    pending.push(invoice);
                }
                self.local.get_mut(center).unwrap().producer_cash -= surplus as f64;
            }
            // The mandate prices only the settled batches above. Public
            // clearing starts from the last local close.
        }
        if let Some((inputs, remaining, resources)) = delivery {
            inputs.resources = resources;
            *remaining -= supplier_hours;
        }
        for (good, per_batch) in &plant.inputs {
            let reserve = plant.paid_charges(good);
            let withdrawal = (input_lots(good, batches) * per_batch - reserve).max(0);
            if let Some(record) = dispatch {
                let row = record.materials.get_mut(good).expect("quoted generator input");
                row.spot_withdrawn_milli = withdrawal;
                row.direct_milli = direct.get(good).copied().unwrap_or_default();
            }
            // Direct lots were consumed at source and never entered the warehouse.
            let delivered = direct.get(good).copied().unwrap_or_default();
            let book = orders.entry(good.clone()).or_default();
            // A single nine-post Clichy watch covers several original lots.
            // Count the first market lot above once. A mixed watch can
            // protect only the original section, never an unsigned bid.
            if self.inputs.industry_clichy_reserve && limited_dispatch && operating
                && good == "coal" && batches.min(retained) > 0
                && funded == batches && commission == Some(batches) {
                let remaining = (reserve - batches * per_batch).max(0);
                let next = (batches.min(retained) * per_batch - remaining).max(0);
                if self.inputs.industry_clichy_coal_cover {
                    // Today's prepaid lot can run out without a shelf draw.
                    // Protect only this watch's outstanding funded order.
                    if let Some((order, protected)) = watch_coal {
                        book.next_batch += (order.min(next as f64 / 1000.) - protected).max(0.);
                    }
                } else if batches.min(retained) > 1 {
                    let protected = if withdrawal > 0 { *per_batch } else { 0 };
                    book.next_batch += (next - protected).max(0) as f64 / 1000.;
                }
            }
            let drawn = plant.charge_milli(good, withdrawal) / 1000.;
            book.taken += drawn;
            book.direct += plant.charge_milli(good, delivered) / 1000.;
            let amount = plant.charge_milli(good, withdrawal - delivered) / 1000.;
            if let Some(node) = self.local.get_mut(center) {
                if withdrawal > 0 {
                    node.history.fill(&mut self.trade_sequence, self.inputs.indexes[good],
                        node.goods[good].input_price(), drawn);
                }
                #[cfg(test)]
                super::soak::netted(good, plant.charge_milli(good, withdrawal), node.goods[good].input_price());
                #[cfg(test)]
                crate::formal_macro::l1_split_ledger::mutation(Some(center), good,
                    crate::formal_macro::l1_split_ledger::Kind::Industry, amount, node.goods[good].inventory);
                node.goods.get_mut(good).unwrap().inventory -= amount;
                if good == "electricity_service" && withdrawal > delivered {
                    if let Some(circuits) = node.power.as_mut().and_then(|meter| meter.circuits.as_mut()) {
                        *circuits.factory_use_milli_mwh.entry(plant.firm()).or_default() += withdrawal - delivered;
                    }
                }
            }
            market.commodities.get_mut(good).unwrap().inventory -= amount;
        }
        let unpaid_payroll = if own_funded { 0. } else { ordinary.total(batches) };
        self.record_factory_shift(center, &plant.site(), supplier_work, plant_hours, unpaid_payroll);
        *self
            .industrial_payroll
            .entry(center.to_owned())
            .or_default() += unpaid_payroll + supplier_wages;
        *self.industrial_hours.entry(center.to_owned()).or_default() += (plant_hours - named_hours).max(0.) + supplier_hours;
        let outputs = self
            .industrial_output_milli
            .entry(center.to_owned())
            .or_default();
        for (good, per_batch) in &plant.outputs {
            let mut quantity = plant.output_lots(good, *per_batch).total(batches);
            if limited_dispatch && good == "electricity_service" {
                // A booked lot limits output. An unfilled tail is neither
                // generated nor carried over to another bus or another day.
                let capacity = quantity.max(0) as u64;
                let (signed, _) = contract.unwrap_or_default();
                quantity = avenue.map_or_else(|| capacity.min(signed), |orders| orders.supply(capacity).0) as i64;
            }
            if quantity == 0 { continue; }
            #[cfg(test)]
            if crate::formal_macro::l1_split_ledger::recording() {
                crate::formal_macro::l1_split_ledger::factory_output(center, &plant.firm(), good,
                    quantity as f64 / 1000.,
                    (plant.assigned_posts(batches, crew) * plant.shift_hours()) as f64,
                    plant.inputs.iter().map(|(id, q)| (id.clone(), plant.charge_milli(id, input_lots(id, batches) * q) / 1000.)));
            }
            if good == "kerosene" && plant.recipe == "oil_refinery" {
                // Use the same completed output lots as the warehouse. An
                // original still and an added bay can have different yields.
                if let Some(book) = self.local.get_mut(center).and_then(|n| n.refinery_output.as_deref_mut()) {
                    book.post(plant.firm(), plant.site(), plant.method.as_ref().map(|m| m.id.as_str()),
                        batches, quantity);
                }
            }
            if good == "electricity_service" {
                // The invoice has settled and every input/crew gate passed. Make
                // power usable now on this bus only. Totals are not another bus.
                if let Some(node) = self.local.get_mut(center) {
                    let residential = if let Some(power) = &mut node.power {
                        let firm = plant.firm();
                        let residential = firm == "firm:paris_clichy_1890";
                        *power.generation_milli_mwh.entry(firm).or_default() += quantity;
                        residential
                    } else { false };
                    if !residential {
                        node.goods.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
                        self.markets.get_mut(&plant.polity).unwrap().commodities.get_mut(good).unwrap().inventory += quantity as f64 / 1000.;
                    }
                }
            }
            if plant.resource_lot().is_some() && self.inputs.commodities[self.inputs.indexes[good]].unit_mass_kg>0 {
                if let Some(node)=self.local.get_mut(center) {#[cfg(test)]
                    if node.short_legs.started() {
                        crate::formal_macro::l1_split_ledger::post(Some(center),good,crate::formal_macro::l1_split_ledger::Kind::TransferOut,quantity as f64/1000.);
                    }
                    node.named_source(plant.district_id,good,quantity);}
            }
            if good == "machinery" && plant.recipe == "machine_works" && !plant.is_market_opening() {
                if let Some(book) = &mut self.machine_close {
                    book.output(center, plant.firm(), quantity);
                }
            }
            *outputs.entry(good.clone()).or_default() += quantity;
            #[cfg(feature = "cycle-observer")]
            eprintln!("{}", format!("CYCLE_OUTPUT {}", serde_json::json!({
                "minute": minute, "center": center, "firm": plant.firm(), "site": plant.site(),
                "good": good, "quantity_milli": quantity, "batches": batches,
                "actual_posts": plant.assigned_posts(batches, crew), "plant_hours": plant_hours,
                "named_hours": named_hours, "supplier_hours": supplier_hours, "supplier_wages": supplier_wages,
                "payroll_due_centimes": pay.total(batches), "wage_premium_centimes": premium,
                "own_funded": own_funded, "market_payroll_centimes": unpaid_payroll
            })));
        }
        Ok(IndustrialRun::Produced(batches))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn closing_watch_replaces_only_actual_unskilled_hours() {
        // Two ordinary posts and one skilled, two successive eight-hour lots.
        let (slots,ordinary,weight) = closing_watch(2,1,3,2,8,48.,4);
        assert_eq!((slots,ordinary,weight),(2,32.,4.));
        assert_eq!(48 - slots * 4,40);
        // Double extraction time leaves the batch payroll unchanged.
        assert_eq!(closing_watch(2,1,3,2,8,96.,4),(2,64.,2.));
        assert_eq!(closing_watch(2,1,3,1,8,9.,4),(1,6.,4.*24./9.));
        assert_eq!(closing_watch(0,1,3,1,8,24.,4).0,0);
        assert_eq!(closing_watch(2,1,3,0,8,0.,4).0,0);
    }

    impl MacroEconomy {
        pub(crate) fn settled_good_milli(&self, good: &str) -> (i64, i64) {
            let mut traded = 0.;
            let mut outstanding = 0.;
            for node in self.local.values() {
                let [sold, pending] = node.funded_household_orders(good);
                let taken = node.material_turnover.get(good).copied().unwrap_or_default();
                let orders = node.input_orders.get(good).copied().unwrap_or_default();
                traded += sold + taken;
                outstanding += pending + (orders - taken).max(0.);
            }
            ((traded * 1000.).round() as i64, (outstanding * 1000.).round() as i64)
        }

        pub(crate) fn settled_trade_milli(&self) -> (i64, i64) {
            let mut retail = 0;
            let mut materials = 0.;
            for market in self.local.values() {
                for good in market.goods.keys() {
                    retail += (market.funded_household_orders(good)[0] * 1000.).round() as i64;
                }
                materials += market.material_turnover.values().sum::<f64>();
            }
            (retail, (materials * 1000.).round() as i64)
        }

        // Check the live books during headless dispatch. A later comparison would
        // see other plants' withdrawals and the next market's prices and bids.
        pub(crate) fn assert_stop_quote(&self, plant: &IndustrialPlant, wage_bp: u16, base_bp: u16,
            mandate: Option<&SupplyMandate>, q: &PlantAssessment, capacity: i64, oil_refill: f64,
            namdang_cover: Option<f64>) {
            let Some(node) = self.local.get(&q.center) else {
                assert!(q.available_cash.is_none() && q.commissioned_batches.is_none());
                return;
            };
            let reserved = self.industrial_payroll.get(&q.center).copied().unwrap_or_default();
            assert_eq!(q.available_cash, Some((node.producer_cash - reserved).max(0.)));
            let mut orders = 0;
            let mut sale = 0.;
            for (good, &qty) in &plant.outputs {
                let [filled, pending] = node.funded_household_orders(good);
                let taken = node.material_turnover.get(good).copied().unwrap_or_default();
                let requested = node.input_orders.get(good).copied().unwrap_or_default();
                let paid = filled + taken + node.paid_order_rate(good) + node.funded_export_turnover(good)
                    + self.paid_carriage_units(&q.center, good);
                let open = pending + (requested - taken).max(0.) + node.export_bids.get(good).copied().unwrap_or_default();
                let committed = self.industrial_output_milli.get(&q.center).and_then(|rows| rows.get(good))
                    .copied().unwrap_or_default() as f64 / 1000.;
                let shelf = if self.target_stock_days(good) == Some(0.) { 0. } else { node.bulk_inventory(good).max(0.) };
                let horizon = if industrial_buffer(good) { 7. } else { 1. };
                let exports = node.funded_export_turnover(good);
                // The workshop order already credited this shelf at close. The
                // stock credit belongs to the next shift once, not the horizon.
                let one_shift = node.shift_shelf_credit(good);
                let net = ((paid - exports) * horizon + exports + open + one_shift - shelf)
                    .min(paid + open + one_shift) + self.paper_session(&q.center,good);
                let net = if node.net_restock.contains(good) {
                    let export = node.export_bids[good];
                    net.max(export)
                } else { net };
                let milli = (net - committed).max(0.) * 1000.;
                let full = (milli / qty as f64).floor();
                let tail = milli - full * qty as f64;
                if plant.original_still_batches() > 0 {
                    let refill = if good == "kerosene" && mandate.is_none() { oil_refill } else { 0. };
                    orders = orders.max(plant.output_lots(good, qty).funded_batches((net.max(refill) - committed).max(0.)));
                } else {
                    orders = orders.max(full as i64 + i64::from(tail >= 1. && tail >= qty as f64 * 0.025));
                }
                let price = mandate.filter(|m| m.good == *good).map_or_else(||
                    self.metered_contract(plant, &q.center).map_or(node.goods[good].unit_price(), |(_, price)| price), |m| m.price);
                sale += price * qty as f64 / 1000.;
            }
            if self.inputs.separate_power_circuits && plant.outputs.contains_key("electricity_service") {
                let good = "electricity_service";
                let generated = node.power.as_ref().filter(|p| !p.released)
                    .map_or(0, |p| p.generation_milli_mwh.iter()
                        .filter(|(firm, _)| (firm.as_str() == "firm:paris_clichy_1890") == plant.clichy_meter())
                        .map(|(_, n)| *n).sum::<i64>());
                let required = if let Some((units, _)) = self.metered_contract(plant, &q.center) { units as f64 / 1000. }
                    else if plant.clichy_meter() { node.funded_household_orders(good).iter().sum::<f64>() }
                    else { node.input_orders.get(good).copied().unwrap_or_default()
                        .max(node.material_turnover.get(good).copied().unwrap_or_default()) };
                let gap = if self.inputs.industrial_feeders && !plant.clichy_meter() {
                    self.station_orders(&q.center, &plant.firm()).1
                } else { (required - generated as f64 / 1000.).max(0.) };
                orders = Self::lots_for_shortfall(gap, plant.outputs[good]);
            } else if plant.clichy_meter() {
                let [paid, pending] = node.funded_household_orders("electricity_service");
                orders = Self::lots_for_shortfall(paid + pending, plant.outputs["electricity_service"]);
            }
            if plant.namdang_site() {
                orders = i64::from(namdang_cover.is_some_and(|cover|
                    node.funded_daily_orders("coal") >= cover + node.bulk_inventory("coal")
                        + self.committed_output(&q.center, "coal") + plant.outputs["coal"] as f64 / 1000.));
            }
            assert_eq!(q.commissioned_batches, (self.last_settlement_hour > 0 || self.metered_output(plant)).then_some(orders));
            let pay = self.shift_pay(plant, &q.center, q.crew, wage_bp);
            let wage = pay.first;
            let limit = if self.metered_output(plant) && mandate.is_none() { self.power_sale_batches(plant, &q.center) }
                else { f64::INFINITY };
            let retained = self.clichy_cement_offset(plant, &q.center);
            // The stop assessment prices a prefix of the original section.
            // Only later lots can have a catalogue cement requirement.
            let unit_cost = plant.inputs.iter().filter(|(id, _)| retained == 0 || id.as_str() != "cement")
                .map(|(id, qty)| node.goods[id].input_price() * plant.charge_milli(id, *qty) / 1000.).sum::<f64>();
            let shared = plant.shared_crew() && mandate.is_none();
            let mixed = plant.mixed_still() && mandate.is_none();
            let public = if mandate.is_none() && plant.clichy_meter() {
                self.avenue_terms(plant, &q.center)
            } else { None };
            // Independently count complete municipal deliveries at their
            // signed invoice amounts. Only residential energy is pro rata.
            let sale_at = |n: i64| {
                let Some(blocks) = public else { return sale * limit.min(n as f64) };
                let lot = plant.outputs["electricity_service"] as u64;
                let capacity = n.max(0) as u64 * lot;
                let domestic = sale * (capacity.min(blocks.home) as f64 / lot as f64);
                let spare = capacity.saturating_sub(blocks.home);
                let block = crate::formal_macro::paris_lighting::arcs::KWH;
                let first = u64::from(blocks.avenue > 0) * block;
                let invoice = if spare >= first + block {
                    blocks.avenue + blocks.square
                } else if !blocks.joint && spare >= first { blocks.avenue } else { 0 };
                domestic + invoice as f64
            };
            let added_loss = self.inputs.industry_field_supply && plant.balakhany_cost.is_some()
                && plant.outputs.iter().map(|(id, &qty)| node.goods[id].unit_price()
                    * plant.output_lots(id,qty).interval(1,1) as f64 / 1000.).sum::<f64>() <= unit_cost + pay.joint_wage(plant);
            let starting = plant.balakhany_cost.is_some_and(|q|q.starting());
            let priced = if mixed && (starting || added_loss) { 1 } else if mixed {
                capacity.min(q.commissioned_batches.unwrap_or(i64::MAX))
                    .min(self.joint_capacity(plant, &q.center, pay.joint_wage(plant))).max(1)
            } else if shared && retained > 0 && orders > retained {
                let added = plant.inputs.get("cement")
                    .map_or(0., |q| node.goods["cement"].input_price() * *q as f64 / 1000.);
                let drop_tail = limit < orders as f64 && sale_at(orders) - sale_at(orders - 1)
                    <= unit_cost + added + wage * (orders - retained + 1) as f64
                        - wage * (orders - retained) as f64;
                (orders - i64::from(drop_tail)).min(capacity).min(retained).max(1)
            } else if shared && public.is_some() {
                let drop_tail = orders > 1 && limit < orders as f64
                    && sale_at(orders) - sale_at(orders - 1) <= unit_cost + wage - wage;
                (orders - i64::from(drop_tail)).min(capacity).min(plant.salin_first_batches()).max(1)
            } else if shared {
                let n = orders.min(capacity).min(plant.salin_first_batches()).max(1);
                if n > 1 && limit < n as f64 && sale * limit - sale * (n - 1) as f64 <= unit_cost + wage - wage { n - 1 } else { n }
            } else { 1 };
            let mut replacement = 0.;
            let mut purchase = 0.;
            let mixed_sale = |n| plant.outputs.iter().map(|(id, &qty)| {
                let price = mandate.filter(|m| m.good == *id).map_or(node.goods[id].unit_price(), |m| m.price);
                price * plant.output_lots(id, qty).total(n) as f64 / 1000.
            }).sum::<f64>();
            let minimum = if mixed {
                (1..=priced).find(|&n| {
                    let saving = plant.balakhany_cost.map_or(0.,|q|
                        q.saving_milli(n * plant.inputs["crude_petroleum"],node.goods["crude_petroleum"].input_price()));
                    mixed_sale(n) > unit_cost * n as f64 - saving / 1000. + pay.total(n)
                }).unwrap_or(1)
            } else if shared { (1..=priced).find(|&n| sale_at(n) > unit_cost * n as f64 + wage).unwrap_or(1) } else { 1 };
            let mut missing = q.missing_materials.iter();
            for (good, &qty) in &plant.inputs {
                if retained > 0 && good == "cement" {
                    assert!(priced <= retained && minimum <= retained);
                    continue;
                }
                let stock = node.goods[good];
                let reserve = plant.paid_charges(good);
                let mut local = (stock.inventory.max(0.) * 1000. * plant.charges_per_milli(good) as f64).floor() as i64;
                if good == "electricity_service" {
                    if let Some(limit) = self.feeder_limit(&q.center, &plant.firm(), false) { local = local.min(limit); }
                }
                if reserve.saturating_add(local) < qty * minimum {
                    let row = missing.next().unwrap();
                    assert_eq!(&row.good, good);
                    assert_eq!((row.required_milli, row.reserve_milli, row.local_milli), (qty * minimum, reserve, local));
                }
                if plant.clichy_meter() {
                    eprintln!("B3 Clichy stopped quote center={} input={good} required_milli={} spot_milli={} local_price={} landed={:?} input_price={}",
                        q.center, priced * qty, (priced * qty - reserve).max(0), stock.unit_price(),
                        stock.landed_unit_cost, stock.input_price());
                }
                let unit = if good == "crude_petroleum" && q.commissioned_batches.is_some_and(|n| n > 0) {
                    plant.balakhany_cost.map_or_else(|| stock.input_price(), |c| c.average_price(priced * qty,stock.input_price()))
                } else { stock.input_price() };
                replacement += unit * plant.charge_milli(good, qty) / 1000.;
                purchase += plant.charge_milli(good, (priced * qty - reserve).max(0)) / 1000. * stock.input_price();
            }
            assert!(missing.next().is_none());
            let wage = if mixed { pay.total(priced) } else { wage };
            sale = if plant.original_still_batches() > 0 { mixed_sale(priced) } else { sale_at(priced) };
            if plant.clichy_meter() {
                let price = mandate.filter(|m| m.good == "electricity_service")
                    .map_or_else(|| self.metered_contract(plant, &q.center)
                        .map_or(node.goods["electricity_service"].unit_price(), |(_, price)| price), |m| m.price);
                let saleable_kwh = limit.min(priced as f64) * plant.outputs["electricity_service"] as f64;
                eprintln!("B3 Clichy stopped quote center={} priced_batches={priced} saleable_kwh={saleable_kwh} price_per_mwh={price} revenue={sale} payroll={wage} input_payable={purchase} replacement_total={} rounded_surplus={}",
                    q.center, replacement * priced as f64, q.rounded_surplus);
            }
            assert_eq!(q.replacement_margin, sale / priced as f64 - replacement - wage / priced as f64);
            let surplus = sale.round() as i64 - purchase.round() as i64 - wage.round() as i64;
            assert_eq!(q.rounded_surplus, surplus);
            let base = self.shift_pay(plant, &q.center, q.crew, base_bp).total(if mixed { priced } else { 1 });
            let gross = sale.round() as i64 - purchase.round() as i64 - base.round() as i64;
            assert_eq!(q.required_cash, sale.round().max(wage + surplus as f64).max(base + gross as f64));
        }
    }

    #[test]
    fn p496_steam_mill_withdraws_the_full_alternative_fuel_lot() {
        let world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.firm() == "firm:amoskeag").unwrap();
        let mut market = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = market.markets[unit].id.clone();
        market.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        market.last_settlement_hour = 24;
        market.set_test_local_inventory(&center, "raw_cotton", 5.);
        market.set_test_local_inventory(&center, "coal", 0.);
        market.set_test_local_inventory(&center, "cotton_cloth", 0.);
        market.local.get_mut(&center).unwrap().set_test_factory_order("cotton_cloth", 4.2);
        let mut ledger = crate::formal_ledger::Ledger::initialize_people(std::iter::empty()).unwrap();
        ledger.open_firm(&plant.firm(), &plant.account(), 0).unwrap();
        let run = |market: &mut MacroEconomy, ledger: &mut crate::formal_ledger::Ledger|
            market.process_industrial_materials(plant, &center, 100, 1, plant.workers_per_batch, ledger, 1440).unwrap();
        // 1,000 kg of bituminous coal needs at least 1,654 kg of wood.
        market.set_test_local_inventory(&center, "timber", 1.653);
        assert_eq!(run(&mut market, &mut ledger), 0);
        assert_eq!(market.local[&center].goods["raw_cotton"].inventory, 5.);
        market.set_test_local_inventory(&center, "timber", 1.654);
        assert_eq!(run(&mut market, &mut ledger), 1);
        for id in ["timber", "coal", "raw_cotton"] {
            assert_eq!(market.local[&center].goods[id].inventory, 0.);
        }
        assert_eq!(market.industrial_output_milli[&center]["cotton_cloth"], 4200);
        assert_eq!(market.industrial_orders[&center]["timber"].taken, 1.654);
    }

    #[test]
    fn stopped_plant_attribution_distinguishes_overlapping_constraints() {
        use StopReason::*;
        let world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.firm() == "firm:amoskeag").unwrap();
        let mut market = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = market.markets[unit].id.clone();
        market.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        market.last_settlement_hour = 24;
        market.set_test_local_inventory(&center, "raw_cotton", 0.);
        market.set_test_local_inventory(&center, "cotton_cloth", 0.);
        let mut ledger = crate::formal_ledger::Ledger::initialize_people(std::iter::empty()).unwrap();
        let before = ledger.cash_conservation();
        let plant = &plant.shift_stock(Some(&plant.legacy_materials(100)), None);
        let mut check = |market: &mut MacroEconomy, expected, workers| {
            let mut shift = ShiftCapacity {
                batches: 1, crew: plant.workers_per_batch, labor_batches: workers, blocked_by: None,
            };
            shift.limit(workers, InsufficientLabor);
            let result = market.process_industrial_materials_with_wages(
                plant, &center, shift, 10_000, true, None, None, &mut ledger, 2880, None,
            ).unwrap();
            let IndustrialRun::Stopped(reason, Some(q)) = result else { panic!("expected a stopped shift") };
            assert_eq!(reason, expected);
            market.assert_stop_quote(plant, 10_000, 10_000, None, &q, 1, 0., None);
            assert!(q.missing_materials.iter().any(|row| row.good == "raw_cotton"));
            assert_eq!(ledger.cash_conservation(), before);
        };
        check(&mut market, NoFundedDemand, 1);
        market.local.get_mut(&center).unwrap().set_test_factory_order("cotton_cloth", 1.);
        check(&mut market, InsufficientLabor, 0);
        check(&mut market, MissingMaterials, 1);
        market.industrial_payroll.insert(center.clone(), market.local[&center].producer_cash);
        check(&mut market, InsufficientWorkingCash, 1);
        market.local.get_mut(&center).unwrap().goods.get_mut("cotton_cloth").unwrap().set_price(1.);
        check(&mut market, NegativeMargin, 1);

        // The 108.444 sale covers 100.6 of inputs and wages before rounding.
        // The three posted amounts leave 108 - 101 - 8 = -1, so no bid was due.
        market.industrial_payroll.remove(&center);
        market.set_test_local_inventory(&center, "coal", 0.);
        let node = market.local.get_mut(&center).unwrap();
        node.goods.get_mut("raw_cotton").unwrap().set_price(19.52);
        node.goods.get_mut("coal").unwrap().set_price(3.);
        node.goods.get_mut("cotton_cloth").unwrap().set_price(25.82);
        let shift = ShiftCapacity { batches: 1, crew: plant.workers_per_batch, labor_batches: 1, blocked_by: None };
        let run = market.process_industrial_shift(plant, &center, shift, 10_000, true, None, None,
            &mut ledger, 2880, None, ShiftFunding::Granted(ShiftGrant::default()), None, false, 0, 0.,
            None, &mut None, None).unwrap();
        assert!(matches!(run, IndustrialRun::Stopped(NegativeRoundedSurplus, Some(q))
            if q.commissioned_batches == Some(1) && q.replacement_margin > 0. && q.rounded_surplus == -1
                && q.missing_materials.iter().any(|row| row.good == "coal")));
    }

    #[test]
    fn p73b_statistical_working_capital_cannot_pay_factory_invoices() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.firm() == "firm:amoskeag").unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = economy.markets[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        let mut ledger = crate::formal_ledger::Ledger::initialize_people([]).unwrap();
        ledger.open_firm(&plant.firm(), &plant.account(), 0).unwrap();
        let before = ledger.snapshot();
        let node = economy.local.get_mut(&center).unwrap();
        node.producer_cash = 10_000_000.;
        node.goods.get_mut("cotton_cloth").unwrap().set_price(5_000.);
        node.set_test_factory_order("cotton_cloth", 100.);
        let input = node.goods["raw_cotton"].inventory;
        let market = economy.markets.get_mut(unit).unwrap();
        market.withdraw_float(market.gold_reserve_units);
        market.gold_reserve_units = 10_000_000.; // statistical inflow, not backing
        let shift = ShiftCapacity { batches: 1, crew: plant.workers_per_batch, labor_batches: 1, blocked_by: None };
        let run = economy.process_industrial_materials_with_wages(plant, &center, shift,
            10_000, true, None, None, &mut ledger, 1440, None).unwrap();
        assert!(matches!(run, IndustrialRun::Stopped(StopReason::InsufficientBacking, _)));
        assert_eq!(ledger.snapshot(), before);
        assert_eq!(economy.local[&center].goods["raw_cotton"].inventory,input);
        assert_eq!(economy.local[&center].producer_cash,10_000_000.);
        assert!(economy.industrial_output_milli.is_empty());
    }

    #[test]
    fn p69_mandate_prices_only_the_covered_batch() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.firm() == "firm:amoskeag").unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = economy.markets[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        let mut ledger = crate::formal_ledger::Ledger::initialize_people([]).unwrap();
        ledger.open_firm(&plant.firm(), &plant.account(), 0).unwrap();
        let good = "cotton_cloth";
        let price = economy.local[&center].goods[good].unit_price();
        let policy = SupplyMandate { good: good.into(), government: unit.clone(),
            price: price * 2., budget: 0, batches: 1 };
        let shift = ShiftCapacity { batches: 2, crew: plant.workers_per_batch, labor_batches: 2, blocked_by: None };
        let mut invoices = Vec::new();
        let run = economy.process_industrial_materials_with_wages(plant, &center, shift,
            10_000, true, Some(&policy), None, &mut ledger, 1440, Some((&mut invoices, 10_000, &mut 0))).unwrap();
        assert!(matches!(run, IndustrialRun::Produced(1)));
        let sale = (plant.outputs[good] as f64 * policy.price / 1000.).round() as i64;
        let wage = economy.industrial_wage_bill(plant, &center, plant.workers_per_batch, 10_000);
        assert_eq!(invoices[0].surplus, sale - wage.round() as i64);
        assert_eq!(economy.local[&center].goods[good].unit_price(), price);
    }

    #[test]
    fn paid_orders_reopen_production_and_publish_input_demand_before_stockout() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (plant, _) = world.industrial_plants()
            .find(|(plant, _)| plant.firm() == "firm:amoskeag").unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(), world.population().totals(),
        );
        let unit = &plant.polity;
        let center = economy.markets[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        economy.last_settlement_hour = 24;
        economy.set_test_local_inventory(&center,"paper",1.);
        let paper=BTreeMap::from([(center.clone(),8.)]);
        let incoming=BTreeMap::from([((center.clone(),"paper".into()),2.)]);
        economy.offer_paper_work(1,paper,&incoming);
        assert_eq!(economy.paper_session(&center,"paper"),6.);
        assert_eq!(economy.commission_batches(&center,"paper",1000),5);
        economy.industrial_output_milli.entry(center.clone()).or_default().insert("paper".into(),5000);
        assert_eq!(economy.commission_batches(&center,"paper",1000),0);
        assert_eq!(economy.local[&center].paid_order_rate("paper"),0.);
        economy.industrial_output_milli.clear();
        economy.industrial_orders.clear();
        economy.set_test_local_inventory(&center, "cotton_cloth", 1.);
        let failed = economy.credit_purchase(unit, &center, "cotton_cloth", 1000, |_| {
            Err(std::io::Error::other("declined invoice"))
        });
        assert!(failed.is_err());
        economy.local.get_mut(&center).unwrap().roll_paid_orders();
        assert_eq!(economy.local[&center].paid_order_rate("cotton_cloth"), 0.);

        let buyer = "person:factory_test_buyer";
        let mut ledger = crate::formal_ledger::Ledger::initialize_people([(buyer, 10_000)]).unwrap();
        let seller = plant.firm();
        ledger.open_firm(&seller, &plant.account(), 0).unwrap();
        economy.credit_purchase(unit, &center, "cotton_cloth", 1000, |amount| {
            ledger.buy_from_market(buyer, &center, "paid_factory_order", amount, 0)
        }).unwrap();
        economy.local.get_mut(&center).unwrap().roll_paid_orders();
        // Covered orders wait for stock to fall. A real replenishment then clears.
        let paid = economy.local[&center].paid_order_rate("cotton_cloth");
        let days = economy.target_stock_days("cotton_cloth").unwrap();
        economy.set_test_local_inventory(&center, "cotton_cloth", paid * days);
        assert_eq!(economy.commission_batches(&center, "cotton_cloth", plant.outputs["cotton_cloth"]), 0);
        economy.set_test_local_inventory(&center, "cotton_cloth", 0.);
        let stock = economy.local[&center].goods["raw_cotton"].inventory;
        assert_eq!(economy.process_industrial_materials(
            plant, &center, 0, 1, plant.workers_per_batch, &mut ledger, 1440,
        ).unwrap(), 1);
        let super::super::MaterialOrder { ordered, taken, .. } = economy.industrial_orders[&center]["raw_cotton"];
        assert!(ordered > 0.);
        assert_eq!(taken, 0.);
        assert_eq!(economy.local[&center].goods["raw_cotton"].inventory, stock);
        let (cash, budget) = ledger.cash_conservation();
        assert_eq!(cash, budget);

        // The same cash and order signal never commission a losing batch.
        economy.local.get_mut(&center).unwrap().goods.get_mut("cotton_cloth").unwrap().set_price(1.);
        economy.industrial_output_milli.clear();
        let before = ledger.cash_conservation();
        let cash = economy.local[&center].producer_cash;
        assert_eq!(economy.process_industrial_materials(
            plant, &center, 1, 1, plant.workers_per_batch, &mut ledger, 2880,
        ).unwrap(), 0);
        assert_eq!(before, ledger.cash_conservation());
        assert_eq!(cash, economy.local[&center].producer_cash);
    }

    #[test]
    fn p72_commissions_net_spot_and_prepaid_lots_survive_a_recipe_change() {
        let world = WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.recipe == "steelworks").unwrap();
        let mut economy = MacroEconomy::initialize(world.macro_economy().inputs.clone(), world.population().totals());
        let unit = &plant.polity;
        let center = economy.markets[unit].id.clone();
        economy.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        let batches = |market: &mut MacroEconomy, shelf, order| {
            market.set_test_local_inventory(&center, "steel", shelf);
            market.local.get_mut(&center).unwrap().set_test_factory_order("steel", order);
            market.commission_batches(&center, "steel", plant.outputs["steel"])
        };
        assert_eq!(batches(&mut economy, 0., 0.000000032), 0);
        assert_eq!(batches(&mut economy, 0., 0.000455), 0);
        assert_eq!(batches(&mut economy, 69.491, 7.4), 0);
        assert_eq!(batches(&mut economy, 1., 8.400000032), 1);
        economy.industrial_output_milli.entry(center.clone()).or_default().insert("steel".into(), 7400);
        assert_eq!(batches(&mut economy, 1., 8.4), 0);

        economy.industrial_output_milli.clear();
        economy.local.get_mut(&center).unwrap().goods.get_mut("steel").unwrap().exports = 7.4;
        assert_eq!(batches(&mut economy, 8., 0.), 0);
        economy.local.get_mut(&center).unwrap().goods.get_mut("steel").unwrap().exports = 0.;
        economy.local.get_mut(&center).unwrap().material_turnover.insert("steel".into(), 7.4);
        assert_eq!(batches(&mut economy, 8., 0.), 1);
        assert_eq!(batches(&mut economy, 52., 0.), 0);

        let mut stock = plant.initial_materials().clone();
        let coke = stock["coke"];
        let iron = stock["pig_iron"];
        plant.withdraw_prepaid(1, &mut stock, None);
        let mut line = plant.shift_stock(Some(&stock), None);
        line.inputs.remove("coke");
        line.inputs.insert("pig_iron".into(), 6000);
        line.withdraw_prepaid(2, &mut stock, None);
        assert_eq!(stock["coke"], coke - plant.inputs["coke"]);
        assert_eq!(stock["pig_iron"], iron - plant.inputs["pig_iron"] - 12000);
    }

    #[test]
    fn historical_opening_refinery_uses_every_input_and_accounts_for_both_outputs() {
        let world = WorldBootstrap::load()
            .unwrap()
            .create("country_fra")
            .unwrap();
        let mut ledger =
            crate::formal_ledger::Ledger::initialize_people(std::iter::empty()).unwrap();
        let (plant, _) = world
            .industrial_plants()
            .find(|(plant, _)| plant.recipe == "oil_refinery")
            .unwrap();
        let mut economy = MacroEconomy::initialize(
            world.macro_economy().inputs.clone(),
            world.population().totals(),
        );
        let market = economy.markets.get_mut(&plant.polity).unwrap();
        market
            .commodities
            .get_mut("crude_petroleum")
            .unwrap()
            .inventory = 20.;
        market.commodities.get_mut("coal").unwrap().inventory = 0.5;
        // The opening buffer has supplied 28 batches. Coal now limits a two-batch run to one.
        assert_eq!(
            economy
                .process_industrial_materials(
                    plant,
                    &plant.polity,
                    28,
                    2,
                    plant.workers_per_batch,
                    &mut ledger,
                    0
                )
                .unwrap(),
            1
        );
        assert_eq!(
            economy.markets[&plant.polity].commodities["coal"].inventory,
            0.
        );
        assert_eq!(
            economy.markets[&plant.polity].commodities["crude_petroleum"].inventory,
            10.
        );
        assert_eq!(
            economy
                .process_industrial_materials(
                    plant,
                    &plant.polity,
                    29,
                    2,
                    plant.workers_per_batch,
                    &mut ledger,
                    0
                )
                .unwrap(),
            0
        );
        assert_eq!(
            economy.industrial_output_milli[&plant.polity]["kerosene"],
            5200
        );
        assert_eq!(
            economy.industrial_output_milli[&plant.polity]["industrial_chemicals"],
            500
        );
    }
}

#[cfg(test)]
mod shift_funding_tests {
    use super::*;
    #[test]
    fn p73b_shift_funding_is_order_independent_and_buys_real_batches() {
        let bids = || [("coal_a", "coal", "a", vec![6, 12, 18], true, false),
            ("coal_b", "coal", "b", vec![6, 12], true, false),
            ("steel", "steel", "b", vec![7, 14], true, false),
            ("not_ready", "alternate", "b", vec![1], false, false),
            ("grain", "grain", "a", vec![3], true, true)]
            .into_iter().map(|(firm, recipe, center, costs, ready, clearing)| ShiftBid {
                firm: firm.into(), recipe: recipe.into(), market: "country".into(), center: center.into(), costs, ready, clearing,
            }).collect::<Vec<_>>();
        let run = |bids| allocate_shift_funding(bids, [("country".into(), 13)].into(),
            [("a".into(), 3)].into(), &mut FeederPlan::default(), &BTreeMap::new());
        let grants = run(bids());
        assert_eq!(grants, run(bids().into_iter().rev().collect()));
        assert_eq!((grants["coal_a"].batches, grants["steel"].batches, grants["grain"].batches), (1, 1, 1));
        assert_eq!(grants.values().filter(|g| g.market).map(|g| g.ceiling).sum::<i64>(), 13);
        assert!(!grants.contains_key("coal_b"));
        assert!(!grants.contains_key("not_ready"));
    }
}
