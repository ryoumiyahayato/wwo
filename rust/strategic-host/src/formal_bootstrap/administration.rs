use super::InitialWorld;
use crate::administrative::{
    AdminId, AdminStateRecord, AdminStateTable, CommodityState, MarketObservation, MarketQuote,
    MarketStatus, MarketTerms,
};
use std::{collections::BTreeMap, io, sync::Arc};

impl InitialWorld {
    pub fn administration(&self) -> &Arc<AdminStateTable> {
        &self.administrative_state
    }

    pub fn commit_administrative_records(&mut self, records: Vec<AdminStateRecord>) -> io::Result<()> {
        if !records.is_empty() {
            let merged = self.administrative_opening.merge(&self.administrative_state, records)?;
            self.administrative_state = Arc::new(merged);
            self.administrative_markets = None;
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

    fn publish_market_status(&mut self, selected: Option<&str>) {
        if self.administrative_opening.places.is_empty() && self.administrative_state.is_empty() { return; }
        let mut bindings = BTreeMap::<AdminId, Option<&str>>::new();
        for (place, &id) in &self.administrative_opening.places {
            let Some(unit) = self.market_unit_at(place) else { continue; };
            // Multiple locations can belong to the same market. Distinct markets leave the district ambiguous.
            let bound = bindings.entry(id).or_insert(Some(unit));
            if *bound != Some(unit) {
                *bound = None;
            }
        }

        let previous = self.administrative_markets.as_ref();
        let economy = &self.macro_economy;
        let minute = self.clock().snapshot().total_minutes;
        let last_settlement_hour = economy.last_settlement_hour();
        let catalogue_unit = selected.and_then(|good| economy.commodity_info(good))
            .map(|(_, _, unit)| unit).filter(|unit| !unit.is_empty());
        let mut market_status_by_unit = BTreeMap::new();
        let markets = bindings.into_iter().filter_map(|(id, unit)| {
            let unit = unit?;
            let status = market_status_by_unit.entry(unit).or_insert_with(|| {
                if !self.can_read_polity_record(unit) { return None; }
                let market = economy.markets().get(unit)?;
                let terms = selected.and_then(|good| {
                    let row = market.commodities.get(good)?;
                    let unit_name = catalogue_unit?;
                    let quantity_milli = ((row.inventory * 1000.).floor() as i64).min(1000);
                    let ask = if quantity_milli > 0 {
                        economy.quote(unit, good, quantity_milli).ok().map(|amount_centimes| MarketQuote {
                            quantity_milli, unit_centimes: row.price_centimes, amount_centimes,
                        })
                    } else {
                        None
                    };
                    let bid = economy.freight_bid(unit, good, 1000).ok()
                        .filter(|&(_, amount)| economy.bid_budget(unit, good, &self.ledger) >= amount)
                        .map(|(unit_centimes, amount_centimes)| MarketQuote {
                            quantity_milli: 1000, unit_centimes, amount_centimes,
                        });
                    Some(MarketTerms {
                        unit: unit_name.to_owned(), stock_units: row.inventory, last_settlement_hour,
                        unmet_units: (last_settlement_hour > 0).then_some(row.unmet), ask, bid,
                    })
                });
                let commodity = match (selected, terms.as_ref()) {
                    (None, _) => CommodityState::Unselected,
                    (Some(good), None) => CommodityState::NoCoverage { commodity_id: good.to_owned() },
                    (Some(good), Some(terms)) if terms.ask.is_some() || terms.bid.is_some() => CommodityState::Quoted {
                        commodity_id: good.to_owned(), quote_ref: format!("{}:{good}", market.id),
                    },
                    (Some(good), Some(_)) => CommodityState::NoQuote { commodity_id: good.to_owned() },
                };
                if let Some(prior) = previous.and_then(|rows| rows.get(&id)).filter(|prior| {
                    prior.market_id == market.id && prior.commodity == commodity
                        && prior.observation.as_ref().map(|reading| &reading.terms) == terms.as_ref()
                }) {
                    return Some(Arc::clone(prior));
                }
                let observation = terms.map(|terms| Arc::new(MarketObservation { minute, terms }));
                Some(Arc::new(MarketStatus { market_id: market.id.clone(), commodity, observation }))
            });
            Some((id, Arc::clone(status.as_ref()?)))
        }).collect();
        if previous != Some(&markets) || self.administrative_state.commodity_id() != selected {
            Arc::make_mut(&mut self.administrative_state).update_markets(selected, previous, &markets);
            self.administrative_markets = Some(markets);
        }
    }
}
