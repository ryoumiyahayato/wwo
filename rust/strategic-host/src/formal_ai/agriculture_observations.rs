//! A review reuses settled field operations. The public sponsor needs its own
//! pump shift on this plot, even when a smallholder paid for the dressing.
use super::{*, trials::{fertility, key, lowland}};
use crate::{formal_clock::MINUTES_PER_DAY, formal_macro::ag_modernization::{FieldContact,FieldSample, FieldStudy}};

const SAMPLES: usize = 5;
const TOPICS: [&str; 6] = ["mechanical_grain_drying","combine_harvesters","universal_tractor_hitch",
    "irrigation_drainage", "crop_rotation", "soil_nutrient_analysis"];

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn field_study_mastered(&self, owner:&str, id:&str, day:i64) -> bool {
        self.technology_v2.field_studies.get(owner).and_then(|r| r.get(id))
            .is_some_and(|s| s.samples.len() == SAMPLES && s.samples[SAMPLES - 1].day <= day)
    }

    pub(in crate::formal_bootstrap) fn pending_field_acceptance(&self, owner:&str, id:&str, day:i64) -> bool {
        self.technology_v2.field_studies.get(owner).and_then(|r| r.get(id)).is_some_and(|s|
            s.samples.len() < SAMPLES && s.samples.last().is_some_and(|n| (0..=420).contains(&(day-n.day)))
            && self.fiscal_district_owner(s.plot) == Some(owner))
    }

    pub(in crate::formal_bootstrap) fn field_study_evidence(&self, owner:&str)
        -> impl Iterator<Item=(&str,usize,u32,(&'static str,&'static str))> {
        self.technology_v2.field_studies.get(owner).into_iter().flatten().filter_map(|(id,s)| {
            let source = match id.as_str() {
                "combine_harvesters" if s.contact.is_some() => "接管机收田实收",
                "mechanical_grain_drying" if s.contact.is_some() => "接管烘干田留粮",
                "universal_tractor_hitch" if s.contact.is_some() => "接管挂接件双班比对",
                "combine_harvesters" => "同田机耕后麦收",
                "mechanical_grain_drying" => "涝期湿粮实留",
                "universal_tractor_hitch" => "实付刮沟施肥换具",
                "irrigation_drainage" => "低地涝期抽水",
                "crop_rotation" => "同田实收",
                _ => "同田实付底肥",
            };
            Some((id.as_str(),s.samples.len(),u32::try_from(s.samples.last()?.day).ok()?,(source,"期")))
        })
    }

    pub(super) fn field_study_payments(&self) -> impl Iterator<Item=String> + '_ {
        self.technology_v2.field_studies.values().flatten().flat_map(move |(id,s)| {
            let mut bills = Vec::new();
            if let Some((source,action)) = s.contact.zip(learning::exhibit(id)) {
                bills.push(key(s.plot,source.day,action));
            }
            for n in &s.samples {
                bills.push(key(s.plot,n.day,"pump"));
                if id == "soil_nutrient_analysis" {bills.push(key(s.plot,n.day,"dress"));}
                if n.drive > 0 {
                    let p = self.macro_economy.local[&s.center].farm_fields[&s.plot].projects;
                    bills.push(key(s.plot,n.drive,learning::drive_action(p,n.drive)));
                }
                if id == "universal_tractor_hitch" && s.contact.is_some() {
                    bills.extend(["clear","analysis"].map(|a| key(s.plot,n.day,a)));
                }
            }
            bills
        })
    }

    pub(super) fn field_bill(&self, center:&str, d:AdminId, day:i64, action:&str, payer:&str, goods:&[&str]) -> bool {
        let Some(node) = self.macro_economy.local.get(center) else { return false };
        let Ok(worker) = self.ledger.opening_class_account(center,0) else { return false };
        let market = Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
        let batch = key(d,day,action);
        let paid = |leg:&str, payee:&str, kind:&str, reference:&str| {
            let id = format!("{batch}:{leg}");
            self.ledger.payment(&id).is_some_and(|bill| bill.amount > 0 && bill.minute == day * MINUTES_PER_DAY
                && self.ledger.has_payment(&id,payer,payee,bill.amount,kind,reference))
        };
        self.ledger.has_payment_batch(&batch) && paid("pay",&worker,"wage",center)
            && goods.iter().all(|g| paid(g,&market,"goods",g))
    }

    fn field_sample_valid(&self, owner:&str, id:&str, center:&str, d:AdminId, n:&FieldSample,
        contact:Option<FieldContact>) -> bool {
        let day = n.day;
        if id != "mechanical_grain_drying" && n.retained_kg != 0
            || learning::exhibit(id).is_none() && (contact.is_some() || n.drive != 0) {return false;}
        let Some(crop) = self.district_crop_day(d,day-1) else { return false };
        if n.harvested_kg > 0 {
            let Some(field) = self.macro_economy.local.get(center).and_then(|m|m.farm_fields.get(&d)) else {return false};
            let Some(good) = self.macro_economy.commodity_index(CEREALS[usize::from(field.crop)]) else {return false};
            if self.district_resources.districts.get(&d)
                .is_none_or(|slot| slot.surveyed_ceiling_kg(good,crop)<n.harvested_kg) {return false;}
        }
        let relevant = match id {
            "irrigation_drainage" => lowland(d) && crop.shock == Shock::Flood && crop.yield_bp < 10_000,
            "crop_rotation" => fertility(d).is_some_and(|v| v < 0.6)
                && crop.phase == CropPhase::Harvest && crop.output_bp > 0 && n.harvested_kg > 0,
            "soil_nutrient_analysis" => fertility(d).is_some_and(|v| v >= 0.4)
                && crop.phase != CropPhase::Dormant && self.ledger.opening_class_account(center,1)
                    .is_ok_and(|payer| self.field_bill(center,d,day,"dress",&payer,&["phosphate_guano","nitrates"])),
            _ => self.macro_economy.local.get(center).and_then(|node|node.farm_fields.get(&d))
                .is_some_and(|field|self.machine_sample(owner,id,center,d,field,n,contact)),
        };
        relevant && self.technologies().get(id).is_some_and(|row|
            i64::from(row.available_from) <= crate::calendar::date_at_day(day-1).0
            && row.prerequisites.iter().all(|p| self.technology_known_by(owner,p,day-1)))
            && self.field_bill(center,d,day,"pump",&format!("account:treasury:{owner}"),&["coal","machinery"])
    }

    pub(in crate::formal_bootstrap) fn observe_field_work(&mut self, day:i64) {
        self.observe_seed_strips(day);
        if day < 1 || crate::calendar::date_at_day(day-1).0 < 1910 { return; }
        let calendar = Arc::clone(&self.ai_calendar);
        for unit in &calendar.days[(day-1).rem_euclid(REVIEW_DAYS) as usize].taxes {
            for &d in &calendar.jurisdictions[unit].districts {
                let Some((center,_)) = self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&d)) else {continue};
                let Some(f) = self.macro_economy.local.get(center).and_then(|n| n.farm_fields.get(&d))
                    .filter(|f| f.reviewed == day && !f.private_works && f.stage == 3) else {continue};
                let Some(owner) = self.fiscal_district_owner(d) else {continue};
                let rows = self.technology_v2.field_studies.get(owner);
                if rows.is_some_and(|r| r.values().any(|s| s.samples.last().is_some_and(|v| v.day >= day))) {continue;}
                let Some((id,n,contact)) = TOPICS.into_iter().find_map(|id| {
                    let gap = i64::from(self.technologies()[id].research_days.div_ceil(4));
                    let prior = rows.and_then(|r| r.get(id));
                    if prior.is_some_and(|s| s.plot != d || s.center != *center || s.samples.len() >= SAMPLES
                        || s.samples.last().is_some_and(|v| day-v.day < gap.max(REVIEW_DAYS)))
                        || self.research_committed_from(owner,id).is_some() || self.technology_known_by(owner,id,day) {
                        return None;
                    }
                    let contact = prior.map_or_else(||self.field_contact(owner,id,center,d,f,day),|s|s.contact);
                    // A comparison outside flood conditions needs an actual
                    // surviving lot today. Later meals cannot undo this visit.
                    if id == "mechanical_grain_drying" && !self.wet_harvest(d,day)
                        && contact.is_none_or(|source| !self.macro_economy.local[center].seasonal
                            .has_dried_lot(d,CEREALS[usize::from(f.crop)],source.day)) {return None;}
                    let drive = if contact.is_none() && matches!(id,"combine_harvesters"|"universal_tractor_hitch") {
                        f.projects.tractor_shift
                    } else {0};
                    if drive > 0 && rows.is_some_and(|r|r.values().any(|s|s.plot == d
                        && s.samples.iter().any(|v|v.drive == drive))) {return None;}
                    let n = FieldSample {day, harvested_kg:f.harvested_kg,drive,
                        retained_kg:if id == "mechanical_grain_drying" {f.retained_kg} else {0}};
                    self.field_sample_valid(owner,id,center,d,&n,contact).then_some((id,n,contact))
                }) else { continue };
                let owner = owner.to_owned();
                self.technology_v2.field_studies.entry(owner).or_default().entry(id.into())
                    .or_insert_with(|| FieldStudy {center:center.clone(), plot:d, contact,samples:Vec::new()}).samples.push(n);
            }
        }
    }

    pub(super) fn validate_field_studies(&self) -> io::Result<()> {
        for (owner, rows) in &self.technology_v2.field_studies {
            if rows.is_empty() || self.political_organization(owner).is_none() {return Err(invalid("invalid field sponsor"));}
            let mut used = BTreeSet::new();
            let mut drives = BTreeSet::new();
            for (id,s) in rows {
                let committed = self.research_committed_from(owner,id);
                if !TOPICS.contains(&id.as_str()) || s.samples.is_empty() || s.samples.len() > SAMPLES
                    || !(1..=self.clock.current_day()).contains(&s.samples[0].day)
                    || s.samples.len() == SAMPLES && committed.is_some()
                    || self.macro_economy.local.get(&s.center).and_then(|node| node.farm_fields.get(&s.plot))
                        .is_none_or(|f| f.stage != 3 || f.private_works || f.reviewed < s.samples.last().unwrap().day)
                    || s.samples.windows(2).any(|pair| pair[1].day.saturating_sub(pair[0].day)
                        < REVIEW_DAYS.max(i64::from(self.technologies()[id].research_days.div_ceil(4))))
                { return Err(invalid("invalid agricultural observation series")); }
                let field = &self.macro_economy.local[&s.center].farm_fields[&s.plot];
                if s.contact.is_some_and(|source|!self.valid_field_contact(owner,id,&s.center,s.plot,
                    field,s.samples[0].day,source)) {return Err(invalid("invalid prior field operator"));}
                for n in &s.samples {
                    if !(1..=self.clock.current_day()).contains(&n.day) || !used.insert(n.day)
                        || n.drive > 0 && !drives.insert((s.plot,n.drive))
                        || committed.is_some_and(|start| start < n.day)
                        || self.technology_known_by(owner,id,n.day-1)
                        || !self.field_sample_valid(owner,id,&s.center,s.plot,n,s.contact)
                    { return Err(invalid("unbacked agricultural observation")); }
                }
            }
        }
        Ok(())
    }
}
