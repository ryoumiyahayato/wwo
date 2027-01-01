//! A single pre-existing AR&T working. The 1899 Assam Oil transfer
//! covers petroleum interests only. No coal, cash or staff transfer.
use super::{invalid, IndustrialPlant, SiteRecord};
use crate::formal_macro::assam::lease::{CREW, LOT_KG};
use std::io;

const POLITY: &str = "cshapes_gw_750";
const DISTRICT: &str = "modern_admin1_fallback:IND-2477:cshapes_gw_750";
const POOL: &str = "raj_assam_comparable";
pub(super) const KEY: &str = "art_namdang";

pub(super) fn opening_site() -> SiteRecord {
    SiteRecord {
        key: KEY.into(),
        name: "阿萨姆铁路贸易公司".into(),
        site_name: "马库姆煤田南当煤矿".into(),
        polity: POLITY.into(),
        district: DISTRICT.into(),
        labor_pool: POOL.into(),
        crew_from_unclassified: 0,
        crew_source: None,
        recipe: "coal_mine".into(),
        daily_capacity: 1,
        opening_stock_milli: Default::default(),
        source: "https://pahar.in/pahar/Books%20and%20Articles/Indian%20Subcontinent/1903%20Report%20on%20Administration%20of%20Province%20of%20Assam%20for%201901-1902.pdf#page=142".into(),
    }
}

impl IndustrialPlant {
    pub(crate) fn namdang_site(&self) -> bool {
        self.key == KEY && self.recipe == "coal_mine" && self.polity == POLITY
            && self.district == DISTRICT && self.district_id.index() == 4429 && self.labor_pool == POOL
    }

    // Scale only the original installed working. PM batch() rounds jobs up
    // by occupation but leaves source_kg at its catalogue denominator.
    pub(super) fn apply_namdang_working(&mut self) -> io::Result<()> {
        let mut method = crate::tech_pm::catalog().method("coal_mine")?.batch(3);
        if !self.namdang_site() || self.daily_capacity != 1 || self.crew_from_unclassified != 0
            || !self.opening_stock_milli.is_empty() || method.batches_per_day != 1
            || method.crew() != CREW || method.hours_per_worker != 8
            || !method.inputs_milli.is_empty() || method.outputs_milli.len() != 1
            || method.outputs_milli.get("coal").copied().map(i64::from) != Some(LOT_KG)
            || method.source_kg.get("deposit") != Some(&25_000)
        {
            return Err(invalid("invalid Namdang working"));
        }
        // The rounded-off fraction stays in the ground.
        *method.source_kg.get_mut("deposit").unwrap() = LOT_KG as u32;
        self.workers_per_batch = CREW;
        self.outputs = [("coal".to_owned(), LOT_KG)].into();
        self.method = Some(std::sync::Arc::new(method));
        Ok(())
    }
}
