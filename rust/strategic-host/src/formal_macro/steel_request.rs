//! Last cash quotation for a single works. All amounts are transient.
//! Settlement remains a purchase by the warehouse on its daily voucher.
use super::*;

pub(crate) struct SteelShift {
    pub daily_milli: i64,
    pub prepaid_milli: i64,
    pub working_centimes: i64,
}

#[derive(Clone)]
pub(crate) struct SteelRequest {
    pub bid: f64,
    pub maximum: f64,
    pub weekly: f64,
    account: String,
    firm: String,
    working: i64,
    rubber: i64,
    spare: i64,
}

impl SteelRequest {
    fn weekly_gap(&self, open: f64) -> f64 {
        self.weekly - (self.maximum - open)
    }

    // Start the extra quotation strictly above the ordinary book. Compare
    // in tonnes as at dispatch, including a gap just below an integer kg.
    pub(crate) fn first_extra_kg(&self, open: f64) -> Option<i64> {
        let gap = self.weekly_gap(open);
        let threshold = gap + QUANTITY_EPSILON;
        if !(gap > 0. && threshold < open) { return None; }
        let mut kg = (threshold * 1000.).floor() as i64;
        if kg as f64 / 1000. <= threshold { kg = kg.checked_add(1)?; }
        (kg as f64 / 1000. <= open).then_some(kg)
    }

    // minimum_restart quotes in ascending quantities within this one slot.
    // A lot no larger than the uncovered weekly need belongs to the
    // original book. A larger one cannot borrow tomorrow's wages.
    pub(crate) fn accepts(&self, open: f64, units: f64, landed: i64, ledger: &Ledger) -> bool {
        let weekly = self.weekly_gap(open);
        weekly > 0. && units > weekly + QUANTITY_EPSILON && units <= open
            && landed > 0 && landed <= self.available(ledger)
    }

    pub(crate) fn available(&self, ledger: &Ledger) -> i64 {
        ledger.operating_cash(&self.account, &self.firm)
            .saturating_sub(self.working).min(self.spare)
            .saturating_sub(self.rubber).max(0)
    }
}

impl MacroEconomy {
    pub(crate) fn steel_request(&self, center: &str, shelf: f64, incoming: f64,
        need: f64, price: f64, curve: &IndustrialCurve, ledger: &Ledger) -> Option<SteelRequest> {
        let bids = self.industrial_bids.get(center)?.get("steel")?;
        let node = self.local.get(center)?;
        let stock = shelf.max(node.bulk_inventory("steel"));
        let one_slot = self.freight_mass("steel").ok()?.units_fitting(1);
        let buyers = &self.input_inquiries.get(center)?.get("steel")?.buyers;
        if !bids.iter().any(|bid| bid.cover.as_ref().is_some_and(|c| c.steel.is_some())) {
            return None;
        }
        // The ordinary book already covers every fulfillable shipment.
        // A held consignment may still be forwarded to this warehouse.
        if self.shipment_rows().any(|s| s.commodity == "steel" &&
            s.carriage.as_ref().is_some_and(|c| c.held && !c.returning)
            && self.receiving_market(s) == center) { return None; }
        bids.iter().filter_map(|bid| {
            let cover = bid.cover.as_ref()?;
            let shift = cover.steel.as_ref()?;
            if !cover.fallback || bid.landed_limit < price
                || buyers.get(&cover.firm) != Some(&cover.account)
                || shift.daily_milli <= 0 || shift.prepaid_milli < 0 || shift.working_centimes < 0 {
                return None;
            }
            // A prepaid kilogram can serve the first week only once. The
            // catalogue horizon and the ordinary market deficit both bind.
            let shortage = |days: f64| {
                (days * shift.daily_milli as f64 - shift.prepaid_milli as f64) / 1000. - stock
            };
            let weekly = shortage(cover.days.min(7.));
            let maximum = shortage(cover.days).min(need).min(incoming + one_slot);
            if weekly <= incoming || maximum <= weekly || maximum - incoming < 0.001
                || curve.fallback.iter().any(|&(_, amount, limit)|
                    limit == bid.landed_limit && amount >= maximum) { return None; }
            let request = SteelRequest {
                bid: bid.landed_limit, maximum, weekly,
                account: cover.account.clone(), firm: cover.firm.clone(),
                working: shift.working_centimes, rubber: cover.prior, spare: cover.cash,
            };
            (request.available(ledger) > 0).then_some(request)
        }).max_by(|a, b| a.bid.total_cmp(&b.bid).then_with(|| a.maximum.total_cmp(&b.maximum)))
    }
}
