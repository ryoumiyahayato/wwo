//! Evidence from finalized host records, not request fields or catalogue condition names.
//! No formal transport, inventory, or cash write takes place here.
use super::{CoreError, TechV2State};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn id(s: &str) -> bool {
    !s.is_empty() && s.trim() == s
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegKey {
    pub leg_id: String,
    pub carrier_id: String, // individual commissioned vessel, not a class or company
    pub from: String,
    pub to: String,
    pub day: u32, // day of actual arrival
}
impl LegKey {
    fn valid(&self) -> bool {
        [&self.leg_id, &self.carrier_id, &self.from, &self.to]
            .into_iter()
            .all(|s| id(s))
            && self.from != self.to
    }
}

/// Row produced by the carrier on completion, not a quote, booking or ship-class definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompletedShipLeg {
    pub leg: LegKey,
    /// Actual berth arrival stamped by the carrier, minutes since midnight on leg.day.
    /// Multiple consignments can have different payment/dispatch IDs for this one stop.
    pub arrival_minute_of_day: u16,
    pub commissioned_object: String,
    pub payer_account: String,
    pub carrier_account: String,
    pub fare_posting: String,
    pub freight_charge_centimes: u64,
    pub fuel_issue: String,
    pub available_tonne_slots: u32,
}
/// Final *settlement view* for this leg, after refunds; never a reservation.
/// The formal freight ledger uses transport:fare:<reservation> (shipper to clearing)
/// and transport:carrier:<reservation> (clearing to carrier). A future adapter must
/// match both entries and their common reference, not invent a direct transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedFare {
    pub leg: LegKey,
    pub posting_id: String,
    pub from_account: String,
    pub to_account: String,
    pub net_centimes: u64,
}
/// Final issue to this propulsion plant from the upstream operating stock ledger.
/// The host maps the engine's actual fuel debit, not a generic cargo purchase.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostedPropulsionIssue {
    pub leg: LegKey,
    pub issue_id: String,
    pub consumed_milli: u64,
}

/// Only a trusted host adapter over carrier completion and ledger records implements
/// this port. There is deliberately no implementation reading a player request.
pub trait SettledShipRecords {
    fn completed(&self, leg_id: &str) -> Option<&CompletedShipLeg>;
    fn fare(&self, posting_id: &str) -> Option<&PostedFare>;
    fn propulsion(&self, issue_id: &str) -> Option<&PostedPropulsionIssue>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum LegUse {
    /// One eligible service ceiling, not delivered cargo, paper, crew or a payment.
    /// The PM's other operating inputs/crew still require settlement by its executor.
    NewlyVerified {
        cargo_tonne_leg: u32,
    },
    AlreadyUsed,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct UsedLegs {
    rows: BTreeMap<String, UsedLeg>,
    // Rebuilt from rows on restore. No per-voyage scan over years of old travel.
    #[serde(skip)]
    fares: BTreeSet<String>,
    #[serde(skip)]
    issues: BTreeSet<String>,
    #[serde(skip)]
    arrivals: BTreeSet<(String, u32, u16)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UsedLeg {
    record: CompletedShipLeg,
    actual_fuel_milli: u64,
}

impl CompletedShipLeg {
    fn physical_arrival(&self) -> (String, u32, u16) {
        (
            self.leg.carrier_id.clone(),
            self.leg.day,
            self.arrival_minute_of_day,
        )
    }
    fn valid(&self) -> bool {
        self.leg.valid()
            && self.arrival_minute_of_day < 24 * 60
            && self.commissioned_object == "diesel_cargo_ship"
            && id(&self.payer_account)
            && id(&self.carrier_account)
            && self.payer_account != self.carrier_account
            && id(&self.fare_posting)
            && id(&self.fuel_issue)
            && self.freight_charge_centimes > 0
            && self.available_tonne_slots > 0
    }
}
impl UsedLegs {
    pub(super) fn rebuild_indexes(&mut self) -> Result<(), &'static str> {
        let mut fares = BTreeSet::new();
        let mut fuel = BTreeSet::new();
        let mut arrivals = BTreeSet::new();
        for (key, used) in &self.rows {
            let row = &used.record;
            if used.actual_fuel_milli == 0
                || key != &row.leg.leg_id
                || !row.valid()
                || !fares.insert(row.fare_posting.clone())
                || !fuel.insert(row.fuel_issue.clone())
                || !arrivals.insert(row.physical_arrival())
            {
                return Err("invalid or multiply used settled ship leg");
            }
        }
        self.fares = fares;
        self.issues = fuel;
        self.arrivals = arrivals;
        Ok(())
    }
}
impl TechV2State {
    /// Verify and consume the *paid leg gate* of ocean_diesel. Host-owned records are
    /// read-only. The gate cannot operate the PM or turn capacity into saleable goods.
    pub fn use_paid_motor_ship_leg(
        &mut self,
        requested: &LegKey,
        records: &impl SettledShipRecords,
    ) -> Result<LegUse, CoreError> {
        let bad = || CoreError::Invalid("missing, mismatched or reused paid motor ship leg".into());
        let used = &mut self.0.ship_legs;
        if let Some(old) = used.rows.get(&requested.leg_id) {
            return if &old.record.leg == requested {
                Ok(LegUse::AlreadyUsed)
            } else {
                Err(bad())
            };
        }
        let row = records.completed(&requested.leg_id).ok_or_else(bad)?;
        if !row.valid() || &row.leg != requested {
            return Err(bad());
        }
        let pay = records.fare(&row.fare_posting).ok_or_else(bad)?;
        let fuel = records.propulsion(&row.fuel_issue).ok_or_else(bad)?;
        if pay.posting_id != row.fare_posting
            || fuel.issue_id != row.fuel_issue
            || &pay.leg != requested
            || &fuel.leg != requested
            || pay.from_account != row.payer_account
            || pay.to_account != row.carrier_account
            || pay.net_centimes != row.freight_charge_centimes
            || fuel.consumed_milli == 0
            || used.fares.contains(&row.fare_posting)
            || used.issues.contains(&row.fuel_issue)
            || used.arrivals.contains(&row.physical_arrival())
        {
            return Err(bad());
        }
        // Use the actual game definition; never treat a gate token as an operating PM.
        static CATALOG: std::sync::OnceLock<Result<super::pm_expansion_audit::Catalog, String>> =
            std::sync::OnceLock::new();
        let pm = CATALOG
            .get_or_init(super::pm_expansion_audit::load)
            .as_ref()
            .map_err(|e| CoreError::Invalid(e.clone()))?
            .get("ocean_diesel")
            .ok_or_else(bad)?;
        if pm.operate.condition != "paid_motor_ship_leg"
            || pm.operate.capacity.unit != "cargo_tonne_leg"
            || pm.commission.output.object != row.commissioned_object
        {
            return Err(bad());
        }
        let result = LegUse::NewlyVerified {
            cargo_tonne_leg: row.available_tonne_slots.min(pm.operate.capacity.quantity),
        };
        used.fares.insert(row.fare_posting.clone());
        used.issues.insert(row.fuel_issue.clone());
        used.arrivals.insert(row.physical_arrival());
        used.rows.insert(
            requested.leg_id.clone(),
            UsedLeg {
                record: row.clone(),
                actual_fuel_milli: fuel.consumed_milli,
            },
        );
        Ok(result)
    }
}

/// The host stock register observed this gauge at this specific site/day, referencing
/// a separate accepted calibration/comparison entry by its key.
#[derive(Clone, Debug)]
pub struct OnSiteGauge {
    pub site_id: String,
    pub inspection_day: u32,
    pub item_id: String,
    pub trace_id: String,
}
/// Current custody/physical presence of one identified comparator reference, plus its
/// independent chain to a distinct standard. Attested anew per day: yesterday's
/// possession cannot stand in for today's stock or a transferred instrument.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GaugeEvidence {
    pub site_id: String,
    pub inspection_day: u32,
    pub item_id: String,
    pub trace: GaugeTrace,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum GaugeTrace {
    /// Certified purchased, borrowed or local instrument. Knowledge of its manufacture is not required.
    Calibration {
        certificate_id: String,
        instrument_id: String,
        standard_id: String,
        issued: u32,
        valid_through: u32,
    },
    /// Completed and accepted local comparison against a traceable standard. A
    /// training exercise or a tool-name string is not either of these records.
    LocalComparison {
        comparison_id: String,
        instrument_id: String,
        standard_id: String,
        standard_certificate: String,
        site_id: String,
        day: u32,
    },
}
impl GaugeEvidence {
    pub(super) fn join(stock: &OnSiteGauge, trace: &GaugeTrace) -> Option<Self> {
        let entry_id = match trace {
            GaugeTrace::Calibration { certificate_id, .. } => certificate_id,
            GaugeTrace::LocalComparison { comparison_id, .. } => comparison_id,
        };
        (entry_id == &stock.trace_id).then(|| Self {
            site_id: stock.site_id.clone(),
            inspection_day: stock.inspection_day,
            item_id: stock.item_id.clone(),
            trace: trace.clone(),
        })
    }
    fn valid(&self) -> bool {
        if !id(&self.site_id) || !id(&self.item_id) {
            return false;
        }
        let (instrument, standard) = match &self.trace {
            GaugeTrace::Calibration {
                certificate_id,
                instrument_id,
                standard_id,
                issued,
                valid_through,
            } if id(certificate_id)
                && *issued <= self.inspection_day
                && self.inspection_day <= *valid_through =>
            {
                (instrument_id, standard_id)
            }
            GaugeTrace::LocalComparison {
                comparison_id,
                instrument_id,
                standard_id,
                standard_certificate,
                site_id,
                day,
            } if id(comparison_id)
                && id(standard_certificate)
                && day == &self.inspection_day
                && site_id == &self.site_id =>
            {
                (instrument_id, standard_id)
            }
            _ => return false,
        };
        instrument == &self.item_id && id(standard) && standard != instrument
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrialSiteProof {
    pub(super) site_id: Option<String>,
    pub(super) gauge: Option<GaugeEvidence>,
}
impl TrialSiteProof {
    pub(super) fn validate(&self) -> bool {
        self.site_id.as_deref().is_none_or(id)
            && self
                .gauge
                .as_ref()
                .is_none_or(|g| g.valid() && self.site_id.as_ref() == Some(&g.site_id))
    }
    pub(super) fn permits_gauge(&self, today: u32) -> bool {
        self.validate()
            && self
                .gauge
                .as_ref()
                .is_some_and(|g| g.inspection_day == today)
    }
}

impl TechV2State {
    pub fn bind_trial_site_id(&mut self, holder: &str, site_id: &str) -> Result<(), CoreError> {
        self.edit_trials(holder, |e| e.bind_site_id(site_id))
    }
    pub fn observe_trial_gauge(
        &mut self,
        holder: &str,
        observed: Option<(&OnSiteGauge, &GaugeTrace)>,
    ) -> Result<(), CoreError> {
        self.edit_trials(holder, |e| e.observe_gauge(observed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tech_v2::{
        blueprints::HolderKind,
        prototyping::{Actor, Block, Crew, Observation, Site, Update},
    };

    #[derive(Clone, Default)]
    struct Records {
        completion: Option<CompletedShipLeg>,
        fare: Option<PostedFare>,
        fuel: Option<PostedPropulsionIssue>,
    }
    impl SettledShipRecords for Records {
        fn completed(&self, key: &str) -> Option<&CompletedShipLeg> {
            self.completion.as_ref().filter(|r| r.leg.leg_id == key)
        }
        fn fare(&self, id: &str) -> Option<&PostedFare> {
            self.fare.as_ref().filter(|r| r.posting_id == id)
        }
        fn propulsion(&self, id: &str) -> Option<&PostedPropulsionIssue> {
            self.fuel.as_ref().filter(|r| r.issue_id == id)
        }
    }
    fn voyage() -> (LegKey, Records) {
        let leg = LegKey {
            leg_id: "voyage:24:1".into(),
            carrier_id: "vessel:82".into(),
            from: "port:A".into(),
            to: "port:B".into(),
            day: 8,
        };
        let row = CompletedShipLeg {
            leg: leg.clone(),
            arrival_minute_of_day: 600,
            commissioned_object: "diesel_cargo_ship".into(),
            payer_account: "shipper:14".into(),
            carrier_account: "carrier:22".into(),
            fare_posting: "transport:carrier:24".into(),
            freight_charge_centimes: 57,
            fuel_issue: "stock:issue:720".into(),
            available_tonne_slots: 67,
        };
        let fare = PostedFare {
            leg: leg.clone(),
            posting_id: row.fare_posting.clone(),
            from_account: row.payer_account.clone(),
            to_account: row.carrier_account.clone(),
            net_centimes: 57,
        };
        let fuel = PostedPropulsionIssue {
            leg: leg.clone(),
            issue_id: row.fuel_issue.clone(),
            consumed_milli: 32,
        };
        (
            leg,
            Records {
                completion: Some(row),
                fare: Some(fare),
                fuel: Some(fuel),
            },
        )
    }
    fn bytes(s: &TechV2State) -> Vec<u8> {
        serde_json::to_vec(s).unwrap()
    }

    #[test]
    fn gate_rejects_missing_or_mismatched_records_without_posting_or_reserving_anything() {
        let (leg, records) = voyage();
        let mut s = TechV2State::default();
        let before = bytes(&s);
        for i in 0..13 {
            let mut r = records.clone();
            match i {
                0 => r.completion = None, // includes dispatched but not yet arrived
                1 => r.fare = None,
                2 => r.fuel = None,
                3 => r.fare.as_mut().unwrap().net_centimes = 0,
                4 => r.fuel.as_mut().unwrap().consumed_milli = 0,
                5 => {
                    r.completion.as_mut().unwrap().commissioned_object =
                        "passenger_flying_boat".into()
                }
                6 => r.fare.as_mut().unwrap().leg.day += 1,
                7 => r.fare.as_mut().unwrap().to_account = "carrier:wrong".into(),
                8 => r.fuel.as_mut().unwrap().leg.carrier_id = "vessel:other".into(),
                9 => r.fuel.as_mut().unwrap().leg.to = "port:C".into(),
                10 => r.completion.as_mut().unwrap().available_tonne_slots = 0,
                11 => r.fare.as_mut().unwrap().net_centimes -= 1,
                12 => r.completion.as_mut().unwrap().arrival_minute_of_day = 1440,
                _ => unreachable!(),
            }
            assert!(
                s.use_paid_motor_ship_leg(&leg, &r).is_err(),
                "rejected case {i}"
            );
            assert_eq!(bytes(&s), before);
        }
        assert_eq!(
            s.use_paid_motor_ship_leg(&leg, &records),
            Ok(LegUse::NewlyVerified {
                cargo_tonne_leg: 67
            })
        );
        assert_eq!(records.fuel.unwrap().consumed_milli, 32); // immutable upstream issue, no second debit
    }

    #[test]
    fn one_completed_voyage_one_credit_before_and_after_restore_even_if_callback_is_relabelled() {
        let (mut leg, mut records) = voyage();
        records.completion.as_mut().unwrap().available_tonne_slots = 950;
        let mut s = TechV2State::default();
        assert_eq!(
            s.use_paid_motor_ship_leg(&leg, &records),
            Ok(LegUse::NewlyVerified {
                cargo_tonne_leg: 800
            })
        );
        let saved = bytes(&s);
        assert_eq!(
            s.use_paid_motor_ship_leg(&leg, &records),
            Ok(LegUse::AlreadyUsed)
        );
        let mut reloaded: TechV2State = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            reloaded.use_paid_motor_ship_leg(&leg, &Records::default()),
            Ok(LegUse::AlreadyUsed)
        );
        leg.day += 1;
        assert!(reloaded.use_paid_motor_ship_leg(&leg, &records).is_err());
        leg.leg_id = "other".into();
        records.completion.as_mut().unwrap().leg = leg.clone();
        records.fare.as_mut().unwrap().leg = leg.clone();
        records.fuel.as_mut().unwrap().leg = leg.clone();
        assert!(reloaded.use_paid_motor_ship_leg(&leg, &records).is_err());
        assert_eq!(bytes(&reloaded), saved);
        let mut bad = serde_json::to_value(&s).unwrap();
        let old = bad["ship_legs"]["voyage:24:1"].clone();
        bad["ship_legs"]["other"] = old;
        bad["ship_legs"]["other"]["record"]["leg"]["leg_id"] = "other".into();
        assert!(serde_json::from_value::<TechV2State>(bad).is_err());
        let mut v2 = serde_json::to_value(TechV2State::default()).unwrap();
        v2.as_object_mut().unwrap().remove("ship_legs");
        assert!(serde_json::from_value::<TechV2State>(v2.clone()).is_err()); // cannot clear current receipts
        v2.as_object_mut().unwrap().remove("local_services");
        v2["version"] = 2.into();
        let migrated: TechV2State = serde_json::from_value(v2).unwrap();
        assert_eq!(bytes(&migrated), bytes(&TechV2State::default()));
    }

    #[test]
    fn separately_billed_cargo_cannot_reissue_one_physical_arrival_but_later_voyage_is_distinct() {
        let (mut leg, mut r) = voyage();
        let mut s = TechV2State::default();
        s.use_paid_motor_ship_leg(&leg, &r).unwrap();
        let saved = bytes(&s);
        let mut s: TechV2State = serde_json::from_slice(&saved).unwrap();
        leg.leg_id = "another-cargo:leg".into();
        let row = r.completion.as_mut().unwrap();
        row.leg = leg.clone();
        row.fare_posting = "transport:carrier:other".into();
        row.fuel_issue = "stock:issue:other".into();
        let fare = r.fare.as_mut().unwrap();
        fare.leg = leg.clone();
        fare.posting_id = row.fare_posting.clone();
        let fuel = r.fuel.as_mut().unwrap();
        fuel.leg = leg.clone();
        fuel.issue_id = row.fuel_issue.clone();
        // Distinct receipt, fare AND fuel issue; the same hull cannot arrive twice at this instant.
        assert!(s.use_paid_motor_ship_leg(&leg, &r).is_err());
        assert_eq!(bytes(&s), saved);
        r.completion.as_mut().unwrap().arrival_minute_of_day += 200;
        assert_eq!(
            s.use_paid_motor_ship_leg(&leg, &r),
            Ok(LegUse::NewlyVerified {
                cargo_tonne_leg: 67
            })
        );
        let mut bad = serde_json::to_value(s).unwrap();
        bad["ship_legs"]["another-cargo:leg"]["record"]["arrival_minute_of_day"] = 600.into();
        assert!(serde_json::from_value::<TechV2State>(bad).is_err());
    }

    const HOLDER: &str = "org:works";
    const BENCH: &str = "works:room4";
    fn day(s: &mut TechV2State, n: u32) {
        s.begin_trial_day(
            HOLDER,
            n,
            [(
                "toolmaker".into(),
                Crew {
                    level: 1,
                    qualified_workers: 1,
                    available_hours: 2,
                },
            )]
            .into(),
        )
        .unwrap();
    }
    fn workshop() -> TechV2State {
        let mut s = TechV2State::default();
        s.blueprints_mut()
            .register_holder(HOLDER, HolderKind::OrganizationWarehouse, "test")
            .unwrap();
        s.open_trials(
            HOLDER,
            Actor::IndividualOrWorkshop,
            Site {
                kind: "metrology_bench".into(),
                tools: ["comparison_gauge".into()].into(),
                stock: [("steel".into(), 16)].into(),
            },
        )
        .unwrap();
        s.bind_trial_site_id(HOLDER, BENCH).unwrap();
        day(&mut s, 1);
        s
    }
    fn observe(s: &mut TechV2State, g: &GaugeEvidence) -> Result<(), CoreError> {
        let trace_id = match &g.trace {
            GaugeTrace::Calibration { certificate_id, .. } => certificate_id,
            GaugeTrace::LocalComparison { comparison_id, .. } => comparison_id,
        };
        s.observe_trial_gauge(
            HOLDER,
            Some((
                &OnSiteGauge {
                    site_id: g.site_id.clone(),
                    inspection_day: g.inspection_day,
                    item_id: g.item_id.clone(),
                    trace_id: trace_id.clone(),
                },
                &g.trace,
            )),
        )
    }
    fn reference(n: u32) -> GaugeEvidence {
        GaugeEvidence {
            site_id: BENCH.into(),
            item_id: "instrument:4".into(),
            inspection_day: n,
            trace: GaugeTrace::Calibration {
                certificate_id: "certificate:68".into(),
                instrument_id: "instrument:4".into(),
                standard_id: "standard:32".into(),
                issued: 0,
                valid_through: 7,
            },
        }
    }

    #[test]
    fn bare_tool_and_throughput_or_stale_misplaced_certificate_never_open_a_gauge_trial() {
        let mut s = workshop();
        assert_eq!(
            s.propose(HOLDER, "gauge_blocks"),
            Err(CoreError::Trial(Block::MissingCalibratedReference))
        );
        assert!(s
            .record_operation(HOLDER, "dimensional_inspection", 12)
            .unwrap()
            .is_empty());
        assert_eq!(s.trial_progress(HOLDER, "gauge_blocks").unwrap(), None);
        let before = bytes(&s);
        let g = reference(1);
        let wrong_record = OnSiteGauge {
            site_id: BENCH.into(),
            inspection_day: 1,
            item_id: g.item_id.clone(),
            trace_id: "different-receipt".into(),
        };
        assert!(s
            .observe_trial_gauge(HOLDER, Some((&wrong_record, &g.trace)))
            .is_err());
        assert_eq!(bytes(&s), before);
        for i in 0..6 {
            let mut g = reference(1);
            match i {
                0 => g.site_id = "other:room4".into(),
                1 => g.inspection_day = 2,
                2 => g.item_id = "instrument:X".into(),
                3 => {
                    if let GaugeTrace::Calibration { issued, .. } = &mut g.trace {
                        *issued = 2;
                    }
                }
                4 => {
                    if let GaugeTrace::Calibration { valid_through, .. } = &mut g.trace {
                        *valid_through = 0;
                    }
                }
                5 => {
                    if let GaugeTrace::Calibration { standard_id, .. } = &mut g.trace {
                        *standard_id = g.item_id.clone();
                    }
                }
                _ => unreachable!(),
            }
            assert!(observe(&mut s, &g).is_err());
            assert_eq!(bytes(&s), before);
        }
        observe(&mut s, &reference(1)).unwrap();
        assert_eq!(
            s.record_operation(HOLDER, "dimensional_inspection", 12)
                .unwrap(),
            vec!["gauge_blocks"]
        );
    }

    #[test]
    fn purchased_or_locally_compared_reference_must_be_present_for_each_paid_repeat_including_after_load(
    ) {
        let mut s = workshop();
        observe(&mut s, &reference(1)).unwrap();
        s.propose(HOLDER, "gauge_blocks").unwrap();
        s.observe_trial_gauge(HOLDER, None).unwrap(); // the gauge left the site before withdrawal
        let before = bytes(&s);
        assert_eq!(
            s.advance_trial(
                HOLDER,
                "gauge_blocks",
                2,
                Some(Observation::Passed),
                "copy:1"
            ),
            Err(CoreError::Trial(Block::MissingCalibratedReference))
        );
        assert_eq!(bytes(&s), before);
        observe(&mut s, &reference(1)).unwrap();
        assert_eq!(
            s.advance_trial(
                HOLDER,
                "gauge_blocks",
                2,
                Some(Observation::Passed),
                "copy:1"
            ),
            Ok(Update::RepeatRequired)
        );
        let mut s: TechV2State = serde_json::from_slice(&bytes(&s)).unwrap();
        day(&mut s, 2);
        let before = bytes(&s);
        assert_eq!(
            s.advance_trial(
                HOLDER,
                "gauge_blocks",
                2,
                Some(Observation::Passed),
                "copy:1"
            ),
            Err(CoreError::Trial(Block::MissingCalibratedReference))
        );
        assert_eq!(bytes(&s), before);
        let mut g = reference(2);
        g.trace = GaugeTrace::LocalComparison {
            comparison_id: "op:808".into(),
            instrument_id: g.item_id.clone(),
            standard_id: "ref:08".into(),
            standard_certificate: "cert:144".into(),
            site_id: BENCH.into(),
            day: 2,
        };
        observe(&mut s, &g).unwrap();
        assert_eq!(
            s.advance_trial(
                HOLDER,
                "gauge_blocks",
                2,
                Some(Observation::Passed),
                "copy:1"
            ),
            Ok(Update::Verified {
                technology_id: "gauge_blocks".into()
            })
        );
        let mut bad = serde_json::to_value(s).unwrap();
        bad["trials"][HOLDER]["site_proof"]["gauge"]["item_id"] = "wrong".into();
        assert!(serde_json::from_value::<TechV2State>(bad).is_err());
    }
}
