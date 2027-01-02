//! Merchant-owned return working. Only a new spot booking can nominate the
//! engine. The original waybill still owns the cargo, duty and selling risk.
use super::*;
use super::super::{AdminId,MAX_AMOUNT,MINUTES_PER_DAY as DAY};
use crate::{formal_macro::LocalInputs,transport::{ModeSet,TransportMode}};
use serde::{Serialize,Deserialize};
use std::collections::BTreeSet;
#[path="trains/learning.rs"]
mod learning;
#[path="trains/works.rs"]
mod works;
#[path="trains/haulage.rs"]
mod haulage;
#[path="trains/fuel.rs"]
mod fuel;

const BUILD:[(&str,i64);4]=[("railway_equipment",1000),("steel",1000),("cement",2000),("lumber",4000)];
const FIT:i64=160;
const HOURS:i64=16;
const TERM:i64=28;
const TANK:i64=50_000;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(in crate::formal_bootstrap::freight) struct Trains{
    #[serde(skip_serializing_if="fuel::Fuel::empty")]
    fuel:fuel::Fuel,
    permits:BTreeMap<u64,Permit>,
    engines:BTreeMap<String,Engine>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    arrivals:BTreeMap<u64,String>,
    // Keep the first outgoing ticket per powered unit until a repeat is witnessed.
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    first_hauls:BTreeMap<String,u64>,
    runs:BTreeMap<u64,Run>, // outgoing ticket, not the lot's latest dispatch
    #[serde(skip)] crews:BTreeMap<u64,(i64,i64)>,
    #[serde(skip)] funds:BTreeMap<u64,i64>,
    #[serde(skip)] worked:BTreeMap<String,(AdminId,i64)>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit{owner:String,day:i64,limit:i64,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] diesel:bool}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Engine{
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    steam:bool,
    owner:String,firm:String,account:String,home:String,center:String,market:String,
    installed:i64,proof:u64,authorization:Option<Permit>,cost:[i64;4],rate:i64,
    litres:i64,water_day:i64,last:Option<u64>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run{
    #[serde(default,skip_serializing_if="Option::is_none")] diesel:Option<fuel::Draw>,
    owner:String,route:u64,lot:u64,day:i64,authorization:Option<Permit>,
    edge:String,to:String,metres:i64,coal:i64,rate:i64,goods:[i64;2],
    water_before:i64,pub(super) back_limit:i64,back:Option<Empty>,done:Option<i64>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty{ticket:u64,fare:i64}
fn direct(p:&Plan)->Option<&str>{
    let [l]=p.route().legs.as_slice() else{return None};
    (l.mode==TransportMode::Rail && !l.prototype_only).then_some(&l.segment_id)
}
fn litres(d:AdminId)->Option<i64>{
    let mm=crate::resource_geography::district_natural_traits(d)?.annual_precipitation_mm?;
    // Dedicated 4,000 m² shed roof. Mean daily precipitation; no town water.
    (mm.is_finite() && mm>0.).then_some(((mm as f64*4000./365.).floor() as i64).min(TANK))
}
fn coal(metres:i64,grams:u64)->Option<i64>{
    // steam_freight_profiles_1900 freight_network: 489 kg per 3000 t km.
    // An 18 t railway-equipment set moves twice; only once with the load.
    let work=(36_000_000i128+i128::from(grams))*i128::from(metres)*489;
    let n=i64::try_from((work+2_999_999_999_999)/3_000_000_000_000).ok()?;
    (1..=TANK/6).contains(&n).then_some(n)
}
impl Engine{
    fn id(&self)->String{
        let a=self.authorization.as_ref().map_or_else(||"auto".into(),|p|format!("{}:{}",p.day,p.limit));
        let kind=if self.steam{"steam"}else{"shed"};
        format!("train-{kind}:{}:{}:{}:{a}",self.firm,self.installed,self.proof)
    }
    fn cost(&self)->i64{self.rate*FIT+self.cost.iter().sum::<i64>()}
}
impl Run{
    fn cost(&self)->i64{self.rate*HOURS+self.goods.iter().sum::<i64>()}
    fn items(&self)->[(&'static str,i64);2]{if self.diesel.is_some(){[("industrial_chemicals",1),("machinery",2)]}else{[("coal",self.coal),("machinery",1)]}}
    fn water(&self)->i64{if self.diesel.is_some(){0}else{self.coal.saturating_mul(6)}}
    fn oil_cost(&self)->i64{self.diesel.as_ref().map_or(0,|d|d.price)}
    pub(super) fn bills<'a>(&self,tx:&'a [String;3],payer:&'a str,seller:&'a str,worker:&'a str,center:&'a str)->[PaymentLeg<'a>;3]{
        [PaymentLeg{id:&tx[0],from:payer,to:seller,amount:self.goods[0],kind:"goods",reference:self.items()[0].0},
         PaymentLeg{id:&tx[1],from:payer,to:seller,amount:self.goods[1],kind:"goods",reference:"machinery"},
         PaymentLeg{id:&tx[2],from:payer,to:worker,amount:HOURS*self.rate,kind:"wage",reference:center}]
    }
    pub(super) fn ids(&self,t:u64)->[String;3]{
        let a=self.authorization.as_ref().map_or_else(||"auto".into(),|p|format!("{}:{}",p.day,p.limit));
        let a=self.diesel.as_ref().map_or_else(||a.clone(),|d|format!("{a}:{}",d.stamp()));
        [self.items()[0].0,"machinery","wage"].map(|g|format!("express:{t}:{}:{}:{}:{}:{}:{}:{a}:{g}",
            self.route,self.edge,self.metres,self.coal,self.water_before,self.back_limit))
    }
}
impl Trains{
    // Only residual cash can fund optional traction. A fixed order and every
    // competing spot award keep their full first-round allocation.
    pub(super) fn fund(&mut self,book:&AllocationBook,owner:&str,cash:i64,lines:&[Offer],grants:&[i64],
        weekly:bool,standing:&BTreeMap<u64,super::super::logistics::StandingRoute>){
        let free=cash.saturating_sub(grants.iter().sum::<i64>());
        if free<=0 || self.crews.is_empty(){return}
        for ((desk,o,key,_,bill),grant) in lines.iter().zip(grants){
            let Some(route)=o.terms.standing_route else{continue};
            if desk.is_some() || grant<bill || !self.crews.contains_key(&route)
                || standing[&route].merchant_misses.is_some()!=weekly {continue}
            let extra=book.split(owner,free,&[Claim::new(key,free)])[0];
            self.funds.insert(route,grant.saturating_add(extra));
            break
        }
    }
    pub(super) fn owned(&self,l:&FreightLot,payer:&str)->bool{
        l.dispatches.first().and_then(|leg|self.runs.get(&leg.reservation_id)).is_some_and(|r|r.lot==l.id
            && self.engines.get(&r.owner).is_some_and(|e|e.firm==l.owner && e.account==payer))
    }
    pub(in crate::formal_bootstrap::freight) fn empty(&self)->bool{self.engines.is_empty() && self.permits.is_empty() && self.runs.is_empty() && self.arrivals.is_empty() && self.first_hauls.is_empty() && self.fuel.empty()}
    pub(in crate::formal_bootstrap::freight) fn returns(&self)->impl Iterator<Item=u64>+'_{
        self.runs.values().filter(|r|r.done.is_none()).filter_map(|r|Some(r.back.as_ref()?.ticket))
            .chain(self.fuel.moving())
    }
    pub(in crate::formal_bootstrap::freight) fn kind(&self,t:u64)->&'static str{
        if self.runs.contains_key(&t){"transport_refund"}else{"freight"}
    }
    pub(in crate::formal_bootstrap::freight) fn pins(&self)->impl Iterator<Item=u64>+'_{
        self.engines.values().flat_map(|e|[Some(e.proof),e.last.and_then(|t|self.runs.get(&t)).map(|r|r.lot)].into_iter().flatten())
            .chain(self.fuel.proofs().filter_map(|t|self.runs.get(&t).map(|r|r.lot)))
            .chain(self.first_hauls.values().filter_map(|t|self.runs.get(t).map(|r|r.lot)))
    }
    pub(in crate::formal_bootstrap::freight) fn retain(&mut self,lots:&BTreeMap<u64,FreightLot>,live:&mut crate::formal_ledger::Retention){
        self.fuel.retain(&self.engines,live);
        for e in self.engines.values(){
            let id=e.id();
            live.ids.insert(format!("{id}:wage"));
            live.ids.extend(BUILD.map(|(g,_)|format!("{id}:{g}")));
        }
        self.runs.retain(|&t,r|{
            if !lots.contains_key(&r.lot){return false}
            live.ids.extend(r.ids(t));
            if let Some(b)=&r.back{live.ids.insert(format!("transport:fare:{}",b.ticket));}
            true
        });
    }
}
impl InitialWorld{
    /// FreightState retains the signed invoice margin. For an owned engine
    /// reverse only an actual credit. An empty ticket replaces its hold.
    pub(super) fn train_net(&self,l:&FreightLot,base:i64)->Option<i64>{
        let Some(leg)=l.dispatches.first() else{return Some(base)};
        let t=leg.reservation_id;
        let Some(r)=self.freight.trains.runs.get(&t) else{return Some(base)};
        let e=self.freight.trains.engines.get(&r.owner)?;
        let ledger=&self.ledger;
        let credit=format!("transport:carrier:{t}");
        if r.ids(t).iter().any(|id|ledger.disputed(id)) || ledger.disputed(&credit)
            || ledger.disputed(&format!("transport:fare:{t}")){return None}
        if r.diesel.as_ref().is_some_and(|d|!self.freight.trains.fuel.clean_draw(d,ledger)){return None}
        let mut result=base.checked_sub(r.cost())?.checked_sub(r.oil_cost())?;
        if leg.landed.as_deref().and_then(|p|self.transport.network().routing_node(p))==self.transport.network().routing_node(&r.to){
            if leg.refund_centimes!=0 || !ledger.has_payment(&credit,TRANSPORT_ACCOUNT,&e.account,leg.fare_centimes,
                "transport_refund",&format!("transport:{t}")){return None}
            result=result.checked_add(leg.fare_centimes)?;
            let amount=if let Some(back)=&r.back{
                let id=format!("transport:fare:{}",back.ticket);
                if ledger.disputed(&id) || !ledger.has_payment(&id,&e.account,TRANSPORT_ACCOUNT,back.fare,
                    "transport_fare",&format!("transport:{}",back.ticket)){return None}
                back.fare
            }else{
                let a=ledger.default_account(&e.firm)?;
                let key=format!("train-return:{t}");
                let n=ledger.account_holds(&a).find_map(|(k,n)|(k==key).then_some(n))?;
                if n!=r.back_limit{return None}
                n
            };
            result=result.checked_sub(amount)?;
        }
        Some(result)
    }
    pub fn merchant_train_margin(&self,id:u64)->Option<(Option<i64>,bool)>{
        let l=self.freight.lots.get(&id).filter(|l|self.can_manage_lot(l))?;
        let FreightState::Sold{net_centimes,..}=l.state else{return None};
        let r=self.freight.trains.runs.get(&l.dispatches.first()?.reservation_id)?;
        Some((self.train_net(l,net_centimes),r.done.is_none()))
    }
    fn charge_train_shift(&mut self,id:u64,center:&str,hours:i64,paid:i64,held:i64)->io::Result<()>{
        let route=&self.freight.standing[&id];
        let owner=route.owner.as_str();
        let place=&self.organization(owner).ok_or_else(||invalid("缺承运主体"))?.place;
        let d=self.administrative_opening.station_district(self.transport.network(),place).ok_or_else(||invalid("缺专班车站"))?;
        let day=self.clock.current_day();
        let key=format!("trade:{}",route.request.good);
        let book=&mut self.org_registry.allocation;
        book.observe_routes(owner,&key,day,paid+held);
        book.paid_route(owner,&key,day,paid);
        self.freight.trains.worked.insert(center.into(),(d,hours));
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn close_train_shifts(&mut self,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let day=self.clock.current_day();
        let b=&mut self.freight.trains;
        b.crews.clear();
        b.funds.clear();
        for (center,(d,n)) in std::mem::take(&mut b.worked){
            let input=local.get_mut(&center).ok_or_else(||invalid("缺专班劳力池"))?;
            let budget=input.resources.district_budget(d).ok_or_else(||invalid("缺专班工时"))?;
            let node=self.macro_economy.local.get_mut(&center).ok_or_else(||invalid("缺专班市场"))?;
            let free=(input.hours-node.worked_hours)*input.classes[0].clamp(0.,1.);
            if !(*budget>=n as f64 && free>=n as f64){return Err(invalid("专班工时超额"))}
            // Service hours, as for roads, reduce labour available to other
            // uses; do not also add them to the plant production numerator.
            input.hours-=n as f64; *budget-=n as f64;
            let shifts=((free-n as f64)/8.).floor().min(8.) as u8;
            node.unplaced_shift=(shifts>0).then_some((day,8*shifts));
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn validate_trains(&self)->io::Result<()>{
        self.validate_train_lessons()?;
        self.validate_diesel_origins()?;
        let b=&self.freight.trains;
        if b.empty(){return Ok(())}
        let day=self.clock.current_day();
        let now=self.clock.snapshot().total_minutes;
        let net=self.transport.network();
        let l=&self.ledger;
        let permit=|a:&Option<Permit>,owner:&str,at:i64,sum:i64|a.as_ref().is_none_or(|p|
            p.owner==owner && p.day>=0 && p.day<at && at-p.day<=TERM && matches!(p.limit,5000|50000) && p.limit>=sum);
        for (&id,p) in &b.permits{
            if id==0 || id>self.freight.standing_sequence || p.day<0 || p.day>day || day-p.day>TERM
                || !matches!(p.limit,5000|50000) || self.organization(&p.owner).is_none()
                || p.diesel && !self.installed_diesel_before(&p.owner,p.day+1)
                || self.freight.standing.get(&id).is_some_and(|r|r.owner.as_str()!=p.owner || r.merchant_misses.is_some()){
                return Err(invalid("机车专班签令无效"))
            }
        }
        for (owner,e) in &b.engines{
            let proof=self.freight.lots.get(&e.proof).ok_or_else(||invalid("车棚原定期货票缺失"))?;
            let id=e.id();
            let worker=l.opening_class_account(&e.center,0)?;
            let seller=Ledger::market_account_id(&e.market);
            let wage=format!("{id}:wage");
            if owner!=&e.owner || e.installed<=0 || !(e.installed..=day).contains(&e.water_day)
                || e.steam && !self.technology_known_by(owner,"steam_railway",e.installed)
                || !(0..=TANK).contains(&e.litres) || !(1..=1_000_000).contains(&e.rate)
                || e.cost.iter().any(|&n|!(1..=MAX_AMOUNT).contains(&n))
                || e.authorization.as_ref().is_some_and(|p|p.diesel)
                || !permit(&e.authorization,owner,e.installed,e.cost()) || proof.owner!=e.firm || proof.origin!=e.home
                || proof.arbitrage.as_ref().and_then(|o|o.standing_owner.as_ref()).is_none_or(|o|o.as_str()!=owner)
                || proof.dispatches.len()!=1 || !matches!(&proof.state,FreightState::Sold{destination,net_centimes,..}
                    if *net_centimes>0 && l.payment_minute(&format!("sale:{}",proof.sale_reference(destination,net))).is_some_and(|m|m<=e.installed*DAY))
                || l.default_account(&e.firm).is_none_or(|a|a.account_id!=e.account) || !l.is_carrier_account(&e.account)
                || l.payment_minute(&wage)!=Some(e.installed*DAY)
                || !l.has_payment(&wage,&e.account,&worker,e.rate*FIT,"wage",&e.home)
                || BUILD.iter().zip(e.cost).any(|((g,_),amount)|!l.has_payment(&format!("{id}:{g}"),&e.account,&seller,amount,"goods",g))
                || e.last.is_some_and(|t|b.runs.get(&t).is_none_or(|r|&r.owner!=owner)){
                return Err(invalid("车棚工料、授权或前批销货凭证无效"))
            }
            let d=self.administrative_opening.station_district(net,&e.home).ok_or_else(||invalid("车棚站址缺失"))?;
            let rain=litres(d).ok_or_else(||invalid("车棚降水资料缺失"))?;
            let (start,left)=e.last.map_or((e.installed,0),|t|{let r=&b.runs[&t];(r.day,r.water_before.saturating_sub(r.water()))});
            if start<e.installed || start>e.water_day || e.litres!=left.saturating_add((e.water_day-start).min(TANK)*rain).min(TANK){
                return Err(invalid("车棚储水与给水凭证不符"))
            }
        }
        let mut seen=BTreeSet::new();
        let mut shifts=BTreeSet::new();
        for (&t,r) in &b.runs{
            let e=b.engines.get(&r.owner).ok_or_else(||invalid("铁路专班无车组"))?;
            let lot=self.freight.lots.get(&r.lot).ok_or_else(||invalid("铁路专班无货"))?;
            let leg=lot.dispatches.first().ok_or_else(||invalid("铁路专班缺发运"))?;
            let segment=net.segment(&r.edge).ok_or_else(||invalid("铁路专班区间消失"))?;
            let a=net.routing_node(&e.home);
            let z=net.routing_node(&r.to);
            let g=self.macro_economy.freight_mass(&lot.good)?.grams_milli(lot.purchase_quantity())?;
            let worker=l.opening_class_account(&e.center,0)?;
            let seller=Ledger::market_account_id(&e.market);
            let tx=r.ids(t);
            let hold=format!("train-return:{t}");
            let reserved=l.default_account(&e.firm).and_then(|account|
                l.account_holds(&account).find_map(|(id,n)|(id==hold).then_some(n)));
            if reserved!=(r.back.is_none() && r.done.is_none()).then_some(r.back_limit){
                return Err(invalid("返空限额与专班未付余额不符"))
            }
            if r.day<=e.installed || r.day>day || e.last.is_none_or(|v|v<t) || !shifts.insert((&r.owner,r.day))
                || r.done.is_none() && e.last!=Some(t) || r.done.is_some_and(|v|v<r.day*DAY || v>now)
                || leg.reservation_id!=t || leg.carrier_account_id.as_deref()!=Some(&e.account)
                || lot.owner!=e.firm || lot.origin!=e.home || net.routing_node(&leg.to)!=z
                || lot.arbitrage.as_ref().is_none_or(|c|c.standing_route!=Some(r.route) || c.standing_owner.as_ref().is_none_or(|o|o.as_str()!=r.owner))
                || a==z || !segment.bidirectional || segment.prototype_only || segment.mode!=TransportMode::Rail
                || ![a,z].iter().all(|&p|p==Some(segment.from.as_str()) || p==Some(segment.to.as_str()))
                || !(1..=50_000_000).contains(&r.metres) || coal(r.metres,g)!=Some(r.coal)
                || !(r.water()..=TANK).contains(&r.water_before) || !(1..=1_000_000).contains(&r.rate)
                || !(1..=MAX_AMOUNT).contains(&r.back_limit) || r.goods.iter().any(|&n|!(1..=MAX_AMOUNT).contains(&n))
                || !permit(&r.authorization,&r.owner,r.day,r.cost()+r.back_limit)
                || r.bills(&tx,&e.account,&seller,&worker,&e.center).iter().any(|p|
                    l.payment_minute(p.id)!=Some(r.day*DAY) || !l.has_payment(p.id,p.from,p.to,p.amount,p.kind,p.reference))
                || leg.landed.is_none() && (r.done.is_some() || r.back.is_some() || self.transport.plan(t).is_none_or(|p|direct(p)!=Some(&r.edge)))
                || r.done.is_some() && (leg.landed.as_deref().and_then(|s|net.routing_node(s))==z)!=r.back.is_some(){
                return Err(invalid("专班机车、线路、工料或货票不符"))
            }
            if let Some(back)=&r.back{
                let id=back.ticket;
                let fare=format!("transport:fare:{id}");
                if id<=t || !seen.insert(id) || !(1..=r.back_limit).contains(&back.fare)
                    || leg.landed.as_deref().and_then(|s|net.routing_node(s))!=z
                    || !l.has_payment(&fare,&e.account,TRANSPORT_ACCOUNT,back.fare,"transport_fare",&format!("transport:{id}"))
                    || l.payment_minute(&fare).is_none_or(|m|m<r.day*DAY || m>r.done.unwrap_or(now))
                    || l.payment(&format!("transport:refund:{id}")).is_some() || self.freight.moving.contains_key(&id)
                    || if r.done.is_some(){self.transport.plan(id).is_some()}else{
                        self.transport.traffic(id)!=Some(Traffic::PlayerFreight) || self.transport.plan(id).is_none_or(|p|
                            direct(p)!=Some(&r.edge) || Some(p.route().from.as_str())!=z || Some(p.route().to.as_str())!=a
                            || p.load_units()!=1 || p.fare_centimes()!=back.fare || p.route().carrier_account_id.is_some())
                    }{return Err(invalid("专班返空票或付款不符"))}
            }
        }
        self.validate_fuel()?;
        self.valid_diesel_equipment()?;
        self.validate_metered_oil()?;
        self.validate_first_hauls()
    }
    pub(super) fn depart_train(&mut self,t:u64,r:Run,unit:&str,center:&str)->io::Result<()>{
        self.charge_train_shift(r.route,center,HOURS,r.cost(),r.back_limit)?;
        for ((g,n),cost) in r.items().into_iter().zip(r.goods){
            self.macro_economy.withdraw_paid_bunker(unit,center,g,n,cost);
        }
        let b=&mut self.freight.trains;
        let e=b.engines.get_mut(&r.owner).expect("paid locomotive");
        e.litres-=r.water();
        if let Some(d)=&r.diesel{b.fuel.consume(t,d,&r.ids(t)[2]);}
        e.last=Some(t);
        b.crews.remove(&r.route);
        b.permits.remove(&r.route);
        b.runs.insert(t,r);
        Ok(())
    }
    pub(in crate::formal_bootstrap::freight) fn settle_train_returns(&mut self)->io::Result<()>{
        let now=self.clock.snapshot().total_minutes;
        let active=self.freight.trains.engines.values().filter_map(|e|e.last)
            .filter(|t|self.freight.trains.runs[t].done.is_none()).collect::<Vec<_>>();
        for t in active{
            let r=&self.freight.trains.runs[&t];
            let e=&self.freight.trains.engines[&r.owner];
            let net=self.transport.network();
            if let Some(b)=&r.back{
                let id=b.ticket;
                if let Some(place)=self.transport.completed(id){
                    if net.routing_node(place)!=net.routing_node(&e.home){return Err(invalid("返空专班终点不符"))}
                    self.transport.finish(id);
                    self.freight.trains.runs.get_mut(&t).unwrap().done=Some(now);
                    self.compare_steam_repair(t,now);
                }else if let Some(place)=self.transport.held(id){
                    if net.routing_node(place)!=net.routing_node(&r.to){return Err(invalid("返空专班滞留站不符"))}
                    let unused=self.transport.unused_fare(id).ok_or_else(||invalid("缺返空退费明细"))?;
                    if unused!=b.fare{return Err(invalid("直达返空退费与票价不符"))}
                    let firm=e.firm.clone();
                    self.refund_passage(&firm,unused,id)?;
                    let e=&self.freight.trains.engines[&self.freight.trains.runs[&t].owner];
                    self.ledger.reserve(&format!("train-return:{t}"),&e.account,unused)?;
                    self.transport.finish(id);
                    self.freight.trains.runs.get_mut(&t).unwrap().back=None;
                }
                continue
            }
            let Some(at)=self.freight.lots[&r.lot].dispatches[0].landed.as_deref() else{continue};
            // If the outgoing dispatch was held at origin no empty return is
            // due. The customer may still rebook the cargo on ordinary terms.
            if net.routing_node(at)==net.routing_node(&e.home){
                self.ledger.release(&format!("train-return:{t}"),r.back_limit)?;
                self.freight.trains.runs.get_mut(&t).unwrap().done=Some(now);
                continue
            }
            if net.routing_node(at)!=net.routing_node(&r.to) || self.train_line(&r.edge,&e.home,&r.to).is_none(){continue}
            let Ok(p)=self.transport.quote_service_from_origin(&r.to,&e.home,&r.to,ModeSet::only(TransportMode::Rail),
                1,now,Traffic::PlayerFreight) else{continue};
            let fare=p.fare_centimes();
            if direct(&p)!=Some(&r.edge) || fare!=r.back_limit
                || self.ledger.default_account(&e.firm).is_none_or(|a|a.account_id!=e.account){continue}
            let firm=e.firm.clone();
            let account=e.account.clone();
            let owner=r.owner.clone();
            let key=format!("trade:{}",self.freight.lots[&r.lot].good);
            let Ok(ticket)=self.transport.reserve_freight(p) else{continue};
            let hold=format!("train-return:{t}");
            self.ledger.release(&hold,fare)?;
            if self.pay_passage(&firm,fare,ticket).is_err(){
                self.transport.finish(ticket);self.ledger.reserve(&hold,&account,fare)?;continue
            }
            self.org_registry.allocation.paid_route(&owner,&key,self.clock.current_day(),fare);
            self.freight.trains.runs.get_mut(&t).unwrap().back=Some(Empty{ticket,fare});
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn train_choices(&self,owner:&str)->Vec<(String,String)>{
        let mut rows=self.fuel_choices(owner);
        if !self.org_can_manage_standing_route(owner,&self.player){return rows}
        self.kit_choices(owner,&mut rows);
        let b=&self.freight.trains;
        if let Some(e)=b.engines.get(owner){
            rows.push((String::new(),format!("{} 车棚 · 已付 {} 分 · 存水 {} 升（年均雨量折算）",e.home,e.cost(),e.litres)));
            if let Some(t)=e.last{
                let r=&b.runs[&t];
                let state=if r.done.is_some(){"已回库"}else if r.back.is_some(){"返空在途"}
                    else if self.freight.lots[&r.lot].dispatches[0].landed.is_none(){"重车在途"}else{"待返空"};
                let burn=r.diesel.as_ref().map_or_else(||format!("煤 {} 公斤、水 {} 升",r.coal,r.water()),|d|
                    format!("油 {} 公斤（已购 {} 分），加油 {} 分钟，预计较蒸汽早到 {} 分钟",d.kg(),d.price,d.minutes(),d.earlier));
                rows.push((String::new(),format!("货单 {} → {} · {} 米 · 往返{burn}，另付班费及耗材 {} 分，返空 {} · {state}",
                    r.lot,r.to,r.metres,r.cost(),r.back.as_ref().map_or_else(||format!("限 {} 分",r.back_limit),|x|format!("实付 {} 分",x.fare)))));
            }
        }
        for (&id,r) in &self.freight.standing{
            if r.owner.as_str()!=owner || r.merchant_misses.is_some(){continue}
            if b.permits.contains_key(&id){rows.push((format!("{id}:0"),format!("撤回路线 {id} 下次专班授权 · 在途仍按原票返空")));continue}
            if !b.engines.contains_key(owner) && !self.technology_known_by(owner,"steam_railway",self.clock.current_day()){continue}
            if r.manually_paused || self.train_proof(id).is_none() || crate::formal_macro::cold_chain::limits(&r.request.good).is_some(){continue}
            let label=if b.engines.contains_key(owner){"开一往返班"}else{"购一车组及给水棚，原班照行，积水后开一往返班"};
            let limit=if b.engines.contains_key(owner){5000}else{50000};
            if self.diesel_ready(owner,self.clock.current_day()+1){
                rows.push((format!("oil:{id}:{limit}"),format!("路线 {id} · 柴电往返一次 · 领已购油，修料2毫套、清洗料1公斤，16工时及返空 · 28日限新增 {limit} 分，须同线更早到达")));
            }
            rows.push((format!("{id}:{limit}"),format!("路线 {id} · {} → {} · {label} · 28日，各笔上限 {limit} 分 · 仅双向直达铁路，完运冲回原票，返空另付一槽",r.request.good,r.request.destination)));
        }
        rows
    }
    pub(in crate::formal_bootstrap) fn sign_train(&mut self,o:&str,key:&str)->io::Result<()>{
        if !self.train_choices(o).iter().any(|(k,_)|k==key && !k.is_empty()){return Err(invalid("专班授权或定期委运已变"))}
        if key.starts_with("fuel:"){return self.sign_fuel(o,key)}
        if let Some(cap)=key.strip_prefix("kit:"){return self.sign_kit(o,cap)}
        let diesel=key.starts_with("oil:");
        let key=key.strip_prefix("oil:").unwrap_or(key);
        let (id,n)=key.split_once(':').unwrap();
        let id=id.parse().unwrap();let limit=n.parse().unwrap();
        let book=&mut self.freight.trains;
        if limit==0{book.permits.remove(&id);}
        else{book.permits.insert(id,Permit{owner:o.into(),day:self.clock.current_day(),limit,diesel});}
        Ok(())
    }
    // Observe residual labour only after normal production and resident
    // settlement. Unfunded requests do not withhold labour at any time.
    pub(in crate::formal_bootstrap) fn reserve_trains(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        let b=&mut self.freight.trains;
        b.crews.clear();
        b.funds.clear();
        b.permits.retain(|_,p|day-p.day<=TERM);
        let mut seen=BTreeSet::new();
        for (&id,r) in &self.freight.standing{
            let owner=r.owner.as_str();
            if seen.contains(owner) || self.train_permit(id,day).is_none() || self.train_proof(id).is_none(){continue}
            let Some(l)=r.latest_lot.and_then(|v|self.freight.lots.get(&v)) else{continue};
            let Some(d)=self.administrative_opening.station_district(self.transport.network(),&l.origin) else{continue};
            let Some(mm)=litres(d).filter(|&n|n>0) else{continue};
            let Some(center)=self.administrative_market_book().and_then(|b|b.districts.get(&d)).map(|p|p.0.clone()) else{continue};
            let Some(rate)=self.macro_economy.local.get(&center).and_then(|c|c.paid_sector_work(day*DAY)[1].0)
                .filter(|n|(1..=1_000_000).contains(n)) else{continue};
            let Some(input)=local.get_mut(&center) else{continue};
            let Some(hours)=input.resources.district_budget(d) else{continue};
            let b=&mut self.freight.trains;
            let n=if let Some(e)=b.engines.get_mut(owner){
                if e.home!=l.origin || e.center!=center || e.last.is_some_and(|t|b.runs[&t].done.is_none()){continue}
                if day>e.water_day{
                    e.litres=(e.litres+(day-e.water_day).min(TANK)*mm).min(TANK);
                    e.water_day=day;
                }
                HOURS
            }else{FIT};
            let node=&self.macro_economy.local[&center];
            let free=(input.hours-node.worked_hours)*input.classes[0].clamp(0.,1.);
            if !(free.min(*hours)>=n as f64 && input.classes[0]*input.people>=n as f64/8.){continue}
            b.crews.insert(id,(day,rate));
            seen.insert(owner.to_owned());
        }
    }
    fn build_train(&mut self,e:Engine)->io::Result<()>{
        let id=e.id();
        let payer=&e.account;
        let worker=self.ledger.opening_class_account(&e.center,0)?;
        let seller=Ledger::market_account_id(&e.market);
        let wage=format!("{id}:wage");
        let ids=BUILD.map(|(g,_)|format!("{id}:{g}"));
        let unit=self.macro_economy.local[&e.center].unit.clone();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&e.center,&BUILD,|prices|{
            if prices!=e.cost.as_slice(){return Err(invalid("蒸汽车组与给水棚工料变价"));}
            let mut legs=vec![PaymentLeg{id:&wage,from:payer,to:&worker,amount:e.rate*FIT,kind:"wage",reference:&e.home}];
            for ((key,(g,_)),&amount) in ids.iter().zip(BUILD).zip(prices){
                legs.push(PaymentLeg{id:key,from:payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&e.market,|l|l.batch_payment(&id,&legs,e.installed*DAY,&BTreeMap::new()))
        })?;
        self.freight.trains.engines.insert(e.owner.clone(),e);
        Ok(())
    }
    pub(super) fn prepare_train(&mut self,m:&Merchant,o:&mut Order)->Option<(Run,String)>{
        let id=o.terms.standing_route?;
        let day=self.clock.current_day();
        let (at,rate)=*self.freight.trains.crews.get(&id)?;
        if at!=day || !self.ledger.is_carrier_account(&m.party.account){return None}
        let authorization=self.train_permit(id,day)?;
        let proof=self.train_proof(id)?;
        let owner=m.party.org.as_str();
        let center=&o.funding.supplier.stock;
        let unit=&o.funding.supplier.unit;
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let edge=direct(&o.plan)?.to_owned();
        let to=o.plan.route().to.clone();
        let (d,metres)=self.train_line(&edge,&m.place,&to)?;
        if &self.administrative_market_book()?.districts.get(&d)?.0!=center || self.macro_economy.local.get(center)?.unit!=*unit
            || self.freight.lots[&proof].owner!=m.party.firm || o.premium!=0{return None}
        let grams=self.macro_economy.freight_mass(&o.good).ok()?.grams_milli(o.quantity).ok()?;
        let kg=coal(metres,grams)?;
        let mut water=kg*6;
        // Baldwin (1934 p. 8) evaporation estimate: 6 L/kg. Haggas (1880
        // p. 10) 450 gallons/min rounded down to 1,700 L/min in game.
        // A separate coal chute is modelled at 100 kg/min, sequentially.
        let delay=(water+1699)/1700+(kg+99)/100;
        let modes=ModeSet::only(TransportMode::Rail);
        let now=self.clock.snapshot().total_minutes;
        let mut out=self.transport.quote_service_from_origin(&m.place,&to,&m.place,modes,o.plan.load_units(),now+delay,Traffic::PlayerFreight).ok()?;
        let mut diesel=None;
        if authorization.as_ref().is_none_or(|p|p.diesel) && self.diesel_ready(owner,day){
            if let Some(mut d)=self.freight.trains.fuel.draw(owner,kg,day,&self.ledger){
                if let Ok(fast)=self.transport.quote_service_from_origin(&m.place,&to,&m.place,modes,o.plan.load_units(),now+d.minutes(),Traffic::PlayerFreight){
                    let saved=out.arrival_minute()-fast.arrival_minute();
                    let e=&self.freight.trains.engines[owner];
                    let saving=self.macro_economy.construction_input_quote(unit,center,"coal",kg).ok()
                        .zip(self.macro_economy.construction_input_quote(unit,center,"machinery",1).ok())
                        .zip(self.macro_economy.construction_input_quote(unit,center,"industrial_chemicals",1).ok())
                        .is_some_and(|((coal,service),wash)|coal>d.price+service+wash);
                    if direct(&out)==Some(&edge) && direct(&fast)==Some(&edge) && fast.fare_centimes()==out.fare_centimes()
                        && (1..=480).contains(&saved) && (e.litres<water || saving || authorization.is_some()){
                        d.earlier=saved;
                        diesel=Some(d);
                        water=0;
                        out=fast;
                    }
                }
            }
        }
        if authorization.as_ref().is_some_and(|a|a.diesel!=diesel.is_some()){return None}
        if direct(&out)!=Some(&edge) || out.fare_centimes()!=o.plan.fare_centimes()
            || (out.arrival_minute()<=self.spot_cutoff())!=(o.plan.arrival_minute()<=self.spot_cutoff()){return None}
        let back=self.transport.quote_service_from_origin(&to,&m.place,&to,modes,1,out.arrival_minute(),Traffic::PlayerFreight).ok()?;
        if direct(&back)!=Some(&edge) || back.fare_centimes()<=0 || back.arrival_minute()-now>8*60{return None}
        let mut r=Run{owner:owner.into(),route:id,lot:self.freight.next_id().ok()?,day,authorization,diesel,
            edge,to,metres,coal:kg,rate,goods:[0;2],water_before:0,back_limit:back.fare_centimes(),back:None,done:None};
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let seller=Ledger::market_account_id(&market);
        let room=self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT);
        if self.freight.trains.worked.contains_key(center){return None}
        let granted=*self.freight.trains.funds.get(&id)?;
        let free=self.ledger.default_account(&m.party.firm)?.available.min(granted).checked_sub(o.landed().ok()?)?;
        let mut due=self.macro_economy.local[center].receipts_due.checked_add(o.ask.amount_centimes)?;
        for ((g,q),v) in r.items().into_iter().zip(&mut r.goods){
            *v=self.macro_economy.consignment_bunker_quote(unit,center,g,q,unit,center,&o.good,o.quantity,o.ask.amount_centimes).filter(|&n|n>0)?;
            due=due.checked_add(*v)?;
        }
        let extra=r.cost()+r.back_limit;
        let limit=r.authorization.as_ref().map_or(free,|p|p.limit.min(free));
        let benefit=out.fare_centimes()-extra-r.oil_cost();
        if extra>limit || due>MAX_AMOUNT || room<o.ask.amount_centimes+r.goods.iter().sum::<i64>()
            || o.profit+benefit<self.freight.standing[&id].request.minimum_margin_centimes.max(1)
            || r.authorization.is_none() && benefit<=0{return None}
        let Some(e)=self.freight.trains.engines.get(owner) else{
            let mut e=Engine{steam:true,owner:owner.into(),firm:m.party.firm.clone(),account:m.party.account.clone(),home:m.place.clone(),
                center:center.clone(),market,installed:day,proof,authorization:r.authorization,rate,cost:[0;4],litres:0,water_day:day,last:None};
            for ((g,q),v) in BUILD.into_iter().zip(&mut e.cost){
                *v=self.macro_economy.consignment_bunker_quote(unit,center,g,q,unit,center,&o.good,o.quantity,o.ask.amount_centimes).filter(|&n|n>0)?;
                due=due.checked_add(*v)?;
            }
            if e.cost()>limit || due>MAX_AMOUNT || room<o.ask.amount_centimes+e.cost()
                || self.ledger.room_for_receipt(&worker)?<FIT*rate
                || e.authorization.is_none() && (e.cost()>benefit.saturating_mul(52) || e.cost()>free/4){return None}
            // This consignment still travels on its quoted service. The new
            // locomotive must first collect water for a subsequent order.
            let cost=e.cost();
            self.build_train(e).ok()?;
            self.charge_train_shift(id,center,FIT,cost,0).expect("registered paid train site");
            return None
        };
        if e.home!=m.place || e.account!=m.party.account || e.center!=*center || e.market!=market
            || e.installed>=day || e.litres<water || self.ledger.room_for_receipt(&worker)?<HOURS*rate
            || e.last.is_some_and(|t|self.freight.trains.runs[&t].done.is_none())
            || BUILD.iter().any(|(g,_)|self.ledger.disputed(&format!("{}:{g}",e.id()))){return None}
        r.water_before=e.litres;
        o.plan=out.with_carrier_account(&m.party.account);
        Some((r,worker))
    }
    fn train_line(&self,edge:&str,from:&str,to:&str)->Option<(AdminId,i64)>{
        let net=self.transport.network();
        let s=net.segment(edge)?;
        if !s.bidirectional || s.prototype_only || s.mode!=TransportMode::Rail
            || !net.availability(edge)?.open || !self.finance.freight_track_open(edge){return None}
        let a=self.administrative_opening.station_district(net,from)?;
        let b=self.administrative_opening.station_district(net,to)?;
        let gov=self.fiscal_district_owner(a)?;
        if ![a,b].iter().all(|&d|self.fiscal_district_owner(d)==Some(gov)
            && self.jurisdiction_controller(d)==Some(gov) && self.administration().get(d).is_some_and(|r|
            !r.contested && r.occupation==crate::administrative::Occupation::Unoccupied)){return None}
        let mut points=net.map_geometry().ok()?.tracks.get(edge)?.globe_points();
        let mut prev=points.next()?;
        let mut km=0.;
        for next in points {km+=crate::transport::map_data::distance_km(prev,next);prev=next;}
        (km.is_finite() && km>0.).then_some((a,(km*1000.).ceil() as i64))
    }
    fn train_proof(&self,id:u64)->Option<u64>{
        let r=self.freight.standing.get(&id)?;
        let l=self.freight.lots.get(&r.latest_lot?)?;
        let [leg]=l.dispatches.as_slice() else{return None};
        let c=l.arbitrage.as_ref()?;
        (c.standing_route==Some(id) && l.good==r.request.good && l.purchase_quantity()==r.request.quantity_milli
            && leg.landed.as_ref()==Some(&r.request.destination) && leg.refund_centimes==0
            && matches!(l.state,FreightState::Sold{net_centimes,..} if self.train_net(l,net_centimes).is_some_and(|n|n>0))
            && !self.ledger.disputed(&format!("purchase:{}",l.purchase_reference()))
            && !self.ledger.disputed(&format!("transport:fare:{}",leg.reservation_id))).then_some(l.id)
    }
    fn train_permit(&self,id:u64,day:i64)->Option<Option<Permit>>{
        let r=self.freight.standing.get(&id)?;
        let o=r.owner.as_str();
        if !self.freight.trains.engines.contains_key(o) && !self.technology_known_by(o,"steam_railway",day){return None}
        if r.manually_paused || r.last_attempt_day>=day || r.merchant_misses.is_some() && !review_day(o,day)
            || crate::formal_macro::cold_chain::limits(&r.request.good).is_some(){return None}
        if self.org_can_manage_standing_route(o,&self.player){
            return self.freight.trains.permits.get(&id).filter(|p|p.owner==o && p.day<day && day-p.day<=TERM).cloned().map(Some)
        }
        (r.merchant_misses.is_some() && !self.player_directs(o) && self.merchant_operator(self.organization(o)?)?!=self.player
            && !self.freight.trains.permits.contains_key(&id)).then_some(None)
    }
}
