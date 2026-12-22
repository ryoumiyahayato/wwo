use super::*;

impl super::super::Finance {
    /// The bullion dealer receives the metal and pays for the mine's lift kit.
    /// Price both materials before committing either one. Mining hours, not a
    /// speculative gold-to-ore yield, size the fuel and wear allowance.
    pub(in crate::formal_bootstrap) fn fund_bullion_lift(
        &mut self, economy: &mut crate::formal_macro::MacroEconomy, ledger: &mut Ledger,
        center: &str, reference: &str, minute: i64, depth: u8, mg_per_hour: f64, wanted: u64,
    ) -> io::Result<u64> {
        if wanted == 0 || depth == 0 { return Ok(wanted); }
        let book = self.currency.as_mut().ok_or_else(|| invalid("missing currency book"))?;
        if book.cash != ledger.market_cash(DEALER) { return Err(invalid("specie counter cash mismatch")); }
        if book.cash <= 0 || ledger.has_payment_batch(reference) { return Ok(0); }
        let Some(node) = economy.local.get(center) else { return Ok(0) };
        let unit = node.unit.clone();
        let market = economy.markets()[&unit].id.clone();
        let account = Ledger::market_account_id(&market);
        let counter = Ledger::market_account_id(DEALER);
        let cart = |n: u64| {
            let shifts = n as f64 / (8. * mg_per_hour);
            let scale = if depth == 1 { 1. } else { 3. };
            [("coal", (shifts * scale * 4.).ceil() as i64),
             ("machinery", (shifts * scale * 0.1).ceil() as i64)]
        };
        let (mut lo,mut hi) = (0,wanted);
        while lo < hi {
            let n = lo + (hi-lo).div_ceil(2);
            let total = cart(n).iter().try_fold(0_i64,|a,&(id,q)|
                a.checked_add(economy.construction_input_quote(&unit,center,id,q).ok()?));
            if total.is_some_and(|v| v <= book.cash && v <= MAX_AMOUNT-node.receipts_due) { lo=n; }
            else { hi=n-1; }
        }
        if lo == 0 { return Ok(0); }
        let items=cart(lo);
        let ids=items.map(|(id,_)| format!("{reference}:{id}"));
        economy.purchase_construction_inputs(&unit,center,&items,|amounts| {
            let legs:Vec<_>=(0..2).map(|i|crate::formal_ledger::PaymentLeg {
                id:&ids[i],from:&counter,to:&account,amount:amounts[i],kind:"goods",reference:items[i].0
            }).collect();
            ledger.with_market_seller(&market,|l| l.batch_payment(reference,&legs,minute,&BTreeMap::new()))
        })?;
        book.cash=ledger.market_cash(DEALER);
        Ok(lo)
    }

    /// Freight invoices are denominated in posted base money. Bearer notes
    /// stay in their owners' wallets until an explicit trade or redemption.
    /// Reconcile the shared dealer account before granting ledger access.
    pub(in crate::formal_bootstrap) fn trade_ledger<'a>(
        &self, ledger: &'a mut Ledger,
    ) -> io::Result<&'a mut Ledger> {
        let book = self.currency.as_ref().ok_or_else(|| invalid("missing currency book"))?;
        if book.cash != ledger.market_cash(DEALER) {
            return Err(invalid("currency counter disagrees with settlement ledger"));
        }
        Ok(ledger)
    }

    pub(in crate::formal_bootstrap) fn restoring_trade_ledger<'a>(
        &self, ledger: &'a mut Ledger,
    ) -> io::Result<&'a mut Ledger> {
        if self.currency.is_none() && ledger.market_cash(DEALER) == 0 {
            // A pre-banknote slot is migrated by restore_finance below.
            return Ok(ledger);
        }
        self.trade_ledger(ledger)
    }
}

impl InitialWorld {
    fn currency_trader(&self) -> io::Result<&Book> {
        self.ensure_no_incomplete_day()?;
        if !self.player_alive() || self.player_current_place().is_none() {
            return Err(invalid("currency trader unavailable"));
        }
        self.finance
            .currency
            .as_ref()
            .ok_or_else(|| invalid("no banknote market"))
    }

    /// Positive buys existing dealer specie with available cash. Negative
    /// sells it back, limited by the dealer's accumulated sale receipts.
    pub fn trade_player_specie(&mut self, metal: Metal, quantity: i64) -> io::Result<()> {
        self.currency_trader()?;
        self.trade_specie(&self.player.clone(), None, metal, quantity)
    }

    pub(super) fn trade_specie(&mut self, owner: &str, bank: Option<&str>, metal: Metal, quantity: i64) -> io::Result<()> {
        let book = self.finance.currency.as_ref().unwrap();
        let mut dealer = book.dealer.specie;
        let mut wallet = book.holders.get(owner).cloned().unwrap_or_default();
        let mut cash = book.cash;
        let n = quantity
            .checked_abs()
            .ok_or_else(|| invalid("invalid specie lot"))?;
        let sequence = book
            .cash_sequence
            .checked_add(1)
            .ok_or_else(|| invalid("currency sequence overflow"))?;
        let id = format!("specie:{sequence}");
        let account = self
            .ledger
            .default_account(owner)
            .ok_or_else(|| invalid("missing specie trader account"))?;
        let mut free = account.available;
        let person = account.account_id.to_owned();
        let counter = Ledger::market_account_id(DEALER);
        let (from, to) = if quantity > 0 {
            move_units(dealer.at(metal), wallet.specie.at(metal), n)?;
            move_units(&mut free, &mut cash, n)?;
            (person, counter)
        } else {
            move_units(wallet.specie.at(metal), dealer.at(metal), n)?;
            move_units(&mut cash, &mut free, n)?;
            (counter, person)
        };
        let now = self.clock.snapshot().total_minutes;
        if self.ledger.payment_minute(&id).is_some() {
            return Err(invalid("duplicate counter receipt"));
        }
        if let Some(org) = bank {
            self.ledger.ensure_market_seller(DEALER)?;
            let credit = &mut self.finance.private_credit;
            if !credit.pay(&mut self.ledger, &id, &from, &to, n, now, "asset_trade", org)? {
                return Err(invalid("duplicate bank specie receipt"));
            }
            credit.update_reserve(&mut self.ledger, org)?;
        } else {
            self.ledger.with_market_seller(DEALER, |l| {
                l.transfer(&id, &from, &to, n, now, "asset_trade", DEALER)
            })?;
        }
        let book = self.finance.currency.as_mut().unwrap();
        book.cash_sequence = sequence;
        book.cash = cash;
        book.dealer.specie = dealer;
        book.holders.insert(owner.into(), wallet);
        Ok(())
    }

    /// Positive face subscribes a new issue. Negative face redeems and
    /// cancels. During suspension the secondary market remains available.
    pub fn convert_player_notes(&mut self, id: &str, metal: Metal, face: i64) -> io::Result<i64> {
        self.currency_trader()?;
        self.convert_notes(&self.player.clone(), id, metal, face)
    }

    pub(super) fn convert_notes(&mut self, owner: &str, id: &str, metal: Metal, face: i64) -> io::Result<i64> {
        let book = self.finance.currency.as_ref().unwrap();
        let q = self
            .banknote_quote(id)
            .ok_or_else(|| invalid("unknown issuer"))?;
        if q.suspension.is_some() {
            return Err(invalid("convertibility suspended"));
        }
        let mut bank = book.issuers[id].clone();
        let mut wallet = if owner == DEALER { book.dealer.clone() }
            else { book.holders.get(owner).cloned().unwrap_or_default() };
        let n = lot(face)?;
        let amount = if face > 0 {
            if !sovereign::permits_subscription(id) {
                return Err(invalid("new subscription unavailable for this issuer regime"));
            }
            // Cover the maximum redemption premium even if this very
            // subscription improves the rating. Always round the ask up.
            let cost = ask(n, 10_200);
            move_units(wallet.specie.at(metal), bank.reserves.at(metal), cost)?;
            record(bank.subscribed.at(metal), cost)?;
            bank.issue(&mut wallet, id, n)?;
            cost
        } else {
            let payout = fraction(n, q.price_bp, BP);
            bank.cancel(&mut wallet, id, n)?;
            record(bank.paid_out.at(metal), payout)?;
            move_units(bank.reserves.at(metal), wallet.specie.at(metal), payout)?;
            payout
        };
        bank.suspension = self.currency_emergency(id, &bank);
        let stopped = bank.suspension;
        let book = self.finance.currency.as_mut().unwrap();
        book.issuers.insert(id.into(), bank);
        if owner == DEALER { book.dealer = wallet; }
        else { book.holders.insert(owner.into(), wallet); }
        if let Some(reason) = stopped {
            self.report_currency_suspension(id, reason);
        }
        Ok(amount)
    }

    /// Positive face buys notes. Selling transfers the entire claim to
    /// the dealer, even at a deep discount. Issuer reserves never fund it.
    pub fn trade_player_notes(&mut self, id: &str, metal: Metal, face: i64) -> io::Result<i64> {
        let book = self.currency_trader()?;
        let q = self
            .banknote_quote(id)
            .ok_or_else(|| invalid("unknown issuer"))?;
        let mut wallet = self.player_currency();
        let mut dealer = book.dealer.specie;
        let (mut held, mut offered) = (wallet.face(id), book.dealer.face(id));
        let n = lot(face)?;
        let amount = if face > 0 {
            let cost = ask(n, q.price_bp);
            move_units(&mut offered, &mut held, n)?;
            move_units(wallet.specie.at(metal), dealer.at(metal), cost)?;
            cost
        } else {
            let bid = fraction(n, q.price_bp, BP);
            move_units(&mut held, &mut offered, n)?;
            move_units(dealer.at(metal), wallet.specie.at(metal), bid)?;
            bid
        };
        wallet.set_face(id, held);
        let book = self.finance.currency.as_mut().unwrap();
        book.dealer.set_face(id, offered);
        book.dealer.specie = dealer;
        book.holders.insert(self.player.clone(), wallet);
        Ok(amount)
    }

    /// Player-selected face ceiling per issuer. Keep full exposure at A
    /// and above, half at B, and move into the chosen metal at C or a stop.
    pub fn rebalance_player_notes(
        &mut self,
        id: &str,
        metal: Metal,
        ceiling: i64,
    ) -> io::Result<i64> {
        self.currency_trader()?;
        if !(0..=MAX_AMOUNT).contains(&ceiling) {
            return Err(invalid("invalid note limit"));
        }
        let q = self
            .banknote_quote(id)
            .ok_or_else(|| invalid("unknown issuer"))?;
        let target = match q.rating {
            Rating::Aaa | Rating::A => ceiling,
            Rating::B => ceiling / 2,
            _ => 0,
        };
        let delta = target - self.player_currency().face(id);
        if delta != 0 {
            self.trade_player_notes(id, metal, delta)?;
        }
        Ok(delta)
    }
}

fn record(total: &mut i64, n: i64) -> io::Result<()> {
    if *total > MAX_AMOUNT - n {
        return Err(invalid("currency turnover exceeds limit"));
    }
    *total += n;
    Ok(())
}

fn lot(face: i64) -> io::Result<i64> {
    face.checked_abs()
        .filter(|n| (1..=MAX_AMOUNT).contains(n))
        .ok_or_else(|| invalid("invalid note lot"))
}
pub(super) fn ask(face: i64, price: i64) -> i64 {
    ((i128::from(face) * i128::from(price) + i128::from(BP - 1)) / i128::from(BP)) as i64
}
