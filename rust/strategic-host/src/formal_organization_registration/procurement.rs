//! A direct purchase is issued at settlement. Preprinted paper is delivered
//! to its designated office or activity and drawn down from that stock only.
use super::{
    funds::{fund_account, reference},
    lifecycle::{network_key, CivicState},
    InitialWorld, OrganizationRole,
};
use crate::{
    formal_household::demand::precise_expense,
    formal_ledger::MAX_AMOUNT,
    formal_macro::{RetailQuote, PRICE_SCALE},
    formal_save::invalid,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io};

#[cfg(test)]
#[path = "procurement_tests.rs"]
mod tests;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationPurchaseQuote {
    pub organization: crate::formal_bootstrap::market_party::OrgId,
    pub place: String,
    /// The local center supplies the stock. Its domestic market collects the payment.
    pub stock_center: String,
    pub market: String,
    pub commodity: String,
    pub quantity_milli: i64,
    pub unit_centimes: i64,
    /// Includes the sub-centime part used by the native invoice.
    pub unit_price_ticks: i64,
    pub amount_centimes: i64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum OrganizationGoodsUse {
    Mobilization,
    Office,
    Activity,
    Relief { member: String },
}

/// One receipt and its full delivery at the same minute. Relief records the named
/// member receiving the goods, without issuing cash or a second personal lot.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationProcurement {
    pub minute: i64,
    pub quote: OrganizationPurchaseQuote,
    pub usage: OrganizationGoodsUse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settled_amount: Option<i64>,
    #[serde(default)]
    pub(in crate::formal_bootstrap) printed:bool,
}

impl OrganizationProcurement {
    fn payment_reference(&self, order: &str) -> String {
        let q = &self.quote;
        let purpose = match &self.usage {
            OrganizationGoodsUse::Mobilization => "mobilization".into(),
            OrganizationGoodsUse::Office => "office".into(),
            OrganizationGoodsUse::Activity => "activity".into(),
            OrganizationGoodsUse::Relief { member } => format!("relief:{member}"),
        };
        let purpose=if self.printed {format!("preprint:{purpose}")} else {purpose};
        format!(
            "organization_goods:{order}:{}:{}:{}:{}:{}:{}:{purpose}",
            q.place, q.stock_center, q.commodity, q.quantity_milli, q.unit_centimes, q.unit_price_ticks
        )
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn authorized_mobilization(&self,body:&str,actor:&str)->bool{
        self.organization(body).is_some_and(|o|self.current_place(actor)==Some(o.place.as_str()))
            && self.personal_signature_available(actor)
            && self.authorize_procurement(body,&[actor],&OrganizationGoodsUse::Mobilization).is_ok()
    }
    pub(in crate::formal_bootstrap) fn mobilization_possible(&self,body:&str)->bool{
        if self.labor_union(body).is_some(){
            let members=self.organization_members(body);
            let roll=members.iter().map(|m|m.person).collect::<Vec<_>>();
            return !roll.is_empty() && roll.iter().all(|p|self.personal_signature_available(p))
                && self.authorize_procurement(body,&roll,&OrganizationGoodsUse::Mobilization).is_ok();
        }
        self.active_coordinator(body).is_some_and(|p|self.authorized_mobilization(body,p))
    }
    pub(in crate::formal_bootstrap) fn mobilization_open(&self,key:&str)->bool{
        !self.organization_members.procurements.contains_key(key)
    }
    pub(in crate::formal_bootstrap) fn mobilization_receipt(&self,body:&str,key:&str,station:&str,day:i64,n:i64,live:bool)->bool{
        self.organization_members.procurements.get(key).is_some_and(|r|{
            let q=&r.quote;
            !r.printed && r.usage==OrganizationGoodsUse::Mobilization && q.organization.as_str()==body
                && q.place==station && q.commodity=="paper" && q.quantity_milli==n && q.amount_centimes>0
                && r.minute/crate::formal_clock::MINUTES_PER_DAY==day
                && (!live || !self.ledger.disputed(&format!("purchase:{}",r.payment_reference(key))))
        })
    }
    /// Resolve the registered seat, never the ordering character's current market.
    /// A retired chapter keeps its registration for historical receipts.
    pub(in crate::formal_bootstrap) fn procurement_location(&self, id: &str) -> io::Result<(&str, &str, String)> {
        let (unit, place) = if let Some(org) = self.organization(id).filter(|o| o.kind.accepts_members()) {
            (org.unit.as_str(), org.place.as_str())
        } else if let Some(registration) =
            network_key(id).and_then(|key| self.civic_registration(key)).filter(|_| self.civic_retired(id))
        {
            let unit = self
                .government_scaffold(registration.anchor)
                .and_then(|g| self.sources.polity_population_bindings().get(&g.polity))
                .ok_or_else(|| invalid("missing former organization market"))?;
            (unit.as_str(), registration.place.as_str())
        } else {
            return Err(invalid("unknown purchasing organization"));
        };
        if !self.macro_economy.markets().contains_key(unit) {
            return Err(invalid("missing organization market"));
        }
        // The market book also binds districts when the optional atlas is absent.
        // Never look for a better-stocked center if this catchment is sold out.
        let district = self
            .civic_organization(id)
            .and_then(|c| c.district_id)
            .or_else(|| self.district_resources.by_region.get(place).copied());
        let center = match district {
            Some(district) => self
                .administrative_market_book()
                .and_then(|book| {
                    book.districts
                        .get(&district)
                        .map(|(center, _)| center)
                        .or_else(|| book.resource_centers.get(&district))
                })
                .or_else(|| self.administration().get(district)?.market_id.as_ref())
                .cloned()
                .ok_or_else(|| invalid("missing organization district market"))?,
            None => self.stock_center(unit, place),
        };
        Ok((unit, place, center))
    }

    fn organization_offer(
        &self,
        id: &str,
        good: &str,
        milli: i64,
    ) -> io::Result<(&str, OrganizationPurchaseQuote, RetailQuote)> {
        self.fund_id(id)?;
        self.seat_offer(id,good,milli)
    }

    // A member can see the local invoice before subscribing to a new fund.
    // Settlement itself still requires the fund and calls organization_offer.
    pub(super) fn paper_invoice(&self,id:&str,n:i64)->Option<i64> {
        self.seat_offer(id,"paper",n).ok().map(|(_,q,_)|q.amount_centimes)
    }

    fn seat_offer(&self,id:&str,good:&str,milli:i64)
        ->io::Result<(&str, OrganizationPurchaseQuote, RetailQuote)> {
        if !(1..=MAX_AMOUNT).contains(&milli) || !self.macro_economy.purchasable(good) {
            return Err(invalid("invalid organization commodity or quantity"));
        }
        let (unit, place, center) = self.procurement_location(id)?;
        let market = &self.macro_economy.markets()[unit];
        let local = self
            .macro_economy
            .local
            .get(&center)
            .filter(|n| n.unit == unit)
            .ok_or_else(|| invalid("unregistered organization stock center"))?;
        // sell_existing_stock clamps the aggregate after a sale. Reject a
        // shortfall in either book before entering the payment callback.
        for stock in [local.goods.get(good), market.commodities.get(good)] {
            if stock.is_none_or(|s| !s.inventory.is_finite() || s.inventory < milli as f64 / 1000.) {
                return Err(invalid("insufficient organization market inventory"));
            }
        }
        let offer = self.retail_quote_at(unit, &center, good, milli)?;
        if local.receipts_due > MAX_AMOUNT - offer.amount_centimes {
            return Err(invalid("organization purchase exceeds market receipt limit"));
        }
        let quote = OrganizationPurchaseQuote {
            organization: self.market_org_id(id)?,
            place: place.into(),
            stock_center: center,
            market: market.id.clone(),
            commodity: good.into(),
            quantity_milli: milli,
            unit_centimes: offer.unit_centimes,
            unit_price_ticks: local.goods[good].ask_ticks_at(offer.unit_centimes),
            amount_centimes: offer.amount_centimes,
        };
        Ok((unit, quote, offer))
    }

    /// Quote thousandths of a physical catalogue unit. A quote holds no cash or stock.
    pub fn quote_organization_goods(
        &self,
        organization: &str,
        commodity: &str,
        quantity_milli: i64,
    ) -> io::Result<OrganizationPurchaseQuote> {
        Ok(self.organization_offer(organization, commodity, quantity_milli)?.1)
    }

    fn authorize_procurement(&self, id: &str, approvers: &[&str], usage: &OrganizationGoodsUse) -> io::Result<()> {
        if self.civic_state(id).is_some_and(|state| state != CivicState::Active) {
            return Err(invalid("inactive organization cannot procure goods"));
        }
        let org = self.organization(id).ok_or_else(|| invalid("unknown purchasing organization"))?;
        if let Some(union) = self.labor_union(id) {
            // Petition unions have members but no coordinator. Only the complete
            // current roll can sign a discretionary purchase from their fund.
            if approvers.len() as u64 != union.member_count()
                || approvers.iter().copied().collect::<BTreeSet<_>>().len() != approvers.len()
                || approvers.iter().any(|p| self.organization_role(org, p) != Some(OrganizationRole::Member))
            {
                return Err(invalid("union procurement requires all current signers"));
            }
        } else {
            let [actor] = approvers else {
                return Err(invalid("expected one fund coordinator"));
            };
            // An institution signs in its own name only while it is both a
            // chamber member and the current holder of that mandate.
            let body = crate::formal_bootstrap::market_party::OrgId::new(id)?;
            let industrial_delegate = self.chamber(id).is_some_and(|c|
                c.members().any(|m| m == *actor) && self.enterprise_consent(actor, actor)
                    && self.org_registry.office_control(&body) > 0
                    && matches!(self.org_registry.office_holder(&body),
                        Some(crate::org_core::Principal::Organization(firm)) if firm.as_str() == *actor));
            if !industrial_delegate {
                self.require_coordinator(id, actor)?;
            }
        }
        if let OrganizationGoodsUse::Relief { member } = usage {
            if !matches!(
                self.organization_role(org, member),
                Some(OrganizationRole::Member | OrganizationRole::Coordinator)
            ) {
                return Err(invalid("in-kind relief requires a current member"));
            }
        }
        Ok(())
    }

    /// Submit one coordinator's authorization or the full roll for a petition union.
    /// Requote the whole lot at settlement and issue it once for the specified use.
    pub fn procure_organization_goods(
        &mut self,
        order: &str,
        approvers: &[&str],
        quote: OrganizationPurchaseQuote,
        usage: OrganizationGoodsUse,
    ) -> io::Result<&OrganizationProcurement> {
        self.authorize_procurement(quote.organization.as_str(), approvers, &usage)?;
        let org=quote.organization.as_str();
        if let Some(key)=match usage {
            OrganizationGoodsUse::Office=>Some("office"),
            OrganizationGoodsUse::Activity=>Some("activity"),
            _=>None,
        } {
            let book=&self.org_registry.allocation;
            if book.stopped(org,key) {return Err(invalid("此项支出已停办。"));}
            if quote.commodity=="paper" {
                let day = self.clock.current_day();
                let (limit,issued,_)=self.association_paper_need(org,key,day);
                if quote.quantity_milli>limit.saturating_sub(issued) {return Err(invalid("超过本期剩余印刷额度。"));}
                // A signed stationery order uses the same packs as an
                // automatic issue. Carry the unused paper to the next issue.
                let id = org.to_owned();
                self.issue_organization_goods(order, quote, usage, true)?;
                self.post_printed_issue(&id, key, day);
                return Ok(&self.organization_members.procurements[order]);
            }
        }
        self.issue_organization_goods(order, quote, usage,false)
    }

    /// The ordinary association allowance is restricted to paper issued
    /// against its member roll. It cannot sign cash transfers or member relief.
    pub(in crate::formal_bootstrap) fn settle_allocated_goods(&mut self, quote: OrganizationPurchaseQuote,
        usage: OrganizationGoodsUse) -> io::Result<()> {
        let id = quote.organization.as_str();
        if self.civic_state(id).is_some_and(|s| s != CivicState::Active)
            || quote.commodity != "paper"
            || !matches!(usage, OrganizationGoodsUse::Office | OrganizationGoodsUse::Activity) {
            return Err(invalid("invalid association operating expense"));
        }
        let mut n = self.organization_members.procurements.len();
        let order = loop {
            let key = format!("association_{}_{}", self.clock.current_day(), n);
            if self.fund_order(&key).is_ok_and(|id| !self.ledger.has_payment_batch(&id)
                && self.ledger.payment(&id).is_none()) { break key; }
            n = n.checked_add(1).ok_or_else(|| invalid("association order sequence exhausted"))?;
        };
        self.issue_organization_goods(&order,quote,usage,true).map(|_| ())
    }

    fn issue_organization_goods(&mut self, order:&str, quote:OrganizationPurchaseQuote,
        usage:OrganizationGoodsUse,printed:bool) -> io::Result<&OrganizationProcurement> {
        let key = self.fund_order(order)?;
        if self.ledger.has_payment_batch(&key) || self.ledger.payment(&key).is_some() {
            return Err(invalid("organization order already settled"));
        }
        let id = quote.organization.as_str();
        let (unit, current, offer) = self.organization_offer(id, &quote.commodity, quote.quantity_milli)?;
        if quote != current {
            return Err(invalid("organization purchase quote changed"));
        }
        if self.organization_fund(id).is_none_or(|f| f.available < quote.amount_centimes) {
            return Err(invalid("insufficient available organization funds"));
        }
        let unit = unit.to_owned();
        let minute = self.clock.snapshot().total_minutes;
        let receipt = OrganizationProcurement { minute, quote, usage, settled_amount: None, printed };
        let reference = receipt.payment_reference(order);
        // Ledger::transfer accepts an identical replay. A second stock withdrawal must never follow it.
        if self.ledger.payment(&format!("purchase:{reference}")).is_some() {
            return Err(invalid("organization purchase already paid"));
        }
        let q = &receipt.quote;
        self.macro_economy.sell_existing_stock(&unit, &q.market, offer, q.unit_centimes, |amount| {
            self.ledger.buy_for_org_fund(&q.organization, &q.market, &reference, amount, minute)
        })?;
        Ok(self.organization_members.procurements.entry(order.into()).or_insert(receipt))
    }

    pub(in crate::formal_bootstrap) fn paper_receipts(&self) -> impl Iterator<Item=&OrganizationProcurement> {
        self.organization_members.procurements.values().filter(|r| r.quote.commodity == "paper")
    }

    pub fn organization_procurements<'a>(
        &'a self,
        organization: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a OrganizationProcurement)> {
        self.organization_members.procurements.iter().filter_map(move |(order, receipt)| {
            (receipt.quote.organization.as_str() == organization).then_some((order.as_str(), receipt))
        })
    }

    // Native restore has already checked the original ticket or its settled amount.
    pub(in crate::formal_bootstrap) fn printed_invoice(&self, owner: &str, key: &str, order: &str)
        -> Option<(i64, String)> {
        let r = self.organization_members.procurements.get(order)?;
        let usage = match key {
            "office" => OrganizationGoodsUse::Office,
            "activity" => OrganizationGoodsUse::Activity,
            _ => return None,
        };
        (r.printed && r.usage == usage && r.quote.organization.as_str() == owner && r.quote.commodity == "paper"
            && r.quote.amount_centimes > 0).then(|| (r.minute, format!("purchase:{}", r.payment_reference(order))))
    }

    pub(in crate::formal_bootstrap) fn preprinted_issues(&self)
        ->impl Iterator<Item=(&str,&'static str,i64)>+'_ {
        self.organization_members.procurements.values().filter(|r|r.printed).map(|r|
            (r.quote.organization.as_str(),if r.usage==OrganizationGoodsUse::Office {"office"} else {"activity"},
                r.quote.quantity_milli))
    }

    pub(in crate::formal_bootstrap) fn close_procurements(&mut self, cutoff: i64) {
        for (order, row) in &mut self.organization_members.procurements {
            if row.minute < cutoff && row.settled_amount.is_none() {
                let id = format!("purchase:{}", row.payment_reference(order));
                if !self.ledger.disputed(&id) {
                    row.settled_amount = self.ledger.payment(&id).map(|r| r.amount);
                }
            }
        }
    }

    /// Compare historical invoices with the Ledger, never with today's price or stock.
    pub(in crate::formal_bootstrap) fn validate_organization_procurements(
        &self,
        has_local_markets: bool,
    ) -> io::Result<()> {
        let mut recorded = BTreeSet::new();
        for (order, receipt) in &self.organization_members.procurements {
            let key = reference(order)?;
            let q = &receipt.quote;
            let (unit, place, center) = self.procurement_location(q.organization.as_str())?;
            let market = &self.macro_economy.markets()[unit];
            let seller = self
                .ledger
                .default_account(&market.id)
                .filter(|a| a.account_id == crate::formal_ledger::Ledger::market_account_id(&market.id))
                .ok_or_else(|| invalid("missing organization market receipt account"))?;
            let purpose = receipt.payment_reference(order);
            let payment = format!("purchase:{purpose}");
            if !has_local_markets
                || receipt.printed && (q.commodity!="paper" || !matches!(receipt.usage,
                    OrganizationGoodsUse::Office|OrganizationGoodsUse::Activity))
                || self.ledger.has_payment_batch(&key)
                || self.ledger.payment(&key).is_some()
                || self.organization_fund(q.organization.as_str()).is_none()
                || place != q.place
                || center != q.stock_center
                || market.id != q.market
                || !self.macro_economy.purchasable(&q.commodity)
                || !market.commodities.contains_key(&q.commodity)
                || !(1..=MAX_AMOUNT).contains(&q.quantity_milli)
                || q.unit_centimes <= 0
                || q.unit_price_ticks < PRICE_SCALE
                || q.unit_price_ticks.saturating_add(PRICE_SCALE / 2) / PRICE_SCALE != q.unit_centimes
                || precise_expense(q.quantity_milli as u64, q.unit_price_ticks as u64) != q.amount_centimes as u64
                || match receipt.settled_amount {
                    Some(paid) => paid != q.amount_centimes || !self.ledger.before_window(receipt.minute)
                        || self.ledger.payment(&payment).is_some(),
                    None => self.ledger.payment_minute(&payment) != Some(receipt.minute)
                        || !self.ledger.has_payment(&payment, &fund_account(q.organization.as_str()),
                            seller.account_id, q.amount_centimes, "purchase", &purpose),
                }
                || !recorded.insert(payment)
            {
                return Err(invalid("organization purchase differs from market or ledger"));
            }
        }
        for id in self.ledger.organization_fund_ids() {
            if self
                .ledger
                .org_fund_receipts(&crate::formal_bootstrap::market_party::OrgId::new(id)?)
                .any(|p| !p.incoming && p.kind == "purchase" && !recorded.contains(p.id))
            {
                return Err(invalid("missing organization goods receipt"));
            }
        }
        Ok(())
    }
}
