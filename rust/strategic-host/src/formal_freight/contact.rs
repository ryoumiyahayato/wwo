//! A purchased order preserves the received quotation and the booked route.
//! Neither is a lesson until the same undiverted cargo is delivered and sold.
use super::*;
use crate::transport::TransportMode::{Rail,PortTransfer,Shipping};
const WIRE:&str="civil_telegraph";
const BILL:&str="intermodal_bills";
const COUNT:usize=5;

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Contacts{
    open:BTreeMap<u64,Booking>,
    first:BTreeMap<String,Seal>,
    observations:BTreeMap<String,BTreeMap<String,Vec<Seal>>>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Booking{merchant:String,wire:Option<Sheet>,service:Option<Service>}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sheet{observed:i64,since:i64,delay:i64,price:i64,from:String,to:String}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Service{ship:String,edges:Vec<String>}
#[derive(Clone,Serialize,Deserialize)]
enum Source{Publication(Sheet),Transfer(Service)}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Seal{lot:u64,day:i64,merchant:String,source:Source}
fn same_sheet(a:&Seal,b:&Seal)->bool{
    matches!((&a.source,&b.source),(Source::Publication(p),Source::Publication(q))
        if p.observed==q.observed && p.from==q.from && p.to==q.to)
}
impl Contacts{
    pub(in crate::formal_bootstrap) fn empty(&self)->bool{self.open.is_empty() && self.observations.is_empty() && self.first.is_empty()}
    pub(super) fn pins(&self)->impl Iterator<Item=u64>+'_{
        self.observations.values().flat_map(|m|m.values().flatten().map(|s|s.lot)).chain(self.first.values().map(|s|s.lot))
    }
    pub(super) fn clear(&mut self,id:u64){self.open.remove(&id);}
    pub(in crate::formal_bootstrap) fn learned(&self,owner:&str,id:&str,day:i64)->bool{
        self.observations.get(owner).and_then(|m|m.get(id)).is_some_and(|v|v.len()==COUNT && v[COUNT-1].day<=day)
    }
    pub(in crate::formal_bootstrap) fn evidence(&self,owner:&str)->Vec<(&'static str,usize,u32,(&'static str,&'static str))>{
        let mut out=Vec::new();
        for (topic,title) in [(WIRE,"已收异地电报与成交单核对"),(BILL,"同票海运、换装与铁路交货") ]{
            if let Some(v)=self.observations.get(owner).and_then(|m|m.get(topic)){
                if let Some(last)=v.last(){out.push((topic,v.len(),last.day as u32,(title,"单")))}
            }
        }
        out
    }
}

impl InitialWorld{
    fn contact_origin(&self,merchant:&str,lot:&FreightLot)->Option<i64>{
        let [d]=lot.dispatches.as_slice() else{return None};
        let o=self.organization(merchant)?;
        if !o.is_merchant() || o.firm.as_deref()!=Some(lot.owner.as_str())
            || !lot.spot_contract(&self.ledger) || d.refund_centimes!=0 || d.ordinary_marine_loss.is_some(){return None}
        let at=self.ledger.payment_minute(&format!("purchase:{}",lot.purchase_reference()))?;
        (self.ledger.payment_minute(&format!("transport:fare:{}",d.reservation_id))==Some(at)).then_some(at)
    }
    fn contact_valid(&self,s:&Seal,id:&str,owner:&str,live:bool)->bool{
        let Some(lot)=self.freight.lots.get(&s.lot) else{return false};
        let Some(at)=self.contact_origin(&s.merchant,lot) else{return false};
        let d=&lot.dispatches[0];
        let FreightState::Sold{destination,revenue_centimes,..}=&lot.state else{return false};
        if *revenue_centimes<=0 || d.landed.as_ref()!=Some(destination) || d.to!=*destination || d.lost_milli>=lot.purchase_quantity(){return false}
        let sale=format!("sale:{}",lot.sale_reference(destination,self.transport.network()));
        let Some(sold)=self.ledger.payment_minute(&sale) else{return false};
        let carrier=format!("transport:carrier:{}",d.reservation_id);
        if sold<=at || sold/MINUTES_PER_DAY!=s.day || s.day>self.clock.current_day()
            || live && ([sale,carrier.clone(),format!("purchase:{}",lot.purchase_reference()),
                format!("transport:fare:{}",d.reservation_id)].iter().any(|k|self.ledger.disputed(k))
                || lot.fills().iter().enumerate().any(|(i,p)|self.ledger.disputed(&format!("sale:{}",p.reference(lot.id,destination,i))))){
            return false
        }
        match &s.source{
            Source::Publication(sheet)=>id==WIRE && s.merchant==owner && self.matches_sheet(sheet,lot,at),
            Source::Transfer(service)=>id==BILL && service.ship!=s.merchant && (owner==s.merchant || owner==service.ship)
                && self.matches_service(service,lot)
                && self.ledger.payment_minute(&carrier).is_some_and(|t|at<t && t<=sold)
                && (!live || !self.ledger.disputed(&marine_propulsion::FuelInvoice::id(d.reservation_id,0))),
        }
    }
    fn accept_contact(&mut self,owner:&str,id:&str,s:Seal){
        if !self.contact_valid(&s,id,owner,true){return}
        if id==BILL && !self.technology_v2.dealings.first.contains_key(owner){
            self.technology_v2.dealings.first.insert(owner.into(),Seal{lot:s.lot,merchant:s.merchant.clone(),day:s.day,source:s.source.clone()});
        }
        if !self.can_record_contact(owner,id,s.day){return}
        if let Some(v)=self.technology_v2.dealings.observations.get(owner).and_then(|m|m.get(id)){
            if v.iter().any(|x|x.lot==s.lot || !self.contact_valid(x,id,owner,true) || same_sheet(x,&s)){return}
        }
        self.technology_v2.dealings.observations.entry(owner.into()).or_default().entry(id.into()).or_default().push(s);
    }
    pub(super) fn settle_market_contact(&mut self,lot:u64){
        let Some(Booking{merchant,wire,service})=self.technology_v2.dealings.open.remove(&lot) else{return};
        let day=self.clock.current_day();
        if let Some(sheet)=wire{
            self.accept_contact(&merchant,WIRE,Seal{lot,day,merchant:merchant.clone(),source:Source::Publication(sheet)});
        }
        if let Some(record)=service{
            for owner in [&merchant,&record.ship]{
                self.accept_contact(owner,BILL,Seal{lot,day,merchant:merchant.clone(),source:Source::Transfer(record.clone())});
            }
        }
    }
    pub(in crate::formal_bootstrap) fn recent_mixed_delivery(&self,owner:&str)->bool{
        self.technology_v2.dealings.first.get(owner).is_some_and(|s|self.contact_valid(s,BILL,owner,true))
    }
    pub(in crate::formal_bootstrap) fn pending_market_contact(&self,owner:&str,id:&str,day:i64)->bool{
        self.technology_v2.dealings.observations.get(owner).and_then(|m|m.get(id)).is_some_and(|v|
            v.len()==COUNT-1 && (0..=self.contact_gap(id)+28).contains(&(day-v[COUNT-2].day))
            && v.iter().all(|s|self.contact_valid(s,id,owner,true)))
    }
    pub(super) fn validate_market_contacts(&self)->io::Result<()>{
        let bad=||invalid("电讯行情、换装单与实际承运和购销账不符");
        let book=&self.technology_v2.dealings;
        for (&lot,q) in &book.open{
            let l=self.freight.lots.get(&lot).ok_or_else(bad)?;
            let at=self.contact_origin(&q.merchant,l).ok_or_else(bad)?;
            if !pending(l)
                || q.wire.is_none() && q.service.is_none()
                || q.wire.as_ref().is_some_and(|s|!self.matches_sheet(s,l,at))
                || q.service.as_ref().is_some_and(|s|!self.matches_service(s,l)){return Err(bad())}
        }
        for (owner,s) in &book.first{
            if !self.contact_valid(s,BILL,owner,false) || crate::calendar::date_at_day(s.day).0<1931{return Err(bad())}
        }
        for (owner,topics) in &book.observations{
            if topics.is_empty(){return Err(bad())}
            for (id,v) in topics{
                if !matches!(id.as_str(),WIRE|BILL) || v.is_empty() || v.len()>COUNT{return Err(bad())}
                let row=&self.technologies()[id];
                let paid=self.research_committed_from(owner,id);
                if v.len()==COUNT && paid.is_some(){return Err(bad())}
                for (i,s) in v.iter().enumerate(){
                    if !self.contact_valid(s,id,owner,false) || s.day<=0 || paid.is_some_and(|d|d<s.day)
                        || id==BILL && book.first.get(owner).is_none_or(|p|p.day>s.day)
                        || self.technology_known_by(owner,id,s.day-1) || !self.retained_prerequisites(owner,row,s.day-1)
                        || crate::calendar::date_at_day(s.day-1).0<i64::from(row.available_from)
                        || i>0 && s.day-v[i-1].day<self.contact_gap(id)
                        || v[..i].iter().any(|p|p.lot==s.lot || same_sheet(s,p)){return Err(bad())}
                }
            }
        }
        Ok(())
    }
    fn contact_gap(&self,id:&str)->i64{
        i64::from(self.technologies()[id].research_days.div_ceil((COUNT-1) as u16))
    }
    fn can_record_contact(&self,owner:&str,id:&str,day:i64)->bool{
        let row=&self.technologies()[id];
        day>0 && crate::calendar::date_at_day(day-1).0>=i64::from(row.available_from)
            && self.research_committed_from(owner,id).is_none() && !self.technology_known_by(owner,id,day)
            && self.retained_prerequisites(owner,row,day-1)
            && self.technology_v2.dealings.observations.get(owner).and_then(|m|m.get(id))
                .is_none_or(|v|v.len()<COUNT && v.last().is_none_or(|s|day-s.day>=self.contact_gap(id)))
    }
    fn paid_sheet(&self,lot:&FreightLot,from:&str,to:&str)->Option<Sheet>{
        let point=|c:&str|Some((self.macro_economy.local.get(c)?.unit.as_str(),self.place_coordinates(c.strip_prefix("market:center:")?)?));
        let (delay,since)=self.active_wire_window(point(from)?,point(to)?)?;
        let i=self.macro_economy.trade_index(&lot.good)?;
        let q=self.civil_market_sheet(from,to)?.get(i)?.as_ref()?;
        let actual=self.market_quote_snapshot(from,to,&lot.good)?;
        let bought=self.clock.snapshot().total_minutes;
        if q.observed_minute<since || q.observed_minute>bought-delay || delay<=0
            || actual.observed_minute!=q.observed_minute || actual.unit_centimes!=q.unit_centimes
            || i128::from(q.unit_centimes)*i128::from(lot.purchase_quantity())/1000!=i128::from(lot.arbitrage.as_ref()?.bid){return None}
        Some(Sheet{observed:q.observed_minute,since,delay,price:q.unit_centimes,from:from.into(),to:to.into()})
    }
    fn book_service_contact(&self,lot:&FreightLot,merchant:&str,day:i64)->Option<Service>{
        let d=lot.dispatches.first()?;
        let account=d.carrier_account_id.as_deref()?;
        let firm=self.ledger.registered_account_owner(account)?;
        let ship=self.funded_site_base(firm)?.organization();
        let need=|owner:&str|self.can_record_contact(owner,BILL,day) || !self.technology_v2.dealings.first.contains_key(owner);
        if ship==merchant || !need(merchant) && !need(&ship){return None}
        let t=d.reservation_id;
        let plan=self.transport.plan(t)?;
        if plan.pooled_steam() || plan.quoted_bunker_fare().is_none()
            || self.ledger.payment_party(&marine_propulsion::FuelInvoice::id(t,0),true)!=Some(firm)
            || !plan.route().legs.windows(3).any(|w|matches!((w[0].mode,w[1].mode,w[2].mode),
                (Shipping,PortTransfer,Rail)|(Rail,PortTransfer,Shipping)))
            || plan.route().legs.iter().any(|s|s.prototype_only){return None}
        Some(Service{ship,edges:plan.route().legs.iter().map(|s|s.segment_id.clone()).collect()})
    }
    pub(super) fn mark_market_contact(&mut self,id:u64,merchant:&str,from:&str,to:&str){
        let lot=&self.freight.lots[&id];
        let day=self.clock.current_day();
        let Some(at)=self.contact_origin(merchant,lot).filter(|_|pending(lot)) else{return};
        let wire=if self.can_record_contact(merchant,WIRE,day){self.paid_sheet(lot,from,to)
            .filter(|s|self.matches_sheet(s,lot,at))}else{None};
        let service=if self.clock.current_date().year>=1931{self.book_service_contact(lot,merchant,day)
            .filter(|s|self.matches_service(s,lot))}else{None};
        if wire.is_some() || service.is_some(){
            self.technology_v2.dealings.open.insert(id,Booking{merchant:merchant.into(),wire,service});
        }
    }
    fn matches_sheet(&self,s:&Sheet,lot:&FreightLot,at:i64)->bool{
        let Some(c)=&lot.arbitrage else{return false};
        let first=&lot.dispatches[0];
        s.price>0 && s.since>=0 && s.observed>=s.since && s.delay>0 && s.observed<=at-s.delay
            && s.from!=s.to && self.market_center_at(&lot.origin).as_deref()==Some(&s.from)
            && self.market_center_at(&first.to).as_deref()==Some(&s.to)
            && self.market_unit_at(&lot.origin)!=self.market_unit_at(&first.to)
            && i128::from(s.price)*i128::from(lot.purchase_quantity())/1000==i128::from(c.bid)
    }
    fn matches_service(&self,s:&Service,lot:&FreightLot)->bool{
        let d=&lot.dispatches[0];
        let Some(account)=d.carrier_account_id.as_deref() else{return false};
        let Some(firm)=self.ledger.registered_account_owner(account) else{return false};
        if self.funded_site_base(firm).is_none_or(|p|p.organization()!=s.ship)
            || self.ledger.payment_party(&marine_propulsion::FuelInvoice::id(d.reservation_id,0),true)!=Some(firm){return false}
        let net=self.transport.network();
        let Some(mut at)=net.routing_node(&d.from) else{return false};
        let mut modes=Vec::new();
        for edge in &s.edges{
            let Some(seg)=net.segment(edge).filter(|e|!e.prototype_only) else{return false};
            if seg.from==at{at=&seg.to}else if seg.bidirectional && seg.to==at{at=&seg.from}else{return false}
            modes.push(seg.mode);
        }
        if let Some(plan)=self.transport.plan(d.reservation_id){
            if !plan.route().legs.iter().map(|l|&l.segment_id).eq(s.edges.iter()){return false}
        }
        Some(at)==net.routing_node(&d.to) && modes.windows(3).any(|m|matches!(m,[Shipping,PortTransfer,Rail]|[Rail,PortTransfer,Shipping]))
    }
}

pub(super) fn pending(lot:&FreightLot)->bool{
    let [d]=lot.dispatches.as_slice() else{return false};
    lot.quantity_milli>0 && d.refund_centimes==0 && d.ordinary_marine_loss.is_none()
        && match &lot.state{
            FreightState::InTransit{reservation_id,..}=>*reservation_id==d.reservation_id && d.landed.is_none(),
            FreightState::Delivered{destination}=>d.landed.as_ref()==Some(destination) && &d.to==destination,
            _=>false,
        }
}
