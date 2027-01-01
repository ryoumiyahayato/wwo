//! Only funded calls and a blocked ordinary auction can request a reserve.
//! An equipment inspection, an unfunded voyage or a charted route cannot.
use super::*;
use crate::formal_macro::aden::{self as yard, CENTER, SHORE, UNIT};
use crate::transport::operations::BunkerCall;
use crate::formal_bootstrap::freight::pooled_quay_open;

pub(super) fn calls(world: &InitialWorld) -> BTreeSet<*const BunkerCall> {
    if !world.economic_opening.industry_aden_coal() { return BTreeSet::new(); }
    world.transport.active_bunker_tickets().filter(|(_, plan, _)| plan.pooled_steam())
        .flat_map(|(_, plan, _)| plan.bunker_stops())
        .filter(|(port, call)| call.center == CENTER && world.transport.bunker_shore(port) == Some(SHORE))
        .map(|(_, call)| std::ptr::from_ref(call)).collect()
}

pub(super) fn covered(world: &InitialWorld) -> f64 {
    if !world.economic_opening.industry_aden_coal() { return 0.; }
    let economy = &world.macro_economy;
    let stock = economy.local.get(CENTER).and_then(|n| n.aden.as_ref()).map_or(0., |y| y.stock());
    // A held cargo still belongs to its importer. Never buy a second copy.
    stock + economy.shipment_rows().filter(|row| yard::bound(row))
        .map(|row| row.received_units()).sum::<f64>()
}

pub(super) struct Order(Offer);

impl Order {
    pub(super) fn request(&self, day: i64, plan: &mut BTreeMap<usize,DailyBuyer>) {
        let o = &self.0;
        plan.entry(o.target).or_insert_with(|| DailyBuyer::request(day, UNIT, CENTER, "coal"))
            .consider((o.need.min(o.supply)*o.bid).ceil() as i64, o.origin.pool.unit != UNIT);
    }
}

impl InitialWorld {
    fn aden_surplus(&self, key: &str, committed: f64) -> f64 {
        let seller = &self.macro_economy.local[key];
        let (orders, made) = seller.public_flows("coal");
        let daily = orders.max(seller.funded_daily_orders("coal"));
        let days = self.macro_economy.target_stock_days("coal").unwrap_or(SPOT_DAYS);
        let keep = available_reserve("coal", daily, made, days).max(seller.reserve_shelf("coal"));
        (seller.goods["coal"].inventory - keep - committed).max(0.)
    }

    pub(super) fn aden_offers(&self, book: &InboundBook) -> Vec<Order> {
        let Some(&target) = book.quay_coal.get(SHORE) else { return Vec::new() };
        let Some((mass, _, liquidity)) = self.macro_economy.freight_terms("coal") else { return Vec::new() };
        let need = (target - covered(self)).min(liquidity);
        let Some(node) = self.macro_economy.local.get(CENTER).filter(|n| n.aden.is_some() && n.unit == UNIT)
            else { return Vec::new() };
        if need < 0.001 { return Vec::new(); }
        let stock = node.goods["coal"];
        let bid = stock.ask_ticks_at(stock.price_centimes) as f64 / PRICE_SCALE as f64;
        let indices = self.stock_indices();
        let offset = self.macro_economy.commodity_index("coal").unwrap() * indices.len();
        let endpoint = |key: &str, place: &str, unit: &str| Some(Arc::new(Endpoint {
            budget_index: indices[self.macro_economy.markets()[unit].id.as_str()],
            station: self.transport.freight_station(place)?,
            pool: BackgroundPool { stock:key.into(), unit:unit.into() }, place:place.into(),
            customs:self.customs_endpoint(unit,place),
        }));
        let Some(destination) = endpoint(CENTER,SHORE,UNIT) else { return Vec::new() };
        let policy = self.trade_policy();
        self.macro_economy.local.iter().filter_map(|(key, seller)| {
            if key == CENTER || !matches!(seller.unit.as_str(), UNIT | "british_isles_1900") { return None; }
            let place = key.strip_prefix("market:center:")?;
            if place == SHORE || self.transport.freight_unit(place)? != seller.unit { return None; }
            let supply = self.aden_surplus(key, book.bunkers.target(key,"coal")).min(liquidity);
            if supply < 0.001 { return None; }
            let ask = self.macro_economy.surplus_input_ask(key,"coal",seller.goods["coal"].unit_price(),supply);
            if ask <= 0. || ask >= bid { return None; }
            let origin = endpoint(key,place,&seller.unit)?;
            let domestic = seller.unit == UNIT;
            let modes = policy.modes_for_good(&seller.unit, UNIT, Some(&[place.into(),SHORE.into()]), "coal")?
                .without(crate::transport::TransportMode::Domestic);
            let treaty_duties = policy.treaty_duty_schedule(&origin.customs,&destination.customs,domestic,Some("coal")).map(Arc::new);
            let duty_bp = if treaty_duties.is_some() { None } else { destination.customs.uniform_rate(&origin.customs,domestic) };
            Some(Order(Offer { baseline:need, fallback:None, steel_request:None, shift_supply:None, meal_ticks:None,
                raj_storage:false, weekly_limit:None, rail_gap:None,
                source:offset+indices[key.as_str()], target:offset+indices[CENTER], pair:0, aggregate:false,
                origin,destination:destination.clone(), good:Arc::new("coal".into()), mass,modes,ask,bid,margin:bid-ask,
                supply,need,duty_bp,treaty_duties,fare_floor:0,minutes:0,route_units:need }))
        }).collect()
    }

    pub(super) fn aden_dispatch(&mut self, orders: Vec<Order>, reserve: &bunker_reserve::Reserve,
        buyers: &mut [Option<DailyBuyer>]) -> io::Result<()> {
        let Some(buyer) = buyers[orders[0].0.target].as_mut() else { return Ok(()) };
        let now = self.clock.snapshot().total_minutes;
        let mut routes = BunkerRoutes::default();
        let mut best: Option<(Offer, Lot)> = None;
        let mut committed = BTreeMap::<String,f64>::new();
        for (id, plan, _) in self.transport.active_bunker_tickets() {
            for (_, leg, call, _, boarded) in self.transport.booked_bunker_calls(id) {
                if !boarded && call.good == "coal" && !(plan.pooled_steam()
                    && self.transport.bunker_shore(&leg.from) == Some(SHORE)) {
                    *committed.entry(call.center.clone()).or_default() += call.kg as f64 / 1000.;
                }
            }
        }
        for Order(mut o) in orders {
            let Some(route) = o.stock_route(self,&mut routes,1) else { continue };
            if route.route.to != SHORE || !route.route.legs.last().is_some_and(|leg|
                    leg.mode == crate::transport::TransportMode::PortTransfer
                    && self.transport.bunker_shore(&leg.from) == Some(SHORE))
                || !route.route.legs.iter().any(|l| l.mode == crate::transport::TransportMode::Shipping)
                || route.route.legs.iter().any(|l| !o.modes.contains(l.mode)) { continue; }
            o.fare_floor = route.route.cost_units;
            let source = &o.origin.pool.stock;
            let spare = self.aden_surplus(source, committed.get(source).copied().unwrap_or_default()).min(o.supply);
            let capital = self.macro_economy.local[CENTER].producer_cash.floor();
            let cash = self.macro_economy.trade_budget(UNIT, &self.ledger);
            let Some(limit) = o.limit(self,spare,capital,o.need,cash,buyer) else { continue };
            let window = DeliveryWindow { cutoff: self.spot_cutoff(), ordinary:o.need };
            let Some(lot) = o.price_path(self,&limit,&route,&mut false,window,now,false)? else { continue };
            if !lot.plan.pooled_steam() || lot.plan.bunker_stops().next().is_none() { continue; }
            let mut room = reserve.carrier.saturating_sub(reserve.forecast).saturating_sub(reserve.aden_forecast);
            let mut draws = committed.clone();
            *draws.entry(source.clone()).or_default() += lot.units;
            if !lot.plan.bunker_stops().all(|(port,call)| {
                if self.transport.bunker_shore(port) == Some(SHORE) || call.good != "coal"
                    || !pooled_quay_open(&self.transport,&self.administrative_opening,&self.administrative_state,port,call)
                    || call.estimate > room { return false; }
                room -= call.estimate;
                let amount = draws.entry(call.center.clone()).or_default();
                *amount += call.kg as f64 / 1000.;
                self.aden_surplus(&call.center,0.) >= *amount
            }) { continue; }
            if best.as_ref().is_none_or(|(_,old)| (lot.landed as f64)*old.units < (old.landed as f64)*lot.units) {
                best = Some((o,lot));
            }
        }
        let Some((o,lot)) = best else { return Ok(()) };
        let duties = o.assess_duties(lot.value);
        let cargo = Cargo {origin:&o.origin.pool.unit,receiver:UNIT,commodity:"coal",units:lot.units,
            centers:Some([o.origin.place.clone(),SHORE.into()]),
            stock_markets:Some([o.origin.pool.stock.clone(),CENTER.into()])};
        let ledger = self.finance.trade_ledger(&mut self.ledger)?;
        self.macro_economy.dispatch_order(cargo,lot.plan,SettlementMode::OpenMarket,lot.value,
            &mut self.transport,ledger,now,Some(duties),Some(buyer))?;
        self.note_rail_dispatch(lot.meeting);
        Ok(())
    }
}
