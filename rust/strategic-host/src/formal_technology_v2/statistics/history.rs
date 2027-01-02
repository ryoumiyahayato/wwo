use super::*;

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn statistics_receipts(&self)->impl Iterator<Item=String>+'_{
        self.technology_v2.statistics.bureaus.iter().flat_map(|(o,b)|b.computer.jobs().map(move|j|batch(o,j.day))
            .chain(b.queue.iter().flat_map(move|f|f.rows.iter().map(move|r|r.receipt(o,f))
                .chain(f.work.iter().map(move|w|batch(o,w.day)))
                .chain(f.machine.iter().map(move|j|batch(o,j.day))))))
    }
    pub(in crate::formal_bootstrap) fn validate_statistics(&self)->io::Result<()>{
        let now=self.clock.current_day();
        let l=&self.ledger;
        let bad=||invalid("统计局原报表、录入、核算班签署或支付凭据不符");
        let mut used=BTreeSet::new();
        for (o,b) in &self.technology_v2.statistics.bureaus{
            let s=&b.site;
            if self.political_organization(o).is_none() || self.administration().get(s.d).is_none() || s.pool.is_empty()
                || self.macro_economy.markets().get(&s.unit).is_none_or(|m|m.id!=s.market)
                || !self.macro_economy.local.contains_key(&s.center)
                || b.queue.windows(2).any(|p|p[1].filed.saturating_sub(p[0].filed)<TERM)
                || b.birth_study.is_some_and(|d|!b.queue.iter().any(|f|f.filed==d && f.cross_district()))
                || b.stop && b.permit.is_some(){return Err(bad());}
            let payer=format!("account:treasury:{o}");
            let worker=l.opening_class_account(&s.center,0)?;
            let seller=Ledger::market_account_id(&s.market);
            let valid=|p:&Permit|p.day>=p.filed && p.day<=now && self.person_profile(&p.signer).is_ok()
                && (1..=MAX_AMOUNT).contains(&p.limit);
            if b.permit.as_ref().is_some_and(|p|!valid(p) || now-p.day>TERM
                || !b.queue.iter().any(|f|f.filed==p.filed && !f.finished())){return Err(bad());}
            let mut last=0;
            for f in &b.queue{
                if !(1..=now).contains(&f.filed) || now-f.filed>KEEP && !b.pinned(f) || !(4..=MAX_ROWS).contains(&f.rows.len())
                    || !HOUSING_GOODS.contains(&f.good.as_str()) || !self.technology_known_by(o,TAB,f.filed-1)
                    || f.rows.windows(2).any(|p|p[0].center>=p[1].center)
                    || f.rows.iter().any(|r|!r.valid(f.band) || !r.paid(l,o,f,s))
                    || !self.valid_birth_returns(o,f,now)
                    || f.applied.is_some_and(|d|d>now || !f.finished() || f.closed().is_none_or(|t|t>=d))
                    || f.work.len()>f.required(){return Err(bad());}
                let mut paid=BTreeMap::new();
                for (i,w) in f.work.iter().enumerate(){
                    if w.day<=last || w.day<=f.filed || w.day>now || !used.insert((&s.pool,w.day))
                        || !(1..=1_000_000).contains(&w.rate) || !(1..=MAX_AMOUNT).contains(&w.paper){return Err(bad());}
                    let id=batch(o,w.day);
                    let pay=format!("{id}:pay");
                    let paper=format!("{id}:paper");
                    if !l.has_payment_batch(&id) || l.payment_minute(&pay)!=Some(w.day*MINUTES_PER_DAY)
                        || l.payment_minute(&paper)!=Some(w.day*MINUTES_PER_DAY)
                        || !l.has_payment(&pay,&payer,&worker,w.rate*16,"wage",&f.stamp(o,s,i))
                        || !l.has_payment(&paper,&payer,&seller,w.paper,"goods","paper"){return Err(bad());}
                    if let Some(p)=&w.permit{
                        if !valid(p) || p.entry_only && i>=f.entry() || p.filed!=f.filed || !(1..=TERM).contains(&(w.day-p.day)){return Err(bad());}
                        let amount=paid.entry(p.day).or_insert(0i64);
                        *amount=amount.checked_add(w.rate*16).and_then(|n|n.checked_add(w.paper)).ok_or_else(bad)?;
                        if *amount>p.limit{return Err(bad());}
                    }
                    last=w.day;
                }
                if let Some(j)=&f.machine{last=j.day;}
            }
            self.validate_machine(o,b,&mut used)?;
        }
        Ok(())
    }
}
