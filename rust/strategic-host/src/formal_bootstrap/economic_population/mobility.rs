//! Background household occupations. A move changes neither residence nor headcount.
use super::{io, BTreeMap, GameClock, InitialWorld};
use crate::{
    formal_ledger::Ledger,
    formal_macro::{LocalInputs, LocalMarket, StopReason},
    formal_population::Population,
};

fn move_group(
    pop: &mut Population,
    ledger: &mut Ledger,
    node: &mut LocalMarket,
    center: &str,
    minute: i64,
    moves: &[(String, u64)],
    from: usize,
    to: usize,
    population: u64,
    held: f64,
) -> io::Result<()> {
    let moved = moves.iter().map(|(_, n)| n).sum::<u64>();
    if moved == 0 {
        return Ok(());
    }
    let accounts = node.class_accounts.as_mut().unwrap();
    let cash = ledger.move_class_savings(center, minute, from, to, moved, population, held)?;
    let ratio = moved as f64 / population as f64;
    let claim = accounts[from].unpaid_income.unwrap_or(0.) * ratio;
    let credit = (i128::from(accounts[from].closing_income.unwrap_or(0)) * i128::from(moved)
        / i128::from(population)) as i64;
    for (c, sign) in [(from, -1), (to, 1)] {
        let a = &mut accounts[c];
        a.cash += (sign * cash) as f64;
        *a.unpaid_income.get_or_insert(0.) += sign as f64 * claim;
        let closing = a.closing_income.unwrap_or(0) + sign * credit;
        a.closing_income = (closing > 0).then_some(closing);
    }
    node.move_unpaid_claims(minute, from, to, moved, population)?;
    for (pool, n) in moves {
        let mut counts = pop.market_classes(pool, pop.resident_pool(pool).unwrap());
        counts[from] -= n;
        counts[to] += n;
        pop.set_market_classes(pool, counts);
    }
    Ok(())
}

// Background occupational slots per eight-hour shift. Assume one technical
// post in ten and one operator in fifty unincorporated jobs. A plant seeking
// a crew has no opening for a new proprietor.
fn positions(shifts: u64, crew: u64) -> [u64; 4] {
    let skilled = (shifts + crew) / 10;
    let owners = shifts / 50;
    [shifts + crew - skilled - owners, 0, skilled, owners]
}

impl InitialWorld {
    pub(super) fn review_classes(
        &mut self,
        boundary: GameClock,
        inputs: &BTreeMap<String, LocalInputs>,
    ) -> io::Result<()> {
        let day = boundary.current_day();
        if day == 1 {
            for node in self.macro_economy.local.values_mut() {
                node.staffed_jobs = Some(positions(
                    (node.paid_workshop_hours / 8.) as u64,
                    (node.plant_hours / 8.) as u64,
                ));
            }
        }
        if day % 30 != 0 {
            return Ok(());
        }
        let minute = boundary.snapshot().total_minutes;
        let mut hiring = BTreeMap::<String, u64>::new();
        for stop in self.stopped_plant_attributions().values() {
            if stop.reason != StopReason::InsufficientLabor {
                continue;
            }
            if let Some(q) = &stop.assessment {
                if q.missing_materials.is_empty()
                    && q.rounded_surplus > 0
                    && q.available_cash.is_some_and(|v| v >= q.required_cash)
                {
                    *hiring.entry(q.center.clone()).or_default() += q.crew.max(0) as u64;
                }
            }
        }
        let book = self.administrative_market_book.as_ref().unwrap();
        let mut pools = BTreeMap::<&str, Vec<&str>>::new();
        for (pool, center) in &book.pool_markets {
            // Do not move a split census pool on the strength of one of its
            // markets, or reclassify the funds of passengers still in transit.
            if self.migration_reserved_at(pool) == 0 && book.portions(pool, center, 1).len() == 1 {
                pools.entry(center).or_default().push(pool);
            }
        }
        for (center, node) in &mut self.macro_economy.local {
            let Some(accounts) = node.class_accounts.as_mut() else {
                continue;
            };
            let surplus =
                std::array::from_fn::<_, 5, _>(|i| std::mem::take(&mut accounts[i].living.surplus));
            let paid = (node.paid_workshop_hours / 8.) as u64;
            let crew = (node.plant_hours / 8.) as u64;
            let target = positions(paid, crew + hiring.get(center).copied().unwrap_or(0));
            let mut staffed = node.staffed_jobs.unwrap_or_else(|| positions(paid, crew));
            let mut jobs = std::array::from_fn::<_, 4, _>(|i| {
                staffed[i] = staffed[i].min(target[i]);
                target[i] - staffed[i]
            });
            let Some(candidates) = pools.get(center.as_str()) else {
                continue;
            };
            let mut people = book.nodes[center].population.classes;
            let reserved = inputs[center].reserved_household_cash;
            let mut skills = BTreeMap::new();
            let mut entered = [false; 4];
            // Review higher qualifications first. One household cannot climb
            // twice or fill two different vacancies in this review.
            for (from, to) in [(2, 3), (1, 2), (0, 2), (3, 0), (2, 0), (1, 0)] {
                let a = node.class_accounts.unwrap()[from];
                let basic = a.basic_cost_centimes.unwrap_or(0) as i64;
                let up = to > from;
                if entered[from] || jobs[to] == 0 || people[from] < 500 || basic == 0 {
                    continue;
                }
                if up {
                    if surplus[from] <= 0
                        || a.cash - reserved[from] < basic as f64 * if to == 3 { 14. } else { 3. }
                    {
                        continue;
                    }
                } else if surplus[from] >= 0 || a.cash - reserved[from] >= basic as f64 * 3. {
                    continue;
                }
                let mut remaining = jobs[to].min(people[from] / 500);
                let mut moves = Vec::new();
                for &pool in candidates {
                    let n = self.population.resident_pool(pool).unwrap_or(0);
                    let count = self.population.market_classes(pool, n)[from];
                    let mut take = remaining.min(count / 500);
                    if take == 0 {
                        continue;
                    }
                    let serving = self
                        .population
                        .cohorts_in(pool)
                        .map(|(id, _, _)| self.service.cohort_serving(pool, id))
                        .sum::<u64>();
                    take =
                        take.min(n.saturating_sub(self.population.named_in_pool(pool) + serving));
                    if up {
                        let eligible = skills.entry(pool).or_insert_with(|| {
                            self.population
                                .service_skills(pool, boundary)
                                .map_or(0, |s| s.maximum(n, serving))
                        });
                        take = take.min(*eligible);
                        *eligible -= take;
                    }
                    if take > 0 {
                        moves.push((pool.to_owned(), take));
                    }
                    remaining -= take;
                    if remaining == 0 {
                        break;
                    }
                }
                let moved = moves.iter().map(|(_, n)| n).sum::<u64>();
                move_group(
                    &mut self.population,
                    &mut self.ledger,
                    node,
                    center,
                    minute,
                    &moves,
                    from,
                    to,
                    people[from],
                    reserved[from],
                )?;
                people[from] -= moved;
                people[to] += moved;
                jobs[to] -= moved;
                staffed[to] += moved;
                staffed[from] = staffed[from].saturating_sub(moved);
                entered[to] |= moved > 0;
            }
            node.staffed_jobs = Some(staffed);
        }
        Ok(())
    }
}

#[test]
fn p495c_class_assets_and_population() {
    use crate::formal_bootstrap::bulk_trade::tests::three_continent_bootstrap;
    let mut world = three_continent_bootstrap().create("german_empire").unwrap();
    let mut pop = Population::initialize(BTreeMap::from([("town".into(), 10000)]));
    let mut ledger = Ledger::initialize_people([]).unwrap();
    ledger.open_firm("firm:mill", "account:mill", 0).unwrap();
    let center = world.macro_economy.markets()["german_empire"].id.clone();
    let node = world.macro_economy.local.get_mut(&center).unwrap();
    node.class_accounts = None;
    node.household_cash = 10000.;
    node.initialize_household_accounts([0.38, 0.505, 0.1, 0.015, 0.]);
    ledger
        .open_household_accounts(&center, [3800, 5050, 1000, 150, 0])
        .unwrap();
    node.class_accounts.as_mut().unwrap()[0].unpaid_income = Some(380.);
    let before = pop.market_classes("town", 10000);
    move_group(
        &mut pop,
        &mut ledger,
        node,
        &center,
        1,
        &[("town".into(), 380)],
        0,
        2,
        3800,
        100.,
    )
    .unwrap();
    let counts = pop.market_classes("town", 10000);
    assert_eq!(counts, [3420, 5050, 1380, 150, 0]);
    assert_eq!(counts.iter().sum::<u64>(), pop.global_total());
    let wallets = ledger.household_wallets(&center, 1).unwrap();
    assert_eq!(wallets.map(|a| a.cash), [3430, 5050, 1370, 150, 0]);
    assert_eq!(wallets[2].income, 0);
    assert_eq!(node.class_accounts.unwrap()[2].unpaid_income, Some(38.));
    move_group(
        &mut pop,
        &mut ledger,
        node,
        &center,
        2,
        &[("town".into(), 380)],
        2,
        0,
        1380,
        0.,
    )
    .unwrap();
    assert_eq!(pop.market_classes("town", 10000), before);
    assert_eq!(ledger.cash_conservation(), (10000, 10000));
    let balances = ledger
        .household_wallets(&center, 2)
        .unwrap()
        .map(|a| a.cash);
    assert_eq!(
        node.class_accounts.unwrap().map(|a| a.cash as i64),
        balances
    );
    assert_eq!(balances.iter().sum::<i64>(), 10000);
}

#[test]
fn p495c_monthly_review_requires_surplus_and_open_posts() {
    use crate::formal_bootstrap::bulk_trade::tests::three_continent_bootstrap;
    use crate::formal_clock::MINUTES_PER_DAY;
    let mut world = three_continent_bootstrap().create("german_empire").unwrap();
    let inputs = world.local_economic_inputs(&BTreeMap::new());
    let total = world.population.global_total();
    let classes = |pop: &Population| {
        let mut counts = [0_u64; 5];
        for (pool, n) in pop.resident_pools() {
            for (a, x) in counts.iter_mut().zip(pop.market_classes(pool, n)) {
                *a += x;
            }
        }
        counts
    };
    let opening = classes(&world.population);
    let mut clock = world.clock();
    let book_cash = world.ledger.cash_conservation();
    for (day, vacancies, net) in [
        (30, false, 100),
        (60, true, 0),
        (90, true, 100),
        (120, true, -100),
    ] {
        clock.advance_minutes(30 * MINUTES_PER_DAY).unwrap();
        for node in world.macro_economy.local.values_mut() {
            node.paid_workshop_hours = 8000.;
            node.plant_hours = 0.;
            node.staffed_jobs = Some(if vacancies {
                [0; 4]
            } else {
                positions(1000, 0)
            });
            if let Some(accounts) = &mut node.class_accounts {
                let a = &mut accounts[if net < 0 { 2 } else { 0 }];
                a.basic_cost_centimes = Some(if net < 0 { a.cash as u64 + 1 } else { 1 });
                a.living.surplus = net;
            }
        }
        let prior = classes(&world.population);
        world.review_classes(clock, &inputs).unwrap();
        let after = classes(&world.population);
        assert_eq!(world.population.global_total(), total);
        assert_eq!(after.iter().sum::<u64>(), total);
        assert_eq!(world.ledger.cash_conservation(), book_cash);
        match day {
            30 | 60 => assert_eq!(opening, after),
            90 => assert!(after[2] > opening[2] && after[0] < opening[0]),
            120 => assert!(after[2] < prior[2] && after[0] > prior[0]),
            _ => unreachable!(),
        }
    }
}
