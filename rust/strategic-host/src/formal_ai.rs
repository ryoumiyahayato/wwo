//! Autonomous policy reviews on the formal clock. Accounts, production, research,
//! construction and occupation remain owned by their respective domains.
use super::{
    enterprise_construction::IndustrialSites,
    invalid,
    organization_diplomacy::Conflict,
    organization_registration::{
        opening_office_for, Organization, OrganizationDirectory, OrganizationKind, OrganizationRole,
    },
    tech::Category,
    CityParcel, ConstructionKind, ConstructionPhase, ConstructionStart, InitialWorld, WorldSources,
};
use crate::{
    administrative::{AdminId, AdministrativeOpening},
    land_battle::LandTeam,
    military_grid::MilitaryCell,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
    sync::Arc,
};

#[path = "formal_ai/industry.rs"]
mod industry;
#[path = "formal_ai/government.rs"]
mod government;
#[path = "formal_ai/diplomacy.rs"]
mod diplomacy;

#[path = "formal_ai/civil_cadence.rs"]
mod civil_cadence;
use civil_cadence::{CivilCadence, WHEEL_DAYS};

// Unchanged contractual, fiscal and financial-observation horizon. Do not use
// the variable civil-decision cadence to shorten tax periods or reserve windows.
pub(crate) const REVIEW_DAYS: i64 = 28;
const PERIOD: usize = REVIEW_DAYS as usize;

pub(super) struct Assessment {
    pub(super) unit: String,
    pub(super) opening: Vec<String>,
    pub(super) districts: Vec<AdminId>,
}

#[derive(Default)]
struct Batch {
    taxes: Vec<String>,
    enterprises: Vec<String>,
    plants: Vec<String>,
    groups: Vec<String>,
}

#[derive(Default)]
struct ReservedParcels {
    occupied: BTreeMap<String, BTreeSet<[i32; 2]>>,
    active: BTreeSet<String>,
}

impl ReservedParcels {
    fn observe(&mut self, project: &ConstructionStart, active: bool) {
        self.occupied.entry(project.parcel.city_id.clone()).or_default().insert(project.parcel.parcel_id);
        if active { self.active.insert(project.organization.clone()); }
    }

    fn current(world: &InitialWorld) -> Self {
        let mut reservations = Self::default();
        for row in world.construction_records().filter(|r| r.phase().holds_parcel()) {
            reservations.observe(&row.project, matches!(row.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended));
        }
        reservations
    }
}

pub(super) struct Calendar {
    days: [Batch; WHEEL_DAYS],
    borders: diplomacy::Borders,
    pub(super) jurisdictions: BTreeMap<String, Assessment>,
    pub(super) sites: IndustrialSites,
    investors: BTreeMap<String, Vec<String>>,
    terminals: BTreeMap<AdminId, Vec<String>>,
    industrial_places: BTreeMap<String, Vec<String>>,
}

impl Calendar {
    pub(super) fn open(
        directory: &OrganizationDirectory,
        sources: &WorldSources,
        admin: &AdministrativeOpening,
        models: &Path,
    ) -> io::Result<Self> {
        let firms: Vec<_> = directory.rows.values().filter(|o| o.kind == OrganizationKind::Enterprise && o.principal().is_some()).collect();
        let mut days: [Batch; WHEEL_DAYS] = std::array::from_fn(|_| Batch::default());
        let mut jurisdictions: BTreeMap<String, Assessment> = sources
            .population_units()
            .map(|unit| (unit.to_owned(), Assessment { unit: unit.to_owned(), opening: Vec::new(), districts: Vec::new() }))
            .collect();
        for (polity, unit) in sources.polity_population_bindings() {
            if let Some(owner) = directory.governments.for_polity(&format!("state:{polity}")) {
                if let Some(row) = jurisdictions.get_mut(unit.as_str()) {
                    row.opening.push(owner.into());
                }
            }
        }
        // Some districts have a unique economic place binding but no legal-polity crosswalk.
        let mut place_units = BTreeMap::<_, BTreeSet<_>>::new();
        for (place, &id) in &admin.places {
            if let Some(unit) = sources.population_unit_at(place) { place_units.entry(id).or_default().insert(unit); }
        }
        for (&id, region) in &admin.market_regions {
            if region.level != 2 {
                continue;
            }
            let polity = admin.initial.get(id).and_then(|s| s.legal_polity_id.as_deref()).or_else(|| region.market_polity());
            let unit = polity.and_then(|p| sources.polity_population_bindings().get(p.strip_prefix("state:").unwrap_or(p)))
                .map(String::as_str).or_else(|| place_units.get(&id).filter(|units| units.len() == 1)?.first().copied());
            if let Some(row) = unit.and_then(|unit| jurisdictions.get_mut(unit))
            {
                row.districts.push(id);
            }
        }
        for (i, unit) in jurisdictions.keys().enumerate() {
            for slot in civil_cadence::fiscal_slots(i, PERIOD) { days[slot].taxes.push(unit.clone()); }
        }
        for org in &firms {
            for slot in CivilCadence::for_id(&org.id).slots() { days[slot].enterprises.push(org.id.clone()); }
        }
        let mut investors = BTreeMap::<String, Vec<String>>::new();
        for org in directory.rows.values().filter(|o| o.kind == OrganizationKind::Enterprise
            && o.principal().is_none() && o.firm.is_some()) {
            for slot in CivilCadence::for_id(&org.id).slots() { days[slot].plants.push(org.id.clone()); }
            investors.entry(org.unit.clone()).or_default().push(org.id.clone());
        }
        for group in directory.rows.values().filter(|o| o.kind == OrganizationKind::Conglomerate) {
            for slot in CivilCadence::for_id(&group.id).slots() { days[slot].groups.push(group.id.clone()); }
        }
        let places = firms.iter().map(|o| o.place.as_str()).collect();
        let borders = diplomacy::Borders::open(sources, admin, models)?;
        let mut terminals = BTreeMap::<AdminId, Vec<String>>::new();
        for (place, district) in &admin.places {
            terminals.entry(*district).or_default().push(place.clone());
        }
        let sites = IndustrialSites::load(models, &places)?;
        let mut industrial_places = BTreeMap::<String, Vec<String>>::new();
        for place in sites.places.keys() {
            if let Some(unit) = sources.opening_parent_at(place) {
                industrial_places.entry(unit.to_owned()).or_default().push(place.clone());
            }
        }
        Ok(Self { days, jurisdictions, borders, investors, terminals, sites, industrial_places })
    }
}

#[derive(Default)]
struct Signal {
    offered: bool,
    shortage: bool,
    firm_price_supported: bool,
}

#[derive(Copy, Clone)]
enum GovernmentAgenda { Fixed, Civil, Both }

impl GovernmentAgenda {
    fn fixed(self) -> bool { matches!(self, Self::Fixed | Self::Both) }
    fn civil(self) -> bool { matches!(self, Self::Civil | Self::Both) }
}

enum EnterpriseOrder {
    Operate(bool),
    Build { project: ConstructionStart, from: String, to: String, cost: i64, public: bool },
}

impl InitialWorld {
    fn government_at<'a>(&'a self, place: Option<&str>, opening: Option<&'a str>) -> Option<&'a str> {
        let district = place.and_then(|p| self.administrative_opening.places.get(p));
        let mut owner = match district.and_then(|id| self.administrative_state.get(*id)) {
            Some(row) => row.controlling_government_org_id.as_deref()?,
            None => opening?,
        };
        while let Some(successor) = self.political_successor(owner) {
            owner = successor;
        }
        self.political_organization(owner).map(|g| g.identity.id.as_str())
    }

    pub(super) fn player_directs(&self, id: &str) -> bool {
        matches!(
            self.player_organization_role(id),
            Some(OrganizationRole::Officeholder | OrganizationRole::Owner | OrganizationRole::Manager)
        ) || opening_office_for(&self.player).is_some_and(|office| {
            self.organization_directory.governments.for_polity(&format!("state:{}", office.polity)) == Some(id)
                && self.player_organization_role(office.organization) == Some(OrganizationRole::Officeholder)
        })
    }

    pub(super) fn review_ai_day(&mut self) -> io::Result<()> {
        let calendar = Arc::clone(&self.ai_calendar);
        let day = self.clock.current_day();
        let batch = &calendar.days[civil_cadence::wheel_slot(day)];
        if batch.taxes.iter().any(|unit| !calendar.jurisdictions[unit].districts.is_empty()) {
            self.refresh_administrative_markets();
        }
        let mut due: BTreeMap<_,_> = self.government_roster().filter_map(|gov| {
            let owner = &gov.identity.id;
            if !CivilCadence::for_id(owner).due(day) || self.player_directs(owner)
                || !self.diplomatic_actor(owner) { return None; }
            let home = gov.opening_polity_id.as_deref().and_then(|p|
                self.sources.polity_population_bindings().get(p.strip_prefix("state:").unwrap_or(p)))
                .cloned();
            Some((owner.clone(), home))
        }).collect();
        let mut reviewed = BTreeSet::new();
        for unit in &batch.taxes {
            let area = &calendar.jurisdictions[unit];
            let mut controlled = BTreeMap::<String, Vec<AdminId>>::new();
            for &id in &area.districts {
                if let Some(owner) = self.administration().get(id).filter(|s| !s.contested)
                    .and_then(|s| s.controlling_government_org_id.as_deref()) {
                    controlled.entry(owner.to_owned()).or_default().push(id);
                }
            }
            for owner in self.collect_domestic_tax(area, day)? {
                if !self.player_directs(&owner) && reviewed.insert(owner.clone()) {
                    // If both schedules coincide, evaluate this government once, after its levy.
                    let agenda = if due.remove(&owner).is_some() { GovernmentAgenda::Both } else { GovernmentAgenda::Fixed };
                    self.review_government(&owner, area, controlled.get(&owner).map(Vec::as_slice).unwrap_or_default(), agenda)?;
                    if agenda.civil() { self.review_research(&owner, unit)?; }
                }
            }
        }
        self.review_civil_governments(&calendar, due)?;
        self.review_diplomacy(day)?;
        self.review_industrial_capital(batch)?;
        if batch.enterprises.iter().any(|id| self.organization(id).is_some()) {
            // A multi-day advance must observe the same center quotes as individual day advances.
            self.refresh_administrative_markets();
        }
        let mut reservations = None;
        for id in &batch.enterprises {
            let Some(org) = self.organization(id) else { continue };
            #[cfg(test)]
            audit::record_site_review(self, org);
            if self.player_directs(id) || !org.principal().is_some_and(|actor| self.organization_can_manage(id, actor)) {
                continue;
            }
            let book = reservations.get_or_insert_with(|| ReservedParcels::current(self));
            if let Some(order) = self.enterprise_intent(org, self.market_signal(org), book) {
                if let EnterpriseOrder::Build { project, .. } = &order {
                    book.observe(project, true);
                }
                self.execute_enterprise(id, order)?;
            }
        }
        Ok(())
    }

    // Extra civil review dates do not collect a levy or run security/diplomacy early.
    fn review_civil_governments(&mut self, calendar: &Calendar, due: BTreeMap<String, Option<String>>) -> io::Result<()> {
        // Most governments can use their current home market. Only a newly
        // founded or displaced government needs the cross-jurisdiction fallback.
        let mut displaced = BTreeSet::new();
        let mut decisions = BTreeMap::new();
        for (owner, home) in due {
            if let Some(unit) = home.filter(|unit| calendar.jurisdictions.contains_key(unit)
                && self.customs_shares(unit, None).contains_key(&Some(owner.clone()))) {
                decisions.insert(owner, unit);
            } else { displaced.insert(owner); }
        }
        for unit in calendar.jurisdictions.keys() {
            if displaced.is_empty() { break; }
            for owner in self.customs_shares(unit, None).into_keys().flatten() {
                if displaced.remove(&owner) { decisions.insert(owner, unit.clone()); }
            }
        }
        if decisions.values().any(|unit| !calendar.jurisdictions[unit].districts.is_empty()) {
            self.refresh_administrative_markets();
        }
        for (owner, unit) in decisions {
            let area = &calendar.jurisdictions[&unit];
            let districts: Vec<_> = area.districts.iter().copied().filter(|&id|
                self.administration().get(id).is_some_and(|s| !s.contested
                    && s.controlling_government_org_id.as_deref() == Some(owner.as_str()))).collect();
            self.review_government(&owner, area, &districts, GovernmentAgenda::Civil)?;
            self.review_research(&owner, &unit)?;
        }
        Ok(())
    }

    fn review_research(&mut self, owner: &str, unit: &str) -> io::Result<()> {
        if let Some(project) = self.evaluate_research(owner, unit) { self.start_research(owner, &project)?; }
        Ok(())
    }

    fn evaluate_research(&self, owner: &str, unit: &str) -> Option<String> {
        let available = self.discretionary_cash(owner);
        let conflict = self.active_opponent(owner).is_some();
        let market = &self.macro_economy.markets().get(unit)?.commodities;
        let gap = |goods: &[&str]| goods.iter().filter_map(|g| market.get(*g)).any(|r|
            r.demanded > 0. && (r.unmet > 0.1 * r.demanded || r.inventory < r.demanded && r.produced < 0.75 * r.demanded));
        let target = if conflict { Some(Category::Military) } else if gap(&["wheat","rice","maize"]) {
            Some(Category::AgriculturePopulation)
        } else if gap(&["coal","iron_ore","steel","machinery"]) { Some(Category::Industry) } else { None };
        // Simulation appropriation: one centime per project-day; retain half of the free balance.
        self.eligible_research(owner)
            .filter(|(_, t, _)| i64::from(t.research_days) <= available / 2)
            .min_by_key(|(id, t, priority)| {
                (target.is_some_and(|c| t.category != c), *priority, t.research_days, *id)
            })
            .map(|(id, _, _)| id.to_owned())
    }

    fn market_signal(&self, org: &Organization) -> Signal {
        let Some(market) = self.macro_economy.markets().get(&org.unit) else { return Signal::default() };
        let center = self.administrative_opening.places.get(&org.place).and_then(|id| {
            let book = self.administrative_market_book()?;
            book.nodes.get(&book.districts.get(id)?.0)
        });
        let mut signal = Signal::default();
        for good in &org.goods {
            let Some(domestic) = market.commodities.get(good) else { continue };
            let (demand, production, stock, unmet, price) = match center.and_then(|n| n.quotes.get(good)) {
                Some(q) => (
                    q.demand_units_per_day,
                    q.production_units_per_day,
                    q.allocated_stock_units,
                    q.unmet_units_per_day,
                    q.unit_centimes,
                ),
                None => {
                    (domestic.demanded, domestic.produced, domestic.inventory, domestic.unmet, domestic.price_centimes)
                }
            };
            signal.offered |= demand > 0.0 && price > 0;
            signal.shortage |= unmet > 0.0 || production < demand && stock < 7.0 * demand;
            signal.firm_price_supported |= demand > 0.0 && price >= domestic.price_centimes;
        }
        signal
    }

    #[cfg(test)]
    fn evaluate_enterprise(&self, org: &Organization) -> Option<EnterpriseOrder> {
        self.evaluate_enterprise_at_prices(org, self.market_signal(org))
    }

    #[cfg(test)]
    fn evaluate_enterprise_at_prices(&self, org: &Organization, signal: Signal) -> Option<EnterpriseOrder> {
        self.enterprise_intent(org, signal, &ReservedParcels::current(self))
    }

    fn enterprise_intent(&self, org: &Organization, signal: Signal, parcels: &ReservedParcels) -> Option<EnterpriseOrder> {
        let firm = org.firm.as_deref()?;
        let account = org.account.as_deref()?;
        let cash = self.ledger.default_account(firm)?.available;
        let wage = self.work_opening.job(org.jobs.first()?)?.wage_per_hour;
        let since = (self.clock.current_day() - PERIOD as i64 + 1).max(0);
        let profit = self.ledger.operating_result(account, since);
        let margin = self.enterprise_opening.batch_margin(firm, wage);
        let stopped = self.enterprises.stopped.contains(firm);
        if !stopped && (profit < 0 || margin.is_some_and(|m| m < 0)) {
            return Some(EnterpriseOrder::Operate(false));
        }
        if stopped {
            return (profit >= 0 && margin.is_none_or(|m| m >= 0) && signal.firm_price_supported)
                .then_some(EnterpriseOrder::Operate(true));
        }
        let home_demand = signal.offered && (signal.shortage || profit > 0 && signal.firm_price_supported);
        if parcels.active.contains(&org.id) { return None; }
        let choices = self.ai_calendar.industrial_places.get(&org.unit).map_or(&[][..], Vec::as_slice);
        let home = (!choices.contains(&org.place)).then_some(&org.place);
        let (place, city, parcel_id, capacity, _) = choices.iter().chain(home).filter_map(|place| {
            let city = self.ai_calendar.sites.places.get(place)?;
            let slots = self.ai_calendar.sites.slots.get(city)?;
            let (&parcel, &area) = slots.iter().find(|(id, a)| **a >= 36
                && parcels.occupied.get(city.as_str()).is_none_or(|used| !used.contains(*id)))?;
            let district = self.administrative_opening.places.get(place);
            if district.and_then(|d| self.administration().get(*d)).is_some_and(|s| s.contested) {return None}
            let book = self.administrative_market_book()?;
            let home = place == &org.place;
            if home && !home_demand { return None; }
            let center = district.and_then(|id| book.districts.get(id)).map(|p|p.0.as_str())
                .unwrap_or(&self.macro_economy.markets()[&org.unit].id);
            let market = self.macro_economy.local.get(center)?;
            let score = org.goods.iter().filter_map(|g| {
                let local = market.goods.get(g)?;
                let domestic = &self.macro_economy.markets()[&org.unit].commodities[g];
                let gap = (local.unmet.max(local.demanded - local.produced - local.inventory / 7.) / local.demanded.max(1.)).clamp(0.,1.);
                // These registered merchants expand distribution premises. A new branch needs
                // both an unsatisfied market and actual merchandise available to stock it.
                let premium = local.price_centimes as f64 / domestic.price_centimes.max(1) as f64;
                (home || gap > 0. && premium >= 1. && local.inventory >= 1.).then_some(gap * premium)
            }).max_by(f64::total_cmp)?;
            Some((place,city,parcel,area,(score,home)))
        }).max_by(|a,b| a.4.0.total_cmp(&b.4.0).then(a.4.1.cmp(&b.4.1)))?;
        // One workshop bay per order, budgeted at one centime per square metre (simulation terms).
        let maximum = i64::from(capacity.min(200));
        let market = &self.macro_economy.markets().get(&org.unit)?.id;
        let opening = self
            .sources
            .place_polity(place)
            .and_then(|p| self.organization_directory.governments.for_polity(&p.runtime_id()));
        // Remote branches qualify on their destination quotes, including for public funding.
        let remote = place != &org.place;
        let public = self
            .government_at(Some(place), opening)
            .filter(|g| (remote || signal.shortage) && !self.player_directs(g))
            .and_then(|g| Some((self.ledger.default_account(g)?, self.discretionary_cash(g))))
            .filter(|(_, free)| (free / 2).min(maximum) >= 36);
        let (from, to, funded, funds) = if let Some((budget, free)) = public {
            (budget.account_id.to_owned(), format!("account:market_receipts:{market}"), true, free)
        } else if profit > 0 && (cash / 2).min(maximum) >= 36 && (remote || signal.firm_price_supported) {
            (account.to_owned(), format!("account:market_receipts:{market}"), false, cash)
        } else {
            return None;
        };
        let cost = maximum.min(funds / 2);
        let footprint = cost as u32;
        let key = org.id.strip_prefix("organization:")?;
        let project = ConstructionStart {
                id: format!("construction:ai_{key}_{}", self.clock.current_day()),
                organization: org.id.clone(),
                kind: if place == &org.place { ConstructionKind::Expansion } else { ConstructionKind::NewFactory },
                parcel: CityParcel { city_id: city.clone(), parcel_id },
                footprint_m2: footprint,
            };
        // Missing destination population/administration or an unsupported recipe
        // is an unavailable investment, not a failure of the world's daily close.
        self.prepare_construction_economy(&project, &from, &to, cost, funded).ok()?;
        Some(EnterpriseOrder::Build {
            project,
            from,
            to,
            cost,
            public: funded,
        })
    }

    fn execute_enterprise(&mut self, id: &str, order: EnterpriseOrder) -> io::Result<()> {
        let Some(org) = self.organization(id) else { return Ok(()) };
        let Some(actor) = org.principal().map(str::to_owned) else { return Ok(()) };
        if self.player_directs(id) || !self.organization_can_manage(id, &actor) {
            return Ok(());
        }
        let firm = org.firm.clone().expect("registered enterprise");
        match order {
            EnterpriseOrder::Operate(open) => {
                let phases = if open {
                    (ConstructionPhase::Suspended, ConstructionPhase::Building)
                } else {
                    (ConstructionPhase::Building, ConstructionPhase::Suspended)
                };
                let projects: Vec<_> = self
                    .construction_records()
                    .filter(|r| {
                        r.project.organization == id
                            && r.project.id.starts_with("construction:ai_")
                            && self.ledger.payment(&r.project.id).is_some()
                            && r.phase() == phases.0
                    })
                    .map(|r| r.project.id.clone())
                    .collect();
                for project in projects {
                    self.change_enterprise_construction(&actor, &project, phases.0, phases.1)?;
                }
                self.enterprises.set_operating(&firm, open);
            }
            EnterpriseOrder::Build { project, from, to, cost, public } => {
                #[cfg(test)]
                let audit = audit::construction_observation(self, org, &project, public);
                let key = project.id.clone();
                if self.construction_records().any(|r| r.project.id == key) {
                    return Ok(());
                }
                let economy = self.prepare_construction_economy(&project, &from, &to, cost, public)?;
                let market = self.macro_economy.markets()[&org.unit].id.clone();
                self.ledger.ensure_market_seller(&market)?;
                self.start_enterprise_construction(&actor, project)?;
                let kind = if public { "public_construction" } else { "capital_equipment" };
                if let Err(e) =
                    self.ledger.transfer(&key, &from, &to, cost, self.clock.snapshot().total_minutes, kind, &key)
                {
                    self.enterprises.construction.undo_new(&key);
                    return Err(e);
                }
                self.fund_construction_economy(&key, economy);
                #[cfg(test)]
                audit::record(audit);
            }
        }
        Ok(())
    }

    /// Prefer the current deployment when its two governments are at war.
    pub fn active_opponent(&self, government: &str) -> Option<&str> {
        if let Some((attacker, defender, ..)) = self.land_battle_record().and_then(|b| b.active_parties()) {
            if self.bilateral_relation(attacker, defender).is_some_and(|p| p.conflict == Conflict::War) {
                if government == attacker {
                    return Some(defender);
                }
                if government == defender {
                    return Some(attacker);
                }
            }
        }
        self.declared_opponent(government)
    }

    pub(super) fn review_active_engagement(&mut self, manual: bool) {
        let Some(state) = self.land_battle_record() else { return };
        // Review the deployed board every twenty seconds of battle time.
        if state.battle.elapsed_steps() % 400 != 0 {
            return;
        }
        let Some((attacker, defender, team, objective, district)) = state.active_parties() else { return };
        let Some(row) = self.administration().get(district) else { return };
        if row.controlling_government_org_id.as_deref() != Some(defender)
            || !self.bilateral_relation(attacker, defender).is_some_and(|p| p.conflict == Conflict::War)
        {
            return;
        }
        let defending_team = match team {
            LandTeam::Friendly => LandTeam::Opposing,
            LandTeam::Opposing => LandTeam::Friendly,
        };
        let own = state.battle.report(team);
        let other = state.battle.report(defending_team);
        let advance = own.operational >= other.operational && own.operational > 0 && !self.player_directs(attacker);
        let neighbors = objective.same_band_neighbors();
        let threatened = row.contested
            || state.battle.units.iter().filter(|u| u.team == team && u.health > 0).any(|u| {
                let point = state.region.local_to_lon_lat(u.position.map(f64::from));
                MilitaryCell::at(point, 1).is_some_and(|cell| cell == objective || neighbors.contains(&Some(cell)))
            });
        let defend = threatened && other.operational > 0 && !self.player_directs(defender);
        let Some(at) = state.region.local_at(objective.center_lon_lat()) else { return };
        let battle = self.land_battle_mut().expect("live formal engagement");
        if advance {
            battle.assign_objective(team, at, manual);
        }
        if defend {
            battle.assign_objective(defending_team, at, manual);
        }
    }

    pub(super) fn validate_ai_accounts(&self) -> io::Result<()> {
        if self.ledger.treasuries().any(|id| self.political_organization(id).is_none())
            || self.enterprises.stopped.iter().any(|firm| {
                !self.enterprise_opening.industry.contains_key(firm) && !self.enterprises.workshops.contains_key(firm)
                    && self.enterprises.construction.plant(firm).is_none() && self.work_opening
                    .organization(firm)
                    .and_then(|id| self.organization(id))
                    .is_none_or(|org| org.firm.as_ref() != Some(firm))
            })
        {
            return Err(invalid("unknown budget owner or stopped firm"));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "formal_ai/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "formal_ai/audit.rs"]
mod audit;

#[cfg(test)]
#[path = "formal_ai/construction_tests.rs"]
mod construction_tests;
