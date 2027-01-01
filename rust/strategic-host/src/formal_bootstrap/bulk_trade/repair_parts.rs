//! A closing quote has no title. Recheck both ends before the next shift,
//! after withdrawals, deliveries and the binding of the new factory wallets.
use super::*;

const PARTS: &str = "machinery";

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn offer_repair_parts(&mut self, day: i64,
        assets: &mut BTreeMap<String, f64>, inbound: &Inbound) -> io::Result<()> {
        let buyers: Vec<_> = self.macro_economy.local.iter_mut().filter_map(|(key, node)|
            node.repair_parts.take().map(|row| (key.clone(), row))).collect();
        if buyers.is_empty() { return Ok(()); }
        let mut local = BTreeMap::new();
        let mut requests = Vec::new();
        let crisis = self.dynamic_crises.industry_effects(day);
        let mut routes = BunkerRoutes::default();
        let mut budgets = BTreeMap::new();
        let mut imports = BTreeMap::new();
        let mut confirmed = BTreeMap::<String, f64>::new();
        for (buyer, row) in buyers {
            let node = &self.macro_economy.local[&buyer];
            let shelf = node.goods[PARTS];
            let eligible = row.eligible(day, &self.ledger, shelf.ask_ticks_at(shelf.price_centimes),
                MAX_AMOUNT - node.receipts_due, |firm, org, payer| {
                    let Some(plant) = self.funded_site_base(firm) else { return false };
                    self.upkeep_center(plant) == Some(buyer.as_str())
                        && self.industrial_shift_principal(plant).is_some_and(|(operator, owner)|
                            operator == org && owner == payer)
                        && self.organization_operating(org)
                        && !self.enterprises.construction.removed(firm)
                        && !self.enterprises.stopped.contains(firm)
                        && !(self.player_directs(org) && self.enterprises.stopped.contains(payer))
                        && !self.org_registry.allocation.stopped(org, "consumables")
                        && !self.org_registry.allocation.stopped(org, "production")
                        && !self.production_method(firm).is_some_and(|m| m.retrofit().is_some())
                        && !self.union_shift(org).is_some_and(|s| s.striking > 0)
                        && !crisis.strikes(plant.district_id)
                        && self.administration().get(plant.district_id).is_some_and(|d| !d.contested)
                });
            if eligible <= 0 { continue; }
            let gross = eligible as f64 / 1000.;
            local.insert(buyer.clone(), gross);
            let Some((source, milli)) = row.forwarded() else { continue };
            let due = inbound.get(&(buyer.clone(), PARTS.into())).copied().unwrap_or_default();
            // Do not relay a customer's order. A replacement on this shelf
            // or a paid shipment retires the corresponding export inquiry.
            let (_, open) = self.macro_economy.commodity_orders(&buyer, PARTS);
            let others = node.export_bids.get(PARTS).copied().unwrap_or_default();
            let gap = assets.get(&buyer).copied().unwrap_or_default() + gross + open - others - shelf.inventory - due;
            let net = milli.min(eligible).min((gap * 1000. + 1e-9).floor() as i64);
            if net > 0 { requests.push((buyer, source.to_owned(), net)); }
        }
        let mut supply = (self.economic_opening.industry_machine_supply() && !requests.is_empty())
            .then(|| machine_supply::Supply::available(self, assets, inbound, |id|
                local.get(id).copied().unwrap_or_default()));
        for (buyer, quantity) in local {
            *assets.entry(buyer).or_default() += quantity;
        }
        for (buyer, seller, net) in requests {
            let source = seller.as_str();
            let node = &self.macro_economy.local[&buyer];
            let target = assets.get_mut(&buyer).expect("eligible repair order");
            let net = if let Some(rooms) = &supply {
                let Some(cap) = rooms.limit(source, net) else { continue };
                cap
            } else { net };
            let unit = node.unit.clone();
            let fees = budgets.entry(unit.clone()).or_insert_with(||
                self.macro_economy.trade_budget(&unit, &self.ledger));
            let drawer = imports.entry(unit.clone()).or_insert_with(||
                self.macro_economy.discretionary_import_budget(&unit));
            let own = self.macro_economy.reorder_cash(&buyer);
            let foreign = self.macro_economy.local.get(source).is_some_and(|s| s.unit != unit);
            let separate = if foreign { *drawer } else { MAX_AMOUNT };
            let budget = fees.saturating_add(own).min(MAX_AMOUNT);
            let cash = node.producer_cash.floor();
            let Some(lot) = self.requote_parts(source, &buyer, net, budget, separate, cash,
                day * MINUTES_PER_DAY, &mut routes)? else { continue };
            if supply.as_mut().is_some_and(|rooms| !rooms.accept(source, lot.units)) { continue; }
            let dedicated = lot.value.min(separate);
            if foreign { *drawer -= dedicated; }
            *fees -= (lot.landed - dedicated - own).max(0);
            *target = (*target - lot.units).max(0.);
            *confirmed.entry(source.into()).or_default() += lot.units;
        }
        // Existing commissioning subtracts the seller's shelf once across
        // all customers. This order expires in the ordinary clearing pass.
        for (source, units) in confirmed {
            let node = self.macro_economy.local.get_mut(&source).expect("quoted parts seller");
            *node.export_bids.entry(PARTS.into()).or_default() += units;
        }
        Ok(())
    }

    pub(super) fn requote_parts(&mut self, seller: &str, buyer: &str, milli: i64, budget: i64,
        separate: i64, capital: f64, minute: i64, routes: &mut BunkerRoutes) -> io::Result<Option<Lot>> {
        let endpoint = |key: &str| {
            let node = self.macro_economy.local.get(key)?;
            let place = key.strip_prefix("market:center:")
                .or_else(|| self.transport.network().area_node(&node.unit))?;
            if self.transport.freight_unit(place) != Some(node.unit.as_str()) { return None; }
            Some((node.unit.clone(), place.to_owned(), self.transport.freight_station(place)?,
                self.customs_endpoint(&node.unit, place), node.goods.get(PARTS)?.unit_price()))
        };
        let Some((from, source, start, origin, ask)) = endpoint(seller) else { return Ok(None) };
        let Some((to, target, end, destination, bid)) = endpoint(buyer) else { return Ok(None) };
        if capital < 1. || budget <= 0 || ask >= bid || start == end { return Ok(None); }
        let domestic = from == to;
        if !domestic && self.civil_market_sheet(buyer, seller).is_some_and(|rows|
            self.macro_economy.trade_index(PARTS).and_then(|i| rows.get(i)).and_then(Option::as_ref)
                .is_none_or(|q| self.macro_economy.local[seller].goods[PARTS]
                    .price_ticks_at(q.unit_centimes) as f64 / PRICE_SCALE as f64 >= bid)) {
            return Ok(None);
        }
        let policy = self.trade_policy();
        // Match the located quotation and carriage even in a split jurisdiction.
        let Some(modes) = policy.modes_for_good(&from, &to, Some(&[source, target]), PARTS)
            else { return Ok(None) };
        let schedule = policy.treaty_duty_schedule(&origin, &destination, domestic, Some(PARTS));
        let Some((mass, _, _)) = self.macro_economy.center_terms(PARTS) else { return Ok(None) };
        let Some(path) = self.transport.station_route(start, end, modes, 1) else { return Ok(None) };
        let Some(path) = self.transport.bunker_route(path, modes, 1, routes,
            |port, kg| self.can_supply_bulk_quay(port, kg)) else { return Ok(None) };
        let rate = if domestic { 0 } else { self.transport.marine_cover_bp(&path.route) };
        let duties = |value| schedule.as_ref().map_or_else(||
            destination.duty_from(&origin, domestic, value), |s| s.total(value))
            .saturating_add(crate::formal_macro::marine_premium(rate, value));
        let limit = LotLimit { mass, amount: milli as f64 / 1000., ask, capital, budget,
            separate, whole_units: false };
        Ok(limit.quote_at(self, &path, minute, duties)?.filter(|lot|
            (lot.landed as f64) < bid * lot.units * saleable_at(self, seller, PARTS, &lot.plan, minute)))
    }
}
