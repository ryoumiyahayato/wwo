use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, num::NonZeroU16, path::Path, sync::Arc};

pub const REGIONAL_MAP_RELEASE: &str = "regional-2026-11-14";

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct AdminId(NonZeroU16);

impl AdminId {
    pub fn from_pixel(value: u16) -> Option<Self> {
        NonZeroU16::new(value).map(Self)
    }

    pub fn index(self) -> usize {
        usize::from(self.0.get())
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdminState {
    pub legal_polity_id: Option<String>,
    pub controlling_government_org_id: Option<String>,
    pub occupation: Occupation,
    pub market_id: Option<String>,
    pub commodity: CommodityState,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Occupation {
    #[default]
    Unknown,
    Unoccupied,
    Occupied,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommodityState {
    #[default]
    Unselected,
    NoCoverage {
        commodity_id: String,
    },
    NoQuote {
        commodity_id: String,
    },
    Quoted {
        commodity_id: String,
        quote_ref: String,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdminStateRecord {
    pub admin_id: AdminId,
    pub region_id: String,
    pub state: AdminState,
}

#[derive(Clone, Default)]
pub struct AdminStateTable {
    rows: Vec<Option<Arc<AdminState>>>,
    commodity_id: Option<String>,
}

#[derive(Default)]
pub(crate) struct AdministrativeOpening {
    regions: BTreeMap<AdminId, String>,
    pub(crate) places: BTreeMap<String, AdminId>,
    pub(crate) initial: Arc<AdminStateTable>,
}

#[derive(PartialEq)]
pub(crate) struct MarketStatus {
    pub(crate) market_id: String,
    pub(crate) commodity: CommodityState,
}

impl AdministrativeOpening {
    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        #[derive(Deserialize)]
        struct Region {
            id: String,
            admin_id: Option<AdminId>,
        }

        #[derive(Deserialize)]
        struct Asset {
            admin: Vec<Region>,
            #[serde(default)]
            admin_id_registry: BTreeMap<String, AdminId>,
            #[serde(default)]
            admin_state: Vec<AdminStateRecord>,
            #[serde(default)]
            administrative_places: BTreeMap<String, AdminId>,
        }

        let file: Asset = serde_json::from_slice(&fs::read(path)?)?;
        let mut regions = BTreeMap::new();
        for (name, id) in file.admin_id_registry {
            if regions.insert(id, name).is_some() { return Err(invalid_state(id)); }
        }
        let mut active = BTreeMap::new();
        for row in file.admin {
            let Some(id) = row.admin_id else { continue; };
            if regions.entry(id).or_insert_with(|| row.id.clone()).as_str() != row.id.as_str()
                || active.insert(id, row.id).is_some()
            { return Err(invalid_state(id)); }
        }
        if let Some(id) = file.administrative_places.values().find(|id| !active.contains_key(*id)) {
            return Err(invalid_state(*id));
        }
        let size = regions.last_key_value().map_or(0, |(id, _)| id.index() + 1);
        let initial = AdminStateTable::from_records(file.admin_state, size,
            |id, region| active.get(&id).is_some_and(|name| name == region))?;
        Ok(Self { regions, places: file.administrative_places, initial: Arc::new(initial) })
    }

    pub(crate) fn merge(&self, current: &AdminStateTable, records: Vec<AdminStateRecord>) -> io::Result<AdminStateTable> {
        let size = self.regions.last_key_value().map_or(0, |(id, _)| id.index() + 1);
        let mut pending = AdminStateTable::from_records(records, size,
            |id, region| self.regions.get(&id).is_some_and(|name| name == region))?;
        let records = self.regions.iter().filter_map(|(&id, region_id)| {
            let state = pending.rows.get_mut(id.index()).and_then(Option::take)
                .map(Arc::unwrap_or_clone)
                .or_else(|| current.get(id).cloned())?;
            Some(AdminStateRecord { admin_id: id, region_id: region_id.clone(), state })
        }).collect();
        AdminStateTable::from_records(records, size, |_, _| true)
    }

    pub(crate) fn records(&self, table: &AdminStateTable) -> Vec<AdminStateRecord> {
        self.regions.iter().filter_map(|(&id, region_id)| Some(AdminStateRecord {
            admin_id: id, region_id: region_id.clone(), state: table.get(id)?.clone(),
        })).collect()
    }
}

impl AdminStateTable {
    pub fn from_records(
        records: Vec<AdminStateRecord>,
        size: usize,
        is_registered: impl Fn(AdminId, &str) -> bool,
    ) -> io::Result<Self> {
        if records.is_empty() {
            return Ok(Self::default());
        }
        let mut rows: Vec<_> = std::iter::repeat_with(|| None).take(size).collect();
        let mut commodity_id = None;
        for AdminStateRecord {
            admin_id,
            region_id,
            state,
        } in records
        {
            let Some(row) = rows.get_mut(admin_id.index()).filter(|row| row.is_none()) else {
                return Err(invalid_state(admin_id));
            };
            if !is_registered(admin_id, &region_id) || !state.valid_references() {
                return Err(invalid_state(admin_id));
            }
            if let Some(selected) = state.commodity.id() {
                if commodity_id.get_or_insert_with(|| selected.to_owned()).as_str() != selected {
                    return Err(invalid_state(admin_id));
                }
            }
            *row = Some(Arc::new(state));
        }
        Ok(Self { rows, commodity_id })
    }

    pub fn get(&self, id: AdminId) -> Option<&AdminState> {
        self.rows.get(id.index())?.as_deref()
    }

    pub fn commodity_id(&self) -> Option<&str> {
        self.commodity_id.as_deref()
    }

    pub fn is_empty(&self) -> bool { self.rows.is_empty() }

    pub(crate) fn update_markets(
        &mut self,
        commodity: Option<&str>,
        previous: Option<&BTreeMap<AdminId, Arc<MarketStatus>>>,
        markets: &BTreeMap<AdminId, Arc<MarketStatus>>,
    ) {
        if let Some(previous) = previous.filter(|_| self.commodity_id() == commodity) {
            for (&id, market) in markets {
                if previous.get(&id) != Some(market) {
                    self.update_market_row(id, commodity, Some(market.as_ref()));
                }
            }
            for &id in previous.keys() {
                if !markets.contains_key(&id) {
                    self.update_market_row(id, commodity, None);
                }
            }
            return;
        }

        // A new commodity or a restored table can change even rows without a market.
        self.commodity_id = commodity.map(str::to_owned);
        for (index, state) in self.rows.iter_mut().enumerate() {
            let Some(state) = state else { continue; };
            let market = AdminId::from_pixel(index as u16).and_then(|id| markets.get(&id));
            Self::set_market(state, commodity, market.map(Arc::as_ref));
        }
    }

    fn update_market_row(&mut self, id: AdminId, commodity: Option<&str>, market: Option<&MarketStatus>) {
        if let Some(state) = self.rows.get_mut(id.index()).and_then(Option::as_mut) {
            Self::set_market(state, commodity, market);
        }
    }

    fn set_market(state: &mut Arc<AdminState>, commodity: Option<&str>, market: Option<&MarketStatus>) {
        let same_commodity = match market {
            Some(market) => state.commodity == market.commodity,
            None => match (&state.commodity, commodity) {
                (CommodityState::Unselected, None) => true,
                (CommodityState::NoCoverage { commodity_id }, Some(id)) => commodity_id == id,
                _ => false,
            },
        };
        if state.market_id.as_deref() == market.map(|market| market.market_id.as_str()) && same_commodity {
            return;
        }

        let state = Arc::make_mut(state);
        state.market_id = market.map(|market| market.market_id.clone());
        state.commodity = market.map(|market| market.commodity.clone()).unwrap_or_else(|| {
            commodity.map_or(CommodityState::Unselected, |id| CommodityState::NoCoverage { commodity_id: id.to_owned() })
        });
    }
}

impl CommodityState {
    fn id(&self) -> Option<&str> {
        match self {
            Self::Unselected => None,
            Self::NoCoverage { commodity_id } | Self::NoQuote { commodity_id }
                | Self::Quoted { commodity_id, .. } => Some(commodity_id),
        }
    }
}

impl AdminState {
    fn valid_references(&self) -> bool {
        [
            &self.legal_polity_id,
            &self.controlling_government_org_id,
            &self.market_id,
        ]
        .into_iter()
        .flatten()
        .all(|id| !id.trim().is_empty())
            && match &self.commodity {
                CommodityState::Unselected => true,
                CommodityState::NoCoverage { commodity_id }
                | CommodityState::NoQuote { commodity_id } => !commodity_id.trim().is_empty(),
                CommodityState::Quoted {
                    commodity_id,
                    quote_ref,
                } => {
                    self.market_id.is_some()
                        && !commodity_id.trim().is_empty()
                        && !quote_ref.trim().is_empty()
                }
            }
    }
}

fn invalid_state(id: AdminId) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("invalid administrative state for ID {}", id.index()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_admin_state_uses_full_ids_and_rejects_invalid_rows() {
        let id = AdminId::from_pixel(257).unwrap();
        let record = |admin_id, region_id: &str| AdminStateRecord {
            admin_id,
            region_id: region_id.to_owned(),
            state: AdminState::default(),
        };
        let build = |rows| {
            AdminStateTable::from_records(rows, 258, |candidate, region| {
                candidate == id && region == "test_area"
            })
        };
        let table = build(vec![record(id, "test_area")]).unwrap();

        assert_eq!(table.get(id).unwrap().occupation, Occupation::Unknown);
        assert!(table.get(AdminId::from_pixel(1).unwrap()).is_none());
        assert!(AdminId::from_pixel(0).is_none());
        assert!(build(vec![record(id, "test_area"), record(id, "test_area")]).is_err());
        assert!(build(vec![record(id, "different_area")]).is_err());
        assert!(build(vec![record(AdminId::from_pixel(256).unwrap(), "test_area")]).is_err());
    }

    #[test]
    fn removing_market_coverage_clears_the_market_and_quote() {
        let id = AdminId::from_pixel(257).unwrap();
        let unbound = AdminId::from_pixel(1).unwrap();
        let mut table = AdminStateTable::from_records(
            vec![
                AdminStateRecord {
                    admin_id: id,
                    region_id: "test_area".into(),
                    state: AdminState {
                        legal_polity_id: Some("polity".into()),
                        ..AdminState::default()
                    },
                },
                AdminStateRecord {
                    admin_id: unbound,
                    region_id: "unbound_area".into(),
                    state: AdminState::default(),
                },
            ],
            258,
            |_, _| true,
        )
        .unwrap();
        let quoted = CommodityState::Quoted {
            commodity_id: "bread".into(),
            quote_ref: "market:test:bread".into(),
        };
        let markets = BTreeMap::from([(
            id,
            Arc::new(MarketStatus {
                market_id: "market:test".into(),
                commodity: quoted.clone(),
            }),
        )]);
        table.update_markets(Some("bread"), None, &markets);
        assert_eq!(table.get(id).unwrap().commodity, quoted);
        assert_eq!(table.get(id).unwrap().market_id.as_deref(), Some("market:test"));

        let previous = table.clone();
        let no_quote = CommodityState::NoQuote { commodity_id: "bread".into() };
        let updated = BTreeMap::from([(
            id,
            Arc::new(MarketStatus { market_id: "market:test".into(), commodity: no_quote.clone() }),
        )]);
        table.update_markets(Some("bread"), Some(&markets), &updated);
        assert_eq!(table.get(id).unwrap().commodity, no_quote);
        assert_eq!(table.get(id).unwrap().market_id.as_deref(), Some("market:test"));

        table.update_markets(Some("bread"), Some(&updated), &BTreeMap::new());
        let state = table.get(id).unwrap();
        assert_eq!(state.market_id, None);
        assert_eq!(state.commodity, CommodityState::NoCoverage { commodity_id: "bread".into() });
        assert_eq!(state.legal_polity_id.as_deref(), Some("polity"));
        assert_eq!(previous.get(id).unwrap().commodity, quoted);
        assert!(std::ptr::eq(table.get(unbound).unwrap(), previous.get(unbound).unwrap()));
    }
}
