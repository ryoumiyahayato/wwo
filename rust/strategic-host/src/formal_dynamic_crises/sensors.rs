use super::super::finance::private_credit::BankStatus;
use super::*;
// Wave 7-B: retail stock can remain unsold while residents cannot afford food.
// Match the 80% nutrition threshold used by demographic excess mortality;
// five entry days and seven recovery days are still enforced by CrisisKind.
const FAMINE_ENTRY_NUTRITION_BP: u16 = 8_000;
const FAMINE_RECOVERY_NUTRITION_BP: u16 = 9_500;
fn bp(n: f64, d: f64) -> u32 {
    if d > 0. {
        (n / d * 10_000.).clamp(0., u32::MAX as f64) as u32
    } else {
        0
    }
}
impl InitialWorld {
    pub(super) fn crisis_government_for_unit(&self, unit: &str) -> Option<String> {
        let polity = self.sources.polities.get(unit)?;
        let mut owner = self
            .organization_directory
            .governments
            .for_polity(&polity.runtime_id())?;
        while let Some(next) = self.political_successor(owner) {
            owner = next;
        }
        Some(owner.into())
    }
    /// Live sensor readings, also used by headless diagnostics. No cached HUD values.
    pub fn dynamic_crisis_signals(&self) -> Vec<Signal> {
        let mut out = Vec::new();
        let Some(book) = self.administrative_market_book.as_ref() else {
            return out;
        };
        let mut national = BTreeMap::<String, (f64, f64, f64)>::new();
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
        for (&district, (center, _scope)) in &book.districts {
            let Some(node) = self.macro_economy.local.get(center) else {
                continue;
            };
            let owner = self
                .administration()
                .get(district)
                .and_then(|r| r.controlling_government_org_id.clone())
                .or_else(|| self.crisis_government_for_unit(&node.unit));
            let Some(owner) = owner else {
                continue;
            };
            let (stock_days, price_bp) = self.macro_economy.crisis_food_metrics(center);
            let unrest = (i32::from(node.unrest_bp())
                + i32::from(self.war_unrest_bp(district))
                + self.crisis_unrest_bp(district))
            .clamp(0, 10_000) as u16;
            let ideology = self.district_ideology_bps(district).ok();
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
            out.push(Signal {
                kind: CrisisKind::Famine,
                scope: Scope::District(district),
                government: owner.clone(),
                center: Some(center.clone()),
                leader: None,
                stressed: node.residents_served > 0.
                    && (indicators.nutrition_bp < FAMINE_ENTRY_NUTRITION_BP
                        || (stock_days < 2. && price_bp >= 13_500)),
                // Available but unaffordable food cannot end a famine. Conversely,
                // flow-fed markets need not accumulate four idle days of food:
                // sustained actual nourishment and normalized prices suffice.
                recovered: indicators.nutrition_bp >= FAMINE_RECOVERY_NUTRITION_BP
                    && price_bp <= 12_000,
                indicators: indicators.clone(),
            });
            out.push(Signal {
                kind: CrisisKind::GeneralStrike,
                scope: Scope::District(district),
                government: owner.clone(),
                center: Some(center.clone()),
                leader: None,
                stressed: indicators.firms >= 2
                    && unrest >= 6000
                    && (real < 9000 || indicators.labor_actions_14d >= 3),
                recovered: unrest <= 3500 || (real >= 10_500 && indicators.labor_actions_14d <= 1),
                indicators,
            });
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
            let war = self.war_exhaustion(&owner).map_or(0, |w| w.war_exhaustion);
            out.push(Signal {
                kind: CrisisKind::RevolutionaryUpheaval,
                scope: Scope::Government(owner.clone()),
                government: owner,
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
        for b in self.private_credit().banks() {
            let Some(org) = self.organization(&b.organization) else {
                continue;
            };
            let Some(owner) = self.crisis_government_for_unit(&org.unit) else {
                continue;
            };
            let (total, late) = self
                .private_credit()
                .loans()
                .filter(|l| l.order.lender == b.organization && !l.closed)
                .fold((0i128, 0i128), |(t, n), l| {
                    (
                        t + i128::from(l.remaining_principal),
                        n + if l.overdue(self.clock.current_day()) {
                            i128::from(l.remaining_principal)
                        } else {
                            0
                        },
                    )
                });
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
            let failed = self
                .private_credit()
                .bankruptcies()
                .filter(|c| {
                    self.clock.current_day() - c.opened_day < 14
                        && self.private_credit().loans().any(|l| {
                            l.order.lender == b.organization && l.order.borrower == c.organization
                        })
                })
                .count() as u32;
            let funded = b.capital_paid > 0 || b.deposit_total() > 0 || total > 0;
            out.push(Signal {
                kind: CrisisKind::BankingPanic,
                scope: Scope::Bank(b.organization.clone()),
                government: owner,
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
        let mut supply = BTreeMap::<(String, String), BTreeMap<String, f64>>::new();
        for (plant, _) in self.industrial_plants() {
            let financed = self
                .private_credit()
                .sites()
                .find(|s| s.firm == plant.firm());
            let owner = financed.map_or_else(|| plant.organization(), |s| s.operator.clone());
            let batches = self
                .enterprises
                .industry_daily_batches
                .get(&plant.firm())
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
                    .entry((plant.polity.clone(), good.clone()))
                    .or_default()
                    .entry(owner.clone())
                    .or_default() += batches * *q as f64 / 1000.;
            }
        }
        for ((unit, good), owners) in supply {
            let Some(government) = self.crisis_government_for_unit(&unit) else {
                continue;
            };
            let market = &self.macro_economy.markets()[&unit].commodities[&good];
            let total = owners.values().sum::<f64>().max(market.produced);
            let Some((leader, &largest)) = owners
                .iter()
                .max_by(|a, b| a.1.total_cmp(b.1).then_with(|| b.0.cmp(a.0)))
            else {
                continue;
            };
            let share = bp(largest, total).min(10_000) as u16;
            let base = self.macro_economy.crisis_base_price(&good).unwrap_or(1);
            let price = bp(market.price_centimes as f64, base as f64);
            out.push(Signal {
                kind: CrisisKind::IndustrialMonopoly,
                scope: Scope::Commodity { unit, good },
                government,
                center: None,
                leader: Some(leader.clone()),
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
