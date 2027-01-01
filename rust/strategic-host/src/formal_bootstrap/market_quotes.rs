//! Published quotes only. Execution and debug projections never consult this archive.
mod history;
use super::{
    administration::MarketBook, invalid, GameClock, InitialWorld, Ledger, MacroEconomy, MINUTES_PER_DAY,
    MINUTES_PER_HOUR,
};
use crate::{administrative::DistrictMarketQuote, formal_macro::PRICE_SCALE, transport::map_data::distance_km};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
};

// Recent daily closes plus weekly closes retained for distant postal reports.
const KM_PER_HOUR: f64 = 250.;
const CAPACITY: usize = 14;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketQuoteSnapshot {
    pub observed_minute: i64,
    pub unit_centimes: i64,
    /// Relative to the previous publication. None on first coverage.
    pub change_bp: Option<i64>,
    /// Executed units in the last closed session. None before the first close.
    pub volume: Option<f64>,
    pub inventory: f64,
    pub production: f64,
    pub demand: f64,
    pub unmet: f64,
    pub price_index_bp: i64,
    pub bid_funded: bool,
}

impl MarketQuoteSnapshot {
    pub fn stock_milli(&self) -> i64 {
        (self.inventory * 1000.).floor() as i64
    }
    pub fn out_of_stock(&self) -> bool {
        self.stock_milli() == 0
    }

    pub(super) fn district(&self, unit: &str) -> DistrictMarketQuote {
        DistrictMarketQuote {
            observed_minute: self.observed_minute,
            valid_until_minute: (self.observed_minute / MINUTES_PER_DAY + 1) * MINUTES_PER_DAY,
            unit: unit.into(),
            unit_centimes: self.unit_centimes,
            price_index_bp: self.price_index_bp,
            allocated_stock_units: self.inventory,
            production_units_per_day: self.production,
            demand_units_per_day: self.demand,
            unmet_units_per_day: self.unmet,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeQuotes {
    index_bp: Option<i64>,
    // Same catalogue indices as the trade tape and native trade_catalogue.
    goods: Vec<Option<MarketQuoteSnapshot>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    minute: i64,
    nodes: BTreeMap<String, NodeQuotes>,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Archive(VecDeque<Publication>);

impl Archive {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn validate(&self, world: &InitialWorld) -> io::Result<()> {
        let now = world.clock.snapshot().total_minutes;
        let economy = &world.macro_economy;
        let size = economy.trade_catalogue().len();
        let mut last = -1;
        if self.is_empty() || self.0.len() > CAPACITY {
            return Err(invalid("invalid quote archive size"));
        }
        for frame in &self.0 {
            if frame.minute <= last || frame.minute > now || frame.nodes.keys().ne(economy.local.keys()) {
                return Err(invalid("invalid quote publication date or market"));
            }
            for node in frame.nodes.values() {
                if node.goods.len() != size
                    || node.goods.iter().flatten().any(|q| {
                        q.observed_minute != frame.minute
                            || q.unit_centimes <= 0
                            || [q.inventory, q.production, q.demand, q.unmet, q.volume.unwrap_or_default()]
                                .iter()
                                .any(|v| !v.is_finite() || *v < 0.)
                    })
                {
                    return Err(invalid("invalid market quote snapshot"));
                }
            }
            last = frame.minute;
        }
        Ok(())
    }

    pub(super) fn capture(
        &mut self,
        clock: GameClock,
        book: &MarketBook,
        economy: &MacroEconomy,
        ledger: &Ledger,
    ) {
        let minute = clock.snapshot().total_minutes;
        let previous = self.0.back();
        if previous.is_some_and(|p| p.minute >= minute) {
            return;
        }
        let day = clock.current_day();
        let nodes = book
            .nodes
            .par_iter()
            .map(|(center, node)| {
                let local = &economy.local[center];
                let prior = previous.and_then(|frame| frame.nodes.get(center));
                let budgets = economy.quote_budgets(&node.unit, ledger);
                let mut goods = vec![None; budgets.len()];
                let volumes = local.closed_volumes(day);
                for (id, q) in &node.quotes {
                    let i = economy.trade_index(id).expect("quoted catalogue good");
                    let price = q.unit_centimes;
                    let change_bp = prior.and_then(|p| p.goods[i]).map(|old| {
                        ((price - old.unit_centimes) as f64 * 10_000. / old.unit_centimes as f64).round() as i64
                    });
                    let amount = local.goods[id].price_ticks_at(price) / PRICE_SCALE;
                    goods[i] = Some(MarketQuoteSnapshot {
                        observed_minute: minute,
                        unit_centimes: price,
                        change_bp,
                        volume: volumes.as_ref().map(|_| 0.),
                        inventory: q.allocated_stock_units,
                        production: q.production_units_per_day,
                        demand: q.demand_units_per_day,
                        unmet: q.unmet_units_per_day,
                        price_index_bp: q.price_index_bp,
                        bid_funded: budgets[i] >= amount,
                    });
                }
                if let Some(rows) = volumes {
                    for (i, volume) in rows {
                        if let Some(q) = &mut goods[i] {
                            q.volume = Some(volume);
                        }
                    }
                }
                (center.clone(), NodeQuotes { index_bp: node.index, goods })
            })
            .collect();
        self.0.retain(|frame| {
            let age=(minute - frame.minute) / MINUTES_PER_DAY;
            age < 5 || (age < 63 && (frame.minute / MINUTES_PER_DAY) % 7 == 0)
        });
        if self.0.len() == CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(Publication { minute, nodes });
    }

    fn at(&self, cutoff: i64, source: &str) -> Option<&NodeQuotes> {
        self.0.iter().rev().find(|frame| frame.minute <= cutoff)?.nodes.get(source)
    }
}

impl InitialWorld {
    /// Publish after opening or a successful close. Intraday delivery uses GameClock at read time.
    pub(super) fn sync_market_quotes(&mut self) {
        let selected = self.administrative_state.commodity_id().map(str::to_owned);
        self.publish_market_status(selected.as_deref(), true);
    }

    /// Resolve a place to its catchment, including markets without a named city.
    pub fn market_center_at(&self, place: &str) -> Option<String> {
        let unit = self.market_unit_at(place)?;
        Some(self.stock_center(unit, place))
    }

    pub fn market_quote_delay_minutes(&self, observer: &str, source: &str) -> Option<i64> {
        self.quote_delay(observer, source, None, false)
    }

    fn quote_delay(&self, observer: &str, source: &str, district_book: Option<&MarketBook>, reading: bool) -> Option<i64> {
        let point = |center: &str| {
            let market = self.macro_economy.local.get(center)?;
            if let Some(place) = center.strip_prefix("market:center:") {
                return self.place_coordinates(place);
            }
            // The virtual area station often has no coordinates. Only the
            // administrative reader may route its mail via a domestic center.
            self.transport.network().area_node(&market.unit).and_then(|p| self.place_coordinates(p))
                .or_else(|| district_book?.main_centers(center)
                    .find_map(|id| self.place_coordinates(id.strip_prefix("market:center:")?)))
        };
        if observer == source {
            return self.macro_economy.local.get(source).map(|_| 0);
        }
        let a=point(observer)?;
        let b=point(source)?;
        if let Some(result)=self.civil_wire_delay((&self.macro_economy.local.get(observer)?.unit,a),
                (&self.macro_economy.local.get(source)?.unit,b), reading) {return result;}
        let km = distance_km(a, b);
        km.is_finite().then(|| ((km / KM_PER_HOUR).ceil() as i64).max(1) * MINUTES_PER_HOUR)
    }

    /// A civil exchange sheet for speculative foreign orders. None means the
    /// pair is outside this backbone; an empty sheet means no close has arrived.
    pub(super) fn civil_market_sheet(&self, observer: &str, source: &str) -> Option<&[Option<MarketQuoteSnapshot>]> {
        let point=|center:&str| {
            let unit=self.macro_economy.local.get(center)?.unit.as_str();
            let place=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(unit))?;
            Some((unit,self.place_coordinates(place)?))
        };
        let delay=self.civil_wire_delay(point(observer)?,point(source)?,true)?;
        Some(delay.and_then(|d|self.market_quotes.at(self.clock.snapshot().total_minutes-d,source))
            .map_or(&[],|p|p.goods.as_slice()))
    }

    fn delivered(&self, observer: &str, source: &str) -> Option<&NodeQuotes> {
        let delay = self.quote_delay(observer, source, None, true)?;
        self.market_quotes.at(self.clock.snapshot().total_minutes - delay, source)
    }

    /// All goods on this sheet arrived via the same wire or postal trip.
    pub(super) fn delivered_sheet(&self, observer: &str, source: &str) -> Option<&[Option<MarketQuoteSnapshot>]> {
        Some(&self.delivered(observer, source)?.goods)
    }

    pub(super) fn delivered_shortage(&self, observer: &str, source: &str) -> Option<bool> {
        let mut quotes = self.delivered(observer, source)?.goods.iter().flatten().peekable();
        quotes.peek()?;
        Some(quotes.any(|q| q.unmet > 0.))
    }

    /// Only already-published sessions can change this reading before the next close.
    pub(super) fn next_quote_receipt(&self, delay: i64) -> Option<i64> {
        let now = self.clock.snapshot().total_minutes;
        self.market_quotes.0.iter().map(|frame| frame.minute + delay).find(|&at| at > now)
    }

    /// For an exchange or other authorized observer. Both arguments are market IDs.
    pub fn market_quote_snapshot(&self, observer: &str, source: &str, good: &str) -> Option<&MarketQuoteSnapshot> {
        let i = self.macro_economy.trade_index(good)?;
        self.delivered(observer, source)?.goods[i].as_ref()
    }

    pub(super) fn player_quote_center(&self) -> Option<String> {
        self.market_center_at(self.player_current_place()?)
    }

    pub(super) fn district_price_index(&self, book: &MarketBook, market: &str) -> Option<i64> {
        let observer = self.player_quote_center()?;
        let now = self.clock.snapshot().total_minutes;
        let delivered = |id: &str| {
            let delay = self.quote_delay(&observer, id, Some(book), true)?;
            self.market_quotes.at(now - delay, id)?.index_bp
        };
        delivered(market).or_else(|| {
            if self.market_quotes.at(now, market)?.index_bp.is_some() { return None; }
            book.main_centers(market).find_map(delivered)
        })
    }

    pub(super) fn district_quote_snapshot<'a>(
        &'a self, book: &'a MarketBook, observer: &str, market: &'a str, good: &str,
    ) -> Option<(&'a str, &'a MarketQuoteSnapshot)> {
        let i = self.macro_economy.trade_index(good)?;
        let now = self.clock.snapshot().total_minutes;
        let delivered = |id: &'a str| {
            let delay = self.quote_delay(observer, id, Some(book), true)?;
            Some((id, self.market_quotes.at(now - delay, id)?.goods[i].as_ref()?))
        };
        delivered(market).or_else(|| {
            // A genuine city report may still be in transit.
            if market.starts_with("market:center:") && self.market_quotes.at(now, market)?.goods[i].is_some() {
                return None;
            }
            book.main_centers(market).find_map(delivered)
        })
    }

    /// The same source selection as the trading opportunities list.
    pub fn player_market_quote(&self, unit: &str, good: &str) -> Option<&MarketQuoteSnapshot> {
        if !self.can_read_polity_record(unit) {
            return None;
        }
        let observer = self.player_quote_center()?;
        if self.market_unit_for_person(&self.player) == Some(unit) {
            return self.market_quote_snapshot(&observer, &observer, good);
        }
        self.macro_economy.markets().get(unit)?;
        let source = self.stock_center(unit, self.transport.network().area_node(unit)?);
        self.market_quote_snapshot(&observer, &source, good)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use crate::formal_macro::MarketScope;
    use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};

    #[test]
    fn quote_publication_and_delivery() -> io::Result<()> {
        let bootstrap = match std::env::var_os("WWO_FORMAL_MAP_DATA") {
            Some(path) => WorldBootstrap::load_from(std::path::Path::new(&path))?,
            None => WorldBootstrap::load()?,
        };
        let mut world = bootstrap.create_at_with_prologue(
            "british_isles_1900",
            "place:london",
            Prologue {
                age: 20,
                family: Family::Ordinary,
                education: Education::ReadingLessons,
                youth: Youth::Labor,
                temperament: Temperament::Practice,
            },
            None,
        )?;
        let london = world.market_center_at("place:london").unwrap();
        let ny = world.market_center_at("place:new_york").unwrap();
        let tokyo = world.market_center_at("place:tokyo").unwrap();
        let delay = world.market_quote_delay_minutes(&london, &ny).unwrap();
        let longer = world.market_quote_delay_minutes(&london, &tokyo).unwrap();
        eprintln!("observer={london} source={ny} minutes={delay} source={tokyo} minutes={longer}");
        assert!(delay > 0 && delay < MINUTES_PER_DAY && longer > MINUTES_PER_DAY);
        let good = "coal";
        let read =
            |w: &InitialWorld, from: &str, source: &str| w.market_quote_snapshot(from, source, good).copied();
        let original = read(&world, &ny, &ny).unwrap();
        world.select_administrative_commodity(good);
        let district = world.administrative_opening.places.get("place:new_york").copied();
        if let Some(id) = district {
            assert!(world.administrative_market_quote(id, good).is_none());
            assert!(world.administration().get(id).unwrap().market_quote.is_none());
        }
        assert_eq!((original.observed_minute, original.volume, original.change_bp), (0, None, None));
        assert!(read(&world, &london, &ny).is_none());
        assert!(read(&world, &london, "unknown").is_none());
        assert!(world.market_quote_snapshot(&london, &london, "unknown").is_none());
        world.advance_migrated_domains(delay - 1, &BTreeMap::new())?;
        assert!(read(&world, &london, &ny).is_none());
        world.advance_migrated_domains(1, &BTreeMap::new())?;
        assert_eq!(read(&world, &london, &ny), Some(original));
        if let Some(id) = district {
            assert_eq!(world.administrative_market_quote(id, good).unwrap().unit_centimes, original.unit_centimes);
            assert_eq!(world.administration().get(id).unwrap().market_quote.as_ref().unwrap().observed_minute, 0);
        }
        world.advance_migrated_domains(MINUTES_PER_DAY - delay, &BTreeMap::new())?;
        let closed = read(&world, &ny, &ny).unwrap();
        assert_eq!(closed.observed_minute, MINUTES_PER_DAY);
        let bars = world.macro_economy.daily_trades(MarketScope::Local(&ny), good);
        assert_eq!(closed.volume, Some(bars[0].1.map_or(0., |bar| bar.volume)));
        assert_eq!(
            closed.change_bp,
            Some(
                ((closed.unit_centimes - original.unit_centimes) as f64 * 10_000. / original.unit_centimes as f64)
                    .round() as i64
            )
        );
        assert_eq!(read(&world, &london, &ny), Some(original));
        assert!(read(&world, &london, &tokyo).is_none());
        let before = world.snapshot();
        let restored = bootstrap.restore_native(serde_json::from_value(before.clone())?)?;
        assert_eq!(read(&restored, &london, &ny), Some(original));
        assert_eq!(read(&restored, &ny, &ny), Some(closed));
        assert!(world.snapshot() == before);
        world.advance_migrated_domains(delay, &BTreeMap::new())?;
        assert_eq!(read(&world, &london, &ny), Some(closed));
        assert_eq!(read(&world, &london, &tokyo).unwrap().observed_minute, 0);
        Ok(())
    }

    #[test]
    fn quote_publication_is_read_only() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let mut world = bootstrap.create("british_isles_1900")?;
        let center = world.market_center_at("place:london").unwrap();
        let good = "coal";
        let published = *world.market_quote_snapshot(&center, &center, good).unwrap();
        let mut saved = world.snapshot();
        saved.as_object_mut().unwrap().remove("market_quotes");
        let legacy = bootstrap.restore_native(serde_json::from_value(saved)?)?;
        assert_eq!(legacy.market_quote_snapshot(&center, &center, good), Some(&published));
        let stock = if published.out_of_stock() { 1. } else { 0. };
        world.macro_economy.set_test_local_inventory(&center, good, stock);
        world.refresh_administrative_markets();
        assert_eq!(world.market_debug_local_quotes(&center)[good].inventory, stock);
        assert_eq!(world.market_quote_snapshot(&center, &center, good), Some(&published));
        world.market_quotes.0.back_mut().unwrap().minute = 1;
        assert!(world.market_quotes.validate(&world).is_err());
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn port_wire_window(&self, from:&str, to:&str)->Option<(String,i64,i64)> {
        let point=|place:&str| {
            if !self.transport.has_local_shipping(place) {return None;}
            let center=self.market_center_at(place)?;
            let unit=self.macro_economy.local.get(&center)?.unit.as_str();
            Some((center,(unit,self.place_coordinates(place)?)))
        };
        let (_,a)=point(from)?;
        let (source,b)=point(to)?;
        let (delay,since)=self.active_wire_window(a,b)?;
        Some((source,delay,since))
    }

    // Derive receipt time from the saved daily close. Never bridge a missing
    // publication, a repair, or the archive's much sparser weekly history.
    pub(super) fn port_wire_pair(&self, window:(String,i64,i64), good:&str)->Option<[MarketQuoteSnapshot;2]> {
        let (source,delay,since)=window;
        let now=self.clock.snapshot().total_minutes;
        let i=self.macro_economy.trade_index(good)?;
        let mut frames=self.market_quotes.0.iter().rev().filter(|f|f.minute<=now-delay);
        let mut next=|| {
            let f=frames.next()?;
            let q=f.nodes.get(&source)?.goods[i]?;
            (q.observed_minute==f.minute && f.minute>since && now-delay-f.minute<2*MINUTES_PER_DAY).then_some(q)
        };
        let latest=next()?;
        let prior=next()?;
        (latest.observed_minute-prior.observed_minute==MINUTES_PER_DAY).then_some([prior,latest])
    }
}
