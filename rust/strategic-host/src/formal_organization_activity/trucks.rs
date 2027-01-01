use super::*;
use crate::{
    administrative::AdminId,
    formal_bootstrap::technology_v2::tariff_shift_present as shift_present,
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    formal_macro::LocalInputs,
};

const TERM:i64=28;
const SUBJECT:&str="motor_trucks";
#[path="trucks/learning.rs"]
mod learning;
#[path="trucks/refinery.rs"]
mod refinery;
#[path="trucks/tyres.rs"]
mod tyres;

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    #[serde(default)]
    morning:bool,
    day:u32, center:String, buyer:String, buyer_shift:String,
    origin:AdminId, good:String, milli:i64, metres:i64, rate:i64, oil:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    petrol:Option<MotorFuel>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    axle:Option<u32>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    queued:Option<i64>,
    // A subsequent dispatch refers to the original vehicle, never a new
    // general machinery purchase. Only the first dispatch has a build.
    build:Option<Build>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Build { works:String, receipt:String, set:i64 }

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Vehicle {
    purchase:Run, latest:Option<Run>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    conversion:Option<Run>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct MotorFuel { seller:String, adapter:i64, reference:String }

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit {
    day:i64, buyer:String, works:Option<String>, limit:i64,
    origin:AdminId, good:String, min_milli:i64, centre:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    petrol:Option<(String,bool)>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    axle:Option<u32>,
}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Orders {
    // One complete, invoiced machine set held at the works until opening.
    held:BTreeMap<String,Run>,
    #[serde(skip)]
    demand:BTreeMap<String,(AdminId,String,i64,i64)>,
    offers:BTreeMap<String,Run>,
    signed:BTreeMap<String,Permit>,
    fleet:BTreeMap<String,Vehicle>,
    #[serde(default,skip_serializing_if="learning::Lessons::empty")]
    lessons:learning::Lessons,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    refinery:BTreeMap<String,Vec<Run>>,
    #[serde(default,skip_serializing_if="tyres::Book::empty")]
    tyres:tyres::Book,
}

impl Orders {
    pub(super) fn empty(&self)->bool {
        self.offers.is_empty() && self.signed.is_empty() && self.fleet.is_empty() && self.held.is_empty() && self.lessons.empty()
            && self.refinery.is_empty() && self.tyres.empty()
    }
}

// The two legs share a driver. Simulation rate is 0.3 kg/km, rounded up
// once on the round trip. The catalogue sells kerosene in tonnes.
impl Run {
    fn adapter(&self)->i64 {self.petrol.as_ref().map_or(0,|p|p.adapter)}
    fn fuel_order(&self)->Option<(String,bool)> {self.petrol.as_ref().map(|p|(p.seller.clone(),p.adapter>0))}
    fn hours(&self)->i64 {(2*self.metres+7500+14999)/15000+i64::from(self.adapter()>0)+i64::from(self.axle.is_some())}
    fn kilograms(&self)->i64 {((if self.axle.is_some(){72}else{60})*self.metres+99999)/100000}
    fn works(&self)->Option<&str>{self.build.as_ref().map(|b|b.works.as_str())}
    fn total(&self)->Option<i64>{
        if !(1..=56_250).contains(&self.metres) || self.rate<=0 || self.oil<=0 {return None;}
        if self.adapter()<0 || self.hours()>8 || self.petrol.is_some() && self.build.is_some() {return None;}
        let mut total=self.rate.checked_mul(self.hours())?.checked_add(self.oil)?.checked_add(self.adapter())?;
        if let Some(b)=&self.build {
            if b.set<=0 {return None;}
            total=total.checked_add(b.set)?;
            if b.works!=self.buyer {total=total.checked_add(self.rate)?;}
        }
        (total<=MAX_AMOUNT).then_some(total)
    }
    fn batch(&self)->String {format!("truck:{}:{}",self.buyer,self.day)}
    fn invoices(&self,market:String,workers:String,maker:Option<String>)->Vec<(String,String,i64,&'static str,String)> {
        let id=self.batch();
        let mut rows=vec![
            (format!("{id}:oil"),self.petrol.as_ref().map_or_else(||market.clone(),|p|p.seller.clone()),
                self.oil,"goods",self.petrol.as_ref().map_or_else(||"kerosene".into(),|p|p.reference.clone())),
            (format!("{id}:driver"),workers,self.hours()*self.rate,"wage",self.order_key()),
        ];
        if self.adapter()>0 {
            rows.push((format!("{id}:adapter"),market.clone(),self.adapter(),"goods","machinery".into()));
        }
        if let Some(b)=&self.build {
            rows.push((format!("{id}:set"),market,b.set,"goods","machinery".into()));
            if b.works!=self.buyer {
                rows.push((format!("{id}:order"),maker.unwrap(),self.rate,"goods",id));
            }
        }
        rows
    }
}

fn compatible(plant:&IndustrialPlant,origin:AdminId,good:&str)->bool {
    plant.inputs.get(good).is_some_and(|&n|n>0)
        || plant.district_id==origin && plant.resource_lot().is_some_and(|(id,_)|id==good)
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn refining_demand(&self,firm:&str,center:&str,day:u32)->Option<(String,String)> {
        self.activity.trucks.fleet.iter().find_map(|(buyer,v)|{
            let r=v.latest.as_ref().unwrap_or(&v.purchase);
            let receipt=format!("{}:oil",r.batch());
            let p=self.funded_site_base(buyer)?;
            (buyer!=firm && r.center==center && r.day<=day && day-r.day<=TERM as u32
                && self.truck_site(p) && self.credit_center(p).ok()?.as_str()==center
                && !self.ledger.disputed(&receipt) && self.valid_truck_run(r,true))
                .then(||(buyer.clone(),receipt))
        })
    }

    fn truck_site(&self,p:&IndustrialPlant)->bool {
        let owner=p.organization();
        self.maintenance_principal(p)==Some((owner.clone(),p.firm()))
            && !self.org_registry.allocation.stopped(&owner,"production")
            && !self.org_registry.allocation.stopped(&owner,"consumables")
            && self.ledger.default_account(&p.firm()).is_some_and(|a|a.account_id==p.account())
    }

    pub(in crate::formal_bootstrap) fn truck_study_site(&self,owner:&str)->bool {
        let Some(firm)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(p)=self.funded_site_base(firm) else {return false};
        p.recipe=="machine_works" && p.organization()==owner && self.truck_site(p)
            && self.activity.trucks.offers.values().any(|r|r.works()==Some(firm)
                && (0..=TERM).contains(&(self.clock.current_day()-i64::from(r.day)))
                && self.credit_center(p).ok().as_ref()==Some(&r.center)
                && self.funded_site_base(&r.buyer).is_some_and(|b|self.truck_site(b)
                    && self.credit_center(b).ok().as_ref()==Some(&r.center)))
    }

    fn truck_consent(&self,p:&IndustrialPlant,r:&Run,free:i64)->bool {
        let total=r.total().unwrap();
        if !self.player_directs(&p.organization()) {
            // Automatic procurement leaves at least three quarters of
            // uncommitted funds and never draws a loan for a vehicle.
            return p.firm()!=r.buyer || (total<=free/4 &&
                self.macro_economy.axle_grams(&r.good,r.milli,r.axle.is_some()).is_some_and(|n|n>=1_000_000));
        }
        self.activity.trucks.signed.get(&p.firm()).is_some_and(|s|
            s.buyer==r.buyer && s.works.as_deref()==r.works() && total<=s.limit
                && s.petrol==r.fuel_order() && s.axle==r.axle
                && s.origin==r.origin && s.good==r.good && s.min_milli<=r.milli && s.centre==r.center
                && (1..=TERM).contains(&(i64::from(r.day)-s.day)))
    }

    pub(in crate::formal_bootstrap) fn truck_shift(&self,p:&IndustrialPlant,day:u32)->Option<String> {
        let minute=i64::from(day)*MINUTES_PER_DAY;
        if !self.truck_site(p) || *self.enterprises.industry_daily_batches.get(&p.firm())?<=0 {return None;}
        [p.production_payment_reference(minute),format!("private-wage:{}:{minute}",p.site())]
            .into_iter().find(|key|shift_present(&self.ledger,p,day,key))
    }

    fn quote_truck(&self,day:u32,center:&str,b:&IndustrialPlant,
        maker:Option<&IndustrialPlant>,load:(AdminId,String,i64,i64),morning:bool,input:&mut LocalInputs)->Option<(Run,i64)> {
        let (id,good,qty,metres)=&load;
        let extra=if maker.is_none() && crate::calendar::date_at_day(i64::from(day)).0>=1928 {
            self.macro_economy.axle_load(center,i64::from(day),input,true,|d,g|d==*id && g==good.as_str())
                .filter(|(_,_,n,_)|n>qty)
        }else{None};
        let queued=extra.as_ref().map(|q|q.2);
        if let Some(bulk)=extra {
            if let Some(axle)=self.fitted_day(&b.firm(),day,*metres){
                if let Some(run)=self.quote_axle(day,center,b,None,bulk,morning,input,Some(axle),None){return Some(run);}
            }
        }
        self.quote_axle(day,center,b,maker,load,morning,input,None,queued)
    }
    fn quote_axle(&self,day:u32,center:&str,b:&IndustrialPlant,
        maker:Option<&IndustrialPlant>,load:(AdminId,String,i64,i64),morning:bool,input:&mut LocalInputs,
        axle:Option<u32>,queued:Option<i64>)->Option<(Run,i64)> {
        let buyer=b.firm();
        let shift_day=day.checked_sub(u32::from(morning))?;
        let buyer_shift=self.truck_shift(b,shift_day)?;
        if self.ledger.disputed(&buyer_shift) {return None;}
        let minute=i64::from(day)*MINUTES_PER_DAY;
        let economy=&self.macro_economy;
        let node=economy.local.get(center)?;
        let rate=node.paid_sector_work(minute)[1].0?;
        let build=if let Some(p)=maker {
            let works=p.firm();
            if p.recipe!="machine_works" || p.polity!=b.polity
                || p.outputs.get("machinery")?.checked_mul(*self.enterprises.industry_daily_batches.get(&works)?)?<1000
                || self.credit_center(p).ok()?.as_str()!=center {return None;}
            let receipt=self.truck_shift(p,shift_day)?;
            if self.ledger.disputed(&receipt) {return None;}
            let set=if morning {
                let held=self.activity.trucks.held.get(&buyer)?;
                let build=held.build.as_ref()?;
                if held.day!=shift_day || held.center!=center || held.buyer_shift!=buyer_shift
                    || build.works!=works || build.receipt!=receipt || held.origin!=load.0
                    || held.good!=load.1 || load.2<held.milli {return None;}
                build.set
            } else {economy.truck_set_price(center)?};
            Some(Build{works,receipt,set})
        } else {
            let v=self.activity.trucks.fleet.get(&buyer)?;
            if v.purchase.center!=center || v.latest.as_ref().unwrap_or(&v.purchase).day>=day {return None;}
            None
        };
        let (origin,good,milli,metres)=load;
        if self.administration().get(origin).is_none_or(|a|a.contested) {return None;}
        let mut run=Run{morning,day,buyer,buyer_shift,center:center.into(),origin,good,milli,metres,rate,oil:0,build,petrol:None,axle,queued};
        let ordinary=economy.construction_input_quote(&b.polity,center,"kerosene",run.kilograms()).ok();
        let fuel=(||{
            let vehicle=self.activity.trucks.fleet.get(&run.buyer)?;
            let (seller,price)=self.petrol_quote(center,run.kilograms())?;
            if seller==b.account() {return None;}
            let adapter=if let Some(fitted)=&vehicle.conversion {
                if self.ledger.disputed(&format!("{}:adapter",fitted.batch())) {return None;}
                0
            } else {
                if run.hours()>=8 {return None;}
                // Recheck the same manifest after reserving the driver's fitting hour.
                let hours=input.resources.district_budget(origin)?;
                *hours-=1.;
                input.hours-=1.;
                let spare=economy.axle_load(center,i64::from(day),input,axle.is_some(),|id,g|id==origin && g==run.good).is_some();
                input.hours+=1.;
                *input.resources.district_budget(origin).unwrap()+=1.;
                if !spare {return None;}
                economy.construction_input_quote(&b.polity,center,"machinery",4).ok()?
            };
            let directed=self.player_directs(&b.organization());
            let prefer=if directed {
                self.activity.trucks.signed.get(&run.buyer).is_none_or(|s|s.petrol.is_some())
            } else {ordinary.is_none_or(|n|price+adapter+i64::from(adapter>0)*rate<=n)};
            let reference=self.petrol_reference(&seller,run.kilograms())?;
            prefer.then_some((MotorFuel{seller,adapter,reference},price))
        })();
        if let Some((source,price))=fuel {run.petrol=Some(source);run.oil=price;}
        else {run.oil=ordinary?;}
        let total=run.total()?;
        let account=self.ledger.default_account(&run.buyer)?;
        let free=account.available-self.ledger.dividend_guard(account.account_id,&run.buyer);
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let market=Ledger::market_account_id(&economy.markets()[&b.polity].id);
        let goods=if run.petrol.is_some(){run.adapter()}else{run.oil+run.build.as_ref().map_or(0,|q|q.set)};
        if free<total || MAX_AMOUNT-node.receipts_due<goods
            || self.ledger.room_for_receipt(&market).unwrap_or(MAX_AMOUNT)<goods
            || self.ledger.room_for_receipt(&worker)?<run.hours()*rate
            || maker.is_some_and(|m|m.firm()!=run.buyer && self.ledger.room_for_receipt(&m.account()).unwrap_or(0)<rate)
            || self.ledger.has_payment_batch(&run.batch()) {return None;}
        Some((run,free))
    }

    fn pay_truck(&mut self,r:&Run,input:&mut LocalInputs)->io::Result<()> {
        let b=self.funded_site_base(&r.buyer).unwrap();
        let unit=b.polity.clone();
        let payer=b.account();
        let day=i64::from(r.day);
        let minute=day*MINUTES_PER_DAY;
        let worker=self.ledger.opening_class_account(&r.center,0)?;
        let market=self.macro_economy.markets()[&unit].id.clone();
        let maker=r.works().and_then(|f|self.funded_site_base(f)).map(IndustrialPlant::account);
        let invoices=r.invoices(Ledger::market_account_id(&market),worker,maker);
        let legs:Vec<_>=invoices.iter().map(|(id,to,n,kind,reference)|PaymentLeg{
            id,from:&payer,to,amount:*n,kind,reference}).collect();
        let lots=if let Some(fuel)=&r.petrol {
            if self.petrol_quote(&r.center,r.kilograms())!=Some((fuel.seller.clone(),r.oil))
                || self.petrol_reference(&fuel.seller,r.kilograms()).as_ref()!=Some(&fuel.reference) {
                return Err(invalid("卡车汽油罐余量或报价已变"));
            }
            if fuel.adapter>0 {vec![("machinery",4)]} else {Vec::new()}
        } else {vec![("kerosene",r.kilograms())]};
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&r.center,&lots,|prices|{
            if prices.first().is_some_and(|&n|n!=if r.petrol.is_some(){r.adapter()}else{r.oil}) {
                return Err(invalid("卡车供油件或煤油报价已变"));
            }
            ledger.with_market_seller(&market,|l|l.batch_payment(&r.batch(),&legs,minute,&BTreeMap::new()))
        })?;
        if let Some(fuel)=&r.petrol {
            self.collect_petrol(&r.center,r.kilograms(),&fuel.seller,&format!("{}:oil",r.batch()));
        }
        if let Some(build)=&r.build {
            if !r.morning {self.macro_economy.hold_truck_set(&r.center,&build.works);}
            self.macro_economy.collect_truck_set(&r.center,build.set);
        }
        if r.axle.is_some(){
            self.macro_economy.load_axle_truck(&r.center,day,input,r.origin,&r.good,r.milli,r.hours(),true);
        }else{
            self.macro_economy.load_factory_truck(&r.center,day,input,r.origin,&r.good,r.milli,r.hours());
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_factory_trucks(&mut self,boundary:GameClock,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<(BTreeMap<String,Vec<String>>,BTreeSet<String>)> {
        let now=boundary.current_day();
        if boundary.current_date().year<1904 {return Ok(Default::default());}
        self.learn_from_landings(now);
        let day=now as u32;
        let orders=&mut self.activity.trucks;
        orders.offers.retain(|_,r|now-i64::from(r.day)<=TERM);
        orders.signed.retain(|_,s|now-s.day<=TERM);
        let mut makers=BTreeMap::<String,Vec<String>>::new();
        let mut buyers=Vec::new();
        for (firm,&batches) in &self.enterprises.industry_daily_batches {
            if batches<=0 {continue;}
            let Some(p)=self.enterprises.lines.get(firm).map(|l|&l.plant)
                .or_else(||self.funded_site_base(firm)) else {continue};
            let Ok(center)=self.credit_center(p) else {continue};
            if p.recipe=="machine_works" && p.firm()==*firm {
                makers.entry(center.clone()).or_default().push(firm.clone());
            }
            buyers.push((center,firm.clone()));
        }
        let mut used=BTreeSet::new();
        if boundary.current_date().year<1911 {
            if boundary.current_date().year>=1910 {self.finish_chassis(day,&makers,local,&mut used)?;}
            self.finish_scout_cars(day,&makers,local,&mut used)?;
            return Ok((makers,used));
        }
        for (center,firm) in buyers {
            let Some(inputs)=local.get_mut(&center) else {continue};
            let owned=self.activity.trucks.fleet.contains_key(&firm);
            let candidates:Vec<_>=if owned {vec![None]} else {
                let Some(sites)=makers.get(&center) else {continue};
                let mut rows:Vec<_>=sites.iter().filter(|m|!used.contains(*m)).map(Some).collect();
                rows.sort_by_key(|m|m.and_then(|f|self.funded_site_base(f))
                    .is_none_or(|p|!self.technology_known_by(&p.organization(),SUBJECT,now-1)));
                rows
            };
            for site in candidates {
                let b=self.enterprises.lines.get(&firm).map(|l|&l.plant)
                    .or_else(||self.funded_site_base(&firm)).unwrap();
                let maker=site.map(|f|self.enterprises.lines.get(f).map(|l|&l.plant)
                    .or_else(||self.funded_site_base(f)).unwrap());
                let load=self.truck_load(b,&center,now,inputs);
                let reserve=load.is_none() && maker.is_some();
                if load.is_none() && !reserve {continue;}
                let Some(load)=load.or_else(||self.activity.trucks.demand.get(&firm).cloned()) else {continue};
                let Some((run,free))=self.quote_truck(day,&center,b,maker,load,false,inputs) else {continue};
                let ready=maker.is_none_or(|p|self.technology_known_by(&p.organization(),SUBJECT,now-1)
                    && self.truck_consent(p,&run,free)) && self.truck_consent(b,&run,free);
                if !ready {
                    // A quotation can motivate study. It reserves neither a
                    // shift nor stock and cannot serve as a delivery receipt.
                    self.activity.trucks.offers.insert(firm.clone(),run);
                    break;
                }
                if let Some(works)=run.works() {used.insert(works.to_owned());}
                if reserve {
                    let Some(works)=run.works() else{continue;};
                    self.macro_economy.hold_truck_set(&center,works);
                    self.activity.trucks.offers.remove(&firm);
                    self.activity.trucks.held.insert(firm.clone(),run);
                } else {self.accept_truck(run,inputs)?;}
                break;
            }
        }
        self.plan_military_trucks(day,&makers,&mut used);
        self.settle_spares(now,local,&makers,&mut used)?;
        self.finish_chassis(day,&makers,local,&mut used)?;
        self.finish_scout_cars(day,&makers,local,&mut used)?;
        self.fit_tyres(day,local)?;
        Ok((makers,used))
    }

    pub(in crate::formal_bootstrap) fn truck_receipts(&self)->impl Iterator<Item=String>+'_ {
        let book=&self.activity.trucks;
        book.offers.values().chain(book.held.values()).chain(book.fleet.values().flat_map(|v|std::iter::once(&v.purchase).chain(&v.latest).chain(&v.conversion)))
            .chain(book.lessons.tickets())
            .chain(book.refinery.values().flatten())
            .flat_map(|r|[Some(r.buyer_shift.clone()),r.build.as_ref().map(|b|b.receipt.clone()),Some(r.batch()),
                r.axle.map(|d|format!("tyres:{}:{d}",r.buyer))].into_iter().flatten())
            .chain(book.tyres.receipts())
    }

    fn valid_truck_run(&self,r:&Run,paid:bool)->bool {
        let Some(p)=self.funded_site_base(&r.buyer) else {return false};
        let day=i64::from(r.day);
        let shift_day=r.day.saturating_sub(u32::from(r.morning));
        let minute=day*MINUTES_PER_DAY;
        if day<=0 || day>self.clock.current_day() || crate::calendar::date_at_day(day).0<1911
            || r.total().is_none() || !self.valid_axle_load(r)
            || self.administration().get(r.origin).is_none()
            || self.macro_economy.local.get(&r.center).is_none_or(|n|n.unit!=p.polity)
            || !shift_present(&self.ledger,p,shift_day,&r.buyer_shift) {return false;}
        let maker=if let Some(build)=&r.build {
            let Some(m)=self.funded_site_base(&build.works) else {return false;};
            if m.polity!=p.polity || m.recipe!="machine_works"
                || !shift_present(&self.ledger,m,shift_day,&build.receipt)
                || paid && !self.technology_known_by(&m.organization(),SUBJECT,i64::from(shift_day)-1) {return false;}
            Some(m.account())
        } else {None};
        if self.ledger.has_payment_batch(&r.batch())!=paid {return false;}
        if let Some(fuel)=&r.petrol {
            let Some(vehicle)=self.activity.trucks.fleet.get(&r.buyer) else {return false};
            let fitted=vehicle.conversion.as_ref().map(|c|c.day);
            let compatible=if fuel.adapter>0 {fitted==paid.then_some(r.day)}
                else {fitted.is_some_and(|d|d<r.day)};
            if fuel.seller==p.account() || self.ledger.registered_account_owner(&fuel.seller)
                .and_then(|f|self.funded_site_base(f)).is_none_or(|q|q.recipe!="oil_refinery" || q.polity!=p.polity)
                || !compatible
                || paid && !self.valid_petrol_delivery(&r.center,r.kilograms(),&fuel.seller,&format!("{}:oil",r.batch()),&fuel.reference) {return false;}
        }
        if !paid {return true;}
        let Ok(worker)=self.ledger.opening_class_account(&r.center,0) else {return false};
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&p.polity].id);
        r.invoices(market,worker,maker).into_iter().all(|(id,to,n,kind,reference)|
            self.ledger.payment_minute(&id)==Some(minute)
                && self.ledger.has_payment(&id,&p.account(),&to,n,kind,&reference))
    }

    pub(in crate::formal_bootstrap) fn validate_trucks(&self)->io::Result<()> {
        self.validate_lorry_lessons()?;
        self.validate_refinery_runs()?;
        self.validate_tyres()?;
        let book=&self.activity.trucks;
        let mut used=self.motor_shifts()?;
        if book.signed.iter().any(|(f,s)|{
            !(0..=self.clock.current_day()).contains(&s.day) || !(1..=MAX_AMOUNT).contains(&s.limit)
                || self.macro_economy.axle_grams(&s.good,s.min_milli,s.axle.is_some()).is_none()
                || s.axle.is_some_and(|d|s.works.is_some() || !book.tyres.active(&s.buyer,d))
                || self.administration().get(s.origin).is_none() || !self.macro_economy.local.contains_key(&s.centre)
                || (f!=&s.buyer && s.works.as_ref()!=Some(f)) || self.funded_site_base(&s.buyer).is_none()
                || s.works.as_ref().is_some_and(|m|self.funded_site_base(m).is_none_or(|p|p.recipe!="machine_works"))
        }) || book.offers.iter().any(|(f,r)|f!=&r.buyer || r.build.is_some()==book.fleet.contains_key(f)
            || !self.valid_truck_run(r,false))
            || book.held.iter().any(|(f,r)|{
                r.morning || i64::from(r.day)!=self.clock.current_day() || f!=&r.buyer
                    || book.fleet.contains_key(f) || book.offers.contains_key(f) || !self.valid_truck_run(r,false)
                    || !used.insert((r.works(),r.day)) || !self.valid_held_build(r)
            })
            || book.fleet.iter().any(|(f,v)|{
                let r=&v.purchase;
                f!=&r.buyer || r.build.is_none() || !used.insert((r.works(),r.day.saturating_sub(u32::from(r.morning)))) || !self.valid_truck_run(r,true)
                    || v.conversion.as_ref().is_some_and(|c|c.buyer!=*f || c.center!=r.center || c.day<=r.day
                        || c.adapter()<=0 || v.latest.as_ref().is_none_or(|l|l.day<c.day) || !self.valid_truck_run(c,true))
                    || v.latest.as_ref().is_some_and(|l|l.day<=r.day || l.buyer!=*f || l.center!=r.center
                        || l.build.is_some() || !self.valid_truck_run(l,true))
            }) {return Err(invalid("卡车订单、班次或运输付款记录不符"));}
        self.validate_spares(&used)
    }

    pub(in crate::formal_bootstrap) fn local_truck_example(&self,center:&str,day:i64)->bool{
        self.activity.trucks.fleet.values().any(|v|{
            let r=&v.purchase;
            if r.center!=center || i64::from(r.day)>=day || !self.valid_truck_run(r,true)
                || self.ledger.disputed(&format!("{}:set",r.batch())) {return false;}
            r.works().and_then(|id|self.funded_site_base(id)).is_some_and(|p|
                self.truck_site(p) && self.credit_center(p).ok().as_deref()==Some(center)
                && self.technology_known_by(&p.organization(),SUBJECT,day-1))
        })
    }
    pub(in crate::formal_bootstrap) fn truck_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.motor_adoption(owner,out);
        self.tyre_adoption(owner,out);
        if !out.has(SUBJECT) {return;}
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return};
        let Some(p)=self.funded_site_base(f) else {return};
        if p.organization()!=owner {return;}
        let book=&self.activity.trucks;
        if let Some(s)=book.signed.get(f) {out.signed(SUBJECT,s.day,&p.name,"一趟厂车订单");}
        for v in book.fleet.values() {
            let r=&v.purchase;
            if r.works()!=Some(f) && r.buyer!=f {continue;}
            if !self.valid_truck_run(r,true) || self.ledger.disputed(&format!("{}:set",r.batch())) {continue;}
            if r.works()==Some(f) {
                out.installed(SUBJECT,i64::from(r.day),&p.name,"机械厂按单交车");
                out.used(SUBJECT,i64::from(r.day),&p.name,1,"辆交付");
            }
            if r.buyer==f {
                let l=v.latest.as_ref().unwrap_or(r);
                if self.valid_truck_run(l,true) && !self.ledger.disputed(&format!("{}:driver",l.batch())) {
                    let kg=self.macro_economy.axle_grams(&l.good,l.milli,l.axle.is_some()).unwrap()/1000;
                    out.used(SUBJECT,i64::from(l.day),&p.name,kg,"千克短驳");
                }
            }
        }
    }

    pub(in crate::formal_bootstrap) fn truck_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut out=Vec::new();
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return out};
        let Some(p)=self.funded_site_base(f) else {return out};
        if p.organization()!=owner || !self.player_directs(owner) {return out;}
        self.tyre_choices(f,&mut out);
        let book=&self.activity.trucks;
        let describe=|r:&Run| {
            let kg=self.macro_economy.axle_grams(&r.good,r.milli,r.axle.is_some()).unwrap_or(0)/1000;
            let fuel=if r.adapter()>0 {"加装供油件并加汽油"} else if r.petrol.is_some() {"汽油"} else {"煤油"};
            let duty=if r.axle.is_some(){"重载含点验 · "}else{""};
            format!("{duty}{}千克{} · 单程折合{:.1}公里 · {fuel}{}千克 · 司机{}小时 · 合计{}",
                kg,r.good,r.metres as f64/1000.,r.kilograms(),r.hours(),self.organization_currency(owner).amount(r.total().unwrap()))
        };
        if let Some(v)=book.fleet.get(f) {
            let last=v.latest.as_ref().unwrap_or(&v.purchase);
            out.push((String::new(),format!("厂车1辆 · 第{}日购入 · 第{}日末趟 · {}",v.purchase.day,last.day,describe(last))));
        }
        for r in book.held.values().filter(|r|r.buyer==f || r.works()==Some(f)) {
            out.push((String::new(),format!("已留当班机械1组 · 次晨复核装车 · 未付 · {}",describe(r))));
        }
        if let Some(s)=book.signed.get(f) {
            out.push((format!("cancel:{}:{}",s.day,s.buyer),format!("撤回厂车单 · 单次限额{} · 至第{}日",
                self.organization_currency(owner).amount(s.limit),s.day+TERM)));
            return out;
        }
        if !self.truck_site(p) {return out;}
        for r in book.offers.values().filter(|r|r.buyer==f || r.works()==Some(f)) {
            let title=if let Some(m)=r.works() {
                let Some(q)=self.funded_site_base(m) else {continue};
                if !self.technology_known_by(&q.organization(),SUBJECT,self.clock.current_day()) {continue;}
                if r.buyer==f {format!("向{}订车1辆并发首趟",q.name)}
                else {format!("接{}的造车单1辆",self.funded_site_base(&r.buyer).unwrap().name)}
            } else {"派厂车1趟".to_owned()};
            out.push((r.order_key(),format!("{title} · 上次报价作上限 · {} · 有效28日",describe(r))));
        }
        out
    }

    pub(in crate::formal_bootstrap) fn sign_truck_choice(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.truck_choices(owner).iter().any(|(k,_)|k==key) {
            return Err(invalid("厂车订单或签署权限已变更"));
        }
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        if key.starts_with("tyres:"){return self.order_tyres(f,key);}
        let book=&mut self.activity.trucks;
        if key.starts_with("cancel:") {book.signed.remove(&f);return Ok(());}
        let r=book.offers.values().find(|q|q.order_key()==key).unwrap();
        book.signed.insert(f,Permit{day:self.clock.current_day(),buyer:r.buyer.clone(),
            origin:r.origin,good:r.good.clone(),min_milli:r.milli,centre:r.center.clone(),
            works:r.works().map(str::to_owned),limit:r.total().unwrap(),petrol:r.fuel_order(),axle:r.axle});
        Ok(())
    }
}

impl Run {
    fn order_key(&self)->String {
        let mut prefix=if self.morning {"am:".to_owned()} else {String::new()};
        if let Some(d)=self.axle{prefix.push_str(&format!("axle:{d}:"));}
        if let Some(n)=self.queued{prefix.push_str(&format!("queued:{n}:"));}
        if let Some(fuel)=&self.petrol {prefix.push_str(&format!("petrol:{}:{}:",fuel.seller,fuel.adapter));}
        format!("{prefix}{}:{}:{}:{}:{}:{}:{}:{}:{}",self.batch(),self.works().unwrap_or(""),self.origin.index(),self.center,
            self.good,self.milli,self.metres,self.rate,self.total().unwrap())
    }
}

impl InitialWorld {
    fn truck_plant(&self,firm:&str)->Option<&IndustrialPlant> {
        self.enterprises.lines.get(firm).map(|l|&l.plant).or_else(||self.funded_site_base(firm))
    }

    fn truck_load(&self,b:&IndustrialPlant,center:&str,day:i64,inputs:&mut LocalInputs)
        ->Option<(AdminId,String,i64,i64)> {
        let book=&self.activity.trucks;
        let firm=b.firm();
        let held=book.held.get(&firm);
        let signed=book.signed.get(&firm).filter(|s|s.buyer==firm);
        self.macro_economy.factory_load(center,day,inputs,|id,g| {
            compatible(b,id,g) && self.administration().get(id).is_some_and(|a|!a.contested)
                && held.is_none_or(|r|r.origin==id && r.good==g)
                && signed.is_none_or(|r|r.origin==id && r.good==g)
        })
    }

    fn valid_held_build(&self,r:&Run)->bool {
        let Some(works)=r.works() else {return false};
        let Some(m)=self.funded_site_base(works) else {return false};
        let batches=self.enterprises.industry_daily_batches.get(works).copied().unwrap_or(0);
        m.recipe=="machine_works" && m.outputs.get("machinery").is_some_and(|n|n.saturating_mul(batches)>=1000)
            && self.technology_known_by(&m.organization(),SUBJECT,i64::from(r.day)-1)
    }

    fn accept_truck(&mut self,run:Run,inputs:&mut LocalInputs)->io::Result<()> {
        self.pay_truck(&run,inputs)?;
        self.activity.trucks.tyres.record(&run);
        self.observe_purchased_tyre(&run);
        self.mark_lorry(&run);
        let buyer=run.buyer.clone();
        let book=&mut self.activity.trucks;
        book.offers.remove(&run.buyer);
        book.signed.remove(&run.buyer);
        if let Some(works)=run.works() {
            book.signed.remove(works);
            book.held.remove(&run.buyer);
            book.fleet.insert(run.buyer.clone(),Vehicle{purchase:run,latest:None,conversion:None});
        } else {
            let vehicle=book.fleet.get_mut(&run.buyer).unwrap();
            if run.adapter()>0 {vehicle.conversion=Some(run.clone());}
            vehicle.latest=Some(run);
        }
        self.record_refinery_run(&buyer);
        Ok(())
    }

    // One opening after the paid industrial shift. Expired or unusable
    // reservations release their physical output once, before cart planning.
    pub(in crate::formal_bootstrap) fn dispatch_factory_trucks(&mut self,boundary:GameClock,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        if boundary.current_date().year<1911 {return Ok(());}
        let day=boundary.current_day();
        let book=&mut self.activity.trucks;
        book.demand.clear();
        book.signed.retain(|_,s|day-s.day<=TERM);
        let orders:Vec<_>=book.held.keys().chain(book.fleet.keys()).cloned().collect();
        for firm in orders {
            let candidate=(||{
                let b=self.truck_plant(&firm)?;
                let center=self.credit_center(b).ok()?;
                let input=local.get_mut(&center)?;
                let held=self.activity.trucks.held.get(&firm);
                let maker=if let Some(r)=held {
                    if !self.valid_held_build(r) {return None;}
                    Some(self.truck_plant(r.works()?)?)
                } else {None};
                let load=self.truck_load(b,&center,day,input)?;
                let (run,free)=self.quote_truck(day as u32,&center,b,maker,load,true,input)?;
                let ready=self.truck_consent(b,&run,free)
                    && maker.is_none_or(|m|self.truck_consent(m,&run,free));
                Some((run,ready))
            })();
            if let Some((run,ready))=candidate {
                if ready {
                    let inputs=local.get_mut(&run.center).unwrap();
                    self.accept_truck(run,inputs)?;
                    continue;
                }
                self.activity.trucks.offers.insert(firm.clone(),run);
            }
            if let Some(r)=self.activity.trucks.held.remove(&firm) {
                self.macro_economy.release_truck_set(&r.center);
            }
        }

        // Observe what would otherwise be loaded onto carts. This snapshot
        // cannot be dispatched. A reservation must find fresh physical cargo.
        let mut demand=BTreeMap::new();
        for (b,_) in self.industrial_plants() {
            let firm=b.firm();
            if self.activity.trucks.fleet.contains_key(&firm) {continue;}
            let Ok(center)=self.credit_center(b) else {continue};
            let Some(input)=local.get_mut(&center) else {continue};
            if let Some(load)=self.truck_load(b,&center,day,input) {demand.insert(firm,load);}
        }
        self.activity.trucks.demand=demand;
        self.reserve_motor_drivers(day,local);
        Ok(())
    }
}
