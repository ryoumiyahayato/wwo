//! Integer marginals derived when the validated opening is loaded. Not historical
//! observations or additional residents; never serialized over the original claims.
use super::{opening::{apportion, HistoricalOpening}, profiles::Region};
use std::{collections::BTreeMap, io};

pub(super) const AGES: usize = 17;

pub(super) struct Weights<const N: usize> {
    place: BTreeMap<String, [u64; N]>,
    polity: BTreeMap<String, [u64; N]>,
    region: BTreeMap<Region, [u64; N]>,
    world: [u64; N],
}
impl<const N: usize> Default for Weights<N> {
    fn default() -> Self {
        Self { place: Default::default(), polity: Default::default(), region: Default::default(), world: [0; N] }
    }
}
fn geography<'a>(o: &'a HistoricalOpening, unit: &'a str) -> (&'a str, Option<&'a str>, Region) {
    let part = o.partitions.get(unit);
    let polity = part.map(|p| p.parent.as_str())
        .or_else(|| o.statistical_aggregates.get(unit).map(|p| p.parent.as_str())).unwrap_or(unit);
    (polity, part.and_then(|p| p.statistical_parent.as_deref()), Region::at(polity, unit))
}
impl<const N: usize> Weights<N> {
    pub(super) fn register(&mut self, o: &HistoricalOpening, unit: &str, weights: [u64; N]) -> io::Result<()> {
        if !weights.iter().any(|&n| n > 0) { return Ok(()); }
        let (root, _, region) = geography(o, unit);
        self.place.insert(unit.to_owned(), weights);
        for row in [self.polity.entry(root.to_owned()).or_insert([0; N]),
            self.region.entry(region).or_insert([0; N]), &mut self.world] {
            for (v, n) in row.iter_mut().zip(weights) {
                *v = v.checked_add(n).ok_or_else(|| crate::formal_save::invalid("population reference count overflow"))?;
            }
        }
        Ok(())
    }
    pub(super) fn get(&self, o: &HistoricalOpening, unit: &str) -> &[u64; N] {
        let (root, parent, region) = geography(o, unit);
        self.place.get(unit).or_else(|| parent.and_then(|p| self.place.get(p)))
            .or_else(|| self.polity.get(root)).or_else(|| self.region.get(&region)).unwrap_or(&self.world)
    }
}

#[derive(Default)]
pub(super) struct CensusBasis {
    pub(super) local_binary: BTreeMap<String, [[u64; 2]; 2]>,
    pub(super) sex: Weights<2>,
    pub(super) age: Weights<AGES>,
    pub(super) reading: Weights<2>,
    pub(super) residence: Weights<2>,
}
impl CensusBasis {
    pub(super) fn load(o: &HistoricalOpening) -> io::Result<Self> {
        let mut basis = Self::default();
        o.demography.index_census(o, &mut basis)?;
        o.social.index_binary(o, &mut basis)?;
        if [&basis.sex.world[..], &basis.age.world, &basis.reading.world, &basis.residence.world]
            .iter().any(|row| row.iter().all(|&n| n == 0)) {
            return Err(crate::formal_save::invalid("opening lacks a demographic reference marginal"));
        }
        Ok(basis)
    }
}

// u128 largest remainders, stable ties, no negative or missing buckets.
// Fixed-size shape; for nonzero total the caller supplies positive weights.
pub(super) fn split<const N: usize>(total: u64, weights: &[u64; N]) -> [u64; N] {
    if total == 0 { return [0; N]; }
    let mut nonzero = weights.iter().enumerate().filter(|(_,n)| **n > 0);
    if let Some((i,_)) = nonzero.next() {
        if nonzero.next().is_none() { let mut row = [0; N]; row[i] = total; return row; }
    }
    apportion(total, weights).try_into().expect("one allocation per weight")
}

// A whole five-year bin has weight 5, a single year weight 1. Terminal/open age
// absorbs its complete older tail; later projection uses actual archive weights.
pub(super) fn overlap(low: u16, high: Option<u16>) -> [u64; AGES] {
    let end = high.unwrap_or(84).max(low);
    std::array::from_fn(|i| {
        let a = (i as u16 * 5).max(low);
        let b = if i == AGES - 1 { end } else { end.min(i as u16 * 5 + 4) };
        if a <= b { u64::from(b - a) + 1 } else { 0 }
    })
}
