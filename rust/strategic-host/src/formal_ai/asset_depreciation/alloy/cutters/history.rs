use super::*;
impl Pack{
    pub(super) fn receipts(&self)->Vec<String>{
        let key=self.id();
        let mut v=vec![self.output.clone(),key.clone()];
        v.extend(self.bills("","","").into_iter().map(|r|r.0));
        for (tag,w) in [("load",&self.load),("unload",&self.unload)]{
            if w.is_some(){
                let k=format!("{key}:{tag}");
                v.extend([format!("{k}:pay"),format!("{k}:cart"),k]);
            }
        }
        for r in &self.runs{
            let t=r.ticket;
            v.extend([format!("transport:fare:{t}"),format!("transport:refund:{t}"),format!("cut-carrier:{t}")]);
        }
        if let Some(j)=&self.job{
            let b=&j.part;
            let k=format!("{key}:dress:{}",b.batch());
            v.extend([b.batch(),b.shift.clone(),b.output.clone(),format!("{k}:hours"),format!("{k}:power"),k]);
            v.extend(b.invoices("","","").into_iter().map(|r|r.0));
        }
        v
    }
}
impl Cutters {
    pub(in super::super) fn receipts(&self)->impl Iterator<Item=String>+'_{
        self.stock.values().chain(self.closed.values()).flat_map(Pack::receipts)
            .chain(self.samples.values().flatten().flat_map(|s|s.receipts()))
    }
}
impl InitialWorld {
    fn cutter_cart_valid(&self,l:&Pack,payer:&str,w:&Cart,tag:&str,c:&str,first:i64)->bool{
        let k=format!("{}:{tag}",l.id());
        let Ok(worker)=self.ledger.opening_class_account(c,0) else{return false};
        let Some(n)=w.rate.checked_mul(w.hours) else{return false};
        let pay=format!("{k}:pay");
        let cart=format!("{k}:cart");
        (first..=self.clock.current_day()).contains(&w.day) && (1..=TERM).contains(&w.days)
            && (1..=MAX_AMOUNT/32).contains(&w.rate) && w.hours>0 && w.fee>0 && self.ledger.has_payment_batch(&k)
            && self.ledger.payment_minute(&pay)==Some(w.day*MINUTES_PER_DAY)
            && self.ledger.payment_minute(&cart)==Some(w.day*MINUTES_PER_DAY)
            && self.ledger.has_payment(&pay,payer,&worker,n,"wage",&k)
            && self.ledger.has_payment(&cart,payer,TRANSPORT_ACCOUNT,w.fee,"freight",&k)
    }
    fn valid_cut_delivery(&self,l:&Pack,payer:&str,market:&str,tickets:&mut BTreeSet<u64>)->bool{
        let now=self.clock.current_day();
        let Some(w)=&l.load else{return l.runs.is_empty() && l.unload.is_none() && l.job.is_none()};
        if !self.cutter_cart_valid(l,payer,w,"load",&l.origin,l.day+1){return false;}
        let mut first=w.day+w.days;
        let mut from=&l.source;
        let mut prev=0;
        for (i,r) in l.runs.iter().enumerate(){
            let t=r.ticket;
            let pay=format!("transport:fare:{t}");
            let reference=format!("transport:{t}");
            if t<=prev || !tickets.insert(t) || from!=&r.from || from==&l.dest || !(first..=now).contains(&r.day)
                || !(1..=MAX_AMOUNT).contains(&r.fare) || self.ledger.payment_minute(&pay)!=Some(r.day*MINUTES_PER_DAY)
                || !self.ledger.has_payment(&pay,payer,TRANSPORT_ACCOUNT,r.fare,"transport_fare",&reference)
                || r.carrier.as_ref().is_some_and(|c|!self.ledger.is_carrier_account(c)){return false;}
            let refund=self.ledger.posted_amount(&format!("transport:refund:{t}"),TRANSPORT_ACCOUNT,payer,
                "transport_refund",&reference).unwrap_or(0);
            let Some((stop,day,n))=&r.landed else{
                return i+1==l.runs.len() && l.unload.is_none() && l.job.is_none() && refund==0
                    && self.transport.traffic(t)==Some(Traffic::PlayerFreight)
                    && self.transport.plan(t).is_some_and(|p|p.cargo_matches(3500) && p.load_units()==1
                        && p.route().from==r.from && p.route().to==l.dest && p.route().carrier_account_id==r.carrier
                        && p.fare_centimes()==r.fare);
            };
            if !(r.day+1..=now).contains(day) || !(0..=r.fare).contains(n) || refund!=*n
                || self.transport.network().routing_node(stop).is_none() || self.transport.plan(t).is_some()
                || r.carrier.as_ref().is_some_and(|c|r.fare>*n && !self.ledger.has_payment(
                    &format!("cut-carrier:{t}"),TRANSPORT_ACCOUNT,c,r.fare-*n,"freight",&reference)){return false;}
            prev=t;from=stop;first=*day+1;
        }
        let Some(w)=&l.unload else{return l.job.is_none()};
        if from!=&l.dest || !self.cutter_cart_valid(l,payer,w,"unload",&l.center,first){return false;}
        let Some(j)=&l.job else{return true};
        let b=&j.part;
        let k=format!("{}:dress:{}",l.id(),b.batch());
        let Ok(worker)=self.ledger.opening_class_account(&l.center,0) else{return false};
        let wage=format!("{k}:hours");
        let power=format!("{k}:power");
        (w.day+w.days..=now).contains(&j.day) && (1..=MAX_AMOUNT/32).contains(&j.rate)
            && j.power>0 && (1..=MAX_LOSS_BP).contains(&j.before)
            && b.buyer==l.buyer && b.center==l.center && i64::from(b.day)<j.day && self.valid_alloy_bid(b,true)
            && self.ledger.has_payment_batch(&k) && self.ledger.payment_minute(&wage)==Some(j.day*MINUTES_PER_DAY)
            && self.ledger.payment_minute(&power)==Some(j.day*MINUTES_PER_DAY)
            && self.ledger.has_payment(&wage,payer,&worker,l.hours()*j.rate,"wage",&k)
            && self.ledger.has_payment(&power,payer,market,j.power,"goods","electricity_service")
    }

    pub(in crate::formal_bootstrap) fn validate_cutters<'a>(&'a self,trucks:&BTreeSet<(Option<&str>,u32)>,
        slots:&mut BTreeMap<(&'a str,i64),String>)->io::Result<()>{
        let c=&self.technology_v2.alloy.cutters;
        let day=self.clock.current_day();
        for (f,o) in &c.signed{
            let Some((p,q))=self.funded_site_base(f).zip(self.funded_site_base(&o.peer)) else{return Err(invalid("刀具签约厂不存在"))};
            let (m,b)=if p.recipe=="machine_works"{(p,q)}else{(q,p)};
            if !(0..=day).contains(&o.day) || day-o.day>TERM || !(1..=MAX_AMOUNT).contains(&o.cap)
                || o.owner!=p.organization() || m.polity!=b.polity || m.recipe!="machine_works"
                || !matches!(b.recipe.as_str(),"arms_factory"|"railway_works")
                || o.hard && !self.technology_known_by(&m.organization(),TECH,o.day){return Err(invalid("刀具签约不符"));}
        }
        let mut tickets=BTreeSet::new();
        let mut parts=BTreeSet::new();
        let mut spans=BTreeMap::<&str,Vec<(i64,i64)>>::new();
        for (k,l,closed) in c.stock.iter().map(|(k,l)|(k,l,false)).chain(c.closed.iter().map(|(k,l)|(k,l,true))){
            let m=self.funded_site_base(&l.maker).ok_or_else(||invalid("刀具厂不存在"))?;
            let b=self.funded_site_base(&l.buyer).ok_or_else(||invalid("刀具客户不存在"))?;
            let market=Ledger::market_account_id(&self.macro_economy.markets()[&m.polity].id);
            let worker=self.ledger.opening_class_account(&l.origin,0)?;
            if closed!=l.job.is_some() || !closed && k!=&l.buyer || closed && k!=&l.id()
                || !(1..=day).contains(&l.day) || crate::calendar::date_at_day(l.day-1).0<1927
                || m.polity!=b.polity || m.recipe!="machine_works" || !matches!(b.recipe.as_str(),"arms_factory"|"railway_works")
                || self.political_organization(&l.gov).is_none() || !self.technology_v2.alloy.delivered.contains_key(&l.buyer)
                || [&l.origin,&l.center].iter().any(|s|self.macro_economy.local.get(*s).is_none_or(|n|n.unit!=m.polity))
                || [&l.source,&l.dest].iter().any(|s|self.transport.network().routing_node(s).is_none())
                || self.enterprises.lines.get(&l.maker).and_then(|s|s.method_on(l.day)).is_none_or(|m|!METHODS.contains(&m.id.as_str()))
                || !shift_present(&self.ledger,m,l.day as u32,&l.output)
                || ["machine_tools","abrasive_wheels"].iter().any(|t|!self.technology_known_by(&m.organization(),t,l.day-1))
                || l.hard && !self.technology_known_by(&m.organization(),TECH,l.day-1)
                || trucks.contains(&(Some(l.maker.as_str()),l.day as u32))
                || slots.insert((&l.maker,l.day),l.id()).is_some_and(|k|k!=l.id())
                || !(1..=MAX_AMOUNT/32).contains(&l.rate) || l.tool<=0 || l.power<=0 || l.cost().is_none()
                || !self.ledger.has_payment_batch(&l.id())
                || l.bills(&worker,&m.account(),&market).iter().any(|(id,to,n,kind,r)|
                    self.ledger.payment_minute(id)!=Some(l.day*MINUTES_PER_DAY)
                        || !self.ledger.has_payment(id,&b.account(),to,*n,kind,r))
                || !self.valid_cut_delivery(l,&b.account(),&market,&mut tickets){
                return Err(invalid("刀片生产、运单或返修付款不符"));
            }
            if let Some(j)=&l.job{
                if !parts.insert(j.part.batch()){return Err(invalid("含铜件重复返修"));}
            }
            spans.entry(&l.buyer).or_default().push((l.day,l.job.as_ref().map_or(day,|j|j.day)));
        }
        for v in spans.values_mut(){
            v.sort();
            if v.windows(2).any(|r|r[0].1>=r[1].0){return Err(invalid("刀具库存重复"));}
        }
        self.validate_cut_contacts()
    }
}
