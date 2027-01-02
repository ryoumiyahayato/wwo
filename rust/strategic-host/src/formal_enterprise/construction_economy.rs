//! Construction owns paid time and commissioning; the ordinary industrial
//! settlement owns staffing, inputs, wages and finished products.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_enterprise::IndustrialPlant};
use crate::formal_bootstrap::organization_registration::Organization;
use crate::formal_bootstrap::production_methods::CommissionStatus;

#[path = "construction_materials.rs"]
mod construction_materials;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConstructionEconomy {
    pub(crate) place: String,
    pub(crate) plant: IndustrialPlant,
    payment_id: String,
    payer: String,
    contractor: String,
    kind: String,
    contract_minute: i64,
    cost: i64,
    building_minutes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    work_method: Option<WorkMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settled: Option<SettledConstruction>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SettledConstruction {
    delivery: Option<i64>,
    materials_paid: Vec<i64>,
}

// None is the original hand-built contract and retains its wire representation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
enum WorkMethod { PoweredHoist, EquippedBay, EquippedHoist }

impl WorkMethod {
    fn hoisted(self) -> bool { matches!(self, Self::PoweredHoist | Self::EquippedHoist) }
    fn equipped(self) -> bool { matches!(self, Self::EquippedBay | Self::EquippedHoist) }
}

fn build_minutes(area: u32, method: Option<WorkMethod>) -> i64 {
    let shifts = match method {
        None | Some(WorkMethod::EquippedBay) => area.div_ceil(36),
        Some(WorkMethod::PoweredHoist | WorkMethod::EquippedHoist) => 1 + area.div_ceil(72),
    };
    i64::from(shifts) * MINUTES_PER_DAY
}

impl ConstructionStart {
    // Keep the selected recipe stable through save/load and later price changes.
    pub(in crate::formal_bootstrap) fn capital_recipe(&self) -> Option<&str> {
        self.id.strip_prefix("construction:ai_capital_")?.split_once("--").map(|p| p.0)
    }
}

impl ConstructionRecord {
    fn commissioned_minute(&self) -> Option<i64> {
        self.transitions.iter().find(|t| t.phase == ConstructionPhase::Completed).map(|t| t.minute)
    }

    fn building_minutes(&self, from: i64, through: i64) -> i64 {
        self.transitions.iter().enumerate().filter(|(_, t)| t.phase == ConstructionPhase::Building)
            .map(|(i, t)| {
                let end = self.transitions.get(i + 1).map_or(through, |next| next.minute.min(through));
                end.saturating_sub(t.minute.max(from)).max(0)
            }).fold(0_i64, i64::saturating_add)
    }
}

impl ConstructionBook {
    pub(crate) fn registered_plants(&self) -> impl Iterator<Item = &IndustrialPlant> {
        self.0.values().filter(|record| record.commissioned_minute().is_some()).filter_map(|record| {
            record.economy.as_ref().map(|e| &e.plant)
        })
    }

    pub(crate) fn plant(&self, firm: &str) -> Option<&IndustrialPlant> {
        let key = firm.strip_prefix("firm:construction_")?;
        let record = self.0.get(&format!("construction:{key}"))?;
        record.commissioned_minute()?;
        record.economy.as_ref().map(|e| &e.plant)
    }

    pub(crate) fn removed(&self, firm: &str) -> bool {
        firm.strip_prefix("firm:construction_").and_then(|key| self.0.get(&format!("construction:{key}")))
            .is_some_and(|r| r.phase() == ConstructionPhase::Removed)
    }

    pub(crate) fn sponsor(&self, organization: &str) -> Option<&str> {
        let key = organization.strip_prefix("organization:construction_")?;
        let record = self.0.get(&format!("construction:{key}"))?;
        record.commissioned_minute()?;
        record.economy.as_ref()?;
        Some(&record.project.organization)
    }
}

impl InitialWorld {
    fn construction_plant(&self, project: &ConstructionStart, require_still: bool,
        require_generator: bool) -> io::Result<(String, IndustrialPlant)> {
        let org = self.organization(&project.organization).ok_or_else(|| invalid("unknown construction sponsor"))?;
        let mut places = self.ai_calendar.sites.places.iter().filter(|(_, city)| **city == project.parcel.city_id);
        let place = places.next().filter(|_| places.next().is_none())
            .map(|(place, _)| place).ok_or_else(|| invalid("industrial parcel lacks a unique formal destination"))?;
        let district = self.character_location_at(place).admin_id
            .ok_or_else(|| invalid("construction destination has no administrative district"))?;
        let polity = self.market_unit_at(place).ok_or_else(|| invalid("construction destination has no market"))?;
        let pool = self.residence_unit_at(place).ok_or_else(|| invalid("construction destination has no labor pool"))?;
        let (_, region) = self.district_identity(district)?;
        // A new plant may also reuse a vacant parcel in the sponsor's own city.
        if project.kind == ConstructionKind::Expansion && place != &org.place {
            return Err(invalid("an expansion must be at the sponsor's existing site"));
        }
        // A merchant can commission a processor for goods in its existing trade.
        // Extraction is excluded: buying a building cannot create a resource deposit.
        let selected = project.capital_recipe();
        let goods = match (selected, self.organization_directory.core_goods.get(&org.id)) {
            (None, Some(&n)) => &org.goods[..n],
            _ => &org.goods[..],
        };
        let recipe = crate::formal_population::workforce::production_recipes().iter()
            // Stills and generators still require a specified capital project.
            .filter(|r| !require_still || selected.is_some() || r.recipe_id != "oil_refinery")
            .filter(|r| !require_generator || selected.is_some() || r.recipe_id != "thermal_power")
            .filter(|r| selected.is_none_or(|id| r.recipe_id == id && org.is_merchant()
                && crate::tech_pm::catalog().method(id).is_ok()))
            .filter(|r| !r.inputs.is_empty() && r.outputs.iter().any(|g| goods.contains(&g.commodity_id)))
            .min_by_key(|r| &r.recipe_id).ok_or_else(|| invalid("enterprise has no supported processing recipe"))?;
        let key = project.id.strip_prefix("construction:").filter(|s| crate::formal_bootstrap::local_id(s))
            .ok_or_else(|| invalid("invalid construction plant identity"))?;
        let name = format!("{}生产车间", org.name);
        let plant = IndustrialPlant::construction_plant(key, &name, polity, &region, district, pool,
            &recipe.recipe_id, project.footprint_m2)?;
        if plant.inputs.keys().chain(plant.outputs.keys()).any(|good| self.macro_economy.commodity_index(good).is_none()) {
            return Err(invalid("construction recipe is outside the formal market catalogue"));
        }
        Ok((place.clone(), plant))
    }

    pub(in crate::formal_bootstrap) fn prepare_construction_economy(&self, project: &ConstructionStart,
        government: Option<&str>) -> io::Result<ConstructionEconomy> {
        let economy = self.current_construction_terms(project, government)?;
        // The investor commissions the new plant even when a treasury pays.
        // A former operator cannot sign using its buyer's knowledge or wallet.
        if !self.can_commission_method(&project.organization, &economy.plant, &economy.plant.recipe) {
            return Err(invalid("建设企业未获拟建生产工艺授权"));
        }
        Ok(economy)
    }

    fn current_construction_terms(&self, project: &ConstructionStart,
        government: Option<&str>) -> io::Result<ConstructionEconomy> {
        self.construction_terms(project, government, self.economic_opening.industry_registered_stills(),
            self.economic_opening.industry_power_equipment())
    }

    // Read-only review of a specific capital bill. Never expose an unsigned contract.
    pub(in crate::formal_bootstrap) fn private_factory_status(&self, project: &ConstructionStart,
        place: &str) -> CommissionStatus {
        if !valid_project_id(&project.id) || self.construction_enterprise(&project.organization).is_none()
            || self.enterprises.construction.0.contains_key(&project.id) {
            return CommissionStatus::Ineligible;
        }
        let Ok(economy) = self.current_construction_terms(project, None) else {
            return CommissionStatus::Ineligible;
        };
        if economy.place != place || project.capital_recipe() != Some(economy.plant.recipe.as_str()) {
            return CommissionStatus::Ineligible;
        }
        self.commission_status(&project.organization, &economy.plant, &economy.plant.recipe)
    }

    fn construction_terms(&self, project: &ConstructionStart,
        government: Option<&str>, require_still: bool, require_generator: bool) -> io::Result<ConstructionEconomy> {
        let (place, plant) = self.construction_plant(project, require_still, require_generator)?;
        let market = &self.macro_economy.markets()[&plant.polity].id;
        let payer = match government {
            Some(owner) => self.ledger.default_account(owner)
                .filter(|a| a.account_id == format!("account:treasury:{owner}")).map(|a| a.account_id),
            None => self.organization(&project.organization).and_then(|o| o.account.as_deref()),
        }.ok_or_else(|| invalid("construction requires a registered payer"))?;
        let equipped = project.capital_recipe().is_none()
            && self.economic_opening.requires_process_equipment(&plant.recipe);
        let work_method = self.construction_work_method(project, &place, equipped);
        Ok(ConstructionEconomy {
            settled: None, work_method, place, plant, payment_id: project.id.clone(), payer: payer.into(),
            contractor: format!("account:market_receipts:{market}"),
            kind: if government.is_some() { "public_construction" } else { "capital_equipment" }.into(),
            contract_minute: self.clock.snapshot().total_minutes,
            // Simulation assumptions: one centime/m² for the work, plus spot materials.
            cost: i64::from(project.footprint_m2),
            building_minutes: build_minutes(project.footprint_m2, work_method),
        })
    }

    // A treasury grant to the sponsor and payment to the contractor are
    // separate transfers on early contracts. Only the latter survives close.
    pub(in crate::formal_bootstrap) fn construction_funding<'a>(&'a self, record: &ConstructionRecord)
        -> Option<(&'a str, bool, Option<&'a str>)> {
        let e = record.economy.as_ref()?;
        if !self.construction_paid(record) { return None; }
        let payer = self.ledger.registered_account_owner(&e.payer)?;
        let id = &record.project.id;
        let grant = if e.payment_id == *id { None } else {
            self.ledger.payment_party(id, true).filter(|owner| self.ledger.default_account(owner)
                .is_some_and(|a| a.account_id == format!("account:treasury:{owner}")
                    && self.ledger.has_payment(id, a.account_id, &e.payer, e.cost, "public_construction", id)))
        };
        let public = e.kind == "public_construction" && e.payer == format!("account:treasury:{payer}");
        Some((payer, public, grant))
    }

    fn construction_paid(&self, record: &ConstructionRecord) -> bool {
        record.economy.as_ref().is_some_and(|e| e.settled.is_some()
            && self.ledger.before_window(e.contract_minute) && self.ledger.payment(&e.payment_id).is_none()
            || self.ledger.has_payment(&e.payment_id, &e.payer,
            &e.contractor, e.cost, &e.kind, &record.project.id)
            && self.ledger.payment_minute(&e.payment_id) == Some(e.contract_minute))
    }

    pub(super) fn construction_ready(&self, record: &ConstructionRecord, minute: i64) -> bool {
        record.economy.as_ref().is_some_and(|e| self.construction_paid(record)
            && self.delivery_minute(&record.project).is_some_and(|delivery|
                record.building_minutes(delivery.max(e.contract_minute), minute) >= e.building_minutes))
    }

    // A pre-materials contract keeps its capital receipt. Work can only accrue
    // from the date the outstanding order is actually supplied.
    fn supply_legacy_construction(&mut self) -> io::Result<()> {
        let pending: Vec<_> = self.construction_records().filter(|r| r.phase() == ConstructionPhase::Building
            && (r.economy.is_some() || r.project.id.starts_with("construction:ai_") && self.ledger.payment(&r.project.id).is_some())
            && !self.has_construction_batch(&r.project)).map(|r| r.project.clone()).collect();
        for project in pending {
            let mut charge_work = false;
            let economy = match &self.enterprises.construction.0[&project.id].economy {
                Some(e) => e.clone(),
                None => {
                    // A prior signed contract needs its original terms, not a new application.
                    let Ok(mut e) = self.construction_terms(&project, None, false, false) else { continue };
                    // The original contract predates the hoist option.
                    e.work_method = None;
                    e.building_minutes = build_minutes(project.footprint_m2, None);
                    if self.ledger.has_payment(&project.id, &e.payer, &e.contractor, e.cost, &e.kind, &project.id) {
                        e.contract_minute = self.ledger.payment_minute(&project.id).unwrap();
                    } else {
                        // The earliest public orders only transferred a subsidy to the sponsor.
                        if !self.ledger.treasuries().any(|gov| self.ledger.default_account(gov).is_some_and(|a|
                            self.ledger.has_payment(&project.id, a.account_id, &e.payer, e.cost, "public_construction", &project.id)))
                        { continue; }
                        e.payment_id = format!("construction-capital:{}", project.id);
                        charge_work = true;
                    }
                    e
                }
            };
            match self.pay_construction(&project, &economy, charge_work) {
                Ok(()) => self.enterprises.construction.0.get_mut(&project.id).unwrap().economy = Some(economy),
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => continue,
                Err(err) => return Err(err),
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn advance_enterprise_construction_day(&mut self) -> io::Result<()> {
        self.supply_legacy_construction()?;
        let minute = self.clock.snapshot().total_minutes;
        let due: Vec<_> = self.construction_records().filter(|r| r.phase() == ConstructionPhase::Building
            && self.construction_ready(r, minute)).map(|r| r.project.id.clone()).collect();
        for id in due {
            let record = &self.enterprises.construction.0[&id];
            let economy = record.economy.as_ref().unwrap();
            if self.administration().get(economy.plant.district_id).is_some_and(|s| s.contested) { continue; }
            let sponsor = record.project.organization.clone();
            if !self.organization_operating(&sponsor) { continue; }
            self.change_organization_construction(&sponsor, &id, ConstructionPhase::Building, ConstructionPhase::Completed)?;
        }
        Ok(())
    }

    fn constructed_organization(&self, record: &ConstructionRecord, economy: &ConstructionEconomy) -> io::Result<Organization> {
        let sponsor = self.organization(&record.project.organization).ok_or_else(|| invalid("missing factory sponsor"))?;
        let mut organization = Organization::runtime_factory(&economy.plant, &economy.place, sponsor);
        organization.basis = match self.construction_funding(record) {
            Some((_, true, None)) => "已竣工的生产车间，建设费由国库直接支付",
            Some((payer, false, grant)) if payer == record.enterprise_id && economy.kind == "capital_equipment" => match grant {
                Some(_) => "已竣工的生产车间，企业获政府补助后支付建设费",
                None if economy.payment_id == record.project.id => "已竣工的生产车间，建设费由企业承担",
                // A separate grant receipt may have left the ledger window.
                None => "已竣工的生产车间，企业支付建设费，补助情况不详",
            },
            _ => organization.basis,
        };
        Ok(organization)
    }

    pub(super) fn commission_constructed_enterprise(&mut self, id: &str) -> io::Result<()> {
        let record = &self.enterprises.construction.0[id];
        let economy = record.economy.as_ref().expect("economic construction");
        let organization = self.constructed_organization(record, economy)?;
        if self.organization(&organization.id).is_some() {
            return Err(invalid("construction factory has already been commissioned"));
        }
        self.ledger.open_firm(&economy.plant.firm(), &economy.plant.account(), 0)?;
        crate::formal_enterprise::Line::register(&mut self.enterprises.lines, &economy.plant)?;
        self.register_civil_org(&organization)?;
        self.runtime_organizations.insert(organization.id.clone(), organization);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_construction_method_technology(&self) -> io::Result<()> {
        // Called after organization research is restored, not before.
        for record in self.construction_records() {
            let Some(e) = &record.economy else { continue };
            let sponsor = &record.project.organization;
            if e.work_method.is_some_and(WorkMethod::hoisted)
                && !self.technology_known_by(sponsor, "machine_tools", e.contract_minute / MINUTES_PER_DAY) {
                return Err(invalid("hoisted construction lacks the sponsor's process knowledge"));
            }
            if self.economic_opening.requires_process_equipment(&e.plant.recipe) {
                // The original sponsor signed even when the treasury paid.
                // A later transfer of the plant does not transfer that signature.
                let mut start = crate::formal_clock::GameClock::default();
                start.advance_minutes(e.contract_minute)?;
                let method = crate::tech_pm::catalog().method(&e.plant.recipe)?;
                if !method.unlocked(start, |tech| self.site_pm_known_on(sponsor,
                    &e.plant.polity, &e.plant.recipe, tech, start.current_day())) {
                    return Err(invalid("construction sponsor lacked process authority at signing"));
                }
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn restore_constructed_enterprises(&mut self, credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit) -> io::Result<()> {
        for record in self.enterprises.construction.0.values() {
            self.validate_construction_delivery(record)?;
            let Some(e) = &record.economy else { continue };
            // Keep the signed line eligible when replaying a legacy selection.
            // Filtering out other recipes cannot displace the original minimum.
            let require_still = self.economic_opening.industry_registered_stills()
                && e.plant.recipe != "oil_refinery";
            let require_generator = self.economic_opening.industry_power_equipment()
                && !matches!(e.plant.recipe.as_str(), "thermal_power" | "oil_refinery");
            let (place, expected) = self.construction_plant(&record.project, require_still, require_generator)?;
            if place != e.place || expected != e.plant || e.cost != i64::from(record.project.footprint_m2)
                || e.building_minutes != build_minutes(record.project.footprint_m2, e.work_method)
                || e.work_method.is_some_and(WorkMethod::hoisted) && record.project.footprint_m2 < 144
                || e.contract_minute < record.transitions.first().map_or(i64::MAX, |t| t.minute)
                || e.contract_minute > self.clock.snapshot().total_minutes || !self.construction_paid(record)
                || !matches!(e.kind.as_str(), "capital_equipment" | "public_construction")
                || e.contractor != format!("account:market_receipts:{}", self.macro_economy.markets()[&e.plant.polity].id)
            {
                return Err(invalid("invalid paid construction recipe, funding or schedule"));
            }
            if let Some(completed) = record.commissioned_minute() {
                if !(0..=self.clock.snapshot().total_minutes).contains(&completed)
                    // Keep already commissioned historical factories. New completions
                    // always require delivery through construction_ready.
                    || record.building_minutes(self.delivery_minute(&record.project).unwrap_or(e.contract_minute), completed)
                        < e.building_minutes
                    || self.ledger.default_account(&e.plant.firm()).is_none_or(|a| a.account_id != e.plant.account())
                    || self.enterprises.industry_batches.as_ref().and_then(|r| r.get(&e.plant.firm())).is_some_and(|&n|
                        !self.valid_runtime_factory_output(credit, &e.plant, completed / MINUTES_PER_DAY, n))
                {
                    return Err(invalid("commissioned construction lacks completed work, account or valid production"));
                }
                let organization = self.constructed_organization(record, e)?;
                if self.runtime_organizations.insert(organization.id.clone(), organization).is_some() {
                    return Err(invalid("duplicate commissioned factory organization"));
                }
            }
        }
        Ok(())
    }
}
