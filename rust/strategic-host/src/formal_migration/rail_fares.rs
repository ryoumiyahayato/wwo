//! The household's indivisible original fare, its seat reservation and its
//! manifest have already been committed before any concession split is posted.
//! A failed downstream leg remains attached to that same purchased booking;
//! retrying it must never buy a replacement ticket or replay a completed leg.
use super::{InitialWorld, invalid, io};
use std::collections::BTreeMap;
use crate::transport::operations::MigrationRailBook;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn open_population_contract_ids(&self)->impl Iterator<Item=u64>+'_ {
        self.migration.pending.values().map(|r|r.reservation)
            .chain(self.migration.extinct_transit.keys().copied())
    }

    fn post_migration_rail_fares(&mut self, source: &str, booking: u64, minute: i64) -> io::Result<()> {
        let row = self.migration.pending.get(source).ok_or_else(|| invalid("铁路待分账缺少已付款迁移清单。"))?;
        let paid = row.ticket.as_ref().ok_or_else(|| invalid("铁路待分账缺少原付车票。"))?;
        if row.reservation != booking || paid.booking != booking || !row.traversed.is_empty() {
            return Err(invalid("待分账不得改用接续预约或重新计价。"));
        }
        let plan = self.transport.plan(booking).ok_or_else(|| invalid("铁路待分账缺少原运输合同。"))?;
        // divide_rail_fares skips posted rail-rent:{original}:{leg} batches;
        // each successful leg synchronously updates that concession's recovery.
        let (_,at,gross)=self.ledger.original_population_fare(booking)
            .ok_or_else(||invalid("铁路分账缺少原票原始付款。"))?;
        let before=self.ledger.original_population_rail(booking,&paid.carrier,at,Some(&paid.segments),
            |s,r,to|self.finance.confirm_rail_recipient(s,r,to))?;
        let mut book=self.transport.migration_rail_book(booking).cloned()
            .ok_or_else(||invalid("迁移分账缺少封存的原区段。"))?;
        if book.posted!=before || !before.keys().all(|i|book.contracted.contains(i)) {
            return Err(invalid("不得在缺失原区段收据的情况下补付。"));
        }
        let result=self.finance.divide_rail_fares_selected(plan,&mut self.ledger,booking,&paid.carrier,minute,Some(&book.contracted));
        // A failure can follow an earlier successful leg; checkpoint both,
        // without marking the failed leg paid or retrying any already paid leg.
        let after=self.ledger.original_population_rail(booking,&paid.carrier,at,Some(&paid.segments),
            |s,r,to|self.finance.confirm_rail_recipient(s,r,to))?;
        if before.iter().any(|(i,v)|after.get(i)!=Some(v))
            || after.values().flatten().copied().map(i128::from).sum::<i128>()>i128::from(gross) {
            return Err(invalid("原车票铁路分账超额或旧收据消失。"));
        }
        if !after.keys().all(|i|book.contracted.contains(i)) {return Err(invalid("不得支付未签订的迁移区段。"));}
        book.posted=after;
        let remains=book.unpaid().next().is_some();
        self.transport.bind_migration_rail_book(booking,book)?;
        result?;
        if remains {return Err(invalid("原铁路分账义务尚未全部履行。"));}
        Ok(())
    }

    pub(super) fn settle_new_migration_rail_fares(&mut self, source: &str, booking: u64) -> io::Result<()> {
        let minute = self.clock.snapshot().total_minutes;
        let plan=self.transport.plan(booking).ok_or_else(||invalid("原迁移运输合同缺失。"))?;
        let contracted=self.finance.original_migration_rail_legs(plan);
        self.transport.bind_migration_rail_book(booking,MigrationRailBook {contracted,posted:BTreeMap::new()})?;
        if let Err(e) = self.post_migration_rail_fares(source, booking, minute) {
            self.migration.rail_fares_due.insert(source.to_owned(), booking);
            return Err(e);
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn resume_migration_rail_fares(&mut self, minute: i64) -> io::Result<()> {
        while let Some((source, &booking)) = self.migration.rail_fares_due.first_key_value() {
            let source = source.clone();
            self.post_migration_rail_fares(&source, booking, minute)?;
            self.migration.rail_fares_due.remove(&source);
            self.migration.revision += 1;
        }
        Ok(())
    }

    // Native admission only: the v2 transport decoder requires a book for
    // each new reservation; only v0/v1 input reaches the evidence upgrade.
    pub(super) fn restore_migration_rail_books(&mut self) -> io::Result<()> {
        let tickets=self.migration.pending.values().filter_map(|r|Some((r.reservation,r.ticket.as_ref()?)))
            .collect::<BTreeMap<_,_>>();
        let mut upgrades=Vec::new();
        let old_due=self.migration.rail_fares_due.values().copied().collect::<std::collections::BTreeSet<_>>();
        let mut legacy_pending=0usize;
        for id in self.open_population_contract_ids() {
            let j=self.transport.migration_journey(id).ok_or_else(||invalid("迁移票无对应运输预约。"))?;
            let stored=self.transport.migration_rail_book(id);
            let mut eligible=None;
            let mut original_count=None;
            let observed=if j.paid {
                let (carrier,at,gross)=self.ledger.original_population_fare(j.anchor)
                    .ok_or_else(||invalid("已付款旅程缺少原票。"))?;
                let original;
                let legs=if let Some(t)=tickets.get(&id) {Some(t.segments.as_slice())}
                    else if j.anchor==id {
                        original=self.transport.plan(id).ok_or_else(||invalid("缺少原运输路线。"))?
                            .route().legs.iter().map(|l|l.segment_id.clone()).collect::<Vec<_>>();
                        Some(original.as_slice())
                    }else{None};
                original_count=legs.map(<[String]>::len);
                let actual=self.ledger.original_population_rail(j.anchor,&carrier,at,legs,
                    |s,r,to|self.finance.confirm_rail_recipient(s,r,to))?;
                if stored.is_none() && old_due.contains(&j.anchor) {
                    // A v1 split failure is admitted only on its original,
                    // still-unadvanced service. No later grants may reconstruct it.
                    if id!=j.anchor || at!=self.clock.snapshot().total_minutes {
                        return Err(invalid("旧欠付缺少同时刻的原运输合同。"));
                    }
                    eligible=Some(self.finance.original_migration_rail_legs(self.transport.plan(id)
                        .ok_or_else(||invalid("缺少欠付原合同。"))?));
                    legacy_pending+=1;
                }
                if actual.values().flatten().copied().map(i128::from).sum::<i128>()>i128::from(gross)
                    || stored.is_none() && (self.ledger.before_window(at) || !j.legacy && !old_due.contains(&j.anchor))
                        && !self.finance.know_old_population_rail(at,legs,&actual) {
                    return Err(invalid("旧铁路分账超出保留窗口且缺少可核实的原区段凭据。"));
                }
                actual
            }else{BTreeMap::new()};
            if let Some(want)=stored {
                if want.posted!=observed || !want.posted.keys().all(|i|want.contracted.contains(i))
                    || original_count.is_some_and(|n|want.contracted.iter().any(|&i|i>=n))
                    || !j.paid && !want.contracted.is_empty() {
                    return Err(invalid("客票原区段分账与实际账本不符。"));
                }
            }else{
                let contracted=eligible.unwrap_or_else(||observed.keys().copied().collect());
                if !observed.keys().all(|i|contracted.contains(i)) {return Err(invalid("旧欠付与已付区段不符。"));}
                upgrades.push((id,MigrationRailBook {contracted,posted:observed}));
            }
        }
        if !upgrades.is_empty() && legacy_pending!=old_due.len() {
            return Err(invalid("旧欠付未绑定唯一原票。"));
        }
        for (id,book) in upgrades {self.transport.bind_migration_rail_book(id,book)?;}
        Ok(())
    }

    pub(super) fn valid_migration_rail_fares(&self) -> bool {
        // Reverse ownership is essential: removing a recovery marker must not
        // turn an unperformed signed leg into money the fleet may spend. New
        // concessions on another day are not a source of signed obligations.
        let waiters=self.open_population_contract_ids().filter(|id|
            self.transport.migration_rail_book(*id).is_some_and(|b|b.unpaid().next().is_some())).count();
        waiters==self.migration.rail_fares_due.len() && self.migration.rail_fares_due.iter().all(|(source, &booking)| {
            self.migration.pending.get(source).is_some_and(|row| {
                row.reservation == booking && row.traversed.is_empty()
                    && row.ticket.as_ref().is_some_and(|t| t.booking == booking)
                    && self.ledger.has_payment_batch(&format!("population-ticket:{booking}"))
                    && self.transport.migration_rail_book(booking).is_some_and(|b|b.unpaid().next().is_some()
                        && self.transport.plan(booking).is_some_and(|plan|{
                            let eligible=self.finance.original_migration_rail_legs(plan);
                            b.unpaid().all(|i|eligible.contains(&i)
                                && !self.ledger.has_payment_batch(&format!("rail-rent:{booking}:{i}")))
                        }))
            })
        })
    }
}
