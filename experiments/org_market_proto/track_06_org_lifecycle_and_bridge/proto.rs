//! One local mandate per network. IDs are scoped to that stable network;
//! a historical affiliation estimate is NOT an input population.
//! rustc --test proto.rs && ./proto

use std::collections::BTreeMap;

type Id = u64;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub quorum: u64,
    pub entry_fee: u64, // centimes, from a member-controlled subscription purse
    pub daily_capacity: u64,
    pub split_bp: u64,
    pub reunion_bp: u64,
    pub persistence: u64,
}

#[derive(Clone, Copy)]
pub struct Close {
    pub wage: u64, // local quotes, not cash flows
    pub basket: u64,
    pub office_quote: u64,
    pub dissent_bp: u64, // minority's share of votes, at most half
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Founded(Id, u64),
    Recruited(Id, u64),
    Split {
        parent: Id,
        child: Id,
        moved: u64,
        cash: u64,
    },
    Merged {
        retired: Id,
        survivor: Id,
    },
    Declined(Id, u64),
    Dissolved {
        retired: Id,
        returned: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Chapter {
    members: u64,
    cash: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    rules: Rules,
    day: u64,
    last_id: Id,
    disagreement_days: u64,
    eligible: u64,
    unrepresented: u64,
    initial_cash: u64,
    subscriptions: u64,
    service_vendor: u64,
    // A majority and at most one breakaway faction per mandate.
    live: BTreeMap<Id, Chapter>,
}

impl Network {
    pub fn open(
        rules: Rules,
        eligible: u64,
        cash: u64,
        verified_seed: Option<u64>,
    ) -> Result<Self> {
        if rules.quorum == 0
            || rules.entry_fee == 0
            || rules.daily_capacity == 0
            || rules.persistence == 0
            || rules.reunion_bp >= rules.split_bp
            || rules.split_bp > 5000
        {
            return Err("invalid charter");
        }
        let mut net = Network {
            rules,
            day: 0,
            last_id: 0,
            disagreement_days: 0,
            eligible,
            unrepresented: eligible,
            initial_cash: cash,
            subscriptions: cash,
            service_vendor: 0,
            live: BTreeMap::new(),
        };
        if let Some(count) = verified_seed {
            net.found(count)?;
        }
        Ok(net)
    }

    // Widen only the audit and products, never a stored person count or balance.
    pub fn gaps(&self) -> (i128, i128) {
        let people = i128::from(self.unrepresented) - i128::from(self.eligible);
        let cash = i128::from(self.subscriptions) + i128::from(self.service_vendor)
            - i128::from(self.initial_cash);
        self.live.values().fold((people, cash), |(p, c), org| {
            (p + i128::from(org.members), c + i128::from(org.cash))
        })
    }

    fn audit(&self) -> Result<()> {
        if self.gaps() != (0, 0)
            || self.live.len() > 2
            || self
                .live
                .iter()
                .any(|(&id, org)| id > self.last_id || org.members == 0)
        {
            return Err("invalid membership or cash ledger");
        }
        Ok(())
    }

    fn funded(&self) -> u64 {
        self.unrepresented
            .min(self.subscriptions / self.rules.entry_fee)
    }

    fn found(&mut self, count: u64) -> Result<Event> {
        if !self.live.is_empty() || count < self.rules.quorum || count > self.funded() {
            return Err("unverified or unfunded founding roster");
        }
        self.last_id = self.last_id.checked_add(1).ok_or("identity exhausted")?;
        let id = self.last_id;
        self.live.insert(
            id,
            Chapter {
                members: 0,
                cash: 0,
            },
        );
        self.admit(id, count);
        self.audit()?;
        Ok(Event::Founded(id, count))
    }

    fn admit(&mut self, id: Id, count: u64) {
        // Preflight by division; every destination is bounded by its closed pool.
        assert!(count <= self.funded());
        let paid = count * self.rules.entry_fee;
        let org = self.live.get_mut(&id).unwrap();
        self.subscriptions -= paid;
        org.cash += paid;
        self.unrepresented -= count;
        org.members += count;
    }

    fn split(&mut self, parent: Id, votes: u64) -> Result<Option<Event>> {
        let org = self.live.get_mut(&parent).unwrap();
        let moved = (u128::from(org.members) * u128::from(votes) / 10_000) as u64;
        if moved < self.rules.quorum || org.members - moved < self.rules.quorum {
            return Ok(None);
        }
        let child = self.last_id.checked_add(1).ok_or("identity exhausted")?;
        let cash = (u128::from(org.cash) * u128::from(moved) / u128::from(org.members)) as u64;
        // Subtract the actual transfer once: no independent rounding of both legs.
        org.members -= moved;
        org.cash -= cash;
        self.last_id = child;
        self.live.insert(
            child,
            Chapter {
                members: moved,
                cash,
            },
        );
        self.audit()?;
        Ok(Some(Event::Split {
            parent,
            child,
            moved,
            cash,
        }))
    }

    fn close_day(&mut self, quote: Close) -> Result<Vec<Event>> {
        let mut events = Vec::new();
        let pressure = quote.basket > quote.wage;
        if self.live.is_empty() {
            if pressure && self.funded() >= self.rules.quorum {
                events.push(self.found(self.rules.quorum)?);
            }
            return Ok(events);
        }

        // Only chapters that actually operated today owe a service payment.
        let roster: Vec<Id> = self.live.keys().copied().collect();
        let mut solvent = true;
        for id in roster {
            let org = self.live.get_mut(&id).unwrap();
            let paid = org.cash >= quote.office_quote;
            if paid {
                org.cash -= quote.office_quote;
                self.service_vendor += quote.office_quote;
            }
            solvent &= paid;
            self.audit()?;
            if !paid || quote.wage > quote.basket {
                let org = self.live.get_mut(&id).unwrap();
                let leaving = self.rules.daily_capacity.min(org.members);
                org.members -= leaving;
                self.unrepresented += leaving;
                events.push(Event::Declined(id, leaving));
                if org.members == 0 {
                    let returned = self.live.remove(&id).unwrap().cash;
                    self.subscriptions += returned;
                    events.push(Event::Dissolved {
                        retired: id,
                        returned,
                    });
                }
                self.audit()?;
            }
        }

        if self.live.len() == 2 && quote.dissent_bp <= self.rules.reunion_bp {
            let survivor = *self.live.keys().next().unwrap();
            let retired = *self.live.keys().next_back().unwrap();
            let old = self.live.remove(&retired).unwrap();
            let org = self.live.get_mut(&survivor).unwrap();
            org.members += old.members;
            org.cash += old.cash;
            events.push(Event::Merged { retired, survivor });
            self.audit()?;
        }

        if pressure && solvent && !self.live.is_empty() {
            let id = *self
                .live
                .iter()
                .min_by_key(|&(id, org)| (org.members, *id))
                .unwrap()
                .0;
            let count = self.funded().min(self.rules.daily_capacity);
            if count > 0 {
                self.admit(id, count);
                events.push(Event::Recruited(id, count));
                self.audit()?;
            }
        }

        if self.live.len() == 1 && solvent && pressure && quote.dissent_bp >= self.rules.split_bp {
            self.disagreement_days = self.disagreement_days.saturating_add(1);
            if self.disagreement_days >= self.rules.persistence {
                let id = *self.live.keys().next().unwrap();
                if let Some(event) = self.split(id, quote.dissent_bp)? {
                    events.push(event);
                    self.disagreement_days = 0;
                }
            }
        } else {
            self.disagreement_days = 0;
        }
        Ok(events)
    }

    pub fn step(&mut self, day: u64, quote: Close) -> Result<Vec<Event>> {
        if self.day.checked_add(1) != Some(day) || quote.dissent_bp > 5000 || quote.basket == 0 {
            return Err("non-sequential close or bad quote");
        }
        // Stage at most two live entries. Late ID exhaustion cannot leave rent posted.
        let mut draft = self.clone();
        let events = draft.close_day(quote)?;
        draft.day = day;
        draft.audit()?;
        *self = draft;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules {
        quorum: 2,
        entry_fee: 10,
        daily_capacity: 1,
        split_bp: 3000,
        reunion_bp: 1000,
        persistence: 2,
    };

    fn quote(wage: u64, dissent_bp: u64) -> Close {
        Close {
            wage,
            basket: 10,
            office_quote: 1,
            dissent_bp,
        }
    }

    fn advance(n: &mut Network, q: Close) -> Vec<Event> {
        let log = n.step(n.day + 1, q).unwrap();
        assert_eq!(n.gaps(), (0, 0));
        log
    }

    #[test]
    fn same_founder_rules_at_opening_and_after_a_shortage() {
        let seeded = Network::open(RULES, 9, 80, Some(2)).unwrap();
        let mut late = Network::open(RULES, 9, 80, None).unwrap();
        assert!(advance(&mut late, quote(10, 0)).is_empty());
        assert_eq!(advance(&mut late, quote(9, 0)), vec![Event::Founded(1, 2)]);
        assert_eq!(late.live, seeded.live);
        assert_eq!(late.subscriptions, seeded.subscriptions);
        assert_eq!(late.unrepresented, seeded.unrepresented);
        assert_eq!(
            advance(&mut late, quote(9, 0)),
            vec![Event::Recruited(1, 1)]
        );
        assert_eq!((late.live[&1].cash, late.service_vendor), (29, 1));
    }

    #[test]
    fn no_double_count_or_unfunded_registration() {
        assert!(Network::open(RULES, 2, 100, Some(3)).is_err());
        assert!(Network::open(RULES, 10, 19, Some(2)).is_err());
        let mut poor = Network::open(RULES, 10, 19, None).unwrap();
        assert!(advance(&mut poor, quote(2, 4000)).is_empty());
        assert_eq!(poor.subscriptions, 19);
        let mut one = Network::open(Rules { quorum: 1, ..RULES }, 1, 10, Some(1)).unwrap();
        for _ in 0..3 {
            assert!(advance(&mut one, quote(1, 5000)).is_empty());
        }
        assert_eq!(one.live[&1].members, 1);
    }

    #[test]
    fn split_requires_persistence_and_merger_carries_the_exact_remainder() {
        let mut n = Network::open(RULES, 7, 70, Some(7)).unwrap();
        for vote in [4000, 2999, 4000].iter().copied() {
            assert!(advance(&mut n, quote(8, vote)).is_empty());
        }
        assert_eq!(
            advance(&mut n, quote(8, 4000)),
            vec![Event::Split {
                parent: 1,
                child: 2,
                moved: 2,
                cash: 18
            }]
        );
        assert_eq!((n.live[&1].members, n.live[&1].cash), (5, 48));
        assert!(advance(&mut n, quote(10, 1001)).is_empty());
        assert_eq!(
            advance(&mut n, quote(10, 1000)),
            vec![Event::Merged {
                retired: 2,
                survivor: 1
            }]
        );
        assert_eq!(
            (n.live[&1].members, n.live[&1].cash, n.service_vendor),
            (7, 62, 8)
        );
    }

    #[test]
    fn unaffordable_service_causes_exit_refund_and_distinct_rebirth() {
        let mut n = Network::open(RULES, 4, 100, Some(2)).unwrap();
        let crisis = Close {
            office_quote: 21,
            ..quote(8, 0)
        };
        assert_eq!(advance(&mut n, crisis), vec![Event::Declined(1, 1)]);
        assert_eq!(
            advance(&mut n, crisis),
            vec![
                Event::Declined(1, 1),
                Event::Dissolved {
                    retired: 1,
                    returned: 20
                }
            ]
        );
        assert_eq!(
            (n.unrepresented, n.subscriptions, n.service_vendor),
            (4, 100, 0)
        );
        assert_eq!(advance(&mut n, quote(9, 0)), vec![Event::Founded(2, 2)]);
    }

    #[test]
    fn repeated_day_and_failed_late_split_are_atomic() {
        let mut n = Network::open(RULES, 10, 100, Some(6)).unwrap();
        advance(&mut n, quote(5, 5000));
        n.last_id = u64::MAX;
        let before = n.clone();
        assert!(n.step(1, quote(5, 5000)).is_err());
        assert!(n.step(3, quote(5, 5000)).is_err());
        assert!(n.step(2, quote(5, 5001)).is_err());
        assert_eq!(n.step(2, quote(5, 5000)), Err("identity exhausted"));
        assert_eq!(n, before);
        assert_eq!(n.gaps(), (0, 0));
    }

    #[test]
    fn full_width_people_and_money_survive_split_and_reunion() {
        let mut n = Network::open(
            Rules {
                entry_fee: 1,
                ..RULES
            },
            u64::MAX,
            u64::MAX,
            Some(u64::MAX),
        )
        .unwrap();
        advance(&mut n, quote(8, 5000));
        advance(&mut n, quote(8, 5000));
        assert_eq!(n.live[&2].members, u64::MAX / 2);
        advance(&mut n, quote(10, 0));
        assert_eq!(
            (n.live[&1].members, n.live[&1].cash),
            (u64::MAX, u64::MAX - 4)
        );
    }

    #[test]
    fn year_of_multiple_networks_replays_after_midyear_checkpoint() {
        let mut networks = [
            Network::open(RULES, 21, 800, Some(4)).unwrap(),
            Network::open(RULES, 17, 700, None).unwrap(),
            Network::open(RULES, 26, 900, Some(2)).unwrap(),
        ];
        let mut checkpoint = networks.clone();
        let mut seen = [0_u64; 6];
        let mut high_water = 0;
        for day in 1..=365 {
            for (i, net) in networks.iter_mut().enumerate() {
                // Only market and voting inputs vary; no scripted transitions.
                let q = match (day + i * 15) % 90 {
                    0..=24 => quote(7, 4000),
                    25..=49 => quote(10, 500),
                    _ => quote(14, 0),
                };
                let log = advance(net, q);
                if day > 180 {
                    assert_eq!(log, advance(&mut checkpoint[i], q));
                }
                for event in log {
                    seen[match event {
                        Event::Founded(..) => 0,
                        Event::Recruited(..) => 1,
                        Event::Split { .. } => 2,
                        Event::Merged { .. } => 3,
                        Event::Declined(..) => 4,
                        Event::Dissolved { .. } => 5,
                    }] += 1;
                }
            }
            if day == 180 {
                checkpoint = networks.clone();
            }
            high_water = high_water.max(networks.iter().map(|n| n.live.len()).sum::<usize>());
        }
        assert_eq!(networks, checkpoint);
        assert!(seen.iter().all(|&count| count > 0));
        assert!(high_water >= 4);
        assert!(networks
            .iter()
            .all(|n| n.day == 365 && n.service_vendor > 0));
    }
}
