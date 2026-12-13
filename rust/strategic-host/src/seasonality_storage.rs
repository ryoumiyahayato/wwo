//! Seasonal crop calendars and single-site merchant storage. The market's
//! public inventory excludes goods while a firm, not the market, owns them.
//! Parameters are scenario assumptions, not historical yield observations.
use super::InitialWorld;
use crate::{
    calendar::year_start_day,
    formal_clock::{GameClock, MINUTES_PER_DAY},
    formal_ledger::MAX_AMOUNT,
    formal_macro::{MarketScope, PRICE_SCALE},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

// North peak (zero-based day of year) and maximum deviation in basis points.
// Each triangle has an identical negative copy displaced half a year. Unlike
// a hard-coded 365-day sine this sums to *exactly* zero even in leap years.
const CROPS: &[(&str, i32, i32)] = &[
    ("wheat", 218, 1800),
    ("rice", 275, 1400),
    ("maize", 283, 1700),
    ("rye", 205, 1650),
    ("potatoes", 261, 1550),
    ("raw_cotton", 290, 1600),
    ("wool", 147, 1100),
    ("coffee", 329, 1350),
    ("tea", 154, 1050),
    ("cocoa", 311, 1250),
    ("oilseeds", 263, 1450),
];

#[derive(Clone, Copy)]
pub(crate) struct Calendar {
    ordinal: i32,
    days: i32,
}

impl Calendar {
    pub(crate) fn new(clock: GameClock) -> Self {
        let year = clock.current_date().year;
        let start = year_start_day(year);
        Self {
            ordinal: (clock.current_day() + year_start_day(1900) - start) as i32,
            days: (year_start_day(year + 1) - start) as i32,
        }
    }

    pub(crate) fn deviation(self, good: &str) -> i32 {
        let Some(&(_, peak, amplitude)) = CROPS.iter().find(|&&(id, _, _)| id == good) else {
            return 0;
        };
        let pulse = |center: i32| {
            let d = (self.ordinal - center).rem_euclid(self.days);
            (90 - d.min(self.days - d)).max(0) * amplitude / 90
        };
        pulse(peak) - pulse(peak + self.days / 2)
    }
}

// Round the *deviation*, not the gross harvest. Paired dates must move the
// same integer milligoods, even for small sites and half-unit ties.
pub(crate) fn harvest_milli(base: i64, latitude: f64, deviation: i32) -> i64 {
    let latitude = (latitude.clamp(-40., 40.) * 1000.).round() as i64;
    let shift = i128::from(base) * i128::from(latitude) * i128::from(deviation);
    base + (shift.signum() * ((shift.abs() + 200_000_000) / 400_000_000)) as i64
}

const SCALE: i128 = PRICE_SCALE as i128 * 1000;
const PERIOD: i64 = 28;
const TONNES_PER_POSITION: u32 = 20;

fn affordable(cash: i64, ticks: i64) -> i64 {
    (i128::from(cash.max(0)) * SCALE / i128::from(ticks)).min(i128::from(MAX_AMOUNT)) as i64
}

fn reference(firm: &str, day: i64, good: &str, quantity: i64, ticks: i64) -> String {
    format!("wh1|{firm}|{day}|{good}|{quantity}|{ticks}")
}

// One physical bin per registered shop, shared across its entire assortment.
// Goods and cost basis roll forward, not a copy of the ledger's payment history.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bin {
    good: String,
    purchased_milli: i64,
    purchase: i64,
    stock_milli: i64,
    spoiled_milli: i64,
    fees_paid: i64,
    fees_due: i64,
    basis: i64,
    next_charge: i64,
    last_trade: i64,
}

impl Bin {
    fn new(good: &str, quantity: i64, paid: i64, day: i64) -> Self {
        Self {
            good: good.into(),
            purchased_milli: quantity,
            purchase: paid,
            stock_milli: quantity,
            spoiled_milli: 0,
            fees_paid: 0,
            fees_due: 0,
            basis: paid,
            next_charge: day + PERIOD,
            last_trade: day,
        }
    }

    fn age(&mut self, day: i64) {
        while self.stock_milli > 0 && day >= self.next_charge {
            // Per 28 days: 0.2% of the surviving lot at original cost,
            // rounded up to a centime, and one percent physical shrinkage.
            let value = i128::from(self.purchase) * i128::from(self.stock_milli);
            let divisor = 500 * i128::from(self.purchased_milli);
            self.fees_due += ((value + divisor - 1) / divisor) as i64;
            let loss = (self.stock_milli + 99) / 100;
            self.stock_milli -= loss;
            self.spoiled_milli += loss;
            self.next_charge += PERIOD;
        }
    }

    fn paid(&mut self) {
        self.fees_paid += self.fees_due;
        self.basis += self.fees_due;
        self.fees_due = 0;
    }

    fn tranche(&self) -> i64 {
        self.stock_milli.min((self.purchased_milli + 3) / 4)
    }

    // Allocate carrying cost over surviving, not purchased, quantity. A loss
    // raises the remaining break-even price; a partial sale never resets it.
    fn sale(&self, day: i64, quantity: i64, revenue: i64) -> Option<Self> {
        if day <= self.last_trade || self.fees_due != 0 || !(1..=self.tranche()).contains(&quantity) {
            return None;
        }
        let value = i128::from(self.basis) * i128::from(quantity);
        let units = i128::from(self.stock_milli);
        if i128::from(revenue) * units <= value {
            return None;
        }
        let mut next = self.clone();
        next.basis -= (value / units) as i64;
        next.stock_milli -= quantity;
        next.last_trade = day;
        Some(next)
    }
}

struct Shop {
    firm: String,
    account: String,
    unit: String,
    center: String,
    market: String,
    latitude: f64,
    tonnes: u32,
    food: bool,
    textiles: bool,
    open: bool,
}

impl Shop {
    fn handles(&self, good: &str) -> bool {
        // Registered retail baskets contain flour/bread or clothing, not
        // their agricultural inputs. Limit wholesale storage to those lines.
        CROPS.iter().any(|&(id, _, _)| id == good)
            && if matches!(good, "raw_cotton" | "wool") {
                self.textiles
            } else {
                self.food
            }
    }

    fn off_season(&self, clock: GameClock, good: &str) -> bool {
        harvest_milli(10_000, self.latitude, Calendar::new(clock).deviation(good)) < 10_000
    }

    fn payee(&self) -> String {
        format!("account:market_receipts:{}", self.market)
    }
}

impl InitialWorld {
    fn storage_shops(&self) -> Vec<Shop> {
        self.organizations()
            .filter(|o| o.is_merchant())
            .filter_map(|org| {
                let firm = org.firm.as_deref()?;
                let account = self.ledger.default_account(firm)?.account_id;
                let food = org
                    .goods
                    .iter()
                    .any(|g| matches!(g.as_str(), "flour" | "bread" | "pulses"));
                let textiles = org
                    .goods
                    .iter()
                    .any(|g| matches!(g.as_str(), "clothing" | "fine_clothing"));
                if !(food || textiles)
                    || org.account.as_deref()? != account
                    || self.work_opening.organization(firm)? != org.id
                {
                    return None;
                }
                let unit = self.market_unit_at(&org.place)?;
                let market = &self.macro_economy.markets().get(unit)?.id;
                let positions = u32::try_from(org.terms?.positions).ok()?;
                let open = self.counter_open(&org.id)
                    && org.principal().is_some_and(|manager| {
                        self.current_place(manager) == Some(org.place.as_str())
                            && self.organization_can_manage(&org.id, manager)
                    });
                Some(Shop {
                    firm: firm.into(),
                    account: account.into(),
                    unit: unit.into(),
                    center: self.stock_center(unit, &org.place),
                    market: market.clone(),
                    latitude: self.place_coordinates(&org.place)?[1],
                    tonnes: positions.checked_mul(TONNES_PER_POSITION)?,
                    food,
                    textiles,
                    open,
                })
            })
            .collect()
    }

    pub(super) fn settle_warehouses(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        for shop in self.storage_shops() {
            if let Some(bin) = self.freight.warehouses.get_mut(&shop.firm) {
                bin.age(day);
                // The market runs the local storage facility. A fee is a real
                // service receipt, not another goods order or producer claim.
                if bin.fees_due > 0 {
                    if self.ledger.default_account(&shop.firm).unwrap().available < bin.fees_due {
                        continue; // Unpaid rent stays due and blocks release.
                    }
                    let key = reference(&shop.firm, day, &bin.good, bin.stock_milli, 0);
                    self.ledger.transfer(
                        &format!("service:{key}"),
                        &shop.account,
                        &shop.payee(),
                        bin.fees_due,
                        self.clock.snapshot().total_minutes,
                        "service_fee",
                        &key,
                    )?;
                    bin.paid();
                }
                if bin.stock_milli == 0 {
                    self.freight.warehouses.remove(&shop.firm);
                } else if shop.open && shop.off_season(self.clock, &bin.good) {
                    self.release_storage(&shop)?;
                }
            } else if shop.open {
                self.fill_storage(&shop)?;
            }
        }
        Ok(())
    }

    fn fill_storage(&mut self, shop: &Shop) -> io::Result<()> {
        // Leave room for payroll, rent and other lines. No seed capital,
        // borrowing, wholesale gold or pending producer receipts.
        let cash = self.ledger.default_account(&shop.firm).unwrap().available / 4;
        if cash <= 0 || shop.tonnes == 0 || self.freight.warehouses.contains_key(&shop.firm) {
            return Ok(());
        }
        let Some(local) = self.macro_economy.local.get(&shop.center) else {
            return Ok(());
        };
        let market = &self.macro_economy.markets()[&shop.unit];
        let mut best = None;
        let mut discount = 0.90;
        for &(good, _, _) in CROPS {
            if !shop.handles(good) {
                continue;
            }
            let stock = local.goods[good];
            if stock.inventory < 0.004 {
                continue;
            }
            let bars = self.macro_economy.daily_trades(MarketScope::Local(&shop.center), good);
            // The current session and silent days are not observations.
            let mut count = 0;
            let mut sum = 0.;
            for (_, bar) in bars.iter().rev().take(14) {
                if let Some(bar) = bar {
                    sum += bar.close;
                    count += 1;
                }
            }
            if count < 3 {
                continue;
            }
            let price = self.local_market_quote(&shop.unit, &shop.center, good)?.unit_centimes;
            let ticks = stock.price_ticks_at(price);
            let ratio = ticks as f64 / PRICE_SCALE as f64 * f64::from(count) / sum;
            if ratio >= discount {
                continue;
            }
            let mass = self.macro_economy.freight_mass(good)?;
            let quantity = affordable(cash, ticks)
                .min((mass.units_fitting(shop.tonnes) * 1000.).floor() as i64)
                .min((stock.inventory * 250.).floor() as i64);
            if quantity <= 0 || market.commodities[good].inventory < quantity as f64 / 1000. {
                continue;
            }
            let offer = self
                .macro_economy
                .retail_quote(&shop.unit, &shop.center, good, quantity, price)?;
            if local.receipts_due > MAX_AMOUNT - offer.amount_centimes {
                continue;
            }
            best = Some((good, quantity, ticks, offer));
            discount = ratio;
        }
        let Some((good, quantity, ticks, offer)) = best else {
            return Ok(());
        };
        let day = self.clock.current_day();
        let key = reference(&shop.firm, day, good, quantity, ticks);
        if self.ledger.payment(&format!("purchase:{key}")).is_some() {
            return Err(invalid("duplicate warehouse intake"));
        }
        let now = self.clock.snapshot().total_minutes;
        let price = offer.unit_centimes;
        let (paid, ()) =
            self.macro_economy
                .sell_existing_stock(&shop.unit, &shop.market, offer, price, |amount| {
                    self.ledger.buy_from_market(&shop.firm, &shop.market, &key, amount, now)
                })?;
        self.freight
            .warehouses
            .insert(shop.firm.clone(), Bin::new(good, quantity, paid, day));
        Ok(())
    }

    fn release_storage(&mut self, shop: &Shop) -> io::Result<()> {
        let bin = &self.freight.warehouses[&shop.firm];
        let good = &bin.good;
        let market = &self.macro_economy.markets()[&shop.unit];
        // Exclude reserved bids, seller claims and the gold reserve.
        let cash = self
            .macro_economy
            .trade_budget(&shop.unit, &self.ledger)
            .saturating_sub(market.gold_reserve_units.floor() as i64);
        if cash <= 0 {
            return Ok(());
        }
        let price = self.local_market_quote(&shop.unit, &shop.center, good)?.unit_centimes;
        let ticks = self.macro_economy.local[&shop.center].goods[good].price_ticks_at(price);
        let quantity = bin.tranche().min(affordable(cash, ticks));
        if i128::from(quantity) * i128::from(ticks) < SCALE {
            return Ok(());
        }
        let bid = self
            .macro_economy
            .freight_bid(&shop.unit, &shop.center, good, quantity, price)?;
        let day = self.clock.current_day();
        let Some(next) = bin.sale(day, quantity, bid.amount_centimes) else {
            return Ok(());
        };
        let key = reference(&shop.firm, day, good, quantity, ticks);
        self.macro_economy.receive_player_freight(
            &shop.unit,
            bid,
            price,
            &mut self.ledger,
            &shop.firm,
            &key,
            self.clock.snapshot().total_minutes,
        )?;
        if next.stock_milli == 0 {
            self.freight.warehouses.remove(&shop.firm);
        } else {
            self.freight.warehouses.insert(shop.firm.clone(), next);
        }
        Ok(())
    }

    // Reconcile only the registered merchants' own indexed payments on load.
    // In particular, no second inventory can be created by editing a saved bin
    // or by replaying a purchase after a partial sale.
    pub(super) fn validate_warehouses(&self) -> io::Result<()> {
        let mut expected = BTreeMap::new();
        for shop in self.storage_shops() {
            let rows: Vec<_> = self
                .ledger
                .personal_receipts(&shop.firm)
                .filter(|r| r.reference.starts_with("wh1|"))
                .collect();
            let mut active = None::<Bin>;
            for row in rows.into_iter().rev() {
                let bad = || invalid("warehouse movement disagrees with posted merchant receipt");
                let parts: Vec<_> = row.reference.split('|').collect();
                let ["wh1", firm, d, good, q, t] = parts.as_slice() else {
                    return Err(bad());
                };
                let day = d.parse::<i64>().map_err(|_| bad())?;
                let qty = q.parse::<i64>().map_err(|_| bad())?;
                let ticks = t.parse::<i64>().map_err(|_| bad())?;
                if *firm != shop.firm
                    || !shop.handles(good)
                    || day < 1
                    || day != row.minute / MINUTES_PER_DAY
                    || row.minute % MINUTES_PER_DAY != 0
                    || !(0..=MAX_AMOUNT).contains(&qty)
                    || ticks < 0
                    || reference(firm, day, good, qty, ticks) != row.reference
                {
                    return Err(bad());
                }
                if let Some(bin) = &mut active {
                    bin.age(day);
                    if bin.good != *good {
                        return Err(bad());
                    }
                }
                let market = shop.payee();
                let matches = |prefix: &str, payer: &str, payee: &str| {
                    row.id == format!("{prefix}:{}", row.reference)
                        && self
                            .ledger
                            .has_payment(row.id, payer, payee, row.amount, row.kind, row.reference)
                };
                let value = i128::from(qty) * i128::from(ticks);
                match row.kind {
                    "purchase"
                        if active.is_none()
                            && qty > 0
                            && ticks >= PRICE_SCALE
                            && matches("purchase", &shop.account, &market)
                            && (value + SCALE - 1) / SCALE == i128::from(row.amount)
                            && self.macro_economy.freight_mass(good)?.slots_milli(qty)? <= shop.tonnes =>
                    {
                        active = Some(Bin::new(good, qty, row.amount, day));
                    }
                    "service_fee" if ticks == 0 && matches("service", &shop.account, &market) => {
                        let bin = active.as_mut().ok_or_else(bad)?;
                        if bin.stock_milli != qty || bin.fees_due != row.amount {
                            return Err(bad());
                        }
                        bin.paid();
                    }
                    "freight_sale"
                        if ticks >= PRICE_SCALE
                            && matches("sale", &market, &shop.account)
                            && value / SCALE == i128::from(row.amount) =>
                    {
                        let mut clock = GameClock::default();
                        clock.advance_minutes(row.minute)?;
                        if !shop.off_season(clock, good) {
                            return Err(bad());
                        }
                        active = Some(
                            active
                                .as_ref()
                                .and_then(|b| b.sale(day, qty, row.amount))
                                .ok_or_else(bad)?,
                        );
                    }
                    _ => return Err(bad()),
                }
                if active.as_ref().is_some_and(|b| b.stock_milli == 0) {
                    active = None;
                }
            }
            if let Some(mut bin) = active {
                bin.age(self.clock.current_day());
                expected.insert(shop.firm, bin);
            }
        }
        if expected != self.freight.warehouses {
            return Err(invalid("warehouse ownership, quantity, carrying cost or age mismatch"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_bootstrap::{freight::FreightBook, WorldBootstrap},
        formal_save::{read_native_slot, write_native_slot},
    };

    #[test]
    fn all_crop_calendars_preserve_common_and_leap_years() {
        for (start, days) in [(0, 365), (4 * 365, 366)] {
            for &(good, peak, amplitude) in CROPS {
                let mut clock = GameClock::default();
                clock.advance_minutes(start * MINUTES_PER_DAY).unwrap();
                let mut sum = [0_i64; 2];
                for ordinal in 0..days {
                    let calendar = Calendar::new(clock);
                    assert_eq!(calendar.ordinal, ordinal);
                    let adjustment = calendar.deviation(good);
                    let north = harvest_milli(10_000, 45., adjustment);
                    let south = harvest_milli(10_000, -45., adjustment);
                    assert_eq!(north + south, 20_000);
                    assert_eq!(harvest_milli(10_000, 0., adjustment), 10_000);
                    assert_eq!(calendar.deviation("coal"), 0);
                    assert!((8200..=11_800).contains(&north));
                    if ordinal == peak {
                        assert_eq!(adjustment, amplitude);
                    }
                    sum[0] += north;
                    sum[1] += south;
                    clock.advance_minutes(MINUTES_PER_DAY).unwrap();
                }
                assert_eq!(sum, [10_000 * i64::from(days); 2]);
            }
        }
    }

    #[test]
    fn carrying_arrears_and_spoilage_raise_break_even_even_after_partial_sales() {
        let mut bin = Bin::new("wheat", 10_000, 1000, 1);
        bin.age(28);
        assert_eq!(bin.fees_due, 0);
        bin.age(29);
        bin.age(29);
        assert_eq!((bin.fees_due, bin.stock_milli, bin.spoiled_milli), (2, 9900, 100));
        assert!(bin.sale(29, 2500, 600).is_none());
        bin.paid();
        assert!(bin.sale(29, 2501, 600).is_none());
        assert!(bin.sale(29, 2500, 253).is_none());
        let next = bin.sale(29, 2500, 254).unwrap();
        assert_eq!(next.stock_milli + next.spoiled_milli + 2500, 10_000);
        assert_eq!(next.basis, 749);
        assert!(next.sale(29, 2500, 600).is_none());
        assert!(next.sale(30, 2500, 253).is_none());
    }

    #[test]
    fn legacy_freight_has_no_free_warehouse_or_inventory() {
        let legacy: FreightBook = serde_json::from_str(r#"{"lots":{}}"#).unwrap();
        assert!(legacy.warehouses.is_empty());
        assert_eq!(serde_json::to_value(&legacy).unwrap(), serde_json::json!({"lots":{}}));
    }

    fn cash(w: &InitialWorld, owner: &str) -> i64 {
        w.ledger.default_account(owner).unwrap().cash
    }

    fn stock(w: &InitialWorld, shop: &Shop) -> [f64; 2] {
        [
            w.macro_economy.local[&shop.center].goods["wheat"].inventory,
            w.macro_economy.markets()[&shop.unit].commodities["wheat"].inventory,
        ]
    }

    fn quote(w: &mut InitialWorld, shop: &Shop, price: f64) {
        let amount = stock(w, shop)[0];
        w.macro_economy.set_test_local_inventory(&shop.center, "wheat", amount);
        w.macro_economy
            .local
            .get_mut(&shop.center)
            .unwrap()
            .goods
            .get_mut("wheat")
            .unwrap()
            .set_price(price);
    }

    #[test]
    fn funded_purchase_native_restart_fees_and_lean_release_balance_stock_and_money() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut w = bootstrap.create("russian_empire").unwrap();
        let shop = w
            .storage_shops()
            .into_iter()
            .find(|s| s.firm == "firm:opening_st_petersburg_merchant")
            .unwrap();
        assert!(shop.open && shop.handles("wheat") && !shop.handles("raw_cotton"));
        let payer = w.balance().unwrap().account_id.to_owned();
        let player = w.player.clone();
        // Three real closed sessions, including small paid spot fills.
        // No synthetic prices are inserted into the trade tape.
        for day in 0..3 {
            w.macro_economy.set_test_local_inventory(&shop.center, "wheat", 10_000.);
            quote(&mut w, &shop, 120.25);
            let offer = w.retail_quote_at(&shop.unit, &shop.center, "wheat", 1).unwrap();
            let price = offer.unit_centimes;
            let now = w.clock.snapshot().total_minutes;
            w.macro_economy
                .sell_existing_stock(&shop.unit, &shop.market, offer, price, |amount| {
                    w.ledger
                        .buy_from_market(&player, &shop.market, &format!("fixture:{day}"), amount, now)
                })
                .unwrap();
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        }
        assert!(!w.freight.warehouses.contains_key(&shop.firm));
        let now = w.clock.snapshot().total_minutes;
        w.ledger
            .transfer(
                "fixture:capital",
                &payer,
                &shop.account,
                500,
                now,
                "service_fee",
                &shop.firm,
            )
            .unwrap();
        w.ledger
            .transfer(
                "fixture:buyer",
                &payer,
                &shop.payee(),
                500,
                now,
                "purchase",
                &shop.market,
            )
            .unwrap();
        w.macro_economy.set_test_local_inventory(&shop.center, "wheat", 10_000.);
        quote(&mut w, &shop, 2.25);
        let before = stock(&w, &shop);
        let wallet = cash(&w, &shop.firm);
        let receipts = cash(&w, &shop.market);
        let total = w.ledger.cash_conservation();
        assert_eq!(total.0 - total.1, 0);

        let free = w.ledger.default_account(&shop.firm).unwrap().available;
        w.ledger.reserve("fixture:held", &shop.account, free).unwrap();
        w.fill_storage(&shop).unwrap();
        assert!(!w.freight.warehouses.contains_key(&shop.firm));
        assert_eq!(stock(&w, &shop), before);
        w.ledger.release("fixture:held", free).unwrap();
        w.fill_storage(&shop).unwrap();
        let bin = w.freight.warehouses[&shop.firm].clone();
        assert_eq!(bin.good, "wheat");
        assert_eq!(bin.stock_milli, 20_000); // capacity, not the full till
        assert_eq!(bin.purchase, 45);
        assert_eq!(cash(&w, &shop.firm), wallet - 45);
        assert_eq!(cash(&w, &shop.market), receipts + 45);
        assert_eq!(stock(&w, &shop), before.map(|v| v - 20.));
        assert_eq!(w.ledger.cash_conservation(), total);

        let dir = std::env::temp_dir().join(format!("wwo-storage-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("stock.json");
        write_native_slot(&path, &w).unwrap();
        let resumed = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let mut resumed = resumed.unwrap();
        assert_eq!(w.freight.warehouses, resumed.freight.warehouses);
        assert_eq!(stock(&w, &shop), stock(&resumed, &shop));
        for game in [&mut w, &mut resumed] {
            // Advance the warehouse's clock in isolation, not 28 full world steps.
            game.clock.advance_minutes(PERIOD * MINUTES_PER_DAY).unwrap();
            game.settle_warehouses().unwrap();
            let aged = &game.freight.warehouses[&shop.firm];
            assert_eq!((aged.spoiled_milli, aged.fees_paid, aged.stock_milli), (200, 1, 19_800));
            assert_eq!(cash(game, &shop.firm), wallet - 46);
            assert_eq!(cash(game, &shop.market), receipts + 46);
            quote(game, &shop, 8.75);
            let available = game.ledger.market_cash(&shop.market);
            game.ledger
                .reserve("fixture:buyer-hold", &shop.payee(), available)
                .unwrap();
            game.settle_warehouses().unwrap();
            assert_eq!(game.freight.warehouses[&shop.firm].stock_milli, 19_800);
            game.ledger.release("fixture:buyer-hold", available).unwrap();
            game.settle_warehouses().unwrap();
            let remaining = &game.freight.warehouses[&shop.firm];
            assert_eq!(remaining.stock_milli + remaining.spoiled_milli + 5000, 20_000);
            assert_eq!(stock(game, &shop), before.map(|v| v - 15.));
            assert_eq!(cash(game, &shop.firm), wallet - 46 + 43);
            assert_eq!(cash(game, &shop.market), receipts + 46 - 43);
            assert_eq!(game.ledger.cash_conservation(), total);
            game.validate_warehouses().unwrap();
        }
        assert_eq!(w.freight.warehouses, resumed.freight.warehouses);
        resumed.freight.warehouses.get_mut(&shop.firm).unwrap().stock_milli += 1;
        assert!(resumed.validate_warehouses().is_err());
        resumed.freight.warehouses.get_mut(&shop.firm).unwrap().stock_milli -= 1;
        for game in [&mut w, &mut resumed] {
            for _ in 0..3 {
                game.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
                game.settle_warehouses().unwrap();
            }
            // Three 5 t sales and a final 4.8 t: 171 received, 45 paid,
            // one centime rent and 0.2 t spoiled, never resold.
            assert!(!game.freight.warehouses.contains_key(&shop.firm));
            assert_eq!(cash(game, &shop.firm), wallet + 125);
            assert_eq!(cash(game, &shop.market), receipts - 125);
            assert_eq!(game.ledger.cash_conservation(), total);
            for (open, close) in before.into_iter().zip(stock(game, &shop)) {
                assert!((open - close - 0.2).abs() < 1e-6);
            }
            game.validate_warehouses().unwrap();
        }
    }
}
