//! Apply public trials only to the completed public cereal plot. One invoice
//! date per operation pins its atomic wage and material batch in the ledger.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

pub(super) fn lowland(d: AdminId) -> bool {
    // Model screen for a flat, low catchment. Missing data never qualifies.
    district_natural_traits(d).is_some_and(|t| {
        t.mean_elevation_m.is_some_and(|m| m.is_finite() && m <= 50.)
            && t.mean_slope_deg.is_some_and(|s| (0. ..=2.).contains(&s))
    })
}

pub(super) fn fertility(d: AdminId) -> Option<f64> {
    district_natural_traits(d)?.soil_fertility_index.filter(|v| (0. ..=1.).contains(v))
}

pub(super) fn key(d: AdminId, day: i64, action: &str) -> String {
    format!("farm-field:{}:{day}:{action}", d.index())
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn field_research_subjects(&self, owner: &str) -> Vec<&'static str> {
        let year = self.clock.current_date().year;
        if year < 1910 { return vec![]; }
        let mut choices = BTreeSet::new();
        let now = self.clock.current_day();
        if self.received_seed_pair(owner,now) {choices.insert("regional_variety_trials");}
        if self.resistance_site(owner,now){choices.insert("disease_resistant_crops");}
        let mut first_grain=BTreeSet::new();
        for (center,node) in &self.macro_economy.local {
            for (&d, f) in &node.farm_fields {
                if f.stage != 3 || f.private_works || !(0..REVIEW_DAYS).contains(&(now - f.reviewed))
                    || self.fiscal_district_owner(d) != Some(owner)
                    || self.administration().get(d).is_none_or(|s| s.contested)
                    || !self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&d))
                        .is_some_and(|(id,_)| id == center) { continue; }
                if !["pump", "works"].iter().any(|a| {
                    let bill = format!("{}:pay", key(d, f.reviewed, a));
                    self.ledger.payment_party(&bill, true) == Some(owner)
                        && self.ledger.payment_minute(&bill) == Some(f.reviewed * MINUTES_PER_DAY)
                        && !self.ledger.disputed(&bill)
                }) { continue; }
                if fertility(d).is_some_and(|n| n < 0.6) { choices.insert("crop_rotation"); }
                if year>=1930 && matches!(f.crop,0|3) && !first_grain.insert((center,f.crop)) {
                    choices.extend(["field_trials","seed_testing","mendelian_breeding"]);
                }
                if year >= 1933 && lowland(d) { choices.insert("irrigation_drainage"); }
                if year >= 1946 && fertility(d).is_some_and(|n| n >= 0.4) {
                    choices.insert("soil_nutrient_analysis");
                }
                if year >= 1930 && !choices.contains("combine_harvesters")
                    && self.combine_site(center,d,f.crop,now+1).is_some() {
                    choices.insert("combine_harvesters");
                }
                if year >= 1935 && self.grain_drying_site(center,d,f.crop,now+1) {
                    choices.insert("mechanical_grain_drying");
                }
                if year >= 1924 && self.tractor_study_site(center,d,owner,f,now) {
                    choices.insert(if f.projects.tractor > 0 && year >= 1940 {
                        "universal_tractor_hitch"
                    } else {"row_crop_tractors"});
                }
                if choices.len() == 10 { return choices.into_iter().collect(); }
            }
        }
        choices.into_iter().collect()
    }

    pub(in crate::formal_bootstrap) fn field_project_receipts(&self) -> impl Iterator<Item=String> + '_ {
        self.macro_economy.local.values().flat_map(|node| node.farm_fields.iter().flat_map(|(&d,f)|
            f.projects.bills().into_iter().filter(|&(_, day)| day > 0)
                .map(move |(action,day)| key(d, day, action))))
            .chain(self.field_study_payments())
            .chain(self.seed_receipts())
    }

    // The first crop day is the day being settled, before the clock boundary.
    fn harvest_strip(&self, d: AdminId, day: i64) -> bool {
        [day - 1, day + REVIEW_DAYS - 2].into_iter().all(|n|
            self.district_crop_day(d,n).is_some_and(|c| c.phase == CropPhase::Harvest && c.output_bp > 0))
    }

    fn next_harvest(&self, d: AdminId, first: i64, day: i64) -> bool {
        if first == 0 || day <= first + 91 { return false; }
        // At the middle of the strip, 182 days later, only double-cropped
        // sites harvest again. Do not roll an unused credit into a third season.
        let twice = self.district_crop_day(d, first + 195).is_some_and(|c| c.phase == CropPhase::Harvest);
        let cycle = if twice { 182 } else { 365 };
        (day - first - cycle).abs() <= 55 && self.harvest_strip(d,day)
    }

    pub(in crate::formal_bootstrap) fn validate_field_projects(&self) -> io::Result<()> {
        self.validate_field_studies()?;
        self.validate_field_orders()?;
        self.validate_seed_trials()?;
        for (center,node) in &self.macro_economy.local {
            if !node.seasonal.validate_drying(&node.farm_fields,self.clock.current_day()) {
                return Err(invalid("unbacked dried grain in farmhouse stores"));
            }
            for (&d,f) in &node.farm_fields {
                let p = f.projects;
                if p == Default::default() { continue; }
                for (at,kg) in [(p.drying,p.dried_kg),(p.combine,p.combined_kg)] {
                    if kg == 0 {continue;}
                    let ceiling = self.district_crop_day(d,at-1).and_then(|crop| {
                        let slot = self.district_resources.districts.get(&d)?;
                        let good = self.macro_economy.commodity_index(CEREALS[usize::from(f.crop)])?;
                        Some(slot.surveyed_ceiling_kg(good,crop))
                    });
                    if ceiling.is_none_or(|limit|kg>limit) {return Err(invalid("field machine lot exceeds harvest"));}
                }
                let worker = self.ledger.opening_class_account(center, 0)?;
                let market = Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
                for (action,day) in p.bills().into_iter().filter(|&(_,day)| day != 0) {
                    let (topic, goods, valid): (&str, &[&str], bool) = match action {
                        "tractor" | "hitch" | "passes" => {
                            let coupled = p.hitch > 0 && p.hitch <= day;
                            (if coupled {"universal_tractor_hitch"} else {"row_crop_tractors"},
                                if action == "passes" {tractor::RUN_GOODS} else {tractor::INSTALL_GOODS},
                                self.tractor_plot(d,day))
                        }
                        "drying" => ("mechanical_grain_drying", &["coal","machinery"],
                            self.wet_harvest(d,day)),
                        "combine" => ("combine_harvesters", &["kerosene","machinery"],
                            self.combine_terrain(d,f.crop) && self.district_crop_day(d,day-1)
                                .is_some_and(|c| c.phase == CropPhase::Harvest && c.output_bp > 0 && c.shock != Shock::Flood)),
                        "ditch" | "clear" => ("irrigation_drainage", &["cement","machinery"], lowland(d)),
                        "rest" => ("crop_rotation", &["machinery"], fertility(d).is_some_and(|n| n < 0.6)
                            && self.harvest_strip(d,day)),
                        "return" => ("crop_rotation", &["phosphate_guano","nitrates"], self.next_harvest(d,p.rest,day)),
                        _ => ("soil_nutrient_analysis", &["phosphate_guano","nitrates"],
                            fertility(d).is_some_and(|n| n >= 0.4)
                            && self.district_crop_day(d,day-1).is_some_and(|c| c.phase != CropPhase::Dormant)),
                    };
                    let batch = key(d, day, action);
                    let wage = format!("{batch}:pay");
                    let owner = self.ledger.payment_party(&wage, true)
                        .ok_or_else(|| invalid("missing agricultural project sponsor"))?;
                    let account = format!("account:treasury:{owner}");
                    let paid = |id: &str, to: &str, kind: &str, reference: &str| self.ledger.payment(id)
                        .is_some_and(|bill| bill.amount > 0 && bill.minute == day * MINUTES_PER_DAY
                            && self.ledger.has_payment(id,&account,to,bill.amount,kind,reference));
                    if !valid || !self.ledger.has_payment_batch(&batch)
                        || matches!(action,"tractor"|"hitch"|"passes")
                            && !self.tractor_methods(owner,day-1)
                        || !self.technology_known_by(owner,topic,day-1)
                        || !paid(&wage,&worker,"wage",center)
                        || !goods.iter().all(|g| paid(&format!("{batch}:{g}"), &market, "goods",g))
                        || action == "return" && self.ledger.payment_party(&format!("{}:pay", key(d,p.rest,"rest")),true) != Some(owner)
                    { return Err(invalid("invalid public field operation")); }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn operate_field_trials(&mut self, center: &str, d: AdminId, day: i64, minute: i64,
        rate: i64, hectares: u32, phase: CropPhase, field: &mut Field, input: &mut LocalInputs,
        budgets: &mut BTreeMap<String,i64>) -> io::Result<bool> {
        if field.private_works || field.stage != 3 || rate <= 0 || self.clock.current_date().year < 1910 {
            return Ok(false);
        }
        let Some(owner) = self.fiscal_district_owner(d).map(str::to_owned)
            else { return Ok(false) };
        let Some(room) = budgets.get_mut(&owner) else { return Ok(false) };
        if *room <= 0 { return Ok(false); }
        let payer = format!("account:treasury:{owner}");
        let mut p = field.projects;
        if phase == CropPhase::Growing && p.ditch > 0 && self.tractor_plot(d,day)
            && self.tractor_methods(&owner,day-1)
            && self.operate_tractor(center,d,day,minute,rate,hectares,field,input,room,&owner)? {
            return Ok(true);
        }
        if phase == CropPhase::Harvest && self.technology_known_by(&owner,"mechanical_grain_drying",day-1)
            && self.grain_drying_site(center,d,field.crop,day)
            && input.resources.reserve_window(self.macro_economy.commodity_index(CEREALS[usize::from(field.crop)]).unwrap()).stocking {
            let cost = self.purchase_field_lot(center,d,minute,day,"drying",&payer,*room,rate,
                4, machinery::DRYER, input)?;
            if cost > 0 {
                *room -= cost;
                p.drying = day;
                p.dried_kg = 0;
                field.projects = p;
                field.reviewed = day;
                self.macro_economy.local.get_mut(center).unwrap().farm_fields.insert(d,*field);
            }
        }
        if phase == CropPhase::Harvest && self.technology_known_by(&owner,"combine_harvesters",day-1) {
            if let Some(pool) = self.combine_site(center,d,field.crop,day) {
                if !input.resources.combine_drivers.contains(&pool) {
                    let cost = self.purchase_field_lot(center,d,minute,day,"combine",&payer,*room,rate,
                        8, machinery::SHIFT, input)?;
                    if cost > 0 {
                        *room -= cost;
                        input.resources.combine_drivers.insert(pool);
                        p.combine = day;
                        p.combined_kg = 0;
                        field.projects = p;
                        field.reviewed = day;
                        self.macro_economy.local.get_mut(center).unwrap().farm_fields.insert(d,*field);
                    }
                }
            }
        }
        // Same public ceiling as the pump, separate channel and crew. No
        // reservoir water or pumping service is credited to drainage.
        if self.technology_known_by(&owner,"irrigation_drainage",day-1) && lowland(d) {
            let (action,cement,tools,hours) = if p.ditch == 0 { ("ditch",1000,25,48) }
                else { ("clear",100,2,16) };
            let cost = self.purchase_field_lot(center,d,minute,day,action,&payer,*room,rate,hours,
                &[("cement",cement),("machinery",tools)],input)?;
            if cost > 0 {
                *room -= cost;
                if p.ditch == 0 { p.ditch = day; } else { p.maintained = day; }
                field.projects = p;
                field.reviewed = day;
                self.macro_economy.local.get_mut(center).unwrap().farm_fields.insert(d,*field);
            }
        }
        let Some(soil) = fertility(d) else { return Ok(false) };
        let rotate = soil < 0.6 && self.technology_known_by(&owner,"crop_rotation",day-1)
            && phase == CropPhase::Harvest && self.harvest_strip(d, day);
        let returning = rotate && p.returned == 0 && self.next_harvest(d,p.rest,day)
            && self.ledger.payment_party(&format!("{}:pay", key(d,p.rest,"rest")),true) == Some(owner.as_str());
        if rotate && (p.rest == 0 || day - p.rest > 420 || p.returned > 0 && day - p.returned > 91) {
            // Prepare a cover strip with paid tooling. No seed, fodder or
            // secondary crop is credited to household or market stores.
            let cost = self.purchase_field_lot(center,d,minute,day,"rest",&payer,*room,rate,16,
                &[("machinery",2)],input)?;
            if cost > 0 {
                *room -= cost;
                p.rest = day;
                p.returned = 0;
                field.projects = p;
                field.reviewed = day;
                self.macro_economy.local.get_mut(center).unwrap().farm_fields.insert(d,*field);
            }
        }
        let analysis = soil >= 0.4 && self.technology_known_by(&owner,"soil_nutrient_analysis",day-1);
        if phase == CropPhase::Dormant || !(analysis || returning) { return Ok(false); }
        // Baseline is 20/25 milli per block. A returned strip saves 10% of
        // phosphate and 12% of nitrate once. Measured soil saves 10-20%.
        // Neither stacks with the other or supplies an unpaid dressing.
        let (action,phosphate,nitrate) = if returning { ("return",18,22) }
            else if soil >= 0.7 { ("analysis",16,20) } else { ("analysis",18,23) };
        for n in (1..=hectares.min(10)).rev() {
            let q = i64::from(n);
            let cost = self.purchase_field_lot(center,d,minute,day,action,&payer,*room,rate,
                q*2 + i64::from(!returning)*2, &[("phosphate_guano",q*phosphate),("nitrates",q*nitrate)],input)?;
            if cost > 0 {
                *room -= cost;
                if returning { p.returned = day; } else { p.analysis = day; }
                field.projects = p;
                field.soil.add(day,n*160,112,hectares*200);
                return Ok(true);
            }
        }
        Ok(false)
    }
}
