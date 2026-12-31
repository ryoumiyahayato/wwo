//! One destination's paid operating demand. No claims on cargo, cash or future harvest.
//! The freight auction still owns the invoice, departures and warehouse budget.
use super::*;

const GOOD: &str = "natural_rubber";

pub(crate) struct RubberRequest {
    pub firm: String,
    pub bid: f64,
    pub maximum: f64,
    covered: f64,
    daily: f64,
}

// Necessary bounds only. Taxes, insurance, invoice rounding, real departures
// and the daily market voucher may all make the executable lot larger.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RubberBounds {
    pub least_milli: i64,
    pub available_milli: i64,
    pub days_needed: i64,
}

impl RubberRequest {
    pub(crate) fn bounds(&self, ask: f64, fare: u64, saleable: f64)
        -> Option<RubberBounds> {
        if !ask.is_finite() || ask <= 0. || ask >= self.bid || !saleable.is_finite()
            || saleable < 0.001 { return None; }
        let least = (fare as f64 * 1000. / (self.bid - ask)).floor() + 1.;
        let available = self.maximum.min(saleable);
        let days = ((self.covered + least / 1000.) / self.daily).ceil();
        Some(RubberBounds {
            least_milli: least as i64,
            available_milli: (available * 1000.).floor() as i64,
            days_needed: days as i64,
        })
    }

    pub(crate) fn record(&self, rows: &mut BTreeMap<String, RubberBounds>,
        ask: f64, fare: u64, saleable: f64) {
        let Some(next) = self.bounds(ask, fare, saleable) else { return };
        // Keep a single source's floor and matching stock together.
        let rank = |r: &RubberBounds| (r.least_milli.saturating_sub(r.available_milli).max(0),
            r.least_milli, std::cmp::Reverse(r.available_milli));
        if rows.get(&self.firm).is_none_or(|old| rank(&next) < rank(old)) {
            rows.insert(self.firm.clone(), next);
        }
    }
}

impl MacroEconomy {
    pub(crate) fn rubber_requests(&self, center: &str, shelf: f64, incoming: f64,
        need: f64, price: f64, ledger: &Ledger) -> Vec<RubberRequest> {
        let mut requests = Vec::new();
        let Some(bids) = self.industrial_bids.get(center).and_then(|goods| goods.get(GOOD)) else { return requests };
        let Some(row) = self.input_inquiries.get(center).and_then(|goods| goods.get(GOOD)) else { return requests };
        let Some(node) = self.local.get(center) else { return requests };
        let Ok(mass) = self.freight_mass(GOOD) else { return requests };
        let stock = shelf.max(node.bulk_inventory(GOOD));
        if need - incoming < 0.001 || self.shipment_rows().any(|s| s.commodity == GOOD
            && s.carriage.as_ref().is_some_and(|c| c.held && !c.returning)
            && self.receiving_market(s) == center) { return requests; }
        let mut tiers = bids.iter().filter(|b| b.landed_limit.is_finite() && b.landed_limit >= price
            && b.landed_limit > 0. && b.units_per_day > 0. && b.cover.as_ref().is_some_and(|c|
                c.fallback && c.days > 0. && row.buyers.get(&c.firm) == Some(&c.account)))
            .collect::<Vec<_>>();
        tiers.sort_by(|a,b| b.landed_limit.total_cmp(&a.landed_limit));
        let mut accounts = std::collections::BTreeSet::new();
        for b in tiers {
            let c = b.cover.as_ref().unwrap();
            // One account cannot underwrite two sites. The daily rate already
            // nets the prepaid material over the catalogue stock horizon.
            let covered = stock + incoming;
            if b.units_per_day * c.days.min(7.) <= covered { continue; }
            let cash = c.cash.min(ledger.operating_cash(&c.account, &c.firm)).saturating_sub(c.prior).max(0);
            let maximum = (b.units_per_day * c.days - covered).min(need - incoming)
                .min(mass.units_fitting(1)).min(cash as f64 / b.landed_limit);
            if maximum < 0.001 || !accounts.insert(&c.account) { continue; }
            requests.push(RubberRequest { firm: c.firm.clone(), bid: b.landed_limit,
                maximum, covered, daily: b.units_per_day });
        }
        requests
    }
}
