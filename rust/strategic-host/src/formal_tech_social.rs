//! Social research with a funded adopter. Reference topics in society.json
//! have no research price, capability or booking authority.
use super::InitialWorld;
use crate::formal_population::skill_pipeline::TERM;

enum Requirement { Institute, Planning, Protection, Poll, Primary, Apprenticeship, Members, Press, Postal, Daily, Agency, Reporting, Library, Prices, Housing, Evening, Adult }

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
    Trial { use_case: Requirement::Institute, id:"university_research_institutes", direction:"education",
        days: (3 * TERM) as u16, basis:"沿用本地三学期初等教学试办期，核对合作厂班、课时与结算" },
    Trial { use_case: Requirement::Planning, id:"economic_planning", direction:"economic_thought",
        days: 4 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis:"人口制表九十日按四周市政燃煤评审期进位" },
    Trial { use_case: Requirement::Protection, id:"trade_protection", direction:"economic_thought",
        days: 2 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis:"两个四周税则评审期核对销路与到岸投入" },
    Trial { use_case: Requirement::Poll, id:"sample_surveys", direction:"population_statistics",
        days: 4 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis:"人口制表九十日按四周听证期进位" },
    // A four-week teaching cycle uses four issues. Adult groups require
    // a second cycle for supervised practice, as in reading rooms.
    Trial { use_case: Requirement::Evening, id: "workers_evening_schools", direction: "education",
        days: 4 * 7, basis: "工会夜校四期教材试教" },
    Trial { use_case: Requirement::Adult, id: "adult_literacy", direction: "education",
        days: 8 * 7, basis: "成人识字两轮四期教材练习" },
    // Round the existing census (90) and vital register (85) cycles up to
    // four complete, comparable municipal reviews.
    Trial { use_case: Requirement::Prices, id: "cost_of_living_surveys", direction: "population_statistics",
        days: 4 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis: "人口制表九十日按四周市政审议期进位" },
    Trial { use_case: Requirement::Housing, id: "housing_surveys", direction: "public_health",
        days: 4 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis: "人口登记八十五日按四周市政审议期进位" },
    Trial { use_case: Requirement::Primary, id: "public_primary_schools", direction: "education",
        days: (3 * TERM) as u16, basis: "初等教学三学期" },
    Trial { use_case: Requirement::Apprenticeship, id: "vocational_education", direction: "education",
        days: (12 * TERM) as u16, basis: "技工实习十二学期" },
    // Round the 130-day budget audit up to whole four-week issue cycles.
    Trial { use_case: Requirement::Members, id: "member_audits", direction: "governance",
        days: 5 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis: "预算审计一百三十日按四周会务期进位" },
    // A pricing pilot covers four weekly editions. A reading room needs
    // two such local cycles for circulation and return, without free stock.
    Trial { use_case: Requirement::Press, id: "cheap_press", direction: "press",
        days: 4 * 7, basis: "四期周刊定价试办" },
    Trial { use_case: Requirement::Postal, id:"rural_post", direction:"postal_services",
        days: 4*7, basis:"沿用周刊试办的四个七日周期，核对异地订购和道路末段时效" },
    Trial { use_case: Requirement::Daily, id:"daily_newspapers", direction:"press",
        days: 4*7, basis:"沿用廉价报刊试办的四个周刊结算期，逐期核对城内增印及投递" },
    Trial { use_case: Requirement::Agency, id: "news_agencies", direction: "press",
        days: 4 * 7, basis: "沿用廉价报刊四期周刊试办周期核对跨埠电稿" },
    // A full subscription review followed by a four-issue follow-up cycle.
    Trial { use_case: Requirement::Reporting, id: "investigative_reporting", direction: "press",
        days: 2 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis: "会费四周核对和四期周刊跟进" },
    Trial { use_case: Requirement::Library, id: "public_libraries", direction: "cultural_policy",
        days: 8 * 7, basis: "两个四周借阅轮次" },
];

pub(super) fn trial(id: &str) -> bool { TRIALS.iter().any(|t| t.id == id) }

impl InitialWorld {
    pub(super) fn social_research_subjects(&self, owner: &str) -> impl Iterator<Item = &'static str> {
        let [basic, practical] = self.school_research_conditions(owner);
        let day = self.clock.current_day();
        let apprentice = practical && self.technology_known_by(owner, "public_primary_schools", day);
        let authorized=self.autonomous_civic_research_funds(owner).is_some();
        let institute=self.institute_site(owner);
        let planning=self.planning_research_site(owner);
        let protection=self.trade_protection_site(owner);
        let poll=authorized && self.chapter_sampling_site(owner);
        let reporting=authorized && self.reporting_opportunity(owner,false);
        let funded_members = authorized && self.audit_research_site(owner);
        let [press, library] = self.reading_research_sites(owner);
        let postal=authorized && self.rural_study_site(owner);
        let daily=authorized && press && self.daily_press_site(owner);
        let agency=authorized && press && self.agency_site(owner);
        let [evening, adult] = self.evening_research_sites(owner);
        let [prices, housing] = self.survey_research_sites(owner);
        TRIALS.iter().filter_map(move |trial| {
            let eligible = match trial.use_case {
                Requirement::Institute => institute,
                Requirement::Planning => planning,
                Requirement::Protection => protection,
                Requirement::Poll => poll,
                Requirement::Primary => basic,
                Requirement::Apprenticeship => apprentice,
                Requirement::Members => funded_members,
                Requirement::Press => authorized && press,
                Requirement::Agency => agency,
                Requirement::Postal => postal,
                Requirement::Daily => daily,
                Requirement::Reporting => reporting,
                Requirement::Library => authorized && library,
                Requirement::Evening => authorized && evening,
                Requirement::Adult => authorized && adult,
                Requirement::Prices => prices,
                Requirement::Housing => housing,
            };
            eligible.then_some(trial.id)
        })
    }
}
