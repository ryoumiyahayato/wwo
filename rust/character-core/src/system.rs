use crate::health::mortality_roll;
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SNAPSHOT_SCHEMA: &str = "wwo_character_core_v2";
pub const MAX_NAMED_PERSONS: usize = 10_000;
pub const MAX_ADVANCE_DAYS: u32 = 366;
pub const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;

pub trait CharacterHost {
    /// Only register identities already materialized by the population owner.
    fn person_exists(&self, id: &str) -> bool;
    /// Conditions for the interval (day - 1, day], not today's conditions applied
    /// retroactively to a long advance. Missing facts abort the whole advance.
    fn living_conditions(&self, id: &str, day: u32) -> Option<LivingConditions>;
    fn observed_conditions(&self, id: &str, day: u32) -> Option<ObservedConditions> {
        self.living_conditions(id, day).map(Into::into)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterSnapshot {
    pub schema: String,
    pub world_id: String,
    pub day: u32,
    pub seed: u64,
    pub rules: LifeRules,
    pub people: Vec<PersonRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterSystem {
    world_id: String,
    day: u32,
    seed: u64,
    rules: LifeRules,
    people: BTreeMap<String, PersonRecord>,
}

impl CharacterSystem {
    pub fn new(world_id: String, day: u32, seed: u64, rules: LifeRules) -> Result<Self> {
        require(valid_text(&world_id), "invalid world ID")?;
        rules.validate()?;
        Ok(Self {
            world_id,
            day,
            seed,
            rules,
            people: BTreeMap::new(),
        })
    }
    /// Settlement cursor only; the host clock is the world-time authority.
    pub fn day(&self) -> u32 {
        self.day
    }
    pub fn apply_next_event(&mut self, id: &str, event: LifeEvent) -> Result<Option<DeathNotice>> {
        let next = self.record(id)?.event_sequence.checked_add(1)
            .ok_or_else(|| Error("event sequence overflow".into()))?;
        self.apply_event(id, next, event)
    }
    pub fn can_do_physical_work(&self, id: &str) -> Result<bool> {
        let health = &self.record(id)?.health;
        Ok(health.death.is_none() && health.current >= 250)
    }
    pub fn death(&self, id: &str) -> Option<&DeathRecord> {
        self.people.get(id)?.health.death.as_ref()
    }
    pub fn person_count(&self) -> usize {
        self.people.len()
    }
    pub fn identity(&self, id: &str) -> Result<&PersonSeed> {
        Ok(&self.record(id)?.identity)
    }
    pub fn birth_day(&self, id: &str) -> Result<i64> {
        Ok(self.identity(id)?.birth_day)
    }
    pub fn records(&self) -> impl Iterator<Item = &PersonRecord> {
        self.people.values()
    }
    pub fn literacy(&self, id: &str) -> Result<&Literacy> {
        Ok(&self.record(id)?.literacy)
    }
    pub fn can_read(&self, id: &str, language: Language) -> bool {
        self.people.get(id).is_some_and(|person| person.literacy.can_read(language))
    }
    pub fn language(&self, id: &str) -> Option<Language> {
        self.people.get(id)?.literacy.language()
    }
    pub(crate) fn record(&self, id: &str) -> Result<&PersonRecord> {
        self.people
            .get(id)
            .ok_or_else(|| Error("unknown named person".into()))
    }
    pub fn register(&mut self, identity: PersonSeed, host: &impl CharacterHost) -> Result<()> {
        identity.validate(self.day)?;
        require(
            host.person_exists(&identity.id),
            "person must already exist in authoritative population",
        )?;
        require(
            !self.people.contains_key(&identity.id) && self.people.len() < MAX_NAMED_PERSONS,
            "duplicate person or named-person limit",
        )?;
        let mut person = PersonRecord {
            identity,
            registered_day: self.day,
            health: Health::default(),
            experiences: BTreeMap::new(),
            event_sequence: 0,
            literacy: Literacy::default(),
            player: None,
            traits: BTreeMap::new(),
        };
        person.health.recovery_ceiling = self.rules.ceiling(&person, self.day);
        person.health.current = person.health.recovery_ceiling;
        self.people.insert(person.identity.id.clone(), person);
        Ok(())
    }

    pub fn record_opening_literacy(&mut self, id: &str, language: Language, source: &str) -> Result<()> {
        require(self.day == 0, "documented literacy belongs to the opening roster")?;
        let person = self.people.get_mut(id).ok_or_else(|| Error("unknown named person".into()))?;
        require(person.literacy == Literacy::default(), "opening literacy is already recorded")?;
        person.literacy = Literacy::documented_opening(language, source)?;
        Ok(())
    }

    pub fn record_opening_office_languages(&mut self, id: &str, domestic: Language, spoken: Language,
        diplomatic: Option<Language>, source: &str) -> Result<()> {
        require(self.day == 0, "office language belongs to the opening roster")?;
        self.people.get_mut(id).ok_or_else(|| Error("unknown named person".into()))?
            .literacy.grant_office_languages(domestic, spoken, diplomatic, source)
    }

    pub fn create_player(&mut self, id: &str, mut player: PlayerDevelopment) -> Result<()> {
        require(self.day == 0 && self.people.values().all(|record| record.player.is_none()),
            "player prologue must be applied once at opening")?;
        let mut person = self.record(id)?.clone();
        require(person.identity.birth_day == player.birth_day(), "prologue birth date differs from identity")?;
        let opening = player.opening();
        if opening.education == Education::ReadingLessons {
            person.identity.capabilities.insert("literacy".into(), Capability {
                knowledge: 500, practice: 250, ..Capability::default()
            });
        }
        let (domain, knowledge, practice) = match opening.youth {
            Youth::Labor => ("employment", 0, 80),
            Youth::Apprentice => ("employment", 35, 125),
            Youth::CommercialAssistant => ("market_purchase", 75, 90),
            Youth::AdvancedStudy => ("study", 150, 30),
        };
        person.identity.capabilities.insert(domain.into(), Capability { knowledge, practice, ..Capability::default() });
        let permanent_loss = player.opening_injury();
        if permanent_loss > 0 {
            person.health.injuries.push("少年时的旧伤".into());
            person.health.permanent_loss = permanent_loss;
            person.health.recovery_ceiling = self.rules.ceiling(&person, self.day);
        }
        person.health.current = person.health.recovery_ceiling.saturating_sub(player.initial_fatigue());
        person.literacy = player.take_literacy();
        person.player = Some(player);
        person.validate(self.day)?;
        self.people.insert(id.into(), person);
        Ok(())
    }

    pub fn grant_trait(&mut self, id: &str, trait_id: &str, source: &str) -> Result<bool> {
        let def = trait_def(trait_id).ok_or_else(|| Error("unknown trait".into()))?;
        let mut person = self.record(id)?.clone();
        require(person.health.death.is_none(), "cannot grant trait to deceased person")?;
        require(valid_text(source), "invalid trait source")?;
        if person.effective_trait_ids().contains(def.id.as_str()) {
            return Ok(false);
        }
        let age_years = person.age_days(self.day) / DAYS_PER_YEAR;
        require(age_years >= u32::from(def.min_age), "person does not meet trait min_age")?;
        require(
            def.scope == TraitScope::Universal
                || person.player.is_some()
                || source.starts_with("prologue:")
                || source.starts_with("succession:")
                || source.starts_with("office:")
                || source.starts_with("player:"),
            "player-only trait cannot be granted to ordinary NPC",
        )?;
        require(
            exclusive_conflict(person.effective_trait_ids(), &def.id).is_none(),
            "conflicting trait exclusive group",
        )?;
        require(person.traits.len() < MAX_RECORDS, "person trait limit reached")?;
        for eff in &def.effects {
            if eff.trigger == "health.creation_ceiling" && eff.value < 0 {
                let penalty = (-eff.value).min(i32::from(SCALE)) as u16;
                person.health.permanent_loss = person.health.permanent_loss.saturating_add(penalty).min(SCALE);
                person.health.recovery_ceiling = self.rules.ceiling(&person, self.day);
                person.health.current = person.health.current.min(person.health.recovery_ceiling);
            }
        }
        person.traits.insert(
            def.id.clone(),
            TraitInstance {
                id: def.id.clone(),
                source: source.to_owned(),
                granted_day: self.day,
            },
        );
        person.validate(self.day)?;
        self.people.insert(id.to_owned(), person);
        Ok(true)
    }

    pub fn revoke_trait(&mut self, id: &str, trait_id: &str) -> Result<bool> {
        let mut person = self.record(id)?.clone();
        let removed = person.traits.remove(trait_id).is_some();
        if removed {
            person.validate(self.day)?;
            self.people.insert(id.to_owned(), person);
        }
        Ok(removed)
    }

    pub fn seed_npc_traits(&mut self, id: &str, role: NpcRoleHint) -> Result<Vec<String>> {
        let person = self.record(id)?;
        if person.health.death.is_some() || !person.traits.is_empty() || person.player.is_some() {
            return Ok(self.person_trait_ids(id)?);
        }
        let age_years = person.age_days(self.day) / DAYS_PER_YEAR;
        let ids = deterministic_npc_trait_ids(self.seed, id, role, age_years);
        for trait_id in ids {
            let _ = self.grant_trait(id, trait_id, "world:npc_seed")?;
        }
        self.person_trait_ids(id)
    }

    pub fn person_trait_ids(&self, id: &str) -> Result<Vec<String>> {
        Ok(self
            .record(id)?
            .effective_trait_ids()
            .into_iter()
            .map(str::to_owned)
            .collect())
    }

    pub fn negotiation_appetite(&self, id: &str) -> Result<NegotiationAppetite> {
        Ok(self.record(id)?.negotiation_appetite())
    }

    pub fn proposer_modifiers(&self, id: &str) -> Result<ProposerModifiers> {
        Ok(self.record(id)?.proposer_modifiers())
    }

    pub fn org_leader_profile(&self, id: &str) -> Result<OrgLeaderProfile> {
        Ok(self.record(id)?.org_leader_profile())
    }

    pub fn action_modifiers(&self, id: &str, kind: &str) -> Result<ActionTraitModifiers> {
        Ok(self.record(id)?.action_modifiers(kind))
    }

    pub fn military_profile(&self, id: &str) -> Result<MilitaryTraitProfile> {
        Ok(self.record(id)?.military_profile())
    }

    pub fn research_and_succession(&self, id: &str) -> Result<ResearchSuccessionProfile> {
        Ok(self.record(id)?.research_and_succession())
    }

    /// Transfers player-only golden fingers and legacy imprints from predecessor
    /// to successor without forging `PlayerDevelopment` or literacy provenance.
    pub fn transfer_player_mantle(
        &mut self,
        predecessor: &str,
        successor: &str,
        martyr: bool,
        source: &str,
    ) -> Result<Vec<String>> {
        require(valid_text(source), "invalid succession source")?;
        let inherited_ids: Vec<String> = self
            .record(predecessor)?
            .effective_trait_ids()
            .into_iter()
            .filter(|id| {
                trait_def(id).is_some_and(|def| {
                    def.scope == TraitScope::PlayerOnly
                        || def.effects.iter().any(|eff| eff.trigger == "succession.heir_imprint")
                })
            })
            .map(str::to_owned)
            .collect();
        let successor_age = self.record(successor)?.age_days(self.day) / DAYS_PER_YEAR;
        if self.record(successor)?.health.death.is_some() || successor_age < 18 {
            return Ok(Vec::new());
        }
        let mantle_source = if source.starts_with("succession:") {
            source.to_owned()
        } else {
            format!("succession:{source}")
        };
        let mut granted = Vec::new();
        for id in inherited_ids {
            if self.grant_trait(successor, &id, &mantle_source).unwrap_or(false) {
                granted.push(id);
            }
        }
        if self.grant_trait(successor, "heir_of_the_cause", &mantle_source).unwrap_or(false) {
            granted.push("heir_of_the_cause".into());
        }
        if martyr && self.grant_trait(successor, "martyrs_torch", &mantle_source).unwrap_or(false) {
            granted.push("martyrs_torch".into());
        }
        Ok(granted)
    }

    pub fn player_development(&self, id: &str) -> Option<&PlayerDevelopment> {
        self.people.get(id)?.player.as_ref()
    }

    pub fn completed_player_work(&mut self, id: &str, source: &str, manual_trade: bool) -> Result<()> {
        let mut person = self.record(id)?.clone();
        require(person.health.death.is_none(), "work requires a living person")?;
        let player = person.player.as_mut().ok_or_else(|| Error("missing player development".into()))?;
        player.record_source(source)?;
        let capability = person.identity.capabilities.entry("employment".into()).or_default();
        capability.practice = learn_with_rate(capability.practice, 35, capability.learning, player.work_rate(manual_trade));
        player.grow(6, 1);
        person.experiences.entry("learning:employment".into()).or_insert_with(|| Experience {
            id: "learning:employment".into(), label: "完成正式工作".into(), domain: "employment".into(),
            efficiency_delta: 0, expires_day: None,
        });
        person.validate(self.day)?;
        self.people.insert(id.into(), person);
        Ok(())
    }

    pub fn completed_reading_lesson(&mut self, id: &str, language: Language, effort: u16, source: &str) -> Result<()> {
        let mut person = self.record(id)?.clone();
        require(person.health.death.is_none() && (1..=SCALE).contains(&effort), "invalid reading lesson")?;
        let rate = if let Some(player) = person.player.as_mut() {
            let rate = player.study_rate();
            player.reading_lesson(&mut person.literacy, language, effort, source)?;
            rate
        } else {
            person.literacy.reading_lesson(language, effort, 1.0, source)?;
            1.0
        };
        let capability = person.identity.capabilities.entry("literacy".into()).or_default();
        capability.knowledge = learn_with_rate(capability.knowledge, effort, capability.learning, rate);
        person.experiences.entry("learning:literacy".into()).or_insert_with(|| Experience {
            id: "learning:literacy".into(), label: "学习读写".into(), domain: "literacy".into(),
            efficiency_delta: 0, expires_day: None,
        });
        person.validate(self.day)?;
        self.people.insert(id.into(), person);
        Ok(())
    }

    pub fn completed_service(&mut self, id: &str, entry: ServiceRecord) -> Result<()> {
        let mut person = self.record(id)?.clone();
        require(person.health.death.is_none(), "service requires a living person")?;
        person.player.as_mut().ok_or_else(|| Error("missing player development".into()))?
            .record_service(entry, self.day)?;
        person.validate(self.day)?;
        self.people.insert(id.into(), person);
        Ok(())
    }

    /// Atomic on error; applies only at the current settled day. The caller must
    /// first settle earlier time under its original conditions.
    pub fn apply_event(
        &mut self,
        id: &str,
        sequence: u64,
        event: LifeEvent,
    ) -> Result<Option<DeathNotice>> {
        let mut person = self.record(id)?.clone();
        require(
            person.health.death.is_none(),
            "cannot change a deceased person",
        )?;
        require(
            person.event_sequence.checked_add(1) == Some(sequence),
            "event sequence must be next; duplicate or out-of-order event",
        )?;
        match event {
            LifeEvent::Learning {
                domain,
                study,
                practice,
                label,
            } => {
                require(
                    valid_text(&domain)
                        && valid_text(&label)
                        && study <= SCALE
                        && practice <= SCALE,
                    "invalid learning event",
                )?;
                require(
                    person.identity.capabilities.contains_key(&domain)
                        || person.identity.capabilities.len() < MAX_RECORDS,
                    "domain limit",
                )?;
                let capability = person
                    .identity
                    .capabilities
                    .entry(domain.clone())
                    .or_default();
                capability.knowledge = learn(capability.knowledge, study, capability.learning);
                capability.practice = learn(capability.practice, practice, capability.learning);
                let source = format!("learning:{domain}");
                require(
                    person.experiences.contains_key(&source)
                        || person.experiences.len() < MAX_RECORDS,
                    "experience limit",
                )?;
                person.experiences.insert(
                    source.clone(),
                    Experience {
                        id: source,
                        label,
                        domain,
                        efficiency_delta: 0,
                        expires_day: None,
                    },
                );
            }
            LifeEvent::Experience {
                experience,
                knowledge_delta,
                practice_delta,
            } => {
                experience.validate()?;
                require(
                    (-1000..=1000).contains(&knowledge_delta)
                        && (-1000..=1000).contains(&practice_delta)
                        && experience.expires_day.map_or(true, |d| d > self.day),
                    "invalid experience change",
                )?;
                require(
                    !person.experiences.contains_key(&experience.id)
                        && person.experiences.len() < MAX_RECORDS,
                    "duplicate experience source or limit",
                )?;
                let capability = person
                    .identity
                    .capabilities
                    .get_mut(&experience.domain)
                    .ok_or_else(|| Error("unknown experience domain".into()))?;
                capability.knowledge = (i32::from(capability.knowledge)
                    + i32::from(knowledge_delta))
                .clamp(0, 1000) as u16;
                capability.practice = (i32::from(capability.practice) + i32::from(practice_delta))
                    .clamp(0, 1000) as u16;
                person.experiences.insert(experience.id.clone(), experience);
            }
            LifeEvent::Injury {
                label,
                damage,
                permanent_loss,
            } => {
                require(
                    valid_text(&label) && damage <= SCALE && permanent_loss <= SCALE,
                    "invalid injury",
                )?;
                if permanent_loss > 0 && !person.health.injuries.contains(&label) {
                    require(
                        person.health.injuries.len() < MAX_RECORDS,
                        "injury history limit",
                    )?;
                    person.health.injuries.push(label);
                }
                // Constitution reduces the response to the incident, not the
                // host's asset/money/opportunity requirements.
                let attr_rate = person.player.as_ref().map_or(1.0, |player| player.injury_attribute_rate());
                let health_mods = person.health_modifiers();
                let trait_rate = f64::from(health_mods.injury_permanent_loss_mul_bps) / 10_000.0;
                let permanent_loss = (f64::from(permanent_loss) * attr_rate * trait_rate)
                    .round()
                    .min(f64::from(SCALE)) as u16;
                let resistance = (500
                    + i32::from(person.identity.constitution)
                    + health_mods.constitution_delta)
                    .clamp(100, 1500) as u32;
                let effective_damage = (u32::from(damage) * 1000 / resistance).min(1000) as u16;
                person.health.permanent_loss = person
                    .health
                    .permanent_loss
                    .saturating_add(permanent_loss)
                    .min(SCALE);
                person.health.recovery_ceiling = self.rules.ceiling(&person, self.day);
                person.health.current = person
                    .health
                    .current
                    .saturating_sub(effective_damage)
                    .min(person.health.recovery_ceiling);
                if person.health.current == 0 {
                    person.health.death = Some(DeathRecord {
                        day: self.day,
                        cause: "致命损伤".into(),
                    });
                }
            }
            LifeEvent::Disease {
                label,
                severity,
                duration_days,
            } => {
                require(
                    valid_text(&label) && (1..=SCALE).contains(&severity) && duration_days > 0,
                    "invalid disease event",
                )?;
                require(
                    person.health.disease.is_none(),
                    "active disease must finish before another episode",
                )?;
                let until_day = self
                    .day
                    .checked_add(u32::from(duration_days))
                    .ok_or_else(|| Error("disease date overflow".into()))?;
                person.health.disease = Some(Disease {
                    label,
                    severity,
                    until_day,
                });
            }
            LifeEvent::Death { cause } => {
                require(valid_text(&cause), "invalid death cause")?;
                person.health.death = Some(DeathRecord {
                    day: self.day,
                    cause,
                });
            }
        }
        person.event_sequence = sequence;
        person.validate(self.day)?;
        let notice = person.health.death.clone().map(|death| DeathNotice {
            person_id: id.into(),
            death,
        });
        self.people.insert(id.into(), person);
        Ok(notice)
    }

    /// No frame updates. Named people only, once per elapsed simulation day.
    /// Work per call is bounded; repeat in <=366-day chunks for larger advances.
    /// Returns deaths exactly once. Host must adopt them with population/identity
    /// changes in the same candidate-world transaction (see README).
    pub fn advance_to(&mut self, day: u32, host: &impl CharacterHost) -> Result<Vec<DeathNotice>> {
        self.advance(day, host, false)
    }

    /// Native host provides observed conditions and adopts every returned death.
    pub fn advance_observed(&mut self, day: u32, host: &impl CharacterHost) -> Result<Vec<DeathNotice>> {
        self.advance(day, host, true)
    }

    fn advance(&mut self, day: u32, host: &impl CharacterHost, observed: bool) -> Result<Vec<DeathNotice>> {
        require(
            day >= self.day && day - self.day <= MAX_ADVANCE_DAYS,
            "backwards or oversized time advance",
        )?;
        if day == self.day {
            return Ok(Vec::new());
        }
        let mut candidate = self.people.clone();
        let mut deaths = Vec::new();
        for current_day in self.day + 1..=day {
            for person in candidate.values_mut() {
                let was_alive = person.health.death.is_none();
                if was_alive {
                    require(
                        host.person_exists(&person.identity.id),
                        "host person disappeared",
                    )?;
                    let conditions = if !observed {
                        let conditions = host.living_conditions(&person.identity.id, current_day)
                            .ok_or_else(|| Error("missing historical living conditions".into()))?;
                        conditions.validate()?;
                        conditions.into()
                    } else {
                        host.observed_conditions(&person.identity.id, current_day)
                            .ok_or_else(|| Error("missing day observation".into()))?
                    };
                    require([conditions.nutrition, conditions.medical_care, conditions.safety, conditions.rest]
                        .into_iter().flatten().all(|value| value <= SCALE), "invalid living conditions")?;
                    self.rules.settle(
                        person,
                        current_day,
                        &conditions,
                        Some(mortality_roll(self.seed, &person.identity.id, current_day)),
                    );
                    person.validate(current_day)?;
                } else if person.health.disease.as_ref().is_some_and(|d| d.until_day <= current_day) {
                    person.health.disease = None;
                }
                if was_alive {
                    if let Some(death) = &person.health.death {
                        deaths.push(DeathNotice {
                            person_id: person.identity.id.clone(),
                            death: death.clone(),
                        });
                    }
                }
            }
        }
        self.people = candidate;
        self.day = day;
        Ok(deaths)
    }

    pub fn view(&self, id: &str, social: SocialFacts) -> Result<PersonView> {
        let person = self.record(id)?;
        let mut traits: Vec<_> = person
            .experiences
            .values()
            .filter(|e| e.expires_day.map_or(true, |d| d > self.day))
            .map(|e| e.label.clone())
            .collect();
        if person.identity.constitution >= 800 {
            traits.push("体质强健".into());
        }
        let mut trait_details: Vec<TraitView> = person
            .effective_trait_ids()
            .into_iter()
            .filter_map(trait_def)
            .map(TraitView::from)
            .collect();
        trait_details.sort_by(|a, b| {
            b.is_golden_finger
                .cmp(&a.is_golden_finger)
                .then_with(|| a.category.cmp(&b.category))
                .then_with(|| a.label_zh.cmp(&b.label_zh))
        });
        traits.extend(trait_details.iter().map(|t| t.label_zh.clone()));
        traits.extend(person.health.injuries.clone());
        if let Some(disease) = &person.health.disease {
            traits.push(disease.label.clone());
        }
        traits.sort();
        traits.dedup();
        let age_day = person.health.death.as_ref().map_or(self.day, |d| d.day);
        Ok(PersonView {
            id: id.into(),
            name: person.identity.name.clone(),
            age_years: person.age_days(age_day) / DAYS_PER_YEAR,
            health_status: person.health.status().into(),
            traits,
            trait_details,
            history: person
                .experiences
                .values()
                .map(|e| e.label.clone())
                .collect(),
            social,
        })
    }
    /// Full backend state: do not send to normal player UI.
    pub fn snapshot(&self) -> CharacterSnapshot {
        CharacterSnapshot {
            schema: SNAPSHOT_SCHEMA.into(),
            world_id: self.world_id.clone(),
            day: self.day,
            seed: self.seed,
            rules: self.rules.clone(),
            people: self.people.values().cloned().collect(),
        }
    }
    pub fn from_snapshot(
        snapshot: CharacterSnapshot,
        world_id: &str,
        host_day: u32,
        host: &impl CharacterHost,
    ) -> Result<Self> {
        require(
            snapshot.schema == SNAPSHOT_SCHEMA
                && snapshot.world_id == world_id
                && snapshot.day == host_day,
            "snapshot schema, world or clock mismatch",
        )?;
        require(
            snapshot.people.len() <= MAX_NAMED_PERSONS,
            "snapshot person limit",
        )?;
        let mut candidate = Self::new(
            snapshot.world_id,
            snapshot.day,
            snapshot.seed,
            snapshot.rules,
        )?;
        for person in snapshot.people {
            person.validate(host_day)?;
            require(
                host.person_exists(&person.identity.id)
                    && !candidate.people.contains_key(&person.identity.id),
                "snapshot has missing or duplicate person",
            )?;
            let ceiling_day = person.health.death.as_ref().map_or(host_day, |d| d.day);
            require(
                person.health.recovery_ceiling == candidate.rules.ceiling(&person, ceiling_day),
                "snapshot recovery ceiling disagrees with rules",
            )?;
            candidate.people.insert(person.identity.id.clone(), person);
        }
        Ok(candidate)
    }
    pub fn to_json(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(&self.snapshot()).map_err(|e| Error(e.to_string()))?;
        require(bytes.len() <= MAX_SNAPSHOT_BYTES, "snapshot byte limit")?;
        Ok(bytes)
    }
    /// Candidate restore; never changes an existing world on parse/validation failure.
    pub fn from_json(
        bytes: &[u8],
        world_id: &str,
        host_day: u32,
        host: &impl CharacterHost,
    ) -> Result<Self> {
        require(bytes.len() <= MAX_SNAPSHOT_BYTES, "snapshot byte limit")?;
        let mut value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| Error(e.to_string()))?;
        if value.get("schema").and_then(serde_json::Value::as_str) == Some("wwo_character_core_v1") {
            let people = value.get_mut("people").and_then(serde_json::Value::as_array_mut)
                .ok_or_else(|| Error("invalid legacy character people".into()))?;
            for person in people {
                let record = person.as_object_mut().ok_or_else(|| Error("invalid legacy character record".into()))?;
                require(!record.contains_key("literacy"), "legacy snapshot contains current literacy state")?;
                let mut player: Option<PlayerDevelopment> = serde_json::from_value(
                    record.get("player").cloned().unwrap_or(serde_json::Value::Null),
                ).map_err(|e| Error(e.to_string()))?;
                let literacy = player.as_mut().map(PlayerDevelopment::migrate_legacy_literacy)
                    .transpose()?.unwrap_or_default();
                record.insert("literacy".into(), serde_json::to_value(literacy).map_err(|e| Error(e.to_string()))?);
                if let Some(player) = player {
                    record.insert("player".into(), serde_json::to_value(player).map_err(|e| Error(e.to_string()))?);
                }
            }
            value["schema"] = SNAPSHOT_SCHEMA.into();
        }
        let snapshot = serde_json::from_value(value).map_err(|e| Error(e.to_string()))?;
        Self::from_snapshot(snapshot, world_id, host_day, host)
    }
}

fn learn(current: u16, effort: u16, learning: u16) -> u16 {
    learn_with_rate(current, effort, learning, 1.0)
}

fn learn_with_rate(current: u16, effort: u16, learning: u16, rate: f64) -> u16 {
    if effort == 0 || current == SCALE {
        return current;
    }
    let gain = (f64::from(effort) * f64::from(250 + learning) * f64::from(SCALE - current)
        * rate / 1_000_000.0).floor().max(1.0) as u64;
    (u64::from(current) + gain).min(u64::from(SCALE)) as u16
}
