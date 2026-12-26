//! Read-only projections for the player atlas. Keep each observation at its source scope.
use super::InitialWorld;
use crate::administrative::AdminId;
use std::collections::BTreeMap;

#[derive(Default)]
pub struct AtlasResidents {
    pub residents: u64,
    pub urban: Option<u64>,
    pub literacy_bp: Option<u16>,
    pub leading_group: Option<String>,
    pub allocated: bool,
    pub modelled: bool,
    pub census_only: bool,
}

#[derive(Default)]
struct Totals {
    row: AtlasResidents,
    urban: u64,
    urban_base: u64,
    literate: u128,
    literacy_base: u64,
    groups: BTreeMap<String, u128>,
}

impl Totals {
    fn record(&mut self, n: u64, total: u64, urban: Option<u64>, literacy: Option<u16>,
              groups: &BTreeMap<String, u64>, modelled: bool) {
        self.row.residents += n;
        self.row.modelled |= modelled;
        let share = |amount: u64| (u128::from(amount) * u128::from(n) + u128::from(total) / 2) / u128::from(total);
        if let Some(u) = urban {
            self.urban += share(u) as u64;
            self.urban_base += n;
        }
        if let Some(bp) = literacy {
            self.literate += u128::from(bp) * u128::from(n);
            self.literacy_base += n;
        }
        for (label, &count) in groups {
            let weight = share(count);
            if weight > 0 { *self.groups.entry(label.clone()).or_default() += weight; }
        }
    }

    fn finish(mut self) -> AtlasResidents {
        self.row.urban = (self.urban_base == self.row.residents).then_some(self.urban);
        let base = u128::from(self.literacy_base);
        self.row.literacy_bp = (base > 0).then(|| ((self.literate + base / 2) / base).min(10_000) as u16);
        self.row.leading_group = self.groups.into_iter()
            .max_by(|(a, x), (b, y)| x.cmp(y).then_with(|| b.cmp(a))).map(|(label, _)| label);
        self.row
    }
}

impl InitialWorld {
    /// The opening gazetteer is geographical only. It does not confer access to
    /// a company, a garrison or a market at the same location.
    pub fn atlas_place_district(&self, place: &str, point: [f64;2]) -> Option<AdminId> {
        self.administrative_opening.district_for_place(place, Some(point))
    }

    /// One pass over the resident ledger, not the one-district inspector per map cell.
    /// Numeric layers share the same pass. Build just one identity marginal on demand.
    pub fn atlas_residents(&self, axis: Option<&str>) -> BTreeMap<AdminId, AtlasResidents> {
        let mut rows = BTreeMap::<AdminId, Totals>::new();
        let people = self.population();
        let catalog = (axis == Some("religion")).then(super::population_lookup::culture_catalog).flatten();
        let social = |pool: &str| {
            let Some(axis) = axis else { return (BTreeMap::new(), false); };
            let (counts, modelled) = people.atlas_marginal(pool, axis);
            let Some(catalog) = catalog else { return (counts, modelled); };
            let mut names = BTreeMap::new();
            for entry in catalog.census_view(&counts, 0).rows {
                let name = entry.faith.as_deref().and_then(|id| catalog.faiths().get(id))
                    .map_or(entry.label.as_str(), |p| p.label.as_str());
                *names.entry(name.to_owned()).or_default() += entry.count;
            }
            (names, modelled)
        };
        let literacy = |pool: &str| people.ethos_social_shares(pool)[1].map(|v| v.get());
        if let Some(book) = self.administrative_market_book() {
            for (pool, center) in &book.pool_markets {
                let Some(total) = people.resident_pool(pool) else { continue; };
                if total == 0 {
                    // A pool with a known address can be empty. A missing share on a
                    // weighted projection does not establish a local population of zero.
                    if let Some(id) = book.fixed_residence_district(pool) {
                        rows.entry(id).or_default();
                    }
                    continue;
                }
                let portions = book.district_resident_portions(pool, center, total, people.named_in_pool(pool));
                if portions.is_empty() { continue; }
                let urban = if people.urban_household_pool(pool) { total } else { 0 };
                let bp = literacy(pool);
                let (groups, modelled) = social(pool);
                for (id, n) in portions {
                    let row = rows.entry(id).or_default();
                    row.row.allocated |= book.fixed_residence_district(pool) != Some(id);
                    row.record(n, total, Some(urban), bp, &groups, modelled);
                }
            }
        }
        // A unique direct census link can cover a district outside the operating
        // market book. Never copy an ancestor account into each of its children.
        let exact = self.administrative_opening.market_regions.keys().filter_map(|&id| {
            let key = self.administrative_opening.region_id(id)?;
            people.population_total(key).map(|_| (id,key))
        });
        let aliases = self.sources.district_census.iter().map(|(&id,unit)| (id,unit.as_str()));
        for (id, unit) in exact.chain(aliases) {
            if rows.contains_key(&id) { continue; }
            let Some(total) = people.population_total(unit) else { continue; };
            let mut row = Totals::default();
            row.row.census_only = true;
            for pool in people.atlas_census_pools(unit) {
                let Some(n) = people.resident_pool(pool).filter(|&n| n > 0) else { continue; };
                let (groups, modelled) = social(pool);
                row.record(n, n, people.atlas_census_urban(pool, n), literacy(pool), &groups, modelled);
            }
            if row.row.residents != total {
                row = Totals::default();
                row.row.census_only = true;
                row.row.residents = total;
            }
            rows.insert(id, row);
        }
        rows.into_iter().map(|(id, row)| (id, row.finish())).collect()
    }

    /// For a grey district, disclose the containing account separately. It is
    /// never a map value and cannot affect district statistics or band breaks.
    pub fn atlas_parent_population(&self, district: AdminId) -> Option<(&str,u64)> {
        let region = self.administrative_opening.region_id(district)?;
        let (unit, "containing_population_account") = self.district_population_scope(region).ok()?? else {return None;};
        let n = self.population.population_total(unit)?;
        let label = self.population.atlas_account_name(unit).or_else(|| {
            let mut polities=self.sources.polity_population_bindings().iter().filter(|(_,u)|u.as_str()==unit);
            let (id,_) = polities.next()?;
            if polities.next().is_some() {return None;}
            Some(self.sources.polities().get(id)?.name_zh.as_str())
        }).unwrap_or("");
        Some((label,n))
    }

    /// Includes active governments with no controlled district, which cannot
    /// be selected by clicking territory. Superseded governments are excluded.
    pub fn atlas_governments(&self) -> Vec<(String, String)> {
        let mut actors: Vec<_> = self.government_roster()
            .filter(|org| self.diplomatic_actor(&org.identity.id))
            .map(|org| (org.identity.id.clone(), org.identity.name.clone())).collect();
        actors.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        actors
    }

    /// The municipal notice is a dated market observation, never an infection estimate.
    pub fn atlas_health_notice(&self, district: AdminId) -> Option<(i64, bool)> {
        self.administrative_market_population(district)?;
        let center = &self.administrative_market_book()?.districts.get(&district)?.0;
        let health = self.macro_economy.local.get(center)?.civic_health;
        Some((health.last_day?, health.under_notice()))
    }
}
