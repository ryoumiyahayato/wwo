use super::*;

impl MacroEconomy {
    pub(crate) fn next_relief_booking(&self) -> u64 { self.next_shipment }

    // Reconstruct each treasury's ticket chain from its existing journal once
    // on restore. Skipping a paid leg would otherwise enlarge the mandate.
    pub(super) fn check_relief_tickets(&self, ledger: &Ledger) -> io::Result<()> {
        let mut owners = BTreeMap::<&str, BTreeMap<&str, Vec<u64>>>::new();
        for row in self.shipments.values().chain(&self.last_arrivals).chain(&self.settled_cargo) {
            let SettlementMode::Relief(t) = row.settlement() else { continue };
            let c = row.carriage.as_ref().unwrap();
            let Some([source, target]) = &c.stock_markets else { return Err(invalid("missing relief endpoints")); };
            if self.local.get(source).is_none_or(|m| m.unit != row.origin)
                || self.local.get(target).is_none_or(|m| m.unit != row.destination)
                || c.returning && !self.trade_positions.contains_key(&c.reservation) {
                return Err(invalid("invalid relief shipment endpoints"));
            }
            let mut tickets = t.previous.clone();
            tickets.push(c.reservation);
            owners.entry(&t.owner).or_default().insert(&row.id, tickets);
        }
        for (owner, mut orders) in owners {
            for receipt in ledger.personal_receipts(owner) {
                if receipt.incoming || receipt.kind != "freight" { continue; }
                let Some(tickets) = orders.get_mut(receipt.reference) else { continue };
                if tickets.pop().is_none_or(|id| receipt.id != format!("carriage:{id}")) {
                    return Err(invalid("inconsistent relief ticket history"));
                }
            }
            if orders.values().any(|ids| !ids.is_empty()) { return Err(invalid("missing relief ticket")); }
        }
        Ok(())
    }
}

/// The government owns the food in transit. The receiving warehouse never buys it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReliefContract {
    pub(crate) owner: String,
    pub(crate) payer: String,
    pub(crate) milli: i64,
    pub(crate) ticks: i64,
    pub(crate) cap: i64,
    pub(crate) duties: Vec<(String, i64)>,
    pub(crate) previous: Vec<u64>,
    // A failed delivery may still own stock at the original terminal. The
    // transport ticket proves location; the original invoice proves title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) custody_since: Option<i64>,
}

impl Shipment {
    #[cfg(test)]
    pub(crate) fn reload_relief_invoice(&self) -> io::Result<Self> {
        let row = Self::restore(map(&self.snapshot())?)?;
        if !row.valid_invoice() { return Err(invalid("invalid saved relief invoice")); }
        Ok(row)
    }

    pub(crate) fn relief_in_custody(&self) -> bool {
        matches!(self.settlement(), SettlementMode::Relief(t) if t.custody_since.is_some())
    }

    pub(crate) fn custody_units(&self, now: i64) -> f64 { self.net_at(now) }
}

impl ReliefContract {
    pub(crate) fn receipt(&self, row: &Shipment, c: &TradeCarriage) -> String {
        let first = self.previous.first().copied().unwrap_or(c.reservation);
        let terms = json!([self.milli, self.ticks, self.cap, row.commodity, c.stock_markets,
            c.centers, self.duties, c.refrigerated_hold]);
        format!("goods:{}:relief:{first}:{terms}", row.id)
    }

    pub(super) fn valid(&self, row: &Shipment) -> bool {
        let Some(c) = &row.carriage else { return false };
        let Ok(duty) = Ledger::import_quote_total(&self.duties) else { return false };
        !self.owner.is_empty() && self.payer == format!("account:treasury:{}", self.owner)
            && local::staple(&row.commodity) && (1..=MAX_AMOUNT).contains(&self.milli)
            && (PRICE_SCALE..=i64::from(i32::MAX)*PRICE_SCALE).contains(&self.ticks)
            && self.milli as f64 / 1000. == row.units
            && (1..=MAX_AMOUNT).contains(&row.value_centimes)
            && crate::formal_household::demand::precise_expense(self.milli as u64, self.ticks as u64)
                == row.value_centimes as u64
            && (1..=MAX_AMOUNT).contains(&self.cap) && duty <= row.value_centimes
            && c.stock_markets.as_ref().is_some_and(|[a,b]| a != b)
            && c.centers.is_some() && c.import_duties.as_ref() == (!c.returning).then_some(&self.duties)
            && (!c.returning || !self.previous.is_empty() || c.held && self.custody_since.is_some())
            && self.custody_since.is_none_or(|at| c.returning && at >= 0 &&
                if c.held { c.held_since.is_some_and(|start| at.saturating_sub(start) >= 2 * MINUTES_PER_DAY) }
                else { at == c.arrival_minute })
            && self.previous.iter().all(|&id| id > 0 && id < c.reservation)
            && self.previous.windows(2).all(|p| p[0] < p[1])
    }

    /// Count a refunded ticket once. A tariff remains committed until the
    /// return booking has actually released the customs hold.
    pub(crate) fn committed(&self, row: &Shipment, ledger: &Ledger) -> Option<i64> {
        let c = row.carriage.as_ref()?;
        let duty = Ledger::import_quote_total(c.import_duties.as_deref().unwrap_or_default()).ok()?;
        let mut spent = row.value_centimes.checked_add(c.marine_premium_centimes.unwrap_or(0))?.checked_add(duty)?;
        for &ticket in self.previous.iter().chain(std::iter::once(&c.reservation)) {
            let fare = ledger.posted_amount(&format!("carriage:{ticket}"), &self.payer,
                TRANSPORT_ACCOUNT, "freight", &row.id)?;
            let refund_id = format!("held-refund:{ticket}");
            let refund = if ledger.payment(&refund_id).is_some() {
                ledger.posted_amount(&refund_id, TRANSPORT_ACCOUNT, &self.payer, "cargo_refund", &row.id)?
            } else { 0 };
            if !(0..=fare).contains(&refund) || ticket == c.reservation && !c.held && refund != 0 { return None; }
            spent = spent.checked_add(fare - refund)?;
            if spent > self.cap { return None; }
        }
        Some(spent)
    }

    pub(super) fn check(&self, row: &Shipment, c: &TradeCarriage, ledger: &Ledger, origin: &str) -> bool {
        let receipt = self.receipt(row, c);
        ledger.registered_account_owner(&self.payer) == Some(self.owner.as_str())
            && ledger.payment(&format!("salvage:{}", row.id)).is_none()
            && ledger.payment(&format!("return:{}", row.id)).is_none()
            && ledger.payment(&format!("marine-claim:{}", row.id)).is_none()
            && ledger.has_payment(&receipt, &self.payer, &Ledger::market_account_id(origin),
                row.value_centimes, "goods", &row.id)
            && ledger.payment_minute(&receipt).is_some_and(|minute| minute / MINUTES_PER_HOUR == row.dispatch_hour)
            && self.committed(row, ledger).is_some()
    }
}
