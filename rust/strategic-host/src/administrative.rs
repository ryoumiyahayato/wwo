use serde::Deserialize;
use std::{io, num::NonZeroU16};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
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

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AdminState {
    pub legal_polity_id: Option<String>,
    pub controlling_government_org_id: Option<String>,
    pub occupation: Occupation,
    pub market_id: Option<String>,
    pub commodity: CommodityState,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Occupation {
    #[default]
    Unknown,
    Unoccupied,
    Occupied,
}

#[derive(Clone, Debug, Default, Deserialize)]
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminStateRecord {
    pub admin_id: AdminId,
    pub region_id: String,
    pub state: AdminState,
}

#[derive(Clone, Default)]
pub struct AdminStateTable {
    rows: Vec<Option<AdminState>>,
    commodity_id: Option<String>,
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
            *row = Some(state);
        }
        Ok(Self { rows, commodity_id })
    }

    pub fn get(&self, id: AdminId) -> Option<&AdminState> {
        self.rows.get(id.index())?.as_ref()
    }

    pub fn commodity_id(&self) -> Option<&str> {
        self.commodity_id.as_deref()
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
    use crate::world::{AdministrativeIdDomain, AdministrativePixel, PoliticalIds};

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
    fn fixed_admin_raster_reads_full_width_and_keeps_legacy_ids_separate() {
        let fixed = PoliticalIds {
            bytes: vec![7, 0, 1, 1, 0, 0, 0, 0],
            admin_domain: AdministrativeIdDomain::FixedLevel2,
        };
        let legacy = PoliticalIds {
            bytes: vec![7, 0, 1, 0],
            admin_domain: AdministrativeIdDomain::HistoricalDisplay,
        };
        let mixed = PoliticalIds {
            bytes: vec![7, 0, 1, 0, 1, 1, 0, 0],
            admin_domain: AdministrativeIdDomain::HistoricalAndFixed,
        };
        let id = AdminId::from_pixel(257).unwrap();
        assert_eq!(fixed.at(0), (Some(6), AdministrativePixel::FixedLevel2(id)));
        assert_eq!(fixed.at(1), (None, AdministrativePixel::Unmapped));
        assert_eq!(mixed.at(0), fixed.at(0));
        assert_eq!(mixed.historical_at(0), legacy.at(0).1);
        assert_eq!(
            legacy.at(0),
            (Some(6), AdministrativePixel::HistoricalDisplay(0))
        );
    }
}
