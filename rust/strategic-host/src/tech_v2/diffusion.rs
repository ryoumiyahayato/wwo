//! Settlement-local technology acquisition, independent of the macro engine.
//!
//! One tick consumes *facts from this day*, not country adjacency, wealth, or a
//! standing promise of a shipment/hire. The caller supplies stable locality and
//! technology keys, thresholds for that process, and ledger-backed observations.
//! The only output is technical eligibility: never equipment, workers, an
//! owned blueprint, an operating factory or a production modifier.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

const SCALE: u64 = 10_000;

/// Locality is a stable market/site key supplied by the map adapter, not an
/// ordinal indicating village, city, province or capital.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Site {
    pub country: u16,
    pub locality: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Openness(u16);

impl Openness {
    pub const CLOSED: Self = Self(0);
    pub const OPEN: Self = Self(10_000);

    pub fn from_basis_points(value: u16) -> Option<Self> {
        (value <= Self::OPEN.0).then_some(Self(value))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Thresholds {
    /// Units of qualified trial work (validated repetitions, not funds).
    pub independent: NonZeroU32,
    /// Hands-on use/repair units required for this type of equipment.
    pub reverse: NonZeroU32,
    /// Productive contacts required for adoption at a particular locality.
    pub contact: NonZeroU32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TrialInputs {
    pub materials: bool,
    pub fitted_equipment: bool,
    pub skilled_people: bool,
}

impl TrialInputs {
    /// An embargo is intentionally not an argument.
    pub fn can_start_independently(self) -> bool {
        self.materials && self.fitted_equipment && self.skilled_people
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportedAccess {
    /// Already held locally, by ordinary import or an in-game illicit transfer.
    /// Today's border policy cannot erase the object or past practice.
    LocalStock,
    /// Access depends on an active inbound service today. At most this share
    /// of its offered hands-on units can actually be used; no delivery is
    /// generated or posted to inventory here.
    InboundService { link_capacity: Openness },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transfer {
    /// A completed game transaction: the engineer arrived and knows this
    /// particular process. Offers, salaries and promises alone do not qualify.
    EngineerArrived { knows_process: bool },
    /// A copy has actually arrived (purchase, transfer, or intelligence event).
    /// A destroyed/unreadable paper cannot convey knowledge.
    CopyInCustody { legible: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContactChannel {
    ArtisanMigration,
    PortTrade,
    RailCaravan,
}

/// The adapter emits one directed edge *when contact actually takes place*.
/// There is no implicit connectivity between places sharing a country.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contact {
    pub from: Site,
    pub channel: ContactChannel,
    pub encounters: u32,
    pub link_capacity: Openness,
    pub local_demand: bool,
    pub can_adopt_locally: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activity {
    Trial {
        inputs: TrialInputs,
        validated_work: u32,
    },
    /// Evidence is for a specific imported physical specimen, not ownership of
    /// any arbitrary import. Neither an invoice alone nor unused stock trains.
    ImportedPractice {
        source_country: u16,
        access: ImportedAccess,
        use_units: u32,
        repair_units: u32,
    },
    /// A verified holder is present today; repeat this snapshot while present.
    /// Moving a person or copy away does not leave a free permanent skill.
    Acquired(Transfer),
    Encounter(Contact),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    pub tech: String,
    pub at: Site,
    pub activity: Activity,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DaySnapshot {
    /// Directed external access (origin export policy and recipient isolation
    /// combined upstream). Omitted pairs are open, domestic access is local.
    pub border: BTreeMap<(u16, u16), Openness>,
    /// Stable occurrence ID, unique for the day. A single repair/encounter is
    /// not a fresh event merely because another consumer read the same ledger.
    pub events: BTreeMap<u64, Observation>,
}

impl DaySnapshot {
    fn capacity(&self, from: u16, to: u16, link: Openness) -> u64 {
        let policy = if from == to {
            Openness::OPEN
        } else {
            self.border
                .get(&(from, to))
                .copied()
                .unwrap_or(Openness::OPEN)
        };
        u64::from(policy.0.min(link.0))
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum Path {
    IndependentTrial,
    ReversePractice,
    PersonOrCopy,
    DirectContact,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LocalLearning {
    // Fixed point preserves small repeated contacts on almost-closed routes.
    earned: BTreeMap<Path, u64>,
    mastered: bool,
    holder_present: bool,
}

impl LocalLearning {
    pub fn earned_basis_units(&self, path: Path) -> u64 {
        self.earned.get(&path).copied().unwrap_or(0)
    }

    pub fn eligible(&self) -> bool {
        self.mastered || self.holder_present
    }
}

pub type Discovery = BTreeMap<(Site, String), BTreeSet<Path>>;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Diffusion {
    last_day: Option<u32>,
    #[serde(with = "ordered_local")]
    local: BTreeMap<(Site, String), LocalLearning>,
}

// JSON object keys cannot represent (site, technology). Encode strictly
// ordered rows instead; corrupt duplicate keys must not overwrite learning.
mod ordered_local {
    use super::*;
    type Key = (Site, String);
    pub fn serialize<S: serde::Serializer>(map: &BTreeMap<Key, LocalLearning>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(map)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<Key, LocalLearning>, D::Error> {
        let rows = Vec::<(Key, LocalLearning)>::deserialize(d)?;
        let mut map = BTreeMap::new();
        for (key, value) in rows {
            if key.1.trim().is_empty() || map.last_key_value().is_some_and(|(prev, _)| prev >= &key) {
                return Err(serde::de::Error::custom("invalid or unordered local learning key"));
            }
            map.insert(key, value);
        }
        Ok(map)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StepError {
    DayIsNotNext { previous: u32, supplied: u32 },
    UnknownTechnology(String),
}

impl Diffusion {
    pub(super) fn last_closed_day(&self) -> Option<u32> { self.last_day }

    /// Import an already attested holder/process at its actual locality.
    pub fn seed_existing(&mut self, at: Site, tech: &str) {
        self.local
            .entry((at, tech.to_owned()))
            .or_default()
            .mastered = true;
    }

    pub fn learning(&self, at: Site, tech: &str) -> Option<&LocalLearning> {
        self.local.get(&(at, tech.to_owned()))
    }

    pub fn eligible(&self, at: Site, tech: &str) -> bool {
        self.learning(at, tech).is_some_and(LocalLearning::eligible)
    }

    /// All edges read opening-day eligibility. Batched updates are committed
    /// only after every observation validates, so input order cannot yield
    /// same-tick transitive diffusion or a partly accepted day.
    pub fn advance(
        &mut self,
        day: u32,
        rules: &BTreeMap<String, Thresholds>,
        snapshot: &DaySnapshot,
    ) -> Result<Discovery, StepError> {
        if let Some(previous) = self.last_day {
            if previous.checked_add(1) != Some(day) {
                return Err(StepError::DayIsNotNext {
                    previous,
                    supplied: day,
                });
            }
        }
        let mut gains = BTreeMap::<(Site, String, Path), u64>::new();
        let mut present = BTreeSet::new();
        for o in snapshot.events.values() {
            if matches!(
                o.activity,
                Activity::Acquired(
                    Transfer::EngineerArrived {
                        knows_process: true
                    } | Transfer::CopyInCustody { legible: true }
                )
            ) {
                present.insert((o.at, o.tech.clone()));
            }
        }
        for observation in snapshot.events.values() {
            let Observation { tech, at, activity } = observation;
            if !rules.contains_key(tech) {
                return Err(StepError::UnknownTechnology(tech.clone()));
            }
            if self.learning(*at, tech).is_some_and(|x| x.mastered) {
                continue;
            }
            let (path, units) = match *activity {
                Activity::Trial {
                    inputs,
                    validated_work,
                } if inputs.can_start_independently() => {
                    (Path::IndependentTrial, u64::from(validated_work) * SCALE)
                }
                Activity::ImportedPractice {
                    source_country,
                    access,
                    use_units,
                    repair_units,
                } if source_country != at.country => {
                    let rate = match access {
                        ImportedAccess::LocalStock => SCALE,
                        ImportedAccess::InboundService { link_capacity } => {
                            snapshot.capacity(source_country, at.country, link_capacity)
                        }
                    };
                    (
                        Path::ReversePractice,
                        (u64::from(use_units) + u64::from(repair_units)) * rate,
                    )
                }
                Activity::Acquired(
                    Transfer::EngineerArrived {
                        knows_process: true,
                    }
                    | Transfer::CopyInCustody { legible: true },
                ) => (Path::PersonOrCopy, SCALE),
                Activity::Encounter(c)
                    if c.from != *at
                        && c.local_demand
                        && c.can_adopt_locally
                        && self.learning(c.from, tech).is_some_and(|local| {
                            local.mastered
                                || (local.holder_present
                                    && present.contains(&(c.from, tech.clone())))
                        }) =>
                {
                    let rate = snapshot.capacity(c.from.country, at.country, c.link_capacity);
                    (Path::DirectContact, u64::from(c.encounters) * rate)
                }
                _ => continue,
            };
            if units > 0 {
                let total = gains.entry((*at, tech.clone(), path)).or_default();
                *total = total.saturating_add(units);
            }
        }
        let mut discoveries = Discovery::new();
        let previously_eligible: BTreeSet<_> = gains
            .keys()
            .filter_map(|(s, t, _)| self.eligible(*s, t).then(|| (*s, t.clone())))
            .collect();
        for local in self.local.values_mut() {
            local.holder_present = false;
            local.earned.remove(&Path::PersonOrCopy);
        }
        for ((site, tech, path), units) in gains {
            let t = rules[&tech];
            let limit = SCALE
                * match path {
                    Path::IndependentTrial => u64::from(t.independent.get()),
                    Path::ReversePractice => u64::from(t.reverse.get()),
                    Path::PersonOrCopy => 1,
                    Path::DirectContact => u64::from(t.contact.get()),
                };
            let local = self.local.entry((site, tech.clone())).or_default();
            let progress = local.earned.entry(path).or_default();
            *progress = progress.saturating_add(units).min(limit);
            if *progress >= limit {
                if path == Path::PersonOrCopy {
                    local.holder_present = true;
                } else {
                    local.mastered = true;
                }
                if !previously_eligible.contains(&(site, tech.clone())) {
                    discoveries.entry((site, tech)).or_default().insert(path);
                }
            }
        }
        self.last_day = Some(day);
        Ok(discoveries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FR: Site = Site {
        country: 1,
        locality: 10,
    };
    const RU_PORT: Site = Site {
        country: 2,
        locality: 20,
    };
    const RU_INLAND: Site = Site {
        country: 2,
        locality: 21,
    };
    const PROCESS: &str = "workshop_pump";

    fn rules() -> BTreeMap<String, Thresholds> {
        let four = NonZeroU32::new(4).unwrap();
        BTreeMap::from([(
            PROCESS.into(),
            Thresholds {
                independent: four,
                reverse: four,
                contact: four,
            },
        )])
    }

    fn observe(at: Site, activity: Activity) -> Observation {
        Observation {
            tech: PROCESS.to_owned(),
            at,
            activity,
        }
    }

    fn snapshot(
        events: impl IntoIterator<Item = (u64, Observation)>,
        rate: Openness,
    ) -> DaySnapshot {
        DaySnapshot {
            border: BTreeMap::from([((FR.country, RU_PORT.country), rate)]),
            events: events.into_iter().collect(),
        }
    }

    fn trial(work: u32) -> Activity {
        Activity::Trial {
            inputs: TrialInputs {
                materials: true,
                fitted_equipment: true,
                skilled_people: true,
            },
            validated_work: work,
        }
    }

    fn equipment(access: ImportedAccess, used: u32, repaired: u32) -> Activity {
        Activity::ImportedPractice {
            source_country: FR.country,
            access,
            use_units: used,
            repair_units: repaired,
        }
    }

    fn contact(from: Site) -> Contact {
        Contact {
            from,
            channel: ContactChannel::PortTrade,
            encounters: 4,
            link_capacity: Openness::OPEN,
            local_demand: true,
            can_adopt_locally: true,
        }
    }

    #[test]
    fn french_embargo_does_not_veto_independent_russian_work() {
        let mut sim = Diffusion::default();
        sim.seed_existing(FR, PROCESS);
        let day = snapshot([(1, observe(RU_PORT, trial(2)))], Openness::CLOSED);
        assert!(sim.advance(1, &rules(), &day).unwrap().is_empty());
        let reached = sim.advance(2, &rules(), &day).unwrap();
        assert_eq!(
            reached[&(RU_PORT, PROCESS.into())],
            BTreeSet::from([Path::IndependentTrial])
        );
        assert!(!sim.eligible(RU_INLAND, PROCESS));
    }

    #[test]
    fn trials_without_real_prerequisites_or_validated_work_never_advance() {
        for (materials, fitted_equipment, skilled_people, work) in [
            (false, true, true, 4),
            (true, false, true, 4),
            (true, true, false, 4),
            (true, true, true, 0),
        ] {
            let mut sim = Diffusion::default();
            let activity = Activity::Trial {
                inputs: TrialInputs {
                    materials,
                    fitted_equipment,
                    skilled_people,
                },
                validated_work: work,
            };
            sim.advance(
                1,
                &rules(),
                &snapshot([(2, observe(RU_PORT, activity))], Openness::OPEN),
            )
            .unwrap();
            assert!(sim.learning(RU_PORT, PROCESS).is_none());
        }
    }

    #[test]
    fn imported_specimen_needs_real_use_and_repair_and_survives_route_closure() {
        let mut sim = Diffusion::default();
        let held = ImportedAccess::LocalStock;
        for (day, (used, repaired)) in [(0, 0), (1, 1), (0, 2)].into_iter().enumerate() {
            let day = day as u32 + 1;
            let reached = sim
                .advance(
                    day,
                    &rules(),
                    &snapshot(
                        [(7, observe(RU_PORT, equipment(held, used, repaired)))],
                        Openness::CLOSED,
                    ),
                )
                .unwrap();
            if day < 3 {
                assert!(reached.is_empty());
            } else {
                assert_eq!(
                    reached[&(RU_PORT, PROCESS.into())],
                    BTreeSet::from([Path::ReversePractice])
                );
            }
        }
    }

    #[test]
    fn port_can_learn_directly_before_inland_capital_and_no_instant_second_hop() {
        let mut sim = Diffusion::default();
        sim.seed_existing(FR, PROCESS);
        let mut onward = contact(RU_PORT);
        onward.channel = ContactChannel::RailCaravan;
        let day = snapshot(
            [
                (2, observe(RU_PORT, Activity::Encounter(contact(FR)))),
                (1, observe(RU_INLAND, Activity::Encounter(onward))),
            ],
            Openness::OPEN,
        );
        let first = sim.advance(1, &rules(), &day).unwrap();
        assert!(first.contains_key(&(RU_PORT, PROCESS.into())));
        assert!(!sim.eligible(RU_INLAND, PROCESS));
        let second = sim.advance(2, &rules(), &day).unwrap();
        assert!(second.contains_key(&(RU_INLAND, PROCESS.into())));
    }

    #[test]
    fn demand_adoption_and_an_active_knowledgeable_contact_are_required() {
        for failure in 0..5 {
            let mut sim = Diffusion::default();
            if failure != 2 {
                sim.seed_existing(FR, PROCESS);
            }
            let mut c = contact(FR);
            match failure {
                0 => c.local_demand = false,
                1 => c.can_adopt_locally = false,
                2 => (),
                3 => c.encounters = 0,
                _ => c.link_capacity = Openness::CLOSED,
            }
            sim.advance(
                1,
                &rules(),
                &snapshot(
                    [(1, observe(RU_PORT, Activity::Encounter(c)))],
                    Openness::OPEN,
                ),
            )
            .unwrap();
            assert!(!sim.eligible(RU_PORT, PROCESS));
        }
    }

    #[test]
    fn isolation_reduces_route_practice_and_contact_but_not_local_research() {
        for (border, fraction) in [
            (Openness::OPEN, 10_000),
            (Openness::from_basis_points(1_000).unwrap(), 1_000),
            (Openness::CLOSED, 0),
        ] {
            let mut sim = Diffusion::default();
            sim.seed_existing(FR, PROCESS);
            let incoming = ImportedAccess::InboundService {
                link_capacity: Openness::OPEN,
            };
            sim.advance(
                1,
                &rules(),
                &snapshot(
                    [
                        (1, observe(RU_PORT, equipment(incoming, 1, 1))),
                        (
                            2,
                            observe(
                                RU_PORT,
                                Activity::Encounter(Contact {
                                    encounters: 2,
                                    ..contact(FR)
                                }),
                            ),
                        ),
                        (3, observe(RU_PORT, trial(2))),
                    ],
                    border,
                ),
            )
            .unwrap();
            let local = sim.learning(RU_PORT, PROCESS).unwrap();
            assert_eq!(
                local.earned_basis_units(Path::ReversePractice),
                2 * fraction
            );
            assert_eq!(local.earned_basis_units(Path::DirectContact), 2 * fraction);
            assert_eq!(local.earned_basis_units(Path::IndependentTrial), 2 * SCALE);
        }
        assert!(Openness::from_basis_points(10_001).is_none());
    }

    #[test]
    fn completed_person_or_copy_transfer_gives_only_presence_based_eligibility() {
        for transfer in [
            Transfer::EngineerArrived {
                knows_process: true,
            },
            Transfer::CopyInCustody { legible: true },
        ] {
            let mut sim = Diffusion::default();
            sim.seed_existing(FR, PROCESS);
            let present = snapshot(
                [(3, observe(RU_PORT, Activity::Acquired(transfer)))],
                Openness::CLOSED,
            );
            assert_eq!(
                sim.advance(1, &rules(), &present).unwrap()[&(RU_PORT, PROCESS.into())],
                BTreeSet::from([Path::PersonOrCopy])
            );
            assert!(sim.advance(2, &rules(), &present).unwrap().is_empty());
            assert!(sim.eligible(RU_PORT, PROCESS));
            sim.advance(3, &rules(), &DaySnapshot::default()).unwrap();
            assert!(!sim.eligible(RU_PORT, PROCESS));
            assert!(sim.eligible(FR, PROCESS));
        }
        for transfer in [
            Transfer::EngineerArrived {
                knows_process: false,
            },
            Transfer::CopyInCustody { legible: false },
        ] {
            let mut sim = Diffusion::default();
            sim.advance(
                1,
                &rules(),
                &snapshot(
                    [(1, observe(RU_PORT, Activity::Acquired(transfer)))],
                    Openness::OPEN,
                ),
            )
            .unwrap();
            assert!(!sim.eligible(RU_PORT, PROCESS));
        }
    }

    #[test]
    fn departed_holder_is_not_a_contact_source_but_local_learning_is_retained() {
        let mut sim = Diffusion::default();
        let person = Activity::Acquired(Transfer::EngineerArrived {
            knows_process: true,
        });
        sim.advance(
            1,
            &rules(),
            &snapshot([(1, observe(FR, person))], Openness::OPEN),
        )
        .unwrap();
        sim.advance(
            2,
            &rules(),
            &snapshot(
                [(2, observe(RU_PORT, Activity::Encounter(contact(FR))))],
                Openness::OPEN,
            ),
        )
        .unwrap();
        assert!(!sim.eligible(RU_PORT, PROCESS));
        sim.advance(
            3,
            &rules(),
            &snapshot(
                [(1, observe(FR, person)), (2, observe(FR, trial(4)))],
                Openness::OPEN,
            ),
        )
        .unwrap();
        sim.advance(4, &rules(), &DaySnapshot::default()).unwrap();
        assert!(sim.eligible(FR, PROCESS));
    }

    #[test]
    fn restricted_route_retains_fractional_progress_and_border_is_directional() {
        let mut sim = Diffusion::default();
        sim.seed_existing(FR, PROCESS);
        let day = snapshot(
            [(1, observe(RU_PORT, Activity::Encounter(contact(FR))))],
            Openness::from_basis_points(2_500).unwrap(),
        );
        for i in 1..4 {
            assert!(sim.advance(i, &rules(), &day).unwrap().is_empty());
        }
        assert!(sim
            .advance(4, &rules(), &day)
            .unwrap()
            .contains_key(&(RU_PORT, PROCESS.into())));
        let domestic = snapshot([], Openness::CLOSED);
        assert_eq!(
            domestic.capacity(RU_PORT.country, FR.country, Openness::OPEN),
            SCALE
        );
        assert_eq!(
            domestic.capacity(RU_PORT.country, RU_INLAND.country, Openness::OPEN),
            SCALE
        );
    }

    #[test]
    fn result_and_concurrent_credit_do_not_depend_on_observation_order_or_event_ids() {
        let entries = [
            observe(RU_PORT, trial(2)),
            observe(RU_PORT, trial(2)),
            observe(RU_PORT, equipment(ImportedAccess::LocalStock, 1, 3)),
            observe(RU_PORT, Activity::Encounter(contact(FR))),
        ];
        let mut a = Diffusion::default();
        a.seed_existing(FR, PROCESS);
        let mut b = a.clone();
        let da = snapshot((0..).zip(entries.iter().cloned()), Openness::OPEN);
        let db = snapshot((0..).zip(entries.iter().rev().cloned()), Openness::OPEN);
        let out = a.advance(1, &rules(), &da).unwrap();
        assert_eq!(out, b.advance(1, &rules(), &db).unwrap());
        assert_eq!(
            out[&(RU_PORT, PROCESS.into())],
            BTreeSet::from([
                Path::IndependentTrial,
                Path::ReversePractice,
                Path::DirectContact
            ])
        );
        assert_eq!(a, b);
    }

    #[test]
    fn invalid_event_or_replayed_day_cannot_partly_apply_work_or_expire_a_holder() {
        let mut sim = Diffusion::default();
        let present = Activity::Acquired(Transfer::CopyInCustody { legible: true });
        sim.advance(
            8,
            &rules(),
            &snapshot([(1, observe(RU_PORT, present))], Openness::OPEN),
        )
        .unwrap();
        let before = sim.clone();
        let bad = Observation {
            tech: "unknown".into(),
            ..observe(RU_INLAND, trial(1))
        };
        assert!(matches!(
            sim.advance(
                9,
                &rules(),
                &snapshot(
                    [(1, observe(RU_INLAND, trial(1))), (2, bad)],
                    Openness::OPEN
                )
            ),
            Err(StepError::UnknownTechnology(_))
        ));
        assert_eq!(sim, before);
        for day in [8, 10] {
            assert!(matches!(
                sim.advance(day, &rules(), &DaySnapshot::default()),
                Err(StepError::DayIsNotNext { .. })
            ));
            assert_eq!(sim, before);
        }
    }
}
