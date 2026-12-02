//! District extraction rights and daily physical ceilings in native market units.
use super::{invalid, MarketInputs};
use crate::administrative::AdminId;
use serde::Deserialize;
use std::{collections::{BTreeMap, BTreeSet}, io, sync::{Arc, OnceLock}};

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
    /// Geological/suitability ceiling, including undeveloped deposits.
    pub eligible_limits_milli: BTreeMap<usize, u64>,
}

impl DistrictSlots {
    /// Daily milligoods physically available at a working site, bounded by its endowment.
    pub(crate) fn supports_working_capacity(&self, good: usize, required_milli: u64) -> bool {
        self.eligible_limits_milli.get(&good).is_some_and(|&limit| limit >= required_milli)
            && self.limits.iter().any(|&(index, units)| index == good && units * 1000. >= required_milli as f64)
    }
}

pub(crate) struct ResourceOpening {
    pub districts: BTreeMap<AdminId, Arc<DistrictSlots>>,
    pub census_regions: std::collections::BTreeSet<String>,
    pub by_region: BTreeMap<String, AdminId>,
}

impl ResourceOpening {
    pub fn load(catalog: &MarketInputs, registry: &BTreeMap<String, AdminId>) -> io::Result<Self> {
        static DATA: OnceLock<io::Result<Opening>> = OnceLock::new();
        let data = DATA.get_or_init(|| Ok(serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/district_resources_1900.json"
        ))?)).as_ref().map_err(|error| io::Error::new(error.kind(), error))?;
        if data.date != crate::formal_bootstrap::START_DATE {
            return Err(invalid("resource opening date differs"));
        }
        let ids: BTreeSet<_> = registry.values().copied().collect();
        let mut sites = BTreeMap::<_, BTreeMap<_, f64>>::new();
        for (district, good, source) in &data.sites {
            if !ids.contains(district) || source.is_empty() {
                return Err(invalid("invalid mineral district or source"));
            }
            let cap = *data
                .site_daily_limits
                .get(good)
                .ok_or_else(|| invalid("unknown extraction ceiling"))?;
            if !cap.is_finite() || cap <= 0. {
                return Err(invalid("invalid extraction ceiling"));
            }
            // Multiple sources for a deposit describe one slot per district and commodity.
            sites.entry(*district).or_default().insert(good.as_str(), cap);
        }
        let calibration = crate::resource_geography::endowments::calibration();
        let district_bindings: BTreeSet<_> = data.districts.iter().map(|r| (r.0, r.1.as_str())).collect();
        let mut minerals_by_district = BTreeMap::<_, Vec<_>>::new();
        for row in &calibration.minerals {
            let id = AdminId::from_pixel(row.admin_id).ok_or_else(|| invalid("invalid calibrated district"))?;
            if !ids.contains(&id) || !catalog.indexes.contains_key(&row.commodity_id)
                || row.capacity_ceiling_milli == 0 || row.available_1900_bp > 10000
                || row.opening_output_milli != 0 || row.source.is_empty()
                || !district_bindings.contains(&(id, row.market_polity.as_str()))
            { return Err(invalid("invalid calibrated resource binding")); }
            let cap = row.capacity_ceiling_milli * u64::from(row.available_1900_bp) / 10000;
            // Explicit historical calibration can also close a legacy occurrence
            // that was incorrectly treated as a working mine. Eligibility is
            // retained separately below; this never allocates opening output.
            sites.entry(id).or_default().insert(row.commodity_id.as_str(), cap as f64 / 1000.);
            minerals_by_district.entry(id).or_default().push(row);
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
        for &(id, ref polity, lon, lat, crops, forest, pasture, coast) in &data.districts {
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
            let mut eligible_limits_milli: BTreeMap<_, _> = quantities.iter()
                .filter_map(|(good, cap)| catalog.indexes.get(*good).map(|&i| (i, (cap * 1000.).round() as u64)))
                .collect();
            for row in minerals_by_district.get(&id).into_iter().flatten() {
                let good = catalog.indexes[&row.commodity_id];
                let limit = eligible_limits_milli.entry(good).or_default();
                *limit = (*limit).max(row.capacity_ceiling_milli);
            }
            let renewable = crate::resource_geography::endowments::renewable_limits(
                id.index() as u16, (lon * 1000.).round() as i32,
                (lat * 1000.).round() as i32,
                [crops, forest, pasture, coast].map(|area| (area * 100.).round() as u64),
            );
            for (good, (potential, available)) in renewable {
                let index = *catalog.indexes.get(good).ok_or_else(|| invalid("unregistered renewable"))?;
                *eligible_limits_milli.entry(index).or_default() += potential;
                *quantities.entry(good).or_default() += available as f64 / 1000.;
            }
            let limits = quantities
                .into_iter()
                .filter(|(_, cap)| *cap > 0.)
                .map(|(good, cap)| {
                    catalog
                        .indexes
                        .get(good)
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
                        polity: calibration.market_aliases.get(polity).unwrap_or(polity).clone(),
                        parent: parents.remove(&id),
                        point: [lon, lat],
                        land: (crops + forest + pasture + coast).max(if limits.is_empty() {
                            0.
                        } else {
                            1.
                        }),
                        limits,
                        eligible_limits_milli,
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
        for (pool, &id) in &data.census_districts {
            if !slots.contains_key(&id) || by_region.insert(pool.clone(), id).is_some() {
                return Err(invalid("invalid census district resource binding"));
            }
        }
        Ok(Self {
            districts: slots,
            census_regions: data.census_regions.keys().cloned().collect(),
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
    non_extractive_hours: f64,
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
        // Known residents supply only their own district, including districts
        // without resource slots. Only genuinely unlocated labor is distributed
        // across productive unpartitioned land.
        let recorded = census.values().copied().sum::<u64>();
        let remaining = annual_hours.saturating_sub(recorded) as f64 * share;
        let land: f64 = slots
            .districts
            .iter()
            .filter(|s| !census.contains_key(&s.id))
            .map(|s| s.land)
            .sum();
        let unpartitioned = slots.districts.iter()
            .filter(|s| !census.contains_key(&s.id)).count();
        let mut without_resources = census.clone();
        let mut unlocated_available = slots.districts.is_empty() && census.is_empty();
        let weights = slots
            .districts
            .iter()
            .map(|slot| {
                let known_hours = without_resources.remove(&slot.id);
                if !available(slot.id) {
                    return 0.;
                }
                unlocated_available = true;
                known_hours.map_or_else(
                    || {
                        if land > 0. {
                            remaining * (slot.land / land)
                        } else if unpartitioned > 0 {
                            remaining / unpartitioned as f64
                        } else {
                            0.
                        }
                    },
                    |h| h as f64 * share,
                )
            })
            .collect();
        let non_extractive_hours = without_resources.into_iter()
            .map(|(id, hours)| {
                if available(id) {
                    unlocated_available = true;
                    hours as f64 * share
                } else { 0. }
            }).sum::<f64>();
        Self {
            slots: Arc::clone(slots),
            hours: weights,
            // Missing extraction rights do not close ordinary workshops, but
            // their located workforce is still subject to the district contest.
            non_extractive_hours: non_extractive_hours
                + if unpartitioned == 0 && unlocated_available { remaining } else { 0. },
            used: BTreeMap::new(),
        }
    }

    pub fn available_labor_hours(&self) -> f64 {
        self.hours.iter().sum::<f64>() + self.non_extractive_hours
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unlocated_labor_remains_available_to_non_extractive_work() {
        let day = ResourceDay::new(&Arc::default(), 3_650, 1. / 365., &BTreeMap::new(), |_| true);
        assert_eq!(day.available_labor_hours(), 10.);
        assert_eq!(day.capacity(0, 1., None), 0.);
    }

    #[test]
    fn contested_census_without_resource_slots_is_not_unlocated_or_redistributed() {
        let extraction = AdminId::from_pixel(1).unwrap();
        let external = AdminId::from_pixel(2).unwrap();
        let slots = Arc::new(Catchment::from(vec![Arc::new(DistrictSlots {
            id: extraction, polity: "fixture".into(), parent: None, point: [0., 0.],
            land: 1., limits: vec![(0, 1_000.)], eligible_limits_milli: BTreeMap::new(),
        })]));

        // Ten located extraction hours, twenty located workshop hours, and
        // five genuinely unlocated hours. Contest closes only the twenty.
        let census = BTreeMap::from([(extraction, 3_650), (external, 7_300)]);
        let open = ResourceDay::new(&slots, 12_775, 1. / 365., &census, |_| true);
        assert_eq!(open.available_labor_hours(), 35.);
        assert_eq!(open.capacity(0, 1., None), 10.);
        let closed = ResourceDay::new(&slots, 12_775, 1. / 365., &census, |id| id != external);
        assert_eq!(closed.available_labor_hours(), 15.);
        assert_eq!(closed.capacity(0, 1., None), 10.);

        // Without a census for the resource district, only the five unlocated
        // hours may move there; the twenty contested hours cannot be reassigned.
        let census = BTreeMap::from([(external, 7_300)]);
        let closed = ResourceDay::new(&slots, 9_125, 1. / 365., &census, |id| id != external);
        assert_eq!(closed.available_labor_hours(), 5.);
        assert_eq!(closed.capacity(0, 1., None), 5.);
        let closed = ResourceDay::new(&Arc::default(), 7_300, 1. / 365., &census, |_| false);
        assert_eq!(closed.available_labor_hours(), 0.);
        // Known workshops are all closed: the five unlocated hours have no
        // operating district, even though this market has no extraction slots.
        let closed = ResourceDay::new(&Arc::default(), 9_125, 1. / 365., &census, |_| false);
        assert_eq!(closed.available_labor_hours(), 0.);
    }

    #[test]
    fn calibrated_geology_is_not_opening_output_or_unlimited_extraction() {
        let catalog = MarketInputs::load(BTreeMap::new()).unwrap();
        let registry = serde_json::from_str(include_str!("../../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let opening = ResourceOpening::load(&catalog, &registry).unwrap();
        for row in &crate::resource_geography::endowments::calibration().minerals {
            let id = AdminId::from_pixel(row.admin_id).unwrap();
            let good = catalog.indexes[&row.commodity_id];
            let slot = &opening.districts[&id];
            assert!(slot.eligible_limits_milli[&good] >= row.capacity_ceiling_milli);
            assert_eq!(slot.supports_working_capacity(good, 1), row.available_1900_bp > 0);
            assert!(!slot.supports_working_capacity(good, slot.eligible_limits_milli[&good] + 1));
            let catchment = Arc::new(Catchment::from(vec![Arc::clone(slot)]));
            assert_eq!(catchment.produces(good),row.available_1900_bp > 0,"{} supplier eligibility",row.name);
            let mut idle = ResourceDay::new(&catchment, 0, 1., &BTreeMap::new(), |_| true);
            assert_eq!(idle.extract(good, 100., 1., None),0.);
            let mut staffed = ResourceDay::new(&catchment, 10, 1., &BTreeMap::new(), |_| true);
            let expected = if row.available_1900_bp == 0 {0.} else {10.};
            assert_eq!(staffed.extract(good, 100., 1., None),expected,"{}",row.name);
            assert_eq!(staffed.extract(good, 100., 1., None),0.);
            let mut closed = ResourceDay::new(&catchment, 1000, 1., &BTreeMap::new(), |_| false);
            assert_eq!(closed.extract(good, 100., 1., None),0.);
        }
    }
    #[test]
    fn export_resource_capacities_on_request() {
        let catalog = MarketInputs::load(BTreeMap::new()).unwrap();
        let registry = serde_json::from_str(include_str!("../../../../data/world_map/historical/admin_id_registry.json")).unwrap();
        let opening = ResourceOpening::load(&catalog,&registry).unwrap();
        let rows: Vec<_> = opening.districts.values().map(|slot| {
            let eligible: BTreeMap<_,_> = slot.eligible_limits_milli.iter().map(|(&i,&cap)| (catalog.commodities[i].commodity_id.as_str(),cap)).collect();
            let available: BTreeMap<_,_> = slot.limits.iter().map(|&(i,cap)| (catalog.commodities[i].commodity_id.as_str(),(cap*1000.).round() as u64)).collect();
            for (good,cap) in &available { assert!(*cap <= eligible[good], "{} {good}",slot.id.index()); }
            serde_json::json!({"admin_id":slot.id.index(),"market_polity":slot.polity,"point":slot.point,
                "eligible_milli":eligible,"available_milli":available})
        }).collect();
        assert_eq!(rows.len(),8722);
        if let Ok(path) = std::env::var("WWO_RESOURCE_AUDIT_PATH") {
            std::fs::write(path,serde_json::to_vec(&rows).unwrap()).unwrap();
        }
    }

}
