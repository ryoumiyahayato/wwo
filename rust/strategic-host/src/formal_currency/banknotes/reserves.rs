use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clearing {
    day: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    trade: Option<TradePosition>,
    // Legacy native slots replay these rows once, under their original rules.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    weeks: Vec<TradeWeek>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    transfers: Vec<Delivery>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fiscal: Vec<Advance>,
    #[serde(default, skip_serializing_if = "FiscalPosition::is_empty")]
    fiscal_position: FiscalPosition,
}

/// Closing principal and physically dispatched metal, both zero-sum across
/// issuers. Only the unfinished week retains individual issuer-pair amounts.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct TradePosition {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    principal: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    metal: BTreeMap<String, Specie>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pending: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(skip_serializing_if = "is_zero")]
    shipped: i64,
}

fn is_zero(n: &i64) -> bool { *n == 0 }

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

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct FiscalPosition {
    // Each retired receipt already has both entries in the ledger's carried cash.
    rows: u64,
    #[serde(skip_serializing_if = "is_zero")]
    drawn: i64,
    metal: BTreeMap<String, Specie>,
}

impl FiscalPosition {
    fn is_empty(&self) -> bool { self.rows == 0 && self.drawn == 0 && self.metal.is_empty() }

    fn incorporate(&mut self, row: &Advance) -> io::Result<()> {
        if !row.metal.valid() || row.metal.total() == 0 { return Err(invalid("invalid fiscal metal receipt")); }
        self.rows = self.rows.checked_add(1).ok_or_else(|| invalid("fiscal receipt count overflow"))?;
        if !row.repaid { self.drawn = self.drawn.saturating_add(row.metal.total()); }
        let v = self.metal.entry(row.issuer.clone()).or_default();
        let sign = if row.repaid { 1 } else { -1 };
        v.gold = v.gold.checked_add(sign * row.metal.gold).ok_or_else(|| invalid("fiscal gold movement overflow"))?;
        v.silver = v.silver.checked_add(sign * row.metal.silver).ok_or_else(|| invalid("fiscal silver movement overflow"))?;
        Ok(())
    }

    fn validate_cash(&self, ledger: &Ledger) -> io::Result<()> {
        let (rows, cash) = ledger.final_reserve_cash();
        let outstanding = self.metal.values().map(|v| i128::from(v.gold) + i128::from(v.silver))
            .filter(|&n| n < 0).map(|n| -n).sum::<i128>();
        if self.rows != rows || (self.drawn != i64::MAX && i128::from(self.drawn) < outstanding)
            || self.metal.iter().any(|(id, metal)| {
            *metal == Specie::default() || [metal.gold, metal.silver].into_iter()
                .any(|n| !(-(4 * MAX_AMOUNT)..=4 * MAX_AMOUNT).contains(&n))
                || i128::from(metal.gold) + i128::from(metal.silver) != cash.map_or(0, |c| c.get(id).copied().unwrap_or(0))
        }) || cash.is_some_and(|c| c.keys().any(|id| !self.metal.contains_key(id))) {
            return Err(invalid("fiscal metal checkpoint disagrees with finalized cash postings"));
        }
        Ok(())
    }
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
    fn add_invoice(
        invoices: &mut BTreeMap<String, BTreeMap<String, i64>>,
        from: String, to: String, amount: i64,
    ) -> io::Result<()> {
        let balance = invoices.entry(from).or_default().entry(to).or_default();
        *balance = balance.checked_add(amount).filter(|v| (1..=MAX_AMOUNT).contains(v))
            .ok_or_else(|| invalid("issuer-pair invoice overflow"))?;
        Ok(())
    }

    fn apply_invoices(&self, net: &mut BTreeMap<String, i64>,
        paid: &BTreeMap<String, BTreeMap<String, i64>>,
    ) -> io::Result<()> {
        for (payer, receivers) in paid {
            for (receiver, &amount) in receivers {
                if !self.issuers.contains_key(payer) || !self.issuers.contains_key(receiver)
                    || payer == receiver || !(1..=MAX_AMOUNT).contains(&amount)
                { return Err(invalid("invalid merchandise principal")); }
                let debit = net.entry(payer.clone()).or_default();
                *debit = debit.checked_sub(amount).filter(|n| *n >= -MAX_AMOUNT)
                    .ok_or_else(|| invalid("trade debit overflow"))?;
                let credit = net.entry(receiver.clone()).or_default();
                *credit = credit.checked_add(amount).filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("trade credit overflow"))?;
            }
        }
        Ok(())
    }

    fn settle_delivery(position: &mut TradePosition, payer: &str, receiver: &str, metal: Specie) -> io::Result<()> {
        if !metal.valid() { return Err(invalid("invalid reserve delivery metal")); }
        let amount = metal.total();
        if amount == 0
            || position.principal.get(payer).copied().unwrap_or(0) > -amount
            || position.principal.get(receiver).copied().unwrap_or(0) < amount
        { return Err(invalid("unmatched reserve delivery")); }
        *position.principal.get_mut(payer).unwrap() += amount;
        *position.principal.get_mut(receiver).unwrap() -= amount;
        for (issuer, sign) in [(payer, -1), (receiver, 1)] {
            let v = position.metal.entry(issuer.to_owned()).or_default();
            v.gold = v.gold.checked_add(sign * metal.gold).ok_or_else(|| invalid("gold movement overflow"))?;
            v.silver = v.silver.checked_add(sign * metal.silver).ok_or_else(|| invalid("silver movement overflow"))?;
        }
        position.shipped = position.shipped.saturating_add(amount);
        Ok(())
    }

    fn legacy_trade_position(&self) -> io::Result<TradePosition> {
        let mut position = TradePosition::default();
        let mut transfers = self.clearing.transfers.iter().peekable();
        let mut previous = 0;
        for week in &self.clearing.weeks {
            if week.ending % 7 != 0 || week.ending <= previous || week.ending > self.clearing.day + 6 {
                return Err(invalid("invalid clearing week"));
            }
            previous = week.ending;
            if week.ending > self.clearing.day {
                // The old reader also checked an unfinished week's principal.
                self.apply_invoices(&mut position.principal.clone(), &week.paid)?;
                position.pending.clone_from(&week.paid);
            } else {
                self.apply_invoices(&mut position.principal, &week.paid)?;
            }
            while let Some(t) = transfers.next_if(|t| t.day == week.ending) {
                if t.day > self.clearing.day { return Err(invalid("premature reserve delivery")); }
                Self::settle_delivery(&mut position, &t.payer, &t.receiver, t.metal)?;
            }
        }
        if transfers.next().is_some() { return Err(invalid("orphan reserve delivery")); }
        position.sparsify();
        Ok(position)
    }

    pub(super) fn compact_trade_positions(&mut self) -> io::Result<()> {
        if self.clearing.trade.is_none() && (!self.clearing.weeks.is_empty() || !self.clearing.transfers.is_empty()) {
            let position = self.legacy_trade_position()?;
            self.clearing.trade = Some(position);
            self.clearing.weeks.clear();
            self.clearing.transfers.clear();
        }
        Ok(())
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn reserve_totals(&self, ledger: &crate::formal_ledger::Ledger) -> (i64, i64, i64, i64, i64, i64) {
        let issued = self.issuers.values().map(|b| b.subscribed.total()).sum();
        let redeemed = self.issuers.values().map(|b| b.paid_out.total()).sum();
        let shipped = self.clearing.trade.as_ref().map_or_else(
            || self.clearing.transfers.iter().map(|t| t.metal.total()).fold(0_i64, i64::saturating_add),
            |t| t.shipped,
        );
        let drawn = self.clearing.fiscal_position.drawn.saturating_add(self.clearing.fiscal.iter()
            .filter(|v| !v.repaid).map(|v| v.metal.total()).fold(0_i64, i64::saturating_add));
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
        (issued, redeemed, shipped.saturating_add(self.specie_shipping.shipped()), drawn, banks, people)
    }

    pub(super) fn needs_close(&self, day: i64) -> bool {
        self.clearing.day < day
    }

    pub(in crate::formal_bootstrap::finance) fn finalize_fiscal_receipts(&mut self, ledger: &Ledger) -> io::Result<()> {
        let mut position = self.clearing.fiscal_position.clone();
        for row in self.clearing.fiscal.iter().filter(|r| ledger.payment(&r.receipt).is_none()) {
            position.incorporate(row)?;
        }
        if position.rows == self.clearing.fiscal_position.rows { return Ok(()); }
        position.metal.retain(|_, v| *v != Specie::default());
        position.validate_cash(ledger)?;
        self.clearing.fiscal.retain(|r| ledger.payment(&r.receipt).is_some());
        self.clearing.fiscal_position = position;
        Ok(())
    }

    fn fiscal_movements(&self) -> io::Result<BTreeMap<String, Specie>> {
        let mut position = self.clearing.fiscal_position.clone();
        for row in &self.clearing.fiscal {
            position.incorporate(row)?;
            if self.clearing.fiscal_position.is_empty() {
                let m = position.metal[&row.issuer];
                if m.gold > 0 || m.silver > 0 { return Err(invalid("excess reserve repayment")); }
            }
        }
        if position.metal.values().any(|v| v.gold > 0 || v.silver > 0) {
            return Err(invalid("excess reserve repayment"));
        }
        Ok(position.metal)
    }

    fn validate_trade_position(&self, position: &TradePosition) -> io::Result<()> {
        let sum = position.principal.values().map(|&n| i128::from(n)).sum::<i128>();
        let (gold, silver) = position.metal.values().fold((0_i128, 0_i128), |(g, s), row|
            (g + i128::from(row.gold), s + i128::from(row.silver)));
        let received = position.metal.values().map(|row| i128::from(row.gold) + i128::from(row.silver))
            .filter(|&n| n > 0).sum::<i128>();
        if sum != 0 || gold != 0 || silver != 0 || i128::from(position.shipped) < received
            || position.principal.iter().any(|(id, &n)| !self.issuers.contains_key(id)
                || n == 0 || !(-MAX_AMOUNT..=MAX_AMOUNT).contains(&n))
            || position.metal.iter().any(|(id, row)| !self.issuers.contains_key(id) || *row == Specie::default()
                || [row.gold, row.silver].into_iter().any(|n| !(-(4 * MAX_AMOUNT)..=4 * MAX_AMOUNT).contains(&n)))
            || self.clearing.day % 7 == 0 && !position.pending.is_empty()
            || position.pending.values().any(BTreeMap::is_empty)
        { return Err(invalid("invalid bullion clearing position")); }
        self.apply_invoices(&mut position.principal.clone(), &position.pending)
    }

    fn settle_net(&mut self, position: &mut TradePosition, margins: &BTreeMap<String, u16>) -> io::Result<()> {
        // Surplus markets roll export proceeds into trade credit. Both
        // legs remain in net_trade until offset by imports or paid later.
        // No cash is minted, no interest is booked on sight claims.
        use super::super::private_credit::apportion;
        let mut claims = BTreeMap::new();
        let mut payments = BTreeMap::new();
        let mut rates = 0_i128;
        let mut principal = 0_i128;
        for (id, &n) in &position.principal {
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
        for (id, &n) in &position.principal {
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
        let sum = |rows: &BTreeMap<String, i64>| rows.values().map(|&n| i128::from(n)).sum::<i128>();
        // apportion uses i128 intermediates; reject an out-of-range total before any reserve moves.
        let budget = i64::try_from(sum(&payments).min(sum(&claims)))
            .map_err(|_| invalid("weekly bullion budget overflow"))?;
        let payments = apportion(&payments, budget);
        let mut creditors = apportion(&claims, budget)
            .into_iter()
            .filter(|(_, n)| *n > 0)
            .collect::<Vec<_>>();
        let mut reserves = BTreeMap::<&str, Specie>::new();
        for (id, &amount_due) in &payments {
            let mut left = amount_due;
            while left > 0 {
                // The old aggregate may include mixed-standard residuals or
                // opening-day legacy claims. It cannot clear two gold issuers
                // instantaneously; only an actual paired invoice can book bullion.
                let Some(index) = creditors.iter().rposition(|(to,_)| !super::specie_points::gold_issuer(id)
                    || !super::specie_points::gold_issuer(to)) else {
                    break;
                };
                let (to,claim)=&mut creditors[index];
                let amount = left.min(*claim);
                let from = self.issuers.get_key_value(id).unwrap().0.as_str();
                let to = self.issuers.get_key_value(&*to).unwrap().0.as_str();
                let debit = reserves.entry(from).or_insert(self.issuers[from].reserves);
                let metal = debit.part(amount);
                debit.add(metal, -1);
                let credit = reserves.entry(to).or_insert(self.issuers[to].reserves);
                credit.add(metal, 1);
                if !credit.valid() { return Err(invalid("reserve receipt exceeds issuer limit")); }
                Self::settle_delivery(position, from, to, metal)?;
                *claim -= amount;
                left -= amount;
                if *claim == 0 {
                    creditors.remove(index);
                }
            }
        }
        let updates: Vec<_> = reserves.into_iter().map(|(id, stock)| (id.to_owned(), stock)).collect();
        for (id, stock) in updates { self.issuers.get_mut(&id).unwrap().reserves = stock; }
        Ok(())
    }
}

impl TradePosition {
    fn sparsify(&mut self) {
        self.principal.retain(|_, n| *n != 0);
        self.metal.retain(|_, v| *v != Specie::default());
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
            if let Some(unit) = self.administrative_market_book().and_then(|b| b.nodes.get(owner)).map(|n| n.unit.as_str()) {
                if let Some(id) = issuers.get(unit) { return Some(*id); }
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
            Book::add_invoice(&mut paid, from.clone(), to.clone(), n)?;
        }
        // Evaluate today’s banking/sovereign stress before the weekly metal
        // settlement so newly defaulted debt already affects the real flow.
        let margins = if day % 7 == 0 {
            self.finance.currency.as_ref().unwrap().issuers.iter()
                .map(|(id, bank)| (id.clone(), self.monetary_premium_bp(id, bank))).collect()
        } else { BTreeMap::new() };
        let book = self.finance.currency.as_mut().unwrap();
        book.compact_trade_positions()?;
        let mut position = book.clearing.trade.clone().unwrap_or_default();
        for (from, rows) in paid {
            for (to, n) in rows {
                if super::specie_points::gold_issuer(&from) && super::specie_points::gold_issuer(&to) {
                    book.specie_shipping.invoice(&from, &to, n)?;
                } else {
                    Book::add_invoice(&mut position.pending, from.clone(), to, n)?;
                }
            }
        }
        let mut net = position.principal.clone();
        book.apply_invoices(&mut net, &position.pending)?;
        if day % 7 == 0 {
            position.principal = net;
            position.pending.clear();
            book.settle_net(&mut position, &margins)?;
        }
        position.sparsify();
        book.clearing.trade = Some(position);
        book.clearing.day = day;
        for (id, balance) in book.fiscal_movements()? {
            let owed = Specie { gold: -balance.gold, silver: -balance.silver };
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
        self.review_specie_shipments(day, &units)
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
        book.clearing.fiscal_position.validate_cash(&self.ledger)?;
        let counter = Ledger::market_account_id(DEALER);
        let mut previous = 0;
        for v in &book.clearing.fiscal {
            let sequence = v.receipt.strip_prefix("reserve:").and_then(|n| n.parse::<u64>().ok())
                .filter(|n| *n > previous && *n <= book.cash_sequence)
                .ok_or_else(|| invalid("invalid fiscal reserve receipt sequence"))?;
            previous = sequence;
            let treasury = format!("account:treasury:{}", v.issuer);
            let (from, to) = if v.repaid { (&treasury, &counter) } else { (&counter, &treasury) };
            if !v.metal.valid() || !self.ledger.has_payment(
                &v.receipt, from, to, v.metal.total(), "asset_trade", &v.purpose,
            ) { return Err(invalid("unfunded reserve advance")); }
        }
        let count = book.clearing.fiscal_position.rows.saturating_add(book.clearing.fiscal.len() as u64);
        if count > book.cash_sequence { return Err(invalid("fiscal receipts exceed issued currency sequence")); }
        for (issuer, movement) in book.fiscal_movements()? {
            *net.get_mut(&issuer).ok_or_else(|| invalid("unknown fiscal issuer"))? = movement;
        }
        if !(0..=self.clock.current_day()).contains(&book.clearing.day) {
            return Err(invalid("invalid clearing date"));
        }
        let migrated;
        let position = match &book.clearing.trade {
            Some(position) if book.clearing.weeks.is_empty() && book.clearing.transfers.is_empty() => position,
            Some(_) => return Err(invalid("duplicate bullion clearing positions")),
            None => { migrated = book.legacy_trade_position()?; &migrated }
        };
        book.validate_trade_position(position)?;
        for (issuer, &metal) in &position.metal {
            let net = net.get_mut(issuer).expect("validated reserve movement issuer");
            net.gold = net.gold.checked_add(metal.gold).ok_or_else(|| invalid("gold movement overflow"))?;
            net.silver = net.silver.checked_add(metal.silver).ok_or_else(|| invalid("silver movement overflow"))?;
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
    let week = |payer: &str, receiver: &str| {
        BTreeMap::from([(payer.to_owned(), BTreeMap::from([(receiver.to_owned(), 500)]))])
    };
    let mut position = TradePosition::default();
    book.apply_invoices(&mut position.principal, &week("importer", "exporter"))?;
    book.settle_net(&mut position, &BTreeMap::new())?;
    assert!(position.metal.is_empty());
    assert_eq!(position.principal["exporter"], 500);
    book.apply_invoices(&mut position.principal, &week("exporter", "importer"))?;
    book.settle_net(&mut position, &BTreeMap::new())?;
    assert!(position.principal.values().all(|&v| v == 0));
    assert!(position.metal.is_empty());
    Ok(())
}
