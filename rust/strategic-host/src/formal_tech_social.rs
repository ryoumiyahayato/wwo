//! Social research with a funded adopter. Reference topics in society.json
//! have no research price, capability or booking authority.
use super::InitialWorld;
use crate::formal_population::skill_pipeline::TERM;

enum Requirement { Primary, Apprenticeship }

pub(super) struct Trial {
    use_case: Requirement,
    pub id: &'static str,
    pub direction: &'static str,
    pub days: u16,
    pub basis: &'static str,
}

// Simulation cycles follow the actual three-term literacy curriculum and
// twelve-term trade certificate. A completed study confers neither credential.
pub(super) const TRIALS: &[Trial] = &[
    Trial { use_case: Requirement::Primary, id: "public_primary_schools", direction: "education",
        days: (3 * TERM) as u16, basis: "初等教学三学期" },
    Trial { use_case: Requirement::Apprenticeship, id: "vocational_education", direction: "education",
        days: (12 * TERM) as u16, basis: "技工实习十二学期" },
];

pub(super) fn trial(id: &str) -> bool { TRIALS.iter().any(|t| t.id == id) }

impl InitialWorld {
    pub(super) fn social_research_subjects(&self, owner: &str) -> impl Iterator<Item = &'static str> {
        let [basic, practical] = self.school_research_conditions(owner);
        let day = self.clock.current_day();
        let apprentice = practical && self.technology_known_by(owner, "public_primary_schools", day);
        TRIALS.iter().filter_map(move |trial| {
            let eligible = match trial.use_case {
                Requirement::Primary => basic,
                Requirement::Apprenticeship => apprentice,
            };
            eligible.then_some(trial.id)
        })
    }
}
