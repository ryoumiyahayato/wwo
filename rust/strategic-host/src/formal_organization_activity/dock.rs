//! A shift replaces four tonnes of cart unloading. Applications allocate
//! neither cargo nor money. Only the depot's completed hours enter payroll.
use super::*;
use crate::formal_work::DockBooking;
use crate::formal_clock::MINUTES_PER_HOUR;
use crate::formal_bootstrap::organization_registration::Organization;

pub struct DockWorkOffer {
    pub day: i64,
    pub hours: u32,
    pub wage: i64,
    pub reason: Option<String>,
    pub can_cancel: bool,
    pub status: String,
}

struct Dock {
    shop: String,
    account: String,
    job: Job,
    hours: u32,
    reason: Option<&'static str>,
}

impl InitialWorld {
    // Use the same station-to-account choice as the cart ledger. Only one
    // station can draw on a shop's payroll room in this window.
    fn dock_shop(&self, center: &str) -> Option<&Organization> {
        let station = self.administrative_market_book()?.nodes.get(center)?.resources.short_leg_station()?;
        let org = self.organization_directory.merchants_by_station.get(station)?.iter().rev()
            .filter_map(|id| self.organization(id))
            .find(|o| self.transport.has_cargo_service(&o.place) && self.consignment_party(o).is_some())?;
        (self.stock_center(&org.unit, &org.place) == center).then_some(org)
    }

    fn dock_post(&self, center: &str, day: i64, arrears: Option<&BTreeMap<&str, u64>>) -> Option<Dock> {
        let org = self.dock_shop(center)?;
        let account = org.account.as_deref()?;
        let job = self.work_opening.dock_job(&format!("dock:{}", org.jobs.first()?))?;
        let payer = self.ledger.default_account(&job.employer)?;
        if payer.account_id != account || job.wage_per_hour <= 0 || self.enterprises.stopped.contains(&job.employer) { return None; }
        let (loads, revenue) = self.macro_economy.funded_unloading(center, day, account, &self.ledger);
        let unpaid = arrears.map_or_else(|| self.wages.unpaid_for(account), |a| a.get(account).copied().unwrap_or(0));
        let room = (payer.available.max(0) as u64).saturating_sub(unpaid);
        let hours = u64::from(loads).min(room.min(revenue.max(0) as u64) / job.wage_per_hour as u64) as u32;
        let reason = if loads == 0 { Some("本商号已收款的到期车货或可卸量不足四吨") }
            else if revenue < job.wage_per_hour { Some("本班可卸货物对应的实收短驳费不足一班工资") }
            else if hours == 0 { Some("扣除既有工资债权后余额不足") } else { None };
        Some(Dock { shop: org.id.clone(), account: account.into(), job, hours, reason })
    }

    // Existing applications in pre-manifest saves can finish their waiting
    // period. This check never qualifies a new hire or pays an old cart.
    fn legacy_dock_receipt(&self, unit: &str, center: &str, account: &str, day: i64) -> i64 {
        let minute = (day - 1) * MINUTES_PER_DAY;
        let source = crate::formal_ledger::Ledger::market_account_id(&self.macro_economy.markets()[unit].id);
        self.ledger.posted_amount(&format!("local_carriage:{minute}:{center}"), &source,
            account, "service_fee", center).unwrap_or(0)
    }

    fn unpaid_dock_office(&self, id: &str, person: &str) -> bool {
        let Some(org) = self.organization(id) else { return false };
        let unpaid = match org.kind {
            OrganizationKind::MutualAid => org.terms.is_none() && org.account.is_none() && org.firm.is_none(),
            OrganizationKind::Enterprise => org.terms.is_none()
                && org.firm.as_deref().is_some_and(|firm| self.enterprise_opening.has_firm(firm)),
            _ => false,
        };
        unpaid && matches!(self.effective_organization_role(id, person),
            Some(OrganizationRole::Coordinator | OrganizationRole::Manager))
    }

    fn dock_player_office_allowed(&self) -> bool {
        let mut offices = self.appointed_organization_officers().filter(|(_, p)| *p == self.player);
        offices.next().is_none_or(|(id, p)| offices.next().is_none() && self.unpaid_dock_office(id, p))
    }

    fn dock_applicants(&self) -> BTreeSet<String> {
        let mut officers = BTreeMap::new();
        for (id, person) in self.appointed_organization_officers() {
            officers.entry(person).and_modify(|entry| *entry = None).or_insert(Some(id));
        }
        let mut people = self.referral_members().chain(self.work_opening.automatic())
            .chain(self.work.dispatched_employees(&self.work_opening))
            .chain(std::iter::once(self.player.as_str()))
            .filter(|p| !officers.contains_key(*p)).map(str::to_owned).collect::<BTreeSet<_>>();
        for (person, office) in officers {
            if office.is_some_and(|id| self.unpaid_dock_office(id, person)) {
                people.insert(person.to_owned());
            }
        }
        people
    }

    fn dock_location(&self, person: &str) -> Option<String> {
        let place = self.current_place(person)?;
        let center = self.stock_center(self.market_unit_at(place)?, place);
        let station = self.administrative_market_book()?.nodes.get(&center)?.resources.short_leg_station()?;
        (self.transport.network().routing_node(place)? == station).then_some(center)
    }

    fn dock_restriction(&self, person: &str, post: &Dock) -> Option<&'static str> {
        if self.work.industrial.contains_key(person) { return Some("已登记工厂班次"); }
        if self.population.unit_for_person(person).is_none() || !self.eligible_for_civil_work(person)
            || !self.person_age_years(person).is_ok_and(|age| age >= 18)
            || self.ledger.default_account(person).is_none() { return Some("须为可从事民工的当地成年人"); }
        let Some(org) = self.organization(&post.shop) else { return Some("承运商未登记"); };
        if self.regime_office_for(person).is_some() || self.on_regime_strike(person)
            || self.work.contract(&self.work_opening, person).is_some_and(|j| self.work_opening.manager_job(&j.id).is_some())
            || self.org_can_operate(&post.shop, person)
            || matches!(self.organization_role(org, person),
                Some(OrganizationRole::Manager | OrganizationRole::Owner)) { return Some("任职、经营利益或罢工限制"); }
        if self.work.contract_booking(person).is_some() || self.character_action_busy(person)
            || person == self.player && (self.player_day.booking.is_some() || self.commute_base().is_some()) {
            return Some("已有班次、通勤或个人安排");
        }
        if self.current_place(person).and_then(|p| self.administrative_opening.district_for_place(p, self.place_coordinates(p)))
            .and_then(|id| self.administration().get(id)).is_some_and(|d| d.contested) {
            return Some("当地战事中断工作");
        }
        if !self.employer_current(person, &post.job) { return Some("承运商尚欠本人到期工资"); }
        post.reason
    }

    fn dock_day(&self) -> i64 { self.clock.current_day() + 1 }
    fn dock_open(&self) -> bool {
        self.clock.snapshot().total_minutes % MINUTES_PER_DAY < MINUTES_PER_DAY - MINUTES_PER_HOUR
    }

    pub fn local_dock_work(&self) -> Option<String> {
        if let Some(b) = self.work.dock.get(&self.player) { return Some(b.shop.clone()); }
        let center = self.dock_location(&self.player)?;
        self.dock_shop(&center).map(|org| org.id.clone())
    }

    pub fn dock_work_offer(&self, shop: &str) -> Option<DockWorkOffer> {
        let org = self.organization(shop).filter(|o| o.is_merchant())?;
        let job = self.work_opening.dock_job(&format!("dock:{}", org.jobs.first()?))?;
        let day = self.dock_day();
        let applied = self.work.dock.get(&self.player);
        let mine = applied.is_some_and(|b| b.shop == shop);
        let open = self.dock_open();
        let mut status = if mine && open { "已报名，23 时选班".to_owned() }
            else if mine { "已中选，卸货中".to_owned() } else { "未报名".to_owned() };
        if let Some((_, b, completed)) = self.work.last_dock.as_ref().filter(|(p,b,_)| p == &self.player && b.shop == shop) {
            let money = self.organization_currency(shop);
            let result = self.wages.dock_pay(&self.player, &job.id, b.day)
                .map(|(due, paid, left)| format!("实做 1 小时，第 {due} 日到期，已付 {}，待付 {}", money.amount(paid), money.amount(left)))
                .unwrap_or_else(|| if *completed { "实做 1 小时，工资凭证已过查阅期".into() }
                    else if b.rank == 0 { "未中选，无工资".into() }
                    else if b.day == day { "中选，待结算".into() }
                    else { "未完成卸货，无工资".into() });
            if mine && b.day == day { status = format!("第 {} 日{result}", b.day); }
            else { status.push_str(&format!("。第 {} 日{result}", b.day)); }
        }
        let post = self.dock_location(&self.player).and_then(|center| self.dock_post(&center, day, None))
            .filter(|p| p.shop == shop);
        let reason = if applied.is_some() { Some("已报名本日卸货") }
            else if !open { Some("本日已截止") }
            else if let Some(p) = &post { self.dock_restriction(&self.player, p).or_else(||
                (!self.dock_player_office_allowed()).then_some("当前职务不能兼任")) }
            else { Some("须在本商号实际承运的卸货站") };
        Some(DockWorkOffer { day, hours: post.map_or(0, |p| p.hours), wage: job.wage_per_hour,
            reason: reason.map(str::to_owned), can_cancel: mine && open, status })
    }

    pub fn apply_dock_work(&mut self, shop: &str, day: i64, wage: i64) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        let offer = self.dock_work_offer(shop).filter(|o| o.day == day && o.wage == wage)
            .ok_or_else(|| invalid("卸货班次或工资已变"))?;
        if let Some(reason) = offer.reason { return Err(invalid(&reason)); }
        let center = self.dock_location(&self.player).ok_or_else(|| invalid("本人不在卸货站"))?;
        self.work.dock.insert(self.player.clone(), DockBooking { day, shop: shop.into(), center, rank: 0 });
        Ok(())
    }

    pub fn cancel_dock_work(&mut self, shop: &str, day: i64) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.dock_open() || !self.work.dock.get(&self.player).is_some_and(|b| b.shop == shop && b.day == day) {
            return Err(invalid("无可撤回的卸货申请"));
        }
        self.work.dock.remove(&self.player);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn run_dock_selection(&mut self) {
        if self.administrative_market_book().is_none() { self.refresh_administrative_markets(); }
        let day = self.dock_day();
        let requests = std::mem::take(&mut self.work.dock);
        if let Some(b) = requests.get(&self.player) {
            self.work.last_dock = Some((self.player.clone(), b.clone(), false));
        }
        let arrears = self.wages.unpaid_by_account();
        let mut posts = BTreeMap::new();
        let mut applicants = BTreeMap::<String,Vec<String>>::new();
        for person in self.dock_applicants() {
            let Some(center) = self.dock_location(&person) else { continue };
            let Some(post) = posts.entry(center.clone()).or_insert_with(|| self.dock_post(&center, day, Some(&arrears))).as_ref() else { continue };
            if post.hours == 0 || person == self.player && !requests.get(&person)
                .is_some_and(|b| b.day == day && b.shop == post.shop && b.center == center)
                || self.dock_restriction(&person, post).is_some() { continue; }
            applicants.entry(center).or_default().push(person);
        }
        for (center, mut people) in applicants {
            let post = posts[&center].as_ref().expect("applicants have an offer");
            let offset = (day as usize - 1) % people.len();
            people.rotate_left(offset);
            for (n, person) in people.into_iter().take(post.hours as usize).enumerate() {
                let booking = DockBooking { day, center: center.clone(), shop: post.shop.clone(), rank: n as u32 + 1 };
                if person == self.player { self.work.last_dock = Some((person.clone(), booking.clone(), false)); }
                self.work.dock.insert(person, booking);
            }
        }
    }

    pub(in crate::formal_bootstrap) fn settle_dock_workers(&mut self, minute: i64,
        local: &mut BTreeMap<String, crate::formal_macro::LocalInputs>,
        character: &mut crate::formal_character::CharacterOutput) -> io::Result<()> {
        let day = minute / MINUTES_PER_DAY;
        let carriers = self.bulk_carriers();
        if self.work.dock.is_empty() {
            return self.macro_economy.collect_short_legs(minute, local, &mut self.ledger, &carriers);
        }
        if self.administrative_market_book().is_none() { self.refresh_administrative_markets(); }
        let arrears = self.wages.unpaid_by_account();
        let mut posts = BTreeMap::new();
        for b in self.work.dock.values() {
            if posts.contains_key(&b.center) { continue; }
            let Some(post) = self.dock_post(&b.center, day, Some(&arrears)) else { continue };
            let Some(station) = self.transport.network().routing_node(&post.job.place) else { continue };
            if carriers.get(station) == self.organization(&post.shop).and_then(|o| o.account.as_ref()) {
                posts.insert(b.center.clone(), post);
            }
        }
        let eligible = self.dock_applicants();
        let mut shifts = BTreeMap::<String,Vec<(u32, String)>>::new();
        for (person, b) in &self.work.dock {
            let Some(post) = posts.get(&b.center) else { continue };
            if b.rank == 0 || b.day != day || b.shop != post.shop || post.hours == 0
                || !eligible.contains(person) || !character.work_eligible.contains(person)
                || self.dock_location(person).as_ref() != Some(&b.center)
                || self.dock_restriction(person, post).is_some() { continue; }
            shifts.entry(b.center.clone()).or_default().push((b.rank,person.clone()));
        }
        let mut offered = BTreeMap::new();
        for (center, people) in &mut shifts {
            people.sort_unstable();
            people.truncate(posts[center].hours as usize);
            let post = &posts[center];
            offered.insert(center.clone(), (post.account.clone(), people.len() as u32, post.job.wage_per_hour));
        }
        let done = self.macro_economy.collect_short_legs_with_workers(minute, local, &mut self.ledger, &carriers, &offered)?;
        for (center, hours) in done {
            if hours == 0 { continue; }
            if hours > offered.get(&center).map_or(0,|s|s.1) { return Err(invalid("卸货实做超出到岗人数")); }
            let job = &posts[&center].job;
            for (_, worker) in shifts[&center].iter().take(hours as usize) {
                self.wages.record_dock_shift(worker, job, day, &self.ledger)?;
                character.completed_dock_work(&self.player, worker, &job.id).map_err(io::Error::other)?;
                if let Some((_, _, completed)) = self.work.last_dock.as_mut()
                    .filter(|(person, b, _)| person == worker && b.day == day) { *completed = true; }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_dock_work(&self) -> io::Result<()> {
        let mut ranks = BTreeSet::new();
        let mut capacity = BTreeMap::new();
        let day = self.dock_day();
        for (person, b) in &self.work.dock {
            let org = self.organization(&b.shop).filter(|o| o.is_merchant()).ok_or_else(|| invalid("未知卸货雇主"))?;
            let account = org.account.as_deref().ok_or_else(|| invalid("缺少卸货账户"))?;
            let job = org.jobs.first().and_then(|j| self.work_opening.dock_job(&format!("dock:{j}")))
                .ok_or_else(|| invalid("缺少卸货工资条款"))?;
            let (loads, revenue) = *capacity.entry((&b.center, account)).or_insert_with(|| {
                if self.macro_economy.legacy_unloading(&b.center) {
                    (self.macro_economy.unloading_hours(&b.center, day),
                        self.legacy_dock_receipt(&org.unit, &b.center, account, day))
                } else {
                    self.macro_economy.funded_unloading(&b.center, day, account, &self.ledger)
                }
            });
            if b.day != day || self.dock_open() != (b.rank == 0)
                || b.rank == 0 && person != &self.player
                || b.rank != 0 && person == &self.player && !self.work.last_dock.as_ref()
                    .is_some_and(|(actor, selected, completed)| actor == person && selected == b && !completed)
                || self.service.named_target(person).is_some() || self.character_action_busy(person)
                || person == &self.player && (self.player_day.booking.is_some() || self.commute_base().is_some())
                || !self.person_age_years(person).is_ok_and(|age| age >= 18)
                || !ranks.insert((&b.center, b.rank)) || self.work.contract_booking(person).is_some()
                || self.population.unit_for_person(person).is_none() || self.dock_location(person).as_ref() != Some(&b.center)
                || self.stock_center(&org.unit, &org.place) != b.center
                || b.rank.max(1) > loads || job.wage_per_hour <= 0
                || i64::from(b.rank.max(1)) > revenue / job.wage_per_hour {
                return Err(invalid("卸货报名、班次或承运收入不符"));
            }
        }
        if let Some((person, b, completed)) = &self.work.last_dock {
            let org = self.organization(&b.shop).filter(|o| o.is_merchant()).ok_or_else(|| invalid("未知历史卸货雇主"))?;
            let job = org.jobs.first().ok_or_else(|| invalid("未知历史卸货条款"))?;
            let paid = self.wages.dock_pay(person, &format!("dock:{job}"), b.day).is_some();
            let recent = b.day >= self.clock.current_day() - crate::formal_ledger::WINDOW / MINUTES_PER_DAY;
            if b.day < 1 || b.day > day || b.day == day && (self.dock_open() || *completed)
                || !self.identities.contains_key(person)
                || *completed && (b.rank == 0 || recent && !paid) || !*completed && paid {
                return Err(invalid("卸货结案记录不符"));
            }
        }
        Ok(())
    }
}
