use super::*;
impl InitialWorld {
    pub(in crate::formal_bootstrap::navy) fn fast_receipts(&self)->impl Iterator<Item=String>+'_{
        self.navy.fast.runs.iter().flat_map(|(k,rows)|rows.iter().map(move|r|r.batch(k)))
    }
    fn valid_fast_run(&self,lead:&str,r:&Run,new:bool)->bool{
        let day=self.clock.current_day();
        let Ok(c)=catalogue() else{return false};
        let Some(f)=self.navy.fleets.get(lead) else{return false};
        let Some(w)=self.navy.fleets.get(&r.partner) else{return false};
        let Some(cruiser)=self.fast_support(&r.partner) else{return false};
        let Some(s)=self.transport.network().segment(&r.edge) else{return false};
        let Some(route)=c.routes.get(&r.edge) else{return false};
        let Some(p)=c.ports.get(&r.port) else{return false};
        let key=if cruiser{w.id.strip_prefix("fleet:ocean-cruiser:")}else{w.id.strip_prefix("fleet:destroyer:")};
        if !(1..=day).contains(&r.day) || r.owner!=f.government || w.government!=f.government
            || !self.commissioned_dreadnought(lead) || self.navy.fast.trials.get(lead).is_none_or(|d|*d>=r.day)
            || key.and_then(|k|self.navy.shipyards.get(k)).is_none_or(|o|!o.completed || o.completes_day>=r.day)
            || !self.technology_known_by(&r.owner,TECH,r.day-1) || !self.capital_lane(&r.edge)
            || s.prototype_only || !s.bidirectional || s.mode!=TransportMode::Shipping
            || r.minutes!=s.profile.travel_minutes || p.transport_node_id!=s.from && p.transport_node_id!=s.to
            || (if r.directional{midpoint(route,&r.port)}else{route.sea_zones.get(route.sea_zones.len()/2).map(String::as_str)})!=Some(r.zone.as_str())
            || r.opponent.as_deref().is_some_and(|g|g==r.owner || self.political_organization(g).is_none())
            || (r.speed,r.normal,r.days)!=steaming(r.minutes,cruiser) || r.days<1 || r.days>=r.normal
            || r.return_days<=0 || r.return_days>60 || !(0..=r.days).contains(&r.sailed)
            || (r.sailed==r.days)!=r.end.is_some() || r.end.is_some() && r.end!=r.last
            || r.sailed==0 && (r.first.is_some() || r.last.is_some())
            || r.sailed>0 && r.first.zip(r.last).is_none_or(|(a,b)|a<=r.day || b>day || b<a || b-a<r.sailed-1)
        {return false;}
        let base=[f.daily_coal_milli(),w.daily_coal_milli()];
        if r.coal!=base.map(|n|n*7/4) || r.opening.iter().zip(r.supply()).any(|(v,m)|*v<m)
            || (r.goods,r.hours)!=maintenance(new,((base[0]+base[1]) as i64)*r.days/5){return false;}
        let payer=format!("account:treasury:{}",r.owner);
        let seller=Ledger::market_account_id(&r.market);
        let Ok(worker)=self.ledger.opening_class_account(&r.station,0) else{return false};
        let id=r.batch(lead);
        let pay=format!("{id}:pay");
        let Some(wage)=r.rate.checked_mul(r.hours) else{return false};
        if wage<=0 || !self.ledger.has_payment_batch(&id)
            || self.ledger.payment_minute(&pay)!=Some(r.day*DAY)
            || !self.ledger.has_payment(&pay,&payer,&worker,wage,"wage",lead)
            || GOODS.iter().zip(r.paid).any(|(&g,n)|{
                let item=format!("{id}:{g}");
                n<=0 || self.ledger.payment_minute(&item)!=Some(r.day*DAY)
                    || !self.ledger.has_payment(&item,&payer,&seller,n,"goods",g)
            }){return false;}
        if r.end.is_none(){
            for (i,ship) in [f,w].into_iter().enumerate(){
                if !matches!(&ship.station,NavalStation::Port(port) if *port==r.port)
                    || ship.voyage.as_ref().is_none_or(|v|v.departure_day!=r.day || v.arrival_day!=day+r.days-r.sailed
                        || v.route_ids.as_slice()!=[r.edge.as_str()] || v.destination!=r.target())
                    || ship.fuel_milli!=r.opening[i]-r.coal[i]*(r.sailed as u64)
                    || ship.embarked_army.is_some() || ship.repairing || self.navy.convoys.contains_key(&ship.id){return false;}
            }
        }
        true
    }

    pub(in crate::formal_bootstrap::navy) fn validate_fast(&self)->io::Result<()>{
        let b=&self.navy.fast;
        let day=self.clock.current_day();
        let mut active=BTreeSet::new();
        let mut ships=BTreeMap::<&str,Vec<(i64,i64)>>::new();
        let mut sites=BTreeSet::new();
        for (k,&d) in &b.trials{
            if k.strip_prefix("fleet:dreadnought:").and_then(|k|self.navy.dreadnoughts.get(k)).is_none_or(|c|
                c.service.delivered.is_none_or(|v|v>d) || c.service.sailed.is_none_or(|v|v<d || v>day)){
                return Err(invalid("无畏舰实航日与交付单不符"));
            }
        }
        for (k,p) in &b.permits{
            if p.day!=day || !(1..=MAX_AMOUNT).contains(&p.cap) || !self.commissioned_dreadnought(k)
                || self.navy.fleets.get(k).is_none_or(|f|f.government!=p.owner)
                || self.navy.fleets.get(&p.partner).is_none_or(|f|f.government!=p.owner)
                || self.fast_support(&p.partner).is_none() || !self.technology_known_by(&p.owner,TECH,p.day)
                || !self.capital_lane(&p.edge) || !self.capital_port(&p.port){return Err(invalid("无效的高速同航委托"));}
        }
        for (k,v) in &b.runs {
            if v.is_empty() || v.windows(2).any(|x|x[0].end.is_none_or(|d|d>=x[1].day)){
                return Err(invalid("高速同航订单交叠"));
            }
            for (i,r) in v.iter().enumerate(){
                if !self.valid_fast_run(k,r,i==0) || !sites.insert((&r.port,r.day)){return Err(invalid("高速同航工料、船速或航次不符"));}
                for fleet in [k,&r.partner]{ships.entry(fleet.as_str()).or_default().push((r.day,r.end.unwrap_or(day)));}
                if r.end.is_none(){active.insert(k.clone());}
            }
        }
        if active!=b.underway || ships.values_mut().any(|v|{v.sort_unstable();v.windows(2).any(|p|p[0].1>=p[1].0)}){
            return Err(invalid("高速同航舰位重复或途中记录不符"));
        }
        Ok(())
    }
    pub(in crate::formal_bootstrap::navy) fn fast_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(TECH){return;}
        for p in self.navy.fast.permits.values().filter(|p|p.owner==owner){
            out.signed(TECH,p.day,&p.port,"次日双舰同航");
        }
        for rows in self.navy.fast.runs.values(){
            if let Some(r)=rows.first().filter(|r|r.owner==owner){
                out.installed(TECH,r.day,&r.port,"主力舰高速改装");
                if let Some((r,d))=rows.iter().rev().find_map(|r|r.last.map(|d|(r,d))){
                    out.used(TECH,d,format!("{} → {} · 同行 {}",r.port,r.zone,r.partner),r.sailed,"航日");
                }
            }
        }
    }
}
