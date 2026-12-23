//! Sparse social dispositions. No output, labour, or material coefficients.
use crate::{
    org_core::ethos_bridge::OrganizationSocialSignals,
    resource_geography::{Coverage, DistrictNaturalTraits},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const SCALE: u16 = 10_000;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Bp(u16);

impl Bp {
    pub const ZERO: Self = Self(0);
    pub const NEUTRAL: Self = Self(5_000);
    pub const FULL: Self = Self(SCALE);

    pub const fn get(self) -> u16 {
        self.0
    }

    pub(crate) fn share(count: u64, total: u64) -> Option<Self> {
        (total != 0).then(|| {
            Self((u128::from(count.min(total)) * u128::from(SCALE) / u128::from(total)) as u16)
        })
    }
}

impl TryFrom<u16> for Bp {
    type Error = &'static str;
    fn try_from(raw: u16) -> Result<Self, Self::Error> {
        (raw <= SCALE).then_some(Self(raw)).ok_or("social basis points outside 0..=10000")
    }
}

impl From<Bp> for u16 {
    fn from(value: Bp) -> Self {
        value.get()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct WeightBp(u16);

impl WeightBp {
    pub const NEUTRAL: Self = Self(SCALE);

    pub const fn get(self) -> u16 {
        self.0
    }
}

impl TryFrom<u16> for WeightBp {
    type Error = &'static str;
    fn try_from(raw: u16) -> Result<Self, Self::Error> {
        (raw <= 2 * SCALE).then_some(Self(raw)).ok_or("social preference weight outside 0..=20000")
    }
}

impl From<WeightBp> for u16 {
    fn from(value: WeightBp) -> Self {
        value.get()
    }
}

/// Use only in social decision scoring or relative consumption preferences,
/// never to alter physical recipes, labour supply, budgets or inventories.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialTraitAxis {
    CivicOrganization,
    MarketConsumption,
    CivicMobilization,
    PrecautionarySaving,
    Mobility,
    Radicalization,
    InstitutionalTrust,
}

impl SocialTraitAxis {
    /// Central band of the axis, inclusive. These are simulation thresholds,
    /// not historical measurements or productivity modifiers.
    fn central_band(self) -> (Bp, Bp) {
        use SocialTraitAxis::*;
        let width = match self {
            CivicOrganization => 500,
            MarketConsumption => 600,
            CivicMobilization => 450,
            PrecautionarySaving => 425,
            Mobility => 650,
            Radicalization => 450,
            InstitutionalTrust => 500,
        };
        (Bp(Bp::NEUTRAL.get() - width), Bp(Bp::NEUTRAL.get() + width))
    }

    pub(crate) fn above_upper_band(self, value: Bp) -> bool {
        value > self.central_band().1
    }

    fn band(self, value: Bp) -> i8 {
        let (lower, upper) = self.central_band();
        if value < lower { -1 } else if value > upper { 1 } else { 0 }
    }

    fn monthly_rate(self, current: Bp, target: Bp) -> Bp {
        let base = RegionalEthosRule::MONTHLY_RATE.get();
        match (self.band(current), self.band(target)) {
            (a, b) if a != 0 && b != 0 && a != b => Bp(base + 200),
            (a, b) if a != 0 && a == b => Bp(base - 200),
            _ => RegionalEthosRule::MONTHLY_RATE,
        }
    }
}

const AXES: [SocialTraitAxis; 7] = [
    SocialTraitAxis::CivicOrganization,
    SocialTraitAxis::MarketConsumption,
    SocialTraitAxis::CivicMobilization,
    SocialTraitAxis::PrecautionarySaving,
    SocialTraitAxis::Mobility,
    SocialTraitAxis::Radicalization,
    SocialTraitAxis::InstitutionalTrust,
];

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct EthosProfile(BTreeMap<SocialTraitAxis, Bp>);

/// Observed constituency mood for civic choices, on centered social axes.
/// Neither axis represents a resource or population multiplier.
#[derive(Clone, Copy, Default)]
pub(crate) struct CivicClimate {
    pub(crate) organization: i16,
    pub(crate) trust: i16,
}


impl EthosProfile {
    pub(crate) fn civic_climate(&self) -> CivicClimate {
        let centered = |axis| self.axis(axis).get() as i16 - Bp::NEUTRAL.get() as i16;
        CivicClimate { organization: centered(SocialTraitAxis::CivicOrganization),
            trust: centered(SocialTraitAxis::InstitutionalTrust) }
    }

    pub fn from_axes(values: impl IntoIterator<Item = (SocialTraitAxis, Bp)>) -> Self {
        let mut profile = Self::default();
        for (axis, value) in values { profile.set(axis, value); }
        profile
    }

    pub fn axis(&self, axis: SocialTraitAxis) -> Bp {
        self.0.get(&axis).copied().unwrap_or(Bp::NEUTRAL)
    }

    fn set(&mut self, axis: SocialTraitAxis, value: Bp) {
        if value == Bp::NEUTRAL {
            self.0.remove(&axis);
        } else {
            self.0.insert(axis, value);
        }
    }

    /// Each resident contributes the same weight; omissions are neutral.
    /// Round to the nearest basis point, ties toward the larger value.
    pub fn blend_on_arrival(&mut self, residents: u64, incoming: &Self, arrivals: u64) {
        if arrivals == 0 { return; }
        let (residents, arrivals) = (u128::from(residents), u128::from(arrivals));
        let total = residents + arrivals;
        let axes: BTreeSet<_> = self.0.keys().chain(incoming.0.keys()).copied().collect();
        for axis in axes {
            let sum = u128::from(self.axis(axis).get()) * residents
                + u128::from(incoming.axis(axis).get()) * arrivals;
            self.set(axis, Bp(((sum + total / 2) / total) as u16));
        }
    }

    pub fn converge(&mut self, target: &Self, rate: Bp) {
        self.converge_with(target, |_, _, _| rate);
    }

    fn converge_with(&mut self, target: &Self, rate: impl Fn(SocialTraitAxis, Bp, Bp) -> Bp) {
        for axis in AXES {
            if matches!(axis, SocialTraitAxis::Radicalization | SocialTraitAxis::InstitutionalTrust)
                && !target.0.contains_key(&axis) { continue; }
            let current = self.axis(axis);
            let goal = target.axis(axis);
            let next = integer_converge_u16(current.get(), goal.get(), rate(axis, current, goal));
            self.set(axis, Bp(next));
        }
    }
}

/// Floor the proportional step, but advance at least one point for a nonzero
/// rate. It cannot overshoot even if the endpoints span the full u16 range.
pub fn integer_converge_u16(current: u16, target: u16, rate: Bp) -> u16 {
    if current == target || rate == Bp::ZERO { return current; }
    let distance = u32::from(current.abs_diff(target));
    let delta = (distance * u32::from(rate.get()) / u32::from(SCALE)).max(1) as u16;
    if current < target { current + delta } else { current - delta }
}

/// A read-only preference bridge. No consumer is installed in the economy
/// by this foundation; retail keeps its existing budgets and basket logic.
pub trait ConsumptionWeightSource {
    fn discretionary_goods_weight(&self) -> WeightBp;
}

impl ConsumptionWeightSource for EthosProfile {
    fn discretionary_goods_weight(&self) -> WeightBp {
        let centered = i32::from(self.axis(SocialTraitAxis::MarketConsumption).get()) - 5_000;
        WeightBp((10_000 + centered / 2) as u16)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SocialBehaviorModifiers {
    pub civic_organization: Bp,
    pub civic_mobilization: Bp,
    pub precautionary_saving: Bp,
    pub mobility: Bp,
}

impl SocialBehaviorModifiers {
    /// Organization policy reads social tendencies, never output or labour multipliers.
    pub const fn organization_signals(self) -> OrganizationSocialSignals {
        OrganizationSocialSignals::new(
            self.civic_organization, self.civic_mobilization,
            self.precautionary_saving, self.mobility,
        )
    }
}

impl EthosProfile {
    pub fn social_behavior_modifiers(&self) -> SocialBehaviorModifiers {
        SocialBehaviorModifiers {
            civic_organization: self.axis(SocialTraitAxis::CivicOrganization),
            civic_mobilization: self.axis(SocialTraitAxis::CivicMobilization),
            precautionary_saving: self.axis(SocialTraitAxis::PrecautionarySaving),
            mobility: self.axis(SocialTraitAxis::Mobility),
        }
    }
}

/// The model takes observed/current inputs, not polity IDs. None means no
/// evidence and contributes zero deviation, never an observed zero share.
#[derive(Clone, Copy, Debug, Default)]
pub struct RegionalEthosRule {
    pub urban_share: Option<Bp>,
    pub literacy_share: Option<Bp>,
    pub industrial_share: Option<Bp>,
}

impl RegionalEthosRule {
    pub const MONTHLY_RATE: Bp = Bp(600);

    pub fn target(self, district: Option<&DistrictNaturalTraits>) -> EthosProfile {
        self.target_with_geography(EthosGeography::weighted(district.into_iter().map(|row| (row, 1))))
    }

    pub(crate) fn target_with_geography(self, geography: EthosGeography) -> EthosProfile {
        use SocialTraitAxis::*;
        let centered = |value: Option<Bp>| i32::from(value.unwrap_or(Bp::NEUTRAL).get()) - 5_000;
        let observed = |value: Option<Bp>| i32::from(value.unwrap_or(Bp::ZERO).get());
        let urban = centered(self.urban_share);
        let literacy = centered(self.literacy_share);
        // Zero measured activity and missing evidence both mean no positive
        // signal, not that the region falls below an assumed 50% baseline.
        let urban_contact = observed(self.urban_share);
        let industrial = observed(self.industrial_share);
        let coast = observed(geography.coastal);
        let crops = observed(geography.cropland);
        EthosProfile::from_axes([
            (CivicOrganization, literacy / 5 + urban / 10),
            (MarketConsumption, urban_contact / 6 + industrial / 8 + coast / 16),
            (CivicMobilization, literacy / 8 + urban / 10),
            (PrecautionarySaving, crops / 8 - industrial / 10),
            (Mobility, coast / 8 + urban_contact / 8 + industrial / 10),
        ].map(|(axis, deviation)| (axis, Bp((5_000 + deviation) as u16))))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EthosGeography {
    coastal: Option<Bp>,
    cropland: Option<Bp>,
}

impl EthosGeography {
    pub(crate) fn weighted<'a>(rows: impl IntoIterator<Item = (&'a DistrictNaturalTraits, u64)>) -> Self {
        let mut totals = [(0_u128, 0_u128); 2];
        for (row, residents) in rows {
            if residents == 0 || !matches!(row.coverage, Coverage::Resource | Coverage::ResourcePoint | Coverage::ZeroMapped) {
                continue;
            }
            for ((sum, weight), share) in totals.iter_mut().zip([row.coastal_fraction, row.cropland_fraction]) {
                let Some(share) = share.filter(|v| (0.0..=1.0).contains(v)) else { continue };
                let bp = (share * f64::from(SCALE)).round() as u16;
                *sum += u128::from(bp) * u128::from(residents);
                *weight += u128::from(residents);
            }
        }
        let [coastal, cropland] = totals.map(|(sum, weight)| {
            (weight > 0).then(|| Bp(((sum + weight / 2) / weight) as u16))
        });
        Self { coastal, cropland }
    }
}

const fn unsettled_month() -> i64 { -1 }
const fn all_review_slots() -> u8 { 28 }
fn all_slots_done(slots: &u8) -> bool { *slots == all_review_slots() }

pub(crate) fn regional_review_slot(region: &str) -> u8 {
    let hash = region.bytes().fold(0xcbf29ce484222325_u64, |h, b|
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    (hash % u64::from(all_review_slots())) as u8
}
fn is_unsettled_month(month: &i64) -> bool { *month == unsettled_month() }

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(from = "EthosSave")]
pub struct PopulationEthosState {
    profiles: BTreeMap<String, EthosProfile>,
    #[serde(default = "unsettled_month", skip_serializing_if = "is_unsettled_month")]
    last_settled_month: i64,
    #[serde(default = "all_review_slots", skip_serializing_if = "all_slots_done")]
    completed_slots: u8,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum EthosSave {
    Current(EthosSaveCurrent),
    Legacy(BTreeMap<String, EthosProfile>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EthosSaveCurrent {
    profiles: BTreeMap<String, EthosProfile>,
    #[serde(default = "unsettled_month")]
    last_settled_month: i64,
    #[serde(default = "all_review_slots")]
    completed_slots: u8,
}

impl From<EthosSave> for PopulationEthosState {
    fn from(save: EthosSave) -> Self {
        match save {
            EthosSave::Current(state) => Self {
                profiles: state.profiles, last_settled_month: state.last_settled_month, completed_slots: state.completed_slots,
            },
            EthosSave::Legacy(profiles) => Self { profiles, ..Self::default() },
        }
    }
}

impl Default for PopulationEthosState {
    fn default() -> Self {
        Self { profiles: BTreeMap::new(), last_settled_month: unsettled_month(), completed_slots: all_review_slots() }
    }
}

impl PopulationEthosState {
    pub fn profile(&self, pool: &str) -> Option<&EthosProfile> {
        self.profiles.get(pool)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.profiles.is_empty() && is_unsettled_month(&self.last_settled_month)
    }

    // Spread the 30-day regional assessment over days 3..30. Retain the old
    // period deadline and rate: every geography converges exactly once per period.
    // On the first close after loading a legacy mid-period save, catch up only
    // elapsed slots. Older month-end saves had completed all slots.
    pub(super) fn begin_review_slots(&mut self, day: i64) -> std::ops::Range<u8> {
        if day <= 0 { return 0..0; }
        let month = (day - 1) / 30 + 1;
        let due = (((day - 1) % 30) as u8).saturating_sub(1);
        if due == 0 || month < self.last_settled_month { return 0..0; }
        if month > self.last_settled_month {
            self.last_settled_month = month;
            self.completed_slots = 0;
        }
        let previous = self.completed_slots;
        self.completed_slots = previous.max(due);
        previous..due
    }

    pub(super) fn restore_review_day(&mut self, day: i64) -> bool {
        let completed = day / 30;
        let latest = completed + i64::from(day % 30 != 0);
        let elapsed_slots = ((day % 30) as u8).saturating_sub(2);
        if self.last_settled_month < unsettled_month() || self.last_settled_month > latest
            || self.completed_slots > all_review_slots()
            || (self.last_settled_month <= completed && !all_slots_done(&self.completed_slots))
            || (self.last_settled_month > completed
                && (self.completed_slots == 0 || self.completed_slots > elapsed_slots)) {
            return false;
        }
        if is_unsettled_month(&self.last_settled_month) && completed > 0 {
            self.last_settled_month = completed;
        }
        true
    }

    pub(crate) fn weighted_profile<'a>(
        rows: impl IntoIterator<Item = (u64, Option<&'a EthosProfile>)>,
    ) -> Option<EthosProfile> {
        let mut residents = 0_u128;
        let mut totals = [0_u128; AXES.len()];
        for (n, profile) in rows {
            let n = u128::from(n);
            residents += n;
            for (axis, total) in AXES.into_iter().zip(totals.iter_mut()) {
                let value = profile.map_or(Bp::NEUTRAL, |p| p.axis(axis)).get();
                *total += u128::from(value) * n;
            }
        }
        (residents > 0).then(|| EthosProfile::from_axes(
            AXES.into_iter().zip(totals.map(|sum| Bp(((sum + residents / 2) / residents) as u16)))
        ))
    }

    pub(super) fn set_social_axis(&mut self, pool: &str, axis: SocialTraitAxis, value: Bp) {
        if value == Bp::NEUTRAL && !self.profiles.contains_key(pool) { return; }
        let profile = self.profiles.entry(pool.to_owned()).or_default();
        profile.set(axis, value);
        if profile.0.is_empty() { self.profiles.remove(pool); }
    }

    pub(super) fn forget_pool(&mut self, pool: &str) {
        self.profiles.remove(pool);
    }

    pub(super) fn monthly_review(&mut self, pool: &str, target: &EthosProfile) {
        if target.0.is_empty() && !self.profiles.contains_key(pool) { return; }
        let profile = self.profiles.entry(pool.to_owned()).or_default();
        // Established dispositions adjust more slowly within the same band.
        // An opposite regional signal changes the profile faster, without
        // overshoot, changing the population total, or modifying production.
        profile.converge_with(target, SocialTraitAxis::monthly_rate);
        if profile.0.is_empty() { self.profiles.remove(pool); }
    }

    pub(super) fn arrive(&mut self, source: Option<&str>, destination: &str, residents: u64, arrivals: u64) {
        let incoming = source.and_then(|pool| self.profile(pool)).cloned().unwrap_or_default();
        if incoming.0.is_empty() && !self.profiles.contains_key(destination) { return; }
        let profile = self.profiles.entry(destination.to_owned()).or_default();
        profile.blend_on_arrival(residents, &incoming, arrivals);
        if profile.0.is_empty() { self.profiles.remove(destination); }
    }

    pub(crate) fn nudge_axis(&mut self, pool: &str, axis: SocialTraitAxis, delta_bp: i16) {
        if delta_bp == 0 {
            return;
        }
        let current = self.profiles.get(pool).map_or(Bp::NEUTRAL.get(), |p| p.axis(axis).get());
        let next = (i32::from(current) + i32::from(delta_bp)).clamp(0, i32::from(SCALE)) as u16;
        if next == current {
            return;
        }
        let profile = self.profiles.entry(pool.to_owned()).or_default();
        profile.set(axis, Bp(next));
        if profile.0.is_empty() {
            self.profiles.remove(pool);
        }
    }

    pub(crate) fn relax_axis_toward_neutral(&mut self, pool: &str, axis: SocialTraitAxis, step_bp: u16) {
        if step_bp == 0 {
            return;
        }
        let Some(profile) = self.profiles.get_mut(pool) else {
            return;
        };
        let current = profile.axis(axis).get();
        let neutral = Bp::NEUTRAL.get();
        let next = if current > neutral {
            current.saturating_sub(step_bp).max(neutral)
        } else if current < neutral {
            current.saturating_add(step_bp).min(neutral)
        } else {
            return;
        };
        profile.set(axis, Bp(next));
        if profile.0.is_empty() {
            self.profiles.remove(pool);
        }
    }

    pub(super) fn valid_for(&self, pools: &BTreeMap<String, u64>) -> bool {
        self.profiles.iter().all(|(pool, profile)|
            pools.get(pool).is_some_and(|&residents| residents > 0)
                && !profile.0.is_empty()
                && profile.0.values().all(|&value| value != Bp::NEUTRAL))
    }
}

impl super::Population {
    pub(crate) fn nudge_ethos_axis(&mut self, pool: &str, axis: SocialTraitAxis, delta_bp: i16) {
        if self.pools.get(pool).copied().unwrap_or(0) > 0 {
            self.ethos.nudge_axis(pool, axis, delta_bp);
        }
    }

    pub(crate) fn relax_ethos_axis(&mut self, pool: &str, axis: SocialTraitAxis, step_bp: u16) {
        if self.pools.get(pool).copied().unwrap_or(0) > 0 {
            self.ethos.relax_axis_toward_neutral(pool, axis, step_bp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SocialTraitAxis::*;

    fn bp(raw: u16) -> Bp {
        Bp::try_from(raw).unwrap()
    }

    #[test]
    fn arrival_unions_axes_defaults_and_removes_neutral_entries() {
        let mut mixed = EthosProfile::from_axes([(Mobility, bp(3_000)), (CivicMobilization, bp(7_000))]);
        let incoming = EthosProfile::from_axes([(Mobility, bp(7_000)), (PrecautionarySaving, bp(9_000))]);
        mixed.blend_on_arrival(10, &incoming, 10);
        assert_eq!(mixed, EthosProfile::from_axes([
            (CivicMobilization, bp(6_000)), (PrecautionarySaving, bp(7_000)),
        ]));
        mixed.blend_on_arrival(20, &incoming, 0);
        assert_eq!(mixed.axis(Mobility), Bp::NEUTRAL);
        assert_eq!(mixed.axis(PrecautionarySaving), bp(7_000));
    }

    #[test]
    fn arrival_widens_two_maximum_population_accumulators() {
        let mut mixed = EthosProfile::from_axes([(Mobility, Bp::FULL)]);
        mixed.blend_on_arrival(u64::MAX, &EthosProfile::from_axes([(Mobility, Bp::ZERO)]), u64::MAX);
        assert!(mixed.0.is_empty());
        mixed.blend_on_arrival(0, &EthosProfile::from_axes([(Mobility, Bp::FULL)]), u64::MAX);
        assert_eq!(mixed.axis(Mobility), Bp::FULL);
    }

    #[test]
    fn monthly_integer_convergence_exactly_reaches_both_targets() {
        assert_eq!(integer_converge_u16(4_999, 5_000, bp(1)), 5_000);
        assert_eq!(integer_converge_u16(5_001, 5_000, bp(1)), 5_000);
        assert_eq!(integer_converge_u16(5_001, 5_000, Bp::ZERO), 5_001);
        assert_eq!(integer_converge_u16(u16::MAX, 0, Bp::FULL), 0);
        let mut state = PopulationEthosState::default();
        state.monthly_review("pool", &EthosProfile::from_axes([(Mobility, bp(5_001))]));
        assert_eq!(state.profile("pool").unwrap().axis(Mobility), bp(5_001));
        state.monthly_review("pool", &EthosProfile::default());
        assert!(state.is_empty());
    }

    #[test]
    fn geography_and_social_inputs_are_independent_and_read_only() {
        let fixture = crate::resource_geography::all_district_natural_traits().find(|d| {
            d.coastal_fraction.is_some_and(|share| share == 0.)
        }).expect("opening interior district");
        let rule = RegionalEthosRule {
            urban_share: Some(bp(6_000)),
            literacy_share: Some(bp(7_000)),
            industrial_share: Some(bp(8_000)),
        };
        let profile = rule.target(Some(fixture));
        let unknown_land = rule.target(None);
        assert_eq!(profile.axis(Mobility), unknown_land.axis(Mobility));
        assert_eq!(profile.axis(CivicOrganization), bp(5_500));
        assert_eq!(unknown_land.discretionary_goods_weight(), WeightBp::try_from(11_000).unwrap());
        assert_eq!(profile.social_behavior_modifiers().civic_mobilization, bp(5_350));
        assert!(RegionalEthosRule::default().target(None).0.is_empty());
        assert!(serde_json::from_str::<Bp>("10001").is_err());
        assert!(serde_json::from_str::<WeightBp>("20001").is_err());
        assert!(serde_json::from_str::<EthosProfile>(r#"{"hours":6000}"#).is_err());
    }

    #[test]
    fn native_old_save_without_ethos_keeps_neutral_state() -> std::io::Result<()> {
        use crate::formal_population::{Population, PopulationSnapshot};
        let opening = || Population::initialize(BTreeMap::from([("one".to_owned(), 100)]));
        let old = r#"{"version":1,"journal":[]}"#;
        let restored = opening().restore_native(serde_json::from_str::<PopulationSnapshot>(old)?, 0)?;
        assert!(restored.ethos().is_empty());
        assert_eq!(serde_json::to_string(&restored.snapshot())?, old);
        let dangling = r#"{"version":1,"journal":[],"ethos":{"missing":{"mobility":5001}}}"#;
        assert!(opening().restore_native(serde_json::from_str(dangling)?, 0).is_err());
        let nonsparse = r#"{"version":1,"journal":[],"ethos":{"one":{"mobility":5000}}}"#;
        assert!(opening().restore_native(serde_json::from_str(nonsparse)?, 0).is_err());
        Ok(())
    }

    #[test]
    fn native_transfer_carries_profile_and_evacuates_origin() -> std::io::Result<()> {
        use crate::formal_population::Population;
        let opening = || Population::initialize(BTreeMap::from([("origin".to_owned(), 80), ("town".to_owned(), 20)]));
        let mut population = opening();
        population.review_ethos("origin", &EthosProfile::from_axes([(Mobility, bp(7_000))]));
        assert_eq!(population.ethos().profile("origin").unwrap().axis(Mobility), bp(5_120));
        population.transfer_unmanaged("origin", "town", 20, 0, 1)?;
        assert_eq!(population.ethos().profile("town").unwrap().axis(Mobility), bp(5_060));
        population.transfer_unmanaged("origin", "town", 60, 0, 2)?;
        assert!(population.ethos().profile("origin").is_none());
        assert_eq!(population.ethos().profile("town").unwrap().axis(Mobility), bp(5_096));
        assert_eq!(population.global_total(), 100);
        let bytes = serde_json::to_vec(&population.snapshot())?;
        let restored = opening().restore_native(serde_json::from_slice(&bytes)?, 2)?;
        assert_eq!(serde_json::to_vec(&restored.snapshot())?, bytes);
        assert_eq!(restored.ethos(), population.ethos());
        Ok(())
    }
}
