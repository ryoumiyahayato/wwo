use super::*;

impl MacroEconomy {
    // A 3.5 t machine set is invoiced once at production. The conversion
    // customer collects that output before it reaches the open hub shelf.
    pub(crate) fn truck_set_price(&self,center:&str)->Option<i64> {
        let node=self.local.get(center)?;
        let made=*self.industrial_output_milli.get(center)?.get("machinery")?;
        let reserved=node.named_origin_milli.get("machinery").copied().unwrap_or(0);
        if made-reserved<1000 {return None;}
        let cost=crate::formal_household::demand::precise_expense(1000,node.goods.get("machinery")?.ask_ticks() as u64);
        i64::try_from(cost).ok().filter(|n|(1..=MAX_AMOUNT).contains(n))
    }

    pub(crate) fn hold_truck_set(&mut self,center:&str) {
        *self.local.get_mut(center).unwrap().named_origin_milli.entry("machinery".into()).or_default()+=1000;
    }

    pub(crate) fn release_truck_set(&mut self,center:&str) {
        let node=self.local.get_mut(center).expect("reserved machine works");
        node.goods.get_mut("machinery").unwrap().receive_local_haul(1.);
        self.markets.get_mut(&node.unit).unwrap().commodities.get_mut("machinery").unwrap().receive_local_haul(1.);
    }

    pub(crate) fn collect_truck_set(&mut self,center:&str,price:i64) {
        let node=self.local.get_mut(center).expect("quoted machine works");
        node.history.fill(&mut self.trade_sequence,self.inputs.indexes["machinery"],
            price as f64,1.);
        node.record_paid_order("machinery",1.);
        Self::update_producer_receipts(&mut self.producer_receipts,node,price);
    }
}
