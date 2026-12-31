use super::*;

/// Live evidence for admitting a discretionary execution. A funded contract
/// or a consignment already on the road takes precedence over a later review.
#[derive(Clone,Copy,PartialEq,Eq)]
pub(super) enum Need { Open, Covered, Absent }

impl InitialWorld {
    /// Only a delivery against this request postpones the demand review.
    /// Construction and equipment have their own contracts and slots. A
    /// frozen machine order cannot keep an unrelated shift invoice alive.
    pub(super) fn active_supply_commitment(&self,id:&str,key:&str)->bool {
        if self.armies().get(id).is_some() {
            return self.in_transit_army_milli(id,key)>0;
        }
        matches!(key,"small_arms"|"ammunition") && self.arms_inbound(id,key)>0
    }

    // A daily issue is spent on the day it reaches the unit. A later issue
    // cannot feed yesterday's troops. Wait for signed freight and durable
    // replacements, but close an unmet field issue on its actual receipt.
    pub(super) fn field_shortfall(&self, r: &ResultRow, day: i64) -> Option<String> {
        if r.phase != AllocationPhase::Waiting { return None; }
        let army = self.armies().get(&r.org)?;
        let book = &self.org_registry.allocation;
        let issue = book.policy(&r.org, &r.item)?.last.as_ref()?;
        if issue.day != day || issue.spent >= issue.gap { return None; }
        if let Some(&goal) = army.equipment_targets().get(&r.item) {
            let owned = army.ordnance.equipment_milli.get(&r.item).copied().unwrap_or(0);
            if owned < book.target(&r.org, &r.item).limit(goal) { return None; }
        }
        let amount = |value: i64| self.allocation_quantity(&r.item, i128::from(value));
        Some(format!("当日实发 {}，短发 {}，缺额不转入次日", amount(issue.spent),
            amount(issue.gap - issue.spent)))
    }

    pub(super) fn execution_need(&self,row:&Org,key:&str) -> Need {
        use Need::*;
        let id=row.id().as_str();
        let day=self.clock.current_day();
        let book=&self.org_registry.allocation;
        if key.starts_with("reship:") {
            return if self.organization_operating(id) && self.fresh_equipment_request(id,key) {Open} else {Absent};
        }
        let compare=|target,stock| if target<=0 {Absent} else if target<=stock {Covered} else {Open};
        if key=="engineering_class" {
            return if row.kind().is_government() && self.technology_known_by(id,"public_higher_education",day)
                && self.higher_education_site(id) {Open} else {Absent};
        }
        if self.civic_payer(row) {
            if key == "rations" && row.kind() == Kind::CentralGovernment {
                return if self.ration_demand(id) { Open } else { Absent };
            }
            if row.kind().is_government() && matches!(key,"paper"|"small_arms"|"ammunition"|"machinery") {
                if key=="machinery" && self.active_opponent(id).is_none() {return Absent;}
                if self.arms_inbound(id,key)>0 {return Open;}
                return compare(self.public_store_target(id,"",key),self.public_stores(id,key));
            }
            return if matches!(key,"housing"|"services") && self.ledger.default_account(id).is_some()
                && self.has_civic_work(id,key) {Open} else {Absent};
        }
        if row.kind()==Kind::MilitaryUnit {
            let Some(a)=self.armies().get(id) else { return Absent };
            if self.in_transit_army_milli(id,key)>0 { return Open; }
            if !self.army_supplied_by_home(a) { return Absent; }
            let daily = if key=="preserved_food" {
                (a.strength.saturating_add(a.condition.wounded) as i64).saturating_mul(self.staple_weight_target())
            } else { self.current_army_demand(id).get(key).copied().unwrap_or_default() };
            let target = book.target(id,key);
            let equipment=a.equipment_targets().get(key).copied().unwrap_or(0);
            let stock=a.ordnance.equipment_milli.get(key).copied().unwrap_or(0);
            return compare(target.limit(daily)+target.limit(equipment),
                stock.min(target.limit(equipment)).saturating_add(self.unissued_army_freight_milli(id,key)));
        }
        if key=="office" || key=="activity" {
            if !self.paper_eligible(id) || self.organization_fund(id).is_none() { return Absent; }
            let (target,issued,_)=self.association_paper_need(id,key,day);
            return compare(target,issued);
        }
        if matches!(key,"working_credit"|"investment_credit") {
            let request=book.policy(id,key).and_then(|p|p.last.as_ref());
            return if request.is_some_and(|q| q.gap>q.spent && day-q.day<=7) {Open} else {Absent};
        }
        if let Some(good)=key.strip_prefix("trade:") {
            return if self.has_consignment_demand(id,good) {Open} else {Absent};
        }
        let mut overdue=false;
        for (firm,installed) in self.operated_plants(id) {
            let Some(plant)=self.funded_site_base(firm) else {continue;};
            if let Some(w)=self.enterprises.industry_wear.get(firm).filter(|_|key=="upkeep") {
                if installed<=0 || self.maintenance_principal(plant).is_none_or(|(org,_)|org!=id) {continue;}
                if w.outstanding(book.target(id,key))>0 {return Open;}
                overdue|=w.outstanding(Satisfaction::Full)>0;
            }
            if key=="consumables" && self.enterprises.industry_daily_batches.get(firm)
                .is_some_and(|&n|n.saturating_mul(plant.workers_per_batch)>=40) {return Open;}
            if key=="production" {
                if self.production_method(firm).is_some_and(|m|m.retrofit().is_some()) {return Open;}
                let crisis=self.dynamic_crises.industry_effects(day);
                if self.industrial_opportunity(plant,&crisis).is_some_and(|q|q.gap>0.
                    || self.supply_mandate(plant,id,&q.center).is_some()) {return Open;}
            }
        }
        if overdue {Covered} else {Absent}
    }
}
