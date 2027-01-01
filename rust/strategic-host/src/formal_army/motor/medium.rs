// A road trial returns the tank to its works. It does not teleport the unit.
use super::*;
use crate::transport::{TransportMode,operations::{Plan,Traffic}};
use crate::formal_ledger::TRANSPORT_ACCOUNT;
use crate::military_grid::MilitaryCell;

impl InitialWorld {
    fn road_end<'a>(&'a self,center:&str,edge:&str)->Option<(&'a str,&'a str)> {
        let net=self.transport.network();
        let e=net.segment(edge)?;
        if e.prototype_only || !e.bidirectional || e.mode!=TransportMode::Road {return None;}
        let home=center.strip_prefix("market:center:").or_else(||net.area_node(&self.macro_economy.local.get(center)?.unit))?;
        if e.from==home {Some((&e.from,&e.to))}
        else if e.to==home {Some((&e.to,&e.from))}
        else {None}
    }

    fn medium_exit(&self,center:&str,edge:&str,owner:&str,petrol:bool,model:TankModel)->Option<(&str,&str)> {
        let (from,to)=self.road_end(center,edge)?;
        let net=self.transport.network();
        if self.supply_controller(self.administrative_opening.station_district(net,to)?)!=Some(owner)
            || self.validate_concession_entry(owner,self.place_coordinates(to)?).is_err() {return None;}
        // Two machine sets, running gear, full kit rather than the latest
        // service parts, fuel and six occupied positions at 80 kg each.
        self.trial_plans(center,edge,petrol,model,self.transport.migration_clock(),false)?;
        Some((from,to))
    }

    pub(super) fn medium_order(&self,o:&Order,army:&str,petrol:bool,model:TankModel)->Option<String> {
        let a=self.armies.units.get(army)?;
        let d=self.deployed_district(a)?;
        let station=self.controlled_logistics_station(&o.owner,d,a.point)?;
        let signed=self.armies.motors.chassis.permits.get(&o.owner).and_then(|s|s.kit.as_ref()?.exit.as_deref());
        self.transport.network().segments().filter(|e|e.mode==TransportMode::Road
            && (e.from==station || e.to==station) && signed.is_none_or(|id|e.id==id))
            .find(|e|self.medium_exit(&o.center,&e.id,&o.owner,petrol,model).is_some_and(|(from,_)|from==station))
            .map(|e|e.id.clone())
    }

    pub(in crate::formal_bootstrap::army::motor::chassis) fn valid_exit(&self,t:&Target,center:&str)->bool {
        match &t.exit {
            Some(e)=>t.model.medium_family() && self.road_end(center,e).is_some(),
            None=>!t.model.medium_family(),
        }
    }

    pub(in crate::formal_bootstrap::army) fn medium_approach(&self,army:&str)->Option<[MilitaryCell;2]> {
        if self.tank_sorties(army)==0 {return None;}
        let o=self.armies.motors.chassis.tanks.values().find(|v|v.crew()==army)?.jobs.last()?;
        let a=self.armies.units.get(army)?;
        let k=&o.kit.as_ref()?.target;
        let (from,to)=self.medium_exit(&o.center,k.exit.as_deref()?,&o.owner,k.refinery.is_some(),k.model)?;
        let p=self.place_coordinates(from)?;
        let q=self.place_coordinates(to)?;
        if ground_distance_metres(a.point,p).min(ground_distance_metres(a.point,q))>1500. {return None;}
        Some([self.world_military_cell_at(p,1)?,self.world_military_cell_at(q,1)?])
    }
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Trials {
    order:Option<Test>,
    runs:Vec<Run>,
}
impl Trials {
    pub(super) fn empty(&self)->bool {self.order.is_none() && self.runs.is_empty()}
}
impl Vehicle {
    pub(super) fn proven_model(&self,owner:&str,model:TankModel,day:i64)->bool {
        self.jobs.iter().any(|j|j.owner==owner && j.kit.as_ref().is_some_and(|k|k.target.model==model)
            && self.trials.runs.iter().any(|r|r.test.job==j.day && r.returned.is_some_and(|m|m/MINUTES_PER_DAY<day)))
    }
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Test {
    slot:String,job:u32,day:i64,rate:i64,outward:i64,inward:i64,oil:i64,
    supplier:Option<(String,String)>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {test:Test,out:Option<u64>,back:u64,held:bool,returned:Option<i64>}
impl Run {
    fn moving(&self)->bool {!self.held && self.returned.is_none()}
    fn refund(&self)->String {format!("medium-refund:{}",self.back)}
}
impl Test {
    fn batch(&self)->String {format!("medium-test:{}:{}",self.slot,self.day)}
    fn key(&self)->String {format!("motor:chassis:trial:{self:?}")}
    fn total(&self)->Option<i64> {
        if self.inward<=0 || self.outward<0 || self.oil<0 || self.rate<0
            || (self.outward==0)!=(self.oil==0) || (self.outward==0)!=(self.rate==0)
            || self.outward==0 && self.supplier.is_some() {return None;}
        self.rate.checked_mul(48)?.checked_add(self.outward)?.checked_add(self.inward)?
            .checked_add(self.oil).filter(|&n|n<=MAX_AMOUNT)
    }
    fn bills(&self,worker:&str,seller:&str,out:Option<u64>,back:u64)->Vec<(String,String,i64,&'static str,String)> {
        let b=self.batch();
        let mut rows=vec![(format!("{b}:back"),TRANSPORT_ACCOUNT.into(),self.inward,"freight",format!("transport:{back}"))];
        if let Some(id)=out {
            rows.push((format!("{b}:out"),TRANSPORT_ACCOUNT.into(),self.outward,"freight",format!("transport:{id}")));
            rows.push((format!("{b}:labour"),worker.into(),48*self.rate,"wage",self.slot.clone()));
            let (account,reference)=self.supplier.clone().unwrap_or_else(||(seller.into(),"kerosene".into()));
            rows.push((format!("{b}:oil"),account,self.oil,"goods",reference));
        }
        rows
    }
}
impl Vehicle {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn trial_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.trials.runs.iter().flat_map(|r|std::iter::once(r.test.batch()).chain(r.held.then(||r.refund())))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn medium_study_site(&self,owner:&str,subject:&str)->bool {
        let model=match subject {
            "medium_tanks"=>TankModel::Medium,
            "tank_destroyers"=>TankModel::Destroyer,
            "self_propelled_artillery"=>TankModel::Howitzer,
            _=>return false,
        };
        if !self.army_plate_site(owner) {return false;}
        let w=&self.armies.motors.chassis;
        w.deliveries.iter().any(|(slot,o)|{
            if o.owner!=owner || !self.uncontested_chassis(o) {return false;}
            let Some(p)=self.funded_site_base(&o.maker) else{return false};
            let crew=w.tanks.get(slot).map(|v|v.crew().to_owned()).or_else(||self.model_candidate(o,p.district_id,model));
            crew.is_some_and(|id|self.chassis_unit(&id,p.district_id,owner) && self.tank_crew(&id,owner)
                && self.mount_ready(&id,model)
                && self.medium_order(o,&id,w.tanks.get(slot).and_then(|v|v.jobs.last()?.refinery()).is_some(),model).is_some())
        })
    }
    pub(in crate::formal_bootstrap) fn heavy_vehicle_at(&self,gov:&str,station:&str)->bool {
        let w=&self.armies.motors.chassis;
        w.tanks.iter().any(|(slot,v)|{
            let Some(base)=w.deliveries.get(slot) else{return false;};
            if base.owner!=gov || v.wreck().is_some() || !self.uncontested_chassis(base) || !self.tank_paid(v)
                || !self.medium_released(v) || !self.tank_crew(v.crew(),gov) {return false;}
            let a=&self.armies.units[v.crew()];
            let Some(d)=self.deployed_district(a) else{return false;};
            if self.controlled_logistics_station(gov,d,a.point)!=Some(station)
                || self.place_coordinates(station).is_none_or(|p|ground_distance_metres(a.point,p)>1500.) {return false;}
            let Some(kit)=v.jobs.iter().rev().filter_map(|o|o.kit.as_ref()).find(|k|!k.target.service()) else{return false;};
            let Some(set)=self.macro_economy.truck_payload_grams("machinery",1) else{return false;};
            let gross=2*set+STEEL+kit.steel()+6*80+37*i64::from(v.model().mounted())+v.available() as i64*v.model().burn();
            (10_001..=30_000).contains(&gross)
        })
    }
    // Each gram per milli-set corresponds to one kg per full set.
    // The test rack holds a separate 1.5 kg/km per leg, rounded up.
    fn trial_weight(&self,edge:&str,petrol:bool,model:TankModel)->Option<(u32,u32,i64)> {
        let leg=(3*self.transport.road_metres(edge)?+1999)/2000;
        let kg=self.macro_economy.truck_payload_grams("machinery",1)?*2+STEEL+model.steel(false)+37*i64::from(model.mounted())
            +if petrol {100}else{0}+model.fill()+6*80;
        Some(((kg+leg*2) as u32,(kg+leg) as u32,leg*2))
    }
    fn trial_plans(&self,center:&str,edge:&str,petrol:bool,model:TankModel,minute:i64,held:bool)->Option<(Option<Plan>,Plan)> {
        let (from,to)=self.road_end(center,edge)?;
        let (a,b,_)=self.trial_weight(edge,petrol,model)?;
        let out=if held {None}else{Some(self.transport.recovery_road(edge,from,to,a.div_ceil(1000),minute,a)?)};
        let at=out.as_ref().map_or(minute,|p|p.arrival_minute()+30);
        let back=self.transport.recovery_road(edge,to,from,b.div_ceil(1000),at,b)?;
        (back.arrival_minute()<=minute+480).then_some((out,back))
    }
    pub(super) fn medium_released(&self,v:&Vehicle)->bool {
        if !v.model().medium_family() {return true;}
        v.trials.runs.last().is_some_and(|r|v.jobs.last().is_some_and(|o|o.day==r.test.job)
            && r.returned.is_some_and(|at|at/MINUTES_PER_DAY<self.clock.current_day())
            && v.trials.runs.iter().filter(|x|x.test.job==r.test.job).all(|x|{
                let b=x.test.batch();
                !self.ledger.disputed(&b) && !self.ledger.disputed(&x.refund())
                    && ["back","out","labour","oil"].iter().all(|key|!self.ledger.disputed(&format!("{b}:{key}")))
            }))
    }
}

impl InitialWorld {
    fn trial_quote(&self,v:&Vehicle,day:i64)->Option<(Test,Option<Plan>,Plan)> {
        let o=v.jobs.last()?;
        let k=&o.kit.as_ref()?.target;
        let edge=k.exit.as_deref()?;
        let (from,to)=self.road_end(&o.center,edge)?;
        let previous=v.trials.runs.last().filter(|r|r.test.job==o.day);
        let held=previous.is_some_and(|r|r.held);
        let owner=&o.owner;
        let manual=self.player_directs(owner);
        let d=self.funded_site_base(&o.maker)?.district_id;
        if day<=i64::from(o.day) || previous.is_some_and(|r|!r.held || r.test.day>=day)
            || !self.tank_paid(v) || !self.uncontested_chassis(self.armies.motors.chassis.deliveries.get(&o.slot())?)
            || self.supply_controller(d)!=Some(owner)
            || self.supply_controller(self.administrative_opening.station_district(self.transport.network(),to)?)!=Some(owner)
            || self.validate_concession_entry(owner,self.place_coordinates(to)?).is_err()
            || !held && (!self.tank_crew(v.crew(),owner) || !self.mount_ready(v.crew(),k.model) || !self.chassis_unit(v.crew(),d,owner)
                || self.controlled_logistics_station(owner,d,self.armies.units[v.crew()].point)!=Some(from))
            || self.military_pay_overdue(owner) || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || !manual && self.fiscal_standing(owner).is_some_and(|s|s.under_pressure)
            || ["consumables","machinery",k.fuel.as_str()].iter().any(|g|self.org_registry.allocation.stopped(owner,g)
                || self.org_registry.allocation.stopped(v.crew(),g))
            || self.tow_assigned_today(v.crew(),day) || self.patrol_assigned_today(v.crew(),day)
            {return None;}
        let minute=day*MINUTES_PER_DAY;
        let (out,back)=self.trial_plans(&o.center,edge,k.refinery.is_some(),k.model,minute,held)?;
        let mut t=Test{slot:o.slot(),day,job:o.day,outward:0,inward:back.fare_centimes(),rate:0,oil:0,supplier:None};
        if let Some(p)=&out {
            let node=self.macro_economy.local.get(&o.center)?;
            t.rate=node.paid_sector_work(minute)[1].0?;
            t.outward=p.fare_centimes();
            let kg=self.trial_weight(edge,k.refinery.is_some(),k.model)?.2;
            if k.refinery.is_some() {
                let (seller,price)=self.petrol_quote(&o.center,kg)?;
                t.oil=price;
                t.supplier=Some((seller.clone(),self.petrol_reference(&seller,kg)?));
            }else{t.oil=self.macro_economy.construction_input_quote(&node.unit,&o.center,"kerosene",kg).ok()?;}
        }
        let total=t.total()?;
        let account=self.ledger.default_account(owner)?;
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(account.account_id));
        if total>account.available || i128::from(total)>free/if manual {1}else{10}
            || self.ledger.has_payment_batch(&t.batch()) || self.ledger.retired_order(&t.batch()) {return None;}
        Some((t,out,back))
    }
    pub(in crate::formal_bootstrap) fn dispatch_medium(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        self.dispatch_flatcars(day,minute,local)?;
        let slots=self.armies.motors.chassis.tanks.iter().filter(|(_,v)|v.model().medium_family())
            .map(|(slot,_)|slot.clone()).collect::<Vec<_>>();
        for slot in slots {
            let v=&self.armies.motors.chassis.tanks[&slot];
            let Some((t,out,back))=self.trial_quote(v,day) else{continue};
            if (self.player_directs(&v.jobs.last().unwrap().owner) || v.trials.order.is_some()) && v.trials.order.as_ref()!=Some(&t){continue;}
            let o=v.jobs.last().unwrap().clone();
            let d=self.funded_site_base(&o.maker).unwrap().district_id;
            let node=&self.macro_economy.local[&o.center];
            let unit=node.unit.clone();
            let market=self.macro_economy.markets()[&unit].id.clone();
            let seller=Ledger::market_account_id(&market);
            let Ok(worker)=self.ledger.opening_class_account(&o.center,0) else{continue};
            let Some(input)=local.get_mut(&o.center) else{continue};
            let hours=if out.is_some(){48}else{0};
            let kg=self.trial_weight(o.kit.as_ref().unwrap().target.exit.as_deref().unwrap(),t.supplier.is_some(),v.model()).unwrap().2;
            if self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<t.inward+t.outward
                || t.bills(&worker,&seller,out.as_ref().map(|_|0),0).iter().any(|(id,..)|self.ledger.payment(id).is_some() || self.ledger.retired_order(id))
                || hours>0 && (input.people*input.classes[0]<6. || self.ledger.room_for_receipt(&worker).unwrap_or(0)<hours*t.rate
                    || t.supplier.as_ref().map_or(MAX_AMOUNT-node.receipts_due<t.oil || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<t.oil,
                        |(a,_)|self.ledger.room_for_receipt(a).unwrap_or(0)<t.oil)
                    || !self.macro_economy.reserve_motor_hours(&o.center,day,input,d,hours)) {continue;}
            if let Err(e)=self.review_budget_bill(&o.owner,Bill::Army(6)) {
                if hours>0 {input.hours+=hours as f64;*input.resources.district_budget(d).unwrap()+=hours as f64;}
                if is_veto(&e){continue;} return Err(e);
            }
            let payer=self.ledger.treasury_account(&o.owner)?;
            let ledger=&mut self.ledger;
            let economy=&mut self.macro_economy;
            let (out,back)=self.transport.book_recovery(out,back,|a,b|{
                let rows=t.bills(&worker,&seller,a,b);
                let legs=rows.iter().map(|(id,to,n,kind,r)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference:r}).collect::<Vec<_>>();
                if a.is_none() || t.supplier.is_some() {return ledger.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new());}
                economy.purchase_construction_inputs(&unit,&o.center,&[("kerosene",kg)],|prices|{
                    if prices!=[t.oil] {return Err(invalid("中坦系试车煤油报价变化"));}
                    ledger.with_market_seller(&market,|l|l.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new()))
                })
            })?;
            if let Some((account,_))=&t.supplier {self.collect_petrol(&o.center,kg,account,&format!("{}:oil",t.batch()));}
            self.armies.motors.chassis.tanks.get_mut(&slot).unwrap().trials.runs.push(Run{test:t,out,back,held:false,returned:None});
        }
        for v in self.armies.motors.chassis.tanks.values_mut(){
            if v.trials.order.as_ref().is_some_and(|t|t.day<=day){v.trials.order=None;}
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor) fn medium_assigned_today(&self,id:&str,day:i64)->bool {
        self.armies.motors.chassis.tanks.values().any(|v|v.crew()==id && (v.trials.order.as_ref().is_some_and(|t|t.day==day)
            || v.trials.runs.last().is_some_and(|r|r.test.day==day)))
    }
    pub(in crate::formal_bootstrap) fn medium_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.armies.motors.chassis.tanks.values().filter_map(|v|v.trials.runs.last().filter(|r|r.moving()))
            .flat_map(|r|r.out.into_iter().chain([r.back]))
            .chain(self.rail_ids())
    }
    pub(in crate::formal_bootstrap) fn settle_medium(&mut self)->io::Result<()> {
        self.settle_flatcars();
        let now=self.clock.snapshot().total_minutes;
        for v in self.armies.motors.chassis.tanks.values_mut(){
            let Some(r)=v.trials.runs.last_mut().filter(|r|r.moving()) else{continue;};
            let Some(o)=v.jobs.last() else{return Err(invalid("缺试车装配单"));};
            let p=self.transport.plan(r.back).ok_or_else(||invalid("缺试车返票"))?;
            if r.out.is_some_and(|id|self.transport.completed(id)!=Some(p.route().from.as_str())) {continue;}
            let held=self.transport.held(r.back)==Some(p.route().from.as_str());
            if held {
                let payer=format!("account:treasury:{}",o.owner);
                if self.transport.unused_fare(r.back)!=Some(r.test.inward)
                    || self.ledger.room_for_receipt(&payer).unwrap_or(0)<r.test.inward {continue;}
                self.ledger.transfer(&r.refund(),TRANSPORT_ACCOUNT,&payer,r.test.inward,now,"transport_refund",&format!("transport:{}",r.back))?;
                r.held=true;
            }else if self.transport.completed(r.back)==Some(p.route().to.as_str()){r.returned=Some(now);}
            else {continue;}
            let market=&self.macro_economy.markets()[&self.macro_economy.local[&o.center].unit].id;
            for id in r.out.into_iter().chain([r.back]){
                if self.transport.completed(id).is_some(){self.transport.earn_line_fare(id,market);}
                self.transport.finish(id);
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap::army::motor::chassis) fn medium_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        for v in self.armies.motors.chassis.tanks.values() {
            let Some(o)=v.jobs.last().filter(|o|o.owner==owner && v.model().medium_family()) else{continue;};
            let k=&o.kit.as_ref().unwrap().target;
            let Some(edge)=k.exit.as_deref() else{continue};
            if let Some(r)=v.trials.runs.last().filter(|r|r.test.job==o.day) {
                let state=if r.held {"返票已退，原班、余油及车辆留置对站"}else if r.moving() {"试车在途"}else{"返站验收，次日可用"};
                rows.push((String::new(),format!("中坦系 · {} · {edge} · {state} · 第{}日返票 #{}",o.army,r.test.day,r.back)));
            }
            if let Some(t)=&v.trials.order {
                rows.push((format!("motor:chassis:trial:cancel:{}",t.key()),format!("撤销中坦系试车 · 第{}日 · {edge}",t.day)));
            }else if let Some((t,out,_))=self.trial_quote(v,self.clock.current_day()+1) {
                let (a,b,kg)=self.trial_weight(edge,k.refinery.is_some(),k.model).unwrap();
                let terms=if out.is_some(){format!("往返{a}/{b}千克 · 6人48工时 · {}{kg}千克",k.fuel_name())}
                    else{format!("续返{b}千克 · 沿用原班和返程油")};
                rows.push((t.key(),format!("次日中坦系试车 · {} · {edge} · {terms} · 含运费共{}",o.army,self.organization_currency(owner).amount(t.total().unwrap()))));
            }
        }
        rows
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn sign_medium(&mut self,owner:&str,key:&str)->io::Result<()> {
        if let Some(old)=key.strip_prefix("motor:chassis:trial:cancel:") {
            for v in self.armies.motors.chassis.tanks.values_mut(){
                if v.jobs.last().is_some_and(|o|o.owner==owner) && v.trials.order.as_ref().is_some_and(|t|t.key()==old){
                    v.trials.order=None;
                    return Ok(());
                }
            }
        }
        let t=self.armies.motors.chassis.tanks.values().filter(|v|v.jobs.last().is_some_and(|o|o.owner==owner)
            && v.trials.order.is_none()).filter_map(|v|self.trial_quote(v,self.clock.current_day()+1))
            .find(|(t,..)|t.key()==key).ok_or_else(||invalid("试车条件已变化"))?.0;
        let v=self.armies.motors.chassis.tanks.get_mut(&t.slot).unwrap();
        v.trials.order=Some(t);
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn validate_medium(&self,v:&Vehicle)->io::Result<()> {
        let bad=||invalid("中坦系出厂试车、限重、交款或续返记录不符");
        let today=self.clock.current_day();
        let mut previous=0;
        let mut completed=BTreeSet::new();
        let mut held=None;
        let mut ticket=0;
        for (i,r) in v.trials.runs.iter().enumerate(){
            let t=&r.test;
            let o=v.jobs.iter().find(|o|o.day==t.job).ok_or_else(bad)?;
            let k=&o.kit.as_ref().ok_or_else(bad)?.target;
            let edge=k.exit.as_deref().ok_or_else(bad)?;
            let (from,to)=self.road_end(&o.center,edge).ok_or_else(bad)?;
            let (a,b,kg)=self.trial_weight(edge,k.refinery.is_some(),k.model).ok_or_else(bad)?;
            let minute=t.day.checked_mul(MINUTES_PER_DAY).ok_or_else(bad)?;
            let leg=self.transport.road_shift_minutes(edge,r.back,t.day).ok_or_else(bad)?;
            let duration=if r.out.is_some(){2*leg+30}else{leg};
            if t.total().is_none() || t.slot!=o.slot() || t.day<=previous || t.day<=i64::from(t.job) || t.day>today
                || duration>480 || completed.contains(&o.day) || held.is_some_and(|j|j!=o.day)
                || r.out.is_some()!=held.is_none() || r.out.is_some()!=(t.outward>0)
                || r.out.is_some() && t.supplier.is_some()!=k.refinery.is_some()
                || r.back<=ticket || r.out.is_some_and(|id|id<=ticket || id.checked_add(1)!=Some(r.back))
                || r.moving() && (i+1!=v.trials.runs.len() || v.trials.order.is_some())
                || r.returned.is_some_and(|at|r.held || at<minute+duration || at>self.clock.snapshot().total_minutes)
                || !self.transport.vehicle_fits(edge,b) || r.out.is_some() && !self.transport.vehicle_fits(edge,a)
                || t.supplier.as_ref().is_some_and(|(account,reference)|
                    !self.valid_petrol_delivery(&o.center,kg,account,&format!("{}:oil",t.batch()),reference))
                {return Err(bad());}
            previous=t.day;
            ticket=r.back;
            held=r.held.then_some(o.day);
            if let Some(at)=r.returned {
                let day=at/MINUTES_PER_DAY;
                if v.operations.get(&o.day).is_some_and(|&d|d<=day)
                    || v.losses.get(&o.day).is_some_and(|l|l.day<=day)
                    || v.jobs.iter().any(|j|j.day>o.day && i64::from(j.day)<=day){return Err(bad());}
                completed.insert(o.day);
            }
            let node=self.macro_economy.local.get(&o.center).ok_or_else(bad)?;
            let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
            let worker=self.ledger.opening_class_account(&o.center,0)?;
            let payer=format!("account:treasury:{}",o.owner);
            if !self.ledger.has_payment_batch(&t.batch())
                || t.bills(&worker,&seller,r.out,r.back).iter().any(|(id,target,n,kind,reference)|
                    self.ledger.payment_minute(id)!=Some(minute) || !self.ledger.has_payment(id,&payer,target,*n,kind,reference))
                || r.held!=self.ledger.has_payment(&r.refund(),TRANSPORT_ACCOUNT,&payer,t.inward,"transport_refund",&format!("transport:{}",r.back))
                {return Err(bad());}
            for id in r.out.into_iter().chain([r.back]) {
                if !r.moving() {
                    if self.transport.plan(id).is_some(){return Err(bad());}
                    continue;
                }
                let (start,end,fare,gross,begin)=if id==r.back {(to,from,t.inward,b,minute+duration-leg)}
                    else{(from,to,t.outward,a,minute)};
                let p=self.transport.plan(id).ok_or_else(bad)?;
                if !p.vehicle_matches(gross) || p.load_units()!=gross.div_ceil(1000) || self.transport.traffic(id)!=Some(Traffic::Trade)
                    || p.route().legs.len()!=1 || p.route().legs[0].segment_id!=*edge || p.route().from!=start || p.route().to!=end
                    || p.fare_centimes()!=fare || p.first_departure_minute()!=begin || p.arrival_minute()!=begin+leg
                    {return Err(bad());}
            }
        }
        for (i,o) in v.jobs.iter().enumerate(){
            if o.kit.as_ref().is_some_and(|k|k.target.model.medium_family()) && !completed.contains(&o.day)
                && (i+1!=v.jobs.len() || v.operations.contains_key(&o.day) || v.losses.contains_key(&o.day) || v.available()!=LIMIT)
                {return Err(bad());}
        }
        if let Some(t)=&v.trials.order {
            let o=v.jobs.last().ok_or_else(bad)?;
            if !v.model().medium_family() || t.slot!=o.slot() || t.job!=o.day || completed.contains(&o.day)
                || t.day!=today+1 || t.total().is_none() || (t.outward==0)!=held.is_some(){return Err(bad());}
        }
        Ok(())
    }
}
