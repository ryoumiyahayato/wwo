//! Paid stock leaving a local shelf is a replenishment fact, not another purchase.
//! Keep only the open settlement interval and the last closed day's observation.
//! Investments have their own dated payment record and are never enqueued here.
use super::*;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingSales {
    first_minute: i64,
    last_minute: i64,
    quantities_milli: BTreeMap<String, i64>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PaidReplenishment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pending: Option<PendingSales>,
    /// Observation for the AI after the current production forecast is consumed.
    /// It includes the day's separate Investment orders, but is never fed into
    /// another production settlement. Empty days replace this map with empty.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    last_settled_orders: BTreeMap<String, f64>,
}

impl PaidReplenishment {
    pub(super) fn is_empty(&self) -> bool {
        self.pending.is_none() && self.last_settled_orders.is_empty()
    }

    /// Preflight quantities and dates without recording anything before payment.
    /// The inclusive upper boundary admits automatic purchases made immediately
    /// before midnight production; purchases after that production open a new
    /// bucket even though their actual minute is the very same midnight.
    pub(super) fn quantity_after_sale(&self, good: &str, quantity_milli: i64,
        minute: i64, last_settled_minute: i64) -> io::Result<i64>
    {
        let through = last_settled_minute.checked_add(MINUTES_PER_DAY)
            .ok_or_else(|| invalid("paid sale date exceeds settlement range"))?;
        if !(1..=MAX_AMOUNT).contains(&quantity_milli)
            || !(last_settled_minute..=through).contains(&minute)
            || self.pending.as_ref().is_some_and(|p| p.first_minute < last_settled_minute
                || p.last_minute > through)
        {
            return Err(invalid("paid sale is outside the open settlement interval"));
        }
        let previous = self.pending.as_ref()
            .and_then(|p| p.quantities_milli.get(good)).copied().unwrap_or(0);
        previous.checked_add(quantity_milli).filter(|n| (1..=MAX_AMOUNT).contains(n))
            .ok_or_else(|| invalid("paid replenishment quantity exceeds supported bounds"))
    }

    /// Called only after the quoted stock's payment succeeded. All fallible
    /// checks precede that payment, so recording the proven amount cannot fail.
    pub(super) fn record_paid_sale(&mut self, good: String, quantity_after: i64, minute: i64) {
        let pending = self.pending.get_or_insert_with(|| PendingSales {
            first_minute: minute, last_minute: minute, quantities_milli: BTreeMap::new(),
        });
        pending.first_minute = pending.first_minute.min(minute);
        pending.last_minute = pending.last_minute.max(minute);
        pending.quantities_milli.insert(good, quantity_after);
    }

    pub(super) fn pending_units(&self, good: &str) -> f64 {
        self.pending.as_ref().and_then(|p| p.quantities_milli.get(good))
            .map_or(0., |n| *n as f64 / 1000.)
    }

    pub(super) fn add_pending_to(&self, orders: &mut BTreeMap<String, f64>) {
        if let Some(pending) = &self.pending {
            for (good, milli) in &pending.quantities_milli {
                *orders.entry(good.clone()).or_default() += *milli as f64 / 1000.;
            }
        }
    }

    pub(super) fn finish_settlement(&mut self, orders: BTreeMap<String, f64>) {
        self.pending = None;
        self.last_settled_orders = orders;
    }

    pub(super) fn valid(&self, goods: &BTreeMap<String, CommodityState>,
        last_settled_minute: i64, now: i64) -> bool
    {
        now >= last_settled_minute
            && last_settled_minute.checked_add(MINUTES_PER_DAY).is_some_and(|next| now < next)
            && self.pending.as_ref().is_none_or(|p| {
                !p.quantities_milli.is_empty()
                    && last_settled_minute <= p.first_minute
                    && p.first_minute <= p.last_minute && p.last_minute <= now
                    && p.quantities_milli.iter().all(|(good, n)| goods.contains_key(good)
                        && (1..=MAX_AMOUNT).contains(n))
            })
            && (last_settled_minute > 0 || self.last_settled_orders.is_empty())
            && self.last_settled_orders.iter().all(|(good, q)| goods.contains_key(good)
                && q.is_finite() && *q > 0. && *q <= MAX_AMOUNT as f64)
    }
}

impl MacroEconomy {
    /// Only unconsumed quantities may influence this shift's production.
    pub(crate) fn paid_replenishment_order_at(&self, center: &str, good: &str) -> f64 {
        self.paid_investment_order_at(center, good)
            + self.local.get(center).map_or(0., |n| n.paid_replenishment.pending_units(good))
    }

    /// Prefer an explicitly prepared current investment forecast when present;
    /// otherwise the AI runs after settlement and observes that closed day.
    /// New actual sales since the close remain independently pending. Production
    /// never calls this observer, so a retained observation cannot make new orders.
    pub(crate) fn observed_paid_replenishment_order_at(&self, center: &str, good: &str) -> f64 {
        let Some(node) = self.local.get(center) else { return 0. };
        if self.paid_investment_orders.contains_key(center) {
            self.paid_replenishment_order_at(center, good)
        } else {
            node.paid_replenishment.last_settled_orders.get(good).copied().unwrap_or(0.)
                + node.paid_replenishment.pending_units(good)
        }
    }
}

#[cfg(test)]
#[path = "paid_sales_tests.rs"]
mod tests;
