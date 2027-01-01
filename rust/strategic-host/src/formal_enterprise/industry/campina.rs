use super::{IndustrialPlant, SiteRecord};

pub(super) const KEY: &str = "steaua_campina";
const UNIT: &str = "kingdom_of_romania";
const DISTRICT: &str = "modern_admin1_fallback:ROU-310:kingdom_of_romania";
const POOL: &str = "ro_1899_county_prahova";

// One continuous battery of eight stills. The annual distillate capacity
// does not set the crude charge. Use a single existing catalogue batch.
pub(super) fn opening() -> SiteRecord {
    SiteRecord {
        key: KEY.into(),
        name: "Steaua Română".into(),
        site_name: "坎皮纳煤油厂".into(),
        polity: UNIT.into(),
        district: DISTRICT.into(),
        labor_pool: POOL.into(),
        crew_from_unclassified: 0,
        crew_source: None,
        recipe: "oil_refinery".into(),
        daily_capacity: 1,
        opening_stock_milli: Default::default(),
        source: "https://biblioteca-digitala.ro/reviste/Anuarul-Muzeului-de-Istorie-Arheologie-Prahova/03-Anuarul-Muzeului-de-Istorie-Arheologie-Prahova-III-1986.pdf#page=74".into(),
    }
}

impl IndustrialPlant {
    pub(crate) fn campina_site(&self) -> bool {
        self.key == KEY && self.recipe == "oil_refinery" && self.polity == UNIT
            && self.district == DISTRICT && self.district_id.index() == 7282 && self.labor_pool == POOL
    }

    pub(crate) fn requires_still_market(&self) -> bool {
        self.grozny_site() || self.campina_site()
    }

    pub(crate) fn regional_kerosene_kg(&self) -> Option<i64> {
        // Muntenia regional lower bound of 30%, not a plant assay.
        // https://dspace.bcucluj.ro/bitstream/123456789/67881/1/BCUCLUJ_FP_493856_1905-1906_001.pdf#page=192
        if self.campina_site() { Some(3_000) }
        else if self.grozny_site() { Some(Self::GROZNY_KEROSENE_KG) }
        else { None }
    }
}
