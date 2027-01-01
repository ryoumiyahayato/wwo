//! Social research with a funded adopter. Reference topics in society.json
//! have no research price, capability or booking authority.
use super::InitialWorld;
use crate::formal_population::skill_pipeline::TERM;

enum Requirement { FilmRules, Bilingual, PublicRadio, Relay, Radio, Coalition, Representation, Network, Clinic, Brief, Higher, Demand, Roads, Settlement, Appeals, Accounts, Arts, HomeRule, Institute, Planning, Protection, Primary, Apprenticeship, Prices, Housing, Civic(MemberUse), Rebuilding }
#[derive(Clone,Copy)]
enum MemberUse { Dialogue, RealLife, Montage, Newsreel, Film, Consumers, MineHours, Pool, Pension, Income, Injury, Sector, Secret, Relief, Enforcement, Arbitration, Works, Bargaining, Federation, Branch, Recall, Delegation, Poll, Members, Press, Postal, Illustrated, Daily, Agency, Reporting, Library, Exchange, Evening, Adult }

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
    Trial {use_case:Requirement::Civic(MemberUse::Dialogue),id:"sound_film",direction:"film",
        days:4*7,basis:"沿用四个放映周刊周期，核对双盘试录、异地实运和同步放盘"},
    Trial {use_case:Requirement::FilmRules,id:"cultural_censorship",direction:"cultural_policy",
        days:4*7,basis:"沿用四个放映周刊周期，核实公开首映、接映场和议会异议程序"},
    Trial {use_case:Requirement::Civic(MemberUse::RealLife),id:"documentary_film",direction:"film",
        days:4*7,basis:"沿用四期放映试制，凭实拍在建工地与实付工班制作纪实拷贝"},
    Trial {use_case:Requirement::Civic(MemberUse::RealLife),id:"neorealist_cinema",direction:"film",
        days:4*7,basis:"沿用四期放映试制，按和约后本区实租公屋和住房缺口实拍"},
    Trial {use_case:Requirement::Civic(MemberUse::Montage),id:"film_montage",direction:"film",
        days:4*7,basis:"参照电影放映四个周刊周期，核对同源两段剪接、字幕及重印"},
    Trial {use_case:Requirement::Civic(MemberUse::Newsreel),id:"newsreels",direction:"film",
        days:4*7,basis:"沿用短片放映四个周刊周期，核对现场开拍、冲印和异地加映"},
    Trial {use_case:Requirement::Civic(MemberUse::Film),id:"film_projection",direction:"film",
        days:4*7,basis:"四个周刊场地周期，核对试映工单、场租和巡回入场结算"},
    Trial {use_case:Requirement::Bilingual,id:"mother_tongue_education",direction:"cultural_policy",
        days:(3*TERM) as u16,basis:"沿用初等识字三学期，核对本地母语调查、双文师资和实付刊本"},
    Trial {use_case:Requirement::PublicRadio,id:"public_broadcasting_charters",direction:"broadcasting",
        days:2*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"两个四周议事周期，编排地方时段并核对播音班账公开口径"},
    Trial {use_case:Requirement::Relay,id:"national_broadcast_network",direction:"broadcasting",
        days:2*4*7,basis:"沿用两地各四期试播，核对双台占班、长途接通和同步听众"},
    Trial {use_case:Requirement::Radio,id:"radio_broadcasting",direction:"broadcasting",
        days:4*7,basis:"四个实付周刊周期，核对编辑时段、带电收发与会所共听"},
    Trial {use_case:Requirement::Network,id:"public_health_network",direction:"public_health",
        days:4*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"基层照护的两轮复审加两轮转诊及互助分账核验"},
    Trial { use_case:Requirement::Clinic,id:"community_clinics",direction:"public_health",
        days:2*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"两轮四周市政评审，登记缺口并核对照护班、卫生用品和公费" },
    Trial { use_case:Requirement::Civic(MemberUse::Illustrated),id:"illustrated_weeklies",direction:"press",
        days:4*7,basis:"沿用通讯社四期周报试行，核对现场交图、校印与订户图文教学" },
    Trial { use_case:Requirement::Brief,id:"wartime_press_censorship",direction:"press",
        days:4*7,basis:"沿用通讯社四期周刊试行，核对单份缓发与抗议解限" },
    Trial { use_case:Requirement::Demand,id:"effective_demand",direction:"economic_thought",
        days:4*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"沿用生活费用调查四轮预算评审，核对闲工、实付采购与四周短券本息" },
    Trial { use_case:Requirement::Roads,id:"public_works_planning",direction:"public_administration",
        days:2*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"两轮四周预算评审，核对同地救济、可用工班和道路工资" },
    Trial { use_case:Requirement::Settlement,id:"balance_of_payments_coordination",direction:"economic_thought",
        days:4*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"沿用国民收入核算四轮评审，按四周短券核对两国签署、实付与偿付条件" },
    Trial { use_case:Requirement::Accounts,id:"national_income_accounting",direction:"population_statistics",
        days:4*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"沿用生活费用调查四轮市政评审，分列家庭实收、产业工资与市政实付" },
    Trial { use_case:Requirement::Arts,id:"arts_funding",direction:"cultural_policy",
        days:crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"四周预算评审内核对四期夜校文艺刊款与名额" },
    Trial { use_case:Requirement::Higher,id:"public_higher_education",direction:"education",
        days:(3*TERM) as u16,basis:"沿用研究所三学期试办，工程证仍须二十四学期实习和授课" },
    Trial { use_case: Requirement::Institute, id:"university_research_institutes", direction:"education",
        days: (3 * TERM) as u16, basis:"沿用本地三学期初等教学试办期，核对合作厂班、课时与结算" },
    Trial { use_case:Requirement::Appeals,id:"administrative_appeals",direction:"public_administration",
        days:2 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"沿用地方自治的两轮四周评审，核对原授权和下级申诉"},
    Trial { use_case:Requirement::HomeRule,id:"local_self_government",direction:"public_administration",
        days:2 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"宗主议会与本地市政各一轮四周评审"},
    Trial { use_case: Requirement::Planning, id:"economic_planning", direction:"economic_thought",
        days: 4 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis:"人口制表九十日按四周市政燃煤评审期进位" },
    Trial { use_case: Requirement::Protection, id:"trade_protection", direction:"economic_thought",
        days: 2 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis:"两个四周税则评审期核对销路与到岸投入" },
    Trial { use_case: Requirement::Civic(MemberUse::Poll), id:"sample_surveys", direction:"population_statistics",
        days: 4 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis:"人口制表九十日按四周听证期进位" },
    // A four-week teaching cycle uses four issues. Adult groups require
    // a second cycle for supervised practice, as in reading rooms.
    Trial { use_case: Requirement::Civic(MemberUse::Evening), id: "workers_evening_schools", direction: "education",
        days: 4 * 7, basis: "工会夜校四期教材试教" },
    Trial { use_case: Requirement::Civic(MemberUse::Adult), id: "adult_literacy", direction: "education",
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
    Trial { use_case: Requirement::Civic(MemberUse::Delegation), id:"delegate_mandates", direction:"governance",
        days: crate::formal_bootstrap::council::MANDATE_DAYS, basis:"沿用会员决议三十日履约期，核对单项委任与用印" },
    Trial { use_case:Requirement::Civic(MemberUse::Pension),id:"old_age_insurance",direction:"social_security",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"沿用失业保险一轮三十日授权期，核对实薪缴存、配补和按月领取" },
    Trial { use_case:Requirement::Civic(MemberUse::Consumers),id:"cooperative_economics",direction:"economic_thought",
        days:2*crate::formal_bootstrap::council::MANDATE_DAYS,basis:"一轮出资采买和一轮结余审议，沿用会员委任期限" },
    Trial { use_case:Requirement::Civic(MemberUse::Pool),id:"integrated_social_insurance",direction:"social_security",
        days:2*crate::formal_bootstrap::council::MANDATE_DAYS, basis:"沿用养老与失业保障各一轮三十日授权期，核对实缴、异业担保与旧债" },
    Trial { use_case:Requirement::Civic(MemberUse::Income),id:"unemployment_insurance",direction:"social_security",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"一轮三十日授权期核对在岗投保、破产解约及三日口粮缺口" },
    Trial { use_case:Requirement::Civic(MemberUse::Injury),id:"industrial_injury_aid",direction:"social_security",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"按会员决议三十日履约期核对实名投保、工班与会费准备金" },
    Trial { use_case:Requirement::Civic(MemberUse::Sector),id:"sectoral_agreements",direction:"labour_relations",
        days:2*crate::formal_bootstrap::council::MANDATE_DAYS, basis:"两会各用三十日授权期核对同业工资底线与分厂签约" },
    Trial { use_case:Requirement::Coalition,id:"coalition_government",direction:"elections",
        days:2*TERM as u16,basis:"依两轮四周财政评审，核验联合提名及一档共同预算主张"},
    Trial { use_case:Requirement::Representation,id:"proportional_representation",direction:"elections",
        days:2*TERM as u16,basis:"按两轮四周财政评审，核验各区得票并比较总票分席"},
    Trial { use_case:Requirement::Civic(MemberUse::Secret),id:"secret_ballots",direction:"elections",
        days:crate::formal_bootstrap::council::RECALL_DAYS,basis:"两轮会员起草与审议期，分别核对封票和计票"},
    Trial { use_case: Requirement::Civic(MemberUse::Recall), id:"delegate_recall", direction:"governance",
        days:crate::formal_bootstrap::council::RECALL_DAYS, basis:"按两轮会员议程的起草与审议期核对任期、撤换及交接" },
    Trial { use_case:Requirement::Civic(MemberUse::Branch), id:"party_branches", direction:"elections",
        days:2*TERM as u16, basis:"依辖区听证周期，分会发议与全国代表复核各四周" },
    Trial { use_case:Requirement::Civic(MemberUse::Relief), id:"strike_funds", direction:"labour_relations",
        days:TERM as u16, basis:"沿用会费四周结算周期，核对出勤、实收和救济限额" },
    Trial { use_case:Requirement::Civic(MemberUse::Enforcement), id:"collective_agreement_enforcement", direction:"labour_relations",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"以会员决议三十日履约期核对原班、普通追薪和补差凭证" },
    Trial { use_case:Requirement::Civic(MemberUse::Arbitration), id:"labour_arbitration", direction:"labour_relations",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"按会员决议三十日履约期核验调解人、建议和双方签收" },
    Trial { use_case:Requirement::Civic(MemberUse::Works), id:"works_councils", direction:"governance",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"按会员决议三十日履约期核验车间代表和实名班薪" },
    Trial { use_case:Requirement::Civic(MemberUse::MineHours), id:"eight_hour_day", direction:"labour_relations",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"沿用集体谈判三十日履约期核对矿厂普工实耗、换班名额和限产"},
    Trial { use_case:Requirement::Civic(MemberUse::Bargaining), id:"collective_bargaining", direction:"labour_relations",
        days:crate::formal_bootstrap::council::MANDATE_DAYS, basis:"沿用会员决议三十日履约期核对工种、议薪和雇主支付能力" },
    Trial { use_case:Requirement::Civic(MemberUse::Federation), id:"federated_associations", direction:"governance",
        days:2*crate::formal_bootstrap::council::MANDATE_DAYS, basis:"两会各用一轮三十日授权期核验联席和追认" },
    // Round the 130-day budget audit up to whole four-week issue cycles.
    Trial { use_case: Requirement::Civic(MemberUse::Members), id: "member_audits", direction: "governance",
        days: 5 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis: "预算审计一百三十日按四周会务期进位" },
    // A pricing pilot covers four weekly editions. A reading room needs
    // two such local cycles for circulation and return, without free stock.
    Trial { use_case: Requirement::Civic(MemberUse::Press), id: "cheap_press", direction: "press",
        days: 4 * 7, basis: "四期周刊定价试办" },
    Trial { use_case: Requirement::Civic(MemberUse::Postal), id:"rural_post", direction:"postal_services",
        days: 4*7, basis:"沿用周刊试办的四个七日周期，核对异地订购和道路末段时效" },
    Trial { use_case: Requirement::Civic(MemberUse::Daily), id:"daily_newspapers", direction:"press",
        days: 4*7, basis:"沿用廉价报刊试办的四个周刊结算期，逐期核对城内增印及投递" },
    Trial { use_case: Requirement::Civic(MemberUse::Agency), id: "news_agencies", direction: "press",
        days: 4 * 7, basis: "沿用廉价报刊四期周刊试办周期核对跨埠电稿" },
    // A full subscription review followed by a four-issue follow-up cycle.
    Trial { use_case: Requirement::Civic(MemberUse::Reporting), id: "investigative_reporting", direction: "press",
        days: 2 * crate::formal_bootstrap::ai::REVIEW_DAYS as u16, basis: "会费四周核对和四期周刊跟进" },
    Trial { use_case: Requirement::Civic(MemberUse::Exchange), id:"cultural_exchange", direction:"cultural_policy",
        days:4*7, basis:"沿用阅览室四期周刊试办期，核对译读师资、作品和教材份额" },
    Trial { use_case: Requirement::Civic(MemberUse::Library), id: "public_libraries", direction: "cultural_policy",
        days: 8 * 7, basis: "两个四周借阅轮次" },
    Trial {use_case:Requirement::Rebuilding,id:"postwar_reconstruction",direction:"public_administration",
        days:2*crate::formal_bootstrap::ai::REVIEW_DAYS as u16,basis:"两轮四周住房与公共工程审查，核对交战区受损资产、原付工料与竞争用途"},
];

pub(super) fn trial(id: &str) -> bool { TRIALS.iter().any(|t| t.id == id) }

pub(super) fn member_trial(id:&str)->bool {
    TRIALS.iter().any(|t|t.id==id && matches!(t.use_case,Requirement::Civic(_)))
}

impl InitialWorld {
    // Evaluate actual uses once. A motion can request the first allocation.
    // Only a funded organization may include them among payable studies.
    pub(super) fn member_research_uses(&self,owner:&str)->Vec<&'static str> {
        let [press,library]=self.reading_research_sites(owner);
        let [evening,adult]=self.evening_research_sites(owner);
        TRIALS.iter().filter_map(|t|{
            let Requirement::Civic(use_case)=t.use_case else {return None};
            let eligible=match use_case {
                MemberUse::Dialogue=>self.sound_study_site(owner),
                MemberUse::RealLife=>self.location_study(owner,t.id),
                MemberUse::Montage=>self.montage_study_site(owner),
                MemberUse::Newsreel=>self.news_study_site(owner),
                MemberUse::Film=>self.film_study_site(owner),
                MemberUse::Consumers=>self.consumer_study_site(owner),
                MemberUse::Pool=>self.pooled_study_site(owner),
                MemberUse::Income=>self.income_study_site(owner),
                MemberUse::Pension=>self.pension_study_site(owner),
                MemberUse::Injury=>self.injury_study_site(owner),
                MemberUse::Sector=>self.sector_study_site(owner),
                MemberUse::Secret=>self.secret_ballot_site(owner),
                MemberUse::Relief=>self.strike_fund_site(owner),
                MemberUse::Enforcement=>self.enforcement_site(owner),
                MemberUse::Arbitration=>self.arbitration_site(owner),
                MemberUse::Works=>self.works_site(owner),
                MemberUse::Bargaining=>self.bargaining_site(owner),
                MemberUse::MineHours=>self.mine_hours_site(owner),
                MemberUse::Federation=>self.federation_site(owner),
                MemberUse::Branch=>self.branch_site(owner),
                MemberUse::Recall=>self.recall_site(owner),
                MemberUse::Delegation=>self.delegation_site(owner),
                MemberUse::Poll=>self.chapter_sampling_site(owner),
                MemberUse::Members=>self.audit_research_site(owner),
                MemberUse::Press=>press,
                MemberUse::Postal=>self.rural_study_site(owner),
                MemberUse::Illustrated=>press && self.illustrated_site(owner),
                MemberUse::Daily=>press && self.daily_press_site(owner),
                MemberUse::Agency=>press && self.agency_site(owner),
                MemberUse::Reporting=>self.reporting_opportunity(owner,false),
                MemberUse::Exchange=>self.exchange_class_site(owner),
                MemberUse::Library=>library,
                MemberUse::Evening=>evening,
                MemberUse::Adult=>adult,
            };
            eligible.then_some(t.id)
        }).chain(self.recording_subject(owner)).collect()
    }

    pub(super) fn social_research_subjects(&self, owner: &str) -> impl Iterator<Item = &'static str> {
        let [basic, practical] = self.school_research_conditions(owner);
        let day = self.clock.current_day();
        let apprentice = practical && self.technology_known_by(owner, "public_primary_schools", day);
        let members=self.autonomous_civic_research_funds(owner).map(|_|self.member_research_uses(owner)).unwrap_or_default();
        let recording=members.iter().copied().find(|id|matches!(*id,"telephone_repeaters"|"electrical_recording"));
        let institute=self.institute_site(owner);
        let higher=self.higher_education_site(owner);
        let clinic=self.clinic_site(owner);
        let network=self.network_site(owner);
        let radio=self.studio_study_site(owner);
        let relay=self.relay_study_site(owner);
        let charter=self.public_radio_site(owner);
        let film_rules=self.distribution_docket(owner);
        let bilingual=self.bilingual_site(owner);
        let representation=self.budget_seat_site(owner);
        let coalition=self.coalition_site(owner);
        let roads=self.road_planning_site(owner);
        let planning=self.planning_research_site(owner);
        let arts=self.arts_study_site(owner);
        let home=self.local_government_site(owner);
        let appeals=self.appeals_site(owner);
        let settlement=self.settlement_site(owner);
        let demand=self.demand_study_site(owner);
        let press_agency=self.government_press_site(owner);
        let protection=self.trade_protection_site(owner);
        let [prices, housing, accounts] = self.survey_research_sites(owner);
        let rebuilding=self.rebuilding_study(owner,day,true);
        TRIALS.iter().filter_map(move |trial| {
            let eligible = match trial.use_case {
                Requirement::Institute => institute,
                Requirement::Higher => higher,
                Requirement::Clinic=>clinic,
                Requirement::Network=>network,
                Requirement::Radio=>radio,
                Requirement::Relay=>relay,
                Requirement::PublicRadio=>charter,
                Requirement::FilmRules=>film_rules,
                Requirement::Bilingual=>bilingual,
                Requirement::Representation=>representation,
                Requirement::Coalition=>coalition,
                Requirement::Civic(MemberUse::Delegation) if representation=>true,
                Requirement::Roads=>roads,
                Requirement::Planning => planning,
                Requirement::Accounts=>accounts,
                Requirement::Arts=>arts,
                Requirement::HomeRule=>home,
                Requirement::Appeals=>appeals,
                Requirement::Settlement=>settlement,
                Requirement::Demand=>demand,
                Requirement::Brief=>press_agency,
                Requirement::Civic(MemberUse::Agency) if press_agency=>true,
                Requirement::Protection => protection,
                Requirement::Primary => basic,
                Requirement::Apprenticeship => apprentice,
                Requirement::Civic(_) => members.contains(&trial.id),
                Requirement::Prices => prices,
                Requirement::Housing => housing,
                Requirement::Rebuilding=>rebuilding,
            };
            eligible.then_some(trial.id)
        }).chain(recording)
    }
}
