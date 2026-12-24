use super::*;
use crate::formal_population::{canonical::{CensusBasis, AGES, overlap, split}, opening::HistoricalOpening};
use std::sync::OnceLock;

impl OpeningDemography {
    pub(in crate::formal_population) fn index_census(&self, o: &HistoricalOpening, b: &mut CensusBasis) -> io::Result<()> {
        for g in &self.groups {
            // Existing regional analogues already replicate a source. Do not count
            // them as independent observations when building a broader reference.
            if g.method.starts_with("regional_age_sex_analogue_v44") { continue; }
            let mut sex = [0; 2];
            let mut ages = [0; AGES];
            for band in &g.bands {
                sex[0] += band.male;
                sex[1] += band.female;
                if let Some(min) = band.age_min {
                    for (n, w) in ages.iter_mut().zip(split(band.male + band.female, &overlap(min, band.age_max))) {
                        *n += w;
                    }
                }
            }
            let mapped = g.opening_total - g.unclassified_opening_residents;
            b.sex.register(o, &g.unit_id, split(mapped, &sex))?;
            let known_age: u64 = ages.iter().sum();
            if known_age > 0 {
                let mapped_age = (u128::from(mapped) * u128::from(known_age) / u128::from(g.observed_total)) as u64;
                b.age.register(o, &g.unit_id, split(mapped_age, &ages))?;
            }
        }
        Ok(())
    }
}

fn band_counts(n: u64, age: Option<AgeYears>, prior: &[u64; AGES]) -> [u64; AGES] {
    let Some(age) = age else { return split(n, prior) };
    let spans = overlap(age.youngest, age.oldest);
    let supported = std::array::from_fn(|i| prior[i] * spans[i].min(5));
    if supported.iter().any(|&w| w > 0) { split(n, &supported) } else { split(n, &spans) }
}

fn report_ids() -> &'static [[CohortId; AGES]; 2] {
    static IDS: OnceLock<[[CohortId; AGES]; 2]> = OnceLock::new();
    IDS.get_or_init(|| std::array::from_fn(|s| std::array::from_fn(|i|
        CohortId::new("population_marginal", format!("{}:{}", ["m","f"][s], i * 5)).expect("fixed marginal key"))))
}

impl Population {
    /// The canonical statistical distribution is distinct from identity-bearing
    /// source cohorts held by service, named claims, and old migration records.
    pub(in crate::formal_population) fn canonical_structure(
        &self, scope: Option<&str>, clock: GameClock, needs: bool,
    ) -> Option<PopulationStructure<'_>> {
        let mut report = self.structure_for_inspection(scope, clock, needs)?;
        let Some((o, basis)) = self.opening.as_deref().and_then(|o| o.census_basis.as_ref().map(|b| (o,b))) else {
            return Some(report);
        };
        let mut named = BTreeMap::<&str, Vec<(&str, Option<&CohortId>)>>::new();
        for (person, pool) in &self.named {
            if scope.is_none_or(|s| self.pool_in_scope(pool, s)) {
                named.entry(pool).or_default().push((person, self.named_cohorts.get(person)));
            }
        }
        // Only iterate the selected pools once. Never materialize a pseudo
        // resident or replace an original cohort ID in simulation or saves.
        report.cohorts.clear();
        for (pool, &count) in self.pools.iter().filter(|(p,n)| **n != 0 && scope.is_none_or(|s| self.pool_in_scope(p, s))) {
            let age_prior = basis.age.get(o, pool);
            let sex_prior = basis.sex.get(o, pool);
            let mut cells = [[0_u64; AGES]; 2];
            let mut covered = 0;
            let mut add = |n, sex, age| {
                covered += n;
                let parts = match sex {
                    Some(CohortSex::Male) => [n,0], Some(CohortSex::Female) => [0,n],
                    None => split(n, sex_prior),
                };
                for (row, qty) in cells.iter_mut().zip(parts) {
                    if qty == 0 { continue; }
                    for (dest, assigned) in row.iter_mut().zip(band_counts(qty, age, age_prior)) {
                        *dest += assigned;
                    }
                }
            };
            for (id, def, n) in self.cohorts_in(pool) { add(n, def.sex, self.cohort_age_at(id, def, clock)); }
            // Materialized named residents are no longer in the anonymous
            // cohort row. Preserve the recorded sex and birth band if known.
            let mut observed_named = 0;
            for &(person, cohort) in named.get(pool.as_str()).into_iter().flatten() {
                let (sex, age) = if let Some((sex, born)) = crate::formal_bootstrap::historical_person_birth(person) {
                    let date = clock.current_date();
                    let age = u16::try_from(date.year - i64::from(born)).ok().map(|oldest| AgeYears {
                        youngest: oldest.saturating_sub(u16::from(date.month != 12 || date.day != 31)),
                        oldest: Some(oldest),
                    });
                    (Some(sex), age)
                } else {
                    cohort.and_then(|id| self.cohort_definitions.get(id).map(|def|
                        (def.sex, self.cohort_age_at(id, def, clock)))).unwrap_or_default()
                };
                if sex.is_some() || age.is_some() {
                    add(1, sex, age);
                    observed_named += 1;
                }
            }
            let residual = self.unclassified(pool)? + self.named_in_pool(pool).checked_sub(observed_named)?;
            add(residual, None, None);
            if covered != count || cells.iter().flatten().sum::<u64>() != count { return None; }
            for (s, row) in cells.iter().enumerate() {
                for (i, &members) in row.iter().enumerate().filter(|(_,n)| **n != 0) {
                    let low = i as u16 * 5;
                    report.cohorts.push(ResidentCohort {
                        unit_id: pool, id: &report_ids()[s][i], members,
                        sex: Some([CohortSex::Male, CohortSex::Female][s]),
                        age_years: Some(AgeYears { youngest: low, oldest: (i != AGES-1).then_some(low + 4) }),
                        provenance: CohortProvenance::ModelAllocation, evidence: None,
                    });
                }
            }
        }
        if report.cohorts.iter().map(|r| r.members).sum::<u64>() != report.population_total { return None; }
        // Named residents are a subset of this complete statistical marginal.
        // The underlying source counts/references remain available separately.
        report.cohort_residents = report.population_total;
        report.residents_with_cohort_age_and_sex = report.population_total;
        report.unclassified_residents = 0;
        Some(report)
    }
}
