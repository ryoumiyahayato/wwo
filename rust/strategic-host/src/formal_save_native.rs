//! Native slot payload and restoration of cross-domain references.
use super::*;
use crate::{
    diagnostics::{Diagnostic, DiagnosticReport},
    formal_clock::ClockSnapshot,
    formal_macro::Shipment,
    formal_population::PopulationSnapshot,
    formal_save::typed_map,
    formal_service::ServiceSnapshot,
    formal_travel::LegacyTravel,
    formal_wages::Claim,
};

#[derive(Deserialize)]
#[serde(try_from = "Value")]
pub(crate) struct WorldSnapshot(WorldSnapshotData);

impl TryFrom<Value> for WorldSnapshot {
    type Error = io::Error;
    fn try_from(mut value: Value) -> io::Result<Self> {
        if value.get("research_opening_basis").is_some_and(|b|!matches!(b.as_u64(),Some(0|1))) {
            return Err(invalid("invalid research opening discriminator"));
        }
        if value.get("research_opening_basis").is_none() && value.get("technology").and_then(Value::as_object)
            .is_some_and(|owners|owners.values().any(|o|["appropriations","legacy_unreceipted","autonomous_research_paused","retired_project"].iter()
                .any(|key|o.get(*key).is_some()))) {return Err(invalid("legacy opening contains modern research history"));}
        // Check native wire evidence before serde defaults can convert a
        // deleted true flag to false or convert an explicit null into absence.
        let generation = value.get("p114_savings_version");
        if generation.is_some_and(|v| v.as_u64() != Some(3))
            || generation.is_some() && value.get("p114_committed_day").is_none() {
            return Err(invalid("储蓄存档版本与人口检查点不符。"));
        }
        let current = generation.is_some();
        let migration = value.get("migration");
        if let Some(rows) = migration.and_then(|m| m.get("pending")).and_then(Value::as_object) {
            for row in rows.values() {
                let funds = row.get("funds");
                let basis = row.get("original").and_then(|o| o.get("savings_basis"));
                if current && (funds.and_then(|f| f.get("ledger_backed")).and_then(Value::as_bool).is_none()
                    || basis.is_none_or(|v| !v.is_object()))
                    || !current && basis.is_some() {
                    return Err(invalid("迁移储蓄缺少当前标志或原始记账见证，禁止降级。"));
                }
            }
        }
        for field in ["terminals", "extinct_transit"] {
            if migration.and_then(|m| m.get(field)).and_then(Value::as_object)
                .is_some_and(|rows| rows.values().any(|row| {
                    let proof = row.get("savings");
                    if current { proof.is_none_or(Value::is_null) } else { proof.is_some() }
                })) {
                return Err(invalid("迁移终局储蓄证据与存档代际不符。"));
            }
        }
        if !current && (migration.and_then(|m| m.get("landed_savings")).and_then(Value::as_object)
            .is_some_and(|groups| groups.values().filter_map(Value::as_object)
                .any(|rows| rows.values().any(|r| r.get("bookings").is_some())))
            || crate::formal_save::lookup(crate::formal_save::map(&value["ledger"])?, "carried_forward")
                .is_some_and(|carry| carry.get("household_migration_savings").is_some())) {
            return Err(invalid("旧版档案混入新版储蓄履约凭据。"));
        }
        let transport = value.get("transport");
        let journey_version = transport.and_then(|t| t.get("migration_journey_version"));
        if journey_version.and_then(Value::as_u64)==Some(1)
            && transport.and_then(|t|t.get("reservations")).and_then(Value::as_object)
                .is_some_and(|rows|rows.values().any(|r|r.get("migration_rail_book").is_some())) {
            return Err(invalid("旧版发车记录混入新版铁路分账。"));
        }
        if let Some(marker) = value.get("p114_committed_day") {
            if marker.as_i64().is_none_or(|day| day < 0)
                || !matches!(journey_version.and_then(Value::as_u64), Some(1 | 2))
                || transport.and_then(|t| t.get("migration_audit_from")).and_then(Value::as_u64)
                    .is_none_or(|id| id == 0)
                || value.get("migration").and_then(|state| state.get("pending"))
                    .is_none_or(|rows| !rows.is_object())
            {
                return Err(invalid("缺失或无效的人口日结检查点。"));
            }
        } else if journey_version.is_some()
            || transport.is_some_and(|t| t.get("migration_audit_from").is_some()
                || t.get("migration_legacy_paid").is_some())
            || transport.and_then(|t| t.get("reservations")).and_then(Value::as_object)
                .is_some_and(|rows| rows.values().any(|row| row.get("journey").is_some()
                    || row.get("migration_instant_hold").is_some() || row.get("migration_rail_book").is_some()))
            || crate::formal_save::lookup(crate::formal_save::map(&value["ledger"])?, "carried_forward")
                .is_some_and(|carry| carry.get("population_fares").is_some())
        {
            return Err(invalid("旧档含新版原票、发车或归档凭据；不得降级解释。"));
        } else if let Some(migration) = value.get("migration") {
            // Check the original wire shape before serde turns explicit null
            // into None or fills in defaults. Legacy slots cannot downgrade
            // new rows, paid evidence, extinct reservations or unpaid splits.
            fn only(v: &Value, names: &[&str]) -> bool {
                v.as_object().is_some_and(|o| o.keys().all(|k| names.contains(&k.as_str())))
            }
            if !only(migration, &["pending", "landed_savings", "family_links", "community_pressure"])
                || migration.get("pending").and_then(Value::as_object).is_none_or(|rows|
                    rows.values().any(|row|
                        !only(row, &["destination", "members", "cohort", "reservation", "from",
                            "traversed", "funds", "ticket"])
                        || row.get("ticket").filter(|v| !v.is_null()).is_some_and(|t|
                            !only(t, &["booking", "fare", "by_class", "carrier", "segments"]))))
            {
                return Err(invalid("旧档含新版迁移记录或不完整清单，拒绝推测旧账。"));
            }
        }
        crate::org_core::Holdings::restore_ledger_aliases(&mut value)?;
        serde_json::from_value(value).map(Self).map_err(io::Error::other)
    }
}

/// Format marker for authoritative current AdminStateRecord ownership. The
/// sparse counters preserve effective civic cursors, not departed battle rows.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DistrictControlCheckpoint {
    version: u8,
    battle_controls: BTreeMap<AdminId, usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldSnapshotData {
    #[serde(default)]
    regime: Option<regime::RegimeState>,
    #[serde(default)]
    estates: estate::EstateBook,
    #[serde(default)]
    technology: tech::ResearchBook,
    #[serde(default)]
    research_opening_basis: Option<u8>,
    #[serde(default)]
    technology_v2: Option<technology_v2::HostTechnology>,
    #[serde(default = "finance::Finance::legacy_default")]
    finance: finance::Finance,
    #[serde(default)]
    admin_state: Vec<crate::administrative::AdminStateRecord>,
    #[serde(default)]
    district_control_checkpoint: Option<DistrictControlCheckpoint>,
    #[serde(default)]
    organization_members: Option<OrganizationMembers>,
    #[serde(default)]
    diplomacy: Vec<organization_diplomacy::DiplomaticEvent>,
    #[serde(default)]
    diplomacy_checkpoint: Option<organization_diplomacy::Diplomacy>,
    #[serde(default)]
    activity: OrganizationActivity,
    #[serde(default)]
    character_actions: character_actions::CharacterActions,
    #[serde(default)]
    character_engine: formal_character::CharacterEngineState,
    #[serde(default)]
    negotiations: negotiation::NegotiationBook,
    #[serde(default)]
    historical_events: Vec<events::Occurrence>,
    #[serde(default)]
    dynamic_crises: Option<dynamic_crises::CrisisBook>,
    #[serde(default)]
    world_telegraph: telegraph::WorldTelegraph,
    #[serde(default)]
    counters: CounterBook,
    opening: String,
    #[serde(default)]
    opening_appointment: Option<String>,
    #[serde(default)]
    opening_place: Option<String>,
    clock: ClockSnapshot,
    #[serde(default)]
    p114_committed_day: Option<i64>,
    #[serde(default)]
    p114_savings_version: Option<u8>,
    population: NativePopulation,
    markets: Value,
    #[serde(default)]
    trade_catalogue: Option<Vec<String>>,
    #[serde(default)]
    market_quotes: Option<market_quotes::Archive>,
    #[serde(default)]
    local_markets: Option<BTreeMap<String, crate::formal_macro::LocalMarket>>,
    #[serde(default)]
    mineral_version: u8,
    #[serde(default)]
    minerals: Vec<crate::mineral_lifecycle::SavedDeposit>,
    #[serde(default)]
    last_arrivals: Vec<Shipment>,
    #[serde(default)]
    settled_cargo: Vec<Shipment>,
    ledger: Value,
    character: String,
    #[serde(default)]
    runtime_people: BTreeMap<String, RuntimePerson>,
    #[serde(default)]
    holdings: BTreeMap<String, BTreeMap<String, PersonalHolding>>,
    next_living_record: u64,
    #[serde(default)]
    settled_purchase_requests: BTreeMap<String, BTreeSet<String>>,
    work: WorkState,
    wages: BTreeMap<String, Claim>,
    #[serde(default)]
    wage_evidence: BTreeMap<String, Claim>,
    #[serde(default)]
    wage_loss_opening: crate::formal_wages::WageLossOpening,
    #[serde(default)]
    enterprises: Option<Enterprises>,
    #[serde(default)]
    production_methods: Option<BTreeMap<String, crate::tech_pm::FacilitySnapshot>>,
    #[serde(default)]
    livelihood: Livelihood,
    #[serde(default)]
    households: Households,
    #[serde(default)]
    travel: Option<TravelSnapshot>,
    #[serde(default)]
    migration: migration::MigrationState,
    #[serde(default)]
    transport_restrictions: BTreeMap<String, SegmentAvailability>,
    #[serde(default)]
    homes: BTreeMap<String, String>,
    #[serde(default)]
    service: ServiceSnapshot,
    #[serde(default)]
    player_day: PlayerDay,
    #[serde(default)]
    transport: OperationsState,
    #[serde(default)]
    freight: freight::FreightBook,
    // Missing means the exact legacy 6-degree grid, not today's new-world default.
    #[serde(default)]
    military_grid_topology: GridTopology,
    #[serde(default)]
    land_battle: Option<WorldLandBattle>,
    #[serde(default)]
    armies: army::ArmyBook,
    #[serde(default)]
    org_registry: Option<crate::org_core::Organizations>,
    #[serde(default)]
    mineral_labor_spent: BTreeMap<AdminId, f64>,
    #[serde(default)]
    resource_hoards: Option<serde_json::Value>,
    #[serde(default)]
    resource_clues: resource_intel::ResourceClues,
    #[serde(default)]
    navy: Option<navy::NavyBook>,
    #[serde(default)]
    land_battle_history: Vec<WorldLandBattle>,
    #[serde(default)]
    retired_land_battles: super::battle::LandBattleArchive,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TravelSnapshot {
    Current(travel_live::TravelState),
    Legacy(LegacyTravel),
}

enum NativePopulation {
    Versioned(PopulationSnapshot),
    Legacy(BTreeMap<String, u64>),
}

// Deserialize through JSON so integer day keys in the rollup keep JSON's
// map-key conversion, which serde's untagged intermediate would discard.
impl<'de> Deserialize<'de> for NativePopulation {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(d)?;
        if value.get("journal").is_some() {
            serde_json::from_value(value).map(Self::Versioned)
        } else {
            serde_json::from_value(value).map(Self::Legacy)
        }.map_err(serde::de::Error::custom)
    }
}

impl InitialWorld {
    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn legacy_diplomacy_fixture(&self) -> Value {
        let mut saved = self.snapshot();
        let mut checkpoint = saved.as_object_mut().unwrap().remove("diplomacy_checkpoint").unwrap();
        let mut log = checkpoint["log"].take();
        for row in log.as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("sequence");
        }
        saved["diplomacy"] = log;
        saved["finance"].as_object_mut().unwrap().remove("peace_terms");
        saved
    }

    pub(crate) fn snapshot(&self) -> Value {
        let mut snapshot = serde_json::json!({
            "finance": self.finance,
            "technology": self.technology.research,
            "opening": self.opening_source(),
            "opening_place": self.will_opening_place(),
            "organization_members": self.organization_members,
            "activity": self.activity,
            "character_actions": self.character_actions,
            "diplomacy_checkpoint": self.diplomacy,
            "historical_events": self.historical_event_log(),
            "dynamic_crises": self.dynamic_crises,
            "world_telegraph": self.telegraph,
            "counters": self.counters,
            "clock": self.clock.snapshot(),
            "population": self.population.snapshot(),
            "trade_catalogue": self.macro_economy.trade_catalogue(),
            "local_markets": self.macro_economy.local,
            "markets": typed_map(self.macro_economy.persistent_fields(self.clock)),
            "last_arrivals": self.macro_economy.last_arrivals(),
            "settled_cargo": self.macro_economy.settled_cargo(),
            "ledger": self.ledger.snapshot(),
            "character": self.character.save_state().expect("validated character state is serializable"),
            "runtime_people": self.runtime_people,
            "holdings": self.holdings,
            "next_living_record": self.next_living_record,
            "settled_purchase_requests": self.settled_purchase_requests,
            "work": self.work,
            "wages": self.wages.claims(),
            "enterprises": self.enterprises,
            "livelihood": self.livelihood,
            "households": self.households,
            "homes": self.homes,
            "service": self.service.snapshot(),
            "player_day": self.player_day,
            "transport": self.transport.state(),
            "travel": self.travel,
            "migration": self.migration,
            "freight": self.freight,
            "land_battle": self.land_battle,
            "armies": self.armies,
            "navy": self.navy,
            "land_battle_history": self.land_battle_history,
        });
        if !self.wages.evidence().is_empty() { snapshot["wage_evidence"] = serde_json::json!(self.wages.evidence()); }
        if !self.wages.loss_opening().is_empty() { snapshot["wage_loss_opening"] = serde_json::json!(self.wages.loss_opening()); }
        snapshot["technology_v2"] = serde_json::json!(&self.technology_v2);
        // Keep the legacy wire shape unchanged when a pre-EdgeV2 world is resaved.
        if self.military_grid_topology() != GridTopology::Legacy {
            snapshot["military_grid_topology"] = serde_json::json!(self.military_grid_topology());
        }
        if !self.retired_land_battles.is_empty() {
            snapshot["retired_land_battles"] = serde_json::json!(&self.retired_land_battles);
        }
        snapshot["org_registry"] = serde_json::json!(&self.org_registry);
        // Even internal/raw snapshot observers cannot turn a quarantined live
        // instance into an accepted slot: TryFrom rejects negative checkpoints.
        snapshot["p114_savings_version"] = Value::from(3);
        snapshot["p114_committed_day"] = Value::from(if self.pending_day_start.is_some() { -1 }
            else { self.p114_committed_day });
        snapshot["mineral_version"] = serde_json::json!(1);
        snapshot["minerals"] = serde_json::json!(self.minerals().snapshot());
        if !self.intraday.mineral_labor_spent.is_empty() {
            snapshot["mineral_labor_spent"] = serde_json::json!(&self.intraday.mineral_labor_spent);
        }
        if !self.resource_hoards.is_empty() {
            snapshot["resource_hoards"] = serde_json::json!(&self.resource_hoards);
        }
        if !self.resource_clues.is_empty() {
            snapshot["resource_clues"] = serde_json::json!(&self.resource_clues);
        }
        snapshot["production_methods"] = serde_json::json!(self.enterprises.lines);
        if !self.market_quotes.is_empty() {
            snapshot["market_quotes"] = serde_json::json!(&self.market_quotes);
        }
        snapshot["regime"] = serde_json::json!(&self.regime);
        if !self.estates.is_empty() {
            snapshot["estates"] = serde_json::json!(&self.estates);
        }
        if !self.negotiations.is_empty() {
            snapshot["negotiations"] = serde_json::json!(&self.negotiations);
        }
        if !self.character_engine.is_empty() {
            snapshot["character_engine"] = serde_json::json!(&self.character_engine);
        }
        if let Some(id)=&self.opening_appointment { snapshot["opening_appointment"] = Value::String(id.clone()); }
        snapshot["district_control_checkpoint"] = serde_json::json!({
            "version": 1,
            "battle_controls": self.administrative_state.battle_control_by_district(),
        });
        if !self.administrative_state.is_empty() {
            snapshot["admin_state"] = serde_json::json!(self.administrative_opening.records(&self.administrative_state));
        }
        snapshot["research_opening_basis"]=Value::from(u8::from(self.technology.dated_enterprise_opening));
        snapshot
    }
}

impl WorldBootstrap {
    #[cfg(test)]
    pub(crate) fn restore_native(&self, saved: WorldSnapshot) -> io::Result<InitialWorld> {
        self.restore_native_with_access(saved, None)
    }

    #[cfg(test)]
    pub(crate) fn restore_native_with_access(&self, saved: WorldSnapshot, written_access: Option<bool>) -> io::Result<InitialWorld> {
        self.restore_using_opening(saved, written_access, None, EconomicOpening::BatchX)
    }

    #[cfg(test)]
    pub(crate) fn native_opening_for_slot(&self, source: &str, place: Option<&str>,
        version: Option<u32>, office: bool, layout: MarketLayout,
        economic_opening: EconomicOpening) -> io::Result<InitialWorld> {
        self.native_opening_for_slot_with_topology(source, place, version, office, layout,
            economic_opening, GridTopology::Legacy)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn native_opening_for_slot_with_topology(&self, source: &str, place: Option<&str>,
        version: Option<u32>, office: bool, layout: MarketLayout,
        economic_opening: EconomicOpening, topology: GridTopology) -> io::Result<InitialWorld> {
        self.opening_with_economic_revision(source, place, None, None, version, office,
            None, layout, 0, economic_opening, topology)
    }

    pub(crate) fn restore_using_opening(&self, saved: WorldSnapshot, written_access: Option<bool>,
        base: Option<(MarketLayout, GridTopology, Arc<Value>)>, economic_opening: EconomicOpening) -> io::Result<InitialWorld> {
        let WorldSnapshot(saved) = saved;
        let topology = saved.military_grid_topology;
        if base.as_ref().is_some_and(|(_, expected, _)| *expected != topology) {
            return Err(invalid("military grid topology differs from the native opening"));
        }
        if economic_opening.industry_supply() && saved.local_markets.is_none() {
            return Err(invalid("missing industrial supply markets"));
        }
        // Reconstruct firms and their subscription centers with the saved layout.
        // restore_local still validates the complete key set, units and stocks.
        let layout = MarketLayout::from_centers(|id| saved.local_markets.as_ref().is_some_and(|m| m.contains_key(id)));
        if base.as_ref().is_some_and(|(expected, _, _)| *expected != layout) {
            return Err(invalid("market layout differs from the native opening"));
        }
        let version = match &saved.population {
            NativePopulation::Versioned(snapshot) => snapshot.opening_version,
            NativePopulation::Legacy(_) => None,
        };
        let catalog_migration = crate::formal_macro::CatalogMigration::for_snapshot(&saved.markets)?;
        if catalog_migration == crate::formal_macro::CatalogMigration::Expand50To61
            && version.is_some_and(|version| version > 44)
        {
            return Err(invalid("legacy market catalogue conflicts with the population opening version"));
        }
        let mut ledger = Ledger::restore(&saved.ledger, true)?;
        let mut world = self.opening_with_economic_revision(&saved.opening, saved.opening_place.as_deref(),
            None, None, version, saved.opening_appointment.is_some(), Some(&ledger), layout, 0, economic_opening, topology)?;
        world.native_opening = match base {
            Some((_, _, value)) => value,
            None => self.native_opening_for_slot_with_topology(&saved.opening, saved.opening_place.as_deref(), version,
                saved.opening_appointment.is_some(), layout, economic_opening, topology)?.native_opening,
        };
        if world.opening_appointment != saved.opening_appointment { return Err(invalid("unknown opening appointment")); }
        if let Some(members) = &saved.organization_members {
            world.restore_organization_jobs(members)?;
        }
        let clock = GameClock::restore(saved.clock)?;
        let day = u32::try_from(clock.current_day()).map_err(|_| invalid("unsupported formal date"))?;
        if saved.character.is_empty() || saved.next_living_record == 0 || saved.next_living_record > MAX_AMOUNT as u64
        { return Err(invalid("invalid formal save state")); }
        for (id, row) in &saved.runtime_people {
            if row.origin.id != *id || !id.strip_prefix("person:").is_some_and(local_id)
                || row.name.trim().is_empty() || row.name.len() > 240
                || row.origin.claim_id != format!("formal_population_claim:{id}")
                || !row.origin.polity_id.is_empty()
                || world.residence_unit_at(&row.origin.place_id) != Some(row.origin.opening_source_id.as_str())
                || !world.can_reside_at(&row.origin.place_id)
                || row.born_day.is_some_and(|birth| birth > day)
                || world.identities.insert(id.clone(), row.identity()?).is_some()
            {
                return Err(invalid("invalid runtime person seed"));
            }
        }
        world.runtime_people = saved.runtime_people;
        world.bind_historical_officer()?;
        let deaths = formal_character::restore_native_identities(&world.player, &mut world.identities, day, &saved.character)
            .map_err(io::Error::other)?;
        let dead = deaths.iter().map(|notice| notice.person_id.as_str()).collect::<BTreeSet<_>>();
        if dead.iter().any(|id| saved.work.has_contract(id))
        { return Err(invalid("formal population or employment disagrees with mortality")); }
        // Use exactly the same endowment census as opening_with_controller.
        // For versions before the frozen calibration, retain the reconstructed
        // opening totals before applying the saved day's demographic changes.
        let legacy_market_seed = (version.unwrap_or_default() < 5).then(|| world.population.totals().clone());
        world.population = match saved.population {
            NativePopulation::Versioned(snapshot) => world.population.restore_native(snapshot, saved.clock.total_minutes)?,
            NativePopulation::Legacy(totals) => world.population.migrate_native(totals, dead.iter().copied())?,
        };
        world.population.check_identities(world.identities.keys().map(|id| (id.as_str(), !dead.contains(id.as_str()))))?;
        world.population.check_runtime_origins(world.runtime_people.iter().map(|(id, row)| {
            (id.as_str(), row.origin.opening_source_id.as_str(), row.origin.birth_year, row.born_day)
        }))?;
        if deaths.iter().any(|notice| world.population.death_minute(&notice.person_id)
            .is_some_and(|minute| minute / MINUTES_PER_DAY != i64::from(notice.death.day)))
        {
            return Err(invalid("population and character death dates differ"));
        }
        let market_seed = legacy_market_seed.as_ref().unwrap_or(&self.market_opening_population);
        world.macro_economy = MacroEconomy::restore(Arc::clone(self.markets_for_economic_revision(economic_opening)),
            market_seed, &saved.markets, clock)?;
        match saved.mineral_version {
            0 if saved.minerals.is_empty() => {} // Legacy saves predate mineral accounting.
            1 => world.macro_economy.minerals = crate::mineral_lifecycle::MineralBook::restore_formal(
                saved.minerals, clock.current_day())?,
            _ => return Err(invalid("unsupported mineral snapshot")),
        }
        world.macro_economy.restore_arrivals(saved.last_arrivals, saved.settled_cargo, clock.snapshot().total_minutes)?;
        ledger.ensure_transport_account()?;
        catalog_migration.open_accounts(&self.enterprise_opening, &mut ledger)?;
        if saved.enterprises.as_ref().is_none_or(|enterprises| enterprises.industry_batches.is_none()) {
            self.enterprise_opening.open_industry_accounts(&mut ledger)?;
        } else {
            // Earlier native slots already have processors, but predate extraction firms.
            for plant in self.enterprise_opening.industry.values().filter(|p| p.inputs.is_empty()) {
                if ledger.default_account(&plant.firm()).is_none() {
                    ledger.open_firm(&plant.firm(), &plant.account(), 0)?;
                }
            }
        }
        self.work.ensure_market_accounts(&mut ledger)?;
        if saved.organization_members.is_none() { self.work.ensure_regional_accounts(&mut ledger)?; }
        if ledger.last_minute() > saved.clock.total_minutes || world.identities.keys().any(|id| ledger.default_account(id).is_none()) {
            return Err(invalid("ledger and world timelines differ or personal accounts are missing"));
        }
        world.estates = saved.estates;
        let mut lot_ids = BTreeSet::new();
        for (person, holdings) in &saved.holdings {
            if !world.identities.contains_key(person) || holdings.iter().any(|(good, holding)| {
                !world.macro_economy.purchasable(good) || !holding.validate(|record| {
                    record.strip_prefix("personal_life:").and_then(|id| id.parse::<u64>().ok())
                        .is_some_and(|id| id > 0 && id < saved.next_living_record && lot_ids.insert(id))
                        && ledger.payment_party(&format!("purchase:{record}"), true).is_some_and(|p|
                            ledger.has_purchase(p, record) && world.estates.stock_custodian(p) == person)
                })
            }) { return Err(invalid("invalid personal holdings or purchase lots")); }
        }
        if saved.settled_purchase_requests.iter().any(|(person, rows)| {
            !world.identities.contains_key(person) || rows.iter().any(|row| row.is_empty() || row.len() > 128)
        }) { return Err(invalid("invalid formal purchase requests")); }
        world.clock = clock;
        world.character = formal_character::opening_profile(&world.player, &world.identities, day, &saved.character)
            .map_err(io::Error::other)?;
        if let Some(development) = &world.character.development {
            Arc::make_mut(&mut world.player_origin).birth_year = development.birth_year();
        }
        let migrate_regime = saved.regime.is_none();
        if let Some(regime) = saved.regime {
            world.regime = regime;
            let original = world.player.clone();
            world.restore_will_controller()?;
            if world.player != original {
                world.character.refresh_player(&world.player).map_err(io::Error::other)?;
            }
        }
        // Keep the input slot's header migration evidence before other domain
        // migrations register residents and replace the typed character state.
        let legacy_written_access = world.character.legacy_written_access();
        world.wages = WageClaims::restore_shifts(saved.wages, saved.wage_evidence, saved.wage_loss_opening, &world.work_opening, &ledger, clock, |actor| world.identities.contains_key(actor), &saved.armies.units)?;
        world.resource_hoards = crate::resource_layers::hoards_treasures::HoardBook::restore(
            saved.resource_hoards, &ledger, clock.snapshot().total_minutes,
        )?;
        world.ledger = ledger;
        world.holdings = saved.holdings;
        world.next_living_record = saved.next_living_record;
        world.settled_purchase_requests = saved.settled_purchase_requests;
        world.work = saved.work;
        world.player_day = saved.player_day;
        world.enterprises = saved.enterprises.unwrap_or_else(|| Enterprises::initialize(&self.enterprise_opening, i64::from(day)));
        world.enterprises.industry_batches.get_or_insert_with(Default::default);
        world.character_actions = saved.character_actions;
        if !saved.character_engine.career.valid_at(day, |person| world.identities.contains_key(person)) {
            return Err(invalid("invalid personal career snapshot"));
        }
        world.character_engine = saved.character_engine;
        if world.economic_opening.salin_opening()
            && saved.production_methods.is_none() {
            return Err(invalid("missing historical production methods"));
        }
        world.restore_production_methods(saved.production_methods)?;
        let still_credit = world.economic_opening.industry_still_credit();
        for firm in ["firm:salin_solvay", "firm:new_russia_yuzovka"].into_iter()
            .chain(still_credit.then_some("firm:standard_oil_nj")) {
            if let Some(line) = world.enterprises.lines.get_mut(firm) {
                line.project_salin_transfer(&saved.finance.private_credit, still_credit);
            }
        }
        world.restore_character_enterprises(&saved.finance.private_credit)?;
        world.livelihood = saved.livelihood;
        world.households = saved.households;
        let minute = clock.snapshot().total_minutes;
        world.organization_members = match saved.organization_members {
            Some(members) => members,
            None => world.legacy_organization_members()?,
        };
        saved.retired_land_battles.validate(clock)?;
        let battle_changes = || saved.land_battle_history.iter()
            .chain(saved.land_battle.iter()).filter_map(WorldLandBattle::control_change);
        let checkpointed_control = saved.district_control_checkpoint.is_some();
        if let Some(checkpoint) = saved.district_control_checkpoint {
            if checkpoint.version != 1 {
                return Err(invalid("unknown district control checkpoint version"));
            }
            saved.retired_land_battles.validate_report_window(&saved.land_battle_history)?;
            let deployed = saved.land_battle.as_ref().map_or(0, |b| b.id);
            let former_controls = checkpoint.battle_controls.values()
                .try_fold(0u64, |sum, &count| sum.checked_add(u64::try_from(count).ok()?));
            let mut recent = BTreeMap::<AdminId, usize>::new();
            for change in battle_changes() { *recent.entry(change.admin_id).or_default() += 1; }
            if former_controls.is_none_or(|total| total > deployed) || recent.iter().any(|(id, &n)|
                checkpoint.battle_controls.get(id).is_none_or(|&total| n > total))
            {
                return Err(invalid("district control checkpoint disagrees with retained battle reports"));
            }
            world.restore_territory_checkpoint(saved.admin_state, checkpoint.battle_controls)?;
        } else {
            world.restore_territory(saved.admin_state, battle_changes())?;
        }
        world.validate_estates()?;
        world.restore_constructed_enterprises(&saved.finance.private_credit)?;
        if world.enterprises.industry_materials_milli.is_none() {
            let stocks = world.industrial_plants().filter(|(_, n)| *n > 0)
                .map(|(plant, n)| (plant.firm(), plant.legacy_materials(n)))
                .filter(|(_, stock)| !stock.is_empty()).collect();
            world.enterprises.industry_materials_milli = Some(stocks);
        }
        world.restore_registered_collectives()?;
        world.armies = saved.armies;
        let legacy_organizations = world.armies.legacy_organizations.take();
        world.org_registry = match (saved.org_registry, legacy_organizations) {
            (Some(_), Some(_)) => return Err(invalid("duplicate formal organization registries")),
            (Some(rows), None) | (None, Some(rows)) => rows,
            (None, None) => Default::default(),
        };
        world.org_registry.restore_holdings(&world.ledger)?;
        world.org_registry.validate_registered_rows()?;
        world.restore_civil_org_registry()?;
        let legacy_affiliations = world.org_registry.affiliation_day.is_none();
        world.seed_affiliations()?;
        if saved.mineral_labor_spent.iter().any(|(&district, &hours)|
            world.administration().get(district).is_none() || !hours.is_finite() ||
            hours <= 0. || hours.fract() != 0. || hours > super::MAX_AMOUNT as f64) {
            return Err(invalid("invalid booked mineral labor"));
        }
        world.intraday.mineral_labor_spent = saved.mineral_labor_spent;
        let no_v2=saved.technology_v2.is_none();
        if let Some(technology_v2) = saved.technology_v2 {
            technology_v2.validate_clock(clock, &world.sources)?;
            world.technology_v2 = technology_v2;
            world.validate_exchange_workshops()?;
        }
        match saved.research_opening_basis {
            Some(1)=>{},
            None|Some(0)=>{world.technology.dated_enterprise_opening=false;world.seed_enterprise_technology();},
            Some(_)=>return Err(invalid("unknown research opening generation")),
        }
        let mut book=saved.technology;
        if saved.research_opening_basis.is_none(){tech::mark_original_research_history(&mut book);}
        world.restore_research(book)?;
        world.transport = if checkpointed_control {
            // Booked profile, window and paid cargo/ledger checks are independent
            // of which old fight happened to remain in the report window.
            Operations::restore(&world.sources, minute, saved.transport)?
        } else {
            let booked_technology = world.booked_transport_technology(battle_changes());
            Operations::restore_with_freight_technology(&world.sources, minute, saved.transport, booked_technology)?
        };
        world.refresh_transport_technology();
        for (route, availability) in saved.transport_restrictions {
            world.transport.apply_access(&route, availability)?;
        }
        match saved.travel {
            Some(TravelSnapshot::Current(travel)) => world.travel = travel,
            Some(TravelSnapshot::Legacy(travel)) => world.import_legacy_travel(travel)?,
            None => (),
        }
        world.freight = saved.freight;
        world.migration = saved.migration;
        let strict_migration = saved.p114_committed_day.is_some();
        if saved.p114_savings_version.is_none() { world.admit_pre_v3_savings(saved.local_markets.as_ref())?; }
        world.preflight_p114_migrations(strict_migration)?;
        world.bind_p114_transport_legacy(strict_migration)?;
        world.homes = saved.homes;
        // A steam call is booked at a particular local pier. Macro restore
        // contains only national markets. Rebuild the actual catchment keys
        // before matching either public or private bills to those piers.
        // The saved quantities and employee balances replace the seeds below.
        world.administrative_market_book = None;
        world.refresh_administrative_markets();
        world.validate_baku_binding()?;
        // Travel must see the validated reservation index. Equipment stock
        // and investment references need the saved books restored below.
        world.restore_freight_routes()?;
        world.macro_economy.validate_transport(&world.transport, &world.ledger)?;
        world.macro_economy.validate_arrival_duties(&world.ledger)?;
        for row in world.macro_economy.shipment_rows().chain(world.macro_economy.last_arrivals())
            .chain(world.macro_economy.settled_cargo()) {
            if row.carriage.as_ref().and_then(|c| c.import_duties.as_ref()).is_some_and(|dues|
                dues.iter().any(|(government, _)| !world.recognized_fiscal_owner(government)))
            {
                return Err(invalid("unknown government in import duty terms"));
            }
            if let crate::formal_macro::SettlementMode::Relief(terms) = row.settlement() {
                if !world.recognized_fiscal_owner(&terms.owner)
                    || terms.duties.iter().any(|(owner, _)| !world.recognized_fiscal_owner(owner)) {
                    return Err(invalid("unknown government in relief contract"));
                }
            }
            if let crate::formal_macro::SettlementMode::InternalReference(terms) = row.settlement() {
                for party in [&terms.seller, &terms.buyer] {
                    if world.market_firm(party.organization())? != *party {
                        return Err(invalid("invalid internal trade party"));
                    }
                }
            }
        }
        if let Some(mut navy) = saved.navy {
            navy.trim_encounters();
            world.navy = navy;
        }
        world.service = ServiceRoster::restore(saved.service, &world.population, |target|
            world.armies.contains_target(target) || known_service_target(target))?;
        // All six independent domains are inspected on the private candidate.
        // No candidate is returned to the session until this report and the
        // subsequent dependent restore steps have succeeded.
        let mut report = DiagnosticReport::new("save.restore.integrity");
        report.extend(world.enterprises.diagnostics(&world.enterprise_opening, i64::from(day), &saved.finance.private_credit, &saved.finance.auctions));
        report.extend(world.livelihood_diagnostics(day, world.activities.meal_milli_for_recovery));
        report.extend(world.households.diagnostics(minute,
            |person| world.population.unit_for_person(person).is_some(), |place| world.can_reside_at(place)));
        report.extend(world.work.diagnostics(&world.work_opening, clock, |person| {
            if world.service.named_target(person).is_some() { return None; }
            world.current_place(person)
        }, |person| world.population.unit_for_person(person).is_some()));
        for (person, home) in &world.homes {
            let error = |field, cause| Diagnostic::error("SAVE_HOME_INVALID", "formal_residence", "save.restore.integrity",
                "人物住所与人口归属无法恢复", cause).with_record(person).with_field(field);
            if !world.can_reside_at(home) {
                report.push(error("homes.place", "住所不是可居住的正式地点").with_dependency(home));
            }
            match world.population.unit_for_person(person) {
                None => report.push(error("homes.person", "住所人物不在存活人口登记中").with_dependency(person)),
                Some(unit) if world.residence_unit_at(home) != Some(unit) => {
                    report.push(error("homes.population_unit", "住所与人物人口归属不一致").with_dependency(home)
                        .with_expected(unit).with_actual(world.residence_unit_at(home).unwrap_or("未登记")));
                }
                Some(_) => (),
            }
        }
        for person in world.named_people() {
            let home = world.person_home(person);
            let actual = home.and_then(|home| world.residence_unit_at(home));
            let expected = world.population.unit_for_person(person);
            if actual != expected {
                report.push(Diagnostic::error("SAVE_RESIDENCE_INVALID", "formal_population", "save.restore.integrity",
                    "具名人口住所无法归入已登记的人口单位", "人物正式住所与人口登记不一致")
                    .with_record(person).with_field("person_home.population_unit").with_dependency(home.unwrap_or(person))
                    .with_expected(expected.unwrap_or("未登记")).with_actual(actual.unwrap_or("未登记")));
            }
        }
        report.extend(saved.world_telegraph.diagnostics(&world));
        report.extend(world.historical_event_reference_diagnostics());
        report.extend(world.opening_technology_diagnostics());
        report.extend(world.opening_market_reference_diagnostics());
        if report.has_errors() { return Err(report.into_io()); }
        world.retired_land_battles = saved.retired_land_battles;
        world.restore_land_battles(saved.land_battle, saved.land_battle_history)?;
        // Reject mismatched persisted topology; never move an old unit,
        // rewrite a pending destination, or reinterpret a tactical metre frame.
        world.validate_military_grid_topology()?;
        let invalid_booking = world.player_day.booking.is_some_and(|booking| {
            !world.player_alive() || world.work.booking(&world.player).is_some()
                || world.service.named_target(&world.player).is_some() || world.passenger_in_transit()
                || !(clock.current_day() * MINUTES_PER_DAY..=minute).contains(&booking.minute)
                || !world.activity_available(booking.kind, booking.minute)
        });
        if world.character.development.as_ref().is_some_and(|_| {
            world.opening_language().is_some_and(|language| self.opening_language(&saved.opening) != Some(language))
        })
            || !(0..=1000).contains(&world.player_day.food_milli)
            || invalid_booking
            || world.player_day.written_job_notice && (world.opening_language().is_none() || world.player_written_job().is_none())
            || world.player_day.last_read_notice.is_some_and(|notice| {
                !(MINUTES_PER_DAY..=minute).contains(&notice) || notice % MINUTES_PER_DAY != 0
            })
            || world.lesson_language().is_none() && (world.player_day.booking.is_some_and(|booking| {
                matches!(booking.kind, PersonalActivity::Lesson | PersonalActivity::ReadNotice)
            }) || world.player_day.last_read_notice.is_some())
        { return Err(invalid("invalid saved personal activity")); }
        world.activity = saved.activity;
        world.counters = saved.counters;
        if migrate_regime { world.initialize_governance()?; }
        world.validate_governance()?;
        world.reconcile_government_vacancies();
        world.validate_regime_conflicts()?;
        world.validate_organization_members()?;
        let compact_diplomacy = saved.diplomacy_checkpoint.is_some();
        let legacy_sources = saved.world_telegraph.legacy_armistice_sources();
        if let Some(checkpoint) = saved.diplomacy_checkpoint {
            if !saved.diplomacy.is_empty() || !legacy_sources.is_empty() {
                return Err(invalid("conflicting legacy and compact diplomatic states"));
            }
            world.restore_diplomacy_checkpoint(checkpoint)?;
        } else {
            world.restore_diplomacy(saved.diplomacy, legacy_sources)?;
        }
        world.restore_landing_reservations()?;
        world.validate_navy()?;
        // Local markets must be restored before finance. The loaded book
        // validates the counter for any pending detention refund meanwhile.
        world.rebuild_naval_access()?;
        world.macro_economy.settle_held_transport(
            &world.transport, saved.finance.restoring_trade_ledger(&mut world.ledger)?, minute,
        )?;
        world.restore_army_supply()?;
        world.migrate_legacy_army_organizations()?;
        world.migrate_military_payroll()?;
        world.validate_military_finance()?;
        world.validate_armies()?;
        world.validate_military_freight()?;
        // Procurement and weekly credit refer to the same catchments.
        // Install the saved balances before validating the finance book.
        world.validate_organization_procurements(saved.local_markets.is_some())?;
        if saved.market_quotes.is_some() && saved.trade_catalogue.is_none() {
            return Err(invalid("market quote catalogue missing"));
        }
        if saved.trade_catalogue.is_some_and(|ids| ids != world.macro_economy.trade_catalogue()) {
            return Err(invalid("trade catalogue order differs from the opening"));
        }
        if let Some(local) = saved.local_markets {
            world.validate_avenue_book(&local)?;
            // The neutral opening was priced before the first sale. Never
            // recreate this lot from an arrived shipment or a depleted shelf.
            const SHANGHAI: &str = "market:center:place:shanghai";
            let expected = world.native_opening.get("local_markets")
                .and_then(|m| m.get(SHANGHAI)).and_then(|row| row.get("shanghai_oil"));
            let actual = local.get(SHANGHAI).and_then(|n| n.shanghai_oil.as_deref());
            if local.iter().any(|(id, node)| node.shanghai_oil.is_some() &&
                (id != SHANGHAI || !world.economic_opening.industry_supply() ||
                    node.unit != "qing_empire" || !node.goods.contains_key("kerosene")))
                || match (expected, actual) {
                    (None, None) => false,
                    (Some(base), Some(lot)) => !base.get("opening_kg")
                        .and_then(|a| serde_json::from_value::<[f64; 3]>(a.clone()).ok())
                        .is_some_and(|opening| lot.valid(opening)),
                    _ => true,
                }
            {
                return Err(invalid("invalid Shanghai public kerosene lots"));
            }
            // Lamp oil has no private opening endowment. It can first appear
            // after a paid, eligible checkout. Grain retains its own rules.
            if local.values().any(|node| node.seasonal.pantry.contains_key("kerosene")
                && (!(world.economic_opening.donbas_rail() && node.unit == "qing_empire"
                    || world.economic_opening.industry_indies_lighting() && node.unit == "cshapes_gw_850"
                    || world.economic_opening.industry_raj_lighting() && node.unit == "cshapes_gw_750"
                    || world.economic_opening.kerosene_only_checkout(&node.unit)
                    || world.economic_opening.industry_retail_lamps() && node.settled_retail_lamps())
                    || world.macro_economy.last_settlement_hour() < 24
                    || !node.goods.contains_key("kerosene") || node.class_checkout.is_none()))
            {
                return Err(invalid("household lamp oil outside the eligible checkout"));
            }
            world.macro_economy.restore_local(local, catalog_migration, &world.ledger, minute)?;
            world.macro_economy.validate_yuzovka_charge(world.economic_opening.industry_yuzovka_coal(),
                world.economic_opening.industry_yuzovka_coke(),world.economic_opening.industry_yuzovka_heat(),
                world.enterprises.industry_batches.as_ref()
                    .and_then(|m|m.get(crate::formal_macro::yuzovka_coal::FIRM)).copied().unwrap_or_default(),
                &world.ledger, minute)?;
            world.macro_economy.validate_susu_road_ticket(&world.ledger)?;
            world.macro_economy.validate_assam_train(&world.transport,&world.ledger,minute)?;
            if world.economic_opening.industry_namdang() {
                use crate::formal_macro::assam::{CENTER, lease::FIRM};
                let cumulative = world.enterprises.industry_batches.as_ref()
                    .and_then(|m| m.get(FIRM)).copied().unwrap_or_default();
                let today = world.enterprises.industry_daily_batches.get(FIRM).copied().unwrap_or_default();
                if !world.macro_economy.local.get(CENTER).and_then(|n| n.namdang.as_deref())
                    .is_some_and(|book| book.reconciles(world.macro_economy.last_settlement_hour() / 24, cumulative, today)) {
                    return Err(invalid("Namdang lift does not match settled shifts"));
                }
            }
            if let Some(pipe) = world.macro_economy.local.get(crate::formal_macro::balakhany::CENTER)
                .and_then(|n| n.balakhany.as_ref()) {
                let batches = world.enterprises.industry_batches.as_ref().and_then(|m| m.get("firm:branobel"))
                    .copied().unwrap_or_default();
                let opening = world.enterprises.material_stock("firm:branobel")
                    .and_then(|m| m.get("crude_petroleum")).copied().unwrap_or_default();
                if !pipe.matches_still(batches,opening,world.enterprises.lines.get("firm:branobel"),
                    world.economic_opening.industry_balakhany_order()) {
                    return Err(invalid("unbacked Branobel field issue"));
                }
            }
            world.refresh_administrative_markets();
        }
        for (center,node) in &world.macro_economy.local {
            if let Some(pipe) = node.campina_pipe.as_deref() {
                let Some((plant,batches)) = world.industrial_plants().find(|(p,_)|p.campina_site()) else {
                    return Err(invalid("missing Campina refinery"));
                };
                if world.credit_center(plant)?.as_str() != center.as_str()
                    || pipe.issued() > (batches.max(0) as u64).saturating_mul(10_000) {
                    return Err(invalid("unbacked Campina tank issue"));
                }
            }
            let Some(pipe) = node.grozny_pipe.as_deref() else {continue};
            let Some((plant,batches)) = world.industrial_plants().find(|(p,_)|p.grozny_site()) else {
                return Err(invalid("missing Grozny refinery"));
            };
            if world.credit_center(plant)?.as_str() != center.as_str()
                || pipe.issued() > (batches.max(0) as u64).saturating_mul(10_000) {
                return Err(invalid("unbacked Grozny tank issue"));
            }
        }
        let ore_center = world.administrative_market_book().and_then(|book|
            book.resource_centers.get(&AdminId::from_pixel(735).unwrap())).map(String::as_str);
        world.macro_economy.validate_ore_origin(ore_center, &world.ledger)?;
        world.validate_quay()?;
        world.validate_intermodal()?;
        world.validate_field_projects()?;
        world.validate_municipal_practice()?;
        world.validate_service_issues()?;
        world.validate_kits()?;
        // Check original conversion receipts against the loaded cargo and credit
        // books before finance restoration takes ownership of the latter.
        world.validate_industrial_practice()?;
        world.admit_legacy_paid_pm(saved.research_opening_basis.is_none())?;
        world.validate_retrofit_signatures(&saved.finance.private_credit, no_v2)?;
        world.validate_method_technology_with_credit(&saved.finance.private_credit)?;
        world.restore_finance_mode(saved.finance, compact_diplomacy)?;
        world.validate_rubber_inquiries()?;
        if world.economic_opening.industry_assam() && !world.assam_markets_bound() {
            return Err(invalid("invalid Assam warehouse binding"));
        }
        if world.economic_opening.industry_amazon() && !world.amazon_markets_bound() {
            return Err(invalid("invalid Amazon warehouse binding"));
        }
        // The reservation union is checked below, after migrating legacy funds
        // and validating current-vs-original passenger/contract counts.
        world.validate_career_visits()?;
        world.validate_equipment_books()?;
        world.validate_private_credit()?;
        world.validate_clichy_dispatch()?;
        world.validate_class_studies()?;
        world.validate_community_care()?;
        world.validate_tariff_studies()?;
        world.validate_alloy_orders()?;
        world.validate_refining()?;
        world.validate_freezing()?;
        world.validate_rail_upgrades()?;
        world.validate_prefab_panels()?;
        world.validate_rebuilding()?;
        world.validate_trains()?;
        world.validate_paid_works()?;
        world.validate_statistics()?;
        world.validate_inquiries()?;
        world.validate_grid()?;
        world.validate_trucks()?;
        world.validate_air_watches()?;
        if legacy_affiliations { world.retire_legacy_runtime_permits()?; }
        let factory_sites = world.factory_roster().into_iter()
            .map(|(firm, operator, owner)| (firm, (operator, owner))).collect();
        world.ledger.validate_factory_sites(world.clock.current_day(), &factory_sites)?;
        if !world.economic_opening.industry_shop_wear() && world.ledger.has_shop_wear() {
            return Err(invalid("shop wear outside its economic opening"));
        }
        world.validate_upkeep_sessions()?;
        world.validate_machine_orders()?;
        world.restore_personal_pledges()?;
        world.restore_district_policy()?;
        world.validate_organization_activity()?;
        world.validate_dock_work()?;
        world.validate_factory_work()?;
        world.validate_public_meals(day)?;
        world.validate_enterprise_construction()?;
        world.validate_military_reserves()?;
        // Validate legacy cohorts, domain effects and original event counts
        // before reducing the report window.
        world.compact_land_battle_reports();
        world.trim_archived_landings();
        world.validate_ai_accounts()?;
        world.validate_counters()?;
        world.restore_historical_events(saved.historical_events, &saved.ledger)?;
        // The header belongs to the saved controller, including a deceased player in pre-succession slots.
        if written_access.is_some_and(|access| access != world.can_read_opening_language()
            && legacy_written_access != Some(access)) {
            return Err(invalid("native slot header and saved character literacy differ"));
        }
        if migrate_regime { world.migrate_will_succession()?; }
        world.validate_will_succession(&deaths)?;
        world.restore_migration_funds()?;
        world.prepare_p114_migration_restore(strict_migration)?;
        if saved.p114_savings_version.is_none() { world.check_pre_v3_savings_receipts()?; }
        // Includes every active reservation and every extinct but still moving
        // contract exactly once, plus the original ticket/terminal invariants.
        world.validate_travel()?;
        // MacroEconomy::restore already verified the independent historical day
        // against the clock. Genuine old slots are upgraded only on this private
        // candidate, not by writing a made-up historic passenger/payment event.
        world.p114_committed_day = saved.p114_committed_day.unwrap_or(clock.current_day());
        world.verify_p114_day()?;
        for row in world.macro_economy.shipments().iter().chain(world.macro_economy.last_arrivals()) {
            if let Some(c) = &row.carriage {
                if let Some(ids) = &c.stock_markets {
                    let places = c.centers.as_ref().ok_or_else(|| invalid("missing stock endpoints"))?;
                    for ((id,place),unit) in ids.iter().zip(places).zip([&row.origin,&row.destination]) {
                        let node = world.macro_economy.local.get(id).ok_or_else(|| invalid("unknown stock endpoint"))?;
                        let station = id.strip_prefix("market:center:").or_else(|| world.transport.network().area_node(unit));
                        let quay = world.economic_opening.industry_susu() && id == crate::formal_macro::susu::CENTER
                            && place == crate::formal_macro::susu::SHORE;
                        let yard = world.economic_opening.industry_aden_coal() && crate::formal_macro::aden::bound(row)
                            && place == crate::formal_macro::aden::SHORE && id == crate::formal_macro::aden::CENTER;
                        if &node.unit != unit || (!quay && !yard && station != Some(place)) { return Err(invalid("incorrect stock endpoint")); }
                    }
                }
            }
        }
        world.restore_dynamic_crises(saved.dynamic_crises)?;
        if !compact_diplomacy { world.migrate_legacy_diplomatic_proofs()?; }
        world.validate_character_actions()?;
        if !compact_diplomacy {
            world.finish_legacy_diplomacy();
        }
        world.restore_negotiations(saved.negotiations, &saved.ledger)?;
        saved.resource_clues.validate(&world, minute)?;
        world.resource_clues = saved.resource_clues;
        world.resource_clues.finish_post_restore();
        world.telegraph = saved.world_telegraph;
        world.validate_phones()?;
        world.validate_air_copy()?;
        world.validate_military_boards()?;
        world.restore_armistice_expiration_dispatches(compact_diplomacy)?;
        if let Some(archive) = saved.market_quotes {
            archive.validate(&world)?;
            world.market_quotes = archive;
            world.refresh_administrative_markets();
        } else {
            // Legacy slots have no observations before the restored time.
            world.sync_market_quotes();
        }
        world.finance.private_credit.migrate_clearing_history()?;
        world.trim_auction_reports()?;
        world.register_regional_organizations()?;
        if legacy_affiliations { world.import_commissioned_branches()?; }
        world.initialize_councils()?;
        world.initialize_offices()?;
        world.validate_affiliations()?;
        world.validate_offices()?;
        world.validate_allocations()?;
        world.validate_civic_practice()?;
        world.validate_councils()?;
        world.refresh_organization_contacts();
        // Check the same independent cash/credit reconciliation used by the
        // economy monitor, after all saved owners, finance and banks exist.
        if strict_migration { world.check_opening_institution_cash()?; }
        world.validate_baku_lot()?;
        Ok(world)
    }
}

#[cfg(test)]
#[path = "formal_save_market_compat_tests.rs"]
mod market_compat_tests;
