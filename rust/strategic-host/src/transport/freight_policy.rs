//! Frozen conversion from the released abstract transport profiles to physical
//! freight. This is a scenario calibration, not a claim of historical tonnage.
//!
//! Wave 7-B's real day-365 probe found Philadelphia -> Boston's two 18-hour
//! access links sharing the national 110-point estimate across 12 links: 7 t
//! could not be booked within 28 queue-days although 1 t could. Even before
//! cargo/seat sharing, 110 concurrent points permit only 73.3 t/day through
//! two access legs; US observed household coal demand alone was 4,279 t/day.
//! 1,000 cargo tonnes per point restores the aggregate scale while retaining
//! the existing number of passenger seats and all real reservations.
//!
//! The source cost is explicitly per traversal in abstract units; maritime
//! costs are modeled days * 8, not a historical price per tonne. The same probe
//! priced Brazil's coal at ask 63 + freight 230 versus bid 177. The v1 tariff
//! converts an abstract per-leg rate to 25%, rounded up once per published
//! tonne rate (never a free positive-cost leg). Each lot still pays real cash.
//! Keep these v1 constants frozen: later recalibration needs another enum
//! variant so existing paid native plans retain their fare and capacity share.
use serde::{Deserialize, Serialize};

pub(super) const FREIGHT_TONNES_PER_CAPACITY_POINT_V1: u32 = 1_000;
pub(super) const FREIGHT_FARE_BASIS_POINTS_V1: u32 = 2_500;
const BASIS_POINTS: u64 = 10_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum FreightTerms {
    #[default]
    Legacy,
    Scenario1900V1,
}

impl FreightTerms {
    pub(super) const CURRENT: Self = Self::Scenario1900V1;

    pub(super) fn is_legacy(&self) -> bool { *self == Self::Legacy }

    pub(super) fn fare_per_load(self, abstract_rate: u32) -> u32 {
        match self {
            Self::Legacy => abstract_rate,
            Self::Scenario1900V1 => (u64::from(abstract_rate)
                * u64::from(FREIGHT_FARE_BASIS_POINTS_V1)).div_ceil(BASIS_POINTS) as u32,
        }
    }

    pub(super) fn profile_load_limit(self, points: u32) -> Option<u32> {
        match self {
            Self::Legacy => Some(points),
            Self::Scenario1900V1 => capacity_quanta(points),
        }
    }

    // A saved legacy tonne and a passenger seat each retain one original shared
    // point. A new freight tonne consumes one quantum. This is a scheduling
    // share, not a change to cargo mass, people, stock, price, or travel time.
    pub(super) fn shared_load(self, load: u32, seats: bool) -> Option<u32> {
        if seats || self == Self::Legacy { capacity_quanta(load) } else { Some(load) }
    }
}

pub(super) fn capacity_quanta(points: u32) -> Option<u32> {
    points.checked_mul(FREIGHT_TONNES_PER_CAPACITY_POINT_V1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_is_exact_bounded_and_keeps_positive_leg_charges() {
        assert_eq!(capacity_quanta(110), Some(110_000));
        assert_eq!(FreightTerms::Legacy.shared_load(7, false), Some(7_000));
        assert_eq!(FreightTerms::CURRENT.shared_load(7, false), Some(7));
        assert_eq!(FreightTerms::CURRENT.shared_load(7, true), Some(7_000));
        assert_eq!(FreightTerms::CURRENT.fare_per_load(7), 2);
        assert_eq!(FreightTerms::CURRENT.fare_per_load(112), 28);
        assert_eq!(FreightTerms::Legacy.fare_per_load(112), 112);
        assert_eq!(FreightTerms::CURRENT.fare_per_load(1), 1);
        assert_eq!(FreightTerms::CURRENT.fare_per_load(0), 0);
        assert_eq!(capacity_quanta(u32::MAX / FREIGHT_TONNES_PER_CAPACITY_POINT_V1),
            Some((u32::MAX / FREIGHT_TONNES_PER_CAPACITY_POINT_V1) * FREIGHT_TONNES_PER_CAPACITY_POINT_V1));
        assert_eq!(capacity_quanta(u32::MAX / FREIGHT_TONNES_PER_CAPACITY_POINT_V1 + 1), None);
        assert!(serde_json::from_str::<FreightTerms>("\"future_unpriced_terms\"").is_err());
    }
}
