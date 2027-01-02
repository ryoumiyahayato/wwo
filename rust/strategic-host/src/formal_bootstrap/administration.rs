use super::InitialWorld;
use crate::administrative::{
    AdminStateTable, CommodityState, MarketStatus,
};
use std::{collections::BTreeMap, sync::Arc};

mod markets;
pub use markets::CommercialMarketSite;
pub(in crate::formal_bootstrap) use markets::MarketBook;

pub use markets::MarketPopulation;

impl InitialWorld {
    pub(crate) fn stock_center(&self, unit: &str, place: &str) -> String {
        let domestic = &self.macro_economy.markets()[unit].id;
        let opening;
        let book = if let Some(book) = self.administrative_market_book() { book }
            else { opening = MarketBook::open(self); &opening };
        let direct = format!("market:center:{place}");
        if self.economic_opening.rangoon_opening() {
            if let Some(center) = markets::burma_stock_market(unit, place)
                .filter(|&center| book.nodes.get(center).is_some_and(|n| n.unit == unit)) {
                return center.to_owned();
            }
        }
        if place.starts_with("hub:") && (self.transport.network().market_capital(unit) == Some(place)
            || self.economic_opening.black_sea_opening() && place == markets::BATUM_HUB
            || self.economic_opening.chemnitz_opening() && place == markets::CHEMNITZ_HUB
            || self.economic_opening.industry_works() && place == markets::BRANDAN_HUB
            || self.economic_opening.industry_assam() && place == crate::formal_macro::assam::STILL
            || self.economic_opening.industry_amazon() && crate::formal_macro::AMAZON_MARKETS.iter()
                .any(|row| row.2 == direct)
            || self.economic_opening.donbas_rail() && matches!(place, markets::KHARKOV | markets::YUZOVKA))
            && book.nodes.get(&direct).is_some_and(|n| n.unit == unit) {
            return direct;
        }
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

    // A batch can follow a diplomatic review. Refresh route access once,
    // without publishing a new market report or snapshotting the shelves.
    pub(super) fn prepare_retail_policy(&mut self) {
        if let Some(mut book) = self.administrative_market_book.take() {
            book.prepare_retail_policy(self);
            self.administrative_market_book = Some(book);
        }
    }

    pub(crate) fn bulk_retail_floor(&self, center: &str, good: &str) -> Option<i64> {
        self.administrative_market_book()?.bulk_retail_floor(self, center, good)
    }

    pub(crate) fn retail_quote_at(&self, unit: &str, center: &str, good: &str, quantity: i64) -> std::io::Result<crate::formal_macro::RetailQuote> {
        super::step::observe_retail(|| {
            let price = self.local_market_quote(unit, center, good)?.unit_centimes;
            self.macro_economy.retail_quote(unit, center, good, quantity, price)
        })
    }

    pub(crate) fn freight_bid_at(&self, unit: &str, center: &str, good: &str, quantity: i64) -> std::io::Result<crate::formal_macro::FreightBid> {
        let price = self.local_market_quote(unit, center, good)?.unit_centimes;
        self.macro_economy.freight_bid(unit, center, good, quantity, price)
    }

    /// Opening service tier of a physical city. National aggregates have no radius.
    pub fn market_tier(&self, center: &str) -> Option<u8> {
        self.macro_economy.local.get(center)?;
        markets::market_tier(center)
    }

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
        self.publish_market_status(Some(commodity), false);
    }

    pub fn refresh_administrative_markets(&mut self) {
        let commodity = self.administrative_state.commodity_id().map(str::to_owned);
        self.publish_market_status(commodity.as_deref(), false);
    }

    pub fn administrative_markets_cached(&self) -> bool {
        self.administrative_market_book.is_some()
    }

    pub(super) fn administrative_market_book(&self) -> Option<&MarketBook> {
        self.administrative_market_book.as_ref()
    }

    pub(super) fn publish_market_status(&mut self, selected: Option<&str>, capture: bool) {
        let view = selected.and_then(|_| self.player_quote_center())
            .map(|observer| (observer, self.clock.snapshot().total_minutes / super::MINUTES_PER_HOUR));
        let mut book = self
            .administrative_market_book
            .take()
            .unwrap_or_else(|| MarketBook::open(self));
        if self.macro_economy.local.is_empty() {
            book.collect_population(self);
            let seeds = book.nodes.iter().map(|(id,n)| (id.as_str(), n.unit.as_str(), n.population.residents));
            self.macro_economy.open_local(seeds);
            for (id, node) in &book.nodes {
                let latitude = id.strip_prefix("market:center:")
                    .or_else(|| self.transport.network().area_node(&node.unit))
                    .and_then(|place| markets::market_coordinates(self, place)).map(|point| point[1])
                    .or_else(|| {
                        let districts = &node.resources.districts;
                        (!districts.is_empty()).then(|| districts.iter().map(|d| d.point[1]).sum::<f64>()
                            / districts.len() as f64)
                    });
                let pop = &node.population;
                let local = self.macro_economy.local.get_mut(id).unwrap();
                let mut houses = crate::formal_macro::housing::HousingBook::default();
                for (&d,&people) in &pop.district_residents {
                    let urban=pop.district_urban_residents.get(&d).copied().unwrap_or(0);
                    houses.districts.insert(d,crate::formal_macro::housing::Houses::opening(people,urban));
                }
                local.housing=Some(houses);
                let store = local.warehouse.as_mut().unwrap();
                store.set_site(latitude);
                store.set_shares(pop.classes.map(|n| n as f64 / pop.residents.max(1) as f64));
            }
            if self.macro_economy.last_settlement_hour() == 0 {
                book.refresh(self);
                for (id,node) in &book.nodes {
                    let stock = &mut self.macro_economy.local.get_mut(id).unwrap().goods;
                    for (good,quote) in &node.quotes { stock.get_mut(good).unwrap().price_centimes = quote.unit_centimes; }
                }
            }
        }
        let changed = book.refresh(self);
        if capture {
            super::step::mark("before_quotes");
            self.market_quotes.capture(self.clock, &book, &self.macro_economy, &self.ledger);
            super::step::mark("quote_snapshots");
        }
        // A close can change welfare, war pressure or a dated security
        // measure after the last stock update. Market prices alone cannot
        // invalidate those district rows. Publish the final daily state even
        // when the map is closed and no commodity has been selected.
        if capture || changed || view != book.quote_view
            || self.administrative_state.commodity_id() != selected
            || self.administrative_markets.is_none()
        {
            book.quote_view = view;
            let start = std::time::Instant::now();
            self.publish_market_rows(selected, &book);
            super::step::detail_since("markets.rows", start);
        }
        self.administrative_market_book = Some(book);
    }

    fn publish_market_rows(&mut self, selected: Option<&str>, book: &MarketBook) {
        use rayon::prelude::*;
        // Only the selected good is projected. Keep the simulation's price index independent.
        let mut quotes = BTreeMap::new();
        if let (Some(good), Some((observer, _))) = (selected, &book.quote_view) {
            if let Some((_, _, unit)) = self.macro_economy.commodity_info(good) {
                for (center, node) in &book.nodes {
                    if !book.readable.contains(&node.unit) { continue; }
                    if let Some((source, q)) = self.district_quote_snapshot(book, observer, center, good) {
                        quotes.insert(center, (source, Arc::new(q.district(unit))));
                    }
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
                let report = quotes.get(market_id);
                let commodity = match (selected, report) {
                    (None, _) => CommodityState::Unselected,
                    (Some(good), Some((source, _))) => CommodityState::Quoted {
                        commodity_id: good.into(),
                        quote_ref: format!("{source}:{good}"),
                    },
                    (Some(good), None) if book.readable.contains(&node.unit) => CommodityState::NoQuote {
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
                        quote_expired: false, // Last delivered observation, never an executable offer.
                        market_id: market_id.clone(),
                        commodity,
                        observation: None,
                        quote: report.map(|(_, quote)| Arc::clone(quote)),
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
}
