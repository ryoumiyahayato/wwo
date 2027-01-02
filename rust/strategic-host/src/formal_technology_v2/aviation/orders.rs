use super::*;

impl Location{
    fn fuel_label(&self)->&'static str{if self.petrol{"炼厂汽油"}else{"通用动力油"}}
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn engine_field_need(&self,owner:&str)->bool{
        let day=self.clock.current_day();
        if self.clock.current_date().year<1903 || self.technology_known_by(owner,"internal_combustion",day){return false;}
        self.enterprises.industry_daily_batches.iter().any(|(f,n)|{
            if *n<=0{return false;}
            let Some(line)=self.enterprises.lines.get(f) else{return false};
            let p=&line.plant;
            if p.recipe!="machine_works" || self.supply_controller(p.district_id)!=Some(owner)
                || self.truck_shift(p,day as u32).is_none_or(|id|self.ledger.disputed(&id)){return false;}
            let Ok(Some(s))=self.air_location(f,day+1,false) else{return false};
            s.owner==owner && self.air_quote(&s,Survey,day+1,false).is_some() && self.air_quote(&s,Exam,day+1,false).is_some()
        })
    }
    pub(in crate::formal_bootstrap) fn flight_topic(&self,owner:&str)->Option<&'static str>{
        self.technology_v2.air.fields.values().filter(|f|f.site.owner==owner &&
            self.supply_controller(f.site.d)==Some(owner) && f.clear(&self.ledger)).find_map(|f|{
                match f.log.iter().rev().find(|w|w.task.group()<=4)?.task{Exam=>Some(AIR),Trial(2)=>Some(SCHOOL),_=>None}
            })
    }
    pub(in crate::formal_bootstrap) fn mail_topic(&self,owner:&str)->Option<&'static str>{
        let day=self.clock.current_day();
        if self.clock.current_date().year<1918{return None;}
        if self.clock.current_date().year>=1945 && !self.technology_known_by(owner,foreign::control::ATC,day)
            && self.aviation_control_record(owner,day,true){return Some(foreign::control::ATC);}
        if self.postal_trial_record(owner,day,true){
            if !self.technology_known_by(owner,civil::MAIL,day){return Some(civil::MAIL);}
            if self.clock.current_date().year>=1930 && !self.technology_known_by(owner,foreign::AGREEMENT,day){
                return Some(foreign::AGREEMENT);
            }
        }
        for f in self.technology_v2.air.fields.values().filter(|f|f.site.owner==owner && f.flew()){
            let Some((d,rows))=self.civil_demand(f,day+1) else{continue};
            if rows.is_empty() || !f.clear(&self.ledger){continue;}
            if !self.technology_known_by(owner,civil::MAIL,day){return Some(civil::MAIL);}
            if f.has_job(Job::Build(1,18)) && (d.km>90 || rows.len()>2) && !self.technology_known_by(owner,civil::NAV,day){
                return Some(civil::NAV);
            }
            if rows.len()>2 && f.has_job(Job::File) && f.log.iter().any(|w|w.civil.as_ref().is_some_and(|q|q.bags.len()>=2))
                && self.local_utility_shift(&f.site.center,day){return Some(civil::CONTROL);}
        }
        None
    }
    pub(super) fn air_authorized(&self,s:&Location,t:Task,day:i64,cost:i64)->bool{
        let book=&self.technology_v2.air;
        let pay=format!("account:treasury:{}",s.owner);
        let cash=self.discretionary_cash(&s.owner).saturating_sub(i64::try_from(self.wages.unpaid_for(&pay)).unwrap_or(i64::MAX));
        if cost<=0 || cost>cash || self.military_pay_overdue(&s.owner)
            || self.ledger.opening_cash_available(&pay).unwrap_or(0)<cost{return false;}
        if let Civil(j)=t{
            let Some((job,q))=book.fields.get(&s.works).and_then(|f|self.civil_candidate(f,day)) else{return false};
            if j!=job || book.signed.get(&s.owner).is_some_and(|p|p.dest.as_ref()!=Some(&q.dest))
                || t.engine() && book.suppliers.get(&s.works).is_some_and(|p|p.dest.as_ref()!=Some(&q.dest)
                    || !t.lots(self,s.petrol).contains(&("machinery",p.limit))){return false;}
        }
        if t.engine(){
            let maker=self.enterprises.lines[&s.works].plant.organization();
            if (self.player_directs(&maker) || book.suppliers.contains_key(&s.works)) && book.suppliers.get(&s.works).is_none_or(|p|
                !self.player_directs(&maker) || p.site!=*s || p.through!=t.group() || p.signer!=self.player || !(1..=TERM).contains(&(day-p.day))
                || !self.org_can_borrow_or_transfer_asset(&maker,&p.signer)){return false;}
        }
        if let Some(p)=book.signed.get(&s.owner){
            let mut left=p.limit;
            if let Some(f)=book.fields.get(&s.works){
                for w in f.log.iter().rev().take_while(|w|w.day>p.day){left=left.saturating_sub(w.total());}
            }
            return p.site==*s && p.through==t.group() && p.signer==self.player && self.player_directs(&s.owner)
                && (1..=TERM).contains(&(day-p.day)) && self.public_works_authorized(&s.owner,Some(&p.signer))
                && cost<=left;
        }
        // A failed first roster allows a single automatic restart. Never
        // keep paying for partial terms after two disrupted starts.
        if book.fields.get(&s.works).is_some_and(|f|f.restart_requires_order(day,t)){return false;}
        let agent=self.player_directs(&s.owner).then_some(self.player.as_str());
        !book.cancelled.contains_key(&s.owner) && self.public_works_authorized(&s.owner,agent)
            && self.fiscal_standing(&s.owner).is_some_and(|r|!r.under_pressure) && cost<=cash/TERM
    }

    fn air_menu(&self,owner:&str)->io::Result<Vec<(String,String,Option<Permit>)>>{
        let mut rows=Vec::new();
        let a=&self.technology_v2.air;
        let now=self.clock.current_day();
        if !self.player_directs(owner) || self.clock.current_date().year<1903{return Ok(rows);}
        let gov=self.public_works_authorized(owner,Some(&self.player));
        let firm=self.organization(owner).and_then(|o|o.firm.as_deref());
        for f in a.fields.values().filter(|f|f.site.owner==owner){
            let (days,n)=f.service();
            let next=if !f.clear(&self.ledger){"原单争议"}else{f.next(now+1).map_or("训练完成",Task::name)};
            let level=if f.log.iter().any(|s|s.task==Instructor){4}else if f.log.iter().any(|s|s.task==Exam){2}else{0};
            let pause=if f.next(now+1).is_some_and(|t|f.restart_requires_order(now+1,t)){" · 两次中断，须另签"}else{""};
            if let Some(d)=f.destination(){
                let cargo=f.log.iter().rev().find_map(|w|w.civil.as_ref().filter(|v|!v.bags.is_empty()));
                let service=cargo.map_or_else(||"尚未交邮".into(),|v|format!("第{}日交{}袋，收邮费{}分",v.land/DAY,v.bags.len(),v.bags.iter().map(|a|a.fee).sum::<i64>()));
                let file=if f.has_job(Job::File){"已勘飞备案"}else{"未备案"};
                rows.push((String::new(),format!("{} → {} · {}公里 · {file} · 邮机{}架 · {service}",f.site.center,d.place,d.km,
                    [1,2].into_iter().filter(|n|f.has_job(Job::Build(*n,18))).count()),None));
            }
            rows.push((String::new(),format!("{} · {} · 机修{level}级 · 实付{}班 · 返场试飞{}次 · 连续值勤{days}/30日 · 带飞{n}/3 · {next}{pause}",
                f.site.center,f.site.fuel_label(),f.log.len(),f.log.iter().filter(|v|matches!(v.task,Trial(_))).count()),None));
        }
        if let Some(p)=a.signed.get(owner).filter(|_|gov){
            rows.push((format!("stop:{}:{}",p.site.works,p.day),format!("撤销 {} 第{}期 · 上限{}分 · 第{}日止",p.site.center,p.through,p.limit,p.day+TERM),None));
            if now-p.day<TERM{return Ok(rows);}
        }
        if let Some(p)=firm.and_then(|f|a.suppliers.get(f)){
            rows.push((format!("withdraw:{}:{}",p.site.works,p.day),format!("撤回 {} 机件供货令",p.site.center),None));
            return Ok(rows);
        }
        for (key,line) in &self.enterprises.lines{
            if line.plant.recipe!="machine_works" || if gov{self.jurisdiction_controller(line.plant.district_id)!=Some(owner)}
                else{firm!=Some(key.as_str()) || line.plant.organization()!=owner || !a.fields.contains_key(key)
                    || !self.org_can_borrow_or_transfer_asset(owner,&self.player)}{continue;}
            for petrol in [false,true]{
                let Some(s)=self.air_location(key,now+1,petrol)? else{continue};
                let first=self.air_task(&s,now+1);
                let mail=a.fields.get(key).filter(|f|gov && f.clear(&self.ledger) && !self.org_registry.allocation.stopped(owner,"machinery"))
                    .and_then(|f|self.civil_candidate(f,now+1)).map(|(j,_)|Civil(j)).filter(|t|Some(*t)!=first);
                for t in first.into_iter().chain(mail){
                let dest=if let Civil(_)=t{self.civil_candidate(&a.fields[key],now+1).map(|(_,v)|v.dest)}else{None};
                let target=dest.as_ref().map_or("",|d|d.place.as_str());
                let (cmd,limit,label)=if gov{
                    let Some(offer)=self.air_quote(&s,t,now+1,false) else{continue};
                    let limit=self.discretionary_cash(owner).min(offer.total().saturating_mul(TERM*5)).min(MAX_AMOUNT);
                    if offer.total()>limit{continue;}
                    ("order",limit,format!("签{}第{}期 · {} · {} · 下班估{}分 · 28日合计上限{}分",s.center,t.group(),t.name(),s.fuel_label(),offer.total(),limit))
                }else{
                    let Some((_,q))=t.lots(self,petrol).into_iter().find(|(g,_)|*g=="machinery") else{continue};
                    ("supply",q,format!("{} · 28日内供{}毫套机件给{} · 限当日未占用实班一次，市场交割",s.center,q,s.owner))
                };
                rows.push((format!("{cmd}:{key}:{now}:{t:?}:{petrol}:{limit}:{target}"),format!("{label} {target}"),
                    Some(Permit{site:s.clone(),signer:self.player.clone(),day:now,through:t.group(),limit,dest})));
                }
            }
        }
        Ok(rows)
    }
    pub(in crate::formal_bootstrap) fn flight_choices(&self,owner:&str)->Vec<(String,String)>{
        match self.air_menu(owner){
            Ok(rows)=>rows.into_iter().map(|(key,label,_)|(key,label))
                .chain(self.player_directs(owner).then(||self.exchange_menu(owner)).into_iter().flatten())
                .chain(self.boat_licences(owner)).collect(),
            Err(e)=>vec![(String::new(),format!("飞行场资料不可用 · {e}"))],
        }
    }
    pub(in crate::formal_bootstrap) fn sign_flight(&mut self,owner:&str,key:&str)->io::Result<()>{
        if key.starts_with("float:"){return self.sign_boat(owner,key);}
        if key.starts_with("accept:exchange:") || key.starts_with("revoke:exchange:"){return self.sign_exchange(owner,key);}
        let (_,_,p)=self.air_menu(owner)?.into_iter().find(|(k,_,_)|!key.is_empty() && key==k)
            .ok_or_else(||invalid("飞行场授权或工料已变"))?;
        let firm=self.organization(owner).and_then(|o|o.firm.clone());
        let a=&mut self.technology_v2.air;
        match p{
            Some(p) if key.starts_with("supply:")=>{a.suppliers.insert(p.site.works.clone(),p);}
            Some(p)=>{a.cancelled.remove(owner);a.signed.insert(owner.into(),p);}
            None if key.starts_with("withdraw:")=>{a.suppliers.remove(&firm.ok_or_else(||invalid("机件供方已变"))?);}
            None=>{if let Some(p)=a.signed.remove(owner){a.cancelled.insert(owner.into(),p.day);}}
        }
        Ok(())
    }
}

#[test]
fn flight_autonomy_honors_budget_order_and_withdrawal()->io::Result<()>{
    let mut w=crate::formal_bootstrap::WorldBootstrap::load()?.create_sovereign("british_isles_1900")?;
    let owner="organization:gov_british_isles_1900";
    let day=crate::calendar::year_start_day(1903)-crate::calendar::year_start_day(1900);
    w.clock.advance_minutes(day*DAY)?;
    assert!(w.player_directs(owner));
    let payer=w.ledger.default_account(owner).unwrap().account_id.to_owned();
    let source=w.ledger.cash_accounts().filter(|(_,role,n)|*role=="r1_cohort" && *n>=10_000_000)
        .max_by_key(|(_,_,n)|*n).unwrap().0.to_owned();
    w.ledger.transfer("fixture:flight:cash",&source,&payer,10_000_000,day*DAY,"service_fee",owner)?;
    // Isolate authority from terrain, material availability and payroll.
    let site=Location{owner:owner.into(),works:"fixture".into(),center:String::new(),market:String::new(),
        d:AdminId::from_pixel(1).unwrap(),pool:String::new(),strip:[[0;2];2],petrol:false};
    assert!(w.air_authorized(&site,Survey,day+1,1));
    assert!(!w.air_authorized(&site,Survey,day+1,w.discretionary_cash(owner)/TERM+1));
    w.technology_v2.air.signed.insert(owner.into(),Permit{site:site.clone(),day,signer:w.player.clone(),
        through:1,limit:1,dest:None});
    assert!(!w.air_authorized(&site,Survey,day+1,2));
    assert!(!w.air_authorized(&site,Frame(2),day+1,1));
    w.sign_flight(owner,&format!("stop:fixture:{day}"))?;
    w.technology_v2.air=serde_json::from_value(serde_json::to_value(&w.technology_v2.air)?)?;
    assert!(!w.technology_v2.air.empty());
    w.reserve_flights(day+TERM,&mut BTreeMap::new())?;
    assert!(!w.air_authorized(&site,Survey,day+TERM,1));
    w.reserve_flights(day+TERM+1,&mut BTreeMap::new())?;
    assert!(w.air_authorized(&site,Survey,day+TERM+1,1));
    Ok(())
}
