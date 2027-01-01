//! Buy the opening bunker with the freight contract, then buy later bunkers at the ports of call.
use super::*;
use crate::{formal_ledger::PaymentLeg, tech_pm, transport::{TransportMode, operations::BunkerCall}};

// Calls are associated with the specific onward leg; visits to the same
// supplier are distinct events and later calls do not reserve existing stock.
pub(super) struct Bunker {
    pub(super) carrier: String, pub(super) owner: String, pub(super) unit: String,
    pub(super) center: String, pub(super) fuel_kg: i64, pub(super) good: &'static str,
    other_calls: Vec<(usize, String, String, i64)>,
}

pub(super) struct FuelInvoice {
    pub(super) unit: String, pub(super) center: String, pub(super) kg: i64,
    pub(super) seller: String, pub(super) cost: i64,
}
impl FuelInvoice {
    pub(super) fn id(ticket: u64, index: usize) -> String {
        if index == 0 { format!("marine_bunker:{ticket}") } else { format!("marine_bunker:{ticket}:{index}") }
    }
}
pub(in crate::formal_bootstrap) fn pooled_quay_open(
    transport: &crate::transport::operations::Operations,
    opening: &crate::administrative::AdministrativeOpening,
    administration: &crate::administrative::AdminStateTable,
    port: &str, call: &BunkerCall,
) -> bool {
    let Some(shore) = transport.bunker_shore(port) else { return false };
    let district = |station| opening.station_district(transport.network(), station);
    let quay = district(shore);
    // Financing address only. The consignment never leaves Aden for Bombay.
    let store = if shore == crate::formal_macro::aden::SHORE && call.center == crate::formal_macro::aden::CENTER {
        quay
    } else { call.center.strip_prefix("market:center:").and_then(district) };
    if matches!((quay, store), (Some(a), Some(b)) if a != b) { return false; }
    !quay.or(store).and_then(|id| administration.get(id)).is_some_and(|s| s.contested)
}

fn prepaid_passage(ledger: &Ledger, ticket: u64, plan: &Plan, at: i64,
    traffic: crate::transport::operations::Traffic) -> bool {
    let financed = |fare:String| ledger.payment(&fare)
        .is_some_and(|p| p.amount == plan.fare_centimes() && p.minute <= at)
        && ledger.payment_party(&fare, false).and_then(|owner| ledger.default_account(owner))
            .is_some_and(|account| account.account_id == TRANSPORT_ACCOUNT);
    if traffic == crate::transport::operations::Traffic::Trade {
        financed(format!("carriage:{ticket}")) || financed(format!("bullion-fare:{ticket}"))
    } else { financed(format!("transport:fare:{ticket}")) }
}

impl InitialWorld {
    // Called after embargo holds and refunds. A warehouse may anticipate a
    // funded call, but only the actual boarding can post a sale or consume fuel.
    pub(in crate::formal_bootstrap) fn funded_bunker_calls(&self) -> Vec<(i64, &BunkerCall)> {
        let now = self.clock.snapshot().total_minutes;
        let mut calls = Vec::new();
        for (ticket,plan,traffic) in self.transport.active_bunker_tickets() {
            if !prepaid_passage(&self.ledger,ticket,plan,now,traffic)
                || ["held-refund","transport:refund","bullion-refund"].iter()
                    .any(|key| self.ledger.payment(&format!("{key}:{ticket}")).is_some()) { continue; }
            let (carrier, fuel) = if plan.pooled_steam() { (TRANSPORT_ACCOUNT, "coal") } else {
                let Some(account) = plan.route().carrier_account_id.as_deref() else { continue };
                if !self.ledger.is_carrier_account(account) { continue; }
                let Some(hull) = tech_pm::industrial::registered_shipyards()
                    .filter_map(|k| self.enterprises.lines.get(&format!("firm:{k}")))
                    .find(|line| line.plant.account() == account && line.plant.recipe == "freight_network"
                        && tech_pm::industrial::site_allows(line.plant.registered_key(),"freight_network.marine_compound")
                        && line.state.retrofit().is_none() && !self.enterprises.stopped.contains(&line.plant.firm()))
                    .and_then(|line| tech_pm::catalog().method(line.state.current_id()).ok())
                    .and_then(tech_pm::industrial::installed_hull) else { continue };
                (account,hull.fuel())
            };
            for (index,leg,call,at,boarded) in self.transport.booked_bunker_calls(ticket) {
                if boarded { continue; }
                if at <= now || call.good != fuel || !(1..=1_000_000_000).contains(&call.kg)
                    || self.ledger.payment(&format!("marine_bunker_call:{ticket}:{index}")).is_some() { break; }
                if plan.pooled_steam() {
                    if !pooled_quay_open(&self.transport,&self.administrative_opening,&self.administrative_state,&leg.from,call)
                        || self.transport.bunker_shore(&leg.from)
                            .and_then(|s| self.macro_economy.pooled_bunker_market(&self.transport,s))
                            .is_none_or(|(u,c)| u != call.unit || c != call.center) { break; }
                } else {
                    let shore = self.liner_shore(&leg.from);
                    if self.market_unit_at(shore) != Some(call.unit.as_str())
                        || self.stock_center(&call.unit,shore) != call.center { break; }
                }
                let Some(node) = self.macro_economy.local.get(&call.center) else { break };
                let Some(stock) = node.goods.get(fuel) else { break };
                let ticks = stock.ask_ticks_at(stock.price_centimes);
                let cost = if plan.pooled_steam() && self.transport.bunker_shore(&leg.from)
                    == Some(crate::formal_macro::aden::SHORE) && call.center == crate::formal_macro::aden::CENTER {
                    let Ok(cost) = self.macro_economy.aden_rate(call.kg, true) else { break };
                    cost as u64
                } else { crate::formal_household::demand::precise_expense(call.kg as u64,ticks as u64) };
                let cap = if plan.pooled_steam() { call.estimate } else { MAX_AMOUNT };
                if cost == 0 || cost > cap.min(MAX_AMOUNT - node.receipts_due).max(0) as u64 { break; }
                calls.push((at,ticket,index,carrier,cost as i64,call));
            }
        }
        calls.sort_unstable_by_key(|&(at,ticket,index,..)| (at,ticket,index));
        let mut budgets = BTreeMap::new();
        let mut short = std::collections::BTreeSet::new();
        calls.into_iter().filter_map(|(at,ticket,_,carrier,cost,call)| {
            if short.contains(&ticket) { return None; }
            let balance = budgets.entry(carrier).or_insert_with(|| self.ledger.registered_account_owner(carrier)
                .and_then(|owner| self.ledger.default_account(owner))
                .filter(|b| b.account_id == carrier).map_or(0,|b| b.available));
            if *balance < cost { short.insert(ticket); return None; }
            *balance -= cost;
            Some((at,call))
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn can_supply_bulk_quay(&self, port: &str, kg: i64) -> bool {
        let Some(shore) = self.transport.bunker_shore(port) else { return false };
        self.macro_economy.quote_pooled_call(&self.transport, shore, kg).is_ok_and(|call|
            pooled_quay_open(&self.transport, &self.administrative_opening, &self.administrative_state, port, &call))
    }

    pub(in crate::formal_bootstrap) fn occupied_merchant_hulls(&self, account: &str) -> usize {
        self.freight.lots.values().chain(self.military_depot_freight())
            .filter(|lot| lot.carrier_account_id.as_deref() == Some(account)
                && matches!(lot.state, FreightState::InTransit { .. })).count()
    }

    fn liner_shore<'a>(&'a self, port: &'a str) -> &'a str {
        // Water gateway IDs and their inland market are distinct graph nodes.
        let edge = self.transport.network().segment(&format!("transfer:{port}"))
            .or_else(|| self.transport.network().segment(&format!("transfer:{}", port.trim_start_matches("place:"))));
        edge.filter(|e| e.mode == TransportMode::PortTransfer && e.to == port)
            .map_or(port, |e| e.from.as_str())
    }

    pub(super) fn marine_manifest(&self, plan: &Plan, good: &str, milli: i64) -> io::Result<Option<Bunker>> {
        let route = plan.route();
        if plan.pooled_steam() { return Ok(None); }
        let named_vessel = plan.steam_vessel().is_some();
        if !route.legs.iter().any(|l| l.mode == TransportMode::Shipping) {
            return if named_vessel { Err(invalid("该托运单没有蒸汽船海运航段。")) } else { Ok(None) };
        }
        let Some(account) = route.carrier_account_id.as_deref() else {
            return if named_vessel { Err(invalid("蒸汽船托运需要已登记的承运商。")) } else { Ok(None) };
        };
        let Some(line) = tech_pm::industrial::registered_shipyards().filter_map(|k|
            self.enterprises.lines.get(&format!("firm:{k}"))).find(|line| line.plant.recipe == "freight_network"
            && tech_pm::industrial::site_allows(line.plant.registered_key(), "freight_network.marine_compound")
            && line.plant.account() == account) else {
            return if named_vessel { Err(invalid("该承运商未登记海运船舶。")) } else { Ok(None) };
        };
        if line.state.retrofit().is_some() || self.enterprises.stopped.contains(&line.plant.firm()) {
            return Err(invalid("船厂停航，无法承运。"));
        }
        // A general freight bill is not a commissioned marine engine. Only
        // the installed hull produced by a funded conversion can be booked.
        let hull = tech_pm::industrial::installed_hull(tech_pm::catalog().method(line.state.current_id())?)
            .ok_or_else(|| invalid("承运商尚未装妥可用于本航次的船舶机组。"))?;
        let active = self.occupied_merchant_hulls(account);
        if active as i64 >= line.plant.daily_capacity { return Err(invalid("承运船舶尚未返航。")); }
        let network = self.transport.network();
        let shape = network.map_geometry()?;
        let mut calls: Vec<(usize,String,String,f64)> = Vec::new();
        for (index, leg) in route.legs.iter().enumerate().filter(|(_,l)| l.mode == TransportMode::Shipping) {
            let track = shape.tracks.get(&leg.segment_id).ok_or_else(|| invalid("缺少实测航路。"))?;
            let mut points = track.globe_points();
            let mut prev = points.next().ok_or_else(|| invalid("缺少航路里程。"))?;
            let mut length = 0.;
            for next in points { length += crate::transport::map_data::distance_km(prev,next); prev = next; }
            if !length.is_finite() || length <= 0. { return Err(invalid("无有效航路里程。")); }
            // At sea, a waypoint is not a coaling station. Only a locally
            // registered port/city with actual market stocks can supply a call.
            let shore = self.liner_shore(&leg.from);
            let market = self.market_unit_at(shore);
            let port = network.node(&leg.from).is_some_and(|n| matches!(n.kind,
                crate::transport::NodeKind::Port | crate::transport::NodeKind::City));
            if calls.is_empty() || (market.is_some() && port && self.transport.has_bunker_terminal(leg)) {
                let unit = market.ok_or_else(|| invalid("装料港无市场。"))?.to_owned();
                let center = self.stock_center(&unit,shore);
                if calls.len() >= 60 { return Err(invalid("本次联运停靠港过多。")); }
                calls.push((index,unit,center,0.));
            }
            calls.last_mut().expect("first shipping leg opens a call").3 += length;
        }
        let mut stops = Vec::with_capacity(calls.len());
        let mass = self.macro_economy.freight_mass(good)?;
        for (index,unit,center,km) in calls {
            if !(0.0..=f64::from(u32::MAX)).contains(&km) { return Err(invalid("无有效航路里程。")); }
            let km = km.ceil() as u32;
            let mut p = hull.passage(km, u32::MAX).ok_or_else(|| invalid("至下一补给港的燃料舱容不足。"))?;
            if let Some((coal,payload)) = self.transport.catalogued_passage(plan,km)? {
                // Vessel profiles give the coal-fired heat duty. Only the
                // physically installed boiler chooses the fuel to quote and burn.
                use crate::formal_macro::fuel_energy::{mj_per_tonne, rounded_replacement};
                let burn = mj_per_tonne("coal").zip(mj_per_tonne(hull.fuel()))
                    .and_then(|(a,b)| rounded_replacement(u64::from(coal),u64::from(a),u64::from(b)))
                    .and_then(|q|u32::try_from(q).ok()).ok_or_else(||invalid("船用燃料热量无效。"))?;
                p.fuel_kg = p.fuel_kg.max(burn);
                let profile_space = payload.checked_add(coal).and_then(|d|d.checked_sub(p.fuel_kg))
                    .ok_or_else(||invalid("燃料超出船型载重。"))?;
                p.payload_kg = hull.payload_with_fuel(p.fuel_kg).ok_or_else(|| invalid("燃料舱容不足。"))?
                    .min(profile_space);
            }
            if !mass.fits_payload_kg(milli,p.payload_kg) { return Err(invalid("货物与燃料合重超出船舶载重。")); }
            stops.push((index,unit,center,i64::from(p.fuel_kg)));
        }
        let mut it = stops.into_iter();
        let (_,unit,center,fuel_kg) = it.next().ok_or_else(|| invalid("无装料港。"))?;
        Ok(Some(Bunker { carrier:account.into(), owner:line.plant.firm(), unit, center, fuel_kg,
            good:hull.fuel(), other_calls:it.collect() }))
    }

    pub(super) fn bunker_invoices(&self, b:&Bunker, cargo:Option<(&str,&str,&str,i64,i64)>) -> io::Result<Vec<FuelInvoice>> {
        let (origin,store,good,qty,invoice) = cargo.unwrap_or(("","","",0,0));
        let cost = self.macro_economy.consignment_bunker_quote(&b.unit,&b.center,b.good,b.fuel_kg,origin,store,good,qty,invoice)
            .ok_or_else(||invalid("出发港燃料尚未到货。"))?;
        Ok(vec![FuelInvoice {unit:b.unit.clone(),center:b.center.clone(),kg:b.fuel_kg,cost,
            seller:Ledger::market_account_id(&self.macro_economy.markets()[&b.unit].id)}])
    }

    pub(super) fn bunker_calls(&self, b: &Bunker, fare: Option<i64>) -> BTreeMap<usize, BunkerCall> {
        let total_kg = b.other_calls.iter().map(|(_,_,_,kg)|i128::from(*kg)).sum::<i128>() + i128::from(b.fuel_kg);
        b.other_calls.iter().map(|(index,unit,center,kg)| {
            // Apportion the already signed fixed quote across legs by fuel
            // mass. Actual disbursements use the shore price at sailing time.
            let estimate = (i128::from(fare.unwrap_or(0)) * i128::from(*kg) / total_kg) as i64;
            (*index,BunkerCall {unit:unit.clone(),center:center.clone(),good:b.good.into(),kg:*kg,estimate})
        }).collect()
    }

    pub(super) fn validate_bunker_calls(&self, id: u64) -> io::Result<()> {
        let plan = self.transport.plan(id).ok_or_else(||invalid("货运预约缺失。"))?;
        if plan.pooled_steam() { return self.macro_economy.validate_pooled_bunkers(&self.ledger, &self.transport, id); }
        for (index,leg,call,when,boarded) in self.transport.booked_bunker_calls(id) {
            let carrier = plan.route().carrier_account_id.as_deref().ok_or_else(||invalid("燃料付款方缺失。"))?;
            let shore = self.liner_shore(&leg.from);
            let unit = self.market_unit_at(shore).ok_or_else(||invalid("补给港无市场。"))?;
            let market = self.macro_economy.markets().get(unit).ok_or_else(||invalid("补给港无市场。"))?;
            let receipt = format!("marine_bunker_call:{id}:{index}");
            let amount = self.ledger.posted_amount(&receipt,carrier,&Ledger::market_account_id(&market.id),"goods",&call.good);
            if call.unit != unit || call.center != self.stock_center(unit,shore)
                || boarded != amount.is_some_and(|p|p>0 && self.ledger.payment_minute(&receipt)==Some(when))
                || !boarded && self.ledger.payment_minute(&receipt).is_some() {
                return Err(invalid("补给港与装料凭证不符。"))
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn advance_paid_transport(&mut self, minute: i64) {
        self.review_baku_lot();
        let mut context = (&mut self.ledger, &mut self.macro_economy);
        let opening = &self.administrative_opening;
        let administration = &self.administrative_state;
        self.transport.advance_with_bunkering(minute, &mut context, |transport,ticket,index,plan,call,at,traffic,ctx| {
            let ledger = &mut *ctx.0;
            let economy = &mut *ctx.1;
            // Only after berth/route checks. The pooled operator can draw only
            // this prepaid leg's fuel allowance; it cannot spend another bill's
            // principal, refund, canal due, or warehouse appropriation.
            let (carrier, cap) = if plan.pooled_steam() {
                if !pooled_quay_open(transport, opening, administration, &plan.route().legs[index].from, call) {
                    return None;
                }
                if !prepaid_passage(ledger,ticket,plan,at,traffic) { return None; }
                (TRANSPORT_ACCOUNT, call.estimate)
            } else { (plan.route().carrier_account_id.as_deref()?, MAX_AMOUNT) };
            let market = economy.markets().get(&call.unit)?.id.clone();
            let seller = Ledger::market_account_id(&market);
            let reference = format!("marine_bunker_call:{ticket}:{index}");
            let mut paid = None;
            let pay = |costs: &[i64]| {
                if costs[0] <= 0 || costs[0] > cap || ledger.payment(&reference).is_some() {
                    return Err(invalid("装船燃料超出实付运费或已有装料凭证。"));
                }
                ledger.with_market_seller(&market, |l| l.transfer(&reference, carrier, &seller,
                    costs[0], at, "goods", &call.good))?;
                paid = Some(costs[0]);
                Ok(())
            };
            if plan.pooled_steam() && transport.bunker_shore(&plan.route().legs[index].from)
                == Some(crate::formal_macro::susu::SHORE) {
                if call.center != crate::formal_macro::susu::CENTER || call.good != "coal" {return None;}
                economy.buy_susu_bunker(call.kg, pay).ok()?;
            } else if plan.pooled_steam() && transport.bunker_shore(&plan.route().legs[index].from)
                == Some(crate::formal_macro::aden::SHORE) && call.center == crate::formal_macro::aden::CENTER {
                if call.good != "coal" || call.unit != crate::formal_macro::aden::UNIT { return None; }
                economy.buy_aden_bunker(call.kg, pay).ok()?;
            } else {
                economy.purchase_construction_inputs(&call.unit,&call.center,&[(&call.good,call.kg)],pay).ok()?;
            }
            paid
        }, |transport, ticket, at, ctx| transport.burn_baku_lot(ticket, at, ctx.1, ctx.0));
    }

    /// Only an installed ocean carrier at this actual departure district can
    /// quote a liner tariff. An ordinary rail/land service keeps its own bill.
    pub(super) fn quote_liner(&self,plan:Plan,good:&str,qty:i64,origin:&str,store:&str,ask:i64)
        ->Result<Plan,super::logistics::DenyReason>{
        use super::logistics::DenyReason;
        let Some(sea)=plan.route().legs.iter().find(|l|l.mode==TransportMode::Shipping) else{return Ok(plan)};
        let net=self.transport.network();
        let public = |plan| self.macro_economy.quote_pooled_sea(&self.transport, plan,
            crate::transport::operations::Traffic::PlayerFreight, i64::MAX)
            .map_err(|err| if err.kind() == io::ErrorKind::WouldBlock {DenyReason::NoStock} else {DenyReason::Blocked});
        let Some(district)=self.administrative_opening.station_district(net,self.liner_shore(&sea.from)) else{return public(plan)};
        let mut reason=None;
        for key in tech_pm::industrial::registered_shipyards() {
            let Some(line)=self.enterprises.lines.get(&format!("firm:{key}")) else{continue};
            if line.plant.district_id!=district || line.state.retrofit().is_some()
                || tech_pm::industrial::installed_hull(tech_pm::catalog().method(line.state.current_id()).map_err(|_|DenyReason::InvalidRoute)?).is_none()
                || self.enterprises.stopped.contains(&line.plant.firm()) {continue}
            let carrier=line.plant.account();
            let candidate=plan.clone().with_carrier_account(&carrier);
            let Ok(Some(manifest))=self.marine_manifest(&candidate,good,qty) else{
                reason.get_or_insert(DenyReason::Blocked); continue};
            let Ok(bills)=self.bunker_invoices(&manifest,Some((origin,store,good,qty,ask))) else{
                reason.get_or_insert(DenyReason::NoStock); continue};
            let cost=bills.iter().try_fold(0i64,|s,b|s.checked_add(b.cost)).ok_or(DenyReason::NoCash)?;
            if self.ledger.default_account(&manifest.owner).is_none_or(|p|p.available<cost) {
                reason.get_or_insert(DenyReason::NoCash); continue}
            let mass = manifest.other_calls.iter().map(|(_,_,_,kg)|i128::from(*kg)).sum::<i128>()
                + i128::from(manifest.fuel_kg);
            let total = i64::try_from((i128::from(cost)*mass + i128::from(manifest.fuel_kg) - 1)
                / i128::from(manifest.fuel_kg)).map_err(|_|DenyReason::NoCash)?;
            match self.transport.weekly_liner(candidate,&carrier,total) {
                Ok(scheduled)=>return Ok(scheduled),Err(_)=>{reason.get_or_insert(DenyReason::Blocked);}
            }
        }
        public(plan).map_err(|err|reason.unwrap_or(err))
    }

    pub(super) fn settle_marine_passage(&mut self, owner: &str, fare: i64, ticket: u64, fuel: Bunker) -> io::Result<()> {
        let payer = self.ledger.default_account(owner).ok_or_else(|| invalid("托运账户缺失。"))?.account_id.to_owned();
        let bills = self.bunker_invoices(&fuel,None)?;
        let ids:Vec<_> = (0..bills.len()).map(|i|FuelInvoice::id(ticket,i)).collect();
        for b in &bills { self.ledger.ensure_market_seller(&self.macro_economy.markets()[&b.unit].id)?; }
        let fare_id=format!("transport:fare:{ticket}");
        let reference=format!("transport:{ticket}");
        let mut legs=vec![PaymentLeg{id:&fare_id,from:&payer,to:TRANSPORT_ACCOUNT,amount:fare,
            kind:"transport_fare",reference:&reference}];
        legs.extend(bills.iter().zip(&ids).map(|(b,id)| PaymentLeg{id,from:&fuel.carrier,
            to:&b.seller,amount:b.cost,kind:"goods",reference:fuel.good}));
        self.ledger.batch_payment(&format!("marine_passage:{ticket}"),&legs,
            self.clock.snapshot().total_minutes,&BTreeMap::new())?;
        for b in bills {
            self.macro_economy.withdraw_paid_bunker(&b.unit,&b.center,fuel.good,b.kg,b.cost);
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn batch2_named_voyage_refuses_missing_bunker_then_debits_real_shipowner_and_books_only_once() -> io::Result<()> {
    use crate::formal_bootstrap::WorldBootstrap;
    let mut b=WorldBootstrap::load()?;
    let investor="person:formal_generated_country_fra_0001";
    *b.residents.get_mut(investor).unwrap()=1_000_000;
    let mut w=b.create("empire_of_japan")?;
    let minute=w.clock.snapshot().total_minutes;
    let source=w.ledger.default_account(investor).unwrap().account_id.to_owned();
    let firm="firm:nippon_yusen";
    let carrier=w.ledger.default_account(firm).unwrap().account_id.to_owned();
    w.ledger.transfer("test:marine:cash",&source,&carrier,100_000,minute,"capital_equipment",firm)?;
    let good="tea";
    let ask=w.quote_stock(good,1000)?.unit_centimes;
    let lot=w.buy_freight(good,1000,ask)?;
    let uncommissioned=w.quote_freight(lot,"area:qing_empire",ModeSet::ALL)?
        .with_carrier_account(carrier.clone());
    assert!(w.marine_manifest(&uncommissioned,good,1000).is_err());
    let uncommissioned_cash=w.ledger.cash_conservation();
    assert!(w.dispatch_quoted_freight(lot,uncommissioned).is_err());
    assert_eq!(w.ledger.cash_conservation(),uncommissioned_cash);
    assert!(matches!(w.freight.lots[&lot].state,FreightState::Purchased));

    // Commission the actual engine through the paid PM path before exercising
    // the existing fuel, freight and replay checks.
    commission_compound_test_ship(&mut w, firm)?;
    let plan=w.quote_freight(lot,"area:qing_empire",ModeSet::ALL)?.with_carrier_account(carrier.clone());
    let expected=w.marine_manifest(&plan,good,1000)?.expect("named coastal passage");
    assert!(expected.fuel_kg>0);
    let Bunker{unit,center,fuel_kg:coal_kg,..}=expected;
    let market=w.macro_economy.markets()[&unit].id.clone();
    let budget=w.ledger.cash_conservation();
    w.macro_economy.set_test_local_inventory(&center,"coal",0.);
    let before=w.ledger.default_account(firm).unwrap().cash;
    let owner=w.balance().unwrap().cash;
    assert!(w.dispatch_quoted_freight(lot,plan.clone()).is_err());
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,before);
    assert_eq!(w.balance().unwrap().cash,owner);
    assert!(matches!(w.freight.lots[&lot].state,FreightState::Purchased));
    let available=coal_kg as f64/1000.+1.;
    w.macro_economy.set_test_local_inventory(&center,"coal",available);
    let cost=w.macro_economy.construction_input_quote(&unit,&center,"coal",coal_kg)?;
    let seller=w.ledger.market_cash(&market);
    let fare=plan.fare_centimes();
    let id=w.dispatch_quoted_freight(lot,plan.clone())?;
    assert_eq!(w.ledger.market_cash(&market),seller+cost);
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,before-cost);
    assert_eq!(w.balance().unwrap().cash,owner-fare);
    assert_eq!(w.ledger.cash_conservation(),budget);
    assert!((w.macro_economy.local[&center].goods["coal"].inventory-1.).abs()<=1e-12);
    assert!(w.ledger.has_payment(&format!("marine_bunker:{id}"),&carrier,&Ledger::market_account_id(&market),cost,"goods","coal"));
    assert!(w.dispatch_quoted_freight(lot,plan).is_err());
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,before-cost);
    Ok(())
}

#[cfg(test)]
pub(super) fn commission_compound_test_ship(w: &mut InitialWorld, firm: &str) -> io::Result<()> {
    let minute=w.clock.snapshot().total_minutes;
    let carrier=w.ledger.default_account(firm).unwrap().account_id.to_owned();
    let target="freight_network.marine_compound";
    let catalog=tech_pm::catalog();
    let method=catalog.method(target)?;
    let market=w.macro_economy.markets()[&w.enterprises.lines[firm].plant.polity].id.clone();
    w.ledger.ensure_market_seller(&market)?;
    let contractor=Ledger::market_account_id(&market);
    let opening_cash=w.ledger.default_account(firm).unwrap().cash;
    let line=w.enterprises.lines.get_mut(firm).unwrap();
    let terms=tech_pm::LocalTerms {
        unit_centimes:&|_| Some(1), hourly_wage_milli:&|_,_| Some(1),
        available_electricity_milli:0,
    };
    let current=line.state.current_id().to_owned();
    let decision=catalog.evaluate_supplied(&line.state,w.clock,|_|true,&terms,365,
        |m| (m.id==target || m.id==current).then_some(0),
        |m| Ok(tech_pm::DailyAccount {
            revenue_milli: if m.id==target {1_000_000} else {0},
            ..Default::default()
        }))?;
    let mut equipment=i64::from(method.equipment_milli["machinery"]);
    let site=line.state.key().to_owned();
    line.state.begin_retrofit(catalog,target,&decision,w.clock,|_|true,
        tech_pm::OldMethodClose {
            site_key:&site,method_id:&current,through_minute:minute,open_batches:0,
            reserved_input_milli:0,undelivered_output_milli:0,unpaid_centimes:0,
        },
        tech_pm::RetrofitResources {
            ledger:&mut w.ledger,payer:&carrier,contractor:&contractor,
            free_machinery_milli:&mut equipment,
        })?;
    assert_eq!(equipment,0);
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,opening_cash-i64::from(method.retrofit_centimes));
    w.clock.advance_minutes(i64::from(method.retrofit_days)*crate::formal_clock::MINUTES_PER_DAY)?;
    line.state.advance(catalog,w.clock,|_|true)?;
    w.transport.advance(w.clock.snapshot().total_minutes);
    Ok(())
}
