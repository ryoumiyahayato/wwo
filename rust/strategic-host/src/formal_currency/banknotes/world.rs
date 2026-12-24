use super::*;
use std::collections::BTreeSet;

impl InitialWorld {
    // A census market or change of territorial control cannot charter a bank.
    pub(super) fn currency_units(&self) -> BTreeMap<String, String> {
        self.government_roster()
            .filter_map(|g| {
                let polity = g.opening_polity_id.as_deref()?.strip_prefix("state:")?;
                let unit = self.sources.polity_population_bindings().get(polity)?;
                Some((g.identity.id.clone(), unit.clone()))
            })
            .collect()
    }

    pub(in crate::formal_bootstrap) fn open_banknotes(&mut self) -> io::Result<()> {
        if self.finance.currency.is_some()
            || self
                .macro_economy
                .markets()
                .values()
                .any(|m| m.currency_specie != 0)
        {
            return Err(invalid("currency reserve already assigned"));
        }
        let mut book = Book::default();
        for (id, unit) in self.currency_units() {
            let stock = self.macro_economy.earmark_currency_specie(&unit);
            let mut bank = Issuer::open(
                stock,
                self.sources.population_income[&unit],
                &mut book.dealer,
                &id,
            );
            if self.war_emergency(&id, &bank) {
                bank.suspension = Some(Suspension::War);
            }
            bank.sovereign = self.sovereign_inputs(&id, &unit, &bank)
                .map(|(_, normal, _)| sovereign::Standing::new(normal));
            book.issuers.insert(id, bank);
        }
        self.finance.currency = Some(book);
        self.validate_banknotes()
    }

    pub(in crate::formal_bootstrap::finance) fn restore_banknotes(&mut self) -> io::Result<()> {
        if self.finance.currency.is_none() {
            // Migrate old slots from surviving redeemable balances only.
            return self.open_banknotes();
        }
        self.validate_banknotes()?;
        self.finance.currency.as_mut().expect("validated currency book").compact_trade_positions()
    }

    pub fn banknote_issuers(&self) -> impl Iterator<Item = &str> {
        self.finance
            .currency
            .iter()
            .flat_map(|book| book.issuers.keys().map(String::as_str))
    }
    pub fn player_currency(&self) -> Wallet {
        self.finance
            .currency
            .as_ref()
            .and_then(|b| b.holders.get(&self.player))
            .cloned()
            .unwrap_or_default()
    }

    // Use the dated sovereign, never the current controller of a colony.
    // A closed through-route (e.g. Suez) need not cut off the home port.
    fn home_front_crisis(&self, id: &str) -> bool {
        use crate::administrative::Occupation;
        let Some(polity) = self.political_organization(id)
            .and_then(|g| g.opening_polity_id.as_deref()) else { return false };
        if self.administrative_opening.market_regions.keys().any(|&district| {
            self.administration().get(district).is_some_and(|row| {
                row.occupation == Occupation::Occupied
                    && row.controlling_government_org_id.as_deref() != Some(id)
                    // Some counties have no explicit legal_polity_id. Use
                    // the same dated district crosswalk as government offices.
                    && self.district_government_scaffold(district)
                        .is_some_and(|home| home.organization == id)
            })
        }) {
            return true;
        }
        if !self.naval_blockade_pressure(id) { return false; }
        let Some(unit) = polity.strip_prefix("state:")
            .and_then(|p| self.sources.polity_population_bindings().get(p)) else { return false };
        let Ok(c) = crate::formal_bootstrap::navy::catalogue() else { return false };
        c.ports.values().filter(|p| p.market_unit == *unit && p.naval_government == id)
            .any(|port| {
                let mut routes = c.routes.values().filter(|r|
                    r.from_port_id == port.id || r.to_port_id == port.id).peekable();
                routes.peek().is_some() && routes.all(|r| !self.naval_segment_open(id, &r.id))
            })
    }

    pub(super) fn war_emergency(&self, id: &str, bank: &Issuer) -> bool {
        self.home_front_crisis(id)
            || (bank.wartime_shortfall()
                && self.active_opponent(id).is_some()
                && (self.fiscal_standing(id).is_some_and(|f| f.under_pressure)
                    || self.military_pay_overdue(id)))
    }

    pub(super) fn currency_emergency(&self, id: &str, bank: &Issuer) -> Option<Suspension> {
        if self.war_emergency(id, bank) {
            return Some(Suspension::War);
        }
        self.financial_emergency(id, bank)
    }

    pub(super) fn financial_emergency(&self, id: &str, bank: &Issuer) -> Option<Suspension> {
        if !self.diplomatic_actor(id)
            || self
                .finance
                .debts
                .values()
                .any(|d| d.government == id && d.defaulted && d.late(self.clock.current_day()))
        {
            return Some(Suspension::Default);
        }
        if bank.cover().is_some_and(|bp| bp < RUN_BP) {
            return Some(Suspension::Run);
        }
        if bank.liability > 0 && self.sovereign_clearing_shortfall(id) {
            return Some(Suspension::Run);
        }
        bank.stress
    }

    fn sovereign_clearing_shortfall(&self, issuer: &str) -> bool {
        let Some(unit) = self.political_organization(issuer)
            .and_then(|g| g.opening_polity_id.as_deref())
            .and_then(|p| p.strip_prefix("state:"))
            .and_then(|p| self.sources.polity_population_bindings().get(p))
        else { return false };
        // A single small lender may close without stopping a sovereign's
        // currency. Compare the actual banks' combined cash and encumbrances.
        let (cash, required) = self.private_credit().banks()
            .filter(|b| b.deposit_total() > 0)
            .filter(|b| self.organization(&b.organization).is_some_and(|o| &o.unit == unit))
            .filter_map(|b| b.balance(&self.ledger).map(|c| (c.cash, b.reserve_commitment())))
            .fold((0_i128, 0_i128), |(cash, required), (on_hand, commitment)| {
                (cash + i128::from(on_hand), required + i128::from(commitment))
            });
        required > cash
    }

    // Quoted margins are basis points; all actual postings remain integer
    // centimes and neither the quotation nor a refusal alters the cash book.
    pub(super) fn monetary_premium_bp(&self, issuer: &str, bank: &Issuer) -> u16 {
        if bank.liability == 0 { return 0; }
        let reserve = bank.cover().map_or(0, |bp| (RESUME_BP - bp).max(0) / 5);
        // Reuse the declared war stop, but price current financial pressure
        // immediately without re-walking home-front geography for each quote.
        let crisis = self.financial_emergency(issuer, bank).or(bank.suspension).map_or(0, |reason| {
            match reason {
                Suspension::Default => 650,
                Suspension::Run => 500,
                Suspension::War => 350,
                Suspension::RateShock => 300,
                Suspension::Deflation => 200,
            }
        });
        (reserve + crisis).min(1_500) as u16
    }

    pub(in crate::formal_bootstrap) fn clearing_currency_terms(&self, unit: &str) -> Option<(String, u16)> {
        let book = self.finance.currency.as_ref()?;
        let (issuer, _) = self.currency_units().into_iter().find(|(_, home)| home == unit)?;
        let premium = self.monetary_premium_bp(&issuer, book.issuers.get(&issuer)?);
        Some((issuer, premium))
    }

    pub(in crate::formal_bootstrap) fn stopped_family_exchanges(&self) -> BTreeSet<String> {
        self.finance.currency.iter().flat_map(|book| self.currency_units().into_iter()
            .filter(|(id, _)| book.issuers.get(id).is_some_and(|b| b.suspension.is_some()))
            .map(|(_, unit)| unit)).collect()
    }

    pub(in crate::formal_bootstrap) fn discount_rates(&self) -> BTreeMap<String, i64> {
        let Some(book) = &self.finance.currency else { return BTreeMap::new() };
        self.currency_units().into_iter().filter_map(|(id, unit)| {
            let bank = book.issuers.get(&id)?;
            (bank.suspension.is_none() && bank.liability > 0).then(|| {
                (unit, bank.discount_bp() + i64::from(self.monetary_premium_bp(&id, bank)))
            })
        }).collect()
    }

    // Merchants can finance longer import inventories where discount
    // money is cheap. This changes neither the invoice nor buyer cash.
    pub(in crate::formal_bootstrap) fn import_credit_bp(&self) -> BTreeMap<String, i64> {
        self.discount_rates().into_iter().filter_map(|(unit, rate)| {
            (rate < 500).then_some((unit, 10 * (500 - rate)))
        }).collect()
    }

    pub fn banknote_sovereign_rating(&self, id: &str) -> Option<SovereignRating> {
        let bank = self.finance.currency.as_ref()?.issuers.get(id)?;
        let org = self.political_organization(id)?;
        let polity = org.opening_polity_id.as_deref()?.strip_prefix("state:")?;
        let unit = self.sources.polity_population_bindings().get(polity)?;
        let (pressure, normal, _) = self.sovereign_inputs(id, unit, bank)?;
        let rating = bank.sovereign.map_or(normal, |s| s.current(normal));
        Some(if pressure && matches!(rating, SovereignRating::Bbb | SovereignRating::A |
            SovereignRating::APlus | SovereignRating::Aa | SovereignRating::AaPlus | SovereignRating::Aaa) {
            SovereignRating::B
        } else { rating })
    }
    fn sovereign_inputs(&self, id: &str, unit: &str, bank: &Issuer)
        -> Option<(bool, SovereignRating, SovereignRating)> {
        let fiscal = self.fiscal_standing(id)?;
        let stopped = bank.suspension.is_some() || self.currency_emergency(id, bank).is_some();
        let grade = |buffered| sovereign::candidate(sovereign::regime(id), sovereign::strength(unit),
            bank.cover(), fiscal.credit_bp, stopped, fiscal.under_pressure, buffered);
        Some((fiscal.under_pressure, grade(false), grade(true)))
    }

    pub fn banknote_quote(&self, id: &str) -> Option<Quote> {
        let bank = self.finance.currency.as_ref()?.issuers.get(id)?;
        Some(bank.quote(
            self.currency_emergency(id, bank),
            self.fiscal_standing(id)?.credit_bp,
            self.banknote_sovereign_rating(id)?,
        ))
    }

    /// A player may proclaim a stop only for their government and a real
    /// emergency. Restoration requires cleared stress and a 40% gold buffer.
    pub fn set_player_convertibility(&mut self, id: &str, convertible: bool) -> io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if !self.player_commands_government(id) {
            return Err(invalid("no monetary mandate"));
        }
        let bank = self
            .finance
            .currency
            .as_ref()
            .and_then(|b| b.issuers.get(id))
            .ok_or_else(|| invalid("unknown issuer"))?;
        let reason = self.currency_emergency(id, bank);
        let previous = bank.suspension;
        let next = if convertible {
            if reason.is_some() || !bank.can_resume() {
                return Err(invalid("unsafe resumption"));
            }
            None
        } else {
            Some(reason.ok_or_else(|| invalid("no grounds for suspension"))?)
        };
        let bank = self
            .finance
            .currency
            .as_mut()
            .unwrap()
            .issuers
            .get_mut(id)
            .unwrap();
        bank.suspension = next;
        if convertible {
            bank.suspended_days = 0;
        }
        if let (None, Some(reason)) = (previous, next) {
            self.report_currency_suspension(id, reason);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_banknotes(&mut self) -> io::Result<()> {
        if self.finance.currency.is_none() {
            self.open_banknotes()?;
        }
        let mut rates = BTreeMap::new();
        for loan in self.private_credit().loans().filter(|l| !l.closed) {
            if let Some(org) = self.organization(&loan.order.lender) {
                let rate = rates.entry(&org.unit).or_insert(0u16);
                *rate = (*rate).max(loan.order.annual_rate_bp);
            }
        }
        let failures: BTreeSet<_> = self
            .private_credit()
            .banks()
            .filter(|b| b.deposit_haircuts > 0 && !b.deposit_haircut_claims.is_empty())
            .filter_map(|b| self.organization(&b.organization).map(|o| &o.unit))
            .collect();
        let observations: Vec<_> = self
            .currency_units()
            .into_iter()
            .map(|(id, unit)| {
                let prices = self.macro_economy.markets()[&unit]
                    .commodities
                    .values()
                    .map(|g| g.price_centimes)
                    .sum::<i64>();
                let rate = rates.get(&unit).copied().unwrap_or(0);
                let defaulted = failures.contains(&unit);
                (id, unit, prices, rate, defaulted)
            })
            .collect();
        let autonomous = self.finance.currency.as_ref().unwrap().needs_close(self.clock.current_day());
        self.clear_reserves()?;
        let mut suspensions = Vec::new();
        for (id, unit, prices, rate, defaulted) in observations {
            let mut bank = self.finance.currency.as_ref().unwrap().issuers[&id].clone();
            let previous = bank.suspension;
            bank.observe(prices, rate, defaulted);
            let emergency = self.currency_emergency(&id, &bank);
            // An AI authority can choose to reopen after a non-war stop.
            // Character caution only asks for extra real headroom. It never
            // removes a current emergency or rewrites the reserve ledger.
            let can_reopen = previous.is_some_and(|reason| reason != Suspension::War)
                && emergency.is_none() && bank.suspended_days >= 7 && bank.can_resume()
                && !self.player_commands_government(&id)
                && self.government_decision_profile(&id).is_some_and(|character|
                    bank.cover().is_none_or(|cover| cover >= RESUME_BP + character.redemption_buffer()));
            if can_reopen {
                bank.suspension = None;
                bank.suspended_days = 0;
            } else {
                bank.settle_suspension(emergency);
            }
            if let (None, Some(reason)) = (previous, bank.suspension) {
                suspensions.push((id.clone(), reason));
            }
            if let Some((pressure, normal, buffered)) = self.sovereign_inputs(&id, &unit, &bank) {
                let mut standing = bank.sovereign.unwrap_or_else(|| sovereign::Standing::new(normal));
                standing.close(normal, buffered, pressure);
                bank.sovereign = Some(standing);
            }
            self.finance
                .currency
                .as_mut()
                .unwrap()
                .issuers
                .insert(id, bank);
        }
        if autonomous {
            self.allocate_notes()?;
        }
        self.validate_banknotes()?;
        for (issuer, reason) in suspensions {
            self.report_currency_suspension(&issuer, reason);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn credit_mined_specie(
        &mut self,
        gold: i64,
        silver: i64,
    ) -> io::Result<()> {
        let book = self.finance.currency.as_mut().ok_or_else(|| invalid("missing currency book"))?;
        let stock = book.dealer.specie;
        if !stock.valid() || !(Specie { gold, silver }).valid() {
            return Err(invalid("invalid mined specie or dealer stock"));
        }
        let credit = |balance: i64, amount: i64| {
            balance.checked_add(amount)
                .filter(|&n| n <= MAX_AMOUNT)
                .ok_or_else(|| invalid("dealer specie overflow"))
        };
        book.dealer.specie = Specie {
            gold: credit(stock.gold, gold)?,
            silver: credit(stock.silver, silver)?,
        };
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_banknotes(&self) -> io::Result<()> {
        let b = self
            .finance
            .currency
            .as_ref()
            .ok_or_else(|| invalid("missing currency book"))?;
        let units = self.currency_units();
        let mut face = BTreeMap::<&str, i128>::new();
        if !units.keys().eq(b.issuers.keys())
            || b.cash != self.ledger.market_cash(DEALER)
            || b.holders.keys().any(|p| {
                (self.person(p).is_none() && !self.private_credit().banks().any(|bank| bank.owner() == *p))
                    || self.ledger.default_account(p).is_none()
            })
        {
            return Err(invalid(
                "unknown issuer, holder or unfunded currency counter",
            ));
        }
        let (mut gold, mut silver) = (0i128, 0i128);
        for wallet in b.holders.values().chain([&b.dealer]) {
            if !wallet.specie.valid() {
                return Err(invalid("invalid specie balance"));
            }
            gold += i128::from(wallet.specie.gold);
            silver += i128::from(wallet.specie.silver);
            for (id, &n) in &wallet.notes {
                if !(1..=MAX_AMOUNT).contains(&n) || !b.issuers.contains_key(id) {
                    return Err(invalid("invalid bearer claim"));
                }
                *face.entry(id).or_default() += i128::from(n);
            }
        }
        let mut movements = self.reserve_movements(b)?;
        gold += self.validate_specie_shipping(b, &mut movements)?;
        // The gold pledged to the specie counter remains part of global
        // metal, but it is not freely available to the issuing bank or dealer.
        for (issuer,amount) in self.pledged_rediscount_gold()? {
            let net=movements.get_mut(issuer).ok_or_else(||invalid("unknown issuer on endorsed draft"))?;
            net.gold=net.gold.checked_sub(amount).ok_or_else(||invalid("rediscount gold movement overflow"))?;
            gold += i128::from(amount);
        }
        for (id, bank) in &b.issuers {
            let unit = &units[id];
            let stock = self.macro_economy.markets()[unit].currency_specie;
            if !bank.reserves.valid()
                || !(0..=MAX_AMOUNT).contains(&bank.issued)
                || !(0..=bank.issued).contains(&bank.retired)
                || !bank.funded(stock, self.sources.population_income[unit], movements[id])
                || bank.issued - bank.retired != bank.liability
                || face.get(id.as_str()).copied().unwrap_or(0) != i128::from(bank.liability)
                || bank.suspended_days > 100
                || (bank.suspension.is_none() && bank.suspended_days > 0)
                || bank.prices.len() > 7
                || bank.prices.iter().any(|p| !(0..=MAX_AMOUNT).contains(p))
                || matches!(bank.stress, Some(Suspension::War | Suspension::Run))
            {
                return Err(invalid("banknote liability or price history mismatch"));
            }
            gold += i128::from(bank.reserves.gold);
            silver += i128::from(bank.reserves.silver);
        }
        for market in self.macro_economy.markets().values() {
            let n = i128::from(market.currency_specie);
            gold -= n - n / 5;
            silver -= n / 5;
        }
        // After the opening allocation, only settled extraction adds metal.
        let [mined_gold, mined_silver] = self.minerals().specie();
        if mined_gold < 0 || mined_silver < 0
            || (gold, silver) != (i128::from(mined_gold), i128::from(mined_silver))
        {
            return Err(invalid("unfunded gold or silver"));
        }
        Ok(())
    }
}
