use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn road_study_site(&self,gov:&str,id:&str,day:i64)->bool {
        let b=&self.finance.roads;
        b.contracts.iter().any(|(key,rows)|{
            let Some(site)=self.road_sites().get(key) else{return false};
            let grade=if id==PAVE {2} else {1};
            rows.get(grade-1).is_some_and(|w|w.owner==gov && w.finished(site)
                && w.shifts.last().is_some_and(|s|s.day<=day) && self.road_owner(site)==Some(gov)
                && self.road_operating(site) && w.clean(&self.ledger,key)
                && (id==PAVE || self.road_neighbor(site,gov,day+1).is_some()))
        })
    }
    pub(in crate::formal_bootstrap::finance) fn validate_roads(&self,b:&Book)->io::Result<()> {
        let bad=||invalid("道路工料、班次、路权或验收与运行网不符");
        let now=self.clock.current_day();
        if !b.empty() && self.road_sites().is_empty() {
            return Err(invalid(self.road_source_issue().unwrap_or("工程档案缺匹配的正式陆路")));
        }
        let mut live=BTreeMap::new();
        for (key,from,to,m,g,r,d) in self.transport.paid_roads() {
            if live.insert((key,g),(from,to,m,r,d)).is_some() {return Err(bad());}
        }
        for (key,o) in &b.orders {
            let site=self.road_sites().get(key).ok_or_else(bad)?;
            if o.at>=2 || o.grade!=b.grade(site) || !(1..=MAX_AMOUNT).contains(&o.limit)
                || !(0..=now).contains(&o.issued) || now-o.issued>28 || !self.road_qualified(&o.owner,o.grade,o.issued)
                || self.political_organization(&o.owner).is_none()
                || b.last(key).is_some_and(|w|!w.finished(site) && (o.owner!=w.owner || o.at!=w.at)) {return Err(bad());}
        }
        let mut crew=BTreeSet::new();
        let mut pairs=BTreeSet::new();
        for (key,rows) in &b.contracts {
            let site=self.road_sites().get(key).ok_or_else(bad)?;
            let mut pair=site.ends.clone();
            pair.sort();
            if !pairs.insert(pair) || rows.is_empty() || rows.len()>3 {return Err(bad());}
            let mut prior=0;
            let mut bound=false;
            for (n,w) in rows.iter().enumerate() {
                if w.at>=2 || usize::from(w.grade)!=n+1 || w.shifts.is_empty()
                    || self.macro_economy.markets().get(&w.unit).is_none_or(|m|m.id!=w.market)
                    || self.macro_economy.local.get(&w.center).is_none_or(|c|c.unit!=w.unit)
                    || self.political_organization(&w.owner).is_none()
                    || !self.road_qualified(&w.owner,w.grade,w.shifts[0].day.saturating_sub(1)) {return Err(bad());}
                if w.grade==2 {
                    let tie=w.tie.as_deref().ok_or_else(bad)?;
                    let other=self.road_sites().get(tie).ok_or_else(bad)?;
                    let peer=b.contracts.get(tie).and_then(|v|v.first()).ok_or_else(bad)?;
                    if !site.linkable(other) || !peer.finished(other)
                        || peer.shifts.last().is_none_or(|s|s.day>=w.shifts[0].day) {return Err(bad());}
                } else if w.tie.is_some() {return Err(bad());}
                let full=required(site,w.grade);
                let worker=self.ledger.opening_class_account(&w.center,0)?;
                let payer=format!("account:treasury:{}",w.owner);
                let seller=Ledger::market_account_id(&w.market);
                let mut hours=0;
                for s in &w.shifts {
                    if bound && !s.bound {return Err(bad());}
                    bound=s.bound;
                    if !(1..=now).contains(&s.day) || s.day<=prior || !crew.insert((w.owner.clone(),s.day))
                        || !(1..=1_000_000).contains(&s.rate) || !(8..=64).contains(&s.hours) || s.hours%8!=0
                        || hours+s.hours>full || hours+s.hours==full && s.hours!=8 {return Err(bad());}
                    let wage=i64::from(s.hours)*s.rate;
                    let total=s.paid.into_iter().try_fold(wage,i64::checked_add).ok_or_else(bad)?;
                    if total>MAX_AMOUNT || s.authorization.is_some_and(|(at,cap)|at<0 || at>=s.day || s.day-at>28
                        || cap<total || cap>MAX_AMOUNT || !self.road_qualified(&w.owner,w.grade,at)) {return Err(bad());}
                    let id=invoice(key,w.grade,s.day);
                    let pay=format!("{id}:wage");
                    if !self.ledger.has_payment_batch(&w.batch(key,s)) || self.ledger.payment_minute(&pay)!=Some(s.day*DAY)
                        || !self.ledger.has_payment(&pay,&payer,&worker,wage,"wage",key)
                        || GOODS.into_iter().zip(s.paid).any(|(g,amount)|{
                            let p=format!("{id}:{g}");
                            amount<=0 || self.ledger.payment_minute(&p)!=Some(s.day*DAY)
                                || !self.ledger.has_payment(&p,&payer,&seller,amount,"goods",g)
                        }) {return Err(bad());}
                    prior=s.day;
                    hours+=s.hours;
                }
                if hours!=w.hours || hours<full && n+1!=rows.len() {return Err(bad());}
                if hours==full {
                    let (a,z,m,r,d)=live.remove(&(key.as_str(),w.grade)).ok_or_else(bad)?;
                    if a!=site.ends[0] || z!=site.ends[1] || m!=site.metres || d!=prior || r!=receipt(key,w.grade) {return Err(bad());}
                }
            }
        }
        if !live.is_empty() {return Err(bad());}
        self.validate_road_maintenance(b)?;
        self.validate_bridges(b,&mut crew)?;
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn paving_record(&self,gov:&str,day:i64)->bool {
        self.finance.roads.contracts.iter().any(|(key,rows)|rows.get(1).is_some_and(|w|w.owner==gov
            && w.shifts.last().is_some_and(|s|s.day<=day) && self.road_sites().get(key).is_some_and(|site|w.finished(site))))
    }
}
