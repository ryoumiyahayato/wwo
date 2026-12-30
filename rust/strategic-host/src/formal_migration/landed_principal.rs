//! A landed transfer is authorized by the frozen household principal, never
//! by a bought seat. The live queue is an index, not a source of entitlements.
use super::*;
use crate::formal_ledger::MAX_AMOUNT;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields, rename_all="snake_case")]
pub(super) enum TerminalSavings {
    MirrorOnly,
    Ledger { source:String, destination:String, principal:[i64;5] },
}

impl TerminalSavings {
    pub(super) fn from_manifest(row:&Migration)->io::Result<Self> {
        // The pending validator checks the independently sealed funding mode,
        // markets and live-vs-original cash. Do not infer mode from fare presence.
        let (posted,source,destination,p)=row.verified_savings_basis().map_err(invalid)?;
        if !posted {return Ok(Self::MirrorOnly);}
        if p.iter().any(|v|!v.is_finite() || *v<0. || v.fract()!=0. || *v>MAX_AMOUNT as f64) {
            return Err(invalid("到站账本储蓄缺少有效的原始分阶层生丁本金。"));
        }
        Ok(Self::Ledger {source:source.into(),destination:destination.into(),principal:p.map(|v|v as i64)})
    }

    pub(super) fn markets(&self)->Option<(&str,&str)> {
        match self { Self::MirrorOnly=>None,Self::Ledger{source,destination,..}=>Some((source,destination)) }
    }

    pub(super) fn payable(&self,source_market:&str,booked:[u64;5],live:[u64;5])->io::Result<Option<[i64;5]>> {
        let Self::Ledger{source,destination,principal}=self else {return Ok(None);};
        if source!=source_market || source.is_empty() || destination.is_empty() {return Err(invalid("终局储蓄市场无效。"));}
        let mut due=[0;5];
        for i in 0..5 {
            let (p,o,l)=(principal[i],booked[i],live[i]);
            if !(0..=MAX_AMOUNT).contains(&p) || l>o || (o==0 || source==destination) && p!=0 {
                return Err(invalid("终局储蓄原始本金或幸存阶类无效。"));
            }
            if o!=0 {due[i]=(i128::from(p)*i128::from(l)/i128::from(o)) as i64;}
        }
        Ok((due!=[0;5]).then_some(due))
    }
}

impl InitialWorld {
    // A legacy savings batch and a v3 one deliberately have different wire
    // identities. Do not use this distinction to pay a still-visible old
    // posting again. Never make a negative finding from compacted old rows.
    pub(in crate::formal_bootstrap) fn check_pre_v3_savings_receipts(&self)->io::Result<()> {
        use crate::transport::operations::FirstBoard;
        for row in self.migration.pending.values() {
            let trace=self.transport.migration_journey(row.reservation)
                .ok_or_else(||invalid("旧储蓄缺少原运输预约。"))?;
            if self.ledger.retained_legacy_savings(trace.anchor) || self.ledger.retained_legacy_savings(row.reservation) {
                return Err(invalid("旧迁移仍列在途，但原号或当约号已有储蓄实付凭据。"));
            }
            let (posted,source,dest,_)=row.verified_savings_basis().map_err(invalid)?;
            if !posted || source==dest || row.funds.as_ref().is_some_and(|f|f.cash==[0.;5])
                || !self.ledger.before_window(0) {continue;}
            // Find a genuine lower bound on the first possible settlement. A
            // fare, if present, bounds time only; it does not determine any principal.
            let fare_at=row.ticket.as_ref().and_then(|t|self.ledger.original_population_fare(t.booking).map(|(_,t,_)|t));
            // A pre-feature, unticketed, old trace names the first observed
            // reservation only. Even when that id is current it cannot certify
            // that a previous booking never existed.
            let identified_first=!trace.legacy || row.ticket.as_ref().is_some_and(|t|t.booking==trace.anchor);
            let known_initial_window=(identified_first && trace.anchor==row.reservation && row.traversed.is_empty())
                .then(||self.transport.plan(row.reservation).map(|p|p.first_departure_minute())).flatten();
            if trace.first==FirstBoard::Awaiting || [fare_at,known_initial_window,
                match trace.first {FirstBoard::At(t)=>Some(t),_=>None}].into_iter().flatten()
                .any(|at|!self.ledger.before_window(at)) {continue;}
            return Err(invalid("旧账本储蓄可能在七日窗前已划付，缺少可核验下界，拒绝再次付款。"));
        }
        Ok(())
    }

    // Restore/save only. Check both directions: dropping an entire debt row
    // does not make an unpaid manifest paid; appending a genuine fare or an
    // already settled obligation cannot make another savings payment legal.
    pub(super) fn validate_landed_principal(&self)->io::Result<()> {
        let bad=||invalid("到站储蓄清单、逐票本金、终局或实际划款记录不一致。");
        let mut queued=BTreeSet::new();
        for (source,rows) in &self.migration.landed_savings {
            if rows.is_empty() {return Err(bad());}
            for (dest,group) in rows {
                if source==dest || group.bookings.is_empty()
                    || !(0..=self.clock.current_day()).contains(&group.last_attempt_day)
                    || [source,dest].iter().any(|k| self.macro_economy.local.get(*k)
                        .is_none_or(|m|m.class_accounts.is_none())) {return Err(bad());}
                let mut sum=[0_i64;5];
                for (&id,&amounts) in &group.bookings {
                    let t=self.migration.terminals.get(&id).ok_or_else(bad)?;
                    if !queued.insert(id) || t.savings_booking()!=id
                        || t.savings_market_pair()!=Some((source.as_str(),dest.as_str()))
                        || t.savings_census_minute()/MINUTES_PER_DAY>group.last_attempt_day
                        || t.postable_principal()?!=Some(amounts) {return Err(bad());}
                    for (n,v) in sum.iter_mut().zip(amounts) {
                        *n=n.checked_add(v).filter(|&s|s<=MAX_AMOUNT).ok_or_else(bad)?;
                    }
                }
                if sum!=group.amounts {return Err(bad());}
            }
        }
        let mut receipts=self.ledger.witnessed_savings_bookings()?;
        let now=self.clock.snapshot().total_minutes;
        for (&id,t) in &self.migration.terminals {
            if t.savings_booking()!=id {return Err(bad());}
            let is_due=queued.remove(&id);
            let posted=receipts.remove(&id);
            match t.postable_principal()? {
                None if !posted && !is_due=>{},
                Some(_) if !posted && is_due=>{},
                Some(expected) if posted && !is_due=>{
                    let (from,to,amounts,minute)=self.ledger.witnessed_savings(id)?.ok_or_else(bad)?;
                    if t.savings_market_pair()!=Some((from.as_str(),to.as_str())) || amounts!=expected
                        || !(t.savings_census_minute()..=now).contains(&minute)
                        || minute>t.savings_census_minute() && minute%MINUTES_PER_DAY!=0 {return Err(bad());}
                }
                _=>return Err(bad()),
            }
        }
        if !queued.is_empty() || !receipts.is_empty() {return Err(bad());}
        Ok(())
    }

    pub(super) fn retry_landed_savings(&mut self,minute:i64,inflight:&BTreeMap<String,[f64;5]>)->io::Result<()> {
        if self.migration.landed_savings.is_empty() || minute%MINUTES_PER_DAY!=0 {return Ok(());}
        let day=minute/MINUTES_PER_DAY;
        // Only outstanding (pair,original booking) entries. Do not scan closed history.
        let due:Vec<_>=self.migration.landed_savings.iter().flat_map(|(src,rows)|rows.iter()
            .filter(move |(_,g)|g.last_attempt_day<day)
            .map(move |(dst,g)|(src.clone(),dst.clone(),g.bookings.clone()))).collect();
        for (source,dest,bookings) in due {
            let protect=inflight.get(&source).copied().unwrap_or_default();
            for (id,amounts) in bookings {
                let t=self.migration.terminals.get(&id).ok_or_else(||invalid("未找到真实到站储蓄终局。"))?;
                if t.savings_booking()!=id || t.savings_census_minute()>minute
                    || t.savings_market_pair()!=Some((source.as_str(),dest.as_str()))
                    || t.postable_principal()?!=Some(amounts) || self.ledger.witnessed_savings(id)?.is_some() {
                    return Err(invalid("拒绝错配、虚增或重复划付到站储蓄。"));
                }
                let Some((after,totals))=self.arrival_cash_mirrors(&source,&dest,amounts.map(|n|n as f64),true,protect,minute)?
                    else {continue;};
                self.ledger.move_household_savings(&source,&dest,id,minute,amounts)?;
                // The class batch is atomic. No fallible step between posting,
                // mirroring and removing this one obligation from the queue.
                for ((market,classes),total) in [&source,&dest].into_iter().zip(after).zip(totals) {
                    let node=self.macro_economy.local.get_mut(market).expect("checked market");
                    for (a,cash) in node.class_accounts.as_mut().expect("checked accounts").iter_mut().zip(classes) {a.cash=cash;}
                    node.household_cash=total;
                }
                let group=self.migration.landed_savings.get_mut(&source).unwrap().get_mut(&dest).unwrap();
                group.bookings.remove(&id);
                for (n,v) in group.amounts.iter_mut().zip(amounts) {*n-=v;}
                self.migration.revision=self.migration.revision.wrapping_add(1);
            }
            let rows=self.migration.landed_savings.get_mut(&source).expect("outstanding source");
            let g=rows.get_mut(&dest).expect("outstanding destination");
            if g.bookings.is_empty() {rows.remove(&dest);} else {g.last_attempt_day=day;}
            if rows.is_empty() {self.migration.landed_savings.remove(&source);}
            self.migration.revision=self.migration.revision.wrapping_add(1);
        }
        Ok(())
    }
}
