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

// A four-week policy cycle. The stable roster spreads reviews across midnights;
// the saved world day determines the next batch even for a pre-AI slot.
pub(crate) const REVIEW_DAYS: i64 = 28;
const PERIOD: usize = REVIEW_DAYS as usize;

struct Assessment {
    unit: String,
    opening: Vec<String>,
    districts: Vec<AdminId>,
}

#[derive(Default)]
struct Batch {
    taxes: Vec<Assessment>,
    enterprises: Vec<String>,
}

pub(super) struct Calendar {
    days: [Batch; PERIOD],
    pub(super) sites: IndustrialSites,
}

impl Calendar {
    pub(super) fn open(
        directory: &OrganizationDirectory,
        sources: &WorldSources,
        admin: &AdministrativeOpening,
        models: &Path,
    ) -> io::Result<Self> {
        let firms: Vec<_> = directory.rows.values().filter(|o| o.kind == OrganizationKind::Enterprise).collect();
        let mut days: [Batch; PERIOD] = Default::default();
        let mut jurisdictions: BTreeMap<&str, Assessment> = sources
            .population_units()
            .map(|unit| (unit, Assessment { unit: unit.to_owned(), opening: Vec::new(), districts: Vec::new() }))
            .collect();
        for (polity, unit) in sources.polity_population_bindings() {
            if let Some(owner) = directory.governments.for_polity(&format!("state:{polity}")) {
                if let Some(row) = jurisdictions.get_mut(unit.as_str()) {
                    row.opening.push(owner.into());
                }
            }
        }
        for (&id, region) in &admin.market_regions {
            if region.level != 2 {
                continue;
            }
            let polity = admin.initial.get(id).and_then(|s| s.legal_polity_id.as_deref()).or_else(|| region.market_polity());
            if let Some(row) = polity
                .and_then(|p| sources.polity_population_bindings().get(p.strip_prefix("state:").unwrap_or(p)))
                .and_then(|unit| jurisdictions.get_mut(unit.as_str()))
            {
                row.districts.push(id);
            }
        }
        for (i, row) in jurisdictions.into_values().enumerate() {
            days[i % PERIOD].taxes.push(row);
        }
        for (i, org) in firms.iter().enumerate() {
            days[i % PERIOD].enterprises.push(org.id.clone());
        }
        let places = firms.iter().map(|o| o.place.as_str()).collect();
        Ok(Self { days, sites: IndustrialSites::load(models, &places)? })
    }
}

#[derive(Default)]
struct Signal {
    offered: bool,
    shortage: bool,
    firm_price_supported: bool,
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

    fn player_directs(&self, id: &str) -> bool {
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
        let batch = &calendar.days[((day - 1) % PERIOD as i64) as usize];
        for market in &batch.taxes {
            self.review_fiscal_market(market, day)?;
        }
        if batch.enterprises.iter().any(|id| self.organization(id).is_some()) {
            // A multi-day advance must observe the same center quotes as individual day advances.
            self.refresh_administrative_markets();
        }
        for id in &batch.enterprises {
            let Some(org) = self.organization(id) else { continue };
            if self.player_directs(id) || !self.organization_can_manage(id, org.principal()) {
                continue;
            }
            if let Some(order) = self.evaluate_enterprise(org) {
                self.execute_enterprise(id, order)?;
            }
        }
        Ok(())
    }

    fn review_fiscal_market(&mut self, assessment: &Assessment, day: i64) -> io::Result<()> {
        // A market pays a single assessment. Each mapped second-level district carries
        // one share; ungoverned shares and rounding remainders stay in the market.
        let mut shares = BTreeMap::<String, i64>::new();
        let total = if assessment.districts.is_empty() {
            // Source-only openings have no districts. Divide the one levy among bound sovereigns.
            for g in &assessment.opening {
                if let Some(owner) = self.government_at(None, Some(g)) {
                    *shares.entry(owner.into()).or_default() += 1;
                }
            }
            assessment.opening.len()
        } else {
            for &id in &assessment.districts {
                if let Some(owner) = self
                    .administration()
                    .get(id)
                    .and_then(|r| r.controlling_government_org_id.as_deref())
                    .filter(|g| self.political_organization(g).is_some() && self.political_successor(g).is_none())
                {
                    *shares.entry(owner.into()).or_default() += 1;
                }
            }
            assessment.districts.len()
        };
        if shares.is_empty() {
            return Ok(());
        }
        let levy = self.macro_economy.assess_levy(&assessment.unit, &self.ledger);
        for (owner, count) in shares {
            let amount = (i128::from(levy) * i128::from(count) / total as i128) as i64;
            let treasury = self.ledger.treasury_account(&owner)?;
            self.macro_economy.remit_levy(&assessment.unit, &mut self.ledger, &treasury, day, amount)?;
            if !self.player_directs(&owner) {
                if let Some(project) = self.evaluate_research(&owner) {
                    let market = self.macro_economy.markets()[&assessment.unit].id.clone();
                    self.order_research(&owner, &project, Some(&market))?;
                }
            }
        }
        Ok(())
    }

    fn evaluate_research(&self, owner: &str) -> Option<String> {
        let available = self.ledger.default_account(owner)?.available;
        let conflict = self.active_opponent(owner).is_some();
        // Simulation appropriation: one centime per project-day; retain half of the free balance.
        self.eligible_research(owner)
            .filter(|(_, t, _)| i64::from(t.research_days) <= available / 2)
            .min_by_key(|(id, t, priority)| {
                (conflict && t.category != Category::Military, *priority, t.research_days, *id)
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

    fn evaluate_enterprise(&self, org: &Organization) -> Option<EnterpriseOrder> {
        self.evaluate_enterprise_at_prices(org, self.market_signal(org))
    }

    fn evaluate_enterprise_at_prices(&self, org: &Organization, signal: Signal) -> Option<EnterpriseOrder> {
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
        if !signal.offered || !signal.shortage && !(profit > 0 && signal.firm_price_supported) {
            return None;
        }
        let city = self.ai_calendar.sites.places.get(&org.place)?;
        let slots = self.ai_calendar.sites.slots.get(city)?;
        let mut occupied = BTreeSet::new();
        for r in self.construction_records().filter(|r| r.phase().holds_parcel()) {
            if r.project.organization == org.id
                && matches!(r.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended)
            {
                return None;
            }
            if r.project.parcel.city_id == *city {
                occupied.insert(r.project.parcel.parcel_id);
            }
        }
        let (&parcel_id, &capacity) = slots.iter().find(|(id, area)| **area >= 36 && !occupied.contains(*id))?;
        // One workshop bay per order, budgeted at one centime per square metre (simulation terms).
        let maximum = i64::from(capacity.min(200));
        let market = &self.macro_economy.markets().get(&org.unit)?.id;
        let opening = self
            .sources
            .place_polity(&org.place)
            .and_then(|p| self.organization_directory.governments.for_polity(&p.runtime_id()));
        let public = self
            .government_at(Some(&org.place), opening)
            .filter(|g| signal.shortage && !self.player_directs(g))
            .and_then(|g| self.ledger.default_account(g))
            .filter(|a| (a.available / 2).min(maximum) >= 36);
        let (from, to, funded, funds) = if let Some(budget) = public {
            (budget.account_id.to_owned(), account.to_owned(), true, budget.available)
        } else if profit > 0 && (cash / 2).min(maximum) >= 36 && signal.firm_price_supported {
            (account.to_owned(), format!("account:market_receipts:{market}"), false, cash)
        } else {
            return None;
        };
        let cost = maximum.min(funds / 2);
        let footprint = cost as u32;
        let key = org.id.strip_prefix("organization:")?;
        Some(EnterpriseOrder::Build {
            project: ConstructionStart {
                id: format!("construction:ai_{key}_{}", self.clock.current_day()),
                organization: org.id.clone(),
                kind: ConstructionKind::Expansion,
                parcel: CityParcel { city_id: city.clone(), parcel_id },
                footprint_m2: footprint,
            },
            from,
            to,
            cost,
            public: funded,
        })
    }

    fn execute_enterprise(&mut self, id: &str, order: EnterpriseOrder) -> io::Result<()> {
        let Some(org) = self.organization(id) else { return Ok(()) };
        let actor = org.principal().to_owned();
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
                if open {
                    self.enterprises.stopped.remove(&firm);
                } else {
                    self.enterprises.stopped.insert(firm);
                }
            }
            EnterpriseOrder::Build { project, from, to, cost, public } => {
                let key = project.id.clone();
                if self.construction_records().any(|r| r.project.id == key) {
                    return Ok(());
                }
                if !public {
                    let market = self.macro_economy.markets()[&org.unit].id.clone();
                    self.ledger.ensure_market_seller(&market)?;
                }
                self.start_enterprise_construction(&actor, project)?;
                let kind = if public { "public_construction" } else { "capital_equipment" };
                if let Err(e) =
                    self.ledger.transfer(&key, &from, &to, cost, self.clock.snapshot().total_minutes, kind, &key)
                {
                    self.enterprises.construction.undo_new(&key);
                    return Err(e);
                }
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
                self.work_opening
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
