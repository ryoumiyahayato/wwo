//! District extraction rights and daily physical ceilings in native market units.
use super::{invalid, MarketInputs};
use crate::administrative::AdminId;
use serde::Deserialize;
use std::{collections::BTreeMap, io, sync::Arc};

#[derive(Deserialize)]
struct Opening {
    date: String,
    districts: Vec<(AdminId, String, f64, f64, f64, f64, f64, f64)>,
    census_regions: BTreeMap<String, Vec<AdminId>>,
    census_districts: BTreeMap<String, AdminId>,
    sites: Vec<(AdminId, String, String)>,
    site_daily_limits: BTreeMap<String, f64>,
}

pub(crate) struct DistrictSlots {
    pub id: AdminId,
    pub polity: String,
    pub parent: Option<Arc<str>>,
    pub point: [f64; 2],
    land: f64,
    limits: Vec<(usize, f64)>,
}

pub(crate) struct ResourceOpening {
    pub districts: BTreeMap<AdminId, Arc<DistrictSlots>>,
    pub census_regions: std::collections::BTreeSet<String>,
    pub by_region: BTreeMap<String, AdminId>,
}

impl ResourceOpening {
    pub fn load(catalog: &MarketInputs, registry: &BTreeMap<String, AdminId>) -> io::Result<Self> {
        let data: Opening = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/district_resources_1900.json"
        ))?;
        if data.date != crate::formal_bootstrap::START_DATE {
            return Err(invalid("resource opening date differs"));
        }
        let ids: std::collections::BTreeSet<_> = registry.values().copied().collect();
        let mut sites = BTreeMap::<_, BTreeMap<_, f64>>::new();
        for (district, good, source) in data.sites {
            if !ids.contains(&district) || source.is_empty() {
                return Err(invalid("invalid mineral district or source"));
            }
            let cap = *data
                .site_daily_limits
                .get(&good)
                .ok_or_else(|| invalid("unknown extraction ceiling"))?;
            if !cap.is_finite() || cap <= 0. {
                return Err(invalid("invalid extraction ceiling"));
            }
            // Multiple sources for a deposit describe one slot per district and commodity.
            sites.entry(district).or_default().insert(good, cap);
        }
        let mut parents = BTreeMap::new();
        for (region, children) in &data.census_regions {
            let parent = Arc::<str>::from(region.as_str());
            for id in children {
                if !ids.contains(id) || parents.insert(*id, parent.clone()).is_some() {
                    return Err(invalid("invalid resource district census parent"));
                }
            }
        }
        let mut slots = BTreeMap::new();
        for (id, polity, lon, lat, crops, forest, pasture, coast) in data.districts {
            if !ids.contains(&id)
                || !(-180. ..=180.).contains(&lon)
                || !(-90. ..=90.).contains(&lat)
                || [crops, forest, pasture, coast]
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.)
            {
                return Err(invalid("invalid district resource areas"));
            }
            let mut quantities = sites.remove(&id).unwrap_or_default();
            let mut grant = |good: &str, cap: f64| {
                if cap > 0. {
                    *quantities.entry(good.into()).or_default() += cap;
                }
            };
            let latitude = lat.abs();
            // Cultivated area bounds the crop mix. These are scenario yields in catalogue units per day.
            if latitude < 67. {
                if latitude > 23. {
                    grant("wheat", crops * 0.32);
                }
                if latitude > 34. {
                    grant("rye", crops * 0.12);
                }
                if latitude > 18. {
                    grant("potatoes", crops * 1.2);
                }
                if latitude < 48. {
                    grant("maize", crops * 0.38);
                }
                if latitude < 43. {
                    grant(
                        "rice",
                        crops * if lon > 60. && lon < 150. { 0.85 } else { 0.15 },
                    );
                }
                grant("pulses", crops * 0.12);
                grant("oilseeds", crops * 0.15);
                grant("sugar", crops * if latitude < 35. { 0.48 } else { 0.12 });
                if latitude < 40. {
                    grant("raw_cotton", crops * 0.09);
                    grant("tobacco", crops * 0.045);
                }
                if latitude < 42. && (65. ..145.).contains(&lon) {
                    grant("raw_silk", crops * 0.012);
                }
                if latitude < 32. && (60. ..130.).contains(&lon) {
                    grant("jute", crops * 0.075);
                    grant("tea", crops * 0.045);
                }
                if latitude < 24. {
                    grant("coffee", crops * 0.075);
                }
                if latitude < 16. {
                    grant("cocoa", crops * 0.04);
                    grant("natural_rubber", forest * 0.004);
                }
            }
            grant("timber", forest * 0.22);
            grant("livestock", pasture * 0.016);
            grant("wool", pasture * 0.045);
            grant("fish", coast * 3.);
            if latitude < 45. {
                grant("salt", coast * 3.);
            }
            let limits = quantities
                .into_iter()
                .map(|(good, cap)| {
                    catalog
                        .indexes
                        .get(&good)
                        .copied()
                        .map(|index| (index, cap))
                        .ok_or_else(|| invalid(format!("unknown resource {good}")))
                })
                .collect::<io::Result<Vec<_>>>()?;
            if slots
                .insert(
                    id,
                    Arc::new(DistrictSlots {
                        id,
                        polity,
                        parent: parents.remove(&id),
                        point: [lon, lat],
                        land: (crops + forest + pasture + coast).max(if limits.is_empty() {
                            0.
                        } else {
                            1.
                        }),
                        limits,
                    }),
                )
                .is_some()
            {
                return Err(invalid("duplicate district resource opening"));
            }
        }
        if !sites.is_empty() {
            return Err(invalid("mineral sites lack district geography"));
        }
        let mut by_region: BTreeMap<_, _> = registry
            .iter()
            .filter(|(_, id)| slots.contains_key(id))
            .map(|(region, id)| (region.clone(), *id))
            .collect();
        for (pool, id) in data.census_districts {
            if !slots.contains_key(&id) || by_region.insert(pool, id).is_some() {
                return Err(invalid("invalid census district resource binding"));
            }
        }
        Ok(Self {
            districts: slots,
            census_regions: data.census_regions.into_keys().collect(),
            by_region,
        })
    }
}

#[derive(Default)]
pub(crate) struct Catchment {
    pub districts: Vec<Arc<DistrictSlots>>,
    by_good: BTreeMap<usize, Vec<(usize, f64)>>,
}
pub(crate) type CatchmentSlots = Arc<Catchment>;

impl Catchment {
    pub fn produces(&self, good: usize) -> bool {
        self.by_good.contains_key(&good)
    }
}

impl From<Vec<Arc<DistrictSlots>>> for Catchment {
    fn from(districts: Vec<Arc<DistrictSlots>>) -> Self {
        let mut by_good = BTreeMap::<_, Vec<_>>::new();
        for (i, slot) in districts.iter().enumerate() {
            for &(good, cap) in &slot.limits {
                by_good.entry(good).or_default().push((i, cap));
            }
        }
        Self { districts, by_good }
    }
}

#[derive(Clone)]
pub(crate) struct ResourceDay {
    slots: CatchmentSlots,
    hours: Vec<f64>,
    used: BTreeMap<(AdminId, usize), f64>,
}

impl ResourceDay {
    pub fn new(
        slots: &CatchmentSlots,
        annual_hours: u64,
        share: f64,
        census: &BTreeMap<AdminId, u64>,
        available: impl Fn(AdminId) -> bool,
    ) -> Self {
        // Known resident pools supply their own district. Allocate the remaining
        // catchment workforce across productive unpartitioned land.
        let recorded = slots
            .districts
            .iter()
            .filter_map(|s| census.get(&s.id))
            .sum::<u64>();
        let remaining = annual_hours.saturating_sub(recorded) as f64 * share;
        let land: f64 = slots
            .districts
            .iter()
            .filter(|s| !census.contains_key(&s.id))
            .map(|s| s.land)
            .sum();
        let weights = slots
            .districts
            .iter()
            .map(|slot| {
                if !available(slot.id) {
                    return 0.;
                }
                census.get(&slot.id).map_or_else(
                    || {
                        if land > 0. {
                            remaining * (slot.land / land)
                        } else {
                            0.
                        }
                    },
                    |&h| h as f64 * share,
                )
            })
            .collect();
        Self {
            slots: Arc::clone(slots),
            hours: weights,
            used: BTreeMap::new(),
        }
    }

    fn remaining(&self, i: usize, cap: f64, good: usize, hours_per_unit: f64) -> f64 {
        (cap - self
            .used
            .get(&(self.slots.districts[i].id, good))
            .copied()
            .unwrap_or(0.))
        .max(0.)
        .min(self.hours[i] / hours_per_unit)
    }

    pub fn capacity(&self, good: usize, hours_per_unit: f64, district: Option<AdminId>) -> f64 {
        self.slots
            .by_good
            .get(&good)
            .into_iter()
            .flatten()
            .filter(|&&(i, _)| district.is_none_or(|id| self.slots.districts[i].id == id))
            .map(|&(i, cap)| self.remaining(i, cap, good, hours_per_unit))
            .sum()
    }

    pub fn extract(
        &mut self,
        good: usize,
        requested: f64,
        hours_per_unit: f64,
        district: Option<AdminId>,
    ) -> f64 {
        let mut left = requested;
        let Some(entries) = self.slots.by_good.get(&good) else {
            return 0.;
        };
        for &(i, cap) in entries {
            let id = self.slots.districts[i].id;
            if district.is_some_and(|wanted| wanted != id) {
                continue;
            }
            let units = left.min(self.remaining(i, cap, good, hours_per_unit));
            if units > 0. {
                *self.used.entry((id, good)).or_default() += units;
                self.hours[i] = (self.hours[i] - units * hours_per_unit).max(0.);
                left -= units;
                if left <= 0. {
                    break;
                }
            }
        }
        requested - left
    }
}
