//! Staggered civil engineering, using located urban demand and existing treasury,
//! manual-household and goods-collector accounts. Work is done before today's shops.
use super::*;
#[path = "municipal_works/clichy.rs"]
mod clichy;
#[path = "municipal_works/halles.rs"]
mod halles;
use crate::{
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_macro::{LocalInputs, civic_upkeep::TownWorks, paris_lighting as lamps, ParisLightingService},
    resource_geography::district_natural_traits,
};

const BUILD: [[i64; 5]; 4] = [
    [6500, 12000, 60, 500, 450],   // covered collecting cistern, pipes, and pump
    [2000, 24000, 40, 1800, 180], // sewer outfall, masonry, and lifting pump
    [9500, 5000, 850, 3200, 800], // rail, sleepers, overhead conductors, traction plant
    [1400, 400, 80, 500, 260],    // local gas works, mains and lamp standards
];
const MATERIAL: [&str; 5] = ["steel", "cement", "copper", "lumber", "machinery"];
// Per service block, per four-week review. Milli-units of the site's real coal supply.
// Coal fires pumping engines, the tram generating station or the local gas retort.
const FUEL: [i64; 4] = [280, 220, 2800, 1750];
const BUILD_HOURS: [u32; 4] = [120, 160, 200, 80];
const SERVICE_HOURS: [u32; 4] = [165, 110, 450, lamps::SERVICE_HOURS];

fn service_fuel(works:&TownWorks,i:usize)->i64 {
    if i==3 && works.electric_lamps {2200} else {FUEL[i]}
}

fn usable_rain(d:AdminId)->f64 {
    district_natural_traits(d).and_then(|t|t.annual_precipitation_mm)
        .filter(|x|x.is_finite() && *x>0.).unwrap_or(0.)
}

impl InitialWorld {
    // Only competing installations count. A prior unpriced or unsigned legacy
    // stage remains operable under the old rule, without authorizing a study.
    fn coal_plan(&self, owner:&str, center:&str, works:&TownWorks, rain:f64, phase:usize,
        rate:i64, budget:i64, hours:f64, crowded:bool, lighting:Option<(i128,f64)>)->Option<[u8;4]> {
        let mut cap=[0_u8;4];
        for i in 0..4 {
            if works.stage[i]!=TownWorks::STAGES[i] || i==0 && rain==0. {continue;}
            if works.sponsor[i].as_deref()!=Some(owner) || works.construction_paid[i]<=0 {return None;}
            cap[i]=works.blocks[i];
        }
        if cap.iter().filter(|&&n|n>0).count()<2 {return None;}
        let node=self.macro_economy.local.get(center)?;
        let quote=|q|self.macro_economy.construction_input_quote(&node.unit,center,"coal",q).ok();
        let fuel=|i|service_fuel(works,i);
        let full=(0..4).map(|i|fuel(i)*i64::from(cap[i])).sum::<i64>();
        let coal=node.goods.get("coal")?;
        let market=self.macro_economy.markets().get(&node.unit)?;
        if coal.inventory.min(market.commodities.get("coal")?.inventory)*1000.>=full as f64 {return None;}
        let worker=self.ledger.opening_class_account(center,0).ok()?;
        let payroll=self.ledger.room_for_receipt(&worker)?;
        let sales=(MAX_AMOUNT-node.receipts_due).min(self.ledger.room_for_receipt(
            &Ledger::market_account_id(&market.id)).unwrap_or(MAX_AMOUNT));
        let feasible=|counts:[u8;4]|->Option<()> {
            let (mut cost,mut qty,mut labor,mut wages)=(0_i64,0_i64,0_i64,0_i64);
            for (i,n) in counts.into_iter().enumerate() {
                if n==0 {continue;}
                if n>cap[i] {return None;}
                let need=fuel(i)*i64::from(n);
                qty+=need;
                // Separate invoices have separate rounding. The aggregate
                // quote checks only availability across all reservations.
                cost=cost.checked_add(quote(need).filter(|&v|v>0)?)?;
                let work=SERVICE_HOURS[i]*u32::from(n);
                labor+=i64::from(work);
                let pay=if let (3,Some(sample))=(i,lighting) {
                    for (g,q) in lamps::fuel(n,works.electric_lamps) {
                        if g!="coal" {
                            let price=self.macro_economy.construction_input_quote(&node.unit,center,g,q).ok()?;
                            if price<=0 {return None;}
                            cost=cost.checked_add(price)?;
                        }
                    }
                    lamps::wage_bill(sample,work)?.paid_centimes
                } else {rate.checked_mul(i64::from(work))?};
                if pay<=0 {return None;}
                wages=wages.checked_add(pay)?;
            }
            ((labor as f64)<=hours && wages>0 && wages<=payroll && cost<=sales
                && cost.checked_add(wages)?<=budget && quote(qty).is_some()).then_some(())
        };
        // At most 11 subsets of two or more services. Use the usual turn
        // order for ties. A flagged sewer need must retain its first block.
        let mut plan=None;
        let mut best=1;
        for mask in (1_u8..16).rev() {
            if mask.count_ones()<=best {continue;}
            let mut counts=[0_u8;4];
            for k in 0..4 {counts[(phase+k)%4]=(mask>>(3-k))&1;}
            if crowded && cap[1]>0 && counts[1]==0 {continue;}
            if feasible(counts).is_some() {plan=Some(counts);best=mask.count_ones();}
        }
        let mut result=plan?;
        for k in 0..4 {
            let i=(phase+k)%4;
            if result[i]==0 {continue;}
            for n in (2..=cap[i]).rev() {
                let mut candidate=result;
                candidate[i]=n;
                if feasible(candidate).is_some() {result=candidate;break;}
            }
        }
        Some(result)
    }

    pub(in crate::formal_bootstrap) fn planning_research_site(&self,owner:&str)->bool {
        if self.clock.current_date().year<1918 || self.political_organization(owner).is_none()
            || self.org_registry.allocation.stopped(owner,"services") {return false;}
        let Some(book)=self.administrative_market_book() else {return false};
        let budget=self.public_works_limits(owner)[1];
        if budget<=0 {return false;}
        let minute=self.clock.snapshot().total_minutes;
        self.macro_economy.local.iter().any(|(center,node)|node.town_works.iter().any(|(&d,works)|{
            if works.sponsor.iter().filter(|s|s.as_deref()==Some(owner)).count()<2
                || self.fiscal_district_owner(d)!=Some(owner)
                || self.administration().get(d).is_none_or(|a|a.contested)
                || book.districts.get(&d).is_none_or(|(c,_)|c!=center)
                || !book.nodes.get(center).is_some_and(|n|n.unit==node.unit &&
                    n.population.district_urban_residents.get(&d).is_some_and(|&u|u>=500)) {return false;}
            let Some(rate)=node.paid_sector_work(minute).into_iter().filter_map(|(r,_)|r).max() else {return false};
            // Only actual settlement below knows the next district hours
            // and budget share. The study reserves neither.
            let lighting=(self.economic_opening.industry_service() && center==lamps::CENTER)
                .then(||node.industry_wage_sample(minute));
            self.coal_plan(owner,center,works,usable_rain(d),0,rate,budget,f64::INFINITY,false,lighting).is_some()
        }))
    }
}

impl InitialWorld {
    // One block is the minimum indivisible first stage. The meeting cannot reserve
    // the quotation, labour or budget share. All three are checked again on site.
    pub(in crate::formal_bootstrap) fn municipal_options(&self,owner:&str,only:Option<AdminId>)->Vec<(AdminId,u8)>{
        if self.org_registry.allocation.stopped(owner,"services") || self.allocation_room(owner)==0
            || self.ledger.default_account(owner).is_none_or(|a|a.account_id!=format!("account:treasury:{owner}") || a.available<=0){
            return vec![];
        }
        let Some(book)=self.administrative_market_book() else{return vec![]};
        let cap=self.public_works_limits(owner)[1];
        if cap<=0{return vec![];}
        let mut choices=Vec::new();
        for area in self.ai_calendar.jurisdictions.values(){
            for &d in &area.districts {
                if only.is_some_and(|one|one!=d) || self.fiscal_district_owner(d)!=Some(owner){continue;}
                let Some((center,_))=book.districts.get(&d) else{continue};
                let Some(node)=self.macro_economy.local.get(center) else{continue};
                let Some(&urban)=book.nodes.get(center).filter(|n|n.unit==node.unit)
                    .and_then(|n|n.population.district_urban_residents.get(&d)).filter(|&&u|u>=500) else{continue};
                let Some(rate)=node.paid_sector_work(self.clock.snapshot().total_minutes).into_iter()
                    .filter_map(|(r,_)|r).max().filter(|&v|v>0) else{continue};
                let w=node.town_works.get(&d);
                if w.is_some_and(|t|t.stage.iter().enumerate().any(|(i,&s)|s>0 && s<TownWorks::STAGES[i])){continue;}
                for i in 0..4 {
                    if w.is_some_and(|t|t.stage[i]>0) || i==0 && usable_rain(d)==0.{continue;}
                    let bill=if i==3 && node.goods.get("electricity_service").is_some_and(|g|g.produced>0.
                        && (!self.economic_opening.industry_lighting() || center!=lamps::CENTER
                            || self.paris_lighting_precedent(self.clock.current_day()+1,center,g.produced))){
                        [1400,400,320,500,420]
                    }else{BUILD[i]};
                    let Some(pay)=rate.checked_mul(i64::from(BUILD_HOURS[i])) else{continue};
                    if MATERIAL.into_iter().zip(bill).try_fold(pay,|sum,(good,q)|sum.checked_add(
                        self.macro_economy.construction_input_quote(&node.unit,center,good,q).ok().filter(|&v|v>0)?))
                        .is_some_and(|total|total<=cap){choices.push((std::cmp::Reverse(urban),d,i as u8));}
                }
            }
        }
        choices.sort_unstable();
        choices.into_iter().take(12).map(|(_,d,i)|(d,i)).collect()
    }

    // Engineering precedent for a new self-powered lighting works only.
    // Never grants a connection or purchases electricity. Use the same
    // settled batches before and after restore, even after a PM change.
    fn paris_lighting_precedent(&self, day: i64, center: &str, produced: f64) -> bool {
        let prior = day - 1;
        if prior < 1 || self.macro_economy.last_settlement_hour() != prior * 24 { return false; }
        let total = (produced * 1000.).round() as i64;
        let mut registered = 0_i64;
        let mut other = false;
        for (firm, &batches) in &self.enterprises.industry_daily_batches {
            let Some(base) = self.funded_site_base(firm) else { continue };
            if base.recipe != "thermal_power" || self.credit_center(base).ok().as_deref() != Some(center) {
                continue;
            }
            // Actual dispatch already reflects outages and capacity limits.
            // For financed lines require the same day's physical production
            // record, never today's expanded or reduced installation.
            let org = base.organization();
            let credit = self.private_credit();
            let Some(method) = self.enterprises.lines.get(firm).and_then(|line| line.method_on(prior))
                else { return false };
            if let Some(site) = credit.sites.get(&org).filter(|s| prior > s.enrolled_day) {
                if site.firm != *firm || site.site != base.site() || !credit.production.iter().rev().any(|p|
                    p.day == prior && p.organization == org && p.batches == batches && p.workers > 0) {
                    return false;
                }
            } else if batches > base.daily_capacity * i64::from(method.batches_per_day) {
                return false;
            }
            let batch = method.batch(base.batch_scale());
            let units = i64::from(batch.outputs_milli.get("electricity_service").copied().unwrap_or(0));
            if units <= 0 || batches <= 0 { return false; }
            let recorded = (self.economic_opening.industry_clichy_dispatch() && firm == "firm:paris_clichy_1890")
                .then(|| self.macro_economy.local.get(center)?.clichy_generation(prior, batches)).flatten();
            let Some(sum) = recorded.or_else(|| batches.checked_mul(units))
                .and_then(|q| registered.checked_add(q)) else { return false };
            registered = sum;
            other |= firm != "firm:paris_clichy_1890";
        }
        other && registered == total
    }

    /// Supply, not a claim of individual water consumption or passenger ticket sales.
    pub fn district_municipal_services(&self, district: AdminId) -> Option<[u64; 4]> {
        let (center, _) = self.administrative_market_book()?.districts.get(&district)?;
        let works = self.macro_economy.local.get(center)?.town_works.get(&district)?;
        Some(works.deliveries(self.clock.current_day()))
    }

    /// A treasury payment buys a term of service, not an electricity sale.
    /// Consult the remaining ledger legs after a restore. They record money
    /// only, so do not reconstruct tonnage, hours or crews from lamp counts.
    pub fn paris_lighting_service(&self, district: AdminId) -> Option<ParisLightingService> {
        if !self.economic_opening.industry_service() { return None; }
        let (center, _) = self.administrative_market_book()?.districts.get(&district)?;
        if center != lamps::CENTER { return None; }
        let node = self.macro_economy.local.get(center)?;
        let works = node.town_works.get(&district)?;
        if works.stage[3] == 0 { return None; }
        let day = self.clock.current_day();
        let installed = works.stage[3] == TownWorks::STAGES[3];
        let served = works.deliveries(day)[3] as u32;
        let service_day = works.service_day.filter(|_| served > 0);
        let review = works.last_review.filter(|d| (0..REVIEW_DAYS).contains(&(day - d)));
        let receipt = works.lamp_receipt.as_deref().filter(|r| Some(r.day) == review);
        let key = review.map(|d| format!("municipality:{}:{d}:3", district.index()))
            .filter(|key| self.ledger.has_payment_batch(key));
        let payment = |good: &str| {
            let key = key.as_ref()?;
            let id = format!("{key}:{good}");
            let owner = self.ledger.payment_party(&id, true)?;
            let payer = format!("account:treasury:{owner}");
            if good == "pay" {
                let worker = self.ledger.opening_class_account(center, 0).ok()?;
                self.ledger.posted_amount(&id, &payer, &worker, "wage", center)
            } else {
                let seller = Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
                self.ledger.posted_amount(&id, &payer, &seller, "goods", good)
            }
        };
        let fuel = |id: &str| receipt.filter(|r| r.operating && Some(r.day) == service_day)
            .and_then(|r| r.lots.iter().find(|(g,_,_)| *g == id));
        let wage = receipt.map(|r| r.wage.paid_centimes).or_else(|| payment("pay"));
        let coal = fuel("coal");
        let coke = fuel("coke");
        let dark = lamps::dark_minutes(day);
        let gas_minutes = coal.zip(coke).map(|(c, k)|
            lamps::gas_minutes(c.1 as u64, k.1 as u64, served, dark));
        Some(ParisLightingService {
            electric: works.electric_lamps,
            installed_lamps: if installed { u32::from(works.blocks[3]) * lamps::LAMPS_PER_BLOCK } else { 0 },
            served_lamps: served, service_day, payment_day: wage.and(review),
            work_hours: receipt.map(|r| r.work),
            wage_centimes: wage,
            exact_wage_centimes: receipt.map(|r| r.wage.exact_centimes),
            rounding_centimes: receipt.map(|r| r.wage.paid_centimes as f64 - r.wage.exact_centimes),
            coal_centimes: coal.map(|c| c.2).or_else(|| payment("coal")),
            coke_centimes: coke.map(|c| c.2).or_else(|| payment("coke")),
            coal_kg: coal.map(|c| c.1), coke_kg: coke.map(|c| c.1),
            dark_minutes: dark, gas_minutes_per_lamp: gas_minutes,
        })
    }

    pub(in crate::formal_bootstrap) fn settle_municipal_works(&mut self, day: i64, minute: i64,
        inputs: &mut BTreeMap<String,LocalInputs>) -> io::Result<()> {
        if day < 1 { return Ok(()); }
        let mut limits=BTreeMap::new();
        let due = &self.ai_calendar.days[(day-1).rem_euclid(REVIEW_DAYS) as usize].taxes;
        let crowd = self.surveyed_crowding(day,due);
        self.settle_district_housing(day, minute, inputs,&mut limits,&crowd)?;
        let Some(book) = self.administrative_market_book.as_ref() else { return Ok(()) };
        let calendar = Arc::clone(&self.ai_calendar);
        let slot = (day - 1).rem_euclid(REVIEW_DAYS) as usize;
        let mut due = BTreeMap::<String, Vec<(AdminId, String, u64)>>::new();
        for unit in &calendar.days[slot].taxes {
            for &d in &calendar.jurisdictions[unit].districts {
                let Some((center,_)) = book.districts.get(&d) else { continue };
                let urban = book.nodes.get(center).filter(|n| n.unit == *unit).and_then(|n| n.population.district_urban_residents.get(&d))
                    .copied().unwrap_or(0);
                if urban < 500 || self.administration().get(d).is_none_or(|s| s.contested) { continue; }
                let Some(owner) = self.fiscal_district_owner(d) else { continue };
                if self.org_registry.allocation.stopped(owner,"services") { continue; }
                due.entry(owner.to_owned()).or_default().push((d,center.clone(),urban));
            }
        }
        let mut wages = BTreeMap::new();
        let mut paris_sample = None;
        for (owner, mut places) in due {
            // Keep most of the existing public appropriation available for schools, ordinary
            // upkeep and medical care; never substitute forecast receipts for spendable cash.
            let mut budget=limits.entry(owner.clone()).or_insert_with(||self.public_works_limits(&owner))[1];
            if budget<=0 {continue;}
            let mut slots=self.allocation_room(&owner);
            places.sort_by_key(|(d,center,_)|
                !self.macro_economy.local.get(center).and_then(|m|m.town_works.get(d))
                    .is_some_and(|works|(0..4).any(|i|works.stage[i]>0 && works.stage[i]<TownWorks::STAGES[i])));
            let priority = |d: &AdminId, urban:u64| u128::from(urban) *
                (10_000 + u128::from(crowd.get(d).copied().unwrap_or(0))/5);
            let mut weight = places.iter().map(|(d,_,u)|priority(d,*u)).sum::<u128>();
            let mut cellar = None;
            for (district,center,urban) in places {
                let local = priority(&district,urban);
                let share = (budget.max(0) as u128 * local / weight) as i64;
                weight -= local;
                let Some(input) = inputs.get_mut(&center) else { continue; };
                let Some(node) = self.macro_economy.local.get(&center) else { continue; };
                let rate = *wages.entry(center.clone()).or_insert_with(||
                    node.paid_sector_work(minute).into_iter().filter_map(|(rate,_)|rate).max().unwrap_or(0));
                let lighting = if self.economic_opening.industry_service() && center == lamps::CENTER {
                    Some(*paris_sample.get_or_insert_with(|| node.industry_wage_sample(minute)))
                } else { None };
                if share > 0 && (rate > 0 || lighting.is_some_and(|(paid, hours)| paid > 0 && hours > 0.)) {
                    let paid = self.buy_municipal_term(&owner, district, &center, day, minute, urban,
                        share, rate, lighting, input,&mut slots,crowd.get(&district).is_some_and(|&v|v>0))?;
                    budget -= paid;
                    if self.economic_opening.industry_clichy_arcs() && center == lamps::CENTER {
                        budget -= self.authorize_avenue(&owner, district, day, share - paid, false);
                    }
                } else if share > 0 && self.economic_opening.industry_halles_watch()
                    && center == lamps::CENTER && Some(district) == AdminId::from_pixel(lamps::carbon::PARIS) {
                    // No cleared wage sample for ordinary projects. Keep only
                    // the original share as a ceiling, not a cash reservation.
                    cellar = Some((district, share));
                }
            }
            // Preserve every district's existing works and their spending
            // order. Only this owner's unspent services balance can qualify.
            if let Some((district, share)) = cellar {
                self.authorize_avenue(&owner, district, day, share.min(budget), true);
            }
        }
        Ok(())
    }

    fn buy_municipal_term(&mut self, owner: &str, d: AdminId, center: &str, day: i64, minute: i64,
        urban: u64, budget: i64, rate: i64, lighting: Option<(i128, f64)>,
        input: &mut LocalInputs,new_slots:&mut usize,crowded:bool) -> io::Result<i64> {
        let node = &self.macro_economy.local[center];
        let unit = node.unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let mut works = node.town_works.get(&d).cloned().unwrap_or_default();
        if works.last_review.is_some_and(|prior| day-prior < REVIEW_DAYS) { return Ok(0); }
        let Some(treasury) = self.ledger.default_account(owner) else { return Ok(0); };
        let budget = budget.min(treasury.available);
        if budget <= 0 || treasury.account_id != format!("account:treasury:{owner}") { return Ok(0); }
        let payer = treasury.account_id.to_owned();
        let Ok(worker) = self.ledger.opening_class_account(center,0) else { return Ok(0); };
        let seller = Ledger::market_account_id(&market);
        let Some(hours) = input.resources.district_budget(d) else { return Ok(0); };
        let mut remaining = budget;
        // The current inspection has already paid repairs and collected rents.
        // Preserve the previous service window before resetting the counters.
        let prior=works.deliveries(day-1);
        let commute=crowded && works.stage[2]==0 && works.blocks[2]==0
            && prior[0]>0 && prior[1]>0
            && works.stage.iter().enumerate().all(|(i,&s)|s==0 || s==TownWorks::STAGES[i])
            && node.housing.as_ref().and_then(|h|h.districts.get(&d)).is_some_and(|h|
                h.last_review==Some(day) && h.leased>0 && h.price>0 && h.repair_needed()==0
                    && h.crowded_residents()>0)
            && self.research_foundation().society.practices.get("community_planning")
                .is_some_and(|r|i64::from(r.reference_year)<=crate::calendar::date_at_day(day).0);
        works.served=[0;4];
        works.service_day=None;
        works.lamp_receipt=None;
        // Maintain existing works first. Rotate construction priority to avoid permanently
        // starving the last utility when a place can afford only one tranche at a time.
        let phase = (d.index() + (day / REVIEW_DAYS) as usize) % 4;
        let before = works.stage;
        let local_order=self.local_construction_order(owner,d,day).filter(|&(_,i)|
            before[i]==0 && before.iter().enumerate().all(|(k,&s)|s==0 || s==TownWorks::STAGES[k])
            && !(crowded && before.iter().all(|&s|s==0) && i!=1));
        let local_grid = node.goods.get("electricity_service").is_some_and(|g| g.produced > 0.
            && (!self.economic_opening.industry_lighting() || center != "market:center:place:paris"
                || self.paris_lighting_precedent(day, center, g.produced)));
        let rain=usable_rain(d);
        let quotas=if before.iter().enumerate().filter(|&(i,&s)|s==TownWorks::STAGES[i]).count()>=2
            && self.technology_known_by(owner,"economic_planning",day-1) {
            self.coal_plan(owner,center,&works,rain,phase,rate,budget,hours.min(input.hours),crowded,lighting)
        } else {None};
        for operating in [true,false] {
            // Reorder only new starts, after the ordinary paid service pass.
            // An unfunded tram bid falls through to the other works.
            let start=if operating {phase}
                else if crowded && before.iter().all(|&s|s==0) {1}
                else if let Some((_,i))=local_order {i}
                else if commute && works.deliveries(day).iter().zip(before.iter())
                    .all(|(&n,&stage)|stage==0 || n>0) {2}
                else {phase};
            for k in 0..4 {
                let i=(start+k)%4;
                if operating != (before[i] == TownWorks::STAGES[i]) { continue; }
                // Only a new Paris lamp service term needs this crew.
                // The review interval above protects an earlier paid term.
                if i == 3 && operating && lighting.is_some()
                    && self.economic_opening.industry_lamp_watches()
                    && self.dynamic_crises.industry_effects(day).strikes(d) { continue; }
                if i==0 && rain==0. {continue;}
                let existing=works.blocks[i];
                if existing==0 && *new_slots==0 {continue;}
                if existing>0 && !operating && self.municipal_sponsor(&works,d,i).is_some_and(|s|s!=owner) {
                    continue;
                }
                let installed=if existing==0 {urban.div_ceil(500).min(16) as u8} else {existing};
                let max_blocks=if operating {quotas.map_or(installed,|q|q[i])} else {installed};
                // Running fewer installed blocks is possible; a partly built unit must keep
                // the original scale and needs its whole next bill of materials.
                for blocks in (1..=max_blocks).rev() {
                    if !operating && existing>0 && blocks!=existing {break;}
                    let n=i64::from(blocks);
                    let work=u32::from(blocks)*if operating {SERVICE_HOURS[i]} else {BUILD_HOURS[i]};
                    if f64::from(work)>hours.min(input.hours) {continue;}
                    let lamp_bill = if let (3, Some(sample)) = (i, lighting) {
                        let Some(bill) = lamps::wage_bill(sample, work) else { continue };
                        Some(bill)
                    } else { None };
                    let Some(pay) = lamp_bill.map(|b| b.paid_centimes)
                        .or_else(|| rate.checked_mul(i64::from(work)))
                        .filter(|&p| p > 0 && p <= remaining) else { continue };
                    let electric_lamps = i == 3 && (works.electric_lamps || existing == 0 && local_grid);
                    let lots: Vec<_> = if operating && lamp_bill.is_some() {
                        lamps::fuel(blocks, electric_lamps)
                    } else if operating {
                        vec![("coal", service_fuel(&works,i)*n)]
                    } else if electric_lamps {
                        MATERIAL.into_iter().zip([1400, 400, 320, 500, 420].map(|q|q*n)).collect()
                    }
                        else {MATERIAL.into_iter().zip(BUILD[i].map(|q|q*n)).collect()};
                    let Some(goods)=lots.iter().try_fold(0_i64,|sum,&(g,q)|
                        sum.checked_add(self.macro_economy.construction_input_quote(&unit,center,g,q).ok().filter(|&v|v>0)?))
                        else {continue;};
                    if goods>remaining-pay || self.macro_economy.local[center].receipts_due>MAX_AMOUNT-goods
                        || self.ledger.room_for_receipt(&worker).unwrap_or(0)<pay
                        || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<goods { continue; }
                    let key=format!("municipality:{}:{day}:{i}",d.index());
                    let wage_id=format!("{key}:pay");
                    let ids=lots.iter().map(|(g,_)|format!("{key}:{g}")).collect::<Vec<_>>();
                    let ledger=&mut self.ledger;
                    let mut receipt_lots = Vec::new();
                    self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                        let mut legs=vec![PaymentLeg{id:&wage_id,from:&payer,to:&worker,amount:pay,kind:"wage",reference:center}];
                        for (((good,_),id),amount) in lots.iter().zip(&ids).zip(prices) {
                            legs.push(PaymentLeg{id,from:&payer,to:&seller,amount:*amount,kind:"goods",reference:good});
                        }
                        if lamp_bill.is_some() {
                            receipt_lots.extend(lots.iter().zip(prices).map(|(&(g,q), &p)| (g,q,p)));
                        }
                        ledger.with_market_seller(&market,|l|l.batch_payment(&key,&legs,minute,&BTreeMap::new()))
                    })?;
                    if let Some(wage) = lamp_bill {
                        works.lamp_receipt = Some(Box::new(lamps::LampReceipt {
                            day, operating, work, wage, lots: receipt_lots,
                        }));
                    }
                    remaining-=goods+pay; *hours-=f64::from(work); input.hours-=f64::from(work);
                    if operating {
                        let residents=urban.min(500*u64::from(blocks)) as u32;
                        works.served[i]=match i {
                            // Covered collecting area of 4,000 m² per block, with a cistern.
                            // 1 mm on 1 m² = 1 litre; never pump more than the local intake.
                            0 => residents.min((rain*4000.*f64::from(blocks)/365./14.).floor() as u32),
                            1 => residents, 2 => residents.min(320*u32::from(blocks)),
                            _ => residents.min(lamps::LAMPS_PER_BLOCK*u32::from(blocks)),
                        };
                        works.service_day=Some(day);
                    } else {
                        if existing==0 {*new_slots-=1;}
                        works.sponsor[i]=Some(owner.to_owned());
                        works.construction_paid[i]=works.construction_paid[i].saturating_add(goods+pay);
                        works.stage[i]+=1;works.blocks[i]=blocks;
                        if i==3 {works.electric_lamps=electric_lamps;}
                    }
                    break;
                }
            }
        }
        // No empty record for a site that never secured a fully funded first tranche.
        if works.stage.iter().any(|&s|s>0) {
            works.last_review=Some(day);
            let market = self.macro_economy.local.get_mut(center).unwrap();
            market.register_town_service(day,works.deliveries(day));
            let started=local_order.filter(|&(_,i)|works.stage[i]>0);
            market.town_works.insert(d,works);
            if let Some((n,_))=started {self.record_local_start(owner,n)?;}
        }
        Ok(budget-remaining)
    }
}
