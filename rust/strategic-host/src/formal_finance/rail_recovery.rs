//! A section loses usable slots, not its installed profile or the cargo already
//! carried on it. Only a district entering actual hostilities (or changing hands
//! in that engagement) posts new damage. Orders closed for other reasons survive.
use super::{AdminId, BTreeMap, InitialWorld, Ledger, LocalInputs, MAX_AMOUNT, PaymentLeg, TransportMode, io};

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn record_rail_disruption(&mut self, districts: &BTreeMap<AdminId, u8>) {
        let net = self.transport.network();
        let mut endpoints = BTreeMap::new();
        let mut damaged = Vec::new();
        for edge in net.segments().filter(|e| e.mode == TransportMode::Rail && !e.prototype_only) {
            let exposure = [&edge.from, &edge.to].into_iter().map(|node| {
                *endpoints.entry(node.as_str()).or_insert_with(|| {
                    self.administrative_opening.station_district(net, node)
                        .and_then(|d| districts.get(&d).copied()).unwrap_or(0)
                })
            }).max().unwrap_or(0);
            if exposure == 0 { continue; }
            let prior = self.transport.rail_repair_queue().get(&edge.id).copied().unwrap_or(0);
            let installed = edge.profile.capacity_units;
            let remaining = installed.saturating_sub(prior);
            // Ordinary disruption removes a portion of *remaining slots*;
            // loss of local control interrupts service entirely until repaired.
            let loss = if exposure >= 2 { remaining } else { remaining.div_ceil(2) };
            if loss != 0 {
                let site=[&edge.from,&edge.to].into_iter().filter_map(|s|self.administrative_opening.station_district(net,s))
                    .find(|d|districts.get(d)==Some(&exposure));
                damaged.push((edge.id.clone(), prior + loss,site));
            }
        }
        if !damaged.is_empty() {
            for (edge, missing,site) in damaged {
                self.transport.set_rail_out_of_service(&edge, missing);
                if let Some(d)=site{self.note_war_track(d,&edge,missing);}
            }
            self.refresh_administrative_markets();
        }
    }

    pub(super) fn settle_rail_recovery(&mut self, day: i64, minute: i64, local: &mut BTreeMap<String,LocalInputs>)
        -> io::Result<()> {
        let mut changed = self.take_reopened_tracks();
        let mut rates = BTreeMap::new();
        for (edge_id, missing) in self.transport.outstanding_land_repairs() {
            // Accepted roads have their own full-alignment authority and
            // maintenance approval. Never debit a single endpoint here.
            if edge_id.starts_with("paid-road:"){continue;}
            let id = format!("rail-repair:{day}:{edge_id}");
            if self.ledger.has_payment_batch(&id) { continue; }
            let edge = self.transport.network().segment(&edge_id).expect("known damaged section");
            let ends = [&edge.from, &edge.to].map(|n| self.administrative_opening.station_district(self.transport.network(), n));
            // Do not send local crews across an active battlefield or draw on
            // a foreign treasury for works on its neighbour's end.
            if ends.into_iter().flatten().any(|d| self.administration().get(d).is_some_and(|s| s.contested)) { continue; }
            for district in ends.into_iter().flatten() {
                let Some(owner) = self.fiscal_district_owner(district).map(str::to_owned) else { continue };
                let Some((center, _)) = self.administrative_market_book().and_then(|b| b.districts.get(&district)) else { continue };
                let center = center.to_owned();
                let Some(market) = self.macro_economy.local.get(&center) else { continue };
                let unit = market.unit.clone();
                let hourly = *rates.entry(center.clone()).or_insert_with(|| market.paid_sector_work(minute)[1].0);
                let Some(hourly) = hourly.filter(|v| (1..=MAX_AMOUNT / 8).contains(v)) else { continue };
                let Some(input) = local.get_mut(&center) else { continue };
                let Some(budget) = input.resources.district_budget(district) else { continue };
                let workers = (input.classes[0] * input.people).floor();
                if !workers.is_finite() || workers < 1. || !budget.is_finite() || !input.hours.is_finite() { continue; }
                // A repair shift uses one eight-hour crew block per reinstated
                // slot and the steel/timber quantities from the rail works kit.
                let shifts = missing.min(8).min(workers as u32).min((*budget).min(input.hours).max(0.) as u32 / 8);
                if shifts == 0 { continue; }
                let cash = self.discretionary_cash(&owner);
                if cash <= 0 { continue; }
                let worker_owner = format!("cohort:producers:{center}:0");
                let Some(worker) = self.ledger.default_account(&worker_owner) else { continue; };
                if worker.denomination != crate::formal_ledger::CURRENCY { continue; }
                let worker_id = worker.account_id.to_owned();
                let wage_room = MAX_AMOUNT - worker.cash;
                let market_id = self.macro_economy.markets()[&unit].id.clone();
                let seller = Ledger::market_account_id(&market_id);
                let seller_room = self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)
                    .min(MAX_AMOUNT - market.receipts_due);
                let quote = |n: u32| -> Option<()> {
                    let n = i64::from(n);
                    let wages = hourly.checked_mul(8)?.checked_mul(n)?;
                    let steel = self.macro_economy.construction_input_quote(&unit,&center,"steel",500*n).ok()?;
                    let timber = self.macro_economy.construction_input_quote(&unit,&center,"lumber",650*n).ok()?;
                    let materials = steel.checked_add(timber)?;
                    (steel > 0 && timber > 0 && materials <= seller_room && wages <= wage_room
                        && wages.checked_add(materials)? <= cash).then_some(())
                };
                let (mut low,mut high) = (0,shifts);
                while low < high {
                    let mid = low + (high-low).div_ceil(2);
                    if quote(mid).is_some() { low=mid; } else { high=mid-1; }
                }
                if low == 0 { continue; }
                let slots=i64::from(low);
                let lots = [("steel",500*slots),("lumber",650*slots)];
                let pay = 8*slots*hourly;
                let payer = self.ledger.treasury_account(&owner)?;
                let ledger = &mut self.ledger;
                self.macro_economy.purchase_construction_inputs(&unit,&center,&lots,|costs| {
                    ledger.with_market_seller(&market_id, |l| l.batch_payment(&id,&[
                        PaymentLeg{id:&format!("{id}:steel"),from:&payer,to:&seller,amount:costs[0],kind:"goods",reference:"steel"},
                        PaymentLeg{id:&format!("{id}:lumber"),from:&payer,to:&seller,amount:costs[1],kind:"goods",reference:"lumber"},
                        PaymentLeg{id:&format!("{id}:wage"),from:&payer,to:&worker_id,amount:pay,kind:"wage",reference:&edge_id},
                    ],minute,&BTreeMap::new()))
                })?;
                // No fallible operation between withdrawal and restored service.
                *budget -= f64::from(low)*8.;
                input.hours -= f64::from(low)*8.;
                self.transport.complete_land_repair(&edge_id,low);
                self.observe_track_repair(&edge_id,&center,&owner,district,day,low,hourly);
                changed=true;
                break;
            }
        }
        self.dispatch_recovery(day,minute,local)?;
        changed |= self.settle_motor_engineers(day,minute,local)?;
        self.dispatch_scouts(day,minute,local)?;
        self.dispatch_medium(day,minute,local)?;
        if changed { self.refresh_administrative_markets(); }
        Ok(())
    }
}
