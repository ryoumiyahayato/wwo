use super::{HistoricalOpening, Population};
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

const DIMENSIONS: &[&str] = &[
    "occupation", "class", "legal_estate", "language", "culture", "religion", "literacy",
    "residence", "marital_status", "household", "housing", "property_declaration",
];

#[derive(Default)]
pub(super) struct OpeningSocial {
    pub(super) regions: BTreeMap<String, OpeningSocialRegion>,
    pub(super) aggregate_members: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    regions: Vec<OpeningSocialRegion>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpeningSocialRegion {
    unit_id: String,
    opening_total: u64,
    marginal_distributions: BTreeMap<String, OpeningSocialDistribution>,
}

/// One opening allocation. Categories are exclusive within this distribution.
/// Separate distributions do not identify which residents share attributes.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningSocialDistribution {
    pub classification_id: String,
    pub source_ids: Vec<String>,
    pub observed_date: String,
    pub observed_unit_id: String,
    pub observed_scope: String,
    pub locator: String,
    pub observed_total: u64,
    pub observed_unknown: u64,
    pub method: String,
    pub definition: String,
    pub counts: BTreeMap<String, u64>,
    pub unknown: u64,
}

impl OpeningSocial {
    pub(super) fn rebase(&mut self, estimates: &BTreeMap<String, super::OpeningPopulationEstimate>) -> io::Result<()> {
        for (id, region) in &mut self.regions {
            let total = estimates.get(id).ok_or_else(|| invalid("missing social allocation"))?.population_value;
            if total == region.opening_total { continue; }
            for row in region.marginal_distributions.values_mut() {
                let mut weights: Vec<_> = row.counts.values().copied().collect();
                weights.push(row.unknown);
                let mut counts = super::opening::apportion(total, &weights);
                row.unknown = counts.pop().unwrap();
                for (count, n) in row.counts.values_mut().zip(counts) {
                    *count = n;
                }
                row.method.push_str(" (weighted to opening population)");
            }
            region.opening_total = total;
        }
        Ok(())
    }

    pub(super) fn load(opening: &HistoricalOpening, bytes: &[u8]) -> io::Result<Self> {
        let manifest: Manifest = serde_json::from_slice(bytes)?;
        if manifest.version != 1 {
            return Err(invalid("unsupported historical social allocations"));
        }
        let mut regions = BTreeMap::new();
        for region in manifest.regions {
            let unit = &region.unit_id;
            let total = opening.estimate(unit).map(|row| row.population_value);
            if total != Some(region.opening_total)
                || opening.partitions.values().any(|part| part.parent == *unit)
                || region.marginal_distributions.is_empty()
            {
                return Err(invalid(format!("invalid historical social resident pool {unit}")));
            }
            for (dimension, row) in &region.marginal_distributions {
                let count = row.counts.values().try_fold(row.unknown, |sum, &count| sum.checked_add(count));
                if !DIMENSIONS.contains(&dimension.as_str())
                    || count != total
                    || row.unknown == region.opening_total
                    || row.counts.keys().any(|name| name.trim().is_empty())
                    || row.observed_total == 0
                    || row.observed_unknown > row.observed_total
                    || row.source_ids.is_empty()
                    || row.source_ids.iter().any(|id| id.trim().is_empty())
                    || [&row.classification_id, &row.observed_date, &row.observed_unit_id,
                        &row.observed_scope, &row.locator, &row.method, &row.definition].iter().any(|value| value.trim().is_empty())
                {
                    return Err(invalid(format!("invalid historical social distribution {dimension} for {unit}")));
                }
            }
            if regions.insert(unit.clone(), region).is_some() {
                return Err(invalid("repeated historical social resident pool"));
            }
        }
        let mut aggregate_members = BTreeSet::new();
        for (id, region) in &regions {
            let Some(scope) = opening.statistical_aggregates.get(id) else { continue };
            for member in &scope.members {
                if regions.get(member).is_some_and(|leaf| {
                    leaf.marginal_distributions.keys().any(|key| region.marginal_distributions.contains_key(key))
                }) {
                    return Err(invalid(format!("overlapping historical social distributions for {member}")));
                }
                aggregate_members.insert(member.clone());
            }
        }
        Ok(Self { regions, aggregate_members })
    }
}

#[derive(Default, Serialize)]
pub struct SocialDimension<'a> {
    pub assigned_residents: u64,
    pub unknown_residents: u64,
    pub by_classification: BTreeMap<&'a str, BTreeMap<&'a str, u64>>,
    pub source_ids: BTreeSet<&'a str>,
    pub direct_opening_distribution: Option<&'a OpeningSocialDistribution>,
    pub modelled_residents: u64,
}

#[derive(Serialize)]
pub struct SocialDistribution<'a> {
    pub population_total: u64,
    pub dimensions: BTreeMap<&'a str, SocialDimension<'a>>,
    pub residents_with_any_attribute_minimum: u64,
    pub residents_with_any_attribute_maximum: u64,
    /// Departures and deaths have no category information. Counts retain only
    /// the lower bound from opening assignments, and new residents are unknown.
    pub affected_resident_pools: u64,
}

impl Population {
    /// Independent population attributes for an account or the whole world.
    pub fn social_distribution(&self, unit: Option<&str>) -> Option<SocialDistribution<'_>> {
        let population_total = match unit {
            Some(unit) => self.population_total(unit)?,
            None => self.global_total(),
        };
        let has_property_dimension = self.opening_version().is_some_and(|version| version >= 24);
        let mut dimensions: BTreeMap<_, SocialDimension<'_>> = DIMENSIONS.iter()
            .copied()
            .filter(|&key| key != "property_declaration" || has_property_dimension)
            .map(|key| (key, SocialDimension { unknown_residents: population_total, ..SocialDimension::default() }))
            .collect();
        let mut coverage = BTreeMap::<&str, (u64, u64, u64)>::new();
        let use_scenarios = self.opening_version().is_some_and(|version| version >= 44);
        let mut observed = BTreeSet::new();
        let mut affected_resident_pools = BTreeSet::new();
        for (opening, id, region) in self.opening.iter().flat_map(|opening| {
            opening.social.regions.iter().map(move |(id, region)| (opening, id, region))
        }) {
            if unit.is_some_and(|unit| !self.pool_in_scope(id, unit)) {
                continue;
            }
            let scope = opening.statistical_aggregates.get(id);
            let members = scope.map(|scope| scope.members.as_slice()).unwrap_or(std::slice::from_ref(id));
            let mut current = 0;
            let mut outflow = 0u64;
            for member in members {
                let departing = self.history.social_outflow.get(member).copied().unwrap_or(0);
                let residents = self.pools[member];
                if departing != 0 || residents != opening.estimate(member).expect("validated pool").population_value {
                    affected_resident_pools.insert(member);
                }
                current += residents;
                outflow = outflow.saturating_add(departing);
            }
            let mut pool_minimum = 0;
            let mut pool_maximum = 0;
            for (key, distribution) in &region.marginal_distributions {
                if use_scenarios {
                    observed.extend(members.iter().map(|member| (member.as_str(), key.as_str())));
                }
                let dimension = dimensions.get_mut(key.as_str()).expect("validated population dimension");
                dimension.source_ids.extend(distribution.source_ids.iter().map(String::as_str));
                if unit == Some(id) {
                    dimension.direct_opening_distribution = Some(distribution);
                }
                let classes = dimension.by_classification.entry(&distribution.classification_id).or_default();
                let mut assigned = 0;
                for (category, &opening_members) in &distribution.counts {
                    let retained = opening_members.saturating_sub(outflow);
                    if retained > 0 {
                        *classes.entry(category).or_default() += retained;
                        assigned += retained;
                    }
                }
                dimension.assigned_residents += assigned;
                dimension.unknown_residents -= assigned;
                pool_minimum = pool_minimum.max(assigned);
                pool_maximum += region.opening_total - distribution.unknown;
            }
            let coverage_id = opening.partitions.get(id).and_then(|part| part.statistical_parent.as_deref())
                .unwrap_or(id);
            let (leaf_minimum, aggregate_minimum, scope_maximum) = coverage.entry(coverage_id).or_default();
            if scope.is_some() {
                *aggregate_minimum = pool_minimum;
            } else {
                *leaf_minimum += pool_minimum;
            }
            *scope_maximum += pool_maximum.min(current);
        }
        let (minimum, maximum) = coverage.into_iter().fold((0, 0), |(minimum, maximum), (id, bounds)| {
            let (leaf_minimum, aggregate_minimum, scope_maximum) = bounds;
            (minimum + leaf_minimum.max(aggregate_minimum),
             maximum + scope_maximum.min(self.population_total(id).expect("validated scope")))
        });
        let mut modelled_any = 0;
        if use_scenarios {
            for (pool, &count) in &self.pools {
                if count == 0 || unit.is_some_and(|scope| !self.pool_in_scope(pool, scope)) {
                    continue;
                }
                let (region, urban) = self.household_profile(pool);
                let root = self.parent_unit(pool).unwrap_or(pool);
                let [primary, extraction, manufacturing, transport, services] = region.sectors(urban);
                let occupations = [
                    ("Agriculture", primary * 43), ("Mining class", extraction * 43),
                    ("Manufacturing and mechanical class", manufacturing * 43),
                    ("Transport", transport * 43), ("Tertiary sector (commerce and services)", services * 43),
                ];
                let classes = household_classes(urban);
                let (language, culture, religion) = cultural_scenario(root, pool);
                let mut most = 0;
                for (key, rows, evidence) in [
                    ("class", classes.as_slice(), "opening_household_class_scenario_v44"),
                    ("occupation", occupations.as_slice(), "opening_industry_participation_scenario_v44"),
                    ("language", language, "historical_language_dominant_lower_scenario_v44"),
                    ("culture", culture, "historical_cultural_affiliation_scenario_v44"),
                    ("religion", religion, "historical_religious_affiliation_scenario_v44"),
                ] {
                    if rows.is_empty() || observed.contains(&(pool.as_str(), key)) {
                        continue;
                    }
                    let dimension = dimensions.get_mut(key).expect("scenario dimension");
                    let bucket = dimension.by_classification.entry(evidence).or_default();
                    let mut basis_points = 0;
                    let mut assigned = 0;
                    for &(category, points) in rows {
                        basis_points += points;
                        let amount = if key == "class" && self.history.classes.contains_key(pool) {
                            let i = classes.iter().position(|&(name,_)| name == category).unwrap();
                            self.market_classes(pool, count)[i]
                        } else { count * basis_points / 10_000 - assigned };
                        assigned += amount;
                        if amount != 0 { *bucket.entry(category).or_default() += amount; }
                    }
                    dimension.assigned_residents += assigned;
                    dimension.modelled_residents += assigned;
                    dimension.unknown_residents -= assigned;
                    most = most.max(assigned);
                }
                modelled_any += most;
            }
        }
        Some(SocialDistribution {
            population_total, dimensions, residents_with_any_attribute_minimum: minimum.max(modelled_any),
            residents_with_any_attribute_maximum: population_total.min(maximum + modelled_any),
            affected_resident_pools: affected_resident_pools.len() as u64,
        })
    }
}

fn household_classes(urban: bool) -> [(&'static str, u64); 4] {
    if urban {
                    [("Manual and service households", 6200), ("Smallholder and self-employed households", 1500),
                        ("Salaried and professional households", 1900), ("Proprietor and rentier households", 400)]
                } else {
                    [("Manual and service households", 3800), ("Smallholder and self-employed households", 5050),
                        ("Salaried and professional households", 1000), ("Proprietor and rentier households", 150)]
                }
}

impl Population {
    /// Reweight the last settled occupations after births, deaths or migration.
    /// Cumulative rounding keeps every person in exactly one class.
    pub(crate) fn set_market_classes(&mut self, pool: &str, counts: [u64; 5]) {
        assert_eq!(Some(counts.iter().sum::<u64>()), self.resident_pool(pool));
        self.history.classes.insert(pool.to_owned(), counts);
    }

    /// Class membership used for household accounts. Preserve unidentified households in their own pool.
    pub(crate) fn market_classes(&self, pool: &str, residents: u64) -> [u64; 5] {
        let (_, urban) = self.household_profile(pool);
        if let Some(weights) = self.history.classes.get(pool) {
            let total = u128::from(weights.iter().sum::<u64>());
            let mut prefix = 0_u128;
            let mut assigned = 0;
            return weights.map(|n| {
                prefix += u128::from(n);
                let next = (prefix * u128::from(residents) / total) as u64;
                let count = next - assigned;
                assigned = next;
                count
            });
        }
        let mut counts = [0; 5];
        let observed = self.opening.as_ref().and_then(|o| o.social.regions.get(pool))
            .and_then(|r| r.marginal_distributions.get("class"));
        if let Some(row) = observed {
            let departures = self.history.social_outflow.get(pool).copied().unwrap_or(0);
            for (label, &count) in &row.counts {
                let class = match label.as_str() {
                    "Other industrial workers and service staff" | "Trained workers and apprentices"
                    | "Other auxiliary personnel" | "foremen_workers_laborers" => Some(0),
                    "Participating family workers" | "home_textile_artisans" => Some(1),
                    "Technical, supervisory and commercial staff" | "Salaried employees"
                    | "clerks_shop_assistants_commercial_travelers" => Some(2),
                    "Hacendados" => Some(3),
                    other => household_classes(urban).iter().position(|(name,_)| *name == other),
                };
                if let Some(c) = class { counts[c] += count.saturating_sub(departures); }
            }
        }
        // A census position is evidence for the worker counted. Use the existing
        // rural/urban household scenario for residents with no identified position.
        let remaining = residents.saturating_sub(counts.iter().sum());
        let mut total_bp = 0;
        let mut assigned = 0;
        for (i, (_, bp)) in household_classes(urban).into_iter().enumerate() {
            total_bp += bp;
            let total = remaining * total_bp / 10_000;
            counts[i] += total - assigned;
            assigned = total;
        }
        counts[4] = residents.saturating_sub(counts.iter().sum());
        counts
    }
}

impl Population {
    // Use the same observed labels and lower-bound scenarios as the social
    // report without constructing a world-wide inspection per daily basket.
    pub(super) fn habit_weights(&self, pool: &str, residents: u64) -> [f64; 5] {
        let root = self.parent_unit(pool).unwrap_or(pool);
        let (_, culture, faith) = cultural_scenario(root, pool);
        let mut factors = [1.; 5];
        for (key, scenario) in [("culture", culture), ("religion", faith)] {
            let mut premium = [0.; 5];
            let mut add = |name: &str, share: f64| {
                for (v, w) in premium.iter_mut().zip(habit(name)) { *v += share * (w - 1.); }
            };
            if let Some(row) = self.opening.as_ref().and_then(|o| o.social.regions.get(pool))
                .and_then(|r| r.marginal_distributions.get(key)) {
                let left = self.history.social_outflow.get(pool).copied().unwrap_or(0);
                for (label, count) in &row.counts {
                    add(label, count.saturating_sub(left) as f64 / residents.max(1) as f64);
                }
            } else {
                for &(label, bp) in scenario { add(label, bp as f64 / 10000.); }
            }
            for (f,p) in factors.iter_mut().zip(premium) { *f *= 1. + p; }
        }
        factors
    }
}

// Tea, coffee, spirits, meat and sugar. Scenario sensitivities, with partial
// observance. Unknown affiliations keep the regional basket.
fn habit(label: &str) -> [f64; 5] {
    match label {
        "Han Chinese regional cultures" | "Japanese" | "Korean" => [1.35, 0.7, 1., 1., 0.9],
        "Italian regional cultures" => [0.8, 1.35, 1.1, 1., 1.1],
        "Muslim" | "Islam" | "Moslem" | "Mohammedan" => [1.2, 1.1, 0.15, 0.9, 1.15],
        "Hindu" | "Hinduism" => [1.1, 1., 0.8, 0.5, 1.1],
        _ => [1.; 5],
    }
}

type Scenario = &'static [(&'static str, u64)];

/// Cautious dominant-affiliation scenarios. Unresolved shares remain unassigned.
/// Language, religious affiliation and cultural affiliation are independent.
fn cultural_scenario(root: &str, pool: &str) -> (Scenario, Scenario, Scenario) {
    match root {
        "empire_of_japan" if !pool.contains("okinawa") && !pool.contains("hokkaido") => (
            &[("Japanese", 9000)], &[("Japanese", 8500)], &[]),
        "korean_empire" => (&[("Korean", 8800)], &[("Korean", 8500)], &[]),
        "country_fra" => (&[("French", 6800)], &[], &[("Roman Catholic", 6800)]),
        "kingdom_of_italy" => (&[], &[("Italian regional cultures", 7200)], &[("Roman Catholic", 8500)]),
        "kingdom_of_spain" => (&[], &[], &[("Roman Catholic", 8500)]),
        "kingdom_of_portugal" => (&[("Portuguese", 8200)], &[], &[("Roman Catholic", 8500)]),
        "khedivate_of_egypt" => (&[("Arabic", 7600)], &[], &[("Muslim", 7300)]),
        "cshapes_gw_840" => (&[], &[], &[("Roman Catholic", 6900)]),
        "brazil_1900" => (&[("Portuguese", 6800)], &[], &[("Roman Catholic", 6800)]),
        "mexican_republic" => (&[], &[], &[("Roman Catholic", 8000)]),
        "qing_empire" if ["sichuan", "henan", "shandong", "zhili", "shanxi", "shaanxi"]
            .iter().any(|part| pool.contains(part)) => (
                &[("Mandarin varieties", 6500)], &[("Han Chinese regional cultures", 6200)], &[]),
        "qing_empire" if pool.contains("hunan") => (&[("Xiang varieties", 3500)], &[], &[]),
        "qing_empire" if pool.contains("jiangxi") => (&[("Gan varieties", 3500)], &[], &[]),
        "qing_empire" if pool.contains("fujian") => (&[("Min varieties", 4500)], &[], &[]),
        _ => (&[], &[], &[]),
    }
}

impl Population {
    // Only the pool's own marginal can describe its residents. Do not attach
    // broad census aggregates to every leaf or identify unknown migrants.
    pub(crate) fn ethos_social_shares(&self, pool: &str) -> [Option<super::ethos::Bp>; 2] {
        use super::ethos::Bp;
        let mut shares = [self.household_profile(pool).1.then_some(Bp::FULL), None];
        let Some(opening) = &self.opening else { return shares; };
        if opening.statistical_aggregates.contains_key(pool) { return shares; }
        let Some(region) = opening.social.regions.get(pool) else { return shares; };
        let residents = self.resident_pool(pool).unwrap_or(0);
        let departures = self.history.social_outflow.get(pool).copied().unwrap_or(0);
        for (i, key) in ["residence", "literacy"].into_iter().enumerate() {
            let Some(dimension) = region.marginal_distributions.get(key) else { continue; };
            let mut known = 0_u64;
            let mut positive = 0_u64;
            for (label, &count) in &dimension.counts {
                let yes = if i == 0 {
                    match label.as_str() {
                        "Urban" | "Census cities" => Some(true),
                        "Rural" | "Outside census cities" => Some(false),
                        _ => None,
                    }
                } else {
                    literacy_category(label)
                };
                let Some(yes) = yes else { continue; };
                let retained = count.saturating_sub(departures);
                known += retained;
                if yes { positive += retained; }
            }
            // Unclassified residents contribute neutrally, rather than making
            // a handful of known adults determine the remainder of the town.
            if known > 0 && known <= residents {
                shares[i] = Bp::share(positive + (residents - known) / 2, residents);
            }
        }
        shares
    }
}

pub(super) fn literacy_category(label: &str) -> Option<bool> {
    match label {
        "Able to read" | "able_to_read" | "Can read and write" | "Literate" |
        "Read" | "Read and write" | "Read only" | "Sabem ler e escrever" |
        "Saben leer y escribir" => Some(true),
        "Illiterate" | "Can neither read nor write" | "unable_to_read" |
        "Neither read nor write, 12 and older" | "Não sabem ler nem escrever" |
        "No saben leer ni escribir" => Some(false),
        _ => None,
    }
}
