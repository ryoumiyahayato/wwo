use super::InitialWorld;
use crate::administrative::{
    AdminStateRecord, AdminStateTable, CommodityState, MarketObservation, MarketQuote,
    MarketStatus, MarketTerms,
};
use std::{collections::BTreeMap, io, sync::Arc};

mod markets;
pub(in crate::formal_bootstrap) use markets::MarketBook;
pub use markets::MarketPopulation;

impl InitialWorld {
    pub fn administration(&self) -> &Arc<AdminStateTable> {
        &self.administrative_state
    }

    pub fn commit_administrative_records(
        &mut self,
        records: Vec<AdminStateRecord>,
    ) -> io::Result<()> {
        if !records.is_empty() {
            let merged = self
                .administrative_opening
                .merge(&self.administrative_state, records)?;
            self.administrative_state = Arc::new(merged);
            self.administrative_markets = None;
            self.administrative_market_book = None;
        }
        Ok(())
    }

    pub fn select_administrative_commodity(&mut self, commodity: &str) {
        self.publish_market_status(Some(commodity));
    }

    pub fn refresh_administrative_markets(&mut self) {
        let commodity = self.administrative_state.commodity_id().map(str::to_owned);
        self.publish_market_status(commodity.as_deref());
    }

    pub(super) fn administrative_market_book(&self) -> Option<&MarketBook> {
        self.administrative_market_book.as_ref()
    }

    fn publish_market_status(&mut self, selected: Option<&str>) {
        if self.administrative_opening.market_regions.is_empty()
            && self.administrative_state.is_empty()
        {
            return;
        }
        let mut book = self
            .administrative_market_book
            .take()
            .unwrap_or_else(|| MarketBook::open(self));
        if book.refresh(self)
            || self.administrative_state.commodity_id() != selected
            || self.administrative_markets.is_none()
        {
            self.publish_market_rows(selected, &book);
        }
        self.administrative_market_book = Some(book);
    }

    fn publish_market_rows(&mut self, selected: Option<&str>, book: &MarketBook) {
        let mut observations = BTreeMap::new();
        let previous = self.administrative_markets.as_ref();
        let markets = book
            .districts
            .iter()
            .map(|(&id, (market_id, scope))| {
                let node = &book.nodes[market_id];
                let readable = book.readable.contains(&node.unit);
                let quote = selected
                    .filter(|_| readable)
                    .and_then(|good| node.quotes.get(good))
                    .cloned();
                let observation = selected.filter(|_| readable).and_then(|good| {
                    observations
                        .entry(&node.unit)
                        .or_insert_with(|| self.aggregate_market_observation(&node.unit, good))
                        .clone()
                });
                let commodity = match (selected, observation.as_ref()) {
                    (None, _) => CommodityState::Unselected,
                    (Some(good), _) if quote.is_some() => CommodityState::Quoted {
                        commodity_id: good.into(),
                        quote_ref: format!("{market_id}:{good}"),
                    },
                    (Some(good), Some(observation))
                        if observation.terms.ask.is_some() || observation.terms.bid.is_some() =>
                    {
                        CommodityState::Quoted {
                            commodity_id: good.into(),
                            quote_ref: format!("{}:{good}", scope.domestic_market_id),
                        }
                    }
                    (Some(good), Some(_)) => CommodityState::NoQuote {
                        commodity_id: good.into(),
                    },
                    (Some(good), None) => CommodityState::NoCoverage {
                        commodity_id: good.into(),
                    },
                };
                (
                    id,
                    Arc::new(MarketStatus {
                        market_id: market_id.clone(),
                        commodity,
                        observation,
                        quote,
                        scope: Some(Arc::clone(scope)),
                        price_index_bp: node
                            .index
                            .or_else(|| book.domestic_prices.get(&node.unit).copied()),
                    }),
                )
            })
            .collect();
        if previous != Some(&markets) || self.administrative_state.commodity_id() != selected {
            Arc::make_mut(&mut self.administrative_state)
                .update_markets(selected, previous, &markets);
            self.administrative_markets = Some(markets);
        }
    }

    fn aggregate_market_observation(
        &self,
        unit: &str,
        good: &str,
    ) -> Option<Arc<MarketObservation>> {
        let economy = &self.macro_economy;
        let (_, _, name) = economy
            .commodity_info(good)
            .filter(|(_, _, name)| !name.is_empty())?;
        let row = economy.markets()[unit].commodities.get(good)?;
        let quantity_milli = ((row.inventory * 1000.).floor() as i64).min(1000);
        let ask = (quantity_milli > 0)
            .then(|| economy.quote(unit, good, quantity_milli).ok())
            .flatten()
            .map(|amount_centimes| MarketQuote {
                quantity_milli,
                unit_centimes: row.price_centimes,
                amount_centimes,
            });
        let bid = economy
            .freight_bid(unit, good, 1000)
            .ok()
            .filter(|&(_, amount)| economy.bid_budget(unit, good, &self.ledger) >= amount)
            .map(|(unit_centimes, amount_centimes)| MarketQuote {
                quantity_milli: 1000,
                unit_centimes,
                amount_centimes,
            });
        let last_settlement_hour = economy.last_settlement_hour();
        Some(Arc::new(MarketObservation {
            minute: self.clock().snapshot().total_minutes,
            terms: MarketTerms {
                unit: name.into(),
                stock_units: row.inventory,
                last_settlement_hour,
                unmet_units: (last_settlement_hour > 0).then_some(row.unmet),
                ask,
                bid,
            },
        }))
    }
}
