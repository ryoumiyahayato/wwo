//! Fund subscriptions are paid at par. The original shareholders continue
//! to divide the original issue in basis points. The price on a secondary
//! trade affects the two cash accounts only.
use super::{amount, invalid, BTreeMap, InitialWorld, io, OrganizationCapitalTrade, OrgId};
use crate::org_core::{Owner, Principal, Power};
use std::collections::BTreeSet;

const BP: u64 = 10_000;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn subscription_issuers(&self) -> BTreeSet<&str> {
        let book = &self.organization_members;
        book.capital_positions.keys().map(String::as_str).chain(book.capital_transfers.iter()
            .map(|t| t.trade.enterprise.as_str())).collect()
    }

    /// Book values come from the paid opening endowment or workshop receipt.
    /// Working cash, profits and a buyer's resale price do not revalue shares.
    pub(in crate::formal_bootstrap) fn original_par(&self, id: &str) -> Option<u64> {
        let firm = self.organization(id)?.firm.as_deref()?;
        // A completed auction extinguishes the old owner's subscription.
        if self.auctions().last_sale(firm).is_some() { return None; }
        let paid = self.work_opening.opening_subscription(firm)
            .or_else(|| self.enterprises.workshops.get(firm).map(|w| w.capital))?;
        u64::try_from(paid).ok().filter(|&n| n != 0)
    }

    // Empty on the common path. Only transactions still in the ledger window
    // are replayed, after the settled balance, once per issuer.
    pub(in crate::formal_bootstrap) fn subscribed_units(&self, id: &str) -> BTreeMap<String, i64> {
        let book = &self.organization_members;
        let mut owners = book.capital_positions.get(id).cloned().unwrap_or_default();
        for row in &book.capital_transfers {
            let t = &row.trade;
            if t.enterprise != id { continue; }
            if let Some(seller) = &t.seller {
                let old = owners.entry(seller.clone()).or_default();
                *old = old.saturating_sub(t.units);
            }
            let n = owners.entry(t.buyer.clone()).or_default();
            *n = n.saturating_add(t.units);
        }
        owners.retain(|_, n| *n > 0);
        owners
    }

    // Historical units back the receipt book and the liquidator's frozen
    // schedule. They cease to confer voting rights on extinguishment.
    pub(in crate::formal_bootstrap) fn recorded_par_register(&self, id: &str) -> Option<(u64, BTreeMap<String, i64>)> {
        let units = self.subscribed_units(id);
        if units.is_empty() { return None; }
        Some((self.original_par(id)?, units))
    }

    pub(super) fn capital_extinguished(&self, id: &str) -> bool {
        self.private_credit().sites.get(id).is_some_and(|s| s.original_equity_extinguished)
            || self.organization(id).and_then(|o| o.firm.as_deref())
                .is_some_and(|f| self.auctions().last_sale(f).is_some())
    }

    pub(in crate::formal_bootstrap) fn par_register(&self, id: &str) -> Option<(u64, BTreeMap<String, i64>)> {
        if self.capital_extinguished(id) { return None; }
        self.recorded_par_register(id)
    }

    pub(super) fn check_capital_transfer(&self, t: &OrganizationCapitalTrade) -> io::Result<()> {
        amount(t.units)?;
        let id = &t.enterprise;
        if self.private_credit().cases.contains_key(id) || !self.organization_operating(id)
            || self.organization(id).and_then(|o| o.firm.as_deref()).is_some_and(|f| self.auctions().last_sale(f).is_some()) {
            return Err(invalid("停业、破产或清算中的资本不能另行转让"));
        }
        if t.seller.is_none() {
            let base = self.original_par(id).ok_or_else(|| invalid("缺少可核对的原始实缴股本"))?;
            let subscribed = self.subscribed_units(id).values().map(|&n| u128::from(n as u64)).sum::<u128>();
            if (u128::from(base) + subscribed + t.units as u128) * u128::from(BP) > u128::from(u64::MAX) {
                return Err(invalid("发行后股本超出可登记范围"));
            }
        }
        Ok(())
    }

    pub(super) fn may_issue_capital(&self, raw: &str, signer: &str) -> bool {
        let Ok(key) = OrgId::new(raw) else { return false; };
        self.personal_signature_available(signer) && !self.org_registry.office_is_acting(&key)
            && self.org_registry.office_held_by(&key, signer)
            && self.capital_majority(&key, &Principal::Person(signer.to_owned()))
    }

    pub(in crate::formal_bootstrap) fn capital_majority(&self, id: &OrgId, who: &Principal) -> bool {
        let register = self.constituency(id, Power::Capital);
        let total = register.iter().map(|(_, w)| u128::from(*w)).sum::<u128>();
        register.iter().any(|(p, w)| p == who && 2 * u128::from(*w) > total)
    }

    pub(in crate::formal_bootstrap) fn original_shareholders(&self, id: &str) -> Option<BTreeMap<String, u16>> {
        if let Some(e) = self.enterprise_equity(id) { return Some(e.shares.clone()); }
        let org = self.organization(id)?;
        let owner = match self.org_registry.reporting_row(id)?.owner() {
            Owner::Person(owner) => self.estate_owner(owner),
            Owner::Organization(owner) => owner.as_str(),
            _ => {
                // The founding pool of a manager-run opening company is
                // collective. The empty key never serves as a payment account.
                match org.principal().filter(|p| self.registered_site_owner(org, p)) {
                    Some(p) => self.estate_owner(p),
                    None if self.original_par(id).is_some() => "",
                    None => return None,
                }
            }
        };
        Some(BTreeMap::from([(owner.to_owned(), BP as u16)]))
    }

    pub(in crate::formal_bootstrap) fn mixed_capital(&self, id: &str) -> Option<BTreeMap<String, u64>> {
        let (base, units) = self.par_register(id)?;
        Self::merge_share_classes(&self.original_shareholders(id)?, base, &units)
    }

    pub(in crate::formal_bootstrap) fn merge_share_classes(
        original: &BTreeMap<String, u16>, base: u64, units: &BTreeMap<String, i64>,
    ) -> Option<BTreeMap<String, u64>> {
        if base == 0 || original.values().map(|n| u64::from(*n)).sum::<u64>() != BP { return None; }
        let mut shares = BTreeMap::new();
        // Divide out the common precision of the original class. This keeps
        // integer minor units where possible and preserves every fractional
        // entitlement when a holder has bought a fraction of the original lot.
        let mut scale = BP;
        for (owner, &n) in original {
            let value = base.checked_mul(u64::from(n))?;
            let mut k = value;
            while k > 0 { (scale, k) = (k, scale % k); }
            if value != 0 { shares.insert(owner.clone(), value); }
        }
        for n in shares.values_mut() { *n /= scale; }
        for (holder, &units) in units {
            if units <= 0 { return None; }
            let slot = shares.entry(holder.clone()).or_default();
            *slot = slot.checked_add((units as u64).checked_mul(BP / scale)?)?;
        }
        shares.values().try_fold(0u64, |n, v| n.checked_add(*v))?;
        Some(shares)
    }
}

#[test]
fn tiny_subscriptions_can_remove_an_apparent_majority_without_rounding() {
    let old = BTreeMap::from([("person:a".into(), 5_001), ("person:b".into(), 4_999)]);
    let subscriptions = BTreeMap::from([("organization:fund".into(), 1)]);
    let weights = InitialWorld::merge_share_classes(&old, 1_200, &subscriptions).unwrap();
    assert_eq!(weights["person:a"], 15_003);
    assert_eq!(weights["person:b"], 14_997);
    assert_eq!(weights["organization:fund"], 25);
    assert!(weights["person:a"] * 2 < weights.values().sum::<u64>());
}
