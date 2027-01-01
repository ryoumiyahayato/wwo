//! Education is a prepaid local teaching service, not a literacy purchase.
use super::{BTreeMap, GameClock, InitialWorld, io};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::LocalInputs,
    formal_population::{development::{Course, SchoolTerm, SchoolInvoice, SocialSignal}, skill_pipeline::{LESSON_HOURS_PER_DAY, TERM}},
};

/// Engineering mentors are a subset of completed pairs. The additional
/// engineering section needs a separate proof of direct employer pay.
#[derive(Default)]
struct Practice {
    industry: BTreeMap<String, [u64; 2]>,
    paid_engineering:BTreeMap<String,[u64;2]>,
    garrison: BTreeMap<String, BTreeMap<String, u64>>,
}

impl Practice {
    fn at(&self, pool: &str, sponsor: &str) -> [u64; 3] {
        let [industrial, engineering] = self.industry.get(pool).copied().unwrap_or_default();
        [industrial, engineering, self.garrison.get(pool)
            .and_then(|payers| payers.get(sponsor)).copied().unwrap_or_default()]
    }
}

// Quote a full term for one teacher. A sub-centime hourly rate can still
// fund a term, but fractions left over between teachers cannot be pooled.
fn school_term_pay(samples: [(i128, f64); 2]) -> Option<i64> {
    let term_hours = i128::from(TERM) * i128::from(LESSON_HOURS_PER_DAY);
    let mut best = 0;
    for (paid, hours) in samples {
        if paid <= 0 || !hours.is_finite() || hours <= 0. { continue; }
        let worked = hours.ceil();
        if worked >= u64::MAX as f64 { return None; }
        let pay = paid.checked_mul(term_hours)? / i128::from(worked as u64);
        best = best.max(pay);
    }
    i64::try_from(best).ok().filter(|pay| (1..=MAX_AMOUNT).contains(pay))
}

// General classes keep the prior quarter allocation. A participating shop
// may take a second quarter for trade students after continuing pupils.
fn allocate_seats(seats: u64, learning: u64, returning: u64, limits: [u64; 3],
                  apprenticeship: bool) -> ([u64; 3], u64) {
    let reserved = returning.min(learning).min(seats);
    let mut space = seats - reserved;
    let mut vocational = [0; 3];
    for (i, limit) in limits.into_iter().enumerate() {
        let quota = if apprenticeship && i == 0 { seats / 2 } else { seats / 4 };
        vocational[i] = limit.min(quota).min(space);
        space -= vocational[i];
    }
    space -= (learning - reserved).min(space);
    for (i, limit) in limits.into_iter().enumerate() {
        let extra = space.min(limit - vocational[i]);
        vocational[i] += extra;
        space -= extra;
    }
    (vocational, space)
}

impl InitialWorld {
    // A new booking can use only knowledge held before its booking day.
    // Imported courses without a proven term retain their earlier rules.
    fn school_methods(&self, owner: &str, booked: i64) -> (bool, bool) {
        if booked <= 0 { return (false, false); }
        let primary = self.technology_known_by(owner, "public_primary_schools", booked - 1);
        (primary, primary && self.technology_known_by(owner, "vocational_education", booked - 1))
    }

    pub(in crate::formal_bootstrap) fn school_research_conditions(&self, owner: &str) -> [bool; 2] {
        let Some(book) = &self.administrative_market_book else { return [false; 2] };
        let public = self.political_organization(owner).is_some();
        let mut eligible = [false; 2];
        for (pool, practical) in self.population.taught_pools(owner, self.clock.current_day()) {
            let Some(center) = book.pool_markets.get(pool) else { continue };
            let Some(node) = self.macro_economy.local.get(center) else { continue };
            if self.school_instructors_at(pool) == 0 || self.migration_reserved_at(pool) > 0
                || book.portions(pool, center, 1).len() != 1 { continue; }
            if public {
                let shares = self.customs_shares(&node.unit, center.strip_prefix("market:center:"));
                if shares.len() != 1 || !shares.contains_key(&Some(owner.to_owned())) { continue; }
            } else if self.finance.private_credit.active_operator(owner) != Some(owner)
                || self.organization(owner).is_none_or(|o| o.firm.is_none() || o.account.is_none()
                    || self.stock_center(&o.unit, &o.place) != *center) { continue; }
            let [learning, reading] = self.population.observed_literacy(pool);
            let [skilled, engineers, officers] = self.population.school_qualifications(pool);
            let classes = self.population.market_classes(pool, self.population.resident_pool(pool).unwrap_or(0));
            eligible[0] |= learning > 0;
            eligible[1] |= practical && (skilled > engineers ||
                reading.min(classes[0].saturating_add(classes[1])) > skilled.saturating_add(officers));
            if eligible == [true; 2] { break; }
        }
        eligible
    }

    pub(in crate::formal_bootstrap) fn school_instructors_at(&self, pool: &str) -> u64 {
        let people = self.population.resident_pool(pool).unwrap_or(0);
        let [_, readers] = self.population.observed_literacy(pool);
        let salaried = self.population.market_classes(pool, people)[2];
        // This is the same local qualification constraint used to hire the
        // teaching staff, reapplied to today's available civilian residents.
        let eligible = (u128::from(readers) * u128::from(salaried) / u128::from(people.max(1))) as u64;
        eligible.saturating_sub(self.migration_reserved_at(pool)) / 50
    }

    fn school_practice(&self, day: i64) -> Practice {
        let Some(book) = &self.administrative_market_book else { return Practice::default(); };
        let mut practice = Practice::default();
        for (plant, _) in self.industrial_plants() {
            if plant.shift_hours() < LESSON_HOURS_PER_DAY as i64 { continue; }
            let Some(market) = self.macro_economy.markets().get(&plant.polity) else { continue; };
            let Some(center) = book.plant_market(plant, &market.id) else { continue; };
            if book.pool_markets.get(&plant.labor_pool).is_none_or(|c| c != center) { continue; }
            // Ordinary practice follows the completed shift, including market
            // payroll and a zero net invoice after material and wage rounding.
            let Some(posts) = self.settled_industry_posts(&plant.firm(), day) else { continue };
            let [paired, engineers] = crate::formal_enterprise::IndustrialPlant::training_pairs(posts);
            let share = practice.industry.entry(plant.labor_pool.clone()).or_default();
            share[0] = share[0].saturating_add(paired);
            share[1] = share[1].saturating_add(engineers);
            if paired>0 && (self.population.engineering_section(&plant.labor_pool)
                || self.population.supplement_in(&plant.labor_pool))
                && self.paid_commercial_shift_on(plant, day) {
                let paid=practice.paid_engineering.entry(plant.labor_pool.clone()).or_default();
                paid[0]+=paired;
                paid[1]+=engineers;
            }
        }
        for (id, army) in self.armies() {
            let Some((center, _)) = book.districts.get(&army.district) else { continue; };
            if army.destination.is_some() || self.armies.engaged(id) || self.army_unavailable_for_land(id)
                || army.supply != crate::formal_bootstrap::army::ArmySupply::Connected
                || army.ordnance.last_day != day.checked_sub(1)
                || book.pool_markets.get(&army.pool) != Some(center)
                || self.administration().get(army.district).is_none_or(|state|
                    state.contested || state.controlling_government_org_id.as_deref() != Some(army.government.as_str()))
            { continue; }
            let available = army.strength.saturating_sub(army.condition.wounded).saturating_sub(army.condition.captured);
            let mentors = available / 50;
            if mentors > 0 {
                let row = practice.garrison.entry(army.pool.clone()).or_default()
                    .entry(army.government.clone()).or_default();
                *row = row.saturating_add(mentors);
            }
        }
        practice
    }

    fn close_school_pool(&mut self, pool: &str, day: i64, practice: &Practice) {
        if !self.population.instruction_busy(pool) && !self.population.supplement_in(pool) { return; }
        // A temporary interruption cannot borrow a different employer's
        // placements. A permanently closed site releases its students back
        // to the original local school, with no research credit for anyone.
        if self.population.assigned_training_site(pool).is_some_and(|site|
            self.population.school_booking(pool).is_some_and(|(owner,_)|self.training_site_gone(owner,site))) {
            self.population.release_training_site(pool);
        }
        let teachers = self.school_instructors_at(pool);
        let placements = self.population.school_practice_sponsor(pool, day)
            .map_or([0; 3], |sponsor| {
                if let Some(site)=self.population.assigned_training_site(pool) {
                    return self.paid_training_posts(sponsor,pool,site,day)
                        .map_or([0;3],|([pairs,_],_)|[pairs,0,0]);
                }
                if self.population.engineering_section(pool) {
                    let n=practice.paid_engineering.get(pool).map_or(0,|p|p[1]);
                    return [n,n,0];
                }
                practice.at(pool,sponsor)
            });
        let (primary, vocational) = self.population.school_booking(pool)
            .map_or((false, false), |(owner, booked)| self.school_methods(owner, booked));
        let paid=practice.paid_engineering.get(pool).copied().unwrap_or_default();
        let (normal,extra)=self.population.settle_sections(pool,day,teachers,placements,primary,vocational,paid);
        for course in normal.into_iter().chain(extra) {self.observe_closed_class(pool,day,course);}
    }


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
        self.buy_located_term(center,owner,payer,budget,public,None)
    }

    fn buy_located_term(&mut self,center:&str,owner:&str,payer:&str,budget:i64,public:bool,
        factory:Option<enterprise_school::FactoryClass>)->io::Result<i64> {
        let day=self.clock.current_day();
        let minute=self.clock.snapshot().total_minutes;
        let Some(book)=&self.administrative_market_book else {return Ok(0)};
        let Some(node)=self.macro_economy.local.get(center).filter(|n|n.class_accounts.is_some()) else {return Ok(0)};
        let Some(teach_pay)=school_term_pay(node.sector_wage_samples(minute)) else {return Ok(0)};
        let class_income = node.class_accounts.expect("active class accounts")[2].closing_income.unwrap_or(0);
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let available=budget.min(self.ledger.opening_cash_available(payer)?).max(0);
        if available<teach_pay {return Ok(0);}
        let mut remaining=available;
        let (primary, apprenticeship) = self.school_methods(owner, day);
        let Some(catchment)=book.nodes.get(center) else {return Ok(0)};
        if self.ledger.opening_class_account(center,2).is_err() {return Ok(0)}
        let mut hours=(catchment.population.annual_civilian_labor_hours as f64/365.-node.worked_hours).max(0.) as u64;
        let (pools,practice)=if let Some(class)=&factory {
            // This pool was idle when the works applied. Do not close or
            // renew another sponsor's classes to make space for this one.
            hours=hours.saturating_sub(class.reserved);
            let mut local=Practice::default();
            local.industry.insert(class.pool.clone(),class.available);
            (vec![class.pool.clone()],local)
        } else {
            let pools:Vec<_>=book.pool_markets.iter().filter(|(p,c)|c.as_str()==center && book.portions(p,c,1).len()==1)
                .map(|(p,_)|p.clone()).collect();
            let practice=self.school_practice(day);
            for pool in &pools {self.close_school_pool(pool,day,&practice);}
            hours=hours.saturating_sub(pools.iter().map(|p| self.population.school_teaching_hours(p))
                .fold(0_u64,u64::saturating_add));
            (pools,practice)
        };
        let wallets=self.ledger.household_wallets(center,minute)?;
        let mut salary_room=(MAX_AMOUNT-wallets[2].cash).min(MAX_AMOUNT-class_income).max(0);
        for pool in pools {
            if self.population.instruction_busy(&pool) || self.migration_reserved_at(&pool)>0 {continue;}
            let [learning,reading]=self.population.observed_literacy(&pool);
            let n=self.population.resident_pool(&pool).unwrap_or(0);
            let classes=self.population.market_classes(&pool,n);
            let q=self.population.school_qualifications(&pool);
            let [mentors, engineering_mentors, garrison] = practice.at(&pool, owner);
            let clerks = if public { garrison } else { 0 };
            let candidates=reading.min(classes[0].saturating_add(classes[1])).saturating_sub(q[0]+q[2]);
            let engineering = (q[0] - q[1]).min(engineering_mentors);
            let trade = candidates.min(mentors.saturating_sub(engineering));
            let officers=candidates.saturating_sub(trade).min(clerks);
            let demand=learning.saturating_add(trade).saturating_add(engineering).saturating_add(officers);
            let cap = self.school_instructors_at(&pool).min(hours / LESSON_HOURS_PER_DAY)
                .min(demand.div_ceil(24)).min(if factory.is_some() {1} else {1_000_000})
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
            let returning = if primary { self.population.school_continuing(&pool) } else { 0 };
            let (vocational, space) = allocate_seats(seats, learning, returning,
                [trade, engineering, officers], apprenticeship);
            if factory.is_some() && vocational[0]==0 {continue;}
            let salary=total-stock;
            let lots=[("paper",lo as i64*2),("coal",lo as i64*28)];
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                ledger.pay_school_invoice(payer,&market,center,&pool,minute,lo,salary,prices)
            })?;
            self.macro_economy.local.get_mut(center).unwrap().post_public_instruction(salary)?;
            let mut term=SchoolTerm::booked(vocational,lo);
            term.invoice=Some(SchoolInvoice{payer:payer.into(),center:center.into(),minute,
                reassigned:false,factory:factory.as_ref().map(|c|c.site.clone())});
            self.population.enroll_instruction(&pool,Course{government:owner.into(),graduates:seats-space,
                due:day+TERM,paid_centimes:total,term:Some(term)});
            remaining-=total;salary_room-=salary;hours-=lo * LESSON_HOURS_PER_DAY;
            if remaining<teach_pay {break;}
        }
        Ok(available-remaining)
    }

    pub(in crate::formal_bootstrap) fn teaching_district(&self,pool:&str)->Option<crate::administrative::AdminId>{
        let book=self.administrative_market_book()?;
        let center=book.pool_markets.get(pool)?;
        book.fixed_residence_district(pool).or_else(||{
            let n=self.population.resident_pool(pool)?;
            book.district_resident_portions(pool,center,n,self.population.named_in_pool(pool)).into_iter()
                .filter(|(id,n)|*n>0 && book.districts.get(id).is_some_and(|r|&r.0==center))
                .max_by_key(|(_,n)|*n).map(|(id,_)|id)
        })
    }

    pub(in crate::formal_bootstrap) fn reserve_school_hours(&mut self, inputs: &mut BTreeMap<String, LocalInputs>) {
        let Some(book) = &self.administrative_market_book else { return; };
        // The formal day is not advanced until the recorded production
        // shift finishes. This reservation belongs to its closing boundary.
        let day = self.clock.current_day() + 1;
        for (pool, center) in &book.pool_markets {
            if self.population.school_teaching_hours(pool) == 0 { continue; }
            let Some(row) = inputs.get_mut(center) else { continue; };
            if !row.hours.is_finite() || row.hours < 1.0 { continue; }
            let Some(h)=row.resources.school_budget(self.teaching_district(pool)) else{continue};
            let available = (row.hours.min(*h).floor() as u64)
                .min(self.school_instructors_at(pool).saturating_mul(LESSON_HOURS_PER_DAY));
            let reserved = self.population.reserve_school_teaching(pool, day, available);
            row.hours -= reserved as f64;
            *h -= reserved as f64;
        }
        // Existing paid teacher claims across all pools have priority. Only
        // uncommitted labor can supply the additional mentor and trainee hours.
        for (pool, center) in &book.pool_markets {
            let Some(owner) = self.population.school_practice_sponsor(pool, day) else { continue };
            let Some((_, booked)) = self.population.school_booking(pool) else { continue };
            if !self.population.engineering_section(pool) && !self.school_methods(owner, booked).1 { continue; }
            let Some(row) = inputs.get_mut(center) else { continue };
            if !row.hours.is_finite() || row.hours < 1.0 { continue; }
            let Some(h)=row.resources.school_budget(self.teaching_district(pool)) else{continue};
            let used=self.population.reserve_school_pairs(pool,day,row.hours.min(*h).floor() as u64) as f64;
            row.hours-=used;
            *h-=used;
        }
        for (pool,center) in &book.pool_markets {
            if !self.population.supplement_in(pool){continue;}
            let Some(row)=inputs.get_mut(center) else{continue};
            let teachers=self.school_instructors_at(pool).saturating_sub(self.population.ordinary_school_load(pool)[0]);
            let Some(h)=row.resources.school_budget(self.teaching_district(pool)) else{continue};
            let used=self.population.reserve_supplement(pool,day,row.hours.min(*h).floor() as u64,teachers) as f64;
            row.hours-=used;
            *h-=used;
        }
    }

    // A paid shift is known only after the real industrial clearing. Return
    // unused teaching hours before clerks and station teams claim the remainder.
    pub(in crate::formal_bootstrap) fn release_training_hours(&mut self,boundary:GameClock,inputs:&mut BTreeMap<String,LocalInputs>,
        labor:&mut BTreeMap<String,(i64,i64,i64)>,certified:&mut BTreeMap<String,i64>,hours:&mut BTreeMap<String,f64>){
        let day=boundary.current_day();
        let mut released=BTreeMap::<String,(u64,u64)>::new();
        let paired=self.population.paired_pools(day);
        if !paired.is_empty(){
            let practice=self.school_practice(day);
            for pool in paired{
                let paid=practice.paid_engineering.get(&pool).copied().unwrap_or_default();
                let ordinary=self.population.school_practice_sponsor(&pool,day).map_or(0,|owner|{
                    if let Some(site)=self.population.assigned_training_site(&pool).filter(|s|!self.training_site_gone(owner,s)){
                        self.paid_training_posts(owner,&pool,site,day).map_or(0,|(n,_)|n[0])
                    }else if self.population.engineering_section(&pool){paid[1]}else{practice.at(&pool,owner)[0]}
                });
                let n=self.population.limit_practice_pairs(&pool,day,ordinary,paid);
                if n>0{released.insert(pool,(2*n,n));}
            }
        }
        for pool in self.release_unstaffed_research(day){
            let (people,staff)=released.entry(pool).or_default();
            *people+=1;*staff+=1;
        }
        let Some(book)=self.administrative_market_book() else{return};
        for (pool,(n,staff)) in released{
            let Some(center)=book.pool_markets.get(&pool) else{continue};
            let Some(i)=inputs.get_mut(center) else{continue};
            let Some(h)=i.resources.school_budget(self.teaching_district(&pool)) else{continue};
            let freed=(n*LESSON_HOURS_PER_DAY) as f64;
            *h+=freed;i.hours+=freed;
            if let Some(left)=hours.get_mut(center){*left+=freed;}
            let occupied=self.population.industrial_school_claims(&pool,day)+self.research_post(&pool,day);
            // A small residence may have fewer classified adults than seats.
            // Credit at most the classified workers actually withheld above.
            let mut adults=0_u64;
            for (cohort,definition,members) in self.population.cohorts_in(&pool){
                if self.population.cohort_age_at(cohort,definition,boundary)
                    .is_some_and(|age|age.youngest>=18 && age.oldest.is_some_and(|hi|hi<=64)){
                    adults+=members.saturating_sub(self.service.cohort_serving(&pool,cohort))
                        .saturating_sub(self.migration_reserved_cohort(&pool,Some(cohort)));
                }
            }
            let returned=n.min(adults.saturating_sub(occupied+self.population.reserved_learners(&pool,day)));
            let path=self.population.opening_geography(&pool);
            let subtotal=path.iter().rev().nth(1).map(|&(scope,_)|scope);
            let mut scopes=vec![pool.as_str()];
            for k in self.population.parent_unit(&pool).into_iter().chain(subtotal){
                if !scopes.contains(&k) && self.population.pool_in_scope(&pool,k){scopes.push(k);}
            }
            for k in scopes {if let Some(row)=labor.get_mut(k){row.0+=returned as i64;}}
            let trained=self.population.school_qualifications(&pool)[0].saturating_sub(self.migration_reserved_at(&pool));
            if let Some(left)=certified.get_mut(&pool){
                *left+=staff.min(trained.saturating_sub(occupied)) as i64;
            }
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
        let schools: Vec<_> = book.pool_markets.keys().filter(|pool| self.population.instruction_busy(pool) || self.population.supplement_in(pool))
            .cloned().collect();
        let practice = if schools.iter().any(|p| self.population.school_practice_sponsor(p, day).is_some() || self.population.supplement_in(p)) {
            self.school_practice(day)
        } else {
            Practice::default()
        };
        // Keep the market observations and sector references read-only during
        // this pass; teacher attendance is settled below with the same shift.
        for (pool, center) in &book.pool_markets {
            let Some(signal) = observed.get(center.as_str()) else { continue; };
            // A residence split across markets uses its registered settlement
            // account only; we never select the worst market in the region.
            self.population.advance_social_pressure(pool, SocialSignal { ..*signal });
        }
        for pool in schools { self.close_school_pool(&pool, day, &practice); }
    }
}

#[cfg(test)]
#[test]
fn tech_school_continuity_uses_prior_local_terms_and_fixed_desks() {
    // Manchester D15. Both hourly rates truncate to zero.
    let farm = (903_078, 15_848_325.51294632);
    let industry = (11_104_272, 31_283_731.11114484);
    assert_eq!(school_term_pay([farm, industry]), Some(19));
    assert_eq!(school_term_pay([farm, (0, 1.)]), Some(3));
    assert_eq!(school_term_pay([(112, 56.), (56, 56.)]), Some(112));
    assert_eq!(school_term_pay([(1, 56.), (0, 56.)]), Some(1));
    assert_eq!(school_term_pay([(1, 56.01), (0, 1.)]), None);
    assert_eq!(school_term_pay([(10, 0.), (10, f64::NAN)]), None);
    assert_eq!(school_term_pay([(i128::MAX, 1.), farm]), None);

    let wage = |reference: &str, amount: i64| {
        InitialWorld::verified_school_wage("pool:local", 2, |expected| (reference == expected).then_some(amount))
    };
    assert_eq!(wage("school-term:2:pool:local", 38), Some(38));
    assert_eq!(wage("school-term:2:pool:local", 37), None);
    assert_eq!(wage("school-term:2:pool:local", 0), None);
    assert_eq!(wage("school-term:1:pool:local", 112), None);
    assert_eq!(wage("school-term:2:pool:other", 112), None);
    assert_eq!(wage("pool:local", 112), Some(112));
    assert_eq!(wage("pool:local", 56), None);
    assert_eq!(wage("pool:local", 38), None);

    let ordinary = allocate_seats(24, 24, 0, [24, 0, 0], false);
    assert_eq!(ordinary, ([6, 0, 0], 0));
    assert_eq!(allocate_seats(24, 24, 20, [24, 0, 0], true), ([4, 0, 0], 0));
    assert_eq!(allocate_seats(24, 24, 0, [24, 0, 0], true), ([12, 0, 0], 0));
    assert_eq!(allocate_seats(24, 0, 0, [0, 0, 0], true), ([0; 3], 24));
}

#[cfg(test)]
#[test]
fn tech_school_paid_terms_and_sponsor_research() -> io::Result<()> {
    use crate::formal_bootstrap::WorldBootstrap;
    let mut w = WorldBootstrap::load()?.create("german_empire")?;
    // Opening cash belongs to the fixture until a settled shift identifies the school sponsor.
    let grant = 20_000_000;
    let school_budget = 10_000_000;
    let fund = "account:school_research_fixture";
    w.ledger.open_firm("firm:school_research_fixture", fund, grant)?;
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    // Close the opening market once. Until this close ordinary mills still use
    // opening production authority and cannot front payroll against an order.
    w.transport.advance(w.clock.snapshot().total_minutes);
    let mut managed = w.population.named_counts().clone();
    managed.retain(|unit, _| w.population.totals().contains_key(unit));
    w.macro_economy.begin_settlement(w.clock, w.population.totals(), &managed,
        &mut w.transport, &mut w.ledger)?;
    let mut local = w.local_economic_inputs(&managed);
    w.settle_industrial_plants(w.clock, &mut local)?;
    w.macro_economy.finish_resident_settlement(w.clock, &local, &mut w.ledger)?;
    w.macro_economy.close_trade_day(w.clock.current_day());
    let practice = w.school_practice(1);
    let book = w.administrative_market_book.as_ref().unwrap();
    let (pool, center, owner, plant, batch_cost) = practice.industry.iter().find_map(|(pool, &[pairs, _])| {
        let center = book.pool_markets.get(pool)?;
        let node = w.macro_economy.local.get(center)?;
        let shares = w.customs_shares(&node.unit, center.strip_prefix("market:center:"));
        let owner = shares.keys().next()?.as_ref()?;
        let [learning, reading] = w.population.observed_literacy(pool);
        let classes = w.population.market_classes(pool, w.population.resident_pool(pool)?);
        // The opening settlement has already posted its wage window. Pick
        // a location that can quote a teacher and spare a daily lesson.
        let pay = school_term_pay(node.sector_wage_samples(w.clock.snapshot().total_minutes))?;
        let free = book.nodes.get(center)?.population.annual_civilian_labor_hours as f64 / 365. - node.worked_hours;
        let district_hours = *local.get_mut(center)?.resources.school_budget(w.teaching_district(pool))?;
        (pairs > 0 && practice.at(pool, owner)[2] == 0 && learning > 0 && reading > 0 && classes[0] + classes[1] > 0 &&
            pay < school_budget && free.min(district_hours) >= LESSON_HOURS_PER_DAY as f64 &&
            shares.len() == 1 && w.political_organization(owner).is_some()
            && w.research_available(owner, "public_primary_schools")
            && w.research_slot_available(owner, false) && w.school_instructors_at(pool) > 0
            && book.portions(pool, center, 1).len() == 1 && node.class_accounts.is_some()
            && w.ledger.opening_class_account(center, 2).is_ok()
            && w.ledger.default_account(owner).is_some()
            && w.migration_reserved_at(pool) == 0).then_some(())?;
        // Keep the actual D1 line and its local prices. Choose a process with
        // ordinary purchasable inputs and enough margin for a paid shift.
        w.industrial_plants().find_map(|(p, _)| {
            if &p.labor_pool != pool || p.shift_hours() < LESSON_HOURS_PER_DAY as i64
                || p.outputs.len() != 1 || p.inputs.is_empty() || p.inputs.contains_key("electricity_service")
                || w.credit_center(p).ok()?.as_str() != center.as_str()
                || w.industrial_shift_principal(p)? != (p.organization(), p.firm())
            { return None; }
            let (good, &lot) = p.outputs.first_key_value()?;
            // School supply fixtures must not reset the mill's output stock.
            if matches!(good.as_str(), "electricity_service" | "paper" | "coal") { return None; }
            let [regular, skilled, _] = w.settled_industry_posts(&p.firm(), 1)?;
            let wage = w.macro_economy.industrial_wage_bill(p, center, p.workers_per_batch, 10_000);
            let inputs = p.inputs.iter().map(|(id, &n)| node.goods[id].input_price() * n as f64 / 1000.).sum::<f64>();
            let batch_cost = inputs.ceil() + wage.ceil();
            (regular.min(skilled) > 0 && wage.round() > 0.
                && (node.goods[good].unit_price() * lot as f64 / 1000.).round() > batch_cost)
                .then(|| (pool.clone(), center.clone(), owner.clone(), p.clone(), batch_cost as i64))
        })
    }).expect("paid factory with an eligible local school sponsor");
    let payer = w.ledger.treasury_account(&owner)?;
    let cash = |w: &InitialWorld| w.ledger.default_account(&owner).unwrap().cash;
    let before = cash(&w);
    w.ledger.transfer(&format!("research-fixture:{owner}"), fund, &payer, grant,
        w.clock.snapshot().total_minutes, "service_fee", &owner)?;
    assert_eq!(cash(&w), before + grant);
    let buy = |w: &mut InitialWorld| -> io::Result<u64> {
        let minute = w.clock.snapshot().total_minutes;
        let node = w.macro_economy.local.get_mut(&center).unwrap();
        // After the five-year jump there was no intervening resident close.
        if w.clock.current_day() > 1 && school_term_pay(node.sector_wage_samples(minute)).is_none() {
            node.fixture_occupational_wages(minute)?;
        }
        let pay = school_term_pay(node.sector_wage_samples(minute)).unwrap();
        for good in ["paper", "coal"] {
            if w.macro_economy.local[&center].goods[good].inventory < 1000. {
                w.macro_economy.set_test_local_inventory(&center, good, 1000.);
            }
        }
        let before = cash(w);
        let spent = w.purchase_public_instruction(&center, &owner, school_budget)?;
        assert!(spent > 0);
        assert_eq!(cash(w), before - spent);
        for part in ["pay", "paper", "coal"] {
            assert_eq!(w.ledger.payment_minute(&format!("school:{payer}:{pool}:{minute}:{part}")), Some(minute));
        }
        let (_, course) = w.population.invoiced_classes().find(|(p, c)|
            *p == pool.as_str() && c.government == owner && c.due == w.clock.current_day() + TERM).unwrap();
        let instructors = course.term.as_ref().unwrap().instructors;
        assert!(course.graduates > 0 && course.graduates <= instructors * 24);
        let batch = format!("school:{payer}:{pool}:{minute}");
        let teacher = w.ledger.opening_class_account(&center, 2)?;
        assert_eq!(w.ledger.posted_amount(&format!("{batch}:pay"), &payer, &teacher, "wage",
            &format!("school-term:{instructors}:{pool}")), Some(pay * instructors as i64));
        for live in [true, false] {
            assert_eq!(w.verified_invoice(&pool, course, live).as_deref(), Some(batch.as_str()));
            let mut changed = course.clone();
            changed.term.as_mut().unwrap().instructors = if instructors == 1 { 2 } else { 1 };
            assert!(w.verified_invoice(&pool, &changed, live).is_none());
        }
        eprintln!("V164 school D{} owner={owner} pool={pool} paid={spent} instructors={instructors} per_term={pay}", w.clock.current_day());
        Ok(course.graduates)
    };
    // Withhold placements for the first booking. Close just this pool's
    // paid theory lessons, without simulating five years of world activity.
    w.enterprises.industry_daily_batches.clear();
    let first = buy(&mut w)?;
    assert_eq!(w.population.ordinary_school_load(&pool)[1..], [0, 0]);
    assert!(!w.school_research_conditions(&owner)[0]);
    for day in 2..=TERM + 1 {
        w.population.reserve_school_teaching(&pool, day, u64::MAX);
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.close_school_pool(&pool, day, &Practice::default());
    }
    assert!(!w.population.instruction_busy(&pool));
    assert_eq!(w.population.school_continuing(&pool), first.div_ceil(3));
    assert_eq!(w.school_research_conditions(&owner), [true, false]);
    let before = cash(&w);
    w.start_research(&owner, "public_primary_schools")?;
    let primary_fee = before - cash(&w);
    assert_eq!(primary_fee, 84);
    w.clock.advance_minutes(84 * MINUTES_PER_DAY)?;
    w.settle_research_day(w.clock);
    w.clock.advance_minutes(5 * 366 * MINUTES_PER_DAY)?;
    assert_eq!(w.school_research_conditions(&owner), [false; 2]);
    assert!(w.start_research(&owner, "vocational_education").is_err());
    // The calendar jump did not deliver goods. Cover the shelf and both
    // shifts in one order, since the first shift stays pending until retail.
    let firm = plant.firm();
    let (good, &lot) = plant.outputs.first_key_value().unwrap();
    let batches = 2 * plant.shift_capacity();
    let stock = w.macro_economy.local[&center].goods[good];
    let quantity = stock.inventory + (batches * lot) as f64 / 1000.;
    let advance = (quantity * stock.unit_price()).ceil() as i64;
    w.prepay_test_order(&firm, &center, good, advance);
    w.macro_economy.local.get_mut(&center).unwrap().set_test_factory_order(good, quantity);
    for (id, &milli) in &plant.inputs {
        let needed = (batches * milli) as f64 / 1000.;
        if w.macro_economy.local[&center].goods[id].inventory < needed {
            w.macro_economy.set_test_local_inventory(&center, id, needed);
        }
    }
    // The buyer's market deposit is not the employer's working capital.
    let short = batch_cost * batches - w.ledger.operating_cash(&plant.account(), &firm);
    if short > 0 {
        let buyer = w.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
            .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
        w.ledger.transfer(&format!("fixture:payroll:{firm}"), &buyer, &plant.account(), short,
            w.clock.snapshot().total_minutes, "goods", &firm)?;
    }
    let paid_pairs = |w: &InitialWorld| {
        let day = w.clock.current_day();
        let ([pairs, _], _) = w.paid_trade_posts(&plant, day).unwrap_or_else(|| panic!(
            "D{day} {firm} missing settled posts or direct payroll: {:?}", w.stopped_plant_attributions().get(&firm)));
        assert!(pairs > 0);
        let wage = w.ledger.payment(&format!("private-wage:{}:{}", plant.site(), day * MINUTES_PER_DAY)).unwrap();
        eprintln!("V164 school D{day} firm={firm} batches={} wage={} pairs={pairs}",
            w.enterprises.industry_daily_batches[&firm], wage.amount);
        pairs
    };
    let mut local = w.local_economic_inputs(&managed);
    w.settle_industrial_plants(w.clock, &mut local)?;
    let offered = paid_pairs(&w);
    let returning = w.population.school_continuing(&pool);
    let enrolled = buy(&mut w)?;
    let booked = w.clock.current_day();
    assert_eq!(w.population.school_booking(&pool), Some((owner.as_str(), booked)));
    let [teachers, trades, _] = w.population.ordinary_school_load(&pool);
    assert!(returning > 0 && trades > 0 && returning + trades <= teachers * 24,
        "D{booked} {pool} returning={returning} teachers={teachers} trades={trades} offered={offered}");
    assert!(returning + trades <= enrolled);
    assert!(!w.school_research_conditions(&owner)[1]);
    let mut local = w.local_economic_inputs(&managed);
    w.reserve_school_hours(&mut local);
    assert!(w.population.industrial_school_claims(&pool, booked + 1) > 0);
    w.clock.advance_minutes(MINUTES_PER_DAY)?;
    w.settle_industrial_plants(w.clock, &mut local)?;
    let day = w.clock.current_day();
    let worked = paid_pairs(&w);
    let placements = w.school_practice(day);
    w.close_school_pool(&pool, day, &placements);
    let (_, course) = w.population.invoiced_classes().find(|(p, c)|
        *p == pool.as_str() && c.government == owner && c.due == booked + TERM).unwrap();
    let (theory, practical) = course.term.as_ref().unwrap().adoption_hours();
    assert!(theory > 0 && practical >= worked.min(trades) * LESSON_HOURS_PER_DAY);
    eprintln!("V164 school D{day} pool={pool} returning={returning} teachers={teachers} trades={trades} theory={theory} practical={practical}");
    assert!(w.school_research_conditions(&owner)[1]);
    let before = cash(&w);
    w.start_research(&owner, "vocational_education")?;
    let vocational_fee = before - cash(&w);
    assert_eq!(vocational_fee, 336);
    w.clock.advance_minutes(336 * MINUTES_PER_DAY)?;
    w.settle_research_day(w.clock);
    assert_eq!(w.school_research_conditions(&owner), [false; 2]);
    assert_eq!(w.school_methods(&owner, 1), (false, false));
    assert_eq!(w.school_methods(&owner, w.clock.current_day()), (true, false));
    assert_eq!(w.school_methods(&owner, w.clock.current_day() + 1), (true, true));
    assert!(w.population.instruction_busy(&pool));
    assert_eq!(w.population.school_qualifications(&pool), [0; 3]);
    eprintln!("V164 school D{} owner={owner} grant={grant} primary_fee={primary_fee} vocational_fee={vocational_fee} next_day={:?} qualifications={:?}",
        w.clock.current_day(), w.school_methods(&owner, w.clock.current_day() + 1), w.population.school_qualifications(&pool));
    Ok(())
}

#[path="enterprise_school.rs"]
mod enterprise_school;
#[path="higher.rs"]
mod higher;
