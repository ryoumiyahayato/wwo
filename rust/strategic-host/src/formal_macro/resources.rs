//! District extraction rights and daily physical ceilings in native market units.
use super::{invalid, MarketInputs};
use crate::administrative::AdminId;
use crate::l0_seasons::{crop_day, CropDay};
use serde::Deserialize;
use std::{collections::{BTreeMap, BTreeSet}, io, sync::{Arc, OnceLock}};
mod rubber;

#[derive(Deserialize)]
struct Opening {
    date: String,
    districts: Vec<(AdminId, String, f64, f64, f64, f64, f64, f64)>,
    census_regions: BTreeMap<String, Vec<AdminId>>,
    census_districts: BTreeMap<String, AdminId>,
    sites: Vec<(AdminId, String, String)>,
    site_daily_limits: BTreeMap<String, f64>,
}

#[derive(Clone, Copy)]
struct DailyLimit {
    base: f64,
    crop: bool,
    uses_cropland: bool,
    renewable: RenewableSeason,
}

#[derive(Clone, Copy)]
enum RenewableSeason {
    Steady,
    Shearing,
    Woodland,
    CoastalLanding,
}

#[derive(Clone, Copy)]
struct RenewableDay {
    shearing: f64,
    woodland: f64,
    coastal_landing: f64,
}

impl RenewableDay {
    fn new(day: i64, latitude: f64) -> Self {
        use crate::calendar::{date_at_day, month_length};
        use crate::l0_seasons::{navigation, Waterway};
        let (year, month, _) = date_at_day(day);
        let local = |m: u32| if latitude < 0. { (m + 5) % 12 + 1 } else { m };
        let local_month = local(month);
        let year = year.rem_euclid(400) as i32;
        let days_in = |set: &[u32]| -> f64 {
            (1..=12).filter(|&m| set.contains(&local(m)))
                .map(|m| f64::from(month_length(year, m))).sum()
        };
        let shearing = if latitude.abs() < 23.5 { 1. }
            else if (3..=6).contains(&local_month) {
                f64::from(337 + month_length(year, 2)) / days_in(&[3, 4, 5, 6])
            } else { 0. };
        // Cold sites can haul part of their spring timber on winter roads.
        // Move the same calendar-weighted allowance; do not create an annual bonus.
        let woodland = if latitude.abs() < 45. { 1. } else {
            match local_month {
                3..=5 => 0.75,
                12 | 1 | 2 => 1. + 0.25 * days_in(&[3, 4, 5]) / days_in(&[12, 1, 2]),
                _ => 1.,
            }
        };
        let coastal_landing = f64::from(navigation(day, latitude, Waterway::Port).capacity_bp) / 10_000.;
        Self { shearing, woodland, coastal_landing }
    }

    fn factor(self, resource: RenewableSeason) -> f64 {
        match resource {
            RenewableSeason::Steady => 1.,
            RenewableSeason::Shearing => self.shearing,
            RenewableSeason::Woodland => self.woodland,
            RenewableSeason::CoastalLanding => self.coastal_landing,
        }
    }
}

pub(crate) struct DistrictSlots {
    pub id: AdminId,
    pub polity: String,
    pub parent: Option<Arc<str>>,
    pub point: [f64; 2],
    pub(crate) land: f64,
    cropland_m2: u64,
    limits: Vec<(usize, DailyLimit)>,
    pub(crate) sea_salt_milli: u64,
    sugar_crop: DailyLimit,
    natural_crop_factor: f64,
    /// Geological/suitability ceiling, including undeveloped deposits.
    pub eligible_limits_milli: BTreeMap<usize, u64>,
}

/// Pure physical/geographic crop multiplier derived from embedded terrain, soil,
/// moisture, desert and permafrost observations. Missing values stay neutral.
fn natural_crop_factor(traits: Option<&crate::resource_geography::DistrictNaturalTraits>) -> f64 {
    let Some(t) = traits else { return 1.0 };
    let finite_unit = |opt: Option<f64>| opt.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
    let soil = finite_unit(t.soil_fertility_index)
        .map_or(1.0, |v| (0.55 + 0.90 * v).clamp(0.55, 1.45));
    let moisture = match (
        finite_unit(t.water_availability_index),
        t.annual_precipitation_mm.filter(|v| v.is_finite()),
    ) {
        (Some(w), Some(mm)) => {
            let base = (0.50 + 0.85 * w).clamp(0.50, 1.35);
            let arid_penalty = if mm < 250.0 { 0.75 + 0.25 * (mm.max(0.0) / 250.0) } else { 1.0 };
            base * arid_penalty
        }
        (Some(w), None) => (0.50 + 0.85 * w).clamp(0.50, 1.35),
        (None, Some(mm)) => (0.50 + 0.65 * (mm.max(0.0) / 1000.0).min(1.0)).clamp(0.50, 1.15),
        (None, None) => 1.0,
    };
    let desert = finite_unit(t.desert_fraction)
        .map_or(1.0, |v| (1.0 - 0.70 * v).clamp(0.30, 1.0));
    let permafrost = finite_unit(t.permafrost_fraction)
        .map_or(1.0, |v| (1.0 - 0.80 * v).clamp(0.20, 1.0));
    (soil * moisture * desert * permafrost).clamp(0.15, 1.50)
}

impl DistrictSlots {
    pub(crate) fn combine_area(&self) -> bool { self.cropland_m2 >= 200_000 }
    pub(crate) fn strip_grams(&self,crop:CropDay)->u32 {
        (self.natural_crop_factor*f64::from(crop.output_bp)*100./365.).ceil() as u32
    }
    pub(crate) fn surveyed_ceiling_kg(&self,good:usize,crop:CropDay) -> u32 {
        if crop.yield_bp == 0 || crop.output_bp == 0 {return 0;}
        let Some((_,base,_)) = self.annual_slots().find(|&(i,_,c)| i == good && c) else {return 0;};
        let plot = base.min(40. / 365.) * self.natural_crop_factor * f64::from(crop.output_bp) / 10.;
        let loss = (10_000. / f64::from(crop.yield_bp) - 1.).max(0.);
        let recoverable = match crop.shock {
            crate::l0_seasons::Shock::Flood => plot * loss / 3.,
            crate::l0_seasons::Shock::Drought | crate::l0_seasons::Shock::WeakMonsoon =>
                (base*self.natural_crop_factor*f64::from(crop.output_bp)/10.*loss).min((8_000_f64/57.).ceil()),
            _ => 0.,
        };
        // The steepest release of a declining term is ceil(2Q/(span+1)).
        (plot+recoverable+(16_000_f64/113.).ceil()*(f64::from(crop.yield_bp)/10_000.).min(1.)).ceil() as u32
    }
    pub(crate) fn undeveloped_milli(&self, good: usize) -> u64 {
        let opening = self.limits.iter().find(|(g, _)| *g == good)
            .map_or(0, |(_, limit)| (limit.base * 1000.).round() as u64);
        self.eligible_limits_milli.get(&good).copied().unwrap_or(0).saturating_sub(opening)
    }

    pub(crate) fn annual_slots(&self) -> impl Iterator<Item=(usize, f64, bool)> + '_ {
        self.limits.iter().map(|&(i, cap)| (i, cap.base, cap.crop))
    }

    pub(crate) fn crop_day(&self, day: i64) -> Option<CropDay> {
        (self.limits.iter().any(|(_, limit)| limit.crop)
            || (self.sugar_crop.crop && self.sugar_crop.base > 0.)).then(|| crop_day(day, self.point))
    }

    #[cfg(test)]
    pub(crate) fn supports_sugar_crop(&self, sugar_milli: u64) -> bool {
        self.sugar_crop.crop
            && self.sugar_crop.base * 1000. >= sugar_milli as f64 * super::local::SUGAR_CROP_TONNES
    }

    /// Daily milligoods physically available at a working site, bounded by its endowment.
    pub(crate) fn supports_working_capacity(&self, good: usize, required_milli: u64) -> bool {
        self.eligible_limits_milli.get(&good).is_some_and(|&limit| limit >= required_milli)
            && self.limits.iter().any(|&(index, limit)| index == good && limit.base * 1000. >= required_milli as f64)
    }
}

pub(crate) struct ResourceOpening {
    pub districts: BTreeMap<AdminId, Arc<DistrictSlots>>,
    pub census_regions: std::collections::BTreeSet<String>,
    pub by_region: BTreeMap<String, AdminId>,
}

impl ResourceOpening {
    pub fn load(catalog: &MarketInputs, registry: &BTreeMap<String, AdminId>) -> io::Result<Self> {
        Self::load_with_area_rollback(catalog, registry, &BTreeSet::new())
    }

    pub(crate) fn load_with_area_rollback(catalog: &MarketInputs, registry: &BTreeMap<String, AdminId>,
        historical_zero_areas: &BTreeSet<AdminId>,
    ) -> io::Result<Self> {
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
            let [crops, forest, pasture, coast] = if historical_zero_areas.contains(&id) {
                [0.; 4]
            } else {
                [crops, forest, pasture, coast]
            };
            let has_land = |good| crate::resource_geography::endowments::background_site_has_land(
                good, crops, forest, pasture,
            );
            let mut quantities = sites.remove(&id).unwrap_or_default();
            quantities.retain(|good, _| has_land(*good));
            let mut eligible_limits_milli: BTreeMap<_, _> = quantities.iter()
                .filter_map(|(good, cap)| catalog.indexes.get(*good).map(|&i| (i, (cap * 1000.).round() as u64)))
                .collect();
            for row in minerals_by_district.get(&id).into_iter().flatten() {
                if !has_land(row.commodity_id.as_str()) { continue; }
                let good = catalog.indexes[&row.commodity_id];
                let limit = eligible_limits_milli.entry(good).or_default();
                *limit = (*limit).max(row.capacity_ceiling_milli);
            }
            let renewable = crate::resource_geography::endowments::renewable_limits(
                id.index() as u16, (lon * 1000.).round() as i32,
                (lat * 1000.).round() as i32,
                [crops, forest, pasture, coast].map(|area| (area * 100.).round() as u64),
            );
            let sea_salt_milli = renewable.get("salt").map_or(0, |pair| pair.1);
            for (good, (potential, available)) in renewable {
                let index = *catalog.indexes.get(good).ok_or_else(|| invalid("unregistered renewable"))?;
                *eligible_limits_milli.entry(index).or_default() += potential;
                *quantities.entry(good).or_default() += available as f64 / 1000.;
            }
            let limits = quantities
                .into_iter()
                .filter(|(_, cap)| *cap > 0.)
                .map(|(good, cap)| {
                    // Keep cereal dormancy off plantation perennials.
                    let crop = matches!(good, "wheat" | "rye" | "potatoes" | "maize" | "rice"
                        | "pulses" | "oilseeds" | "sugar" | "raw_cotton" | "tobacco" | "raw_silk"
                        | "jute");
                    let renewable = match good {
                        "wool" => RenewableSeason::Shearing,
                        "timber" => RenewableSeason::Woodland,
                        "fish" => RenewableSeason::CoastalLanding,
                        _ => RenewableSeason::Steady,
                    };
                    catalog
                        .indexes
                        .get(good)
                        .copied()
                        .map(|index| (index, DailyLimit { base: cap, crop, uses_cropland: crate::resource_geography::endowments::uses_cropland(good), renewable }))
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
                        cropland_m2: (crops * 1_000_000.).floor() as u64,
                        limits,
                        sea_salt_milli,
                        sugar_crop: DailyLimit {
                            base: crate::resource_geography::endowments::sugar_crop_limit(
                                (lat * 1000.).round() as i32, crops,
                            ),
                            crop: true,
                            uses_cropland: true,
                            renewable: RenewableSeason::Steady,
                        },
                        natural_crop_factor: natural_crop_factor(
                            crate::resource_geography::district_natural_traits(id),
                        ),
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ResourceKey {
    Commodity(usize),
    SugarCrop,
}

/// January opening statement only. Refined sugar is not a primary crop.
pub(super) struct PreviousRefinery {
    pub sugar: usize,
    pub coal: usize,
    pub fuel_per_unit: f64,
    pub other_daily_coal: f64,
    pub claimed_coal: f64,
}

pub(super) struct PreviousLot<const N: usize> {
    pub district: AdminId,
    pub quantity: [f64; N],
    pub age: f64,
    pub to_harvest: u16,
}

#[derive(Clone, Default)]
pub(crate) struct Catchment {
    pub districts: Vec<Arc<DistrictSlots>>,
    pub(crate) named_oil_only: bool,
    by_resource: BTreeMap<ResourceKey, Vec<(usize, DailyLimit)>>,
    collection: Option<BTreeMap<AdminId, super::short_legs::Leg>>,
    namdang: Option<super::short_legs::Leg>,
    station: Option<String>,
}
pub(crate) type CatchmentSlots = Arc<Catchment>;

impl Catchment {
    pub(crate) fn namdang_connected(&self) -> bool { self.namdang.is_some() }

    pub(crate) fn bind_namdang(&mut self, hub: [f64; 2]) {
        if self.named_oil_only && self.collection.is_some() && self.districts.len() == 1
            && self.districts[0].id.index() == 4429 {
            self.namdang = Some(super::short_legs::Leg::from_site(
                self.districts[0].id, super::assam::lease::COLLIERY, hub));
        }
    }
    pub(crate) fn short_leg_station(&self)->Option<&str>{self.station.as_deref()}

    pub(crate) fn locate_hub(&mut self, point:Option<[f64;2]>, station:Option<&str>, can_collect:impl Fn([f64;2],[f64;2])->bool) {
        self.collection=Some(self.districts.iter().filter_map(|s|point.filter(|hub|can_collect(s.point,*hub)).map(|hub|
            (s.id,super::short_legs::Leg::from_site(s.id,s.point,hub)))).collect());
        self.station=station.map(str::to_owned);
    }

    pub fn produces(&self, good: usize) -> bool {
        self.by_resource.contains_key(&ResourceKey::Commodity(good))
    }

    // Rubber has a steady daily limit. Restoration can check the physical
    // ceiling without reconstructing yesterday's workforce or cash.
    pub(crate) fn connected_rubber_limit(&self, good: usize, mature: impl Fn(AdminId) -> u64) -> f64 {
        let Some(legs) = &self.collection else { return 0. };
        self.districts.iter().filter(|site| legs.contains_key(&site.id)).map(|site| {
            let wild = site.limits.iter().find(|(i, _)| *i == good).map_or(0., |(_, q)| q.base);
            wild + mature(site.id) as f64 / 1000.
        }).sum()
    }
}

impl From<Vec<Arc<DistrictSlots>>> for Catchment {
    fn from(districts: Vec<Arc<DistrictSlots>>) -> Self {
        let mut by_resource = BTreeMap::<_, Vec<_>>::new();
        for (i, slot) in districts.iter().enumerate() {
            for &(good, cap) in &slot.limits {
                by_resource.entry(ResourceKey::Commodity(good)).or_default().push((i, cap));
            }
            if slot.sugar_crop.base > 0. {
                by_resource.entry(ResourceKey::SugarCrop).or_default().push((i, slot.sugar_crop));
            }
        }
        // Dispatch common goods from districts with substitutes first. For
        // example, a wheat order should leave the only coal district free
        // while another wheat district can still cover it.
        let fewest_sources: Vec<_> = districts.iter().map(|slot| {
            slot.limits.iter().map(|(good, _)| by_resource[&ResourceKey::Commodity(*good)].len()).min().unwrap_or(0)
        }).collect();
        for sites in by_resource.values_mut() {
            sites.sort_by_key(|&(i, _)| std::cmp::Reverse(fewest_sources[i]));
        }
        Self { districts, by_resource, collection:None, namdang:None, station:None, named_oil_only: false }
    }
}

#[derive(Clone)]
pub(crate) struct ResourceDay {
    slots: CatchmentSlots,
    pub(super) last_draw: Vec<(AdminId,f64)>,
    harvest: Arc<[f64]>,
    crop_day_number: i64,
    improved_tonnes: BTreeMap<(AdminId, ResourceKey), f64>,
    surveyed_share: BTreeMap<(AdminId, usize), f64>,
    seed_strip: BTreeMap<AdminId,(f64,bool,bool)>,
    registered: BTreeMap<AdminId,bool>,
    pub(crate) combine_drivers: BTreeSet<String>,
    combine_share: BTreeMap<(AdminId, ResourceKey), f64>,
    renewable: Arc<[RenewableDay]>,
    crop_windows: [crate::l0_seasons::reserve::Horizon; 3],
    pub(crate) ice_window: crate::l0_seasons::reserve::Horizon,
    // Some(h) pins h hours to the district (zero if closed). None draws
    // from the one unlocated workforce shared by open, uncensused sites.
    district_hours: Vec<Option<f64>>,
    unlocated_hours: f64,
    non_extractive_hours: f64,
    civilian_districts: BTreeMap<AdminId,f64>,
    used: BTreeMap<(AdminId, ResourceKey), f64>,
    // One budget per district and shift, shared by all cultivated outputs.
    // Quotes and direct-delivery trials already clone the rest of this shift.
    cropland_remaining_m2: Vec<u64>,
    // Clones used for quotes and failed deliveries never reach the book.
    mines: BTreeMap<usize, Vec<MineShift>>,
    private_coal: Option<usize>,
}

#[derive(Clone)]
struct MineShift {
    slot: usize,
    sea_salt: u64,
    available: u64,
    shallow: u64,
    mined: u64,
    factor: f64,
    lift: f64,
}

impl MineShift {
    // Sea salt and rock salt share a commodity and a labor pool. Use the
    // renewable allowance first, then apply grade only to the underground lot.
    fn labor_limit(&self, hours: f64, rate: f64) -> u64 {
        let sea = self.sea_salt.min(milli(hours / rate));
        let rest = (hours - sea as f64 * rate / 1000.).max(0.);
        sea.saturating_add(milli(rest / (rate * self.factor)))
    }

    fn capacity(&self, hours: f64, rate: f64, pumped: bool) -> u64 {
        let rock = if pumped { self.available } else { self.shallow };
        self.labor_limit(hours, rate).min(self.sea_salt + rock.saturating_sub(self.mined))
    }

    fn hours(&self, quantity: u64, rate: f64) -> f64 {
        let sea = self.sea_salt.min(quantity);
        (sea as f64 + (quantity - sea) as f64 * self.factor) * rate / 1000.
    }
}

pub(super) type MineLots = Vec<(AdminId, usize, u64)>;

fn milli(units: f64) -> u64 {
    // Accept a whole kg lost to the tonnes -> kg float round trip.
    (units * 1000. + 1e-7).floor() as u64
}

impl ResourceDay {
    pub fn new(
        day: i64,
        slots: &CatchmentSlots,
        annual_hours: u64,
        share: f64,
        census: &BTreeMap<AdminId, u64>,
        available: impl Fn(AdminId) -> bool,
    ) -> Self {
        // Land still determines the share lost to closed districts. Among
        // open sites, commit unlocated hours only when a shift is worked.
        let recorded = census.values().copied().sum::<u64>();
        let remaining = annual_hours.saturating_sub(recorded) as f64 * share;
        let located_share = if recorded > annual_hours {
            share * (annual_hours as f64 / recorded as f64)
        } else {
            share
        };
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
        let mut open_land = 0.;
        let mut open_unpartitioned = 0usize;
        let district_hours = slots
            .districts
            .iter()
            .map(|slot| {
                let known_hours = without_resources.remove(&slot.id);
                if !available(slot.id) {
                    return Some(0.);
                }
                unlocated_available = true;
                if known_hours.is_none() {
                    open_land += slot.land;
                    open_unpartitioned += 1;
                }
                known_hours.map(|h| h as f64 * located_share)
            })
            .collect();
        let unlocated_hours = if land > 0. {
            remaining * (open_land / land)
        } else if unpartitioned > 0 {
            remaining * (open_unpartitioned as f64 / unpartitioned as f64)
        } else {
            0.
        };
        let civilian_districts = without_resources.into_iter().map(|(id,hours)| {
            let open=available(id);
            unlocated_available |= open;
            (id,if open {hours as f64*located_share} else {0.})
        }).collect();
        Self {
            slots: Arc::clone(slots),
            crop_windows: [-45., 0., 45.].map(|lat|
                crate::l0_seasons::reserve::horizon(day, |d|
                    crate::l0_seasons::harvest_month(crate::calendar::date_at_day(d).1, lat), 93)),
            ice_window: Default::default(),
            last_draw: Vec::new(), crop_day_number: day, improved_tonnes: BTreeMap::new(),
            surveyed_share: BTreeMap::new(),
            seed_strip:BTreeMap::new(),
            registered:BTreeMap::new(),
            combine_drivers: BTreeSet::new(), combine_share: BTreeMap::new(),
            harvest: slots.districts.iter().map(|slot| {
                let seasonal = slot.crop_day(day).map_or(1., |crop| f64::from(crop.output_bp) / 10_000.);
                seasonal * slot.natural_crop_factor
            }).collect(),
            renewable: slots.districts.iter().map(|slot| RenewableDay::new(day, slot.point[1])).collect(),
            district_hours,
            unlocated_hours,
            // Missing extraction rights do not close ordinary workshops, but
            // their located workforce is still subject to the district contest.
            civilian_districts,
            non_extractive_hours: if unpartitioned == 0 && unlocated_available { remaining } else { 0. },
            used: BTreeMap::new(),
            cropland_remaining_m2: slots.districts.iter().map(|slot| slot.cropland_m2).collect(),
            mines: BTreeMap::new(),
            private_coal: None,
        }
    }

    /// Opening-only reconstruction of the most recent local crop. The four
    /// cereals share one harvest crew at each site. Unlocated workers are
    /// apportioned once by land, not repeated for each district or cereal.
    pub(super) fn previous_crop<const N: usize>(&self, goods: &[(usize, f64); 4],
        market_crops: &[(usize, f64); N], smallholder_share: f64, refinery: &PreviousRefinery,
    ) -> ([(f64, f64); 4], Vec<PreviousLot<N>>) {
        let mut surplus = Vec::new();
        let mut crop = [(0., 0.); 4]; // gross units and quantity-weighted days since harvest
        let shared_land: f64 = self.slots.districts.iter().zip(&self.district_hours)
            .filter(|(_, h)| h.is_none()).map(|(s, _)| s.land.max(0.)).sum();
        let coal_total: f64 = self.slots.by_resource.get(&ResourceKey::Commodity(refinery.coal))
            .into_iter().flatten().map(|(_, limit)| limit.base).sum();
        for (slot, hours) in self.slots.districts.iter().zip(&self.district_hours) {
            let crew = hours.unwrap_or_else(|| if shared_land > 0. {
                self.unlocated_hours * slot.land.max(0.) / shared_land
            } else { 0. });
            if crew <= 0. { continue; }
            // 1899 has 365 days. At Jan 1 the preceding crop was the
            // Sep–Nov harvest, or Mar–May in a temperate southern district.
            let autumn = crate::l0_seasons::harvest_month(11, slot.point[1]);
            let (age, duration) = if autumn { (31, 91) } else { (214, 92) };
            let Some(harvest) = slot.crop_day(-i64::from(age) - 1) else { continue; };
            let annual = 365. * slot.natural_crop_factor * f64::from(harvest.season_output_bp) / 10_000.;
            let crop_limit = |(index, h): (usize, f64)| if !h.is_finite() || h <= 0. { 0. } else { slot.limits.iter()
                .find(|(i, limit)| *i == index && limit.crop).map_or(0., |(_, limit)| limit.base * annual) };
            let potential = goods.map(crop_limit);
            let budget = crew * f64::from(duration);
            let required: f64 = goods.iter().zip(potential).filter(|(_, q)| *q > 0.).map(|((_, h), q)| h * q).sum();
            let share = if required > 0. { (budget / required).min(1.) } else { 0. };
            let mean_age = f64::from(age) + 0.5 * f64::from(duration);
            for ((gross, weighted_age), q) in crop.iter_mut().zip(potential) {
                let collected = q * share;
                *gross += collected;
                *weighted_age += collected * mean_age;
            }
            // A farm family's own unsold crop does not create a wage claim.
            // Seed grains first; only the unused part of its harvest shift
            // is available to gather market crops. Never reuse cereal hours.
            let left = (budget - required * share).max(0.) * smallholder_share.clamp(0., 1.);
            if left <= 0. || self.short_leg(slot.id).is_none() { continue; }
            let potential = market_crops.map(|spec| {
                if spec.0 != refinery.sugar { return crop_limit(spec); }
                if coal_total <= 0. || !spec.1.is_finite() || spec.1 <= 0. { return 0.; }
                // Only finished sugar from the previous crushing season. No
                // raw cane stock, assumed fuel imports or use of January coal.
                // Each pit's share of other users and outstanding inventory
                // is reserved before assigning coal to the co-located boiler.
                let coal = slot.limits.iter().find(|(i, _)| *i == refinery.coal)
                    .map_or(0., |(_, limit)| limit.base);
                let days = f64::from(duration);
                let uncommitted = (coal * days - coal / coal_total *
                    (refinery.other_daily_coal * days + refinery.claimed_coal)).max(0.);
                (slot.sugar_crop.base * annual / super::local::SUGAR_CROP_TONNES)
                    .min(uncommitted / refinery.fuel_per_unit)
            });
            let required: f64 = market_crops.iter().zip(potential).filter(|(_, q)| *q > 0.)
                .map(|((_, h), q)| h * q).sum();
            if required > 0. {
                let share = (left / required).min(1.);
                let lat = slot.point[1];
                let zone = if lat <= -23.5 { 0 } else if lat >= 23.5 { 2 } else { 1 };
                surplus.push(PreviousLot { district: slot.id, quantity: potential.map(|q| q * share),
                    age: mean_age, to_harvest: self.crop_windows[zone].days });
            }
        }
        (crop, surplus)
    }

    pub(crate) fn reserve_window(&self, good: usize) -> crate::l0_seasons::reserve::Horizon {
        let mut weights = [0.; 3];
        for &(index, cap) in self.slots.by_resource.get(&ResourceKey::Commodity(good)).into_iter().flatten() {
            if !cap.crop || self.district_hours[index].unwrap_or(self.unlocated_hours) <= 0. { continue; }
            let lat = self.slots.districts[index].point[1];
            weights[if lat <= -23.5 { 0 } else if lat >= 23.5 { 2 } else { 1 }] += cap.base;
        }
        let total: f64 = weights.iter().sum();
        if total <= 0. { return self.ice_window; }
        let days = weights.iter().zip(self.crop_windows).map(|(w,h)| w / total * f64::from(h.days)).sum::<f64>().ceil() as u16;
        let stocking = weights.iter().zip(self.crop_windows).any(|(w,h)| *w > 0. && h.stocking);
        crate::l0_seasons::reserve::Horizon {days,stocking}.combine(self.ice_window)
    }

    #[cfg(test)]
    pub(crate) fn short_leg_coverage(&self)->(usize,usize) {
        (self.slots.districts.len(),self.slots.collection.as_ref().map_or(0,BTreeMap::len))
    }
    pub(crate) fn short_legs_active(&self)->bool {self.slots.collection.is_some()}
    pub(crate) fn named_oil_only(&self) -> bool { self.slots.named_oil_only }
    pub(super) fn short_leg(&self,id:AdminId)->Option<super::short_legs::Leg> {
        self.slots.collection.as_ref()?.get(&id).copied()
    }
    pub(super) fn collection_leg(&self, id: AdminId, good: &str) -> Option<super::short_legs::Leg> {
        if id.index() == 4429 && good == "coal" && self.slots.namdang.is_some() {
            return self.slots.namdang;
        }
        // Telaga Said to Brandan. No public routing edge. The dedicated
        // crude line pays terminal handling and takes at least one day.
        if self.langkat_pipe(id, good) {
            return Some(super::short_legs::Leg { effort_km: 0. });
        }
        // V12's well landing is at the calibrated field, 153 km north of
        // the district centroid. Keep loading, unloading, cost and transit.
        if id.index() == 6033 && good == "crude_petroleum" && self.named_oil_only() && self.short_legs_active()
            && self.short_leg_station() == Some("hub:cshapes_gw_750:yenangyaung") {
            let well = [94.880, 20.460];
            return Some(super::short_legs::Leg::from_site(id, well, well));
        }
        self.short_leg(id)
    }
    pub(super) fn langkat_pipe(&self, id: AdminId, good: &str) -> bool {
        id.index() == 4381 && good == "crude_petroleum" && self.named_oil_only()
            && self.short_legs_active() && self.slots.districts.len() == 1 && self.slots.districts[0].id == id
    }
    pub(super) fn short_leg_station(&self)->Option<&str>{self.slots.short_leg_station()}
    /// Paid mature stands increase only the daily physical ceiling on suitable
    /// land. The regular harvest still competes for labor, buyers and carriage.
    pub(crate) fn open_rubber_tract(&mut self, id: AdminId, good: usize, added_milli: u64) {
        let Some(i) = self.slots.districts.iter().position(|s| s.id == id) else { return };
        let room = self.slots.districts[i].undeveloped_milli(good);
        let added = room.min(added_milli) as f64 / 1000.;
        if added <= 0. { return; }
        let entries = Arc::make_mut(&mut self.slots).by_resource.entry(ResourceKey::Commodity(good)).or_default();
        if let Some((_, cap)) = entries.iter_mut().find(|(j, _)| *j == i) { cap.base += added; }
        else { entries.push((i, DailyLimit { base: added, crop: false, uses_cropland: false, renewable: RenewableSeason::Steady })); }
    }

    // Resident production works on a quote clone. Carry only the final
    // labor balances back to the shift, not its mine or crop postings.
    pub(super) fn take_labor(self)->(Vec<Option<f64>>,f64){(self.district_hours,self.unlocated_hours)}
    pub(super) fn close_labor(&mut self,left:(Vec<Option<f64>>,f64)){
        (self.district_hours,self.unlocated_hours)=left;
    }

    pub(crate) fn civil_budget(&mut self,id:AdminId)->Option<&mut f64>{
        if self.civilian_districts.contains_key(&id){return self.civilian_districts.get_mut(&id);}
        self.district_budget(id)
    }

    pub(crate) fn school_budget(&mut self,id:Option<AdminId>)->Option<&mut f64>{
        match id {
            Some(id)=>self.civil_budget(id),
            None if self.unlocated_hours>0. || self.non_extractive_hours==0.=>Some(&mut self.unlocated_hours),
            None=>Some(&mut self.non_extractive_hours),
        }
    }

    pub(crate) fn district_budget(&mut self, id: AdminId) -> Option<&mut f64> {
        let slot = self.slots.districts.iter().position(|s| s.id == id)?;
        Some(self.district_hours[slot].as_mut().unwrap_or(&mut self.unlocated_hours))
    }

    // This daily allocation is never a public deposit. Only the original
    // operator's funded shift can bind it; the persistent lease closes on draw.
    pub(crate) fn bind_namdang_shift(&mut self, good: usize) -> bool {
        if self.slots.namdang.is_none() { return false; }
        if self.private_coal == Some(good) {
            return self.mines[&good][0].mined == 0;
        }
        if self.mines.contains_key(&good) { return false; }
        let lot = super::assam::lease::LOT_KG as u64;
        self.mines.insert(good, vec![MineShift { slot: 0, sea_salt: 0, available: lot,
            shallow: lot, mined: 0, factor: 1., lift: 0. }]);
        self.private_coal = Some(good);
        true
    }

    pub(crate) fn bind_mine(&mut self, id: AdminId, good: usize, name: &str, deposit: &crate::mineral_lifecycle::Deposit) {
        let Some(slot) = self.slots.districts.iter().position(|s| s.id == id) else { return };
        // Only coal pits have a separately installed and metered steam pump in
        // this catalogue. Other minerals retain their existing extraction rules.
        let shallow = if name == "coal" { deposit.shallow_limit_milli() } else { deposit.daily_limit_milli() };
        let sites = self.mines.entry(good).or_insert_with(|| {
            if name != "salt" { return Vec::new(); }
            self.slots.districts.iter().enumerate().filter(|(_, d)| d.sea_salt_milli > 0)
                .map(|(slot, d)| MineShift { slot, sea_salt: d.sea_salt_milli,
                    available: 0, shallow: 0, mined: 0, factor: 1., lift: 0. })
                .collect()
        });
        let available = deposit.seam_allowance();
        let shallow = shallow.min(available);
        let factor = deposit.hours_factor();
        let lift = deposit.lift_scale();
        if let Some(site) = sites.iter_mut().find(|s| s.slot == slot) {
            site.available = available;
            site.shallow = shallow;
            site.factor = factor;
            site.lift = lift;
        } else {
            sites.push(MineShift { slot, sea_salt: 0, available, shallow, mined: 0, factor, lift,
            });
        }
    }

    /// Preserve the deposit slot (and any renewable coastal salt) while its miners withhold labor.
    pub(crate) fn stop_mine_shift(&mut self, id: AdminId, good: usize) {
        if let Some(slot) = self.slots.districts.iter().position(|s| s.id == id) {
            if let Some(s) = self.mines.get_mut(&good).and_then(|sites| sites.iter_mut().find(|s| s.slot == slot)) {
                s.available = 0;
                s.shallow = 0;
            }
        }
    }

    pub(crate) fn is_mineral(&self, good: usize) -> bool {
        self.mines.contains_key(&good)
    }

    // Units of coal and replacement machinery per native tonne lifted. Surface
    // workings retain their existing recipe. Sea-evaporated salt uses neither.
    fn lift_cost(scale: f64) -> [f64; 2] {
        [0.010 * scale, 0.00010 * scale]
    }

    pub(crate) fn named_lift_cost(&self, id: AdminId, good: usize, units: f64) -> [i64; 2] {
        self.mine(id, good).map_or([0; 2], |s| {
            if s.sea_salt > 0 { return [0; 2]; }
            Self::lift_cost(s.lift).map(|q| (q * units * 1000.).ceil() as i64)
        })
    }

    fn mine(&self, id: AdminId, good: usize) -> Option<&MineShift> {
        self.mines.get(&good)?.iter().find(|s| self.slots.districts[s.slot].id == id)
    }

    pub(crate) fn mine_batches(&self, id: AdminId, good: usize, units: f64, hours: f64, nominal: f64) -> f64 {
        self.mine(id, good).map_or(hours / nominal, |s| {
            let mut limit = s.labor_limit(hours, nominal / units);
            // Do not quote one prepaid named shift across salt evaporation and
            // a mechanised shaft. Fractional workshops can work both separately.
            if s.lift > 0. && s.sea_salt > 0 { limit = limit.min(s.sea_salt); }
            limit as f64 / (1000. * units)
        })
    }

    pub(crate) fn mine_hours(&self, id: AdminId, good: usize, units: f64, nominal: f64) -> f64 {
        self.mine(id, good).map_or(nominal, |s| s.hours(milli(units), nominal / units))
    }

    pub(super) fn mine_lots(&self) -> MineLots {
        self.mines.iter().flat_map(|(&good, sites)| sites.iter().filter(|s| s.mined > 0)
            .map(move |s| (self.slots.districts[s.slot].id, good, s.mined))).collect()
    }

    pub fn available_labor_hours(&self) -> f64 {
        self.district_hours.iter().flatten().sum::<f64>() + self.unlocated_hours + self.non_extractive_hours + self.civilian_districts.values().sum::<f64>()
    }

    // Skip unreachable sites without changing the existing scarcity order.
    fn can_supply(&self, i: usize, product: Option<&str>) -> bool {
        product.is_none_or(|id| self.collection_leg(self.slots.districts[i].id, id).is_some())
    }

    // Weight the normal daily harvest plan by each open district's baseline yield.
    // The district limit below applies independently, before any hours are paid.
    pub(super) fn harvest_factor(&self, good: ResourceKey, product: Option<&str>) -> f64 {
        let Some(sites) = self.slots.by_resource.get(&good) else { return 1. };
        let mut base = 0.;
        let mut harvest = 0.;
        for &(i, limit) in sites {
            if !self.can_supply(i, product) { continue; }
            if !limit.crop && matches!(limit.renewable, RenewableSeason::Steady) { return 1.; }
            if self.district_hours[i].unwrap_or(self.unlocated_hours) > 0. {
                base += limit.base;
                harvest += self.site_ceiling(i, good, limit);
            }
        }
        if base > 0. { harvest / base } else { 0. }
    }

    fn season_factor(&self, i: usize, limit: DailyLimit) -> f64 {
        if limit.crop { self.harvest[i] } else { self.renewable[i].factor(limit.renewable) }
    }

    fn site_ceiling(&self, i: usize, good: ResourceKey, limit: DailyLimit) -> f64 {
        limit.base * self.season_factor(i, limit)
            + if limit.crop { self.improved_tonnes.get(&(self.slots.districts[i].id, good)).copied().unwrap_or(0.) } else { 0. }
    }

    pub(crate) fn mark_seed_strip(&mut self, id:AdminId) {self.seed_strip.insert(id,(0.,false,false));}
    pub(crate) fn register_seed_crop(&mut self,id:AdminId,cover:bool){self.registered.insert(id,cover);}

    pub(crate) fn bind_farm_fields(&mut self, day: i64, fields: &BTreeMap<AdminId, super::ag_modernization::Field>, grain: &[usize; 4]) {
        if fields.is_empty() { return; }
        for (i, site) in self.slots.districts.iter().enumerate() {
            let Some(field) = fields.get(&site.id) else { continue };
            let Some(&good) = grain.get(usize::from(field.crop)) else { continue };
            let Some((_, limit)) = site.limits.iter().find(|(index, lim)| *index == good && lim.crop) else { continue };
            let Some(crop) = site.crop_day(self.crop_day_number) else { continue };
            if crop.output_bp == 0 || crop.yield_bp == 0 { continue; }
            let base = limit.base * self.harvest[i];
            // Water can recover only the measured dry-weather shortfall, not a frost loss.
            let dry_loss = if matches!(crop.shock, crate::l0_seasons::Shock::Drought | crate::l0_seasons::Shock::WeakMonsoon) {
                base * (10_000. / f64::from(crop.yield_bp) - 1.).max(0.)
            } else { 0. };
            // Fertilized grain still fails in proportion to the surviving crop in this field.
            let soil = field.soil.daily(day) / 1000. * (f64::from(crop.yield_bp) / 10_000.).min(1.);
            let water = field.water.daily(day) / 1000.; // one kg of recoverable grain per cubic metre
            let plot = limit.base.min(40. / 365.) * self.harvest[i];
            let flood_loss = if crop.shock == crate::l0_seasons::Shock::Flood {
                plot * (10_000. / f64::from(crop.yield_bp) - 1.).max(0.)
            } else { 0. };
            let affected=self.registered.contains_key(&site.id)
                && crop.phase==crate::l0_seasons::CropPhase::Harvest
                && super::ag_modernization::seed::event(site.id,field.crop,day);
            let covered=affected && self.registered[&site.id];
            // Only the registered tonne is exposed. The comparison is the
            // same strip without protection, not a second physical draw.
            let strip=(self.harvest[i]/365.).min(plot/40.);
            let loss=if covered{strip*0.05}else if affected{strip*0.10}else{0.};
            let tonnes = soil + water.min(dry_loss) + field.projects.effect(day, plot, flood_loss)-loss;
            if field.stage == 3 && !field.private_works && field.reviewed == day && base + tonnes > 0. {
                let share = ((plot + tonnes) / (base + tonnes)).clamp(0., 1.);
                self.surveyed_share.insert((site.id, good), share);
                // Baseline tonne, with this site's own soil and weather.
                // Improvements and cover strips belong to the other 39.
                if let Some(part)=self.seed_strip.get_mut(&site.id) {
                    *part=((strip/(base+tonnes)).clamp(0.,share),affected,covered);
                }
                if field.projects.combine == day && day > 0 && !self.combine_drivers.is_empty() {
                    // One paid eight-hour shift, at most one tonne. Factor the
                    // full daily ceiling so split passes cannot reuse a shift.
                    self.combine_share.insert((site.id,ResourceKey::Commodity(good)), share.min(1. / (base + tonnes)));
                }
            }
            if tonnes != 0. { self.improved_tonnes.insert((site.id, ResourceKey::Commodity(good)), tonnes); }
        }
    }

    // Attribute only the surveyed fraction of this pass's actual grain draw.
    pub(super) fn record_field_harvest(&self, good: usize, output: f64, kept:f64,
        fields: &mut BTreeMap<AdminId, super::ag_modernization::Field>,
        mut dry:impl FnMut(AdminId,i64,f64)->f64) {
        if self.surveyed_share.is_empty() || output <= 0. { return; }
        let total = self.last_draw.iter().map(|(_, q)| q).sum::<f64>();
        if total <= 0. { return; }
        for &(d, draw) in &self.last_draw {
            if let (Some(&share), Some(field)) = (self.surveyed_share.get(&(d,good)), fields.get_mut(&d)) {
                let kg = (output * (draw / total) * share * 1000.).floor() as u32;
                field.harvested_kg = field.harvested_kg.saturating_add(kg);
                if let Some(&(part,affected,covered))=self.seed_strip.get(&d) {
                    let before=(output.min(total)*(draw/total)*part*1_000_000.).floor() as u32;
                    field.before_grams=field.before_grams.saturating_add(before);
                    let base=field.before_grams;
                    field.control_grams=if affected{(u64::from(base)*9/10) as u32}else{base};
                    field.trial_grams=field.control_grams+if covered{base/20}else{0};
                }
                let retained = kept * (draw / total) * share;
                field.retained_kg = field.retained_kg.saturating_add((retained * 1000.).floor() as u32)
                    .min(field.harvested_kg);
                if field.projects.combine == field.reviewed && field.reviewed > 0 {
                    if let Some(ratio) = self.combine_share.get(&(d, ResourceKey::Commodity(good))) {
                        let cut = (output * (draw / total) * ratio * 1000.).floor() as u32;
                        field.projects.combined_kg = field.projects.combined_kg.saturating_add(cut).min(1000);
                    }
                }
                if kept > 0. && field.projects.drying == field.reviewed {
                    let dried = (dry(d,field.reviewed,retained) * 1000.).floor() as u32;
                    field.projects.dried_kg = field.projects.dried_kg.saturating_add(dried).min(1000);
                }
            }
        }
    }

    fn remaining_limit(&self, i: usize, good: ResourceKey, limit: DailyLimit) -> f64 {
        let id = self.slots.districts[i].id;
        let cap = self.site_ceiling(i, good, limit);
        let remaining = (cap - self.used.get(&(id, good)).copied().unwrap_or_default()).max(0.);
        if !limit.uses_cropland { return remaining; }
        let total = self.slots.districts[i].cropland_m2;
        if total == 0 { return 0.; }
        // A single-good ceiling is the yield at this district's whole
        // suitable area, not an independent plot granted to the crop.
        let area_share = self.cropland_remaining_m2[i] as f64 / total as f64;
        remaining.min(cap * area_share)
    }

    pub fn capacity(&self, good: usize, hours_per_unit: f64, district: Option<AdminId>) -> f64 {
        self.primary_capacity(good, hours_per_unit, district, None)
    }

    pub(super) fn local_primary_capacity(&self, good: usize, rate: f64, product: Option<&str>) -> f64 {
        self.primary_capacity(good, rate, None, product)
    }

    fn primary_capacity(&self, good: usize, rate: f64, district: Option<AdminId>, product: Option<&str>) -> f64 {
        if self.private_coal == Some(good) { return 0.; }
        self.shift_capacity_for(good, rate, district, false, product)
    }

    // A connected inquiry uses the same filter as its incremental draw.
    pub(super) fn rubber_collection(&self, good: usize, rate: f64, mut room: f64,
        connected_only: bool, mut spare_hours: Option<f64>) -> (f64, i64, i64) {
        let key = ResourceKey::Commodity(good);
        let mut shared = self.unlocated_hours;
        let mut total = 0.;
        let mut delay = 0;
        let mut fee = 0;
        for &(i, limit) in self.slots.by_resource.get(&key).into_iter().flatten() {
            let hours = self.district_hours[i].unwrap_or(shared);
            let units = self.remaining_limit(i, key, limit).min(hours / rate).min(room);
            if units <= 0. { continue; }
            let id = self.slots.districts[i].id;
            let Some(leg) = self.collection_leg(id, "natural_rubber") else {
                if connected_only { continue; }
                break;
            };
            let mut field_rate = rate;
            let mut units = units;
            if let Some(free) = &mut spare_hours {
                field_rate += leg.cart_hours();
                let all_hours = field_rate + super::short_legs::UNLOAD_HOURS_PER_TONNE;
                units = units.min(hours / field_rate).min(*free / all_hours);
                if units <= 0. { continue; }
                *free = (*free - units * all_hours).max(0.);
            }
            delay = delay.max(leg.days());
            fee += (units * leg.fee_per_tonne()).ceil() as i64;
            if self.district_hours[i].is_none() { shared = (shared - units * field_rate).max(0.); }
            total += units;
            room -= units;
            if room <= 0. { break; }
        }
        (total, delay, fee)
    }

    pub(crate) fn shift_capacity(&self, good: usize, hours_per_unit: f64, district: Option<AdminId>, pumped: bool) -> f64 {
        self.shift_capacity_for(good, hours_per_unit, district, pumped, None)
    }

    fn shift_capacity_for(&self, good: usize, hours_per_unit: f64, district: Option<AdminId>,
        pumped: bool, product: Option<&str>) -> f64 {
        if let Some(sites) = self.mines.get(&good) {
            if !hours_per_unit.is_finite() || hours_per_unit <= 0. {
                return 0.;
            }
            let mut shared = self.unlocated_hours;
            let mut total = 0;
            for site in sites {
                if district.is_some_and(|id| self.slots.districts[site.slot].id != id) { continue; }
                if !self.can_supply(site.slot, product) { continue; }
                let hours = self.district_hours[site.slot];
                let lot = site.capacity(hours.unwrap_or(shared), hours_per_unit, pumped);
                if hours.is_none() { shared = (shared - site.hours(lot, hours_per_unit)).max(0.); }
                total += lot;
            }
            return total as f64 / 1000.;
        }
        let key = ResourceKey::Commodity(good);
        self.capacity_for(key, hours_per_unit, district, |i, limit| {
            if self.can_supply(i, product) { self.remaining_limit(i, key, limit) } else { 0. }
        })
    }

    pub(super) fn sugar_crop_capacity(&self, hours_per_tonne: f64) -> f64 {
        self.daily_capacity(ResourceKey::SugarCrop, hours_per_tonne, None)
    }

    fn daily_capacity(&self, good: ResourceKey, hours_per_unit: f64, district: Option<AdminId>) -> f64 {
        self.capacity_for(good, hours_per_unit, district, |i, limit| self.remaining_limit(i, good, limit))
    }

    /// Site selection reconstructs the opening roster even during winter.
    /// This estimate never authorizes extraction or credits inventory.
    pub(crate) fn opening_capacity(&self, good: usize, hours_per_unit: f64, district: AdminId) -> f64 {
        self.capacity_for(ResourceKey::Commodity(good), hours_per_unit, Some(district), |_, limit| limit.base)
    }

    fn capacity_for(&self, good: ResourceKey, hours_per_unit: f64, district: Option<AdminId>,
        available: impl Fn(usize, DailyLimit) -> f64) -> f64 {
        if !hours_per_unit.is_finite() || hours_per_unit <= 0. {
            return 0.;
        }
        let mut located = 0.;
        let mut unlocated_limit = 0.;
        for &(i, cap) in self.slots.by_resource.get(&good).into_iter().flatten() {
            let id = self.slots.districts[i].id;
            if district.is_some_and(|wanted| wanted != id) {
                continue;
            }
            let limit = available(i, cap);
            match self.district_hours[i] {
                Some(hours) => located += limit.min(hours / hours_per_unit),
                None => unlocated_limit += limit,
            }
        }
        // Count the shared hours once, even when several sites supply this good.
        located + unlocated_limit.min(self.unlocated_hours / hours_per_unit)
    }

    /// Extracts renewable or shallow resources without lifting consumables.
    /// Mechanized deep minerals (`depth >= 1`) require `extract_equipped` or `extract_shift`.
    pub fn extract(
        &mut self,
        good: usize,
        requested: f64,
        hours_per_unit: f64,
        district: Option<AdminId>,
    ) -> f64 {
        self.extract_equipped(good, requested, hours_per_unit, district, f64::INFINITY, [0.; 2]).0
    }

    #[cfg(test)]
    pub(crate) fn extract_with_budget(
        &mut self, good: usize, requested: f64, hours_per_unit: f64,
        district: Option<AdminId>, budget: f64,
    ) -> (f64, f64) {
        let (output, hours, _) = self.extract_equipped(
            good, requested, hours_per_unit, district, budget, [0.; 2]);
        (output, hours)
    }

    pub(crate) fn extract_shift(
        &mut self, good: usize, requested: f64, hours_per_unit: f64,
        district: Option<AdminId>, budget: f64, pumped: bool,
    ) -> (f64, f64) {
        // Named shifts already invoice this lift kit in shift_recipe. Do not
        // remove it from market stock again at extraction time.
        let invoiced = district.map_or([0.; 2], |id|
            self.named_lift_cost(id, good, requested).map(|n| n as f64 / 1000.));
        let (output, hours, _) = self.extract_mine_shift(
            good, requested, hours_per_unit, |id| district.is_none_or(|d| d == id), budget, pumped, invoiced);
        (output, hours)
    }

    // A named worker replaces time on this exact draw. Neither the deposit
    // nor the land, lift supplies or total measured work can be reclaimed.
    pub(crate) fn extract_staffed_shift(&mut self, good: usize, requested: f64,
        rate: f64, district: AdminId, budget: f64, pumped: bool, named_hours: f64,
    ) -> (f64, f64) {
        if named_hours <= 0. {
            return self.extract_shift(good, requested, rate, Some(district), budget, pumped);
        }
        let slot = self.slots.districts.iter().position(|s| s.id == district);
        let before = slot.map(|i| self.district_hours[i].unwrap_or(self.unlocated_hours));
        let (taken, worked) = self.extract_shift(good, requested, rate, Some(district), budget, pumped);
        if let (Some(i), Some(before)) = (slot, before) {
            if taken > 0. && !self.last_draw.is_empty() && self.last_draw.iter().all(|(id, _)| *id == district) {
                let remaining = self.district_hours[i].as_mut().unwrap_or(&mut self.unlocated_hours);
                *remaining += named_hours.min(worked).min((before - *remaining).max(0.));
            }
        }
        (taken, worked)
    }

    pub(crate) fn extract_equipped(
        &mut self, good: usize, requested: f64, hours_per_unit: f64,
        district: Option<AdminId>, budget: f64, supplies: [f64; 2],
    ) -> (f64, f64, [f64; 2]) {
        self.extract_equipped_matching(good, requested, hours_per_unit,
            |id| district.is_none_or(|d| d == id), budget, supplies)
    }

    pub(super) fn extract_equipped_matching(
        &mut self, good: usize, requested: f64, hours_per_unit: f64,
        accepts: impl Fn(AdminId) -> bool, budget: f64, supplies: [f64; 2],
    ) -> (f64, f64, [f64; 2]) {
        if self.private_coal == Some(good) {
            self.last_draw.clear();
            return (0., 0., [0.; 2]);
        }
        self.extract_mine_shift(good, requested, hours_per_unit, accepts, budget, false, supplies)
    }

    fn extract_mine_shift(
        &mut self, good: usize, requested: f64, hours_per_unit: f64,
        accepts: impl Fn(AdminId) -> bool, budget: f64, pumped: bool, supplies: [f64; 2],
    ) -> (f64, f64, [f64; 2]) {
        self.last_draw.clear();
        // LocalMarket::produce has already weighted the request by orders,
        // inventory coverage and spot margin, then capped labor and payroll.
        // A larger bid may draw more hours, never more than the funded lot.
        if !requested.is_finite() || requested <= 0. || !hours_per_unit.is_finite() || hours_per_unit <= 0. {
            return (0., 0., [0.; 2]);
        }
        if let Some(sites) = self.mines.get_mut(&good) {
            let wanted = milli(requested);
            let (mut taken, mut worked) = (0, 0.);
            let mut spent = [0.; 2];
            for site in sites {
                if !accepts(self.slots.districts[site.slot].id) { continue; }
                let hours = self.district_hours[site.slot].as_mut().unwrap_or(&mut self.unlocated_hours);
                let mut lot = (wanted - taken).min(site.capacity(hours.min(budget - worked), hours_per_unit, pumped));
                let rates = Self::lift_cost(site.lift);
                for j in 0..2 {
                    if rates[j] > 0. {
                        let max = ((supplies[j] - spent[j]).max(0.) / rates[j] * 1000.).floor() as u64;
                        lot = lot.min(site.sea_salt.saturating_add(max));
                    }
                }
                let cost = site.hours(lot, hours_per_unit);
                let sea = lot.min(site.sea_salt);
                for j in 0..2 { spent[j] += (lot - sea) as f64 / 1000. * rates[j]; }
                site.sea_salt -= sea;
                site.mined += lot - sea;
                *hours = (*hours - cost).max(0.);
                worked += cost;
                if lot > 0 {self.last_draw.push((self.slots.districts[site.slot].id,lot as f64/1000.));}
                taken += lot;
                if taken == wanted { break; }
            }
            return (taken as f64 / 1000., worked, spent);
        }
        let extracted = self.extract_matching(ResourceKey::Commodity(good), requested, hours_per_unit, accepts);
        (extracted, extracted * hours_per_unit, [0.; 2])
    }

    pub(super) fn harvest_sugar_crop_for_mill(&mut self, tonnes: f64, hours_per_tonne: f64) -> f64 {
        self.extract_for(ResourceKey::SugarCrop, tonnes, hours_per_tonne, None)
    }

    fn extract_for(&mut self, good: ResourceKey, requested: f64, hours_per_unit: f64, district: Option<AdminId>) -> f64 {
        self.extract_matching(good, requested, hours_per_unit, |id| district.is_none_or(|wanted| wanted == id))
    }

    fn extract_matching(&mut self, good: ResourceKey, requested: f64, hours_per_unit: f64,
        accepts: impl Fn(AdminId) -> bool) -> f64 {
        self.draw_crop_or_resource(good, requested, hours_per_unit, accepts, false, None).0
    }

    pub(super) fn local_primary_shift(&mut self, good: usize, requested: f64, rate: f64,
        product: Option<&str>) -> (f64, f64) {
        self.last_draw.clear();
        self.draw_crop_or_resource(ResourceKey::Commodity(good), requested, rate, |_| true, true, product)
    }

    fn draw_crop_or_resource(&mut self, good: ResourceKey, requested: f64, hours_per_unit: f64,
        accepts: impl Fn(AdminId) -> bool, local: bool, product: Option<&str>) -> (f64, f64) {
        if !requested.is_finite() || requested <= 0. || !hours_per_unit.is_finite() || hours_per_unit <= 0. {
            return (0.,0.);
        }
        let mut extracted = 0.;
        let mut saved = 0.;
        let Some(entries) = self.slots.by_resource.get(&good) else {
            return (0.,0.);
        };
        for &(i, cap) in entries {
            let id = self.slots.districts[i].id;
            if !accepts(id) || !self.can_supply(i, product) {
                continue;
            }
            let limit = self.remaining_limit(i, good, cap);
            let hours = self.district_hours[i].unwrap_or(self.unlocated_hours);
            // Simulation assumption: one third fewer manual hours on the
            // machine's part of the crop. No change to standing grain or area.
            let fraction = if local && cap.crop {
                self.combine_share.get(&(id,good)).copied().unwrap_or(0.) / 3.
            } else { 0. };
            let rate = hours_per_unit * (1. - fraction);
            let units = (requested - extracted).min(limit).min(hours / rate);
            if units > 0. {
                if cap.uses_cropland {
                    // Price, labor, and the seasonal per-area yield set this
                    // lot's size. Round its area up so tiny lots cannot reuse it.
                    let full_area_yield = self.site_ceiling(i, good, cap);
                    let occupied = (units / full_area_yield * self.slots.districts[i].cropland_m2 as f64)
                        .ceil().max(1.) as u64;
                    let remaining = &mut self.cropland_remaining_m2[i];
                    // The quote already bounded units by the remaining area.
                    // Clamp only the inverse conversion's floating-point tail.
                    *remaining -= occupied.min(*remaining);
                }
                *self.used.entry((id, good)).or_default() += units;
                let remaining_hours = self.district_hours[i].as_mut().unwrap_or(&mut self.unlocated_hours);
                *remaining_hours = (hours - units * rate).max(0.);
                saved += units * hours_per_unit * fraction;
                self.last_draw.push((id,units));
                extracted += units;
                if extracted >= requested {
                    break;
                }
            }
        }
        (extracted,saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_macro::{CountryInputs, Ledger, LocalInputs, MacroEconomy, Productivity};

    fn district(id: u16, land: f64, limits: &[(usize, f64)]) -> Arc<DistrictSlots> {
        Arc::new(DistrictSlots {
            id: AdminId::from_pixel(id).unwrap(), polity: "fixture".into(), parent: None,
            point: [0., 0.], land, cropland_m2: 0, limits: limits.iter().map(|&(i, base)| (i, DailyLimit { base, crop: false, uses_cropland: false, renewable: RenewableSeason::Steady })).collect(),
            sugar_crop: DailyLimit { base: 0., crop: false, uses_cropland: false, renewable: RenewableSeason::Steady }, sea_salt_milli: 0, natural_crop_factor: 1.0, eligible_limits_milli: BTreeMap::new(),
        })
    }

    #[test]
    fn mineral_lifecycle_allocates_real_hours_and_the_final_kg_only_once() {
        use crate::mineral_lifecycle::{opening, SurveyTechnology};
        let (id, good, mine) = opening().iter().find(|(_, code, m)| {
            *code == "nitrates" && m.opening_capacity_milli() == m.capacity_milli()
        }).unwrap();
        let district_id = AdminId::from_pixel(id).unwrap();
        let slots = Arc::new(Catchment::from(vec![district(id, 1., &[(0, 100.)])]));
        let shift = |deposit: &crate::mineral_lifecycle::Deposit, open: bool| {
            let mut day = ResourceDay::new(0, &slots, 8, 1., &BTreeMap::new(), |_| open);
            day.bind_mine(district_id, 0, good, deposit);
            day
        };
        assert_eq!(shift(mine, true).extract(0, 10., 2., None), 4.);
        assert_eq!(shift(mine, false).extract(0, 10., 2., None), 0.);
        let mut book = opening().clone();
        let tech = SurveyTechnology { triangulation_mapping: true, machine_tools: true, ac_distribution: true };
        let mut labor = 960.;
        book.survey(id, good, 1, tech, &mut labor).unwrap();
        let cap = mine.capacity_milli();
        let days = ((mine.reserve_milli() + mine.unproven_milli()) / cap) as i64;
        for day in 1..days {
            book.extract(id, good, day, cap).unwrap();
        }
        let mut depleted = shift(book.get(id, good).unwrap(), true);
        let (lot, hours) = depleted.extract_with_budget(0, 10., 2., None, 8.);
        assert!((1.0..1.01).contains(&lot) && hours <= 8. && hours > 7.9);
        book.extract(id, good, days, cap - 1).unwrap();
        let mut tail = shift(book.get(id, good).unwrap(), true);
        assert_eq!(tail.clone().extract(0, 1., 2., None), 0.001);
        assert!(tail.mine_lots().is_empty());
        assert_eq!(tail.extract(0, 1., 2., Some(district_id)), 0.001);
        assert_eq!(tail.extract(0, 1., 2., None), 0.);
        assert_eq!(tail.mine_lots(), vec![(district_id, 0, 1)]);
        book.extract(id, good, days + 1, 1).unwrap();
        let mut closed = shift(book.get(id, good).unwrap(), true);
        assert_eq!(closed.capacity(0, 2., None), 0.);
        assert_eq!(closed.extract(0, 1., 2., None), 0.);
    }

    #[test]
    fn mineral_lifecycle_coastal_salt_survives_exhaustion_of_rock_salt() {
        let (id, _, mine) = crate::mineral_lifecycle::opening().iter()
            .find(|(_, good, mine)| *good == "salt" && mine.discovered()).unwrap();
        let rock = district(id, 1., &[(0, 100.)]);
        let mut coast = district(id + 1, 1., &[(0, 3.)]);
        Arc::get_mut(&mut coast).unwrap().sea_salt_milli = 3000;
        let slots = Arc::new(Catchment::from(vec![coast, rock.clone()]));
        let mut day = ResourceDay::new(0, &slots, 10, 1., &BTreeMap::new(), |_| true);
        day.bind_mine(rock.id, 0, "salt", mine);
        day.mines.get_mut(&0).unwrap().iter_mut().find(|s| s.slot == 1).unwrap().available = 1000;
        assert_eq!(day.capacity(0, 2., None), 4.);
        assert_eq!(day.extract(0, 10., 2., Some(rock.id)), 1.);
        assert_eq!(day.extract(0, 10., 2., None), 3.);
        assert_eq!(day.mine_lots(), vec![(rock.id, 0, 1000)]);
        assert_eq!(day.available_labor_hours(), 2.);
        assert_eq!(day.capacity(0, 2., None), 0.);
    }

    #[test]
    fn hub_timber_cannot_use_stranded_sites_on_the_first_shift_or_retry() {
        use super::super::short_legs::Leg;
        let timber = 0;
        let product = Some("timber");
        let stranded = district(1, 1., &[(timber, 10.)]);
        let connected = district(2, 1., &[(timber, 2.)]);
        let mut slots = Catchment::from(vec![stranded.clone(), connected.clone()]);
        slots.collection = Some(BTreeMap::from([(connected.id, Leg { effort_km: 3. })]));
        let mut day = ResourceDay::new(0, &Arc::new(slots), 12, 1., &BTreeMap::new(), |_| true);
        assert_eq!(day.local_primary_capacity(timber, 2., product), 2.);
        assert_eq!(day.local_primary_shift(timber, 3., 2., product), (2., 0.));
        assert_eq!(day.last_draw, vec![(connected.id, 2.)]);
        assert_eq!(day.local_primary_capacity(timber, 2., product), 0.);
        assert_eq!(day.local_primary_shift(timber, 1., 2., product), (0., 0.));
        assert!(day.last_draw.is_empty());
        assert_eq!(day.available_labor_hours(), 8.);
        assert_eq!(day.extract(timber, 4., 2., Some(stranded.id)), 4.);
    }

    #[test]
    fn hub_cash_crops_need_collection_but_local_meals_and_direct_supply_do_not() {
        use super::super::short_legs::Leg;
        for good in ["oilseeds", "raw_cotton", "tobacco"] {
            for connected in [false, true] {
                let (mut economy, mut inputs) = wheat_market(10., 1.);
                let catalog = &economy.inputs;
                let (i, rate) = catalog.primary_labor(&catalog.countries["german_empire"], good).unwrap();
                let stranded = district(1, 1., &[(i, 10.), (catalog.indexes["wheat"], 10.)]);
                let field = district(2, 1., &[(i, 2.)]);
                let mut slots = Catchment::from(vec![stranded.clone(), field.clone()]);
                slots.collection = Some(connected.then_some((field.id, Leg { effort_km: 3. }))
                    .into_iter().collect());
                let day = ResourceDay::new(0, &Arc::new(slots), 100_000, 1., &BTreeMap::new(), |_| true);
                let expected = if connected { 2. } else { 0. };
                assert_eq!(day.local_primary_capacity(i, rate, Some(good)), expected, "{good}");
                // Direct supply at the stranded site still costs a full tonne's labor.
                assert_eq!(day.clone().extract_equipped(i, 1., rate, Some(stranded.id), rate, [0.; 2]),
                    (1., rate, [0.; 2]), "{good}");
                inputs.get_mut("local").unwrap().resources = day;
                economy.local.get_mut("local").unwrap().set_test_factory_order(good, 5.);
                economy.settle_local_markets(&inputs).unwrap();
                let node = &economy.local["local"];
                let pending = node.short_legs.pending_replenishment(&economy.inputs, &inputs["local"].resources);
                assert_eq!(node.goods[good].produced, expected, "{good}");
                assert_eq!(pending[i], expected, "{good}");
                assert_eq!(node.goods[good].inventory, 0.);
                assert_eq!(economy.household_flows("local").unwrap().0.available_to_retain_kg, 1000.);
            }
        }
    }

    #[test]
    fn named_timber_keeps_hub_orders_but_needs_collection_after_opening() {
        use crate::formal_macro::{IndustrialRun, ShiftCapacity, ShiftFunding, StopReason};
        let world = crate::formal_bootstrap::WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
        let (plant, _) = world.industrial_plants().find(|(p, _)| p.firm() == "firm:finch_pruyn_forest").unwrap();
        let mut market = MacroEconomy::initialize(world.macro_economy().inputs.clone(), world.population().totals());
        let unit = &plant.polity;
        let center = market.markets[unit].id.clone();
        market.open_local(std::iter::once((center.as_str(), unit.as_str(), world.population().totals()[unit])));
        let lot = plant.outputs["timber"] as f64 / 1000.;
        let crew = plant.workers_per_batch;
        let wage = market.industrial_wage_bill(plant, &center, crew, 10_000);
        market.set_test_local_inventory(&center, "timber", 0.);
        let node = market.local.get_mut(&center).unwrap();
        node.goods.get_mut("timber").unwrap().set_price(2. * wage / lot);
        node.set_test_factory_order("timber", lot);
        let timber = market.inputs.indexes["timber"];
        let site = district(plant.district_id.index() as u16, 1., &[(timber, lot)]);
        let mut slots = Catchment::from(vec![site]);
        let hours = (crew * plant.shift_hours()) as u64;
        let resources = |slots| ResourceDay::new(1, &Arc::new(slots), hours, 1., &BTreeMap::new(), |_| true);
        slots.locate_hub(None, None, |_, _| false);
        let mut input = LocalInputs {
            resources: resources(slots.clone()), hours: hours as f64, people: crew as f64,
            classes: [0., 1., 0., 0., 0.], reserved_household_cash: [0.; 5],
            basket: BTreeMap::new(), technology: Productivity::default(),
        };
        node.short_legs.step(1, 0., 0, &mut input, &market.inputs).unwrap();
        let shift = || ShiftCapacity { batches: 1, crew, labor_batches: 1, blocked_by: None };
        let mut ledger = Ledger::initialize_people(std::iter::empty()).unwrap();
        let quote = |market: &mut MacroEconomy, input: &mut LocalInputs, ledger: &mut Ledger| {
            let (mut costs, mut ready, mut remaining) = (Vec::new(), false, input.hours);
            market.process_industrial_shift(plant, &center, shift(), 10_000, true, None,
                Some((input, &mut remaining)), ledger, 2880, None, ShiftFunding::Measure(&mut costs, &mut ready),
                None, false, 0, 0., None, &mut None, None).unwrap();
            (ready, costs.len())
        };
        assert_eq!(quote(&mut market, &mut input, &mut ledger), (true, 1));
        market.last_settlement_hour = 24;
        assert_eq!(quote(&mut market, &mut input, &mut ledger), (false, 0));
        let mut remaining = input.hours;
        let run = market.process_industrial_materials_with_wages(plant, &center, shift(), 10_000, true, None,
            Some((&mut input, &mut remaining)), &mut ledger, 2880, None).unwrap();
        assert!(matches!(run, IndustrialRun::Stopped(StopReason::CapacityLimit, Some(q))
            if q.commissioned_batches == Some(1)));
        assert_eq!(market.local[&center].short_legs.off_shelf("timber"), 0.);
        assert_eq!(input.resources.capacity(timber, remaining / lot, Some(plant.district_id)), lot);
        slots.locate_hub(Some([0., 0.]), None, |_, _| true);
        input.resources = resources(slots);
        assert_eq!(quote(&mut market, &mut input, &mut ledger), (true, 1));
    }

    #[test]
    fn hub_mine_dispatch() {
        use super::super::short_legs::Leg;
        for (good, rate) in [("coal", 12.), ("iron_ore", 8.)] {
            for (bound, connected) in [(true, false), (true, true), (false, true)] {
                let (mut economy, mut inputs) = wheat_market(0., 0.);
                let i = economy.inputs.indexes[good];
                let stranded = district(1, 1., &[(i, 10.)]);
                let pit = district(2, 1., &[(i, 2.)]);
                let mut slots = Catchment::from(vec![stranded.clone(), pit.clone()]);
                slots.collection = Some(connected.then_some((pit.id, Leg { effort_km: 3. }))
                    .into_iter().collect());
                let mut day = ResourceDay::new(0, &Arc::new(slots), 100, 1., &BTreeMap::new(), |_| true);
                if bound {
                    // A one-tonne shallow face at twice the nominal hours
                    // takes half the order on the first pass and half on retry.
                    let first = MineShift { slot: 0, sea_salt: 0, available: 10_000,
                        shallow: 10_000, mined: 0, factor: 1., lift: 0. };
                    let second = MineShift { slot: 1, shallow: 1000, factor: 2., ..first.clone() };
                    day.mines.insert(i, vec![first, second]);
                }
                let expected = if !connected { 0. } else if bound { 1. } else { 2. };
                assert_eq!(day.local_primary_capacity(i, rate, Some(good)), expected);
                assert_eq!(day.clone().extract(i, 1., rate, Some(stranded.id)), 1.);
                let input = inputs.get_mut("local").unwrap();
                input.hours = day.available_labor_hours();
                input.resources = day;
                economy.local.get_mut("local").unwrap().set_test_factory_order(good, 5.);
                economy.settle_local_markets(&inputs).unwrap();
                let node = &economy.local["local"];
                let pending = node.short_legs.pending_replenishment(&economy.inputs, &inputs["local"].resources);
                assert_eq!(node.goods[good].inventory, 0.);
                assert!((node.goods[good].produced - expected).abs() < 1e-9);
                assert!((pending[i] - expected).abs() < 1e-9);
                let worked = expected * rate * if bound { 2. } else { 1. };
                assert!((node.worked_hours - worked).abs() < 1e-9);
                assert!((node.paid_workshop_hours - worked).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn competing_sites_share_only_the_open_unlocated_hours() {
        let (coal, ore) = (0, 1);
        let slots = Arc::new(Catchment::from(vec![
            district(1, 1., &[(coal, 2.), (ore, 10.)]),
            district(2, 1., &[(coal, 5.)]),
            district(3, 2., &[(coal, 100.)]),
            district(4, 1., &[(ore, 10.)]),
        ]));
        let [mine, other, closed, located, workshop] = [1, 2, 3, 4, 5].map(|n| AdminId::from_pixel(n).unwrap());
        let census = BTreeMap::from([(located, 4), (workshop, 6)]);
        // Half the unlocated land is closed: 10 flexible hours, 4 pinned, 6 workshop-only.
        let mut day = ResourceDay::new(0, &slots, 30, 1., &census, |id| id != closed);
        assert_eq!(day.available_labor_hours(), 20.);
        assert_eq!(day.capacity(coal, 2., None), 5.);
        assert_eq!(day.extract(coal, 10., 2., Some(closed)), 0.);
        assert_eq!(day.extract(coal, 10., 0., None), 0.);
        assert_eq!(day.extract(coal, 10., 2., Some(mine)), 2.);
        assert_eq!(day.extract(coal, 10., 2., Some(mine)), 0.);
        assert_eq!(day.extract(ore, 1., 2., Some(mine)), 1.);
        assert_eq!(day.capacity(coal, 2., None), 2.);
        assert_eq!(day.extract(coal, 10., 2., Some(other)), 2.);
        assert_eq!(day.extract(coal, 10., 2., None), 0.);
        assert_eq!(day.extract(ore, 10., 2., None), 2.);
        assert_eq!(day.available_labor_hours(), 6.);
    }

    #[test]
    fn common_orders_leave_located_miners_available_without_moving_workers() {
        let (wheat, coal) = (0, 1);
        let mine = district(1, 1., &[(wheat, 20.), (coal, 3.)]);
        let farm = district(2, 1., &[(wheat, 20.)]);
        let census = BTreeMap::from([(mine.id, 8), (farm.id, 8)]);
        let slots = Arc::new(Catchment::from(vec![mine, farm]));
        let mut day = ResourceDay::new(0, &slots, 16, 1., &census, |_| true);
        assert_eq!(day.extract(wheat, 8., 1., None), 8.);
        assert_eq!(day.extract(coal, 10., 2., None), 3.);
        assert_eq!(day.capacity(coal, 2., None), 0.);
        assert_eq!(day.extract(wheat, 10., 1., None), 2.);
        assert_eq!(day.available_labor_hours(), 0.);

        // A smaller total than the census cannot fund two full shifts.
        let mut limited = ResourceDay::new(0, &slots, 8, 1., &census, |_| true);
        assert_eq!(limited.extract(coal, 3., 2., None), 2.);
        assert_eq!(limited.extract(wheat, 10., 1., None), 4.);
        assert_eq!(limited.available_labor_hours(), 0.);
    }

    fn wheat_market(limit: f64, meals: f64) -> (MacroEconomy, BTreeMap<String, LocalInputs>) {
        let unit = "german_empire";
        let country = CountryInputs {
            income: 2200, confidence: 10_000, agriculture: 100, industry: 100, minerals: [70; 5],
        };
        let catalog = Arc::new(MarketInputs::load(BTreeMap::from([(unit.into(), country)])).unwrap());
        let mut economy = MacroEconomy::initialize(Arc::clone(&catalog), &BTreeMap::from([(unit.into(), 3000)]));
        economy.open_local(std::iter::once(("local", unit, 3000)));
        let slots = Arc::new(Catchment::from(vec![district(1, 1., &[(catalog.indexes["wheat"], limit)])]));
        let node = economy.local.get_mut("local").unwrap();
        for row in node.goods.values_mut() { row.inventory = 0.; }
        node.producer_cash = 100_000.;
        node.household_cash = 10_000.;
        let pop = LocalInputs {
            hours: 100_000., people: 3000., classes: [0., 1., 0., 0., 0.],
            resources: ResourceDay::new(0, &slots, 100_000, 1., &BTreeMap::new(), |_| true),
            reserved_household_cash: [0.; 5], basket: BTreeMap::from([("wheat", meals)]),
            technology: Productivity::default(),
        };
        (economy, BTreeMap::from([("local".into(), pop)]))
    }

    #[test]
    fn short_legs_retain_source_then_bound_paid_loads_and_unloads_without_replay() {
        use super::super::short_legs::{Book,Leg};
        let (economy,mut rows)=wheat_market(1000.,0.);
        let input=rows.get_mut("local").unwrap();
        let id=AdminId::from_pixel(1).unwrap();
        let mut slots=Catchment::from(vec![district(1,1.,&[(0,100.)])]);
        slots.collection=Some(BTreeMap::from([(id,Leg{effort_km:3.})]));
        let slots=Arc::new(slots);
        let mut b=Book::default();
        let mass=economy.inputs.commodities[economy.inputs.indexes["steel"]].unit_mass_kg as f64/1000.;
        b.add(id,"steel",10./mass);
        let mut ledger_total=0;
        let mut receipt_total=0.;
        let mut go=|b:&mut Book,day,dock,cash,crew| {
            input.hours=crew as f64;
            input.resources=ResourceDay::new(day,&slots,crew,1.,&BTreeMap::new(),|_|true);
            let (paid,goods)=b.step(day,dock,cash,input,&economy.inputs).unwrap();
            ledger_total+=paid;
            let received=goods.get("steel").copied().unwrap_or_default();
            receipt_total+=received;
            assert!((b.off_shelf("steel")+receipt_total-10./mass).abs()<1e-12);
            (paid,received)
        };
        assert_eq!(go(&mut b,1,4.,0,100),(0,0.));
        assert_eq!(go(&mut b,2,4.,100,0),(0,0.));
        assert_eq!(go(&mut b,3,4.,100,100),(10,0.));
        assert_eq!(go(&mut b,3,4.,100,100),(0,0.));
        let bytes=serde_json::to_vec(&b).unwrap();
        let mut b:Book=serde_json::from_slice(&bytes).unwrap();
        assert_eq!(bytes,serde_json::to_vec(&b).unwrap());
        assert_eq!(go(&mut b,4,1.,0,100),(0,1./mass));
        assert_eq!(go(&mut b,5,3.,0,100),(0,3./mass));
        assert_eq!(b.paid_centimes,ledger_total);
    }

    #[test]
    fn short_legs_named_unloading_replaces_only_complete_hours_once() {
        use super::super::short_legs::Leg;
        let (mut economy,mut rows)=wheat_market(100.,0.);
        let id=AdminId::from_pixel(1).unwrap();
        let mut sites=Catchment::from(vec![district(1,1.,&[(0,100.)])]);
        sites.collection=Some(BTreeMap::from([(id,Leg{effort_km:3.})]));
        sites.station=Some("station".into());
        let sites=Arc::new(sites);
        let mut ledger=Ledger::initialize_people([("person:buyer",1000)]).unwrap();
        let account="account:short_leg_fixture_carrier";
        ledger.open_firm("firm:short_leg_fixture_carrier",account,0).unwrap();
        let payer=economy.markets["german_empire"].id.clone();
        ledger.buy_from_market("person:buyer",&payer,"opening-stock",1000,0).unwrap();
        let mass=f64::from(economy.inputs.commodities[economy.inputs.indexes["coal"]].unit_mass_kg)/1000.;
        economy.local.get_mut("local").unwrap().short_legs.add(id,"coal",10./mass);
        let carriers=BTreeMap::from([("station".to_owned(),account.to_owned())]);
        let offered=BTreeMap::from([("local".to_owned(),(account.to_owned(),8,1))]);
        let input=rows.get_mut("local").unwrap();
        input.resources=ResourceDay::new(1,&sites,1000,1.,&BTreeMap::new(),|_|true);
        assert_eq!(economy.unloading_hours("local",1),0);
        assert!(economy.collect_short_legs_with_workers(1440,&mut rows,&mut ledger,&carriers,&offered).unwrap().is_empty());
        let fee=economy.local["local"].short_legs.paid_centimes;
        assert!(fee>0);
        assert_eq!(economy.unloading_hours("local",2),2);
        assert_eq!(economy.funded_unloading("local",2,account,&ledger),(2,fee));
        let mut legacy=serde_json::to_value(&economy.local["local"].short_legs).unwrap();
        legacy.as_object_mut().unwrap().remove("manifest");
        legacy.as_object_mut().unwrap().remove("traced");
        let original=std::mem::replace(&mut economy.local.get_mut("local").unwrap().short_legs,
            serde_json::from_value(legacy).unwrap());
        assert!(economy.legacy_unloading("local"));
        assert_eq!(economy.unloading_hours("local",2),2);
        assert_eq!(economy.funded_unloading("local",2,account,&ledger),(0,0));
        economy.local.get_mut("local").unwrap().short_legs=original;
        rows.get_mut("local").unwrap().hours=1.5;
        let done=economy.collect_short_legs_with_workers(2880,&mut rows,&mut ledger,&carriers,&offered).unwrap();
        assert_eq!(done["local"],1);
        assert_eq!(rows["local"].hours,1.);
        assert!((economy.local["local"].goods["coal"].inventory*mass-6.).abs()<1e-9);
        assert_eq!(economy.unloading_hours("local",2),0);
        assert_eq!(economy.funded_unloading("local",3,account,&ledger),(1,fee-fee*6/10));
        assert!(economy.collect_short_legs_with_workers(2880,&mut rows,&mut ledger,&carriers,&offered).unwrap().is_empty());
        assert_eq!(rows["local"].hours,1.);
        assert!(economy.collect_short_legs_with_workers(4320,&mut rows,&mut ledger,&BTreeMap::new(),&offered).unwrap().is_empty());
        assert!(rows["local"].hours<1e-9);
        assert!((economy.local["local"].goods["coal"].inventory*mass-10.).abs()<1e-9);
        assert_eq!(ledger.market_cash(&payer),1000-fee);
        assert_eq!(ledger.cash_conservation(),(1000,1000));
    }

    #[test]
    fn short_legs_spoilage_and_partial_shift_cannot_pledge_the_original_fee() {
        use super::super::short_legs::Leg;
        let (mut economy,mut rows)=wheat_market(100.,0.);
        let id=AdminId::from_pixel(1).unwrap();
        let mut sites=Catchment::from(vec![district(1,1.,&[(0,100.)])]);
        sites.collection=Some(BTreeMap::from([(id,Leg{effort_km:3.})]));
        sites.station=Some("station".into());
        rows.get_mut("local").unwrap().resources=ResourceDay::new(1,&Arc::new(sites),1000,1.,&BTreeMap::new(),|_|true);
        let mut ledger=Ledger::initialize_people([("person:buyer",1000)]).unwrap();
        let account="account:short_leg_fixture_carrier";
        ledger.open_firm("firm:short_leg_fixture_carrier",account,0).unwrap();
        let market=economy.markets["german_empire"].id.clone();
        ledger.buy_from_market("person:buyer",&market,"opening-stock",1000,0).unwrap();
        let mass=f64::from(economy.inputs.commodities[economy.inputs.indexes["wheat"]].unit_mass_kg)/1000.;
        economy.local.get_mut("local").unwrap().short_legs.add(id,"wheat",8./mass);
        let carriers=BTreeMap::from([("station".to_owned(),account.to_owned())]);
        economy.collect_short_legs(1440,&mut rows,&mut ledger,&carriers).unwrap();
        assert_eq!(economy.funded_unloading("local",2,account,&ledger),(2,19));
        let lost=economy.local.get_mut("local").unwrap().short_legs.apply_storage_loss();
        assert!((lost["wheat"]*mass-0.004).abs()<1e-10);
        assert_eq!(economy.funded_unloading("local",2,account,&ledger),(1,18));
        // Only four tonnes fit the actual crew. Their nine cents cannot
        // cover the ten-cent hour even though the original offer could.
        rows.get_mut("local").unwrap().hours=1.;
        let named=BTreeMap::from([("local".to_owned(),(account.to_owned(),1,10))]);
        assert!(economy.collect_short_legs_with_workers(2880,&mut rows,&mut ledger,&carriers,&named).unwrap().is_empty());
        assert_eq!(rows["local"].hours,0.);
        assert_eq!(economy.funded_unloading("local",3,account,&ledger),(0,9));
        assert_eq!(ledger.market_cash(&market),981);
        assert_eq!(ledger.cash_conservation(),(1000,1000));
    }

    #[test]
    fn short_legs_multiday_receipts_follow_actual_carriers_and_close_after_unloading() {
        use super::super::short_legs::{Book,Leg};
        use crate::formal_ledger::{Retention,WINDOW};
        let (mut economy,mut rows)=wheat_market(100.,0.);
        let id=AdminId::from_pixel(1).unwrap();
        let mut ledger=Ledger::initialize_people([("person:buyer",1000)]).unwrap();
        let first="account:long_haul";
        let second="account:nearby_haul";
        ledger.open_firm("firm:long_haul",first,0).unwrap();
        ledger.open_firm("firm:nearby_haul",second,0).unwrap();
        let market=economy.markets["german_empire"].id.clone();
        ledger.buy_from_market("person:buyer",&market,"opening-stock",1000,0).unwrap();
        let mass=f64::from(economy.inputs.commodities[economy.inputs.indexes["coal"]].unit_mass_kg)/1000.;
        let carriers=|account:&str| BTreeMap::from([("station".to_owned(),account.to_owned())]);
        // Both bills reach the same coal shelf on day ten. Yesterday's carrier
        // brought only two tonnes, even though there are ten to unload.
        for (day,km,tonnes,account) in [(1,193.,8.,first),(9,3.,2.,second)] {
            let mut sites=Catchment::from(vec![district(1,1.,&[(0,100.)])]);
            sites.collection=Some(BTreeMap::from([(id,Leg{effort_km:km})]));
            sites.station=Some("station".into());
            rows.get_mut("local").unwrap().resources=ResourceDay::new(day,&Arc::new(sites),10_000,1.,&BTreeMap::new(),|_|true);
            economy.local.get_mut("local").unwrap().short_legs.add(id,"coal",tonnes/mass);
            economy.collect_short_legs(day*1440,&mut rows,&mut ledger,&carriers(account)).unwrap();
        }
        let ticket="local_carriage:1440:local";
        let fee=ledger.payment(ticket).unwrap().amount;
        let other=ledger.payment("local_carriage:12960:local").unwrap().amount;
        let mut live=Retention::default();
        economy.retain_cart_receipts(9*1440-WINDOW,&mut live);
        assert!(live.ids.contains(ticket));
        ledger.close_history(9*1440,live).unwrap();
        let saved=serde_json::to_value(&economy.local["local"].short_legs).unwrap();
        let valid=|book:&Book|book.valid_receipts(&economy.inputs,&ledger,&market,"local",9*1440);
        let book:Book=serde_json::from_value(saved.clone()).unwrap();
        assert!(valid(&book));
        let mut overstated=saved.clone();
        overstated["manifest"]["shares"]["10"]["coal"][0]["fee"]=(fee+1).into();
        assert!(!valid(&serde_json::from_value(overstated).unwrap()));
        let mut damaged=saved;
        damaged["manifest"]["bills"]["1440"]["account"]=second.into();
        assert!(!valid(&serde_json::from_value(damaged).unwrap()));
        economy.local.get_mut("local").unwrap().short_legs=book;
        assert_eq!(economy.funded_unloading("local",9,first,&ledger),(0,0));
        assert_eq!(economy.funded_unloading("local",10,first,&ledger),(2,fee));
        assert_eq!(economy.funded_unloading("local",10,second,&ledger),(0,other));
        let named=|account:&str|BTreeMap::from([("local".to_owned(),(account.to_owned(),2,1))]);
        rows.get_mut("local").unwrap().hours=1.25;
        let done=economy.collect_short_legs_with_workers(10*1440,&mut rows,&mut ledger,
            &carriers(first),&named(first)).unwrap();
        assert_eq!(done["local"],1);
        assert_eq!(rows["local"].hours,1.);
        assert_eq!(economy.funded_unloading("local",11,first,&ledger),(1,fee-fee/2));
        assert_eq!(economy.funded_unloading("local",11,second,&ledger),(0,other-other/2));
        rows.get_mut("local").unwrap().hours=1.25;
        assert!(economy.collect_short_legs_with_workers(11*1440,&mut rows,&mut ledger,
            &carriers(second),&named(second)).unwrap().is_empty());
        assert_eq!(rows["local"].hours,0.);
        assert!((economy.local["local"].goods["coal"].inventory*mass-10.).abs()<1e-9);
        let mut live=Retention::default();
        economy.retain_cart_receipts(19*1440-WINDOW,&mut live);
        assert!(live.ids.is_empty());
        ledger.close_history(19*1440,live).unwrap();
        assert!(ledger.payment(ticket).is_none());
        assert_eq!(ledger.market_cash(&market),1000-fee-other);
        assert_eq!(ledger.cash_conservation(),(1000,1000));
    }

    #[test]
    fn short_legs_actual_fee_and_travel_for_plain_port_versus_inland_mountain() {
        use super::super::short_legs::Leg;
        let case=|leg:Leg| {
            let (mut economy,mut rows)=wheat_market(100.,0.);
            let id=AdminId::from_pixel(1).unwrap();
            let mut sites=Catchment::from(vec![district(1,1.,&[(0,100.)])]);
            sites.collection=Some(BTreeMap::from([(id,leg)]));
            let sites=Arc::new(sites);
            let mut ledger=Ledger::initialize_people([("person:buyer",1000)]).unwrap();
            ledger.open_firm("firm:short_leg_fixture_carrier", "account:short_leg_fixture_carrier", 0).unwrap();
            let payer=economy.markets["german_empire"].id.clone();
            ledger.buy_from_market("person:buyer",&payer,"opening-stock",1000,0).unwrap();
            let mass=economy.inputs.commodities[economy.inputs.indexes["coal"]].unit_mass_kg as f64/1000.;
            let node=economy.local.get_mut("local").unwrap();
            node.short_legs.add(id,"coal",1./mass);
            let mut arrived=None;
            for day in 1..=20 {
                let input=rows.get_mut("local").unwrap();
                input.hours=1000.;input.resources=ResourceDay::new(day,&sites,1000,1.,&BTreeMap::new(),|_|true);
                economy.collect_short_legs(day*1440,&mut rows,&mut ledger,&BTreeMap::new()).unwrap();
                let n=&economy.local["local"];
                assert!((n.goods["coal"].inventory+n.short_legs.off_shelf("coal")-1./mass).abs()<1e-12);
                assert_eq!(ledger.cash_conservation(),(1000,1000));
                if n.goods["coal"].inventory==1./mass {arrived=Some(day);break}
            }
            let cost=economy.local["local"].short_legs.paid_centimes;
            assert_eq!(ledger.market_cash(&payer),1000-cost);
            assert!(ledger.has_payment("local_carriage:1440:local",&Ledger::market_account_id(&payer),
                super::super::TRANSPORT_ACCOUNT,cost,"service_fee","local"));
            (cost,arrived.unwrap())
        };
        let p=case(Leg::overland(4.,1.,0.,0.5));
        let m=case(Leg::overland(56.,19.,0.6,0.9));
        eprintln!("SHORT_LEGS sample near_port={p:?}, inland_mountain={m:?}");
        assert!(p.0<m.0 && p.1<m.1);
    }

    #[test]
    fn l0_seasons_district_harvest_and_market_output_over_365_days() {
        let (mut economy, mut inputs) = wheat_market(100., 0.);
        let registry = serde_json::from_str(include_str!(
            "../../../../data/world_map/historical/admin_id_registry.json"
        )).unwrap();
        let opening = ResourceOpening::load(&economy.inputs, &registry).unwrap();
        let district = |id| &opening.districts[&AdminId::from_pixel(id).unwrap()];
        let wheat = economy.inputs.indexes["wheat"];
        let timber = economy.inputs.indexes["timber"];
        assert!(district(616).crop_day(0).is_none());

        // European, Asian, North and South American districts. The same crew
        // and a standing wheat order isolate harvest timing from demand changes.
        let initial_goods = economy.local["local"].goods.clone();
        economy.local.get_mut("local").unwrap().set_test_factory_order("wheat", 1.);
        economy.settle_local_markets(&inputs).unwrap();
        let daily_plan = economy.local["local"].goods["wheat"].produced;
        assert!(daily_plan > 0.);
        for id in [573, 9544, 9671, 2387] {
            let slot = district(id);
            let slots = Arc::new(Catchment::from(vec![Arc::clone(slot)]));
            let base = |good| slot.limits.iter().find(|&&(i, _)| i == good)
                .map_or(0., |(_, cap)| cap.base);
            assert!(base(wheat) > 0.);
            for day in 0..365 {
                let mut shift = ResourceDay::new(day, &slots, 1_000_000, 1., &BTreeMap::new(), |_| true);
                let factor = slot.crop_day(day).map_or(1., |crop| f64::from(crop.output_bp) / 10_000.);
                let expected = (base(wheat) * (factor * slot.natural_crop_factor)).min(1_000_000.);
                let timber_limit = slot.limits.iter().find(|&&(i, _)| i == timber)
                    .map_or(0., |(_, cap)| cap.base * RenewableDay::new(day, slot.point[1]).factor(cap.renewable));
                assert_eq!(shift.opening_capacity(wheat, 1., slot.id), base(wheat).min(1_000_000.));
                assert_eq!(shift.capacity(wheat, 1., Some(slot.id)), expected);
                assert_eq!(shift.capacity(timber, 1., None), timber_limit.min(1_000_000.));
                let input = inputs.get_mut("local").unwrap();
                input.hours = shift.available_labor_hours();
                input.resources = shift.clone();
                // A district delivery and the local market share a single harvest.
                let first = shift.extract(wheat, expected / 2., 1., Some(slot.id));
                let rest = shift.extract(wheat, 1_000_000., 1., None);
                assert_eq!(first + rest, expected);
                assert_eq!(shift.capacity(wheat, 1., None), 0.);

                let node = economy.local.get_mut("local").unwrap();
                node.goods.clone_from(&initial_goods);
                node.producer_cash = 100_000.;
                node.set_test_factory_order("wheat", 1.);
                economy.settle_local_markets(&inputs).unwrap();
                let row = economy.local["local"].goods["wheat"];
                let (_, month, _) = crate::calendar::date_at_day(day);
                let harvest = if slot.point[1] < 0. { 3..=5 } else { 9..=11 };
                assert_eq!(row.produced > 0., harvest.contains(&month), "district {id}, day {day}");
                assert_eq!(row.inventory, row.produced);
                assert!((row.produced - daily_plan * factor).abs() < 1e-8, "district {id}, day {day}");
                assert!(row.produced <= expected);
            }
        }
    }

    #[test]
    fn l1_sugar_requires_fresh_crop_fuel_and_hours_in_formal_local_clearing() {
        let run = |crop: f64, fuel: f64, hours: u64, open: bool| {
            let (mut economy, mut inputs) = wheat_market(0., 0.);
            let mut slot = district(1, 1., &[]);
            Arc::get_mut(&mut slot).unwrap().sugar_crop.base = crop;
            let slots = Arc::new(Catchment::from(vec![slot]));
            let pop = inputs.get_mut("local").unwrap();
            pop.resources = ResourceDay::new(0, &slots, hours, 1., &BTreeMap::new(), |_| open);
            pop.hours = pop.resources.available_labor_hours();
            let node = economy.local.get_mut("local").unwrap();
            node.goods.get_mut("coal").unwrap().inventory = fuel;
            node.goods.get_mut("sugar").unwrap().set_price(1_000.);
            node.set_test_factory_order("sugar", 10.);
            assert!(!slots.produces(economy.commodity_index("sugar").unwrap()));
            economy.settle_local_markets(&inputs).unwrap();
            let node = &economy.local["local"];
            let sugar = node.goods["sugar"].produced;
            let coal = node.material_turnover.get("coal").copied().unwrap_or_default();
            (sugar, coal, node.worked_hours)
        };
        for (crop, fuel, hours, open) in [
            (0., 10., 10_000, true),
            (10., 0., 10_000, true),
            (10., 10., 0, true),
            (10., 10., 10_000, false),
        ] {
            assert_eq!(run(crop, fuel, hours, open), (0., 0., 0.));
        }
        let (sugar, coal, worked) = run(10., 0.5, 10_000, true);
        assert!(sugar > 0. && sugar <= 1.);
        assert!((coal - 0.5 * sugar).abs() <= 1e-12);
        assert!(worked > 0. && worked <= 10_000.);
        let (sugar, coal, _) = run(100., 0.125, 10_000, true);
        assert!((sugar - 0.25).abs() <= 1e-12);
        assert!((coal - 0.125).abs() <= 1e-12);
    }

    #[test]
    fn l1_primary_routes_require_the_matching_resource_and_worked_hours() {
        use super::super::local::PRIMARY_SHIFT_HOURS;
        assert_eq!(PRIMARY_SHIFT_HOURS.len(), 16);
        for &(good, _) in PRIMARY_SHIFT_HOURS {
            let run = |matching: bool, hours: u64, open: bool| {
                let (mut economy, mut inputs) = wheat_market(0., 0.);
                let resource = economy.commodity_index(if matching { good } else { "wheat" }).unwrap();
                let slots = Arc::new(Catchment::from(vec![district(1, 1., &[(resource, 1.)])]));
                let pop = inputs.get_mut("local").unwrap();
                pop.resources = ResourceDay::new(0, &slots, hours, 1., &BTreeMap::new(), |_| open);
                pop.hours = pop.resources.available_labor_hours();
                let node = economy.local.get_mut("local").unwrap();
                node.set_test_factory_order(good, 1.);
                economy.settle_local_markets(&inputs).unwrap();
                let node = &economy.local["local"];
                (node.goods[good].produced, node.worked_hours)
            };
            assert_eq!(run(false, 100_000, true).0, 0., "{good}: other resource only");
            assert_eq!(run(true, 0, true).0, 0., "{good}: no labor");
            assert_eq!(run(true, 100_000, false).0, 0., "{good}: closed district");
            let (produced, hours) = run(true, 100_000, true);
            assert!(produced > 0. && produced <= 1. && hours > 0., "{good}: {produced} / {hours}");
        }
    }

    #[test]
    fn l1_documented_renewable_site_still_needs_matching_land() {
        let catalog = MarketInputs::load(BTreeMap::new()).unwrap();
        let registry = serde_json::from_str(include_str!(
            "../../../../data/world_map/historical/admin_id_registry.json"
        )).unwrap();
        let raw: Opening = serde_json::from_slice(include_bytes!(
            "../../../../data/world_map/historical/district_resources_1900.json"
        )).unwrap();
        let opening = ResourceOpening::load(&catalog, &registry).unwrap();
        let mut zero_pasture_sites = 0;
        for (id, good, _) in raw.sites.iter().filter(|(_, good, _)| good == "wool") {
            let (_, _, _, _, _, _, pasture, _) = raw.districts.iter()
                .find(|row| row.0 == *id).unwrap();
            if *pasture == 0. {
                zero_pasture_sites += 1;
                let slot = &opening.districts[id];
                let good = catalog.indexes[good];
                assert!(!slot.supports_working_capacity(good, 1));
                let slots = Arc::new(Catchment::from(vec![Arc::clone(slot)]));
                let mut day = ResourceDay::new(0, &slots, 100_000, 1., &BTreeMap::new(), |_| true);
                assert_eq!(day.extract(good, 1., 1., None), 0.);
            }
        }
        assert!(zero_pasture_sites > 0, "opening must exercise the legacy-site conflict");
    }

    #[test]
    fn l1_raw_sugar_crop_is_a_finite_same_shift_resource() {
        let mut slot = district(1, 1., &[]);
        Arc::get_mut(&mut slot).unwrap().sugar_crop.base = 10.;
        let slots = Arc::new(Catchment::from(vec![slot]));
        let mut day = ResourceDay::new(0, &slots, 160, 1., &BTreeMap::new(), |_| true);
        assert_eq!(day.available_labor_hours(), 160.);
        assert_eq!(day.sugar_crop_capacity(16.), 10.);
        assert_eq!(day.harvest_sugar_crop_for_mill(6., 16.), 6.);
        assert_eq!(day.harvest_sugar_crop_for_mill(6., 16.), 4.);
        assert_eq!(day.harvest_sugar_crop_for_mill(1., 16.), 0.);
        assert_eq!(day.available_labor_hours(), 0.);
    }

    #[test]
    fn p495c_shift_reallocates_real_harvest_and_buys_grain() {
        let (mut economy, mut pop) = wheat_market(10., 1.);
        let slots = Arc::new(Catchment::from(vec![district(1, 1., &[
            (economy.commodity_index("wheat").unwrap(), 10.),
            (economy.commodity_index("tea").unwrap(), 10.),
        ])]));
        pop.get_mut("local").unwrap().resources =
            ResourceDay::new(0, &slots, 100_000, 1., &BTreeMap::new(), |_| true);
        let prices = economy.local["local"].goods.clone();
        let mut before = [0.; 2];
        for day in 1..=91 {
            let node = economy.local.get_mut("local").unwrap();
            node.goods.clone_from(&prices);
            node.producer_cash = 1e9;
            node.nutrition = if day == 91 { 0.7 } else { 1. };
            // At zero tax, 10x tea still nets 0.9 * 0.72 * 11000 / 2567 = 2.78
            // per hour, below 1.2 * 120 / 40 = 3.60 for wheat. Use the ordinary
            // quote ceiling and floor for the profitable case (1.11 > 0.90).
            node.goods.get_mut("tea").unwrap().set_price(prices["tea"].unit_price() * 4.);
            node.goods.get_mut("wheat").unwrap().set_price(prices["wheat"].unit_price() / 4.);
            node.set_test_factory_order("tea", 0.1);
            economy.settle_local_markets(&pop).unwrap();
            let node = &economy.local["local"];
            let output = ["wheat","tea"].map(|id| node.goods[id].produced);
            match day {
                89 => before = output,
                90 => {
                    assert!(output[0] < before[0] && output[1] > before[1]);
                    assert!(node.funded_household_orders("wheat")[0] > 0.);
                }
                91 => assert_eq!(output, before),
                _ => {}
            }
        }
    }

    #[test]
    fn v164_household_forecast_counts_only_available_named_deliveries() {
        use crate::formal_macro::{local::energy, MaterialOrder};

        for (origin_milli, held, rice_on_shelf) in [(0, 0., 1.), (1000, 0., 0.), (0, 0.5, 0.5)] {
            // The named rice harvest is complete. Only wheat remains to be grown.
            let (mut economy, mut inputs) = wheat_market(10., 0.);
            inputs.get_mut("local").unwrap().basket = BTreeMap::from([("rice", 2.)]);
            economy.industrial_output_milli.insert("local".into(), BTreeMap::from([("rice".into(), 1000)]));
            if origin_milli > 0 {
                economy.local.get_mut("local").unwrap().named_origin_milli.insert("rice".into(), origin_milli);
            }
            if held > 0. {
                economy.industrial_orders.entry("local".into()).or_default().insert("rice".into(),
                    MaterialOrder { ordered: held, next_batch: held, ..Default::default() });
            }
            economy.settle_local_markets(&inputs).unwrap();
            let (meals, _) = economy.household_flows("local").unwrap();
            let rice = &economy.inputs.commodities[economy.inputs.indexes["rice"]];
            let wheat_kg = (2. - rice_on_shelf) * f64::from(rice.unit_mass_kg) * energy("rice") / energy("wheat");
            assert!((meals.available_to_retain_kg - wheat_kg).abs() < 1e-8,
                "rice on shelf {rice_on_shelf}, retained {} kg instead of {wheat_kg}", meals.available_to_retain_kg);
            assert_eq!(economy.local["local"].goods["rice"].produced, 1.);
        }
    }

    #[test]
    fn v164_household_forecast_limits_wheat_by_district_hours() {
        use crate::formal_macro::local::energy;

        for (hours, harvest, gap) in [(20, 0.5, 1.), (60, 1.5, 0.)] {
            let (mut economy, mut inputs) = wheat_market(10., 2.);
            let wheat = economy.inputs.indexes["wheat"];
            let maize = economy.inputs.indexes["maize"];
            let slots = Arc::new(Catchment::from(vec![
                district(1, 1., &[(wheat, 10.)]),
                district(2, 1., &[(maize, 10.)]),
            ]));
            let census = BTreeMap::from([(AdminId::from_pixel(1).unwrap(), hours)]);
            let pop = inputs.get_mut("local").unwrap();
            pop.resources = ResourceDay::new(0, &slots, hours + 100, 1., &census, |_| true);
            pop.hours = pop.resources.available_labor_hours();
            // At 40 h/t, 20 hours add only 0.5 t to the 0.25 t opening stock
            // and 0.25 t delivery. At 1 h/t both shifts would quote all 10 t.
            economy.local.get_mut("local").unwrap().goods.get_mut("wheat").unwrap().inventory = 0.25;
            economy.industrial_output_milli.insert("local".into(), BTreeMap::from([("wheat".into(), 250)]));
            economy.settle_local_markets(&inputs).unwrap();
            let (meals, _) = economy.household_flows("local").unwrap();
            let maize_needed = gap * energy("wheat") / energy("maize");
            assert!((meals.available_to_retain_kg - (harvest + maize_needed) * 1000.).abs() < 1e-8);
            assert!((economy.local["local"].goods["wheat"].produced - (harvest + 0.25)).abs() < 1e-8);
        }
    }

    #[test]
    fn p69_harvest_feeds_smallholders_before_cash_checkout() {
        for (limit, kept, shortage) in [(0.5, 0.5, 0.5), (10., 1., 0.)] {
            let (mut economy, pop) = wheat_market(limit, 1.);
            economy.settle_local_markets(&pop).unwrap();
            let node = &economy.local["local"];
            let row = node.goods["wheat"];
            let (meals, cash) = economy.household_flows("local").unwrap();
            assert_eq!(meals.available_to_retain_kg, kept * 1000.);
            assert_eq!(row.consumed, kept);
            assert_eq!(row.unmet, shortage);
            assert_eq!(row.inventory, row.produced - kept);
            assert_eq!(node.public_flows("wheat"), (shortage, row.inventory));
            if shortage == 0. { assert!(row.inventory > 0.); }
            assert_eq!(node.funded_household_orders("wheat"), [0., shortage]);
            assert_eq!((cash.spent_centimes, cash.food_grams), (0, 0));
        }
    }

    #[test]
    fn p69_mill_withdrawal_consumes_stock_without_a_wheat_trade() {
        let (mut economy, pop) = wheat_market(0., 0.);
        let node = economy.local.get_mut("local").unwrap();
        node.goods.get_mut("wheat").unwrap().inventory = 20.;
        node.goods.get_mut("coal").unwrap().inventory = 10.;
        node.goods.get_mut("flour").unwrap().set_price(500.);
        node.set_test_factory_order("flour", 1.);
        let price = node.goods["wheat"].price_ticks();
        economy.settle_local_markets(&pop).unwrap();
        economy.close_trade_day(1);
        let node = &economy.local["local"];
        let used = node.material_turnover["wheat"];
        assert!(used > 0. && node.goods["flour"].produced > 0.);
        assert_eq!(node.goods["wheat"].inventory, 20. - used);
        assert_eq!(node.goods["wheat"].price_ticks(), price);
        assert_eq!(node.public_flows("wheat"), (0., 0.));
        assert_eq!(economy.daily_trades(crate::formal_macro::MarketScope::Local("local"), "wheat"),
            vec![(1, None)]);
    }

    #[test]
    fn scarce_raw_materials_gain_output_after_repricing_with_the_same_shift_and_cash() {
        const UNIT: &str = "german_empire";
        let country = CountryInputs {
            income: 2200, confidence: 10_000, agriculture: 100, industry: 100, minerals: [70; 5],
        };
        let catalog = Arc::new(MarketInputs::load(BTreeMap::from([(UNIT.into(), country)])).unwrap());
        let run = |good: &str, reprice: bool| {
            let mut economy = MacroEconomy::initialize(Arc::clone(&catalog), &BTreeMap::from([(UNIT.into(), 3000)]));
            let mut ledger = Ledger::initialize_people([("person:buyer", 1000)]).unwrap();
            economy.open_local(std::iter::once(("local", UNIT, 3000)));
            let slots = Arc::new(Catchment::from(vec![
                district(1, 1., &[(catalog.indexes[good], 10.)]),
                district(2, 99., &[(catalog.indexes["wheat"], 100.)]),
            ]));
            let shift = |hours| {
                let resources = ResourceDay::new(0, &slots, hours, 1., &BTreeMap::new(), |_| true);
                BTreeMap::from([("local".into(), LocalInputs {
                    hours: resources.available_labor_hours(), resources,
                    people: 3000., classes: [1., 0., 0., 0., 0.], reserved_household_cash: [0.; 5],
                    basket: BTreeMap::new(), technology: Productivity::default(),
                })])
            };
            economy.set_test_local_inventory("local", good, 0.);
            economy.set_test_local_inventory("local", "wheat", 0.);
            let node = economy.local.get_mut("local").unwrap();
            let base = node.goods[good].unit_price();
            node.set_test_factory_order(good, 1.5);
            economy.settle_local_markets(&shift(0)).unwrap();
            let node = economy.local.get_mut("local").unwrap();
            assert_eq!(node.goods[good].produced, 0.);
            assert!(node.goods[good].unit_price() > base);
            // Only the control reverses the shortage quote. Both shifts face
            // the same funded orders, empty shelves and binding labor budget.
            if !reprice {
                node.goods.get_mut(good).unwrap().set_price(base);
            }
            let price = node.goods[good].unit_price();
            node.set_test_factory_order("wheat", 3.);
            economy.settle_local_markets(&shift(1200)).unwrap();
            let node = &economy.local["local"];
            let output = node.goods[good].produced;
            let wheat = node.goods["wheat"].produced;
            assert!((node.worked_hours - 1200.).abs() < 1e-8, "{good}");
            assert_eq!(node.goods[good].inventory, output);
            assert!(output > 0. && output <= 10.);

            let market = &economy.markets()[UNIT];
            let audit = market.wholesale_reserve_audit.unwrap();
            assert_eq!(audit.opening + audit.inflow - audit.rebate - audit.working_capital, audit.closing);
            let market_id = market.id.clone();
            let (_, paid) = economy.credit_purchase(UNIT, "local", good, 100, |amount| {
                ledger.buy_from_market("person:buyer", &market_id, good, amount, 0)
            }).unwrap();
            assert!(paid > 0);
            assert_eq!(ledger.market_cash(&market_id), paid);
            assert_eq!(economy.local["local"].goods[good].inventory, output - 0.1);
            let (cash, budget) = ledger.cash_conservation();
            assert_eq!(cash - budget, 0);
            println!("{good} price={price:.4} output={output:.6} wheat={wheat:.6}");
            (output, wheat)
        };
        for good in ["coal", "iron_ore", "raw_cotton", "crude_petroleum"] {
            let (base, wheat) = run(good, false);
            let (higher, less_wheat) = run(good, true);
            assert!(higher > base && less_wheat < wheat, "{good}: {base} -> {higher}, wheat {wheat} -> {less_wheat}");
        }
    }

    #[test]
    fn unlocated_labor_remains_available_to_non_extractive_work() {
        let day = ResourceDay::new(0, &Arc::default(), 3_650, 1. / 365., &BTreeMap::new(), |_| true);
        assert_eq!(day.available_labor_hours(), 10.);
        assert_eq!(day.capacity(0, 1., None), 0.);
    }

    #[test]
    fn contested_census_without_resource_slots_is_not_unlocated_or_redistributed() {
        let extraction = AdminId::from_pixel(1).unwrap();
        let external = AdminId::from_pixel(2).unwrap();
        let slots = Arc::new(Catchment::from(vec![Arc::new(DistrictSlots {
            id: extraction, polity: "fixture".into(), parent: None, point: [0., 0.],
            land: 1., cropland_m2: 0, limits: vec![(0, DailyLimit { base: 1_000., crop: false, uses_cropland: false, renewable: RenewableSeason::Steady })],
            sugar_crop: DailyLimit { base: 0., crop: false, uses_cropland: false, renewable: RenewableSeason::Steady }, sea_salt_milli: 0, natural_crop_factor: 1.0, eligible_limits_milli: BTreeMap::new(),
        })]));

        // Ten located extraction hours, twenty located workshop hours, and
        // five genuinely unlocated hours. Contest closes only the twenty.
        let census = BTreeMap::from([(extraction, 3_650), (external, 7_300)]);
        let open = ResourceDay::new(0, &slots, 12_775, 1. / 365., &census, |_| true);
        assert_eq!(open.available_labor_hours(), 35.);
        assert_eq!(open.capacity(0, 1., None), 10.);
        let closed = ResourceDay::new(0, &slots, 12_775, 1. / 365., &census, |id| id != external);
        assert_eq!(closed.available_labor_hours(), 15.);
        assert_eq!(closed.capacity(0, 1., None), 10.);

        // Without a census for the resource district, only the five unlocated
        // hours may move there; the twenty contested hours cannot be reassigned.
        let census = BTreeMap::from([(external, 7_300)]);
        let closed = ResourceDay::new(0, &slots, 9_125, 1. / 365., &census, |id| id != external);
        assert_eq!(closed.available_labor_hours(), 5.);
        assert_eq!(closed.capacity(0, 1., None), 5.);
        let closed = ResourceDay::new(0, &Arc::default(), 7_300, 1. / 365., &census, |_| false);
        assert_eq!(closed.available_labor_hours(), 0.);
        // Known workshops are all closed: the five unlocated hours have no
        // operating district, even though this market has no extraction slots.
        let closed = ResourceDay::new(0, &Arc::default(), 9_125, 1. / 365., &census, |_| false);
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
            let mut idle = ResourceDay::new(0, &catchment, 0, 1., &BTreeMap::new(), |_| true);
            assert_eq!(idle.extract(good, 100., 1., None),0.);
            let mut staffed = ResourceDay::new(0, &catchment, 10, 1., &BTreeMap::new(), |_| true);
            let expected = if row.available_1900_bp == 0 {0.} else {10.};
            assert_eq!(staffed.extract(good, 100., 1., None),expected,"{}",row.name);
            assert_eq!(staffed.extract(good, 100., 1., None),0.);
            let mut closed = ResourceDay::new(0, &catchment, 1000, 1., &BTreeMap::new(), |_| false);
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
            let available: BTreeMap<_,_> = slot.limits.iter().map(|&(i,cap)| (catalog.commodities[i].commodity_id.as_str(),(cap.base*1000.).round() as u64)).collect();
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

#[cfg(test)]
#[test]
fn batch2_surveyed_deep_coal_requires_a_pumped_shift() {
    let mut site=MineShift{slot:0,sea_salt:0,available:25000,shallow:1000,mined:0,factor:1.0,lift:0.};
    assert_eq!(site.capacity(500.,1.,false),1000);
    site.mined=1000;
    assert_eq!(site.capacity(500.,1.,false),0);
    assert_eq!(site.capacity(500.,1.,true),24000);
    assert_eq!(site.capacity(0.,1.,true),0);
    site.mined=25000;
    assert_eq!(site.capacity(500.,1.,false),0);
    assert_eq!(site.capacity(500.,1.,true),0);
}
