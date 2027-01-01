use super::*;

impl MacroEconomy {
    // This steel is already invoiced at dispatch. The buyer pays the
    // selling market, just as for shelf steel, before the evening release.
    pub(crate) fn steel_at_mill(&self, center:&str, milli:i64, hours:f64, labor:f64) -> Option<i64> {
        let node=self.local.get(center)?;
        let pending=*self.industrial_output_milli.get(center)?.get("steel")?;
        let booked=node.named_origin_milli.get("steel").copied().unwrap_or_default();
        if pending-booked<milli || milli<=0
            || labor-self.industrial_hours.get(center).copied().unwrap_or_default()<hours {return None;}
        let cost=crate::formal_household::demand::precise_expense(milli as u64,
            node.goods.get("steel")?.ask_ticks() as u64);
        i64::try_from(cost).ok().filter(|&n|(1..=crate::formal_ledger::MAX_AMOUNT).contains(&n))
    }

    pub(crate) fn take_mill_steel(&mut self, center:&str, milli:i64, cost:i64) {
        let node=self.local.get_mut(center).unwrap();
        // The customer collects at the mill. Exclude these kilos from the
        // hub release without scheduling another consignment on short_legs.
        *node.named_origin_milli.entry("steel".into()).or_default()+=milli;
        let qty=milli as f64/1000.;
        node.history.fill(&mut self.trade_sequence,self.inputs.indexes["steel"],
            node.goods["steel"].ask_ticks() as f64 / PRICE_SCALE as f64,qty);
        node.record_paid_order("steel",qty);
        Self::update_producer_receipts(&mut self.producer_receipts,node,cost);
    }
}
