//! One circuit belongs to one immutable pair of exchanges (validate_poles).
//! The current desk survives intraday saves. File voice receipts before
//! reserve_calls replaces it, including consultations not kept as copies.
use super::*;
use crate::tech_v2::milestones::{ChronicleEntry, Observation, ObservedFact, Origin};

const EVENT: &str = "public_telephone_network";
const CALLS: usize = 5;

pub struct PublicTelephoneFirst<'a> {
    pub connected_minute: i64,
    pub confirmed_day: i32,
    pub operator: &'a str,
    pub exchanges: [&'a str; 2],
    pub subscribers: [&'a str; 2],
}

impl InitialWorld {
    fn telephone_entry(&self) -> Option<&ChronicleEntry> {
        self.live_technology_v2().chronicle().entries().iter().find(|e| e.milestone_id == EVENT)
    }

    fn voice_origin(&self, r: &Route, s: &Session) -> Option<Origin> {
        let [lon, lat] = self.transport.network().node_coordinates(r.nodes.get(s.meeting.from)?)?;
        Some(Origin {
            site_id: format!("telephone:{}", r.edge),
            longitude_e6: (lon * 1_000_000.).round() as i32,
            latitude_e6: (lat * 1_000_000.).round() as i32,
        })
    }

    /// The actual fifth connection and its following midnight confirmation.
    pub fn public_telephone_network_first(&self) -> Option<PublicTelephoneFirst<'_>> {
        let entry = self.telephone_entry()?;
        let edge = entry.origin.site_id.strip_prefix("telephone:")?;
        let lines = &self.telegraph.phones.trunks;
        let route = &lines.lines.get(edge)?.route;
        let call = lines.desk.voice.get(edge)?.get(CALLS - 1)?;
        let connected_minute = self.ledger.payment_minute(&call.meeting.ids()[0])?;
        if entry.subject_id != route.gov || entry.origin != self.voice_origin(route, call)?
            || i64::from(entry.day) != call.meeting.day + 1
            || connected_minute != call.meeting.day * DAY + CONNECT
        {
            return None;
        }
        Some(PublicTelephoneFirst {
            connected_minute,
            confirmed_day: entry.day,
            operator: &route.gov,
            exchanges: route.centers.each_ref().map(String::as_str),
            subscribers: call.meeting.who.each_ref().map(|p| p.org.as_str()),
        })
    }

    // Check payment exceptions again at the first's settlement. A later
    // interruption to live traffic cannot undo an earlier completed call.
    fn voice_undisputed(&self, r: &Route, s: &Session) -> bool {
        let m = &s.meeting;
        let ledger = &self.ledger;
        !ledger.disputed(&m.batch()) && m.ids().iter().all(|id| !ledger.disputed(id))
            && r.centers.iter().all(|center| {
                let batch = self.telegraph.phones.stations[center].site.batch(m.day);
                !ledger.disputed(&batch) && !ledger.disputed(&format!("{batch}:pay"))
                    && !ledger.disputed(&format!("{batch}:{POWER}"))
            })
    }

    pub(super) fn close_subscriber_calls(&mut self, day: i64) {
        if self.telegraph.phones.trunks.desk.current.is_empty() || self.telephone_entry().is_some() {
            return;
        }
        let mut voice = std::mem::take(&mut self.telegraph.phones.trunks.desk.voice);
        let net = &self.telegraph.phones;
        for (edge, s) in &net.trunks.desk.current {
            let m = &s.meeting;
            if m.print || m.day != day - 1 || s.result.is_none() || &m.edge != edge { continue; }
            let c = &net.trunks.lines[edge];
            let r = &c.route;
            if r.centers[0] == r.centers[1] || c.remaining() != [0, 0]
                || !r.centers.iter().all(|a| net.stations.get(a).is_some_and(|station|
                    station.site.owner == r.gov && station.work.len() == ORDER.len()
                        && station.clean(&self.ledger)))
                || c.paid.iter().any(|p| !r.clean(&self.ledger, p))
                || !self.voice_undisputed(r, s) || self.validate_call_receipts(r, s).is_err()
            {
                continue;
            }
            let calls = voice.entry(edge.clone()).or_default();
            calls.retain(|old| self.voice_undisputed(r, old));
            if calls.len() < CALLS && calls.last().is_none_or(|old| old.meeting.day < m.day) {
                calls.push(s.clone());
            }
        }
        self.telegraph.phones.trunks.desk.voice = voice;
    }

    pub(in crate::formal_bootstrap) fn observe_public_telephone(
        &mut self, day: i64, facts: &mut Vec<Observation>,
    ) {
        let lines = &self.telegraph.phones.trunks;
        if lines.desk.voice.is_empty() || self.telephone_entry().is_some() { return; }
        // The same site-ID order as the chronicle. Retain only the winning
        // five calls once simultaneous firsts have been compared.
        let Some((edge, calls)) = lines.desk.voice.iter().find(|(_, calls)|
            calls.len() == CALLS && calls[CALLS - 1].meeting.day == day - 1)
        else { return };
        let r = &lines.lines[edge].route;
        let Some(origin) = self.voice_origin(r, &calls[CALLS - 1]) else { return };
        facts.push(Observation {
            origin,
            subject_id: r.gov.clone(),
            fact: ObservedFact::PublicTelephoneNetwork {
                public_exchanges_in_service: 2,
                completed_interexchange_subscriber_calls: CALLS as u32,
            },
        });
        let winner = edge.clone();
        self.telegraph.phones.trunks.desk.voice.retain(|k, _| k == &winner);
    }

    pub(super) fn validate_subscriber_calls(&self, valid: impl Fn(&Meeting) -> bool) -> io::Result<()> {
        let lines = &self.telegraph.phones.trunks;
        for (edge, calls) in &lines.desk.voice {
            if calls.is_empty() || calls.len() > CALLS
                || calls.windows(2).any(|pair| pair[0].meeting.day >= pair[1].meeting.day)
            {
                return Err(invalid("跨局通话记录重复或超限"));
            }
            for s in calls {
                let m = &s.meeting;
                if &m.edge != edge || !(0..self.clock.current_day()).contains(&m.day)
                    || m.print || s.result.is_none() || !valid(m)
                {
                    return Err(invalid("跨局通话记录缺少实际接通"));
                }
                self.validate_call_receipts(&lines.lines[edge].route, s)?;
            }
        }
        if (lines.desk.voice.values().any(|v| v.len() == CALLS)
            || self.telephone_entry().is_some_and(|e| e.origin.site_id.starts_with("telephone:")))
            && (lines.desk.voice.len() != 1 || self.public_telephone_network_first().is_none())
        {
            return Err(invalid("跨局第五通电话与史册不符"));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "phone_history_tests.rs"]
mod tests;
