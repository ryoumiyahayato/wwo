use super::*;

impl Shift{
    pub(super) fn total(&self)->i64{
        self.costs.iter().fold(self.rate.saturating_mul(self.task.hours()),|v,c|v.saturating_add(*c))
            .saturating_add(self.oil.as_ref().map_or(0,|o|o.2))
    }
}
impl Location{
    pub(super) fn batch(&self,day:i64)->String{format!("air:{}:{}:{day}",self.owner,self.works)}
    pub(super) fn reference(&self,t:Task)->String{
        format!("{}:{}:{}:{}:{}:{t:?}:{}:{}:{}:{}",self.works,self.center,self.pool,self.d.index(),self.petrol,
            self.strip[0][0],self.strip[0][1],self.strip[1][0],self.strip[1][1])
    }
}
impl Field{
    pub(super) fn clear(&self,l:&Ledger)->bool{
        self.log.iter().all(|v|{
            let b=self.site.batch(v.day);
            !l.disputed(&b) && !l.disputed(&format!("{b}:pay")) && !l.disputed(&format!("{b}:oil"))
                && v.source.as_ref().is_none_or(|id|!l.disputed(id))
                && (0..v.costs.len()).all(|i|!l.disputed(&format!("{b}:{i}")))
        })
    }
}

impl InitialWorld{
    pub(super) fn air_quote(&self,s:&Location,t:Task,day:i64,live:bool)->Option<Shift>{
        let m=&self.macro_economy;
        let row=m.local.get(&s.center)?;
        let rate=row.paid_sector_work(day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
        let mut costs=Vec::new();
        let mut source=None;
        for (g,q) in t.lots(self,s.petrol){
            if self.org_registry.allocation.stopped(&s.owner,g){return None;}
            let cost=if g=="machinery"{
                if live{
                    let p=&self.enterprises.lines.get(&s.works)?.plant;
                    let id=self.truck_shift(p,day as u32)?;
                    if self.ledger.disputed(&id) || m.spare_output(&s.center)<q
                        || p.outputs.get(g)?.checked_mul(*self.enterprises.industry_daily_batches.get(&s.works)?)?<q{return None;}
                    source=Some(id);
                }
                m.factory_service_budget_quote(&s.center,&[(g,q)])?
            }else{m.construction_input_quote(&row.unit,&s.center,g,q).ok()?};
            if !(1..=MAX_AMOUNT/16).contains(&cost){return None;}
            costs.push(cost);
        }
        let oil=if s.petrol && t.fuel()>0{
            let (a,price)=self.petrol_quote(&s.center,t.fuel())?;
            if !(1..=MAX_AMOUNT/16).contains(&price){return None;}
            let r=self.petrol_reference(&a,t.fuel())?;
            Some((a,r,price))
        }else{None};
        let a=&self.technology_v2.air;
        Some(Shift{day,task:t,rate,costs,source,oil,flight:s.sortie(day,t),
            permit:a.signed.get(&s.owner).cloned(),supply:a.suppliers.get(&s.works).filter(|_|t.engine()).cloned()})
    }

    pub(in crate::formal_bootstrap) fn reserve_flights(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let a=&mut self.technology_v2.air;
        a.reserved.clear();
        a.signed.retain(|_,p|day-p.day<=TERM);
        a.suppliers.retain(|_,p|day-p.day<=TERM);
        if crate::calendar::date_at_day(day-1).0<1903{return Ok(());}
        let mut sites=a.signed.values().map(|p|(p.site.works.clone(),p.site.petrol)).collect::<Vec<_>>();
        sites.extend(a.fields.values().filter(|f|!a.signed.contains_key(&f.site.owner) && f.next(day).is_some())
            .map(|f|(f.site.works.clone(),f.site.petrol)));
        if day%TERM==0{
            let active=a.fields.values().map(|f|&f.site.owner).collect::<BTreeSet<_>>();
            for (key,line) in &self.enterprises.lines{
                let p=&line.plant;
                if p.recipe!="machine_works"{continue;}
                let Some(gov)=self.jurisdiction_controller(p.district_id) else{continue};
                if self.player_directs(gov) || active.iter().any(|o|o.as_str()==gov){continue;}
                sites.push((key.clone(),false));
            }
        }
        let mut selected:Vec<(Location,Task)>=Vec::new();
        for (key,petrol) in sites{
            let Some(s)=self.air_location(&key,day,petrol)? else{continue};
            if selected.iter().any(|(u,_)|u.owner==s.owner || u.center==s.center || u.d==s.d ||
                crate::resource_geography::agriculture::CellId::at(site::point(u.strip[0]))==
                crate::resource_geography::agriculture::CellId::at(site::point(s.strip[0])))
                || self.yard_shifts().chain(self.phone_shifts()).any(|p|p==&s.pool){continue;}
            let Some(t)=self.air_task(&s,day) else{continue};
            let Some(q)=self.air_quote(&s,t,day,false) else{continue};
            if !self.air_authorized(&s,t,day,q.total()){continue;}
            let Some(i)=local.get_mut(&s.center) else{continue};
            let [a,b,c,_]=t.crew();
            let h=t.hours() as f64;
            if i.resources.combine_drivers.contains(&s.pool) || !(i.people*i.classes[0]>=(a+b+c) as f64)
                || !i.hours.is_finite() || i.hours<h{continue;}
            let Some(hours)=i.resources.district_budget(s.d).filter(|r|r.is_finite() && **r>=h) else{continue};
            *hours-=h;
            i.hours-=h;
            selected.push((s,t));
        }
        self.technology_v2.air.reserved=selected;
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_flights(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>,used:&mut BTreeSet<String>)->io::Result<()>{
        for (s,t) in std::mem::take(&mut self.technology_v2.air.reserved){
            if (!t.engine() || !used.contains(&s.works)) && self.air_task(&s,day)==Some(t)
                && self.pay_flight(&s,t,day)?{
                if t.engine(){used.insert(s.works);}
            }else{
                let i=local.get_mut(&s.center).ok_or_else(||invalid("飞行场工班市场缺失"))?;
                *i.resources.district_budget(s.d).ok_or_else(||invalid("飞行场工班辖区缺失"))?+=t.hours() as f64;
                i.hours+=t.hours() as f64;
            }
        }
        Ok(())
    }

    fn pay_flight(&mut self,s:&Location,t:Task,day:i64)->io::Result<bool>{
        let Some(q)=self.air_quote(s,t,day,true) else{return Ok(false)};
        if !self.air_authorized(s,t,day,q.total()){return Ok(false);}
        let payer=self.ledger.treasury_account(&s.owner)?;
        let Ok(worker)=self.ledger.opening_class_account(&s.center,0) else{return Ok(false)};
        let seller=Ledger::market_account_id(&s.market);
        let node=&self.macro_economy.local[&s.center];
        let unit=node.unit.clone();
        let b=s.batch(day);
        let wage=t.hours()*q.rate;
        let gross=q.costs.iter().sum::<i64>();
        if self.ledger.has_payment_batch(&b) || self.ledger.retired_order(&b)
            || node.receipts_due>MAX_AMOUNT-gross || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<gross{return Ok(false);}
        let lots=t.lots(self,s.petrol);
        let stock=lots.iter().copied().filter(|p|p.0!="machinery").collect::<Vec<_>>();
        let pay=format!("{b}:pay");
        let oil=format!("{b}:oil");
        let reference=s.reference(t);
        let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:&reference}];
        let ids=(0..lots.len()).map(|i|format!("{b}:{i}")).collect::<Vec<_>>();
        for (i,(g,_)) in lots.iter().enumerate(){
            legs.push(PaymentLeg{id:&ids[i],from:&payer,to:&seller,amount:q.costs[i],kind:"goods",reference:g});
        }
        if let Some((account,r,amount))=&q.oil{
            legs.push(PaymentLeg{id:&oil,from:&payer,to:account,amount:*amount,kind:"goods",reference:r});
        }
        if t.group()>=3{
            if let Err(e)=self.review_budget_bill(&s.owner,Bill::Army((t.hours() as u64).div_ceil(8))){
                return if is_veto(&e){Ok(false)}else{Err(e)};
            }
        }
        let l=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&s.center,&stock,|invoice|{
            if !invoice.iter().copied().eq(lots.iter().zip(&q.costs).filter(|(p,_)|p.0!="machinery").map(|(_,v)|*v)){
                return Err(invalid("飞行场工料价格已变"));
            }
            l.with_market_seller(&s.market,|l|l.batch_payment(&b,&legs,day*DAY,&BTreeMap::new()))
        })?;
        if let Some((a,_,_))=&q.oil{self.collect_petrol(&s.center,t.fuel(),a,&oil);}
        for (i,(g,n)) in lots.into_iter().enumerate(){
            if g=="machinery"{
                self.macro_economy.seal_spares(&s.center,n);
                self.macro_economy.deliver_spares(&s.center,n,q.costs[i]);
            }
        }
        let a=&mut self.technology_v2.air;
        let f=a.fields.entry(s.works.clone()).or_insert_with(||Field{site:s.clone(),log:Vec::new()});
        f.log.push(q);
        if t.engine(){a.suppliers.remove(&s.works);}
        if f.next(day+1).is_none_or(|v|v.group()!=t.group()){a.signed.remove(&s.owner);}
        Ok(true)
    }
}
