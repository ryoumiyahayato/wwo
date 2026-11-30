//! Construction owns paid time and commissioning; the ordinary industrial
//! settlement owns staffing, inputs, wages and finished products.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_enterprise::IndustrialPlant};
use crate::formal_bootstrap::organization_registration::Organization;

#[derive(Debug, Deserialize, Serialize)]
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
    /// A sponsor may commission the processors for goods it actually trades.
    /// Enumerate these stable catalogue identities; extraction still requires
    /// its own registered resource rights and is never a building side effect.
    pub(in crate::formal_bootstrap) fn construction_recipe_ids(&self, organization: &str) -> Vec<String> {
        let Some(org) = self.organization(organization) else { return Vec::new() };
        let mut recipes: Vec<_> = crate::formal_population::workforce::production_recipes().iter()
            .filter(|r| !r.inputs.is_empty() && r.outputs.iter().any(|g| org.goods.contains(&g.commodity_id)))
            .map(|r| r.recipe_id.clone()).collect();
        recipes.sort();
        recipes
    }

    fn construction_plant(&self, project: &ConstructionStart, recipe_id: Option<&str>) -> io::Result<(String, IndustrialPlant)> {
        let org = self.organization(&project.organization).ok_or_else(|| invalid("unknown construction sponsor"))?;
        let mut places = self.ai_calendar.sites.places.iter().filter(|(_, city)| **city == project.parcel.city_id);
        let place = places.next().filter(|_| places.next().is_none())
            .map(|(place, _)| place).ok_or_else(|| invalid("industrial parcel lacks a unique formal destination"))?;
        let district = self.character_location_at(place).admin_id
            .ok_or_else(|| invalid("construction destination has no administrative district"))?;
        let polity = self.market_unit_at(place).ok_or_else(|| invalid("construction destination has no market"))?;
        let pool = self.residence_unit_at(place).ok_or_else(|| invalid("construction destination has no labor pool"))?;
        let (_, region) = self.district_identity(district)?;
        if (project.kind == ConstructionKind::Expansion) != (place == &org.place) {
            return Err(invalid("construction kind differs from its destination"));
        }
        // A merchant can commission a processor for goods in its existing trade.
        // Extraction is excluded: buying a building cannot create a resource deposit.
        let supported = self.construction_recipe_ids(&project.organization);
        let selected = recipe_id.or_else(|| supported.first().map(String::as_str))
            .filter(|id| supported.iter().any(|candidate| candidate.as_str() == *id))
            .ok_or_else(|| invalid("enterprise has no supported processing recipe"))?;
        let recipe = crate::formal_population::workforce::production_recipes().iter()
            .find(|r| r.recipe_id == selected).ok_or_else(|| invalid("unknown construction processing recipe"))?;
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
        payer: &str, contractor: &str, cost: i64, public: bool) -> io::Result<ConstructionEconomy> {
        let (place, plant) = self.construction_plant(project, None)?;
        let market = &self.macro_economy.markets()[&plant.polity].id;
        if cost != i64::from(project.footprint_m2) || cost <= 0
            || contractor != format!("account:market_receipts:{market}")
        {
            return Err(invalid("construction must pay its quoted capital to the destination supplier"));
        }
        Ok(ConstructionEconomy {
            place, plant, payment_id: project.id.clone(), payer: payer.into(), contractor: contractor.into(),
            kind: if public { "public_construction" } else { "capital_equipment" }.into(),
            contract_minute: self.clock.snapshot().total_minutes, cost,
            // Existing budget: one centime/m². Construction speed is an explicit
            // simulation assumption: 36 m² per complete day of active building.
            building_minutes: i64::from(project.footprint_m2.div_ceil(36)) * MINUTES_PER_DAY,
        })
    }

    pub(in crate::formal_bootstrap) fn prepare_construction_economy_for_recipe(&self,
        project: &ConstructionStart, payer: &str, contractor: &str, cost: i64,
        public: bool, recipe: &str) -> io::Result<ConstructionEconomy>
    {
        // Reuse the existing payment and work-duration validation unchanged.
        // This remains a pure quote; no plant, account or capital is registered.
        let mut economy = self.prepare_construction_economy(project, payer, contractor, cost, public)?;
        let (place, plant) = self.construction_plant(project, Some(recipe))?;
        economy.place = place;
        economy.plant = plant;
        Ok(economy)
    }

    pub(in crate::formal_bootstrap) fn fund_construction_economy(&mut self, id: &str, economy: ConstructionEconomy) {
        self.enterprises.construction.0.get_mut(id).expect("registered paid construction").economy = Some(economy);
    }

    fn construction_paid(&self, record: &ConstructionRecord) -> bool {
        record.economy.as_ref().is_some_and(|e| self.ledger.has_payment(&e.payment_id, &e.payer,
            &e.contractor, e.cost, &e.kind, &record.project.id)
            && self.ledger.payment_minute(&e.payment_id) == Some(e.contract_minute))
    }

    pub(super) fn construction_ready(&self, record: &ConstructionRecord, minute: i64) -> bool {
        record.economy.as_ref().is_some_and(|e| self.construction_paid(record)
            && record.building_minutes(e.contract_minute, minute) >= e.building_minutes)
    }

    fn enroll_legacy_ai_construction(&mut self) -> io::Result<()> {
        let pending: Vec<_> = self.construction_records().filter(|r| r.economy.is_none()
            && r.project.id.starts_with("construction:ai_") && r.phase() == ConstructionPhase::Building
            && self.ledger.payment(&r.project.id).is_some()).map(|r| r.project.clone()).collect();
        for project in pending {
            let Ok((_, plant)) = self.construction_plant(&project, None) else { continue };
            let org = self.organization(&project.organization).expect("registered construction sponsor");
            let payer = org.account.clone().expect("registered enterprise account");
            let sponsor_firm = org.firm.clone().expect("registered enterprise");
            let market = self.macro_economy.markets()[&plant.polity].id.clone();
            let contractor = format!("account:market_receipts:{market}");
            let cost = i64::from(project.footprint_m2);
            let mut economy = self.prepare_construction_economy(&project, &payer, &contractor, cost, false)?;
            if self.ledger.has_payment(&project.id, &payer, &contractor, cost, "capital_equipment", &project.id) {
                economy.contract_minute = self.ledger.payment_minute(&project.id).unwrap();
            } else {
                // Old public orders paid a subsidy into the sponsor's account.
                // Spend that real balance before any building time can count.
                let subsidy = self.ledger.treasuries().any(|gov| self.ledger.default_account(gov).is_some_and(|a|
                    self.ledger.has_payment(&project.id, a.account_id, &payer, cost, "public_construction", &project.id)));
                if !subsidy || self.ledger.default_account(&sponsor_firm).is_none_or(|a| a.available < cost) { continue; }
                self.ledger.ensure_market_seller(&market)?;
                economy.payment_id = format!("construction-capital:{}", project.id);
                self.ledger.transfer(&economy.payment_id, &payer, &contractor, cost, economy.contract_minute,
                    "capital_equipment", &project.id)?;
            }
            self.fund_construction_economy(&project.id, economy);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn advance_enterprise_construction_day(&mut self) -> io::Result<()> {
        self.enroll_legacy_ai_construction()?;
        let minute = self.clock.snapshot().total_minutes;
        let due: Vec<_> = self.construction_records().filter(|r| r.phase() == ConstructionPhase::Building
            && self.construction_ready(r, minute)).map(|r| r.project.id.clone()).collect();
        for id in due {
            let record = &self.enterprises.construction.0[&id];
            let economy = record.economy.as_ref().unwrap();
            if self.administration().get(economy.plant.district_id).is_some_and(|s| s.contested) { continue; }
            let sponsor = self.organization(&record.project.organization).expect("construction sponsor");
            let Some(actor) = sponsor.principal().filter(|actor| self.organization_can_manage(&sponsor.id, actor))
                .map(str::to_owned) else { continue };
            self.change_enterprise_construction(&actor, &id, ConstructionPhase::Building, ConstructionPhase::Completed)?;
        }
        Ok(())
    }

    pub(super) fn commission_constructed_enterprise(&mut self, id: &str) -> io::Result<()> {
        let record = &self.enterprises.construction.0[id];
        let economy = record.economy.as_ref().expect("economic construction");
        let sponsor = self.organization(&record.project.organization).ok_or_else(|| invalid("missing factory sponsor"))?;
        let organization = Organization::runtime_factory(&economy.plant, &economy.place, sponsor);
        if self.organization(&organization.id).is_some() {
            return Err(invalid("construction factory has already been commissioned"));
        }
        self.ledger.open_firm(&economy.plant.firm(), &economy.plant.account(), 0)?;
        self.runtime_organizations.insert(organization.id.clone(), organization);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn restore_constructed_enterprises(&mut self) -> io::Result<()> {
        for record in self.enterprises.construction.0.values() {
            let Some(e) = &record.economy else { continue };
            // The paid contract owns its chosen recipe. Revalidate that recipe's
            // catalogue, sponsor, place, scale and exact inputs; never reselect
            // a different processor merely because today's prices changed.
            let (place, expected) = self.construction_plant(&record.project, Some(&e.plant.recipe))?;
            if place != e.place || expected != e.plant || e.cost != i64::from(record.project.footprint_m2)
                || e.building_minutes != i64::from(record.project.footprint_m2.div_ceil(36)) * MINUTES_PER_DAY
                || e.contract_minute < record.transitions.first().map_or(i64::MAX, |t| t.minute)
                || e.contract_minute > self.clock.snapshot().total_minutes || !self.construction_paid(record)
                || !matches!(e.kind.as_str(), "capital_equipment" | "public_construction")
                || e.contractor != format!("account:market_receipts:{}", self.macro_economy.markets()[&e.plant.polity].id)
            {
                return Err(invalid("invalid paid construction recipe, funding or schedule"));
            }
            if let Some(completed) = record.commissioned_minute() {
                if !(0..=self.clock.snapshot().total_minutes).contains(&completed)
                    || !self.construction_ready(record, completed)
                    || self.ledger.default_account(&e.plant.firm()).is_none_or(|a| a.account_id != e.plant.account())
                    || self.enterprises.industry_batches.as_ref().and_then(|r| r.get(&e.plant.firm())).is_some_and(|&n|
                        n > (self.clock.current_day() - completed / MINUTES_PER_DAY).saturating_mul(e.plant.daily_capacity))
                {
                    return Err(invalid("commissioned construction lacks completed work, account or valid production"));
                }
                let sponsor = self.organization(&record.project.organization).ok_or_else(|| invalid("missing factory sponsor"))?;
                let organization = Organization::runtime_factory(&e.plant, &e.place, sponsor);
                if self.runtime_organizations.insert(organization.id.clone(), organization).is_some() {
                    return Err(invalid("duplicate commissioned factory organization"));
                }
            }
        }
        Ok(())
    }
}
