//! Bounded weighted-average cost of the physical stock owned by each catchment.
//! These records are not cash. An unpaid claim, unsold stock or a consignment in
//! transit cannot consume profit earned by selling a different physical good.
use super::{invalid, CommodityState, LocalMarket};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

fn zero(x: &f64) -> bool { *x == 0. }

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProductionCosts {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) stock: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) in_transit: f64,
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) receivables: f64,
    /// COGS matched to LocalMarket.sales, cleared with that income window.
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) realized: f64,
    /// Earlier aggregate-only slots cannot identify which goods bore this cost.
    /// Preserve the disclosure, but never offset new goods' profit with it.
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) legacy_unallocated: f64,
    /// Actual inventory removed without a sale (for example requisition).
    #[serde(default, skip_serializing_if = "zero")]
    pub(super) written_off: f64,
    /// The existing daily industrial phase has consumed inputs and paid a net
    /// firm surplus, but will put its output on the shelf at the local close.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) staged: BTreeMap<String, f64>,
    /// Allocation weights for that phase's wages, not yet a paid asset cost.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) payroll: BTreeMap<String, f64>,
}

fn valid(x: f64) -> bool { x.is_finite() && x >= 0. }

fn add(a: f64, b: f64) -> io::Result<f64> {
    let sum = a + b;
    if !valid(a) || !valid(b) || !valid(sum) {
        return Err(invalid("invalid physical inventory cost"));
    }
    Ok(sum)
}

fn add_to(map: &mut BTreeMap<String, f64>, good: &str, value: f64) -> io::Result<()> {
    if value == 0. { return Ok(()); }
    let value = add(map.get(good).copied().unwrap_or(0.), value)?;
    map.insert(good.into(), value);
    Ok(())
}

fn allocate(amount: f64, weights: &[(String, f64)]) -> io::Result<Vec<(String, f64)>> {
    if !valid(amount) || weights.iter().any(|(_, w)| !valid(*w)) {
        return Err(invalid("invalid output cost allocation"));
    }
    let total = weights.iter().try_fold(0., |sum, (_, w)| add(sum, *w))?;
    if amount == 0. { return Ok(Vec::new()); }
    if total <= 0. { return Err(invalid("paid production has no physical output")); }
    let positive: Vec<_> = weights.iter().filter(|(_, w)| *w > 0.).collect();
    let mut remaining = amount;
    let mut result = Vec::with_capacity(positive.len());
    let count = positive.len();
    for (index, (good, weight)) in positive.into_iter().enumerate() {
        let part = if index + 1 == count { remaining }
            else { (amount * (*weight / total)).min(remaining) };
        result.push((good.clone(), part));
        remaining -= part;
    }
    Ok(result)
}

impl ProductionCosts {
    pub(super) fn assets(&self) -> io::Result<f64> {
        self.stock.values().chain(self.staged.values()).copied()
            .chain([self.in_transit, self.receivables, self.legacy_unallocated])
            .try_fold(0., add)
    }

    pub(super) fn validate(&self, goods: &BTreeMap<String, CommodityState>,
        receivable_amount: i64, sales: f64) -> io::Result<()> {
        if [self.in_transit, self.receivables, self.realized,
            self.legacy_unallocated, self.written_off].into_iter().any(|v| !valid(v))
            || self.stock.iter().chain(&self.staged).chain(&self.payroll)
                .any(|(g, v)| !goods.contains_key(g) || !valid(*v) || *v == 0.)
            || self.stock.iter().any(|(g, cost)| *cost > 0. && goods[g].inventory <= 0.)
            || self.receivables > 0. && receivable_amount <= 0
            || self.realized > 0. && sales <= 0.
            // These are an atomic daily production phase, just like the
            // existing industrial_output_milli/payroll buffers, not a save point.
            || !self.staged.is_empty() || !self.payroll.is_empty() {
            return Err(invalid("invalid saved physical inventory costs"));
        }
        self.assets()?;
        Ok(())
    }

    pub(super) fn add_stock(&mut self, good: &str, paid: f64) -> io::Result<()> {
        add_to(&mut self.stock, good, paid)
    }

    /// Use the same pre-withdrawal physical shelf as the actual goods movement.
    /// Unknown opening stock has zero recorded basis; no current price is used
    /// to invent a historical purchase. A full withdrawal takes the exact residue.
    pub(super) fn take_stock(&mut self, good: &str, inventory: f64, quantity: f64) -> io::Result<f64> {
        if !valid(inventory) || !valid(quantity)
            || quantity > inventory + inventory.max(1.) * 1e-12 {
            return Err(invalid("inventory cost withdrawal exceeds physical stock"));
        }
        let basis = self.stock.get(good).copied().unwrap_or(0.);
        if !valid(basis) { return Err(invalid("invalid stock cost basis")); }
        if quantity == 0. || basis == 0. { return Ok(0.); }
        if inventory <= 0. { return Err(invalid("costed stock has no physical quantity")); }
        let removed = if quantity >= inventory { basis } else { basis * (quantity / inventory) };
        let remaining = (basis - removed).max(0.);
        if remaining == 0. { self.stock.remove(good); }
        else { self.stock.insert(good.into(), remaining); }
        Ok(removed)
    }

    pub(super) fn cash_sale(&mut self, good: &str, inventory: f64, quantity: f64) -> io::Result<()> {
        let cost = self.take_stock(good, inventory, quantity)?;
        self.realized = add(self.realized, cost)?;
        Ok(())
    }

    pub(super) fn credit_sale(&mut self, good: &str, inventory: f64, quantity: f64) -> io::Result<()> {
        let cost = self.take_stock(good, inventory, quantity)?;
        self.receivables = add(self.receivables, cost)?;
        Ok(())
    }

    /// Claims are fungible in the same clearing pool. A partial redemption
    /// releases the same fraction of its cost, never costs of unsold goods.
    pub(super) fn redeem(&mut self, claims_before: i64, paid: i64) -> io::Result<()> {
        if paid < 0 || claims_before < paid {
            return Err(invalid("invalid costed claim redemption"));
        }
        if paid == 0 { return Ok(()); }
        let cost = if paid == claims_before { self.receivables }
            else { self.receivables * (paid as f64 / claims_before as f64) };
        self.realized = add(self.realized, cost)?;
        self.receivables = (self.receivables - cost).max(0.);
        Ok(())
    }

    pub(super) fn dispatch_purchase(&mut self, paid: f64) -> io::Result<()> {
        self.in_transit = add(self.in_transit, paid)?;
        Ok(())
    }

    pub(super) fn arrive(&mut self, good: &str, paid: f64) -> io::Result<()> {
        if !valid(paid) || paid > self.in_transit + self.in_transit.max(1.) * 1e-12 {
            return Err(invalid("delivered cost exceeds paid goods in transit"));
        }
        self.add_stock(good, paid)?;
        self.in_transit = (self.in_transit - paid).max(0.);
        Ok(())
    }

    pub(super) fn write_off(&mut self, good: &str, inventory: f64, quantity: f64) -> io::Result<()> {
        let cost = self.take_stock(good, inventory, quantity)?;
        self.written_off = add(self.written_off, cost)?;
        Ok(())
    }

    pub(super) fn add_output(&mut self, cost: f64, weights: &[(String, f64)]) -> io::Result<()> {
        for (good, amount) in allocate(cost, weights)? { self.add_stock(&good, amount)?; }
        Ok(())
    }

    pub(super) fn stage_output(&mut self, cost: f64, payroll: f64,
        weights: &[(String, f64)]) -> io::Result<()> {
        for (good, amount) in allocate(cost, weights)? { add_to(&mut self.staged, &good, amount)?; }
        for (good, amount) in allocate(payroll, weights)? { add_to(&mut self.payroll, &good, amount)?; }
        Ok(())
    }

    pub(super) fn finish_output(&mut self, paid_wages: f64,
        fallback: &[(String, f64)]) -> io::Result<()> {
        let weights: Vec<_> = if self.payroll.is_empty() { fallback.to_vec() }
            else { self.payroll.iter().map(|(g, w)| (g.clone(), *w)).collect() };
        // Wage amounts are clipped against the actual till once, before output
        // costing. Never capitalize an unpaid planned wage.
        let wages = allocate(paid_wages, &weights)?;
        for (good, amount) in std::mem::take(&mut self.staged) {
            self.add_stock(&good, amount)?;
        }
        for (good, amount) in wages { self.add_stock(&good, amount)?; }
        self.payroll.clear();
        Ok(())
    }
}

impl LocalMarket {
    /// Non-cash balances only. Indexes: stock (including atomic staged output),
    /// transit, receivable cost, current sales COGS, unallocated legacy cost,
    /// cumulative inventory write-offs, and the reported remaining asset total.
    pub(crate) fn production_cost_totals(&self) -> [f64; 7] {
        if let Some(costs) = &self.production_costs {
            [costs.stock.values().chain(costs.staged.values()).sum(),
                costs.in_transit, costs.receivables, costs.realized,
                costs.legacy_unallocated, costs.written_off, self.unrecovered_production_cost]
        } else {
            [0., 0., 0., 0., self.unrecovered_production_cost, 0., self.unrecovered_production_cost]
        }
    }

    /// A daily/native checkpoint must be outside the existing atomic industrial
    /// output phase. No inventory, pending income or cost amount is changed here.
    pub(crate) fn validate_production_costs(&self) -> io::Result<()> {
        if !valid(self.unrecovered_production_cost) {
            return Err(invalid("invalid reported production cost assets"));
        }
        if let Some(costs) = &self.production_costs {
            costs.validate(&self.goods, self.receipts_due, self.sales)?;
            let total = costs.assets()?;
            if (total - self.unrecovered_production_cost).abs() > total.max(1.) * 1e-9 {
                return Err(invalid("recorded stock costs disagree with remaining cost assets"));
            }
        }
        Ok(())
    }

    /// Used before a real external payment: a failure leaves the cost book and
    /// physical goods unchanged. The map is bounded by the commodity catalogue.
    pub(super) fn cost_book(&self) -> ProductionCosts {
        self.production_costs.clone().unwrap_or_else(|| ProductionCosts {
            legacy_unallocated: self.unrecovered_production_cost, ..Default::default()
        })
    }

    pub(super) fn apply_cost_book(&mut self, book: ProductionCosts) -> io::Result<()> {
        let assets = book.assets()?;
        self.unrecovered_production_cost = assets;
        self.production_costs = Some(book);
        Ok(())
    }

    pub(super) fn costs_mut(&mut self) -> &mut ProductionCosts {
        let legacy = self.unrecovered_production_cost;
        self.production_costs.get_or_insert_with(|| ProductionCosts {
            legacy_unallocated: legacy, ..Default::default()
        })
    }

    pub(super) fn refresh_cost_balance(&mut self) {
        self.unrecovered_production_cost = self.costs_mut().assets()
            .expect("physical cost transfers preserve finite nonnegative assets");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) { assert!((a-b).abs() < 1e-8, "{a} != {b}"); }

    #[test]
    fn unsold_goods_and_long_transit_do_not_erase_another_goods_realized_profit() {
        let mut book = ProductionCosts::default();
        book.add_stock("cotton_cloth", 200.).unwrap();
        book.add_stock("bread", 60.).unwrap();
        book.dispatch_purchase(500.).unwrap();
        let original_assets = book.assets().unwrap();
        book.cash_sale("bread", 1., 1.).unwrap();
        close(book.realized, 60.);
        close(100. - book.realized, 40.);
        close(book.assets().unwrap(), original_assets - 60.);
        close(book.stock["cotton_cloth"], 200.);
        close(book.in_transit, 500.);
        // This funded 40-unit draw leaves P800 + unsold cloth200. The other
        // purchase remains a paid consignment, not an invented new expense.
    }

    #[test]
    fn paid_wage_and_partial_sale_loop_releases_only_profit_not_unsold_crop_cost() {
        let mut book = ProductionCosts::default();
        let mut stock = 20.;
        book.add_stock("maize", 20. * 72.).unwrap();
        let mut producer = 2_000. - 20. * 72.;
        let mut owners = 0.;
        // A bounded unit cashbook exercises the exact formerly locked loop:
        // existing P pays 72, workers actually spend those 72 to buy .72 unit
        // at 100, and the actual sold share carries 51.84 cost, not all 1,512.
        for _ in 0..5 {
            producer -= 72.;
            let mut workers = 72.;
            stock += 1.;
            book.add_output(72., &[("maize".into(), 100.)]).unwrap();
            producer += workers;
            let sale = workers;
            workers = 0.;
            book.cash_sale("maize", stock, sale / 100.).unwrap();
            stock -= sale / 100.;
            let draw = sale - std::mem::take(&mut book.realized);
            close(draw, 20.16);
            assert!(producer >= draw);
            producer -= draw;
            owners += draw;
            close(book.stock["maize"], stock * 72.);
            close(producer + book.assets().unwrap(), 2_000.);
            close(producer + workers + owners, 560.);
        }
    }

    #[test]
    fn processing_transfers_input_basis_and_paid_surplus_without_double_invoicing() {
        let mut book = ProductionCosts::default();
        book.add_stock("coal", 200.).unwrap();
        let input = book.take_stock("coal", 10., 4.).unwrap();
        close(input, 80.);
        // 30 is the actual net firm payment. 50 is only a wage allocation
        // until the real till pays it at the existing daily close.
        book.stage_output(input + 30., 50.,
            &[("steel".into(), 300.), ("slag".into(), 100.)]).unwrap();
        close(book.assets().unwrap(), 230.);
        close(book.staged["steel"], 82.5);
        book.finish_output(50., &[("steel".into(), 300.), ("slag".into(), 100.)]).unwrap();
        close(book.assets().unwrap(), 280.);
        close(book.stock["steel"], 120.);
        close(book.stock["slag"], 40.);
        close(book.stock["coal"], 120.);
        assert!(book.staged.is_empty() && book.payroll.is_empty());
        let steel = book.take_stock("steel", 3., 1.5).unwrap();
        book.add_output(steel + 10., &[("machinery".into(), 200.)]).unwrap();
        close(book.assets().unwrap(), 290.);
        close(book.stock["machinery"], 70.);
        // The known input cost moves forward through another real process.
        // Neither an input's spot quote nor the whole factory invoice is added.
    }

    #[test]
    fn partial_claim_cash_redemption_matches_cost_and_requisition_is_a_loss() {
        let mut book = ProductionCosts::default();
        book.add_stock("wheat", 200.).unwrap();
        book.credit_sale("wheat", 10., 4.).unwrap();
        close(book.receivables, 80.);
        close(book.assets().unwrap(), 200.);
        book.redeem(100, 25).unwrap();
        close(book.realized, 20.);
        close(book.receivables, 60.);
        close(book.assets().unwrap(), 180.);
        assert!(book.redeem(75, 76).is_err());
        book.redeem(75, 75).unwrap();
        close(book.realized, 80.);
        close(book.receivables, 0.);
        book.write_off("wheat", 6., 2.).unwrap();
        close(book.stock["wheat"], 80.);
        close(book.written_off, 40.);
        close(book.realized, 80.);
        close(book.assets().unwrap(), 80.);
    }
}
