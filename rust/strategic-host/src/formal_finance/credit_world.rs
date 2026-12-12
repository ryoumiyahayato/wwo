//! Native-world financial orders and the daily insolvency dispatcher.
use super::{private_credit::*, invalid, InitialWorld};
use super::super::organization_registration::OrganizationKind;
use std::{collections::BTreeMap, io};

// Scenario book value per installed daily batch, shared by quotes and enrollment.
const EQUIPMENT_PER_BATCH: i64 = 10_000;

impl InitialWorld {
    fn publish_liquidity_notices(&mut self) {
        for bank in std::mem::take(&mut self.finance.private_credit.liquidity_notices) {
            self.report_firm(format!("bank-liquidity:{bank}"), &bank, None, "现款告绌",
                "据结算所报，现有现金已不足应付准备金及提款之需。".into());
        }
    }
    pub fn private_credit(&self) -> &PrivateCredit { &self.finance.private_credit }

    /// A simulation-system order, like government BondOrder; a player-facing command
    /// must first check the organization's management mandate. No funds are created.
    pub fn register_commercial_bank(&mut self, organization: &str, policy: BankPolicy) -> io::Result<()> {
        let org = self.organization(organization).ok_or_else(|| invalid("unknown banking organization"))?;
        if !matches!(org.kind, OrganizationKind::Enterprise | OrganizationKind::Conglomerate)
            || self.finance.private_credit.sites.contains_key(organization) {
            return Err(invalid("bank requires a registered enterprise or conglomerate separate from borrowers"));
        }
        if self.finance.private_credit.banks.is_empty() {
            self.finance.private_credit.settled_day = self.clock.current_day();
        }
        self.finance.private_credit.register_bank(&mut self.ledger, organization, policy)
    }
    pub fn subscribe_bank_capital(&mut self, id: &str, bank: &str, investor: &str, amount: i64) -> io::Result<()> {
        if !self.credit_private_owner(investor) { return Err(invalid("unknown private bank investor")); }
        if self.finance.private_credit.sites.values().any(|site| site.firm == investor
            && self.finance.private_credit.loans.values().any(|l| l.order.borrower == site.organization && !l.closed)) {
            return Err(invalid("borrowed enterprise funds cannot count as bank regulatory capital"));
        }
        let result = self.finance.private_credit.fund(&mut self.ledger, id, bank, investor, amount,
            self.clock.snapshot().total_minutes, false, false);
        self.publish_liquidity_notices();
        result
    }
    pub fn deposit_in_bank(&mut self, id: &str, bank: &str, depositor: &str, amount: i64) -> io::Result<()> {
        if !self.credit_private_owner(depositor) { return Err(invalid("unknown private depositor")); }
        let result = self.finance.private_credit.fund(&mut self.ledger, id, bank, depositor, amount,
            self.clock.snapshot().total_minutes, true, false);
        self.publish_liquidity_notices();
        result
    }
    pub fn request_bank_withdrawal(&mut self, bank: &str, depositor: &str, amount: i64) -> io::Result<()> {
        let result = self.finance.private_credit.request_withdrawal(&mut self.ledger, bank, depositor, amount);
        self.publish_liquidity_notices();
        result
    }
    pub fn rescue_commercial_bank(&mut self, id: &str, bank: &str, government: &str, amount: i64) -> io::Result<()> {
        if self.political_organization(government).is_none() { return Err(invalid("unknown rescue treasury")); }
        // Existing treasury cash only: no statistical-reserve conversion or monetary issue.
        let result = self.finance.private_credit.fund(&mut self.ledger, id, bank, government, amount,
            self.clock.snapshot().total_minutes, false, true);
        self.publish_liquidity_notices();
        result
    }
    pub fn wind_down_commercial_bank(&mut self, bank: &str) -> io::Result<()> {
        let row = self.finance.private_credit.banks.get_mut(bank).ok_or_else(|| invalid("unknown bank"))?;
        if row.status == BankStatus::Closed { return Err(invalid("bank already closed")); }
        row.status = BankStatus::WindingDown;
        row.ever_in_crisis = true;
        Ok(())
    }
    fn credit_private_owner(&self, owner: &str) -> bool {
        if self.finance.private_credit.sites.values().any(|s| s.firm == owner && s.status != EnterpriseStatus::Operating) {
            return false;
        }
        self.population.unit_for_person(owner).is_some()
            || self.organizations().any(|org| org.firm.as_deref() == Some(owner))
    }
    fn credit_plant(&self, organization: &str) -> io::Result<&crate::formal_enterprise::IndustrialPlant> {
        let org = self.organization(organization).ok_or_else(|| invalid("unknown industrial organization"))?;
        org.firm.as_ref().and_then(|firm| self.enterprise_opening.industry.get(firm))
            .ok_or_else(|| invalid("credit requires a registered industrial site"))
    }
    pub(crate) fn credit_center(&self, plant: &crate::formal_enterprise::IndustrialPlant) -> io::Result<String> {
        let book = self.administrative_market_book.as_ref().ok_or_else(|| invalid("market catchments not initialized"))?;
        book.plant_market(plant, &self.macro_economy.markets()[&plant.polity].id).map(str::to_owned)
            .ok_or_else(|| invalid("plant has no registered local market"))
    }
    fn enroll_plant(&mut self, organization: &str, plant: &crate::formal_enterprise::IndustrialPlant) -> io::Result<bool> {
        if !self.finance.private_credit.sites.contains_key(organization) && self.enterprises.stopped.contains(&plant.firm()) {
            return Err(invalid("closed firm cannot apply for credit"));
        }
        Ok(self.register_financed_plant(organization, plant))
    }

    // An idle factory can enter administration even if it never borrowed.
    pub(in crate::formal_bootstrap) fn register_financed_plant(
        &mut self, organization: &str, plant: &crate::formal_enterprise::IndustrialPlant,
    ) -> bool {
        let day = self.clock.current_day();
        let newly_enrolled = !self.finance.private_credit.sites.contains_key(organization);
        if newly_enrolled {
            let batches = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&plant.firm())).copied().unwrap_or(0);
            self.finance.private_credit.sites.insert(organization.to_owned(), FinancedSite {
                organization: organization.to_owned(), firm: plant.firm(), site: plant.site(), operator: organization.to_owned(),
                settlement_account: plant.account(), daily_capacity: plant.daily_capacity, peak_capacity: plant.daily_capacity,
                equipment_value: plant.daily_capacity * EQUIPMENT_PER_BATCH, equipment_disposals: BTreeMap::new(), purchased_materials_milli: BTreeMap::new(),
                prepaid_materials_milli: BTreeMap::new(), disposed_materials_milli: BTreeMap::new(),
                retained_workers_bp: 10_000, employed: 0,
                staffed_positions: self.enterprises.industry_staffed_positions.get(&plant.firm()).copied().unwrap_or(0),
                original_equity_extinguished: false, liquidation_estate: None,
                status: EnterpriseStatus::Operating, illiquid_days: 0, enrolled_day: day, baseline_batches: batches,
            });
            self.finance.private_credit.rebuild_operator_assets();
        }
        newly_enrolled
    }

    pub fn request_enterprise_loan(&mut self, order: LoanOrder) -> io::Result<()> {
        if !self.finance.private_credit.loans.contains_key(&order.id) && self.crisis_bank_restricted(&order.lender) {
            return Err(invalid("active banking panic freezes new risk exposure"));
        }
        let plant = self.credit_plant(&order.borrower)?.clone();
        self.credit_center(&plant)?;
        let newly_enrolled = self.enroll_plant(&order.borrower, &plant)?;
        let borrower = order.borrower.clone();
        let result = self.finance.private_credit.issue(&mut self.ledger, order, self.clock.snapshot().total_minutes);
        self.publish_liquidity_notices();
        if result.is_err() && newly_enrolled {
            self.finance.private_credit.sites.remove(&borrower);
            self.finance.private_credit.rebuild_operator_assets();
        }
        result
    }
    /// A machinery catalogue unit installs one additional daily batch at the existing site.
    /// Materials must exist in the actual local market and are paid before installation.
    pub fn invest_enterprise_loan(&mut self, id: &str, loan_id: &str, commodity: &str, quantity_milli: i64) -> io::Result<()> {
        let loan = self.finance.private_credit.loans.get(loan_id).ok_or_else(|| invalid("unknown funded loan"))?;
        let org = loan.order.borrower.clone();
        let expansion = loan.order.purpose == LoanPurpose::Expansion;
        if loan.closed { return Err(invalid("loan is closed")); }
        self.purchase_plant_investment(id, &org, expansion, commodity, quantity_milli)
    }

    /// A retained-earnings machinery order uses the same inventory, invoice and capacity ledger as credit.
    pub fn expand_with_retained_earnings(&mut self, id: &str, org: &str) -> io::Result<()> {
        let plant = self.credit_plant(org)?.clone();
        self.credit_center(&plant)?;
        let enrolled = self.enroll_plant(org, &plant)?;
        let result = self.purchase_plant_investment(id, org, true, "machinery", 1000);
        if enrolled && result.is_err() {
            self.finance.private_credit.sites.remove(org);
            self.finance.private_credit.rebuild_operator_assets();
        }
        result
    }

    fn purchase_plant_investment(&mut self, id: &str, org: &str, expansion: bool, commodity: &str, quantity_milli: i64) -> io::Result<()> {
        if let Some(old) = self.finance.private_credit.investments.get(id) {
            return if old.organization == org && old.commodity == commodity && old.quantity_milli == quantity_milli && old.expansion == expansion {
                Ok(())
            } else { Err(invalid("investment ID conflict")) };
        }
        let org = org.to_owned();
        let plant = self.credit_plant(&org)?.clone();
        let site = &self.finance.private_credit.sites[&org];
        if site.status != EnterpriseStatus::Operating || site.operator != org
            || expansion && (commodity != "machinery" || quantity_milli % 1000 != 0 || quantity_milli < 1000)
            || !expansion && !plant.inputs.contains_key(commodity)
            || quantity_milli <= 0 || quantity_milli > 1_000_000_000
            || expansion && site.daily_capacity + quantity_milli / 1000 > 1_000 {
            return Err(invalid("investment is inconsistent with the funded purpose or site"));
        }
        let center = self.credit_center(&plant)?;
        let (quoted_price, invoice) = self.macro_economy.credit_spot_quote(&plant.polity, &center, commodity, quantity_milli)?;
        let ticks = self.macro_economy.local[&center].goods[commodity].price_ticks();
        let unit_price_ticks = (ticks != quoted_price * crate::formal_macro::PRICE_SCALE).then_some(ticks);
        if expansion && site.equipment_value > crate::formal_ledger::MAX_AMOUNT - invoice
            || !expansion && site.purchased_materials_milli.get(commodity).copied().unwrap_or(0)
                > crate::formal_ledger::MAX_AMOUNT - quantity_milli {
            return Err(invalid("investment asset balance exceeds fixed-point bounds"));
        }
        let market = self.macro_economy.markets()[&plant.polity].id.clone();
        self.ledger.ensure_market_seller(&market)?;
        let previous_capacity = site.daily_capacity;
        let from = site.settlement_account.clone();
        let to = format!("account:market_receipts:{market}");
        let minute = self.clock.snapshot().total_minutes;
        let credit = &mut self.finance.private_credit;
        let (unit_price, amount) = self.macro_economy.credit_purchase(&plant.polity, &center, commodity, quantity_milli, |amount| {
            credit.pay(&mut self.ledger, &format!("investment:{id}"), &from, &to, amount, minute,
                if expansion { "capital_equipment" } else { "goods" }, id).map(|_| ())
        })?;
        let site = credit.sites.get_mut(&org).unwrap();
        if expansion {
            site.daily_capacity += quantity_milli / 1000;
            site.peak_capacity = site.daily_capacity;
            site.equipment_value += amount;
        } else {
            *site.purchased_materials_milli.entry(commodity.into()).or_default() += quantity_milli;
            *site.prepaid_materials_milli.entry(commodity.into()).or_default() += quantity_milli;
        }
        credit.investments.insert(id.into(), Investment { id: id.into(), organization: org.clone(), commodity: commodity.into(),
            quantity_milli, unit_price, unit_price_ticks, amount, minute, expansion });
        if expansion && (quantity_milli / 1000) * 10 >= previous_capacity {
            self.report_firm(format!("investment:{id}"), &org, None, "扩充厂务", format!("机器已经交割装妥，每日可增产{}批。", quantity_milli / 1000));
        }
        Ok(())
    }
    /// Paid asset transfer after administration. A peer must share a production recipe;
    /// a creditor consortium may acquire through its own operating cash, never deposits.
    pub fn acquire_insolvent_enterprise(&mut self, borrower: &str, acquirer: &str) -> io::Result<()> {
        let plant = self.credit_plant(borrower)?.clone();
        self.capture_estate_equity()?;
        let case = self.finance.private_credit.cases.get(borrower).ok_or_else(|| invalid("enterprise is not in administration"))?;
        if case.acquirer.as_deref() == Some(acquirer) { return Ok(()); }
        let site = &self.finance.private_credit.sites[borrower];
        let org = self.organization(acquirer).ok_or_else(|| invalid("unknown acquiring organization"))?;
        let peer = self.credit_plant(acquirer).is_ok_and(|p| p.recipe == plant.recipe);
        let creditor = self.finance.private_credit.loans.values().any(|l| l.order.borrower == borrower && l.order.lender == acquirer);
        if borrower == acquirer || site.status != EnterpriseStatus::Administration || !peer && !creditor
            || case.controlled_sites.iter().any(|id| self.finance.private_credit.sites[id].status != EnterpriseStatus::Closed)
            || self.finance.private_credit.sites.get(acquirer).is_some_and(|s| s.status != EnterpriseStatus::Operating)
            || self.finance.private_credit.loans.values().any(|l| l.order.borrower == acquirer && l.overdue(self.clock.current_day()))
            || self.finance.private_credit.banks.get(acquirer).is_some_and(|b| b.status != BankStatus::Operating)
            || org.firm.as_ref().is_none_or(|f| self.enterprises.stopped.contains(f)) {
            return Err(invalid("acquirer lacks a solvent peer or creditor mandate"));
        }
        let from = org.account.clone().ok_or_else(|| invalid("acquirer has no operating settlement account"))?;
        let operator_firm = org.firm.clone().unwrap();
        let acquisition_id = format!("private_credit:acquire:{borrower}");
        let paid_acquisition = self.finance.private_credit.flows.get(&acquisition_id).cloned();
        if paid_acquisition.as_ref().is_some_and(|payment| payment.from != from) {
            return Err(invalid("estate already holds another acquirer's purchase payment"));
        }
        let center = self.credit_center(&plant)?;
        let batches = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&plant.firm())).copied().unwrap_or(0);
        let inventory: i128 = plant.inputs.keys().map(|good| {
            let quantity = plant.remaining_material_milli(good, batches)
                + site.prepaid_materials_milli.get(good).copied().unwrap_or(0);
            i128::from(quantity) * i128::from(self.macro_economy.local[&center].goods[good].price_centimes) * 7 / 10_000
        }).sum();
        let price = paid_acquisition.as_ref().map(|payment| payment.amount)
            .or_else(|| i64::try_from(i128::from(site.equipment_value) * 4 / 10 + inventory).ok())
            .filter(|p| (1..=crate::formal_ledger::MAX_AMOUNT / 2).contains(p))
            .ok_or_else(|| invalid("acquisition value exceeds bounds"))?;
        let cash = self.ledger.default_account(&operator_firm).ok_or_else(|| invalid("acquirer is not funded"))?.available;
        let to = plant.account();
        let minute = self.clock.snapshot().total_minutes;
        if let Some(payment) = &paid_acquisition {
            // A failed waterfall keeps the paid price in this estate. Only its
            // payer may resume; neither charge it again nor count proceeds twice.
            if payment.to != to || payment.amount != price || payment.kind != "asset_trade"
                || payment.reference != borrower || !self.ledger.has_payment(&acquisition_id,
                    &from, &to, price, "asset_trade", borrower) {
                return Err(invalid("pending acquisition differs from its funded purchase"));
            }
        } else {
            if cash < price + price / 4 { return Err(invalid("acquirer must retain a 25% operating buffer")); }
            if case.proceeds > crate::formal_ledger::MAX_AMOUNT - price {
                return Err(invalid("acquisition proceeds exceed bounds"));
            }
        }
        let day = self.clock.current_day();
        let credit = &mut self.finance.private_credit;
        if paid_acquisition.is_none() {
            if !credit.pay(&mut self.ledger, &format!("acquire:{borrower}"), &from, &to, price,
                minute, "asset_trade", borrower)? {
                return Err(invalid("acquisition payment was already posted"));
            }
            credit.cases.get_mut(borrower).unwrap().proceeds += price;
        }
        credit.distribute_estate(&mut self.ledger, borrower, day, true)?;
        let residual = self.ledger.default_account(&plant.firm()).unwrap().available;
        if residual > 0 {
            if credit.loans.values().any(|loan| loan.order.borrower == borrower
                && (loan.remaining_principal > 0 || loan.written_off > 0 || loan.accrued_interest > loan.paid_interest)) {
                return Err(invalid("estate has unpaid creditor claims before acquisition refund"));
            }
            if !credit.pay(&mut self.ledger, &format!("acquired_cash:{borrower}"), &to, &from,
                residual, minute, "asset_trade", borrower)? {
                return Err(invalid("acquisition residual payment was already posted"));
            }
        }
        // The transfer, full creditor waterfall and residual payment succeeded.
        // Commit ownership and staffing together, then release the old stop flag.
        let site = credit.sites.get_mut(borrower).unwrap();
        site.operator = acquirer.into();
        site.settlement_account = from;
        site.daily_capacity = (site.daily_capacity * 7 / 10).max(1);
        site.retained_workers_bp = 6_000;
        site.employed = site.employed * 6 / 10;
        site.original_equity_extinguished = true;
        site.status = EnterpriseStatus::Acquired;
        self.enterprises.equity.remove(borrower);
        let case = credit.cases.get_mut(borrower).unwrap();
        case.acquirer = Some(acquirer.into());
        case.resolved_day = Some(day);
        case.workers_retained = (case.workers_at_filing - case.controlled_workers_released) * 6 / 10;
        case.workers_released = case.workers_at_filing - case.workers_retained;
        credit.sites.get_mut(borrower).unwrap().staffed_positions = case.workers_retained;
        self.enterprises.stopped.remove(&plant.firm());
        credit.rebuild_operator_assets();
        self.publish_liquidity_notices();
        self.report_firm(format!("acquire:{borrower}"), borrower, Some(acquirer), "易主",
            format!("接管手续已毕，现由{}承购厂产并接办生产。", self.org_label(acquirer)));
        Ok(())
    }
    // Opening processors start without cash and carry two weeks of materials.
    // A domestic consortium needs a paid subscription before it can lend.
    fn capitalize_first_banks(&mut self, day: i64) -> io::Result<()> {
        let mut groups = BTreeMap::new();
        for org in self.organizations().filter(|o| o.kind == OrganizationKind::Conglomerate) {
            if !self.player_directs(&org.id) && !self.private_credit().banks.contains_key(&org.id) {
                groups.entry(org.unit.clone()).or_insert_with(|| org.id.clone());
            }
        }
        // Only open the first domestic bank. Never replace a restricted or
        // wound-down bank, or take over an existing organization's mandate.
        for bank in self.private_credit().banks() {
            if let Some(org) = self.organization(&bank.organization) { groups.remove(&org.unit); }
        }
        if groups.is_empty() { return Ok(()); }
        let mut subscribers = BTreeMap::new();
        for (firm, plant) in &self.enterprise_opening.industry {
            if !groups.contains_key(&plant.polity) { continue; }
            let id = plant.organization();
            if self.player_directs(&id) || self.private_credit().sites.contains_key(&id)
                || self.private_credit().banks.contains_key(&id) || self.enterprises.stopped.contains(firm)
                || self.enterprises.industry_restart_limits.contains_key(firm) {
                continue;
            }
            let Some(balance) = self.ledger.bond_investor(firm) else { continue };
            let earnings = self.ledger.operating_result(balance.account_id, day - 13);
            // Same cash and earnings ceilings as the AI consortium review.
            let capital = (balance.available / 8).min(earnings.clamp(0, 100_000) as i64 / 4);
            if capital >= 1_000 {
                let candidate = (capital, firm.clone());
                let best = subscribers.entry(plant.polity.clone()).or_default();
                if candidate > *best { *best = candidate; }
            }
        }
        for (unit, (capital, investor)) in subscribers {
            let bank = &groups[&unit];
            self.register_commercial_bank(bank, BankPolicy::default())?;
            self.subscribe_bank_capital(&format!("ai_subscription:{bank}"), bank, &investor, capital)?;
        }
        Ok(())
    }

    // Review first-time financing weekly once two paid weeks are observable.
    // Later investment remains with the regular industrial capital review.
    fn review_first_credit(&mut self, day: i64) -> io::Result<()> {
        if day < 14 || day % 7 != 0 { return Ok(()); }
        self.capitalize_first_banks(day)?;
        let mut lenders = BTreeMap::<String, Vec<String>>::new();
        for bank in self.private_credit().banks() {
            if bank.status != BankStatus::Operating || self.player_directs(&bank.organization)
                || self.crisis_bank_restricted(&bank.organization) { continue; }
            if let Some(org) = self.organization(&bank.organization) {
                lenders.entry(org.unit.clone()).or_default().push(org.id.clone());
            }
        }
        // Rank by the smaller week's receipts. No refinancing or simultaneous
        // claims on the same equipment. Purchases re-quote after earlier fills.
        let mut borrowers = Vec::new();
        for (firm, &shift) in &self.enterprises.industry_daily_batches {
            let Some(plant) = self.enterprise_opening.industry.get(firm) else { continue };
            let id = plant.organization();
            if !lenders.contains_key(&plant.polity) || self.player_directs(&id)
                || self.private_credit().sites.contains_key(&id) || self.private_credit().banks.contains_key(&id)
                || self.enterprises.stopped.contains(firm) || self.enterprises.industry_restart_limits.contains_key(firm) {
                continue;
            }
            let account = plant.account();
            let week = self.ledger.operating_result(&account, day - 6);
            let income = week.min(self.ledger.operating_result(&account, day - 13) - week);
            if income > 0 { borrowers.push((income, firm.clone(), shift)); }
        }
        borrowers.sort_unstable_by(|a, b| b.cmp(a));
        for (income, firm, shift) in borrowers {
            let plant = &self.enterprise_opening.industry[&firm];
            let Ok(center) = self.credit_center(plant) else { continue };
            let Some(&completed) = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&firm)) else { continue };
            let account = plant.account();
            let cash = self.ledger.default_account(&firm).ok_or_else(|| invalid("missing plant account"))?.available;
            let wage_bp = self.dynamic_crises.industry_effects(day).wage_bp(plant.district_id);
            let collateral = super::fraction(plant.daily_capacity * EQUIPMENT_PER_BATCH, COLLATERAL_LENDING_BP, super::BP);
            for lender in &lenders[&plant.polity] {
                let bank = &self.private_credit().banks[lender];
                if self.private_credit().flows.values().any(|f| f.kind == "bank_capital"
                    && f.to == bank.account && f.from == account) { continue; }
                let available = self.ledger.default_account(&bank.owner()).ok_or_else(|| invalid("bank account missing"))?.available;
                let limit = available.min(bank.single_borrower_limit()).min(collateral)
                    .min(income.min(i128::from(cash)) as i64);
                if limit <= 0 { continue; }
                let Some((purpose, good, milli, principal)) = self.macro_economy.first_credit_purchase(
                    plant, &center, completed, shift, wage_bp, cash, limit,
                ) else { continue };
                let borrower = plant.organization();
                let id = format!("first_{}_{day}", borrower.trim_start_matches("organization:"));
                let purchase = match purpose {
                    LoanPurpose::Expansion => format!("machine:{id}"),
                    LoanPurpose::WorkingCapital => format!("materials:{id}"),
                };
                // Simulation terms: four weekly coupons at the AI's 8% annual rate.
                let order = LoanOrder {
                    id: id.clone(), lender: lender.clone(), borrower, principal,
                    annual_rate_bp: 800, period_days: 7, periods: 4, purpose,
                };
                if !order.earns_interest() || self.private_credit().loans.contains_key(&id)
                    || self.private_credit().investments.contains_key(&purchase) { continue; }
                self.request_enterprise_loan(order)?;
                self.invest_enterprise_loan(&purchase, &id, &good, milli)?;
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn service_private_credit(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if day <= self.finance.private_credit.settled_day { return Ok(()); }
        // A deposit is an asset, not spendable cash. Request funded withdrawal before
        // declaring an otherwise solvent depositor late on its enterprise debt.
        let sites: Vec<_> = self.finance.private_credit.sites.values()
            .map(|s| (s.organization.clone(), s.firm.clone(), s.status)).collect();
        for (org, firm, status) in sites {
            let due: i128 = self.finance.private_credit.loans.values().filter(|l| l.order.borrower == org && !l.closed
                && day >= l.issued_day + i64::from(l.order.period_days)).map(|l| {
                    i128::from((l.scheduled_principal(day) - l.paid_principal).max(0))
                        + i128::from(l.accrued_interest - l.paid_interest)
                        + (i128::from(l.remaining_principal) * i128::from(l.order.annual_rate_bp) + 3_649_999) / 3_650_000
                }).sum();
            let cash = self.ledger.default_account(&firm).unwrap().available;
            let mut needed = if status == EnterpriseStatus::Operating { (due - i128::from(cash)).max(0) }
                else { i128::from(crate::formal_ledger::MAX_AMOUNT) };
            let claims: Vec<_> = self.finance.private_credit.banks.iter().filter_map(|(id, b)| b.deposits.get(&firm)
                .filter(|n| **n > 0).map(|n| (id.clone(), *n))).collect();
            for (bank, claim) in claims {
                let accessible = if status == EnterpriseStatus::Operating {
                    self.finance.private_credit.withdrawal_capacity(&self.ledger, &bank, &firm)
                } else { claim };
                let amount = needed.min(i128::from(claim.min(accessible))) as i64;
                if amount > 0 {
                    let existing = self.finance.private_credit.banks[&bank].withdrawal_requests.get(&firm).copied().unwrap_or(0);
                    self.finance.private_credit.request_withdrawal(&mut self.ledger, &bank, &firm, amount.max(existing))?;
                    needed -= i128::from(amount);
                }
            }
        }
        let banks: Vec<_> = self.finance.private_credit.banks.keys().cloned().collect();
        for bank in banks { self.finance.private_credit.settle_withdrawals(&mut self.ledger, &bank, day)?; }
        self.finance.private_credit.service(&mut self.ledger, day)?;
        self.publish_liquidity_notices();
        let opened = self.finance.private_credit.open_insolvencies(&self.ledger, day);
        self.capture_estate_equity()?;
        self.cascade_insolvent_assets()?;
        for borrower in opened {
            self.report_firm(format!("bankruptcy:{borrower}"), &borrower, None, "破产受管",
                "该号到期债务未能清偿，厂务今交接管，所欠款项待核。".into());
        }
        self.finance.private_credit.sweep_resolved_estates(&mut self.ledger, day)?;
        let cases: Vec<_> = self.finance.private_credit.cases.keys().cloned().collect();
        for borrower in cases {
            let case = &self.finance.private_credit.cases[&borrower];
            if case.acquirer.is_some() || case.resolved_day.is_some() || day <= case.opened_day { continue; }
            let controlled: Vec<_> = case.controlled_sites.iter().cloned().collect();
            for asset in &controlled {
                if self.finance.private_credit.sites[asset].status == EnterpriseStatus::Liquidating
                    && self.liquidate_enterprise_assets(asset, &borrower, day)? {
                    self.finance.private_credit.sites.get_mut(asset).unwrap().status = EnterpriseStatus::Closed;
                }
            }
            if self.finance.private_credit.sites[&borrower].status == EnterpriseStatus::Administration {
                let plant = self.credit_plant(&borrower)?.clone();
                let pending_payer = self.finance.private_credit.flows.get(&format!("private_credit:acquire:{borrower}"))
                    .map(|payment| payment.from.clone());
                let candidates: Vec<_> = self.enterprise_opening.industry.values().filter(|p| p.recipe == plant.recipe)
                    .map(|p| p.organization()).chain(self.finance.private_credit.loans.values()
                        .filter(|l| l.order.borrower == borrower).map(|l| l.order.lender.clone()))
                    .filter(|candidate| pending_payer.as_ref().is_none_or(|payer|
                        self.organization(candidate).and_then(|org| org.account.as_ref()) == Some(payer)))
                    .collect();
                let mut acquired = false;
                for candidate in candidates {
                    match self.acquire_insolvent_enterprise(&borrower, &candidate) {
                        Ok(()) => { acquired = true; break; }
                        Err(error) if self.finance.private_credit.flows.contains_key(&format!("private_credit:acquire:{borrower}")) => {
                            // A funded purchase must resume with its payer. Do not
                            // swallow a settlement failure and sell to a new peer.
                            return Err(error);
                        }
                        Err(_) => {}
                    }
                }
                if acquired { continue; }
                if pending_payer.is_some() { return Err(invalid("pending acquisition has no eligible acquirer")); }
                if day - self.finance.private_credit.cases[&borrower].opened_day < 3 {
                    self.finance.private_credit.distribute_estate(&mut self.ledger, &borrower, day, false)?;
                    continue;
                }
                self.begin_enterprise_liquidation(&borrower)?;
            }
            let own_assets_done = self.liquidate_enterprise_assets(&borrower, &borrower, day)?;
            let done = own_assets_done && controlled.iter()
                .all(|id| self.finance.private_credit.sites[id].status == EnterpriseStatus::Closed);
            let credit = &mut self.finance.private_credit;
            credit.distribute_estate(&mut self.ledger, &borrower, day, done)?;
            if done {
                credit.return_estate_equity(&mut self.ledger, &borrower, day)?;
                let site = credit.sites.get_mut(&borrower).unwrap();
                site.status = EnterpriseStatus::Closed;
                site.original_equity_extinguished = true;
                self.enterprises.equity.remove(&borrower);
                credit.cases.get_mut(&borrower).unwrap().resolved_day = Some(day);
            }
        }
        self.review_first_credit(day)?;
        self.finance.private_credit.settled_day = day;
        self.publish_liquidity_notices();
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn private_credit_cold_start_30_days() {
    use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
    let mut world = WorldBootstrap::load().unwrap().create("united_states_1900").unwrap();
    assert_eq!(world.market_debug_snapshot(None).unwrap().cash.pools.banks_and_credit, 0);
    for day in 1..=30 {
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let (cash, budget) = world.ledger.cash_conservation();
        assert_eq!(cash - budget, 0, "day {day}");
        if day % 7 == 0 || day == 30 {
            world.validate_private_credit().unwrap();
            let credit = world.private_credit();
            let pool = world.market_debug_snapshot(None).unwrap().cash.pools.banks_and_credit;
            println!("day={day} banks={} pool={pool} loans={} capital={} issued={} principal_paid={} interest_paid={}",
                credit.banks().count(), credit.loans().count(), credit.banks().map(|b| b.capital_paid).sum::<i64>(),
                credit.loans().map(|l| l.order.principal).sum::<i64>(), credit.loans().map(|l| l.paid_principal).sum::<i64>(),
                credit.loans().map(|l| l.paid_interest).sum::<i64>());
            if day == 30 {
                let capital: i128 = credit.banks().map(|b| i128::from(b.capital_paid)).sum();
                let outstanding: i128 = credit.loans().map(|l| i128::from(l.remaining_principal)).sum();
                let interest: i128 = credit.loans().map(|l| i128::from(l.paid_interest)).sum();
                assert_eq!(pool, capital - outstanding + interest);
                assert!(pool > 0);
            }
        }
    }
    let credit = world.private_credit();
    for bank in credit.banks() {
        println!("{} capital={}", bank.organization, bank.capital_paid);
        assert!(bank.capital_paid > 0);
        for flow in credit.flows.values().filter(|f| f.to == bank.account && f.kind == "bank_capital") {
            assert!(world.enterprise_opening.industry.values().any(|p| p.account() == flow.from
                && p.polity == world.organization(&bank.organization).unwrap().unit));
        }
    }
    for loan in credit.loans() {
        println!("{} {:?} {} issued={} principal={} repaid={} interest={}", loan.order.lender, loan.order.purpose,
            loan.order.borrower, loan.issued_day, loan.order.principal, loan.paid_principal, loan.paid_interest);
        assert!(credit.investments.values().any(|i| i.organization == loan.order.borrower
            && i.minute == loan.issued_minute && i.expansion == (loan.order.purpose == LoanPurpose::Expansion)
            && i.amount >= loan.order.principal));
    }
    for purpose in [LoanPurpose::WorkingCapital, LoanPurpose::Expansion] {
        assert!(credit.loans().any(|l| l.order.purpose == purpose && l.paid_interest > 0 && l.paid_principal > 0));
    }
}
