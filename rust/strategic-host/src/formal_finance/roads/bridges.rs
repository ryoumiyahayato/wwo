//! River sites require a separate paid survey, bridge construction,
//! curing and a load-class acceptance. Only the subsequent road opens.
use super::*;
#[path="bridges/records.rs"]
mod records;
#[path="bridges/damage.rs"]
mod damage;
const TOPIC:&str="reinforced_concrete_bridges";
const CLASSES:[u32;2]=[10_000,30_000];
const INPUTS:[&str;4]=["lumber","machinery","steel","cement"];
const CURE:i64=28;
pub(super) fn id(key:&str)->String {format!("road-bridge:{key}:1")}

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Bridges {
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    damage:BTreeMap<String,Vec<damage::Hit>>,
    orders:BTreeMap<String,Permit>,
    builds:BTreeMap<String,Vec<Day>>,
}
#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Permit {owner:String,issued:i64,limit:i64,at:usize,load:u32}
#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Day {
    #[serde(default,skip_serializing_if="Option::is_none")]
    hit:Option<i64>,
    owner:String,at:usize,day:i64,center:String,unit:String,market:String,
    span:u32,load:u32,start:u32,length:u32,rate:i64,prices:Vec<i64>,permit:Option<(i64,i64)>,
}
impl Day {
    fn proof(&self)->bool {self.load>0 && self.length==0}
    fn hours(&self)->u32 {if self.length==0 {8} else {self.length*if self.load==CLASSES[1] {16} else {8}}}
    fn batch(&self,key:&str)->String {
        let mut id=format!("{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{:?}",id(key),self.day,self.at,self.center,self.unit,
            self.span,self.load,self.start,self.length,self.rate,self.permit);
        if let Some(t)=self.hit {id.push_str(&format!(":repair:{t}"));}
        id
    }
    fn lots(&self)->Vec<(&'static str,i64)> {
        // Game quantities per started metre. A separate day measures
        // the bank spacing; the final crew checks the as-built class.
        if self.load==0 {return vec![("lumber",12),("machinery",2)];}
        if self.proof() {return vec![("lumber",16),("machinery",4)];}
        let kg=if self.load==CLASSES[0] {[45,12,160,850]} else {[80,22,320,1500]};
        INPUTS.into_iter().zip(kg).map(|(g,n)|(g,n*i64::from(self.length))).collect()
    }
    fn total(&self)->Option<i64> {
        self.prices.iter().try_fold(i64::from(self.hours())*self.rate,|n,&p|(p>0).then(||n.checked_add(p)).flatten())
            .filter(|&v|v<=MAX_AMOUNT)
    }
    fn clear(&self,key:&str,l:&Ledger)->bool {
        let id=self.batch(key);
        !l.disputed(&id) && !l.disputed(&format!("{id}:wage"))
            && self.lots().iter().all(|(g,_)|!l.disputed(&format!("{id}:{g}")))
    }
}
impl Bridges {
    pub(super) fn empty(&self)->bool {self.orders.is_empty() && self.builds.is_empty() && self.damage.is_empty()}
    pub(super) fn retain(&self,live:&mut crate::formal_ledger::Retention) {
        for (k,rows) in &self.builds {live.ids.extend(rows.iter().map(|r|r.batch(k)));}
        for (k,hits) in &self.damage {live.ids.extend(hits.iter().flat_map(|h|&h.work).map(|r|r.batch(k)));}
    }
    fn prior(&self,k:&str)->Option<&Day> {self.builds.get(k)?.last()}
    pub(super) fn certified(&self,key:&str,gov:&str,day:i64)->Option<u32> {
        let r=self.prior(key)?;
        (r.owner==gov && r.proof() && r.day<=day).then_some(r.load)
    }
    pub(super) fn clear(&self,key:&str,l:&Ledger)->bool {
        self.builds.get(key).is_some_and(|v|v.iter().all(|r|r.clear(key,l)))
    }
}

impl InitialWorld {
    pub(super) fn bridge_for_road(&self,s:&Site,gov:&str,day:i64)->Option<u32> {
        if self.transport.paid_bridge_out(&format!("paid-road:{}",s.source)) {return None;}
        let b=&self.finance.roads;
        let original=b.contracts.get(&s.source).and_then(|v|v.first()).map_or(gov,|w|w.owner.as_str());
        let load=b.bridges.certified(&s.source,original,day)?;
        b.bridges.clear(&s.source,&self.ledger).then_some(load)
    }
    pub(in crate::formal_bootstrap) fn bridge_study_site(&self,owner:&str,day:i64,live:bool)->bool {
        self.finance.roads.bridges.builds.iter().any(|(k,v)|v.first().is_some_and(|r|r.owner==owner && r.day<=day
            && (!live || r.clear(k,&self.ledger) && self.road_sites().get(k).and_then(|s|self.road_owner(s))==Some(owner)
                && self.macro_economy.local.get(&r.center).is_some_and(|n|n.paid_sector_work(day*DAY)[1].0.is_some())
                && INPUTS.into_iter().zip([45,12,160,850]).all(|(g,n)|
                    self.macro_economy.construction_input_quote(&r.unit,&r.center,g,n).is_ok_and(|v|v>0)))))
    }
    pub(super) fn open_bridges(&self,gov:&str)->usize {
        let b=&self.finance.roads.bridges;
        b.builds.iter().filter(|(k,v)|v.last().is_some_and(|r|r.owner==gov && r.load>0 && !r.proof()
            && self.road_sites().get(*k).and_then(|s|self.road_owner(s))==Some(gov)
            && (!self.player_directs(gov) || b.orders.contains_key(*k)))).count()
    }
    fn bridge_quote(&self,s:&Site,gov:&str,day:i64,at:usize,load:u32,free:u32)->Option<Day> {
        let b=&self.finance.roads.bridges;
        let prior=b.prior(&s.source);
        if free<8 || self.road_owner(s)!=Some(gov) || crate::calendar::date_at_day(day-1).0<1910
            || prior.is_some()!=(load>0) || prior.is_none_or(|r|r.load==0) && self.allocation_room(gov)==0
            || load>0 && (!CLASSES.contains(&load) || !self.technology_known_by(gov,TOPIC,day-1))
            || prior.is_some_and(|r|r.owner!=gov || r.at!=at || r.day>=day || r.proof()
                || r.load!=0 && r.load!=load || !b.clear(&s.source,&self.ledger)) {return None;}
        let d=s.districts[at];
        let unit=self.market_unit_at(&s.ends[at])?.to_owned();
        let center=self.administrative_market_book()?.districts.get(&d)?.0.clone();
        let local=self.macro_economy.local.get(&center)?;
        let market=self.macro_economy.markets().get(&unit)?.id.clone();
        if local.unit!=unit || prior.is_some_and(|r|r.center!=center || r.unit!=unit || r.market!=market) {return None;}
        let span=s.span_mm?;
        let start=prior.map_or(0,|r|r.start+r.length);
        let length=if load==0 {0} else {(span.div_ceil(1000)-start).min(free.min(64)/if load==CLASSES[1]{16}else{8})};
        if load>0 && length==0 && (start<span.div_ceil(1000) || prior.is_none_or(|r|day-r.day<CURE)) {return None;}
        let rate=local.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let mut q=Day{owner:gov.into(),at,day,center,unit,market,span,load,start,length,rate,prices:vec![],permit:None,hit:None};
        let cash=self.discretionary_cash(gov).saturating_sub(i64::try_from(self.wages.unpaid_for(&format!("account:treasury:{gov}"))).unwrap_or(i64::MAX));
        let limit=if self.player_directs(gov) {cash} else {cash/28};
        loop {
            q.prices.clear();
            for (g,n) in q.lots() {
                if self.org_registry.allocation.stopped(gov,g) || self.org_registry.allocation.stopped(&format!("paid-road:{}",s.source),g) {return None;}
                q.prices.push(self.macro_economy.construction_input_quote(&q.unit,&q.center,g,n).unwrap_or(0));
            }
            if q.total().is_some_and(|v|v<=limit) {return Some(q);}
            if q.length<=1 {return None;}
            q.length-=1;
        }
    }
    pub(super) fn settle_bridges(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>,busy:&BTreeSet<String>)->io::Result<()> {
        self.finance.roads.bridges.orders.retain(|_,o|day-o.issued<=28);
        let mut chosen=BTreeMap::new();
        let b=&self.finance.roads.bridges;
        for s in self.road_sites().values().filter(|s|s.span_mm.is_some()) {
            let Some(gov)=self.road_owner(s) else{continue};
            let manual=self.player_directs(gov);
            let permit=b.orders.get(&s.source);
            let prior=b.prior(&s.source);
            if busy.contains(gov) || manual!=permit.is_some() || permit.is_some_and(|p|p.owner!=gov || p.issued>=day)
                || !self.public_works_authorized(gov,manual.then_some(self.player.as_str()))
                || !manual && (self.fiscal_standing(gov).is_none_or(|v|v.under_pressure)
                    || prior.is_none_or(|r|r.load==0) && day%28!=14) {continue;}
            for at in 0..2 {
                if permit.is_some_and(|o|o.at!=at) {continue;}
                let d=s.districts[at];
                let Some(center)=self.administrative_market_book().and_then(|v|v.districts.get(&d)).map(|v|&v.0) else{continue};
                let Some(input)=local.get_mut(center) else{continue};
                let Some(hours)=input.resources.district_budget(d) else{continue};
                if !hours.is_finite() || !input.hours.is_finite() {continue;}
                let free=input.hours.min(*hours).min((input.classes[0]*input.people).floor()*8.) as u32;
                let load=permit.map_or_else(||prior.map_or(0,|r|r.load.max(CLASSES[0])),|o|o.load);
                // Choose the load class once, after surveying. Price all remaining
                // metres at today's shift quote plus one shift for the proof.
                let heavy=(!manual && prior.is_some_and(|r|r.load==0 && r.at==at)
                    && s.ends.iter().any(|p|self.transport.heavy_road_at(p,day) || self.heavy_vehicle_at(gov,p)))
                    .then(||self.bridge_quote(s,gov,day,at,CLASSES[1],free)).flatten()
                    .filter(|q|{
                        let cash=self.discretionary_cash(gov).saturating_sub(i64::try_from(
                            self.wages.unpaid_for(&format!("account:treasury:{gov}"))).unwrap_or(i64::MAX));
                        q.length>0 && q.total().and_then(|sum|sum.checked_mul(
                            i64::from(q.span.div_ceil(1000).div_ceil(q.length))+1)).is_some_and(|cost|cost<=cash)
                    });
                let Some(mut q)=heavy.or_else(||self.bridge_quote(s,gov,day,at,load,free)) else{continue};
                if let Some(p)=permit {
                    if q.total().unwrap()>p.limit {continue;}
                    q.permit=Some((p.issued,p.limit));
                }
                let rank=(q.start>0,q.load>0,std::cmp::Reverse(q.span));
                if chosen.get(gov).is_none_or(|(best,_,_)|rank>*best) {chosen.insert(gov.to_owned(),(rank,s.source.clone(),q));}
            }
        }
        for (_,(_,k,q)) in chosen {self.pay_bridge(&k,q,minute,local)?;}
        Ok(())
    }
    fn pay_bridge(&mut self,key:&str,q:Day,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let district=self.road_sites()[key].districts[q.at];
        let Some(input)=local.get_mut(&q.center) else{return Ok(())};
        let Some(hours)=input.resources.district_budget(district) else{return Ok(())};
        let time=f64::from(q.hours());
        let batch=q.batch(key);
        if *hours<time || input.hours<time || q.day*DAY!=minute || self.ledger.has_payment_batch(&batch)
            || self.ledger.retired_order(&batch) {return Ok(());}
        let wages=q.rate*i64::from(q.hours());
        let goods=q.total().unwrap()-wages;
        let seller=Ledger::market_account_id(&q.market);
        let Ok(worker)=self.ledger.opening_class_account(&q.center,0) else{return Ok(())};
        if self.ledger.room_for_receipt(&worker).unwrap_or(0)<wages || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods
            || self.macro_economy.local[&q.center].receipts_due>MAX_AMOUNT-goods {return Ok(());}
        let payer=self.ledger.treasury_account(&q.owner)?;
        let lots=q.lots();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&q.unit,&q.center,&lots,|prices|{
            if prices!=q.prices.as_slice() {return Err(invalid("过河工料报价变化"));}
            let pay=format!("{batch}:wage");
            let ids=lots.iter().map(|(g,_)|format!("{batch}:{g}")).collect::<Vec<_>>();
            let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wages,kind:"wage",reference:key}];
            for (((g,_),id),&amount) in lots.iter().zip(&ids).zip(prices) {
                legs.push(PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&q.market,|l|l.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
        })?;
        *hours-=time;
        input.hours-=time;
        let b=&mut self.finance.roads.bridges;
        if q.hit.is_some() {
            let h=b.damage.get_mut(key).unwrap().last_mut().unwrap();
            if q.proof() {
                self.transport.reopen_paid_bridge(&format!("paid-road:{key}"),h.previous)?;
            }
            h.permit=None;
            h.work.push(q);
            if h.work.len()==2 {self.refresh_administrative_markets();}
            return Ok(());
        }
        if q.load==0 || q.proof() {b.orders.remove(key);}
        b.builds.entry(key.into()).or_default().push(q);
        Ok(())
    }
}
