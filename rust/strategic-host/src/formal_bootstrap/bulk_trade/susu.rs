//! Re-quote a single charter on the same daily voucher as other suppliers.
//! A probe can request bunker stock, never move goods or reserve a berth.
use super::*;
mod inquiry;
mod delivery;
use crate::formal_macro::susu_inquiry::{OilInquiry, Passage};
use crate::{
    formal_bootstrap::freight::pooled_quay_open,
    formal_ledger::{Ledger,TRANSPORT_ACCOUNT},
    formal_macro::{LocalInputs,MacroEconomy,susu::{CENTER,SHORE,SG,SG_CENTER,Haul,PipeOrder,SHIFT_KG}},
};

pub(super) struct Inquiry {
    offer:Offer,
    route:Arc<BulkRoute>,
    cart:Option<Haul>,
    fuel:bool,
    covered:f64,
    delivery: Option<delivery::Delivery>,
}

impl Inquiry {
    pub(super) fn request(&self,day:i64,buyers:&mut BTreeMap<usize,DailyBuyer>) {
        let o=&self.offer;
        let d=&o.destination.pool;
        buyers.entry(o.target).or_insert_with(||DailyBuyer::request(day,&d.unit,&d.stock,&o.good))
            .consider((o.need.min(o.supply)*o.bid).ceil() as i64,true);
    }
    fn preview(&self,w:&InitialWorld)->io::Result<Option<Passage>> {
        self.preview_stage(w,false,&mut "unknown",None)
    }
    fn preview_stage(&self,w:&InitialWorld,probe:bool,stage:&mut &'static str,
        receipt:Option<&mut OilInquiry>)->io::Result<Option<Passage>> {
        let mut grants=BTreeMap::new();
        let day=self.delivery.map_or(w.clock.current_day(), |d| d.day);
        self.request(day,&mut grants);
        w.macro_economy.approve_buyers(day,&mut grants,&w.ledger);
        let buyer=&grants[&self.offer.target];
        if let Some(terms)=receipt.and_then(|r| r.delivery.as_mut()) {
            terms.probe_room=Some(self.buyer_room(w,buyer,self.offer.need,self.offer.supply)?);
        }
        // Discard the itinerary even if the forecast had enough fuel.
        // Only susu_dispatch may request a fresh, stock-backed booking.
        let lot=self.price(w,buyer,self.offer.need,self.offer.supply,self.covered,probe,stage)?;
        Ok(lot.as_ref().and_then(Passage::from_lot))
    }
    fn price(&self,w:&InitialWorld,buyer:&DailyBuyer,need:f64,supply:f64,covered:f64,probe:bool,
        stage:&mut &'static str)->io::Result<Option<Lot>> {
        let o=&self.offer;
        let d=&o.destination.pool;
        let capital=w.macro_economy.local[&d.stock].producer_cash.floor();
        let cash=w.macro_economy.trade_budget(&d.unit,&w.ledger);
        *stage="buyer_limit";
        let Some(mut limit)=o.limit(w,supply,capital,need,cash,buyer) else {
            if self.delivery.is_some() {
                *stage=if !o.can_cover_fare(need.min(supply).min(o.route_units)) {"freight_floor"}
                    else if buyer.receiving_cap(capital)<1. {"receiving_cap"}
                    else if !buyer.has_room() {"voucher"} else {"fee_budget"};
            }
            return Ok(None)
        };
        let now=self.delivery.map_or(w.clock.snapshot().total_minutes, |d| d.ready);
        let window=DeliveryWindow {cutoff:w.spot_cutoff(),ordinary:need};
        // Re-price smaller whole slots when a full parcel would spend the
        // money needed for its own coal or the cart's committed wages.
        loop {
            *stage="no_delivered_quote";
            let mut full=false;
            let Some(lot)=o.price_path(w,&limit,&self.route,&mut full,window,now,probe)? else {
                if self.delivery.is_some() {
                    *stage=if full {"no_sailing_or_fuel"}
                        else if limit.budget < o.fare_floor as i64 {"fee_budget"}
                        else if !o.can_cover_fare(limit.amount.min(limit.capital/limit.ask).min(o.route_units)) {
                            "freight_at_receiving_cap"
                        } else {"no_affordable_margin_or_sailing"};
                }
                return Ok(None)
            };
            if let Some(delivery)=self.delivery {
                let cap=delivery.need(lot.plan.arrival_minute(),covered);
                if lot.units>cap {
                    *stage="covered_by_arrival";
                    if cap<0.001 || cap>=limit.amount {return Ok(None);}
                    limit.amount=cap;
                    continue;
                }
            }
            *stage="loading_quay";
            let Some((port,call))=lot.plan.bunker_stops().next() else {return Ok(None)};
            if call.center!=o.origin.pool.stock || !pooled_quay_open(&w.transport,&w.administrative_opening,
                &w.administrative_state,port,call) {return Ok(None);}
            let (committed,room)=w.susu_fuel_room(&call.center);
            let fuel=call.kg as f64/1000.;
            let fee=self.cart.map_or(0,|c|c.fee(lot.units));
            let landed=lot.landed.saturating_add(fee);
            let ready=if call.center==CENTER {
                probe || w.macro_economy.local[CENTER].susu.as_ref().unwrap().bunker()>=committed+fuel
            } else { supply>=lot.units+fuel };
            if ready && call.estimate<=room && landed-lot.value.min(limit.separate)<=limit.budget
                && lot.value.saturating_add(fee) as f64<=limit.capital
                && (landed as f64)<o.bid*lot.units*saleable_at(w,&o.origin.pool.stock,&o.good,&lot.plan,now) {
                *stage="quoted";
                return Ok(Some(lot));
            }
            *stage=if !ready {"fuel"} else if call.estimate>room {"carrier"}
                else if landed-lot.value.min(limit.separate)>limit.budget
                    || lot.value.saturating_add(fee) as f64>limit.capital {"buyer_limit"} else {"margin"};
            let slots=lot.plan.load_units();
            // At Singapore the cargo and this voyage's bunkers draw from
            // the same shelf. Requote the remaining kg before dropping a
            // whole slot. Previous calls were deducted in susu_spare.
            if !ready && w.economic_opening.industry_susu_coal()
                && call.center == SG_CENTER && o.good.as_str() == "coal" {
                let mut kg = ((supply * 1000.).floor() as i64 - call.kg).max(0);
                if kg > 0 && kg as f64 / 1000. + fuel > supply { kg -= 1; }
                let net = kg as f64 / 1000.;
                if kg > 0 && net < lot.units && net < limit.amount && limit.mass.slots(net)? == slots {
                    limit.amount = net;
                    continue;
                }
            }
            if slots<=1 {return Ok(None);}
            let next=limit.mass.units_fitting(slots-1);
            if next>=limit.amount {return Ok(None);}
            limit.amount=next;
        }
    }
}

impl InitialWorld {
    fn susu_fuel_room(&self,center:&str)->(f64,i64) {
        let mut room=self.ledger.registered_account_owner(TRANSPORT_ACCOUNT)
            .and_then(|owner|self.ledger.default_account(owner))
            .filter(|a|a.account_id==TRANSPORT_ACCOUNT).map_or(0,|a|a.available);
        let mut kg=0i64;
        for (ticket,plan,_) in self.transport.active_bunker_tickets() {
            for (_,_,call,_,boarded) in self.transport.booked_bunker_calls(ticket) {
                if boarded {continue;}
                if plan.pooled_steam() {room=room.saturating_sub(call.estimate);}
                if call.center==center && call.good=="coal" {kg=kg.saturating_add(call.kg);}
            }
        }
        (kg as f64/1000.,room.max(0))
    }

    // The pump runs before today's checkout. Use the previous closed tape
    // and the same durable receipts after a reload, never the live meter.
    fn brandan_lamp_reserve(&self, days: f64) -> Option<f64> {
        if !self.economic_opening.industry_indies_lighting() { return None; }
        let node = self.macro_economy.local.get(CENTER)?;
        let day = self.macro_economy.last_settlement_hour() / 24;
        if day <= 0 || !(0..=1).contains(&(self.clock.current_day() - day))
            || node.closed_volumes(day).is_none() { return None; }
        let good = "kerosene";
        let classes = &node.class_checkout.as_ref()?.get(good)?.amounts;
        let held = node.seasonal.pantry.get(good)?;
        if self.economic_opening.industry_lamp_room() && node.lamp_ticket(day).is_some() {
            return Some(self.raj_lamps(node, good)?.reserve(days, node.public_flows(good).1));
        }
        let need = classes.iter().map(|r| r[0]).sum::<f64>();
        let (orders, produced) = node.public_flows(good);
        let [paid, pending] = node.funded_household_orders(good);
        let other = (orders - need).max(node.funded_daily_orders(good) - paid - pending).max(0.);
        // Paid purchases have already left the shelf. A family's remainder
        // covers only its own future burns. Pending bids overlap those burns.
        let cumulative = |horizon: f64| {
            let net = classes.iter().zip(held).map(|(r, &q)| (horizon * r[0] - q).max(0.)).sum::<f64>();
            horizon * other + net.max(pending)
        };
        let first = cumulative(SPOT_DAYS);
        let end = days.min(7.).max(SPOT_DAYS);
        let later = cumulative(end) - first - (end - SPOT_DAYS) * produced;
        Some(first + later.max(0.))
    }

    fn susu_spare(&self,key:&str,good:&str)->f64 {
        let node=&self.macro_economy.local[key];
        let (orders,produced)=node.public_flows(good);
        let daily=orders.max(node.funded_daily_orders(good));
        let days=self.macro_economy.target_stock_days(good).unwrap_or(SPOT_DAYS);
        let lamps = if key == CENTER && good == "kerosene" { self.brandan_lamp_reserve(days) } else { None };
        let keep=lamps.unwrap_or_else(|| available_reserve(good,daily,produced,days).max(SPOT_DAYS*daily))
            .max(node.reserve_shelf(good));
        let committed=if good=="coal" {self.susu_fuel_room(key).0} else {0.};
        (node.goods[good].inventory-keep-committed).max(0.)
    }

    fn susu_inquiry(&self,good:&str,need:f64,bid:f64,supply:f64,covered:f64,cart:Option<Haul>)->Option<Inquiry> {
        let oil=good=="kerosene";
        let (from,to,a,b)=if oil {(SHORE,SG,CENTER,SG_CENTER)} else {(SG,SHORE,SG_CENTER,CENTER)};
        let (mass,_,liquidity)=self.macro_economy.freight_terms(good)?;
        let need=need.min(liquidity);
        if need<0.001 || supply<0.001 {return None;}
        let ask=self.macro_economy.local.get(a)?.goods[good].unit_price()+if oil {2.} else {0.};
        if bid<=ask || ask<=0. {return None;}
        let route=self.transport.susu_route(from,to,good)?;
        let indices=self.stock_indices();
        let endpoint=|key:&str,place:&str| {
            let unit=&self.macro_economy.local.get(key)?.unit;
            Some(Arc::new(Endpoint {budget_index:indices[key], station:self.transport.freight_station(place)?,
                pool:BackgroundPool {stock:key.into(),unit:unit.clone()}, place:place.into(),
                customs:self.customs_endpoint(unit,place)}))
        };
        let origin=endpoint(a,from)?;
        let destination=endpoint(b,to)?;
        let policy=self.trade_policy();
        let modes=policy.modes_for_good(&origin.pool.unit,&destination.pool.unit,
            Some(&[from.into(),to.into()]),good)?;
        if route.route.legs.iter().any(|l|!modes.contains(l.mode)) {return None;}
        let treaty_duties=policy.treaty_duty_schedule(&origin.customs,&destination.customs,false,Some(good)).map(Arc::new);
        let duty_bp=if treaty_duties.is_some(){None}else{destination.customs.uniform_rate(&origin.customs,false)};
        let offset=self.macro_economy.commodity_index(good)?*indices.len();
        let offer=Offer {baseline:need,fallback:None,steel_request:None,shift_supply:None,meal_ticks:None,
            raj_storage:false, weekly_limit:None, rail_gap:None,
            source:offset+indices[a],target:offset+indices[b],pair:0,aggregate:false,
            origin,destination,good:Arc::new(good.into()),mass,modes,ask,bid,margin:bid-ask,supply,need,
            duty_bp,treaty_duties,fare_floor:route.route.cost_units,minutes:0,route_units:mass.units_fitting(route.ceiling)};
        Some(Inquiry {offer,route,cart,fuel:!oil && cart.is_none(),covered,delivery:None})
    }

    fn susu_oil(&self,book:&InboundBook,pump:bool,boundary:Option<i64>)->Option<Inquiry> {
        let seller=self.macro_economy.local.get(CENTER)?;
        let buyer=self.macro_economy.local.get(SG_CENTER)?;
        let port=seller.susu.as_ref()?;
        let good="kerosene";
        let daily=buyer.funded_daily_orders(good);
        let covered=book.all.get(&(SG_CENTER.into(),good.into())).copied().unwrap_or_default();
        let spare=self.susu_spare(CENTER,good);
        let available=port.stock(good)+if pump && port.pending()==0. {spare.min(SHIFT_KG as f64/1000.)} else {0.};
        // Only the shelf can feed a new pump order. Tank oil has already
        // paid for the outward pipe and cannot return to the retail counter.
        if spare==0. && seller.goods[good].inventory<SPOT_DAYS*seller.funded_daily_orders(good)
            && !(self.economic_opening.industry_susu_tank() && port.stock(good)>=0.001) {return None;}
        let delivery=if self.economic_opening.industry_susu_delivery() {
            let route=self.transport.susu_route(SHORE,SG,good)?;
            Some(self.susu_delivery(&route, available>port.stock(good),boundary))
        } else {None};
        let need=delivery.map_or(SPOT_DAYS*daily-buyer.bulk_inventory(good)-covered,|d|d.estimate(covered));
        let mut order=self.susu_inquiry(good,need,buyer.goods[good].unit_price(),available,covered,None)?;
        order.delivery=delivery;
        Some(order)
    }

    pub(in crate::formal_bootstrap) fn settle_susu_shift(&mut self,minute:i64,input:&mut LocalInputs)->io::Result<()> {
        let mut order=None;
        if self.macro_economy.local.get(CENTER).and_then(|n|n.susu.as_ref())
            .is_some_and(|p|p.pending()==0. && p.bunker()>0.) && self.susu_spare(CENTER,"kerosene")>=0.001 {
            let book=self.inbound_book();
            // Preserve the existing combined-lot calculation if a separate
            // tank parcel cannot pay for itself or cannot sail with real fuel.
            let ready=if self.economic_opening.industry_susu_tank() {
                match self.susu_oil(&book,false,Some(minute)) {
                    Some(tank)=>tank.preview(self)?.is_some(),
                    None=>false,
                }
            } else {false};
            if let Some(o)=(!ready).then(||self.susu_oil(&book,true,Some(minute))).flatten() {
                if let Some(lot)=o.preview(self)? {
                    let qty=(lot.tonnes-self.macro_economy.local[CENTER].susu.as_ref().unwrap().stock("kerosene")).max(0.);
                    let hourly_milli=self.macro_economy.pm_wages(CENTER,"oil_refinery",10_000)("laborer",None).unwrap_or(0);
                    order=Some(PipeOrder {target_tonnes:lot.tonnes,free_shelf_tonnes:self.susu_spare(CENTER,"kerosene"),
                        shift_kg:SHIFT_KG,hourly_milli,free_centimes:self.macro_economy.trade_budget(&o.offer.origin.pool.unit,&self.ledger),
                        margin_centimes:(qty*2.).ceil() as i64});
                }
            }
        }
        self.macro_economy.susu_shift(minute,input,&mut self.ledger,order)
    }

    pub(super) fn susu_offers(&mut self,book:&InboundBook)->io::Result<Vec<Inquiry>> {
        let mut record=self.susu_opening_receipt(book);
        let rows=self.collect_susu_offers(book,record.as_mut())?;
        self.macro_economy.susu_inquiry=record.map(Box::new);
        Ok(rows)
    }

    fn collect_susu_offers(&self,book:&InboundBook,mut record:Option<&mut OilInquiry>)->io::Result<Vec<Inquiry>> {
        let mut rows=Vec::new();
        let (Some(node),Some(_))=(self.macro_economy.local.get(CENTER),self.macro_economy.local.get(SG_CENTER))
            else {return Ok(rows)};
        let Some(port)=node.susu.as_ref() else {return Ok(rows)};
        let mut coal=self.susu_fuel_room(CENTER).0-port.bunker();
        // Select one bunker requirement. The tank probe is unreserved and
        // only the later, fuel-backed tank offer can enter the auction.
        let mut tank_probe=None;
        if self.economic_opening.industry_susu_tank() && port.stock("kerosene")>=0.001 {
            if let Some(o)=self.susu_oil(book,false,None) {
                tank_probe=o.preview_stage(self,true,&mut "unknown",record.as_deref_mut())?;
                if let Some(terms)=record.as_deref_mut().and_then(|r|r.delivery.as_mut()) {
                    if tank_probe.is_some() {
                        terms.probe_ready=self.clock.snapshot().total_minutes;
                        terms.probe_due=terms.tank_due;
                        terms.probe_need_t=terms.tank_need_t;
                    } else {
                        terms.probe_room=None;
                    }
                }
            }
        }
        if let Some(lot)=tank_probe {
            coal+=lot.fuel_kg as f64/1000.;
            if let Some(r)=record.as_deref_mut() {
                r.probe_stage="quoted";
                r.probe=Some(lot);
            }
        } else if let Some(o)=self.susu_oil(book,true,None) {
            let mut stage="unknown";
            let probe=o.preview_stage(self,true,&mut stage,record.as_deref_mut())?;
            if let Some(lot)=&probe {coal+=lot.fuel_kg as f64/1000.;}
            if let Some(r)=record.as_deref_mut() {
                r.probe_stage=stage;
                r.probe=probe;
            }
        }
        if let Some(o)=self.susu_oil(book,false,None) {
            let mut stage="unknown";
            let offer=o.preview_stage(self,false,&mut stage,None)?;
            if offer.is_some() {rows.push(o);}
            if let Some(r)=record.as_deref_mut() {
                r.offer_stage=stage;
                r.offer=offer;
            }
        }
        let spare=self.susu_spare(SG_CENTER,"coal");
        if let Some(r)=record.as_deref_mut() {r.singapore_coal_spare_t=Some(spare);}
        // An affordable inquiry may still find no Singapore surplus, or
        // lose the sailing to a furnace order. Report its net need separately.
        let early=self.economic_opening.industry_susu_probe() && coal>0.;
        if !early && spare<0.001 {return Ok(rows);}
        for row in self.macro_economy.shipment_rows().filter(|r|r.commodity=="coal"
            && r.carriage.as_ref().is_some_and(|c|
                (!self.economic_opening.industry_susu_coal() || !c.returning && !c.held)
                && c.centers.as_ref().is_some_and(|p|p[1]==SHORE))
            && !port.furnace_ticket(&r.id)) {coal-=row.received_units();}
        if let Some(r)=record.as_deref_mut().filter(|_|early) {r.requested_bunker_t=Some(coal.max(0.));}
        if spare<0.001 {return Ok(rows);}
        let covered=book.all.get(&(CENTER.into(),"coal".into())).copied().unwrap_or_default();
        if !port.furnace_pending() {
            let shelf=node.goods["coal"].inventory+covered;
            let days=self.macro_economy.target_stock_days("coal").unwrap_or(SPOT_DAYS).min(7.);
            let curve=self.macro_economy.industrial_freight_curve(CENTER,"coal",0.,days,shelf,spare,&self.ledger);
            let rate=self.macro_economy.pm_wages(CENTER,"oil_refinery",10_000)("laborer",None).unwrap_or(0);
            if !curve.regular.is_empty() {
                if let Some(cart)=Haul::survey(&self.administrative_opening,rate) {
                    for (need,bid) in curve.regular {
                        if let Some(o)=self.susu_inquiry("coal",need,bid,spare,covered,Some(cart)) {
                            if o.preview(self)?.is_some() {rows.push(o);return Ok(rows);}
                        }
                    }
                }
            }
        }
        if let Some(r)=record.as_deref_mut().filter(|_|!early) {r.requested_bunker_t=Some(coal.max(0.));}
        if let Some(o)=self.susu_inquiry("coal",coal,node.goods["coal"].unit_price(),spare,0.,None) {
            if let Some(lot)=o.preview(self)? {
                if let Some(r)=record {r.bunker_offer=Some(lot);}
                rows.push(o);
            }
        }
        Ok(rows)
    }

    pub(super) fn susu_dispatch(&mut self,entry:Inquiry,book:&mut InboundBook,
        buyers:&mut [Option<DailyBuyer>])->io::Result<()> {
        let o=&entry.offer;
        let Some(buyer)=buyers[o.target].as_mut() else {return Ok(())};
        let key=(o.destination.pool.stock.clone(),o.good.as_ref().clone());
        let covered=book.all.get(&key).copied().unwrap_or_default();
        let need=if entry.fuel {o.need} else {o.need-(covered-entry.covered).max(0.)};
        if need<0.001 {
            if entry.delivery.is_some() {
                if let Some(t)=self.macro_economy.susu_inquiry.as_deref_mut().and_then(|r|r.delivery.as_mut()) {
                    t.dispatch_stage=Some("covered");
                }
            }
            return Ok(());
        }
        let supply=if o.good.as_str()=="coal" {self.susu_spare(SG_CENTER,"coal")} else {
            let Some(fresh)=self.susu_oil(book,false,None) else {return Ok(())};
            fresh.offer.supply
        };
        let mut stage="unknown";
        let supply=supply.min(o.supply);
        let lot=entry.price(self,buyer,need,supply,covered,false,&mut stage)?;
        if entry.delivery.is_some() {
            let room=entry.buyer_room(self,buyer,need,supply)?;
            if let Some(t)=self.macro_economy.susu_inquiry.as_deref_mut().and_then(|r|r.delivery.as_mut()) {
                t.dispatch_stage=Some(stage);
                t.dispatch_room=Some(room);
            }
        }
        let Some(lot)=lot else {return Ok(())};
        let dispatched=Passage::from_lot(&lot);
        let Lot {units,value,landed,plan,meeting}=lot;
        let duties=o.assess_duties(value);
        let premium=crate::formal_macro::marine_premium(self.transport.marine_cover_bp(plan.route()),value);
        if Ledger::import_quote_total(&duties)?!=landed-value-plan.fare_centimes()-premium {
            return Err(crate::formal_save::invalid("Susu customs terms changed"));
        }
        let now=self.clock.snapshot().total_minutes;
        let expected=units*saleable_at(self,&o.origin.pool.stock,&o.good,&plan,now);
        let near=plan.arrival_minute()<=self.spot_cutoff();
        let cargo=Cargo {origin:&o.origin.pool.unit,receiver:&o.destination.pool.unit,commodity:&o.good,units,
            centers:Some([o.origin.place.clone(),o.destination.place.clone()]),
            stock_markets:Some([o.origin.pool.stock.clone(),o.destination.pool.stock.clone()])};
        let ledger=self.finance.trade_ledger(&mut self.ledger)?;
        let fee=entry.cart.map_or(0,|c|c.fee(units));
        if fee>0 {
            if !buyer.cover_susu_cart(fee) {return Ok(());}
            match self.macro_economy.reserve_cart(ledger,fee) {
                Err(e) if e.kind()==io::ErrorKind::WouldBlock=>return Ok(()),
                result=>result?,
            }
        }
        if let Err(e)=self.macro_economy.dispatch_order(cargo,plan,SettlementMode::OpenMarket,value,
            &mut self.transport,ledger,now,Some(duties),Some(buyer)) {
            if fee>0 {MacroEconomy::undo_cart(ledger,fee)?;}
            return Err(e);
        }
        self.note_rail_dispatch(meeting);
        if let Some(cart)=entry.cart {self.macro_economy.commit_cart(cart,units);}
        if let Some(r)=self.macro_economy.susu_inquiry.as_deref_mut() {
            if entry.fuel {r.bunker_dispatch=dispatched;}
            else if o.good.as_str()=="kerosene" {r.dispatched=dispatched;}
        }
        if !entry.fuel {
            if near && entry.cart.is_none() {*book.soon.entry(key.clone()).or_default()+=expected;}
            *book.all.entry(key).or_default()+=expected;
        }
        Ok(())
    }
}
