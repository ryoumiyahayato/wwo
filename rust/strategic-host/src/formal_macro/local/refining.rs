use super::*;

impl MacroEconomy {
    // The refinery buys back a cut of its own invoiced shift from the market.
    // It cannot draw from yesterday's shelves or a short-haul consignment.
    pub(crate) fn refinery_cut(&self,center:&str,labor:f64,hours:i64)->Option<i64> {
        let node=self.local.get(center)?;
        let pending=self.industrial_output_milli.get(center)?.get("kerosene")?;
        let taken=node.named_origin_milli.get("kerosene").copied().unwrap_or_default();
        if pending-taken<1000 || labor-self.industrial_hours.get(center).copied().unwrap_or_default()<hours as f64 {return None;}
        i64::try_from(crate::formal_household::demand::precise_expense(1000,node.goods.get("kerosene")?.ask_ticks() as u64))
            .ok().filter(|n|*n>0)
    }

    pub(crate) fn take_refinery_cut(&mut self,center:&str,cost:i64) {
        let node=self.local.get_mut(center).unwrap();
        *node.named_origin_milli.entry("kerosene".into()).or_default()+=1000;
        node.history.fill(&mut self.trade_sequence,self.inputs.indexes["kerosene"],
            node.goods["kerosene"].ask_ticks() as f64/PRICE_SCALE as f64,1.);
        node.record_paid_order("kerosene",1.);
        Self::update_producer_receipts(&mut self.producer_receipts,node,cost);
    }
}
