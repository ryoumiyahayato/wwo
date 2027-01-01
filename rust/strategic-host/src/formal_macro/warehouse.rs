//! Daily custody of local shelves and earmarked relief. The national book
//! mirrors shelves only. Neither consignments nor installed equipment are here.
use super::*;

/// Development rates, in basis points per day. Keep the freight catalogue
/// independent. Specie is outside the 67-item trade catalogue.
pub fn base_loss_bp(id: &str) -> Option<u16> {
    Some(match id {
        "gold"
        | "silver"
        | "salt"
        | "coal"
        | "coke"
        | "iron_ore"
        | "copper_ore"
        | "pig_iron"
        | "steel"
        | "copper"
        | "phosphate_guano"
        | "nitrates"
        | "limestone"
        | "sulfur"
        | "electricity_service"
        | "freight_service" => 0,
        "wheat" | "rice" | "maize" | "rye" | "oilseeds" => 5,
        "pulses" | "flour" | "fine_wine_spirits" => 12,
        "potatoes" => 80,
        "milk" => 1200,
        "fish" => 550,
        "meat" => 650,
        "bread" => 850,
        "butter" => 120,
        "preserved_food" => 20,
        "livestock" | "paper_pulp" => 25,
        "sugar" | "tea" | "tobacco" | "raw_cotton" | "wool" | "jute" | "candles_matches"
        | "perfume_cosmetics" | "cigars" => 8,
        "coffee" | "cocoa" | "paper" | "timber" => 10,
        "vegetable_oil" => 18,
        "raw_silk" => 12,
        "hides" | "industrial_chemicals" => 15,
        "natural_rubber" | "cotton_cloth" | "wool_cloth" | "clothing" | "soap"
        | "fine_clothing" | "silk_goods" | "kerosene" => 5,
        "leather_goods" | "cement" => 4,
        "lumber" => 6,
        "crude_petroleum" | "glass" | "railway_equipment" | "small_arms" => 1,
        "machinery" | "ammunition" | "porcelain_fine_glass" => 2,
        "jewelry_watches" => 3,
        _ => return None,
    })
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageDay {
    pub occupied_slots: f64,
    pub outdoor_slots: f64,
    pub fee_centimes: i64,
    pub paid_centimes: i64,
    /// Loss in catalogue units, including any earmarked relief of the same good.
    pub lost_units: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Warehouse {
    #[serde(default)]
    pub(super) cold: super::cold_chain::Plant,
    pub capacity_slots: f64,
    protection: f64,
    site_penalty: f64,
    slots_per_tonne: f64,
    pub unpaid_centimes: i64,
    pub last_day: StorageDay,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_close_minute: Option<i64>,
}

pub(super) fn fee_hold(center: &str) -> String {
    format!("warehouse-operating-cash:{center}")
}

impl Warehouse {
    pub(super) fn transfer_tonnes(&self)->f64 {
        // One full indoor turn per ten operating days, bounded separately by labor.
        self.capacity_slots/(10.*self.slots_per_tonne)
    }
    pub(super) fn open(residents: u64, industry: u64) -> Self {
        // Scenario estimates. Capacity is fixed at opening, independent of
        // subsequent deliveries, population loss or the current inventory.
        let protection = (industry as f64 / 100.).clamp(0., 1.);
        Self {
            cold: Default::default(),
            capacity_slots: 25. + residents as f64 * (0.04 + 0.06 * protection),
            protection,
            site_penalty: 0.,
            slots_per_tonne: 1.,
            unpaid_centimes: 0,
            last_day: StorageDay::default(),
            last_close_minute: None,
        }
    }

    pub(crate) fn set_site(&mut self, latitude: Option<f64>) {
        // A latitude proxy for heat and freeze exposure, not measured weather.
        self.site_penalty = latitude.map_or(0., |lat| {
            let lat = lat.abs().min(90.);
            (1. - lat / 40.).max(0.) + ((lat - 55.) / 35.).max(0.)
        });
    }

    pub(crate) fn set_shares(&mut self, classes: [f64; 5]) {
        // Smallholders and proprietors proxy dispersed farm and shop stock.
        // Reweight their shares of existing slots once, never create lots.
        let farms = classes[1].clamp(0., 1.);
        let shops = classes[3].clamp(0., 1. - farms);
        self.slots_per_tonne = 1. - 0.5 * farms - 0.25 * shops;
    }

    pub(crate) fn loss_rate(&self, bp: u16, outdoor_share: f64) -> f64 {
        let penalty = self.site_penalty.max(0.);
        let indoor = 1. + penalty * (1. - self.protection.clamp(0., 1.));
        let outdoor = 2. + 3. * penalty;
        let factor = indoor + (outdoor - indoor) * outdoor_share.clamp(0., 1.);
        (f64::from(bp) / 10_000. * factor).clamp(0., 1.)
    }

    pub(super) fn validate(&self, goods: &BTreeMap<String, CommodityState>) -> io::Result<()> {
        let day = &self.last_day;
        if !self.cold.valid() || !self.capacity_slots.is_finite()
            || self.capacity_slots < 0.
            || !(0. ..=1.).contains(&self.protection)
            || !(0. ..=1.).contains(&self.site_penalty)
            || !(0.5..=1.).contains(&self.slots_per_tonne)
            || !day.occupied_slots.is_finite()
            || day.occupied_slots < 0.
            || day.outdoor_slots != (day.occupied_slots - self.capacity_slots).max(0.)
            || self.last_close_minute.is_some_and(|at| at < 0 || at % MINUTES_PER_DAY != 0)
            || [self.unpaid_centimes, day.fee_centimes, day.paid_centimes]
                .iter()
                .any(|v| !(0..=MAX_AMOUNT).contains(v))
            || day.lost_units.iter().any(|(id, n)| {
                !goods.contains_key(id)
                    || base_loss_bp(id).unwrap_or(0) == 0
                    || !n.is_finite()
                    || *n <= 0.
            })
        {
            return Err(invalid("invalid warehouse state"));
        }
        Ok(())
    }
}

fn occupancy(node: &LocalMarket, catalog: &MarketInputs, store: &Warehouse) -> f64 {
    catalog
        .commodities
        .iter()
        .map(|g| {
            let id = &g.commodity_id;
            let units = node.bulk_inventory(id) + node.seasonal.private(id) + node.relief_food.get(id).copied().unwrap_or(0.)
                + node.assam.as_ref().map_or(0., |book| book.stock(id))
                + node.balakhany.as_ref().map_or(0., |book| book.stock(id))
                + node.grozny_pipe.as_ref().map_or(0., |book| book.stock(id))
                + node.campina_pipe.as_ref().map_or(0., |book| book.stock(id))
                + node.yuzovka.as_ref().map_or(0., |lot| lot.stock(id))
                + node.yuzovka_coke.as_ref().map_or(0., |yard| yard.stock(id))
                + node.aden.as_ref().filter(|_| id == "coal").map_or(0., |yard| yard.stock())
                + node.susu.as_ref().map_or(0., |port| port.stock(id));
            FreightMass(g.unit_mass_kg).tonnes(units)
        })
        .sum::<f64>()
        * store.slots_per_tonne
}

impl MacroEconomy {
    pub fn warehouse(&self, center: &str) -> Option<&Warehouse> {
        self.local.get(center)?.warehouse.as_ref()
    }

    /// Recalculate from physical balances so intraday trades are visible too.
    pub fn occupied_slots(&self, center: &str) -> Option<f64> {
        let node = self.local.get(center)?;
        Some(occupancy(node, &self.inputs, node.warehouse.as_ref()?))
    }

    pub(super) fn free_indoor_tonnes(&self, center: &str) -> Option<f64> {
        let store = self.warehouse(center)?;
        Some(((store.capacity_slots - self.occupied_slots(center)?) / store.slots_per_tonne).max(0.))
    }

    pub(super) fn settle_warehouses(&mut self, minute: i64, ledger: &mut Ledger) -> io::Result<()> {
        self.refrigerate(ledger,minute)?;
        let mut changed = false;
        for (id, node) in &mut self.local {
            if node.warehouse.as_ref().unwrap().last_close_minute.is_some_and(|at| minute <= at) {
                continue;
            }
            let occupied = occupancy(node, &self.inputs, node.warehouse.as_ref().unwrap());
            let perishable = ["milk","meat","fish","butter","potatoes"].into_iter().filter_map(|g|{
                Some(FreightMass(self.inputs.commodities[*self.inputs.indexes.get(g)?].unit_mass_kg).tonnes(node.goods.get(g)?.inventory))
            }).sum::<f64>();
            let store = node.warehouse.as_mut().unwrap();
            let cold_share=if store.cold.running_until>minute && perishable>0. {
                (f64::from(super::cold_chain::HOLD_TONNES)/perishable).min(1.)
            } else {0.};
            let outside = (occupied - store.capacity_slots).max(0.);
            // One centime per started hundred outdoor slot-days per node.
            let fee = (outside / 100.).ceil() as i64;
            let due = store
                .unpaid_centimes
                .checked_add(fee)
                .filter(|&v| v <= MAX_AMOUNT)
                .ok_or_else(|| invalid("warehouse fees exceed accounting range"))?;
            let market = self.markets.get_mut(&node.unit).unwrap();
            let claims = Self::producer_receipts_due(&self.producer_receipts, &node.unit);
            let mut paid = due.min(market.available_cash(ledger, claims)).max(0);
            if paid != 0 {
                ledger.ensure_transport_account()?;
                paid = paid.min(ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0));
                if paid != 0 {
                    // Paid outdoor custody is income for this warehouse, not
                    // refundable freight, a credit line, or another site's earnings.
                    let receipt = format!("warehouse:{minute}:{id}");
                    let payer = Ledger::market_account_id(&market.id);
                    let hold = fee_hold(id);
                    ledger.collect_transport_operating_cash(&receipt, &payer, &hold, paid, minute, id)?;
                }
            }
            store.unpaid_centimes = due - paid;
            let day = &mut store.last_day;
            day.occupied_slots = occupied;
            day.outdoor_slots = outside;
            day.fee_centimes = fee;
            day.paid_centimes = paid;
            day.lost_units=node.short_legs.apply_storage_loss();

            // Pro rata exposure prevents catalogue order deciding who gets shelter.
            let share = if occupied > 0. {
                outside / occupied
            } else {
                0.
            };
            for (good, row) in &mut node.goods {
                let bp = base_loss_bp(good).ok_or_else(|| invalid("unknown warehouse good"))?;
                let rate = store.loss_rate(bp, share);
                if rate == 0. {
                    continue;
                }
                let shelf_rate=super::cold_chain::limits(good).map_or(rate,|(ambient,chilled)|
                    rate*(1.-cold_share*(1.-ambient as f64/chilled as f64)));
                let shelf_loss = row.inventory * shelf_rate;
                #[cfg(test)]
                l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, shelf_loss, row.inventory);
                row.inventory -= shelf_loss;
                let total = market.commodities.get_mut(good).unwrap();
                total.inventory = (total.inventory - shelf_loss).max(0.);
                let mut lost = shelf_loss;
                if let Some(lot) = node.yuzovka.as_mut().filter(|_| good == "coal") {
                    #[cfg(test)]
                    let before = lot.stock(good);
                    let loss = lot.storage_loss(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(yard) = node.aden.as_mut().filter(|_| good == "coal") {
                    #[cfg(test)]
                    let before = yard.stock();
                    let loss = yard.lose(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(pipe) = node.grozny_pipe.as_mut().or(node.campina_pipe.as_mut()).filter(|_| good == "crude_petroleum") {
                    #[cfg(test)]
                    let before = pipe.stock(good);
                    let loss = pipe.storage_loss(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(pipe) = node.balakhany.as_mut().filter(|_| good == "crude_petroleum") {
                    #[cfg(test)]
                    let before = pipe.stock(good);
                    let loss = pipe.storage_loss(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(book) = node.assam.as_mut().filter(|_| good == "crude_petroleum") {
                    #[cfg(test)]
                    let before = book.stock(good);
                    let loss = book.storage_loss(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(lot) = node.shanghai_oil.as_mut().filter(|_| good == "kerosene") {
                    #[cfg(test)]
                    let before = lot.kg() / 1000.;
                    let loss = lot.storage_loss(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(port) = node.susu.as_mut().filter(|_| good == "kerosene") {
                    #[cfg(test)]
                    let before = port.pending() + port.stock(good);
                    let loss = port.storage_loss(rate);
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, before);
                    lost += loss;
                }
                if let Some(relief) = node.relief_food.get_mut(good) {
                    let loss = *relief * rate;
                    #[cfg(test)]
                    l1_split_ledger::mutation(Some(id), good, l1_split_ledger::Kind::Loss, loss, *relief);
                    *relief -= loss;
                    lost += loss;
                }
                if let Some(saved) = node.seasonal.granary.get_mut(good) { *saved -= *saved * rate; }
                let dryer = node.seasonal.pantry_loss(good,minute / MINUTES_PER_DAY,rate);
                if let Some(pantry) = node.seasonal.pantry.get_mut(good) {
                    for (class,held) in pantry.iter_mut().enumerate() {
                        let saved = dryer.filter(|(c,_)| *c == class).map_or(0.,|(_,q)|q);
                        let loss = (*held * rate - saved).max(0.);
                        #[cfg(test)]
                        l1_split_ledger::mutation(Some(id),good,l1_split_ledger::Kind::Loss,loss,*held);
                        *held -= loss;
                        lost += loss;
                    }
                }
                if lost > 0. {
                    *store.last_day.lost_units.entry(good.clone()).or_default()+=lost;
                }
            }
            store.last_close_minute = Some(minute);
            changed = true;
        }
        if changed { self.stock_revision += 1; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const UNIT: &str = "german_empire";

    fn fixture() -> (MacroEconomy, Ledger) {
        let country = CountryInputs {
            income: 2200,
            confidence: 10_000,
            agriculture: 100,
            industry: 100,
            minerals: [70; 5],
        };
        let inputs = MarketInputs::load(BTreeMap::from([(UNIT.into(), country)])).unwrap();
        let mut economy =
            MacroEconomy::initialize(Arc::new(inputs), &BTreeMap::from([(UNIT.into(), 1000)]));
        economy.open_local(std::iter::once(("node", UNIT, 1000)));
        for row in economy.local.get_mut("node").unwrap().goods.values_mut() {
            row.inventory = 0.;
        }
        for row in economy
            .markets
            .get_mut(UNIT)
            .unwrap()
            .commodities
            .values_mut()
        {
            row.inventory = 0.;
        }
        let mut ledger = Ledger::initialize_people([("person:buyer", 10)]).unwrap();
        ledger.open_firm("firm:buyer", "account:buyer", 0).unwrap();
        (economy, ledger)
    }

    #[test]
    fn complete_catalogue_and_stable_specie_even_outdoors() {
        let (economy, _) = fixture();
        assert_eq!(economy.inputs.commodities.len(), 67);
        for g in &economy.inputs.commodities {
            assert!(
                base_loss_bp(&g.commodity_id).is_some(),
                "{}",
                g.commodity_id
            );
        }
        let mut store = Warehouse::open(0, 0);
        store.set_site(Some(0.));
        for id in ["gold", "silver", "coal", "iron_ore", "copper_ore"] {
            assert_eq!(store.loss_rate(base_loss_bp(id).unwrap(), 1.), 0.);
        }
        for id in ["wheat", "milk", "meat", "machinery", "jewelry_watches"] {
            assert!(base_loss_bp(id).unwrap() > 0);
        }
    }

    #[test]
    fn protection_only_removes_penalty_and_rejects_negative_loss() {
        let mut store = Warehouse::open(0, 0);
        store.set_site(Some(0.));
        let poor = store.loss_rate(100, 0.);
        let outdoor = store.loss_rate(100, 1.);
        store.protection = 1.;
        assert!(poor > store.loss_rate(100, 0.));
        assert_eq!(store.loss_rate(100, 0.), 0.01);
        assert_eq!(store.loss_rate(100, 1.), outdoor);
        store.protection = 100.;
        store.site_penalty = -10.;
        assert_eq!(store.loss_rate(100, -1.), 0.01);
        assert_eq!(store.loss_rate(0, 1.), 0.);
        assert!(store.validate(&BTreeMap::new()).is_err());
        assert_eq!(store.loss_rate(u16::MAX, 1.), 1.);
    }

    #[test]
    fn soft_capacity_charges_only_excess_and_preserves_ownership() {
        let (mut economy, mut ledger) = fixture();
        economy.set_test_local_inventory("node", "coal", 100.);
        economy.set_test_local_inventory("node", "milk", 80.);
        let node = economy.local.get_mut("node").unwrap();
        node.relief_food.insert("milk".into(), 20.);
        node.warehouse.as_mut().unwrap().capacity_slots = 100.;
        economy.settle_warehouses(1440, &mut ledger).unwrap();
        let store = economy.warehouse("node").unwrap();
        assert_eq!(
            (store.last_day.occupied_slots, store.last_day.outdoor_slots),
            (200., 100.)
        );
        // Half indoors at 12%, half outside at 24%. No capacity write-off.
        assert_eq!(store.last_day.lost_units["milk"], 18.);
        assert_eq!(store.last_day.lost_units.len(), 1);
        assert_eq!(economy.local["node"].goods["coal"].inventory, 100.);
        assert_eq!(economy.local["node"].goods["milk"].inventory, 65.6);
        assert_eq!(economy.markets[UNIT].commodities["milk"].inventory, 65.6);
        assert_eq!(economy.local["node"].relief_food["milk"], 16.4);
        assert_eq!(store.unpaid_centimes, 1);
        let market = &economy.markets[UNIT].id;
        ledger
            .buy_from_market("person:buyer", market, "lot", 10, 1440)
            .unwrap();
        economy.settle_warehouses(2880, &mut ledger).unwrap();
        let store = economy.warehouse("node").unwrap();
        assert_eq!(
            (store.last_day.paid_centimes, store.unpaid_centimes),
            (2, 0)
        );
        assert_eq!(ledger.cash_conservation(), (10, 10));
        assert_eq!(ledger.market_cash(&economy.markets[UNIT].id), 8);
    }

    #[test]
    fn dispersed_slots_and_service_exclusion_follow_live_inventory() {
        let (mut economy, mut ledger) = fixture();
        economy.set_test_local_inventory("node", "machinery", 8.);
        economy.set_test_local_inventory("node", "electricity_service", 999.);
        let store = economy
            .local
            .get_mut("node")
            .unwrap()
            .warehouse
            .as_mut()
            .unwrap();
        store.set_shares([0., 0.5, 0., 0.5, 0.]);
        assert_eq!(economy.occupied_slots("node"), Some(17.5));
        economy.settle_warehouses(1440, &mut ledger).unwrap();
        let day = &economy.warehouse("node").unwrap().last_day;
        assert_eq!((day.fee_centimes, day.outdoor_slots), (0, 0.));
        assert!(economy.occupied_slots("node").unwrap() < 17.5);
    }
}
