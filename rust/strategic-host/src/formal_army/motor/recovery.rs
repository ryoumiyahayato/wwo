// A two-ton lorry carries dismantled sections, not a complete tank. Keep the
// consignment with the driver when the booked return loses its road slot.
use super::*;
use crate::formal_ledger::TRANSPORT_ACCOUNT;
use crate::transport::{TransportMode,operations::{Plan,Traffic}};

const TECH:&str="armoured_recovery";
const TOOLS:i64=4; // milli machinery sets, 14 kg
const STEEL:i64=20;
const KIT_KG:i64=34;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Rescue {
    orders:BTreeMap<String,Trip>,
    runs:BTreeMap<u64,Run>,
}

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Trip {
    day:i64, slot:String, serial:u32, edge:String, pickup:String,
    road:i64, approach:i64, kg:i64, original:Option<u64>,
    hours:i64, rate:i64, oil:i64, parts:i64, steel:i64,
    outward:i64, inward:i64,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    trip:Trip, out:Option<u64>, back:u64, state:Arrival,
}

#[derive(Serialize,Deserialize,PartialEq,Eq)]
enum Arrival { Moving, Returned, Held }

impl Rescue {
    pub(super) fn empty(&self)->bool {self.orders.is_empty() && self.runs.is_empty()}
    fn latest(&self,slot:&str)->Option<&Run> {self.runs.values().rev().find(|r|r.trip.slot==slot)}
    pub(super) fn occupied(&self,slot:&str,day:i64)->bool {
        self.orders.contains_key(slot) || self.latest(slot).is_some_and(|r|r.trip.day>=day || r.state!=Arrival::Returned)
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.runs.values().flat_map(|r|std::iter::once(r.trip.batch()).chain(
            (r.state==Arrival::Held).then(||r.refund())))
    }
}

impl Trip {
    fn key(&self)->String {format!("motor:recover:{self:?}")}
    fn batch(&self)->String {format!("recover:{}:{}",self.slot,self.day)}
    fn fuel(&self)->i64 {(6*(self.road+self.approach)+9999)/10000}
    fn gross(&self,back:bool)->u32 {
        let load=if back {self.kg+(3*(self.road+self.approach)+9999)/10000}
            else {KIT_KG+self.fuel()};
        3500+3*80+load as u32
    }
    fn slots(&self)->u32 {((self.kg+self.fuel()+999)/1000) as u32}
    fn work(&self)->i64 {self.hours+if self.original.is_none() {4} else {0}}
    fn total(&self)->Option<i64> {
        if !(1..=56_250).contains(&self.road) || !(0..=56_250-self.road).contains(&self.approach)
            || !(1..=8).contains(&self.hours) || self.rate<=0 || self.inward<=0
            || !(1..=2000-self.fuel()).contains(&self.kg)
            || [self.oil,self.parts,self.steel,self.outward].iter().any(|&p|if self.original.is_some(){p!=0}else{p<=0})
            {return None;}
        [self.oil,self.parts,self.steel,self.outward,self.inward].into_iter()
            .try_fold(self.rate.checked_mul(self.work())?,i64::checked_add).filter(|&n|n<=MAX_AMOUNT)
    }
    fn goods(&self)->Vec<(&'static str,i64,i64)> {
        if self.original.is_some() {return Vec::new();}
        vec![("kerosene",self.fuel(),self.oil),("machinery",TOOLS,self.parts),("steel",STEEL,self.steel)]
    }
    fn invoices(&self,seller:&str,worker:&str,out:Option<u64>,back:u64)->Vec<(String,String,i64,&'static str,String)> {
        let b=self.batch();
        let mut rows:Vec<(String,String,i64,&'static str,String)>=self.goods().into_iter()
            .map(|(g,_,p)|(format!("{b}:{g}"),seller.into(),p,"goods",g.into())).collect();
        rows.push((format!("{b}:labor"),worker.into(),self.rate*self.work(),"wage",self.key()));
        if let Some(id)=out {rows.push((format!("{b}:out"),TRANSPORT_ACCOUNT.into(),self.outward,"freight",format!("transport:{id}")));}
        rows.push((format!("{b}:back"),TRANSPORT_ACCOUNT.into(),self.inward,"freight",format!("transport:{back}")));
        rows
    }
}

impl Run {
    fn refund(&self)->String {format!("recover-refund:{}",self.back)}
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn recovery_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.armies.motors.rescue.runs.values().filter(|r|r.state==Arrival::Moving)
            .flat_map(|r|r.out.into_iter().chain([r.back]))
    }

    fn recovery_load(&self,slot:&str)->Option<&Load> {
        Some(&self.armies.motors.fleet.get(slot)?.purchase.load)
    }

    fn recovery_paid(&self,r:&Run)->bool {
        let Some(l)=self.recovery_load(&r.trip.slot) else {return false};
        let t=&r.trip;
        let Some(node)=self.macro_economy.local.get(&l.center) else {return false};
        let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
        let Ok(worker)=self.ledger.opening_class_account(&l.center,0) else {return false};
        let payer=format!("account:treasury:{}",l.owner);
        self.ledger.has_payment_batch(&t.batch()) && t.invoices(&seller,&worker,r.out,r.back).iter().all(|(id,to,n,kind,reference)|
            self.ledger.payment_minute(id)==Some(t.day*MINUTES_PER_DAY) && self.ledger.has_payment(id,&payer,to,*n,kind,reference))
    }

    pub(super) fn recovered_kg(&self,slot:&str,serial:u32)->i64 {
        self.armies.motors.rescue.runs.values().filter(|r|r.trip.slot==slot && r.trip.serial==serial
            && r.state==Arrival::Returned).map(|r|r.trip.kg).sum()
    }

    pub(super) fn road_claimed_wreck(&self,owner:&str,station:&str,serial:u32)->bool {
        let slot=self.armies.motors.slot(owner,station);
        let b=&self.armies.motors.rescue;
        b.orders.get(&slot).is_some_and(|t|t.serial==serial)
            || b.runs.values().any(|r|r.trip.serial==serial && r.trip.slot==slot)
    }

    fn recovery_open(&self,slot:&str,serial:u32)->bool {
        self.armies.motors.rescue.runs.values().filter(|r|r.trip.slot==slot && r.trip.serial==serial).all(|r|{
            let b=r.trip.batch();
            !self.ledger.disputed(&b) && ["out","back","kerosene","machinery","steel","labor"].iter()
                .all(|s|!self.ledger.disputed(&format!("{b}:{s}")))
        })
    }

    pub(super) fn recovery_delivered(&self,owner:&str,station:&str,serial:u32,kg:i64)->bool {
        let slot=self.armies.motors.slot(owner,station);
        self.recovered_kg(&slot,serial)==kg && self.recovery_open(&slot,serial)
    }

    // Once per damaged vehicle, look only at the home depot's bidirectional
    // roads. Local approaches use the same ground, authority and enemy checks
    // as a gun tow. Reach the pickup station and return within one shift.
    fn recovery_route(&self,slot:&str)->Option<(u32,i64,String,String,i64,i64)> {
        let l=self.recovery_load(slot)?;
        let (serial,_,point,kg)=self.wreck_at(&l.owner,&l.center,None)?;
        if self.rail_claimed_wreck(&l.owner,&l.center,serial) {return None;}
        let yard=self.place_coordinates(&l.station)?;
        if ground_distance_metres(yard,point)<=250. || kg<=self.recovered_kg(slot,serial)
            || !self.recovery_open(slot,serial) {return None;}
        let net=self.transport.network();
        let held=self.armies.motors.rescue.latest(slot).filter(|r|r.state==Arrival::Held);
        net.segments().filter(|e|e.mode==TransportMode::Road && e.bidirectional && !e.prototype_only
            && (e.from==l.station || e.to==l.station) && held.is_none_or(|r|r.trip.edge==e.id))
            .filter_map(|e|{
                let end=if e.from==l.station {&e.to} else {&e.from};
                let d=self.administrative_opening.station_district(net,end)?;
                let p=self.place_coordinates(end)?;
                let road=self.transport.road_metres(&e.id)?;
                if self.supply_controller(d)!=Some(l.owner.as_str()) || self.administration().get(d)?.contested
                    || self.validate_concession_entry(&l.owner,p).is_err() || !(1..=56_250).contains(&road)
                    || !net.availability(&e.id)?.open {return None;}
                let approach=if let Some(r)=held {r.trip.approach} else {self.tow_path(&l.owner,p,point)?};
                if approach>5000 || approach+road>56_250 {return None;}
                Some((serial,kg,e.id.clone(),end.clone(),road,approach))
            }).min_by_key(|r|r.4+r.5)
    }

    pub(in crate::formal_bootstrap) fn recovery_study_site(&self,owner:&str)->bool {
        let day=self.clock.current_day()+1;
        self.armies.motors.fleet.iter().any(|(slot,v)|v.purchase.load.owner==owner
            && (self.recovery_quote(slot,day).is_some_and(|(t,out,_)|t.original.is_none() && out.is_some())
                || self.recovery_course(owner,slot,day)))
            || self.rail_recovery_study(owner)
    }
    fn recovery_course(&self,o:&str,slot:&str,day:i64)->bool {
        let Some(l)=self.drill_truck(o,slot) else{return false;};
        if !self.heavy_vehicle_at(o,&l.station){return false;}
        let minute=day*MINUTES_PER_DAY;
        let net=self.transport.network();
        net.segments().any(|e|{
            if e.mode!=TransportMode::Road || e.prototype_only || !e.bidirectional
                || !(e.from==l.station || e.to==l.station) || !self.road_drill_authorized(&e.id,o){return false;}
            let end=if e.from==l.station{&e.to}else{&e.from};
            let Some(d)=self.transport.road_metres(&e.id).filter(|&m|(1..=56_250).contains(&m)) else{return false;};
            let fuel=(6*d+9999)/10000;
            // Price a tools run and one loaded return slot, never mark the tank wrecked.
            let Some(out)=self.transport.recovery_road(&e.id,&l.station,end,1,minute,(3740+KIT_KG+fuel) as u32) else{return false;};
            let travel=(d+249)/250;
            let at=out.arrival_minute().max(minute+travel)+120;
            let Some(back)=self.transport.recovery_road(&e.id,end,&l.station,1,at,4740) else{return false;};
            let hours=(back.arrival_minute().max(at+travel)-minute+59)/60;
            hours<=8 && self.drill_budget(o,&l.center,&[("steel",STEEL),("machinery",TOOLS),("kerosene",fuel)],hours+4)
        })
    }
    fn recovery_trip(&self,slot:&str,day:i64)->Option<(Trip,Option<Plan>,Plan)> {
        if !self.technology_known_by(&self.recovery_load(slot)?.owner,TECH,day-1) {return None;}
        self.recovery_quote(slot,day)
    }

    fn recovery_quote(&self,slot:&str,day:i64)->Option<(Trip,Option<Plan>,Plan)> {
        let b=&self.armies.motors;
        let v=b.fleet.get(slot)?;
        let l=&v.purchase.load;
        let owner=&l.owner;
        let manual=self.player_directs(owner);
        let prev=b.rescue.latest(slot);
        if b.held.contains_key(slot) || b.duty.contains_key(slot) || b.permit(owner,&l.station).is_some()
            || b.towing.ordered(slot) || b.towing.ran(slot,day) || b.engineers.ordered(slot) || b.engineers.busy(slot,day)
            || prev.is_some_and(|r|r.trip.day>=day || r.state==Arrival::Moving)
            || i64::from(v.latest.as_ref().unwrap_or(&v.purchase).day)>=day
            || self.supply_controller(l.site)!=Some(owner) || self.fiscal_district_owner(l.site)!=Some(owner)
            || self.administration().get(l.site)?.contested || self.military_pay_overdue(owner)
            || self.ledger.disputed(&v.purchase.batch())
            || self.ledger.disputed(&format!("{}:set",v.purchase.batch()))
            || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || !manual && self.fiscal_standing(owner).is_some_and(|s|s.under_pressure)
            || ["consumables","machinery","kerosene","steel"].iter().any(|g|self.org_registry.allocation.stopped(owner,g))
            {return None;}
        let (serial,kg,edge,pickup,road,approach)=self.recovery_route(slot)?;
        let held=prev.filter(|r|r.state==Arrival::Held);
        let minute=day.checked_mul(MINUTES_PER_DAY)?;
        let node=self.macro_economy.local.get(&l.center)?;
        let rate=node.paid_sector_work(minute)[1].0?;
        let mut t=Trip{day,serial,slot:slot.into(),edge,pickup,road,approach,kg:0,original:held.map(|r|r.back),
            rate,hours:0,oil:0,parts:0,steel:0,outward:0,inward:0};
        let mut at=minute;
        let out=if held.is_none() {
            let plan=self.transport.recovery_road(&t.edge,&l.station,&t.pickup,1,at,t.gross(false))?;
            if t.fuel()+KIT_KG>1000 {return None;}
            t.outward=plan.fare_centimes();
            let quote=|g,n|self.macro_economy.construction_input_quote(&node.unit,&l.center,g,n).ok();
            t.oil=quote("kerosene",t.fuel())?;
            t.parts=quote("machinery",TOOLS)?;
            t.steel=quote("steel",STEEL)?;
            // Two hours on site for two fitters; the driver waits. Neither
            // direction can run faster than 15 km/h even on a fast line.
            at=plan.arrival_minute().max(minute+(road+249)/250)+120+(2*approach+249)/250;
            Some(plan)
        } else {None};
        let mut back=None;
        for slots in [2,1] {
            t.kg=held.map_or((kg-self.recovered_kg(slot,serial)).min(slots*1000-t.fuel()),|r|r.trip.kg);
            if t.kg<=0 {return None;}
            back=self.transport.recovery_road(&t.edge,&t.pickup,&l.station,t.slots(),at,t.gross(true));
            if back.is_some() || held.is_some() {break;}
        }
        let back=back?;
        t.inward=back.fare_centimes();
        t.hours=(back.arrival_minute().max(at+(road+249)/250)-minute+59)/60;
        let total=t.total()?;
        let cash=self.ledger.default_account(owner)?;
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(cash.account_id));
        if total>cash.available || i128::from(total)>free/if manual {1}else{10}
            || self.ledger.has_payment_batch(&t.batch()) || self.ledger.retired_order(&t.batch()) {return None;}
        Some((t,out,back))
    }

    pub(in crate::formal_bootstrap) fn dispatch_recovery(&mut self,day:i64,minute:i64,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        if self.armies.motors.fleet.is_empty() {return Ok(());}
        let slots=self.armies.motors.fleet.keys().cloned().collect::<Vec<_>>();
        for slot in slots {
            let Some((t,out,back))=self.recovery_trip(&slot,day) else {continue};
            let l=self.recovery_load(&slot).unwrap().clone();
            let signed=self.armies.motors.rescue.orders.get(&slot);
            if (signed.is_some() || self.player_directs(&l.owner)) && signed!=Some(&t) {continue;}
            let center=&l.center;
            let node=&self.macro_economy.local[center];
            let unit=node.unit.clone();
            let market=self.macro_economy.markets()[&unit].id.clone();
            let seller=Ledger::market_account_id(&market);
            let Ok(worker)=self.ledger.opening_class_account(center,0) else {continue};
            let goods=t.goods();
            let costs=t.oil+t.steel+t.parts;
            let Some(input)=local.get_mut(center) else {continue};
            if (input.classes[0]*input.people).floor()<if out.is_some(){3.}else{1.}
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<t.work()*t.rate
                || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<t.outward+t.inward
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<costs
                || MAX_AMOUNT-node.receipts_due<costs
                || t.invoices(&seller,&worker,out.as_ref().map(|_|0),0).iter()
                    .any(|(k,..)|self.ledger.payment(k).is_some() || self.ledger.retired_order(k))
                || !self.macro_economy.reserve_motor_hours(center,day,input,l.site,t.work()) {continue;}
            if let Err(e)=self.review_budget_bill(&l.owner,Bill::Army(1)) {
                input.hours+=t.work() as f64;
                *input.resources.district_budget(l.site).unwrap()+=t.work() as f64;
                if is_veto(&e) {continue;}
                return Err(e);
            }
            let payer=self.ledger.treasury_account(&l.owner)?;
            let ledger=&mut self.ledger;
            let economy=&mut self.macro_economy;
            let lots=goods.iter().map(|&(g,n,_)|(g,n)).collect::<Vec<_>>();
            let (out,back)=self.transport.book_recovery(out,back,|a,b|{
                let rows=t.invoices(&seller,&worker,a,b);
                let legs=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:r}).collect::<Vec<_>>();
                if lots.is_empty() {return ledger.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new());}
                economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                    if !prices.iter().copied().eq(goods.iter().map(|g|g.2)) {return Err(invalid("装甲回收用料报价变化"));}
                    ledger.with_market_seller(&market,|book|book.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new()))
                })
            })?;
            self.armies.motors.rescue.runs.insert(back,Run{trip:t,out,back,state:Arrival::Moving});
        }
        self.armies.motors.rescue.orders.retain(|_,t|t.day>day);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_recovery(&mut self)->io::Result<()> {
        let minute=self.clock.snapshot().total_minutes;
        let b=&mut self.armies.motors;
        for r in b.rescue.runs.values_mut().filter(|r|r.state==Arrival::Moving) {
            let l=&b.fleet[&r.trip.slot].purchase.load;
            if r.out.is_some_and(|id|self.transport.completed(id)!=Some(r.trip.pickup.as_str())) {continue;}
            if self.transport.completed(r.back)==Some(l.station.as_str()) {r.state=Arrival::Returned;}
            else if self.transport.held(r.back)==Some(r.trip.pickup.as_str()) {
                let unused=self.transport.unused_fare(r.back).unwrap_or(0);
                let account=format!("account:treasury:{}",l.owner);
                if unused!=r.trip.inward || self.ledger.room_for_receipt(&account).unwrap_or(0)<unused {continue;}
                self.ledger.transfer(&r.refund(),TRANSPORT_ACCOUNT,&account,unused,minute,
                    "transport_refund",&format!("transport:{}",r.back))?;
                r.state=Arrival::Held;
            } else {continue;}
            let market=&self.macro_economy.markets()[&self.macro_economy.local[&l.center].unit].id;
            for id in r.out.into_iter().chain([r.back]) {
                if self.transport.completed(id).is_some() {self.transport.earn_line_fare(id,market);}
                self.transport.finish(id);
            }
        }
        Ok(())
    }
    fn valid_recovery_trip(&self,t:&Trip)->Option<i64> {
        let l=self.recovery_load(&t.slot)?;
        let (_,lost,point,total)=self.wreck_at(&l.owner,&l.center,Some(t.serial))?;
        let b=&self.armies.motors;
        let v=b.fleet.get(&t.slot)?;
        let to=self.place_coordinates(&t.pickup)?;
        let e=self.transport.network().segment(&t.edge)?;
        if t.day<lost || t.day<=i64::from(v.purchase.day) || t.day>self.clock.current_day()+1
            || t.total().is_none() || t.approach>5000 || !e.bidirectional || e.mode!=TransportMode::Road
            || !(e.from==t.pickup && e.to==l.station || e.to==t.pickup && e.from==l.station)
            || !self.technology_known_by(&l.owner,TECH,t.day-1)
            || self.transport.road_metres(&t.edge)?!=t.road
            || ground_distance_metres(to,point).ceil() as i64!=t.approach
            || b.towing.ran(&t.slot,t.day) || b.engineers.busy(&t.slot,t.day)
            || v.trips().any(|r|i64::from(r.day)==t.day) {return None;}
        Some(total)
    }

    pub(super) fn validate_recovery(&self)->io::Result<()> {
        let b=&self.armies.motors;
        let book=&b.rescue;
        let today=self.clock.current_day();
        let mut used=BTreeSet::new();
        let mut freight=BTreeMap::<(&str,u32),i64>::new();
        let mut last=BTreeMap::<&str,&Run>::new();
        let bad=||invalid("装甲回收车辆、运票、实付工料或损坏部件不符");
        for (&id,r) in &book.runs {
            let t=&r.trip;
            let total=self.valid_recovery_trip(t).ok_or_else(bad)?;
            let leg=self.transport.road_shift_minutes(&t.edge,r.back,t.day).ok_or_else(bad)?;
            let duration=if r.out.is_some(){2*leg+120+(2*t.approach+249)/250}else{leg};
            if (duration+59)/60!=t.hours {return Err(bad());}
            let l=self.recovery_load(&t.slot).unwrap();
            let previous=last.insert(&t.slot,r);
            let held=previous.filter(|x|x.state==Arrival::Held);
            if id==0 || id!=r.back || t.day>today || !self.recovery_paid(r)
                || !used.insert(id) || r.out.is_some_and(|a|a==0 || a.checked_add(1)!=Some(id) || !used.insert(a))
                || r.out.is_some()!=t.original.is_none() || t.original!=held.map(|x|x.back)
                || previous.is_some_and(|x|x.state==Arrival::Moving || x.trip.day>=t.day)
                || held.is_some_and(|x|x.trip.kg!=t.kg || x.trip.serial!=t.serial || x.trip.edge!=t.edge)
                || (r.state==Arrival::Held)!=self.ledger.has_payment(&r.refund(),TRANSPORT_ACCOUNT,
                    &format!("account:treasury:{}",l.owner),t.inward,"transport_refund",&format!("transport:{id}")) {
                return Err(bad());
            }
            let kg=freight.entry((&t.slot,t.serial)).or_default();
            if t.kg>total-*kg {return Err(bad());}
            if r.state==Arrival::Returned {*kg+=t.kg;}
            for ticket in r.out.into_iter().chain([id]) {
                let gross=t.gross(ticket==id);
                if !self.transport.vehicle_fits(&t.edge,gross) {return Err(bad());}
                if r.state!=Arrival::Moving {
                    if self.transport.plan(ticket).is_some() {return Err(bad());}
                    continue;
                }
                let p=self.transport.plan(ticket).filter(|p|p.vehicle_matches(gross)).ok_or_else(bad)?;
                let (a,z,n,f)=if ticket==id {(&t.pickup,&l.station,t.slots(),t.inward)}
                    else {(&l.station,&t.pickup,1,t.outward)};
                if self.transport.traffic(ticket)!=Some(Traffic::Trade) || p.route().legs.len()!=1
                    || p.route().legs[0].segment_id!=t.edge || p.route().from!=*a || p.route().to!=*z
                    || p.load_units()!=n || p.fare_centimes()!=f || p.first_departure_minute()<t.day*MINUTES_PER_DAY
                    || p.arrival_minute()>t.day*MINUTES_PER_DAY+60*t.hours
                    || ticket==id && r.out.is_some_and(|k|self.transport.plan(k)
                        .is_none_or(|out|out.arrival_minute()+120>p.first_departure_minute())) {return Err(bad());}
            }
        }
        for (slot,t) in &book.orders {
            let total=self.valid_recovery_trip(t).ok_or_else(bad)?;
            let previous=book.latest(slot);
            if t.slot!=*slot || t.day!=today+1 || t.kg>total-self.recovered_kg(slot,t.serial)
                || previous.is_some_and(|r|r.state==Arrival::Moving)
                || t.original!=previous.filter(|r|r.state==Arrival::Held).map(|r|r.back)
                || b.held.contains_key(slot) || b.towing.ordered(slot) || b.engineers.ordered(slot)
                || self.ledger.has_payment_batch(&t.batch()) {return Err(bad());}
        }
        Ok(())
    }

    pub(super) fn recovery_choices(&self,owner:&str)->Vec<(String,String)> {
        let b=&self.armies.motors;
        let mut rows=Vec::new();
        let today=self.clock.current_day();
        for (slot,v) in &b.fleet {
            let l=&v.purchase.load;
            if l.owner!=owner {continue;}
            if let Some(t)=b.rescue.orders.get(slot) {
                rows.push((format!("motor:recover-cancel:{}",t.key()),format!("撤回装甲回收单 · {} · 第{}日",l.station,t.day)));
            }
            let Some((serial,_,_,total))=self.wreck_at(owner,&l.center,None) else {continue};
            if self.rail_claimed_wreck(owner,&l.center,serial){continue;}
            let kg=self.recovered_kg(slot,serial);
            let state=match b.rescue.latest(slot).map(|r|&r.state) {
                Some(Arrival::Moving)=>"回收车在途",
                Some(Arrival::Held)=>"回程中断，车辆与部件留站",
                _ if kg==total=>"已入维修序列",
                _=>"待分批拆运",
            };
            rows.push((String::new(),format!("{} · {state} · 已送回{kg}/{total}千克",l.station)));
            if b.rescue.orders.contains_key(slot) {continue;}
            if let Some((t,_,_))=self.recovery_trip(slot,today+1) {
                let job=if t.original.is_some() {"续订回程，沿用车上煤油与拆运件".to_string()}
                    else {format!("往返煤油{}千克，机械0.004组、钢20千克、技工4小时",t.fuel())};
                rows.push((t.key(),format!("次日回收{}千克 · {} → {} · 公路单程{}米、接近段{}米 · {job} · 司机{}小时 · 路费{} · 总额{}",
                    t.kg,t.pickup,l.station,t.road,t.approach,t.hours,self.organization_currency(owner).amount(t.outward+t.inward),
                    self.organization_currency(owner).amount(t.total().unwrap()))));
            }
        }
        rows
    }

    pub(super) fn sign_recovery(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.starts_with("motor:recover-cancel:") {
            self.armies.motors.rescue.orders.retain(|_,t|format!("motor:recover-cancel:{}",t.key())!=key);
            return Ok(());
        }
        let candidate=self.armies.motors.fleet.iter().filter(|(_,v)|v.purchase.load.owner==owner)
            .filter_map(|(slot,_)|self.recovery_trip(slot,self.clock.current_day()+1))
            .find(|(t,_,_)|t.key()==key).ok_or_else(||invalid("装甲回收车、损坏部件或道路报价变化"))?.0;
        self.armies.motors.rescue.orders.insert(candidate.slot.clone(),candidate);
        Ok(())
    }

    pub(super) fn recovery_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.flatcar_adoption(owner,out);
        if !out.has(TECH) {return;}
        for t in self.armies.motors.rescue.orders.values().filter(|t|self.recovery_load(&t.slot).is_some_and(|l|l.owner==owner)) {
            out.signed(TECH,t.day-1,&t.edge,"装甲回收派车单");
        }
        for r in self.armies.motors.rescue.runs.values().filter(|r|r.state==Arrival::Returned) {
            let t=&r.trip;
            if self.recovery_load(&t.slot).is_some_and(|l|l.owner==owner) && self.recovery_open(&t.slot,t.serial) {
                out.used(TECH,t.day,&t.edge,t.kg,"千克拆运部件已到站");
            }
        }
    }
}
