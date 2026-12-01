use crate::administrative::{AdminId, DistrictMarketQuote, MarketLevel, MarketScope};
use crate::formal_clock::MINUTES_PER_DAY;
use crate::formal_population::households::NeedPeriod;
use crate::transport::NodeKind;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use super::InitialWorld;

#[derive(Clone, Default)]
pub struct MarketPopulation {
    pub residents: u64,
    pub(in crate::formal_bootstrap) classes: [u64; 5],
    pub(in crate::formal_bootstrap) background: u64,
    pub annual_civilian_labor_hours: u64,
    pub(in crate::formal_bootstrap) district_hours: BTreeMap<AdminId,u64>,
    pub worked_hours_last_day: f64,
    pub disposable_income_centimes_last_day: f64,
    pub nutrition_bp: u16,
    pub basic_needs_fulfilled_bp: u16,
    pub cumulative_famine_deaths: u64,
    pub pending_arrivals: u64,
    pub pending_departures: u64,
    pub(in crate::formal_bootstrap) household_demand: BTreeMap<&'static str, f64>,
}

#[derive(Clone)]
pub(in crate::formal_bootstrap) struct Node {
    pub(in crate::formal_bootstrap) unit: String,
    pub(in crate::formal_bootstrap) population: MarketPopulation,
    pub(in crate::formal_bootstrap) resources: crate::formal_macro::resources::CatchmentSlots,
    pub(in crate::formal_bootstrap) quotes: BTreeMap<String, Arc<DistrictMarketQuote>>,
    pub(super) index: Option<i64>,
}

impl Node {
    fn new(unit: &str) -> Self {
        Self {
            unit: unit.into(),
            population: MarketPopulation::default(),
            resources: Arc::default(),
            quotes: BTreeMap::new(),
            index: None,
        }
    }
}

#[derive(Clone)]
pub(in crate::formal_bootstrap) struct MarketBook {
    pub(in crate::formal_bootstrap) districts: BTreeMap<AdminId, (String, Arc<MarketScope>)>,
    pub(in crate::formal_bootstrap) nodes: BTreeMap<String, Node>,
    pub(in crate::formal_bootstrap) resource_centers: BTreeMap<AdminId,String>,
    pub(super) readable: BTreeSet<String>,
    pub(super) domestic_prices: BTreeMap<String, i64>,
    pub(in crate::formal_bootstrap) pool_markets: BTreeMap<String, String>,
    pool_districts: BTreeMap<String,AdminId>,
    population_stamp: Option<(i64, bool, bool, usize, u64, u64)>,
    stamp: Option<(i64, usize, u64, u64, u64, u64, usize, usize)>,
}

struct Center<'a> {
    place: &'a str,
    point: [f64; 2],
    city: bool,
}

impl MarketBook {
    pub(super) fn open(world: &InitialWorld) -> Self {
        let roster = (!world.macro_economy.local.is_empty()).then(|| {
            world.macro_economy.local.keys().map(String::as_str).collect()
        });
        Self::open_for_saved_roster(world, roster.as_ref())
    }

    pub(in crate::formal_bootstrap) fn open_for_saved_roster(
        world: &InitialWorld, roster: Option<&BTreeSet<&str>>,
    ) -> Self {
        let opening = &world.administrative_opening;
        let economy = world.macro_economy.markets();
        let network = world.transport.network();
        // A newly routed intermediate stop must not split an existing account
        // when a save predates its promotion from an identity to a city. Keep
        // its old population/resource scope; all stock and money stay in the
        // saved accounts. The actual station and railway remain operational.
        // Only admitted service stops with an existing domestic account qualify;
        // every other missing/unknown catchment still fails strict restoration.
        let legacy_stops: BTreeSet<_> = network.admitted_rail_stops().filter(|place| {
            let Some(domestic) = network.unit_at(place).and_then(|unit| economy.get(unit)) else {
                return false;
            };
            roster.is_some_and(|saved| saved.contains(domestic.id.as_str())
                && !saved.contains(format!("market:center:{place}").as_str()))
        }).collect();
        let mut district_units = BTreeMap::<_, BTreeSet<_>>::new();
        let mut anchors = BTreeMap::<_, Vec<_>>::new();
        let mut pool_districts = BTreeMap::<_, BTreeSet<_>>::new();
        for (place, &id) in &opening.places {
            if legacy_stops.contains(place.as_str()) { continue; }
            let Some(unit) = world.market_unit_at(place) else {
                continue;
            };
            district_units.entry(id).or_default().insert(unit);
            if let Some(pool) = world
                .population
                .partition_at(place)
                .or_else(|| network.population_at(place).filter(|pool| *pool != unit))
            {
                pool_districts.entry(pool).or_default().insert(id);
            }
            let Some(point) = world.place_coordinates(place) else {
                continue;
            };
            let city = network
                .routing_node(place)
                .and_then(|node| network.node(node))
                .is_some_and(|node| node.kind == NodeKind::City);
            let center = Center { place, point, city };
            anchors.entry(unit).or_default().push(center);
        }

        let mut nodes: BTreeMap<_, _> = economy
            .iter()
            .map(|(unit, market)| (market.id.clone(), Node::new(unit)))
            .collect();
        let mut districts = BTreeMap::new();
        let mut named_districts = BTreeMap::new();
        // The political crosswalk limits the catchment. A unique place binding
        // can provide the market unit when that crosswalk is absent.
        for (&id, region) in &opening.market_regions {
            let polity = opening
                .initial
                .get(id)
                .and_then(|state| state.legal_polity_id.as_deref())
                .or_else(|| region.market_polity());
            let unit = polity
                .and_then(|id| {
                    world
                        .sources
                        .polity_population_bindings()
                        .get(id.strip_prefix("state:").unwrap_or(id))
                })
                .map(String::as_str)
                .or_else(|| {
                    district_units
                        .get(&id)
                        .filter(|units| units.len() == 1)?
                        .first()
                        .copied()
                });
            let Some(unit) = unit else {
                continue;
            };
            let Some(domestic) = economy.get(unit) else {
                continue;
            };
            let candidates = anchors.get(unit).into_iter().flatten();
            let local = candidates
                .clone()
                .filter(|center| opening.places.get(center.place) == Some(&id))
                .min_by_key(|center| (!center.city, center.place));
            let nearby = || {
                let point = bounds_center(region.bounds?)?;
                candidates.filter(|center| center.city).min_by(|a, b| {
                    distance_order(point, a.point)
                        .total_cmp(&distance_order(point, b.point))
                        .then(a.place.cmp(b.place))
                })
            };
            let (center, level) = match local {
                Some(center) => (
                    Some(center),
                    if region.level == 2 {
                        MarketLevel::District
                    } else {
                        MarketLevel::Regional
                    },
                ),
                None => nearby().map_or((None, MarketLevel::Domestic), |center| {
                    (Some(center), MarketLevel::Regional)
                }),
            };
            let market_id = center.map_or_else(
                || domestic.id.clone(),
                |center| format!("market:center:{}", center.place),
            );
            nodes
                .entry(market_id.clone())
                .or_insert_with(|| Node::new(unit));
            let scope = MarketScope {
                level,
                center_place: center.map(|center| center.place.to_owned()),
                domestic_market_id: domestic.id.clone(),
            };
            districts.insert(id, (market_id, Arc::new(scope)));
            if let Some(region_id) = opening.region_id(id) {
                named_districts.insert(region_id, id);
            }
        }

        let mut pool_markets = BTreeMap::new();
        let mut census_districts = BTreeMap::new();
        let mut geographic_centers = BTreeMap::<String, BTreeSet<String>>::new();
        let mut located_centers = BTreeMap::<AdminId, BTreeSet<String>>::new();
        for (pool, _) in world.population.resident_pools() {
            let Some(unit) = world.market_unit_for_population(pool) else {
                continue;
            };
            let market_for = |id: AdminId| {
                let (center, _) = districts.get(&id)?;
                (nodes[center].unit == unit).then(|| center.clone())
            };
            let place_district = || {
                let ids = pool_districts.get(pool).filter(|ids| ids.len() == 1)?;
                ids.first().copied()
            };
            let old_mapped = (pool != unit).then_some(pool).and_then(|pool| {
                named_districts.get(pool).copied().or_else(place_district)
            });
            let station = || {
                let route = network.routing_node(network.population_node(pool)?)?;
                (pool != unit && !legacy_stops.contains(route)
                    && network.node(route)?.kind == NodeKind::City && network.unit_at(route) == Some(unit))
                    .then(|| format!("market:center:{route}"))
            };
            let old_center = old_mapped.and_then(market_for).or_else(station);
            if let Some(id) = &old_center {
                // Retain every old stock/paid-shipment station, even when a
                // provincial routing stop is not evidence of urban residence.
                nodes.entry(id.clone()).or_insert_with(|| Node::new(unit));
            }
            let source_district = |scope: &str| {
                world.district_resources.by_region.get(scope).copied()
                    .or_else(|| named_districts.get(scope).copied())
            };
            let urban = world.population.opening_is_urban_municipality(pool);
            let geography = world.population.opening_geography(pool);
            // Census revisions split states/provinces into finer accounts.
            // Their immutable statistical_parent still owns the registered
            // resource geography: e.g. US states, Scotland/Ireland and Kiev.
            let projection = if pool == unit { None } else {
                source_district(pool).map(|id| (pool, id))
                    .or_else(|| {
                        // A declared city inside a province is only a route
                        // access point unless the pool is an urban municipality
                        // or the resource catalogue supplies that census scope.
                        (urban || world.district_resources.census_regions.contains(pool))
                            .then(place_district).flatten().map(|id| (pool, id))
                    })
                    .or_else(|| geography.iter().rev().filter(|(scope, _)| *scope != pool)
                        .find_map(|&(scope, _)| source_district(scope).map(|id| (scope, id))))
            };
            let district = projection.map(|(_, id)| id);
            let center = district.and_then(|id| {
                let (center, _) = districts.get(&id)?;
                (nodes[center].unit == unit).then(|| center.clone())
            }).or_else(|| {
                // A city can serve a documented provincial catchment without
                // turning the province into urban residents. In source-only
                // atlases its source district may be absent, while the declared
                // census access point is still registered under an older ID.
                projection.is_some().then(|| old_center.clone()).flatten()
            }).or_else(|| urban.then(station).flatten()).or_else(|| {
                // Otherwise use the registered resource point when available;
                // an unlocated national aggregate cannot be put at its capital.
                let slot = world.district_resources.districts.get(&district?)?;
                let nearest = anchors.get(unit)?.iter().filter(|c| c.city)
                    .map(|c| (c.place, distance_order(slot.point, c.point)))
                    .min_by(|a, b| a.1.total_cmp(&b.1))?;
                (nearest.1 <= 1_f64.to_radians().sin().powi(2))
                    .then(|| format!("market:center:{}", nearest.0))
            }).unwrap_or_else(|| economy[unit].id.clone());
            nodes.entry(center.clone()).or_insert_with(|| Node::new(unit));
            if let Some((scope, id)) = projection {
                // Preserve the explicit place/admin association as well as the
                // authoritative resource ID (Tokyo/Washington source-only
                // archives retain older place districts). This applies only
                // when a real urban or regional source projection exists,
                // never to all districts nearest an inhabited city.
                if let Some(place_id) = old_mapped {
                    located_centers.entry(place_id).or_default().insert(center.clone());
                }
                geographic_centers.entry(scope.to_owned()).or_default().insert(center.clone());
                // A province-wide account spans its subordinate districts;
                // it must not pin all of its workers to one chosen child.
                if !world.district_resources.census_regions.contains(scope) {
                    census_districts.insert(pool.to_owned(), id);
                }
            }
            pool_markets.insert(pool.to_owned(), center);
        }
        let mut census_centers = located_centers;
        for (pool, &id) in &census_districts {
            census_centers.entry(id).or_default().insert(pool_markets[pool].clone());
        }
        // Native restore rebuilds this book after population movements and
        // workshop construction. Geography must depend on the immutable opening
        // evidence, not on whichever balances happen to exist at reload time.
        let opening_centers: BTreeSet<_> = world.population.resident_pools()
            .filter(|(pool, _)| {
                let Some(estimate) = world.population.admitted_opening(pool) else {
                    // Legacy catalogue roots without a finer historical opening
                    // retain their domestic accounting scope.
                    return economy.contains_key(*pool);
                };
                let partitioned = if world.population.parent_unit(pool) == Some(*pool) {
                    world.population.partitions(pool)
                        .filter_map(|(child, _, _)| world.population.admitted_opening(child))
                        .map(|child| child.population_value).sum()
                } else { 0 };
                estimate.population_value > partitioned
            })
            .filter_map(|(pool, _)| pool_markets.get(pool).map(String::as_str)).collect();
        let mut industrial_centers = BTreeMap::<AdminId, BTreeSet<String>>::new();
        for plant in world.enterprise_opening.industry.values() {
            if let Some(center) = pool_markets.get(&plant.labor_pool)
                .filter(|center| nodes[*center].unit == plant.polity) {
                industrial_centers.entry(plant.district_id).or_default().insert(center.clone());
            }
        }
        // When an urban account and a wider rural account share one source
        // district, retain the wider domestic scope rather than let the city
        // absorb the whole endowment. Never choose among unrelated cities.
        let agreed_center = |candidates: Option<&BTreeSet<String>>, unit: &str, current: &str| {
            let valid: Vec<_> = candidates.into_iter().flatten()
                .filter(|candidate| nodes[*candidate].unit == unit).collect();
            if valid.len() == 1 { Some(valid[0].as_str().to_owned()) }
            else if valid.iter().any(|center| center.as_str() == economy[unit].id) {
                Some(economy[unit].id.clone())
            } else if valid.iter().any(|center| center.as_str() == current) {
                Some(current.to_owned())
            } else { None }
        };
        let scope_center = |scope: &str, unit: &str, current: &str| {
            pool_markets.get(scope).filter(|center| nodes[*center].unit == unit).cloned()
                .or_else(|| agreed_center(geographic_centers.get(scope), unit, current))
        };
        // Population at a nearest city does not prove that every district in
        // the country belongs to that city's census catchment. Resolve each
        // district using its own opening census/industrial evidence; otherwise
        // keep unlocated rural resources with the same country's rural workers.
        let resolved_center = |id: AdminId, center: &str| -> Option<String> {
            let unit = &nodes[center].unit;
            let domestic = &economy[unit].id;
            let census = agreed_center(census_centers.get(&id), unit, center)
                .or_else(|| opening.region_id(id).and_then(|region| scope_center(region, unit, center)))
                .or_else(|| world.district_resources.districts.get(&id)
                    .and_then(|slot| slot.parent.as_deref()).and_then(|parent| scope_center(parent, unit, center)));
            let industrial: Vec<_> = industrial_centers.get(&id).into_iter().flatten()
                .filter(|candidate| nodes[*candidate].unit == *unit).collect();
            census.or_else(|| match industrial.as_slice() {
                [center] => Some(center.as_str().to_owned()),
                [] => opening_centers.contains(domestic.as_str()).then(|| domestic.clone()),
                // Conflicting documented labor pools need a finer binding;
                // choosing one arbitrarily would move another plant's workers.
                _ => None,
            }).filter(|next| next != center)
        };
        for (&id, (center, scope)) in &mut districts {
            if let Some(next) = resolved_center(id, center) {
                let domestic = economy[&nodes[&next].unit].id.clone();
                *scope = Arc::new(MarketScope {
                    level: if next == domestic { MarketLevel::Domestic } else { MarketLevel::Regional },
                    center_place: next.strip_prefix("market:center:").map(str::to_owned),
                    domestic_market_id: domestic,
                });
                *center = next;
            }
        }
        // Keep all existing city nodes for saved stock, reservations and route
        // references. No population, inventory or endowment is copied between
        // them; stock delivery still uses the freight system.
        // Source-only openings can still resolve the nearby freight city from its
        // registered coordinates. Distant rural districts retain the area station.
        let mut cities = BTreeMap::<_,Vec<_>>::new();
        for (id, node) in &nodes {
            if let Some(point) = id.strip_prefix("market:center:").and_then(|p| world.place_coordinates(p)) {
                cities.entry(node.unit.as_str()).or_default().push((id, point));
            }
        }
        let mut resource_centers = BTreeMap::new();
        let mut district_slots = BTreeMap::<String, Vec<_>>::new();
        for (&id, slot) in &world.district_resources.districts {
            let center = districts.get(&id).map(|(center, _)| center.clone()).or_else(|| {
                // Headless worlds use the same source scope as the full atlas.
                // No fallback may cross the opening's political crosswalk.
                let unit = world.sources.polity_population_bindings().get(&slot.polity)?;
                let domestic = &economy.get(unit)?.id;
                if let Some(center) = agreed_center(census_centers.get(&id), unit, domestic) {
                    return Some(center);
                }
                if let Some(center) = opening.region_id(id).and_then(|region| scope_center(region, unit, domestic)) {
                    return Some(center);
                }
                if let Some(center) = slot.parent.as_deref().and_then(|parent| scope_center(parent, unit, domestic)) {
                    return Some(center);
                }
                let nearby = cities.get(unit.as_str()).into_iter().flatten()
                    .map(|(id, point)| (*id, distance_order(slot.point, *point)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                nearby.filter(|(_, distance)| *distance <= 1_f64.to_radians().sin().powi(2))
                    .map(|(id, _)| id.clone()).or_else(|| Some(domestic.clone()))
            });
            if let Some(center) = center {
                // Coordinates, polity, rights and physical daily limits remain
                // on the original unique slot; only its catchment reference changes.
                let center = resolved_center(id, &center).unwrap_or(center);
                resource_centers.insert(id, center.clone());
                district_slots.entry(center).or_default().push(Arc::clone(slot));
            }
        }
        for (center, resources) in district_slots {
            nodes.get_mut(&center).expect("district resource market").resources = Arc::new(resources.into());
        }
        Self {
            districts,
            resource_centers,
            nodes,
            pool_markets,
            pool_districts:census_districts,
            readable: BTreeSet::new(),
            domestic_prices: BTreeMap::new(),
            population_stamp: None,
            stamp: None,
        }
    }

    fn current_stamp(world: &InitialWorld) -> (i64, usize, u64, u64, u64, u64, usize, usize) {
        (
            world.clock().current_day(),
            world.population.journal_revision(),
            world.macro_economy.stock_revision(),
            world.migration.revision,
            world.service.cohort_revision(),
            world.transport.network().availability_revision(),
            world.diplomatic_events().len(),
            world.territorial_events().len(),
        )
    }

    pub(super) fn refresh(&mut self, world: &InitialWorld) -> bool {
        let economy = &world.macro_economy;
        let stamp = Self::current_stamp(world);
        let changed = self.stamp != Some(stamp);
        if changed {
            self.recalculate(world);
            self.stamp = Some(stamp);
        }
        let new_access = economy
            .markets()
            .keys()
            .any(|unit| self.readable.contains(unit) != world.can_read_polity_record(unit));
        if new_access {
            self.readable = economy
                .markets()
                .keys()
                .filter(|id| world.can_read_polity_record(id))
                .cloned()
                .collect();
        }
        changed || new_access
    }

    fn current_population_stamp(world: &InitialWorld) -> (i64, bool, bool, usize, u64, u64) {
        let date = world.clock().current_date();
        // The two cohort age models change at New Year and on the last day of the year.
        (date.year, (date.month, date.day) == (1, 1), (date.month, date.day) == (12, 31),
            world.population.journal_revision(), world.service.cohort_revision(), world.migration.revision)
    }

    pub(in crate::formal_bootstrap) fn collect_population(&mut self, world: &InitialWorld) {
        let clock = world.clock();
        let stamp = Self::current_population_stamp(world);
        if self.population_stamp == Some(stamp) { return; }
        self.population_stamp = Some(stamp);
        let economy = &world.macro_economy;
        for node in self.nodes.values_mut() {
            node.population = MarketPopulation::default();
        }
        for (pool, residents) in world.population.resident_pools() {
            let Some(market_id) = self.pool_markets.get(pool) else {
                continue;
            };
            if residents == 0 {
                continue;
            }
            let population = &mut self.nodes.get_mut(market_id).unwrap().population;
            let (hours, needs) = world.population.market_household_inputs(
                pool,
                residents,
                clock,
                world.migration_reserved_at(pool),
                |id| world.service.cohort_serving(pool, id) + world.migration_reserved_cohort(pool,Some(id)),
                |id| economy.household_catalogue_rate(id),
            );
            for (count, n) in population.classes.iter_mut().zip(world.population.market_classes(pool, residents)) { *count += n; }
            population.residents += residents;
            population.background += residents - world.population.named_in_pool(pool);
            population.annual_civilian_labor_hours += hours;
            if let Some(&district)=self.pool_districts.get(pool) { *population.district_hours.entry(district).or_default() += hours; }
            for need in needs {
                let Some(good) = need.commodity_id else {
                    continue;
                };
                let daily = match need.period {
                    NeedPeriod::Day => need.quantity,
                    NeedPeriod::Year => need.quantity / 365.0,
                    NeedPeriod::Occupancy => continue,
                };
                *population.household_demand.entry(good).or_default() += daily;
            }
        }
        for (source, destination, members) in world.market_migrations() {
            if self.pool_markets.get(source) == self.pool_markets.get(destination) {
                continue;
            }
            // Reserved groups remain in the origin's resident pool until arrival.
            if let Some(id) = self.pool_markets.get(source) {
                self.nodes
                    .get_mut(id)
                    .unwrap()
                    .population
                    .pending_departures += members;
            }
            if let Some(id) = self.pool_markets.get(destination) {
                self.nodes.get_mut(id).unwrap().population.pending_arrivals += members;
            }
        }
    }

    /// The same price inputs serve the published map and an immediate transaction.
    /// A stale display cache never becomes the transaction's price authority.
    pub(in crate::formal_bootstrap) fn current_quote(&self, world: &InitialWorld, center: &str, id: &str) -> Option<DistrictMarketQuote> {
        // After the first settlement, pricing and trade premiums use the local
        // day's recorded flows. Only opening quotes need reconstructed households.
        if world.macro_economy.last_settlement_hour() == 0
            && self.population_stamp != Some(Self::current_population_stamp(world)) {
            let mut current = self.clone();
            current.collect_population(world);
            return current.current_quote(world, center, id);
        }
        let node = self.nodes.get(center)?;
        if self.stamp == Some(Self::current_stamp(world)) {
            if let Some(quote) = node.quotes.get(id).filter(|q| q.valid_at(world.clock().snapshot().total_minutes)) {
                return Some((**quote).clone());
            }
        }
        let good = world.macro_economy.district_commodities().find(|good| good.id == id)?;
        let mut quote = Self::base_quote(world, center, node, &good)?;
        if world.macro_economy.bulk_terms(id).is_some() {
            let policy = world.trade_policy();
            if !policy.is_empty() || world.transport.network().has_naval_restrictions() || world.transport.network().restrictions().next().is_some() {
                quote.unit_centimes += super::super::bulk_trade::current_premium(world, self, &policy, center, id);
                quote.price_index_bp = (quote.unit_centimes as f64 / good.base_price_centimes as f64 * 10_000.).round() as i64;
            }
        }
        Some(quote)
    }

    pub(in crate::formal_bootstrap) fn base_quote(world: &InitialWorld, center: &str, node: &Node,
        good: &crate::formal_macro::DistrictCommodity<'_>) -> Option<DistrictMarketQuote> {
        let economy = &world.macro_economy;
        let settled = economy.local.get(center)?;
        let row = settled.goods.get(good.id)?;
        let population = &node.population;
        let stock = row.inventory;
        let demand = if economy.last_settlement_hour() == 0 {
            population.household_demand.get(good.id).copied()
                .unwrap_or(good.demand_per_resident * population.residents as f64)
        } else { row.demanded } + settled.input_orders.get(good.id).copied().unwrap_or(0.);
        let production = row.produced;
        let (price, unmet) = if economy.last_settlement_hour() == 0 {
            good.price(demand, production, stock)
        } else { (row.price_centimes, row.unmet) };
        let minute = world.clock().snapshot().total_minutes;
        Some(DistrictMarketQuote {
            observed_minute: minute, valid_until_minute: minute.saturating_add(MINUTES_PER_DAY - minute % MINUTES_PER_DAY),
            unit: good.unit.into(), demand_units_per_day: demand, production_units_per_day: production,
            allocated_stock_units: stock, unmet_units_per_day: unmet, unit_centimes: price,
            price_index_bp: (price as f64 / good.base_price_centimes as f64 * 10_000.).round() as i64,
        })
    }

    fn recalculate(&mut self, world: &InitialWorld) {
        self.collect_population(world);
        let economy = &world.macro_economy;
        self.domestic_prices = economy
            .markets()
            .iter()
            .filter_map(|(unit, market)| {
                let (mut cost, mut base_cost) = (0.0, 0.0);
                for good in economy.district_commodities() {
                    cost += good.basket_weight * market.commodities[good.id].price_centimes as f64;
                    base_cost += good.basket_weight * good.base_price_centimes as f64;
                }
                price_index(cost, base_cost).map(|index| (unit.clone(), index))
            })
            .collect();
        for (center, node) in &mut self.nodes {
            node.index = None;
            let settled = &economy.local[center];
            let population = &mut node.population;
            population.worked_hours_last_day = settled.worked_hours;
            population.disposable_income_centimes_last_day = settled.income;
            population.nutrition_bp = (settled.nutrition * 10_000.).round() as u16;
            population.basic_needs_fulfilled_bp = (settled.satisfaction * 10_000.).round() as u16;
            population.cumulative_famine_deaths = settled.famine_deaths;
            let mut cost = 0.;
            let mut base_cost = 0.;
            for good in economy.district_commodities() {
                if node.population.residents == 0 && settled.goods[good.id].inventory == 0. {
                    node.quotes.remove(good.id);
                    continue;
                }
                let Some(quote) = Self::base_quote(world, center, node, &good) else { node.quotes.remove(good.id); continue; };
                cost += good.basket_weight * quote.unit_centimes as f64;
                base_cost += good.basket_weight * good.base_price_centimes as f64;
                if let Some(previous) = node.quotes.get_mut(good.id) {
                    *Arc::make_mut(previous) = quote;
                } else {
                    node.quotes.insert(good.id.into(), Arc::new(quote));
                }
            }
            node.index = price_index(cost, base_cost);
        }
        let policy = world.trade_policy();
        if !policy.is_empty() || world.transport.network().has_naval_restrictions() || world.transport.network().restrictions().next().is_some() {
            let mut premiums = BTreeMap::new();
            super::super::bulk_trade::match_centers(world, self, &policy, None, Some(&mut premiums), None);
            for (center, changes) in premiums {
                let node = self.nodes.get_mut(&center).expect("quoted center");
                let (mut cost, mut base) = (0., 0.);
                for good in economy.district_commodities() {
                    let Some(q) = node.quotes.get_mut(good.id) else { continue };
                    if let Some(premium) = changes.get(good.id) {
                        let q = Arc::make_mut(q);
                        q.unit_centimes += premium;
                        q.price_index_bp = (q.unit_centimes as f64 / good.base_price_centimes as f64 * 10_000.).round() as i64;
                    }
                    cost += good.basket_weight * q.unit_centimes as f64;
                    base += good.basket_weight * good.base_price_centimes as f64;
                }
                node.index = price_index(cost, base);
            }
        }
    }
}

fn price_index(cost: f64, base_cost: f64) -> Option<i64> {
    (cost > 0.0 && base_cost > 0.0).then(|| (cost / base_cost * 10_000.0).round() as i64)
}

fn bounds_center([west, south, east, north]: [f64; 4]) -> Option<[f64; 2]> {
    [west, south, east, north]
        .into_iter()
        .all(f64::is_finite)
        .then(|| {
            let east = if east < west { east + 360.0 } else { east };
            [(west + east) * 0.5, (south + north) * 0.5]
        })
}

fn distance_order([lon_a, lat_a]: [f64; 2], [lon_b, lat_b]: [f64; 2]) -> f64 {
    let dlon = (lon_a - lon_b).to_radians();
    let dlat = (lat_a - lat_b).to_radians();
    (dlat * 0.5).sin().powi(2)
        + lat_a.to_radians().cos() * lat_b.to_radians().cos() * (dlon * 0.5).sin().powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        administrative::{AdministrativeOpening, MarketDisplay},
        formal_bootstrap::WorldBootstrap,
    };
    use serde_json::{json, Map, Value};

    // Economic outcomes belong to the market book regardless of which records
    // the current character can read. These fixtures deliberately lack literacy.
    fn district_node(world: &InitialWorld, id: AdminId) -> &Node {
        let book = world.administrative_market_book().unwrap();
        &book.nodes[&book.districts[&id].0]
    }

    fn district_quote<'a>(world: &'a InitialWorld, id: AdminId, good: &str) -> &'a DistrictMarketQuote {
        let quote = &district_node(world, id).quotes[good];
        assert!(quote.valid_at(world.clock().snapshot().total_minutes));
        quote
    }

    #[test]
    fn same_tick_stock_changes_reprice_local_asks_and_empty_market_bids() {
        use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};

        let unit = "british_isles_1900";
        let prologue = Prologue {
            age: 20, family: Family::Ordinary, education: Education::ReadingLessons,
            youth: Youth::Labor, temperament: Temperament::Practice,
        };
        let mut world = WorldBootstrap::load().unwrap()
            .create_at_with_prologue(unit, "place:london", prologue, None).unwrap();
        assert!(world.can_read_opening_language());
        // Opening registration can invalidate population inputs after the first
        // market publication. Settle that revision before installing this fixture.
        world.refresh_administrative_markets();
        let center = world.stock_center(unit, "place:london");
        let market = world.macro_economy.markets()[unit].id.clone();
        let cash = world.balance().unwrap().cash;
        // Coal's catalogue base is 85. This opening has demand 10, no output,
        // and stock 10; the independent rounded prices are 115, 138 and 162
        // with stock 10, 5 and 0 respectively.
        let local = world.macro_economy.local.get_mut(&center).unwrap();
        let coal = local.goods.get_mut("coal").unwrap();
        coal.inventory = 10.;
        coal.produced = 0.;
        local.input_orders.remove("coal");
        let book = world.administrative_market_book.as_mut().unwrap();
        book.nodes.get_mut(&center).unwrap().population.household_demand.insert("coal", 10.);
        book.stamp = None;
        world.refresh_administrative_markets();
        let inputs = world.local_market_quote(unit, &center, "coal").unwrap();
        assert_eq!((inputs.demand_units_per_day, inputs.production_units_per_day, inputs.allocated_stock_units), (10., 0., 10.));
        let national = world.macro_economy.markets()[unit].commodities["coal"].price_centimes;
        assert_ne!(national, 162);
        let quote = world.quote_stock("coal", 5000).unwrap();
        assert_eq!((quote.unit_centimes, quote.amount_centimes), (115, 575));
        assert_eq!(world.buy_quoted_stock(&market, "coal", 5000, 115).unwrap(), 575);
        // No UI refresh or tick intervenes after this inventory change.
        assert_eq!(world.administrative_market_book.as_ref().unwrap().nodes[&center].quotes["coal"].unit_centimes, 115);
        let offer = world.market_opportunities("coal").into_iter().find(|offer| offer.unit == unit).unwrap();
        assert_eq!((offer.stock, offer.ask), (5000, Some(138)));
        assert!(world.buy_quoted_stock(&market, "coal", 5000, 115).is_err());
        assert_eq!(world.buy_quoted_stock(&market, "coal", 5000, 138).unwrap(), 690);
        assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, 0.);
        assert!(world.quote_stock("coal", 1).is_err());
        // An empty destination may buy a delivery. The fixed 25-milli lot at
        // 162 pays 4 after downward rounding, not the national price's amount.
        let bid = world.freight_bid_at(unit, &center, "coal", 25).unwrap();
        assert_eq!((bid.unit_centimes, bid.amount_centimes), (162, 4));
        let national_inventory = world.macro_economy.markets()[unit].commodities["coal"].inventory;
        let owner = world.player.clone();
        assert!(world.macro_economy.receive_player_freight(unit, bid, national, &mut world.ledger,
            &owner, "local-arrival", 0).is_err());
        let bid = world.freight_bid_at(unit, &center, "coal", 25).unwrap();
        assert_eq!(world.macro_economy.receive_player_freight(unit, bid, 162, &mut world.ledger,
            &owner, "local-arrival", 0).unwrap(), 4);
        assert_eq!(world.macro_economy.local[&center].goods["coal"].inventory, 0.025);
        assert_eq!(world.macro_economy.markets()[unit].commodities["coal"].inventory, national_inventory + 0.025);
        assert_eq!(world.balance().unwrap().cash, cash - 1261);
        assert_eq!(world.clock().snapshot().total_minutes, 0);
        // A separate empty-warehouse quote has neither residents nor demand.
        // It may receive coal at the fixed catalogue base 85, but cannot sell it.
        world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("coal").unwrap().inventory = 0.;
        let population = &mut world.administrative_market_book.as_mut().unwrap().nodes.get_mut(&center).unwrap().population;
        population.residents = 0;
        population.household_demand.insert("coal", 0.);
        let bid = world.freight_bid_at(unit, &center, "coal", 25).unwrap();
        assert_eq!((bid.unit_centimes, bid.amount_centimes), (85, 2));
        assert!(world.quote_stock("coal", 1).is_err());
    }


    #[test]
    fn empty_inferred_city_catchments_keep_unlocated_workers_with_domestic_resources() {
        // A small atlas reproduces the full-atlas nearest-city assignment using
        // registered districts and real opening census populations. The first
        // three cities have no census residence binding; Berlin and Paris do.
        let samples = [
            (2463, "place:hankow", "modern_admin1_fallback:CHN-1807:qing_empire", "qing_empire", 1),
            (9579, "place:sydney", "administrative_region:colony_gw_901", "cshapes_gw_901", 1),
            (6783, "place:lima", "modern_admin1_fallback:PER-587:peru_1900", "peru_1900", 1),
            (573, "place:berlin", "administrative_region:germany_prussia_brandenburg", "german_empire", 2),
            (297, "place:paris", "administrative_region:france_arrondissement_751", "country_fra", 2),
        ];
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        let places: Map<String, Value> = samples.iter()
            .map(|&(id, place, ..)| (place.to_owned(), json!(id))).collect();
        world.administrative_opening = Arc::new(AdministrativeOpening::decode(
            &serde_json::to_vec(&json!({
                "admin": samples.iter().map(|&(id, _, region, polity, level)| json!({
                    "id": region, "admin_id": id, "level": level,
                    "registration": { "polity_id": polity }
                })).collect::<Vec<_>>(),
                "administrative_places": places
            })).unwrap()
        ).unwrap());
        // A source-only fixture may lack a physical station. Compare only
        // the city keys that the pre-resolution atlas construction actually
        // registers: these samples have one place per district. In particular,
        // the formal station is hankow, not an invented hankou alias.
        let registered_city_keys: BTreeSet<_> = samples.iter()
            .filter_map(|&(_, place, _, polity, _)| {
                let unit = world.market_unit_at(place)?;
                (world.sources.polity_population_bindings().get(polity)
                    .map(String::as_str) == Some(unit) && world.place_coordinates(place).is_some())
                    .then(|| format!("market:center:{place}"))
            }).collect();
        let mut book = MarketBook::open(&world);
        book.collect_population(&world);
        let retained_keys: BTreeSet<_> = book.nodes.keys().cloned().collect();
        assert!(registered_city_keys.is_subset(&retained_keys),
            "a pre-existing atlas station was removed: {:?}",
            registered_city_keys.difference(&retained_keys).collect::<Vec<_>>());

        for (pixel, place, unit) in [
            (2463, "place:hankow", "qing_empire"),
            (9579, "place:sydney", "australia_colonies_1900"),
            (6783, "place:lima", "peru_1900"),
        ] {
            let id = AdminId::from_pixel(pixel).unwrap();
            let city = format!("market:center:{place}");
            let domestic = &world.macro_economy.markets()[unit].id;
            // District quotes and industrial settlement use the same coarse
            // catchment as their workforce. Old city stock/route keys survive.
            let (center, scope) = &book.districts[&id];
            assert_eq!(center, domestic);
            assert_eq!(scope.level, MarketLevel::Domestic);
            assert_eq!(scope.center_place, None);
            assert_eq!(&scope.domestic_market_id, domestic);
            if registered_city_keys.contains(&city) {
                assert_eq!(book.nodes[&city].population.residents, 0, "{unit}");
            }
            assert!(!book.pool_markets.values().any(|center| center == &city));
            assert!(book.nodes[domestic].population.residents > 0, "{unit}");
            assert!(book.nodes[domestic].population.annual_civilian_labor_hours > 0, "{unit}");
            assert_eq!(&book.resource_centers[&id], domestic, "{unit}");
            let slot = book.nodes[domestic].resources.districts.iter()
                .find(|slot| slot.id == id).expect("same physical resource slot");
            assert!(Arc::ptr_eq(slot, &world.district_resources.districts[&id]));
            assert_eq!(world.sources.polity_population_bindings().get(&slot.polity)
                .map(String::as_str), Some(unit));
            assert_eq!(book.nodes.values().filter(|node| node.unit == unit)
                .map(|node| node.population.residents).sum::<u64>(),
                world.population.population_total(unit).unwrap());
        }

        for (pixel, place) in [(573, "place:berlin"), (297, "place:paris")] {
            let id = AdminId::from_pixel(pixel).unwrap();
            let city = format!("market:center:{place}");
            assert!(book.nodes[&city].population.residents > 0, "{place}");
            assert_eq!(&book.districts[&id].0, &city, "{place}");
            assert_eq!(book.districts[&id].1.center_place.as_deref(), Some(place));
            assert_eq!(&book.resource_centers[&id], &city, "{place}");
            assert!(book.nodes[&city].resources.districts.iter().any(|slot| slot.id == id));
        }
        // Every assigned physical slot appears once, with no copied endowment.
        let assigned: Vec<_> = book.nodes.values()
            .flat_map(|node| node.resources.districts.iter().map(|slot| slot.id)).collect();
        assert_eq!(assigned.len(), book.resource_centers.len());
        assert_eq!(assigned.iter().copied().collect::<BTreeSet<_>>().len(), assigned.len());

        // Rebuild as native restore does after recorded population movements.
        // Emptying a pool must not redraw its geography or relocate its slots.
        // Use the population ledger's transfer APIs, never edit raw totals.
        let source = "peru_1900";
        let destination = "qing_empire";
        let global_before = world.population.global_total();
        let source_before = world.population.resident_pool(source).unwrap();
        assert!(source_before > 0);
        let cohorts: Vec<_> = world.population.cohorts_in(source)
            .map(|(id, _, members)| (id.clone(), members)).collect();
        for (id, members) in cohorts {
            assert_eq!(world.service.cohort_serving(source, &id), 0);
            if members > 0 {
                world.population.transfer_cohort(source, destination, &id, members, 0).unwrap();
            }
        }
        let unclassified = world.population.unclassified(source).unwrap();
        if unclassified > 0 {
            world.population.transfer_unmanaged(source, destination, unclassified, 0, 0).unwrap();
        }
        let named: Vec<_> = world.identities.keys()
            .filter(|person| world.population.unit_for_person(person) == Some(source)).cloned().collect();
        for person in named { world.population.move_person(&person, destination, 0).unwrap(); }
        assert_eq!(world.population.resident_pool(source), Some(0));
        assert_eq!(world.population.global_total(), global_before);
        let rebuilt = MarketBook::open(&world);
        assert_eq!(rebuilt.resource_centers, book.resource_centers);
        assert_eq!(rebuilt.nodes.keys().collect::<Vec<_>>(), book.nodes.keys().collect::<Vec<_>>());
        for (id, (center, scope)) in &book.districts {
            assert_eq!(&rebuilt.districts[id].0, center);
            assert_eq!(rebuilt.districts[id].1.level, scope.level);
            assert_eq!(rebuilt.districts[id].1.center_place, scope.center_place);
        }
    }

    #[test]
    fn census_descendants_keep_parent_resources_and_provincial_stops_are_not_city_residence() {
        // Real source IDs and real opening people. California now has city and
        // rural leaf accounts; the resource catalogue still owns the state.
        // Arizona has no census alias: being nearest San Francisco is not
        // evidence that its unlocated rural workers live in that city's market.
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        world.administrative_opening = Arc::new(AdministrativeOpening::decode(
            &serde_json::to_vec(&json!({
                "admin": [
                    { "id": "administrative_region:newberry_us_ca_state", "admin_id": 9640,
                      "level": 1, "bounds": [-124.5, 32.5, -114.0, 42.0],
                      "registration": { "polity_id": "united_states_1900" } },
                    { "id": "administrative_region:newberry_us_az_terr", "admin_id": 9639,
                      "level": 1, "bounds": [-114.8, 31.3, -109.0, 37.0],
                      "registration": { "polity_id": "united_states_1900" } },
                    { "id": "administrative_region:uk_constituent_scotland", "admin_id": 1256,
                      "level": 1, "bounds": [-8.0, 54.5, -0.5, 61.0],
                      "registration": { "polity_id": "british_isles_1900" } },
                    { "id": "administrative_region:ristat_province_40", "admin_id": 1196,
                      "level": 1, "bounds": [28.0, 47.0, 34.0, 51.5],
                      "registration": { "polity_id": "russian_empire" } }
                ],
                "administrative_places": { "place:san_francisco": 9640, "place:glasgow": 1256 }
            })).unwrap()
        ).unwrap());
        let mut book = MarketBook::open(&world);
        book.collect_population(&world);

        let california = AdminId::from_pixel(9640).unwrap();
        let rural_california = "us_state_california_outside_selected_cities";
        let california_center = &book.districts[&california].0;
        assert_eq!(&book.pool_markets[rural_california], california_center);
        assert_eq!(book.pool_districts[rural_california], california);
        assert_eq!(&book.resource_centers[&california], california_center);
        assert!(book.nodes[california_center].population.residents >
            world.population.resident_pool("us_city_california_san_francisco").unwrap());
        assert!(world.population.opening_is_urban_municipality("us_city_california_san_francisco"));

        let scotland = &book.pool_markets["scottish_civil_shetland"];
        assert_eq!(scotland, "market:center:place:glasgow");
        assert!(!book.pool_districts.contains_key("scottish_civil_shetland"));
        let scottish_slots: Vec<_> = world.district_resources.districts.values()
            .filter(|slot| slot.parent.as_deref() == Some("administrative_region:uk_constituent_scotland"))
            .collect();
        assert!(!scottish_slots.is_empty());
        assert!(scottish_slots.iter().all(|slot| &book.resource_centers[&slot.id] == scotland));

        let kiev = AdminId::from_pixel(1196).unwrap();
        let uezd = "administrative_region:ristat_district_344";
        assert_eq!(book.pool_districts[uezd], kiev);
        assert_eq!(&book.pool_markets[uezd], &book.resource_centers[&kiev]);

        let arizona = AdminId::from_pixel(9639).unwrap();
        let us_domestic = &world.macro_economy.markets()["united_states_1900"].id;
        assert_eq!(&book.resource_centers[&arizona], us_domestic);
        assert_eq!(&book.districts[&arizona].0, us_domestic);
        assert_eq!(book.districts[&arizona].1.level, MarketLevel::Domestic);
        assert!(book.nodes["market:center:place:san_francisco"].population.residents > 0);
        assert!(book.nodes[us_domestic].population.residents > 0);

        for (pool, unit) in [
            ("ft_colombia", "republic_of_colombia_1900"),
            ("nl1899_pv2700", "kingdom_of_netherlands"),
        ] {
            assert!(!world.population.opening_is_urban_municipality(pool));
            let domestic = &world.macro_economy.markets()[unit].id;
            assert_eq!(&book.pool_markets[pool], domestic);
            // Only the actual pre-resolution routing identity is an old key.
            // Source-only catalogues need not register a guessed place alias.
            let network = world.transport.network();
            if let Some(station) = network.population_node(pool)
                .and_then(|id| network.routing_node(id))
                .filter(|&id| network.node(id).is_some_and(|node| node.kind == NodeKind::City)
                    && network.unit_at(id) == Some(unit)) {
                assert!(book.nodes.contains_key(&format!("market:center:{station}")),
                    "lost the original routing station {station} for {pool}");
            }
            assert!(book.nodes[domestic].population.residents > 0);
            assert!(!book.nodes[domestic].resources.districts.is_empty());
        }
        // Physical endowments still have exactly one owner and the same Arc.
        let mut ids = BTreeSet::new();
        for (center, node) in &book.nodes {
            for slot in node.resources.districts.iter() {
                assert!(ids.insert(slot.id));
                assert_eq!(&book.resource_centers[&slot.id], center);
                assert!(Arc::ptr_eq(slot, &world.district_resources.districts[&slot.id]));
                assert_eq!(world.sources.polity_population_bindings().get(&slot.polity), Some(&node.unit));
            }
        }
        assert_eq!(ids.len(), book.resource_centers.len());
        for unit in ["united_states_1900", "british_isles_1900", "russian_empire",
            "republic_of_colombia_1900", "kingdom_of_netherlands", "ottoman_empire"] {
            assert_eq!(book.nodes.values().filter(|node| node.unit == unit)
                .map(|node| node.population.residents).sum::<u64>(),
                world.population.population_total(unit).unwrap(), "{unit}");
        }
    }

    #[test]
    fn global_district_markets_publish_prices_and_follow_population() {
        // These IDs and levels come from the formal regional catalogue. Keep
        // a small copy of its metadata for source checkouts without map assets.
        let samples = [
            (
                573,
                "place:berlin",
                "administrative_region:germany_prussia_brandenburg",
                2,
                "german_empire",
            ),
            (
                4957,
                "place:tokyo",
                "modern_admin1_fallback:JPN-1860:empire_of_japan",
                1,
                "empire_of_japan",
            ),
            (
                8969,
                "place:new_york",
                "modern_admin1_fallback:USA-3559",
                1,
                "",
            ),
            (
                8964,
                "place:washington",
                "modern_admin1_fallback:USA-3556:united_states_1900",
                1,
                "united_states_1900",
            ),
        ];
        let mut bootstrap = WorldBootstrap::load().unwrap();
        if bootstrap.administrative_opening.market_regions.is_empty() {
            let districts: Vec<_> = samples.iter().map(|&(id, _, region, level, polity)| {
                json!({"id":region, "admin_id":id, "level":level, "registration":{"polity_id":polity}})
            }).collect();
            let places: Map<String, Value> = samples
                .iter()
                .map(|&(id, place, ..)| (place.to_owned(), json!(id)))
                .collect();
            bootstrap.administrative_opening = Arc::new(
                AdministrativeOpening::decode(
                    &serde_json::to_vec(
                        &json!({"admin":districts, "administrative_places":places}),
                    )
                    .unwrap(),
                )
                .unwrap(),
            );
        }
        let mut world = bootstrap.create("german_empire").unwrap();
        world.select_administrative_commodity("bread");
        for (&id, region) in &world.administrative_opening.market_regions {
            let has_market = region.market_polity().is_some_and(|polity| {
                world.sources.polity_population_bindings().contains_key(polity.trim_start_matches("state:"))
            });
            if region.level == 2 && has_market {
                let row = world.administration().get(id).unwrap();
                assert!(
                    row.market_id.is_some() && row.price_index_bp.is_some(),
                    "unbound registered level-two region {:?}",
                    world.administrative_opening.region_id(id)
                );
            }
        }
        let mut prices = BTreeSet::new();
        for (_, place, ..) in samples {
            let id = world.administrative_opening.places[place];
            let level = world.administrative_opening.market_regions[&id].level;
            let row = world.administration().get(id).unwrap();
            let scope = row.market_scope.as_ref().unwrap();
            assert_eq!(scope.center_place.as_deref(), Some(place));
            assert_eq!(
                scope.level,
                if level == 2 {
                    MarketLevel::District
                } else {
                    MarketLevel::Regional
                }
            );
            assert_eq!(
                row.market_id.as_deref(),
                Some(format!("market:center:{place}").as_str())
            );
            assert!(row.price_index_bp.is_some_and(|index| index > 0));
            assert!(world.administrative_price_index(id).is_none());
            assert!(world.administrative_market_population(id).is_none());
            assert!(world.administrative_market_quote(id, "bread").is_none());

            let reading = &district_node(&world, id).population;
            assert!(reading.residents > 0, "{place}");
            assert!(reading.annual_civilian_labor_hours > 0, "{place}");
            // A legacy place district and its authoritative resource district
            // must lead to the same working catchment, including nonurban
            // prefectural scopes such as Tokyo and the District of Columbia.
            if let Some(pool) = world.residence_unit_at(place) {
                if let Some(resource_id) = world.district_resources.by_region.get(pool) {
                    let book = world.administrative_market_book().unwrap();
                    assert_eq!(&book.resource_centers[resource_id], &book.districts[&id].0,
                        "place and resource catchments diverged for {place}");
                    assert_eq!(&book.pool_markets[pool], &book.districts[&id].0,
                        "place and resident catchments diverged for {place}");
                }
            }
            let quote = district_quote(&world, id, "bread");
            assert!(
                quote.demand_units_per_day > 0.0 && quote.production_units_per_day == 0.0,
                "{place}"
            );
            assert!(quote.allocated_stock_units > 0.0, "{place}");
            assert!(quote.unit_centimes > 0, "{place}");
            assert!(quote.valid_at(0) && !quote.valid_at(MINUTES_PER_DAY));
            assert!(
                matches!(row.market_display(), MarketDisplay::NoCommodity)
            );
            prices.insert(quote.unit_centimes);
        }
        assert!(
            prices.len() > 1,
            "prices across the three continents must differ"
        );

        let washington = world.administrative_opening.places["place:washington"];
        let new_york = world.administrative_opening.places["place:new_york"];
        let source = world
            .residence_unit_at("place:washington")
            .unwrap()
            .to_owned();
        let destination = world
            .residence_unit_at("place:new_york")
            .unwrap()
            .to_owned();
        let residents_before = district_node(&world, new_york).population.residents;
        // The published quote reports the last settled day. Population migration
        // immediately changes the underlying household basket, before that day closes.
        let market = world.administrative_market_book().unwrap().districts[&new_york].0.clone();
        let demand_before = world.administrative_market_book().unwrap().nodes[&market]
            .population.household_demand["bread"];
        let origin_before = district_node(&world, washington).population.residents;
        let (cohort, _, _) = world
            .population
            .cohorts_in(&source)
            .find(|(_, _, members)| *members > 5)
            .unwrap();
        world
            .dispatch_cohort_migration(&source, &destination, &cohort.clone(), 5, 0)
            .unwrap();
        let arrival = world.background_migration(&source).unwrap().arrival_minute;
        world.refresh_administrative_markets();
        assert_eq!(
            district_node(&world, washington).population.pending_departures,
            5
        );
        assert_eq!(
            district_node(&world, new_york).population.pending_arrivals,
            5
        );
        assert_eq!(
            district_node(&world, new_york).population.residents,
            residents_before
        );
        world
            .advance_migrated_domains(arrival, &BTreeMap::new())
            .unwrap();
        assert_eq!(
            district_node(&world, washington).population.residents,
            origin_before - 5
        );
        assert_eq!(
            district_node(&world, new_york).population.residents,
            residents_before + 5
        );
        assert_eq!(
            district_node(&world, new_york).population.pending_arrivals,
            0
        );
        assert!(world.administrative_market_book().unwrap().nodes[&market]
            .population.household_demand["bread"] > demand_before);
        let settled = &world.macro_economy.local[&market];
        assert_eq!(district_quote(&world, new_york, "bread").demand_units_per_day,
            settled.goods["bread"].demanded + settled.input_orders.get("bread").copied().unwrap_or(0.));

        let book = world.administrative_market_book().unwrap();
        let unit = world.market_unit_at("place:new_york").unwrap();
        let stock: f64 = book
            .nodes
            .values()
            .filter(|node| node.unit == unit)
            .filter_map(|node| node.quotes.get("bread"))
            .map(|quote| quote.allocated_stock_units)
            .sum();
        let held = world.macro_economy.markets()[unit].commodities["bread"].inventory;
        assert!((stock - held).abs() < held * 1e-10);

        let saved = world.snapshot();
        let restored = bootstrap
            .restore_native(serde_json::from_value(saved).unwrap())
            .unwrap();
        assert_eq!(
            restored
                .administration()
                .get(new_york)
                .unwrap()
                .price_index_bp,
            world.administration().get(new_york).unwrap().price_index_bp
        );
        assert_eq!(
            district_quote(&restored, new_york, "bread"),
            district_quote(&world, new_york, "bread")
        );
        assert!(restored.administrative_market_population(new_york).is_none());
        assert!(restored.administrative_market_quote(new_york, "bread").is_none());
        assert!(restored.administrative_price_index(new_york).is_none());
    }
}
