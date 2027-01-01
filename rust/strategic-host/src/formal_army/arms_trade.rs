//! Foreign ordnance contracts purchase already available surplus at a producing
//! district. Ownership passes on payment; a booking, not a second factory output,
//! carries the lot until it reaches an actual station.
use super::*;
use crate::{formal_bootstrap::bilateral_rules::BilateralTradeRules,
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT, TRANSPORT_ACCOUNT},
    transport::{ModeSet, TransportMode, operations::Traffic}};
const LIMIT: usize=60;

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Consignment {
    buyer:String, seller:String, market:String, good:String, quantity:i64,
    principal:i64, risk_fare:i64, warehouse:String, impounded:bool, reviewed_day:Option<i64>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn arms_inbound(&self,owner:&str,good:&str)->i64 {
        self.armies.arms_contracts.values().filter(|c| c.buyer == owner && c.good == good)
            .fold(0i64, |total,c| total.saturating_add(c.quantity))
    }

    pub(in crate::formal_bootstrap) fn open_arms_contracts(&self,owner:&str)->usize {
        self.armies.arms_contracts.values().filter(|c| c.buyer == owner).count()
    }
    pub(in crate::formal_bootstrap) fn arms_reservation_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.armies.arms_contracts.keys().copied().chain(self.recovery_ids()).chain(self.scout_ids()).chain(self.medium_ids())
    }

    /// Cabinet order; the price ceiling covers goods, carriage and risk carriage together.
    pub fn order_foreign_arms(&mut self,buyer:&str,plant:&str,good:&str,quantity:i64,
        ceiling:i64,accept_restricted_carriage:bool)->io::Result<Option<u64>> {
        if !self.player_commands_government(buyer) {return Err(invalid("无权订立本项军需合同。"))}
        self.sign_foreign_arms(buyer,plant,good,quantity,ceiling,accept_restricted_carriage,&std::cell::OnceCell::new())
    }

    fn sign_foreign_arms(&mut self,buyer:&str,firm:&str,good:&str,quantity:i64,
        ceiling:i64,accept_restricted:bool, rules:&std::cell::OnceCell<BilateralTradeRules>)->io::Result<Option<u64>> {
        if !matches!(good,"small_arms"|"ammunition") || !(1..=MAX_AMOUNT).contains(&quantity)
            || ceiling<=0 || self.armies.arms_contracts.len()>=LIMIT {return Ok(None)}
        if self.org_registry.allocation.stopped(buyer,good) || self.arms_inbound(buyer,good)>0
            || (!self.org_registry.allocation.pending(buyer,good) && self.allocation_room(buyer)==0) {return Ok(None)}
        // The same four-week reserve and emergency establishment apply to
        // signed imports and domestic orders. Never resize an existing contract.
        if quantity>self.public_store_target(buyer,"",good).saturating_sub(self.public_stores(buyer,good)) {
            return Ok(None);
        }
        let Some(plant)=self.industrial_plants().map(|(p,_)|p).find(|p|p.firm()==firm
            && matches!(p.recipe.as_str(),"arms_factory"|"ammunition_factory")
            && p.outputs.get(good).is_some_and(|q| *q>0)) else{return Ok(None)};
        let Some(seller)=self.administration().get(plant.district_id).filter(|s|!s.contested)
            .and_then(|s|s.controlling_government_org_id.clone()) else{return Ok(None)};
        if seller==buyer || !self.diplomatic_actor(buyer) || !self.diplomatic_actor(&seller)
            || self.bilateral_relation(buyer,&seller).is_some_and(|r|r.conflict==Conflict::War) {return Ok(None)}
        let Ok(center)=self.credit_center(plant) else{return Ok(None)};
        let unit=plant.polity.clone();
        let Some(from)=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&unit))
            .and_then(|s|self.transport.network().routing_node(s)).map(str::to_owned) else{return Ok(None)};
        if self.administrative_opening.station_district(self.transport.network(),&from)!=Some(plant.district_id) {return Ok(None)}
        let Some(to)=self.depot_service_station(buyer).map(str::to_owned) else{return Ok(None)};
        if from==to {return Ok(None)}
        let Some(destination_unit)=self.market_unit_at(&to) else {return Ok(None)};
        let warehouse=self.stock_center(destination_unit,&to);
        if !self.macro_economy.local.contains_key(&warehouse) {return Ok(None)}
        let node=&self.macro_economy.local[&center];
        let Some(stock)=node.goods.get(good) else{return Ok(None)};
        let spare=((stock.inventory-node.reserve_shelf(good).max(node.funded_daily_orders(good))).max(0.)*1000.).floor() as i64;
        if spare<quantity {return Ok(None)}
        let Ok(spot)=self.local_market_quote(&unit,&center,good) else{return Ok(None)};
        let Ok(quote)=self.macro_economy.retail_quote(&unit,&center,good,quantity,spot.unit_centimes) else{return Ok(None)};
        let price=quote.unit_centimes;
        let principal=quote.amount_centimes;
        let market=self.macro_economy.markets()[&unit].id.clone();
        let policy=rules.get_or_init(||self.trade_policy());
        let ordinary=policy.modes_for_good(&from,&to,None,good);
        let restricted=ordinary.is_none();
        if restricted && (!accept_restricted || self.active_opponent(&seller).is_some() || self.active_opponent(buyer).is_none()) {return Ok(None)}
        // A restricted contract is an abstract maritime risk class, not permission to
        // cross a closed segment. All physical route checks still belong to Operations.
        let modes=ordinary.unwrap_or(ModeSet::only(TransportMode::Shipping).with(TransportMode::PortTransfer));
        let now=self.clock.snapshot().total_minutes;
        let slots=self.macro_economy.freight_mass(good)?.slots_milli(quantity)?;
        let Ok(plan)=self.transport.quote_service(&from,&to,modes,slots,now,Traffic::Trade) else{return Ok(None)};
        if restricted && !plan.route().legs.iter().any(|leg|leg.mode==TransportMode::Shipping) {return Ok(None)}
        let fare=plan.fare_centimes();
        // One additional passage charge is the signed restricted-carriage premium.
        let risk=if restricted {fare} else {0};
        let Some(full)=principal.checked_add(fare).and_then(|n|n.checked_add(risk)) else{return Ok(None)};
        let Some(payer)=self.ledger.default_account(buyer).filter(|p|p.available>=full && full<=ceiling && full<=MAX_AMOUNT)
            .map(|p|p.account_id.to_owned()) else{return Ok(None)};
        if fare<=0 || principal<=0 {return Ok(None)}
        self.ledger.ensure_market_seller(&market)?;
        let payee=Ledger::market_account_id(&market);
        if self.ledger.room_for_receipt(&payee).unwrap_or(0)<principal
            || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fare+risk {return Ok(None)}
        let Ok(booking)=self.transport.prepare_trade(plan) else{return Ok(None)};
        let id=booking.id();
        let reference=format!("transport:{id}");
        self.macro_economy.sell_existing_stock(&unit,&market,quote,price,|amount|
            self.ledger.batch_payment(&format!("arms-contract:{id}"),&[
                PaymentLeg{id:&format!("arms-price:{id}:{seller}:{good}:{quantity}"),from:&payer,to:&payee,amount,kind:"goods",reference:&reference},
                PaymentLeg{id:&format!("arms-carriage:{id}"),from:&payer,to:TRANSPORT_ACCOUNT,amount:fare+risk,
                    kind:"freight",reference:&reference}],now,&BTreeMap::new()))?;
        booking.commit();
        self.armies.arms_contracts.insert(id, Consignment{buyer:buyer.into(),seller,market,
            good:good.into(),quantity,principal,risk_fare:risk,warehouse,impounded:false,reviewed_day:None});
        Ok(Some(id))
    }

    // Called from the existing 28-way cabinet review; at most one contract per
    // review and one outstanding purchase per good/government.
    pub(in crate::formal_bootstrap) fn review_foreign_arms(&mut self,owner:&str)->io::Result<()> {
        if self.active_opponent(owner).is_none() || self.armies.arms_contracts.len()>=LIMIT {return Ok(())}
        let budget=self.discretionary_cash(owner)/7;
        if budget<=0 {return Ok(())}
        let rules=std::cell::OnceCell::new();
        let mut goods=["small_arms","ammunition"];
        let book=&self.org_registry.allocation;
        goods.sort_by_key(|g|(book.priority(owner,g),!book.pending(owner,g),book.last_served(owner,g)));
        for good in goods {
            if self.org_registry.allocation.stopped(owner,good) {continue}
            if self.armies.arms_contracts.values().any(|c|c.buyer==owner&&c.good==good) {continue}
            let deficit=self.armies.units.values().filter(|a|a.government==owner && a.strength>0
                && self.army_supplied_by_home(a)).fold(0i64,|sum,a|{
                let q=|v:&BTreeMap<String,i64>|v.get(good).copied().unwrap_or(0);
                sum.saturating_add((q(&a.ordnance.last_demand_milli)-q(&a.ordnance.last_bought_milli)
                    -q(&a.ordnance.last_allocated_milli)-q(&a.ordnance.last_delayed_milli)).max(0))
            });
            let deficit=self.org_registry.allocation.target(owner,good).limit(deficit)
                .min(self.public_store_target(owner,"",good))
                .saturating_sub(self.public_stores(owner,good));
            if deficit<=0 {continue}
            let firms=self.industrial_plants().filter_map(|(p,_)| p.outputs.get(good)
                .filter(|q|**q>0).map(|&q|(p.firm(),q.min(deficit)))).collect::<Vec<_>>();
            for (firm,q) in firms {
                if self.sign_foreign_arms(owner,&firm,good,q,budget,true,&rules)?.is_some(){return Ok(())}
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn hold_restricted_arms(&mut self,policy:&BilateralTradeRules)->io::Result<()> {
        for (&id,c) in &self.armies.arms_contracts {
            let Some(p)=self.transport.plan(id) else{return Err(invalid("军需运单缺失。"))};
            if c.risk_fare==0 && policy.modes_for_good(p.naval_origin(),&p.route().to,None,&c.good).is_none()
                { self.transport.stop(id)?; }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_foreign_arms(&mut self)->io::Result<()> {
        self.settle_recovery()?;
        self.settle_scouts()?;
        self.settle_medium()?;
        let ready=self.armies.arms_contracts.keys().copied().filter_map(|id|
            self.transport.completed(id).map(|s|(id,s.to_owned(),true)).or_else(||
                self.transport.held(id).map(|s|(id,s.to_owned(),false)))).collect::<Vec<_>>();
        let rules=std::cell::OnceCell::new();
        let day=self.clock.current_day();
        for (id,station,arrived) in ready {
            let c=&self.armies.arms_contracts[&id];
            let (buyer,seller,good,qty)=(c.buyer.clone(),c.seller.clone(),c.good.clone(),c.quantity);
            let casualty=self.transport.merchant_casualty_debit(id);
            if c.impounded && casualty.is_none()
                && (id%7!=day.rem_euclid(7) as u64 || c.reviewed_day==Some(day)) {continue}
            let plan=self.transport.plan(id).ok_or_else(||invalid("军需运单缺失。"))?;
            let barred=rules.get_or_init(||self.trade_policy()).modes_for_good(plan.naval_origin(),&plan.route().to,None,&good).is_none();
            let blockade=self.transport.held_leg(id).is_some_and(|leg|self.transport.naval_route_blocked(id,&leg.segment_id));
            let suspended=(barred && (c.risk_fare==0 || c.impounded)) || blockade;
            if casualty.is_none() && suspended {
                let first=!c.impounded;
                let held=self.armies.arms_contracts.get_mut(&id).unwrap();
                held.impounded=true;
                held.reviewed_day=Some(day);
                if first {
                    self.report_arms_detention(id,&station,&buyer,&seller,self.clock.snapshot().total_minutes);
                }
                continue;
            }
            let d=self.administrative_opening.station_district(self.transport.network(),&station);
            let national=good=="small_arms" && arrived && self.depot_service_station(&buyer)==Some(station.as_str());
            if casualty.is_none() {
                if national {
                    let held=self.military_depot(&buyer).and_then(|s|s.get(&good)).copied().unwrap_or(0);
                    if held>MAX_AMOUNT-qty {continue}
                } else if !d.is_some_and(|district|self.room_for_foreign_arms(&buyer,district,&good,qty)) {continue}
            }
            let minute=self.clock.snapshot().total_minutes;
            let unused=self.transport.unused_fare(id).unwrap_or(0);
            if unused>0 {
                let account=format!("account:treasury:{buyer}");
                if self.ledger.room_for_receipt(&account).unwrap_or(0)<unused {continue}
                self.ledger.transfer(&format!("arms-refund:{id}"),TRANSPORT_ACCOUNT,&account,unused,minute,
                    "transport_refund",&format!("transport:{id}"))?;
            }
            if let Some((edge,n))=casualty {
                let fare=self.ledger.payment(&format!("arms-carriage:{id}")).map_or(0,|p|p.amount);
                self.org_registry.allocation.arms_lost(&buyer,&good,qty,c.principal.saturating_add(fare)-unused);
                self.macro_economy.record_arsenal_cargo_loss(&c.warehouse,&good,qty,c.principal);
                self.transport.apply_merchant_casualty(edge,n);
            } else if national {
                *self.armies.depots.entry(buyer.clone()).or_default().entry(good.clone()).or_default()+=qty;
            } else { self.unload_foreign_arms(&buyer,d.expect("validated physical terminal"),&good,qty); }
            if arrived {self.transport.earn_line_fare(id,&self.armies.arms_contracts[&id].market);}
            self.transport.finish(id);
            self.armies.arms_contracts.remove(&id);
            if casualty.is_none() {
                let gap=self.public_store_target(&buyer,"",&good).saturating_sub(self.public_stores(&buyer,&good)).max(0);
                self.org_registry.allocation.observe(&buyer,&good,day,gap.saturating_add(qty),qty,"千分单位");
            }
        }
        Ok(())
    }

    pub(super) fn validate_arms_contracts(&self)->io::Result<()> {
        if self.armies.arms_contracts.len()>LIMIT {return Err(invalid("军需运单超限。"))}
        for (&id,c) in &self.armies.arms_contracts {
            let bad=||invalid("军需运单与库存或实付款不符。");
            let p=self.transport.plan(id).ok_or_else(bad)?;
            let payer=format!("account:treasury:{}",c.buyer);
            let reference=format!("transport:{id}");
            let cost=p.fare_centimes().checked_add(c.risk_fare).ok_or_else(bad)?;
            if c.reviewed_day.is_some_and(|d| !c.impounded || !(0..=self.clock.current_day()).contains(&d)) || id==0 || !self.macro_economy.local.contains_key(&c.warehouse) || c.impounded && self.transport.held(id).is_none() && self.transport.completed(id).is_none() || c.buyer==c.seller || !self.diplomatic_actor(&c.buyer) || !self.diplomatic_actor(&c.seller)
                || !matches!(c.good.as_str(),"small_arms"|"ammunition") || !(1..=MAX_AMOUNT).contains(&c.quantity)
                || !(1..=MAX_AMOUNT).contains(&c.principal) || c.risk_fare!=0 && c.risk_fare!=p.fare_centimes()
                || self.transport.traffic(id)!=Some(Traffic::Trade)
                || self.macro_economy.freight_mass(&c.good)?.slots_milli(c.quantity)?!=p.load_units()
                || !self.ledger.has_payment(&format!("arms-price:{id}:{}:{}:{}",c.seller,c.good,c.quantity),&payer,&Ledger::market_account_id(&c.market),c.principal,"goods",&reference)
                || !self.ledger.has_payment(&format!("arms-carriage:{id}"),&payer,TRANSPORT_ACCOUNT,cost,"freight",&reference)
            {return Err(bad())}
        }
        Ok(())
    }
}
