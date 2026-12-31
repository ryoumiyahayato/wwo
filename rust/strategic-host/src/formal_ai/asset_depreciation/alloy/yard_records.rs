use super::*;

impl Yard {
    pub(in super::super) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.lots.iter().flat_map(|(k,l)|{
            let mut ids=vec![l.melt.output.clone(),l.melt.batch()];
            for (tag,w) in [("origin",&l.origin),("landing",&l.landing),("trial",&l.trial)]{
                if w.is_some(){ids.push(format!("engine-fit:{k}:{tag}"));}
            }
            for r in &l.runs {
                let id=r.ticket;
                ids.push(format!("transport:fare:{id}"));
                if r.landed.is_some(){ids.extend([format!("transport:refund:{id}"),format!("alloy-carrier:{id}")]);}
            }
            ids
        }).chain(self.engine_receipts()).chain(self.experience.retained())
    }
    pub(in super::super) fn reserved(&self,day:u32)->impl Iterator<Item=String>+'_{
        self.lots.values().filter(move |l|l.melt.day==day).map(|l|l.melt.mill.clone())
    }
}
impl InitialWorld {
    fn valid_fitting_work(&self,k:&str,payer:&str,c:&str,tag:&str,w:&Work,first:i64)->bool{
        let Some(n)=w.total() else{return false};
        let Ok(worker)=self.ledger.opening_class_account(c,0) else{return false};
        let batch=format!("engine-fit:{k}:{tag}");
        let wage=format!("{batch}:pay");
        let fee=format!("{batch}:cart");
        let minute=w.day.saturating_mul(MINUTES_PER_DAY);
        (first..=self.clock.current_day()).contains(&w.day)
            && (if tag=="trial"{w.days==0 && w.hours==8 && w.fee==0}else{(1..=28).contains(&w.days) && w.fee>0})
            && self.ledger.has_payment_batch(&batch) && self.ledger.payment_minute(&wage)==Some(minute)
            && self.ledger.has_payment(&wage,payer,&worker,n-w.fee,"wage",k)
            && (w.fee==0 || self.ledger.payment_minute(&fee)==Some(minute)
                && self.ledger.has_payment(&fee,payer,TRANSPORT_ACCOUNT,w.fee,"freight",k))
    }

    fn valid_yard_fitting(&self,k:&str,l:&Fitting,tickets:&mut BTreeSet<u64>)->bool{
        let b=&l.melt;
        let day=i64::from(b.day);
        let now=self.clock.current_day();
        let minute=day*MINUTES_PER_DAY;
        let Some((gov,port,delivered,sailed))=self.ocean_motor_note(k) else{return false};
        let Some(m)=self.funded_site_base(&b.mill) else{return false};
        let Some(book)=self.administrative_market_book() else{return false};
        let Ok(worker)=self.ledger.opening_class_account(&b.center,0) else{return false};
        let payer=format!("account:treasury:{gov}");
        let Some(market)=self.macro_economy.markets().get(&m.polity) else{return false};
        let market=Ledger::market_account_id(&market.id);
        if b.shift!=k || b.buyer!=gov || l.port!=port || !(delivered..=sailed).contains(&l.sailed)
            || l.sailed>=day || day>now || m.recipe!="steelworks" || l.maker!=m.organization()
            || b.total().is_none() || !self.technology_known_by(&l.maker,"alloy_steel",day-1)
            || book.nodes.get(&b.center).and_then(|n|n.resources.short_leg_station())!=Some(l.source.as_str())
            || book.nodes.get(&l.center).and_then(|n|n.resources.short_leg_station())!=Some(l.dest.as_str())
            || self.enterprises.lines.get(&b.mill).and_then(|x|x.method_on(day)).is_none_or(|p|!INSPECTED.contains(&p.id.as_str()))
            || !shift_present(&self.ledger,m,b.day,&b.output) || !self.ledger.has_payment_batch(&b.batch())
            || !b.invoices(&market,&worker,&l.account).into_iter().all(|(id,to,n,kind,r)|
                self.ledger.payment_minute(&id)==Some(minute) && self.ledger.has_payment(&id,&payer,&to,n,kind,&r)){return false;}
        let Some(w)=&l.origin else{return l.runs.is_empty() && l.landing.is_none() && l.trial.is_none()};
        if !self.valid_fitting_work(k,&payer,&b.center,"origin",w,day+1){return false;}
        let mut from=&l.source;
        let mut next=w.day+w.days;
        let mut prev=0;
        for (i,r) in l.runs.iter().enumerate(){
            let t=r.ticket;
            let pay=format!("transport:fare:{t}");
            let reference=format!("transport:{t}");
            if t<=prev || !tickets.insert(t) || from!=&r.from || from==&l.dest || !(next..=now).contains(&r.day)
                || !(1..=MAX_AMOUNT).contains(&r.fare) || self.ledger.payment_minute(&pay)!=Some(r.day*MINUTES_PER_DAY)
                || !self.ledger.has_payment(&pay,&payer,TRANSPORT_ACCOUNT,r.fare,"transport_fare",&reference)
                || r.carrier.as_ref().is_some_and(|c|!self.ledger.is_carrier_account(c)){return false;}
            let refund=self.ledger.posted_amount(&format!("transport:refund:{t}"),TRANSPORT_ACCOUNT,&payer,
                "transport_refund",&reference).unwrap_or(0);
            let Some((stop,land,n))=&r.landed else{
                return i+1==l.runs.len() && l.landing.is_none() && l.trial.is_none() && refund==0
                    && self.transport.traffic(t)==Some(Traffic::PlayerFreight)
                    && self.transport.plan(t).is_some_and(|p|p.cargo_matches(100_000) && p.load_units()==1
                        && p.route().from==r.from && p.route().to==l.dest && p.route().carrier_account_id==r.carrier
                        && p.fare_centimes()==r.fare);
            };
            if !(r.day+1..=now).contains(land) || !(0..=r.fare).contains(n) || refund!=*n
                || self.transport.network().routing_node(stop).is_none() || self.transport.plan(t).is_some()
                || r.carrier.as_ref().is_some_and(|c|r.fare>*n && !self.ledger.has_payment(
                    &format!("alloy-carrier:{t}"),TRANSPORT_ACCOUNT,c,r.fare-*n,"freight",&reference)){return false;}
            prev=t;from=stop;next=*land+1;
        }
        let Some(w)=&l.landing else{return l.trial.is_none()};
        from==&l.dest && self.valid_fitting_work(k,&payer,&l.center,"landing",w,next)
            && l.trial.as_ref().is_none_or(|t|self.valid_fitting_work(k,&payer,&l.center,"trial",t,w.day+w.days))
    }
    pub(in super::super) fn validate_yard_orders(&self)->io::Result<()>{
        let y=&self.technology_v2.alloy.yard;
        let mut tickets=BTreeSet::new();
        let mut filled:BTreeSet<_>=self.technology_v2.alloy.delivered.values().map(|b|(&b.mill,b.day)).collect();
        let mut docks=BTreeSet::new();
        let valid=|p:&Consent|(0..=self.clock.current_day()).contains(&p.signed) && (1..=MAX_AMOUNT).contains(&p.limit);
        if y.buys.iter().any(|(k,p)| !valid(p) || self.ocean_motor_note(k).is_none_or(|n|n.0!=p.owner)
            || self.funded_site_base(&p.peer).is_none_or(|m|m.recipe!="steelworks")
            || y.lots.get(k).is_some_and(|l|l.melt.mill!=p.peer || l.spent(p.signed)>p.limit))
            || y.sales.iter().any(|(m,p)|!valid(p) || self.ocean_motor_note(&p.peer).is_none()
                || self.funded_site_base(m).is_none_or(|f|f.recipe!="steelworks" || f.organization()!=p.owner))
            || y.lots.iter().any(|(k,l)| !filled.insert((&l.melt.mill,l.melt.day))
                || l.trial.as_ref().is_some_and(|t|!docks.insert((l.port.clone(),t.day))) || !self.valid_yard_fitting(k,l,&mut tickets))
            || !self.validate_gear(&mut docks) || !self.validate_fitting_learning(){
            return Err(invalid("船厂专件炉批、实运票、试装班或授权额不符"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn yard_alloy_site(&self,owner:&str)->bool{
        self.technology_v2.alloy.yard.lots.iter().any(|(k,l)|l.melt.buyer==owner && l.trial.is_some()
            && self.ocean_motor_yard(k,false).is_some_and(|v|v.0==owner && v.1==l.port)
            && !self.ledger.disputed(&format!("engine-fit:{k}:trial:pay")) && !self.ledger.disputed(&l.melt.output))
    }
    pub(in crate::formal_bootstrap) fn yard_alloy_record(&self,owner:&str,day:i64)->bool{
        self.technology_v2.alloy.yard.lots.values().any(|l|l.melt.buyer==owner
            && l.trial.as_ref().is_some_and(|w|w.day<=day))
    }
    pub(in super::super) fn fitting_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        self.engine_adoption(owner,out);
        for l in self.technology_v2.alloy.yard.lots.values().filter(|l|l.maker==owner){
            if !self.ledger.disputed(&l.melt.output) && !self.ledger.disputed(&format!("{}:fee",l.melt.batch())){
                out.used("alloy_steel",i64::from(l.melt.day),&l.melt.center,1,"件船用含铜钢件");
            }
        }
    }
}
