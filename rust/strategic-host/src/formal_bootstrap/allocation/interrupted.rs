//! A vote ends execution only. The paid lot and all waybills remain in freight.
use super::*;
use super::equipment::project_site;
use crate::formal_bootstrap::{council::{Measure, Stage}, freight::FreightState};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Interruption {
    // Operator and completed motion number, alternating stop and restart.
    acts: Vec<(String,u64)>,
    // Lot, latest ticket, first and last observed embargo day.
    observed: Vec<(u64,u64,i64,i64)>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    route_day: Option<i64>,
}

impl Interruption {
    fn stopped(&self) -> bool { self.acts.len() % 2 == 1 }
    fn prolonged(&self, day:i64, banned:&[(u64,u64)]) -> bool {
        self.observed.iter().any(|&(lot,ticket,first,last)| last >= day-1
            && last-first >= 55 && banned.contains(&(lot,ticket)))
    }
}

impl AllocationBook {
    pub(in crate::formal_bootstrap) fn kit_execution_recorded(&self, hold:&str, revision:u64, org:&str, number:u64) -> bool {
        usize::try_from(revision).ok().and_then(|index|self.interruptions.get(hold)?.acts.get(index))
            .is_some_and(|(operator,n)|operator==org && *n==number)
    }

    pub(in crate::formal_bootstrap) fn kit_terminated(&self, hold:&str) -> bool {
        self.interruptions.get(hold).is_some_and(Interruption::stopped)
    }
}

impl InitialWorld {
    pub fn equipment_execution_pending(&self, org:&str, item:&str) -> bool {
        let Some(site)=project_site(org,item) else {return false};
        self.allocation_lots().any(|l|l.pending_equipment_site()==Some(site)
            && l.pending_equipment_order().is_some_and(|h|self.kit_purchase_day(h).is_some()
                && (self.org_registry.allocation.kit_terminated(h) || l.kit_stop_ticket().is_some())))
    }

    pub fn equipment_execution_change(&self, org:&str, item:&str) -> io::Result<AllocationChange> {
        self.interruption_request(org,item,false)
    }

    fn interruption_request(&self, org:&str, item:&str, automatic:bool) -> io::Result<AllocationChange> {
        let site = project_site(org,item).ok_or_else(||invalid("无此设备项目"))?;
        let order = self.pending_kit(site).ok_or_else(|| invalid("原改装单不存在"))?;
        let owner = self.organization(org).and_then(|o|o.firm.clone()).ok_or_else(||invalid("缺少付款货主"))?;
        let record = self.org_registry.allocation.interruptions.get(&order.key);
        let stops = self.allocation_lots().filter(|l|l.pending_equipment_order()==Some(order.key.as_str()))
            .filter_map(|l|Some((l.id,l.kit_stop_ticket()?))).collect();
        let change = AllocationChange::KitExecution { item:item.into(), hold:order.key,
            revision:record.map_or(0,|r|r.acts.len() as u64), resume:record.is_some_and(Interruption::stopped),
            operator:org.into(), owner, stops, automatic };
        self.check_allocation(org,&change)?;
        Ok(change)
    }

    pub(super) fn check_interruption(&self, org:&str, change:&AllocationChange, ballot:bool) -> io::Result<()> {
        let AllocationChange::KitExecution {item,hold,revision,resume,operator,owner,stops,automatic} = change
            else {return Err(invalid("无效待件决定"))};
        let site = project_site(org,item).ok_or_else(||invalid("无此设备项目"))?;
        let book = &self.org_registry.allocation;
        let record = book.interruptions.get(hold);
        let order = self.pending_kit(site).ok_or_else(|| invalid("原单已结案"))?;
        let id = OrgId::new(org)?;
        if operator != org || order.key != *hold || !self.kit_manifest_matches_site(site,&order)
            || book.kit_stored(hold) || *revision != record.map_or(0,|r|r.acts.len() as u64)
            || *resume != book.kit_terminated(hold) || self.org_registry.live(&id)?.kind()!=Kind::Enterprise {
            return Err(invalid("经营者、产线、清单或执行版本已变更"));
        }
        let day = self.clock.current_day();
        let mut current = Vec::new();
        let mut banned = Vec::new();
        let mut policy = None;
        for lot in self.allocation_lots().filter(|l|l.pending_equipment_site()==Some(site)) {
            let prefix = format!("reship:{}:",lot.id);
            if lot.pending_equipment_order()!=Some(hold.as_str()) || lot.owner()!=owner.as_str() || self.equipment_operator(lot)!=Some(org)
                || self.unpaid_cargo_bill(lot.id) || self.operated_offer(lot,org).is_some_and(|(_,_,_,d)|d>=day-1)
                || book.policies.get(org).is_some_and(|p|p.keys().any(|k|k.starts_with(&prefix)&&book.pending(org,k)))
                || self.organization_motions(&id).iter().any(|m|!m.stage.finished()
                    && matches!(&m.measure,Measure::Allocate(c) if c.item().starts_with(&prefix))) {
                return Err(invalid("须核对原付款经营者并结清运单、追加款和关联议案"));
            }
            if matches!(lot.state,FreightState::Delivered{..}) { continue; }
            let ticket = lot.kit_stop_ticket().ok_or_else(||invalid("仍有在途或未交运货批"))?;
            current.push((lot.id,ticket));
            if !(*resume && ballot) && self.kit_embargo(lot,policy.get_or_insert_with(||self.trade_policy()))
                .ok_or_else(||invalid("原站或实停站无法确认"))? { banned.push((lot.id,ticket)); }
        }
        if current.is_empty() || current != *stops { return Err(invalid("中断批次或末次运单已变更")); }
        if *resume {
            if !ballot {
                if !banned.is_empty() {return Err(invalid("禁运尚未解除"));}
                if self.allocation_room(org)==0 {return Err(invalid("恢复原单须重新取得执行名额"));}
            }
        } else if banned.is_empty() { return Err(invalid("须有现行禁运，普通停运不能终止待件执行")); }
        if *automatic {
            let r = record.ok_or_else(||invalid("尚无禁运观察"))?;
            if !self.ordinary_kit_review(org,site,hold)
                || r.acts.iter().any(|(who,n)|who!=org || !self.organization_motions(&id).iter().any(|m|
                    m.number==*n && matches!(m.measure,Measure::Allocate(AllocationChange::KitExecution{automatic:true,..}))))
                || if *resume { !ballot && r.route_day.is_none_or(|d|d<day-1) }
                   else { !r.prolonged(day,&banned) || self.allocation_room(org)!=0 } {
                return Err(invalid("须由自主经营组织连续观察禁运56日且执行名额已满，恢复须有可行余程"));
            }
        }
        Ok(())
    }

    pub(super) fn enact_interruption(&mut self, org:&str, change:&AllocationChange) -> io::Result<()> {
        let AllocationChange::KitExecution {hold,resume,stops,..} = change else {return Err(invalid("无此待件决定"))};
        let n = self.organization_motions(&OrgId::new(org)?).iter().find(|m|m.stage.binding()
            && matches!(&m.measure,Measure::Allocate(c) if c==change))
            .ok_or_else(||invalid("待件执行须经集体决定"))?.number;
        if *resume && !self.kit_routes_available(stops) {return Err(invalid("实停地至原厂尚无可行余程"));}
        if !*resume { self.retire_expired_kit_quotes(stops); }
        let record = self.org_registry.allocation.interruptions.entry(hold.clone()).or_default();
        record.acts.push((org.into(),n));
        record.observed.clear();
        record.route_day=None;
        Ok(())
    }

    pub(super) fn observe_kit_interruptions(&mut self) {
        let day = self.clock.current_day();
        let mut policy = None;
        let mut observed = BTreeMap::<String,Vec<(u64,u64,i64,i64)>>::new();
        let mut retry = BTreeMap::<String,Vec<(u64,u64)>>::new();
        for lot in self.allocation_lots() {
            let Some(ticket) = lot.kit_stop_ticket() else {continue};
            let Some(hold) = lot.pending_equipment_order().filter(|h|self.kit_purchase_day(h).is_some()) else {continue};
            let old = self.org_registry.allocation.interruptions.get(hold);
            if old.is_some_and(Interruption::stopped) {
                retry.entry(hold.into()).or_default().push((lot.id,ticket));
                continue;
            }
            if self.kit_embargo(lot,policy.get_or_insert_with(||self.trade_policy())) != Some(true) {continue;}
            let first = old.and_then(|r|r.observed.iter().find(|&&(id,t,_,last)|id==lot.id && t==ticket && last>=day-1))
                .map_or(day,|v|v.2);
            observed.entry(hold.into()).or_default().push((lot.id,ticket,first,day));
        }
        let records = &mut self.org_registry.allocation.interruptions;
        records.retain(|hold,r| {
            r.observed = observed.remove(hold).unwrap_or_default();
            r.route_day = None;
            !r.acts.is_empty() || !r.observed.is_empty()
        });
        for (hold,rows) in observed { records.entry(hold).or_default().observed=rows; }
        for (hold,stops) in retry {
            if self.kit_routes_available(&stops) {
                self.org_registry.allocation.interruptions.get_mut(&hold).unwrap().route_day=Some(day);
            }
        }
    }

    pub(super) fn interruption_agenda(&self, row:&Org) -> Vec<AllocationChange> {
        let org = row.id().as_str();
        let records = &self.org_registry.allocation.interruptions;
        if records.is_empty() || row.kind()!=Kind::Enterprise || self.player_directs(org) {return Vec::new();}
        records.iter().filter_map(|(hold,r)| {
            if !r.stopped() && !r.observed.iter().any(|v|v.3-v.2>=55) {return None;}
            if r.stopped() && r.route_day.is_none() {return None;}
            let site = self.kit_site(hold)?;
            if self.private_credit().active_operator(&site)? != org {return None;}
            let item = if site==org {"equipment".into()} else {format!("equipment:{site}")};
            self.interruption_request(org,&item,true).ok()
        }).collect()
    }

    pub(super) fn interruption_detail(&self, site:&str) -> String {
        let mut detail = String::new();
        for lot in self.allocation_lots().filter(|l|l.pending_equipment_site()==Some(site)) {
            let FreightState::Interrupted {place} = &lot.state else {continue};
            let net=self.transport.network();
            let label=net.routing_node(place).and_then(|node|net.node_label(node)).unwrap_or("未登记货站");
            detail.push_str(&format!("。货批 {} 实停 {}",lot.id,label));
            if let Some(r)=lot.pending_equipment_order().and_then(|h|self.org_registry.allocation.interruptions.get(h)) {
                if let Some(&(_,_,first,last))=r.observed.iter().find(|v|v.0==lot.id) {
                    detail.push_str(&format!("，第 {first} 日起连续观察禁运 {} 日",last-first+1));
                }
                if r.stopped() && r.route_day.is_none() {detail.push_str("，待原地余程可通行");}
            }
        }
        detail
    }

    pub(super) fn validate_interruptions(&self) -> io::Result<()> {
        let bad = ||invalid("待件决定与原合同、运单或禁运观察不符");
        let today = self.clock.current_day();
        for (hold,r) in &self.org_registry.allocation.interruptions {
            let site = self.kit_site(hold).ok_or_else(bad)?;
            let mut previous = self.kit_purchase_day(hold).ok_or_else(bad)?;
            if r.acts.is_empty() && r.observed.is_empty() || r.stopped() && !r.observed.is_empty()
                || r.route_day.is_some_and(|d|!r.stopped() || d>today || d<previous) {return Err(bad());}
            let mut stopped_at = None;
            for (i,(org,n)) in r.acts.iter().enumerate() {
                let m = self.organization_motions(&OrgId::new(org)?).iter()
                    .find(|m|m.number==*n && m.stage==Stage::Completed).ok_or_else(bad)?;
                let Measure::Allocate(AllocationChange::KitExecution{item,hold:key,revision,resume,operator,owner,stops,..})
                    =&m.measure else {return Err(bad())};
                let date = m.closed.ok_or_else(bad)?;
                if key!=hold || operator!=org || *revision!=i as u64 || *resume!=(i%2==1)
                    || project_site(org,item)!=Some(site.as_str()) || date<previous || date>today
                    || stops.is_empty() || stops.windows(2).any(|p|p[0].0>=p[1].0)
                    || stops.iter().any(|&(id,t)|!self.allocation_lot(id).is_some_and(|l|
                        l.owner()==owner.as_str() && l.equipment_order()==Some(hold.as_str()) && l.kit_had_ticket(t))) {
                    return Err(bad());
                }
                if *resume {
                    if stopped_at.take()!=Some(stops) {return Err(bad());}
                } else { stopped_at=Some(stops); }
                previous=date;
            }
            if let Some(stops)=stopped_at {
                if self.org_registry.allocation.kit_stored(hold) || r.route_day.is_some_and(|d|d<previous) {return Err(bad());}
                let mut actual = Vec::new();
                for lot in self.allocation_lots().filter(|l|l.equipment_order()==Some(hold.as_str())) {
                    if lot.pending_equipment_site()!=Some(site.as_str()) || lot.kit_has_supplement()
                        || self.unpaid_cargo_bill(lot.id) {return Err(bad());}
                    if !matches!(lot.state,FreightState::Delivered{..}) {actual.push((lot.id,lot.kit_stop_ticket().ok_or_else(bad)?));}
                }
                if actual!=*stops {return Err(bad());}
            }
            if r.observed.windows(2).any(|p|p[0].0>=p[1].0) || r.observed.iter().any(|&(id,t,first,last)|
                first<previous || first>last || last>today || !self.allocation_lot(id).is_some_and(|l|
                    l.pending_equipment_order()==Some(hold.as_str()) && l.kit_stop_ticket()==Some(t))) {return Err(bad());}
        }
        Ok(())
    }
}

#[test]
fn kit_embargo_needs_56_observations_on_the_same_ticket() {
    let mut record=Interruption::default();
    record.observed.push((4,7,10,64));
    assert!(!record.prolonged(64,&[(4,7)]));
    record.observed[0].3=65;
    assert!(record.prolonged(65,&[(4,7)]));
    assert!(!record.prolonged(65,&[(4,8)]));
    assert!(!record.prolonged(67,&[(4,7)]));
}
