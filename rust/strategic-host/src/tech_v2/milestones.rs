//! A read-only observer of completed world facts. It cannot authorize a prototype,
//! change a regime, teach a blueprint or modify a market. No clock, randomness or UI.
//!
//! At initialization replay known historical firsts silently (oldest day first).
//! During play close each day once with **all** producers' observations. Each report
//! refers to one site, one actual subject and the period ending on that day. Counts
//! are settled outcomes on that same subject; never combine unrelated factories or
//! networks. The JSON minima are scenario recognition rules, not historical dates.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    IndustryEnergy,
    TransportCommunication,
    Warfare,
    InstitutionsIdeas,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CometColor {
    Gold,
    Iron,
    Red,
}

impl Category {
    fn color(self) -> CometColor {
        match self {
            Self::IndustryEnergy | Self::TransportCommunication => CometColor::Gold,
            Self::Warfare => CometColor::Iron,
            Self::InstitutionsIdeas => CometColor::Red,
        }
    }
}

// Every kind has its own units and evidence fields. A locomotive can never
// satisfy a rail-network rule, even if its number of runs is very large.
macro_rules! fact_types {
    ($( $kind:ident => $id:literal, $category:ident { $( $field:ident: $min:ident ),+ } ),+ $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(tag = "kind", deny_unknown_fields)]
        pub enum ObservedFact {
            $( #[serde(rename = $id)] $kind { $( $field: u32 ),+ } ),+
        }
        impl ObservedFact {
            pub fn id(&self) -> &'static str {
                match self { $( Self::$kind { .. } => $id ),+ }
            }
            fn category(&self) -> Category {
                match self { $( Self::$kind { .. } => Category::$category ),+ }
            }
            fn positive(&self) -> bool {
                match self { $( Self::$kind { $( $field ),+ } => true $(&& *$field > 0)+ ),+ }
            }
            fn satisfies(&self, rule: &Self) -> bool {
                match (self, rule) {
                    $( (Self::$kind { $( $field ),+ }, Self::$kind { $( $field: $min ),+ }) =>
                        true $(&& $field >= $min)+ ),+,
                    _ => false,
                }
            }
        }
    }
}
fact_types! {
    IntegratedSteelworks => "integrated_steelworks", IndustryEnergy { linked_process_stages: a, accepted_rolled_batches: b },
    PublicElectricGrid => "public_electric_grid", IndustryEnergy { customer_districts_supplied: a, consecutive_public_supply_days: b },
    IndustrialNitrogenFixation => "industrial_nitrogen_fixation", IndustryEnergy { accepted_synthetic_fertilizer_batches: a, distinct_farm_buyers_served: b },
    MovingAssemblyLine => "moving_assembly_line", IndustryEnergy { linked_moving_line_stations: a, shifts_with_accepted_line_output: b },
    FirstWorkingLocomotive => "first_working_locomotive", TransportCommunication { unassisted_loaded_rail_runs: a, distinct_operating_days: b },
    InterregionalRailNetwork => "interregional_rail_network", TransportCommunication { regions_on_connected_rail_network: a, completed_scheduled_interregional_freights: b },
    OceanSteamService => "ocean_steam_service", TransportCommunication { scheduled_ocean_steam_round_trips: a, ocean_terminal_ports_served: b },
    PublicTelephoneNetwork => "public_telephone_network", TransportCommunication { public_exchanges_in_service: a, completed_interexchange_subscriber_calls: b },
    WirelessOceanLink => "wireless_ocean_link", TransportCommunication { ocean_shores_with_receipts: a, confirmed_transoceanic_wireless_messages: b },
    PoweredFlight => "powered_flight", TransportCommunication { piloted_powered_flights_returned: a, distinct_flight_days: b },
    MechanizedFormation => "mechanized_formation", Warfare { active_armored_units_in_formation: a, completed_formation_assignments: b },
    OperationalMilitaryAviation => "operational_military_aviation", Warfare { standing_air_unit_service_days: a, completed_air_service_assignments: b },
    FleetSubsurfaceService => "fleet_subsurface_service", Warfare { active_subsurface_vessels_in_fleet: a, completed_subsurface_fleet_service_periods: b },
    ConstitutionalSettlement => "constitutional_settlement", InstitutionsIdeas { enacted_regime_changing_amendments: a, consecutive_days_new_regime_in_force: b },
    MassElectoralParticipation => "mass_electoral_participation", InstitutionsIdeas { new_voter_groups_casting_ballots: a, completed_national_elections_under_expanded_franchise: b },
    NationalSocialInsurance => "national_social_insurance", InstitutionsIdeas { national_statutory_schemes_paying: a, districts_with_settled_claims: b },
    UniversalPrimarySchooling => "universal_primary_schooling", InstitutionsIdeas { eligible_children_attending_per_thousand: a, completed_terms_above_coverage: b },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub category: Category,
    pub title: String,
    pub summary: String,
    pub requires: ObservedFact,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogFile {
    version: u16,
    milestones: Vec<Definition>,
}

pub struct MilestoneCatalog(BTreeMap<String, Definition>);
impl MilestoneCatalog {
    pub fn historical() -> Result<Self, String> {
        Self::parse(include_str!(
            "../../../../data/tech_v2/milestones_1900.json"
        ))
    }
    pub fn parse(s: &str) -> Result<Self, String> {
        let raw: CatalogFile = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if raw.version != 1 || !(15..=20).contains(&raw.milestones.len()) {
            return Err("unsupported catalog version or milestone count".into());
        }
        let mut map = BTreeMap::new();
        for def in raw.milestones {
            if def.id != def.requires.id()
                || def.category != def.requires.category()
                || def.title.trim().is_empty()
                || def.summary.trim().is_empty()
                || !def.requires.positive()
                || !def.requires.valid_range()
            {
                return Err(format!("invalid milestone {}", def.id));
            }
            if map.insert(def.id.clone(), def).is_some() {
                return Err("duplicate milestone".into());
            }
        }
        Ok(Self(map))
    }
    pub fn definitions(&self) -> impl ExactSizeIterator<Item = &Definition> {
        self.0.values()
    }
}

impl ObservedFact {
    fn valid_range(&self) -> bool {
        !matches!(
            self,
            Self::UniversalPrimarySchooling {
                eligible_children_attending_per_thousand: 1001..,
                ..
            }
        )
    }
}

/// Signed integer millionths of degrees; the stable site identifier resolves ties.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Ord, PartialOrd)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub site_id: String,
    pub longitude_e6: i32,
    pub latitude_e6: i32,
}
impl Origin {
    fn valid(&self) -> bool {
        !self.site_id.trim().is_empty()
            && (-180_000_000..=180_000_000).contains(&self.longitude_e6)
            && (-90_000_000..=90_000_000).contains(&self.latitude_e6)
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub origin: Origin,
    pub subject_id: String,
    pub fact: ObservedFact,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChronicleEntry {
    pub milestone_id: String,
    pub day: i32,
    pub origin: Origin,
    pub subject_id: String,
    pub evidence: ObservedFact,
    pub title: String,
    pub summary: String,
    pub color: CometColor,
}

/// Persistent, append-only record; the archive itself is the deduplication source.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChronicleLog {
    entries: Vec<ChronicleEntry>,
}
impl ChronicleLog {
    pub fn entries(&self) -> &[ChronicleEntry] {
        &self.entries
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ObserverArchive")]
pub struct MilestoneObserver {
    last_closed_day: Option<i32>,
    live_started: bool,
    chronicle: ChronicleLog,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObserverArchive {
    last_closed_day: Option<i32>,
    live_started: bool,
    chronicle: ChronicleLog,
}
impl TryFrom<ObserverArchive> for MilestoneObserver {
    type Error = String;
    fn try_from(a: ObserverArchive) -> Result<Self, String> {
        let mut ids = BTreeSet::new();
        let mut previous = None;
        if a.live_started && a.last_closed_day.is_none() {
            return Err("missing last live day".into());
        }
        for e in a.chronicle.entries() {
            let order = (e.day, &e.milestone_id);
            if !ids.insert(&e.milestone_id)
                || previous.is_some_and(|p| p >= order)
                || !a.last_closed_day.is_some_and(|d| e.day <= d)
                || !e.origin.valid()
                || e.evidence.id() != e.milestone_id
                || e.evidence.category().color() != e.color
                || !e.evidence.positive()
                || !e.evidence.valid_range()
                || e.subject_id.trim().is_empty()
                || e.title.trim().is_empty()
                || e.summary.trim().is_empty()
            {
                return Err("invalid or duplicate chronicle entry".into());
            }
            previous = Some(order);
        }
        Ok(Self {
            last_closed_day: a.last_closed_day,
            live_started: a.live_started,
            chronicle: a.chronicle,
        })
    }
}

impl super::TechV2State {
    // The host supplies its scenario catalog. Generic observers can also be
    // restored with custom definitions or a silent, pre-scenario history.
    pub(crate) fn validate_live_chronicle(&self, catalog: &MilestoneCatalog) -> Result<(), String> {
        let observer = &self.0.milestones;
        if observer.last_closed_day.is_some_and(|day| day < 0 || !observer.live_started) {
            return Err("invalid live milestone clock".into());
        }
        for entry in observer.chronicle.entries() {
            let id = &entry.milestone_id;
            let Some(def) = catalog.0.get(id) else {
                return Err(format!("undefined milestone {id}"));
            };
            if !entry.evidence.satisfies(&def.requires)
                || entry.title != def.title
                || entry.summary != def.summary
                || entry.color != def.category.color()
            {
                return Err(format!("chronicle entry does not match milestone {id}"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MilestoneCometEvent {
    pub milestone_id: String,
    pub day: i32,
    pub origin: Origin,
    pub color: CometColor,
    pub title: String,
    pub chronicle_summary: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum AwarenessTopic {
    News,
    Recognition,
    Debate,
    ConsiderImitating,
    ConsiderRestricting,
}
/// A dispatch for the news network, not a direct mutation of any recipient.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AwarenessSignal {
    pub milestone_id: String,
    pub day: i32,
    pub origin: Origin,
    pub topics: [AwarenessTopic; 5],
}
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Bulletin {
    pub comets: Vec<MilestoneCometEvent>,
    pub signals: Vec<AwarenessSignal>,
}

impl MilestoneObserver {
    pub(super) fn last_closed_day(&self) -> Option<i32> { self.last_closed_day }

    pub fn chronicle(&self) -> &ChronicleLog {
        &self.chronicle
    }

    /// For witnessed pre-scenario history: record it, never replay an old comet.
    /// Uses the same criteria, chronological gate and global uniqueness as live play.
    pub fn seed_history(
        &mut self,
        day: i32,
        observations: &[Observation],
        catalog: &MilestoneCatalog,
    ) -> Result<(), String> {
        if self.live_started {
            return Err("cannot insert opening history into live play".into());
        }
        self.record(day, observations, catalog, false).map(|_| ())
    }
    pub fn close_day(
        &mut self,
        day: i32,
        observations: &[Observation],
        catalog: &MilestoneCatalog,
    ) -> Result<Bulletin, String> {
        self.record(day, observations, catalog, true)
    }
    fn record(
        &mut self,
        day: i32,
        reports: &[Observation],
        catalog: &MilestoneCatalog,
        announce: bool,
    ) -> Result<Bulletin, String> {
        if self.last_closed_day.is_some_and(|d| day <= d) {
            return Err("day already closed or out of order".into());
        }
        let known: BTreeSet<_> = self
            .chronicle
            .entries
            .iter()
            .map(|e| e.milestone_id.as_str())
            .collect();
        let mut sites = BTreeMap::new();
        let mut witnesses = BTreeSet::new();
        let mut winners: BTreeMap<&str, &Observation> = BTreeMap::new();
        for r in reports {
            if !r.origin.valid() || r.subject_id.trim().is_empty() || !r.fact.valid_range() {
                return Err("invalid origin, subject or observation".into());
            }
            let coords = (r.origin.longitude_e6, r.origin.latitude_e6);
            if sites
                .insert(&r.origin.site_id, coords)
                .is_some_and(|old| old != coords)
            {
                return Err(format!("conflicting coordinates for {}", r.origin.site_id));
            }
            let id = r.fact.id();
            if !witnesses.insert((id, &r.origin.site_id, &r.subject_id)) {
                return Err(format!("duplicate end-of-day observation for {id}"));
            }
            let Some(d) = catalog.0.get(id) else {
                return Err(format!("undefined milestone {id}"));
            };
            if known.contains(id) || !r.fact.satisfies(&d.requires) {
                continue;
            }
            let winner = winners.entry(id).or_insert(r);
            // These are simultaneous end-of-day firsts; never let producer iteration order decide.
            if (&r.origin.site_id, &r.subject_id) < (&winner.origin.site_id, &winner.subject_id) {
                *winner = r;
            }
        }
        let mut output = Bulletin::default();
        for (id, r) in winners {
            let d = &catalog.0[id];
            let color = d.category.color();
            if announce {
                output.comets.push(MilestoneCometEvent {
                    milestone_id: id.into(),
                    day,
                    origin: r.origin.clone(),
                    color,
                    title: d.title.clone(),
                    chronicle_summary: d.summary.clone(),
                });
                use AwarenessTopic::*;
                output.signals.push(AwarenessSignal {
                    milestone_id: id.into(),
                    day,
                    origin: r.origin.clone(),
                    topics: [
                        News,
                        Recognition,
                        Debate,
                        ConsiderImitating,
                        ConsiderRestricting,
                    ],
                });
            }
            self.chronicle.entries.push(ChronicleEntry {
                milestone_id: id.into(),
                day,
                origin: r.origin.clone(),
                subject_id: r.subject_id.clone(),
                evidence: r.fact.clone(),
                title: d.title.clone(),
                summary: d.summary.clone(),
                color,
            });
        }
        self.last_closed_day = Some(day);
        self.live_started |= announce;
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn cat() -> MilestoneCatalog {
        MilestoneCatalog::historical().unwrap()
    }
    fn report(site: &str, subject: &str, fact: ObservedFact) -> Observation {
        let (longitude_e6, latitude_e6) = match site {
            "tokyo" => (139_692_000, 35_690_000),
            "boston" => (-71_059_000, 42_360_000),
            _ => (2_352_000, 48_857_000),
        };
        Observation {
            origin: Origin {
                site_id: site.into(),
                longitude_e6,
                latitude_e6,
            },
            subject_id: subject.into(),
            fact,
        }
    }
    fn loco(runs: u32, days: u32) -> ObservedFact {
        ObservedFact::FirstWorkingLocomotive {
            unassisted_loaded_rail_runs: runs,
            distinct_operating_days: days,
        }
    }
    fn railway(regions: u32, trips: u32) -> ObservedFact {
        ObservedFact::InterregionalRailNetwork {
            regions_on_connected_rail_network: regions,
            completed_scheduled_interregional_freights: trips,
        }
    }

    #[test]
    fn all_catalog_entries_have_specific_typed_facts_and_palette() {
        let c = cat();
        assert_eq!(c.definitions().len(), 17);
        let counts = [
            Category::IndustryEnergy,
            Category::TransportCommunication,
            Category::Warfare,
            Category::InstitutionsIdeas,
        ]
        .map(|k| c.definitions().filter(|d| d.category == k).count());
        assert_eq!(counts, [4, 6, 3, 4]);
        for d in c.definitions() {
            let mut observer = MilestoneObserver::default();
            let origin = report("tokyo", "observed subject", d.requires.clone());
            let notice = observer.close_day(5, &[origin.clone()], &c).unwrap();
            assert_eq!(notice.comets.len(), 1);
            let comet = &notice.comets[0];
            assert_eq!(
                (&comet.milestone_id, &comet.title, &comet.chronicle_summary),
                (&d.id, &d.title, &d.summary)
            );
            assert_eq!(
                (&comet.origin, comet.color),
                (&origin.origin, d.category.color())
            );
            for (k, _) in serde_json::to_value(&d.requires)
                .unwrap()
                .as_object()
                .unwrap()
                .iter()
                .filter(|(k, _)| *k != "kind")
            {
                let mut below = serde_json::to_value(&d.requires).unwrap();
                below[k] = json!(below[k].as_u64().unwrap() - 1);
                let near = report("tokyo", "near miss", serde_json::from_value(below).unwrap());
                assert!(
                    MilestoneObserver::default()
                        .close_day(1, &[near], &c)
                        .unwrap()
                        .comets
                        .is_empty(),
                    "{}: {}",
                    d.id,
                    k
                );
            }
        }
    }
    #[test]
    fn locomotive_is_not_a_rail_network_and_incomplete_evidence_never_pools() {
        let mut state = MilestoneObserver::default();
        let c = cat();
        let partial = [
            report("paris", "engine-a", loco(20, 1)),
            report("paris", "engine-b", loco(1, 20)),
        ];
        assert_eq!(
            state.close_day(0, &partial, &c).unwrap(),
            Bulletin::default()
        );
        let first = state
            .close_day(
                1,
                &[
                    report("paris", "engine-a", loco(20, 2)),
                    report("tokyo", "line", railway(1, 500)),
                ],
                &c,
            )
            .unwrap();
        assert_eq!(first.comets.len(), 1);
        assert_eq!(first.comets[0].milestone_id, "first_working_locomotive");
        assert!(state
            .close_day(2, &[report("tokyo", "line", railway(3, 0))], &c)
            .unwrap()
            .comets
            .is_empty());
        let network = state
            .close_day(3, &[report("tokyo", "line", railway(3, 5))], &c)
            .unwrap();
        assert_eq!(network.comets[0].milestone_id, "interregional_rail_network");
    }
    #[test]
    fn constitutional_change_alone_or_stability_alone_is_not_a_settlement() {
        let c = cat();
        let observed = |a, days| {
            report(
                "boston",
                "polity",
                ObservedFact::ConstitutionalSettlement {
                    enacted_regime_changing_amendments: a,
                    consecutive_days_new_regime_in_force: days,
                },
            )
        };
        let mut state = MilestoneObserver::default();
        assert!(state
            .close_day(0, &[observed(1, 0)], &c)
            .unwrap()
            .signals
            .is_empty());
        assert!(state
            .close_day(179, &[observed(0, 900)], &c)
            .unwrap()
            .comets
            .is_empty());
        assert_eq!(
            state
                .close_day(180, &[observed(1, 180)], &c)
                .unwrap()
                .comets[0]
                .color,
            CometColor::Red
        );
    }
    #[test]
    fn simultaneous_origins_local_and_global_deduplication_survive_reload() {
        let c = cat();
        let mut facts = vec![
            report("tokyo", "engine", loco(3, 3)),
            report("boston", "z-engine", loco(5, 3)),
            report("boston", "a-engine", loco(2, 2)),
            report("paris", "net", railway(3, 12)),
        ];
        let mut s1 = MilestoneObserver::default();
        let mut s2 = s1.clone();
        let t1 = s1.close_day(9, &facts, &c).unwrap();
        facts.reverse();
        assert_eq!(t1, s2.close_day(9, &facts, &c).unwrap());
        assert_eq!(t1.comets.len(), 2);
        assert_eq!(t1.comets[0].origin.site_id, "boston");
        assert_eq!(s1.chronicle().entries()[0].subject_id, "a-engine");
        let bytes = serde_json::to_vec(&s1).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&s2).unwrap());
        let mut loaded: MilestoneObserver = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(serde_json::to_vec(&loaded).unwrap(), bytes);
        assert_eq!(
            loaded.close_day(10, &facts, &c).unwrap(),
            Bulletin::default()
        );
        assert_eq!(loaded.chronicle().entries().len(), 2);
    }
    #[test]
    fn silent_opening_history_prevents_reannouncement_at_1900_start() {
        let c = cat();
        let mut state = MilestoneObserver::default();
        let prior = [report("paris", "old-engine", loco(2, 2))];
        state.seed_history(-100, &prior, &c).unwrap();
        assert_eq!(state.chronicle().entries()[0].day, -100);
        assert_eq!(state.close_day(0, &prior, &c).unwrap(), Bulletin::default());
        assert!(state.seed_history(1, &prior, &c).is_err());
    }
    #[test]
    fn output_contains_only_ephemeral_comets_and_news_not_global_grants() {
        use AwarenessTopic::*;
        let c = cat();
        let mut state = MilestoneObserver::default();
        let notices = state
            .close_day(
                1,
                &[report(
                    "tokyo",
                    "air unit",
                    ObservedFact::OperationalMilitaryAviation {
                        standing_air_unit_service_days: 30,
                        completed_air_service_assignments: 3,
                    },
                )],
                &c,
            )
            .unwrap();
        let keys = |v: Value| {
            v.as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>()
        };
        let expected = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
        assert_eq!(
            keys(serde_json::to_value(&notices).unwrap()),
            expected(&["comets", "signals"])
        );
        let signal = &notices.signals[0];
        assert_eq!(
            signal.topics,
            [
                News,
                Recognition,
                Debate,
                ConsiderImitating,
                ConsiderRestricting
            ]
        );
        assert_eq!(
            keys(serde_json::to_value(signal).unwrap()),
            expected(&["milestone_id", "day", "origin", "topics"])
        );
        assert_eq!(notices.comets[0].color, CometColor::Iron);
        assert_eq!(
            keys(serde_json::to_value(&state).unwrap()),
            expected(&["last_closed_day", "live_started", "chronicle"])
        );
        assert_eq!(state.chronicle().entries().len(), 1);
    }
    #[test]
    fn rejects_ambiguous_or_bad_batches_before_committing_anything() {
        let c = cat();
        let mut state = MilestoneObserver::default();
        let good = report("boston", "engine", loco(2, 2));
        let mut invalid = report("paris", "net", railway(3, 5));
        invalid.origin.latitude_e6 = 91_000_000;
        let mut conflict = report("boston", "net", railway(3, 5));
        conflict.origin.longitude_e6 += 1;
        for bad in [invalid, conflict, good.clone()] {
            assert!(state.close_day(0, &[good.clone(), bad], &c).is_err());
            assert_eq!(state, MilestoneObserver::default());
        }
        assert_eq!(state.close_day(0, &[good], &c).unwrap().comets.len(), 1);
        assert!(state.close_day(0, &[], &c).is_err());
        assert!(state.close_day(-1, &[], &c).is_err());
        let mut save = serde_json::to_value(&state).unwrap();
        let entries = save["chronicle"]["entries"].as_array_mut().unwrap();
        entries.push(entries[0].clone());
        assert!(serde_json::from_value::<MilestoneObserver>(save).is_err());
    }
    #[test]
    fn rejects_malformed_catalog_or_effect_payload() {
        let raw: Value = serde_json::from_str(include_str!(
            "../../../../data/tech_v2/milestones_1900.json"
        ))
        .unwrap();
        for (field, bad) in [
            ("id", json!("interregional_rail_network")),
            ("category", json!("warfare")),
            ("give_blueprint", json!(true)),
        ] {
            let mut v = raw.clone();
            v["milestones"][0][field] = bad;
            assert!(MilestoneCatalog::parse(&v.to_string()).is_err());
        }
        let mut v = raw.clone();
        v["milestones"][0]["requires"]["linked_process_stages"] = json!(0);
        assert!(MilestoneCatalog::parse(&v.to_string()).is_err());
        let mut v = raw.clone();
        v["milestones"][1] = v["milestones"][0].clone();
        assert!(MilestoneCatalog::parse(&v.to_string()).is_err());
        let mut v = raw.clone();
        v["milestones"].as_array_mut().unwrap().truncate(14);
        assert!(MilestoneCatalog::parse(&v.to_string()).is_err());
    }
}
