//! One handover at a paid, interrupted sea-to-rail consignment. The onward
//! dispatch is another transport reservation on the same physical lot.
use super::*;
use crate::transport::TransportMode::{PortTransfer,Rail,Shipping};
const TOPIC:&str="intermodal_bills";
const TERM:i64=28;

#[derive(Default,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bills {
    marked:BTreeSet<u64>,
    rows:BTreeMap<u64,Bill>,
    first:BTreeMap<String,u64>,
    recent:BTreeMap<String,u64>,
    latest:BTreeMap<String,u64>,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Bill {
    day:i64, cargo:String, ship:String, station:String, place:String,
    sea:String, pier:String, blocked:String, landed:i64,
    permits:BTreeMap<String,(String,i64)>, onward:Option<Endorsement>,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Endorsement {
    day:i64, ticket:u64, route:Vec<String>, quantity:i64, limit:i64,
    unloaded:Option<(i64,i64)>,
    // Each of the three principals signs directly or acts through its office.
    approvals:[(String,Option<i64>);3],
}

impl Bill {
    fn parties(&self)->[&str;3] {[&self.ship,&self.station,&self.cargo]}
    fn carrier(&self,o:&str)->bool {o==self.ship || o==self.station}
}

impl Bills {
    pub(super) fn empty(&self)->bool {self.marked.is_empty() && self.rows.is_empty()}
    pub(super) fn pins(&self)->BTreeSet<u64> {
        self.first.values().chain(self.recent.values()).chain(self.latest.values()).copied().collect()
    }
    pub(super) fn retain(&mut self,lots:&BTreeMap<u64,FreightLot>) {
        self.rows.retain(|id,_|lots.contains_key(id));
    }
    pub(super) fn forwarded(&self,id:u64,lot:&FreightLot)->bool {
        lot.dispatches.len()==2 && self.rows.get(&id).and_then(|b|b.onward.as_ref())
            .is_some_and(|e|e.ticket==lot.dispatches[1].reservation_id)
    }
}

impl InitialWorld {
    fn through_contract(&self,lot:&FreightLot)->bool {
        lot.arbitrage.as_ref().is_some_and(|a|a.standing_route.is_none() && a.duties.is_some() && a.fills.is_empty())
            && lot.spot_contract(&self.ledger) && lot.equipment.is_none() && lot.consignee_army.is_none()
    }

    pub(super) fn mark_through_cargo(&mut self,id:u64) {
        let lot=&self.freight.lots[&id];
        let [first]=lot.dispatches.as_slice() else {return};
        if self.clock.current_date().year<1931 || first.carrier_account_id.is_none() || !self.through_contract(lot) {return;}
        if self.transport.plan(first.reservation_id).is_some_and(|p|!p.pooled_steam() && p.quoted_bunker_fare().is_some()
            && self.ledger.payment_minute(&marine_propulsion::FuelInvoice::id(first.reservation_id,0)).is_some()
            && p.route().legs.iter().any(|l|l.mode==Rail)) {self.freight.bills.marked.insert(id);}
    }

    fn transfer_offer(&self,lot:&FreightLot)->Option<Bill> {
        let [first]=lot.dispatches.as_slice() else {return None};
        let FreightState::Interrupted{place}=&lot.state else {return None};
        if lot.quantity_milli<=0 || first.refund_centimes<=0 || first.refund_centimes>=first.fare_centimes
            || !self.transport.has_sailed(first.reservation_id) {return None;}
        let plan=self.transport.plan(first.reservation_id)?;
        let held=self.transport.held_leg(first.reservation_id)?;
        if held.mode!=Rail || held.from!=*place {return None;}
        let legs=&plan.route().legs;
        let i=legs.iter().position(|l|std::ptr::eq(l,held))?;
        let pier=legs.get(i.checked_sub(1)?)?;
        let sea=legs.get(i.checked_sub(2)?)?;
        if pier.mode!=PortTransfer || sea.mode!=Shipping || pier.to!=*place || pier.from!=sea.to
            || self.transport.bunker_shore(&pier.from)!=Some(place.as_str())
            || [sea,pier,held].iter().any(|l|l.prototype_only) {return None;}
        let carrier=first.carrier_account_id.as_deref()?;
        let ship=self.funded_site_base(self.ledger.registered_account_owner(carrier)?)?;
        let cargo=self.work_opening.organization(&lot.owner)?;
        if ship.account()!=carrier || ship.organization()==cargo
            || self.ledger.payment_party(&marine_propulsion::FuelInvoice::id(first.reservation_id,0),true)!=Some(ship.firm().as_str()) {return None;}
        let station=self.organizations().find(|o|o.id!=cargo && o.id!=ship.organization()
            && o.is_merchant() && self.transport.network().routing_node(&o.place)==Some(place.as_str())
            && self.consignment_party(o).is_some_and(|a|a.account!=carrier))?;
        Some(Bill{day:self.clock.current_day(),cargo:cargo.into(),ship:ship.organization(),station:station.id.clone(),
            place:place.clone(),sea:sea.segment_id.clone(),pier:pier.segment_id.clone(),blocked:held.segment_id.clone(),
            landed:lot.quantity_milli,permits:BTreeMap::new(),onward:None})
    }

    pub(super) fn offer_through_cargo(&mut self,id:u64) {
        let lot=&self.freight.lots[&id];
        if self.freight.bills.forwarded(id,lot) {
            let second=&lot.dispatches[1];
            if lot.quantity_milli>0 && second.landed.as_ref()==Some(&second.to) {
                let Some(at)=self.ledger.payment_minute(&format!("transport:carrier:{}",second.reservation_id)) else {return};
                let book=&mut self.freight.bills;
                let bill=book.rows.get_mut(&id).unwrap();
                bill.onward.as_mut().unwrap().unloaded=Some((at/MINUTES_PER_DAY,lot.quantity_milli));
                for owner in bill.parties() {book.latest.insert(owner.into(),id);}
            }
            return;
        }
        if !self.freight.bills.marked.remove(&id) {return;}
        let Some(b)=self.transfer_offer(&self.freight.lots[&id]) else {return};
        let book=&mut self.freight.bills;
        for owner in [&b.ship,&b.station] {
            book.first.entry(owner.clone()).or_insert(id);
            book.recent.insert(owner.clone(),id);
        }
        book.rows.insert(id,b);
    }

    fn live_handover(&self,b:&Bill)->bool {
        let Some(org)=self.organization(&b.station) else {return false};
        let Some(ship)=self.organization(&b.ship).and_then(|o|o.firm.as_deref()).and_then(|f|self.funded_site_base(f)) else {return false};
        self.transport.network().routing_node(&org.place)==Some(b.place.as_str())
            && self.consignment_party(org).is_some() && self.transport.has_cargo_service(&org.place)
            && self.maintenance_principal(ship)==Some((b.ship.clone(),ship.firm()))
            && !self.org_registry.allocation.stopped(&b.ship,"production")
    }

    pub(in crate::formal_bootstrap) fn intermodal_site(&self,owner:&str)->bool {
        let book=&self.freight.bills;
        [book.recent.get(owner),book.first.get(owner)].into_iter().flatten().any(|id|{
            let Some(b)=book.rows.get(id) else {return false};
            let first=&self.freight.lots[id].dispatches[0];
            self.live_handover(b) && !self.ledger.disputed(&format!("transport:fare:{}",first.reservation_id))
                && !self.ledger.disputed(&format!("transport:refund:{}",first.reservation_id))
        })
    }

    pub(in crate::formal_bootstrap) fn intermodal_record(&self,owner:&str,day:i64)->bool {
        let book=&self.freight.bills;
        book.first.get(owner).and_then(|id|book.rows.get(id)).is_some_and(|b|b.carrier(owner) && b.day<=day)
    }
}

impl InitialWorld {
    fn handover_authority(&self,b:&Bill,owner:&str)->Option<(String,Option<i64>)> {
        let today=self.clock.current_day();
        if self.player_directs(owner) {
            let (actor,date)=b.permits.get(owner)?;
            return (actor==&self.player && *date>=b.day && (0..=TERM).contains(&(today-*date)))
                .then(||(actor.clone(),Some(*date)));
        }
        if owner==b.ship {return Some((owner.into(),None));}
        let operator=self.merchant_operator(self.organization(owner)?)?;
        (operator!=self.player).then(||(operator.into(),None))
    }

    pub(super) fn signed_through_cargo(&self,id:u64)->bool {
        self.freight.bills.rows.get(&id).is_some_and(|b|b.onward.is_none()
            && b.permits.contains_key(&b.cargo) && self.handover_authority(b,&b.cargo).is_some())
    }

    pub(super) fn resume_through_cargo(&mut self,id:u64,policy:&TradePolicy)->io::Result<bool> {
        let Some(b)=self.freight.bills.rows.get(&id).filter(|b|b.onward.is_none()) else {return Ok(false)};
        let lot=&self.freight.lots[&id];
        let [first]=lot.dispatches.as_slice() else {return Ok(false)};
        let day=self.clock.current_day();
        if !matches!(&lot.state,FreightState::Interrupted{place} if place==&b.place)
            || !self.through_contract(lot) || !self.live_handover(b) || !(1..=b.landed).contains(&lot.quantity_milli)
            || lot.quantity_milli!=lot.purchase_quantity()-first.lost_milli
            || self.work_opening.organization(lot.owner())!=Some(b.cargo.as_str())
            || ![&b.ship,&b.station].iter().all(|o|self.technology_known_by(o,TOPIC,day))
            || ["fare","refund"].iter().any(|k|self.ledger.disputed(&format!("transport:{k}:{}",first.reservation_id)))
            || self.ledger.disputed(&format!("purchase:{}",lot.purchase_reference())) {return Ok(false);}
        let [Some(a),Some(c),Some(o)]=b.parties().map(|owner|self.handover_authority(b,owner)) else {return Ok(false)};
        let Some(agent)=self.organization(&b.station).and_then(|org|self.consignment_party(org)) else {return Ok(false)};
        let Some(wallet)=self.ledger.default_account(lot.owner()) else {return Ok(false)};
        let free=wallet.available-self.ledger.dividend_guard(wallet.account_id,lot.owner());
        let limit=lot.freight_room().min(first.refund_centimes).min(free);
        let place=b.place.clone();
        let to=first.to.clone();
        if limit<=0 || self.org_registry.allocation.stopped(&b.cargo,&format!("trade:{}",lot.good))
            || self.freight_trade_modes(lot,&place,&to,policy).is_none_or(|m|!m.contains(Rail)) {return Ok(false);}
        let now=self.clock.snapshot().total_minutes;
        let quantity=((lot.purchase_quantity() as f64*self.named_cargo_yield(lot,now)).floor() as i64).min(lot.quantity_milli);
        if quantity<=0 {return Ok(false);}
        let units=self.macro_economy.freight_mass(&lot.good)?.slots_milli(quantity)?;
        let Ok(plan)=self.transport.quote_service_from_origin(&place,&to,&lot.origin,ModeSet::only(Rail),
            units,now,Traffic::PlayerFreight) else {return Ok(false)};
        let fare=plan.fare_centimes();
        if !(1..=limit).contains(&fare) || plan.route().legs.is_empty()
            || plan.route().legs.iter().any(|l|l.mode!=Rail || l.prototype_only)
            || self.ledger.room_for_receipt(&agent.account).unwrap_or(0)<fare {return Ok(false);}
        let local=self.lot_sale_quote(lot,policy).ok().map_or(0,|q|q.1);
        let deliverable=((lot.purchase_quantity() as f64*self.named_cargo_yield(lot,plan.arrival_minute())).floor()
            as i64).min(quantity);
        if deliverable<=0 {return Ok(false);}
        let Some(unit)=self.market_unit_at(&to) else {return Ok(false)};
        let center=self.stock_center(unit,&to);
        let Ok(bid)=self.freight_bid_at(unit,&center,&lot.good,deliverable) else {return Ok(false)};
        if bid.amount_centimes>self.spot_cash(unit) || bid.amount_centimes.saturating_sub(fare)<=local {return Ok(false);}
        let route=plan.route().legs.iter().map(|l|l.segment_id.clone()).collect();
        let ticket=match self.dispatch_authorized_lot(id,plan.with_carrier_account(agent.account),&place,units) {
            Ok(ticket)=>ticket,
            Err(err) if matches!(err.kind(),io::ErrorKind::InvalidInput|io::ErrorKind::InvalidData)=>return Ok(false),
            Err(err)=>return Err(err),
        };
        // The first leg carries the quay loss only once the onward reservation succeeds.
        let lot=self.freight.lots.get_mut(&id).unwrap();
        lot.dispatches[0].lost_milli+=lot.quantity_milli-quantity;
        lot.quantity_milli=quantity;
        let b=self.freight.bills.rows.get_mut(&id).unwrap();
        b.onward=Some(Endorsement{day,ticket,route,quantity,limit,unloaded:None,approvals:[a,c,o]});
        Ok(true)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn intermodal_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        if !self.player_directs(owner) {return rows;}
        let now=self.clock.current_day();
        for (&id,b) in self.freight.bills.rows.iter().rev().filter(|(_,b)|b.parties().contains(&owner)) {
            let lot=&self.freight.lots[&id];
            let first=&lot.dispatches[0];
            let money=self.organization_currency(owner);
            let name=|o:&str|self.organization_display_name(o,false);
            rows.push((String::new(),format!("联运票 {id} · {} → {} · {}接{} · {}到站{}千分单位 · 原程退{}",
                b.place,first.to,name(&b.station),name(&b.ship),lot.good,b.landed,money.amount(first.refund_centimes))));
            if let Some(e)=&b.onward {
                let second=&lot.dispatches[1];
                let status=match second.landed.as_deref() {
                    Some(place) if place==first.to=>format!("已到{} · 卸下{}千分单位 · 运费结清{}",place,
                        e.unloaded.map_or(0,|(_,q)|q),money.amount(second.fare_centimes)),
                    Some(place)=>format!("停在{place} · 续程退{}",money.amount(second.refund_centimes)),
                    None=>format!("铁路在途 · 已付{}",money.amount(second.fare_centimes)),
                };
                rows.push((String::new(),format!("第{}日 · 滞港损耗{} · 接运{}千分单位 · {status}",e.day,b.landed-e.quantity,e.quantity)));
                if let FreightState::Sold{destination,revenue_centimes,..}=&lot.state {
                    let sale=if owner==b.cargo {money.amount(*revenue_centimes)} else {String::new()};
                    rows.push((String::new(),format!("已在{destination}交割{sale}")));
                }
            } else if matches!(lot.state,FreightState::Interrupted{..}) && lot.dispatches.len()==1 && lot.quantity_milli>0 {
                if let Some((_,day))=b.permits.get(owner).filter(|(_,d)|now-*d<=TERM) {
                    rows.push((format!("cancel:{id}:{day}"),format!("撤回票{id}签认 · 第{}日到期",day+TERM)));
                } else if (!b.carrier(owner) || self.technology_known_by(owner,TOPIC,now)) && self.live_handover(b) {
                    let action=if owner==b.cargo {"授权用实退运费续运，抵达后自行出售"}
                        else if owner==b.ship {"签出原票，原程不收送达款"} else {"签收铁路段，实送后收运费"};
                    rows.push((format!("accept:{id}:{now}"),format!("{action} · 仅此票 · 28日有效")));
                }
            } else {
                rows.push((String::new(),"原批已结清、已另行发运或已失效".into()));
            }
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_intermodal(&mut self,owner:&str,key:&str)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        if key.is_empty() || !self.intermodal_choices(owner).iter().any(|(k,_)|k==key) {return Err(invalid("联运签认条件已变"));}
        let id=key.split(':').nth(1).and_then(|v|v.parse::<u64>().ok()).ok_or_else(||invalid("联运票号无效"))?;
        let b=self.freight.bills.rows.get_mut(&id).unwrap();
        if key.starts_with("cancel:") {b.permits.remove(owner);}
        else {b.permits.insert(owner.into(),(self.player.clone(),self.clock.current_day()));}
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn intermodal_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOPIC) {return;}
        let book=&self.freight.bills;
        let Some(&id)=book.latest.get(owner) else {return};
        let b=&book.rows[&id];
        if !b.carrier(owner) {return;}
        let e=b.onward.as_ref().unwrap();
        let Some((day,quantity))=e.unloaded else {return};
        if self.ledger.disputed(&format!("transport:carrier:{}",e.ticket)) {return;}
        out.installed(TOPIC,day,&b.place,format!("联运票{id}实交铁路段"));
        out.used(TOPIC,day,&self.freight.lots[&id].dispatches[1].to,quantity,"千分单位卸货");
    }

    pub(in crate::formal_bootstrap) fn validate_intermodal(&self)->io::Result<()> {
        let now=self.clock.current_day();
        let net=self.transport.network();
        let book=&self.freight.bills;
        let bad=||invalid("联运票的原运单、退费、实到站点或续运授权不符");
        for id in &book.marked {
            let lot=self.freight.lots.get(id).ok_or_else(bad)?;
            if book.rows.contains_key(id) || !self.through_contract(lot) || lot.dispatches.len()!=1
                || !matches!(lot.state,FreightState::InTransit{..})
                || self.ledger.payment_minute(&marine_propulsion::FuelInvoice::id(lot.dispatches[0].reservation_id,0)).is_none()
                || self.transport.plan(lot.dispatches[0].reservation_id).is_none_or(|p|p.pooled_steam() || p.quoted_bunker_fare().is_none()
                    || !p.route().legs.iter().any(|l|l.mode==Rail)) {return Err(bad());}
        }
        if book.first.iter().chain(&book.recent).any(|(o,id)|book.rows.get(id).is_none_or(|b|!b.carrier(o)))
            || book.latest.iter().any(|(o,id)|book.rows.get(id).is_none_or(|b|!b.parties().contains(&o.as_str())
                || b.onward.as_ref().is_none_or(|e|e.unloaded.is_none()))) {
            return Err(bad());
        }
        for (&id,b) in &book.rows {
            let lot=self.freight.lots.get(&id).ok_or_else(bad)?;
            let first=lot.dispatches.first().ok_or_else(bad)?;
            let ship=self.organization(&b.ship).and_then(|o|o.firm.as_deref()).and_then(|f|self.funded_site_base(f)).ok_or_else(bad)?;
            let station=self.organization(&b.station).filter(|o|o.is_merchant()).ok_or_else(bad)?;
            let rail=station.firm.as_deref().and_then(|f|self.ledger.default_account(f)).ok_or_else(bad)?;
            let sea=net.segment(&b.sea).ok_or_else(bad)?;
            let pier=net.segment(&b.pier).ok_or_else(bad)?;
            let blocked=net.segment(&b.blocked).ok_or_else(bad)?;
            let refund=format!("transport:refund:{}",first.reservation_id);
            if !self.through_contract(lot) || !(0..=now).contains(&b.day) || crate::calendar::date_at_day(b.day).0<1931
                || self.work_opening.organization(lot.owner())!=Some(b.cargo.as_str())
                || b.ship==b.station || b.station==b.cargo || b.cargo==b.ship
                || ship.organization()!=b.ship || first.carrier_account_id.as_deref()!=Some(ship.account().as_str())
                || self.ledger.payment_party(&marine_propulsion::FuelInvoice::id(first.reservation_id,0),true)!=Some(ship.firm().as_str())
                || first.landed.as_ref()!=Some(&b.place) || first.refund_centimes<=0 || first.refund_centimes>=first.fare_centimes
                || self.ledger.payment_minute(&refund).is_none_or(|m|m/MINUTES_PER_DAY!=b.day)
                || !(1..=lot.purchase_quantity()).contains(&b.landed)
                || sea.mode!=Shipping || pier.mode!=PortTransfer || blocked.mode!=Rail
                || pier.from!=b.place || sea.to!=pier.to && !(sea.bidirectional && sea.from==pier.to)
                || blocked.from!=b.place && !(blocked.bidirectional && blocked.to==b.place)
                || net.routing_node(&station.place)!=Some(b.place.as_str())
                || [&b.ship,&b.station].iter().any(|o|book.first.get(*o).and_then(|j|book.rows.get(j)).is_none_or(|v|v.day>b.day))
                || b.permits.iter().any(|(o,(actor,t))|actor.is_empty() || !b.parties().contains(&o.as_str()) || !(b.day..=now).contains(t)
                    || b.carrier(o) && !self.technology_known_by(o,TOPIC,*t)) {return Err(bad());}
            let Some(e)=&b.onward else {continue};
            let leg=lot.dispatches.get(1).ok_or_else(bad)?;
            if !(b.day..=now).contains(&e.day) || !(1..=b.landed).contains(&e.quantity) || e.quantity!=lot.purchase_quantity()-first.lost_milli
                || leg.reservation_id!=e.ticket || leg.from!=b.place || leg.to!=first.to || e.route.is_empty()
                || leg.carrier_account_id.as_deref()!=Some(rail.account_id) || !(leg.fare_centimes..=first.refund_centimes).contains(&e.limit)
                || self.ledger.payment_minute(&format!("transport:fare:{}",e.ticket)).is_none_or(|m|m/MINUTES_PER_DAY!=e.day)
                || b.parties().into_iter().zip(&e.approvals).any(|(o,(actor,permit))|
                    actor.is_empty() || b.carrier(o) && !self.technology_known_by(o,TOPIC,e.day)
                    || permit.is_some_and(|t|b.permits.get(o).is_none_or(|(signer,d)|signer!=actor || *d!=t)
                        || !(0..=TERM).contains(&(e.day-t))))
                {return Err(bad());}
            if let Some((day,quantity))=e.unloaded {
                if leg.landed.as_ref()!=Some(&leg.to) || !(e.day..=now).contains(&day) || !(1..=e.quantity).contains(&quantity)
                    || quantity!=e.quantity-leg.lost_milli && !(lot.quantity_milli==0 && lot.dispatches.len()==2)
                    || self.ledger.payment_minute(&format!("transport:carrier:{}",e.ticket)).is_none_or(|m|m/MINUTES_PER_DAY!=day)
                    {return Err(bad());}
            } else if leg.landed.as_ref()==Some(&leg.to) && e.quantity>leg.lost_milli {return Err(bad());}
            let mut from=b.place.as_str();
            for segment in &e.route {
                let edge=net.segment(segment).filter(|s|s.mode==Rail && !s.prototype_only).ok_or_else(bad)?;
                from=if edge.from==from {&edge.to} else if edge.bidirectional && edge.to==from {&edge.from} else {return Err(bad())};
            }
            if from!=first.to {return Err(bad());}
        }
        self.validate_handover_origins()
    }
}
