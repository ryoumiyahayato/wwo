// A named works supplies one standard rail set. The empty car and its load
// have separate positions until loading. Only a completed unloading shift
// delivers the vehicle, even if the freight ticket has already closed.
use super::*;
use crate::formal_ledger::TRANSPORT_ACCOUNT;
use crate::transport::{TransportMode,operations::{Plan,Traffic}};
#[path="rail_armor.rs"]
mod rail_armor;
use rail_armor::Mission;
#[path="standard.rs"]
mod standard;
pub(in crate::formal_bootstrap::army::motor::chassis) use standard::{Fitting,Parts};

const STOCK:&str="railway_equipment";
const FIT:i64=32;
// Game estimate: one of four eight-hour shifts fits the bearing by
// hand. A paid finished part still needs the other three shifts.
const MATCH_HOURS:i64=8;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Rail {
    offer:Option<Build>,signed:BTreeMap<String,Build>,purchase:Option<Build>,
    order:Option<Dispatch>,runs:Vec<Run>,
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Build {
    slot:String,job:u32,day:u32,maker:String,center:String,shift:String,price:i64,rate:i64,
    target:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    front:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    bearing:Option<(String,i64)>,
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Dispatch {
    slot:String,job:u32,day:i64,edge:String,from:String,to:String,
    load:u32,tare:u32,rate:i64,freight:i64,
    #[serde(default)]
    mission:Mission,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {trip:Dispatch,id:u64,arrival:i64,landed:Option<i64>,unloaded:Option<(i64,i64)>}

impl Build {
    fn subject(&self)->&'static str {if self.front.is_some(){SUPPLY}else{RESCUE}}
    fn batch(&self)->String {format!("flatcar:{}:{}",self.slot,self.day)}
    fn key(&self)->String {format!("motor:chassis:rail:buy:{self:?}")}
    fn hours(&self)->i64{if self.bearing.is_some(){FIT-MATCH_HOURS}else{FIT}}
    fn total(&self)->Option<i64> {
        if self.price<=0 || self.rate<=0 {return None;}
        let cost=self.bearing.as_ref().map_or(0,|p|p.1);
        if self.bearing.is_some() && !(1..self.rate.checked_mul(MATCH_HOURS)?).contains(&cost){return None;}
        self.rate.checked_mul(self.hours()+1)?.checked_add(self.price)?.checked_add(cost).filter(|&n|n<=MAX_AMOUNT)
    }
    fn bills(&self,seller:String,workers:String,shop:String)->Vec<(String,String,i64,&'static str,String)> {
        let key=self.batch();
        let mut rows=vec![(format!("{key}:equipment"),seller,self.price,"goods",STOCK.into()),
            (format!("{key}:fit"),workers,self.rate*self.hours(),"wage",self.center.clone()),
            (format!("{key}:shop"),shop.clone(),self.rate,"goods",self.shift.clone())];
        if let Some((id,n))=&self.bearing{rows.push((format!("{key}:bearing"),shop,*n,"goods",id.clone()));}
        rows
    }
}
impl Dispatch {
    fn batch(&self)->String {format!("flatcar-run:{}:{}",self.slot,self.day)}
    fn key(&self)->String {
        if self.mission.rescue() {
            // Existing wage receipts retain the original dispatch reference.
            format!("motor:chassis:rail:move:Dispatch {{ slot: {:?}, job: {}, day: {}, edge: {:?}, from: {:?}, to: {:?}, load: {}, tare: {}, rate: {}, freight: {} }}",
                self.slot,self.job,self.day,self.edge,self.from,self.to,self.load,self.tare,self.rate,self.freight)
        }else {format!("motor:chassis:rail:move:{self:?}")}
    }
    fn hours(&self)->i64 {if self.load==0 {4} else {i64::from(self.load.div_ceil(1000))*2}}
    fn total(&self)->Option<i64> {
        if self.rate<=0 || self.freight<=0 || self.tare==0 {return None;}
        self.tare.checked_add(self.load)?;
        self.rate.checked_mul(self.hours())?.checked_add(self.freight).filter(|&n|n<=MAX_AMOUNT)
    }
    fn bills(&self,worker:String,id:u64)->Vec<(String,String,i64,&'static str,String)> {
        let b=self.batch();
        vec![(format!("{b}:haul"),TRANSPORT_ACCOUNT.into(),self.freight,"freight",format!("transport:{id}")),
            (format!("{b}:load"),worker,self.hours()*self.rate,"wage",self.key())]
    }
}
impl Rail {
    pub(super) fn empty(&self)->bool {
        self.offer.is_none() && self.purchase.is_none() && self.signed.is_empty() && self.order.is_none() && self.runs.is_empty()
    }
    pub(super) fn position(&self)->Option<&str>{
        if let Some(r)=self.runs.last(){r.unloaded?;Some(&r.trip.to)}
        else {Some(&self.purchase.as_ref()?.center)}
    }
    fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.offer.iter().chain(&self.purchase).chain(self.signed.values()).map(|b|b.shift.clone())
            .chain(self.purchase.iter().map(Build::batch))
            .chain(self.runs.iter().flat_map(|r|std::iter::once(r.trip.batch())
                .chain(r.unloaded.map(|_|format!("flatcar-unload:{}",r.id)))))
    }
}
impl Vehicle {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn rail_receipts(&self)->impl Iterator<Item=String>+'_ {self.rail.receipts()}
    pub(in crate::formal_bootstrap::army::motor::chassis) fn rail_shift(&self)->Option<(Option<&str>,u32)> {
        let b=self.rail.purchase.as_ref()?;
        Some((Some(&b.maker),b.day))
    }
}
impl InitialWorld {
    fn rail_yard(&self,center:&str,owner:&str)->Option<AdminId>{
        let station=center.strip_prefix("market:center:")?;
        self.macro_economy.local.get(center)?;
        let d=self.administrative_opening.station_district(self.transport.network(),station)?;
        (self.supply_controller(d)==Some(owner) && self.fiscal_district_owner(d)==Some(owner)
            && !self.administration().get(d)?.contested
            && self.validate_concession_entry(owner,self.place_coordinates(station)?).is_ok()).then_some(d)
    }
    fn rail_link(&self,from:&str,to:&str,at:i64,kg:u32)->Option<Plan> {
        let a=from.strip_prefix("market:center:")?;
        let b=to.strip_prefix("market:center:")?;
        self.transport.network().segments().filter(|e|e.mode==TransportMode::Rail &&
            ((e.from==a && e.to==b)||(e.from==b && e.to==a)))
            .filter_map(|e|self.transport.flatcar_route(&e.id,a,b,at,kg)).min_by_key(Plan::fare_centimes)
    }
    fn rail_budget(&self,o:&Order,cost:i64)->bool {
        let owner=&o.owner;
        let manual=self.player_directs(owner);
        let Some(a)=self.ledger.default_account(owner) else{return false;};
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(a.account_id));
        cost>0 && cost<=a.available && i128::from(cost)<=free/if manual {1}else{10}
            && self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            && !self.military_pay_overdue(owner) && (manual || !self.fiscal_standing(owner).is_some_and(|s|s.under_pressure))
            && [STOCK,"consumables","machinery"].iter().all(|s|!self.org_registry.allocation.stopped(owner,s)
                && !self.org_registry.allocation.stopped(&o.army,s))
    }
}

const RESCUE:&str="armoured_recovery";
impl Dispatch {
    fn unloading(&self)->bool {self.from==self.to}
    fn valid_amount(&self)->Option<i64>{
        if self.unloading() {
            if self.freight!=0 || self.rate<=0 {return None;}
            self.rate.checked_mul(self.hours()).filter(|&n|n<=MAX_AMOUNT)
        } else {self.total()}
    }
}
impl InitialWorld {
    fn rail_payment(&mut self,o:&Order,cost:i64,center:&str,hours:i64,day:i64,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<bool>{
        let Some(d)=self.rail_yard(center,&o.owner) else{return Ok(false)};
        let Some(input)=local.get_mut(center) else{return Ok(false)};
        if !self.rail_budget(o,cost) || input.people*input.classes[0]<hours as f64/8.
            || self.macro_economy.spare_hours(center,input.hours)<hours as f64
            || !self.macro_economy.reserve_motor_hours(center,day,input,d,hours){return Ok(false);}
        if let Err(e)=self.review_budget_bill(&o.owner,Bill::Army((hours as u64).div_ceil(8))) {
            input.hours+=hours as f64;
            *input.resources.district_budget(d).unwrap()+=hours as f64;
            if is_veto(&e){return Ok(false);}
            return Err(e);
        }
        Ok(true)
    }

    // Only a hull located in the station yard may be winched directly on.
    // Once road crews have taken any sections, the hull is no longer whole.
    fn rail_wreck(&self,v:&Vehicle,day:i64)->Option<(String,u32)> {
        let o=v.jobs.last()?;
        let (serial,lost,point,kg)=self.wreck_at(&o.owner,&o.center,None)?;
        let home=o.center.strip_prefix("market:center:")?;
        if lost>=day || self.road_claimed_wreck(&o.owner,home,serial)
            || v.rail.runs.iter().any(|r|r.trip.job==serial && r.trip.mission.rescue() && r.trip.load>0)
            || ground_distance_metres(self.place_coordinates(home)?,point)<=250. {return None;}
        self.rail_yard(&o.center,&o.owner)?;
        let tare=self.macro_economy.truck_payload_grams(STOCK,1)?;
        let total=u32::try_from(tare+kg).ok()?;
        self.transport.network().segments().filter(|e|e.mode==TransportMode::Rail && (e.from==home || e.to==home))
            .find_map(|e|{
                let end=if e.from==home {&e.to}else{&e.from};
                let yard=self.place_coordinates(end)?;
                if ground_distance_metres(yard,point)>250. || self.tow_path(&o.owner,yard,point)?>250 {return None;}
                let center=format!("market:center:{end}");
                self.rail_yard(&center,&o.owner)?;
                self.transport.flatcar_route(&e.id,end,home,day*MINUTES_PER_DAY,total)?;
                Some((center,kg as u32))
            })
    }
    fn rail_build(&self,v:&Vehicle,day:u32,maker:&str)->Option<Build>{
        let o=v.jobs.last()?;
        let (target,_,front)=self.rail_demand(v,i64::from(day))?;
        if front.is_some() && !self.technology_known_by(&o.owner,SUPPLY,i64::from(day)-1){return None;}
        let p=self.funded_site_base(maker)?;
        if p.recipe!="railway_works" || p.outputs.get(STOCK)?.checked_mul(*self.enterprises.industry_daily_batches.get(maker)?)?<1000
            || v.rail.purchase.is_some() {return None;}
        let center=self.credit_center(p).ok()?;
        if p.district_id!=self.rail_yard(&center,&o.owner)? {return None;}
        let at=i64::from(day)*MINUTES_PER_DAY;
        let shift=self.truck_shift(p,day)?;
        if self.ledger.disputed(&shift){return None;}
        if center!=target {
            self.rail_link(&center,&target,at,self.macro_economy.truck_payload_grams(STOCK,1)? as u32)?;
        }
        let price=self.macro_economy.works_set_price(&center,STOCK)?;
        let rate=self.macro_economy.local.get(&center)?.paid_sector_work(at)[1].0?;
        let bearing=if v.rail.signed.values().any(|s|s.bearing.is_none()){None}else{
            self.rail_bearing_quote(&o.owner,maker,&center,i64::from(day))
                .filter(|(_,cost)|*cost<rate.saturating_mul(MATCH_HOURS))
        };
        let b=Build{slot:o.slot(),job:o.day,day,maker:maker.into(),center,shift,price,rate,target,front,bearing};
        self.rail_budget(o,b.total()?.checked_add(self.full_rail_cost(v,&b.center,i64::from(day))?)?).then_some(b)
    }

    fn buy_flatcar(&mut self,b:&Build,o:&Order,local:&mut BTreeMap<String,LocalInputs>)->io::Result<bool>{
        let p=self.funded_site_base(&b.maker).unwrap();
        let maker=p.organization();
        let day=i64::from(b.day);
        let r=&self.armies.motors.chassis.tanks[&b.slot].rail;
        if !self.technology_known_by(&o.owner,b.subject(),day-1) || [&maker,&o.owner].iter().any(|who|
            r.signed.get(*who).map_or(self.player_directs(who),|s|s.maker!=b.maker || s.job!=b.job || s.center!=b.center
                || s.target!=b.target || s.front!=b.front || s.bearing!=b.bearing || s.total()<b.total() || !(1..=TERM).contains(&(day-i64::from(s.day))))) {return Ok(false);}
        let node=&self.macro_economy.local[&b.center];
        let market=self.macro_economy.markets()[&node.unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let Ok(worker)=self.ledger.opening_class_account(&b.center,0) else{return Ok(false)};
        let rows=b.bills(seller,worker,p.account());
        if self.ledger.has_payment_batch(&b.batch()) || self.ledger.retired_order(&b.batch()) || MAX_AMOUNT-node.receipts_due<b.price
            || rows.iter().any(|(id,to,n,..)|self.ledger.payment(id).is_some() || self.ledger.retired_order(id)
                || self.ledger.room_for_receipt(to).unwrap_or(if id.ends_with(":equipment"){MAX_AMOUNT}else{0})<*n)
            || self.ledger.room_for_receipt(&p.account()).unwrap_or(0)<b.rate+b.bearing.as_ref().map_or(0,|p|p.1)
            || !self.rail_payment(o,b.total().unwrap(),&b.center,b.hours(),day,local)? {return Ok(false);}
        let payer=self.ledger.treasury_account(&o.owner)?;
        let legs=rows.iter().map(|(id,to,n,kind,k)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:k}).collect::<Vec<_>>();
        self.ledger.with_market_seller(&market,|l|l.batch_payment(&b.batch(),&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))?;
        self.macro_economy.collect_flatcar_set(&b.center,b.price);
        self.register_flatcar_part(&o.owner,&b.slot,&b.maker,&b.center,day,b.bearing.is_some());
        Ok(true)
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn finish_flatcars(&mut self,day:u32,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let mut slots=Vec::new();
        for (slot,v) in &mut self.armies.motors.chassis.tanks {
            v.rail.signed.retain(|_,b|i64::from(day)-i64::from(b.day)<=TERM);
            if v.rail.offer.as_ref().is_some_and(|b|i64::from(day)-i64::from(b.day)>TERM){v.rail.offer=None;}
            if v.rail.purchase.is_none() && (v.wreck().is_some() || v.available()>0){slots.push(slot.clone());}
        }
        if slots.is_empty(){return Ok(());}
        slots.sort_by_key(|s|{let v=&self.armies.motors.chassis.tanks[s];(v.rail.signed.is_empty(),v.wreck().is_none())});
        let mut used=BTreeSet::new();
        let works=self.enterprises.industry_daily_batches.iter().filter(|(id,n)|**n>0
            && self.funded_site_base(id).is_some_and(|p|p.recipe=="railway_works")).map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for slot in slots {
            let v=&self.armies.motors.chassis.tanks[&slot];
            if self.rail_demand(v,i64::from(day)).is_none(){continue;}
            let Some(b)=works.iter().filter(|id|!used.contains(*id)).filter_map(|id|self.rail_build(v,day,id))
                .min_by_key(|b|(!v.rail.signed.values().any(|s|s.maker==b.maker),b.center!=b.target,b.total())) else{continue;};
            let o=v.jobs.last().unwrap().clone();
            let paid=self.buy_flatcar(&b,&o,local)?;
            let r=&mut self.armies.motors.chassis.tanks.get_mut(&slot).unwrap().rail;
            if paid {used.insert(b.maker.clone());r.purchase=Some(b);r.signed.clear();r.offer=None;}
            else {r.offer=Some(b);}
        }
        Ok(())
    }
}

impl InitialWorld {
    fn route_cost(&self,from:&str,to:&str,day:i64,load:u32)->Option<i64> {
        if from==to{return Some(0);}
        let at=day*MINUTES_PER_DAY;
        let p=self.rail_link(from,to,at,self.macro_economy.truck_payload_grams(STOCK,1)? as u32+load)?;
        let hours=if load==0 {4} else {2*i64::from(load.div_ceil(1000))};
        let rate=|c:&str|self.macro_economy.local.get(c)?.paid_sector_work(at)[1].0;
        rate(from)?.checked_add(rate(to)?)?.checked_mul(hours)?.checked_add(p.fare_centimes())
    }
    fn full_rail_cost(&self,v:&Vehicle,maker:&str,day:i64)->Option<i64> {
        let o=v.jobs.last()?;
        let (yard,load,front)=self.rail_demand(v,day)?;
        self.rail_yard(maker,&o.owner)?;
        if let Some(end)=front {
            let out=self.route_cost(&yard,&end,day,load)?;
            return self.route_cost(maker,&yard,day,0)?.checked_add(out);
        }
        self.route_cost(maker,&yard,day,0)?.checked_add(self.route_cost(&yard,&o.center,day,load)?)
    }
    pub(in crate::formal_bootstrap::army::motor) fn rail_recovery_study(&self,owner:&str)->bool {
        let day=self.clock.current_day()+1;
        self.armies.motors.chassis.tanks.values().any(|v|{
            let Some(o)=v.jobs.last().filter(|o|o.owner==owner) else{return false;};
            let Some(b)=v.rail.offer.as_ref().or(v.rail.purchase.as_ref()) else{return false;};
            if v.wreck().is_none(){return false;}
            if let Some(pos)=v.rail.position(){return self.clear_rail(&v.rail) && self.full_rail_cost(v,pos,day).is_some_and(|n|self.rail_budget(o,n));}
            b.job==o.day && (1..=TERM).contains(&(day-i64::from(b.day))) && !self.ledger.disputed(&b.shift)
                && self.funded_site_base(&b.maker).is_some_and(|p|self.maintenance_principal(p)==Some((p.organization(),p.firm()))
                    && !self.org_registry.allocation.stopped(&p.organization(),"production"))
                && b.front.is_none() && self.full_rail_cost(v,&b.center,day).and_then(|n|n.checked_add(b.total()?)).is_some_and(|n|self.rail_budget(o,n))
        })
    }
    fn clear_rail(&self,r:&Rail)->bool{
        let Some(b)=&r.purchase else{return false};
        let clean=|id:&str,parts:&[&str]|!self.ledger.disputed(id) && parts.iter().all(|s|!self.ledger.disputed(&format!("{id}:{s}")));
        !self.ledger.disputed(&b.shift) && clean(&b.batch(),&["equipment","fit","shop"])
            && (b.bearing.is_none() || !self.ledger.disputed(&format!("{}:bearing",b.batch())))
            && r.runs.iter().all(|x|clean(&x.trip.batch(),&["haul","load"])
                && !self.ledger.disputed(&format!("flatcar-unload:{}",x.id)))
    }
    pub(in crate::formal_bootstrap::army::motor) fn rail_claimed_wreck(&self,owner:&str,center:&str,serial:u32)->bool{
        self.armies.motors.chassis.tanks.get(&depot(owner,center)).is_some_and(|v|{
            v.rail.signed.get(owner).is_some_and(|b|b.job==serial && b.front.is_none())
                || v.rail.order.as_ref().is_some_and(|t|t.job==serial && t.mission.rescue())
                || v.rail.runs.iter().any(|r|r.trip.job==serial && r.trip.mission.rescue() && (r.trip.load>0 || r.unloaded.is_none()))
        })
    }
    pub(super) fn rail_delivered(&self,v:&Vehicle,serial:u32)->bool{
        self.clear_rail(&v.rail) && v.rail.runs.last().is_some_and(|r|r.trip.job==serial
            && r.trip.mission.rescue() && r.trip.load>0 && r.unloaded.is_some_and(|(day,_)|day<self.clock.current_day()))
    }
    pub(in crate::formal_bootstrap) fn flatcar_proof(&self,slot:&str,owner:&str,firm:&str,center:&str,
        built:i64,unloaded:i64,live:bool)->bool{
        let Some(v)=self.armies.motors.chassis.tanks.get(slot) else{return false};
        let r=&v.rail;
        let Some(b)=&r.purchase else{return false};
        if b.slot!=slot || b.maker!=firm || b.center!=center || i64::from(b.day)!=built || b.bearing.is_some()
            || !v.jobs.iter().any(|j|j.day==b.job && j.owner==owner)
            || live && (!self.clear_rail(r) || !self.tank_paid(v)){return false;}
        r.runs.iter().find(|x|x.trip.load>0 && x.unloaded.is_some()).map_or(0,|x|x.unloaded.unwrap().0)==unloaded
    }
    pub(in crate::formal_bootstrap) fn flatcar_part_matches(&self,slot:&str,firm:&str,center:&str,
        id:&str,price:Option<i64>,made:i64)->bool{
        self.armies.motors.chassis.tanks.get(slot).and_then(|v|v.rail.purchase.as_ref()).is_some_and(|b|
            b.slot==slot && b.maker==firm && b.center==center && i64::from(b.day)>made
                && b.bearing.as_ref().is_some_and(|(k,n)|k==id && Some(*n)==price))
    }

    fn rail_job(&self,v:&Vehicle,day:i64)->Option<(Dispatch,Option<Plan>)> {
        let o=v.jobs.last()?;
        let b=v.rail.purchase.as_ref()?;
        let at=day*MINUTES_PER_DAY;
        if day<=i64::from(b.day) || !self.clear_rail(&v.rail) || !self.tank_paid(v){return None;}
        let rate=|c:&str|self.macro_economy.local.get(c)?.paid_sector_work(at)[1].0;
        let last=v.rail.runs.last();
        if let Some(r)=last {
            if r.landed?>=at {return None;}
            if r.unloaded.is_none(){
                let mut t=r.trip.clone();
                t.from=t.to.clone();
                t.freight=0;
                t.day=day;
                t.rate=rate(&t.to)?;
                self.rail_yard(&t.to,&o.owner)?;
                return self.rail_budget(o,t.valid_amount()?).then_some((t,None));
            }
            if r.unloaded?.0>=day{return None;}
        }
        if v.wreck().is_none(){
            if !self.technology_known_by(&o.owner,SUPPLY,day-1){return None;}
            return self.rail_operation(v,day).map(|(t,p)|(t,Some(p)));
        }
        if !self.technology_known_by(&o.owner,RESCUE,day-1){return None;}
        let from=v.rail.position()?;
        let (target,kg)=self.rail_wreck(v,day)?;
        let (to,load)=if from==target {(o.center.clone(),kg)} else {(target,0)};
        self.rail_yard(from,&o.owner)?;
        let tare=self.macro_economy.truck_payload_grams(STOCK,1)? as u32;
        let p=self.rail_link(from,&to,at,tare.checked_add(load)?)?;
        let t=Dispatch{slot:o.slot(),job:o.day,day,edge:p.route().legs[0].segment_id.clone(),from:from.into(),to,
            load,tare,rate:rate(from)?,freight:p.fare_centimes(),mission:Mission::Recovery};
        self.rail_budget(o,self.full_rail_cost(v,from,day)?).then_some((t,Some(p)))
    }

    pub(super) fn dispatch_flatcars(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let slots=self.armies.motors.chassis.tanks.iter().filter(|(_,v)|v.rail.purchase.is_some()).map(|(s,_)|s.clone()).collect::<Vec<_>>();
        for slot in slots {
            let v=&self.armies.motors.chassis.tanks[&slot];
            let Some((t,plan))=self.rail_job(v,day) else{continue};
            // A train already on this single leg always reaches the named
            // endpoint. Never create a scheduled movement that can be held
            // before its origin is released.
            if plan.as_ref().is_some_and(|p|p.first_departure_minute()!=self.transport.migration_clock()){continue;}
            let o=v.jobs.last().unwrap().clone();
            if (self.player_directs(&o.owner) || v.rail.order.is_some()) && v.rail.order.as_ref()!=Some(&t) {continue;}
            let Ok(worker)=self.ledger.opening_class_account(&t.from,0) else{continue;};
            let amount=t.valid_amount().unwrap();
            let unloading=t.unloading();
            let key=if unloading {format!("flatcar-unload:{}",v.rail.runs.last().unwrap().id)} else {t.batch()};
            if self.ledger.has_payment_batch(&key) || self.ledger.retired_order(&key) || self.ledger.payment(&key).is_some()
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<amount-t.freight
                || !unloading && (self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<t.freight
                    || t.bills(worker.clone(),0).iter().any(|(k,..)|self.ledger.retired_order(k) || self.ledger.payment(k).is_some()))
                || !self.rail_payment(&o,amount,&t.from,t.hours(),day,local)? {continue;}
            let payer=self.ledger.treasury_account(&o.owner)?;
            let r=&mut self.armies.motors.chassis.tanks.get_mut(&slot).unwrap().rail;
            if let Some(plan)=plan {
                let arrival=plan.arrival_minute();
                let pending=self.transport.prepare_trade(plan)?;
                let rows=t.bills(worker,pending.id());
                let legs=rows.iter().map(|(id,to,n,kind,k)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:k}).collect::<Vec<_>>();
                self.ledger.batch_payment(&key,&legs,minute,&BTreeMap::new())?;
                r.runs.push(Run{trip:t,id:pending.commit(),arrival,landed:None,unloaded:None});
            }else {
                self.ledger.transfer(&key,&payer,&worker,amount,minute,"wage",&t.to)?;
                r.runs.last_mut().unwrap().unloaded=Some((day,t.rate));
                if r.runs.last().is_some_and(|r|r.trip.load>0){self.observe_loaded_flatcar(&slot,day);}
            }
        }
        for v in self.armies.motors.chassis.tanks.values_mut(){
            if v.rail.order.as_ref().is_some_and(|t|t.day<=day){v.rail.order=None;}
        }
        self.dispatch_parts(day,minute,local)
    }
    pub(super) fn rail_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.armies.motors.chassis.tanks.values().filter_map(|v|v.rail.runs.last().filter(|r|r.landed.is_none()).map(|r|r.id))
            .chain(self.parts_ids())
            .chain(self.boat_engine_ids())
    }
    pub(super) fn settle_flatcars(&mut self){
        let now=self.clock.snapshot().total_minutes;
        for v in self.armies.motors.chassis.tanks.values_mut(){
            let Some(r)=v.rail.runs.last_mut().filter(|r|r.landed.is_none()) else{continue};
            if self.transport.completed(r.id)!=r.trip.to.strip_prefix("market:center:"){continue;}
            let market=&self.macro_economy.markets()[&self.macro_economy.local[&r.trip.from].unit].id;
            self.transport.earn_line_fare(r.id,market);
            self.transport.finish(r.id);
            r.landed=Some(now);
        }
        self.settle_parts();
        self.land_boat_engines();
    }
}

impl InitialWorld {
    fn rail_party(&self,b:&Build,o:&Order,who:&str)->bool{
        o.owner==who || self.funded_site_base(&b.maker).is_some_and(|p|p.organization()==who)
    }
    fn rail_can_sign(&self,b:&Build,v:&Vehicle,who:&str)->bool {
        let Some(o)=v.jobs.last() else{return false;};
        let day=self.clock.current_day();
        b.job==o.day && self.rail_party(b,o,who) && !v.rail.signed.contains_key(who)
            && (b.bearing.is_none() || self.rail_bearing_quote(&o.owner,&b.maker,&b.center,day+1)==b.bearing)
            && !self.ledger.disputed(&b.shift) && self.technology_known_by(&o.owner,b.subject(),day)
            && self.rail_demand(v,day+1).is_some_and(|(c,_,front)|c==b.target && front==b.front)
            && self.full_rail_cost(v,&b.center,day+1).and_then(|n|n.checked_add(b.total()?)).is_some_and(|n|self.rail_budget(o,n))
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn flatcar_choices(&self,who:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        let today=self.clock.current_day();
        for v in self.armies.motors.chassis.tanks.values(){
            let Some(o)=v.jobs.last() else{continue};
            let r=&v.rail;
            if let Some(b)=r.signed.get(who){
                rows.push((format!("motor:chassis:rail:cancel:{}",b.key()),format!("撤回平车签单 · {} · 报价有效至第{}日",b.center,i64::from(b.day)+TERM)));
            }
            if let Some(b)=r.offer.as_ref().filter(|b|self.rail_party(b,o,who)){
                let sign=self.rail_can_sign(b,v,who);
                let action=if !sign {"询价"} else if who==o.owner {"订购"} else {"承制"};
                let purpose=b.front.as_ref().map_or_else(||"战损回收".to_string(),|f|format!("整车调防至{f}（车留站，部队另行）"));
                let part=b.bearing.as_ref().map_or_else(||"改装32工时".into(),|(_,n)|format!(
                    "实购厂存精磨轴承一件{}，免一班8小时配磨，改装24工时",self.organization_currency(&o.owner).amount(*n)));
                rows.push((if sign {b.key()}else{String::new()},format!(
                    "{action}{purpose}平车 · {} · {} · 铁路设备1标准车组（18吨）、{part} · 28日限价{} · 空车调至{}、运费及装卸另签",
                    b.maker,b.center,self.organization_currency(&o.owner).amount(b.total().unwrap()),b.target)));
            }
            if o.owner!=who || r.purchase.is_none(){continue;}
            let state=if let Some(run)=r.runs.last(){
                let s=if run.landed.is_none(){"在途"} else if run.unloaded.is_none() {"待卸"} else if run.trip.mission.intact() {"整车已卸，距站1.5公里内会合"} else if run.trip.load>0 {"损车已交厂"} else {"空车到站"};
                format!("{s} · {} → {} · #{}",run.trip.from,run.trip.to,run.id)
            }else{format!("{}候车",r.purchase.as_ref().unwrap().center)};
            rows.push((String::new(),format!("{}平车 · {state}",o.army)));
            if let Some(t)=&r.order {
                rows.push((format!("motor:chassis:rail:cancel:{}",t.key()),format!("撤回第{}日平车单 · {}",t.day,t.edge)));
            } else if let Some((t,_))=self.rail_job(v,today+1){
                let action=if t.unloading() {"到站卸车"} else if matches!(t.mission,Mission::Outward(_)) {"整车调防，部队另行"} else if t.load>0 {"整车回厂"} else {"调空车"};
                let term=if t.unloading(){String::new()}else{format!(" → {} · {}槽 · 运费{} · 到站卸车另签",t.to,(t.tare+t.load).div_ceil(1000),
                    self.organization_currency(who).amount(t.freight))};
                rows.push((t.key(),format!("次日{action} · {} · {} · 含平车{}千克{term} · 本端{}工时 · 合计{}",
                    o.army,t.from,t.load+t.tare,t.hours(),self.organization_currency(who).amount(t.valid_amount().unwrap()))));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn sign_flatcar(&mut self,who:&str,key:&str)->io::Result<()> {
        if let Some(old)=key.strip_prefix("motor:chassis:rail:cancel:"){
            for v in self.armies.motors.chassis.tanks.values_mut(){
                if v.rail.signed.get(who).is_some_and(|b|b.key()==old){v.rail.signed.remove(who);return Ok(());}
                if v.jobs.last().is_some_and(|o|o.owner==who) && v.rail.order.as_ref().is_some_and(|t|t.key()==old){
                    v.rail.order=None;return Ok(());
                }
            }
        }
        let day=self.clock.current_day();
        for (slot,v) in &self.armies.motors.chassis.tanks {
            if let Some(b)=v.rail.offer.as_ref().filter(|b|b.key()==key && self.rail_can_sign(b,v,who)){
                let b=b.clone();
                let r=&mut self.armies.motors.chassis.tanks.get_mut(&b.slot).unwrap().rail;
                r.signed.insert(who.into(),b);
                return Ok(());
            }
            if v.jobs.last().is_some_and(|o|o.owner==who) && v.rail.order.is_none(){
                if let Some((t,_))=self.rail_job(v,day+1).filter(|(t,_)|t.key()==key){
                    let slot=slot.clone();
                    self.armies.motors.chassis.tanks.get_mut(&slot).unwrap().rail.order=Some(t);
                    return Ok(());
                }
            }
        }
        Err(invalid("平车交付、军令或铁路运价已变"))
    }
}

impl InitialWorld {
    fn valid_wreck_site(&self,o:&Order,target:&str)->Option<u32>{
        let (_,_,point,kg)=self.wreck_at(&o.owner,&o.center,Some(o.day))?;
        let yard=self.place_coordinates(target.strip_prefix("market:center:")?)?;
        (target!=o.center && self.macro_economy.local.contains_key(target)
            && ground_distance_metres(yard,point)<=250. && self.administrative_opening.land_segment(yard,point).ok()?)
            .then_some(kg as u32)
    }
    fn valid_rail_route(&self,t:&Dispatch)->bool {
        let net=self.transport.network();
        let Some(e)=net.segment(&t.edge) else{return false};
        let (Some(a),Some(b))=(t.from.strip_prefix("market:center:"),t.to.strip_prefix("market:center:")) else{return false};
        e.id==t.edge && e.mode==TransportMode::Rail && e.bidirectional && !e.prototype_only
            && net.evidence(&t.edge).is_some_and(|n|n.opened_on.is_some())
            && ((e.from==a && e.to==b)||(e.from==b && e.to==a))
    }
    pub(super) fn validate_flatcar(&self,v:&Vehicle)->io::Result<()> {
        let r=&v.rail;
        if r.empty(){return Ok(());}
        let bad=||invalid("平车承制、整车回收或货运票据不符");
        let today=self.clock.current_day();
        let at=self.clock.snapshot().total_minutes;
        let current=v.jobs.last().ok_or_else(bad)?;
        let slot=current.slot();
        let home=current.center.strip_prefix("market:center:").ok_or_else(bad)?;
        let payer=format!("account:treasury:{}",current.owner);
        let paid=|batch:&str,minute:i64,rows:Vec<(String,String,i64,&'static str,String)>|
            self.ledger.has_payment_batch(batch) && rows.iter().all(|(id,to,n,kind,reference)|
                self.ledger.payment_minute(id)==Some(minute) && self.ledger.has_payment(id,&payer,to,*n,kind,reference));
        for (b,purchased) in r.offer.iter().chain(r.signed.values()).map(|b|(b,false)).chain(r.purchase.iter().map(|b|(b,true))){
            let o=v.jobs.iter().find(|o|o.day==b.job).ok_or_else(bad)?;
            let invalid_target=if let Some(end)=&b.front {
                let from=o.center.strip_prefix("market:center:").ok_or_else(bad)?;
                let to=end.strip_prefix("market:center:").ok_or_else(bad)?;
                b.target!=o.center || b.day<=b.job || self.intact_kg(v,o.day,LIMIT).is_none()
                    || !self.macro_economy.local.contains_key(end)
                    || !self.transport.network().segments().any(|e|e.mode==TransportMode::Rail && e.bidirectional && !e.prototype_only
                        && ((e.from==from && e.to==to)||(e.to==from && e.from==to))
                        && self.transport.network().evidence(&e.id).is_some_and(|x|x.opened_on.is_some()))
            }else{v.losses.get(&b.job).is_none_or(|l|i64::from(b.day)<=l.day) || self.valid_wreck_site(o,&b.target).is_none()};
            let p=self.funded_site_base(&b.maker).ok_or_else(bad)?;
            let d=i64::from(b.day);
            let node=self.macro_economy.local.get(&b.center).ok_or_else(bad)?;
            if invalid_target || d>today || !purchased && today-d>TERM || b.slot!=slot || b.total().is_none()
                || b.bearing.as_ref().is_some_and(|(id,_)|id.is_empty() || !self.technology_known_by(&o.owner,"precision_grinders",d-1)
                    || purchased && !self.recorded_rail_bearing(&b.slot,d,id))
                || p.recipe!="railway_works" || node.unit!=p.polity
                || self.administrative_opening.station_district(self.transport.network(),b.center.strip_prefix("market:center:").ok_or_else(bad)?)!=Some(p.district_id)
                || !shift_present(&self.ledger,p,b.day,&b.shift) {return Err(bad());}
            if purchased {
                let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
                let workers=self.ledger.opening_class_account(&b.center,0)?;
                if !self.technology_known_by(&o.owner,b.subject(),d-1)
                    || !paid(&b.batch(),d*MINUTES_PER_DAY,b.bills(seller,workers,p.account())){return Err(bad());}
            }
        }
        if r.signed.iter().any(|(who,b)|!self.rail_party(b,current,who)
            || b.front.is_none() && who==&current.owner && self.road_claimed_wreck(who,home,b.job)){return Err(bad());}
        let Some(b)=&r.purchase else{
            return if r.runs.is_empty() && r.order.is_none(){Ok(())}else{Err(bad())};
        };
        if !r.signed.is_empty() || r.offer.is_some(){return Err(bad());}
        let tare=self.macro_economy.truck_payload_grams(STOCK,1).ok_or_else(bad)? as u32;
        let mut position=&b.center;
        let mut day=i64::from(b.day);
        let mut ticket=0;
        let mut returned=BTreeSet::new();
        let mut away=None;
        let mut fuel=BTreeMap::new();
        for (idx,run) in r.runs.iter().enumerate(){
            let t=&run.trip;
            let o=v.jobs.iter().find(|o|o.day==t.job).ok_or_else(bad)?;
            if t.slot!=slot || t.tare!=tare || t.total().is_none() || t.day<=day || t.day>today || t.day<=i64::from(t.job)
                || run.id<=ticket || &t.from!=position || !self.valid_rail_route(t)
                || run.unloaded.is_none() && idx+1!=r.runs.len()
                || v.jobs.iter().any(|j|j.day>o.day && i64::from(j.day)<=t.day) {return Err(bad());}
            if t.mission.rescue(){
                if self.road_claimed_wreck(&o.owner,home,o.day) && (t.load>0 || run.unloaded.is_none())
                    || v.losses.get(&t.job).is_none_or(|l|t.day<=l.day) || !self.technology_known_by(&o.owner,RESCUE,t.day-1){return Err(bad());}
                if t.load==0 {
                    if self.valid_wreck_site(o,&t.to).is_none() || returned.contains(&o.day){return Err(bad());}
                }else if t.to!=o.center || self.valid_wreck_site(o,&t.from)!=Some(t.load)
                    || !returned.insert(o.day) {return Err(bad());}
                away=None;
            }else{
                if !self.technology_known_by(&o.owner,SUPPLY,t.day-1)
                    || v.losses.get(&t.job).is_some_and(|l|l.day<t.day) {return Err(bad());}
                match t.mission {
                    Mission::Delivery if t.to==o.center && t.load==0=>{},
                    Mission::Outward(n) | Mission::Return(n)=>{
                        let outward=matches!(t.mission,Mission::Outward(_));
                        if self.intact_kg(v,t.job,n)!=Some(t.load) || fuel.insert(t.job,n).is_some_and(|prev|prev<n)
                            || t.job==current.day && v.available()>n
                            || outward && (t.from!=o.center || away==Some(t.job) || n==0)
                            || !outward && (t.to!=o.center || away!=Some(t.job)){return Err(bad());}
                        away=outward.then_some(t.job);
                    }
                    _=>return Err(bad()),
                }
            }
            let minute=t.day.checked_mul(MINUTES_PER_DAY).ok_or_else(bad)?;
            let worker=self.ledger.opening_class_account(&t.from,0)?;
            if !paid(&t.batch(),minute,t.bills(worker,run.id)) || run.arrival<=minute {return Err(bad());}
            if let Some(landed)=run.landed {
                if landed<run.arrival || landed>at || self.transport.plan(run.id).is_some() {return Err(bad());}
                if let Some((d,rate))=run.unloaded {
                    let id=format!("flatcar-unload:{}",run.id);
                    let wages=rate.checked_mul(t.hours()).ok_or_else(bad)?;
                    let worker=self.ledger.opening_class_account(&t.to,0)?;
                    if d<=landed/MINUTES_PER_DAY || d>today || rate<=0 || self.ledger.payment_minute(&id)!=Some(d*MINUTES_PER_DAY)
                        || !self.ledger.has_payment(&id,&payer,&worker,wages,"wage",&t.to)
                        || t.load>0 && v.jobs.iter().any(|j|j.day>o.day && i64::from(j.day)<=d){return Err(bad());}
                    day=d;
                }
            } else {
                let p=self.transport.plan(run.id).ok_or_else(bad)?;
                if run.unloaded.is_some() || self.transport.traffic(run.id)!=Some(Traffic::Trade) || self.transport.held(run.id).is_some()
                    || p.load_units()!=(t.tare+t.load).div_ceil(1000) || p.route().legs.len()!=1
                    || p.route().legs[0].segment_id!=t.edge || Some(p.route().from.as_str())!=t.from.strip_prefix("market:center:")
                    || Some(p.route().to.as_str())!=t.to.strip_prefix("market:center:") || p.first_departure_minute()!=minute
                    || p.arrival_minute()!=run.arrival || p.fare_centimes()!=t.freight {return Err(bad());}
            }
            if t.load>0 && run.unloaded.is_none() && current.day!=o.day{return Err(bad());}
            position=&t.to;
            ticket=run.id;
        }
        if let Some(t)=&r.order {
            if t.day!=today+1 || t.slot!=slot || t.job!=current.day || t.valid_amount().is_none()
                || t.tare!=tare || self.ledger.has_payment_batch(&t.batch())
                || t.mission.rescue() && self.road_claimed_wreck(&current.owner,home,t.job) {return Err(bad());}
            if t.unloading() {
                if !r.runs.last().is_some_and(|x|x.landed.is_some() && x.unloaded.is_none() && x.trip.edge==t.edge
                    && x.trip.to==t.from && x.trip.job==t.job && x.trip.load==t.load && x.trip.mission==t.mission){return Err(bad());}
            } else if r.position()!=Some(t.from.as_str()) || !self.valid_rail_route(t)
                || match t.mission {
                    Mission::Recovery if t.load==0=>self.valid_wreck_site(current,&t.to).is_none(),
                    Mission::Recovery=>t.to!=current.center || self.valid_wreck_site(current,&t.from)!=Some(t.load),
                    Mission::Delivery=>t.to!=current.center || t.load!=0,
                    Mission::Outward(n)|Mission::Return(n)=>self.intact_kg(v,t.job,n)!=Some(t.load),
                } {return Err(bad());}
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor) fn flatcar_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(RESCUE) && !out.has(SUPPLY) && !out.has("precision_grinders"){return;}
        for v in self.armies.motors.chassis.tanks.values().filter(|v|v.jobs.last().is_some_and(|o|o.owner==owner)) {
            let r=&v.rail;
            if let Some(t)=&r.order {
                let id=if t.mission.rescue(){RESCUE}else{SUPPLY};
                if out.has(id){out.signed(id,t.day-1,&t.edge,"平车调运或卸车单");}
            }
            let Some(b)=r.purchase.as_ref().filter(|_|self.clear_rail(r) && self.tank_paid(v)) else{continue};
            if b.bearing.is_some() && out.has("precision_grinders"){
                out.used("precision_grinders",i64::from(b.day),&b.center,1,"件军用平车轴承，免8工时配磨");
            }
            if out.has(b.subject()){out.installed(b.subject(),i64::from(b.day),&b.center,format!("{}实交平车 · {}",b.maker,b.batch()));}
            for run in &r.runs {
                if let Some((day,_))=run.unloaded.filter(|_|run.trip.load>0) {
                    let (id,label)=if run.trip.mission.rescue(){(RESCUE,"千克战损整车已卸回厂")}else{(SUPPLY,"千克装甲整车已卸站")};
                    if out.has(id){out.used(id,day,&run.trip.edge,i64::from(run.trip.load),label);}
                }
            }
        }
    }
}
