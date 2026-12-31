//! A review reuses settled field operations. The public sponsor needs its own
//! pump shift on this plot, even when a smallholder paid for the dressing.
use super::{*, trials::{fertility, key, lowland}};
use crate::{formal_clock::MINUTES_PER_DAY, formal_macro::ag_modernization::{FieldSample, FieldStudy}};

const SAMPLES: usize = 5;
const TOPICS: [&str; 3] = ["irrigation_drainage", "crop_rotation", "soil_nutrient_analysis"];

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
                "irrigation_drainage" => "低地涝期抽水",
                "crop_rotation" => "同田实收",
                _ => "同田实付底肥",
            };
            Some((id.as_str(),s.samples.len(),u32::try_from(s.samples.last()?.day).ok()?,(source,"期")))
        })
    }

    pub(super) fn field_study_payments(&self) -> impl Iterator<Item=String> + '_ {
        self.technology_v2.field_studies.values().flatten().flat_map(|(id,s)| {
            s.samples.iter().flat_map(move |n| {
                std::iter::once(key(s.plot,n.day,"pump")).chain(
                    (id == "soil_nutrient_analysis").then(|| key(s.plot,n.day,"dress")))
            })
        })
    }

    fn field_bill(&self, center:&str, d:AdminId, day:i64, action:&str, payer:&str, goods:&[&str]) -> bool {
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

    fn field_sample_valid(&self, owner:&str, id:&str, center:&str, d:AdminId, n:&FieldSample) -> bool {
        let day = n.day;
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
            _ => false,
        };
        relevant && self.technologies().get(id).is_some_and(|row|
            i64::from(row.available_from) <= crate::calendar::date_at_day(day-1).0
            && row.prerequisites.iter().all(|p| self.technology_known_by(owner,p,day-1)))
            && self.field_bill(center,d,day,"pump",&format!("account:treasury:{owner}"),&["coal","machinery"])
    }

    pub(in crate::formal_bootstrap) fn observe_field_work(&mut self, day:i64) {
        if day < 1 || crate::calendar::date_at_day(day-1).0 < 1910 { return; }
        let calendar = Arc::clone(&self.ai_calendar);
        for unit in &calendar.days[(day-1).rem_euclid(REVIEW_DAYS) as usize].taxes {
            for &d in &calendar.jurisdictions[unit].districts {
                let Some((center,_)) = self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&d)) else {continue};
                let Some(f) = self.macro_economy.local.get(center).and_then(|n| n.farm_fields.get(&d))
                    .filter(|f| f.reviewed == day && !f.private_works && f.stage == 3) else {continue};
                let Some(owner) = self.fiscal_district_owner(d) else {continue};
                let n = FieldSample {day, harvested_kg:f.harvested_kg};
                let rows = self.technology_v2.field_studies.get(owner);
                if rows.is_some_and(|r| r.values().any(|s| s.samples.last().is_some_and(|v| v.day >= day))) {continue;}
                let Some(id) = TOPICS.into_iter().find(|&id| {
                    let gap = i64::from(self.technologies()[id].research_days.div_ceil(4));
                    rows.and_then(|r| r.get(id)).is_none_or(|s| s.plot == d && s.center == *center
                        && s.samples.len() < SAMPLES && s.samples.last().is_none_or(|v| day-v.day >= gap.max(REVIEW_DAYS)))
                        && self.research_committed_from(owner,id).is_none() && !self.technology_known_by(owner,id,day)
                        && self.field_sample_valid(owner,id,center,d,&n)
                }) else { continue };
                let owner = owner.to_owned();
                self.technology_v2.field_studies.entry(owner).or_default().entry(id.into())
                    .or_insert_with(|| FieldStudy {center:center.clone(), plot:d, samples:Vec::new()}).samples.push(n);
            }
        }
    }

    pub(super) fn validate_field_studies(&self) -> io::Result<()> {
        for (owner, rows) in &self.technology_v2.field_studies {
            if rows.is_empty() || self.political_organization(owner).is_none() {return Err(invalid("invalid field sponsor"));}
            let mut used = BTreeSet::new();
            for (id,s) in rows {
                let committed = self.research_committed_from(owner,id);
                if !TOPICS.contains(&id.as_str()) || s.samples.is_empty() || s.samples.len() > SAMPLES
                    || s.samples.len() == SAMPLES && committed.is_some()
                    || self.macro_economy.local.get(&s.center).and_then(|node| node.farm_fields.get(&s.plot))
                        .is_none_or(|f| f.stage != 3 || f.private_works || f.reviewed < s.samples.last().unwrap().day)
                    || s.samples.windows(2).any(|pair| pair[1].day.saturating_sub(pair[0].day)
                        < REVIEW_DAYS.max(i64::from(self.technologies()[id].research_days.div_ceil(4))))
                { return Err(invalid("invalid agricultural observation series")); }
                for n in &s.samples {
                    if !(1..=self.clock.current_day()).contains(&n.day) || !used.insert(n.day)
                        || committed.is_some_and(|start| start < n.day)
                        || self.technology_known_by(owner,id,n.day-1)
                        || !self.field_sample_valid(owner,id,&s.center,s.plot,n)
                    { return Err(invalid("unbacked agricultural observation")); }
                }
            }
        }
        Ok(())
    }
}
