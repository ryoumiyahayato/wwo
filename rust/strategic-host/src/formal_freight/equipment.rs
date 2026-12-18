//! Firm-owned one-machine shipment: reserves existing freight capacity and posts
//! the existing signed firm's own cash. It is not a public warehouse order.
use super::*;
use crate::formal_bootstrap::bulk_trade::EquipmentFreightQuote;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnedEquipment {
    pub(super) organization: String,
    pub(super) source_stock: String,
    pub(super) destination_stock: String,
    pub(super) hold: String,
    pub(super) duties: Vec<(String, i64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) installed_minute: Option<i64>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn dispatch_owned_equipment(
        &mut self, organization: &str, hold: &str, quote: EquipmentFreightQuote,
    ) -> io::Result<u64> {
        let invalid_invoice = || invalid("invalid own-account machine consignment");
        let firm = self.organization(organization).and_then(|org| org.firm.as_deref())
            .ok_or_else(invalid_invoice)?.to_owned();
        let plant = self.enterprise_opening.industry.get(&firm).ok_or_else(invalid_invoice)?;
        if plant.organization() != organization || self.credit_center(plant)? != quote.destination
            || !self.machine_order_matches(organization,&quote.destination,hold,
                &format!("machine:ai_{}_{}",organization.trim_start_matches("organization:"),
                    hold.strip_prefix("machine-order:").and_then(|s| s.split('|').next())
                    .and_then(|s| s.parse::<i64>().ok()).ok_or_else(invalid_invoice)?))?
            || self.has_owned_equipment(organization)
        { return Err(invalid_invoice()); }
        let buyer = plant.account();
        let source_unit = self.macro_economy.local.get(&quote.source).ok_or_else(invalid_invoice)?.unit.clone();
        let destination_unit = plant.polity.clone();
        let source_place = quote.source.strip_prefix("market:center:")
            .or_else(|| self.transport.network().area_node(&source_unit)).ok_or_else(invalid_invoice)?.to_owned();
        let destination_place = quote.destination.strip_prefix("market:center:")
            .or_else(|| self.transport.network().area_node(&destination_unit)).ok_or_else(invalid_invoice)?;
        // Bulk quotes route through the assigned freight catchment, which need
        // not be the market's identity node. Keep customs and stock at the
        // contracting places, but validate both physical terminals exactly.
        if self.transport.freight_terminal(&source_place) != Some(quote.plan.route().from.as_str())
            || self.transport.freight_terminal(destination_place) != Some(quote.plan.route().to.as_str())
            || self.market_unit_at(&quote.plan.route().from) != Some(source_unit.as_str())
            || self.macro_economy.freight_mass("machinery")?.slots_milli(1000)? != quote.plan.load_units()
        { return Err(invalid_invoice()); }
        let (price, invoice) = self.macro_economy.credit_spot_quote(&source_unit,&quote.source,"machinery",1000)?;
        if invoice != quote.value || self.macro_economy.construction_input_quote(&source_unit,&quote.source,"machinery",1000)? != invoice {
            return Err(invalid_invoice());
        }
        let places = if quote.source.starts_with("market:center:") && quote.destination.starts_with("market:center:") {
            Some((source_place.as_str(),destination_place))
        } else { None };
        let dues = self.import_duties(&source_unit,&destination_unit,places,invoice);
        if dues.iter().map(|(_, amount)| i128::from(*amount)).sum::<i128>() != i128::from(quote.duty) {
            return Err(invalid_invoice());
        }
        let mut duties = Vec::with_capacity(dues.len());
        for (government, amount) in dues { duties.push((self.ledger.treasury_account(&government)?,amount)); }
        let market = self.macro_economy.markets()[&source_unit].id.clone();
        self.ledger.ensure_market_seller(&market)?;
        let seller = Ledger::market_account_id(&market);
        let id = self.freight.next_id()?;
        let lot = FreightLot {
            id, good: "machinery".into(), quantity_milli: 1000,
            origin: quote.plan.route().from.clone(), owner: firm, purchase_unit_price: price, purchase_centimes: invoice,
            freight_centimes: 0, carrier_account_id: None, state: FreightState::Purchased, dispatches: Vec::new(),
            arbitrage: None, equipment: Some(OwnedEquipment { organization: organization.into(),
                source_stock: quote.source.clone(), destination_stock: quote.destination.clone(), hold: hold.into(), duties, installed_minute: None }),
        };
        let reference = lot.purchase_reference();
        let now = self.clock.snapshot().total_minutes;
        let reservation = self.transport.reserve_freight(quote.plan.clone())?;
        let result = self.macro_economy.credit_purchase(&source_unit,&quote.source,"machinery",1000,|amount| {
            if amount != quote.value { return Err(invalid_invoice()); }
            quote.debit_reserved_invoice(self.finance.trade_ledger(&mut self.ledger)?,hold,&buyer,&seller,
                &lot.equipment.as_ref().unwrap().duties,&reference,reservation,now)
        });
        if let Err(error) = result { self.transport.finish(reservation); return Err(error); }
        self.freight.lots.insert(id,lot);
        self.record_dispatch(id,reservation);
        Ok(id)
    }

    pub(in crate::formal_bootstrap) fn has_owned_equipment(&self, organization: &str) -> bool {
        self.freight.lots.values().any(|lot| lot.equipment.as_ref().is_some_and(|e| e.organization == organization && e.installed_minute.is_none()))
    }


    // The downloaded machine is kept out of public shelves. The paid lot is
    // the asset witness and retains its invoice under the existing retention.
    pub(in crate::formal_bootstrap) fn settle_equipment_arrivals(&mut self) -> io::Result<()> {
        let now = self.clock.snapshot().total_minutes;
        let ready: Vec<_> = self.freight.lots.iter().filter_map(|(&id,lot)| {
            let e = lot.equipment.as_ref()?;
            (!e.is_conversion() && e.installed_minute.is_none() && matches!(lot.state,FreightState::Delivered{..}))
                .then(|| (id,e.organization.clone(),e.destination_stock.clone(),lot.purchase_centimes))
        }).collect();
        for (id,org,destination,amount) in ready {
            if self.install_imported_machine(id,&org,&destination,amount,now)? {
                self.freight.lots.get_mut(&id).unwrap().equipment.as_mut().unwrap().installed_minute = Some(now);
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn equipment_installation_matches(
        &self, id: &str, org: &str, amount: i64, minute: i64,
    ) -> bool {
        id.strip_prefix("equipment-import:").and_then(|s|s.parse::<u64>().ok())
            .and_then(|n| self.freight.lots.get(&n).map(|lot| (n,lot)))
            .is_some_and(|(n,lot)| id == format!("equipment-import:{n}")
                && lot.purchase_centimes == amount && matches!(lot.state,FreightState::Delivered{..})
                && lot.equipment.as_ref().is_some_and(|e| e.organization == org && e.installed_minute == Some(minute)))
    }

    pub(super) fn equipment_invoice(&self, lot: &FreightLot, payer: &str, reference: &str) -> io::Result<i128> {
        let e = lot.equipment.as_ref().ok_or_else(|| invalid("missing saved equipment terms"))?;
        if e.is_conversion() {
            return self.kit_invoice(lot, payer, reference);
        }
        let plant = self.enterprise_opening.industry.get(&lot.owner).ok_or_else(|| invalid("unknown equipment buyer"))?;
        let dispatch = lot.dispatches.first().ok_or_else(|| invalid("equipment never dispatched"))?;
        if plant.organization() != e.organization || plant.account() != payer
            || lot.good != "machinery" || lot.quantity_milli != 1000 || lot.arbitrage.is_some()
            || !e.hold.starts_with("machine-order:") || !self.ledger.has_payment_batch(&e.hold)
            || lot.dispatches.len() != 1
            || e.installed_minute.is_some_and(|m| !matches!(lot.state, FreightState::Delivered{..})
                || m > self.clock.snapshot().total_minutes
                || self.ledger.payment_minute(&format!("purchase:{reference}")).is_none_or(|paid| m < paid))
        { return Err(invalid("invalid saved equipment ownership or invoice")); }
        for (i,(account,amount)) in e.duties.iter().enumerate() {
            if !self.ledger.has_payment(&format!("equipment-duty:{}:{i}",dispatch.reservation_id),payer,account,*amount,"import_duty",reference) {
                return Err(invalid("missing paid equipment duty"));
            }
        }
        Ok(i128::from(lot.purchase_centimes))
    }

    // The reverse investment -> delivery check in validate_private_credit
    // cannot detect a missing investment for an installed machine.
    pub(in crate::formal_bootstrap) fn validate_equipment_books(&self) -> io::Result<()> {
        for lot in self.freight.lots.values() {
            let Some(e) = lot.equipment.as_ref().filter(|e| !e.is_conversion()) else { continue };
            let plant = self.enterprise_opening.industry.get(&lot.owner).ok_or_else(|| invalid("unknown equipment buyer"))?;
            let unit = self.market_unit_at(&lot.origin).ok_or_else(|| invalid("unknown equipment origin"))?;
            if !self.macro_economy.local.get(&e.source_stock).is_some_and(|n| n.unit == unit)
                || !self.macro_economy.local.get(&e.destination_stock).is_some_and(|n| n.unit == plant.polity)
            {
                return Err(invalid("invalid saved equipment stock endpoints"));
            }
            if let Some(minute) = e.installed_minute {
                let key = format!("equipment-import:{}", lot.id);
                if !self.private_credit().investments.get(&key).is_some_and(|i|
                    i.organization == e.organization && i.amount == lot.purchase_centimes
                    && i.minute == minute && i.expansion && i.commodity == "machinery" && i.quantity_milli == 1000)
                {
                    return Err(invalid("missing or mismatched equipment investment"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
#[ignore = "installed formal map and a native slot with installed imported machinery"]
fn p494_equipment_invoice_reload() -> io::Result<()> {
    let data = std::path::PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
    let slot = std::path::PathBuf::from(std::env::var_os("WWO_LEGACY_SLOT").unwrap());
    let bootstrap = crate::formal_bootstrap::WorldBootstrap::load_from(&data)?;
    let mut world = crate::formal_save::read_native_slot(&slot, &bootstrap)?;
    let id = world.freight.lots.values().find(|lot| lot.equipment.as_ref()
        .is_some_and(|e| !e.is_conversion() && e.installed_minute.is_some()))
        .expect("installed import").id;
    let key = format!("equipment-import:{id}");
    let invoice = world.finance.private_credit.investments.remove(&key).unwrap();
    assert_eq!(world.validate_equipment_books().unwrap_err().to_string(), "missing or mismatched equipment investment");
    world.finance.private_credit.investments.insert(key, invoice);
    world.validate_equipment_books()?;
    world.freight.lots.get_mut(&id).unwrap().equipment.as_mut().unwrap().source_stock.clear();
    assert_eq!(world.validate_equipment_books().unwrap_err().to_string(), "invalid saved equipment stock endpoints");
    Ok(())
}

#[cfg(test)]
impl InitialWorld {
    pub(in crate::formal_bootstrap) fn assert_test_equipment_investment_receipts(
        &self, after_minute: i64,
    ) -> Vec<(i64, String, i64)> {
        let mut paid = Vec::new();
        for (id, lot) in &self.freight.lots {
            let Some(terms) = &lot.equipment else { continue };
            if terms.is_conversion() { continue; }
            let Some(minute) = terms.installed_minute else { continue };
            if minute <= after_minute { continue; }
            let key = format!("equipment-import:{id}");
            let inv = &self.private_credit().investments[&key];
            assert!(self.equipment_installation_matches(&key, &inv.organization, inv.amount, inv.minute));
            assert!(inv.expansion);
            assert_eq!((inv.commodity.as_str(), inv.quantity_milli), ("machinery", 1000));
            let reference = lot.purchase_reference();
            let seller_unit = &self.macro_economy.local[&terms.source_stock].unit;
            let seller = Ledger::market_account_id(&self.macro_economy.markets()[seller_unit].id);
            let plant = &self.enterprise_opening.industry[&lot.owner];
            assert!(self.ledger.has_payment(&format!("purchase:{reference}"), &plant.account(),
                &seller, inv.amount, "purchase", &reference));
            paid.push((minute / crate::formal_clock::MINUTES_PER_DAY, lot.owner.clone(), inv.amount));
        }
        paid
    }
}

// The installed 1900 atlas has a real stock address without its own cargo station.
// Reproduce that order in isolation without paying from a public trade reserve.
#[cfg(test)]
#[test]
#[ignore = "requires the installed 1900 atlas"]
fn p73b_day74_owned_machine_uses_exact_freight_terminals() -> io::Result<()> {
    use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};
    let data = std::path::PathBuf::from(std::env::var_os("WWO_FORMAL_MAP_DATA").unwrap());
    let mut world = WorldBootstrap::load_from(&data)?.create("british_isles_1900")?;
    let firm = "firm:market_opening_market_center_hub_cshapes_gw_590_port_louis_oil_press";
    let source = "market:center:place:saint_denis";
    let plant = world.enterprise_opening.industry[firm].clone();
    let destination = world.credit_center(&plant)?;
    let org = plant.organization();
    let hold = format!("machine-order:70|{firm}|{destination}");
    let cap = 8_136;
    let start = world.ledger.cash_conservation();
    world.clock.advance_minutes(74 * MINUTES_PER_DAY)?;
    let now = world.clock.snapshot().total_minutes;
    let buyer = plant.account();
    let available = world.ledger.default_account(firm).unwrap().available;
    if available < cap {
        let payer = world.ledger.cash_accounts()
            .filter(|(_, role, _)| *role == "r1_cohort")
            .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
        world.ledger.transfer("test:prior-sale", &payer, &buyer, cap - available, now, "goods", firm)?;
    }
    world.ledger.reserve(&hold, &buyer, cap)?;
    let centers: Vec<_> = world.macro_economy.local.keys().cloned().collect();
    for center in centers {
        let quantity = if center == source { 1.4413293243524792 } else { 0. };
        world.macro_economy.set_test_local_inventory(&center, "machinery", quantity);
    }
    let node = world.macro_economy.local.get_mut(source).unwrap();
    node.input_orders.remove("machinery");
    let stock = node.goods.get_mut("machinery").unwrap();
    stock.demanded = 0.;
    stock.unmet = 0.;
    stock.produced = 0.;
    stock.set_price(5_128.);
    let before_stock = stock.inventory;
    let before_cash = world.ledger.default_account(firm).unwrap().cash;
    let before_ledger = world.ledger.snapshot();
    let quote = world.quote_equipment_import(&destination, cap)?.unwrap();
    assert_eq!(quote.source, source);
    assert_eq!(world.transport.network().routing_node("place:saint_denis"), Some("place:saint_denis"));
    assert_eq!(quote.plan.route().from, "place:paris");
    assert_eq!(quote.plan.route().to, "hub:cshapes_gw_590:port_louis");
    let total = quote.total;
    let lot_count = world.freight.lots.len();
    let invoice = |plan: Plan, value: i64| EquipmentFreightQuote {
        source: quote.source.clone(), destination: quote.destination.clone(), value,
        duty: quote.duty, total, plan,
    };
    // A different real departure, even with the right load and buyer, cannot
    // redirect this order. Repricing the correct consignment must fail too.
    let other = world.transport.quote_service("place:berlin", &quote.plan.route().to,
        ModeSet::ALL, quote.plan.load_units(), now, Traffic::PlayerFreight)?;
    for bad in [invoice(other, quote.value), invoice(quote.plan.clone(), quote.value + 1)] {
        assert!(world.dispatch_owned_equipment(&org, &hold, bad).is_err());
        assert_eq!(world.ledger.snapshot(), before_ledger);
        assert_eq!(world.macro_economy.local[source].goods["machinery"].inventory, before_stock);
        assert_eq!(world.freight.lots.len(), lot_count);
    }
    let id = world.dispatch_owned_equipment(&org, &hold, quote)?;
    let lot = &world.freight.lots[&id];
    assert_eq!(lot.origin, "place:paris");
    assert_eq!(lot.equipment.as_ref().unwrap().source_stock, source);
    assert_eq!(lot.equipment.as_ref().unwrap().destination_stock, destination);
    assert_eq!(lot.quantity_milli, 1000);
    assert_eq!(world.macro_economy.local[source].goods["machinery"].inventory, before_stock - 1.);
    assert_eq!(world.macro_economy.local["market:center:place:paris"].goods["machinery"].inventory, 0.);
    assert_eq!(world.ledger.default_account(firm).unwrap().cash, before_cash - total);
    assert!(world.ledger.has_payment_batch(&hold));
    assert_eq!(world.ledger.cash_conservation(), start);
    world.validate_freight()?;
    Ok(())
}
