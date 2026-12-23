use super::{invalid, organization_registration::OrganizationRole as DirOrgRole, AdminId, BTreeMap, InitialWorld};
use crate::formal_ledger::PaymentLeg;
use crate::formal_macro::{LocalInputs, StopReason};
use crate::mineral_lifecycle::{opening, MineralBook, SurveyTechnology};
use crate::resource_layers::{
    contract::{
        AccessRequirement, CommodityStack, MineralHaltReason, MineralOperationReceipt, MineralSiteLiveState,
        MineralSiteStatus, MineralSurveyKind, OrganizationOpenness, OrganizationRole, ResourceAnchor,
        ResourceEntry, ResourceLayerKind, ResourceObserver, ResourceStatus, ResourceSummary,
        ResourceVisibility, StandardCommodity, ViewerScope,
    },
    hoards_treasures::HoardBook,
};
use std::io;

const SURVEY_CENTIMES_PER_HOUR: i64 = 25;
const MINE_CENTIMES_PER_HOUR: i64 = 50;

impl InitialWorld {
    pub fn minerals(&self) -> &MineralBook {
        &self.macro_economy.minerals
    }

    pub fn resource_hoards(&self) -> &HoardBook {
        &self.resource_hoards
    }

    pub fn resource_hoards_mut(&mut self) -> &mut HoardBook {
        &mut self.resource_hoards
    }

    /// Geographic source for the player observer, never the camera position.
    pub fn resource_player_district(&self) -> Option<AdminId> {
        self.administrative_opening
            .district_at(self.place_coordinates(self.player_current_place()?)?)
    }

    /// Builds an observer capability snapshot for the current player and minute.
    /// Default player views never grant global X-ray visibility.
    pub fn resource_viewer_for_player(&self) -> ViewerScope {
        if !self.player_alive() {
            return ViewerScope::Public;
        }
        ViewerScope::Observer(self.resource_observer_for_player(None))
    }

    pub(super) fn resource_observer_for_player(&self, acting_for: Option<super::market_party::OrgId>) -> ResourceObserver {
        let now = self.clock.snapshot().total_minutes;
        let mut observer = ResourceObserver::for_actor(self.player.clone(), now, self.resource_player_district());
        observer.set_acting_for(acting_for.clone());
        for org in self.organizations() {
            let Ok(org_id) = self.market_org_id(&org.id) else { continue };
            let is_custodian = self.civic_leader(&org.id) == Some(self.player.as_str())
                || self.player_directs(&org.id)
                || self.org_can_operate(&org.id, &self.player);
            let role = if is_custodian {
                OrganizationRole::Custodian
            } else if self.player_organization_role(&org.id).is_some_and(|r| {
                matches!(r, DirOrgRole::Owner | DirOrgRole::Manager | DirOrgRole::Officeholder)
            }) {
                OrganizationRole::Custodian
            } else if self.player_organization_role(&org.id).is_some() {
                OrganizationRole::Member
            } else {
                continue;
            };
            observer.register_membership(&self.player, &org_id, OrganizationOpenness::CustodiansOnly, role);
        }
        for entry in self.resource_hoards.entries_for(self, &self.player, acting_for.as_ref()) {
            if let AccessRequirement::Intel(ref key) = entry.access {
                if let Some((site_part, dossier_part)) = key
                    .strip_prefix("hoard:")
                    .and_then(|rest| rest.split_once(":dossier:"))
                {
                    if let (Ok(site_id), Ok(dossier_id)) = (site_part.parse::<u64>(), dossier_part.parse::<u64>()) {
                        observer.register_hoard_dossier(site_id, dossier_id);
                    }
                }
            }
        }
        self.fill_resource_clues(&mut observer);
        observer
    }

    /// Unified read-only live mineral-site state query backed by `world.minerals()`
    /// and current-day operation status. Unproven reserves and undiscovered sites
    /// are gated unless `ViewerScope::DebugGlobal` or an explicit survey grant applies.
    pub fn mineral_site_live_states(&self, scope: &ViewerScope) -> Vec<MineralSiteLiveState> {
        let day = self.clock.current_day();
        let crisis = self.dynamic_crises.industry_effects(day);
        let centers = self
            .administrative_market_book
            .as_ref()
            .map(|book| &book.resource_centers);
        let stops = self.stopped_plant_attributions();
        let mut plants_by_site = BTreeMap::<(AdminId, &str), Vec<String>>::new();
        for (plant, _) in self.industrial_plants() {
            if !plant.inputs.is_empty() {
                continue;
            }
            for good in plant.outputs.keys() {
                plants_by_site
                    .entry((plant.district_id, good.as_str()))
                    .or_default()
                    .push(plant.firm());
            }
        }
        let mut rows = Vec::new();
        for (admin_u16, good, mine) in self.minerals().iter() {
            let Some(admin_id) = AdminId::from_pixel(admin_u16) else { continue };
            let discovered = mine.discovered();
            let deep_surveyed = mine.deep_surveyed();
            let survey_key = format!("deposit:{}:survey", mine.id());
            let (has_survey_access, has_outcrop_clue) = match scope {
                ViewerScope::DebugGlobal => (true, true),
                ViewerScope::Observer(obs) if self.valid_resource_observer(obs) => (
                    obs.has_intel(&survey_key, &survey_key),
                    obs.has_intel(&survey_key, &format!("deposit:{}:charted", mine.id())),
                ),
                _ => (false, false),
            };
            if !discovered && !has_survey_access && !has_outcrop_clue { continue; }
            let contested = self.administration().get(admin_id).is_some_and(|s| s.contested);
            let strike = crisis.strikes(admin_id);
            let site_plants = plants_by_site.get(&(admin_id, good));
            let mut plant_contested = false;
            let mut plant_strike = false;
            let mut plant_unfunded = false;
            let mut has_active_batch = false;
            if let Some(firms) = site_plants {
                for firm in firms {
                    if self.enterprises.industry_daily_batches.get(firm).copied().unwrap_or(0) > 0 {
                        has_active_batch = true;
                        continue;
                    }
                    if let Some(stop) = stops.get(firm) {
                        if stop.day == day || (stop.day + 1 == day && mine.last_extraction_day() != Some(day)) {
                            match stop.reason {
                                StopReason::Contested => plant_contested = true,
                                StopReason::Strike => plant_strike = true,
                                StopReason::InsufficientWorkingCash
                                | StopReason::CreditSuspension
                                | StopReason::InsufficientBacking
                                | StopReason::SubsidySuspended
                                | StopReason::NoFundedDemand
                                | StopReason::NegativeMargin
                                | StopReason::ZeroMargin
                                | StopReason::OperatorStopped
                                | StopReason::InactiveOperator => plant_unfunded = true,
                                _ => {}
                            }
                        }
                    }
                }
            }
            let catchment_unfunded = site_plants.is_none()
                && day > 0
                && mine.last_extraction_day().is_none_or(|d| d < day)
                && centers
                    .and_then(|map| map.get(&admin_id))
                    .and_then(|center| self.macro_economy.local.get(center))
                    .is_some_and(|market| !market.producer_cash.is_finite() || market.producer_cash <= 0.0);
            let status = if !discovered {
                MineralSiteStatus::Undeveloped
            } else if mine.reserve_milli() == 0 {
                MineralSiteStatus::Depleted
            } else if contested || plant_contested {
                MineralSiteStatus::Halted { reason: MineralHaltReason::Contested }
            } else if strike || plant_strike {
                MineralSiteStatus::Halted { reason: MineralHaltReason::Strike }
            } else if mine.requires_mine_founding()
                || (!has_active_batch && mine.last_extraction_day() != Some(day) && (plant_unfunded || catchment_unfunded))
            {
                MineralSiteStatus::Halted { reason: MineralHaltReason::Unfunded }
            } else {
                MineralSiteStatus::Active
            };
            let working_capacity_milli = mine.working_capacity_milli();
            let daily_limit_milli = if matches!(status, MineralSiteStatus::Active) {
                mine.seam_allowance()
            } else {
                0
            };
            let extraction_rate_bp = if !matches!(status, MineralSiteStatus::Active) || working_capacity_milli == 0 {
                0
            } else if mine.last_extracted_milli() > 0 && mine.last_extraction_day().is_some_and(|d| day - d <= 1) {
                ((u128::from(mine.last_extracted_milli()) * 10_000) / u128::from(working_capacity_milli))
                    .min(10_000) as u16
            } else if day == 0 && daily_limit_milli > 0 {
                ((u128::from(daily_limit_milli) * 10_000) / u128::from(working_capacity_milli))
                    .min(10_000) as u16
            } else {
                0
            };
            let (shallow_remaining_milli, deep_remaining_milli, unproven_milli) = if scope.is_debug_global() {
                (mine.shallow_remaining_milli(), mine.deep_remaining_milli(), mine.unproven_milli())
            } else if !discovered {
                (0, 0, 0)
            } else if !deep_surveyed || !has_survey_access {
                (mine.shallow_remaining_milli(), 0, 0)
            } else {
                (mine.shallow_remaining_milli(), mine.deep_remaining_milli(), 0)
            };
            rows.push(MineralSiteLiveState {
                resource_id: mine.id().to_owned(),
                name: mine.name().to_owned(),
                admin_id,
                commodity_id: good.to_owned(),
                anchor: mine.anchor(),
                status,
                discovered,
                deep_surveyed: deep_surveyed && has_survey_access,
                shallow_remaining_milli,
                deep_remaining_milli,
                reserve_milli: if has_survey_access { mine.reserve_milli() } else { mine.reserve_milli().min(shallow_remaining_milli) },
                unproven_milli,
                extracted_milli: if discovered || scope.is_debug_global() { mine.extracted_milli() } else { 0 },
                working_capacity_milli: if discovered || scope.is_debug_global() { working_capacity_milli } else { 0 },
                daily_limit_milli,
                last_extracted_milli: if discovered || scope.is_debug_global() { mine.last_extracted_milli() } else { 0 },
                last_extraction_day: if discovered || scope.is_debug_global() { mine.last_extraction_day() } else { None },
                extraction_rate_bp,
                hours_factor: if discovered || has_survey_access { mine.hours_factor() } else { 1. },
                working_depth: if discovered || has_survey_access || scope.is_debug_global() { mine.working_depth() } else { 0 },
                seam_allowance_milli: if matches!(status, MineralSiteStatus::Active) { mine.seam_allowance() } else { 0 },
                extraction_today_milli: if discovered || scope.is_debug_global() { mine.extraction_at(day) } else { None },
            });
        }
        rows
    }

    /// Resolves a resource layer entry's verified district without granting access.
    pub fn resource_entry_district(&self, entry: &ResourceEntry) -> Option<AdminId> {
        entry.regional_admin.or_else(|| match &entry.anchor {
            ResourceAnchor::Admin(id) => Some(*id),
            ResourceAnchor::Cell25(cell) | ResourceAnchor::Cell5(cell) => {
                self.administrative_opening.district_at(cell.center_lon_lat())
            }
            ResourceAnchor::GeoCoord(pt) => self.administrative_opening.district_at(*pt),
            ResourceAnchor::Place(place) => self.character_location_at(place).admin_id,
        })
    }

    /// Unified observer-filtered resource layer entries combining live mineral sites,
    /// active battlefield salvage piles, and authorized hoards/lost caches/wrecks.
    pub fn resource_layer_entries(&self, scope: &ViewerScope) -> Vec<ResourceEntry> {
        let now = self.clock.snapshot().total_minutes;
        let mut entries = Vec::new();
        for site in self.mineral_site_live_states(scope) {
            let (status, visibility, access, detail) = match site.status {
                MineralSiteStatus::Undeveloped => (
                    ResourceStatus::Geological,
                    ResourceVisibility::SecretIntel,
                    AccessRequirement::Intel(format!("deposit:{}:survey", site.resource_id)),
                    Some("未探明地质点".to_owned()),
                ),
                MineralSiteStatus::Active => (
                    ResourceStatus::Working,
                    ResourceVisibility::Public,
                    AccessRequirement::None,
                    Some(format!(
                        "正常开采 · 储量 {} · 开采率 {:.1}%",
                        site.reserve_milli,
                        f64::from(site.extraction_rate_bp) / 100.0
                    )),
                ),
                MineralSiteStatus::Halted { reason } => {
                    let label = match reason {
                        MineralHaltReason::Contested => "交战停工",
                        MineralHaltReason::Strike => "罢工停工",
                        MineralHaltReason::Unfunded => "资金不足停工",
                    };
                    (
                        ResourceStatus::Suspended,
                        ResourceVisibility::Public,
                        AccessRequirement::None,
                        Some(format!("{label} · 储量 {}", site.reserve_milli)),
                    )
                }
                MineralSiteStatus::Depleted => (
                    ResourceStatus::Former,
                    ResourceVisibility::Public,
                    AccessRequirement::None,
                    Some("已枯竭".to_owned()),
                ),
            };
            let stacks = StandardCommodity::from_id(&site.commodity_id)
                .into_iter()
                .map(|commodity| CommodityStack {
                    commodity,
                    quantity_milli: site.reserve_milli,
                })
                .collect();
            entries.push(ResourceEntry {
                id: format!("deposit:{}:survey", site.resource_id),
                anchor: ResourceAnchor::GeoCoord(site.anchor),
                kind: ResourceLayerKind::UndergroundDeposit,
                stacks,
                status,
                decay: None,
                visibility,
                access,
                regional_admin: None,
                observed_minute: Some(now),
                hover: ResourceSummary {
                    title: site.name,
                    detail,
                },
            });
        }
        entries.extend(self.battlefield_resource_entries());
        match scope {
            ViewerScope::DebugGlobal => entries.extend(self.resource_hoards.debug_entries(now)),
            ViewerScope::Observer(obs) if self.valid_resource_observer(obs) => {
                entries.extend(self.resource_hoards.entries_for(self, &self.player, obs.acting_for()));
                for entry in self.field_cache_entries(obs) {
                    if !entries.iter().any(|prior| prior.id == entry.id) { entries.push(entry); }
                }
            }
            _ => {}
        }
        scope.filter_entries(entries)
    }

    fn resolve_mineral_sponsor_account(&self, sponsor: &str, actor: &str, district: AdminId,
        mine_founding: bool,
    ) -> io::Result<(String, i64, &'static str)> {
        if actor != self.player {
            // Political governments are registered independently of the city
            // merchant/civic directory. Use the exact canonical treasury.
            use crate::formal_ledger::Ledger;
            if self.political_organization(sponsor).is_none()
                || !self.serves_government(sponsor, actor) || self.player_directs(sponsor)
                || self.administration().get(district).is_none_or(|row| row.contested
                    || row.controlling_government_org_id.as_deref() != Some(sponsor))
            { return Err(invalid("矿务委托没有现任地方主管授权。")); }
            let key = super::market_party::OrgId::new(sponsor)?;
            let treasury_id = Ledger::org_account_id(&key, true);
            let treasury = self.ledger.org_account(&key).filter(|a| a.account_id == treasury_id)
                .ok_or_else(|| invalid("矿务委托缺少已登记的国库账户。"))?;
            return Ok((treasury.account_id.to_owned(), self.discretionary_cash(sponsor),
                if mine_founding { "public_construction" } else { "research" }));
        }
        if let Some(org) = self.organization(sponsor) {
            if !self.player_alive() || !self.org_can_act(sponsor, actor,
                crate::org_core::OrgAction::BorrowOrTransferAsset) {
                return Err(invalid("矿务委托没有组织授权。"));
            }
            if let Some(account) = org.account.as_deref() {
                if account.starts_with("account:treasury:") {
                    let kind = if mine_founding { "public_construction" } else { "research" };
                    return Ok((account.to_owned(), self.discretionary_cash(sponsor), kind));
                }
            }
            let id = self.market_org_id(sponsor)?;
            if let Some(acc) = self.ledger.org_fund(&id) {
                let kind = if mine_founding { "capital_equipment" } else { "research" };
                return Ok((acc.account_id.to_owned(), acc.available, kind));
            }
            if let Some(firm) = org.firm.as_deref() {
                if let Some(acc) = self.ledger.default_account(firm) {
                    let kind = if mine_founding { "capital_equipment" } else { "research" };
                    return Ok((acc.account_id.to_owned(), acc.available, kind));
                }
            }
            return Err(invalid("sponsor organization has no spendable ledger account"));
        }
        if sponsor != self.player || actor != self.player || !self.player_alive() {
            return Err(invalid("矿务委托没有付款人授权。"));
        }
        let acc = self
            .ledger
            .default_account(sponsor)
            .ok_or_else(|| invalid("sponsor has no spendable ledger account"))?;
        let kind = if mine_founding { "capital_equipment" } else { "research" };
        Ok((acc.account_id.to_owned(), acc.available, kind))
    }

    fn district_available_mineral_hours(&self, district: AdminId) -> io::Result<(f64, String)> {
        if self.administration().get(district).is_some_and(|s| s.contested) {
            return Err(invalid("cannot dispatch mineral operations in a contested district"));
        }
        let book = self
            .administrative_market_book
            .as_ref()
            .ok_or_else(|| invalid("administrative market book unavailable"))?;
        let center = book
            .resource_centers
            .get(&district)
            .ok_or_else(|| invalid("district has no resource catchment"))?;
        let node = book
            .nodes
            .get(center)
            .ok_or_else(|| invalid("resource catchment node missing"))?;
        let market = self
            .macro_economy
            .markets()
            .get(&node.unit)
            .ok_or_else(|| invalid("district domestic market missing"))?
            .id
            .clone();
        let pop = &node.population;
        let base_hours = if let Some(&located) = pop.district_hours.get(&district) {
            located as f64 / 365.0
        } else {
            let recorded: u64 = pop.district_hours.values().copied().sum();
            let remaining = pop.annual_civilian_labor_hours.saturating_sub(recorded) as f64 / 365.0;
            let unlocated_land: f64 = node
                .resources
                .districts
                .iter()
                .filter(|s| !pop.district_hours.contains_key(&s.id))
                .map(|s| s.land)
                .sum();
            let own_land = node
                .resources
                .districts
                .iter()
                .find(|s| s.id == district)
                .map_or(0.0, |s| s.land);
            if unlocated_land > 0.0 {
                remaining * (own_land / unlocated_land)
            } else {
                0.0
            }
        };
        let spent = self.intraday.mineral_labor_spent.get(&district).copied().unwrap_or(0.0);
        Ok(((base_hours - spent).max(0.0), market))
    }

    /// Explicit player/organization command to dispatch an initial or deep geological
    /// survey team. Validates controlling-polity technology, district labor hours, and
    /// real Ledger funds, settling payment into the district's domestic market account.
    pub fn dispatch_mineral_survey(
        &mut self,
        sponsor: &str,
        district: AdminId,
        commodity_id: &str,
        kind: MineralSurveyKind,
    ) -> io::Result<MineralOperationReceipt> {
        let actor = self.player.clone();
        self.dispatch_mineral_survey_as(sponsor, &actor, district, commodity_id, kind)
    }

    pub(in crate::formal_bootstrap) fn dispatch_mineral_survey_as(&mut self, sponsor: &str,
        actor: &str, district: AdminId, commodity_id: &str, kind: MineralSurveyKind,
    ) -> io::Result<MineralOperationReceipt> {
        let admin_u16 = district.index() as u16;
        let deep = matches!(kind, MineralSurveyKind::Deep);
        let required_hours = {
            let mine = self
                .minerals()
                .get(admin_u16, commodity_id)
                .ok_or_else(|| invalid("mineral deposit not found in district"))?;
            if deep && (!mine.discovered() || mine.deep_surveyed()) {
                return Err(invalid("deep survey requires a discovered site without deep survey"));
            }
            if !deep && mine.discovered() {
                return Err(invalid("initial survey requires an undiscovered deposit"));
            }
            mine.survey_hours().ok_or_else(|| invalid("no unexplored layer"))?
        };
        let tech = self.survey_technology(district);
        if !tech.triangulation_mapping || !tech.machine_tools || (deep && !tech.ac_distribution) {
            return Err(invalid("controlling polity lacks required survey technology"));
        }
        let (available_hours, market) = self.district_available_mineral_hours(district)?;
        if available_hours < required_hours as f64 {
            return Err(invalid("insufficient district labor hours for mineral survey"));
        }
        let cost_centimes = (required_hours as i64)
            .checked_mul(SURVEY_CENTIMES_PER_HOUR)
            .ok_or_else(|| invalid("survey cost overflow"))?;
        let (payer, available_cash, pay_kind) = self.resolve_mineral_sponsor_account(sponsor, actor, district, false)?;
        if available_cash < cost_centimes {
            return Err(invalid("insufficient funds for mineral survey"));
        }
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        // Preflight mutation on a clone before touching the Ledger.
        let mut preview_hours = available_hours;
        let mut preview = self.macro_economy.minerals.clone();
        preview.survey_explicit(admin_u16, commodity_id, day, deep, tech, &mut preview_hours)?;
        let stage = if deep { "deep" } else { "initial" };
        let batch_id = format!("mineral_survey:{admin_u16}:{commodity_id}:{stage}:{minute}");
        let receipt_id = format!("{batch_id}:payment");
        let contractor = format!("account:market_receipts:{market}");
        self.ledger.ensure_market_seller(&market)?;
        let leg = PaymentLeg {
            id: &receipt_id,
            from: &payer,
            to: &contractor,
            amount: cost_centimes,
            kind: pay_kind,
            reference: &batch_id,
        };
        self.ledger.batch_payment(&batch_id, &[leg], minute, &BTreeMap::new())?;
        let mut commit_hours = available_hours;
        self.macro_economy
            .minerals
            .survey_explicit(admin_u16, commodity_id, day, deep, tech, &mut commit_hours)?;
        *self.intraday.mineral_labor_spent.entry(district).or_default() += required_hours as f64;
        let report_id = self.minerals().get(admin_u16, commodity_id).expect("verified deposit").id().to_owned();
        self.remember_mineral_report(sponsor, report_id, deep, minute);
        self.report_mineral_discovery(district, commodity_id, deep, minute);
        let updated = self.minerals().get(admin_u16, commodity_id).expect("verified deposit");
        Ok(MineralOperationReceipt {
            admin_id: district,
            commodity_id: commodity_id.to_owned(),
            sponsor: sponsor.to_owned(),
            cost_centimes,
            labor_hours: required_hours,
            working_capacity_milli: updated.working_capacity_milli(),
            reserve_milli: updated.reserve_milli(),
        })
    }

    /// Explicit player/organization command to invest in founding or expanding a
    /// discovered mine within its geological capacity ceiling.
    pub fn invest_mineral_mine(
        &mut self,
        sponsor: &str,
        district: AdminId,
        commodity_id: &str,
        target_capacity_milli: Option<u64>,
    ) -> io::Result<MineralOperationReceipt> {
        let actor = self.player.clone();
        self.invest_mineral_mine_as(sponsor, &actor, district, commodity_id, target_capacity_milli)
    }

    pub(in crate::formal_bootstrap) fn invest_mineral_mine_as(&mut self, sponsor: &str,
        actor: &str, district: AdminId, commodity_id: &str, target_capacity_milli: Option<u64>,
    ) -> io::Result<MineralOperationReceipt> {
        let admin_u16 = district.index() as u16;
        let (target, added, needs_ac) = {
            let mine = self
                .minerals()
                .get(admin_u16, commodity_id)
                .ok_or_else(|| invalid("mineral deposit not found in district"))?;
            if !mine.discovered() || mine.reserve_milli() == 0 {
                return Err(invalid("mine founding requires discovered remaining reserves"));
            }
            let current = mine.working_capacity_milli();
            let target = target_capacity_milli.unwrap_or(mine.capacity_milli());
            if target <= current || target > mine.capacity_milli() {
                return Err(invalid("target mine capacity must exceed current capacity within geological limit"));
            }
            (
                target,
                target - current,
                mine.deep_surveyed() && mine.shallow_remaining_milli() == 0,
            )
        };
        let tech = self.survey_technology(district);
        if !tech.triangulation_mapping || !tech.machine_tools || (needs_ac && !tech.ac_distribution) {
            return Err(invalid("controlling polity lacks required mine engineering technology"));
        }
        let max_capacity = self.minerals().get(admin_u16, commodity_id).unwrap().capacity_milli().max(1);
        let share_bp = ((u128::from(added) * 10_000) / u128::from(max_capacity)).clamp(1_000, 10_000) as u64;
        let labor_hours = (480 * share_bp / 10_000).max(120);
        let (available_hours, market) = self.district_available_mineral_hours(district)?;
        if available_hours < labor_hours as f64 {
            return Err(invalid("insufficient district labor hours for mine investment"));
        }
        let cost_centimes = (labor_hours as i64)
            .checked_mul(MINE_CENTIMES_PER_HOUR)
            .ok_or_else(|| invalid("mine investment cost overflow"))?;
        let (payer, available_cash, pay_kind) = self.resolve_mineral_sponsor_account(sponsor, actor, district, true)?;
        if available_cash < cost_centimes {
            return Err(invalid("insufficient funds for mine investment"));
        }
        let minute = self.clock.snapshot().total_minutes;
        let batch_id = format!("mineral_mine:{admin_u16}:{commodity_id}:{target}:{minute}");
        let receipt_id = format!("{batch_id}:payment");
        let contractor = format!("account:market_receipts:{market}");
        self.ledger.ensure_market_seller(&market)?;
        let leg = PaymentLeg {
            id: &receipt_id,
            from: &payer,
            to: &contractor,
            amount: cost_centimes,
            kind: pay_kind,
            reference: &batch_id,
        };
        self.ledger.batch_payment(&batch_id, &[leg], minute, &BTreeMap::new())?;
        self.macro_economy
            .minerals
            .found_or_expand_mine(admin_u16, commodity_id, Some(target))?;
        *self.intraday.mineral_labor_spent.entry(district).or_default() += labor_hours as f64;
        let updated = self.minerals().get(admin_u16, commodity_id).expect("verified deposit");
        Ok(MineralOperationReceipt {
            admin_id: district,
            commodity_id: commodity_id.to_owned(),
            sponsor: sponsor.to_owned(),
            cost_centimes,
            labor_hours,
            working_capacity_milli: updated.working_capacity_milli(),
            reserve_milli: updated.reserve_milli(),
        })
    }

    pub(super) fn supports_extraction(&self, district: AdminId, good: &str, required: u64) -> bool {
        if let Some(mine) = self.minerals().get(district.index() as u16, good) {
            let sea = if good == "salt" { self.district_resources.districts[&district].sea_salt_milli } else { 0 };
            return mine.daily_limit_milli() + sea >= required;
        }
        self.macro_economy.commodity_index(good).is_some_and(|index| {
            self.district_resources.districts.get(&district)
                .is_some_and(|slot| slot.supports_working_capacity(index, required))
        })
    }

    fn survey_technology(&self, district: AdminId) -> SurveyTechnology {
        let owner = if let Some(state) = self.administration().get(district) {
            let Some(owner) = state.controlling_government_org_id.as_deref() else {
                return SurveyTechnology::default();
            };
            owner
        } else {
            // Source-only openings may have a district register without the map atlas.
            let id = &self.district_resources.districts[&district].polity;
            let governments = &self.organization_directory.governments;
            let Some(mut owner) = self.sources.polities().get(id)
                .and_then(|p| governments.for_polity(&p.runtime_id()))
                .or_else(|| self.sources.authority(id)
                    .and_then(|(p, _)| governments.for_polity(&p.runtime_id())))
            else { return SurveyTechnology::default() };
            while let Some(successor) = self.political_successor(owner) {
                owner = successor;
            }
            owner
        };
        let known = |id| self.technology_known_by(owner, id, self.clock.current_day());
        SurveyTechnology {
            triangulation_mapping: known("triangulation_mapping"),
            machine_tools: known("machine_tools"),
            ac_distribution: known("ac_distribution"),
        }
    }

    /// Called once at the real day boundary, never for market previews or bid simulations.
    pub(super) fn prepare_mineral_shifts(
        &mut self, day: i64, local: &mut BTreeMap<String, LocalInputs>,
    ) -> io::Result<()> {
        let mut remaining_spent = std::mem::take(&mut self.intraday.mineral_labor_spent);
        let centers = &self.administrative_market_book.as_ref().unwrap().resource_centers;
        let before = self.minerals().specie();
        let disruptions = self.dynamic_crises.industry_effects(day);
        let mut discoveries = Vec::new();
        let mut failed_shafts = Vec::new();
        for (id, good, _) in opening().iter() {
            let district = AdminId::from_pixel(id).unwrap();
            let Some(input) = centers.get(&district).and_then(|c| local.get_mut(c)) else { continue };
            let Some(hours) = input.resources.district_budget(district) else { continue };
            let start = *hours;
            if let Some(spent) = remaining_spent.remove(&district) {
                *hours = (*hours - spent).max(0.);
            }
            let mine = self.minerals().get(id, good).unwrap();
            if let Some(at) = mine.winding_failure_day().filter(|&at| day - at == 1) {
                failed_shafts.push((district, good, at));
            }
            if disruptions.strikes(district) || mine.shaft_closed(day) {
                input.hours = (input.hours - (start - *hours)).max(0.);
                if let Some(index) = self.macro_economy.commodity_index(good) {
                    input.resources.bind_mine(district, index, good, mine);
                    input.resources.stop_mine_shift(district, index);
                }
                continue;
            }
            if mine.survey_due() {
                let tech = self.survey_technology(district);
                // A completed and fuelled steam shift can drain the survey face.
                // A blueprint, idle pump, or machinery at another pit cannot.
                let pumped = good == "coal" && self.enterprises.lines.iter().any(|(firm, line)|
                    line.plant.district_id == district && line.state.operating_id() == Some("coal_mine.steam_drainage")
                    && self.enterprises.industry_daily_batches.get(firm).is_some_and(|&n| n > 0));
                if mine.can_survey(tech, *hours, pumped) {
                    let deep = mine.discovered();
                    self.macro_economy.minerals.survey_at_working_pit(id, good, day, tech, hours, pumped)?;
                    discoveries.push((district, good, deep));
                }
            }
            let mine = self.minerals().get(id, good).unwrap();
            if matches!(good, "gold" | "silver") {
                // Eight district hours yield 1 g gold or 20 g silver at opening grade.
                let per_hour = if good == "gold" { 125. } else { 2500. };
                let rate = per_hour / mine.hours_factor();
                let limit = mine.seam_allowance().min((*hours * rate).floor() as u64);
                let depth = mine.working_depth();
                let lot = self.finance.fund_bullion_lift(&mut self.macro_economy, &mut self.ledger,
                    &centers[&district], &format!("bullion-lift:{id}:{good}:{day}"), self.clock.snapshot().total_minutes,
                    depth, rate, limit)?;
                if lot > 0 {
                    self.macro_economy.minerals.extract(id, good, day, lot)?;
                    *hours = (*hours - lot as f64 / rate).max(0.);
                }
            }
            input.hours = (input.hours - (start - *hours)).max(0.);
            if let Some(index) = self.macro_economy.commodity_index(good) {
                input.resources.bind_mine(district, index, good, self.minerals().get(id, good).unwrap());
            }
        }
        let after = self.minerals().specie();
        self.credit_mined_specie(after[0] - before[0], after[1] - before[1])?;
        for (district, good, at) in failed_shafts {
            self.report_closed_shaft(district, good, at, day * super::MINUTES_PER_DAY);
        }
        for (district, good, deep) in discoveries {
            self.report_mineral_discovery(district, good, deep, day * super::MINUTES_PER_DAY);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::formal_bootstrap::WorldBootstrap;
    use crate::resource_layers::contract::{MineralSiteStatus, ViewerScope};

    #[test]
    fn live_mineral_states_expose_depth_seam_and_today_and_hide_undiscovered() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let world = bootstrap.create("united_states_1900").unwrap();
        let debug_rows = world.mineral_site_live_states(&ViewerScope::DebugGlobal);
        let public_rows = world.mineral_site_live_states(&ViewerScope::Public);
        assert!(!debug_rows.is_empty());
        // Undiscovered deposits appear in DebugGlobal but never in Public.
        let undiscovered = debug_rows.iter().find(|r| !r.discovered);
        if let Some(hidden) = undiscovered {
            assert!(!public_rows.iter().any(|r| r.resource_id == hidden.resource_id));
        }
        // Discovered active sites populate seam allowance and day extraction without panic.
        let active = public_rows.iter().find(|r| matches!(r.status, MineralSiteStatus::Active))
            .expect("at least one active discovered deposit");
        assert!(active.seam_allowance_milli > 0);
        assert_eq!(active.extraction_today_milli, Some(0));
        assert!(active.working_depth <= 2);
        // Non-active discovered sites report zero seam allowance.
        for row in public_rows.iter().filter(|r| !matches!(r.status, MineralSiteStatus::Active)) {
            assert_eq!(row.seam_allowance_milli, 0);
        }
    }
}
