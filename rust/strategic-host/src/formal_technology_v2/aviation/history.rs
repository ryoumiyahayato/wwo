use super::*;
use crate::resource_geography::agriculture::CellId;

impl Permit{
    fn valid(&self,s:&Location,t:Task,day:i64)->bool{
        self.site==*s && self.through==t.group() && !self.signer.is_empty() && self.day>=0 &&
            self.day<day && day-self.day<=TERM && (1..=MAX_AMOUNT).contains(&self.limit)
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn flight_receipts(&self)->impl Iterator<Item=String>+'_{
        self.technology_v2.air.fields.values().flat_map(|f|f.log.iter().flat_map(move|w|{
            let b=f.site.batch(w.day);
            let mut ids=Vec::new();
            if let Some(v)=&w.civil{
                if v.wage(w.task)>0{ids.push(format!("{b}:ground"));}
                for (i,a) in v.bags.iter().enumerate(){
                    ids.extend([a.print_receipt(),format!("{b}:copy:{i}"),format!("{b}:post:{i}")]);
                }
            }
            std::iter::once(format!("{b}:pay")).chain(w.source.clone()).chain(w.oil.as_ref().map(|_|format!("{b}:oil")))
                .chain(ids)
                .chain((0..w.costs.len()).map(move |i|format!("{b}:{i}")))
        })).chain(self.foreign_post_receipts()).chain(self.boat_receipts())
    }

    pub(in crate::formal_bootstrap) fn validate_aircraft_issues<'a>(&'a self,trucks:&BTreeSet<(Option<&str>,u32)>,
        slots:&mut BTreeMap<(&'a str,i64),String>)->io::Result<()>{
        let now=self.clock.current_day();
        let book=&self.technology_v2.air;
        let mut districts=BTreeSet::new();
        let mut cells=std::collections::HashSet::new();
        let mut centers=BTreeSet::new();
        let mut roster=BTreeSet::new();
        let mut copies=BTreeSet::new();
        for (key,f) in &book.fields{
            let s=&f.site;
            if key!=&s.works || f.log.is_empty() || s.pool.is_empty() || !centers.insert(&s.center)
                || !districts.insert(s.d) || !cells.insert(CellId::at(site::point(s.strip[0])))
                || self.air_strip(&s.center,s.d)?!=Some(s.strip) || self.administration().get(s.d).is_none()
                || !self.macro_economy.markets().values().any(|m|m.id==s.market){
                return Err(invalid("飞行场或土地区位无效"));
            }
            let p=self.funded_site_base(key).filter(|p|p.recipe=="machine_works" && p.district_id==s.d)
                .ok_or_else(||invalid("航空机件原厂不符"))?;
            let payer=format!("account:treasury:{}",s.owner);
            let worker=self.ledger.opening_class_account(&s.center,0)?;
            let seller=Ledger::market_account_id(&s.market);
            let mut prior=Field{site:s.clone(),log:Vec::new()};
            for w in &f.log{
                let t=w.task;
                let day=w.day;
                if !(1..=now).contains(&day) || !roster.insert((&s.owner,day))
                    || !(1..=1_000_000).contains(&w.rate) || crate::calendar::date_at_day(day-1).0<1903
                    || !self.technology_known_by(&s.owner,"internal_combustion",day-1)
                    || t.group()>=2 && !self.technology_known_by(&s.owner,AIR,day-1)
                    || matches!(t.group(),3|4) && !self.technology_known_by(&s.owner,SCHOOL,day-1)
                    || t.airborne() && !s.flyable(day) || w.flight!=s.sortie(day,t){
                    return Err(invalid("飞行场工序、专业考核或返场不符"));
                }
                let b=s.batch(day);
                let mut reference=s.reference(t);
                match (t,&w.civil){
                    (Civil(j),Some(v))=>{
                        let g=&v.dest.ground;
                        if !v.valid(self,&prior,j,day,w.rate)? || j==Job::Select &&
                            (!districts.insert(g.d) || !cells.insert(CellId::at(site::point(g.strip[0]))))
                            || v.bags.iter().any(|a|!copies.insert((a.publication,a.issue,a.offset))){
                            return Err(invalid("航邮机件、航程或收件不符"));
                        }
                        reference+=&v.reference(t);
                    }
                    (_,None) if prior.next(day)==Some(t)=>{},
                    _=>return Err(invalid("飞行场工序失序")),
                }
                let pay=format!("{b}:pay");
                let lots=t.lots(self,s.petrol);
                if !self.ledger.has_payment_batch(&b) || self.ledger.payment_minute(&pay)!=Some(day*DAY)
                    || !self.ledger.has_payment(&pay,&payer,&worker,t.hours()*w.rate,"wage",&reference)
                    || w.costs.len()!=lots.len() || lots.iter().zip(&w.costs).enumerate().any(|(i,((g,_),&n))|{
                        let id=format!("{b}:{i}");
                        !(1..=MAX_AMOUNT/16).contains(&n) || self.ledger.payment_minute(&id)!=Some(day*DAY)
                            || !self.ledger.has_payment(&id,&payer,&seller,n,"goods",g)
                    }){return Err(invalid("飞行场原料或工资结算不符"));}
                if w.source.is_some()!=t.engine() || w.source.as_ref().is_some_and(|id|{
                    trucks.contains(&(Some(key.as_str()),day as u32)) || slots.insert((key,day),b.clone()).is_some()
                        || !tariff_shift_present(&self.ledger,p,day as u32,id)
                }){return Err(invalid("航空机件缺原班或重复使用"));}
                let oil=format!("{b}:oil");
                if w.oil.is_some()!=(s.petrol && t.fuel()>0) || w.oil.as_ref().is_some_and(|(a,r,n)|
                    !(1..=MAX_AMOUNT/16).contains(n) || self.ledger.payment_minute(&oil)!=Some(day*DAY)
                    || !self.ledger.has_payment(&oil,&payer,a,*n,"goods",r)
                    || !self.valid_petrol_delivery(&s.center,t.fuel(),a,&oil,r)){
                    return Err(invalid("飞行场油种、油量或批号不符"));
                }
                if [&w.permit,&w.supply].into_iter().flatten().any(|p|p.dest.as_ref()!=w.civil.as_ref().map(|v|&v.dest))
                    || w.permit.as_ref().is_some_and(|o|!o.valid(s,t,day) ||
                    prior.log.iter().rev().take_while(|v|v.day>o.day).fold(w.total(),|v,r|v.saturating_add(r.total()))>o.limit)
                    || w.supply.as_ref().is_some_and(|o|!o.valid(s,t,day) || !lots.contains(&("machinery",o.limit))){
                    return Err(invalid("飞行场工单超过已签额度"));
                }
                prior.log.push(w.clone());
            }
        }
        self.validate_fighter_issues(trucks,slots)?;
        self.validate_boats(trucks,slots)?;
        self.validate_air_exchange(&mut copies)?;
        for (o,&start) in &book.cancelled{
            if book.signed.contains_key(o) || self.political_organization(o).is_none()
                || !(0..=now).contains(&start) || now-start>TERM || crate::calendar::date_at_day(start).0<1903{
                return Err(invalid("飞行场撤单期限或政府不符"));
            }
        }
        for (supplier,key,o) in book.signed.iter().map(|(k,o)|(false,k,o)).chain(book.suppliers.iter().map(|(k,o)|(true,k,o))){
            let s=&o.site;
            let t=book.fields.get(&s.works).map_or(Some(Survey),|f|f.next(now+1));
            if key!=if supplier{&s.works}else{&s.owner} || o.signer.is_empty() || !(0..=now).contains(&o.day)
                || now-o.day>TERM || !(1..=MAX_AMOUNT).contains(&o.limit) || self.air_strip(&s.center,s.d)?!=Some(s.strip)
                || self.funded_site_base(&s.works).is_none_or(|p|p.district_id!=s.d || p.recipe!="machine_works")
                || book.fields.get(&s.works).is_some_and(|f|f.site!=*s)
                || if let Some(d)=&o.dest{
                    !(5..=9).contains(&o.through) || book.fields.get(&s.works).is_none_or(|f|!f.flew() || f.destination().is_some_and(|p|p!=d))
                        || self.air_strip(&format!("market:center:{}",d.place),d.ground.d)?!=Some(d.ground.strip)
                        || supplier && !matches!((o.through,o.limit),(6,80)|(9,60|80))
                }else{t.is_none_or(|t|t.group()!=o.through || supplier && !t.lots(self,s.petrol).contains(&("machinery",o.limit)))}{
                return Err(invalid("飞行场在途签令不符"));
            }
        }
        Ok(())
    }
}
