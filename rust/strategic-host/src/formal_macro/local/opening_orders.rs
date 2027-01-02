//! Carried retail requisitions for the first shift of a new world.
//! A bid encumbers the buyer's purse. It is neither a sale nor producer income.
use super::*;
use crate::formal_household::demand::{self, Account, Good, Tier};

/// The paid reservation of an opening quote, not a sale, meal, or lamp burn.
/// This is needed only until the first completed formal day. Exact class lots
/// and quote ticks allow restoration to verify every original wallet hold.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OpeningRetailBid {
    pub(super) price_ticks: u64,
    pub(super) by_class_milli: [u64; 5],
}

impl LocalMarket {
    pub(super) fn opening_retail_bid_amounts(&self, opening: bool) -> io::Result<[i64; 5]> {
        let mut holds = [0i64; 5];
        if !opening {
            if !self.opening_retail_bids.is_empty() {
                return Err(invalid("opening retail receipt survived the committed day"));
            }
            return Ok(holds);
        }
        // There has been no completed resident checkout in this phase. A
        // carried bid must not impersonate a receipt of consumed goods.
        if self.class_checkout.is_some() || self.funded_household.len() != self.opening_retail_bids.len() {
            return Err(invalid("invalid unclosed opening retail orders"));
        }
        for (good, bid) in &self.opening_retail_bids {
            if essential(good) || !self.goods.contains_key(good)
                || !(PRICE_SCALE as u64..=(i64::from(i32::MAX) * PRICE_SCALE) as u64).contains(&bid.price_ticks) {
                return Err(invalid("invalid opening retail bid terms"));
            }
            let total = bid.by_class_milli.iter().try_fold(0u64, |sum, q| sum.checked_add(*q))
                .filter(|q| (1..=MAX_AMOUNT as u64).contains(q))
                .ok_or_else(|| invalid("invalid opening retail bid quantity"))?;
            if self.funded_household.get(good) != Some(&[0., total as f64 / 1000.]) {
                return Err(invalid("opening retail pending quantity differs from its quote"));
            }
            for (held, quantity) in holds.iter_mut().zip(bid.by_class_milli) {
                let cost = i64::try_from(demand::precise_expense(quantity, bid.price_ticks))
                    .map_err(|_| invalid("opening retail bid exceeds cash limit"))?;
                *held = held.checked_add(cost).filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("opening retail purse exceeds cash limit"))?;
            }
        }
        Ok(holds)
    }
}

impl MacroEconomy {
    pub(super) fn opening_retail_phase(&self, minute: i64) -> bool {
        self.last_settlement_hour() == 0 && (0..crate::formal_clock::MINUTES_PER_DAY).contains(&minute)
    }

    pub(super) fn validate_opening_retail_state_in(&self, local: &BTreeMap<String, LocalMarket>,
        ledger: &Ledger, minute: i64) -> io::Result<()> {
        let mut expected = BTreeMap::new();
        let opening = self.opening_retail_phase(minute);
        for (id, node) in local {
            for (class, amount) in node.opening_retail_bid_amounts(opening)?.into_iter().enumerate()
                .filter(|(_, amount)| *amount > 0) {
                let account = ledger.opening_class_account(id, class)?;
                if expected.insert(account, amount).is_some() {
                    return Err(invalid("duplicate opening retail wallet"));
                }
            }
        }
        ledger.validate_opening_retail_bids(&expected)
    }

    pub(crate) fn validate_opening_retail_state(&self, ledger: &Ledger, minute: i64) -> io::Result<()> {
        self.validate_opening_retail_state_in(&self.local, ledger, minute)
    }

    /// Clear only on the same infallible boundary as the first formal day
    /// marker. A failed day keeps the evidence and cannot be saved/replayed.
    pub(crate) fn commit_opening_retail_bids(&mut self, day: i64) {
        if day == 1 {
            for node in self.local.values_mut() { node.opening_retail_bids.clear(); }
        }
    }
}

impl MacroEconomy {
    pub(crate) fn open_carried_retail_orders(
        &mut self, people: &BTreeMap<String, LocalInputs>, ledger: &mut Ledger, residential_power: u64,
    ) -> io::Result<()> {
        let goods = &self.inputs.commodities;
        for (center, node) in &mut self.local {
            if !node.opening_retail_bids.is_empty() || !node.funded_household.is_empty() {
                return Err(invalid("opening retail bids have already been generated"));
            }
            let pop = &people[center];
            if pop.people <= 0. { continue; }
            let wallets = ledger.household_wallets(center, 0)?;
            let classes = node.class_accounts.ok_or_else(|| invalid("missing opening household purses"))?;
            let mut budgets = std::array::from_fn(|c| Account {
                cash: wallets[c].available.saturating_sub(pop.reserved_household_cash[c].ceil() as i64).max(0) as u64,
                income: wallets[c].income.max(0) as u64,
                spending: 0,
            });
            let quotes: Vec<_> = goods.iter().map(|g| Good {
                tier: if g.category == "local_service" { Tier::Ordinary }
                    else { demand::tier(&g.commodity_id).unwrap_or(Tier::Affluent) },
                staple: staple(&g.commodity_id),
                price: node.goods[&g.commodity_id].ask_ticks() as u64,
                reference_price: (g.base_price_centimes.max(1) * PRICE_SCALE) as u64,
            }).collect();

            // Ask for a *budget allocation*, without requiring the ordered goods
            // to exist beforehand. This scratch limit is quote capacity, not a
            // shelf; nothing here posts purchases or changes physical inventory.
            let mut offer_room = vec![MAX_AMOUNT as u64; goods.len()];
            let homes = if center == "market:center:place:paris" { residential_power } else { 0 };
            let mut power = self.inputs.separate_power_circuits.then(||
                demand::ServiceBudget::power(self.inputs.indexes["electricity_service"], homes, pop.people));
            let (offers, _) = demand::settle_precise(&quotes, &mut offer_room, &mut budgets, power.as_mut(), |i, c, factor| {
                let id = &goods[i].commodity_id;
                // V11 negotiates on shift, after coal arrivals. Never hold
                // the old spot offer in the opening basket as well.
                if self.inputs.metered_power && id == "electricity_service" { return 0; }
                let need = pop.basket.get(id.as_str()).copied().unwrap_or_default() * pop.classes[c];
                // Food already owned by the family is not a wholesale order.
                let need = (need - node.seasonal.holding(id, c)).max(0.);
                carryover::order(&mut 0, need, classes[c].living.scale(quotes[i].tier, factor))
            });

            let mut holds = [0i64; 5];
            let mut bids = Vec::new();
            for (i, g) in goods.iter().enumerate() {
                let id = &g.commodity_id;
                if essential(id) || offers.bought[i] == 0 { continue; }
                let milli = if homes > 0 && id == "electricity_service" {
                    // Instant residential service has no warehouse. Deduct only
                    // the household order on this circuit, never industrial bids.
                    let [paid, open] = node.funded_household_orders(id);
                    offers.bought[i].saturating_sub(((paid + open) * 1000.).round() as u64)
                } else {
                    if g.target_stock_days <= 0. { continue; }
                    let desired = offers.bought[i] as f64 / 1000.;
                    let on_shelf = node.bulk_inventory(id);
                    let uncovered = (desired * g.target_stock_days.max(1.) - on_shelf).clamp(0., desired);
                    let already_ordered = node.funded_daily_orders(id)
                        + node.paid_orders.get(id).map_or(0., |o| o[0])
                        + node.export_bids.get(id).copied().unwrap_or_default();
                    ((uncovered - already_ordered).max(0.) * 1000.).floor() as u64
                };
                let allocated = demand::allocate_stock(milli.min(offers.bought[i]), offers.by_class[i]);
                let total = allocated.iter().sum::<u64>();
                if total == 0 { continue; }
                for (hold, quantity) in holds.iter_mut().zip(allocated) {
                    let cost = i64::try_from(demand::precise_expense(quantity, quotes[i].price))
                        .map_err(|_| invalid("opening retail bid exceeds cash limit"))?;
                    *hold = hold.checked_add(cost).filter(|&n| n <= MAX_AMOUNT)
                        .ok_or_else(|| invalid("opening retail purse exceeds cash limit"))?;
                }
                bids.push((id, total, OpeningRetailBid {
                    price_ticks: quotes[i].price, by_class_milli: allocated,
                }));
            }
            for (c, amount) in holds.into_iter().enumerate().filter(|(_, n)| *n > 0) {
                let account = ledger.opening_class_account(center, c)?;
                ledger.reserve(&format!("opening-retail-bid:{account}"), &account, amount)?;
            }
            for (id, milli, bid) in bids {
                node.funded_household.insert(id.clone(), [0., milli as f64 / 1000.]);
                node.opening_retail_bids.insert(id.clone(), bid);
            }
        }
        Ok(())
    }
}
