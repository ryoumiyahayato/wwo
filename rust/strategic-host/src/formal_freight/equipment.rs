//! Firm-owned one-machine shipment: reserves existing freight capacity and posts
//! the existing signed firm's own cash. It is not a public warehouse order.
use super::*;
use crate::formal_bootstrap::bulk_trade::EquipmentFreightQuote;
#[path = "kit_coal.rs"]
mod kit_coal;
pub(super) use kit_coal::KitFuel;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MachineSales {
    pub(super) tickets: Vec<u64>,
    pub(super) total: i64,
    pub(super) makers: BTreeMap<String, i64>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OwnedEquipment {
    pub(super) organization: String,
    pub(super) source_stock: String,
    pub(super) destination_stock: String,
    pub(super) hold: String,
    pub(super) duties: Vec<(String, i64)>,
    // Minimum attributable to each original works at the paid withdrawal.
    // This annotation never changes ownership, settlement or dispatch.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) machine_sources: BTreeMap<String, i64>,
    // Stored only on the final ticket, never a customer-specific origin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) machine_sales: Option<Box<MachineSales>>,
    // Requested ceiling, current excess and quote day. A quote has no
    // spending authority until the registered allocation serial is active.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) supplement:Option<(i64,i64,i64)>,
    // Reservation -> (authority serial, voted ceiling, actual increment).
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    pub(super) added_fares:BTreeMap<u64,(u64,i64,i64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) installed_minute: Option<i64>,
}

impl InitialWorld {
    // Only after a vote cleared every pending authority. A stale, unsigned
    // estimate is not a debt or an actual fare paid against an earlier leg.
    pub(in crate::formal_bootstrap) fn retire_expired_kit_quotes(&mut self, stops:&[(u64,u64)]) {
        let day = self.clock.current_day();
        for &(id,_) in stops {
            if let Some(e)=self.freight.lots.get_mut(&id).and_then(|l|l.equipment.as_mut()) {
                if e.supplement.is_some_and(|(_,_,d)|d<day-1) {e.supplement=None;}
            }
        }
    }

    // Missing network nodes and a failed capacity quote are not embargoes.
    pub(in crate::formal_bootstrap) fn kit_embargo(&self, lot: &FreightLot, policy: &TradePolicy) -> Option<bool> {
        let FreightState::Interrupted { place } = &lot.state else { return None };
        let net = self.transport.network();
        let origin = net.routing_node(&lot.origin)?;
        let stop = net.routing_node(place)?;
        let dest = net.routing_node(&lot.dispatches.first()?.to)?;
        Some([origin, stop].into_iter().any(|from|
            policy.modes_for_good(from, dest, None, &lot.good).is_none()))
    }

    pub(in crate::formal_bootstrap) fn kit_routes_available(&mut self, stops: &[(u64,u64)]) -> bool {
        let policy = self.trade_policy();
        let mut fuel = (self.economic_opening.industry_kit_coal() && !stops.is_empty())
            .then(|| KitFuel::active(self));
        for &(id,ticket) in stops {
            let Some(lot) = self.freight.lots.get(&id) else { return false };
            if lot.kit_stop_ticket() != Some(ticket) { return false; }
            let FreightState::Interrupted { place } = &lot.state else { return false };
            let (place,to) = (place.clone(),lot.dispatches[0].to.clone());
            let Ok(units) = self.macro_economy.freight_mass(&lot.good)
                .and_then(|mass| mass.slots_milli(lot.quantity_milli)) else {return false};
            let Ok((plan, _)) = self.remaining_freight_route(id,&place,&to,&policy,units,fuel.as_mut())
                else { return false };
            if !plan.canal_dues_allowed(&self.ledger,true)
                || fuel.as_mut().is_some_and(|f| f.check(self, &plan, true).is_err()) { return false; }
        }
        !stops.is_empty()
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn kit_test_route_blocked_or_unfunded(&mut self,id:u64) -> bool {
        let lot=&self.freight.lots[&id];
        let FreightState::Interrupted{place}=&lot.state else {return false};
        let (place,to)=(place.clone(),lot.dispatches[0].to.clone());
        let available=self.ledger.default_account(lot.owner()).unwrap().available;
        let units=self.macro_economy.freight_mass(&lot.good).unwrap().slots_milli(lot.quantity_milli).unwrap();
        let policy=self.trade_policy();
        match self.quote_remaining_freight(id,&place,&to,&policy,units) {
            Ok(plan)=>plan.fare_centimes()>available || !plan.canal_dues_allowed(&self.ledger,true),
            Err(_)=>true,
        }
    }
    // Quoting a market catchment does not authorize its physical terminal.
    // After dispatch the restriction check uses these actual waybill nodes.
    pub(in crate::formal_bootstrap) fn equipment_trade_modes(&self, from:&str, to:&str,
        good:&str, policy:&TradePolicy) -> Option<ModeSet> {
        let market=policy.modes_for_good(from,to,None,good)?;
        let network=self.transport.network();
        let start=network.routing_node(self.transport.freight_terminal(from)?)?;
        let end=network.routing_node(self.transport.freight_terminal(to)?)?;
        Some(market.intersection(policy.modes_for_good(start,end,None,good)?))
    }

    fn equipment_stop_reason(&self, lot:&FreightLot, place:&str, to:&str, policy:&TradePolicy)->String {
        let network=self.transport.network();
        let Some(target)=network.routing_node(to) else {return "原收货站未接入运输网".into()};
        for (label,source) in [("原货源",lot.origin.as_str()),("停靠站",place)] {
            let Some(node)=network.routing_node(source) else {return format!("{label}未接入运输网")};
            if policy.modes_for_good(node,target,None,&lot.good).is_some() {continue;}
            let from=network.node_label(node).unwrap_or(node);
            let to=network.node_label(target).unwrap_or(target);
            if policy.access(node,target).embargo {
                return format!("{label}{from}至{to}禁运，解禁后重询");
            }
            let good=self.macro_economy.commodity_info(&lot.good).map_or(lot.good.as_str(),|v|v.0);
            return format!("{label}{from}至{to}禁止运送{good}，解禁后重询");
        }
        "待重询运价与运力".into()
    }

    pub(in crate::formal_bootstrap) fn equipment_restriction(&self, lot:&FreightLot,
        policy:&TradePolicy)->Option<String> {
        let FreightState::Interrupted{place}=&lot.state else {return None};
        let to=&lot.dispatches.first()?.to;
        self.freight_trade_modes(lot,place,to,policy).is_none()
            .then(||self.equipment_stop_reason(lot,place,to,policy))
    }

    // The contract identifies the installation site. Only the operating
    // company that bought this cargo can commit its settlement account.
    pub(super) fn equipment_buyer<'a>(&'a self, site: &'a str, owner: &str) -> Option<&'a str> {
        let credit = self.private_credit();
        let operator = credit.active_operator(site)?;
        let org = self.organization(operator)?;
        if org.firm.as_deref() != Some(owner) || !self.organization_operating(operator) {
            return None;
        }
        let account = self.ledger.default_account(owner)?;
        let settlement = credit.sites.get(site).map(|s| s.settlement_account.as_str())
            .or(org.account.as_deref())?;
        (account.account_id == settlement).then_some(operator)
    }

    pub(in crate::formal_bootstrap) fn equipment_operator<'a>(&'a self, lot: &'a FreightLot) -> Option<&'a str> {
        let e = lot.equipment.as_ref()?;
        if e.installed_minute.is_some() { return None; }
        let operator = self.equipment_buyer(&e.organization, &lot.owner)?;
        let receipt = format!("purchase:{}", lot.purchase_reference());
        (self.ledger.payment_party(&receipt, true)? == lot.owner).then_some(operator)
    }

    pub(in crate::formal_bootstrap) fn operated_offer(&self, lot: &FreightLot, org: &str) -> Option<(String,i64,i64,i64)> {
        let e = lot.equipment.as_ref()?;
        e.supplement?;
        if self.equipment_operator(lot)? != org { return None; }
        lot.equipment_offer(&e.organization)
    }

    pub(in crate::formal_bootstrap) fn equipment_request_exists(&self,org:&str,key:&str)->bool {
        key.strip_prefix("reship:").and_then(|s|s.split_once(':'))
            .and_then(|(n,_)|n.parse::<u64>().ok()).and_then(|n|self.freight.lots.get(&n))
            .and_then(|lot|self.operated_offer(lot,org)).is_some_and(|(name,_,_,_)|name==key)
    }

    pub(in crate::formal_bootstrap) fn fresh_equipment_request(&self,org:&str,key:&str)->bool {
        key.strip_prefix("reship:").and_then(|s|s.split_once(':'))
            .and_then(|(n,_)|n.parse::<u64>().ok()).and_then(|n|self.freight.lots.get(&n))
            .and_then(|lot|self.operated_offer(lot,org)).is_some_and(|(name,cap,n,day)|
                name==key && n>0 && n<=cap && day+1>=self.clock.current_day())
    }

    pub(in crate::formal_bootstrap) fn validate_equipment_supplements(&self)->io::Result<()> {
        let bad=||invalid("设备续运授权与货批运费不符");
        for lot in self.freight.lots.values() {
            let Some(e)=&lot.equipment else {continue;};
            if e.supplement.is_some_and(|(cap,extra,day)| !(1..=MAX_AMOUNT).contains(&cap)
                || !(0..=MAX_AMOUNT).contains(&extra) || !(0..=self.clock.current_day()).contains(&day)
                || lot.equipment_offer(&e.organization).is_none()) {return Err(bad());}
            for (&reservation,&(serial,cap,_)) in &e.added_fares {
                let previous=lot.dispatches.windows(2).find(|w|w[1].reservation_id==reservation)
                    .map(|w|w[0].reservation_id).ok_or_else(bad)?;
                let key=format!("reship:{}:{previous}:{cap}",lot.id);
                // Later changes of operator cannot rewrite completed authority.
                let buyer = self.funded_site_base(&lot.owner).ok_or_else(bad)?.organization();
                if self.allocation_phase(&buyer,&key,serial)!=
                    Some(crate::formal_bootstrap::allocation::AllocationPhase::Completed) {return Err(bad());}
            }
        }
        Ok(())
    }

    pub(super) fn quote_remaining_freight(&mut self, id: u64, place: &str, to: &str,
        policy: &TradePolicy, units: u32) -> io::Result<Plan> {
        let mut fuel = (self.economic_opening.industry_kit_coal()
            && self.freight.lots[&id].pending_equipment_site().is_some()).then(|| KitFuel::active(self));
        self.remaining_freight_route(id, place, to, policy, units, fuel.as_mut()).map(|(plan, _)| plan)
    }

    fn detour_coal_available(&self, plan: &Plan) -> bool {
        let aden = crate::formal_macro::aden::SHORE;
        let mut required = BTreeMap::new();
        for (port, call) in plan.bunker_stops() {
            let Some(shore) = self.transport.bunker_shore(port) else { return false };
            let entry = required.entry((call.center.as_str(), shore == aden)).or_insert((shore, 0_i64));
            entry.1 = entry.1.saturating_add(call.kg);
        }
        if required.is_empty() { return true; }
        for (ticket, _, _) in self.transport.active_bunker_tickets() {
            for (_, leg, call, _, boarded) in self.transport.booked_bunker_calls(ticket) {
                if boarded || call.good != "coal" { continue; }
                let key = (call.center.as_str(), self.transport.bunker_shore(&leg.from) == Some(aden));
                if let Some((_, kg)) = required.get_mut(&key) { *kg = kg.saturating_add(call.kg); }
            }
        }
        required.values().all(|&(shore, kg)|
            self.macro_economy.quote_pooled_call(&self.transport, shore, kg).is_ok())
    }

    fn remaining_freight_route(&mut self, id: u64, place: &str, to: &str,
        policy: &TradePolicy, units: u32, mut fuel: Option<&mut KitFuel>) -> io::Result<(Plan, bool)> {
        let lot = &self.freight.lots[&id];
        let modes = self.freight_trade_modes(lot, place, to, policy)
            .ok_or_else(|| invalid(self.equipment_stop_reason(lot,place,to,policy)))?;
        let plan = self.transport.quote_service_from_origin(place, to, &lot.origin, modes, units,
            self.clock.snapshot().total_minutes, Traffic::PlayerFreight)?;
        if self.marine_manifest(&plan, &lot.good, lot.quantity_milli)?.is_some() {
            return Ok((plan, false));
        }
        let interrupted = self.economic_opening.industry_kit_route() && lot.quantity_milli > 0
            && matches!(&lot.state, FreightState::Interrupted { place: stop } if stop == place)
            && lot.dispatches.first().is_some_and(|d| d.to == to)
            && lot.pending_equipment_site().is_some()
            && !lot.pending_equipment_order().is_some_and(|h| self.org_registry.allocation.kit_terminated(h));
        if !interrupted {
            return self.macro_economy.quote_pooled_sea(&self.transport, plan, Traffic::PlayerFreight, i64::MAX)
                .map(|plan| (plan, false));
        }
        let mut blocked = None;
        let failure = match self.macro_economy.quote_pooled_sea(&self.transport, plan.clone(),
            Traffic::PlayerFreight, i64::MAX) {
            Ok(primary) => {
                let Some(port) = fuel.as_deref_mut().and_then(|f| f.check(self, &primary, false).err())
                    else { return Ok((primary, false)) };
                blocked = Some(port.to_owned());
                io::Error::from(io::ErrorKind::WouldBlock)
            }
            Err(err) => err,
        };
        let Some(org) = self.equipment_operator(lot) else { return Err(failure) };
        let Some(alternate) = self.transport.equipment_bunker_detour(&plan, modes,
            |port, kg| fuel.as_deref().map_or_else(|| self.can_supply_bulk_quay(port, kg),
                |f| f.supplies(self, port, kg, blocked.as_deref()))) else { return Err(failure) };
        let alternate = self.macro_economy.quote_pooled_sea(&self.transport, alternate,
            Traffic::PlayerFreight, i64::MAX)?;
        let fare = alternate.fare_centimes();
        if !alternate.canal_dues_allowed(&self.ledger, true) || !fuel.map_or_else(
            || self.detour_coal_available(&alternate), |f| f.check(self, &alternate, false).is_ok())
            || self.ledger.default_account(&lot.owner).is_none_or(|a| a.available < fare) {
            return Err(failure);
        }
        // A detour is not a new request for money. Only an existing,
        // unexpired authorization for this exact interruption can add room.
        let extra = fare.saturating_sub(lot.freight_room());
        if extra > 0 {
            let Some((key, cap, _, _)) = self.operated_offer(lot, org) else { return Err(failure) };
            if extra > cap || !self.org_registry.allocation.pending(org, &key) { return Err(failure); }
            let Some(serial) = self.allocation_serial(org, &key) else { return Err(failure) };
            if self.equipment_fare_authority(&OrgId::new(org)?, &key, serial)
                .is_none_or(|(_, day)| day < self.clock.current_day()) { return Err(failure); }
        }
        Ok((alternate, true))
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn equipment_wait_quotes(&mut self) -> BTreeMap<u64, String> {
        let mut details = BTreeMap::new();
        let policy = self.trade_policy();
        let ids: Vec<_> = self.freight.lots.iter().filter_map(|(&id, lot)|
            (lot.pending_equipment_site().is_some() && matches!(lot.state,
                FreightState::InTransit { .. } | FreightState::Interrupted { .. })).then_some(id)).collect();
        for id in ids {
            let lot = &self.freight.lots[&id];
            let tickets = lot.dispatches.iter().map(|leg| (leg.reservation_id, leg.refund_centimes)).collect::<Vec<_>>();
            let mut status = format!(" ticket/refund {tickets:?} paid {}", lot.freight_centimes);
            if let FreightState::InTransit { reservation_id, .. } = lot.state {
                let eta = self.transport.plan(reservation_id).map(|p| p.arrival_minute());
                status.push_str(&format!(" ETA minute {eta:?}"));
            } else if let FreightState::Interrupted { place } = &lot.state {
                let cash = self.ledger.default_account(&lot.owner).map(|a| a.available);
                let room = lot.freight_room();
                let authority = self.equipment_operator(lot).and_then(|org| {
                    let (key, cap, extra, day) = self.operated_offer(lot, org)?;
                    let book = &self.org_registry.allocation;
                    let serial = self.allocation_serial(org, &key).filter(|_| book.pending(org, &key));
                    let expiry = serial.and_then(|s| self.equipment_fare_authority(&OrgId::new(org).ok()?, &key, s));
                    Some((cap, extra, day, book.stopped(org, &key), serial, expiry))
                });
                let place = place.clone();
                let to = lot.dispatches[0].to.clone();
                status.push_str(&format!(" owner {} operator {:?} origin {} stop {} destination {}",
                    lot.owner,self.equipment_operator(lot),lot.origin,place,to));
                let network=self.transport.network();
                let owners=|key:&str| network.routing_node(key).and_then(|node|policy.owners.get(node));
                status.push_str(&format!(" controllers origin/stop/destination {:?}/{:?}/{:?}",
                    owners(&lot.origin),owners(&place),owners(&to)));
                let slots = self.macro_economy.freight_mass(&lot.good).and_then(|m| m.slots_milli(lot.quantity_milli));
                let quote = slots.and_then(|n| self.quote_remaining_freight(id, &place, &to, &policy, n))
                    .map(|p| (p.fare_centimes(), p.arrival_minute(), p.canal_dues_allowed(&self.ledger, true)));
                status.push_str(&format!(" room {room} cash {cash:?} cap/extra/day/stopped/serial/expiry {authority:?} fare/ETA/dues {quote:?}"));
            }
            details.insert(id, status);
        }
        details
    }

    /// Resume the same paid lot from its real stop to its original terminal.
    /// Additional freight needs a separate authorization for this interruption.
    /// No material purchase, import duty, loan or execution slot is repeated.
    pub(in crate::formal_bootstrap) fn resume_equipment_shipments(&mut self)->io::Result<()> {
        let stuck=self.freight.lots.iter().filter_map(|(&id,lot)|{
            let FreightState::Interrupted{place}=&lot.state else {return None;};
            if lot.pending_equipment_order().is_some_and(|h|self.org_registry.allocation.kit_terminated(h)) {return None;}
            let operator=self.equipment_operator(lot)?;
            let first=lot.dispatches.first()?;
            Some((id,place.clone(),first.to.clone(),operator.to_owned()))
        }).collect::<Vec<_>>();
        if stuck.is_empty() {return Ok(());}
        let mut fuel = self.economic_opening.industry_kit_coal().then(|| KitFuel::active(self));
        let policy=self.trade_policy();
        let day=self.clock.current_day();
        let mut bids=Vec::new();
        for (id,place,to,org) in stuck {
            let lot=&self.freight.lots[&id];
            let units=self.macro_economy.freight_mass(&lot.good)?.slots_milli(lot.quantity_milli)?;
            let Ok((plan,detour))=self.remaining_freight_route(id,&place,&to,&policy,units,fuel.as_mut()) else {continue;};
            let lot=&self.freight.lots[&id];
            let room=lot.freight_room();
            let extra=(plan.fare_centimes()-room).max(0);
            let previous=lot.dispatches.last().unwrap().reservation_id;
            let old=self.operated_offer(lot,&org);
            let book=&self.org_registry.allocation;
            let pending=old.as_ref().is_some_and(|(key,_,_,_)|book.pending(&org,key));
            let mut cap=old.as_ref().map_or(extra,|(_,n,_,_)|*n);
            if !pending && extra>0 {cap=extra;}
            let key=format!("reship:{id}:{previous}:{cap}");
            if extra>0 && !pending {
                self.org_registry.allocation.fare_quote(&org,&key,old.as_ref().map(|o|o.0.as_str()));
            }
            self.freight.lots.get_mut(&id).unwrap().equipment.as_mut().unwrap().supplement=
                (extra>0 || old.is_some()).then_some((cap,extra,day));
            if extra>0 && (!pending || extra>cap) {continue;}
            let serial=self.allocation_serial(&org,&key).filter(|_|pending);
            if let Some(serial) = serial {
                // Older saves can resume with an already overdue authority.
                // Leave it for closeout below the dispatch pass. Never charge
                // an expired supplement, even if the fare falls back in range.
                let (_, deadline) = self.equipment_fare_authority(&OrgId::new(&org)?, &key, serial)
                    .ok_or_else(|| invalid("设备续运缺少有效的追加款流水"))?;
                if day > deadline { continue; }
            }
            let priority=self.org_registry.allocation.priority(&org,&key);
            bids.push((priority,id,org,key,serial,cap,room,plan,place,units,detour));
        }
        // A carrier takes a complete fare. Recheck the unreserved balance
        // after each signed departure, including earlier lots of this kit.
        bids.sort_by_key(|(priority,id,..)|(*priority,*id));
        for (_,id,org,key,serial,cap,room,plan,place,units,detour) in bids {
            if fuel.as_mut().map_or_else(|| detour && !self.detour_coal_available(&plan),
                |f| f.check(self, &plan, false).is_err()) { continue; }
            let lot=&self.freight.lots[&id];
            if self.ledger.default_account(&lot.owner).is_none_or(|a|a.available<plan.fare_centimes()) {continue;}
            let reservation=match self.dispatch_authorized_lot(id,plan,&place,units) {
                Ok(id)=>id,
                Err(e) if matches!(e.kind(),io::ErrorKind::InvalidInput|io::ErrorKind::InvalidData)=>continue,
                Err(e)=>return Err(e),
            };
            if let Some(f) = fuel.as_mut() {
                if self.transport.plan(reservation).is_none_or(|p| f.check(self, p, true).is_err()) {
                    *f = KitFuel::active(self);
                }
            }
            let lot=self.freight.lots.get_mut(&id).unwrap();
            let actual=(lot.dispatches.last().unwrap().fare_centimes-room).max(0);
            let equipment=lot.equipment.as_mut().unwrap();
            equipment.supplement=None;
            if let Some(serial)=serial {
                equipment.added_fares.insert(reservation,(serial,cap,actual));
                self.org_registry.allocation.finish_fare(&org,&key,day,actual);
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn dispatch_owned_equipment(
        &mut self, organization: &str, hold: &str, quote: EquipmentFreightQuote,
    ) -> io::Result<u64> {
        let invalid_invoice = || invalid("invalid own-account machine consignment");
        let firm = self.organization(organization).and_then(|org| org.firm.as_deref())
            .ok_or_else(invalid_invoice)?.to_owned();
        let plant = self.funded_site_base(&firm).ok_or_else(invalid_invoice)?;
        if plant.organization() != organization || self.credit_center(plant)? != quote.destination
            || self.industrial_principal(plant).is_none_or(|(operator, owner, account)|
                operator != organization || owner != firm || account != plant.account())
            || !self.machine_order_matches(organization,&quote.destination,hold,
                &format!("machine:ai_{}_{}",organization.trim_start_matches("organization:"),
                    hold.strip_prefix("machine-order:").and_then(|s| s.split('|').next())
                    .and_then(|s| s.parse::<i64>().ok()).ok_or_else(invalid_invoice)?))?
            || self.has_owned_equipment(organization)
        { return Err(invalid(format!("invalid own-account machine consignment: order {hold}, organization {organization}, destination {}", quote.destination))); }
        let buyer = plant.account();
        let source_unit = self.macro_economy.local.get(&quote.source).ok_or_else(invalid_invoice)?.unit.clone();
        let destination_unit = plant.polity.clone();
        let source_place = quote.source.strip_prefix("market:center:")
            .or_else(|| self.transport.network().area_node(&source_unit)).ok_or_else(invalid_invoice)?.to_owned();
        let destination_place = quote.destination.strip_prefix("market:center:")
            .or_else(|| self.transport.network().area_node(&destination_unit)).ok_or_else(invalid_invoice)?;
        if !self.equipment_route_matches(&source_unit, &source_place, destination_place, &quote.plan)? {
            return Err(invalid_invoice());
        }
        if self.equipment_trade_modes(&source_place,destination_place,"machinery",&self.trade_policy()).is_none() {
            return Err(invalid("设备签约前贸易限制已变更"));
        }
        let (price, invoice) = self.macro_economy.credit_spot_quote(&source_unit,&quote.source,"machinery",1000)?;
        if invoice != quote.value || self.macro_economy.construction_input_quote(&source_unit,&quote.source,"machinery",1000)? != invoice {
            return Err(invalid_invoice());
        }
        let dues = self.equipment_duties(&source_unit, &destination_unit, &quote.source, &quote.destination, invoice);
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
            origin: quote.plan.route().from.clone(), owner: firm, purchase_unit_price: price, retail_ticks: None, purchase_centimes: invoice,
            freight_centimes: 0, carrier_account_id: None, consignee_army: None, state: FreightState::Purchased, dispatches: Vec::new(),
            arbitrage: None, equipment: Some(OwnedEquipment { organization: organization.into(),
                source_stock: quote.source.clone(), destination_stock: quote.destination.clone(), hold: hold.into(), duties,
                machine_sources: BTreeMap::new(),
                machine_sales: None,
                supplement:None,added_fares:BTreeMap::new(),installed_minute: None }),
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
        let plant = self.funded_site_base(&lot.owner).ok_or_else(|| invalid("unknown equipment buyer"))?;
        let dispatch = lot.dispatches.first().ok_or_else(|| invalid("equipment never dispatched"))?;
        if plant.organization() != e.organization || plant.account() != payer
            || lot.good != "machinery" || lot.quantity_milli != 1000 || lot.arbitrage.is_some()
            || !e.hold.starts_with("machine-order:") || !self.ledger.has_payment_batch(&e.hold)
            || !lot.valid_equipment_route()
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
            let plant = self.funded_site_base(&lot.owner).ok_or_else(|| invalid("unknown equipment buyer"))?;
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

impl FreightLot {
    pub(in crate::formal_bootstrap) fn kit_stop_ticket(&self) -> Option<u64> {
        matches!(self.state, FreightState::Interrupted { .. }).then_some(self.dispatches.last()?.reservation_id)
    }

    pub(in crate::formal_bootstrap) fn kit_had_ticket(&self, ticket: u64) -> bool {
        self.dispatches.iter().any(|leg| leg.reservation_id == ticket)
    }

    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn kit_forwarded_from_stop(&self,ticket:u64) -> bool {
        self.dispatches.windows(2).any(|pair| pair[0].reservation_id==ticket
            && pair[1].reservation_id!=ticket && pair[0].landed.as_ref()==Some(&pair[1].from)
            && pair[0].to==pair[1].to)
    }

    pub(in crate::formal_bootstrap) fn kit_has_supplement(&self) -> bool {
        self.equipment.as_ref().is_some_and(|e|e.supplement.is_some())
    }
    pub(in crate::formal_bootstrap) fn expansion_destination(&self) -> Option<&str> {
        let e = self.equipment.as_ref()?;
        (!e.is_conversion() && e.installed_minute.is_none()).then_some(e.destination_stock.as_str())
    }

    pub(in crate::formal_bootstrap) fn machine_minima(&self) -> impl Iterator<Item = (&str, i64)> {
        let lost = self.purchase_quantity().saturating_sub(self.quantity_milli).max(0);
        self.equipment.iter().flat_map(|e| e.machine_sources.iter())
            .filter_map(move |(firm, &n)| (n > lost).then(|| (firm.as_str(), n - lost)))
    }

    pub(in crate::formal_bootstrap) fn equipment_order(&self) -> Option<&str> {
        Some(self.equipment.as_ref()?.hold.as_str())
    }

    pub(in crate::formal_bootstrap) fn pending_equipment_order(&self) -> Option<&str> {
        self.pending_equipment_site()?;
        self.equipment_order()
    }

    pub(in crate::formal_bootstrap) fn pending_equipment_site(&self) -> Option<&str> {
        let e = self.equipment.as_ref()?;
        e.installed_minute.is_none().then_some(&e.organization)
    }

    pub(in crate::formal_bootstrap) fn equipment_offer(&self,org:&str)->Option<(String,i64,i64,i64)> {
        let e=self.equipment.as_ref()?;
        if e.organization!=org || e.installed_minute.is_some() || !matches!(self.state,FreightState::Interrupted{..}) {
            return None;
        }
        let (cap,extra,day)=e.supplement?;
        let previous=self.dispatches.last()?.reservation_id;
        Some((format!("reship:{}:{previous}:{cap}",self.id),cap,extra,day))
    }

    pub(super) fn freight_room(&self)->i64 {
        let original=self.dispatches.first().map_or(0,|d|d.fare_centimes);
        let added=self.equipment.iter().flat_map(|e|e.added_fares.values())
            .fold(0i64,|n,(_,_,paid)|n.saturating_add(*paid));
        original.saturating_add(added).saturating_sub(self.freight_centimes).max(0)
    }

    pub(super) fn valid_equipment_route(&self)->bool {
        let Some(first)=self.dispatches.first() else {return false;};
        let Some(e)=&self.equipment else {return false;};
        let mut left=first.fare_centimes;
        for (i,leg) in self.dispatches.iter().enumerate() {
            if let Some(&(_,cap,paid))=e.added_fares.get(&leg.reservation_id) {
                if i==0 || !(1..=MAX_AMOUNT).contains(&cap) || paid>cap || paid!=leg.fare_centimes.saturating_sub(left).max(0) {
                    return false;
                }
                let Some(n)=left.checked_add(paid) else {return false;};
                left=n;
            }
            if leg.to!=first.to || leg.fare_centimes>left
                || i+1<self.dispatches.len() && leg.landed.as_ref().is_none_or(|stop|stop==&first.to) {return false;}
            let Some(free)=left.checked_sub(leg.fare_centimes).and_then(|n|n.checked_add(leg.refund_centimes))
                else {return false;};
            left=free;
        }
        true
    }
}

#[cfg(test)]
#[test]
fn allocation_equipment_reuses_only_refunds_and_voted_fare() {
    let leg=|reservation_id,from:&str,fare_centimes,refund_centimes,landed:Option<&str>|Dispatch{
        reservation_id,from:from.into(),to:"mill".into(),fare_centimes,refund_centimes,
        landed:landed.map(str::to_owned),mass_slots:Some(1),carrier_account_id:None,
        lost_milli:0,ordinary_marine_loss:None,
    };
    let mut lot=FreightLot{
        id:3,good:"machinery".into(),quantity_milli:1000,origin:"factory".into(),
        owner:"firm".into(),purchase_unit_price:50,retail_ticks:None,purchase_centimes:50,freight_centimes:7,
        carrier_account_id:None,consignee_army:None,state:FreightState::Interrupted{place:"station".into()},
        dispatches:vec![leg(1,"factory",10,3,Some("station"))],arbitrage:None,
        equipment:Some(OwnedEquipment{organization:"org".into(),source_stock:"factory".into(),
            machine_sources:BTreeMap::new(),
            machine_sales:None,
            destination_stock:"mill".into(),hold:"machine-order:1".into(),duties:vec![],
            installed_minute:None,supplement:Some((4,4,1)),added_fares:BTreeMap::new()}),
    };
    assert_eq!(lot.freight_room(),3);
    assert_eq!(lot.equipment_offer("org").unwrap().0,"reship:3:1:4");
    assert!(lot.equipment_offer("other").is_none());
    lot.dispatches.push(leg(2,"station",7,2,Some("junction")));
    lot.freight_centimes+=5;
    assert!(!lot.valid_equipment_route());
    lot.equipment.as_mut().unwrap().added_fares.insert(2,(8,4,4));
    assert!(lot.valid_equipment_route());
    assert_eq!(lot.freight_room(),2);
    let mut restored:FreightLot=serde_json::from_value(serde_json::to_value(lot).unwrap()).unwrap();
    assert!(restored.valid_equipment_route());
    restored.dispatches.push(leg(3,"junction",3,0,None));
    assert!(!restored.valid_equipment_route());
    restored.dispatches[2].fare_centimes=2;
    assert!(restored.valid_equipment_route());
    restored.dispatches[2].to="other".into();
    assert!(!restored.valid_equipment_route());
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
