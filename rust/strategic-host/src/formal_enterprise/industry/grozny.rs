use super::{IndustrialPlant, SiteRecord};

pub(super) const KEY: &str = "akhverdov_grozny";
const UNIT: &str = "russian_empire";
const DISTRICT: &str = "administrative_region:ristat_district_619";
const POOL: &str = "administrative_region:ristat_province_71";

// Continuous operation by September 1899. Use the lower reported yield
// (21–25%) on one catalogue charge, not the earlier maximum daily run.
pub(super) fn opening() -> SiteRecord {
    SiteRecord {
        key: KEY.into(),
        name: "И. А. Ахвердов и К°".into(),
        site_name: "格罗兹尼煤油厂".into(),
        polity: UNIT.into(),
        district: DISTRICT.into(),
        labor_pool: POOL.into(),
        crew_from_unclassified: 0,
        crew_source: None,
        recipe: "oil_refinery".into(),
        daily_capacity: 1,
        opening_stock_milli: Default::default(),
        source: "https://www.monographies.ru/en/book/section?id=16181".into(),
    }
}

impl IndustrialPlant {
    pub(crate) fn grozny_site(&self) -> bool {
        self.key == KEY && self.recipe == "oil_refinery" && self.polity == UNIT
            && self.district == DISTRICT && self.district_id.index() == 982 && self.labor_pool == POOL
    }

    pub(crate) const GROZNY_KEROSENE_KG: i64 = 2_100;
}
