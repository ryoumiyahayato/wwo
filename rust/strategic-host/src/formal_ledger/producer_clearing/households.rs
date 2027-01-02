//! One resident account per catchment and social class. Only posted funds
//! can pay for orders, including the first day's purchases.
use super::{Account, Ledger, PaymentLeg, CURRENCY, MAX_AMOUNT};
use crate::{formal_bootstrap::market_party::LocalPopulation, formal_save::invalid};
use std::{collections::BTreeMap, io};

const CLASSES: [usize; 5] = [0, 1, 2, 3, 4];
const WORKERS: usize = 0;
const PROPRIETORS: usize = 3;

pub(super) fn owner(center: &str, class: usize) -> String {
    format!("cohort:producers:{center}:{class}")
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Wallet {
    pub cash: i64,
    pub available: i64,
    pub income: i64,
    pub producer_income: i64,
}

impl Ledger {
    pub(crate) fn opening_cash_available(&self, account: &str) -> io::Result<i64> {
        self.accounts.get(account).filter(|a| a.denomination == crate::formal_ledger::CURRENCY)
            .map(|a| a.balance - a.reserved).ok_or_else(|| invalid("missing opening cash account"))
    }
    pub(crate) fn opening_proprietor_owner(&self, center: &str) -> io::Result<String> {
        self.opening_proprietor_account(center)?;
        Ok(owner(center, PROPRIETORS))
    }

    pub(crate) fn opening_proprietor_account(&self, center: &str) -> io::Result<String> {
        self.opening_class_account(center, PROPRIETORS)
    }

    pub(crate) fn opening_class_account(&self, center: &str, class: usize) -> io::Result<String> {
        if class >= CLASSES.len() { return Err(invalid("invalid opening household class")); }
        let owner = owner(center, class);
        let account = format!("account:{owner}");
        self.validate_cohort(&owner, &account)?;
        self.accounts.contains_key(&account).then_some(account)
            .ok_or_else(|| invalid("missing local proprietor account"))
    }

    /// Issue once at minute zero and distribute the whole voucher atomically.
    /// Opening cash earns no producer claim and is never counted as income.
    pub(crate) fn open_household_accounts(&mut self, center: &str, cash: [i64; 5]) -> io::Result<()> {
        let owners = CLASSES.map(|c| owner(center, c));
        let accounts = owners.each_ref().map(|owner| format!("account:{owner}"));
        if center.is_empty() || self.last_minute != 0 || CLASSES.iter().any(|&c| {
            !(0..=MAX_AMOUNT).contains(&cash[c]) || self.accounts.contains_key(&accounts[c])
                || self.default_account(&owners[c]).is_some()
        }) {
            return Err(invalid("invalid or repeated household endowment"));
        }
        let batch = format!("opening:households:{center}");
        let total = cash.iter().sum::<i64>();
        if total > 0 {
            self.issue_currency(&format!("issuance:{batch}"), super::SOURCE, total, 0)?;
        }
        let ids = owners.each_ref().map(|owner| format!("opening:{owner}"));
        let mut legs = Vec::new();
        for c in CLASSES {
            self.insert_account(accounts[c].clone(), Account::new(&owners[c], "r1_cohort", 0));
            if cash[c] > 0 {
                legs.push(PaymentLeg { id: &ids[c], from: super::SOURCE, to: &accounts[c],
                    amount: cash[c], kind: "opening_cash", reference: &owners[c] });
            }
        }
        if total > 0 {
            if let Err(error) = self.batch_payment(&batch, &legs, 0, &BTreeMap::new()) {
                self.rollback_issue(super::SOURCE, 0);
                for account in &accounts { self.remove_account(account); }
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) fn validate_cohort(&self, owner: &str, id: &str) -> io::Result<()> {
        if let Some(row) = self.accounts.get(id) {
            if row.owner != owner || row.role != "r1_cohort" || row.denomination != CURRENCY {
                return Err(invalid("wrong producer household account"));
            }
        } else if self.default_account(owner).is_some() {
            return Err(invalid("producer household already has a different account"));
        }
        Ok(())
    }

    /// The price engine gets a read-only quote. Holds and the income/savings
    /// split are taken from the same account as the eventual debit.
    pub(crate) fn household_wallets(&self, center: &str, minute: i64) -> io::Result<[Wallet; 5]> {
        let mut books = [Wallet::default(); 5];
        for c in CLASSES {
            let owner = owner(center, c);
            let account = format!("account:{owner}");
            self.validate_cohort(&owner, &account)?;
            if let Some(row) = self.accounts.get(&account) {
                let book = &mut books[c];
                book.cash = row.balance;
                book.available = row.balance - row.reserved;
                for r in self.personal_receipts(&owner).take_while(|r| r.minute == minute).filter(|r| r.incoming) {
                    if r.kind == "producer_receipts" { book.producer_income += r.amount; }
                    if matches!(r.kind, "wage" | "dividend") { book.income += r.amount; }
                }
                book.income += book.producer_income;
            }
        }
        Ok(books)
    }

    /// A position in the live transaction journal, for one uninterrupted phase.
    /// Its lifetime ends before close_receipts may compact that journal.
    pub(crate) fn household_income_cursor(&self) -> super::HouseholdIncomeCursor { super::HouseholdIncomeCursor(self.transactions.len()) }

    /// Do not treat outstanding payroll, a migration, merchandise redemption,
    /// tax, named-worker leg, or anything at another center as this purse's income.
    pub(crate) fn later_household_earnings(
        &self, cursor: super::HouseholdIncomeCursor, minute: i64,
    ) -> io::Result<BTreeMap<&str, [i64; 5]>> {
        let rows = self.transactions.get(cursor.0..).ok_or_else(|| invalid("stale late-payroll cursor"))?;
        let mut earnings = BTreeMap::<&str, [i64; 5]>::new();
        for row in rows {
            if !matches!(row.kind.as_ref(), "wage" | "dividend") { continue; }
            let Some(owner) = row.to.strip_prefix("account:cohort:producers:") else { continue; };
            let Some((center, digit)) = owner.rsplit_once(':') else { return Err(invalid("invalid household payee")); };
            let c = match digit { "0" => 0, "1" => 1, "2" => 2, "3" => 3, "4" => 4,
                _ => return Err(invalid("invalid household payee class")) };
            if center.is_empty() || row.minute != minute || row.amount <= 0 {
                return Err(invalid("invalid late household settlement"));
            }
            let account = self.accounts.get(row.to.as_ref()).ok_or_else(|| invalid("missing household payee"))?;
            if account.owner.as_str() != &row.to["account:".len()..] || account.role != "r1_cohort" || account.denomination != CURRENCY {
                return Err(invalid("invalid late household account"));
            }
            let sums = earnings.entry(center).or_default();
            sums[c] = sums[c].checked_add(row.amount).ok_or_else(|| invalid("household earnings overflow"))?;
        }
        Ok(earnings)
    }

    /// A frozen quote does not produce income. Require a bijection between
    /// the exact recorded opening basket costs and the real cohort holds.
    pub(crate) fn validate_opening_retail_bids(&self, expected: &BTreeMap<String, i64>) -> io::Result<()> {
        const PREFIX: &str = "opening-retail-bid:";
        let mut matched = 0;
        for (id, hold) in self.regional.iter().flat_map(|r| r.reservations.range(PREFIX.to_owned()..))
            .take_while(|(id, _)| id.starts_with(PREFIX)) {
            if id.strip_prefix(PREFIX) != Some(hold.account_id.as_str())
                || !hold.account_id.starts_with("account:cohort:producers:")
                || expected.get(&hold.account_id) != Some(&hold.amount) {
                return Err(invalid("opening retail reservation differs from its quote and wallet"));
            }
            matched += 1;
        }
        if matched != expected.len() { return Err(invalid("missing opening retail reservation")); }
        Ok(())
    }

    /// At the first retail close the ordinary checkout owns the same purses.
    /// Release their carry-in bids before pricing and paying actual deliveries.
    pub(crate) fn release_opening_retail_bids(&mut self) -> io::Result<()> {
        const PREFIX: &str = "opening-retail-bid:";
        let mut releases = Vec::new();
        for (id, hold) in self.regional.iter().flat_map(|r| r.reservations.range(PREFIX.to_owned()..))
            .take_while(|(id, _)| id.starts_with(PREFIX)) {
            if id.strip_prefix(PREFIX) != Some(hold.account_id.as_str()) || !hold.account_id.starts_with("account:cohort:producers:") {
                return Err(invalid("invalid carried retail bid owner"));
            }
            releases.push((id.clone(), hold.amount));
        }
        for (id, amount) in releases { self.release(&id, amount)?; }
        Ok(())
    }

    /// The collector remits the full invoice immediately. LocalMarket already
    /// recognizes these sales, so they must never also enter receipts_due.
    pub(crate) fn pay_household_orders(
        &mut self, LocalPopulation { center }: LocalPopulation<'_>, market: &str, minute: i64, spent: [i64; 5],
    ) -> io::Result<()> {
        let batch = format!("household-retail:{center}:{minute}");
        let redemption = format!("producer-receipts:retail:{center}:{minute}");
        if self.has_payment_batch(&batch) || self.payment(&redemption).is_some()
            || self.money.ids.contains(&redemption) || spent.iter().any(|n| !(0..=MAX_AMOUNT).contains(n))
        {
            return Err(invalid("invalid or repeated household settlement"));
        }
        let total = spent.iter().sum::<i64>();
        if total == 0 { return Ok(()); }
        if self.accounts[super::SOURCE].balance > MAX_AMOUNT - total {
            return Err(invalid("household remittance exceeds clearing capacity"));
        }
        let accounts = CLASSES.map(|c| format!("account:{}", owner(center, c)));
        let seller = Ledger::market_account_id(market);
        let ids = CLASSES.map(|c| format!("{batch}:{c}"));
        let mut legs = Vec::new();
        for c in CLASSES {
            if spent[c] == 0 { continue; }
            self.validate_cohort(&owner(center, c), &accounts[c])?;
            legs.push(PaymentLeg { id: &ids[c], from: &accounts[c], to: &seller,
                amount: spent[c], kind: "purchase", reference: center });
        }
        let new_market = !self.accounts.contains_key(&seller);
        self.ensure_market_seller(market)?;
        if let Err(error) = self.batch_payment(&batch, &legs, minute, &BTreeMap::new()) {
            if new_market { self.remove_account(&seller); }
            return Err(error);
        }
        // The preceding batch supplied the funds. The redemption ID was
        // checked before debiting anyone, including after a native replay.
        self.transfer(&redemption, &seller, super::SOURCE, total, minute, "producer_receipts", center)
    }

    /// Reclassification moves only free savings. Reuse the cohort transfer
    /// category so receipts cannot become wages or fresh producer earnings.
    pub(crate) fn move_class_savings(&mut self, center: &str, minute: i64,
        from: usize, to: usize, moved: u64, population: u64, held: f64) -> io::Result<i64> {
        if from >= 4 || to >= 4 || from == to || moved == 0 || moved > population
            || !held.is_finite() || held < 0. {
            return Err(invalid("invalid class movement"));
        }
        let free = self.household_wallets(center, minute)?[from].available
            .saturating_sub(held.ceil() as i64).max(0);
        let cash = (i128::from(free) * i128::from(moved) / i128::from(population)) as i64;
        if cash > 0 {
            self.transfer(&format!("class-shift:{center}:{minute}:{from}:{to}"),
                &format!("account:{}",owner(center,from)), &format!("account:{}",owner(center,to)),
                cash, minute, "cohort_migration", center)?;
        }
        Ok(cash)
    }

    /// Move the existing spendable share with its households. This is neither
    /// income at the destination nor another retail purchase at the origin.
    pub(crate) fn move_household_savings(&mut self, origin: &str, destination: &str,
        reservation: u64, minute: i64, amounts: [i64; 5]) -> io::Result<()> {
        if amounts == [0; 5] { return Ok(()); }
        // Distinct settlement generation: an old market-pair aggregate has no
        // per-booking allocation witness. Never assign its receipt to a new debt.
        let batch = format!("cohort-migration-v3:{reservation}");
        let ids = CLASSES.map(|c| format!("{batch}:{c}"));
        let from = CLASSES.map(|c| format!("account:{}", owner(origin, c)));
        let to = CLASSES.map(|c| format!("account:{}", owner(destination, c)));
        let mut legs = Vec::new();
        for c in CLASSES {
            if amounts[c] == 0 { continue; }
            self.validate_cohort(&owner(origin, c), &from[c])?;
            self.validate_cohort(&owner(destination, c), &to[c])?;
            legs.push(PaymentLeg { id: &ids[c], from: &from[c], to: &to[c],
                amount: amounts[c], kind: "cohort_migration", reference: origin });
        }
        let mut created = Vec::new();
        for c in CLASSES {
            if amounts[c] > 0 && !self.accounts.contains_key(&to[c]) {
                self.insert_account(to[c].clone(), Account::new(&owner(destination, c), "r1_cohort", 0));
                created.push(&to[c]);
            }
        }
        if let Err(error) = self.batch_payment(&batch, &legs, minute, &BTreeMap::new()) {
            for account in created { self.remove_account(account); }
            return Err(error);
        }
        Ok(())
    }

    /// School payroll and both deliveries post atomically to their real recipients.
    pub(crate) fn pay_school_invoice(
        &mut self, payer: &str, market: &str, center: &str, pool: &str,
        minute: i64, instructors: u64, salary: i64, materials: &[i64],
    ) -> io::Result<()> {
        self.pay_teaching_section(payer,market,center,pool,minute,instructors,salary,materials,false)
    }

    pub(crate) fn pay_teaching_section(&mut self,payer:&str,market:&str,center:&str,pool:&str,
        minute:i64,instructors:u64,salary:i64,materials:&[i64],extra:bool)->io::Result<()> {
        if !(1..=1_000_000).contains(&instructors) || extra && instructors!=1
            || salary<=0 || salary % instructors as i64!=0 {
            return Err(invalid("invalid school term payroll"));
        }
        let dest = self.opening_class_account(center, 2)?;
        let seller=Self::market_account_id(market);
        let prefix=if extra {"engineering-school"} else {"school"};
        let batch = format!("{prefix}:{payer}:{pool}:{minute}");
        let ids=["pay","paper","coal"].map(|k| format!("{batch}:{k}"));
        let [paper,coal] = materials else {return Err(invalid("school consignment incomplete"));};
        let payroll = format!("school-term:{instructors}:{pool}");
        let legs=[
            PaymentLeg{id:&ids[0],from:payer,to:&dest,amount:salary,kind:"wage",reference:&payroll},
            PaymentLeg{id:&ids[1],from:payer,to:&seller,amount:*paper,kind:"goods",reference:pool},
            PaymentLeg{id:&ids[2],from:payer,to:&seller,amount:*coal,kind:"goods",reference:pool},
        ];
        self.with_market_seller(market,|l|l.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
    }

    pub(crate) fn pay_private_income(&mut self, account: &str, center: &str, site: &str,
        minute: i64, amount: i64, kind: &str) -> io::Result<()> {
        let class = match kind {
            "dividend" => PROPRIETORS,
            "wage" => WORKERS,
            _ => return Err(invalid("invalid household distribution")),
        };
        self.pay_cohort_income(account, center, site, minute, amount, kind, class)
    }

    /// A cooperative returns surplus to the workers' real household wallet.
    /// The receipt remains a distribution, not a shift or a second wage.
    pub(crate) fn pay_worker_surplus(&mut self, account: &str, center: &str, site: &str,
        minute: i64, amount: i64) -> io::Result<()> {
        self.pay_cohort_income(account, center, site, minute, amount, "dividend", WORKERS)
    }

    fn pay_cohort_income(&mut self, account: &str, center: &str, site: &str,
        minute: i64, amount: i64, kind: &str, class: usize) -> io::Result<()> {
        if !self.accounts.get(account).is_some_and(|a| a.firm_role() && a.denomination == CURRENCY) {
            return Err(invalid("missing private operating account"));
        }
        let id = format!("private-{kind}:{site}:{minute}");
        let owner = owner(center, class);
        let to = format!("account:{owner}");
        self.validate_cohort(&owner, &to)?;
        let created = !self.accounts.contains_key(&to);
        if created { self.insert_account(to.clone(), Account::new(&owner, "r1_cohort", 0)); }
        if let Err(error) = self.transfer(&id, account, &to, amount, minute, kind, site) {
            if created { self.remove_account(&to); }
            return Err(error);
        }
        Ok(())
    }
}
