use super::*;
use crate::formal_population::{canonical::{CensusBasis, split}, opening::apportion};

const LABELS: [[&str; 2]; 2] = [["农村","城市"], ["文盲","识字"]];

fn residence(label: &str) -> Option<bool> {
    match label {
        "城市" | "Urban" | "Census cities" => Some(true),
        "农村" | "Rural" | "Outside census cities" | "dispersed_countryside" => Some(false),
        // A settlement size is not a legal urban classification. Keep this
        // share in the residual, allocated by observed regional urban shares.
        _ => None,
    }
}

fn pair(d: usize, row: &OpeningSocialDistribution) -> [u64;2] {
    let mut result = [0;2];
    for (label, &n) in &row.counts {
        if let Some(yes) = if d == 0 { residence(label) } else { literacy_category(label) } {
            result[usize::from(yes)] += n;
        }
    }
    result
}

impl OpeningSocial {
    pub(in crate::formal_population) fn index_binary(&self, o: &HistoricalOpening, basis: &mut CensusBasis) -> io::Result<()> {
        for (id, region) in &self.regions {
            for (d, key) in ["residence", "literacy"].into_iter().enumerate() {
                let Some(row) = region.marginal_distributions.get(key) else { continue; };
                let weights = pair(d, row);
                let index = if d == 0 { &mut basis.residence } else { &mut basis.reading };
                index.register(o, id, weights)?;
            }
        }
        // Keep local integer observations, including a statistical aggregate
        // with no leaf data: assign each column across the remaining member
        // capacity so that both the aggregate and each leaf still balance.
        for (id, region) in &self.regions {
            for (d,key) in ["residence","literacy"].into_iter().enumerate() {
                let Some(row) = region.marginal_distributions.get(key) else { continue; };
                let cols = pair(d,row);
                let members = o.statistical_aggregates.get(id).map_or(std::slice::from_ref(id), |s| s.members.as_slice());
                let mut rooms: Vec<u64> = members.iter().map(|id| o.estimates[id].population_value).collect();
                for (col, amount) in cols.into_iter().enumerate().filter(|(_,n)| *n != 0) {
                    if amount > rooms.iter().sum::<u64>() {
                        return Err(invalid("resident classification exceeds its observation's scope"));
                    }
                    let shares = apportion(amount, &rooms);
                    for ((member, room), n) in members.iter().zip(&mut rooms).zip(shares) {
                        *room -= n;
                        basis.local_binary.entry(member.clone()).or_default()[d][col] = n;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Population {
    // d=0 residence; d=1 literacy. Always independent marginals. No class,
    // religion or named identity is inferred from a schooling or residence row.
    fn opening_binary_quota(&self, pool: &str, n: u64, d: usize) -> Option<([u64;2], u64)> {
        let o = self.opening.as_deref()?;
        let b = o.census_basis.as_ref()?;
        if n == 0 { return Some(([0,0],0)); }
        let observed = b.local_binary.get(pool).map_or([0,0], |r| r[d]);
        let initial = o.estimate(pool).map_or(n, |e| e.population_value).max(observed.iter().sum());
        let prior = if d == 0 { b.residence.get(o, pool) } else { b.reading.get(o,pool) };
        let unknown = initial - observed.iter().sum::<u64>();
        let weights = if d == 0 && self.household_profile(pool).1 { &[0,1] } else { prior };
        let extra = split(unknown, weights);
        let original = [observed[0]+extra[0],observed[1]+extra[1]];
        let parts = if initial == n { original }
            else if initial == 0 { split(n,weights) } else { split(n,&original) };
        // Movement, proportional shares and remaining household members are not
        // additional census observations.
        let assigned = if initial == n && !o.partitions.get(pool).is_some_and(|p| p.statistical_parent.as_ref().is_some_and(|s|{
            o.social.regions.get(s).is_some_and(|r| r.marginal_distributions.contains_key(["residence","literacy"][d]))
        })) { observed.iter().sum() } else { 0 };
        Some((parts, n - assigned))
    }

    pub(super) fn canonical_binary(&self, pool: &str, n: u64, d: usize) -> Option<([u64;2],u64)> {
        let (opening, allocated) = self.opening_binary_quota(pool, n, d)?;
        if d == 0 { return Some((opening, allocated)); }
        let Some(live) = self.history.mobile_social.get(pool).and_then(|m| m.get("literacy")) else {
            return Some((opening, allocated));
        };
        let mut known = [0;2];
        for (label,&count) in live.values().flat_map(BTreeMap::iter) {
            if let Some(yes) = literacy_category(label) { known[usize::from(yes)] += count; }
        }
        let total = known.iter().sum::<u64>();
        if total > n { return Some((split(n,&known), n)); }
        let extra = split(n-total,&opening);
        Some(([known[0]+extra[0], known[1]+extra[1]], n))
    }

    pub(super) fn sync_resident_literacy(&mut self, pool: &str) {
        let n = self.resident_pool(pool).unwrap_or(0);
        let Some((counts,_)) = self.canonical_binary(pool,n,1) else { return };
        if let Some(p) = self.history.mobile_social.get_mut(pool) {
            p.insert("literacy".into(), reading_classes(counts));
        }
    }

    pub(super) fn canonical_social_binary<'a>(&'a self, unit: Option<&str>, total: u64,
        dimensions: &mut BTreeMap<&'a str,SocialDimension<'a>>) -> Option<()> {
        if self.opening.as_deref().is_none_or(|o| o.census_basis.is_none()) { return Some(()); }
        let mut totals = [[0u64;2];2];
        let mut allocated = [0u64;2];
        for (pool,&n) in self.pools.iter().filter(|(p,n)| **n != 0 && unit.is_none_or(|s| self.pool_in_scope(p,s))) {
            for d in 0..2 {
                let (counts, extra) = self.canonical_binary(pool,n,d)?;
                for (bucket,v) in totals[d].iter_mut().zip(counts) { *bucket += v; }
                allocated[d] += extra;
            }
        }
        for (d,key) in ["residence","literacy"].into_iter().enumerate() {
            if totals[d].iter().sum::<u64>() != total { return None; }
            let dim = dimensions.get_mut(key)?;
            dim.assigned_residents = total;
            dim.unknown_residents = 0;
            dim.modelled_residents = allocated[d];
            dim.by_classification.clear();
            dim.by_classification.insert(key, LABELS[d].into_iter().zip(totals[d]).filter(|(_,n)| *n!=0).collect());
        }
        Some(())
    }

    pub(super) fn binary_ethos_shares(&self, pool: &str) -> Option<[Option<crate::formal_population::ethos::Bp>;2]> {
        let n = self.resident_pool(pool).filter(|n| *n > 0)?;
        Some([0,1].map(|d| self.canonical_binary(pool,n,d).and_then(|(c,_)| crate::formal_population::ethos::Bp::share(c[1],n))))
    }

    pub(super) fn opening_reading_classes(&self, pool: &str, n: u64) -> Option<MobileClasses> {
        self.opening_binary_quota(pool,n,1).map(|(counts,_)| reading_classes(counts))
    }
}

fn reading_classes(counts: [u64;2]) -> MobileClasses {
    let counts: BTreeMap<_,_> = LABELS[1].into_iter().zip(counts).filter(|(_,n)| *n>0).map(|(s,n)|(s.to_owned(),n)).collect();
    if counts.is_empty() { MobileClasses::new() } else { BTreeMap::from([("literacy".into(),counts)]) }
}
