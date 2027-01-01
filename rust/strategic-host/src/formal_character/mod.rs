use crate::calendar::year_start_day;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, fs, io, path::Path};

pub mod career;
pub mod career_events;
pub(crate) mod decisions;
pub mod growth;
pub mod levers;
pub mod pool;
pub mod traits;
pub(crate) mod upkeep;

pub use growth::{BehaviorCounters, TraitNotice};
pub use levers::{
    active_leader_summary, rough_bar_fraction, rough_tier_zh, AmplifierPlan,
    CharacterEngineState, FulcrumReport, GoldenFinger, QuickOpeningConfig, ReducerPlan,
    StarterItem,
};
pub use pool::{ActiveLeader, LeaderPool, OrgTagProfile};
pub use traits::{
    ActionCoeff4, MinimalTraitCatalog, MinimalTraitDef, PolityTraitDefault, PreferenceVec4,
    ResonanceReport, TraitLayer,
};
use wwo_character_core::{
    ActionSpec, CharacterHost, CharacterSystem, ConditionEvidence, ConditionStatus, Error,
    Capability, CharacterSnapshot, Experience, Health, LifeEvent, LifeRules, LivingConditions,
    ObservedConditions, OpportunityHost, PersonRecord, PersonSeed, PersonView, Requirement, Result, SocialFacts,
    SNAPSHOT_SCHEMA, DeathNotice, Education, Language, Literacy, PlayerDevelopment,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedPerson {
    registered_day: u32,
    health: Health,
    capabilities: BTreeMap<String, Capability>,
    experiences: BTreeMap<String, Experience>,
    event_sequence: u64,
    // Optional only in the wire format, so v1 migration can distinguish absence
    // from an explicitly known (possibly empty) v2 literacy record.
    #[serde(default)]
    literacy: Option<Literacy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    player: Option<PlayerDevelopment>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    schema: String,
    world: String,
    day: u32,
    rules: LifeRules,
    people: BTreeMap<String, SavedPerson>,
}

const SAVE_SCHEMA: &str = "formal_character_state_v2";
const LEGACY_SAVE_SCHEMA: &str = "formal_character_state_v1";
const SHARED_WORLD: &str = "formal_world_1900";

#[derive(Clone, Deserialize)]
pub(crate) struct Identity {
    // The population/identity owner supplies these at the restore boundary.
    birth_day: i64,
    name: String,
    basis: String,
    alive: bool,
}

impl Identity {
    pub(crate) fn native_birth(birth_day: u32, name: String) -> Self {
        Self { birth_day: i64::from(birth_day), name, basis: "runtime_simulation".into(), alive: true }
    }

    pub(crate) fn new(birth_year: i64, name: String, basis: String, alive: bool) -> Result<Self> {
        if !(1700..=9999).contains(&birth_year) {
            return Err(Error("formal person has no supported birth year".into()));
        }
        Ok(Self { birth_day: year_start_day(birth_year) - year_start_day(1900), name, basis, alive })
    }

    pub(crate) fn record_death(&mut self) { self.alive = false; }

    fn seed(&self, id: &str, capabilities: BTreeMap<String, Capability>) -> PersonSeed {
        PersonSeed {
            id: id.into(), name: self.name.clone(), birth_day: self.birth_day,
            basis: self.basis.clone(), constitution: 500, capabilities,
        }
    }
}

pub(crate) fn opening_identity(year: u16) -> Result<Identity> {
    Identity::new(i64::from(year), "姓名未记录".into(), "generated_simulation_assumption".into(), true)
}

/// Typed, authoritative runtime state. JSON exists only at explicit save/load
/// boundaries and in the legacy file bridge, never in a person query.
#[derive(Clone)]
pub(crate) struct CharacterOutput {
    pub system: CharacterSystem,
    pub profile: PersonView,
    pub day: u32,
    assessment: Option<wwo_character_core::ActionAssessment>,
    pub able_to_work: bool,
    pub development: Option<PlayerDevelopment>,
    pub deaths: Vec<DeathNotice>,
    pub work_eligible: BTreeSet<String>,
    pub care_needs: BTreeSet<String>,
    // Restore-only provenance for narrowly migrating the old slot header.
    // Never serialized or consulted by runtime permission queries.
    pub migrated_legacy_literacy: bool,
}

impl CharacterOutput {
    pub(crate) fn completed_factory_work(&mut self, player: &str, person: &str, site: &str) -> Result<()> {
        if person == player && self.system.player_development(player).is_some() {
            self.system.completed_player_work(person, &format!("shift:{site}:{}", self.day), false)?;
            self.refresh_player(player)?;
        } else {
            learning(&mut self.system, person, "employment", "完成工厂班次", 35)?;
        }
        Ok(())
    }
    pub(crate) fn completed_dock_work(&mut self, player: &str, person: &str, job: &str) -> Result<()> {
        if person == player && self.system.player_development(player).is_some() {
            self.system.completed_player_work(person, &format!("shift:{job}:{}", self.day), false)?;
            self.refresh_player(player)?;
        } else {
            learning(&mut self.system, person, "employment", "完成短驳卸货", 35)?;
        }
        Ok(())
    }

    pub(crate) fn save_state(&self) -> Result<String> {
        let snapshot = self.system.snapshot();
        serde_json::to_string(&Save {
            schema: SAVE_SCHEMA.into(), world: snapshot.world_id, day: snapshot.day, rules: snapshot.rules,
            people: snapshot.people.into_iter().map(|record| (record.identity.id, SavedPerson {
                registered_day: record.registered_day, health: record.health,
                capabilities: record.identity.capabilities, experiences: record.experiences,
                event_sequence: record.event_sequence, literacy: Some(record.literacy), player: record.player,
            })).collect(),
        }).map_err(|error| Error(error.to_string()))
    }

    pub(crate) fn person_profile(&self, person: &str, social: SocialFacts) -> Result<PersonView> {
        person_profile(&self.system, person, social)
    }

    pub(crate) fn age_on(&self,person:&str,day:i64)->Result<u32>{
        calendar_age_at(&self.system,person,day)
    }

    pub(crate) fn age_years(&self, person: &str) -> Result<u32> {
        calendar_age(&self.system, person)
    }

    pub(crate) fn legacy_written_access(&self) -> Option<bool> {
        (self.migrated_legacy_literacy && self.development.is_none()).then_some(true)
    }

    pub(crate) fn refresh_player(&mut self, player: &str) -> Result<()> {
        let profile = self.person_profile(player, SocialFacts::default())?;
        self.profile = profile;
        self.development = self.system.player_development(player).cloned();
        self.able_to_work = self.work_eligible.contains(player);
        Ok(())
    }

    fn from_system(system: CharacterSystem, player: &str, social: SocialFacts,
        assessment: Option<wwo_character_core::ActionAssessment>, deaths: Vec<DeathNotice>) -> Result<Self> {
        let mut work_eligible = BTreeSet::new();
        let mut care_needs = BTreeSet::new();
        for person in system.records() {
            let health=&person.health;
            if health.death.is_none() && (health.disease.is_some() || health.current<health.recovery_ceiling) {
                care_needs.insert(person.identity.id.clone());
            }
            if system.can_do_physical_work(&person.identity.id)? {
                work_eligible.insert(person.identity.id.clone());
            }
        }
        let profile = person_profile(&system, player, social)?;
        let development = system.player_development(player).cloned();
        Ok(Self {
            day: system.day(), able_to_work: work_eligible.contains(player),
            system, profile, assessment, development, deaths, work_eligible, care_needs, migrated_legacy_literacy: false,
        })
    }
}

pub(crate) fn restore(
    opening: &str, player: &str, people: BTreeMap<String, Identity>, day: u32, state: &str,
) -> Result<CharacterOutput> {
    let input = RuntimeRequest::new("restore", player, &people, day);
    let (system, migrated_legacy_literacy) = restore_system(&format!("{opening}|{player}"), day, state, &input)?;
    let mut result = execute(system, &input)?;
    result.migrated_legacy_literacy = migrated_legacy_literacy;
    Ok(result)
}

pub(crate) fn assess_purchase(
    player: &str, people: &BTreeMap<String, Identity>, day: u32, previous: &CharacterOutput,
    market: &str, amount: u64, available: u64,
) -> Result<CharacterOutput> {
    let quote = Quote {
        currency: crate::formal_ledger::CURRENCY.into(), amount, available: Some(available),
        market: market.to_owned(), accessible: true,
    };
    let mut input = RuntimeRequest::new("purchase", player, people, day);
    input.quote = Some(&quote);
    let result = execute(previous.system.clone(), &input)?;
    if !result.assessment.as_ref().is_some_and(|decision| decision.ready) {
        return Err(Error("当前人物状态不允许这笔购买".into()));
    }
    Ok(result)
}

pub(crate) fn opening_with_prologue(
    player: &str, people: &BTreeMap<String, Identity>, development: PlayerDevelopment,
) -> Result<CharacterOutput> {
    let input = RuntimeRequest::new("restore", player, people, 0);
    let (mut system, _) = restore_system(SHARED_WORLD, 0, "", &input)?;
    system.create_player(player, development)?;
    execute(system, &input)
}

pub(crate) fn restore_native_identities(
    player: &str, people: &mut BTreeMap<String, Identity>, day: u32, state: &str,
) -> Result<Vec<DeathNotice>> {
    let save: Save = serde_json::from_str(state).map_err(|error| Error(error.to_string()))?;
    if !matches!(save.schema.as_str(), SAVE_SCHEMA | LEGACY_SAVE_SCHEMA)
        || save.day != day || save.people.keys().ne(people.keys()) || !people.contains_key(player)
    {
        return Err(Error("formal character dates or roster differ".into()));
    }
    let mut deaths = Vec::new();
    for (id, saved) in save.people {
        let identity = people.get_mut(&id).unwrap();
        if let Some(development) = saved.player {
            // This stage receives the original opening identity before the
            // saved will selects an heir. A prologue cannot move to an NPC.
            if id != player { return Err(Error("player profile belongs to a different identity".into())); }
            // Preserve population-owned names and provenance when restoring it.
            identity.birth_day = year_start_day(i64::from(development.birth_year())) - year_start_day(1900);
        }
        if let Some(death) = saved.health.death {
            identity.alive = false;
            deaths.push(DeathNotice { person_id: id, death });
        }
    }
    Ok(deaths)
}

#[derive(Default)]
pub(crate) struct DayActivity<'a> {
    pub work: BTreeMap<String, String>,
    pub lesson: Option<(Language, u16, String)>,
    pub bilingual_lessons:Vec<(String,String,Language,u16,u64,i64)>,
    pub oral_lessons:Vec<(String,Vec<String>,Language,u16,u64,i64)>,
    pub evening_lessons: Vec<(String, String, Language, u16)>,
    pub rest_by_person: BTreeMap<&'a str, u16>,
    pub medical_care_known_zero: bool,
    pub attended_care: BTreeSet<String>,
    pub inpatient_care: BTreeSet<String>,
    pub nutrition: Option<u16>,
    pub nutrition_by_person: BTreeMap<String, u16>,
    pub settled_meal_purchases: BTreeSet<String>,
    pub injury: Option<(u16, u16)>,
}

pub(crate) fn advance_opening_day(
    player: &str, people: &BTreeMap<String, Identity>, day: u32, previous: &CharacterOutput, activity: DayActivity<'_>,
) -> Result<CharacterOutput> {
    let mut input = RuntimeRequest::new("day", player, people, day);
    input.activity = Some(&activity);
    execute(previous.system.clone(), &input)
}

/// Actual load/initialization boundary. Runtime queries use `person_profile`.
pub(crate) fn opening_profile(
    player: &str, people: &BTreeMap<String, Identity>, day: u32, state: &str,
) -> Result<CharacterOutput> {
    let input = RuntimeRequest::new("restore", player, people, day);
    let (system, migrated_legacy_literacy) = restore_system(SHARED_WORLD, day, state, &input)?;
    let mut result = execute(system, &input)?;
    result.migrated_legacy_literacy = migrated_legacy_literacy;
    Ok(result)
}

pub(crate) fn political_death(
    controller: &str, people: &BTreeMap<String, Identity>, day: u32, previous: &CharacterOutput, person: &str, cause: &str,
) -> Result<CharacterOutput> {
    let mut input = RuntimeRequest::new("political_death", controller, people, day);
    input.political_death = Some((person, cause));
    execute(previous.system.clone(), &input)
}

pub(crate) fn register_native_person(
    player: &str, people: &BTreeMap<String, Identity>, person: &str, day: u32, previous: &CharacterOutput,
) -> Result<CharacterOutput> {
    if person == player || previous.system.person_count().checked_add(1) != Some(people.len())
        || !people.get(person).is_some_and(|identity| identity.alive)
    {
        return Err(Error("registration requires one new living formal person".into()));
    }
    let input = RuntimeRequest::new("register", player, people, day);
    let mut system = previous.system.clone();
    system.register(people[person].seed(person, BTreeMap::new()), &input)?;
    execute(system, &input)
}

#[derive(Deserialize)]
struct Request {
    operation: String,
    world: String,
    day: u32,
    settled_day: u32,
    state: String,
    people: BTreeMap<String, Identity>,
    player: String,
    #[serde(default)]
    social: SocialFacts,
    #[serde(default)]
    nutrition: BTreeMap<String, u16>,
    #[serde(default)]
    work: BTreeSet<String>,
    quote: Option<Quote>,
}

struct RuntimeRequest<'a> {
    operation: &'a str,
    day: u32,
    people: &'a BTreeMap<String, Identity>,
    player: &'a str,
    social: SocialFacts,
    nutrition: Option<&'a BTreeMap<String, u16>>,
    work: Option<&'a BTreeSet<String>>,
    quote: Option<&'a Quote>,
    activity: Option<&'a DayActivity<'a>>,
    political_death: Option<(&'a str, &'a str)>,
}

impl<'a> RuntimeRequest<'a> {
    fn new(operation: &'a str, player: &'a str, people: &'a BTreeMap<String, Identity>, day: u32) -> Self {
        Self {
            operation, player, people, day, social: SocialFacts::default(), nutrition: None,
            work: None, quote: None, activity: None, political_death: None,
        }
    }
}

#[derive(Deserialize)]
struct Quote {
    currency: String,
    amount: u64,
    available: Option<u64>,
    market: String,
    accessible: bool,
}

impl CharacterHost for RuntimeRequest<'_> {
    fn person_exists(&self, id: &str) -> bool { self.people.contains_key(id) }

    fn living_conditions(&self, _id: &str, _day: u32) -> Option<LivingConditions> { None }

    fn observed_conditions(&self, id: &str, day: u32) -> Option<ObservedConditions> {
        (day == self.day && self.people.contains_key(id)).then(|| ObservedConditions {
            nutrition: self.activity.and_then(|activity| {
                activity.nutrition_by_person.get(id).copied().or_else(|| {
                    if id == self.player { activity.nutrition } else { None }
                })
            }).or_else(|| self.nutrition.and_then(|nutrition| nutrition.get(id).copied())),
            rest: self.activity.and_then(|activity| activity.rest_by_person.get(id).copied()),
            medical_care: self.activity.and_then(|activity| {
                // Basic outpatient care gets the midpoint of the existing
                // care scale for one health close, never inpatient coverage.
                if activity.inpatient_care.contains(id) {Some(1000)}
                else if activity.attended_care.contains(id) {Some(500)}
                else {activity.medical_care_known_zero.then_some(0)}
            }),
            ..ObservedConditions::default()
        })
    }
}

impl OpportunityHost for Quote {
    fn condition(&self, _person: &str, _action: &str, requirement: &Requirement, _day: u32) -> ConditionEvidence {
        let (status, explanation, source) = match requirement {
            Requirement::Funds { currency, minor_units } if *currency == self.currency => {
                let (status, label) = match self.available {
                    Some(value) if value >= *minor_units => (ConditionStatus::Met, "正式账户资金充足"),
                    Some(_) => (ConditionStatus::Missing, "正式账户可用资金不足"),
                    None => (ConditionStatus::Unknown, "缺少可用资金记录"),
                };
                (status, label, "formal_ledger")
            }
            Requirement::MarketAccess { market } if *market == self.market && self.accessible =>
                (ConditionStatus::Met, "当前报价可访问", "formal_market"),
            _ => (ConditionStatus::Missing, "当前报价不可访问", "formal_market"),
        };
        ConditionEvidence { status, explanation: explanation.into(), source: source.into() }
    }
}

fn learning(system: &mut CharacterSystem, person: &str, domain: &str, label: &str, practice: u16) -> Result<()> {
    system.apply_next_event(person, LifeEvent::Learning {
        domain: domain.into(), study: 0, practice, label: label.into(),
    })?;
    Ok(())
}

fn restore_system(world: &str, day: u32, state: &str, input: &RuntimeRequest<'_>) -> Result<(CharacterSystem, bool)> {
    if !input.people.contains_key(input.player) {
        return Err(Error("selected player is missing from the formal world".into()));
    }
    if state.is_empty() {
        if input.operation != "restore" || input.day != day {
            return Err(Error("missing formal character state".into()));
        }
        let mut system = CharacterSystem::new(world.into(), day, 0, LifeRules::default())?;
        for (id, identity) in input.people {
            if !identity.alive { return Err(Error(format!("formal person coverage mismatch for {id}"))); }
            system.register(identity.seed(id, BTreeMap::new()), input)?;
        }
        return Ok((system, false));
    }
    let save: Save = serde_json::from_str(state).map_err(|error| Error(error.to_string()))?;
    if !matches!(save.schema.as_str(), SAVE_SCHEMA | LEGACY_SAVE_SCHEMA)
        || save.people.keys().ne(input.people.keys())
    {
        return Err(Error("invalid schema or formal person coverage".into()));
    }
    let legacy = save.schema == LEGACY_SAVE_SCHEMA;
    let people = save.people.into_iter().map(|(id, mut saved)| {
        let identity = &input.people[&id];
        if saved.health.death.is_none() != identity.alive {
            return Err(Error(format!("formal identity conflict for {id}")));
        }
        let literacy = match (saved.literacy, legacy) {
            (Some(_), true) => return Err(Error("legacy character state contains current literacy".into())),
            (Some(literacy), false) => literacy,
            (None, true) => saved.player.as_mut().map(PlayerDevelopment::migrate_legacy_literacy)
                .transpose()?.unwrap_or_default(),
            (None, false) => return Err(Error(format!("missing named-person literacy for {id}"))),
        };
        Ok(PersonRecord {
            identity: identity.seed(&id, saved.capabilities), registered_day: saved.registered_day,
            health: saved.health, experiences: saved.experiences, event_sequence: saved.event_sequence,
            literacy, player: saved.player,
        })
    }).collect::<Result<Vec<_>>>()?;
    let system = CharacterSystem::from_snapshot(CharacterSnapshot {
        schema: SNAPSHOT_SCHEMA.into(), world_id: save.world, day: save.day, seed: 0,
        rules: save.rules, people,
    }, world, day, input)?;
    Ok((system, legacy))
}

fn execute(mut system: CharacterSystem, input: &RuntimeRequest<'_>) -> Result<CharacterOutput> {
    if !input.people.contains_key(input.player) {
        return Err(Error("selected player is missing from the formal world".into()));
    }
    let mut assessment = None;
    let mut deaths = Vec::new();
    match input.operation {
        "restore" | "register" if input.day == system.day() => {}
        "political_death" if input.day == system.day() => {
            let (person, cause) = input.political_death.ok_or_else(|| Error("missing political outcome".into()))?;
            deaths.push(system.apply_next_event(person, LifeEvent::Death { cause: cause.into() })?
                .ok_or_else(|| Error("political death produced no mortality record".into()))?);
        }
        "day" if system.day().checked_add(1) == Some(input.day) => {
            let active = system.player_development(input.player).is_some();
            if let Some(activity) = input.activity {
                for person in &activity.settled_meal_purchases {
                    learning(&mut system, person, "market_purchase", "完成正式市场下单", 40)?;
                }
            }
            deaths = system.advance_observed(input.day, input)?;
            if let Some(activity) = input.activity {
                for (person, job) in &activity.work {
                    if system.death(person).is_some() { continue; }
                    if active && person == input.player {
                        let source = format!("shift:{job}:{}", input.day);
                        let matches_apprenticeship = job == "job:opening_paris_workshop";
                        system.completed_player_work(person, &source, matches_apprenticeship)?;
                    } else {
                        learning(&mut system, person, "employment", "完成正式工作", 35)?;
                    }
                }
                for (tutor,pupil,language,effort,press,issue) in &activity.bilingual_lessons {
                    if tutor!=pupil && system.death(tutor).is_none() && system.death(pupil).is_none(){
                        system.completed_reading_lesson(pupil,*language,*effort,
                            &format!("bilingual:{}:{press}:{issue}",input.day))?;
                    }
                }
                for (tutor,group,lang,effort,press,issue) in &activity.oral_lessons {
                    if system.death(tutor).is_some() || group.iter().filter(|p|system.death(p).is_none()).count()<2 {continue;}
                    for pupil in group {
                        if system.death(pupil).is_none() {
                            system.completed_oral_lesson(pupil,tutor,*lang,*effort,
                                &format!("spoken-class:{}:{press}:{issue}:{tutor}",input.day))?;
                        }
                    }
                }
                for (tutor, pupil, language, effort) in &activity.evening_lessons {
                    if tutor==pupil || tutor==input.player || pupil==input.player
                        || system.death(tutor).is_some() || system.death(pupil).is_some() {continue;}
                    system.completed_reading_lesson(pupil,*language,*effort,
                        &format!("evening-school:{}",input.day))?;
                }
                if system.death(input.player).is_none() {
                    if let Some((language, effort, source)) = &activity.lesson {
                        system.completed_reading_lesson(input.player, *language, *effort, source)?;
                    }
                    if let Some((damage, loss)) = activity.injury {
                        if let Some(death) = system.apply_next_event(input.player, LifeEvent::Injury {
                            label: "班次中的工伤".into(), damage, permanent_loss: loss,
                        })? { deaths.push(death); }
                    }
                }
            } else if let Some(work) = input.work {
                for person in work {
                    if system.death(person).is_none() {
                        learning(&mut system, person, "employment", "完成正式工作", 35)?;
                    }
                }
            }
        }
        "purchase" if input.day == system.day() => {
            let quote = input.quote.ok_or_else(|| Error("missing purchase quote".into()))?;
            let spec = ActionSpec {
                id: "purchase".into(), domain: "market_purchase".into(),
                requirements: vec![
                    Requirement::Funds { currency: quote.currency.clone(), minor_units: quote.amount },
                    Requirement::MarketAccess { market: quote.market.clone() },
                ],
                knowledge_weight: 500, difficulty: 25, physical_demand: 180,
            };
            let decision = system.assess_action(input.player, &spec, quote)?;
            if decision.ready { learning(&mut system, input.player, "market_purchase", "完成正式市场下单", 40)?; }
            assessment = Some(decision);
        }
        _ => return Err(Error("invalid operation or formal day mismatch".into())),
    }
    CharacterOutput::from_system(system, input.player, input.social.clone(), assessment, deaths)
}

fn person_profile(system: &CharacterSystem, person: &str, social: SocialFacts) -> Result<PersonView> {
    let mut profile = system.view(person, social)?;
    profile.age_years = calendar_age(system, person)?;
    let literacy = system.literacy(person)?;
    let known_languages = literacy.readable_languages().map(Language::label).collect::<Vec<_>>();
    if !known_languages.is_empty() {
        profile.social.education = Some(format!("识字 · {}", known_languages.join("、")));
    }
    if let Some(player) = system.player_development(person) {
        let origin = player.opening();
        profile.social.family_background = Some(origin.family.label().into());
        if known_languages.is_empty() { profile.social.education = Some(Education::HomeWork.label().into()); }
        profile.history.splice(0..0, player.history().iter().map(|past| {
            format!("{}-{} {}", past.start_year, past.end_year, past.label)
        }));
    }
    Ok(profile)
}

fn calendar_age(system: &CharacterSystem, person: &str) -> Result<u32> {
    let day = system.death(person).map_or(system.day(), |death| death.day);
    calendar_age_at(system,person,i64::from(day))
}

fn calendar_age_at(system:&CharacterSystem,person:&str,day:i64)->Result<u32>{
    let birth=calendar_date(system.birth_day(person)?);
    let now=calendar_date(day);
    let before_birthday = (now.1, now.2) < (birth.1, birth.2);
    u32::try_from(now.0 - birth.0 - i64::from(before_birthday))
        .map_err(|_| Error("invalid calendar age".into()))
}

fn calendar_date(day: i64) -> (i64, u32, u32) {
    // Normalize negative birth days into the same Gregorian 400-year cycle
    // used by the host clock; retain full birthdays for runtime-born people.
    const CYCLE_DAYS: i64 = 146_097;
    let cycle = day.div_euclid(CYCLE_DAYS);
    let mut clock = crate::formal_clock::GameClock::default();
    clock.advance_minutes(day.rem_euclid(CYCLE_DAYS) * crate::formal_clock::MINUTES_PER_DAY).unwrap();
    let date = clock.current_date();
    (date.year + cycle * 400, date.month, date.day)
}

fn run(input: Request) -> Result<CharacterOutput> {
    let mut request = RuntimeRequest::new(&input.operation, &input.player, &input.people, input.day);
    request.social = input.social;
    request.nutrition = Some(&input.nutrition);
    request.work = Some(&input.work);
    request.quote = input.quote.as_ref();
    let (system, migrated_legacy_literacy) = restore_system(&input.world, input.settled_day, &input.state, &request)?;
    let mut result = execute(system, &request)?;
    result.migrated_legacy_literacy = migrated_legacy_literacy;
    Ok(result)
}

#[derive(Deserialize)]
struct Envelope { serial: u32, request: serde_json::Value }

pub fn poll(folder: &Path) -> io::Result<()> {
    let pending = folder.join("character-request.json");
    let active = folder.join("character-active.json");
    match fs::rename(pending, &active) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    let request = fs::read(&active);
    let _ = fs::remove_file(&active);
    let message: Envelope = serde_json::from_slice(&request?)?;
    let outcome = serde_json::from_value(message.request)
        .map_err(|error| Error(error.to_string()))
        .and_then(run)
        .and_then(|output| {
            let state = output.save_state()?;
            Ok(serde_json::json!({
                "state": state, "profile": output.profile, "day": output.day,
                "assessment": output.assessment, "able_to_work": output.able_to_work,
            }))
        });
    let result = match outcome {
        Ok(payload) => serde_json::json!({"serial":message.serial, "ok":true, "payload":payload}),
        Err(error) => serde_json::json!({"serial":message.serial, "ok":false, "error":error.to_string()}),
    };
    let temp = folder.join("character-response.tmp");
    fs::write(&temp, serde_json::to_vec(&result)?)?;
    fs::rename(temp, folder.join("character-response.json"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_character_core::{Family, Prologue, Temperament, Youth};

    #[test]
    fn npc_calendar_age_uses_gregorian_year_and_stops_at_death() {
        let mut people = BTreeMap::from([("person:npc".into(), opening_identity(1883).unwrap())]);
        // 1900-12-28 is day 361. Leap days before 1900 do not make this
        // seventeen-year-old an adult a few days before the new year.
        let initial = opening_profile("person:npc", &people, 361, "").unwrap();
        assert_eq!(initial.age_years("person:npc").unwrap(), 17);
        assert_eq!(initial.person_profile("person:npc", SocialFacts::default()).unwrap().age_years, 17);
        let mut deceased = political_death("person:npc", &people, 361, &initial, "person:npc", "test death").unwrap();
        people.get_mut("person:npc").unwrap().record_death();
        for day in 362..=365 {
            deceased = advance_opening_day("person:npc", &people, day, &deceased, DayActivity::default()).unwrap();
        }
        assert_eq!(deceased.age_years("person:npc").unwrap(), 17);
        let living_people = BTreeMap::from([("person:npc".into(), opening_identity(1883).unwrap())]);
        assert_eq!(opening_profile("person:npc", &living_people, 365, "").unwrap().age_years("person:npc").unwrap(), 18);
    }

    #[test]
    fn legacy_character_literacy_migrates_known_language_and_keeps_npc_unknown() {
        let people = BTreeMap::from([
            ("person:player".into(), opening_identity(1882).unwrap()),
            ("person:npc".into(), opening_identity(1870).unwrap()),
        ]);
        let prologue = Prologue {
            age: 18, family: Family::Ordinary, education: Education::ReadingLessons,
            youth: Youth::Apprentice, temperament: Temperament::Practice,
        }.build(Language::English).unwrap();
        let current = opening_with_prologue("person:player", &people, prologue).unwrap();
        let mut old: serde_json::Value = serde_json::from_str(&current.save_state().unwrap()).unwrap();
        old["schema"] = LEGACY_SAVE_SCHEMA.into();
        for person in old["people"].as_object_mut().unwrap().values_mut() {
            person.as_object_mut().unwrap().remove("literacy");
        }
        old["people"]["person:player"]["player"]["reading"] = serde_json::json!({"English": 1000});
        let mut incomplete = old.clone();
        incomplete["people"]["person:player"]["player"].as_object_mut().unwrap().remove("reading");
        assert!(opening_profile("person:player", &people, 0, &incomplete.to_string()).is_err());
        incomplete["people"]["person:player"]["player"]["reading"] = serde_json::Value::Null;
        assert!(opening_profile("person:player", &people, 0, &incomplete.to_string()).is_err());
        let restored = opening_profile("person:player", &people, 0, &old.to_string()).unwrap();
        assert!(restored.system.can_read("person:player", Language::English));
        assert!(!restored.system.can_read("person:player", Language::French));
        assert!(!restored.system.can_read("person:npc", Language::English));
        assert!(!restored.system.can_read("person:npc", Language::French));
        assert_eq!(restored.legacy_written_access(), None);
        let mut inherited = restored.clone();
        inherited.refresh_player("person:npc").unwrap();
        assert_eq!(inherited.legacy_written_access(), Some(true));
        assert!(!inherited.system.can_read("person:npc", Language::English));
        let saved: serde_json::Value = serde_json::from_str(&restored.save_state().unwrap()).unwrap();
        assert_eq!(saved["schema"], SAVE_SCHEMA);
        assert!(saved["people"]["person:npc"]["literacy"].is_object());
        assert!(saved["people"]["person:player"]["player"].get("reading").is_none());
        let mut again = opening_profile("person:player", &people, 0, &saved.to_string()).unwrap();
        assert_eq!(again.system, restored.system);
        again.refresh_player("person:npc").unwrap();
        assert_eq!(again.legacy_written_access(), None);
    }

    #[test]
    fn current_character_schema_rejects_missing_literacy() {
        let people = BTreeMap::from([("person:npc".into(), opening_identity(1870).unwrap())]);
        let initial = opening_profile("person:npc", &people, 0, "").unwrap();
        let mut malformed: serde_json::Value = serde_json::from_str(&initial.save_state().unwrap()).unwrap();
        malformed["people"]["person:npc"].as_object_mut().unwrap().remove("literacy");
        let error = opening_profile("person:npc", &people, 0, &malformed.to_string()).err().unwrap();
        assert!(error.to_string().contains("missing named-person literacy"));
    }
}
