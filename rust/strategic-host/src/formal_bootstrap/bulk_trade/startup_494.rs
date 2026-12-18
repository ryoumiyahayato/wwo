//! An opening quote is not a shipment, a wage delegation, or a new balance.
use super::*;

#[derive(serde::Deserialize)]
struct FirstLot {
    firm: String,
    market: String,
    good: String,
    deficit: String,
    group: String,
}

#[derive(serde::Deserialize)]
struct OpeningWage {
    firm: String,
    wage: i64,
}

#[derive(Debug)]
pub(crate) struct FirstLotQuote {
    pub firm: String,
    pub seller: Option<String>,
    pub cost: Option<i64>,
    pub arrival_minute: Option<i64>,
    pub status: &'static str,
}

impl InitialWorld {
    /// Computes the direct annex candidates against live stock, senior
    /// demand, current policies, calendars and the firm's own available
    /// balance. This never sets a plant ready: a binding first-lot receipt
    /// needs a firm-specific purchaser, not an OpenMarket warehouse order.
    pub(crate) fn build494_quote_first_lots(&mut self) -> io::Result<Vec<FirstLotQuote>> {
        let pending: Vec<FirstLot> = serde_json::from_str(include_str!(
            "../../../../../data/formal/build494/firms.json"
        ))?;
        let wages: Vec<OpeningWage> = serde_json::from_str(include_str!(
            "../../../../../data/formal/build494/wages.json"
        ))?;
        let wages: BTreeMap<_, _> = wages.into_iter()
            .map(|r| (format!("firm:{}",r.firm),r.wage)).collect();
        let Some(book) = self.administrative_market_book() else { return Ok(Vec::new()) };
        let inbound = self.inbound_book();
        let mut offers = Vec::new();
        match_quotes(self, book, &self.trade_policy(), None, None,
            Some(&mut offers), None, None, Some(&inbound));
        let roster: BTreeMap<_, _> = self.factory_roster().into_iter()
            .map(|(firm, _, owner)| (firm,owner)).collect();
        let mut firms: Vec<_> = pending.into_iter()
            .filter(|r| matches!(r.group.as_str(), "D" | "H")).collect();
        // One deterministic plan for sibling sites sharing a payer, not one
        // full wallet per site or one copy of a seller's shelf per inquiry.
        firms.sort_unstable_by(|a,b| (a.group != "H",&a.firm).cmp(&(b.group != "H",&b.firm)));
        let mut account_headroom = BTreeMap::new();
        let mut offered_stock = BTreeMap::<usize, f64>::new();
        let now = self.clock.snapshot().total_minutes;
        let mut results = Vec::new();
        for row in firms {
            let mut result = FirstLotQuote { firm: format!("firm:{}",row.firm),
                seller: None, cost: None, arrival_minute: None, status: "NO_MATERIAL" };
            let need_milli = row.deficit.split('/').next()
                .and_then(|n| n.trim().parse::<i64>().ok()).filter(|&n| n > 0)
                .ok_or_else(||crate::formal_save::invalid("invalid first-lot annex quantity"))?;
            let quantity = need_milli as f64 / 1000.;
            let available = roster.get(&result.firm).and_then(|owner| self.ledger.default_account(owner));
            let (account, available) = available.map(|a| (a.account_id.to_owned(), a.available.max(0)))
                .unwrap_or_default();
            // No eligibility from the common market's receipts, frozen
            // collateral, unsigned loan proceeds, future invoices or notes.
            let available = *account_headroom.entry(account.clone()).or_insert(available);
            let must_keep = wages.get(&result.firm).copied().or_else(|| {
                self.industrial_plants().find(|(plant,_)| plant.firm() == result.firm)
                    .map(|(plant,_)| {
                        let per_batch = self.macro_economy.industrial_wage_bill(
                            plant, &row.market, plant.workers_per_batch, 10_000,
                        );
                        7_i64.saturating_mul((plant.daily_capacity as f64 * per_batch).round() as i64)
                    })
            }).unwrap_or(i64::MAX);
            let free = available.saturating_sub(must_keep).max(0);
            let mut best: Option<(i64,i64,&Offer)> = None;
            for offer in offers.iter().filter(|o| !o.aggregate && o.destination.pool.stock == row.market
                && o.good.as_str() == row.good && o.supply >= quantity) {
                let used = offered_stock.get(&offer.source).copied().unwrap_or_default();
                if offer.supply - used + 1e-9 < quantity { continue; }
                result.status = "NO_PATH";
                let Some(path) = self.transport.bulk_route_for_load(
                    &offer.origin.place, &offer.destination.place, offer.modes, offer.mass.slots(quantity)?
                ) else { continue };
                // D means a single direct leg; the historical jute site H
                // may use a real intermodal path but is never relocated.
                if row.group == "D" && path.lines.len() != 1 { continue; }
                if free == 0 {
                    result.status = "NO_PAYER";
                    continue;
                }
                let limit = LotLimit { amount: quantity, mass: offer.mass, ask: offer.ask,
                    capital: free as f64, budget: free, separate: 0, whole_units: false };
                let Some(lot) = limit.quote_at(self,&path,now,|v| offer.duties(v))? else {
                    result.status = "NO_FUNDED_SLOT";
                    continue;
                };
                if lot.units + 1e-9 < quantity || lot.landed as f64 >= offer.bid * quantity {
                    result.status = "NO_WHOLE_PROFITABLE_LOT";
                    continue;
                }
                let arrival = lot.plan.arrival_minute();
                if best.is_none_or(|(cost,eta,old)|
                    (lot.landed,arrival,&offer.origin.pool.stock) < (cost,eta,&old.origin.pool.stock)) {
                    best = Some((lot.landed,arrival,offer));
                }
            }
            if let Some((cost,eta,offer)) = best {
                *offered_stock.entry(offer.source).or_default() += quantity;
                *account_headroom.get_mut(&account).expect("registered quote headroom") -= cost + must_keep;
                result.seller = Some(offer.origin.pool.stock.clone());
                result.cost = Some(cost);
                result.arrival_minute = Some(eta);
                result.status = "QUOTED_NOT_RESERVED";
            }
            results.push(result);
        }
        Ok(results)
    }
}


#[derive(Debug)]
pub(crate) struct OpeningPaycheckCapacity {
    pub firm: String,
    pub payer: Option<String>,
    pub nominal_wage: i64,
    pub own_cash_observed_capacity: i64,
    pub days_observed: i64,
    pub historical_zero_cash_but_worked: bool,
}

impl InitialWorld {
    /// Each due day receives a single pass through legally distinct payers.
    /// Senior accrued obligations get first claim. This is a funding-limit
    /// evaluation only; a capacity row is never posted as wages or capital.
    pub(crate) fn build494_opening_paycheck_capacity(&self) -> io::Result<Vec<OpeningPaycheckCapacity>> {
        #[derive(serde::Deserialize)]
        struct Pressure { firm: String, wage: i64, cash: i64, baseline_d1_batches: i64 }
        let rows: Vec<Pressure> = serde_json::from_str(include_str!(
            "../../../../../data/formal/build494/wages.json"
        ))?;
        let roster: BTreeMap<_, _> = self.factory_roster().into_iter()
            .map(|(firm, _, owner)| (firm,owner)).collect();
        let mut free = BTreeMap::new();
        let mut plan = BTreeMap::new();
        for row in rows {
            let firm = format!("firm:{}",row.firm);
            let account = roster.get(&firm).and_then(|owner| self.ledger.default_account(owner));
            if let Some(account) = account.as_ref() {
                free.entry(account.account_id.to_owned()).or_insert_with(|| {
                    let senior = i64::try_from(self.wages.unpaid_for(account.account_id)).unwrap_or(i64::MAX);
                    account.available.saturating_sub(senior).max(0)
                });
            }
            let result = OpeningPaycheckCapacity { firm: firm.clone(),
                payer: account.map(|a|a.account_id.to_owned()), nominal_wage: row.wage,
                own_cash_observed_capacity: 0, days_observed: 0,
                historical_zero_cash_but_worked: row.cash == 0 && row.baseline_d1_batches > 0 };
            plan.insert(firm,result);
        }
        for day in 1..=7 {
            for row in plan.values_mut().filter(|r|r.days_observed == day-1) {
                let Some(left) = row.payer.as_ref().and_then(|id|free.get_mut(id)) else { continue; };
                let due = row.nominal_wage * day / 7 - row.nominal_wage * (day-1) / 7;
                if *left >= due {
                    *left -= due;
                    row.own_cash_observed_capacity += due;
                    row.days_observed = day;
                }
            }
        }
        Ok(plan.into_values().collect())
    }
}
