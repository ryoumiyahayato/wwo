use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap::finance::corridor_works) fn settle_roads(&mut self,day:i64,minute:i64,
        local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        self.finance.roads.orders.retain(|_,o|day-o.issued<=28);
        let mut busy=self.repair_damaged_bridges(day,minute,local)?;
        let mut selected=BTreeMap::new();
        // A government services one crew at a time. Reopening a signed
        // contract takes precedence over surveying another alignment.
        for site in self.road_sites().values() {
            let Some(gov)=self.road_owner(site) else{continue};
            if busy.contains(gov) {continue;}
            let direct=self.player_directs(gov);
            let order=self.finance.roads.orders.get(&site.source);
            // A former signatory's remaining permit cannot be taken over
            // by another government or by an autonomous cabinet.
            if order.is_some_and(|o|o.owner!=gov || !direct) {continue;}
            if direct && order.is_none_or(|o|o.owner!=gov || o.issued>=day) {continue;}
            let active=self.finance.roads.last(&site.source).is_some_and(|w|!w.finished(site));
            if !direct && !active && day%28!=0 {continue;}
            if !self.public_works_authorized(gov,direct.then_some(self.player.as_str()))
                || !direct && self.fiscal_standing(gov).is_none_or(|s|s.under_pressure) {continue;}
            for at in 0..2 {
                if direct && order.is_none_or(|o|o.at!=at) {continue;}
                let d=site.districts[at];
                let Some(center)=self.administrative_market_book().and_then(|b|b.districts.get(&d)).map(|v|&v.0) else{continue};
                let Some(input)=local.get_mut(center) else{continue};
                if !(input.classes[0]*input.people>=1.) || !input.hours.is_finite() {continue;}
                let Some(hours)=input.resources.district_budget(d).filter(|v|v.is_finite()) else{continue};
                let free=input.hours.min(*hours).min((input.classes[0]*input.people).floor()*8.).floor() as u32;
                if free<8 {continue;}
                let Some(mut q)=self.road_bid(site,gov,at,day,free) else{continue};
                if direct {
                    let Some(o)=order.filter(|o|o.grade==q.work.grade && q.total<=o.limit) else{continue};
                    q.shift.authorization=Some((o.issued,o.limit));
                }
                let relief=if active || direct {0} else {self.road_relief_priority(gov,center,d,day,q.shift.hours,q.shift.rate)};
                let rank=(active,relief,q.work.grade,std::cmp::Reverse(site.metres),std::cmp::Reverse(q.total));
                if selected.get(gov).is_none_or(|(best,_)|rank>*best) {selected.insert(gov.to_owned(),(rank,q));}
            }
        }
        busy.extend(selected.keys().cloned());
        for (_,(_,q)) in selected {
            let site=self.road_sites()[&q.source].clone();
            if self.road_owner(&site)!=Some(&q.work.owner) {continue;}
            self.pay_road_shift(&site,q,minute,local)?;
        }
        self.settle_bridges(day,minute,local,&busy)?;
        self.settle_road_maintenance(day,minute,local)?;
        Ok(())
    }
    fn pay_road_shift(&mut self,site:&Site,q:Bid,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let w=&q.work;
        let day=q.shift.day;
        let source=&site.source;
        let d=site.districts[w.at];
        let first=w.hours==0;
        let final_shift=w.hours+q.shift.hours==required(site,w.grade);
        let bridge=if final_shift && w.grade==1 && site.span_mm.is_some() {
            let Some(limit)=self.bridge_for_road(site,&w.owner,day-1) else{return Ok(())};
            Some(limit)
        }else{None};
        let Some(input)=local.get_mut(&w.center) else{return Ok(())};
        let Some(budget)=input.resources.district_budget(d) else{return Ok(())};
        let time=f64::from(q.shift.hours);
        if input.hours<time || *budget<time || day*DAY!=minute {return Ok(());}
        let id=invoice(source,w.grade,day);
        let batch=w.batch(source,&q.shift);
        if self.ledger.has_payment_batch(&batch) || self.ledger.retired_order(&batch) {return Ok(());}
        let wage=q.shift.rate*i64::from(q.shift.hours);
        let goods=q.total-wage;
        let payer=self.ledger.treasury_account(&w.owner)?;
        let Ok(worker)=self.ledger.opening_class_account(&w.center,0) else{return Ok(())};
        let seller=Ledger::market_account_id(&w.market);
        if self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods
            || self.macro_economy.local[&w.center].receipts_due>MAX_AMOUNT-goods {return Ok(());}
        let lots=quantities(w.grade,q.shift.hours,final_shift);
        let pay=format!("{id}:wage");
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&w.unit,&w.center,&lots,|prices|{
            if prices!=q.shift.paid.as_slice() {return Err(invalid("道路工料价格变化"));}
            let ids=GOODS.map(|g|format!("{id}:{g}"));
            let mut legs=vec![PaymentLeg{id:&pay,from:&payer,to:&worker,amount:wage,kind:"wage",reference:source}];
            for ((g,key),&amount) in GOODS.into_iter().zip(&ids).zip(prices) {
                legs.push(PaymentLeg{id:key,from:&payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&w.market,|l|l.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
        })?;
        input.hours-=time;
        *budget-=time;
        if first && q.shift.authorization.is_none() {
            self.record_road_relief(&w.owner,source,&w.center,d,day,q.shift.hours,q.shift.rate,&pay);
        }
        let rows=self.finance.roads.contracts.entry(source.clone()).or_default();
        if first {rows.push(q.work);}
        let paid=rows.last_mut().unwrap();
        paid.hours+=q.shift.hours;
        paid.shifts.push(q.shift);
        let owner=paid.owner.clone();
        if final_shift {
            if let Some(limit)=bridge {
                self.transport.open_bridge_road(source,&site.ends[0],&site.ends[1],site.metres,paid.grade,&receipt(source,paid.grade),day,
                    &bridges::id(source),limit)?;
            } else {
                self.transport.open_paid_road(source,&site.ends[0],&site.ends[1],site.metres,paid.grade,&receipt(source,paid.grade),day)?;
            }
            self.finance.roads.orders.remove(source);
            self.refresh_administrative_markets();
        }
        self.observe_road(&owner,source,day,false);
        Ok(())
    }
}
