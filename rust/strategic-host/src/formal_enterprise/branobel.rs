//! Original Black Town distillation line. Proportions from Branobel's
//! 1879–1904 production over purchased and own feed, not a 1900 still assay.
//! Counts in tenths of a million poods. Round down each share independently.
use super::{EnterpriseOpening, IndustrialPlant};
pub(crate) mod feed;
pub(crate) mod works;
use crate::formal_save::invalid;

impl EnterpriseOpening {
    pub(crate) fn bind_black_town_crew(&mut self) -> std::io::Result<()> {
        let plant = self.industry.get_mut("firm:branobel")
            .filter(|p| p.branobel_original && p.labor_pool == "administrative_region:ristat_province_67")
            .ok_or_else(|| invalid("missing original Black Town workforce district"))?;
        let method = crate::tech_pm::catalog().method("oil_refinery")?;
        let posts = method.labor.iter().map(|job| {
            (job.occupation_id.as_str(), job.skill_id.as_deref(), job.workers)
        });
        if method.hours_per_worker != 8 || !posts.eq([
            ("laborer", None, 540), ("skilled_worker", None, 310),
            ("skilled_worker", Some("engineering"), 50),
        ]) {
            return Err(invalid("unexpected Black Town catalogue crew"));
        }
        plant.black_town_crew = true;
        Ok(())
    }

    pub(crate) fn bind_branobel(&mut self) -> std::io::Result<()> {
        let plant = self.industry.get_mut("firm:branobel")
            .ok_or_else(|| invalid("missing Black Town still"))?;
        let method = crate::tech_pm::catalog().method("oil_refinery")?;
        if plant.key != "branobel" || plant.recipe != method.id || plant.daily_capacity != 1
            || plant.district != "modern_admin1_fallback:AZE-1689:russian_empire"
            || plant.polity != "russian_empire" || plant.batch_scale() != 1
            || method.batches_per_day != 1 || method.inputs_milli.len() != 2
            || method.inputs_milli.get("crude_petroleum") != Some(&(CRUDE_KG as u32))
            || method.inputs_milli.get("coal") != Some(&500)
            || method.outputs_milli.len() != 2 || method.outputs_milli.get("kerosene") != Some(&5200)
            || method.outputs_milli.get("industrial_chemicals") != Some(&500) {
            return Err(invalid("unexpected Black Town site or equipment"));
        }
        plant.branobel_original = true;
        plant.original_still_outputs();
        Ok(())
    }
}

impl IndustrialPlant {
    pub(super) fn original_still_outputs(&mut self) {
        self.outputs.clear();
        self.outputs.insert("kerosene".into(), KEROSENE_KG);
    }

    pub(crate) fn output_lots(&self, good: &str, qty: i64) -> Output {
        if self.unclassified_still_batches > 0 && good == "kerosene" {
            if let Some(first) = self.regional_kerosene_kg() {
                let later = self.method.as_ref().and_then(|m| m.outputs_milli.get(good))
                    .copied().map(i64::from).unwrap_or(qty);
                return Output { first, original: 1, later };
            }
        }
        if self.unclassified_still_batches > 0 && good == "industrial_chemicals" {
            return Output { first: 0, original: self.original_still_batches(), later: qty };
        }
        let later = if self.branobel_original {
            self.method.as_ref().and_then(|m| m.outputs_milli.get(good)).copied().map(i64::from).unwrap_or(qty)
        } else { qty };
        Output::new(self.branobel_original, good, later)
    }
}

pub(crate) const CRUDE_KG: i64 = 10_000;
const fn share(parts: i64) -> i64 { CRUDE_KG * parts / 11_950 }
pub(crate) const KEROSENE_KG: i64 = share(3795);
const GASOLINE_KG: i64 = share(24);
const SOLAR_OIL_KG: i64 = share(463);
const LUBRICANTS_KG: i64 = share(498);
pub(crate) const RESIDUAL_KG: i64 = share(7128);
const UNEXPLAINED_KG: i64 = CRUDE_KG - KEROSENE_KG - GASOLINE_KG - SOLAR_OIL_KG
    - LUBRICANTS_KG - RESIDUAL_KG;

/// Original batches precede the added lines. Uniform plants keep the same
/// positive catalogue quantity for both. Units are catalogue thousandths.
#[derive(Clone, Copy)]
pub(crate) struct Output {
    original: i64,
    first: i64,
    later: i64,
}

impl Output {
    pub(crate) fn new(original: bool, good: &str, catalogue_milli: i64) -> Self {
        let first = match (original, good) {
            (true, "kerosene") => KEROSENE_KG,
            (true, "industrial_chemicals") => 0,
            _ => catalogue_milli,
        };
        Self { first, original: 1, later: catalogue_milli }
    }

    pub(crate) fn total(self, batches: i64) -> i64 {
        self.interval(0, batches)
    }

    /// Next count batches after completed batches in this shift. The nth
    /// batch alone is interval(n - 1, 1), never total(n).
    pub(crate) fn interval(self, completed: i64, count: i64) -> i64 {
        if count <= 0 { return 0; }
        let old = (self.original - completed).clamp(0, count);
        self.first * old + self.later * (count - old)
    }

    // Apply the workshop's 2.5% remainder rule to the marginal lot.
    // A chemical-only order must reach the first added batch.
    pub(crate) fn funded_batches(self, units: f64) -> i64 {
        let milli = units * 1000.;
        if milli <= self.first as f64 {
            return i64::from(milli >= (self.first as f64 * 0.025).max(1.));
        }
        let rest = milli - self.first as f64;
        let next = self.later as f64;
        let whole = (rest / next).floor();
        let tail = whole as i64 + i64::from(rest - whole * next >= (next * 0.025).max(1.));
        tail + if self.first != 0 || tail > 0 { self.original } else { 0 }
    }
}

/// Only the original batch. Yesterday's charge, if burned, belongs to
/// yesterday's output. Today's retention is removed exactly once.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub(crate) struct OriginalBatch {
    pub crude_kg: i64,
    pub kerosene_kg: i64,
    pub gasoline_unallocated_kg: i64,
    pub solar_oil_unallocated_kg: i64,
    pub lubricants_unallocated_kg: i64,
    pub residual_unallocated_kg: i64,
    pub retained_kg: i64,
    pub unexplained_kg: i64,
}

impl OriginalBatch {
    pub(crate) fn closed(completed: i64, retained_kg: i64) -> Option<Self> {
        if completed < 1 || !(0..=RESIDUAL_KG).contains(&retained_kg) { return None; }
        Some(Self {
            crude_kg: CRUDE_KG,
            kerosene_kg: KEROSENE_KG,
            gasoline_unallocated_kg: GASOLINE_KG,
            solar_oil_unallocated_kg: SOLAR_OIL_KG,
            lubricants_unallocated_kg: LUBRICANTS_KG,
            residual_unallocated_kg: RESIDUAL_KG - retained_kg,
            retained_kg,
            unexplained_kg: UNEXPLAINED_KG,
        })
    }
}
