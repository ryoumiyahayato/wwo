//! One stopped conversion shipment may motivate a residual public coal bid.
//! No quote, authority, cargo, reservation or payment is changed here.
use super::*;

// One scan for the whole basket. Subsequent tentative calls draw only
// against this quote's copy. No stored reservation is altered.
#[derive(Clone, Default)]
pub(in crate::formal_bootstrap::freight) struct KitFuel {
    kg: BTreeMap<String, [i64; 3]>,
}

fn bin(shore: &str) -> usize {
    match shore {
        crate::formal_macro::aden::SHORE => 1,
        crate::formal_macro::susu::SHORE => 2,
        _ => 0,
    }
}

impl KitFuel {
    pub(in crate::formal_bootstrap::freight) fn active(world: &InitialWorld) -> Self {
        let mut fuel = Self::default();
        for (ticket, plan, _) in world.transport.active_bunker_tickets() {
            for (_, leg, call, _, boarded) in world.transport.booked_bunker_calls(ticket) {
                if boarded || call.good != "coal" { continue; }
                let shore = if plan.pooled_steam() { world.transport.bunker_shore(&leg.from) } else { None };
                let used = &mut fuel.kg.entry(call.center.clone()).or_default()[bin(shore.unwrap_or(""))];
                *used = used.saturating_add(call.kg);
            }
        }
        fuel
    }

    fn held(&self, center: &str, shore: &str) -> i64 {
        self.kg.get(center).map_or(0, |row| row[bin(shore)])
    }

    // For a route calling more than once at one bin, exclude its first
    // exhausted departure from the single bounded detour search.
    pub(in crate::formal_bootstrap::freight) fn supplies(&self, world: &InitialWorld,
        port: &str, kg: i64, blocked: Option<&str>) -> bool {
        if blocked == Some(port) { return false; }
        let Some(shore) = world.transport.bunker_shore(port) else { return false };
        let Some((_, center)) = world.macro_economy.pooled_bunker_market(&world.transport, shore)
            else { return false };
        world.can_supply_bulk_quay(port, kg.saturating_add(self.held(&center, shore)))
    }

    // Returns the first port that cannot support the whole quoted prefix.
    // A failed quotation consumes nothing, including its earlier calls.
    fn calls<'a>(&self, world: &InitialWorld, plan: &'a Plan)
        -> Result<BTreeMap<(&'a str, usize), i64>, (&'a str, i64)> {
        let mut additions = BTreeMap::<(&str, usize), i64>::new();
        if !plan.pooled_steam() { return Ok(additions); }
        for (port, call) in plan.bunker_stops() {
            let shore = world.transport.bunker_shore(port).ok_or((port, 0))?;
            let total = additions.entry((&call.center, bin(shore))).or_default();
            if call.good != "coal" || call.kg <= 0 { return Err((port, 0)); }
            *total = total.checked_add(call.kg).ok_or((port, 0))?;
            if !self.supplies(world, port, *total, None) {
                return Err((port, *total));
            }
        }
        Ok(additions)
    }

    pub(in crate::formal_bootstrap::freight) fn verify<'a>(&self, world: &InitialWorld,
        plan: &'a Plan) -> Result<(), &'a str> {
        self.calls(world, plan).map(|_| ()).map_err(|(port, _)| port)
    }

    // Only the failing prefix, including earlier visits to this same bin.
    // A counter with enough stock but no receipt room cannot trigger a retry.
    pub(in crate::formal_bootstrap::freight) fn short_of_coal(&self, world: &InitialWorld,
        plan: &Plan) -> bool {
        let Err((port, kg)) = self.calls(world, plan) else { return false };
        if kg <= 0 { return false; }
        let Some(shore) = world.transport.bunker_shore(port) else { return false };
        let Some((_, center)) = world.macro_economy.pooled_bunker_market(&world.transport, shore)
            else { return false };
        let Some(node) = world.macro_economy.local.get(&center) else { return false };
        let Some(total) = self.held(&center, shore).checked_add(kg) else { return false };
        let stock = match shore {
            crate::formal_macro::aden::SHORE => node.aden.as_ref().map(|yard| yard.stock()),
            crate::formal_macro::susu::SHORE => node.susu.as_ref().map(|port| port.bunker()),
            _ => node.goods.get("coal").map(|s| s.inventory),
        };
        stock.is_some_and(|q| q >= 0. && q < total as f64 / 1000.)
    }

    pub(in crate::formal_bootstrap::freight) fn check<'a>(&mut self, world: &InitialWorld,
        plan: &'a Plan, take: bool) -> Result<(), &'a str> {
        let additions = self.calls(world, plan).map_err(|(port, _)| port)?;
        if take {
            for ((center, store), amount) in additions {
                let used = &mut self.kg.entry(center.into()).or_default()[store];
                *used = used.saturating_add(amount);
            }
        }
        Ok(())
    }
}

pub(in crate::formal_bootstrap) struct KitCoalNeed {
    pub(in crate::formal_bootstrap) lot: u64,
    pub(in crate::formal_bootstrap) ticket: u64,
    pub(in crate::formal_bootstrap) center: String,
    pub(in crate::formal_bootstrap) target: f64,
    pub(in crate::formal_bootstrap) shortage: f64,
    pub(in crate::formal_bootstrap) cost: i64,
    pub(in crate::formal_bootstrap) fare: i64,
    pub(in crate::formal_bootstrap) tranche: Option<(i64, i64)>,
}

impl InitialWorld {
    // The clearing supplies its own residual port budget, funded bunker book
    // and inbound stock. Return at most one option after ordinary demand.
    // Keep the stop ticket with the lot id. A new interruption is a new case.
    pub(in crate::formal_bootstrap) fn stopped_kit_coal(
        &mut self,
        carrier_left: i64,
        probe: impl Fn(&Self, Plan, Traffic, i64) -> io::Result<Plan>,
        port_room: impl Fn(&Self, &str) -> Option<(f64, f64)>,
    ) -> Option<KitCoalNeed> {
        if carrier_left <= 0 { return None; }
        let mut stops: Vec<_> = self.freight.lots.iter().filter_map(|(&id, lot)| {
            let ticket = lot.kit_stop_ticket()?;
            let hold = lot.pending_equipment_order()?;
            let book = &self.org_registry.allocation;
            if !lot.equipment.as_ref()?.is_conversion() || lot.quantity_milli <= 0
                || lot.purchase_centimes <= 0 || book.kit_stored(hold) || book.kit_terminated(hold)
                || self.unpaid_cargo_bill(id) || !lot.valid_equipment_route() { return None; }
            let org = self.equipment_operator(lot)?;
            let account = self.ledger.default_account(&lot.owner)?;
            let last = lot.dispatches.last()?;
            let place = lot.dispatch_origin().ok()?;
            if account.available <= 0 || last.landed.as_deref() != Some(place) || place == last.to
                || last.posted_fare(&self.ledger, account.account_id).is_err()
                || last.refund_centimes > 0 && !self.ledger.has_payment(
                    &format!("transport:refund:{ticket}"), TRANSPORT_ACCOUNT, account.account_id,
                    last.refund_centimes, "transport_refund", &format!("transport:{ticket}")) {
                return None;
            }
            let key = self.operated_offer(lot, org).map_or_else(
                || format!("reship:{id}:{ticket}:0"), |offer| offer.0);
            Some((book.priority(org, &key), id, ticket, place.to_owned(), last.to.clone()))
        }).collect();
        if stops.is_empty() && (!self.economic_opening.industry_tranche_coal()
            || !self.freight.lots.values().any(|lot| !lot.dispatches.is_empty()
                && lot.pending_equipment_order().is_some())) { return None; }
        stops.sort_by_key(|s| (s.0, s.1));
        let policy = self.trade_policy();
        let mut fuel = KitFuel::active(self);
        for (_, id, ticket, place, to) in stops {
            let lot = &self.freight.lots[&id];
            let Ok(units) = self.macro_economy.freight_mass(&lot.good)
                .and_then(|mass| mass.slots_milli(lot.quantity_milli)) else { continue };
            // This includes the ordinary fare, a dedicated carrier and the
            // bounded V62 detour. A payable way out has priority over coal.
            if self.remaining_freight_route(id, &place, &to, &policy, units, Some(&mut fuel)).is_ok() { continue; }
            let lot = &self.freight.lots[&id];
            let Some(modes) = self.freight_trade_modes(lot, &place, &to, &policy) else { continue };
            let Ok(route) = self.transport.quote_service_from_origin(&place, &to, &lot.origin,
                modes, units, self.clock.snapshot().total_minutes, Traffic::PlayerFreight) else { continue };
            if !matches!(self.marine_manifest(&route, &lot.good, lot.quantity_milli), Ok(None)) { continue; }
            // The supplied probe must price the same loaded timetable under
            // PlayerFreight, relaxing only physical availability at the quay.
            let Ok(plan) = probe(self, route, Traffic::PlayerFreight, i64::MAX) else { continue };
            if !plan.pooled_steam() || plan.load_units() != units || plan.route().to != to
                || !plan.canal_dues_allowed(&self.ledger, true) { continue; }
            let fare = plan.fare_centimes();
            if self.kit_coal_authority(lot, fare).is_none() { continue; }
            let Some((center, target, shortage, cost)) =
                self.kit_coal_shortage(&plan, &fuel, &|center| port_room(self, center)) else { continue };
            if cost <= carrier_left {
                return Some(KitCoalNeed { lot: id, ticket, center, target, shortage, cost, fare, tranche: None });
            }
        }
        if !self.economic_opening.industry_tranche_coal() { return None; }
        self.tranche_coal(probe, |world, lot, ticket, plan, total, by| {
            if !fuel.short_of_coal(world, plan) { return None; }
            let (center, target, shortage, cost) =
                world.kit_coal_shortage(plan, &fuel, &|center| port_room(world, center))?;
            (cost <= carrier_left).then_some(KitCoalNeed { lot, ticket, center, target, shortage,
                cost, fare: plan.fare_centimes(), tranche: Some((total, by)) })
        })
    }

    pub(in crate::formal_bootstrap) fn kit_coal_current(&self, id: u64, ticket: u64,
        fare: i64, arrival: i64) -> bool {
        let Some(lot) = self.freight.lots.get(&id) else { return false };
        let Some(hold) = lot.pending_equipment_order() else { return false };
        let book = &self.org_registry.allocation;
        lot.kit_stop_ticket() == Some(ticket) && lot.quantity_milli > 0 && lot.purchase_centimes > 0
            && !book.kit_stored(hold) && !book.kit_terminated(hold) && !self.unpaid_cargo_bill(id)
            && arrival >= self.clock.snapshot().total_minutes
            && self.kit_coal_authority(lot, fare).is_some_and(|expiry| expiry.is_none_or(|day|
                arrival.checked_add(MINUTES_PER_DAY - 1).is_some_and(|m| m / MINUTES_PER_DAY <= day)))
    }

    // Original room has no supplement deadline. The outer None rejects the bid.
    fn kit_coal_authority(&self, lot: &FreightLot, fare: i64) -> Option<Option<i64>> {
        if fare <= 0 || lot.freight_centimes.checked_add(fare).is_none_or(|v| v > MAX_AMOUNT)
            || self.ledger.default_account(&lot.owner)?.available < fare { return None; }
        let org = self.equipment_operator(lot)?;
        let extra = fare.saturating_sub(lot.freight_room());
        if extra <= 0 { return Some(None); }
        let (key, cap, _, _) = self.operated_offer(lot, org)?;
        if extra > cap || !self.org_registry.allocation.pending(org, &key) { return None; }
        let serial = self.allocation_serial(org, &key)?;
        let owner = OrgId::new(org).ok()?;
        // A newly purchased trainload cannot supply today's dispatch pass.
        // At actual unloading the live authority and fare are checked again.
        let (_, expiry) = self.equipment_fare_authority(&owner, &key, serial)?;
        (expiry > self.clock.current_day()).then_some(Some(expiry))
    }

    fn kit_coal_shortage(&self, plan: &Plan, active: &KitFuel, room: &impl Fn(&str) -> Option<(f64, f64)>)
        -> Option<(String, f64, f64, i64)> {
        let mut fuel = BTreeMap::new();
        let mut cost = 0_i64;
        for (port, call) in plan.bunker_stops() {
            if call.good != "coal" || call.kg <= 0 || call.estimate <= 0
                || !pooled_quay_open(&self.transport, &self.administrative_opening,
                    &self.administrative_state, port, call) { return None; }
            let shore = self.transport.bunker_shore(port)?;
            let row = fuel.entry((call.center.as_str(), bin(shore))).or_insert((shore, 0_i64));
            row.1 = row.1.checked_add(call.kg)?;
            cost = cost.checked_add(call.estimate)?;
        }
        let mut need = None;
        for ((center, store), (shore, kg)) in fuel {
            let booked = active.held(center, shore);
            if self.macro_economy.quote_pooled_call(&self.transport, shore, kg.checked_add(booked)?).is_ok() {
                continue;
            }
            // Ordinary port failure must be physical, not a missing market,
            // a private bin, a second shortage, or an existing unfilled call.
            if store != 0 || need.is_some() { return None; }
            let (paid, inbound) = room(center)?;
            let stock = self.macro_economy.local.get(center)?.goods.get("coal")?.inventory;
            if !stock.is_finite() || !paid.is_finite() || !inbound.is_finite()
                || paid < 0. || inbound < 0. || stock + 1e-9 < paid
                || paid + 1e-9 < booked as f64 / 1000. { return None; }
            let target = paid + kg as f64 / 1000.;
            let shortage = target - stock - inbound;
            if shortage + 1e-9 < 0.001 { return None; }
            need = Some((center.to_owned(), target, shortage, cost));
        }
        need
    }
}
