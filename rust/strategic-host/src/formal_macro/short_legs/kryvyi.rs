//! Lower bounds on ore from the Kryvyi Rih district, never a grade or a
//! second stock balance. Unknown lots cannot acquire the mark on blending.
use super::*;

const ORE: &str = "iron_ore";
const PIT: usize = 735;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_macro) struct Cart {
    kg: u64,
    loaded_kg: u64,
    due: i64,
    minute: i64,
    account: String,
    // One service payment covers all loads dispatched from this hub.
    total: i64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Origin {
    pit_kg: u64,
    #[serde(skip)]
    pending_kg: u64,
    carts: BTreeMap<i64, Cart>,
    // No evidence of intervening draws is assumed across clearing days.
    #[serde(skip)]
    unloaded: Option<Cart>,
}

pub(super) fn empty(mark: &Option<Box<Origin>>) -> bool {
    mark.as_ref().is_none_or(|o| o.pit_kg == 0 && o.carts.is_empty())
}

fn floor_kg(tonnes: f64) -> u64 {
    let n = (tonnes * 1000.).floor() as u64;
    if n as f64 / 1000. > tonnes { n.saturating_sub(1) } else { n }
}

fn less(known: u64, tonnes: f64) -> u64 {
    if !tonnes.is_finite() || tonnes < 0. { return 0; }
    let kg = (tonnes * 1000.).ceil() as u64;
    known.saturating_sub(kg)
}

// Either side of a split could contain all of the unknown ore. Drop the
// ambiguous share on both sides, including fractions of a kilogram.
fn split(known: &mut u64, left: f64, taken: f64) -> u64 {
    let moved = less(*known, left).min(floor_kg(taken));
    *known = less(*known, taken).min(floor_kg(left));
    moved
}

impl Book {
    pub(in crate::formal_macro) fn record_extraction(&mut self, id: AdminId, tonnes: f64) {
        if id.index() != PIT || self.last_day.is_none() || !tonnes.is_finite() { return; }
        let kg = floor_kg(tonnes);
        if kg == 0 { return; }
        let mark = self.kryvyi.get_or_insert_with(Default::default);
        mark.pending_kg = mark.pending_kg.saturating_add(kg);
    }

    pub(in crate::formal_macro) fn confirm_extraction(&mut self, id: AdminId, mined: u64) {
        if id.index() != PIT { return; }
        let Some(mark) = &mut self.kryvyi else { return };
        let recorded = std::mem::take(&mut mark.pending_kg).min(mined);
        if recorded > 0 {
            mark.pit_kg = mark.pit_kg.saturating_add(recorded)
                .min(floor_kg(self.origin[&id][ORE].units));
        }
    }

    pub(in crate::formal_macro) fn ore_draw(&mut self, tonnes: f64) {
        if let Some(cart) = self.kryvyi.as_mut().and_then(|mark| mark.unloaded.as_mut()) {
            cart.kg = less(cart.kg, tonnes);
        }
    }

    pub(in crate::formal_macro) fn ore_issue(&mut self, day: i64, stock: f64, tonnes: f64) -> Option<Cart> {
        if self.last_day != Some(day) { return None; }
        let cart = self.kryvyi.as_mut()?.unloaded.as_mut()?;
        let kg = split(&mut cart.kg, (stock - tonnes).max(0.), tonnes);
        (kg > 0).then(|| Cart { kg, ..cart.clone() })
    }

    pub(super) fn valid_ore(&self, catalog: &MarketInputs, ledger: &Ledger,
        market: &str, center: &str, now: i64) -> bool {
        let Some(mark) = &self.kryvyi else { return true };
        let Some(day) = self.last_day else { return false };
        let pit = AdminId::from_pixel(PIT as u16).unwrap();
        let waiting = self.origin.get(&pit).and_then(|goods| goods.get(ORE)).map_or(0., |s| s.units);
        if !catalog.industry_ore_origin || !self.traced || day > now / MINUTES_PER_DAY
            || mark.pit_kg > floor_kg(waiting) { return false; }
        let payer = Ledger::market_account_id(market);
        let mut minutes = std::collections::BTreeSet::new();
        mark.carts.iter().all(|(&due, cart)| {
            let tonnes = self.arrivals.get(&due).and_then(|v| v.get(ORE)).copied().unwrap_or_default();
            cart.due == due && cart.kg > 0 && cart.kg <= cart.loaded_kg
                && cart.kg <= floor_kg(tonnes) && (0..=now).contains(&cart.minute)
                && cart.minute / MINUTES_PER_DAY <= day && due > cart.minute / MINUTES_PER_DAY
                && minutes.insert(cart.minute) && (1..=self.paid_centimes).contains(&cart.total)
                && (cart.account == TRANSPORT_ACCOUNT || ledger.is_carrier_account(&cart.account))
                && (Bill { account: cart.account.clone(), total: cart.total, closed: 0 })
                    .verified(ledger, &payer, center, cart.minute)
        })
    }
}

impl Origin {
    pub(super) fn begin(&mut self) { self.unloaded = None; self.pending_kg = 0; }

    pub(super) fn pit_draw(&mut self, id: AdminId, left: f64, taken: f64) -> u64 {
        if id.index() != PIT { return 0; }
        split(&mut self.pit_kg, left, taken)
    }

    pub(super) fn paid(&mut self, due: i64, kg: u64, minute: i64, account: &str, total: i64) {
        if kg == 0 || total <= 0 { return; }
        // Keep the earlier evidence if two different days happen to share
        // one due bucket. Never attach a new lot to another day's payment.
        self.carts.entry(due).or_insert_with(|| Cart { kg, loaded_kg: kg, due, minute, account: account.into(), total });
    }

    pub(super) fn take(&mut self, due: i64, left: f64, qty: f64, unloaded: bool) {
        let Some(cart) = self.carts.get_mut(&due) else { return };
        let kg = split(&mut cart.kg, left, qty);
        // Retain one provable lot, never splice two different payments.
        if unloaded && kg > 0 && self.unloaded.as_ref().is_none_or(|prev| prev.kg < kg) {
            self.unloaded = Some(Cart { kg, ..cart.clone() });
        }
        if cart.kg == 0 { self.carts.remove(&due); }
    }

    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention, center: &str) {
        live.ids.extend(self.carts.values().filter(|c| c.minute < cutoff)
            .map(|c| receipt(c.minute, center)));
    }
}

impl Cart {
    pub(super) fn retain(&self, cutoff: i64, live: &mut crate::formal_ledger::Retention, center: &str) {
        if self.minute < cutoff { live.ids.insert(receipt(self.minute, center)); }
    }
}

impl MacroEconomy {
    // Read the same closing lot as ore_issue, without reserving it. A mixed
    // shelf can prove only the kilograms that cannot stay behind.
    pub(crate) fn kryvyi_rail_kg(&self, center: &str, day: i64, shipment: Option<f64>) -> u64 {
        let Some(node) = self.local.get(center) else { return 0 };
        let book = &node.short_legs;
        if book.last_day != Some(day) { return 0; }
        let Some(cart) = book.kryvyi.as_ref().and_then(|m| m.unloaded.as_ref()) else { return 0 };
        let stock = node.goods[ORE].inventory;
        let mut known = cart.kg.min(floor_kg(stock));
        match shipment {
            Some(q) if q > 0. && q <= stock => split(&mut known, stock - q, q),
            Some(_) => 0,
            None => known,
        }
    }

    /// Arrival evidence only. The consignee is the market, not a furnace.
    /// Do not count a booking, a returned load or a lost kilogram as received.
    pub(crate) fn kryvyi_receipts(&self, center: &str, through: i64) -> u64 {
        self.last_arrivals.iter().filter_map(|s| {
            let c = s.carriage.as_ref()?;
            let cart = c.kryvyi.as_ref()?;
            if c.held || c.returning || c.arrival_minute > through
                || c.stock_markets.as_ref()?[1] != center { return None; }
            let net = s.received_units();
            Some(less(cart.kg, (s.units - net).max(0.)).min(floor_kg(net)))
        }).sum()
    }

    #[cfg(test)]
    pub(crate) fn kryvyi_haul(&self) -> (u64,u64,u64,u64) {
        let mut pit = 0;
        let mut carts = 0;
        let mut known_shelf = 0;
        for node in self.local.values() {
            if let Some(origin) = &node.short_legs.kryvyi {
                pit += origin.pit_kg;
                carts += origin.carts.values().map(|c| c.kg).sum::<u64>();
                known_shelf += origin.unloaded.as_ref().map_or(0, |c| c.kg)
                    .min(floor_kg(node.goods[ORE].inventory));
            }
        }
        let forward = self.shipments.values().filter_map(|row| {
            let c = row.carriage.as_ref()?;
            if c.returning || c.held { return None; }
            Some(c.kryvyi.as_ref()?.kg)
        }).sum();
        (pit,carts,known_shelf,forward)
    }

    pub(crate) fn validate_ore_origin(&self, source: Option<&str>, ledger: &Ledger) -> io::Result<()> {
        let mut proof = BTreeMap::<i64, (&Cart,u64)>::new();
        let mut waiting = 0;
        for (id, node) in &self.local {
            let Some(trace) = &node.short_legs.kryvyi else { continue };
            if !self.inputs.industry_ore_origin || source != Some(id.as_str()) {
                return Err(invalid("iron ore mark outside mine catchment"));
            }
            waiting = trace.pit_kg;
            for cart in trace.carts.values() { proof.insert(cart.minute,(cart,cart.kg)); }
        }
        for shipment in self.shipments.values().chain(&self.last_arrivals).chain(&self.settled_cargo) {
            let Some(c) = &shipment.carriage else { continue };
            let Some(cart) = c.kryvyi.as_deref() else { continue };
            if !self.inputs.industry_ore_origin || shipment.commodity != ORE
                || !matches!(c.settlement, crate::formal_macro::SettlementMode::OpenMarket)
                || c.stock_markets.as_ref().is_none_or(|pair| Some(pair[0].as_str()) != source)
                || cart.kg == 0 || cart.kg > floor_kg(shipment.units)
                || shipment.dispatch_hour % crate::formal_macro::HOURS_PER_DAY != 0
                || cart.due > shipment.dispatch_hour / crate::formal_macro::HOURS_PER_DAY {
                return Err(invalid("invalid iron ore consignment"));
            }
            let (original, used) = proof.entry(cart.minute).or_insert((cart,0));
            if original.loaded_kg != cart.loaded_kg || original.account != cart.account
                || original.total != cart.total || original.due != cart.due {
                return Err(invalid("conflicting iron ore cart"));
            }
            *used = used.checked_add(cart.kg).ok_or_else(|| invalid("iron ore overflow"))?;
        }
        if waiting == 0 && proof.is_empty() { return Ok(()); }
        let center = source.ok_or_else(|| invalid("missing iron ore catchment"))?;
        let node = self.local.get(center).ok_or_else(|| invalid("missing iron ore hub"))?;
        let payer = Ledger::market_account_id(&self.markets[&node.unit].id);
        let mined = self.minerals.get(PIT as u16,ORE).map_or(0, |m| m.extracted_milli());
        let mut total = u128::from(waiting);
        for (minute, (cart, used)) in proof {
            let bill = Bill { account: cart.account.clone(), total: cart.total, closed: 0 };
            if minute < 2 * MINUTES_PER_DAY || minute % MINUTES_PER_DAY != 0
                || minute/MINUTES_PER_DAY >= cart.due || used > cart.loaded_kg
                || cart.total <= 0 || cart.loaded_kg as u128 * 2 > cart.total as u128 * 1000
                || !(bill.account == TRANSPORT_ACCOUNT || ledger.is_carrier_account(&bill.account))
                || !bill.verified(ledger,&payer,center,minute) {
                return Err(invalid("unbacked iron ore cart"));
            }
            total += u128::from(cart.loaded_kg);
        }
        if total > u128::from(mined) { return Err(invalid("ore marks exceed actual extraction")); }
        Ok(())
    }
}
