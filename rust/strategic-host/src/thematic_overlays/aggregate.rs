use super::*;
use super::super::{
    dynamic_crises::{CrisisKind, Occurrence, Scope},
    finance::private_credit::{BankStatus, EnterpriseStatus},
};
use crate::{formal_macro::LocalMarket, transport::TransportMode};
use std::collections::{BTreeMap, BTreeSet};

fn nonnegative(value: f64) -> f64 { if value.is_finite() { value.max(0.) } else { 0. } }
fn ratio(value: f64, total: f64) -> u16 {
    if total > 0. && total.is_finite() { normalize_bps(nonnegative(value) / total * 10000.) } else { 0 }
}
fn logarithmic(value: f64, maximum: f64) -> u16 {
    if maximum > 0. { ratio(nonnegative(value).ln_1p(), nonnegative(maximum).ln_1p()) } else { 0 }
}

fn shortage_bps(settled: bool, unmet: f64, requested: f64, nutrition: f64, satisfaction: f64, food_cover: u16) -> u16 {
    if settled {
        ratio(unmet, requested)
            .max(10000 - normalize_bps(nutrition * 10000.))
            .max(10000 - normalize_bps(satisfaction * 10000.))
    } else { 10000 - food_cover.min(10000) }
}

#[derive(Clone, Copy, Default)]
struct Access { rail: u64, port: u64, links: u32 }
impl Access {
    fn add(&mut self, other: Self) {
        self.rail = self.rail.saturating_add(other.rail);
        self.port = self.port.saturating_add(other.port);
        self.links = self.links.saturating_add(other.links);
    }
    fn score(self) -> u16 {
        normalize_bps(4000. * self.rail as f64 / (self.rail as f64 + 100.)
            + 4000. * self.port as f64 / (self.port as f64 + 100.)
            + 2000. * f64::from(self.links.min(4)) / 4.)
    }
}
fn government_owners(world: &InitialWorld) -> BTreeMap<String, String> {
    let mut owners = BTreeMap::new();
    for (unit, polity) in &world.sources.polities {
        if let Some(mut owner) = world.organization_directory.governments.for_polity(&polity.runtime_id()) {
            while let Some(next) = world.political_successor(owner) { owner = next; }
            owners.insert(unit.clone(), owner.to_owned());
            owners.insert(polity.id.clone(), owner.to_owned());
        }
    }
    owners
}
fn transport_access(world: &InitialWorld, owners: &BTreeMap<String, String>) -> (BTreeMap<String, Access>, BTreeMap<AdminId, Access>) {
    let network = world.transport();
    let allowed = |node: &str, segment: &str| {
        world.market_unit_at(node).and_then(|unit| owners.get(unit))
            .is_none_or(|owner| network.sea_access_for(owner, segment))
    };
    let mut nodes = BTreeMap::<String, Access>::new();
    let mut transfers = Vec::new();
    // Source provenance is not operational availability: native routing also uses
    // estimated opening segments. Preserve its open/capacity/blockade conditions.
    for segment in network.segments() {
        let Some(availability) = network.availability(&segment.id).filter(|a| a.open && a.capacity_units > 0) else { continue; };
        let capacity = u64::from(availability.capacity_units);
        if segment.mode == TransportMode::PortTransfer {
            if allowed(&segment.from, &segment.id) && allowed(&segment.to, &segment.id) {
                transfers.push((segment.from.as_str(), segment.to.as_str(), capacity));
            }
            continue;
        }
        let value = match segment.mode {
            TransportMode::Rail => Access { rail: capacity, port: 0, links: 1 },
            TransportMode::Shipping | TransportMode::InlandWaterway => Access { rail: 0, port: capacity, links: 1 },
            // Walking/road/domestic links must not manufacture railway or port access.
            _ => continue,
        };
        for endpoint in [&segment.from, &segment.to] {
            if segment.mode != TransportMode::Shipping || allowed(endpoint, &segment.id) {
                nodes.entry(endpoint.clone()).or_default().add(value);
            }
        }
    }
    // A transfer only conveys actually connected shipping/waterway capacity.
    // Read the original node table: transfer cycles cannot multiply themselves.
    let physical = nodes.clone();
    for (from, to, capacity) in transfers {
        for (city, port) in [(from, to), (to, from)] {
            if let Some(access) = physical.get(port).filter(|a| a.port > 0) {
                nodes.entry(city.to_owned()).or_default().add(Access {
                    rail: 0, port: capacity.min(access.port), links: access.links.min(4),
                });
            }
        }
    }
    let mut districts = BTreeMap::<AdminId, Access>::new();
    for (node, &access) in &nodes {
        if let Some(id) = world.administrative_opening.station_district(network, node) {
            districts.entry(id).or_default().add(access);
        }
    }
    (nodes, districts)
}
fn center_for(world: &InitialWorld, id: AdminId) -> Option<&str> {
    world.administrative_market_book.as_ref().and_then(|book| {
        book.districts.get(&id).map(|(center, _)| center.as_str())
            .or_else(|| book.resource_centers.get(&id).map(String::as_str))
    }).or_else(|| world.administration().get(id)?.market_id.as_deref())
}

#[derive(Default)]
struct EnterpriseMetric { count: u32, capacity: f64, measured_capacity: f64, output: f64 }
fn enterprises(world: &InitialWorld) -> (BTreeMap<String, EnterpriseMetric>, BTreeMap<String, String>) {
    let sites: BTreeMap<_, _> = world.private_credit().sites().map(|s| (s.organization.as_str(), s)).collect();
    let mut result = BTreeMap::<String, EnterpriseMetric>::new();
    let mut organizations = BTreeMap::new();
    for (plant, _) in world.industrial_plants() {
        let center = center_for(world, plant.district_id).or_else(|| {
            world.administrative_market_book.as_ref()?.pool_markets.get(&plant.labor_pool).map(String::as_str)
        });
        let Some(center) = center.filter(|id| world.macro_economy.local.contains_key(*id)) else { continue; };
        let org = plant.organization();
        organizations.insert(org.clone(), center.to_owned());
        let site = sites.get(org.as_str());
        if world.enterprises.stopped.contains(&plant.firm())
            || world.enterprises.construction.removed(&plant.firm())
            || world.administration().get(plant.district_id).is_some_and(|s| s.contested)
            || site.is_some_and(|s| !matches!(s.status, EnterpriseStatus::Operating | EnterpriseStatus::Acquired)) {
            continue;
        }
        let capacity = site.map_or(plant.daily_capacity, |s| s.daily_capacity).max(0);
        if capacity == 0 { continue; }
        let local = &world.macro_economy.local[center];
        let batch_value: f64 = plant.outputs.iter().map(|(good, amount)| {
            local.goods.get(good).map_or(0., |row| nonnegative(*amount as f64 / 1000.) * row.price_centimes.max(0) as f64)
        }).sum();
        let row = result.entry(center.to_owned()).or_default();
        row.count = row.count.saturating_add(1);
        row.capacity += batch_value * capacity as f64;
        row.measured_capacity += batch_value * capacity as f64;
        row.output += batch_value * world.enterprises.industry_daily_batches.get(&plant.firm()).copied().unwrap_or(0).max(0) as f64;
    }
    // These opening workshops have their own priced units. Value their actual
    // recipes at site prices, never at an incompatible bulk-market unit price.
    // Only cumulative batches exist, so they cannot enter daily utilization.
    for site in world.enterprise_opening.enabled_production_sites() {
        if world.enterprises.stopped.contains(site.firm) || site.nominal_daily_batches <= 0 { continue; }
        let Some(unit) = world.market_unit_at(site.place) else { continue; };
        let center = world.stock_center(unit, site.place);
        if !world.macro_economy.local.contains_key(&center) { continue; }
        let value: Option<f64> = site.outputs.iter().filter(|(_, amount)| **amount > 0)
            .try_fold(0., |sum, (good, amount)| site.prices.get(good)
                .map(|price| sum + *amount as f64 * (*price).max(0) as f64));
        let Some(value) = value else { continue; };
        let row = result.entry(center).or_default();
        row.count = row.count.saturating_add(1);
        row.capacity += nonnegative(value) * site.nominal_daily_batches as f64;
    }
    (result, organizations)
}

#[derive(Default)]
struct CreditMetric { free_cash: f64, performing: f64, outstanding: i64 }
fn credit(world: &InitialWorld, organizations: &BTreeMap<String, String>) -> BTreeMap<String, CreditMetric> {
    let mut result = BTreeMap::<String, CreditMetric>::new();
    for bank in world.private_credit().banks() {
        if bank.status != BankStatus::Operating { continue; }
        let Some(org) = world.organization(&bank.organization) else { continue; };
        let center = world.administrative_opening.station_district(world.transport(), &org.place)
            .and_then(|id| center_for(world, id))
            .or_else(|| world.administrative_market_book.as_ref()?.pool_markets.get(&org.unit).map(String::as_str));
        let Some(center) = center else { continue; };
        result.entry(center.to_owned()).or_default().free_cash += world.ledger.default_account(&bank.owner())
            .map_or(0, |balance| balance.available.max(0)) as f64;
    }
    let day = world.clock().current_day();
    for loan in world.private_credit().loans().filter(|loan| !loan.closed) {
        let Some(center) = organizations.get(&loan.order.borrower) else { continue; };
        let row = result.entry(center.clone()).or_default();
        let principal = loan.remaining_principal.max(0);
        row.outstanding = row.outstanding.saturating_add(principal);
        if !loan.overdue(day) { row.performing += principal as f64; }
    }
    result
}

fn market_demand(world: &InitialWorld, center: &str, local: &LocalMarket, good: &str, settled: bool) -> f64 {
    let household = if settled { local.goods.get(good).map_or(0., |row| row.demanded) } else {
        world.administrative_market_book.as_ref().and_then(|book| book.nodes.get(center))
            .and_then(|node| node.population.household_demand.get(good)).copied()
            .unwrap_or_else(|| world.macro_economy.resident_daily_milli(&local.unit, good) * local.residents_served / 1000.)
    };
    nonnegative(household) + nonnegative(local.input_orders.get(good).copied().unwrap_or(0.))
}
fn valid_point(point: [f64; 2]) -> Option<[f64; 2]> {
    (point.iter().all(|v| v.is_finite()) && (-180. ..=180.).contains(&point[0]) && (-90. ..=90.).contains(&point[1])).then_some(point)
}
fn district_point(world: &InitialWorld, id: AdminId) -> Option<[f64; 2]> {
    world.district_resources.districts.get(&id).and_then(|row| valid_point(row.point)).or_else(|| {
        let [west, south, east, north] = world.administrative_opening.market_regions.get(&id)?.bounds?;
        if ![west, south, east, north].iter().all(|v| v.is_finite()) { return None; }
        let east = if west > east { east + 360. } else { east };
        let longitude = ((west + east) / 2. + 180.).rem_euclid(360.) - 180.;
        valid_point([longitude, (south + north) / 2.])
    })
}

struct MarketMetric {
    name: String, point: Option<[f64; 2]>, district: Option<AdminId>,
    score: u16, observed: u16, values: [Option<u16>; 6], shortage: u16,
    turnover: Option<f64>, enterprises: u32, enterprise_daily_coverage: Option<u16>, credit: i64,
    base_unrest: u16, deprivation: u16, access: u16,
}
const MARKET_LABELS: [&str; 6] = ["所属市场日销售规模", "所属市场交易活跃度", "所属市场关键商品备货", "所属市场铁路港口接入", "所属市场活跃企业产能", "所属市场信贷活力"];
const UNREST_LABELS: [&str; 5] = ["基础动荡度", "活跃危机压力", "战争疲惫", "粮食与温饱缺口", "激进思潮张力"];

// The historical transport identities and their routing alias are source-backed.
// This display translation does not create a market or change its district binding.
pub(super) fn market_place_name(place: &str, source_name: Option<&str>) -> Option<String> {
    match place {
        "place:shanghai" | "hub:qing_empire:shanghai" => Some("上海".into()),
        _ => source_name.map(|name| chinese_name(name, "中心市场（译名待补）")),
    }
}

fn metrics(world: &InitialWorld, access: &BTreeMap<String, Access>) -> BTreeMap<String, MarketMetric> {
    let (enterprises, organizations) = enterprises(world);
    let credits = credit(world, &organizations);
    let maximum_capacity = enterprises.values().map(|r| r.capacity).fold(0., f64::max);
    let maximum_credit = credits.values().map(|r| r.free_cash + r.performing).fold(0., f64::max);
    let maximum_turnover = world.macro_economy.local.values().map(|r| nonnegative(r.sales)).fold(0., f64::max);
    let settled = world.macro_economy.last_settlement_hour() > 0;
    let mut result = BTreeMap::new();
    for (center, local) in &world.macro_economy.local {
        let place = center.strip_prefix("market:center:");
        let point = place.and_then(|p| world.place_coordinates(p)).and_then(valid_point);
        let district = place.and_then(|p| world.administrative_opening.station_district(world.transport(), p));
        let name = place.and_then(|p| market_place_name(p, world.sources.places.get(p).map(|v| v.name.as_str())
            .or_else(|| world.transport().routing_node(p).and_then(|n| world.transport().node_label(n)))))
            .unwrap_or_else(|| {
                let label = world.sources.polities.get(&local.unit).map(|p| p.name_zh.as_str()).unwrap_or("");
                format!("{}综合市场", chinese_name(label, "区域"))
            });
        let mut stock_sum = 0u32;
        let mut stock_count = 0u32;
        let mut active = 0u32;
        let mut eligible = 0u32;
        let (mut food_stock, mut food_demand, mut unmet, mut requested) = (0., 0., 0., 0.);
        for (good, row) in &local.goods {
            let demand = market_demand(world, center, local, good, settled);
            if demand > 0. || row.inventory > 0. || row.produced > 0. {
                eligible += 1;
                if row.consumed > 0. || row.imports > 0. || row.exports > 0. { active += 1; }
            }
            if ["wheat", "rice", "bread", "coal", "steel", "textiles", "machinery", "timber"].contains(&good.as_str())
                && (demand > 0. || row.inventory > 0.) {
                stock_sum += u32::from(if demand > 0. { ratio(row.inventory, 7. * demand) } else { 10000 });
                stock_count += 1;
            }
            let price = row.price_centimes.max(0) as f64;
            if ["wheat", "rice", "bread", "potatoes", "maize"].contains(&good.as_str()) {
                food_stock += nonnegative(row.inventory) * price;
                food_demand += demand * price;
            }
            unmet += nonnegative(row.unmet) * price;
            requested += nonnegative(row.demanded) * price;
        }
        let food_cover = if food_demand > 0. { ratio(food_stock, 2. * food_demand) } else { 10000 };
        let stock = (stock_count > 0).then(|| (stock_sum / stock_count) as u16);
        let supply_shortage = shortage_bps(settled, unmet, requested, local.nutrition, local.satisfaction, food_cover);
        let deprivation = normalize_bps(0.5 * f64::from(10000 - normalize_bps(local.nutrition * 10000.))
            + 0.25 * f64::from(10000 - normalize_bps(local.satisfaction * 10000.))
            + 0.25 * f64::from(10000 - food_cover));
        let access_observation = place.and_then(|p| world.transport().routing_node(p))
            .map(|node| access.get(node).copied().unwrap_or_default().score());
        let access = access_observation.unwrap_or(0);
        let enterprise = enterprises.get(center);
        let capacity = enterprise.map_or(0., |r| r.capacity);
        let scale = logarithmic(capacity, maximum_capacity);
        let measured_capacity = enterprise.map_or(0., |r| r.measured_capacity);
        let enterprise_daily_coverage = (settled && capacity > 0.).then(|| ratio(measured_capacity, capacity));
        let enterprise_score = if settled && measured_capacity > 0. {
            normalize_bps(0.6 * f64::from(scale)
                + 0.4 * f64::from(ratio(enterprise.map_or(0., |r| r.output), measured_capacity)))
        } else { scale };
        let credit = credits.get(center);
        let quality = credit.filter(|r| r.outstanding > 0).map_or(10000, |r| ratio(r.performing, r.outstanding as f64));
        let credit_score = u32::from(logarithmic(credit.map_or(0., |r| r.free_cash + r.performing), maximum_credit)) * u32::from(quality) / 10000;
        let values = [
            settled.then(|| logarithmic(local.sales, maximum_turnover)),
            settled.then(|| ratio(f64::from(active), f64::from(eligible))),
            stock, access_observation, Some(enterprise_score), Some(credit_score as u16),
        ];
        let (_, score, observed) = components(MARKET_LABELS, values, MARKET_WEIGHTS);
        result.insert(center.clone(), MarketMetric { name, point, district, score: score.unwrap_or(0), observed,
            values, shortage: supply_shortage, turnover: settled.then(|| nonnegative(local.sales)),
            enterprises: enterprise.map_or(0, |r| r.count), enterprise_daily_coverage,
            credit: credit.map_or(0, |r| r.outstanding),
            base_unrest: local.unrest_bp().min(10000), deprivation, access });
    }
    result
}

fn crisis_pressure(kind: CrisisKind) -> Option<u16> {
    match kind {
        CrisisKind::Famine | CrisisKind::RevolutionaryUpheaval => Some(10000),
        CrisisKind::GeneralStrike => Some(8500),
        CrisisKind::BankingPanic => Some(6500),
        CrisisKind::IndustrialMonopoly => Some(4500),
        CrisisKind::TechFirstBreakthrough => None,
    }
}
fn crisis_readout(crisis: &Occurrence) -> CrisisReadout {
    let i = &crisis.signal.indicators;
    let (name, cause) = match crisis.signal.kind {
        CrisisKind::Famine => ("饥荒", format!("触发时：粮食储备 {:.1} 天，温饱满足 {}，粮价 {:.2}%",
            nonnegative(i.stock_days), percentage(i.nutrition_bp), f64::from(i.price_bp) / 100.)),
        CrisisKind::GeneralStrike => ("大罢工", format!("触发时：动荡度 {}，实际工资 {:.2}%，社会主义张力 {}",
            percentage(i.unrest_bp), f64::from(i.real_wage_bp) / 100., percentage(i.socialist_bp))),
        CrisisKind::RevolutionaryUpheaval => ("革命动荡", format!("触发时：动荡度 {}，战争疲惫 {}，激进思潮 {}",
            percentage(i.unrest_bp), percentage(i.war_exhaustion_bp), percentage(i.radical_bp))),
        CrisisKind::BankingPanic => ("银行恐慌", format!("触发时：不良贷款 {}，准备金覆盖 {:.2}%",
            percentage(i.npl_bp), f64::from(i.reserve_cover_bp) / 100.)),
        CrisisKind::IndustrialMonopoly => ("工业垄断危机", format!("触发时：产业集中度 {}", percentage(i.concentration_bp))),
        CrisisKind::TechFirstBreakthrough => ("技术突破", "技术进展不计入危机警示".into()),
    };
    CrisisReadout { name_zh: name.into(), cause_zh: cause, opened_day: crisis.opened_day }
}
fn distance_km(a: [f64; 2], b: [f64; 2]) -> f64 {
    let lat_a = a[1].to_radians();
    let lat_b = b[1].to_radians();
    let h = ((lat_b - lat_a) / 2.).sin().powi(2)
        + lat_a.cos() * lat_b.cos() * ((b[0] - a[0]).to_radians() / 2.).sin().powi(2);
    12742. * h.clamp(0., 1.).sqrt().asin()
}
fn reach_bps(hub: Option<AdminId>, district: AdminId, from: Option<[f64; 2]>, to: Option<[f64; 2]>, access: u16) -> Option<u16> {
    let (from, to) = (from?, to?);
    if hub == Some(district) { return Some(10000); }
    let distance = distance_km(from, to);
    Some(normalize_bps(3500. + 6500. / (1. + distance / (80. + 320. * f64::from(access) / 10000.))))
}

pub(super) fn build(world: &InitialWorld) -> ThematicSnapshot {
    let owners = government_owners(world);
    let (node_access, district_access) = transport_access(world, &owners);
    let markets = metrics(world, &node_access);
    let mut hubs = Vec::new();
    let mut hub_index = BTreeMap::new();
    for (id, market) in &markets {
        let Some(point) = market.point else { continue; };
        hub_index.insert(id.as_str(), hubs.len());
        hubs.push(MarketHub { market_id: id.clone(), name_zh: market.name.clone(), coordinates: point,
            admin_id: market.district, capacity_bps: market.score, shortage_bps: market.shortage,
            observed_weight_bps: market.observed, daily_turnover_centimes: market.turnover,
            active_enterprises: market.enterprises, enterprise_daily_coverage_bps: market.enterprise_daily_coverage });
    }
    let mut district_crises = BTreeMap::<AdminId, Vec<&Occurrence>>::new();
    let mut government_crises = BTreeMap::<String, Vec<&Occurrence>>::new();
    for crisis in world.active_dynamic_crises().filter(|c| crisis_pressure(c.signal.kind).is_some()) {
        match &crisis.signal.scope {
            Scope::District(id) => { district_crises.entry(*id).or_default().push(crisis); }
            Scope::Bank(bank) => {
                if let Some(district) = world.organization(bank)
                    .and_then(|o| world.administrative_opening.station_district(world.transport(), &o.place)) {
                    district_crises.entry(district).or_default().push(crisis);
                }
            }
            Scope::Government(owner) => { government_crises.entry(owner.clone()).or_default().push(crisis); }
            Scope::Commodity { .. } => { government_crises.entry(crisis.signal.government.clone()).or_default().push(crisis); }
            Scope::Technology(_) => {}
        }
    }
    let mut country_names = BTreeMap::new();
    for (unit, polity) in &world.sources.polities {
        let name = chinese_name(&polity.name_zh, "所属国家（译名待补）");
        country_names.insert(unit.as_str(), name.clone());
        country_names.insert(polity.id.as_str(), name);
    }
    // Native ideological reads can resolve these few source-only civic districts.
    // Avoid their fallback's organization scan for every uncovered world polygon.
    let civic_districts: BTreeSet<_> = world.organizations().filter_map(|o| world.civic_organization(&o.id)?.district_id).collect();
    let ids: BTreeSet<_> = world.administrative_opening.market_regions.keys()
        .chain(world.district_resources.districts.keys()).copied().collect();
    let mut districts = Vec::with_capacity(ids.len());
    let mut district_index = BTreeMap::new();
    let mut supply_links = Vec::new();
    for id in ids {
        let state = world.administration().get(id);
        let region = world.administrative_opening.market_regions.get(&id);
        let resource = world.district_resources.districts.get(&id);
        let unit = state.and_then(|s| s.legal_polity_id.as_deref())
            .or_else(|| region.and_then(|r| r.polity()))
            .or_else(|| resource.map(|r| r.polity.as_str())).map(|u| u.strip_prefix("state:").unwrap_or(u));
        let country_name = unit.and_then(|u| country_names.get(u)).cloned().unwrap_or_else(|| "所属国家（资料待补）".into());
        let name = region.map(|r| chinese_name(&r.name, &format!("第{}政区（译名待补）", id.index())))
            .unwrap_or_else(|| format!("第{}政区（译名待补）", id.index()));
        let point = district_point(world, id);
        let center = center_for(world, id);
        let market = center.and_then(|c| markets.get(c));
        let owner = state.and_then(|s| s.controlling_government_org_id.as_deref())
            .or_else(|| unit.and_then(|u| owners.get(u).map(String::as_str)));
        let local_war = world.district_war_effects(id);
        let national_war = owner.and_then(|o| world.war_exhaustion(o));
        let war = (local_war.is_some() || national_war.is_some() || owner.is_some()).then(||
            local_war.map_or(0, |v| v.war_exhaustion).max(national_war.map_or(0, |v| v.war_exhaustion)).min(10000));
        let ideology = (world.administrative_opening.initial.get(id).is_some_and(|s| s.legal_polity_id.is_some()) || civic_districts.contains(&id))
            .then(|| world.district_ideology_bps(id).ok()).flatten()
            .map(|v| v[2].saturating_add(v[3]).min(10000));
        let active: Vec<_> = district_crises.get(&id).into_iter().flatten().copied()
            .chain(owner.and_then(|o| government_crises.get(o)).into_iter().flatten().copied()).collect();
        let observed = market.is_some() || war.is_some() || ideology.is_some() || !active.is_empty();
        let pressure = active.iter().filter_map(|c| crisis_pressure(c.signal.kind)).max().unwrap_or(0);
        let values = [market.map(|m| m.base_unrest), observed.then_some(pressure), war,
            market.map(|m| m.deprivation), ideology];
        let (unrest_components, unrest, unrest_weight) = components(UNREST_LABELS, values, UNREST_WEIGHTS);
        let main_cause = if let Some(crisis) = active.iter().max_by_key(|c| crisis_pressure(c.signal.kind).unwrap_or(0)) {
            let read = crisis_readout(crisis);
            format!("{}；{}", read.name_zh, read.cause_zh)
        } else if let Some(component) = unrest_components.iter().filter(|c| c.contribution_bps > 0).max_by_key(|c| c.contribution_bps) {
            component.label_zh.to_owned()
        } else if observed { "暂未观测到显著压力".into() } else { "模拟资料不足".into() };
        let coverage = market.and_then(|m| reach_bps(m.district, id, m.point, point,
            m.access.max(district_access.get(&id).copied().unwrap_or_default().score())));
        // The heat layer is an observed center aggregate. Missing geometry only
        // limits the separate radiation layer; it must not erase economic data.
        let market_score = market.map(|m| m.score);
        let market_components = market.map_or_else(|| components(MARKET_LABELS, [None; 6], MARKET_WEIGHTS).0,
            |m| components(MARKET_LABELS, m.values, MARKET_WEIGHTS).0);
        if let (Some(center), Some(market), Some(to), Some(reach)) = (center, market, point, coverage) {
            if let (Some(&index), Some(from)) = (hub_index.get(center), market.point) {
                if distance_km(from, to) > 1. {
                    supply_links.push(SupplyLink { hub_index: index, admin_id: id, from, to,
                        capacity_bps: (u32::from(market.score) * u32::from(reach) / 10000) as u16, coverage_bps: reach });
                }
            }
        }
        district_index.insert(id, districts.len());
        districts.push(DistrictThematic { admin_id: id, name_zh: name, country_name_zh: country_name,
            coordinates: point, unrest_bps: unrest.unwrap_or(0), unrest_observed: unrest.is_some(),
            unrest_observed_weight_bps: unrest_weight, market_capacity_bps: market_score,
            market_observed_weight_bps: market.map_or(0, |m| m.observed),
            unrest_rgba: unrest.map_or(NO_DATA_RGBA, |v| color_for(ThematicLayer::Unrest, f64::from(v))),
            market_rgba: market_score.map_or(NO_DATA_RGBA, |v| color_for(ThematicLayer::MarketCapacity, f64::from(v))),
            active_crises: active.into_iter().map(crisis_readout).collect(), main_cause_zh: main_cause,
            unrest_components, market_components, published_unrest_bps: state.map(|s| s.unrest_bp.min(10000)),
            market_id: center.map(str::to_owned),
            market_name_zh: market.map_or_else(|| "市场资料未覆盖".into(), |m| m.name.clone()),
            coverage_bps: coverage, shortage_bps: market.map(|m| m.shortage),
            daily_turnover_centimes: market.and_then(|m| m.turnover), active_enterprises: market.map_or(0, |m| m.enterprises),
            enterprise_daily_coverage_bps: market.and_then(|m| m.enterprise_daily_coverage),
            credit_outstanding_centimes: market.map_or(0, |m| m.credit) });
    }
    let date = world.clock().current_date();
    ThematicSnapshot { day: world.clock().current_day(), date_zh: format!("{}年{}月{}日", date.year, date.month, date.day),
        districts, hubs, supply_links, district_index, notes_zh: vec![
            "专题指数的权重与辐射距离为显示假设，不改变经济、危机或财政结算，也不代表危机概率。".into(),
            "基础动荡读取市场原值；已含战争及危机调整的政区公布值单列，避免重复累加。".into(),
            "开局尚无日销售与交易流量，按已观测权重归一；资料未覆盖不作零值。".into(),
            "关键商品备货按七日需求衡量；日结后缺口警示读取实际未满足需求与温饱缺口，开局仅提示粮食储备风险。".into(),
            "政区底色读取真实所属市场的能力指数，同一市场同值；坐标缺失只使辐射位置未知，不抹去市场经济读数。".into(),
            "铁路与港口读取正式运输网络的当前开放、运力及封锁状态，包含原生路由实际使用的既有估计运力。".into(),
            "企业产能包含具有正式配方且在营的小企业，按其自身实际售价估值；日利用率只由具有日批次记录的工业企业计算，覆盖比例另列。".into(),
            "圆环和连线只使用真实市场归属；距离可达度只调节连线显示，表示供给范围，不冒充已经执行的货运路线。".into(),
            "所属市场日销售收入为账面扣除佣金后的销售额；企业与信贷读数为中心市场汇总，不是每个政区的独立产出。".into(),
            "危机标注显示触发时读数；当前压力另列。译名缺失明确标记待补，不显示英文内部编号。".into(),
        ] }
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    #[test]
    fn thematic_flow_fed_market_without_idle_stock_is_not_a_severe_shortage() {
        assert_eq!(shortage_bps(true, 0., 100., 1., 1., 0), 0);
        assert_eq!(shortage_bps(true, 50., 100., 1., 1., 0), 5000);
        assert_eq!(shortage_bps(true, 0., 100., 0.4, 1., 0), 6000);
        assert_eq!(shortage_bps(false, 0., 100., 1., 1., 2000), 8000);
    }
    #[test]
    fn thematic_unknown_reach_is_not_full_supply_and_road_only_access_is_zero() {
        let district = AdminId::from_pixel(1).unwrap();
        assert_eq!(reach_bps(None, district, None, Some([0., 0.]), 10000), None);
        assert_eq!(Access::default().score(), 0);
        assert!(Access { rail: 100, port: 0, links: 1 }.score() > 0);
        assert_eq!(reach_bps(Some(district), district, None, None, 0), None);
        assert_eq!(reach_bps(Some(district), district, Some([0., 0.]), Some([0., 0.]), 0), Some(10000));
    }
    #[test]
    fn thematic_actual_paris_routes_and_opening_workshops_are_observed() {
        let bootstrap = crate::formal_bootstrap::WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("german_empire").unwrap();
        let owners = government_owners(&world);
        let (access, _) = transport_access(&world, &owners);
        let paris = world.transport().routing_node("place:paris").unwrap();
        let rail = world.transport().segment("rail_paris_rouen").unwrap();
        assert!(rail.prototype_only, "该实际运行路线保留来源估计标记");
        assert!(world.transport().availability(&rail.id).is_some_and(|a| a.open && a.capacity_units > 0));
        assert!(access.get(paris).is_some_and(|a| a.rail > 0 && a.score() > 0),
            "实际开放巴黎铁路不能因来源标记而被专题漏计");
        let unit = world.market_unit_at("place:paris").unwrap();
        let center = world.stock_center(unit, "place:paris");
        let before = enterprises(&world).0;
        let nominal = &before[&center];
        assert!(nominal.count >= 2 && nominal.capacity >= 8.);
        assert!(nominal.measured_capacity < nominal.capacity, "老式小企业没有日批次记录，不能伪造利用率");
        for firm in ["firm:opening_paris_workshop", "firm:opening_paris_bakery"] {
            world.enterprises.stopped.insert(firm.into());
        }
        let after = enterprises(&world).0;
        let remaining_count = after.get(&center).map_or(0, |r| r.count);
        let remaining_capacity = after.get(&center).map_or(0., |r| r.capacity);
        assert_eq!(nominal.count - remaining_count, 2);
        assert!((nominal.capacity - remaining_capacity - 8.).abs() < 0.001,
            "巴黎两家实际配方每日产能按各自真实价格估值为八货币分");
    }
}
