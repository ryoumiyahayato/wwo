//! One census catchment and one resource budget for Assam Oil. The
//! Digboi siding is a private stock location, never another resident pool.
use super::*;

const UNIT: &str = "cshapes_gw_750";
const POOL: &str = "raj_assam_comparable";
pub(super) const PLACE: &str = "hub:cshapes_gw_750:margherita";
pub(super) const CENTER: &str = "market:center:hub:cshapes_gw_750:margherita";

// Imperial Gazetteer XVI, p. 122. Dibrugarh subdivision includes 800
// villages. Use only its weight in the comparable provincial return.
const SUBDIVISION: u64 = 286_572;
const PROVINCE: u64 = 5_758_975;

pub(super) fn bind(
    world: &InitialWorld, nodes: &mut BTreeMap<String, Node>,
    primary: &BTreeMap<String, String>, shares: &mut BTreeMap<String, Vec<(String, u64)>>,
    fixed: &mut BTreeMap<String, AdminId>, portions: &mut alignment::DistrictShares,
    centers: &mut BTreeMap<AdminId, String>, districts: &mut BTreeMap<AdminId, (String, Arc<MarketScope>)>,
) -> Option<()> {
    let id = AdminId::from_pixel(4429)?;
    let main = primary.get(POOL)?;
    if nodes.contains_key(CENTER) || world.market_unit_for_population(POOL) != Some(UNIT)
        || world.district_resources.districts.get(&id)?.polity != UNIT { return None; }
    let mut rest = shares.get(POOL).cloned().unwrap_or_else(|| vec![(main.clone(), 1)]);
    if rest.iter().any(|(center, _)| center == CENTER)
        || !rest.iter().any(|(center, n)| center == main && *n > 0) { return None; }
    let total = rest.iter().try_fold(0u64, |sum, (_, weight)| sum.checked_add(*weight))?;
    total.checked_mul(PROVINCE)?;
    for (_, weight) in &mut rest { *weight *= PROVINCE - SUBDIVISION; }
    rest.insert(0, (CENTER.into(), total * SUBDIVISION));
    // No fallback labour may be allocated to the same extraction site again.
    fixed.retain(|_, site| *site != id);
    for plan in portions.values_mut() {
        plan.retain(|_, rows| {
            rows.retain(|&(site, _)| site != id);
            !rows.is_empty()
        });
    }
    portions.entry(POOL.into()).or_default().insert(CENTER.into(), vec![(id, 1)]);
    fixed.remove(POOL);
    shares.insert(POOL.into(), rest);
    nodes.insert(CENTER.into(), Node::new(UNIT));
    centers.insert(id, CENTER.into());
    if let Some(entry) = districts.get_mut(&id) {
        *entry = (CENTER.into(), Arc::new(MarketScope {
            domestic_market_id: world.macro_economy.markets()[UNIT].id.clone(),
            center_place: Some(PLACE.into()), level: MarketLevel::Regional,
        }));
    }
    Some(())
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn prepare_assam_opening(&mut self) {
        self.administrative_market_book = Some(MarketBook::open_with_assam(self, false));
    }

    pub(in crate::formal_bootstrap) fn split_assam_opening(&mut self,
        cash: &mut BTreeMap<String, [i64;5]>) -> std::io::Result<()> {
        use crate::formal_save::invalid;
        let old = self.administrative_market_book.as_ref().ok_or_else(|| invalid("missing Assam opening"))?;
        let mut new = MarketBook::open(self);
        new.collect_population(self);
        let n = self.population.resident_pools().find_map(|(id, total)| (id == POOL).then_some(total))
            .and_then(|n| n.checked_sub(self.population.named_in_pool(POOL)))
            .ok_or_else(|| invalid("missing Assam census"))?;
        let main = old.pool_markets.get(POOL).ok_or_else(|| invalid("missing Assam address"))?;
        let after: BTreeMap<_,_> = new.portions(POOL, main, n).into_iter().collect();
        let mut donors = Vec::new();
        let mut class_shares = BTreeMap::new();
        for (key, before) in old.portions(POOL, main, n) {
            let moved = before.checked_sub(*after.get(key).unwrap_or(&0))
                .ok_or_else(|| invalid("negative Assam split"))?;
            let total = old.nodes[key].population.residents;
            if new.nodes[key].population.residents.checked_add(moved) != Some(total) {
                return Err(invalid("Assam census and warehouse shares disagree"));
            }
            if moved > 0 {
                let classes = old.nodes[key].population.classes;
                let remaining = new.nodes[key].population.classes;
                class_shares.insert(key.clone(), std::array::from_fn(|i|
                    (classes[i].saturating_sub(remaining[i]), classes[i].max(1))));
                donors.push((key.clone(), moved, total));
            }
        }
        let moved = donors.iter().map(|row| row.1).sum::<u64>();
        if moved == 0 || new.nodes.get(CENTER).is_none_or(|node| node.population.residents != moved)
            || old.nodes[CENTER].population.residents != 0 {
            return Err(invalid("unassigned Dibrugarh residents"));
        }
        self.macro_economy.split_regional_stock(CENTER, &donors, &class_shares, cash)?;
        let regional = if self.economic_opening.industry_amazon() {
            amazon::split(old, &new, &mut self.macro_economy, cash)?
        } else { BTreeSet::new() };
        for id in donors.iter().map(|r| r.0.as_str()).chain(std::iter::once(CENTER))
            .chain(regional.iter().map(String::as_str)) {
            let pop = &new.nodes[id].population;
            let node = self.macro_economy.local.get_mut(id).unwrap();
            let mut housing = crate::formal_macro::housing::HousingBook::default();
            for (&district, &residents) in &pop.district_residents {
                let urban = pop.district_urban_residents.get(&district).copied().unwrap_or(0);
                housing.districts.insert(district, crate::formal_macro::housing::Houses::opening(residents, urban));
            }
            node.housing = Some(housing);
            node.warehouse.as_mut().unwrap().set_shares(pop.classes.map(|n| n as f64 / pop.residents.max(1) as f64));
        }
        self.administrative_market_book = Some(new);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn assam_crew_limits(&self, clock: crate::formal_clock::GameClock) -> [i64;2] {
        if !self.economic_opening.industry_assam() { return [0;2]; }
        let Some(book) = self.administrative_market_book() else { return [0;2] };
        let Some(main) = book.pool_markets.get(POOL) else { return [0;2] };
        let mut unknown = self.population.unclassified(POOL).unwrap_or(0);
        let mut adults = 0;
        for (id, definition, members) in self.population.cohorts_in(POOL) {
            let free = members.saturating_sub(self.service.cohort_serving(POOL, id))
                .saturating_sub(self.migration_reserved_cohort(POOL, Some(id)));
            match self.population.cohort_age_at(id, definition, clock) {
                None => unknown += free,
                Some(age) if age.youngest >= 18 && age.oldest.is_some_and(|end| end <= 64) => adults += free,
                _ => (),
            }
        }
        let here = |n| book.portions(POOL, main, n).into_iter()
            .find_map(|(key, count)| (key == CENTER).then_some(count)).unwrap_or_default() as i64;
        [here(adults), here(unknown.saturating_sub(self.migration_reserved_at(POOL))) * 55 / 100]
    }

    pub(in crate::formal_bootstrap) fn assam_markets_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        let Some(node) = book.nodes.get(CENTER) else { return false };
        let id = AdminId::from_pixel(4429).unwrap();
        node.unit == UNIT && node.resources.named_oil_only && self.stock_center(UNIT, PLACE) == CENTER
            && node.resources.districts.len() == 1 && node.resources.districts[0].id == id
            && book.resource_centers.get(&id).is_some_and(|s| s == CENTER)
            && self.macro_economy.local.get(CENTER).is_some_and(|m| m.unit == UNIT && m.assam.is_some())
            && self.enterprise_opening.industry.get("firm:assam_margherita").is_some_and(|p|
                p.assam_site() && self.credit_center(p).is_ok_and(|s| s == CENTER))
    }
}
