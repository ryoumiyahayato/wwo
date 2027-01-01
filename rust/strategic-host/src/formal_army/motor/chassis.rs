// A tested running chassis is accepted into the local arsenal. It cannot
// fight or replace a lorry. The tracks use half a tonne of additional steel
// and four eight-hour fitting shifts (model quantities).
use super::*;
#[path="tank.rs"]
mod tank;
use tank::TankModel;
#[path="scout.rs"]
mod scout;
#[path="plate.rs"]
mod plate;
const CAR:&str="armoured_cars";

const ID:&str="tracked_chassis";
const HOURS:i64=32;
const STEEL:i64=500;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Works {
    #[serde(skip_serializing_if="tank::Parts::empty")]
    parts:tank::Parts,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    cars:BTreeMap<String,Order>,
    #[serde(skip_serializing_if="scout::Desk::empty")]
    patrols:scout::Desk,
    quotes:BTreeMap<String,Order>,
    permits:BTreeMap<String,Permit>,
    deliveries:BTreeMap<String,Order>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    tanks:BTreeMap<String,tank::Vehicle>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit {day:i64,limit:i64,maker:String,owner:String,center:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    mill:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    scouts:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    kit:Option<tank::Target>}

#[derive(Serialize,Deserialize,Clone)]
#[serde(deny_unknown_fields)]
struct Order {
    #[serde(default,skip_serializing_if="Option::is_none")]
    plate:Option<plate::Plate>,
    #[serde(default)]
    car:bool,
    owner:String,maker:String,center:String,army:String,
    day:u32,output:String,base:i64,steel:i64,rate:i64,
    #[serde(default,skip_serializing_if="Option::is_none")]
    kit:Option<tank::Kit>,
}

impl Works {
    pub(super) fn empty(&self)->bool {
        self.quotes.is_empty() && self.permits.is_empty() && self.deliveries.is_empty() && self.tanks.is_empty()
            && self.cars.is_empty() && self.patrols.empty() && self.parts.empty()
    }
    fn paid(&self)->impl Iterator<Item=&Order> {
        self.deliveries.values().chain(self.tanks.values().flat_map(|v|&v.jobs)).chain(self.cars.values())
    }
    pub(super) fn receipts(&self)->impl Iterator<Item=String>+'_ {
        self.quotes.values().chain(self.paid()).map(|o|o.output.clone())
            .chain(self.quotes.values().chain(self.paid()).filter_map(|o|Some(o.plate.as_ref()?.shift.clone())))
            .chain(self.paid().map(Order::batch))
            .chain(self.patrols.receipts())
            .chain(self.parts.receipts())
            .chain(self.tanks.values().flat_map(tank::Vehicle::trial_receipts))
            .chain(self.tanks.values().flat_map(tank::Vehicle::rail_receipts))
    }
    pub(super) fn shifts(&self)->impl Iterator<Item=(Option<&str>,u32)> {
        self.paid().map(|o|(Some(o.maker.as_str()),o.day))
            .chain(self.tanks.values().filter_map(tank::Vehicle::rail_shift))
    }
}

impl Order {
    fn slot(&self)->String {depot(&self.owner,&self.center)}
    fn refinery(&self)->Option<&str> {self.kit.as_ref()?.target.refinery.as_deref()}
    fn quote_slot(&self)->String {
        if let Some(k)=&self.kit {
            if k.target.model!=TankModel::Early {
                let prefix=self.fitting().map(|f|format!("{f:?}:")).unwrap_or_default();
                return format!("{prefix}{}:{}:{}",k.target.model.subject(),k.target.fuel,self.slot());
            }
        }
        if self.car {format!("car:{}",self.slot())} else if self.refinery().is_some() {format!("petrol:{}",self.slot())} else {self.slot()}
    }
    fn batch(&self)->String {
        let kind=if self.car {"scout"} else if self.kit.is_some() {"tank"} else {"chassis"};
        format!("{kind}:{}:{}",self.day,self.slot())
    }
    fn key(&self)->String {format!("motor:chassis:{}:{}:{}:{}:{}:{}:{}",self.batch(),self.maker,self.army,self.total().unwrap(),self.refinery().unwrap_or(""),self.quote_slot(),self.mill().unwrap_or(""))}
    fn hours(&self)->i64 {(if self.car {48} else {self.kit.as_ref().map_or(HOURS,tank::Kit::hours)})+2*i64::from(self.plate.is_some())}
    fn steel_kg(&self)->i64 {if self.car {750} else {self.kit.as_ref().map_or(STEEL,tank::Kit::steel)}}
    fn total(&self)->Option<i64> {
        if self.base<=0 || self.steel<=0 || self.rate<=0 {return None;}
        let oil=self.kit.as_ref().map_or(Some(0),|k|(k.oil>0).then_some(k.oil))?;
        let plate=self.plate.as_ref().map_or(Some(0),|p|(p.price>0).then_some(p.price))?;
        self.base.checked_add(self.steel)?.checked_add(plate)?.checked_add(oil)?.checked_add(self.rate.checked_mul(self.hours()+1)?).filter(|&n|n<=MAX_AMOUNT)
    }
    fn invoices(&self,seller:&str,worker:&str,shop:&str)->Vec<(String,String,i64,&'static str,String)> {
        let b=self.batch();
        let mut rows=vec![(format!("{b}:set"),seller.into(),self.base,"goods","machinery".into()),
         (format!("{b}:steel"),seller.into(),self.steel,"goods","steel".into()),
         (format!("{b}:fit"),worker.into(),self.hours()*self.rate,"wage",self.center.clone()),
         (format!("{b}:order"),shop.into(),self.rate,"goods",self.output.clone())];
        if let Some(p)=&self.plate {rows.push((format!("{b}:plate"),seller.into(),p.price,"goods",p.reference(self)));}
        if let Some(k)=&self.kit {
            rows.push((format!("{b}:oil"),self.refinery().unwrap_or(seller).into(),k.oil,"goods",
                k.reference.as_ref().unwrap_or(&k.target.fuel).clone()));
        }
        rows
    }
}

impl InitialWorld {
    // The purchased chassis remains available for inspection until integration.
    // Later redeployment, loss or a dispute cannot invalidate past attendance.
    pub(in crate::formal_bootstrap) fn chassis_at_drill(&self,owner:&str,center:&str,d:AdminId,day:i64,
        uncontested:bool)->Option<u32> {
        let w=&self.armies.motors.chassis;
        let key=depot(owner,center);
        let o=w.deliveries.get(&key)?;
        if o.owner!=owner || o.center!=center || i64::from(o.day)>=day
            || self.funded_site_base(&o.maker)?.district_id!=d
            || w.tanks.get(&key).and_then(|v|v.jobs.first()).is_some_and(|j|i64::from(j.day)<day)
            || uncontested && !self.uncontested_chassis(o) {return None;}
        Some(o.day)
    }

    pub(in crate::formal_bootstrap) fn chassis_drill_crew(&self,id:&str,center:&str,d:AdminId,tank:bool)->Option<(u32,u64)> {
        let a=self.armies.units.get(id)?;
        let owner=&a.government;
        let serial=self.chassis_at_drill(owner,center,d,self.clock.current_day(),true)?;
        let node=self.macro_economy.local.get(center)?;
        let station=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&node.unit))?;
        let issued=&a.ordnance;
        let steel=issued.last_bought_milli.get("steel").copied()?;
        // Only observe the normal maintenance shift. No credit for a durable
        // equipment purchase, allocated stock alone or a remote rail delivery.
        if !self.chassis_unit(id,d,owner) || self.controlled_logistics_station(owner,d,a.point)!=Some(station)
            || steel<=0 || issued.field_stores_milli.get("steel").copied()?.saturating_sub(
                issued.last_allocated_milli.get("steel").copied().unwrap_or(0))<steel {return None;}
        let crew=if self.tank_crew(id,owner) {6} else if tank {return None} else {
            a.equipped_personnel().1.min(self.army_specialist_limit(id)?)
        };
        (crew>0).then_some((serial,crew))
    }

    fn chassis_unit(&self,id:&str,d:AdminId,owner:&str)->bool {
        self.armies.units.get(id).is_some_and(|a|a.government==owner && a.strength>0
            && self.home_commands_army(a) && self.local_arsenal_district(id)==Some(d)
            && !self.armies.engaged(id) && !self.army_unavailable_for_land(id)
            && self.army_specialist_limit(id).unwrap_or(0)>0 && !self.military_refuses_orders(id)
            && !self.org_registry.allocation.stopped(id,"machinery"))
    }

    fn chassis_live(&self,o:&Order)->bool {
        let Some(p)=self.funded_site_base(&o.maker) else {return false};
        (if o.car {self.scout_site(o,p.district_id)} else {self.installed_farm_set(&o.maker)})
            && self.credit_center(p).ok().as_ref()==Some(&o.center)
            && self.maintenance_principal(p)==Some((p.organization(),o.maker.clone()))
            && !self.ledger.disputed(&o.output) && !self.org_registry.allocation.stopped(&p.organization(),"production")
            && self.chassis_unit(&o.army,p.district_id,&o.owner)
            && (o.kit.is_none() || self.tank_live(o))
            && !self.org_registry.allocation.stopped(&o.owner,"machinery")
            && !self.org_registry.allocation.stopped(&o.owner,"steel")
    }

    fn chassis_party(&self,o:&Order,who:&str)->bool {
        o.owner==who || self.funded_site_base(&o.maker).is_some_and(|p|p.organization()==who)
            || o.mill().and_then(|f|self.funded_site_base(f)).is_some_and(|p|p.organization()==who)
    }

    pub(in crate::formal_bootstrap) fn chassis_study_site(&self,who:&str)->bool {
        let w=&self.armies.motors.chassis;
        if self.political_organization(who).is_some() {
            return w.deliveries.values().any(|o|o.owner==who && self.uncontested_chassis(o)
                && self.funded_site_base(&o.maker).is_some_and(|p|self.supply_controller(p.district_id)==Some(who)));
        }
        w.quotes.values().any(|o|!o.car && self.funded_site_base(&o.maker).is_some_and(|p|p.organization()==who) && self.chassis_live(o))
    }

    fn uncontested_chassis(&self,o:&Order)->bool {
        !self.ledger.disputed(&o.output) && !self.ledger.disputed(&o.batch())
            && self.spare_paid(o)
            && o.plate.as_ref().is_none_or(|p|!self.ledger.disputed(&p.shift) && !self.ledger.disputed(&format!("{}:plate",o.batch())))
            && ["set","steel","fit","order"].iter().all(|s|!self.ledger.disputed(&format!("{}:{s}",o.batch())))
    }

    pub(in crate::formal_bootstrap) fn chassis_study_record(&self,who:&str,day:i64)->bool {
        if self.political_organization(who).is_some() {
            return self.armies.motors.chassis.deliveries.values().any(|o|o.owner==who && i64::from(o.day)<=day);
        }
        self.armies.motors.farms.values().any(|s|i64::from(s.day)<day
            && self.funded_site_base(&s.maker).is_some_and(|p|p.organization()==who))
    }

    fn chassis_quote(&self,day:u32,center:&str,maker:&str,petrol:bool,model:TankModel,standard:bool)->Option<Order> {
        if standard && !model.medium_family(){return None;}
        let p=self.enterprises.lines.get(maker).map(|l|&l.plant).or_else(||self.funded_site_base(maker))?;
        let site=p.district_id;
        let owner=self.supply_controller(site)?;
        let delivered=self.armies.motors.chassis.deliveries.get(&depot(owner,center));
        if (petrol || model!=TankModel::Early) && delivered.is_none() {return None;}
        let node=self.macro_economy.local.get(center)?;
        let station=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&node.unit))?;
        if self.administrative_opening.station_district(self.transport.network(),station)!=Some(site)
            || p.outputs.get("machinery")?.checked_mul(*self.enterprises.industry_daily_batches.get(maker)?)?<1000
            || !self.installed_farm_set(maker) {return None;}
        let output=self.truck_shift(p,day)?;
        let base=self.macro_economy.truck_set_price(center)?;
        let (army,kit)=if let Some(chassis)=delivered {
            let mut k=self.tank_kit(day,chassis,maker,site,petrol,model)?;
            if standard{k.target.fitting=Some(self.fitting_quote(chassis,&k,day)?);}
            (k.target.army.clone(),Some(k))
        } else {(self.armies.units.keys().find(|id|self.chassis_unit(id,site,owner))?.clone(),None)};
        let steel=self.macro_economy.construction_input_quote(&node.unit,center,"steel",kit.as_ref().map_or(STEEL,tank::Kit::steel)).ok()?;
        let rate=node.paid_sector_work(i64::from(day)*MINUTES_PER_DAY)[1].0?;
        let o=Order{owner:owner.into(),center:center.into(),maker:maker.into(),day,output,base,steel,rate,army,kit,car:false,plate:None};
        o.total()?;
        self.chassis_live(&o).then_some(o)
    }

    fn chassis_permitted(&self,o:&Order,who:&str)->bool {
        self.armies.motors.chassis.permits.get(who).map_or(!self.player_directs(who),|s|
            s.maker==o.maker && s.center==o.center && s.owner==o.owner
                && s.mill.as_deref()==o.mill()
                && s.scouts.as_ref()==o.car.then_some(&o.army)
                && s.kit.as_ref()==o.kit.as_ref().map(|k|&k.target)
                && (1..=TERM).contains(&(i64::from(o.day)-s.day)) && s.limit>=o.total().unwrap())
    }

    fn accept_chassis(&mut self,o:&Order,input:&mut LocalInputs)->io::Result<bool> {
        let p=self.funded_site_base(&o.maker).unwrap();
        let who=p.organization();
        let owner=&o.owner;
        let manual=self.player_directs(owner);
        let day=i64::from(o.day);
        if p.firm()!=o.maker || !(if o.car {self.technology_known_by(owner,CAR,day-1)} else {self.technology_known_by(&who,ID,day-1)})
            || !self.chassis_permitted(o,owner) || !self.chassis_permitted(o,&who)
            || !self.plate_permitted(o,input.hours)
            || !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || self.military_pay_overdue(owner) || self.org_registry.allocation.stopped(owner,"consumables")
            || !manual && (self.fiscal_standing(owner).is_some_and(|s|s.under_pressure)
                || self.active_opponent(owner).is_none() && self.armies.motors.chassis.paid().any(|old|
                    old.owner==*owner && old.car==o.car && old.kit.as_ref().map(|k|k.target.model)==o.kit.as_ref().map(|k|k.target.model))
                || self.armies.motors.chassis.paid().any(|old|old.owner==*owner && old.day==o.day))
            || self.ledger.has_payment_batch(&o.batch()) || self.ledger.retired_order(&o.batch()) {return Ok(false);}
        let Some(t)=self.ledger.default_account(owner) else {return Ok(false)};
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(t.account_id));
        let total=o.total().unwrap();
        let node=&self.macro_economy.local[&o.center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let Ok(worker)=self.ledger.opening_class_account(&o.center,0) else {return Ok(false)};
        let rows=o.invoices(&seller,&worker,&p.account());
        let hours=o.hours();
        let mut inputs=vec![("steel",o.shelf())];
        let mut costs=vec![o.steel];
        if let Some(k)=o.kit.as_ref().filter(|k|k.target.refinery.is_none()) {
            inputs.push((k.target.fuel.as_str(),k.target.model.fill()));
            costs.push(k.oil);
        }
        let goods=o.base+costs.iter().sum::<i64>()+o.plate.as_ref().map_or(0,|p|p.price);
        let site=p.district_id;
        if total>t.available || i128::from(total)>free/if manual {1} else {10}
            || rows.iter().any(|(id,..)|self.ledger.payment(id).is_some() || self.ledger.retired_order(id))
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods
            || MAX_AMOUNT-node.receipts_due<goods || self.ledger.room_for_receipt(&worker).unwrap_or(0)<hours*o.rate
            || self.ledger.room_for_receipt(&p.account()).unwrap_or(0)<o.rate || input.people*input.classes[0]<hours as f64/8.
            || self.macro_economy.spare_hours(&o.center,input.hours)<hours as f64
            || !self.macro_economy.reserve_motor_hours(&o.center,day,input,site,hours) {return Ok(false);}
        if let Err(e)=self.review_budget_bill(owner,Bill::Army(if o.kit.is_some(){6}else{1})) {
            input.hours+=hours as f64;
            *input.resources.district_budget(site).unwrap()+=hours as f64;
            if is_veto(&e) {return Ok(false);}
            return Err(e);
        }
        let payer=self.ledger.treasury_account(owner)?;
        let legs=rows.iter().map(|(k,to,n,kind,r)|PaymentLeg{id:k,from:&payer,to,amount:*n,kind,reference:r}).collect::<Vec<_>>();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&o.center,&inputs,|prices|{
            if prices!=costs.as_slice() {return Err(invalid("履带用料报价已变化"));}
            ledger.with_market_seller(&market,|l|l.batch_payment(&o.batch(),&legs,day*MINUTES_PER_DAY,&BTreeMap::new()))
        })?;
        if let Some(account)=o.refinery() {
            self.collect_petrol(&o.center,o.kit.as_ref().unwrap().target.model.fill(),account,&format!("{}:oil",o.batch()));
        }
        self.macro_economy.hold_truck_set(&o.center,&o.maker);
        self.macro_economy.collect_truck_set(&o.center,o.base);
        if let Some(plate)=&o.plate {self.macro_economy.take_mill_steel(&o.center,o.steel_kg()-o.shelf(),plate.price);}
        let mill=o.mill().and_then(|key|self.funded_site_base(key)).map(|p|p.organization());
        let w=&mut self.armies.motors.chassis;
        if let Some(org)=mill {w.permits.remove(&org);}
        w.permits.remove(owner);
        w.permits.remove(&who);
        w.quotes.retain(|_,q|q.center!=o.center || q.owner!=o.owner || q.car!=o.car);
        if o.car {w.cars.insert(o.slot(),o.clone());}
        else if let Some(k)=&o.kit {
            // The set remains on the unit's property roll, subject to losses.
            // A refit to an ordinary tank releases its post and surviving issue.
            self.armies.units.get_mut(&o.army).unwrap().condition.mounted_job=k.target.model.mounted().then_some(o.day);
            w.tanks.entry(o.slot()).or_default().jobs.push(o.clone());
        }
        else {w.deliveries.insert(o.slot(),o.clone());}
        self.accept_mill_plate(o);
        Ok(true)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn finish_chassis(&mut self,day:u32,makers:&BTreeMap<String,Vec<String>>,
        local:&mut BTreeMap<String,LocalInputs>,used:&mut BTreeSet<String>)->io::Result<()> {
        let w=&mut self.armies.motors.chassis;
        w.permits.retain(|_,p|i64::from(day)-p.day<=TERM);
        w.quotes.retain(|_,q|day.saturating_sub(q.day)<=TERM as u32);
        if self.armies.motors.farms.is_empty() {return Ok(());}
        self.finish_flatcars(day,local)?;
        for (center,firms) in makers {
            let Some(input)=local.get_mut(center) else {continue};
            let mut options=firms.iter().filter(|f|!used.contains(*f))
                .flat_map(|f|[TankModel::Early,TankModel::Light,TankModel::Infantry,TankModel::Medium,TankModel::Destroyer,TankModel::Howitzer,TankModel::Carrier,TankModel::Heavy,TankModel::Universal].into_iter().map(move |m|(f,m)))
                .flat_map(|(f,m)|[self.chassis_quote(day,center,f,false,m,false),self.chassis_quote(day,center,f,true,m,false),
                    self.chassis_quote(day,center,f,false,m,true),self.chassis_quote(day,center,f,true,m,true)])
                .flatten().collect::<Vec<_>>();
            for o in &mut options {self.specify_plate(o,input.hours);}
            options.retain(|o|o.plate.is_some() || o.kit.as_ref().is_none_or(|k|!k.target.model.needs_plate()));
            options.sort_by_key(|o|{
                let shop=self.funded_site_base(&o.maker).unwrap().organization();
                (!self.chassis_permitted(o,&shop) || !self.chassis_permitted(o,&o.owner),
                    !self.technology_known_by(&shop,ID,i64::from(day)-1),o.fitting().is_none(),self.tank_preference(o),o.total())
            });
            let Some(o)=options.first() else {continue};
            if self.accept_chassis(o,input)? {used.insert(o.maker.clone());}
            else {
                if o.fitting().is_some(){
                    if let Some(ordinary)=options.iter().find(|q|q.maker==o.maker && q.fitting().is_none()
                        && q.kit.as_ref().zip(o.kit.as_ref()).is_some_and(|(a,b)|a.target.model==b.target.model && a.target.fuel==b.target.fuel)){
                        if self.accept_chassis(ordinary,input)?{used.insert(o.maker.clone());continue;}
                    }
                }
                let maker=o.maker.clone();
                for q in options.into_iter().filter(|q|q.maker==maker) {
                    self.armies.motors.chassis.quotes.insert(q.quote_slot(),q);
                }
            }
        }
        Ok(())
    }

    pub(super) fn validate_chassis(&self)->io::Result<()> {
        let book=&self.armies.motors.chassis;
        let today=self.clock.current_day();
        for (who,p) in &book.permits {
            let Some(m)=self.funded_site_base(&p.maker) else {return Err(invalid("底盘承办厂不存在"))};
            if !(0..=TERM).contains(&(today-p.day)) || !(1..=MAX_AMOUNT).contains(&p.limit)
                || who!=&p.owner && *who!=m.organization() && !p.mill.as_deref().and_then(|f|self.funded_site_base(f)).is_some_and(|x|x.organization()==*who)
                || p.mill.as_deref().is_some_and(|f|self.funded_site_base(f).is_none_or(|x|x.recipe!="steelworks" || x.district_id!=m.district_id))
                || m.recipe!="machine_works"
                || self.political_organization(&p.owner).is_none() || !self.macro_economy.local.contains_key(&p.center)
                || !(if p.scouts.is_some() {p.kit.is_none() && self.technology_known_by(&p.owner,CAR,p.day)}
                     else {self.technology_known_by(&m.organization(),ID,p.day)}) {return Err(invalid("装甲车辆签单无效"));}
        }
        self.validate_tanks()?;
        self.validate_scouts()?;
        if book.deliveries.iter().any(|(slot,o)|*slot!=o.slot() || o.car)
            || book.cars.iter().any(|(slot,o)|*slot!=o.slot() || !o.car)
            || book.quotes.iter().any(|(slot,o)|*slot!=o.quote_slot() || o.kit.is_none() && book.deliveries.contains_key(slot)) {
            return Err(invalid("履带订单交割站不符"));
        }
        let mut plates=BTreeSet::new();
        for (paid,o) in book.paid().map(|o|(true,o)).chain(book.quotes.values().map(|o|(false,o))) {
                let day=i64::from(o.day);
                let Some(p)=self.funded_site_base(&o.maker) else {return Err(invalid("底盘供应厂无效"))};
                let Some(node)=self.macro_economy.local.get(&o.center) else {return Err(invalid("底盘交割站无效"))};
                if o.total().is_none() || o.army.is_empty() || p.recipe!="machine_works"
                    || !self.valid_plate(o) || paid && o.plate.is_some() && !plates.insert((&o.center,o.day))
                    || day<=0 || day>today || crate::calendar::date_at_day(day).0<(if o.car {1904}else{1910})
                    || self.political_organization(&o.owner).is_none() || node.unit!=p.polity
                    || !shift_present(&self.ledger,p,o.day,&o.output)
                    || (if o.car {o.kit.is_some() || !paid && book.cars.contains_key(&o.slot())} else {!self.farm_set_record(&o.maker,day-1)})
                    || !paid && today-day>TERM {
                    return Err(invalid("底盘的农机订单、采购方或装配班无效"));
                }
                if !paid {continue;}
                let seller=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
                let worker=self.ledger.opening_class_account(&o.center,0)?;
                let payer=format!("account:treasury:{}",o.owner);
                if !(if o.car {self.technology_known_by(&o.owner,CAR,day-1)} else {self.technology_known_by(&p.organization(),ID,day-1)})
                    || o.refinery().is_some_and(|a|o.kit.as_ref().is_none_or(|k|k.reference.as_deref().is_none_or(|r|
                        !self.valid_petrol_delivery(&o.center,k.target.model.fill(),a,&format!("{}:oil",o.batch()),r))))
                    || !self.ledger.has_payment_batch(&o.batch())
                    || o.invoices(&seller,&worker,&p.account()).iter().any(|(k,to,n,kind,r)|
                        self.ledger.payment_minute(k)!=Some(day*MINUTES_PER_DAY)
                        || !self.ledger.has_payment(k,&payer,to,*n,kind,r)) {
                    return Err(invalid("履带底盘付款或资格不符"));
                }
        }
        self.validate_parts()?;
        self.validate_plate_returns()
    }

    pub(super) fn chassis_choices(&self,owner:&str)->Vec<(String,String)> {
        let w=&self.armies.motors.chassis;
        let mut out=Vec::new();
        let today=self.clock.current_day();
        if let Some(p)=w.permits.get(owner) {
            out.push((format!("motor:chassis:cancel:{}",p.day),format!("撤回{}单 · {} · 限额{} · 至第{}日",
                if p.scouts.is_some() {"装甲汽车"}else{p.kit.as_ref().map_or("履带底盘",tank::Target::task)},p.center,self.organization_currency(owner).amount(p.limit),p.day+TERM)));
        }
        for o in w.deliveries.values().filter(|o|self.chassis_party(o,owner)) {
            out.push((String::new(),format!("第{}日 · {} 交割履带底盘一具 · {} · {}",o.day,o.center,o.batch(),self.tank_report(o))));
        }
        for o in w.quotes.values().filter(|o|self.chassis_party(o,owner) && self.chassis_live(o)) {
            let p=self.funded_site_base(&o.maker).unwrap();
            let can_sign=!w.permits.contains_key(owner) && (if o.car {self.technology_known_by(&o.owner,CAR,today)}else{self.technology_known_by(&p.organization(),ID,today)})
                && (owner!=o.owner || self.public_works_authorized(owner,Some(&self.player)));
            let mut action=(if !can_sign {"询价"} else if owner==o.owner {"订购"} else if owner==p.organization() {"承制"} else {"供板"}).to_owned();
            if let Some(mill)=o.mill() {action.push_str(&format!("（含{mill}直供轧板50千克、提货验收2工时）"));}
            if o.car {
                out.push((if can_sign {o.key()}else{String::new()},format!("{action}装甲汽车 · {} → {} · {} · 机械1组、钢750千克、{}工时 · 28日限额{} · 邻站公路侦察另付煤油、三人班和往返票",
                    p.name,o.army,o.center,o.hours(),self.organization_currency(owner).amount(o.total().unwrap()))));
                continue;
            }
            if let Some(k)=&o.kit {
                if let Some(f)=o.fitting(){action.push_str(&format!("（{}）",f.label()));}
                if let Some(edge)=&k.target.exit {action.push_str(&format!("（出厂路 {edge}，装车后另签实付试车单，返站次日方可出战）"));}
                out.push((if can_sign {o.key()} else {String::new()},format!(
                    "{action}{}{} · {} → {} · {}驻地 · 装甲兵6人 · 机械1组、钢{}千克、{}{}千克、{}工时 · 28日总限额{} · {}，每次耗油{}千克，6次后返厂",
                    k.target.model.label(),k.target.task(),p.name,o.army,o.center,k.steel(),k.target.fuel_name(),k.target.model.fill(),o.hours(),
                    self.organization_currency(owner).amount(o.total().unwrap()),k.target.model.description(),k.target.model.burn())));
                continue;
            }
            out.push((if can_sign {o.key()} else {String::new()},format!(
                "{action}履带底盘一具 · {} → {} · {}驻地 · 机械1组、钢500千克、{}工时 · 28日总限额{} · 军方实领后可研究整合",
                p.name,o.owner,o.center,o.hours(),self.organization_currency(owner).amount(o.total().unwrap()))));
        }
        out.extend(self.scout_choices(owner));
        out.extend(self.medium_choices(owner));
        out.extend(self.flatcar_choices(owner));
        out.extend(self.parts_choices(owner));
        out
    }

    pub(super) fn sign_chassis(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.starts_with("motor:chassis:parts:"){return self.sign_parts(owner,key);}
        if key.starts_with("motor:chassis:rail:") {return self.sign_flatcar(owner,key);}
        if key.starts_with("motor:chassis:trial:") {return self.sign_medium(owner,key);}
        if key.starts_with("motor:chassis:patrol") {return self.sign_scout(owner,key);}
        let w=&mut self.armies.motors.chassis;
        if key.starts_with("motor:chassis:cancel:") {w.permits.remove(owner);return Ok(());}
        let Some(o)=w.quotes.values().find(|o|o.key()==key) else {return Err(invalid("履带底盘报价已过期"))};
        w.permits.insert(owner.into(),Permit{day:self.clock.current_day(),limit:o.total().unwrap(),
            scouts:o.car.then(||o.army.clone()),
            mill:o.mill().map(str::to_owned),
            owner:o.owner.clone(),center:o.center.clone(),maker:o.maker.clone(),kit:o.kit.as_ref().map(|k|k.target.clone())});
        Ok(())
    }

    pub(super) fn chassis_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.tank_adoption(owner,out);
        self.parts_adoption(owner,out);
        self.scout_adoption(owner,out);
        self.plate_adoption(owner,out);
        if !out.has(ID) {return;}
        let w=&self.armies.motors.chassis;
        if let Some(p)=w.permits.get(owner).filter(|p|p.kit.is_none() && p.scouts.is_none()
            && (p.owner==owner || self.funded_site_base(&p.maker).is_some_and(|m|m.organization()==owner))) {out.signed(ID,p.day,&p.center,"履带底盘限额委托");}
        for o in w.deliveries.values().filter(|o|self.chassis_party(o,owner)) {
            if !self.uncontested_chassis(o) {continue;}
            if o.owner==owner {out.used(ID,i64::from(o.day),&o.center,1,"具实收底盘");}
            else if self.funded_site_base(&o.maker).is_some_and(|m|m.organization()==owner) {out.used(ID,i64::from(o.day),&o.center,1,"具已交付履带底盘");}
        }
    }
}
