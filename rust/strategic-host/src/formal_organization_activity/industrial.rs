use super::*;
use crate::formal_enterprise::{IndustrialPlant, IndustryApplicant, IndustryReceipt};
use crate::formal_work::FactoryBooking;
use crate::formal_clock::MINUTES_PER_HOUR;

// A completed casual shift maintains the employment roll for three days.
// Claims have their own lifetime, independent of departure and site transfers.
const TERM: i64 = 3 * MINUTES_PER_DAY;

impl InitialWorld {
    fn shift_plant(&self, site: &str) -> Option<&IndustrialPlant> {
        let firm = format!("firm:{}", site.strip_prefix("site:")?);
        if self.enterprises.construction.removed(&firm) { return None; }
        self.enterprises.lines.get(&firm).map(|l| &l.plant)
            .or_else(|| self.enterprise_opening.industry.get(&firm))
            .or_else(|| self.enterprises.workshops.get(&firm).map(|s| &s.plant))
            .or_else(|| self.enterprises.construction.plant(&firm))
    }

    fn shift_employer(&self, plant: &IndustrialPlant) -> Option<String> {
        let (operator, _) = self.industrial_shift_principal(plant)?;
        if self.enterprises.stopped.contains(&plant.firm()) { return None; }
        let row = self.org_registry.reporting_row(&operator)?;
        (self.convened(row) && !self.org_registry.allocation.stopped(&operator, "production")).then_some(operator)
    }

    pub(in crate::formal_bootstrap) fn factory_employee(&self, operator: &str, person: &str) -> bool {
        self.work.factory_staff.get(person).is_some_and(|b| b.operator == operator
            && self.clock.snapshot().total_minutes < b.end.saturating_add(TERM)
            && self.shift_plant(&b.site).and_then(|p| self.shift_employer(p)).as_deref() == Some(operator))
    }

    fn shift_district(&self, person: &str) -> Option<crate::administrative::AdminId> {
        let place = self.current_place(person)?;
        self.administrative_opening.district_for_place(place, self.place_coordinates(place))
    }

    fn shift_restriction(&self, person: &str, p: &IndustrialPlant, operator: &str, appointed: bool) -> Option<&'static str> {
        if !self.eligible_for_civil_work(person) || !self.person_age_years(person).is_ok_and(|a| (18..=64).contains(&a))
            || self.ledger.default_account(person).is_none() { return Some("须为有账户、健康可上工的 18 至 64 岁民工"); }
        if self.shift_district(person) != Some(p.district_id)
            || self.administration().get(p.district_id).is_none_or(|d| d.contested) {
            return Some("须在厂区，争夺期间停招");
        }
        if !self.population.unit_for_person(person).is_some_and(|pool| self.population.pool_in_scope(pool, &p.labor_pool)
            && (pool == p.labor_pool || self.population.parent_unit(pool) == Some(p.labor_pool.as_str())
                || self.population.opening_geography(pool).iter().rev().nth(1).is_some_and(|(id,_)| *id == p.labor_pool))) {
            return Some("不在该厂招工人口池");
        }
        if self.work.contract_booking(person).is_some() || self.work.dock.contains_key(person)
            || self.character_action_busy(person) || person == self.player &&
                (self.player_day.booking.is_some() || self.commute_base().is_some()) {
            return Some("已有工作、通勤或个人安排");
        }
        if self.on_regime_strike(person) || self.regime_office_for(person).is_some()
            || appointed
            || matches!(self.effective_organization_role(operator, person),
                Some(OrganizationRole::Manager | OrganizationRole::Owner))
            || self.org_can_operate(operator, person)
            || self.work.contract(&self.work_opening, person).is_some_and(|j| self.work_opening.manager_job(&j.id).is_some()) {
            return Some("罢工、任职或经营职责限制");
        }
        if self.work.factory_staff.get(person).is_some_and(|b| b.operator != operator && self.factory_employee(&b.operator, person)) {
            return Some("须先离开原雇主");
        }
        None
    }

    // Returned only on explicit opening of the local hiring page.
    pub fn local_factory_shifts(&self) -> Vec<(String, String, String, i64, usize, Option<String>)> {
        let mut rows = Vec::new();
        let Some(district) = self.shift_district(&self.player) else { return rows };
        let appointed = self.appointed_organization_officers().any(|(_, who)| who == self.player);
        let end = (self.clock.current_day()+1)*MINUTES_PER_DAY;
        for (p, _) in self.industrial_plants().filter(|(p,_)| p.district_id == district) {
            let Some(operator) = self.shift_employer(p) else { continue };
            let Some((hours, posts)) = self.industrial_watch(p) else { continue };
            let start = end - hours * MINUTES_PER_HOUR;
            let reason = if self.work.industrial.contains_key(&self.player) { Some("已登记本日班次") }
                else if self.clock.snapshot().total_minutes >= start { Some("本日已开班") }
                else { self.shift_restriction(&self.player, p, &operator, appointed) };
            rows.push((p.site(), operator, p.site_name.clone(), start, posts, reason.map(str::to_owned)));
        }
        rows.sort_by_key(|r| r.5.is_some());
        rows
    }

    pub fn apply_factory_shift(&mut self, site: &str, operator: &str, start: i64) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let p = self.shift_plant(site).ok_or_else(|| invalid("厂址已变"))?;
        let end = (self.clock.current_day()+1)*MINUTES_PER_DAY;
        if self.work.industrial.contains_key(&self.player) || self.shift_employer(p).as_deref() != Some(operator)
            || start <= self.clock.snapshot().total_minutes
            || !self.industrial_watch(p).is_some_and(|(h,n)| n > 0 && end-h*MINUTES_PER_HOUR == start) {
            return Err(invalid("招工条件已变或已登记"));
        }
        let appointed = self.appointed_organization_officers().any(|(_, who)| who == self.player);
        if let Some(reason) = self.shift_restriction(&self.player, p, operator, appointed) { return Err(invalid(reason)); }
        let rank = self.work.industrial.values().filter(|b| b.site == site).map(|b| b.rank).max().unwrap_or(0)+1;
        self.work.industrial.insert(self.player.clone(), FactoryBooking {
            site: site.into(), operator: operator.into(), start, end, rank, center: None,
        });
        Ok(())
    }

    pub fn cancel_factory_shift(&mut self, site: &str, start: i64) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.work.industrial.get(&self.player).is_some_and(|b| b.site == site && b.start == start
            && start > self.clock.snapshot().total_minutes) { return Err(invalid("无可撤回班次")); }
        self.work.industrial.remove(&self.player);
        Ok(())
    }

    pub fn resign_factory(&mut self, operator: &str) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if self.work.industrial.contains_key(&self.player) || !self.factory_employee(operator, &self.player) {
            return Err(invalid("须先撤回或完成班次，且仍在职"));
        }
        self.work.factory_staff.remove(&self.player);
        self.release_ended_work_mandates(&self.player.clone());
        Ok(())
    }

    pub fn my_factory_booking(&self) -> Option<(&str, &str, &str, i64)> {
        let b = self.work.industrial.get(&self.player)?;
        let name = self.shift_plant(&b.site).map_or(b.site.as_str(), |p| p.site_name.as_str());
        Some((&b.site, name, &b.operator, b.start))
    }

    pub fn my_factory_employer(&self) -> Option<(&str, i64)> {
        let b = self.work.factory_staff.get(&self.player)?;
        self.factory_employee(&b.operator, &self.player).then_some((&b.operator, b.end+TERM))
    }

    pub fn factory_pay_reference(&self, site: &str, operator: &str) -> String {
        let yesterday = self.clock.current_day() * MINUTES_PER_DAY;
        let pay = self.work.factory_history.get(&self.player).and_then(|rows| rows.last())
            .filter(|b| b.site == site && b.operator == operator && b.end == yesterday)
            .and_then(|b| b.center.as_ref()).and_then(|c| self.macro_economy.local.get(c))
            .and_then(|m| m.factory_worker_pay(&self.player, site, yesterday));
        match pay {
            Some(p) => format!("昨日本人同厂 {} 小时，已付 {}。本班按实做另结。", p.hours,
                self.organization_currency(operator).amount(p.private_paid + p.ordinary_paid)),
            None => "昨日无本人同厂工资记录，本班按实做结算。".into(),
        }
    }

    pub fn factory_pay_history(&self) -> Vec<String> {
        self.work.factory_history.get(&self.player).into_iter().flatten().rev().map(|b| {
            let name = self.shift_plant(&b.site).map_or(b.site.as_str(), |p| p.site_name.as_str());
            let day = b.end / MINUTES_PER_DAY;
            let money = self.organization_currency(&b.operator);
            let employer = self.organization(&b.operator).map_or(b.operator.as_str(), |o| o.name.as_str());
            match b.center.as_ref().and_then(|c| self.macro_economy.local.get(c))
                .and_then(|m| m.factory_worker_pay(&self.player, &b.site, b.end)) {
                Some(pay) => format!("第 {day} 日结算 · {name} · {employer} · 实做 {} 小时 · 已付 {} · 待付 {}",
                    pay.hours, money.amount(pay.private_paid + pay.ordinary_paid),
                    money.amount(pay.ordinary_due - pay.ordinary_paid)),
                None => format!("第 {day} 日结算 · {name} · 未获实做凭证"),
            }
        }).collect()
    }

    pub(in crate::formal_bootstrap) fn industrial_candidates(&self, minute: i64) -> BTreeMap<String, Vec<IndustryApplicant>> {
        let mut out = BTreeMap::<String, Vec<IndustryApplicant>>::new();
        if self.work.industrial.is_empty() { return out; }
        let officers: BTreeSet<_> = self.appointed_organization_officers().map(|(_, who)| who).collect();
        for (who, b) in &self.work.industrial {
            let Some(p) = self.shift_plant(&b.site) else { continue };
            let Some(pool) = self.population.unit_for_person(who) else { continue };
            if b.end != minute || self.shift_employer(p).as_deref() != Some(&b.operator)
                || self.shift_restriction(who, p, &b.operator, officers.contains(who.as_str())).is_some()
                || self.industrial_watch(p).is_none_or(|(h,n)| n == 0 || b.start != minute-h*MINUTES_PER_HOUR) { continue; }
            out.entry(b.site.clone()).or_default().push(IndustryApplicant {
                person: who.clone(), pool: pool.into(), operator: b.operator.clone(), district: p.district_id,
                start_minute: b.start, end_minute: b.end, rank: b.rank,
            });
        }
        for rows in out.values_mut() { rows.sort_by_key(|a| a.rank); }
        out
    }

    pub(in crate::formal_bootstrap) fn finish_industrial_attendance(&mut self, minute: i64, receipts: &[IndustryReceipt]) -> io::Result<()> {
        let mut done = BTreeSet::new();
        for r in receipts {
            let b = self.work.industrial.get_mut(&r.person).filter(|b| b.site == r.site && b.start == r.start_minute
                && b.end == minute && r.end_minute == minute && r.actual_minutes == minute-b.start
                && done.insert(r.person.as_str())).ok_or_else(|| invalid("工业出勤与本班登记不符"))?;
            b.center = Some(r.center.clone());
            self.work.factory_staff.insert(r.person.clone(), b.clone());
        }
        for (person, b) in std::mem::take(&mut self.work.industrial) {
            if person == self.player || done.contains(person.as_str()) {
                self.work.factory_history.entry(person).or_default().push(b);
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn factory_roll_close(&mut self, minute: i64) {
        let expired: Vec<_> = self.work.factory_staff.iter()
            .filter(|(who,b)| !self.factory_employee(&b.operator, who)).map(|(who,_)| who.clone()).collect();
        for who in expired {
            self.work.factory_staff.remove(&who);
            self.release_ended_work_mandates(&who);
        }
        let economy = &self.macro_economy;
        self.work.factory_history.retain(|who, rows| {
            rows.retain(|b| minute-b.end < 7*MINUTES_PER_DAY ||
                b.center.as_ref().and_then(|c| economy.local.get(c))
                    .and_then(|m| m.factory_worker_pay(who, &b.site, b.end))
                    .is_some_and(|p| p.ordinary_paid < p.ordinary_due));
            !rows.is_empty()
        });
        // Existing unemployed residents can seek work at yesterday's productive
        // sites. Only consult the daily batch index when someone is available.
        let mut seekers = BTreeMap::<_,Vec<String>>::new();
        let officers: BTreeSet<_> = self.appointed_organization_officers().map(|(_, who)| who).collect();
        for who in self.named_people().filter(|who| *who != self.player && !self.work.has_contract(who)
            && !officers.contains(*who) && self.work.booking(who).is_none()
            && self.eligible_for_civil_work(who) && self.ledger.default_account(who).is_some()
            && !self.character_action_busy(who) && self.regime_office_for(who).is_none()) {
            if let Some(d) = self.shift_district(who) { seekers.entry(d).or_default().push(who.into()); }
        }
        if seekers.is_empty() { return; }
        let end = minute + MINUTES_PER_DAY;
        let mut requests = BTreeMap::new();
        for firm in self.enterprises.industry_daily_batches.keys() {
            let Some(key) = firm.strip_prefix("firm:") else { continue };
            let site = format!("site:{key}");
            let Some(p) = self.shift_plant(&site) else { continue };
            let Some(people) = seekers.get_mut(&p.district_id) else { continue };
            if people.is_empty() { continue; }
            let Some(operator) = self.shift_employer(p) else { continue };
            let Some((hours, posts)) = self.industrial_watch(p) else { continue };
            let start = end-hours*MINUTES_PER_HOUR;
            let mut rank = 0;
            people.retain(|person| {
                if rank as usize >= posts || self.shift_restriction(person, p, &operator, false).is_some() { return true; }
                rank += 1;
                requests.insert(person.clone(), FactoryBooking { site: site.clone(), operator: operator.clone(), start, end, rank, center: None });
                false
            });
        }
        self.work.industrial.extend(requests);
    }

    pub(in crate::formal_bootstrap) fn validate_factory_work(&self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let valid = |b: &FactoryBooking| b.rank > 0 && b.rank < u32::MAX && b.end > 0 &&
            b.end % MINUTES_PER_DAY == 0 && b.start >= b.end-MINUTES_PER_DAY && b.start < b.end &&
            b.start % MINUTES_PER_HOUR == 0 && b.site.starts_with("site:") && b.operator.starts_with("organization:");
        let mut ranks = BTreeSet::new();
        for (who,b) in &self.work.industrial {
            if !valid(b) || b.center.is_some() || b.end != (self.clock.current_day()+1)*MINUTES_PER_DAY
                || !ranks.insert((&b.site,b.rank)) || self.work.contract_booking(who).is_some()
                || self.work.dock.contains_key(who) || self.character_action_busy(who)
                || who == &self.player && self.player_day.booking.is_some()
                || self.service.named_target(who).is_some() || self.current_place(who).is_none()
                || self.shift_plant(&b.site).is_none_or(|p| self.shift_district(who) != Some(p.district_id)) {
                return Err(invalid("工业班次、工位或人员冲突"));
            }
        }
        for (who,rows) in &self.work.factory_history {
            if rows.is_empty() || rows.iter().any(|b| !valid(b) || b.end > now ||
                b.center.as_ref().is_some_and(|center| self.macro_economy.local.get(center).is_none_or(|market|
                    market.factory_operator(&b.site,b.end) != Some(b.operator.as_str()) ||
                    market.factory_worker_pay(who,&b.site,b.end).is_none_or(|p| i64::from(p.hours)*60 != b.end-b.start))))
                || rows.windows(2).any(|pair| pair[0].end >= pair[1].end) {
                return Err(invalid("工业班次履历不符"));
            }
        }
        for (who,b) in &self.work.factory_staff {
            if !valid(b) || b.end > now || now-b.end >= TERM || self.population.unit_for_person(who).is_none()
                || self.service.named_target(who).is_some() || b.center.is_none()
                || !self.work.factory_history.get(who).and_then(|rows| rows.iter().rev().find(|r| r.center.is_some())).is_some_and(|r|
                    r.site == b.site && r.operator == b.operator && r.start == b.start && r.end == b.end && r.center == b.center) {
                return Err(invalid("在职登记缺少实做工资凭证"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn industrial_opening_worker_books_restores_earns_and_resigns() -> io::Result<()> {
        let bootstrap = crate::formal_bootstrap::WorldBootstrap::load()?;
        let opening = "german_empire";
        let mut w = bootstrap.create(opening)?;
        let person = w.player.clone();
        let place = w.player_current_place().expect("开局人物须在场").to_owned();
        let mut attempted = BTreeSet::new();
        for day in 1..=3 {
            let offers = w.local_factory_shifts();
            eprintln!("开局 {opening} 地点 {place} 人物 {person} 第 {day} 日招工 {offers:?}");
            let choice = offers.iter().filter(|(_, org, _, _, posts, reason)| {
                *posts > 0 && reason.is_none() && w.player_organization_role(org).is_none()
            }).max_by_key(|(site, _, _, _, posts, _)| {
                let completed = w.shift_plant(site).and_then(|p|
                    w.enterprises.industry_daily_batches.get(&p.firm())).copied().unwrap_or(0);
                (completed > 0, !attempted.contains(site), *posts)
            });
            let Some((site, org, name, start, _, _)) = choice else {
                return Err(invalid("当地没有可报名的独立职工岗位，请核对上述地点、雇主和限制"));
            };
            let firm = w.shift_plant(site).unwrap().firm();
            eprintln!("第 {day} 日报名 {name} {site} 雇主 {org} 开班分钟 {start}");
            w.apply_factory_shift(site, org, *start)?;
            if attempted.is_empty() {
                w.cancel_factory_shift(site, *start)?;
                assert!(w.my_factory_booking().is_none());
                w.apply_factory_shift(site, org, *start)?;
                let saved = serde_json::from_value(w.snapshot())?;
                drop(w);
                w = bootstrap.restore_native(saved)?;
            }
            attempted.insert(site.clone());
            assert_eq!(w.my_factory_booking(), Some((site.as_str(), name.as_str(), org.as_str(), *start)));
            assert_eq!(w.player_organization_role(org), None);
            assert!(!w.org_can_operate(org, &person));
            let end = day * MINUTES_PER_DAY;
            w.advance_migrated_domains(end - w.clock.snapshot().total_minutes, &BTreeMap::new())?;
            let pay = w.macro_economy.factory_worker_pay(&person, site, end);
            eprintln!("{site} 实产批次 {:?} 停工依据 {:?} 本人工资 {pay:?}",
                w.enterprises.industry_daily_batches.get(&firm), w.stopped_plant_attributions().get(&firm));
            let Some(pay) = pay else {
                assert_eq!(w.player_organization_role(org), None);
                continue;
            };
            assert_eq!(i64::from(pay.hours) * MINUTES_PER_HOUR, end - *start);
            assert!(pay.private_paid + pay.ordinary_due > 0);
            assert_eq!(w.player_organization_role(org), Some(OrganizationRole::Employee));
            assert!(!w.org_can_operate(org, &person));
            let saved = serde_json::from_value(w.snapshot())?;
            drop(w);
            w = bootstrap.restore_native(saved)?;
            assert_eq!(w.player_organization_role(org), Some(OrganizationRole::Employee));
            assert!(!w.org_can_operate(org, &person));
            w.resign_factory(org)?;
            assert_eq!(w.player_organization_role(org), None);
            assert_eq!(w.macro_economy.factory_worker_pay(&person, site, end), Some(pay));
            return Ok(());
        }
        Err(invalid("三日均无本人实做回执，请核对上述报名处、实产批次和停工依据"))
    }

    #[test]
    fn industrial_staff_requires_personal_payroll_for_the_recorded_operator() {
        let bootstrap = crate::formal_bootstrap::WorldBootstrap::load().unwrap();
        let mut w = bootstrap.create("british_isles_1900").unwrap();
        w.validate_factory_work().unwrap();
        let (site, operator) = w.industrial_plants().find_map(|(p, _)| Some((p.site(), w.shift_employer(p)?))).unwrap();
        let center = w.macro_economy.local.keys().next().unwrap().clone();
        w.clock.advance_minutes(MINUTES_PER_DAY).unwrap();
        let b = FactoryBooking { site, operator, rank: 1, start: 16 * MINUTES_PER_HOUR,
            end: MINUTES_PER_DAY, center: Some(center) };
        w.work.factory_staff.insert(w.player.clone(), b.clone());
        w.work.factory_history.insert(w.player.clone(), vec![b]);
        assert!(w.validate_factory_work().is_err());
    }
}
