//! A booking explicitly naming an identified ship operator tenders coal
//! at the departure market. Unknown carriers keep the existing transport book.
use super::*;
use crate::{formal_ledger::PaymentLeg, tech_pm, transport::TransportMode};

pub(super) struct Bunker {
    carrier: String, unit: String, center: String, coal_kg: i64,
}
impl InitialWorld {
    pub(super) fn marine_manifest(&self, plan: &Plan, good: &str, milli: i64) -> io::Result<Option<Bunker>> {
        let route = plan.route();
        let Some(account) = route.carrier_account_id.as_deref() else { return Ok(None); };
        if !route.legs.iter().any(|l| l.mode == TransportMode::Shipping) { return Ok(None); }
        let Some(line) = self.enterprises.lines.values().find(|line| line.plant.recipe == "freight_network"
            && tech_pm::industrial::site_allows(line.plant.site().trim_start_matches("site:"), "freight_network.marine_compound")
            && line.plant.account() == account) else { return Ok(None); };
        if line.state.retrofit().is_some() || self.enterprises.stopped.contains(&line.plant.firm()) {
            return Err(invalid("船厂停航，无法承运。"));
        }
        let id = line.state.current_id();
        let id = if id == "freight_network" { "freight_network.marine_compound" } else { id };
        let hull = tech_pm::industrial::installed_hull(tech_pm::catalog().method(id)?)
            .ok_or_else(|| invalid("该机组不适用于海运。"))?;
        let active = self.freight.lots.values().filter(|lot| lot.carrier_account_id.as_deref() == Some(account)
            && matches!(lot.state, FreightState::InTransit { .. })).count();
        if active as i64 >= line.plant.daily_capacity { return Err(invalid("承运船舶尚未返航。")); }
        let network = self.transport.network();
        let shape = network.map_geometry()?;
        let mut km = 0.0;
        // Without a separate coaling receipt there is no free refuelling
        // between legs; a through bill must cover the entire sea passage.
        for leg in route.legs.iter().filter(|l| l.mode == TransportMode::Shipping) {
            let track = shape.tracks.get(&leg.segment_id).ok_or_else(|| invalid("缺少实测航路。"))?;
            let mut points = track.globe_points();
            let mut prev = points.next().ok_or_else(|| invalid("缺少航路里程。"))?;
            for next in points { km += crate::transport::map_data::distance_km(prev,next); prev = next; }
        }
        if !(0.0..=f64::from(u32::MAX)).contains(&km) { return Err(invalid("无有效航路里程。")); }
        let p = hull.passage(km.ceil() as u32, u32::MAX).ok_or_else(|| invalid("燃煤舱不足以走完本航程。"))?;
        let cargo = self.macro_economy.freight_mass(good)?.tonnes(milli as f64 / 1000.) * 1000.;
        if cargo > f64::from(p.payload_kg) { return Err(invalid("货物与航程燃煤合重超出船舶载重。")); }
        let port = &route.legs.iter().find(|l| l.mode == TransportMode::Shipping).unwrap().from;
        let unit = self.market_unit_at(port).ok_or_else(|| invalid("装煤港无市场。"))?.to_owned();
        let center = self.stock_center(&unit,port);
        Ok(Some(Bunker { carrier:account.into(), unit, center, coal_kg:i64::from(p.coal_kg) }))
    }

    pub(super) fn settle_marine_passage(&mut self, owner: &str, fare: i64, ticket: u64, fuel: Bunker) -> io::Result<()> {
        let payer = self.ledger.default_account(owner).ok_or_else(|| invalid("托运账户缺失。"))?.account_id.to_owned();
        let market = self.macro_economy.markets()[&fuel.unit].id.clone();
        let seller = Ledger::market_account_id(&market);
        let minute = self.clock.snapshot().total_minutes;
        let l = &mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&fuel.unit, &fuel.center, &[("coal",fuel.coal_kg)], |costs| {
            l.with_market_seller(&market, |b| b.batch_payment(&format!("marine_passage:{ticket}"), &[
                PaymentLeg{id:&format!("transport:fare:{ticket}"),from:&payer,to:TRANSPORT_ACCOUNT,
                    amount:fare,kind:"transport_fare",reference:&format!("transport:{ticket}")},
                PaymentLeg{id:&format!("marine_bunker:{ticket}"),from:&fuel.carrier,to:&seller,
                    amount:costs[0],kind:"goods",reference:"coal"}
            ], minute, &BTreeMap::new()))
        })
    }
}
