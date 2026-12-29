//! Only registered commodity IDs; quantities are milli catalogue units and cash
//! is transferred from the existing treasury to the existing market ledger.
use super::*;
use crate::formal_ledger::MAX_AMOUNT;
use crate::formal_macro::PRICE_SCALE;

pub const MILITARY_GOODS: [&str; 10] = ["small_arms", "ammunition", "coal", "coke", "pig_iron", "steel", "crude_petroleum", "machinery", "maize", "preserved_food"];
const EQUIPMENT: [&str; 3] = ["small_arms", "steel", "machinery"];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArmyOrdnance {
    pub equipment_milli: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "super::rearm::PatternIssue::empty")]
    pub(super) pattern_issue: super::rearm::PatternIssue,
    pub equipment_bp: u16,
    pub ammunition_bp: u16,
    pub maintenance_bp: u16,
    /// Current head of separately accounted pack animals; old rosters have
    /// no such register and must not infer mules from infantry headcount.
    #[serde(default,skip_serializing_if="is_zero_heads")]
    pub pack_animals:u32,
    pub rail_supported: bool,
    pub last_day: Option<i64>,
    pub last_demand_milli: BTreeMap<String, i64>,
    pub last_bought_milli: BTreeMap<String, i64>,
    /// Freight was paid for when dispatched. Keep real receipts apart from
    /// retail purchases, and never count undelivered units as issued stores.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub last_allocated_milli: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub last_delayed_milli: BTreeMap<String, i64>,
    /// Unspent part of today's field issue. Procurement history and durable
    /// equipment are never debited by a tactical settlement.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub field_stores_milli: BTreeMap<String, i64>,
    /// Daily staple issues are consumed on distribution, never part of field stores.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rations: Option<RationIssue>,
    /// Total paid by this unit on last_day, including staple purchases.
    pub last_spending: i64,
    pub mobilized: bool,
    pub peacetime: bool,
    pub demobilized: u64,
    march_credit: u64,
}
fn is_zero_heads(n:&u32)->bool{*n==0}
impl Default for ArmyOrdnance {
    fn default() -> Self {
        Self { pack_animals:0, equipment_milli: BTreeMap::new(), pattern_issue: Default::default(), equipment_bp: 0, ammunition_bp: 0, maintenance_bp: 0,
            rail_supported: false, last_day: None, last_demand_milli: BTreeMap::new(), last_bought_milli: BTreeMap::new(),
            last_allocated_milli: BTreeMap::new(), last_delayed_milli: BTreeMap::new(), field_stores_milli: BTreeMap::new(), rations: None, last_spending: 0, mobilized: false, peacetime: false, demobilized: 0, march_credit: 0 }
    }
}
impl ArmyOrdnance {
    pub(super) fn close_field_issue(&mut self) {
        // Close the outstanding requirement and today's field issue immediately.
        // Keep the paid receipt and day stamp for accounting and retry protection.
        self.mobilized = false;
        self.last_demand_milli.clear();
        self.last_delayed_milli.clear();
        self.last_allocated_milli.clear();
        self.field_stores_milli.clear();
        self.ammunition_bp = 0;
        self.maintenance_bp = 0;
        self.equipment_bp = 0;
        self.rail_supported = false;
    }

    pub(super) fn valid(&self, day: i64) -> bool {
        [self.equipment_bp, self.ammunition_bp, self.maintenance_bp].into_iter().all(|v| v <= 10_000)
            && self.last_day.is_none_or(|d| (0..=day).contains(&d)) && (0..=MAX_AMOUNT).contains(&self.last_spending)
            && self.pattern_issue.valid_for(&self.equipment_milli)
            && self.march_credit < 10_000
            && self.field_stores_milli.iter().all(|(good, n)| {
                matches!(good.as_str(), "ammunition" | "coal" | "coke" | "pig_iron" | "steel" | "crude_petroleum")
                    && *n > 0 && *n <= self.last_bought_milli.get(good).copied().unwrap_or(0)
                        .saturating_add(self.last_allocated_milli.get(good).copied().unwrap_or(0))
            })
            && self.equipment_milli.iter().all(|(g,n)| EQUIPMENT.contains(&g.as_str()) && (0..=MAX_AMOUNT).contains(n))
            && [&self.last_demand_milli, &self.last_bought_milli, &self.last_allocated_milli, &self.last_delayed_milli].into_iter().all(|m|
                m.iter().all(|(g,n)| MILITARY_GOODS.contains(&g.as_str()) && (0..=MAX_AMOUNT).contains(n)))
    }
    pub(super) fn march_metres(&mut self, metres: u64, mobility_bp: u64) -> u64 {
        // Preserve old bounded credit as a sub-metre remainder, not a free
        // fraction of a 5/25/50 km display cell.
        let amount = u128::from(metres) * u128::from(mobility_bp) + u128::from(self.march_credit);
        self.march_credit = (amount % 10_000) as u64;
        (amount / 10_000).min(u128::from(u64::MAX)) as u64
    }
}
fn quantity(n: u128) -> i64 { n.min(MAX_AMOUNT as u128) as i64 }
impl StrategicArmy {
    pub fn equipment_targets(&self) -> BTreeMap<String, i64> {
        let c = self.effective_composition();
        [("small_arms", u128::from(c.infantry) + u128::from(c.cavalry)),
         ("steel", u128::from(c.artillery) * 30 + u128::from(c.armor) * 200),
         ("machinery", u128::from(c.artillery) * 2 + u128::from(c.armor) * 10)]
            .into_iter().filter(|(_,n)| *n > 0).map(|(g,n)| (g.into(),quantity(n))).collect()
    }
    pub(super) fn equipment_coverage(&self) -> u16 {
        self.equipment_targets().iter().map(|(g,n)|
            (i128::from(self.ordnance.equipment_milli.get(g).copied().unwrap_or(0)) * 10_000 / i128::from(*n)).min(10_000) as u16)
            .min().unwrap_or(10_000)
    }
    /// Balance assumptions, expressed in milli catalogue units per personnel.
    /// Ammunition's catalogue unit is one million rounds; fuels/metals are tonnes.
    pub fn daily_military_demand(&self, war: bool) -> BTreeMap<String, i64> {
        if self.strength == 0 { return BTreeMap::new(); }
        let c = self.effective_composition();
        let (i,k,a,t) = (u128::from(c.infantry),u128::from(c.cavalry),u128::from(c.artillery),u128::from(c.armor));
        let intensity = if war { 10 } else { 1 };
        [("ammunition", (i * 5 + k * 3 + a * 150 + t * 100) * intensity / 1000),
         ("maize", (k + u128::from(self.ordnance.pack_animals)) * 4),
         ("coal", (a * 2 + t * 8) * intensity / 10),
         ("coke", (a + t * 4) * intensity / 20),
         ("pig_iron", (a + t * 5) * intensity / 20),
         ("steel", (a + t * 10) * intensity / 20),
         ("crude_petroleum", t * intensity)]
            .into_iter().filter(|(g,n)| *n > 0 || *g == "ammunition")
            .map(|(g,n)| (g.into(), quantity(n.max(1)))).collect()
    }
}
impl InitialWorld {

    // Legacy national stores are serviced only from the sovereign's mapped
    // capital district. Missing/stale capital location does not create a road.
    pub(in crate::formal_bootstrap) fn depot_service_station(&self, owner: &str) -> Option<&str> {
        let polity = self.political_organization(owner)?.opening_polity_id.as_deref()?;
        let capital = self.sources.polities().get(polity)?.capital.as_ref()?;
        let point = [capital.lon, capital.lat];
        let district = self.administrative_opening.district_at(point)?;
        self.controlled_logistics_station(owner, district, point)
    }

    pub(in crate::formal_bootstrap) fn controlled_logistics_station(
        &self, owner: &str, district: crate::administrative::AdminId, point: [f64; 2],
    ) -> Option<&str> {
        use crate::transport::{NodeCoverage, NodeKind};
        if self.administration().get(district)?.controlling_government_org_id.as_deref() != Some(owner)
            || self.supply_controller(district) != Some(owner) { return None; }
        let network = self.transport.network();
        network.nodes().filter(|node|
            matches!(node.kind, NodeKind::City | NodeKind::Port)
                && network.coverage(&node.id) == NodeCoverage::Connected
                && network.routing_node(&node.id) == Some(node.id.as_str())
                && self.administrative_opening.station_district(network, &node.id) == Some(district))
            .filter_map(|node| {
                let [lon, lat] = self.place_coordinates(&node.id)?;
                let dx = (point[0] - lon).abs();
                let distance = dx.min(360. - dx).powi(2) + (point[1] - lat).powi(2);
                Some((node.id.as_str(), distance))
            })
            .min_by(|(a,x),(b,y)| x.total_cmp(y).then_with(|| a.cmp(b))).map(|(station,_)| station)
    }

    pub(super) fn supply_from_military_depot(&mut self, id: &str, good: &str, limit: i64) -> io::Result<(i64, i64)> {
        self.issue_from_depots(id, good, limit, true)
    }

    fn issue_from_depots(&mut self, id: &str, good: &str, limit: i64, allow_local: bool) -> io::Result<(i64, i64)> {
        use crate::formal_bootstrap::finance::armories::Draw;
        if limit <= 0 { return Ok((0, 0)); }
        let army = &self.armies.units[id];
        let Some(district) = self.deployed_district(army) else { return Ok((0, 0)); };
        let owner = army.government.clone();
        let point = army.point;
        let eligible = self.treasury_issue_authorized(id, good)
            && self.supply_controller(district) == Some(owner.as_str())
            && self.administration().get(district).is_some_and(|r|
                r.controlling_government_org_id.as_deref() == Some(owner.as_str())
                && r.occupation == crate::administrative::Occupation::Unoccupied);
        let draws = if eligible { self.treasury_draw_plan(&owner, district, good, limit) } else { Vec::new() };
        let local = draws.iter().map(|(_, n)| *n).sum::<i64>();
        let left = limit - local;
        let (national, mut dispatched) = self.issue_from_national_depot(id, good, left, allow_local)?;
        if eligible && left > 0 && national == 0 && dispatched == 0 {
            let remote = self.treasury_arms(&owner, good).filter(|(_, site, _)| *site != district)
                .filter_map(|(center, site, n)| {
                    let source = center.strip_prefix("market:center:")?;
                    let network = self.transport.network();
                    let from = network.routing_node(source)?;
                    if self.administrative_opening.station_district(network, from) != Some(site) { return None; }
                    Some((center.to_owned(), from.to_owned(), n.min(left)))
                }).collect::<Vec<_>>();
            if !remote.is_empty() {
                if let Some(to) = self.controlled_logistics_station(&owner, district, point).map(str::to_owned) {
                    for (center, from, n) in remote {
                        dispatched = self.dispatch_depot_freight(&owner, id, &from, &to, good, n)?;
                        if dispatched > 0 {
                            self.draw_treasury_arms(&owner, good, &center, id, dispatched, Draw::Dispatch);
                            break;
                        }
                    }
                }
            }
        }
        // Prepositioning accounts for nearby stock but must not withdraw it.
        if !allow_local { return Ok((0, dispatched)); }
        for (center, n) in draws {
            self.draw_treasury_arms(&owner, good, &center, id, n, Draw::Supply);
        }
        Ok((local + national, dispatched))
    }

    fn issue_from_national_depot(&mut self, id: &str, good: &str, limit: i64, allow_local: bool) -> io::Result<(i64, i64)> {
        let army = &self.armies.units[id];
        if !self.army_supplied_by_home(army) || !self.military_counter_public(army) || army.destination.is_some() {
            return Ok((0, 0));
        }
        let Some(district) = self.deployed_district(army) else { return Ok((0, 0)); };
        let owner = army.government.clone();
        let existing = self.armies.depots.get(&owner).and_then(|m| m.get(good)).copied().unwrap_or(0);
        let n = existing.min(limit);
        if n <= 0 { return Ok((0, 0)); }
        let Some(from) = self.depot_service_station(&owner).map(str::to_owned) else { return Ok((0, 0)); };
        let Some(to) = self.controlled_logistics_station(&owner, district, army.point).map(str::to_owned)
            else { return Ok((0, 0)); };
        let local = self.administrative_opening.station_district(self.transport.network(), &from) == Some(district);
        if local && !allow_local { return Ok((n, 0)); }
        let dispatched = if local { 0 } else {
            self.dispatch_depot_freight(&owner, id, &from, &to, good, n)?
        };
        let debit = if local { n } else { dispatched };
        if debit > 0 {
            let stores = self.armies.depots.get_mut(&owner).expect("validated depot inventory");
            let quantity = stores.get_mut(good).expect("validated depot item");
            *quantity -= debit;
            if *quantity == 0 { stores.remove(good); }
            if stores.is_empty() { self.armies.depots.remove(&owner); }
        }
        Ok((if local { n } else { 0 }, dispatched))
    }

    /// AI may pre-position only missing equipment at a different service station.
    /// Local depot stock is still issued by the ordinary daily procurement step.
    pub(in crate::formal_bootstrap) fn preposition_depot_equipment(&mut self, id: &str) -> io::Result<()> {
        let Some(a) = self.armies.units.get(id) else { return Ok(()); };
        if self.deployed_district(a).is_none()
            || self.army_unavailable_for_land(id) || !self.military_counter_public(a) || !self.army_supplied_by_home(a)
            || a.destination.is_some() || self.armies.engaged(id)
        { return Ok(()); }
        let missing: Vec<_> = a.equipment_targets().into_iter().filter_map(|(good, required)| {
            if self.org_registry.allocation.stopped(id,&good) { return None; }
            let required = self.org_registry.allocation.target(id,&good).limit(required);
            let held = a.ordnance.equipment_milli.get(&good).copied().unwrap_or(0)
                .saturating_add(self.in_transit_army_milli(id, &good))
                .saturating_add(self.unissued_army_freight_milli(id, &good));
            (required > held).then(|| (good, required - held))
        }).collect();
        for (good, n) in missing {
            let (_, dispatched) = self.issue_from_depots(id, &good, n, false)?;
            // Leave the rest of the daily treasury budget to ordinary procurement.
            if dispatched > 0 { break; }
        }
        Ok(())
    }

    /// A physically separate recruiting district is required; an AI order must
    /// use the same paid passenger transit as the explicit command.
    pub(in crate::formal_bootstrap) fn paid_replacement_need(&self, id: &str) -> Option<u64> {
        let a = self.armies.units.get(id)?;
        if !self.home_commands_army(a) || !self.district_owes_military_service(a.district, &a.government) {
            return None;
        }
        let receiving = self.deployed_district(a)?;
        let origin = self.transport.network().routing_node(&a.recruiting_place)?;
        let terminal = self.controlled_logistics_station(&a.government, receiving, a.point)?;
        if origin == terminal || a.destination.is_some() || self.armies.engaged(id)
            || self.army_unavailable_for_land(id) || a.condition.shortage_days != 0
            || a.condition.arrears_centimes != 0
        { return None; }
        // Wounded already on the roll define the temporary replacement need;
        // consider at most one small, fully paid passenger booking per review.
        let n = a.condition.wounded.min(a.strength / 20).min(12);
        (n > 0).then_some(n)
    }

    // No stock is an ordinary shortage. A malformed local offer is not: reject
    // that lot, leave its stock/cash untouched and expose the reason via the
    // host's diagnostic report. Other suppliers and the daily close may proceed.
    pub(super) fn army_supply_price(
        &self,
        id: &str,
        unit: &str,
        center: &str,
        good: &str,
    ) -> Option<i64> {
        let cause = match self.local_market_quote(unit, center, good) {
            Ok(quote) if quote.unit_centimes > 0 => return Some(quote.unit_centimes),
            Ok(quote) => format!("invalid unit_centimes={}", quote.unit_centimes),
            Err(error) => error.to_string(),
        };
        let warning = crate::diagnostics::Diagnostic::warning(
            "ARMY_SUPPLY_QUOTE_REJECTED", "army.supply", "simulation.army_day",
            "本批补给报价无效，未扣款扣货；其余货源继续结算。",
            format!("day={} unit={unit}: {cause}", self.clock.current_day()),
        )
        .with_record(id)
        .with_field(good)
        .with_dependency(center)
        .with_expected("valid local quote, unit_centimes > 0");
        crate::diagnostics::record(warning);
        None
    }

    pub(super) fn army_delivery_delayed(&self, id: &str) -> bool {
        let ordnance = &self.armies.units[id].ordnance;
        ordnance.last_day == Some(self.clock.current_day())
            && !ordnance.last_delayed_milli.is_empty()
            && ordnance.ammunition_bp.min(ordnance.maintenance_bp).min(ordnance.equipment_bp) < 10_000
    }

    fn local_army_supply_sources(&self, id: &str, sites: &board::Sites) -> Vec<(String, String, bool)> {
        let army = &self.armies.units[id];
        let Some(district) = self.deployed_district(army) else { return Vec::new() };
        let network = self.transport.network();
        sites.procurement_sources(self, army).into_iter().filter(|(unit, center, _)| {
            // Check the actual stock node, not a nearby place alias which
            // happens to quote this warehouse.
            center.strip_prefix("market:center:")
                .or_else(|| network.area_node(unit))
                .is_some_and(|place| self.administrative_opening.station_district(network, place)
                    .or_else(|| self.administrative_opening.district_for_place(place, self.place_coordinates(place)))
                    == Some(district))
        }).collect()
    }

    #[cfg(test)]
    pub(super) fn procure_army_day(&mut self, id: &str, sites: &board::Sites) -> io::Result<()> {
        self.procure_army_day_with_freight(id,sites,None)
    }

    pub(in crate::formal_bootstrap) fn current_army_demand(&self, id: &str) -> BTreeMap<String,i64> {
        let a = &self.armies.units[id];
        let active = !a.ordnance.peacetime && self.armies.engaged(id)
            && self.active_opponent(&a.government).is_some();
        a.daily_military_demand(active)
    }

    pub(super) fn procure_army_day_with_freight(&mut self, id: &str, sites: &board::Sites,
        delivery:Option<fn(&mut Self,&str,&str,i64)->(i64,i64)>
    ) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.armies.units[id].ordnance.last_day == Some(day) { return Ok(()); }
        if self.armies.units[id].strength == 0 {
            let army = &self.armies.units[id];
            let rations = if army.condition.wounded > 0 {
                let sources = self.local_army_supply_sources(id, sites);
                let payer = self.ledger.treasury_account(&army.government)?;
                Some(self.issue_land_rations(id, &sources, &payer)?)
            } else { None };
            let issue = &mut self.armies.units.get_mut(id).unwrap().ordnance;
            issue.last_day = Some(day);
            issue.last_spending = rations.as_ref().map_or(0, RationIssue::spending);
            issue.rations = rations;
            issue.last_bought_milli.clear();
            issue.close_field_issue();
            return Ok(());
        }
        self.rearm_present_unit(id);
        let owner = self.armies.units[id].government.clone();
        let war = self.active_opponent(&owner).is_some() && !self.armies.units[id].ordnance.peacetime;
        let mut demand = self.current_army_demand(id);
        let consumables = demand.clone();
        demand.retain(|good,n| {
            *n = self.org_registry.allocation.target(id,good).limit(*n);
            *n > 0 && !self.org_registry.allocation.stopped(id,good)
        });
        let targets = self.armies.units[id].equipment_targets();
        let sources = self.local_army_supply_sources(id, sites);
        let rail = sources.iter().any(|(_,_,r)| *r);
        // Depot stock is issued only at its recorded service district or after
        // an addressed freight consignment actually arrives.
        for (good, required) in &targets {
            let current = self.armies.units[id].ordnance.equipment_milli.get(good).copied().unwrap_or(0);
            if self.org_registry.allocation.stopped(id,good) { continue; }
            let missing = (self.org_registry.allocation.target(id,good).limit(*required) - current).max(0);
            if missing > 0 {
                let n = demand.entry(good.clone()).or_default();
                *n = n.saturating_add(missing).min(MAX_AMOUNT);
            }
        }
        let payer = self.ledger.treasury_account(&owner)?;
        let opening_cash = self.ledger.default_account(&owner).unwrap().available;
        let mut allocated = BTreeMap::<String,i64>::new();
        let mut delayed = BTreeMap::<String,i64>::new();
        for (good, &n) in &demand {
            let Some(draw) = delivery else { break };
            let (delivered, outstanding) = draw(self, id, good, n);
            if !(0..=n).contains(&delivered) || outstanding<0 {
                return Err(invalid("invalid army freight delivery"));
            }
            if outstanding > 0 && delivered < n {
                self.resume_depot_freight(id, good, n - delivered)?;
            }
            if delivered > 0 { allocated.insert(good.clone(), delivered); }
            // Do not instantly replace an allocated shipment on a long or
            // interrupted route by purchasing the very same order again.
            let held = outstanding.min(n - delivered);
            if held > 0 { delayed.insert(good.clone(), held); }
        }
        if delivery.is_some() {
            for (good, &n) in &demand {
                let left = n - allocated.get(good).copied().unwrap_or(0)
                    - delayed.get(good).copied().unwrap_or(0);
                if left <= 0 { continue; }
                let local = self.local_issue(id,good,left);
                let (depot, dispatched) = self.supply_from_military_depot(id, good, left-local)?;
                let issued=local+depot;
                if issued > 0 { *allocated.entry(good.clone()).or_default() += issued; }
                if dispatched > 0 { *delayed.entry(good.clone()).or_default() += dispatched; }
            }
        }
        let mut bought = BTreeMap::<String,i64>::new();
        let mut spending = 0i64;
        let mut treasury_shortfall = false;
        let food = self.planned_land_rations(id)?;
        let mut asks = BTreeMap::<String,i64>::new();
        let mut priced = BTreeMap::<String,i64>::new();
        let mut offers = Vec::new();
        for (source, center, _) in sources.iter().cloned() {
            for (good, requested) in &demand {
                let left = *requested - priced.get(good).copied().unwrap_or(0)
                    - allocated.get(good).copied().unwrap_or(0)
                    - delayed.get(good).copied().unwrap_or(0);
                if left <= 0 { continue; }
                let Some(stock) = self.macro_economy.local_good(&center, good) else { continue };
                let available = (stock.inventory * 1000.).floor().clamp(0., MAX_AMOUNT as f64) as i64;
                if available == 0 { continue; }
                let Some(price) = self.army_supply_price(id, &source, &center, good) else { continue };
                // Invert the same ceiling invoice used by the seller. The displayed
                // price alone can overdraw a tight treasury by a centime.
                let ticks = stock.ask_ticks_at(price);
                let bill = (left.min(available) as u128 * ticks as u128)
                    .div_ceil(1000 * PRICE_SCALE as u128);
                *priced.entry(good.clone()).or_default() += left.min(available);
                let total = asks.entry(good.clone()).or_default();
                *total = total.saturating_add(quantity(bill)).min(MAX_AMOUNT);
                offers.push((source.clone(),center.clone(),good,left.min(available),price,ticks));
            }
        }
        let (food_invoice,food_gap)=self.price_land_rations(id,&sources,food.2-food.1);
        asks.insert("preserved_food".into(),food_invoice);
        let invoice = quantity(asks.values().map(|n|*n as u128).sum());
        let budget = if let Some((unit,_,_)) = sources.first().filter(|_|invoice>0) {
            self.field_purchase_cash(&owner,unit,invoice,&format!("ordnance:{id}:{day}"))?
        } else { 0 };
        let claims:Vec<_> = asks.iter().map(|(good,&bill)| {
            let gap=if good=="preserved_food" {food_gap}
            else {
                let left=(demand[good]-allocated.get(good).copied().unwrap_or(0)
                    -delayed.get(good).copied().unwrap_or(0)-priced.get(good).copied().unwrap_or(0)).max(0);
                let marginal=offers.iter().rev().find(|o|o.2==good).map_or(0,|o|o.5);
                bill.saturating_add(quantity((left as u128*marginal as u128).div_ceil(1000*PRICE_SCALE as u128))).min(MAX_AMOUNT)
            };
            crate::formal_bootstrap::allocation::Claim::new(good,gap).offered(bill)
        }).collect();
        let amounts = self.org_registry.allocation.split(id,budget,&claims);
        let mut grants = asks.into_keys().zip(amounts).collect::<BTreeMap<_,_>>();
        for (source,center,good,limit,price,ticks) in offers {
                let market = self.macro_economy.markets()[&source].id.clone();
                let cash = grants[good];
                let affordable = quantity(cash.max(0) as u128 * 1000 * PRICE_SCALE as u128 / ticks as u128);
                let n = limit.min(affordable);
                treasury_shortfall |= n < limit;
                if n <= 0 { continue; }
                let quote = self.macro_economy.retail_quote(&source, &center, good, n, price)?;
                let reference = format!("ordnance:{id}:{day}:{center}:{good}");
                self.ledger.ensure_market_seller(&market)?;
                let to = format!("account:market_receipts:{market}");
                let ledger = &mut self.ledger;
                let minute = self.clock.snapshot().total_minutes;
                let (paid, ()) = self.macro_economy.sell_existing_stock(&source, &market, quote, price, |amount|
                    ledger.transfer(&reference, &payer, &to, amount, minute, "purchase", id))?;
                spending += paid;
                *grants.get_mut(good).unwrap() -= paid;
                *bought.entry(good.clone()).or_default() += n;
        }
        let rations = self.settle_land_rations(id,&sources,&payer,food,Some(grants["preserved_food"]))?;
        spending += rations.spending();
        let army = self.armies.units.get_mut(id).unwrap();
        army.ordnance.rations = Some(rations);
        let issued = |good:&str| bought.get(good).copied().unwrap_or(0)
            + allocated.get(good).copied().unwrap_or(0);
        for (good,required) in &demand {
            self.org_registry.allocation.observe(id,good,day,*required,issued(good),"千分单位");
        }
        let mut ammo = 10_000u16;
        let mut maintenance = 10_000u16;
        army.ordnance.field_stores_milli.clear();
        for (good, n) in &consumables {
            // Steel is both a daily issue and durable equipment. Use the
            // authorized daily share, keeping full demand for readiness.
            let daily = self.org_registry.allocation.target(id,good).limit(*n);
            let got = issued(good).min(daily);
            if got > 0 && good != "maize" {
                army.ordnance.field_stores_milli.insert(good.clone(), got);
            }
            let ratio = (i128::from(got) * 10_000 / i128::from(*n)) as u16;
            if good == "ammunition" { ammo = ratio; } else { maintenance = maintenance.min(ratio); }
        }
        for good in EQUIPMENT {
            let received = issued(good)
                .saturating_sub(army.ordnance.field_stores_milli.get(good).copied().unwrap_or(0));
            *army.ordnance.equipment_milli.entry(good.into()).or_default() += received;
        }
        army.ordnance.equipment_bp = army.equipment_coverage();
        army.ordnance.ammunition_bp = ammo;
        army.ordnance.maintenance_bp = maintenance;
        army.ordnance.last_day = Some(day);
        army.ordnance.rail_supported = rail;
        army.ordnance.last_demand_milli = demand;
        army.ordnance.last_bought_milli = bought;
        army.ordnance.last_allocated_milli = allocated;
        army.ordnance.last_delayed_milli = delayed;
        army.ordnance.last_spending = spending;
        army.ordnance.mobilized = war && army.ordnance.equipment_bp == 10_000;
        let shortage = 10_000 - ammo.min(maintenance).min(army.ordnance.equipment_bp);
        army.morale = army.morale.min(30 + (u32::from(10_000 - shortage) * 7 / 1000) as u8);
        let country = self.armies.war.countries.entry(owner).or_default();
        country.daily_spending = country.daily_spending.saturating_add(spending).min(MAX_AMOUNT);
        country.fiscal_pressure |= treasury_shortfall
            || spending > 0 && i128::from(spending) * 10 >= i128::from(opening_cash);
        Ok(())
    }
}
