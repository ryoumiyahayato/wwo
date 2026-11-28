use super::{InitialWorld, WorldBootstrap};
use crate::administrative::{AdminStateRecord, AdminStateTable, AdministrativeOpening, CommodityState, MarketStatus};
use std::{collections::{btree_map::Entry, BTreeMap}, io, path::Path, sync::Arc};

impl WorldBootstrap {
    pub fn open_administrative_map(&mut self, path: &Path) -> io::Result<()> {
        self.administrative_opening = Arc::new(AdministrativeOpening::open(path)?);
        Ok(())
    }
}

impl InitialWorld {
    pub fn administration(&self) -> &Arc<AdminStateTable> {
        &self.administrative_state
    }

    pub fn commit_administrative_records(&mut self, records: Vec<AdminStateRecord>) -> io::Result<()> {
        if !records.is_empty() {
            let merged = self.administrative_opening.merge(&self.administrative_state, records)?;
            self.administrative_state = Arc::new(merged);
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
        let mut candidates = BTreeMap::new();
        let network = self.transport.network();
        let economy = &self.macro_economy;
        for (unit, market) in economy.markets() {
            let Some(place) = network.area_node(unit) else { continue; };
            let Some(&id) = self.administrative_opening.places.get(place) else { continue; };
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

            // An ambiguous region does not inherit a quote from either market.
            match candidates.entry(id) {
                Entry::Vacant(entry) => { entry.insert(Some(MarketStatus { market_id: market.id.clone(), commodity })); }
                Entry::Occupied(mut entry) => { entry.insert(None); }
            }
        }
        let markets = candidates.into_iter().filter_map(|(id, status)| Some((id, status?))).collect();
        if self.administrative_markets != markets || self.administrative_state.commodity_id() != selected {
            Arc::make_mut(&mut self.administrative_state).update_markets(selected, &markets);
            self.administrative_markets = markets;
        }
    }
}
