//! A single additional, fully invoiced engineering section. Normal courses,
//! housing and health settle first. No other school's seats can be displaced.
use super::*;

const KEY:&str="engineering_class";
const TOPIC:&str="public_higher_education";

pub(in crate::formal_bootstrap) struct Section {
    pool:String,center:String,unit:String,market:String,payer:String,
    students:u64,pay:i64,pub(in crate::formal_bootstrap) cost:i64,
}

impl InitialWorld {
    fn local_engineering_posts(&self,pool:&str,day:i64)->(u64,u64){
        self.industrial_plants().filter(|(p,_)|p.labor_pool==pool)
            .filter_map(|(p,_)|self.paid_training_posts(&p.organization(),pool,&p.site(),day))
            .fold((0,0),|(n,e),([pairs,qualified],_)|(n+pairs,e+qualified))
    }

    fn engineering_quote(&self,owner:&str,pool:&str,mentors:u64)->Option<Section>{
        let book=self.administrative_market_book()?;
        let center=book.pool_markets.get(pool)?;
        let node=self.macro_economy.local.get(center)?;
        let shares=self.customs_shares(&node.unit,center.strip_prefix("market:center:"));
        if shares.len()!=1 || !shares.contains_key(&Some(owner.to_owned()))
            || self.school_instructors_at(pool)==0 || self.migration_reserved_at(pool)>0
            || book.portions(pool,center,1).len()!=1 {return None;}
        let [skilled,engineers,_]=self.population.school_qualifications(pool);
        let students=skilled.saturating_sub(engineers).min(mentors).min(24);
        if students==0{return None;}
        let minute=self.clock.snapshot().total_minutes;
        let hourly=node.paid_sector_work(minute).into_iter().filter_map(|(r,_)|r).max().filter(|n|*n>0)?;
        let pay=hourly.checked_mul(TERM*LESSON_HOURS_PER_DAY as i64)?;
        let payer=self.ledger.default_account(owner)?.account_id.to_owned();
        if payer!=format!("account:treasury:{owner}"){return None;}
        let market=self.macro_economy.markets().get(&node.unit)?.id.clone();
        let paper=self.macro_economy.construction_input_quote(&node.unit,center,"paper",2).ok()?;
        let coal=self.macro_economy.construction_input_quote(&node.unit,center,"coal",28).ok()?;
        let stock=paper.checked_add(coal)?;
        let cost=pay.checked_add(stock)?;
        if paper<=0 || coal<=0 || node.receipts_due>MAX_AMOUNT-stock
            || self.ledger.default_account(&market).is_some_and(|a|a.cash>MAX_AMOUNT-stock)
            || self.ledger.opening_cash_available(&payer).ok()?<cost
            || node.class_accounts?[2].closing_income.unwrap_or(0)>MAX_AMOUNT-pay
            || self.ledger.opening_class_account(center,2).is_err(){return None;}
        Some(Section{pool:pool.into(),center:center.clone(),unit:node.unit.clone(),market,payer,
            students,pay,cost})
    }

    pub(in crate::formal_bootstrap) fn higher_education_site(&self,owner:&str)->bool{
        self.clock.current_date().year>=1945 && self.political_organization(owner).is_some()
            && !self.org_registry.allocation.stopped(owner,"housing")
            && self.engineering_partners(owner).any(|(pool,n)|self.engineering_quote(owner,pool,n).is_some())
    }

    pub(in crate::formal_bootstrap) fn plan_engineering_class(&self,owner:&str,unit:&str)->Option<Section>{
        let day=self.clock.current_day();
        let policy=&self.org_registry.allocation;
        if day<=0 || !self.technology_known_by(owner,TOPIC,day-1)
            || !self.diplomatic_mandate(owner) || self.active_opponent(owner).is_some()
            || self.fiscal_standing(owner).is_none_or(|s|s.under_pressure)
            || policy.stopped(owner,KEY) || policy.stopped(owner,"housing")
            || !policy.pending(owner,KEY) && (self.player_directs(owner) || self.allocation_room(owner)==0)
            || policy.pending(owner,"housing")
            || policy.last_served(owner,KEY).is_some_and(|d|day-d<TERM){return None;}
        self.engineering_partners(owner).filter_map(|(pool,n)|{
            let q=self.engineering_quote(owner,pool,n)?;
            (q.unit==unit && !self.population.supplement_in(pool)
                && self.population.school_booking(pool).is_none_or(|(_,d)|d+TERM<=day)).then_some(q)
        }).max_by_key(|q|q.students)
    }

    pub(in crate::formal_bootstrap) fn settle_engineering_class(&mut self,owner:&str,plan:Section,limit:i64)->io::Result<i64>{
        let day=self.clock.current_day();
        let minute=self.clock.snapshot().total_minutes;
        let pool=&plan.pool;
        if limit<plan.cost || self.population.supplement_in(pool){return Ok(0);}
        let parallel=self.population.instruction_busy(pool);
        if parallel && (self.population.school_booking(pool)!=Some((owner,day))
            || self.population.engineering_section(pool)){return Ok(0);}
        let [staff,trade,engineers]=self.population.ordinary_school_load(pool);
        if self.school_instructors_at(pool)<=staff{return Ok(0);}
        let Some(mut q)=self.engineering_quote(owner,pool,plan.students) else{return Ok(0)};
        if parallel {
            // The trade course can use non-engineering mentors first.
            // Only actual paid positions left after its bookings are eligible.
            let (pairs,qualified)=self.local_engineering_posts(pool,day);
            let [skilled,certified,_]=self.population.school_qualifications(pool);
            q.students=q.students.min(skilled.saturating_sub(certified+engineers))
                .min(qualified.saturating_sub(engineers)).min(pairs.saturating_sub(trade+engineers));
            if q.students==0{return Ok(0);}
        }
        let Some(book)=self.administrative_market_book() else{return Ok(0)};
        let center=&q.center;
        let node=&self.macro_economy.local[center];
        let Some(catchment)=book.nodes.get(center) else{return Ok(0)};
        let used=book.pool_markets.iter().filter(|(_,c)|*c==center)
            .map(|(k,_)|self.population.school_teaching_hours(k)).fold(0_u64,u64::saturating_add);
        let free=(catchment.population.annual_civilian_labor_hours as f64/365.-node.worked_hours).max(0.) as u64;
        let prefix=if parallel {"engineering-school"} else {"school"};
        if q.cost>limit || q.cost>plan.cost || free.saturating_sub(used)<(1+2*(q.students+trade+engineers))*LESSON_HOURS_PER_DAY
            || self.ledger.has_payment_batch(&format!("{prefix}:{}:{pool}:{minute}",q.payer))
            || self.ledger.household_wallets(center,minute)?[2].cash>MAX_AMOUNT-q.pay{return Ok(0);}
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&q.unit,center,&[("paper",2),("coal",28)],|prices|{
            ledger.pay_teaching_section(&q.payer,&q.market,center,pool,minute,q.pay,prices,parallel)
        })?;
        self.macro_economy.local.get_mut(center).unwrap().post_public_instruction(q.pay)?;
        let mut term=SchoolTerm::booked([0,q.students,0],1);
        term.higher=true;
        term.invoice=Some(SchoolInvoice{factory:None,reassigned:false,payer:q.payer,center:q.center,minute});
        term.supplement=parallel;
        let c=Course{government:owner.into(),graduates:q.students,
            due:day+TERM,paid_centimes:q.cost,term:Some(term)};
        if parallel {self.population.add_supplement(pool,c);} else {self.population.enroll_instruction(pool,c);}
        self.org_registry.allocation.observe(owner,KEY,day,q.cost,q.cost,"分");
        Ok(q.cost)
    }
}
