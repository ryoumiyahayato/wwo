//! Exact released port profiles, kept independently of today's allocation inputs.
//!
//! efb7fc5974f0 predates national sharing; 623bfadcd72d has the 30-service
//! allocation; eee31a6a7d5c is #366's 58-service allocation. The frozen rows
//! preserve the complete profile and prototype flag, not a capacity tolerance.
use super::SegmentProfile;
use serde::Deserialize;
use std::{collections::BTreeSet, io};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(super) enum ProfileVersion {
    UnsplitNationalAccess,
    BeforeNamedRail,
    BeforeMaritimeFeeders,
    PrototypeMap,
    FormerPrototypeShippingDistance,
    UnsplitPorts,
    Ports30Services,
    Ports58Services,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct HistoricalProfile {
    pub version: ProfileVersion,
    pub profile: SegmentProfile,
    pub prototype_only: bool,
}

pub(super) fn port_profiles() -> io::Result<Vec<(String, HistoricalProfile)>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Archive {
        schema_version: u8,
        field_order: Vec<String>,
        versions: Vec<Version>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Version {
        source_commit: String,
        profiles: Vec<(String, u32, u32, u32, u32, bool)>,
    }
    let archive: Archive = serde_json::from_str(include_str!("port_profile_history.json"))?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid historical port profiles");
    if archive.schema_version != 1 || archive.field_order != [
        "segment_id", "travel_minutes", "cost_units", "capacity_units", "risk_points", "prototype_only",
    ] {
        return Err(invalid());
    }
    let mut versions = BTreeSet::new();
    let mut records = BTreeSet::new();
    let mut result = Vec::new();
    for snapshot in archive.versions {
        let version = match snapshot.source_commit.as_str() {
            "efb7fc5974f04dd8cb436059d9b23cba4cd9ab2e" => ProfileVersion::UnsplitPorts,
            "623bfadcd72dcf8e242367cb7213d03968d080cf" => ProfileVersion::Ports30Services,
            "eee31a6a7d5c9f09c5df1c29a4b19581ea27e04d" => ProfileVersion::Ports58Services,
            _ => return Err(invalid()),
        };
        if !versions.insert(version) || snapshot.profiles.is_empty() {
            return Err(invalid());
        }
        for (id, travel_minutes, cost_units, capacity_units, risk_points, prototype_only) in snapshot.profiles {
            if !id.starts_with("transfer:") || travel_minutes == 0 || capacity_units == 0
                || !records.insert((version, id.clone()))
            {
                return Err(invalid());
            }
            result.push((id, HistoricalProfile {
                version,
                profile: SegmentProfile { travel_minutes, cost_units, capacity_units, risk_points },
                prototype_only,
            }));
        }
    }
    if versions.len() != 3 { return Err(invalid()); }
    Ok(result)
}
