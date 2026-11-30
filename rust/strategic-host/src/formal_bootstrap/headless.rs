//! Read-only observations of the ordinary formal opening and its day settlements.
use super::{finance::private_credit::EnterpriseStatus, invalid, InitialWorld, MINUTES_PER_DAY};
use std::{collections::BTreeMap, io};

pub type Snapshot = BTreeMap<String, String>;
pub const POWERS: [&str; 7] = ["british_isles_1900", "country_fra", "german_empire", "russian_empire",
    "qing_empire", "empire_of_japan", "united_states_1900"];
const GOODS: [&str; 4] = ["wheat", "coal", "pig_iron", "cotton_cloth"];

// Resident accounting roots are disjoint. Transcontinental accounts are grouped
// by metropolitan region (Russia in Europe, Ottoman Empire in Asia).
fn continent(unit: &str) -> io::Result<&'static str> {
    let c = match unit {
        "united_states_1900" | "dominion_of_canada" | "mexican_republic" | "colony_of_newfoundland" |
        "cuba_occupation_1900" | "haiti_1900" | "dominican_republic_1900" | "guatemala_1900" |
        "honduras_1900" | "el_salvador_1900" | "nicaragua_1900" | "costa_rica_1900" |
        "cshapes_gw_3" | "cshapes_gw_6" | "cshapes_gw_31" | "cshapes_gw_51" |
        "cshapes_gw_52" | "cshapes_gw_53" | "cshapes_gw_66" | "cshapes_gw_80" => "north_america",
        "brazil_1900" | "argentina_1900" | "chile_1900" | "republic_of_colombia_1900" |
        "venezuela_1900" | "peru_1900" | "bolivia_1900" | "paraguay_1900" | "uruguay_1900" | "ecuador_1900" => "south_america",
        "south_african_republic" | "orange_free_state" | "ethiopian_empire" | "moroccan_sultanate" |
        "khedivate_of_egypt" | "congo_free_state" | "sultanate_of_zanzibar" | "republic_of_liberia" |
        "beylicate_of_tunis" | "cshapes_gw_402" | "cshapes_gw_561" | "cshapes_gw_562" |
        "cshapes_gw_570" | "cshapes_gw_580" | "cshapes_gw_585" | "cshapes_gw_590" => "africa",
        "australia_colonies_1900" | "cshapes_gw_4" | "cshapes_gw_920" | "cshapes_gw_950" => "oceania",
        "qing_empire" | "empire_of_japan" | "ottoman_empire" | "cshapes_gw_750" | "persia_qajar" |
        "korean_empire" | "kingdom_of_siam" | "emirate_of_afghanistan" | "kingdom_of_nepal" |
        "sultanate_of_muscat_oman" | "kingdom_of_bhutan" | "cshapes_gw_780" | "cshapes_gw_840" |
        "cshapes_gw_850" | "taiwan_under_japan" => "asia",
        "british_isles_1900" | "german_empire" | "russian_empire" | "country_fra" | "austria_hungary" |
        "kingdom_of_italy" | "kingdom_of_spain" | "kingdom_of_netherlands" | "kingdom_of_belgium" |
        "sweden_norway_union" | "kingdom_of_portugal" | "kingdom_of_romania" | "kingdom_of_greece" |
        "kingdom_of_serbia" | "principality_of_bulgaria" | "kingdom_of_denmark" | "swiss_confederation" |
        "kingdom_of_luxembourg" | "principality_of_montenegro" | "cshapes_gw_338" |
        "statistical_area:bosnia_herzegovina_1900" | "iceland_under_denmark" => "europe",
        _ => return Err(invalid(format!("missing continent for population or shipping account {unit}"))),
    };
    Ok(c)
}

fn valid_commodity(c: &crate::formal_macro::CommodityState) -> bool {
    c.price_centimes > 0 && c.inventory >= -0.0001
        && [c.inventory, c.demanded, c.produced, c.consumed, c.unmet, c.imports, c.exports]
            .iter().all(|v| v.is_finite())
}

impl InitialWorld {
    pub fn advance_headless_day(&mut self) -> io::Result<()> {
        let target = (self.clock.current_day() + 1) * MINUTES_PER_DAY;
        while self.clock.snapshot().total_minutes < target {
            let clock = self.clock.snapshot();
            let minutes = target - clock.total_minutes;
            if self.land_battle_in_progress() {
                let steps = (minutes as u64 * 60_000 - u64::from(clock.subminute_millis)) / 50;
                self.advance_active_land_battle(steps.min(1200), None, Default::default())?;
            } else {
                self.advance_migrated_domains(minutes, &Default::default())?;
            }
            if self.clock.snapshot() == clock && !self.land_battle_in_progress() {
                return Err(invalid("formal clock stalled"));
            }
        }
        let (cash, budget) = self.ledger.cash_conservation();
        if cash != budget { return Err(invalid(format!("cash {cash} differs from budget {budget}"))); }
        for (unit, market) in self.macro_economy.markets() {
            if !market.gold_reserve_units.is_finite() || market.commodities.values().any(|c| !valid_commodity(c)) {
                return Err(invalid(format!("non-finite market state or nonpositive price at {unit}")));
            }
        }
        for (id, n) in &self.macro_economy.local {
            if [n.producer_cash, n.household_cash, n.nutrition, n.satisfaction, n.worked_hours,
                n.sales, n.income, n.residents_served].iter().any(|v| !v.is_finite())
                || n.class_accounts.iter().flatten().any(|a| [a.cash, a.income, a.spending].iter().any(|v| !v.is_finite()))
                || n.demographic_remainders.values().flatten().any(|v| !v.is_finite() || !(0.0..1.0).contains(v))
                || n.goods.values().any(|c| !valid_commodity(c))
                || n.input_orders.values().chain(n.export_bids.values()).chain(n.relief_food.values())
                    .any(|v| !v.is_finite()) {
                return Err(invalid(format!("invalid cash, population, quote or inventory in local market {id}")));
            }
        }
        if self.macro_economy.shipments().iter().chain(self.macro_economy.last_arrivals())
            .any(|s| !s.units.is_finite() || s.units <= 0.) {
            return Err(invalid("invalid physical shipment quantity"));
        }
        for loan in self.private_credit().loans() {
            if i128::from(loan.order.principal) != i128::from(loan.remaining_principal)
                + i128::from(loan.paid_principal) + i128::from(loan.written_off) {
                return Err(invalid(format!("loan principal reconciliation failed for {}", loan.order.id)));
            }
        }
        Ok(())
    }

    /// #352 contracts carry the contracting centers. Count dispatch once, including same-day deliveries.
    pub fn intercontinental_dispatches(&self) -> io::Result<u64> {
        let now = self.clock.current_hour();
        let mut count = 0;
        for s in self.macro_economy.shipments().iter().chain(self.macro_economy.last_arrivals()) {
            if s.dispatch_hour == now && s.carriage.as_ref().is_some_and(|c| c.centers.is_some())
                && continent(&s.origin)? != continent(&s.destination)? { count += 1; }
        }
        Ok(count)
    }

    pub fn observe_rations(&self) {
        for unit in ["country_fra","brazil_1900","argentina_1900","peru_1900","republic_of_colombia_1900","khedivate_of_egypt","congo_free_state","south_african_republic","united_states_1900","german_empire","qing_empire"] {
            let mut centers:Vec<_>=self.macro_economy.local.iter().filter(|(_,n)|n.unit==unit).collect();
            centers.sort_by(|a,b|b.1.residents_served.total_cmp(&a.1.residents_served));
            for (id,n) in centers.into_iter().take(6) {
                let kcal=|g:&str|match g {"wheat"|"pulses"=>3400.,"rice"=>3560.,"potatoes"=>770.,"rye"=>3380.,"maize"|"flour"=>3640.,"bread"=>2570.,"vegetable_oil"=>8840.,_=>0.};
                let mut out=0.;let mut eaten=0.;let mut desired=0.;let mut stocked=0.;
                for (g,r) in &n.goods {
                    let multiplier=kcal(g)*self.macro_economy.household_catalogue_rate(g).map_or(0.,|c| f64::from(c.mass_kg));
                    desired+=multiplier*r.demanded;eaten+=multiplier*r.consumed;out+=multiplier*r.produced;stocked+=multiplier*r.inventory;
                }
                let residents=n.residents_served.max(1.);
                let book=self.administrative_market_book().unwrap();
                let center=&book.nodes[id];
                let district_count=center.resources.districts.len();
                let land:f64=center.resources.districts.iter().map(|s|s.land).sum();
                let districts_with_hours=center.population.district_hours.len();
                let classes=center.population.classes;
                let hours=center.population.annual_civilian_labor_hours as f64/365./residents;
                let places:Vec<_>=book.pool_markets.iter().filter(|(_,m)|*m==id).map(|(pool,_)|pool).take(4).collect();
                eprintln!("GEO unit={unit} id={id} day={} people={residents:.0} land={land:.1} districts={district_count} located_work_districts={districts_with_hours} hours={hours:.2} classes={classes:?} pools={places:?}",self.clock.current_day());
                eprintln!("RATION day={} unit={unit} id={id} residents={:.0} nutrition={:.3} satisfied={:.3} famine={} work_per_person={:.3} income_per_person={:.4} household_float={:.2} producer_float={:.2} actual_kcal={:.0} desired_kcal={:.0} today_output_kcal={:.0} inventory_days={:.1}",
                    self.clock.current_day(),residents,n.nutrition,n.satisfaction,n.famine_deaths,n.worked_hours/residents,n.income/residents,n.household_cash/residents,n.producer_cash/residents,eaten/residents,desired/residents,out/residents,stocked/desired.max(1.));
            }
        }
    }

    pub fn productive_sites(&self) -> impl Iterator<Item = &str> {
        self.enterprises.industry_daily_batches.iter().filter(|(_, n)| **n > 0).map(|(id, _)| id.as_str())
    }

    pub fn macro_snapshot(&self) -> io::Result<Snapshot> {
        let mut row = Snapshot::new();
        row.insert("population_journal_events".into(), self.population.journal_revision().to_string());
        row.insert("construction_parcels".into(), self.ai_calendar.sites.slots.values().map(|s| s.len()).sum::<usize>().to_string());
        row.insert("construction_projects".into(), self.construction_records().count().to_string());
        let mut pop = BTreeMap::<_,u64>::new();
        for (unit, n) in self.population.totals().iter().chain(self.population.standalone_totals()) {
            *pop.entry(continent(unit)?).or_default() += n;
        }
        if pop.values().sum::<u64>() != self.population.global_total() {
            return Err(invalid("continent accounts differ from the live population ledger"));
        }
        row.insert("population_world".into(), self.population.global_total().to_string());
        for (c, n) in pop { row.insert(format!("population_{c}"), n.to_string()); }
        for id in POWERS {
            row.insert(format!("population_{id}"), self.population.population_total(id).ok_or_else(|| invalid(id))?.to_string());
        }
        let markets = self.macro_economy.markets();
        for good in GOODS {
            let prices: Vec<_> = markets.values().map(|m| m.commodities[good].price_centimes).collect();
            row.insert(format!("price_{good}"), (prices.iter().sum::<i64>() as f64 / prices.len() as f64).to_string());
            row.insert(format!("price_min_{good}"), prices.iter().min().unwrap().to_string());
            row.insert(format!("price_max_{good}"), prices.iter().max().unwrap().to_string());
        }
        // Totals include physical output from registered factories and the
        // other local processors. Registered plant-days are reported separately.
        for good in ["pig_iron","steel","cotton_cloth","machinery"] {
            let units=markets.values().map(|m|m.commodities[good].produced).sum::<f64>();
            row.insert(format!("physical_output_{good}"),units.to_string());
        }
        let mut funded = 0;
        let mut sovereigns = 0;
        let mut defaults = 0;
        let mut exhaustion = 0u64;
        for p in self.sources.polities.values().filter(|p| p.relationship == "independent_state") {
            sovereigns += 1;
            let gov = format!("organization:gov_{}", p.id);
            let cash = self.ledger.default_account(&gov).map_or(0, |a| a.cash);
            let debt: i128 = self.government_bonds(&gov).map(|b|
                i128::from(b.principal - self.bond_payments(&b.id).unwrap_or_default().principal)).sum();
            funded += usize::from(cash > 0);
            defaults += usize::from(self.fiscal_standing(&gov).is_some_and(|s| s.credit_bp < 10_000));
            exhaustion += self.war_exhaustion(&gov).map_or(0, |w| u64::from(w.war_exhaustion));
            row.insert(format!("cash_{}",p.id), cash.to_string());
            row.insert(format!("bond_debt_{}",p.id), debt.to_string());
        }
        let mut unrest = 0u64;
        let mut districts = 0;
        for (id, region) in &self.administrative_opening.market_regions {
            if region.level == 2 {
                if let Some(s) = self.administrative_state.get(*id) {
                    unrest += u64::from(s.unrest_bp);
                    districts += 1;
                }
            }
        }
        for id in POWERS {
            let nodes = || self.macro_economy.local.values().filter(|n| n.unit == id);
            let residents: f64 = nodes().map(|n| n.residents_served).sum();
            let nutrition: f64 = nodes().map(|n| n.residents_served * n.nutrition).sum();
            row.insert(format!("nutrition_{id}"), (nutrition / residents.max(1.)).to_string());
            row.insert(format!("famine_deaths_{id}"), nodes().map(|n| n.famine_deaths).sum::<u64>().to_string());
        }
        let shipments = self.macro_economy.shipments();
        row.insert("in_transit".into(), shipments.len().to_string());
        row.insert("arrivals_last_day".into(), self.macro_economy.last_arrivals().len().to_string());
        row.insert("max_delivery_days".into(), shipments.iter().map(|s| (s.arrival_hour-s.dispatch_hour)/24).max().unwrap_or(0).to_string());
        row.insert("famine_deaths".into(), self.macro_economy.local.values().map(|n| n.famine_deaths).sum::<u64>().to_string());
        row.insert("ledger_transactions".into(), self.ledger.transaction_count().to_string());
        let credit = self.private_credit();
        row.insert("bank_required_reserve".into(), credit.banks().map(|b| i128::from(b.required_reserve())).sum::<i128>().to_string());
        row.insert("bank_deposits".into(), credit.banks().map(|b| i128::from(b.deposit_total())).sum::<i128>().to_string());
        row.insert("loan_contracts".into(), credit.loans().count().to_string());
        row.insert("loans_disbursed".into(), credit.loans().map(|l| i128::from(l.order.principal)).sum::<i128>().to_string());
        row.insert("loans_repaid".into(), credit.loans().map(|l| i128::from(l.paid_principal)).sum::<i128>().to_string());
        row.insert("loans_written_off".into(), credit.loans().map(|l| i128::from(l.written_off)).sum::<i128>().to_string());
        row.insert("industry_batches".into(), self.industrial_plants().map(|(_, n)| i128::from(n)).sum::<i128>().to_string());
        row.insert("local_output_value".into(), markets.values().flat_map(|m| m.commodities.values())
            .map(|c| c.produced * c.price_centimes as f64).sum::<f64>().to_string());
        let outstanding: i128 = credit.loans().map(|l| i128::from(l.remaining_principal)).sum();
        let npl: i128 = credit.loans().filter(|l| l.overdue(self.clock.current_day())).map(|l| i128::from(l.remaining_principal)).sum();
        let reserves: i128 = credit.banks().map(|b| self.ledger.default_account(&b.owner()).map(|a| i128::from(a.cash))
            .ok_or_else(|| invalid("bank lacks a ledger account"))).sum::<io::Result<_>>()?;
        let closed: std::collections::BTreeSet<_> = credit.sites().filter(|s| s.status == EnterpriseStatus::Closed).map(|s| &s.organization).collect();
        let live = self.industrial_plants().filter(|(p,_)| !closed.contains(&p.organization())).count();
        let (cash, budget) = self.ledger.cash_conservation();
        let entities = self.identities.len() + markets.len() + self.macro_economy.local.len() + self.industrial_plants().count()
            + self.armies().len() + credit.banks().count() + credit.loans().filter(|l|!l.closed).count() + self.macro_economy.shipments().len();
        for (k,v) in [("sovereigns",sovereigns.to_string()),("funded_governments",funded.to_string()),("defaulted_governments",defaults.to_string()),
            ("unrest_bp",if districts == 0 { String::new() } else { (unrest as f64 / districts as f64).to_string() }),
            ("war_exhaustion_bp",(exhaustion as f64 / sovereigns as f64).to_string()),("districts",districts.to_string()),
            ("bank_reserves",reserves.to_string()),("banks",credit.banks().count().to_string()),("loan_principal",outstanding.to_string()),
            ("overdue_principal",npl.to_string()),("bankruptcies",credit.bankruptcies().count().to_string()),
            ("firms_live",live.to_string()),("plants_operating",self.enterprises.industry_daily_batches.values().filter(|n| **n > 0).count().to_string()),
            ("entities",entities.to_string()),("ledger_cash",cash.to_string()),("ledger_budget",budget.to_string())] { row.insert(k.into(),v); }
        Ok(row)
    }
}
