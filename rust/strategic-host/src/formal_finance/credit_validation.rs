//! Native save integrity: financial balances are derived from actual ledger receipts.
use super::{private_credit::*, invalid, InitialWorld, MINUTES_PER_DAY};
use crate::{formal_bootstrap::economy_read::BankCreditReconciliation, formal_ledger::MAX_AMOUNT};
use std::{collections::{BTreeMap, BTreeSet}, io};

impl InitialWorld {
    /// Independent of the actual account balance: signed receipts and the current
    /// corridor debt book explain gross cash; deposits created by the ledger are
    /// liabilities only in the net reporting view. Never backsolve a missing leg.
    pub(in crate::formal_bootstrap) fn add_bank_credit_receipts(
        &self, bank: &CommercialBank, sheet: &mut BankCreditReconciliation,
    ) -> io::Result<()> {
        let credit = &self.finance.private_credit;
        let id = &bank.organization;
        credit.sea_bills.add_receipts(id, sheet);
        credit.clearing_archive.add_sheet(&bank.account,sheet);
        self.auctions().bank_auction_carry(&bank.account,sheet);
        sheet.remittance_fees += self.ledger.settled_family_bank_fees(&bank.account);
        sheet.other_settlements_net -= self.ledger.settled_factory_bank_premiums(&bank.account);
        sheet.other_settlements_net -= self.ledger.settled_bank_distributions(&bank.account).0;
        let balance = bank.balance(&self.ledger).ok_or_else(|| invalid("bank account missing"))?;
        sheet.loans.banks += 1;
        sheet.reserved_cash += i128::from(balance.reserved);
        sheet.derived_deposit_liability += i128::from(self.ledger.derived_deposits(&bank.account));
        // An old archive can contain an i128 cumulative principal. Reject an
        // unrepresentable total, rather than wrapping or changing a net receipt.
        let add_principal = |to: &mut i128, n: i128| -> io::Result<()> {
            *to = to.checked_add(n).ok_or_else(|| invalid("bank principal total exceeds fixed-point bounds"))?;
            Ok(())
        };
        if let Some(carry) = credit.loan_carry.get(id) {
            // Compacted ordinary loans settled principal in full before eviction.
            add_principal(&mut sheet.loans.principal_issued, carry.principal)?;
            add_principal(&mut sheet.loans.principal_repaid, carry.principal)?;
            sheet.loans.interest_received += i128::from(carry.interest);
        }
        for f in credit.flows.values() {
            let signed = (i128::from(f.to == bank.account) - i128::from(f.from == bank.account))
                * i128::from(f.amount);
            if signed == 0 { continue; }
            match f.kind.as_str() {
                "bank_capital" | "bank_rescue" => sheet.loans.capital_paid += signed,
                "bank_deposit" | "bank_withdrawal" | "bank_liquidation" => sheet.customer_deposits_net += signed,
                "bank_equity_return" => sheet.equity_returned -= signed,
                "fx_fee" => sheet.remittance_fees += signed,
                "asset_trade" if f.id.starts_with("private_credit:specie:") => sheet.specie_counter_net += signed,
                "loan_issue" | "loan_repayment" => {
                    if f.kind == "loan_issue" { add_principal(&mut sheet.loans.principal_issued, -signed)?; }
                    else { add_principal(&mut sheet.loans.principal_repaid, signed)?; }
                    if f.institution_receipt() {
                        sheet.discounted_bill_principal_net -= signed;
                    } else if credit.retrofits.contains_key(&f.reference) {
                        sheet.retrofit_principal_net -= signed;
                    }
                }
                "private_loan_interest" | "bill_discount_interest" => {
                    sheet.loans.interest_received += signed;
                    if f.kind == "bill_discount_interest" { sheet.discounted_bill_interest += signed; }
                }
                _ => sheet.other_settlements_net += signed,
            }
        }
        let mut coupons = i128::from(bank.closed_corridor_coupons);
        for subscription in self.finance.bonds.values().filter(|s| &s.order.investor == id) {
            let order = &subscription.order;
            let debt = self.finance.debts.get(&format!("bond:{}", order.id))
                .ok_or_else(|| invalid("承销债券缺少还款账。"))?;
            if debt.creditor_account != bank.account { continue; }
            if !self.finance.works.values().chain(self.finance.displaced_works.iter().map(|r| &r.work))
                .any(|w| w.subscribed.get(&order.id) == Some(id)
                && w.government == order.government) {
                return Err(invalid("线路承销没有对应的工程。"));
            }
            coupons += i128::from(debt.paid.interest);
            sheet.corridor_principal_outstanding += i128::from(order.principal) - i128::from(debt.paid.principal);
        }
        sheet.corridor_interest += coupons;
        sheet.loans.interest_received += coupons;
        Ok(())
    }

    // The historical book stores the original borrower, not today's operator/heir.
    // Its two borrower classes have disjoint, authoritative registrations. A
    // paid personal facility need not still own the collateral or be alive.
    fn valid_carried_borrower(&self, borrower: &str, order: &str) -> bool {
        if !super::local_id(order) || order.len() > 160 { return false; }
        if let Some(site) = self.finance.private_credit.sites.get(borrower) {
            return self.organization(borrower).and_then(|org| org.account.as_deref()).is_some_and(|account|
                self.ledger.default_account(&site.firm).is_some_and(|a| a.account_id == account));
        }
        let Some(person) = borrower.strip_prefix("person:").filter(|s| !s.is_empty()) else { return false; };
        self.identities.contains_key(borrower)
            && order.strip_prefix("personal_").is_some_and(|id| id.len() <= 128 && super::local_id(id))
            && self.ledger.default_account(borrower).is_some_and(|a| a.account_id.strip_prefix("account:personal:") == Some(person))
    }

    pub(crate) fn validate_private_credit(&self) -> io::Result<()> {
        let credit = &self.finance.private_credit;
        let day = self.clock.current_day();
        let minute = self.clock.snapshot().total_minutes;
        if credit.banks.values().any(|b| {
            [b.capital_paid, b.interest_received, b.remittance_fees, b.principal_written_off, b.deposit_haircuts, b.equity_returned].iter().any(|n| !(0..=MAX_AMOUNT).contains(n))
                || b.deposits.values().chain(b.deposit_haircut_claims.values()).any(|n| !(0..=MAX_AMOUNT).contains(n))
                || b.deposits.values().map(|n| i128::from(*n)).sum::<i128>() > i128::from(MAX_AMOUNT)
                || b.deposit_haircut_claims.values().map(|n| i128::from(*n)).sum::<i128>() != i128::from(b.deposit_haircuts)
        }) { return Err(invalid("bank liabilities exceed fixed-point bounds")); }
        let bank_owners: BTreeSet<_> = self.ledger.private_bank_owners().collect();
        if bank_owners.len() != credit.banks.len() || credit.banks.values().any(|b| !bank_owners.contains(b.owner().as_str())) {
            return Err(invalid("commercial bank accounts differ from their registered institutions"));
        }
        if !(0..=day).contains(&credit.insolvency_review_day)
            || credit.settled_day != day && !(credit.settled_day == 0 && credit.banks.is_empty() && credit.loans.is_empty() && credit.flows.is_empty()) {
            return Err(invalid("private credit day does not match the native clock"));
        }
        if credit.site_carry.iter().any(|(id,c)| !credit.sites.contains_key(id) ||
            !(0..=MAX_AMOUNT).contains(&c.batches) || !(0..=1000).contains(&c.capacity)
            || c.takeover_peak.is_some_and(|peak| !(1..=credit.sites[id].peak_capacity).contains(&peak))
            || !(0..=MAX_AMOUNT).contains(&c.equipment) || c.used.values().chain(c.purchased.values()).any(|n| !(1..=MAX_AMOUNT).contains(n)))
            || credit.loan_carry.iter().any(|(id,c)| !credit.banks.contains_key(id) || c.principal <= 0
                || !(0..=MAX_AMOUNT).contains(&c.interest) || c.borrowers.is_empty()
                || c.borrowers.iter().any(|(borrower, order)| !self.valid_carried_borrower(borrower, order))) {
            return Err(invalid("invalid private credit carry"));
        }
        let receipts: BTreeSet<_> = self.ledger.private_credit_receipts().map(|(id, ..)| id).collect();
        if receipts.len() != credit.flows.len() || credit.flows.iter().any(|(id, flow)| {
            id != &flow.id || !receipts.contains(id.as_str()) || !(0..=minute).contains(&flow.minute)
                || self.ledger.payment_minute(id) != Some(flow.minute)
                || !self.ledger.has_payment(id, &flow.from, &flow.to, flow.amount, &flow.kind, &flow.reference)
        }) { return Err(invalid("missing, orphaned or inconsistent private finance receipt")); }
        let external_receipts: BTreeSet<_> = credit.external_orders.values().collect();
        if external_receipts.len() != credit.external_orders.len()
            || external_receipts.len() != credit.flows.values().filter(|flow| flow.external_order).count()
            || credit.external_orders.iter().any(|(order, id)| {
                let base = format!("private_credit:external:{order}");
                let valid_id = id == &base || id.strip_prefix(base.as_str()).and_then(|suffix| suffix.strip_prefix(':'))
                    .is_some_and(|suffix| suffix.parse::<u64>().is_ok_and(|sequence| sequence > 0));
                !valid_id || credit.flows.get(id).is_none_or(|flow| !flow.external_order)
            }) {
            return Err(invalid("external private finance orders differ from their receipts"));
        }
        self.validate_institution_clearing()?;
        self.validate_auction_archive()?;
        self.validate_sea_bills()?;
        for flow in credit.flows.values() {
            if !self.auctions().pin_auction_flow(&flow.id) { continue; } // Signed archive columns checked by validate_auctions.
            if flow.external_order && (!flow.id.starts_with("private_credit:external:")
                || !matches!(flow.kind.as_str(), "bank_capital" | "bank_deposit" | "bank_rescue")) {
                return Err(invalid("invalid external private finance order receipt"));
            }
            if flow.id.starts_with("private_credit:claim:") && self.auctions().claims()
                .any(|(key,c)| *key==flow.reference && c.kind.payment()==flow.kind) {continue}
            if flow.institution_receipt() { continue; } // Checked against its exact signed terms above.
            let linked = match flow.kind.as_str() {
                "loan_issue" | "loan_repayment" | "private_loan_interest" => credit.loans.contains_key(&flow.reference)
                    || credit.retrofits.contains_key(&flow.reference),
                "bank_capital" | "bank_deposit" | "bank_withdrawal" | "bank_liquidation" | "bank_rescue" | "bank_equity_return" => credit.banks.contains_key(&flow.reference),
                "capital_equipment" => credit.investments.contains_key(&flow.reference),
                "goods" => credit.investments.contains_key(&flow.reference) || credit.cases.contains_key(&flow.reference) || self.auctions().archived(&flow.reference),
                "asset_trade" if flow.id.starts_with("private_credit:specie:") => {
                    let counter = crate::formal_ledger::Ledger::market_account_id("market:specie_exchange");
                    credit.banks.get(&flow.reference).is_some_and(|bank|
                        (flow.from == bank.account && flow.to == counter)
                        || (flow.to == bank.account && flow.from == counter))
                }
                "asset_trade" | "estate_equity_return" => credit.cases.contains_key(&flow.reference) || self.auctions().archived(&flow.reference),
                "equity_issue" => flow.id.starts_with("private_credit:restart:") && self.auctions().archived(&flow.reference),
                _ => false,
            };
            if !linked { return Err(invalid("private financial receipt has no contract or asset event")); }
        }
        for (id, bank) in &credit.banks {
            if id != &bank.organization || self.organization(id).is_none()
                || !(2_000..=10_000).contains(&bank.policy.reserve_bp) || !(1..=2_500).contains(&bank.policy.single_borrower_bp)
                || !(1..=MAX_AMOUNT).contains(&bank.policy.minimum_cash)
                || bank.deposits.values().any(|n| !(0..=MAX_AMOUNT).contains(n)) {
                return Err(invalid("invalid saved commercial bank"));
            }
            let cash = bank.balance(&self.ledger).ok_or_else(|| invalid("bank account missing"))?;
            let inflow = |kind: &str| -> i128 { credit.clearing_archive.incoming(&bank.account,kind) + credit.flows.values().filter(|f| f.to == bank.account && f.kind == kind).map(|f| i128::from(f.amount)).sum::<i128>() };
            let outflow = |kind: &str| -> i128 { credit.flows.values().filter(|f| f.from == bank.account && f.kind == kind).map(|f| i128::from(f.amount)).sum() };
            let loss: i128 = credit.loans.values().filter(|l| l.order.lender == *id).map(|l| i128::from(l.written_off))
                .chain(credit.retrofit_loans().filter(|l| l.lender == *id).map(|l| i128::from(l.written_off()))).sum();
            let expected_reserve = if bank.status == BankStatus::Closed { 0 } else { bank.reserve_commitment().min(cash.cash) };
            let interest = credit.loan_carry.get(id).map_or(0, |c| i128::from(c.interest));
            let mut sheet = BankCreditReconciliation::default();
            self.add_bank_credit_receipts(bank, &mut sheet)?;
            let coupons = sheet.corridor_interest;
            let (distributed, last_distribution_minute) = self.ledger.settled_bank_distributions(&bank.account);
            if distributed != i128::from(bank.dividends_paid) || !(0..=MAX_AMOUNT).contains(&bank.dividends_paid)
                || last_distribution_minute / MINUTES_PER_DAY != bank.dividend_day {
                return Err(invalid("bank dividends differ from settled receipts"));
            }
            if !(0..=MAX_AMOUNT).contains(&bank.corridor_face) || sheet.corridor_principal_outstanding!=i128::from(bank.corridor_face) || !(0..=MAX_AMOUNT).contains(&bank.closed_corridor_coupons)
                || sheet.calculated_balance() + sheet.derived_deposit_liability != i128::from(cash.cash) || cash.reserved != expected_reserve
                || i128::from(bank.capital_paid) != inflow("bank_capital") + inflow("bank_rescue")
                || i128::from(bank.interest_received) != i128::from(credit.sea_bills.income(id)) + interest + coupons + inflow("private_loan_interest") + inflow("bill_discount_interest")
                || i128::from(bank.remittance_fees) != inflow("fx_fee") + self.ledger.settled_family_bank_fees(&bank.account)
                || i128::from(bank.principal_written_off) != loss + i128::from(credit.sea_bills.loss(id))
                || i128::from(bank.equity_returned) != outflow("bank_equity_return")
                || i128::from(bank.deposit_total()) + i128::from(bank.deposit_haircuts)
                    != inflow("bank_deposit") - outflow("bank_withdrawal") - outflow("bank_liquidation")
                || bank.withdrawal_requests.iter().any(|(owner, n)| *n <= 0 || *n > bank.deposits.get(owner).copied().unwrap_or(0)) {
                return Err(invalid("bank equity, deposits, reserve or losses differ from ledger"));
            }
            let (portfolio, late) = credit.portfolio(id);
            let expected = if bank.capital() < 0 { BankStatus::Insolvent }
                else if cash.cash < bank.reserve_commitment() { BankStatus::LiquidityCrisis }
                else if portfolio > 0 && late * 10_000 > portfolio * 2_500 { BankStatus::CreditRestricted }
                else { BankStatus::Operating };
            let unfunded_license = bank.capital_paid == 0 && cash.cash == 0 && bank.deposit_total() == 0 && portfolio == 0;
            if !unfunded_license && !matches!(bank.status, BankStatus::Closed | BankStatus::WindingDown) && bank.status != expected
                // Closed banks can still receive deferred retrofit collections.
                // The ordinary portfolio must have run off before closure.
                || bank.status == BankStatus::Closed && credit.loans().any(|l| l.order.lender == *id && !l.closed && l.remaining_principal != 0) {
                return Err(invalid("bank crisis state conflicts with its balance sheet"));
            }
            for (owner, &claim) in bank.deposits.iter().chain(bank.deposit_haircut_claims.iter()) {
                let account = self.ledger.default_account(owner).ok_or_else(|| invalid("unknown depositor account"))?.account_id;
                let net: i128 = credit.flows.values().filter(|f| f.reference == *id).map(|f| {
                    if f.from == account && f.kind == "bank_deposit" { i128::from(f.amount) }
                    else if f.to == account && matches!(f.kind.as_str(), "bank_withdrawal" | "bank_liquidation") { -i128::from(f.amount) }
                    else { 0 }
                }).sum();
                if i128::from(claim) != net { return Err(invalid("depositor liability is not backed by its payment history")); }
            }
        }
        for (id, loan) in &credit.loans {
            let o = &loan.order;
            let bank = credit.banks.get(&o.lender).ok_or_else(|| invalid("loan lender missing"))?;
            if loan.personal.is_some() {
                self.validate_personal_loan(loan)?;
            } else {
                let site = credit.sites.get(&o.borrower).ok_or_else(|| invalid("loan collateral missing"))?;
                if loan.collateral_coverage_bp < 10_000
                    || self.organization(&site.organization).and_then(|org| org.account.as_deref()) != Some(loan.borrower_account.as_str()) {
                    return Err(invalid("invalid enterprise collateral or borrower account"));
                }
            }
            if id != &o.id || !(1..=MAX_AMOUNT/4).contains(&o.principal) || !(1..=3_000).contains(&o.annual_rate_bp)
                || !(1..=90).contains(&o.period_days) || !(1..=120).contains(&o.periods)
                || i64::from(o.period_days) * i64::from(o.periods) > 3_650
                || !(0..=day).contains(&loan.issued_day) || loan.issued_minute / MINUTES_PER_DAY != loan.issued_day
                || !(0..=minute).contains(&loan.issued_minute) || loan.maturity_day != loan.issued_day + i64::from(o.period_days) * i64::from(o.periods)
                || !(loan.issued_day..=day).contains(&loan.last_accrual_day)
                || [loan.remaining_principal, loan.paid_principal, loan.paid_interest, loan.written_off, loan.accrued_interest].iter().any(|n| !(0..=MAX_AMOUNT).contains(n))
                || loan.remaining_principal + loan.paid_principal + loan.written_off != o.principal
                || loan.paid_interest > loan.accrued_interest || !(0..3_650_000).contains(&loan.interest_remainder)
                || loan.first_overdue_day.is_some_and(|d| d <= loan.issued_day || d > day)
                || loan.closed && loan.remaining_principal != 0
                || !matches!(loan.credit_rating, 600 | 800) {
                return Err(invalid("invalid funded loan schedule or principal"));
            }
            let issue = credit.flows.get(&format!("private_credit:issue:{id}")).ok_or_else(|| invalid("loan lacks a funded issue"))?;
            if issue.from != bank.account || issue.to != loan.borrower_account || issue.amount != o.principal
                || issue.kind != "loan_issue" || issue.reference != *id || issue.minute != loan.issued_minute {
                return Err(invalid("loan issue differs from its contract"));
            }
            let paid = |kind: &str| -> i128 { credit.flows.values().filter(|f| f.funded_loan_ref() == Some(id.as_str()) && f.kind == kind
                && f.to == bank.account && (f.from == loan.borrower_account
                    || loan.personal.is_some() && f.id == format!("private_credit:payoff:{kind}:{id}")
                        && self.ledger.payment_party(&f.id, true).is_some_and(|payer|
                            self.estates.entitled_at(&o.borrower, payer, f.minute)
                                && self.ledger.default_account(payer).is_some_and(|a| a.account_id == f.from))))
                .map(|f| i128::from(f.amount)).sum() };
            if paid("loan_repayment") != i128::from(loan.paid_principal) || paid("private_loan_interest") != i128::from(loan.paid_interest)
                || loan.written_off > 0 && !credit.cases.contains_key(&o.borrower) && !self.auctions().archived_loan(id) {
                return Err(invalid("loan payments or writeoffs lack matching receipts or insolvency"));
            }
            // Replay daily declining-balance interest, independently of saved accrual counters.
            let mut principal = o.principal;
            let mut accrued: i128 = 0;
            let mut paid_by_day = BTreeMap::<i64, i64>::new();
            for f in credit.flows.values().filter(|f| f.funded_loan_ref() == Some(id.as_str()) && f.kind == "loan_repayment") {
                *paid_by_day.entry(f.minute / MINUTES_PER_DAY).or_default() += f.amount;
            }
            for d in loan.issued_day + 1..=loan.last_accrual_day {
                accrued += i128::from(principal) * i128::from(o.annual_rate_bp);
                principal -= paid_by_day.get(&d).copied().unwrap_or(0);
            }
            if accrued / 3_650_000 != i128::from(loan.accrued_interest) || accrued % 3_650_000 != i128::from(loan.interest_remainder) {
                return Err(invalid("saved loan interest differs from daily accrual"));
            }
        }
        self.validate_auctions()?;
        self.validate_retrofits()?;
        self.validate_credit_assets()?;
        self.validate_credit_resolution()
    }
    fn validate_credit_assets(&self) -> io::Result<()> {
        let credit = &self.finance.private_credit;
        let day = self.clock.current_day();
        if credit.sites.values().any(|s| !(0..=MAX_AMOUNT).contains(&s.equipment_value)
            || s.purchased_materials_milli.values().chain(s.prepaid_materials_milli.values()).chain(s.disposed_materials_milli.values())
                .any(|n| !(0..=MAX_AMOUNT).contains(n)))
            || credit.investments.values().any(|i| !(1..=MAX_AMOUNT).contains(&i.amount)
                || !(1..=MAX_AMOUNT).contains(&i.unit_price) || !(1..=1_000_000_000).contains(&i.quantity_milli)) {
            return Err(invalid("private asset record exceeds numeric bounds"));
        }
        for (id, site) in &credit.sites {
            let plant = self.funded_site_base(&site.firm).ok_or_else(|| invalid("unknown financed plant"))?;
            let operator = self.organization(&site.operator).ok_or_else(|| invalid("unknown asset operator"))?;
            let investments: Vec<_> = credit.investments.values().filter(|i| i.organization == *id).collect();
            let prior = credit.site_carry.get(id);
            let line = self.enterprises.lines.get(&site.firm);
            let mut offcut = prior.is_some_and(|c| c.rubber_offcut);
            if offcut && (!plant.half_rubber || prior.is_none_or(|c|
                c.batches <= 0 || c.used.get("natural_rubber").copied().unwrap_or(0) <= 0)) {
                return Err(invalid("unbacked archived rubber offcut"));
            }
            if plant.half_rubber || site.rubber_offcut || offcut {
                let mut last = site.enrolled_day;
                for p in credit.production.iter().filter(|p| p.organization == *id) {
                    if !plant.half_rubber || p.day <= last { return Err(invalid("invalid rubber issue order")); }
                    last = p.day;
                    let original = line.is_some_and(|l| !l.state.contracts()
                        .any(|job| job.started_minute / MINUTES_PER_DAY < p.day));
                    if original {
                        let issued = p.prepaid_used.get("natural_rubber").copied().unwrap_or(0);
                        let left = i128::from(issued) * 2 + i128::from(offcut) - i128::from(p.batches);
                        if left > 1 || p.rubber_offcut != (left == 1) {
                            return Err(invalid("rubber issue exceeds paid shift"));
                        }
                    } else if offcut != p.rubber_offcut {
                        return Err(invalid("retired machine rubber changed"));
                    }
                    offcut = p.rubber_offcut;
                }
                if offcut != site.rubber_offcut { return Err(invalid("unmatched rubber balance")); }
            }
            if plant.namdang_site() && site.peak_capacity > 1 {
                return Err(invalid("credit exceeds the Namdang working"));
            }
            if plant.assam_site() && site.peak_capacity > 1
                && line.is_none_or(|l| l.plant.assam_original()) {
                return Err(invalid("expanded Margherita still lacks replacement equipment"));
            }
            let workers = |capacity: i64| line.map_or_else(|| capacity * plant.workers_per_batch,
                |l| l.staff_ceiling(capacity));
            let mut materials: BTreeSet<_> = plant.inputs.keys().collect();
            if let Some(line) = line {
                materials.extend(line.installed().flat_map(|m| m.inputs_milli.keys()));
            }
            let capacity = plant.daily_capacity + prior.map_or(0, |c| c.capacity) + investments.iter().filter(|i| i.expansion).map(|i| i.quantity_milli/1000).sum::<i64>();
            let equipment = plant.daily_capacity * 10_000 + prior.map_or(0, |c| c.equipment) + investments.iter().filter(|i| i.expansion).map(|i| i.amount).sum::<i64>();
            if id != &plant.organization() || site.site != plant.site() || site.peak_capacity != capacity || site.equipment_value != equipment
                || !(0..=1_000).contains(&site.daily_capacity) || site.daily_capacity > site.peak_capacity
                || !(0..=day).contains(&site.enrolled_day) || site.baseline_batches < 0 || site.retained_workers_bp > 10_000
                || operator.account.as_deref() != Some(site.settlement_account.as_str())
                || site.employed < 0 || site.employed > workers(site.daily_capacity)
                || site.staffed_positions < 0 || site.staffed_positions > workers(site.peak_capacity)
                || site.purchased_materials_milli.keys().chain(site.prepaid_materials_milli.keys()).chain(site.disposed_materials_milli.keys()).any(|g| !materials.contains(g)) {
                return Err(invalid("invalid financed site identity, assets, operator or workers"));
            }
            let produced: i64 = credit.production.iter().filter(|p| p.organization == *id).map(|p| p.batches).sum();
            let total = self.enterprises.industry_batches.as_ref().and_then(|b| b.get(&site.firm)).copied().unwrap_or(0);
            if total != site.baseline_batches + prior.map_or(0, |c| c.batches) + produced { return Err(invalid("financed production differs from enterprise batch ledger")); }
            for good in materials {
                let bought: i64 = investments.iter().filter(|i| !i.expansion && i.commodity == *good).map(|i| i.quantity_milli).sum();
                let used: i64 = credit.production.iter().filter(|p| p.organization == *id).map(|p| p.prepaid_used.get(good).copied().unwrap_or(0)).sum();
                let used = used + self.auctions().historical_prepaid(id,good) + self.auctions().sold.iter().filter(|(_,c)| c.organization==*id)
                    .map(|(l,_)|l.prepaid.get(good).copied().unwrap_or_default()).sum::<i64>();
                let prepaid = site.prepaid_materials_milli.get(good).copied().unwrap_or(0);
                let sold = site.disposed_materials_milli.get(good).copied().unwrap_or(0);
                let bought = bought + prior.and_then(|c| c.purchased.get(good)).copied().unwrap_or(0);
                let used = used + prior.and_then(|c| c.used.get(good)).copied().unwrap_or(0);
                if bought != site.purchased_materials_milli.get(good).copied().unwrap_or(0) || prepaid != bought - used || prepaid < 0
                    || sold < 0 || sold > self.enterprises.opening_balance(&plant, good) + prepaid {
                    return Err(invalid("financed material ownership is inconsistent"));
                }
            }
            let case = credit.cases.get(id);
            match site.status {
                EnterpriseStatus::Operating if case.is_none() && !site.original_equity_extinguished && site.operator == *id
                    && site.daily_capacity == site.peak_capacity && site.retained_workers_bp == 10_000 => (),
                EnterpriseStatus::Administration if case.is_some() && !site.original_equity_extinguished && site.employed == 0 => (),
                EnterpriseStatus::Acquired if case.is_some_and(|c| c.acquirer.as_deref() == Some(site.operator.as_str()))
                    && site.original_equity_extinguished && site.retained_workers_bp == 6_000
                    && site.daily_capacity == {
                        let old = prior.and_then(|c| c.takeover_peak).unwrap_or(site.peak_capacity);
                        (old * 7 / 10).max(1) + (site.peak_capacity - old)
                    } => (),
                EnterpriseStatus::Liquidating | EnterpriseStatus::Closed if case.is_some()
                    && (site.status != EnterpriseStatus::Closed || site.original_equity_extinguished)
                    && site.daily_capacity == 0 && site.employed == 0 && self.enterprises.stopped.contains(&site.firm) => (),
                _ => return Err(invalid("enterprise insolvency state is inconsistent")),
            }
        }
        let mut produced_days = BTreeSet::new();
        for p in &credit.production {
            let site = credit.sites.get(&p.organization).ok_or_else(|| invalid("unknown production owner"))?;
            let plant = self.funded_site_base(&site.firm).ok_or_else(|| invalid("unknown financed facility"))?;
            let method = self.enterprises.lines.get(&site.firm).map(|line|
                line.method_on(p.day).ok_or_else(|| invalid("production during retrofit"))).transpose()?;
            let shifts = method.map_or(1, |m| i64::from(m.batches_per_day));
            let posts = || match (self.enterprises.lines.get(&site.firm), method) {
                (Some(line), Some(m)) if plant.historical_staff_site() || plant.clichy_meter() => {
                    // A controlled resale resets takeover_peak. The original transfer
                    // and latest restart are dated, but the intermediate split is lost.
                    let after_transfer = credit.cases.get(&p.organization).and_then(|c| c.resolved_day)
                        .is_some_and(|day| p.day > day);
                    let before_resale = self.auctions().last_sale(&site.firm)
                        .and_then(|lot| lot.sale.as_ref()).is_some_and(|sale| p.day <= sale.day);
                    if after_transfer && before_resale {
                        p.batches * m.batch(plant.batch_scale()).crew()
                    } else {
                        line.salin_credit_posts(p.day, p.batches, m)
                    }
                },
                _ => p.batches * method.map_or(plant.workers_per_batch, |m| m.crew()),
            };
            let input = |g: &String| method.map_or_else(|| plant.inputs.get(g).copied(),
                |m| m.inputs_milli.get(g).copied().map(i64::from));
            if p.rubber_offcut && !plant.half_rubber
                || !produced_days.insert((&p.organization, p.day)) || !(site.enrolled_day + 1..=day).contains(&p.day)
                || !(1..=site.peak_capacity * shifts).contains(&p.batches) || p.workers <= 0 || p.workers > posts()
                || p.prepaid_used.iter().any(|(g, n)| *n <= 0 || input(g).is_none_or(|q| *n > p.batches * q)) {
                return Err(invalid("invalid credited production record"));
            }
        }
        for (id, i) in &credit.investments {
            let site = credit.sites.get(&i.organization).ok_or_else(|| invalid("unknown investment owner"))?;
            let plant = self.funded_site_base(&site.firm).ok_or_else(|| invalid("unknown financed facility"))?;
            let scale = i128::from(crate::formal_macro::PRICE_SCALE);
            let price = i.unit_price_ticks.map_or(i128::from(i.unit_price) * scale, i128::from);
            let rounded_price = (price + scale / 2) / scale;
            let denominator = 1000 * scale;
            if id != &i.id || !(1..=1_000_000_000).contains(&i.quantity_milli)
                || i.unit_price <= 0 || price < scale || rounded_price != i128::from(i.unit_price)
                || i.expansion && (i.commodity != "machinery" || i.quantity_milli % 1000 != 0)
                || !i.expansion && !plant.inputs.contains_key(&i.commodity)
                    && !self.enterprises.lines.get(&site.firm).is_some_and(|l|
                        l.installed().any(|m| m.inputs_milli.contains_key(&i.commodity)))
                || !(site.enrolled_day * MINUTES_PER_DAY..=self.clock.snapshot().total_minutes).contains(&i.minute)
                || i128::from(i.amount) != (i128::from(i.quantity_milli) * price + denominator - 1) / denominator {
                return Err(invalid("invalid investment asset record"));
            }
            if id.starts_with("equipment-import:") {
                if !i.expansion || i.quantity_milli != 1000 || !self.equipment_installation_matches(id,&i.organization,i.amount,i.minute) {
                    return Err(invalid("investment has no delivered company-owned machine"));
                }
                continue;
            }
            let flow = credit.flows.get(&format!("private_credit:investment:{id}")).ok_or_else(|| invalid("investment has no payment"))?;
            let market = &self.macro_economy.markets()[&plant.polity].id;
            let acquisition = credit.flows.get(&format!("private_credit:acquire:{}", i.organization));
            let previous_payer = flow.from == plant.account() && acquisition.is_none_or(|f| i.minute <= f.minute);
            let new_payer = acquisition.is_some_and(|f| i.minute >= f.minute && f.from == flow.from
                && f.reference == i.organization && f.kind == "asset_trade" && f.to == plant.account())
                && credit.cases.get(&i.organization).is_some_and(|c| c.acquirer.as_deref() == Some(site.operator.as_str()));
            if flow.amount != i.amount || flow.minute != i.minute || !(previous_payer || new_payer)
                || flow.to != format!("account:market_receipts:{market}")
                || flow.kind != if i.expansion { "capital_equipment" } else { "goods" } {
                return Err(invalid("investment was not purchased from its registered market"));
            }
        }
        for (id, case) in &credit.cases {
            if !credit.sites.contains_key(id) || id != &case.organization || !(1..=day).contains(&case.opened_day)
                || case.resolved_day.is_some_and(|d| d < case.opened_day || d > day)
                || case.principal_written_off != credit.loans.values().filter(|l| l.order.borrower == *id && !self.auctions().archived_loan(&l.order.id)).map(|l| l.written_off)
                    .chain(credit.retrofit_loans().filter(|l| l.borrower == *id && l.estate_day == Some(case.opened_day)).map(|l| l.written_off())).sum::<i64>() {
                return Err(invalid("invalid insolvency case"));
            }
            if [case.workers_at_filing, case.workers_retained, case.workers_released].iter().any(|n| !(0..=1_000_000_000).contains(n))
                || case.acquirer.is_some() && (case.workers_retained != (case.workers_at_filing - case.controlled_workers_released) * 6 / 10
                    || case.workers_released + case.workers_retained != case.workers_at_filing)
                || credit.sites[id].liquidation_estate.is_none()
                    && matches!(credit.sites[id].status, EnterpriseStatus::Liquidating | EnterpriseStatus::Closed)
                    && (case.workers_retained != 0 || case.workers_released != case.workers_at_filing) {
                return Err(invalid("insolvency workforce release is inconsistent"));
            }
            let proceeds: i128 = credit.flows.values().filter(|f| f.reference == *id && f.minute / MINUTES_PER_DAY >= case.opened_day
                && (f.id.starts_with("private_credit:inventory:") || f.id.starts_with("private_credit:equipment:")
                    || f.id == format!("private_credit:acquire:{id}")))
                .map(|f| i128::from(f.amount)).sum();
            let recovered: i128 = credit.flows.values().filter(|f| f.id.starts_with("private_credit:recovery:")
                && f.minute / MINUTES_PER_DAY >= case.opened_day && (credit.loans.get(&f.reference).is_some_and(|l| l.order.borrower == *id)
                    || credit.retrofits.get(&f.reference).is_some_and(|l| l.borrower == *id && l.estate_day == Some(case.opened_day)))).map(|f| i128::from(f.amount)).sum();
            if proceeds != i128::from(case.proceeds) || recovered != i128::from(case.principal_recovered) {
                return Err(invalid("insolvency proceeds differ from funded receipts"));
            }
            if let Some(acquirer) = &case.acquirer {
                let flow = credit.flows.get(&format!("private_credit:acquire:{id}")).ok_or_else(|| invalid("acquisition lacks payment"))?;
                let paid_day = flow.minute / MINUTES_PER_DAY;
                if self.organization(acquirer).and_then(|org| org.account.as_deref()) != Some(flow.from.as_str())
                    || self.organization(id).and_then(|org| org.account.as_deref()) != Some(flow.to.as_str())
                    || paid_day < case.opened_day
                    || case.resolved_day.is_none_or(|resolved| paid_day > resolved) {
                    return Err(invalid("acquisition ownership differs from its paid transfer"));
                }
            }
        }
        Ok(())
    }
}
