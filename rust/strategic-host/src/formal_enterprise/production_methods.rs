//! End-of-day conversion decisions. All production, delivery and payroll
//! from the closing shift have already cleared before this point.
use super::{
    finance::{private_credit::EnterpriseStatus, retrofit_loan::PERIOD_DAYS}, invalid,
    InitialWorld, Ledger, MAX_AMOUNT,
    MINUTES_PER_DAY,
};
use crate::{
    formal_enterprise::Line,
    tech_pm::{
        catalog, FacilityPmState, FacilitySnapshot, LocalTerms, OldMethodClose, ProductionMethod,
        RetrofitResources,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[path = "salin_rights.rs"]
mod salin_rights;

#[path = "branobel/outlets.rs"]
mod outlets;
#[path = "branobel/stores.rs"]
mod stores;

#[path = "retrofit_propensity.rs"]
mod propensity;
#[path = "retrofit_queue.rs"]
mod retrofit_queue;
#[path = "retrofit_tranche.rs"]
mod retrofit_tranche;
#[path = "retrofit_cooperation.rs"]
pub(super) mod retrofit_cooperation;
use propensity::HORIZON;
use crate::runtime_perf::ProductionMethodsSummary;
use std::time::{Duration, Instant};

const SHARED_FUEL_WAIT: &str = "待补足新工艺首日燃料";

pub(super) enum CommissionStatus {
    Authorized,
    MissingKnowledge,
    Ineligible,
}

impl crate::formal_enterprise::IndustrialPlant {
    /// Checks only permanent site restrictions. Callers still verify the operator,
    /// method mastery, technical evidence and market conditions.
    pub(crate) fn allows_new_method_contract(&self) -> bool {
        !self.namdang_site()
    }
}

// Select a monomorphized sink once at shift close. The () path neither builds
// a summary nor evaluates the counter closures (including their observations).
type Bucket = fn(&mut ProductionMethodsSummary) -> &mut Duration;
trait ReviewTrace {
    fn recording(&mut self) -> Option<&mut ReviewRecording> { None }
    fn phase(&mut self, _: Bucket) {}
    fn end(&mut self) {}
    fn count(&mut self, _: impl FnOnce(&mut ProductionMethodsSummary)) {}
}
impl ReviewTrace for () {}

#[derive(Default)]
struct ReviewRecording {
    totals: ProductionMethodsSummary,
    current: Option<(Bucket, Instant)>,
}

impl ReviewRecording {
    // Return the exact interval charged to the previous bucket. The ordinary
    // quote can partition its AK time without sampling a second clock.
    fn advance_phase(&mut self, bucket: Bucket) -> Duration {
        let now = Instant::now();
        if let Some((previous, start)) = self.current.replace((bucket, now)) {
            let elapsed = now - start;
            *previous(&mut self.totals) += elapsed;
            elapsed
        } else {
            Duration::ZERO
        }
    }
}

impl ReviewTrace for ReviewRecording {
    fn recording(&mut self) -> Option<&mut ReviewRecording> { Some(self) }

    fn phase(&mut self, bucket: Bucket) {
        let _ = self.advance_phase(bucket);
    }

    fn end(&mut self) {
        if let Some((bucket, start)) = self.current.take() {
            *bucket(&mut self.totals) += start.elapsed();
        }
    }

    fn count(&mut self, observe: impl FnOnce(&mut ProductionMethodsSummary)) {
        observe(&mut self.totals);
    }
}

// One shift-close pass only. Reviewing a method can change cash, stock,
// credit and freight, but never wage claims or the day's crisis decisions.
#[derive(Default)]
struct ReviewInputs {
    interest: Option<MachineInterest>,
    queue: Option<retrofit_queue::Queue>,
    paris_industrial_power: Option<u64>,
    unpaid: Option<BTreeMap<String, u64>>,
    crisis: Option<super::dynamic_crises::IndustryEffects>,
    // Negative filter only. A successful purchase must become visible to later
    // sites in this round; positives always read the current freight book.
    kit_organizations: Option<BTreeSet<String>>,
    uneconomic: BTreeSet<String>,
    // Production lines are detached during this round. Keep their occupied
    // slots visible when another plant of the same operator requests a kit.
    installing: BTreeMap<String, usize>,
}

// One pre-shift snapshot. None of these proposals is a payment or reservation.
#[derive(Default)]
struct MachineInterest {
    measured_still: Option<crate::formal_enterprise::IndustrialPlant>,
    // First possible checkout after this shift. No clock or rights advance.
    close: Option<i64>,
    shelves: BTreeMap<String, f64>,
    offers: i64,
    protected_local: BTreeMap<String, i64>,
    waiting: BTreeSet<String>,
    occupied: BTreeSet<String>,
    sources: BTreeMap<String, MachineSource>,
    chosen: BTreeMap<String, MachineRequest>,
    first: Vec<retrofit_cooperation::First>,
}

struct MachineSource {
    firm: String,
    operator: String,
    ready: bool,
    tranche_ready: bool,
    lot: i64,
    free_batches: i64,
    scheduled: i64,
}

struct MachineRequest {
    traffic: retrofit_cooperation::Use,
    source: String,
    surplus: i128,
    batches: i64,
}

// Supply gates affect the projected margin, not the cost of restarting.
// Only paid plant stock offsets purchases. Market inventory belongs to sellers.
#[cfg(test)]
fn operating_week(method: &ProductionMethod, terms: &LocalTerms<'_>, stock: &BTreeMap<String, i64>,
    landed: impl Fn(&str) -> Option<f64>) -> Option<i64> {
    operating_week_with_staff(None, method, terms, stock, None, landed)
}

fn operating_week_with_staff(
    projected_payroll: Option<i128>,
    method: &ProductionMethod,
    terms: &LocalTerms<'_>,
    stock: &BTreeMap<String, i64>,
    rubber_offcut: Option<bool>,
    landed: impl Fn(&str) -> Option<f64>,
) -> Option<i64> {
    let batches = i128::from(method.batches_per_day) * 7;
    let mut payroll = 0;
    for post in &method.labor {
        let rate = (terms.hourly_wage_milli)(&post.occupation_id, post.skill_id.as_deref())
            .filter(|rate| *rate > 0)?;
        payroll += i128::from(rate) * i128::from(post.workers)
            * i128::from(method.hours_per_worker) * batches;
    }
    if let Some(daily) = projected_payroll { payroll = daily * 7; }
    let mut inputs = 0.;
    for (good, qty) in &method.inputs_milli {
        let paid = stock.get(good).copied().unwrap_or(0).max(0);
        let need = i128::from(*qty) * batches - i128::from(paid);
        let need = if let Some(offcut) = rubber_offcut.filter(|_| good == "natural_rubber") {
            (i128::from(*qty) * batches - 2 * i128::from(paid) - i128::from(offcut)) as f64 / 2.
        } else { need as f64 };
        if need > 0. {
            inputs += need * landed(good).filter(|p| p.is_finite() && *p > 0.)?;
        }
    }
    let week = payroll.checked_add(inputs.ceil() as i128)?.checked_add(999)? / 1000;
    (week <= i128::from(MAX_AMOUNT)).then_some(week as i64)
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn field_owner(&self, p:&crate::formal_enterprise::IndustrialPlant) -> bool {
        if !self.economic_opening.industry_field_supply() || p.registered_key() != "branobel"
            || p.recipe != "oil_refinery" || p.batch_scale() != 1 || p.firm() != "firm:branobel"
            || p.labor_pool != "administrative_region:ristat_province_67" { return false; }
        let org = p.organization();
        let firm = p.firm();
        self.enterprise_opening.industry.get(&firm).is_some_and(|base|
            base.district_id == p.district_id && base.site() == p.site())
            && self.industrial_principal(p).is_some_and(|(o,f,a)|o == org && f == firm && a == "account:branobel")
            && !self.enterprises.equity.contains_key(&org)
            && !self.finance.auctions.state_owned(&firm) && !self.finance.auctions.active.contains_key(&org)
            && self.finance.auctions.last_sale(&firm).is_none()
            && self.private_credit().sites.get(&org).is_none_or(|s| !s.original_equity_extinguished
                && s.disposed_materials_milli.get("crude_petroleum").copied().unwrap_or(0) == 0)
            && self.organization(&org).is_some_and(|o| !self.public_business(o))
            && self.credit_center(p).is_ok_and(|c|c == crate::formal_macro::balakhany::CENTER)
    }

    pub(in crate::formal_bootstrap) fn include_field_stock(&self, stock:&mut crate::formal_enterprise::IndustrialPlant) {
        if !self.field_owner(stock) { return; }
        if let Some(pipe) = self.macro_economy.local[crate::formal_macro::balakhany::CENTER].balakhany.as_ref() {
            stock.offer_private_tank(pipe.received());
        }
    }

    pub(in crate::formal_bootstrap) fn installment_week(&self,
        plant: &crate::formal_enterprise::IndustrialPlant, center: &str, active: &ProductionMethod,
    ) -> Option<i64> {
        let node = self.macro_economy.local.get(center)?;
        let wage_bp = self.dynamic_crises.industry_effects(self.clock.current_day()).wage_bp(plant.district_id);
        let wages = self.macro_economy.pm_wages(center, &plant.recipe, wage_bp);
        let terms = LocalTerms {
            unit_centimes: &|id| node.goods.get(id).map(|g| g.price_centimes),
            hourly_wage_milli: &wages,
            available_electricity_milli: self.macro_economy.industrial_supply_kwh(center, &plant.firm()),
        };
        let mut paid = plant.shift_stock(self.enterprises.material_stock(&plant.firm()),
            self.private_credit().sites.get(&plant.organization()));
        self.include_field_stock(&mut paid);
        operating_week_with_staff(plant.salin_payroll_milli(active, &terms), active, &terms,
            paid.initial_materials(), paid.half_rubber.then_some(paid.rubber_offcut),
            |id| node.goods.get(id).map(|row| row.input_price()))
    }

    // The market closes before this day's automatic review. Reuse its
    // valuation, without running the round or changing its queue or streaks.
    pub(in crate::formal_bootstrap) fn paid_tranche_terms(&self, firm:&str, center:&str,
        target:&str, lines:u32) -> Option<(i128,i128)> {
        let line = self.enterprises.lines.get(firm)?;
        let plant = &line.plant;
        let org = plant.organization();
        let operator = self.verified_retrofit_operator(plant, self.private_credit(), None)?;
        // These paid tranches belong to the original workshop's own account.
        if operator != org || self.player_directs(&operator)
            || self.union_shift(&operator).is_some_and(|s|s.striking > 0)
            || self.private_credit().sites.get(&org).is_some_and(|s|
                !matches!(s.status,EnterpriseStatus::Operating | EnterpriseStatus::Acquired))
            || self.ledger.machine_holds().any(|(_,account,_)| account == plant.account())
        { return None; }
        let market = &self.macro_economy.markets().get(&plant.polity)?.id;
        let registered = self.administrative_market_book.as_ref()?.plant_market(plant,market);
        if registered != Some(center) { return None; }
        let cash = self.ledger.default_account(firm)?.available
            .checked_sub(self.ledger.dividend_guard(&plant.account(), firm))?;
        if cash <= 0 || !catalog().methods().any(|m| m.recipe == plant.recipe
            && m.id != line.state.current_id()
            && i64::from(m.retrofit_centimes) * i64::from(lines) <= cash * i64::from(plant.batch_scale())
            && m.unlocked(self.clock, |id| self.operator_pm_known_on(
                &operator, plant, id, self.clock.current_day()))) { return None; }
        let node = self.macro_economy.local.get(center)?;
        let day = self.clock.current_day();
        let wage_bp = self.dynamic_crises.industry_effects(day).wage_bp(plant.district_id);
        let wages = self.macro_economy.pm_wages(center,&plant.recipe,wage_bp);
        let terms = LocalTerms {
            unit_centimes: &|id|node.goods.get(id).map(|g|g.price_centimes),
            hourly_wage_milli: &wages,
            available_electricity_milli: self.macro_economy.industrial_supply_kwh(center,firm),
        };
        let options = catalog().site_options(&plant.recipe,lines,plant.batch_scale());
        let decision = self.conversion_decision(line,&org,&options,&terms,
            |id| self.operator_pm_known_on(&operator, plant, id, day),
            node,cash,Some((target,stores::Inputs::Ready)),None).ok()?;
        if decision.recommended_id() != target { return None; }
        let e = decision.estimates.iter().find(|e|e.method_id == target && e.daily.margin_milli()>0
            && e.horizon_gain_milli>0 && e.daily_gain_milli>0)?;
        Some((e.horizon_gain_milli,e.daily_gain_milli))
    }

    fn retrofit_industrial_power(&self, center: &str, node: &crate::formal_macro::LocalMarket) -> u64 {
        let Some(row) = node.goods.get("electricity_service") else { return 0 };
        if !self.economic_opening.joint_industry_rules()
            || center != "market:center:place:paris" {
            return (row.produced.max(row.inventory) * 1000.).floor() as u64;
        }
        const CLICHY: &str = "firm:paris_clichy_1890";
        // Last closed generation is in integer milli-MWh. The current live
        // inventory is already industrial-only and must not be reduced twice.
        let residential = if let Some(meter) = self.local_power_settlement(center) {
            meter.generation_milli_mwh.get(CLICHY).copied().unwrap_or_default()
        } else {
            // Native saves retain completed batches under the original firm.
            // A line under conversion has no completed production that shift.
            let batches = self.enterprises.industry_daily_batches.get(CLICHY).copied().unwrap_or_default();
            let per_batch = self.enterprises.lines.get(CLICHY)
                .and_then(|line| line.plant.outputs.get("electricity_service")).copied().unwrap_or_default();
            node.clichy_generation(self.macro_economy.last_settlement_hour() / 24, batches)
                .unwrap_or_else(|| batches.saturating_mul(per_batch))
        };
        let produced = (row.produced * 1000.).round() as i64;
        (produced.saturating_sub(residential).max(0) as u64)
            .max((row.inventory * 1000.).floor() as u64)
    }

    pub(crate) fn validate_clichy_dispatch(&self) -> io::Result<()> {
        if !self.economic_opening.industry_clichy_dispatch() { return Ok(()); }
        const FIRM: &str = "firm:paris_clichy_1890";
        let day = self.macro_economy.last_settlement_hour() / 24;
        let node = self.macro_economy.local.get("market:center:place:paris")
            .ok_or_else(|| invalid("missing Clichy catchment"))?;
        let lots = self.enterprises.industry_daily_batches.get(FIRM).copied().unwrap_or(0);
        let original = self.enterprises.lines.get(FIRM).filter(|line|
            line.plant.clichy_meter() && line.method_on(day).is_some_and(|m| m.id == "thermal_power")
            && !line.state.contracts().any(|job| job.started_minute / MINUTES_PER_DAY < day));
        if let Some(lot) = node.clichy_refit_lot() {
            let line = self.enterprises.lines.get(FIRM).filter(|l| l.plant.clichy_meter())
                .ok_or_else(|| invalid("missing Clichy replacement line"))?;
            let method = line.method_on(day).ok_or_else(|| invalid("Clichy replacement during installation"))?;
            let batch = method.batch(line.plant.batch_scale());
            if !self.economic_opening.industry_clichy_refit() || original.is_some()
                || !line.state.contracts().any(|j| j.remaining_days == 0 && j.started_minute / MINUTES_PER_DAY < day)
                || batch.outputs_milli.get("electricity_service").copied().map(u64::from) != Some(lot)
                || node.clichy_generation(day, lots).is_none() {
                return Err(invalid("Clichy reading differs from installed replacement"));
            }
        } else if node.has_clichy_shift() {
            let line = original.ok_or_else(|| invalid("Clichy reading on another machine"))?;
            if !(1..=10).contains(&lots) {
                return Err(invalid("invalid Clichy watch length"));
            }
            let retained = line.plant.salin_batches_on(day);
            let split = (self.economic_opening.industry_clichy_crew() && lots > retained).then_some(retained);
            let extra = lots - split.unwrap_or(lots);
            let posts = 9 * (1 + extra);
            if node.clichy_generation(day, lots).is_none()
                || node.clichy_original_batches() != split
                || self.enterprises.industry_staffed_positions.get(FIRM) != Some(&posts) {
                return Err(invalid("Clichy dispatch differs from the actual shift"));
            }
            let org = line.plant.organization();
            if self.private_credit().sites.get(&org).is_some_and(|s| day > s.enrolled_day)
                && !self.private_credit().production.iter().any(|r| r.day == day && r.organization == org
                    && r.batches == lots && r.workers == posts
                    && r.prepaid_used.get("cement").is_none_or(|q| *q > 0 && *q <= extra)) {
                return Err(invalid("Clichy dispatch differs from financed production"));
            }
        } else if lots > 0 && original.is_some_and(|l| self.economic_opening.industry_clichy_crew()
            || self.private_credit().sites.get(&l.plant.organization()).is_none_or(|s| s.peak_capacity <= 10)) {
            return Err(invalid("missing original Clichy shift reading"));
        } else if lots > 0 && self.economic_opening.industry_clichy_refit() {
            return Err(invalid("missing Clichy replacement shift reading"));
        }
        Ok(())
    }

    // The operating account can read its own meter without gaining access
    // to the previous owner's research or to the other local generators.
    pub fn player_clichy_meter_notes(&self, firm: &str) -> io::Result<Option<Vec<String>>> {
        if firm != "firm:paris_clichy_1890" || !self.economic_opening.industry_clichy_statement() {
            return Ok(None);
        }
        self.ensure_no_incomplete_day()?;
        let day = self.clock.current_day();
        let center = crate::formal_macro::paris_lighting::CENTER;
        let unavailable = || invalid("当前经营方没有可核对的当班电表记录。");
        let line = self.enterprises.lines.get(firm).filter(|l| l.plant.clichy_meter())
            .ok_or_else(unavailable)?;
        let (operator, _, account) = self.industrial_principal(&line.plant).ok_or_else(unavailable)?;
        if day < 1 || self.macro_economy.last_settlement_hour() != day * 24
            || self.player_factory_operator(firm).as_deref() != Some(operator.as_str())
            || self.credit_center(&line.plant).ok().as_deref() != Some(center) {
            return Err(unavailable());
        }
        let node = self.macro_economy.local.get(center).ok_or_else(unavailable)?;
        let meter = self.local_power_settlement(center).filter(|p| p.day == day);
        if let Some(record) = meter.and_then(|p| p.circuits.as_ref())
            .and_then(|c| c.generator_dispatch.get(firm)) {
            if record.account != account { return Err(unavailable()); }
        } else if self.finance.auctions.last_sale(firm).and_then(|l| l.sale.as_ref())
            .is_some_and(|sale| sale.day >= day)
            || self.private_credit().cases.get(&line.plant.organization())
                .and_then(|case| case.resolved_day).is_some_and(|sold| sold >= day) {
            return Err(unavailable());
        }
        let lots = self.enterprises.industry_daily_batches.get(firm).copied().unwrap_or_default();
        Ok(Some(node.clichy_statement(day, lots)))
    }

    pub fn player_original_shift_notes(&self, firm: &str) -> Vec<String> {
        match self.player_clichy_meter_notes(firm) {
            Ok(Some(notes)) => return notes,
            Err(_) => return Vec::new(),
            Ok(None) => {}
        }
        let day = self.clock.current_day();
        if firm == "firm:steaua_campina" && self.economic_opening.industry_campina() {
            let Some(line) = self.enterprises.lines.get(firm) else { return Vec::new() };
            let plant = &line.plant;
            if !plant.campina_site() || self.ensure_no_incomplete_day().is_err()
                || self.player_factory_operator(firm).is_none() || self.player_production_method(firm).is_none() {
                return Vec::new();
            }
            if self.credit_center(plant).is_err() {
                return vec!["坎皮纳厂挂牌待接运。普拉霍瓦县劳池与坎皮纳油区未核到同一市场。".into()];
            }
            if plant.unclassified_still_batches == 1 {
                return vec!["坎皮纳原装八釜串联，单班估需招34人。每批实领原油10吨、煤500千克，按蒙特尼亚地区收率下限30%估产煤油3吨。其他馏分不入市。".into()];
            }
            return Vec::new();
        }
        if firm == "firm:akhverdov_grozny" && self.economic_opening.industry_grozny() {
            let Some(line) = self.enterprises.lines.get(firm) else { return Vec::new() };
            let plant = &line.plant;
            if !plant.grozny_site() || self.ensure_no_incomplete_day().is_err()
                || self.player_factory_operator(firm).is_none() || self.player_production_method(firm).is_none() {
                return Vec::new();
            }
            if self.credit_center(plant).is_err() {
                return vec!["格罗兹尼厂挂牌待接运。捷列克州劳池与格罗兹尼原油仓未核到同一市场。".into()];
            }
            if plant.unclassified_still_batches == 1 {
                return vec!["格罗兹尼原装一班需招25人，领原油10吨、煤500千克，煤油产量上限2,100千克。只认到仓实料，销路按实单。".into()];
            }
            return Vec::new();
        }
        if firm == crate::formal_macro::kumazawa::FIRM && self.economic_opening.industry_kumazawa() {
            let Some(line) = self.enterprises.lines.get(firm) else { return Vec::new() };
            let plant = &line.plant;
            if !plant.kashiwazaki_site() || self.ensure_no_incomplete_day().is_err()
                || self.player_factory_operator(firm).as_deref() != Some(plant.organization().as_str())
                || self.player_production_method(firm).is_none() || self.finance.auctions.last_sale(firm).is_some()
                || self.finance.auctions.state_owned(firm)
                || !self.industrial_principal(plant).is_some_and(|(op, owner, account)|
                    op == plant.organization() && owner == firm && account == plant.account()) {
                return Vec::new();
            }
            return self.macro_economy.kumazawa_inquiry.as_ref().filter(|r| r.day == day)
                .map_or_else(|| vec!["熊泽绳钻井一口，未保留当班询单。".into()], |r| r.notes.clone());
        }
        if firm == crate::formal_macro::assam::lease::FIRM && self.economic_opening.industry_namdang() {
            use crate::formal_macro::assam::CENTER;
            let Some(line) = self.enterprises.lines.get(firm) else { return Vec::new() };
            let plant = &line.plant;
            if !plant.namdang_site() || self.ensure_no_incomplete_day().is_err()
                || self.player_factory_operator(firm).as_deref() != Some(plant.organization().as_str())
                || self.player_production_method(firm).is_none()
                || self.finance.auctions.last_sale(firm).is_some() || self.finance.auctions.state_owned(firm)
                || self.credit_center(plant).ok().as_deref() != Some(CENTER)
                || !self.industrial_principal(plant).is_some_and(|(_, owner, account)|
                    owner == firm && account == plant.account()) {
                return Vec::new();
            }
            return self.macro_economy.local.get(CENTER).and_then(|n| n.namdang.as_deref())
                .map_or_else(Vec::new, |book| vec![book.note()]);
        }
        if firm == "firm:assam_margherita" && self.economic_opening.industry_makum_survey() {
            use crate::formal_macro::assam::CENTER;
            let Some(line) = self.enterprises.lines.get(firm) else { return Vec::new() };
            let plant = &line.plant;
            if !plant.assam_site() || self.ensure_no_incomplete_day().is_err()
                || self.player_factory_operator(firm).as_deref() != Some(plant.organization().as_str())
                || self.player_production_method(firm).is_none()
                || self.finance.auctions.last_sale(firm).is_some()
                || self.finance.auctions.state_owned(firm)
                || self.credit_center(plant).ok().as_deref() != Some(CENTER)
                || !self.industrial_principal(plant).is_some_and(|(_, owner, account)|
                    owner == firm && account == plant.account()) {
                return Vec::new();
            }
            let Some(field) = self.macro_economy.local.get(CENTER).and_then(|n| n.assam.as_deref())
                else { return Vec::new() };
            let quote = self.player_quote_center().filter(|_| self.can_read_polity_record(&plant.polity))
                .and_then(|observer| self.market_quote_snapshot(&observer, CENTER, "coal"))
                .map(|q| (q.observed_minute, q.stock_milli(), q.unit_centimes));
            let stock = plant.shift_stock(self.enterprises.material_stock(firm),
                self.private_credit().sites.get(&plant.organization()));
            return field.makum_notes(quote, stock.remaining_material_milli("coal"),
                stock.inputs.get("coal").copied().unwrap_or_default());
        }
        if firm == crate::formal_enterprise::yuzovka_hearth::FIRM && self.economic_opening.industry_yuzovka_hearth()
            && self.player_factory_operator(firm).is_some() && self.player_production_method(firm).is_some() {
            let line = &self.enterprises.lines[firm];
            let center = self.credit_center(&line.plant).ok();
            let observer = self.player_quote_center();
            let quote = |good: &str| {
                if !self.can_read_polity_record(&line.plant.polity) { return None; }
                let q = self.market_quote_snapshot(observer.as_deref()?, center.as_deref()?, good)?;
                Some((q.observed_minute, q.stock_milli()))
            };
            let output = line.method_on(day)
                .filter(|_| day > 0 && self.macro_economy.last_settlement_hour() == day * 24)
                .and_then(|m| m.outputs_milli.get("pig_iron"))
                .and_then(|&kg| i64::from(kg).checked_mul(self.enterprises.industry_daily_batches.get(firm).copied().unwrap_or(0)));
            let ore = quote("iron_ore");
            let mut notes = crate::formal_enterprise::yuzovka_hearth::notes(output, ore, quote("pig_iron"));
            if self.economic_opening.industry_yuzovka_coal() && self.ensure_no_incomplete_day().is_ok()
                && center.as_deref() == Some(crate::formal_macro::yuzovka_coal::CENTER)
                && self.finance.auctions.last_sale(firm).is_none() && !self.finance.auctions.state_owned(firm)
                && self.player_factory_operator(firm).as_deref() == Some(line.plant.organization().as_str())
                && self.industrial_principal(&line.plant).is_some_and(|(op,owner,account)|
                    op == line.plant.organization() && owner == firm && account == "account:new_russia_yuzovka") {
                if let Some(charge) = self.macro_economy.local.get(crate::formal_macro::yuzovka_coal::CENTER)
                    .and_then(|node|node.yuzovka.as_deref()) {
                    notes.extend(charge.notes());
                    notes.extend(charge.oven_note(self.clock.snapshot().total_minutes));
                }
                if let Some(yard) = self.macro_economy.local.get(crate::formal_macro::yuzovka_coal::CENTER)
                    .and_then(|node|node.yuzovka_coke.as_deref()) {
                    notes.extend(yard.notes());
                }
            }
            if self.economic_opening.industry_ore_origin() {
                if let (Some(center), Some((minute, _))) = (center.as_deref(), ore) {
                    // A stale bulletin does not confer access to newer cargo.
                    if minute >= self.macro_economy.last_settlement_hour() * 60 {
                        let kg = self.macro_economy.kryvyi_receipts(center, minute);
                        notes.push(format!("第 {minute} 分钟公报时点，近期货票可证克里沃罗格矿到站至少 {kg} 千克。到站量不能证明本厂已收料或磷硫合格。"));
                    }
                }
            }
            return notes;
        }
        if day < 1 || self.macro_economy.last_settlement_hour() != day * 24
            || !matches!(firm, "firm:paris_clichy_1890" | "firm:branobel")
            || self.player_factory_operator(firm).is_none()
            || self.player_production_method(firm).is_none()
            || (!self.enterprises.industry_daily_batches.contains_key(firm)
                && !(firm == "firm:branobel" && self.economic_opening.industry_still_cost())) {
            return Vec::new();
        }
        if firm == "firm:paris_clichy_1890" {
            return self.macro_economy.local.get("market:center:place:paris")
                .map_or_else(Vec::new, |node| node.clichy_notes(day, self.economic_opening.industry_clichy_lighting()));
        }
        let Some(line) = self.enterprises.lines.get(firm) else { return Vec::new() };
        if !self.economic_opening.industry_branobel() { return Vec::new(); }
        let mut notes = Vec::new();
        if self.economic_opening.industry_still_cost() {
            let Some((op, _, account)) = self.industrial_principal(&line.plant) else { return notes };
            if self.ensure_no_incomplete_day().is_err() { return notes; }
            if let Some(works) = self.enterprise_opening.black_town.as_ref().filter(|_|self.field_owner(&line.plant)) {
                let center = crate::formal_macro::balakhany::CENTER;
                let public = self.player_quote_center().filter(|_|self.can_read_polity_record(&line.plant.polity))
                    .and_then(|observer|self.market_quote_snapshot(&observer,center,"industrial_chemicals"))
                    .map(|q|(q.observed_minute,q.stock_milli()));
                notes.extend(works.notes(&self.macro_economy,day,self.ledger.operating_cash(&account,firm),
                    self.enterprises.black_town_free,public));
            }
            if let Some(row) = self.enterprises.still_cost.as_ref().filter(|r|
                r.minute == day * MINUTES_PER_DAY && r.operator == op && r.account == account) {
                notes.extend(row.notes(day));
                if row.executed.is_some() {
                    if let Ok(statement) = self.player_factory_statement(firm) {
                        notes.push(format!("本班到账凭据 {} 分 · 新应收余额 {} 分 · 厂方付料 {} 分 · 厂方付薪 {} 分",
                            statement.current_cash, statement.current_due, statement.materials, statement.wages));
                    }
                }
            } else {
                notes.push("本班无可核对的清算前分项报价。".into());
            }
            if line.plant.branobel_original && line.state.operating_id() == Some("oil_refinery") {
                let stock = self.branobel_review_stock(line);
                let coal = stock.inputs.get("coal").copied().unwrap_or_default();
                let fuel = if coal == 0 { "前班留炉可用，首批不另取煤".to_owned() }
                    else { format!("每批需煤 {coal} 千克") };
                notes.push(format!("下班现有厂存 · 原油 {} 千克 · 煤 {} 千克 · {fuel}，长期重置仍按每批 500 千克煤估算",
                    stock.remaining_material_milli("crude_petroleum"), stock.remaining_material_milli("coal")));
            }
        }
        if !line.plant.branobel_original || !self.enterprises.industry_daily_batches.contains_key(firm) {
            return notes;
        }
        let rail = self.transport.baku_supply().0.filter(|lot| lot.day == day);
        let issued = rail.map_or(0, |lot| lot.issues.values().map(|r| r.kg).sum::<i64>());
        if let Some(b) = self.enterprises.branobel_batch {
            notes.push(format!("原机首批 · 原油 {} 千克 · 产煤油 {} 千克 · 工业化学品 0 千克",
                b.crude_kg, b.kerosene_kg));
            notes.push(format!("未分配 · 汽油 {} 千克 · 柴油馏分 {} 千克 · 润滑油 {} 千克 · 未明差额 {} 千克",
                b.gasoline_unallocated_kg, b.solar_oil_unallocated_kg, b.lubricants_unallocated_kg, b.unexplained_kg));
            notes.push(format!("残油 {} 千克 · 留炉 {} 千克 · 扣除铁路领用后未分配 {} 千克，未入货架",
                b.residual_unallocated_kg + b.retained_kg, b.retained_kg, b.residual_unallocated_kg - issued));
        } else {
            notes.push("原机首批未保留分项实产与留炉明细。".into());
        }
        if let Some(lot) = rail {
            let paid = lot.issues.values().map(|r| r.paid).sum::<i64>();
            notes.push(format!("铁路已领用并消耗 {issued} 千克 · 实付 {paid} 生丁"));
            if lot.withdrawn {
                notes.push("该批铁路供油已撤销，不能再购买。".into());
            } else if let Some(left) = lot.remaining() {
                notes.push(format!("未分配残油中，当日限铁路另购 {left} 千克。"));
            }
        }
        notes
    }

    pub fn player_production_method(&self, firm: &str) -> Option<&FacilityPmState> {
        let line = self.enterprises.lines.get(firm)?;
        self.player_controls_research(&line.plant.organization()).then_some(&line.state)
    }

    pub(crate) fn production_method(&self, firm: &str) -> Option<&FacilityPmState> {
        self.enterprises.lines.get(firm).map(|line| &line.state)
    }

    // A new investment needs today's operator even on an older opening.
    // Running an installed line confers no right to copy it.
    pub(super) fn can_expand_industrial_line(&self, plant: &crate::formal_enterprise::IndustrialPlant) -> bool {
        if !plant.allows_new_method_contract() { return false; }
        if plant.assam_site() && self.enterprises.lines.get(&plant.firm()).is_none_or(|line| line.plant.assam_original()) {
            return false;
        }
        let Some(operator) = self.verified_retrofit_operator(plant, self.private_credit(), None)
            else { return false };
        // Line::register leaves non-PM activities outside this catalogue.
        if catalog().method(&plant.recipe).is_err() { return true; }
        let Some(id) = self.production_method(&plant.firm()).and_then(|m| m.operating_id()) else {
            return false;
        };
        self.can_commission_method(&operator, plant, id)
    }

    pub(super) fn can_commission_method(&self, operator: &str,
        plant: &crate::formal_enterprise::IndustrialPlant, id: &str,
    ) -> bool {
        matches!(self.commission_status(operator, plant, id), CommissionStatus::Authorized)
    }

    pub(super) fn commission_status(&self, operator: &str,
        plant: &crate::formal_enterprise::IndustrialPlant, id: &str,
    ) -> CommissionStatus {
        use CommissionStatus::*;
        if !plant.allows_new_method_contract() { return Ineligible; }
        if self.funded_site_base(&plant.firm()).is_some()
            && self.verified_retrofit_operator(plant, self.private_credit(), None).as_deref() != Some(operator) {
            return Ineligible;
        }
        let Ok(method) = catalog().method(id) else {
            return if id == plant.recipe && catalog().method(&plant.recipe).is_err() { Authorized } else { Ineligible };
        };
        if method.recipe != plant.recipe || !self.organization_operating(operator)
            || self.private_credit().active_operator(operator) != Some(operator)
            || !crate::tech_pm::industrial::site_allows(plant.registered_key(), id) {
            return Ineligible;
        }
        let day = self.clock.current_day();
        if method.unlocked(self.clock, |tech| self.operator_pm_known_on(operator, plant, tech, day)) {
            return Authorized;
        }
        // A dated restriction or a failed site-specific adoption is not a study topic.
        if id != plant.recipe || self.clock.current_date().year < i64::from(method.available_from) {
            return Ineligible;
        }
        let mut missing = false;
        for tech in method.required_technologies() {
            if self.operator_pm_known_on(operator, plant, tech, day) { continue; }
            if self.technology_known_by(operator, tech, day) || crate::tech_pm::expansion::trial(tech).is_some() {
                return Ineligible;
            }
            missing = true;
        }
        if missing { MissingKnowledge } else { Ineligible }
    }

    /// The last settled shift is reproducible from the paid batch count and
    /// installed bill. Never book saleable co-products or spoilage a second time.
    pub fn production_shift(&self, firm: &str) -> Option<crate::tech_pm::ProductionShift<'_>> {
        let line = self.enterprises.lines.get(firm)?;
        if !self.player_controls_research(&line.plant.organization()) { return None; }
        let batches = *self.enterprises.industry_daily_batches.get(firm)?;
        if line.plant.shared_crew() && batches > 1 { return None; }
        if line.plant.salin_original_staff() && batches > line.plant.salin_batches_on(self.clock.current_day()) { return None; }
        Some(crate::tech_pm::ProductionShift {
            method: line.plant.method.as_deref()?,
            batches,
            scale: line.plant.batch_scale(),
        })
    }

    pub fn production_shift_sections(&self, firm: &str) -> Option<Vec<crate::tech_pm::ProductionShift<'_>>> {
        if let Some(shift) = self.production_shift(firm) { return Some(vec![shift]); }
        let line = self.enterprises.lines.get(firm)?;
        if !self.player_controls_research(&line.plant.organization()) || !line.plant.salin_original_staff() {
            return None;
        }
        let method = line.plant.method.as_deref()?;
        let batches = *self.enterprises.industry_daily_batches.get(firm)?;
        let first = line.plant.salin_batches_on(self.clock.current_day());
        if line.plant.shared_crew() {
            use crate::tech_pm::{ProductionMethod, ProductionShift};
            // Display the continuing output and losses without counting the same crew twice.
            static CONTINUATION: std::sync::OnceLock<ProductionMethod> = std::sync::OnceLock::new();
            let scale = line.plant.batch_scale();
            let mut sections = vec![ProductionShift { method, batches: 1, scale }];
            let continued = batches.min(first) - 1;
            if continued > 0 {
                let continuation = CONTINUATION.get_or_init(|| {
                    let mut view = (*method).clone();
                    view.labor.clear();
                    view
                });
                sections.push(ProductionShift { method: continuation, batches: continued, scale });
            }
            if batches > first { sections.push(ProductionShift { method, batches: batches - first, scale }); }
            return Some(sections);
        }
        Some(vec![
            crate::tech_pm::ProductionShift { method, batches: first, scale: 1 },
            crate::tech_pm::ProductionShift { method: catalog().method(&method.id).ok()?,
                batches: batches - first, scale: 1 },
        ])
    }

    pub(super) fn restore_production_methods(
        &mut self,
        mut saved: Option<BTreeMap<String, FacilitySnapshot>>,
    ) -> io::Result<()> {
        // Build 490 saved 14 groups. Only migrate a complete absence of
        // both new groups. A partially missing 491 roster is corrupt.
        let added = |recipe: &str| matches!(recipe, "oil_refinery" | "farm_maize");
        let legacy = saved.as_ref().is_some_and(|rows| !self.industrial_plants()
            .any(|(p, _)| added(&p.recipe) && rows.contains_key(&p.firm())));
        // A pre-495 save lacks this whole cohort. Never infer a missing
        // individual line in an otherwise upgraded save.
        let added_495 = |recipe: &str| matches!(recipe,
            "cotton_plantation" |
            "oil_press" |
            "flour_mill" |
            "freight_network" |
            "arms_factory" |
            "railway_works" |
            "blast_furnace" |
            "copper_smelter" |
            "glassworks" |
            "meat_processing" |
            "oil_well" |
            "soap_works" |
            "timber_camp" |
            "preserving");
        let before_495 = saved.as_ref().is_some_and(|rows| !self.industrial_plants()
            .any(|(p, _)| added_495(&p.recipe) && rows.contains_key(&p.firm())));
        let v4 = self.economic_opening.salin_opening();
        let mut lines = BTreeMap::new();
        for plant in self
            .enterprise_opening
            .industry
            .values()
            .chain(self.enterprises.workshops.values().map(|w| &w.plant))
            .chain(self.enterprises.construction.registered_plants())
        {
            if catalog().method(&plant.recipe).is_err() {
                continue;
            }
            let salin = plant.salin_site();
            let selected = if plant.chemnitz_site() { self.economic_opening.chemnitz_opening() }
                else if plant.rangoon_site() { self.economic_opening.rangoon_opening() }
                else if plant.langkat_site() { self.economic_opening.industry_works() }
                else if plant.assam_site() { self.economic_opening.industry_assam() }
                else if plant.namdang_site() { self.economic_opening.industry_namdang() }
                else if plant.eisenschmidt_site() { self.economic_opening.industry_baku_works() }
                else if plant.newark_tools_site() { self.economic_opening.industry_newark_tools() }
                else if plant.kashiwazaki_site() { self.economic_opening.industry_kashiwazaki() }
                else if plant.grozny_site() { self.economic_opening.industry_grozny() }
                else if plant.campina_site() { self.economic_opening.industry_campina() }
                else if salin { v4 } else if plant.kharkov_site() || plant.clichy_meter() {
                self.economic_opening.railway_works_opening()
            } else { self.economic_opening.donbas_opening() };
            if plant.historical_operator_site() && (!selected || !self.enterprise_opening.industry.get(&plant.firm())
                    .is_some_and(|original| std::ptr::eq(plant, original))) {
                return Err(invalid("historical installation outside the selected opening roster"));
            }
            let Some(rows) = saved.as_mut().filter(|_| v4 || !(legacy && added(&plant.recipe) || before_495 && added_495(&plant.recipe))) else {
                if salin {
                    let state = FacilityPmState::salin_opening(catalog())?;
                    lines.insert(plant.firm(), Line::install(plant, state)?);
                } else {
                    Line::register(&mut lines, plant)?;
                }
                continue;
            };
            let firm = plant.firm();
            let snapshot = rows
                .remove(&firm)
                .ok_or_else(|| invalid("missing production method"))?;
            let state = if salin {
                FacilityPmState::restore_salin(catalog(), snapshot, &self.ledger, self.clock)?
            } else {
                FacilityPmState::restore(catalog(), snapshot, &self.ledger, self.clock)?
            };
            let seller = Ledger::market_account_id(
                &self
                    .macro_economy
                    .markets()
                    .get(&plant.polity)
                    .ok_or_else(|| invalid("unknown plant market"))?
                    .id,
            );
            for job in state.contracts() {
                if job.scale != plant.batch_scale()
                    || !job.contractor_is(&seller)
                    || job.started_minute % MINUTES_PER_DAY != 0
                {
                    return Err(invalid("invalid site retrofit contract"));
                }
            }
            if state.retrofit().is_some()
                && state.as_of_minute() != self.clock.current_day() * MINUTES_PER_DAY
            {
                return Err(invalid("stale retrofit countdown"));
            }
            lines.insert(firm, Line::install(plant, state)?);
        }
        if saved.is_some_and(|rows| !rows.is_empty()) {
            return Err(invalid("orphan production method"));
        }
        self.enterprises.lines = lines;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn validate_method_technology(&self) -> io::Result<()> {
        self.validate_method_technology_with_credit(self.private_credit())
    }

    pub(super) fn validate_method_technology_with_credit(&self,
        credit: &super::finance::private_credit::PrivateCredit) -> io::Result<()> {
        self.validate_construction_method_technology()?;
        for line in self.enterprises.lines.values() {
            let mut previous = line.plant.opening_method_id();
            for job in line.state.contracts() {
                self.signed_method(&line.plant, credit, previous, job)?;
                previous = &job.target_id;
            }
        }
        Ok(())
    }

    pub(super) fn settle_production_methods(&mut self) -> io::Result<()> {
        if !crate::runtime_perf::production_methods_summary_enabled() {
            return self.settle_production_methods_traced(&mut ());
        }
        let mut trace = ReviewRecording::default();
        self.settle_production_methods_traced(&mut trace)?;
        // On a complete pass each reviewed factory is either already converting,
        // filtered before site_options, or evaluated. No second factory scan.
        let s = &mut trace.totals;
        s.eligibility_exits = s.factories_reviewed - s.active_retrofits - s.evaluated;
        // settle_day assigned this boundary to self.clock. Its enclosing TIMING
        // cursor uses boundary - 15 even on the first or a multi-day advance.
        crate::runtime_perf::production_methods_summary(
            self.clock.snapshot().total_minutes - 15, trace.totals,
        );
        Ok(())
    }

    fn settle_production_methods_traced(&mut self, trace: &mut impl ReviewTrace) -> io::Result<()> {
        self.method_round(trace, &mut ReviewInputs::default())
    }

    pub(super) fn machine_interest_milli(&mut self, measured: Option<&BTreeMap<String, (i64, bool)>>, close: i64,
        measured_still: Option<crate::formal_enterprise::IndustrialPlant>)
        -> io::Result<BTreeMap<String, i64>> {
        let mut result = BTreeMap::new();
        if !self.economic_opening.baku_rail() { return Ok(result); }
        let crisis = self.dynamic_crises.industry_effects(self.clock.current_day() + 1);
        let mut book = MachineInterest { measured_still, ..Default::default() };
        if self.economic_opening.industry_shift_orders() {
            if close != (self.clock.current_day() + 1) * MINUTES_PER_DAY {
                return Err(invalid("machine inquiry outside the closing shift"));
            }
            book.close = Some(close);
        }
        let routed = self.economic_opening.donbas_rail();
        let mut ordinary = BTreeMap::<String, i64>::new();
        let mut restart = BTreeMap::new();
        let mut staffed = BTreeSet::new();
        for (firm, line) in &self.enterprises.lines {
            let plant = &line.plant;
            let Some(&lot) = plant.outputs.get("machinery").filter(|&&q| q > 0) else { continue };
            let mut capacity = self.machine_shift_batches(plant, &crisis);
            if capacity <= 0 { continue; }
            let Ok(center) = self.credit_center(plant) else { continue };
            if !self.macro_economy.local.contains_key(&center) { continue; }
            let base = self.macro_economy.commission_batches(&center, "machinery", lot);
            let Some((operator, _)) = self.industrial_shift_principal(plant) else { continue };
            if !self.organization_operating(&operator) { continue; }
            let mut ready = true;
            if let Some(rows) = measured {
                let Some(&(quoted, on_shelf)) = rows.get(firm) else { continue };
                capacity = capacity.min(quoted);
                ready = on_shelf;
                if ready { staffed.insert(center.clone()); }
            }
            if !routed {
                let scheduled = ordinary.entry(center.clone()).or_default();
                *scheduled = (*scheduled).max(base.min(capacity).saturating_mul(lot));
            }
            if base >= capacity { continue; }
            let source = MachineSource { firm: firm.clone(), operator, lot, ready,
                tranche_ready: measured.is_some() && ready && !plant.is_market_opening()
                    && !plant.registered_key().is_empty() && line.state.current_id() == plant.opening_method_id(),
                free_batches: capacity - base, scheduled: base.saturating_mul(lot) };
            // Only one named line per market receives the residual, even when
            // several manufacturers share this shelf and its outstanding book.
            let candidates = if ready { &mut book.sources } else { &mut restart };
            if candidates.get(&center).is_none_or(|old|
                old.free_batches.saturating_mul(old.lot) < source.free_batches.saturating_mul(lot)) {
                candidates.insert(center, source);
            }
        }
        // A conditional one-batch materials request may only stand in for
        // a warehouse with no solvent, stocked workshop this morning.
        for (center, seller) in restart {
            if !staffed.contains(&center) { book.sources.insert(center, seller); }
        }
        if book.sources.is_empty() { return Ok(result); }
        if routed {
            book.shelves = self.machine_shelves(book.sources.keys());
        } else {
            (book.offers, book.protected_local) = self.machine_offer_bound();
            for amount in ordinary.into_values() {
                book.offers = book.offers.saturating_add(amount);
            }
        }
        (book.waiting, book.occupied) = self.equipment_owners_waiting();
        let mut inputs = ReviewInputs { interest: Some(book), ..Default::default() };
        self.method_round(&mut (), &mut inputs)?;
        let mut book = inputs.interest.unwrap();
        for request in book.chosen.values() {
            let seller = &book.sources[&request.source];
            let target = result.entry(seller.firm.clone()).or_insert(0i64);
            *target = (*target).max(seller.scheduled.saturating_add(request.batches.saturating_mul(seller.lot)));
        }
        if measured.is_some() && self.economic_opening.industry_machine_cooperation() {
            self.cooperative_shifts(&mut book, &mut result)?;
        }
        Ok(result)
    }

    fn method_round(&mut self, trace: &mut impl ReviewTrace, inputs: &mut ReviewInputs) -> io::Result<()> {
        // Detach the component while receipts and local stocks change.
        // Keep the saved shift's output coefficient available before detaching lines.
        const PARIS: &str = "market:center:place:paris";
        if self.economic_opening.joint_industry_rules() && !self.economic_opening.industrial_feeders() {
            inputs.paris_industrial_power = self.macro_economy.local.get(PARIS)
                .map(|node| self.retrofit_industrial_power(PARIS, node));
        }
        let mut lines = std::mem::take(&mut self.enterprises.lines);
        trace.phase(|s| &mut s.supplier_index_time);
        let mut suppliers = BTreeMap::new();
        for (firm, line) in &lines {
            if line.state.retrofit().is_some() {
                if let Some(operator) = self.private_credit().active_operator(&line.plant.organization()) {
                    *inputs.installing.entry(operator.to_owned()).or_default() += 1;
                }
                continue;
            }
            if self.enterprises.stopped.contains(firm)
                || self.enterprises.construction.removed(firm)
            {
                continue;
            }
            let center = match self.credit_center(&line.plant) {
                Ok(center) => center,
                Err(_) if line.plant.requires_still_market() => continue,
                Err(_) => self.macro_economy.markets()[&line.plant.polity].id.clone(),
            };
            for good in line.plant.outputs.keys() {
                suppliers
                    .entry((center.clone(), good.clone()))
                    .or_insert_with(BTreeSet::new)
                    .insert(firm.clone());
            }
        }
        trace.end();
        let queue_enabled = self.economic_opening.industry_retrofit_queue();
        let sequence = if queue_enabled && inputs.interest.is_none() {
            let occupied = inputs.kit_organizations.get_or_insert_with(|| self.pending_kit_organizations());
            let (queue, sequence) = retrofit_queue::Queue::open(self, &lines, occupied);
            inputs.queue = Some(queue);
            Some(sequence)
        } else { None };
        let mut review = |firm: &String, line: &mut Line, inputs: &mut ReviewInputs| {
                if !inputs.queue.as_ref().is_some_and(|q| q.residual()) {
                    trace.count(|s| s.factories_reviewed += 1);
                }
                let was_installing = line.state.retrofit().is_some();
                if inputs.interest.is_some() && (was_installing || line.plant.is_market_opening()
                    || self.enterprises.stopped.contains(firm)) {
                    return Ok(());
                }
                let result = self.review_method_in_round(firm, line, &suppliers, inputs, trace);
                if was_installing != line.state.retrofit().is_some() {
                    if let Some(operator) = self.private_credit().active_operator(&line.plant.organization()) {
                        let n = inputs.installing.entry(operator.to_owned()).or_default();
                        if was_installing { *n -= 1; } else { *n += 1; }
                    }
                }
                // All normal early returns (and Err) close the current phase.
                trace.end();
                result
        };
        // Restore the detached lines even if either pass returns an error.
        let result = if let Some(sequence) = sequence {
            sequence.into_iter().try_for_each(|firm| {
                review(&firm, lines.get_mut(&firm).unwrap(), inputs)
            }).and_then(|()| {
                inputs.queue.as_mut().unwrap().remaining().into_iter().try_for_each(|firm| {
                    review(&firm, lines.get_mut(&firm).unwrap(), inputs)
                })
            })
        } else {
            lines.iter_mut().try_for_each(|(firm, line)| review(firm, line, inputs))
        };
        self.enterprises.lines = lines;
        if result.is_ok() && inputs.interest.is_none() {
            self.org_registry.allocation.review_kit_returns(self.clock.current_day(), std::mem::take(&mut inputs.uneconomic));
        }
        result
    }

    #[cfg(test)]
    fn review_method(
        &mut self,
        firm: &str,
        line: &mut Line,
        suppliers: &BTreeMap<(String, String), BTreeSet<String>>,
    ) -> io::Result<()> {
        self.review_method_in_round(firm, line, suppliers, &mut ReviewInputs::default(), &mut ())
    }

    // Both the end-of-day installer and the project view value the paid kit
    // at current local prices. Its purchase price has already been settled.
    fn conversion_decision<'a>(
        &self, line: &Line, org: &str, options: &'a crate::tech_pm::ProductionMethodCatalog,
        terms: &LocalTerms<'_>, knows: impl Fn(&str) -> bool,
        node: &crate::formal_macro::LocalMarket, cash: i64, paid_target: Option<(&str, stores::Inputs)>,
        measured_still: Option<&crate::formal_enterprise::IndustrialPlant>,
    ) -> io::Result<crate::tech_pm::Decision<'a>> {
        let plant = &line.plant;
        // Only this shift's material feasibility can use the retained charge.
        // The daily margin and working-capital reserve still use the installed bill.
        let field = self.field_owner(plant);
        let sales = self.black_town_sales(plant);
        let measured = measured_still.filter(|s| (field || plant.branobel_original && s.branobel_original)
            && s.site() == plant.site() && s.firm() == plant.firm());
        let reviewed = if plant.unclassified_still_batches > 0 {
            Some(plant.shift_stock(self.enterprises.material_stock(&plant.firm()),
                self.private_credit().sites.get(&plant.organization())))
        } else {
            ((plant.branobel_original || field || sales.is_some()) && measured.is_none())
                .then(|| self.branobel_review_stock(line))
        };
        let original_stock = measured.or(reviewed.as_ref());
        // Both methods draw on the same verified balance, never on each other.
        // Only consult mill stores for a shelf shortfall. Keep full replacement prices.
        let installed_stock = std::cell::OnceCell::new();
        let paid_fuel = |good: &str| -> u64 {
            if !self.economic_opening.industry_installed_fuel() { return 0; }
            installed_stock.get_or_init(|| {
                let firm = plant.firm();
                if plant.organization() != org { return None; }
                let site = self.private_credit().sites.get(org);
                let (operator, _, account) = self.industrial_principal(plant)?;
                if site.is_some_and(|s| s.organization != org || s.firm != firm
                    || s.site != plant.site() || s.operator != operator || s.settlement_account != account)
                    || site.is_none() && (operator != org || account != plant.account())
                { return None; }
                // The site balance already nets withdrawals and disposals,
                // including material transferred with an acquired factory.
                Some(plant.shift_stock(self.enterprises.material_stock(&firm), site))
            }).as_ref().map_or(0, |s| s.remaining_material_milli(good).max(0) as u64)
        };
        let field_quote = if !field { None } else if let Some(current) = measured {
            current.balakhany_cost
        } else {
            let at = self.clock.current_day() * MINUTES_PER_DAY;
            node.balakhany.as_ref().and_then(|pipe|pipe.last_quote(at)).or_else(||
                self.enterprises.still_cost.as_ref().filter(|r|r.minute == at && r.account == "account:branobel"
                    && r.operator == org && r.commission_batches.is_some_and(|v|v > 0)).and_then(|r|r.field_quote))
        };
        let available = |id: &str| {
            node.goods
                .get(id)
                .map_or(0, |g| (g.inventory * 1000.).floor() as u64)
        };
        let fuel_gap = |id: &str, qty: u32, batches: u16| {
            if !matches!(id, "coal" | "coke" | "kerosene" | "crude_petroleum") {
                return 0;
            }
            let gap = (u64::from(qty) * u64::from(batches)).saturating_sub(available(id));
            if gap == 0 { 0 } else { gap.saturating_sub(paid_fuel(id)) }
        };
        options.evaluate_supplied(
            &line.state,
            self.clock,
            knows,
            terms,
            HORIZON,
            |m| {
                if m.id == "arms_factory.field_sets" && m.id != line.state.current_id()
                    && (self.verified_retrofit_operator(plant, self.private_credit(), None)
                            .is_none_or(|operator| !self.arsenal_pattern_eligible(&operator, true))
                        || self.administration().get(plant.district_id)
                            .and_then(|r|r.controlling_government_org_id.as_deref())
                            .and_then(|o|self.active_opponent(o)).is_none()) {return None}
                if m.id != line.state.current_id() && !crate::tech_pm::industrial::site_allows(plant.registered_key(), &m.id) { return None; }
                if m.id == line.state.current_id() {
                    return m
                        .inputs_milli
                        .iter()
                        .all(|(id, &qty)| {
                            if let Some(stock) = original_stock {
                                let required = stock.inputs.get(id).copied().unwrap_or(0) as u64;
                                if sales.is_some() {
                                    // An input shortage on a later line does not idle the first still.
                                    return available(id).saturating_add(stock.remaining_material_milli(id) as u64) >= required;
                                }
                                return available(id).saturating_add(stock.remaining_material_milli(id) as u64)
                                    >= required * u64::from(m.batches_per_day);
                            }
                            fuel_gap(id, qty, m.batches_per_day) == 0
                        })
                        .then_some(0);
                }
                // Upper bound before requesting routes. A paid order can only authorize its own bill.
                (i64::from(m.retrofit_centimes) <= cash.min(MAX_AMOUNT - node.receipts_due)
                    && paid_target.is_none_or(|(target, inputs)| target == m.id && !matches!(inputs, stores::Inputs::Missing)))
                .then_some(0)
            },
            |m| {
                // V164. The kit supplies only newly introduced fuels. Compare
                // each ordinary line at its own scale and daily batch count.
                // Dedicated stills retain their separate tank and firing rules.
                if self.economic_opening.industry_retail_lamps() && original_stock.is_none()
                    && !plant.assam_original() && m.id != line.state.current_id() {
                    for (id, &qty) in &m.inputs_milli {
                        if !plant.inputs.contains_key(id) { continue; }
                        let gap = fuel_gap(id, qty, m.batches_per_day);
                        if gap > 0 {
                            let name = self.macro_economy.commodity_info(id).map_or(id.as_str(), |v| v.0);
                            return Err(invalid(format!("{SHARED_FUEL_WAIT}，{name}尚缺 {gap} 千克")));
                        }
                    }
                }
                let mut daily = m.daily_account(terms)?;
                let catalogue_payroll = daily.payroll_milli;
                if let Some(payroll) = plant.salin_payroll_milli(m, terms) {
                    daily.payroll_milli = payroll;
                }
                if let (Some(book), Some(stock)) = (&sales, original_stock) {
                    let active = m.id == line.state.current_id();
                    let requested = match paid_target {
                        Some((id, stores::Inputs::Quote(q))) if !active && m.id == id => q,
                        _ => 0,
                    };
                    return Ok(book.operating_day(m, active && plant.branobel_original, node,
                        stock, active, field_quote, daily.payroll_milli, catalogue_payroll, requested));
                }
                // Use the same landed input prices and fractional output quotes as dispatch.
                let value = |basket: &BTreeMap<String, u32>, buying: bool| {
                    let per_batch = basket
                        .iter()
                        .map(|(id, &qty)| {
                            let row = node.goods[id];
                            let price = if buying {
                                row.input_price()
                            } else {
                                row.unit_price()
                            };
                            if buying && m.id == line.state.current_id() {
                                price * plant.charge_milli(id, i64::from(qty))
                            } else { price * f64::from(qty) }
                        })
                        .sum::<f64>();
                    let saving = if buying {
                        field_quote.zip(basket.get("crude_petroleum")).map_or(0.,|(quote,&kg)|
                            quote.saving_milli(i64::from(kg)*i64::from(m.batches_per_day),
                                node.goods["crude_petroleum"].input_price()))
                    } else { 0. };
                    (per_batch * f64::from(m.batches_per_day) - saving).round() as i128
                };
                daily.inputs_milli = value(&m.inputs_milli, true);
                daily.revenue_milli = if plant.original_still_batches() > 0 && m.id == line.state.current_id() {
                    m.outputs_milli.iter().map(|(good, &qty)| {
                        let sold = plant.output_lots(good, i64::from(qty)).total(i64::from(m.batches_per_day));
                        node.goods[good].unit_price() * sold as f64
                    }).sum::<f64>().round() as i128
                } else { value(&m.outputs_milli, false) };
                Ok(daily)
            },
        )
    }

    // On-demand only. A changed margin can postpone installation, but it
    // cannot reverse a settled purchase or release the equipment to market.
    pub(super) fn delivered_equipment_status(
        &self, org: &str, operator: &str, expansion: Option<(&str, i64)>,
    ) -> String {
        self.assess_equipment(org, operator, expansion, &mut None, None)
    }

    // None means a physical, financial or legal prerequisite is missing.
    pub(super) fn kit_return(&self, org: &str, operator: &str) -> Option<bool> {
        let mut profitable = None;
        self.assess_equipment(org, operator, None, &mut profitable, None);
        profitable
    }

    fn assess_equipment(
        &self, org: &str, operator: &str, expansion: Option<(&str, i64)>, profitable: &mut Option<bool>,
        inquiry: Option<&mut i64>,
    ) -> String {
        let Ok(plant) = self.credit_plant(org) else { return "场址未登记".into() };
        let firm = plant.firm();
        let site = self.private_credit().sites.get(org);
        if self.enterprises.construction.removed(&firm) { return "场址已撤除".into(); }
        if self.administrative_state.get(plant.district_id).is_some_and(|s| s.contested) {
            return "待场址争议解除".into();
        }
        let lines = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
        if let Some((destination, amount)) = expansion {
            if self.credit_center(plant).ok().as_deref() != Some(destination) {
                return "设备目的地与场址所属市场不符".into();
            }
            if self.enterprises.stopped.contains(&firm) { return "待工厂复工".into(); }
            if site.is_some_and(|s| s.operator != org || s.status != EnterpriseStatus::Operating) {
                return "待原买方恢复经营".into();
            }
            if site.map_or(lines, |s| s.peak_capacity) >= 1000 { return "场址产能已达上限".into(); }
            if site.is_some_and(|s| s.equipment_value > MAX_AMOUNT - amount) {
                return "设备价值超出场址可登记上限".into();
            }
            if !self.can_expand_industrial_line(plant) {
                return "扩产设备已到，待当日扩建授权".into();
            }
            return "待扩产设备入账".into();
        }
        let Some(order) = self.pending_kit(org) else { return "待核对改装合同".into() };
        if order.staged() {
            let options = catalog().site_options(&plant.recipe, order.lines, plant.batch_scale());
            if let Ok(target) = options.method(&order.target) {
                let left = i64::from(target.equipment_milli.get("machinery").copied().unwrap_or(0)) - order.machinery;
                if left > 0 {
                    return format!("已付 {:.3} 组，仍须购买 {:.3} 组，未齐不能安装",
                        order.machinery as f64 / 1000., left as f64 / 1000.);
                }
            }
        }
        if !order.ready { return "待核对整套交付与原付款人经营权".into(); }
        if lines != i64::from(order.lines) {
            return format!("合同覆盖 {} 条产线，现有 {lines} 条，规模不符", order.lines);
        }
        let Some(line) = self.enterprises.lines.get(&firm) else { return "未登记生产线".into() };
        let Some(owner) = self.organization(operator).and_then(|o| o.firm.as_deref()) else {
            return "待确认经营主体".into();
        };
        if self.player_directs(operator) && self.enterprises.stopped.contains(owner) {
            return "待经营方解除停工".into();
        }
        let payer = site.map_or_else(|| plant.account(), |s| s.settlement_account.clone());
        let Some(balance) = self.ledger.default_account(owner).filter(|b| b.account_id == payer)
            else { return "待核对经营方结算账户".into() };
        let currency = self.organization_currency(operator);
        let unpaid = self.wages.unpaid_for(&payer);
        if unpaid > 0 {
            return format!("须先补发欠薪 {}", currency.ledger_amount(i128::from(unpaid)));
        }
        let cash = balance.available - self.ledger.dividend_guard(&payer, &firm);
        let options = catalog().site_options(&plant.recipe, order.lines, plant.batch_scale());
        let (Ok(active), Ok(target)) = (options.method(line.state.current_id()), options.method(&order.target))
            else { return "套件与当前生产线不匹配".into() };
        if !order.matches_bill(active, target) { return "到厂物料与改装清单不符".into(); }
        if self.verified_retrofit_operator(plant, self.private_credit(), None).as_deref() != Some(operator) {
            return "待确认改装签约日经营权".into();
        }
        let known = |id: &str| self.operator_pm_known_on(operator, plant, id, self.clock.current_day());
        if !target.unlocked(self.clock, known) { return "待目标工艺技术与年代条件满足".into(); }
        if !crate::tech_pm::industrial::site_allows(plant.registered_key(), &target.id) {
            return "场址不允许目标工艺".into();
        }
        let fee = i64::from(target.retrofit_centimes);
        if cash < fee || cash <= 0 {
            return format!("安装费 {}，扣除分红留款后可用 {}", currency.amount(fee), currency.amount(cash));
        }
        let market = &self.macro_economy.markets()[&plant.polity].id;
        let registered = self.administrative_market_book.as_ref().and_then(|b| b.plant_market(plant, market));
        if plant.grozny_site() && registered.is_none() { return "格罗兹尼厂挂牌待接运".into(); }
        if plant.campina_site() && registered.is_none() { return "坎皮纳厂挂牌待接运".into(); }
        let center = registered.unwrap_or(market);
        let Some(node) = self.macro_economy.local.get(center) else { return "待场址接入市场".into() };
        if fee > MAX_AMOUNT - node.receipts_due { return "待当地市场结清应收款".into(); }
        // One balance for both the physical gap and the cash still due.
        // An old still's next firing charge cannot start the replacement.
        let usable = if inquiry.is_some() && self.economic_opening.industry_still_cash()
            && self.field_owner(plant) && operator == org && owner == firm.as_str()
            && site.is_none_or(|s| s.operator == operator && s.organization == org && s.firm == firm
                && s.site == plant.site() && s.status == EnterpriseStatus::Operating
                && s.settlement_account == payer)
        {
            let mut paid = plant.shift_stock(self.enterprises.material_stock(&firm), site);
            self.include_field_stock(&mut paid);
            Some(paid)
        } else { None };
        let inputs = match self.still_start_gap(plant, operator, &order.key, target, center, usable.as_ref()) {
            Some((_, q)) if inquiry.is_some() && q > 0 => stores::Inputs::Quote(q),
            Some((gap, _)) => return gap,
            None if inquiry.is_some() => return String::new(),
            None => stores::Inputs::Ready,
        };
        let wage_bp = self.dynamic_crises.industry_effects(self.clock.current_day()).wage_bp(plant.district_id);
        let wages = self.macro_economy.pm_wages(center, &plant.recipe, wage_bp);
        let terms = LocalTerms {
            unit_centimes: &|id| node.goods.get(id).map(|g| g.price_centimes),
            hourly_wage_milli: &wages,
            available_electricity_milli: if self.economic_opening.industrial_feeders() {
                self.macro_economy.industrial_supply_kwh(center, &firm)
            } else { self.retrofit_industrial_power(center, node) },
        };
        if inquiry.is_some() && (self.org_registry.allocation.kit_stored(&order.key)
            || self.verify_kit_payment(&order, &payer, plant).is_err()
            || !stores::can_fund_start(target, &terms, node, cash - fee, usable.as_ref())) {
            return String::new();
        }
        let Ok(decision) = self.conversion_decision(line, org, &options, &terms, known, node, cash, Some((&order.target, inputs)), None)
            else { return "待核对现有产线成本与报价".into() };
        if let (Some(request), stores::Inputs::Quote(q)) = (inquiry, inputs) {
            if decision.recommended_id() == order.target && decision.estimates.iter().any(|e|
                e.method_id == order.target && e.daily.margin_milli() > 0 && e.horizon_gain_milli > 0) {
                *request = q;
            }
            return String::new();
        }
        if crate::tech_pm::industrial::installed_hull(active).is_some()
            && self.occupied_merchant_hulls(&plant.account()) != 0 {
            return "待已承运船舶全部返航".into();
        }
        if let Some(est) = decision.estimates.iter().find(|e| e.method_id == order.target) {
            if est.horizon_gain_milli <= 0 {
                if decision.estimates.iter().any(|e| e.method_id == line.state.current_id()) {
                    *profitable = Some(false);
                }
                return format!("按当前价格，{HORIZON} 天增益不能覆盖安装费及停产损失，待行情变化");
            }
        } else {
            return match decision.unavailable.iter().find(|(id, _)| *id == order.target).map(|(_, reason)| reason.as_str()) {
                Some("insufficient electricity or no local power quote") if self.economic_opening.industrial_feeders() => {
                    let supply = terms.available_electricity_milli;
                    let need = u64::from(target.inputs_milli.get("electricity_service").copied().unwrap_or(0))
                        * u64::from(target.batches_per_day);
                    if supply == 0 { "待核实本厂接线和工业供电".into() }
                    else if supply < need { format!("本厂每日可用 {supply} 千瓦时，新工艺需 {need} 千瓦时") }
                    else { "待本厂用电报价".into() }
                }
                Some("insufficient electricity or no local power quote") => "待当地供电及电价满足新工艺".into(),
                Some(r) if r.starts_with("missing wage") => "待当地工种工资报价".into(),
                Some(r) if r.starts_with(SHARED_FUEL_WAIT) => r.into(),
                Some("insufficient supply or missing equipment quote") => "待军工生产资格与交战条件满足".into(),
                Some(_) => "待当地投入品及产品报价齐备".into(),
                None => "现有工艺不能直接改为合同工艺".into(),
            };
        }
        *profitable = Some(decision.recommended_id() == order.target);
        "当前符合安装条件，待日结复核".into()
    }

    fn review_method_in_round(
        &mut self,
        firm: &str,
        line: &mut Line,
        suppliers: &BTreeMap<(String, String), BTreeSet<String>>,
        inputs: &mut ReviewInputs,
        trace: &mut impl ReviewTrace,
    ) -> io::Result<()> {
        let plant = &line.plant;
        let clock = self.clock;
        let residual = inputs.queue.as_ref().is_some_and(|q| q.residual());
        macro_rules! observe {
            ($stage:literal, $reason:literal $(, $key:literal => $value:expr)*) => {{
                #[cfg(feature = "cycle-observer")]
                if inputs.interest.is_none() {
                    eprintln!("{}", format!("CYCLE_RETROFIT_REVIEW {}", serde_json::json!({
                        "day": clock.current_day(), "firm": firm, "residual": residual,
                        "stage": $stage, "reason": $reason $(, $key: $value)*
                    })));
                }
            }};
        }
        if !plant.allows_new_method_contract() {
            observe!("eligibility", "site_restricted");
            return Ok(());
        }
        let now = clock.snapshot().total_minutes;
        let org = plant.organization();
        if let Some(job) = line.state.retrofit() {
            trace.phase(|s| &mut s.active_retrofit_time);
            trace.count(|s| s.active_retrofits += 1);
            let paid = self.signed_method(plant, self.private_credit(), line.state.current_id(), job)?;
            line.state.advance(catalog(), clock, |id| paid.required_technologies().any(|tech| tech == id))?;
            if line.state.retrofit().is_none() {
                trace.count(|s| s.completed_retrofits += 1);
                let base = self
                    .enterprise_opening
                    .industry
                    .get(firm)
                    .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
                    .or_else(|| self.enterprises.construction.plant(firm))
                    .ok_or_else(|| invalid("missing commissioned factory"))?;
                let carry = self.enterprises.material_stock(firm).unwrap_or_else(|| plant.initial_materials());
                line.state.retain_commissioned_stock(carry);
                line.plant = Line::project(base, &line.state)?;
                line.project_salin_transfer(self.private_credit(), self.economic_opening.industry_still_credit());
                observe!("conversion", "completed", "target" => line.state.current_id());
                // For sites yet to produce, the projected bill supplies the first opening balance.
                if self
                    .enterprises
                    .industry_batches
                    .as_ref()
                    .is_some_and(|b| b.contains_key(firm))
                {
                    let stocks = self
                        .enterprises
                        .industry_materials_milli
                        .get_or_insert_with(BTreeMap::new);
                    if line.plant.initial_materials().is_empty() {
                        stocks.remove(firm);
                    } else {
                        stocks.insert(firm.into(), line.plant.initial_materials().clone());
                    }
                } else if let Some(stocks) = self.enterprises.industry_materials_milli.as_mut() {
                    // A pre-first-shift auction may already have reduced this lot.
                    // Its remaining balance is now in the commissioning snapshot.
                    stocks.remove(firm);
                }
            }
            return Ok(());
        }
        trace.phase(|s| &mut s.eligibility_time);
        let credit = &self.finance.private_credit;
        let site = credit.sites.get(&org);
        if self.enterprises.construction.removed(firm)
            || self
                .administrative_state
                .get(plant.district_id)
                .is_some_and(|s| s.contested)
            || site.is_some_and(|s| {
                !matches!(
                    s.status,
                    EnterpriseStatus::Operating | EnterpriseStatus::Acquired
                )
            })
        {
            observe!("eligibility", "site_unavailable");
            return Ok(());
        }
        let Some(authority) = self.verified_retrofit_operator(plant, credit, None) else {
            observe!("eligibility", "no_verified_operator");
            return Ok(());
        };
        let operator = authority.as_str();
        observe!("authority", "verified_operator", "operator" => operator);
        let known = |id: &str| self.operator_pm_known_on(operator, plant, id, clock.current_day());
        let payer = site.map_or_else(|| plant.account(), |s| s.settlement_account.clone());
        let Some(owner) = self
            .organization(operator)
            .and_then(|o| o.firm.as_deref())
        else {
            observe!("eligibility", "no_owner");
            return Ok(());
        };
        if self.player_directs(operator) && self.enterprises.stopped.contains(owner) {
            observe!("eligibility", "player_stop");
            return Ok(());
        }
        let Some(cash) = self
            .ledger
            .default_account(owner)
            .filter(|b| b.account_id == payer)
            .map(|b| b.available - self.ledger.dividend_guard(&payer, firm))
        else {
            observe!("eligibility", "no_payer_account");
            return Ok(());
        };
        let lines = site.map_or(plant.daily_capacity, |s| s.daily_capacity);
        if !(1..=1000).contains(&lines) || cash <= 0 {
            observe!("eligibility", "capacity_or_cash", "lines" => lines, "cash" => cash);
            return Ok(());
        }
        let scale = plant.batch_scale();
        let mut family = catalog()
            .methods()
            .filter(|m| m.recipe == plant.recipe && m.id != line.state.current_id());
        if !family.any(|m| {
            m.unlocked(clock, known)
                && i64::from(m.retrofit_centimes) * lines <= cash * i64::from(scale)
        }) {
            observe!("eligibility", "no_unlocked_affordable_method");
            return Ok(());
        }
        observe!("eligibility", "unlocked_affordable_method");
        let kit_organizations = inputs.kit_organizations
            .get_or_insert_with(|| self.pending_kit_organizations());
        let pending = if kit_organizations.contains(&org) {
            self.pending_kit(&org)
        } else {
            None
        };
        // Custody survives a loss of authority. A blocked project is neither
        // a new order nor an economic loss to count against its paid lots.
        if let Some(order) = &pending {
            let target = catalog().method(&order.target)?;
            if target.recipe != plant.recipe
                || !crate::tech_pm::industrial::site_allows(plant.registered_key(), &order.target)
                || !target.unlocked(clock, known) {
                observe!("eligibility", "pending_target_blocked", "target" => order.target);
                return Ok(());
            }
        }
        if residual && pending.as_ref().is_some_and(|o| o.ready || !o.staged()) {
            observe!("eligibility", "not_staged_remainder");
            return Ok(());
        }
        if (residual || pending.as_ref().is_some_and(|o| o.staged() && !o.ready))
            && inputs.queue.as_ref().is_some_and(|q|
                !q.same_project(firm, pending.as_ref().map(|o| o.key.as_str())))
        {
            observe!("eligibility", "project_changed");
            return Ok(());
        }
        let preview = inputs.interest.as_ref().and_then(|book| book.close)
            .filter(|_| pending.as_ref().is_some_and(|o| o.staged() && !o.ready));
        let continuation = if let Some(order) = pending.as_ref().filter(|o| o.staged() && !o.ready) {
            let options = catalog().site_options(&plant.recipe, order.lines, scale);
            let method = options.method(&order.target)?;
            if (inputs.interest.is_none() && self.player_directs(operator)) || order.lines != lines as u32 {
                observe!("eligibility", "manual_or_resized");
                return Ok(());
            }
            let Some(balance) = self.staged_balance_for_shift(plant, method, order.lines, Some(order), preview) else {
                observe!("eligibility", "no_staged_balance");
                return Ok(());
            };
            Some(balance)
        } else { None };
        if let Some(book) = &inputs.interest {
            if continuation.is_none() && (book.occupied.contains(&org) || book.waiting.contains(owner))
                || self.ledger.machine_holds().any(|(_, account, _)| account == payer)
                || !self.machine_interest_buyer(&org, owner, operator)
                || self.union_shift(operator).is_some_and(|s| s.striking > 0)
                || continuation.is_none() && self.allocation_room(operator) <= inputs.installing.get(operator).copied().unwrap_or(0)
                || self.industrial_shift_principal(plant).as_ref().is_none_or(|(op, f)| op != operator || f != owner)
            { return Ok(()); }
        }
        if (pending.is_none() || continuation.is_some()) && self.org_registry.allocation.stopped(operator,"production") {
            observe!("eligibility", "production_stopped");
            return Ok(());
        }
        if pending
            .as_ref()
            .is_some_and(|o| (!o.ready && continuation.is_none()) || i64::from(o.lines) != lines
                || self.last_kit_day(o) == Some(preview.unwrap_or(now) / MINUTES_PER_DAY)
                || self.org_registry.allocation.kit_stored(&o.key))
        {
            observe!("eligibility", "pending_kit_blocked");
            return Ok(());
        }

        // P73-B settles the actual bill, including substitutions. Do not
        // reconstruct prepaid balances from nominal completed batch counts.
        let mut paid_stock = plant.shift_stock(self.enterprises.material_stock(firm), site);
        self.include_field_stock(&mut paid_stock);
        let unpaid = inputs.unpaid.get_or_insert_with(|| {
            self.wages.unpaid_by_account().into_iter()
                .map(|(account, amount)| (account.to_owned(), amount)).collect()
        }).get(&payer).copied().unwrap_or_default();
        if unpaid != 0 {
            observe!("eligibility", "unpaid_wages");
            return Ok(());
        }
        let market = self.macro_economy.markets()[&plant.polity].id.clone();
        let registered = self.administrative_market_book.as_ref().and_then(|b| b.plant_market(plant, &market));
        if plant.requires_still_market() && registered.is_none() {
            observe!("eligibility", "unregistered_market");
            return Ok(());
        }
        let center = registered.unwrap_or(&market).to_owned();
        let Some(node) = self.macro_economy.local.get(&center) else {
            observe!("eligibility", "no_local_market");
            return Ok(());
        };
        let wage_bp = inputs.crisis
            .get_or_insert_with(|| self.dynamic_crises.industry_effects(clock.current_day()))
            .wage_bp(plant.district_id);
        let wages = self.macro_economy.pm_wages(&center, &plant.recipe, wage_bp);
        trace.phase(|s| &mut s.options_time);
        // A residual visit re-prices a site counted on the first pass.
        // eligibility_exits subtracts unique evaluated sites from reviewed sites.
        if !residual { trace.count(|s| s.evaluated += 1); }
        let options = catalog().site_options(&plant.recipe, lines as u32, scale);
        let terms = LocalTerms {
            unit_centimes: &|id| node.goods.get(id).map(|g| g.price_centimes),
            hourly_wage_milli: &wages,
            // Feasibility of a future retrofit uses metered local generation;
            // production itself still needs current, undrawn same-shift power.
            available_electricity_milli: if self.economic_opening.industrial_feeders() {
                self.macro_economy.industrial_supply_kwh(&center, firm)
            } else {
                inputs.paris_industrial_power.filter(|_| center == "market:center:place:paris")
                    .unwrap_or_else(|| self.retrofit_industrial_power(&center, node))
            },
        };
        let knows: BTreeSet<_> = options
            .methods()
            .flat_map(ProductionMethod::required_technologies)
            .filter(|id| known(id))
            .collect();
        let knows = |id: &str| knows.contains(id);
        // Keep the contract bound to its target. A dry first shift supplies
        // no estimate to the loss streak and cannot authorize installation.
        let paid_target = pending.as_ref().map(|order| {
            let missing = self.economic_opening.industry_still_inputs() && order.ready
                && plant.registered_key() == "branobel" && operator == org.as_str()
                && options.method(line.state.current_id()).is_ok_and(|active|
                    options.method(&order.target).is_ok_and(|target|
                        order.matches_bill(active, target)
                            && self.still_start_gap(plant, operator, &order.key, target, &center, Some(&paid_stock)).is_some()));
            (order.target.as_str(), if missing { stores::Inputs::Missing } else { stores::Inputs::Ready })
        });
        let decision = self.conversion_decision(line, &org, &options, &terms, knows, node, cash,
            paid_target,
            inputs.interest.as_ref().and_then(|book| book.measured_still.as_ref()))?;
        let target = decision.recommended_id();
        if target == line.state.current_id() {
            observe!("evaluated", "keep_current", "target" => target,
                "estimates" => decision.estimates.len(), "first_block" => decision.unavailable.first());
            if let Some(order) = pending.as_ref() {
                let active = options.method(target)?;
                if decision.estimates.iter().any(|e| e.method_id == order.target && e.horizon_gain_milli <= 0)
                    && decision.estimates.iter().any(|e| e.method_id == target)
                    && order.matches_bill(active, options.method(&order.target)?)
                    && (crate::tech_pm::industrial::installed_hull(active).is_none()
                        || self.occupied_merchant_hulls(&plant.account()) == 0)
                    && self.ordinary_kit_review(operator, &org, &order.key) {
                    inputs.uneconomic.insert(order.key.clone());
                }
            }
            return Ok(());
        }
        if !residual { trace.count(|s| s.recommended += 1); }
        observe!("evaluated", "recommended", "target" => target);
        // Only a verified payment on this exact unfinished project can
        // replace the original reason to shop. Reprice the balance below.
        let paid_followup = self.economic_opening.industry_kit_followup()
            && continuation.as_ref().is_some_and(|b| b.paid > 0 && b.cost > 0)
            && pending.as_ref().is_some_and(|order| order.target == target)
            && decision.estimates.iter().any(|e| e.method_id == target
                && e.horizon_gain_milli > 0 && e.daily_gain_milli > 0 && e.daily.margin_milli() > 0);
        let Some(mut order) = pending.filter(|_| continuation.is_none()) else {
            let active = options.method(line.state.current_id())?;
            let competitors = plant
                .outputs
                .keys()
                .filter_map(|id| suppliers.get(&(center.clone(), id.clone())))
                .map(|firms| firms.len() - usize::from(firms.contains(firm)))
                .max()
                .unwrap_or_default();
            // Compare the same physical day at today's and last week's prices.
            // This projection never changes a signed equipment or fuel bill.
            let adjusted = if plant.original_still_batches() > 0 {
                let mut day = active.clone();
                let n = i64::from(active.batches_per_day);
                for (id, qty) in &mut day.outputs_milli {
                    *qty = u32::try_from(plant.output_lots(id, i64::from(*qty)).total(n))
                        .map_err(|_| invalid("original still output exceeds quote limits"))?;
                }
                day.outputs_milli.retain(|_, qty| *qty > 0);
                for qty in day.inputs_milli.values_mut() {
                    *qty = qty.checked_mul(u32::from(active.batches_per_day))
                        .ok_or_else(|| invalid("original still inputs exceed quote limits"))?;
                }
                day.batches_per_day = 1;
                Some(day)
            } else { None };
            let comparison = adjusted.as_ref().unwrap_or(active);
            let general_motive = decision.estimates.iter().find(|e| e.method_id == active.id)
                .is_none_or(|old| propensity::motivated(self, &center, comparison, &old.daily, competitors, plant.half_rubber));
            // A profitable utility, carrier or mill need not first lose money to
            // replace an expensive prime mover. Compare fuel per unit of the SAME
            // output; changing to a different product cannot masquerade as savings.
            let energy_savers: BTreeSet<&str> = if general_motive { BTreeSet::new() } else {
                let price = |id: &str| node.goods.get(id).and_then(|g| {
                    let p = g.input_price();
                    (p.is_finite() && p > 0. && p <= MAX_AMOUNT as f64)
                        .then(|| (p * 1000.).ceil() as i128)
                });
                options.methods().filter(|m| propensity::energy_saving(comparison, m, price))
                    .map(|m| m.id.as_str()).collect()
            };
            if !paid_followup && !general_motive && energy_savers.is_empty() {
                observe!("adoption", "no_motive", "target" => target);
                return Ok(());
            }
            trace.phase(|s| &mut s.budget_select_time);
            let owner = owner.to_owned();
            let operator = operator.to_owned();
            let cushion = operating_week_with_staff(plant.salin_payroll_milli(active, &terms),
                active, &terms, paid_stock.initial_materials(), paid_stock.half_rubber.then_some(paid_stock.rubber_offcut), |id| {
                node.goods.get(id).map(|row| row.input_price())
            });
            if let Some(book) = &mut inputs.interest {
                // No signed order, loan, return, or installation in this pass.
                let Some(week) = cushion else { return Ok(()) };
                let routed = self.economic_opening.donbas_rail();
                let now = preview.unwrap_or(now);
                let supply = book.offers.saturating_add(book.protected_local.get(&center).copied().unwrap_or(0));
                let mut proposals = Vec::new();
                for estimate in decision.estimates.iter().filter(|e| e.horizon_gain_milli > 0
                    && (general_motive || energy_savers.contains(e.method_id)
                        || paid_followup && e.method_id == target)) {
                    let method = options.method(estimate.method_id)?;
                    if method.id == active.id { continue; }
                    let qty = i64::from(method.equipment_milli.get("machinery").copied().unwrap_or_default())
                        - continuation.as_ref().map_or(0, |b| b.paid);
                    if !routed && qty <= supply { return Ok(()); }
                    if qty <= 0 { continue; }
                    if method.equipment_milli.len() != 1 || !method.starting_fuel(active).is_empty()
                        || estimate.daily_gain_milli <= 0 || estimate.daily.margin_milli() <= 0
                        || !method.unlocked(clock, known) { continue; }
                    let construction = i64::from(method.retrofit_centimes);
                    let budget = cash - week - construction;
                    if budget > 0 {
                        let gain = estimate.horizon_gain_milli - i128::from(continuation.as_ref().map_or(0, |b| b.cost)) * 1000;
                        proposals.push((method, qty, budget, construction, gain, estimate.daily_gain_milli));
                    }
                }
                for (method, qty, budget, construction, gain, daily) in proposals {
                    let original_method = method;
                    let mut remaining;
                    let method = if continuation.is_some() {
                        remaining = method.clone();
                        remaining.equipment_milli.insert("machinery".into(), qty as u32);
                        &remaining
                    } else { method };
                    let gap = if routed {
                        let Some(short) = self.machine_shortfall(plant, &center, method, lines as u32,
                            &owner, budget, &book.shelves, preview)? else { continue };
                        short
                    } else { qty - supply };
                    let tranche_enabled = self.economic_opening.industry_machine_tranches();
                    let staged = continuation.as_ref().filter(|b| tranche_enabled && routed
                        && b.paid > 0 && gap > 0 && method.id == target);
                    if let Some(balance) = staged.filter(|_| gap < qty) {
                        // Give an already profitable cash tranche priority over new work.
                        if self.viable_installment(plant, &center, original_method, lines as u32,
                            balance, budget, now, gain + i128::from(balance.cost) * 1000,
                            daily, false)?.is_some() { continue; }
                    }
                    for (source, seller) in &book.sources {
                        if seller.operator == operator || seller.firm == owner { continue; }
                        if gap <= 0 { continue; }
                        let needed = if routed {
                            let Some(n) = self.machine_output_needed(&book.shelves, &center, source, gap)
                                else { continue };
                            n
                        } else { gap };
                        let batches = 1 + (needed - 1) / seller.lot;
                        let wait_batches = if routed { batches } else { 1 + (qty - 1) / seller.lot };
                        let days = 1 + (wait_batches - 1) / seller.free_batches;
                        if routed && i128::from(days) * daily >= gain { continue; }
                        let extra_days = if preview.is_some() { days - 1 } else { days };
                        let Some(ready) = extra_days.checked_mul(MINUTES_PER_DAY).and_then(|m| now.checked_add(m))
                            else { continue };
                        let forecast = if routed {
                            self.machine_kit_forecast(plant, &center, method, lines as u32, &owner,
                                budget, construction, &book.shelves, source, gap, ready, gap)?
                        } else {
                            self.machine_interest_cost(plant, &center, source, qty, ready, budget)
                                .map(|(cost, arrival)| (cost, arrival, Default::default()))
                        };
                        let Some((cost, arrival, traffic)) = forecast else { continue };
                        if !routed && source == &center && cost + construction >
                            MAX_AMOUNT - self.macro_economy.local[source].receipts_due { continue; }
                        let arrival = arrival.max(continuation.as_ref().map_or(now, |b| b.arrival));
                        let elapsed = (arrival - now).saturating_add(MINUTES_PER_DAY - 1) / MINUTES_PER_DAY
                            + i64::from(preview.is_some());
                        let surplus = gain - i128::from(cost) * 1000 - i128::from(elapsed) * daily;
                        if surplus > 0 && book.chosen.get(&payer).is_none_or(|prior|
                            (book.sources[&prior.source].ready, prior.surplus) < (seller.ready, surplus)) {
                            book.chosen.insert(payer.clone(), MachineRequest {
                                source: source.clone(), surplus, batches: batches.min(seller.free_batches), traffic,
                            });
                        }
                    }
                    if let Some(balance) = staged {
                        self.tranche_interest(book, plant, &center, method, lines as u32, &owner,
                            &operator, &payer, qty, gap, budget, construction, gain, daily, balance.arrival)?;
                    } else if self.economic_opening.industry_machine_cooperation() && continuation.is_none()
                        && method.id == target && qty > 1 && !book.chosen.contains_key(&payer)
                        && !self.player_directs(&operator) && self.first_machine_candidate(plant, method, &operator, &owner, &payer)
                    {
                        book.first.push(retrofit_cooperation::First {
                            firm: firm.to_owned(), payer: payer.clone(), center: center.clone(),
                            method: method.clone(), lines: lines as u32, budget, gain, daily,
                        });
                    }
                }
                return Ok(());
            }
            let offer = (!residual && owner == firm && payer == plant.account() && cushion.is_some())
                .then(|| self.retrofit_offer(plant))
                .flatten();
            let mut best = None;
            let mut staged_candidate = residual || continuation.is_some();
            let mut surplus = 0;
            // Separately close an iteration on every continue. The interval
            // between iterations includes filtering the next candidate.
            macro_rules! next_candidate {
                () => {{
                    trace.phase(|s| &mut s.budget_select_time);
                    continue;
                }};
            }
            if !residual { trace.count(|s| s.candidate_factories += 1); }
            observe!("procurement", "selection", "target" => target);
            for estimate in decision
                .estimates
                .iter()
                .filter(|e| !residual && continuation.is_none() && e.horizon_gain_milli > 0 && (general_motive || energy_savers.contains(e.method_id)))
            {
                trace.count(|s| s.procurement_candidates += 1);
                let method = options.method(estimate.method_id)?;
                if !crate::tech_pm::industrial::site_allows(plant.registered_key(), &method.id)
                    || !method.unlocked(clock, knows) { next_candidate!() }
                let full = cash - i64::from(method.retrofit_centimes);
                let own = cushion.map_or(0, |week| (full - week).max(0));
                let margin_milli = estimate.daily.margin_milli().min(estimate.daily_gain_milli);
                let secured = offer.is_some() && margin_milli > 0
                    && self.retrofit_unpledged_opening_book(plant).is_some();
                let budget = offer.as_ref().map_or(full, |o| {
                    full.max(if secured { o.equipment_budget(own) } else { o.budget(own) })
                });
                // Only this ordinary, budget-limited request belongs to the AK
                // population. The diagnostic and deadline requests below do not.
                #[cfg(feature = "cycle-observer")]
                let mut attempts = Vec::new();
                #[cfg(feature = "cycle-observer")]
                let capture = inputs.interest.is_none().then_some(&mut attempts);
                let quote = if let Some(recording) = trace.recording() {
                    let mut phases = [Duration::ZERO; 3];
                    let mut work = [0u64; 4];
                    recording.phase(|s| &mut s.quote_kit_time);
                    #[cfg(feature = "cycle-observer")]
                    let quote = self.quote_review_kit::<true>(
                        plant, &center, method, lines as u32, &owner, budget, &mut phases, &mut work, capture,
                    )?;
                    #[cfg(not(feature = "cycle-observer"))]
                    let quote = self.quote_kit_observed(
                        plant, &center, method, lines as u32, &owner, budget, &mut phases, &mut work,
                    )?;
                    let elapsed = recording.advance_phase(|s| &mut s.budget_select_time);
                    let s = &mut recording.totals;
                    s.quote_kit_calls += 1;
                    s.quote_kit_some += u64::from(quote.is_some());
                    let group = &mut s.quote_kit_outcomes[usize::from(quote.is_none())];
                    group.total += elapsed;
                    group.max = group.max.max(elapsed);
                    for (total, part) in group.phases.iter_mut().zip(phases) {
                        *total += part;
                    }
                    for (total, part) in group.work.iter_mut().zip(work) {
                        *total = total.saturating_add(part);
                    }
                    quote
                } else {
                    #[cfg(feature = "cycle-observer")]
                    let quote = self.quote_review_kit::<false>(
                        plant, &center, method, lines as u32, &owner, budget, &mut [], &mut [], capture,
                    )?;
                    #[cfg(not(feature = "cycle-observer"))]
                    let quote = self.quote_kit(plant, &center, method, lines as u32, &owner, budget)?;
                    quote
                };
                #[cfg(test)]
                if std::env::var_os("WWO_YEAR_DIR").is_some() {
                    // Match the 493 diagnostic's unrestricted quote, without
                    // reserving capacity or passing it to checkout.
                    let invoice = match &quote {
                        Some(kit) => Some(kit.total),
                        None => {
                            trace.phase(|s| &mut s.quote_diagnostic_time);
                            let extra = self.quote_kit(plant, &center, method, lines as u32, &owner, MAX_AMOUNT)?;
                            trace.phase(|s| &mut s.budget_select_time);
                            trace.count(|s| {
                                s.quote_diagnostic_calls += 1;
                                s.quote_diagnostic_some += u64::from(extra.is_some());
                            });
                            extra.map(|kit| kit.total)
                        }
                    };
                    let limit = offer.as_ref().map_or(0, |o| o.limit());
                    let active_estimate = decision.estimates.iter().any(|e| e.method_id == active.id);
                    eprintln!("P494B candidate day={} firm={firm} target={} active={active_estimate} cushion={cushion:?} own={own} full={full} limit={limit} budget={budget} invoice={invoice:?} quoted={}", clock.current_day(), method.id, quote.is_some());
                }
                let Some(mut kit) = quote else {
                    observe!("quote", "no_budgeted_kit", "target" => method.id, "budget" => budget,
                        "center" => center, "cash_after_installation_centimes" => full,
                        "cushion_centimes" => cushion, "own_after_cushion_centimes" => cushion.map(|_| own),
                        "credit_offer" => offer.is_some(),
                        "equipment_budget_considered" => secured,
                        "attempts" => attempts.iter().map(|pass| pass.summary()).collect::<Vec<_>>());
                    staged_candidate |= estimate.method_id == target;
                    next_candidate!()
                };
                // Daily accounts already charge fuel. Replace the first day's local cost with its invoice.
                let fuel = method
                    .starting_fuel(active)
                    .iter()
                    .map(|(id, q)| {
                        (self.macro_economy.local[&center].goods[id].input_price() * *q as f64)
                            .round() as i128
                    })
                    .sum::<i128>();
                let transit = |arrival: i64| {
                    let minutes = arrival.saturating_sub(now).max(0);
                    minutes / MINUTES_PER_DAY + i64::from(minutes % MINUTES_PER_DAY != 0)
                };
                let loan = if kit.total > full {
                    let Some(o) = offer.as_ref() else { next_candidate!() };
                    let mut contract = o.contract(plant, kit.key(), clock.current_day(), kit.total, own);
                    if contract.is_none() {
                        let Some(pledge) = self.retrofit_equipment_pledge(plant, kit.machinery_purchase()) else {
                            next_candidate!();
                        };
                        let days = transit(kit.arrival);
                        contract = o.equipment_contract(plant, kit.key(), clock.current_day(),
                            kit.total, own, pledge.clone(), margin_milli, days);
                        #[cfg(test)]
                        if std::env::var_os("WWO_YEAR_DIR").is_some() {
                            eprintln!("P496B equipment pledge day={} firm={firm} target={} pledge={pledge:?} invoice={} own={own} margin_milli={margin_milli} transit_days={days} funded={}",
                                clock.current_day(), method.id, kit.total, contract.is_some());
                        }
                        // Search once, and only if the real original quote
                        // clears every non-transit part of underwriting.
                        if contract.is_none() && days >= PERIOD_DAYS
                            && o.equipment_contract(plant, kit.key(), clock.current_day(), kit.total,
                                own, pledge, margin_milli, 0).is_some()
                        {
                            let deadline = now + (PERIOD_DAYS - 1) * MINUTES_PER_DAY;
                            trace.phase(|s| &mut s.quote_deadline_time);
                            let alternate = self.quote_kit_arriving_by(
                                plant, &center, method, lines as u32, &owner, budget, deadline)?;
                            trace.phase(|s| &mut s.budget_select_time);
                            trace.count(|s| {
                                s.quote_deadline_calls += 1;
                                s.quote_deadline_some += u64::from(alternate.is_some());
                            });
                            #[cfg(test)]
                            if std::env::var_os("WWO_YEAR_DIR").is_some() {
                                eprintln!("P496B timely quote day={} firm={firm} target={} found={}",
                                    clock.current_day(), method.id, alternate.is_some());
                            }
                            if let Some(faster) = alternate.filter(|faster| faster.total > full) {
                                if let Some(pledge) = self.retrofit_equipment_pledge(plant, faster.machinery_purchase()) {
                                    contract = o.equipment_contract(plant, faster.key(), clock.current_day(),
                                        faster.total, own, pledge, margin_milli, transit(faster.arrival));
                                    if contract.is_some() {
                                        kit = faster;
                                    }
                                }
                            }
                        }
                    }
                    let Some(contract) = contract else {
                        observe!("quote", "no_credit_contract", "target" => method.id);
                        next_candidate!()
                    };
                    Some(contract)
                } else {
                    None
                };
                let net = estimate.horizon_gain_milli + fuel
                    - i128::from(kit.total) * 1000
                    - i128::from(transit(kit.arrival)) * estimate.daily_gain_milli;
                let interest: i64 = loan.iter().flatten().map(|l| l.total_due - l.principal).sum();
                let mut net = net - i128::from(interest) * 1000;
                if net <= 0 && self.economic_opening.industry_timely_kit() && loan.is_none()
                    && margin_milli > 0 && owner == firm && payer == plant.account() && kit.total <= own {
                    if let Some(faster) = self.timely_cash_kit(plant, &center, method, lines as u32,
                        &kit, None, own, estimate.horizon_gain_milli, estimate.daily_gain_milli)? {
                        let days = i128::from(transit(faster.arrival));
                        if let Some(gain) = estimate.daily_gain_milli.checked_mul(days)
                            .and_then(|delay| estimate.horizon_gain_milli.checked_sub(delay))
                            .and_then(|v| v.checked_sub(i128::from(faster.total) * 1000))
                            .filter(|v| *v > 0) {
                            net = gain;
                            kit = faster;
                        }
                    }
                }
                // A whole mixed shipment can fit the purse yet lose its
                // advantage in transit. Only a counter remainder may then
                // justify a new cash tranche, after all whole orders.
                if net <= 0 && estimate.method_id == target && self.economic_opening.industry_local_tranches()
                    && self.macro_economy.local[&center].goods.get("machinery")
                        .is_some_and(|s| self.machine_shelf_milli(s.inventory) > 0) {
                    staged_candidate = true;
                }
                if net > surplus {
                    surplus = net;
                    best = Some((kit, loan));
                }
                trace.phase(|s| &mut s.budget_select_time);
            }
            if best.is_none() && staged_candidate && self.economic_opening.industry_installments()
                && !self.player_directs(&operator) && !self.enterprises.stopped.contains(firm)
                && self.union_shift(&operator).is_none_or(|s| s.striking == 0)
                && (paid_followup || general_motive || energy_savers.contains(target))
                && crate::tech_pm::industrial::compatible_predecessor(&active.id, target)
            {
                let Some(week) = cushion else {
                    observe!("installment", "no_weekly_estimate", "target" => target);
                    return Ok(());
                };
                let Some(estimate) = decision.estimates.iter().find(|e| e.method_id == target
                    && e.horizon_gain_milli > 0 && e.daily_gain_milli > 0 && e.daily.margin_milli() > 0)
                    else {
                        observe!("installment", "insufficient_gain", "target" => target);
                        return Ok(());
                    };
                let method = options.method(target)?;
                let budget = cash - week - i64::from(method.retrofit_centimes);
                if budget <= 0 {
                    observe!("installment", "no_budget", "target" => target);
                    return Ok(());
                }
                let Some(balance) = continuation.or_else(|| self.staged_balance(plant, method, lines as u32, None))
                    else {
                        observe!("installment", "no_balance", "target" => target);
                        return Ok(());
                    };
                let need = i64::from(method.equipment_milli["machinery"]);
                let complete_only = inputs.queue.is_some() && !residual;
                if let Some(queue) = &mut inputs.queue {
                    if residual && !queue.permits(firm, target, &payer, balance.paid) {
                        observe!("installment", "queue_blocked", "target" => target);
                        return Ok(());
                    }
                    if complete_only && balance.paid == 0 {
                        queue.defer(firm, target, &payer, 0);
                        observe!("installment", "deferred", "target" => target);
                        return Ok(());
                    }
                }
                let Some(kit) = self.viable_installment(plant, &center, method, lines as u32,
                    &balance, budget, now, estimate.horizon_gain_milli, estimate.daily_gain_milli,
                    complete_only)? else {
                    if complete_only {
                        inputs.queue.as_mut().unwrap().defer(firm, target, &payer, balance.paid);
                    }
                    observe!("installment", "no_viable_kit", "target" => target, "deferred" => complete_only);
                    return Ok(());
                };
                if (balance.paid > 0 || kit.quantity() < need)
                    && balance.projected_gain(&kit, now, need, estimate.horizon_gain_milli, estimate.daily_gain_milli)
                        .is_some_and(|gain| gain > 0)
                {
                    best = Some((kit, None));
                }
            }
            if let Some((kit, loan)) = best {
                // Accepted kits can finish at reduced management capacity.
                // A reserved expansion is already an equipment investment.
                if self.ledger.machine_holds().any(|(_,a,_)| a == payer)
                    || !self.organization_operating(&operator)
                    || !(kit.staged() && kit_organizations.contains(&org))
                        && (self.has_owned_equipment(&org)
                            || self.allocation_room(&operator) <= inputs.installing.get(&operator).copied().unwrap_or(0)) {
                    observe!("procurement", "commitment_or_capacity", "order" => kit.key());
                    return Ok(());
                }
                trace.end();
                let mut fresh_key = None;
                trace.count(|s| {
                    s.checkout_attempts += 1;
                    let key = kit.purchase_batch(now);
                    if !self.ledger.has_payment_batch(&key) {
                        fresh_key = Some(key);
                    }
                });
                trace.phase(|s| &mut s.checkout_time);
                // The best quote can differ from the recommendation. A checkout
                // attempt is not a receipt; match the order to the freight book.
                observe!("procurement", "checkout_attempt", "order" => kit.key(), "cost" => kit.total);
                self.checkout_kit(kit, &payer, loan)?;
                trace.end();
                // Ok can be a stale/no-capacity no-op. Count only a NEW signed
                // kit invoice; membership checks are indexed, never a lot scan.
                trace.count(|s| {
                    if fresh_key.as_deref().is_some_and(|key| self.ledger.has_payment_batch(key)) {
                        s.purchases += 1;
                    }
                });
                // Every lot in this quote belongs to plant.organization().
                // A stale/no-op checkout gives only a harmless false positive.
                kit_organizations.insert(org);
            } else {
                observe!("procurement", "no_viable_selection", "target" => target);
            }
            return Ok(());
        };
        trace.phase(|s| &mut s.verify_time);
        let method = options.method(target)?;
        if order.target != target {
            observe!("conversion", "target_mismatch", "target" => order.target);
            return Ok(());
        }
        if crate::tech_pm::industrial::installed_hull(options.method(line.state.current_id())?).is_some()
            && self.occupied_merchant_hulls(&plant.account()) != 0 {
            // The conversion stops the whole registered line. Its purchased
            // equipment waits in custody until all booked ships have returned.
            observe!("conversion", "hulls_busy", "target" => target);
            return Ok(());
        }
        if !order.matches_bill(options.method(line.state.current_id())?, method) {
            return Err(invalid("delivered conversion materials do not match the contract"));
        }
        if let Err(error) = self.verify_kit_payment(&order, &payer, plant) {
            observe!("conversion", "unverified_payment", "target" => target);
            if self.economic_opening.industry_lighting() { return Err(error); }
            return Ok(());
        }
        self.ledger.ensure_market_seller(&market)?;
        let contractor = Ledger::market_account_id(&market);
        let current = line.state.current_id().to_owned();
        let key = plant.site();
        let close = OldMethodClose {
            site_key: &key,
            method_id: &current,
            through_minute: now,
            open_batches: 0,
            // The closing shift has settled; warehouse stock is not an open batch.
            reserved_input_milli: 0,
            undelivered_output_milli: 0,
            unpaid_centimes: unpaid,
        };
        trace.count(|s| s.begin_funded_attempts += 1);
        trace.phase(|s| &mut s.begin_funded_time);
        line.state.begin_funded(
            &options,
            target,
            &decision,
            clock,
            knows,
            close,
            RetrofitResources {
                ledger: self.finance.trade_ledger(&mut self.ledger)?,
                payer: &payer,
                contractor: &contractor,
                free_machinery_milli: &mut order.machinery,
            },
            lines as u32,
            scale,
            0,
        )?;
        trace.phase(|s| &mut s.install_time);
        trace.count(|s| { s.funded += 1; s.install_attempts += 1; });
        self.install_kit(order, now);
        observe!("conversion", "installation_started", "target" => target);
        trace.end();
        // This Order came from nonempty pending lots. begin_funded has paid,
        // and no operation removed the lots before installation.
        trace.count(|s| s.installations += 1);
        self.macro_economy
            .record_conversion_fee(&center, i64::from(method.retrofit_centimes));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_bootstrap::WorldBootstrap,
        formal_macro::StopReason,
        formal_save::{read_native_slot, write_native_slot},
    };

    const MINE: &str = "firm:zollverein_colliery";
    const FARM: &str = "firm:dalrymple_farm";
    const INVESTOR: &str = "person:formal_generated_country_fra_0001";

    fn funded() -> io::Result<(WorldBootstrap, InitialWorld)> {
        funded_by(1_000_000)
    }

    mod batch2_tests { include!("batch2_production_tests.rs"); }

    mod p493 {
        include!("retrofit_loan_tests.rs");
    }

    fn funded_by(capital: i64) -> io::Result<(WorldBootstrap, InitialWorld)> {
        let mut b = WorldBootstrap::load()?;
        *b.residents.get_mut(INVESTOR).unwrap() = capital;
        let mut w = b.create("united_states_1900")?;
        let source = w
            .ledger
            .default_account(INVESTOR)
            .unwrap()
            .account_id
            .to_owned();
        for firm in [MINE, FARM] {
            let plant = &w.enterprise_opening.industry[firm];
            let center = w
                .credit_center(plant)
                .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
            w.ledger.transfer(
                &format!("test:{firm}"),
                &source,
                &plant.account(),
                200_000,
                0,
                "capital_equipment",
                firm,
            )?;
            for (id, price) in [
                ("machinery", 100.),
                ("coal", 1000.),
                ("timber", 1.),
                ("electricity_service", 1.),
                ("wheat", 1000.),
                ("phosphate_guano", 1.),
            ] {
                w.macro_economy.set_test_local_inventory(&center, id, 100.);
                w.macro_economy
                    .local
                    .get_mut(&center)
                    .unwrap()
                    .goods
                    .get_mut(id)
                    .unwrap()
                    .set_price(price);
            }
        }
        // Supply real sellers outside the buyers' own terminals.
        for center in w.macro_economy.local.keys().cloned().collect::<Vec<_>>() {
            w.macro_economy
                .set_test_local_inventory(&center, "machinery", 100.);
            w.macro_economy
                .local
                .get_mut(&center)
                .unwrap()
                .goods
                .get_mut("machinery")
                .unwrap()
                .set_price(100.);
        }
        Ok((b, w))
    }

    fn squeeze(w: &mut InitialWorld, firm: &str) -> io::Result<()> {
        let plant = &w.enterprises.lines[firm].plant;
        let center = w
            .credit_center(plant)
            .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
        let method = plant.method.as_ref().unwrap();
        let (good, qty) = method.outputs_milli.first_key_value().unwrap();
        let payroll = method
            .daily_account(&LocalTerms {
                unit_centimes: &|_| Some(1),
                hourly_wage_milli: &w.macro_economy.pm_wages(&center, &plant.recipe, 10000),
                available_electricity_milli: 0,
            })?
            .payroll_milli;
        let output = w
            .macro_economy
            .local
            .get_mut(&center)
            .unwrap()
            .goods
            .get_mut(good)
            .unwrap();
        output.set_price(0.95 * payroll as f64 / f64::from(*qty));
        assert!(output.unit_price() * f64::from(*qty) < payroll as f64);
        Ok(())
    }

    fn deliver_power_to_mine(w: &mut InitialWorld) -> io::Result<()> {
        let plant = &w.enterprises.lines[MINE].plant;
        if !w
            .pending_kit(&plant.organization())
            .is_some_and(|o| o.ready)
        {
            return Ok(());
        }
        // Electricity expires at the daily close. Supply the receiving day's
        // 9.2 MWh only after the transport book reports actual delivery.
        let center = w
            .credit_center(plant)
            .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
        w.macro_economy
            .set_test_local_inventory(&center, "electricity_service", 9.2);
        let goods = &mut w.macro_economy.local.get_mut(&center).unwrap().goods;
        goods.get_mut("electricity_service").unwrap().set_price(1.);
        goods.get_mut("coal").unwrap().set_price(1000.);
        let view = w.allocation_view(&w.enterprises.lines[MINE].plant.organization())?;
        assert!(view.items.iter().any(|i| i.id == "equipment"
            && i.detail.contains("到厂") && i.detail.contains("符合安装条件")));
        let mut mine = w.enterprises.lines.remove(MINE).unwrap();
        w.review_method(MINE, &mut mine, &BTreeMap::new())?;
        w.enterprises.lines.insert(MINE.into(), mine);
        assert!(
            w.production_method(MINE).unwrap().retrofit().is_some(),
            "delivered and powered mine, balance={:?}, unpaid={}",
            w.ledger.default_account(MINE).unwrap().available,
            w.wages
                .unpaid_for(&w.enterprises.lines[MINE].plant.account())
        );
        Ok(())
    }

    fn start_day(w: &InitialWorld, firm: &str) -> i64 {
        w.production_method(firm)
            .unwrap()
            .contracts()
            .next()
            .unwrap()
            .started_minute
            / MINUTES_PER_DAY
    }

    #[test]
    fn v164_shared_fuel_basf_waits_for_coal_and_can_switch_back() -> io::Result<()> {
        const FIRM: &str = "firm:basf";
        const BASE: &str = "chemical_works";
        const TARGET: &str = "chemical_works.leblanc";
        let data = crate::formal_population::default_data_directory()?;
        let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
        let mut b = WorldBootstrap::load_joint_industry_v164_candidate(&data, &water)?;
        *b.residents.get_mut(INVESTOR).unwrap() = 1_000_000;
        let mut w = b.create("united_states_1900")?;
        let plant = w.enterprises.lines[FIRM].plant.clone();
        let org = plant.organization();
        let center = w.credit_center(&plant)?;
        let source = w.ledger.default_account(INVESTOR).unwrap().account_id.to_owned();
        w.ledger.transfer("test:basf", &source, &plant.account(), 100_000, 0, "capital_equipment", FIRM)?;
        let options = catalog().site_options(BASE, 1, plant.batch_scale());
        let target = options.method(TARGET)?;
        assert!(target.starting_fuel(options.method(BASE)?).is_empty());
        // Exhaust the opening lot. Only the new method avoids expensive nitrates.
        let mut depleted = plant.initial_materials().clone();
        plant.withdraw_prepaid(14, &mut depleted, None);
        assert_eq!(depleted["coal"], 0);
        w.enterprises.industry_materials_milli.get_or_insert_with(BTreeMap::new).insert(FIRM.into(), depleted);
        w.enterprises.industry_batches.as_mut().unwrap().insert(FIRM.into(), 14);
        w.macro_economy.set_test_local_inventory(&center, "coal", 0.);
        w.macro_economy.set_test_local_inventory(&center, "machinery", 10.);
        let goods = &mut w.macro_economy.local.get_mut(&center).unwrap().goods;
        for (good, price) in [("industrial_chemicals", 10_000.), ("nitrates", 50_000.), ("machinery", 100.)] {
            goods.get_mut(good).unwrap().set_price(price);
        }
        let assess = |w: &InitialWorld| {
            let node = &w.macro_economy.local[&center];
            let terms = LocalTerms {
                unit_centimes: &|id| node.goods.get(id).map(|g| g.price_centimes),
                hourly_wage_milli: &w.macro_economy.pm_wages(&center, BASE, 10_000),
                available_electricity_milli: 0,
            };
            w.conversion_decision(&w.enterprises.lines[FIRM], &org, &options, &terms,
                |id| id == "chemical_processing", node, MAX_AMOUNT, None, None)
        };
        let dry = assess(&w)?;
        assert_eq!(dry.recommended_id(), BASE);
        assert!(dry.estimates.is_empty());
        assert!(dry.unavailable.iter().any(|(id, reason)| *id == TARGET && reason.contains("3800 千克")));
        assert!(w.enterprises.lines["firm:bayer"].plant.remaining_material_milli("coal") >= 3_800);
        let cash = |w: &InitialWorld| w.ledger.default_account(FIRM).unwrap().available;
        let before = cash(&w);
        let mut line = w.enterprises.lines.remove(FIRM).unwrap();
        w.review_method(FIRM, &mut line, &BTreeMap::new())?;
        w.enterprises.lines.insert(FIRM.into(), line);
        assert!(w.pending_kit(&org).is_none());
        assert_eq!(cash(&w), before);

        // A voluntary counter purchase can precede the fuel. Neither the
        // installation fee nor an adverse profitability review is due yet.
        let kit = w.quote_kit_arriving_by(&plant, &center, target, 1, FIRM, before,
            w.clock.snapshot().total_minutes)?
            .expect("local machinery");
        let paid = kit.total;
        w.order_kit(kit, &plant.account())?;
        let order = w.pending_kit(&org).unwrap();
        assert!(order.ready && paid > 0);
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.macro_economy.set_test_local_inventory(&center, "coal", 3.);
        w.register_financed_plant(&org, &plant);
        let site = w.finance.private_credit.sites.get_mut(&org).unwrap();
        site.prepaid_materials_milli.insert("coal".into(), 800);
        site.disposed_materials_milli.insert("coal".into(), 1);
        let short = assess(&w)?;
        assert_eq!(short.estimates.iter().map(|e| e.method_id).collect::<Vec<_>>(), [BASE]);
        assert_eq!(w.kit_return(&org, &org), None);
        assert!(w.allocation_view(&org)?.items.iter().any(|i| i.id == "equipment"
            && i.detail.contains("煤炭尚缺 1 千克") && !i.detail.contains("军工")));
        let mut line = w.enterprises.lines.remove(FIRM).unwrap();
        let mut inputs = ReviewInputs::default();
        w.review_method_in_round(FIRM, &mut line, &BTreeMap::new(), &mut inputs, &mut ())?;
        assert!(inputs.uneconomic.is_empty() && line.state.retrofit().is_none());
        assert_eq!(w.pending_kit(&org).unwrap().key, order.key);
        assert_eq!(cash(&w), before - paid);

        // Exactly 3,800 kg across both sources. Repricing consumes no stock.
        w.macro_economy.set_test_local_inventory(&center, "coal", 3.001);
        w.enterprises.lines.insert(FIRM.into(), line);
        assert_eq!(assess(&w)?.recommended_id(), TARGET);
        assert_eq!(w.kit_return(&org, &org), Some(true));
        let mut line = w.enterprises.lines.remove(FIRM).unwrap();
        w.review_method(FIRM, &mut line, &BTreeMap::new())?;
        assert_eq!(line.state.retrofit().unwrap().target_id, TARGET);
        assert_eq!(cash(&w), before - paid - i64::from(target.retrofit_centimes));
        assert_eq!(w.private_credit().sites[&org].prepaid_materials_milli["coal"], 800);
        assert_eq!(w.macro_economy.local[&center].goods["coal"].inventory, 3.001);
        w.clock.advance_minutes(i64::from(target.retrofit_days) * MINUTES_PER_DAY)?;
        w.review_method(FIRM, &mut line, &BTreeMap::new())?;
        w.enterprises.lines.insert(FIRM.into(), line);
        assert_eq!(w.production_method(FIRM).unwrap().operating_id(), Some(TARGET));
        w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("nitrates").unwrap().set_price(1.);
        w.macro_economy.set_test_local_inventory(&center, "coal", 0.);
        assert_eq!(assess(&w)?.recommended_id(), TARGET);
        w.macro_economy.set_test_local_inventory(&center, "coal", 0.201);
        let saving = assess(&w)?;
        assert!(saving.estimates.iter().all(|e| e.method_id != TARGET));
        assert_eq!(saving.recommended_id(), BASE);
        Ok(())
    }

    #[test]
    fn tractor_needs_both_cargoes_and_the_full_landed_budget() -> io::Result<()> {
        let (_, mut w) = funded()?;
        let farm = w.enterprises.lines[FARM].plant.clone();
        let center = w
            .credit_center(&farm)
            .unwrap_or_else(|_| w.macro_economy.markets()[&farm.polity].id.clone());
        let lines = farm.daily_capacity as u32;
        let options = catalog().site_options(&farm.recipe, lines, farm.batch_scale());
        let target = options.method("farm_wheat.tractor")?;
        let markets = w.macro_economy.local.keys().cloned().collect::<Vec<_>>();
        for source in &markets {
            w.macro_economy
                .set_test_local_inventory(source, "kerosene", 0.);
        }
        let cash = w.ledger.default_account(FARM).unwrap().available;
        let budget = cash - i64::from(target.retrofit_centimes);
        assert!(w
            .quote_kit(&farm, &center, target, lines, FARM, budget)?
            .is_none());
        for source in &markets {
            w.macro_economy
                .set_test_local_inventory(source, "kerosene", 100.);
        }
        let kit = w
            .quote_kit(&farm, &center, target, lines, FARM, budget)?
            .expect("whole tractor kit");
        assert!(w
            .quote_kit(&farm, &center, target, lines, FARM, kit.total - 1)?
            .is_none());
        assert_eq!(w.ledger.default_account(FARM).unwrap().available, cash);
        let total = kit.total;
        w.order_kit(kit, &farm.account())?;
        assert_eq!(
            w.ledger.default_account(FARM).unwrap().available,
            cash - total
        );
        assert!(!w.pending_kit(&farm.organization()).unwrap().ready);
        w.validate_freight()?;
        w.validate_kits()
    }

    #[test]
    fn acquired_split_kit_occupies_only_buyers_slot() -> io::Result<()> {
        use crate::formal_bootstrap::finance::{credit_tests, private_credit::{LoanOrder, LoanPurpose}};
        use crate::formal_bootstrap::freight::FreightState;
        let (_, mut w) = funded()?;
        w.refresh_administrative_markets();
        let farm = w.enterprises.lines[FARM].plant.clone();
        let buyer = w.enterprise_opening.industry[MINE].clone();
        let site = farm.organization();
        let operator = buyer.organization();
        // The mine is not a wheat producer. Its claim must come from a funded loan.
        w.register_commercial_bank(&operator, Default::default())?;
        w.subscribe_bank_capital("kit-capital", &operator, INVESTOR, 20_000)?;
        w.request_enterprise_loan(LoanOrder {
            id: "kit-loan".into(), lender: operator.clone(), borrower: site.clone(),
            principal: 100, annual_rate_bp: 1_000, period_days: 1, periods: 1,
            purpose: LoanPurpose::Expansion,
        })?;
        credit_tests::legacy_administration(&mut w, &site);
        w.acquire_insolvent_enterprise(&site, &operator)?;
        let record = &w.private_credit().sites[&site];
        assert_eq!(record.status, EnterpriseStatus::Acquired);
        assert_eq!(record.operator, operator);
        assert_eq!(record.settlement_account, buyer.account());
        let center = w.credit_center(&farm)?;
        let lines = record.daily_capacity as u32;
        let options = catalog().site_options(&farm.recipe, lines, farm.batch_scale());
        let target = options.method("farm_wheat.tractor")?;
        let shelf = f64::from(target.equipment_milli["machinery"]) * 0.0006;
        for source in w.macro_economy.local.keys().cloned().collect::<Vec<_>>() {
            w.macro_economy.set_test_local_inventory(&source, "kerosene", 100.);
            w.macro_economy.set_test_local_inventory(&source, "machinery", shelf);
        }
        let before = w.allocation_view(&operator)?.active;
        let old = w.allocation_view(&site)?.active;
        let cash = w.ledger.default_account(MINE).unwrap().available;
        let kit = w.quote_kit(&farm, &center, target, lines, MINE, cash)?.unwrap();
        let cost = kit.total;
        w.order_kit(kit, &buyer.account())?;
        assert_eq!(w.ledger.default_account(MINE).unwrap().available, cash - cost);
        assert!(!w.organization_operating(&site));
        assert_eq!(w.allocation_view(&site)?.active, old);
        let view = w.allocation_view(&operator)?;
        assert_eq!(view.active, before + 1);
        assert!(view.items.iter().any(|i| i.id == format!("equipment:{site}") && i.active));
        assert_eq!(w.allocation_summary(&operator)?.active, view.active);
        assert!(view.items.iter().any(|i| i.id == format!("equipment:{site}") && i.detail.contains("在途")));
        let lots = w.allocation_lots().filter(|l| l.pending_equipment_site() == Some(site.as_str()))
            .map(|l| {
                assert_eq!(w.equipment_operator(l), Some(operator.as_str()));
                let FreightState::InTransit { reservation_id, .. } = &l.state else { panic!() };
                (l.id, *reservation_id)
            }).collect::<Vec<_>>();
        assert!(lots.len() >= 2);
        // Stop a scheduled consignment before boarding and return the
        // unused fare, then resume the original purchased lot.
        let &(id, reservation) = lots.iter().find(|(_, r)| !w.transport.moving(*r)).unwrap();
        w.transport.stop(reservation)?;
        w.transport.advance(w.clock.snapshot().total_minutes);
        w.settle_freight()?;
        assert!(matches!(w.allocation_lot(id).unwrap().state, FreightState::Interrupted { .. }));
        let item=format!("equipment:{site}");
        let order=w.pending_kit(&site).unwrap();
        assert!(!order.ready && w.kit_manifest_matches_site(&site,&order));
        assert!(!w.kit_matches_site(&site,&order));
        assert!(w.equipment_execution_pending(&operator,&item));
        assert!(w.equipment_execution_change(&operator,&item).is_err());
        assert!(w.equipment_execution_change(&site,"equipment").is_err());
        assert!(w.equipment_custody_change(&operator,&item).is_err());
        assert_eq!(w.allocation_view(&operator)?.active,before+1);
        assert!(w.allocation_view(&operator)?.items.iter().any(|i|
            i.id == format!("equipment:{site}") && i.detail.contains("中断待续运")));
        w.finance.private_credit.sites.get_mut(&site).unwrap().settlement_account = farm.account();
        w.resume_equipment_shipments()?;
        assert!(matches!(w.allocation_lot(id).unwrap().state, FreightState::Interrupted { .. }));
        w.finance.private_credit.sites.get_mut(&site).unwrap().settlement_account = buyer.account();
        w.resume_equipment_shipments()?;
        if let Some((key, ..)) = w.operated_offer(w.allocation_lot(id).unwrap(), &operator) {
            use crate::formal_bootstrap::allocation::AllocationChange;
            let change = AllocationChange::Start(key);
            assert!(w.check_allocation(&site, &change).is_err());
            w.apply_allocation(&operator, change)?;
            w.resume_equipment_shipments()?;
        }
        assert!(matches!(w.allocation_lot(id).unwrap().state,
            FreightState::InTransit { reservation_id, .. } if reservation_id != reservation));
        assert_eq!(w.allocation_view(&operator)?.active, before + 1);
        assert_eq!(w.allocation_lots().filter(|l| l.pending_equipment_site() == Some(site.as_str())).count(), lots.len());
        Ok(())
    }

    #[test]
    fn p492_split_machinery_debits_each_source_and_restores_one_order() -> io::Result<()> {
        let (b, mut w) = funded()?;
        let farm = w.enterprises.lines[FARM].plant.clone();
        let center = w
            .credit_center(&farm)
            .unwrap_or_else(|_| w.macro_economy.markets()[&farm.polity].id.clone());
        let lines = farm.daily_capacity as u32;
        let options = catalog().site_options(&farm.recipe, lines, farm.batch_scale());
        let target = options.method("farm_wheat.tractor")?;
        let need = i64::from(target.equipment_milli["machinery"]);
        let shelf = need as f64 * 0.0006;
        let markets = w.macro_economy.local.keys().cloned().collect::<Vec<_>>();
        for source in &markets {
            w.macro_economy
                .set_test_local_inventory(source, "kerosene", 100.);
            w.macro_economy
                .set_test_local_inventory(source, "machinery", shelf);
        }
        let cash = w.ledger.default_account(FARM).unwrap().available;
        let before = w.ledger.cash_conservation();
        let kit = w
            .quote_kit(&farm, &center, target, lines, FARM, cash)?
            .expect("no individual seller can supply the equipment");
        let cost = kit.total;
        assert!(w
            .quote_kit(&farm, &center, target, lines, FARM, cost - 1)?
            .is_none());
        for source in &markets {
            w.macro_economy
                .set_test_local_inventory(source, "machinery", 0.);
        }
        w.order_kit(kit, &farm.account())?;
        for source in &markets {
            assert_eq!(
                w.macro_economy.local[source].goods["kerosene"].inventory,
                100.
            );
            w.macro_economy
                .set_test_local_inventory(source, "machinery", shelf);
        }
        let kit = w
            .quote_kit(&farm, &center, target, lines, FARM, cost)?
            .unwrap();
        assert_eq!(w.ledger.default_account(FARM).unwrap().available, cash);
        assert!(w.pending_kit(&farm.organization()).is_none());
        w.order_kit(kit, &farm.account())?;
        let withdrawals = markets
            .iter()
            .map(|source| shelf - w.macro_economy.local[source].goods["machinery"].inventory)
            .collect::<Vec<_>>();
        assert!(withdrawals.iter().filter(|&&q| q > 0.).count() >= 2);
        assert!((withdrawals.iter().sum::<f64>() * 1000. - need as f64).abs() < 1e-8);
        assert_eq!(
            w.macro_economy.local[&center].goods["machinery"].inventory,
            shelf
        );
        assert_eq!(
            w.ledger.default_account(FARM).unwrap().available,
            cash - cost
        );
        assert_eq!(w.ledger.cash_conservation(), before);
        assert_eq!(w.retrofit_counts(), (1, 0, 0, 0));
        w.validate_freight()?;
        w.validate_kits()?;
        let restored = b.restore_native(serde_json::from_value(w.snapshot())?)?;
        let pending = restored.pending_kit(&farm.organization()).unwrap();
        assert!(!pending.ready);
        assert_eq!(pending.machinery, need);
        drop(w);
        let mut w=restored;
        // A second buyer contracts across the French-German frontier. Use
        // the same paid freight and vote on its execution, never on ownership.
        use crate::formal_bootstrap::{market_party::OrgId,council::{Measure,Stage},
            organization_diplomacy::{DiplomaticOrder,DiplomaticAction,TreatyKind}};
        let mine=w.enterprises.lines[MINE].plant.clone();
        let org=mine.organization();
        let id=OrgId::new(&org)?;
        let center=w.credit_center(&mine)?;
        let lines=mine.daily_capacity as u32;
        let options=catalog().site_options(&mine.recipe,lines,mine.batch_scale());
        let electric=options.method("coal_mine.electric")?;
        for market in &markets {
            let available=if w.macro_economy.local[market].unit=="country_fra" {100.} else {0.};
            w.macro_economy.set_test_local_inventory(market,"machinery",available);
        }
        let cash=w.ledger.default_account(MINE).unwrap().available;
        let kit=w.quote_kit(&mine,&center,electric,lines,MINE,cash)?.expect("French equipment seller");
        let paid=kit.total;
        w.order_kit(kit,&mine.account())?;
        let order=w.pending_kit(&org).unwrap();
        assert!(!w.equipment_execution_pending(&org,"equipment"));
        let embargo=|w:&mut InitialWorld,on:bool|w.apply_diplomatic_order(DiplomaticOrder {
            id:w.next_diplomatic_order_id(),issuer:"organization:gov_country_fra".into(),
            counterparty:"organization:gov_german_empire".into(),
            decision:if on {DiplomaticAction::Conclude{treaty:TreatyKind::Embargo,until_day:None}}
                else {DiplomaticAction::Terminate{treaty:TreatyKind::Embargo}},
        });
        embargo(&mut w,true)?;
        for _ in 0..5 {
            if w.equipment_execution_change(&org,"equipment").is_ok() {break;}
            w.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new())?;
        }
        let change=w.equipment_execution_change(&org,"equipment")?;
        assert!(w.equipment_execution_pending(&org,"equipment"));
        assert!(w.equipment_custody_change(&org,"equipment").is_err());
        assert!(!w.may_order(&id,&Measure::Allocate(change.clone())));
        assert!(w.apply_player_allocation(&org,change.clone()).is_err());
        assert!(w.apply_allocation(&org,change.clone()).is_err());
        let number=w.file_kit_motion(&id,change.clone())?;
        let due=w.organization_motions(&id).iter().find(|m|m.number==number).unwrap().implementation_day();
        let lots=|w:&InitialWorld|w.allocation_lots().filter(|l|l.equipment_order()==Some(order.key.as_str()))
            .map(|l|(l.id,l.owner().to_owned(),l.quantity_milli,l.purchase_centimes,l.freight_centimes,
                l.kit_stop_ticket(),format!("{:?}",l.state))).collect::<Vec<_>>();
        let stopped=lots(&w);
        assert!(stopped.iter().any(|l|l.5.is_some()));
        w.advance_migrated_domains((due-w.clock.current_day())*MINUTES_PER_DAY,&BTreeMap::new())?;
        let motion=w.organization_motions(&id).iter().find(|m|m.number==number).unwrap();
        assert_eq!(motion.stage,Stage::Completed,"{motion:?}");
        assert!(w.org_registry.allocation.kit_terminated(&order.key));
        assert!(w.allocation_view(&org)?.items.iter().any(|i|i.id=="equipment" && !i.active));
        assert!(w.equipment_execution_change(&org,"equipment").is_err());
        let mut w=b.restore_native(serde_json::from_value(w.snapshot())?)?;
        assert!(w.org_registry.allocation.kit_terminated(&order.key));
        assert_eq!(lots(&w),stopped);
        assert_eq!(w.retrofit_invoice(&order.key,MINE,0),Some(paid));
        assert!(w.check_allocation(&org,&change).is_err());
        embargo(&mut w,false)?;
        w.resume_equipment_shipments()?;
        assert_eq!(lots(&w),stopped);
        let resume=w.equipment_execution_change(&org,"equipment")?;
        assert!(matches!(resume,crate::formal_bootstrap::allocation::AllocationChange::KitExecution{resume:true,..}));
        assert!(w.apply_player_allocation(&org,resume.clone()).is_err());
        assert!(!w.may_order(&id,&Measure::Allocate(resume.clone())));
        let signed=|w:&InitialWorld|w.allocation_lots().filter(|l|l.equipment_order()==Some(order.key.as_str()))
            .map(|l|(l.id,l.owner().to_owned(),l.origin.clone(),l.good.clone(),l.quantity_milli,l.purchase_centimes,
                l.test_purchase_reference()))
            .collect::<Vec<_>>();
        let purchased=signed(&w);
        let slots=|w:&InitialWorld|->io::Result<usize>{
            Ok(w.allocation_view(&org)?.items.iter().filter(|i|i.id=="equipment" && i.active).count())
        };
        let before=w.allocation_view(&org)?.active;
        let second=w.file_kit_motion(&id,resume.clone())?;
        assert_ne!(second,number);
        assert_eq!(w.allocation_view(&org)?.active,before);
        assert_eq!(slots(&w)?,0);
        assert_eq!(lots(&w),stopped);
        let decide=w.organization_motions(&id).iter().find(|m|m.number==second).unwrap().decide;
        w.advance_migrated_domains((decide-w.clock.current_day())*MINUTES_PER_DAY,&BTreeMap::new())?;
        let vote=w.organization_motions(&id).iter().find(|m|m.number==second).unwrap();
        assert_eq!(vote.stage,Stage::Approved,
            "{vote:?}。权源 {:?}，原单复核 {:?}，占位/容量 {:?}，实际产线 {:?}，货批 {:?}",
            w.measure_basis(&id,&vote.measure), w.check_allocation(&org,&resume),
            w.allocation_view(&org).map(|v|(v.active,v.capacity)),
            w.private_credit().sites.get(&org).map(|s|s.daily_capacity), lots(&w));
        assert_eq!(slots(&w)?,0);
        assert_eq!(lots(&w),stopped);
        assert!(w.org_registry.allocation.kit_terminated(&order.key));
        let deadline=vote.deadline;
        let tickets=stopped.iter().filter_map(|l|Some((l.0,l.5?))).collect::<Vec<_>>();
        let restrictions=|w:&InitialWorld| {
            ["organization:gov_country_fra","organization:gov_kingdom_of_belgium"].into_iter()
                .filter(|issuer|w.trade_restrictions(issuer,"organization:gov_german_empire")
                    .is_some_and(|r|r.embargo)).collect::<Vec<_>>()
        };
        eprintln!("第 {decide} 日恢复案通过，法、比对德现行禁运签发方 {:?}，原单复核 {:?}",
            restrictions(&w), w.check_allocation(&org,&resume));
        // A successful ballot still needs a real departure quote at execution.
        // A later route opening may satisfy the same mandate up to its deadline.
        loop {
            w.advance_migrated_domains(MINUTES_PER_DAY,&BTreeMap::new())?;
            let decision=w.organization_motions(&id).iter().find(|m|m.number==second).unwrap();
            if decision.stage==Stage::Completed {break;}
            let banned=decision.note.contains("禁运尚未解除");
            let waiting_slot=decision.note.contains("恢复原单须重新取得执行名额");
            assert!(matches!(decision.stage,Stage::Executing|Stage::Failed)
                && (banned || waiting_slot || decision.note.contains("实停地至原厂尚无可行余程")),"{decision:?}");
            assert_eq!(slots(&w)?,0);
            assert_eq!(lots(&w),stopped);
            assert!(w.org_registry.allocation.kit_terminated(&order.key));
            assert_eq!(w.retrofit_invoice(&order.key,MINE,0),Some(paid));
            if w.clock.current_day()>=deadline {
                assert_eq!(decision.stage,Stage::Failed);
                assert!(decision.note.contains("实停地至原厂尚无可行余程"),"{decision:?}");
                assert!(!w.kit_routes_available(&tickets));
                assert!(w.org_registry.allocation.kit_terminated(&order.key));
                eprintln!("第二案已通过，余程不可行，逾期未恢复");
                let restored=b.restore_native(serde_json::from_value(w.snapshot())?)?;
                assert_eq!(lots(&restored),stopped);
                assert_eq!(slots(&restored)?,0);
                assert_eq!(restored.retrofit_invoice(&order.key,MINE,0),Some(paid));
                return Ok(());
            }
            if banned {
                assert!(w.check_allocation(&org,&resume).unwrap_err().to_string().contains("禁运尚未解除"));
                w.resume_equipment_shipments()?;
                assert_eq!(lots(&w),stopped);
                let issuers=restrictions(&w);
                assert!(!issuers.is_empty(),"现行限制不属于法国或比利时对德禁运");
                for issuer in issuers {
                    eprintln!("第 {} 日原单仍停运，解除 {issuer} 对德禁运",w.clock.current_day());
                    w.apply_diplomatic_order(DiplomaticOrder {
                        id:w.next_diplomatic_order_id(),issuer:issuer.into(),
                        counterparty:"organization:gov_german_empire".into(),
                        decision:DiplomaticAction::Terminate{treaty:TreatyKind::Embargo},
                    })?;
                    if !w.check_allocation(&org,&resume).is_err_and(|e|e.to_string().contains("禁运尚未解除")) {
                        break;
                    }
                }
                assert_eq!(slots(&w)?,0);
                assert_eq!(lots(&w),stopped);
            } else if waiting_slot {
                assert_eq!(w.allocation_room(&org),0);
            }
        }
        assert!(!w.org_registry.allocation.kit_terminated(&order.key));
        assert_eq!(slots(&w)?,1);
        assert_eq!(signed(&w),purchased);
        assert_eq!(w.retrofit_invoice(&order.key,MINE,0),Some(paid));
        assert!(w.check_allocation(&org,&resume).is_err());
        for &(lot,ticket) in &tickets {
            let cargo=w.allocation_lot(lot).unwrap();
            assert!(cargo.kit_had_ticket(ticket));
            if cargo.kit_stop_ticket()==Some(ticket) {
                assert!(w.operated_offer(cargo,&org).is_some() || w.kit_test_route_blocked_or_unfunded(lot),
                    "余程未续且没有追加款、资金或路线限制");
            } else {
                assert!(cargo.kit_forwarded_from_stop(ticket));
            }
        }
        let after=lots(&w);
        let mut restored=b.restore_native(serde_json::from_value(w.snapshot())?)?;
        assert_eq!(slots(&restored)?,1);
        assert_eq!(lots(&restored),after);
        assert_eq!(signed(&restored),purchased);
        assert_eq!(restored.retrofit_invoice(&order.key,MINE,0),Some(paid));
        assert_eq!(restored.pending_kit(&org).unwrap().key,order.key);
        assert!(restored.check_allocation(&org,&resume).is_err());
        restored.validate_kits()?;
        restored.validate_freight()?;
        Ok(())
    }

    #[test]
    fn production_switch_pays_once_requires_power_and_stops_for_full_days() -> io::Result<()> {
        let (_, mut w) = funded()?;
        let plant = &w.enterprise_opening.industry[MINE];
        let center = w
            .credit_center(plant)
            .unwrap_or_else(|_| w.macro_economy.markets()[&plant.polity].id.clone());
        let before = w.ledger.default_account(MINE).unwrap().available;
        let org = plant.organization();
        let mut line = w.enterprises.lines.remove(MINE).unwrap();
        w.review_method(MINE, &mut line, &BTreeMap::new())?;
        w.enterprises.lines.insert(MINE.into(), line);
        assert!(
            w.pending_kit(&org).is_none(),
            "high-margin monopoly should wait"
        );
        squeeze(&mut w, MINE)?;
        squeeze(&mut w, FARM)?;
        w.macro_economy
            .set_test_local_inventory(&center, "electricity_service", 9.199);
        w.settle_production_methods()?;
        assert!(w.production_method(MINE).unwrap().retrofit().is_none());
        // The opening meter can exceed the undrawn stock. Below both
        // thresholds the mine can still buy steam drainage and its fuel.
        let generation = w.macro_economy.local[&center].goods["electricity_service"].produced;
        let order = w.pending_kit(&org).expect("opening debit must have a signed kit");
        let lots = w.allocation_lots().filter(|l| l.pending_equipment_site() == Some(org.as_str()))
            .collect::<Vec<_>>();
        let key = lots[0].pending_equipment_order().unwrap();
        assert!(lots.iter().all(|l| l.pending_equipment_order() == Some(key)));
        let debit = before - w.ledger.default_account(MINE).unwrap().available;
        assert!(debit > 0);
        assert_eq!(w.retrofit_invoice(key, MINE, 0), Some(debit));
        println!("mine generation={generation} target={} debit={debit} goods/quantity/purchase/fare={:?}",
            order.target, lots.iter().map(|l| (&l.good, l.quantity_milli, l.purchase_centimes, l.freight_centimes)).collect::<Vec<_>>());
        if generation < 9.2 {
            assert_eq!(order.target, "coal_mine.steam_drainage");
            assert_eq!(order.machinery, 6800);
            assert_eq!(lots.iter().filter(|l| l.good == "coal").map(|l| l.quantity_milli).sum::<i64>(), 1000);
        } else {
            assert_eq!(order.target, "coal_mine.electric");
            assert_eq!(order.machinery, 7600);
        }
        w.validate_freight()?;
        w.validate_kits()?;
        drop(w);

        // Compare a fresh funded mine. An existing contract cannot be
        // switched to another kit by raising the available power.
        let (bootstrap, mut w) = funded()?;
        squeeze(&mut w, MINE)?;
        squeeze(&mut w, FARM)?;
        assert_eq!(w.ledger.default_account(MINE).unwrap().available, before);
        w.macro_economy
            .set_test_local_inventory(&center, "electricity_service", 9.2);
        w.macro_economy.local.get_mut(&center).unwrap().goods
            .get_mut("electricity_service").unwrap().produced = 9.2;
        let rivals = BTreeMap::from([(
            (center.clone(), "coal".to_owned()),
            BTreeSet::from(["firm:rival".into()]),
        )]);
        let mut line = w.enterprises.lines.remove(MINE).unwrap();
        w.review_method(MINE, &mut line, &rivals)?;
        w.enterprises.lines.insert(MINE.into(), line);
        let paid = before - w.ledger.default_account(MINE).unwrap().available;
        assert!(paid > 0);
        let order = w.pending_kit(&org).expect("loss-making mine should order");
        assert!(!order.ready);
        assert_eq!(order.target, "coal_mine.electric");
        assert!(w.equipment_custody_change(&org, "equipment").is_err());
        let key = w.allocation_lots().find(|l| l.pending_equipment_site() == Some(org.as_str()))
            .unwrap().pending_equipment_order().unwrap().to_owned();
        assert_eq!(w.retrofit_invoice(&key, MINE, 0), Some(paid));
        assert_eq!(order.machinery, 7600);
        assert_eq!(
            w.production_method(MINE).unwrap().operating_id(),
            Some("coal_mine")
        );
        assert_eq!(
            w.macro_economy.local[&center].goods["machinery"].inventory,
            100.
        );
        w.settle_production_methods()?;
        assert_eq!(
            w.ledger.default_account(MINE).unwrap().available,
            before - paid
        );
        w.validate_freight()?;
        w.validate_kits()?;
        let mut idle_days = 0;
        let mut checked_delivery = false;
        for _ in 0..60 {
            let idle = w.production_method(FARM).unwrap().retrofit().is_some();
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
            if w.pending_kit(&org).is_some_and(|o| o.ready) {
                let balance = w.ledger.default_account(MINE).unwrap().available;
                let slots = w.allocation_view(&org)?.active;
                let store = w.equipment_custody_change(&org, "equipment")?;
                assert!(!w.equipment_execution_pending(&org,"equipment"));
                assert!(w.equipment_execution_change(&org,"equipment").is_err());
                w.apply_player_allocation(&org, store.clone())?;
                assert!(w.apply_player_allocation(&org, store.clone()).is_err());
                assert_eq!(w.allocation_view(&org)?.active + 1, slots);
                assert!(w.has_owned_equipment(&org));
                w = bootstrap.restore_native(serde_json::from_value(w.snapshot())?)?;
                assert_eq!(w.allocation_view(&org)?.active + 1, slots);
                assert_eq!(w.retrofit_invoice(&key, MINE, 0), Some(paid));
                assert!(w.org_registry.allocation.kit_stored(&key));
                w.macro_economy.set_test_local_inventory(&center, "electricity_service", 9.2);
                let goods = &mut w.macro_economy.local.get_mut(&center).unwrap().goods;
                goods.get_mut("electricity_service").unwrap().set_price(1.);
                goods.get_mut("coal").unwrap().set_price(1000.);
                assert_eq!(w.kit_return(&org, &org), Some(true));
                let mut mine = w.enterprises.lines.remove(MINE).unwrap();
                w.review_method(MINE, &mut mine, &BTreeMap::new())?;
                w.enterprises.lines.insert(MINE.into(), mine);
                assert!(w.production_method(MINE).unwrap().retrofit().is_none());
                let reuse = w.equipment_custody_change(&org, "equipment")?;
                w.apply_player_allocation(&org, reuse.clone())?;
                assert!(w.apply_player_allocation(&org, reuse).is_err());
                assert!(w.apply_player_allocation(&org, store).is_err());
                assert_eq!(w.allocation_view(&org)?.active, slots);
                assert_eq!(w.ledger.default_account(MINE).unwrap().available, balance);
                assert_eq!(w.pending_kit(&org).unwrap().machinery, 7600);
                w.macro_economy.set_test_local_inventory(&center, "electricity_service", 9.199);
                let goods = &mut w.macro_economy.local.get_mut(&center).unwrap().goods;
                goods.get_mut("electricity_service").unwrap().produced = 9.199;
                goods.get_mut("electricity_service").unwrap().set_price(1.);
                goods.get_mut("coal").unwrap().set_price(1000.);
                let mut mine = w.enterprises.lines.remove(MINE).unwrap();
                w.review_method(MINE, &mut mine, &BTreeMap::new())?;
                w.enterprises.lines.insert(MINE.into(), mine);
                assert!(w.production_method(MINE).unwrap().retrofit().is_none());
                assert_eq!(w.ledger.default_account(MINE).unwrap().available, balance);
                assert!(w.pending_kit(&org).is_some_and(|o| o.ready));
                assert_eq!(w.kit_return(&org, &org), None);
                deliver_power_to_mine(&mut w)?;
                assert_eq!(w.ledger.default_account(MINE).unwrap().available, balance - 50_000);
                checked_delivery = true;
            }
            if idle {
                assert_eq!(
                    w.stopped_plant_attributions()[FARM].reason,
                    StopReason::Retrofit
                );
                assert!(!w.enterprises.industry_daily_batches.contains_key(FARM));
                idle_days += 1;
            }
            if idle_days == 11
                && w.production_method(MINE)
                    .unwrap()
                    .contracts()
                    .next()
                    .is_some()
            {
                break;
            }
        }
        assert!(checked_delivery, "must check the delivered kit against both power levels");
        assert_eq!(idle_days, 11);
        let job = w
            .production_method(MINE)
            .unwrap()
            .contracts()
            .next()
            .unwrap();
        assert_eq!(job.target_id, "coal_mine.electric");
        assert_eq!(job.paid_centimes, 50_000);
        assert_eq!(job.machinery_milli, 7600);
        assert_eq!(w.org_registry.allocation.kit_history(&key).len(), 2);
        assert!(w.equipment_custody_change(&org, "equipment").is_err());
        w.validate_allocations()?;
        assert!(start_day(&w, MINE) > 0);
        w.validate_freight()?;
        w.validate_kits()?;
        let farm = &w.enterprises.lines[FARM].plant;
        assert_eq!(farm.method.as_ref().unwrap().id, "farm_wheat.reaper");
        assert_eq!(farm.inputs["wheat"], 900);
        assert_eq!(farm.inputs["phosphate_guano"], 850);
        assert_eq!(farm.outputs["wheat"], 21700);
        assert_eq!(
            farm.workers_per_batch,
            catalog().method("farm_wheat.reaper")?.crew()
        );
        assert_eq!(farm.resource_lot(), Some(("wheat", 20.)));
        let center = w
            .credit_center(farm)
            .unwrap_or_else(|_| w.macro_economy.markets()[&farm.polity].id.clone());
        let plant = farm.clone();
        for (id, price) in [("wheat", 100.), ("phosphate_guano", 1.)] {
            w.macro_economy.set_test_local_inventory(&center, id, 100.);
            w.macro_economy
                .local
                .get_mut(&center)
                .unwrap()
                .goods
                .get_mut(id)
                .unwrap()
                .set_price(price);
        }
        let node = w.macro_economy.local.get_mut(&center).unwrap();
        node.producer_cash = 1_000_000.;
        node.set_test_factory_order("wheat", 100.);
        // Delivery changes the date and hence household and processor demand.
        // Cover the full outstanding book, including the 100-unit export bid.
        w.macro_economy.set_test_local_inventory(&center, "wheat", 0.);
        let covered = w.macro_economy.commissioning_shortfall(&center, "wheat");
        w.macro_economy.set_test_local_inventory(&center, "wheat", covered);
        // A converted farm must still wait for an uncovered, paid lot.
        use crate::formal_macro::{IndustrialRun, ShiftCapacity};
        let minute = (w.clock.current_day() + 1) * MINUTES_PER_DAY;
        let shift = ShiftCapacity {
            batches: 1,
            crew: plant.workers_per_batch,
            labor_batches: 1,
            blocked_by: None,
        };
        let before = w.ledger.cash_conservation();
        let site = plant.site();
        let account = plant.account();
        let free = w.ledger.operating_cash(&account, FARM);
        let prior = w.macro_economy.factory_credit(&center, &site).map_or(0, |bill| bill.3);
        let initial_output = w.macro_economy.pending_factory_output(&center, "wheat");
        let invoice = match w.macro_economy.process_industrial_materials_with_wages(
            &plant,
            &center,
            shift,
            10_000,
            true,
            None,
            None,
            &mut w.ledger,
            minute,
            None,
        )? {
            IndustrialRun::Stopped(reason, Some(quote)) => {
                assert_eq!(reason, StopReason::NoFundedDemand, "{quote:?}");
                assert_eq!(quote.commissioned_batches, Some(0));
                assert!(quote.rounded_surplus > 0);
                quote.rounded_surplus
            }
            _ => panic!("shelf stock already covers this order"),
        };
        let lot = plant.outputs["wheat"];
        assert_eq!(w.ledger.cash_conservation(), before);
        assert_eq!(w.ledger.operating_cash(&account, FARM), free);
        assert_eq!(w.macro_economy.pending_factory_output(&center, "wheat"), initial_output);
        let prices = &w.macro_economy.local[&center].goods;
        let gross = (lot as f64 / 1000. * prices["wheat"].unit_price()).round() as i64;
        let inputs = 0.9 * prices["wheat"].input_price() + 0.85 * prices["phosphate_guano"].input_price();
        let payroll = w.macro_economy.industrial_wage_bill(&plant, &center, plant.workers_per_batch, 10_000).round() as i64;
        assert_eq!(invoice, gross - inputs.round() as i64 - payroll);
        let outlay = inputs.ceil() as i64 + payroll;
        assert!(free >= outlay && outlay <= gross);
        assert!(prior + gross <= gross * plant.shift_capacity().max(1) * 7);
        let node = w.macro_economy.local.get_mut(&center).unwrap();
        node.set_test_factory_order("wheat", 100. + lot as f64 / 1000.);
        assert_eq!(w.macro_economy.commission_batches(&center, "wheat", lot), 1);
        // The investor makes the quoted net invoice affordable. The farm
        // can front its own shift, so this deposit must remain in the market.
        let market = w.macro_economy.markets()[&plant.polity].id.clone();
        let cash = w.ledger.market_cash(&market);
        let wallet = w.ledger.default_account(INVESTOR).unwrap().available;
        w.ledger
            .buy_from_market(INVESTOR, &market, "test:reaper", invoice, minute)?;
        assert_eq!(
            w.ledger.default_account(INVESTOR).unwrap().available,
            wallet - invoice
        );
        assert_eq!(w.ledger.market_cash(&market), cash + invoice);
        let budget = w.macro_economy.trade_budget(&plant.polity, &w.ledger);
        assert!(budget >= invoice, "market budget {budget}, net invoice {invoice}");
        let produced = w.macro_economy.process_industrial_materials(
            &plant,
            &center,
            0,
            1,
            plant.workers_per_batch,
            &mut w.ledger,
            minute,
        )?;
        assert_eq!(produced, 1);
        assert_eq!(w.ledger.market_cash(&market), cash + invoice);
        assert_eq!(w.macro_economy.trade_budget(&plant.polity, &w.ledger), budget);
        assert_eq!(w.ledger.operating_cash(&account, FARM), free - outlay);
        assert_eq!(w.ledger.posted_amount(&format!("factory-spot-inputs:{site}:{minute}"),
            &account, crate::formal_ledger::SOURCE, "goods", &center), Some(inputs.ceil() as i64));
        assert_eq!(w.ledger.posted_amount(&format!("private-wage:{site}:{minute}"),
            &account, &format!("account:cohort:producers:{center}:0"), "wage", &site), Some(payroll));
        assert_eq!(w.macro_economy.factory_credit(&center, &site),
            Some((account.as_str(), minute, prior, prior + gross)));
        let (output, origin) = w.macro_economy.pending_factory_output(&center, "wheat");
        assert_eq!(output - initial_output.0, lot);
        let at_source = w.macro_economy.local[&center].short_legs.started();
        assert_eq!(origin - initial_output.1, if at_source { lot } else { 0 });
        assert_eq!(w.ledger.cash_conservation(), before);
        let stock = &w.macro_economy.local[&center].goods;
        assert!((stock["wheat"].inventory - (covered - 0.9)).abs() < 1e-9);
        assert_eq!(stock["phosphate_guano"].inventory, 99.15);
        Ok(())
    }

    fn commission_bridge_workshop(
        w: &mut InitialWorld, recipe: &str, technology: &str, target: &str,
        later: crate::formal_clock::GameClock,
    ) -> io::Result<crate::formal_enterprise::IndustrialPlant> {
        use crate::formal_bootstrap::{CityParcel, ConstructionKind, ConstructionPhase, ConstructionStart};
        let place = "place:berlin";
        w.register_arrival_organizations(place)?;
        let project = ConstructionStart {
            id: format!("construction:ai_capital_{recipe}--bridge"),
            organization: "organization:opening_berlin_merchant".into(),
            kind: ConstructionKind::NewFactory,
            parcel: CityParcel { city_id: "reba:chandler:162".into(), parcel_id: [1, 1] },
            footprint_m2: 36,
        };
        let sponsor = w.organization(&project.organization).unwrap();
        let actor = sponsor.principal().unwrap().to_owned();
        let account = sponsor.account.clone().unwrap();
        let buyer = sponsor.firm.clone().unwrap();
        let center = w.stock_center(&sponsor.unit, place);
        let seller = Ledger::market_account_id(&w.macro_economy.markets()[&sponsor.unit].id);
        let owner = &project.organization;
        let batch = catalog().method(recipe)?.batch(100);
        let output = &batch.primary_output;
        let (subject, fee) = if recipe == "steelworks" { ("ironworks", 120) } else { ("machine_tools", 100) };
        assert!(batch.required_technologies().any(|id| id == subject));
        assert!(!w.technology_known_by(owner, subject, 0));
        let money = w.ledger.cash_conservation();
        for good in ["cement", "steel", "lumber", "machinery"] {
            let stock = if good == "machinery" { 0.010 } else { 1. };
            w.macro_economy.set_test_local_inventory(&center, good, stock);
            w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(100.);
        }
        for (good, &qty) in &batch.inputs_milli {
            w.macro_economy.set_test_local_inventory(&center, good, 7. * f64::from(qty) / 1000.);
            w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
        }
        // Keep the structural steel on the shelf. Only the uncovered part of
        // the prepaid wholesale order counts toward a new production line.
        let shelf = if output == "steel" { f64::from(project.footprint_m2) / 1000. } else { 0. };
        w.macro_economy.set_test_local_inventory(&center, output, shelf);
        w.prepay_test_order(&buyer, &center, output, 1_000);
        let node = w.macro_economy.local.get_mut(&center).unwrap();
        node.goods.get_mut(output).unwrap().set_price(1_000.);
        node.set_test_factory_order(output, 1.);
        let invoice = w.private_build_cost(&project, place).unwrap();
        // Paid-in capital must cover the 28-day payroll reserve, research,
        // the entire construction bill and a week of working capital.
        w.ledger.transfer("test:bridge:construction", "account:opening_paris_workshop", &account,
            1_000, 0, "capital_equipment", owner)?;
        let capital = w.ledger.default_account(&buyer).unwrap().available;
        assert!(matches!(w.private_factory_status(&project, place), CommissionStatus::MissingKnowledge));
        assert!(w.start_enterprise_construction(&actor, project.clone()).is_err());
        assert_eq!(w.ledger.default_account(&buyer).unwrap().available, capital);
        assert!(w.ledger.payment(&project.id).is_none());
        assert!(!w.autonomous_research_has_effect(owner, subject));

        // Record one observation per close. Only the merchant's scheduled
        // capital review can expose this method to the research calendar.
        for _ in 1..=34 {
            w.clock.advance_minutes(MINUTES_PER_DAY)?;
            w.record_test_expansion_gaps();
            if let Some(method) = w.new_factory_research_method(owner) {
                assert_eq!(method, recipe);
                break;
            }
        }
        let day = w.clock.current_day();
        let minute = w.clock.snapshot().total_minutes;
        assert_eq!(w.new_factory_research_method(owner).as_deref(), Some(recipe));
        assert!(w.review_native_research_calendar(std::slice::from_ref(owner), false, false)?.contains(owner));
        let study = w.research_progress(owner).expect("scheduled merchant research");
        assert_eq!((study.technology, study.start_day, i64::from(study.required_days)), (subject, day, fee));
        assert!(w.ledger.has_payment(&format!("research:{owner}:{subject}:{minute}:0"),
            &account, &seller, fee, "research", subject));
        assert_eq!(w.ledger.default_account(&buyer).unwrap().available, capital - fee);
        for elapsed in 1..=fee {
            w.clock.advance_minutes(MINUTES_PER_DAY)?;
            w.settle_research_day(w.clock);
            assert_eq!(w.technology_known_by(owner, subject, day + elapsed), elapsed == fee);
        }
        let before = w.ledger.default_account(&buyer).unwrap().available;
        assert!(invoice <= before / 2);
        assert!(matches!(w.private_factory_status(&project, place), CommissionStatus::Authorized));
        let record = w.start_enterprise_construction(&actor, project.clone())?;
        assert_eq!(record.phase(), ConstructionPhase::Building);
        let plant = &record.economy.as_ref().unwrap().plant;
        assert_eq!(plant.recipe, recipe);
        let (org, firm) = (plant.organization(), plant.firm());
        assert_eq!(w.ledger.default_account(&buyer).unwrap().available, before - invoice);
        eprintln!("{owner} {subject} D{day}–D{} paid={fee} {recipe} build={invoice}", w.clock.current_day());
        assert!(w.organization(&org).is_none());
        assert!(w.start_research(&org, technology).is_err());
        assert!(!catalog().method(target)?.unlocked(later, |id| w.technology_known_by(&org, id, later.current_day())));
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.advance_enterprise_construction_day()?;
        assert_eq!(w.construction_records().find(|r| r.project.id == project.id).unwrap().phase(),
            ConstructionPhase::Completed);
        assert!(!w.technology_known_by(&org, subject, w.clock.current_day()));
        assert_eq!(w.ledger.cash_conservation(), money);
        Ok(w.enterprises.lines[&firm].plant.clone())
    }

    #[test]
    fn formal_bridge_facilities_switch_paid_bills_and_stop_without_new_input() -> io::Result<()> {
        use crate::formal_bootstrap::{bulk_trade::tests::three_continent_markets,
            enterprise_construction::tests::industrial_plans};
        use crate::formal_macro::{IndustrialRun, ShiftCapacity};
        let mut later = crate::formal_clock::GameClock::default();
        later.advance_minutes(8 * 366 * MINUTES_PER_DAY)?;
        let mut bootstrap = three_continent_markets(&[]);
        let _plans = industrial_plans(&mut bootstrap, &[("berlin", "reba:chandler:162", 36)]);
        // Keep the full-size single-line bill controls. Exercise the actual
        // freight and retrofit contracts at three paid, initially empty sites.
        for (recipe, target, technology, key_input, expensive_old, commissioned) in [
            ("steelworks", "steelworks.open_hearth", "foundry_reference_samples", "coal", "coke", false),
            ("cotton_mill", "cotton_mill.electric", "process_air_control", "electricity_service", "coal", false),
            ("steelworks", "steelworks.open_hearth", "foundry_reference_samples", "coal", "coke", true),
            ("cotton_mill", "cotton_mill.electric", "process_air_control", "electricity_service", "coal", true),
            ("paper_mill", "paper_mill.electric", "process_air_control", "electricity_service", "coal", true),
        ] {
            let mut w = bootstrap.create("united_states_1900")?;
            let treasury = w.ledger.treasury_account("organization:gov_german_empire")?;
            let capital = if commissioned { 10_000 } else { 50_000 };
            let buyer_cash = 10_000;
            w.macro_economy.fund_scenario_treasury("german_empire", &mut w.ledger, &treasury, 0, capital + buyer_cash)?;
            let opening = w.industrial_plants().find(|(p, _)| p.recipe == recipe && p.batch_scale() == 1)
                .map(|(p, _)| p.clone());
            if opening.is_none() {
                assert_eq!(recipe, "paper_mill");
                assert!(commissioned);
            }
            let base = if commissioned {
                commission_bridge_workshop(&mut w, recipe, technology, target, later)?
            } else {
                opening.expect("full-size opening plant")
            };
            assert_eq!(base.recipe, recipe);
            let firm = base.firm();
            let center = w.credit_center(&base).unwrap_or_else(|_| w.macro_economy.markets()[&base.polity].id.clone());
            let market = w.macro_economy.markets()[&base.polity].id.clone();
            let scale = base.batch_scale();
            let options = catalog().site_options(recipe, 1, scale);
            let target_method = options.method(target)?;
            assert!(!base.inputs.contains_key(key_input), "{recipe}");
            let required = target_method.required_technologies().collect::<BTreeSet<_>>();
            assert!(required.contains(technology));
            let quote = |good: &str| Some(if good == expensive_old { 100_000 }
                else if good == target_method.primary_output { 1_000 } else { 1 });
            let terms = LocalTerms {
                unit_centimes: &quote,
                hourly_wage_milli: &|_, _| Some(1),
                available_electricity_milli: 100_000,
            };
            let state = w.production_method(&firm).expect("registered production line");
            let locked = options.evaluate(state, later,
                |id| id != technology && required.contains(id), &terms, 1000)?;
            // A valid, unrelated older process (e.g. puddling) may be
            // recommended. Lack of the pilot blueprint must exclude its bill.
            assert_ne!(locked.recommended_id(), target);
            assert!(!locked.estimates.iter().any(|row| row.method_id == target));
            assert_eq!(state.operating_id(), Some(recipe));
            let payer = base.account();
            let contractor = Ledger::market_account_id(&market);
            w.ledger.ensure_market_seller(&market)?;
            let minute = w.clock.snapshot().total_minutes;
            w.ledger.transfer("test:bridge:capital", &treasury, &payer, capital,
                minute, "capital_equipment", &firm)?;
            w.ledger.transfer("test:bridge:buyer", &treasury, &contractor, buyer_cash, minute, "purchase", &market)?;
            let money_before = w.ledger.cash_conservation();
            let org = base.organization();
            let before_locked = w.ledger.default_account(&firm).unwrap().available;
            assert!(!w.technology_known_by(&org, technology, 0));
            assert!(w.start_research(&org, technology).is_err());
            assert_eq!(w.ledger.default_account(&firm).unwrap().available, before_locked);
            // All five sites start their own studies on the same date. Close
            // any other projects started in the merchant's batch on their due day.
            if commissioned {
                while w.clock.current_day() < 6 * 366 {
                    w.clock.advance_minutes(MINUTES_PER_DAY)?;
                    w.settle_research_day(w.clock);
                }
            } else {
                w.clock.advance_minutes(6 * 366 * MINUTES_PER_DAY)?;
            }
            let knowledge = {
                let line = w.production_method(&firm).expect("registered production line");
                assert_eq!(line.operating_id(), Some(recipe));
                assert_eq!(w.organization(&org).unwrap().firm.as_deref(), Some(firm.as_str()));
                let projects: &[&str] = if recipe == "steelworks" {
                    &["ironworks", technology]
                } else {
                    &["machine_tools", "electric_generators", "ac_distribution", technology]
                };
                for &id in projects {
                    if w.technology_known_by(&org, id, w.clock.current_day()) { continue; }
                    let fee = i64::from(w.technologies()[id].research_days);
                    let minute = w.clock.snapshot().total_minutes;
                    let before = w.ledger.default_account(&firm).unwrap().available;
                    w.start_research(&org, id)?;
                    assert!(w.ledger.has_payment(&format!("research:{org}:{id}:{minute}:0"),
                        &payer, &contractor, fee, "research", id));
                    assert_eq!(w.ledger.default_account(&firm).unwrap().available, before - fee);
                    w.clock.advance_minutes((fee - 1) * MINUTES_PER_DAY)?;
                    w.settle_research_day(w.clock);
                    assert!(!w.technology_known_by(&org, id, w.clock.current_day()));
                    w.clock.advance_minutes(MINUTES_PER_DAY)?;
                    w.settle_research_day(w.clock);
                    assert!(w.technology_known_by(&org, id, w.clock.current_day()));
                    eprintln!("{org} {id} D{}–D{} paid={fee}", minute / MINUTES_PER_DAY, w.clock.current_day());
                }
                assert!(w.clock.current_day() <= later.current_day());
                let known = |id: &str| w.technology_known_by(&org, id, later.current_day());
                assert!(target_method.unlocked(later, known));
                required.into_iter().filter(|id| known(id)).collect::<BTreeSet<_>>()
            };
            let allows = |id: &str| knowledge.contains(id);
            let balance_before = w.ledger.default_account(&firm).unwrap().available;
            let need = i64::from(target_method.equipment_milli["machinery"]);
            let mut undelivered = w.delivered_machinery(&firm);
            assert_eq!(undelivered, 0);
            let mut order = None;
            let equipment_cost = if commissioned {
                assert!(base.initial_materials().is_empty());
                assert_eq!(w.wages.unpaid_for(&payer), 0);
                assert_eq!(base.daily_capacity, 1);
                let mut cargo = target_method.starting_fuel(options.method(recipe)?);
                for (good, &qty) in &target_method.equipment_milli {
                    *cargo.entry(good.clone()).or_default() += i64::from(qty);
                }
                // Offer the complete bill outside the destination. Keep each
                // seller's domestic cover and let freight choose reachable lots.
                for source in w.macro_economy.local.keys().filter(|s| *s != &center).cloned().collect::<Vec<_>>() {
                    for (good, &qty) in &cargo {
                        let node = &w.macro_economy.local[&source];
                        let cover = 10. * node.goods[good].demanded.max(node.funded_daily_orders(good));
                        let stock = node.goods[good].inventory.max(cover + 1. + qty as f64 / 1000.);
                        w.macro_economy.set_test_local_inventory(&source, good, stock);
                        w.macro_economy.local.get_mut(&source).unwrap().goods.get_mut(good).unwrap().set_price(100.);
                    }
                }
                let budget = balance_before - i64::from(target_method.retrofit_centimes);
                let kit = w.quote_kit_arriving_by(&base, &center, target_method, 1, &firm, budget,
                    later.snapshot().total_minutes)?
                    .unwrap_or_else(|| panic!("no delivered quote for {target}"));
                for (good, &qty) in &cargo {
                    let shipped = kit.test_shipments_for(good).map(|(source, amount, _)| {
                        assert_ne!(source, center.as_str());
                        amount
                    }).sum::<i64>();
                    assert_eq!(shipped, qty, "{target} {good}");
                }
                let (cost, arrival, key) = (kit.total, kit.arrival, kit.key().to_owned());
                let machinery = kit.machinery_purchase();
                assert!(machinery > 0 && cost > machinery);
                assert_eq!(w.ledger.default_account(&firm).unwrap().available, balance_before);
                w.checkout_kit(kit, &payer, None)?;
                assert_eq!(w.retrofit_invoice(&key, &firm, w.clock.current_day()), Some(cost));
                assert_eq!(w.retrofit_machinery_invoice(&key, &firm, w.clock.current_day()), Some(machinery));
                assert_eq!(w.ledger.default_account(&firm).unwrap().available, balance_before - cost);
                eprintln!("{org} {target} cargo_milli={cargo:?} machinery={machinery} paid={cost} arrival={arrival}");
                assert!(!w.pending_kit(&org).unwrap().ready);
                assert_eq!(w.delivered_machinery(&firm), 0);
                w.validate_freight()?;
                w.validate_kits()?;
                assert!(arrival <= later.snapshot().total_minutes);
                w.clock = later;
                w.transport.advance(later.snapshot().total_minutes);
                w.settle_freight()?;
                let delivered = w.pending_kit(&org).unwrap();
                assert!(delivered.ready);
                assert_eq!(delivered.target, target);
                assert_eq!(delivered.machinery, need);
                assert_eq!(w.delivered_machinery(&firm), need);
                order = Some(delivered);
                cost
            } else {
                // Single-line controls exercise the separate legacy contract
                // with equipment invoiced directly by the contractor.
                w.macro_economy.set_test_local_inventory(&center, "machinery", 100.);
                w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("machinery").unwrap().set_price(100.);
                w.macro_economy.construction_input_quote(&base.polity, &center, "machinery", need)?
            };
            let now = later.snapshot().total_minutes;
            let mut state = w.enterprises.lines.remove(&firm).unwrap().state;
            let decision = options.evaluate(&state, later, allows, &terms, 1000)?;
            assert_eq!(decision.recommended_id(), target, "{recipe}");
            let unpaid_equipment = if commissioned { 0 } else { equipment_cost };
            let before_conversion = w.ledger.default_account(&firm).unwrap().available;
            let mut legacy_lot = need;
            let equipment = if commissioned {
                &mut order.as_mut().expect("delivered retrofit order").machinery
            } else { &mut legacy_lot };
            let key = base.site();
            let close = || OldMethodClose {
                site_key: &key, method_id: recipe, through_minute: now, open_batches: 0,
                reserved_input_milli: 0, undelivered_output_milli: 0, unpaid_centimes: 0,
            };
            assert!(state.begin_funded(&options, target, &decision, later, allows, close(), RetrofitResources {
                ledger: &mut w.ledger, payer: &payer, contractor: &contractor,
                free_machinery_milli: &mut undelivered,
            }, 1, scale, unpaid_equipment).is_err());
            assert_eq!(undelivered, 0);
            assert_eq!(state.operating_id(), Some(recipe));
            assert_eq!(w.ledger.default_account(&firm).unwrap().available, before_conversion);
            assert!(state.begin_funded(&options, target, &decision, later,
                |id| id != technology && allows(id), close(), RetrofitResources {
                    ledger: &mut w.ledger, payer: &payer, contractor: &contractor,
                    free_machinery_milli: equipment,
                }, 1, scale, unpaid_equipment).is_err());
            assert_eq!(state.operating_id(), Some(recipe));
            assert_eq!(w.ledger.default_account(&firm).unwrap().available, before_conversion);
            assert_eq!(*equipment, need);
            assert!(w.ledger.payment(&format!("tech_pm:{key}:{now}")).is_none());
            state.begin_funded(&options, target, &decision, later, allows, close(), RetrofitResources {
                ledger: &mut w.ledger, payer: &payer, contractor: &contractor,
                free_machinery_milli: equipment,
            }, 1, scale, unpaid_equipment)?;
            assert_eq!(state.operating_id(), None);
            assert_eq!(*equipment, 0);
            let job = state.retrofit().unwrap();
            assert!(w.ledger.has_payment(&job.receipt(&key), &payer, &contractor,
                i64::from(target_method.retrofit_centimes), "capital_equipment", &format!("{recipe}:{target}")));
            if let Some(order) = order {
                assert!(job.uses_freight());
                w.install_kit(order, now);
                assert!(w.pending_kit(&org).is_none());
            }
            assert_eq!(w.ledger.default_account(&firm).unwrap().available,
                balance_before - i64::from(target_method.retrofit_centimes) - equipment_cost);
            let elapsed = 45.min(i64::from(target_method.retrofit_days) - 1);
            let mut midway = later;
            midway.advance_minutes(elapsed * MINUTES_PER_DAY)?;
            state.advance(catalog(), midway, allows)?;
            assert_eq!(state.operating_id(), None);
            assert_eq!(i64::from(state.retrofit().unwrap().remaining_days),
                i64::from(target_method.retrofit_days) - elapsed);
            let checkpoint = serde_json::to_vec(&state)?;
            let restored = FacilityPmState::restore(
                catalog(), serde_json::from_slice(&checkpoint)?, &w.ledger, midway,
            )?;
            assert_eq!(serde_json::to_vec(&restored)?, checkpoint);
            state = restored;
            let mut completed = later;
            completed.advance_minutes(i64::from(target_method.retrofit_days) * MINUTES_PER_DAY)?;
            state.advance(catalog(), completed, allows)?;
            assert_eq!(state.operating_id(), Some(target));
            let mut projected = Line::project(&base, &state)?;
            w.clock = completed;
            if commissioned {
                w.enterprises.lines.insert(firm.clone(), Line::install(&base, state)?);
                w.validate_method_technology()?;
                w.validate_freight()?;
                w.validate_kits()?;
                assert_eq!(w.production_method(&firm).unwrap().operating_id(), Some(target));
                // The steel kit includes the initial fuel. The independent
                // shortage case below starts after those batches, not before.
                let mut stock = projected.initial_materials().clone();
                assert_eq!(stock, target_method.starting_fuel(options.method(recipe)?));
                projected.withdraw_prepaid(i64::from(target_method.batches_per_day), &mut stock, None);
                assert!(stock.values().all(|&q| q == 0));
                projected = projected.shift_stock(Some(&stock), None);
            }
            assert_eq!(projected.method.as_ref().unwrap().id, target);
            assert_eq!(projected.workers_per_batch, target_method.crew());
            let output = &target_method.primary_output;
            assert_eq!(projected.outputs[output], i64::from(target_method.outputs_milli[output]));

            let shift = || ShiftCapacity {
                batches: 1, crew: projected.workers_per_batch, labor_batches: 1, blocked_by: None,
            };
            for (good, amount) in &projected.inputs {
                let units = if good == key_input { 0. } else { *amount as f64 / 1000. + 1. };
                w.macro_economy.set_test_local_inventory(&center, good, units);
                w.macro_economy.local.get_mut(&center).unwrap().goods.get_mut(good).unwrap().set_price(1.);
            }
            w.macro_economy.set_test_local_inventory(&center, output, 0.);
            let advance = buyer_cash - w.macro_economy.local[&center].producer_cash.floor() as i64;
            if advance > 0 { w.prepay_test_order(&firm, &center, output, advance); }
            let stock = w.macro_economy.local.get_mut(&center).unwrap();
            stock.goods.get_mut(output).unwrap().set_price(1_000.);
            stock.set_test_factory_order(output, 100.);
            let opening = w.macro_economy.commissioning_shortfall(&center, output);
            assert!(opening > projected.outputs[output] as f64 / 1000.);
            let pending = w.macro_economy.pending_factory_output(&center, output).0;
            let minute = completed.snapshot().total_minutes + 1;
            match w.macro_economy.process_industrial_materials_with_wages(
                &projected, &center, shift(), 10_000, true, None, None, &mut w.ledger, minute, None,
            )? {
                IndustrialRun::Stopped(StopReason::MissingMaterials, Some(a)) => {
                    assert!(a.missing_materials.iter().any(|m| m.good == key_input));
                }
                _ => panic!("{recipe}: real production must stop without {key_input}"),
            }
            assert_eq!(w.macro_economy.commissioning_shortfall(&center, output), opening);

            let required = projected.inputs[key_input] as f64 / 1000.;
            let supply = required + 1.;
            w.macro_economy.set_test_local_inventory(&center, key_input, supply);
            assert!(matches!(w.macro_economy.process_industrial_materials_with_wages(
                &projected, &center, shift(), 10_000, true, None, None, &mut w.ledger, minute, None,
            )?, IndustrialRun::Produced(1)), "{recipe}: funded and physically supplied batch");
            let goods = &w.macro_economy.local[&center].goods;
            assert!((goods[key_input].inventory - (supply - required)).abs() <= 1e-12);
            let after = w.macro_economy.commissioning_shortfall(&center, output);
            assert!((opening - after - projected.outputs[output] as f64 / 1000.).abs() <= 1e-12);
            let made = w.macro_economy.pending_factory_output(&center, output).0 - pending;
            assert_eq!(made, projected.outputs[output]);
            assert_eq!(w.ledger.cash_conservation(), money_before, "{recipe}");
            eprintln!("{org} {target} D{} install={} crew={} inputs_milli={:?} {output}_milli={made}",
                completed.current_day(), target_method.retrofit_centimes, projected.workers_per_batch,
                projected.inputs);
        }
        Ok(())
    }

    #[test]
    fn p492_native_currency_cargo_and_active_contract() -> io::Result<()> {
        use crate::formal_bootstrap::finance::banknotes::Metal;
        let (b, mut w) = funded()?;
        w.trade_player_specie(Metal::Gold, 100)?;
        w.trade_player_notes("organization:gov_british_isles_1900", Metal::Gold, 20)?;
        squeeze(&mut w, MINE)?;
        w.settle_production_methods()?;
        assert!(w.pending_kit(&w.enterprises.lines[MINE].plant.organization()).is_some());
        w.check_492_reload(&b)?;
        for _ in 0..15 {
            w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
            deliver_power_to_mine(&mut w)?;
            if w.production_method(MINE).unwrap().retrofit().is_some() {
                return w.check_492_reload(&b);
            }
        }
        panic!("no active contract after delivery");
    }

    #[test]
    fn tech_pm_wwob_v2_15_plus_15_bytes() -> io::Result<()> {
        let (b, mut w) = funded()?;
        squeeze(&mut w, MINE)?;
        squeeze(&mut w, FARM)?;
        w.settle_production_methods()?;
        assert!(w
            .pending_kit(&w.enterprises.lines[MINE].plant.organization())
            .is_some());
        let saved = w.snapshot();
        w = b.restore_native(serde_json::from_value(saved)?)?;
        let slot = std::env::temp_dir().join(format!("wwo-pm-{}.bin", std::process::id()));
        let run = |w: &mut InitialWorld| -> io::Result<()> {
            for _ in 0..15 {
                w.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
                deliver_power_to_mine(w)?;
                let (cash, budget) = w.ledger.cash_conservation();
                assert_eq!(cash, budget);
            }
            Ok(())
        };
        run(&mut w)?;
        assert_eq!(
            w.production_method(MINE)
                .unwrap()
                .retrofit()
                .unwrap()
                .remaining_days,
            (16 + start_day(&w, MINE)) as u16
        );
        assert!(w
            .production_method(FARM)
            .unwrap()
            .contracts()
            .next()
            .is_some());
        let mut broken = w.snapshot();
        broken["production_methods"][MINE]["retrofit"]["remaining_days"] = 1.into();
        assert!(b.restore_native(serde_json::from_value(broken)?).is_err());
        write_native_slot(&slot, &w)?;
        let loaded = read_native_slot(&slot, &b);
        std::fs::remove_file(&slot)?;
        let mut restored = loaded?;
        assert_eq!(restored.production_method(MINE), w.production_method(MINE));
        assert_eq!(restored.production_method(FARM), w.production_method(FARM));
        let finish = |w: &mut InitialWorld| -> io::Result<Vec<u8>> {
            run(w)?;
            write_native_slot(&slot, w)?;
            let bytes = std::fs::read(&slot)?;
            std::fs::remove_file(&slot)?;
            assert!(bytes.starts_with(b"WWOB\x02"));
            Ok(bytes)
        };
        let expected = finish(&mut w)?;
        let resumed = finish(&mut restored)?;
        assert!(
            expected == resumed,
            "WWOB v2 day 30 differs after day 15 restore"
        );
        println!("WWOB v2 day 30 identical, {} bytes", resumed.len());
        let start = start_day(&restored, MINE);
        while restored.clock.current_day() < start + 31 {
            restored.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())?;
        }
        assert_eq!(
            restored.production_method(FARM).unwrap().current_id(),
            "farm_wheat.reaper"
        );
        let mine = &restored.enterprises.lines[MINE];
        assert_eq!(mine.state.operating_id(), Some("coal_mine.electric"));
        assert_eq!(mine.plant.shift_capacity(), 4);
        assert_eq!(mine.plant.inputs["electricity_service"], 2300);
        assert_eq!(mine.plant.inputs["machinery"], 10);
        assert_eq!(mine.plant.workers_per_batch, 580);
        assert_eq!(mine.plant.resource_lot(), Some(("coal", 25.)));
        assert_eq!(mine.batches_between(start, start + 31), 0);
        assert_eq!(mine.batches_between(start, start + 32), 2);
        assert!(!restored
            .enterprises
            .industry_daily_batches
            .contains_key(MINE));
        Ok(())
    }
}

/// A directed 1913 date control, not a thirteen-year economic simulation. The
/// old physical plant, input stocks, public local quotes, working money and wage
/// schedule all come from an actual formal opening. No new goods, money, price or
/// named worker is assigned. Only the component's date/knowledge are hypothetical.
#[test]
#[ignore = "requires WWO_DATA_DIR with the installed regional atlas and water geometry"]
fn batch3_refinery_existing_inventory_funded_installation() -> io::Result<()> {
    use crate::formal_bootstrap::WorldBootstrap;
    use crate::formal_clock::GameClock;
    let data=crate::formal_population::default_data_directory()?;
    let water=data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap=WorldBootstrap::load_from_with_water_geometry(&data,&water)?;
    let mut world=bootstrap.create("country_fra")?;
    let key="firm:branobel";
    let base=world.industrial_plants().find(|(p,_)|p.firm()==key).unwrap().0.clone();
    let current="oil_refinery";let next="oil_refinery.cracking";
    let firm=base.firm();let site=base.site();let payer=base.account();
    let national=world.macro_economy.markets()[&base.polity].id.clone();
    let center=world.administrative_market_book().unwrap().plant_market(&base,&national).unwrap().to_owned();
    let contractor=format!("account:market_receipts:{national}");
    let options=catalog().site_options(current,base.daily_capacity as u32,base.batch_scale());
    let target=options.method(next)?;
    let has=|id:&str| target.required_technologies().any(|t|t==id);
    let mut start=GameClock::default();let opening_clock=start;
    start.advance_minutes((13*365+3)*MINUTES_PER_DAY)?;
    assert_eq!(start.current_date().year,1913);
    let required=target.equipment_milli["machinery"] as i64;
    let mut state=world.enterprises.lines.remove(key).unwrap().state;
    assert_eq!(state.operating_id(),Some(current));
    assert!(!target.unlocked(opening_clock,has));assert!(!target.unlocked(start,|id|id!="refinery_cracking"));
    let decision={
        let node=&world.macro_economy.local[&center];
        let terms=LocalTerms{
            unit_centimes:&|id|node.goods.get(id).map(|g|g.price_centimes),
            hourly_wage_milli:&world.macro_economy.pm_wages(&center,current,10_000),
            available_electricity_milli:0,
        };
        options.evaluate(&state,start,has,&terms,365)?
    };
    assert_eq!(decision.recommended_id(),next,"unmodified local quotes do not justify this installation");
    let before=world.ledger.cash_difference_centimes();
    let company_cash=world.ledger.default_account(&firm).unwrap().available;
    let shelf=world.macro_economy.local[&center].goods["machinery"].inventory;
    let price=world.macro_economy.local[&center].goods["machinery"].price_centimes;
    let acquire=world.macro_economy.retail_quote(&base.polity,&center,"machinery",required,price)?;
    let paid=acquire.amount_centimes;
    let now=start.snapshot().total_minutes;
    let closed=OldMethodClose{site_key:&site,method_id:current,through_minute:now,open_batches:0,
        reserved_input_milli:0,undelivered_output_milli:0,unpaid_centimes:0};
    // No physical equipment => both original cash and installation remain intact.
    let mut missing=0;
    assert!(state.begin_retrofit(&options,next,&decision,start,has,closed,RetrofitResources{
        ledger:&mut world.ledger,payer:&payer,contractor:&contractor,free_machinery_milli:&mut missing}).is_err());
    assert_eq!(world.ledger.default_account(&firm).unwrap().available,company_cash);
    world.macro_economy.sell_existing_stock(&base.polity,&national,acquire,price,|cost|
        world.ledger.transfer("b3:brano:machine-purchase",&payer,&contractor,cost,now,"goods",&center))?;
    assert!((shelf-world.macro_economy.local[&center].goods["machinery"].inventory-required as f64/1000.).abs()<1e-7);
    let mut delivered=required;
    assert!(state.begin_retrofit(&options,next,&decision,start,|id|id!="refinery_cracking",closed,RetrofitResources{
        ledger:&mut world.ledger,payer:&payer,contractor:&contractor,free_machinery_milli:&mut delivered}).is_err());
    assert_eq!(delivered,required);
    state.begin_retrofit(&options,next,&decision,start,has,closed,RetrofitResources{
        ledger:&mut world.ledger,payer:&payer,contractor:&contractor,free_machinery_milli:&mut delivered})?;
    assert_eq!(delivered,0);assert_eq!(state.operating_id(),None);
    let installed_cost=i64::from(target.retrofit_centimes);
    assert_eq!(world.ledger.default_account(&firm).unwrap().available,company_cash-paid-installed_cost);
    let warm:FacilitySnapshot=serde_json::from_value(serde_json::to_value(&state)?)?;
    let mut saved=FacilityPmState::restore(&options,warm,&world.ledger,start)?;
    assert_eq!(saved.operating_id(),None);saved.advance(&options,start,has)?;
    let mut last=start;last.advance_minutes(i64::from(target.retrofit_days-1)*MINUTES_PER_DAY)?;
    saved.advance(&options,last,has)?;assert_eq!(saved.operating_id(),None);
    let mut complete=last;complete.advance_minutes(MINUTES_PER_DAY)?;
    saved.advance(&options,complete,has)?;assert_eq!(saved.operating_id(),Some(next));
    let actual_stock=base.inputs.keys().map(|g|(g.clone(),world.enterprises.opening_balance(&base,g))).collect();
    saved.retain_commissioned_stock(&actual_stock);
    let plant=Line::project(&base,&saved)?;
    assert_eq!(plant.inputs["machinery"],12);
    assert_eq!(plant.outputs["kerosene"],6100);
    assert_eq!(base.outputs["kerosene"],5200);
    assert_eq!(world.ledger.cash_difference_centimes(),before);
    let goods_before=&world.macro_economy.local[&center].goods;
    let machinery_before=goods_before["machinery"].inventory;
    let output_before=goods_before["kerosene"].inventory;
    assert_eq!(world.enterprises.industry_daily_batches.get(key).copied().unwrap_or(0),0);
    let shift=crate::formal_macro::ShiftCapacity{batches:1,crew:plant.workers_per_batch,labor_batches:1,blocked_by:None};
    let result=world.macro_economy.process_industrial_materials_with_wages(&plant,&center,shift,10_000,true,
        None,None,&mut world.ledger,complete.snapshot().total_minutes,None)?;
    // This direct single-shift control is not evidence of hiring or a world-day
    // output. Normal demand/cash/stock gates are deliberately not overridden.
    match result {
        crate::formal_macro::IndustrialRun::Produced(n)=>{
            assert_eq!(n,1);
            assert!((machinery_before-world.macro_economy.local[&center].goods["machinery"].inventory-0.012).abs()<1e-7);
            eprintln!("B3 directed actual posted shift: kerosene 6100 milli, coproduct 820 milli; machinery draw 12 milli");
        },
        crate::formal_macro::IndustrialRun::Stopped(reason,_)=>{
            assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory,machinery_before);
            assert_eq!(world.macro_economy.local[&center].goods["kerosene"].inventory,output_before);
            eprintln!("B3 directed first advanced shift stopped: {reason:?}");
        },
    }
    assert_eq!(world.ledger.cash_difference_centimes(),before);
    eprintln!("B3 directed {site}: {required} milli machinery actually purchased for {paid}, installed for {installed_cost}; {} downtime days",target.retrofit_days);
    Ok(())
}

/// Two natural settlements. The second always starts from the first day's native save.
#[test]
#[ignore = "requires V164 data and an isolated local save directory"]
fn joint_v164_two_day_restore() -> io::Result<()> {
    use crate::formal_bootstrap::{freight::FreightState, EconomicOpening, WorldBootstrap};
    use crate::formal_save::{native_slot_summary, read_native_slot, write_native_slot};
    let revision = EconomicOpening::JointIndustryRetailLamps1900V164;
    if std::env::var("WWO_B3_INDUSTRY_VERSION").as_deref() != Ok("v164") {
        return Err(invalid("expected WWO_B3_INDUSTRY_VERSION=v164"));
    }
    let root = std::env::var_os("WWO_ISOLATED_LOCAL_ROOT").filter(|v| !v.is_empty())
        .ok_or_else(|| invalid("missing WWO_ISOLATED_LOCAL_ROOT"))?;
    let root = std::fs::canonicalize(root)?;
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    let bootstrap = WorldBootstrap::load_joint_industry_v164_candidate(&data, &water)?;
    let observe = |w: &InitialWorld, day: i64, stage: &str| -> io::Result<_> {
        let clock = w.clock.snapshot();
        assert!(w.economic_opening == revision);
        assert_eq!((clock.total_minutes, clock.subminute_millis), (day * MINUTES_PER_DAY, 0));
        let cash = w.ledger.cash_difference_centimes();
        let credit = w.market_debug_snapshot(None)?.credit_reconciliation_difference;
        eprintln!("joint V164 {stage} minute={} cash_delta={cash} credit_delta={credit}", clock.total_minutes);
        assert_eq!((cash, credit), (0, 0));
        let acquired = w.private_credit().bankruptcies().filter(|case|
            case.acquirer.is_some() && case.resolved_day.is_some_and(|when| when <= day)).count();
        let contracts: usize = w.enterprises.lines.values().map(|l| l.state.contracts().count()).sum();
        let lessons: usize = w.technology_v2.train_lessons.values()
            .flat_map(|routes| routes.values()).map(Vec::len).sum();
        // Snapshot physical carriage separately from the commercial return flag.
        let phase = |id: u64| -> usize {
            if w.transport.return_arrival_minute(id).is_some() { 1 }
            else if w.transport.moving(id) { 0 }
            else if w.transport.held(id).is_some() { 2 }
            else { 3 }
        };
        let mut ordinary = [0_usize; 4];
        let mut named = [0_usize; 4];
        let mut flagged = 0_usize;
        for c in w.macro_economy.shipment_rows().filter_map(|s| s.carriage.as_ref()) {
            ordinary[phase(c.reservation)] += 1;
            if c.returning { flagged += 1; }
        }
        let returned = w.macro_economy.last_arrivals().iter()
            .filter(|s| s.carriage.as_ref().is_some_and(|c| c.returning)).count();
        for lot in w.allocation_lots() {
            if let FreightState::InTransit { reservation_id, .. } = &lot.state {
                named[phase(*reservation_id)] += 1;
            }
        }
        eprintln!("joint V164 {stage} acquired={acquired} retrofit_contracts={contracts} rail_lessons={lessons} moving/returning/held/other ordinary={ordinary:?} named={named:?} ordinary_return_flag={flagged} returned_last_arrivals={returned}");
        let mut marked = 0_usize;
        let mut machinery = BTreeMap::new();
        let mut totals = [0_i64; 8];
        for lot in w.allocation_lots().filter(|l| l.good == "machinery") {
            let Some(order) = lot.equipment_order() else { continue };
            let (from, to, installed, minute, qty, duty) = lot.test_equipment_terms(&w.ledger)?;
            let mut row = [qty, 0, 0, 0, 0, lot.purchase_centimes, lot.freight_centimes, duty];
            let bucket = match &lot.state {
                FreightState::InTransit { .. } => 1,
                FreightState::Delivered { .. } if installed.is_none() => 2,
                FreightState::Delivered { .. } => 3,
                _ => 4,
            };
            if installed.is_some() { assert_eq!(bucket, 3); }
            row[bucket] = lot.quantity_milli;
            for (total, value) in totals.iter_mut().zip(row) { *total += value; }
            let minima: Vec<_> = lot.machine_minima().map(|(firm, n)| (firm.to_owned(), n)).collect();
            if !minima.is_empty() { marked += 1; }
            if !minima.is_empty() && marked <= 2 {
                eprintln!("joint V164 {stage} lot={} from={from} maker_min_milli={minima:?}", lot.id);
            }
            machinery.insert(lot.id, (order.to_owned(), lot.owner().to_owned(), from.to_owned(),
                to.to_owned(), minute, installed, row, minima));
        }
        eprintln!("joint V164 {stage} machinery with_maker_min={marked} signed/transit/stored/installed/other_milli/goods/fare/duty={totals:?}");
        let mut sites = Vec::new();
        for firm in ["firm:branobel", "firm:salin_solvay", "firm:paris_clichy_1890"] {
            let line = &w.enterprises.lines[firm];
            let plant = &line.plant;
            let balance = w.ledger.default_account(firm).ok_or_else(|| invalid("missing site account"))?;
            let batches = w.enterprises.industry_daily_batches.get(firm).copied().unwrap_or(0);
            let staffed = w.enterprises.industry_staffed_positions.get(firm).copied();
            let trades = w.settled_industry_posts(firm, day);
            let hours = trades.map(|[ordinary, skilled, _]| (ordinary + skilled) * plant.shift_hours());
            let payroll = w.paid_commercial_shift_on(plant, day);
            let progress = w.research_progress(&plant.organization());
            let wages: i64 = w.ledger.account_receipts(&balance).filter(|r| !r.incoming && r.kind == "wage"
                && r.minute > (day - 1) * MINUTES_PER_DAY).map(|r| r.amount).sum();
            eprintln!("joint V164 {stage} firm={firm} batches={batches} last_staffed={staffed:?} settled_ordinary/skilled/of_which_engineers={trades:?} settled_post_hours={hours:?} payroll={payroll} wages={wages} research={progress:?}");
            sites.push((line.state.current_id().to_owned(), balance.cash, balance.available, batches, staffed, wages));
        }
        Ok((machinery, sites))
    };
    let (slot, before) = if let Some(path) = std::env::var_os("WWO_JOINT_V164_RESUME_D1") {
        let slot = std::fs::canonicalize(path)?;
        let bad = || invalid("expected an isolated V164 D1 slot");
        let dir = slot.parent().filter(|d| d.parent() == Some(root.as_path())).ok_or_else(bad)?;
        let (pid, stamp) = dir.file_name().and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("wwo-joint-v164-")).and_then(|s| s.split_once('-')).ok_or_else(bad)?;
        if pid.parse::<u32>().is_err() || stamp.parse::<u128>().is_err()
            || slot.file_name().and_then(|s| s.to_str()) != Some("joint-d1.wwob") { return Err(bad()); }
        (slot, None)
    } else {
        let mut w = bootstrap.create("country_fra")?;
        observe(&w, 0, "D0")?;
        w.advance_migrated_domains(MINUTES_PER_DAY, &Default::default())?;
        let before = observe(&w, 1, "D1")?;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?.as_nanos();
        let dir = root.join(format!("wwo-joint-v164-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let slot = dir.join("joint-d1.wwob");
        write_native_slot(&slot, &w)?;
        (slot, Some(before))
    };
    eprintln!("joint V164 native slot={}", slot.display());
    let summary = native_slot_summary(&slot)?;
    assert!(summary.opening == "country_fra" && summary.economic_opening == revision);
    assert_eq!((summary.clock.total_minutes, summary.clock.subminute_millis), (MINUTES_PER_DAY, 0));
    let mut w = read_native_slot(&slot, &bootstrap)?;
    let restored = observe(&w, 1, "D1-restored")?;
    if let Some(before) = before { assert_eq!(before, restored); }
    w.advance_migrated_domains(MINUTES_PER_DAY, &Default::default())?;
    observe(&w, 2, "D2")?;
    Ok(())
}

/// Natural opening days and a subsequent, date-controlled component check.
/// No intervening years of production or trade are inferred from the latter.
#[test]
#[ignore = "requires WWO_DATA_DIR with the installed regional atlas and water geometry"]
fn batch3_joint_v2_branobel_supply() -> io::Result<()> {
    use crate::formal_bootstrap::{bulk_trade::{available_reserve, export_reserve}, WorldBootstrap};
    use crate::formal_save::{read_native_slot, write_native_slot};
    const FIRM: &str = "firm:branobel";
    const TARGET: &str = "oil_refinery.cracking";
    const GOOD: &str = "machinery";
    let data = crate::formal_population::default_data_directory()?;
    let water = data.join("worldcrs84quad-15s-v2-hydrology/water-geometry.qwg");
    use crate::formal_bootstrap::EconomicOpening;
    let (bootstrap, revision, label) = match std::env::var("WWO_B3_INDUSTRY_VERSION").as_deref() {
        Err(std::env::VarError::NotPresent) | Ok("v2") => (WorldBootstrap::load_joint_industry_candidate(&data, &water)?,
            EconomicOpening::ParisClichyEquipment1900V2, "V2"),
        Ok("v3") => (WorldBootstrap::load_joint_industry_v3_candidate(&data, &water)?,
            EconomicOpening::ParisClichyEquipmentNobel1900V3, "V3"),
        Ok("v4") => (WorldBootstrap::load_joint_industry_v4_candidate(&data, &water)?,
            EconomicOpening::ParisClichyEquipmentNobelSalin1900V4, "V4"),
        Ok("v5") => (WorldBootstrap::load_joint_industry_v5_candidate(&data, &water)?,
            EconomicOpening::ParisClichyEquipmentNobelSalinBaku1900V5, "V5"),
        Ok("v6") => (WorldBootstrap::load_joint_industry_v6_candidate(&data, &water)?,
            EconomicOpening::JointIndustryDonbas1900V6, "V6"),
        Ok("v26") => (WorldBootstrap::load_joint_industry_v26_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRegisteredStills1900V26, "V26"),
        Ok("v27") => (WorldBootstrap::load_joint_industry_v27_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRetrofitQueue1900V27, "V27"),
        Ok("v28") => (WorldBootstrap::load_joint_industry_v28_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyDispatch1900V28, "V28"),
        Ok("v29") => (WorldBootstrap::load_joint_industry_v29_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRajLighting1900V29, "V29"),
        Ok("v30") => (WorldBootstrap::load_joint_industry_v30_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineTranches1900V30, "V30"),
        Ok("v31") => (WorldBootstrap::load_joint_industry_v31_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRajDistribution1900V31, "V31"),
        Ok("v35") => (WorldBootstrap::load_joint_industry_v35_candidate(&data, &water)?,
            EconomicOpening::JointIndustryUpkeep1900V35, "V35"),
        Ok("v36") => (WorldBootstrap::load_joint_industry_v36_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBatignolles1900V36, "V36"),
        Ok("v37") => (WorldBootstrap::load_joint_industry_v37_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBakuWorks1900V37, "V37"),
        Ok("v38") => (WorldBootstrap::load_joint_industry_v38_candidate(&data, &water)?,
            EconomicOpening::JointIndustryAdenCoal1900V38, "V38"),
        Ok("v164") => (WorldBootstrap::load_joint_industry_v164_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRetailLamps1900V164, "V164"),
        Ok("v163") => (WorldBootstrap::load_joint_industry_v163_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillArrivals1900V163, "V163"),
        Ok("v162") => (WorldBootstrap::load_joint_industry_v162_candidate(&data, &water)?,
            EconomicOpening::JointIndustryProcessEquipment1900V162, "V162"),
        Ok("v161") => (WorldBootstrap::load_joint_industry_v161_candidate(&data, &water)?,
            EconomicOpening::JointIndustryPowerEquipment1900V161, "V161"),
        Ok("v160") => (WorldBootstrap::load_joint_industry_v160_candidate(&data, &water)?,
            EconomicOpening::JointIndustryCampinaPipe1900V160, "V160"),
        Ok("v159") => (WorldBootstrap::load_joint_industry_v159_candidate(&data, &water)?,
            EconomicOpening::JointIndustryInstalledFuel1900V159, "V159"),
        Ok("v158") => (WorldBootstrap::load_joint_industry_v158_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRomanianLighting1900V158, "V158"),
        Ok("v157") => (WorldBootstrap::load_joint_industry_v157_candidate(&data, &water)?,
            EconomicOpening::JointIndustryCampina1900V157, "V157"),
        Ok("v156") => (WorldBootstrap::load_joint_industry_v156_candidate(&data, &water)?,
            EconomicOpening::JointIndustryHallesWatch1900V156, "V156"),
        Ok("v155") => (WorldBootstrap::load_joint_industry_v155_candidate(&data, &water)?,
            EconomicOpening::JointIndustryTrancheCoal1900V155, "V155"),
        Ok("v154") => (WorldBootstrap::load_joint_industry_v154_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyRestock1900V154, "V154"),
        Ok("v153") => (WorldBootstrap::load_joint_industry_v153_candidate(&data, &water)?,
            EconomicOpening::JointIndustryShopWear1900V153, "V153"),
        Ok("v152") => (WorldBootstrap::load_joint_industry_v152_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMetalLots1900V152, "V152"),
        Ok("v151") => (WorldBootstrap::load_joint_industry_v151_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillCredit1900V151, "V151"),
        Ok("v150") => (WorldBootstrap::load_joint_industry_v150_candidate(&data, &water)?,
            EconomicOpening::JointIndustryGroznyPipe1900V150, "V150"),
        Ok("v149") => (WorldBootstrap::load_joint_industry_v149_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRailUpkeep1900V149, "V149"),
        Ok("v148") => (WorldBootstrap::load_joint_industry_v148_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampTransit1900V148, "V148"),
        Ok("v147") => (WorldBootstrap::load_joint_industry_v147_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRussianDelivery1900V147, "V147"),
        Ok("v146") => (WorldBootstrap::load_joint_industry_v146_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberTransit1900V146, "V146"),
        Ok("v145") => (WorldBootstrap::load_joint_industry_v145_candidate(&data, &water)?,
            EconomicOpening::JointIndustryGrozny1900V145, "V145"),
        Ok("v144") => (WorldBootstrap::load_joint_industry_v144_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyCoalCover1900V144, "V144"),
        Ok("v143") => (WorldBootstrap::load_joint_industry_v143_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineCarry1900V143, "V143"),
        Ok("v142") => (WorldBootstrap::load_joint_industry_v142_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitBunkers1900V142, "V142"),
        Ok("v141") => (WorldBootstrap::load_joint_industry_v141_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyBasket1900V141, "V141"),
        Ok("v140") => (WorldBootstrap::load_joint_industry_v140_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillRefill1900V140, "V140"),
        Ok("v139") => (WorldBootstrap::load_joint_industry_v139_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySusuProbe1900V139, "V139"),
        Ok("v138") => (WorldBootstrap::load_joint_industry_v138_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberWindows1900V138, "V138"),
        Ok("v137") => (WorldBootstrap::load_joint_industry_v137_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampWallet1900V137, "V137"),
        Ok("v136") => (WorldBootstrap::load_joint_industry_v136_candidate(&data, &water)?,
            EconomicOpening::JointIndustryNanterreWatch1900V136, "V136"),
        Ok("v135") => (WorldBootstrap::load_joint_industry_v135_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySusuCoal1900V135, "V135"),
        Ok("v134") => (WorldBootstrap::load_joint_industry_v134_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillCash1900V134, "V134"),
        Ok("v133") => (WorldBootstrap::load_joint_industry_v133_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKumazawa1900V133, "V133"),
        Ok("v132") => (WorldBootstrap::load_joint_industry_v132_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKashiwazaki1900V132, "V132"),
        Ok("v131") => (WorldBootstrap::load_joint_industry_v131_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineSales1900V131, "V131"),
        Ok("v130") => (WorldBootstrap::load_joint_industry_v130_candidate(&data, &water)?,
            EconomicOpening::JointIndustryOreRail1900V130, "V130"),
        Ok("v129") => (WorldBootstrap::load_joint_industry_v129_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampPorts1900V129, "V129"),
        Ok("v128") => (WorldBootstrap::load_joint_industry_v128_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineInquiry1900V128, "V128"),
        Ok("v127") => (WorldBootstrap::load_joint_industry_v127_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampImports1900V127, "V127"),
        Ok("v126") => (WorldBootstrap::load_joint_industry_v126_candidate(&data, &water)?,
            EconomicOpening::JointIndustryYuzovkaHeat1900V126, "V126"),
        Ok("v125") => (WorldBootstrap::load_joint_industry_v125_candidate(&data, &water)?,
            EconomicOpening::JointIndustryGermanLighting1900V125, "V125"),
        Ok("v124") => (WorldBootstrap::load_joint_industry_v124_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyRefit1900V124, "V124"),
        Ok("v123") => (WorldBootstrap::load_joint_industry_v123_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineOrigin1900V123, "V123"),
        Ok("v122") => (WorldBootstrap::load_joint_industry_v122_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampRoom1900V122, "V122"),
        Ok("v121") => (WorldBootstrap::load_joint_industry_v121_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySteelLot1900V121, "V121"),
        Ok("v120") => (WorldBootstrap::load_joint_industry_v120_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBakuHiring1900V120, "V120"),
        Ok("v119") => (WorldBootstrap::load_joint_industry_v119_candidate(&data, &water)?,
            EconomicOpening::JointIndustryYuzovkaCoke1900V119, "V119"),
        Ok("v118") => (WorldBootstrap::load_joint_industry_v118_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberBalance1900V118, "V118"),
        Ok("v117") => (WorldBootstrap::load_joint_industry_v117_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBayonneCrew1900V117, "V117"),
        Ok("v116") => (WorldBootstrap::load_joint_industry_v116_candidate(&data, &water)?,
            EconomicOpening::JointIndustryColdDraw1900V116, "V116"),
        Ok("v115") => (WorldBootstrap::load_joint_industry_v115_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBakuTurnover1900V115, "V115"),
        Ok("v114") => (WorldBootstrap::load_joint_industry_v114_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberCharge1900V114, "V114"),
        Ok("v113") => (WorldBootstrap::load_joint_industry_v113_candidate(&data, &water)?,
            EconomicOpening::JointIndustryYuzovkaCoal1900V113, "V113"),
        Ok("v112") => (WorldBootstrap::load_joint_industry_v112_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillStores1900V112, "V112"),
        Ok("v111") => (WorldBootstrap::load_joint_industry_v111_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillInputs1900V111, "V111"),
        Ok("v110") => (WorldBootstrap::load_joint_industry_v110_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyReserve1900V110, "V110"),
        Ok("v109") => (WorldBootstrap::load_joint_industry_v109_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineSupply1900V109, "V109"),
        Ok("v108") => (WorldBootstrap::load_joint_industry_v108_candidate(&data, &water)?,
            EconomicOpening::JointIndustryOilInquiry1900V108, "V108"),
        Ok("v107") => (WorldBootstrap::load_joint_industry_v107_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampWatches1900V107, "V107"),
        Ok("v106") => (WorldBootstrap::load_joint_industry_v106_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRepairParts1900V106, "V106"),
        Ok("v105") => (WorldBootstrap::load_joint_industry_v105_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillOutlets1900V105, "V105"),
        Ok("v104") => (WorldBootstrap::load_joint_industry_v104_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitBalance1900V104, "V104"),
        Ok("v103") => (WorldBootstrap::load_joint_industry_v103_candidate(&data, &water)?,
            EconomicOpening::JointIndustryAmericanOilTrade1900V103, "V103"),
        Ok("v102") => (WorldBootstrap::load_joint_industry_v102_candidate(&data, &water)?,
            EconomicOpening::JointIndustryHallesGrant1900V102, "V102"),
        Ok("v101") => (WorldBootstrap::load_joint_industry_v101_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberLanding1900V101, "V101"),
        Ok("v100") => (WorldBootstrap::load_joint_industry_v100_candidate(&data, &water)?,
            EconomicOpening::JointIndustryAmericanLighting1900V100, "V100"),
        Ok("v99") => (WorldBootstrap::load_joint_industry_v99_candidate(&data, &water)?,
            EconomicOpening::JointIndustryHallesLoad1900V99, "V99"),
        Ok("v98") => (WorldBootstrap::load_joint_industry_v98_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitLanding1900V98, "V98"),
        Ok("v97") => (WorldBootstrap::load_joint_industry_v97_candidate(&data, &water)?,
            EconomicOpening::JointIndustryEasternStills1900V97, "V97"),
        Ok("v96") => (WorldBootstrap::load_joint_industry_v96_candidate(&data, &water)?,
            EconomicOpening::JointIndustryNewarkTools1900V96, "V96"),
        Ok("v95") => (WorldBootstrap::load_joint_industry_v95_candidate(&data, &water)?,
            EconomicOpening::JointIndustryHalles1900V95, "V95"),
        Ok("v94") => (WorldBootstrap::load_joint_industry_v94_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBayonne1900V94, "V94"),
        Ok("v93") => (WorldBootstrap::load_joint_industry_v93_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyReview1900V93, "V93"),
        Ok("v92") => (WorldBootstrap::load_joint_industry_v92_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitFollowup1900V92, "V92"),
        Ok("v91") => (WorldBootstrap::load_joint_industry_v91_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySusuTank1900V91, "V91"),
        Ok("v90") => (WorldBootstrap::load_joint_industry_v90_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyPair1900V90, "V90"),
        Ok("v89") => (WorldBootstrap::load_joint_industry_v89_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampOrders1900V89, "V89"),
        Ok("v88") => (WorldBootstrap::load_joint_industry_v88_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBlackTownCrew1900V88, "V88"),
        Ok("v87") => (WorldBootstrap::load_joint_industry_v87_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyAbsence1900V87, "V87"),
        Ok("v86") => (WorldBootstrap::load_joint_industry_v86_candidate(&data, &water)?,
            EconomicOpening::JointIndustryDigboiOrder1900V86, "V86"),
        Ok("v85") => (WorldBootstrap::load_joint_industry_v85_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyRelief1900V85, "V85"),
        Ok("v84") => (WorldBootstrap::load_joint_industry_v84_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberCarts1900V84, "V84"),
        Ok("v83") => (WorldBootstrap::load_joint_industry_v83_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBalakhanyOrder1900V83, "V83"),
        Ok("v82") => (WorldBootstrap::load_joint_industry_v82_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyStatement1900V82, "V82"),
        Ok("v81") => (WorldBootstrap::load_joint_industry_v81_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRailParts1900V81, "V81"),
        Ok("v80") => (WorldBootstrap::load_joint_industry_v80_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRussianLighting1900V80, "V80"),
        Ok("v79") => (WorldBootstrap::load_joint_industry_v79_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitWindows1900V79, "V79"),
        Ok("v78") => (WorldBootstrap::load_joint_industry_v78_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySalinRail1900V78, "V78"),
        Ok("v77") => (WorldBootstrap::load_joint_industry_v77_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBalakhanyWatches1900V77, "V77"),
        Ok("v76") => (WorldBootstrap::load_joint_industry_v76_candidate(&data, &water)?,
            EconomicOpening::JointIndustryChemicalLots1900V76, "V76"),
        Ok("v75") => (WorldBootstrap::load_joint_industry_v75_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberLots1900V75, "V75"),
        Ok("v74") => (WorldBootstrap::load_joint_industry_v74_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBakuJoint1900V74, "V74"),
        Ok("v73") => (WorldBootstrap::load_joint_industry_v73_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLampPriority1900V73, "V73"),
        Ok("v72") => (WorldBootstrap::load_joint_industry_v72_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichySpill1900V72, "V72"),
        Ok("v71") => (WorldBootstrap::load_joint_industry_v71_candidate(&data, &water)?,
            EconomicOpening::JointIndustryOilRoute1900V71, "V71"),
        Ok("v70") => (WorldBootstrap::load_joint_industry_v70_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyMinutes1900V70, "V70"),
        Ok("v69") => (WorldBootstrap::load_joint_industry_v69_candidate(&data, &water)?,
            EconomicOpening::JointIndustryAmazon1900V69, "V69"),
        Ok("v68") => (WorldBootstrap::load_joint_industry_v68_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyAccess1900V68, "V68"),
        Ok("v67") => (WorldBootstrap::load_joint_industry_v67_candidate(&data, &water)?,
            EconomicOpening::JointIndustryNamdang1900V67, "V67"),
        Ok("v66") => (WorldBootstrap::load_joint_industry_v66_candidate(&data, &water)?,
            EconomicOpening::JointIndustryTimelyKit1900V66, "V66"),
        Ok("v65") => (WorldBootstrap::load_joint_industry_v65_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitCoal1900V65, "V65"),
        Ok("v64") => (WorldBootstrap::load_joint_industry_v64_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyEntry1900V64, "V64"),
        Ok("v63") => (WorldBootstrap::load_joint_industry_v63_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMakumSurvey1900V63, "V63"),
        Ok("v62") => (WorldBootstrap::load_joint_industry_v62_candidate(&data, &water)?,
            EconomicOpening::JointIndustryKitRoute1900V62, "V62"),
        Ok("v61") => (WorldBootstrap::load_joint_industry_v61_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberReserve1900V61, "V61"),
        Ok("v60") => (WorldBootstrap::load_joint_industry_v60_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyCrew1900V60, "V60"),
        Ok("v59") => (WorldBootstrap::load_joint_industry_v59_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBakuSales1900V59, "V59"),
        Ok("v58") => (WorldBootstrap::load_joint_industry_v58_candidate(&data, &water)?,
            EconomicOpening::JointIndustryQuayRail1900V58, "V58"),
        Ok("v57") => (WorldBootstrap::load_joint_industry_v57_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRajLampUse1900V57, "V57"),
        Ok("v56") => (WorldBootstrap::load_joint_industry_v56_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySusuDelivery1900V56, "V56"),
        Ok("v55") => (WorldBootstrap::load_joint_industry_v55_candidate(&data, &water)?,
            EconomicOpening::JointIndustryOreOrigin1900V55, "V55"),
        Ok("v54") => (WorldBootstrap::load_joint_industry_v54_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBlackTown1900V54, "V54"),
        Ok("v53") => (WorldBootstrap::load_joint_industry_v53_candidate(&data, &water)?,
            EconomicOpening::JointIndustryNanterre1900V53, "V53"),
        Ok("v52") => (WorldBootstrap::load_joint_industry_v52_candidate(&data, &water)?,
            EconomicOpening::JointIndustryCokeLoad1900V52, "V52"),
        Ok("v51") => (WorldBootstrap::load_joint_industry_v51_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyTail1900V51, "V51"),
        Ok("v50") => (WorldBootstrap::load_joint_industry_v50_candidate(&data, &water)?,
            EconomicOpening::JointIndustryFieldSupply1900V50, "V50"),
        Ok("v49") => (WorldBootstrap::load_joint_industry_v49_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRubberHaul1900V49, "V49"),
        Ok("v48") => (WorldBootstrap::load_joint_industry_v48_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLocalTranches1900V48, "V48"),
        Ok("v47") => (WorldBootstrap::load_joint_industry_v47_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRajOilTrade1900V47, "V47"),
        Ok("v46") => (WorldBootstrap::load_joint_industry_v46_candidate(&data, &water)?,
            EconomicOpening::JointIndustryShiftFuel1900V46, "V46"),
        Ok("v45") => (WorldBootstrap::load_joint_industry_v45_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichySettlement1900V45, "V45"),
        Ok("v44") => (WorldBootstrap::load_joint_industry_v44_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBalakhany1900V44, "V44"),
        Ok("v43") => (WorldBootstrap::load_joint_industry_v43_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillCost1900V43, "V43"),
        Ok("v42") => (WorldBootstrap::load_joint_industry_v42_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRajLampBudget1900V42, "V42"),
        Ok("v41") => (WorldBootstrap::load_joint_industry_v41_candidate(&data, &water)?,
            EconomicOpening::JointIndustryMachineCooperation1900V41, "V41"),
        Ok("v40") => (WorldBootstrap::load_joint_industry_v40_candidate(&data, &water)?,
            EconomicOpening::JointIndustryAssamRail1900V40, "V40"),
        Ok("v39") => (WorldBootstrap::load_joint_industry_v39_candidate(&data, &water)?,
            EconomicOpening::JointIndustryShiftOrders1900V39, "V39"),
        Ok("v34") => (WorldBootstrap::load_joint_industry_v34_candidate(&data, &water)?,
            EconomicOpening::JointIndustryAssam1900V34, "V34"),
        Ok("v33") => (WorldBootstrap::load_joint_industry_v33_candidate(&data, &water)?,
            EconomicOpening::JointIndustryYuzovkaHearth1900V33, "V33"),
        Ok("v32") => (WorldBootstrap::load_joint_industry_v32_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyLighting1900V32, "V32"),
        Ok("v25") => (WorldBootstrap::load_joint_industry_v25_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBakuRailFuel1900V25, "V25"),
        Ok("v24") => (WorldBootstrap::load_joint_industry_v24_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBranobel1900V24, "V24"),
        Ok("v23") => (WorldBootstrap::load_joint_industry_v23_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySteel1900V23, "V23"),
        Ok("v22") => (WorldBootstrap::load_joint_industry_v22_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyArcs1900V22, "V22"),
        Ok("v21") => (WorldBootstrap::load_joint_industry_v21_candidate(&data, &water)?,
            EconomicOpening::JointIndustryIndiesLighting1900V21, "V21"),
        Ok("v20") => (WorldBootstrap::load_joint_industry_v20_candidate(&data, &water)?,
            EconomicOpening::JointIndustryInstallments1900V20, "V20"),
        Ok("v19") => (WorldBootstrap::load_joint_industry_v19_candidate(&data, &water)?,
            EconomicOpening::JointIndustryStillFuel1900V19, "V19"),
        Ok("v18") => (WorldBootstrap::load_joint_industry_v18_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySusu1900V18, "V18"),
        Ok("v17") => (WorldBootstrap::load_joint_industry_v17_candidate(&data, &water)?,
            EconomicOpening::JointIndustryService1900V17, "V17"),
        Ok("v16") => (WorldBootstrap::load_joint_industry_v16_candidate(&data, &water)?,
            EconomicOpening::JointIndustryLighting1900V16, "V16"),
        Ok("v15") => (WorldBootstrap::load_joint_industry_v15_candidate(&data, &water)?,
            EconomicOpening::JointIndustryWorks1900V15, "V15"),
        Ok("v14") => (WorldBootstrap::load_joint_industry_v14_candidate(&data, &water)?,
            EconomicOpening::JointIndustrySupply1900V14, "V14"),
        Ok("v13") => (WorldBootstrap::load_joint_industry_v13_candidate(&data, &water)?,
            EconomicOpening::JointIndustryFeeders1900V13, "V13"),
        Ok("v12") => (WorldBootstrap::load_joint_industry_v12_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRangoon1900V12, "V12"),
        Ok("v11") => (WorldBootstrap::load_joint_industry_v11_candidate(&data, &water)?,
            EconomicOpening::JointIndustryClichyMeter1900V11, "V11"),
        Ok("v10") => (WorldBootstrap::load_joint_industry_v10_candidate(&data, &water)?,
            EconomicOpening::JointIndustryDonbasRail1900V10, "V10"),
        Ok("v9") => (WorldBootstrap::load_joint_industry_v9_candidate(&data, &water)?,
            EconomicOpening::JointIndustryChemnitz1900V9, "V9"),
        Ok("v8") => (WorldBootstrap::load_joint_industry_v8_candidate(&data, &water)?,
            EconomicOpening::JointIndustryRailwayWorks1900V8, "V8"),
        Ok("v7") => (WorldBootstrap::load_joint_industry_v7_candidate(&data, &water)?,
            EconomicOpening::JointIndustryBlackSea1900V7, "V7"),
        _ => return Err(invalid("expected WWO_B3_INDUSTRY_VERSION=v2 through v164")),
    };
    let isolated = std::env::var_os("WWO_ISOLATED_LOCAL_ROOT").filter(|root| !root.is_empty());
    let resume = std::env::var_os("WWO_B3_SUPPLY_RESUME");
    let mut w = if let Some(path) = &resume {
        let bad = || invalid(format!("expected an isolated joint {label} supply checkpoint"));
        let root = std::fs::canonicalize(isolated.as_ref().ok_or_else(bad)?)?;
        let slot = std::fs::canonicalize(path)?;
        let dir = slot.parent().filter(|d| d.parent() == Some(root.as_path())).ok_or_else(bad)?;
        let (pid, stamp) = dir.file_name().and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("wwo-b3-joint-"))
            .and_then(|s| s.split_once('-')).ok_or_else(bad)?;
        if pid.parse::<u32>().is_err() || stamp.parse::<u128>().is_err() { return Err(bad()); }
        // Previous versions allowed D1–D7 filenames. Loading one does not run another natural day.
        let day = (1_i64..=7).find(|n| slot.file_name().and_then(|s| s.to_str())
            == Some(format!("joint-d{n}.wwob").as_str())).ok_or_else(bad)?;
        let summary = crate::formal_save::native_slot_summary(&slot)?;
        if summary.opening != "country_fra"
            || summary.economic_opening != revision
            || summary.clock.total_minutes != day * MINUTES_PER_DAY || summary.clock.subminute_millis != 0 {
            return Err(bad());
        }
        eprintln!("B3 joint {label} reading D{day} checkpoint from {}", slot.display());
        read_native_slot(&slot, &bootstrap)?
    } else {
        bootstrap.create("country_fra")?
    };
    let base = w.enterprises.lines[FIRM].plant.clone();
    let org = base.organization();
    let center = w.credit_center(&base)?;
    let mut observed = vec![FIRM, "firm:standard_oil_nj", "firm:paris_clichy_1890"];
    if revision.industry_assam() {
        observed.push("firm:assam_margherita");
    }
    if revision.industry_works() {
        observed.extend(["firm:langkat_telaga_said", "firm:langkat_brandan", "firm:basf"]);
    }
    if revision.rangoon_opening() {
        observed.extend(["firm:burma_yenangyaung", "firm:burma_rangoon"]);
    }
    if revision.chemnitz_opening() { observed.push("firm:hartmann_chemnitz"); }
    if revision.industry_baku_works() { observed.push("firm:baku_eisenschmidt"); }
    if revision.industry_newark_tools() { observed.push("firm:gould_eberhardt"); }
    if revision.industry_kashiwazaki() { observed.push("firm:nippon_oil_kashiwazaki"); }
    if revision.industry_grozny() { observed.push("firm:akhverdov_grozny"); }
    if revision.industry_campina() { observed.push("firm:steaua_campina"); }
    if revision.railway_works_opening() {
        observed.extend(["firm:kharkov_locomotive", "firm:baldwin_locomotive"]);
    }
    if revision.donbas_opening() {
        observed.extend(["firm:new_russia_yuzovka", "firm:bosse_gennefeld"]);
    }
    if revision.salin_opening() {
        observed.push("firm:salin_solvay");
    }
    if revision.joint_industry_rules() {
        let plant = &w.enterprises.lines["firm:ludvig_nobel"].plant;
        let supplier = w.credit_center(plant)?;
        eprintln!("B3 joint {label} Nobel center={supplier} Branobel center={center}");
        observed.push("firm:ludvig_nobel");
    }
    let lines = base.daily_capacity as u32;
    let options = catalog().site_options(&base.recipe, lines, base.batch_scale());
    let target = options.method(TARGET)?;
    let need = i64::from(target.equipment_milli[GOOD]);
    let fee = i64::from(target.retrofit_centimes);
    let budget = |w: &InitialWorld| w.ledger.default_account(FIRM).unwrap().available
        - w.ledger.dividend_guard(&base.account(), FIRM) - fee;
    let known = |w: &InitialWorld, id: &str| {
        w.site_pm_known_on(&org, &base.polity, &base.recipe, id, w.clock.current_day())
    };
    assert_eq!(need, 5000);
    assert!(!known(&w, "refinery_cracking"));
    let days = std::env::var("WWO_B3_SUPPLY_DAYS").ok()
        .and_then(|s| s.parse::<i64>().ok()).unwrap_or(3).clamp(1, 3);
    let reconcile = |w: &InitialWorld| -> io::Result<()> {
        let cash = w.ledger.cash_difference_centimes();
        let credit = w.market_debug_snapshot(None)?.credit_reconciliation_difference;
        eprintln!("B3 day={} cash_delta={cash} credit_delta={credit}", w.clock.current_day());
        assert_eq!((cash, credit), (0, 0));
        Ok(())
    };
    use crate::formal_bootstrap::freight::FreightState;
    let ownership = |w: &InitialWorld, stage: &str, seen: &mut BTreeSet<u64>| -> io::Result<()> {
        let day = w.clock.current_day();
        let mut rows = BTreeMap::new();
        let mut flows = [0_f64; 6];
        if let Some(batch) = w.enterprises.branobel_batch {
            eprintln!("B3 D{day} {stage} firm={FIRM} original_still={}", serde_json::to_string(&batch)?);
        }
        if let Some(cost) = &w.enterprises.still_cost {
            eprintln!("B3 D{day} {stage} firm={FIRM} still_cost={}", serde_json::to_string(cost)?);
        }
        if revision.industry_balakhany() {
            let pipe = &w.macro_economy.local[crate::formal_macro::balakhany::CENTER].balakhany;
            eprintln!("B3 D{day} {stage} firm={FIRM} balakhany={}",serde_json::to_string(pipe)?);
        }
        if revision.industry_baku_rail_fuel() {
            let (lot, retained, departures) = w.transport.baku_supply();
            eprintln!("B3 D{day} {stage} firm={FIRM} rail_fuel_kg={:?} retained_centimes={retained} departures={departures:?} lot={}",
                lot.and_then(|l| l.remaining()), serde_json::to_string(&lot)?);
        }
        for firm in [FIRM, "firm:langkat_brandan"] {
            if !w.still_fuel_applies(firm) { continue; }
            if let Some(s) = w.still_fuel_shift(firm) {
                eprintln!("B3 D{day} {stage} firm={firm} still_fuel_day={} source_day={:?} crude_kg={} residue_limit_kg={} residue_used_kg={} coal_used_kg={} coal_prepaid_kg={} coal_spot_kg={} retained_kg={}",
                    s.day, s.source_day, s.crude_kg, s.residue_limit_kg, s.residue_used_kg,
                    s.coal_used_kg, s.coal_prepaid_kg, s.coal_spot_kg, s.retained_kg);
            } else {
                eprintln!("B3 D{day} {stage} firm={firm} still_fuel=unknown");
            }
        }
        if revision.industry_registered_stills() {
            for unit in [None, Some("qing_empire"), Some("cshapes_gw_850")] {
                eprintln!("B3 D{day} {stage} {} refinery_output={}", unit.unwrap_or("world"),
                    serde_json::to_string(&w.refinery_output_in(unit))?);
            }
        }
        for (center, node) in &w.macro_economy.local {
            if let Some(output) = node.refinery_output.as_deref().filter(|r| r.settled && r.day == day
                && (r.produced_tonnes != 0. || r.unclassified_tonnes != 0.
                    || r.arrivals_through_boundary_tonnes != 0. || r.shanghai_counter_kg != 0
                    || center == "market:center:place:shanghai" || center == crate::formal_macro::susu::CENTER)) {
                eprintln!("B3 D{day} {stage} market={center} refinery_output={}", serde_json::to_string(output)?);
            }
            if let Some(port) = node.susu.as_deref() {
                if revision.industry_indies_lighting() && port == &Default::default() {
                    eprintln!("B3 D{day} {stage} susu=idle");
                } else {
                    eprintln!("B3 D{day} {stage} susu={}", serde_json::to_string(port)?);
                }
                if revision.industry_registered_stills() {
                    eprintln!("B3 D{day} {stage} susu_inquiry={}", serde_json::to_string(&w.susu_inquiry_record())?);
                }
            }
            let g = &node.goods[GOOD];
            let lost = node.warehouse.as_ref().and_then(|wh| wh.last_day.lost_units.get(GOOD)).copied().unwrap_or(0.);
            for (v, q) in flows.iter_mut().zip([node.public_flows(GOOD).1, g.consumed,
                node.settled_factory_material_milli(GOOD) as f64 / 1000.,
                node.funded_household_orders(GOOD)[0], lost, node.short_legs.off_shelf(GOOD)]) { *v += q; }
        }
        eprintln!("B3 D{day} machinery local hub_output/consumed/factory_material/household_bought/warehouse_loss/short_leg_stock={flows:?}");
        let mut total = [0_i64; 8];
        let mut latest_plan = None::<i64>;
        let mut unplanned_milli = 0_i64;
        let mut mixed = BTreeMap::new();
        for lot in w.allocation_lots().filter(|l| l.good == GOOD) {
            let Some(contract) = lot.equipment_order() else { continue };
            let (source, dest, installed, minute, qty, duty) = lot.test_equipment_terms(&w.ledger)?;
            let mut row = [qty, 0, 0, 0, 0, lot.purchase_centimes, lot.freight_centimes, duty];
            let bucket = match &lot.state {
                FreightState::InTransit { .. } => {
                    if let Some(at) = w.kit_arrival_plan(lot) {
                        latest_plan = Some(latest_plan.map_or(at, |old| old.max(at)));
                    } else {
                        unplanned_milli += lot.quantity_milli;
                    }
                    1
                }
                FreightState::Delivered { .. } if installed.is_none() => 2,
                FreightState::Delivered { .. } => 3,
                _ => 4,
            };
            row[bucket] = lot.quantity_milli;
            if installed.is_some() { assert_eq!(bucket, 3); }
            let mask = mixed.entry(contract).or_insert(0_u8);
            *mask |= if source == dest { 1 } else { 2 };
            for (v, q) in total.iter_mut().zip(row) { *v += q; }
            if !seen.insert(lot.id) { continue; }
            for (firm, minimum) in lot.machine_minima() {
                eprintln!("B3 D{day} {stage} lot={} minute={minute} contract={contract} source={source} maker={firm} surviving_min_milli={minimum}", lot.id);
            }
            let group = rows.entry((minute, contract, lot.owner(), source, dest)).or_insert([0_i64; 8]);
            for (v, q) in group.iter_mut().zip(row) { *v += q; }
        }
        let both: Vec<_> = mixed.iter().filter_map(|(key, mask)| (*mask == 3).then_some(key)).collect();
        eprintln!("B3 D{day} {stage} enterprise_machinery all signed/transit/delivered_uninstalled/installed/other_milli/goods/net_fare/duty={total:?} mixed={both:?} latest_planned_minute={latest_plan:?} transit_unplanned_milli={unplanned_milli}");
        for ((minute, contract, owner, source, dest), row) in rows {
            eprintln!("B3 D{day} {stage} minute={minute} contract={contract} owner={owner} {source}->{dest} row={row:?}");
        }
        Ok(())
    };
    if resume.is_none() {
        let mut seen = BTreeSet::new();
        for day in 0..=days {
            if day > 0 {
                w.advance_migrated_domains(MINUTES_PER_DAY, &Default::default())?;
            }
            assert_eq!(w.clock.current_day(), day);
            reconcile(&w)?;
            ownership(&w, "new", &mut seen)?;
            let kit = w.quote_kit(&base, &center, target, lines, FIRM, budget(&w))?;
            let economy = &w.macro_economy;
            let (_, cover, _) = economy.freight_terms(GOOD).unwrap();
            let mut exportable = 0_i64;
            let mut retained = 0.;
            let mut shelf = 0.;
            for (source, node) in &economy.local {
                if revision.industry_susu() {
                    let rubber = node.goods["natural_rubber"];
                    let (waiting, transit) = node.short_legs.rubber_lots();
                    let request = node.export_bids.get("natural_rubber").copied().unwrap_or_default();
                    let extra = node.rubber_collection_bid.map_or(0., |(_, q)| q);
                    if rubber.produced > 0. || waiting > 0. || transit > 0. || request > 0. || extra > 0. {
                        eprintln!("B3 D{day} market={source} natural_rubber_t harvested={} waiting={waiting} cart_in_transit_or_unloading={transit} shelf={} export_inquiry={request} collection_inquiry={extra}",
                            rubber.produced, rubber.inventory);
                    }
                }
                let Some(g) = node.goods.get(GOOD) else { continue };
                shelf += g.inventory;
                if source == &center { continue; }
                let spare = if source.starts_with("market:center:") {
                    (g.inventory - export_reserve(node.funded_daily_orders(GOOD), g.produced, cover)).max(0.)
                } else {
                    economy.aggregate_surplus(&node.unit, GOOD)
                };
                retained += g.inventory - spare;
                exportable += (spare * 1000.).floor() as i64;
            }
            eprintln!("B3 D{day} shelf={shelf} buyer_market={center} buyer_market_stock={} retained_or_export_capped={retained} external_milli_before_route={exportable} budget={} quote={:?} delivered_milli={}",
                economy.local[&center].goods[GOOD].inventory, budget(&w), kit.as_ref().map(|k| k.total),
                w.delivered_machinery(FIRM));
            for good in [GOOD, "kerosene", "electricity_service"] {
                let mut totals = [0.; 6];
                for m in economy.markets().values() {
                    let g = &m.commodities[good];
                    for (v, q) in totals.iter_mut().zip([g.produced, g.demanded, g.consumed, g.unmet, g.exports, g.imports]) {
                        *v += q;
                    }
                }
                let transit: f64 = economy.fulfillable_shipments().filter(|s| s.commodity == good).map(|s| s.units).sum();
                eprintln!("B3 D{day} {good} produced/demand/consumed/unmet/exports/imports={totals:?} outstanding_nonheld={transit}");
            }
            if let Some(book) = economy.repair_book(day) {
                let mut repairs = BTreeMap::new();
                for center in book.keys() {
                    for row in w.market_repairs(center).into_iter().flatten() {
                        let buyer = match &row.buyer {
                            crate::formal_macro::RepairBuyer::Factory(_) => "factory",
                            crate::formal_macro::RepairBuyer::Line(_) => "line",
                        };
                        let sum = repairs.entry((buyer, row.good.as_str())).or_insert([0_i128; 4]);
                        sum[0] += i128::from(row.delivered_milli > 0);
                        sum[1] += i128::from(row.delivered_milli);
                        sum[2] += i128::from(row.paid_centimes);
                        sum[3] += i128::from(row.unfilled_milli);
                    }
                }
                eprintln!("B3 D{day} repairs all_markets paid_lots/delivered_milli/paid_centimes/unfilled_milli={repairs:?}");
            } else {
                eprintln!("B3 D{day} repairs unavailable");
            }
            for unit in ["qing_empire", "cshapes_gw_850", "cshapes_gw_750", "russian_empire", "united_states_1900",
                "german_empire", "british_isles_1900", "country_fra", "empire_of_japan", "kingdom_of_romania"] {
                if unit == "kingdom_of_romania" && !revision.industry_romanian_lighting() { continue; }
                let imported = matches!(unit, "british_isles_1900" | "country_fra" | "empire_of_japan" | "kingdom_of_romania");
                if imported && !revision.industry_lamp_imports() { continue; }
                let indies = unit == "cshapes_gw_850";
                let raj = unit == "cshapes_gw_750";
                let russian = unit == "russian_empire";
                let american = unit == "united_states_1900";
                let german = unit == "german_empire";
                if german && !revision.industry_german_lighting() { continue; }
                if american && !revision.industry_american_lighting() { continue; }
                if russian && !revision.industry_russian_lighting() { continue; }
                if raj && !revision.industry_raj_lighting() { continue; }
                if indies && !revision.industry_indies_lighting() { continue; }
                let java = if indies { w.java_lamp_city() } else { None };
                if indies && java.is_none() { eprintln!("B3 D{day} java_lamp_city=unavailable"); }
                let mut total = crate::formal_macro::LightingOilSettlement::default();
                let mut markets = 0;
                let mut available = [0_i128; 5];
                for (id, node) in &economy.local {
                    if node.unit != unit { continue; }
                    let sample = if indies {
                        id == crate::formal_macro::susu::CENTER || Some(id.as_str()) == java
                    } else if raj {
                        matches!(id.as_str(), "market:center:place:rangoon" | "market:center:hub:cshapes_gw_750:yenangyaung")
                            || revision.industry_raj_distribution()
                                && matches!(id.as_str(), "market:center:place:kolkata" | "market:center:place:bombay")
                    } else if russian {
                        matches!(id.as_str(), "market:center:place:baku" | "market:center:place:st_petersburg")
                    } else if american {
                        id == "market:center:place:new_york"
                    } else if german {
                        id == "market:center:place:berlin"
                    } else if imported {
                        matches!(id.as_str(), "market:center:place:london" | "market:center:place:paris" | "market:center:place:tokyo"
                            | "market:center:hub:kingdom_of_romania:bucharest")
                    } else { id == "market:center:place:shanghai" };
                    if indies || raj || russian || american || german || imported {
                        let wallets = w.ledger.household_wallets(id, w.clock.snapshot().total_minutes)?;
                        for (sum, wallet) in available.iter_mut().zip(wallets) { *sum += i128::from(wallet.available); }
                        if sample {
                            eprintln!("B3 D{day} market={id} available_centimes={:?} kerosene_quote_centimes_t={} vegetable_quote_centimes_t={} shelf_t={}",
                                wallets.map(|a| a.available), node.goods["kerosene"].unit_price(),
                                node.goods["vegetable_oil"].unit_price(), node.goods["kerosene"].inventory);
                        }
                    }
                    let Some(oil) = w.local_lighting_oil_settlement(id) else { continue };
                    if sample {
                        eprintln!("B3 D{day} market={id} lighting_oil={}", serde_json::to_string(&oil)?);
                        if let Some(stock) = node.shanghai_oil.as_deref() {
                            eprintln!("B3 D{day} market={id} warehouse_kg_us_batum_langkat={}", serde_json::to_string(stock)?);
                        }
                    }
                    markets += 1;
                    total.day = oil.day;
                    total.observed_minute = oil.observed_minute;
                    total.residents_in_basket += oil.residents_in_basket;
                    total.base_tonnes += oil.base_tonnes;
                    total.effective_order_kg += oil.effective_order_kg;
                    total.funded_unfilled_kg += oil.funded_unfilled_kg;
                    total.unsupported_by_budget_kg += oil.unsupported_by_budget_kg;
                    for c in 0..5 {
                        total.bought_kg_by_class[c] += oil.bought_kg_by_class[c];
                        total.paid_centimes_by_class[c] += oil.paid_centimes_by_class[c];
                    }
                    total.add_household_oil(&oil);
                    total.arrivals_through_boundary_tonnes += oil.arrivals_through_boundary_tonnes;
                    total.pre_shift_stock_tonnes += oil.pre_shift_stock_tonnes;
                    total.produced_tonnes += oil.produced_tonnes;
                    total.stock_at_checkout_close_tonnes += oil.stock_at_checkout_close_tonnes;
                    total.dispatches_after_checkout_tonnes += oil.dispatches_after_checkout_tonnes;
                    total.observed_stock_tonnes += oil.observed_stock_tonnes;
                }
                if indies || raj || russian || american || german || imported { eprintln!("B3 D{day} {unit} available_centimes={available:?}"); }
                if markets > 0 {
                    eprintln!("B3 D{day} {unit} markets={markets} lighting_oil_local_sum_including_internal_trade={}",
                        serde_json::to_string(&total)?);
                }
            }
            for (stage, rows) in [("outstanding", economy.shipments()), ("arrived", economy.last_arrivals())] {
                if revision.industry_indies_lighting() {
                    for s in rows.iter().filter(|s| s.carriage.as_ref().and_then(|c| c.centers.as_ref())
                        .is_some_and(|p| p.iter().any(|key| key == crate::formal_macro::susu::SHORE))) {
                        eprintln!("B3 D{day} {stage} susu_ticket={} good={} units={} value_centimes={} hours={}/{}",
                            s.id, s.commodity, s.units, s.value_centimes, s.dispatch_hour, s.arrival_hour);
                    }
                }
                for shipment in rows.iter().filter(|s| s.commodity == GOOD) {
                    let goods_paid = w.ledger.payment(&format!("goods:{}", shipment.id)).map(|r| r.amount);
                    let fare_paid = shipment.carriage.as_ref().and_then(|c|
                        w.ledger.payment(&format!("carriage:{}", c.reservation)).map(|r| r.amount));
                    let received = (stage == "arrived").then(|| shipment.received_units());
                    let custody = shipment.carriage.as_ref().map(|c| (c.held, c.returning));
                    eprintln!("B3 D{day} market_shipment {stage} {} {}->{} units={} received={received:?} held/returning={custody:?} goods_receipt={goods_paid:?} fare_receipt={fare_paid:?}",
                        shipment.id, shipment.origin, shipment.destination, shipment.units);
                }
            }
            let (_, days_cover, _) = economy.center_terms("kerosene").unwrap();
            if revision.industry_raj_distribution() { w.observe_raj_distribution(day, days_cover); }
            let reserve = |node: &crate::formal_macro::LocalMarket| {
                let produced = node.public_flows("kerosene").1;
                w.raj_lamps(node, "kerosene").map_or_else(||
                    available_reserve("kerosene", node.funded_daily_orders("kerosene"), produced, days_cover),
                    |oil| oil.reserve(days_cover, produced)).max(node.reserve_shelf("kerosene"))
            };
            let mut centers = 0.;
            let mut aggregates = 0.;
            for (id, node) in &economy.local {
                if id.starts_with("market:center:") {
                    centers += (node.goods["kerosene"].inventory - reserve(node)).max(0.);
                } else {
                    aggregates += w.distribution_surplus(&node.unit, "kerosene");
                }
            }
            eprintln!("B3 D{day} kerosene before_route center_surplus={centers} aggregate_surplus_after_cap={aggregates}");
            for &firm in &observed {
                let line = &w.enterprises.lines[firm];
                if line.plant.requires_still_market() && w.credit_center(&line.plant).is_err() {
                    let label = if line.plant.campina_site() { "坎皮纳" } else { "格罗兹尼" };
                    eprintln!("B3 D{day} firm={firm} {label}厂挂牌待接运");
                    continue;
                }
                let market = w.credit_center(&line.plant)?;
                let product = match firm {
                    "firm:paris_clichy_1890" => "electricity_service",
                    "firm:ludvig_nobel" | "firm:bosse_gennefeld" | "firm:hartmann_chemnitz"
                    | "firm:baku_eisenschmidt" | "firm:gould_eberhardt" => {
                        if revision.baku_rail() {
                            let rubber = "natural_rubber";
                            let node = &economy.local[&market];
                            if let Some(inputs) = economy.input_inquiries.get(&market) {
                                for (good, inquiry) in inputs {
                                    if !inquiry.buyers.contains_key(firm) { continue; }
                                    eprintln!("B3 D{day} market={market} input={good} origins=count/shelf_t/tradable_t/largest_site/largest_t {:?} retry_cash={} route={} not_full={} minimum_t_landed_centimes={:?} market_dispatched_t={}",
                                        inquiry.supply.get(), inquiry.cash_checked, inquiry.route_checked,
                                        inquiry.departures, inquiry.minimum, inquiry.dispatched);
                                    if revision.industry_service() {
                                        eprintln!("B3 D{day} market={market} input={good} industrial_bid_t_day_limit={:?} settled_milli={} restart_routes={:?}",
                                            economy.machine_input_bids(&market, good),
                                            node.settled_factory_material_milli(good), inquiry.restart_routes);
                                    }
                                }
                            }
                            let mut booked = 0.;
                            let mut moving = 0.;
                            let mut held = 0.;
                            let mut returning = 0.;
                            for shipment in economy.shipment_rows().filter(|s|
                                s.commodity == rubber && economy.receiving_market(s) == market)
                            {
                                let Some(c) = &shipment.carriage else { continue };
                                if c.returning { returning += shipment.units; }
                                else if c.held { held += shipment.units; }
                                else if w.transport.moving(c.reservation) { moving += shipment.units; }
                                else { booked += shipment.units; }
                            }
                            let arrived = economy.last_arrivals().iter().filter(|s|
                                s.commodity == rubber && economy.receiving_market(s) == market
                                && s.carriage.as_ref().is_some_and(|c| !c.returning))
                                .map(|s| s.units).sum::<f64>();
                            eprintln!("B3 D{day} market={market} rubber_tonnes shelf={} funded_daily={} booked_waiting={booked} moving={moving} held={held} returning={returning} arrived={arrived}",
                                node.goods[rubber].inventory, node.funded_daily_orders(rubber));
                        }
                        GOOD
                    },
                    "firm:basf" => {
                        let lighting = w.local_power_settlement(&market)
                            .and_then(|s| s.circuits.as_ref()).and_then(|c| c.basf_lighting.as_deref());
                        eprintln!("B3 D{day} market={market} basf_lighting={}", serde_json::to_string(&lighting)?);
                        "industrial_chemicals"
                    },
                    "firm:salin_solvay" => "industrial_chemicals",
                    "firm:burma_yenangyaung" | "firm:langkat_telaga_said" => "crude_petroleum",
                    "firm:new_russia_yuzovka" => {
                        if revision.industry_ore_origin() {
                            let (pit, carts, shelf, moving) = economy.kryvyi_haul();
                            let received = economy.kryvyi_receipts(&market, w.clock.snapshot().total_minutes);
                            eprintln!("B3 D{day} ore_735_kg pit={pit} carts={carts} same_day_shelf={shelf} moving={moving} market={market} recent_receipts={received}");
                        }
                        "pig_iron"
                    },
                    "firm:kharkov_locomotive" | "firm:baldwin_locomotive" => "railway_equipment",
                    _ => "kerosene",
                };
                let row = &economy.local[&market].goods[product];
                if line.plant.rangoon_site() || line.plant.assam_site() || line.plant.kashiwazaki_site()
                    || line.plant.requires_still_market() || firm == "firm:langkat_telaga_said" {
                    let node = &economy.local[&market];
                    if let Some(field) = node.assam.as_deref() {
                        eprintln!("B3 D{day} market={market} digboi={} crude_ask={} coal_ask={}",
                            serde_json::to_string(field)?, node.goods["crude_petroleum"].unit_price(),
                            node.goods["coal"].unit_price());
                    }
                    if line.plant.langkat_site() {
                        eprintln!("B3 D{day} market={market} crude_off_shelf_tonnes={}",
                            node.short_legs.off_shelf("crude_petroleum"));
                    }
                    let residents_in_basket = w.local_power_settlement(&market)
                        .and_then(|s| s.circuits.as_ref()).map(|c| c.basket_people);
                    for good in ["coal", "crude_petroleum", "kerosene"] {
                        let (demand, output) = node.public_flows(good);
                        let mut freight = BTreeMap::<_, f64>::new();
                        for (s, arrived) in economy.shipment_rows().map(|s| (s, false))
                            .chain(economy.last_arrivals().iter().map(|s| (s, true)))
                            .filter(|(s, _)| s.commodity == good)
                        {
                            let Some(c) = &s.carriage else { continue };
                            let source = c.stock_markets.as_ref().map(|m| m[0].clone())
                                .or_else(|| c.centers.as_ref().map(|m| format!("market:center:{}", m[0])))
                                .unwrap_or_else(|| economy.markets()[&s.origin].id.clone());
                            let dest = economy.receiving_market(s);
                            if source != market && dest != market { continue; }
                            let state = if arrived && c.returning { "returned" } else if arrived { "arrived" }
                                else if c.returning { "returning" } else if c.held { "held" }
                                else if w.transport.moving(c.reservation) { "moving" } else { "booked" };
                            *freight.entry((source, dest, state)).or_default() += s.units;
                        }
                        eprintln!("B3 D{day} market={market} good={good} shelf={} demand={demand} hub_output={output} factory_purchases_milli={} funded_daily={} export_bids={} freight_by_route_state={freight:?} residents_in_basket={residents_in_basket:?}",
                            node.goods[good].inventory, node.settled_factory_material_milli(good),
                            node.funded_daily_orders(good), node.export_bids.get(good).copied().unwrap_or_default());
                    }
                }
                if product == "electricity_service" {
                    let power = w.local_power_settlement(&market);
                    if revision.industry_clichy_arcs() {
                        let service = w.clichy_avenue_service();
                        let mut carbon = serde_json::to_value(&service)?;
                        if revision.industry_batignolles() {
                            if let (Some(fields), Some(square)) = (carbon.as_object_mut(),
                                economy.local[&market].avenue_carbons.as_deref().and_then(|b| b.square.as_deref())) {
                                fields.insert("batignolles_lot".into(), serde_json::to_value(&square.lot)?);
                            }
                        }
                        // The live power row already carries this shift. If it
                        // is absent, retain the settled quantities from the bill.
                        if service.as_ref().is_some_and(|s| s.dispatch.is_some()) {
                            if let Some(fields) = carbon.as_object_mut() {
                                for key in ["dispatch", "delivered_today_kwh", "lamps_today",
                                    "minutes_today", "arc_today_kwh", "regulator_today_kwh"] {
                                    fields.remove(key);
                                }
                            }
                        }
                        eprintln!("B3 D{day} firm={firm} market={market} power={} clichy_carbon={carbon}",
                            serde_json::to_string(&power)?);
                    } else if let Some(power) = power {
                        eprintln!("B3 D{day} firm={firm} market={market} power={}", serde_json::to_string(power)?);
                    }
                }
                if product == "kerosene" {
                    let node = &economy.local[&market];
                    let [bought, pending] = node.funded_household_orders("kerosene");
                    let bids = node.export_bids.get("kerosene").copied().unwrap_or_default();
                    let batches = economy.plant_commission(&line.plant, &market, "kerosene", line.plant.outputs["kerosene"]);
                    if line.plant.branobel_original {
                        if let Some(q) = w.enterprises.industry_daily_stops.get(firm)
                            .and_then(|s| s.assessment.as_ref()).filter(|q| q.replacement_margin < 0.) {
                            eprintln!("B3 D{day} firm={firm} replacement_deficit_centimes_per_batch={}", -q.replacement_margin);
                        }
                    }
                    eprintln!("B3 D{day} firm={firm} kerosene inventory={} funded_daily={} household_bought={bought} household_funded_unmet={pending} export_bids={bids} available_reserve={} commission_batches={batches}",
                        row.inventory, node.funded_daily_orders("kerosene"), reserve(node));
                }
                if line.plant.historical_operator_site() {
                    eprintln!("B3 D{day} firm={firm} staffed={:?}", w.enterprises.industry_staffed_positions.get(firm));
                }
                let balance = w.ledger.default_account(firm).unwrap();
                let mut paid = BTreeMap::new();
                for r in w.ledger.account_receipts(&balance).filter(|r| !r.incoming && r.minute > (day - 1) * MINUTES_PER_DAY) {
                    *paid.entry(r.kind).or_insert(0_i64) += r.amount;
                }
                eprintln!("B3 D{day} firm={firm} market={market} method={} batches={} stop={:?} cash={} available={} paid={paid:?} local_product={row:?}",
                    line.state.current_id(),
                    w.enterprises.industry_daily_batches.get(firm).copied().unwrap_or(0),
                    w.enterprises.industry_daily_stops.get(firm), balance.cash, balance.available);
            }
            assert!(w.pending_kit(&org).is_none());
            assert_eq!(w.production_method(FIRM).unwrap().operating_id(), Some("oil_refinery"));
            if kit.is_some() { break; }
        }
        let day = w.clock.current_day();
        let cash = w.ledger.default_account(FIRM).unwrap().available;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map_err(io::Error::other)?.as_nanos();
        let root = isolated.as_ref().map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let directory = root.join(format!("wwo-b3-joint-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&directory)?;
        let slot = directory.join(format!("joint-d{day}.wwob"));
        write_native_slot(&slot, &w)?;
        drop(w);
        if isolated.is_some() { eprintln!("B3 joint {label} native slot={}", slot.display()); }
        let restored = read_native_slot(&slot, &bootstrap);
        if isolated.is_none() {
            std::fs::remove_file(&slot)?;
            std::fs::remove_dir(&directory)?;
        }
        w = restored?;
        assert_eq!(w.clock.current_day(), day);
        assert_eq!(w.ledger.default_account(FIRM).unwrap().available, cash);
    } else {
        reconcile(&w)?;
    }
    let day = w.clock.current_day();
    ownership(&w, "restored", &mut BTreeSet::new())?;
    eprintln!("B3 D{day} joint {label} restored. Beginning controlled research and freight dates.");
    w.clock.advance_minutes((13 * 365 + 3 - day) * MINUTES_PER_DAY)?;
    assert_eq!(w.clock.current_date().year, 1913);
    for id in ["petroleum_distillation", "refinery_cracking"] {
        if known(&w, id) { continue; }
        let cost = i64::from(w.technologies()[id].research_days);
        let before = w.ledger.default_account(FIRM).unwrap().available;
        w.start_research(&org, id)?;
        assert_eq!(w.ledger.default_account(FIRM).unwrap().available, before - cost);
        w.clock.advance_minutes((cost - 1) * MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(!known(&w, id));
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(known(&w, id));
        eprintln!("B3 controlled {org} completed={id} cost={cost} balance={}", before - cost);
    }
    assert!(target.unlocked(w.clock, |id| known(&w, id)));
    let inquiry = w.retrofit_procurement(FIRM, TARGET)?;
    eprintln!("B3 controlled cash_quote={} budget={}", match inquiry {
        Some(report) => serde_json::to_string(&report)?,
        None => "ineligible_for_new_order".into(),
    }, budget(&w));
    let review = |w: &mut InitialWorld| -> io::Result<()> {
        let mut suppliers = BTreeMap::new();
        for (id, line) in &w.enterprises.lines {
            if line.state.retrofit().is_some() || w.enterprises.stopped.contains(id)
                || w.enterprises.construction.removed(id) { continue; }
            let market = w.credit_center(&line.plant)
                .unwrap_or_else(|_| w.macro_economy.markets()[&line.plant.polity].id.clone());
            for good in line.plant.outputs.keys() {
                suppliers.entry((market.clone(), good.clone())).or_insert_with(BTreeSet::new).insert(id.clone());
            }
        }
        let mut line = w.enterprises.lines.remove(FIRM).unwrap();
        let result = w.review_method(FIRM, &mut line, &suppliers);
        w.enterprises.lines.insert(FIRM.into(), line);
        result
    };
    let before = w.ledger.default_account(FIRM).unwrap().available;
    let opening: BTreeMap<_, _> = w.macro_economy.local.iter()
        .filter_map(|(id, node)| Some((id.clone(), node.goods.get(GOOD)?.inventory))).collect();
    review(&mut w)?;
    let Some(order) = w.pending_kit(&org) else {
        assert_eq!(w.ledger.default_account(FIRM).unwrap().available, before);
        assert_eq!(w.production_method(FIRM).unwrap().operating_id(), Some("oil_refinery"));
        eprintln!("B3 controlled no signed purchase, no installation. Cash={before}");
        return reconcile(&w);
    };
    assert_eq!(order.target, TARGET);
    if order.staged() {
        assert!(revision.industry_installments() && (1..need).contains(&order.machinery));
    } else { assert_eq!(order.machinery, need); }
    assert!(w.ledger.has_payment_batch(&order.key));
    let invoice = w.retrofit_invoice(&order.key, FIRM, w.clock.current_day()).unwrap();
    let goods = w.retrofit_machinery_invoice(&order.key, FIRM, w.clock.current_day()).unwrap();
    assert!(invoice >= goods && goods > 0);
    w.validate_freight()?;
    w.validate_kits()?;
    let now = w.clock.snapshot().total_minutes;
    let mut arrival = now;
    let mut withdrawn = BTreeMap::new();
    let (mut paid_total, mut local_milli, mut routed_milli) = (0_i64, 0_i64, 0_i64);
    let mut waiting = false;
    for lot in w.allocation_lots().filter(|l| l.equipment_order() == Some(order.key.as_str())) {
        let (source, dest, installed, minute, qty, duty) = lot.test_equipment_terms(&w.ledger)?;
        assert_eq!(lot.owner(), FIRM);
        assert_eq!(dest, center);
        assert_eq!(minute, now);
        assert!(installed.is_none());
        paid_total += lot.purchase_centimes + lot.freight_centimes + duty;
        if lot.good == GOOD { *withdrawn.entry(source.to_owned()).or_insert(0_i64) += qty; }
        if source == dest {
            assert!(source.starts_with("market:center:"));
            assert_eq!(lot.good, GOOD);
            local_milli += qty;
        } else {
            waiting = true;
            if lot.good == GOOD { routed_milli += qty; }
            let FreightState::InTransit { reservation_id, .. } = &lot.state else {
                panic!("signed external equipment has no active carriage");
            };
            arrival = arrival.max(w.transport.plan(*reservation_id).unwrap().arrival_minute());
        }
    }
    assert_eq!(order.ready, !waiting && order.machinery == need);
    assert_eq!(local_milli + routed_milli, order.machinery);
    assert_eq!(paid_total, invoice);
    if !waiting { assert_eq!(invoice, goods); }
    for (id, qty) in &withdrawn {
        let left = w.macro_economy.local[id].goods[GOOD].inventory;
        assert!((opening[id] - left - *qty as f64 / 1000.).abs() <= crate::formal_macro::QUANTITY_EPSILON);
    }
    let paid = w.ledger.default_account(FIRM).unwrap().available;
    let financed: i64 = w.private_credit().retrofit_loans().filter(|l| l.order() == order.key)
        .map(|l| l.principal).sum();
    assert_eq!(paid, before + financed - invoice);
    eprintln!("B3 controlled contract={} invoice={invoice} goods={goods} credit={financed} balance={paid} local_milli={local_milli} routed_milli={routed_milli} sources={withdrawn:?}", order.key);
    review(&mut w)?;
    assert!(w.production_method(FIRM).unwrap().retrofit().is_none());
    assert_eq!(w.pending_kit(&org).unwrap().key, order.key);
    assert_eq!(w.ledger.default_account(FIRM).unwrap().available, paid);
    let travel_days = (arrival - now + MINUTES_PER_DAY - 1) / MINUTES_PER_DAY;
    w.clock.advance_minutes(travel_days.max(1) * MINUTES_PER_DAY)?;
    w.transport.advance(w.clock.snapshot().total_minutes);
    w.settle_freight()?;
    let delivered = w.pending_kit(&org).unwrap();
    eprintln!("B3 controlled delivered_milli={} ready={}", w.delivered_machinery(FIRM), delivered.ready);
    review(&mut w)?;
    if w.production_method(FIRM).unwrap().retrofit().is_none() {
        if order.staged() {
            let balance = w.pending_kit(&org).ok_or_else(|| invalid("分批合同丢失"))?;
            eprintln!("B3 controlled staged paid_milli={} unbought_milli={} ready={}",
                balance.machinery, need - balance.machinery, balance.ready);
        }
        eprintln!("B3 controlled pending, no installation");
        return reconcile(&w);
    }
    assert!(delivered.matches_bill(options.method("oil_refinery")?, target));
    assert_eq!(w.ledger.default_account(FIRM).unwrap().available, paid - fee);
    assert!(w.pending_kit(&org).is_none());
    w.validate_kits()?;
    w.clock.advance_minutes(i64::from(target.retrofit_days) * MINUTES_PER_DAY)?;
    review(&mut w)?;
    assert_eq!(w.production_method(FIRM).unwrap().operating_id(), Some(TARGET));
    eprintln!("B3 controlled installed={TARGET} fee={fee} downtime_days={}", target.retrofit_days);
    reconcile(&w)
}
