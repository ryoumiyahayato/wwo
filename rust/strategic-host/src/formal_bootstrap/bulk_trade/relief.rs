use super::*;
use crate::{formal_bootstrap::market_party::OrgId, formal_ledger::Ledger, formal_macro::ReliefContract,
    formal_save::invalid, org_core::Kind, transport::operations::Traffic};

#[derive(Clone, Debug, PartialEq)]
pub(in crate::formal_bootstrap) struct ReliefQuote {
    owner: String,
    places: [String; 2],
    centers: [String; 2],
    units: [String; 2],
    good: String,
    milli: i64,
    ticks: i64,
    cap: i64,
    minute: i64,
    sequence: u64,
    carrier: Option<String>,
    legs: Vec<String>,
    duties: Vec<(String, i64)>,
    pub goods: i64,
    pub fare: i64,
    pub duty: i64,
    pub own_duty: i64,
    pub premium: i64,
    pub total: i64,
    pub arrival_minute: i64,
    pub expected_units: f64,
}

// Match voyage_cooling's capacity and goods. Bread's eight-hour life
// cannot be extended even when a charged travelling hold is available.
fn relief_modes(good: &str, slots: u32, allowed: ModeSet, charged: impl FnOnce() -> bool) -> ModeSet {
    if fresh_terms(good).is_none() { return allowed; }
    if slots <= crate::formal_macro::cold_chain::HOLD_TONNES
        && crate::formal_macro::cold_chain::limits(good).is_some_and(|(warm, cold)| cold > warm)
        && charged() { allowed } else { allowed.intersection(FRESH_MODES) }
}

#[test]
fn relief_sea_access_requires_a_usable_cold_hold_for_fresh_goods() {
    let capacity = crate::formal_macro::cold_chain::HOLD_TONNES;
    assert_eq!(relief_modes("bread", 1, ModeSet::ALL, || true), FRESH_MODES);
    assert_eq!(relief_modes("milk", capacity, ModeSet::ALL, || false), FRESH_MODES);
    assert_eq!(relief_modes("milk", capacity, ModeSet::ALL, || true), ModeSet::ALL);
    assert_eq!(relief_modes("milk", capacity + 1, ModeSet::ALL, || true), FRESH_MODES);
    assert_eq!(relief_modes("wheat", 1, FRESH_MODES, || false), FRESH_MODES);
}

impl InitialWorld {
    pub(super) fn retry_trade_orders(&mut self, now: i64, policy: &TradePolicy) -> io::Result<()> {
        let mut reserves = BTreeMap::new();
        let mut relief = BTreeMap::new();
        for row in self.macro_economy.shipment_rows() {
            let SettlementMode::Relief(t) = row.settlement() else { continue };
            let Some(c) = row.carriage.as_ref().filter(|c| c.held || row.relief_in_custody()) else { continue };
            if row.relief_in_custody() {
                let reason = self.relief_sale_block(row, policy, now);
                #[cfg(test)]
                if let Some(why) = reason {
                    crate::formal_macro::MacroEconomy::observe_relief_wait(row, now, why);
                }
                relief.insert(c.reservation, (false, reason.is_none(), 0));
                continue;
            }
            if !self.relief_authority(&t.owner) { continue; }
            let Some([source, destination]) = &c.stock_markets else { continue };
            let protected = *reserves.entry(&t.owner).or_insert_with(||
                self.ledger.default_account(&t.owner).unwrap().available - self.discretionary_cash(&t.owner));
            relief.insert(c.reservation, (self.relief_endpoint(destination, Some(&t.owner)).is_ok(),
                self.relief_endpoint(source, None).is_ok(), protected));
        }
        let (opening, administration) = (&self.administrative_opening, &self.administrative_state);
        self.macro_economy.retry_authorized(&mut self.transport, self.finance.trade_ledger(&mut self.ledger)?,
            now, policy, &relief, |transport, plan| plan.bunker_stops().all(|(port, call)|
                crate::formal_bootstrap::freight::pooled_quay_open(transport, opening, administration, port, call)))
    }

    pub(in crate::formal_bootstrap) fn relief_sale_block(&self, row: &crate::formal_macro::Shipment, policy: &TradePolicy, now: i64)
        -> Option<&'static str> {
        let SettlementMode::Relief(t) = row.settlement() else { return Some("非公粮合同") };
        let Some(c) = &row.carriage else { return Some("缺运输票") };
        let (Some([source, _]), Some([from, _])) = (&c.stock_markets, &c.centers) else { return Some("缺原仓") };
        if !self.relief_authority(&t.owner) { return Some("原国库无处置权限"); }
        if self.relief_endpoint(source, None).is_err() || self.transport.location(c.reservation).is_none()
            || self.transport.location(c.reservation) != self.transport.freight_terminal(from) {
            return Some("原仓受争夺或保管站不符");
        }
        if !policy.relief_buyback_allowed(&t.owner, from, &row.commodity) {
            return Some("贸易限制禁止回售");
        }
        self.macro_economy.relief_resale_price(row, &self.ledger, now).err()
    }

    /// The register includes detached custody and returning lots. Only a completed
    /// delivery credits relief_food. The amount includes outstanding holds.
    pub(in crate::formal_bootstrap) fn relief_freight<'a>(&'a self, owner: &'a str, center: &'a str)
        -> impl Iterator<Item = (&'a crate::formal_macro::Shipment, bool, i64)> + 'a {
        self.macro_economy.shipment_rows().map(|row| (row, false))
            .chain(self.macro_economy.last_arrivals().iter().chain(self.macro_economy.settled_cargo())
                .map(|row| (row, true))).filter_map(move |(row, arrived)| {
                let SettlementMode::Relief(t) = row.settlement() else { return None };
                if t.owner != owner || row.carriage.as_ref()?.stock_markets.as_ref()?[1] != center { return None; }
                let released = if arrived { t.duties.iter().find(|(g, _)| g == owner).map_or(0, |p| p.1) } else { 0 };
                Some((row, arrived, t.committed(row, &self.ledger)? - released))
            })
    }

    // Local purchases require the same public warehouse authority as deliveries,
    // even when no freight service is available. Never cache political control.
    pub(in crate::formal_bootstrap) fn controls_relief_store(&self, center: &str, owner: &str) -> bool {
        let Some(local) = self.macro_economy.local.get(center) else { return false };
        let network = self.transport.network();
        let controlled = |id| self.administration().get(id)
            .is_some_and(|s| !s.contested && s.controlling_government_org_id.as_deref() == Some(owner));
        let place = center.strip_prefix("market:center:").or_else(|| network.area_node(&local.unit));
        if let Some(id) = place.and_then(|p| self.administrative_opening.station_district(network, p)) {
            return controlled(id);
        }
        self.administrative_market_book().and_then(|b| b.center_districts.get(center))
            .is_some_and(|ids| !ids.is_empty() && ids.iter().copied().all(controlled))
    }

    pub(in crate::formal_bootstrap) fn relief_endpoint(&self, center: &str, owner: Option<&str>) -> io::Result<(String, String, usize)> {
        let unit = &self.macro_economy.local.get(center).ok_or_else(|| invalid("救济市场不存在"))?.unit;
        let place = center.strip_prefix("market:center:").or_else(|| self.transport.network().area_node(unit))
            .ok_or_else(|| invalid("救济市场没有货运站"))?;
        let station = self.transport.freight_station(place).filter(|_| self.transport.freight_unit(place) == Some(unit))
            .ok_or_else(|| invalid("救济市场与货站不符"))?;
        if let Some(o) = owner {
            if !self.controls_relief_store(center, o) {
                return Err(invalid("救济仓无明确实控政府"));
            }
        } else if let Some(id) = self.administrative_opening.station_district(self.transport.network(), place) {
            let state = self.administration().get(id).ok_or_else(|| invalid("救济站点属地不明"))?;
            if state.contested {
                return Err(invalid("救济站点处于争夺中或不受该政府控制"));
            }
        }
        Ok((unit.clone(), place.into(), station))
    }

    fn relief_authority(&self, owner: &str) -> bool {
        self.organization_operating(owner) && OrgId::new(owner).ok()
            .and_then(|id| self.org_registry.live(&id).ok()).is_some_and(|o| o.kind() == Kind::CentralGovernment)
            && self.ledger.default_account(owner).is_some_and(|a| a.account_id == format!("account:treasury:{owner}"))
    }

    pub(in crate::formal_bootstrap) fn relief_available_milli(&self, source: &str, good: &str) -> i64 {
        let Some(seller) = self.macro_economy.local.get(source) else { return 0 };
        let Some(stock) = seller.goods.get(good) else { return 0 };
        let Some((_, days, _)) = self.macro_economy.center_terms(good) else { return 0 };
        if !self.macro_economy.is_staple(good) { return 0; }
        let reserve = available_reserve(good, seller.funded_daily_orders(good), seller.public_flows(good).1, days)
            .max(seller.reserve_shelf(good)).max(stock.demanded);
        let surplus = (stock.inventory - reserve).max(0.);
        let milli = ((surplus * 1000.).floor() as i64).min(MAX_AMOUNT);
        if milli as f64 / 1000. > surplus { milli - 1 } else { milli }
    }

    pub(in crate::formal_bootstrap) fn relief_pending_units(&self, destination: &str, good: &str) -> f64 {
        self.macro_economy.shipment_rows().filter(|s| s.commodity == good
            && matches!(s.settlement(), SettlementMode::Relief(_))
            && s.carriage.as_ref().is_some_and(|c| !c.returning
                && c.stock_markets.as_ref().is_some_and(|p| p[1] == destination))).map(|s| s.units).sum()
    }

    pub(in crate::formal_bootstrap) fn quote_relief_freight(&mut self, owner: &str, source: &str,
        destination: &str, good: &str, milli: i64, cap: i64) -> io::Result<ReliefQuote> {
        let policy = self.trade_policy();
        self.price_relief(owner, source, destination, good, milli, cap, &policy, &mut BunkerRoutes::default(),true)
            .map(|(q,_)|q)
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn relief_departure(&self, source: &str, good: &str,
        destination: &(String, String, usize), policy: &TradePolicy) -> Option<usize> {
        let origin = self.relief_origin(source, good, destination, policy, 1)?;
        (self.transport.supplied_departures(destination.2, &[origin], &mut BunkerRoutes::default(),
            |port, kg| self.can_supply_bulk_quay(port, kg)) != 0).then_some(origin.0)
    }

    pub(in crate::formal_bootstrap) fn relief_origin(&self, source: &str, good: &str,
        destination: &(String, String, usize), policy: &TradePolicy, min_slots: u32) -> Option<(usize, ModeSet)> {
        let (origin, from, start) = self.relief_endpoint(source, None).ok()?;
        let (receiver, to, end) = destination;
        if start == *end { return None; }
        let allowed = policy.modes_for_good(&origin, receiver, Some(&[from, to.clone()]), good)?;
        let modes = relief_modes(good, min_slots, allowed, ||
            self.macro_economy.cold_hold_available(source, self.clock.snapshot().total_minutes));
        Some((start, modes))
    }

    // Shared policy and coal availability are scoped to a read-only auction.
    // Signing always rebuilds both against the current world.
    pub(in crate::formal_bootstrap) fn preview_relief_freight(&mut self, owner: &str, source: &str,
        destination: &str, good: &str, milli: i64, cap: i64, policy: &TradePolicy,
        routes: &mut BunkerRoutes) -> io::Result<ReliefQuote> {
        self.price_relief(owner, source, destination, good, milli, cap, policy, routes,false).map(|(q, _)| q)
    }

    fn price_relief(&mut self, owner: &str, source: &str, destination: &str, good: &str,
        milli: i64, cap: i64, policy: &TradePolicy, routes: &mut BunkerRoutes, fresh:bool) -> io::Result<(ReliefQuote, Plan)> {
        if source == destination || !self.macro_economy.is_staple(good) || !self.relief_authority(owner)
            || !(1..=MAX_AMOUNT).contains(&cap) || !(1..=MAX_AMOUNT).contains(&milli) {
            return Err(invalid("救济采购权限、品种、数量或限额无效"));
        }
        let (origin, from, start) = self.relief_endpoint(source, None)?;
        let (receiver, to, end) = self.relief_endpoint(destination, Some(owner))?;
        if start == end { return Err(invalid("救济货物起讫为同一货站")); }
        let places = [from, to];
        let quote = self.retail_quote_at(&origin, source, good, milli)?;
        let goods = quote.amount_centimes;
        let seller = &self.macro_economy.local[source];
        let ticks = seller.goods[good].ask_ticks_at(quote.unit_centimes);
        let (mass, _, _) = self.macro_economy.center_terms(good).ok_or_else(|| invalid("粮食品种不可托运"))?;
        let quantity = milli as f64 / 1000.;
        if self.relief_available_milli(source, good) < milli || seller.receipts_due > MAX_AMOUNT - goods {
            return Err(invalid("产地留粮或应收额度不足"));
        }
        let local = &self.macro_economy.local[destination];
        let stored = local.relief_food.get(good).copied().unwrap_or_default();
        let demand = local.goods[good].demanded;
        let target = local.public_ration_supply(good, demand).ceiling;
        let pending = self.relief_pending_units(destination, good);
        if pending + quantity > target && self.ration_buffer_limit(owner,destination,good,fresh)<milli {
            if target < quantity { return Err(invalid("救济仓已有存粮或本批超过当地需求")); }
            return Err(invalid("在途或中断救济货批已占用本地需求"));
        }
        if stored + pending + quantity > MAX_AMOUNT as f64 / 1000. { return Err(invalid("救济仓容量不足")); }
        let allowed = policy.modes_for_good(&origin, &receiver, Some(&places), good)
            .ok_or_else(|| invalid("贸易限制禁止救济采购"))?;
        let minute = self.clock.snapshot().total_minutes;
        let slots = mass.slots_milli(milli)?;
        let modes = relief_modes(good, slots, allowed, || self.macro_economy.cold_hold_available(source, minute));
        let grams=mass.grams_milli(milli)?;
        let route = self.transport.weighed_station_route(start,end,modes,slots,grams)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "没有救济运输线路"))?;
        let route = self.transport.bunker_route(route, modes, slots, routes,
            |port, kg| self.can_supply_bulk_quay(port, kg))
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotConnected, "救济航线没有可用装料码头"))?;
        let ready = minute + self.rail_interchange_wait(&route.route);
        if self.transport.bulk_payload_kg(&route).is_some_and(|kg|grams>u64::from(kg)*1000) {
            return Err(io::Error::new(io::ErrorKind::NotConnected,"救济货运改道超出桥面核载"));
        }
        let plan = self.transport.quote_bulk(&route, slots, ready, i64::MAX)?.with_goods(grams);
        let plan = self.macro_economy.quote_pooled_sea(&self.transport, plan, Traffic::Trade, i64::MAX)?;
        let plan = assign_carrier(plan, &self.bulk_carriers());
        let cooling = self.macro_economy.voyage_cooling(source, good, &plan, minute);
        let expected_units = quantity * if cooling > 0 {
            crate::formal_macro::cold_chain::retention(good, plan.arrival_minute() - minute + minute % 60, cooling)
        } else { saleable(good, &plan, minute - minute % 60) };
        if expected_units <= 0. || !plan.canal_dues_allowed(&self.ledger, true)
            || plan.bunker_stops().any(|(port, call)| !self.can_supply_bulk_quay(port, call.kg)) {
            return Err(invalid("救济货物不能保鲜、通关或装料"));
        }
        let duties = policy.duties(self, (&origin, &receiver), (&places[0], &places[1]), good, goods);
        let duty = Ledger::import_quote_total(&duties)?;
        let own_duty = duties.iter().find(|(g, _)| g == owner).map_or(0, |d| d.1);
        let premium = if origin == receiver { 0 } else {
            crate::formal_macro::marine_premium(self.transport.marine_cover_bp(plan.route()), goods)
        };
        let fare = plan.fare_centimes();
        let total = goods.checked_add(fare).and_then(|n| n.checked_add(duty)).and_then(|n| n.checked_add(premium))
            .filter(|n| fare > 0 && duty <= goods && *n <= cap && *n <= self.discretionary_cash(owner))
            .ok_or_else(|| invalid("救济采购超过授权或国库可用余额"))?;
        Ok((ReliefQuote { owner: owner.into(), places, centers: [source.into(), destination.into()],
            units: [origin, receiver], good: good.into(), milli, ticks, cap, minute,
            sequence: self.macro_economy.next_relief_booking(), carrier: plan.route().carrier_account_id.clone(),
            legs: plan.route().legs.iter().map(|l| l.segment_id.clone()).collect(), duties, goods, fare,
            duty, own_duty, premium, total, arrival_minute: plan.arrival_minute(), expected_units }, plan))
    }

    pub(in crate::formal_bootstrap) fn dispatch_relief_freight(&mut self, q: ReliefQuote) -> io::Result<String> {
        let policy = self.trade_policy();
        let (fresh, plan) = self.price_relief(&q.owner, &q.centers[0], &q.centers[1], &q.good, q.milli, q.cap,
            &policy, &mut BunkerRoutes::default(),true)?;
        if q != fresh { return Err(invalid("救济报价已过期或条件发生变化")); }
        let cargo = Cargo { origin: &q.units[0], receiver: &q.units[1], commodity: &q.good,
            units: q.milli as f64 / 1000., centers: Some(q.places), stock_markets: Some(q.centers) };
        let terms = ReliefContract { payer: self.ledger.treasury_account(&q.owner)?, owner: q.owner,
            milli: q.milli, ticks: q.ticks, cap: q.cap, duties: q.duties.clone(), previous: Vec::new(), custody_since: None };
        self.macro_economy.dispatch_order(cargo, plan, SettlementMode::Relief(Box::new(terms)), q.goods,
            &mut self.transport, self.finance.trade_ledger(&mut self.ledger)?, q.minute, Some(q.duties), None)?;
        Ok(self.macro_economy.last_allocation_id().into())
    }
}
