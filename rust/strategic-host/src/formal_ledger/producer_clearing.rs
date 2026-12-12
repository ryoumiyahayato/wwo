//! The source also distributes issued money. Only actual market redemptions
//! earn a claim here. Neither the opening budget nor a reserve conversion does.
use super::{Account, Ledger, PaymentLeg, Receipt, CURRENCY, MAX_AMOUNT, SOURCE};
use crate::{formal_clock::MINUTES_PER_DAY, formal_save::invalid};
use std::{collections::BTreeMap, io};

#[derive(Default)]
struct Position {
    net: i128,
    redeemed_at: i64,
    redeemed: i128,
}

#[derive(Default)]
pub(super) struct Positions {
    sellers: BTreeMap<String, Position>,
    advance_minute: i64,
    advances: i128,
}

impl Positions {
    pub(super) fn record(&mut self, tx: &Receipt<'_>, kind: &str, center: &str) {
        if tx.to == SOURCE && kind == "producer_receipts"
            && tx.from.starts_with("account:market_receipts:") && tx.id.starts_with("producer-receipts:")
        {
            let seller = self.sellers.entry(center.to_owned()).or_default();
            seller.net += i128::from(tx.amount);
            if seller.redeemed_at != tx.minute {
                seller.redeemed_at = tx.minute;
                seller.redeemed = 0;
            }
            seller.redeemed += i128::from(tx.amount);
        } else if tx.from == SOURCE && matches!(kind, "producer_receipts" | "employer_reserve") {
            self.sellers.entry(center.to_owned()).or_default().net -= i128::from(tx.amount);
            if tx.id.starts_with("merchant-opening:") || tx.id.starts_with("arbitrage-funding:") {
                if self.advance_minute != tx.minute {
                    self.advance_minute = tx.minute;
                    self.advances = 0;
                }
                self.advances += i128::from(tx.amount);
            }
        }
    }
}

// Cumulative integer apportionment keeps the last centime and never gives
// a claimant more than its invoice. All weights are settled minor units.
fn apportion(amount: i64, weights: impl Iterator<Item = i64> + Clone) -> impl Iterator<Item = i64> {
    let total = weights.clone().map(i128::from).sum::<i128>().max(1);
    let mut covered = 0i128;
    let mut posted = 0i64;
    weights.map(move |weight| {
        covered += i128::from(weight);
        let target = ((covered * i128::from(amount) + total / 2) / total) as i64;
        let part = target - posted;
        posted = target;
        part
    })
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ClassFlow {
    pub income: i64,
    pub spent: i64,
    pub closing: i64,
}

/// A completed shift's single invoice, already net of materials and payroll.
/// Its local cash debit is reserved when the plant completes the shift.
pub(crate) struct PlantInvoice {
    pub account: String,
    pub site: String,
    pub reference: String,
    pub surplus: i64,
}

impl PlantInvoice {
    pub(crate) fn pay(&self, ledger: &mut Ledger, market: &str, minute: i64, funded: i64) -> io::Result<()> {
        // Existing plant payments convert statistical working cash. Only the
        // uncovered part still needs conversion. Keep one original goods receipt.
        ledger.pay_with_market_reserve(market, self.surplus - funded, &self.reference, minute, |ledger, _| {
            ledger.transfer(&self.reference, &format!("account:market_receipts:{market}"),
                &self.account, self.surplus, minute, "goods", &self.site)
        })
    }
}

impl Ledger {
    /// Close yesterday after both merchant advances have posted. Keep the
    /// current redemption window liquid for today's arbitrage. A center may
    /// have borrowed more than it sold, so also cap the whole book, pro rata.
    pub(crate) fn producer_budgets(&self, minute: i64) -> BTreeMap<String, i64> {
        let book = &self.producer_clearing;
        let mut today = 0;
        let mut net = 0;
        let mut eligible = BTreeMap::new();
        for (center, seller) in &book.sellers {
            let fresh = if seller.redeemed_at == minute { seller.redeemed } else { 0 };
            today += fresh;
            net += seller.net;
            let due = (seller.net - fresh).clamp(0, i128::from(MAX_AMOUNT)) as i64;
            if due > 0 { eligible.insert(center.clone(), due); }
        }
        let source = &self.accounts[SOURCE];
        let advances = if book.advance_minute >= minute - MINUTES_PER_DAY { book.advances } else { 0 };
        let float = today.max(advances).max(1);
        let available = (i128::from(source.balance - source.reserved).min(net) - float).max(0);
        let claims = eligible.values().copied().map(i128::from).sum::<i128>();
        if claims > available {
            let shares = apportion(available as i64, eligible.values().copied()).collect::<Vec<_>>();
            for (due, share) in eligible.values_mut().zip(shares) { *due = share; }
        }
        eligible
    }

    /// Household wallets already received these earnings in local settlement.
    /// Post the ledger-backed part once, without topping up statistical cash.
    /// Previous cohort balances can fund actual purchases on the same market.
    pub(crate) fn settle_producer_income(
        &mut self, center: &str, market: &str, minute: i64, budget: i64,
        classes: [ClassFlow; 5], invoices: &[PlantInvoice],
    ) -> io::Result<()> {
        let batch = format!("producer-payout:{center}:{minute}");
        if self.has_payment_batch(&batch) { return Err(invalid("producer income already settled")); }
        let mut business = 0;
        for row in invoices {
            if !(1..=MAX_AMOUNT - business).contains(&row.surplus)
                || self.payment(&row.reference).is_some()
                || !self.accounts.get(&row.account).is_some_and(|a| a.role == "r1_firm" && a.denomination == CURRENCY)
            {
                return Err(invalid("invalid or already paid private plant invoice"));
            }
            business += row.surplus;
        }
        let claims = classes.map(|c| c.income);
        let due = claims.iter().map(|&n| i128::from(n)).sum::<i128>() + i128::from(business);
        let payout = i128::from(budget).min(due) as i64;
        let mut shares = apportion(payout, claims.into_iter().chain([business]));
        let earnings = std::array::from_fn::<_, 5, _>(|_| shares.next().unwrap());
        let working_cash = shares.next().unwrap();

        let indices = [0, 1, 2, 3, 4];
        let owners = indices.map(|c| format!("cohort:producers:{center}:{c}"));
        let accounts = owners.each_ref().map(|owner| format!("account:{owner}"));
        let mut purchases = [0; 5];
        for (c, account) in accounts.iter().enumerate() {
            if let Some(row) = self.accounts.get(account) {
                if row.owner != owners[c] || row.role != "r1_cohort" || row.denomination != CURRENCY {
                    return Err(invalid("wrong producer household account"));
                }
                let ClassFlow { spent, closing, .. } = classes[c];
                // Cash is fungible within one class, but not between classes.
                // Never spend today's credit or more than yesterday's paid orders.
                let wallet = i128::from(spent) + i128::from(closing);
                let liquid = i128::from(row.balance - row.reserved).min(wallet);
                purchases[c] = (liquid * i128::from(spent) / wallet.max(1)) as i64;
            } else if self.default_account(&owners[c]).is_some() {
                return Err(invalid("producer household already has a different account"));
            }
        }
        let retail = purchases.iter().sum::<i64>().min(business - working_cash);
        let market_account = format!("account:market_receipts:{market}");
        let new_market = !self.accounts.contains_key(&market_account);
        if working_cash + retail > 0 { self.ensure_market_seller(market)?; }
        let mut created = Vec::new();
        let income_ids = indices.map(|c| format!("{batch}:income:{c}"));
        let purchase_ids = indices.map(|c| format!("{batch}:retail:{c}"));
        let industry_id = format!("{batch}:industry");
        let mut legs = Vec::new();
        for (c, purchase) in apportion(retail, purchases.into_iter()).enumerate() {
            let account = &accounts[c];
            if earnings[c] > 0 {
                if !self.accounts.contains_key(account) {
                    self.insert_account(account.clone(), Account::new(&owners[c], "r1_cohort", 0));
                    created.push(account);
                }
                legs.push(PaymentLeg { id: &income_ids[c], from: SOURCE, to: account, amount: earnings[c],
                    kind: "producer_receipts", reference: center });
            }
            if purchase > 0 {
                legs.push(PaymentLeg { id: &purchase_ids[c], from: account, to: &market_account,
                    amount: purchase, kind: "purchase", reference: center });
            }
        }
        if working_cash > 0 {
            legs.push(PaymentLeg { id: &industry_id, from: SOURCE, to: &market_account, amount: working_cash,
                kind: "producer_receipts", reference: center });
        }
        if !legs.is_empty() {
            if let Err(err) = self.batch_payment(&batch, &legs, minute, &BTreeMap::new()) {
                for account in created { self.remove_account(account); }
                if new_market { self.remove_account(&market_account); }
                return Err(err);
            }
        }
        let funding = apportion(working_cash + retail, invoices.iter().map(|row| row.surplus));
        for (invoice, funded) in invoices.iter().zip(funding) {
            invoice.pay(self, market, minute, funded)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_ledger::SOURCE_OWNER;

    const DAY: i64 = MINUTES_PER_DAY;
    const MARKET: &str = "market:local";
    const CENTER: &str = "market:center:local";

    fn ledger() -> Ledger {
        let mut ledger = Ledger::initialize_people([("person:buyer", 1_000)]).unwrap();
        ledger.open_firm("firm:mill", "account:mill", 0).unwrap();
        ledger.buy_from_market("person:buyer", MARKET, "local-sale", 800, 0).unwrap();
        ledger
    }

    fn cash(ledger: &Ledger, owner: &str) -> i64 {
        ledger.default_account(owner).map_or(0, |account| account.cash)
    }

    fn invoice(minute: i64, surplus: i64) -> PlantInvoice {
        PlantInvoice { account: "account:mill".into(), site: "site:mill".into(),
            reference: format!("plant:account:mill:{minute}"), surplus }
    }

    #[test]
    fn only_redeemed_sales_net_of_merchant_draws_and_float_are_available() {
        let mut ledger = ledger();
        let peer = "market:center:other";
        assert!(ledger.producer_budgets(DAY).is_empty());
        ledger.redeem_producer_receipts(MARKET, CENTER, 500, DAY).unwrap();
        ledger.redeem_producer_receipts(MARKET, peer, 200, DAY).unwrap();
        assert!(ledger.producer_budgets(DAY).is_empty());
        ledger.transfer("merchant-opening:mill", SOURCE, "account:mill", 30, DAY,
            "employer_reserve", CENTER).unwrap();
        ledger.transfer("arbitrage-funding:1", SOURCE, "account:market_receipts:market:local",
            20, DAY, "producer_receipts", peer).unwrap();
        ledger.redeem_producer_receipts(MARKET, CENTER, 75, 2 * DAY).unwrap();
        assert_eq!(ledger.market_cash(MARKET), 45);
        let due = ledger.producer_budgets(2 * DAY);
        assert_eq!((due[CENTER], due[peer]), (470, 180));
        ledger.reserve("hold", SOURCE, 65).unwrap();
        let due = ledger.producer_budgets(2 * DAY);
        assert_eq!((due[CENTER], due[peer]), (423, 162));
        let restored = Ledger::restore(&ledger.snapshot(), true).unwrap();
        assert_eq!(restored.producer_budgets(2 * DAY), due);
        assert_eq!(restored.cash_conservation(), (1_000, 1_000));
    }

    #[test]
    fn actual_household_income_and_completed_private_invoices_share_one_payment() {
        let mut ledger = ledger();
        ledger.redeem_producer_receipts(MARKET, CENTER, 500, DAY).unwrap();
        ledger.redeem_producer_receipts(MARKET, CENTER, 100, 2 * DAY).unwrap();
        let mut classes = [ClassFlow::default(); 5];
        classes[0].income = 150;
        classes[1].income = 250;
        let bills = [invoice(2 * DAY, 100)];
        let vouchers = ledger.monetary_vouchers().len();
        let due = ledger.producer_budgets(2 * DAY)[CENTER];
        ledger.settle_producer_income(CENTER, MARKET, 2 * DAY, due, classes, &bills).unwrap();
        let worker = format!("cohort:producers:{CENTER}:0");
        let farm = format!("cohort:producers:{CENTER}:1");
        assert_eq!((cash(&ledger, &worker), cash(&ledger, &farm)), (150, 250));
        assert_eq!(cash(&ledger, SOURCE_OWNER), 100);
        assert_eq!(cash(&ledger, "firm:mill"), 100);
        assert_eq!(ledger.market_cash(MARKET), 200);
        assert_eq!(ledger.monetary_vouchers().len(), vouchers);
        assert_eq!(ledger.cash_conservation(), (1_000, 1_000));
        let saved = ledger.snapshot();
        let mut restored = Ledger::restore(&saved, true).unwrap();
        assert!(restored.settle_producer_income(CENTER, MARKET, 2 * DAY, due, classes, &bills).is_err());
        assert_eq!(restored.snapshot(), saved);

        // Day three has no new redemption. Preserve a centime, split 99
        // against 99 of wages and 99 of profit. Actual retail covers the rest.
        let mut next = [ClassFlow::default(); 5];
        next[0] = ClassFlow { income: 99, spent: 100, closing: 200 };
        let budget = restored.producer_budgets(3 * DAY)[CENTER];
        assert_eq!(budget, 99);
        restored.settle_producer_income(CENTER, MARKET, 3 * DAY, budget, next, &[invoice(3 * DAY, 99)]).unwrap();
        assert_eq!(cash(&restored, SOURCE_OWNER), 1);
        assert_eq!((cash(&restored, &worker), cash(&restored, &farm)), (150, 250));
        assert_eq!(cash(&restored, "firm:mill"), 199);
        assert_eq!(restored.monetary_vouchers().len(), vouchers);
        assert_eq!(restored.cash_conservation(), (1_000, 1_000));
    }

    #[test]
    fn failed_payout_keeps_accounts_and_unpaid_claims_intact() {
        let mut ledger = ledger();
        ledger.redeem_producer_receipts(MARKET, CENTER, 300, DAY).unwrap();
        let due = ledger.producer_budgets(2 * DAY)[CENTER];
        ledger.reserve("late-hold", SOURCE, 300).unwrap();
        let saved = ledger.snapshot();
        let income = [ClassFlow { income: 100, ..Default::default() }; 5];
        assert!(ledger.settle_producer_income(CENTER, MARKET, 2 * DAY, due, income, &[]).is_err());
        assert_eq!(ledger.snapshot(), saved);
        assert_eq!(ledger.cash_conservation(), (1_000, 1_000));
    }
}
