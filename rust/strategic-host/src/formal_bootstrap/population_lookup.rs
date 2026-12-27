use super::InitialWorld;
use crate::{
    administrative::AdminId,
    formal_population::ethos::{EthosProfile, PopulationEthosState},
};
use std::io;

/// Current residents actually allocated to this atlas district.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DistrictPopulationSummary {
    pub admin_id: AdminId,
    pub residents: u64,
    pub urban_residents: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DistrictPopulationCoverage {
    DirectCensus,
    LandWeightedShare,
    Unmapped,
}

/// District-level resident readout separating local residents from market reach.
/// Missing observations stay `None` rather than becoming zeroes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DistrictPopulationReadout {
    pub admin_id: AdminId,
    pub coverage: DistrictPopulationCoverage,
    pub residents: Option<u64>,
    pub urban_residents: u64,
    pub literacy_bp: Option<u16>,
    pub dominant_culture: Option<String>,
    pub dominant_faith: Option<String>,
}

pub(super) fn culture_catalog() -> Option<&'static crate::culture_v2::catalog::Catalog> {
    static CATALOG: std::sync::OnceLock<Option<crate::culture_v2::catalog::Catalog>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| crate::culture_v2::catalog::Catalog::opening_1900().ok()).as_ref()
}

fn collect_social_labels(
    dist: &crate::formal_population::SocialDistribution<'_>,
    weight_num: u128,
    weight_den: u128,
    catalog: Option<&crate::culture_v2::catalog::Catalog>,
    culture_weights: &mut std::collections::BTreeMap<String, u128>,
    faith_weights: &mut std::collections::BTreeMap<String, u128>,
) {
    let denom = weight_den.max(1);
    let observed = |class: &&str| !matches!(*class, "regional_identity_context" | "regional_identity_donor");
    if let Some(d) = dist.dimensions.get("culture") {
        for (&label, &bucket_count) in d.by_classification.iter().filter(|(class, _)| observed(class)).flat_map(|(_, rows)| rows) {
            if bucket_count == 0 || label.trim().is_empty() || matches!(label, "Unknown" | "Unclassified") { continue; }
            let w = (u128::from(bucket_count) * weight_num + denom / 2) / denom;
            *culture_weights.entry(label.to_owned()).or_default() += w;
        }
    }
    if let Some(d) = dist.dimensions.get("religion") {
        let mut raw = std::collections::BTreeMap::new();
        for (&label, &count) in d.by_classification.iter().filter(|(class, _)| observed(class)).flat_map(|(_, rows)| rows) {
            if count > 0 && !label.trim().is_empty() && !matches!(label, "Unknown" | "Unclassified") {
                *raw.entry(label.to_owned()).or_insert(0u64) += count;
            }
        }
        if !raw.is_empty() {
            if let Some(cat) = catalog {
                for entry in cat.census_view(&raw, 0).rows {
                    let name = entry.faith.as_deref()
                        .and_then(|id| cat.faiths().get(id))
                        .map_or(entry.label.as_str(), |p| p.label.as_str());
                    let w = (u128::from(entry.count) * weight_num + denom / 2) / denom;
                    *faith_weights.entry(name.to_owned()).or_default() += w;
                }
            } else {
                for (label, bucket_count) in raw {
                    let w = (u128::from(bucket_count) * weight_num + denom / 2) / denom;
                    *faith_weights.entry(label).or_default() += w;
                }
            }
        }
    }
}

fn top_weighted_label(weights: std::collections::BTreeMap<String, u128>) -> Option<String> {
    weights.into_iter()
        .filter(|(_, weight)| *weight > 0)
        .max_by(|(la, wa), (lb, wb)| wa.cmp(wb).then_with(|| lb.cmp(la)))
        .map(|(label, _)| label)
}

impl InitialWorld {
    fn district_resident_pools(&self, district: AdminId) -> Option<Vec<(&str, u64)>> {
        let book = self.administrative_market_book.as_ref()?;
        if !book.districts.contains_key(&district) && !self.district_resources.districts.contains_key(&district) {
            return None;
        }
        Some(book.pool_markets.iter().filter_map(|(pool, center)| {
            let count = self.population.resident_pool(pool)?;
            let picked = book.district_resident_portions(pool, center, count, self.population.named_in_pool(pool));
            Some((pool.as_str(), *picked.get(&district)?))
        }).collect())
    }

    /// Transpose the same resident apportionment used by individual district reads.
    /// Called only within a read-only settlement phase; the index borrows this
    /// world's pool IDs and must never be retained across population changes.
    pub(super) fn district_resident_index(&self) -> std::collections::BTreeMap<AdminId, Vec<(&str, u64)>> {
        let mut rows = std::collections::BTreeMap::<AdminId, Vec<(&str, u64)>>::new();
        let Some(book) = self.administrative_market_book.as_ref() else { return rows };
        // Keep pool_markets' original traversal order in every district, including
        // for weighted profiles. No new rounding or redistribution is performed.
        for (pool, center) in &book.pool_markets {
            let Some(count) = self.population.resident_pool(pool) else { continue };
            for (district, n) in book.district_resident_portions(pool, center, count, self.population.named_in_pool(pool)) {
                if book.districts.contains_key(&district) || self.district_resources.districts.contains_key(&district) {
                    rows.entry(district).or_default().push((pool.as_str(), n));
                }
            }
        }
        rows
    }

    pub fn district_population_summary(&self, district: AdminId) -> Option<DistrictPopulationSummary> {
        let mut summary = DistrictPopulationSummary { admin_id: district, residents: 0, urban_residents: 0 };
        for (pool, count) in self.district_resident_pools(district)? {
            summary.residents += count;
            if self.population.urban_household_pool(pool) {
                summary.urban_residents += count;
            }
        }
        Some(summary)
    }

    pub fn district_population_readout(&self, district: AdminId) -> DistrictPopulationReadout {
        self.district_readout_from_pools(district, self.district_resident_pools(district).as_deref())
    }

    pub(super) fn district_readout_from_pools(&self, district: AdminId, pools: Option<&[(&str, u64)]>) -> DistrictPopulationReadout {
        let empty = DistrictPopulationReadout {
            admin_id: district,
            coverage: DistrictPopulationCoverage::Unmapped,
            residents: None,
            urban_residents: 0,
            literacy_bp: None,
            dominant_culture: None,
            dominant_faith: None,
        };
        let mut residents = 0_u64;
        let mut urban_residents = 0_u64;
        let mut lit_sum = 0_u128;
        let mut lit_weight = 0_u128;
        let mut culture_weights = std::collections::BTreeMap::<String, u128>::new();
        let mut faith_weights = std::collections::BTreeMap::<String, u128>::new();
        let catalog = culture_catalog();
        if let Some(pools) = pools {
            for &(pool, count) in pools {
                if count == 0 {
                    continue;
                }
                residents += count;
                if self.population.urban_household_pool(pool) {
                    urban_residents += count;
                }
                if let Some(lit) = self.population.ethos_social_shares(pool)[1] {
                    lit_sum += u128::from(lit.get()) * u128::from(count);
                    lit_weight += u128::from(count);
                }
                let pool_total = u128::from(self.population.resident_pool(pool).unwrap_or(count).max(1));
                if let Some(dist) = self.population.social_distribution(Some(pool)) {
                    collect_social_labels(
                        &dist,
                        u128::from(count),
                        pool_total,
                        catalog,
                        &mut culture_weights,
                        &mut faith_weights,
                    );
                }
            }
        }
        if residents == 0 {
            if let Some(census_unit) = self.sources.district_census.get(&district).map(String::as_str) {
                if let Some(total) = self.population.population_total(census_unit).filter(|&n| n > 0) {
                    let dist = self.population.social_distribution(Some(census_unit));
                    let urban = dist.as_ref()
                        .and_then(|d| d.dimensions.get("residence"))
                        .and_then(|d| d.by_classification.values().next())
                        .map_or(0, |buckets| {
                            buckets.iter()
                                .filter(|(&label, _)| matches!(label, "城市" | "Urban" | "Census cities"))
                                .map(|(_, &c)| c)
                                .sum::<u64>()
                                .min(total)
                        });
                    if let Some(d) = dist.as_ref() {
                        collect_social_labels(d, 1, 1, catalog, &mut culture_weights, &mut faith_weights);
                    }
                    let literacy_bp = self.population.ethos_social_shares(census_unit)[1].map(|bp| bp.get());
                    return DistrictPopulationReadout {
                        admin_id: district,
                        coverage: DistrictPopulationCoverage::DirectCensus,
                        residents: Some(total),
                        urban_residents: urban,
                        literacy_bp,
                        dominant_culture: top_weighted_label(culture_weights),
                        dominant_faith: top_weighted_label(faith_weights),
                    };
                }
            }
            return empty;
        }
        let coverage = if self.sources.district_census.get(&district)
            .is_some_and(|u| self.population.population_total(u).is_some_and(|n| n > 0))
        {
            DistrictPopulationCoverage::DirectCensus
        } else {
            DistrictPopulationCoverage::LandWeightedShare
        };
        let literacy_bp = (lit_weight > 0).then(|| ((lit_sum + lit_weight / 2) / lit_weight).min(10_000) as u16);
        DistrictPopulationReadout {
            admin_id: district,
            coverage,
            residents: Some(residents),
            urban_residents,
            literacy_bp,
            dominant_culture: top_weighted_label(culture_weights),
            dominant_faith: top_weighted_label(faith_weights),
        }
    }

    pub fn district_ethos_profile(&self, district: AdminId) -> Option<EthosProfile> {
        self.district_ethos_from_pools(&self.district_resident_pools(district)?)
    }

    pub(super) fn district_ethos_from_pools(&self, pools: &[(&str, u64)]) -> Option<EthosProfile> {
        PopulationEthosState::weighted_profile(
            pools.iter().map(|&(pool, count)| (count, self.population.ethos().profile(pool))),
        )
    }

    /// Map selections refer to immutable geography, not to today's occupying government.
    /// An exact statistical ID already resolves in Population without any remapping.
    pub(super) fn district_population_scope(&self, region: &str) -> io::Result<Option<(&str, &'static str)>> {
        if region == "world" || region.starts_with("place:") || self.population.population_total(region).is_some() {
            return Ok(None);
        }
        let atlas = &self.administrative_opening;
        let resources = &self.district_resources;
        let Some(id) = resources.by_region.get(region).copied().or_else(|| {
            atlas.market_regions.keys().copied().find(|&id| atlas.region_id(id) == Some(region))
        }) else { return Ok(None); };
        // A census alias is itself a valid query, never a substitute map ID in an older slot.
        if atlas.region_id(id).is_some_and(|name| name != region) { return Ok(None); }
        let live = |unit: &&str| self.population.population_total(unit).is_some();
        if let Some(unit) = self.sources.district_census.get(&id).map(String::as_str).filter(live) {
            return Ok(Some((unit, "district_census_account")));
        }
        let slot = resources.districts.get(&id);
        let parent = slot.and_then(|slot| slot.parent.as_deref()).filter(live);
        let inherited = "containing_population_account";
        if let Some(parent) = parent { return Ok(Some((parent, inherited))); }
        if let Some(parent) = self.population.administrative_parent(region)? {
            return Ok(Some((parent, inherited)));
        }
        let account = |polity: &str| self.sources.polity_population_bindings()
            .get(polity.strip_prefix("state:").unwrap_or(polity)).map(String::as_str).filter(live);
        let registration = atlas.market_regions.get(&id);
        let polity = registration.and_then(|area| area.polity());
        let owner = polity.and_then(account)
            .or_else(|| registration?.market_polity().and_then(account))
            .or_else(|| account(&slot?.polity));
        if let Some(unit) = owner { return Ok(Some((unit, inherited))); }
        // Display-only regions can lack a slot. Use the shared parent only
        // when all registered constituent districts agree on its identity.
        if let Some(polity) = polity {
            let mut parents = atlas.market_regions.iter()
                .filter(|(_, area)| area.polity() == Some(polity))
                .filter_map(|(id, _)| account(&resources.districts.get(id)?.polity));
            if let Some(unit) = parents.next() {
                if parents.all(|other| other == unit) { return Ok(Some((unit, inherited))); }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn map_population_census_aliases_resolve_live_state_totals() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("united_states_1900").unwrap();
        let atlas = &world.administrative_opening;
        for (region, unit) in [
            ("newberry_us_in_state", "us_state_indiana"),
            ("newberry_us_sc_state", "us_state_south_carolina"),
            ("newberry_us_tx_state", "us_state_texas"),
            ("newberry_us_vt_state", "us_state_vermont"),
        ] {
            let query = format!("administrative_region:{region}");
            let id = world.district_resources.by_region[&query];
            if !atlas.market_regions.is_empty() {
                assert_eq!(atlas.region_id(id), Some(query.as_str()));
                assert!(atlas.market_regions.contains_key(&id));
            }
            let report = world.inspect_population_brief(&query).unwrap();
            assert_eq!(report.account_id, Some(unit));
            assert_eq!(report.scope_relation, "district_census_account");
            let total = report.population_total.unwrap();
            assert_eq!(Some(total), world.population.population_total(unit));
            assert_eq!(report.structure.unwrap().population_total, total);
            assert_eq!(report.parent_id, Some("united_states_1900"));
            println!("{} {query} -> {unit} residents={total}", id.index());
        }
        let site = world.inspect_population_brief("place:manchester").unwrap();
        assert!(site.population_total.is_none());
    }

    #[test]
    #[ignore = "requires WWO_DATA_DIR with the installed regional atlas"]
    fn map_population_released_districts_resolve_local_or_parent_accounts() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("united_states_1900").unwrap();
        let atlas = &world.administrative_opening;
        assert_eq!(atlas.market_regions.len(), 9_058);
        let mut counts = std::collections::BTreeMap::new();
        for &id in atlas.market_regions.keys() {
            let query = atlas.region_id(id).unwrap();
            let (account, scope) = world.district_population_scope(query).unwrap()
                .unwrap_or((query, "statistical_account"));
            assert!(world.population.population_total(account).is_some(), "{query} -> {account}");
            *counts.entry(scope).or_insert(0usize) += 1;
            if scope == "containing_population_account" && counts[scope] == 1 {
                let report = world.inspect_population_brief(query).unwrap();
                assert_eq!(report.scope_relation, scope);
                assert_eq!(report.account_id, Some(account));
                assert_eq!(report.population_total, world.population.population_total(account));
                println!("parent {query} -> {account} {:?}", report.population_total);
            }
        }
        println!("atlas population scopes {counts:?}");
    }

    #[test]
    fn district_population_readout_distinguishes_coverage_and_preserves_missing_literacy() {
        use super::{DistrictPopulationCoverage, DistrictPopulationReadout};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        world.refresh_administrative_markets();
        // Direct census district (Indiana)
        let indiana_id = world.district_resources.by_region["administrative_region:newberry_us_in_state"];
        let indiana: DistrictPopulationReadout = world.district_population_readout(indiana_id);
        assert_eq!(indiana.coverage, DistrictPopulationCoverage::DirectCensus);
        assert_eq!(indiana.residents, world.population.population_total("us_state_indiana"));
        // Unmapped non-economic district slot (9505)
        let unmapped_id = crate::administrative::AdminId::from_pixel(9505).unwrap();
        let unmapped = world.district_population_readout(unmapped_id);
        assert_eq!(unmapped.coverage, DistrictPopulationCoverage::Unmapped);
        assert_eq!(unmapped.residents, None);
        assert_eq!(unmapped.literacy_bp, None);
        // Any land-weighted share district (if present in opening book) never fabricates literacy=0 when unobserved.
        if let Some((&id, _)) = world.district_resources.districts.iter().find(|(id, _)| {
            !world.sources.district_census.contains_key(id)
                && world.district_population_summary(**id).is_some_and(|s| s.residents > 0)
        }) {
            let readout = world.district_population_readout(id);
            assert_eq!(readout.coverage, DistrictPopulationCoverage::LandWeightedShare);
            assert!(readout.residents.is_some_and(|n| n > 0));
            let has_lit = world.district_resident_pools(id).unwrap().into_iter()
                .any(|(pool, c)| c > 0 && world.population.ethos_social_shares(pool)[1].is_some());
            assert_eq!(readout.literacy_bp.is_some(), has_lit);
        }
    }
}
