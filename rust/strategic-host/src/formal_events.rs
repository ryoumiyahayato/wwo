//! Dated world decisions. The journal owns decisions; territory, goods and cash have their usual owners.
use super::{
    invalid, local_id,
    organization_registration::{InitialController, TerritorialChange, TerritorialOrder},
    InitialWorld,
};
use crate::{
    administrative::{AdminId, Occupation},
    calendar::{month_length, year_start_day},
    diagnostics::{Diagnostic, DiagnosticReport},
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_save::{field, integer, map, tagged},
};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::OnceLock,
};

/// Both date bounds include the entire civil day. Day zero is 1900-01-01.
fn date<'de, D: Deserializer<'de>>(input: D) -> Result<i64, D::Error> {
    let value = String::deserialize(input)?;
    let parse = || {
        let mut parts = value.split('-');
        let year: i32 = parts.next()?.parse().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        if !(1900..=9999).contains(&year)
            || !(1..=12).contains(&month)
            || !(1..=month_length(year, month)).contains(&day)
            || value != format!("{year:04}-{month:02}-{day:02}")
        {
            return None;
        }
        Some(
            year_start_day(i64::from(year)) - year_start_day(1900)
                + i64::from((1..month).map(|m| month_length(year, m)).sum::<u32>() + day - 1),
        )
    };
    parse().ok_or_else(|| serde::de::Error::custom(format!("invalid event date {value}")))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub id: String,
    pub title: String,
    pub region: String,
    pub background: String,
    pub source: String,
    #[serde(deserialize_with = "date")]
    pub first_day: i64,
    #[serde(deserialize_with = "date")]
    pub last_day: i64,
    /// Absent means once per world. Otherwise wait this many days after a decision.
    pub cooldown_days: Option<u16>,
    pub conditions: Vec<Condition>,
    pub options: Vec<EventOption>,
    /// If omitted, an unanswered activity lapses at the end of its window.
    pub default_option: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Condition {
    Controller { admin: AdminId, government: Option<String> },
    OrganizationActive { id: String },
    PersonAlive { id: String, alive: bool },
    Chosen { event: String, option: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventOption {
    pub id: String,
    pub label: String,
    pub effect: Effect,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    Record,
    Territory {
        change: TerritorialChange,
        occupation: Occupation,
    },
    /// An organization buys and uses supplies for this activity at its own market.
    Procurement {
        organization: String,
        good: String,
        quantity_milli: i64,
    },
    /// Ring-fence existing market receipts until the specified duration elapses.
    MarketReserve {
        unit: String,
        centimes: i64,
        days: u16,
    },
}

impl Definition {
    fn option(&self, id: &str) -> Option<&EventOption> {
        self.options.iter().find(|o| o.id == id)
    }
    fn closes(&self) -> i64 {
        (self.last_day + 1) * MINUTES_PER_DAY
    }
    fn matches(&self, world: &InitialWorld) -> bool {
        self.conditions.iter().all(|c| match c {
            Condition::Controller { admin, government } => {
                world.administration().get(*admin).is_some_and(|row| &row.controlling_government_org_id == government)
            }
            Condition::OrganizationActive { id } => {
                world.organization(id).is_some()
                    || world.political_organization(id).is_some() && world.political_successor(id).is_none()
            }
            Condition::PersonAlive { id, alive } => {
                world.person(id).is_some() && world.population.unit_for_person(id).is_some() == *alive
            }
            Condition::Chosen { event, option } => world.historical_event_log().iter().any(|row| {
                row.event == *event && matches!(&row.outcome, Some(Outcome::Chosen { option: id, .. }) if id == option)
            }),
        })
    }
}

type Catalogue = BTreeMap<String, Definition>;
fn catalogue() -> io::Result<&'static Catalogue> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Table {
        simulation_basis: String,
        events: Vec<Definition>,
    }
    static DATA: OnceLock<io::Result<Catalogue>> = OnceLock::new();
    DATA.get_or_init(|| {
        let table: Table =
            serde_json::from_slice(include_bytes!("../../../data/world_map/historical/events_1900.json"))?;
        if table.simulation_basis.trim().is_empty() {
            return Err(invalid("missing event simulation basis"));
        }
        let mut result = Catalogue::new();
        for event in table.events {
            let mut ids = BTreeSet::new();
            if !local_id(&event.id)
                || event.first_day > event.last_day
                || event.cooldown_days == Some(0)
                || event.options.is_empty()
                || event.options.iter().any(|opt| {
                    !local_id(&opt.id)
                        || !ids.insert(&opt.id)
                        || opt.label.is_empty()
                        || match &opt.effect {
                            Effect::MarketReserve { centimes, days, .. } => {
                                !(1..=MAX_AMOUNT).contains(centimes) || *days == 0
                            }
                            Effect::Procurement { quantity_milli, .. } => !(1..=MAX_AMOUNT).contains(quantity_milli),
                            _ => false,
                        }
                })
                || result.contains_key(&event.id)
            {
                return Err(invalid(format!("invalid historical event {}", event.id)));
            }
            result.insert(event.id.clone(), event);
        }
        let mut report = DiagnosticReport::new("world.event_catalogue");
        for event in result.values() {
            if let Some(option) = event.default_option.as_ref().filter(|id| event.option(id).is_none()) {
                report.push(Diagnostic::error("EVENT_OPTION_MISSING", "formal_events", "world.event_catalogue",
                    "事件到期时的默认选项无法执行", "default_option 未在当前事件登记")
                    .with_record(&event.id).with_field("default_option").with_dependency(option)
                    .embedded("data/world_map/historical/events_1900.json"));
            }
            for (index, condition) in event.conditions.iter().enumerate() {
                if let Condition::Chosen { event: prior, option } = condition {
                    if result.get(prior).and_then(|row| row.option(option)).is_none() {
                        report.push(Diagnostic::error("EVENT_PREREQUISITE_MISSING", "formal_events", "world.event_catalogue",
                            "历史事件的前置选项无法匹配", "chosen 条件引用的事件或选项未登记")
                            .with_record(&event.id).with_field(format!("conditions[{index}]"))
                            .with_dependency(format!("{prior}/{option}"))
                            .embedded("data/world_map/historical/events_1900.json"));
                    }
                }
            }
        }
        if report.has_errors() { return Err(report.into_io()); }
        Ok(result)
    })
    .as_ref()
    .map_err(|err| DiagnosticReport::from_error("world.event_catalogue", err).into_io())
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Occurrence {
    pub event: String,
    pub opened: i64,
    pub outcome: Option<Outcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paid: Option<i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    Chosen { at: i64, option: String, centimes: i64 },
    Lapsed { at: i64, reason: Option<String> },
}

const REFERENCE_PREFIX: &str = "wwo:formal_event:";

impl Occurrence {
    fn next_opening(&self, def: &Definition) -> Option<i64> {
        let Some(Outcome::Chosen { at, .. }) = self.outcome else { return None };
        let next = at + i64::from(def.cooldown_days?) * MINUTES_PER_DAY;
        (next < def.closes()).then_some(next)
    }

    fn reference(&self) -> String {
        format!("{REFERENCE_PREFIX}{}:{}", self.event, self.opened)
    }
}

pub(super) struct EventBook {
    defs: &'static Catalogue,
    log: Vec<Occurrence>,
    latest: BTreeMap<String, usize>,
    // Derived from chosen options on restore. A ledger hold is never applied twice.
    releases: BTreeMap<(i64, usize), i64>,
    scanned_minute: Option<i64>,
}

impl EventBook {
    pub(super) fn open() -> io::Result<Self> {
        Ok(Self {
            defs: catalogue()?,
            log: Vec::new(),
            latest: BTreeMap::new(),
            releases: BTreeMap::new(),
            scanned_minute: None,
        })
    }
    fn append(&mut self, row: Occurrence) {
        self.latest.insert(row.event.clone(), self.log.len());
        self.log.push(row);
    }
}

impl InitialWorld {
    /// Validate declarations, not whether an event is currently executable.
    /// Inactive directory rows, deceased people and governments explicitly
    /// founded by another option remain valid identities.
    pub(super) fn historical_event_reference_diagnostics(&self) -> Vec<Diagnostic> {
        let mut diagnostics = Vec::new();
        let registered_districts = match crate::administrative::registered_district_ids() {
            Ok(rows) => Some(rows),
            Err(error) => {
                diagnostics.extend(DiagnosticReport::from_error("world.assembly", &error).diagnostics);
                None
            }
        };
        let district = |id: AdminId| self.administrative_opening.region_id(id).is_some()
            || registered_districts.as_ref().is_none_or(|ids| ids.contains(&id));
        let missing = |event: &str, field: &str, dependency: &str, expected: &str| {
            Diagnostic::error("EVENT_REFERENCE_MISSING", "formal_events", "world.assembly",
                "事件条件无法匹配或选项效果无法执行", "事件静态引用的依赖从未登记")
                .with_record(event).with_field(field).with_dependency(dependency)
                .with_expected(expected).with_actual("缺失")
                .embedded("data/world_map/historical/events_1900.json")
        };
        let mut founded = BTreeMap::new();
        for event in self.historical_events.defs.values() {
            for option in &event.options {
                let (seed, field) = match &option.effect {
                    Effect::Territory { change: TerritorialChange::Initialize {
                        controller: InitialController::Founded(seed), ..
                    }, .. } => (seed, "controller.founded"),
                    Effect::Territory { change: TerritorialChange::Secede { founded: seed, .. }, .. } => (seed, "founded"),
                    _ => continue,
                };
                let valid = seed.id.strip_prefix("organization:gov_").is_some_and(local_id)
                    && seed.id.len() <= 240 && !seed.name.trim().is_empty() && seed.name.len() <= 240
                    && !self.organization_directory.governments.contains(&seed.id)
                    && !self.organization_directory.rows.contains_key(&seed.id);
                if !valid || founded.get(seed.id.as_str()).is_some_and(|old| *old != seed) {
                    diagnostics.push(Diagnostic::error("EVENT_FOUNDED_ID_INVALID", "formal_events", "world.assembly",
                        "待创建政府无法登记，依赖它的后续事件不可达", "政府声明无效或与既有身份/另一声明冲突")
                        .with_record(&event.id).with_field(format!("options.{}.effect.change.{field}", option.id))
                        .with_dependency(&seed.id)
                        .embedded("data/world_map/historical/events_1900.json"));
                } else {
                    founded.insert(seed.id.as_str(), seed);
                }
            }
        }
        let political = |id: &str| self.political_organization(id).is_some() || founded.contains_key(id);
        let organization = |id: &str| political(id) || self.organization_directory.rows.contains_key(id)
            || self.organization(id).is_some();
        for event in self.historical_events.defs.values() {
            let mut require = |valid: bool, field: &str, dependency: &str, expected: &str| {
                if !valid { diagnostics.push(missing(&event.id, field, dependency, expected)); }
            };
            for (index, condition) in event.conditions.iter().enumerate() {
                let field = format!("conditions[{index}]");
                match condition {
                    Condition::Controller { admin, government } => {
                        require(district(*admin),
                            &format!("{field}.admin"), &admin.index().to_string(), "已登记的政区 ID（允许暂不活跃）");
                        if let Some(id) = government {
                            require(political(id), &format!("{field}.government"), id, "已登记或明确待创建的政府 ID");
                        }
                    }
                    Condition::OrganizationActive { id } => require(organization(id), &format!("{field}.id"),
                        id, "已登记的组织或明确待创建的政府 ID（允许暂不活跃）"),
                    Condition::PersonAlive { id, .. } => require(self.person(id).is_some()
                        || self.identities.contains_key(id) || self.organization_directory.declares_person(id),
                        &format!("{field}.id"), id, "已登记的人物或具名人物 seed（不要求当前存活）"),
                    Condition::Chosen { event: prior, option } => {
                        require(self.historical_events.defs.contains_key(prior), &format!("{field}.event"),
                            prior, "已登记的历史事件 ID");
                        if let Some(previous) = self.historical_events.defs.get(prior) {
                            require(previous.option(option).is_some(), &format!("{field}.option"),
                                &format!("{prior}/{option}"), "前置事件中声明的选项 ID");
                        }
                    }
                }
            }
            for option in &event.options {
                let field = format!("options.{}.effect", option.id);
                match &option.effect {
                    Effect::Record => (),
                    Effect::Procurement { organization: id, good, .. } => {
                        require(organization(id), &format!("{field}.organization"), id, "已登记的采购组织 ID");
                        require(self.macro_economy.commodity_info(good).is_some(), &format!("{field}.good"),
                            good, "已登记的商品 ID");
                    }
                    Effect::MarketReserve { unit, .. } => require(self.macro_economy.markets().contains_key(unit),
                        &format!("{field}.unit"), unit, "已登记的正式市场单位 ID"),
                    Effect::Territory { change, .. } => {
                        let regions = match change {
                            TerritorialChange::Initialize { regions, controller } => {
                                if let InitialController::Existing(id) = controller {
                                    require(political(id), &format!("{field}.change.controller.existing"),
                                        id, "已登记或明确待创建的政府 ID");
                                }
                                Some(regions)
                            }
                            TerritorialChange::Transfer { regions, from, to } => {
                                require(political(from), &format!("{field}.change.from"), from, "已登记或明确待创建的政府 ID");
                                require(political(to), &format!("{field}.change.to"), to, "已登记或明确待创建的政府 ID");
                                Some(regions)
                            }
                            TerritorialChange::Secede { regions, from, .. } => {
                                require(political(from), &format!("{field}.change.from"), from, "已登记或明确待创建的政府 ID");
                                Some(regions)
                            }
                            TerritorialChange::Merge { from, into } => {
                                require(political(from), &format!("{field}.change.from"), from, "已登记或明确待创建的政府 ID");
                                require(political(into), &format!("{field}.change.into"), into, "已登记或明确待创建的政府 ID");
                                None
                            }
                        };
                        for admin in regions.into_iter().flatten() {
                            require(district(*admin),
                                &format!("{field}.change.regions"), &admin.index().to_string(), "已登记的政区 ID（允许暂不活跃）");
                        }
                    }
                }
            }
        }
        diagnostics
    }

    pub fn historical_event_log(&self) -> &[Occurrence] {
        &self.historical_events.log
    }

    pub fn pending_player_event_index(&self, deferred: &BTreeSet<usize>) -> Option<usize> {
        self.historical_event_log().iter().enumerate().position(|(index, row)| {
            row.outcome.is_none() && !deferred.contains(&index) && self.player_event(&row.event)
        })
    }

    pub(super) fn public_scandal(&self, government: &str) -> bool {
        // The Putumayo report is a published exposure in the historical catalogue.
        // It becomes bargaining leverage only once this world's journal records publication.
        government == "organization:gov_peru_1900" && self.historical_event_log().iter().rev().any(|row|
            row.event == "putumayo_report" && self.clock.current_day() - row.opened / MINUTES_PER_DAY < 90)
    }

    pub fn historical_event_definition(&self, id: &str) -> Option<&'static Definition> {
        self.historical_events.defs.get(id)
    }

    /// Visibility in the personal HUD. Local interest does not confer decision or spending authority.
    pub fn player_event(&self, event: &str) -> bool {
        let Some(polity) = self.sources.polities.get(self.opening_source()) else { return false };
        let polity_id = polity.runtime_id();
        let government = self.organization_directory.governments.for_polity(&polity_id);
        let party = |id: &str| {
            government == Some(id) || self.player_organization_role(id).is_some()
                || self.organization(id).is_some_and(|org| {
                    self.character_location_at(&org.place).polity_id == Some(polity.id.as_str())
                })
        };
        let district = |id: &AdminId| self.administration().get(*id).is_some_and(|row| {
            row.legal_polity_id.as_deref() == Some(&polity_id)
                || row.controlling_government_org_id.as_deref().is_some_and(&party)
        });
        let mut pending = vec![event];
        let mut seen = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !seen.insert(id) { continue; }
            let Some(def) = self.historical_event_definition(id) else { continue };
            for condition in &def.conditions {
                match condition {
                    Condition::OrganizationActive { id } if party(id) => return true,
                    Condition::PersonAlive { id, .. } if id == &self.player => return true,
                    Condition::Controller { admin, government } if district(admin)
                        || government.as_deref().is_some_and(&party) => return true,
                    Condition::Chosen { event, .. } => pending.push(event),
                    _ => {}
                }
            }
            if def.options.iter().any(|option| match &option.effect {
                Effect::Procurement { organization, .. } => party(organization),
                Effect::MarketReserve { unit, .. } => unit == &polity.id || self.domestic_market() == Some(unit.as_str()),
                Effect::Territory { change, .. } => match change {
                    TerritorialChange::Initialize { regions, .. } => regions.iter().any(&district),
                    TerritorialChange::Transfer { from, to, regions } => party(from) || party(to) || regions.iter().any(&district),
                    TerritorialChange::Secede { from, regions, .. } => party(from) || regions.iter().any(&district),
                    TerritorialChange::Merge { from, into } => party(from) || party(into),
                },
                Effect::Record => false,
            }) { return true; }
        }
        false
    }

    fn represents_event_party(&self, organization: &str, actor: &str) -> bool {
        self.serves_government(organization, actor)
            || self.organization_can_manage(organization, actor)
            || self.civic_leader(organization) == Some(actor)
            || self.active_coordinator(organization) == Some(actor)
    }

    fn event_effect_authorized(&self, effect: &Effect, actor: &str) -> bool {
        match effect {
            Effect::Record => false,
            Effect::Procurement { organization, .. } => {
                // The command spends the firm's account, not the observer's personal cash.
                self.organization_can_manage(organization, actor)
                    && self.organization(organization).is_some_and(|org| {
                        org.firm.as_deref().and_then(|firm| self.ledger.default_account(firm))
                            .is_some_and(|account| Some(account.account_id) == org.account.as_deref())
                    })
            }
            Effect::MarketReserve { unit, .. } => {
                // A shared market account cannot be frozen on the authority of just one
                // of its current jurisdictions. Unknown ownership grants no mandate.
                let owners = self.customs_shares(unit, None);
                !owners.is_empty() && owners.keys().all(|owner| {
                    owner.as_deref().is_some_and(|government| self.serves_government(government, actor))
                }) && self.macro_economy.markets().get(unit).is_some_and(|market| {
                    self.ledger.default_account(&market.id).is_some_and(|account| {
                        account.account_id == format!("account:market_receipts:{}", market.id)
                    })
                })
            }
            Effect::Territory { change, .. } => match change {
                TerritorialChange::Initialize { controller: InitialController::Existing(id), .. } => {
                    self.serves_government(id, actor)
                }
                // Founding an unrepresented government is a world adjudication, not a citizen command.
                TerritorialChange::Initialize { controller: InitialController::Founded(_), .. } => false,
                TerritorialChange::Transfer { from, to, .. }
                | TerritorialChange::Merge { from, into: to } => {
                    self.serves_government(from, actor) && self.serves_government(to, actor)
                }
                TerritorialChange::Secede { from, .. } => self.serves_government(from, actor),
            },
        }
    }

    fn event_decision_authorized(&self, event: &str, actor: &str) -> bool {
        let Some(def) = self.historical_event_definition(event) else { return false };
        for condition in &def.conditions {
            match condition {
                Condition::OrganizationActive { id } if self.represents_event_party(id, actor) => return true,
                Condition::PersonAlive { id, alive: true } => {
                    if id == actor || self.regime_office_for(id)
                        .is_some_and(|government| self.serves_government(government, actor)) {
                        return true;
                    }
                }
                Condition::Controller { admin, government } => {
                    if government.as_deref().is_some_and(|id| self.serves_government(id, actor))
                        || self.administration().get(*admin)
                            .and_then(|row| row.controlling_government_org_id.as_deref())
                            .is_some_and(|id| self.serves_government(id, actor)) {
                        return true;
                    }
                }
                // Causal prerequisites cross borders. They confer visibility, never a
                // mandate over a later country's decisions. Unassigned decisions stay
                // with the world's existing default adjudication.
                _ => {}
            }
        }
        def.options.iter().any(|option| self.event_effect_authorized(&option.effect, actor))
    }

    /// Personal decisions are authorized against the selected effect's actual owners.
    /// A different option's parties, birthplace or mere membership supply no spending mandate.
    pub fn choose_player_historical_event(&mut self, event: &str, opened: i64, choice: &str) -> io::Result<()> {
        if !self.player_alive() { return Err(invalid("人物已故，不能办理事件决定")); }
        let def = self.historical_event_definition(event).ok_or_else(|| invalid("unknown historical event"))?;
        let option = def.option(choice).ok_or_else(|| invalid("unknown historical option"))?;
        let authorized = match &option.effect {
            Effect::Record => self.event_decision_authorized(event, &self.player),
            effect => self.event_effect_authorized(effect, &self.player),
        };
        if !authorized {
            return Err(invalid("当前人物无权代表该选项涉及的政府、组织或付款账户"));
        }
        self.choose_historical_event(event, opened, choice)
    }

    pub fn pending_historical_events(&self) -> impl Iterator<Item = (&Occurrence, &'static Definition)> {
        self.historical_event_log()
            .iter()
            .filter(|row| row.outcome.is_none())
            .map(|row| (row, &self.historical_events.defs[&row.event]))
    }

    pub(super) fn open_historical_events(&mut self) {
        let now = self.clock.snapshot().total_minutes;
        if self.historical_events.scanned_minute == Some(now) {
            return;
        }
        self.historical_events.scanned_minute = Some(now);
        let day = self.clock.current_day();
        for def in self.historical_events.defs.values() {
            if (def.first_day..=def.last_day).contains(&day)
                && self.historical_events.latest.get(&def.id).is_none_or(|&index| {
                    self.historical_event_log()[index].next_opening(def).is_some_and(|next| next <= now)
                })
                && def.matches(self)
            {
                self.historical_events.append(Occurrence { event: def.id.clone(), opened: now, outcome: None, paid: None });
                self.report_history(def, None);
            }
        }
    }

    pub(super) fn next_historical_boundary(&self) -> Option<i64> {
        let book = &self.historical_events;
        let now = self.clock.snapshot().total_minutes;
        let cooldowns = book
            .latest
            .iter()
            .filter_map(|(id, &i)| book.log[i].next_opening(&book.defs[id]))
            .filter(|&next| next > now);
        book.releases.first_key_value().map(|(&(minute, _), _)| minute).into_iter().chain(cooldowns).min()
    }

    pub(super) fn settle_historical_events(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        while let Some((&(end, index), &centimes)) = self.historical_events.releases.first_key_value() {
            if end > now {
                break;
            }
            self.ledger.release(&self.historical_event_log()[index].reference(), centimes)?;
            self.historical_events.releases.pop_first();
        }
        if now % MINUTES_PER_DAY == 0 {
            for def in self.historical_events.defs.values().filter(|def| def.closes() == now) {
                let Some(&i) = self.historical_events.latest.get(&def.id) else { continue };
                if self.historical_event_log()[i].outcome.is_some() {
                    continue;
                }
                let reason = match &def.default_option {
                    Some(id) => match self.choose_event(i, def, id) {
                        Ok(()) => continue,
                        Err(error) => Some(error.to_string()),
                    },
                    None => None,
                };
                self.historical_events.log[i].outcome = Some(Outcome::Lapsed { at: now, reason });
            }
        }
        self.open_historical_events();
        Ok(())
    }

    /// Internal world adjudication; personal commands must use the authorized entry point above.
    /// The occurrence minute protects a later repeat from a stale command.
    pub(super) fn choose_historical_event(&mut self, event: &str, opened: i64, option: &str) -> io::Result<()> {
        let def = self.historical_event_definition(event).ok_or_else(|| invalid("unknown historical event"))?;
        let &index = self.historical_events.latest.get(event).ok_or_else(|| invalid("event has not opened"))?;
        let row = &self.historical_event_log()[index];
        if row.opened != opened || row.outcome.is_some() || self.clock.current_day() > def.last_day {
            return Err(invalid("historical decision is no longer pending"));
        }
        self.choose_event(index, def, option)?;
        self.historical_events.scanned_minute = None;
        self.open_historical_events();
        Ok(())
    }

    fn choose_event(&mut self, index: usize, def: &Definition, choice: &str) -> io::Result<()> {
        let option = def.option(choice).ok_or_else(|| invalid("unknown historical option"))?;
        if !def.matches(self) {
            return Err(invalid("historical event conditions have changed"));
        }
        let at = self.clock.snapshot().total_minutes;
        let reference = self.historical_event_log()[index].reference();
        let centimes = match &option.effect {
            Effect::Record => 0,
            Effect::Territory { change, occupation } => {
                let order = TerritorialOrder { id: reference, change: change.clone(), occupation: *occupation };
                let event = self.apply_territorial_order(order)?;
                if event.rejected || event.minute != at {
                    return Err(invalid("territorial decision already recorded"));
                }
                0
            }
            Effect::MarketReserve { unit, days, centimes } => {
                let market = self.macro_economy.markets().get(unit).ok_or_else(|| invalid("unknown event market"))?;
                let account =
                    self.ledger.default_account(&market.id).ok_or_else(|| invalid("market has no receipts"))?;
                let account = account.account_id.to_owned();
                self.ledger.reserve(&reference, &account, *centimes)?;
                self.historical_events.releases.insert((at + i64::from(*days) * MINUTES_PER_DAY, index), *centimes);
                *centimes
            }
            Effect::Procurement { organization, good, quantity_milli } => {
                let org = self.organization(organization).ok_or_else(|| invalid("event purchaser is inactive"))?;
                let firm = org.firm.clone().ok_or_else(|| invalid("event purchaser has no spending account"))?;
                let unit = org.unit.clone();
                let market = self.macro_economy.markets().get(&unit).ok_or_else(|| invalid("unknown event market"))?;
                let market = market.id.clone();
                let center = self.stock_center(&unit,&org.place);
                let quote = self.retail_quote_at(&unit, &center, good, *quantity_milli)?;
                let price = quote.unit_centimes;
                let ledger = &mut self.ledger;
                let (amount, ()) =
                    self.macro_economy.sell_existing_stock(&unit, &market, quote, price, |amount| {
                        ledger.buy_from_market(&firm, &market, &reference, amount, at)
                    })?;
                amount
            }
        };
        self.historical_events.log[index].outcome = Some(Outcome::Chosen { at, option: choice.to_owned(), centimes });
        self.report_history(def, Some(option));
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn close_event_receipts(&mut self, cutoff: i64) {
        for row in &mut self.historical_events.log {
            if row.paid.is_none() && matches!(row.outcome, Some(Outcome::Chosen { at, .. }) if at < cutoff) {
                let id = format!("purchase:{}", row.reference());
                if !self.ledger.disputed(&id) {
                    row.paid = self.ledger.payment(&id).map(|r| r.amount);
                }
            }
        }
    }

    pub(super) fn restore_historical_events(&mut self, rows: Vec<Occurrence>, ledger: &Value) -> io::Result<()> {
        let mut book = EventBook::open()?;
        let now = self.clock.snapshot().total_minutes;
        let mut payments = BTreeSet::new();
        let mut orders = BTreeSet::new();
        let mut holds = BTreeMap::new();
        for row in rows {
            let invalid_row = || invalid(format!("invalid saved historical occurrence {}", row.event));
            let def = book.defs.get(&row.event).ok_or_else(invalid_row)?;
            if !(def.first_day * MINUTES_PER_DAY..def.closes()).contains(&row.opened)
                || row.opened > now
                || book.log.last().is_some_and(|last| row.opened < last.opened)
                || book
                    .latest
                    .get(&row.event)
                    .is_some_and(|&i| book.log[i].next_opening(def).is_none_or(|next| row.opened < next))
                || def.conditions.iter().any(|c| {
                    matches!(c, Condition::Chosen { event, option } if !book.log.iter().any(|previous|
                    &previous.event == event && matches!(&previous.outcome, Some(Outcome::Chosen { at, option: id, .. })
                        if *at <= row.opened && id == option)))
                })
            {
                return Err(invalid_row());
            }
            let reference = row.reference();
            match &row.outcome {
                None if now < def.closes() => (),
                Some(Outcome::Lapsed { at, reason })
                    if *at == def.closes()
                        && *at <= now
                        && reason.is_some() == def.default_option.is_some()
                        && reason.as_ref().is_none_or(|s| !s.is_empty() && s.len() <= 1024) =>
                {
                    ()
                }
                Some(Outcome::Chosen { at, option, centimes })
                    if (row.opened..=now.min(def.closes())).contains(at)
                        && (*at < def.closes() || def.default_option.as_ref() == Some(option)) =>
                {
                    let effect = &def.option(option).ok_or_else(invalid_row)?.effect;
                    match effect {
                        Effect::Record if *centimes == 0 => (),
                        Effect::Territory { change, occupation } if *centimes == 0 => {
                            if !self.territorial_events().iter().any(|e| {
                                e.order.id == reference
                                    && e.minute == *at
                                    && !e.rejected
                                    && &e.order.change == change
                                    && e.order.occupation == *occupation
                            }) {
                                return Err(invalid_row());
                            }
                            orders.insert(reference);
                        }
                        Effect::Procurement { organization, .. } => {
                            let org = self.organization(organization).ok_or_else(invalid_row)?;
                            let account = org.account.as_ref().ok_or_else(invalid_row)?;
                            let market = self.macro_economy.markets().get(&org.unit).ok_or_else(invalid_row)?;
                            let id = format!("purchase:{reference}");
                            if let Some(amount) = row.paid {
                                if amount <= 0 || amount != *centimes || !self.ledger.before_window(*at)
                                    || self.ledger.payment(&id).is_some() { return Err(invalid_row()); }
                            } else if self.ledger.payment_minute(&id) != Some(*at)
                                || !self.ledger.has_payment(
                                    &id,
                                    account,
                                    &format!("account:market_receipts:{}", market.id),
                                    *centimes,
                                    "purchase",
                                    &reference,
                                )
                            {
                                return Err(invalid_row());
                            }
                            payments.insert(id);
                        }
                        Effect::MarketReserve { unit, days, centimes: amount } if amount == centimes => {
                            let end = at + i64::from(*days) * MINUTES_PER_DAY;
                            if end > now {
                                let market = self.macro_economy.markets().get(unit).ok_or_else(invalid_row)?;
                                holds.insert(reference, (format!("account:market_receipts:{}", market.id), *amount));
                                book.releases.insert((end, book.log.len()), *amount);
                            }
                        }
                        _ => return Err(invalid_row()),
                    }
                }
                _ => return Err(invalid_row()),
            }
            book.append(row);
        }
        // A missing journal entry must not leave a second payable purchase, an orphaned hold,
        // or a territorial decision that can be submitted again after loading.
        if self
            .territorial_events()
            .iter()
            .any(|e| e.order.id.starts_with(REFERENCE_PREFIX) && !orders.contains(&e.order.id))
        {
            return Err(invalid("orphaned historical territorial order"));
        }
        let header = map(ledger)?;
        for tx in tagged(field(header, "transactions")?, "array")? {
            let id = field(map(tx)?, "transaction_id")?.as_str().unwrap_or_default();
            if id.strip_prefix("purchase:").is_some_and(|reference| reference.starts_with(REFERENCE_PREFIX))
                && !payments.contains(id)
            {
                return Err(invalid("orphaned historical purchase"));
            }
        }
        for pair in map(field(header, "r1_reservations")?)? {
            let id = pair[0].as_str().unwrap_or_default();
            if !id.starts_with(REFERENCE_PREFIX) {
                continue;
            }
            let fields = map(&pair[1])?;
            let Some((account, amount)) = holds.remove(id) else {
                return Err(invalid("orphaned historical cash hold"));
            };
            if field(fields, "account_id")?.as_str() != Some(&account) || integer(field(fields, "amount")?)? != amount {
                return Err(invalid("historical cash hold differs from decision"));
            }
        }
        if !holds.is_empty() {
            return Err(invalid("missing historical cash hold"));
        }
        self.historical_events = book;
        self.open_historical_events();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::WorldBootstrap;
    use super::*;
    use crate::administrative::AdministrativeOpening;
    use serde_json::json;
    use std::sync::Arc;

    // Use the corresponding rows from regional-2026-11-14 in source-only checkouts.
    fn bootstrap() -> WorldBootstrap {
        let mut bootstrap = WorldBootstrap::load().unwrap();
        if bootstrap.administrative_opening.initial.is_empty() {
            let rows = [
                (2095, "modern_admin1_fallback:BRA-576:bolivia_1900", "state:bolivia_1900"),
                (2442, "modern_admin1_fallback:CHN-1155:qing_empire", "state:qing_empire"),
                (2648, "modern_admin1_fallback:COL-1283:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6711, "modern_admin1_fallback:PAN-1332:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6713, "modern_admin1_fallback:PAN-1336:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6715, "modern_admin1_fallback:PAN-1337:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6716, "modern_admin1_fallback:PAN-1338:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6718, "modern_admin1_fallback:PAN-1339:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6720, "modern_admin1_fallback:PAN-1340:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6722, "modern_admin1_fallback:PAN-1341:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6724, "modern_admin1_fallback:PAN-1418:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6726, "modern_admin1_fallback:PAN-1419:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6729, "modern_admin1_fallback:PAN-1958:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6731, "modern_admin1_fallback:PAN-3454:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
                (6733, "modern_admin1_fallback:PAN-3455:republic_of_colombia_1900", "state:republic_of_colombia_1900"),
            ];
            let mut map = AdministrativeOpening::decode(&serde_json::to_vec(&json!({
                "admin": rows.map(|(id, key, _)| json!({"admin_id":id, "id":key})),
                "admin_state": rows.map(|(id, key, legal)| json!({"admin_id":id, "region_id":key, "state":{"legal_polity_id":legal}}))
            })).unwrap()).unwrap();
            let governments = &bootstrap.organization_directory.governments;
            map.bind_opening_governments(|id| governments.for_polity(id), |id| governments.contains(id)).unwrap();
            bootstrap.administrative_opening = Arc::new(map);
        }
        bootstrap
    }

    fn pending(world: &InitialWorld, event: &str) -> Option<i64> {
        world.pending_historical_events().find(|(r, _)| r.event == event).map(|(r, _)| r.opened)
    }

    fn reload(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
        bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap()
    }

    #[test]
    fn historical_events_six_continents_and_territorial_choice() {
        let bootstrap = bootstrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        assert_eq!(pending(&world, "us_census_preparation"), Some(0));
        assert_eq!(pending(&world, "tokyo_exhibition_catalogue"), Some(0));
        // Position only the test clock. Sample the formal event evaluator at each window.
        for id in ["australian_federation", "british_census", "beijing_protocol", "vereeniging_peace", "acre_handover"]
        {
            let start = world.historical_event_definition(id).unwrap().first_day * MINUTES_PER_DAY;
            world.clock.advance_minutes(start - 1 - world.clock.snapshot().total_minutes).unwrap();
            world.open_historical_events();
            assert_eq!(pending(&world, id), None);
            world.clock.advance_minutes(1).unwrap();
            world.open_historical_events();
            assert_eq!(pending(&world, id), Some(start), "{id}");
        }
        let acre = AdminId::from_pixel(2095).unwrap();
        let opened = pending(&world, "acre_handover").unwrap();
        world.choose_historical_event("acre_handover", opened, "implement").unwrap();
        let state = world.administration().get(acre).unwrap();
        assert_eq!(state.legal_polity_id.as_deref(), Some("state:bolivia_1900"));
        assert_eq!(state.controlling_government_org_id.as_deref(), Some("organization:gov_brazil_1900"));
        assert_eq!(world.territorial_events().last().unwrap().changes[0].admin_id, acre);
        assert!(world.choose_historical_event("acre_handover", opened, "defer").is_err());
    }

    #[test]
    fn historical_events_purchase_pending_and_once_only_survive_native_save() {
        let bootstrap = bootstrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let event = "tokyo_exhibition_catalogue";
        let mut legacy = world.snapshot();
        legacy.as_object_mut().unwrap().remove("historical_events");
        world = bootstrap.restore_native(serde_json::from_value(legacy).unwrap()).unwrap();
        assert_eq!(pending(&world, event), Some(0));
        assert!(world.choose_historical_event(event, 0, "unlisted").is_err());
        let firm = "firm:opening_tokyo_merchant";
        let buyer = world.ledger.default_account(firm).unwrap().account_id.to_owned();
        let payer = world.balance().unwrap().account_id.to_owned();
        // A customer's service payment finances the merchant's catalogue.
        world.ledger.transfer("test:printing_fee", &payer, &buyer, 800, 0, "service_fee", "test:catalogue").unwrap();
        let unit = "empire_of_japan";
        let stock = world.macro_economy.markets()[unit].commodities["paper"].inventory;
        let cash = world.ledger.default_account(firm).unwrap().cash;
        world = reload(&bootstrap, &world);
        world.choose_historical_event(event, 0, "print").unwrap();
        let row = world.historical_event_log().iter().find(|r| r.event == event).unwrap();
        let Some(Outcome::Chosen { centimes, .. }) = row.outcome else { panic!("missing decision") };
        assert!(centimes > 0);
        assert_eq!(world.ledger.default_account(firm).unwrap().cash, cash - centimes);
        let Effect::Procurement { quantity_milli, .. } =
            world.historical_event_definition(event).unwrap().option("print").unwrap().effect
        else {
            panic!("expected procurement")
        };
        assert!(
            (stock
                - world.macro_economy.markets()[unit].commodities["paper"].inventory
                - quantity_milli as f64 / 1000.0)
                .abs()
                < 1e-6
        );
        let slot = std::env::temp_dir().join(format!("wwo-historical-events-{}.json", std::process::id()));
        crate::formal_save::write_native_slot(&slot, &world).unwrap();
        let restored = crate::formal_save::read_native_slot(&slot, &bootstrap);
        std::fs::remove_file(slot).unwrap();
        let mut world = restored.unwrap();
        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        assert!(world.choose_historical_event(event, 0, "print").is_err());
        assert_eq!(world.historical_event_log().iter().filter(|row| row.event == event).count(), 1);
        assert_eq!(world.ledger.default_account(firm).unwrap().cash, cash - centimes);
        let mut orphan = world.snapshot();
        orphan["historical_events"].as_array_mut().unwrap().retain(|row| row["event"] != event);
        assert!(bootstrap.restore_native(serde_json::from_value(orphan).unwrap()).is_err());
    }

    #[test]
    fn historical_events_default_secession_and_stale_control() {
        let bootstrap = bootstrap();
        let event = "panama_separation";
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let def = world.historical_event_definition(event).unwrap();
        let opens = def.first_day * MINUTES_PER_DAY;
        world.clock.advance_minutes(opens).unwrap();
        world.open_historical_events();
        assert_eq!(pending(&world, event), Some(opens));
        world.clock.advance_minutes(def.closes() - opens).unwrap();
        world.settle_historical_events().unwrap();
        let order = world.territorial_events().last().unwrap();
        assert_eq!(order.changes.len(), 12);
        assert_eq!(order.minute, def.closes());
        assert_eq!(
            world.political_organization("organization:gov_panama_republic_1903").unwrap().predecessor.as_deref(),
            Some("organization:gov_republic_of_colombia_1900")
        );
        assert!(world.choose_historical_event(event, opens, "defer").is_err());

        let mut world = bootstrap.create("british_isles_1900").unwrap();
        world.clock.advance_minutes(opens).unwrap();
        world.open_historical_events();
        let admin = AdminId::from_pixel(6720).unwrap();
        world
            .apply_territorial_order(TerritorialOrder {
                id: "intervening-transfer".into(),
                change: TerritorialChange::Transfer {
                    regions: [admin].into(),
                    from: "organization:gov_republic_of_colombia_1900".into(),
                    to: "organization:gov_united_states_1900".into(),
                },
                occupation: Occupation::Occupied,
            })
            .unwrap();
        assert!(world.choose_historical_event(event, opens, "implement").is_err());
        world.clock.advance_minutes(def.closes() - opens).unwrap();
        world.settle_historical_events().unwrap();
        assert!(matches!(
            world.historical_event_log().iter().find(|r| r.event == event).unwrap().outcome,
            Some(Outcome::Lapsed { reason: Some(_), .. })
        ));
        assert_eq!(world.territorial_events().len(), 1);
    }

    #[test]
    fn historical_events_market_release_and_cooldown_use_decision_minute() {
        let bootstrap = bootstrap();
        let mut world = bootstrap.create("british_isles_1900").unwrap();
        let event = "us_census_preparation";
        let market = world.macro_economy.markets()["united_states_1900"].id.clone();
        world.advance_migrated_domains(7, &BTreeMap::new()).unwrap();
        // Seed a real receipt account. A reserve cannot borrow from the gold reserve.
        world.ledger.ensure_market_seller(&market).unwrap();
        let account = world.ledger.default_account(&market).unwrap().account_id.to_owned();
        let payer = world.balance().unwrap().account_id.to_owned();
        if world.ledger.market_cash(&market) < 60 {
            assert!(world.choose_historical_event(event, 0, "reserve").is_err());
            assert_eq!(pending(&world, event), Some(0));
            world.ledger.transfer("test:market_fee", &payer, &account, 60, 7, "service_fee", "test:fee").unwrap();
        }
        let available = world.ledger.market_cash(&market);
        world.choose_historical_event(event, 0, "reserve").unwrap();
        assert_eq!(world.ledger.market_cash(&market), available - 60);
        let mut world = reload(&bootstrap, &world);
        world.advance_migrated_domains(3 * MINUTES_PER_DAY - 1, &BTreeMap::new()).unwrap();
        let before_release = world.ledger.market_cash(&market);
        assert_eq!(world.next_historical_boundary(), Some(3 * MINUTES_PER_DAY + 7));
        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        assert_eq!(world.ledger.market_cash(&market), before_release + 60);
        let mut world = reload(&bootstrap, &world);
        assert_eq!(world.next_historical_boundary(), Some(30 * MINUTES_PER_DAY + 7));
        world.clock.advance_minutes(27 * MINUTES_PER_DAY - 1).unwrap();
        world.open_historical_events();
        assert_eq!(pending(&world, event), None);
        // The preceding direct clock jump deliberately did not advance other domains.
        // Sample the event scheduler only; full-domain stepping would revisit stale boundaries.
        world.clock.advance_minutes(1).unwrap();
        world.settle_historical_events().unwrap();
        assert_eq!(pending(&world, event), Some(30 * MINUTES_PER_DAY + 7));
        world.clock.advance_minutes(4).unwrap();
        world.settle_historical_events().unwrap();
        assert_eq!(pending(&world, event), Some(30 * MINUTES_PER_DAY + 7));
        assert!(world.choose_historical_event(event, 0, "review").is_err());
    }
}

#[cfg(test)]
#[path = "formal_event_chain_tests.rs"]
mod chain_tests;
