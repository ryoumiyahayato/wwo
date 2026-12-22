//! Independent quantity calculator. An unknown entry is not a zero.
#[derive(Clone, Copy, Debug, Default)]
pub struct Account {
    pub opening: Option<f64>,
    pub recipe_output: Option<f64>,
    pub explicit_primary_output: Option<f64>,
    pub generic_output: Option<f64>,
    pub transfer_in: Option<f64>,
    pub transfer_out: Option<f64>,
    pub dispatch: Option<f64>,
    pub arrivals: Option<f64>,
    pub industry: Option<f64>,
    pub households: Option<f64>,
    pub warehouse_loss: Option<f64>,
    pub closing: Option<f64>,
}

pub const ABS_TOLERANCE: f64 = 1e-12;

#[derive(Debug, PartialEq)]
pub enum Reconciliation {
    Incomplete,
    InvalidQuantity,
    Balanced { residual: f64 },
    OutOfBalance { residual: f64 },
}

impl Account {
    pub fn reconcile(&self) -> Reconciliation {
        let mut sum = Exact::default();
        let mut missing = false;
        for (value, sign) in [
            (self.opening, 1.), (self.recipe_output, 1.), (self.explicit_primary_output, 1.),
            (self.generic_output, 1.), (self.transfer_in, 1.), (self.transfer_out, -1.),
            (self.dispatch, -1.), (self.arrivals, 1.), (self.industry, -1.),
            (self.households, -1.), (self.warehouse_loss, -1.), (self.closing, -1.),
        ] {
            match value {
                Some(x) if x.is_finite() && x >= 0. => sum.add(sign * x),
                Some(_) => return Reconciliation::InvalidQuantity,
                None => missing = true,
            }
        }
        if missing { return Reconciliation::Incomplete; }
        let residual = sum.value();
        if !residual.is_finite() { return Reconciliation::InvalidQuantity; }
        if residual.abs() <= ABS_TOLERANCE { Reconciliation::Balanced { residual } }
        else { Reconciliation::OutOfBalance { residual } }
    }
}

// Nonoverlapping expansion: retain the exact low part of every sum.
// This measures the supplied rows' discrepancy; it does not infer any leg.
#[derive(Default)]
pub struct Exact(Vec<f64>);
impl Exact {
    pub fn add(&mut self, mut x: f64) {
        let mut n = 0;
        for i in 0..self.0.len() {
            let mut y = self.0[i];
            if x.abs() < y.abs() { std::mem::swap(&mut x, &mut y); }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0. { self.0[n] = lo; n += 1; }
            x = hi;
        }
        self.0.truncate(n);
        if x != 0. { self.0.push(x); }
    }
    pub fn value(&self) -> f64 { self.0.iter().rev().sum() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full() -> Account {
        Account { opening: Some(20.), recipe_output: Some(4.), explicit_primary_output: Some(3.),
            generic_output: Some(2.), transfer_in: Some(2.), transfer_out: Some(1.), dispatch: Some(3.),
            arrivals: Some(4.), industry: Some(5.), households: Some(6.), warehouse_loss: Some(1.),
            closing: Some(19.) }
    }

    #[test]
    fn all_independent_legs_balance() {
        assert_eq!(full().reconcile(), Reconciliation::Balanced { residual: 0. });
    }

    #[test]
    fn missing_is_not_zero() {
        assert_eq!(Account { industry: None, ..full() }.reconcile(), Reconciliation::Incomplete);
        assert_eq!(Account { industry: Some(0.), ..full() }.reconcile(),
            Reconciliation::OutOfBalance { residual: 5. });
    }

    #[test]
    fn opposing_market_errors_cannot_cancel() {
        let a = Account { closing: Some(20.), ..full() };
        let b = Account { closing: Some(18.), ..full() };
        assert_eq!(a.reconcile(), Reconciliation::OutOfBalance { residual: -1. });
        assert_eq!(b.reconcile(), Reconciliation::OutOfBalance { residual: 1. });
    }

    #[test]
    fn absolute_tolerance_is_not_loosened_for_large_shelves() {
        let row = Account { opening: Some(1e12), recipe_output: Some(0.), explicit_primary_output: Some(0.),
            generic_output: Some(1e-10), transfer_in: Some(0.), transfer_out: Some(0.), dispatch: Some(0.),
            arrivals: Some(0.), industry: Some(0.), households: Some(0.), warehouse_loss: Some(0.),
            closing: Some(1e12) };
        assert_eq!(row.reconcile(), Reconciliation::OutOfBalance { residual: 1e-10 });
        assert_eq!(Account { generic_output: Some(1e-13), ..row }.reconcile(),
            Reconciliation::Balanced { residual: 1e-13 });
    }

    #[test]
    fn bad_quantity_is_rejected_even_in_incomplete_row() {
        for q in [f64::INFINITY, f64::NAN, -1.] {
            assert_eq!(Account { opening: Some(q), ..Account::default() }.reconcile(),
                Reconciliation::InvalidQuantity);
        }
    }
}
