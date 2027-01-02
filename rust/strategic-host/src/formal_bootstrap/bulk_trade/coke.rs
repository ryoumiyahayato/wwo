//! One prospective load, priced at the undiscounted coke ask. Only the
//! shortfall above the protected, unsold shelf goes to the coking workshop.
use super::{available_reserve, InboundBook, InitialWorld, Offer};

pub(super) struct Charge {
    shelf_kg: u64,
    new_kg: u64,
}

// Same upper rounding bound as LotLimit::quote_departure.
fn kg(tonnes: f64) -> u64 {
    let n = (tonnes * 1000.).floor() as u64;
    if n as f64 / 1000. > tonnes { n.saturating_sub(1) } else { n }
}

impl Charge {
    pub(super) fn from_tonnes(shelf: f64, fresh: f64) -> Option<Self> {
        let new_kg = kg(fresh);
        (new_kg > 0).then_some(Self { shelf_kg: kg(shelf), new_kg })
    }

    pub(super) fn at_source(world: &InitialWorld, inbound: &InboundBook, bid: &Offer,
        spare: f64, already_offered: f64) -> Option<Self> {
        let center = &bid.origin.pool.stock;
        let seller = world.macro_economy.local.get(center)?;
        let recipe = crate::formal_population::workforce::production_recipes().iter()
            .find(|r| r.recipe_id == "coke_works")?;
        let [feed] = recipe.inputs.as_slice() else { return None };
        let [product] = recipe.outputs.as_slice() else { return None };
        if feed.commodity_id != "coal" || product.commodity_id != "coke"
            || feed.units <= 0. || product.units <= 0. { return None; }

        // Re-read the source after dispatch. Coal in transit, at the pit,
        // promised by a bid or held for a ship cannot fire the ovens.
        let (_, days, _) = world.macro_economy.center_terms("coal")?;
        let reserve = available_reserve("coal", seller.funded_daily_orders("coal"),
            seller.public_flows("coal").1, days)
            .max(seller.reserve_shelf("coal")).max(inbound.bunkers.target(center, "coal"));
        let coal = kg(seller.bulk_inventory("coal") - reserve - inbound.upkeep_lot(center, "coal"));
        let output = (coal as f64 * product.units / feed.units).floor() as u64;
        // Registered shift quantities come from integral plant output lots.
        // A coal shelf alone cannot qualify a district for a new firing.
        let output = if world.economic_opening.requires_process_equipment("coke_works") {
            output.min((bid.shift_supply? * 1000.).round() as u64)
        } else { output };
        // Earlier accepted calls include only net new coke. Reuse their
        // sum, never count new coal inquiries as another available charge.
        let called = seller.export_bids.get("coke").copied().unwrap_or_default();
        let prior = (called * 1000.).round() as u64;
        let new_kg = output.checked_sub(prior)?;
        let shelf_kg = kg(spare).saturating_sub((already_offered * 1000.).round() as u64);
        (new_kg > 0).then_some(Self { shelf_kg, new_kg })
    }

    pub(super) fn limit(&self, gross: f64) -> Option<f64> {
        let load = kg(gross).min(self.shelf_kg.saturating_add(self.new_kg));
        (load > self.shelf_kg).then_some(load as f64 / 1000.)
    }

    // Commit only after the real route, buyer cash and resale checks.
    // A smaller executable load can be wholly covered by existing stock.
    pub(super) fn split(&self, quoted: f64) -> Option<(f64, f64)> {
        let load = (quoted * 1000.).round() as u64;
        let new = load.checked_sub(self.shelf_kg)?;
        (new > 0 && new <= self.new_kg)
            .then_some((self.shelf_kg as f64 / 1000., new as f64 / 1000.))
    }
}
