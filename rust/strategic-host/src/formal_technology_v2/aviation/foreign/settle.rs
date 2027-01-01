use super::*;
use super::super::civil::records::Posting;

impl Exchange {
    pub(super) fn postings(&self,w:&InitialWorld)->io::Result<Vec<Posting>>{
        let m=&self.terms;
        let b=self.batch();
        let mut out=Vec::new();
        for (i,s) in m.sites.iter().enumerate(){
            let payer=format!("account:treasury:{}",s.owner);
            let sign=m.signed[i].as_ref().ok_or_else(||invalid("跨境邮局未签署"))?;
            out.push(Posting{id:format!("{b}:pay:{i}"),from:payer.clone(),to:w.ledger.opening_class_account(&s.center,0)?,
                amount:self.labor(i),kind:"wage",reference:format!("{}:{}:{}:{}:{:?}:{}:{}",m.key(),s.reference(m.task()),
                    sign.day,sign.cap,sign.signer,m.rates[i],self.wages[i])});
            let a=&m.bags[i];
            out.push(Posting{id:format!("{b}:post:{i}"),from:a.payer.clone(),to:payer,amount:a.fee,
                kind:"transport_fare",reference:a.reference()});
            out.push(Posting{id:format!("{b}:copy:{i}"),from:a.payer.clone(),to:a.publisher.clone(),amount:a.price,
                kind:"asset_trade",reference:format!("organization_transfer:{}",a.reader_org)});
        }
        let s=&m.sites[0];
        let payer=format!("account:treasury:{}",s.owner);
        let market=Ledger::market_account_id(&s.market);
        for (i,((g,_),amount)) in m.task().lots(w,s.petrol).into_iter().zip(&self.costs).enumerate(){
            out.push(Posting{id:format!("{b}:{i}"),from:payer.clone(),to:market.clone(),amount:*amount,kind:"goods",reference:g.into()});
        }
        if let Some((account,r,n))=&self.oil{
            out.push(Posting{id:format!("{b}:oil"),from:payer,to:account.clone(),amount:*n,kind:"goods",reference:r.clone()});
        }
        Ok(out)
    }
    fn labor_hours(&self,i:usize)->f64{(self.labor(i)/self.wages[i]) as f64}
    fn reserve_hours(&self,local:&mut BTreeMap<String,LocalInputs>,direction:f64){
        for (i,s) in self.terms.sites.iter().enumerate(){
            let t=local.get_mut(&s.center).unwrap();
            let h=direction*self.labor_hours(i);
            *t.resources.district_budget(s.d).unwrap()-=h;
            t.hours-=h;
        }
    }
}

impl InitialWorld{
    pub(in super::super) fn reserve_air_exchange(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>){
        let a=&self.technology_v2.air;
        let mut booked=Vec::new();
        let mut taken=BTreeSet::new();
        for m in &a.foreign.offers{
            if m.due().is_none_or(|d|day<d){continue;}
            let Some(q)=self.exchange_quote(m,day) else{continue};
            if !self.approved_post(&q) || m.sites.iter().enumerate().any(|(i,s)|{
                let [n,b,c,h]=m.hours(i);
                !s.flyable(day) || taken.contains(&s.center) || !self.air_headcount(&s.pool,day,[n,b,c,h])
                    || a.reserved.iter().any(|(v,_)|v.center==s.center || v.pool==s.pool)
                    || a.ground.values().any(|v|v.dest.ground.center==s.center || v.dest.ground.pool==s.pool)
                    || self.yard_shifts().chain(self.phone_shifts()).any(|p|p==&s.pool)
                    || local.get_mut(&s.center).is_none_or(|t|t.resources.combine_drivers.contains(&s.pool)
                        || !(t.people*t.classes[0]>=(n+b+c) as f64)
                        || !t.hours.is_finite() || t.hours<q.labor_hours(i)
                        || t.resources.district_budget(s.d).is_none_or(|v|!v.is_finite() || *v<q.labor_hours(i)))
            }){continue;}
            q.reserve_hours(local,1.);
            taken.extend(m.sites.iter().map(|s|s.center.clone()));
            booked.push(q);
        }
        self.technology_v2.air.foreign.booked=booked;
    }

    fn pay_air_exchange(&mut self,q:&Exchange)->io::Result<bool>{
        let m=&q.terms;
        if !self.approved_post(q){return Ok(false);}
        let s=&m.sites[0];
        let b=q.batch();
        let row=&self.macro_economy.local[&s.center];
        let market=Ledger::market_account_id(&s.market);
        if self.ledger.has_payment_batch(&b) || self.ledger.retired_order(&b)
            || self.macro_economy.markets()[&row.unit].id!=s.market
            || row.receipts_due>MAX_AMOUNT-q.charge(0){return Ok(false);}
        let unit=row.unit.clone();
        let postings=q.postings(self)?;
        let mut incoming=BTreeMap::new();
        for p in &postings{
            let amount=incoming.entry(&p.to).or_insert(0_i64);
            *amount=amount.saturating_add(p.amount);
            if self.ledger.room_for_receipt(&p.to).unwrap_or(if p.to==market{MAX_AMOUNT}else{0})<*amount{return Ok(false);}
        }
        let lots=m.task().lots(self,s.petrol);
        let legs=postings.iter().map(Posting::leg).collect::<Vec<_>>();
        let l=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,&s.center,&lots,|invoice|{
            if !invoice.iter().eq(q.costs.iter()){return Err(invalid("跨境航邮工料已变"));}
            l.with_market_seller(&s.market,|l|l.batch_payment(&b,&legs,q.day*DAY,&BTreeMap::new()))
        })?;
        if let Some((seller,_,_))=&q.oil{self.collect_petrol(&s.center,m.task().fuel(),seller,&format!("{b}:oil"));}
        Ok(true)
    }

    pub(in super::super) fn settle_air_exchange(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        for q in std::mem::take(&mut self.technology_v2.air.foreign.booked){
            // Only the elapsed shift is fixed at reservation. Reprice the
            // physical bill after factory output and verify both signed caps.
            if let Some(invoice)=self.exchange_quote(&q.terms,day){
                if self.pay_air_exchange(&invoice)?{
                    let b=&mut self.technology_v2.air.foreign;
                    b.offers.retain(|m|*m!=invoice.terms);
                    b.paid.push(invoice);
                    continue;
                }
            }
            q.reserve_hours(local,-1.);
        }
        self.review_air_exchange(day);
        Ok(())
    }
}
