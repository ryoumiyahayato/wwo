//! Opening geography only. The census owns people and household identities; the
//! atlas owns district slots. Join the two once, in their common economic unit.
use super::*;
use crate::formal_bootstrap::{pre_batch_x_zeros, EconomicOpening};

type DistrictMarkets = BTreeMap<AdminId, (String, Arc<MarketScope>)>;
type Centers = BTreeMap<AdminId, String>;
type Shares = BTreeMap<String, Vec<(String, u64)>>;
pub(super) const GAP_UNITS: [&str; 4] = ["qing_empire", "cshapes_gw_750", "cshapes_gw_840", "cshapes_gw_850"];

pub(super) type DistrictShares = BTreeMap<String, BTreeMap<String, Vec<(AdminId, u64)>>>;

// Read only the physical areas and the historical label crosswalk. Neither
// regional headcounts nor balances are taken from this reference: the loaded
// census (including later disaggregations) alone supplies those values.
#[derive(Default)]
struct Sources {
    areas: BTreeMap<AdminId, (f64, f64)>,
    historical: BTreeMap<String, String>,
    settlement: BTreeMap<AdminId, u64>,
    unlocated_leaves: BTreeSet<String>,
}

fn sources(revision: EconomicOpening) -> &'static Sources {
    use serde::Deserialize;
    use std::sync::OnceLock;
    #[derive(Deserialize)]
    struct Areas {
        districts: Vec<(AdminId, String, f64, f64, f64, f64, f64, f64)>,
    }
    #[derive(Deserialize)]
    struct Countries {
        countries: Vec<Country>,
    }
    #[derive(Deserialize)]
    struct Country {
        entity_id: String,
        units: Vec<String>,
    }
    #[derive(Deserialize)]
    struct Catalogue {
        groups: Vec<Group>,
    }
    #[derive(Deserialize)]
    struct Group {
        unit_id: String,
        units: Vec<Row>,
        #[serde(default)]
        statistical_aggregates: Vec<Row>,
    }
    #[derive(Deserialize)]
    struct Row {
        unit_id: String,
        wwo_admin_label: Option<String>,
        #[serde(default)]
        geographically_unlocated: bool,
    }
    static LEGACY: OnceLock<Sources> = OnceLock::new();
    static BATCH_X: OnceLock<Sources> = OnceLock::new();
    let cache = if revision.is_legacy() { &LEGACY } else { &BATCH_X };
    cache.get_or_init(|| {
        let mut source = Sources::default();
        let area: Areas = serde_json::from_slice(include_bytes!(
            "../../../../../../data/world_map/historical/district_resources_1900.json"
        ))
        .expect("validated regional land registry");
        let rollback = revision.is_legacy().then(|| pre_batch_x_zeros()
            .expect("validated legacy baselines"));
        for (id, _, _, _, crops, forest, pasture, coast) in area.districts {
            let [crops, forest, pasture, coast] = if rollback.is_some_and(|row| row.districts.contains(&id)) {
                [0.; 4]
            } else {
                [crops, forest, pasture, coast]
            };
            source.areas.insert(id, (crops, crops + forest + pasture + coast));
            if let Some(weight) = settlement_weight(id, crops, forest, pasture) {
                source.settlement.insert(id, weight);
            }
        }
        let countries: Countries = serde_json::from_slice(include_bytes!(
            "../../../../../../data/world_map/historical/historical_admin1_1900.json"
        ))
        .expect("historical administrative names");
        let mut index = BTreeMap::new();
        for country in countries.countries {
            for (i, name) in country.units.into_iter().enumerate() {
                index.insert(format!("{}:label:{}", country.entity_id, i + 1), name);
            }
        }
        // The current manifest inherits these dated geographic labels through
        // the v43 reference. Only join an actual member of that same root.
        let reference: Catalogue = serde_json::from_slice(include_bytes!(
            "../../../../../../data/historical_population_1900/opening_v43.json"
        ))
        .expect("historical administrative label keys");
        for group in reference.groups {
            for row in group.units.into_iter().chain(group.statistical_aggregates) {
                if row.geographically_unlocated {
                    source.unlocated_leaves.insert(row.unit_id.clone());
                }
                let Some(id) = row.wwo_admin_label else { continue };
                if id
                    .split_once(":label:")
                    .is_some_and(|(root, _)| root == group.unit_id)
                {
                    if let Some(name) = index.get(&id) {
                        source.historical.insert(row.unit_id, label(name));
                    }
                }
            }
        }
        source
    })
}

// These weights distribute an existing balance; they are not a census or
// a productivity multiplier. Do not add coastal kilometres to square km.
fn settlement_weight(id: AdminId, crops: f64, forest: f64, pasture: f64) -> Option<u64> {
    use crate::resource_geography::{Coverage, district_natural_traits};
    let traits = district_natural_traits(id)?;
    if !matches!(traits.coverage, Coverage::Resource | Coverage::ResourcePoint | Coverage::ZeroMapped) {
        return None;
    }
    let dry_land = crops + forest + pasture;
    if dry_land <= 0. {
        return None;
    }
    let farm = 0.25 + 0.75 * traits.soil_fertility_index.unwrap_or(0.5);
    let water = 0.25 + 0.75 * traits.water_availability_index.unwrap_or(0.5);
    let desert = 1.0 - 0.9 * traits.desert_fraction.unwrap_or(0.);
    let frost = 1.0 - 0.9 * traits.permafrost_fraction.unwrap_or(0.);
    let slope = 1.0 / (1.0 + traits.mean_slope_deg.unwrap_or(0.) / 30.);
    let coast = 1.0 + 0.35 * traits.coastal_fraction.unwrap_or(0.);
    let base = crops * (1. + farm) + pasture * 0.35 + forest * 0.08;
    Some((100. * base * water * desert * frost * slope * coast).round().max(1.) as u64)
}

pub(super) fn settlement_share(world: &InitialWorld, unit: &str, id: AdminId) -> Option<(u64,u64)> {
    let weights = &sources(world.economic_opening).settlement;
    let total = world.district_resources.districts.iter().filter(|(_, slot)| slot.polity == unit)
        .filter_map(|(key, _)| weights.get(key)).sum();
    Some((*weights.get(&id)?, total))
}

fn district_weights(
    world: &InitialWorld,
    unit: &str,
    ids: &[AdminId],
    centers: &Centers,
) -> BTreeMap<String, Vec<(AdminId, u64)>> {
    let mut result = BTreeMap::<String, Vec<_>>::new();
    for &id in ids {
        let opening = &world.administrative_opening;
        if !opening.market_regions.contains_key(&id) {
            continue;
        }
        let owner = opening.initial.get(id).and_then(|s| s.legal_polity_id.as_deref());
        if owner.is_some_and(|id| {
            let id = id.strip_prefix("state:").unwrap_or(id);
            id != unit && world.sources.polity_population_bindings().get(id).is_none_or(|u| u != unit)
        }) {
            continue;
        }
        if let Some(&weight) = sources(world.economic_opening).settlement.get(&id) {
            result.entry(centers[&id].clone()).or_default().push((id, weight));
        }
    }
    for rows in result.values_mut() {
        rows.sort_unstable_by_key(|&(id, weight)| (weight, id));
    }
    result
}

// Exact integer partition of residents and hours within one market. The
// source roster and the cohorts stay whole; no resident is cloned or posted.
pub(super) fn district_portions(total: u64, rows: &[(AdminId, u64)]) -> impl Iterator<Item = (AdminId, u64)> + '_ {
    let sum = rows.iter().map(|&(_, weight)| weight).sum();
    let mut prefix = 0;
    let mut previous = 0;
    rows.iter().map(move |&(id, weight)| {
        prefix += weight;
        let end = portion(total, prefix, sum);
        let count = end - previous;
        previous = end;
        (id, count)
    })
}

fn usable(world: &InitialWorld, id: AdminId) -> bool {
    sources(world.economic_opening).areas.get(&id).is_some_and(|&(_, land)| land > 0.)
}

fn routed(world: &InitialWorld, unit: &str, place: &str) -> bool {
    world.transport.freight_station(place).is_some() && world.transport.freight_unit(place) == Some(unit)
}

// An administrative point and a historical freight hub can be two names for
// one city. Keep both node IDs (stock, shipments), but only one physical owner.
fn sites<'a>(
    world: &InitialWorld,
    nodes: &'a BTreeMap<String, Node>,
    unit: &str,
) -> BTreeMap<&'a str, [f64; 2]> {
    let net = world.transport.network();
    let mut points = BTreeMap::new();
    for (id, node) in nodes {
        if node.unit != unit {
            continue;
        }
        let Some(place) = id.strip_prefix("market:center:") else {
            continue;
        };
        // V5 binds a single registered pool. Do not use its new rail stop
        // to redirect adjacent census districts or resource catchments.
        if world.economic_opening.baku_rail() && id == BAKU_MARKET { continue; }
        // The two Burma oil stations receive only their documented share
        // after the other British India census pools have been aligned.
        if world.economic_opening.industrial_feeders()
            && super::rangoon::stock_market(unit, place).is_some() { continue; }
        let Some(point) = super::market_coordinates(world, place) else {
            continue;
        };
        if !routed(world, unit, place) {
            continue;
        }
        let route = net.routing_node(place).unwrap_or(place);
        let best = points.entry(route).or_insert((id.as_str(), point));
        if place.starts_with("place:") && !best.0.starts_with("market:center:place:") {
            *best = (id, point);
        }
    }
    points.into_values().collect()
}

fn reach(center: &str) -> f64 {
    let km: f64 = match super::market_tier(center) {
        Some(2) => 50.,
        Some(3) => 20.,
        _ => 222.,
    };
    (km / (2. * 6371.)).sin().powi(2)
}

fn locate(
    world: &InitialWorld,
    unit: &str,
    ids: &[AdminId],
    sites: &BTreeMap<&str, [f64; 2]>,
    centers: &mut Centers,
) {
    let domestic = &world.macro_economy.markets()[unit].id;
    let rural_route = world
        .transport
        .network()
        .area_node(unit)
        .is_some_and(|p| routed(world, unit, p));
    let slots = &world.district_resources.districts;
    // Same angular radius as source-only market catchments. A remote area
    // uses its real area station rather than donating all farms to a capital.
    // A capital can fall between coarse district centroids. Bind its
    // closest inhabited land in the polity before the ordinary radius test.
    let capital = world.transport.network().market_capital(unit)
        .filter(|_| super::PLAN.capital_units.contains(unit))
        .map(|p| format!("market:center:{p}"));
    let seat = capital.as_ref().and_then(|center| {
        let point = *sites.get(center.as_str())?;
        ids.iter().copied().filter(|id| usable(world, *id))
            .min_by(|a,b| distance_order(slots[a].point, point).total_cmp(&distance_order(slots[b].point, point)))
    });
    let atlas = &world.administrative_opening;
    for &id in ids {
        if world.economic_opening.rangoon_opening() && !world.economic_opening.industrial_feeders() {
            if let Some(center) = super::rangoon::district_market(unit, id) {
                centers.insert(id, center.to_owned());
                continue;
            }
        }
        if Some(id) == seat {
            centers.insert(id, capital.clone().unwrap());
            continue;
        }
        // A district's explicit census parent and a registered local station
        // together outrank the atlas' alphabetical tie-break. This picks a
        // service market, not an estimate of the station town's population.
        if let Some(parent) = slots[&id].parent.as_deref() {
            let mut exact = sites.keys().copied().filter(|center| {
                let place = center.strip_prefix("market:center:").unwrap();
                atlas.places.get(place) == Some(&id) && world.population.partition_at(place) == Some(parent)
            });
            if let (Some(center), None) = (exact.next(), exact.next()) {
                #[cfg(test)]
                if centers[&id] != center {
                    eprintln!(
                        "P73 CROSSWALK district={} pool={parent} old={} new={center}",
                        id.index(),
                        centers[&id]
                    );
                }
                centers.insert(id, center.to_owned());
                continue;
            }
        }
        // Keep the atlas' chosen local city when the same district registers
        // several towns. A centroid is not better evidence than that binding.
        if sites.contains_key(centers[&id].as_str())
            && centers[&id]
                .strip_prefix("market:center:")
                .and_then(|p| atlas.places.get(p))
                == Some(&id)
        {
            continue;
        }
        let point = slots[&id].point;
        let nearest = sites
            .iter()
            .map(|(&center, &p)| {
                let registered = center
                    .strip_prefix("market:center:")
                    .and_then(|place| atlas.places.get(place))
                    == Some(&id);
                (!registered, distance_order(point, p), center)
            })
            .filter(|(outside, d, center)| !*outside || !rural_route || *d <= reach(center))
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(b.2)));
        let center = nearest
            .map_or(domestic.as_str(), |(_, _, center)| center);
        centers.insert(id, center.to_owned());
    }
    // Two registered towns may be in the same coarse polygon. A neighbouring,
    // unanchored district within normal reach may supply the second catchment.
    // Never duplicate a slot or evict another town from its only district.
    let mut counts = BTreeMap::<String, usize>::new();
    for id in ids {
        *counts.entry(centers[id].clone()).or_default() += 1;
    }
    for (&center, &p) in sites {
        if counts.contains_key(center) {
            continue;
        }
        let nearest = ids
            .iter()
            .filter_map(|id| {
                let old = &centers[id];
                if counts[old] <= 1 || !usable(world, *id) {
                    return None;
                }
                if old
                    .strip_prefix("market:center:")
                    .and_then(|place| atlas.places.get(place))
                    == Some(id)
                {
                    return None;
                }
                let d = distance_order(slots[id].point, p);
                (d <= reach(center)).then_some((*id, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, _)) = nearest {
            let old = centers.insert(id, center.to_owned()).unwrap();
            *counts.get_mut(&old).unwrap() -= 1;
            counts.insert(center.to_owned(), 1);
        }
    }
}

fn label(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .trim_end_matches(" province")
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

#[derive(Default)]
struct Crosswalk {
    keys: BTreeMap<String, BTreeSet<AdminId>>,
    labels: BTreeMap<String, BTreeSet<AdminId>>,
    registered: BTreeSet<AdminId>,
}

impl Crosswalk {
    fn build(world: &InitialWorld, ids: &[AdminId]) -> Self {
        let mut map = Self::default();
        let opening = &world.administrative_opening;
        map.registered.extend(ids);
        for &id in ids {
            let slot = &world.district_resources.districts[&id];
            let region = opening.region_id(id);
            let parent = region.and_then(|key| world.population.administrative_parent(key).ok().flatten());
            for key in [
                region,
                slot.parent.as_deref(),
                parent,
                world.sources.district_census.get(&id).map(String::as_str),
            ]
            .into_iter()
            .flatten()
            {
                map.keys.entry(key.into()).or_default().insert(id);
            }
            for name in [
                opening.market_regions.get(&id).map(|r| r.name.as_str()),
                region.and_then(|r| crate::display_names::entity_ref("admin1", r, true)),
            ]
            .into_iter()
            .flatten()
            {
                map.labels.entry(label(name)).or_default().insert(id);
            }
        }
        map
    }

    fn key(&self, world: &InitialWorld, key: &str) -> Option<Vec<AdminId>> {
        if let Some(ids) = self.keys.get(key) {
            return Some(ids.iter().copied().collect());
        }
        let &id = world.district_resources.by_region.get(key)?;
        self.registered.contains(&id).then_some(vec![id])
    }

    fn territory(&self, world: &InitialWorld, pool: &str, unit: &str) -> Option<Vec<AdminId>> {
        if pool == unit {
            return None;
        }
        if let Some(ids) = self.key(world, pool) {
            return Some(ids);
        }
        // A named city within a statistical province is a separate observed
        // leaf. The remainder of that province uses the statistical parent.
        let net = world.transport.network();
        let explicit: Vec<_> = world
            .administrative_opening
            .places
            .iter()
            .filter_map(|(place, &id)| {
                (self.registered.contains(&id)
                    && (world.population.partition_at(place) == Some(pool)
                        || net.population_at(place) == Some(pool)))
                .then_some(id)
            })
            .collect();
        if !explicit.is_empty() {
            return Some(explicit);
        }
        let path = world.population.opening_geography(pool);
        for &(key, _) in path.iter().rev().skip(1) {
            if let Some(ids) = self.key(world, key) {
                return Some(ids);
            }
        }
        for &(key, _) in path.iter().rev() {
            if let Some(ids) = sources(world.economic_opening)
                .historical
                .get(key)
                .and_then(|name| self.labels.get(name))
            {
                // A historical district can contain several registered cities.
                // Use their actual adjacent cells, not duplicated land records.
                return Some(ids.iter().copied().collect());
            }
        }
        // Only match within this unit and only when the name is unambiguous.
        for &(_, name) in path.iter().rev() {
            if let Some(ids) = self.labels.get(&label(name)).filter(|ids| ids.len() == 1) {
                return Some(ids.iter().copied().collect());
            }
        }
        None
    }
}

// Integer area weights, not synthetic persons. A non-arable fishing, mining
// or pastoral catchment retains its recorded physical endowment.
fn weights(world: &InitialWorld, ids: &[AdminId], centers: &Centers) -> Vec<(String, u64)> {
    let mut areas = BTreeMap::<&str, (f64, f64)>::new();
    for &id in ids {
        let (crop, land) = sources(world.economic_opening).areas[&id];
        let area = areas.entry(&centers[&id]).or_default();
        area.0 += crop;
        area.1 += land;
    }
    let mut shares: Vec<_> = areas
        .into_iter()
        .filter_map(|(id, (crop, land))| {
            let measure = if crop > 0. { crop } else { land };
            let area = (measure * 100.).round() as u64;
            (area > 0).then(|| (id.to_owned(), area))
        })
        .collect();
    shares.sort_by_key(|(_, area)| *area);
    shares
}

pub(super) fn align(
    world: &InitialWorld,
    nodes: &BTreeMap<String, Node>,
    districts: &mut DistrictMarkets,
    centers: &mut Centers,
    primary: &mut BTreeMap<String, String>,
    fixed: &mut BTreeMap<String, AdminId>,
) -> (Shares, DistrictShares, BTreeMap<String, String>) {
    let mut shares = Shares::new();
    let mut district_shares = DistrictShares::new();
    let mut settlement_centers = BTreeMap::new();
    let mut grouped = BTreeMap::<&str, Vec<AdminId>>::new();
    for (&id, center) in centers.iter() {
        grouped.entry(&nodes[center].unit).or_default().push(id);
    }
    let mut pools = BTreeMap::<&str, Vec<(&str, u64)>>::new();
    for (pool, n) in world.population.resident_pools() {
        if let Some(unit) = world.market_unit_for_population(pool) {
            let count = world.population.admitted_opening(pool).map_or(n, |estimate| {
                if pool == unit && world.population.residence_parent(pool).is_none() {
                    0
                } else {
                    estimate
                        .research_unlocated_balance
                        .unwrap_or(estimate.population_value)
                }
            });
            pools.entry(unit).or_default().push((pool, count));
        }
    }
    for (unit, ids) in grouped {
        let Some(rows) = pools.get(unit) else {
            continue;
        };
        let city = sites(world, nodes, unit);
        locate(world, unit, &ids, &city, centers);
        let map = Crosswalk::build(world, &ids);
        let mut served = BTreeSet::new();
        let mut observed = BTreeSet::new();
        let mut plan = Vec::new();
        for &(pool, n) in rows {
            let mut territory = map.territory(world, pool, unit);
            // Explicitly registered municipal leaves have priority over a
            // province-wide label; an area's default node is never a town.
            if pool != unit && map.key(world, pool).is_none() {
                let net = world.transport.network();
                let station = net
                    .population_node(pool)
                    .and_then(|p| net.routing_node(p))
                    .filter(|&p| {
                        net.population_at(p) == Some(pool)
                            && net.node(p).is_some_and(|x| x.kind == NodeKind::City)
                    });
                if let Some(route) = station {
                    if let Some((&center, &point)) = city.iter().find(|(s, _)| {
                        s.strip_prefix("market:center:").and_then(|p| net.routing_node(p)) == Some(route)
                    }) {
                        let local = ids
                            .iter()
                            .filter(|id| centers[*id] == center && usable(world, **id))
                            .map(|&id| {
                                (
                                    id,
                                    distance_order(world.district_resources.districts[&id].point, point),
                                )
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1));
                        if let Some((id, _)) = local {
                            territory = Some(vec![id]);
                        }
                    }
                }
            }
            if n > 0 {
                if let Some(districts) = &territory {
                    observed.extend(districts.iter().copied());
                }
            }
            plan.push((pool, n, territory));
        }
        // Multiple registered towns can share one historical polygon. Their
        // adjacent unclaimed physical cells participate in that same province;
        // never double-count a parcel or swallow another census observation.
        let mut adjacent = BTreeSet::new();
        for (pool, _, territory) in &mut plan {
            let Some(cells) = territory else {
                continue;
            };
            if !world
                .population
                .opening_geography(pool)
                .iter()
                .any(|(id, _)| sources(world.economic_opening).historical.contains_key(*id))
            {
                continue;
            }
            let siblings: BTreeSet<_> = city
                .keys()
                .copied()
                .filter(|center| {
                    center
                        .strip_prefix("market:center:")
                        .and_then(|p| world.administrative_opening.places.get(p))
                        .is_some_and(|id| cells.contains(id))
                })
                .collect();
            if siblings.len() < 2 {
                continue;
            }
            for &id in &ids {
                if !observed.contains(&id) && siblings.contains(centers[&id].as_str()) {
                    cells.push(id);
                    adjacent.insert(id);
                }
            }
        }
        observed.extend(adjacent);
        // A residual population is not a second national census. Prefer the
        // as-yet unclaimed land of the unit. No state- or city-specific rule.
        let residual: Vec<_> = ids.iter().copied().filter(|id| !observed.contains(id)).collect();
        let mut fallback = weights(world, &residual, centers);
        let share = |rows: &[(String, u64)]| rows.iter().map(|(_, w)| u128::from(*w)).sum::<u128>();
        let total = rows.iter().map(|(_, n)| u128::from(*n)).sum::<u128>();
        let unplaced = plan
            .iter()
            .filter(|(_, _, land)| land.is_none())
            .map(|(_, n, _)| u128::from(*n))
            .sum::<u128>();
        let entire = weights(world, &ids, centers);
        // A tiny unclaimed sliver is not evidence that all unlocated residents
        // live there. Fall back to the complete in-country support footprint.
        if fallback.is_empty() || share(&fallback) * total < share(&entire) * unplaced {
            fallback = entire;
        }
        let unpartitioned = world.population.partitions(unit).next().is_none();
        let mut sibling_districts = BTreeMap::<&str, BTreeSet<AdminId>>::new();
        for (pool, _, territory) in &plan {
            if let Some(ids) = territory {
                let path = world.population.opening_geography(pool);
                if let Some((scope, _)) = path.iter().rev().nth(1) {
                    sibling_districts.entry(scope).or_default().extend(ids);
                }
            }
        }
        for (pool, n, mut territory) in plan {
            let residual_leaf = GAP_UNITS.contains(&unit) && sources(world.economic_opening).unlocated_leaves.contains(pool);
            let path = residual_leaf.then(|| world.population.opening_geography(pool));
            let statistical_parent = path.as_ref().and_then(|path| path.iter().rev().nth(1));
            let mut row = territory
                .as_deref()
                .map(|ids| weights(world, ids, centers))
                .unwrap_or_default();
            let net = world.transport.network();
            let station = net
                .population_node(pool)
                .and_then(|id| net.routing_node(id))
                .filter(|&id| {
                    net.unit_at(id) == Some(unit) && net.node(id).is_some_and(|x| x.kind == NodeKind::City)
                });
            if row.is_empty() && pool != unit {
                if let Some(point) = station.and_then(|p| world.place_coordinates(p)) {
                    if let Some((id, _)) = ids
                        .iter()
                        .filter_map(|id| {
                            let slot = &world.district_resources.districts[id];
                            usable(world, *id).then_some((id, distance_order(slot.point, point)))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1))
                    {
                        row.push((centers[id].clone(), 1));
                    }
                }
            }
            if row.is_empty() {
                row.clone_from(&fallback);
            }
            // In-flight migration contracts and demographic fractions use the
            // original census address, before either spatial refinement.
            let account = row.last().map(|(id, _)| id).or_else(|| primary.get(pool)).cloned();
            if territory.is_none() {
                if let Some((scope, _)) = statistical_parent {
                    territory = sibling_districts.get(scope).map(|ids| ids.iter().copied().collect());
                    if let Some(ids) = &territory {
                        let scoped = weights(world, ids, centers);
                        if !scoped.is_empty() { row = scoped; }
                    }
                }
            }
            let scope_resolved = statistical_parent.is_none() || territory.is_some();
            // Project the documented opening coverage gaps, not a second
            // census. Already geographically identified observations win.
            if n > 0 && scope_resolved
                && (pool == unit && (unpartitioned || GAP_UNITS.contains(&unit)) || residual_leaf)
            {
                let all = district_weights(world, unit, &ids, centers);
                let open = district_weights(world, unit, &residual, centers);
                let weight = |plan: &BTreeMap<String, Vec<(AdminId, u64)>>|
                    plan.values().flatten().map(|&(_, w)| u128::from(w)).sum::<u128>();
                let planned = if let Some(territory) = territory.as_deref() {
                    district_weights(world, unit, territory, centers)
                } else if !open.is_empty() && weight(&open) * total >= weight(&all) * unplaced {
                    open
                } else {
                    all
                };
                if !planned.is_empty() {
                    row = planned.iter().map(|(center, weights)|
                        (center.clone(), weights.iter().map(|&(_, w)| w).sum::<u64>())).collect();
                    row.sort_by_key(|(_, weight)| *weight);
                    district_shares.insert(pool.to_owned(), planned);
                    fixed.remove(pool);
                }
            }
            let Some((main, _)) = row.last() else {
                continue;
            };
            if let Some(account) = account.filter(|id| id != main) {
                settlement_centers.insert(pool.to_owned(), account);
            }
            primary.insert(pool.to_owned(), main.clone());
            // Keep exact pre-existing district assignments only. A provincial
            // representative must not lock all its workers to a single site.
            if row.len() > 1 || fixed.get(pool).is_some_and(|id| centers.get(id) != Some(main)) {
                fixed.remove(pool);
            }
            if n > 0 {
                served.extend(row.iter().map(|(id, _)| id.clone()));
            }
            if row.len() > 1 {
                shares.insert(pool.to_owned(), row);
            }
        }
        // If the census is exhaustive, genuinely uninhabited land can still
        // supply a neighbouring inhabited market. Keep all original stock IDs.
        let domestic = &world.macro_economy.markets()[unit].id;
        for &id in &ids {
            let current = &centers[&id];
            if served.contains(current) || served.is_empty() {
                continue;
            }
            let point = world.district_resources.districts[&id].point;
            let nearby = served
                .iter()
                .filter_map(|s| {
                    let p = city.get(s.as_str())?;
                    Some((s, distance_order(point, *p)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let to = nearby
                .filter(|(_, d)| !served.contains(domestic) || *d <= 1_f64.to_radians().sin().powi(2))
                .map(|(s, _)| s)
                .or_else(|| served.get(domestic))
                .or_else(|| served.first())
                .unwrap();
            centers.insert(id, to.clone());
        }
        for id in ids {
            let center = &centers[&id];
            let place = center.strip_prefix("market:center:").map(str::to_owned);
            let level = if place.is_none() {
                MarketLevel::Domestic
            } else if place
                .as_ref()
                .and_then(|p| world.administrative_opening.places.get(p))
                == Some(&id)
            {
                MarketLevel::District
            } else {
                MarketLevel::Regional
            };
            districts.insert(
                id,
                (
                    center.clone(),
                    Arc::new(MarketScope {
                        level,
                        center_place: place,
                        domestic_market_id: domestic.clone(),
                    }),
                ),
            );
        }
    }
    (shares, district_shares, settlement_centers)
}

// Prefix differences retain every last resident and hour. All products are
// widened before division; the largest cell is last to receive the remainder.
fn portion(n: u64, weight: u64, sum: u64) -> u64 {
    (u128::from(n) * u128::from(weight) / u128::from(sum.max(1))) as u64
}

impl MarketBook {
    pub(in crate::formal_bootstrap) fn settlement_market(&self, pool: &str) -> Option<&String> {
        self.settlement_centers.get(pool).or_else(|| self.pool_markets.get(pool))
    }

    // Split only the anonymous population. Named residents all count at the
    // primary market, including when its anonymous share rounds down to zero.
    pub(in crate::formal_bootstrap) fn resident_portions<'a>(
        &'a self,
        pool: &str,
        primary: &'a String,
        residents: u64,
        named: u64,
    ) -> impl Iterator<Item = (&'a String, u64, u64)> + 'a {
        self.portions(pool, primary, residents - named).into_iter().map(move |(center, background)| {
            let count = background + if center == primary { named } else { 0 };
            (center, count, background)
        })
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn p73_land(id: AdminId) -> (f64, f64) {
        sources(EconomicOpening::BatchX).areas[&id]
    }

    /// Read the same local scenario rates the unsplit census pool would see.
    /// Aggregate before daily rounding: the source pool still has exactly one
    /// exposure, carry, cohort posting and journal identity.
    pub(in crate::formal_bootstrap) fn local_rates(
        &self,
        pool: &str,
        primary: &String,
        exposure: u64,
        sample: impl Fn(&str) -> [f64; 3],
    ) -> [f64; 3] {
        if exposure == 0 || !self.pool_shares.contains_key(pool) {
            return sample(primary);
        }
        let mut rates = [0.; 3];
        for (center, n) in self.portions(pool, primary, exposure) {
            if n == 0 {
                continue;
            }
            let fraction = n as f64 / exposure as f64;
            for (sum, local) in rates.iter_mut().zip(sample(center)) {
                *sum += fraction * local;
            }
        }
        rates
    }

    pub(in crate::formal_bootstrap) fn portions<'a>(
        &'a self,
        pool: &str,
        primary: &'a String,
        n: u64,
    ) -> Vec<(&'a String, u64)> {
        let Some(row) = self.pool_shares.get(pool) else {
            return vec![(primary, n)];
        };
        let sum = row.iter().map(|(_, w)| w).sum();
        let mut prefix = 0;
        let mut previous = 0;
        row.iter()
            .map(|(center, w)| {
                prefix += w;
                let end = portion(n, prefix, sum);
                let slice = end - previous;
                previous = end;
                (center, slice)
            })
            .collect()
    }
}

// Consume exactly a row's share of the remaining class totals. This preserves
// both margins: every class count and every market's assigned head count.
pub(super) fn split_classes(classes: &mut [u64; 5], take: u64) -> [u64; 5] {
    let total = classes.iter().sum();
    let mut prefix = 0;
    let mut previous = 0;
    std::array::from_fn(|i| {
        prefix += classes[i];
        let end = portion(take, prefix, total);
        let slice = end - previous;
        classes[i] -= slice;
        previous = end;
        slice
    })
}

pub(super) fn pro_rata(n: u64, before: u64, after: u64, sum: u64) -> u64 {
    portion(n, after, sum) - portion(n, before, sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn p73_alignment_apportionment_preserves_both_margins() {
        for classes in [[7, 5, 3, 2, 1], [0, 0, 0, 0, 3], [900_000_000, 6, 4, 1, 1]] {
            let n = classes.iter().sum::<u64>();
            let mut left = classes;
            let mut sums = [0; 5];
            let mut hours = 0;
            let mut before = 0;
            for end in [n / 7, n / 3, n / 2, n] {
                let part = split_classes(&mut left, end - before);
                assert_eq!(part.iter().sum::<u64>(), end - before);
                for i in 0..5 {
                    sums[i] += part[i];
                }
                hours += pro_rata(u64::MAX, before, end, n);
                before = end;
            }
            assert_eq!(sums, classes);
            assert_eq!(hours, u64::MAX);
        }
    }
}
