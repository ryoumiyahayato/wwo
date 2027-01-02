use super::*;
const HOURS:i64=16;
const PAPER:&str="paper";

fn statistical_roster(adults: i64, certified: i64, hours: f64) -> bool {
    adults >= 2 && certified >= 2 && hours.is_finite() && hours >= HOURS as f64
}

// At industrial close, convert the remaining hours to hours used. After the
// other settlements, deduct that same amount from the updated civil budget.
fn shift_difference(hours: &mut BTreeMap<String, f64>, budget: impl Fn(&str) -> f64) {
    for (center, h) in hours { *h = budget(center) - *h; }
}

#[cfg(test)]
#[test]
fn joint_reservations_and_tail_hours() {
    use crate::formal_bootstrap::industrial_settlement::reserve_shift_post;
    for (mut adults, municipal) in [(1, false), (2, true)] {
        assert!(reserve_shift_post(&mut adults));
        assert_eq!(reserve_shift_post(&mut adults), municipal);
        assert_eq!(adults, 0);
    }
    // Eight hours already used by industry. Halles takes another eight
    // from both budgets. Releasing a later reservation returns eight.
    let mut hours = BTreeMap::from([(String::from("Paris"), 16.0 - 8.0)]);
    shift_difference(&mut hours, |_| 24.0 - 8.0);
    assert_eq!(hours["Paris"], 8.0);
    let mut unchanged = hours.clone();
    shift_difference(&mut unchanged, |_| 16.0);
    assert!(!statistical_roster(2, 2, unchanged["Paris"]));
    shift_difference(&mut hours, |_| 16.0 + 8.0);
    assert_eq!(hours["Paris"], 16.0);
    assert!(statistical_roster(2, 2, hours["Paris"]));
    assert!(!statistical_roster(1, 2, hours["Paris"]));
    assert!(!statistical_roster(2, 1, hours["Paris"]));
}

impl Bureau {
    pub(super) fn front(&self,day:i64)->Option<&File>{
        self.queue.iter().find(|f|!f.finished() && (1..=KEEP).contains(&(day-f.filed)))
    }
    fn signed(&self,f:&File,day:i64)->Option<&Permit>{
        self.permit.as_ref().filter(|p|p.filed==f.filed && (1..=TERM).contains(&(day-p.day)))
    }
}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn statistics_choices(&self,o:&str)->Vec<(String,String)>{
        let Some(b)=self.technology_v2.statistics.bureaus.get(o) else{return Vec::new()};
        if !self.player_directs(o) || !self.public_works_authorized(o,Some(&self.player)){return Vec::new();}
        let d=self.clock.current_day();
        let mut v=vec![(if b.stop{"resume"}else{"stop"}.into(),if b.stop{"恢复接收统计委托，另签才付款"}else{"暂停统计委托并撤销未用额度"}.into())];
        if b.stop{return v;}
        for f in &b.queue{
            let n=f.work.len();
            let phase=if f.machine.is_some(){"机器核清"}else if f.finished(){"已核清"}else if d-f.filed>KEEP{"试研存档"}else if n>=f.entry(){"人工复核"}else{"待录入"};
            v.push((String::new(),format!("{} · 第{}日报 · {}处同档{}原单与劳动实收 · {phase} {n}/{}班 · 最迟第{}日失效",
                b.site.center,f.filed,f.rows.len(),f.good,f.required(),f.filed+KEEP)));
        }
        self.machine_choices(o,b,d,&mut v);
        if b.computer.permit.is_some(){return v;}
        if let Some(f)=b.front(d+1){
            if let Some((rate,paper))=self.statistics_quote(o,b,f,d+1){
                let cost=rate*HOURS+paper;
                if f.work.len()<f.entry(){
                    if let Some(limit)=cost.checked_mul((f.entry()-f.work.len()) as i64).filter(|n|*n<=MAX_AMOUNT){
                        v.push((format!("entry:{}:{limit}",f.filed),format!("仅签第{}日报表录入 · 28日内总额上限{limit}分，录完停付，另签核算",f.filed)));
                    }
                }
                let steps=(f.required()-f.work.len()).min(TERM as usize);
                if let Some(limit)=cost.checked_mul(steps as i64).filter(|n|*n<=MAX_AMOUNT){
                    v.push((format!("{}:{limit}",f.filed),format!("签第{}日统计委托 · 28日内总额上限{limit}分 · 每班2人各8小时、纸1千分单位。相邻两期同档住房人均用料都偏低且持续高负担或低收入，限调一次，最多5%。",f.filed)));
                }
            }
        }
        v
    }
    pub(in crate::formal_bootstrap) fn sign_statistics(&mut self,o:&str,key:&str)->io::Result<()>{
        if key.is_empty() || !self.statistics_choices(o).iter().any(|(k,_)|k==key){return Err(invalid("统计委托条件已变"));}
        if key.starts_with("machine:"){self.order_machine(o);return Ok(());}
        let b=self.technology_v2.statistics.bureaus.get_mut(o).unwrap();
        if matches!(key,"stop"|"resume"){b.stop=key=="stop";b.permit=None;b.computer.permit=None;}
        else if key=="cancel-machine"{b.computer.permit=None;}
        else{
            let (f,n)=key.trim_start_matches("entry:").split_once(':').unwrap();
            b.permit=Some(Permit{signer:self.player.clone(),day:self.clock.current_day(),filed:f.parse().unwrap(),limit:n.parse().unwrap(),entry_only:key.starts_with("entry:")});
        }
        Ok(())
    }
    // Leave engineering graduates for their assigned technical posts.
    pub(super) fn clerks(&self,pool:&str,day:i64)->bool{
        let [trained,engineers,_]=self.population.school_qualifications(pool);
        let absent=self.migration_reserved_at(pool).saturating_add(self.population.industrial_school_claims(pool,day))
            .saturating_add(self.research_post(pool,day));
        if trained.saturating_sub(engineers).saturating_sub(absent)<2{return false;}
        let mut adults=0_u64;
        for (cohort,def,n) in self.population.cohorts_in(pool){
            if self.population.cohort_age_at(cohort,def,self.clock)
                .is_some_and(|a|a.youngest>=18 && a.oldest.is_some_and(|v|v<=64)){
                adults+=n.saturating_sub(self.service.cohort_serving(pool,cohort));
            }
        }
        adults.saturating_sub(absent).saturating_sub(engineers)>=2
    }
    pub(super) fn find_bureau(&self,f:&File,unit:&str,day:i64)->Option<Site>{
        let book=self.administrative_market_book()?;
        let market=&self.macro_economy.markets().get(unit)?.id;
        let mut rows=f.rows.iter().collect::<Vec<_>>();
        rows.sort_by_key(|r|std::cmp::Reverse(r.background));
        for r in rows{
            if self.macro_economy.construction_input_quote(unit,&r.center,PAPER,1).is_err(){continue;}
            for (pool,center) in &book.pool_markets{
                if center!=&r.center || !self.clerks(pool,day) || book.portions(pool,center,1).len()!=1{continue;}
                let Some(d)=book.fixed_residence_district(pool) else{continue};
                if book.districts.get(&d).is_none_or(|(c,_)|c!=center){continue;}
                return Some(Site{d,pool:pool.clone(),center:center.clone(),unit:unit.into(),market:market.clone()});
            }
        }
        None
    }
    pub(super) fn statistics_right(&self,o:&str,s:&Site)->bool{
        self.fiscal_district_owner(s.d)==Some(o) && self.administration().get(s.d).is_some_and(|a|
            !a.contested && a.controlling_government_org_id.as_deref()==Some(o))
            && self.administrative_market_book().is_some_and(|m|m.pool_markets.get(&s.pool)==Some(&s.center)
                && m.fixed_residence_district(&s.pool)==Some(s.d) && m.districts.get(&s.d).is_some_and(|r|r.0==s.center))
            && self.macro_economy.local.get(&s.center).is_some_and(|n|n.unit==s.unit)
            && self.macro_economy.markets().get(&s.unit).is_some_and(|m|m.id==s.market)
    }
    pub(super) fn statistics_quote(&self,o:&str,b:&Bureau,f:&File,day:i64)->Option<(i64,i64)>{
        let s=&b.site;
        if b.stop || self.org_registry.allocation.stopped(o,"housing") || self.org_registry.allocation.stopped(o,PAPER)
            || self.military_pay_overdue(o) || !self.statistics_right(o,s) || !self.clerks(&s.pool,day)
            || !f.clear(&self.ledger,o) || !f.valid_places(self,o,&s.unit){return None;}
        let rate=self.macro_economy.local.get(&s.center)?.paid_sector_work(day*MINUTES_PER_DAY)[1].0
            .filter(|v|(1..=1_000_000).contains(v))?;
        let paper=self.macro_economy.construction_input_quote(&s.unit,&s.center,PAPER,1).ok()?;
        let total=paper.checked_add(HOURS*rate)?;
        let payer=format!("account:treasury:{o}");
        let available=self.discretionary_cash(o).saturating_sub(i64::try_from(self.wages.unpaid_for(&payer)).ok()?)
            .min(self.ledger.opening_cash_available(&payer).ok()?);
        if paper<=0 || total>available || total>MAX_AMOUNT{return None;}
        Some((rate,paper))
    }
    fn statistical_shift(&self,o:&str,b:&Bureau,day:i64)->Option<Shift>{
        if b.computer.permit.is_some(){return None;}
        let f=b.front(day)?;
        let (rate,paper)=self.statistics_quote(o,b,f,day)?;
        let total=rate*HOURS+paper;
        let permit=if self.player_directs(o){
            let p=b.signed(f,day)?;
            if p.entry_only && f.work.len()>=f.entry(){return None;}
            let paid=f.work.iter().filter(|s|s.permit.as_ref().is_some_and(|a|a.day==p.day))
                .try_fold(0i64,|n,s|n.checked_add(HOURS*s.rate+s.paper))?;
            if p.signer!=self.player || !self.public_works_authorized(o,Some(&p.signer)) || total>p.limit-paid{return None;}
            Some(p.clone())
        }else{
            if b.permit.is_some() || !self.public_works_authorized(o,None)
                || self.fiscal_standing(o).is_none_or(|s|s.under_pressure)
                || total>self.discretionary_cash(o)/TERM{return None;}
            None
        };
        Some(Shift{day,rate,paper,permit})
    }
    pub(in crate::formal_bootstrap) fn retain_shift_balances(&mut self,local:&BTreeMap<String,LocalInputs>,
        labor:BTreeMap<String,(i64,i64,i64)>,certified:BTreeMap<String,i64>,mut hours:BTreeMap<String,f64>,
        phones:BTreeMap<String,(Vec<String>,i64)>){
        // 仅带走工业实耗。电话、运输等预排班在实结后才有最终余额。
        shift_difference(&mut hours, |center| local[center].hours);
        self.technology_v2.statistics.remaining=Some((labor,certified,hours,phones));
    }
    pub(in crate::formal_bootstrap) fn settle_statistics(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let Some((mut labor,mut certified,mut hours,phones))=self.technology_v2.statistics.remaining.take() else{return Ok(())};
        shift_difference(&mut hours, |center| local[center].hours);
        for (pool,(scopes,posts)) in phones{
            if self.phone_mentor(&pool)>0{continue;}
            for scope in scopes{labor.get_mut(&scope).unwrap().0+=1;}
            if let Some(n)=certified.get_mut(&pool){*n+=posts;}
        }
        for b in self.technology_v2.statistics.bureaus.values_mut(){
            b.prune_files(day);
            if b.computer.permit.as_ref().is_some_and(|p|day-p.day>TERM || p.run.is_some_and(|k|day-k>KEEP)){b.computer.permit=None;}
            if b.permit.as_ref().is_some_and(|p|day-p.day>TERM || day-p.filed>KEEP || !b.queue.iter().any(|f|f.filed==p.filed && !f.finished())){b.permit=None;}
        }
        let owners=self.technology_v2.statistics.bureaus.keys().cloned().collect::<Vec<_>>();
        for o in owners{
            let b=&self.technology_v2.statistics.bureaus[&o];
            let s=&b.site;
            if !statistical_roster(labor.get(&s.pool).map_or(0, |r| r.0),
                certified.get(&s.pool).copied().unwrap_or(0), hours.get(&s.center).copied().unwrap_or(0.0))
                || labor.iter().any(|(scope,r)|r.0<2 && self.population.pool_in_scope(&s.pool,scope)) { continue; }
            if self.statistical_shift(&o,b,day).is_none() && self.machine_shift(&o,b,day).is_none() || self.military_pool_booked(&s.pool)
                || self.yard_shifts().chain(self.radio_shifts()).chain(self.phone_shifts())
                    .chain(self.flight_shifts()).chain(self.flight_labor()).any(|p|p==&s.pool){continue;}
            let Some(i)=local.get_mut(&s.center) else{continue};
            if i.resources.combine_drivers.contains(&s.pool) || !(i.people*i.classes[0]>=2.)
                || !i.hours.is_finite() || i.hours<HOURS as f64 {continue;}
            let Some(h)=i.resources.civil_budget(s.d).filter(|v|v.is_finite() && **v>=HOURS as f64) else{continue};
            if !self.finish_statistics_shift(&o,day)?{continue;}
            self.close_birth_table(&o,day);
            let s=&self.technology_v2.statistics.bureaus[&o].site;
            *h-=HOURS as f64;i.hours-=HOURS as f64;
            for (scope,row) in &mut labor {
                if self.population.pool_in_scope(&s.pool,scope){row.0-=2;}
            }
            *certified.get_mut(&s.pool).unwrap()-=2;
            *hours.get_mut(&s.center).unwrap()-=HOURS as f64;
        }
        self.field_vacancies(day,local,&labor,&certified,&hours);
        Ok(())
    }
    fn finish_statistics_shift(&mut self,owner:&str,day:i64)->io::Result<bool>{
            let o=owner.to_owned();
            if self.pay_machine(&o,day)?{return Ok(true);}
            let b=&self.technology_v2.statistics.bureaus[&o];
            let s=&b.site;
            let Some(w)=self.statistical_shift(&o,b,day) else{return Ok(false)};
            let f=b.front(day).unwrap();
            let filed=f.filed;
            let id=batch(&o,day);
            let payer=format!("account:treasury:{o}");
            let worker=self.ledger.opening_class_account(&s.center,0)?;
            let seller=Ledger::market_account_id(&s.market);
            let wage=w.rate*HOURS;
            if self.ledger.has_payment_batch(&id) || self.ledger.retired_order(&id)
                || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<w.paper
                || self.macro_economy.local[&s.center].receipts_due>MAX_AMOUNT-w.paper{return Ok(false);}
            let stamp=f.stamp(&o,s,f.work.len());
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&s.unit,&s.center,&[(PAPER,1)],|prices|{
                if prices!=[w.paper]{return Err(invalid("统计局用纸报价已变"));}
                ledger.with_market_seller(&s.market,|l|l.batch_payment(&id,&[
                    PaymentLeg{id:&format!("{id}:pay"),from:&payer,to:&worker,amount:wage,kind:"wage",reference:&stamp},
                    PaymentLeg{id:&format!("{id}:paper"),from:&payer,to:&seller,amount:w.paper,kind:"goods",reference:PAPER},
                ],day*MINUTES_PER_DAY,&BTreeMap::new()))
            })?;
            let b=self.technology_v2.statistics.bureaus.get_mut(&o).unwrap();
            let f=b.queue.iter_mut().find(|f|f.filed==filed).unwrap();
            f.work.push(w);
            if f.finished() || b.permit.as_ref().is_some_and(|p|p.entry_only && f.work.len()>=f.entry()){b.permit=None;}
            Ok(true)
    }
}
