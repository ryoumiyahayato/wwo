use super::{IndustrialPlant, SiteRecord};

pub(super) const FIELD: &str = "langkat_telaga_said";
pub(super) const REFINERY: &str = "langkat_brandan";

pub(super) fn valid_records(rows: &[SiteRecord]) -> bool {
    matches!(rows, [field, refinery] if field.key == FIELD && refinery.key == REFINERY)
        && rows.iter().all(|row| row.daily_capacity == 1 && row.crew_from_unclassified == 0
            && row.opening_stock_milli.is_empty())
}

impl IndustrialPlant {
    pub(crate) fn langkat_site(&self) -> bool {
        self.polity == "cshapes_gw_850" && self.labor_pool == self.polity
            && self.district_id.index() == 4381
            && self.district == "modern_admin1_fallback:IDN-381:cshapes_gw_850"
            && matches!((self.key.as_str(), self.recipe.as_str()),
                (FIELD, "oil_well") | (REFINERY, "oil_refinery"))
    }
}
