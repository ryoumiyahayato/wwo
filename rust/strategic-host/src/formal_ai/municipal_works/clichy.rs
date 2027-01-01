//! One Avenue de Clichy concession. Never modify TownWorks, its 32-lamp
//! blocks, their service dates, or the population attributed to them.
use super::*;
use lamps::{arcs::ArcService, carbon::{CarbonBook, Grant, Job, Posting, NANTERRE, PARIS}};
use lamps::carbon::inquiry::{self, FuelNeed, Inquiry};
use crate::formal_enterprise::IndustrialPlant;

const STATION: &str = "firm:paris_clichy_1890";

impl InitialWorld {
    fn nanterre_batches(&self, plant: &IndustrialPlant, day: i64) -> i64 {
        if self.economic_opening.industry_nanterre_watch() {
            self.macro_economy.nanterre_watch_batches(plant, day)
        } else { plant.shift_capacity() }
    }

    fn nanterre_plant(&self, plant: &IndustrialPlant) -> Option<IndustrialPlant> {
        use crate::formal_bootstrap::finance::private_credit::EnterpriseStatus;
        let site = self.private_credit().sites.get(&plant.organization());
        if site.is_some_and(|s| !matches!(s.status, EnterpriseStatus::Operating | EnterpriseStatus::Acquired)) {
            return None;
        }
        Some(plant.shift_stock(self.enterprises.material_stock(STATION), site))
    }

    // Territorial orders and actual lamp deliveries can intervene between
    // the missed workshop shift and the merchant's auction.
    pub(in crate::formal_bootstrap) fn nanterre_fuel(&self, day: i64) -> Option<FuelNeed> {
        if !self.economic_opening.industry_nanterre() { return None; }
        let node = self.macro_economy.local.get(lamps::CENTER)?;
        let ticket = node.power.as_ref().filter(|p| p.day == day)?
            .circuits.as_ref()?.carbon_inquiry.as_deref()?;
        let owner = &node.avenue_carbons.as_ref()?.owner;
        if self.economic_opening.industry_halles_grant()
            && !node.avenue_carbons.as_ref()?.permits_carbon() { return None; }
        if !self.avenue_authority(owner) { return None; }
        let line = self.enterprises.lines.get(STATION).filter(|l| l.plant.clichy_meter()
            && l.state.operating_id().is_some() && l.state.retrofit().is_none()
            && !self.enterprises.stopped.contains(STATION))?;
        let (operator, payer) = self.industrial_shift_principal(&line.plant)?;
        if self.credit_center(&line.plant).ok().as_deref() != Some(lamps::CENTER)
            || self.player_directs(&operator) && self.enterprises.stopped.contains(&payer)
            || self.org_registry.allocation.stopped(&operator, "production")
            || self.supply_mandate(&line.plant, &operator, lamps::CENTER).is_some() { return None; }
        let market = &self.macro_economy.markets().get(&node.unit)?.id;
        let plant = self.nanterre_plant(&line.plant)?;
        if self.economic_opening.industry_clichy_entry()
            && !self.macro_economy.clichy_dispatch(&plant, lamps::CENTER) { return None; }
        ticket.at_close(node, &plant, &self.ledger, market, day, self.discretionary_cash(owner),
            self.nanterre_batches(&plant, day))
    }

    fn avenue_authority(&self, owner: &str) -> bool {
        self.lighting_authority(owner, &[PARIS, NANTERRE])
    }

    fn lighting_authority(&self, owner: &str, districts: &[u16]) -> bool {
        if !self.economic_opening.industry_clichy_arcs()
            || self.org_registry.allocation.stopped(owner, "services") { return false; }
        let Some(book) = self.administrative_market_book.as_ref() else { return false };
        let Some(city) = book.nodes.get(lamps::CENTER).filter(|m| m.unit == "country_fra")
            else { return false };
        districts.iter().all(|&code| AdminId::from_pixel(code).is_some_and(|d| {
            book.districts.get(&d).is_some_and(|(center,_)| center == lamps::CENTER)
                && city.population.district_hours.get(&d).is_some_and(|&hours| hours > 0)
                && self.administration().get(d).is_some_and(|s| !s.contested)
                && self.fiscal_district_owner(d) == Some(owner)
                && (!self.economic_opening.industry_halles_grant() || self.jurisdiction_controller(d) == Some(owner))
        }))
    }

    // Called ONLY from the normal urban grant loop, after existing municipal
    // work has had first claim on the district share. No new budget request.
    pub(super) fn authorize_avenue(&mut self, owner: &str, d: AdminId, day: i64, grant: i64,
        cellar_only: bool) -> i64 {
        if grant <= 0 || Some(d) != AdminId::from_pixel(PARIS) { return 0; }
        let split = self.economic_opening.industry_halles_grant();
        let (grant, scope) = if !cellar_only && self.avenue_authority(owner) {
            (grant, split.then_some(Grant::Both))
        } else if split && self.lighting_authority(owner, &[PARIS]) {
            let Some((cap, scope)) = self.halles_only_limit(d, day) else { return 0 };
            let mut amount = grant.min(cap);
            if cellar_only {
                // The station can quote its own nine posts independently of
                // paid sector averages. No Nanterre work or arc order here.
                let Grant::Local { coal, wage } = scope else { return 0 };
                let Some(treasury) = self.ledger.default_account(owner)
                    .filter(|a| a.account_id == format!("account:treasury:{owner}")) else { return 0 };
                amount = amount.min(treasury.available).min(self.discretionary_cash(owner));
                if amount < coal.saturating_add(wage) { return 0; }
            }
            (amount, Some(scope))
        } else { return 0 };
        let Some(node) = self.macro_economy.local.get_mut(lamps::CENTER) else { return 0 };
        if let Some(book) = &mut node.avenue_carbons {
            if book.owner != owner || day - book.opened < REVIEW_DAYS { return 0; }
            book.authorize(owner, day, grant);
            book.scope = scope;
        } else {
            node.avenue_carbons = Some(Box::new(CarbonBook {
                scope,
                halles: self.economic_opening.industry_halles().then(Default::default),
                owner: owner.into(), opened: day, appropriation: grant, revoked: false,
                lot: vec![], prior: vec![], square: None,
            }));
        }
        grant
    }

    // Called once, before either of the two factory passes. Hours and
    // definite adult positions are shared with the ordinary plant roster.
    pub(in crate::formal_bootstrap) fn avenue_job(&mut self, day: i64,
        local: &mut BTreeMap<String,LocalInputs>, labor: &mut BTreeMap<String,(i64,i64,i64)>)
        -> io::Result<()> {
        self.clichy_job(day, local, labor, false)?;
        if self.economic_opening.industry_batignolles() {
            self.clichy_job(day, local, labor, true)?;
            // A definite carbon job for one destination may have spent
            // part of the other one's earlier provisional ceiling.
            let cash = self.macro_economy.local.get(lamps::CENTER)
                .and_then(|n| n.avenue_carbons.as_deref())
                .map_or(0, |b| self.discretionary_cash(&b.owner).min(b.available(day)));
            if let Some(c) = self.macro_economy.local.get_mut(lamps::CENTER)
                .and_then(|n| n.power.as_mut()).and_then(|p| p.circuits.as_mut()) {
                for order in c.avenue.iter_mut().chain(&mut c.square) {
                    order.ceiling_centimes = order.ceiling_centimes.min(cash);
                }
            }
        }
        Ok(())
    }

    fn clichy_job(&mut self, day: i64, local: &mut BTreeMap<String,LocalInputs>,
        labor: &mut BTreeMap<String,(i64,i64,i64)>, square: bool) -> io::Result<()> {
        let Some(node) = self.macro_economy.local.get(lamps::CENTER) else { return Ok(()) };
        let Some(book) = node.avenue_carbons.as_ref() else { return Ok(()) };
        let owner = book.owner.clone();
        if !self.avenue_authority(&owner) {
            // Losing Nanterre does not invalidate Paris's own lighting.
            // Only a fresh municipal review may restore cross-district use.
            let local_only = self.economic_opening.industry_halles_grant()
                && self.lighting_authority(&owner, &[PARIS]);
            let city = self.macro_economy.local.get_mut(lamps::CENTER).unwrap()
                .avenue_carbons.as_mut().unwrap();
            if !local_only { city.revoked = true; }
            else if matches!(city.scope, Some(Grant::Both)) && day - city.opened < REVIEW_DAYS {
                city.scope = Some(Grant::Interrupted { day });
            }
            return Ok(());
        }
        if !book.permits_carbon() { return Ok(()); }
        let next = if square {
            if book.square.is_none() && book.lot.len() < 4 { return Ok(()); }
            book.square.as_deref().map_or_else(||
                lamps::carbon::square::SquareLots::default().next(book, day), |s| s.next(book, day))
        } else { book.next(day) };
        let Some(job) = next else { return Ok(()) };
        let Some(district) = AdminId::from_pixel(job.district()) else { return Ok(()) };
        // A stopped kiln cannot request fuel. Rods already in Paris
        // still serve the local lamp crew under the original grant.
        if self.economic_opening.industry_lamp_watches()
            && self.dynamic_crises.industry_effects(day).strikes(district) {
            return Ok(());
        }
        let Some(line) = self.enterprises.lines.get(STATION).filter(|l| l.plant.clichy_meter()
            && l.state.operating_id().is_some() && l.state.retrofit().is_none()
            && !self.enterprises.stopped.contains(STATION)) else { return Ok(()) };
        let current;
        let plant = if self.economic_opening.industry_nanterre() {
            let Some(stock) = self.nanterre_plant(&line.plant) else { return Ok(()) };
            current = stock;
            &current
        } else { &line.plant };
        let entry = self.economic_opening.industry_clichy_entry();
        if (square || entry) && !self.macro_economy.clichy_dispatch(plant, lamps::CENTER) { return Ok(()); }
        let Some((operator, payer_firm)) = self.industrial_shift_principal(&line.plant)
            else { return Ok(()) };
        if self.credit_center(&line.plant).ok().as_deref() != Some(lamps::CENTER)
            || self.player_directs(&operator) && self.enterprises.stopped.contains(&payer_firm)
            || self.org_registry.allocation.stopped(&operator, "production")
            || self.supply_mandate(&line.plant, &operator, lamps::CENTER).is_some() { return Ok(()); }
        let Some(treasury) = self.ledger.default_account(&owner) else { return Ok(()) };
        let ceiling = book.available(day).min(treasury.available).min(self.discretionary_cash(&owner));
        if ceiling <= 0 || treasury.account_id != format!("account:treasury:{owner}") { return Ok(()); }
        let payer = treasury.account_id.to_owned();
        let minute = day * MINUTES_PER_DAY;
        let Some(wage) = lamps::wage_bill(node.industry_wage_sample(minute), job.hours())
            .filter(|b| b.paid_centimes <= ceiling) else { return Ok(()) };
        let Ok(worker) = self.ledger.opening_class_account(lamps::CENTER, 0) else { return Ok(()) };
        if self.ledger.room_for_receipt(&worker).unwrap_or(0) < wage.paid_centimes { return Ok(()); }
        let Some(input) = local.get_mut(lamps::CENTER) else { return Ok(()) };
        // Each of the three existing kiln watches spans eight hours. A
        // shorter legal day needs relief within each watch, not another
        // firing. Pay the original hours once, under the existing contract.
        let relief = self.economic_opening.industry_clichy_relief();
        let watches = |d, duration| {
            if !relief { return 1; }
            self.administrative_state.get(d)
                .and_then(|area| area.controlling_government_org_id.as_deref())
                .and_then(|government| self.enterprises.insurance.acts.get(government))
                .map_or(1, |law| law.act.watches(duration))
        };
        let staff = job.staff() * watches(district, i64::from(job.hours().min(8)));
        let Some(hours) = input.resources.district_budget(district) else { return Ok(()) };
        let Some((adults,_,_)) = labor.get_mut(job.pool()) else { return Ok(()) };
        let work = f64::from(job.hours());
        // The original watch alone can light either street. Do not require
        // unrelated extra bays to be staffed. Keep full residential protection
        // for the separate workshop and its material purchases.
        let light = entry && job == Job::Light;
        let batches = if light { plant.shift_capacity().min(plant.salin_first_batches()) }
            else { self.nanterre_batches(plant, day) };
        if light && batches <= 0 { return Ok(()); }
        let posts = plant.assigned_posts(batches, plant.workers_per_batch);
        // Hold room for the station's actual roster. The factory pass
        // alone assigns its skills and deducts the workers and hours.
        let station_staff = if job == Job::Light {
            posts * watches(plant.district_id, plant.shift_hours())
        } else { 0 };
        // The roster predates the industrial absence pass. Leave exactly
        // that pass's next-day absences untouched in the pool. Only the
        // definite workshop or maintenance staff come off this roster.
        let available = if self.economic_opening.industry_clichy_absence() {
            self.enterprise_opening.industry.values()
                .chain(self.enterprises.workshops.values().map(|w| &w.plant))
                .chain(self.enterprises.construction.registered_plants())
                .filter(|p| p.labor_pool == job.pool())
                .filter_map(|p| self.enterprises.insurance.sites.get(&p.firm()))
                .filter(|risk| risk.day.checked_add(1) == Some(day) && risk.absent_next > 0)
                .fold(*adults, |free, risk| free.saturating_sub(risk.absent_next).max(0))
        } else { *adults };
        let required = work + (posts * plant.shift_hours()) as f64;
        if work > *hours || input.hours < required || light && *hours < required
            || available < staff + station_staff { return Ok(()); }
        if job == Job::Light {
            if !lamps::arcs::evening_window(day, plant.shift_hours()) || ceiling <= wage.paid_centimes
                || entry && square && !lamps::batignolles::dark_request(day) {
                return Ok(());
            }
            let Some(circuits) = self.macro_economy.local.get_mut(lamps::CENTER)
                .and_then(|n| n.power.as_mut()).filter(|p| p.day == day && !p.released)
                .and_then(|p| p.circuits.as_mut()) else { return Ok(()) };
            let mut service = ArcService::authorized(day, &owner, ceiling, wage.paid_centimes);
            service.square = square;
            if square { circuits.square = Some(Box::new(service)); }
            else { circuits.avenue = Some(Box::new(service)); }
        } else {
            let unit = node.unit.clone();
            let market = self.macro_economy.markets()[&unit].id.clone();
            let seller = Ledger::market_account_id(&market);
            // A production job cannot remove the last coal of a residential
            // shift. Reserve its entire possible load before taking fuel.
            let lots = job.inputs();
            for &(good, qty) in lots {
                let protected = if self.economic_opening.industry_nanterre() {
                    inquiry::shelf_reserve(plant, good, batches)
                } else { plant.inputs.get(good).copied().unwrap_or(0) * plant.shift_capacity() };
                if self.macro_economy.construction_input_quote(&unit, lamps::CENTER, good,
                    protected + qty).is_err() {
                    if self.economic_opening.industry_nanterre() {
                        if let Some(ticket) = Inquiry::missed(node, plant, &self.ledger,
                            &market, day, square, job, wage.paid_centimes, ceiling, batches) {
                            if let Some(c) = self.macro_economy.local.get_mut(lamps::CENTER)
                                .and_then(|n| n.power.as_mut()).filter(|p| p.day == day)
                                .and_then(|p| p.circuits.as_mut()) {
                                c.carbon_inquiry.get_or_insert_with(|| Box::new(ticket));
                            }
                        }
                    }
                    return Ok(());
                }
            }
            let Some(goods) = lots.iter().map(|&(good,qty)| self.macro_economy
                .construction_input_quote(&unit, lamps::CENTER, good, qty).ok().filter(|&p| p > 0))
                .collect::<Option<Vec<_>>>() else { return Ok(()) };
            let amount = goods.iter().copied().fold(0_i64, i64::saturating_add);
            if amount > ceiling - wage.paid_centimes || node.receipts_due > MAX_AMOUNT - amount
                || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT) < amount { return Ok(()); }
            let key = if square { lamps::carbon::square::key(job, day) } else { job.key(day) };
            let wage_id = format!("{key}:pay");
            let ids: Vec<_> = lots.iter().map(|(g,_)| format!("{key}:{g}")).collect();
            let ledger = &mut self.ledger;
            self.macro_economy.purchase_construction_inputs(&unit, lamps::CENTER, lots, |prices| {
                let mut legs = vec![PaymentLeg { id: &wage_id, from: &payer, to: &worker,
                    amount: wage.paid_centimes, kind: "wage", reference: lamps::CENTER }];
                for (((good,_),id),&price) in lots.iter().zip(&ids).zip(prices) {
                    legs.push(PaymentLeg { id, from: &payer, to: &seller,
                        amount: price, kind: "goods", reference: good });
                }
                ledger.with_market_seller(&market, |l| l.batch_payment(&key, &legs, minute, &BTreeMap::new()))
            })?;
            let book = self.macro_economy.local.get_mut(lamps::CENTER).unwrap().avenue_carbons.as_mut().unwrap();
            let row = Posting { day, job, wage: wage.paid_centimes, goods, power: 0 };
            if square { book.square.get_or_insert_with(Default::default).post(row); }
            else { book.post(row); }
        }
        *hours -= work;
        input.hours -= work;
        *adults -= staff;
        Ok(())
    }
}
