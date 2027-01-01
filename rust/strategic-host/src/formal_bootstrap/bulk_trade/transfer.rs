//! Domain entry points for an already authorized instruction. There is no
//! player command, budget grant or automatic non-market dispatcher here.
use super::InitialWorld;
use crate::{
    formal_macro::{Cargo, SettlementMode},
    formal_save::invalid,
    transport::operations::Traffic,
};
#[cfg(test)]
use crate::{formal_bootstrap::market_party::OrgId, formal_macro::Agreement};
use std::io;

impl InitialWorld {
    #[cfg(test)]
    pub(crate) fn dispatch_reference(&mut self, seller: &OrgId, buyer: &OrgId, good: &str,
        milli: i64, unit_centimes: i64) -> io::Result<()> {
        let terms = Agreement {
            seller: self.market_firm(seller)?,
            buyer: self.market_firm(buyer)?,
            unit_centimes,
        };
        let places = [seller, buyer].map(|id| self.organization(id.as_str()).unwrap().place.clone());
        let value = terms.invoice(milli)?;
        self.transfer_stock(places, good, milli, value, SettlementMode::InternalReference(Box::new(terms)))
    }

    pub(crate) fn dispatch_allocation(&mut self, from: &str, to: &str, good: &str, milli: i64) -> io::Result<()> {
        self.transfer_stock([from.into(), to.into()], good, milli, 0, SettlementMode::DirectAllocation)
    }

    fn transfer_stock(&mut self, places: [String; 2], good: &str, milli: i64, value: i64,
        settlement: SettlementMode) -> io::Result<()> {
        let endpoint = |place: &str| -> io::Result<_> {
            let unit = self.market_unit_at(place).ok_or_else(|| invalid("missing transfer market"))?;
            let stock = self.stock_center(unit, place);
            let station = stock.strip_prefix("market:center:").or_else(|| self.transport.network().area_node(unit))
                .ok_or_else(|| invalid("missing transfer station"))?.to_owned();
            let terminal = self.transport.freight_terminal(&station).ok_or_else(|| invalid("no freight service"))?;
            if self.transport.freight_unit(&station) != Some(unit) { return Err(invalid("wrong freight unit")); }
            Ok((unit.to_owned(), stock, station, terminal.to_owned()))
        };
        let (origin, source, from, start) = endpoint(&places[0])?;
        let (receiver, destination, to, end) = endpoint(&places[1])?;
        let centers = [from, to];
        let policy = self.trade_policy();
        let modes = policy.modes_for_good(&origin, &receiver, Some(&centers), good).ok_or_else(|| invalid("restricted transfer"))?;
        let mass = self.macro_economy.freight_mass(good)?;
        let slots = mass.slots_milli(milli)?;
        let now = self.clock.snapshot().total_minutes;
        let plan = self.transport.quote_weighed(&start,&end,None,modes,slots,now,Traffic::Trade,Some(mass.grams_milli(milli)?))?;
        let duty = (!matches!(settlement, SettlementMode::DirectAllocation)).then(||
            policy.duties(self, (&origin, &receiver), (&centers[0], &centers[1]), good, value));
        let cargo = Cargo {
            origin: &origin, receiver: &receiver, commodity: good, units: milli as f64 / 1000.,
            centers: Some(centers), stock_markets: Some([source, destination]),
        };
        // A signed reference or direct transfer does not draw a market
        // grant. Only the auction supplies a voucher for public purchases.
        self.macro_economy.dispatch_order(cargo, plan, settlement, value,
            &mut self.transport, &mut self.ledger, now, duty, None)
    }
}
