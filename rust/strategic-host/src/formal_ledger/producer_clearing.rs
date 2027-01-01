//! The source also distributes issued money. Only actual market redemptions
//! earn a claim here. Neither the opening budget nor a reserve conversion does.
use super::{Account, Ledger, PaymentLeg, Receipt, Reservation, CURRENCY, MAX_AMOUNT, SOURCE};
use crate::{formal_clock::MINUTES_PER_DAY, formal_save::invalid};
use std::{collections::BTreeMap, io};

const LEVY_HOLD: &str = "domestic-tax-hold:";

/// Parts of an already funded payment, never an additional withdrawal.
#[derive(Default)]
pub(crate) struct WorkerSplit {
    pub(crate) deducted: [i64; 5],
    pub(crate) recipients: BTreeMap<String, i64>,
}

impl WorkerSplit {
    fn prepare(&self, ledger:&Ledger, id:&str, gross:[i64;5]) -> io::Result<([i64;5],Vec<String>)> {
        let mut net=gross;
        let mut balance=0_i128;
        for (n,part) in net.iter_mut().zip(self.deducted) {
            if !(0..=*n).contains(&part) {return Err(invalid("factory wage exceeds funded class payment"));}
            *n-=part;
            balance+=i128::from(part);
        }
        let mut ids=Vec::new();
        for (account,&paid) in &self.recipients {
            if paid<=0 || !ledger.accounts.get(account).is_some_and(|a|
                a.role==super::PERSONAL_ROLE && a.denomination==CURRENCY) {
                return Err(invalid("invalid factory wage beneficiary"));
            }
            balance-=i128::from(paid);
            ids.push(format!("{id}:worker:{account}"));
        }
        if balance!=0 {return Err(invalid("factory wage split does not balance"));}
        Ok((net,ids))
    }

    fn append<'a>(&'a self, ids:&'a [String], legs:&mut Vec<PaymentLeg<'a>>,
        from:&'a str, kind:&'a str, reference:&'a str) {
        for ((account,&amount),id) in self.recipients.iter().zip(ids) {
            legs.push(PaymentLeg {id,from,to:account,amount,kind,reference});
        }
    }
}

fn tax_hold(center: &str) -> String { format!("{LEVY_HOLD}{center}") }

// Native snapshots pass through serde_json::Value. Keep wide cumulative
// values exact without requiring a version change or using floating points.
pub(crate) mod wide_tax_amount {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(n: &i128, serializer: S) -> Result<S::Ok, S::Error> {
        match i64::try_from(*n) {
            Ok(value) => serializer.serialize_i64(value),
            Err(_) => serializer.serialize_str(&n.to_string()),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<i128, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Amount { Small(i64), Large(String) }
        match Amount::deserialize(deserializer)? {
            Amount::Small(value) => Ok(i128::from(value)),
            Amount::Large(value) => value.parse().map_err(serde::de::Error::custom),
        }
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    net: i128,
    redeemed_at: i64,
    redeemed: i128,
    // Only settled domestic turnover, never a conversion, subsidy or loan.
    #[serde(default)]
    sales_at: i64,
    #[serde(default)]
    sales: i128,
    // Rebuilt from the same real payments as net, including the compacted prefix.
    #[serde(default, with = "wide_tax_amount")]
    total_sales: i128,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Positions {
    sellers: BTreeMap<String, Position>,
    advance_minute: i64,
    advances: i128,
}

impl Positions {
    pub(super) fn record(&mut self, tx: &Receipt<'_>, kind: &str, center: &str) {
        let retail = tx.to == SOURCE && kind == "producer_receipts" &&
            tx.from.starts_with("account:market_receipts:") && tx.id.starts_with("producer-receipts:retail:");
        let materials = tx.to == SOURCE && kind == "goods" && tx.id.starts_with("factory-spot-inputs:");
        if retail || materials {
            let seller = self.sellers.entry(center.to_owned()).or_default();
            if seller.sales_at != tx.minute { seller.sales_at = tx.minute; seller.sales = 0; }
            seller.sales += i128::from(tx.amount);
            // Ledger receipts are each capped at MAX_AMOUNT and their total
            // count (including compacted time) is far below the i128 limit.
            seller.total_sales += i128::from(tx.amount);
        }
        if materials || (tx.to == SOURCE && kind == "producer_receipts"
            && tx.from.starts_with("account:market_receipts:") && tx.id.starts_with("producer-receipts:"))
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

mod households;

/// A completed shift's single invoice, net of materials and ordinary payroll.
/// Any hiring premium comes out of this invoice, never an extra conversion.
pub(crate) struct PlantInvoice {
    pub account: String,
    pub site: String,
    pub reference: String,
    pub surplus: i64,
    pub premium: i64,
}

impl PlantInvoice {
    pub(crate) fn pay(&self, ledger: &mut Ledger, market: &str, minute: i64, funded: i64) -> io::Result<()> {
        if funded != self.surplus { return Err(invalid("unfunded plant invoice")); }
        let new = ledger.payment(&self.reference).is_none();
        ledger.checkout_invoice(self, market, minute, funded)?;
        if new { ledger.factory.earned(&self.account, &self.site, self.surplus); }
        Ok(())
    }
}

/// Single-use marker for a successful daily close. Never persisted across
/// compaction or a reload; passing it consumes it.
pub(crate) struct HouseholdIncomeCursor(usize);

/// Temporary authorization, not a balance. Cash stays with this seller
/// until an actual booking uses it. Nothing can be carried to the next auction.
pub(crate) struct Reorder {
    center: String,
    market: String,
    minute: i64,
    protected: i64,
    left: i64,
}

impl Reorder {
    pub(crate) fn left(&self) -> i64 { self.left }
}

impl Ledger {
    /// The firm's own free wallet, net of arrears and sibling sites' earned
    /// funds. Never count a customer cart, an uncollected invoice or a hold.
    pub(crate) fn operating_cash(&self, payer: &str, firm: &str) -> i64 {
        self.accounts.get(payer).filter(|a| a.firm_role() && a.denomination == CURRENCY)
            .map_or(0, |a| (a.balance - a.reserved - self.dividend_guard(payer, firm)).max(0))
    }

    pub(crate) fn operating_payee(&self, payer: &str) -> bool {
        self.accounts.get(payer).is_some_and(|a| a.firm_role() && a.denomination == CURRENCY)
    }

    /// One atomic working-capital debit: the local producers receive the
    /// physical inputs' sale and the workers their wages. No output is paid for here.
    pub(crate) fn fund_factory_shift(&mut self, payer: &str, firm: &str, site: &str,
        center: &str, minute: i64, materials: i64, wages: i64) -> io::Result<()> {
        self.fund_factory_workers(payer,firm,site,center,minute,materials,wages,&WorkerSplit::default())
    }

    pub(crate) fn fund_factory_workers(&mut self, payer: &str, firm: &str, site: &str,
        center: &str, minute: i64, materials: i64, wages: i64, split:&WorkerSplit) -> io::Result<()> {
        let bill = materials.checked_add(wages).filter(|&v| v <= self.operating_cash(payer,firm))
            .ok_or_else(|| invalid("factory operating cash is unavailable"))?;
        if materials < 0 || wages <= 0 || bill <= 0 { return Err(invalid("invalid private shift invoice")); }
        let workers = format!("account:cohort:producers:{center}:0");
        let input_id = format!("factory-spot-inputs:{site}:{minute}");
        let wage_id = format!("private-wage:{site}:{minute}");
        let (net,ids)=split.prepare(self,&wage_id,[wages,0,0,0,0])?;
        let mut legs=Vec::new();
        if materials>0 {legs.push(PaymentLeg {id:&input_id,from:payer,to:SOURCE,amount:materials,kind:"goods",reference:center});}
        if net[0]>0 {legs.push(PaymentLeg {id:&wage_id,from:payer,to:&workers,amount:net[0],kind:"wage",reference:site});}
        split.append(&ids,&mut legs,payer,"wage",site);
        self.batch_payment(&format!("factory-own:{site}:{minute}"),&legs,minute,&BTreeMap::new())
    }

    pub(crate) fn pay_hiring_premium(&mut self, payer:&str, center:&str, site:&str,
        minute:i64, amount:i64, split:&WorkerSplit)->io::Result<()> {
        if split.recipients.is_empty() && split.deducted==[0;5] {
            return self.pay_private_income(payer,center,site,minute,amount,"wage");
        }
        if !self.accounts.get(payer).is_some_and(|a|a.firm_role() && a.denomination==CURRENCY) {
            return Err(invalid("missing private operating account"));
        }
        let wage_id=format!("private-wage:{site}:{minute}");
        let (net,ids)=split.prepare(self,&wage_id,[amount,0,0,0,0])?;
        let workers=self.opening_class_account(center,0)?;
        let mut legs=Vec::new();
        if net[0]>0 {legs.push(PaymentLeg {id:&wage_id,from:payer,to:&workers,amount:net[0],kind:"wage",reference:site});}
        split.append(&ids,&mut legs,payer,"wage",site);
        self.batch_payment(&format!("factory-premium:{site}:{minute}"),&legs,minute,&BTreeMap::new())
    }

    /// Lifetime posted turnover for this physical center. The finance book
    /// consumes the increment once; advancing the receipt minute never loses it.
    pub(crate) fn domestic_sales(&self, center: &str) -> i128 {
        self.producer_clearing.sellers.get(center).map_or(0, |p| p.total_sales)
    }

    pub(crate) fn domestic_tax_held(&self, center: &str, market: &str) -> io::Result<i64> {
        let Some(held) = self.regional.as_ref()
            .and_then(|r| r.reservations.get(&tax_hold(center))) else { return Ok(0); };
        if held.account_id != Self::market_account_id(market) {
            return Err(invalid("domestic tax hold has the wrong market"));
        }
        Ok(held.amount)
    }

    pub(crate) fn domestic_tax_hold_centers(&self) -> impl Iterator<Item = &str> {
        self.regional.iter().flat_map(|r| r.reservations.keys())
            .filter_map(|id| id.strip_prefix(LEVY_HOLD))
    }

    /// Keep the collectible portion of paid sales until the fiscal review.
    /// The creditor is carried by finance; this is existing cash, not an order
    /// budget. Net proceeds are reduced here, not again at the later remittance.
    pub(crate) fn fund_sales_levy(&mut self, center: &str, market: &str, minute: i64,
        sale_increment: i128, assessed: i128, senior: i64) -> io::Result<i64> {
        let collector = Self::market_account_id(market);
        let id = format!("sale-levy-funding:{center}:{minute}");
        if let Some(paid) = self.posted_amount(&id, SOURCE, &collector, "producer_receipts", center) {
            return Ok(paid);
        }
        let held = self.domestic_tax_held(center, market)?;
        let Some(position) = self.producer_clearing.sellers.get(center) else { return Ok(0); };
        let Some(regional) = self.regional.as_ref() else { return Ok(0); };
        let Some(target) = self.accounts.get(&collector) else { return Ok(0); };
        if target.role != super::MARKET_ROLE || target.owner != market || target.denomination != CURRENCY
            || sale_increment < 0 || assessed < i128::from(held) || senior < 0 {
            return Err(invalid("invalid domestic tax cash backing"));
        }
        let source = &self.accounts[SOURCE];
        let room = i128::from(MAX_AMOUNT - target.balance);
        let pay = (position.net - i128::from(senior)).max(0)
            .min(sale_increment).min(assessed - i128::from(held))
            .min(i128::from(source.balance - source.reserved))
            .min(room) as i64;
        if pay > 0 {
            let key = tax_hold(center);
            let existing = regional.reservations.get(&key).map_or(0, |r| r.amount);
            let new_hold = existing.checked_add(pay).filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("domestic tax hold exceeds account limit"))?;
            self.transfer(&id, SOURCE, &collector, pay, minute, "producer_receipts", center)?;
            // Before transfer, reservations <= balance. The exact same credit
            // is now held: no intervening callers, fallible posts or new money.
            self.accounts.get_mut(&collector).unwrap().reserved += pay;
            self.regional.as_mut().unwrap().reservations.insert(key, Reservation {
                account_id: collector, amount: new_hold,
            });
        }
        Ok(pay)
    }

    /// One posting consumes the exact same held cents it distributes.
    pub(crate) fn remit_domestic_sales_tax(&mut self, unit: &str, market: &str, day: i64,
        releases: &BTreeMap<String, i64>, recipients: &BTreeMap<String, i64>) -> io::Result<()> {
        let collector = Self::market_account_id(market);
        let minute = day.checked_mul(MINUTES_PER_DAY).ok_or_else(|| invalid("invalid fiscal review day"))?;
        let mut holds = Vec::with_capacity(releases.len());
        let mut funded = 0_i128;
        for (center, &amount) in releases {
            if amount <= 0 || amount > self.domestic_tax_held(center, market)? {
                return Err(invalid("domestic remittance exceeds the held tax"));
            }
            holds.push((tax_hold(center), amount));
            funded += i128::from(amount);
        }
        if funded != recipients.values().map(|&n| i128::from(n)).sum::<i128>() {
            return Err(invalid("domestic remittance does not match its backing"));
        }
        if funded == 0 { return Ok(()); }
        let ids: Vec<_> = recipients.keys().map(|account| format!("levy:{unit}:{account}:{day}")).collect();
        let legs: Vec<_> = recipients.iter().zip(&ids).map(|((account, &amount), id)| PaymentLeg {
            id, from: &collector, to: account, amount, kind: "market_levy", reference: unit,
        }).collect();
        let holds = holds.iter().map(|(key, amount)| (key.as_str(), *amount)).collect();
        self.batch_payment(&format!("domestic-levy-close:{unit}:{day}"), &legs, minute, &holds)
    }

    /// Protect earned pay, yesterday's unpaid claims and other centers. Neither
    /// unsold stock nor an unfilled request can back the first centime.
    pub(crate) fn reorder_limit(&self, center: &str, market: &str, minute: i64,
        requested: i64, protected: i64) -> Option<Reorder> {
        if requested <= 0 || protected < 0 { return None; }
        let id = format!("producer-receipts:retail:{center}:{minute}");
        let sold = self.payment(&id)?.amount;
        let account = Ledger::market_account_id(market);
        if !self.has_payment(&id,&account,SOURCE,sold,"producer_receipts",center) { return None; }
        let cash = &self.accounts[SOURCE];
        let net = self.producer_clearing.sellers.get(center)?.net;
        let limit = sold.min(requested).min(cash.balance - cash.reserved);
        let left = (net - i128::from(protected)).clamp(0,i128::from(limit)) as i64;
        (left > 0).then(|| Reorder { center: center.into(), market: market.into(), minute, protected, left })
    }

    /// The booking callback is atomic. A failed quote keeps no reservation,
    /// payment record, or claim against the real sale. Unlike post_conversion,
    /// this leg uses existing cash, not an issue or a currency voucher.
    pub(crate) fn pay_reorder(&mut self, cap: &mut Reorder, center: &str, market: &str,
        minute: i64, reference: &str, amount: i64, pay: impl FnOnce(&mut Self) -> io::Result<()>) -> io::Result<()> {
        if cap.center != center || cap.market != market || cap.minute != minute
            || !(1..=cap.left).contains(&amount)
            || self.producer_clearing.sellers.get(center)
                .is_none_or(|s| s.net - i128::from(cap.protected) < i128::from(amount)) {
            return Err(invalid("invalid reorder authorization"));
        }
        let account = Self::market_account_id(market);
        let id = format!("reorder:{reference}");
        let previous = self.last_minute;
        self.transfer(&id, SOURCE, &account, amount, minute, "producer_receipts", center)?;
        if let Err(error) = pay(self) {
            // Both endpoints are cashbooks, not firms. Reverse exactly the
            // indexes touched by index_receipt, including the seller position.
            self.transactions.pop();
            self.transaction_indexes.remove(&id);
            let source = self.accounts.get_mut(SOURCE).unwrap();
            source.receipts.pop();
            source.balance += amount;
            let receiver = self.accounts.get_mut(&account).unwrap();
            receiver.receipts.pop();
            receiver.balance -= amount;
            self.producer_clearing.sellers.get_mut(center).unwrap().net += i128::from(amount);
            self.last_minute = previous;
            return Err(error);
        }
        cap.left -= amount;
        Ok(())
    }

    /// Opening capital and restocking proceeds must precede the invoice
    /// (a single batch cannot spend incoming credits). Undo only these
    /// advances if the atomic checkout rejects a hold or a payment leg.
    pub(crate) fn with_merchant_advances(
        &mut self, batch: &str, legs: &[PaymentLeg<'_>], minute: i64,
        checkout: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<()> {
        if legs.is_empty() { return checkout(self); }
        if !batch.starts_with("arbitrage-funding:") || legs.len() > 2
            || legs.iter().any(|l| l.from != SOURCE
                || !matches!(l.kind, "employer_reserve" | "producer_receipts")) {
            return Err(invalid("invalid merchant advances"));
        }
        self.with_funding(batch, legs, minute, checkout)
    }

    pub(crate) fn with_retrofit_advance(
        &mut self, leg: PaymentLeg<'_>, minute: i64,
        checkout: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<()> {
        if leg.kind != "loan_issue" || !self.accounts.get(leg.from).is_some_and(|a| a.role == "commercial_bank")
            || !leg.reference.starts_with("pm-order:") || self.factory.tracks(leg.from) {
            return Err(invalid("invalid retrofit lender"));
        }
        self.with_funding(&format!("retrofit-funding:{}", leg.reference), &[leg], minute, checkout)
    }

    /// Commit the shortfall and the current installment together. A failed
    /// lender batch also restores the sponsor's own spending attribution.
    pub(crate) fn guaranteed_retrofit_payment(
        &mut self, grant: PaymentLeg<'_>, batch: &str, repayments: &[PaymentLeg<'_>], minute: i64,
    ) -> io::Result<()> {
        if grant.kind != "production_subsidy" || !grant.id.starts_with("affiliation:guarantee:retrofit:")
            || !batch.starts_with("retrofit-service:")
            || repayments.iter().any(|p| p.from != grant.to
                || !matches!(p.kind, "loan_repayment" | "private_loan_interest"))
            || repayments.iter().map(|p| i128::from(p.amount)).sum::<i128>() < i128::from(grant.amount) {
            return Err(invalid("guarantee requires a funded retrofit installment"));
        }
        let payer = grant.from;
        let summary = self.accounts.get(payer).filter(|a| a.denomination == CURRENCY)
            .ok_or_else(|| invalid("missing domestic guarantor account"))?.summary.clone();
        let restore = self.factory.save_payer(payer);
        let result = self.with_funding(&format!("affiliation-funding:{batch}"), &[grant], minute, |ledger|
            ledger.batch_payment(batch, repayments, minute, &BTreeMap::new()));
        if result.is_err() {
            self.accounts.get_mut(payer).unwrap().summary = summary;
            restore(&mut self.factory);
        }
        result
    }

    fn with_funding(
        &mut self, batch: &str, legs: &[PaymentLeg<'_>], minute: i64,
        checkout: impl FnOnce(&mut Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let previous = self.last_minute;
        let positions = self.producer_clearing.clone();
        let recipients = legs.iter().map(|l| {
            let a = self.accounts.get(l.to).ok_or_else(|| invalid("missing advance recipient"))?;
            Ok((l.to, a.summary.clone()))
        }).collect::<io::Result<Vec<_>>>()?;
        self.batch_payment(batch, legs, minute, &BTreeMap::new())?;
        if let Err(err) = checkout(self) {
            let reversals = legs.iter().map(|leg| Receipt {
                id: leg.id, from: leg.to, to: leg.from, currency: CURRENCY,
                amount: leg.amount, minute,
            }).collect::<Vec<_>>();
            self.apply_receipts(&reversals, &BTreeMap::new())?;
            self.regional.as_mut().unwrap().payment_batches.remove(batch);
            for (leg, (to, summary)) in legs.iter().zip(recipients).rev() {
                let receipt = self.transactions.pop().unwrap();
                assert_eq!(receipt.id.as_ref(), leg.id);
                self.transaction_indexes.remove(leg.id);
                let source = self.accounts.get_mut(leg.from).unwrap();
                source.receipts.pop();
                let target = self.accounts.get_mut(to).unwrap();
                target.receipts.pop();
                target.summary = summary;
            }
            self.producer_clearing = positions;
            self.last_minute = previous;
            return Err(err);
        }
        Ok(())
    }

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

    /// Yesterday's class incomes are claims, not additional spendable cash.
    /// The retail window posts purchases separately, even without plant invoices.
    #[cfg(test)]
    pub(crate) fn settle_producer_income(
        &mut self, center: &str, market: &str, minute: i64, budget: i64,
        claims: [i64; 5], invoices: &[PlantInvoice],
    ) -> io::Result<[i64; 5]> {
        self.settle_producer_workers(center,market,minute,budget,claims,invoices,
            |_|Ok(WorkerSplit::default()),|_|WorkerSplit::default())
    }

    pub(crate) fn settle_producer_workers(
        &mut self, center:&str, market:&str, minute:i64, budget:i64, claims:[i64;5],
        invoices:&[PlantInvoice], split:impl FnOnce([i64;5])->io::Result<WorkerSplit>,
        premium:impl Fn(&PlantInvoice)->WorkerSplit,
    )->io::Result<[i64;5]> {
        let batch = format!("producer-payout:{center}:{minute}");
        if self.has_payment_batch(&batch) { return Err(invalid("producer income already settled")); }
        let mut business = 0;
        for row in invoices {
            if !(1..=MAX_AMOUNT - business).contains(&row.surplus)
                || !(0..=row.surplus).contains(&row.premium)
                || self.payment(&row.reference).is_some()
                || !self.accounts.get(&row.account).is_some_and(|a| a.firm_role() && a.denomination == CURRENCY)
            {
                return Err(invalid("invalid or already paid private plant invoice"));
            }
            business += row.surplus;
        }
        if budget < 0 || claims.iter().any(|n| *n < 0) {
            return Err(invalid("invalid producer claims"));
        }
        let due = claims.iter().map(|&n| i128::from(n)).sum::<i128>() + i128::from(business);
        if business > 0 && due > i128::from(budget) {
            return Err(invalid("producer budget cannot cover contracted invoices"));
        }
        let payout = i128::from(budget).min(due) as i64;
        let mut shares = apportion(payout, claims.into_iter().chain([business]));
        let earnings = std::array::from_fn::<_, 5, _>(|_| shares.next().unwrap());
        let working_cash = shares.next().unwrap();
        self.post_producer_payout(&batch, center, market, minute, earnings, working_cash,&split(earnings)?)?;
        let funding = apportion(working_cash, invoices.iter().map(|row| row.surplus));
        for (invoice, funded) in invoices.iter().zip(funding) {
            invoice.pay(self, market, minute, funded)?;
            if invoice.premium > 0 {
                self.pay_hiring_premium(&invoice.account,center,&invoice.site,minute,invoice.premium,&premium(invoice))?;
            }
        }
        Ok(earnings)
    }

    /// Close the retail window after delivery. Only its posted remittance,
    /// net of any seller overdraft, can service earned but unpaid income.
    #[cfg(test)]
    pub(crate) fn settle_retail_income(&mut self, center: &str, market: &str, minute: i64,
        claims: [i64; 5]) -> io::Result<[i64; 5]> {
        self.settle_retail_workers(center,market,minute,claims,|_|Ok(WorkerSplit::default()))
    }

    pub(crate) fn settle_retail_workers(&mut self, center:&str, market:&str, minute:i64,
        claims:[i64;5],split:impl FnOnce([i64;5])->io::Result<WorkerSplit>)->io::Result<[i64;5]> {
        let Some(sale) = self.payment(&format!("producer-receipts:retail:{center}:{minute}"))
            else { return Ok([0; 5]); };
        let batch = format!("retail-income:{center}:{minute}");
        if self.has_payment_batch(&batch) || claims.iter().any(|n| !(0..=MAX_AMOUNT).contains(n)) {
            return Err(invalid("invalid or repeated retail earnings"));
        }
        let net = self.producer_clearing.sellers.get(center).map_or(0, |s| s.net);
        let amount = net.clamp(0, i128::from(sale.amount.min(claims.iter().sum()))) as i64;
        let mut shares = apportion(amount, claims.into_iter());
        let earnings = std::array::from_fn(|_| shares.next().unwrap());
        self.post_producer_payout(&batch, center, market, minute, earnings, 0,&split(earnings)?)?;
        Ok(earnings)
    }

    /// Finance real market restocking out of the collector's posted sales.
    /// Neither an unpaid seller's claim nor tomorrow's carry is free cash.
    pub(crate) fn wholesale_cash(&mut self, center: &str, market: &str, minute: i64,
        maximum: i64, protected: i64) -> io::Result<i64> {
        if maximum < 0 || protected < 0 { return Err(invalid("invalid wholesale claim")); }
        let Some(sale) = self.payment(&format!("producer-receipts:retail:{center}:{minute}"))
            else { return Ok(0); };
        let source = &self.accounts[SOURCE];
        let net = self.producer_clearing.sellers.get(center).map_or(0, |s| s.net);
        let limit = maximum.min(sale.amount).min(source.balance - source.reserved);
        let free = (net - i128::from(protected)).clamp(0, i128::from(limit)) as i64;
        let batch = format!("wholesale-funding:{center}:{minute}");
        if self.has_payment_batch(&batch) { return Err(invalid("wholesale already funded")); }
        if free > 0 {
            self.post_producer_payout(&batch, center, market, minute, [0; 5], free,&WorkerSplit::default())?;
        }
        Ok(free)
    }

    fn post_producer_payout(&mut self, batch: &str, center: &str, market: &str, minute: i64,
        earnings: [i64; 5], working_cash: i64, split:&WorkerSplit) -> io::Result<()> {
        let (earnings,worker_ids)=split.prepare(self,batch,earnings)?;
        let indices = [0, 1, 2, 3, 4];
        let owners = indices.map(|c| households::owner(center, c));
        let accounts = owners.each_ref().map(|owner| format!("account:{owner}"));
        for (owner, account) in owners.iter().zip(&accounts) {
            self.validate_cohort(owner, account)?;
        }
        let market_account = Ledger::market_account_id(market);
        let new_market = !self.accounts.contains_key(&market_account);
        if working_cash > 0 { self.ensure_market_seller(market)?; }
        let mut created = Vec::new();
        let income_ids = indices.map(|c| format!("{batch}:income:{c}"));
        let industry_id = format!("{batch}:industry");
        let mut legs = Vec::new();
        for c in indices {
            let account = &accounts[c];
            if earnings[c] > 0 {
                if !self.accounts.contains_key(account) {
                    self.insert_account(account.clone(), Account::new(&owners[c], "r1_cohort", 0));
                    created.push(account);
                }
                legs.push(PaymentLeg { id: &income_ids[c], from: SOURCE, to: account, amount: earnings[c],
                    kind: "producer_receipts", reference: center });
            }
        }
        split.append(&worker_ids,&mut legs,SOURCE,"producer_receipts",center);
        if working_cash > 0 {
            legs.push(PaymentLeg { id: &industry_id, from: SOURCE, to: &market_account, amount: working_cash,
                kind: "producer_receipts", reference: center });
        }
        if !legs.is_empty() {
            if let Err(err) = self.batch_payment(batch, &legs, minute, &BTreeMap::new()) {
                for account in created { self.remove_account(account); }
                if new_market { self.remove_account(&market_account); }
                return Err(err);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::formal_bootstrap::market_party::LocalPopulation;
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
            reference: format!("plant:account:mill:{minute}"), surplus, premium: 0 }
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
        let classes = [150, 250, 0, 0, 0];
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

        // Actual retail posts once at checkout. Its redemption funds tomorrow's
        // invoice, with no second withdrawal from the worker.
        restored.pay_household_orders(LocalPopulation { center: CENTER }, MARKET, 2 * DAY, [99, 0, 0, 0, 0]).unwrap();
        let next = [99, 0, 0, 0, 0];
        let budget = restored.producer_budgets(3 * DAY)[CENTER];
        assert_eq!(budget, 198);
        restored.settle_producer_income(CENTER, MARKET, 3 * DAY, budget, next, &[invoice(3 * DAY, 99)]).unwrap();
        assert_eq!(cash(&restored, SOURCE_OWNER), 1);
        assert_eq!((cash(&restored, &worker), cash(&restored, &farm)), (150, 250));
        assert_eq!(cash(&restored, "firm:mill"), 199);
        assert_eq!(restored.monetary_vouchers().len(), vouchers);
        assert_eq!(restored.cash_conservation(), (1_000, 1_000));
    }

    #[test]
    fn resident_payout_retail_close_only_covers_unpaid_claims_from_actual_sales() {
        let mut ledger = ledger();
        ledger.redeem_producer_receipts(MARKET, CENTER, 500, DAY).unwrap();
        let minute = 2 * DAY;
        let claims = [300, 0, 0, 0, 0];
        let vouchers = ledger.monetary_vouchers().len();
        ledger.settle_producer_income(CENTER, MARKET, minute, 300, claims, &[]).unwrap();
        let close = |l: &mut Ledger| l.settle_retail_income(CENTER, MARKET, minute, [0, 100, 0, 20, 0]);
        assert_eq!(close(&mut ledger).unwrap(), [0; 5]);
        ledger.pay_household_orders(LocalPopulation { center: CENTER }, MARKET, minute, [60, 0, 0, 0, 0]).unwrap();
        assert_eq!(close(&mut ledger).unwrap(), [0, 50, 0, 10, 0]);
        assert_eq!(cash(&ledger, SOURCE_OWNER), 200);
        assert_eq!(cash(&ledger, &households::owner(CENTER, 0)), 240);
        let mut restored = Ledger::restore(&ledger.snapshot(), true).unwrap();
        assert!(close(&mut restored).is_err());
        assert_eq!(restored.producer_budgets(3 * DAY)[CENTER], 199);
        assert_eq!(restored.monetary_vouchers().len(), vouchers);
        assert_eq!(restored.cash_conservation(), (1_000, 1_000));
    }

    #[test]
    fn p73b_reorder_is_local_spend_once_and_atomic() {
        let mut book = ledger();
        book.redeem_producer_receipts(MARKET, CENTER, 500, DAY).unwrap();
        let now = 2 * DAY;
        book.settle_producer_income(CENTER, MARKET, now, 500, [500,0,0,0,0], &[]).unwrap();
        assert!(book.reorder_limit(CENTER, MARKET, now, 500, 0).is_none());
        book.pay_household_orders(LocalPopulation {center:CENTER}, MARKET, now, [400,0,0,0,0]).unwrap();
        assert!(book.reorder_limit(CENTER, MARKET, now, 500, 400).is_none());
        assert!(book.reorder_limit("peer", MARKET, now, 500, 0).is_none());
        let opening = book.snapshot();
        let mut cap = book.reorder_limit(CENTER, MARKET, now, 500, 250).unwrap();
        assert_eq!(cap.left(), 150);
        assert!(book.pay_reorder(&mut cap, "peer", MARKET, now, "id", 30, |_| panic!()).is_err());
        assert!(book.pay_reorder(&mut cap, CENTER, MARKET, now+1, "id", 30, |_| panic!()).is_err());
        assert!(book.pay_reorder(&mut cap, CENTER, MARKET, now, "id", 151, |_| panic!()).is_err());
        assert!(book.pay_reorder(&mut cap, CENTER, MARKET, now, "id", 150, |l|
            l.pay_market_bid(MARKET, "person:missing", "bad", 150, now)).is_err());
        assert_eq!(book.snapshot(), opening);
        assert_eq!(book.reorder_limit(CENTER, MARKET, now, 500, 250).unwrap().left(),150);
        assert_eq!(cap.left(),150);
        book.pay_reorder(&mut cap, CENTER, MARKET, now, "id", 150, |l|
            l.pay_market_bid(MARKET, "person:buyer", "real", 150, now)).unwrap();
        assert_eq!(cap.left(),0);
        assert!(book.reorder_limit(CENTER, MARKET, now, 500, 250).is_none());
        assert!(book.pay_reorder(&mut cap, CENTER, MARKET, now, "extra", 1, |_| panic!()).is_err());
        assert_eq!(cash(&book, SOURCE_OWNER),250);
        assert_eq!(book.cash_conservation(),(1000,1000));
        assert_eq!(Ledger::restore(&book.snapshot(),true).unwrap().snapshot(),book.snapshot());
    }

    #[test]
    fn p73b_only_earned_wholesale_cash_can_leave_the_clearing_account() {
        let mut book = ledger();
        book.redeem_producer_receipts(MARKET, CENTER, 500, DAY).unwrap();
        book.settle_producer_income(CENTER, MARKET, 2 * DAY, 500, [500,0,0,0,0], &[]).unwrap();
        book.pay_household_orders(LocalPopulation {center:CENTER},MARKET,2*DAY,[400,0,0,0,0]).unwrap();
        let market_cash = book.market_cash(MARKET);
        assert_eq!(book.wholesale_cash(CENTER, MARKET, 2*DAY, 100, 370).unwrap(), 30);
        assert_eq!(book.market_cash(MARKET), market_cash + 30);
        assert_eq!(cash(&book, SOURCE_OWNER),370);
        assert!(book.wholesale_cash(CENTER, MARKET, 2*DAY, 100, 0).is_err());
        assert_eq!(book.cash_conservation(),(1000,1000));
    }

    #[test]
    fn failed_payout_keeps_accounts_and_unpaid_claims_intact() {
        let mut ledger = ledger();
        ledger.redeem_producer_receipts(MARKET, CENTER, 300, DAY).unwrap();
        let due = ledger.producer_budgets(2 * DAY)[CENTER];
        ledger.reserve("late-hold", SOURCE, 300).unwrap();
        let saved = ledger.snapshot();
        let income = [100; 5];
        assert!(ledger.settle_producer_income(CENTER, MARKET, 2 * DAY, due, income, &[]).is_err());
        assert_eq!(ledger.snapshot(), saved);
        assert_eq!(ledger.cash_conservation(), (1_000, 1_000));
    }
}
