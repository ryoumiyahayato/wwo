//! Native-world financial orders and the daily insolvency dispatcher.
use super::{private_credit::*, invalid, InitialWorld, MINUTES_PER_DAY};
use super::super::organization_registration::OrganizationKind;
use std::{collections::BTreeMap, io};

impl InitialWorld {
    fn publish_liquidity_notices(&mut self) {
        for bank in std::mem::take(&mut self.finance.private_credit.liquidity_notices) {
            self.report_firm(format!("bank-liquidity:{bank}"), &bank, None, "现款告绌",
                "据结算所报，现有现金已不足应付准备金及提款之需。".into());
        }
    }
    pub fn private_credit(&self) -> &PrivateCredit { &self.finance.private_credit }

    /// Replenish only capital and materials actually bought during the last day.
    /// Investment records already contain the paid quantity and effective minute.
    /// Rebuild this forecast after loading instead of persisting another order book.
    pub(crate) fn paid_investment_orders(&self, since: i64, through: i64)
        -> io::Result<BTreeMap<String, BTreeMap<String, f64>>>
    {
        if since < 0 || through < since { return Err(invalid("invalid investment demand interval")); }
        let mut milli = BTreeMap::<String, BTreeMap<String, i64>>::new();
        for investment in self.finance.private_credit.investments.values()
            .filter(|i| since <= i.minute && i.minute < through)
        {
            let plant = self.credit_plant(&investment.organization)?;
            let center = self.credit_center(plant)?;
            let total = milli.entry(center).or_default().entry(investment.commodity.clone()).or_default();
            *total = total.checked_add(investment.quantity_milli)
                .filter(|n| (0..=crate::formal_ledger::MAX_AMOUNT).contains(n))
                .ok_or_else(|| invalid("paid investment demand exceeds bounds"))?;
        }
        Ok(milli.into_iter().map(|(center, goods)| (center, goods.into_iter()
            .map(|(good, quantity)| (good, quantity as f64 / 1000.)).collect())).collect())
    }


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
        book.districts.get(&plant.district_id).map(|(id, _)| id)
            .or_else(|| book.resource_centers.get(&plant.district_id))
            .or_else(|| book.pool_markets.get(&plant.labor_pool))
            .filter(|id| book.nodes[*id].unit == plant.polity).cloned()
            .ok_or_else(|| invalid("plant has no registered local market"))
    }
    fn enroll_plant(&mut self, organization: &str, plant: &crate::formal_enterprise::IndustrialPlant) -> io::Result<bool> {
        let day = self.clock.current_day();
        let newly_enrolled = !self.finance.private_credit.sites.contains_key(organization);
        if newly_enrolled {
            if self.enterprises.stopped.contains(&plant.firm()) { return Err(invalid("closed firm cannot apply for credit")); }
            let batches = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&plant.firm())).copied().unwrap_or(0);
            self.finance.private_credit.sites.insert(organization.to_owned(), FinancedSite {
                organization: organization.to_owned(), firm: plant.firm(), site: plant.site(), operator: organization.to_owned(),
                settlement_account: plant.account(), daily_capacity: plant.daily_capacity, peak_capacity: plant.daily_capacity,
                // Opening equipment book value per documented operating line: a scenario assumption.
                equipment_value: plant.daily_capacity * 10_000, purchased_materials_milli: BTreeMap::new(),
                prepaid_materials_milli: BTreeMap::new(), disposed_materials_milli: BTreeMap::new(),
                retained_workers_bp: 10_000, employed: 0,
                staffed_positions: self.enterprises.industry_staffed_positions.get(&plant.firm()).copied().unwrap_or(0),
                original_equity_extinguished: false,
                status: EnterpriseStatus::Operating, illiquid_days: 0, enrolled_day: day, baseline_batches: batches,
            });
        }
        Ok(newly_enrolled)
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
        if result.is_err() && newly_enrolled { self.finance.private_credit.sites.remove(&borrower); }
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
        if enrolled && result.is_err() { self.finance.private_credit.sites.remove(org); }
        result
    }

    fn purchase_plant_investment(&mut self, id: &str, org: &str, expansion: bool, commodity: &str, quantity_milli: i64) -> io::Result<()> {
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
        if let Some(old) = self.finance.private_credit.investments.get(id) {
            return if old.organization == org && old.commodity == commodity && old.quantity_milli == quantity_milli && old.expansion == expansion {
                Ok(())
            } else { Err(invalid("investment ID conflict")) };
        }
        let center = self.credit_center(&plant)?;
        let (_, invoice) = self.macro_economy.credit_spot_quote(&plant.polity, &center, commodity, quantity_milli)?;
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
            quantity_milli, unit_price, amount, minute, expansion });
        if expansion && (quantity_milli / 1000) * 10 >= previous_capacity {
            self.report_firm(format!("investment:{id}"), &org, None, "扩充厂务", format!("机器已经交割装妥，每日可增产{}批。", quantity_milli / 1000));
        }
        Ok(())
    }
    /// Paid asset transfer after administration. A peer must share a production recipe;
    /// a creditor consortium may acquire through its own operating cash, never deposits.
    pub fn acquire_insolvent_enterprise(&mut self, borrower: &str, acquirer: &str) -> io::Result<()> {
        let plant = self.credit_plant(borrower)?.clone();
        let case = self.finance.private_credit.cases.get(borrower).ok_or_else(|| invalid("enterprise is not in administration"))?;
        if case.acquirer.as_deref() == Some(acquirer) { return Ok(()); }
        let site = &self.finance.private_credit.sites[borrower];
        let org = self.organization(acquirer).ok_or_else(|| invalid("unknown acquiring organization"))?;
        let peer = self.credit_plant(acquirer).is_ok_and(|p| p.recipe == plant.recipe);
        let creditor = self.finance.private_credit.loans.values().any(|l| l.order.borrower == borrower && l.order.lender == acquirer);
        if borrower == acquirer || site.status != EnterpriseStatus::Administration || !peer && !creditor
            || self.finance.private_credit.sites.get(acquirer).is_some_and(|s| s.status != EnterpriseStatus::Operating)
            || self.finance.private_credit.loans.values().any(|l| l.order.borrower == acquirer && l.overdue(self.clock.current_day()))
            || self.finance.private_credit.banks.get(acquirer).is_some_and(|b| b.status != BankStatus::Operating)
            || org.firm.as_ref().is_none_or(|f| self.enterprises.stopped.contains(f)) {
            return Err(invalid("acquirer lacks a solvent peer or creditor mandate"));
        }
        let from = org.account.clone().ok_or_else(|| invalid("acquirer has no operating settlement account"))?;
        let operator_firm = org.firm.clone().unwrap();
        let center = self.credit_center(&plant)?;
        let batches = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&plant.firm())).copied().unwrap_or(0);
        let inventory: i128 = plant.inputs.keys().map(|good| {
            let quantity = plant.remaining_material_milli(good, batches)
                + site.prepaid_materials_milli.get(good).copied().unwrap_or(0);
            i128::from(quantity) * i128::from(self.macro_economy.local[&center].goods[good].price_centimes) * 7 / 10_000
        }).sum();
        let price = i64::try_from(i128::from(site.equipment_value) * 4 / 10 + inventory)
            .ok().filter(|p| (1..=crate::formal_ledger::MAX_AMOUNT / 2).contains(p)).ok_or_else(|| invalid("acquisition value exceeds bounds"))?;
        let cash = self.ledger.default_account(&operator_firm).ok_or_else(|| invalid("acquirer is not funded"))?.available;
        if cash < price + price / 4 { return Err(invalid("acquirer must retain a 25% operating buffer")); }
        let to = plant.account();
        let day = self.clock.current_day();
        let credit = &mut self.finance.private_credit;
        credit.pay(&mut self.ledger, &format!("acquire:{borrower}"), &from, &to, price, self.clock.snapshot().total_minutes, "asset_trade", borrower)?;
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
        case.proceeds += price;
        case.workers_retained = case.workers_at_filing * 6 / 10;
        case.workers_released = case.workers_at_filing - case.workers_retained;
        credit.sites.get_mut(borrower).unwrap().staffed_positions = case.workers_retained;
        credit.distribute_estate(&mut self.ledger, borrower, day, true)?;
        let residual = self.ledger.default_account(&plant.firm()).unwrap().available;
        if residual > 0 {
            let to = credit.sites[borrower].settlement_account.clone();
            credit.pay(&mut self.ledger, &format!("acquired_cash:{borrower}"), &plant.account(), &to,
                residual, self.clock.snapshot().total_minutes, "asset_trade", borrower)?;
        }
        // A funded successor replaces the failed operator's stop decision.
        // Daily production still requires labor, materials, cash and territorial access.
        self.enterprises.set_operating(&plant.firm(), true);
        self.publish_liquidity_notices();
        self.report_firm(format!("acquire:{borrower}"), borrower, Some(acquirer), "易主",
            format!("接管手续已毕，现由{}承购厂产并接办生产。", self.org_label(acquirer)));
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
        for borrower in self.finance.private_credit.open_insolvencies(&self.ledger, day) {
            self.report_firm(format!("bankruptcy:{borrower}"), &borrower, None, "破产受管",
                "该号到期债务未能清偿，厂务今交接管，所欠款项待核。".into());
        }
        self.finance.private_credit.sweep_resolved_estates(&mut self.ledger, day)?;
        let cases: Vec<_> = self.finance.private_credit.cases.keys().cloned().collect();
        for borrower in cases {
            let case = &self.finance.private_credit.cases[&borrower];
            if case.acquirer.is_some() || case.resolved_day.is_some() || day <= case.opened_day { continue; }
            if self.finance.private_credit.sites[&borrower].status == EnterpriseStatus::Administration {
                let plant = self.credit_plant(&borrower)?.clone();
                let candidates: Vec<_> = self.enterprise_opening.industry.values().filter(|p| p.recipe == plant.recipe)
                    .map(|p| p.organization()).chain(self.finance.private_credit.loans.values()
                        .filter(|l| l.order.borrower == borrower).map(|l| l.order.lender.clone())).collect();
                let mut acquired = false;
                for candidate in candidates {
                    if self.acquire_insolvent_enterprise(&borrower, &candidate).is_ok() { acquired = true; break; }
                }
                if acquired { continue; }
                if day - self.finance.private_credit.cases[&borrower].opened_day < 3 { continue; }
                let site = self.finance.private_credit.sites.get_mut(&borrower).unwrap();
                site.status = EnterpriseStatus::Liquidating;
                site.daily_capacity = 0;
                site.retained_workers_bp = 0;
                site.employed = 0;
                site.staffed_positions = 0;
                site.original_equity_extinguished = true;
                self.enterprises.equity.remove(&borrower);
                self.enterprises.stopped.insert(site.firm.clone());
                let case = self.finance.private_credit.cases.get_mut(&borrower).unwrap();
                case.workers_released = case.workers_at_filing;
            }
            self.liquidate_enterprise_inventory(&borrower, day)?;
        }
        self.publish_liquidity_notices();
        Ok(())
    }
    fn liquidate_enterprise_inventory(&mut self, borrower: &str, day: i64) -> io::Result<()> {
        let plant = self.credit_plant(borrower)?.clone();
        let prior = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&plant.firm())).copied().unwrap_or(0);
        let center = self.credit_center(&plant)?;
        let market = self.macro_economy.markets()[&plant.polity].id.clone();
        self.ledger.ensure_market_seller(&market)?;
        let from = format!("account:market_receipts:{market}");
        let to = plant.account();
        let mut remaining = 0;
        for good in plant.inputs.keys() {
            let site = &self.finance.private_credit.sites[borrower];
            let offered = (plant.remaining_material_milli(good, prior)
                + site.prepaid_materials_milli.get(good).copied().unwrap_or(0)
                - site.disposed_materials_milli.get(good).copied().unwrap_or(0)).max(0);
            if offered == 0 { continue; }
            let cash = self.ledger.market_cash(&market);
            let credit = &mut self.finance.private_credit;
            let (sold, amount) = self.macro_economy.credit_liquidation_sale(&plant.polity, &center, good, offered, cash, |amount| {
                credit.pay(&mut self.ledger, &format!("inventory:{borrower}:{good}:{day}"), &from, &to, amount,
                    day * MINUTES_PER_DAY, "goods", borrower).map(|_| ())
            })?;
            *credit.sites.get_mut(borrower).unwrap().disposed_materials_milli.entry(good.clone()).or_default() += sold;
            credit.cases.get_mut(borrower).unwrap().proceeds += amount;
            remaining += offered - sold;
        }
        self.finance.private_credit.distribute_estate(&mut self.ledger, borrower, day, true)?;
        if remaining == 0 {
            self.finance.private_credit.sites.get_mut(borrower).unwrap().status = EnterpriseStatus::Closed;
            self.finance.private_credit.cases.get_mut(borrower).unwrap().resolved_day = Some(day);
        }
        Ok(())
    }
}
