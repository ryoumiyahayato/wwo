use super::*;

impl Exchange{
    pub(super) fn receipts(&self)->Vec<String>{
        let b=self.batch();
        let mut ids=Vec::new();
        for (i,a) in self.terms.bags.iter().enumerate(){
            ids.extend([a.print_receipt(),format!("{b}:pay:{i}"),format!("{b}:copy:{i}"),format!("{b}:post:{i}")]);
        }
        if self.oil.is_some(){ids.push(format!("{b}:oil"));}
        if let Some(d)=&self.duty{
            ids.push(format!("{b}:standby"));
            ids.extend((0..d.tower.len()).map(|i|format!("{b}:tower:{i}")));
        }
        ids.extend((0..self.costs.len()).map(|i|format!("{b}:{i}")));
        ids
    }
}
impl InitialWorld{
    pub(in super::super) fn foreign_post_receipts(&self)->impl Iterator<Item=String>+'_{
        self.technology_v2.air.foreign.paid.iter().flat_map(Exchange::receipts)
    }
    pub(in super::super) fn active_foreign_copies(&self)->impl Iterator<Item=(&MailBag,&str,String)>+'_{
        let now=self.clock.snapshot().total_minutes;
        self.technology_v2.air.foreign.paid.iter().rev().take_while(move|q|q.day*DAY>now-7*DAY).flat_map(move|q|{
            q.terms.bags.iter().zip(&q.terms.sites).filter(move|(a,_)|a.issue<=now && now-a.issue<7*DAY)
                .map(move|(a,s)|(a,s.center.strip_prefix("market:center:").unwrap_or(""),q.batch()))
        })
    }
    pub(in super::super) fn current_foreign_copy(&self,id:&str)->Option<(&MailBag,String,usize)>{
        let now=self.clock.snapshot().total_minutes;
        self.technology_v2.air.foreign.paid.iter().rev().take_while(|q|q.day*DAY>now-7*DAY).find_map(|q|{
            let (i,a)=q.terms.bags.iter().enumerate().find(|(_,a)|a.reader_org==id && a.issue<=now && now-a.issue<7*DAY)?;
            Some((a,q.batch(),i))
        })
    }
    pub(in super::super) fn foreign_mentors(&self,pool:&str,day:i64)->u64{
        self.technology_v2.air.foreign.paid.iter().rev().take_while(|q|q.day==day)
            .flat_map(Exchange::crews).filter(|(p,_)|p.as_str()==pool).map(|(_,c)|c[2] as u64).sum()
    }
    pub(in super::super) fn foreign_slot(&self,works:&str,day:i64)->bool{
        let paid=&self.technology_v2.air.foreign.paid;
        paid[paid.partition_point(|q|q.day<day)..].iter().take_while(|q|q.day==day)
            .any(|q|q.terms.sites.iter().any(|s|s.works==works))
    }
    pub(in crate::formal_bootstrap) fn postal_trial_record(&self,owner:&str,day:i64,live:bool)->bool{
        self.technology_v2.air.foreign.paid.iter().rev().any(|q|{
            let m=&q.terms;
            !m.common && q.day<=day && day-q.day<=365 && m.position(owner).is_some()
                && (!live || q.receipts().iter().all(|id|!self.ledger.disputed(id)) &&
                    m.sites.iter().all(|s|self.jurisdiction_controller(s.d)==Some(&s.owner)))
        })
    }
    pub(in super::super) fn postal_agreement_adoption(&self,gov:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let book=&self.technology_v2.air.foreign;
        for m in book.offers.iter().filter(|m|m.common){
            if let Some(i)=m.position(gov){
                if let Some(p)=&m.signed[i]{out.signed(AGREEMENT,p.day,&m.sites[i].center,"跨境共同邮资单");}
            }
        }
        if let Some(q)=book.paid.iter().rev().find(|q|q.terms.common && q.terms.position(gov).is_some()
            && q.receipts().iter().all(|id|!self.ledger.disputed(id))){
            let m=&q.terms;
            out.used(AGREEMENT,q.day,&format!("{} ⇄ {} · 每袋{}分",m.sites[0].center,m.sites[1].center,m.bags[0].fee),2,"袋免逐票候转");
        }
    }

    fn valid_manifest(&self,m:&Manifest,day:i64,paid:bool)->bool{
        let [s,r]=&m.sites;
        if !(1..=day).contains(&m.opened) || s.owner==r.owner || s.center==r.center
            || !m.active(day) || !(1..=180).contains(&m.km)
            || m.km!=distance_km(site::point(s.strip[0]),site::point(r.strip[0])).ceil() as u16
            || m.rates.iter().any(|v|!(1..=1_000_000).contains(v))
            || !self.valid_clearance(m,day,paid) || m.bags[0].reader_org==m.bags[1].reader_org{return false;}
        for i in 0..2{
            let t=&m.sites[i];
            let a=&m.bags[i];
            let Some(f)=self.technology_v2.air.fields.get(&t.works) else{return false};
            let has=|task|f.log.iter().any(|w|w.day<=m.opened && w.task==task);
            if f.site!=*t || !has(Trial(2)) || i==0 && (!has(Civil(Job::Build(1,18))) || m.km>90 && !has(Civil(Job::File)))
                || paid && (!t.flyable(day) || (m.control.is_none() || i==1) && f.log.binary_search_by_key(&day,|w|w.day).is_ok())
                || m.common && !self.technology_known_by(&t.owner,AGREEMENT,m.opened)
                || m.sites[1-i].center.strip_prefix("market:center:")!=Some(a.address.as_str())
                || a.price<=0 || a.offset<=0 || a.signer.is_empty() || a.reader.is_empty() || a.reader_org.is_empty()
                || a.fee!=(if m.common{(m.rates[0]+m.rates[1]+1)/2}else{m.rates[i]})
                || self.ledger.payment_minute(&a.print_receipt())!=Some(a.issue){return false;}
            if let Some(o)=&m.signed[i]{
                if !(m.opened..=day).contains(&o.day) || !(1..=MAX_AMOUNT).contains(&o.cap)
                    || o.signer.as_ref().is_some_and(String::is_empty){return false;}
            }else if paid{return false;}
        }
        !paid || m.due().is_some_and(|d|d<=day)
    }

    pub(in super::super) fn validate_air_exchange(&self,copies:&mut BTreeSet<(u64,i64,i64)>)->io::Result<()>{
        let a=&self.technology_v2.air.foreign;
        let now=self.clock.current_day();
        let mut last=0;
        let mut slots=BTreeSet::new();
        let mut readers=BTreeMap::new();
        for q in &a.paid{
            let m=&q.terms;
            let s=&m.sites[0];
            let b=q.batch();
            let oil=format!("{b}:oil");
            if !(last..=now).contains(&q.day) || !self.valid_manifest(m,q.day,true) || q.movements!=m.movements(q.day)
                || q.wages.iter().any(|v|!(1..=1_000_000).contains(v))
                || m.sites.iter().enumerate().any(|(i,s)|!slots.insert((&s.works,q.day)) || q.charge(i)>m.signed[i].as_ref().unwrap().cap)
                || m.bags.iter().any(|v|!copies.insert((v.publication,v.issue,v.offset))
                    || readers.insert(&v.reader_org,q.day).is_some_and(|d|q.day-d<7))
                || !q.valid_tower(self) || q.costs.len()!=m.departure_lots(self).len() || q.costs.iter().any(|v|!(1..=MAX_AMOUNT/16).contains(v))
                || q.oil.is_some()!=s.petrol || q.oil.as_ref().is_some_and(|(a,r,n)|!(1..=MAX_AMOUNT/16).contains(n)
                    || !self.valid_petrol_delivery(&s.center,m.task().fuel(),a,&oil,r))
                || !self.ledger.has_payment_batch(&b) || q.postings(self)?.iter().any(|p|self.ledger.payment_minute(&p.id)!=Some(q.day*DAY)
                    || !self.ledger.has_payment(&p.id,&p.from,&p.to,p.amount,p.kind,&p.reference)){
                return Err(invalid("跨境航邮两局签单、交邮频次或付款不符"));
            }
            last=q.day;
        }
        self.validate_postal_practice()?;
        let mut pending=BTreeSet::new();
        for m in &a.offers{
            if !self.valid_manifest(m,now,false) || m.sites.iter().any(|s|!pending.insert(&s.works)){
                return Err(invalid("跨境航邮待办单不符"));
            }
        }
        Ok(())
    }
}
