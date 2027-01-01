//! Two state catchments. Only their census districts change warehouse.
//! The river hubs locate the depots, not the rubber trees or the residents.
use super::*;
use crate::formal_macro::{AMAZON_MARKETS, MacroEconomy};
use crate::formal_save::invalid;

const UNIT: &str = "brazil_1900";

pub(super) fn bind(
    world: &InitialWorld, transfer: bool, nodes: &mut BTreeMap<String, Node>,
    primary: &mut BTreeMap<String, String>, shares: &mut BTreeMap<String, Vec<(String, u64)>>,
    fixed: &mut BTreeMap<String, AdminId>, portions: &mut alignment::DistrictShares,
    centers: &mut BTreeMap<AdminId, String>, districts: &mut BTreeMap<AdminId, (String, Arc<MarketScope>)>,
    settlements: &mut BTreeMap<String, String>,
) {
    // A depot already assigned elsewhere cannot be folded into these accounts.
    // Leave the binding incomplete for the opening guard, including on restore.
    if transfer && AMAZON_MARKETS.into_iter().any(|(pixel, pool, center)| {
        let id = AdminId::from_pixel(pixel).unwrap();
        nodes.contains_key(center) || !primary.contains_key(pool) || !centers.contains_key(&id)
            || world.district_resources.by_region.get(pool) != Some(&id)
            || fixed.iter().any(|(other, &site)| other != pool && site == id)
            || portions.iter().any(|(other, plan)| other != pool
                && plan.values().flatten().any(|&(site, _)| site == id))
    }) { return; }
    for (pixel, pool, center) in AMAZON_MARKETS {
        let id = AdminId::from_pixel(pixel).unwrap();
        // Seed zero accounts for the original subscriptions and household books.
        nodes.entry(center.into()).or_insert_with(|| Node::new(UNIT));
        if !transfer { continue; }
        primary.insert(pool.into(), center.into());
        shares.remove(pool);
        settlements.remove(pool);
        portions.remove(pool);
        fixed.insert(pool.into(), id);
        centers.insert(id, center.into());
        if let Some(row) = districts.get_mut(&id) {
            *row = (center.into(), Arc::new(MarketScope {
                domestic_market_id: world.macro_economy.markets()[UNIT].id.clone(),
                center_place: center.strip_prefix("market:center:").map(str::to_owned),
                level: MarketLevel::Regional,
            }));
        }
    }
}

impl InitialWorld {
    pub(crate) fn amazon_markets_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        AMAZON_MARKETS.into_iter().all(|(pixel, pool, center)| {
            let id = AdminId::from_pixel(pixel).unwrap();
            let place = center.strip_prefix("market:center:").unwrap();
            self.market_unit_for_population(pool) == Some(UNIT)
                && self.district_resources.by_region.get(pool) == Some(&id)
                && self.transport.network().unit_at(place) == Some(UNIT)
                && self.stock_center(UNIT, place) == center
                && book.pool_markets.get(pool).is_some_and(|key| key == center)
                && book.pool_districts.get(pool) == Some(&id)
                && book.resource_centers.get(&id).is_some_and(|key| key == center)
                && book.nodes.get(center).is_some_and(|n| n.unit == UNIT && n.resources.districts.len() == 1
                    && n.resources.districts[0].id == id && n.resources.districts[0].polity == UNIT)
                && self.macro_economy.local.get(center).is_some_and(|m| m.unit == UNIT && m.warehouse.is_some())
        })
    }
}

// When both states came from one warehouse, the second transfer divides
// only its residual population, class balances, cash and shelves.
pub(super) fn split(old: &MarketBook, new: &MarketBook, economy: &mut MacroEconomy,
    cash: &mut BTreeMap<String, [i64; 5]>) -> std::io::Result<BTreeSet<String>> {
    let mut remaining = BTreeMap::new();
    let mut affected = BTreeSet::new();
    for (_, pool, center) in AMAZON_MARKETS {
        let pop = &new.nodes.get(center).ok_or_else(|| invalid("conflicting Amazon warehouse"))?.population;
        if pop.residents == 0 || old.nodes[center].population.residents != 0 {
            return Err(invalid("invalid Amazon state census"));
        }
        let primary = old.pool_markets.get(pool).ok_or_else(|| invalid("missing Amazon census account"))?;
        let mut classes = pop.classes;
        let mut before = 0;
        let mut donors = Vec::new();
        let mut shares = BTreeMap::new();
        for (key, n, background) in old.resident_portions(pool, primary, pop.residents, pop.residents - pop.background) {
            if n == 0 { continue; }
            let source = &old.nodes[key].population;
            let (total, anon, counts, work) = remaining.entry(key.clone()).or_insert((
                source.residents, source.background, source.classes, source.annual_civilian_labor_hours));
            let hours = alignment::pro_rata(pop.annual_civilian_labor_hours, before, before + n, pop.residents);
            before += n;
            let moved = alignment::split_classes(&mut classes, n);
            let weights = std::array::from_fn(|i| (moved[i], counts[i].max(1)));
            if n > *total || background > *anon || hours > *work || shares.insert(key.clone(), weights).is_some() {
                return Err(invalid("overlapping Amazon warehouse shares"));
            }
            donors.push((key.clone(), n, *total));
            *total -= n;
            *anon -= background;
            *work -= hours;
            for (count, moved) in counts.iter_mut().zip(moved) {
                *count = count.checked_sub(moved).ok_or_else(|| invalid("invalid Amazon class balance"))?;
            }
        }
        if before != pop.residents || classes != [0; 5] {
            return Err(invalid("missing Amazon warehouse shares"));
        }
        economy.split_regional_stock(center, &donors, &shares, cash)?;
        affected.insert(center.to_owned());
    }
    for (key, expected) in remaining {
        let pop = &new.nodes[&key].population;
        if expected != (pop.residents, pop.background, pop.classes, pop.annual_civilian_labor_hours) {
            return Err(invalid("Amazon warehouse split changed labor or households"));
        }
        affected.insert(key);
    }
    Ok(affected)
}
