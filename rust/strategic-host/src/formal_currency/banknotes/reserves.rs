use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clearing {
    day: i64,
    weeks: Vec<TradeWeek>,
    transfers: Vec<Delivery>,
    fiscal: Vec<Advance>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TradeWeek {
    ending: i64,
    // Merchandise invoices grouped by the actual payer and payee's issuers.
    paid: BTreeMap<String, BTreeMap<String, i64>>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    day: i64,
    payer: String,
    receiver: String,
    metal: Specie,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Advance {
    issuer: String,
    purpose: String,
    receipt: String,
    repaid: bool,
    metal: Specie,
}

impl Specie {
    fn total(self) -> i64 {
        self.gold + self.silver
    }
    fn add(&mut self, s: Self, sign: i64) {
        self.gold += sign * s.gold;
        self.silver += sign * s.silver;
    }
    fn part(self, amount: i64) -> Self {
        let gold = fraction(amount, self.gold, self.total());
        Self {
            gold,
            silver: amount - gold,
        }
    }
}

impl Book {
    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn reserve_totals(&self, ledger: &crate::formal_ledger::Ledger) -> (i64, i64, i64, i64, i64, i64) {
        let issued = self.issuers.values().map(|b| b.subscribed.total()).sum();
        let redeemed = self.issuers.values().map(|b| b.paid_out.total()).sum();
        let shipped = self
            .clearing
            .transfers
            .iter()
            .map(|t| t.metal.total())
            .sum();
        let drawn = self
            .clearing
            .fiscal
            .iter()
            .filter(|v| !v.repaid)
            .map(|v| v.metal.total())
            .sum();
        let banks = self
            .holders
            .iter()
            .filter(|(id, _)| ledger.private_bank_owners().any(|bank| bank == id.as_str()))
            .map(|(_, w)| w.notes.values().sum::<i64>())
            .sum();
        let people = self
            .holders
            .iter()
            .filter(|(id, _)| !ledger.private_bank_owners().any(|bank| bank == id.as_str()))
            .map(|(_, w)| w.notes.values().sum::<i64>())
            .sum();
        (issued, redeemed, shipped, drawn, banks, people)
    }

    pub(super) fn needs_close(&self, day: i64) -> bool {
        self.clearing.day < day
    }

    pub(in crate::formal_bootstrap::finance) fn keep_fiscal_receipts(
        &self,
        live: &mut crate::formal_ledger::Retention,
    ) {
        live.ids
            .extend(self.clearing.fiscal.iter().map(|v| v.receipt.clone()));
    }

    fn net_trade(&self) -> io::Result<BTreeMap<String, i64>> {
        let mut net = BTreeMap::<String, i64>::new();
        let mut transfers = self.clearing.transfers.iter().peekable();
        let mut previous = 0;
        for week in &self.clearing.weeks {
            if week.ending % 7 != 0
                || week.ending <= previous
                || week.ending > self.clearing.day + 6
            {
                return Err(invalid("invalid clearing week"));
            }
            previous = week.ending;
            for (payer, receipts) in &week.paid {
                for (receiver, &amount) in receipts {
                    if !self.issuers.contains_key(payer)
                        || !self.issuers.contains_key(receiver)
                        || payer == receiver
                        || !(1..=MAX_AMOUNT).contains(&amount)
                    {
                        return Err(invalid("invalid merchandise principal"));
                    }
                    let debit = net.entry(payer.clone()).or_default();
                    *debit = debit
                        .checked_sub(amount)
                        .filter(|n| *n >= -MAX_AMOUNT)
                        .ok_or_else(|| invalid("trade debit overflow"))?;
                    let credit = net.entry(receiver.clone()).or_default();
                    *credit = credit
                        .checked_add(amount)
                        .filter(|n| *n <= MAX_AMOUNT)
                        .ok_or_else(|| invalid("trade credit overflow"))?;
                }
            }
            while let Some(t) = transfers.next_if(|t| t.day == week.ending) {
                if !t.metal.valid()
                    || t.metal.total() == 0
                    || t.day > self.clearing.day
                    || net.get(&t.payer).copied().unwrap_or(0) > -t.metal.total()
                    || net.get(&t.receiver).copied().unwrap_or(0) < t.metal.total()
                {
                    return Err(invalid("unmatched reserve delivery"));
                }
                *net.get_mut(&t.payer).unwrap() += t.metal.total();
                *net.get_mut(&t.receiver).unwrap() -= t.metal.total();
            }
        }
        if transfers.next().is_some() {
            return Err(invalid("orphan reserve delivery"));
        }
        Ok(net)
    }

    fn settle_net(&mut self, margins: &BTreeMap<String, u16>) -> io::Result<()> {
        let net = self.net_trade()?;
        // Surplus markets roll export proceeds into trade credit. Both
        // legs remain in net_trade until offset by imports or paid later.
        // No cash is minted, no interest is booked on sight claims.
        use super::super::private_credit::apportion;
        let mut claims = BTreeMap::new();
        let mut payments = BTreeMap::new();
        let mut rates = 0_i128;
        let mut principal = 0_i128;
        for (id, &n) in &net {
            if n >= 0 { continue; }
            let bank = &self.issuers[id];
            // Keep the resumption buffer for convertibility. Tight money
            // slows shipments progressively below the neutral cover.
            let buffer = bank.liability - fraction(bank.liability, BP - RESUME_BP, BP);
            let free = (bank.reserves.gold - buffer).max(0);
            let rate = bank.discount_bp() + i64::from(margins.get(id).copied().unwrap_or_default());
            let cap = (bank.reserves.total() + 19) / 20;
            let send = (-n).min(free).min(fraction(cap, 500, rate.max(500)));
            if send > 0 {
                payments.insert(id.clone(), send);
                rates += i128::from(send) * i128::from(rate);
                principal += i128::from(send);
            }
        }
        if principal == 0 { return Ok(()); }
        let foreign = (rates / principal) as i64;
        for (id, &n) in &net {
            if n <= 0 { continue; }
            let bank = &self.issuers[id];
            let mut call = n;
            if bank.liability > 0 && bank.suspension.is_none() {
                // Call less metal when foreign bills yield more. Above
                // parity carry the whole balance as export credit.
                let room = (bank.liability - bank.reserves.gold).max(0);
                let domestic = bank.discount_bp() + i64::from(margins.get(id).copied().unwrap_or_default());
                let spread = (foreign - domestic).max(0);
                let weekly = (bank.reserves.total() + 19) / 20;
                call = call.min(room).min(fraction(weekly, 200, 200 + spread));
            }
            if call > 0 { claims.insert(id.clone(), call); }
        }
        let budget = payments.values().sum::<i64>().min(claims.values().sum());
        let payments = apportion(&payments, budget);
        let mut creditors = apportion(&claims, budget)
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .collect::<Vec<_>>();
        for (id, &amount_due) in &payments {
            let mut left = amount_due;
            while left > 0 {
                let Some((to, claim)) = creditors.last_mut() else {
                    break;
                };
                let amount = left.min(*claim);
                let metal = self.issuers[id].reserves.part(amount);
                self.issuers.get_mut(id).unwrap().reserves.add(metal, -1);
                self.issuers.get_mut(&*to).unwrap().reserves.add(metal, 1);
                self.clearing.transfers.push(Delivery {
                    day: self.clearing.day,
                    payer: id.clone(),
                    receiver: to.clone(),
                    metal,
                });
                *claim -= amount;
                left -= amount;
                if *claim == 0 {
                    creditors.pop();
                }
            }
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(super) fn clear_reserves(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if self.finance.currency.as_ref().unwrap().clearing.day >= day {
            return Ok(());
        }
        let units = self.currency_units();
        let issuers: BTreeMap<_, _> = units.iter().map(|(id, u)| (u.as_str(), id)).collect();
        let markets: BTreeMap<_, _> = units
            .iter()
            .map(|(id, u)| (self.macro_economy.markets()[u].id.as_str(), id))
            .collect();
        let issuer = |owner: &str| {
            if let Some(id) = markets.get(owner) {
                return Some(*id);
            }
            let unit = self
                .work_opening
                .organization(owner)
                .and_then(|o| self.organization(o))
                .map(|o| o.unit.as_str())
                .or_else(|| {
                    self.population
                        .unit_for_person(owner)
                        .and_then(|u| self.market_unit_for_population(u))
                })?;
            issuers.get(unit).copied()
        };
        let mut paid = BTreeMap::<String, BTreeMap<String, i64>>::new();
        // Half-open days include late midnight dispatches exactly once.
        for (_, payer, receiver, n) in self
            .ledger
            .bullion_invoices((day - 1) * MINUTES_PER_DAY, day * MINUTES_PER_DAY)
        {
            let (Some(from), Some(to)) = (issuer(payer), issuer(receiver)) else {
                continue;
            };
            if from == to {
                continue;
            }
            *paid
                .entry(from.clone())
                .or_default()
                .entry(to.clone())
                .or_default() += n;
        }
        // Evaluate today’s banking/sovereign stress before the weekly metal
        // settlement so newly defaulted debt already affects the real flow.
        let margins = if day % 7 == 0 {
            self.finance.currency.as_ref().unwrap().issuers.iter()
                .map(|(id, bank)| (id.clone(), self.monetary_premium_bp(id, bank))).collect()
        } else { BTreeMap::new() };
        let book = self.finance.currency.as_mut().unwrap();
        let ending = ((day + 6) / 7) * 7;
        if book
            .clearing
            .weeks
            .last()
            .is_none_or(|week| week.ending != ending)
        {
            book.clearing.weeks.push(TradeWeek {
                ending,
                paid: BTreeMap::new(),
            });
        }
        let week = book.clearing.weeks.last_mut().unwrap();
        for (from, rows) in paid {
            let payments = week.paid.entry(from).or_default();
            for (to, n) in rows {
                *payments.entry(to).or_default() += n;
            }
        }
        book.clearing.day = day;
        if day % 7 == 0 {
            book.settle_net(&margins)?;
        }
        let mut due = BTreeMap::<String, Specie>::new();
        for v in &book.clearing.fiscal {
            due.entry(v.issuer.clone())
                .or_default()
                .add(v.metal, if v.repaid { -1 } else { 1 });
        }
        for (id, owed) in due {
            let cash = self.ledger.default_account(&id).map_or(0, |a| a.available);
            let free = cash.saturating_sub(self.upcoming_debt(&id, 1)).max(0);
            let available = self.finance.currency.as_ref().unwrap().dealer.specie;
            let gold = free.min(owed.gold).min(available.gold);
            let silver = (free - gold).min(owed.silver).min(available.silver);
            if gold + silver > 0 {
                self.exchange_reserve(
                    &id,
                    Specie { gold, silver },
                    day * MINUTES_PER_DAY,
                    "repayment",
                    true,
                )?;
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn finance_shortfall(
        &mut self,
        id: &str,
        bill: i64,
        minute: i64,
        purpose: &str,
        indivisible: bool,
    ) -> io::Result<()> {
        let free = self.ledger.default_account(id).map_or(0, |a| a.available);
        if bill <= free {
            return Ok(());
        }
        let Some(book) = self.finance.currency.as_ref() else {
            return Ok(());
        };
        let Some(bank) = book.issuers.get(id) else {
            return Ok(());
        };
        let gap = bill - free;
        let amount = gap.min(bank.reserves.total()).min(book.cash);
        if amount == 0 || (indivisible && amount < gap) || !self.diplomatic_actor(id) {
            return Ok(());
        }
        let metal = bank.reserves.part(amount);
        self.exchange_reserve(id, metal, minute, purpose, false)?;
        let bank = &self.finance.currency.as_ref().unwrap().issuers[id];
        let stop = bank
            .suspension
            .or_else(|| self.currency_emergency(id, bank));
        self.finance
            .currency
            .as_mut()
            .unwrap()
            .issuers
            .get_mut(id)
            .unwrap()
            .suspension = stop;
        Ok(())
    }

    fn exchange_reserve(
        &mut self,
        id: &str,
        metal: Specie,
        minute: i64,
        purpose: &str,
        repaid: bool,
    ) -> io::Result<()> {
        let treasury = self.ledger.treasury_account(id)?;
        let counter = Ledger::market_account_id(DEALER);
        let book = self.finance.currency.as_mut().unwrap();
        let sequence = book
            .cash_sequence
            .checked_add(1)
            .ok_or_else(|| invalid("currency sequence overflow"))?;
        let receipt = format!("reserve:{sequence}");
        let (from, to, sign) = if repaid {
            (&treasury, &counter, 1)
        } else {
            (&counter, &treasury, -1)
        };
        if self.ledger.payment(&receipt).is_some() {
            return Err(invalid("duplicate fiscal receipt"));
        }
        self.ledger.transfer(
            &receipt,
            from,
            to,
            metal.total(),
            minute,
            "asset_trade",
            purpose,
        )?;
        book.cash_sequence = sequence;
        book.cash += sign * metal.total();
        book.issuers.get_mut(id).unwrap().reserves.add(metal, sign);
        book.dealer.specie.add(metal, -sign);
        book.clearing.fiscal.push(Advance {
            issuer: id.into(),
            purpose: purpose.into(),
            receipt,
            repaid,
            metal,
        });
        Ok(())
    }

    pub(super) fn reserve_movements(&self, book: &Book) -> io::Result<BTreeMap<String, Specie>> {
        let mut net: BTreeMap<_, _> = book
            .issuers
            .keys()
            .map(|k| (k.clone(), Specie::default()))
            .collect();
        let mut receipts = std::collections::BTreeSet::new();
        let counter = Ledger::market_account_id(DEALER);
        for v in &book.clearing.fiscal {
            let treasury = format!("account:treasury:{}", v.issuer);
            let (from, to, sign) = if v.repaid {
                (&treasury, &counter, 1)
            } else {
                (&counter, &treasury, -1)
            };
            if !v.metal.valid()
                || !receipts.insert(&v.receipt)
                || !v.receipt.starts_with("reserve:")
                || !self.ledger.has_payment(
                    &v.receipt,
                    from,
                    to,
                    v.metal.total(),
                    "asset_trade",
                    &v.purpose,
                )
            {
                return Err(invalid("unfunded reserve advance"));
            }
            let movement = net
                .get_mut(&v.issuer)
                .ok_or_else(|| invalid("unknown fiscal issuer"))?;
            movement.add(v.metal, sign);
            if movement.gold > 0 || movement.silver > 0 {
                return Err(invalid("excess reserve repayment"));
            }
        }
        if !(0..=self.clock.current_day()).contains(&book.clearing.day) {
            return Err(invalid("invalid clearing date"));
        }
        book.net_trade()?;
        for t in &book.clearing.transfers {
            net.get_mut(&t.payer).unwrap().add(t.metal, -1);
            net.get_mut(&t.receiver).unwrap().add(t.metal, 1);
        }
        Ok(net)
    }
}

#[test]
fn p495_surplus_rolls_into_credit_and_reverse_invoices_cancel_principal() -> io::Result<()> {
    let mut book = Book::default();
    for name in ["importer", "exporter"] {
        let mut issuer = Issuer::open(30_000, 3_000, &mut book.dealer, name);
        if name == "exporter" {
            issuer.reserves.gold = issuer.liability;
        }
        book.issuers.insert(name.into(), issuer);
    }
    let week = |ending, payer: &str, receiver: &str| TradeWeek {
        ending,
        paid: BTreeMap::from([(payer.to_owned(), BTreeMap::from([(receiver.to_owned(), 500)]))]),
    };
    book.clearing.day = 7;
    book.clearing.weeks.push(week(7, "importer", "exporter"));
    book.settle_net(&BTreeMap::new())?;
    assert!(book.clearing.transfers.is_empty());
    assert_eq!(book.net_trade()?["exporter"], 500);
    book.clearing.day = 14;
    book.clearing.weeks.push(week(14, "exporter", "importer"));
    book.settle_net(&BTreeMap::new())?;
    assert!(book.net_trade()?.values().all(|&v| v == 0));
    assert!(book.clearing.transfers.is_empty());
    Ok(())
}
