//! One jurisdiction, one assembly period. All rates are in basis points.
//! Only a paid service moves cash; voting on a budget is not an appropriation.
use std::collections::BTreeMap;

type Id = u64;
type Policy = [u16; 4]; // import tariff, domestic tax, labor protection, public spending share
const BP: u128 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    Wage,
    Smallholder,
    Artisan,
    Merchant,
    Owner,
}

#[derive(Clone, Copy)]
struct Group {
    class: Class,
    people: u64,
    // Scenario preference coordinates, not religion or ethnicity IDs.
    culture: u8,
    faith: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Exposure {
    tax_tolerance: u16,
    staple_share: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rules {
    classes: [Exposure; 5],
    low: Policy,
    high: Policy,
    step: Policy,
    fees: [u64; 4], // campaign, whip, trade delegation, bulletin
    campaign_gain: u16,
    absence_bp: u16,     // share of unwhipped faction votes that abstain
    influence: [u16; 3], // own constituency, targeted delegation, bulletin
    shock_cap_bp: u16,
}

#[derive(Clone, Copy)]
struct Market {
    staple_before_duty: u64,
    normal_landed: u64,
}

impl Market {
    fn pressure(self, tariff: u16) -> Result<u128, &'static str> {
        if self.normal_landed == 0 {
            return Err("unknown base price");
        }
        let landed = self.staple_before_duty as u128 * (BP + tariff as u128);
        let normal = self.normal_landed as u128 * BP;
        Ok(landed.saturating_sub(normal) * BP / normal)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Party,
    Faction,
    Association,
    SecretSociety,
    Underground,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Legal,
    SemiLegal,
    Underground,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Org {
    kind: Kind,
    status: Status,
    mandate: bool, // historical "faction" alone does not confer a seat
    program: Policy,
    appeal: [u16; 5],
    culture: u8,
    faith: u8,
    cash: u64, // centimes
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Campaign,
    Whip,
    Lobby(Id),
    Bulletin,
}

impl Org {
    fn represented(&self) -> bool {
        self.status == Status::Legal
            && self.mandate
            && matches!(self.kind, Kind::Party | Kind::Faction)
    }

    fn fee_slot(&self, action: Action) -> Result<usize, &'static str> {
        use self::Action::*;
        match (self.status, self.kind, action) {
            (Status::Legal, Kind::Party, Campaign) => Ok(0),
            (Status::Legal, Kind::Faction, Whip) if self.mandate => Ok(1),
            (Status::Legal, Kind::Association | Kind::SecretSociety, Lobby(_)) => Ok(2),
            (Status::SemiLegal | Status::Underground, _, Bulletin)
            | (_, Kind::Underground, Bulletin) => Ok(3),
            _ => Err("action not available"),
        }
    }

    // No opposition flag. Only programs offering actual relief gain from the shock.
    fn weight(&self, g: Group, x: Exposure, current: Policy, shock: u128, campaign: u16) -> u128 {
        let tax_stress = current[1].saturating_sub(x.tax_tolerance) as u128;
        let tax_cut = current[1].saturating_sub(self.program[1]) as u128;
        let food_stress = shock * x.staple_share as u128 / BP;
        let food_relief = current[0].saturating_sub(self.program[0]) as u128
            + self.program[3].saturating_sub(current[3]) as u128;
        let fit = (255 - g.culture.abs_diff(self.culture)) as u128
            + (255 - g.faith.abs_diff(self.faith)) as u128;
        1 + self.appeal[g.class as usize] as u128
            + fit
            + campaign as u128
            + (tax_stress * tax_cut + food_stress * food_relief) / BP
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Assembly {
    rules: Rules,
    current: Policy,
    bodies: BTreeMap<Id, Org>,
    service_provider: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Report {
    support: BTreeMap<Id, u64>,
    population: u64,
    represented: u64,
    voting: u64,
    fees_paid: u64,
    policy: Policy,
}

impl Assembly {
    fn cash(&self) -> u128 {
        self.service_provider as u128 + self.bodies.values().map(|o| o.cash as u128).sum::<u128>()
    }

    fn validate(&self) -> Result<(), &'static str> {
        let r = &self.rules;
        if self.bodies.is_empty()
            || r.fees.contains(&0)
            || r.absence_bp > 10_000
            || r.influence[0] == 0
            || r.classes
                .iter()
                .any(|x| x.tax_tolerance > 10_000 || x.staple_share > 10_000)
            || self
                .bodies
                .values()
                .any(|o| o.program.iter().any(|&p| p > 10_000))
            || (0..4).any(|k| {
                r.low[k] > self.current[k]
                    || self.current[k] > r.high[k]
                    || r.high[k] > 10_000
                    || r.step[k] == 0
            })
        {
            return Err("invalid rules, platform or opening policy");
        }
        Ok(())
    }

    // Each distinct person contributes once, irrespective of overlapping civic rosters.
    // Remainder ties go to stable organization IDs, never to insertion order.
    fn poll(
        &self,
        groups: &[Group],
        shock: u128,
        actions: &BTreeMap<Id, Action>,
    ) -> Result<(u64, BTreeMap<Id, u64>), &'static str> {
        let mut population = 0u64;
        let mut support = self
            .bodies
            .keys()
            .map(|&id| (id, 0u64))
            .collect::<BTreeMap<_, _>>();
        // Coalesce equal profiles first: splitting an input row must not
        // multiply its rounding remainder or bias single-person ties.
        let mut profiles = BTreeMap::new();
        for &g in groups {
            population = population
                .checked_add(g.people)
                .ok_or("population overflow")?;
            *profiles
                .entry((g.class, g.culture, g.faith))
                .or_insert(0u64) += g.people;
        }
        for ((class, culture, faith), people) in profiles {
            let g = Group {
                class,
                culture,
                faith,
                people,
            };
            let exposure = self.rules.classes[g.class as usize];
            let weights: Vec<_> = self
                .bodies
                .iter()
                .map(|(&id, o)| {
                    (
                        id,
                        o.weight(
                            g,
                            exposure,
                            self.current,
                            shock,
                            if actions.get(&id) == Some(&Action::Campaign) {
                                self.rules.campaign_gain
                            } else {
                                0
                            },
                        ),
                    )
                })
                .collect();
            let total: u128 = weights.iter().map(|&(_, w)| w).sum();
            let mut remaining = g.people;
            let mut remainders = Vec::new();
            for (id, w) in weights {
                let n = g.people as u128 * w;
                let whole = (n / total) as u64;
                *support.get_mut(&id).unwrap() += whole;
                remaining -= whole;
                remainders.push((n % total, id));
            }
            remainders.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            for (_, id) in remainders.into_iter().take(remaining as usize) {
                *support.get_mut(&id).unwrap() += 1;
            }
        }
        assert_eq!(
            support.values().map(|&v| v as u128).sum::<u128>(),
            population as u128
        );
        Ok((population, support))
    }

    // Per-axis compromise by represented blocs. Trade delegations address one bloc;
    // indirect petitions reach all, with less leverage. Neither acquires votes.
    fn negotiate(
        &self,
        support: &BTreeMap<Id, u64>,
        actions: &BTreeMap<Id, Action>,
    ) -> (u64, u64, Policy) {
        let mut represented = 0u64;
        let mut voting = 0u64;
        let mut tally = [0u128; 4];
        for (&id, bloc) in self.bodies.iter().filter(|&(_, o)| o.represented()) {
            let seats = support[&id];
            represented += seats;
            let votes = if bloc.kind == Kind::Faction && actions.get(&id) != Some(&Action::Whip) {
                seats - (seats as u128 * self.rules.absence_bp as u128 / BP) as u64
            } else {
                seats
            };
            if votes == 0 {
                continue;
            }
            voting += votes;
            let mut mass = self.rules.influence[0] as u128 * seats as u128;
            let mut stance = bloc.program.map(|p| p as u128 * mass);
            for (&sender, &action) in actions {
                let strength = match action {
                    Action::Lobby(target) if target == id => self.rules.influence[1],
                    Action::Bulletin => self.rules.influence[2],
                    _ => continue,
                };
                let weight = strength as u128 * support[&sender] as u128;
                mass += weight;
                for k in 0..4 {
                    stance[k] += weight * self.bodies[&sender].program[k] as u128;
                }
            }
            for k in 0..4 {
                tally[k] += votes as u128 * ((stance[k] + mass / 2) / mass);
            }
        }
        let mut policy = self.current;
        if voting > 0 {
            for k in 0..4 {
                let aim = ((tally[k] + voting as u128 / 2) / voting as u128) as u16;
                let limit = self.rules.step[k];
                let low = self.rules.low[k].max(policy[k].saturating_sub(limit));
                let high = self.rules.high[k].min(policy[k].saturating_add(limit));
                policy[k] = aim.clamp(low, high);
            }
        }
        (represented, voting, policy)
    }

    fn session(
        &mut self,
        groups: &[Group],
        market: Market,
        orders: &[(Id, Action)],
    ) -> Result<Report, &'static str> {
        self.validate()?;
        let before = self.cash();
        let shock = market
            .pressure(self.current[0])?
            .min(self.rules.shock_cap_bp as u128);
        let mut actions = BTreeMap::new();
        let mut invoices = Vec::new();
        let mut fees_paid = 0u64;
        for &(id, action) in orders {
            let org = self.bodies.get(&id).ok_or("unknown payer")?;
            if actions.insert(id, action).is_some() {
                return Err("duplicate order");
            }
            if let Action::Lobby(to) = action {
                if !self.bodies.get(&to).map_or(false, Org::represented) {
                    return Err("no parliamentary counterpart");
                }
            }
            let fee = self.rules.fees[org.fee_slot(action)?];
            if org.cash < fee {
                return Err("insufficient funds");
            }
            fees_paid = fees_paid.checked_add(fee).ok_or("fee overflow")?;
            invoices.push((id, fee));
        }
        self.service_provider
            .checked_add(fees_paid)
            .ok_or("recipient overflow")?;
        let (population, support) = self.poll(groups, shock, &actions)?;
        let (represented, voting, policy) = self.negotiate(&support, &actions);
        // Commit only after all arithmetic, payees and acts pass preflight.
        for (id, fee) in invoices {
            self.bodies.get_mut(&id).unwrap().cash -= fee;
            self.service_provider += fee;
            assert_eq!(self.cash(), before);
        }
        self.current = policy;
        assert_eq!(self.cash(), before);
        Ok(Report {
            support,
            population,
            represented,
            voting,
            fees_paid,
            policy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NORMAL: Market = Market {
        staple_before_duty: 100,
        normal_landed: 120,
    };
    const BASE: Policy = [2000, 1500, 4500, 3000];

    fn groups() -> [Group; 5] {
        [
            Class::Wage,
            Class::Smallholder,
            Class::Artisan,
            Class::Merchant,
            Class::Owner,
        ]
        .map(|class| Group {
            class,
            people: 1001 + class as u64,
            culture: 100,
            faith: 100,
        })
    }

    fn legislature() -> Assembly {
        let rules = Rules {
            classes: [
                Exposure {
                    tax_tolerance: 1500,
                    staple_share: 7000,
                },
                Exposure {
                    tax_tolerance: 1800,
                    staple_share: 5500,
                },
                Exposure {
                    tax_tolerance: 2000,
                    staple_share: 3700,
                },
                Exposure {
                    tax_tolerance: 2400,
                    staple_share: 2500,
                },
                Exposure {
                    tax_tolerance: 3000,
                    staple_share: 1200,
                },
            ],
            low: [125, 200, 1500, 1800],
            high: [4500, 5500, 9000, 7000],
            step: [55, 100, 75, 80],
            fees: [29, 17, 23, 11],
            campaign_gain: 180,
            absence_bp: 2500,
            influence: [4, 2, 1],
            shock_cap_bp: 30_000,
        };
        let gov = Org {
            kind: Kind::Party,
            status: Status::Legal,
            mandate: true,
            program: BASE,
            appeal: [340, 520, 410, 750, 880],
            culture: 80,
            faith: 80,
            cash: 1000,
        };
        let opposition = Org {
            program: [200, 300, 6800, 5900],
            appeal: [650, 450, 510, 200, 160],
            culture: 160,
            faith: 160,
            ..gov.clone()
        };
        let caucus = Org {
            kind: Kind::Faction,
            program: [2500, 2000, 3500, 2200],
            ..gov.clone()
        };
        let guild = Org {
            kind: Kind::Association,
            mandate: false,
            program: [3200, 1200, 3000, 2600],
            appeal: [120, 250, 760, 810, 420],
            ..gov.clone()
        };
        let society = Org {
            kind: Kind::SecretSociety,
            status: Status::Underground,
            mandate: false,
            program: [1600, 1500, 8900, 5000],
            ..gov.clone()
        };
        let bodies = BTreeMap::from([
            (10, gov),
            (20, opposition),
            (30, caucus),
            (40, guild),
            (50, society),
        ]);
        Assembly {
            rules,
            current: BASE,
            bodies,
            service_provider: 4,
        }
    }

    #[test]
    fn either_tax_or_staple_shock_moves_support_to_the_relief_program() {
        let normal = legislature().session(&groups(), NORMAL, &[]).unwrap();
        let mut high = legislature();
        high.current[1] = 4500;
        let tax = high.session(&groups(), NORMAL, &[]).unwrap();
        let grain = legislature()
            .session(
                &groups(),
                Market {
                    staple_before_duty: 350,
                    ..NORMAL
                },
                &[],
            )
            .unwrap();
        assert!(tax.support[&20] > normal.support[&20]);
        assert!(grain.support[&20] > normal.support[&20]);
        for report in [&normal, &tax, &grain] {
            assert_eq!(report.population, 5015);
            assert_eq!(report.support.values().sum::<u64>(), 5015);
        }
    }

    #[test]
    fn class_culture_and_faith_each_change_support_with_identical_prices() {
        let g = Group {
            class: Class::Wage,
            people: 10_003,
            culture: 80,
            faith: 80,
        };
        let count = |row| legislature().session(&[row], NORMAL, &[]).unwrap().support[&20];
        assert!(count(Group { culture: 160, ..g }) > count(g));
        assert!(count(Group { faith: 160, ..g }) > count(g));
        assert!(
            count(Group {
                class: Class::Owner,
                ..g
            }) < count(g)
        );
    }

    #[test]
    fn one_extra_person_survives_full_width_apportionment_and_ties() {
        let mut a = legislature();
        a.bodies.retain(|&id, _| id <= 20);
        a.bodies.insert(20, a.bodies[&10].clone());
        let mut g = groups()[0];
        for n in [0, 1, 2, 3, (1_u64 << 54) + 1, u64::MAX] {
            g.people = n;
            let r = a.session(&[g], NORMAL, &[]).unwrap();
            assert_eq!(r.support[&10], n / 2 + n % 2);
            assert_eq!(r.support[&20], n / 2);
        }
        let old = a.clone();
        assert_eq!(
            a.session(
                &[g, Group { people: 1, ..g }],
                NORMAL,
                &[(10, Action::Campaign)]
            ),
            Err("population overflow")
        );
        assert_eq!(a, old);
    }

    #[test]
    fn splitting_identical_households_does_not_duplicate_rounding_remainders() {
        let mut a = legislature();
        a.bodies.retain(|&id, _| id <= 20);
        a.bodies.insert(20, a.bodies[&10].clone());
        let single = Group {
            people: 1,
            ..groups()[0]
        };
        let whole = Group {
            people: 100,
            ..single
        };
        let rows = a.clone().session(&[single; 100], NORMAL, &[]).unwrap();
        let block = a.session(&[whole], NORMAL, &[]).unwrap();
        assert_eq!(rows, block);
        assert_eq!(rows.support[&20], 50);
    }

    #[test]
    fn paid_actions_change_participation_but_do_not_purchase_extra_seats() {
        let mut a = legislature();
        let old = a.clone();
        let normal = old.clone().session(&groups(), NORMAL, &[]).unwrap();
        assert!(normal.voting < normal.represented);
        let r = a
            .session(
                &groups(),
                NORMAL,
                &[
                    (10, Action::Campaign),
                    (30, Action::Whip),
                    (40, Action::Lobby(20)),
                    (50, Action::Bulletin),
                ],
            )
            .unwrap();
        assert!(r.support[&10] > normal.support[&10]);
        assert_eq!(r.voting, r.represented);
        assert_eq!(r.voting + r.support[&40] + r.support[&50], r.population);
        assert_eq!(r.fees_paid, 80);
        assert_eq!(a.service_provider, old.service_provider + 80);
        for (id, fee) in [(10, 29), (30, 17), (40, 23), (50, 11)] {
            assert_eq!(old.bodies[&id].cash - a.bodies[&id].cash, fee);
        }
        assert_eq!(a.cash(), old.cash());
    }

    #[test]
    fn indirect_pressure_changes_the_bargain_not_the_ballot() {
        let mut a = legislature();
        a.bodies.remove(&20);
        a.bodies.remove(&30);
        let base = a.clone().session(&groups(), NORMAL, &[]).unwrap();
        let guild = a
            .clone()
            .session(&groups(), NORMAL, &[(40, Action::Lobby(10))])
            .unwrap();
        let bulletin = a
            .session(&groups(), NORMAL, &[(50, Action::Bulletin)])
            .unwrap();
        assert_eq!(base.policy, BASE);
        assert_eq!(base.support, guild.support);
        assert_eq!(base.voting, bulletin.voting);
        assert!(guild.policy[0] > BASE[0] && guild.policy[2] < BASE[2]);
        assert!(bulletin.policy[2] > BASE[2] && bulletin.policy[3] > BASE[3]);
        assert!(NORMAL.pressure(guild.policy[0]).unwrap() > NORMAL.pressure(BASE[0]).unwrap());
    }

    #[test]
    fn registration_and_representation_are_not_implied_by_a_name() {
        let mut a = legislature();
        a.bodies.get_mut(&50).unwrap().status = Status::Legal;
        a.bodies.get_mut(&10).unwrap().status = Status::Underground;
        a.bodies.get_mut(&30).unwrap().mandate = false;
        a.bodies.get_mut(&40).unwrap().status = Status::SemiLegal;
        let mut network = a.bodies[&50].clone();
        network.kind = Kind::Underground;
        network.status = Status::Underground;
        a.bodies.insert(60, network);
        for &(id, act) in &[
            (10, Action::Campaign),
            (30, Action::Whip),
            (40, Action::Lobby(20)),
            (50, Action::Lobby(30)),
            (60, Action::Whip),
            (20, Action::Bulletin),
        ] {
            let old = a.clone();
            assert!(a.session(&groups(), NORMAL, &[(id, act)]).is_err());
            assert_eq!(a, old);
        }
        let r = a
            .session(
                &groups(),
                NORMAL,
                &[
                    (10, Action::Bulletin),
                    (40, Action::Bulletin),
                    (50, Action::Lobby(20)),
                    (60, Action::Bulletin),
                ],
            )
            .unwrap();
        assert_eq!(r.voting, r.support[&20]);
        a.bodies.remove(&20);
        let policy = a.current;
        let r = a
            .session(&groups(), NORMAL, &[(60, Action::Bulletin)])
            .unwrap();
        assert_eq!(r.voting, 0);
        assert_eq!(r.policy, policy);
    }

    #[test]
    fn failed_sessions_are_atomic() {
        let mut a = legislature();
        a.bodies.get_mut(&30).unwrap().cash = 16;
        let old = a.clone();
        for actions in [
            [(10, Action::Campaign), (30, Action::Whip)],
            [(10, Action::Campaign), (10, Action::Campaign)],
            [(10, Action::Campaign), (40, Action::Lobby(99))],
        ] {
            assert!(a.session(&groups(), NORMAL, &actions).is_err());
            assert_eq!(a, old);
        }
        assert!(a
            .session(
                &groups(),
                Market {
                    normal_landed: 0,
                    ..NORMAL
                },
                &[(10, Action::Campaign)]
            )
            .is_err());
        assert_eq!(a, old);
        a.service_provider = u64::MAX;
        let full = a.clone();
        assert!(a
            .session(&groups(), NORMAL, &[(10, Action::Campaign)])
            .is_err());
        assert_eq!(a, full);
    }

    #[test]
    fn same_engine_replays_for_151_anonymous_rule_sets_without_order_bias() {
        // Synthetic rules, not an assertion that the historical rosters are complete.
        for n in 0..151u16 {
            let mut a = legislature();
            a.rules.fees[0] += (n % 19) as u64;
            a.rules.step[0] = 1 + n;
            a.rules.influence[1] = 1 + n % 5;
            a.rules.absence_bp = 20 * n;
            a.rules.classes[0].tax_tolerance = 500 + 10 * n;
            let mut b = a.clone();
            let mut residents = groups();
            residents[0].people += n as u64;
            let mut reverse = residents;
            reverse.reverse();
            let orders = [
                (10, Action::Campaign),
                (30, Action::Whip),
                (40, Action::Lobby(20)),
                (50, Action::Bulletin),
            ];
            let mut backwards = orders;
            backwards.reverse();
            let initial = a.cash();
            for t in 0..12u64 {
                let local = Market {
                    staple_before_duty: 75 + n as u64 + t * 9,
                    ..NORMAL
                };
                let result = a.session(&residents, local, &orders).unwrap();
                assert_eq!(result, b.session(&reverse, local, &backwards).unwrap());
                assert_eq!(a, b);
                assert_eq!(a.cash(), initial);
                assert_eq!(result.support.values().sum::<u64>(), 5015 + n as u64);
                assert!(
                    result.voting <= result.represented && result.represented <= result.population
                );
            }
        }
    }

    #[test]
    fn laws_slew_to_all_four_bounds_without_overshoot_or_cash_creation() {
        let mut a = legislature();
        a.bodies.retain(|&id, _| id == 10);
        let opening = a.cash();
        for (goal, bound) in [([10_000; 4], a.rules.high), ([0; 4], a.rules.low)] {
            a.bodies.get_mut(&10).unwrap().program = goal;
            for _ in 0..120 {
                let prev = a.current;
                let r = a.session(&groups(), NORMAL, &[]).unwrap();
                for k in 0..4 {
                    assert!((a.rules.low[k]..=a.rules.high[k]).contains(&r.policy[k]));
                    assert!(prev[k].abs_diff(r.policy[k]) <= a.rules.step[k]);
                }
                assert_eq!(a.cash(), opening);
            }
            assert_eq!(a.current, bound);
        }
    }
}
