//! Education is a prepaid local teaching service, not a literacy purchase.
use super::{BTreeMap, GameClock, InitialWorld, io};
use crate::{
    formal_clock::MINUTES_PER_DAY,
    formal_ledger::MAX_AMOUNT,
    formal_macro::LocalInputs,
    formal_population::development::{COURSE_DAYS, Course, SocialSignal},
};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn purchase_public_instruction(
        &mut self, center: &str, government: &str, budget: i64,
    ) -> io::Result<i64> {
        if budget <= 0 { return Ok(0); }
        let minute = self.clock.snapshot().total_minutes;
        let Some(book) = self.administrative_market_book.as_ref() else { return Ok(0); };
        let Some(node) = self.macro_economy.local.get(center).filter(|n| n.class_accounts.is_some())
            else { return Ok(0); };
        let shares = self.customs_shares(&node.unit, center.strip_prefix("market:center:"));
        // Do not pay another jurisdiction's households through a pooled account.
        if shares.len() != 1 || !shares.contains_key(&Some(government.to_owned())) { return Ok(0); }
        // Use observed paid local work as the available hourly alternative.
        let Some(hourly) = node.paid_sector_work(minute).into_iter().filter_map(|(rate, _)| rate).max().filter(|n| *n > 0)
            else { return Ok(0); };
        let teacher_pay = hourly.saturating_mul(COURSE_DAYS * 2);
        if teacher_pay <= 0 || teacher_pay > budget { return Ok(0); }
        let mut remaining = budget;
        let available_hours = (book.nodes[center].population.annual_civilian_labor_hours as f64 / 365.
            - node.worked_hours).max(0.).floor() as u64;
        let mut teachers_available = available_hours / 2;
        let mut courses = Vec::new();
        for (pool, loc) in book.pool_markets.iter().filter(|(_, loc)| loc.as_str() == center) {
            if self.population.instruction_busy(pool) || self.migration_reserved_at(pool) > 0
                || book.portions(pool, loc, 1).len() != 1 { continue; }
            let [learning, reading] = self.population.observed_literacy(pool);
            let people = self.population.resident_pool(pool).unwrap_or(0);
            let salaried = self.population.market_classes(pool, people)[2];
            // Assign limited part-time instruction to literate salaried
            // residents; no opening allocation of unobserved literacy.
            let literate_salaried = (u128::from(reading) * u128::from(salaried)
                / u128::from(people.max(1))) as u64;
            let instructors = (literate_salaried / 50).min(learning.div_ceil(24));
            let available = self.ledger.default_account(government).map_or(0, |a| a.available);
            let teachers = instructors.min(teachers_available).min((remaining.min(available) / teacher_pay) as u64);
            if teachers == 0 { continue; }
            let grads = learning.min(teachers * 24);
            let paid = teachers as i64 * teacher_pay;
            courses.push((pool.clone(), grads, paid));
            remaining -= paid;
            teachers_available -= teachers;
            if remaining < teacher_pay { break; }
        }
        let mut paid = 0;
        for (pool, graduates, paid_centimes) in courses {
            let wallet = self.ledger.household_wallets(center, minute)?[2];
            let treasury = self.ledger.default_account(government).map_or(0, |a| a.available);
            let node = self.macro_economy.local.get_mut(center).unwrap();
            let carry = node.class_accounts.unwrap()[2].closing_income.unwrap_or(0);
            if treasury < paid_centimes || wallet.cash > MAX_AMOUNT - paid_centimes
                || carry > MAX_AMOUNT - paid_centimes { continue; }
            self.ledger.pay_public_instruction(government, center, &pool, minute, paid_centimes)?;
            node.post_public_instruction(paid_centimes)?;
            self.population.enroll_instruction(&pool, Course {
                government: government.to_owned(), graduates, due: self.clock.current_day() + COURSE_DAYS, paid_centimes,
            });
            paid += paid_centimes;
        }
        Ok(paid)
    }

    pub(super) fn advance_population_development(
        &mut self, boundary: GameClock, inputs: &BTreeMap<String, LocalInputs>,
    ) {
        let Some(book) = &self.administrative_market_book else { return; };
        let minute = boundary.snapshot().total_minutes;
        let day = boundary.current_day();
        // Jurisdiction-level levies are attributed only as economic pressure;
        // they are not personal taxes or new charges on households.
        let tax: BTreeMap<_, _> = self.macro_economy.markets().iter().map(|(unit, market)| {
            (unit.as_str(), self.ledger.settled_market_levy(&market.id, minute - MINUTES_PER_DAY, minute))
        }).collect();
        let wages: BTreeMap<_, i64> = self.macro_economy.local.values().fold(BTreeMap::new(), |mut out, n| {
            let income = n.income.round().clamp(0., MAX_AMOUNT as f64) as i64;
            let row = out.entry(n.unit.as_str()).or_default();
            *row = row.saturating_add(income);
            out
        });
        let observed: BTreeMap<_, _> = self.macro_economy.local.iter().filter_map(|(center, node)| {
            let input = inputs.get(center)?;
            let grain = ["wheat", "rye", "maize", "rice", "potatoes"].into_iter().enumerate().filter_map(|(i, g)| {
                let goods = node.goods.get(g)?;
                let wanted = input.basket.get(g).copied().unwrap_or(0.);
                (wanted.is_finite() && wanted > 0. && goods.price_centimes > 0)
                    .then_some((wanted, (i as u8 + 1, goods.price_centimes)))
            }).max_by(|a,b| a.0.total_cmp(&b.0)).map_or((0, 0), |(_, p)| p);
            let levy = i128::from(tax.get(node.unit.as_str()).copied().unwrap_or(0));
            let income = i128::from(wages.get(node.unit.as_str()).copied().unwrap_or(0));
            let tax_bp = if levy > 0 { (levy * 10_000 / (income + levy)).min(10_000) as u16 } else { 0 };
            let idle_bp = if input.hours > 0. && input.hours.is_finite() && node.worked_hours.is_finite() {
                ((1. - node.worked_hours / input.hours).clamp(0., 1.) * 10_000.).round() as u16
            } else { 0 };
            let shortage_bp = ((1. - node.nutrition).clamp(0., 1.) * 10_000.).round() as u16;
            Some((center.as_str(), SocialSignal { staple: grain, shortage_bp, tax_bp, idle_bp }))
        }).collect();
        for (pool, center) in &book.pool_markets {
            self.population.mature_instruction(pool, day);
            let Some(signal) = observed.get(center.as_str()) else { continue; };
            // A residence split across markets uses its registered settlement
            // account only; we never select the worst market in the region.
            self.population.advance_social_pressure(pool, SocialSignal { ..*signal });
        }
    }
}
