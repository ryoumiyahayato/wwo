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

#[cfg(test)]
#[test]
#[ignore = "requires the joint V164 opening data and water geometry"]
fn joint_v164_school_shift_eligibility() -> io::Result<()> {
    use crate::{
        formal_bootstrap::{WorldBootstrap, ai::enterprise_lifecycle::SupplyMandate},
        formal_enterprise::IndustrialPlant,
        formal_ledger::Ledger,
        formal_macro::{IndustrialRun, ShiftCapacity, ShiftFunding},
    };

    fn check(w: &InitialWorld, p: &IndustrialPlant, day: i64, posts: Option<[i64; 3]>, direct: bool) {
        let pool = &p.labor_pool;
        let owner = p.organization();
        assert_eq!(w.settled_industry_posts(&p.firm(), day), posts);
        let pairs = posts.map(IndustrialPlant::training_pairs).unwrap_or_default();
        let [trade, engineers, _] = w.school_practice(day).at(pool, &owner);
        let apprentices = w.paid_training_posts(&owner, pool, &p.site(), day);
        let higher = w.local_engineering_posts(pool, day);
        // Ordinary and higher counts cover the whole residence pool. Isolate
        // the tested site's contribution without changing its neighbours.
        let mut others = [0u64; 2];
        let mut other_paid = [0u64; 2];
        for (q, _) in w.industrial_plants().filter(|(q, _)| q.labor_pool == *pool && q.firm() != p.firm()) {
            let Some(work) = w.settled_industry_posts(&q.firm(), day) else { continue };
            let seats = IndustrialPlant::training_pairs(work);
            if q.shift_hours() >= LESSON_HOURS_PER_DAY as i64 && w.credit_center(q).ok().as_ref()
                == w.administrative_market_book().unwrap().pool_markets.get(pool) {
                others[0] += seats[0];
                others[1] += seats[1];
            }
            if let Some(([a, b], _)) = w.paid_training_posts(&q.organization(), pool, &q.site(), day) {
                other_paid[0] += a;
                other_paid[1] += b;
            }
        }
        eprintln!("school day={day} firm={} posts={posts:?} pool={pool} ordinary={trade}/{engineers} others={others:?} enterprise={apprentices:?} higher={higher:?} other_paid={other_paid:?}", p.firm());
        assert_eq!([trade, engineers], [pairs[0] + others[0], pairs[1] + others[1]]);
        assert_eq!(apprentices, direct.then(|| (pairs, posts.unwrap()[1] as u64)));
        let sponsored = if direct { pairs } else { [0, 0] };
        assert_eq!(higher, (sponsored[0] + other_paid[0], sponsored[1] + other_paid[1]));
    }

    fn one(p: &IndustrialPlant) -> ShiftCapacity {
        ShiftCapacity { batches: 1, labor_batches: 1, crew: p.workers_per_batch, blocked_by: None }
    }

    // Only the dispatch result can publish the shift, as in the daily loop.
    fn dispatch(w: &mut InitialWorld, live: &IndustrialPlant, center: &str, minute: i64,
                policy: Option<&SupplyMandate>) -> io::Result<bool> {
        let (good, &lot) = live.outputs.first_key_value().unwrap();
        let before = w.macro_economy.pending_factory_output(center, good).0;
        // A quoted zero can also be a net-zero invoice. With no public
        // allocation, only a site able to front the entire bill can run.
        let funding = if policy.is_some() { ShiftFunding::Unscheduled }
            else { ShiftFunding::Granted(Default::default()) };
        let run = w.macro_economy.process_industrial_shift(live, center, one(live), 10_000,
            true, policy, None, &mut w.ledger, minute, None, funding,
            None, false, 0, 0., None, &mut None, None)?;
        let IndustrialRun::Produced(n) = run else { return Ok(false) };
        assert_eq!(n, 1);
        assert_eq!(w.macro_economy.pending_factory_output(center, good).0 - before, lot);
        crate::formal_bootstrap::industrial_settlement::record_completed_shift(
            &mut w.enterprises.industry_daily_batches, &mut w.enterprises.industry_staffed_positions,
            &live.firm(), n, live.assigned_posts(n, live.workers_per_batch));
        Ok(true)
    }

    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap = WorldBootstrap::load_joint_industry_v164_candidate(&data, &water)?;
    let minute = MINUTES_PER_DAY;
    let firm = "firm:salin_solvay";
    {
        // One local lot. Price it a quarter centime above the rounded inputs
        // and payroll. The mandate has no subsidy, and no money is injected.
        let mut w = bootstrap.create("country_fra")?;
        let p = w.enterprises.lines[firm].plant.clone();
        let center = w.credit_center(&p)?;
        let live = p.shift_stock(w.enterprises.material_stock(firm), w.private_credit().sites.get(&p.organization()));
        assert_eq!(live.outputs.len(), 1);
        let (good, &lot) = live.outputs.first_key_value().unwrap();
        let wages = w.macro_economy.industrial_wage_bill(&live, &center, live.workers_per_batch, 10_000);
        let spot = live.inputs.iter().map(|(id, &qty)| {
            let bought = (qty - live.paid_charges(id)).max(0);
            live.charge_milli(id, bought) / 1000. * w.macro_economy.industrial_input_price(&center, id)
        }).sum::<f64>();
        let policy = SupplyMandate { government: p.polity.clone(), good: good.clone(), budget: 0,
            price: (wages.round() + spot.round() + 0.25) * 1000. / lot as f64, batches: 1 };
        let (mut costs, mut ready) = (Vec::new(), false);
        let quote = w.macro_economy.process_industrial_shift(&live, &center, one(&live), 10_000,
            true, Some(&policy), None, &mut w.ledger, minute, None, ShiftFunding::Measure(&mut costs, &mut ready),
            None, false, 0, 0., None, &mut None, None)?;
        assert!(matches!(quote, IndustrialRun::Produced(0)) && ready);
        assert_eq!(costs, [0]);
        check(&w, &p, 1, None, false);
        assert!(dispatch(&mut w, &live, &center, minute, Some(&policy))?);
        assert!(w.ledger.payment(&live.production_payment_reference(minute)).is_none());
        assert!(w.ledger.payment(&format!("private-wage:{}:{minute}", p.site())).is_none());
        eprintln!("local {firm} minute={minute} gross={} input={spot} wages={wages} net=0", policy.price * lot as f64 / 1000.);
        check(&w, &p, 1, Some([10, 15, 3]), false);
    }

    // The opening Salin line normally uses a short invoice key. Enrol the
    // existing plant at its own account before the sole daily dispatch.
    let mut w = bootstrap.create("country_fra")?;
    let opening = w.enterprises.lines[firm].plant.clone();
    let owner = opening.organization();
    let balance = w.ledger.default_account(firm).unwrap();
    let funds = (balance.cash, balance.reserved);
    let loans = w.private_credit().loans().count();
    assert!(w.register_financed_plant(&owner, &opening));
    let registered = &w.private_credit().sites[&owner];
    assert_eq!(registered.settlement_account, opening.account());
    assert_eq!(registered.site, opening.site());
    assert_eq!(registered.daily_capacity, opening.daily_capacity);
    assert!(registered.prepaid_materials_milli.is_empty() && registered.purchased_materials_milli.is_empty());
    let balance = w.ledger.default_account(firm).unwrap();
    assert_eq!((balance.cash, balance.reserved), funds);
    assert_eq!(w.private_credit().loans().count(), loans);
    let live = opening.shift_stock(w.enterprises.material_stock(firm), Some(registered));
    let reference = live.production_payment_reference(minute);
    assert_eq!(reference, format!("plant:{}:{}:{minute}", opening.site(), balance.account_id));
    assert_ne!(reference, opening.production_payment_reference(minute));
    eprintln!("enrolled existing {firm} capacity={} cash/reserved={funds:?} loans={loans} short={} located={reference}",
        registered.daily_capacity, opening.production_payment_reference(minute));
    w.advance_migrated_domains(minute, &BTreeMap::new())?;
    let p = &w.enterprises.lines[firm].plant;
    let center = w.credit_center(p)?;
    assert!(w.ledger.payment(&opening.production_payment_reference(minute)).is_none());
    let market = Ledger::market_account_id(&w.macro_economy.markets()[&p.polity].id);
    let sale = w.ledger.posted_amount(&reference, &market, &live.account(), "goods", &p.site()).unwrap();
    assert_eq!(w.ledger.payment_minute(&reference), Some(minute));
    assert!(w.ledger.payment(&format!("private-wage:{}:{minute}", p.site())).is_none());
    let payroll = w.macro_economy.local[&center].factory_payroll_since(0, &BTreeMap::from([(p.site(), 0)]));
    let allocations = payroll[&p.site()].0;
    let paid = allocations.iter().sum::<i128>();
    // The first producer window predates the shift. Its actual same-day
    // credits reach the class accounts in the retail window.
    for (class, &share) in allocations.iter().enumerate().filter(|(_, amount)| **amount > 0) {
        let id = format!("retail-income:{center}:{minute}:income:{class}");
        let household = format!("account:cohort:producers:{center}:{class}");
        let credit = w.ledger.posted_amount(&id, crate::formal_ledger::SOURCE, &household,
            "producer_receipts", &center).expect("missing retail wage credit");
        assert_eq!(w.ledger.payment_minute(&id), Some(minute));
        assert!(i128::from(credit) >= share);
    }
    eprintln!("enrolled market {market} minute={minute} invoice={reference} sale={sale} retail={allocations:?} remitted={paid}");
    assert!(sale > 0 && paid > 0);
    check(&w, p, 1, Some([200, 300, 60]), false);

    // Use an actual commissioned, self-funded lot from the closing book.
    // Keep the previous roster until dispatch to check that it earns no seat.
    let mut candidates: Vec<_> = w.industrial_plants().filter(|(p, _)| {
        p.outputs.len() == 1 && !p.outputs.contains_key("electricity_service")
            && !p.inputs.contains_key("electricity_service") && p.resource_lot().is_none()
            && p.recipe != "oil_refinery" && p.shift_hours() >= LESSON_HOURS_PER_DAY as i64
            && w.organization(&p.organization()).and_then(|o| o.firm.as_deref()) == Some(p.firm().as_str())
            && w.settled_industry_posts(&p.firm(), 1).is_some_and(|[a, _, e]| a > 0 && e > 0)
            && w.industrial_shift_principal(p) == Some((p.organization(), p.firm()))
    }).map(|(p, _)| p.clone()).collect();
    // The opening steelworks has 830 ordinary and 370 skilled posts,
    // including 30 engineers. Prefer live steel orders, never create one.
    candidates.sort_by_key(|p| p.recipe != "steelworks");
    w.enterprises.industry_daily_batches.clear();
    let minute = 2 * MINUTES_PER_DAY;
    let (mut orders, mut ready_quotes) = (0, 0);
    for p in candidates {
        let center = w.credit_center(&p)?;
        if w.administrative_market_book().and_then(|b| b.pool_markets.get(&p.labor_pool)) != Some(&center) {
            continue;
        }
        let live = p.shift_stock(w.enterprises.material_stock(&p.firm()), w.private_credit().sites.get(&p.organization()));
        let (good, &lot) = live.outputs.first_key_value().unwrap();
        let commissioned = w.macro_economy.plant_commission(&live, &center, good, lot);
        if commissioned <= 0 || live.shift_capacity() <= 0 { continue; }
        orders += 1;
        let Some(posts) = p.settled_trade_posts(2, 1, live.workers_per_batch) else { continue };
        if IndustrialPlant::training_pairs(posts)[1] == 0 { continue; }
        let (mut costs, mut ready) = (Vec::new(), false);
        w.macro_economy.process_industrial_shift(&live, &center, one(&live), 10_000,
            true, None, None, &mut w.ledger, minute, None, ShiftFunding::Measure(&mut costs, &mut ready),
            None, false, 0, 0., None, &mut None, None)?;
        if !ready || costs != [0] { continue; }
        ready_quotes += 1;
        check(&w, &p, 2, None, false);
        if !dispatch(&mut w, &live, &center, minute, None)? { continue; }
        let wage = format!("private-wage:{}:{minute}", p.site());
        let workers = format!("account:cohort:producers:{center}:0");
        let paid = w.ledger.posted_amount(&wage, &live.account(), &workers, "wage", &p.site())
            .expect("completed self-funded shift lacks a direct employer wage transfer");
        assert_eq!(w.ledger.payment_minute(&wage), Some(minute));
        assert!(paid > 0 && !w.ledger.disputed(&wage));
        eprintln!("local {} commissioned={commissioned} public_grant=0 minute={minute} wage={wage} payer={} paid={paid}", p.firm(), live.account());
        check(&w, &p, 2, Some(posts), true);
        return Ok(());
    }
    panic!("no self-funded engineering sample on the closing order book: orders={orders} ready_zero_quotes={ready_quotes}")
}
