use super::{IndustrialPlant, SiteRecord};

pub(super) const KEY: &str = "nippon_oil_kashiwazaki";
const UNIT: &str = "empire_of_japan";
const DISTRICT: &str = "administrative_region:codh_jp_15";
const POOL: &str = "jp_otsu_pref_niigata";

// ENEOS dates Nippon Oil's Kashiwazaki works to 1899. One catalogue
// charge is a model limit. No kettle count, payroll or oil from Asano.
pub(super) fn opening() -> SiteRecord {
    SiteRecord {
        key: KEY.into(),
        name: "日本石油".into(),
        site_name: "柏崎制油所（鵜川沿岸）".into(),
        polity: UNIT.into(),
        district: DISTRICT.into(),
        labor_pool: POOL.into(),
        crew_from_unclassified: 0,
        crew_source: None,
        recipe: "oil_refinery".into(),
        daily_capacity: 1,
        opening_stock_milli: Default::default(),
        source: "https://www.eneos.co.jp/binran/document/part01/chapter02/section01.html".into(),
    }
}

impl IndustrialPlant {
    pub(crate) fn kashiwazaki_site(&self) -> bool {
        self.key == KEY && self.recipe == "oil_refinery" && self.polity == UNIT
            && self.district == DISTRICT && self.district_id.index() == 9546 && self.labor_pool == POOL
    }
}
