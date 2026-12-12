use super::InitialWorld;
use crate::{
    formal_clock::MINUTES_PER_HOUR,
    formal_ledger::LedgerPayment,
    formal_macro::Shipment,
    transport::operations::{ActiveVehicle, ReservedLeg, Traffic},
};
use std::collections::BTreeSet;
use crate::administrative::{AdminId, DistrictMarketQuote};
pub use super::administration::MarketPopulation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipmentStatus {
    Scheduled,
    InTransit,
    Returning,
    Held,
    Delivered,
    LegacyInTransit,
}

pub struct TradeShipment<'a> {
    pub shipment: &'a Shipment,
    pub status: ShipmentStatus,
    /// Last reached station. During movement this is the station behind the vehicle.
    pub at: Option<&'a str>,
    pub arrival_minute: Option<i64>,
    pub load_units: Option<u32>,
    pub goods_payment: Option<LedgerPayment<'a>>,
    /// The ledger entry for the latest carriage. An earlier carriage may have been refunded.
    pub freight_payment: Option<LedgerPayment<'a>>,
    pub refund: Option<LedgerPayment<'a>>,
}

pub struct EconomicTransportFlow<'a> {
    pub reservation_id: u64,
    pub from: &'a str,
    pub to: &'a str,
    pub load_units: u32,
    /// Capacity occupancy window for this leg; its end may extend during return.
    pub starts: i64,
    pub ends: i64,
    /// Actual reverse-direction progress when intercepted at sea. Capacity
    /// windows remain booked occupancy, not a vehicle-position clock.
    pub return_progress: Option<f64>,
    /// Final booked arrival, or the actual return-to-port event after interception.
    pub arrival_minute: i64,
}

pub struct SegmentReservation<'a> {
    pub reservation_id: u64,
    pub from: &'a str,
    pub to: &'a str,
    pub load_units: u32,
    pub starts: i64,
    pub ends: i64,
    pub moving: bool,
    pub freight: bool,
    /// Only populated when the current player can manage the booked lot.
    pub freight_lot: Option<u64>,
}

pub struct SegmentEconomy<'a> {
    pub from_market: Option<&'a str>,
    pub to_market: Option<&'a str>,
    pub reservations: Vec<SegmentReservation<'a>>,
    pub trade: Vec<TradeShipment<'a>>,
    /// Completed records carry the stored corridor identity.
    pub last_arrivals: Vec<TradeShipment<'a>>,
    pub interrupted_trade: Vec<TradeShipment<'a>>,
}

pub struct MarketOpportunity<'a> {
    pub place: &'a str,
    pub point: [f64; 2],
    pub unit: &'a str,
    pub ask: Option<i64>,
    pub bid: Option<i64>,
    pub stock: i64,
    pub production: f64,
    pub demand: f64,
    pub carrier: bool,
    pub pending_order: i64,
}

pub struct FirmMaterialOrder<'a> {
    pub reference: String,
    pub buyer: &'a str,
    pub seller: &'a str,
    pub from: &'a str,
    pub to: &'a str,
    pub requested: i64,
    pub pending: i64,
    pub delivered: i64,
    pub order_day: i64,
    pub delivery_day: Option<i64>,
    pub goods_payment: Option<LedgerPayment<'a>>,
}

impl InitialWorld {
    /// Last daily clearing of the catchment serving this resident pool.
    /// Shared markets are reported once at their actual scope. No per-village
    /// shares are imputed. Missing bindings or an unsettled opening return None.
    pub fn regional_livelihood(&self, pool: &str) -> Option<crate::formal_population::RegionalLivelihood<'_>> {
        let book = self.administrative_market_book()?;
        let center = book.pool_markets.get(pool)?;
        let close = self.macro_economy.last_settlement_hour() * MINUTES_PER_HOUR;
        if close == 0 || self.pending_day_start.is_some() { return None; }
        let migration = self.population.settled_migration(close, |p| {
            book.pool_markets.get(p) == Some(center)
        });
        let (subsistence, cash) = self.macro_economy.household_flows(center)?;
        Some(crate::formal_population::RegionalLivelihood {
            market_id: center, settlement_minute: close, subsistence, cash, migration,
        })
    }

    pub fn administrative_price_index(&self, id: AdminId) -> Option<i64> {
        self.administrative_market_population(id)?;
        self.administration().get(id)?.price_index_bp
    }

    /// Population of the district's market catchment, counting each resident once.
    pub fn administrative_market_population(&self, id: AdminId) -> Option<&MarketPopulation> {
        let book = self.administrative_market_book()?;
        let (market_id, _) = book.districts.get(&id)?;
        let node = &book.nodes[market_id];
        self.can_read_polity_record(&node.unit).then_some(&node.population)
    }

    pub fn administrative_market_quote(&self, id: AdminId, good: &str) -> Option<DistrictMarketQuote> {
        let book = self.administrative_market_book()?;
        let (market_id, _) = book.districts.get(&id)?;
        let node = &book.nodes[market_id];
        if !self.can_read_polity_record(&node.unit) { return None; }
        book.current_quote(self, market_id, good)
    }

    pub fn market_opportunities<'a>(&'a self, good: &str) -> Vec<MarketOpportunity<'a>> {
        let economy = &self.macro_economy;
        if good == "grain" && economy.commodity_info(good).is_none() {
            let mut sites = std::collections::BTreeMap::new();
            for order in self.firm_material_orders(None).filter(|row| row.pending > 0) {
                if !self.can_read_place_record(order.to) { continue; }
                let (Some(unit), Some(point)) = (self.market_unit_at(order.to), self.place_coordinates(order.to)) else { continue; };
                if !economy.markets().contains_key(unit) { continue; }
                let site = sites.entry(order.to).or_insert_with(|| MarketOpportunity {
                    place: order.to, point, unit, ask: None, bid: None, stock: 0, production: 0., demand: 0.,
                    carrier: self.transport.has_cargo_service(order.to), pending_order: 0,
                });
                site.pending_order += order.pending;
            }
            return sites.into_values().collect();
        }
        if !economy.purchasable(good) { return Vec::new(); }
        let network = self.transport.network();
        economy.markets().keys().filter_map(|unit| {
            if !self.can_read_polity_record(unit) { return None; }
            let local = self.market_unit_for_person(&self.player) == Some(unit.as_str());
            let place = if local { self.player_current_place() } else { network.area_node(unit) }?;
            let point = self.place_coordinates(place)?;
            let center = self.stock_center(unit, place);
            let row = economy.local_good(&center, good)?;
            let stock = (row.inventory * 1000.).floor() as i64;
            let quote = self.local_market_quote(unit, &center, good).ok()?;
            let ask = (stock > 0).then(|| economy.retail_quote(unit, &center, good, stock.min(1000), quote.unit_centimes).ok())
                .flatten().map(|q| q.unit_centimes);
            let carrier = self.transport.has_cargo_service(place);
            let bid = economy.freight_bid(unit, &center, good, 1000, quote.unit_centimes).ok()
                .filter(|bid| economy.bid_budget(unit, good, &self.ledger) >= bid.amount_centimes)
                .map(|bid| bid.unit_centimes);
            if (!local && !carrier) || (ask.is_none() && bid.is_none()) { return None; }
            Some(MarketOpportunity { place, point, unit, ask, bid, stock,
                production: row.produced, demand: row.demanded, carrier, pending_order: 0 })
        }).collect()
    }
    pub fn transport_vehicle(&self, reservation: u64) -> Option<ActiveVehicle<'_>> {
        self.transport.visible_vehicle(reservation)
    }

    pub fn moving_transport_segments(&self) -> impl Iterator<Item = &str> {
        self.transport.moving_segments()
    }

    pub fn freight_movement_revision(&self) -> u64 {
        self.transport.freight_movement_revision()
    }

    pub fn freight_naval_route_blocked(&self, reservation: u64, segment: &str) -> bool {
        self.transport.naval_route_blocked(reservation, segment)
    }

    pub fn commodity_carriages(&self, good: &str) -> BTreeSet<u64> {
        use super::freight::FreightState;
        let shipments = self.macro_economy.shipments().iter()
            .filter(|shipment| shipment.commodity == good && (self.can_read_polity_record(&shipment.origin)
                || self.can_read_polity_record(&shipment.destination)))
            .filter_map(|shipment| shipment.carriage.as_ref().map(|leg| leg.reservation));
        let lots = self.freight_lots().filter(|lot| lot.good == good)
            .filter_map(|lot| match &lot.state {
                FreightState::InTransit { reservation_id, .. } => Some(*reservation_id),
                _ => None,
            });
        shipments.chain(lots).collect()
    }

    pub fn economic_transport_on(&self, segment: &str) -> impl Iterator<Item = EconomicTransportFlow<'_>> {
        self.transport.reserved_legs(segment)
            .filter(|row| row.moving && carries_freight(row.traffic))
            .map(|row| {
                let returning = self.transport.return_arrival_minute(row.id);
                let vehicle = returning.and_then(|_| self.transport.active_vehicle(row.id));
                EconomicTransportFlow {
                    reservation_id: row.id,
                    from: vehicle.as_ref().map_or(row.leg.from.as_str(), |vehicle| vehicle.from),
                    to: vehicle.as_ref().map_or(row.leg.to.as_str(), |vehicle| vehicle.to),
                    load_units: row.load_units,
                    starts: row.starts,
                    ends: row.ends,
                    return_progress: vehicle.map(|vehicle| f64::from(vehicle.progress)),
                    arrival_minute: returning.unwrap_or_else(||
                        self.transport.plan(row.id).expect("reserved leg has a plan").arrival_minute()),
                }
            })
    }

    pub fn transport_economy(&self, segment: &str) -> Option<SegmentEconomy<'_>> {
        let segment = self.transport.network().segment(segment)?;
        let mut trade_reservations = BTreeSet::new();
        let reservations = self.transport.reserved_legs(&segment.id).map(|row| {
            if row.traffic == Traffic::Trade {
                trade_reservations.insert(row.id);
            }
            self.segment_reservation(row)
        }).collect();

        let mut trade = Vec::new();
        let mut interrupted_trade = Vec::new();
        for shipment in self.macro_economy.shipments() {
            if let Some(carriage) = &shipment.carriage {
                if trade_reservations.contains(&carriage.reservation) {
                    trade.push(self.trade_shipment(shipment, false));
                } else if carriage.held && self.transport.held_leg(carriage.reservation)
                    .is_some_and(|leg| leg.segment_id == segment.id) {
                    interrupted_trade.push(self.trade_shipment(shipment, false));
                }
            } else if shipment.route_id == segment.id {
                trade.push(self.trade_shipment(shipment, false));
            }
        }
        let last_arrivals = self.macro_economy.last_arrivals().iter()
            .filter(|shipment| shipment.route_id == segment.id)
            .map(|shipment| self.trade_shipment(shipment, true))
            .collect();
        Some(SegmentEconomy {
            from_market: self.market_unit_at(&segment.from),
            to_market: self.market_unit_at(&segment.to),
            reservations,
            trade,
            last_arrivals,
            interrupted_trade,
        })
    }

    pub fn trade_shipments(&self) -> impl Iterator<Item = TradeShipment<'_>> {
        self.scoped_trade_shipments(None)
    }

    pub fn trade_market_shipments<'a>(&'a self, unit: &'a str) -> impl Iterator<Item = TradeShipment<'a>> + 'a {
        self.scoped_trade_shipments(Some(unit))
    }

    fn scoped_trade_shipments<'a>(&'a self, unit: Option<&'a str>) -> impl Iterator<Item = TradeShipment<'a>> + 'a {
        let economy = &self.macro_economy;
        economy.last_arrivals().iter().map(|shipment| (shipment, true))
            .chain(economy.shipments().iter().map(|shipment| (shipment, false)))
            .filter(move |(shipment, _)| unit.is_none_or(|unit| shipment.origin == unit || shipment.destination == unit))
            .map(move |(shipment, arrived)| self.trade_shipment(shipment, arrived))
    }

    fn segment_reservation<'a>(&'a self, row: ReservedLeg<'a>) -> SegmentReservation<'a> {
        SegmentReservation {
            reservation_id: row.id,
            from: &row.leg.from,
            to: &row.leg.to,
            load_units: row.load_units,
            starts: row.starts,
            ends: row.ends,
            moving: row.moving,
            freight: carries_freight(row.traffic),
            freight_lot: self.freight_for_reservation(row.id).map(|lot| lot.id),
        }
    }

    fn trade_shipment<'a>(&'a self, shipment: &'a Shipment, arrived: bool) -> TradeShipment<'a> {
        let mut read = TradeShipment {
            shipment,
            status: if arrived { ShipmentStatus::Delivered } else { ShipmentStatus::LegacyInTransit },
            at: None,
            arrival_minute: shipment.arrival_hour.checked_mul(MINUTES_PER_HOUR),
            load_units: None,
            goods_payment: None,
            freight_payment: None,
            refund: None,
        };
        if let Some(carriage) = &shipment.carriage {
            let id = carriage.reservation;
            let return_arrival = self.transport.return_arrival_minute(id);
            read.at = self.transport.location(id);
            read.status = if arrived {
                ShipmentStatus::Delivered
            } else if return_arrival.is_some() {
                ShipmentStatus::Returning
            } else if carriage.held {
                ShipmentStatus::Held
            } else if self.transport.moving(id) {
                ShipmentStatus::InTransit
            } else {
                ShipmentStatus::Scheduled
            };
            read.arrival_minute = return_arrival.or_else(||
                (read.status != ShipmentStatus::Held).then_some(carriage.arrival_minute));
            read.load_units = carriage.mass_slots.or_else(|| self.transport.plan(id).map(|plan| plan.load_units()));
            read.goods_payment = self.ledger.payment(&format!("goods:{}", shipment.id));
            read.freight_payment = self.ledger.payment(&format!("carriage:{id}"));
            read.refund = self.ledger.payment(&format!("held-refund:{id}"));
        }
        read
    }
}

fn carries_freight(traffic: Traffic) -> bool {
    matches!(traffic, Traffic::Trade | Traffic::PlayerFreight | Traffic::PriorityFreight)
}

#[cfg(test)]
mod overlay_read_tests {
    use crate::{formal_bootstrap::WorldBootstrap, transport::{ModeSet, TransportMode}};

    #[test]
    fn moving_freight_read_preserves_committed_windows_and_world_state() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let price = world.quote_stock("potatoes", 1000).unwrap().unit_centimes;
        let lot = world.buy_freight("potatoes", 1000, price).unwrap();
        let plan = world.quote_freight(lot, "place:rouen", ModeSet::only(TransportMode::Rail)).unwrap();
        let starts = plan.first_departure_minute();
        let ends = starts + i64::from(plan.route().legs[0].profile.travel_minutes);
        let final_arrival = plan.arrival_minute();
        let segment = plan.route().legs[0].segment_id.clone();
        let reservation = world.dispatch_quoted_freight(lot, plan).unwrap();
        let before = world.snapshot();
        for _ in 0..3 {
            let rows: Vec<_> = world.economic_transport_on(&segment).collect();
            let row = rows.iter().find(|row| row.reservation_id == reservation).unwrap();
            assert_eq!((row.starts, row.ends, row.arrival_minute), (starts, ends, final_arrival));
            assert!(row.starts <= world.clock().snapshot().total_minutes);
            assert!(world.clock().snapshot().total_minutes < row.ends);
        }
        assert_eq!(before, world.snapshot(), "read-only overlay snapshots changed the world");
    }
}

// Same census pools and opening shortage. Only access to outside carriers differs.
#[test]
fn rural_market_population_audit() {
    use super::WorldBootstrap;
    use crate::{formal_clock::MINUTES_PER_DAY, transport::ModeSet};
    use std::collections::BTreeMap;

    const RURAL: &str = "mx_veracruz";
    const CITY: &str = "mx_distrito_federal";
    const UNIT: &str = "mexican_republic";
    let bootstrap = WorldBootstrap::load().unwrap();
    let run = |connected: bool| {
        let mut world = bootstrap.create("empire_of_japan").unwrap();
        world.refresh_administrative_markets();
        let population = |w: &InitialWorld| {
            [RURAL, CITY, UNIT].map(|id| w.population.population_total(id).unwrap())
        };
        let [rural, city, region] = population(&world);
        let [manual, smallholders, ..] = world.population.market_classes(RURAL, rural);
        assert!(smallholders > manual);
        let global = world.population.global_total();
        let book = world.administrative_market_book().unwrap();
        let [from, to] = [CITY, RURAL].map(|id| book.pool_markets[id].clone());
        let [origin, destination] = [CITY, RURAL].map(|id| {
            world.transport().routing_node(id).unwrap().to_owned()
        });
        assert_ne!(from, to);
        assert!(world.regional_livelihood(RURAL).is_none());
        // The city warehouse holds the two pools’ opening rye stock.
        let stock = |id: &str| world.macro_economy.local[id].goods["rye"].inventory;
        let combined = stock(&to) + stock(&from);
        world.macro_economy.set_test_local_inventory(&to, "rye", 0.);
        world.macro_economy.set_test_local_inventory(&from, "rye", combined);
        let links: Vec<_> = world.transport().segments()
            .filter(|s| s.from == destination || s.to == destination)
            .map(|s| s.id.clone()).collect();
        assert!(!links.is_empty());
        if !connected {
            for link in links {
                world.close_transport_segment(&link, true).unwrap();
            }
        }

        // Both worlds request the same shipment and passenger seats.
        let cargo = world.transport.quote_service(&origin, &destination, ModeSet::ALL, 1, 0, Traffic::Trade);
        assert_eq!(cargo.is_ok(), connected, "{:?}", cargo.as_ref().err());
        if let Ok(plan) = cargo {
            let tonnes = combined.min(1.);
            let value = (tonnes * world.macro_economy.local[&from].goods["rye"].unit_price()).ceil() as i64;
            world.macro_economy.book_trade(UNIT, UNIT, "rye", tonnes, value, plan,
                Some([origin, destination]), Some([from, to.clone()]),
                &mut world.transport, &mut world.ledger, 0).unwrap();
        }
        let cohort = world.population.cohorts_in(CITY).find(|(_, _, n)| *n >= 8)
            .map(|(id, _, _)| id.clone());
        let trip = match cohort {
            Some(id) => world.dispatch_cohort_migration(CITY, RURAL, &id, 8, 0),
            None => world.dispatch_background_migration(CITY, RURAL, 8, 0),
        };
        assert_eq!(trip.is_ok(), connected, "{trip:?}");
        assert_eq!(population(&world), [rural, city, region]);
        world.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
        let report = world.regional_livelihood(RURAL).unwrap();
        let other = world.regional_livelihood(CITY).unwrap();
        let market = &world.macro_economy.local[&to];
        let paid = market.funded_household_orders("rye")[0];
        let delivered: f64 = world.macro_economy.last_arrivals().iter()
            .filter(|s| s.commodity == "rye" && world.macro_economy.receiving_market(s) == to)
            .fold(0., |total, s| total + s.units);
        let [r, c, total] = population(&world);
        println!("mx_veracruz connected={connected} {report:?} rye_delivered_t={delivered} rye_paid_t={paid} net={} \
            rural={rural}->{r} city={city}->{c} region={region}->{total} global={global}->{}",
            report.migration.net(), world.population.global_total());
        assert_eq!(delivered, if connected { combined.min(1.) } else { 0. });
        assert!(paid <= delivered);
        assert_eq!(report, world.regional_livelihood(RURAL).unwrap());
        assert_eq!(report.settlement_minute, MINUTES_PER_DAY);
        assert_eq!(report.market_id, to);
        let moved = if connected { 8 } else { 0 };
        assert_eq!((report.migration.incoming, report.migration.outgoing), (moved, 0));
        assert_eq!(report.migration.net(), -other.migration.net());
        assert_eq!([r, c, total], [rural + moved, city - moved, region]);
        assert_eq!(world.population.global_total(), global);
        assert_eq!(report.cash.spent_centimes,
            market.class_accounts.unwrap().iter().map(|a| a.spending as u64).sum::<u64>());
        assert!(report.subsistence.available_to_retain_kg <= report.subsistence.produced_kg);
        (report.subsistence, report.cash, paid)
    };
    let (isolated, local_cash, local_rye) = run(false);
    let (connected, market_cash, market_rye) = run(true);
    assert_eq!(local_rye, 0.);
    assert!(market_rye > 0.);
    assert!(market_cash.food_grams > local_cash.food_grams);
    assert!(market_cash.spent_centimes > local_cash.spent_centimes);
    assert!(isolated.produced_kg > 0.);
    assert!(connected.available_to_retain_kg > 0.);
    // Delivered rye displaces locally grown substitutes in this opening basket.
    assert!(connected.produced_kg < isolated.produced_kg);
    assert!(connected.available_to_retain_kg < isolated.available_to_retain_kg);
}
