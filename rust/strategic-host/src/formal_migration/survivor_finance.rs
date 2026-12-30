//! Passenger savings remain in the original market/class until an actual
//! arrival. The manifest is a restriction on spending, not a second wallet.
use super::{Migration, MigrationFunds};
use crate::formal_ledger::MAX_AMOUNT;

pub(super) fn validate_principal(funds: &MigrationFunds, booked: u32) -> Result<(), String> {
    if booked == 0 || !funds.valid(booked)
        || funds.cash.iter().any(|&p| p > MAX_AMOUNT as f64)
    {
        return Err("迁移原订人数或原始净封存本金无效。".into());
    }
    Ok(())
}

// New contracts freeze whole centimes, after deducting the original fare.
// No household balance changes here. Do not call this on imported slots.
pub(super) fn prepare_new_principal(funds: &mut MigrationFunds, booked: u32) -> Result<(), String> {
    validate_principal(funds, booked)?;
    funds.cash = funds.cash.map(f64::floor);
    Ok(())
}

// Exact floor(p * live / booked). Ordinary wallets are already integral.
// A pre-ledger f64 may contain a fractional centime: decode its *stored*
// binary rational, not an adjacent f64 approximation of the product.
// Here p <= 2^53-1 and live <= u32::MAX; the numerator needs <= 85 bits.
// With 1 <= p <= MAX_AMOUNT, exponent is 1023..=1075 (shift 0..=52).
fn retained(p: f64, live: u64, booked: u64) -> f64 {
    if live == 0 || p < 1.0 { return 0.0; }
    debug_assert!(live <= booked && booked <= u64::from(u32::MAX));
    if p.fract() == 0.0 {
        return ((p as u128 * u128::from(live)) / u128::from(booked)) as f64;
    }
    let bits = p.to_bits();
    let sig = (1_u64 << 52) | (bits & ((1_u64 << 52) - 1));
    let exponent = ((bits >> 52) & 0x7ff) as u32;
    let scaled = u128::from(sig) * u128::from(live) / u128::from(booked);
    (scaled >> (1075 - exponent)) as f64
}

fn entitlement(row: &Migration, left: [u64; 5]) -> Result<[f64; 5], String> {
    let original = row.original.as_ref().ok_or("迁移缺少原订资金清单。")?;
    let funds = row.funds.as_ref().ok_or("迁移缺少当前资金清单。")?;
    if !row.savings_basis_matches(funds) {
        return Err("迁移当前资金的记账属性或市场与原储蓄封存见证不符。".into());
    }
    let booked = original.contract_load;
    if booked == 0 || original.classes.iter().copied().map(u128::from).sum::<u128>() != u128::from(booked) {
        return Err("迁移原订阶层人数与合同人数不符。".into());
    }
    // Only imported pre-ledger balances can have a decimal principal. Keep
    // their exact saved hold while nobody has died, until the actual arrival rounds its transfer.
    // Once an actual loss occurs, all five shares follow the new integer rule.
    let unchanged_legacy = !funds.ledger_backed && left == original.classes;
    let mut cash = [0.0; 5];
    for c in 0..5 {
        let (p, n) = (original.net_cash[c], original.classes[c]);
        if left[c] > n || !p.is_finite() || p < 0.0 || p > MAX_AMOUNT as f64
            || ((n == 0 || funds.source_market == funds.destination_market) && p != 0.0)
            || (funds.ledger_backed && p.fract() != 0.0)
        {
            return Err("迁移阶层幸存数或原始封存本金无效。".into());
        }
        cash[c] = if unchanged_legacy { p } else { retained(p, left[c], n) };
    }
    Ok(cash)
}

// ONLY for a fresh reservation or an identified, fully materialised legacy
// manifest. Never normalize a new-format save: validate it and fail closed.
pub(super) fn initialize_survivor_hold(row: &mut Migration) -> Result<(), String> {
    let funds = row.funds.as_ref().ok_or("迁移缺少初始资金清单。")?;
    let original = row.original.as_ref().ok_or("迁移未捕捉原始本金。")?;
    validate_principal(funds, row.members)?;
    if row.members != original.contract_load || funds.classes != original.classes || funds.cash != original.net_cash {
        return Err("不能将已减员或相互矛盾的迁移清单当作新票初始化。".into());
    }
    let cash = entitlement(row, funds.classes)?;
    row.funds.as_mut().expect("manifest checked").cash = cash;
    Ok(())
}

pub(super) fn validate_survivors(row: &Migration) -> Result<(), String> {
    let funds = row.funds.as_ref().ok_or("迁移缺少当前资金清单。")?;
    if !funds.valid(row.members) || funds.cash != entitlement(row, funds.classes)? {
        return Err("迁移现存人数或冻结金额和原始封存本金不相符。".into());
    }
    Ok(())
}

// The caller stages the population/remainder changes and publishes this row
// at the same daily boundary. A shrinking hold is already a release in the
// original household account; do not post the release as income, a refund or
// a credit. Applying the identical survivors twice changes nothing.
pub(super) fn apply_survivors(row: &mut Migration, left: [u64; 5]) -> Result<(), String> {
    validate_survivors(row)?;
    let before = row.funds.as_ref().expect("manifest validated");
    if left.iter().zip(before.classes).any(|(&n, old)| n > old) {
        return Err("不得用留守人口补入减员旅客。".into());
    }
    let members = u32::try_from(left.into_iter().map(u128::from).sum::<u128>())
        .map_err(|_| "迁移幸存总数溢出。")?;
    let cash = entitlement(row, left)?;
    // No fallible operations below this point.
    let funds = row.funds.as_mut().expect("manifest validated");
    funds.classes = left;
    funds.cash = cash;
    row.members = members;
    Ok(())
}

#[cfg(test)]
mod checks {
    use super::retained;

    // Included for the later authorized application round; not evaluated
    // during preparation of the outside-repository candidate.
    #[test]
    fn successive_losses_are_always_priced_from_the_sealed_principal() {
        assert_eq!(retained(10., 5, 6), 8.);
        assert_eq!(retained(10., 3, 6), 5.);
        assert_eq!(retained(8., 3, 5), 4.); // the forbidden recursive result
        assert_eq!(retained(10., 0, 6), 0.);
        assert_eq!(retained(0., 0, 0), 0.);
    }

    #[test]
    fn old_binary_principal_has_no_round_up_or_fictional_centime() {
        assert_eq!(retained(10.75, 4, 4), 10.);
        assert_eq!(retained(10.75, 3, 4), 8.);
        assert_eq!(retained(10.75, 2, 4), 5.);
        assert_eq!(retained(1.0_f64.next_down(), 4, 4), 0.);
        assert_eq!(retained(3.0_f64.next_down(), 2, 3), 1.);
    }
}
