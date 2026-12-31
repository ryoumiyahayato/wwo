// A packed launcher is assigned to one forward post. The frame stays
// with that post for subsequent deliveries. A move ends that assignment.
use super::*;
pub(super) const ROCKETS:&str="rocket_artillery";

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Issue {
    pub(super) frame:Option<String>,
    pub(super) spent:Option<i64>,
    steel:i64, mechanism:i64, ammunition:i64,
}
impl Issue {
    pub(super) fn assembly(&self)->i64 {if self.frame.is_none() {16}else{4}}
    fn steel_kg(&self)->i64 {if self.frame.is_none() {350}else{50}}
    fn lots(&self,t:&Ticket)->Vec<(&'static str,i64,i64)> {
        let mut lots=vec![("kerosene",t.fuel(),t.oil),("steel",self.steel_kg(),self.steel),
            ("ammunition",20,self.ammunition)];
        if self.frame.is_none(){lots.push(("machinery",20,self.mechanism));}
        lots
    }
    pub(super) fn extra(&self,t:&Ticket)->Option<i64> {
        if !t.defense || t.sets!=1 || t.riders>0 || self.ammunition<=0 || self.steel<=0
            || self.frame.as_ref().is_some_and(String::is_empty)
            || (if self.frame.is_some() {self.mechanism!=0} else {self.mechanism<=0}) {return None;}
        self.assembly().checked_mul(t.rate)?.checked_add(self.steel)?
            .checked_add(self.mechanism)?.checked_add(self.ammunition)
    }
    pub(super) fn key(&self)->String {
        format!(":rocket:{}:{}:{}:{}",self.frame.as_deref().unwrap_or("new"),self.steel,self.mechanism,self.ammunition)
    }
    pub(super) fn payload(&self,w:&InitialWorld,t:&Ticket)->bool {
        // One specialist and six infantry, including personal equipment.
        let mut grams=7*120_000i64;
        for (g,n,_) in self.lots(t) {
            let Some(m)=w.macro_economy.truck_payload_grams(g,n) else{return false};
            let Some(next)=grams.checked_add(m) else{return false};
            grams=next;
        }
        grams<=2_000_000
    }
    pub(super) fn disputed(&self,w:&InitialWorld,t:&Ticket)->bool {
        self.lots(t).iter().any(|(g,_,_)|w.ledger.disputed(&format!("{}:{g}",t.batch())))
            || w.ledger.disputed(&format!("{}:crew",t.batch()))
    }
}

impl InitialWorld {
    pub(super) fn rocket_invoices(&self,t:&Ticket,l:&Load)->Option<Vec<(String,String,i64,&'static str,String)>> {
        let r=t.rockets.as_ref()?;
        let node=self.macro_economy.local.get(&l.center)?;
        let seller=Ledger::market_account_id(&self.macro_economy.markets().get(&node.unit)?.id);
        let worker=self.ledger.opening_class_account(&l.center,0).ok()?;
        let key=t.batch();
        let mut rows=vec![(format!("{key}:crew"),worker,t.rate*(r.assembly()+t.hours()),"wage",t.key())];
        for (g,_,p) in r.lots(t) {
            rows.push((format!("{key}:{g}"),seller.clone(),p,"goods",g.into()));
        }
        Some(rows)
    }

    pub(super) fn rocket_paid(&self,t:&Ticket,l:&Load)->bool {
        let payer=format!("account:treasury:{}",l.owner);
        self.rocket_invoices(t,l).is_some_and(|rows|rows.iter().all(|(id,to,n,kind,reference)|
            self.ledger.payment_minute(id).is_some_and(|m|m/MINUTES_PER_DAY==t.day)
            && self.ledger.has_payment(id,&payer,to,*n,kind,reference)))
    }

    pub(super) fn pay_rocket(&mut self,t:&Ticket)->io::Result<bool> {
        let Some(l)=self.towing_site(t) else{return Ok(false)};
        let owner=l.owner.clone();
        let center=l.center.clone();
        let Some(rows)=self.rocket_invoices(t,l) else{return Ok(false)};
        let r=t.rockets.as_ref().unwrap();
        let node=&self.macro_economy.local[&center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let wage=rows[0].2;
        let goods=t.total().unwrap()-wage;
        if rows.iter().any(|(k,..)|self.ledger.payment(k).is_some() || self.ledger.retired_order(k))
            || self.ledger.room_for_receipt(&rows[0].1).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&rows[1].1).unwrap_or(MAX_AMOUNT)<goods
            || node.receipts_due>MAX_AMOUNT-goods {return Ok(false);}
        if let Err(e)=self.review_budget_bill(&owner,Bill::Army(7)) {
            if is_veto(&e) {return Ok(false);}
            return Err(e);
        }
        let lots=r.lots(t);
        let inputs=lots.iter().map(|&(g,n,_)|(g,n)).collect::<Vec<_>>();
        let payer=self.ledger.treasury_account(&owner)?;
        let legs=rows.iter().map(|(k,to,n,kind,reference)|PaymentLeg{
            id:k,from:&payer,to,amount:*n,kind,reference
        }).collect::<Vec<_>>();
        let minute=self.clock.snapshot().total_minutes;
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&center,&inputs,|prices|{
            if !prices.iter().copied().eq(lots.iter().map(|x|x.2)) {return Err(invalid("火箭炮发运物料报价已变"));}
            ledger.with_market_seller(&market,|b|b.batch_payment(&t.batch(),&legs,minute,&BTreeMap::new()))
        })?;
        Ok(true)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn rocket_study_site(&self,owner:&str)->bool {
        if self.active_opponent(owner).is_none() {return false;}
        let day=self.clock.current_day()+1;
        self.armies.motors.fleet.iter().any(|(slot,v)|{
            let l=&v.purchase.load;
            l.owner==owner && self.armies.units.iter().any(|(id,a)|a.government==owner
                && self.support_quote(slot,l,id,day,true,true).is_some())
        })
    }

    pub(super) fn kit_quote(&self,t:&Ticket,l:&Load)->Option<Issue> {
        let a=&self.armies.units[&t.id];
        let b=&self.armies.motors.towing;
        let mut issue=Issue{frame:None,spent:None,steel:0,mechanism:0,ammunition:0};
        if let Some(key)=&a.condition.launcher {
            let prior=b.trips.get(key)?;
            let batch=prior.rockets.as_ref()?;
            if batch.spent.is_none_or(|d|d+2>t.day) || prior.from!=t.from || prior.to!=t.to || prior.goal!=t.goal
                || batch.disputed(self,prior) || prior.day+2>t.day {return None;}
            let base=batch.frame.as_ref().unwrap_or(key);
            let first=b.trips.get(base)?;
            if first.rockets.as_ref()?.disputed(self,first) {return None;}
            issue.frame=Some(base.clone());
        }
        if b.trips.values().any(|old|old.rockets.is_some() && (old.id==t.id || old.slot==t.slot)
            && old.day+2>t.day) {return None;}
        let node=self.macro_economy.local.get(&l.center)?;
        let quote=|g,n|self.macro_economy.construction_input_quote(&node.unit,&l.center,g,n).ok();
        issue.steel=quote("steel",issue.steel_kg())?;
        if issue.frame.is_none(){issue.mechanism=quote("machinery",20)?;}
        issue.ammunition=quote("ammunition",20)?;
        issue.payload(self,t).then_some(issue)
    }

    pub(in crate::formal_bootstrap) fn launcher_ready(&self,id:&str)->bool {
        let Some(a)=self.armies.units.get(id) else{return false};
        let Some(k)=a.condition.launcher.as_ref() else{return false};
        let b=&self.armies.motors.towing;
        let Some(t)=b.trips.get(k) else{return false};
        let Some(r)=&t.rockets else{return false};
        t.id==id && t.from==a.point && t.goal==a.cell && a.destination.is_none() && a.gun_capacity()>0
            && r.spent.is_none() && !r.disputed(self,t) && !self.military_refuses_orders(id)
            && self.towing_site(t).is_some_and(|l|l.owner==a.government)
            && r.frame.as_ref().is_none_or(|f|b.trips.get(f).is_some_and(|p|
                p.rockets.as_ref().is_some_and(|frame|!frame.disputed(self,p))))
    }

    pub(in crate::formal_bootstrap) fn spend_rocket(&mut self,id:&str) {
        let Some(key)=self.armies.units.get(id).and_then(|a|a.condition.launcher.as_ref()) else{return};
        if let Some(r)=self.armies.motors.towing.trips.get_mut(key).and_then(|t|t.rockets.as_mut()) {
            r.spent.get_or_insert(self.clock.current_day());
        }
    }

    pub(super) fn valid_launchers(&self)->bool {
        let b=&self.armies.motors.towing;
        let mut recent=BTreeSet::new();
        let mut reloads=BTreeMap::<&str,Vec<&Ticket>>::new();
        for t in b.trips.values().chain(b.signed.values()) {
            let Some(r)=&t.rockets else{continue};
            let Some(l)=self.towing_site(t) else{return false};
            if t.day<=0 || t.day>self.clock.current_day()+1 || t.total().is_none() || !r.payload(self,t)
                || !self.technology_known_by(&l.owner,TOW,t.day-1)
                || r.spent.is_some_and(|d|d<t.day || d>self.clock.current_day())
                || r.frame.as_ref().is_some_and(|f|b.trips.get(f).is_none_or(|base|
                    base.rockets.as_ref().is_none_or(|x|x.frame.is_some() || x.spent.is_none_or(|d|d>t.day-2))
                    || base.id!=t.id || base.day+2>t.day || base.from!=t.from || base.to!=t.to || base.goal!=t.goal))
                || !(t.day..=t.day+1).all(|d|recent.insert((false,&t.slot,d)) && recent.insert((true,&t.id,d))) {return false;}
            if let Some(base)=&r.frame {reloads.entry(base.as_str()).or_default().push(t);}
        }
        for list in reloads.values_mut() {
            list.sort_by_key(|t|t.day);
            if list.windows(2).any(|pair|pair[0].rockets.as_ref().and_then(|r|r.spent)
                .is_none_or(|d|d>pair[1].day-2)) {return false;}
        }
        self.armies.units.iter().all(|(id,a)|a.condition.launcher.as_ref().is_none_or(|k|
            a.condition.anti_tank.is_none() && b.trips.get(k).is_some_and(|t|t.rockets.is_some()
                && t.id==*id && t.from==a.point && t.goal==a.cell && self.towing_site(t).is_some_and(|l|l.owner==a.government)
                && !b.trips.values().any(|n|n.id==*id && n.day>t.day && n.rockets.is_some()))))
    }
}
