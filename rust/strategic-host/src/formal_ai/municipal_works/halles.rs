//! One municipal daylight watch at Les Halles. No sale, private station
//! account, household connection, or street-light service credit.
use super::*;
use lamps::{CENTER, carbon::{PARIS, PARIS_POOL, halles::{Watch, HOURS, CREW, COAL_KG}}};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn halles_day_watch(&mut self, day: i64,
        local: &mut BTreeMap<String, LocalInputs>, hours: &mut BTreeMap<String, f64>,
        labor: &mut BTreeMap<String,(i64,i64,i64)>,
        crisis: &crate::formal_bootstrap::dynamic_crises::IndustryEffects) -> io::Result<()> {
        let Some(node) = self.macro_economy.local.get(CENTER).filter(|n| n.unit == "country_fra")
            else { return Ok(()) };
        let Some(city) = node.avenue_carbons.as_deref().filter(|b| !b.revoked && day > b.opened
            && b.halles.as_ref().is_some_and(|h| h.ready(day))) else { return Ok(()) };
        let owner = &city.owner;
        let Some(d) = AdminId::from_pixel(PARIS) else { return Ok(()) };
        if self.org_registry.allocation.stopped(owner, "services")
            || self.fiscal_district_owner(d) != Some(owner.as_str())
            || self.administration().get(d).is_none_or(|s| s.contested)
            || self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&d))
                .is_none_or(|(center,_)| center != CENTER) { return Ok(()); }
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
            .filter(|a| a.account_id == format!("account:treasury:{owner}")) else { return Ok(()) };
        let room = city.available(day).saturating_sub(committed)
            .min(self.discretionary_cash(owner)).min(treasury.available);
        if room <= 0 { return Ok(()); }
        let payer = treasury.account_id.to_owned();
        if crisis.strikes(d) { return Ok(()); }
        let turns = self.administrative_state.get(d)
            .and_then(|s| s.controlling_government_org_id.as_deref())
            .and_then(|g| self.enterprises.insurance.acts.get(g))
            .map_or(1, |law| law.act.watches(HOURS));
        // Use the same classified adult industrial roster as the other
        // stations, after injuries and ordinary shifts. No recruitment
        // from unclassified workers. Only relief headcount is multiplied.
        let Some((adults,_,_)) = labor.get_mut(PARIS_POOL) else { return Ok(()) };
        let Some(left) = hours.get_mut(CENTER) else { return Ok(()) };
        let Some(input) = local.get_mut(CENTER) else { return Ok(()) };
        let Some(district) = input.resources.district_budget(d) else { return Ok(()) };
        let work = (CREW * HOURS) as f64;
        if *adults < CREW * turns || *left < work || input.hours < work || *district < work
            || input.technology.industry_crisis < 0. { return Ok(()); }
        // Paris steam watch proxy, not a historical payroll. Six hands,
        // two skilled posts and one engineer, rated before rounding once.
        let wage = {
            let rate = self.macro_economy.pm_wages(CENTER, "thermal_power", crisis.wage_bp(d));
            let (Some(hand),Some(skill),Some(engineer)) = (rate("laborer", None),
                rate("skilled_worker", None), rate("skilled_worker", Some("engineering")))
                else { return Ok(()) };
            let milli = (6*i64::from(hand) + 2*i64::from(skill) + i64::from(engineer)) * HOURS;
            (milli + 999) / 1000
        };
        let unit = node.unit.clone();
        let market = self.macro_economy.markets()[&unit].id.clone();
        let Ok(coal) = self.macro_economy.construction_input_quote(&unit, CENTER, "coal", COAL_KG)
            else { return Ok(()) };
        let Ok(worker) = self.ledger.opening_class_account(CENTER, 0) else { return Ok(()) };
        let seller = Ledger::market_account_id(&market);
        if wage <= 0 || coal <= 0 || coal > room - wage || node.receipts_due > MAX_AMOUNT - coal
            || self.ledger.room_for_receipt(&worker).unwrap_or(0) < wage
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT) < coal { return Ok(()); }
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
        Ok(())
    }
}
