//! One municipal daylight watch at Les Halles. No sale, private station
//! account, household connection, or street-light service credit.
use super::*;
use lamps::{CENTER, carbon::{PARIS, PARIS_POOL, halles::{Outcome, Reading, Watch, HOURS, CREW, COAL_KG}}};

impl InitialWorld {
    // Six hands, two skilled posts and one engineer. The same wage schedule
    // prices a proposed watch and the actual watch on its own work day.
    fn halles_pay(&self, bp: u16) -> Option<i64> {
        let rate = self.macro_economy.pm_wages(CENTER, "thermal_power", bp);
        let hand = rate("laborer", None)?;
        let skill = rate("skilled_worker", None)?;
        let engineer = rate("skilled_worker", Some("engineering"))?;
        let milli = (6*i64::from(hand) + 2*i64::from(skill) + i64::from(engineer)) * HOURS;
        Some((milli + 999) / 1000)
    }

    pub(super) fn halles_only_limit(&self, d: AdminId, day: i64) -> Option<(i64, lamps::carbon::Grant)> {
        let node = self.macro_economy.local.get(CENTER)?;
        let coal = self.macro_economy.construction_input_quote(&node.unit, CENTER, "coal", COAL_KG).ok()?;
        let wage = self.halles_pay(self.dynamic_crises.industry_effects(day).wage_bp(d))?;
        let previous = node.avenue_carbons.as_deref().and_then(|b| b.halles.as_deref());
        let ceiling = lamps::carbon::halles::local_limit(previous, day, coal, wage);
        (coal > 0 && wage > 0 && ceiling > 0).then_some((ceiling, lamps::carbon::Grant::Local { coal, wage }))
    }

    pub(in crate::formal_bootstrap) fn halles_day_watch(&mut self, day: i64,
        local: &mut BTreeMap<String, LocalInputs>, hours: &mut BTreeMap<String, f64>,
        labor: &mut BTreeMap<String,(i64,i64,i64)>,
        crisis: &crate::formal_bootstrap::dynamic_crises::IndustryEffects) -> io::Result<()> {
        let outcome = self.try_halles_watch(day, local, hours, labor, crisis)?;
        if self.economic_opening.industry_halles_load() {
            if let Some(c) = self.macro_economy.local.get_mut(CENTER).filter(|n| n.unit == "country_fra")
                .and_then(|n| n.power.as_mut()).filter(|p| p.day == day)
                .and_then(|p| p.circuits.as_mut()) {
                c.halles = Some(Box::new(Reading::new(outcome)));
            }
        }
        Ok(())
    }

    fn try_halles_watch(&mut self, day: i64,
        local: &mut BTreeMap<String, LocalInputs>, hours: &mut BTreeMap<String, f64>,
        labor: &mut BTreeMap<String,(i64,i64,i64)>,
        crisis: &crate::formal_bootstrap::dynamic_crises::IndustryEffects) -> io::Result<Outcome> {
        let Some(node) = self.macro_economy.local.get(CENTER).filter(|n| n.unit == "country_fra")
            else { return Ok(Outcome::Jurisdiction) };
        let Some(city) = node.avenue_carbons.as_deref() else { return Ok(Outcome::NoGrant) };
        let Some(h) = city.halles.as_ref() else { return Ok(Outcome::NoGrant) };
        if city.revoked { return Ok(Outcome::Revoked); }
        if day <= city.opened { return Ok(Outcome::BeforeGrant); }
        if day - city.opened >= REVIEW_DAYS { return Ok(Outcome::Expired); }
        if h.exhausted() { return Ok(Outcome::Exhausted); }
        if !h.ready(day) { return Ok(Outcome::AlreadyRan); }
        let owner = &city.owner;
        let Some(d) = AdminId::from_pixel(PARIS) else { return Ok(Outcome::Jurisdiction) };
        if self.org_registry.allocation.stopped(owner, "services") { return Ok(Outcome::Revoked); }
        if self.fiscal_district_owner(d) != Some(owner.as_str())
            || self.economic_opening.industry_halles_grant() && self.jurisdiction_controller(d) != Some(owner.as_str())
            || self.administration().get(d).is_none_or(|s| s.contested)
            || self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&d))
                .is_none_or(|(center,_)| center != CENTER) { return Ok(Outcome::Jurisdiction); }
        // The current watch precedes evening settlement. Accepted lamp
        // invoices have already reserved cash but are not yet in the book.
        let committed = node.power.as_ref().filter(|p| p.day == day)
            .and_then(|p| p.circuits.as_ref()).map_or(0, |c| {
                c.avenue.iter().chain(&c.square)
                    .filter(|a| a.status == "accepted" && !a.closed && a.owner == *owner)
                    .fold(0_i64, |n,a| n.saturating_add(a.quoted_centimes)
                        .saturating_add(a.maintenance_centimes))
            });
        let Some(treasury) = self.ledger.default_account(owner)
            .filter(|a| a.account_id == format!("account:treasury:{owner}")) else { return Ok(Outcome::Jurisdiction) };
        let budget = city.available(day).saturating_sub(committed);
        let cash = self.discretionary_cash(owner).min(treasury.available);
        if budget <= 0 { return Ok(Outcome::Budget); }
        if cash <= 0 { return Ok(Outcome::Cash); }
        let payer = treasury.account_id.to_owned();
        if crisis.strikes(d) { return Ok(Outcome::Stoppage); }
        let turns = self.administrative_state.get(d)
            .and_then(|s| s.controlling_government_org_id.as_deref())
            .and_then(|g| self.enterprises.insurance.acts.get(g))
            .map_or(1, |law| law.act.watches(HOURS));
        // Use the same classified adult industrial roster as the other
        // stations, after injuries and ordinary shifts. No recruitment
        // from unclassified workers. Only relief headcount is multiplied.
        let Some((adults,_,_)) = labor.get_mut(PARIS_POOL) else { return Ok(Outcome::Crew) };
        let Some(left) = hours.get_mut(CENTER) else { return Ok(Outcome::Hours) };
        let Some(input) = local.get_mut(CENTER) else { return Ok(Outcome::Hours) };
        let Some(district) = input.resources.district_budget(d) else { return Ok(Outcome::Hours) };
        let work = (CREW * HOURS) as f64;
        if *adults < CREW * turns { return Ok(Outcome::Crew); }
        if *left < work || input.hours < work || *district < work { return Ok(Outcome::Hours); }
        if input.technology.industry_crisis < 0. { return Ok(Outcome::Stoppage); }
        let Some(wage) = self.halles_pay(crisis.wage_bp(d)) else { return Ok(Outcome::Settlement) };
        let unit = node.unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let coal = match self.macro_economy.construction_input_quote(&unit, CENTER, "coal", COAL_KG) {
            Ok(price) => price,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(Outcome::Coal),
            Err(_) => return Ok(Outcome::Settlement),
        };
        let Ok(worker) = self.ledger.opening_class_account(CENTER, 0) else { return Ok(Outcome::Settlement) };
        let seller = Ledger::market_account_id(&market);
        if wage <= 0 || coal <= 0 { return Ok(Outcome::Settlement); }
        if coal > budget - wage { return Ok(Outcome::Budget); }
        if coal > cash - wage { return Ok(Outcome::Cash); }
        if node.receipts_due > MAX_AMOUNT - coal
            || self.ledger.room_for_receipt(&worker).unwrap_or(0) < wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT) < coal { return Ok(Outcome::Settlement); }
        let watch = Watch { grant: city.opened, day, turns, wage, coal };
        let key = watch.key();
        let pay = format!("{key}:pay");
        let fuel = format!("{key}:coal");
        let ledger = &mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&unit, CENTER, &[("coal", COAL_KG)], |prices| {
            let legs = [
                PaymentLeg { id: &pay, from: &payer, to: &worker, amount: wage, kind: "wage", reference: CENTER },
                PaymentLeg { id: &fuel, from: &payer, to: &seller, amount: prices[0], kind: "goods", reference: "coal" },
            ];
            ledger.with_market_seller(&market, |l| l.batch_payment(&key, &legs, day * MINUTES_PER_DAY,
                &BTreeMap::new()))
        })?;
        *left -= work;
        *district -= work;
        input.hours -= work;
        *adults -= CREW * turns;
        self.macro_economy.local.get_mut(CENTER).unwrap().avenue_carbons.as_mut().unwrap()
            .halles.as_mut().unwrap().rows.push(watch);
        Ok(Outcome::Ran)
    }
}
