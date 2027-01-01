//! Assam Oil Company, 1899 transfer. Only the Margherita still is in scope.
use super::{IndustrialPlant, SiteRecord, START_DATE};

pub(super) const FIELD: &str = "assam_digboi";
pub(super) const REFINERY: &str = "assam_margherita";
const UNIT: &str = "cshapes_gw_750";
const POOL: &str = "raj_assam_comparable";
const DISTRICT: &str = "modern_admin1_fallback:IND-2477:cshapes_gw_750";

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    date: String,
    attached_field: SiteRecord,
    sites: [SiteRecord; 1],
}

// Only the refinery can enter the firm directory, credit or subscription plan.
pub(super) fn opening_site() -> std::io::Result<SiteRecord> {
    let Transfer { date, attached_field: field, sites: [refinery] } = serde_json::from_str(
        include_str!("../../../../../data/world_map/historical/industrial_assam_v34.json")
    )?;
    if date != START_DATE || field.key != FIELD || field.recipe != "oil_well"
        || refinery.key != REFINERY || refinery.recipe != "oil_refinery"
        || ![&field, &refinery].iter().all(|row| row.polity == UNIT && row.labor_pool == POOL
            && row.district == DISTRICT && row.daily_capacity == 1 && row.source.starts_with("https://")
            && row.crew_from_unclassified == 0 && row.opening_stock_milli.is_empty()) {
        return Err(super::invalid("invalid Assam Oil transfer"));
    }
    Ok(refinery)
}

impl IndustrialPlant {
    pub(super) fn apply_assam_still(&mut self) -> std::io::Result<()> {
        let method = original_refinery()?;
        self.inputs = method.inputs_milli.iter().map(|(k,&q)| (k.clone(), i64::from(q))).collect();
        self.outputs = method.outputs_milli.iter().map(|(k,&q)| (k.clone(), i64::from(q))).collect();
        self.workers_per_batch = method.crew();
        self.method = Some(std::sync::Arc::new(method));
        Ok(())
    }

    pub(crate) fn assam_original(&self) -> bool {
        self.assam_site() && self.method.as_ref().is_some_and(|m| m.id == "oil_refinery"
            && m.inputs_milli.get("crude_petroleum") == Some(&5000))
    }

    pub(crate) fn assam_field(&self) -> std::io::Result<crate::tech_pm::ProductionMethod> {
        if !self.assam_site() { return Err(super::invalid("unknown Digboi operator")); }
        original_field()
    }

    pub(crate) fn assam_site(&self) -> bool {
        self.polity == UNIT && self.labor_pool == POOL && self.district == DISTRICT
            && self.district_id.index() == 4429 && self.key == REFINERY && self.recipe == "oil_refinery"
    }
}

// Schedule estimates for the original equipment only. Never pass these
// divisors to an upgrade contract or to an added line. Job counts are
// catalogue requirements, not observations of employment in 1899.
pub(crate) fn original_field() -> std::io::Result<crate::tech_pm::ProductionMethod> {
    let mut field = crate::tech_pm::catalog().method("oil_well")?.batch(3);
    if field.outputs_milli.get("crude_petroleum") != Some(&6666)
        || field.source_kg.get("deposit") != Some(&20_000)
        || field.batches_per_day != 1 || field.crew() != 228 || !field.inputs_milli.is_empty() {
        return Err(super::invalid("unexpected Digboi drilling equipment"));
    }
    // The scaled well withdraws exactly the kilograms credited to the siding.
    field.source_kg.insert("deposit".into(), 6666);
    Ok(field)
}

pub(crate) fn original_refinery() -> std::io::Result<crate::tech_pm::ProductionMethod> {
    let mut still = crate::tech_pm::catalog().method("oil_refinery")?.batch(2);
    if still.inputs_milli.len() != 2 || still.inputs_milli.get("crude_petroleum") != Some(&5000)
        || still.inputs_milli.get("coal") != Some(&250) || still.batches_per_day != 1
        || still.crew() != 450 || still.primary_output != "kerosene" {
        return Err(super::invalid("unexpected Margherita still"));
    }
    // Warden's assay in the May 1899 prospectus did not identify the
    // denominator. Use 45% by volume as a proxy, 0.80 kg/L for lamp oil
    // and a later Digboi specific gravity of 0.92. Unsold fractions and
    // expended fuel have no saleable chemical or fuel inventory here.
    let lamp_kg = 5000 * 45 * 80 / (100 * 92);
    still.outputs_milli.clear();
    still.outputs_milli.insert("kerosene".into(), lamp_kg);
    still.residue_kg = 5000 - lamp_kg + 250;
    Ok(still)
}
