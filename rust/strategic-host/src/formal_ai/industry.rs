//! Demand and physical feasibility are assessed at the same catchment that settles the plant.
use super::super::finance::private_credit::{BankPolicy, BankStatus, LoanOrder, LoanPurpose};
use super::super::production_methods::CommissionStatus;
use super::*;
use crate::formal_enterprise::IndustrialPlant;

enum FactoryChoice {
    Build(ConstructionStart),
    Research(String),
}

pub(in crate::formal_bootstrap) struct Opportunity {
    pub center: String,
    pub premium: f64,
    pub gap: f64,
    pub margin: f64,
    pub expansion_margin: f64,
    still_full_outlet: Option<bool>,
    pub high_margin: bool,
    pub feasible: bool,
    pub can_restart: bool,
    pub glut: bool,
    pub working_reserve: i64,
    pub ordered_batches: i64,
    pub batch_wages: f64,
    pub startup_batches: i64,
    pub batch_spot_cost: f64,
}

// A proposal is persisted only as an earmark of the firm's own money.
// No equipment, seller balance, income or transport capacity is reserved.
struct MachineOrder {
    hold: String,
    placed: i64,
    center: String,
    cap: i64,
}

enum MachineSource<'a> {
    Local(i64),
    Import(&'a MachineOrder),
    Unavailable,
}

fn machine_source(held: Option<&MachineOrder>, can_install: bool, spot: Option<i64>,
    physical: impl FnOnce() -> Option<i64>) -> MachineSource<'_> {
    match (held, spot.filter(|_| can_install)) {
        (Some(order), Some(price)) if price <= order.cap && physical() == Some(price) =>
            MachineSource::Local(price),
        (Some(order), _) => MachineSource::Import(order),
        (None, Some(price)) => MachineSource::Local(price),
        (None, None) => MachineSource::Unavailable,
    }
}

#[test]
fn joint_machine_hold_requotes_before_import() {
    use MachineSource::*;
    let order = MachineOrder { hold: "order".into(), placed: 1, center: "destination".into(), cap: 100 };
    let source = |can_install, price, stock| machine_source(Some(&order), can_install, price, || stock);
    assert!(matches!(source(true, Some(100), Some(100)), Local(100)));
    for result in [source(true, None, None), source(true, Some(101), Some(101)),
        source(true, Some(90), None), source(true, Some(90), Some(95)),
        source(false, Some(90), Some(90))] {
        assert!(matches!(result, Import(original) if std::ptr::eq(original, &order)));
    }
    assert!(matches!(machine_source(None, false, Some(90), || Some(90)), Unavailable));
}

impl InitialWorld {
    fn machine_orders(&self) -> io::Result<BTreeMap<String, MachineOrder>> {
        let mut plans = BTreeMap::new();
        for (key, account, cap) in self.ledger.machine_holds() {
            let bad = || invalid("invalid or duplicate industrial equipment reservation");
            let mut parts = key["machine-order:".len()..].split('|');
            let placed = parts.next().and_then(|s| s.parse::<i64>().ok()).ok_or_else(bad)?;
            let firm = parts.next().ok_or_else(bad)?;
            let center = parts.next().ok_or_else(bad)?;
            let plant = self.funded_site_base(firm).ok_or_else(bad)?;
            if key != format!("machine-order:{placed}|{firm}|{center}")
                || !(2 * REVIEW_DAYS..=self.clock.current_day()).contains(&placed)
                || account != plant.account() || plant.firm() != firm
                || !self.ledger.default_account(firm).is_some_and(|a| a.account_id == account)
                || !self.macro_economy.local.get(center).is_some_and(|m| m.unit == plant.polity)
                || cap <= 0 || self.ledger.has_payment_batch(key)
                || plans.insert(plant.organization(), MachineOrder {
                    hold: key.into(), placed, center: center.into(), cap,
                }).is_some() {
                return Err(bad());
            }
        }
        Ok(plans)
    }

    pub(in crate::formal_bootstrap) fn validate_machine_orders(&self) -> io::Result<()> {
        for (org, row) in self.machine_orders()? {
            if self.clock.current_day() - row.placed >= REVIEW_DAYS
                || self.private_credit().investments.contains_key(&machine_id(&org, row.placed)) {
                return Err(invalid("stale industrial equipment reservation"));
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn machine_order_matches(
        &self, org: &str, center: &str, key: &str, id: &str,
    ) -> io::Result<bool> {
        Ok(!self.private_credit().investments.contains_key(id)
            && self.machine_orders()?.get(org).is_some_and(|r| r.hold == key && r.center == center
                && self.clock.current_day() - r.placed < REVIEW_DAYS && machine_id(org, r.placed) == id))
    }

    pub(in crate::formal_bootstrap) fn pending_machine_firms(&self) -> io::Result<BTreeSet<String>> {
        Ok(self.machine_orders()?.into_keys().collect())
    }

    pub(in crate::formal_bootstrap) fn industrial_opportunity(
        &self, plant: &IndustrialPlant, crisis: &super::super::dynamic_crises::IndustryEffects,
    ) -> Option<Opportunity> {
        let (center, line) = self.industrial_offer_line(plant)?;
        self.assess_industrial_line(&line, center, crisis)
    }

    pub(in crate::formal_bootstrap) fn industrial_offer_line(&self, plant: &IndustrialPlant)
        -> Option<(String, IndustrialPlant)> {
        let line = self.enterprises.lines.get(&plant.firm());
        if line.is_some_and(|l| l.state.retrofit().is_some()) { return None; }
        let plant = line.map_or(plant, |l| &l.plant);
        let center = self.credit_center(plant).ok()?;
        self.macro_economy.local.get(&center)?;
        let mut line = plant.shift_stock(self.enterprises.material_stock(&plant.firm()),
            self.private_credit().sites.get(&plant.organization()));
        if self.economic_opening.industry_baku_sales() && self.field_owner(&line) {
            self.include_field_stock(&mut line);
            let at = self.clock.current_day() * crate::formal_bootstrap::MINUTES_PER_DAY;
            line.balakhany_cost = self.macro_economy.local[&center].balakhany.as_ref()
                .and_then(|pipe| pipe.last_quote(at));
        }
        let recipe = self.macro_economy.shift_recipe(&line, &center, None).unwrap_or(line);
        Some((center, recipe))
    }

    pub(in crate::formal_bootstrap) fn assess_industrial_line(
        &self, plant: &IndustrialPlant, center: String, crisis: &super::super::dynamic_crises::IndustryEffects,
    ) -> Option<Opportunity> {
        self.assess_line_for_shift(plant, center, crisis, false)
    }

    pub(in crate::formal_bootstrap) fn assess_line_for_shift(
        &self, plant: &IndustrialPlant, center: String, crisis: &super::super::dynamic_crises::IndustryEffects,
        hiring_refill: bool,
    ) -> Option<Opportunity> {
        let local = self.macro_economy.local.get(&center)?;
        let domestic = &self.macro_economy.markets().get(&plant.polity)?.commodities;
        let outlets = self.black_town_sales(plant);
        let added_stills = self.economic_opening.industry_still_outlets()
            && plant.unclassified_still_batches > 0;
        let still_book = if added_stills { self.still_expansion_sales(plant, &center) } else { None };
        let mut ordered_batches = 0_i64;
        let mut batch_spot_cost = 0.;
        let mut gap = 0.0_f64;
        let mut premium = 0.0_f64;
        let mut revenue = 0.;
        let mut glut = true;
        let wage_bp = crisis.wage_bp(plant.district_id);
        let pay = self.macro_economy.shift_pay(plant, &center, plant.workers_per_batch, wage_bp);
        let mut value = -pay.first;
        let mut batch_wages = -value;
        let room = self.macro_economy.joint_capacity(plant, &center, pay.joint_wage(plant));
        let expanded = plant.shift_capacity() + plant.shifts_per_line();
        let batches = plant.shift_capacity() as f64 * REVIEW_DAYS as f64;
        let mut working_cost = if pay.added.is_some() {
            pay.total(plant.shift_capacity()) * REVIEW_DAYS as f64
        } else { -value * batches };
        let mut feasible = !self
            .administration()
            .get(plant.district_id)
            .is_some_and(|s| s.contested) && !crisis.strikes(plant.district_id);
        let mut can_restart = feasible && plant.daily_capacity > 0 && room > 0;
        feasible &= room >= expanded;
        for (good, qty) in &plant.outputs {
            let row = local.goods.get(good)?;
            // Only the next hiring round may use this shelf's one-off
            // replacement. The book already nets arrivals and prior lots.
            let orders_for_shift = if hiring_refill && good == "kerosene" && added_stills {
                still_book.as_ref()
            } else { outlets.as_ref() };
            let lots = orders_for_shift.map_or_else(
                || self.macro_economy.plant_commission(plant, &center, good, *qty),
                |book| plant.output_lots(good, *qty).funded_batches(book.orders(good, hiring_refill)));
            ordered_batches = ordered_batches.max(lots);
            let circuit = self.macro_economy.circuit_orders(Some(plant), &center, good);
            let (orders, missing) = circuit.unwrap_or_else(|| {
                let (turnover, open) = self.macro_economy.commissioned_orders(&center, good);
                let missing = if plant.clichy_meter() { lots as f64 * *qty as f64 / 1000. } else if lots > 0 {
                    orders_for_shift.map_or_else(|| self.macro_economy.commissioning_shortfall(&center, good),
                        |book| book.orders(good, hiring_refill))
                } else { 0. };
                (turnover + open, missing)
            });
            let missing = if lots > 0 { missing } else { 0. };
            gap = gap.max((missing / orders.max(if circuit.is_some() { 0.001 } else { 1. })).clamp(0., 1.));
            premium = premium.max(row.unit_price() / domestic.get(good)?.unit_price() - 1.);
            glut &= missing <= 0.;
            let sales = row.unit_price() * plant.output_lots(good, *qty).total(1) as f64 / 1000.;
            revenue += sales;
            value += sales;
        }
        if let Some((primary, units)) = plant.resource_lot() {
            let lot = (units * 1000.).ceil() as u64;
            let required = lot * expanded as u64;
            if plant.namdang_site() {
                // This is a lease on one operating face, never a public
                // deposit available to a second line or a different owner.
                let licensed = self.economic_opening.industry_namdang()
                    && center == crate::formal_macro::assam::CENTER && local.short_legs.started()
                    && local.namdang.as_deref().is_some_and(|b| b.available(self.clock.current_day() + 1))
                    && self.administrative_market_book().and_then(|b| b.nodes.get(&center))
                        .is_some_and(|n| n.resources.namdang_connected())
                    && self.finance.auctions.last_sale(&plant.firm()).is_none()
                    && !self.finance.auctions.state_owned(&plant.firm())
                    && !self.finance.auctions.active.contains_key(&plant.organization())
                    && self.industrial_shift_principal(plant).is_some_and(|(operator, owner)|
                        operator == plant.organization() && owner == plant.firm());
                let ordered = licensed && self.macro_economy.namdang_order(self.namdang_cover(&self.inbound_book()));
                ordered_batches = i64::from(ordered);
                if !ordered { gap = 0.; glut = true; }
                can_restart &= ordered;
                feasible = false;
            } else {
                can_restart &= self.supports_extraction(plant.district_id, primary, lot);
                feasible &= self.supports_extraction(plant.district_id, primary, required);
            }
        }
        // A retained Clichy crew can restart without a catalogue cement lot.
        // An additional bay must cover it even on the first expansion.
        let original = self.economic_opening.industry_clichy_crew()
            && self.macro_economy.clichy_dispatch(plant, &center);
        for (good, qty) in &plant.inputs {
            if original && good == "cement" { continue; }
            let row = local.goods.get(good)?;
            let prepaid = plant.charge_milli(good, plant.paid_charges(good));
            let stock = row.inventory * 1000. + prepaid;
            let per_batch = plant.charge_milli(good, *qty);
            can_restart &= stock >= per_batch;
            feasible &= stock >= per_batch * expanded as f64;
            let price = self.macro_economy.industrial_input_price(&center, good);
            batch_spot_cost += (per_batch - prepaid).max(0.) / 1000. * price;
            working_cost += price * (batches * per_batch - prepaid).max(0.) / 1000.;
            value -= price * per_batch / 1000.;
        }
        let mut expansion_margin = pay.added.map_or(value, |(_, wage)| value + pay.first - wage);
        if original {
            let retained = plant.salin_first_batches();
            let qty = f64::from(*plant.method.as_ref()?.inputs_milli.get("cement")?);
            let prepaid = plant.remaining_material_milli("cement") as f64;
            let price = self.macro_economy.industrial_input_price(&center, "cement");
            feasible &= local.goods.get("cement")?.inventory * 1000. + prepaid >= qty * (expanded - retained) as f64;
            let existing = (plant.shift_capacity() - retained) as f64 * REVIEW_DAYS as f64;
            working_cost += price * (existing * qty - prepaid).max(0.) / 1000.;
            expansion_margin -= price * qty / 1000.;
        }
        if plant.original_still_batches() > 0 {
            // Value only the additional equipment at catalogue yield. The
            // existing still cannot earn the added line's chemical sales.
            let method = plant.method.as_ref()?;
            let mut added_sales = 0.;
            for (good, &qty) in &method.outputs_milli {
                let amount = plant.output_lots(good, i64::from(qty)).interval(plant.shift_capacity(), 1);
                added_sales += local.goods.get(good)?.unit_price() * amount as f64 / 1000.;
            }
            expansion_margin += added_sales - revenue;
            revenue = added_sales;
        }
        if let Some((_, missing)) = plant.outputs.get("electricity_service")
            .and_then(|_| self.macro_economy.circuit_orders(Some(plant), &center, "electricity_service")) {
            let available = missing * 1000. / plant.outputs["electricity_service"] as f64;
            expansion_margin -= revenue * (expanded as f64 - available).clamp(0., 1.);
            if !pay.shared {
                value -= revenue * (1. - available).clamp(0., 1.);
                can_restart &= value > 0.;
            }
        }
        // A paid field shift can replace feed on the first lot only.
        // Later batches still face the public price above.
        if outlets.is_some() && ordered_batches > 0 {
            if let Some(quote) = plant.balakhany_cost {
                value += quote.saving_milli(plant.inputs["crude_petroleum"],
                    local.goods["crude_petroleum"].input_price()) / 1000.;
            }
        }
        let mut startup_batches = 1;
        if plant.mixed_still() {
            let mut n = ordered_batches.min(plant.shift_capacity()).min(room);
            for (good, qty) in &plant.inputs {
                let stock = plant.remaining_material_milli(good) + (local.goods[good].inventory * 1000.).floor() as i64;
                n = n.min(stock / *qty);
            }
            let first = value;
            let profit = |k: i64| {
                let original = k.min(plant.original_still_batches());
                first * original as f64 + (k - original) as f64 * expansion_margin
            };
            let minimum = (1..=n).find(|&k| profit(k) > 0.);
            can_restart &= minimum.is_some();
            startup_batches = minimum.unwrap_or(1);
            value = profit(n.max(1)) / n.max(1) as f64;
            batch_wages = pay.total(startup_batches);
            batch_spot_cost = plant.inputs.iter().map(|(good, qty)| {
                (*qty * startup_batches - plant.remaining_material_milli(good)).max(0) as f64
                    * self.macro_economy.industrial_input_price(&center, good) / 1000.
            }).sum();
        } else if pay.shared {
            let mut n = ordered_batches.min(plant.salin_first_batches());
            for (good, qty) in &plant.inputs {
                if original && good == "cement" { continue; }
                let stock = plant.remaining_material_milli(good) + (local.goods[good].inventory * 1000.).floor() as i64;
                n = n.min(stock / *qty);
            }
            let spread = value + pay.first;
            let limit = self.macro_economy.power_sale_batches(plant, &center);
            let profit = |k: i64| spread * k as f64 - revenue * (k as f64 - limit).max(0.) - pay.total(k);
            if n > 1 && profit(n) <= profit(n - 1) { n -= 1; }
            let minimum = (1..=n).find(|&k| profit(k) > 0.);
            can_restart &= minimum.is_some();
            startup_batches = minimum.unwrap_or(1);
            value = profit(n.max(1)) / n.max(1) as f64;
            batch_spot_cost = plant.inputs.iter().filter(|(id, _)| !original || id.as_str() != "cement").map(|(good, qty)| {
                (*qty * startup_batches - plant.remaining_material_milli(good)).max(0) as f64
                    * self.macro_economy.industrial_input_price(&center, good) / 1000.
            }).sum();
        }
        let mut still_full_outlet = None;
        // Keep restart and existing shift decisions intact. Only the added
        // still has to find a recurring outlet for its reagent co-product.
        let outlets = if added_stills {
            feasible &= still_book.is_some();
            still_book
        } else { outlets };
        if let Some(book) = outlets {
            let method = plant.method.as_ref()?;
            let prior = plant.shift_capacity();
            // Existing lines get first call on the book. No second award of
            // a 10-ton field shift, opening material, cash or product space.
            let sale = |n: i64| {
                let spot = plant.inputs.iter().map(|(id, &kg)|
                    (kg * n - plant.remaining_material_milli(id)).max(0) as f64
                        * local.goods[id].input_price() / 1000.).sum();
                book.run(method, plant.branobel_original, added_stills.then_some(plant), n, spot, pay.total(n))
            };
            let (extra, rate) = sale(prior).zip(sale(expanded))
                .map_or((0., 0.), |((old, _), (new, rate))| (new - old, rate));
            let materials = plant.inputs.iter().map(|(id, &qty)|
                local.goods[id].input_price() * qty as f64 / 1000.).sum::<f64>();
            revenue = extra * rate;
            still_full_outlet = Some(rate >= 1.);
            expansion_margin = rate * (extra - materials * (expanded - prior) as f64
                - (pay.total(expanded) - pay.total(prior)));
            feasible &= revenue > 0. && expansion_margin > 0.;
        }
        Some(Opportunity {
            startup_batches,
            expansion_margin,
            still_full_outlet,
            center,
            ordered_batches,
            batch_wages,
            batch_spot_cost,
            gap,
            premium,
            margin: value,
            // Fast review assumption: keep at least 20% of sales after
            // replacing every input at landed cost and paying the crew.
            high_margin: expansion_margin > 0. && expansion_margin >= revenue * 0.20,
            working_reserve: working_cost.ceil() as i64,
            feasible,
            can_restart,
            glut: glut || room == 0,
        })
    }

    // Run once at the daily capital close, before any capital invoice.
    // A covered order resets the streak, including stock and committed lots.
    pub(super) fn record_expansion_gaps(&mut self) {
        let products = crate::tech_pm::catalog().methods()
            .filter(|m| m.id == m.recipe && !m.primary_output.ends_with("_service"))
            .map(|m| m.primary_output.as_str()).collect::<BTreeSet<_>>();
        let prior = std::mem::take(&mut self.enterprises.expansion_gaps);
        for (center, node) in &self.macro_economy.local {
            let mut gaps = BTreeMap::new();
            for &good in &products {
                if !node.goods.contains_key(good) { continue; }
                let (paid, open) = self.macro_economy.commissioned_orders(center, good);
                if paid + open > 0. && self.macro_economy.commissioning_shortfall(center, good) >= 0.25 * (paid + open) {
                    let days = prior.get(center).and_then(|rows| rows.get(good)).copied().unwrap_or(0);
                    gaps.insert(good.to_owned(), (days + 1).min(7));
                }
            }
            if !gaps.is_empty() {
                self.enterprises.expansion_gaps.insert(center.clone(), gaps);
            }
        }
    }

    fn sustained_gap(&self, center: &str, good: &str) -> bool {
        self.enterprises.expansion_gaps.get(center).and_then(|rows| rows.get(good)) == Some(&7)
    }

    // Compare a week's realized local prices to replacement cost. Require
    // four separate trading days; today's unfilled order alone is insufficient.
    fn sustained_sales(&self, center: &str, good: &str, cost_per_unit: f64) -> bool {
        use crate::formal_macro::MarketScope;
        self.macro_economy.daily_trades(MarketScope::Local(center), good)
            .iter().rev().take(7)
            .filter(|(_, bar)| bar.is_some_and(|b| b.close >= 1.25 * cost_per_unit))
            .count() >= 4
    }

    fn local_batch_cost(&self, center: &str, batch: &crate::tech_pm::ProductionMethod, wage_bp: u16) -> f64 {
        let node = &self.macro_economy.local[center];
        let wages = self.macro_economy.pm_wages(center, &batch.recipe, wage_bp);
        let labor = batch.labor.iter().map(|j| f64::from(j.workers) * f64::from(batch.hours_per_worker)
            * f64::from(wages(&j.occupation_id, j.skill_id.as_deref()).unwrap())).sum::<f64>();
        let inputs = batch.inputs_milli.iter().map(|(id,q)| node.goods[id].input_price() * f64::from(*q)).sum::<f64>();
        (labor + inputs) / 1000.
    }

    // Compare a week's local furnace charge with excess stock. A steel
    // premium requires a profitable heat after replacement costs and wages.
    fn iron_priority(&self, center: &str, recipe: &str, scale: u32, wage_bp: u16) -> bool {
        if !matches!(recipe, "blast_furnace" | "steelworks") { return false; }
        let node = &self.macro_economy.local[center];
        let catalog = crate::tech_pm::catalog();
        let furnace = catalog.method("blast_furnace").unwrap().batch(scale);
        let surplus = node.goods["iron_ore"].inventory - 7. * node.funded_daily_orders("iron_ore");
        if surplus * 1000. < 7. * f64::from(furnace.inputs_milli["iron_ore"]) { return false; }
        let steel = catalog.method("steelworks").unwrap().batch(scale);
        let sales = node.goods["steel"].unit_price() * f64::from(steel.outputs_milli["steel"]) / 1000.;
        self.local_batch_cost(center, &steel, wage_bp) <= 0.8 * sales
    }

    pub(super) fn private_factory(&self, org: &Organization, cash: i64,
        parcels: &ReservedParcels) -> Option<EnterpriseOrder> {
        let FactoryChoice::Build(project) = self.rank_private_factory(org, cash, parcels, false)? else { return None };
        Some(EnterpriseOrder::Build { project, government: None })
    }

    pub(in crate::formal_bootstrap) fn new_factory_research_method(&self, owner: &str) -> Option<String> {
        let day = self.clock.current_day();
        if day < 7 { return None; }
        // Calendar::open distributes the ordered enterprise directory across 28 days.
        // Weekly investment reviews and the separate plant roster do not qualify.
        let batch = &self.ai_calendar.days[((day - 1) % REVIEW_DAYS) as usize];
        batch.enterprises.binary_search_by(|id| id.as_str().cmp(owner)).ok()?;
        let org = self.organization(owner)?;
        if org.kind != OrganizationKind::Enterprise || !org.is_merchant() || self.player_directs(owner)
            || !self.organization_operating(owner) || self.allocation_room(owner) == 0 { return None; }
        let EnterpriseAccounts { cash, profit, stopped, loss } = self.enterprise_accounts(org)?;
        if stopped || loss || cash < 72 || self.private_credit().banks.contains_key(owner) { return None; }
        if self.construction_records().any(|r| r.project.organization == owner
            && r.transitions.first().is_some_and(|t| t.minute / crate::formal_clock::MINUTES_PER_DAY == day)) {
            return None;
        }
        let parcels = ReservedParcels::current(self);
        let FactoryChoice::Research(method) = self.rank_private_factory(org, cash, &parcels, true)? else { return None };
        // A signable ordinary branch also wins the existing enterprise appointment.
        if self.ordinary_construction(org, self.market_signal(org), &parcels, cash, profit).is_some() {
            return None;
        }
        Some(method)
    }

    fn rank_private_factory(&self, org: &Organization, cash: i64,
        parcels: &ReservedParcels, research: bool) -> Option<FactoryChoice> {
        let day = self.clock.current_day();
        if day < 7 || cash < 72 || !org.is_merchant() || parcels.active.contains(&org.id)
            || self.private_credit().banks.contains_key(&org.id) { return None; }
        let key = org.id.strip_prefix("organization:")?;
        let mut best = None;
        let mut best_return = (false, 0.);
        let crisis = self.dynamic_crises.industry_effects(day);
        for place in self.ai_calendar.industrial_places.get(&org.unit)? {
            let Some(city) = self.ai_calendar.sites.places.get(place).filter(|s| !s.is_empty()) else { continue };
            let Some(slots) = self.ai_calendar.sites.slots.get(city) else { continue };
            let Some((&parcel_id, _)) = slots.iter().find(|(id, area)|
                **area >= 36 && parcels.occupied.get(city).is_none_or(|used| !used.contains(*id))) else { continue };
            let Some(&district) = self.administrative_opening.places.get(place) else { continue };
            if self.check_build_jurisdiction(&org.place, place).is_err() || crisis.strikes(district)
                || self.market_unit_at(place) != Some(org.unit.as_str()) { continue; }
            let center = self.stock_center(&org.unit, place);
            let Some(node) = self.macro_economy.local.get(&center) else { continue };
            for m in crate::tech_pm::catalog().methods().filter(|m| m.id == m.recipe && !m.inputs_milli.is_empty()
                && org.goods.contains(&m.primary_output)) {
                let good = &m.primary_output;
                let Some(row) = node.goods.get(good) else { continue };
                // A capital project has a distinct firm even when it expands at home.
                // Only that firm's feeder orders can support a new generating bay.
                let (orders, missing) = if self.economic_opening.industry_power_equipment()
                    && m.recipe == "thermal_power" {
                    let firm = format!("firm:construction_ai_capital_{}--{key}_{day}", m.recipe);
                    self.macro_economy.station_orders(&center, &firm)
                } else if let Some(orders) = self.macro_economy.circuit_orders(None, &center, good) {
                    orders
                } else {
                    let (paid, open) = self.macro_economy.commissioned_orders(&center, good);
                    (paid + open, self.macro_economy.commissioning_shortfall(&center, good))
                };
                let gap = missing / orders.max(0.001);
                if gap < 0.25 { continue; }
                let batch = m.batch(100);
                let units = f64::from(batch.outputs_milli[good]) / 1000.;
                if units <= 0. || missing < units || batch.inputs_milli.iter()
                    .any(|(id,q)| node.goods[id].inventory * 1000. < f64::from(*q)) { continue; }
                let cost = self.local_batch_cost(&center, &batch, crisis.wage_bp(district));
                let sales = row.unit_price() * units;
                if cost >= sales || !(self.sustained_gap(&center, good)
                    || cost <= 0.8 * sales && self.sustained_sales(&center, good, cost / units)) { continue; }
                // A merchant's first plant is a new factory even at home.
                // Only an additional bay of a commissioned home line is an expansion.
                let expanding = place == &org.place && self.construction_records().any(|r|
                    r.project.organization == org.id && r.phase() == ConstructionPhase::Completed
                        && r.economy.as_ref().is_some_and(|e| e.place == *place && e.plant.recipe == m.recipe));
                let project = ConstructionStart {
                    id: format!("construction:ai_capital_{}--{key}_{day}", m.recipe),
                    organization: org.id.clone(),
                    kind: if expanding { ConstructionKind::Expansion } else { ConstructionKind::NewFactory },
                    parcel: CityParcel { city_id: city.clone(), parcel_id },
                    footprint_m2: 36,
                };
                let Some(invoice) = self.private_build_cost(&project, place) else { continue };
                if invoice > cash / 2 || ((cash - invoice) as f64) < 7. * cost { continue; }
                if research {
                    match self.private_factory_status(&project, place) {
                        CommissionStatus::Authorized => return None,
                        CommissionStatus::MissingKnowledge if project.kind == ConstructionKind::NewFactory => {}
                        _ => continue,
                    }
                } else if self.prepare_construction_economy(&project, None).is_err() { continue; }
                // Prefer steel-consuming projects where local steel exceeds
                // a week's funded use. An unsold product never earns revenue.
                let excess = node.goods["steel"].inventory - 7. * node.funded_daily_orders("steel");
                let steel = f64::from(batch.inputs_milli.get("steel").copied().unwrap_or(0)) / 1000.;
                let absorption = excess.max(0.).min(steel) * node.goods["steel"].unit_price();
                let score = gap.min(1.) * (sales - cost) / invoice as f64 * (1. + absorption / sales);
                let rank = (self.iron_priority(&center, &m.recipe, 100, crisis.wage_bp(district)), score);
                if rank > best_return {
                    best_return = rank;
                    best = Some(if research { FactoryChoice::Research(m.id.clone()) } else { FactoryChoice::Build(project) });
                }
            }
        }
        best
    }

    fn review_group(&mut self, id: &str) -> io::Result<()> {
        // A consortium can open a lender only after a domestic producer can actually subscribe.
        // Reserve working capital and leave existing financial mandates alone.
        if self.player_directs(id) || self.private_credit().banks.contains_key(id) {
            return Ok(());
        }
        let Some(group) = self.organization(id) else {
            return Ok(());
        };
        let Some(investors) = self.ai_calendar.investors.get(&group.unit) else {
            return Ok(());
        };
        let cutoff = (self.clock.current_day() - REVIEW_DAYS + 1).max(0);
        let candidate = investors
            .iter()
            .filter(|id| !self.player_directs(id) && !self.private_credit().sites.contains_key(*id))
            .filter_map(|id| {
                let firm = self.organization(id)?.firm.as_deref()?;
                let cash = self.ledger.bond_investor(firm)?;
                let earnings = self.ledger.operating_result(cash.account_id, cutoff);
                let contribution = (cash.available / 8).min(earnings.clamp(0, 100_000) as i64 / 4);
                (contribution >= 1_000).then_some((contribution, firm.to_owned()))
            })
            .max();
        if let Some((capital, investor)) = candidate {
            self.register_commercial_bank(id, BankPolicy::default())?;
            self.subscribe_bank_capital(&format!("ai_subscription:{id}"), id, &investor, capital)?;
        }
        Ok(())
    }

    fn industrial_machine_quote<'a>(&self, unit: &str, center: &str, held: Option<&'a MachineOrder>,
        can_install: bool, expected: Option<i64>) -> MachineSource<'a> {
        let price = self.macro_economy.credit_spot_quote(unit, center, "machinery", 1000)
            .ok().map(|(_, price)| price).filter(|price| expected.is_none_or(|n| *price == n));
        machine_source(held, can_install, price, ||
            self.macro_economy.construction_input_quote(unit, center, "machinery", 1000).ok())
    }

    fn import_reserved_machine(&mut self, org: &str, order: &MachineOrder) -> io::Result<bool> {
        let Some(quote) = self.quote_equipment_import(&order.center, order.cap)? else {
            return Ok(false);
        };
        self.dispatch_owned_equipment(org, &order.hold, quote)?;
        Ok(true)
    }

    fn capital_results(&self, account: &str, day: i64) -> (i128, i128) {
        let result = self.ledger.operating_result(account, day - REVIEW_DAYS + 1);
        let previous = if day >= 2 * REVIEW_DAYS {
            self.ledger.operating_result(account, day - 2 * REVIEW_DAYS + 1) - result
        } else { 0 };
        (previous, result)
    }

    // A cash-rich processor with an incomplete earnings history may
    // self-finance against repeated high-margin sales and a funded gap.
    // A loss or an outstanding debt still vetoes this exception.
    fn expansion_earnings(&self, plant: &IndustrialPlant, signal: &Opportunity,
        previous: i128, result: i128) -> (bool, bool) {
        let proven = previous > 0 && result > 0;
        let reinvest = !proven && previous >= 0 && result >= 0
            && signal.feasible && signal.expansion_margin > 0. && signal.gap >= 0.25 && !signal.glut
            && plant.outputs.iter().any(|(good, qty)| {
                let price = self.macro_economy.local[&signal.center].goods[good].unit_price();
                let next = plant.output_lots(good, *qty).interval(plant.shift_capacity(), 1);
                signal.still_full_outlet.unwrap_or_else(||
                    self.macro_economy.plant_shortfall(plant, &signal.center, good) >= next as f64 / 1000.)
                    && (self.sustained_gap(&signal.center, good) || signal.high_margin
                        && self.sustained_sales(&signal.center, good, price - signal.expansion_margin * 1000. / next as f64))
            });
        (proven, reinvest)
    }

    // One machine at a self-financed limit. A missing shelf is not a sale.
    // Use at most the normal equipment book value or today's higher ask.
    fn new_machine_limit(&self, id: &str, day: i64, firm: &str, signal: &Opportunity,
        cash: i64, projected: f64, annual_rate_bp: u16) -> Option<(String, i64)> {
        let credit = self.private_credit();
        if day < 2 * REVIEW_DAYS || credit.banks.contains_key(id)
            || credit.investments.contains_key(&machine_id(id, day)) { return None; }
        let ask = self.macro_economy.machine_limit_price(&signal.center);
        let cap = self.equipment_book_value().max(ask)
            .min(cash / 2).min(cash - signal.working_reserve);
        if ask > 0 && cap >= ask
            && expansion_principal(cap, cash, signal.working_reserve, projected, annual_rate_bp) == Some(0)
            && !credit.sites.get(id).is_some_and(|s| s.equipment_value > crate::formal_ledger::MAX_AMOUNT - cap) {
            let key = format!("machine-order:{day}|{firm}|{}", signal.center);
            if !self.ledger.has_payment_batch(&key) { return Some((key, cap)); }
        }
        None
    }

    // Check the settled method, not merely the base recipe. The technology
    // close follows this review, so use today's postings directly.
    fn settled_expansion_method(&self, plant: &IndustrialPlant, day: i64) -> bool {
        use crate::formal_bootstrap::technology_v2::tariff_shift_present;
        let firm = plant.firm();
        let Some(line) = self.enterprises.lines.get(&firm) else { return false };
        let Some(method) = line.method_on(day) else { return false };
        if plant.namdang_site() || line.plant.assam_original()
            || self.macro_economy.last_settlement_hour() != day * 24
            || line.state.operating_id() != Some(method.id.as_str()) || method.recipe != plant.recipe
            || !crate::tech_pm::industrial::site_allows(plant.registered_key(), &method.id)
            || self.settled_industry_posts(&firm, day).is_none() { return false; }
        let minute = day * crate::formal_clock::MINUTES_PER_DAY;
        let Ok(shift_day) = u32::try_from(day) else { return false };
        // Enrollment adds the site to the invoice key and can occur after
        // settlement. Both forms still require the exact site and payee.
        let site = plant.site();
        let account = plant.account();
        let receipts = [format!("plant:{account}:{minute}"), format!("plant:{site}:{account}:{minute}"),
            format!("private-wage:{site}:{minute}")];
        if receipts.iter().any(|id| self.ledger.disputed(id))
            || self.ledger.disputed(&format!("factory-spot-inputs:{site}:{minute}"))
            || !receipts.iter().any(|id| tariff_shift_present(&self.ledger, &line.plant, shift_day, id)) {
            return false;
        }
        // Keep the dated installation and site_pm_known_on market gates.
        // Only possession of the required knowledge is left to research.
        method.unlocked(self.clock, |tech| {
            self.technologies().get(tech).is_some_and(|t| i64::from(t.available_from) <= self.clock.current_date().year)
                && (!matches!(tech, "continuous_rolling" | "synthetic_fibres" | "automatic_regulators")
                    || crate::tech_pm::expansion::trial(tech).is_some_and(|trial|
                        crate::tech_pm::catalog().method(trial.method).is_ok_and(|m|
                            m.recipe == plant.recipe && self.extension_market_ready(plant, m, true))))
        })
    }

    /// Today's ordinary capital appointment can support a new, self-funded
    /// copy of the working line. No purchase, reservation or loan is made.
    pub(in crate::formal_bootstrap) fn has_expansion_research_use(&self, owner: &str, plant: &IndustrialPlant) -> bool {
        use crate::formal_bootstrap::market_party::OrgId;
        let day = self.clock.current_day();
        if day < REVIEW_DAYS { return false; }
        let slot = (day - 1) % REVIEW_DAYS;
        if !self.ai_calendar.days[slot as usize].plants.iter().any(|id| id == owner)
            && !(self.runtime_organizations.contains_key(owner)
                && i64::from(crate::formal_population::ethos::regional_review_slot(owner)) == slot) {
            return false;
        }
        let firm = plant.firm();
        let Some(org) = self.organization(owner) else { return false };
        if owner != plant.organization() || org.firm.as_ref() != Some(&firm)
            || self.funded_site_base(&firm) != Some(plant) || self.player_directs(owner)
            || self.org_registry.allocation.stopped(owner, "production")
            || self.enterprises.stopped.contains(&firm) || self.enterprises.industry_restart_limits.contains_key(&firm)
            || self.union_shift(owner).is_some_and(|s| s.striking > 0)
            || self.retrofit_signer(plant).as_deref() != Some(owner) { return false; }
        let Ok(key) = OrgId::new(owner) else { return false };
        let actor = self.org_registry.office_person(&key).or_else(|| org.principal()).unwrap_or(owner);
        if !self.enterprise_consent(owner, actor) || actor != owner && !self.personal_signature_available(actor)
            || !self.settled_expansion_method(plant, day) { return false; }
        let Some(balance) = self.ledger.default_account(&firm) else { return false };
        let account = balance.account_id;
        let credit = self.private_credit();
        let site = credit.sites.get(owner);
        if self.wages.unpaid_for(account) > 0 || balance.available <= 0
            || site.map_or(plant.daily_capacity, |s| s.daily_capacity) <= 0
            || site.map_or(plant.daily_capacity, |s| s.peak_capacity) >= 1000 { return false; }

        let crisis = self.dynamic_crises.industry_effects(day);
        let Some(signal) = self.industrial_opportunity(plant, &crisis) else { return false };
        if self.supply_mandate(plant, owner, &signal.center).is_some()
            || !signal.feasible || signal.glut || signal.gap <= 0. || signal.ordered_batches <= 0
            || signal.margin <= 0. || signal.expansion_margin <= 0. { return false; }
        let (previous, result) = self.capital_results(account, day);
        let (proven, reinvest) = self.expansion_earnings(plant, &signal, previous, result);
        if !proven && !reinvest || self.pending_kit(owner).is_some() || self.has_owned_equipment(owner)
            || self.ledger.machine_holds().any(|(_, a, _)| a == account)
            || !self.machine_orders().is_ok_and(|orders| !orders.contains_key(owner))
            || credit.unavailable_industrial_operators(day).contains(owner)
            || credit.retrofit_loans().any(|l| l.borrower == owner && l.remaining_principal() > 0)
            || credit.investments.contains_key(&machine_id(owner, day)) || self.allocation_room(owner) == 0
            || !self.macro_economy.local[&signal.center].goods.contains_key("machinery") { return false; }
        let cash = balance.available;
        let projected = projected_expansion_profit(&signal, reinvest, result);
        let rate = expansion_rate_bp(&self.discount_rates(), &plant.polity);
        // A positive principal is only a proposed application. A limit can
        // fund a future order from day 56, but cannot certify delivery.
        match self.industrial_machine_quote(&plant.polity, &signal.center, None, true, None) {
            MachineSource::Local(price) => price > 0
                && expansion_principal(price, cash, signal.working_reserve, projected, rate) == Some(0)
                && site.is_none_or(|s| s.equipment_value <= crate::formal_ledger::MAX_AMOUNT - price),
            MachineSource::Unavailable => self.new_machine_limit(owner, day, &firm, &signal, cash, projected, rate).is_some(),
            MachineSource::Import(_) => false,
        }
    }

    pub(super) fn review_industrial_capital(&mut self, batch: &Batch) -> io::Result<()> {
        let day = self.clock.current_day();
        if day < REVIEW_DAYS {
            return Ok(());
        }
        for id in &batch.groups {
            self.review_group(id)?;
        }
        let busy: BTreeSet<_> = self
            .private_credit()
            .loans()
            .filter(|l| !l.closed)
            .map(|l| l.order.borrower.clone())
            .chain(self.private_credit().retrofit_loans().filter(|l| l.remaining_principal() > 0)
                .map(|l| l.borrower.clone()))
            .collect();
        self.settle_equipment_arrivals()?;
        let crisis = self.dynamic_crises.industry_effects(day);
        let mut distressed = Vec::new();
        let mut candidates = Vec::new();
        let rates = self.discount_rates();
        let mut direct_imports = Vec::new();
        let pending = self.machine_orders()?;
        let mut keep = BTreeSet::new();
        // Reconsider outstanding orders alongside normally scheduled investors,
        // with the same eligibility tests, score, physical quote and stock races.
        let mut due: BTreeSet<String> = batch.plants.iter().chain(pending.keys()).cloned().collect();
        // The opening appointment book predates workshops and commissioned
        // builds. Add only the runtime sites in this review slot.
        due.extend(self.runtime_organizations.values().filter(|org| {
            i64::from(crate::formal_population::ethos::regional_review_slot(&org.id)) == (day - 1) % REVIEW_DAYS
                && org.firm.as_ref().is_some_and(|f| self.funded_site_base(f).is_some())
        }).map(|o| o.id.clone()));
        for id in &due {
            let held = pending.get(id);
            if held.is_some_and(|r| day - r.placed >= REVIEW_DAYS) { continue; }
            if self.has_owned_equipment(id) {
                continue;
            }
            let Some(plant) = self
                .organization(id)
                .and_then(|o| o.firm.as_ref())
                .and_then(|f| self.funded_site_base(f)).cloned()
            else {
                continue;
            };
            let plant = &plant;
            let Some((operator, payer, account)) = self.industrial_principal(plant) else { continue };
            if held.is_some() && (operator != *id || payer != plant.firm() || account != plant.account())
                || held.is_none() && self.player_directs(&operator)
                || self.org_registry.allocation.stopped(&operator,"production") { continue; }
            let Some(signal) = self.industrial_opportunity(plant, &crisis) else {
                continue;
            };
            let firm = plant.firm();
            let (previous, result) = self.capital_results(&account, day);
            let repeated_loss = result < 0 && previous < 0;
            if self.supply_mandate(plant, &operator, &signal.center).is_some() {
                // The next shift rechecks the appropriation against actual lots.
                continue;
            }
            let (proven, reinvest) = self.expansion_earnings(plant, &signal, previous, result);
            // An early cancellation is not an extra policy review or closure.
            if held.is_some_and(|r| busy.contains(&operator) || self.enterprises.stopped.contains(&firm)
                || self.enterprises.industry_restart_limits.contains_key(&firm)
                || r.center != signal.center || !(proven || reinvest)
                || signal.expansion_margin <= 0. || !signal.feasible || signal.gap <= 0. || signal.glut) {
                continue;
            }
            if operator == *id && repeated_loss && self.ledger.default_account(&firm).is_some_and(|a| a.cash == 0) {
                if let Some(shortfall) = self.uncovered_losses(&firm, previous, result) {
                    let recovery = signal.margin > 0. && signal.gap > 0. && signal.can_restart;
                    distressed.push((plant.clone(), shortfall, recovery.then_some(signal.startup_batches)));
                    continue;
                }
            }
            let eligible = (proven || reinvest) && signal.expansion_margin > 0.
                && !busy.contains(&operator) && !self.enterprises.stopped.contains(&firm)
                && !self.enterprises.industry_restart_limits.contains_key(&firm);
            let recovery = signal.margin > 0. && signal.gap > 0. && signal.can_restart;
            #[cfg(test)]
            if plant.outputs.contains_key("steel") {
                eprintln!("steel_review day={day} firm={firm} margin={} gap={} glut={} can_restart={} repeated_loss={repeated_loss}",
                    signal.margin, signal.gap, signal.glut, signal.can_restart);
            }
            // The firm receives only a positive net wholesale payout. Its ledger
            // can therefore show zero while its producer pool bears a current
            // operating loss; review that margin directly at this AI boundary.
            if signal.margin <= 0. || repeated_loss && !recovery {
                // The public bus quote is not the Clichy household tariff.
                // Preserve an operating shift backed by its own delivery,
                // without granting a restart, expansion or credit signal.
                if self.economic_opening.industry_clichy_review() && !repeated_loss
                    && plant.clichy_meter() && !self.enterprises.stopped.contains(&firm)
                    && self.enterprises.lines.get(&firm).is_some_and(|line| line.plant.shared_crew())
                    && self.enterprises.industry_daily_batches.get(&firm).is_some_and(|&lots|
                        self.macro_economy.local[&signal.center].clichy_watch_margin(day, &account, lots)
                            .is_some_and(|margin| margin > 0.)) {
                    continue;
                }
                self.enterprises.set_operating(&firm, false);
                continue;
            }
            // Sufficient stock is a pause in orders, not an operator closure.
            // The shift still needs a funded *net* commission every morning.
            // Never authorize expansion into an already covered book.
            if signal.glut { continue; }
            // Old losses restrict expansion below, but must not veto a currently
            // profitable, demanded and physically possible recovery batch.
            if self.enterprises.stopped.contains(&firm) && recovery {
                self.enterprises.set_operating(&firm, true);
                self.enterprises.industry_restart_limits.insert(firm.clone(), signal.startup_batches);
            }
            if !eligible || !signal.feasible || signal.gap <= 0. { continue; }
            // A live earmark may still buy and ship the machine. Opening a
            // new plan or installing a local purchase requires the method.
            let can_install = self.can_expand_industrial_line(plant);
            if held.is_none() && !can_install { continue; }
            if held.is_none() && self.allocation_room(&operator) == 0 { continue; }
            let Some(balance) = self.ledger.default_account(&payer).filter(|b| b.account_id == account) else { continue };
            let cash = balance.available + held.map_or(0, |r| r.cap);
            let projected = projected_expansion_profit(&signal, reinvest, result);
            // Scenario loan spread over the local discount window.
            let annual_rate_bp = expansion_rate_bp(&rates, &plant.polity);
            let site = self.private_credit().sites.get(id);
            if site.map_or(plant.daily_capacity, |s| s.peak_capacity) >= 1000 { continue; }
            if let Some(order) = held {
                if expansion_principal(order.cap, cash, signal.working_reserve, projected, annual_rate_bp) != Some(0)
                    || site.is_some_and(|s| s.equipment_value > crate::formal_ledger::MAX_AMOUNT - order.cap) {
                    continue;
                }
                keep.insert(id.clone());
            }
            let price = match self.industrial_machine_quote(&plant.polity, &signal.center, held, can_install, None) {
                MachineSource::Local(price) => price,
                MachineSource::Import(order) => {
                    direct_imports.push((id.clone(), order));
                    continue;
                }
                MachineSource::Unavailable => {
                    if operator == *id {
                        if let Some((key, cap)) = self.new_machine_limit(id, day, &firm, &signal,
                            cash, projected, annual_rate_bp) {
                            self.ledger.reserve(&key, &account, cap)?;
                        }
                    }
                    continue;
                }
            };
            let Some(principal) = expansion_principal(price, cash, signal.working_reserve, projected, annual_rate_bp) else {
                continue;
            };
            if principal > 0 && (reinvest || self.private_credit().banks.is_empty()) {
                continue;
            }
            candidates.push((
                self.iron_priority(&signal.center, &plant.recipe, plant.batch_scale(), crisis.wage_bp(plant.district_id)),
                signal.gap * (1. + signal.premium) * projected / price as f64,
                id.clone(),
                plant.polity.clone(),
                signal.center,
                price,
                principal,
                annual_rate_bp,
                signal.working_reserve,
            ));
        }
        for (org, order) in &pending {
            if !keep.contains(org) { self.ledger.release(&order.hold, order.cap)?; }
        }
        let mut imported = BTreeSet::new();
        for (org, order) in direct_imports {
            if self.import_reserved_machine(&org, order)? { imported.insert(org); }
        }
        for (plant, shortfall, recovery) in distressed {
            self.resolve_private_distress(&plant, shortfall, recovery)?;
        }
        // Allocate existing bank funds to the most valuable feasible proposals first.
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
        let mut banks = BTreeMap::<String, Vec<String>>::new();
        for bank in self
            .private_credit()
            .banks()
            .filter(|b| b.status == BankStatus::Operating)
        {
            if let Some(org) = self.organization(&bank.organization) {
                banks.entry(org.unit.clone()).or_default().push(org.id.clone());
            }
        }
        let mut unavailable = self.private_credit().unavailable_industrial_operators(day);
        unavailable.extend(imported);
        for (_, _, target, unit, center, price, principal, annual_rate_bp, working_reserve) in candidates {
            let Ok(plant) = self.credit_plant(&target) else { continue };
            let Some((borrower, payer, account)) = self.industrial_principal(plant) else { continue };
            if unavailable.contains(&borrower) || self.has_owned_equipment(&target) { continue; }
            let held = pending.get(&target);
            if held.is_some() && (borrower != target || payer != plant.firm() || account != plant.account()
                || principal != 0) { continue; }
            // Earlier purchases can exhaust either the shelf or its parent ledger.
            // Requote before taking any loan, spending the hold, or withdrawing goods.
            let invoice = match self.industrial_machine_quote(&unit, &center, held, self.can_expand_industrial_line(plant), Some(price)) {
                MachineSource::Local(invoice) => invoice,
                MachineSource::Import(order) => {
                    if self.import_reserved_machine(&target, order)? { unavailable.insert(borrower); }
                    continue;
                }
                MachineSource::Unavailable => continue,
            };
            let held_cash = held.map_or(0, |r| r.cap);
            let available = self.ledger.default_account(&payer).map_or(0, |b| b.available);
            // Ranked proposals are snapshots. A sibling plant may already
            // have spent this operator's funds or drawn its credit line.
            if held_cash == 0 && self.allocation_room(&borrower) == 0
                || i128::from(invoice) + i128::from(working_reserve) > i128::from(available) + i128::from(held_cash) + i128::from(principal)
            { continue; }
            let site = self.private_credit().sites.get(&target);
            if site.map_or(plant.daily_capacity, |s| s.peak_capacity) >= 1000
                || site.is_some_and(|s| s.equipment_value > crate::formal_ledger::MAX_AMOUNT - invoice)
            {
                continue;
            }
            let key = format!("ai_{}_{}", target.trim_start_matches("organization:"), day);
            if principal == 0 {
                if let Some(order) = pending.get(&target) {
                    self.fill_machine_order(&machine_id(&target, order.placed), &target, Some(&order.hold))?;
                } else {
                    self.expand_at_operated_site(&format!("machine:{key}"), &borrower, &target)?;
                }
                unavailable.insert(borrower);
                continue;
            }
            let mut offers = banks.get(&unit).into_iter().flatten()
                .map(|id| (annual_rate_bp, id)).collect::<Vec<_>>();
            // A surplus bank may place cash abroad only across an open
            // route and when the rate gap covers the extra 1% risk spread.
            if let Some(&domestic) = rates.get(&unit) {
                let policy = self.trade_policy();
                for (origin, lenders) in &banks {
                    let Some(&rate) = rates.get(origin) else { continue };
                    if rate >= 500 || rate + 100 >= domestic { continue; }
                    let Some(from) = self.transport.network().area_node(origin) else { continue };
                    let Some(to) = center.strip_prefix("market:center:")
                        .or_else(|| self.transport.network().area_node(&unit)) else { continue };
                    let Some(modes) = policy.modes(origin, &unit, Some(&[from.to_owned(), to.to_owned()])) else { continue };
                    let (Some(a), Some(b)) = (self.transport.freight_station(from), self.transport.freight_station(to)) else { continue };
                    if a != b && self.transport.freight_rates_from(a, b, modes, false)[a].is_none() { continue; }
                    offers.extend(lenders.iter().map(|id| ((rate + 400) as u16, id)));
                }
            }
            offers.sort();
            for (annual_rate_bp, lender) in offers {
                let order = LoanOrder {
                    id: key.clone(),
                    lender: lender.clone(),
                    borrower: borrower.clone(),
                    principal,
                    annual_rate_bp,
                    period_days: REVIEW_DAYS as u32,
                    periods: 4,
                    purpose: LoanPurpose::Expansion,
                };
                if self.request_site_loan(order, Some(&target)).is_ok() {
                    self.invest_at_operated_site(&format!("machine:{key}"), &key, &target, "machinery", 1000)?;
                    unavailable.insert(borrower.clone());
                    break;
                }
            }
        }
        Ok(())
    }
}


fn machine_id(org: &str, day: i64) -> String {
    format!("machine:ai_{}_{}", org.trim_start_matches("organization:"), day)
}

fn projected_expansion_profit(signal: &Opportunity, reinvest: bool, result: i128) -> f64 {
    if reinvest { signal.expansion_margin * 0.5 }
    else { signal.expansion_margin.min(result as f64 / REVIEW_DAYS as f64) }
}

fn expansion_rate_bp(rates: &BTreeMap<String, i64>, polity: &str) -> u16 {
    (rates.get(polity).copied().unwrap_or(500) + 300) as u16
}

/// Four equal principal installments. Keep operating funds liquid and require both
/// trailing earnings and the marginal batch to cover the first payment with headroom.
fn expansion_principal(price: i64, cash: i64, reserve: i64, daily_profit: f64, annual_rate_bp: u16) -> Option<i64> {
    if cash <= reserve { return None; }
    let contribution = (cash - reserve).max(0).min(cash / 2);
    let principal = (price - contribution).max(0);
    let rate = f64::from(annual_rate_bp) / 10_000.;
    let service = principal as f64 * (0.25 + rate * REVIEW_DAYS as f64 / 365.);
    let affordable = daily_profit * 365. > 2. * rate * price as f64
        && daily_profit * REVIEW_DAYS as f64 >= 1.5 * service
        && (cash + principal - price) as f64 >= service;
    affordable.then_some(principal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::asset_depreciation::UPKEEP;
    use crate::formal_clock::MINUTES_PER_DAY;
    use crate::{formal_bootstrap::WorldBootstrap, formal_save::{read_native_slot, write_native_slot}};
    use serde_json::json;

    fn advance_day(world: &mut InitialWorld) {
        let day = world.clock.current_day();
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        assert_eq!(world.clock.current_day(), day + 1);
        let (cash, base) = world.ledger.cash_conservation();
        assert_eq!(cash - base, 0, "day {}", day + 1);
    }

    const BUYER: &str = "firm:mitsubishi_goshi";

    // Use a scheduled service with room for the whole machine. The ordinary
    // purchase quote below still prices and reserves the actual consignment.
    fn machine_supplier(world: &mut InitialWorld, destination: &str) -> String {
        let now = world.clock.snapshot().total_minutes;
        let unit = &world.macro_economy.local[destination].unit;
        let to = destination.strip_prefix("market:center:")
            .or_else(|| world.transport.network().area_node(unit)).unwrap().to_owned();
        let policy = world.trade_policy();
        let load = world.macro_economy.freight_mass("machinery").unwrap().slots_milli(1000).unwrap();
        let mut services = Vec::new();
        for (id, node) in &world.macro_economy.local {
            if node.unit == *unit { continue; }
            let Some(from) = id.strip_prefix("market:center:")
                .or_else(|| world.transport.network().area_node(&node.unit)).map(str::to_owned)
                else { continue };
            let Some(modes) = policy.modes(&node.unit, unit, Some(&[from.clone(), to.clone()])) else { continue };
            let Some(route) = world.transport.bulk_route_for_load(&from, &to, modes, load) else { continue };
            let Ok(plan) = world.transport.quote_bulk(&route, load, now, now + MINUTES_PER_DAY - 1)
                else { continue };
            if plan.arrival_minute() < 84 * MINUTES_PER_DAY && plan.fare_centimes() > 0
                && world.market_unit_at(&plan.route().from) == Some(node.unit.as_str()) {
                services.push((plan.fare_centimes(), id.clone()));
            }
        }
        services.into_iter().min().expect("foreign freight service before day 84").1
    }


    // Enter at the funded-order boundary. Leave price selection, freight
    // reservation, payment, delivery and installation to the simulation.
    fn dispatch_machine(world: &mut InitialWorld) -> u64 {
        world.enterprises.set_operating(BUYER, true);
        let plant = world.enterprise_opening.industry[BUYER].clone();
        let org = plant.organization();
        let destination = world.credit_center(&plant).unwrap();
        let source = machine_supplier(world, &destination);
        let now = world.clock.snapshot().total_minutes;
        let before = world.ledger.cash_conservation();
        let cap = 20_000;
        let payer = world.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
            .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
        world.ledger.transfer("fixture:capital", &payer, &plant.account(), cap, now, "goods", BUYER).unwrap();
        let hold = format!("machine-order:56|{BUYER}|{destination}");
        world.ledger.reserve(&hold, &plant.account(), cap).unwrap();
        let node = &world.macro_economy.local[&source];
        let stock = 2. + (10. * node.goods["machinery"].demanded.max(node.funded_daily_orders("machinery"))).ceil();
        world.macro_economy.set_test_local_inventory(&source, "machinery", stock);
        world.macro_economy.local.get_mut(&source).unwrap().goods.get_mut("machinery").unwrap().set_price(800.);
        let quote = world.quote_equipment_import(&destination, cap).unwrap().expect("routable machine");
        assert_eq!(quote.source, source);
        assert_eq!(quote.plan.load_units(), world.macro_economy.freight_mass("machinery").unwrap().slots_milli(1000).unwrap());
        assert!(quote.plan.fare_centimes() > 0);
        assert_eq!(quote.total, quote.value + quote.duty + quote.plan.fare_centimes());
        println!("firm={BUYER} source={source} destination={destination} cost={} freight={} duty={}",
            quote.value, quote.plan.fare_centimes(), quote.duty);
        assert!(quote.plan.arrival_minute() < 84 * MINUTES_PER_DAY);
        let total = quote.total;
        let cash = world.ledger.default_account(BUYER).unwrap().cash;
        let lot = world.dispatch_owned_equipment(&org, &hold, quote).unwrap();
        assert!(world.has_owned_equipment(&org));
        assert!(!world.private_credit().investments.contains_key(&format!("equipment-import:{lot}")));
        assert_eq!(world.ledger.default_account(BUYER).unwrap().cash, cash - total);
        assert_eq!(world.macro_economy.local[&source].goods["machinery"].inventory, stock - 1.);
        assert_eq!(world.ledger.cash_conservation(), before);
        lot
    }

    fn replay_investment(world: &mut InitialWorld) {
        assert_eq!(world.clock.current_day(), 54);
        for _ in 55..=56 { advance_day(world); }
        let lot = dispatch_machine(world);
        for _ in 57..=84 { advance_day(world); }
        let key = format!("equipment-import:{lot}");
        let investment = &world.private_credit().investments[&key];
        assert_eq!(investment.organization, world.enterprise_opening.industry[BUYER].organization());
        assert!(investment.minute > 56 * MINUTES_PER_DAY);
        assert!(world.assert_test_equipment_investment_receipts(54 * MINUTES_PER_DAY)
            .iter().any(|(_, firm, amount)| firm == BUYER && *amount == investment.amount));
    }

    #[test]
    #[ignore = "natural opening observation, no guaranteed machinery order"]
    fn observe_japanese_reinvestment() {
        let mut world = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
        for _ in 1..=84 { advance_day(&mut world); }
        investment_receipts(&world);
    }

    fn investment_receipts(world: &InitialWorld) -> BTreeMap<String, (usize, i64)> {
        let mut totals = BTreeMap::<String, (usize, i64)>::new();
        for (firm, plant) in &world.enterprise_opening.industry {
            let seller = &world.macro_economy.markets()[&plant.polity].id;
            for r in world.ledger.personal_receipts(firm).take_while(|r| r.minute > 54 * MINUTES_PER_DAY) {
                let good = if r.id.starts_with("upkeep:") { r.reference }
                    else if r.id.starts_with("private_credit:investment:machine:ai_") { "machinery" }
                    else { continue };
                assert!(!r.incoming);
                assert!(world.ledger.has_payment(r.id, &plant.account(), &format!("account:market_receipts:{seller}"),
                    r.amount, r.kind, r.reference));
                let row = totals.entry(good.to_owned()).or_default();
                row.0 += 1;
                row.1 += r.amount;
                println!("{} {} {} {}", r.minute / MINUTES_PER_DAY, firm, good, r.amount);
            }
        }
        // A privately imported machine is paid against its actual source market,
        // not the plant's local market. Count it only after validated installation.
        let imported = world.assert_test_equipment_investment_receipts(54 * MINUTES_PER_DAY);
        for (day, firm, amount) in imported {
            let row = totals.entry("machinery".to_owned()).or_default();
            row.0 += 1;
            row.1 += amount;
            println!("{day} {firm} machinery {amount} (paid import, installed)");
        }
        println!("days 55..84 {totals:?}");
        totals
    }

    #[test]
    fn industrial_reinvestment_thirty_days_and_cold_replay() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        // First double-window review falls on day 56.
        for _ in 0..54 { advance_day(&mut world); }
        let path = std::env::temp_dir().join(format!("wwo-upkeep-{}.json", std::process::id()));
        write_native_slot(&path, &world).unwrap();
        replay_investment(&mut world);
        let totals = investment_receipts(&world);
        assert!(UPKEEP.iter().any(|(good, _)| totals.contains_key(*good)));
        assert!(totals.contains_key("machinery"));

        // Compare complete native saves without holding two large JSON trees.
        let end = path.with_extension("final.json");
        write_native_slot(&end, &world).unwrap();
        drop(world);
        let expected = std::fs::read(&end).unwrap();
        std::fs::remove_file(&end).unwrap();
        let mut resumed = read_native_slot(&path, &bootstrap).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(resumed.clock.current_day(), 54);
        let (cash, base) = resumed.ledger.cash_conservation();
        assert_eq!(cash, base);
        replay_investment(&mut resumed);
        write_native_slot(&end, &resumed).unwrap();
        let actual = std::fs::read(&end).unwrap();
        std::fs::remove_file(end).unwrap();
        assert!(expected == actual, "day 84 native saves differ after cold replay");
        println!("day 84 native saves identical ({} bytes)", actual.len());
    }

    #[test]
    fn p73b_machine_limit_is_one_own_cash_hold_until_actual_delivery() {
        use crate::formal_ledger::Ledger;
        let mut world = WorldBootstrap::load().unwrap().create("empire_of_japan").unwrap();
        let firm = "firm:carnegie_steel";
        let plant = world.enterprise_opening.industry[firm].clone();
        let org = plant.organization();
        let center = world.credit_center(&plant).unwrap();
        let seller = world.macro_economy.markets()[&plant.polity].id.clone();
        let batch = Batch { plants: vec![org.clone()], ..Default::default() };
        for good in ["coal", "pig_iron", "lumber"] {
            world.macro_economy.set_test_local_inventory(&center, good, 1000.);
        }
        for good in ["steel", "machinery"] {
            world.macro_economy.set_test_local_inventory(&center, good, 0.);
        }
        // Actual wholesale payments in both windows, not a synthetic profit flag.
        for (prior, price) in [(0, 15_000.), (2, 5_000.)] {
            world.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY).unwrap();
            let bill = (2. * plant.outputs["steel"] as f64 * price / 1000.).ceil() as i64;
            world.prepay_test_order(firm, &center, "steel", bill);
            let node = world.macro_economy.local.get_mut(&center).unwrap();
            node.goods.get_mut("steel").unwrap().set_price(price);
            node.set_test_factory_order("steel", 100.);
            let made = world.macro_economy.process_industrial_materials(&plant, &center, prior, 2,
                plant.workers_per_batch, &mut world.ledger, world.clock.snapshot().total_minutes).unwrap();
            assert_eq!(made, 2);
        }
        world.enterprises.industry_batches.as_mut().unwrap().insert(firm.into(), 4);
        let account = plant.account();
        let cash = world.ledger.default_account(firm).unwrap().available;
        let original = world.ledger.cash_conservation();
        let proceeds = world.ledger.market_cash(&seller);
        world.ledger.reserve("test:earmarked", &account, cash - 1).unwrap();
        world.review_industrial_capital(&batch).unwrap();
        assert_eq!(world.ledger.machine_holds().count(), 0);
        world.ledger.release("test:earmarked", cash - 1).unwrap();
        world.review_industrial_capital(&batch).unwrap();
        let pending = world.machine_orders().unwrap();
        assert_eq!(pending.len(), 1);
        let request = &pending[&org];
        let cap = request.cap;
        let key = request.hold.as_str();
        let id = machine_id(&org, request.placed);
        assert!(cap > 0 && cap <= cash / 2);
        assert_eq!(world.ledger.default_account(firm).unwrap().available, cash - cap);
        let owner = world.ledger.default_account(firm).unwrap();
        assert_eq!(world.ledger.account_holds(&owner).collect::<Vec<_>>(), [(key, cap)]);
        assert_eq!(world.ledger.market_cash(&seller), proceeds);
        assert!(world.private_credit().investments.is_empty());
        let installed = |world: &InitialWorld| world.private_credit().sites.get(&org)
            .map_or(plant.daily_capacity, |s| s.daily_capacity);
        assert_eq!(installed(&world), plant.daily_capacity);
        let snapshot = world.ledger.snapshot();
        world.review_industrial_capital(&batch).unwrap();
        assert_eq!(world.ledger.snapshot(), snapshot, "a repeat enlarged the order");
        assert!(world.fill_machine_order(&id, &org, Some(key)).is_err());
        assert_eq!(world.ledger.snapshot(), snapshot, "no delivery may release cash");
        world.ledger = Ledger::restore(&snapshot, true).unwrap();
        world.validate_machine_orders().unwrap();
        assert_eq!(world.ledger.snapshot(), snapshot);
        assert!(!world.machine_order_matches("another", &center, key, &id).unwrap());
        assert!(!world.machine_order_matches(&org, "another", key, &id).unwrap());
        let other = world.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
            .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
        world.ledger.release(key, cap).unwrap();
        world.ledger.reserve(key, &other, cap).unwrap();
        assert!(world.validate_machine_orders().is_err(), "wrong owner's hold loaded");
        world.ledger = Ledger::restore(&snapshot, true).unwrap();
        let bids = world.macro_economy.capital_bids(&world.ledger);
        assert_eq!(bids[&center], 1.);
        let paired = (center.clone(), "machinery".to_owned());
        let before = world.macro_economy.commissioning_shortfall(&center, "machinery");
        world.macro_economy.offer_machine_work(bids.clone(), &BTreeMap::from([(paired.clone(), 1.)]));
        assert_eq!(before, world.macro_economy.commissioning_shortfall(&center, "machinery"));
        world.macro_economy.offer_machine_work(bids.clone(), &BTreeMap::from([(paired, 0.4)]));
        assert!((world.macro_economy.commissioning_shortfall(&center, "machinery") - before - 0.6).abs() < 1e-9);
        // A hold earmarks cash only: a third party can still buy the same
        // partial stock at the same quote before and after cancellation.
        world.macro_economy.set_test_local_inventory(&center, "machinery", 0.5);
        let quote = world.macro_economy.credit_spot_quote(&plant.polity, &center, "machinery", 500).unwrap();
        assert!(world.fill_machine_order(&id, &org, Some(key)).is_err());
        assert_eq!(world.ledger.snapshot(), snapshot);
        assert_eq!(installed(&world), plant.daily_capacity);
        // A closed line cancels instead of requesting a restart or drawing a loan.
        world.enterprises.set_operating(firm, false);
        world.review_industrial_capital(&Batch::default()).unwrap();
        assert_eq!(world.ledger.default_account(firm).unwrap().available, cash);
        assert_eq!(world.ledger.machine_holds().count(), 0);
        let minute = world.clock.snapshot().total_minutes;
        let receipt = Ledger::market_account_id(&seller);
        let sold = world.macro_economy.credit_purchase(&plant.polity, &center, "machinery", 500,
            |amount| world.ledger.transfer("test:other", &other, &receipt, amount,
                minute, "goods", "machinery")).unwrap();
        assert_eq!(sold, quote);
        assert_eq!(world.ledger.market_cash(&seller), proceeds + sold.1);
        assert_eq!(world.ledger.default_account(firm).unwrap().available, cash);
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, 0.);
        let proceeds = world.ledger.market_cash(&seller);
        world.enterprises.set_operating(firm, true);
        world.review_industrial_capital(&batch).unwrap();
        assert_eq!(world.ledger.machine_holds().count(), 1);
        assert_eq!(installed(&world), plant.daily_capacity);
        let snapshot = world.ledger.snapshot();
        let clock = world.clock;
        world.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY).unwrap();
        assert!(world.validate_machine_orders().is_err(), "expired hold loaded");
        world.review_industrial_capital(&Batch::default()).unwrap();
        assert_eq!(world.ledger.default_account(firm).unwrap().available, cash);
        assert_eq!(world.ledger.machine_holds().count(), 0);
        world.clock = clock;
        world.ledger = Ledger::restore(&snapshot, true).unwrap();
        world.macro_economy.set_test_local_inventory(&center, "machinery", 1.);
        let ask = world.macro_economy.machine_limit_price(&center);
        assert!(ask > 0 && ask <= cap);
        world.review_industrial_capital(&Batch::default()).unwrap();
        assert_eq!(world.ledger.machine_holds().count(), 0);
        assert_eq!(world.ledger.default_account(firm).unwrap().available, cash - ask);
        let owner = world.ledger.default_account(firm).unwrap();
        assert!(world.ledger.account_holds(&owner).next().is_none());
        assert_eq!(world.ledger.market_cash(&seller), proceeds + ask);
        assert_eq!(world.macro_economy.local[&center].goods["machinery"].inventory, 0.);
        assert_eq!(world.private_credit().sites[&org].daily_capacity, plant.daily_capacity + 1);
        assert_eq!(world.private_credit().investments[&id].amount, ask);
        assert_eq!(world.ledger.cash_conservation(), original);
        assert!(world.ledger.has_payment_batch(key));
        let done = world.ledger.snapshot();
        world.fill_machine_order(&id, &org, Some(key)).unwrap();
        assert_eq!(world.ledger.snapshot(), done);
        assert_eq!(Ledger::restore(&done, true).unwrap().snapshot(), done);
    }

    #[test]
    fn expansion_requires_realized_profits_and_never_bills_two_shifts_for_upkeep() {
        let bootstrap = WorldBootstrap::load().unwrap();
        for case in ["loss", "reserved", "funded"] {
            let mut world = bootstrap.create("empire_of_japan").unwrap();
            let firm = "firm:carnegie_steel";
            let plant = world.enterprise_opening.industry[firm].clone();
            let center = world.credit_center(&plant).unwrap();
            let seller = world.macro_economy.markets()[&plant.polity].id.clone();
            let batch = Batch { plants: vec![plant.organization()], ..Default::default() };
            for good in ["coal", "pig_iron", "lumber", "steel", "machinery"] {
                world.macro_economy.set_test_local_inventory(&center, good, 1000.);
            }
            // Two actual wholesale settlements. Keep the same profitable
            // forward quote in all three cases to isolate cash and history.
            for (prior, price) in [(0, 15_000.), (2, 5_000.)] {
                world.clock.advance_minutes(REVIEW_DAYS * MINUTES_PER_DAY).unwrap();
                let bill = (2. * plant.outputs["steel"] as f64 * price / 1000.).ceil() as i64;
                world.prepay_test_order(firm, &center, "steel", bill);
                let node = world.macro_economy.local.get_mut(&center).unwrap();
                node.goods.get_mut("steel").unwrap().set_price(price);
                node.set_test_factory_order("steel", 100.);
                let made = world.macro_economy.process_industrial_materials(&plant, &center, prior, 2,
                    plant.workers_per_batch, &mut world.ledger, world.clock.snapshot().total_minutes).unwrap();
                assert_eq!(made, 2);
            }
            world.enterprises.industry_batches.as_mut().unwrap().insert(firm.into(), 4);
            let account = plant.account();
            let cash = world.ledger.default_account(firm).unwrap().available;
            if case == "reserved" {
                world.ledger.reserve("test:hold", &account, cash - 1).unwrap();
            }
            if case == "loss" {
                let to = format!("account:market_receipts:{seller}");
                world.macro_economy.local.get_mut(&center).unwrap().goods.get_mut("pig_iron").unwrap().set_price(240.);
                world.macro_economy.credit_purchase(&plant.polity, &center, "pig_iron", 400_000, |amount| {
                    world.ledger.transfer("test:materials", &account, &to, amount,
                        world.clock.snapshot().total_minutes, "goods", "pig_iron")
                }).unwrap();
            }
            // Under net commissioning the 1,000 tonnes on the shelf
            // already cover the 100-tonne bid. A profitable quotation
            // alone must not warrant expansion. Actually clear the stock
            // from an existing buyer's wallet before the forward review.
            assert_eq!(world.macro_economy.commissioning_shortfall(&center, "steel"), 0.);
            let buyer = world.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
                .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
            let before_sale = world.ledger.cash_conservation();
            let receipt = format!("account:market_receipts:{seller}");
            let minute = world.clock.snapshot().total_minutes;
            let (_, paid) = world.macro_economy.credit_purchase(&plant.polity, &center, "steel",
                1_000_000, |amount| world.ledger.transfer("test:shelf", &buyer, &receipt, amount,
                    minute, "goods", "steel")).unwrap();
            assert!(paid > 0);
            assert_eq!(world.ledger.cash_conservation(), before_sale);
            assert_eq!(world.macro_economy.local[&center].goods["steel"].inventory, 0.);
            let signal = world.industrial_opportunity(&plant, &world.dynamic_crises.industry_effects(56)).unwrap();
            assert!(signal.gap > 0. && signal.feasible && signal.margin > 0.);
            assert_eq!(world.ledger.operating_result(&account, 29) < 0, case == "loss");
            let before = world.ledger.default_account(firm).unwrap().available;
            let receipts = world.ledger.market_cash(&seller);
            let stock = world.macro_economy.local[&center].goods.clone();
            let conservation = world.ledger.cash_conservation();
            world.review_industrial_capital(&batch).unwrap();
            let after = world.ledger.default_account(firm).unwrap().available;
            assert_eq!(conservation.0, conservation.1);
            assert_eq!(world.ledger.cash_conservation(), conservation);
            assert_eq!(world.ledger.market_cash(&seller) - receipts, before - after);
            assert_eq!(world.private_credit().loans().count(), 0);
            let funded = case == "funded";
            assert_eq!(world.private_credit().investments.len(), usize::from(funded));
            let mut paid = 0;
            for (good, quantity) in UPKEEP.map(|(g, q)| (g, q * plant.daily_capacity))
                .into_iter().chain([("machinery", 1000)]) {
                let delta = stock[good].inventory - world.macro_economy.local[&center].goods[good].inventory;
                let purchased = funded && good == "machinery";
                let expected = if purchased { quantity as f64 / 1000. } else { 0. };
                assert!((delta - expected).abs() < 1e-9, "{case} {good}");
                let id = if good == "machinery" { "private_credit:investment:machine:ai_carnegie_steel_56".into() }
                    else { format!("upkeep:{firm}:56:{good}") };
                let payment = world.ledger.payment(&id);
                assert_eq!(payment.is_some(), purchased, "{case} {good}");
                paid += payment.map_or(0, |r| r.amount);
            }
            assert_eq!(before - after, paid);
            if funded {
                assert!(paid > 0 && after >= signal.working_reserve);
                assert_eq!(world.private_credit().sites[&plant.organization()].daily_capacity, plant.daily_capacity + 1);
                println!("controlled settlement: firm {before} -> {after}, seller {receipts} -> {}, paid {paid}",
                    world.ledger.market_cash(&seller));
            } else {
                assert_eq!(after, before);
            }
        }
    }

    #[test]
    fn a_ten_batch_factory_restarts_with_one_batch_of_inputs_without_expanding() {
        let mut bootstrap = WorldBootstrap::load().unwrap();
        let firm = "firm:carnegie_steel";
        let owner = "organization:carnegie_steel";
        let opening = Arc::get_mut(&mut bootstrap.enterprise_opening).unwrap();
        let mut plant = serde_json::to_value(&opening.industry[firm]).unwrap();
        plant["daily_capacity"] = json!(10);
        plant["opening_stock_milli"] = json!({});
        opening.industry.insert(firm.into(), serde_json::from_value(plant).unwrap());
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        world.clock.advance_minutes(28 * MINUTES_PER_DAY).unwrap();
        let plant = world.enterprise_opening.industry[firm].clone();
        let center = world.credit_center(&plant).unwrap();
        // The installed steel line takes pig iron, coke and limestone.
        // Only the last tonne of flux should constrain its first heat.
        world.macro_economy.set_test_local_inventory(&center, "pig_iron", 88.);
        world.macro_economy.set_test_local_inventory(&center, "coke", 22.);
        let node = world.macro_economy.local.get_mut(&center).unwrap();
        node.goods.get_mut("limestone").unwrap().set_price(1.);
        let output = node.goods.get_mut("steel").unwrap();
        output.inventory = 0.;
        output.produced = 0.;
        output.demanded = 100.;
        output.unmet = 100.;
        output.set_price(10_000.);
        node.set_test_factory_order("steel", 100.);
        let batch = Batch { plants: vec![owner.into()], ..Default::default() };
        let before = world.private_credit().investments.len();
        for (stock, should_restart) in [(0.999, false), (1., true)] {
            world.macro_economy.set_test_local_inventory(&center, "limestone", stock);
            world.enterprises.set_operating(firm, false);
            let signal = world.industrial_opportunity(&plant, &world.dynamic_crises.industry_effects(world.clock.current_day())).unwrap();
            assert!(signal.margin > 0. && signal.gap > 0.);
            assert_eq!(signal.can_restart, should_restart);
            assert!(!signal.feasible, "one batch cannot justify an eleventh batch of capacity");
            world.review_industrial_capital(&batch).unwrap();
            assert_eq!(!world.enterprises.stopped.contains(firm), should_restart);
        }
        assert_eq!(world.enterprise_opening.industry[firm].daily_capacity, 10);
        assert_eq!(world.private_credit().investments.len(), before);
    }

    #[test]
    fn expansion_borrows_only_a_covered_shortfall_at_a_supported_return() {
        assert_eq!(expansion_principal(1000, 3000, 1000, 20., 800), Some(0));
        assert_eq!(expansion_principal(1000, 800, 500, 20., 800), Some(700));
        assert_eq!(expansion_principal(1000, 800, 500, 0.1, 800), None);
        assert_eq!(expansion_principal(1000, 800, 500, 5., 800), None);
        assert_eq!(expansion_principal(1000, 100, 500, 20., 800), None);
        assert_eq!(expansion_principal(1000, 500, 500, 50., 800), None);
    }
}
