//! Civilian message service between regional exchanges. These are commercial
//! catchments, not a map of physical landing sites. Postal legs use the game's
//! transport catalogue and its current availability, not a fixed penalty.
use super::super::{InitialWorld, MINUTES_PER_DAY};
use crate::{formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT}, formal_macro::LocalInputs,
    transport::map_data::distance_km};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

pub(crate) const MAX_POST_MINUTES: i64 = 56 * MINUTES_PER_DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CivilCircuit { Atlantic, Channel, Mediterranean, Indian, Eastern }
use CivilCircuit::*;

const CIRCUITS: [CivilCircuit; 5] = [Atlantic, Channel, Mediterranean, Indian, Eastern];
const HUBS: [(&str, &str); 6] = [
    ("united_states_1900", "place:new_york"), ("british_isles_1900", "place:london"),
    ("country_fra", "place:paris"), ("khedivate_of_egypt", "water:khedivate_of_egypt:port_said"),
    ("cshapes_gw_750", "water:cshapes_gw_750:bombay"), ("qing_empire", "water:qing_empire:shanghai")
];

impl CivilCircuit {
    fn mail(self) -> &'static [&'static str] {
        match self { Atlantic => &["sea:001"], Channel => &["shipping_channel"],
            Mediterranean => &["sea:038"], Indian => &["sea:041"], Eastern => &["sea:043","sea:044"] }
    }
    fn id(self) -> &'static str {
        match self { Atlantic => "atlantic", Channel => "channel", Mediterranean => "mediterranean",
            Indian => "indian", Eastern => "eastern" }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outage {
    #[serde(default)] since: i64,
}

impl Outage { pub(super) fn valid(&self, now:i64)->bool { (0..=now).contains(&self.since) } }

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn wire_hubs(&self)->impl Iterator<Item=&'static str>{
        HUBS.into_iter().map(|(_,place)|place)
    }
    /// Civil service status in backbone order. The optional minute is the
    /// start of the current outage. The endpoints identify exchange catchments.
    pub fn civil_wire_status(&self) -> impl Iterator<Item = (CivilCircuit, [&'static str; 2], Option<i64>)> + '_ {
        CIRCUITS.into_iter().enumerate().map(move |(i, circuit)| {
            let since = self.telegraph.cable_outages.get(&circuit).map(|fault| fault.since);
            (circuit, [HUBS[i].0, HUBS[i + 1].0], since)
        })
    }

    /// Register an externally reported loss of civilian service. Re-reporting
    /// the same disruption cannot restart the waiting period or charge again.
    pub fn record_civil_wire_outage(&mut self, circuit: CivilCircuit) -> bool {
        let now = self.clock.snapshot().total_minutes;
        match self.telegraph.cable_outages.entry(circuit) {
            std::collections::btree_map::Entry::Vacant(e) => {e.insert(Outage{since:now}); true}
            _=>false,
        }
    }

    /// Outer None means this pair is outside the modelled backbone. Inner
    /// None means the pair belongs to it but has no currently usable service.
    pub(in crate::formal_bootstrap) fn civil_wire_delay(&self, observer:(&str,[f64;2]),
        source:(&str,[f64;2]), reading:bool) -> Option<Option<i64>> {
        let net = self.transport.network();
        let hub = |(unit,point):(&str,[f64;2])| {
            let i=HUBS.iter().position(|(u,_)| *u==unit)?;
            let p=self.place_coordinates(HUBS[i].1).or_else(|| {
                // Import may canonicalize a pier onto an older map node.
                let (leg,to) = [("sea:001",true),("sea:031",false),("sea:038",false),
                    ("sea:038",true),("sea:041",true),("sea:044",false)][i];
                let edge=net.segment(leg)?;
                net.node_coordinates(if to {&edge.to} else {&edge.from})
            })?;
            let km=distance_km(point,p);
            (km.is_finite() && km<=800.).then_some((i,(km/250.*60.).ceil() as i64))
        };
        let (a,feeder_a)=hub(observer)?;
        let (b,feeder_b)=hub(source)?;
        if a == b {return None;}
        let now=self.clock.snapshot().total_minutes;
        let mut delay=feeder_a;
        for offset in 0..a.abs_diff(b) {
            let index=if a < b {a+offset} else {a-1-offset};
            let c=CIRCUITS[index];
            // One relay service interval comprises transmission plus a clerk's hand transcription.
            // Agreed codebooks remove the latter only at these two exchanges.
            let wire=if self.common_wire_code(HUBS[index],HUBS[index+1]) {30} else {45};
            let leg=if let Some(outage)=self.telegraph.cable_outages.get(&c) {
                let postal=c.mail().iter().try_fold(0i64,|n,id|{
                    let edge=net.segment(id)?;
                    let access=net.availability(&edge.id)?;
                    if !access.open || access.capacity_units==0 ||
                        net.blocked_for_trip(&edge.from,&edge.to).contains(&edge.id) {return None;}
                    n.checked_add(i64::from(edge.profile.travel_minutes))
                });
                if reading {
                    // Information already delivered does not disappear when
                    // a later interruption is reported: retain the last close.
                    let frozen=(now-delay-outage.since).max(0).saturating_add(wire);
                    postal.map_or(frozen,|mail| mail.min(frozen))
                } else if let Some(mail)=postal {mail} else {return Some(None);}
            } else {wire};
            delay=delay.saturating_add(leg);
        }
        let total=delay.saturating_add(feeder_b);
        Some((total<=MAX_POST_MINUTES).then_some(total))
    }

    pub(in crate::formal_bootstrap) fn settle_civil_wire_repairs(&mut self, minute:i64,
        local:&mut BTreeMap<String,LocalInputs>) -> io::Result<()> {
        if self.telegraph.cable_outages.is_empty(){return Ok(());}
        let carriers=self.bulk_carriers();
        for c in CIRCUITS {
            let Some(fault)=self.telegraph.cable_outages.get(&c) else {continue};
            let since=fault.since;
            if minute<since.saturating_add(MINUTES_PER_DAY){continue;}
            let Some(edge)=self.transport.network().segment(c.mail()[0]) else {continue;};
            let ends=[edge.from.clone(),edge.to.clone()];
            let segment=edge.id.clone();
            if self.transport.network().blocked_for_trip(&ends[0],&ends[1]).contains(&segment){continue;}
            for end in ends {
                let Some(cap)=self.transport.service_capacity(&segment,&end) else {continue;};
                if cap.line_used>=cap.line_limit || cap.service_used>=cap.service_limit {continue;}
                let Some(district)=self.administrative_opening.station_district(self.transport.network(),&end) else {continue;};
                if self.administration().get(district).is_none_or(|d|d.contested){continue;}
                let Some(owner)=self.fiscal_district_owner(district).map(str::to_owned) else {continue;};
                let Some((center,_))=self.administrative_market_book().and_then(|b|b.districts.get(&district)) else {continue;};
                let center=center.clone();
                // Charter an existing registered shipping operator at this
                // same port district, never an anonymous nominal ship account.
                let Some((_,operator))=carriers.iter().find(|(n,_)|
                    self.administrative_opening.station_district(self.transport.network(),n)==Some(district)) else {continue;};
                let Some(market)=self.macro_economy.local.get(&center) else {continue;};
                let unit=market.unit.clone();
                let Some(hourly)=market.paid_sector_work(minute)[1].0.filter(|v|(1..=MAX_AMOUNT/16).contains(v)) else {continue;};
                let Some(input)=local.get_mut(&center) else {continue;};
                let Some(budget)=input.resources.district_budget(district) else {continue;};
                if !input.hours.is_finite() || !budget.is_finite() || input.hours<8. || *budget<8.
                    || !(input.people*input.classes[0]>=1.) {continue;}
                let crew=format!("cohort:producers:{center}:0");
                let Some(worker)=self.ledger.default_account(&crew) else {continue;};
                let wage=hourly*8;
                let hire=hourly*4;
                if worker.denomination!=crate::formal_ledger::CURRENCY || MAX_AMOUNT-worker.cash < wage
                    || self.ledger.room_for_receipt(operator).unwrap_or(0)<hire {continue;}
                let worker_id=worker.account_id.to_owned();
                let lots=[("steel",500),("copper",250),("natural_rubber",120),("coal",1000)];
                let Some(cost)=lots.iter().try_fold(0i64,|v,(g,q)| v.checked_add(
                    self.macro_economy.construction_input_quote(&unit,&center,g,*q).ok().filter(|q|*q>0)?)) else {continue;};
                let market_id=self.macro_economy.markets()[&unit].id.clone();
                let seller=Ledger::market_account_id(&market_id);
                let Some(total)=cost.checked_add(wage+hire) else {continue;};
                if cost<=0 || self.discretionary_cash(&owner)<total
                    || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT).min(MAX_AMOUNT-market.receipts_due)<cost {continue;}
                let payer=self.ledger.treasury_account(&owner)?;
                let batch=format!("civil-wire:{}:{since}",c.id());
                let ids=lots.map(|(g,_)|format!("{batch}:{g}"));
                let (wid,hid)=(format!("{batch}:crew"),format!("{batch}:charter"));
                let ledger=&mut self.ledger;
                self.macro_economy.purchase_construction_inputs(&unit,&center,&lots,|costs|{
                    let mut legs: Vec<_>=lots.iter().enumerate().map(|(i,(g,_))|PaymentLeg{id:&ids[i],from:&payer,
                        to:&seller,amount:costs[i],kind:"goods",reference:g}).collect();
                    legs.push(PaymentLeg{id:&wid,from:&payer,to:&worker_id,amount:wage,kind:"wage",reference:c.id()});
                    legs.push(PaymentLeg{id:&hid,from:&payer,to:operator,amount:hire,kind:"service_fee",reference:c.id()});
                    ledger.with_market_seller(&market_id,|l|l.batch_payment(&batch,&legs,minute,&BTreeMap::new()))
                })?;
                *budget-=8.; input.hours-=8.;
                self.telegraph.cable_outages.remove(&c);
                self.telegraph.cable_restored.insert(c,minute);
                break;
            }
        }
        Ok(())
    }
}

impl InitialWorld {
    // Commercial access areas, not physical cable landing sites. Postal
    // diversions remain available to the ordinary market reader only.
    pub(in crate::formal_bootstrap) fn active_wire_window(&self, a:(&str,[f64;2]), b:(&str,[f64;2])) -> Option<(i64,i64)> {
        let i=HUBS.iter().position(|h|h.0==a.0)?;
        let j=HUBS.iter().position(|h|h.0==b.0)?;
        let path=&CIRCUITS[i.min(j)..i.max(j)];
        if path.is_empty() || path.iter().any(|c|self.telegraph.cable_outages.contains_key(c)) {return None;}
        let since=path.iter().filter_map(|c|self.telegraph.cable_restored.get(c)).copied().max().unwrap_or(0);
        Some((self.civil_wire_delay(a,b,false)??,since))
    }
}
