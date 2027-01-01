//! Physical wear is attached to the plant. Installed capital, collateral and
//! the operator's borrowing history remain in the existing registers.
use super::{invalid, InitialWorld};
use crate::{
    formal_bootstrap::allocation::Satisfaction,
    formal_clock::{GameClock, MINUTES_PER_DAY},
    formal_enterprise::IndustrialPlant,
    formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    formal_macro::{LocalInputs, MacroEconomy, StopReason},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[path="asset_depreciation/alloy.rs"]
pub(in crate::formal_bootstrap) mod alloy;
#[path="asset_depreciation/refining.rs"]
pub(in crate::formal_bootstrap) mod refining;
#[path="asset_depreciation/freezing.rs"]
pub(in crate::formal_bootstrap) mod freezing;
#[path="asset_depreciation/sampling.rs"]
pub(in crate::formal_bootstrap) mod sampling;

// Simulation parameters. A line is one installed batch/day. Service consumes
// these milli-units per line every 28 days with actual output, regardless of profit.
const SERVICE_DAYS: i64 = 28;
pub(in crate::formal_bootstrap) const UPKEEP: [(&str, i64); 4] = [("coal", 50), ("pig_iron", 10), ("lumber", 20), ("steel", 10)];
const FULL_BP: i64 = 10_000;
const MAX_LOSS_BP: i64 = 4_500;
const OVERDUE_WEAR_BP: i64 = 25;
const REPAIR_BP: i64 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AssetWear {
    operating_days: i64,
    // Freeze the quantity at maturity. A subsequent expansion cannot enlarge old bills.
    overdue_lines: i64,
    // The next service maturity starts a new review. Until then, retries
    // may fill the unspent authorization but cannot apply the ratio again.
    #[serde(default)]
    repaired_in_cycle:i64,
    loss_bp: i64,
    lost_batch_remainder: i64,
}

impl AssetWear {
    pub(in crate::formal_bootstrap) fn service_due(&self,installed:i64,target:Satisfaction)->i64 {
        let authorized=if self.operating_days+1>=SERVICE_DAYS {
            target.limit(self.overdue_lines.saturating_add(installed))
        } else { self.outstanding(target) };
        authorized.min(installed)
    }

    pub(in crate::formal_bootstrap) fn outstanding(&self,target:Satisfaction)->i64 {
        (target.limit(self.overdue_lines.saturating_add(self.repaired_in_cycle))
            - self.repaired_in_cycle).max(0)
    }
    pub(crate) fn valid(&self, max_days: i64, peak: i64) -> bool {
        (0..SERVICE_DAYS).contains(&self.operating_days)
            && self.operating_days <= max_days
            && (0..=MAX_LOSS_BP).contains(&self.loss_bp)
            && (0..FULL_BP).contains(&self.lost_batch_remainder)
            && (self.loss_bp > 0 || (self.lost_batch_remainder == 0 && self.overdue_lines == 0))
            && self.loss_bp <= (max_days + 1 - SERVICE_DAYS).max(0) * OVERDUE_WEAR_BP
            && self.repaired_in_cycle>=0 && self.overdue_lines>=0
            && (self.overdue_lines>0 || self.repaired_in_cycle==0)
            && self.overdue_lines.checked_add(self.repaired_in_cycle).is_some_and(|n|
                n<=((max_days - self.operating_days) / SERVICE_DAYS).saturating_mul(peak))
    }

    // Whole batches only. Carry fractional downtime so even a single-line
    // workshop loses shifts in proportion to wear without permanently closing.
    pub(in crate::formal_bootstrap) fn shift_limit(&mut self, installed: i64) -> i64 {
        let lost = self.lost_batch_remainder + installed * self.loss_bp;
        self.lost_batch_remainder = lost % FULL_BP;
        installed - lost / FULL_BP
    }

    fn recover(&mut self) {
        self.loss_bp = (self.loss_bp - REPAIR_BP).max(0);
        if self.loss_bp == 0 {
            self.lost_batch_remainder = 0;
        }
    }

    fn finish_day(&mut self, ran: bool, repaired: i64) {
        self.overdue_lines -= repaired;
        self.repaired_in_cycle=if self.overdue_lines==0 {0} else {self.repaired_in_cycle+repaired};
        if self.overdue_lines == 0 {
            self.recover();
        } else if ran && (repaired == 0 || self.loss_bp == 0) {
            self.loss_bp = (self.loss_bp + OVERDUE_WEAR_BP).min(MAX_LOSS_BP);
        }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn prepare_factory_wear(&mut self) {
        use rayon::prelude::*;
        self.intraday.wear = self.enterprises.industry_wear.par_iter().filter_map(|(firm, &wear)| {
            if wear.loss_bp == 0 && wear.operating_days + 1 < SERVICE_DAYS && wear.overdue_lines == 0 { return None; }
            let plant = self.enterprise_opening.industry.get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm))?;
            let installed = self.finance.private_credit.sites.get(&plant.organization())
                .map_or(plant.daily_capacity, |site| site.daily_capacity)
                * self.enterprises.lines.get(firm).map_or(1, |l| l.plant.shifts_per_line());
            let mut next = wear;
            let limit = next.shift_limit(installed);
            Some((firm.clone(), (wear, installed, next, limit)))
        }).collect();
    }

    pub(in crate::formal_bootstrap) fn settle_factory_shifts(
        &mut self,
        boundary: GameClock,
        local: &mut BTreeMap<String, LocalInputs>,
    ) -> io::Result<()> {
        // Settlement already applies the lower of installed capacity and a
        // per-firm batch limit. Overlay only stricter limits for this shift.
        // A real restart below the wear ceiling keeps its ordinary ramp-up.
        let mut overlays = Vec::new();
        for (firm, wear) in &mut self.enterprises.industry_wear {
            if wear.loss_bp == 0 {
                continue;
            }
            let plant = self
                .enterprise_opening
                .industry
                .get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm))
                .ok_or_else(|| invalid("unregistered worn plant"))?;
            let installed = self
                .finance
                .private_credit
                .sites
                .get(&plant.organization())
                .map_or(plant.daily_capacity, |site| site.daily_capacity)
                * self.enterprises.lines.get(firm).map_or(1, |l| l.plant.shifts_per_line());
            let limits = &mut self.enterprises.industry_restart_limits;
            let limit = match self.intraday.wear.get(firm) {
                Some(&(old, capacity, next, limit)) if old == *wear && capacity == installed => {
                    *wear = next;
                    limit
                }
                _ => wear.shift_limit(installed),
            };
            if limit < limits.get(firm).copied().unwrap_or(installed) {
                overlays.push((firm.clone(), limits.insert(firm.clone(), limit)));
            }
        }
        self.retire_profile_stock(boundary.current_day());
        let result = self.settle_industrial_plants(boundary, local);
        for (firm, original) in overlays {
            let limits = &mut self.enterprises.industry_restart_limits;
            // Settlement can itself revoke a restart on closure or takeover.
            if let Some(original) = original {
                if let Some(limit) = limits.get_mut(&firm) {
                    *limit = original;
                }
            } else {
                limits.remove(&firm);
            }
        }
        self.service_allocated_assets(boundary,&result?,local)?;
        self.settle_refining(boundary,local)?;
        self.settle_frozen_shipments(boundary,local)?;
        self.dispatch_seed_lots(boundary.current_day(),local)
    }

    pub(in crate::formal_bootstrap) fn due_maintenance_bill(
        &self, firm:&str, org:&str, center:&str,
    ) -> i64 {
        let Some(wear) = self.enterprises.industry_wear.get(firm) else { return 0 };
        if (wear.overdue_lines==0 && wear.operating_days + 1 < SERVICE_DAYS)
            || self.org_registry.allocation.stopped(org,"upkeep") { return 0; }
        let Some(plant) = self.funded_site_base(firm) else { return 0; };
        let installed = self.finance.private_credit.sites.get(&plant.organization())
            .map_or(plant.daily_capacity,|s|s.daily_capacity);
        let lines = wear.service_due(installed,self.org_registry.allocation.target(org,"upkeep"));
        let credit=self.bearing_allowance(plant,org,center);
        maintenance_quote(&self.macro_economy,center,lines,credit)
    }

    fn bearing_allowance(&self,plant:&IndustrialPlant,org:&str,center:&str)->i64{
        if plant.recipe!="railway_works" || plant.organization()!=org
            || self.maintenance_principal(plant)!=Some((org.to_owned(),plant.firm())) {return 0;}
        self.technology_v2.spares.bearing_credit(&self.ledger,&plant.firm(),center,self.clock.current_day()+1)
    }

    // The two invoices compete for the same steel shelf as well as cash.
    // Do not let the first checkout consume a higher-priority repair kit.
    pub(in crate::formal_bootstrap) fn apportion_shop_steel(&mut self,
        org:&str,firm:&str,center:&str,steel:&mut i64,grants:&mut [i64]) {
        use crate::formal_bootstrap::allocation::Claim;
        if *steel<=0 || grants[0]<=0 || grants[1]<=0 {return;}
        let Some(plant)=self.funded_site_base(firm) else {return;};
        let installed=self.private_credit().sites.get(&plant.organization())
            .map_or(plant.daily_capacity,|s|s.daily_capacity);
        let book=&self.org_registry.allocation;
        let Some(wear)=self.enterprises.industry_wear.get(firm) else {return;};
        let due=wear.service_due(installed,book.target(org,"upkeep"));
        let node=&self.macro_economy.local[center];
        let market=&self.macro_economy.markets()[&node.unit];
        let stock=|g:&str|(node.goods[g].inventory.min(market.commodities[g].inventory)*1000.).floor() as i64;
        let per=UPKEEP.iter().find(|(g,_)|*g=="steel").unwrap().1;
        let available=stock("steel").max(0);
        let credit=self.bearing_allowance(plant,org,center);
        let need=|n:i64|n*per-credit.min(3*n);
        if available>=*steel+need(due) || available==0 {return;}
        let mut lines=due;
        for (good,n) in UPKEEP {
            if good!="steel" {lines=lines.min(stock(good)/n);}
        }
        lines=affordable_repairs(&self.macro_economy,center,lines,grants[1],credit);
        if lines==0 {return;}
        let q=node.goods["steel"];
        let can_buy=super::government::affordable_lot(grants[0],q.ask_ticks_at(q.price_centimes),*steel);
        let split=book.split(org,available,&[
            Claim::new("consumables",*steel).offered(can_buy),
            Claim::new("upkeep",need(due)).offered(need(lines))]);
        let mut full_lines=((split[1]+credit)/per).min(lines);
        if need(full_lines)>split[1]{full_lines-=1;}
        *steel=(*steel).min(available-need(full_lines));
        if full_lines<lines {
            if self.economic_opening.industry_upkeep() {
                self.macro_economy.mark_upkeep_split(firm,lines,grants[1]);
            } else {
                self.macro_economy.request_upkeep(center,vec![("steel",(need(lines)-(available-can_buy.min(*steel))).max(0))]);
            }
            grants[1]=maintenance_quote(&self.macro_economy,center,full_lines,credit);
        }
    }

    pub(in crate::formal_bootstrap) fn upkeep_center<'a>(&'a self, plant: &IndustrialPlant) -> Option<&'a str> {
        let domestic = &self.macro_economy.markets().get(&plant.polity)?.id;
        Some(self.administrative_market_book.as_ref()?.plant_market(plant, domestic).unwrap_or(domestic))
    }

    // Only the original operating site's paid auxiliary equipment shifts.
    // Loading, cartage and relief hands do not operate extra machinery.
    pub(in crate::formal_bootstrap) fn paid_shop_posts(&self, plant: &IndustrialPlant,
        center: &str, minute: i64) -> i64 {
        use crate::formal_macro::{assam, balakhany, grozny_pipe, yuzovka_coal};
        let paid = |site: &str| self.ledger.payment_minute(&format!("private-wage:site:{site}:{minute}")) == Some(minute);
        let firm = plant.firm();
        if center == assam::CENTER && plant.assam_site() && paid("assam_digboi") {
            plant.assam_field().map_or(0, |m| m.crew())
        } else if firm == grozny_pipe::OWNER && plant.grozny_site() && paid("akhverdov_field") {
            self.macro_economy.local.get(center).and_then(|n| n.grozny_pipe.as_deref())
                .map_or(0, |p| p.paid_posts(minute))
        } else if self.economic_opening.industry_campina_pipe() && firm == grozny_pipe::STEAUA
            && plant.campina_site() && paid("steaua_field") {
            self.macro_economy.local.get(center).and_then(|n| n.campina_pipe.as_deref())
                .map_or(0, |p| p.paid_posts(minute))
        } else if center == balakhany::CENTER && firm == "firm:branobel" && paid("branobel_balakhany") {
            18 // two watches of eight field hands and a pump attendant
        } else if center == yuzovka_coal::CENTER && firm == yuzovka_coal::FIRM {
            self.macro_economy.paid_yuzovka_posts(minute, &self.ledger)
        } else { 0 }
    }

    pub(in crate::formal_bootstrap) fn validate_upkeep_sessions(&self) -> io::Result<()> {
        let day = self.clock.current_day();
        let mut seen = std::collections::BTreeSet::new();
        let mut shops = std::collections::BTreeSet::new();
        for (center, node) in &self.macro_economy.local {
            if let Some(parts) = node.repair_parts.as_deref() {
                if !self.economic_opening.industry_repair_parts() || !parts.valid(day, center, |firm, org, owner, account, worked, prior| {
                    if self.economic_opening.industry_shop_wear() != prior.is_some() { return false; }
                    let Some(plant) = self.funded_site_base(firm) else { return false };
                    let original = plant.organization();
                    let operator = self.private_credit().cases.get(&original)
                        .filter(|case| case.resolved_day.is_some_and(|d| d < day))
                        .and_then(|case| case.acquirer.as_deref()).unwrap_or(&original);
                    // Liquidation can retire the staffing row before save.
                    // Auxiliary well and handling watches have their own wage legs.
                    let posts = if self.enterprises.industry_daily_batches.contains_key(firm) {
                        self.enterprises.industry_staffed_positions.get(firm).copied().unwrap_or_else(|| {
                            let capacity = self.private_credit().sites.get(&original)
                                .map_or(plant.daily_capacity, |s| s.peak_capacity);
                            self.enterprises.lines.get(firm).map_or_else(||
                                capacity.saturating_mul(plant.workers_per_batch), |l| l.staff_ceiling(capacity))
                        })
                    } else { 0 };
                    let minute = self.clock.current_day() * crate::formal_clock::MINUTES_PER_DAY;
                    let paid = |site: &str| self.ledger.payment_minute(&format!("private-wage:site:{site}:{minute}")) == Some(minute);
                    let extra = if let Some(prior) = prior {
                        let matched = self.ledger.shop_work_matches(account, firm, org, day, worked, prior);
                        if !matched.unwrap_or_else(|| self.industrial_principal(plant)
                            .is_none_or(|(op, payer, _)| op != org || payer != owner)) { return false; }
                        let other = if firm == owner && original == org {
                            self.paid_shop_posts(plant, center, minute)
                        } else { 0 };
                        if (plant.grozny_site() || (self.economic_opening.industry_campina_pipe() && plant.campina_site()))
                            && other > 0 && posts > 0 { return false; }
                        if (!self.enterprises.industry_daily_batches.contains_key(firm)
                            || self.enterprises.industry_staffed_positions.contains_key(firm))
                            && posts.checked_add(other) != Some(worked) { return false; }
                        other
                    } else if plant.assam_site() {
                        let well = if paid("assam_digboi") { plant.assam_field().map_or(0, |m| 8 * m.crew()) } else { 0 };
                        well + i64::from(paid("assam_digboi_loading") || paid("assam_margherita_receiving"))
                    } else if self.economic_opening.industry_grozny_pipe() && plant.grozny_site()
                        && firm == crate::formal_macro::grozny_pipe::OWNER && paid("akhverdov_field") {
                        let positions = node.grozny_pipe.as_ref().map_or(0,|p|p.paid_posts(minute));
                        // The field only runs on a stopped first charge. Its
                        // shift cannot be added to a simultaneous still crew.
                        if posts != 0 || worked != positions { return false; }
                        positions
                    } else if firm == "firm:branobel" {
                        // Two eight-hand watches and their pump attendants.
                        if paid("branobel_balakhany") { 18 * 8 } else { i64::from(paid("branobel_starting_oil")) }
                    } else { 0 };
                    shops.insert(firm.to_owned()) && operator == org
                        && worked <= posts.saturating_add(extra)
                        && self.upkeep_center(plant) == Some(center.as_str())
                        && self.organization(org).is_some_and(|o| o.firm.as_deref() == Some(owner)
                            && o.account.as_deref() == Some(account))
                        && self.ledger.default_account(owner).is_some_and(|b| b.account_id == account)
                }, |seller| self.macro_economy.local.contains_key(seller)) {
                    return Err(invalid("invalid machine parts inquiry"));
                }
            }
            let Some(row) = node.upkeep.as_deref() else { continue };
            if !self.economic_opening.industry_upkeep() || !row.valid(day, UPKEEP, |firm, org, owner, account, lines| {
                let Some(plant) = self.funded_site_base(firm) else { return false };
                let original = plant.organization();
                let site = self.private_credit().sites.get(&original);
                let transfer = self.private_credit().cases.get(&original);
                let valid_operator = if original == org {
                    !transfer.is_some_and(|case| case.acquirer.is_some() && case.resolved_day.is_some_and(|d| d < day))
                } else {
                    transfer.is_some_and(|case| case.acquirer.as_deref() == Some(org)
                        && case.resolved_day.is_some_and(|d| d < day))
                };
                valid_operator && seen.insert(firm.to_owned())
                    && self.upkeep_center(plant) == Some(center.as_str())
                    && lines <= site.map_or(plant.daily_capacity, |s| s.peak_capacity)
                    && self.enterprises.industry_wear.get(firm).is_some_and(|w| w.overdue_lines >= lines)
                    && self.organization(org).is_some_and(|o| o.firm.as_deref() == Some(owner)
                        && o.account.as_deref() == Some(account))
                    && self.ledger.default_account(owner).is_some_and(|b| b.account_id == account)
            }) {
                return Err(invalid("invalid funded overhaul session"));
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn offer_upkeep_work(&mut self, day: i64,
        inbound: &BTreeMap<(String, String), f64>) {
        // Check the last site's wallet before the new grants replace it.
        let book = &self.org_registry.allocation;
        let requests: Vec<_> = self.macro_economy.local.iter().filter_map(|(center, node)| {
            let row = node.upkeep.as_deref()?;
            let lines = row.eligible_lines(day, &self.ledger, |firm, org, owner, _, lines| {
                let Some(plant) = self.funded_site_base(firm) else { return false };
                self.upkeep_center(plant) == Some(center.as_str())
                    && self.maintenance_principal(plant).is_some_and(|(operator, payer)| operator == org && payer == owner)
                    && !book.stopped(org, "upkeep")
                    && self.enterprises.industry_wear.get(firm).is_some_and(|w|
                        w.outstanding(book.target(org, "upkeep")) >= lines)
            });
            Some((center.clone(), lines))
        }).collect();
        for (center, lines) in requests {
            self.macro_economy.offer_upkeep_work(&center, lines, UPKEEP, inbound);
        }
    }

    pub(in crate::formal_bootstrap) fn maintenance_principal(&self,plant:&IndustrialPlant)
        -> Option<(String,String)> {
        let (org,payer,_)=self.industrial_principal(plant)?;
        if !self.organization_operating(&org)
            || self.administrative_state.get(plant.district_id).is_some_and(|s|s.contested)
            || self.production_method(&plant.firm()).is_some_and(|m|m.retrofit().is_some()) {
            return None;
        }
        Some((org,payer))
    }

    // Only completed wear and installed lines justify a provision. Quote
    // a due kit once, not seven times, and never reset wear on this forecast.
    pub(in crate::formal_bootstrap) fn factory_overhauls(&self) -> BTreeMap<String, i64> {
        let mut costs = BTreeMap::new();
        for (firm, wear) in &self.enterprises.industry_wear {
            if wear.overdue_lines == 0 && wear.operating_days + 7 < SERVICE_DAYS { continue; }
            let Some(plant) = self.enterprise_opening.industry.get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm)) else { continue };
            let id = plant.organization();
            let site = self.finance.private_credit.sites.get(&id);
            let installed = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
            let Some((org,_))=self.maintenance_principal(plant) else {continue};
            let book=&self.org_registry.allocation;
            if book.stopped(&org,"upkeep") { continue; }
            let target=book.target(&org,"upkeep");
            let idle=book.stopped(&org,"production") || self.enterprises.stopped.contains(firm);
            let until=SERVICE_DAYS-wear.operating_days;
            let current=wear.outstanding(target).min((until-1).min(7)*installed);
            let lines=if idle {
                wear.outstanding(target).min(7*installed)
            } else if until<=7 {
                current+target.limit(wear.overdue_lines-current+installed).min((8-until)*installed)
            } else {current};
            let Ok(center) = self.credit_center(plant) else { continue };
            costs.insert(firm.clone(), maintenance_quote(&self.macro_economy,&center,lines,self.bearing_allowance(plant,&org,&center)));
        }
        costs
    }

    #[cfg(test)]
    fn service_factory_assets(&mut self, boundary: GameClock) -> io::Result<()> {
        self.service_allocated_assets(boundary,&BTreeMap::new(),&mut BTreeMap::new())
    }

    fn service_allocated_assets(&mut self, boundary: GameClock, grants:&BTreeMap<String,i64>,
        local:&mut BTreeMap<String,LocalInputs>) -> io::Result<()> {
        let assets = &mut self.enterprises.industry_wear;
        for firm in self.enterprises.industry_daily_batches.keys() {
            if let Some(wear) = assets.get_mut(firm) {
                wear.operating_days += 1;
            } else {
                assets.insert(firm.clone(), AssetWear { operating_days: 1, ..Default::default() });
            }
        }
        let mut receipts=BTreeMap::<String,(i64,i64)>::new();
        let mut service=Vec::new();
        for (firm, wear) in assets {
            if wear.operating_days < SERVICE_DAYS && wear.overdue_lines == 0 {
                if wear.loss_bp > 0 {
                    wear.recover();
                }
                continue;
            }
            // Retry outstanding work even during an input shortage or a lost
            // shift, but never draw on a suspended operator or a closed estate.
            if self.enterprises.industry_daily_stops.get(firm).is_some_and(|stop| {
                matches!(
                    stop.reason,
                    StopReason::InactiveOperator
                        | StopReason::Retrofit
                        | StopReason::Removed
                        | StopReason::CreditSuspension
                        | StopReason::Contested
                )
            }) {
                continue;
            }
            service.push(firm.clone());
        }
        let mut repairs=Vec::new();
        for firm in &service {
            let plant = self
                .enterprise_opening
                .industry
                .get(firm)
                .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                .or_else(|| self.enterprises.construction.plant(firm))
                .ok_or_else(|| invalid("unregistered plant due for service"))?;
            let principal=self.maintenance_principal(plant);
            let ran=self.enterprises.industry_daily_batches.contains_key(firm);
            let wear=self.enterprises.industry_wear.get_mut(firm).unwrap();
            let site = self.finance.private_credit.sites.get(&plant.organization());
            let installed = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
            if wear.operating_days == SERVICE_DAYS {
                wear.operating_days = 0;
                wear.repaired_in_cycle=0;
                wear.overdue_lines += installed;
            }
            let Some((org,payer))=principal else {wear.finish_day(ran,0); continue};
            let org=org.as_str();
            let domestic = &self.macro_economy.markets()[&plant.polity].id;
            let center = self
                .administrative_market_book
                .as_ref()
                .expect("opening market catchments")
                .plant_market(plant, domestic)
                .unwrap_or(domestic)
                .to_owned();
            // At most one installed fleet per day. Multiple missed periods
            // require multiple paid deliveries before capacity fully recovers.
            let book = &mut self.org_registry.allocation;
            if book.stopped(org,"upkeep") { wear.finish_day(ran,0); continue; }
            let due = wear.outstanding(book.target(org,"upkeep")).min(installed);
            let credit=if payer==*firm && org==plant.organization() && plant.recipe=="railway_works" {
                self.technology_v2.spares.bearing_credit(&self.ledger,firm,&center,boundary.current_day())
            }else{0};
            let lines=grants.get(firm).map_or(due,|&grant|
                affordable_repairs(&self.macro_economy,&center,due,grant,credit));
            let minute = boundary.snapshot().total_minutes;
            let session = self.economic_opening.industry_upkeep()
                .then(|| (org, grants.get(firm).copied().unwrap_or(MAX_AMOUNT)));
            if ran && lines>0 && self.enterprises.lines.contains_key(firm)
                && org==plant.organization() && payer==*firm
                && matches!(plant.recipe.as_str(),"arms_factory"|"railway_works")
                && self.macro_economy.local.get(&center).is_some_and(|n|
                    n.goods["steel"].inventory.min(self.macro_economy.markets()[&plant.polity]
                        .commodities["steel"].inventory)*1000.<(10*lines-credit.min(lines*3)) as f64
                    || wear.loss_bp>REPAIR_BP && wear.overdue_lines==lines) {
                repairs.push(alloy::Repair{firm:firm.clone(),center,lines,due,loss:wear.loss_bp,
                    grant:grants.get(firm).copied().unwrap_or(MAX_AMOUNT)});
                continue;
            }
            let done = service_with_bearing(
                &mut self.technology_v2.spares,
                &mut self.ledger,
                &mut self.macro_economy,
                plant,
                &payer,
                &center,
                lines,
                minute, session,
            )?;
            if session.is_some() && lines == 0 {
                self.macro_economy.record_upkeep_cart(&self.ledger, minute, &center,
                    org, &payer, firm, 0, 0, 0, 0);
            }
            wear.finish_day(ran,done);
            if due>0 {
                let receipt=receipts.entry(org.to_owned()).or_default();
                receipt.0=receipt.0.saturating_add(due);
                receipt.1=receipt.1.saturating_add(done);
            }
        }
        self.settle_alloy_repairs(boundary,local,repairs,&mut receipts)?;
        for (org,(due,done)) in receipts {
            self.org_registry.allocation.observe(&org,"upkeep",boundary.current_day(),due,done,"条生产线");
        }
        Ok(())
    }
}

fn affordable_repairs(market:&MacroEconomy,center:&str,mut lines:i64,grant:i64,credit:i64)->i64 {
    let mut low=0;
    while low<lines {
        let mid=low+(lines-low+1)/2;
        if maintenance_quote(market,center,mid,credit)<=grant {low=mid;} else {lines=mid-1;}
    }
    low
}

fn maintenance_bill(market:&MacroEconomy,center:&str,lines:i64) -> i64 {
    maintenance_quote(market,center,lines,0)
}

fn maintenance_quote(market:&MacroEconomy,center:&str,lines:i64,credit:i64) -> i64 {
    let Some(node) = market.local.get(center) else { return 0 };
    let mut expected = 0;
    for (good,per_line) in UPKEEP {
        let cost = crate::formal_household::demand::precise_expense(
            (lines*per_line-if good=="steel"{credit.min(lines*3)}else{0}).max(0) as u64,node.goods[good].ask_ticks_at(node.goods[good].price_centimes) as u64);
        expected = (expected + cost.min(MAX_AMOUNT as u64) as i64).min(MAX_AMOUNT);
    }
    expected
}

fn service_with_bearing(
    parts:&mut sampling::Book, ledger:&mut Ledger, market:&mut MacroEconomy,
    plant:&IndustrialPlant, payer:&str, center:&str, lines:i64, minute:i64,
    session:Option<(&str,i64)>,
) -> io::Result<i64> {
    let day=minute/MINUTES_PER_DAY;
    let credit=parts.bearing_credit(ledger,payer,center,day);
    if lines>0 && plant.recipe=="railway_works" && payer==plant.firm() && credit>0{
        // At most one fitted bearing per authorized line.
        let steel=market.local[center].goods["steel"].inventory
            .min(market.markets()[&plant.polity].commodities["steel"].inventory);
        let available=(steel*1000.).floor() as i64;
        let mut n=lines.min((available+credit)/10).max(1);
        if n>1 && n*10-credit.min(n*3)>available{n-=1;}
        if checkout_upkeep(ledger,market,plant,payer,center,n,minute,credit.min(n*3),session)?{
            let id=format!("upkeep:{payer}:{day}:steel");
            parts.fit_bearing(payer,day,n,ledger.payment(&id).unwrap().amount);
            return Ok(n);
        }
        return Ok(0);
    }
    Ok(if checkout_upkeep(ledger,market,plant,payer,center,lines,minute,0,session)?{lines}else{0})
}

#[cfg(test)]
fn purchase_upkeep(ledger: &mut Ledger, market: &mut MacroEconomy, plant: &IndustrialPlant,
    payer: &str, center: &str, lines: i64, minute: i64) -> io::Result<bool> {
    checkout_upkeep(ledger, market, plant, payer, center, lines, minute, 0, None)
}

fn checkout_upkeep(
    ledger: &mut Ledger,
    market: &mut MacroEconomy,
    plant: &IndustrialPlant,
    payer: &str,
    center: &str,
    lines: i64,
    minute: i64,
    fitted_steel:i64,
    session: Option<(&str, i64)>,
) -> io::Result<bool> {
    let Some(balance) = ledger.default_account(payer) else { return Ok(false) };
    let Some(node) = market.local.get(center) else { return Ok(false) };
    let mut budget = ledger.factory_limit(balance.account_id, &plant.firm(), minute)
        .min(MAX_AMOUNT - node.receipts_due)
        .min(session.map_or(MAX_AMOUNT, |(_, grant)| grant));
    if lines <= 0 || budget <= 0 {
        return Ok(false);
    }
    let domestic = &market.markets()[&plant.polity];
    let prefix = format!("upkeep:{}:{}", plant.firm(), minute / MINUTES_PER_DAY);
    if ledger.has_payment_batch(&prefix) {
        return Ok(false);
    }
    // A failed all-or-nothing checkout used to leave no upstream order.
    // Only solicit missing goods if the operator can afford the complete
    // kit at today's prices. No payment, service or wear reset on a bid.
    let mut room = budget as u64;
    let mut missing = Vec::new();
    for (good, per_line) in UPKEEP {
        let milli = lines * per_line - if good=="steel"{fitted_steel}else{0};
        let stock = node.goods[good];
        let cost = crate::formal_household::demand::precise_expense(milli as u64, stock.ask_ticks_at(stock.price_centimes) as u64);
        if cost > room { return Ok(false); }
        room -= cost;
        let short = milli - (stock.inventory * 1000.).floor() as i64;
        if short > 0 { missing.push((good, short)); }
    }
    if !missing.is_empty() {
        if let Some((org, grant)) = session {
            market.record_upkeep_cart(ledger, minute, center, org, payer, &plant.firm(),
                lines, grant.min(budget), 0, 0);
        } else {
            market.request_upkeep(center, missing);
        }
        return Ok(false);
    }
    let mut lots = Vec::with_capacity(UPKEEP.len());
    for (good, per_line) in UPKEEP {
        let milli = lines * per_line - if good=="steel"{fitted_steel}else{0};
        let Ok((_, cost)) = market.credit_spot_quote(&plant.polity, center, good, milli) else {
            return Ok(false);
        };
        if cost <= 0 || cost > budget || domestic.commodities[good].inventory < milli as f64 / 1000. {
            return Ok(false);
        }
        lots.push((format!("{prefix}:{good}"), good, milli, cost));
        budget -= cost;
    }

    // Commit all four receipts together before withdrawing the distinct,
    // prequoted lots. Each withdrawal must match its exact paid invoice.
    let from = balance.account_id.to_owned();
    let to = format!("account:market_receipts:{}", domestic.id);
    let legs: Vec<_> = lots
        .iter()
        .map(|(id, good, _, amount)| PaymentLeg {
            id,
            from: &from,
            to: &to,
            amount: *amount,
            kind: "goods",
            reference: good,
        })
        .collect();
    ledger.with_market_seller(&domestic.id,
        |l| l.factory_payment(&plant.firm(), &prefix, &legs, minute))?;
    let spent = lots.iter().map(|row| row.3).sum::<i64>();
    for (id, good, milli, _) in lots {
        market.credit_purchase(&plant.polity, center, good, milli, |amount| {
            if !ledger.has_payment(&id, &from, &to, amount, "goods", good) {
                return Err(invalid("service delivery differs from paid invoice"));
            }
            Ok(())
        })?;
    }
    if let Some((org, _)) = session {
        market.record_upkeep_cart(ledger, minute, center, org, payer, &plant.firm(),
            0, 0, lines, spent);
    }
    Ok(true)
}

#[cfg(test)]
#[path = "asset_depreciation_tests.rs"]
mod tests;
