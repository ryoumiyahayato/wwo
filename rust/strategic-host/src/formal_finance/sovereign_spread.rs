//! Price new issues from settled fiscal flows. Signed coupons remain immutable.
use super::*;
use crate::formal_bootstrap::organization_diplomacy::{Conflict, DiplomaticAction};

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CustomsPledge {
    creditor: String,
    pub(super) bond: String,
    share_bp: u16,
    decision: String,
    sequence: u64,
    minute: i64,
    #[serde(default)] pub(super) held: i64,
}

impl InitialWorld {
    // Annual spread, scaled to the actual contractual coupon period. A day-zero
    // empty revenue window isn't invented income; the first funded loan adds exposure.
    pub(in crate::formal_bootstrap) fn sovereign_coupon(&self, government: &str, principal: i64,
        period_days: u32, base_bp: u16) -> u16 {
        let since = self.clock.snapshot().total_minutes - 28 * MINUTES_PER_DAY;
        let carry = self.ledger.carried_fiscal(government, since);
        let (mut taxes, mut spending) = (i128::from(carry.income), i128::from(carry.expense));
        for r in self.ledger.personal_receipts(government).take_while(|r| r.minute > since) {
            if r.incoming && matches!(r.kind, "import_duty" | "market_levy") { taxes += i128::from(r.amount); }
            if !r.incoming { spending += i128::from(r.amount); }
        }
        let cash = self.ledger.default_account(government).map_or(0, |a| i128::from(a.available));
        let face = self.government_bonds(government).fold(i128::from(principal), |sum, b|
            sum + i128::from(b.principal - self.bond_payments(&b.id).map_or(0, |p| p.principal)));
        let leverage = (face * 200 / (13 * taxes).max(1)).min(1200);
        let gap = ((spending - taxes - cash).max(0) * 400 / spending.max(1)).min(400);
        let defaults = self.fiscal_standing(government).map_or(0, |r| i128::from(10_000-r.credit_bp)/5);
        let extra = ((leverage + gap + defaults) * i128::from(period_days) + 364) / 365;
        (i128::from(base_bp) + extra).min(10_000) as u16
    }

    pub(super) fn foreign_subscription_suspended(&self, debtor: &str) -> bool {
        self.finance.debts.values().any(|d| d.government == debtor && d.defaulted
            && !d.inactive_reparation(self.clock.current_day())
            && d.paid != d.contractual_due(d.maturity_day()))
    }

    fn subscriber_government<'a>(&'a self, investor: &'a str) -> Option<&'a str> {
        if self.diplomatic_actor(investor) { return Some(investor); }
        let place = self.organization(investor).or_else(||
            self.organizations().find(|o| o.firm.as_deref() == Some(investor)))
            .map(|org| org.place.as_str()).or_else(|| self.person_home(investor))?;
        self.fiscal_district_owner(self.works_district(place)?)
    }

    pub(super) fn check_foreign_subscription(&self, order: &BondOrder) -> io::Result<()> {
        if self.subscriber_government(&order.investor).is_some_and(|g| g != order.government)
            && (self.foreign_subscription_suspended(&order.government)
                || order.coupon_bp < self.sovereign_coupon(&order.government, order.principal, order.period_days, 0)) {
            return Err(invalid("外债尚未清偿违约款，或新券票息未达认购条件。"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn validate_customs_offer(&self, order: &DiplomaticOrder) -> io::Result<()> {
        let DiplomaticAction::PledgeCustoms {bond, share_bp} = &order.decision else {return Ok(())};
        let debt = self.finance.debts.get(&format!("bond:{bond}"));
        if !(1..=10_000).contains(share_bp) || self.finance.customs_pledges.contains_key(&order.issuer)
            || self.bilateral_relation(&order.issuer,&order.counterparty).is_none_or(|r| r.conflict == Conflict::War)
            || debt.is_none_or(|d| d.government != order.issuer || !d.defaulted
                || d.paid == d.contractual_due(d.maturity_day()))
            || self.finance.bonds.get(bond).and_then(|b| self.subscriber_government(&b.order.investor))
                != Some(order.counterparty.as_str()) {
            return Err(invalid("海关担保须对应本国未结违约外债及实际债权人所属国。"));
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn record_customs_offer(&mut self, order: &DiplomaticOrder, minute: i64, sequence: u64) {
        if let DiplomaticAction::PledgeCustoms { bond, share_bp } = &order.decision {
            self.finance.customs_pledges.insert(order.issuer.clone(), CustomsPledge {
                creditor: order.counterparty.clone(), bond: bond.clone(), share_bp: *share_bp,
                decision: order.id.clone(), sequence, minute, held: 0,
            });
        }
    }

    // Only the recipient government's already-posted tariff is assignable. Never
    // seize a dependent treasury, a cargo hold, an assessment or domestic levy.
    pub(super) fn earmark_customs_income(&mut self, debtor: &str, collected: i64) -> io::Result<()> {
        let Some(p) = self.finance.customs_pledges.get(debtor) else {return Ok(())};
        let d = self.finance.debts.get(&format!("bond:{}",p.bond)).ok_or_else(||invalid("海关担保债券不存在。"))?;
        if self.bilateral_relation(debtor,&p.creditor).is_none_or(|r|r.conflict==Conflict::War) {return Ok(())}
        let due = d.due(self.clock.current_day());
        let carrier_held = self.finance.works.values().find_map(|w| w.earmarked.get(&p.bond)).copied().unwrap_or(0);
        let arrears = (due.interest - d.paid.interest).saturating_add(due.principal - d.paid.principal)
            .saturating_sub(p.held).saturating_sub(carrier_held);
        let amount = fraction(collected,i64::from(p.share_bp),BP).min(arrears);
        if amount <= 0 {return Ok(())}
        let key = format!("customs-lien:{}",p.bond);
        self.ledger.add_corridor_security(&key,&format!("account:treasury:{debtor}"),amount)?;
        self.finance.customs_pledges.get_mut(debtor).unwrap().held += amount;
        Ok(())
    }

    pub(super) fn validate_customs_pledges(&self, book: &Finance) -> io::Result<()> {
        for (g,p) in &book.customs_pledges {
            let row = book.bonds.get(&p.bond).ok_or_else(||invalid("海关担保债券不存在。"))?;
            let debt = &book.debts[&format!("bond:{}",p.bond)];
            let carrier_held = book.works.values().find_map(|w| w.earmarked.get(&p.bond)).copied().unwrap_or(0);
            if row.order.government != *g || !debt.defaulted || p.creditor == *g
                || self.political_organization(&p.creditor).is_none() || !(1..=10_000).contains(&p.share_bp)
                || !(row.minute..=self.clock.snapshot().total_minutes).contains(&p.minute)
                || !(0..=MAX_AMOUNT).contains(&p.held) || i128::from(p.held) + i128::from(carrier_held) >
                    i128::from(debt.maturity_principal - debt.paid.principal) + i128::from(debt.contractual_due(debt.maturity_day()).interest - debt.paid.interest)
                || !self.validates_final_diplomatic_identity(&p.decision,p.minute,p.sequence)
                || self.diplomatic_events().iter().find(|e| e.sequence==Some(p.sequence)).is_some_and(|e|
                    e.order.issuer!=*g || e.order.counterparty!=p.creditor || !matches!(&e.order.decision,
                    DiplomaticAction::PledgeCustoms{bond,share_bp} if *bond==p.bond && *share_bp==p.share_bp))
                || !self.ledger.corridor_payroll_reserved(&format!("customs-lien:{}",p.bond),&format!("account:treasury:{g}"),p.held)
            {return Err(invalid("海关监管协定、债券或留存款不一致。"))}
        }
        Ok(())
    }
}
