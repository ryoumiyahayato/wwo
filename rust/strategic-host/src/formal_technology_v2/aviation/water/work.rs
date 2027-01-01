use super::*;
use super::super::civil::records::Posting;

impl Work{
    pub(super) fn total(&self)->i64{
        self.costs.iter().sum::<i64>()+hours(self.task.crew())*self.rates[0]+hours(self.task.ground())*self.rates[1]+self.rail.as_ref().map_or(0,|h|h.fare)
    }
    pub(super) fn ids(&self,r:&Route)->Vec<String>{
        let b=r.batch(self.day);
        let mut ids:Vec<_>=self.source.iter().cloned().collect();
        if self.rail.is_some(){ids.push(format!("{b}:rail"));}
        for i in 0..2{if self.rates[i]>0{ids.push(format!("{b}:pay:{i}"));}}
        ids.extend((0..self.costs.len()).map(|i|format!("{b}:{i}")));
        ids
    }
    pub(super) fn postings(&self,w:&InitialWorld,l:&Line)->io::Result<Vec<Posting>>{
        let r=&l.route;
        let mut out=Vec::new();
        let b=r.batch(self.day);
        let payer=format!("account:treasury:{}",r.owner);
        for (i,(center,_,_,crew)) in l.workplaces(self.task).into_iter().enumerate(){
            if crew[3]>0{out.push(Posting{id:format!("{b}:pay:{i}"),from:payer.clone(),
                to:w.ledger.opening_class_account(center,0)?,amount:hours(crew)*self.rates[i],kind:"wage",
                reference:if self.task==Send{format!("{}:{:?}",r.reference(self.task),l.feeder)}else{r.reference(self.task)}});}
        }
        let seller=Ledger::market_account_id(&r.from.market);
        for (i,((g,_),n)) in self.task.lots(w,r.km).into_iter().zip(&self.costs).enumerate(){
            out.push(Posting{id:format!("{b}:{i}"),from:payer.clone(),to:seller.clone(),amount:*n,kind:"goods",reference:g.into()});
        }
        if let Some(h)=&self.rail{out.push(Posting{id:format!("{b}:rail"),from:payer,to:TRANSPORT_ACCOUNT.into(),
            amount:h.fare,kind:"freight",reference:format!("transport:{}",h.id)});}
        Ok(out)
    }
}

impl InitialWorld{
    pub(super) fn water_quote(&self,l:&Line,t:JobDay,day:i64,live:bool)->Option<Work>{
        let r=&l.route;
        let m=&self.macro_economy;
        let mut rates=[0;2];
        if t==Unload && !l.delivered(day*DAY){return None;}
        let rail=if t==Send{Some(Haul::new(self.boat_train(l,day)?))}else{None};
        for (i,(center,pool,_,c)) in l.workplaces(t).into_iter().enumerate(){
            if c[3]>0{
                if !self.air_headcount(pool,day,c){return None;}
                let n=m.local.get(center)?;
                if m.markets()[&n.unit].id!=r.from.market{return None;}
                rates[i]=n.paid_sector_work(day*DAY)[1].0.filter(|v|(1..=1_000_000).contains(v))?;
            }
        }
        let center=if t==PierEast{&r.to.center}else{l.workplaces(t)[0].0};
        let node=m.local.get(center)?;
        let mut costs=Vec::new();
        let mut source=None;
        for (g,n) in t.lots(self,r.km){
            if self.org_registry.allocation.stopped(&r.owner,g){return None;}
            let cost=if g=="machinery"{
                let p=&self.enterprises.lines.get(&r.works)?.plant;
                if p.firm()!=r.works || p.recipe!="machine_works" || self.credit_center(p).ok()?.as_str()!=center
                    || self.civilian_engine_committed(&r.works) || self.org_registry.allocation.stopped(&p.organization(),"machinery")
                    || self.maintenance_principal(p)!=Some((p.organization(),r.works.clone()))
                    || self.org_registry.allocation.stopped(&p.organization(),"production"){return None;}
                if live{
                    let id=self.truck_shift(p,day as u32)?;
                    if self.ledger.disputed(&id) || m.spare_output(center)<n
                        || p.outputs.get(g)?.checked_mul(*self.enterprises.industry_daily_batches.get(&r.works)?)?<n{return None;}
                    source=Some(id);
                }
                m.factory_service_budget_quote(center,&[(g,n)])?
            }else{m.construction_input_quote(&node.unit,center,g,n).ok()?};
            if !(1..=MAX_AMOUNT/16).contains(&cost){return None;}
            costs.push(cost);
        }
        Some(Work{task:t,day,rates,costs,source,rail,permit:l.permit.clone(),
            release:l.release.clone().filter(|_|t.engine()),stage:t.flight().then_some(Stage::Ready)})
    }
    pub(super) fn water_right(&self,l:&Line,q:&Work)->bool{
        let r=&l.route;
        let o=&r.owner;
        let acct=format!("account:treasury:{o}");
        let cash=self.discretionary_cash(o).saturating_sub(i64::try_from(self.wages.unpaid_for(&acct)).unwrap_or(i64::MAX));
        let cost=q.total();
        if self.military_pay_overdue(o) || cost<=0 || cost>cash || self.ledger.opening_cash_available(&acct).unwrap_or(0)<cost
            || !self.technology_known_by(o,BOAT,q.day-1) || self.org_registry.allocation.stopped(o,"machinery")
            || !self.pier_live(r) || !l.clear(&self.ledger){return false;}
        if q.task.engine(){
            let maker=self.enterprises.lines[&r.works].plant.organization();
            if (self.player_directs(&maker) || q.release.is_some()) && q.release.as_ref().is_none_or(|s|
                s.signer!=self.player || !self.player_directs(&maker) || !(1..=TERM).contains(&(q.day-s.day))
                || !self.org_can_borrow_or_transfer_asset(&maker,&s.signer) || s.limit!=100){return false;}
        }
        if let Some(p)=&q.permit{
            let left=l.log.iter().rev().take_while(|v|v.day>p.day).fold(p.limit,|n,v|n.saturating_sub(v.total()));
            p.signer==self.player && self.player_directs(o) && (1..=TERM).contains(&(q.day-p.day))
                && self.public_works_authorized(o,Some(&p.signer)) && cost<=left
        }else{!self.player_directs(o) && self.public_works_authorized(o,None)
            && self.fiscal_standing(o).is_some_and(|s|!s.under_pressure) && cost<=cash/TERM}
    }
    pub(in crate::formal_bootstrap) fn water_study(&self,o:&str)->bool{
        let day=self.clock.current_day();
        self.technology_v2.air.water.lines.values().any(|l|l.route.owner==o && l.log.is_empty() &&
            l.requested(self,day) && self.pier_live(&l.route) &&
            self.technology_v2.air.fields.values().any(|f|f.site.owner==o && f.flew() && f.clear(&self.ledger))
            && [SurveyBoth,if l.feeder.is_some(){Send}else{BuildHull(1)},Passenger].into_iter().all(|t|self.water_quote(l,t,day+1,false).is_some())
            && (l.feeder.is_none() || self.water_quote(l,Fit,day+1,false).is_some()))
    }
    pub(in crate::formal_bootstrap) fn reserve_boats(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        let mut held=Vec::new();
        let mut taken=BTreeSet::new();
        for (k,l) in &self.technology_v2.air.water.lines{
            let t=l.next();
            let r=&l.route;
            if !l.open(day) || t.flight() && !self.boat_weather(r,day) || !l.demand(self,day)
                || l.log.is_empty() && !self.water_study(&r.owner){continue;}
            let Some(q)=self.water_quote(l,t,day,false) else{continue};
            if !self.water_right(l,&q) || t==Passenger && l.tickets.last().is_none_or(|s|s.fare<q.total()){continue;}
            if !l.workplaces(t).into_iter().all(|(center,pool,d,c)|{
                if c[3]==0{return true;}
                let h=hours(c) as f64;
                if taken.contains(pool) || self.yard_shifts().chain(self.phone_shifts()).chain(self.radio_shifts())
                    .chain(self.flight_shifts()).any(|a|a==pool) || self.military_pool_booked(pool){return false;}
                local.get_mut(center).is_some_and(|i|!i.resources.combine_drivers.contains(pool) &&
                    i.people*i.classes[0]>=(c[0]+c[1]+c[2]) as f64 && i.hours.is_finite() && i.hours>=h
                    && i.resources.district_budget(d).is_some_and(|n|n.is_finite() && *n>=h))
            }){continue;}
            for (pool,_) in l.crews(t){taken.insert(pool.clone());}
            l.apply_hours(t,local,-1.);
            held.push((k.clone(),t));
        }
        self.technology_v2.air.water.held=held;
    }
    pub(in crate::formal_bootstrap) fn settle_boats(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,used:&mut BTreeSet<String>)->io::Result<()>{
        for (key,t) in std::mem::take(&mut self.technology_v2.air.water.held){
            if (!t.engine() || !used.contains(&key)) && self.pay_boat(&key,t,day)?{
                if t.engine(){used.insert(key);}
            }else{self.technology_v2.air.water.lines[&key].apply_hours(t,local,1.);}
        }
        self.expire_boats(day)
    }
    fn pay_boat(&mut self,key:&str,t:JobDay,day:i64)->io::Result<bool>{
        let l=&self.technology_v2.air.water.lines[key];
        let r=&l.route;
        let Some(mut q)=self.water_quote(l,t,day,true) else{return Ok(false)};
        if !l.demand(self,day) || !self.water_right(l,&q) || t==Passenger && l.tickets.last().is_none_or(|z|z.fare<q.total()){
            return Ok(false);
        }
        let b=r.batch(day);
        let counter=if t==PierEast{&r.to.center}else{l.workplaces(t)[0].0};
        let row=&self.macro_economy.local[counter];
        let unit=row.unit.clone();
        if self.ledger.has_payment_batch(&b) || self.ledger.retired_order(&b)
            || row.receipts_due>MAX_AMOUNT-q.total(){return Ok(false);}
        let mut postings=q.postings(self,l)?;
        let seller=Ledger::market_account_id(&r.from.market);
        let mut incoming=BTreeMap::new();
        for p in &postings{
            let n=incoming.entry(&p.to).or_insert(0_i64);
            *n=n.saturating_add(p.amount);
            if self.ledger.room_for_receipt(&p.to).unwrap_or(if p.to==seller{MAX_AMOUNT}else{0})<*n{return Ok(false);}
        }
        let lots=t.lots(self,r.km);
        let stock=lots.iter().copied().filter(|p|p.0!="machinery").collect::<Vec<_>>();
        let pending=if let Some(h)=&mut q.rail{
            let Some(plan)=self.boat_train(l,day) else{return Ok(false)};
            if self.transport.migration_clock()!=day*DAY{return Ok(false);}
            let Ok(p)=self.transport.prepare_trade(plan) else{return Ok(false)};
            h.id=p.id();
            postings.last_mut().unwrap().reference=format!("transport:{}",h.id);
            Some(p)
        }else{None};
        let legs=postings.iter().map(Posting::leg).collect::<Vec<_>>();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,counter,&stock,|invoice|{
            if !invoice.iter().copied().eq(lots.iter().zip(&q.costs).filter(|(p,_)|p.0!="machinery").map(|(_,n)|*n)){
                return Err(invalid("水上客运工料已变"));
            }
            ledger.with_market_seller(&r.from.market,|l|l.batch_payment(&b,&legs,day*DAY,&BTreeMap::new()))
        })?;
        if let Some(p)=pending{p.commit();}
        for ((g,n),cost) in lots.into_iter().zip(&q.costs){
            if g=="machinery"{
                self.macro_economy.seal_spares(counter,&r.works,n);
                self.macro_economy.deliver_spares(counter,n,*cost);
            }
        }
        let line=self.technology_v2.air.water.lines.get_mut(key).unwrap();
        line.log.push(q);
        if t.engine(){line.release=None;}
        Ok(true)
    }
}
impl Line{
    fn apply_hours(&self,t:JobDay,local:&mut BTreeMap<String,LocalInputs>,sign:f64){
        for (center,_,d,c) in self.workplaces(t){
            if c[3]==0{continue;}
            let i=local.get_mut(center).unwrap();
            let h=sign*hours(c) as f64;
            *i.resources.district_budget(d).unwrap()+=h;
            i.hours+=h;
        }
    }
}
impl InitialWorld{
    fn licence_rows(&self,o:&str)->Vec<(String,String,String,bool,Option<Licence>)>{
        let mut rows=Vec::new();
        if !self.player_directs(o){return rows;}
        let day=self.clock.current_day();
        for (k,l) in &self.technology_v2.air.water.lines{
            let r=&l.route;
            let maker=self.enterprises.lines.get(k).is_some_and(|t|t.plant.organization()==o);
            if o!=r.owner && !maker{continue;}
            let name=format!("{} → {} · {}公里",r.from.station,r.to.station,r.km);
            let signed=if maker{l.release.is_some()}else{l.permit.is_some()};
            if signed{
                rows.push((format!("float:stop:{k}"),format!("撤销后续水上客运签单 · {name}"),k.clone(),maker,None));
            }
            let t=l.next();
            if !self.technology_known_by(&r.owner,BOAT,day) || !self.pier_live(r) || !l.clear(&self.ledger){continue;}
            let (limit,label)=if maker{
                if !t.engine() || !self.org_can_borrow_or_transfer_asset(o,&self.player){continue;}
                (100,format!("向飞行艇装配厂交付本厂100千分组机械 · 28日内一班 · {name}"))
            }else{
                if !self.public_works_authorized(o,Some(&self.player)){continue;}
                let Some(q)=self.water_quote(l,t,day+1,false) else{continue};
                let cap=q.total().saturating_mul(if t==Passenger{5}else{28}).min(MAX_AMOUNT);
                let task=match t{SurveyBoth=>"两岸测量",PierWest|PierEast=>"码头及装配间",Conversion|Check=>"水机机修四级实训",
                    BuildHull(_)|Fit=>"造艇",Test=>"试航",Overhaul=>"检修",Passenger=>"客运",Send=>"原厂装车及铁路托运350千克机件",Unload=>"卸车入场"};
                (cap,format!("水上客运 · {name} · 下一班{task}估{}分 · 28日工料及往返油费总限{cap}分",q.total()))
            };
            rows.push((format!("float:sign:{limit}:{k}"),label,k.clone(),maker,Some(Licence{signer:self.player.clone(),day,limit})));
        }
        rows
    }
    pub(in super::super) fn boat_licences(&self,o:&str)->Vec<(String,String)>{
        self.licence_rows(o).into_iter().map(|(k,l,..)|(k,l)).collect()
    }
    pub(in super::super) fn sign_boat(&mut self,o:&str,key:&str)->io::Result<()>{
        let (_,_,k,maker,permit)=self.licence_rows(o).into_iter().find(|(id,..)|id==key)
            .ok_or_else(||invalid("水上客运授权或报价已变"))?;
        let l=self.technology_v2.air.water.lines.get_mut(&k).unwrap();
        if maker{l.release=permit;}else{l.permit=permit;}
        Ok(())
    }
}
