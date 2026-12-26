//! Read one resident pool without running a whole-world social query per district.
use super::{cultural_scenario, label, IdentityIndex, Population};
use std::collections::BTreeMap;

impl Population {
    pub(crate) fn atlas_account_name(&self, unit: &str) -> Option<&str> {
        let data = self.opening.as_ref()?;
        data.partitions.get(unit).map(|row| row.name.as_str())
            .or_else(|| data.statistical_aggregates.get(unit).map(|row| row.name.as_str()))
            .or_else(|| data.collective_scope_name(unit))
    }

    /// A census subtotal may own several non-overlapping resident pools.
    pub(crate) fn atlas_census_pools<'a>(&'a self, unit: &'a str) -> impl Iterator<Item = &'a str> {
        let members = self.opening.as_ref().and_then(|o| o.statistical_aggregates.get(unit));
        members.into_iter().flat_map(|s| s.members.iter().map(String::as_str))
            .chain((members.is_none() && self.resident_pool(unit).is_some()).then_some(unit))
    }

    pub(crate) fn atlas_census_urban(&self, pool: &str, residents: u64) -> Option<u64> {
        self.canonical_binary(pool, residents, 0).map(|(counts, _)| counts[1])
    }

    /// Same evidence precedence as canonical_identity. Never distribute the residual
    /// across regional donors. An imputed majority must not be read as a census result.
    pub(crate) fn atlas_marginal(&self, pool: &str, axis: &str) -> (BTreeMap<String, u64>, bool) {
        let mut counts = BTreeMap::new();
        let mut estimated = false;
        let residents = self.resident_pool(pool).unwrap_or(0);
        let mut left = residents;
        let mut record = |name: &str, n: u64, model: bool| {
            let n = n.min(left);
            left -= n;
            if n == 0 || name.trim().is_empty() || matches!(name, "Unknown" | "Unclassified" | "未分类" | "未知") {
                return;
            }
            *counts.entry(label(axis, name).to_owned()).or_default() += n;
            estimated |= model;
        };
        let current = self.opening.as_ref().filter(|o| o.version() >= 45);
        let legacy;
        let live = if let Some(profile) = self.history.mobile_social.get(pool) {
            Some(profile)
        } else if current.is_none() {
            legacy = self.opening_mobile_social(pool);
            Some(&legacy)
        } else {
            None
        };
        if let Some(rows) = live.and_then(|profile| profile.get(axis)) {
            for (class, groups) in rows {
                if matches!(class.as_str(), "regional_identity_context" | "regional_identity_donor") {
                    continue;
                }
                for (name, &n) in groups {
                    record(name, n, class.contains("_scenario_") || current.is_none());
                }
            }
        } else if let Some(opening) = current {
            let index = opening.social.identity.get_or_init(|| IdentityIndex::new(opening));
            if let Some(row) = index.rows.get(pool).and_then(|p| p.get(axis)) {
                let moved = self.history.social_outflow.get(pool).copied().unwrap_or(0);
                for (name, &n) in &row.counts {
                    record(name, n.saturating_sub(moved), row.allocated_from_parent);
                }
            } else {
                let root = self.parent_unit(pool).unwrap_or(pool);
                let (languages, cultures, faiths) =
                    cultural_scenario(root.strip_prefix("opening_avatar:").unwrap_or(root), pool);
                let scenario = match axis {
                    "language" => languages,
                    "religion" => faiths,
                    "culture" => cultures,
                    _ => &[],
                };
                let mut points = 0u64;
                let mut prior = 0;
                for &(name, bp) in scenario {
                    points += bp;
                    let next = (u128::from(residents) * u128::from(points) / 10_000) as u64;
                    record(name, next - prior, true);
                    prior = next;
                }
            }
        }
        (counts, estimated)
    }
}
