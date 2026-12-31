//! Both stations draw on the existing British India census, cash and resources.
use super::*;

const UNIT: &str = "cshapes_gw_750";
const POOL: &str = "raj_burma_comparable";
const FIELD: &str = "hub:cshapes_gw_750:yenangyaung";
const PORT: &str = "place:rangoon";
const UPSTREAM: &str = "market:center:hub:cshapes_gw_750:yenangyaung";
const DOWNSTREAM: &str = "market:center:place:rangoon";
// 1901 township (42 villages), Rangoon and Cantonment, comparable Burma.
// Only the proportions are used. No urban classification is assigned here.
const TOWNSHIP: u64 = 17_973;
const CITY: u64 = 234_881;
const BURMA: u64 = 9_136_382;

pub(super) fn district_market(unit: &str, id: AdminId) -> Option<&'static str> {
    match (unit, id.index()) {
        (UNIT, 6033) => Some(UPSTREAM),
        (UNIT, 6024) => Some(DOWNSTREAM),
        _ => None,
    }
}

pub(in crate::formal_bootstrap::administration) fn stock_market(unit: &str, place: &str) -> Option<&'static str> {
    match (unit, place) {
        (UNIT, FIELD) => Some(UPSTREAM),
        (UNIT, PORT | "hub:cshapes_gw_750:rangoon") => Some(DOWNSTREAM),
        _ => None,
    }
}

pub(super) fn bind(
    world: &InitialWorld, nodes: &mut BTreeMap<String, Node>, primary: &mut BTreeMap<String, String>,
    shares: &mut BTreeMap<String, Vec<(String, u64)>>, fixed: &mut BTreeMap<String, AdminId>,
    district_shares: &mut alignment::DistrictShares, centers: &mut BTreeMap<AdminId, String>,
    districts: &mut BTreeMap<AdminId, (String, Arc<MarketScope>)>,
) {
    // Insert after atlas alignment so the well landing cannot claim nearby
    // districts. The source-only opening has no atlas to perform this move.
    let domestic = &world.macro_economy.markets()[UNIT].id;
    let feeders = world.economic_opening.industrial_feeders();
    for (index, center, place) in [(6033, UPSTREAM, FIELD), (6024, DOWNSTREAM, PORT)] {
        let id = AdminId::from_pixel(index).expect("registered Burma district");
        nodes.entry(center.to_owned()).or_insert_with(|| Node::new(UNIT));
        if !world.district_resources.districts.get(&id).is_some_and(|s| s.polity == UNIT) { continue; }
        if feeders {
            // Keep the previous market weights. Their workers cannot also
            // claim hours in the district now assigned to the oil station.
            fixed.retain(|_, old| *old != id);
            for markets in district_shares.values_mut() {
                markets.retain(|_, rows| {
                    rows.retain(|&(old, _)| old != id);
                    !rows.is_empty()
                });
            }
        }
        centers.insert(id, center.to_owned());
        if let Some(row) = districts.get_mut(&id) {
            *row = (center.to_owned(), Arc::new(MarketScope {
                domestic_market_id: domestic.clone(), center_place: Some(place.into()),
                level: if world.administrative_opening.places.get(place) == Some(&id) {
                    MarketLevel::District
                } else { MarketLevel::Regional },
            }));
        }
    }
    let Some(main) = primary.get_mut(POOL) else { return };
    if world.market_unit_for_population(POOL) != Some(UNIT) || !feeders && district_shares.contains_key(POOL) { return; }
    let mut rest = shares.get(POOL).cloned().unwrap_or_else(|| vec![(main.clone(), 1)]);
    // Remove any former fallback allocation to these two addresses before
    // apportioning the remainder. Preserve the other relative weights.
    rest.retain(|(id, _)| id != UPSTREAM && id != DOWNSTREAM);
    if rest.is_empty() { rest.push((domestic.clone(), 1)); }
    let Some(total) = rest.iter().try_fold(0u64, |sum, (_, weight)| sum.checked_add(*weight)) else { return };
    if total == 0 || total.checked_mul(BURMA).is_none() { return; }
    if !rest.iter().any(|(id, _)| id == main) { *main = rest.last().unwrap().0.clone(); }
    for (_, weight) in &mut rest { *weight *= BURMA - TOWNSHIP - CITY; }
    rest.insert(0, (DOWNSTREAM.into(), total * CITY));
    rest.insert(0, (UPSTREAM.into(), total * TOWNSHIP));
    shares.insert(POOL.into(), rest);
    fixed.remove(POOL);
    let portions = district_shares.entry(POOL.into()).or_default();
    for (index, center) in [(6033, UPSTREAM), (6024, DOWNSTREAM)] {
        portions.insert(center.into(), vec![(AdminId::from_pixel(index).unwrap(), 1)]);
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn rangoon_markets_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        let net = self.transport.network();
        let Some(shore) = net.routing_node(PORT) else { return false };
        let Some(shares) = book.pool_shares.get(POOL) else { return false };
        if self.economic_opening.industrial_feeders() {
            let oil = |s: &str| matches!(s, UPSTREAM | DOWNSTREAM);
            if book.pool_markets.values().any(|center| oil(center))
                || book.pool_shares.iter().any(|(pool, rows)| pool != POOL && rows.iter().any(|(id, _)| oil(id)))
                || book.resource_centers.iter().any(|(&id, center)| oil(center)
                    && district_market(UNIT, id) != Some(center.as_str())) {
                return false;
            }
        }
        [(FIELD, UPSTREAM, "firm:burma_yenangyaung"), (PORT, DOWNSTREAM, "firm:burma_rangoon")]
            .into_iter().all(|(place, center, firm)| {
                self.transport.freight_unit(place) == Some(UNIT) && self.transport.freight_station(place).is_some()
                    && self.stock_center(UNIT, place) == center
                    && self.macro_economy.local.get(center).is_some_and(|m| m.unit == UNIT)
                    && shares.iter().any(|(id, weight)| id == center && *weight > 0)
                    && self.enterprise_opening.industry.get(firm).is_some_and(|p| p.rangoon_site()
                        && book.resource_centers.get(&p.district_id).is_some_and(|id| id == center)
                        && self.credit_center(p).is_ok_and(|id| id == center))
            })
            && self.macro_economy.pooled_bunker_market(&self.transport, shore)
                .is_some_and(|(_, id)| id == DOWNSTREAM)
            && ["river:irrawaddy:0", "river:irrawaddy:1", "river:irrawaddy:2",
                "sea:mm_rangoon__sg_singapore", "sea:mm_rangoon__in_kolkata"]
                .into_iter().all(|id| net.segment(id).is_some())
    }
}
