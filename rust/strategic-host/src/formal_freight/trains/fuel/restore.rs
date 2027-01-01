use super::*;

impl InitialWorld{
    fn valid_fuel_bid(&self,q:&Bid)->bool{
        let b=&self.freight.trains;
        let Some(e)=b.engines.get(&q.customer) else{return false};
        let Some(r)=b.runs.get(&q.run) else{return false};
        let Some(lot)=self.freight.lots.get(&r.lot) else{return false};
        let Some(p)=self.enterprises.lines.get(&q.firm).map(|x|&x.plant) else{return false};
        let net=self.transport.network();
        (1..=self.clock.current_day()).contains(&q.day) && q.ready==q.day*DAY+LOAD*60
            && (1..=1_000_000).contains(&q.rate) && (LOAD..=1_000_000*LOAD).contains(&q.handling)
            && (1..=MAX_AMOUNT/100).contains(&q.fare) && q.cost.iter().all(|n|(1..=MAX_AMOUNT/100).contains(n))
            && q.key==format!("trade:{}",lot.good) && e.account!=q.account
            && r.owner==q.customer && r.back.is_some() && r.done.is_some_and(|at|at<=q.day*DAY)
            && matches!(lot.state,FreightState::Sold{..})
            && diesel_kg(r.coal).is_some_and(|kg|saving(r.coal,kg)>0)
            && p.polity==US && p.recipe=="oil_refinery" && p.organization()==q.seller && p.firm()==q.firm
            && self.ledger.registered_account_owner(&q.account)==Some(q.firm.as_str())
            && tariff_shift_present(&self.ledger,p,q.day as u32,&q.shift)
            && self.technology_known_by(&q.seller,"petroleum_distillation",q.day-1)
            && self.technology_known_by(&q.customer,"steam_railway",q.day)
            && q.from!=q.to && q.center.strip_prefix("market:center:").and_then(|s|net.routing_node(s))==Some(q.from.as_str())
            && net.routing_node(&e.home)==Some(q.to.as_str())
    }
    pub(in crate::formal_bootstrap) fn validate_fuel(&self)->io::Result<()>{
        let b=&self.freight.trains;
        let f=&b.fuel;
        if f.empty(){return Ok(())}
        let day=self.clock.current_day();
        let now=self.clock.snapshot().total_minutes;
        let l=&self.ledger;
        if f.studies.iter().any(|(id,q)|id!=&q.customer || !self.valid_fuel_bid(q))
            || f.bids.iter().any(|(id,q)|id!=&q.customer || !self.valid_fuel_bid(q) || day-q.day>TERM)
            || f.permits.iter().any(|(id,p)|!(0..=day).contains(&p.day) || day-p.day>TERM
                || !(1..=MAX_AMOUNT).contains(&p.ceiling) || !b.engines.contains_key(&p.customer)
                || p.signer.as_ref().is_some_and(|s|self.person(s).is_none())
                || self.enterprises.lines.get(&p.firm).is_none_or(|x|x.plant.recipe!="oil_refinery"
                    || id!=&p.customer && *id!=x.plant.organization())){
            return Err(invalid("运油报价或签令不符"))
        }
        let mut shifts=BTreeSet::new();
        let mut pending=BTreeSet::new();
        let mut stock=BTreeMap::new();
        let market=self.macro_economy.markets().get(US).ok_or_else(||invalid("运油市场缺失"))?;
        let seller=Ledger::market_account_id(&market.id);
        for (&t,lot) in &f.lots{
            let q=&lot.bid;
            if !self.valid_fuel_bid(q) || !self.technology_known_by(&q.customer,SUBJECT,q.day)
                || !shifts.insert((&q.center,q.day)) || t<=q.run || self.freight.moving.contains_key(&t)
                || !l.has_payment_batch(&q.batch(t)) || !(0..=OUTPUT).contains(&lot.spent)
                || lot.loss.as_ref().is_some_and(|(who,at)|self.person(who).is_none() || *at>now
                    || lot.arrived.as_ref().is_none_or(|(z,m,_)|z==&q.to || m>at))
                || lot.unloaded.is_none() && (lot.spent!=0 || lot.loss.is_none() && !pending.insert(&q.customer))
                || lot.permit.iter().enumerate().any(|(i,p)|p.as_ref().is_some_and(|a|a.customer!=q.customer
                    || a.firm!=q.firm || !(0..q.day).contains(&a.day) || q.day-a.day>TERM
                    || a.signer.as_ref().is_some_and(|s|self.person(s).is_none())
                    || !(q.approval(i==1).ceiling..=MAX_AMOUNT).contains(&a.ceiling))){
                return Err(invalid("专批原料、车棚订单或班次无效"))
            }
            let e=&b.engines[&q.customer];
            let worker=l.opening_class_account(&q.center,0)?;
            for (key,from,to,n,k,r) in q.bills(t,&seller,&worker,&e.account){
                if l.payment_minute(&key)!=Some(q.day*DAY) || !l.has_payment(&key,&from,&to,n,k,&r){
                    return Err(invalid("专批油料账款不符"))
                }
            }
            let hold=format!("oil-unload:{t}");
            let reserved=l.default_account(&e.firm).and_then(|a|l.account_holds(&a).find_map(|(k,n)|(k==hold).then_some(n)));
            let expected=lot.unloaded.is_none() && lot.arrived.as_ref().is_none_or(|(z,_,_)|z==&q.to);
            let refund=format!("transport:refund:{t}");
            let wage=format!("{hold}:wage");
            if reserved!=expected.then_some(q.handling) || lot.unloaded.is_some()!=l.payment(&wage).is_some()
                || lot.arrived.as_ref().is_some_and(|(_,_,n)|*n>0)!=l.payment(&refund).is_some(){
                return Err(invalid("油罐车留款或退费冲突"))
            }
            let Some((z,at,credit))=&lot.arrived else{
                if lot.unloaded.is_some() || self.transport.traffic(t)!=Some(Traffic::PlayerFreight)
                    || self.transport.plan(t).is_none_or(|p|p.load_units()!=1 || p.fare_centimes()!=q.fare
                        || p.route().from!=q.from || p.route().to!=q.to || p.route().carrier_account_id.is_some()
                        || p.departure_minute()<q.ready || p.route().legs.is_empty()
                        || p.route().legs.iter().any(|s|s.prototype_only || !matches!(s.mode,TransportMode::Rail|TransportMode::Domestic))){
                    return Err(invalid("运油在途票与装车不符"))
                }
                continue
            };
            if self.transport.plan(t).is_some() || !(q.day*DAY..=now).contains(at)
                || self.transport.network().routing_node(z).is_none() || !(0..=q.fare).contains(credit)
                || z==&q.to && (*credit!=0 || *at<q.ready) || z!=&q.to && lot.unloaded.is_some()
                || *credit>0 && (!l.has_payment(&refund,TRANSPORT_ACCOUNT,&e.account,*credit,"transport_refund",&format!("transport:{t}"))
                    || l.payment_minute(&refund)!=Some(*at)){
                return Err(invalid("运油到站或中断退费无效"))
            }
            if let Some((d,n))=lot.unloaded{
                let worker=l.opening_class_account(&e.center,0)?;
                if !(q.day..=day).contains(&d) || d*DAY<*at || n!=q.handling
                    || !l.has_payment(&wage,&e.account,&worker,n,"wage",&q.to) || l.payment_minute(&wage)!=Some(d*DAY){
                    return Err(invalid("运油卸车付款无效"))
                }
                let level=stock.entry(&q.customer).or_insert(0);
                *level+=OUTPUT-lot.spent;
                if *level>STORE{return Err(invalid("车棚油罐超额"))}
            }
        }
        Ok(())
    }
}
