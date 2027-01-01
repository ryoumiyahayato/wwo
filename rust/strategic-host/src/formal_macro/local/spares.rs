//! Segregated machinery lots. The producer's invoice has already cleared.
use super::*;

impl MacroEconomy {
    pub(crate) fn spare_hours(&self,center:&str,hours:f64)->f64 {
        hours-self.industrial_hours.get(center).copied().unwrap_or_default()
    }
    pub(crate) fn spare_output(&self,center:&str)->i64 {
        let made=self.industrial_output_milli.get(center).and_then(|m|m.get("machinery")).copied().unwrap_or(0);
        let reserved=self.local[center].named_origin_milli.get("machinery").copied().unwrap_or(0);
        (made-reserved).max(0)
    }

    // Callers verify the named works and its centre against the plant before payment.
    pub(crate) fn seal_spares(&mut self,center:&str,_maker:&str,n:i64) {
        *self.local.get_mut(center).unwrap().named_origin_milli.entry("machinery".into()).or_default()+=n;
        // Industrial integration adds self.record_machine_hold(center,Some(_maker),n)
        // here once for provenance only. Delivery and release never repeat this debit.
    }

    pub(crate) fn return_spares(&mut self,center:&str,n:i64) {
        let node=self.local.get_mut(center).unwrap();
        let units=n as f64/1000.;
        node.goods.get_mut("machinery").unwrap().add_local_output(units);
        self.markets.get_mut(&node.unit).unwrap().commodities.get_mut("machinery").unwrap().add_local_output(units);
    }

    pub(crate) fn deliver_spares(&mut self,center:&str,n:i64,cost:i64) {
        let node=self.local.get_mut(center).unwrap();
        let units=n as f64/1000.;
        node.history.fill(&mut self.trade_sequence,self.inputs.indexes["machinery"],
            cost as f64/units,units);
        node.record_paid_order("machinery",units);
        Self::update_producer_receipts(&mut self.producer_receipts,node,cost);
    }
}
