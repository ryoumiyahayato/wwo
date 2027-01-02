use super::*;

impl InitialWorld {
    pub(super) fn observe_armoured_formations(&self, day: i64, facts: &mut Vec<MilestoneObservation>) {
        if self.live_technology_v2().chronicle().entries().iter()
            .any(|entry| entry.milestone_id == "mechanized_formation")
        {
            return;
        }
        for (owner, lead, wing, [lon, lat], assignments) in self.completed_armoured_formations(day) {
            // Only the second success is a new first. Later sorties must
            // not date an already established formation to a newer save.
            if assignments != 2 { continue; }
            facts.push(MilestoneObservation {
                origin: Origin {
                    site_id: format!("rally:{lead}:{wing}"),
                    longitude_e6: (lon * 1_000_000.).round() as i32,
                    latitude_e6: (lat * 1_000_000.).round() as i32,
                },
                subject_id: owner.to_owned(),
                fact: ObservedFact::MechanizedFormation {
                    active_armored_units_in_formation: 2,
                    completed_formation_assignments: assignments,
                },
            });
        }
    }
}
