use super::{demography::OpeningDemography, historical::PopulationCatalogue, social::OpeningSocial, MAX_POPULATION};
use crate::diagnostics::Diagnostic;
use crate::formal_save::invalid;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

pub(crate) struct OpeningAssets {
    root: PathBuf,
    catalogue: Catalogue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalogue {
    format_version: u32,
    current_version: u32,
    market_calibration_version: u32,
    versions: BTreeMap<u32, OpeningFiles>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpeningFiles {
    opening: PathBuf,
    demography: Option<PathBuf>,
    social: Option<PathBuf>,
}

impl OpeningAssets {
    pub(crate) fn open(data_root: &Path) -> io::Result<Self> {
        let root = data_root.join("historical_population_1900");
        let path = root.join("runtime-manifest.json");
        let bytes = fs::read(&path).map_err(|error| io::Error::new(
            error.kind(), format!("historical population catalogue {}: {error}", path.display()),
        ))?;
        let catalogue: Catalogue = serde_json::from_slice(&bytes).map_err(|error| {
            invalid(format!("invalid historical population catalogue {}: {error}", path.display()))
        })?;
        if catalogue.format_version != 1
            || catalogue.versions.contains_key(&0)
            || !catalogue.versions.contains_key(&catalogue.current_version)
            || !catalogue.versions.contains_key(&catalogue.market_calibration_version)
        {
            return Err(invalid(format!("unsupported historical population catalogue {}", path.display())));
        }
        Ok(Self { root, catalogue })
    }

    pub(crate) fn current_version(&self) -> u32 {
        self.catalogue.current_version
    }

    /// Original partition weights before the economic roster is apportioned.
    #[cfg(test)]
    pub(crate) fn source_weights(&self, version: u32, root: &str) -> BTreeMap<String, u64> {
        let mut groups = self.opening_groups(version, &mut BTreeMap::new()).unwrap();
        groups.remove(root).unwrap().units.into_iter()
            .map(|unit| (unit.unit_id, unit.population_value)).collect()
    }

    pub(crate) fn market_calibration_version(&self) -> u32 {
        self.catalogue.market_calibration_version
    }

    pub(crate) fn versions(&self) -> impl Iterator<Item = u32> + '_ {
        self.catalogue.versions.keys().copied()
    }

    fn read(&self, version: u32, kind: &str, file: &Path) -> io::Result<Vec<u8>> {
        let mut components = file.components();
        if !matches!(components.next(), Some(Component::Normal(_))) || components.next().is_some()
            || file.extension().and_then(|ext| ext.to_str()) != Some("json")
        {
            return Err(invalid(format!("invalid historical population version {version} {kind} asset path")));
        }
        let path = self.root.join(file);
        fs::read(&path).map_err(|error| io::Error::new(error.kind(), format!(
            "historical population version {version} {kind} asset {}: {error}", path.display(),
        )))
    }

    fn opening_groups(&self, version: u32, exact_places: &mut BTreeMap<String, String>) -> io::Result<BTreeMap<String, Group>> {
        let entry = self.catalogue.versions.get(&version)
            .ok_or_else(|| invalid(format!("unknown historical opening version {version}")))?;
        let manifest: Manifest = serde_json::from_slice(&self.read(version, "opening", &entry.opening)?)?;
        if manifest.version != version || manifest.groups.is_empty()
            || manifest.inherits.is_some_and(|base| base >= version)
        {
            return Err(invalid("unsupported historical population opening"));
        }
        let mut changed = BTreeMap::new();
        for group in manifest.groups {
            if changed.insert(group.unit_id.clone(), group).is_some() {
                return Err(invalid("duplicate opening group"));
            }
        }
        let mut groups = manifest.inherits.map_or_else(|| Ok(BTreeMap::new()), |base| {
            self.opening_groups(base, exact_places)
        })?;
        groups.append(&mut changed);
        exact_places.extend(manifest.exact_inherited_places);
        Ok(groups)
    }
}

/// Inspect declared external files without assembling or changing population state.
/// Current and calibration ancestry are mandatory; unused archive versions remain optional.
pub fn preflight_opening_assets(data_root: &Path) -> Vec<Diagnostic> {
    let assets = match OpeningAssets::open(data_root) {
        Ok(assets) => assets,
        Err(error) => return vec![Diagnostic::error("POPULATION_MANIFEST_INVALID", "population.opening", "preflight",
            "开局人口与市场标定无法装配", error)
            .with_path(&data_root.join("historical_population_1900/runtime-manifest.json"))
            .with_expected("format_version=1; declared current and market calibration versions")],
    };
    let mut dependencies: BTreeMap<PathBuf, Vec<(u32, &str)>> = BTreeMap::new();
    for (&version, entry) in &assets.catalogue.versions {
        dependencies.entry(entry.opening.clone()).or_default().push((version, "opening"));
        if let Some(file) = &entry.demography {
            dependencies.entry(file.clone()).or_default().push((version, "demography"));
        }
        if let Some(file) = &entry.social {
            dependencies.entry(file.clone()).or_default().push((version, "social"));
        }
    }
    let mut inheritance = BTreeMap::new();
    let mut failures = Vec::new();
    for (file, users) in dependencies {
        let (version, kind) = users[0];
        let bytes = match assets.read(version, kind, &file) {
            Ok(bytes) => bytes,
            Err(error) => {
                failures.push((file, users, error.to_string()));
                continue;
            }
        };
        let mut errors = Vec::new();
        if users.iter().any(|(_, kind)| *kind == "opening") {
            match serde_json::from_slice::<Manifest>(&bytes) {
                Ok(manifest) => {
                    for &(version, kind) in &users {
                        if kind != "opening" { continue; }
                        inheritance.insert(version, manifest.inherits);
                        if manifest.version != version || manifest.groups.is_empty() {
                            errors.push(format!("opening version {version} requires nonempty groups and version={version}; actual version={}", manifest.version));
                        }
                        if let Some(base) = manifest.inherits {
                            if base >= version || !assets.catalogue.versions.contains_key(&base) {
                                errors.push(format!("opening version {version} -> invalid or undeclared inherited version {base}"));
                            }
                        }
                    }
                }
                Err(error) => errors.push(format!("opening JSON: {error}")),
            }
        }
        if users.iter().any(|(_, kind)| *kind != "opening") {
            match serde_json::from_slice::<serde_json::Value>(&bytes) {
                Ok(manifest) => {
                    for &(_, kind) in &users {
                        let field = match kind { "demography" => "groups", "social" => "regions", _ => continue };
                        if manifest["version"].as_u64() != Some(1) || !manifest[field].is_array() {
                            errors.push(format!("{kind} requires version=1 and {field} array"));
                        }
                    }
                }
                Err(error) => errors.push(format!("population JSON: {error}")),
            }
        }
        if !errors.is_empty() { failures.push((file, users, errors.join("; "))); }
    }
    let direct = BTreeSet::from([assets.current_version(), assets.market_calibration_version()]);
    let mut required = BTreeSet::new();
    let mut pending: Vec<_> = direct.iter().copied().collect();
    while let Some(version) = pending.pop() {
        if !required.insert(version) { continue; }
        if let Some(Some(base)) = inheritance.get(&version) { pending.push(*base); }
    }
    failures.into_iter().map(|(file, users, cause)| {
        // Only opening groups inherit. Demography/social belong to the requested
        // version, so an unused ancestor's optional files must not block startup.
        let mandatory = users.iter().any(|(version, kind)|
            direct.contains(version) || (*kind == "opening" && required.contains(version)));
        let impact = if mandatory { "开局人口或市场标定无法加载" } else { "引用该人口版本的旧存档无法恢复" };
        let diagnostic = if mandatory {
            Diagnostic::error("POPULATION_ASSET_INVALID", "population.opening", "preflight", impact, cause)
        } else {
            Diagnostic::warning("POPULATION_ARCHIVE_UNAVAILABLE", "population.opening", "preflight", impact, cause)
        };
        diagnostic.with_path(&assets.root.join(&file))
            .with_dependency(users.iter().map(|(version, kind)| format!("version {version}/{kind}")).collect::<Vec<_>>().join(", "))
            .with_expected("runtime-manifest.json declared population JSON")
    }).collect()
}

#[derive(Debug, Deserialize, Serialize)]
pub struct OpeningPopulationEstimate {
    pub population_value: u64,
    pub source_id: String,
    pub locator: String,
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub research_unlocated_balance: Option<u64>,
    #[serde(flatten)]
    context: EstimateContext,
}

impl OpeningPopulationEstimate {
    pub fn reference_date(&self) -> Option<&str> { self.context.date.as_deref() }
    pub fn uncertainty_kind(&self) -> Option<&str> { self.context.uncertainty_kind.as_deref() }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct EstimateContext {
    date: Option<String>,
    scope: Option<String>,
    population_lower: Option<u64>,
    population_upper: Option<u64>,
    uncertainty_kind: Option<String>,
}

pub(crate) struct HistoricalOpening {
    version: u32,
    pub(super) catalogue: PopulationCatalogue,
    pub(super) demography: OpeningDemography,
    pub(super) social: OpeningSocial,
    pub(super) census_basis: Option<super::canonical::CensusBasis>,
    pub(super) estimates: BTreeMap<String, OpeningPopulationEstimate>,
    pub(super) partitions: BTreeMap<String, Partition>,
    pub(super) statistical_aggregates: BTreeMap<String, StatisticalAggregate>,
    pub(super) standalone: BTreeMap<String, u64>,
    collective_scopes: BTreeMap<String, String>,
    declared_places: BTreeMap<String, String>,
    places: OnceLock<BTreeMap<String, String>>,
}

pub(super) struct Partition {
    pub(super) parent: String,
    /// Only the actual census instrument can authorize a joint register.
    pub(super) member_region_ids: Vec<String>,
    pub(super) name: String,
    pub(super) statistical_parent: Option<String>,
    exact_place: Option<String>,
    pub(super) urban_municipality: bool,
}

pub(super) struct StatisticalAggregate {
    pub(super) parent: String,
    pub(super) name: String,
    pub(super) members: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    inherits: Option<u32>,
    groups: Vec<Group>,
    #[serde(default)]
    exact_inherited_places: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Group {
    unit_id: String,
    population_value: u64,
    source_id: String,
    locator: String,
    method: String,
    #[serde(flatten)]
    context: EstimateContext,
    units: Vec<Unit>,
    #[serde(default)]
    statistical_aggregates: Vec<AggregateInput>,
    legacy_unlocated_balance: Option<u64>,
    research_unlocated_balance: Option<u64>,
    collective_scope: Option<CollectiveScope>,
}

#[derive(Deserialize)]
struct CollectiveScope {
    name: String,
    polity_ids: Vec<String>,
}

#[derive(Deserialize)]
struct CensusCrosswalk {
    // Source root -> opening polity -> source partition (if available).
    census_roots: BTreeMap<String, BTreeMap<String, Option<String>>>,
}

/// Largest remainders, with equal residues resolved in input order.
pub(super) fn apportion(total: u64, weights: &[u64]) -> Vec<u64> {
    let denominator: u128 = weights.iter().map(|&n| u128::from(n)).sum();
    let mut order = Vec::with_capacity(weights.len());
    let mut counts: Vec<_> = weights.iter().enumerate().map(|(i, &n)| {
        let product = u128::from(n) * u128::from(total);
        order.push((std::cmp::Reverse(product % denominator), i));
        (product / denominator) as u64
    }).collect();
    order.sort_unstable();
    let remainder = total - counts.iter().sum::<u64>();
    for (_, i) in order.into_iter().take(remainder as usize) {
        counts[i] += 1;
    }
    counts
}

#[derive(Deserialize)]
struct AggregateInput {
    unit_id: String,
    name: String,
    #[serde(flatten)]
    estimate: OpeningPopulationEstimate,
}

#[derive(Deserialize)]
struct Unit {
    unit_id: String,
    name: String,
    population_value: u64,
    source_id: Option<String>,
    locator: Option<String>,
    method: Option<String>,
    #[serde(flatten)]
    context: EstimateContext,
    #[serde(default)]
    place_ids: Vec<String>,
    #[serde(default)]
    member_region_ids: Vec<String>,
    #[serde(default)]
    coextensive_place: bool,
    #[serde(default)]
    urban_municipality: bool,
    statistical_parent: Option<String>,
}

impl HistoricalOpening {
    pub(crate) fn load<'a>(
        assets: &OpeningAssets,
        version: u32,
        legacy: &BTreeMap<String, u64>,
        known_polity: impl Fn(&str) -> bool,
        market_at: impl Fn(&str) -> Option<&'a str>,
    ) -> io::Result<Self> {
        let files = assets.catalogue.versions.get(&version).ok_or_else(|| io::Error::new(
            io::ErrorKind::NotFound,
            format!("historical population version {version} is absent from {}", assets.root.display()),
        ))?;
        let mut exact_places = BTreeMap::new();
        let groups = assets.opening_groups(version, &mut exact_places)?;
        let mut opening = Self {
            version, demography: OpeningDemography::default(), social: OpeningSocial::default(), census_basis: None,
            catalogue: PopulationCatalogue::new(assets.root.clone()),
            estimates: BTreeMap::new(), partitions: BTreeMap::new(), statistical_aggregates: BTreeMap::new(),
            standalone: BTreeMap::new(),
            collective_scopes: BTreeMap::new(), declared_places: BTreeMap::new(), places: OnceLock::new(),
        };
        let crosswalk: CensusCrosswalk = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/major_economy_polity_crosswalk_1900.json"
        ))?;
        let mut replacements = BTreeMap::new();
        let mut residuals = BTreeMap::new();
        let mut occupied_scopes: BTreeSet<String> = groups.keys().cloned().collect();
        let mut assigned = occupied_scopes.clone();
        occupied_scopes.extend(legacy.keys().cloned());
        for group in groups.into_values() {
            let root = group.unit_id;
            let mut parents = BTreeMap::new();
            let targets: Vec<_> = if let Some(scope) = group.collective_scope {
                if !root.starts_with("statistical_area:") || known_polity(&root)
                    || scope.name.trim().is_empty() || scope.polity_ids.len() < 2 || !group.units.is_empty() {
                    return Err(invalid(format!("invalid collective historical population group {root}")));
                }
                scope.polity_ids
            } else if let Some(mapping) = crosswalk.census_roots.get(&root) {
                for (target, partition) in mapping {
                    if let Some(id) = partition {
                        if parents.insert(id.clone(), target.clone()).is_some() {
                            return Err(invalid("duplicate mapped census partition"));
                        }
                    }
                }
                mapping.keys().cloned().collect()
            } else {
                Vec::new()
            };
            if !targets.is_empty() {
                if legacy.contains_key(&root) || targets.iter().any(|id|
                    !known_polity(id) || !legacy.contains_key(id) || !assigned.insert(id.clone())) {
                    return Err(invalid(format!("invalid census crosswalk for {root}")));
                }
                replacements.insert(root.clone(), targets);
            }
            if (!legacy.contains_key(&root) && !replacements.contains_key(&root))
                || group.population_value == 0 || group.population_value > MAX_POPULATION
                || [&group.source_id, &group.locator, &group.method].iter().any(|text| text.trim().is_empty())
            {
                return Err(invalid(format!("invalid historical population group {root}")));
            }
            let mut remaining = group.population_value;
            let partitioned = !group.units.is_empty();
            let mut aggregate_members = BTreeMap::<String, Vec<String>>::new();
            for leaf in group.units {
                let id = leaf.unit_id;
                let parent = if replacements.contains_key(&root) {
                    parents.remove(&id).ok_or_else(|| invalid(format!("unmapped census partition {id}")))?
                } else {
                    root.clone()
                };
                if id.trim().is_empty() || leaf.name.trim().is_empty() || known_polity(&id)
                    || !occupied_scopes.insert(id.clone()) || leaf.population_value == 0
                    || leaf.coextensive_place && leaf.place_ids.is_empty()
                {
                    return Err(invalid(format!("invalid historical population partition {id}")));
                }
                remaining = remaining.checked_sub(leaf.population_value)
                    .ok_or_else(|| invalid(format!("historical population partitions exceed {root}")))?;
                let exact_place = leaf.coextensive_place.then(|| leaf.place_ids[0].clone());
                for place in leaf.place_ids {
                    if market_at(&place) != Some(parent.as_str())
                        || opening.declared_places.insert(place.clone(), id.clone()).is_some()
                    {
                        return Err(invalid(format!("invalid or repeated historical residence binding {place} in {id}")));
                    }
                }
                opening.estimates.insert(id.clone(), OpeningPopulationEstimate {
                    population_value: leaf.population_value, source_id: leaf.source_id.unwrap_or_else(|| group.source_id.clone()),
                    locator: leaf.locator.unwrap_or_else(|| group.locator.clone()),
                    method: leaf.method.unwrap_or_else(|| group.method.clone()),
                    research_unlocated_balance: None,
                    context: EstimateContext {
                        date: leaf.context.date.or_else(|| group.context.date.clone()),
                        scope: leaf.context.scope,
                        population_lower: leaf.context.population_lower,
                        population_upper: leaf.context.population_upper,
                        uncertainty_kind: leaf.context.uncertainty_kind.or_else(|| {
                            if group.legacy_unlocated_balance.is_none() { group.context.uncertainty_kind.clone() } else { None }
                        }),
                    },
                });
                if let Some(parent) = &leaf.statistical_parent {
                    aggregate_members.entry(parent.clone()).or_default().push(id.clone());
                }
                opening.partitions.insert(id, Partition {
                    parent, name: leaf.name, statistical_parent: leaf.statistical_parent,
                    member_region_ids: leaf.member_region_ids,
                    exact_place, urban_municipality: leaf.urban_municipality || leaf.coextensive_place,
                });
            }
            for aggregate in group.statistical_aggregates {
                let id = aggregate.unit_id;
                let estimate = aggregate.estimate;
                let members = aggregate_members.remove(&id)
                    .ok_or_else(|| invalid(format!("no members for statistical population scope {id}")))?;
                if id.trim().is_empty() || aggregate.name.trim().is_empty() || known_polity(&id)
                    || !occupied_scopes.insert(id.clone()) || estimate.research_unlocated_balance.is_some()
                    || [&estimate.source_id, &estimate.locator, &estimate.method].iter().any(|text| text.trim().is_empty())
                    || estimate.population_value != members.iter().map(|member| opening.estimates[member].population_value).sum::<u64>()
                {
                    return Err(invalid(format!("invalid statistical population scope {id}")));
                }
                opening.estimates.insert(id.clone(), estimate);
                opening.statistical_aggregates.insert(id, StatisticalAggregate {
                    parent: root.clone(), name: aggregate.name, members,
                });
            }
            if !aggregate_members.is_empty() {
                return Err(invalid(format!("missing statistical population scopes in {root}")));
            }
            if let Some(residual) = group.legacy_unlocated_balance {
                if !partitioned || remaining != residual
                    || group.research_unlocated_balance.is_some() {
                    return Err(invalid(format!("unlocated balance differs from the legacy control for {root}")));
                }
                residuals.insert(root, residual);
                continue;
            }
            if partitioned && remaining != group.research_unlocated_balance.unwrap_or(0)
                || !partitioned && group.research_unlocated_balance.is_some() {
                return Err(invalid(format!("historical population partitions do not sum to {root}")));
            }
            if !replacements.contains_key(&root) && remaining > 0 && partitioned {
                residuals.insert(root.clone(), remaining);
            }
            if partitioned && replacements.contains_key(&root) {
                continue;
            }
            if opening.estimates.insert(root.clone(), OpeningPopulationEstimate {
                population_value: group.population_value, source_id: group.source_id,
                locator: group.locator, method: group.method, context: group.context,
                research_unlocated_balance: group.research_unlocated_balance,
            }).is_some() {
                return Err(invalid(format!("repeated historical population group {root}")));
            }
        }
        for (place, account) in exact_places {
            let partition = opening.partitions.get_mut(&account).filter(|part| part.exact_place.is_none())
                .filter(|_| opening.declared_places.get(&place) == Some(&account))
                .ok_or_else(|| invalid(format!("invalid exact city account {place}: {account}")))?;
            partition.exact_place = Some(place);
            partition.urban_municipality = true;
        }
        if legacy.values().try_fold(0u64, |sum, &value| {
            sum.checked_add(value).filter(|&sum| sum <= MAX_POPULATION)
        }).is_none() {
            return Err(invalid("historical opening exceeds the supported population"));
        }
        if let Some(file) = &files.demography {
            let bytes = assets.read(version, "demography", file)?;
            opening.demography = OpeningDemography::load(&opening, &bytes)?;
        }
        if let Some(file) = &files.social {
            let bytes = assets.read(version, "social", file)?;
            opening.social = OpeningSocial::load(&opening, &bytes)?;
        }
        // Validate the observation files in their original scopes first. Only
        // then project their distributions onto the single economic roster.
        for id in replacements.keys() {
            opening.estimates.remove(id);
        }
        for (root, &total) in legacy {
            let members: Vec<_> = opening.partitions.iter()
                .filter(|(_, part)| part.parent == *root).map(|(id, _)| id.clone()).collect();
            let mut residual = None;
            if !members.is_empty() {
                let mut weights: Vec<_> = members.iter().map(|id| opening.estimates[id].population_value).collect();
                weights.push(residuals.get(root).copied().unwrap_or(0));
                let mut counts = apportion(total, &weights);
                residual = counts.pop().filter(|&n| n > 0);
                for (id, n) in members.into_iter().zip(counts) {
                    opening.set_allocation(id, n, None);
                }
            }
            opening.set_allocation(root.clone(), total, residual);
        }
        let aggregates: Vec<_> = opening.statistical_aggregates.iter().map(|(id, scope)| {
            (id.clone(), scope.members.iter().map(|key| opening.estimates[key].population_value).sum())
        }).collect();
        for (id, n) in aggregates {
            opening.set_allocation(id, n, None);
        }
        opening.demography.rebase(&opening.estimates, &replacements)?;
        opening.social.rebase(&opening.estimates)?;
        if version >= 45 { opening.census_basis = Some(super::canonical::CensusBasis::load(&opening)?); }
        Ok(opening)
    }

    fn set_allocation(&mut self, id: String, population_value: u64, research_unlocated_balance: Option<u64>) {
        if self.estimates.get(&id).is_some_and(|e| e.population_value == population_value
            && e.research_unlocated_balance == research_unlocated_balance) {
            return;
        }
        let locator = self.estimates.get(&id).map_or_else(|| id.clone(),
            |e| format!("{id} weighted by {} {}", e.source_id, e.locator));
        self.estimates.insert(id, OpeningPopulationEstimate {
            population_value, research_unlocated_balance, locator,
            source_id: "countries_compact".into(),
            method: "world_accounts research components and largest-remainder census allocation".into(),
            context: EstimateContext {
                date: Some("1900-01-01".into()), scope: None, population_lower: None, population_upper: None,
                uncertainty_kind: Some("model allocation".into()),
            },
        });
    }

    pub(crate) fn partition_identities(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.partitions.iter().map(|(id, part)| (id.as_str(), part.parent.as_str(), part.name.as_str()))
    }
    pub(crate) fn statistical_scopes(&self) -> impl Iterator<Item = (&str, &str, &str, &[String])> {
        self.statistical_aggregates.iter().map(|(id, scope)|
            (id.as_str(), scope.parent.as_str(), scope.name.as_str(), scope.members.as_slice()))
    }
    pub(crate) fn residence_places(&self) -> impl Iterator<Item = (&str, &str)> {
        self.declared_places.iter().map(|(place, id)| (place.as_str(), id.as_str()))
    }
    pub(crate) fn standalone_ids(&self) -> impl Iterator<Item = &str> {
        self.standalone.keys().map(String::as_str)
    }

    pub(crate) fn collective_scope_name(&self, unit: &str) -> Option<&str> {
        self.collective_scopes.get(unit).map(String::as_str)
    }

    pub(crate) fn version(&self) -> u32 { self.version }

    pub(super) fn estimate(&self, unit: &str) -> Option<&OpeningPopulationEstimate> {
        self.estimates.get(unit)
    }

    pub(crate) fn bind_operating_places(&self, sites: &BTreeMap<String, String>) {
        self.places.get_or_init(|| {
            let mut places = self.declared_places.clone();
            places.extend(sites.iter().filter(|(_,unit)| self.partitions.contains_key(unit.as_str()))
                .map(|(place,unit)|(place.clone(),unit.clone())));
            places
        });
    }

    pub(crate) fn unit_at(&self, place: &str) -> Option<&str> {
        self.places.get().unwrap_or(&self.declared_places).get(place).map(String::as_str)
    }

    pub(super) fn coextensive_unit_at(&self, place: &str) -> Option<&str> {
        let unit = self.declared_places.get(place)?;
        (self.partitions[unit].exact_place.as_deref() == Some(place)).then_some(unit.as_str())
    }

    pub(crate) fn totals(&self, legacy: &BTreeMap<String, u64>) -> BTreeMap<String, u64> {
        legacy.clone()
    }
}
