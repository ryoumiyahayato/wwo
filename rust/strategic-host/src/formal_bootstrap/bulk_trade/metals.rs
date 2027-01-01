//! One clearing only. A workshop bid neither buys ingredients nor reserves a shift.
use super::{available_reserve, BTreeMap, InboundBook, InitialWorld, Offer};

pub(super) fn recipe(good: &str) -> Option<&'static str> {
    match good {
        "pig_iron" => Some("blast_furnace"),
        "steel" => Some("steelworks"),
        _ => None,
    }
}

#[derive(Default)]
pub(super) struct Calls {
    hours: BTreeMap<String, f64>,
    inputs: BTreeMap<usize, f64>,
}

pub(super) struct Charge {
    pub(super) load: super::coke::Charge,
    cash: f64,
    hours: f64,
    cost: f64,
    inputs: Vec<(usize, f64)>,
}

impl Calls {
    pub(super) fn held(&self, source: usize) -> f64 {
        self.inputs.get(&source).copied().unwrap_or_default()
    }

    pub(super) fn quote(&self, world: &InitialWorld, inbound: &InboundBook, bid: &Offer,
        spare: f64, population: &crate::formal_macro::LocalInputs, capital: &BTreeMap<String, f64>,
        offered: &BTreeMap<usize, f64>) -> Option<Charge> {
        let center = &bid.origin.pool.stock;
        if center == &bid.destination.pool.stock { return None; }
        let node = world.macro_economy.local.get(center)?;
        let id = recipe(&bid.good)?;
        let index = world.macro_economy.commodity_index(&bid.good)?;
        let runs = node.workshop_runs.as_ref()?;
        if !runs.products.contains(&(id, index)) { return None; }
        let room = runs.room.as_deref()?;
        let &(hours, wage) = room.rates.get(&index)?;
        let (free_hours, held_cash, held_inputs) = room.planned.as_ref()?;
        if !(hours > 0. && wage > 0. && hours.is_finite() && wage.is_finite()) { return None; }
        let row = crate::formal_population::workforce::production_recipes().iter()
            .find(|r| r.recipe_id == id)?;
        let [out] = row.outputs.as_slice() else { return None };
        if out.commodity_id != bid.good.as_str() || out.units <= 0. || row.inputs.is_empty() { return None; }
        let n = world.macro_economy.local.len();
        let ordinal = bid.source.checked_sub(index.checked_mul(n)?)?;
        if ordinal >= n { return None; }
        let mut tonnes = ((population.hours - node.worked_hours).min(*free_hours)
            - self.hours.get(center).copied().unwrap_or_default()) / hours;
        if !tonnes.is_finite() || tonnes <= 0. { return None; }
        let mut inputs = Vec::new();
        let mut replacement = 0.;
        let mut raw = 0.;
        for item in &row.inputs {
            let good = &item.commodity_id;
            let state = node.goods.get(good)?;
            let ratio = item.units / out.units;
            if ratio <= 0. { return None; }
            let ingredient = world.macro_economy.commodity_index(good)?;
            let source = ingredient.checked_mul(n)?.checked_add(ordinal)?;
            let (_, days, _) = world.macro_economy.center_terms(good)?;
            let reserve = available_reserve(good, node.funded_daily_orders(good),
                node.public_flows(good).1, days).max(node.reserve_shelf(good))
                .max(inbound.bunkers.target(center, good))
                .max(held_inputs.get(&ingredient).copied().unwrap_or_default());
            let left = state.inventory - reserve - inbound.upkeep_lot(center, good)
                - inbound.rail_lot(center, good) - inbound.carbon.tonnes(center, good)
                - offered.get(&source).copied().unwrap_or_default() - self.held(source);
            tonnes = tonnes.min(left / ratio);
            inputs.push((source, ratio));
            replacement += state.input_price() * ratio;
            raw += state.unit_price() * ratio;
        }
        // Recheck current local added value as well as today's actual wage.
        // A landed input premium cannot be used to reduce shop pay.
        let price = node.goods.get(bid.good.as_str())?.unit_price();
        let cost = replacement + wage.max(0.72 * (price - raw));
        if !(cost > 0. && cost < price.min(bid.ask)) { return None; }
        let cash = capital.get(center).copied().unwrap_or_else(|| node.producer_cash.floor()) - *held_cash;
        if !cash.is_finite() || cash < 1. { return None; }
        let load = super::coke::Charge::from_tonnes(spare, tonnes.min(cash.floor() / cost))?;
        Some(Charge { load, cash, hours, cost, inputs })
    }

    pub(super) fn accept(&mut self, charge: Charge, center: &str, tonnes: f64, cash: &mut f64) {
        *cash -= (charge.cost * tonnes).ceil();
        *self.hours.entry(center.to_owned()).or_default() += charge.hours * tonnes;
        for (source, ratio) in charge.inputs {
            *self.inputs.entry(source).or_default() += ratio * tonnes;
        }
    }
}

impl Charge {
    pub(super) fn split(&self, units: f64) -> Option<(f64, f64)> {
        let (shelf, fresh) = self.load.split(units)?;
        ((self.cost * fresh).ceil() <= self.cash).then_some((shelf, fresh))
    }
}

