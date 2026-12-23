//! Education is a prepaid local teaching service, not a literacy purchase.
use super::{BTreeMap, GameClock, InitialWorld, io};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::LocalInputs,
    formal_population::{development::{Course, SchoolTerm, SocialSignal}, skill_pipeline::TERM},
};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn purchase_public_instruction(
        &mut self, center: &str, government: &str, budget: i64,
    ) -> io::Result<i64> {
        let Some(node)=self.macro_economy.local.get(center) else {return Ok(0)};
        let shares=self.customs_shares(&node.unit,center.strip_prefix("market:center:"));
        if shares.len()!=1 || !shares.contains_key(&Some(government.to_owned())) {return Ok(0);}
        let Some(payer)=self.ledger.default_account(government).map(|a|a.account_id.to_owned()) else {return Ok(0)};
        if payer!=self.ledger.treasury_account(government)? {return Ok(0);}
        self.buy_school_term(center, government, &payer, budget, true)
    }

    /// An authorized operating organization may sponsor instruction at its own settlement.
    pub fn endow_local_school(&mut self, organization:&str, budget:i64)->io::Result<i64> {
        if !self.player_controls_research(organization) || self.finance.private_credit.active_operator(organization)!=Some(organization) {return Err(crate::formal_save::invalid("无权拨付学费。"));}
        let Some(o)=self.organization(organization) else {return Ok(0)};
        let Some((account,firm))=o.account.as_deref().zip(o.firm.as_deref()) else {return Ok(0)};
        if self.ledger.default_account(firm).is_none_or(|a|a.account_id!=account) {return Ok(0);}
        let center=self.stock_center(&o.unit,&o.place);
        let payer=account.to_owned();
        self.buy_school_term(&center, organization, &payer, budget, false)
    }

    /// Credentials held by residents: skilled workers (including engineers), engineers, and officer graduates.
    /// A credential is not employment, a commission, or additional population.
    pub fn resident_school_credentials(&self, pool:&str)->Option<[u64;3]> {
        self.population.resident_pool(pool).map(|_|self.population.school_qualifications(pool))
    }

    fn buy_school_term(&mut self,center:&str,owner:&str,payer:&str,budget:i64,public:bool)->io::Result<i64> {
        let day=self.clock.current_day();
        let minute=self.clock.snapshot().total_minutes;
        let Some(book)=&self.administrative_market_book else {return Ok(0)};
        let Some(node)=self.macro_economy.local.get(center).filter(|n|n.class_accounts.is_some()) else {return Ok(0)};
        let Some(hourly)=node.paid_sector_work(minute).into_iter().filter_map(|(r,_)|r).max().filter(|n|*n>0) else {return Ok(0)};
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let teach_pay=hourly.saturating_mul(TERM*2);
        let available=budget.min(self.ledger.opening_cash_available(payer)?).max(0);
        if available<teach_pay {return Ok(0);}
        let mut remaining=available;
        let Some(catchment)=book.nodes.get(center) else {return Ok(0)};
        if self.ledger.opening_class_account(center,2).is_err() {return Ok(0)}
        let mut hours=(catchment.population.annual_civilian_labor_hours as f64/365.-node.worked_hours).max(0.) as u64;
        let pools:Vec<_>=book.pool_markets.iter().filter(|(p,c)|c.as_str()==center && book.portions(p,c,1).len()==1).map(|(p,_)|p.clone()).collect();
        // The civic appropriation runs before this day's demographic close. Mature due seats
        // first, so an on-time appropriation renews the next term without a phantom month off.
        for pool in &pools {self.population.mature_instruction(pool,day);}
        hours=hours.saturating_sub(pools.iter().map(|p|self.population.school_teaching_hours(p)).sum::<u64>());
        // Active shops and a staffed garrison supply placements; no school creates an appointment.
        let mut placements=BTreeMap::<String,u64>::new();
        for (firm,batches) in &self.enterprises.industry_daily_batches {
            if *batches<=0 {continue;}
            let Some(p)=self.enterprises.lines.get(firm).map(|l|&l.plant) else {continue};
            if book.plant_market(p,&market)!=Some(center) {continue;}
            *placements.entry(p.labor_pool.clone()).or_default()+=p.workers_per_batch.max(0) as u64;
        }
        // Count exactly the existing per-formation trainee places once per appropriation,
        // not once per census pool. No headcount is reserved or manufactured here.
        let mut officer_places = BTreeMap::<String, u64>::new();
        if public {
            for army in self.armies().values().filter(|a| a.government == owner && a.strength >= 50) {
                *officer_places.entry(army.pool.clone()).or_default() += army.strength / 50;
            }
        }
        let wallets=self.ledger.household_wallets(center,minute)?;
        let mut salary_room=(MAX_AMOUNT-wallets[2].cash).min(MAX_AMOUNT-node.class_accounts.unwrap()[2].closing_income.unwrap_or(0));
        for pool in pools {
            if self.population.instruction_busy(&pool) || self.migration_reserved_at(&pool)>0 {continue;}
            let [learning,reading]=self.population.observed_literacy(&pool);
            let n=self.population.resident_pool(&pool).unwrap_or(0);
            let classes=self.population.market_classes(&pool,n);
            let q=self.population.school_qualifications(&pool);
            let mentors=placements.get_mut(&pool);
            let mentor_count=mentors.as_ref().map_or(0,|v|**v);
            let clerks=officer_places.get(&pool).copied().unwrap_or(0);
            let candidates=reading.min(classes[0].saturating_add(classes[1])).saturating_sub(q[0]+q[2]);
            let trade=candidates.min(mentor_count);
            let engineering=(q[0]-q[1]).min(mentor_count/4);
            let officers=candidates.saturating_sub(trade).min(clerks);
            let demand=learning.saturating_add(trade).saturating_add(engineering).saturating_add(officers);
            let literate_staff=(u128::from(reading)*u128::from(classes[2])/u128::from(n.max(1))) as u64;
            let cap=(literate_staff/50).min(hours/2).min(demand.div_ceil(24)).min(1_000_000)
                .min((remaining/teach_pay) as u64).min((salary_room/teach_pay) as u64);
            // One teacher, at most 24 seats, 2 kg paper and 28 kg fuel per four-week term.
            let quotes=|count:u64|->Option<(i64,i64)>{
                let count=i64::try_from(count).ok()?;
                let stock=self.macro_economy.construction_input_quote(&unit,center,"paper",count*2).ok()?
                    .checked_add(self.macro_economy.construction_input_quote(&unit,center,"coal",count*28).ok()?)?;
                if self.macro_economy.local[center].receipts_due>MAX_AMOUNT-stock ||
                    self.ledger.default_account(&market).is_some_and(|a|a.cash>MAX_AMOUNT-stock) {return None;}
                let total=stock.checked_add(count.checked_mul(teach_pay)?)?;
                (total<=remaining).then_some((stock,total))
            };
            let (mut lo,mut hi)=(0,cap);
            while lo<hi {let mid=lo+(hi-lo+1)/2;if quotes(mid).is_some(){lo=mid}else{hi=mid-1}}
            if lo==0 {continue;}
            let (stock,total)=quotes(lo).unwrap();
            let seats=lo*24;
            let mut space=seats;
            let mut vocational=[0;3];
            for (i,limit) in [trade,engineering,officers].into_iter().enumerate() {
                vocational[i]=limit.min(seats/4);space-=vocational[i];
            }
            let basic=learning.min(space);
            // Allocate any unused elementary desks to eligible placements only.
            space-=basic;
            for (i,limit) in [trade,engineering,officers].into_iter().enumerate(){
                let extra=space.min(limit-vocational[i]);vocational[i]+=extra;space-=extra;
            }
            if let Some(n)=mentors {*n=n.saturating_sub(vocational[0].saturating_add(vocational[1]));}
            let salary=total-stock;
            let lots=[("paper",lo as i64*2),("coal",lo as i64*28)];
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                ledger.pay_school_invoice(payer,&market,center,&pool,minute,salary,prices)
            })?;
            self.macro_economy.local.get_mut(center).unwrap().post_public_instruction(salary)?;
            self.population.enroll_instruction(&pool,Course{government:owner.into(),graduates:seats-space,
                due:day+TERM,paid_centimes:total,term:Some(SchoolTerm{vocational,instructors:lo})});
            remaining-=total;salary_room-=salary;hours-=lo*2;
            if remaining<teach_pay {break;}
        }
        Ok(available-remaining)
    }

    pub(in crate::formal_bootstrap) fn reserve_school_hours(&self,inputs:&mut BTreeMap<String,LocalInputs>){
        let Some(book)=&self.administrative_market_book else {return;};
        for (pool,center) in &book.pool_markets {
            let h=self.population.school_teaching_hours(pool);
            if h>0 {if let Some(row)=inputs.get_mut(center){ row.hours=(row.hours-h as f64).max(0.); }}
        }
    }

    pub(super) fn advance_population_development(
        &mut self, boundary: GameClock, inputs: &BTreeMap<String, LocalInputs>,
    ) {
        let Some(book) = &self.administrative_market_book else { return; };
        let minute = boundary.snapshot().total_minutes;
        let day = boundary.current_day();
        // Jurisdiction-level levies are attributed only as economic pressure;
        // they are not personal taxes or new charges on households.
        let tax: BTreeMap<_, _> = self.macro_economy.markets().iter().map(|(unit, market)| {
            (unit.as_str(), self.ledger.settled_market_levy(&market.id, minute - MINUTES_PER_DAY, minute))
        }).collect();
        let wages: BTreeMap<_, i64> = self.macro_economy.local.values().fold(BTreeMap::new(), |mut out, n| {
            let income = n.income.round().clamp(0., MAX_AMOUNT as f64) as i64;
            let row = out.entry(n.unit.as_str()).or_default();
            *row = row.saturating_add(income);
            out
        });
        let observed: BTreeMap<_, _> = self.macro_economy.local.iter().filter_map(|(center, node)| {
            let input = inputs.get(center)?;
            let grain = ["wheat", "rye", "maize", "rice", "potatoes"].into_iter().enumerate().filter_map(|(i, g)| {
                let goods = node.goods.get(g)?;
                let wanted = input.basket.get(g).copied().unwrap_or(0.);
                (wanted.is_finite() && wanted > 0. && goods.price_centimes > 0)
                    .then_some((wanted, (i as u8 + 1, goods.price_centimes)))
            }).max_by(|a,b| a.0.total_cmp(&b.0)).map_or((0, 0), |(_, p)| p);
            let levy = i128::from(tax.get(node.unit.as_str()).copied().unwrap_or(0));
            let income = i128::from(wages.get(node.unit.as_str()).copied().unwrap_or(0));
            let tax_bp = if levy > 0 { (levy * 10_000 / (income + levy)).min(10_000) as u16 } else { 0 };
            let idle_bp = if input.hours > 0. && input.hours.is_finite() && node.worked_hours.is_finite() {
                ((1. - node.worked_hours / input.hours).clamp(0., 1.) * 10_000.).round() as u16
            } else { 0 };
            let shortage_bp = ((1. - node.nutrition).clamp(0., 1.) * 10_000.).round() as u16;
            Some((center.as_str(), SocialSignal { staple: grain, shortage_bp, tax_bp, idle_bp }))
        }).collect();
        for (pool, center) in &book.pool_markets {
            self.population.mature_instruction(pool, day);
            let Some(signal) = observed.get(center.as_str()) else { continue; };
            // A residence split across markets uses its registered settlement
            // account only; we never select the worst market in the region.
            self.population.advance_social_pressure(pool, SocialSignal { ..*signal });
        }
    }
}
