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
    let timer = Instant::now();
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
        writeln!(daily, "{day},{:.3},{cash},{authorized},{net},{goods},{error:e},{famine},{},{},{bulk},{orders},{delivered},{started},{switched}",
            timer.elapsed().as_secs_f64(), bought.len(), sold.len())?;
        if day % 30 == 0 || day == days {
            eprintln!("reserves day={day} changed={} (subscribed metal, redeemed metal, cleared, fiscal draws, bank face, personal face)={:?}", changed.len(),world.reserve_totals());
        }
        reserves.flush()?;
        daily.flush()?;
    }
    if days == 180 {
        world.check_492_reload(&bootstrap)?;
        assert_eq!(changed.len(), 55);
        let (subscriptions, redemptions, cleared, _, _, _) = world.reserve_totals();
        assert!(subscriptions > 0 && redemptions > 0 && cleared > 0);
    }
    Ok(())
}
