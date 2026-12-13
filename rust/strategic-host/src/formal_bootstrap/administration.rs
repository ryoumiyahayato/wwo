use super::InitialWorld;
use crate::administrative::{
    AdminStateTable, CommodityState, MarketObservation, MarketQuote,
    MarketStatus, MarketTerms,
};
use std::{collections::BTreeMap, sync::Arc};

mod markets;
pub(in crate::formal_bootstrap) use markets::MarketBook;
pub use markets::MarketPopulation;

impl InitialWorld {
    pub(crate) fn stock_center(&self, unit: &str, place: &str) -> String {
        let domestic = &self.macro_economy.markets()[unit].id;
        let opening;
        let book = if let Some(book) = self.administrative_market_book() { book }
            else { opening = MarketBook::open(self); &opening };
        self.administrative_opening.places.get(place).and_then(|id| book.districts.get(id))
            .map(|(id,_)| id).or_else(|| self.residence_unit_at(place).and_then(|p| book.pool_markets.get(p)))
            .filter(|id| book.nodes[*id].unit == unit).unwrap_or(domestic).clone()
    }

    pub(crate) fn local_market_quote(&self, unit: &str, center: &str, good: &str) -> std::io::Result<crate::administrative::DistrictMarketQuote> {
        let opening;
        let book = if let Some(book) = self.administrative_market_book() { book }
            else { opening = MarketBook::open(self); &opening };
        if book.nodes.get(center).is_none_or(|node| node.unit != unit) {
            return Err(crate::formal_save::invalid("该本地市场不属于当前市场辖区。"));
        }
        book.current_quote(self, center, good).ok_or_else(|| crate::formal_save::invalid("该本地市场没有有效商品报价。"))
    }

    pub(crate) fn retail_quote_at(&self, unit: &str, center: &str, good: &str, quantity: i64) -> std::io::Result<crate::formal_macro::RetailQuote> {
        let price = self.local_market_quote(unit, center, good)?.unit_centimes;
        self.macro_economy.retail_quote(unit, center, good, quantity, price)
    }

    pub(crate) fn freight_bid_at(&self, unit: &str, center: &str, good: &str, quantity: i64) -> std::io::Result<crate::formal_macro::FreightBid> {
        let price = self.local_market_quote(unit, center, good)?.unit_centimes;
        self.macro_economy.freight_bid(unit, center, good, quantity, price)
    }

    /// Read-only debug projection: local catchments are not domestic aggregates.
    /// Keep settlement, accounts and all mutable market state inside the model.
    pub fn observer_local_markets(&self) -> impl ExactSizeIterator<Item = (
        &str, &str, &BTreeMap<String, crate::formal_macro::CommodityState>,
    )> {
        self.macro_economy.local.iter()
            .map(|(center, row)| (center.as_str(), row.unit.as_str(), &row.goods))
    }

    pub fn administration(&self) -> &Arc<AdminStateTable> {
        &self.administrative_state
    }

    pub fn parcel_district(&self, parcel: &super::CityParcel) -> Option<crate::administrative::AdminId> {
        self.military_reserve_district(&parcel.city_id).ok()
    }

    pub fn select_administrative_commodity(&mut self, commodity: &str) {
        self.publish_market_status(Some(commodity));
    }

    pub fn refresh_administrative_markets(&mut self) {
        let commodity = self.administrative_state.commodity_id().map(str::to_owned);
        self.publish_market_status(commodity.as_deref());
    }

    pub fn administrative_markets_cached(&self) -> bool {
        self.administrative_market_book.is_some()
    }

    pub(super) fn administrative_market_book(&self) -> Option<&MarketBook> {
        self.administrative_market_book.as_ref()
    }

    fn publish_market_status(&mut self, selected: Option<&str>) {
        let mut book = self
            .administrative_market_book
            .take()
            .unwrap_or_else(|| MarketBook::open(self));
        if self.macro_economy.local.is_empty() {
            book.collect_population(self);
            let seeds = book.nodes.iter().map(|(id,n)| (id.as_str(), n.unit.as_str(), n.population.residents));
            self.macro_economy.open_local(seeds);
            if self.macro_economy.last_settlement_hour() == 0 {
                book.refresh(self);
                for (id,node) in &book.nodes {
                    let stock = &mut self.macro_economy.local.get_mut(id).unwrap().goods;
                    for (good,quote) in &node.quotes { stock.get_mut(good).unwrap().price_centimes = quote.unit_centimes; }
                }
            }
        }
        if book.refresh(self)
            || self.administrative_state.commodity_id() != selected
            || self.administrative_markets.is_none()
        {
            self.publish_market_rows(selected, &book);
        }
        self.administrative_market_book = Some(book);
    }

    fn publish_market_rows(&mut self, selected: Option<&str>, book: &MarketBook) {
        use rayon::prelude::*;
        let mut observations = BTreeMap::new();
        if let Some(good) = selected {
            for (market, _) in book.districts.values() {
                let unit = &book.nodes[market].unit;
                if book.readable.contains(unit) {
                    observations.entry(unit).or_insert_with(|| self.aggregate_market_observation(unit, good));
                }
            }
        }
        let previous = self.administrative_markets.as_ref();
        let crisis_effects = self.district_crisis_effects();
        let markets = book
            .districts
            .par_iter()
            .map(|(&id, (market_id, scope))| {
                let node = &book.nodes[market_id];
                let readable = book.readable.contains(&node.unit);
                let quote = selected
                    .filter(|_| readable)
                    .and_then(|good| node.quotes.get(good))
                    .cloned();
                let observation = observations.get(&node.unit).cloned().flatten();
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
                        unrest_bp: self.district_unrest_with_crises(id, self.macro_economy.local[market_id].unrest_bp(), crisis_effects(id).0),
                        quote_expired: quote.as_ref().is_some_and(|q| !q.valid_at(self.clock().snapshot().total_minutes)),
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
        drop(crisis_effects);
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
        // The national observation is a statistical benchmark, not an executable
        // offer at any particular delivery point.
        let bid = (economy.purchasable(good) && row.price_centimes > 0
            && economy.bid_budget(unit, good, &self.ledger) >= row.price_centimes)
            .then_some(MarketQuote {
                quantity_milli: 1000,
                unit_centimes: row.price_centimes,
                amount_centimes: row.price_centimes,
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
