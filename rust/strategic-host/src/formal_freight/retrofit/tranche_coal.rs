//! One conditional public bunker bid. Never create a Kit, book space,
//! buy machinery or pledge a future receipt in this pass.
use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap::freight) fn tranche_coal<T>(&mut self,
        probe: impl Fn(&Self, Plan, Traffic, i64) -> io::Result<Plan>,
        accept: impl Fn(&Self, u64, u64, &Plan, i64, i64) -> Option<T>,
    ) -> Option<T> {
        let mut projects = BTreeMap::new();
        for (&id, lot) in &self.freight.lots {
            let Some(key) = lot.pending_equipment_order().filter(|s| s.ends_with(SUFFIX)) else { continue };
            let Some((opened, firm, ..)) = parse_key(key) else { continue };
            let Some(first) = lot.dispatches.first() else { continue };
            if lot.owner != firm || lot.good != "machinery" || lot.quantity_milli <= 0
                || lot.purchase_centimes <= 0 || lot.freight_centimes <= 0
                || self.lot_signing_minute(lot) != Some(opened) { continue; }
            projects.entry(key.to_owned()).or_insert((id, first.reservation_id));
        }
        projects.into_iter().find_map(|(key, (id, ticket))| {
            let (_, firm, target, lines) = parse_key(&key)?;
            let plant = self.enterprises.lines.get(firm)?.plant.clone();
            let org = plant.organization();
            let order = self.pending_kit(&org)?;
            if order.key != key || order.ready || !self.kit_manifest_matches_site(&org, &order)
                || self.last_kit_day(&order)? >= self.clock.current_day() { return None; }
            let center = self.credit_center(&plant).ok()?;
            if !center.starts_with("market:center:") { return None; }
            let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
            let method = options.method(target).ok()?;
            // Includes original receipts, operator, paid cargo and live ETAs.
            let balance = self.staged_balance(&plant, method, lines, Some(&order))?;
            if balance.paid <= 0 || balance.cost <= 0 { return None; }
            let (gain, daily) = self.paid_tranche_terms(firm, &center, target, lines)?;
            let (report, ordinary) = self.prepare_retrofit(firm, target).ok()??;
            let quote = &report.quote;
            if ordinary.is_some() || quote.local_machine_offer || quote.routed_machine_offer
                || quote.previously_paid_milli != Some(balance.paid) || quote.budget_centimes <= 0
                || quote.installation_centimes > MAX_AMOUNT - self.macro_economy.local.get(&center)?.receipts_due
            { return None; }
            let now = self.clock.snapshot().total_minutes;
            let by = now.checked_add(MINUTES_PER_DAY)?;
            let need = quote.machinery_milli;
            let sources = report.items.get("machinery")?.sources.as_ref()?;
            let result = sources.coal_only().find_map(|(source, shore, kg)| {
                let (plan, q, total) = self.tranche_load(&plant, &center, source, shore, kg,
                    need.checked_sub(balance.paid)?, by, &probe)?;
                if total > quote.budget_centimes || balance.projected_delivery(q, total,
                    plan.arrival_minute(), now, need, gain, daily)? <= 0 { return None; }
                accept(self, id, ticket, &plan, total, by)
            });
            result
        })
    }

    // Reprice one existing load for the next review. The actual sale must
    // pass normal clearance again after coal arrives.
    fn tranche_load(&mut self, plant: &IndustrialPlant, center: &str, source: &str,
        shore: &str, kg: i64, left: i64, at: i64,
        probe: &impl Fn(&Self, Plan, Traffic, i64) -> io::Result<Plan>,
    ) -> Option<(Plan, i64, i64)> {
        if source == center || !source.starts_with("market:center:") { return None; }
        let good = "machinery";
        let (mass, days, _) = self.macro_economy.freight_terms(good)?;
        let node = self.macro_economy.local.get(source)?;
        let row = node.goods.get(good)?;
        let stock = row.inventory - export_reserve(node.funded_daily_orders(good), row.produced, days);
        let q = wave_limit(left.min(mass.milli_fitting(1)),
            stock.min(self.macro_economy.unclaimed_machine_stock(source)), 0);
        let market = self.macro_economy.markets().get(&node.unit)?;
        if q <= 0 || mass.slots_milli(q).ok()? != 1
            || market.commodities.get(good)?.inventory < q as f64 / 1000. { return None; }
        let value = self.macro_economy.construction_input_quote(&node.unit, source, good, q).ok()?;
        let seller = Ledger::market_account_id(&market.id);
        if value <= 0 || value != self.macro_economy.credit_spot_quote(&node.unit, source, good, q).ok()?.1
            || value > MAX_AMOUNT - node.receipts_due
            || value > self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT) { return None; }
        let from = terminal(self, source)?;
        let to = terminal(self, center)?;
        let policy = self.trade_policy();
        let modes = self.equipment_trade_modes(&from, &to, good, &policy)?;
        let path = self.transport.bulk_route(&from, &to, modes)?;
        if self.market_unit_at(&path.route.from) != Some(node.unit.as_str()) { return None; }
        let raw = self.transport.quote_bulk(&path, 1, at, i64::MAX).ok()?;
        let plan = probe(self, raw, Traffic::PlayerFreight, i64::MAX).ok()?;
        let fare = plan.fare_centimes();
        if !plan.pooled_steam() || plan.load_units() != 1
            || self.transport.freight_terminal(&from) != Some(plan.route().from.as_str())
            || self.transport.freight_terminal(&to) != Some(plan.route().to.as_str())
            || plan.first_departure_minute() < at || !plan.canal_dues_allowed(&self.ledger, true)
            || fare <= 0 || fare > self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(MAX_AMOUNT)
            || !plan.bunker_stops().any(|(port, call)|
                self.transport.bunker_shore(port) == Some(shore) && call.kg == kg) { return None; }
        let mut total = value.checked_add(fare)?;
        for (gov, duty) in self.import_duties_with_policy(Some(&policy), &node.unit,
            &plant.polity, Some((from.as_str(), to.as_str())), value) {
            if duty > self.ledger.room_for_receipt(&format!("account:treasury:{gov}")).unwrap_or(MAX_AMOUNT)
                { return None; }
            total = total.checked_add(duty)?;
        }
        if node.unit != plant.polity {
            total = total.checked_add(crate::formal_macro::marine_premium(
                self.transport.marine_cover_bp(plan.route()), value))?;
        }
        Some((plan, q, total))
    }

    pub(in crate::formal_bootstrap) fn tranche_coal_current(&self, id: u64, ticket: u64,
        total: i64, arrival: i64, by: i64) -> bool {
        let now = self.clock.snapshot().total_minutes;
        if arrival < now || arrival > by || now.checked_add(MINUTES_PER_DAY) != Some(by)
            || total <= 0 || !self.economic_opening.industry_tranche_coal() { return false; }
        self.tranche_cash(id, ticket).is_some_and(|budget| budget >= total)
    }

    fn tranche_cash(&self, id: u64, ticket: u64) -> Option<i64> {
        let lot = self.freight.lots.get(&id)?;
        let key = lot.pending_equipment_order()?;
        let (_, firm, target, lines) = parse_key(key)?;
        let org = lot.pending_equipment_site()?;
        let order = self.pending_kit(org)?;
        if order.key != key || !order.staged() || order.ready || lot.dispatches.first()?.reservation_id != ticket
            || self.last_kit_day(&order)? >= self.clock.current_day() { return None; }
        let plant = &self.enterprises.lines.get(firm)?.plant;
        let options = catalog().site_options(&plant.recipe, lines, plant.batch_scale());
        let method = options.method(target).ok()?;
        self.staged_balance(plant, method, lines, Some(&order))?;
        let active = options.method(&plant.method.as_ref()?.id).ok()?;
        let week = self.installment_week(plant, &self.credit_center(plant).ok()?, active)?;
        self.ledger.default_account(firm)?.available.checked_sub(self.ledger.dividend_guard(&plant.account(), firm))?
            .checked_sub(i64::from(method.retrofit_centimes))?.checked_sub(week)
    }
}
