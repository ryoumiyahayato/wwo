//! One industrial catchment. The well is a producer origin, not a second
//! population, trade endpoint or copy of the refinery's district.
use super::*;

const UNIT: &str = "cshapes_gw_850";
pub(super) const PLACE: &str = "hub:cshapes_gw_850:pangkalan_brandan";
pub(super) const CENTER: &str = "market:center:hub:cshapes_gw_850:pangkalan_brandan";

pub(super) fn bind(
    world: &InitialWorld, installed: bool, nodes: &mut BTreeMap<String, Node>,
    primary: &BTreeMap<String, String>, shares: &mut BTreeMap<String, Vec<(String, u64)>>,
    fixed: &mut BTreeMap<String, AdminId>, portions: &mut alignment::DistrictShares,
    centers: &mut BTreeMap<AdminId, String>, districts: &mut BTreeMap<AdminId, (String, Arc<MarketScope>)>,
) -> Option<()> {
    let id = AdminId::from_pixel(4381)?;
    let main = primary.get(UNIT)?;
    if nodes.contains_key(CENTER) || world.district_resources.districts.get(&id)?.polity != UNIT
        || fixed.iter().any(|(pool, &site)| site == id && pool != UNIT)
        || portions.iter().any(|(pool, map)| pool != UNIT &&
            map.values().flatten().any(|&(site, _)| site == id)) { return None; }
    // Retain the original denominator, other pools and the named address.
    // Without an atlas, use the same settlement weights over the entire
    // polity to project this district alone from the unlocated balance.
    let mut plan = portions.get(UNIT).cloned().unwrap_or_default();
    let (mut row, weight) = if installed {
        let previous = centers.get(&id)?;
        let old = plan.get_mut(previous)?;
        let index = old.iter().position(|&(site, _)| site == id)?;
        let (_, weight) = old.remove(index);
        let mut row = shares.get(UNIT).cloned().unwrap_or_else(||
            vec![(main.clone(), weight + old.iter().map(|x| x.1).sum::<u64>())]);
        let (_, count) = row.iter_mut().find(|(key, _)| key == previous)?;
        *count = count.checked_sub(weight)?;
        row.retain(|(_, n)| *n > 0);
        plan.retain(|_, sites| !sites.is_empty());
        (row, weight)
    } else {
        if !plan.is_empty() || shares.contains_key(UNIT) { return None; }
        let (weight, total) = alignment::settlement_share(world, UNIT, id)?;
        (vec![(main.clone(), total.checked_sub(weight)?)], weight)
    };
    if weight == 0 || !row.iter().any(|(key, n)| key == main && *n > 0) { return None; }
    row.insert(0, (CENTER.into(), weight));
    plan.insert(CENTER.into(), vec![(id, weight)]);
    portions.insert(UNIT.into(), plan);
    shares.insert(UNIT.into(), row);
    fixed.remove(UNIT);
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
    // shift_labor also totals the Java children of this root. Project only
    // its direct, anonymous residents. As in market_household_inputs the
    // 55% unknown-age share supplies hours but no certified adult status.
    pub(in crate::formal_bootstrap) fn langkat_crew_limits(&self, clock: crate::formal_clock::GameClock) -> [i64; 2] {
        if !self.economic_opening.industry_works() { return [0; 2]; }
        let Some(book) = self.administrative_market_book() else { return [0; 2] };
        let Some(main) = book.pool_markets.get(UNIT) else { return [0; 2] };
        let mut unknown = self.population.unclassified(UNIT).unwrap_or(0);
        let mut adults = 0;
        for (id, definition, members) in self.population.cohorts_in(UNIT) {
            let free = members.saturating_sub(self.service.cohort_serving(UNIT, id))
                .saturating_sub(self.migration_reserved_cohort(UNIT, Some(id)));
            match self.population.cohort_age_at(id, definition, clock) {
                None => unknown += free,
                Some(age) if age.youngest >= 18 && age.oldest.is_some_and(|end| end <= 64) => adults += free,
                _ => (),
            }
        }
        let here = |n| book.portions(UNIT, main, n).into_iter()
            .find_map(|(key, count)| (key == CENTER).then_some(count)).unwrap_or_default() as i64;
        [here(adults), here(unknown.saturating_sub(self.migration_reserved_at(UNIT))) * 55 / 100]
    }

    pub(in crate::formal_bootstrap) fn langkat_markets_bound(&self) -> bool {
        let Some(book) = self.administrative_market_book() else { return false };
        let Some(node) = book.nodes.get(CENTER) else { return false };
        let id = AdminId::from_pixel(4381).unwrap();
        node.unit == UNIT && node.resources.named_oil_only
            && self.stock_center(UNIT, PLACE) == CENTER
            && node.resources.districts.len() == 1 && node.resources.districts[0].id == id
            && book.resource_centers.get(&id).is_some_and(|s| s == CENTER)
            && book.pool_shares.get(UNIT).is_some_and(|rows| rows.iter().any(|(s,n)| s == CENTER && *n > 0))
            && self.macro_economy.local.get(CENTER).is_some_and(|m| m.unit == UNIT)
            && ["firm:langkat_telaga_said", "firm:langkat_brandan"].into_iter().all(|key|
                self.enterprise_opening.industry.get(key).is_some_and(|plant|
                    plant.langkat_site() && self.credit_center(plant).is_ok_and(|s| s == CENTER)))
    }
}
