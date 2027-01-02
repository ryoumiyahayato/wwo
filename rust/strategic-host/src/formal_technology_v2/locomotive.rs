use super::*;

const MILESTONE: &str = "first_working_locomotive";

fn observation((subject_id, origin): (String, Origin)) -> MilestoneObservation {
    MilestoneObservation {
        subject_id,
        origin,
        // Each pair contains two independently settled outgoing tickets,
        // with distinct dates of departure and of loaded delivery.
        fact: ObservedFact::FirstWorkingLocomotive {
            unassisted_loaded_rail_runs: 2,
            distinct_operating_days: 2,
        },
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn locomotive_recorded(&self) -> bool {
        self.live_technology_v2().chronicle().entries().iter().any(|e| e.milestone_id == MILESTONE)
    }

    pub(super) fn locomotive_facts(&mut self, minute: i64) -> Vec<MilestoneObservation> {
        if self.locomotive_recorded() {
            return Vec::new();
        }
        self.repeated_hauls(minute).into_iter().map(observation).collect()
    }
}

#[test]
fn locomotive_chronicle_restore_does_not_reannounce() {
    let mut state = TechV2State::from_opening_1900().unwrap();
    let catalog = MilestoneCatalog::historical().unwrap();
    let pair = observation(("fixture:locomotive".into(), Origin {
        site_id: "place:york".into(), longitude_e6: -1_082_000, latitude_e6: 53_958_000,
    }));
    assert_eq!(state.close_milestone_day(5, &[pair.clone()], &catalog).unwrap().len(), 1);
    let mut restored: TechV2State = serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(restored.close_milestone_day(6, &[pair], &catalog).unwrap().is_empty());
    assert_eq!(state.chronicle(), restored.chronicle());
    let entry = &restored.chronicle().entries()[0];
    assert_eq!(entry.milestone_id, MILESTONE);
    assert_eq!(entry.day, 5);
}
