//! Education is a prepaid local teaching service, not a literacy purchase.
use super::{BTreeMap, GameClock, InitialWorld, io};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::LocalInputs,
    formal_population::{development::{Course, SchoolTerm, SocialSignal}, skill_pipeline::{LESSON_HOURS_PER_DAY, TERM}},
};

/// Verified placements in a specific residence pool. Engineering is a
/// subset of the paid industrial mentor capacity, not a second roster.
#[derive(Default)]
struct Practice {
    industry: BTreeMap<String, [u64; 2]>,
    garrison: BTreeMap<String, BTreeMap<String, u64>>,
}

impl Practice {
    fn at(&self, pool: &str, sponsor: &str) -> [u64; 3] {
        let [industrial, engineering] = self.industry.get(pool).copied().unwrap_or_default();
        [industrial, engineering, self.garrison.get(pool)
            .and_then(|payers| payers.get(sponsor)).copied().unwrap_or_default()]
    }
}

impl InitialWorld {
    fn school_instructors_at(&self, pool: &str) -> u64 {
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
            let firm = plant.firm();
            let Some(&batches) = self.enterprises.industry_daily_batches.get(&firm).filter(|&&n| n > 0) else { continue; };
            let Some(&occupied) = self.enterprises.industry_staffed_positions.get(&firm).filter(|&&n| n > 0) else { continue; };
            let Some(method) = &plant.method else { continue; };
            if plant.shift_hours() < LESSON_HOURS_PER_DAY as i64 { continue; }
            let Some(market) = self.macro_economy.markets().get(&plant.polity) else { continue; };
            let Some(center) = book.plant_market(plant, &market.id) else { continue; };
            if book.pool_markets.get(&plant.labor_pool).is_none_or(|c| c != center) { continue; }
            // The mentor and learner must occupy distinct posts in a
            // completed shift. No forecast batch, idle staffed position or
            // isolated catalogue firm provides a practical seat.
            let extra = plant.salin_added_method();
            let first = if extra.is_some() { batches.min(plant.salin_batches_on(day)) } else { batches };
            let posts = |engineering: bool| {
                let count = |m: &crate::tech_pm::ProductionMethod, n: i64| m.labor.iter()
                    .filter(|l| l.occupation_id == "skilled_worker"
                        && (!engineering || l.skill_id.as_deref() == Some("engineering")))
                    .map(|l| i64::from(l.workers)).sum::<i64>().saturating_mul(n);
                count(method, first).saturating_add(extra.map_or(0, |m| count(m, batches - first)))
            };
            let skilled = posts(false).clamp(0, occupied);
            let engineers = posts(true).clamp(0, skilled);
            let paired = skilled.min(occupied - skilled) as u64;
            let share = practice.industry.entry(plant.labor_pool.clone()).or_default();
            share[0] = share[0].saturating_add(paired);
            share[1] = share[1].saturating_add((engineers as u64).min(paired));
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
        if !self.population.instruction_busy(pool) { return; }
        let teachers = self.school_instructors_at(pool);
        let placements = self.population.school_practice_sponsor(pool, day)
            .map_or([0; 3], |sponsor| practice.at(pool, sponsor));
        self.population.settle_school_instruction(pool, day, teachers, placements);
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
        let day=self.clock.current_day();
        let minute=self.clock.snapshot().total_minutes;
        let Some(book)=&self.administrative_market_book else {return Ok(0)};
        let Some(node)=self.macro_economy.local.get(center).filter(|n|n.class_accounts.is_some()) else {return Ok(0)};
        let Some(hourly)=node.paid_sector_work(minute).into_iter().filter_map(|(r,_)|r).max().filter(|n|*n>0) else {return Ok(0)};
        let class_income = node.class_accounts.expect("active class accounts")[2].closing_income.unwrap_or(0);
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let teach_pay=hourly.saturating_mul(TERM * LESSON_HOURS_PER_DAY as i64);
        let available=budget.min(self.ledger.opening_cash_available(payer)?).max(0);
        if available<teach_pay {return Ok(0);}
        let mut remaining=available;
        let Some(catchment)=book.nodes.get(center) else {return Ok(0)};
        if self.ledger.opening_class_account(center,2).is_err() {return Ok(0)}
        let mut hours=(catchment.population.annual_civilian_labor_hours as f64/365.-node.worked_hours).max(0.) as u64;
        let pools:Vec<_>=book.pool_markets.iter().filter(|(p,c)|c.as_str()==center && book.portions(p,c,1).len()==1).map(|(p,_)|p.clone()).collect();
        // The civic review runs before population development, but after
        // today's shifts. Settle the paid teachers and the very same shift
        // evidence before offering the next term. The day watermark fences
        // the later population pass from awarding these lessons twice.
        let practice = self.school_practice(day);
        for pool in &pools { self.close_school_pool(pool, day, &practice); }
        hours = hours.saturating_sub(pools.iter().map(|p| self.population.school_teaching_hours(p))
            .fold(0_u64, u64::saturating_add));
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
                .min(demand.div_ceil(24)).min(1_000_000)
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
            let salary=total-stock;
            let lots=[("paper",lo as i64*2),("coal",lo as i64*28)];
            let ledger=&mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                ledger.pay_school_invoice(payer,&market,center,&pool,minute,salary,prices)
            })?;
            self.macro_economy.local.get_mut(center).unwrap().post_public_instruction(salary)?;
            self.population.enroll_instruction(&pool,Course{government:owner.into(),graduates:seats-space,
                due:day+TERM,paid_centimes:total,term:Some(SchoolTerm::booked(vocational, lo))});
            remaining-=total;salary_room-=salary;hours-=lo * LESSON_HOURS_PER_DAY;
            if remaining<teach_pay {break;}
        }
        Ok(available-remaining)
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
            let available = (row.hours.floor() as u64)
                .min(self.school_instructors_at(pool).saturating_mul(LESSON_HOURS_PER_DAY));
            let reserved = self.population.reserve_school_teaching(pool, day, available);
            row.hours -= reserved as f64;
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
        let schools: Vec<_> = book.pool_markets.keys().filter(|pool| self.population.instruction_busy(pool))
            .cloned().collect();
        let practice = if schools.iter().any(|p| self.population.school_practice_sponsor(p, day).is_some()) {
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
