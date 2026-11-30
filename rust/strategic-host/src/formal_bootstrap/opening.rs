use super::{
    column, columns, counter::CounterBook, freight,
    historical_places::{historical_place_polity, load_map, load_polities, load_population_bindings, load_regimental_opening_stations},
    local_id, migration, organization_activity::OrganizationActivity,
    organization_registration::{OrganizationDirectory, OrganizationMembers}, read_list, travel_live,
    InitialWorld, OpeningActivities, OpeningArea, OpeningPerson, OpeningSite, PlayerDay,
    WorldBootstrap, WorldSources, OPENINGS,
};
use crate::{
    administrative::{AdministrativeOpening, REGIONAL_MAP_RELEASE},
    formal_character, formal_clock::GameClock, formal_enterprise::{EnterpriseOpening, Enterprises},
    formal_household::Households, formal_ledger::{Ledger, CURRENCY, MAX_AMOUNT}, formal_livelihood::Livelihood,
    formal_macro::{CountryInputs, MacroEconomy, MarketInputs},
    formal_population::{HistoricalOpening, OpeningAssets, Population, MAX_POPULATION},
    formal_save::invalid, formal_service::ServiceRoster, formal_wages::WageClaims,
    formal_work::{WorkOpening, WorkState}, transport::operations::{Operations, OperationsState},
};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet}, io, sync::Arc};
use wwo_character_core::{Language, Prologue, ASSUMPTION};

impl WorldBootstrap {
    pub fn load() -> io::Result<Self> {
        Self::load_from(&crate::formal_population::default_data_directory()?)
    }

    pub fn load_from(data: &std::path::Path) -> io::Result<Self> {
        let population_assets = OpeningAssets::open(data)?;
        let map = data.join("maps").join(REGIONAL_MAP_RELEASE).join("world.json");
        let mut administrative_opening = match AdministrativeOpening::open(&map) {
            Ok(opening) => opening,
            Err(error) if error.kind() == io::ErrorKind::NotFound => AdministrativeOpening::default(),
            Err(error) => return Err(error),
        };
        let polities = load_polities()?;
        let (populations, countries) = load_countries()?;
        let (polity_units, population_name_aliases) = load_population_bindings(&polities, &populations)?;
        let population_income = countries.iter().map(|(unit, inputs)| (unit.clone(), inputs.income)).collect();
        let markets = MarketInputs::load(countries)?;
        let opening_cash = load_opening_cash()?;
        let (places, routes, cities) = load_map()?;
        let regimental_opening_stations = load_regimental_opening_stations(&places, &polities)?;
        let place_population_units = places.iter().filter_map(|(id, place)| {
            let source = historical_place_polity(place);
            polity_units.get(source).map(|unit| (id.clone(), unit.clone()))
        }).collect();
        let mut world = WorldSources {
            polities, places, routes, place_population_units, polity_population_bindings: polity_units,
            population_name_aliases, dated_place_jurisdictions: crate::transport::opening_place_jurisdictions()?,
            population_income, historical_population: None, people: BTreeMap::new(), regimental_opening_stations,
        };
        let load_opening = |version| {
            HistoricalOpening::load(&population_assets, version, &populations, |id| world.polities.contains_key(id), |place| {
                world.opening_parent_at(place).or_else(|| world.dated_place_jurisdiction(place))
            })
        };
        // Freeze the existing market asset calibration when the census ledger changes.
        let calibration_version = population_assets.market_calibration_version();
        let historical_population = Arc::new(load_opening(population_assets.current_version())?);
        let market_opening_population = if calibration_version == historical_population.version() {
            historical_population.totals(&populations)
        } else {
            load_opening(calibration_version)?.totals(&populations)
        };
        world.historical_population = Some(Arc::clone(&historical_population));
        let mut residents = BTreeMap::new();
        let mut opening_people = BTreeMap::new();
        for &(source, place) in OPENINGS {
            let place = format!("place:{place}");
            if world.population_unit_at(&place).is_none() { continue; }
            let id = format!("person:formal_generated_{source}_0001");
            let claim = format!("formal_population_claim:{source}:0001");
            world.add_opening_person(source, place, id.clone(), claim)?;
            opening_people.insert(source.to_owned(), Arc::new(world.people[&id].clone()));
            residents.insert(id, opening_cash);
        }
        let has_paris = world.population_unit_at("place:paris") == Some("country_fra");
        let mut enterprise_opening = if has_paris {
            for resident in load_regional_residents()? {
                world.add_opening_person("country_fra", resident.place_id, resident.person_id.clone(), resident.claim_id)?;
                residents.insert(resident.person_id, resident.opening_cash);
            }
            EnterpriseOpening::load()?
        } else {
            EnterpriseOpening::default()
        };
        enterprise_opening.city_models = data.join("city-models");
        let network = crate::transport::map_data::load_world_network(&world, 0)?;
        let mut work = WorkOpening::load(|unit, place| {
            let node = network.routing_node(place)?;
            (network.unit_at(node) == Some(unit)).then(|| node.to_owned())
        })?;
        for (polity_id, unit) in &world.polity_population_bindings {
            if opening_people.contains_key(polity_id) || populations[unit] == 0 { continue; }
            let Some(place) = network.capital_node(polity_id) else { continue; };
            if network.node_coordinates(place).is_none() || network.unit_at(place) != Some(unit) { continue; }
            opening_people.insert(polity_id.clone(), Arc::new(OpeningPerson {
                id: format!("person:formal_generated_{polity_id}_0001"),
                claim_id: format!("formal_population_claim:{polity_id}:0001"),
                opening_source_id: polity_id.clone(),
                polity_id: world.polities[polity_id].runtime_id(),
                place_id: place.to_owned(),
                birth_year: 1870,
            }));
        }
        let opening_sites = opening_sites(&world, &network, &populations, &historical_population, &opening_people)?;
        for (polity, sites) in &opening_sites {
            let Some(site) = sites.iter().find(|site| site.unavailable.is_none()) else { continue; };
            opening_people.entry(polity.clone()).or_insert_with(|| Arc::new(OpeningPerson {
                id: format!("person:formal_generated_{polity}_0001"),
                claim_id: format!("formal_population_claim:{polity}:0001"),
                opening_source_id: polity.clone(),
                polity_id: world.polities[polity].runtime_id(),
                place_id: site.id.clone(),
                birth_year: 1870,
            }));
        }
        let opening_place_names = opening_people.values().map(|person| {
            let id = &person.place_id;
            let label = world.places.get(id).map(|place| place.name.as_str())
                .or_else(|| network.node_label(id)).unwrap_or(id);
            (person.opening_source_id.clone(), label.to_owned())
        }).collect();
        let districts = serde_json::from_slice(include_bytes!("../../../../data/world_map/historical/admin_id_registry.json"))?;
        let district_resources = Arc::new(crate::formal_macro::resources::ResourceOpening::load(&markets, &districts)?);
        enterprise_opening.load_industry(&districts, &administrative_opening, &markets, |polity, pool| {
            world.polities.contains_key(polity) && (pool == polity || historical_population.partition_identities()
                .any(|(id, parent, _)| id == pool && parent == polity))
        })?;
        let organization_directory = OrganizationDirectory::load(&world, &cities, &populations, &markets, &network, &districts, &administrative_opening, &enterprise_opening)?;
        let technology_catalog = super::tech::TechnologyCatalog::load(&organization_directory)?;
        administrative_opening.bind_opening_governments(
            |polity| organization_directory.governments.for_polity(polity),
            |id| organization_directory.governments.contains(id),
        )?;
        work.register_regional(organization_directory.opening())?;
        let mut activities = load_opening_activities()?;
        activities.written_job_notices.retain(|source, job| opening_people.contains_key(source) && work.entry_job(job).is_some());
        for (source, job) in &activities.written_job_notices {
            let actor = format!("person:formal_generated_{source}_0001");
            if !world.people.get(&actor).is_some_and(|person| {
                work.jobs(&actor, Some(&person.place_id), 0).any(|row| row.id == *job)
            }) { return Err(invalid("written employment notice has no accessible opening job")); }
        }
        let archived_population_worlds = population_assets.versions()
            .filter(|&version| version != historical_population.version())
            .map(|version| (version, std::sync::OnceLock::new()))
            .collect();
        let ai_calendar = Arc::new(super::ai::Calendar::open(&organization_directory, &world, &administrative_opening, &enterprise_opening.city_models)?);
        Ok(Self {
            district_resources,
            ai_calendar,
            technology_catalog: Arc::new(technology_catalog),
            administrative_opening: Arc::new(administrative_opening),
            world: Arc::new(world),
            population_assets,
            archived_population_worlds,
            organization_directory: Arc::new(organization_directory),
            populations,
            market_opening_population,
            historical_population,
            markets: Arc::new(markets),
            residents,
            opening_people,
            opening_place_names,
            opening_sites,
            opening_cash,
            work: Arc::new(work),
            enterprise_opening: Arc::new(enterprise_opening),
            activities: Arc::new(activities),
        })
    }

    pub fn sovereign_opening(&self, source: &str) -> bool {
        self.world.polities.get(source).is_some_and(|p| self.organization_directory.governments.for_polity(&p.runtime_id()).is_some())
    }

    pub fn create_sovereign(&self, source: &str) -> io::Result<InitialWorld> {
        if !self.sovereign_opening(source) { return Err(invalid("请选择开局日已登记的主权政府")); }
        let world = self.opening_with_controller(source, None, None, None, Some(self.historical_population.version()), true, 0)?;
        Self::finish_opening(world)
    }

    pub fn opening_language(&self, source: &str) -> Option<Language> {
        self.activities.openings.get(source).copied()
    }

    pub fn opening_cash(&self, source: &str, family: wwo_character_core::Family) -> Option<i64> {
        self.opening_people.contains_key(source).then(|| family.opening_cash(self.opening_cash))
    }

    pub fn openings(&self) -> impl Iterator<Item = (&str, &str)> {
        self.opening_place_names.iter().map(|(source, place)| (source.as_str(), place.as_str()))
    }

    pub fn opening_sites(&self, source: &str) -> &[OpeningSite] {
        self.opening_sites.get(source).map_or(&[], Vec::as_slice)
    }

    pub fn create_at_with_prologue(&self, source: &str, place: &str, prologue: Prologue, health: Option<wwo_character_core::OpeningHealth>) -> io::Result<InitialWorld> {
        if prologue.age != 20 || !self.opening_sites(source).iter().any(|site| site.id == place && site.unavailable.is_none()) {
            return Err(invalid("出生地当前不可开局，或人物年龄无效。"));
        }
        let world = self.base_opening_version_at(source, Some(place), Some(prologue), health, Some(self.historical_population.version()))?;
        Self::finish_opening(world)
    }

    pub fn create(&self, source_id: &str) -> io::Result<InitialWorld> {
        self.create_seeded(source_id, 0)
    }

    pub fn create_seeded(&self, source_id: &str, seed: u64) -> io::Result<InitialWorld> {
        let world = self.opening_with_controller(source_id, None, None, None, Some(self.historical_population.version()), false, seed)?;
        Self::finish_opening(world)
    }

    pub fn create_with_prologue(&self, source_id: &str, prologue: Prologue) -> io::Result<InitialWorld> {
        self.create_opening(source_id, Some(prologue), true)
    }

    pub(super) fn create_opening(&self, source_id: &str, prologue: Option<Prologue>, historical: bool) -> io::Result<InitialWorld> {
        let version = historical.then(|| self.historical_population.version());
        let world = self.base_opening_version_at(source_id, None, prologue, None, version)?;
        Self::finish_opening(world)
    }

    pub(super) fn finish_opening(mut world: InitialWorld) -> io::Result<InitialWorld> {
        world.initialize_organization_members()?;
        world.initialize_historical_offices()?;
        if world.bind_historical_officer()? {
            world.character.refresh_player(&world.player).map_err(io::Error::other)?;
        }
        world.initialize_governance()?;
        world.settle_will_succession()?;
        world.plan_household_orders()?;
        world.settle_organization_employment()?;
        world.open_historical_events();
        world.initialize_crisis_technology();
        Ok(world)
    }

    #[cfg(test)]
    pub(super) fn base_opening(&self, source_id: &str, prologue: Option<Prologue>, historical: bool) -> io::Result<InitialWorld> {
        let version = historical.then(|| self.historical_population.version());
        self.base_opening_version(source_id, prologue, version)
    }

    #[cfg(test)]
    pub(super) fn base_opening_version(&self, source_id: &str, prologue: Option<Prologue>, version: Option<u32>) -> io::Result<InitialWorld> {
        let mut world = self.base_opening_version_at(source_id, None, prologue, None, version)?;
        world.initialize_governance()?;
        world.settle_will_succession()?;
        Ok(world)
    }

    pub(super) fn base_opening_version_at(&self, source_id: &str, place: Option<&str>, prologue: Option<Prologue>,
        health: Option<wwo_character_core::OpeningHealth>, version: Option<u32>) -> io::Result<InitialWorld> {
        self.opening_with_controller(source_id, place, prologue, health, version, false, 0)
    }

    pub(super) fn opening_with_controller(&self, source_id: &str, place: Option<&str>, prologue: Option<Prologue>,
        health: Option<wwo_character_core::OpeningHealth>, version: Option<u32>, office: bool, seed: u64) -> io::Result<InitialWorld> {
        let requested = version.unwrap_or(1);
        let sources = if requested == self.historical_population.version() {
            &self.world
        } else {
            let archived = self.archived_population_worlds.get(&requested).ok_or_else(|| io::Error::new(
                io::ErrorKind::NotFound, format!("historical population version {requested} is absent from the runtime catalogue"),
            ))?;
            if let Some(sources) = archived.get() {
                sources
            } else {
                let opening = HistoricalOpening::load(&self.population_assets, requested, &self.populations,
                    |id| self.world.polities.contains_key(id), |place| {
                        self.world.opening_parent_at(place).or_else(|| self.world.dated_place_jurisdiction(place))
                    })?;
                archived.get_or_init(|| Arc::new(WorldSources {
                    historical_population: Some(Arc::new(opening)),
                    ..self.world.as_ref().clone()
                }))
            }
        };
        let transport = Operations::restore(sources, 0, OperationsState::default())?;
        let political = sources.polities.get(source_id).ok_or_else(|| invalid("unknown opening polity"))?;
        let appointment = office.then(|| self.organization_directory.governments.for_polity(&political.runtime_id())
            .map(str::to_owned).ok_or_else(|| invalid("unknown opening government"))).transpose()?;
        let historical = office && super::organization_registration::histo