//! Observe completed carriage on the two operating terminals of a direct rail service.
use super::*;
use crate::formal_macro::{SettlementMode, Shipment};

#[cfg(test)]
#[path = "rail_tests.rs"]
mod tests;

pub(super) struct Stop {
    origin: Origin,
    district: AdminId,
    pub(super) site: Site,
}

fn terminal<'a>(world: &'a InitialWorld, place: &str, stock: &str, unit: &str) -> Option<&'a str> {
    let network = world.transport.network();
    // The contract names places. Only warehouse keys carry the market prefix.
    let address = stock.strip_prefix("market:center:").or_else(|| network.area_node(unit))?;
    if address != place || world.macro_economy.local.get(stock)?.unit != unit
        || world.transport.freight_unit(place) != Some(unit)
    {
        return None;
    }
    let station = world.transport.freight_terminal(place)?;
    (network.unit_at(station) == Some(unit)).then_some(station)
}

fn stop(world: &InitialWorld, station: &str, lookup: &BTreeMap<&str, u16>) -> Option<Stop> {
    let network = world.transport.network();
    let [lon, lat] = network.node_coordinates(station)?;
    let district = world.administrative_opening.station_district(network, station)?;
    let polity = world.administration().get(district)?.legal_polity_id.as_deref()?;
    let country = *lookup.get(polity.strip_prefix("state:").unwrap_or(polity))?;
    Some(Stop {
        origin: Origin {
            site_id: station.to_owned(),
            longitude_e6: (lon * 1_000_000.0).round() as i32,
            latitude_e6: (lat * 1_000_000.0).round() as i32,
        },
        district,
        site: Site { country, locality: district.index() as u32 },
    })
}

fn paid_service(world: &InitialWorld, row: &Shipment, minute: i64, lookup: &BTreeMap<&str, u16>)
    -> Option<[Stop; 2]>
{
    let c = row.carriage.as_ref()?;
    if c.arrival_minute <= minute - MINUTES_PER_DAY || c.arrival_minute > minute
        || c.held || c.returning || c.fare_centimes <= 0 || row.value_centimes <= 0
    {
        return None;
    }
    let edge = world.transport.network().segment(&row.route_id)?;
    if edge.mode != TransportMode::Rail || edge.prototype_only || world.transport.plan(c.reservation).is_some() {
        return None;
    }
    let [a, b] = c.centers.as_ref()?;
    let [source, destination] = c.stock_markets.as_ref()?;
    let from = terminal(world, a, source, &row.origin)?;
    let to = terminal(world, b, destination, &row.destination)?;
    // route_id is only the longest leg. Require the original dispatch terminal,
    // the contracted receiving terminal and the permitted direction of this leg.
    if c.from != from || !(edge.from == from && edge.to == to
        || edge.bidirectional && edge.to == from && edge.from == to)
    {
        return None;
    }
    let departure = stop(world, from, lookup)?;
    let arrival = stop(world, to, lookup)?;
    if departure.district == arrival.district { return None; }

    let markets = world.macro_economy.markets();
    let ledger = &world.ledger;
    let net = row.received_units();
    let ticket = format!("carriage:{}", c.reservation);
    let paid = ledger.payment_minute(&ticket)?;
    if !net.is_finite() || net <= 0. || !row.valid_invoice()
        || !row.check_payments(c, ledger, &markets.get(&row.origin)?.id, &markets.get(&row.destination)?.id)
        || !ledger.has_payment_batch(&row.id) || ledger.disputed(&row.id) || ledger.disputed(&ticket)
        || ledger.payment(&format!("held-refund:{}", c.reservation)).is_some()
        || paid < 0 || paid > c.arrival_minute || paid / 60 < row.dispatch_hour
    {
        return None;
    }
    // A domestic open-market transfer settles the invoice between warehouse
    // tills. Its checkout batch only charges the fare to the common account.
    let goods = match row.settlement() {
        SettlementMode::Relief(terms) => Some(terms.receipt(row, c)),
        SettlementMode::OpenMarket if row.origin == row.destination => None,
        _ => Some(format!("goods:{}", row.id)),
    };
    if let Some(id) = goods {
        let at = ledger.payment_minute(&id)?;
        if ledger.disputed(&id) || at / 60 != row.dispatch_hour || at > paid { return None; }
    }
    Some([departure, arrival])
}

pub(super) fn arrivals(world: &InitialWorld, rows: &[Shipment], minute: i64) -> Vec<[Stop; 2]> {
    let lookup = countries(&world.sources).map(|(i, id)| (id, i)).collect();
    let mut shipments = BTreeSet::new();
    let mut tickets = BTreeSet::new();
    rows.iter().filter_map(|row| {
        let pair = paid_service(world, row, minute, &lookup)?;
        let ticket = row.carriage.as_ref()?.reservation;
        (shipments.insert(&row.id) && tickets.insert(ticket)).then_some(pair)
    }).collect()
}

pub(super) fn record(book: &mut HostTechnology, contacts: &[[Stop; 2]]) -> BTreeMap<String, Origin> {
    let mut origins = BTreeMap::new();
    if book.state.chronicle().entries().iter().any(|e| e.milestone_id == "interregional_rail_network") {
        return origins;
    }
    // Each station witnesses its own connected star. Never pool independent roots.
    for [a, b] in contacts {
        if a.site.country != b.site.country { continue; }
        for (root, other) in [(a, b), (b, a)] {
            let id = &root.origin.site_id;
            origins.entry(id.clone()).or_insert_with(|| root.origin.clone());
            let row = book.rail_evidence.entry(id.clone()).or_default();
            for region in [root.district, other.district] {
                if row.regions.len() < REGION_TARGET { row.regions.insert(region); }
            }
            row.accepted = (row.accepted + 1).min(RAIL_RECEIPT_TARGET);
        }
    }
    origins
}
