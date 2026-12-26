//! Execution tape. Only catchments own trades. Domestic and world bars merge
//! those same fills in posting order, never the order of the market directory.
use super::*;
use std::collections::VecDeque;

const DAYS: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketScope<'a> {
    Global,
    Domestic(&'a str),
    Local(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredBar", into = "StoredBar")]
pub struct TradeBar {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    // Missing only for multi-price sessions written before turnover was recorded.
    turnover: Option<f64>,
    first: u64,
    last: u64,
}

// Most goods clear once. Store their price and sequence only once, losslessly.
#[derive(Serialize, Deserialize)]
struct StoredBar(u64, f64, f64, Option<(u64, f64, f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")] Option<f64>);

impl From<TradeBar> for StoredBar {
    fn from(b: TradeBar) -> Self {
        StoredBar(b.first, b.open, b.volume,
            (b.first != b.last).then_some((b.last, b.high, b.low, b.close)),
            if b.first == b.last { None } else { b.turnover })
    }
}

impl From<StoredBar> for TradeBar {
    fn from(StoredBar(first, open, volume, rest, turnover): StoredBar) -> Self {
        let (last, high, low, close) = rest.unwrap_or((first, open, open, open));
        let turnover = turnover.or_else(|| (low == high).then(|| open * volume));
        Self { first, last, open, high, low, close, volume, turnover }
    }
}

impl TradeBar {
    pub fn turnover_centimes(self) -> Option<f64> { self.turnover }

    pub fn vwap(self) -> Option<f64> {
        self.turnover.map(|amount| amount / self.volume)
    }

    fn valid(self) -> bool {
        [self.open, self.high, self.low, self.close, self.volume].iter()
            .all(|v| v.is_finite() && *v > 0.)
            && self.low <= self.open.min(self.close) && self.high >= self.open.max(self.close)
            && self.vwap().is_none_or(|v| v.is_finite() && v > 0.
                && v >= self.low * (1. - 1e-10) && v <= self.high * (1. + 1e-10))
            && self.first > 0 && self.first <= self.last && self.last <= i64::MAX as u64
            && (self.first != self.last || self.low == self.high)
    }

    fn merge(self, other: Self) -> Self {
        Self {
            first: self.first.min(other.first), last: self.last.max(other.last),
            open: if self.first < other.first { self.open } else { other.open },
            close: if self.last > other.last { self.close } else { other.close },
            high: self.high.max(other.high), low: self.low.min(other.low),
            volume: self.volume + other.volume,
            turnover: self.turnover.zip(other.turnover).map(|(a, b)| a + b),
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TradeHistory {
    // Old slots duplicated the catalogue in every catchment.
    #[serde(default, skip_serializing)]
    catalogue: Vec<String>,
    pending: Vec<Option<TradeBar>>,
    // One ring per catchment. Sparse rows are sorted by catalogue index.
    days: VecDeque<(i64, Vec<(usize, TradeBar)>)>,
}

impl TradeHistory {
    pub(super) fn new(inputs: &MarketInputs) -> Self {
        Self {
            catalogue: Vec::new(),
            pending: vec![None; inputs.commodities.len()],
            days: VecDeque::with_capacity(DAYS),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.days.is_empty() && self.pending.iter().all(Option::is_none)
    }

    pub(super) fn fill(&mut self, seq: &mut u64, index: usize, price: f64, units: f64) {
        if !units.is_finite() || units <= 0. || !price.is_finite() || price <= 0. { return; }
        *seq += 1;
        let trade = TradeBar { first: *seq, last: *seq, open: price, close: price,
            low: price, high: price, volume: units, turnover: Some(price * units) };
        let slot = &mut self.pending[index];
        *slot = Some(slot.map_or(trade, |bar| bar.merge(trade)));
    }

    #[cfg(test)]
    pub(crate) fn pending_volume(&self, index: usize) -> f64 {
        self.pending.get(index).and_then(Option::as_ref).map_or(0., |bar| bar.volume)
    }

    fn close(&mut self, day: i64) {
        let mut rows = if self.days.len() == DAYS {
            self.days.pop_front().unwrap().1
        } else {
            Vec::with_capacity(self.days.back().map_or(0, |(_, rows)| rows.len()))
        };
        rows.clear();
        for (index, pending) in self.pending.iter_mut().enumerate() {
            if let Some(bar) = pending.take() { rows.push((index, bar)); }
        }
        self.days.push_back((day, rows));
    }

    pub(super) fn restore(&mut self, inputs: &MarketInputs, day: i64) -> io::Result<u64> {
        if self.catalogue.is_empty() && self.pending.is_empty() && self.days.is_empty() {
            // A native save from before the monitor has no reconstructible trades.
            *self = Self::new(inputs);
            return Ok(0);
        }
        if !self.catalogue.is_empty() && self.catalogue.iter().ne(inputs.commodities.iter().map(|g| &g.commodity_id))
            || self.pending.len() != inputs.commodities.len() || self.days.len() > DAYS
            || self.days.len() as i64 > day
            || self.pending.iter().flatten().any(|b| !b.valid())
        {
            return Err(invalid("invalid market trade history"));
        }
        for (offset, (date, rows)) in self.days.iter().rev().enumerate() {
            if *date != day - offset as i64 || rows.len() > self.pending.len()
                || rows.windows(2).any(|pair| pair[0].0 >= pair[1].0)
                || rows.iter().any(|(i, b)| *i >= self.pending.len() || !b.valid())
            {
                return Err(invalid("invalid market settlement candle"));
            }
        }
        self.catalogue = Vec::new();
        self.days.reserve(DAYS - self.days.len());
        Ok(self.pending.iter().flatten().map(|b| b.last).max().unwrap_or(0))
    }
}

impl LocalMarket {
    /// Catalogue indices on the last closed tape, without constructing a price series.
    pub(crate) fn closed_volumes(&self, day: i64) -> Option<impl Iterator<Item = (usize, f64)> + '_> {
        let (date, rows) = self.history.days.back()?;
        (*date == day).then(|| rows.iter().map(|(i, bar)| (*i, bar.volume)))
    }
}

impl MacroEconomy {
    /// Merge one closed session in a single pass over the local tapes.
    /// Missing history is distinct from a recorded session with no trades.
    pub fn global_trade_day(&self, day: i64) -> Option<BTreeMap<String, Option<TradeBar>>> {
        if self.local.is_empty() { return None; }
        let mut bars: Vec<Option<TradeBar>> = vec![None; self.inputs.commodities.len()];
        for node in self.local.values() {
            let offset = usize::try_from(node.history.days.back()?.0.checked_sub(day)?).ok()?;
            let (date, rows) = node.history.days.iter().rev().nth(offset)?;
            if *date != day { return None; }
            for &(index, trade) in rows {
                bars[index] = Some(bars[index].map_or(trade, |prior| prior.merge(trade)));
            }
        }
        Some(self.inputs.commodities.iter().map(|g| g.commodity_id.clone()).zip(bars).collect())
    }

    pub(crate) fn trade_index(&self, good: &str) -> Option<usize> {
        self.inputs.indexes.get(good).copied()
    }

    pub(crate) fn trade_catalogue(&self) -> Vec<&str> {
        self.inputs.commodities.iter().map(|g| g.commodity_id.as_str()).collect()
    }

    pub(crate) fn close_trade_day(&mut self, day: i64) {
        for node in self.local.values_mut() { node.history.close(day); }
        self.trade_sequence = 0;
    }

    /// Returns closed sessions only. None is a day with no fills, never a zero price.
    pub fn daily_trades(&self, scope: MarketScope<'_>, good: &str) -> Vec<(i64, Option<TradeBar>)> {
        let Some(&index) = self.inputs.indexes.get(good) else { return Vec::new(); };
        let mut result = Vec::<(i64, Option<TradeBar>)>::new();
        let mut collect = |node: &LocalMarket| {
            for (offset, (day, rows)) in node.history.days.iter().rev().enumerate() {
                if offset == result.len() { result.push((*day, None)); }
                if let Ok(i) = rows.binary_search_by_key(&index, |r| r.0) {
                    let trade = rows[i].1;
                    let slot = &mut result[offset].1;
                    *slot = Some(slot.map_or(trade, |bar| bar.merge(trade)));
                }
            }
        };
        match scope {
            MarketScope::Local(id) => { if let Some(node) = self.local.get(id) { collect(node); } }
            MarketScope::Domestic(unit) => self.local.values().filter(|n| n.unit == unit).for_each(collect),
            MarketScope::Global => self.local.values().for_each(collect),
        }
        result.reverse();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;

    #[test]
    fn vwap_uses_every_fill_and_does_not_guess_legacy_weights() {
        let mut book = TradeHistory { pending: vec![None; 2], ..Default::default() };
        let mut seq = 0;
        book.fill(&mut seq, 0, 10., 3.);
        book.fill(&mut seq, 1, 80., 1.);
        book.fill(&mut seq, 0, 20., 2.);
        let first = book.pending[0].unwrap();
        let second = book.pending[1].unwrap();
        assert_eq!(first.vwap(), Some(14.));
        assert_eq!(first.merge(second).vwap(), Some(25.));
        fn decode(s: &str) -> TradeBar { serde_json::from_str(s).unwrap() }
        assert_eq!(decode(&serde_json::to_string(&first).unwrap()), first);
        assert_eq!(decode("[1,10,3,null]").vwap(), Some(10.));
        assert_eq!(decode("[1,10,3,[2,10,10,10]]").vwap(), Some(10.));
        let old = decode("[1,10,5,[3,20,10,20]]");
        assert_eq!(old.merge(second).vwap(), None);
        assert_eq!(decode(&serde_json::to_string(&old).unwrap()), old);
        assert!(!decode("[1,10,5,[3,20,10,20],500]").valid());
    }

    #[test]
    fn ring_keeps_extremes_execution_order_and_empty_sessions() {
        let mut book = TradeHistory { pending: vec![None], ..Default::default() };
        let mut seq = 0;
        for day in 1..=DAYS as i64 + 2 {
            if day == 3 {
                for price in [15., 21., 3., 16.] { book.fill(&mut seq, 0, price, 0.25); }
            }
            book.close(day);
        }
        assert_eq!(book.days.len(), DAYS);
        let (day, rows) = &book.days[0];
        assert_eq!(*day, 3);
        let b = rows[0].1;
        assert_eq!([b.open, b.high, b.low, b.close, b.volume], [15., 21., 3., 16., 1.]);
        assert!(book.days[1].1.is_empty());
        book.fill(&mut seq, 0, 11., 1.);
        let combined = book.pending[0].unwrap().merge(b);
        assert_eq!([combined.open, combined.close, combined.volume], [15., 11., 2.]);
    }

    #[test]
    fn native_slot_resumes_paid_fills_but_not_rejected_quotes() {
        use crate::formal_save::{read_native_slot, write_native_slot};
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let economy = world.macro_economy();
        let market = economy.markets()[world.player_market_unit().unwrap()].id.clone();
        let quote = economy.inputs.commodities.iter()
            .find_map(|g| world.quote_stock(&g.commodity_id, 1).ok()).unwrap();
        let good = &quote.commodity_id;
        let local = MarketScope::Local(&quote.stock_center);
        let index = economy.inputs.indexes[good];
        let ticks = economy.local[&quote.stock_center].goods[good].price_ticks_at(quote.unit_centimes);
        let pending = |book: &MacroEconomy| book.local[&quote.stock_center].history.pending[index];
        assert!(world.buy_quoted_stock(&market, good, 1, quote.unit_centimes + 1).is_err());
        assert!(pending(world.macro_economy()).is_none());
        world.buy_quoted_stock(&market, good, 1, quote.unit_centimes).unwrap();
        let first = pending(world.macro_economy()).unwrap();
        assert_eq!(first.volume, 0.001);
        assert_eq!(first.open, ticks as f64 / PRICE_SCALE as f64);
        assert!(world.macro_economy().daily_trades(local, good).is_empty());

        let dir = std::env::temp_dir().join(format!("wwo-trades-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("midday.json");
        write_native_slot(&path, &world).unwrap();
        let resumed = read_native_slot(&path, &bootstrap);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let mut resumed = resumed.unwrap();
        assert_eq!(pending(resumed.macro_economy()), Some(first));
        assert_eq!(resumed.macro_economy().trade_sequence, first.last);
        for game in [&mut world, &mut resumed] {
            game.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            let closed = game.macro_economy().daily_trades(local, good);
            assert_eq!(closed.len(), 1);
            assert_eq!(closed[0].1.unwrap().open, first.open);
            assert!(pending(game.macro_economy()).is_none());
        }
        assert_eq!(resumed.macro_economy().daily_trades(local, good),
            world.macro_economy().daily_trades(local, good));
    }

    #[test]
    fn actual_checkout_reconciles_across_scopes_and_native_restore() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("united_states_1900").unwrap();
        let good = "milk";
        let opening: BTreeMap<_, _> = world.macro_economy().local.iter()
            .map(|(id, n)| (id.clone(), n.goods[good].unit_price())).collect();
        assert!(world.macro_economy().daily_trades(MarketScope::Global, good).is_empty());
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let economy = world.macro_economy();
        let mut units = BTreeMap::<&str, f64>::new();
        let mut checkouts = 0;
        for (id, node) in &economy.local {
            let bars = economy.daily_trades(MarketScope::Local(id), good);
            assert_eq!(bars[0].0, 1);
            let [paid, _] = node.funded_household_orders(good);
            if paid > 0. {
                checkouts += 1;
                let b = bars[0].1.unwrap();
                assert!((b.low..=b.high).contains(&opening[id]));
                assert!(b.volume >= paid);
            }
            *units.entry(&node.unit).or_default() += bars[0].1.map_or(0., |b| b.volume);
        }
        assert!(checkouts > 0);
        for (&unit, &volume) in &units {
            let bars = economy.daily_trades(MarketScope::Domestic(unit), good);
            assert_eq!(bars[0].1.map_or(0., |b| b.volume), volume);
        }
        let bars = economy.daily_trades(MarketScope::Global, good);
        let total = units.values().sum::<f64>();
        assert!((bars[0].1.unwrap().volume - total).abs() < total * 1e-12);
        let mut saved = world.snapshot();
        let restored = bootstrap.restore_native(serde_json::from_value(saved.clone()).unwrap()).unwrap();
        assert_eq!(restored.macro_economy().daily_trades(MarketScope::Global, good), bars);
        for node in saved["local_markets"].as_object_mut().unwrap().values_mut() {
            node.as_object_mut().unwrap().remove("history");
        }
        let old = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        assert!(old.macro_economy().daily_trades(MarketScope::Global, good).is_empty());
    }
}
