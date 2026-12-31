//! Staggered civil engineering, using located urban demand and existing treasury,
//! manual-household and goods-collector accounts. Work is done before today's shops.
use super::*;
use crate::{
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_macro::{LocalInputs, civic_upkeep::TownWorks},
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
const SERVICE_HOURS: [u32; 4] = [165, 110, 450, 95];

impl InitialWorld {
    /// Supply, not a claim of individual water consumption or passenger ticket sales.
    pub fn district_municipal_services(&self, district: AdminId) -> Option<[u64; 4]> {
        let (center, _) = self.administrative_market_book()?.districts.get(&district)?;
        let works = self.macro_economy.local.get(center)?.town_works.get(&district)?;
        Some(works.deliveries(self.clock.current_day()))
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
            for (district,center,urban) in places {
                let local = priority(&district,urban);
                let share = (budget.max(0) as u128 * local / weight) as i64;
                weight -= local;
                let Some(input) = inputs.get_mut(&center) else { continue; };
                let Some(node) = self.macro_economy.local.get(&center) else { continue; };
                let rate = *wages.entry(center.clone()).or_insert_with(||
                    node.paid_sector_work(minute).into_iter().filter_map(|(rate,_)|rate).max().unwrap_or(0));
                if rate > 0 && share > 0 {
                    budget -= self.buy_municipal_term(&owner, district, &center, day, minute, urban,
                        share, rate, input,&mut slots,crowd.get(&district).is_some_and(|&v|v>0))?;
                }
            }
        }
        Ok(())
    }

    fn buy_municipal_term(&mut self, owner: &str, d: AdminId, center: &str, day: i64, minute: i64,
        urban: u64, budget: i64, rate: i64, input: &mut LocalInputs,new_slots:&mut usize,crowded:bool) -> io::Result<i64> {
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
        works.served=[0;4];
        works.service_day=None;
        // Maintain existing works first. Rotate construction priority to avoid permanently
        // starving the last utility when a place can afford only one tranche at a time.
        let phase = (d.index() + (day / REVIEW_DAYS) as usize) % 4;
        let before = works.stage;
        let local_grid = node.goods.get("electricity_service").is_some_and(|g| g.produced > 0.);
        let rain = district_natural_traits(d).and_then(|t|t.annual_precipitation_mm)
            .filter(|x|x.is_finite() && *x>0.).unwrap_or(0.);
        for operating in [true,false] {
            for k in 0..4 {
                // Leave maintenance and contracted phases in their original
                // order. Prefer a new sewer only on an uncommitted site.
                let start = if !operating && crowded && before.iter().all(|&s|s==0) { 1 } else { phase };
                let i=(start+k)%4;
                if operating != (before[i] == TownWorks::STAGES[i]) { continue; }
                if i==0 && rain==0. {continue;}
                let existing=works.blocks[i];
                if existing==0 && *new_slots==0 {continue;}
                if existing>0 && !operating && self.municipal_sponsor(&works,d,i).is_some_and(|s|s!=owner) {
                    continue;
                }
                let max_blocks=if existing==0 {urban.div_ceil(500).min(16) as u8} else {existing};
                // Running fewer installed blocks is possible; a partly built unit must keep
                // the original scale and needs its whole next bill of materials.
                for blocks in (1..=max_blocks).rev() {
                    if !operating && existing>0 && blocks!=existing {break;}
                    let n=i64::from(blocks);
                    let work=u32::from(blocks)*if operating {SERVICE_HOURS[i]} else {BUILD_HOURS[i]};
                    if f64::from(work)>hours.min(input.hours) {continue;}
                    let Some(pay)=rate.checked_mul(i64::from(work)).filter(|&p|p>0 && p<=remaining) else{continue;};
                    let electric_lamps = i == 3 && (works.electric_lamps || existing == 0 && local_grid);
                    let lots: Vec<_> = if operating {
                        vec![("coal", if electric_lamps { 2200*n } else { FUEL[i]*n })]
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
                    self.macro_economy.purchase_construction_inputs(&unit,center,&lots,|prices|{
                        let mut legs=vec![PaymentLeg{id:&wage_id,from:&payer,to:&worker,amount:pay,kind:"wage",reference:center}];
                        for (((good,_),id),amount) in lots.iter().zip(&ids).zip(prices) {
                            legs.push(PaymentLeg{id,from:&payer,to:&seller,amount:*amount,kind:"goods",reference:good});
                        }
                        ledger.with_market_seller(&market,|l|l.batch_payment(&key,&legs,minute,&BTreeMap::new()))
                    })?;
                    remaining-=goods+pay; *hours-=f64::from(work); input.hours-=f64::from(work);
                    if operating {
                        let residents=urban.min(500*u64::from(blocks)) as u32;
                        works.served[i]=match i {
                            // Covered collecting area of 4,000 m² per block, with a cistern.
                            // 1 mm on 1 m² = 1 litre; never pump more than the local intake.
                            0 => residents.min((rain*4000.*f64::from(blocks)/365./14.).floor() as u32),
                            1 => residents, 2 => residents.min(320*u32::from(blocks)),
                            _ => residents.min(32*u32::from(blocks)),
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
            market.town_works.insert(d,works);
        }
        Ok(budget-remaining)
    }
}
