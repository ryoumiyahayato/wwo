//! An outgoing ticket names one rostered power unit. The separate empty
//! return can be held or retried and never supplies a loaded arrival.
use super::*;
use crate::formal_bootstrap::freight::Dispatch;
use crate::tech_v2::milestones::Origin;

fn loaded_destination<'a>(leg: &'a Dispatch, ticket: u64, account: &str, sent: i64) -> Option<&'a str> {
    if leg.reservation_id != ticket || leg.carrier_account_id.as_deref() != Some(account)
        || leg.refund_centimes != 0 || !(0..sent).contains(&leg.lost_milli)
    {
        return None;
    }
    leg.landed.as_deref()
}

struct Haul {
    unit: String,
    ticket: u64,
    dispatched: i64,
    arrived: i64,
    origin: Origin,
}

impl Haul {
    fn record(self, first: &mut BTreeMap<String, u64>, minute: i64, lookup: impl FnOnce(u64) -> Option<Self>)
        -> Option<(String, Origin)>
    {
        if !(minute - DAY..minute).contains(&self.arrived) { return None; }
        let Some(prior) = first.get(&self.unit).copied().and_then(lookup) else {
            first.insert(self.unit, self.ticket);
            return None;
        };
        (self.unit == prior.unit && self.ticket != prior.ticket
            && prior.dispatched < self.dispatched && prior.arrived / DAY < self.arrived / DAY)
            .then_some((self.unit, self.origin))
    }
}

impl InitialWorld {
    fn loaded_haul(&self, t: u64, live: bool) -> Option<Haul> {
        let b = &self.freight.trains;
        let r = b.runs.get(&t)?;
        let e = b.engines.get(&r.owner)?;
        let lot = self.freight.lots.get(&r.lot)?;
        let leg = lot.dispatches.first()?;
        let net = self.transport.network();
        let station = net.routing_node(loaded_destination(leg, t, &e.account, lot.purchase_quantity())?)?;
        let edge = net.segment(&r.edge)?;
        let from = net.routing_node(&e.home)?;
        let ledger = &self.ledger;
        let credit = format!("transport:carrier:{t}");
        let arrived = ledger.payment_minute(&credit)?;
        if e.owner != r.owner || e.installed >= r.day || lot.owner != e.firm
            || lot.origin != e.home || self.transport.plan(t).is_some()
            || net.routing_node(&leg.from)? != from || net.routing_node(&leg.to)? != station
            || net.routing_node(&r.to)? != station || from == station
            || edge.prototype_only || edge.mode != TransportMode::Rail || !edge.bidirectional
            || !((edge.from == from && edge.to == station) || (edge.to == from && edge.from == station))
            || !lot.spot_contract(ledger) || leg.posted_fare(ledger, &e.account).ok()? <= 0
            || arrived <= r.day * DAY || !ledger.has_payment(&credit, TRANSPORT_ACCOUNT,
                &e.account, leg.fare_centimes, "transport_refund", &format!("transport:{t}"))
        {
            return None;
        }
        if live && (ledger.disputed(&credit) || ledger.disputed(&format!("transport:fare:{t}"))
            || ledger.disputed(&format!("purchase:{}", lot.purchase_reference()))
            || r.ids(t).iter().any(|key| ledger.disputed(key)))
        {
            return None;
        }

        // The shed is shared. A diesel draw replaces steam traction on this
        // ticket, so use the installed kit's own purchase identity.
        let id = if let Some(draw) = &r.diesel {
            if draw.kg() <= 0 || live && !b.fuel.clean_draw(draw, ledger) { return None; }
            self.diesel_unit_id(&r.owner, r.day, live)?
        } else {
            if !e.steam || r.coal <= 0 || r.water_before < r.water() { return None; }
            let id = e.id();
            if live && (ledger.disputed(&format!("{id}:wage"))
                || BUILD.iter().any(|(g, _)| ledger.disputed(&format!("{id}:{g}"))))
            {
                return None;
            }
            id
        };
        let [lon, lat] = net.node_coordinates(station)?;
        Some(Haul {
            unit: format!("{}/{id}", r.owner),
            ticket: t,
            dispatched: r.day,
            arrived,
            origin: Origin {
                site_id: station.to_owned(),
                longitude_e6: (lon * 1_000_000.).round() as i32,
                latitude_e6: (lat * 1_000_000.).round() as i32,
            },
        })
    }

    pub(super) fn validate_first_hauls(&self) -> io::Result<()> {
        let boundary = self.clock.current_day() * DAY;
        if !self.freight.trains.first_hauls.is_empty() && self.locomotive_recorded() {
            return Err(invalid("机车重复牵引已记入历史，仍有首票待核"));
        }
        for (unit, &t) in &self.freight.trains.first_hauls {
            if self.loaded_haul(t, false).is_none_or(|h| &h.unit != unit || h.arrived >= boundary) {
                return Err(invalid("机车首次载货到站与车组、货票或结算日不符"));
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn repeated_hauls(&mut self, minute: i64) -> Vec<(String, Origin)> {
        let mut first = std::mem::take(&mut self.freight.trains.first_hauls);
        let b = &self.freight.trains;
        let mut repeated = Vec::new();
        // One shift per owner per day. Daily evidence closes before the next
        // dispatch and before arrivals stamped at exactly this boundary.
        for ticket in b.engines.values().filter_map(|e| e.last) {
            let Some(haul) = self.loaded_haul(ticket, true) else { continue };
            repeated.extend(haul.record(&mut first, minute, |t| self.loaded_haul(t, true)));
        }
        if !repeated.is_empty() { first.clear(); }
        self.freight.trains.first_hauls = first;
        repeated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locomotive_loaded_arrival_excludes_empty_planned_refunded_and_other_carrier() {
        let mut leg = Dispatch {
            reservation_id: 11,
            carrier_account_id: Some("owner".into()),
            from: "place:london".into(),
            to: "place:york".into(),
            landed: None,
            lost_milli: 0,
            fare_centimes: 1,
            refund_centimes: 0,
            ordinary_marine_loss: None,
            mass_slots: Some(1),
        };
        assert_eq!(loaded_destination(&leg, 11, "owner", 20), None);
        leg.landed = Some(leg.to.clone());
        assert_eq!(loaded_destination(&leg, 11, "owner", 20), Some("place:york"));
        assert_eq!(loaded_destination(&leg, 12, "owner", 20), None);
        assert_eq!(loaded_destination(&leg, 11, "other", 20), None);
        assert_eq!(loaded_destination(&leg, 11, "owner", 0), None);
        leg.lost_milli = 20;
        assert_eq!(loaded_destination(&leg, 11, "owner", 20), None);
        leg.lost_milli = 0;
        leg.refund_centimes = 1;
        assert_eq!(loaded_destination(&leg, 11, "owner", 20), None);
    }

    #[test]
    fn locomotive_two_days_same_unit_and_first_ticket_restore() {
        let haul = |unit: &str, ticket, day| Haul {
            unit: unit.into(), ticket, dispatched: day, arrived: day * DAY + 10,
            origin: Origin {
                site_id: "place:york".into(), longitude_e6: -1_082_000, latitude_e6: 53_958_000,
            },
        };
        let mut book: Trains = serde_json::from_str("{}").unwrap();
        assert!(book.first_hauls.is_empty());
        assert!(serde_json::to_value(&book).unwrap().get("first_hauls").is_none());
        let first = || haul("steam", 11, 2);
        assert!(first().record(&mut book.first_hauls, 3 * DAY, |_| unreachable!()).is_none());
        let mut restored: Trains = serde_json::from_slice(&serde_json::to_vec(&book).unwrap()).unwrap();
        let held = &mut restored.first_hauls;
        let prior = |ticket| { assert_eq!(ticket, 11); Some(first()) };
        assert!(haul("steam", 12, 2).record(held, 3 * DAY, prior).is_none());
        assert!(haul("steam", 11, 3).record(held, 4 * DAY, prior).is_none());
        assert!(haul("diesel", 13, 3).record(held, 4 * DAY, |_| unreachable!()).is_none());
        assert!(haul("steam", 14, 4).record(held, 4 * DAY, prior).is_none());
        assert!(haul("steam", 14, 4).record(held, 6 * DAY, prior).is_none());
        let mut late = first();
        late.arrived = 4 * DAY;
        assert!(haul("steam", 14, 4).record(held, 5 * DAY, |_| Some(late)).is_none());
        let repeat = haul("steam", 14, 4).record(held, 5 * DAY, prior).unwrap();
        assert_eq!(repeat.0, "steam");
        assert_eq!(repeat.1.site_id, "place:york");
    }
}
