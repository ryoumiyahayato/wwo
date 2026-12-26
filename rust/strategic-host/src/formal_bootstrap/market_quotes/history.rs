//! Time series of already delivered publications. Never consult live prices,
//! order fills, or the observer's trade tape to fill a gap in these records.
use super::{InitialWorld, MarketQuoteSnapshot, MINUTES_PER_DAY};

impl InitialWorld {
    pub fn player_market_publications(&self, unit: &str, good: &str, window_days: u32)
        -> Vec<MarketQuoteSnapshot> {
        let Some((index, source, cutoff)) = self.player_publication_scope(unit, good) else {
            return Vec::new();
        };
        let from = self.clock().snapshot().total_minutes - i64::from(window_days) * MINUTES_PER_DAY;
        self.market_quotes.0.iter()
            .filter(|frame| (from..=cutoff).contains(&frame.minute))
            .filter_map(|frame| frame.nodes.get(&source)?.goods.get(index).copied().flatten())
            .collect()
    }

    // Derive the cutoff from the player's actual newest quote, including its
    // permission and transmission checks. Never substitute a different center.
    fn player_publication_scope(&self, unit: &str, good: &str) -> Option<(usize, String, i64)> {
        let latest = self.player_market_quote(unit, good)?;
        let source = if self.market_unit_for_person(&self.player) == Some(unit) {
            self.player_quote_center()?
        } else {
            self.stock_center(unit, self.transport.network().area_node(unit)?)
        };
        Some((self.macro_economy.trade_index(good)?, source, latest.observed_minute))
    }
}
