//! Migration settlement metadata; no seat, person or credit is recreated here.
use super::*;
use crate::transport::operations::{FirstBoard, MigrationJourney};

/// The payment cannot follow the first observed boarding. Unknown old
/// timestamps stay unknown: only bounds supported by actual evidence apply.
pub(super) fn payment_precedes_journey(journey: MigrationJourney, paid: i64, as_of: i64) -> bool {
    journey.paid && (0..=as_of).contains(&paid)
        && !matches!(journey.first, FirstBoard::At(first) if first < paid)
}

// Two separately established facts at closure: the census pool / station
// binding resolved while the live plan exists, and the physical plan end.
// For a market fallback, seal the actual selected market, not today's book.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DestinationWitness {
    pool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fallback_market: Option<String>,
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PaidFare {
    booking:u64, minute:i64, carrier:String, by_class:[i64;5],
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Terminal {
    journey:MigrationJourney,
    // Required evidence copied from the verified frozen manifest, not fare receipts.
    savings: super::landed_principal::TerminalSavings,
    last_reservation:u64,
    source:String, destination:String, source_market:String,
    original:[u64;5], survivors:[u64;5], contract:u32,
    // Time of final census outcome, not evidence of food or service performed.
    census_minute:i64,
    contract_end:String, // exact contracted destination when this reservation was retired
    // Required for both terminal outcomes and still-moving empty tails.
    destination_witness: DestinationWitness,
    safe_terminals:(String,Option<String>), // occupied leg endpoints, or sole current station
    // None only for an extinct batch physically in transit.
    stopped:Option<(i64,String)>,
    // Pre-fare legacy saves never acquire a paid receipt.
    paid:Option<PaidFare>,
}

impl Terminal {
    pub(super) fn has_fare(&self)->bool {self.paid.is_some()}
    pub(super) fn savings_booking(&self)->u64 {self.journey.anchor}
    pub(super) fn savings_market_pair(&self)->Option<(&str,&str)> {self.savings.markets()}
    pub(super) fn savings_census_minute(&self)->i64 {self.census_minute}
    pub(super) fn postable_principal(&self)->io::Result<Option<[i64;5]>> {
        self.savings.payable(&self.source_market,self.original,self.survivors)
    }
    fn key(&self)->u64 { self.paid.as_ref().map_or(self.journey.anchor,|p|p.booking) }
    fn extinct(&self)->bool { self.survivors==[0;5] }
}

pub(super) struct ExtinctTransition {
    row:Terminal, aboard:bool,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn bind_p114_transport_legacy(&mut self,strict:bool)->io::Result<()> {
        if !strict {
            for row in self.migration.pending.values() {
                self.transport.bind_legacy_migration_journey(row.reservation,
                    row.ticket.as_ref().map(|t|t.booking),!row.traversed.is_empty())?;
            }
        }
        Ok(())
    }

    fn witness_terminal_destination(&self, pool: &str, route_end: &str) -> Option<DestinationWitness> {
        if self.migration_node(pool)? != route_end { return None; }
        let native = self.migration_catalog_station(pool);
        let fallback_market = if native == Some(route_end) {
            None
        } else {
            let book = self.administrative_market_book.as_ref()?;
            let market = if native.is_none() { book.settlement_market(pool)? }
                else { book.pool_markets.get(pool)? };
            let stop = self.transport.network().routing_node(market.strip_prefix("market:center:")?)?;
            if stop != route_end { return None; }
            Some(market.clone())
        };
        Some(DestinationWitness { pool: pool.to_owned(), fallback_market })
    }

    fn terminal_destination_matches(&self, row: &Terminal) -> bool {
        let witness = &row.destination_witness;
        if witness.pool != row.destination { return false; }
        let historical_stop = match &witness.fallback_market {
            Some(market) => market.strip_prefix("market:center:")
                .and_then(|city| self.transport.network().routing_node(city)),
            None => self.migration_catalog_station(&witness.pool),
        };
        historical_stop == Some(row.contract_end.as_str())
    }

    fn validate_terminal_proof(&self,row:&Terminal,now:i64)->bool {
        let network=self.transport.network();
        let valid_stop=|s:&str|network.routing_node(s).is_some();
        let allowed=|s:&str|s==row.safe_terminals.0 || row.safe_terminals.1.as_deref()==Some(s);
        if row.postable_principal().is_err() || !self.terminal_destination_matches(row)
            || !valid_stop(&row.contract_end) || !valid_stop(&row.safe_terminals.0)
            || row.safe_terminals.1.as_ref().is_some_and(|s|!valid_stop(s))
            || row.extinct() && row.census_minute%MINUTES_PER_DAY!=0
            || !row.extinct() && (row.safe_terminals.0!=row.contract_end || row.safe_terminals.1.is_some()
                || row.stopped.as_ref().is_none_or(|(t,p)|*t!=row.census_minute || p!=&row.contract_end))
            || row.stopped.as_ref().is_some_and(|(_,s)|!allowed(s))
            || row.source==row.destination || row.source.is_empty() || row.destination.is_empty()
            || self.population.resident_pool(&row.source).is_none() || self.population.resident_pool(&row.destination).is_none()
            || !self.transport.issued_reservation(row.last_reservation) || !row.journey.valid_at(row.last_reservation,row.census_minute)
            || row.census_minute<0 || row.census_minute>now || row.contract==0
            || row.original.iter().copied().map(u128::from).sum::<u128>() != u128::from(row.contract)
            || row.original.iter().zip(row.survivors).any(|(&o,l)|l>o)
            || row.stopped.as_ref().is_some_and(|(t,place)|*t<row.census_minute || *t>now ||
                self.transport.network().routing_node(place).is_none())
            || !row.extinct() && (row.stopped.is_none() ||
                matches!(row.journey.first,FirstBoard::Awaiting|FirstBoard::LegacyUnknown))
        { return false; }
        match &row.paid {
            None => row.journey.legacy && !row.journey.paid && !self.ledger.has_any_population_fare(row.journey.anchor)
                && !self.ledger.has_any_population_fare(row.last_reservation),
            Some(p) => row.journey.paid && p.booking>0 && p.booking==row.journey.anchor
                && payment_precedes_journey(row.journey,p.minute,row.census_minute)
                && p.by_class.iter().zip(row.original).all(|(&v,n)|v>=0 && (v==0 || n>0))
                && self.ledger.population_fare_proof(p.booking,&row.source_market,&p.carrier,p.by_class)==Some(p.minute),
        }
    }

    pub(super) fn prepare_migration_terminal(&self,key:&str,row:&Migration,minute:i64)->io::Result<Terminal> {
        let bad=||invalid("原票、合同、幸存人数或付款凭据不一致，不能结案。");
        let orig=row.original_funds().ok_or_else(bad)?;
        let live=row.funds.as_ref().ok_or_else(bad)?;
        let journey=self.transport.observed_migration_journey(row.reservation,!row.traversed.is_empty()).ok_or_else(bad)?;
        let plan=self.transport.plan(row.reservation).ok_or_else(bad)?;
        if !self.transport.valid_migration_owner(row.reservation,row.ticket.as_ref().map(|t|t.booking),!row.traversed.is_empty())
            || plan.load_units()!=row.contract_load() || !orig.valid(row.contract_load()) || !live.valid(row.members)
            || orig.source_market!=live.source_market || orig.destination_market!=live.destination_market
            || self.migration_market(migration_source(key))?!=orig.source_market
            || row.members==0 && live.cash!=[0.;5] { return Err(bad()); }
        let destination_witness = self.witness_terminal_destination(&row.destination,&plan.route().to).ok_or_else(bad)?;
        let paid=row.ticket.as_ref().map(|t|->io::Result<_>{
            let paid_at=t.verified_paid_minute(self,&orig,row.reservation,minute).ok_or_else(bad)?;
            Ok(PaidFare {booking:t.booking,minute:paid_at,carrier:t.carrier.clone(),by_class:t.by_class})
        }).transpose()?;
        let aboard=self.transport.migration_aboard(row.reservation).ok_or_else(bad)?;
        if row.members!=0 && self.transport.completed(row.reservation).is_none() {return Err(bad());}
        let stopped=if aboard {None} else {
            Some((minute,self.transport.location(row.reservation).ok_or_else(bad)?.to_owned()))
        };
        let savings=super::landed_principal::TerminalSavings::from_manifest(row)?;
        let record=Terminal {savings,source:migration_source(key).to_owned(),destination:row.destination.clone(),
            source_market:orig.source_market,original:orig.classes,survivors:live.classes,contract:row.contract_load(),
            census_minute:minute,contract_end:plan.route().to.clone(),destination_witness,safe_terminals:self.transport.migration_safe_terminals(row.reservation).ok_or_else(bad)?,
            journey,last_reservation:row.reservation,stopped,paid};
        if self.migration.terminals.contains_key(&record.key())
            || self.migration.extinct_transit.contains_key(&record.last_reservation)
            || !self.validate_terminal_proof(&record,minute) {return Err(bad());}
        Ok(record)
    }

    pub(super) fn prepare_extinct_migration(&self,key:&str,planned_row:&Migration)->io::Result<ExtinctTransition> {
        let bad=||invalid("全灭终结需要唯一实付原票或明确旧档及有效合同。");
        if planned_row.members!=0 || self.migration.rail_fares_due.contains_key(key)
            || self.migration.pending.get(key).is_none_or(|old|old.reservation!=planned_row.reservation) {return Err(bad());}
        let row=self.prepare_migration_terminal(key,planned_row,self.transport.migration_clock())?;
        let aboard=row.stopped.is_none();
        Ok(ExtinctTransition {row,aboard})
    }

    // All validation has completed for the whole population day before this
    // is called. No fallible account or population operation remains.
    pub(super) fn commit_extinct_migration(&mut self,key:String,transition:ExtinctTransition) {
        let ExtinctTransition{row,aboard}=transition;
        let id=row.last_reservation;
        self.migration.pending.remove(&key).expect("preflighted manifest");
        if aboard {
            self.transport.stop(id).expect("preflighted aboard reservation");
            self.migration.extinct_transit.insert(id,row);
        } else {
            self.transport.finish(id);
            self.migration.terminals.insert(row.key(),row);
        }
        self.migration.revision=self.migration.revision.wrapping_add(1);
    }

    pub(in crate::formal_bootstrap) fn finish_extinct_transit(&mut self,minute:i64)->io::Result<()> {
        // Only currently travelling empty contracts. No census, routefinding,
        // active-ticket rescans or iteration over accumulated terminal history.
        let mut done=Vec::new();
        for (&id,row) in &self.migration.extinct_transit {
            match self.transport.migration_aboard(id) {
                Some(true) if self.transport.migration_waiting_safe_stop(id)==Some(true)=>continue,
                Some(false) if self.transport.held(id).is_some() || self.transport.completed(id).is_some()=>{
                    if row.census_minute>minute || self.migration.terminals.contains_key(&row.key()) {return Err(invalid("重复或倒序结案。"));}
                    let place=self.transport.location(id).expect("known safe stop");
                    if place!=row.safe_terminals.0 && row.safe_terminals.1.as_deref()!=Some(place) {return Err(invalid("非原占用航段的安全端点。"));}
                    done.push((id,place.to_owned()));
                }
                _=>return Err(invalid("全灭运输尾单脱离安全停靠状态。")),
            }
        }
        for (id,stop) in done {
            let mut row=self.migration.extinct_transit.remove(&id).expect("prepared tail");
            row.stopped=Some((minute,stop));
            self.transport.finish(id);
            self.migration.terminals.insert(row.key(),row);
            self.migration.revision=self.migration.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub(super) fn record_migration_terminal(&mut self,row:Terminal) {
        self.migration.terminals.insert(row.key(),row);
    }

    // Save/restore only. No terminal history scans during ordinary ticks.
    pub(super) fn valid_migration_terminals(&self,reservations:&mut BTreeSet<u64>)->bool {
        let mut seen=BTreeSet::new();
        let mut paying=BTreeSet::new();
        // Booking and latest reservation can be identical within one row, not between owners.
        let mut own=|a:u64,b:u64,c:u64|seen.insert(a) && (b==a || seen.insert(b)) && (c==a || c==b || seen.insert(c));
        for row in self.migration.pending.values() {
            let Some(trace)=self.transport.migration_journey(row.reservation) else {return false};
            let ticket=row.ticket.as_ref().map(|t|t.booking);
            if let Some(id)=ticket {if !paying.insert(id) {return false;}}
            if !self.transport.valid_migration_owner(row.reservation,ticket,!row.traversed.is_empty())
                || !own(ticket.unwrap_or(trace.anchor),trace.anchor,row.reservation)
                || ticket.is_none() && (self.ledger.has_any_population_fare(trace.anchor) || self.ledger.has_any_population_fare(row.reservation)) {return false;}
        }
        let now=self.clock.snapshot().total_minutes;
        for (&id,row) in &self.migration.extinct_transit {
            if let Some(p)=&row.paid {if !paying.insert(p.booking){return false;}}
            if id!=row.last_reservation || !row.extinct() || row.stopped.is_some() || !reservations.insert(id)
                || !own(row.key(),row.journey.anchor,id) || !self.validate_terminal_proof(row,now)
                || self.transport.migration_waiting_safe_stop(id)!=Some(true)
                || self.transport.migration_journey(id)!=Some(row.journey)
                || self.transport.plan(id).is_none_or(|p|p.load_units()!=row.contract || p.route().to!=row.contract_end)
                || self.transport.migration_safe_terminals(id).is_none_or(|(a,b)| {
                    let allowed=|s:&str|s==row.safe_terminals.0 || Some(s)==row.safe_terminals.1.as_deref();
                    !allowed(&a) || b.as_deref().is_some_and(|s|!allowed(s))
                }) {return false;}
        }
        for (&id,row) in &self.migration.terminals {
            if let Some(p)=&row.paid {if !paying.insert(p.booking){return false;}}
            if id!=row.key() || row.stopped.is_none() || !own(id,row.journey.anchor,row.last_reservation)
                || !self.validate_terminal_proof(row,now)
                || [id,row.journey.anchor,row.last_reservation].iter().any(|&n|self.transport.plan(n).is_some()) {return false;}
        }
        if !self.transport.imported_population_fares().all(|n|paying.contains(&n)) {return false;}
        let mut actual=BTreeSet::new();
        for id in self.ledger.population_fare_bookings() {
            let Some(id)=id else{return false;};
            if !self.transport.issued_reservation(id) || !actual.insert(id)
                || self.transport.audits_population_fare(id) && !paying.contains(&id) {return false;}
        }
        paying.is_subset(&actual)
    }
}
