use super::{IndustrialPlant, SiteRecord};

pub(super) const FIELD: &str = "burma_yenangyaung";
pub(super) const REFINERY: &str = "burma_rangoon";

pub(super) fn valid_records(rows: &[SiteRecord]) -> bool {
    matches!(rows, [field, refinery] if field.key == FIELD && refinery.key == REFINERY)
        && rows.iter().all(|row| row.daily_capacity == 1 && row.crew_from_unclassified == 0
            && row.opening_stock_milli.is_empty())
}

impl IndustrialPlant {
    pub(crate) fn rangoon_site(&self) -> bool {
        self.polity == "cshapes_gw_750" && self.labor_pool == "raj_burma_comparable"
            && matches!((self.key.as_str(), self.recipe.as_str(), self.district_id.index(), self.district.as_str()),
                (FIELD, "oil_well", 6033, "modern_admin1_fallback:MMR-3276:cshapes_gw_750")
                | (REFINERY, "oil_refinery", 6024, "modern_admin1_fallback:MMR-3269:cshapes_gw_750"))
    }
}
