//! Autonomous policy reviews on the formal clock. Accounts, production, research,
//! construction and occupation remain owned by their respective domains.
use super::{
    enterprise_construction::IndustrialSites,
    invalid,
    organization_diplomacy::Conflict,
    organization_registration::{
        Organization, OrganizationDirectory, OrganizationKind, OrganizationRole,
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

#[cfg(test)]
impl InitialWorld {
    // Positive production fixtures use synthetic bids without a retail cash
    // cycle. Pay the wholesale desk first, then mirror only that actual credit
    // in the local order budget, just as for a settled sale.
    pub(super) fn prepay_test_order(&mut self, firm: &str, center: &str, good: &str, amount: i64) {
        use crate::formal_ledger::Ledger;
        let minute = self.clock.snapshot().total_minutes;
        let market = &self.macro_economy.markets()[&self.macro_economy.local[center].unit].id;
        let buyer = self.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
            .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
        let before = self.ledger.cash_conservation();
        self.ledger.ensure_market_seller(market).unwrap();
        self.ledger.transfer(&format!("fixture:advance:{firm}:{minute}"), &buyer,
            &Ledger::market_account_id(market), amount, minute, "goods", good).unwrap();
        assert_eq!(self.ledger.cash_conservation(), before);
        self.macro_economy.local.get_mut(center).unwrap().producer_cash += amount as f64;
    }
}

#[path = "formal_ai/industry.rs"]
mod industry;
#[path = "formal_ai/asset_depreciation.rs"]
pub(crate) mod asset_depreciation;
#[path = "formal_ai/industrial_grid.rs"]
pub(crate) mod industrial_grid;
#[path = "formal_ai/civic_upkeep.rs"]
mod civic_upkeep;
#[path = "formal_ai/agriculture.rs"]
mod agriculture;
#[path = "formal_ai/government.rs"]
mod government;
#[path = "formal_ai/trade_protection.rs"]
mod trade_protection;
pub(super) use trade_protection::Tariffs;
pub(super) use government::RationSources;
#[path = "formal_ai/enterprise_lifecycle.rs"]
pub(crate) mod enterprise_lifecycle;
#[path = "formal_ai/diplomacy.rs"]
mod diplomacy;
#[path = "formal_ai/research_autonomy.rs"]
mod research_autonomy;
#[path = "formal_ai/autonomy.rs"]
mod autonomy;
#[path = "formal_ai/clinic.rs"]
pub(super) mod clinic;

// A four-week policy cycle. The stable roster spreads reviews across midnights;
// the saved world day determines the next batch even for a pre-AI slot.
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
    civic_publishers: Vec<String>,
    mutual_aid_research: Vec<String>,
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
    days: [Batch; PERIOD],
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
        let mut days: [Batch; PERIOD] = Default::default();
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
            days[i % PERIOD].taxes.push(unit.clone());
        }
        for (i, org) in firms.iter().enumerate() {
            days[i % PERIOD].enterprises.push(org.id.clone());
        }
        let mut investors = BTreeMap::<String, Vec<String>>::new();
        for (i, org) in directory.rows.values().filter(|o| o.kind == OrganizationKind::Enterprise
            && o.principal().is_none() && o.firm.is_some()).enumerate() {
            days[i % PERIOD].plants.push(org.id.clone());
            investors.entry(org.unit.clone()).or_default().push(org.id.clone());
        }
        for (i, group) in directory.rows.values().filter(|o| o.kind == OrganizationKind::Conglomerate).enumerate() {
            days[i % PERIOD].groups.push(group.id.clone());
        }
        // Build the appointment book once; no daily walk over the organization registry.
        for org in directory.rows.values().filter(|o| o.kind.is_civic()) {
            let slot = crate::formal_population::ethos::regional_review_slot(&org.id);
            days[usize::from(slot)].civic_publishers.push(org.id.clone());
        }
        for org in directory.rows.values().filter(|o| o.kind == OrganizationKind::MutualAid) {
            let slot = crate::formal_population::ethos::regional_review_slot(&org.id);
            days[usize::from(slot)].mutual_aid_research.push(org.id.clone());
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

enum EnterpriseOrder {
    Operate(bool),
    Build { project: ConstructionStart, government: Option<String> },
}

struct EnterpriseAccounts {
    cash: i64,
    profit: i128,
    loss: bool,
    stopped: bool,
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
        if self.government_cabinet(id).is_some() {
            return self.government_signatory(id, &self.player);
        }
        matches!(self.player_organization_role(id), Some(OrganizationRole::Owner | OrganizationRole::Manager))
            && self.org_can_operate(id, &self.player)
    }

    // Direct fixtures use the same economy-then-diplomacy ordering as the
    // formal day owner without advancing unrelated world domains.
    #[cfg(test)]
    pub(super) fn review_ai_day(&mut self) -> io::Result<()> {
        self.review_ai_economy_day(Default::default(),&mut BTreeMap::new())?;
        self.review_diplomacy(self.clock.current_day())
    }

    pub(super) fn review_ai_economy_day(&mut self, mut shifts:super::army::ShiftOffers,local:&mut BTreeMap<String,crate::formal_macro::LocalInputs>) -> io::Result<()> {
        let calendar = Arc::clone(&self.ai_calendar);
        let day = self.clock.current_day();
        // Existing spot reorders have closed. Protect only collected cash
        // after paying senior wages, before the staggered reviews spend it.
        self.fund_domestic_sales_tax(self.clock.snapshot().total_minutes)?;
        let batch = &calendar.days[((day - 1) % PERIOD as i64) as usize];
        if batch.taxes.iter().any(|unit| !calendar.jurisdictions[unit].districts.is_empty()) {
            self.refresh_administrative_markets();
        }
        let petitions=self.tariff_requests(&batch.taxes);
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
            let owners = self.collect_domestic_tax(area, day)?;
            let mut stores=BTreeMap::new();
            let mut policy_reviews=Vec::new();
            let mut research_reviews=Vec::new();
            for owner in &owners {
                if self.diplomatic_actor(owner) && reviewed.insert(owner.clone()) {
                    let districts = controlled.get(owner).map(Vec::as_slice).unwrap_or_default();
                    research_reviews.push(owner);
                    let authorized=if self.player_directs(owner) {
                        self.directed_store_budget(owner)
                    } else {
                        policy_reviews.push((owner,districts));
                        self.review_government_budget(owner,area,districts,petitions.get(owner).copied().unwrap_or(0))?
                    };
                    stores.insert(owner.clone(),(districts,authorized));
                }
            }
            // Emergency relief and debt protection precede the discretionary
            // batch. Local services and reserve stores compete before payment.
            self.review_civic_upkeep(area, &owners,&mut stores,&mut shifts,local)?;
            for (owner,(districts,cap)) in stores {
                let offers=shifts.remove(&owner).unwrap_or_default();
                self.procure_government_stores_with_shifts(&owner,unit,districts,cap,offers)?;
            }
            for (owner,districts) in policy_reviews {
                self.review_foreign_arms(owner)?;
                self.review_autonomous_minerals(owner, districts)?;
                self.review_demand_order(owner)?;
            }
            for owner in research_reviews {
                self.review_government_research(owner,unit)?;
            }
            for owner in owners {
                // Settle only the levy that was actually collected. The
                // local signatory does not cancel an existing remittance.
                if self.fiscal_subject(&owner).is_some() {
                    self.close_imperial_revenue(&area.unit, &owner, day, &area.districts)?;
                }
            }
        }
        self.receive_arsenal_batches(shifts)?;
        for civic in &batch.civic_publishers {
            self.review_association_press(civic, day)?;
        }
        self.review_autonomous_logistics(day)?;
        crate::formal_bootstrap::step::mark("government_logistics");
        self.record_expansion_gaps();
        self.review_industrial_capital(batch)?;
        crate::formal_bootstrap::step::mark("review_industrial_capital");
        // Revisit self-funded projects weekly. Only the normal four-week
        // appointment may close a firm or commit the public budget.
        let weekly = (1..4).flat_map(|week| {
            &calendar.days[((day - 1) as usize + 7 * week) % PERIOD].enterprises
        }).filter(|id| day >= 7 && self.organization(id).is_some_and(|o| o.is_merchant()))
            .cloned().collect::<Vec<_>>();
        if !weekly.is_empty() || batch.enterprises.iter().any(|id| self.organization(id).is_some()) {
            // A multi-day advance must observe the same center quotes as individual day advances.
            self.refresh_administrative_markets();
        }
        let mut reservations = None;
        for id in &weekly {
            let Some(org) = self.organization(id) else { continue };
            let Some(firm) = org.firm.as_deref() else { continue };
            let Some(account) = self.ledger.default_account(firm) else { continue };
            if self.player_directs(id) || self.enterprises.stopped.contains(firm)
                || !self.organization_operating(id)
                || self.ledger.operating_result(account.account_id, day - 6) < 0 { continue; }
            let book = reservations.get_or_insert_with(|| ReservedParcels::current(self));
            if let Some(order @ EnterpriseOrder::Build { .. }) = self.private_factory(org, account.available, book) {
                self.execute_enterprise(id, order)?;
                *book = ReservedParcels::current(self);
            }
        }
        for id in &batch.enterprises {
            self.review_merchant_remittance(id, day)?;
            let Some(org) = self.organization(id) else { continue };
            #[cfg(test)]
            audit::record_site_review(self, org);
            if self.player_directs(id) || !self.organization_operating(id) {
                continue;
            }
            let book = reservations.get_or_insert_with(|| ReservedParcels::current(self));
            if let Some(order) = self.enterprise_intent(org, self.market_signal(org), book) {
                if let EnterpriseOrder::Build { project, .. } = &order {
                    if self.allocation_room(id) == 0 { continue; }
                    book.observe(project, true);
                }
                self.execute_enterprise(id, order)?;
            }
        }
        self.review_institutional_research(batch,day)?;
        #[cfg(test)]
        if matches!(day, 90 | 180 | 365) && std::env::var_os("WWO_YEAR_DIR").is_some() {
            let catalog = self.organizations().filter(|o| o.is_merchant())
                .flat_map(|o| &o.goods).collect::<BTreeSet<_>>();
            let projects = self.construction_records()
                .map(|r| (&r.project.id, r.project.kind, r.phase())).collect::<Vec<_>>();
            let expanded = self.private_credit().investments.values().filter(|i| i.expansion).count();
            eprintln!("P495B day={day} catalog={} expanded={expanded} projects={projects:?}", catalog.len());
        }
        Ok(())
    }

    fn evaluate_research(&mut self, owner: &str, unit: &str) -> io::Result<()> {
        let available = self.discretionary_cash(owner);
        let conflict = self.active_opponent(owner).is_some();
        let Some(area)=self.macro_economy.markets().get(unit) else {return Ok(());};
        let market=&area.commodities;
        let gap = |goods: &[&str]| goods.iter().filter_map(|g| market.get(*g)).any(|r|
            r.demanded > 0. && (r.unmet > 0.1 * r.demanded || r.inventory < r.demanded && r.produced < 0.75 * r.demanded));
        let target = if conflict { Some(Category::Military) } else if gap(&["wheat","rice","maize"]) {
            Some(Category::AgriculturePopulation)
        } else if gap(&["coal","iron_ore","steel","machinery"]) { Some(Category::Industry) } else { None };
        // Simulation appropriation: one centime per project-day; retain half of the free balance.
        self.commission_government_study(owner,target,available/2)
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

    fn enterprise_accounts(&self, org: &Organization) -> Option<EnterpriseAccounts> {
        let firm = org.firm.as_deref()?;
        let account = org.account.as_deref()?;
        let cash = self.ledger.default_account(firm)?.available;
        let wage = self.work_opening.job(org.jobs.first()?)?.wage_per_hour;
        let since = (self.clock.current_day() - PERIOD as i64 + 1).max(0);
        let profit = self.ledger.operating_result(account, since);
        let margin = self.enterprise_opening.batch_margin(firm, wage);
        let stopped = self.enterprises.stopped.contains(firm);
        Some(EnterpriseAccounts { cash, profit, loss: profit < 0 || margin.is_some_and(|m| m < 0), stopped })
    }

    fn enterprise_intent(&self, org: &Organization, signal: Signal, parcels: &ReservedParcels) -> Option<EnterpriseOrder> {
        let EnterpriseAccounts { cash, profit, loss, stopped } = self.enterprise_accounts(org)?;
        if !stopped && loss {
            return Some(EnterpriseOrder::Operate(false));
        }
        if stopped {
            return (!loss && signal.firm_price_supported).then_some(EnterpriseOrder::Operate(true));
        }
        if let Some(order) = self.private_factory(org, cash, parcels) {
            return Some(order);
        }
        self.ordinary_construction(org, signal, parcels, cash, profit)
    }

    fn ordinary_construction(&self, org: &Organization, signal: Signal, parcels: &ReservedParcels,
        cash: i64, profit: i128) -> Option<EnterpriseOrder> {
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
            self.check_build_jurisdiction(&org.place, place).ok()?;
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
        // Retain half of free cash after both construction services and local materials.
        let footprint = |funds| self.construction_footprint(place, capacity.min(200), funds / 2);
        let opening = self
            .sources
            .place_polity(place)
            .and_then(|p| self.organization_directory.governments.for_polity(&p.runtime_id()));
        // Remote branches qualify on their destination quotes, including for public funding.
        let remote = place != &org.place;
        let public = self
            .government_at(Some(place), opening)
            .filter(|g| (remote || signal.shortage) && !self.player_directs(g))
            .and_then(|g| Some((g.to_owned(), footprint(self.discretionary_cash(g))?)));
        let (government, footprint) = if let Some((owner, area)) = public {
            (Some(owner), area)
        } else if profit > 0 && (remote || signal.firm_price_supported) {
            (None, footprint(cash)?)
        } else {
            return None;
        };
        let key = org.id.strip_prefix("organization:")?;
        let mut project = ConstructionStart {
                id: format!("construction:ai_{key}_{}", self.clock.current_day()),
                organization: org.id.clone(),
                kind: if place == &org.place { ConstructionKind::Expansion } else { ConstructionKind::NewFactory },
                parcel: CityParcel { city_id: city.clone(), parcel_id },
                footprint_m2: footprint,
            };
        // Missing destination population/administration or an unsupported recipe
        // is an unavailable investment, not a failure of the world's daily close.
        let proposal = self.prepare_construction_economy(&project, government.as_deref()).ok()?;
        // The footprint estimate uses the manual structural bill. A powered
        // project can require an additional machine, masonry and anchors.
        // Quote that exact bill against the actual sponsor before dispatch;
        // an unaffordable AI offer is not a failed daily settlement.
        let available = government.as_deref().map_or(cash, |owner| self.discretionary_cash(owner));
        if self.economic_opening.requires_process_equipment(&proposal.plant.recipe) {
            project.footprint_m2 = self.equipped_footprint(&project, place, available / 2)?;
        }
        if self.private_build_cost(&project, place)? > available / 2 { return None; }
        Some(EnterpriseOrder::Build { project, government })
    }

    fn execute_enterprise(&mut self, id: &str, order: EnterpriseOrder) -> io::Result<()> {
        let Some(org) = self.organization(id) else { return Ok(()) };
        if self.player_directs(id) || !self.organization_operating(id) {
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
                    self.change_organization_construction(id, &project, phases.0, phases.1)?;
                }
                self.enterprises.set_operating(&firm, open);
            }
            EnterpriseOrder::Build { project, government } => {
                #[cfg(test)]
                let audit = audit::construction_observation(self, org, &project, government.is_some());
                if self.allocation_room(id) == 0 || self.construction_records().any(|r| r.project.id == project.id) {
                    return Ok(());
                }
                self.start_organization_construction(project, government.as_deref())?;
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
        let advance = own.operational >= other.operational && own.operational > 0
            && !self.player_directs_land_team(team);
        let neighbors = objective.same_band_edge_neighbors();
        let threatened = row.contested
            || state.battle.units.iter().filter(|u| u.team == team && u.health > 0).any(|u| {
                let point = state.region.local_to_lon_lat(u.position.map(f64::from));
                MilitaryCell::at_with_topology(point, 1, self.military_grid_topology())
                    .is_some_and(|cell| cell == objective || neighbors.iter().flatten().any(|&next| next == cell))
            });
        let holding_depth=self.battle_army_id(defending_team).zip(self.battle_army(defending_team))
            .is_some_and(|(id,a)|self.holds_tactical_objective(a,objective) && self.field_defense(id,a).reserve>0);
        let defend = threatened && other.operational > 0 && !holding_depth && !self.player_directs_land_team(defending_team);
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
        if self.ledger.treasuries().any(|id| !self.recognized_fiscal_owner(id))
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
