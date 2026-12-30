//! Statutes apply prospectively. Factory wages, not turnover, household opening
//! balances, self-employment or unrelated interest, are the assessment base.
use crate::{
    formal_bootstrap::{InitialWorld, dynamic_crises::CrisisKind},
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::{MAX_AMOUNT, PaymentLeg},
    formal_population::ethos::regional_review_slot,
    formal_save::invalid,
    org_core::{labor_law::{FactoryAct, Enactment, Fund}, parliament::{Bill,is_veto}},
};
use std::{collections::{BTreeMap,BTreeSet}, io};

fn hold(center:&str,g:&str)->String { format!("factory-mutual:{}:{center}:{g}",center.len()) }
fn wallet(center:&str,c:usize)->String { format!("account:cohort:producers:{center}:{c}") }

fn assess(fund:&mut Fund,act:FactoryAct,center:&str,employer:&str,
    classes:[i128;5],people:BTreeMap<String,i128>)->io::Result<()> {
    // The employer owes on the whole cleared payroll. Each recipient carries
    // their own hundredths and any shortfall, even after leaving the site.
    let gross=classes.iter().chain(people.values()).sum::<i128>();
    let cohorts=classes.into_iter().enumerate().filter(|(_,n)|*n>0)
        .map(|(c,n)|(wallet(center,c),n));
    let employees=cohorts.chain(people).map(|(payer,n)|(payer,n,false));
    for (payer,wage,business) in employees.chain(std::iter::once((employer.to_owned(),gross,true))) {
        if wage<=0 {continue;}
        let due=fund.liabilities.entry(payer).or_default();
        for (i,on) in [act.accident_cover,act.old_age_cover].into_iter().enumerate() {
            if !on {continue;}
            let raw=wage*(if i==0 && business {2}else{1})+i128::from(due.hundredths[i]);
            due.owed[i]=i64::try_from(i128::from(due.owed[i])+raw/100)
                .map_err(|_|invalid("保险应缴额超限。"))?;
            due.hundredths[i]=(raw%100) as u8;
        }
    }
    Ok(())
}

impl InitialWorld {
    /// Backend policy command, subject to the same government vote as a tax act.
    /// Existing insurance obligations cannot be extinguished by re-submission.
    pub fn enact_factory_act(&mut self, g:&str, act:FactoryAct)->io::Result<()> {
        if !self.player_directs(g) {return Err(invalid("无权向该政体提出工厂法案。"));}
        self.vote_factory_act(g,act)
    }
    fn vote_factory_act(&mut self, g:&str, act:FactoryAct)->io::Result<()> {
        if !act.valid() || act==FactoryAct::default() || !self.diplomatic_actor(g)
            || self.ledger.default_account(g).is_none() {return Err(invalid("工厂法的适用范围无效。"))}
        if let Some(prev)=self.enterprises.insurance.acts.get(g) {
            return if prev.act==act {Ok(())} else {Err(invalid("原工厂法仍在施行。"))}
        }
        self.review_budget_bill(g,Bill::Labor(act))?;
        self.enterprises.insurance.acts.insert(g.into(),Enactment{act,minute:self.clock.snapshot().total_minutes});
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_factory_insurance(&mut self)->io::Result<()> {
        let day=self.clock.current_day();
        let minute=self.clock.snapshot().total_minutes;
        let date=self.clock.current_date();
        let month=date.year*12+i64::from(date.month);
        let due28=|id:&str| date.day<=28 && i64::from(regional_review_slot(id))+1==i64::from(date.day);
        // A real organized industrial dispute brings the act to the legislature.
        let governments:BTreeSet<String>=self.active_dynamic_crises()
            .filter(|r|r.signal.kind==CrisisKind::GeneralStrike)
            .map(|r|r.response_government.as_ref().unwrap_or(&r.signal.government))
            .filter(|g|due28(g) && !self.enterprises.insurance.acts.contains_key(g.as_str()) && self.diplomatic_actor(g) && !self.player_directs(g)
                && self.enterprises.insurance.last_petition.get(g.as_str())!=Some(&month))
            .cloned().collect();
        for g in governments {
            self.enterprises.insurance.last_petition.insert(g.clone(),month);
            if let Err(e)=self.vote_factory_act(&g,FactoryAct::supported()) {if !is_veto(&e){return Err(e)}}
        }
        if self.enterprises.insurance.acts.is_empty(){return Ok(())}
        let mut by_center=BTreeMap::<String,BTreeMap<String,(String,String,Enactment)>>::new();
        for (plant,_) in self.industrial_plants(){
            let Some(g)=self.administrative_state.get(plant.district_id).and_then(|d|d.controlling_government_org_id.as_deref())
                else {continue};
            let Some(&act)=self.enterprises.insurance.acts.get(g).filter(|p|p.act.old_age_cover||p.act.accident_cover) else {continue};
            let Some(book)=self.administrative_market_book.as_ref() else {continue};
            let domestic=&self.macro_economy.markets()[&plant.polity].id;
            let center=book.plant_market(plant,domestic).unwrap_or(domestic).to_owned();
            if i64::from(regional_review_slot(&center)%7)!=day.rem_euclid(7) {continue}
            let org=plant.organization();
            let payer=if let Some(site)=self.finance.private_credit.sites.get(&org) {
                let Some(org)=self.finance.private_credit.active_operator(&site.operator) else{continue};
                let Some(acct)=self.organization(org).and_then(|o|o.account.as_ref()) else{continue};
                acct.clone()
            }else{plant.account()};
            by_center.entry(center).or_default().insert(plant.site(),(g.into(),payer,act));
        }
        // Previously assessed arrears remain collectible after a closure or takeover.
        for (center,govs) in &self.enterprises.insurance.funds {
            if i64::from(regional_review_slot(center)%7)==day.rem_euclid(7) &&
                govs.values().any(|f| !f.liabilities.is_empty()) {
                by_center.entry(center.clone()).or_default();
            }
        }
        for (center,sites) in by_center {
            let since=self.enterprises.insurance.last_payroll.get(&center).copied().unwrap_or(minute-7*MINUTES_PER_DAY);
            if since>=minute{continue;}
            let starts=sites.iter().map(|(s,(_,_,act))|(s.clone(),act.minute)).collect();
            let paid=self.macro_economy.local[&center].factory_payroll_since(since,&starts);
            for (site,(sums,people)) in paid {
                let (gov,employer,p)=&sites[&site];
                let fund=self.enterprises.insurance.funds.entry(center.clone()).or_default().entry(gov.clone()).or_default();
                assess(fund,p.act,&center,employer,sums,people)?;
            }
            let held=self.reserved_migration_cash(&center);
            let funds=self.enterprises.insurance.funds.get_mut(&center);
            if let Some(funds)=funds {
                for (g,row) in funds {
                    let Some(treasury)=self.ledger.default_account(g).map(|b|b.account_id.to_owned()) else {continue};
                    let key=hold(&center,g);
                    let earmarked=row.accident.checked_add(row.pension).ok_or_else(||invalid("保险准备超限。"))?;
                    if !self.ledger.corridor_payroll_reserved(&key,&treasury,earmarked) {
                        return Err(invalid("工人保险留款账户不符。"));
                    }
                    for (payer,due) in &mut row.liabilities {
                        let held=(0..5).find(|&c| wallet(&center,c)==*payer).map_or(0,|c|held[c].ceil() as i64);
                        let available=self.ledger.opening_cash_available(payer)?.saturating_sub(held).max(0);
                        let room=self.ledger.room_for_receipt(&treasury).unwrap_or(0);
                        let total=i128::from(due.owed[0])+i128::from(due.owed[1]);
                        let take=total.min(i128::from(available.min(room))) as i64;
                        if take==0 || *payer==treasury {continue;}
                        let a=(i128::from(take)*i128::from(due.owed[0])/total) as i64;
                        let p=take-a;
                        let id=format!("mutual-premium:{day}:{}:{center}:{}:{g}:{payer}",center.len(),g.len());
                        self.ledger.transfer(&id,payer,&treasury,take,minute,"insurance_contribution",g)?;
                        self.ledger.add_corridor_security(&key,&treasury,take)?;
                        due.owed[0]-=a;due.owed[1]-=p;row.accident+=a;row.pension+=p;
                    }
                    row.liabilities.retain(|_,v|v.owed!=[0;2] || v.hundredths!=[0;2]);
                }
            }
            self.enterprises.insurance.last_payroll.insert(center.clone(),minute);
            self.refresh_insured_households(&center)?;
        }
        let pending:Vec<_>=self.enterprises.insurance.funds.iter().filter(|(c,_)|due28(c))
            .flat_map(|(c,m)|m.iter().filter(move |(_,f)|f.last_close!=Some(month))
                .map(move |(g,_)|(c.clone(),g.clone()))).collect();
        // Project pensioners once across the due centers, never once per plant.
        let due:BTreeSet<_>=pending.iter().map(|(c,g)|(c.as_str(),g.as_str())).collect();
        let centers:BTreeSet<_>=pending.iter().map(|(c,_)|c.as_str()).collect();
        let mut elders=BTreeMap::<(String,String),[u64;5]>::new();
        if !centers.is_empty() {
            if let Some(book)=self.administrative_market_book.as_ref() {
                for (pool,n) in self.population.resident_pools().filter(|(_,n)|*n>0) {
                    let Some(primary)=book.pool_markets.get(pool) else {continue};
                    let portions:Vec<_>=book.resident_portions(pool,primary,n,self.population.named_in_pool(pool))
                        .filter(|(c,num,_)|*num>0 && centers.contains(c.as_str())).collect();
                    if portions.is_empty(){continue}
                    let old:u64=self.population.cohorts_in(pool).filter(|(id,def,_)|
                        self.population.cohort_age_at(id,def,self.clock).is_some_and(|a|a.youngest>=65))
                        .map(|(_,_,count)|count).sum();
                    if old==0 {continue;}
                    let classes=self.population.market_classes(pool,n);
                    let denom=classes.iter().copied().map(u128::from).sum::<u128>().max(1);
                    for (district,residents) in book.district_resident_portions(pool,primary,n,self.population.named_in_pool(pool)) {
                        let Some((c,_))=book.districts.get(&district) else {continue};
                        let Some(g)=self.administrative_state.get(district).and_then(|s|s.controlling_government_org_id.as_deref()) else {continue};
                        if !due.contains(&(c.as_str(),g)) {continue}
                        let share=u128::from(old)*u128::from(residents)/u128::from(n);
                        let row=elders.entry((c.clone(),g.into())).or_default();
                        let mut prefix=0;
                        for (sum,w) in row.iter_mut().zip(classes) {
                            let next=prefix+u128::from(w);
                            *sum+=(share*next/denom-share*prefix/denom) as u64;
                            prefix=next;
                        }
                    }
                }
            }
        }
        for (center,g) in pending {
            let old=elders.get(&(center.clone(),g.clone())).copied().unwrap_or_default();
            self.pay_factory_benefits(&center,&g,old,minute,month)?;
        }
        Ok(())
    }

    fn refresh_insured_households(&mut self,center:&str)->io::Result<()> {
        let cash=self.ledger.household_wallets(center,self.clock.snapshot().total_minutes)?;
        let node=self.macro_economy.local.get_mut(center).ok_or_else(||invalid("工人结算地未登记。"))?;
        if let Some(accounts)=node.class_accounts.as_mut(){
            for (a,b) in accounts.iter_mut().zip(cash) { a.cash=b.cash as f64; }
            node.household_cash=accounts.iter().map(|r|r.cash).sum();
        }
        Ok(())
    }

    fn pay_factory_benefits(&mut self,c:&str,g:&str,old:[u64;5],minute:i64,month:i64)->io::Result<()> {
        let row=self.enterprises.insurance.funds.get_mut(c).unwrap().get_mut(g).unwrap();
        let treasury=self.ledger.default_account(g).ok_or_else(||invalid("保险金库不存在。"))?.account_id.to_owned();
        // Statutory cash benefits, payable only against funded contributions.
        let total:i128=old.iter().copied().map(i128::from).sum();
        let pension=i128::from(row.pension).min(total*100);
        let claims=i128::from(row.injury_claim_centimes)+i128::from(row.injured)*500;
        let claims=i64::try_from(claims).map_err(|_|invalid("工伤给付额超限。"))?;
        let injury=row.accident.min(claims);
        let recipients:Vec<_>=(0..5).map(|i|wallet(c,i)).collect();
        let mut amounts=[0i64;5];
        let mut used_p=0;
        let mut used_a=0;
        let mut prior=0;
        for (i,&n) in old.iter().enumerate(){
            let end=prior+i128::from(n);
            let share=((pension*end/total.max(1))-(pension*prior/total.max(1))) as i64;
            let room=self.ledger.room_for_receipt(&recipients[i]).unwrap_or(0);
            let actual=share.min(room);used_p+=actual;
            let aid=if i==0 {(injury as i64).min(room-actual)}else{0};
            used_a+=aid;amounts[i]=actual+aid;prior=end;
        }
        let sum=used_p+used_a;
        if sum>0 {
            let id=format!("mutual-benefit:{month}:{}:{c}:{g}",c.len());
            let ids:Vec<_>=(0..5).map(|i|format!("{id}:{i}")).collect();
            let legs:Vec<_>=(0..5).filter(|&i|amounts[i]>0).map(|i|PaymentLeg{
                id:&ids[i],from:&treasury,to:&recipients[i],amount:amounts[i],kind:"social_benefit",reference:g}).collect();
            let key=hold(c,g);
            self.ledger.batch_payment(&id,&legs,minute,&[(key.as_str(),sum)].into())?;
            row.accident-=used_a;row.pension-=used_p;

        }
        row.injury_claim_centimes=claims-used_a;row.injured=0;row.last_close=Some(month);
        self.refresh_insured_households(c)
    }

    pub(in crate::formal_bootstrap) fn validate_factory_insurance(&self)->io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        let day=self.clock.current_day();
        let b=&self.enterprises.insurance;
        if b.acts.iter().any(|(g,r)|self.political_organization(g).is_none() || !(0..=now).contains(&r.minute) || !r.act.valid() || r.act==FactoryAct::default())
            || b.last_payroll.iter().any(|(c,m)|!self.macro_economy.local.contains_key(c) || !(0..=now).contains(m))
            || b.sites.values().any(|s|s.absent_next<0 || s.exposure>=100_000 || !(0..=day).contains(&s.day))
        {return Err(invalid("工厂法或投保记录无效。"));}
        for (c,govs) in &b.funds{
            for (g,r) in govs {
                let Some(t)=self.ledger.default_account(g) else{return Err(invalid("工人保险缺少金库。"))};
                let funds=i128::from(r.accident)+i128::from(r.pension);
                if !self.macro_economy.local.contains_key(c) || !b.acts.contains_key(g)
                    || r.accident<0 || r.pension<0 || r.injured<0 || funds>i128::from(MAX_AMOUNT)
                    || r.injury_claim_centimes<0
                    || r.liabilities.iter().any(|(a,v)|self.ledger.room_for_receipt(a).is_none() || v.owed.iter().any(|n|*n<0) || v.hundredths.iter().any(|n|*n>=100))
                    || !self.ledger.corridor_payroll_reserved(&hold(c,g),t.account_id,funds as i64)
                {return Err(invalid("保险缴款与金库预留不符。"))}
            }
        }
        Ok(())
    }
}

#[test]
fn personal_factory_cover_keeps_separate_remainders_and_one_employer_base() {
    let mut f=Fund::default();
    let worker="account:personal:worker";
    let employer="account:mill";
    let act=FactoryAct::supported();
    assess(&mut f,act,"town",employer,[90,0,0,0,0],[(worker.into(),60)].into()).unwrap();
    assert_eq!(f.liabilities[employer].owed,[3,1]);
    assert_eq!(f.liabilities[worker].owed,[0,0]);
    assert_eq!(f.liabilities[&wallet("town",0)].hundredths,[90,90]);
    assess(&mut f,act,"town",employer,[0;5],[(worker.into(),40)].into()).unwrap();
    assert_eq!(f.liabilities[worker].owed,[1,1]);
    assert_eq!(f.liabilities[&wallet("town",0)].owed,[0,0]);
    assert_eq!(f.liabilities[employer].hundredths,[80,90]);
}
