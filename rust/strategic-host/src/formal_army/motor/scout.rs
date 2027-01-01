// A protected patrol employs a station crew. They bring back a written
// report. No radio, combat slot or borrowed field specialist is implied.
use super::*;
#[path="scout_radio.rs"]
mod scout_radio;
use crate::formal_ledger::TRANSPORT_ACCOUNT;
use crate::transport::{TransportMode,operations::{Plan,Traffic}};

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Desk {
    orders:BTreeMap<String,Patrol>,
    latest:BTreeMap<String,Run>,
    history:Vec<Run>,
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Patrol {
    slot:String,day:i64,station:String,edge:String,to:String,metres:i64,
    outbound:i64,inbound:i64,oil:i64,rate:i64,held:Option<u64>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    manual:bool,
    task:Patrol,out:Option<u64>,back:u64,observed:Option<Sighting>,returned:Option<i64>,held:bool,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Sighting {enemy:String,owner:String,point:[f64;2],minute:i64}

impl Desk {
    pub(super) fn empty(&self)->bool {self.orders.is_empty() && self.latest.is_empty() && self.history.is_empty()}
    fn runs(&self)->impl Iterator<Item=&Run> {self.latest.values().chain(&self.history)}
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.runs().flat_map(|r|std::iter::once(r.task.batch()).chain(r.held.then(||r.refund())))
    }
}
impl Run {
    fn refund(&self)->String {format!("scout-refund:{}",self.back)}
    fn underway(&self)->bool {!self.held && self.returned.is_none()}
}
impl Patrol {
    fn batch(&self)->String {format!("scout-trip:{}:{}",self.slot,self.day)}
    fn key(&self)->String {format!("motor:chassis:patrol:{self:?}")}
    fn fuel(&self)->i64 {(self.metres*8+9999)/10000}
    fn gross(&self,back:bool)->u32 {
        // One machinery set, the installed plate and the three hired crew.
        let fuel=if back {(self.metres*4+9999)/10000}else{self.fuel()};
        3500+750+3*80+fuel as u32
    }
    fn total(&self)->Option<i64> {
        if self.rate<=0 || self.inbound<=0 || !(1..=52_500).contains(&self.metres)
            || if self.held.is_some(){self.outbound!=0 || self.oil!=0}else{self.outbound<=0 || self.oil<=0} {return None;}
        self.rate.checked_mul(24)?.checked_add(self.oil)?.checked_add(self.inbound)?.checked_add(self.outbound).filter(|&n|n<=MAX_AMOUNT)
    }
    fn bills(&self,market:&str,worker:&str,out:Option<u64>,back:u64)->Vec<(String,String,i64,&'static str,String)> {
        let b=self.batch();
        let mut rows=vec![(format!("{b}:crew"),worker.into(),24*self.rate,"wage",self.key()),
            (format!("{b}:back"),TRANSPORT_ACCOUNT.into(),self.inbound,"freight",format!("transport:{back}"))];
        if let Some(n)=out {
            rows.push((format!("{b}:out"),TRANSPORT_ACCOUNT.into(),self.outbound,"freight",format!("transport:{n}")));
            rows.push((format!("{b}:oil"),market.into(),self.oil,"goods","kerosene".into()));
        }
        rows
    }
}

impl InitialWorld {
    fn scout_station<'a>(&'a self,o:&'a Order)->Option<&'a str> {
        o.center.strip_prefix("market:center:").or_else(||
            self.transport.network().area_node(&self.macro_economy.local.get(&o.center)?.unit))
    }
    fn scout_staff(&self,o:&Order,d:AdminId)->bool {
        self.scout_staff_after(o,d,None)
    }
    fn scout_staff_after(&self,o:&Order,d:AdminId,electrician:Option<&str>)->bool {
        let Some(markets)=self.administrative_market_book() else {return false};
        markets.pool_markets.iter().filter(|(_,c)|**c==o.center).any(|(pool,c)|{
            let Some(n)=self.population.resident_pool(pool).filter(|&n|n>0) else {return false};
            let local=markets.district_resident_portions(pool,c,n,self.population.named_in_pool(pool)).get(&d).copied().unwrap_or(0);
            let required=if electrician==Some(pool.as_str()){4u64}else{3};
            if local<required {return false;}
            let serving=self.armies.units.values().filter(|a|a.pool==*pool).map(|a|{
                let roster=a.effective_composition();
                roster.artillery.saturating_add(roster.armor)
            }).fold(0u64,u64::saturating_add);
            self.population.service_skills(pool,self.clock).is_some_and(|s|
                u128::from(s.maximum(n,serving))*u128::from(local)>=u128::from(required)*u128::from(n))
        })
    }
    fn scout_post(&self,o:&Order,d:AdminId)->bool {
        let Some(a)=self.armies.units.get(&o.army) else {return false};
        self.chassis_unit(&o.army,d,&o.owner) && a.condition.organization_bp>=7500
            && self.scout_station(o).is_some_and(|s|self.controlled_logistics_station(&o.owner,d,a.point)==Some(s))
            && self.technology_known_by(&o.owner,"open_order_tactics",self.clock.current_day())
            && a.equipped_personnel().0>a.effective_composition().cavalry
            && self.scout_staff(o,d)
    }
    pub(super) fn scout_site(&self,o:&Order,d:AdminId)->bool {
        self.active_opponent(&o.owner).is_some() && self.scout_post(o,d)
            && self.scout_leg(o,None,i64::from(o.day).max(self.clock.current_day()+1)).is_some()
    }
    pub(in crate::formal_bootstrap) fn scout_study_site(&self,owner:&str)->bool {
        self.armies.motors.chassis.quotes.values().any(|o|o.car && o.owner==owner && self.chassis_live(o))
    }

    pub(in crate::formal_bootstrap) fn finish_scout_cars(&mut self,day:u32,makers:&BTreeMap<String,Vec<String>>,
        local:&mut BTreeMap<String,LocalInputs>,used:&mut BTreeSet<String>)->io::Result<()> {
        let w=&mut self.armies.motors.chassis;
        w.permits.retain(|_,p|i64::from(day)-p.day<=TERM);
        w.quotes.retain(|_,q|day.saturating_sub(q.day)<=TERM as u32);
        if self.armies.units.is_empty() {return Ok(());}
        for (center,firms) in makers {
            let Some(input)=local.get_mut(center) else {continue};
            let options=firms.iter().filter(|f|!used.contains(*f)).filter_map(|maker|{
                let p=self.funded_site_base(maker)?;
                let d=p.district_id;
                let owner=self.supply_controller(d)?;
                if self.active_opponent(owner).is_none() || self.armies.motors.chassis.cars.contains_key(&depot(owner,center))
                    || p.outputs.get("machinery")?.checked_mul(*self.enterprises.industry_daily_batches.get(maker)?)?<1000
                    || !self.technology_known_by(owner,"open_order_tactics",i64::from(day)-1) {return None;}
                let node=self.macro_economy.local.get(center)?;
                let mut o=Order{car:true,plate:None,owner:owner.into(),maker:maker.clone(),center:center.clone(),day,
                    output:self.truck_shift(p,day)?,army:String::new(),base:self.macro_economy.truck_set_price(center)?,
                    rate:node.paid_sector_work(i64::from(day)*MINUTES_PER_DAY)[1].0?,kit:None,
                    steel:self.macro_economy.construction_input_quote(&node.unit,center,"steel",750).ok()?};
                o.total()?;
                for id in self.armies.units.keys() {
                    o.army=id.clone();
                    if self.chassis_live(&o) {self.specify_plate(&mut o,input.hours);return Some(o);}
                }
                None
            });
            let Some(o)=options.min_by_key(|o|(!self.chassis_permitted(o,&o.owner)
                || !self.chassis_permitted(o,&self.funded_site_base(&o.maker).unwrap().organization()),o.total())) else {continue};
            if self.accept_chassis(&o,input)? {used.insert(o.maker.clone());}
            else {self.armies.motors.chassis.quotes.insert(o.quote_slot(),o);}
        }
        Ok(())
    }

    fn scout_leg(&self,o:&Order,held:Option<&Run>,day:i64)->Option<(Patrol,Option<Plan>,Plan)> {
        let from=self.scout_station(o)?;
        let at=day*MINUTES_PER_DAY;
        let node=self.macro_economy.local.get(&o.center)?;
        let rate=node.paid_sector_work(at)[1].0?;
        let net=self.transport.network();
        let radio=self.scout_set_kg(&o.army,&o.batch(),day)?;
        net.segments().filter(|e|e.mode==TransportMode::Road && !e.prototype_only && e.bidirectional
            && (e.from==from || e.to==from) && held.is_none_or(|r|r.task.edge==e.id))
            .filter_map(|e|{
                let to=if e.from==from {&e.to}else{&e.from};
                let end=self.place_coordinates(to)?;
                let d=self.administrative_opening.station_district(net,to)?;
                if self.supply_controller(d)!=Some(o.owner.as_str()) || self.validate_concession_entry(&o.owner,end).is_err()
                    || !net.availability(&e.id)?.open {return None;}
                let metres=self.transport.road_metres(&e.id)?;
                if !(1..=52_500).contains(&metres) {return None;}
                let mut task=Patrol{slot:o.slot(),day,station:from.into(),edge:e.id.clone(),to:to.clone(),metres,
                    rate,oil:0,outbound:0,inbound:0,held:held.map(|r|r.back)};
                let mut ready=at;
                let out=if held.is_none() {
                    let near=self.armies.units.iter().any(|(id,a)|self.scout_target(o,id,a,end));
                    if !near {return None;}
                    let p=self.transport.recovery_road(&e.id,from,to,5,at,task.gross(false)+radio)?;
                    task.oil=self.macro_economy.construction_input_quote(&node.unit,&o.center,"kerosene",task.fuel()).ok()?;
                    task.outbound=p.fare_centimes();
                    ready=p.arrival_minute().max(at+(metres+249)/250)+60;
                    Some(p)
                } else {None};
                let back=self.transport.recovery_road(&e.id,to,from,5,ready,task.gross(true)+radio)?;
                if back.arrival_minute().max(ready+(metres+249)/250)>at+480 {return None;}
                task.inbound=back.fare_centimes();
                task.total()?;
                Some((task,out,back))
            }).min_by_key(|(t,..)|t.total())
    }
    fn scout_target(&self,o:&Order,id:&str,a:&StrategicArmy,end:[f64;2])->bool {
        a.strength>0 && self.military_counter_public(a) && !self.army_unavailable_for_land(id)
            && self.at_war(&o.owner,&a.government) && ground_distance_metres(a.point,end)<=2000.
            && (a.point==end || self.administrative_opening.land_segment(end,a.point).unwrap_or(false))
    }

    pub(in crate::formal_bootstrap::army::motor) fn patrol_assigned_today(&self,id:&str,day:i64)->bool {
        let w=&self.armies.motors.chassis;
        w.cars.iter().any(|(k,o)|o.army==id && (w.patrols.orders.get(k).is_some_and(|t|t.day==day)
            || w.patrols.latest.get(k).is_some_and(|r|r.task.day==day)))
    }
    fn next_scout(&self,o:&Order,day:i64)->Option<(Patrol,Option<Plan>,Plan)> {
        if self.medium_assigned_today(&o.army,day){return None;}
        let owner=&o.owner;
        let prior=self.armies.motors.chassis.patrols.latest.get(&o.slot());
        let manual=self.player_directs(owner);
        let d=self.funded_site_base(&o.maker)?.district_id;
        if day<=i64::from(o.day) || prior.is_some_and(|r|r.task.day>=day || r.underway())
            || !self.uncontested_chassis(o) || self.military_pay_overdue(owner)
            || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || !manual && self.fiscal_standing(owner).is_some_and(|s|s.under_pressure)
            || ["kerosene","consumables","machinery"].iter().any(|g|self.org_registry.allocation.stopped(owner,g))
            || self.supply_controller(d)!=Some(owner) || !self.scout_staff(o,d)
            || !prior.is_some_and(|r|r.held) && !self.scout_post(o,d) {return None;}
        let plans=self.scout_leg(o,prior.filter(|r|r.held),day)?;
        let t=&plans.0;
        let total=t.total()?;
        let account=self.ledger.default_account(owner)?;
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(account.account_id));
        if total>account.available || i128::from(total)>free/if manual {1}else{10}
            || self.ledger.has_payment_batch(&t.batch()) || self.ledger.retired_order(&t.batch()) {return None;}
        Some(plans)
    }
    pub(in crate::formal_bootstrap) fn dispatch_scouts(&mut self,day:i64,minute:i64,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let cars=self.armies.motors.chassis.cars.values().cloned().collect::<Vec<_>>();
        let mut staffed=BTreeSet::new();
        for o in cars {
            let Some((t,out,back))=self.next_scout(&o,day) else {continue};
            let desk=&self.armies.motors.chassis.patrols;
            let signed=desk.orders.get(&t.slot);
            let manual=signed.is_some();
            if (signed.is_some() || self.player_directs(&o.owner)) && signed!=Some(&t) {continue;}
            let d=self.funded_site_base(&o.maker).unwrap().district_id;
            if staffed.contains(&d) {continue;}
            let node=&self.macro_economy.local[&o.center];
            let unit=node.unit.clone();
            let market=self.macro_economy.markets()[&unit].id.clone();
            let seller=Ledger::market_account_id(&market);
            let Ok(worker)=self.ledger.opening_class_account(&o.center,0) else {continue};
            let Some(input)=local.get_mut(&o.center) else {continue};
            if input.people*input.classes[0]<3. || MAX_AMOUNT-node.receipts_due<t.oil
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<t.oil
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<24*t.rate
                || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<t.inbound+t.outbound
                || t.bills(&seller,&worker,out.as_ref().map(|_|0),0).iter().any(|(k,..)|
                    self.ledger.payment(k).is_some() || self.ledger.retired_order(k))
                || !self.macro_economy.reserve_motor_hours(&o.center,day,input,d,24) {continue;}
            if let Err(e)=self.review_budget_bill(&o.owner,Bill::Army(3)) {
                input.hours+=24.;
                *input.resources.district_budget(d).unwrap()+=24.;
                if is_veto(&e) {continue;}
                return Err(e);
            }
            let payer=self.ledger.treasury_account(&o.owner)?;
            let ledger=&mut self.ledger;
            let economy=&mut self.macro_economy;
            let (out,back)=self.transport.book_recovery(out,back,|a,b|{
                let rows=t.bills(&seller,&worker,a,b);
                let legs=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:r}).collect::<Vec<_>>();
                if a.is_none() {return ledger.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new());}
                economy.purchase_construction_inputs(&unit,&o.center,&[("kerosene",t.fuel())],|prices|{
                    if prices!=[t.oil] {return Err(invalid("侦察车煤油价格变化"));}
                    ledger.with_market_seller(&market,|l|l.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new()))
                })
            })?;
            staffed.insert(d);
            let desk=&mut self.armies.motors.chassis.patrols;
            if let Some(old)=desk.latest.insert(t.slot.clone(),Run{manual,task:t,out,back,held:false,returned:None,observed:None}) {
                desk.history.push(old);
            }
        }
        let watched=self.scout_watches();
        let cars=&self.armies.motors.chassis.cars;
        let desk=&mut self.armies.motors.chassis.patrols;
        desk.history.retain(|r|r.manual || r.held || r.task.held.is_some()
            || watched.contains(&(r.task.day,cars[&r.task.slot].batch()))
            || !self.ledger.before_window((r.task.day+1)*MINUTES_PER_DAY-1)
            || self.ledger.disputed(&r.task.batch()) || ["crew","oil","out","back"].iter()
                .any(|k|self.ledger.disputed(&format!("{}:{k}",r.task.batch()))));
        desk.orders.retain(|_,t|t.day>day);
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn scout_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.armies.motors.chassis.patrols.latest.values().filter(|r|r.underway()).flat_map(|r|r.out.into_iter().chain([r.back]))
    }
    pub(in crate::formal_bootstrap) fn settle_scouts(&mut self)->io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        let slots=self.armies.motors.chassis.patrols.latest.iter().filter(|(_,r)|r.underway()).map(|(k,_)|k.clone()).collect::<Vec<_>>();
        for slot in slots {
            let w=&self.armies.motors.chassis;
            let o=&w.cars[&slot];
            let r=&w.patrols.latest[&slot];
            let t=&r.task;
            if r.out.is_some_and(|id|self.transport.completed(id)!=Some(t.to.as_str())) {continue;}
            let mut sight=None;
            let due=self.transport.plan(r.back).ok_or_else(||invalid("缺少侦察车回票"))?.first_departure_minute();
            if r.out.is_some() && r.observed.is_none() && (due-60..due).contains(&now) {
                let end=self.place_coordinates(&t.to).ok_or_else(||invalid("侦察站位置无效"))?;
                sight=self.armies.units.iter().find(|(id,a)|self.scout_target(o,id,a,end))
                    .map(|(id,a)|Sighting{enemy:id.clone(),owner:a.government.clone(),point:a.point,minute:now});
            }
            let returned=self.transport.completed(r.back)==Some(t.station.as_str());
            let held=self.transport.held(r.back)==Some(t.to.as_str());
            // A report can only leave the car at the station where the
            // receiving formation is still present. No remote hand-off.
            let handed=returned && now/MINUTES_PER_DAY==t.day && self.armies.units.get(&o.army).is_some_and(|a|
                a.strength>0 && a.government==o.owner && self.home_commands_army(a)
                    && !self.army_unavailable_for_land(&o.army) && !self.military_refuses_orders(&o.army)
                    && self.deployed_district(a).and_then(|d|self.controlled_logistics_station(&o.owner,d,a.point))
                        ==Some(t.station.as_str()));
            if held {
                let account=format!("account:treasury:{}",o.owner);
                if self.transport.unused_fare(r.back)!=Some(t.inbound) || self.ledger.room_for_receipt(&account).unwrap_or(0)<t.inbound {continue;}
                self.ledger.transfer(&r.refund(),TRANSPORT_ACCOUNT,&account,t.inbound,now,"transport_refund",&format!("transport:{}",r.back))?;
            }
            if returned || held {
                let market=&self.macro_economy.markets()[&self.macro_economy.local[&o.center].unit].id;
                for id in r.out.into_iter().chain([r.back]) {
                    if self.transport.completed(id).is_some() {self.transport.earn_line_fare(id,market);}
                    self.transport.finish(id);
                }
            }
            let r=self.armies.motors.chassis.patrols.latest.get_mut(&slot).unwrap();
            let transmit=sight.is_some();
            if transmit {r.observed=sight;}
            if (returned && !handed) || held {r.observed=None;}
            if returned {r.returned=Some(now);}
            r.held=held;
            if transmit {self.scout_signal(&slot);}
        }
        Ok(())
    }

    fn valid_patrol(&self,t:&Patrol)->Option<&Order> {
        let o=self.armies.motors.chassis.cars.get(&t.slot)?;
        let e=self.transport.network().segment(&t.edge)?;
        if t.day<=i64::from(o.day) || t.day>self.clock.current_day()+1 || t.total().is_none()
            || self.scout_station(o)?!=t.station || e.mode!=TransportMode::Road || !e.bidirectional
            || !((e.from==t.station && e.to==t.to)||(e.to==t.station && e.from==t.to))
            || self.transport.road_metres(&t.edge)?!=t.metres
            {return None;}
        Some(o)
    }

    pub(super) fn validate_scouts(&self)->io::Result<()> {
        let desk=&self.armies.motors.chassis.patrols;
        let bad=||invalid("装甲汽车侦察单、出勤或返程记录无效");
        let today=self.clock.current_day();
        let mut used=BTreeSet::new();
        let mut days=BTreeSet::new();
        let mut held=BTreeMap::new();
        for r in desk.history.iter().chain(desk.latest.values()) {
            let t=&r.task;
            let o=self.valid_patrol(t).ok_or_else(bad)?;
            let leg=self.transport.road_shift_minutes(&t.edge,r.back,t.day).ok_or_else(bad)?;
            let duration=if r.out.is_some(){2*leg+60}else{leg};
            if duration>480 || r.returned.is_some_and(|at|at<t.day*MINUTES_PER_DAY+duration) {return Err(bad());}
            let minute=t.day*MINUTES_PER_DAY;
            let node=self.macro_economy.local.get(&o.center).ok_or_else(bad)?;
            let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
            let worker=self.ledger.opening_class_account(&o.center,0)?;
            let payer=format!("account:treasury:{}",o.owner);
            if t.day>today || r.back==0 || !days.insert((&t.slot,t.day)) || !used.insert(r.back)
                || r.out.is_some_and(|a|a==0 || !used.insert(a) || a.checked_add(1)!=Some(r.back))
                || r.out.is_none()!=t.held.is_some()
                || t.held.is_some_and(|id|held.remove(&id)!=Some((&t.slot,&t.edge)))
                || !self.ledger.has_payment_batch(&t.batch())
                || t.bills(&seller,&worker,r.out,r.back).iter().any(|(k,to,n,kind,reference)|
                    self.ledger.payment_minute(k)!=Some(minute) || !self.ledger.has_payment(k,&payer,to,*n,kind,reference))
                || r.held!=self.ledger.has_payment(&r.refund(),TRANSPORT_ACCOUNT,&payer,t.inbound,"transport_refund",&format!("transport:{}",r.back))
                || r.returned.is_some_and(|at|r.held || at<minute || at>self.clock.snapshot().total_minutes)
                || r.observed.as_ref().is_some_and(|s|r.out.is_none() || s.enemy.is_empty() || s.owner==o.owner
                    || s.minute<minute+leg || s.minute>=minute+leg+60 || s.minute>self.clock.snapshot().total_minutes
                    || r.held || r.returned.is_some_and(|at|at<=s.minute || at/MINUTES_PER_DAY!=t.day)
                    || s.point.iter().any(|x|!x.is_finite())
                    || self.place_coordinates(&t.to).is_none_or(|p|ground_distance_metres(p,s.point)>2000.))
                {return Err(bad());}
            if r.held {held.insert(r.back,(&t.slot,&t.edge));}
            for id in r.out.into_iter().chain([r.back]) {
                let gross=t.gross(id==r.back)+self.scout_set_kg(&o.army,&o.batch(),t.day).ok_or_else(bad)?;
                if !self.transport.vehicle_fits(&t.edge,gross) {return Err(bad());}
                let plan=self.transport.plan(id);
                if !r.underway() {
                    if plan.is_some() {return Err(bad());}
                    continue;
                }
                let p=plan.filter(|p|p.vehicle_matches(gross)).ok_or_else(bad)?;
                let (from,to,fare)=if id==r.back {(&t.to,&t.station,t.inbound)}else{(&t.station,&t.to,t.outbound)};
                if self.transport.traffic(id)!=Some(Traffic::Trade) || p.load_units()!=5 || p.fare_centimes()!=fare
                    || p.route().legs.len()!=1 || p.route().legs[0].segment_id!=t.edge || p.route().from!=*from || p.route().to!=*to
                    || p.first_departure_minute()<minute || p.arrival_minute()>minute+480
                    || id==r.back && r.out.is_some_and(|k|self.transport.plan(k).is_none_or(|z|z.arrival_minute()+60>p.first_departure_minute()))
                    {return Err(bad());}
            }
        }
        if desk.history.iter().any(Run::underway) || desk.latest.iter().any(|(slot,r)|slot!=&r.task.slot)
            || desk.orders.iter().any(|(slot,t)|slot!=&t.slot || self.valid_patrol(t).is_none() || t.day!=today+1
                || desk.latest.get(slot).is_some_and(Run::underway)
                || t.held!=desk.latest.get(slot).filter(|r|r.held).map(|r|r.back) || self.ledger.has_payment_batch(&t.batch()))
            {return Err(bad());}
        Ok(())
    }

    pub(super) fn scout_choices(&self,owner:&str)->Vec<(String,String)> {
        let w=&self.armies.motors.chassis;
        let mut rows=Vec::new();
        for (slot,o) in &w.cars {
            if o.owner!=owner {continue;}
            let state=match w.patrols.latest.get(slot) {
                Some(r) if r.held=>"回程中断，已退回票，车辆停在邻站",
                Some(r) if r.underway()=>"在途",
                Some(r) if r.observed.is_some() && self.clock.current_day()<=r.task.day+1=>"已向原驻队交回纸报，限次日原目标",
                _=>"驻站",
            };
            rows.push((String::new(),format!("装甲汽车 · {} · {} · {state}",o.center,o.army)));
            if let Some(t)=w.patrols.orders.get(slot) {
                rows.push((format!("motor:chassis:patrol-cancel:{}",t.key()),format!("撤回第{}日公路侦察单 · {}",t.day,t.to)));
            } else if let Some((t,..))=self.next_scout(o,self.clock.current_day()+1) {
                let job=if t.held.is_some() {"续返，沿用车载煤油，不补发情报".into()}else{format!("往返侦察，煤油{}千克",t.fuel())};
                rows.push((t.key(),format!("次日{job} · {} · 单程{}米 · 三人24工时 · 含运费总款{}",
                    t.to,t.metres,self.organization_currency(owner).amount(t.total().unwrap()))));
            }
        }
        rows
    }
    pub(super) fn sign_scout(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.starts_with("motor:chassis:patrol-cancel:") {
            self.armies.motors.chassis.patrols.orders.retain(|_,t|format!("motor:chassis:patrol-cancel:{}",t.key())!=key);
            return Ok(());
        }
        let t=self.armies.motors.chassis.cars.values().filter(|o|o.owner==owner)
            .filter_map(|o|self.next_scout(o,self.clock.current_day()+1)).find(|(t,..)|t.key()==key)
            .ok_or_else(||invalid("侦察车队或公路票价变化"))?.0;
        self.armies.motors.chassis.patrols.orders.insert(t.slot.clone(),t);
        Ok(())
    }
    pub(super) fn scout_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(CAR) {return;}
        let w=&self.armies.motors.chassis;
        if let Some(p)=w.permits.get(owner).filter(|p|p.scouts.is_some()) {out.signed(CAR,p.day,&p.center,"装甲侦察车");}
        for (slot,o) in &w.cars {
            if owner!=o.owner || !self.uncontested_chassis(o) {continue;}
            out.installed(CAR,i64::from(o.day),&o.center,&o.army);
            if let Some(r)=w.patrols.latest.get(slot).filter(|r|r.returned.is_some() && r.out.is_some()) {
                out.used(CAR,r.task.day,&o.center,1,"趟实返公路巡察");
            }
        }
    }

    pub(in crate::formal_bootstrap::army) fn scout_notice(&self,id:&str)->u64 {
        let w=&self.armies.motors.chassis;
        if w.cars.is_empty() {return 0;}
        let today=self.clock.current_day();
        let Some(enemy)=self.armies.contact.values().find_map(|c|{
            let d=c.defender.as_ref()?;
            if c.attacker.id==id {Some(&d.id)} else if d.id==id {Some(&c.attacker.id)} else {None}
        }) else {return 0};
        let Some(a)=self.armies.units.get(enemy) else {return 0};
        w.patrols.runs().filter_map(|r|{
            let t=&r.task;
            let s=r.observed.as_ref()?;
            let o=w.cars.get(&t.slot)?;
            if t.day!=today-1 || r.returned?/MINUTES_PER_DAY!=t.day || o.army!=id || self.armies.units[id].government!=o.owner
                || s.enemy!=*enemy || s.point!=a.point || s.owner!=a.government || !self.at_war(&o.owner,&s.owner)
                || !self.uncontested_chassis(o) || self.ledger.disputed(&t.batch())
                || ["crew","oil","out","back"].iter().any(|k|self.ledger.disputed(&format!("{}:{k}",t.batch()))) {return None;}
            // A protected approach to the road position permits a close fix.
            // Off-road observers work from the verge and cover fewer files.
            let base=if ground_distance_metres(self.place_coordinates(&t.to)?,s.point)<=250. {24}else{6};
            Some(base+self.scout_extra(o,r,s).unwrap_or(0))
        }).max().unwrap_or(0)
    }
}
