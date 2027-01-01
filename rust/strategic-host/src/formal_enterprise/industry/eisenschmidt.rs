use super::{IndustrialPlant, SiteRecord};

pub(super) const KEY: &str = "baku_eisenschmidt";
const DISTRICT: &str = "modern_admin1_fallback:AZE-1689:russian_empire";
const POOL: &str = "administrative_region:ristat_province_67";

pub(super) fn valid_records(rows: &[SiteRecord]) -> bool {
    matches!(rows, [row] if row.key == KEY && row.recipe == "machine_works"
        && row.polity == "russian_empire" && row.district == DISTRICT && row.labor_pool == POOL
        && row.daily_capacity == 1 && row.crew_from_unclassified == 0
        && row.opening_stock_milli.is_empty())
}

impl IndustrialPlant {
    pub(crate) fn eisenschmidt_site(&self) -> bool {
        self.key == KEY && self.recipe == "machine_works" && self.polity == "russian_empire"
            && self.district == DISTRICT && self.labor_pool == POOL
    }
}
