//! One endorsement on an already cash-covered acceptance. The issuer places
//! gold in segregated custody for the dealer's advance; neither the teller
//! nor the borrower can sell that same gold while the advance is outstanding.
use super::*;

const PENALTY_BP: u16 = 300;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::finance) struct Endorsement {
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    pub(super) issuer: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::principal")]
    pub(super) principal: i64,
    #[serde(deserialize_with = "crate::formal_save::record_field::minute")]
    pub(super) minute: i64,
    #[serde(deserialize_with = "crate::formal_save::record_field::bps")]
    annual_bp: u16,
}

impl Endorsement {
    pub(super) fn fee(&self, due: i64) -> io::Result<i64> {
        let days = due - self.minute / MINUTES_PER_DAY;
        if !(1..=90).contains(&days) || !(1..=MAX_AMOUNT).contains(&self.principal)
            || !(0..=MAX_AMOUNT).contains(&self.minute) || !(PENALTY_BP..=10_000).contains(&self.annual_bp)
        { return Err(invalid("invalid rediscount maturity or terms")); }
        Ok(((i128::from(self.principal) * i128::from(self.annual_bp) * i128::from(days) + 3_599_999) / 3_600_000) as i64)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::finance) fn pledged_rediscount_gold(&self) -> io::Result<BTreeMap<&str,i64>> {
        let mut pledged = BTreeMap::new();
        for c in self.finance.private_credit.clearings.values() {
            if let Contract::Draft { endorsement: Some(w), collected: None, .. } = c {
                let balance = pledged.entry(w.issuer.as_str()).or_insert(0_i64);
                *balance = balance.checked_add(w.principal).filter(|n| (1..=MAX_AMOUNT).contains(n))
                    .ok_or_else(|| invalid("invalid segregated rediscount gold"))?;
            }
        }
        Ok(pledged)
    }

    pub(in crate::formal_bootstrap::finance) fn rediscount_withdrawal_shortfalls(&mut self, day: i64) -> io::Result<()> {
        // Avoid walking the draft book at all on days without a funded bank run.
        let borrowers: std::collections::BTreeSet<_> = self.finance.private_credit.banks.iter()
            .filter(|(_,b)| b.capital() > 0 && !b.withdrawal_requests.is_empty() && b.status == BankStatus::LiquidityCrisis)
            .map(|(id,_)| id.clone()).collect();
        if borrowers.is_empty() { return Ok(()); }
        let ids: Vec<_> = self.finance.private_credit.clearings.iter().filter_map(|(id,c)| match c {
            Contract::Draft{bank,collected:None,endorsement:None,..} if borrowers.contains(bank) => Some(id.clone()),
            _ => None
        }).collect();
        for id in ids {
            let mut c = self.finance.private_credit.clearings[&id].clone();
            let Contract::Draft{bank,face,term,rate,opened,from,endorsement,..} = &mut c else { unreachable!() };
            let b = &self.finance.private_credit.banks[bank.as_str()];
            let due = *opened/MINUTES_PER_DAY+i64::from(*term);
            let days = due-day;
            if b.status != BankStatus::LiquidityCrisis || b.capital() <= 0 || !(1..=90).contains(&days) { continue; }
            b.check_reserve(&self.ledger)?;
            let cash = b.balance(&self.ledger).ok_or_else(|| invalid("missing clearing account"))?.cash;
            let gap = (b.reserve_commitment()-cash).max(0);
            let Some((issuer, rate_bp, room)) = self.organization(bank).and_then(|o| self.rediscount_quote(&o.unit))
                else { continue };
            let minute = self.ledger.last_minute().max(day*MINUTES_PER_DAY);
            let annual_bp = rate_bp.saturating_add(PENALTY_BP);
            let original_fee = wwo_sim::trade_credit_v2::discount_amount(*face as u64,u32::from(*term),*rate)
                .map_err(|_|invalid("invalid covered bill"))? as i64;
            let collateral = i128::from(*face-original_fee)*8/10;
            // Upward rounding of earned charges must still fit the collateral
            // haircut and leave the borrowing institution strictly solvent.
            let rate_days = i128::from(annual_bp)*i128::from(days);
            let principal = i128::from(gap.min(room))
                .min(collateral*3_600_000/(3_600_000+rate_days))
                .min(i128::from((b.capital()-1).min(MAX_AMOUNT-b.rediscount_charges))*3_600_000/rate_days)
                .min(i128::from(MAX_AMOUNT-cash)) as i64;
            if principal <= 0 { continue; }
            let hold = format!("covered-draft:{id}");
            if !self.ledger.covered_draft_holds().any(|(h,a,n)| h==hold && a==from && n==*face) {
                return Err(invalid("missing collateral for rediscount"));
            }
            let w = Endorsement { issuer:issuer.clone(),principal,minute,annual_bp };
            let fee = w.fee(due)?;
            *endorsement = Some(w);
            let bank = bank.clone();
            let row = c.flows(&id,&b.account)?.pop().ok_or_else(||invalid("missing rediscount advance"))?;
            self.ledger.transfer(&row.id,&row.from,&row.to,row.amount,minute,&row.kind,&row.reference)?;
            self.post_window_gold(&issuer,-principal);
            self.finance.private_credit.banks.get_mut(&bank).unwrap().rediscount_charges += fee;
            self.post_institution(&id,&bank,c,vec![row])?;
        }
        Ok(())
    }
}
