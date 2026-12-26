//! Standard Chinese population marginals. The immutable census and migration
//! books keep their original labels: a projected marginal is not a personal identity.
mod atlas;
use super::{cultural_scenario, household_classes, HistoricalOpening, Population, SocialDimension};
use super::super::opening::apportion;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

type Counts = BTreeMap<String, u64>;
type Bucket<'a> = BTreeMap<&'a str, u64>;
type Dict = BTreeMap<&'static str, BTreeMap<&'static str, &'static str>>;

fn dictionary() -> &'static Dict {
    static DICT: OnceLock<Dict> = OnceLock::new();
    DICT.get_or_init(|| serde_json::from_str(include_str!("identity_labels_zh.json")).expect("population label dictionary"))
}

pub(in crate::formal_population) fn label<'a>(axis: &str, raw: &'a str) -> &'a str {
    dictionary().get(axis).and_then(|d| d.get(raw)).copied().unwrap_or(raw)
}

pub(in crate::formal_population) fn occupation_aliases(zh: &str) -> impl Iterator<Item = &'static str> + '_ {
    dictionary()["occupation"].iter().filter_map(move |(&raw, &value)| (value == zh).then_some(raw))
}

#[derive(Deserialize)]
struct Area<'a> {
    #[serde(borrow)]
    polities: Vec<&'a str>,
    culture: &'a str,
    language: &'a str,
    religion: &'a str,
}

fn area(root: &str, axis: &str) -> Option<&'static str> {
    static AREAS: OnceLock<BTreeMap<&str, [&str; 3]>> = OnceLock::new();
    let table = AREAS.get_or_init(|| {
        let groups: Vec<Area<'static>> = serde_json::from_str(include_str!("regional_context_1900.json"))
            .expect("opening cultural regions");
        groups.into_iter().flat_map(|row| {
            let profile = [row.culture, row.language, row.religion];
            row.polities.into_iter().map(move |p| (p, profile))
        }).collect()
    });
    let i = match axis { "culture" => 0, "language" => 1, "religion" => 2, _ => return None };
    Some(table.get(root)?[i])
}

const AXES: [&str; 6] = ["culture", "language", "religion", "class", "occupation", "legal_estate"];

/// A statistical category for a jurisdiction's *unreported* residents, never
/// citizenship, an individual right, or a census observation. Occupation alone
/// does not naturalize the population into the occupying country.
fn opening_estate(pool: &str, root: &str) -> Option<&'static str> {
    use crate::formal_bootstrap::{
        organization_registration::GovernmentStatus,
        regime::{GovernanceClauses, HeadOfState},
    };
    #[derive(Deserialize)]
    struct Geography { units: Vec<Unit> }
    #[derive(Deserialize)]
    struct Unit { id: String, status: GovernmentStatus }
    #[derive(Deserialize)]
    struct Crosswalk { census_roots: BTreeMap<String, BTreeMap<String, Option<String>>> }

    static CLASSES: OnceLock<BTreeMap<String, &'static str>> = OnceLock::new();
    let table = CLASSES.get_or_init(|| {
        let geo: Geography = serde_json::from_slice(include_bytes!(
            "../../../../../data/world_map/historical/political_units_1900.json"
        )).expect("opening polity geography");
        let bindings: Crosswalk = serde_json::from_slice(include_bytes!(
            "../../../../../data/world_map/historical/major_economy_polity_crosswalk_1900.json"
        )).expect("opening population crosswalk");
        let mut groups = BTreeMap::new();
        for unit in geo.units {
            let group = match unit.status {
                GovernmentStatus::Colony | GovernmentStatus::Dependency | GovernmentStatus::Dominion
                    | GovernmentStatus::Condominium => "殖民地属民",
                GovernmentStatus::Protectorate => "保护地属民",
                GovernmentStatus::Occupied => "占领地原属居民",
                GovernmentStatus::Contested => "争议地区居民",
                GovernmentStatus::Sovereign => match GovernanceClauses::opening(&unit.id).head {
                    HeadOfState::Hereditary => "一般臣民",
                    HeadOfState::PeriodicallyElected | HeadOfState::CommitteeNominee => "普通公民",
                },
            };
            groups.insert(unit.id, group);
        }
        // One statistical root can cover multiple separately mapped polities.
        // Classify the root itself only when all member legal contexts agree.
        for (root, members) in bindings.census_roots {
            let mut common = None;
            let mut homogeneous = !members.is_empty();
            for (polity, leaf) in members {
                if let Some(&group) = groups.get(&polity) {
                    if common.is_some_and(|old| old != group) { homogeneous = false; }
                    common = Some(group);
                    if let Some(leaf) = leaf { groups.insert(leaf, group); }
                } else { homogeneous = false; }
            }
            if let Some(group) = common.filter(|_| homogeneous) { groups.entry(root).or_insert(group); }
        }
        groups
    });
    table.get(pool).or_else(|| table.get(root)).copied()
}

struct PoolRow {
    classification: String,
    counts: Counts,
    allocated_from_parent: bool,
}

#[derive(Default)]
pub(super) struct IdentityIndex {
    rows: BTreeMap<String, BTreeMap<String, PoolRow>>,
    polity_counts: BTreeMap<String, BTreeMap<String, Counts>>,
}

impl IdentityIndex {
    fn new(opening: &HistoricalOpening) -> Self {
        let mut index = Self::default();
        for (id, region) in &opening.social.regions {
            let aggregate = opening.statistical_aggregates.get(id);
            let root = opening.partitions.get(id).map(|p| &p.parent)
                .or_else(|| aggregate.map(|a| &a.parent)).unwrap_or(id);
            let members = aggregate.map(|a| a.members.as_slice()).unwrap_or(std::slice::from_ref(id));
            for (axis, source) in &region.marginal_distributions {
                if !AXES.contains(&axis.as_str()) { continue; }
                let totals = index.polity_counts.entry(root.clone()).or_default().entry(axis.clone()).or_default();
                let mut translated = Counts::new();
                for (category, &count) in &source.counts {
                    if count == 0 { continue; }
                    let name = label(axis, category);
                    *totals.entry(name.to_owned()).or_default() += count;
                    *translated.entry(name.to_owned()).or_default() += count;
                }
                // Allocate across children of an aggregate without either dropping
                // rare single-person counts or assigning the parent count to each child.
                let mut space: Vec<_> = members.iter().map(|m| opening.estimates[m].population_value).collect();
                for (name, count) in translated {
                    let allocated = if members.len() == 1 { vec![count] } else { apportion(count, &space) };
                    for ((m, left), n) in members.iter().zip(&mut space).zip(allocated) {
                        *left -= n;
                        if n == 0 { continue; }
                        let row = index.rows.entry(m.clone()).or_default().entry(axis.clone()).or_insert_with(|| PoolRow {
                            classification: source.classification_id.clone(), counts: BTreeMap::new(),
                            allocated_from_parent: aggregate.is_some(),
                        });
                        row.counts.insert(name.clone(), n);
                    }
                }
            }
        }
        index
    }
}

// Residual marginals remain explicitly imputed; they never establish a
// person's allegiance, language or faith. Use the same origin-basis weights
// for both reporting and grouped passenger transfers.
fn origin_weights<'a>(index: &'a IdentityIndex, pool: &str, root: &str, axis: &str) -> Option<(&'static str, Bucket<'a>)> {
    let local = index.rows.get(pool).and_then(|p| p.get(axis)).map(|r| &r.counts);
    let donors = local.filter(|v| v.len() > 1)
        .or_else(|| index.polity_counts.get(root).and_then(|p| p.get(axis)));
    if let Some(counts) = donors.filter(|v| v.len() > 1) {
        Some(("regional_identity_donor", counts.iter().map(|(k,&n)| (k.as_str(),n)).collect()))
    } else {
        area(root, axis).map(|group| ("regional_identity_context", BTreeMap::from([(group, 1)])))
    }
}

fn insert<'a>(dim: &mut SocialDimension<'a>, classification: &'a str, label: &'a str, n: u64, imputed: bool) {
    if n == 0 { return; }
    *dim.by_classification.entry(classification).or_default().entry(label).or_default() += n;
    dim.assigned_residents += n;
    dim.unknown_residents -= n;
    if imputed { dim.modelled_residents += n; }
}

fn distribute<'a>(dim: &mut SocialDimension<'a>, id: &'a str, n: u64, weights: &Bucket<'a>, imputed: bool) -> u64 {
    if n == 0 || weights.is_empty() || !weights.values().any(|&w| w > 0) { return 0; }
    let shares = apportion(n, &weights.values().copied().collect::<Vec<_>>());
    for ((&key, _), count) in weights.iter().zip(shares) { insert(dim, id, key, count, imputed); }
    n
}

impl Population {
    // Freeze only the inferred *aggregate* still unrepresented in the mobile
    // ledger. Otherwise an arrival without a direct census category would be
    // silently re-labelled using the destination's regional donor instead.
    pub(super) fn resolve_mobile_remainders(&mut self, pool: &str) {
        let Some(opening) = self.opening.as_ref().filter(|o| o.version() >= 45) else { return; };
        let n = self.resident_pool(pool).unwrap_or(0);
        let root = self.parent_unit(pool).unwrap_or(pool);
        let root = root.strip_prefix("opening_avatar:").unwrap_or(root);
        let index = opening.social.identity.get_or_init(|| IdentityIndex::new(opening));
        let Some(profile) = self.history.mobile_social.get(pool) else { return; };
        let mut additions = Vec::new();
        for axis in ["culture", "language", "religion"] {
            let classified = profile[axis].values().flat_map(BTreeMap::values).sum::<u64>();
            if classified >= n { continue; }
            if let Some((class, weights)) = origin_weights(index, pool, root, axis) {
                let shares = apportion(n - classified, &weights.values().copied().collect::<Vec<_>>());
                let counts = weights.keys().zip(shares).filter(|(_, v)| *v > 0)
                    .map(|(&name, v)| (name.to_owned(), v)).collect::<Counts>();
                additions.push((axis, class, counts));
            }
        }
        let profile = self.history.mobile_social.get_mut(pool).expect("existing mobile profile");
        for (axis, class, counts) in additions {
            let target = profile.get_mut(axis).expect("mobile axis").entry(class.to_owned()).or_default();
            for (label, amount) in counts { *target.entry(label).or_default() += amount; }
        }
    }

    pub(super) fn canonical_identity<'a>(&'a self, unit: Option<&str>, total: u64, dims: &mut BTreeMap<&'a str, SocialDimension<'a>>) {
        let Some(opening) = self.opening.as_ref() else { return };
        if opening.version() < 45 { return; }
        let index = opening.social.identity.get_or_init(|| IdentityIndex::new(opening));
        for axis in AXES {
            let dim = dims.get_mut(axis).expect("population identity dimension");
            dim.by_classification.clear();
            dim.assigned_residents = 0;
            dim.unknown_residents = total;
            dim.modelled_residents = 0;
        }
        for (pool, residents) in self.resident_pools().filter(|(p,n)| *n > 0 && unit.is_none_or(|u| self.pool_in_scope(p,u))) {
            let root = self.parent_unit(pool).unwrap_or(pool);
            let root = root.strip_prefix("opening_avatar:").unwrap_or(root);
            let (region, urban) = self.household_profile(pool);
            let (langs, cultures, faiths) = cultural_scenario(root, pool);
            for axis in AXES {
                let dim = dims.get_mut(axis).expect("population identity dimension");
                let mut left = residents;
                let live = self.history.mobile_social.get(pool).and_then(|p| p.get(axis));
                if let Some(live) = live {
                    // The saved mobile book owns moved residents, including its
                    // minority categories. Never write this view back into it.
                    for (class, rows) in live {
                        for (raw, &n) in rows {
                            let n = n.min(left);
                            insert(dim, class, label(axis, raw), n, class.contains("_scenario_")
                                || matches!(class.as_str(), "regional_identity_donor" | "regional_identity_context"));
                            left -= n;
                        }
                    }
                } else if let Some(row) = index.rows.get(pool).and_then(|p| p.get(axis)) {
                    let outflow = self.history.social_outflow.get(pool).copied().unwrap_or(0);
                    for (name, &n) in &row.counts {
                        let n = n.saturating_sub(outflow).min(left);
                        insert(dim, &row.classification, name, n, row.allocated_from_parent);
                        left -= n;
                    }
                } else if matches!(axis, "language"|"culture"|"religion") {
                    let profile = match axis { "language" => langs, "culture" => cultures, _ => faiths };
                    let mut cumulative = 0u64;
                    let mut prior = 0;
                    for &(name, points) in profile {
                        cumulative += points;
                        let next = (u128::from(residents) * u128::from(cumulative) / 10_000) as u64;
                        let n = (next - prior).min(left);
                        let classification = match axis { "language" => "historical_language_dominant_lower_scenario_v44",
                            "culture" => "historical_cultural_affiliation_scenario_v44", _ => "historical_religious_affiliation_scenario_v44" };
                        insert(dim, classification, label(axis, name), n, true);
                        left -= n;
                        prior = next;
                    }
                }
                if left == 0 { continue; }
                if axis == "class" {
                    let classes = household_classes(urban);
                    let current = self.history.classes.contains_key(pool).then(|| self.market_classes(pool, residents));
                    let mut weights: Bucket = classes.iter().enumerate().map(|(i,(raw, n))| {
                        (label(axis, raw), current.map_or(*n, |v| v[i]))
                    }).collect();
                    if weights.values().all(|&v| v == 0) {
                        weights = classes.iter().map(|(raw,n)| (label(axis,raw), *n)).collect();
                    }
                    distribute(dim, "opening_household_class_scenario_v44", left, &weights, true);
                } else if axis == "legal_estate" {
                    // Preserve surviving recorded counts first. Apportion only
                    // this pool's residual, so a global query cannot use one
                    // country's estate weights to classify another's residents.
                    let context = opening_estate(pool, root);
                    let weights = index.rows.get(pool).and_then(|rows| rows.get(axis))
                        .map(|row| &row.counts).filter(|v| v.len() > 1)
                        .or_else(|| index.polity_counts.get(root).and_then(|rows| rows.get(axis))
                            .filter(|v| v.len() > 1));
                    if let Some(group) = context.filter(|&g| g != "一般臣民" && g != "普通公民") {
                        insert(dim, "jurisdiction_resident_projection", group, left, true);
                    } else if let Some(observed) = weights {
                        let weights = observed.iter().map(|(name, &n)| (name.as_str(), n)).collect();
                        distribute(dim, "regional_estate_projection", left, &weights, true);
                    } else if let Some(group) = context {
                        insert(dim, "jurisdiction_resident_projection", group, left, true);
                    }
                } else if axis == "occupation" {
                    // census occupational groups often exclude dependants. They must
                    // not all be converted into extra workers or recipe capacity.
                    let mut weights: Bucket = ["农业","采矿业","制造与机械业","运输业","商业与服务业"]
                        .into_iter().zip(region.sectors(urban).map(|v| v * 43)).collect();
                    weights.insert("无有酬职业", 5700);
                    distribute(dim, "opening_industry_participation_scenario_v44", left, &weights, true);
                } else {
                    // A mix of measured categories for the same political unit
                    // can lend its proportions. A singleton or no observations
                    // cannot justify labelling every remaining person identically.
                    if let Some((class, weights)) = origin_weights(index, pool, root, axis) {
                        distribute(dim, class, left, &weights, true);
                    }
                }
            }
        }

    }
}

