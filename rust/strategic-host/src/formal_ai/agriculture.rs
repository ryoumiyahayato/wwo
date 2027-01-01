//! Four-week rural investment. A funded plot needs a crop site, an agricultural
//! season, an available crew and a counterparty with stock; orders are not grants.
use super::*;
#[path = "agriculture_trials.rs"]
mod trials;
#[path = "agriculture_observations.rs"]
mod observations;
#[path = "agriculture_machinery.rs"]
mod machinery;
#[path = "agriculture_tractor.rs"]
mod tractor;
#[path = "agriculture_orders.rs"]
mod orders;
#[path = "agriculture_learning.rs"]
mod learning;
#[path = "agriculture_variety.rs"]
mod variety;
use crate::{
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_macro::{ag_modernization::{Field, CEREALS}, LocalInputs},
    l0_seasons::{CropPhase, Shock},
    resource_geography::district_natural_traits,
};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn prepare_farm_improvements(
        &mut self, day: i64, minute: i64, inputs: &mut BTreeMap<String,LocalInputs>,
    ) -> io::Result<()> {
        if day < 1 { return Ok(()); }
        self.expire_field_orders(day);
        self.technology_v2.varieties.offers.clear();
        let indices = CEREALS.map(|id| self.macro_economy.commodity_index(id).expect("standard cereal"));
        let calendar = Arc::clone(&self.ai_calendar);
        let due = &calendar.days[(day-1).rem_euclid(REVIEW_DAYS) as usize].taxes;
        let mut public_budgets = BTreeMap::<String, i64>::new();
        let mut private_budgets = BTreeMap::<String, i64>::new();
        let mut wages = BTreeMap::<String, i64>::new();
        for unit in due {
            for &d in &calendar.jurisdictions[unit].districts {
                let Some((center,_)) = self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&d)) else { continue; };
                let Some(node) = self.macro_economy.local.get(center).filter(|n| n.unit == *unit) else {continue};
                let Some(slot) = self.district_resources.districts.get(&d) else {continue};
                if self.administration().get(d).is_none_or(|s|s.contested) {continue;}
                let prior = node.farm_fields.get(&d).copied();
                if prior.is_some_and(|f| day - f.reviewed < REVIEW_DAYS) {continue;}
                let Some((good, base, _)) = slot.annual_slots().filter(|(g,cap,crop)|*crop && *cap > 0. && indices.contains(g)
                    && prior.is_none_or(|f| indices[usize::from(f.crop)] == *g))
                    .max_by(|a,b|a.1.total_cmp(&b.1).then(a.0.cmp(&b.0))) else {continue};
                let k = indices.iter().position(|&index| index == good).unwrap();
                let mut field = prior.unwrap_or(Field {crop:k as u8, ..Default::default()});
                field.harvested_kg = 0;
                field.trial_grams = 0;
                field.before_grams=0;
                field.control_grams=0;
                field.retained_kg = 0;
                let center = center.clone();
                let Some(input) = inputs.get_mut(&center) else {continue};
                let rate = *wages.entry(center.clone()).or_insert_with(||node.paid_sector_work(minute).into_iter()
                    .filter_map(|(r,_)|r).max().unwrap_or(0));
                let Some(crop) = self.district_crop_day(d,self.clock.current_day()) else {continue};
                let rain = district_natural_traits(d).and_then(|s|s.annual_precipitation_mm)
                    .filter(|r| r.is_finite() && *r>0.).unwrap_or(0.);
                let hectares = (base*365.).floor().clamp(0., 40.) as u32; // one-tonne annual cereal plot equivalents
                if hectares == 0 {continue;}
                // Do not book a second project against occupied land. Operate the one
                // installed scheme. Without recorded precipitation it cannot retain water.
                let before = field.stage;
                let mut sponsors = Vec::with_capacity(2);
                let mut plot_budget = BTreeMap::new();
                let mut budgets = &mut public_budgets;
                if before == 0 || !field.private_works {
                    if let Some(owner) = self.fiscal_district_owner(d).map(str::to_owned) {
                        if let Some(payer) = self.ledger.default_account(&owner).map(|a|a.account_id.to_owned())
                            .filter(|p|p==&format!("account:treasury:{owner}")) {
                            // A player mandate funds one plot. Works and adoption share
                            // the same review cap, with no carry to another district.
                            let room = if self.player_directs(&owner) {
                                budgets = &mut plot_budget;
                                let limit = self.technology_v2.field_orders.get(&d)
                                    .filter(|o| o.owner == owner && o.center == center && o.crop == field.crop
                                        && o.signed_day < day)
                                    .map_or(0, |o| o.cap.min(self.discretionary_cash(&owner)));
                                budgets.insert(owner.clone(),limit);
                                limit
                            } else {
                                *budgets.entry(owner.clone()).or_insert_with(||self.discretionary_cash(&owner)/28)
                            };
                            sponsors.push((false,owner,payer,room));
                        }
                    }
                }
                // The catchment's existing proprietor purse can subscribe private capital to a rural
                // works. This conveys no deed and does not assume the town's merchants own this land.
                if (before == 0 || field.private_works) && input.classes[3]>0. {
                    if let Ok(payer) = self.ledger.opening_proprietor_account(&center) {
                        let available=self.ledger.opening_cash_available(&payer)?;
                        let room=*private_budgets.entry(center.clone()).or_insert_with(||
                            available.saturating_sub(input.reserved_household_cash[3].max(0.).ceil() as i64).max(0)/28);
                        sponsors.push((true,center.clone(),payer,room));
                    }
                }
                if before == 3 {
                    // 4,000 m² effective runoff catchment. No refill in a dry shock;
                    // the 2,000 m³ impoundment cannot supply an unlimited drought.
                    let runoff=if matches!(crop.shock, Shock::Drought|Shock::WeakMonsoon) {0}
                        else {(rain*4.*28./365.).floor().clamp(0.,2000.) as u32};
                    field.stored_m3=field.stored_m3.saturating_add(runoff).min(2000);
                }
                for (private, name, payer, room) in sponsors {
                    if rate<=0 || room<=0 {continue;}
                    let cost = if before<3 && rain>0. {
                        // Lay channels, install pump, seal basin; each tranche also pays its crew.
                        let (cement, machinery, hours) = [(1000,25,48),(1800,90,72),(1200,30,40)][usize::from(before)];
                        let cost=self.purchase_field_lot(&center,d,minute,day,"works",&payer,room,rate,hours,
                            &[("cement",cement),("machinery",machinery)],input)?;
                        if cost>0 {field.stage+=1; field.private_works=private;}
                        cost
                    } else if before==3 && field.stored_m3>0 {
                        let water=field.stored_m3.min(hectares*30);
                        let cost=self.purchase_field_lot(&center,d,minute,day,"pump",&payer,room,rate,16,
                            &[("coal",(i64::from(water)+7)/8),("machinery",2)],input)?;
                        if cost>0 {field.stored_m3-=water; field.water.add(day,water,56,4000);}
                        cost
                    } else {0};
                    if cost>0 {
                        let pool=if private {&mut private_budgets} else {&mut *budgets};
                        *pool.get_mut(&name).unwrap()-=cost;
                        // Commit the paid tranche before the independently fallible field dressing.
                        field.reviewed=day;
                        self.macro_economy.local.get_mut(&center).unwrap().farm_fields.insert(d,field);
                        break;
                    }
                }
                let dressed = before == 3 && self.operate_field_trials(&center,d,day,minute,rate,
                    hectares,crop.phase,&mut field,input,budgets)?;
                if !dressed && crop.phase != CropPhase::Dormant && rate>0 && input.classes[1] > 0. {
                    if let Ok(payer) = self.ledger.opening_class_account(&center,1) {
                        let balance=self.ledger.opening_cash_available(&payer)?;
                        let protected=input.reserved_household_cash[1].max(0.).ceil() as i64;
                        // Spend only a bounded discretionary share, not the entire farming-class wallet.
                        let room=balance.saturating_sub(protected).max(0)/28;
                        let blocks = hectares.min(10);
                        // A complete dressing of both existing catalogue materials. Reduce the treated area
                        // rather than issuing paper fertility when one material or the crew is unavailable.
                        for n in (1..=blocks).rev() {
                            let amount = i64::from(n);
                            let cost = self.purchase_field_lot(&center,d,minute,day,"dress",&payer,room,rate,amount*2,
                                &[("phosphate_guano",amount*20),("nitrates",amount*25)],input)?;
                            if cost>0 {
                                field.soil.add(day,n*160,112,hectares*200);
                                break;
                            }
                        }
                    }
                }
                if before==3 && !field.private_works && hectares==40 && matches!(field.crop,0|3)
                    && self.clock.current_date().year>=1930 {
                    if let Some(owner)=self.fiscal_district_owner(d).map(str::to_owned) {
                        let local=crate::calendar::date_at_day(day-1).0>=1930 && (!self.player_directs(&owner)
                            || self.technology_v2.field_orders.get(&d).is_some_and(|o|o.local_trials))
                            && ["mendelian_breeding","seed_testing"].into_iter()
                                .all(|id|self.technology_known_by(&owner,id,day-1));
                        if let Some(&cap)=budgets.get(&owner).filter(|&&n|n>0 && rate>0
                            && (local || self.clock.current_date().year>=1945)) {
                            self.technology_v2.varieties.offers.entry(center.clone()).or_default()
                                .push(crate::formal_macro::ag_modernization::seed::Offer{owner,crop:field.crop,plot:d,cap,rate,local});
                        }
                    }
                }
                if field.stage>0 || field.soil.daily(day)>0. || prior.is_some() {
                    field.reviewed=day;
                    self.macro_economy.local.get_mut(&center).unwrap().farm_fields.insert(d,field);
                }
            }
        }
        self.prepare_seed_strips(day,inputs,&public_budgets)?;
        // Only daily readout: no purchases, allocation, or search for candidate fields here.
        for (center,input) in inputs {
            if let Some(node) = self.macro_economy.local.get(center) {
                input.resources.bind_farm_fields(day, &node.farm_fields, &indices);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn purchase_field_lot(&mut self, center:&str,d:AdminId,minute:i64,day:i64,action:&str,
        payer:&str,budget:i64,rate:i64,work:i64,lots:&[(&str,i64)],input:&mut LocalInputs) -> io::Result<i64> {
        let Some(hours)=input.resources.district_budget(d) else {return Ok(0)};
        if work as f64 > hours.min(input.hours) {return Ok(0);}
        let Some(wage)=work.checked_mul(rate).filter(|&v| v>0 && v<budget) else {return Ok(0)};
        let node=&self.macro_economy.local[center];
        let unit=node.unit.clone();
        let market=self.macro_economy.markets()[&unit].id.clone();
        let seller=Ledger::market_account_id(&market);
        let Ok(worker)=self.ledger.opening_class_account(center,0) else {return Ok(0)};
        let Some(cost)=lots.iter().try_fold(0_i64,|sum,&(g,q)| sum.checked_add(
            self.macro_economy.construction_input_quote(&unit,center,g,q).ok().filter(|&v|v>0)?)) else {return Ok(0)};
        let Some(total)=cost.checked_add(wage).filter(|&v|v<=budget) else {return Ok(0)};
        if node.receipts_due>MAX_AMOUNT-cost || self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<cost
            || self.ledger.opening_cash_available(payer)?<total {return Ok(0);}
        let key=format!("farm-field:{}:{day}:{action}",d.index());
        let wage_id=format!("{key}:pay");
        let ids=lots.iter().map(|(g,_)|format!("{key}:{g}")).collect::<Vec<_>>();
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit,center,lots,|prices|{
            let mut legs=vec![PaymentLeg{id:&wage_id,from:payer,to:&worker,amount:wage,kind:"wage",reference:center}];
            for (((g,_),id),&amount) in lots.iter().zip(&ids).zip(prices) {
                legs.push(PaymentLeg{id,from:payer,to:&seller,amount,kind:"goods",reference:g});
            }
            ledger.with_market_seller(&market,|l|l.batch_payment(&key,&legs,minute,&BTreeMap::new()))
        })?;
        *hours-=work as f64; input.hours-=work as f64;
        Ok(total)
    }
}
