use super::*;

impl InitialWorld {
    pub(in crate::formal_bootstrap::finance::corridor_works::roads) fn bridge_choices(&self,gov:&str,out:&mut Vec<(String,String)>) {
        let b=&self.finance.roads.bridges;
        let now=self.clock.current_day();
        self.bridge_repair_choices(gov,out);
        for (k,p) in &b.orders {
            if p.owner==gov {out.push((format!("river:stop:{k}"),format!("暂停跨河工程 · {} · 每日限{} · 至第{}日",
                self.road_name(&self.road_sites()[k]),self.organization_currency(gov).amount(p.limit),p.issued+28)));}
        }
        if !self.public_works_authorized(gov,Some(&self.player)) || crate::calendar::date_at_day(now).0<1910 {return;}
        for s in self.road_sites().values().filter(|s|s.span_mm.is_some() && self.road_owner(s)==Some(gov)) {
            let k=&s.source;
            let name=format!("{} · 河宽{:.2}米",self.road_name(s),f64::from(s.span_mm.unwrap())/1000.);
            let prior=b.prior(k);
            if let Some(r)=prior {
                if r.owner!=gov || !b.clear(k,&self.ledger) {out.push((String::new(),format!("{name} · 跨河合同权属或付款待核")));continue;}
                if r.proof() {
                    if !self.finance.roads.contracts.get(k).is_some_and(|v|v.first().is_some_and(|w|w.finished(s))) {
                        out.push((String::new(),format!("{name} · 桥面核准单车总重{}吨 · 须接线验收后通车",r.load/1000)));
                    }
                    continue;
                }
                if r.load==0 && !self.technology_known_by(gov,TOPIC,now) {
                    out.push((String::new(),format!("{name} · 已实勘 · 待本政府取得钢筋混凝土桥技术")));continue;
                }
                if r.load>0 {
                    let stage=if r.start+r.length==r.span.div_ceil(1000) {format!("养护至第{}日，再付核载班",r.day+CURE)}
                        else {format!("已施工{}／{}米",r.start+r.length,r.span.div_ceil(1000))};
                    out.push((String::new(),format!("{name} · {}吨级 · {stage}",r.load/1000)));
                }
            }
            if b.orders.contains_key(k) {continue;}
            for at in 0..2 {
                for load in [0,CLASSES[0],CLASSES[1]] {
                    let Some(q)=self.bridge_quote(s,gov,now+1,at,load,64) else{continue};
                    let cap=q.total().unwrap();
                    let place=self.transport.network().node_label(&s.ends[at]).unwrap_or(&s.ends[at]);
                    let job=if q.load==0 {"单次勘测，木材与机械，未含建桥".to_owned()}
                        else if q.proof(){format!("{}吨级桥面核载验收",load/1000)}
                        else {format!("{}吨级钢筋混凝土桥，按米付钢材、水泥、模板和机械，完工养护28日后须另签核载",load/1000)};
                    out.push((format!("river:{at}:{load}:{cap}:{k}"),format!(
                        "签{job} · {name} · {place} · 下一班{}工时 · 28日内工料每日限{} · 不含接线道路",q.hours(),self.organization_currency(gov).amount(cap))));
                }
            }
        }
    }
    pub(in crate::formal_bootstrap::finance::corridor_works::roads) fn sign_bridge(&mut self,gov:&str,key:&str)->io::Result<()> {
        if let Some(k)=key.strip_prefix("fix:"){return self.sign_bridge_repair(gov,k);}
        let orders=&mut self.finance.roads.bridges.orders;
        if let Some(k)=key.strip_prefix("stop:"){orders.remove(k);return Ok(());}
        let mut f=key.splitn(4,':');
        let bad=||invalid("跨河工程签令不完整");
        let at=f.next().and_then(|v|v.parse().ok()).ok_or_else(bad)?;
        let load=f.next().and_then(|v|v.parse().ok()).ok_or_else(bad)?;
        let limit=f.next().and_then(|v|v.parse().ok()).ok_or_else(bad)?;
        orders.insert(f.next().ok_or_else(bad)?.into(),Permit{owner:gov.into(),at,load,limit,issued:self.clock.current_day()});
        Ok(())
    }
    pub(in crate::formal_bootstrap::finance::corridor_works::roads) fn bridge_adoption(&self,gov:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        if !out.has(TOPIC){return;}
        let b=&self.finance.roads.bridges;
        for (k,p) in &b.orders {
            if p.owner==gov && p.load>0 {out.signed(TOPIC,p.issued,self.road_name(&self.road_sites()[k]),"跨河工令已签");}
        }
        for (k,v) in &b.builds {
            let r=v.last().unwrap();
            if r.owner!=gov || r.load==0 || !b.clear(k,&self.ledger){continue;}
            let site=&self.road_sites()[k];
            if r.proof() {
                out.installed(TOPIC,r.day,self.road_name(site),format!("核准单车总重{}吨",r.load/1000));
                if let Some(w)=self.finance.roads.contracts.get(k).and_then(|v|v.first())
                    .filter(|w|w.owner==gov && w.finished(site) && w.clean(&self.ledger,k)) {
                    out.used(TOPIC,w.shifts.last().unwrap().day,self.road_name(site),1,"座接入公路的桥梁");
                }
            } else {out.signed(TOPIC,r.day,self.road_name(site),"桥体在建，尚未验收");}
        }
    }
    pub(in crate::formal_bootstrap::finance::corridor_works::roads) fn validate_bridges(&self,book:&Book,
        crew:&mut BTreeSet<(String,i64)>)->io::Result<()> {
        let bad=||invalid("桥位、勘测、施工工料、限重验收或路桥接入记录不符");
        let b=&book.bridges;
        let now=self.clock.current_day();
        let mut live=BTreeMap::new();
        for (key,name,limit) in self.transport.paid_bridges() {
            if live.insert(key,(name,limit)).is_some(){return Err(bad());}
        }
        for (key,p) in &b.orders {
            let prior=b.prior(key);
            if p.at>=2 || !(0..=now).contains(&p.issued) || now-p.issued>28 || !(1..=MAX_AMOUNT).contains(&p.limit)
                || self.political_organization(&p.owner).is_none() || !self.road_sites().get(key).is_some_and(|s|s.span_mm.is_some())
                || prior.is_some()!=(p.load>0) || p.load>0 && (!CLASSES.contains(&p.load) || !self.technology_known_by(&p.owner,TOPIC,p.issued))
                || prior.is_some_and(|r|r.proof() || r.at!=p.at || r.owner!=p.owner || r.load!=0 && r.load!=p.load) {return Err(bad());}
        }
        for (k,rows) in &b.builds {
            let site=self.road_sites().get(k).ok_or_else(bad)?;
            let span=site.span_mm.ok_or_else(bad)?;
            let first=rows.first().ok_or_else(bad)?;
            let mut day=0;
            let mut progress=0;
            let mut done=false;
            for (i,q) in rows.iter().enumerate() {
                if done || q.hit.is_some() || q.day<=day || q.day>now || q.span!=span || q.at>=2 || q.at!=first.at
                    || q.owner!=first.owner || q.center!=first.center || q.market!=first.market || q.unit!=first.unit
                    || self.political_organization(&q.owner).is_none() || self.macro_economy.markets().get(&q.unit).is_none_or(|m|m.id!=q.market)
                    || self.macro_economy.local.get(&q.center).is_none_or(|v|v.unit!=q.unit)
                    || !(1..=1_000_000).contains(&q.rate) || !crew.insert((q.owner.clone(),q.day))
                    || crate::calendar::date_at_day(q.day-1).0<1910 || q.start!=progress || q.length>8
                    || q.hours()>64 || i==0 && (q.load!=0 || q.length!=0)
                    || i>0 && (!CLASSES.contains(&q.load) || q.load!=rows[1].load || !self.technology_known_by(&q.owner,TOPIC,q.day-1))
                    || progress+q.length>span.div_ceil(1000) || q.proof() && (progress!=span.div_ceil(1000) || q.day-day<CURE)
                    || q.prices.len()!=q.lots().len(){return Err(bad());}
                let total=q.total().ok_or_else(bad)?;
                if q.permit.is_some_and(|(d,n)|d<0 || d>=q.day || q.day-d>28 || n<total || n>MAX_AMOUNT
                    || q.load>0 && !self.technology_known_by(&q.owner,TOPIC,d)) {return Err(bad());}
                let batch=q.batch(k);
                let payer=format!("account:treasury:{}",q.owner);
                let worker=self.ledger.opening_class_account(&q.center,0)?;
                let seller=Ledger::market_account_id(&q.market);
                let pay=format!("{batch}:wage");
                if !self.ledger.has_payment_batch(&batch) || self.ledger.payment_minute(&pay)!=Some(q.day*DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,i64::from(q.hours())*q.rate,"wage",k)
                    || q.lots().into_iter().zip(&q.prices).any(|((g,_),&amount)|{
                        let line=format!("{batch}:{g}");
                        self.ledger.payment_minute(&line)!=Some(q.day*DAY) || !self.ledger.has_payment(&line,&payer,&seller,amount,"goods",g)
                    }) {return Err(bad());}
                progress+=q.length;
                done=q.proof();
                day=q.day;
            }
        }
        for (key,rows) in &book.contracts {
            let s=self.road_sites().get(key).ok_or_else(bad)?;
            if s.span_mm.is_none(){continue;}
            let w=rows.first().ok_or_else(bad)?;
            let load=b.certified(key,&w.owner,w.shifts.first().ok_or_else(bad)?.day-1).ok_or_else(bad)?;
            if w.finished(s) && live.remove(key.as_str()).is_none_or(|(name,n)|name!=id(key) || load!=n) {return Err(bad());}
        }
        if !live.is_empty(){return Err(bad());}
        self.validate_bridge_damage(book,crew)?;
        Ok(())
    }
}
