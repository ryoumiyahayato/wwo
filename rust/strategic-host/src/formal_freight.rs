//! Personally owned and company-owned merchandise stays in one lot from market purchase through delivery and sale.
#[path = "formal_trade_arbitrage.rs"]
mod trade_arbitrage;
#[path = "formal_freight/equipment.rs"]
mod equipment;
use equipment::OwnedEquipment;

use super::{InitialWorld, market_party::FreightOwner};
use crate::{
    formal_bootstrap::bulk_trade::TradePolicy,
    formal_character,
    formal_ledger::{Ledger, MAX_AMOUNT, TRANSPORT_ACCOUNT},
    formal_save::invalid,
    transport::{operations::{Plan, Traffic}, ModeSet},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FreightBook {
    lots: BTreeMap<u64, FreightLot>,
    #[serde(default)]
    settled: u64,
    #[serde(skip)]
    moving: BTreeMap<u64, u64>, // reservation -> lot; rebuilt on restore
    #[serde(skip)]
    awaiting_bid: BTreeSet<u64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FreightLot {
    pub id: u64,
    pub good: String,
    pub quantity_milli: i64,
    pub origin: String,
    pub purchase_centimes: i64,
    pub freight_centimes: i64,
    /// Carrier of the latest dispatch. A forwarded lot can change carriers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carrier_account_id: Option<String>,
    pub state: FreightState,
    owner: String,
    purchase_unit_price: i64,
    // Only automated consignments sign the precise market price in the receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arbitrage: Option<trade_arbitrage::Consignment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    equipment: Option<OwnedEquipment>,
    dispatches: Vec<Dispatch>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dispatch {
    reservation_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    carrier_account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mass_slots: Option<u32>,
    from: String,
    to: String,
    fare_centimes: i64,
    refund_centimes: i64,
    landed: Option<String>,
}

impl Dispatch {
    fn posted_fare(&self, ledger: &Ledger, payer: &str) -> io::Result<i64> {
        let id = self.reservation_id;
        ledger.posted_amount(
            &format!("transport:fare:{id}"), payer, TRANSPORT_ACCOUNT,
            "transport_fare", &format!("transport:{id}"),
        ).filter(|&paid| paid == self.fare_centimes)
            .ok_or_else(|| invalid("货批与实收运费凭证不符。"))
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub enum FreightState {
    Purchased,
    InTransit {
        reservation_id: u64,
        destination: String,
    },
    Interrupted {
        place: String,
    },
    Delivered {
        destination: String,
    },
    Sold {
        destination: String,
        revenue_centimes: i64,
        net_centimes: i64,
    },
}

impl FreightLot {
    pub fn owner(&self) -> &str { &self.owner }

    fn dispatch_origin(&self) -> io::Result<&str> {
        match &self.state {
            FreightState::Purchased => Ok(&self.origin),
            FreightState::Interrupted { place } => Ok(place),
            FreightState::Delivered { destination } => Ok(destination),
            _ => Err(invalid("在途或已出售的货批不能发运。")),
        }
    }

    fn delivery(&self) -> io::Result<&str> {
        match &self.state {
            FreightState::Delivered { destination } => Ok(destination),
            _ => Err(invalid("货批尚未交割或已出售。")),
        }
    }

    fn purchase_reference(&self) -> String {
        let reference = format!(
            "freight-lot:{}:{}:{}:{}:{}",
            self.id, self.origin, self.good, self.quantity_milli, self.purchase_unit_price
        );
        match &self.arbitrage {
            Some(order) => format!("{reference}:arbitrage:{}:{}", order.ticks, order.bid),
            None => reference,
        }
    }
}

impl FreightBook {
    fn next_id(&self) -> io::Result<u64> {
        self.settled.checked_add(self.lots.len() as u64).and_then(|n| n.checked_add(1))
            .ok_or_else(|| invalid("货批编号耗尽。"))
    }
}

impl InitialWorld {
    pub(super) fn close_receipts(&mut self, now: i64) -> io::Result<()> {
        use crate::formal_ledger::WINDOW;
        if now <= WINDOW { return Ok(()); }
        let mut live = self.intraday.receipts.take().unwrap_or_default();
        self.close_action_history(now)?;
        self.close_construction(now - WINDOW, &mut live)?;
        self.enterprises.close_deliveries(now - WINDOW, &self.ledger);
        self.close_procurements(now - WINDOW);
        self.close_event_receipts(now - WINDOW);
        self.negotiations.close_payments(now - WINDOW, &self.ledger, &mut live);
        self.close_action_payments(now - WINDOW, &mut live);
        self.close_organization_capital(now - WINDOW, &mut live);
        self.organization_members.retain_current_sessions(&self.ledger, &mut live);
        self.close_district_history(now, &mut live);
        self.dynamic_crises.close_history(now / crate::formal_clock::MINUTES_PER_DAY,
            &self.referenced_crises(), &self.ledger, &mut live);
        let mut days = self.activity.work_days().collect::<BTreeSet<_>>();
        for (order, _, delivered) in self.enterprises.material_deliveries() {
            days.extend([order.day, delivered]);
        }
        self.close_counter_history(now - WINDOW);
        self.ledger.wage_dependencies(now - WINDOW, &mut days, &mut live, self.intraday.wages.take());
        self.wages.close_history(now - WINDOW, &days, &mut live);
        self.finance.close_debts(&self.ledger, now - WINDOW, &mut live);
        self.finance.private_credit.close_history(now - WINDOW, &self.ledger);
        live.ids.extend(self.finance.private_credit.flows.keys().cloned());
        live.references.extend(self.macro_economy.shipment_rows()
            .chain(self.macro_economy.last_arrivals()).chain(self.macro_economy.settled_cargo()).map(|s| s.id.clone()));
        live.references.extend(self.holdings.values().flat_map(|goods| goods.values())
            .flat_map(|holding| holding.live_records()).chain(self.livelihood.live_records()).chain(self.enterprises.contested_records()).map(str::to_owned));
        live.ids.extend(self.final_fares());
        live.ids.extend(self.transport.fleet_receipts());
        live.references.extend(self.transport.reservation_ids().map(|id| format!("transport:{id}")));
        let ledger = &self.ledger;
        let retired = &mut self.freight.settled;
        self.freight.lots.retain(|id, lot| {
            let mut ids = vec![format!("purchase:{}", lot.purchase_reference()), format!("arbitrage-funding:{id}")];
            for dispatch in &lot.dispatches {
                if let Some(equipment) = &lot.equipment {
                    ids.push(equipment.hold.clone());
                    for i in 0..equipment.duties.len() { ids.push(format!("equipment-duty:{}:{i}",dispatch.reservation_id)); }
                }
                for kind in ["fare", "refund", "carrier"] {
                    ids.push(format!("transport:{kind}:{}", dispatch.reservation_id));
                }
            }
            if let FreightState::Sold { destination, .. } = &lot.state {
                let sale = format!("sale:freight-lot:{id}:{destination}");
                ids.push(sale.clone());
                if ledger.payment_minute(&sale).is_some_and(|m| m < now - WINDOW)
                    && !ids.iter().any(|id| ledger.disputed(id)) {
                    *retired += 1;
                    return false;
                }
            }
            live.ids.extend(ids);
            true
        });
        self.ledger.close_history(now, live)
    }

    pub fn freight_lots(&self) -> impl DoubleEndedIterator<Item = &FreightLot> {
        self.freight.lots.values().filter(|lot| self.can_manage_lot(lot))
    }

    pub fn freight_for_reservation(&self, reservation: u64) -> Option<&FreightLot> {
        let lot = self.freight.lots.get(self.freight.moving.get(&reservation)?)?;
        self.can_manage_lot(lot).then_some(lot)
    }

    fn can_manage_lot(&self, lot: &FreightLot) -> bool {
        lot.equipment.is_none() && self.player_alive() && (lot.owner == self.player || self.work_opening.organization(&lot.owner)
            .is_some_and(|org| self.organization_can_manage(org, &self.player)))
    }

    fn owned_lot(&self, id: u64) -> io::Result<&FreightLot> {
        self.freight
            .lots
            .get(&id)
            .filter(|lot| self.can_manage_lot(lot))
            .ok_or_else(|| invalid("货批不存在或当前人物无权处置。"))
    }

    pub fn buy_freight(
        &mut self,
        good: &str,
        quantity_milli: i64,
        quoted_unit_price: i64,
    ) -> io::Result<u64> {
        self.buy_owned_freight(FreightOwner::Person(self.player.clone()), good, quantity_milli, quoted_unit_price)
    }

    pub fn organization_freight_offer(&self, shop: &str, good: &str, quantity_milli: Option<i64>) -> Option<(i64, i64, i64)> {
        let org = self.organization(shop)?;
        if !org.is_merchant() || !self.organization_can_manage(shop, &self.player)
            || self.player_current_place()? != org.place || !org.goods.iter().any(|id| id == good) {
            return None;
        }
        let unit = self.market_unit_at(&org.place)?;
        let center = self.stock_center(unit, &org.place);
        let price = self.retail_quote_at(unit, &center, good, 1).ok()?.unit_centimes;
        let qty = quantity_milli.unwrap_or_else(|| (1000 + price - 1) / price);
        self.macro_economy.freight_mass(good).ok()?.slots_milli(qty).ok()?;
        let amount = self.retail_quote_at(unit, &center, good, qty).ok()?.amount_centimes;
        let party = self.market_firm(&self.market_org_id(shop).ok()?).ok()?;
        (self.ledger.default_account(&party.firm)?.available >= amount).then_some((qty, price, amount))
    }

    pub fn buy_organization_freight(&mut self, shop: &str, good: &str, quantity_milli: i64, price: i64) -> io::Result<u64> {
        let (qty, current, _) = self.organization_freight_offer(shop, good, Some(quantity_milli)).ok_or_else(|| invalid("企业当前无法现场购货。"))?;
        if current != price { return Err(invalid("购货报价已变动。")); }
        let party = self.market_firm(&self.market_org_id(shop)?)?;
        self.buy_owned_freight(FreightOwner::Organization(party), good, qty, price)
    }

    fn buy_owned_freight(&mut self, owner: FreightOwner, good: &str, quantity_milli: i64, quoted_unit_price: i64) -> io::Result<u64> {
        if !self.player_alive() || self.passenger_in_transit() {
            return Err(invalid("人物当前无法在场办理购货。"));
        }
        self.macro_economy.freight_mass(good)?.slots_milli(quantity_milli)?;
        let origin = self.last_station().to_owned();
        let unit = self.market_unit_at(&origin)
            .ok_or_else(|| invalid("当前地点没有正式统计市场。"))?.to_owned();
        let market = self
            .macro_economy
            .markets()
            .get(&unit)
            .ok_or_else(|| invalid("当前统计市场不存在。"))?
            .id
            .clone();
        let id = self.freight.next_id()?;
        let mut lot = FreightLot {
            id,
            origin,
            owner: owner.ledger_owner(),
            good: good.into(),
            quantity_milli,
            purchase_unit_price: quoted_unit_price,
            arbitrage: None,
            equipment: None,
            purchase_centimes: 0,
            freight_centimes: 0,
            carrier_account_id: None,
            state: FreightState::Purchased,
            dispatches: Vec::new(),
        };
        let reference = lot.purchase_reference();
        let available = self
            .ledger.default_account(&lot.owner)
            .ok_or_else(|| invalid("缺少货主现金账户。"))?
            .available;
        let day =
            u32::try_from(self.clock.current_day()).map_err(|_| invalid("正式日期超出范围。"))?;
        let minute = self.clock.snapshot().total_minutes;
        let center = self.stock_center(&unit, &lot.origin);
        let quote = self.retail_quote_at(&unit, &center, good, quantity_milli)?;
        let (paid, character) = self.macro_economy.sell_existing_stock(
            &unit,
            &market,
            quote,
            quoted_unit_price,
            |amount| {
                let character = (lot.owner == self.player).then(|| formal_character::assess_purchase(
                    &self.player,
                    &self.identities,
                    day,
                    &self.character,
                    &market,
                    amount as u64,
                    available as u64,
                )).transpose().map_err(io::Error::other)?;
                self.ledger
                    .buy_from_market(&lot.owner, &market, &reference, amount, minute)?;
                Ok(character)
            },
        )?;
        if let Some(character) = character { self.character = character; }
        lot.purchase_centimes = paid;
        self.freight.lots.insert(id, lot);
        Ok(id)
    }

    fn freight_departure(&self, id: u64) -> io::Result<(&str, u32)> {
        let lot = self.owned_lot(id)?;
        let from = lot.dispatch_origin()?;
        if matches!(lot.state, FreightState::Purchased)
            && (self.passenger_in_transit() || self.last_station() != from)
        {
            return Err(invalid("首次发运须在购货地交货。"));
        }
        Ok((from, self.macro_economy.freight_mass(&lot.good)?.slots_milli(lot.quantity_milli)?))
    }

    fn freight_trade_modes(&self, lot: &FreightLot, from: &str, to: &str, policy: &TradePolicy) -> Option<ModeSet> {
        let network = self.transport.network();
        let origin = network.routing_node(&lot.origin)?;
        let from = network.routing_node(from)?;
        let to = network.routing_node(to)?;
        // Forwarding the same owned lot cannot erase its original trading source.
        Some(policy.modes(origin, to, None)?.intersection(policy.modes(from, to, None)?))
    }

    pub fn quote_freight(&mut self, id: u64, to: &str, modes: ModeSet) -> io::Result<Plan> {
        let (from, units) = self.freight_departure(id)?;
        if self.transport.network().routing_node(from) == self.transport.network().routing_node(to) {
            return Err(invalid("货运目的地须不同于出发地。"));
        }
        let allowed = self.freight_trade_modes(&self.freight.lots[&id], from, to, &self.trade_policy())
            .ok_or_else(|| invalid("现行贸易限制禁止本批货物发运。"))?;
        let from = from.to_owned();
        let origin = self.freight.lots[&id].origin.clone();
        self.transport
            .quote_service_from_origin(&from, to, &origin, modes.intersection(allowed), units,
                self.clock.snapshot().total_minutes, Traffic::PlayerFreight)
    }

    pub fn dispatch_freight(&mut self, id: u64, to: &str, modes: ModeSet) -> io::Result<u64> {
        let plan = self.quote_freight(id, to, modes)?;
        self.dispatch_quoted_freight(id, plan)
    }

    pub fn dispatch_quoted_freight(&mut self, id: u64, plan: Plan) -> io::Result<u64> {
        let (location, units) = self.freight_departure(id)?;
        if self.transport.network().routing_node(location) != Some(plan.route().from.as_str()) || units != plan.load_units() {
            return Err(invalid("运输报价与本批货物的所在地或载荷不符。"));
        }
        let origin = &self.freight.lots[&id].origin;
        if self.transport.network().routing_node(plan.naval_origin()) != self.transport.network().routing_node(origin) {
            return Err(invalid("运输报价未保留本批货物的原始货源地，请重新查询。"));
        }
        let allowed = self.freight_trade_modes(&self.freight.lots[&id], location, &plan.route().to, &self.trade_policy());
        if allowed.is_none_or(|modes| plan.route().legs.iter().any(|leg| !modes.contains(leg.mode))) {
            return Err(invalid("现行贸易限制禁止本批货物发运，请重新查询。"));
        }
        let carrier_account_id = &plan.route().carrier_account_id;
        if carrier_account_id.as_deref().is_some_and(|id| !self.ledger.is_carrier_account(id)) {
            return Err(invalid("承运人收款账户无效。"));
        }
        let fare = plan.fare_centimes();
        self.freight.lots[&id]
            .freight_centimes
            .checked_add(fare)
            .filter(|n| *n <= MAX_AMOUNT)
            .ok_or_else(|| invalid("累计托运费超出正式范围。"))?;
        let reservation_id = self.transport.reserve_freight(plan)?;
        let payer = self.freight.lots[&id].owner.clone();
        if let Err(error) = self.pay_passage(&payer, fare, reservation_id) {
            self.transport.finish(reservation_id);
            return Err(error);
        }
        self.record_dispatch(id, reservation_id);
        Ok(reservation_id)
    }

    fn record_dispatch(&mut self, id: u64, reservation_id: u64) {
        let plan = self.transport.plan(reservation_id).expect("reserved freight");
        let from = plan.route().from.clone();
        let to = plan.route().to.clone();
        let carrier_account_id = plan.route().carrier_account_id.clone();
        let fare = plan.fare_centimes();
        let units = plan.load_units();
        self.freight.awaiting_bid.remove(&id);
        let lot = self.freight.lots.get_mut(&id).expect("quoted owned lot");
        lot.dispatches.push(Dispatch {
            reservation_id,
            carrier_account_id: carrier_account_id.clone(),
            mass_slots: Some(units),
            from,
            to: to.clone(),
            fare_centimes: fare,
            refund_centimes: 0,
            landed: None,
        });
        lot.carrier_account_id = carrier_account_id;
        lot.freight_centimes += fare;
        lot.state = FreightState::InTransit {
            reservation_id,
            destination: to,
        };
        self.freight.moving.insert(reservation_id, id);
    }

    pub(super) fn hold_restricted_freight(&mut self, policy: &TradePolicy) -> io::Result<()> {
        for (&reservation, &id) in &self.freight.moving {
            let lot = &self.freight.lots[&id];
            let dispatch = lot.dispatches.last().expect("dispatched freight lot");
            let allowed = self.freight_trade_modes(lot, &dispatch.from, &dispatch.to, policy);
            if allowed.is_none_or(|modes| self.transport.remaining_modes(reservation).any(|mode| !modes.contains(mode))) {
                self.transport.stop(reservation)?;
            }
        }
        self.settle_freight()
    }

    pub(crate) fn settle_freight(&mut self) -> io::Result<()> {
        if self.freight.moving.is_empty() { return Ok(()); }
        // Transit alone needs no customs lookup. Re-evaluate every completed
        // delivery (including previously blocked ones) against this instant.
        let policy = std::cell::OnceCell::new();
        let stopped: Vec<_> = self
            .freight
            .moving
            .iter()
            .filter_map(|(&reservation, &lot)| {
                self.transport
                    .completed(reservation)
                    .filter(|_| {
                        let lot = &self.freight.lots[&lot];
                        let plan = self.transport.plan(reservation).expect("completed freight reservation");
                        // stop() takes effect at the next station. On the final leg
                        // that is the destination: keep custody until delivery is allowed.
                        // A blockade does not retroactively restrict a sea leg already
                        // completed before it took effect, when only inland travel remained.
                        self.freight_trade_modes(lot, &plan.route().from, &plan.route().to, policy.get_or_init(|| self.trade_policy()))
                            .is_some_and(|modes| plan.route().legs.last().is_some_and(|leg| modes.contains(leg.mode)))
                    })
                    .map(|place| (reservation, lot, place.to_owned(), None))
                    .or_else(|| {
                        self.transport.held(reservation).map(|place| {
                            (
                                reservation,
                                lot,
                                place.to_owned(),
                                self.transport.unused_fare(reservation),
                            )
                        })
                    })
            })
            .collect();
        for (reservation_id, id, place, refund) in stopped {
            let lot = &self.freight.lots[&id];
            let hold = lot.arbitrage_hold();
            let next = if let Some(amount) = refund {
                if amount > 0 {
                    let payer = self.freight.lots[&id].owner.clone();
                    self.refund_passage(&payer, amount, reservation_id)?;
                }
                FreightState::Interrupted {
                    place: place.clone(),
                }
            } else {
                let lot = &self.freight.lots[&id];
                if let Some(carrier) = lot.carrier_account_id.as_deref() {
                    // Only the accepted dispatch earns its own posted fare. Earlier
                    // trips, refunds and other lots share the same receipts account.
                    let dispatch = lot.dispatches.last().expect("dispatched freight lot");
                    let payer = self.ledger.default_account(&lot.owner)
                        .ok_or_else(|| invalid("货主账户缺失。"))?;
                    let paid = dispatch.posted_fare(&self.ledger, payer.account_id)?;
                    self.ledger.transfer(
                        &format!("transport:carrier:{reservation_id}"), TRANSPORT_ACCOUNT,
                        carrier, paid, self.clock.snapshot().total_minutes, "freight",
                        &format!("transport:{reservation_id}"),
                    )?;
                }
                FreightState::Delivered {
                    destination: place.clone(),
                }
            };
            if let Some((key, amount)) = hold {
                self.ledger.release(&key, amount)?;
            }
            let lot = self.freight.lots.get_mut(&id).expect("indexed freight lot");
            let leg = lot.dispatches.last_mut().expect("dispatched freight lot");
            leg.refund_centimes = refund.unwrap_or(0);
            leg.landed = Some(place);
            lot.freight_centimes -= leg.refund_centimes;
            lot.state = next;
            self.freight.moving.remove(&reservation_id);
            self.transport.finish(reservation_id);
            if lot.auto_sale_pending() {
                self.freight.awaiting_bid.insert(id);
                let current = policy.get_or_init(|| self.trade_policy());
                self.try_arbitrage_sale(id, current)?;
            }
        }
        self.settle_equipment_arrivals()?;
        Ok(())
    }

    /// A market can draw on its finite reserve for goods it needs to restock.
    pub fn freight_sale_quote(&self, id: u64) -> io::Result<(i64, i64)> {
        self.lot_sale_quote(self.owned_lot(id)?, &self.trade_policy())
    }

    fn lot_sale_quote(&self, lot: &FreightLot, policy: &TradePolicy) -> io::Result<(i64, i64)> {
        let destination = lot.delivery()?;
        let from = &lot.dispatches.last().expect("delivered freight lot").from;
        // No transport remains after permitted delivery; an embargo still bars
        // sale of the original source's goods even when a previous leg forwarded them.
        if self.freight_trade_modes(lot, from, destination, policy).is_none() {
            return Err(invalid("现行贸易限制禁止本批货物交割。"));
        }
        let unit = self.market_unit_at(destination)
            .ok_or_else(|| invalid("交割地没有统计市场。"))?;
        let bid = self.freight_bid_at(unit, &self.stock_center(unit, destination), &lot.good, lot.quantity_milli)?;
        if self.macro_economy.bid_budget(unit, &lot.good, &self.ledger) < bid.amount_centimes {
            return Err(invalid("交割市场的实收资金和可用补货预算不足。"));
        }
        Ok((bid.unit_centimes, bid.amount_centimes))
    }

    pub fn sell_freight(&mut self, id: u64, quoted_unit_price: i64) -> io::Result<i64> {
        let (_, value) = self.freight_sale_quote(id)?;
        self.settle_lot_sale(id, quoted_unit_price, value)
    }

    fn settle_lot_sale(&mut self, id: u64, quoted_unit_price: i64, value: i64) -> io::Result<i64> {
        let lot = &self.freight.lots[&id];
        let destination = lot.delivery()?.to_owned();
        let unit = self.market_unit_at(&destination)
            .expect("quoted destination market").to_owned();
        let reference = format!("freight-lot:{id}:{destination}");
        let duties = self.freight_duties(&lot.origin, &destination, &unit, value)?;
        let center = self.stock_center(&unit, &destination);
        let mut bid = self.freight_bid_at(&unit, &center, &lot.good, lot.quantity_milli)?;
        bid.amount_centimes = value;
        let seller = if self.work_opening.organization(&lot.owner).is_some() {
            FreightOwner::Organization(self.market_firm_by_alias(&lot.owner)?)
        } else {
            FreightOwner::Person(lot.owner.clone())
        };
        let revenue = self.macro_economy.receive_player_freight(
            &unit, bid,
            quoted_unit_price,
            &mut self.ledger, &seller.ledger_owner(), &reference, self.clock.snapshot().total_minutes,
        )?;
        let net = revenue - lot.purchase_centimes - lot.freight_centimes;
        self.record_duties(&unit, duties);
        self.freight.awaiting_bid.remove(&id);
        self.freight.lots.get_mut(&id).unwrap().state = FreightState::Sold {
            destination,
            revenue_centimes: revenue,
            net_centimes: net,
        };
        Ok(net)
    }

    pub(crate) fn freight_reservation_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.freight.moving.keys().copied()
    }

    pub(crate) fn validate_freight(&mut self) -> io::Result<()> {
        let mut used = BTreeSet::new();
        let mut moving = BTreeMap::new();
        let mut sales = 0;
        let mut carrier_payments = 0;
        let next = self.freight.next_id()?;
        for (&id, lot) in &self.freight.lots {
            let account = self.ledger.default_account(&lot.owner).ok_or_else(|| invalid("货主账户缺失。"))?.account_id;
            let company = self.work_opening.organization(&lot.owner).and_then(|id| self.organization(id));
            if company.is_some() && lot.equipment.is_none() { self.market_firm_by_alias(&lot.owner)?; }
            let mass = self.macro_economy.freight_mass(&lot.good)?;
            if !(1..=MAX_AMOUNT).contains(&lot.quantity_milli) { return Err(invalid("invalid saved freight quantity")); }
            let unit = self.market_unit_at(&lot.origin)
                .ok_or_else(|| invalid("存档购货地不存在。"))?;
            let market = self
                .macro_economy
                .markets()
                .get(unit)
                .ok_or_else(|| invalid("存档供货市场不存在。"))?;
            let reference = lot.purchase_reference();
            let receipt = format!("purchase:{reference}");
            let personal_owner = self.ledger.payment_minute(&receipt)
                .is_some_and(|minute| self.was_controller_at(&lot.owner, minute));
            let expected_purchase = match &lot.arbitrage {
                Some(order) => order.invoice(lot, account, &self.ledger)?,
                None if lot.equipment.is_some() => self.equipment_invoice(lot, account, &reference)?,
                None => (i128::from(lot.quantity_milli) * i128::from(lot.purchase_unit_price) + 999) / 1000,
            };
            if !(1..next).contains(&id)
                || lot.id != id
                || (lot.equipment.is_none() && !personal_owner && !company.is_some_and(|org| org.is_merchant()
                    && org.place == lot.origin && org.goods.contains(&lot.good)))
                || !self.macro_economy.purchasable(&lot.good)
                || lot.purchase_unit_price <= 0
                || !(1..=MAX_AMOUNT).contains(&lot.purchase_centimes)
                || i128::from(lot.purchase_centimes) != expected_purchase
                || !self.ledger.has_payment(
                    &receipt,
                    account,
                    &Ledger::market_account_id(&market.id),
                    lot.purchase_centimes,
                    "purchase",
                    &reference,
                )
            {
                return Err(invalid("货批与正式购货凭证不符。"));
            }
            let node = |place: &str| self.transport.network().routing_node(place);
            let mut place = node(&lot.origin);
            let mut total = 0_i64;
            for dispatch in &lot.dispatches {
                let reservation = dispatch.reservation_id;
                let payment_ref = format!("transport:{reservation}");
                let from = node(&dispatch.from);
                let to = node(&dispatch.to);
                let delivered = dispatch.landed.as_deref().and_then(node).is_some_and(|landed| Some(landed) == to);
                let paid = dispatch.posted_fare(&self.ledger, account)?;
                if dispatch.mass_slots.is_some_and(|slots| mass.slots_milli(lot.quantity_milli).ok() != Some(slots))
                    || reservation == 0
                    || !used.insert(reservation)
                    || from.is_none() || to.is_none()
                    || place != from
                    || from == to
                    || dispatch
                        .landed
                        .as_ref()
                        .is_some_and(|p| node(p).is_none())
                    || !(1..=MAX_AMOUNT).contains(&dispatch.fare_centimes)
                    || !(0..=dispatch.fare_centimes).contains(&dispatch.refund_centimes)
                    || dispatch.refund_centimes == 0
                        && self.ledger.payment(&format!("transport:refund:{reservation}")).is_some()
                    || dispatch.refund_centimes > 0
                        && !self.ledger.has_payment(
                            &format!("transport:refund:{reservation}"),
                            TRANSPORT_ACCOUNT,
                            account,
                            dispatch.refund_centimes,
                            "transport_refund",
                            &payment_ref,
                        )
                    || (dispatch.landed.is_none() || delivered) && dispatch.refund_centimes != 0
                {
                    return Err(invalid("货批行程或运费凭证不符。"));
                }
                if let Some(carrier) = dispatch.carrier_account_id.as_deref() {
                    if !self.ledger.is_carrier_account(carrier) {
                        return Err(invalid("承运人收款账户无效。"));
                    }
                    if delivered {
                        if !self.ledger.has_payment(
                            &format!("transport:carrier:{reservation}"), TRANSPORT_ACCOUNT,
                            carrier, paid, "freight", &payment_ref,
                        ) {
                            return Err(invalid("承运人结算与实收运费不符。"));
                        }
                        carrier_payments += 1;
                    }
                }
                total = total
                    .checked_add(paid - dispatch.refund_centimes)
                    .filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("货批累计费用超限。"))?;
                place = dispatch.landed.as_deref().and_then(node);
            }
            let last = lot.dispatches.last();
            if lot.carrier_account_id.as_deref() != last.and_then(|d| d.carrier_account_id.as_deref()) {
                return Err(invalid("货批与最近一次发运的承运人不符。"));
            }
            let valid = match &lot.state {
                FreightState::Purchased => last.is_none(),
                FreightState::InTransit {
                    reservation_id,
                    destination,
                } => {
                    let plan = self.transport.plan(*reservation_id);
                    moving.insert(*reservation_id, id);
                    place.is_none()
                        && self.transport.traffic(*reservation_id) == Some(Traffic::PlayerFreight)
                        && last.zip(plan).is_some_and(|(dispatch, plan)| {
                            *reservation_id == dispatch.reservation_id
                                && node(destination) == node(&dispatch.to)
                                && Some(plan.route().from.as_str()) == node(&dispatch.from)
                                && Some(plan.route().to.as_str()) == node(destination)
                                && plan.route().carrier_account_id == dispatch.carrier_account_id
                                && plan.fare_centimes() == dispatch.fare_centimes
                                && i64::from(plan.load_units()) == dispatch.mass_slots.map_or((lot.quantity_milli + 999) / 1000, i64::from)
                        })
                }
                FreightState::Interrupted { place: held } => {
                    place == node(held) && place.is_some() && last.is_some_and(|d| node(&d.to) != place)
                }
                FreightState::Delivered { destination } => {
                    place == node(destination) && place.is_some()
                        && last.is_some_and(|d| node(&d.to) == place)
                }
                FreightState::Sold {
                    destination,
                    revenue_centimes,
                    net_centimes,
                } => {
                    sales += 1;
                    let buyer = self.market_unit_at(destination)
                        .and_then(|unit| self.macro_economy.markets().get(unit));
                    let sale_ref = format!("freight-lot:{id}:{destination}");
                    place == node(destination) && place.is_some()
                        && last.is_some_and(|d| node(&d.to) == place)
                        && (1..=MAX_AMOUNT).contains(revenue_centimes)
                        && *net_centimes == *revenue_centimes - lot.purchase_centimes - total
                        && buyer.is_some_and(|market| {
                            self.ledger.has_payment(
                                &format!("sale:{sale_ref}"),
                                &Ledger::market_account_id(&market.id),
                                account,
                                *revenue_centimes,
                                "freight_sale",
                                &sale_ref,
                            )
                        })
                }
            };
            if let Some((key, amount)) = lot.arbitrage_hold() {
                let buyer = self.market_unit_at(&last.unwrap().to)
                    .and_then(|unit| self.macro_economy.markets().get(unit))
                    .ok_or_else(|| invalid("自动货批目的地缺少收购市场。"))?;
                // reserve is idempotent only for the same account and amount.
                // Missing holds must fail restore, never be silently recreated.
                let before = self.ledger.market_cash(&buyer.id);
                self.ledger.reserve(&key, &Ledger::market_account_id(&buyer.id), amount)?;
                if before != self.ledger.market_cash(&buyer.id) {
                    return Err(invalid("在途货批缺少市场收购准备金。"));
                }
            }
            if !valid || lot.freight_centimes != total {
                return Err(invalid("货批库存、状态或结算金额不符。"));
            }
        }
        if self.ledger.freight_transaction_counts() != (self.freight.lots.len(), sales, carrier_payments) {
            return Err(invalid("账载购销或承运人结算笔数与货批不符。"));
        }
        // Old slots did not copy a forwarded lot's purchase origin into Plan.
        // Bind it only after the lot, dispatch chain and payments have validated;
        // reject conflicting explicit origins instead of laundering a saved plan.
        for (&reservation, &id) in &moving {
            self.transport.bind_freight_origin(reservation, &self.freight.lots[&id].origin)?;
        }
        self.freight.moving = moving;
        self.freight.awaiting_bid = self.freight.lots.values().filter(|lot| lot.auto_sale_pending())
            .map(|lot| lot.id).collect();
        Ok(())
    }
}

#[cfg(test)]
#[path = "formal_freight/policy_tests.rs"]
mod policy_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{formal_bootstrap::WorldBootstrap, transport::TransportMode};

    const GOOD: &str = "potatoes";
    const FRANCE: &str = "country_fra";

    fn restore(bootstrap: &WorldBootstrap, world: &InitialWorld) -> InitialWorld {
        bootstrap
            .restore_native(serde_json::from_value(world.snapshot()).unwrap())
            .unwrap()
    }

    const CARRIER: &str = "firm:opening_paris_workshop";

    fn rail_lot(bootstrap: &WorldBootstrap, to: &str) -> (InitialWorld, u64, Plan) {
        let mut world = bootstrap.create(FRANCE).unwrap();
        let price = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let id = world.buy_freight(GOOD, 1000, price).unwrap();
        let plan = world.quote_freight(id, to, ModeSet::only(TransportMode::Rail)).unwrap();
        (world, id, plan)
    }

    fn cash(world: &InitialWorld, owner: &str) -> i64 {
        world.ledger.default_account(owner).unwrap().cash
    }

    #[test]
    fn carrier_settlement_posts_the_collected_fare_once_on_delivery_and_conserves_cash() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:rouen");
        let account = world.ledger.default_account(CARRIER).unwrap().account_id.to_owned();
        let carrier_before = cash(&world, CARRIER);
        let transport_before = cash(&world, "service:formal_transport");
        let owner_before = world.balance().unwrap().cash;
        let (_, budget) = world.ledger.cash_conservation();
        let arrival = plan.arrival_minute();
        let plan = plan.with_carrier_account(&account);
        assert_eq!(cash(&world, CARRIER), carrier_before);
        assert_eq!(world.balance().unwrap().cash, owner_before);

        let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
        let credit = format!("transport:carrier:{reservation}");
        let paid = world.ledger.payment(&format!("transport:fare:{reservation}")).unwrap().amount;
        assert!(paid > 0);
        assert_eq!(cash(&world, "service:formal_transport"), transport_before + paid);
        let mut world = restore(&bootstrap, &world);
        world.advance_migrated_domains(arrival - 1, &BTreeMap::new()).unwrap();
        assert!(world.transport.moving(reservation));
        assert_eq!(cash(&world, CARRIER), carrier_before);
        assert!(world.ledger.payment(&credit).is_none());

        world.advance_migrated_domains(1, &BTreeMap::new()).unwrap();
        assert_eq!(world.freight.lots[&id].delivery().unwrap(), "place:rouen");
        assert!(world.ledger.has_payment(&credit, TRANSPORT_ACCOUNT, &account, paid,
            "freight", &format!("transport:{reservation}")));
        assert_eq!(world.ledger.payment_minute(&credit), Some(arrival));
        let mut world = restore(&bootstrap, &world);
        world.settle_freight().unwrap();
        assert_eq!(cash(&world, CARRIER), carrier_before + paid);
        assert_eq!(cash(&world, "service:formal_transport"), transport_before);
        assert_eq!(world.balance().unwrap().cash, owner_before - paid);
        assert_eq!(world.ledger.cash_conservation(), (budget, budget));
    }

    #[test]
    fn carrier_settlement_skips_interrupted_dispatch_and_pays_only_the_onward_fare() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:le_havre");
        let first_stop = i64::from(plan.route().legs[0].profile.travel_minutes);
        let account = world.ledger.default_account(CARRIER).unwrap().account_id;
        let before = cash(&world, CARRIER);
        let first = world.dispatch_quoted_freight(id, plan.with_carrier_account(account)).unwrap();
        world.transport.set_closed("rail_rouen_le_havre", true).unwrap();
        world.advance_migrated_domains(first_stop, &BTreeMap::new()).unwrap();
        assert!(matches!(world.freight.lots[&id].state, FreightState::Interrupted { .. }));
        assert!(world.freight.lots[&id].freight_centimes > 0);
        assert!(world.ledger.payment(&format!("transport:refund:{first}")).is_some());
        assert!(world.ledger.payment(&format!("transport:carrier:{first}")).is_none());
        assert_eq!(cash(&world, CARRIER), before);

        let mut world = restore(&bootstrap, &world);
        world.transport.set_closed("rail_rouen_le_havre", false).unwrap();
        let onward = world.quote_freight(id, "place:le_havre", ModeSet::only(TransportMode::Rail)).unwrap();
        let arrival = onward.arrival_minute();
        let next = "firm:opening_paris_bakery";
        let next_before = cash(&world, next);
        let account = world.ledger.default_account(next).unwrap().account_id;
        let second = world.dispatch_quoted_freight(id, onward.with_carrier_account(account)).unwrap();
        let paid = world.ledger.payment(&format!("transport:fare:{second}")).unwrap().amount;
        world.advance_migrated_domains(arrival - first_stop, &BTreeMap::new()).unwrap();
        let world = restore(&bootstrap, &world);
        assert_eq!(cash(&world, CARRIER), before);
        assert_eq!(cash(&world, next), next_before + paid);
        assert!(world.freight.lots[&id].freight_centimes > paid);
    }

    #[test]
    fn carrier_settlement_legacy_lot_and_route_leave_fare_in_transport_account() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let (mut world, id, plan) = rail_lot(&bootstrap, "place:rouen");
        let before = cash(&world, "service:formal_transport");
        let arrival = plan.arrival_minute();
        let reservation = world.dispatch_quoted_freight(id, plan).unwrap();
        let paid = world.ledger.payment(&format!("transport:fare:{reservation}")).unwrap().amount;
        let saved = world.snapshot();
        let lot = &saved["freight"]["lots"][id.to_string()];
        let route = &saved["transport"]["reservations"][reservation.to_string()]["plan"]["route"];
        for record in [lot, &lot["dispatches"][0], route] {
            assert!(!record.as_object().unwrap().contains_key("carrier_account_id"));
        }
        let mut world = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
        world.advance_migrated_domains(arrival, &BTreeMap::new()).unwrap();
        let world = restore(&bootstrap, &world);
        assert_eq!(world.freight.lots[&id].delivery().unwrap(), "place:rouen");
        assert_eq!(cash(&world, "service:formal_transport"), before + paid);
        assert!(world.ledger.payment(&format!("transport:carrier:{reservation}")).is_none());
    }

    #[test]
    fn transport_freight_prices_light_and_heavy_cargo_by_mass_and_honors_a_signed_old_fare() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let from = "place:paris";
        let to = "place:rouen";
        let quote = |world: &mut InitialWorld, good| {
            let price = world.quote_stock(good, 200).unwrap().unit_centimes;
            let lot = world.buy_freight(good, 200, price).unwrap();
            (lot, world.quote_freight(lot, to, rail).unwrap())
        };
        let (_, light) = quote(&mut world, "silk_goods");
        let (heavy, plan) = quote(&mut world, "railway_equipment");
        assert_eq!((light.load_units(), plan.load_units()), (1, 4));
        assert_eq!(light.fare_centimes() * 4, plan.fare_centimes());
        let mass = world.macro_economy.freight_mass("railway_equipment").unwrap();
        assert_eq!(mass.slots(0.2).unwrap(), plan.load_units());
        assert_eq!(mass.slots_milli(200).unwrap(), plan.load_units());

        let old = world.transport.quote_service(from, to, rail, 1, 0, Traffic::PlayerFreight).unwrap();
        let fare = old.fare_centimes();
        let arrival = old.arrival_minute();
        let reservation = world.transport.reserve_freight(old).unwrap();
        world.pay_transport(fare, reservation).unwrap();
        let lot = world.freight.lots.get_mut(&heavy).unwrap();
        lot.dispatches.push(Dispatch { reservation_id: reservation, carrier_account_id: None, from: from.into(), to: to.into(),
            fare_centimes: fare, refund_centimes: 0, landed: None, mass_slots: None });
        lot.freight_centimes = fare;
        lot.state = FreightState::InTransit { reservation_id: reservation, destination: to.into() };
        let mut world = restore(&bootstrap, &world);
        assert_eq!(world.transport.plan(reservation).unwrap().load_units(), 1);
        world.advance_migrated_domains(arrival, &BTreeMap::new()).unwrap();
        assert_eq!(world.freight.lots[&heavy].delivery().unwrap(), to);
        assert_eq!(world.quote_freight(heavy, from, rail).unwrap().load_units(), 4);
    }

    #[test]
    fn finality_transport_freight_purchase_delivery_and_sale_conserve_cash_and_goods_after_restore() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let before = world.macro_economy.markets()[FRANCE].commodities[GOOD];
        let purchase = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let cash = world.balance().unwrap().cash;
        let id = world
            .buy_freight(GOOD, 1000, purchase)
            .unwrap();
        assert_eq!(
            world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory,
            before.inventory - 1.0
        );
        assert_eq!(world.holding_milli(GOOD), 0);
        assert!(world.consume_purchased_stock(GOOD, 1000).is_err());
        let plan = world
            .quote_freight(id, "place:rouen", ModeSet::ALL)
            .unwrap();
        let fare = plan.fare_centimes();
        world
            .dispatch_freight(id, "place:rouen", ModeSet::ALL)
            .unwrap();
        assert!(world.sell_freight(id, before.price_centimes).is_err());
        assert!(world
            .dispatch_freight(id, "place:rouen", ModeSet::ALL)
            .is_err());
        let mut world = restore(&bootstrap, &world);
        world
            .advance_migrated_domains(plan.arrival_minute(), &BTreeMap::new())
            .unwrap();
        assert_eq!(world.player_current_place(), Some("place:paris"));
        // The earlier purchase belongs to the producer. Top up the destination's
        // own purchasing cash independently of those outstanding receipts.
        let market = world.macro_economy.markets()[FRANCE].id.clone();
        let destination = world.stock_center(FRANCE, "place:rouen");
        let bid = world.freight_bid_at(FRANCE, &destination, GOOD, 1000).unwrap();
        let missing = (bid.amount_centimes - world.macro_economy.bid_budget(FRANCE, GOOD, &world.ledger)).max(0);
        if missing > 0 {
            assert!(world.freight_sale_quote(id).is_err());
            let payer = world.balance().unwrap().account_id.to_owned();
            let minute = world.clock().snapshot().total_minutes;
            world.ledger.ensure_market_seller(&market).unwrap();
            world.ledger.transfer("freight-fixture:fund-bid", &payer, &format!("account:market_receipts:{market}"),
                missing, minute, "service_fee", &market).unwrap();
            assert_eq!(world.balance().unwrap().cash, cash - purchase - fare - missing);
        }
        let (sale_price, revenue) = world.freight_sale_quote(id).unwrap();
        assert_eq!((sale_price, revenue), (bid.unit_centimes, bid.amount_centimes));
        assert!(world.sell_freight(id, sale_price + 1).is_err());
        assert_eq!(
            world.sell_freight(id, sale_price).unwrap(),
            revenue - purchase - fare
        );
        let mut world = restore(&bootstrap, &world);
        assert!(world.sell_freight(id, sale_price).is_err());
        assert_eq!(world.balance().unwrap().cash, cash + revenue - purchase - fare - missing);
        assert_eq!(
            world.macro_economy.markets()[FRANCE].commodities[GOOD].inventory,
            before.inventory
        );
        assert_eq!(
            world
                .ledger
                .default_account("service:formal_transport")
                .unwrap()
                .cash,
            fare
        );
        use crate::formal_ledger::{Exception, WINDOW};
        let purchase_price = purchase;
        let purchase = format!("purchase:{}", world.freight.lots[&id].purchase_reference());
        let sale = format!("sale:freight-lot:{id}:place:rouen");
        let minute = world.clock.snapshot().total_minutes;
        world.ledger.mark_exception(&purchase, Exception::RefundPending).unwrap();
        world.close_receipts(minute + WINDOW + 1).unwrap();
        assert!(world.freight.lots.contains_key(&id));
        assert!(world.ledger.payment(&sale).is_some());
        world.ledger.resolve_exception(&purchase, Exception::RefundPending).unwrap();
        world.close_receipts(minute + WINDOW + 1440).unwrap();
        assert!(!world.freight.lots.contains_key(&id));
        assert!(world.ledger.payment(&purchase).is_none() && world.ledger.payment(&sale).is_none());
        assert_eq!(world.freight.next_id().unwrap(), id + 1);
        assert_eq!(world.balance().unwrap().cash, cash + revenue - purchase_price - fare - missing);
    }

    #[test]
    fn transport_freight_interruption_returns_untraveled_fare_and_one_lot_resumes_at_the_stop() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let price = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let id = world.buy_freight(GOOD, 1000, price).unwrap();
        let rail = ModeSet::only(TransportMode::Rail);
        let plan = world.quote_freight(id, "place:le_havre", rail).unwrap();
        let first = plan.route().legs[0].profile;
        world.dispatch_freight(id, "place:le_havre", rail).unwrap();
        world
            .transport
            .set_closed("rail_rouen_le_havre", true)
            .unwrap();
        world
            .advance_migrated_domains(i64::from(first.travel_minutes), &BTreeMap::new())
            .unwrap();
        let mut world = restore(&bootstrap, &world);
        let lot = &world.freight.lots[&id];
        assert_eq!(
            lot.state,
            FreightState::Interrupted {
                place: "place:rouen".into()
            }
        );
        assert_eq!(lot.freight_centimes, i64::from(first.cost_units));
        assert!(world.quote_freight(id, "place:le_havre", rail).is_err());
        world
            .transport
            .set_closed("rail_rouen_le_havre", false)
            .unwrap();
        let onward = world.quote_freight(id, "place:le_havre", rail).unwrap();
        assert_eq!(onward.route().from, "place:rouen");
        world.dispatch_freight(id, "place:le_havre", rail).unwrap();
        world
            .advance_migrated_domains(
                onward.arrival_minute() - world.clock.snapshot().total_minutes,
                &BTreeMap::new(),
            )
            .unwrap();
        let world = restore(&bootstrap, &world);
        assert_eq!(world.freight_lots().count(), 1);
        assert_eq!(
            world.freight.lots[&id].state,
            FreightState::Delivered {
                destination: "place:le_havre".into()
            }
        );
        assert_eq!(
            world.freight.lots[&id].freight_centimes,
            plan.fare_centimes()
        );
    }

    #[test]
    fn transport_freight_japanese_tea_clears_at_the_qing_market_bid() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        let managed = BTreeMap::new();
        world.advance_migrated_domains(2 * crate::formal_clock::MINUTES_PER_DAY, &managed).unwrap();
        let good = "tea";
        let source = "empire_of_japan";
        let destination = "qing_empire";
        let seller = world.macro_economy.markets()[source].id.clone();
        let buyer = world.macro_economy.markets()[destination].id.clone();
        let from_stock = world.macro_economy.markets()[source].commodities[good];
        let purchase = world.quote_stock(good, 1000).unwrap().unit_centimes;
        let seller_cash = world.ledger.market_cash(&seller);
        let player_cash = world.balance().unwrap().cash;
        let lot = world.buy_freight(good, 1000, purchase).unwrap();
        assert_eq!(world.macro_economy.markets()[source].commodities[good].inventory, from_stock.inventory - 1.0);
        assert_eq!(world.ledger.market_cash(&seller), seller_cash + purchase);
        let plan = world.quote_freight(lot, "area:qing_empire", ModeSet::ALL).unwrap();
        let arrival = plan.arrival_minute();
        let fee = plan.fare_centimes();
        assert!(plan.route().legs.iter().any(|leg| leg.mode == TransportMode::Shipping));
        world.dispatch_quoted_freight(lot, plan).unwrap();
        assert_eq!(world.balance().unwrap().cash, player_cash - purchase - fee);
        let mut world = restore(&bootstrap, &world);
        world.advance_migrated_domains(arrival - world.clock.snapshot().total_minutes, &managed).unwrap();
        let stock_at_delivery = world.macro_economy.markets()[destination].commodities[good].inventory;
        // The 58-route network can spend the buyer's reserve before this lot
        // lands. Establish a funded-buyer scenario using existing player cash,
        // rather than assuming an untouched market or creating free money.
        let center = world.stock_center(destination, "area:qing_empire");
        let sale = world.freight_bid_at(destination, &center, good, 1000).unwrap().amount_centimes;
        let funding = (sale - world.macro_economy.bid_budget(destination, good, &world.ledger)).max(0);
        if funding > 0 {
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.ensure_market_seller(&buyer).unwrap();
            let account = world.ledger.default_account(&buyer).unwrap().account_id.to_owned();
            let before = world.balance().unwrap().cash;
            world.ledger.transfer("fixture:tea_buyer", &payer, &account, funding,
                world.clock.snapshot().total_minutes, "loan_issue", "fixture:tea_buyer").unwrap();
            assert_eq!(world.balance().unwrap().cash, before - funding);
        }
        let reserve = world.macro_economy.markets()[destination].gold_reserve_units;
        let local_cash = world.ledger.market_cash(&buyer);
        let cash_at_delivery = world.balance().unwrap().cash;
        let (price, amount) = world.freight_sale_quote(lot).unwrap();
        let net = world.sell_freight(lot, price).unwrap();
        assert_eq!(world.balance().unwrap().cash, cash_at_delivery + amount);
        assert_eq!(world.macro_economy.markets()[destination].commodities[good].inventory, stock_at_delivery + 1.0);
        let redeemed = reserve - world.macro_economy.markets()[destination].gold_reserve_units;
        assert_eq!(redeemed, (amount - local_cash).max(0) as f64);
        assert_eq!(world.ledger.market_cash(&buyer), local_cash + redeemed as i64 - amount);
        assert_eq!(net, amount - purchase - fee);
        let mut world = restore(&bootstrap, &world);
        assert!(world.sell_freight(lot, price).is_err());
        println!("Japanese tea: source {:.3} -> {:.3}; Qing {:.3} -> {:.3}; buy {}, sale {amount}, freight {fee}, net {net}, reserve redeemed {redeemed}",
            from_stock.inventory, from_stock.inventory - 1.0, stock_at_delivery, stock_at_delivery + 1.0, purchase);
    }

    #[test]
    fn transport_freight_australian_wool_reaches_a_british_buyer_at_the_arrival_bid() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("cshapes_gw_901").unwrap();
        let managed = BTreeMap::new();
        let source = "australia_colonies_1900";
        let target = "british_isles_1900";
        let good = "wool";
        let origin = world.macro_economy.markets()[source].commodities[good];
        let purchase = world.quote_stock(good, 1000).unwrap().unit_centimes;
        let lot = world.buy_freight(good, 1000, purchase).unwrap();
        assert_eq!(world.macro_economy.markets()[source].commodities[good].inventory, origin.inventory - 1.0);
        let plan = world.quote_freight(lot, "place:london", ModeSet::ALL).unwrap();
        assert!(plan.route().legs.iter().any(|leg| leg.segment_id == "sea:011"));
        let journey = plan.arrival_minute();
        let fare = plan.fare_centimes();
        world.dispatch_quoted_freight(lot, plan).unwrap();
        let mut world = restore(&bootstrap, &world);
        world.advance_migrated_domains(journey, &managed).unwrap();
        let destination = world.macro_economy.markets()[target].commodities[good].inventory;
        // This is a funded-buyer transport scenario, like the tea route above.
        // Income-sensitive textile orders need not leave a replenishment bid
        // after the voyage. Use existing cash and retain the unfunded rejection.
        let buyer = world.macro_economy.markets()[target].id.clone();
        let center = world.stock_center(target, "place:london");
        let arrival_value = world.freight_bid_at(target, &center, good, 1000).unwrap().amount_centimes;
        let funding = (arrival_value - world.macro_economy.bid_budget(target, good, &world.ledger)).max(0);
        if funding > 0 {
            assert!(world.freight_sale_quote(lot).is_err());
            let payer = world.balance().unwrap().account_id.to_owned();
            world.ledger.ensure_market_seller(&buyer).unwrap();
            let account = world.ledger.default_account(&buyer).unwrap().account_id.to_owned();
            let before = world.balance().unwrap().cash;
            world.ledger.transfer("fixture:wool_buyer", &payer, &account, funding,
                world.clock.snapshot().total_minutes, "loan_issue", "fixture:wool_buyer").unwrap();
            assert_eq!(world.balance().unwrap().cash, before - funding);
        }
        let reserve = world.macro_economy.markets()[target].gold_reserve_units;
        let local_cash = world.ledger.market_cash(&buyer);
        let cash = world.balance().unwrap().cash;
        let (bid, sale) = world.freight_sale_quote(lot).unwrap();
        let net = world.sell_freight(lot, bid).unwrap();
        assert_eq!(world.macro_economy.markets()[target].commodities[good].inventory, destination + 1.0);
        assert_eq!(world.balance().unwrap().cash, cash + sale);
        let redeemed = reserve - world.macro_economy.markets()[target].gold_reserve_units;
        assert_eq!(redeemed, (sale - local_cash).max(0) as f64);
        assert_eq!(world.ledger.market_cash(&buyer), local_cash + redeemed as i64 - sale);
        assert_eq!(net, sale - purchase - fare);
        println!("Australian wool 1 t: source {:.3} -> {:.3}; London {:.3} -> {:.3}; buy {} sale {sale} fare {fare} net {net} arrival minute {journey}",
            origin.inventory, origin.inventory - 1.0, destination, destination + 1.0, purchase);
        assert!(restore(&bootstrap, &world).sell_freight(lot, bid).is_err());
    }

    #[test]
    fn transport_freight_unfunded_destination_preserves_ownership_and_can_forward_the_lot() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create(FRANCE).unwrap();
        let price = world.quote_stock(GOOD, 1000).unwrap().unit_centimes;
        let id = world.buy_freight(GOOD, 1000, price).unwrap();
        let plan = world
            .quote_freight(id, "place:london", ModeSet::ALL)
            .unwrap();
        let arrival = plan.arrival_minute();
        world.dispatch_quoted_freight(id, plan).unwrap();
        world
            .advance_migrated_domains(arrival, &BTreeMap::new())
            .unwrap();
        // Today's formal market can use both receipts and its finite reserve.
        // Make the intended unfunded buyer explicit in this saved test scenario.
        let market = world.macro_economy.markets()["british_isles_1900"].id.clone();
        let available = world.ledger.market_cash(&market);
        if available > 0 {
            let account = world.ledger.default_account(&market).unwrap().account_id.to_owned();
            world.ledger.reserve("fixture:unfunded_buyer", &account, available).unwrap();
        }
        let mut save = world.snapshot();
        let states = &mut save["markets"][1].as_array_mut().unwrap().iter_mut()
            .find(|row| row[0] == "market_states").unwrap()[1][1];
        let state = &mut states.as_array_mut().unwrap().iter_mut()
            .find(|row| row[0] == market).unwrap()[1][1];
        state.as_array_mut().unwrap().iter_mut().find(|row| row[0] == "gold_reserve_units").unwrap()[1]
            = crate::legacy_variant::encode_number(0.);
        let mut world = bootstrap.restore_native(serde_json::from_value(save).unwrap()).unwrap();
        assert_eq!(world.macro_economy.bid_budget("british_isles_1900", GOOD, &world.ledger), 0);
        let cash = world.balance().unwrap().cash;
        assert!(world.freight_sale_quote(id).is_err());
        assert!(world.sell_freight(id, price).is_err());
        assert_eq!(world.balance().unwrap().cash, cash);
        assert_eq!(
            world.freight.lots[&id].state,
            FreightState::Delivered {
                destination: "place:london".into()
            }
        );
        let onward = world
            .quote_freight(id, "place:le_havre", ModeSet::ALL)
            .unwrap();
        assert_eq!(onward.route().from, "place:london");
    }
}
