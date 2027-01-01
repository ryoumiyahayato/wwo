use super::super::finance::private_credit::BankStatus;
use super::*;
use crate::l0_seasons::Shock;
use std::borrow::Cow;
use rayon::prelude::*;
fn bp(n: f64, d: f64) -> u32 {
    if d > 0. {
        (n / d * 10_000.).clamp(0., u32::MAX as f64) as u32
    } else {
        0
    }
}
impl Indicators {
    fn food_buffered(&self) -> bool {
        self.stock_days >= 4. || self.nutrition_bp >= 9500
    }

    pub(in crate::formal_bootstrap) fn acute_food_shortage(&self) -> bool {
        self.nutrition_bp < 8000 || self.stock_days < 2. && self.price_bp >= 13_500
    }
}

impl InitialWorld {
    // A poor harvest alone is buffered by stores or imports. Warn early only
    // when both parts of the existing food-cover recovery test still fail.
    pub(in crate::formal_bootstrap) fn harvest_warning(
        &self,
        district: AdminId,
        boundary_day: i64,
        food: &Indicators,
    ) -> Option<Shock> {
        if boundary_day <= 0 || food.food_buffered() {
            return None;
        }
        let crop = self.district_crop_day(district, boundary_day - 1)?;
        crop.severe_loss.then_some(crop.shock)
    }

    fn crisis_government_for_unit(&self, unit: &str) -> Option<&str> {
        let polity = self.sources.polities.get(unit)?;
        let mut owner = self
            .organization_directory
            .governments
            .for_polity(&polity.runtime_id())?;
        while let Some(next) = self.political_successor(owner) {
            owner = next;
        }
        Some(owner)
    }
    /// Live sensor readings, also used by headless diagnostics. No cached HUD values.
    pub fn dynamic_crisis_signals(&self) -> Vec<Signal> {
        let Some(book) = self.administrative_market_book.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(book.districts.len() * 2);
        let mut national = BTreeMap::<&str, (f64, f64, f64)>::new();
        let mut labor_activity = BTreeMap::<AdminId, u32>::new();
        for action in self.character_action_records() {
            use super::super::character_actions::{ActionOutcome, CharacterAction};
            if action.outcome != ActionOutcome::Succeeded
                || !action.completed_minute.is_some_and(|minute| {
                    (0..14 * 1440).contains(&(self.clock.snapshot().total_minutes - minute))
                })
            {
                continue;
            }
            let CharacterAction::Organize { organization } = &action.order else {
                continue;
            };
            let Some(civic) = self.civic_organization(organization) else {
                continue;
            };
            if civic.organization_kind
                == super::super::organization_registration::OrganizationKind::LaborUnion
                || ["socialist", "syndicalist", "anarchist"].contains(&civic.ideology_tag.as_str())
            {
                if let Some(district) = civic.district_id {
                    *labor_activity.entry(district).or_default() += 1;
                }
            }
        }
        let mut firms = BTreeMap::<AdminId, u32>::new();
        for (p, _) in self
            .industrial_plants()
            .filter(|(p, _)| !p.inputs.is_empty())
        {
            *firms.entry(p.district_id).or_default() += 1;
        }
        // Country pressure is the mean of observed administrative districts.
        let start = std::time::Instant::now();
        let labor_districts = self.organized_workplaces();
        crate::formal_bootstrap::step::detail_since("crisis.workplaces", start);
        let start = std::time::Instant::now();
        let crisis_effects = self.district_crisis_effects();
        let mut food_by_center = BTreeMap::new();
        let mut government_by_unit = BTreeMap::new();
        let mut districts = Vec::with_capacity(book.districts.len());
        for (&district, (center, _scope)) in &book.districts {
            let Some(node) = self.macro_economy.local.get(center) else {
                continue;
            };
            let owner = self
                .administration()
                .get(district)
                .and_then(|r| r.controlling_government_org_id.as_deref())
                .or_else(|| *government_by_unit.entry(node.unit.as_str())
                    .or_insert_with(|| self.crisis_government_for_unit(&node.unit)));
            let Some(owner) = owner else {
                continue;
            };
            let (stock_days, price_bp) = *food_by_center.entry(center.as_str())
                .or_insert_with(|| self.macro_economy.crisis_food_metrics(center));
            districts.push((district, center, node, owner, stock_days, price_bp));
        }
        // District indicators are independent. National sums and the sequence of
        // news, watches and government responses must follow district ID order.
        crate::formal_bootstrap::step::detail_since("crisis.food", start);
        let start = std::time::Instant::now();
        let read_ideology = self.crisis_ideology_reader();
        let readings: Vec<_> = districts.into_par_iter().map(|(district, center, node, owner, stock_days, price_bp)| {
            #[cfg(test)] crate::formal_bootstrap::step::settlement_tests::worker(3);
            let (crisis_unrest, ideology_shift) = crisis_effects(district);
            let unrest = (i32::from(node.unrest_bp())
                + i32::from(self.war_unrest_bp(district))
                + crisis_unrest)
            .clamp(0, 10_000) as u16;
            let ideology = read_ideology(district, ideology_shift);
            let real = node
                .class_accounts
                .and_then(|a| {
                    a[0].basic_cost_centimes
                        .map(|cost| bp(a[0].income, cost as f64))
                })
                .unwrap_or(10_000);
            let indicators = Indicators {
                stock_days,
                price_bp,
                nutrition_bp: (node.nutrition.clamp(0., 1.) * 10_000.) as u16,
                unrest_bp: unrest,
                real_wage_bp: real,
                socialist_bp: ideology.map_or(0, |v| v[3]),
                labor_actions_14d: labor_activity.get(&district).copied().unwrap_or(0),
                firms: firms.get(&district).copied().unwrap_or(0),
                ..Default::default()
            };
            let famine = Signal {
                kind: CrisisKind::Famine,
                scope: Scope::District(district),
                government: owner.to_owned(),
                center: Some(center.clone()),
                leader: None,
                // The population settlement starts excess famine mortality below
                // 0.8 nutrition. Failed purchasing power can reach that state
                // without an expensive food quote, so price stress is not a veto.
                stressed: node.residents_served > 0.
                    && (indicators.acute_food_shortage()
                        || self.harvest_warning(district, self.clock.current_day(), &indicators).is_some()),
                // Flow-fed markets can support full rations without accumulating
                // four days of idle stock. Require sustained actual nourishment
                // and normalized prices before clearing such a crisis.
                recovered: indicators.nutrition_bp >= 8000
                    && indicators.food_buffered()
                    && price_bp <= 12_000,
                indicators: indicators.clone(),
            };
            let labor = labor_districts.get(&district);
            let organized = labor.is_some_and(|r| r.underpaid() || r.radical() || r.unsafe_watch);
            let mut labor_indicators = indicators;
            if let Some(r) = labor {
                labor_indicators.labor_ration_centimes = r.ration;
                labor_indicators.radical_bp = r.radical_bp;
                if let Some((wage, ration)) = r.wage.zip(r.ration) {
                    labor_indicators.real_wage_bp = (i128::from(wage) * 10_000 / i128::from(ration))
                        .min(i128::from(u32::MAX)) as u32;
                }
            }
            let strike = Signal {
                kind: CrisisKind::GeneralStrike,
                scope: Scope::District(district),
                government: owner.to_owned(),
                center: Some(center.clone()),
                leader: labor.map(|r| r.union_id.clone()),
                stressed: organized,
                // Missing observations after a walkout do not mean wages recovered.
                recovered: labor.is_none_or(|r| !r.radical() && !r.unsafe_watch && r.wage.zip(r.ration)
                    .is_some_and(|(wage, need)| wage >= need)),
                indicators: labor_indicators,
            };
            (famine, strike, owner, ideology, unrest)
        }).collect();
        crate::formal_bootstrap::step::detail_since("crisis.districts", start);
        for (famine, strike, owner, ideology, unrest) in readings {
            out.push(famine);
            out.push(strike);
            // Unknown ideology is not invented as zero radicalism.
            if let Some(v) = ideology {
                let weight = 1.;
                let n = national.entry(owner).or_default();
                n.0 += weight;
                n.1 += weight * f64::from(unrest);
                n.2 += weight * f64::from(v[2] + v[3]);
            }
        }
        for (owner, (weight, unrest, radical)) in national {
            let unrest = (unrest / weight) as u16;
            let radical = (radical / weight) as u16;
            let war = self.war_exhaustion(owner).map_or(0, |w| w.war_exhaustion);
            out.push(Signal {
                kind: CrisisKind::RevolutionaryUpheaval,
                scope: Scope::Government(owner.to_owned()),
                government: owner.to_owned(),
                center: None,
                leader: None,
                indicators: Indicators {
                    unrest_bp: unrest,
                    radical_bp: radical,
                    war_exhaustion_bp: war,
                    ..Default::default()
                },
                stressed: war >= 6500 && unrest >= 6500 && radical >= 5500,
                recovered: war <= 4000 || unrest <= 3500 || radical <= 3500,
            });
        }
        let credit = self.private_credit();
        let day = self.clock.current_day();
        let mut recent_cases = BTreeMap::<&str, usize>::new();
        for case in credit.bankruptcies().filter(|case| day - case.opened_day < 14) {
            *recent_cases.entry(case.organization.as_str()).or_default() += 1;
        }
        let mut loan_totals = BTreeMap::<&str, (i128, i128)>::new();
        let mut lender_cases = BTreeMap::<&str, BTreeSet<&str>>::new();
        for (bank, prior) in &credit.loan_carry {
            for borrower in prior.borrowers.keys().filter(|b| recent_cases.contains_key(b.as_str())) {
                lender_cases.entry(bank).or_default().insert(borrower);
            }
        }
        for loan in credit.loans() {
            let lender = loan.order.lender.as_str();
            if !loan.closed {
                let totals = loan_totals.entry(lender).or_default();
                let principal = i128::from(loan.remaining_principal);
                totals.0 += principal;
                if loan.overdue(day) { totals.1 += principal; }
            }
            let borrower = loan.order.borrower.as_str();
            if recent_cases.contains_key(borrower) {
                lender_cases.entry(lender).or_default().insert(borrower);
            }
        }
        for b in credit.banks() {
            let Some(org) = self.organization(&b.organization) else {
                continue;
            };
            let Some(owner) = self.crisis_government_for_unit(&org.unit) else {
                continue;
            };
            let (total, late) = loan_totals.get(b.organization.as_str()).copied().unwrap_or_default();
            let cash = self
                .ledger
                .default_account(&b.owner())
                .map_or(0, |a| a.cash);
            let npl = if total > 0 {
                (late * 10_000 / total) as u16
            } else {
                0
            };
            let cover = (i128::from(cash) * 10_000 / i128::from(b.reserve_commitment().max(1)))
                .min(u32::MAX as i128) as u32;
            let failed = lender_cases.get(b.organization.as_str()).into_iter().flatten()
                .map(|borrower| recent_cases[borrower]).sum::<usize>() as u32;
            let funded = b.capital_paid > 0 || b.deposit_total() > 0 || total > 0;
            out.push(Signal {
                kind: CrisisKind::BankingPanic,
                scope: Scope::Bank(b.organization.clone()),
                government: owner.to_owned(),
                center: None,
                leader: None,
                indicators: Indicators {
                    npl_bp: npl,
                    reserve_cover_bp: cover,
                    bankruptcies: failed,
                    ..Default::default()
                },
                stressed: funded
                    && b.status != BankStatus::Closed
                    && (npl >= 2000 || cover < 10_000 || failed >= 3),
                recovered: b.status == BankStatus::Closed
                    || npl <= 1000
                        && cover >= 12_500
                        && failed <= 1
                        && b.status == BankStatus::Operating,
            });
        }
        // Compare actual output with the WHOLE national output, including unnamed
        // producers. Idle nominal capacity cannot create apparent market power.
        let mut operators = BTreeMap::new();
        for site in credit.sites() {
            operators.entry(site.firm.as_str()).or_insert(site.operator.as_str());
        }
        let mut supply = BTreeMap::<(&str, &str), BTreeMap<Cow<'_, str>, f64>>::new();
        for (plant, _) in self.industrial_plants() {
            let firm = plant.firm();
            let owner = operators.get(firm.as_str()).copied()
                .map_or_else(|| Cow::Owned(plant.organization()), Cow::Borrowed);
            let batches = self
                .enterprises
                .industry_daily_batches
                .get(&firm)
                .copied()
                .unwrap_or(0) as f64;
            for (good, q) in &plant.outputs {
                if ![
                    "steel",
                    "coal",
                    "machinery",
                    "small_arms",
                    "flour",
                    "textiles",
                    "paper",
                    "refined_petroleum",
                ]
                .contains(&good.as_str())
                {
                    continue;
                }
                *supply
                    .entry((plant.polity.as_str(), good.as_str()))
                    .or_default()
                    .entry(owner.clone())
                    .or_default() += batches * *q as f64 / 1000.;
            }
        }
        for ((unit, good), owners) in supply {
            let Some(government) = self.crisis_government_for_unit(unit) else {
                continue;
            };
            let market = &self.macro_economy.markets()[unit].commodities[good];
            let total = owners.values().sum::<f64>().max(market.produced);
            let Some((leader, &largest)) = owners
                .iter()
                .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.cmp(a.0)))
            else {
                continue;
            };
            let share = bp(largest, total).min(10_000) as u16;
            let base = self.macro_economy.crisis_base_price(good).unwrap_or(1);
            let price = bp(market.price_centimes as f64, base as f64);
            out.push(Signal {
                kind: CrisisKind::IndustrialMonopoly,
                scope: Scope::Commodity { unit: unit.to_owned(), good: good.to_owned() },
                government: government.to_owned(),
                center: None,
                leader: Some(leader.as_ref().to_owned()),
                indicators: Indicators {
                    concentration_bp: share,
                    price_bp: price,
                    ..Default::default()
                },
                stressed: share >= 6500 && price >= 13_000,
                recovered: share <= 5000 || price <= 11_500,
            });
        }
        out
    }
}
