//! A booking explicitly naming an identified ship operator tenders its installed fuel
//! at the departure market. Unknown carriers keep the existing transport book.
use super::*;
use crate::{formal_ledger::PaymentLeg, tech_pm, transport::TransportMode};

pub(super) struct Bunker {
    pub(super) carrier: String, pub(super) owner: String, pub(super) unit: String, pub(super) center: String, pub(super) fuel_kg: i64, pub(super) good: &'static str,
}
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn occupied_merchant_hulls(&self, account: &str) -> usize {
        self.freight.lots.values().chain(self.military_depot_freight())
            .filter(|lot| lot.carrier_account_id.as_deref() == Some(account)
                && matches!(lot.state, FreightState::InTransit { .. })).count()
    }

    pub(super) fn marine_manifest(&self, plan: &Plan, good: &str, milli: i64) -> io::Result<Option<Bunker>> {
        let route = plan.route();
        let named_vessel = plan.steam_vessel().is_some();
        if !route.legs.iter().any(|l| l.mode == TransportMode::Shipping) {
            return if named_vessel { Err(invalid("该托运单没有蒸汽船海运航段。")) } else { Ok(None) };
        }
        let Some(account) = route.carrier_account_id.as_deref() else {
            return if named_vessel { Err(invalid("蒸汽船托运需要已登记的承运商。")) } else { Ok(None) };
        };
        let Some(line) = self.enterprises.lines.values().find(|line| line.plant.recipe == "freight_network"
            && tech_pm::industrial::site_allows(line.plant.registered_key(), "freight_network.marine_compound")
            && line.plant.account() == account) else {
            return if named_vessel { Err(invalid("该承运商未登记海运船舶。")) } else { Ok(None) };
        };
        if line.state.retrofit().is_some() || self.enterprises.stopped.contains(&line.plant.firm()) {
            return Err(invalid("船厂停航，无法承运。"));
        }
        // A general freight bill is not a commissioned marine engine. Only
        // the installed hull produced by a funded conversion can be booked.
        let hull = tech_pm::industrial::installed_hull(tech_pm::catalog().method(line.state.current_id())?)
            .ok_or_else(|| invalid("承运商尚未装妥可用于本航次的船舶机组。"))?;
        let active = self.occupied_merchant_hulls(account);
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
        let km = km.ceil() as u32;
        let mut p = hull.passage(km, u32::MAX).ok_or_else(|| invalid("燃料舱不足以走完本航程。"))?;
        if let Some((profile_coal, profile_payload)) = self.transport.catalogued_passage(plan, km)? {
            // A named catalogue ship has measured coal bunkers. It cannot
            // stand in for an oil-fired hull without its own refit evidence.
            if hull.fuel() != "coal" { return Err(invalid("指定船型与已装燃料舱不符。")); }
            // These are two bounds on one fuel bill. The installed bunker
            // still limits real paid coal; extra fuel displaces cargo.
            p.fuel_kg = p.fuel_kg.max(profile_coal);
            p.payload_kg = hull.payload_with_fuel(p.fuel_kg)
                .ok_or_else(|| invalid("燃料舱不足以走完本航程。"))?
                .min(profile_payload.saturating_sub(p.fuel_kg - profile_coal));
        }
        if !self.macro_economy.freight_mass(good)?.fits_payload_kg(milli, p.payload_kg) {
            return Err(invalid("货物与航程燃料合重超出船舶载重。"));
        }
        let port = &route.legs.iter().find(|l| l.mode == TransportMode::Shipping).unwrap().from;
        let unit = self.market_unit_at(port).ok_or_else(|| invalid("装料港无市场。"))?.to_owned();
        let center = self.stock_center(&unit,port);
        Ok(Some(Bunker { carrier:account.into(), owner:line.plant.firm(), unit, center, fuel_kg:i64::from(p.fuel_kg), good:hull.fuel() }))
    }

    pub(super) fn settle_marine_passage(&mut self, owner: &str, fare: i64, ticket: u64, fuel: Bunker) -> io::Result<()> {
        let payer = self.ledger.default_account(owner).ok_or_else(|| invalid("托运账户缺失。"))?.account_id.to_owned();
        let market = self.macro_economy.markets()[&fuel.unit].id.clone();
        let seller = Ledger::market_account_id(&market);
        let minute = self.clock.snapshot().total_minutes;
        let l = &mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&fuel.unit, &fuel.center, &[(fuel.good,fuel.fuel_kg)], |costs| {
            l.with_market_seller(&market, |b| b.batch_payment(&format!("marine_passage:{ticket}"), &[
                PaymentLeg{id:&format!("transport:fare:{ticket}"),from:&payer,to:TRANSPORT_ACCOUNT,
                    amount:fare,kind:"transport_fare",reference:&format!("transport:{ticket}")},
                PaymentLeg{id:&format!("marine_bunker:{ticket}"),from:&fuel.carrier,to:&seller,
                    amount:costs[0],kind:"goods",reference:fuel.good}
            ], minute, &BTreeMap::new()))
        })
    }
}

#[cfg(test)]
#[test]
fn batch2_named_voyage_refuses_missing_bunker_then_debits_real_shipowner_and_books_only_once() -> io::Result<()> {
    use crate::formal_bootstrap::WorldBootstrap;
    let mut b=WorldBootstrap::load()?;
    let investor="person:formal_generated_country_fra_0001";
    *b.residents.get_mut(investor).unwrap()=1_000_000;
    let mut w=b.create("empire_of_japan")?;
    let minute=w.clock.snapshot().total_minutes;
    let source=w.ledger.default_account(investor).unwrap().account_id.to_owned();
    let firm="firm:nippon_yusen";
    let carrier=w.ledger.default_account(firm).unwrap().account_id.to_owned();
    w.ledger.transfer("test:marine:cash",&source,&carrier,100_000,minute,"capital_equipment",firm)?;
    let good="tea";
    let ask=w.quote_stock(good,1000)?.unit_centimes;
    let lot=w.buy_freight(good,1000,ask)?;
    let uncommissioned=w.quote_freight(lot,"area:qing_empire",ModeSet::ALL)?
        .with_carrier_account(carrier.clone());
    assert!(w.marine_manifest(&uncommissioned,good,1000).is_err());
    let uncommissioned_cash=w.ledger.cash_conservation();
    assert!(w.dispatch_quoted_freight(lot,uncommissioned).is_err());
    assert_eq!(w.ledger.cash_conservation(),uncommissioned_cash);
    assert!(matches!(w.freight.lots[&lot].state,FreightState::Purchased));

    // Commission the actual engine through the paid PM path before exercising
    // the existing fuel, freight and replay checks.
    let target="freight_network.marine_compound";
    let catalog=tech_pm::catalog();
    let method=catalog.method(target)?;
    let market=w.macro_economy.markets()[&w.enterprises.lines[firm].plant.polity].id.clone();
    w.ledger.ensure_market_seller(&market)?;
    let contractor=Ledger::market_account_id(&market);
    let opening_cash=w.ledger.default_account(firm).unwrap().cash;
    let line=w.enterprises.lines.get_mut(firm).unwrap();
    let terms=tech_pm::LocalTerms {
        unit_centimes:&|_| Some(1), hourly_wage_milli:&|_,_| Some(1),
        available_electricity_milli:0,
    };
    let current=line.state.current_id().to_owned();
    let decision=catalog.evaluate_supplied(&line.state,w.clock,|_|true,&terms,365,
        |m| (m.id==target || m.id==current).then_some(0),
        |m| Ok(tech_pm::DailyAccount {
            revenue_milli: if m.id==target {1_000_000} else {0},
            ..Default::default()
        }))?;
    let mut equipment=i64::from(method.equipment_milli["machinery"]);
    let site=line.state.key().to_owned();
    line.state.begin_retrofit(catalog,target,&decision,w.clock,|_|true,
        tech_pm::OldMethodClose {
            site_key:&site,method_id:&current,through_minute:minute,open_batches:0,
            reserved_input_milli:0,undelivered_output_milli:0,unpaid_centimes:0,
        },
        tech_pm::RetrofitResources {
            ledger:&mut w.ledger,payer:&carrier,contractor:&contractor,
            free_machinery_milli:&mut equipment,
        })?;
    assert_eq!(equipment,0);
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,opening_cash-i64::from(method.retrofit_centimes));
    w.clock.advance_minutes(i64::from(method.retrofit_days)*crate::formal_clock::MINUTES_PER_DAY)?;
    line.state.advance(catalog,w.clock,|_|true)?;
    w.transport.advance(w.clock.snapshot().total_minutes);
    let plan=w.quote_freight(lot,"area:qing_empire",ModeSet::ALL)?.with_carrier_account(carrier.clone());
    let expected=w.marine_manifest(&plan,good,1000)?.expect("named coastal passage");
    assert!(expected.fuel_kg>0);
    let Bunker{unit,center,fuel_kg:coal_kg,..}=expected;
    let market=w.macro_economy.markets()[&unit].id.clone();
    let budget=w.ledger.cash_conservation();
    w.macro_economy.set_test_local_inventory(&center,"coal",0.);
    let before=w.ledger.default_account(firm).unwrap().cash;
    let owner=w.balance().unwrap().cash;
    assert!(w.dispatch_quoted_freight(lot,plan.clone()).is_err());
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,before);
    assert_eq!(w.balance().unwrap().cash,owner);
    assert!(matches!(w.freight.lots[&lot].state,FreightState::Purchased));
    let available=coal_kg as f64/1000.+1.;
    w.macro_economy.set_test_local_inventory(&center,"coal",available);
    let cost=w.macro_economy.construction_input_quote(&unit,&center,"coal",coal_kg)?;
    let seller=w.ledger.market_cash(&market);
    let fare=plan.fare_centimes();
    let id=w.dispatch_quoted_freight(lot,plan.clone())?;
    assert_eq!(w.ledger.market_cash(&market),seller+cost);
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,before-cost);
    assert_eq!(w.balance().unwrap().cash,owner-fare);
    assert_eq!(w.ledger.cash_conservation(),budget);
    assert!((w.macro_economy.local[&center].goods["coal"].inventory-1.).abs()<=1e-12);
    assert!(w.ledger.has_payment(&format!("marine_bunker:{id}"),&carrier,&Ledger::market_account_id(&market),cost,"goods","coal"));
    assert!(w.dispatch_quoted_freight(lot,plan).is_err());
    assert_eq!(w.ledger.default_account(firm).unwrap().cash,before-cost);
    Ok(())
}
