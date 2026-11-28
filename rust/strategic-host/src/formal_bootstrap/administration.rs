use super::InitialWorld;
use crate::administrative::{AdminId, AdminStateRecord, AdminStateTable, CommodityState, MarketStatus};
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

        let economy = &self.macro_economy;
        let mut market_status_by_unit = BTreeMap::new();
        let markets = bindings.into_iter().filter_map(|(id, unit)| {
            let unit = unit?;
            let status = market_status_by_unit.entry(unit).or_insert_with(|| {
                let market = economy.markets().get(unit)?;
                let commodity = selected.map_or(CommodityState::Unselected, |good| {
                    let commodity_id = good.to_owned();
                    let Some(row) = market.commodities.get(good) else {
                        return CommodityState::NoCoverage { commodity_id };
                    };
                    let quantity = ((row.inventory * 1000.).floor() as i64).min(1000);
                    if quantity > 0 && economy.quote(unit, good, quantity).is_ok() {
                        CommodityState::Quoted { commodity_id, quote_ref: format!("{}:{good}", market.id) }
                    } else {
                        CommodityState::NoQuote { commodity_id }
                    }
                });
                Some(Arc::new(MarketStatus { market_id: market.id.clone(), commodity }))
            });
            Some((id, Arc::clone(status.as_ref()?)))
        }).collect();
        let previous = self.administrative_markets.as_ref();
        if previous != Some(&markets) || self.administrative_state.commodity_id() != selected {
            Arc::make_mut(&mut self.administrative_state).update_markets(selected, previous, &markets);
            self.administrative_markets = Some(markets);
        }
    }
}
