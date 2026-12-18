//! Run with WWO_FORMAL_MAP_DATA and a fresh WWO_YEAR_DIR:
//! wwo-cargo.ps1 -Command test -CargoArguments ('--lib p493_formal_year -- --ignored --nocapture'.Split(' '))
use super::*;
use crate::formal_bootstrap::freight::FreightState;
use crate::formal_ledger::MonetaryVoucherKind::*;
use std::io::{BufWriter, Write};

#[test]
#[ignore = "installed British opening, 365 autonomous days"]
fn p493_formal_year() -> io::Result<()> {
    formal_days(365)
}

#[test]
#[ignore = "installed British opening, manager payroll and trade after day 100"]
fn p494_merchant_180_days() -> io::Result<()> {
    formal_days(180)
}


#[test]
#[ignore = "installed British opening, retrofit comparison at 90 and 180 days"]
fn p494_b_formal_retrofits() -> io::Result<()> {
    formal_days(180)
}

#[test]
#[ignore = "installed British opening, 180 autonomous days"]
fn p494_formal_reserves() -> io::Result<()> {
    formal_days(180)
}

fn formal_days(days: i64) -> io::Result<()> {
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let (bootstrap, mut world) = installed()?;
    world.validate_banknotes()?;
    assert_eq!(world.banknote_issuers().count(), 55);
    assert!(world
        .banknote_quote("organization:gov_british_isles_1900")
        .is_some());
    let mut daily = BufWriter::new(std::fs::File::create_new(out.join("daily.csv"))?);
    let mut reserves = BufWriter::new(std::fs::File::create_new(out.join("reserves.csv"))?);
    writeln!(daily, "day,elapsed_s,cash,authorized,net_issue,goods,max_error,famine,bought,sold,bulk,orders,delivered,started,switched")?;
    writeln!(reserves, "day,issuer,gold,silver,outstanding,suspension")?;
    let mut bought = BTreeSet::new();
    let mut sold = BTreeSet::new();
    let mut bulk = 0;
    let managers: Vec<_> = world.organizations().filter(|o| o.is_merchant())
        .map(|o| (o.firm.clone().unwrap(), o.principal().unwrap().to_owned())).collect();
    assert_eq!(managers.len(), 5);
    let mut wages = BTreeMap::<String, i64>::new();
    let mut meals = BTreeMap::<String, usize>::new();
    let mut first_arrival = BTreeMap::new();
    let mut partial = BTreeSet::new();
    let mut post_100_days = 0;
    let mut previous = 0;
    let mut active = 0;

    let timer = Instant::now();
    if days == 180 {
        let mut missing = BTreeMap::new();
        for (plant, _) in world.industrial_plants() {
            if world.production_method(&plant.firm()).is_none() {
                *missing.entry(&plant.recipe).or_insert(0usize) += 1;
            }
        }
        eprintln!("P494B missing={missing:?}");
    }
    let mut changed = BTreeSet::new();
    let mut opening_quotes = BTreeMap::new();
    for day in 0..=days {
        let opening = world.ledger.base_money();
        let mut net = 0;
        let mut error = 0.;
        if day > 0 {
            // Some vouchers share midnight with the preceding day.
            let start = (day - 1) * MINUTES_PER_DAY;
            let prior = world
                .ledger
                .monetary_vouchers()
                .iter()
                .rev()
                .take_while(|v| v.minute == start)
                .count();
            error = advance(&mut world, day, "493")?;
            for v in world
                .ledger
                .monetary_vouchers()
                .iter()
                .skip_while(|v| v.minute < start)
                .skip(prior)
            {
                match v.kind {
                    CurrencyIssuance => {
                        assert!(v.id.starts_with("issuance:reserve_conversion:"), "{}", v.id);
                        net += v.amount;
                    }
                    CurrencyRetirement => net -= v.amount,
                    BankDepositCreation => {}
                }
            }
            world.validate_banknotes()?;
            assert_eq!(world.banknote_issuers().count(), 55);
        }
        let (cash, authorized) = world.ledger.cash_conservation();
        assert_eq!(
            opening + net,
            world.ledger.base_money(),
            "issuance day {day}"
        );
        assert_eq!(cash, i128::from(world.ledger.base_money()));
        assert_eq!(cash, authorized);
        let goods = physical_stocks(&world).len();
        assert_eq!(goods, 65);
        for id in world.banknote_issuers() {
            let q = world.banknote_quote(id).unwrap();
            let first = opening_quotes.entry(id.to_owned()).or_insert(q);
            if q.outstanding != first.outstanding && q.gold_cover_bp != first.gold_cover_bp {
                changed.insert(id.to_owned());
            }
            writeln!(
                reserves,
                "{day},{id},{},{},{},{:?}",
                q.reserves.gold, q.reserves.silver, q.outstanding, q.suspension
            )?;
        }
        for (firm, person) in &managers {
            let earned = world.ledger.personal_receipts(person).filter(|r| r.incoming && r.kind == "wage"
                && r.minute == day * MINUTES_PER_DAY && r.reference.ends_with(&format!(":manager:{firm}")))
                .map(|r| r.amount).sum::<i64>();
            *wages.entry(firm.clone()).or_default() += earned;
            let fed = world.person_livelihood(person).and_then(|p| p.last_day)
                .is_some_and(|d| d.food_received_milli >= d.food_required_milli);
            *meals.entry(firm.clone()).or_default() += usize::from(fed);
        }
        active = managers.iter().filter(|(firm, person)| {
            world.current_place(person).is_some() && world.work.merchant_manager(firm) == Some(person.as_str())
        }).count();
        if day == 100 || day == 180 {
            eprintln!("494A day={day} manager_pay={wages:?} fed_days={meals:?}");
        }
        let mut waiting = 0;
        let mut untouched = 0;
        let mut old = 0;
        for lot in world.arbitrage_lots() {
            if lot.has_partial_sale() { partial.insert(lot.id); }
            if matches!(lot.state, FreightState::Delivered { .. }) {
                waiting += 1;
                untouched += usize::from(!lot.has_partial_sale());
                let arrived = first_arrival.entry(lot.id).or_insert(day);
                old += usize::from(*arrived <= 150);
            }
            bought.insert(lot.id);
            if matches!(lot.state, FreightState::Sold { .. })
                && sold.insert(lot.id)
                && matches!(
                    lot.good.as_str(),
                    "wheat" | "rice" | "sugar" | "coal" | "steel" | "kerosene"
                )
            {
                bulk += 1;
            }
        }
        if day > 100 && bought.len() > previous { post_100_days += 1; }
        previous = bought.len();
        eprintln!("494A day={day} managers={active} bought={} sold={} buying_days_after_100={post_100_days} delivered_unsold={waiting} zero_fills={untouched} waiting_since_150={old} partial_lots={}",
            bought.len(), sold.len(), partial.len());
        let famine = world
            .macro_economy
            .local
            .values()
            .map(|n| n.famine_deaths)
            .sum::<u64>();
        let (orders, delivered, started, switched) = world.retrofit_counts();
        if days == 180 && matches!(day, 90 | 180) {
            world.validate_kits()?;
            world.validate_retrofits()?;
            let shares = world.private_credit().retrofit_loans().count();
            let loans = world
                .private_credit()
                .retrofit_loans()
                .map(|l| l.order())
                .collect::<BTreeSet<_>>()
                .len();
            eprintln!("P494B day={day} loans={loans} shares={shares} orders={orders} delivered={delivered} started={started} switched={switched}");
        }
        writeln!(daily, "{day},{:.3},{cash},{authorized},{net},{goods},{error:e},{famine},{},{},{bulk},{orders},{delivered},{started},{switched}",
            timer.elapsed().as_secs_f64(), bought.len(), sold.len())?;
        if day % 30 == 0 || day == days {
            eprintln!("reserves day={day} changed={} (subscribed metal, redeemed metal, cleared, fiscal draws, bank face, personal face)={:?}", changed.len(),world.reserve_totals());
        }
        reserves.flush()?;
        daily.flush()?;
    }
    eprintln!("494A manager_pay={wages:?} fed_days={meals:?}");
    assert!(wages.values().all(|paid| *paid > 0));
    assert_eq!(active, 5);
    assert!(post_100_days > 0);
    assert!(!partial.is_empty());
    if days == 180 {
        world.check_492_reload(&bootstrap)?;
        assert_eq!(changed.len(), 55);
        let (subscriptions, redemptions, cleared, _, _, _) = world.reserve_totals();
        assert!(subscriptions > 0 && redemptions > 0 && cleared > 0);
    }
    Ok(())
}
