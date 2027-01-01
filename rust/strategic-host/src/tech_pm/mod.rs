//! Physical production methods and paid conversions for industrial sites.
use crate::{formal_clock::GameClock, formal_save::invalid};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

pub mod industrial;
pub(crate) mod expansion;
mod economics;
mod state;
pub use economics::{DailyAccount, Decision, Estimate, LocalTerms, MarketPrices};
pub use state::{FacilityPmState, FacilitySnapshot, OldMethodClose, Retrofit, RetrofitResources};

#[cfg(test)]
mod tests;

const DATA: &str = include_str!("../../../../data/alpha/tech_pm_1900_1925.json");
const MARKET: &str = include_str!("../../../../data/alpha/commodity_market_1900.json");
const TECH: &str = include_str!("../../../../data/world_map/historical/tech_tree_1900.json");
const JOBS: &str = include_str!("../../../../data/characters/character_generation.json");

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Labor {
    pub occupation_id: String,
    pub skill_id: Option<String>,
    pub workers: u32,
}

/// Bags are woven and used on site. Only the contents are sold.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Packaging {
    pub sacks: u32,
    pub jute_grams_per_sack: u32,
    pub cement_kg_per_sack: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProductionMethod {
    pub id: String,
    /// Existing workforce recipe and compatibility group.
    pub recipe: String,
    pub name_zh: String,
    pub requires: Vec<String>,
    #[serde(skip)]
    bridge_requires: BTreeSet<String>,
    #[serde(skip)]
    pub available_from: u16,
    pub inputs_milli: BTreeMap<String, u32>,
    pub labor: Vec<Labor>,
    pub primary_output: String,
    /// Exact saleable quantities. All entries except primary_output are co-products.
    pub outputs_milli: BTreeMap<String, u32>,
    pub losses_milli: BTreeMap<String, u32>,
    pub packaging: Option<Packaging>,
    pub source_kg: BTreeMap<String, u32>,
    pub residue_kg: u32,
    pub hours_per_worker: u8,
    pub batches_per_day: u16,
    pub retrofit_centimes: u32,
    pub retrofit_days: u16,
    pub equipment_zh: String,
    pub equipment_milli: BTreeMap<String, u32>,
}

/// Physical totals for a paid shift. Job categories are mutually exclusive.
pub struct ProductionShift<'a> {
    pub method: &'a ProductionMethod,
    pub batches: i64,
    pub(crate) scale: u32,
}

impl<'a> ProductionShift<'a> {
    pub fn jobs(&self) -> impl Iterator<Item = (&'a Labor, i64)> {
        let batches = self.batches;
        self.method
            .labor
            .iter()
            .map(move |job| (job, i64::from(job.workers) * batches))
    }

    pub fn losses_milli(&self) -> impl Iterator<Item = (&'a str, i64)> {
        let batches = self.batches;
        self.method
            .losses_milli
            .iter()
            .map(move |(id, qty)| (id.as_str(), i64::from(*qty) * batches))
    }

    pub fn residue_grams(&self) -> i64 {
        i64::from(self.method.residue_kg) * 1000 * self.batches / i64::from(self.scale)
    }
}

impl ProductionMethod {
    pub fn unlocked(&self, clock: GameClock, knows: impl Fn(&str) -> bool) -> bool {
        clock.current_date().year >= i64::from(self.available_from)
            && self.required_technologies().all(&knows)
    }

    pub(crate) fn required_technologies(&self) -> impl Iterator<Item = &str> {
        self.requires.iter().filter(|id| !self.bridge_requires.contains(*id))
            .chain(&self.bridge_requires).map(String::as_str)
    }

    pub fn crew(&self) -> i64 {
        self.labor.iter().map(|job| i64::from(job.workers)).sum()
    }

    pub fn daily_hours(&self) -> i64 {
        self.crew() * i64::from(self.hours_per_worker) * i64::from(self.batches_per_day)
    }
}

#[derive(Deserialize)]
struct Commodity {
    commodity_id: String,
    unit_mass_kg: u32,
    base_price_centimes: i64,
}

pub struct ProductionMethodCatalog {
    methods: BTreeMap<String, ProductionMethod>,
}

impl ProductionMethodCatalog {
    pub fn load() -> io::Result<Self> {
        Self::parse(DATA)
    }

    fn parse(data: &str) -> io::Result<Self> {
        Self::parse_with_bridge(data, crate::tech_v2::catalog_audit::BRIDGE)
    }

    fn parse_with_bridge(data: &str, bridge: &str) -> io::Result<Self> {
        let mut promoted = crate::tech_v2::catalog_audit::formal_pm_requirements(bridge)
            .map_err(invalid)?;
        #[derive(Deserialize)]
        struct Market {
            commodities: Vec<Commodity>,
        }
        #[derive(Deserialize)]
        struct Tech {
            available_from: u16,
        }
        #[derive(Deserialize)]
        struct Tree {
            technologies: BTreeMap<String, Tech>,
        }
        #[derive(Deserialize)]
        struct Occupation {
            id: String,
            skill_bases: BTreeMap<String, u32>,
        }
        #[derive(Deserialize)]
        struct Jobs {
            occupations: Vec<Occupation>,
            skill_keys: BTreeSet<String>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct File {
            #[serde(rename = "basis")]
            _basis: String,
            methods: Vec<ProductionMethod>,
        }

        let market: Market = serde_json::from_str(MARKET)?;
        let goods: BTreeMap<_, _> = market
            .commodities
            .iter()
            .map(|g| (g.commodity_id.as_str(), g))
            .collect();
        let tree: Tree = serde_json::from_str(TECH)?;
        let jobs: Jobs = serde_json::from_str(JOBS)?;
        let mut file: File = serde_json::from_str(data)?;
        // A commissioned arsenal line uses the already audited machinery bill,
        // including its staffing, plant, fuel, loss, cash and conversion time.
        // The dedicated order distinguishes its batches from ordinary machine-shop output.
        if let Some(mut field) = file.methods.iter().find(|m| m.id == "machine_works.ground").cloned() {
            field.id = "arms_factory.field_sets".into();
            field.recipe = "arms_factory".into();
            field.name_zh = "速射野炮军械订造".into();
            file.methods.push(field);
        }
        expansion::append(&mut file.methods)?;
        // A derivative retains the whole adoption gate of its basis, including
        // bridge knowledge which is not present in the original JSON bill.
        for t in expansion::TRIALS {
            if !matches!(t.subject, "continuous_rolling" | "synthetic_fibres" | "automatic_regulators") { continue; }
            let origin=if t.subject=="automatic_regulators" {"steelworks.inspected"} else {t.base};
            if let Some(gate) = promoted.get(origin) {
                let row = file.methods.iter_mut().find(|m| m.id == t.method)
                    .ok_or_else(|| invalid("missing derived production bill"))?;
                row.bridge_requires = gate.required_knowledge.clone();
            }
        }
        let mut methods = BTreeMap::new();
        let extra = industrial::definitions()?;
        for mut m in file.methods.into_iter().chain(extra.methods.iter().cloned()) {
            if extra.bridges(&m.id) || m.equipment_milli.len() > 1 {
                for id in &m.requires {
                    if expansion::trial(id).is_some_and(|t| t.method == m.id) { continue; }
                    crate::tech_v2::catalog_audit::verified_trial_result(id)
                        .map_err(|_| invalid(format!("production method lacks registered technology: {id}")))?;
                }
            }
            let bad = || invalid(format!("invalid production method: {}", m.id));
            if m.id.is_empty()
                || methods.contains_key(&m.id)
                || m.requires.is_empty()
                || m.name_zh.is_empty()
                || m.equipment_zh.is_empty()
                || !m.outputs_milli.contains_key(&m.primary_output)
                || m.labor.len() < 2
                || !(1..=24).contains(&m.hours_per_worker)
                || m.batches_per_day == 0
                || m.retrofit_centimes == 0
                || m.retrofit_days == 0
                || !m.equipment_milli.contains_key("machinery")
                || m.equipment_milli.iter().any(|(id, &q)| {
                    !matches!(id.as_str(), "machinery" | "steel" | "copper" | "lumber" | "cement" | "limestone")
                        || !goods.contains_key(id.as_str()) || !(1..=u32::MAX / 1000).contains(&q)
                })
                || crate::formal_population::workforce::production_recipe(&m.recipe).is_none()
            {
                return Err(bad());
            }
            let mut posts = BTreeSet::new();
            for post in &m.labor {
                let job = jobs
                    .occupations
                    .iter()
                    .find(|j| j.id == post.occupation_id)
                    .ok_or_else(bad)?;
                if post.workers == 0
                    || !posts.insert((&post.occupation_id, &post.skill_id))
                    || post.skill_id.as_ref().is_some_and(|s| {
                        !jobs.skill_keys.contains(s) || !job.skill_bases.contains_key(s)
                    })
                {
                    return Err(bad());
                }
            }
            if let Some(bag) = &m.packaging {
                if bag.sacks == 0
                    || m.recipe != "cement_works"
                    || u64::from(bag.sacks) * u64::from(bag.jute_grams_per_sack)
                        != u64::from(*m.inputs_milli.get("jute").ok_or_else(bad)?) * 1000
                    || u64::from(bag.sacks) * u64::from(bag.cement_kg_per_sack)
                        != u64::from(*m.outputs_milli.get("cement").ok_or_else(bad)?)
                {
                    return Err(bad());
                }
            }
            if let Some(gate) = promoted.remove(&m.id) {
                if m.recipe == m.id || !gate.bound_blueprints.iter().all(|id| m.requires.contains(id)) {
                    return Err(bad());
                }
                m.bridge_requires = gate.required_knowledge;
            }
            let mut available_from = 0;
            for key in m.required_technologies() {
                if let Some(t) = expansion::trial(key) {
                    if t.method != m.id && !(m.id=="steelworks.regulated" && t.method=="steelworks.continuous") { return Err(bad()); }
                    available_from = available_from.max(t.year);
                    continue;
                }
                let tech = tree
                    .technologies
                    .get(key)
                    .ok_or_else(|| invalid(format!("unknown technology: {key}")))?;
                available_from = available_from.max(tech.available_from);
            }
            m.available_from = available_from;
            let mass = |rows: &BTreeMap<String, u32>| -> io::Result<i128> {
                let mut grams = 0;
                for (id, &qty) in rows {
                    let good = goods
                        .get(id.as_str())
                        .ok_or_else(|| invalid(format!("unknown commodity: {id}")))?;
                    if qty == 0 || good.base_price_centimes <= 0 {
                        return Err(bad());
                    }
                    grams += i128::from(good.unit_mass_kg) * i128::from(qty);
                }
                Ok(grams)
            };
            let expected_source = match m.recipe.as_str() {
                "coal_mine" | "iron_mine" | "copper_mine" => Some("deposit"),
                "farm_wheat" | "farm_maize" | "cotton_plantation" => Some("field"),
                "oil_well" => Some("deposit"),
                "timber_camp" => Some("forest"),
                "farm_livestock" => Some("pasture"),
                _ if matches!(m.id.as_str(), "chemical_works.haber" | "chemical_works.phosphate_acidulation") => Some("air_water"),
                _ => None,
            };
            if m.source_kg.keys().map(String::as_str).ne(expected_source)
                || m.source_kg.values().any(|&kg| kg == 0)
                || mass(&m.inputs_milli)?
                    + m.source_kg
                        .values()
                        .map(|&kg| i128::from(kg) * 1000)
                        .sum::<i128>()
                    != mass(&m.outputs_milli)?
                        + mass(&m.losses_milli)?
                        + i128::from(m.residue_kg) * 1000
            {
                return Err(bad());
            }
            let value = |rows: &BTreeMap<String, u32>| {
                rows.iter()
                    .map(|(id, &q)| {
                        i128::from(goods[id.as_str()].base_price_centimes) * i128::from(q)
                    })
                    .sum::<i128>()
            };
            if value(&m.outputs_milli) <= value(&m.inputs_milli) {
                return Err(bad());
            }
            methods.insert(m.id.clone(), m);
        }
        if !promoted.is_empty() || methods.is_empty()
            || methods.values().any(|m| {
                !methods
                    .get(&m.recipe)
                    .is_some_and(|base| base.id == base.recipe)
            })
        {
            return Err(invalid("missing legacy production method"));
        }
        extra.validate(&methods)?;
        Ok(Self { methods })
    }

    pub fn method(&self, id: &str) -> io::Result<&ProductionMethod> {
        self.methods
            .get(id)
            .ok_or_else(|| invalid(format!("unknown production method: {id}")))
    }

    pub fn methods(&self) -> impl Iterator<Item = &ProductionMethod> {
        self.methods.values()
    }
}

/// The embedded, validated catalogue is shared by opening, settlement and restore.
pub fn catalog() -> &'static ProductionMethodCatalog {
    static DATA: std::sync::OnceLock<ProductionMethodCatalog> = std::sync::OnceLock::new();
    DATA.get_or_init(|| ProductionMethodCatalog::load().expect("embedded production methods"))
}

impl ProductionMethod {
    /// Workshop bays run hundredth batches. Never round a purchase down or a sale up.
    pub(crate) fn batch(&self, scale: u32) -> Self {
        let mut row = self.clone();
        if scale != 1 {
            for n in row.inputs_milli.values_mut() {
                *n = n.div_ceil(scale);
            }
            for n in row.outputs_milli.values_mut() {
                *n /= scale;
            }
            for n in row.losses_milli.values_mut() {
                *n = n.div_ceil(scale);
            }
            for job in &mut row.labor {
                job.workers = job.workers.div_ceil(scale);
            }
        }
        row
    }

    /// Only a newly introduced combustible needs a prepaid starting shift.
    pub(crate) fn starting_fuel(&self, old: &Self) -> BTreeMap<String, i64> {
        self.inputs_milli.iter().filter(|(id, _)| {
            matches!(id.as_str(), "coal" | "coke" | "kerosene" | "crude_petroleum")
                && !old.inputs_milli.contains_key(*id)
        }).map(|(id, qty)| (id.clone(), i64::from(*qty) * i64::from(self.batches_per_day))).collect()
    }

    fn capital(&self, lines: u32, scale: u32) -> (u32, u32) {
        (
            (self.retrofit_centimes * lines).div_ceil(scale),
            (self.equipment_milli["machinery"] * lines).div_ceil(scale),
        )
    }
}

impl ProductionMethodCatalog {
    // Quote the whole site, including the lost shifts on every installed line.
    pub(crate) fn site_options(&self, recipe: &str, lines: u32, scale: u32) -> Self {
        let methods = self
            .methods()
            .filter(|m| m.recipe == recipe)
            .map(|m| {
                let mut row = m.batch(scale);
                row.batches_per_day *= lines as u16;
                row.retrofit_centimes = m.capital(lines, scale).0;
                for quantity in row.equipment_milli.values_mut() {
                    *quantity = (*quantity * lines).div_ceil(scale);
                }
                (row.id.clone(), row)
            })
            .collect();
        Self { methods }
    }
}
