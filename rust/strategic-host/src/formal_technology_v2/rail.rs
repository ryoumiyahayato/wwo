//! Observe completed carriage on the two operating terminals of a direct rail service.
use super::*;
use crate::formal_macro::{SettlementMode, Shipment};

#[cfg(test)]
#[path = "rail_tests.rs"]
mod tests;

pub(super) struct Stop {
    #[cfg(test)]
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

fn station_polity(world: &InitialWorld, district: AdminId) -> Option<&str> {
    let live = world.administration().get(district)?;
    if let Some(polity) = live.legal_polity_id.as_deref() { return Some(polity); }
    // Historical reference boundaries can register an administration without
    // asserting legal title. Use it only while the original government holds
    // the district. A market unit alone never establishes a station's country.
    let opening = &world.administrative_opening;
    let initial = opening.initial.get(district)?;
    if initial.legal_polity_id.is_some() || live.contested
        || live.occupation != crate::administrative::Occupation::Unoccupied
        || initial.controlling_government_org_id != live.controlling_government_org_id
    {
        return None;
    }
    let polity = opening.market_regions.get(&district)?.polity()?;
    let government = world.government_scaffold_for_polity(polity)?;
    (live.controlling_government_org_id.as_deref()? == government.organization.as_str()).then_some(polity)
}

fn stop(world: &InitialWorld, station: &str, lookup: &BTreeMap<&str, u16>) -> Option<Stop> {
    let network = world.transport.network();
    let [_lon, _lat] = network.node_coordinates(station)?;
    let district = world.administrative_opening.station_district(network, station)?;
    let polity = station_polity(world, district)?;
    let country = *lookup.get(polity.strip_prefix("state:").unwrap_or(polity))?;
    Some(Stop {
        #[cfg(test)]
        origin: Origin {
            site_id: station.to_owned(),
            longitude_e6: (_lon * 1_000_000.0).round() as i32,
            latitude_e6: (_lat * 1_000_000.0).round() as i32,
        },
        district,
        site: Site { country, locality: district.index() as u32 },
    })
}

fn paid_service(world: &InitialWorld, row: &Shipment, minute: i64, lookup: &BTreeMap<&str, u16>)
    -> Result<[Stop; 2], &'static str>
{
    let c = row.carriage.as_ref().ok_or("missing carriage")?;
    if c.arrival_minute <= minute - MINUTES_PER_DAY || c.arrival_minute > minute {
        return Err("outside the closing day");
    }
    if c.held || c.returning { return Err("held or returning cargo"); }
    if c.fare_centimes <= 0 || row.value_centimes <= 0 { return Err("no fare or invoice value"); }
    let edge = world.transport.network().segment(&row.route_id).ok_or("unknown segment")?;
    if edge.mode != TransportMode::Rail || edge.prototype_only { return Err("no operating rail segment"); }
    if world.transport.plan(c.reservation).is_some() { return Err("reservation still open"); }
    let [a, b] = c.centers.as_ref().ok_or("missing contract places")?;
    let [source, destination] = c.stock_markets.as_ref().ok_or("missing warehouse keys")?;
    let from = terminal(world, a, source, &row.origin).ok_or("origin warehouse or terminal mismatch")?;
    let to = terminal(world, b, destination, &row.destination).ok_or("receiving warehouse or terminal mismatch")?;
    // route_id is only the longest leg. Require the original dispatch terminal,
    // the contracted receiving terminal and the permitted direction of this leg.
    if c.from != from || !(edge.from == from && edge.to == to
        || edge.bidirectional && edge.to == from && edge.from == to)
    {
        return Err("segment does not connect the contracted terminals in this direction");
    }
    let departure = stop(world, from, lookup).ok_or("unresolved departure location or polity")?;
    let arrival = stop(world, to, lookup).ok_or("unresolved arrival location or polity")?;
    if departure.district == arrival.district { return Err("same district"); }

    let markets = world.macro_economy.markets();
    let ledger = &world.ledger;
    let net = row.received_units();
    let ticket = format!("carriage:{}", c.reservation);
    let paid = ledger.payment_minute(&ticket).ok_or("missing fare receipt")?;
    if !net.is_finite() || net <= 0. { return Err("no usable cargo received"); }
    if !row.valid_invoice() { return Err("invalid invoice"); }
    let seller = markets.get(&row.origin).ok_or("missing origin market")?;
    let buyer = markets.get(&row.destination).ok_or("missing destination market")?;
    if !row.check_payments(c, ledger, &seller.id, &buyer.id) { return Err("payment mismatch"); }
    if !ledger.has_payment_batch(&row.id) { return Err("missing checkout batch"); }
    if ledger.disputed(&row.id) || ledger.disputed(&ticket) { return Err("disputed shipment or fare"); }
    if ledger.payment(&format!("held-refund:{}", c.reservation)).is_some() { return Err("fare refunded"); }
    if paid < 0 || paid > c.arrival_minute || paid / 60 < row.dispatch_hour {
        return Err("fare payment outside carriage interval");
    }
    // A domestic open-market transfer settles the invoice between warehouse
    // tills. Its checkout batch only charges the fare to the common account.
    let goods = match row.settlement() {
        SettlementMode::Relief(terms) => Some(terms.receipt(row, c)),
        SettlementMode::OpenMarket if row.origin == row.destination => None,
        _ => Some(format!("goods:{}", row.id)),
    };
    if let Some(id) = goods {
        let at = ledger.payment_minute(&id).ok_or("missing goods receipt")?;
        if ledger.disputed(&id) || at / 60 != row.dispatch_hour || at > paid {
            return Err("disputed or mistimed goods receipt");
        }
    }
    Ok([departure, arrival])
}

pub(super) fn arrivals(world: &InitialWorld, rows: &[Shipment], minute: i64) -> Vec<[Stop; 2]> {
    let lookup = countries(&world.sources).map(|(i, id)| (id, i)).collect();
    let mut shipments = BTreeSet::new();
    let mut tickets = BTreeSet::new();
    rows.iter().filter_map(|row| {
        let pair = paid_service(world, row, minute, &lookup).ok()?;
        let ticket = row.carriage.as_ref()?.reservation;
        (shipments.insert(&row.id) && tickets.insert(ticket)).then_some(pair)
    }).collect()
}

// Reconstruct the old station counters solely for archive compatibility tests.
#[cfg(test)]
fn legacy_record(book: &mut HostTechnology, contacts: &[[Stop; 2]]) -> BTreeMap<String, Origin> {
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
