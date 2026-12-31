//! A single contracted combine shift on a surveyed public cereal field.
//! Model bill in catalogue milli-units, using the same distillate and
//! machinery stocks as the tractor process. No machine is carried forward.
use super::*;

pub(super) const SHIFT: &[(&str,i64)] = &[("kerosene",34), ("machinery",10)];
// Model one tonne of dryer throughput, with a coal-fired drive and heat.
pub(super) const DRYER: &[(&str,i64)] = &[("coal",12), ("machinery",4)];

impl InitialWorld {
    pub(super) fn wet_harvest(&self, d:AdminId, day:i64) -> bool {
        self.district_crop_day(d,day-1).is_some_and(|c|
            c.phase == CropPhase::Harvest && c.output_bp > 0 && c.shock == Shock::Flood)
    }

    pub(super) fn grain_drying_site(&self, center:&str, d:AdminId, crop:u8, day:i64) -> bool {
        let Some(node) = self.macro_economy.local.get(center) else {return false};
        self.wet_harvest(d,day) && node.seasonal.drying_needed(d,CEREALS[usize::from(crop)])
            && DRYER.iter().all(|&(g,q)| self.macro_economy.construction_input_quote(&node.unit,center,g,q)
                .is_ok_and(|cost|cost > 0))
    }

    pub(super) fn combine_terrain(&self, d:AdminId, crop:u8) -> bool {
        let Some(slot) = self.district_resources.districts.get(&d) else {return false};
        let Some(good) = CEREALS.get(usize::from(crop)).and_then(|id| self.macro_economy.commodity_index(id))
            else { return false };
        // Restrict the first grain head to wheat and rye. Model screen:
        // 20 ha of arable land, 20 annual tonne equivalents and <=3° slope.
        crop <= 1 && slot.combine_area() && slot.annual_slots().any(|(i,q,grain)| i==good && grain && q*365. >= 20.)
            && district_natural_traits(d).and_then(|t|t.mean_slope_deg).is_some_and(|s|(0. ..=3.).contains(&s))
    }

    pub(super) fn combine_site(&self, center:&str, d:AdminId, crop:u8, day:i64) -> Option<String> {
        if !self.combine_terrain(d,crop) || self.district_crop_day(d,day-1)
            .is_none_or(|c| c.phase != CropPhase::Harvest || c.output_bp == 0 || c.shock == Shock::Flood) {
            return None;
        }
        let node = self.macro_economy.local.get(center)?;
        for &(g,q) in SHIFT {
            if self.macro_economy.construction_input_quote(&node.unit,center,g,q).ok()? <= 0 {return None;}
        }
        self.field_driver(center,d,day)
    }

    pub(in crate::formal_bootstrap) fn field_driver(&self,center:&str,d:AdminId,day:i64) -> Option<String> {
        let book = self.administrative_market_book.as_ref()?;
        // A vocational trade graduate operates the machine. Engineering
        // graduates remain in the separate workshop mentor pool. Exclude
        // all booked teaching/practical staff and residents away from home.
        for (pool,market) in &book.pool_markets {
            if market != center || book.fixed_residence_district(pool) != Some(d)
                || book.portions(pool,market,1).len() != 1 {continue;}
            let [skilled,engineers,_] = self.population.school_qualifications(pool);
            let mut available = skilled.saturating_sub(engineers)
                .saturating_sub(self.research_post(pool,day))
                .saturating_sub(self.population.industrial_school_claims(pool,day))
                .saturating_sub(self.migration_reserved_at(pool));
            if available == 0 {continue;}
            let mut adult = false;
            for (cohort,definition,members) in self.population.cohorts_in(pool) {
                let serving = self.service.cohort_serving(pool,cohort);
                available = available.saturating_sub(serving);
                if available == 0 {break;}
                if members > serving.saturating_add(self.migration_reserved_cohort(pool,Some(cohort)))
                    && self.population.cohort_age_at(cohort,definition,self.clock)
                        .is_some_and(|age|age.youngest >= 18 && age.oldest.is_some_and(|n|n<=64)) {
                    adult = true;
                }
            }
            if available > 0 && adult {return Some(pool.clone());}
        }
        None
    }
}
