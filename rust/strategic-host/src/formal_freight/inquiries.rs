//! Prepaid two-way commercial inquiry. The clerk can only act on a
//! publication which has reached the shop, never the remote order book.
use super::*;
use super::super::{MAX_AMOUNT,MINUTES_PER_DAY as DAY};
use serde::{Deserialize,Serialize};

#[derive(Default,Serialize,Deserialize)]
#[serde(transparent)]
pub(in crate::formal_bootstrap::freight) struct Desk(BTreeMap<String,Inquiry>);
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Inquiry{
    request:ShipmentRequest,actor:String,account:String,origin:String,manual:bool,
    offices:[String;2],sent:i64,delay:i64,cap:i64,closed:Option<Reply>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply{at:i64,observed:Option<i64>,lot:Option<u64>}

impl Inquiry{
    // One centime per started half-hour in each direction (game tariff).
    fn fee(&self)->i64{(self.delay+29)/30}
    fn due(&self)->i64{self.sent+2*self.delay}
    fn key(&self)->String{
        let r=&self.request;
        format!("{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",r.organization,self.origin,r.destination,r.good,
            r.quantity_milli,self.actor,self.manual,self.delay,self.cap,self.offices[0],self.offices[1])
    }
    fn batch(&self)->String{format!("shop-wire:{}:{}",self.sent,self.key())}
    fn ids(&self)->[String;2]{[0,1].map(|i|format!("{}:{i}",self.batch()))}
}
impl Desk{
    pub(in crate::formal_bootstrap::freight) fn empty(&self)->bool{self.0.is_empty()}
    pub(in crate::formal_bootstrap::freight) fn pins(&self)->impl Iterator<Item=u64>+'_{
        self.0.values().filter_map(|p|p.closed.as_ref()?.lot)
    }
    pub(in crate::formal_bootstrap::freight) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.0.values().flat_map(Inquiry::ids)
    }
}
impl InitialWorld{
    fn inquiry_window(&self,from:&str,to:&str)->Option<(i64,i64)>{
        self.active_wire_window((self.market_unit_at(from)?,self.place_coordinates(from)?),
            (self.market_unit_at(to)?,self.place_coordinates(to)?))
    }
    fn wire_office(&self,place:&str)->Option<String>{
        let d=self.administrative_opening.station_district(self.transport.network(),place)?;
        if self.administration().get(d)?.contested{return None}
        let gov=OrgId::new(self.fiscal_district_owner(d)?).ok()?;
        let office=Ledger::org_account_id(&gov,true);
        (self.ledger.org_account(&gov)?.account_id==office).then_some(office)
    }
    pub(in crate::formal_bootstrap) fn merchant_wire_site(&self,id:&str)->bool{
        let Some(o)=self.organization(id).filter(|o|o.is_merchant()) else{return false};
        let Some(center)=self.market_center_at(&o.place) else{return false};
        self.merchant_operator(o).is_some_and(|p|p!=id) && o.firm.is_some()
            && self.macro_economy.local.get(&center).is_some_and(|m|o.goods.iter().any(|g|
                m.goods.contains_key(g) && self.macro_economy.freight_terms(g).is_some()))
            && self.wire_hubs().any(|to|self.inquiry_window(&o.place,to).is_some()
                && self.transport.network().routing_node(to)==Some(to))
    }
    fn wire_cash(&self,id:&str,actor:&str,manual:bool,good:&str)->Option<(String,i64)>{
        let o=self.organization(id)?;
        let terms=o.terms?;
        let key=format!("trade:{good}");
        if self.merchant_operator(o)?!=actor || actor==id || !self.org_can_manage_standing_route(id,actor)
            || !self.enterprise_consent(id,actor) || !self.personal_signature_available(actor)
            || (if manual{actor!=self.player || !self.player_alive()}else{
                actor==self.player || self.player_directs(id) || self.org_can_manage_standing_route(id,&self.player)})
            || self.freight.standing.values().any(|r|r.owner.as_str()==id && r.request.good==good)
            || self.org_registry.allocation.stopped(id,&key) || self.allocation_room(id)==0{return None}
        let a=self.ledger.default_account(o.firm.as_deref()?)?;
        let wages=terms.hours.checked_mul(terms.wage_per_hour)?.checked_mul(terms.positions as i64)?.checked_mul(28)?;
        if self.wages.unpaid_for(a.account_id)>0{return None}
        Some((a.account_id.into(),a.available.checked_sub(wages)?))
    }
    fn wire_options(&self,id:&str,manual:bool)->Vec<Inquiry>{
        let mut options=Vec::new();
        let sent=self.clock.snapshot().total_minutes;
        if !self.technology_known_by(id,"civil_telegraph",sent/DAY)
            || self.freight.inquiries.0.get(id).is_some_and(|q|q.closed.is_none() || q.sent/DAY==sent/DAY){return options}
        let Some(o)=self.organization(id).filter(|o|o.is_merchant()) else{return options};
        let Some(actor)=self.merchant_operator(o) else{return options};
        let Some(from)=self.market_center_at(&o.place) else{return options};
        let Some(station)=self.transport.network().routing_node(&o.place) else{return options};
        let Some(home)=self.wire_office(station) else{return options};
        if manual && self.player_quote_center().as_deref()!=Some(from.as_str()){return options}
        for good in &o.goods{
            let Some((account,cash))=self.wire_cash(id,actor,manual,good) else{continue};
            let Some(own)=self.market_quote_snapshot(&from,&from,good) else{continue};
            let Ok(mass)=self.macro_economy.freight_mass(good) else{continue};
            let qty=mass.milli_fitting(1).min(1000);
            if qty<=0 || own.stock_milli()<qty{continue}
            for to in self.wire_hubs(){
                let Some((delay,_))=self.inquiry_window(&o.place,to) else{continue};
                let Some(target)=self.market_unit_at(to) else{continue};
                let Some(away)=self.wire_office(to) else{continue};
                if home==away || !(1..=DAY).contains(&delay)
                    || self.bilateral_trade_rules().modes_for_good(station,to,None,good).is_none(){continue}
                let total=2*((delay+29)/30);
                if cash<=total || [&home,&away].iter().any(|a|self.ledger.room_for_receipt(a).unwrap_or(0)<total/2){continue}
                let cap=(cash-total)/4;
                if cap<own.unit_centimes.saturating_mul(qty)/1000 || cap==0{continue}
                if manual{
                    if !self.can_read_polity_record(target){continue}
                }else{
                    let dest=self.stock_center(target,to);
                    let Some(old)=self.market_quote_snapshot(&from,&dest,good) else{continue};
                    if old.observed_minute>=sent || sent-old.observed_minute>DAY*2 || !old.bid_funded || old.demand<=0.
                        || old.unit_centimes.saturating_sub(own.unit_centimes).saturating_mul(qty)/1000<=total{continue}
                }
                let request=ShipmentRequest{organization:id.into(),destination:to.into(),good:good.clone(),
                    quantity_milli:qty,minimum_margin_centimes:total+1};
                if self.validate_shipment_request(&request).is_err(){continue}
                let key=format!("trade:{good}");
                if self.org_registry.allocation.split(id,cash,&[Claim::new(&key,total)])[0]<total{continue}
                options.push(Inquiry{request,actor:actor.into(),account:account.clone(),origin:o.place.clone(),manual,
                    offices:[home.clone(),away],sent,delay,cap,closed:None});
                if !manual{return options}
            }
        }
        options
    }
    fn post_inquiry(&mut self,q:Inquiry)->io::Result<()>{
        let id=&q.request.organization;
        let ids=q.ids();
        let batch=q.batch();
        let legs=[0,1].map(|i|PaymentLeg{id:&ids[i],from:&q.account,to:&q.offices[i],
            amount:q.fee(),kind:"service_fee",reference:&batch});
        self.ledger.batch_payment(&batch,&legs,q.sent,&BTreeMap::new())?;
        let key=format!("trade:{}",q.request.good);
        self.org_registry.allocation.observe_routes(id,&key,q.sent/DAY,2*q.fee());
        self.org_registry.allocation.paid_route(id,&key,q.sent/DAY,2*q.fee());
        self.freight.inquiries.0.insert(id.clone(),q);
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn send_inquiries(&mut self,minute:i64)->io::Result<()>{
        let ids=self.organizations().filter(|o|o.is_merchant() && review_day(&o.id,minute/DAY)
            && self.technology_known_by(&o.id,"civil_telegraph",minute/DAY))
            .map(|o|o.id.clone()).collect::<Vec<_>>();
        for id in ids{
            if let Some(q)=self.wire_options(&id,false).pop(){self.post_inquiry(q)?}
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn next_inquiry_minute(&self)->Option<i64>{
        self.freight.inquiries.0.values().filter(|q|q.closed.is_none()).map(Inquiry::due).min()
    }
    fn read_inquiry(&mut self,q:&Inquiry,now:i64)->io::Result<Reply>{
        let mut reply=Reply{at:now,observed:None,lot:None};
        let r=&q.request;
        let to=&r.destination;
        let id=&r.organization;
        if self.inquiry_window(&q.origin,to).is_none_or(|(wait,since)|since>q.sent || wait>q.delay)
            || self.organization(id).is_none_or(|o|o.place!=q.origin)
            || self.wire_office(to).as_ref()!=Some(&q.offices[1])
            || self.transport.network().routing_node(&q.origin).and_then(|s|self.wire_office(s)).as_ref()!=Some(&q.offices[0])
            || q.ids().iter().any(|s|self.ledger.disputed(s)){return Ok(reply)}
        let Some((account,cash))=self.wire_cash(id,&q.actor,q.manual,&r.good) else{return Ok(reply)};
        let Some(from)=self.market_center_at(&q.origin) else{return Ok(reply)};
        let Some(target)=self.market_unit_at(to) else{return Ok(reply)};
        if account!=q.account || q.manual && (self.player_quote_center().as_deref()!=Some(from.as_str())
            || !self.can_read_polity_record(target)){return Ok(reply)}
        let dest=self.stock_center(target,to);
        let Some(observed)=self.market_quote_snapshot(&from,&dest,&r.good).map(|p|p.observed_minute)
            .filter(|&m|m<=q.sent+q.delay && m>=q.sent-DAY) else{return Ok(reply)};
        reply.observed=Some(observed);
        let quote=if q.manual{self.manual_shipment_quote(&q.actor,r)}else{self.quote_org_standing_order(r,&mut None)};
        let Ok((merchant,order,view))=quote else{return Ok(reply)};
        let bill=order.landed()?;
        let key=format!("trade:{}",r.good);
        if view.quote_minute!=observed || bill>q.cap || bill>cash
            || self.org_registry.allocation.split(id,cash,&[Claim::new(&key,bill)])[0]<bill{return Ok(reply)}
        reply.lot=self.book_consignment(&merchant,order)?;
        if reply.lot.is_some(){self.org_registry.allocation.paid_route(id,&key,now/DAY,bill)}
        Ok(reply)
    }
    pub(in crate::formal_bootstrap) fn close_inquiries(&mut self,minute:i64)->io::Result<()>{
        let ids=self.freight.inquiries.0.iter().filter(|(_,q)|q.closed.is_none() && q.due()<=minute)
            .map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for id in ids{
            let mut q=self.freight.inquiries.0.remove(&id).unwrap();
            let result=self.read_inquiry(&q,minute);
            match result{
                Ok(reply)=>q.closed=Some(reply),
                Err(e)=>{self.freight.inquiries.0.insert(id,q);return Err(e)}
            }
            self.freight.inquiries.0.insert(id,q);
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn inquiry_choices(&self,id:&str)->Vec<(String,String)>{
        let mut rows=Vec::new();
        if !self.org_can_manage_standing_route(id,&self.player){return rows}
        if let Some(q)=self.freight.inquiries.0.get(id){
            let state=match &q.closed{
                None=>format!("等候第 {} 分钟回电",q.due()),
                Some(r) if r.observed.is_none()=>"已截止，未取得有效回电".into(),
                Some(r)=>r.lot.map_or_else(||"已收，未成单".into(),|n|format!("已发货单 {n}")),
            };
            rows.push((String::new(),format!("{} → {} · 局费已付 {} 分 · {state}",q.request.good,q.request.destination,2*q.fee())));
            if q.closed.is_none(){rows.push(("cancel".into(),"停止回电后发货，已发电费不退".into()))}
        }
        for q in self.wire_options(id,true){
            rows.push((q.key(),format!("电询 {} → {} · 往返 {} 分钟付 {} 分。收报复核后仅发一次 {} 毫单位，货运含税上限 {} 分，扣电费后预计至少赚 1 分",
                q.request.good,q.request.destination,q.delay*2,q.fee()*2,q.request.quantity_milli,q.cap)));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_inquiry(&mut self,id:&str,key:&str)->io::Result<()>{
        if key=="cancel" && self.org_can_manage_standing_route(id,&self.player){
            let q=self.freight.inquiries.0.get_mut(id).filter(|q|q.closed.is_none())
                .ok_or_else(||invalid("电询已截止或不存在"))?;
            q.closed=Some(Reply{at:self.clock.snapshot().total_minutes,observed:None,lot:None});
            return Ok(())
        }
        let q=self.wire_options(id,true).into_iter().find(|q|q.key()==key).ok_or_else(||invalid("在柜权限、预算或电路已变"))?;
        self.post_inquiry(q)
    }
    pub(in crate::formal_bootstrap) fn inquiry_adoption(&self,id:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let Some(q)=self.freight.inquiries.0.get(id) else{return};
        if q.ids().iter().any(|s|self.ledger.disputed(s)){return}
        if let Some(r)=&q.closed{
            if r.observed.is_some(){out.used("civil_telegraph",r.at/DAY,q.origin.clone(),1,"封商业回电")}
        }else{out.signed("civil_telegraph",q.sent/DAY,q.origin.clone(),"往返局费已付，待复核")}
    }
    pub(in crate::formal_bootstrap) fn validate_inquiries(&self)->io::Result<()>{
        let now=self.clock.snapshot().total_minutes;
        for (id,q) in &self.freight.inquiries.0{
            let r=&q.request;
            if r.organization!=*id || !(0..=now).contains(&q.sent) || !(1..=DAY).contains(&q.delay)
                || !(1..=MAX_AMOUNT).contains(&q.cap) || q.actor.is_empty() || q.offices[0]==q.offices[1]
                || !self.technology_known_by(id,"civil_telegraph",q.sent/DAY)
                || r.minimum_margin_centimes!=q.fee()*2+1 || self.validate_shipment_request(r).is_err()
                || q.ids().iter().enumerate().any(|(i,key)|self.ledger.payment_minute(key)!=Some(q.sent)
                    || !self.ledger.has_payment(key,&q.account,&q.offices[i],q.fee(),"service_fee",&q.batch()))
                || q.closed.as_ref().map_or(q.due()<=now,|p|!(q.sent..=now.min(q.due())).contains(&p.at)
                    || p.observed.is_some_and(|m|p.at!=q.due() || !(0.max(q.sent-DAY)..=q.sent+q.delay).contains(&m))
                    || p.lot.is_some_and(|lot|p.observed.is_none() || self.freight.lots.get(&lot).is_none_or(|l|
                        l.good!=r.good || l.purchase_quantity()!=r.quantity_milli || !l.spot_contract(&self.ledger)
                        || self.ledger.default_account(&l.owner).is_none_or(|a|a.account_id!=q.account)
                        || self.ledger.payment_minute(&format!("purchase:{}",l.purchase_reference()))!=Some(p.at)
                        || l.dispatches.first().is_none_or(|leg|leg.to!=r.destination)))){
                return Err(invalid("商号电询的局费、回执或原货票不符"))
            }
        }
        Ok(())
    }
}
