//! US middle-distillate contract. The refinery and merchant are independent.
//! Egloff et al. (1938), p.180 table 2 reports volume fractions of furnace
//! and fuel oils. Those are not certified locomotive fuel. The game accepts
//! at most 80 kg per separately purchased 1 t charge after inspection.
//! The unaccepted balance never enters a market, boiler or public stock.
use super::*;
use crate::formal_bootstrap::technology_v2::tariff_shift_present;
use crate::formal_enterprise::IndustrialPlant;
#[path="fuel/delivery.rs"]
mod delivery;
#[path="fuel/orders.rs"]
mod orders;
#[path="fuel/restore.rs"]
mod restore;
#[path="fuel/draw.rs"]
mod draw;
#[path="fuel/engine.rs"]
mod engine;
pub(super) use draw::Draw;
// Baldwin (1934), 0.50 lb/hp-hour at 80% load, rounded to 227 g.
// Relative to the existing coal model, assume 6% shaft efficiency.
fn diesel_kg(coal:i64)->Option<i64>{
    let den=100*2685*1000;
    let n=(i128::from(coal)*25_800*6*227+den-1)/den;
    (1..=i128::from(STORE)).contains(&n).then_some(n as i64)
}
fn saving(coal:i64,oil:i64)->i64{
    // Coal and water vs. the game's 80 kg/min pump. No change in line speed.
    (coal*6+1699)/1700+(coal+99)/100-(oil+79)/80
}
pub(super) const SUBJECT:&str="diesel_electric_locomotives";
const US:&str="united_states_1900";
const OUTPUT:i64=80;
const PROCESS:i64=16;
const ASSAY:i64=8;
const LOAD:i64=2;
const STORE:i64=160;
const INPUTS:[(&str,i64);3]=[("crude_petroleum",1000),("coal",50),("machinery",2)];

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Fuel{
    #[serde(skip_serializing_if="engine::Equipment::empty")]
    equipment:engine::Equipment,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    studies:BTreeMap<String,Bid>,
    bids:BTreeMap<String,Bid>,
    permits:BTreeMap<String,Approval>,
    lots:BTreeMap<u64,Lot>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Approval{customer:String,day:i64,ceiling:i64,firm:String,#[serde(default)] signer:Option<String>}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Bid{
    day:i64,seller:String,firm:String,account:String,shift:String,center:String,
    rate:i64,cost:[i64;3],from:String,to:String,customer:String,run:u64,
    fare:i64,ready:i64,handling:i64,key:String,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Lot{
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    draws:Vec<(u64,i64,String)>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    loss:Option<(String,i64)>,
    bid:Bid, permit:[Option<Approval>;2],arrived:Option<(String,i64,i64)>,
    unloaded:Option<(i64,i64)>,spent:i64,
}

impl Bid{
    fn material(&self)->i64{self.cost.iter().sum()}
    fn outlay(&self)->i64{self.material()+self.rate*(PROCESS+ASSAY+LOAD)}
    fn price(&self)->i64{(self.outlay()*11+9)/10}
    fn invoice(&self)->i64{self.price()+self.fare+self.handling}
    fn batch(&self,t:u64)->String{
        format!("gas-oil:{t}:{}:{}:{}:{}:{}:{}:{}:{}:{}",self.firm,self.day,self.from,self.to,self.customer,self.run,self.ready,self.handling,self.key)
    }
    fn bills(&self,t:u64,market:&str,worker:&str,payer:&str)->Vec<(String,String,String,i64,&'static str,String)>{
        let batch=self.batch(t);
        let mut rows=Vec::new();
        for ((good,_),amount) in INPUTS.into_iter().zip(self.cost){
            rows.push((format!("{batch}:{good}"),self.account.clone(),market.into(),amount,"goods",good.into()));
        }
        for (op,hours) in [("still",PROCESS),("assay",ASSAY),("load",LOAD)]{
            rows.push((format!("{batch}:{op}"),self.account.clone(),worker.into(),hours*self.rate,"wage",batch.clone()));
        }
        rows.push((format!("{batch}:sale"),payer.into(),self.account.clone(),self.price(),"goods",batch));
        rows.push((format!("transport:fare:{t}"),payer.into(),TRANSPORT_ACCOUNT.into(),self.fare,"transport_fare",format!("transport:{t}")));
        rows
    }
    fn approval(&self,buyer:bool)->Approval{
        Approval{customer:self.customer.clone(),day:self.day,ceiling:if buyer{self.invoice()}else{self.outlay()},firm:self.firm.clone(),signer:None}
    }
}
impl Fuel{
    pub(super) fn empty(&self)->bool{self.bids.is_empty() && self.permits.is_empty() && self.lots.is_empty() && self.equipment.empty() && self.studies.is_empty()}
    pub(super) fn moving(&self)->impl Iterator<Item=u64>+'_{
        self.lots.iter().filter(|(_,l)|l.arrived.is_none()).map(|(&t,_)|t)
    }
    fn stored(&self,owner:&str)->i64{
        self.lots.values().filter(|l|l.bid.customer==owner && l.unloaded.is_some())
            .map(|l|OUTPUT-l.spent).sum()
    }
    fn room(&self,owner:&str)->bool{
        self.stored(owner)<=STORE-OUTPUT && !self.lots.values().any(|l|
            l.bid.customer==owner && l.unloaded.is_none() && l.loss.is_none())
    }
    fn ready(&self,owner:&str,q:&Bid,buyer:bool)->Option<Approval>{
        self.permits.get(owner).filter(|a|a.customer==q.customer && a.firm==q.firm && a.day<q.day
            && q.day-a.day<=TERM && a.ceiling>=q.approval(buyer).ceiling).cloned()
    }
}
impl InitialWorld{
    fn fuel_shift(&self,p:&IndustrialPlant,center:&str,day:i64,inputs:&mut LocalInputs)->Option<Bid>{
        if p.polity!=US || p.recipe!="oil_refinery" || self.maintenance_principal(p)!=Some((p.organization(),p.firm()))
            || !self.technology_known_by(&p.organization(),"petroleum_distillation",day-1)
            || ["production","consumables"].iter().any(|k|self.org_registry.allocation.stopped(&p.organization(),k))
            || self.enterprises.industry_daily_batches.get(&p.firm()).is_none_or(|n|*n<=0){return None}
        let stamp=p.production_payment_reference(day*DAY);
        if !tariff_shift_present(&self.ledger,p,day as u32,&stamp) || self.ledger.disputed(&stamp){return None}
        let market=&self.macro_economy;
        let node=market.local.get(center)?;
        let rate=node.paid_sector_work(day*DAY)[1].0.filter(|r|(1..=1_000_000).contains(r))?;
        let hours=PROCESS+ASSAY+LOAD;
        if !market.distillate_room(center,day,p.district_id,hours,inputs){return None}
        let from=market.distillate_station(center,inputs)?;
        let ready=day*DAY+LOAD*60;
        if self.transport.network().routing_node(center.strip_prefix("market:center:")?)!=Some(from.as_str())
            || self.market_unit_at(&from)!=Some(US){return None}
        let prices=INPUTS.map(|(g,n)|market.construction_input_quote(&p.polity,center,g,n).ok());
        let cost=[prices[0]?,prices[1]?,prices[2]?];
        if cost.iter().any(|v|!(1..=MAX_AMOUNT/100).contains(v)){return None}
        let q=Bid{day,firm:p.firm(),seller:p.organization(),account:p.account(),center:center.into(),shift:stamp,
            rate,cost,from,ready,customer:String::new(),to:String::new(),run:0,fare:0,handling:0,key:String::new()};
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let account=self.ledger.default_account(&q.firm)?;
        if account.account_id!=q.account || self.wages.unpaid_for(&q.account)>0
            || self.ledger.room_for_receipt(&worker)?<hours*rate || MAX_AMOUNT-node.receipts_due<q.material()
            || self.ledger.room_for_receipt(&Ledger::market_account_id(&market.markets()[US].id)).unwrap_or(MAX_AMOUNT)<q.material()
            || account.available-self.ledger.dividend_guard(&q.account,&q.firm)<q.outlay(){return None}
        Some(q)
    }
    fn fuel_funds(&self,owner:&str,firm:&str,key:&str,amount:i64)->bool{
        let Some(a)=self.ledger.default_account(firm) else{return false};
        let Some(o)=self.organization(owner) else{return false};
        if o.firm.as_deref()!=Some(firm) && !self.enterprises.lines.get(firm).is_some_and(|l|l.plant.organization()==owner){return false}
        let wage=o.terms.map_or(0,|t|t.hours.saturating_mul(t.wage_per_hour).saturating_mul(t.positions as i64).saturating_mul(28));
        let free=a.available.saturating_sub(self.ledger.dividend_guard(a.account_id,firm)).saturating_sub(wage);
        self.wages.unpaid_for(a.account_id)==0 && free>=amount && self.organization_operating(owner)
            && !self.org_registry.allocation.stopped(owner,key)
            && self.org_registry.allocation.split(owner,free,&[Claim::new(key,amount)])[0]>=amount
    }
    fn fill_bid(&mut self,mut q:Bid,owner:&str,local:&mut BTreeMap<String,LocalInputs>)->Option<(Bid,Plan)>{
        let b=&self.freight.trains;
        let e=b.engines.get(owner)?;
        let t=e.last?;
        let r=b.runs.get(&t)?;
        let lot=self.freight.lots.get(&r.lot)?;
        let route=self.freight.standing.get(&r.route)?;
        let FreightState::Sold{net_centimes,..}=lot.state else{return None};
        let need=diesel_kg(r.coal)?;
        if r.done.is_none() || r.back.is_none() || !b.fuel.room(owner) || route.manually_paused
            || route.owner.as_str()!=owner || e.account==q.account || !self.counter_open(owner)
            || !self.technology_known_by(owner,"steam_railway",q.day)
            || self.train_net(lot,net_centimes)?<=0 || self.market_unit_at(&e.home)?!=US
            || self.train_line(&r.edge,&e.home,&r.to).is_none()
            || need<=b.fuel.stored(owner) || need>STORE || saving(r.coal,need)<=0{return None}
        q.customer=owner.into();
        q.run=t;
        q.key=format!("trade:{}",lot.good);
        q.to=self.transport.network().routing_node(&e.home)?.to_owned();
        if q.from==q.to{return None}
        let d=self.administrative_opening.station_district(self.transport.network(),&q.to)?;
        let start=self.administrative_opening.station_district(self.transport.network(),&q.from)?;
        if self.fiscal_district_owner(d)?!=self.fiscal_district_owner(start)?
            || self.administration().get(start)?.contested{return None}
        q.handling=LOAD*self.macro_economy.local.get(&e.center)?.paid_sector_work(q.day*DAY)[1].0.filter(|r|(1..=1_000_000).contains(r))?;
        if !self.macro_economy.distillate_room(&e.center,q.day,d,LOAD,local.get_mut(&e.center)?){return None}
        let modes=ModeSet::only(TransportMode::Domestic).with(TransportMode::Rail);
        let p=self.transport.quote_service_from_origin(&q.from,&q.to,&q.from,modes,1,q.ready,Traffic::PlayerFreight).ok()?;
        if p.route().carrier_account_id.is_some() || p.route().legs.is_empty()
            || p.route().legs.iter().any(|s|s.prototype_only || self.transport.network().unit_at(&s.to)!=Some(US))
            || p.arrival_minute()>q.day*DAY+TERM*DAY{return None}
        q.fare=p.fare_centimes();
        if !(1..=MAX_AMOUNT/100).contains(&q.fare) || !self.fuel_funds(owner,&e.firm,&q.key,q.invoice())
            || !self.fuel_funds(&q.seller,&q.firm,"consumables",q.outlay())
            || self.ledger.room_for_receipt(&q.account)?<q.price(){return None}
        Some((q,p))
    }
    fn place_fuel_bid(&mut self,q:Bid,p:Plan,d:AdminId,input:&mut LocalInputs)->io::Result<bool>{
        let b=&self.freight.trains;
        let permit=[b.fuel.ready(&q.seller,&q,false),b.fuel.ready(&q.customer,&q,true)];
        if permit.iter().enumerate().any(|(i,p)|p.as_ref().is_some_and(|a|
            a.signer.as_ref().is_some_and(|s|s!=&self.player) ||
            if i==0{!self.player_directs(&q.seller)}else{!self.org_can_manage_standing_route(&q.customer,&self.player)})){
            return Ok(false)
        }
        let auto_buyer=!self.player_directs(&q.customer) && !self.org_can_manage_standing_route(&q.customer,&self.player)
            && self.freight.standing.get(&b.runs[&q.run].route).is_some_and(|r|r.merchant_misses.is_some());
        self.freight.trains.fuel.studies.entry(q.customer.clone()).or_insert_with(||q.clone());
        let e=&self.freight.trains.engines[&q.customer];
        if !self.technologies().contains_key(SUBJECT) || !self.technology_known_by(&q.customer,SUBJECT,q.day)
            || permit[0].is_none() && self.player_directs(&q.seller)
            || permit[1].is_none() && (!auto_buyer || !self.diesel_saves_money(&q.customer,q.invoice())){
            self.freight.trains.fuel.bids.insert(q.customer.clone(),q);
            return Ok(false)
        }
        let market=self.macro_economy.markets()[US].id.clone();
        let seller=Ledger::market_account_id(&market);
        let worker=self.ledger.opening_class_account(&q.center,0)?;
        let Ok(ticket)=self.transport.reserve_freight(p) else{return Ok(false)};
        let batch=q.batch(ticket);
        let rows=q.bills(ticket,&seller,&worker,&e.account);
        let legs:Vec<_>=rows.iter().map(|(id,from,to,n,k,reference)|PaymentLeg{
            id,from,to,amount:*n,kind:k,reference}).collect();
        let hold=format!("oil-unload:{ticket}");
        let ledger=&mut self.ledger;
        if ledger.reserve(&hold,&e.account,q.handling).is_err(){self.transport.finish(ticket);return Ok(false)}
        if let Err(error)=self.macro_economy.purchase_construction_inputs(US,&q.center,&INPUTS,|prices|{
            if prices!=q.cost.as_slice(){return Err(invalid("原油分馏单已变价"))}
            ledger.with_market_seller(&market,|l|l.batch_payment(&batch,&legs,q.day*DAY,&BTreeMap::new()))
        }){
            ledger.release(&hold,q.handling)?;
            self.transport.finish(ticket);
            return Err(error)
        }
        self.macro_economy.close_distillate_work(&q.center,q.day,d,PROCESS+ASSAY+LOAD,input);
        let a=&mut self.org_registry.allocation;
        a.observe_routes(&q.customer,&q.key,q.day,q.invoice());
        a.paid_route(&q.customer,&q.key,q.day,q.invoice()-q.handling);
        a.paid_route(&q.seller,"consumables",q.day,q.outlay());
        let b=&mut self.freight.trains.fuel;
        b.bids.remove(&q.customer);
        for (who,taken) in [&q.seller,&q.customer].into_iter().zip(&permit){
            if taken.is_some(){b.permits.remove(who);}
        }
        b.lots.insert(ticket,Lot{bid:q,permit,arrived:None,unloaded:None,spent:0,loss:None,draws:Vec::new()});
        Ok(true)
    }
    pub(in crate::formal_bootstrap) fn settle_distillate(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        if self.clock.current_date().year<1935{return Ok(())}
        self.unload_distillate(day,local)?;
        self.fit_diesel(day,local)?;
        let b=&mut self.freight.trains;
        b.fuel.bids.retain(|_,q|day-q.day<=TERM);
        b.fuel.permits.retain(|_,a|day-a.day<=TERM);
        if b.engines.is_empty(){return Ok(())}
        let owners=b.engines.keys().cloned().collect::<Vec<_>>();
        let sites=self.enterprises.industry_daily_batches.iter().filter(|(_,n)|**n>0)
            .filter_map(|(f,_)|self.enterprises.lines.get(f).map(|l|&l.plant))
            .filter(|p|p.polity==US && p.recipe=="oil_refinery")
            .map(|p|p.firm()).collect::<Vec<_>>();
        let mut occupied=BTreeSet::new();
        for firm in sites{
            let p=&self.enterprises.lines[&firm].plant;
            let d=p.district_id;
            let Ok(center)=self.credit_center(p) else{continue};
            if occupied.contains(&center){continue}
            let Some(inputs)=local.get_mut(&center) else{continue};
            let Some(q)=self.fuel_shift(p,&center,day,inputs) else{continue};
            for owner in &owners{
                let Some((offer,plan))=self.fill_bid(q.clone(),owner,local) else{continue};
                if self.place_fuel_bid(offer,plan,d,local.get_mut(&center).unwrap())?{occupied.insert(center.clone());break}
            }
        }
        Ok(())
    }
}
