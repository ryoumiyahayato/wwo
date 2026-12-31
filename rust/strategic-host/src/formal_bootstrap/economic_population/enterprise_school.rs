//! An automatic class belongs to a single paid works and one residence pool.
//! The ordinary local school still owns its teachers, timetable and invoicing.
use super::*;

pub(super) struct FactoryClass {
    pub(super) pool:String,
    pub(super) site:String,
    pub(super) available:[u64;2],
    pub(super) reserved:u64,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn training_site_gone(&self,owner:&str,site:&str)->bool {
        site.strip_prefix("site:").is_some_and(|key|
            self.enterprises.construction.removed(&format!("firm:{key}")))
            || self.finance.private_credit.sites.get(owner).is_some_and(|s|
                s.status==crate::formal_bootstrap::finance::private_credit::EnterpriseStatus::Closed)
    }

    pub(in crate::formal_bootstrap) fn paid_training_posts(&self,owner:&str,pool:&str,site:&str,day:i64)->Option<([u64;2],u64)> {
        let org=self.organization(owner)?;
        let firm=org.firm.as_deref()?;
        let line=self.enterprises.lines.get(firm)?;
        let p=&line.plant;
        if p.organization()!=owner || p.labor_pool!=pool || p.shift_hours()<LESSON_HOURS_PER_DAY as i64
            || p.site()!=site || !self.paid_commercial_shift_on(p,day) {return None;}
        let batches=*self.enterprises.industry_daily_batches.get(firm)?;
        let occupied=*self.enterprises.industry_staffed_positions.get(firm)?;
        let m=p.method.as_deref()?;
        let mut skilled=0_i64;
        let mut engineers=0_i64;
        for l in m.labor.iter().filter(|l|l.occupation_id=="skilled_worker") {
            let seats=i64::from(l.workers).checked_mul(batches)?;
            skilled=skilled.checked_add(seats)?;
            if l.skill_id.as_deref()==Some("engineering") {engineers=engineers.checked_add(seats)?;}
        }
        let pairs=skilled.min(occupied.checked_sub(skilled)?);
        (pairs>0).then_some(([pairs as u64,engineers.min(pairs) as u64],skilled as u64))
    }

    // The ordinary population close follows the research review. Settle
    // only this sponsor's original placement, under the same day watermark.
    pub(in crate::formal_bootstrap) fn close_due_apprenticeship(&mut self,owner:&str,day:i64) {
        let Some(line)=self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|firm|self.enterprises.lines.get(firm)) else {return};
        let pool=&line.plant.labor_pool;
        if self.population.school_booking(pool).is_some_and(|(s,d)|s==owner && d+TERM<=day)
            && self.population.assigned_training_site(pool).is_some_and(|site|
                site==line.plant.site() && !self.training_site_gone(owner,site)) {
            let pool=pool.clone();
            self.close_school_pool(&pool,day,&Practice::default());
        }
    }
    pub(in crate::formal_bootstrap) fn offer_local_apprenticeship(&mut self,owner:&str,budget:i64,
        hours:&mut BTreeMap<String,u64>)->io::Result<bool> {
        let Some(o)=self.organization(owner) else {return Ok(false)};
        let Some((account,firm))=o.account.as_deref().zip(o.firm.as_deref()) else {return Ok(false)};
        let Some(line)=self.enterprises.lines.get(firm) else {return Ok(false)};
        let pool=&line.plant.labor_pool;
        if self.population.instruction_busy(pool) || self.migration_reserved_at(pool)>0
            || self.wages.unpaid_for(account)>0 || self.school_instructors_at(pool)==0 {return Ok(false);}
        let site=line.plant.site();
        let Some((mut available,posts))=self.paid_training_posts(owner,pool,&site,self.clock.current_day()) else {return Ok(false)};
        let [qualified,_,_]=self.population.school_qualifications(pool);
        // A certificate can fill an existing skilled post. Count a local
        // qualification gap only, never report that paid post as vacant.
        let missing=posts.saturating_sub(qualified);
        if missing==0 {return Ok(false);}
        available[0]=available[0].min(missing);
        // Engineers are already certified tradespeople. Only new trade
        // students address this plant's gap in certified workers.
        available[1]=0;
        let center=self.stock_center(&o.unit,&o.place);
        let Some(book)=self.administrative_market_book() else {return Ok(false)};
        if book.pool_markets.get(pool)!=Some(&center) || book.portions(pool,&center,1).len()!=1
            || self.credit_center(&line.plant).ok().as_ref()!=Some(&center) {return Ok(false);}
        if hours.is_empty() {
            for (key,market) in &book.pool_markets {
                let n=self.population.school_teaching_hours(key);
                if n>0 {*hours.entry(market.clone()).or_default()+=n;}
            }
        }
        let reserved=hours.entry(center.clone()).or_default();
        let factory=FactoryClass{pool:pool.clone(),site,available,reserved:*reserved};
        let payer=account.to_owned();
        if self.buy_located_term(&center,owner,&payer,budget,false,Some(factory))?>0 {
            *reserved=reserved.saturating_add(LESSON_HOURS_PER_DAY);
            return Ok(true);
        }
        Ok(false)
    }
}
