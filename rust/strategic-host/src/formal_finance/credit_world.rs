//! Native-world financial orders and the daily insolvency dispatcher.
use super::{private_credit::*, invalid, InitialWorld};
use super::super::organization_registration::OrganizationKind;
use std::{collections::BTreeMap, io};

// Scenario book value per installed daily batch, shared by quotes and enrollment.
pub(super) const EQUIPMENT_PER_BATCH: i64 = 10_000;

fn can_install_delivery(site: Option<&FinancedSite>, buyer: &str, destination: &str, center: &str,
    amount: i64, authorized: bool) -> bool {
    authorized && center == destination && (1..=crate::formal_ledger::MAX_AMOUNT).contains(&amount)
        && site.is_none_or(|s| s.operator == buyer && s.status == EnterpriseStatus::Operating
            && s.peak_capacity < 1000 && s.equipment_value <= crate::formal_ledger::MAX_AMOUNT - amount)
}

#[test]
fn joint_delivered_machine_waits_for_authority() {
    assert!(!can_install_delivery(None, "buyer", "port", "port", 100, false));
    assert!(!can_install_delivery(None, "buyer", "port", "other", 100, true));
    assert!(can_install_delivery(None, "buyer", "port", "port", 100, true));
}

impl LoanPurpose {
    pub(super) fn portfolio(self) -> &'static str {
        match self { Self::Expansion=>"investment_credit", Self::WorkingCapital=>"working_credit" }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn equipment_book_value(&self) -> i64 { EQUIPMENT_PER_BATCH }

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
        let guild = self.chamber(organization).is_some_and(|c| c.charter == super::super::organization_registration::chambers::Charter::Guild);
        if !(matches!(org.kind, OrganizationKind::Enterprise | OrganizationKind::Conglomerate) || guild)
            || self.finance.private_credit.sites.contains_key(organization) {
            return Err(invalid("institution requires a separate registered enterprise, conglomerate or chartered guild"));
        }
        if self.finance.private_credit.banks.is_empty() {
            self.finance.private_credit.settled_day = self.clock.current_day();
        }
        self.finance.private_credit.register_bank(&mut self.ledger, organization, policy)
    }
    pub fn subscribe_bank_capital(&mut self, id: &str, bank: &str, investor: &str, amount: i64) -> io::Result<()> {
        if !self.credit_private_owner(investor) { return Err(invalid("unknown private bank investor")); }
        if self.has_active_investor_loan(investor) {
            return Err(invalid("borrowed funds cannot count as bank regulatory capital"));
        }
        let result = self.finance.private_credit.fund(&mut self.ledger, id, bank, investor, amount,
            self.clock.snapshot().total_minutes, false, false);
        self.publish_liquidity_notices();
        result
    }
    fn has_active_investor_loan(&self, investor: &str) -> bool {
        self.private_credit().loans().any(|l| self.estate_owner(&l.order.borrower) == investor && !l.closed)
            || self.finance.private_credit.sites.values().any(|site| site.firm == investor
                && self.finance.private_credit.loans.values().any(|l| l.order.borrower == site.organization && !l.closed))
    }
    pub fn deposit_in_bank(&mut self, id: &str, bank: &str, depositor: &str, amount: i64) -> io::Result<()> {
        if !self.credit_private_owner(depositor) { return Err(invalid("unknown private depositor")); }
        let result = self.finance.private_credit.fund(&mut self.ledger, id, bank, depositor, amount,
            self.clock.snapshot().total_minutes, true, false);
        self.publish_liquidity_notices();
        result
    }
    pub fn request_bank_withdrawal(&mut self, bank: &str, depositor: &str, amount: i64) -> io::Result<()> {
        if self.estates.is_empty() {
            let result = self.finance.private_credit.request_withdrawal(&mut self.ledger, bank, depositor, amount);
            self.publish_liquidity_notices();
            return result;
        }
        // The historical deposit stays indexed by the original payer. An
        // heir can withdraw its proceeds; the estate sweep routes settlement.
        if self.estates.settled(depositor) { return Err(invalid("deceased depositor")); }
        let claims: Vec<_> = self.finance.private_credit.banks.get(bank)
            .ok_or_else(|| invalid("unknown bank"))?.deposits.iter()
            .filter(|(id, _)| self.estate_owner(id) == depositor)
            .map(|(id, &n)| (id.clone(), n)).collect();
        if amount <= 0 || claims.iter().map(|(_, n)| i128::from(*n)).sum::<i128>() < i128::from(amount) {
            return Err(invalid("withdrawal exceeds the depositor's claim"));
        }
        let mut remaining = amount;
        let result = claims.into_iter().try_for_each(|(id, n)| {
            let request = n.min(remaining);
            remaining -= request;
            if request > 0 {
                self.finance.private_credit.request_withdrawal(&mut self.ledger, bank, &id, request)
            } else {
                self.finance.private_credit.banks.get_mut(bank).unwrap().withdrawal_requests.remove(&id);
                self.finance.private_credit.update_reserve(&mut self.ledger, bank)
            }
        });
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
    /// Base physical register, also valid when reading retired sites' contracts.
    pub(in crate::formal_bootstrap) fn funded_site_base(&self, firm: &str) -> Option<&crate::formal_enterprise::IndustrialPlant> {
        self.enterprise_opening.industry.get(firm)
            .or_else(|| self.enterprises.workshops.get(firm).map(|w| &w.plant))
            .or_else(|| self.enterprises.construction.plant(firm))
    }

    /// The first pass of native restore registers runtime firms before the
    /// finance book is installed. Use the saved, subsequently receipt-checked
    /// book rather than today's empty world or an unbounded delegate limit.
    pub(in crate::formal_bootstrap) fn valid_runtime_factory_output(&self, credit: &PrivateCredit,
        plant: &crate::formal_enterprise::IndustrialPlant, opened: i64, batches: i64) -> bool {
        let day = self.clock.current_day();
        let firm = plant.firm();
        let shifts = |from: i64, through: i64| i128::from(self.enterprises.lines.get(&firm)
            .map_or(through - from, |line| line.batches_between(from, through)));
        if opened < 0 || opened > day || batches < 0 { return false; }
        let Some(site) = credit.sites.get(&plant.organization()) else {
            return i128::from(batches) <= shifts(opened, day) * i128::from(plant.daily_capacity);
        };
        let before = site.baseline_batches;
        site.firm == firm && site.site == plant.site() && (opened..=day).contains(&site.enrolled_day)
            && (0..=batches).contains(&before) && (plant.daily_capacity..=1_000).contains(&site.peak_capacity)
            && i128::from(before) <= shifts(opened, site.enrolled_day) * i128::from(plant.daily_capacity)
            && i128::from(batches - before) <= shifts(site.enrolled_day, day) * i128::from(site.peak_capacity)
    }

    // Facility identity outlives its original operator. Only the actual current
    // operator and its own registered settlement account may place a new order.
    pub(in crate::formal_bootstrap) fn industrial_principal(&self, plant: &crate::formal_enterprise::IndustrialPlant)
        -> Option<(String, String, String)> {
        let id = plant.organization();
        if self.enterprises.construction.removed(&plant.firm()) { return None; }
        let site = self.private_credit().sites.get(&id);
        if site.is_some_and(|s| !matches!(s.status, EnterpriseStatus::Operating | EnterpriseStatus::Acquired)) { return None; }
        let owner = site.map_or(id.as_str(), |s| s.operator.as_str());
        if self.private_credit().active_operator(owner) != Some(owner) { return None; }
        let org = self.organization(owner)?;
        let firm = org.firm.as_ref()?;
        let account = org.account.as_ref()?;
        if site.is_some_and(|s| s.settlement_account != *account)
            || self.ledger.default_account(firm).is_none_or(|b| b.account_id != account.as_str()) { return None; }
        Some((owner.to_owned(), firm.clone(), account.clone()))
    }

    // Before affiliation records, a runtime buyer was absent from the
    // static firm directory. A factory permit could name that buyer while
    // still using the original site's wallet. Only retire this exact pairing
    // after the acquisition receipts and active owner have been validated.
    pub(in crate::formal_bootstrap) fn retire_legacy_runtime_permits(&mut self) -> io::Result<()> {
        for (id,site) in &self.finance.private_credit.sites {
            if site.status != EnterpriseStatus::Acquired
                || !self.runtime_organizations.contains_key(&site.operator)
                || self.organization_directory.rows.contains_key(&site.operator) {continue;}
            let Some(plant)=self.funded_site_base(&site.firm) else {continue};
            let Some((operator,payer,account))=self.industrial_principal(plant) else {continue};
            let Some(case)=self.finance.private_credit.cases.get(id) else {continue};
            let Some(sold)=case.resolved_day else {continue};
            if case.acquirer.as_deref()!=Some(operator.as_str()) || payer==site.firm
                || account==plant.account() || self.ledger.default_account(&site.firm)
                    .is_none_or(|b|b.account_id!=plant.account()) {continue;}
            let old=plant.account();
            self.ledger.retire_legacy_site_permit(&site.firm,&operator,&old,sold,self.clock.current_day())?;
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn credit_plant(&self, organization: &str) -> io::Result<&crate::formal_enterprise::IndustrialPlant> {
        let org = self.organization(organization).ok_or_else(|| invalid("unknown industrial organization"))?;
        org.firm.as_ref().and_then(|firm| self.funded_site_base(firm)
            .map(|base| self.enterprises.lines.get(firm).map_or(base, |l| &l.plant)))
            .ok_or_else(|| invalid("credit requires a registered industrial site"))
    }
    pub(crate) fn credit_center(&self, plant: &crate::formal_enterprise::IndustrialPlant) -> io::Result<String> {
        let book = self.administrative_market_book.as_ref().ok_or_else(|| invalid("market catchments not initialized"))?;
        book.plant_market(plant, &self.macro_economy.markets()[&plant.polity].id).map(str::to_owned)
            .ok_or_else(|| invalid("plant has no registered local market"))
    }
    fn enroll_plant(&mut self, organization: &str, plant: &crate::formal_enterprise::IndustrialPlant) -> io::Result<bool> {
        if self.industrial_principal(plant).is_none()
            || !self.private_credit().sites.contains_key(organization) && self.enterprises.stopped.contains(&plant.firm()) {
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
                rubber_offcut: false,
                retained_workers_bp: 10_000, employed: 0,
                staffed_positions: self.enterprises.industry_staffed_positions.get(&plant.firm()).copied().unwrap_or(0),
                original_equity_extinguished: false, liquidation_estate: None,
                status: EnterpriseStatus::Operating, illiquid_days: 0, enrolled_day: day, baseline_batches: batches,
            });
            self.finance.private_credit.rebuild_operator_assets();
        }
        newly_enrolled
    }

    pub(in crate::formal_bootstrap) fn bank_approval_room(&self,lender:&str,borrower:&str,purpose:LoanPurpose) -> i64 {
        let book = &self.org_registry.allocation;
        let key = purpose.portfolio();
        if book.stopped(lender,key) || !book.pending(lender,key) && self.allocation_room(lender)==0 {
            return 0;
        }
        let credit = self.private_credit();
        let Some(bank) = credit.banks.get(lender) else { return 0; };
        let exposure = credit.loans().filter(|l| !l.closed && l.order.lender==lender && l.order.borrower==borrower)
            .fold(credit.retrofit_exposure(lender,borrower), |n,l|n.saturating_add(l.remaining_principal));
        (book.target(lender,key).limit(bank.single_borrower_limit()) - exposure).max(0)
    }

    pub fn request_enterprise_loan(&mut self, order: LoanOrder) -> io::Result<()> {
        self.request_site_loan(order, None)
    }

    // Automated borrowers can be financing an acquired plant. Its operating
    // method, not the method at the borrower's original site, is being copied.
    pub(in crate::formal_bootstrap) fn request_site_loan(
        &mut self, order: LoanOrder, target: Option<&str>,
    ) -> io::Result<()> {
        #[cfg(feature = "cycle-observer")]
        let observed = (order.clone(), !self.finance.private_credit.loans.contains_key(&order.id));
        let result = self.issue_site_loan(order, target);
        #[cfg(feature = "cycle-observer")]
        eprintln!("{}", format!("CYCLE_LOAN {}", serde_json::json!({
            "minute": self.clock.snapshot().total_minutes, "order": observed.0,
            "fresh": observed.1, "target": target, "error": result.as_ref().err().map(ToString::to_string)
        })));
        result
    }

    fn issue_site_loan(&mut self, order: LoanOrder, target: Option<&str>) -> io::Result<()> {
        let fresh = !self.finance.private_credit.loans.contains_key(&order.id);
        if fresh && order.purpose == LoanPurpose::Expansion {
            let site = self.credit_plant(target.unwrap_or(&order.borrower))?;
            if self.industrial_principal(site).is_none_or(|(operator, _, _)| operator != order.borrower)
                || !self.can_expand_industrial_line(site)
            {
                return Err(invalid("借款企业未获目标生产线的扩建授权"));
            }
        }
        if fresh && order.principal > self.bank_approval_room(&order.lender,&order.borrower,order.purpose) {
            return Err(invalid("银行单户授信额度不足或已暂停此类新业务"));
        }
        if !self.finance.private_credit.loans.contains_key(&order.id) && self.crisis_bank_restricted(&order.lender) {
            return Err(invalid("active banking panic freezes new risk exposure"));
        }
        let plant = self.credit_plant(&order.borrower)?.clone();
        self.credit_center(&plant)?;
        let newly_enrolled = self.enroll_plant(&order.borrower, &plant)?;
        let borrower = order.borrower.clone();
        // Record each disbursement in the loan book. Only the weekly review
        // can close its own outstanding applications against those receipts.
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
        self.invest_at_operated_site(id, loan_id, &org, commodity, quantity_milli)
    }

    /// The debt and pledge belong to the named borrower, the purchased goods
    /// to the particular line it presently operates. Never rewrite an old note.
    pub(in crate::formal_bootstrap) fn invest_at_operated_site(&mut self, id: &str, loan_id: &str,
        target: &str, good: &str, milli: i64) -> io::Result<()> {
        let loan = self.private_credit().loans.get(loan_id).ok_or_else(|| invalid("unknown funded loan"))?;
        let plant = self.credit_plant(target)?;
        if loan.closed || self.industrial_principal(plant).is_none_or(|(owner,_,account)|
            owner != loan.order.borrower || account != loan.borrower_account) {
            return Err(invalid("investment lacks the current operator's funded loan"));
        }
        let expansion = loan.order.purpose == LoanPurpose::Expansion;
        self.purchase_plant_investment(id, target, expansion, good, milli, None)
    }

    /// A retained-earnings machinery order uses the same inventory, invoice and capacity ledger as credit.
    pub fn expand_with_retained_earnings(&mut self, id: &str, org: &str) -> io::Result<()> {
        self.expand_at_operated_site(id, org, org)
    }

    pub(in crate::formal_bootstrap) fn expand_at_operated_site(&mut self, id: &str,
        operator: &str, target: &str) -> io::Result<()> {
        let plant = self.credit_plant(target)?;
        if self.industrial_principal(plant).is_none_or(|(owner,_,_)| owner != operator) {
            return Err(invalid("machine purchase requires current operating authority"));
        }
        self.fill_machine_order(id, target, None)
    }

    pub(in crate::formal_bootstrap) fn fill_machine_order(
        &mut self, id: &str, org: &str, hold: Option<&str>,
    ) -> io::Result<()> {
        let plant = self.credit_plant(org)?.clone();
        self.credit_center(&plant)?;
        let enrolled = self.enroll_plant(org, &plant)?;
        let result = self.purchase_plant_investment(id, org, true, "machinery", 1000, hold);
        if enrolled && result.is_err() {
            self.finance.private_credit.sites.remove(org);
            self.finance.private_credit.rebuild_operator_assets();
        }
        result
    }


    pub(in crate::formal_bootstrap) fn install_imported_machine(
        &mut self, lot: u64, org: &str, destination: &str, amount: i64, minute: i64,
    ) -> io::Result<bool> {
        let id = format!("equipment-import:{lot}");
        if self.finance.private_credit.investments.contains_key(&id) { return Ok(false); }
        let plant = self.credit_plant(org)?.clone();
        if !can_install_delivery(self.private_credit().sites.get(org), org, destination,
            &self.credit_center(&plant)?, amount, self.can_expand_industrial_line(&plant))
            || self.enterprises.stopped.contains(&plant.firm())
            || self.administration().get(plant.district_id).is_some_and(|row| row.contested)
        { return Ok(false); }
        self.enroll_plant(org,&plant)?;
        let c = &mut self.finance.private_credit;
        let site = c.sites.get_mut(org).expect("enrolled equipment owner");
        if site.peak_capacity >= 1000 || site.equipment_value > crate::formal_ledger::MAX_AMOUNT - amount {
            return Ok(false);
        }
        site.daily_capacity += 1;
        site.peak_capacity += 1;
        site.equipment_value += amount;
        c.investments.insert(id.clone(),Investment {id,organization:org.into(),commodity:"machinery".into(),
            quantity_milli:1000,unit_price:amount,unit_price_ticks:None,amount,minute,expansion:true});
        Ok(true)
    }

    fn purchase_plant_investment(&mut self, id: &str, org: &str, expansion: bool,
        commodity: &str, quantity_milli: i64, hold: Option<&str>) -> io::Result<()> {
        if id.starts_with("equipment-import:") { return Err(invalid("reserved equipment investment ID")); }
        if let Some(old) = self.finance.private_credit.investments.get(id) {
            return if old.organization == org && old.commodity == commodity && old.quantity_milli == quantity_milli && old.expansion == expansion {
                Ok(())
            } else { Err(invalid("investment ID conflict")) };
        }
        let org = org.to_owned();
        let plant = self.credit_plant(&org)?.clone();
        let (operator,_,_)=self.industrial_principal(&plant)
            .ok_or_else(||invalid("investment has no current operating authority"))?;
        if expansion && (self.enterprises.lines.get(&plant.firm()).is_some_and(|l| l.plant.assam_original())
            || !self.can_expand_industrial_line(&plant)) {
            return Err(invalid("经营企业未获当前工艺的扩建授权"));
        }
        // The operator commits its staff to a new project. The physical
        // destination, not other sites it runs, determines duplicate orders.
        if expansion && hold.is_none() && (self.allocation_room(&operator) == 0 || self.has_owned_equipment(&org)
            || self.ledger.machine_holds().any(|(_,account,_)| account == plant.account())) {
            return Err(invalid("已有设备订单或执行名额已满"));
        }
        if self.production_method(&plant.firm()).is_some_and(|m| m.retrofit().is_some()) {
            return Err(invalid("production line is being converted"));
        }
        let site = &self.finance.private_credit.sites[&org];
        if self.enterprises.stopped.contains(&plant.firm())
            || expansion && (commodity != "machinery" || quantity_milli % 1000 != 0 || quantity_milli < 1000)
            || !expansion && !plant.inputs.contains_key(commodity)
            || quantity_milli <= 0 || quantity_milli > 1_000_000_000
            || expansion && site.peak_capacity + quantity_milli / 1000 > 1_000 {
            return Err(invalid("investment is inconsistent with the funded purpose or site"));
        }
        let center = self.credit_center(&plant)?;
        if let Some(key) = hold {
            if !expansion || commodity != "machinery" || quantity_milli != 1000
                || operator != org || site.settlement_account != plant.account()
                || self.has_owned_equipment(&org) || !self.machine_order_matches(&org, &center, key, id)? {
                return Err(invalid("equipment reservation no longer matches the investment"));
            }
            // Both the local shelf and its parent stock ledger must cover the lot.
            self.macro_economy.construction_input_quote(&plant.polity, &center, commodity, quantity_milli)?;
        }
        let (quoted_price, invoice) = self.macro_economy.credit_spot_quote(&plant.polity, &center, commodity, quantity_milli)?;
        // Keep the actual, possibly capped, invoice price. The displayed
        // integer quote has already been capped and cannot supply its fraction.
        let stock = self.macro_economy.local[&center].goods[commodity];
        let ticks = stock.ask_ticks_at(stock.price_centimes);
        let unit_price_ticks = (ticks != quoted_price * crate::formal_macro::PRICE_SCALE).then_some(ticks);
        if expansion && site.equipment_value > crate::formal_ledger::MAX_AMOUNT - invoice
            || !expansion && site.purchased_materials_milli.get(commodity).copied().unwrap_or(0)
                > crate::formal_ledger::MAX_AMOUNT - quantity_milli {
            return Err(invalid("investment asset balance exceeds fixed-point bounds"));
        }
        let market = self.macro_economy.markets()[&plant.polity].id.clone();
        self.ledger.ensure_market_seller(&market)?;
        let previous_capacity = site.daily_capacity;
        let acquired = site.status == EnterpriseStatus::Acquired;
        let previous_peak = site.peak_capacity;
        let from = site.settlement_account.clone();
        let to = format!("account:market_receipts:{market}");
        let minute = self.clock.snapshot().total_minutes;
        let credit = &mut self.finance.private_credit;
        let (unit_price, amount) = self.macro_economy.credit_purchase(&plant.polity, &center, commodity, quantity_milli, |amount| {
            if let Some(key) = hold {
                return credit.pay_reserved_machine(&mut self.ledger, key, &from, &to, amount, minute, id);
            }
            credit.pay(&mut self.ledger, &format!("investment:{id}"), &from, &to, amount, minute,
                if expansion { "capital_equipment" } else { "goods" }, id).map(|_| ())
        })?;
        let site = credit.sites.get_mut(&org).unwrap();
        if expansion {
            if acquired {
                credit.site_carry.entry(org.clone()).or_default().takeover_peak.get_or_insert(previous_peak);
            }
            site.daily_capacity += quantity_milli / 1000;
            // A takeover limits usable lines, not the number of installed
            // machines. Keep the pre-sale equipment and add only this lot.
            site.peak_capacity += quantity_milli / 1000;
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
        // A listed estate has its own claims, ranking and restart capital.
        // The older site-only settlement cannot discharge those obligations.
        if self.finance.auctions.active.contains_key(borrower) {
            return Err(invalid("在册拍卖须按挂牌顺序清偿债权并缴付复产金"));
        }
        let plant = self.credit_plant(borrower)?.clone();
        self.capture_estate_equity()?;
        let case = self.finance.private_credit.cases.get(borrower).ok_or_else(|| invalid("enterprise is not in administration"))?;
        if case.acquirer.as_deref() == Some(acquirer) { return Ok(()); }
        let site = &self.finance.private_credit.sites[borrower];
        let org = self.organization(acquirer).ok_or_else(|| invalid("unknown acquiring organization"))?;
        let peer = self.credit_plant(acquirer).is_ok_and(|p| p.recipe == plant.recipe);
        let creditor = self.finance.private_credit.creditor_of(acquirer, borrower);
        if borrower == acquirer || site.status != EnterpriseStatus::Administration || !peer && !creditor
            || self.removed_factory(acquirer)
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
        let inventory: i128 = plant.inputs.keys().map(|good| {
            let quantity = self.enterprises.opening_balance(&plant, good)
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
        if let Some(line) = self.enterprises.lines.get_mut(&plant.firm()) {
            line.project_salin_transfer(credit, self.economic_opening.industry_still_credit());
        }
        self.retire_estate_mandate(borrower, day);
        self.publish_liquidity_notices();
        self.report_firm(format!("acquire:{borrower}"), borrower, Some(acquirer), "易主",
            format!("接管手续已毕，现由{}承购厂产并接办生产。", self.org_label(acquirer)));
        Ok(())
    }
    // Underwriting is a real equity purchase by local proprietors. Using the
    // registered domestic institutions keeps this distinct from note issuers.
    pub(in crate::formal_bootstrap) fn capitalize_opening_banks(&mut self) -> io::Result<()> {
        let groups = self.eligible_domestic_banks();
        let mut subscriptions = BTreeMap::<String,Vec<(String,String,i64)>>::new();
        for (center,node) in &self.macro_economy.local {
            let Some(bank) = groups.get(&node.unit) else {continue};
            let wallets = self.ledger.household_wallets(center,0)?;
            let proprietor = wallets[3];
            let cash: i128 = wallets.iter().map(|w|i128::from(w.available)).sum();
            let amount = i128::from(proprietor.available / 3).min(cash / 20) as i64;
            if amount < 1_000 {continue;}
            let owner = self.ledger.opening_proprietor_owner(center)?;
            subscriptions.entry(bank.clone()).or_default().push((center.clone(),owner,amount));
        }
        for (bank,buyers) in subscriptions {
            self.register_commercial_bank(&bank,BankPolicy::default())?;
            for (center,owner,amount) in buyers {
                self.finance.private_credit.fund(&mut self.ledger,&format!("opening_equity:{center}"),
                    &bank,&owner,amount,0,false,false)?;
            }
        }
        Ok(())
    }

    fn eligible_domestic_banks(&self) -> BTreeMap<String,String> {
        let mut groups = BTreeMap::new();
        for org in self.organizations().filter(|o| o.kind == OrganizationKind::Conglomerate) {
            if !self.player_directs(&org.id) && !self.private_credit().banks.contains_key(&org.id) {
                groups.entry(org.unit.clone()).or_insert_with(|| org.id.clone());
            }
        }
        // A restricted or winding-down bank still serves this jurisdiction.
        // A closed estate retains its own account, claims and recoveries; its
        // identity stays excluded above, but it no longer holds a monopoly.
        for bank in self.private_credit().banks().filter(|b| b.status != BankStatus::Closed) {
            if let Some(org) = self.organization(&bank.organization) { groups.remove(&org.unit); }
        }
        groups
    }

    pub(super) fn capitalize_first_banks(&mut self, day: i64) -> io::Result<()> {
        let groups = self.eligible_domestic_banks();
        let mut closed_only = std::collections::BTreeSet::new();
        for bank in self.private_credit().banks().filter(|b| b.status == BankStatus::Closed) {
            if let Some(org) = self.organization(&bank.organization) { closed_only.insert(org.unit.clone()); }
        }
        for bank in self.private_credit().banks().filter(|b| b.status != BankStatus::Closed) {
            if let Some(org) = self.organization(&bank.organization) { closed_only.remove(&org.unit); }
        }
        if groups.is_empty() && closed_only.is_empty() { return Ok(()); }
        let busy = self.private_credit().unavailable_industrial_operators(day);
        let mut subscribers = BTreeMap::new();
        for (firm, plant) in &self.enterprise_opening.industry {
            if !groups.contains_key(&plant.polity) && !closed_only.contains(&plant.polity) { continue; }
            let id = plant.organization();
            if busy.contains(&id) || self.player_directs(&id) || self.private_credit().sites.contains_key(&id)
                || self.private_credit().banks.contains_key(&id) || self.enterprises.stopped.contains(firm)
                || self.enterprises.industry_restart_limits.contains_key(firm) {
                continue;
            }
            let Some(balance) = self.ledger.bond_investor(firm) else { continue };
            let earnings = self.ledger.operating_result(balance.account_id, day - 13);
            // Same cash and earnings ceilings as the AI consortium review.
            let capital = (balance.available / 8).min(earnings.clamp(0, 100_000) as i64 / 4);
            if capital >= 1_000 {
                // When the last domestic consortium licence has closed, a solvent
                // registered enterprise can subscribe from its industrial wallet
                // to a distinct new bank account. Never relabel the old estate.
                let bank = groups.get(&plant.polity).unwrap_or(&id);
                let Ok(org_id) = crate::formal_bootstrap::market_party::OrgId::new(bank.as_str()) else { continue };
                if self.ledger.default_account(bank).is_some_and(|a|
                    self.ledger.org_fund(&org_id).is_none_or(|fund| a.account_id != fund.account_id))
                    || self.private_credit().sites.contains_key(bank)
                    || self.organization(bank).is_none()
                    || !self.credit_private_owner(firm) || self.has_active_investor_loan(firm)
                    || self.private_credit().external_orders.contains_key(&format!("ai_subscription:{bank}"))
                    || self.private_credit().flows.get(&format!("private_credit:ai_subscription:{bank}"))
                        .is_some_and(|f| matches!(f.kind.as_str(), "bank_capital" | "bank_deposit" | "bank_rescue")) { continue; }
                let candidate = (capital, firm.clone(), bank.clone());
                let best = subscribers.entry(plant.polity.clone()).or_default();
                if candidate > *best { *best = candidate; }
            }
        }
        for (_, (capital, investor, bank)) in subscribers {
            self.finance.private_credit.register_subscribed_bank(&mut self.ledger, &bank, &investor, capital,
                self.clock.snapshot().total_minutes)?;
        }
        Ok(())
    }

    // Only a dividend charter with unambiguous paid-in equity can declare a cash
    // distribution. A rescue, parent title, live rediscount or acquired works
    // is not an instruction to pay the original subscribers.
    fn review_bank_dividends(&mut self, day: i64) -> io::Result<()> {
        use crate::{formal_bootstrap::market_party::OrgId, formal_ledger::{MAX_AMOUNT, PaymentLeg},
            formal_population::ethos::regional_review_slot, org_core::{Distribution, Owner, Status}};
        let date = self.clock.current_date();
        if date.day > 28 { return Ok(()); }
        let minute = self.clock.snapshot().total_minutes;
        let ids: Vec<_> = self.private_credit().banks().filter(|b| b.status == BankStatus::Operating
            && b.dividend_day < day && i64::from(regional_review_slot(&b.organization))+1 == i64::from(date.day))
            .map(|b| b.organization.clone()).collect();
        for id in ids {
            let b = &self.private_credit().banks[&id];
            let org_id = OrgId::new(&id)?;
            if self.player_directs(&id) || !self.org_registry.get(&org_id).is_ok_and(|org|
                org.charter().distribution == Distribution::Dividends && matches!(org.owner(),Owner::Independent)
                    && org.status() == Status::Active)
                || self.private_credit().operator_assets.get(&id).is_some_and(|assets| !assets.is_empty())
                || self.enterprises.equity.contains_key(&id)
                || self.private_credit().clearings.values().any(|c| c.unmatured_for(&id))
                || b.equity_returned != 0 || b.deposit_haircuts != 0 { continue; }
            let paid = i128::from(b.dividends_paid);
            let net = i128::from(b.interest_received) + i128::from(b.remittance_fees)
                - i128::from(b.principal_written_off) - i128::from(b.rediscount_charges)
                - self.ledger.settled_factory_bank_premiums(&b.account) - paid;
            if net <= 0 { continue; }
            let cash = b.balance(&self.ledger).ok_or_else(|| invalid("unknown dividend payer"))?;
            // Reserved deposits are already part of deposit_total; apply two
            // independent ceilings, not two charges on the same liability.
            let free = (i128::from(cash.cash) - i128::from(b.capital_paid) - i128::from(b.deposit_total())
                - i128::from(self.ledger.derived_deposits(&b.account)) - i128::from(b.policy.minimum_cash))
                .min(i128::from(cash.available));
            let amount = net.min(free).min(i128::from(MAX_AMOUNT)-paid);
            if amount <= 0 { continue; }
            let mut shares = BTreeMap::<String,i64>::new();
            let mut room = BTreeMap::new();
            for f in self.private_credit().flows.values().filter(|f| f.kind == "bank_capital" && f.to == b.account) {
                let Some(owner) = self.ledger.payment_party(&f.id,true) else { break };
                let title = self.estate_owner(owner);
                let Some(payee) = self.ledger.default_account(title) else { break };
                if (title == owner && payee.account_id != f.from) || self.ledger.is_corridor_bank(payee.account_id) { break; }
                room.insert(payee.account_id.to_owned(), MAX_AMOUNT - payee.cash);
                *shares.entry(payee.account_id.into()).or_default() += f.amount;
            }
            if shares.is_empty() || shares.len() > 60
                || shares.values().map(|n| i128::from(*n)).sum::<i128>() != i128::from(b.capital_paid) { continue; }
            let from = b.account.clone();
            let split = weighted_split(&shares, amount as i64);
            if split.iter().any(|(to,n)| *n > room[to]) { continue; }
            let batch = format!("bank-dividend:{}:{id}:{day}", id.len());
            let payments: Vec<_> = split.into_iter().filter(|(_,n)| *n>0)
                .map(|(to,n)| (format!("{batch}:{to}"),to,n)).collect();
            let legs: Vec<_> = payments.iter().map(|(ref_id,to,n)| PaymentLeg {id:ref_id,
                from:&from,to,amount:*n,kind:"dividend",reference:&id}).collect();
            self.ledger.batch_payment(&batch,&legs,minute,&BTreeMap::new())?;
            let bank = self.finance.private_credit.banks.get_mut(&id).unwrap();
            bank.dividends_paid += amount as i64;
            bank.dividend_day = day;
        }
        Ok(())
    }

    pub(crate) fn service_private_credit(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        if day <= self.finance.private_credit.settled_day { return Ok(()); }
        // A deposit is an asset, not spendable cash. Request funded withdrawal before
        // declaring an otherwise solvent depositor late on its enterprise debt.
        // A retrofit-only borrower may have no working-credit site yet.
        let defaults: Vec<_> = self.private_credit().retrofit_default_claims()
            .map(|c| (c.loan.borrower.clone(), c.loan.issue_id())).collect();
        for (org, issue) in defaults {
            if !self.ledger.has_default(&issue) { return Err(invalid("missing retrofit default receipt")); }
            let plant = self.credit_plant(&org)?.clone();
            self.register_financed_plant(&org, &plant);
        }
        let invoice_dues = self.factory_invoice_dues(day);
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
            let due = due + invoice_dues.get(&org).copied().unwrap_or_default();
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
        self.settle_time_drafts(day)?;
        self.rediscount_withdrawal_shortfalls(day)?;
        let banks: Vec<_> = self.finance.private_credit.banks.keys().cloned().collect();
        for bank in banks { self.finance.private_credit.settle_withdrawals(&mut self.ledger, &bank, day)?; }
        self.review_factory_defaults(day)?;
        let closed = self.finance.private_credit.sites.values().filter(|site|
            matches!(site.status, EnterpriseStatus::Administration | EnterpriseStatus::Liquidating
                | EnterpriseStatus::Closed)).map(|site| site.firm.as_str()).collect();
        if self.work.release_insolvent_jobs(&self.work_opening, &closed, &self.player) {
            self.travel.disable_commute();
        }
        self.service_funded_loans(day)?;
        self.publish_liquidity_notices();
        self.finance.private_credit.sweep_resolved_estates(&mut self.ledger, day)?;
        let cases: Vec<_> = self.finance.private_credit.cases.keys().cloned().collect();
        for borrower in cases {
            if self.finance.auctions.active.contains_key(&borrower) {
                self.settle_auction(&borrower, day)?;
                continue;
            }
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
                let credit = &self.finance.private_credit;
                let lenders: BTreeMap<_,_> = credit.loans.iter().filter(|(_,l)| l.order.borrower == borrower)
                    .map(|(id,l)| (id, &l.order.lender)).chain(credit.loan_carry.iter().filter_map(|(bank,c)|
                        c.borrowers.get(&borrower).map(|order| (order,bank)))).collect();
                let candidates: Vec<_> = self.enterprise_opening.industry.values()
                    .chain(self.enterprises.construction.registered_plants())
                    .chain(self.enterprises.workshops.values().filter(|_|pending_payer.is_some()).map(|w| &w.plant))
                    .filter(|p| p.recipe == plant.recipe)
                    .map(|p| p.organization()).chain(lenders.into_values().cloned())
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
                self.retire_estate_mandate(&borrower, day);
            }
        }
        // Repayments and resolutions must post before any fresh exposure.
        self.review_rolling_credit(day)?;
        self.review_bank_dividends(day)?;
        self.finance.private_credit.settled_day = day;
        self.publish_liquidity_notices();
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn reconcile_funded_banks(world: &InitialWorld) {
    let day = world.clock.current_day();
    let (cash, base) = world.ledger.cash_conservation();
    assert_eq!(cash - base, 0, "day {day}");
    for bank in world.private_credit().banks() {
        let mut expected = bank.capital_paid;
        for loan in world.private_credit().loans().filter(|l| l.order.lender == bank.organization) {
            expected += loan.paid_principal + loan.paid_interest - loan.order.principal;
        }
        let account = bank.balance(&world.ledger).unwrap();
        assert_eq!(expected, account.cash, "{} day {day}", bank.organization);
        assert_eq!(account.reserved, bank.reserve_commitment());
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
        reconcile_funded_banks(&world);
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
