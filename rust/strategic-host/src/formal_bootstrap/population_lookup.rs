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

    pub fn district_ethos_profile(&self, district: AdminId) -> Option<EthosProfile> {
        PopulationEthosState::weighted_profile(
            self.district_resident_pools(district)?.into_iter()
                .map(|(pool, count)| (count, self.population.ethos().profile(pool))),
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
}
