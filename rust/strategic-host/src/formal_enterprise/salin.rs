//! Salin, Yuzovka and Yenangyaung carry opening crew patterns on the original equipment.
//! Added units use the catalogue. A completed conversion retires the pattern.
use super::{IndustrialPlant, Line, SiteRecord, MacroEconomy};
use crate::tech_pm::{catalog, ProductionMethod};

pub(super) const KEY: &str = "salin_solvay";
pub(super) const METHOD: &str = "chemical_works.solvay";
const DISTRICT: &str = "administrative_region:france_arrondissement_132";
const UNITS: i64 = 10;
pub(super) const FURNACE: &str = "new_russia_yuzovka";
pub(super) const MACHINE: &str = "bosse_gennefeld";
const FURNACE_BATCHES: i64 = 6 * 18;

fn donbas(key: &str, recipe: &str, polity: &str, district: &str, pool: &str) -> bool {
    matches!((key, recipe), (FURNACE, "blast_furnace") | (MACHINE, "machine_works"))
        && polity == "russian_empire" && district == "administrative_region:ristat_district_504"
        && pool == "administrative_region:ristat_province_54"
}

pub(super) fn valid_donbas(row: &SiteRecord, key: &str) -> bool {
    row.key == key && donbas(&row.key, &row.recipe, &row.polity, &row.district, &row.labor_pool)
        && row.daily_capacity == (if key == FURNACE { FURNACE_BATCHES } else { 2 })
        && row.crew_from_unclassified == 0 && row.opening_stock_milli.is_empty()
}

fn anchored(key: &str, recipe: &str, polity: &str, district: &str, pool: &str) -> bool {
    key == KEY && recipe == "chemical_works" && polity == "country_fra"
        && district == DISTRICT && pool == DISTRICT
}

pub(super) fn valid_record(row: &SiteRecord) -> bool {
    anchored(&row.key, &row.recipe, &row.polity, &row.district, &row.labor_pool)
        && row.daily_capacity == UNITS && row.crew_from_unclassified == 0
        && row.opening_stock_milli.is_empty()
}

impl IndustrialPlant {
    pub(crate) fn clichy_meter(&self) -> bool {
        self.clichy_original.is_some() && self.key == "paris_clichy_1890"
            && self.recipe == "thermal_power" && self.polity == "country_fra"
            && self.district == "administrative_region:france_arrondissement_751"
            && self.labor_pool == self.district
    }

    pub fn shared_crew(&self) -> bool {
        self.clichy_original == Some(true) && self.clichy_meter()
    }

    pub(crate) fn crew_runs(&self, batches: i64) -> i64 {
        if batches <= 0 { return 0; }
        1 + (batches - self.salin_first_batches()).max(0)
    }

    pub(crate) fn salin_site(&self) -> bool {
        anchored(&self.key, &self.recipe, &self.polity, &self.district, &self.labor_pool)
    }

    pub(crate) fn donbas_site(&self) -> bool {
        donbas(&self.key, &self.recipe, &self.polity, &self.district, &self.labor_pool)
    }

    pub(crate) fn kharkov_site(&self) -> bool {
        self.key == "kharkov_locomotive" && self.recipe == "railway_works"
            && self.polity == "russian_empire" && self.district_id.index() == 846
            && self.district == "administrative_region:ristat_district_483"
            && self.labor_pool == "administrative_region:ristat_province_52"
    }

    pub(crate) fn chemnitz_site(&self) -> bool {
        self.key == "hartmann_chemnitz" && self.recipe == "machine_works"
            && self.polity == "german_empire" && self.district_id.index() == 2879
            && self.district == "modern_admin1_fallback:DEU-1601:german_empire"
            && self.labor_pool == "administrative_region:germany_sachsen"
    }

    pub(crate) fn historical_operator_site(&self) -> bool {
        self.chemnitz_site() || self.salin_site() || self.donbas_site() || self.kharkov_site() || self.clichy_meter()
            || self.rangoon_site() || self.langkat_site() || self.assam_site() || self.eisenschmidt_site()
            || self.namdang_site() || self.newark_tools_site() || self.kashiwazaki_site() || self.requires_still_market()
    }

    pub(crate) fn historical_staff_site(&self) -> bool {
        self.black_town_crew || self.bayonne_crew || self.requires_still_market() || self.salin_site() || (self.key == FURNACE && self.donbas_site())
            || (self.key == super::rangoon::FIELD && self.rangoon_site())
    }

    fn original_units(&self) -> i64 {
        if self.bayonne_crew { return 2; }
        if self.black_town_crew || self.requires_still_market() || self.key == super::rangoon::FIELD { return 1; }
        if self.key == FURNACE { FURNACE_BATCHES } else { UNITS }
    }

    fn original_crew(&self) -> i64 {
        if self.bayonne_crew { return 9; }
        if self.black_town_crew || self.campina_site() { return 34; }
        if self.key == super::rangoon::FIELD { return 400; }
        if self.key == FURNACE { 30 } else { 25 }
    }

    pub(crate) fn opening_method_id(&self) -> &str {
        if self.salin_site() { METHOD } else { &self.recipe }
    }

    pub(super) fn apply_salin_staff(&mut self) {
        debug_assert!(self.historical_staff_site());
        let furnace = self.key == FURNACE;
        let field = self.key == super::rangoon::FIELD;
        let bayonne = self.bayonne_crew;
        let grozny = self.grozny_site();
        if let Some(kg) = self.regional_kerosene_kg() {
            self.outputs.remove("industrial_chemicals");
            self.outputs.insert("kerosene".into(), kg);
        }
        let still = self.black_town_crew || bayonne || grozny || self.campina_site();
        let method = std::sync::Arc::make_mut(self.method.as_mut().expect("installed opening method"));
        debug_assert_eq!(method.id, if still { "oil_refinery" } else if furnace { "blast_furnace" } else if field { "oil_well" } else { METHOD });
        for job in &mut method.labor {
            job.workers = match (job.occupation_id.as_str(), job.skill_id.as_deref()) {
                // Baku oil report for 1895 pp. 213–214: 25 workers in year one.
                // Estimate one watch in catalogue proportions, no opening hires.
                ("laborer", None) if grozny => 15,
                ("skilled_worker", None) if grozny => 9,
                ("skilled_worker", Some("engineering")) if grozny => 1,
                // NJ 1899 throughput proxy, not the Bayonne plant roll.
                // 2,951 workers × 365 × 10 h / 1,599,794 t × 10 t / 8 h
                // gives 8.416 posts per original lot. Keep all three trades.
                ("laborer", None) if bayonne => 5,
                ("skilled_worker", None) if bayonne => 3,
                ("skilled_worker", Some("engineering")) if bayonne => 1,
                // Black Town's 1879 kerosene works: 68 on the 1893 roll.
                // Estimate one of two watches, apportioned by catalogue trade.
                // Câmpina estimates ceil(100/3) posts, also 20:12:2 from 540:310:50.
                // Keep eight effective hours and one batch across all stills.
                ("laborer", None) if still => 20,
                ("skilled_worker", None) if still => 12,
                ("skilled_worker", Some("engineering")) if still => 2,
                // Gazetteer XVI, pp.416–419: about 400 local employees.
                // Preserve the catalogue's 580:100 mix, without granting personnel.
                ("laborer", None) if field => 341,
                ("skilled_worker", None) if field => 59,
                ("laborer", None) if furnace => 24,
                ("skilled_worker", None) if furnace => 6,
                ("laborer", None) => 10,
                ("skilled_worker", None) => 12,
                ("skilled_worker", Some("engineering")) => 3,
                _ => unreachable!("unexpected opening occupation"),
            };
        }
        self.workers_per_batch = method.crew();
    }

    /// Only the original installation carries this projected bill of labor.
    /// A later switch back to the same method has the full catalogue crew.
    pub(crate) fn salin_expansion(&self) -> Option<&'static ProductionMethod> {
        if self.daily_capacity <= self.salin_units() { return None; }
        self.salin_added_method()
    }

    pub(crate) fn salin_added_method(&self) -> Option<&'static ProductionMethod> {
        if self.shared_crew() || !self.salin_original_staff() { return None; }
        Some(catalog().method(self.opening_method_id()).expect("registered opening method"))
    }

    /// Installed batches and crew per batch in dispatch order.
    pub fn production_crews(&self, units: i64) -> Vec<(i64, i64)> {
        let batches = units * self.shifts_per_line();
        if self.shared_crew() {
            let original = units.min(self.salin_units());
            let mut groups = vec![(original, self.workers_per_batch)];
            if units > original { groups.push((units - original, self.workers_per_batch)); }
            return groups;
        }
        if self.salin_original_staff() && units > self.salin_units() {
            let first = self.salin_first_batches();
            let extra = catalog().method(self.opening_method_id()).expect("registered opening method");
            vec![(first, self.workers_per_batch), (batches - first, extra.crew())]
        } else {
            vec![(batches, self.workers_per_batch)]
        }
    }

    pub(crate) fn salin_original_staff(&self) -> bool {
        // The projected method is never accepted from a serialized plant.
        self.shared_crew() || self.historical_staff_site() && self.method.as_ref()
            .is_some_and(|m| m.id == self.opening_method_id() && m.crew() == self.original_crew())
    }

    fn salin_units(&self) -> i64 {
        self.salin_transfer.map_or(self.original_units(), |(_, units)| units)
    }

    pub(crate) fn salin_batches_on(&self, day: i64) -> i64 {
        self.salin_transfer.filter(|(transfer, _)| day > *transfer)
            .map_or(self.original_units(), |(_, units)| units) * i64::from(catalog().method(self.opening_method_id()).expect("registered opening method").batches_per_day)
    }

    pub(crate) fn salin_first_batches(&self) -> i64 {
        self.salin_units().min(self.daily_capacity) * self.shifts_per_line()
    }

    pub(crate) fn salin_payroll_milli(&self, method: &ProductionMethod,
        terms: &crate::tech_pm::LocalTerms<'_>) -> Option<i128> {
        if !self.salin_original_staff() || method.id != self.opening_method_id() { return None; }
        let historical = self.method.as_ref()?;
        let total = i64::from(method.batches_per_day);
        let old = total.min(self.salin_first_batches());
        let old_runs = if self.shared_crew() { old.min(1) } else { old };
        let mut payroll = 0i128;
        for (bill, batches) in [(historical.as_ref(), old_runs), (method, total - old)] {
            for post in &bill.labor {
                let rate = (terms.hourly_wage_milli)(&post.occupation_id, post.skill_id.as_deref())
                    .filter(|rate| *rate > 0)?;
                payroll += i128::from(rate) * i128::from(post.workers)
                    * i128::from(bill.hours_per_worker) * i128::from(batches);
            }
        }
        Some(payroll)
    }

    /// Compute one cumulative bill, with both sections drawing from the same
    /// grants, warehouse, cash balance, workforce and account for the day.
    pub(crate) fn assigned_posts(&self, batches: i64, crew: i64) -> i64 {
        if self.shared_crew() { return self.crew_runs(batches) * crew; }
        let Some(extra) = self.salin_expansion() else { return batches * crew };
        let first = batches.min(self.salin_first_batches());
        first * crew + (batches - first) * extra.crew()
    }

    /// Ordinary posts, all skilled posts, and the engineering subset.
    /// The line retains the opening capacity. Project only the units proven
    /// by the completed batches, using the retained crew as of that shift.
    pub(crate) fn settled_trade_posts(&self, day: i64, batches: i64, actual: i64) -> Option<[i64; 3]> {
        let method = self.method.as_deref()?;
        if batches <= 0 || actual <= 0 || self.workers_per_batch <= 0 || self.shifts_per_line() <= 0 {
            return None;
        }
        let mut projected;
        let plant = if self.salin_original_staff() {
            projected = self.clone();
            projected.salin_transfer = self.salin_transfer.filter(|(when, _)| day > *when);
            projected.daily_capacity = 1 + (batches - 1) / self.shifts_per_line();
            &projected
        } else { self };
        let added = plant.salin_expansion();
        let first = if added.is_some() { batches.min(plant.salin_first_batches()) } else { batches };
        let runs = if plant.shared_crew() { plant.crew_runs(first) } else { first };
        let mut ordinary = 0i64;
        let mut skilled = 0i64;
        let mut engineers = 0i64;
        for (bill, n) in [(method, runs), (added.unwrap_or(method), batches - first)] {
            for job in &bill.labor {
                let count = n.checked_mul(i64::from(job.workers))?;
                if job.occupation_id == "skilled_worker" {
                    skilled = skilled.checked_add(count)?;
                    if job.skill_id.as_deref() == Some("engineering") {
                        engineers = engineers.checked_add(count)?;
                    }
                } else { ordinary = ordinary.checked_add(count)?; }
            }
        }
        if ordinary.checked_add(skilled)? != actual || method.crew() != plant.workers_per_batch
            || plant.assigned_posts(batches, plant.workers_per_batch) != actual { return None; }
        Some([ordinary, skilled, engineers])
    }

    pub(crate) fn training_pairs([ordinary, skilled, engineers]: [i64; 3]) -> [u64; 2] {
        let pairs = ordinary.min(skilled);
        [pairs as u64, engineers.min(pairs) as u64]
    }

    pub(crate) fn batches_for_posts(&self, posts: i64, crew: i64) -> i64 {
        if self.shared_crew() {
            return if posts < crew { 0 } else { self.salin_first_batches() + posts / crew - 1 };
        }
        let Some(extra) = self.salin_expansion() else { return posts / crew };
        let first = self.salin_first_batches().min(posts / crew);
        first + (posts - first * crew) / extra.crew()
    }

    /// Bound total employees and the ordinary posts that cannot be filled
    /// from the additional pool of certified skilled recruits.
    pub(crate) fn salin_regular_batches(&self, classified: i64, graduates: i64, watches: i64) -> i64 {
        let extra = self.salin_expansion().expect("mixed opening workforce");
        let ordinary = self.ordinary_posts();
        let added_ordinary = extra.labor.iter().filter(|j| j.occupation_id == "laborer")
            .map(|j| i64::from(j.workers)).sum::<i64>();
        let available = classified / watches;
        let first = self.salin_first_batches().min(available / ordinary);
        let by_ordinary = first + (available - first * ordinary) / added_ordinary;
        by_ordinary.min(self.batches_for_posts((classified + graduates) / watches, self.workers_per_batch))
    }

    pub(crate) fn salin_watch(&self, batches: i64) -> (usize, f64) {
        let extra = self.salin_expansion().expect("mixed opening workforce");
        let first = batches.min(self.salin_first_batches());
        let added = batches - first;
        let posts = self.ordinary_posts();
        let extra_posts = extra.labor.iter().filter(|j| j.occupation_id == "laborer")
            .map(|j| i64::from(j.workers)).sum::<i64>();
        let slots = first.min(self.salin_units()) * posts + added.min(self.daily_capacity - self.salin_units()) * extra_posts;
        (slots as usize, ((first * posts + added * extra_posts) * self.shift_hours()) as f64)
    }
}

#[cfg(test)]
#[test]
fn joint_salin_and_clichy_settled_trades() {
    fn opening(bytes: &[u8], district: u16) -> IndustrialPlant {
        #[derive(serde::Deserialize)]
        struct Sample { sites: Vec<SiteRecord> }
        let row = serde_json::from_slice::<Sample>(bytes).unwrap().sites.remove(0);
        let base = IndustrialPlant {
            method: None, branobel_original: false, unclassified_still_batches: 0,
            black_town_crew: false, bayonne_crew: false, half_rubber: false, rubber_offcut: false,
            balakhany_cost: None, clichy_original: (row.key == "paris_clichy_1890").then_some(true),
            salin_transfer: None, settlement_account: None, key: row.key, name: row.name,
            site_name: row.site_name, polity: row.polity, district: row.district,
            district_id: crate::administrative::AdminId::from_pixel(district).unwrap(),
            labor_pool: row.labor_pool, recipe: row.recipe, source: row.source,
            daily_capacity: row.daily_capacity, workers_per_batch: 0,
            crew_from_unclassified: row.crew_from_unclassified,
            inputs: Default::default(), outputs: Default::default(), opening_stock_milli: row.opening_stock_milli,
        };
        let mut plant = base.with_method(catalog().method(base.opening_method_id()).unwrap());
        if plant.historical_staff_site() { plant.apply_salin_staff(); }
        plant
    }
    let salin = opening(include_bytes!("../../../../data/world_map/historical/industrial_salin_solvay_v4.json"), 26);
    assert_eq!(salin.settled_trade_posts(1, 20, 500), Some([200, 300, 60]));
    let trades = salin.settled_trade_posts(1, 21, 1150).unwrap();
    assert_eq!(trades, [465, 685, 130]);
    assert_eq!(IndustrialPlant::training_pairs(trades), [465, 130]);
    assert_eq!(salin.settled_trade_posts(1, 21, 525), None);
    let station = opening(include_bytes!("../../../../data/world_map/historical/industrial_paris_clichy_v1.json"), 297);
    assert_eq!(station.settled_trade_posts(1, 1, 9), Some([6, 3, 1]));
    assert_eq!(station.settled_trade_posts(1, 10, 9), Some([6, 3, 1]));
    assert_eq!(station.settled_trade_posts(1, 10, 90), None);
    assert_eq!(station.settled_trade_posts(1, 11, 18), Some([12, 6, 2]));
}

/// The market rounds once on the full shift after applying both rates.
#[derive(Clone, Copy)]
pub(crate) struct ShiftPay {
    pub(crate) first: f64,
    pub(crate) shared: bool,
    pub(crate) added: Option<(i64, f64)>,
}

impl ShiftPay {
    pub(crate) fn joint_wage(self, plant: &IndustrialPlant) -> f64 {
        // Only additional stills sell the catalogue joint products.
        if plant.original_still_batches() > 0 { self.added.map_or(self.first, |(_, wage)| wage) }
        else { self.first }
    }

    pub(crate) fn total(self, batches: i64) -> f64 {
        if self.shared && batches > 0 {
            return self.first * (1 + (batches - self.added.unwrap().0).max(0)) as f64;
        }
        if let Some((limit, expanded)) = self.added.filter(|(limit, _)| batches > *limit) {
            self.first * limit as f64 + expanded * (batches - limit) as f64
        } else {
            self.first * batches as f64
        }
    }
}

impl MacroEconomy {
    pub(crate) fn shift_pay(&self, plant: &IndustrialPlant, center: &str, crew: i64, bp: u16) -> ShiftPay {
        let first = self.industrial_wage_bill(plant, center, crew, bp);
        if plant.shared_crew() {
            return ShiftPay { first, shared: true, added: Some((plant.salin_first_batches(), first)) };
        }
        let added = plant.salin_added_method().map(|extra| {
            let wages = self.pm_wages(center, &plant.recipe, bp);
            let pay = extra.labor.iter().map(|job| {
                let rate = wages(&job.occupation_id, job.skill_id.as_deref()).expect("catalogue occupation");
                f64::from(rate) * f64::from(job.workers) * f64::from(extra.hours_per_worker)
            }).sum::<f64>() / 1000.;
            (plant.salin_first_batches(), pay)
        });
        ShiftPay { first, added, shared: false }
    }
}

impl Line {
    pub(crate) fn project_salin_transfer(&mut self, credit: &crate::formal_bootstrap::finance::private_credit::PrivateCredit,
        still_credit: bool) {
        if !self.plant.historical_staff_site() && !self.plant.clichy_meter() { return; }
        let id = self.plant.organization();
        self.plant.salin_transfer = credit.cases.get(&id).and_then(|case| {
            case.acquirer.as_ref()?;
            let site = credit.sites.get(&id)?;
            // Later purchases raise both counts. Remove those purchases before
            // assigning the usable units to the original installation.
            let added = credit.site_carry.get(&id).and_then(|c| c.takeover_peak)
                .map_or(0, |peak| site.peak_capacity.saturating_sub(peak).max(0));
            let retained = site.daily_capacity.saturating_sub(added);
            let units = if retained > 0 { retained } else {
                // Liquidation zeroes today's capacity, but historical shifts still exist.
                site.peak_capacity.saturating_sub(added).saturating_mul(7) / 10
            };
            Some((case.resolved_day?, units.clamp(1, self.plant.original_units())))
        });
        // Apply the same resolved transfer to the installed bill used outside
        // dispatch. A later purchase adds a catalogue line, never an old still.
        if still_credit && self.plant.bayonne_crew && self.plant.unclassified_still_batches == 2
            && matches!(self.plant.salin_transfer, Some((_, 1))) {
            self.plant.unclassified_still_batches = 1;
        }
    }

    /// A job signed at day close follows that day's production.
    pub(crate) fn salin_original_on(&self, day: i64) -> bool {
        (self.plant.historical_staff_site() || self.plant.clichy_meter()) && self.state.contracts().next()
            .is_none_or(|j| day <= j.started_minute / crate::formal_clock::MINUTES_PER_DAY)
    }

    pub(crate) fn staff_ceiling(&self, capacity: i64) -> i64 {
        if !self.plant.historical_staff_site() { return capacity * self.max_staff(); }
        self.installed().enumerate().map(|(index, m)| {
            let old = if index == 0 { capacity.min(self.plant.salin_units()) } else { 0 };
            (old * self.plant.original_crew() + (capacity - old) * m.crew()) * i64::from(m.batches_per_day)
        }).max().unwrap_or(0)
    }

    pub(crate) fn salin_credit_posts(&self, day: i64, batches: i64, method: &ProductionMethod) -> i64 {
        let old = if self.salin_original_on(day) {
            batches.min(self.plant.salin_batches_on(day))
        } else { 0 };
        if self.plant.clichy_meter() {
            return (old.min(1) + batches - old) * method.batch(self.plant.batch_scale()).crew();
        }
        old * self.plant.original_crew() + (batches - old) * method.crew()
    }
}
