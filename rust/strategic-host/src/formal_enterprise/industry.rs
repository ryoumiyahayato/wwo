use super::{enterprise_error, EnterpriseOpening, Enterprises};
use crate::{
    administrative::{AdminId, AdministrativeOpening},
    diagnostics::Diagnostic,
    formal_bootstrap::{local_id, START_DATE},
    formal_ledger::Ledger,
    formal_population::workforce::{production_recipe, RecipeOutput},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Deserialize)]
struct SiteRecord {
    key: String,
    name: String,
    site_name: String,
    polity: String,
    district: String,
    labor_pool: String,
    #[serde(default)]
    crew_from_unclassified: u32,
    crew_source: Option<String>,
    recipe: String,
    daily_capacity: i64,
    opening_stock_milli: BTreeMap<String, i64>,
    source: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IndustrialPlant {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) settlement_account: Option<String>,
    pub(super) key: String,
    pub name: String,
    pub site_name: String,
    pub polity: String,
    pub district: String,
    pub district_id: AdminId,
    pub labor_pool: String,
    pub recipe: String,
    pub source: String,
    pub daily_capacity: i64,
    pub workers_per_batch: i64,
    pub(crate) crew_from_unclassified: u32,
    pub inputs: BTreeMap<String, i64>,
    pub outputs: BTreeMap<String, i64>,
    pub(super) opening_stock_milli: BTreeMap<String, i64>,
}

impl IndustrialPlant {
    pub fn organization(&self) -> String {
        format!("organization:{}", self.key)
    }
    pub fn firm(&self) -> String {
        format!("firm:{}", self.key)
    }
    pub fn site(&self) -> String {
        format!("site:{}", self.key)
    }
    pub fn account(&self) -> String {
        self.settlement_account.clone().unwrap_or_else(|| format!("account:{}", self.key))
    }
    pub(crate) fn set_settlement_account(&mut self, account: String) {
        self.settlement_account = Some(account);
    }
    pub(crate) fn production_payment_reference(&self, minute: i64) -> String {
        if self.settlement_account.is_some() {
            format!("plant:{}:{}:{minute}", self.site(), self.account())
        } else { format!("plant:{}:{minute}", self.account()) }
    }

    pub(crate) fn financed(&self, state: &crate::formal_bootstrap::finance::private_credit::FinancedSite, prior: i64) -> Self {
        let mut plant = self.clone();
        plant.daily_capacity = state.daily_capacity;
        plant.settlement_account = Some(state.settlement_account.clone());
        for (good, per_batch) in &self.inputs {
            let remaining = self.remaining_material_milli(good, prior)
                + state.prepaid_materials_milli.get(good).copied().unwrap_or(0)
                - state.disposed_materials_milli.get(good).copied().unwrap_or(0);
            plant.opening_stock_milli.insert(good.clone(), prior.saturating_mul(*per_batch).saturating_add(remaining.max(0)));
        }
        plant
    }

    pub fn remaining_material_milli(&self, good: &str, completed_batches: i64) -> i64 {
        let reserved = self.opening_stock_milli.get(good).copied().unwrap_or(0);
        let per_batch = self.inputs.get(good).copied().unwrap_or(0);
        reserved
            .saturating_sub(completed_batches.saturating_mul(per_batch))
            .max(0)
    }
}

pub(super) fn recipe_amounts(rows: &[RecipeOutput]) -> io::Result<BTreeMap<String, i64>> {
    let mut amounts = BTreeMap::new();
    for row in rows {
        let milli = row.units * 1000.;
        if !milli.is_finite()
            || !(1.0..=1_000_000_000.0).contains(&milli)
            || (milli - milli.round()).abs() > 1e-7
            || amounts
                .insert(row.commodity_id.clone(), milli.round() as i64)
                .is_some()
        {
            return Err(invalid("invalid industrial recipe quantity"));
        }
    }
    Ok(amounts)
}

impl EnterpriseOpening {
    pub(crate) fn load_industry(
        &mut self,
        districts: &BTreeMap<String, AdminId>,
        map: &AdministrativeOpening,
        markets: &crate::formal_macro::MarketInputs,
        valid_pool: impl Fn(&str, &str) -> bool,
    ) -> io::Result<()> {
        #[derive(Deserialize)]
        struct Opening {
            date: String,
            sites: Vec<SiteRecord>,
        }
        let opening: Opening = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/industrial_enterprises_1900.json"
        ))?;
        if opening.date != START_DATE {
            return Err(invalid("invalid industrial opening date"));
        }
        for row in opening.sites {
            let district_id = *districts
                .get(&row.district)
                .ok_or_else(|| invalid(format!("unknown district {}", row.district)))?;
            let recipe = production_recipe(&row.recipe)
                .ok_or_else(|| invalid(format!("unknown recipe {}", row.recipe)))?;
            let inputs = recipe_amounts(&recipe.inputs)?;
            let outputs = recipe_amounts(&recipe.outputs)?;
            if outputs.is_empty() || !local_id(&row.key)
                || row.name.trim().is_empty()
                || row.site_name.trim().is_empty()
                || !(1..=1000).contains(&row.daily_capacity)
                || !(1..=1_000_000).contains(&recipe.workers_per_batch)
                || (row.crew_from_unclassified > 0
                    && !row
                        .crew_source
                        .as_ref()
                        .is_some_and(|s| s.starts_with("https://")))
                || !valid_pool(&row.polity, &row.labor_pool)
                || !row.source.starts_with("https://")
                || map
                    .region_id(district_id)
                    .is_some_and(|id| id != row.district)
                || map
                    .market_regions
                    .get(&district_id)
                    .and_then(|region| region.polity())
                    .is_some_and(|id| id.strip_prefix("state:").unwrap_or(id) != row.polity)
                || inputs.keys().any(|id| outputs.contains_key(id))
                || inputs
                    .keys()
                    .chain(outputs.keys())
                    .any(|id| !markets.lists_industrial_good(id))
                || row
                    .opening_stock_milli
                    .iter()
                    .any(|(id, n)| !inputs.contains_key(id) || !(0..=1_000_000_000).contains(n))
            {
                return Err(invalid(format!("invalid industrial site {}", row.key)));
            }
            let plant = IndustrialPlant {
                settlement_account: None,
                key: row.key,
                name: row.name,
                site_name: row.site_name,
                polity: row.polity,
                district: row.district,
                district_id,
                labor_pool: row.labor_pool,
                recipe: row.recipe,
                source: row.source,
                daily_capacity: row.daily_capacity,
                workers_per_batch: recipe.workers_per_batch as i64,
                crew_from_unclassified: row.crew_from_unclassified,
                inputs,
                outputs,
                opening_stock_milli: row.opening_stock_milli,
            };
            if self.has_firm(&plant.firm()) {
                return Err(invalid("duplicate industrial firm"));
            }
            self.industry.insert(plant.firm(), plant);
        }
        Ok(())
    }

    pub(crate) fn open_industry_accounts(&self, ledger: &mut Ledger) -> io::Result<()> {
        for plant in self.industry.values() {
            if ledger.default_account(&plant.firm()).is_none() {
                ledger.open_firm(&plant.firm(), &plant.account(), 0)?;
            }
        }
        Ok(())
    }
}

impl Enterprises {
    pub(super) fn industry_diagnostics(&self, opening: &EnterpriseOpening, day: i64,
        credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit) -> Vec<Diagnostic> {
        let mut errors = Vec::new();
        let empty = BTreeMap::new();
        let rows = self.industry_batches.as_ref().unwrap_or(&empty);
        if self.industry_batches.is_none() {
            errors.push(enterprise_error("enterprises", "industry_batches", "工业累计生产记录缺失"));
        }
        for (field, records) in [("industry_batches", rows), ("industry_daily_batches", &self.industry_daily_batches),
            ("industry_staffed_positions", &self.industry_staffed_positions),
            ("industry_restart_limits", &self.industry_restart_limits)] {
            for (firm, &amount) in records {
                let plant = opening.industry.get(firm).or_else(|| self.workshops.get(firm).map(|workshop| &workshop.plant))
                    .or_else(|| self.construction.plant(firm));
                let Some(plant) = plant else {
                    errors.push(enterprise_error(firm, field, "生产记录引用的企业未登记").with_dependency(firm));
                    continue;
                };
                let capacity = credit.sites().find(|site| site.firm == *firm).map_or(plant.daily_capacity, |site| site.peak_capacity);
                let limit = match field {
                    "industry_daily_batches" => {
                        if !rows.get(firm).is_some_and(|total| amount <= *total) {
                            errors.push(enterprise_error(firm, field, "当日产量缺少累计生产记录或超过累计产量").with_dependency(firm));
                        }
                        i128::from(capacity)
                    }
                    "industry_staffed_positions" => {
                        if !rows.contains_key(firm) {
                            errors.push(enterprise_error(firm, field, "在岗人数缺少对应累计生产记录").with_dependency(firm));
                        }
                        i128::from(capacity) * i128::from(plant.workers_per_batch)
                    }
                    "industry_restart_limits" => {
                        if self.stopped.contains(firm) {
                            errors.push(enterprise_error(firm, field, "停业企业不应保留复工批次限额").with_dependency(firm));
                        }
                        i128::from(capacity)
                    }
                    _ => i128::from(day.saturating_mul(capacity)),
                };
                if !(1..=limit).contains(&i128::from(amount)) {
                    errors.push(enterprise_error(firm, field, "生产、在岗或复工限额超过已登记企业容量")
                        .with_expected(format!("1..={limit}")).with_actual(amount.to_string()));
                }
            }
        }
        errors
    }
}
