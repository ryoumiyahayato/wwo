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
#[ignore = "installed British opening, retrofit comparison at 90 and 180 days"]
fn p494_b_formal_retrofits() -> io::Result<()> {
    formal_days(180)
}

fn formal_days(days: i64) -> io::Result<()> {
    let out = PathBuf::from(std::env::var_os("WWO_YEAR_DIR").expect("WWO_YEAR_DIR"));
    let (_, mut world) = installed()?;
    world.validate_banknotes()?;
    let balances = world.currency_balances();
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
            assert_eq!(world.currency_balances(), balances, "currency day {day}");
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
            writeln!(
                reserves,
                "{day},{id},{},{},{},{:?}",
                q.reserves.gold, q.reserves.silver, q.outstanding, q.suspension
            )?;
        }
        for lot in world.arbitrage_lots() {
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
        reserves.flush()?;
        daily.flush()?;
    }
    Ok(())
}
