//! Standalone production methods. No production, order or clock hooks.
use crate::{formal_clock::GameClock, formal_save::invalid};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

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

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Labor {
    pub occupation_id: String,
    pub skill_id: Option<String>,
    pub workers: u32,
}

/// Bags are woven and used on site. Only the contents are sold.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Packaging {
    pub sacks: u32,
    pub jute_grams_per_sack: u32,
    pub cement_kg_per_sack: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductionMethod {
    pub id: String,
    /// Existing workforce recipe and compatibility group.
    pub recipe: String,
    pub name_zh: String,
    pub requires: Vec<String>,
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

impl ProductionMethod {
    pub fn unlocked(&self, clock: GameClock, knows: impl Fn(&str) -> bool) -> bool {
        clock.current_date().year >= i64::from(self.available_from)
            && self.requires.iter().all(|id| knows(id))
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
        let file: File = serde_json::from_str(data)?;
        let mut methods = BTreeMap::new();
        for mut m in file.methods {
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
                || m.equipment_milli
                    .keys()
                    .map(String::as_str)
                    .ne(["machinery"])
                || m.equipment_milli["machinery"] == 0
                || !goods.contains_key("machinery")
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
            for key in &m.requires {
                let tech = tree
                    .technologies
                    .get(key)
                    .ok_or_else(|| invalid(format!("unknown technology: {key}")))?;
                m.available_from = m.available_from.max(tech.available_from);
            }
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
                "farm_wheat" => Some("field"),
                "farm_livestock" => Some("pasture"),
                _ if m.id == "chemical_works.haber" => Some("air_water"),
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
        if methods.is_empty()
            || methods.values().any(|m| {
                !methods
                    .get(&m.recipe)
                    .is_some_and(|base| base.id == base.recipe)
            })
        {
            return Err(invalid("missing legacy production method"));
        }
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
