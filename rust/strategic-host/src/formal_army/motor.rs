// One depot vehicle per treasury and station. A shift can either supply a civilian order
// or leave one set with the works until the next opening. No payment on hold.
use super::*;
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_bootstrap::{finance::armories::Draw,technology_v2::tariff_shift_present as shift_present},
    formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},
    formal_macro::LocalInputs,
    org_core::parliament::{Bill,is_veto},
};

const TERM:i64=28;
const SUPPLY:&str="motor_supply";
const TRUCK:&str="motor_trucks";
#[path="motor/tow.rs"]
mod tow;
#[path="motor/engineers.rs"]
mod engineers;
#[path="motor/practice.rs"]
mod practice;
#[path="motor/farm.rs"]
mod farm;
#[path="motor/chassis.rs"]
mod chassis;
#[path="motor/recovery.rs"]
mod recovery;
#[path="motor/orders.rs"]
mod orders;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Book {
    #[serde(skip_serializing_if="orders::Orders::empty")]
    orders:orders::Orders,
    #[serde(skip_serializing_if="recovery::Rescue::empty")]
    rescue:recovery::Rescue,
    #[serde(skip_serializing_if="chassis::Works::empty")]
    chassis:chassis::Works,
    #[serde(skip)]
    seals:BTreeMap<String,farm::Seal>,
    #[serde(skip_serializing_if="BTreeMap::is_empty")]
    farms:BTreeMap<u64,farm::FarmLot>,
    #[serde(default,skip_serializing_if="practice::Log::empty")]
    practice:practice::Log,
    #[serde(default,skip_serializing_if="tow::Towing::empty")]
    towing:tow::Towing,
    #[serde(default,skip_serializing_if="engineers::Corps::empty")]
    engineers:engineers::Corps,
    offers:BTreeMap<String,Run>,
    signed:BTreeMap<String,Permit>,
    held:BTreeMap<String,Run>,
    fleet:BTreeMap<String,Vehicle>,
    // Exists only between labour allocation and the daily army settlement.
    #[serde(skip)]
    duty:BTreeMap<String,Run>,
}

impl Book {
    pub(super) fn empty(&self)->bool {
        self.offers.is_empty() && self.signed.is_empty() && self.held.is_empty() && self.fleet.is_empty()
            && self.towing.empty() && self.engineers.empty() && self.practice.empty() && self.farms.is_empty() && self.chassis.empty()
            && self.rescue.empty() && self.orders.empty()
    }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Vehicle {
    purchase:Run,
    #[serde(default)]
    closed:u32,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    past:Vec<Run>,
    latest:Option<Run>,
}

fn depot(owner:&str,station:&str)->String {format!("depot:{}:{owner}:{station}",owner.len())}

impl Vehicle {
    fn trips(&self)->impl Iterator<Item=&Run> {
        std::iter::once(&self.purchase).chain(&self.past).chain(&self.latest)
    }
}

impl Book {
    // A legacy key is valid for the home station of that one vehicle only.
    fn slot(&self,owner:&str,station:&str)->String {
        if self.fleet.get(owner).is_some_and(|v|v.purchase.load.station==station)
            || self.held.get(owner).or_else(||self.offers.get(owner)).is_some_and(|r|r.load.station==station)
        {owner.to_owned()} else {depot(owner,station)}
    }
    fn permit(&self,party:&str,station:&str)->Option<&Permit> {
        self.signed.get(party).filter(|s|s.load.station==station)
            .or_else(||self.signed.get(&depot(party,station)))
    }
    fn consume_permit(&mut self,party:&str,station:&str) {
        if self.signed.get(party).is_some_and(|s|s.load.station==station) {self.signed.remove(party);}
        self.signed.remove(&depot(party,station));
    }
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Build { maker:String, receipt:String, set:i64 }

#[derive(Clone,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Load {
    owner:String, army:String, good:String, station:String, center:String,
    site:AdminId, national:bool, metres:i64, milli:i64,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit { day:i64, load:Load, maker:Option<String>, limit:i64 }

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    #[serde(default,skip_serializing_if="Option::is_none")]
    contact:Option<practice::Contact>,
    // Absent in older contracts. They and all manual orders remain itemized.
    #[serde(default)]
    automatic:bool,
    #[serde(default)]
    by_station:bool,
    day:u32, load:Load, rate:i64, oil:i64, build:Option<Build>,
}

impl Load {
    fn hours(&self)->i64 {(2*self.metres+7500+14999)/15000}
    fn fuel(&self)->i64 {(6*self.metres+9999)/10000}
}

impl Run {
    fn total(&self)->Option<i64> {
        if !(1..=56_250).contains(&self.load.metres) || self.rate<=0 || self.oil<=0 {return None;}
        let mut sum=self.rate.checked_mul(self.load.hours())?.checked_add(self.oil)?;
        if let Some(b)=&self.build {
            if b.set<=0 {return None;}
            sum=sum.checked_add(b.set)?.checked_add(self.rate)?;
        }
        (sum<=MAX_AMOUNT).then_some(sum)
    }
    fn maker(&self)->Option<&str> {self.build.as_ref().map(|b|b.maker.as_str())}
    fn batch(&self)->String {
        if self.by_station {format!("motor:{}:{}",depot(&self.load.owner,&self.load.station),self.day)}
        else {format!("motor:{}:{}",self.load.owner,self.day)}
    }
    fn key(&self)->String {
        let l=&self.load;
        let origin=if self.automatic {"auto:"} else {""};
        let proof=self.contact.as_ref().map_or_else(String::new,|c|format!("{c:?}:"));
        format!("{proof}{origin}{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",self.batch(),l.army,l.station,l.center,l.site.index(),
            l.national,l.good,l.milli,l.metres,self.maker().unwrap_or(""),self.rate,self.total().unwrap())
    }
}

impl InitialWorld {
    fn motor_route(&self,id:&str,station:&str)->Option<i64> {
        let a=self.armies.units.get(id)?;
        let owner=&a.government;
        if a.strength==0 || a.destination.is_some() || !self.home_commands_army(a)
            || !self.army_supplied_by_home(a) || !self.military_counter_public(a)
            || self.army_unavailable_for_land(id) || self.military_refuses_orders(id) {return None;}
        let mut point=self.place_coordinates(station)?;
        let metres=ground_distance_metres(point,a.point).ceil() as i64;
        if !(1..=56_250).contains(&metres) {return None;}
        let d=self.deployed_district(a)?;
        if self.controlled_logistics_station(owner,d,a.point).is_some() {return None;}
        // Follow the same dry ground as a march. Neither a concession nor
        // hostile control can be skipped by using a direct distance quote.
        let clear=|p|->Option<()> {
            let cell=self.world_military_cell_at(p,5)?;
            let district=self.administrative_opening.district_at(p)?;
            let row=self.administration().get(district)?;
            if self.supply_controller(district)!=Some(owner.as_str()) || row.contested
                || row.controlling_government_org_id.as_deref()!=Some(owner.as_str())
                || row.occupation!=crate::administrative::Occupation::Unoccupied
                || self.armies.units.values().any(|b|b.strength>0 && same_space(b.cell,cell)
                    && self.at_war(owner,&b.government)) {return None;}
            self.validate_concession_entry(owner,p).ok()
        };
        clear(point)?;
        for _ in 0..12 {
            let (next,done)=march_leg(point,a.point,MARCH_LEG_METRES as f64);
            if !self.administrative_opening.land_segment(point,next).ok()? {return None;}
            clear(next)?;
            if done {return Some(metres);}
            point=next;
        }
        None
    }

    fn motor_need(&self,id:&str,g:&str)->i64 {
        let Some(a)=self.armies.units.get(id) else {return 0};
        // A disconnected receipt is the only basis for scheduling a lorry.
        // Subtract all retail, depot and paid pending supplies, including
        // local bins which do not appear in the station network.
        let ord=&a.ordnance;
        let Some(food)=ord.rations.as_ref().filter(|f|!f.linked) else {return 0};
        let Some(day)=ord.last_day else {return 0};
        if !(0..=1).contains(&(self.clock.current_day()-day)) {return 0;}
        let gap=if g=="preserved_food" {food.shortfall_milli()} else {
            ord.last_demand_milli.get(g).copied().unwrap_or(0)
                .saturating_sub(ord.last_bought_milli.get(g).copied().unwrap_or(0))
                .saturating_sub(ord.last_allocated_milli.get(g).copied().unwrap_or(0))
                .saturating_sub(ord.last_delayed_milli.get(g).copied().unwrap_or(0))
        };
        if gap<=0 {return 0;}
        let policy=&self.org_registry.allocation;
        if policy.stopped(id,g) {return 0;}
        let limit=policy.target(id,g);
        let n=if g=="preserved_food" {
            let people=a.strength.saturating_add(a.condition.wounded);
            limit.limit((i128::from(people)*i128::from(self.staple_weight_target())).min(i128::from(MAX_AMOUNT)) as i64)
        } else {
            let daily=self.current_army_demand(id).get(g).copied().unwrap_or(0);
            let equipment=a.equipment_targets().into_iter().find(|(good,_)|good==g).map_or(0,|(_,n)|n);
            let owned=a.ordnance.equipment_milli.get(g).copied().unwrap_or(0);
            limit.limit(daily).saturating_add((limit.limit(equipment)-owned).max(0)).min(MAX_AMOUNT)
        };
        n.saturating_sub(self.in_transit_army_milli(id,g)).saturating_sub(self.unissued_army_freight_milli(id,g)).min(gap)
    }

    fn motor_stock(&self,l:&Load)->Option<i64> {
        let net=self.transport.network();
        if self.administrative_opening.station_district(net,&l.station)!=Some(l.site)
            || self.supply_controller(l.site)!=Some(&l.owner)
            || self.armies.units.get(&l.army)?.government!=l.owner
            || self.motor_route(&l.army,&l.station)?!=l.metres {return None;}
        if l.national {
            if self.depot_service_station(&l.owner)?!=l.station
                || self.stock_center(self.market_unit_at(&l.station)?,&l.station)!=l.center {return None;}
            self.military_depot(&l.owner)?.get(&l.good).copied()
        } else {
            if !self.treasury_issue_authorized(&l.army,&l.good)
                || net.routing_node(l.center.strip_prefix("market:center:")?)?!=l.station {return None;}
            self.treasury_arms(&l.owner,&l.good).find(|(c,d,_)|*c==l.center && *d==l.site).map(|(_,_,n)|n)
        }
    }

    fn motor_quote(&self,mut r:Run)->Option<Run> {
        let l=&r.load;
        let node=self.macro_economy.local.get(&l.center)?;
        // Keep the offer's hourly rate once a driver has been reserved.
        if r.rate==0 {r.rate=node.paid_sector_work(i64::from(r.day)*MINUTES_PER_DAY)[1].0?;}
        r.oil=self.macro_economy.construction_input_quote(&node.unit,&l.center,"kerosene",l.fuel()).ok()?;
        r.total()?;
        Some(r)
    }

    fn motor_candidate(&self,id:&str,g:&str,center:&str,station:&str,national:bool,day:u32,
        makers:&BTreeMap<String,Vec<String>>,used:&BTreeSet<String>)->Option<Run> {
        let owner=&self.armies.units[id].government;
        let book=&self.armies.motors;
        let key=book.slot(owner,station);
        if book.duty.values().any(|r|r.load.owner==*owner && r.load.station==station)
            || book.held.contains_key(&key) || book.towing.busy(&key) || book.towing.ordered(&key)
            || book.engineers.busy(&key,i64::from(day)) || book.rescue.occupied(&key,i64::from(day)) {return None;}
        let fleet=book.fleet.get(&key);
        if fleet.is_some_and(|v|v.purchase.load.center!=center || v.purchase.load.station!=station)
            || fleet.is_none() && !makers.contains_key(center) {return None;}
        let need=self.motor_need(id,g);
        if need<=0 {return None;}
        let site=self.administrative_opening.station_district(self.transport.network(),station)?;
        let metres=self.motor_route(id,station)?;
        let mut load=Load{owner:owner.clone(),army:id.into(),site,good:g.into(),center:center.into(),
            station:station.into(),metres,national,milli:0};
        let grams=self.macro_economy.truck_payload_grams(g,1)?;
        load.milli=need.min(self.motor_stock(&load)?).min((2_000_000-load.fuel()*1000)/grams);
        if load.milli<=0 {return None;}
        let build=if fleet.is_some() {None} else {
            let set=self.macro_economy.truck_set_price(center)?;
            let options=makers[center].iter().filter(|f|!used.contains(*f)).filter_map(|firm|{
                let p=self.funded_site_base(firm)?;
                if p.district_id!=site || self.credit_center(p).ok()?!=center ||
                    p.outputs.get("machinery")?.checked_mul(*self.enterprises.industry_daily_batches.get(firm)?)?<1000 {return None;}
                let receipt=self.truck_shift(p,day)?;
                if self.ledger.disputed(&receipt) {return None;}
                Some((!self.technology_known_by(&p.organization(),TRUCK,i64::from(day)-1),
                    Build{maker:firm.clone(),receipt,set}))
            });
            Some(options.min_by_key(|(unknown,_)|*unknown)?.1)
        };
        self.motor_quote(Run{contact:None,automatic:false,by_station:true,day:day.checked_add(1)?,load,build,rate:0,oil:0})
    }
}

impl InitialWorld {
    fn motor_proposal(&self,id:&str,day:u32,makers:&BTreeMap<String,Vec<String>>,
        used:&BTreeSet<String>)->Option<Run> {
        let owner=&self.armies.units[id].government;
        for good in ["ammunition","small_arms"] {
            for (center,_,_) in self.treasury_arms(owner,good) {
                let Some(station)=center.strip_prefix("market:center:").and_then(|s|self.transport.network().routing_node(s))
                    else {continue};
                if let Some(run)=self.motor_candidate(id,good,center,station,false,day,makers,used) {return Some(run);}
            }
        }
        let goods=self.military_depot(owner)?;
        let station=self.depot_service_station(owner)?;
        let center=self.stock_center(self.market_unit_at(station)?,station);
        goods.iter().filter(|(_,n)|**n>0).find_map(|(g,_)|
            self.motor_candidate(id,g,&center,station,true,day,makers,used))
    }

    fn current_motor_offer(&self,r:&Run)->bool {
        let day=self.clock.current_day();
        let Some(b)=&r.build else {return false};
        let Some(p)=self.funded_site_base(&b.maker) else {return false};
        (0..=TERM).contains(&(day+1-i64::from(r.day))) && !self.ledger.disputed(&b.receipt)
            && self.credit_center(p).ok().as_ref()==Some(&r.load.center)
            && self.maintenance_principal(p)==Some((p.organization(),p.firm()))
            && !self.org_registry.allocation.stopped(&p.organization(),"production")
            && !self.org_registry.allocation.stopped(&p.organization(),"consumables")
            && self.motor_need(&r.load.army,&r.load.good)>0 && self.motor_stock(&r.load).is_some_and(|n|n>0)
    }

    pub(in crate::formal_bootstrap) fn motor_supplier_site(&self,owner:&str)->bool {
        self.armies.motors.offers.values().any(|r|r.maker().and_then(|f|self.funded_site_base(f))
            .is_some_and(|p|p.organization()==owner) && self.current_motor_offer(r))
    }

    // Review existing paid vehicles and priced coursework only. A proposal
    // never reserves a truck, starts a journey or generates a training log.
    fn drill_truck(&self,owner:&str,slot:&str)->Option<&Load>{
        let b=&self.armies.motors;
        let v=b.fleet.get(slot)?;
        let l=&v.purchase.load;
        let day=self.clock.current_day()+1;
        (l.owner==owner && self.supply_controller(l.site)==Some(owner)
            && self.fiscal_district_owner(l.site)==Some(owner) && !self.administration().get(l.site)?.contested
            && !self.ledger.disputed(&v.purchase.batch()) && !self.ledger.disputed(&format!("{}:set",v.purchase.batch()))
            && self.motor_valid_run(&v.purchase,true,false) && b.permit(owner,&l.station).is_none()
            && !b.held.contains_key(slot) && !b.duty.contains_key(slot) && !b.towing.ordered(slot)
            && !b.towing.ran(slot,day) && !b.engineers.ordered(slot) && !b.engineers.busy(slot,day)
            && !b.rescue.occupied(slot,day)).then_some(l)
    }

    pub(in crate::formal_bootstrap::army) fn drill_budget(&self,o:&str,center:&str,lots:&[(&str,i64)],hours:i64)->bool{
        let Some(node)=self.macro_economy.local.get(center) else{return false;};
        let Some(c)=self.ledger.default_account(o) else{return false;};
        if self.military_pay_overdue(o) || self.org_registry.allocation.stopped(o,"consumables")
            || !self.public_works_authorized(o,self.player_directs(o).then_some(self.player.as_str())) {return false;}
        let rate=if hours>0 {node.paid_sector_work((self.clock.current_day()+1)*MINUTES_PER_DAY)[1].0}else{Some(0)};
        let Some(mut total)=rate.and_then(|n|n.checked_mul(hours)) else{return false;};
        for &(g,n) in lots{
            if self.org_registry.allocation.stopped(o,g){return false;}
            let Ok(p)=self.macro_economy.construction_input_quote(&node.unit,center,g,n) else{return false;};
            if p<=0{return false;}
            let Some(sum)=total.checked_add(p) else{return false;};
            total=sum;
        }
        total>0 && i128::from(total)+i128::from(self.wages.unpaid_for(c.account_id))
            <=i128::from(c.available.min(self.discretionary_cash(o)))
    }

    pub(in crate::formal_bootstrap) fn motor_study_site(&self,owner:&str)->bool {
        self.armies.motors.fleet.values().any(|v|{
            let p=&v.purchase;
            p.load.owner==owner && self.supply_controller(p.load.site)==Some(owner)
                && !self.ledger.disputed(&format!("{}:set",p.batch())) && self.motor_valid_run(p,true,false)
        }) || self.armies.motors.offers.values().any(|r|r.load.owner==owner && self.current_motor_offer(r)
            && r.maker().and_then(|f|self.funded_site_base(f))
                .is_some_and(|p|self.technology_known_by(&p.organization(),TRUCK,self.clock.current_day())))
            || self.armies.units.iter().any(|(id,a)|{
                if a.government!=owner || !self.field_trial_site(id,a).0 || a.condition.arrears_centimes!=0
                    || !a.condition.payroll_posting_day().is_some_and(|d|(self.clock.current_day()-1..=self.clock.current_day()).contains(&d))
                    || !a.ordnance.last_allocated_milli.values().any(|&n|n>0){return false;}
                let Some(d)=self.deployed_district(a) else{return false;};
                let Some(s)=self.controlled_logistics_station(owner,d,a.point) else{return false;};
                let Some(unit)=self.market_unit_at(s) else{return false;};
                let center=self.stock_center(unit,s);
                self.local_truck_example(&center,self.clock.current_day()+1)
                    && self.drill_budget(owner,&center,&[("kerosene",1)],1)
            })
    }

    fn motor_consent(&self,party:&str,r:&Run)->bool {
        if !self.player_directs(party) {return true;}
        self.armies.motors.permit(party,&r.load.station).is_some_and(|s|s.load==r.load && s.maker.as_deref()==r.maker()
            && (1..=TERM).contains(&(i64::from(r.day)-s.day)) && r.total().is_some_and(|n|n<=s.limit))
    }

    fn motor_ready(&self,r:&Run)->bool {
        let owner=&r.load.owner;
        let day=i64::from(r.day);
        let manual=self.player_directs(owner);
        let Some(total)=r.total() else {return false};
        let Some(t)=self.ledger.default_account(owner) else {return false};
        let free=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(t.account_id));
        if !self.public_works_authorized(owner,manual.then_some(self.player.as_str()))
            || self.military_pay_overdue(owner) || !self.motor_consent(owner,r)
            || !manual && self.fiscal_standing(owner).is_some_and(|s|s.under_pressure)
            || self.org_registry.allocation.stopped(owner,"consumables")
            || total>t.available || i128::from(total)>free/if manual {1} else {10}
            || !self.technology_known_by(owner,SUPPLY,day-1) || !self.technology_known_by(owner,TRUCK,day-1)
            || self.ledger.has_payment_batch(&r.batch()) || self.ledger.retired_order(&r.batch()) {return false;}
        if let Some(b)=&r.build {
            let Some(p)=self.funded_site_base(&b.maker) else {return false};
            if p.firm()!=b.maker || !self.technology_known_by(&p.organization(),TRUCK,day-2)
                || self.maintenance_principal(p)!=Some((p.organization(),p.firm()))
                || self.org_registry.allocation.stopped(&p.organization(),"production")
                || self.org_registry.allocation.stopped(&p.organization(),"consumables")
                || !self.motor_consent(&p.organization(),r) || self.ledger.disputed(&b.receipt)
                || self.ledger.room_for_receipt(&p.account()).unwrap_or(0)<r.rate {return false;}
        }
        true
    }

    pub(in crate::formal_bootstrap) fn plan_military_trucks(&mut self,day:u32,
        makers:&BTreeMap<String,Vec<String>>,used:&mut BTreeSet<String>) {
        let b=&mut self.armies.motors;
        let retained=b.practice.retained();
        for (slot,v) in &mut b.fleet {
            // A purchase and the last run stay live. Let the existing ledger
            // close older automatic trips only after its settlement window.
            let before=v.past.len();
            v.past.retain(|r|!r.automatic || retained.contains(&(slot.as_str(),r.day))
                || !self.ledger.before_window((i64::from(r.day)+1)*MINUTES_PER_DAY-1)
                || ["driver","oil"].iter().any(|part|self.ledger.disputed(&format!("{}:{part}",r.batch()))));
            v.closed+=u32::try_from(before-v.past.len()).unwrap();
        }
        b.offers.retain(|_,r|i64::from(day)+1-i64::from(r.day)<=TERM);
        b.signed.retain(|_,s|i64::from(day)-s.day<=TERM);
        if makers.is_empty() && b.fleet.is_empty() {return;}
        let mut spending=BTreeMap::<String,i128>::new();
        let mut units=self.armies.units.iter().filter(|(id,a)|a.strength>0 && a.destination.is_none()
            && a.ordnance.rations.as_ref().is_some_and(|r|!r.linked)
            && !self.armies.motors.duty.values().any(|r|r.load.army.as_str()==id.as_str()))
            .map(|(id,a)|(std::cmp::Reverse(self.army_directive(id).priority),id.clone(),a.government.clone()))
            .collect::<Vec<_>>();
        units.sort();
        for (_,id,owner) in units {
            let Some(r)=self.motor_proposal(&id,day,makers,used) else {continue};
            let key=self.armies.motors.slot(&owner,&r.load.station);
            if !self.motor_ready(&r) {
                if !self.armies.motors.offers.get(&key).is_some_and(|q|q.day==r.day) {
                    self.armies.motors.offers.insert(key,r);
                }
                continue;
            }
            let t=self.ledger.default_account(&owner).unwrap();
            let free=i128::from(self.discretionary_cash(&owner))-i128::from(self.wages.unpaid_for(t.account_id));
            let reserved=spending.entry(owner.clone()).or_default();
            let amount=i128::from(r.total().unwrap());
            if *reserved+amount>free/if self.player_directs(&owner) {1} else {10} {continue;}
            *reserved+=amount;
            if let Some(m)=r.maker() {
                used.insert(m.to_owned());
                self.macro_economy.hold_truck_set(&r.load.center,m);
            }
            self.armies.motors.offers.remove(&key);
            self.armies.motors.held.insert(key,r);
        }
    }

    pub(in crate::formal_bootstrap) fn reserve_motor_drivers(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>) {
        for (owner,r) in std::mem::take(&mut self.armies.motors.held) {
            let l=&r.load;
            let valid=i64::from(r.day)==day && self.motor_need(&l.army,&l.good)>=l.milli
                && self.motor_stock(l).is_some_and(|n|n>=l.milli) && self.motor_ready(&r)
                && r.build.as_ref().is_none_or(|b|self.funded_site_base(&b.maker)
                    .and_then(|p|self.truck_shift(p,r.day-1)).as_ref()==Some(&b.receipt));
            if valid && local.get_mut(&l.center).is_some_and(|input|
                self.macro_economy.reserve_motor_hours(&l.center,day,input,l.site,l.hours())) {
                self.armies.motors.duty.insert(owner,r);
            } else if r.build.is_some() {self.macro_economy.release_truck_set(&l.center);}
        }
        self.reserve_tow_drivers(day,local);
    }

    pub(super) fn release_motor_duties(&mut self) {
        for r in std::mem::take(&mut self.armies.motors.duty).into_values() {
            if r.build.is_some() {self.macro_economy.release_truck_set(&r.load.center);}
        }
    }

    fn motor_invoices(&self,r:&Run)->Option<Vec<(String,String,i64,&'static str,String)>> {
        let id=r.batch();
        let center=&r.load.center;
        let unit=&self.macro_economy.local.get(center)?.unit;
        let market=Ledger::market_account_id(&self.macro_economy.markets().get(unit)?.id);
        let workers=self.ledger.opening_class_account(center,0).ok()?;
        let mut rows=vec![
            (format!("{id}:oil"),market.clone(),r.oil,"goods","kerosene".into()),
            (format!("{id}:driver"),workers,r.rate*r.load.hours(),"wage",r.key()),
        ];
        if let Some(b)=&r.build {
            rows.push((format!("{id}:set"),market,b.set,"goods","machinery".into()));
            rows.push((format!("{id}:order"),self.funded_site_base(&b.maker)?.account(),r.rate,"goods",b.receipt.clone()));
        }
        Some(rows)
    }

    pub(super) fn dispatch_motor_load(&mut self,owner:&str,id:&str,g:&str,need:i64)->io::Result<i64> {
        let Some((slot,r))=self.armies.motors.duty.iter().find(|(_,r)|
            r.load.owner==owner && r.load.army==id && r.load.good==g) else {return Ok(0)};
        let slot=slot.clone();
        let l=&r.load;
        if id!=l.army || g!=l.good || need<l.milli || self.motor_stock(l).is_none_or(|n|n<l.milli)
            || self.clock.current_day()!=i64::from(r.day) {return Ok(0);}
        let Some(mut r)=self.motor_quote(r.clone()).filter(|q|self.motor_ready(q)) else {return Ok(0)};
        r.automatic=!self.player_directs(owner) && self.armies.motors.permit(owner,&r.load.station).is_none();
        r.contact=self.motor_contact(&r.load);
        let l=&r.load;
        let Some(rows)=self.motor_invoices(&r) else {return Ok(0)};
        let node=&self.macro_economy.local[&l.center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let goods=r.oil+r.build.as_ref().map_or(0,|b|b.set);
        if node.receipts_due>MAX_AMOUNT-goods
            || self.ledger.room_for_receipt(&Ledger::market_account_id(&market)).unwrap_or(MAX_AMOUNT)<goods
            || self.ledger.room_for_receipt(&rows[1].1).unwrap_or(0)<rows[1].2
            || rows.iter().any(|(k,..)|self.ledger.payment(k).is_some()) {return Ok(0);}
        if let Err(e)=self.review_budget_bill(owner,Bill::Army(1)) {
            if is_veto(&e) {return Ok(0);}
            return Err(e);
        }
        let minute=self.clock.snapshot().total_minutes;
        let payer=self.ledger.treasury_account(owner)?;
        let legs=rows.iter().map(|(key,to,n,kind,reference)|PaymentLeg{
            id:key,from:&payer,to,amount:*n,kind,reference}).collect::<Vec<_>>();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&l.center,&[("kerosene",l.fuel())],|prices|{
            if prices!=[r.oil] {return Err(invalid("军车往返煤油报价已变"));}
            ledger.with_market_seller(&market,|book|book.batch_payment(&r.batch(),&legs,minute,&BTreeMap::new()))
        })?;
        let n=l.milli;
        self.debit_store(owner,id,g,(!l.national).then_some(l.center.as_str()),n,Draw::Supply);
        let maker=r.maker().and_then(|f|self.funded_site_base(f)).map(|p|p.organization());
        let book=&mut self.armies.motors;
        book.duty.remove(&slot);
        book.consume_permit(owner,&l.station);
        if let Some(b)=&r.build {
            self.macro_economy.collect_truck_set(&l.center,b.set);
            book.consume_permit(&maker.unwrap(),&l.station);
            book.fleet.insert(slot.clone(),Vehicle{purchase:r,closed:0,past:Vec::new(),latest:None});
        } else {
            let v=book.fleet.get_mut(&slot).unwrap();
            if let Some(previous)=v.latest.replace(r) {v.past.push(previous);}
        }
        self.observe_motor_crew(&slot);
        Ok(n)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn motor_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.armies.motors;
        b.offers.values().chain(b.held.values()).chain(b.duty.values())
            .chain(b.fleet.values().flat_map(Vehicle::trips))
            .flat_map(|r|std::iter::once(r.batch()).chain(r.build.as_ref().map(|b|b.receipt.clone())))
            .chain(b.towing.receipts())
            .chain(b.engineers.receipts())
            .chain(b.farms.values().map(|s|s.output.clone()))
            .chain(b.chassis.receipts())
            .chain(b.rescue.receipts())
            .chain(b.orders.receipts())
            .chain(self.rear_receipts())
    }

    pub(in crate::formal_bootstrap) fn motor_shifts(&self)->io::Result<BTreeSet<(Option<&str>,u32)>> {
        let b=&self.armies.motors;
        let mut used=BTreeSet::new();
        for k in b.chassis.shifts() {
            if !used.insert(k) {return Err(invalid("重复底盘生产班"));}
        }
        for s in b.farms.values() {
            if !used.insert((Some(s.maker.as_str()),s.day)) {return Err(invalid("重复农机生产班"));}
        }
        for r in b.held.values().chain(b.fleet.values().map(|v|&v.purchase)) {
            if r.build.is_some() && !used.insert((r.maker(),r.day.saturating_sub(1))) {
                return Err(invalid("军车重复占用生产班次"));
            }
        }
        Ok(used)
    }

    fn motor_valid_load(&self,l:&Load)->bool {
        (1..=56_250).contains(&l.metres)
            && self.political_organization(&l.owner).is_some() && !l.army.is_empty()
            && self.administrative_opening.station_district(self.transport.network(),&l.station)==Some(l.site)
            && self.macro_economy.local.contains_key(&l.center)
            && self.macro_economy.truck_payload_grams(&l.good,l.milli).is_some_and(|n|n<=2_000_000-l.fuel()*1000)
    }

    fn motor_valid_run(&self,r:&Run,paid:bool,held:bool)->bool {
        let l=&r.load;
        let day=i64::from(r.day);
        let now=self.clock.current_day();
        if day<2 || day>now+1 || r.automatic && !paid || paid && day>now || held && day!=now+1
            || crate::calendar::date_at_day(day-1).0<1911 || r.total().is_none()
            || !self.motor_valid_load(l) || self.ledger.has_payment_batch(&r.batch())!=paid
            || !paid && r.contact.is_some() || !self.valid_motor_contact(r) {return false;}
        if let Some(b)=&r.build {
            let Some(p)=self.funded_site_base(&b.maker) else {return false};
            if p.recipe!="machine_works" || p.district_id!=l.site || self.macro_economy.local[&l.center].unit!=p.polity
                || !shift_present(&self.ledger,p,r.day-1,&b.receipt)
                || (held || paid) && !self.technology_known_by(&p.organization(),TRUCK,day-2)
                || held && p.outputs.get("machinery").copied().unwrap_or(0)
                    .saturating_mul(self.enterprises.industry_daily_batches.get(&b.maker).copied().unwrap_or(0))<1000
                {return false;}
        }
        if (held || paid) && (!self.technology_known_by(&l.owner,SUPPLY,day-1)
            || !self.technology_known_by(&l.owner,TRUCK,day-1)) {return false;}
        if !paid {return true;}
        let payer=format!("account:treasury:{}",l.owner);
        self.motor_invoices(r).is_some_and(|rows|rows.into_iter().all(|(id,to,n,kind,reference)|
            self.ledger.payment_minute(&id).is_some_and(|m|m/MINUTES_PER_DAY==day)
                && self.ledger.has_payment(&id,&payer,&to,n,kind,&reference)))
    }

    pub(super) fn validate_motors(&self)->io::Result<()> {
        self.validate_army_field_orders()?;
        self.validate_farm_sets()?;
        self.validate_chassis()?;
        self.validate_tows()?;
        self.validate_motor_engineers()?;
        self.validate_recovery()?;
        self.validate_motor_learning()?;
        let b=&self.armies.motors;
        let fits=|o:&str,r:&Run|{
            o==b.slot(&r.load.owner,&r.load.station) && match b.fleet.get(o) {
                Some(v)=>r.build.is_none() && r.load.center==v.purchase.load.center
                    && r.load.station==v.purchase.load.station && r.day>v.latest.as_ref().unwrap_or(&v.purchase).day,
                None=>r.build.is_some(),
            }
        };
        let mut armies=BTreeSet::new();
        let mut receipts=BTreeSet::new();
        let mut permits=BTreeSet::new();
        if b.offers.iter().any(|(o,r)|!fits(o,r) || !self.motor_valid_run(r,false,false))
            || b.held.iter().any(|(o,r)|b.offers.contains_key(o) || !fits(o,r)
                || !armies.insert(&r.load.army) || !self.motor_valid_run(r,false,true))
            || b.signed.iter().any(|(key,s)|{
                let party=if key==&s.load.owner || *key==depot(&s.load.owner,&s.load.station) {s.load.owner.clone()}
                    else if let Some(p)=s.maker.as_deref().and_then(|f|self.funded_site_base(f)) {
                        if p.recipe!="machine_works" {return true;}
                        p.organization()
                    } else {return true};
                (*key!=party && *key!=depot(&party,&s.load.station))
                    || !permits.insert((party,&s.load.station)) || !self.motor_valid_load(&s.load)
                    || !(1..=MAX_AMOUNT).contains(&s.limit) || !(0..=self.clock.current_day()).contains(&s.day)
            })
            || b.fleet.iter().any(|(key,v)|{
                let l=&v.purchase.load;
                if *key!=b.slot(&l.owner,&l.station) || v.purchase.build.is_none()
                    || (!v.past.is_empty() || v.closed>0) && v.latest.is_none()
                    || u64::from(v.closed)+v.trips().count() as u64>
                        u64::from(v.latest.as_ref().unwrap_or(&v.purchase).day.saturating_sub(v.purchase.day))+1
                {return true;}
                let mut last=0;
                v.trips().any(|r|{
                    let invalid=r.load.owner!=l.owner || r.load.center!=l.center || r.load.station!=l.station
                        || r.day<=last || last!=0 && r.build.is_some() || !self.motor_valid_run(r,true,false)
                        || !receipts.insert(r.batch());
                    last=r.day;
                    invalid
                })
            }) {return Err(invalid("军车任务、班次或付款记录不符"));}
        Ok(())
    }

    fn motor_party(&self,r:&Run,owner:&str)->bool {
        r.load.owner==owner || r.maker().and_then(|f|self.funded_site_base(f)).is_some_and(|p|p.organization()==owner)
    }

    pub(in crate::formal_bootstrap) fn motor_choices(&self,owner:&str)->Vec<(String,String)> {
        let mut rows=Vec::new();
        if !self.player_directs(owner) {return rows;}
        rows.extend(self.tow_choices(owner));
        rows.extend(self.engineer_choices(owner));
        rows.extend(self.chassis_choices(owner));
        rows.extend(self.recovery_choices(owner));
        rows.extend(self.dispatch_choices(owner));
        rows.extend(self.radio_choices(owner));
        rows.extend(self.rifle_choices(owner));
        rows.extend(self.rear_choices(owner));
        let book=&self.armies.motors;
        let describe=|r:&Run| {
            let l=&r.load;
            format!("{} 至 {} · {} {}千分单位 · 单程{}米 · 往返煤油{}千克 · 司机{}小时 · 总额{}",
                l.station,l.army,l.good,l.milli,l.metres,l.fuel(),l.hours(),self.organization_currency(owner).amount(r.total().unwrap()))
        };
        for v in book.fleet.values().filter(|v|v.purchase.load.owner==owner) {
            rows.push((String::new(),format!("{} 军车1辆 · 已配送{}趟 · 其中已结清归总{}趟",
                v.purchase.load.station,u64::from(v.closed)+v.trips().count() as u64,v.closed)));
            for r in v.trips() {
                rows.push((String::new(),format!("第{}日 · {} · 票号 {}",r.day,describe(r),r.batch())));
            }
        }
        for r in book.held.values().filter(|r|self.motor_party(r,owner)) {
            rows.push((String::new(),format!("军车次晨待发 · 未付款 · {}",describe(r))));
        }
        for (key,s) in &book.signed {
            if key!=owner && *key!=depot(owner,&s.load.station) {continue;}
            rows.push((format!("motor:cancel:{}:{}",s.day,key),format!("撤回军车单 · {} 至 {} · 至第{}日",
                s.load.station,s.load.army,s.day+TERM)));
        }
        let today=self.clock.current_day();
        for r in book.offers.values().filter(|r|self.motor_party(r,owner)) {
            let l=&r.load;
            if book.permit(owner,&l.station).is_some() || book.towing.ordered(&book.slot(&l.owner,&l.station))
                || book.engineers.ordered(&book.slot(&l.owner,&l.station))
                || book.rescue.occupied(&book.slot(&l.owner,&l.station),today+1)
                || !self.technology_known_by(&l.owner,SUPPLY,today)
                || l.owner==owner && !self.public_works_authorized(owner,Some(&self.player))
                || self.motor_stock(l).is_none_or(|n|n<l.milli) || self.motor_need(&l.army,&l.good)<l.milli {continue;}
            let action=if let Some(p)=r.maker().and_then(|f|self.funded_site_base(f)) {
                if !self.technology_known_by(&p.organization(),TRUCK,today) {continue;}
                if owner==l.owner {format!("向{}订军车1辆并首运",p.name)}
                else {format!("接{}军车订单1辆",l.owner)}
            } else {"派军车1趟".into()};
            rows.push((r.key(),format!("{action} · {} · 以报价为限，28日内有效",describe(r))));
        }
        rows
    }

    pub(in crate::formal_bootstrap) fn sign_motor_choice(&mut self,owner:&str,key:&str)->io::Result<()> {
        if key.is_empty() || !self.motor_choices(owner).iter().any(|(k,_)|k==key) {
            return Err(invalid("军车报价或签署权限已变更"));
        }
        if key.starts_with("motor:chassis:") {return self.sign_chassis(owner,key);}
        if key.starts_with("motor:dispatch:") {return self.sign_dispatch(owner,key);}
        if key.starts_with("motor:radio:") {return self.sign_radio(owner,key);}
        if key.starts_with("motor:rifles:") {return self.sign_rifle_choice(owner,key);}
        if key.starts_with("motor:care:") || key.starts_with("motor:ward:"){return self.sign_rear(owner,key);}
        if key.starts_with("motor:recover:") || key.starts_with("motor:recover-cancel:") {return self.sign_recovery(owner,key);}
        if key.starts_with("motor:tow:") || key.starts_with("motor:tow-cancel:") {
            return self.sign_tow(owner,key);
        }
        if key.starts_with("motor:engineers:") || key.starts_with("motor:engineer-cancel:") {
            return self.sign_engineer(owner,key);
        }
        let book=&mut self.armies.motors;
        if key.starts_with("motor:cancel:") {
            book.signed.retain(|k,s|format!("motor:cancel:{}:{}",s.day,k)!=key);
            return Ok(());
        }
        let r=book.offers.values().find(|r|r.key()==key).unwrap();
        book.signed.insert(depot(owner,&r.load.station),Permit{day:self.clock.current_day(),load:r.load.clone(),
            maker:r.maker().map(str::to_owned),limit:r.total().unwrap()});
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn motor_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.tow_adoption(owner,out);
        self.engineer_adoption(owner,out);
        self.chassis_adoption(owner,out);
        self.recovery_adoption(owner,out);
        self.radio_adoption(owner,out);
        self.rear_adoption(owner,out);
        if !out.has(TRUCK) && !out.has(SUPPLY) {return;}
        let book=&self.armies.motors;
        for (key,s) in &book.signed {
            if key!=owner && *key!=depot(owner,&s.load.station) {continue;}
            let tech=if s.load.owner==owner {SUPPLY} else {TRUCK};
            if out.has(tech) {out.signed(tech,s.day,&s.load.station,"限额军车单");}
        }
        for v in book.fleet.values() {
            let p=&v.purchase;
            if !self.motor_party(p,owner) || !self.motor_valid_run(p,true,false)
                || self.ledger.disputed(&format!("{}:set",p.batch())) {continue;}
            if out.has(TRUCK) {
                out.installed(TRUCK,i64::from(p.day),&p.load.station,
                    if p.load.owner==owner {"兵站接车"} else {"交付军车"});
            }
            if out.has(SUPPLY) && p.load.owner==owner {
                for r in v.trips().filter(|r|self.motor_valid_run(r,true,false)
                    && !self.ledger.disputed(&format!("{}:driver",r.batch()))) {
                    let mass=self.macro_economy.truck_payload_grams(&r.load.good,r.load.milli).unwrap();
                    out.used(SUPPLY,i64::from(r.day),&r.load.station,mass,"克到队");
                }
            }
        }
    }
}
