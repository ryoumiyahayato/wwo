//! Only a named public industrial bus can export. No load can draw
//! electricity from the previous day or from a household-only circuit.
use super::*;
const POWER:&str="electricity_service";

impl MacroEconomy {
    pub(crate) fn bus_kwh(&self,center:&str)->i64 {
        self.local.get(center).and_then(|n|n.goods.get(POWER))
            .map_or(0,|s|(s.inventory.max(0.)*1000.).floor() as i64)
    }

    pub(crate) fn public_kwh(&self,center:&str)->i64 {
        let made=self.industrial_output_milli.get(center).and_then(|m|m.get(POWER)).copied().unwrap_or(0);
        let Some(node)=self.local.get(center) else {return 0};
        let aggregate=self.markets[&node.unit].commodities.get(POWER)
            .map_or(0,|s|(s.inventory.max(0.)*1000.).floor() as i64);
        let off_bus=node.named_origin_milli.get(POWER).copied().unwrap_or(0);
        self.bus_kwh(center).min(aggregate).min(made.saturating_sub(off_bus)).max(0)
    }

    // Temporarily connect exactly one industrial shift. The existing process
    // settles its input cost and subtracts actual kWh from both inventories.
    // Return the unused part to the original bus. Only the loss is additional.
    pub(crate) fn bridge_kwh(&mut self,source:&str,sink:&str,net:i64,loss:i64) {
        let sender=self.local.get_mut(source).unwrap();
        sender.goods.get_mut(POWER).unwrap().inventory-=(net+loss) as f64/1000.;
        self.markets.get_mut(&sender.unit).unwrap().commodities.get_mut(POWER).unwrap().inventory-=loss as f64/1000.;
        self.local.get_mut(sink).unwrap().goods.get_mut(POWER).unwrap().inventory+=net as f64/1000.;
    }
}
