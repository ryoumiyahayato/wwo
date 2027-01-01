use super::{enterprise_error, EnterpriseOpening, Enterprises};
use crate::{
    administrative::{AdminId, AdministrativeOpening},
    diagnostics::Diagnostic,
    formal_bootstrap::{local_id, START_DATE},
    formal_ledger::Ledger,
    formal_macro::{resources::Catchment, LocalInputs, MacroEconomy},
    formal_population::workforce::{opening_recipe, production_recipe, RecipeOutput},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[path = "salin.rs"]
mod salin;
mod rangoon;
mod langkat;
mod assam;
mod makum;
mod bayonne;
mod eisenschmidt;
mod newark;
mod kashiwazaki;
mod grozny;
mod campina;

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
    #[serde(skip)]
    pub(crate) method: Option<std::sync::Arc<crate::tech_pm::ProductionMethod>>,
    // Derived from the transfer record. Never trust a saved staffing projection.
    #[serde(skip)]
    pub(super) clichy_original: Option<bool>,
    #[serde(skip)]
    pub(crate) branobel_original: bool,
    #[serde(skip)]
    pub(crate) unclassified_still_batches: i64,
    // Keep the site identity for historical shift validation after conversion.
    #[serde(skip)]
    pub(crate) black_town_crew: bool,
    #[serde(skip)]
    pub(crate) bayonne_crew: bool,
    #[serde(skip)]
    pub(crate) half_rubber: bool,
    #[serde(skip)]
    pub(crate) rubber_offcut: bool,
    #[serde(skip)]
    pub(crate) balakhany_cost: Option<super::branobel::feed::FeedQuote>,
    #[serde(skip)]
    pub(super) salin_transfer: Option<(i64, i64)>,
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

#[derive(Serialize)]
#[serde(transparent)]
pub(crate) struct Line {
    pub state: crate::tech_pm::FacilityPmState,
    #[serde(skip)]
    pub plant: IndustrialPlant,
}

impl Line {
    pub(crate) fn install(base: &IndustrialPlant, state: crate::tech_pm::FacilityPmState) -> io::Result<Self> {
        Ok(Self { plant: Self::project(base, &state)?, state })
    }

    pub(crate) fn project(base: &IndustrialPlant, state: &crate::tech_pm::FacilityPmState) -> io::Result<IndustrialPlant> {
        let method = crate::tech_pm::catalog().method(state.current_id())?;
        if method.recipe != base.recipe || state.key() != base.site()
            || !crate::tech_pm::industrial::installation_valid(&base.key, &method.id) {
            return Err(invalid("PM belongs to another site or recipe"));
        }
        let mut plant = base.with_method(method);
        plant.half_rubber &= method.id == base.opening_method_id()
            && !state.contracts().any(|job| job.remaining_days == 0);
        if base.namdang_site() {
            if method.id != "coal_mine" || state.contracts().next().is_some() {
                return Err(invalid("unauthorized Namdang installation"));
            }
            plant.apply_namdang_working()?;
        }
        if base.assam_site() && method.id == "oil_refinery"
            && !state.contracts().any(|job| job.remaining_days == 0) {
            plant.apply_assam_still()?;
        }
        plant.branobel_original = base.branobel_original && method.id == "oil_refinery"
            && !state.contracts().any(|job| job.remaining_days == 0);
        if plant.branobel_original { plant.original_still_outputs(); }
        if method.id != "oil_refinery" || state.contracts().any(|job| job.remaining_days == 0) {
            plant.unclassified_still_batches = 0;
        }
        if plant.unclassified_still_batches > 0 { plant.outputs.remove("industrial_chemicals"); }
        if base.clichy_meter() {
            plant.clichy_original = Some(method.id == "thermal_power"
                && !state.contracts().any(|job| job.remaining_days == 0));
        }
        // New machinery does not consume warehouse stock.
        if base.historical_staff_site() && method.id == base.opening_method_id()
            && !state.contracts().any(|job| job.remaining_days == 0) {
            plant.apply_salin_staff();
        }
        let mut previous = base.opening_method_id();
        for job in state.contracts().filter(|job| job.remaining_days == 0) {
            if !crate::tech_pm::industrial::installation_valid(&base.key, &job.target_id) {
                return Err(invalid("incompatible site machinery"));
            }
            if job.carry_milli.iter().any(|(good, &qty)| qty <= 0 || qty > plant.remaining_material_milli(good)) {
                return Err(invalid("commissioned carry exceeds preceding physical inventory"));
            }
            plant.opening_stock_milli.clone_from(&job.carry_milli);
            if job.uses_freight() {
                let options = crate::tech_pm::catalog().site_options(&base.recipe, job.lines, job.scale);
                for (good, delivered) in options.method(&job.target_id)?.starting_fuel(options.method(previous)?) {
                    let on_hand = plant.opening_stock_milli.entry(good).or_default();
                    *on_hand = on_hand.checked_add(delivered)
                        .ok_or_else(|| invalid("commissioned warehouse quantity exceeds bounds"))?;
                }
            }
            previous = &job.target_id;
        }
        Ok(plant)
    }

    // Each interval covers the working days (start, end]. The day of
    // authorization used the previous method, the last conversion day is idle.
    fn periods(&self, through: i64) -> impl Iterator<Item=(i64, i64, &'static crate::tech_pm::ProductionMethod)> + '_ {
        let catalog = crate::tech_pm::catalog();
        let mut method = catalog.method(self.plant.opening_method_id()).unwrap();
        if self.plant.namdang_site() {
            // Historical credit and staff ceilings must use the same scaled
            // equipment as the paid shift, never the full catalogue crew.
            static ORIGINAL: std::sync::OnceLock<crate::tech_pm::ProductionMethod> = std::sync::OnceLock::new();
            method = ORIGINAL.get_or_init(|| self.plant.method.as_deref().unwrap().clone());
        }
        let mut start = 0;
        self.state.contracts().map(Some).chain(std::iter::once(None)).map(move |job| {
            let end = job.map_or(through, |j| j.started_minute / crate::formal_clock::MINUTES_PER_DAY);
            let period = (start, end.min(through), method);
            if let Some(job) = job {
                method = catalog.method(&job.target_id).unwrap();
                start = end + i64::from(method.retrofit_days);
            }
            period
        })
    }

    pub(crate) fn method_on(&self, day: i64) -> Option<&'static crate::tech_pm::ProductionMethod> {
        self.periods(day).find(|&(start, end, _)| start < day && end == day).map(|(_, _, m)| m)
    }

    pub(crate) fn batches_between(&self, from: i64, through: i64) -> i64 {
        self.periods(through).map(|(start, end, m)| {
            (end - start.max(from)).max(0).saturating_mul(i64::from(m.batches_per_day))
        }).fold(0, i64::saturating_add)
    }

    pub(crate) fn installed(&self) -> impl Iterator<Item=&'static crate::tech_pm::ProductionMethod> + '_ {
        self.periods(self.state.as_of_minute() / crate::formal_clock::MINUTES_PER_DAY)
            .filter(|(start, end, _)| start <= end).map(|(_, _, m)| m)
    }

    pub(crate) fn max_staff(&self) -> i64 {
        let scale = self.plant.batch_scale();
        self.installed().map(|m| i64::from(m.batches_per_day)
            * m.labor.iter().map(|j| i64::from(j.workers.div_ceil(scale))).sum::<i64>()).max().unwrap_or(0)
    }

    pub(crate) fn register(lines: &mut BTreeMap<String, Self>, plant: &IndustrialPlant) -> io::Result<()> {
        let catalog = crate::tech_pm::catalog();
        if catalog.method(&plant.recipe).is_ok() {
            let state = crate::tech_pm::FacilityPmState::from_legacy(catalog, &plant.site(), &plant.recipe)?;
            lines.insert(plant.firm(), Self::install(plant, state)?);
        }
        Ok(())
    }
}

impl EnterpriseOpening {
    pub(crate) fn bind_rubber_charges(&mut self) -> io::Result<()> {
        let method = crate::tech_pm::catalog().method("machine_works")?;
        for plant in self.industry.values_mut() {
            plant.half_rubber = plant.recipe == "machine_works" && plant.batch_scale() == 100
                && plant.is_historical_operation_only() && plant.opening_method_id() == method.id
                && method.inputs_milli.get("natural_rubber") == Some(&50)
                && method.outputs_milli.get("machinery") == Some(&1000)
                && plant.remaining_material_milli("natural_rubber") == 0;
        }
        Ok(())
    }
}

impl IndustrialPlant {
    // The scaled recipe's single rubber unit is a half-kilogram charge.
    // Market orders and freight still use tonnes and whole kilograms.
    pub(crate) fn charges_per_milli(&self, good: &str) -> i64 {
        if self.half_rubber && good == "natural_rubber" { 2 } else { 1 }
    }

    pub(crate) fn paid_charges(&self, good: &str) -> i64 {
        let scale = self.charges_per_milli(good);
        self.remaining_material_milli(good).saturating_mul(scale)
            .saturating_add(i64::from(scale == 2 && self.rubber_offcut))
    }

    pub(crate) fn charge_milli(&self, good: &str, n: i64) -> f64 {
        n as f64 / self.charges_per_milli(good) as f64
    }
    /// A source for a single installed line is not an organization research credential.
    pub(crate) fn is_historical_operation_only(&self) -> bool {
        self.historical_operator_site() || (self.key == "paris_clichy_1890" && self.recipe == "thermal_power"
            && self.polity == "country_fra" && self.district == "administrative_region:france_arrondissement_751")
            || (self.key == "ludvig_nobel" && self.recipe == "machine_works"
                && self.polity == "russian_empire" && self.district == "modern_admin1_fallback:RUS-2337:russian_empire"
                && self.labor_pool == "administrative_region:ristat_province_2")
    }

    pub(crate) fn opening_working_target(&self, economy: &MacroEconomy, center: &str) -> io::Result<i64> {
        // Preserve the pre-existing opening subscriptions. Actual work draws
        // the installed crew's pay only when the shift is staffed.
        if self.black_town_crew || self.bayonne_crew {
            let mut basis = self.with_method(crate::tech_pm::catalog().method("oil_refinery")?);
            basis.black_town_crew = false;
            basis.bayonne_crew = false;
            return basis.opening_working_target(economy, center);
        }
        // Historical sites can be costed before registration of their live PM line.
        if self.method.is_none() {
            if let Ok(pm) = crate::tech_pm::catalog().method(self.opening_method_id()) {
                let mut opening = self.with_method(pm);
                if self.historical_staff_site() { opening.apply_salin_staff(); }
                return opening.opening_working_target(economy, center);
            }
        }
        // One month of scheduled shifts and a second delivery horizon for distant inputs.
        let lead = self.inputs.keys().filter_map(|good| economy.freight_terms(good))
            .map(|(_, days, _)| days.ceil() as i64).max().unwrap_or(0).clamp(0, 30);
        let daily = if self.shared_crew() {
            let n = self.shift_capacity();
            let material = self.inputs.iter().map(|(id, q)|
                economy.industrial_input_price(center, id) * *q as f64 / 1000.).sum::<f64>();
            Some((economy.shift_pay(self, center, self.workers_per_batch, 10_000).total(n)
                + material * n as f64).ceil() as i64)
        } else { self.shift_cost(economy, center).checked_mul(self.shift_capacity()) };
        daily
            .and_then(|daily| daily.checked_mul(30 + lead))
            .filter(|&target| (0..=crate::formal_ledger::MAX_AMOUNT).contains(&target))
            .ok_or_else(|| invalid("opening working capital exceeds ledger limits"))
    }

    fn with_method(&self, method: &crate::tech_pm::ProductionMethod) -> Self {
        debug_assert_eq!(self.recipe, method.recipe);
        let mut plant = self.clone();
        let batch = method.batch(self.batch_scale());
        plant.inputs = batch.inputs_milli.iter().map(|(k, &q)| (k.clone(), i64::from(q))).collect();
        plant.outputs = batch.outputs_milli.iter().map(|(k, &q)| (k.clone(), i64::from(q))).collect();
        plant.workers_per_batch = batch.crew();
        plant.method = Some(std::sync::Arc::new(batch));
        plant
    }

    pub(crate) fn batch_scale(&self) -> u32 {
        // Historical overlays use hundredth batches. The site record caps the
        // count per shift. Actual output still requires funded inputs and labor.
        if self.historical_staff_site() || self.kharkov_site() || self.rangoon_site() || self.langkat_site()
            || self.assam_site() || self.namdang_site() || self.kashiwazaki_site() || self.grozny_site() { 1 }
        else if self.is_historical_operation_only() { 100 }
        else if self.source.contains("1/100 catalogue batch") { 100 } else { 1 }
    }

    pub(crate) fn shift_capacity(&self) -> i64 {
        self.daily_capacity * self.shifts_per_line()
    }

    pub(crate) fn shifts_per_line(&self) -> i64 {
        self.method.as_ref().map_or(1, |m| i64::from(m.batches_per_day))
    }

    pub(crate) fn shift_hours(&self) -> i64 {
        self.method.as_ref().map_or(8, |m| i64::from(m.hours_per_worker))
    }

    // A legacy workforce count alone says nothing about occupational skills.
    // Registered lines already carry the scaled, currently installed method.
    pub(crate) fn ordinary_posts(&self) -> i64 {
        self.method.as_ref().map_or(0, |m| m.labor.iter()
            .filter(|j| j.skill_id.is_none() && matches!(j.occupation_id.as_str(), "farmer" | "laborer"))
            .map(|j| i64::from(j.workers)).sum())
    }

    // Resource slots are measured in legacy primary-output units. An electric
    // mine still consumes its deposit. Dairy and beef draw on the same pasture.
    pub(crate) fn resource_lot(&self) -> Option<(&'static str, f64)> {
        if self.namdang_site() {
            return Some(("coal", crate::formal_macro::assam::lease::LOT_KG as f64 / 1000.));
        }
        let recipe = production_recipe(&self.recipe)?;
        if !recipe.inputs.is_empty() { return None; }
        let first = recipe.outputs.first()?;
        let ratio = if let Some(method) = &self.method {
            let base = crate::tech_pm::catalog().method(&self.recipe).ok()?;
            let (source, &kg) = base.source_kg.first_key_value()?;
            f64::from(method.source_kg[source]) / f64::from(kg)
        } else { 1. };
        Some((&first.commodity_id, first.units * ratio / f64::from(self.batch_scale())))
    }

    pub(crate) fn registered_key(&self) -> &str { &self.key }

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

    pub(crate) fn initial_materials(&self) -> &BTreeMap<String, i64> {
        &self.opening_stock_milli
    }

    pub fn remaining_material_milli(&self, good: &str) -> i64 {
        if good == "electricity_service" { return 0; }
        self.opening_stock_milli.get(good).copied().unwrap_or_default()
    }

    // The old format recorded only completed batches. Freeze its estimate
    // once on import, before applying any alternative bill of materials.
    pub(crate) fn legacy_materials(&self, batches: i64) -> BTreeMap<String, i64> {
        self.opening_stock_milli.iter().map(|(id, &qty)| {
            let used = batches.saturating_mul(self.inputs.get(id).copied().unwrap_or_default());
            (id.clone(), qty.saturating_sub(used).max(0))
        }).collect()
    }

    // Called only on the current shift's working copy. Preserve the balance
    // ahead of the private tank so execution can charge exactly the excess.
    pub(crate) fn offer_assam_tank(&mut self, kg: i64) -> Option<(i64,i64)> {
        if kg <= 0 || !self.assam_site() || !self.inputs.contains_key("crude_petroleum") { return None; }
        self.offer_private_tank(kg)
    }

    // Working copy only. Paid opening and credit material is drawn first.
    pub(crate) fn offer_works_coke(&mut self, kg:i64) -> Option<(i64,i64)> {
        if kg <= 0 || !self.donbas_site() || !self.salin_original_staff()
            || self.recipe != "blast_furnace" || self.inputs.get("coke") != Some(&6000) { return None; }
        let stock = self.opening_stock_milli.entry("coke".into()).or_default();
        let prior = *stock;
        *stock = prior.checked_add(kg)?;
        Some((prior,kg))
    }

    pub(crate) fn offer_private_tank(&mut self, kg: i64) -> Option<(i64,i64)> {
        if kg <= 0 || !self.inputs.contains_key("crude_petroleum") { return None; }
        let stock = self.opening_stock_milli.entry("crude_petroleum".into()).or_default();
        let prior = *stock;
        *stock = prior.checked_add(kg)?;
        Some((prior,kg))
    }

    pub(crate) fn shift_stock(&self, balances: Option<&BTreeMap<String, i64>>,
        credit: Option<&crate::formal_bootstrap::finance::private_credit::FinancedSite>) -> Self {
        let mut line = self.clone();
        if let Some(stock) = balances {
            line.opening_stock_milli.clone_from(stock);
        }
        if let Some(site) = credit {
            line.rubber_offcut = line.half_rubber && site.rubber_offcut;
            line.daily_capacity = site.daily_capacity;
            // project_salin_transfer removes post-acquisition purchases from
            // usable capacity. Retaining one old still leaves only that still
            // in service until a paid expansion raises daily_capacity.
            if line.bayonne_crew && line.unclassified_still_batches == 2
                && site.daily_capacity > 0 && matches!(line.salin_transfer, Some((_, 1))) {
                line.unclassified_still_batches = 1;
            }
            if line.mixed_still() {
                // Added equipment uses the catalogue, including its co-product.
                if let Some(method) = &line.method {
                    line.outputs = method.outputs_milli.iter().map(|(k, &q)| (k.clone(), i64::from(q))).collect();
                }
            }
            line.set_settlement_account(site.settlement_account.clone());
            for (id, qty) in &site.prepaid_materials_milli {
                *line.opening_stock_milli.entry(id.clone()).or_default() += qty;
            }
            for (id, qty) in &site.disposed_materials_milli {
                if let Some(left) = line.opening_stock_milli.get_mut(id) {
                    *left = (*left - qty).max(0);
                }
            }
        }
        line
    }

    /// Draw only the inputs of the executed shift, opening lots first.
    pub(crate) fn withdraw_prepaid(&self, batches: i64, opening: &mut BTreeMap<String, i64>,
        mut financed: Option<&mut BTreeMap<String, i64>>) -> BTreeMap<String, i64> {
        let mut used = BTreeMap::new();
        for (id, per_batch) in &self.inputs {
            if id == "electricity_service" { continue; }
            let mut need = batches * per_batch;
            if self.charges_per_milli(id) == 2 {
                need = (need - i64::from(self.rubber_offcut)).max(0).saturating_add(1) / 2;
            }
            if let Some(left) = opening.get_mut(id) {
                let take = need.min(*left);
                *left -= take;
                need -= take;
            }
            if let Some(left) = financed.as_deref_mut().and_then(|stock| stock.get_mut(id)) {
                let take = need.min(*left);
                *left -= take;
                if take > 0 { used.insert(id.clone(), take); }
            }
        }
        used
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
    pub(crate) fn market_plants(
        economy: &MacroEconomy, center: &str, inputs: &LocalInputs, slots: &Catchment,
        pool: &str, district: AdminId, names: &BTreeMap<AdminId, &str>, label: &str,
    ) -> io::Result<Vec<IndustrialPlant>> {
        // Scenario estimates: cover a day's basket, preserving five of the six
        // days in the local producer till for other orders, including restocking.
        let local = &economy.local[center];
        let mut workers = (inputs.hours / 8.).floor() as i64;
        let mut budget = (local.producer_cash / 6.).floor() as i64;
        let mut plants = Vec::new();
        let mut demand = inputs.basket.clone();
        // Size upstream supply for household goods even when the local mill
        // would depend on imported fuel. Workshops also buy these inputs.
        let mut line = None;
        for (id, description) in [
            ("cotton_mill", "棉纺厂"), ("wool_mill", "毛纺厂"),
            ("flour_mill", "面粉厂"), ("oil_press", "榨油厂"),
        ] {
            let recipe = opening_recipe(id).ok_or_else(|| invalid("missing opening mill recipe"))?;
            let output = &recipe.outputs[0];
            let lots = inputs.basket.get(output.commodity_id.as_str()).copied().unwrap_or_default() / output.units;
            if lots <= 0. { continue; }
            let mut supported = lots;
            let mut local_inputs = 0;
            for input in &recipe.inputs {
                let good = input.commodity_id.as_str();
                *demand.entry(good).or_default() += lots * input.units;
                let index = economy.commodity_index(good).ok_or_else(|| invalid("missing processing input"))?;
                if slots.produces(index) {
                    local_inputs += 1;
                } else {
                    // Leave half the shelf to households and other workshops.
                    let days = economy.freight_terms(good).map_or(1., |(_, days, _)| days.max(1.));
                    let daily = local.goods[good].inventory / (2. * days);
                    supported = supported.min(daily / input.units);
                }
            }
            // Prefer replenishable inputs, then full industrial batches in
            // catalogue order. For small workshops prioritize basic foods.
            use crate::formal_household::demand::{tier, Tier};
            let full = supported >= 1.;
            let staple = tier(&output.commodity_id) == Some(Tier::Survival);
            let score = (local_inputs, full, !full && staple, supported.min(1.));
            if line.as_ref().is_none_or(|&(best, _, _, _)| score > best) {
                line = Some((score, id, description, supported.max(0.01)));
            }
        }
        // Opening workshops for local timber, coal and limestone. Use
        // workshop lots (1/100 of an industrial batch), at most ten per day.
        // The same remaining workers, capital, invoice and input checks
        // apply to all lines. A commission still needs a paying customer.
        let upstream = [
            ("sawmill", "锯木厂", "timber", 0.10),
            ("coke_works", "焦化厂", "coal", 0.08),
            ("cement_works", "水泥厂", "limestone", 0.35),
        ].into_iter().filter_map(|(id, name, feed, fraction)| {
            let recipe = opening_recipe(id)?;
            let index = economy.commodity_index(feed)?;
            let supply = inputs.resources.capacity(index, 1., None);
            let lots = (fraction * supply / recipe.outputs[0].units).min(0.10);
            (lots >= 0.01).then_some((id, name, lots))
        });
        for (id, description, processing) in line.into_iter().map(|(_, id, name, lots)| (id, name, lots)).chain([
            ("coal_mine", "煤矿", 0.), ("iron_mine", "铁矿", 0.),
            ("copper_mine", "铜矿", 0.), ("cotton_plantation", "棉场", 0.),
        ]).chain(upstream) {
            let recipe = opening_recipe(id).ok_or_else(|| invalid("missing opening industry recipe"))?;
            let output = &recipe.outputs[0];
            let good = output.commodity_id.as_str();
            let mut need = demand.get(good).copied().unwrap_or_default();
            let site = if recipe.inputs.is_empty() {
                let index = economy.commodity_index(good).ok_or_else(|| invalid("missing primary good"))?;
                let hours = 8. * recipe.workers_per_batch as f64 / output.units;
                let best = slots.districts.iter().filter_map(|slot| {
                    let capacity = inputs.resources.opening_capacity(index, hours, slot.id);
                    let lots = (capacity / output.units).floor() as i64;
                    (lots > 0).then_some((lots, slot.id))
                }).max();
                let Some((lots, site)) = best else { continue };
                // A working deposit can supply other markets even without local retail demand.
                need = need.max(output.units).min(lots as f64 * output.units);
                site
            } else {
                need = processing * output.units;
                district
            };
            let region = names.get(&site).ok_or_else(|| invalid("unregistered opening industrial district"))?;
            let name = format!("{label}{description}（{}）", site.index());
            let Some(mut plant) = IndustrialPlant::market_plant(center, &name, &local.unit, region,
                site, pool, recipe, need, workers)? else { continue };
            let cost = plant.shift_cost(economy, center);
            plant.daily_capacity = plant.daily_capacity.min(budget / cost);
            if plant.daily_capacity == 0 { continue; }
            // The opening labor budget already discounts residents of unknown age.
            // Settlement still checks residents, migration, service and available hours.
            let crew = plant.workers_per_batch * plant.daily_capacity;
            plant.crew_from_unclassified = u32::try_from(crew).map_err(|_| invalid("opening crew overflow"))?;
            workers -= crew;
            budget -= cost * plant.daily_capacity;
            // Prepay nonlocal inputs from the same capital budget. A kit can
            // only include whole shifts actually for sale in this catchment.
            // Several new lines share the mill's fuel shelf. Do not prepay
            // a second kit against the same unwithdrawn D0 inventory.
            // Buy the inputs from live stocks at production time instead.
            if matches!(id, "sawmill" | "coke_works" | "cement_works") {
                plants.push(plant);
                continue;
            }
            for (good, &qty) in &plant.inputs {
                let index = economy.commodity_index(good).unwrap();
                if slots.produces(index) { continue; }
                let Some((_, days, _)) = economy.freight_terms(good) else { continue };
                let stock = local.goods[good];
                let affordable = budget * 1000 / stock.price_centimes;
                let limit = (stock.inventory * 500.).floor() as i64;
                let batches = (affordable.min(limit) / qty).min(plant.daily_capacity * days.ceil() as i64);
                if batches <= 0 { continue; }
                let milli = batches * qty;
                let quote = economy.retail_quote(&local.unit, center, good, milli, stock.price_centimes)?;
                if quote.amount_centimes <= 0 || quote.amount_centimes > budget { continue; }
                budget -= quote.amount_centimes;
                plant.opening_stock_milli.insert(good.clone(), milli);
            }
            plants.push(plant);
        }
        Ok(plants)
    }

    pub(crate) fn has_market_subscriptions(ledger: &Ledger) -> bool {
        ledger.opening_subscriptions() || ledger.monetary_vouchers().iter().any(|v| v.minute == 0
            && (v.id.starts_with("issuance:reserve_conversion:") || v.id.starts_with("issuance:opening_cash:")) && v.id.contains(":market_subscription:firm:market_opening_"))
    }

    pub(crate) fn with_market_plants(
        &self, plants: Vec<(&str, IndustrialPlant)>, economy: &mut MacroEconomy,
        ledger: &mut Ledger, saved: Option<&Ledger>,
    ) -> io::Result<Self> {
        // Bootstrap metadata is shared across worlds. Keep the selected world's
        // catchments and its saved roster out of the shared historical template.
        let mut opening = if self.firms.is_empty() { Self::default() } else { Self::load()? };
        opening.city_models.clone_from(&self.city_models);
        opening.industry.clone_from(&self.industry);
        for (center, plant) in plants {
            let firm = plant.firm();
            if opening.has_firm(&firm) { return Err(invalid("duplicate opening enterprise")); }
            let mut amount = plant.daily_capacity * plant.shift_cost(economy, center);
            let mut purchases = Vec::new();
            for (good, &milli) in &plant.opening_stock_milli {
                let price = economy.local[center].goods[good].price_centimes;
                let quote = economy.retail_quote(&plant.polity, center, good, milli, price)?;
                amount += quote.amount_centimes;
                purchases.push((good, quote));
            }
            let id = format!("market_subscription:{firm}");
            let market = economy.markets()[&plant.polity].id.clone();
            let payer = format!("account:market_receipts:{market}");
            let account = plant.account();
            if let Some(saved) = saved {
                if saved.default_account(&firm).is_none_or(|balance| balance.account_id != account)
                    || (saved.payment(&id).is_some() || saved.carried_opening(&account, center, None) != Some(amount))
                        && !saved.has_payment(&id, &payer, &account, amount, "equity_issue", center) {
                    return Err(invalid(format!("missing or invalid opening subscription for {firm}")));
                }
            } else {
                ledger.open_firm(&firm, &account, 0)?;
                if economy.local[center].producer_cash < amount as f64 {
                    return Err(invalid("insufficient local producer capital"));
                }
                let till = &mut economy.local.get_mut(center).unwrap().producer_cash;
                ledger.subscribe_opening_capital(&market, till, amount, &id, |ledger, _| {
                    ledger.transfer(&id, &payer, &account, amount, 0, "equity_issue", center)
                })?;
            }
            for (good, quote) in purchases {
                let purchase = format!("market_material:{firm}:{good}");
                if let Some(saved) = saved {
                    if (saved.payment(&purchase).is_some() || saved.carried_opening(&account, center, Some(good)) != Some(quote.amount_centimes))
                        && !saved.has_payment(&purchase, &account, &payer, quote.amount_centimes, "goods", center) {
                        return Err(invalid(format!("invalid opening material purchase for {firm}")));
                    }
                } else {
                    let price = quote.unit_centimes;
                    economy.sell_existing_stock(&plant.polity, &market, quote, price, |cost| {
                        ledger.transfer(&purchase, &account, &payer, cost, 0, "goods", center)
                    })?;
                }
            }
            opening.industry.insert(firm, plant);
        }
        Ok(opening)
    }

    pub(crate) fn load_industry(
        &mut self,
        districts: &BTreeMap<String, AdminId>,
        map: &AdministrativeOpening,
        markets: &crate::formal_macro::MarketInputs,
        paris_clichy_opening: bool,
        nobel: bool,
        salin: bool,
        donbas: bool,
        railway_works: bool,
        chemnitz: bool,
        rangoon: bool,
        langkat: bool,
        assam: bool,
        baku_works: bool,
        newark_tools: bool,
        kashiwazaki: bool,
        grozny: bool,
        campina: bool,
        valid_pool: impl Fn(&str, &str) -> bool,
    ) -> io::Result<()> {
        #[derive(Deserialize)]
        struct Opening {
            date: String,
            sites: Vec<SiteRecord>,
        }
        let mut opening: Opening = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/industrial_enterprises_1900.json"
        ))?;
        if opening.date != START_DATE {
            return Err(invalid("invalid industrial opening date"));
        }
        if paris_clichy_opening {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_paris_clichy_v1.json"
            ))?;
            if sample.date != START_DATE || sample.sites.len() != 1 ||
                sample.sites[0].key != "paris_clichy_1890" || sample.sites[0].daily_capacity != 10 ||
                sample.sites[0].recipe != "thermal_power" || !sample.sites[0].opening_stock_milli.is_empty() ||
                sample.sites[0].crew_from_unclassified != 0 {
                return Err(invalid("invalid Paris Clichy bounded sample"));
            }
            opening.sites.extend(sample.sites);
        }
        if nobel {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_ludvig_nobel_v3.json"
            ))?;
            let anchor = opening.sites.iter().find(|row| row.key == "putilov")
                .ok_or_else(|| invalid("missing St Petersburg district anchor"))?;
            let [row] = sample.sites.as_slice() else { return Err(invalid("expected one Nobel works")); };
            if sample.date != START_DATE || row.key != "ludvig_nobel" || row.recipe != "machine_works"
                || row.polity != anchor.polity || row.district != anchor.district || row.labor_pool != anchor.labor_pool
                || row.daily_capacity != 1 || row.crew_from_unclassified != 0 || !row.opening_stock_milli.is_empty()
            {
                return Err(invalid("invalid St Petersburg engineering works"));
            }
            opening.sites.extend(sample.sites);
        }
        if salin {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_salin_solvay_v4.json"
            ))?;
            if sample.date != START_DATE || !matches!(sample.sites.as_slice(), [row] if salin::valid_record(row)) {
                return Err(invalid("invalid Salin opening site"));
            }
            opening.sites.extend(sample.sites);
        }
        if donbas {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_donbas_v6.json"
            ))?;
            if sample.date != START_DATE || !matches!(sample.sites.as_slice(), [furnace, machine]
                if salin::valid_donbas(furnace, salin::FURNACE) && salin::valid_donbas(machine, salin::MACHINE)) {
                return Err(invalid("invalid Donbas opening sites"));
            }
            opening.sites.extend(sample.sites);
        }
        if railway_works {
            #[derive(Deserialize)]
            struct Capacity { key: String, daily_capacity: i64, workers_1899: i64 }
            #[derive(Deserialize)]
            struct RailOpening { date: String, sites: Vec<SiteRecord>, baldwin: Capacity }
            let sample: RailOpening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_kharkov_v8.json"
            ))?;
            if sample.date != START_DATE || !matches!(sample.sites.as_slice(), [row]
                if row.key == "kharkov_locomotive" && row.daily_capacity == 1
                    && row.crew_from_unclassified == 0 && row.opening_stock_milli.is_empty()) {
                return Err(invalid("invalid Kharkov locomotive works"));
            }
            let limit = sample.baldwin;
            let plant = opening.sites.iter_mut().find(|row| row.key == "baldwin_locomotive")
                .ok_or_else(|| invalid("missing Philadelphia locomotive works"))?;
            if limit.key != plant.key || limit.workers_1899 != 6336 || limit.daily_capacity != limit.workers_1899 / 1800
                || plant.polity != "united_states_1900" || plant.recipe != "railway_works"
                || plant.district != "administrative_region:newberry_us_pa_state"
                || plant.labor_pool != "us_city_pennsylvania_philadelphia"
                || plant.daily_capacity != 1 || plant.crew_from_unclassified != 0
                || plant.opening_stock_milli != BTreeMap::from([
                    ("steel".into(), 168_000), ("lumber".into(), 28_000), ("machinery".into(), 8_400)])
            {
                return Err(invalid("invalid Baldwin opening works or materials"));
            }
            // Same firm, paid inventory and technology. Only the installed
            // ceiling changes before working capital competes for local savings.
            plant.daily_capacity = limit.daily_capacity;
            opening.sites.extend(sample.sites);
        }
        if chemnitz {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_chemnitz_v9.json"
            ))?;
            let [row] = sample.sites.as_slice() else { return Err(invalid("expected one Chemnitz works")); };
            if !railway_works || sample.date != START_DATE || row.key != "hartmann_chemnitz"
                || row.daily_capacity != 1 || row.crew_from_unclassified != 0 || !row.opening_stock_milli.is_empty() {
                return Err(invalid("invalid Chemnitz machine-tool opening"));
            }
            opening.sites.extend(sample.sites);
        }
        if rangoon {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_rangoon_v12.json"
            ))?;
            if !chemnitz || sample.date != START_DATE || !rangoon::valid_records(&sample.sites) {
                return Err(invalid("invalid Burma oil installations"));
            }
            opening.sites.extend(sample.sites);
        }
        if langkat {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_langkat_v15.json"
            ))?;
            if !rangoon || sample.date != START_DATE || !langkat::valid_records(&sample.sites) {
                return Err(invalid("invalid Langkat oil installations"));
            }
            opening.sites.extend(sample.sites);
        }
        if assam {
            if !langkat { return Err(invalid("inconsistent Assam opening")); }
            opening.sites.push(assam::opening_site()?);
        }
        if markets.industry_namdang {
            if !assam { return Err(invalid("Namdang requires Assam market")); }
            opening.sites.push(makum::opening_site());
        }
        if baku_works {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_baku_works_v37.json"
            ))?;
            if !assam || sample.date != START_DATE || !eisenschmidt::valid_records(&sample.sites) {
                return Err(invalid("invalid Baku machine works opening"));
            }
            opening.sites.extend(sample.sites);
        }
        if newark_tools {
            let sample: Opening = serde_json::from_slice(include_bytes!(
                "../../../../data/world_map/historical/industrial_newark_v96.json"
            ))?;
            if !baku_works || sample.date != START_DATE || !newark::valid_records(&sample.sites) {
                return Err(invalid("invalid Newark machine tool works opening"));
            }
            opening.sites.extend(sample.sites);
        }
        if kashiwazaki { opening.sites.push(kashiwazaki::opening()); }
        if grozny { opening.sites.push(grozny::opening()); }
        if campina { opening.sites.push(campina::opening()); }
        for row in opening.sites {
            let district_id = *districts
                .get(&row.district)
                .ok_or_else(|| invalid(format!("unknown district {}", row.district)))?;
            let recipe = opening_recipe(&row.recipe)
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
            let mut plant = IndustrialPlant {
                method: None,
                branobel_original: false,
                unclassified_still_batches: 0,
                black_town_crew: false,
                bayonne_crew: false,
                half_rubber: false, rubber_offcut: false,
                balakhany_cost: None,
                clichy_original: (railway_works && row.key == "paris_clichy_1890").then_some(true),
                salin_transfer: None,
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
            if plant.clichy_original.is_some() && !plant.clichy_meter() {
                return Err(invalid("invalid Clichy generator location"));
            }
            if plant.key == "hartmann_chemnitz" && (!chemnitz || !plant.chemnitz_site()) {
                return Err(invalid("unexpected Chemnitz plant or workforce"));
            }
            if plant.key == eisenschmidt::KEY && (!baku_works || !plant.eisenschmidt_site()) {
                return Err(invalid("unexpected Baku machine works or workforce"));
            }
            if plant.key == newark::KEY && (!newark_tools || !plant.newark_tools_site()) {
                return Err(invalid("unexpected Newark works or workforce"));
            }
            if plant.key == campina::KEY {
                if !campina || !plant.campina_site() || !plant.opening_stock_milli.is_empty()
                    || plant.crew_from_unclassified != 0 {
                    return Err(invalid("unexpected Campina works or workforce"));
                }
                plant.bind_unclassified_stills(1)?;
            }
            if plant.key == grozny::KEY {
                if !grozny || !plant.grozny_site() || !plant.opening_stock_milli.is_empty()
                    || plant.crew_from_unclassified != 0 {
                    return Err(invalid("unexpected Grozny works or workforce"));
                }
                plant.bind_unclassified_stills(1)?;
            }
            if plant.key == kashiwazaki::KEY {
                if !kashiwazaki || !plant.kashiwazaki_site() || !plant.opening_stock_milli.is_empty()
                    || plant.crew_from_unclassified != 0 {
                    return Err(invalid("unexpected Kashiwazaki works or workforce"));
                }
                plant.bind_unclassified_stills(1)?;
            }
            if plant.key == "kharkov_locomotive" && (!railway_works || !plant.kharkov_site()) {
                return Err(invalid("invalid Kharkov opening roster"));
            }
            if plant.key == salin::KEY && (!salin || !plant.salin_site()) {
                return Err(invalid("invalid Salin roster"));
            }
            if matches!(plant.key.as_str(), salin::FURNACE | salin::MACHINE) && (!donbas || !plant.donbas_site()) {
                return Err(invalid("invalid Donbas roster"));
            }
            if matches!(plant.key.as_str(), rangoon::FIELD | rangoon::REFINERY) && (!rangoon || !plant.rangoon_site()) {
                return Err(invalid("unexpected Burma oil district or workforce"));
            }
            if matches!(plant.key.as_str(), langkat::FIELD | langkat::REFINERY) && (!langkat || !plant.langkat_site()) {
                return Err(invalid("unexpected Langkat oil district or workforce"));
            }
            if plant.key == assam::FIELD || plant.key == assam::REFINERY && (!assam || !plant.assam_site()) {
                return Err(invalid("unexpected Assam Oil firm or site"));
            }
            if plant.key == makum::KEY {
                if !markets.industry_namdang { return Err(invalid("unexpected Namdang lease")); }
                plant.apply_namdang_working()?;
            }
            if plant.assam_site() {
                plant.apply_assam_still()?;
                let _ = assam::original_field()?;
            }
            if plant.historical_staff_site() {
                plant = plant.with_method(crate::tech_pm::catalog().method(plant.opening_method_id())?);
                plant.apply_salin_staff();
                if plant.inputs.keys().chain(plant.outputs.keys()).any(|id| !markets.lists_industrial_good(id)) {
                    return Err(invalid("missing historical installation market good"));
                }
            }
            if plant.key == "ludvig_nobel" && (!nobel || !plant.is_historical_operation_only()) {
                return Err(invalid("Nobel works must retain its installation-only status"));
            }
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
    pub(crate) fn material_stock(&self, firm: &str) -> Option<&BTreeMap<String, i64>> {
        self.industry_materials_milli.as_ref()?.get(firm)
    }

    pub(crate) fn opening_balance(&self, plant: &IndustrialPlant, good: &str) -> i64 {
        self.material_stock(&plant.firm()).map_or_else(|| plant.remaining_material_milli(good),
            |stock| stock.get(good).copied().unwrap_or_default())
    }

    pub(super) fn industry_diagnostics(&self, opening: &EnterpriseOpening, day: i64,
        credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit,
        auctions: &crate::formal_bootstrap::finance::auction::AuctionBook) -> Vec<Diagnostic> {
        let mut errors = Vec::new();
        let empty = BTreeMap::new();
        let rows = self.industry_batches.as_ref().unwrap_or(&empty);
        if self.industry_batches.is_none() {
            errors.push(enterprise_error("enterprises", "industry_batches", "工业累计生产记录缺失"));
        }
        if let Some(stocks) = &self.industry_materials_milli {
            for (firm, stock) in stocks {
                let plant = opening.industry.get(firm).or_else(|| self.workshops.get(firm).map(|w| &w.plant))
                    .or_else(|| self.construction.plant(firm));
                let plant = self.lines.get(firm).map(|line| &line.plant).or(plant);
                // Before the first shift only paid inventory sales reduce opening lots.
                let cleared = auctions.last_sale(firm).is_some() && plant.is_some_and(|p| stock.iter().all(|(g,q)| {
                    let sold: i128 = auctions.historical_inventory(firm,g) + auctions.sales().filter(|(l,_)| l.firm == *firm)
                        .map(|(l,_)| i128::from(l.inventory.get(g).copied().unwrap_or(0))
                            - i128::from(l.prepaid.get(g).copied().unwrap_or(0))).sum::<i128>();
                    i128::from(*q) + sold == i128::from(p.remaining_material_milli(g))
                }));
                if !rows.contains_key(firm) && !cleared || plant.is_none_or(|p| stock.len() != p.opening_stock_milli.len()
                    || stock.iter().any(|(id, qty)| p.opening_stock_milli.get(id).is_none_or(|cap| !(0..=*cap).contains(qty)))) {
                    errors.push(enterprise_error(firm, "industry_materials_milli", "厂内预付料归属、品种或余额无效"));
                }
            }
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
                if field == "industry_batches" && !self.lines.get(firm).map_or(plant, |l| &l.plant).opening_stock_milli.is_empty() && self.material_stock(firm).is_none() {
                    errors.push(enterprise_error(firm, "industry_materials_milli", "已生产的企业缺少预付料余额"));
                }
                let capacity = credit.sites().find(|site| site.firm == *firm).map_or(plant.daily_capacity, |site| site.peak_capacity);
                let line = self.lines.get(firm);
                let limit = match field {
                    "industry_daily_batches" => {
                        if !rows.get(firm).is_some_and(|total| amount <= *total) {
                            errors.push(enterprise_error(firm, field, "当日产量缺少累计生产记录或超过累计产量").with_dependency(firm));
                        }
                        i128::from(capacity) * i128::from(line.map_or(1, |l| l.batches_between(day - 1, day)))
                    }
                    "industry_staffed_positions" => {
                        if !rows.contains_key(firm) {
                            errors.push(enterprise_error(firm, field, "在岗人数缺少对应累计生产记录").with_dependency(firm));
                        }
                        line.map_or_else(|| i128::from(capacity) * i128::from(plant.workers_per_batch),
                            |l| i128::from(l.staff_ceiling(capacity)))
                    }
                    "industry_restart_limits" => {
                        if self.stopped.contains(firm) {
                            errors.push(enterprise_error(firm, field, "停业企业不应保留复工批次限额").with_dependency(firm));
                        }
                        i128::from(capacity) * i128::from(line.map_or(1, |l| l.plant.shifts_per_line()))
                    }
                    _ => i128::from(capacity) * i128::from(line.map_or(day, |l| l.batches_between(0, day))),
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

#[cfg(test)]
mod pm_tests {
    use super::*;
    #[test]
    fn production_switch_installs_all_92_bills_without_inheriting_old_goods() -> io::Result<()> {
        let world = crate::formal_bootstrap::WorldBootstrap::load()?.create("united_states_1900")?;
        let mut seen = 0;
        for m in crate::tech_pm::catalog().methods() {
            let mut site = world.industrial_plants().map(|(p,_)| p).find(|p| p.recipe == m.recipe && p.batch_scale() == 1)
                .cloned().map(Ok).unwrap_or_else(|| {
                    let p = world.industrial_plants().find(|(p,_)| p.recipe == "steelworks").unwrap().0;
                    let recipe = production_recipe(&m.recipe).unwrap();
                    IndustrialPlant::market_plant("pm", "PM", &p.polity, &p.district, p.district_id,
                        &p.labor_pool, recipe, 1., 100_000).map(|site| site.unwrap())
                })?;
            let scale = site.batch_scale();
            site = site.with_method(m);
            assert_eq!(site.inputs.len(), m.inputs_milli.len());
            assert_eq!(site.outputs.len(), m.outputs_milli.len());
            for (id, qty) in &m.inputs_milli { assert_eq!(site.inputs[id], i64::from(qty.div_ceil(scale))); }
            for (id, qty) in &m.outputs_milli { assert_eq!(site.outputs[id], i64::from(qty / scale)); }
            let batch = site.method.as_ref().unwrap();
            assert_eq!(site.workers_per_batch, batch.crew());
            assert_eq!(site.shift_capacity(), site.daily_capacity * i64::from(m.batches_per_day));
            assert_eq!(batch.labor.len(), m.labor.len());
            assert_eq!(batch.primary_output, m.primary_output);
            let shift = crate::tech_pm::ProductionShift { method: batch, batches: site.shift_capacity(), scale };
            assert_eq!(shift.jobs().map(|(_, count)| count).sum::<i64>(), shift.batches * site.workers_per_batch);
            for (id, loss) in shift.losses_milli() {
                assert_eq!(loss, i64::from(m.losses_milli[id].div_ceil(scale)) * shift.batches);
            }
            assert_eq!(shift.residue_grams(), i64::from(m.residue_kg) * shift.batches * 1000 / i64::from(scale));
            for (id, qty) in &m.losses_milli { assert_eq!(batch.losses_milli[id], qty.div_ceil(scale)); }
            assert_eq!(site.resource_lot().is_some(), m.source_kg.keys().any(|k| k != "air_water"), "{}", m.id);
            seen += 1;
        }
        assert_eq!(seen, 82 + 5 + 1 + 5);
        Ok(())
    }
}
