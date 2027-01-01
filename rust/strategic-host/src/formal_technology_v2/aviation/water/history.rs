use super::*;
use Stage::*;
impl Licence{
    fn valid(&self,day:i64)->bool{
        !self.signer.is_empty() && (0..day).contains(&self.day) && day-self.day<=TERM && (1..=MAX_AMOUNT).contains(&self.limit)
    }
}
impl Work{
    fn stage_valid(&self,now:i64,r:&Route)->bool{
        if !self.task.flight(){return self.stage.is_none();}
        let dt=now-self.day*DAY;
        match self.stage{
            Some(Ready)=>dt<540,Some(Boarding)=>(540..r.depart()).contains(&dt),Some(Out)=>(r.depart()..r.land()).contains(&dt),
            Some(Landing)=>(r.land()..r.arrive()).contains(&dt),Some(Aborted)=>dt>=540,
            Some(Divert)=>(r.depart()..1020).contains(&dt),Some(Return)=>(r.arrive()..1020).contains(&dt),
            Some(Closed|Returned)=>dt>=1020,None=>false,
        }
    }
}
impl InitialWorld{
    pub(in super::super) fn boat_mentors(&self,pool:&str,day:i64)->u64{
        self.technology_v2.air.water.lines.values().filter_map(|l|{
            let v=l.log.last().filter(|s|s.day==day)?;
            l.crews(v.task).find(|(p,_)|p.as_str()==pool).map(|(_,h)|h[2] as u64)
        }).sum()
    }
    pub(in super::super) fn boat_receipts(&self)->impl Iterator<Item=String>+'_{
        self.technology_v2.air.water.lines.values().flat_map(|l|{
            l.log.iter().flat_map(move|w|w.ids(&l.route)).chain(l.tickets.iter().flat_map(move|s|{
                let b=l.route.batch(s.day);
                std::iter::once(format!("{b}:fare")).chain(s.paid_out.map(|_|format!("{b}:earned")))
                    .chain(s.refund.map(|_|format!("{b}:refund")))
            }))
        })
    }
    pub(in super::super) fn boat_adoption(&self,o:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has(BOAT){return;}
        for l in self.technology_v2.air.water.lines.values().filter(|l|l.route.owner==o && l.clear(&self.ledger)){
            let name=format!("{} → {}",l.route.from.station,l.route.to.station);
            if let Some(p)=&l.permit{out.signed(BOAT,p.day,&name,"两端水面工班令");}
            if let Some(s)=l.log.iter().find(|w|w.task==Test && w.stage==Some(Closed)){
                out.installed(BOAT,s.day,&name,"飞行艇一架，双端试航已返场");
            }
            for t in l.tickets.iter().filter(|t|t.paid_out.is_some()){
                let b=l.route.batch(t.day);
                if !self.ledger.disputed(&format!("{b}:fare")) && !self.ledger.disputed(&format!("{b}:earned")){
                    out.used(BOAT,t.day,&name,1,"人到站");
                }
            }
        }
    }
    fn valid_seat(&self,l:&Line,s:&Ticket,now:i64)->bool{
        let b=l.route.batch(s.day);
        let leg=l.log.iter().find(|w|w.day==s.day && w.task==Passenger);
        let at=s.day*DAY;
        if !((at-DAY)..at).contains(&s.sold) || s.sold>now || s.person.is_empty() || s.payer.is_empty()
            || !(1..=MAX_AMOUNT).contains(&s.fare) || !self.was_controller_at(&s.person,s.sold)
            || !self.ledger.has_payment(&format!("{b}:fare"),&s.payer,TRANSPORT_ACCOUNT,s.fare,"transport_fare",&b)
            || self.ledger.payment_minute(&format!("{b}:fare"))!=Some(s.sold)
            || !self.ledger.corridor_payroll_reserved(&format!("{b}:hold"),TRANSPORT_ACCOUNT,if s.active(){s.fare}else{0})
            || leg.is_some_and(|v|v.total()>s.fare){return false;}
        let (id,to,kind,minute)=match (s.refund,s.paid_out){
            (None,None)=>return now<at || leg.is_some_and(|v|matches!(v.stage,Some(Ready|Boarding|Out|Landing|Divert))),
            (Some(m),None) if m>=s.sold && m<=at+1020 && leg.is_none_or(|v|!matches!(v.stage,Some(Closed|Return)))=>
                (format!("{b}:refund"),s.payer.clone(),"transport_refund",m),
            (None,Some(m)) if m==at+l.route.arrive() && leg.is_some_and(|v|matches!(v.stage,Some(Return|Closed)))=>
                (format!("{b}:earned"),format!("account:treasury:{}",l.route.owner),"transport_fare",m),
            _=>return false,
        };
        minute<=now && self.ledger.has_payment_batch(&format!("{b}:close"))
            && self.ledger.has_payment(&id,TRANSPORT_ACCOUNT,&to,s.fare,kind,&b) && self.ledger.payment_minute(&id)==Some(minute)
    }
    pub(in super::super) fn validate_boats<'a>(&'a self,trucks:&BTreeSet<(Option<&str>,u32)>,
        slots:&mut BTreeMap<(&'a str,i64),String>)->io::Result<()>{
        let now=self.clock.snapshot().total_minutes;
        let mut flying=BTreeSet::new();
        let mut rosters=BTreeSet::new();
        let mut engines=BTreeSet::new();
        for (k,l) in &self.technology_v2.air.water.lines{
            let r=&l.route;
            let p=self.funded_site_base(k).filter(|p|p.recipe=="machine_works" && p.district_id==l.feeder.as_ref().map_or(r.from.d,|s|s.d))
                .ok_or_else(||invalid("飞行艇缺承制厂"))?;
            if k!=&r.works || r.owner.is_empty() || r.from.d==r.to.d || r.from.center==r.to.center || r.from.market!=r.to.market
                || !self.pier_geometry(&r.from) || !self.pier_geometry(&r.to)
                || !(1..=90).contains(&r.km) || r.arrive()>780 || distance_km(point(r.from.lane[0]),point(r.to.lane[0])).ceil() as u16!=r.km
                || l.request.as_ref().is_some_and(|(person,d)|person.is_empty() || !(0..=now/DAY).contains(d) || now/DAY-*d>120)
                || l.log.is_empty() && l.request.is_none() || [&l.permit,&l.release].into_iter().flatten().any(|a|!a.valid(now/DAY+1))
                || l.release.as_ref().is_some_and(|p|p.limit!=100){return Err(invalid("水上客运岸站或授权无效"));}
            if let Some(f)=&l.feeder{
                if f.pool.is_empty() || f.center==r.from.center || f.center.strip_prefix("market:center:")
                    .and_then(|a|self.administrative_opening.station_district(self.transport.network(),a))!=Some(f.d){
                    return Err(invalid("飞行艇原厂装运站不符"));
                }
            }
            let mut prior=Line{route:r.clone(),feeder:l.feeder.clone(),request:None,permit:None,release:None,log:vec![],tickets:vec![]};
            for w in &l.log{
                let t=w.task;
                let d=w.day;
                let b=r.batch(d);
                if !(1..=now/DAY).contains(&d) || !prior.open(d) || prior.next()!=t || !w.stage_valid(now,r)
                    || !self.technology_known_by(&r.owner,BOAT,d-1) || !self.ledger.has_payment_batch(&b)
                    || t.flight() && !self.boat_weather(r,d) || t==Passenger && (!prior.vacancy(d)
                        || !l.tickets.iter().any(|s|s.day==d && s.refund.is_none_or(|m|m>=d*DAY)))
                    || l.crews(t).any(|(pool,_)|!rosters.insert((pool,d)))
                    || !self.valid_boat_train(l,w) || w.rail.as_ref().is_some_and(|h|!engines.insert(h.id))
                    || t==Unload && !prior.delivered(d*DAY)
                    || [t.crew(),t.ground()].into_iter().zip(w.rates).any(|(c,h)|if c[3]>0{!(1..=1_000_000).contains(&h)}else{h!=0})
                    || w.costs.len()!=t.lots(self,r.km).len() || w.costs.iter().any(|v|!(1..=MAX_AMOUNT/16).contains(v))
                    || w.source.is_some()!=t.engine()
                    || w.source.as_ref().is_some_and(|id|trucks.contains(&(Some(k.as_str()),d as u32)) ||
                        slots.insert((k,d),b.clone()).is_some() || !tariff_shift_present(&self.ledger,p,d as u32,id))
                    || w.release.as_ref().is_some_and(|a|!a.valid(d) || a.limit!=100 || !t.engine())
                    || w.permit.as_ref().is_some_and(|a|!a.valid(d) || prior.log.iter().rev().take_while(|v|v.day>a.day)
                        .fold(w.total(),|v,r|v.saturating_add(r.total()))>a.limit)
                    || w.postings(self,l)?.iter().any(|v|self.ledger.payment_minute(&v.id)!=Some(d*DAY) ||
                        !self.ledger.has_payment(&v.id,&v.from,&v.to,v.amount,v.kind,&v.reference)){
                    return Err(invalid("水上客运造艇班、交割或返航不符"));
                }
                prior.log.push(w.clone());
            }
            let mut prev=0;
            for s in &l.tickets{
                if s.day<=prev || s.day>now/DAY+1 || !self.valid_seat(l,s,now)
                    || s.active() && !flying.insert(s.person.clone()){return Err(invalid("水上客票座位或票款不符"));}
                prev=s.day;
            }
        }
        if self.travel.flying!=flying{return Err(invalid("在途飞行艇旅客不符"));}
        Ok(())
    }
}
