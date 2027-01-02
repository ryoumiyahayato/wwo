//! The local register travels with a filed schedule. The first paid intake
//! signs those rows. Only a subsequent completed check can compile them.
use super::*;

const TOPIC: &str = "birth_statistics";
const REGISTER: &str = "vital_registers";

// Same-band centres expected at filing. An empty list is a missing return.
// A submitted zero has at least one identified district and resident pool.
pub(super) type Returns = BTreeMap<String, Vec<(AdminId, String, u64)>>;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Totals {
    births: u64,
    received: usize,
    zero: usize,
    missing: usize,
}

impl Bureau {
    pub(super) fn pinned(&self, f: &File) -> bool {
        self.birth_study == Some(f.filed) || self.computer.pinned(f)
    }

    pub(super) fn prune_files(&mut self, day: i64) {
        self.queue.retain(|f| day - f.filed <= KEEP || self.birth_study == Some(f.filed)
            || self.computer.pinned(f));
        // Never sign a still-unentered annex after the population source expired.
        for f in &mut self.queue {
            if f.work.is_empty() && day - f.filed >= 30 { f.births.clear(); }
        }
    }
}

impl File {
    pub(super) fn cross_district(&self) -> bool {
        if !self.finished() || self.work.len() < self.entry() { return false; }
        let mut pools = BTreeSet::new();
        let mut districts = BTreeSet::new();
        let mut received = 0;
        for (center, entries) in &self.births {
            if entries.is_empty() { continue; }
            if !self.rows.iter().any(|r| &r.center == center) { return false; }
            received += 1;
            for (district, pool, _) in entries {
                if !pools.insert(pool) { return false; }
                districts.insert(district);
            }
        }
        received >= 2 && districts.len() >= 2
    }

    fn compile_births(&self) -> Option<Totals> {
        if !self.cross_district() { return None; }
        let mut result = Totals { births: 0, received: 0, zero: 0, missing: 0 };
        for entries in self.births.values() {
            if entries.is_empty() { result.missing += 1; continue; }
            let n = entries.iter().try_fold(0_u64, |sum, (_, _, n)| sum.checked_add(*n))?;
            result.received += 1;
            result.zero += usize::from(n == 0);
            result.births = result.births.checked_add(n)?;
        }
        Some(result)
    }
}

impl InitialWorld {
    pub(super) fn file_birth_returns(&self, o: &str, s: &Site, f: &mut File) {
        let day = f.filed;
        if day <= 1 || !self.statistics_right(o, s)
            || !self.technology_known_by(o, REGISTER, day - 1)
            || self.active_tabulation(o).is_none_or(|(d, _)| d != day)
        { return; }
        let Some(book) = self.administrative_market_book() else { return };
        // A housing receipt alone is insufficient. Only accepted original rows
        // can carry a local register. Require the entire resident breakdown to
        // reconcile so a partial housing catchment cannot claim a zero.
        let mut by_center = BTreeMap::<_, Vec<_>>::new();
        for (pool, center) in &book.pool_markets {
            if !f.rows.iter().any(|r| &r.center == center) { continue; }
            let Some(d) = book.fixed_residence_district(pool) else { continue };
            if book.portions(pool, center, 1).len() != 1 || book.settlement_market(pool) != Some(center)
                || self.fiscal_district_owner(d) != Some(o) || self.jurisdiction_controller(d) != Some(o)
                || !self.macro_economy.local[center].demographic_remainders.contains_key(pool)
            { continue; }
            let Some(n) = self.population.resident_pool(pool).filter(|&n| n > 0) else { continue };
            by_center.entry(center).or_default().push((d, pool, n));
        }
        for r in &f.rows {
            let Some(pools) = by_center.get(&r.center) else { continue };
            let mut residents = BTreeMap::new();
            for &(d, _, n) in pools { *residents.entry(d).or_insert(0_u64) += n; }
            if residents != book.nodes[&r.center].population.district_residents { continue; }
            let entries = pools.iter().map(|&(d, pool, _)| {
                Some((d, pool.clone(), self.population.registered_births(pool, day - 1, day)?))
            }).collect::<Option<Vec<_>>>();
            if let Some(entries) = entries { f.births.insert(r.center.clone(), entries); }
        }
        if f.births.is_empty() { return; }
        for (center, node) in &book.nodes {
            let p = &node.population;
            if node.unit == s.unit && p.residents > 0 && !p.district_residents.is_empty()
                && (4 * u128::from(p.urban_residents) / u128::from(p.residents)).min(3) as u8 == f.band
                && p.district_residents.keys().all(|&d| self.fiscal_district_owner(d) == Some(o))
            { f.births.entry(center.clone()).or_default(); }
        }
    }

    fn live_birth_file(&self, o: &str, b: &Bureau, f: &File, day: i64) -> bool {
        if !(1..=KEEP).contains(&(day - f.filed)) || !f.cross_district()
            || !f.clear(&self.ledger, o) || !f.valid_places(self, o, &b.site.unit)
            || !self.statistics_right(o, &b.site) || f.machine.is_some() && !b.computer.clean(&self.ledger, o)
        { return false; }
        let Some(intake) = f.work.first() else { return false };
        let Ok(worker) = self.ledger.opening_class_account(&b.site.center, 0) else { return false };
        let id = batch(o, intake.day);
        if !self.ledger.has_payment_batch(&id)
            || !self.ledger.has_payment(&format!("{id}:pay"), &format!("account:treasury:{o}"),
                &worker, intake.rate * 16, "wage", &f.stamp(o, &b.site, 0))
            || !f.rows.iter().all(|r| r.paid(&self.ledger, o, f, &b.site))
        { return false; }
        let Some(book) = self.administrative_market_book() else { return false };
        f.births.iter().all(|(center, entries)| entries.is_empty() ||
            !self.ledger.disputed(&format!("civic-upkeep:{o}:{}:{center}:housing", f.filed))
            && entries.iter().all(|(d, pool, _)| self.fiscal_district_owner(*d) == Some(o)
                && self.jurisdiction_controller(*d) == Some(o)
                && book.pool_markets.get(pool) == Some(center)
                && book.fixed_residence_district(pool) == Some(*d)
                && book.portions(pool, center, 1).len() == 1))
    }

    pub(super) fn close_birth_table(&mut self, o: &str, day: i64) {
        let b = &self.technology_v2.statistics.bureaus[o];
        let Some(i) = b.queue.iter().position(|f| f.closed() == Some(day) && f.finished()) else { return };
        let f = &b.queue[i];
        // No retrospective compilation of work filed before mastery.
        if f.births.is_empty() || !self.technology_known_by(o, TOPIC, f.filed - 1)
            || !self.live_birth_file(o, b, f, day) { return; }
        let table = f.compile_births();
        self.technology_v2.statistics.bureaus.get_mut(o).unwrap().queue[i].birth_table = table;
    }

    fn birth_study_source(&self, o: &str) -> Option<i64> {
        let b = self.technology_v2.statistics.bureaus.get(o)?;
        let day = self.clock.current_day();
        if b.stop || self.clock.current_date().year < i64::from(self.technologies()[TOPIC].available_from)
            || !self.technology_known_by(o, REGISTER, day - 1) || self.technology_known_by(o, TOPIC, day)
        { return None; }
        b.queue.iter().rev().find(|f| f.closed().is_some_and(|d| d < day)
            && self.live_birth_file(o, b, f, day)).map(|f| f.filed)
    }

    pub(in crate::formal_bootstrap) fn birth_statistics_study(&self, o: &str) -> bool {
        self.birth_study_source(o).is_some()
    }

    pub(in crate::formal_bootstrap) fn pin_birth_study(&mut self, o: &str) {
        let filed = self.birth_study_source(o);
        let b = self.technology_v2.statistics.bureaus.get_mut(o).unwrap();
        b.birth_study = filed;
        b.prune_files(self.clock.current_day());
    }

    pub(in crate::formal_bootstrap) fn birth_study_record(&self, o: &str, day: i64) -> bool {
        self.technology_v2.statistics.bureaus.get(o).is_some_and(|b| b.queue.iter().any(|f|
            b.birth_study == Some(f.filed) && (1..=KEEP).contains(&day.saturating_sub(f.filed))
            && f.cross_district() && f.closed().is_some_and(|d| d < day)))
    }

    pub(super) fn valid_birth_returns(&self, o: &str, f: &File, now: i64) -> bool {
        if f.births.is_empty() { return f.birth_table.is_none(); }
        if f.filed <= 1 || !self.technology_known_by(o, REGISTER, f.filed - 1)
            || f.rows.iter().any(|r| !f.births.contains_key(&r.center))
            || f.work.first().is_some_and(|w| w.day.saturating_sub(f.filed) >= 30)
        { return false; }
        let mut pools = BTreeSet::new();
        for (center, entries) in &f.births {
            if !self.macro_economy.local.contains_key(center)
                || !entries.is_empty() && !f.rows.iter().any(|r| &r.center == center) { return false; }
            for (d, pool, n) in entries {
                if !pools.insert(pool) || self.administration().get(*d).is_none()
                    || self.population.resident_pool(pool).is_none() || *n > crate::formal_population::MAX_POPULATION
                    || now - f.filed < 30 && self.population.registered_births(pool, f.filed - 1, now) != Some(*n)
                { return false; }
            }
        }
        // Older signed rows remain bound by the original intake wage reference.
        !pools.is_empty() && f.birth_table.as_ref().is_none_or(|table|
            self.technology_known_by(o, TOPIC, f.filed - 1) && f.compile_births().as_ref() == Some(table))
    }

    pub(in crate::formal_bootstrap) fn birth_statistics_adoption(
        &self, o: &str, out: &mut crate::formal_bootstrap::tech::Adoption<'_>,
    ) {
        if !out.has(TOPIC) { return; }
        let Some(b) = self.technology_v2.statistics.bureaus.get(o) else { return };
        for f in b.queue.iter().rev() {
            let Some(t) = &f.birth_table else { continue };
            if !self.live_birth_file(o, b, f, self.clock.current_day()) { continue; }
            let detail = format!("第{}日同档地区出生登记 · 已报{}处（含零出生{}处）· 缺报{}处 · 已报合计{}人",
                f.filed - 1, t.received, t.zero, t.missing, t.births);
            out.used(TOPIC, f.closed().unwrap(), detail, 1, "期");
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schedule() -> File {
        let rows = ["a", "b", "c", "d"].map(|center| Row {
            center: center.into(), residents: 20, urban: 0, background: 20, quantity: 10,
            labor: 2, industry: 1, burden: 100,
        }).into_iter().collect();
        let mut file = File {
            filed: 28, rows, good: HOUSING_GOODS[0].into(), band: 0,
            births: BTreeMap::from([
                ("a".into(), vec![(AdminId::from_pixel(1).unwrap(), "pool-a".into(), 3)]),
                ("b".into(), vec![(AdminId::from_pixel(2).unwrap(), "pool-b".into(), 0)]),
                ("c".into(), vec![]), ("d".into(), vec![]), ("unfiled".into(), vec![]),
            ]),
            work: vec![], machine: None, applied: None, birth_table: None,
        };
        file.work = (1..=file.required() as i64).map(|i| Shift {
            day: file.filed + i, rate: 2, paper: 1, permit: None,
        }).collect();
        file
    }

    #[test]
    fn birth_statistics_zero_missing_intake_and_duplicate_pools() -> io::Result<()> {
        let mut f = schedule();
        let s = Site { d: AdminId::from_pixel(1).unwrap(), pool: "pool-a".into(),
            center: "a".into(), unit: "unit".into(), market: "market".into() };
        let stamp = f.stamp("owner", &s, 0);
        f.birth_table = f.compile_births();
        assert_eq!(f.birth_table, Some(Totals { births: 3, received: 2, zero: 1, missing: 3 }));
        let restored: File = serde_json::from_value(serde_json::to_value(&f)?)?;
        assert_eq!(restored.stamp("owner", &s, 0), stamp);
        assert_eq!(restored.compile_births(), f.birth_table);
        f.births.get_mut("a").unwrap()[0].2 = 0;
        assert_ne!(f.stamp("owner", &s, 0), stamp);
        assert_eq!(f.compile_births(), Some(Totals { births: 0, received: 2, zero: 2, missing: 3 }));
        f.births.get_mut("b").unwrap()[0].1 = "pool-a".into();
        assert!(f.compile_births().is_none());
        f.births.get_mut("b").unwrap().clear();
        assert!(f.compile_births().is_none());
        let mut f = schedule();
        f.births.get_mut("b").unwrap()[0].0 = AdminId::from_pixel(1).unwrap();
        assert!(f.compile_births().is_none());
        let mut f = schedule();
        f.work.pop();
        assert!(f.compile_births().is_none());
        f.work.clear();
        assert!(f.compile_births().is_none());
        let mut f = schedule();
        f.births.clear();
        let old = serde_json::to_value(&f)?;
        assert!(old.get("births").is_none());
        assert_eq!(f.stamp("owner", &s, 0), format!("owner:a:pool-a:1:28:0:{}:{:?}", f.good, f.rows));
        assert!(serde_json::from_value::<File>(old)?.compile_births().is_none());
        Ok(())
    }

    #[test]
    fn birth_statistics_no_reports_no_treasury_charge() -> io::Result<()> {
        let mut world = crate::formal_bootstrap::WorldBootstrap::load()?.create("united_states_1900")?;
        let o = "organization:gov_united_states_1900";
        let days = crate::calendar::year_start_day(1915) - crate::calendar::year_start_day(1900);
        world.clock.advance_minutes(days * MINUTES_PER_DAY)?;
        let cash = world.ledger.default_account(o).unwrap().cash;
        let population = world.population.global_total();
        assert!(!world.birth_statistics_study(o));
        assert!(!world.autonomous_research_has_effect(o, TOPIC));
        assert!(world.start_research(o, TOPIC).is_err());
        assert_eq!(world.ledger.default_account(o).unwrap().cash, cash);
        assert_eq!(world.population.global_total(), population);
        Ok(())
    }

    #[test]
    fn birth_statistics_source_survives_study_but_unsigned_entries_expire() {
        let mut pending = schedule();
        pending.filed += TERM;
        pending.work.clear();
        let mut b = Bureau {
            site: Site { d: AdminId::from_pixel(1).unwrap(), pool: "pool-a".into(),
                center: "a".into(), unit: "unit".into(), market: "market".into() },
            queue: vec![schedule(), pending], stop: false, permit: None,
            computer: Default::default(), birth_study: Some(28),
        };
        b.prune_files(28 + TERM + 30);
        assert!(b.queue[1].births.is_empty());
        b.prune_files(28 + TERM + 110);
        assert_eq!(b.queue.len(), 1);
        assert!(b.queue[0].cross_district());
        assert!(b.queue[0].birth_table.is_none());
    }
}
