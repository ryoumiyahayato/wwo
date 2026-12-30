//! Only registered commodity IDs; quantities are milli catalogue units and cash
//! is transferred from the existing treasury to the existing market ledger.
use super::*;
use crate::formal_ledger::MAX_AMOUNT;

pub const MILITARY_GOODS: [&str; 10] = ["small_arms", "ammunition", "coal", "coke", "pig_iron", "steel", "crude_petroleum", "machinery", "maize", "preserved_food"];
pub(super) const EQUIPMENT: [&str; 3] = ["small_arms", "steel", "machinery"];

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
        if self.administration().get(district)?.controlling_government_org_id.as_deref() != Some(owner)
            || self.supply_controller(district) != Some(owner) { return None; }
        self.connected_military_station(district, point)
    }

    pub(super) fn reinforcement_station(&self, owner: &str, district: AdminId, point: [f64; 2]) -> Option<&str> {
        if !self.admits_reinforcements(owner, district) { return None; }
        self.connected_military_station(district, point)
    }

    fn connected_military_station(&self, district: AdminId, point: [f64; 2]) -> Option<&str> {
        use crate::transport::{NodeCoverage, NodeKind};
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

    /// A physically separate recruiting district is required; an AI order must
    /// use the same paid passenger transit as the explicit command.
    pub(in crate::formal_bootstrap) fn paid_replacement_need(&self, id: &str) -> Option<u64> {
        let a = self.armies.units.get(id)?;
        if !self.home_commands_army(a) || !self.district_owes_military_service(a.district, &a.government) {
            return None;
        }
        let receiving = self.deployed_district(a)?;
        let origin = self.transport.network().routing_node(&a.recruiting_place)?;
        let terminal = self.reinforcement_station(&a.government, receiving, a.point)?;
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

    pub(super) fn local_army_supply_sources(&self, id: &str, sites: &board::Sites) -> Vec<(String, String, bool)> {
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

    #[cfg(test)]
    pub(super) fn procure_army_day_with_freight(&mut self,id:&str,sites:&board::Sites,
        delivery:Option<fn(&mut Self,&str,&str,i64)->(i64,i64)>)->io::Result<()> {
        self.procure_army_group(&[id.to_owned()],sites,delivery)
    }
}
