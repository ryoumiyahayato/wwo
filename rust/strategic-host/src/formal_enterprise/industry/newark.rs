use super::{IndustrialPlant, SiteRecord};

pub(super) const KEY: &str = "gould_eberhardt";
const UNIT: &str = "united_states_1900";
const DISTRICT: &str = "administrative_region:newberry_us_nj_state";
const POOL: &str = "us_city_new_jersey_newark";

pub(super) fn valid_records(rows: &[SiteRecord]) -> bool {
    matches!(rows, [row] if row.key == KEY && row.recipe == "machine_works"
        && row.polity == UNIT && row.district == DISTRICT && row.labor_pool == POOL
        && row.daily_capacity == 1 && row.crew_from_unclassified == 0
        && row.opening_stock_milli.is_empty())
}

impl IndustrialPlant {
    pub(crate) fn newark_tools_site(&self) -> bool {
        self.key == KEY && self.recipe == "machine_works" && self.polity == UNIT
            && self.district == DISTRICT && self.labor_pool == POOL
    }
}
