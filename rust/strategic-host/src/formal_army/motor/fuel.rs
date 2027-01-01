// A second depot truck brings only the shortage on the final empty return.
// Both crews meet at the actual endpoint and leave it with no public stock.
use super::*;
pub(super) const MOBILE:&str="mobile_fuel_depots";
const OIL:&str="kerosene";

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Relay {
    pub(super) slot:String,
    metres:i64,
    pub(super) delivered:i64,
    rate:i64,
    price:i64,
}

impl Relay {
    fn burn(&self)->i64 {(6*self.metres+9999)/10000}
    pub(super) fn hours(&self,t:&Ticket)->i64 {
        // Load and unload take one hour together. The earlier truck
        // waits until both can start their respective return legs.
        let advance=t.metres()-t.approach-t.distance+1250*t.batches();
        (15_000+self.metres.max(advance)+self.metres+14999)/15000
    }
    pub(super) fn extra(&self,t:&Ticket)->Option<i64> {
        if self.slot.is_empty() || self.slot==t.slot || t.defense || t.rockets.is_some() || self.rate<=0 || self.price<=0
            || !(1..=56_250).contains(&self.metres) || self.hours(t)>8 || self.delivered<=0
            || self.delivered>t.fuel()-(3*(t.metres()-t.approach-t.distance)+9999)/10000
            || self.delivered+self.burn()>2000 {return None;}
        self.hours(t).checked_mul(self.rate)?.checked_add(self.price)
    }
    pub(super) fn driver(&self,t:&Ticket)->i64 {
        let back=t.approach+t.distance;
        (15_000+self.metres.min(56_251).max(t.metres()-back+1250*t.batches())+back+14999)/15000
    }
    pub(super) fn key(&self)->String {
        format!(":relay:{}:{}:{}:{}:{}",self.slot,self.metres,self.delivered,self.rate,self.price)
    }
    pub(super) fn label(&self,t:&Ticket)->String {
        format!("{}前移{}米 · 实交返程煤油{}千克 · 油车另耗{}千克、司机{}小时",
            self.slot,self.metres,self.delivered,self.burn(),self.hours(t))
    }
    pub(super) fn disputed(&self,w:&InitialWorld,t:&Ticket)->bool {
        ["relief","tanker"].iter().any(|p|w.ledger.disputed(&format!("{}:{p}",t.batch())))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn mobile_fuel_site(&self,owner:&str)->bool {
        let day=self.clock.current_day();
        let b=&self.armies.motors;
        b.fleet.len()>=2 && self.technology_known_by(owner,SUPPLY,day)
            && !self.technology_known_by(owner,MOBILE,day)
            && b.fleet.iter().any(|(slot,v)|v.purchase.load.owner==owner && !b.towing.ordered(slot)
                && b.permit(owner,&v.purchase.load.station).is_none()
                && (self.armies.units.iter().any(|(id,a)|a.government==owner && a.destination.is_some()
                    && self.tow_forecast(slot,id,day+1,true).is_some_and(|t|t.relay.is_some()))
                    || self.fuel_course(owner,slot)))
    }

    fn fuel_course(&self,o:&str,slot:&str)->bool{
        let Some(l)=self.drill_truck(o,slot) else{return false;};
        let Some(p)=self.place_coordinates(&l.station) else{return false;};
        self.armies.motors.fleet.keys().any(|s|{
            if s==slot{return false;}
            let Some(r)=self.drill_truck(o,s) else{return false;};
            if l.center==r.center{return false;}
            let Some(q)=self.place_coordinates(&r.station) else{return false;};
            let Some(d)=self.tow_path(o,p,q).filter(|&d|d>0) else{return false;};
            if self.tow_path(o,q,p).is_none(){return false;}
            let hours=(2*d+29_999)/15_000;
            let fuel=(3*d+9999)/10000;
            hours<=8 && self.drill_budget(o,&l.center,&[(OIL,fuel)],hours)
                && self.drill_budget(o,&r.center,&[(OIL,fuel*3)],hours)
        })
    }

    pub(super) fn relay_quote(&self,t:&mut Ticket,study:bool)->Option<()> {
        if t.defense || t.metres()>112_500 || t.metres()<=0 {return None;}
        let l=self.towing_site(t)?;
        let owner=&l.owner;
        if !study && !self.technology_known_by(owner,MOBILE,t.day-1)
            || self.org_registry.allocation.stopped(owner,OIL) || self.org_registry.allocation.stopped(&t.id,OIL) {return None;}
        let econ=&self.macro_economy;
        let unit=&econ.local.get(&l.center)?.unit;
        let available=(econ.local_good(&l.center,OIL)?.inventory*1000.).floor() as i64;
        if available<=0 || available>=t.fuel() {return None;}
        let delivered=t.fuel()-available;
        if delivered>t.fuel()-(3*(t.metres()-t.approach-t.distance)+9999)/10000 {return None;}
        let invoice=econ.construction_input_quote(unit,&l.center,OIL,available).ok()?;
        let b=&self.armies.motors;
        let mut best=None;
        let mut least=i64::MAX;
        for (slot,v) in &b.fleet {
            let target=&v.purchase.load;
            if slot==&t.slot || target.owner!=*owner || target.center==l.center
                || self.supply_controller(target.site)!=Some(owner)
                || b.duty.contains_key(slot) || b.held.contains_key(slot) || b.permit(owner,&target.station).is_some()
                || b.engineers.busy(slot,t.day) || b.engineers.ordered(slot) || b.rescue.occupied(slot,t.day)
                || i64::from(v.latest.as_ref().unwrap_or(&v.purchase).day)>=t.day || b.towing.ran(slot,t.day)
                || b.towing.signed.values().chain(b.towing.drivers.values()).any(|s|
                    s.slot!=t.slot && (s.slot==*slot || s.relay.as_ref().is_some_and(|r|r.slot==*slot))) {continue;}
            let Some(p)=self.place_coordinates(&target.station) else{continue};
            let Some(metres)=self.tow_path(owner,p,t.to) else{continue};
            let Some(node)=econ.local.get(&target.center) else{continue};
            let rate=if let Some(r)=&t.relay {
                if r.slot!=*slot || r.delivered!=delivered || metres>r.metres {continue;}
                r.rate
            }else{
                let Some(rate)=node.paid_sector_work(t.day*MINUTES_PER_DAY)[1].0 else{continue};
                rate
            };
            let mut relay=Relay{slot:slot.clone(),metres,delivered,rate,price:0};
            let Some(price)=econ.consignment_bunker_quote(&node.unit,&target.center,OIL,
                relay.burn()+delivered,unit,&l.center,OIL,available,invoice) else{continue};
            relay.price=price;
            let Some(extra)=relay.extra(t) else{continue};
            if relay.driver(t)<=8 && extra<least {best=Some(relay);least=extra;}
        }
        t.relay=Some(best?);
        t.oil=invoice;
        Some(())
    }

    pub(super) fn reserve_relay(&self,t:&Ticket,local:&mut BTreeMap<String,LocalInputs>)->bool {
        let Some(r)=&t.relay else{return false};
        let Some(l)=self.towing_site(t) else{return false};
        let other=&self.armies.motors.fleet[&r.slot].purchase.load;
        let Some(worker)=local.get_mut(&other.center) else{return false};
        if !self.macro_economy.reserve_motor_hours(&other.center,t.day,worker,other.site,r.hours(t)){return false;}
        if local.get_mut(&l.center).is_some_and(|input|
            self.macro_economy.reserve_motor_hours(&l.center,t.day,input,l.site,t.hours())) {return true;}
        let worker=local.get_mut(&other.center).unwrap();
        worker.hours+=r.hours(t) as f64;
        *worker.resources.district_budget(other.site).unwrap()+=r.hours(t) as f64;
        false
    }
}

impl InitialWorld {
    fn relay_rows(&self,t:&Ticket)->Option<Vec<(String,String,i64,&'static str,String)>> {
        let l=self.towing_site(t)?;
        let r=t.relay.as_ref()?;
        let other=&self.armies.motors.fleet.get(&r.slot)?.purchase.load;
        let seller=|p:&Load|Some(Ledger::market_account_id(
            &self.macro_economy.markets().get(&self.macro_economy.local.get(&p.center)?.unit)?.id));
        let batch=t.batch();
        Some(vec![
            (format!("{batch}:oil"),seller(l)?,t.oil,"goods",OIL.into()),
            (format!("{batch}:relief"),seller(other)?,r.price,"goods",OIL.into()),
            (format!("{batch}:driver"),self.ledger.opening_class_account(&l.center,0).ok()?,t.hours()*t.rate,"wage",t.key()),
            (format!("{batch}:tanker"),self.ledger.opening_class_account(&other.center,0).ok()?,r.hours(t)*r.rate,"wage",t.key()),
        ])
    }

    pub(super) fn relay_paid(&self,t:&Ticket,l:&Load)->bool {
        let payer=format!("account:treasury:{}",l.owner);
        self.relay_rows(t).is_some_and(|rows|rows.iter().all(|(id,to,n,kind,reference)|
            self.ledger.payment_minute(id).is_some_and(|m|m/MINUTES_PER_DAY==t.day)
            && self.ledger.has_payment(id,&payer,to,*n,kind,reference)))
    }

    pub(super) fn pay_relay(&mut self,t:&Ticket)->io::Result<bool> {
        let Some(l)=self.towing_site(t) else{return Ok(false)};
        let Some(r)=&t.relay else{return Ok(false)};
        let Some(rows)=self.relay_rows(t) else{return Ok(false)};
        let owner=l.owner.clone();
        let other=&self.armies.motors.fleet[&r.slot].purchase.load;
        let econ=&self.macro_economy;
        let centers=[l.center.clone(),other.center.clone()];
        let units=centers.each_ref().map(|c|econ.local[c].unit.clone());
        let markets=units.each_ref().map(|u|econ.markets()[u].id.clone());
        let amounts=[t.fuel()-r.delivered,r.burn()+r.delivered];
        if econ.local[&centers[0]].receipts_due>MAX_AMOUNT-t.oil
            || econ.construction_input_quote(&units[0],&centers[0],OIL,amounts[0]).ok()!=Some(t.oil)
            || econ.consignment_bunker_quote(&units[1],&centers[1],OIL,amounts[1],&units[0],&centers[0],OIL,amounts[0],t.oil)!=Some(r.price)
            || rows.iter().any(|(id,to,..)|self.ledger.payment(id).is_some() || self.ledger.retired_order(id)
                || self.ledger.room_for_receipt(to).unwrap_or(MAX_AMOUNT)<rows.iter().filter(|x|x.1==*to).map(|x|x.2).sum::<i64>())
            {return Ok(false);}
        if let Err(e)=self.review_budget_bill(&owner,Bill::Army(2)) {
            if is_veto(&e){return Ok(false);}
            return Err(e);
        }
        let payer=self.ledger.treasury_account(&owner)?;
        let legs=rows.iter().map(|(id,to,n,kind,reference)|PaymentLeg{id,from:&payer,to,amount:*n,kind,reference}).collect::<Vec<_>>();
        let minute=self.clock.snapshot().total_minutes;
        self.ledger.with_market_seller(&markets[0],|ledger|ledger.with_market_seller(&markets[1],|ledger|
            ledger.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new())))?;
        for i in 0..2 {
            self.macro_economy.withdraw_paid_bunker(&units[i],&centers[i],OIL,amounts[i],rows[i].2);
        }
        Ok(true)
    }

    pub(super) fn valid_fuel_relays(&self)->bool {
        let b=&self.armies.motors;
        let mut used=BTreeSet::new();
        for t in b.towing.signed.values().chain(b.towing.trips.values()) {
            if !used.insert((&t.slot,t.day)){return false;}
            let Some(r)=&t.relay else{continue};
            let Some(v)=b.fleet.get(&r.slot) else{return false};
            let Some(l)=self.towing_site(t) else{return false};
            let other=&v.purchase.load;
            if !used.insert((&r.slot,t.day)) || other.owner!=l.owner || other.center==l.center
                || !self.technology_known_by(&l.owner,MOBILE,t.day-1)
                || self.place_coordinates(&other.station).is_none_or(|p|ground_distance_metres(p,t.to).ceil() as i64!=r.metres)
                || t.day<=i64::from(v.purchase.day) || v.trips().any(|o|i64::from(o.day)==t.day)
                || t.day>self.clock.current_day() && (b.held.contains_key(&r.slot)
                    || b.engineers.ordered(&r.slot) || b.rescue.occupied(&r.slot,t.day)) {return false;}
        }
        true
    }
}
